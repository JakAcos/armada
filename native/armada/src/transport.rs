use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

use rune::AppHandle;

use crate::protocol::{Event, Request};
use crate::state::State;

#[cfg(debug_assertions)]
fn runtime() -> io::Result<Command> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut command = Command::new("node");
    command
        .arg(root.join("apps/desktop/src/rune/main.ts"))
        .current_dir(&root);
    Ok(command)
}

#[cfg(not(debug_assertions))]
fn runtime() -> io::Result<Command> {
    let root = std::env::current_exe()?.with_file_name("runtime");
    let mut command = Command::new(root.join(format!("node{}", std::env::consts::EXE_SUFFIX)));
    command
        .arg(root.join("armada.mjs"))
        .arg("--bundled")
        .env_remove("VITE_DEV_SERVER_URL")
        .current_dir(&root);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    Ok(command)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Bootstrap {
    document: Option<String>,
    environment_id: Option<String>,
}

#[derive(serde::Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
enum Wire {
    OpenFolders {
        open_folders: Vec<String>,
    },
    Acknowledge {
        activation_id: u64,
        thread_id: Option<String>,
    },
    Request {
        #[serde(skip_serializing_if = "Option::is_none")]
        window_id: Option<u64>,
        #[serde(flatten)]
        request: Request,
    },
    Window {
        window_id: u64,
        window_action: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        environment_id: Option<String>,
    },
}

const UNAVAILABLE: &str = "The server is busy or disconnected. Try again.";

struct Receiver {
    app: AppHandle<State>,
    video: Option<SyncSender<crate::browser::protocol::Frame>>,
    environment_id: Option<String>,
}

impl Receiver {
    fn new(app: AppHandle<State>, environment_id: Option<String>) -> Self {
        Self {
            app,
            video: None,
            environment_id,
        }
    }
    fn dispatch(&mut self, event: Event) {
        match event {
            Event::BrowserFrame(frame) => {
                let worker = self
                    .video
                    .get_or_insert_with(|| crate::browser::frames::decoder(self.app.clone()));
                let _ = worker.send(frame);
            }
            Event::SaveConnections { .. } | Event::Window { .. } => (),
            event => self.app.update(move |s, tx| s.receive(event, tx)),
        }
    }
}

// Windows outlive any one bridge process; a restarted bridge opens them again.
#[derive(Default)]
struct Hub {
    writer: Option<SyncSender<Option<Wire>>>,
    generation: u64,
    windows: HashMap<u64, Receiver>,
}

impl Hub {
    fn enqueue(&self, packet: Wire) -> Result<(), &'static str> {
        self.writer
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .try_send(Some(packet))
            .map_err(|_| UNAVAILABLE)
    }
}

type Shared = Arc<Mutex<Hub>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

enum Document {
    Loading(mpsc::Receiver<Option<String>>),
    Ready(Option<String>),
}

impl Document {
    fn current(cell: &Mutex<Self>) -> Option<Option<String>> {
        let mut slot = lock(cell);
        if let Self::Loading(initial) = &*slot {
            *slot = Self::Ready(initial.recv().ok()?);
        }
        match &*slot {
            Self::Ready(document) => Some(document.clone()),
            Self::Loading(_) => None,
        }
    }
}

struct Backend {
    child: Option<Child>,
    vault: thread::JoinHandle<()>,
    save: SyncSender<String>,
    document: Arc<Mutex<Document>>,
}

fn line(input: &mut ChildStdin, value: &impl serde::Serialize) -> bool {
    serde_json::to_writer(&mut *input, value).is_ok() && input.write_all(b"\n").is_ok()
}

fn write(
    mut input: ChildStdin,
    document: Arc<Mutex<Document>>,
    environment_id: Option<String>,
    requests: mpsc::Receiver<Option<Wire>>,
) {
    let Some(document) = Document::current(&document) else {
        return;
    };
    if !line(
        &mut input,
        &Bootstrap {
            document,
            environment_id,
        },
    ) {
        return;
    }
    for request in requests {
        let Some(request) = request else { return };
        if !line(&mut input, &request) {
            return;
        }
    }
}

fn read(
    output: ChildStdout,
    app: AppHandle<State>,
    hub: Shared,
    generation: u64,
    save: SyncSender<String>,
    document: Arc<Mutex<Document>>,
) {
    let mut primary = Receiver::new(app.clone(), None);
    let mut reader = BufReader::new(output);
    let mut frame = Vec::new();
    let fatal = loop {
        frame.clear();
        match reader.read_until(b'\n', &mut frame) {
            Err(_) | Ok(0) => break None,
            Ok(_) => {}
        }
        match serde_json::from_slice::<Event>(&frame) {
            Ok(Event::Window { window_id, event }) => {
                if let Some(target) = lock(&hub).windows.get_mut(&window_id) {
                    target.dispatch(*event);
                }
            }
            Ok(Event::SaveConnections { document: saved }) => {
                *lock(&document) = Document::Ready(Some(saved.clone()));
                let _ = save.send(saved);
            }
            Ok(event @ Event::Fatal { .. }) => break Some(event),
            Ok(event) => primary.dispatch(event),
            Err(error) => {
                eprintln!(
                    "Armada received an invalid event at {}:{}",
                    error.line(),
                    error.column()
                );
                app.update(|s, _| s.error = Some("Could not read a server update.".into()));
            }
        }
    };
    let stopped = || Event::Fatal {
        message: "The local server disconnected.".into(),
    };
    let mut hub = lock(&hub);
    // A bridge replaced on purpose must not report its exit, or recovery would restart over its successor.
    if hub.generation != generation {
        return;
    }
    hub.writer = None;
    primary.dispatch(fatal.unwrap_or_else(stopped));
    for target in hub.windows.values_mut() {
        target.dispatch(stopped());
    }
}

pub struct Transport {
    pub app: AppHandle<State>,
    pub images: rune::ImageCache,
    hub: Shared,
    window_id: Option<u64>,
    backend: Option<Backend>,
}

impl Transport {
    fn image_cache(waker: AppHandle<State>) -> rune::ImageCache {
        rune::ImageCache::new(Arc::new(move || waker.update(|_, _| {}))).with_default_limits(
            rune::ImageLimits::new()
                .with_first_frame_only(true)
                .with_max_encoded_bytes(10 * 1024 * 1024)
                .with_max_source_pixels(32 * 1024 * 1024)
                .with_max_source_alloc(160 * 1024 * 1024),
        )
    }

    #[cfg(test)]
    pub fn recorded() -> (Self, impl Fn() -> Option<serde_json::Value>) {
        let app = rune::App::new(crate::spec()).handle();
        let (writer, receiver) = sync_channel(64);
        let transport = Self {
            images: Self::image_cache(app.clone()),
            app,
            hub: Arc::new(Mutex::new(Hub {
                writer: Some(writer),
                ..Hub::default()
            })),
            window_id: None,
            backend: None,
        };
        (transport, move || {
            receiver
                .try_recv()
                .ok()
                .flatten()
                .map(|wire| serde_json::to_value(wire).unwrap())
        })
    }

    pub fn start(handle: AppHandle<State>) -> Self {
        let (load, initial) = sync_channel(1);
        let (save, snapshots) = sync_channel(4);
        let storage = handle.clone();
        let vault = thread::spawn(move || crate::profile::vault::run(storage, load, snapshots));
        Self {
            images: Self::image_cache(handle.clone()),
            app: handle,
            hub: Shared::default(),
            window_id: None,
            backend: Some(Backend {
                child: None,
                vault,
                save,
                document: Arc::new(Mutex::new(Document::Loading(initial))),
            }),
        }
    }

    /// Starts a fresh bridge in place of the current one. `carry_over` has it copy the T3 app's
    /// data into Armada's home before its server starts.
    pub fn spawn(&mut self, environment_id: Option<String>, carry_over: bool) -> io::Result<()> {
        let Some(backend) = self.backend.as_mut() else {
            return Ok(());
        };
        let generation = {
            let mut hub = lock(&self.hub);
            hub.generation += 1;
            hub.writer = None;
            hub.generation
        };
        if let Some(mut old) = backend.child.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        let mut command = runtime()?;
        command.arg("--native");
        if carry_over {
            command.arg("--carry-over");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        backend.child = Some(child);
        let (writer, requests) = sync_channel::<Option<Wire>>(64);
        let document = backend.document.clone();
        thread::spawn(move || write(input, document, environment_id, requests));
        {
            let mut hub = lock(&self.hub);
            for (&window_id, window) in &hub.windows {
                let _ = writer.try_send(Some(Wire::Window {
                    window_id,
                    window_action: "open",
                    environment_id: window.environment_id.clone(),
                }));
            }
            hub.writer = Some(writer);
        }
        let (app, hub) = (self.app.clone(), self.hub.clone());
        let (save, document) = (backend.save.clone(), backend.document.clone());
        thread::spawn(move || read(output, app, hub, generation, save, document));
        Ok(())
    }

    pub fn for_window(
        &self,
        app: AppHandle<State>,
        id: u64,
        environment_id: Option<String>,
    ) -> Result<Self, &'static str> {
        let images = Self::image_cache(app.clone());
        let mut hub = lock(&self.hub);
        hub.enqueue(Wire::Window {
            window_id: id,
            window_action: "open",
            environment_id: environment_id.clone(),
        })?;
        hub.windows
            .insert(id, Receiver::new(app.clone(), environment_id));
        Ok(Self {
            app,
            images,
            hub: self.hub.clone(),
            window_id: Some(id),
            backend: None,
        })
    }

    pub fn disconnect_window(&mut self) {
        let Some(id) = self.window_id.take() else {
            return;
        };
        let writer = {
            let mut hub = lock(&self.hub);
            hub.windows.remove(&id);
            hub.writer.clone()
        };
        let Some(writer) = writer else { return };
        let close = Some(Wire::Window {
            window_id: id,
            window_action: "close",
            environment_id: None,
        });
        if let Err(TrySendError::Full(close)) = writer.try_send(close) {
            thread::spawn(move || {
                let _ = writer.send(close);
            });
        }
    }

    fn enqueue(&self, packet: Wire) -> Result<(), &'static str> {
        lock(&self.hub).enqueue(packet)
    }

    pub fn open_folders(&self, open_folders: Vec<String>) -> Result<(), &'static str> {
        self.enqueue(Wire::OpenFolders { open_folders })
    }

    pub fn acknowledge(
        &self,
        activation_id: u64,
        thread_id: Option<String>,
    ) -> Result<(), &'static str> {
        self.enqueue(Wire::Acknowledge {
            activation_id,
            thread_id,
        })
    }

    pub fn send(&self, request: Request) -> Result<(), &'static str> {
        self.enqueue(Wire::Request {
            window_id: self.window_id,
            request,
        })
    }

    pub fn shutdown(self) {
        let Some(Backend {
            child,
            vault,
            save,
            document,
        }) = self.backend
        else {
            return;
        };
        drop((save, document));
        let writer = lock(&self.hub).writer.take();
        if let Some(writer) = writer {
            let _ = writer.send(None);
        }
        if let Some(mut child) = child {
            let _ = child.wait();
        }
        let _ = vault.join();
    }
}
