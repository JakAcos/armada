use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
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

struct Backend {
    child: Child,
    vault: thread::JoinHandle<()>,
}

struct Receiver {
    app: AppHandle<State>,
    video: Option<SyncSender<crate::browser::protocol::Frame>>,
}

impl Receiver {
    fn new(app: AppHandle<State>) -> Self {
        Self { app, video: None }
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

type Receivers = Arc<Mutex<HashMap<u64, Receiver>>>;

pub struct Transport {
    pub app: AppHandle<State>,
    pub images: rune::ImageCache,
    writer: SyncSender<Option<Wire>>,
    window_id: Option<u64>,
    windows: Receivers,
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
            writer,
            window_id: None,
            windows: Receivers::default(),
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

    pub fn start(handle: AppHandle<State>, environment_id: Option<String>) -> io::Result<Self> {
        let app = handle.clone();
        let images = Self::image_cache(handle.clone());
        let windows = Receivers::default();
        let recipients = windows.clone();
        let mut child = runtime()?
            .arg("--native")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (writer, requests) = sync_channel::<Option<Wire>>(64);
        let (load, initial) = sync_channel(1);
        let (save, snapshots) = sync_channel(4);
        let storage = handle.clone();
        let vault = thread::spawn(move || crate::profile::vault::run(storage, load, snapshots));
        thread::spawn(move || {
            let Ok(document) = initial.recv() else { return };
            if serde_json::to_writer(
                &mut input,
                &Bootstrap {
                    document,
                    environment_id,
                },
            )
            .is_err()
                || input.write_all(b"\n").is_err()
            {
                return;
            }
            for request in requests {
                let Some(request) = request else { return };
                if serde_json::to_writer(&mut input, &request).is_err()
                    || input.write_all(b"\n").is_err()
                {
                    return;
                }
            }
        });
        thread::spawn(move || {
            let mut primary = Receiver::new(handle.clone());
            let mut reported = false;
            let mut reader = BufReader::new(output);
            let mut frame = Vec::new();
            loop {
                frame.clear();
                match reader.read_until(b'\n', &mut frame) {
                    Err(_) | Ok(0) => break,
                    Ok(_) => {}
                }
                match serde_json::from_slice::<Event>(&frame) {
                    Ok(Event::Window { window_id, event }) => {
                        if let Some(target) = recipients
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get_mut(&window_id)
                        {
                            target.dispatch(*event);
                        }
                    }
                    Ok(Event::SaveConnections { document }) => {
                        let _ = save.send(document);
                    }
                    Ok(event) => {
                        let fatal = matches!(event, Event::Fatal { .. });
                        primary.dispatch(event);
                        if fatal {
                            reported = true;
                            break;
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "Armada received an invalid event at {}:{}",
                            error.line(),
                            error.column()
                        );
                        handle.update(|s, _| {
                            s.error = Some("Could not read a server update.".into())
                        });
                    }
                }
            }
            let stopped = || Event::Fatal {
                message: "The local server disconnected.".into(),
            };
            if !reported {
                primary.dispatch(stopped());
            }
            for (_, mut target) in recipients.lock().unwrap_or_else(|p| p.into_inner()).drain() {
                target.dispatch(stopped());
            }
        });
        Ok(Self {
            app,
            images,
            writer,
            window_id: None,
            windows,
            backend: Some(Backend { child, vault }),
        })
    }

    pub fn for_window(
        &self,
        app: AppHandle<State>,
        id: u64,
        environment_id: Option<String>,
    ) -> Result<Self, &'static str> {
        let images = Self::image_cache(app.clone());
        let mut windows = self.windows.lock().unwrap_or_else(|p| p.into_inner());
        self.enqueue(Wire::Window {
            window_id: id,
            window_action: "open",
            environment_id,
        })?;
        windows.insert(id, Receiver::new(app.clone()));
        Ok(Self {
            app,
            images,
            writer: self.writer.clone(),
            window_id: Some(id),
            windows: self.windows.clone(),
            backend: None,
        })
    }

    pub fn disconnect_window(&mut self) {
        let Some(id) = self.window_id.take() else {
            return;
        };
        self.windows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        let close = Some(Wire::Window {
            window_id: id,
            window_action: "close",
            environment_id: None,
        });
        if let Err(TrySendError::Full(close)) = self.writer.try_send(close) {
            let writer = self.writer.clone();
            thread::spawn(move || {
                let _ = writer.send(close);
            });
        }
    }

    fn enqueue(&self, packet: Wire) -> Result<(), &'static str> {
        self.writer
            .try_send(Some(packet))
            .map_err(|_| "The server is busy or disconnected. Try again.")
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
        if let Some(mut owner) = self.backend {
            let _ = self.writer.send(None);
            let _ = owner.child.wait();
            let _ = owner.vault.join();
        }
    }
}
