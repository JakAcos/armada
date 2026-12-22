//! The connection recovers on its own: a stand-in server speaks the real HTTP and RPC frames
//! (from tests/fixtures), drops the socket, and later stops accepting the token.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use armada_core::{ClientInfo, ConnectionPhase, Core, CoreListener, CredentialStore};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio_tungstenite::tungstenite::Message;

const ENVIRONMENT: &str = include_str!("fixtures/environment.json");
const SHELL: &str = include_str!("fixtures/shell_stream.ndjson");

#[derive(Default)]
struct Server {
    sockets: AtomicUsize,
    shell_subscriptions: AtomicUsize,
    thread_subscriptions: AtomicUsize,
    revoked: AtomicBool,
    drop_socket: Notify,
}

struct Store(Mutex<Option<String>>);
impl CredentialStore for Store {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, value: String) {
        *self.0.lock().unwrap() = Some(value);
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

struct Quiet;
impl CoreListener for Quiet {
    fn changed(&self, _home: bool, _thread_ids: Vec<String>) {}
}

async fn serve(listener: TcpListener, server: Arc<Server>) {
    loop {
        let (stream, _) = listener.accept().await.unwrap();
        let server = server.clone();
        tokio::spawn(async move { handle(stream, server).await });
    }
}

async fn handle(mut stream: TcpStream, server: Arc<Server>) {
    let mut head = [0u8; 1024];
    let read = stream.peek(&mut head).await.unwrap_or(0);
    let request = String::from_utf8_lossy(&head[..read]).to_string();
    let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
    if path.starts_with("/ws") {
        return socket(stream, server).await;
    }
    let mut buffer = vec![0u8; 4096];
    let _ = stream.read(&mut buffer).await;
    let (status, body) = if path == "/.well-known/t3/environment" {
        ("200 OK", ENVIRONMENT.trim().to_owned())
    } else if path.starts_with("/api/auth/websocket-ticket")
        && server.revoked.load(Ordering::SeqCst)
    {
        ("401 Unauthorized", r#"{"code":"auth_invalid"}"#.to_owned())
    } else if path.starts_with("/api/auth/websocket-ticket") {
        (
            "200 OK",
            r#"{"ticket":"ticket","expiresAt":"2030-01-01T00:00:00.000Z"}"#.to_owned(),
        )
    } else {
        ("404 Not Found", "{}".to_owned())
    };
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

async fn socket(stream: TcpStream, server: Arc<Server>) {
    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    server.sockets.fetch_add(1, Ordering::SeqCst);
    loop {
        tokio::select! {
            frame = socket.next() => {
                let Some(Ok(Message::Text(text))) = frame else { return };
                let request: Value = serde_json::from_str(&text).unwrap();
                if request["_tag"] != "Request" { continue }
                let id = request["id"].as_str().unwrap().to_owned();
                let replies: Vec<Value> = match request["tag"].as_str().unwrap() {
                    "orchestration.subscribeShell" => {
                        server.shell_subscriptions.fetch_add(1, Ordering::SeqCst);
                        SHELL.lines().map(|line| {
                            let mut frame: Value = serde_json::from_str(line).unwrap();
                            frame["requestId"] = json!(id);
                            frame
                        }).collect()
                    }
                    "orchestration.subscribeThread" => {
                        server.thread_subscriptions.fetch_add(1, Ordering::SeqCst);
                        vec![json!({"_tag":"Chunk","requestId":id,"values":[{"kind":"snapshot","snapshotSequence":1,"projection":{"turnItems":[],"runtimeRequests":[],"runs":[]}}]})]
                    }
                    "projects.readFile" => vec![json!({"_tag":"Exit","requestId":id,"exit":{"_tag":"Success","value":{"relativePath":".armada/bot.json","contents":"","byteLength":0,"truncated":false,"exists":false}}})],
                    _ => vec![json!({"_tag":"Exit","requestId":id,"exit":{"_tag":"Success","value":{"sequence":1}}})],
                };
                for reply in replies {
                    if socket.send(Message::text(reply.to_string())).await.is_err() { return }
                }
            }
            _ = server.drop_socket.notified() => return,
        }
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn reconnects_after_a_drop_and_stops_when_signed_out() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = Arc::new(Server::default());
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = listener.local_addr().unwrap();
    runtime.spawn(serve(listener, server.clone()));

    let environment: Value = serde_json::from_str(ENVIRONMENT).unwrap();
    let credential = json!({
        "httpBaseUrl": format!("http://{address}/"),
        "token": "token",
        "environmentId": environment["environmentId"],
        "label": "test",
    });
    let store = Arc::new(Store(Mutex::new(Some(credential.to_string()))));
    let core = Core::new(
        Arc::new(Quiet),
        store.clone(),
        ClientInfo {
            device_label: "test".into(),
        },
    );

    wait_for("the first connection", || {
        let home = core.home();
        home.connection.phase == ConnectionPhase::Connected && home.loaded && home.bots_loaded
    });
    let thread_id = core.home().sections[0].threads[0].id.clone();
    core.open_thread(thread_id.clone());
    wait_for("the thread stream", || {
        core.thread(thread_id.clone()).is_some_and(|t| t.loaded)
    });

    server.drop_socket.notify_waiters();
    wait_for("the drop to be noticed", || {
        core.home().connection.phase != ConnectionPhase::Connected
    });
    wait_for("the second connection", || {
        core.home().connection.phase == ConnectionPhase::Connected
            && server.shell_subscriptions.load(Ordering::SeqCst) == 2
    });
    wait_for("the open thread to subscribe again", || {
        server.thread_subscriptions.load(Ordering::SeqCst) == 2
            && core.thread(thread_id.clone()).is_some_and(|t| t.loaded)
    });
    assert_eq!(server.sockets.load(Ordering::SeqCst), 2);
    assert!(
        !core.home().sections.is_empty(),
        "rows stay while reconnecting"
    );

    server.revoked.store(true, Ordering::SeqCst);
    server.drop_socket.notify_waiters();
    wait_for("signed out", || {
        core.home().connection.phase == ConnectionPhase::SignedOut
    });
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        server.sockets.load(Ordering::SeqCst),
        2,
        "no retries once the token is refused"
    );
    assert!(
        store.load().is_some(),
        "the app decides when to forget the token"
    );
}
