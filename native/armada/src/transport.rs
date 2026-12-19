use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;

use rune::AppHandle;

use crate::protocol::{Event, Request};
use crate::state::State;

pub struct Transport {
    writer: SyncSender<Request>,
    child: Child,
}

impl Transport {
    pub fn start(handle: AppHandle<State>) -> io::Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut child = Command::new("node")
            .arg(root.join("apps/desktop/src/rune/main.ts"))
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (writer, requests) = sync_channel::<Request>(64);
        thread::spawn(move || {
            for request in requests {
                if serde_json::to_writer(&mut input, &request).is_err()
                    || input.write_all(b"\n").is_err()
                {
                    return;
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(output);
            let mut frame = Vec::new();
            loop {
                frame.clear();
                match reader.read_until(b'\n', &mut frame) {
                    Err(_) | Ok(0) => break,
                    Ok(_) => {}
                }
                match serde_json::from_slice::<Event>(&frame) {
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
        Ok(Self { writer, child })
    }

    pub fn send(&self, request: Request) -> Result<(), &'static str> {
        self.writer
            .try_send(request)
            .map_err(|_| "The server is busy or disconnected. Try again.")
    }

    pub fn shutdown(mut self) {
        drop(self.writer);
        let _ = self.child.wait();
    }
}
