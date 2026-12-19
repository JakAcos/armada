use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{SyncSender, sync_channel};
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

pub struct Transport {
    pub app: AppHandle<State>,
    pub images: rune::ImageCache,
    writer: SyncSender<Request>,
    child: Child,
    vault: thread::JoinHandle<()>,
}

impl Transport {
    pub fn start(handle: AppHandle<State>, environment_id: Option<String>) -> io::Result<Self> {
        let app = handle.clone();
        let waker = handle.clone();
        let images = rune::ImageCache::new(std::sync::Arc::new(move || waker.update(|_, _| {})))
            .with_default_limits(
                rune::ImageLimits::new()
                    .with_first_frame_only(true)
                    .with_max_encoded_bytes(10 * 1024 * 1024)
                    .with_max_source_pixels(32 * 1024 * 1024)
                    .with_max_source_alloc(160 * 1024 * 1024),
            );
        let mut child = runtime()?
            .arg("--native")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (writer, requests) = sync_channel::<Request>(64);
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
                if serde_json::to_writer(&mut input, &request).is_err()
                    || input.write_all(b"\n").is_err()
                {
                    return;
                }
            }
        });
        thread::spawn(move || {
            let mut decoder = None;
            let mut reader = BufReader::new(output);
            let mut frame = Vec::new();
            loop {
                frame.clear();
                match reader.read_until(b'\n', &mut frame) {
                    Err(_) | Ok(0) => break,
                    Ok(_) => {}
                }
                match serde_json::from_slice::<Event>(&frame) {
                    Ok(Event::BrowserFrame(frame)) => {
                        let worker = decoder
                            .get_or_insert_with(|| crate::browser::frames::decoder(handle.clone()));
                        if worker.send(frame).is_err() {
                            break;
                        }
                    }
                    Ok(Event::SaveConnections { document }) => {
                        let _ = save.send(document);
                    }
                    Ok(event) => {
                        let fatal = matches!(event, Event::Fatal { .. });
                        handle.update(move |s, tx| s.receive(event, tx));
                        if fatal {
                            return;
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
            handle.update(|s, tx| {
                s.receive(
                    Event::Fatal {
                        message: "The local server disconnected.".into(),
                    },
                    tx,
                )
            });
        });
        Ok(Self {
            app,
            images,
            writer,
            child,
            vault,
        })
    }

    pub fn send(&self, request: Request) -> Result<(), &'static str> {
        self.writer
            .try_send(request)
            .map_err(|_| "The server is busy or disconnected. Try again.")
    }

    pub fn shutdown(mut self) {
        drop(self.writer);
        let _ = self.child.wait();
        let _ = self.vault.join();
    }
}
