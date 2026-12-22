//! Armada's client core: pairs with a T3 Code server, keeps one WebSocket open, and folds what the
//! server streams into snapshots the app's screens draw. Screens send commands and read
//! snapshots; they never see the protocol. Nothing here is UI, so any client can use it.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};

pub mod bots;
mod connection;
pub mod home;
pub mod http;
pub mod rpc;
pub mod shell;
pub mod thread;
pub mod time;

use bots::BotFile;
pub use home::{BotRow, ProjectSection, ThreadRow};
use http::Credential;
pub use shell::RowStatus;
use shell::ShellState;
use thread::ThreadState;
pub use thread::{
    ActivityIcon, ActivityStatus, ApprovalState, Delivery, TimelineItem, TimelineKind,
};

uniffi::setup_scaffolding!();

/// Where the app keeps the session token. iOS implements it with the Keychain.
#[uniffi::export(with_foreign)]
pub trait CredentialStore: Send + Sync {
    fn load(&self) -> Option<String>;
    fn save(&self, value: String);
    fn clear(&self);
}

/// Called off the main thread, at most every few dozen milliseconds, with what changed.
#[uniffi::export(with_foreign)]
pub trait CoreListener: Send + Sync {
    fn changed(&self, home: bool, thread_ids: Vec<String>);
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct ClientInfo {
    /// Shown to the server's owner in Sharing & access, such as "My iPhone".
    pub device_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConnectionPhase {
    /// No server yet.
    Unpaired,
    Connecting,
    Connected,
    /// Lost the connection and trying again on its own.
    Reconnecting,
    /// The server no longer accepts this device's token.
    SignedOut,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ConnectionStatus {
    pub phase: ConnectionPhase,
    /// Why it is not connected, when known.
    pub detail: Option<String>,
    pub attempt: u32,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum PairingStatus {
    Idle,
    Working,
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct HomeSnapshot {
    pub paired: bool,
    pub server_label: String,
    pub server_address: String,
    pub connection: ConnectionStatus,
    pub pairing: PairingStatus,
    /// The first shell snapshot arrived, so the lists are real.
    pub loaded: bool,
    /// Every project was checked for a bot file.
    pub bots_loaded: bool,
    pub bots: Vec<BotRow>,
    pub sections: Vec<ProjectSection>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ThreadSnapshot {
    pub thread_id: String,
    pub title: String,
    pub project_title: String,
    pub status: RowStatus,
    pub working: bool,
    /// The live stream's snapshot arrived. Before that, items are from an earlier visit.
    pub loaded: bool,
    /// False once the thread is archived or deleted.
    pub listed: bool,
    pub runtime_mode: String,
    pub model: String,
    pub items: Vec<TimelineItem>,
    /// Set when this thread is a bot's chat.
    pub bot: Option<BotRow>,
    /// The last command that failed here, until the next one succeeds.
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    #[error("{message}")]
    Failed { message: String },
}

struct OpenThread {
    viewers: u32,
    state: ThreadState,
    error: Option<String>,
}

struct AppState {
    credential: Option<Credential>,
    thread_stop: bool,
    connection: ConnectionStatus,
    pairing: PairingStatus,
    shell: ShellState,
    bots: home::BotsByProject,
    /// Project id to the folder its bot file was read from on this connection.
    bot_reads: HashMap<String, String>,
    bot_reads_in_flight: HashSet<String>,
    threads: HashMap<String, OpenThread>,
}

#[derive(Default)]
struct PendingChanges {
    home: bool,
    threads: HashSet<String>,
}

pub(crate) struct Inner {
    runtime: tokio::runtime::Runtime,
    listener: Arc<dyn CoreListener>,
    store: Arc<dyn CredentialStore>,
    client: ClientInfo,
    http: reqwest::Client,
    tls: Arc<rustls::ClientConfig>,
    state: Mutex<AppState>,
    changes: Mutex<PendingChanges>,
    flush_scheduled: AtomicBool,
    /// Cuts a reconnect wait short.
    wake: Notify,
    session: Mutex<Option<mpsc::UnboundedSender<connection::Outgoing>>>,
    supervisor: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

#[derive(uniffi::Object)]
pub struct Core {
    inner: Arc<Inner>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    // ring rather than aws-lc-rs: it cross-compiles for iOS without cmake. It lacks post-quantum
    // key exchange, which rustls marks deprecated; classic TLS 1.3 is still negotiated.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    use rustls_platform_verifier::ConfigVerifierExt;
    let config = rustls::ClientConfig::with_platform_verifier()
        .expect("the platform certificate verifier is available");
    Arc::new(config)
}

/// The server a pairing link connects to, which for a hosted link is not the link's own host.
#[uniffi::export]
pub fn pairing_link_host(link: String) -> Option<String> {
    let target = http::parse_pairing(&link, "", "").ok()?;
    target.http_base_url.host_str().map(str::to_owned)
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new(
        listener: Arc<dyn CoreListener>,
        store: Arc<dyn CredentialStore>,
        client: ClientInfo,
    ) -> Arc<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("armada-core")
            .enable_all()
            .build()
            .expect("the async runtime starts");
        let tls = tls_config();
        let credential = store
            .load()
            .and_then(|text| serde_json::from_str::<Credential>(&text).ok());
        let paired = credential.is_some();
        let inner = Arc::new(Inner {
            runtime,
            listener,
            store,
            client,
            http: http::client(tls.clone()),
            tls,
            state: Mutex::new(AppState {
                credential,
                thread_stop: true,
                connection: ConnectionStatus {
                    phase: if paired {
                        ConnectionPhase::Connecting
                    } else {
                        ConnectionPhase::Unpaired
                    },
                    detail: None,
                    attempt: 0,
                },
                pairing: PairingStatus::Idle,
                shell: ShellState::default(),
                bots: HashMap::new(),
                bot_reads: HashMap::new(),
                bot_reads_in_flight: HashSet::new(),
                threads: HashMap::new(),
            }),
            changes: Mutex::new(PendingChanges::default()),
            flush_scheduled: AtomicBool::new(false),
            wake: Notify::new(),
            session: Mutex::new(None),
            supervisor: Mutex::new(None),
        });
        if paired {
            inner.start_supervisor();
        }
        Arc::new(Core { inner })
    }

    pub fn home(&self) -> HomeSnapshot {
        let state = lock(&self.inner.state);
        let credential = state.credential.as_ref();
        HomeSnapshot {
            paired: credential.is_some(),
            server_label: credential.map(|c| c.label.clone()).unwrap_or_default(),
            server_address: credential
                .map(|c| c.http_base_url.clone())
                .unwrap_or_default(),
            connection: state.connection.clone(),
            pairing: state.pairing.clone(),
            loaded: state.shell.loaded,
            bots_loaded: state.shell.loaded && bots_loaded(&state),
            bots: home::bot_rows(&state.shell, &state.bots),
            sections: home::project_sections(&state.shell, &state.bots),
        }
    }

    pub fn thread(&self, thread_id: String) -> Option<ThreadSnapshot> {
        let state = lock(&self.inner.state);
        let shell_row = state.shell.threads.get(&thread_id);
        let open = state.threads.get(&thread_id);
        if shell_row.is_none() && open.is_none() {
            return None;
        }
        let bot = state
            .bots
            .iter()
            .find(|(_, bot)| bot.thread_id == thread_id)
            .map(|(project_id, bot)| home::bot_row(&state.shell, project_id, bot));
        Some(ThreadSnapshot {
            thread_id: thread_id.clone(),
            title: shell_row.map(|t| t.title.clone()).unwrap_or_default(),
            project_title: shell_row
                .and_then(|t| state.shell.projects.get(&t.project_id))
                .map(|p| p.title.clone())
                .unwrap_or_default(),
            // Nothing is unread on the screen that shows it.
            status: match shell_row.map(|t| t.row_status()) {
                None | Some(RowStatus::Unread) => RowStatus::Idle,
                Some(status) => status,
            },
            working: shell_row.is_some_and(|t| t.is_working()),
            loaded: open.is_some_and(|t| t.state.loaded),
            listed: shell_row.is_some_and(|t| t.is_listed()),
            runtime_mode: shell_row
                .and_then(|t| t.runtime_mode.clone())
                .unwrap_or_default(),
            model: shell_row.map(|t| t.model_label()).unwrap_or_default(),
            items: open.map(|t| t.state.timeline()).unwrap_or_default(),
            bot,
            error: open.and_then(|t| t.error.clone()),
        })
    }

    /// Pairs with a pasted link, or with a host and code typed separately.
    pub fn pair(&self, link: String, host: String, code: String) {
        let target = match http::parse_pairing(&link, &host, &code) {
            Ok(target) => target,
            Err(error) => {
                lock(&self.inner.state).pairing = PairingStatus::Failed {
                    message: error.to_string(),
                };
                self.inner.mark_home();
                return;
            }
        };
        lock(&self.inner.state).pairing = PairingStatus::Working;
        self.inner.mark_home();
        let inner = self.inner.clone();
        self.inner.runtime.spawn(async move {
            let result = inner.pair(target).await;
            {
                let mut state = lock(&inner.state);
                state.pairing = match result {
                    Ok(()) => PairingStatus::Idle,
                    Err(error) => PairingStatus::Failed {
                        message: error.to_string(),
                    },
                };
            }
            inner.mark_home();
        });
    }

    /// The user has read why pairing failed.
    pub fn dismiss_pairing_error(&self) {
        {
            let mut state = lock(&self.inner.state);
            if matches!(state.pairing, PairingStatus::Failed { .. }) {
                state.pairing = PairingStatus::Idle;
            }
        }
        self.inner.mark_home();
    }

    /// Signs out locally: drops the token and every cached row.
    pub fn forget(&self) {
        self.inner.stop_supervisor();
        self.inner.store.clear();
        {
            let mut state = lock(&self.inner.state);
            state.credential = None;
            state.connection = ConnectionStatus {
                phase: ConnectionPhase::Unpaired,
                detail: None,
                attempt: 0,
            };
            state.pairing = PairingStatus::Idle;
            state.shell = ShellState::default();
            state.bots.clear();
            state.bot_reads.clear();
            state.bot_reads_in_flight.clear();
            state.threads.clear();
        }
        self.inner.mark_home();
    }

    /// A screen shows this thread: stream it while any screen does.
    pub fn open_thread(&self, thread_id: String) {
        let first = {
            let mut state = lock(&self.inner.state);
            let open = state
                .threads
                .entry(thread_id.clone())
                .or_insert_with(|| OpenThread {
                    viewers: 0,
                    state: ThreadState::default(),
                    error: None,
                });
            open.viewers += 1;
            open.viewers == 1
        };
        if first {
            self.inner
                .send(connection::Outgoing::Subscribe(thread_id.clone()));
        }
        self.inner.visit(&thread_id);
        self.inner.mark_thread(&thread_id);
    }

    pub fn close_thread(&self, thread_id: String) {
        let last = {
            let mut state = lock(&self.inner.state);
            let Some(open) = state.threads.get_mut(&thread_id) else {
                return;
            };
            open.viewers = open.viewers.saturating_sub(1);
            if open.viewers == 0 {
                open.state.resubscribing();
                open.error = None;
            }
            let last = open.viewers == 0;
            // Keep a few closed threads so going back shows rows at once.
            let closed: Vec<String> = state
                .threads
                .iter()
                .filter(|(id, open)| open.viewers == 0 && **id != thread_id)
                .map(|(id, _)| id.clone())
                .collect();
            for id in closed.iter().skip(8) {
                state.threads.remove(id);
            }
            last
        };
        if last {
            self.inner
                .send(connection::Outgoing::Unsubscribe(thread_id.clone()));
            self.inner.visit(&thread_id);
        }
    }

    /// Sends a message as the user. It shows at once and is marked failed if the server refuses it.
    pub fn send_message(&self, thread_id: String, text: String) {
        let text = text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let message_id = uuid::Uuid::new_v4().to_string();
        {
            let mut state = lock(&self.inner.state);
            if let Some(open) = state.threads.get_mut(&thread_id) {
                open.state.add_pending(message_id.clone(), text.clone());
                open.error = None;
            }
        }
        self.inner.mark_thread(&thread_id);
        let payload = json!({
            "type": "message.dispatch",
            "commandId": uuid::Uuid::new_v4().to_string(),
            "createdBy": "user",
            "creationSource": "mobile",
            "threadId": thread_id,
            "messageId": message_id,
            "text": text,
            "attachments": [],
            "deliveryIntent": "auto",
            "dispatchMode": { "type": "start_immediately" },
        });
        let inner = self.inner.clone();
        self.inner.runtime.spawn(async move {
            if let Err(message) = inner.call("orchestration.dispatchCommand", payload).await {
                let mut state = lock(&inner.state);
                if let Some(open) = state.threads.get_mut(&thread_id) {
                    open.state.fail_pending(&message_id, message);
                }
                drop(state);
                inner.mark_thread(&thread_id);
            }
        });
    }

    /// Sends a failed message again. Nothing is ever resent on its own.
    pub fn retry_message(&self, thread_id: String, item_id: String) {
        let message_id = item_id
            .strip_prefix("pending:")
            .unwrap_or(&item_id)
            .to_owned();
        let text = {
            let mut state = lock(&self.inner.state);
            state
                .threads
                .get_mut(&thread_id)
                .and_then(|open| open.state.take_failed(&message_id))
        };
        if let Some(text) = text {
            self.send_message(thread_id, text);
        }
    }

    /// Stops the thread's running turn.
    pub fn stop(&self, thread_id: String) {
        let payload = {
            let state = lock(&self.inner.state);
            let run_id = state
                .threads
                .get(&thread_id)
                .and_then(|open| open.state.active_run_id())
                .or_else(|| {
                    state
                        .shell
                        .threads
                        .get(&thread_id)
                        .and_then(|t| t.active_run_id.clone())
                });
            let command_id = uuid::Uuid::new_v4().to_string();
            match (state.thread_stop, run_id) {
                (true, _) => {
                    json!({ "type": "thread.stop", "commandId": command_id, "threadId": thread_id })
                }
                (false, Some(run_id)) => json!({
                    "type": "run.interrupt", "commandId": command_id, "threadId": thread_id, "runId": run_id,
                }),
                (false, None) => return,
            }
        };
        self.inner.command(thread_id, payload, None);
    }

    /// Answers an approval request: allow once, or decline.
    pub fn respond(&self, thread_id: String, request_id: String, approve: bool) {
        {
            let mut state = lock(&self.inner.state);
            if let Some(open) = state.threads.get_mut(&thread_id) {
                open.state.set_answering(&request_id, true);
            }
        }
        self.inner.mark_thread(&thread_id);
        let payload = json!({
            "type": "runtime-request.respond",
            "commandId": uuid::Uuid::new_v4().to_string(),
            "threadId": thread_id,
            "requestId": request_id,
            "decision": if approve { "accept" } else { "decline" },
        });
        self.inner.command(thread_id, payload, Some(request_id));
    }

    /// The app came to the front or went to the background.
    pub fn set_foreground(&self, foreground: bool) {
        if foreground {
            self.inner.send(connection::Outgoing::Probe);
            self.inner.wake.notify_one();
        }
    }

    /// Try to connect now instead of waiting out the retry delay.
    pub fn retry_now(&self) {
        self.inner.send(connection::Outgoing::Probe);
        self.inner.wake.notify_one();
    }
}

fn bots_loaded(state: &AppState) -> bool {
    state.shell.listed_projects().all(|project| {
        state
            .bot_reads
            .get(&project.id)
            .is_some_and(|root| *root == project.workspace_root)
    })
}

impl Inner {
    async fn pair(self: &Arc<Self>, target: http::PairingTarget) -> Result<(), http::HttpError> {
        let base = target.http_base_url.to_string();
        let environment = http::fetch_environment(&self.http, &base).await?;
        if environment
            .protocol
            .is_some_and(|version| version != http::ORCHESTRATION_PROTOCOL)
        {
            return Err(http::HttpError::Incompatible(
                "This server runs a different version of T3 Code than this app supports.".into(),
            ));
        }
        let token =
            http::exchange_code(&self.http, &base, &target.code, &self.client.device_label).await?;
        let credential = Credential {
            http_base_url: base,
            token,
            environment_id: environment.environment_id,
            label: environment.label,
        };
        self.stop_supervisor();
        self.store
            .save(serde_json::to_string(&credential).expect("a credential serializes"));
        {
            let mut state = lock(&self.state);
            let same_server = state
                .credential
                .as_ref()
                .is_some_and(|old| old.environment_id == credential.environment_id);
            if !same_server {
                state.shell = ShellState::default();
                state.bots.clear();
                state.threads.clear();
            }
            state.bot_reads.clear();
            state.bot_reads_in_flight.clear();
            state.thread_stop = environment.thread_stop;
            state.credential = Some(credential);
            state.connection = ConnectionStatus {
                phase: ConnectionPhase::Connecting,
                detail: None,
                attempt: 0,
            };
        }
        self.start_supervisor();
        Ok(())
    }

    fn start_supervisor(self: &Arc<Self>) {
        let inner = self.clone();
        let handle = self
            .runtime
            .spawn(async move { connection::supervise(inner).await });
        if let Some(old) = lock(&self.supervisor).replace(handle) {
            old.abort();
        }
    }

    fn stop_supervisor(&self) {
        if let Some(handle) = lock(&self.supervisor).take() {
            handle.abort();
        }
        lock(&self.session).take();
    }

    fn send(&self, message: connection::Outgoing) {
        if let Some(session) = lock(&self.session).as_ref() {
            let _ = session.send(message);
        }
    }

    /// One request on the live connection. Fails at once when there is none.
    async fn call(&self, tag: &'static str, payload: Value) -> Result<Value, String> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        {
            let session = lock(&self.session);
            let Some(session) = session.as_ref() else {
                return Err("Not connected to the server.".into());
            };
            session
                .send(connection::Outgoing::Call {
                    tag,
                    payload,
                    reply,
                })
                .map_err(|_| "Not connected to the server.".to_owned())?;
        }
        match tokio::time::timeout(Duration::from_secs(30), answer).await {
            Ok(Ok(rpc::Exit::Success(value))) => Ok(value),
            Ok(Ok(rpc::Exit::Failure(message))) => Err(message),
            Ok(Err(_)) => Err("The connection dropped before the server answered.".into()),
            Err(_) => Err("The server did not answer in time.".into()),
        }
    }

    /// A thread command whose failure shows on that thread.
    fn command(self: &Arc<Self>, thread_id: String, payload: Value, answering: Option<String>) {
        let inner = self.clone();
        self.runtime.spawn(async move {
            let result = inner.call("orchestration.dispatchCommand", payload).await;
            {
                let mut state = lock(&inner.state);
                if let Some(open) = state.threads.get_mut(&thread_id) {
                    match result {
                        Ok(_) => open.error = None,
                        Err(message) => {
                            if let Some(request_id) = &answering {
                                open.state.set_answering(request_id, false);
                            }
                            open.error = Some(message);
                        }
                    }
                }
            }
            inner.mark_thread(&thread_id);
        });
    }

    /// Moves the thread's read mark, as the T3 Code apps do when a thread is opened or left.
    fn visit(self: &Arc<Self>, thread_id: &str) {
        let payload = json!({
            "type": "thread.visit",
            "commandId": uuid::Uuid::new_v4().to_string(),
            "threadId": thread_id,
            "visitedAt": time::now_iso(),
            "opened": true,
        });
        let inner = self.clone();
        self.runtime.spawn(async move {
            let _ = inner.call("orchestration.dispatchCommand", payload).await;
        });
    }

    /// Reads `.armada/bot.json` in every project not yet read on this connection.
    fn read_bot_files(self: &Arc<Self>) {
        let todo: Vec<(String, String)> = {
            let mut state = lock(&self.state);
            let todo: Vec<(String, String)> = state
                .shell
                .listed_projects()
                .filter(|project| {
                    state.bot_reads.get(&project.id) != Some(&project.workspace_root)
                        && !state.bot_reads_in_flight.contains(&project.id)
                })
                .map(|project| (project.id.clone(), project.workspace_root.clone()))
                .collect();
            for (project_id, _) in &todo {
                state.bot_reads_in_flight.insert(project_id.clone());
            }
            let listed: HashSet<String> = state.shell.projects.keys().cloned().collect();
            state
                .bots
                .retain(|project_id, _| listed.contains(project_id));
            todo
        };
        for (project_id, root) in todo {
            let inner = self.clone();
            self.runtime.spawn(async move {
                let payload =
                    json!({ "cwd": root, "relativePath": bots::BOT_FILE, "allowMissing": true });
                let result = inner.call("projects.readFile", payload).await;
                {
                    let mut state = lock(&inner.state);
                    state.bot_reads_in_flight.remove(&project_id);
                    match result {
                        Ok(file) => {
                            let bot: Option<BotFile> = file
                                .get("contents")
                                .and_then(Value::as_str)
                                .filter(|_| {
                                    file.get("exists").and_then(Value::as_bool) != Some(false)
                                })
                                .and_then(bots::decode_bot);
                            match bot {
                                Some(bot) => state.bots.insert(project_id.clone(), bot),
                                None => state.bots.remove(&project_id),
                            };
                            state.bot_reads.insert(project_id, root);
                        }
                        // A project whose folder is gone or unreadable is simply not a bot.
                        Err(_) => {
                            state.bots.remove(&project_id);
                            state.bot_reads.insert(project_id, root);
                        }
                    }
                }
                inner.mark_home();
            });
        }
    }

    fn mark_home(self: &Arc<Self>) {
        lock(&self.changes).home = true;
        self.schedule_flush();
    }

    fn mark_thread(self: &Arc<Self>, thread_id: &str) {
        lock(&self.changes).threads.insert(thread_id.to_owned());
        self.schedule_flush();
    }

    /// Coalesces bursts (a streaming answer sends many events) into one callback per frame or so.
    fn schedule_flush(self: &Arc<Self>) {
        if self.flush_scheduled.swap(true, Ordering::AcqRel) {
            return;
        }
        let inner = self.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(33)).await;
            inner.flush_scheduled.store(false, Ordering::Release);
            let changes = std::mem::take(&mut *lock(&inner.changes));
            if changes.home || !changes.threads.is_empty() {
                inner
                    .listener
                    .changed(changes.home, changes.threads.into_iter().collect());
            }
        });
    }
}
