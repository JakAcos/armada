use crate::files::{Editor, Files};
use crate::state::{Panel, State, Target};
use crate::terminal::Terminal;
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct Environment {
    pub id: String,
    pub label: String,
    pub primary: bool,
    pub enabled: bool,
    pub pinned: bool,
    pub address: Option<String>,
    /// Blocked until its server is updated, and able to update itself.
    #[serde(default)]
    pub outdated: bool,
}

impl Environment {
    pub fn name(&self) -> &str {
        if self.primary {
            "This computer"
        } else {
            &self.label
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub environment_id: String,
    pub phase: String,
    pub detail: Option<String>,
    #[serde(default)]
    pub server_behind: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    #[default]
    Link,
    Code,
    Ssh,
}

#[derive(Deserialize)]
pub struct Host {
    pub alias: String,
    pub hostname: String,
    pub source: String,
}

#[derive(Deserialize)]
pub struct Login {
    pub id: u64,
    pub destination: String,
    pub username: Option<String>,
    pub attempt: u32,
}

#[derive(Default)]
pub enum Page {
    #[default]
    List,
    Pair,
    Manage(String),
    Forget(String),
}

struct Parked {
    files: Files,
    terminal: Terminal,
    collapsed: std::collections::HashSet<String>,
    commit: TextEdit,
    cwd: String,
}

pub struct Connections {
    pub hosts: Vec<Environment>,
    pub statuses: HashMap<String, Status>,
    pub recent: HashMap<Option<String>, Target>,
    parked: HashMap<Option<String>, Parked>,
    pub page: Page,
    pub host: TextEdit,
    pub secret: TextEdit,
    pub method: Method,
    pub expected: Option<String>,
    pub discovered: Vec<Host>,
    pub login: Option<Login>,
    pub password: TextEdit,
    pub failure: Option<String>,
    pub error: Option<String>,
    pub temporary: bool,
    pub request: Option<u64>,
    switching: bool,
}

impl Default for Connections {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            statuses: HashMap::new(),
            recent: HashMap::new(),
            parked: HashMap::new(),
            page: Page::List,
            host: TextEdit::new(""),
            secret: TextEdit::new("").secure(),
            method: Method::Link,
            expected: None,
            discovered: Vec::new(),
            login: None,
            password: TextEdit::new("").secure(),
            request: None,
            failure: None,
            error: None,
            temporary: false,
            switching: false,
        }
    }
}

impl Connections {
    pub fn find(&self, id: &str) -> Option<&Environment> {
        self.hosts.iter().find(|v| v.id == id)
    }

    pub fn update(&mut self, mut rows: Vec<Environment>) {
        rows.sort_by_key(|v| (!v.primary, !v.pinned));
        self.statuses
            .retain(|id, _| rows.iter().any(|v| v.id == *id));
        self.hosts = rows;
        if let Page::Manage(id) | Page::Forget(id) = &self.page
            && self.find(id).is_none()
        {
            self.page = Page::List;
        }
    }

    pub fn clear_form(&mut self) {
        self.expected = None;
        self.secret = TextEdit::new("").secure();
        self.host = TextEdit::new("");
        self.error = None;
    }

    pub fn switching(&self) -> bool {
        self.switching
    }

    pub fn stop_request(&mut self) {
        self.request = None;
        self.switching = false;
    }
}

impl State {
    pub fn discard_unsaved_files(&mut self) {
        for files in std::iter::once(&mut self.files)
            .chain(self.connections.parked.values_mut().map(|p| &mut p.files))
        {
            files.tabs.retain(|tab| !tab.dirty());
            files.current = files.tabs.iter().rposition(|tab| tab.cwd == files.cwd);
        }
    }

    pub fn editors(&self) -> impl Iterator<Item = (&str, &Editor)> {
        self.files
            .tabs
            .iter()
            .map(|f| (self.environment_name(), f))
            .chain(self.connections.parked.iter().flat_map(|(id, p)| {
                let name = self.host_label(id.as_deref());
                p.files.tabs.iter().map(move |f| (name, f))
            }))
    }

    fn host_label(&self, id: Option<&str>) -> &str {
        id.map_or("This computer", |id| {
            self.connections
                .find(id)
                .map_or("Remote environment", Environment::name)
        })
    }

    pub fn local(&self) -> bool {
        self.target.environment.is_none()
    }

    pub fn selected_environment(&self, host: &Environment) -> bool {
        self.target
            .environment
            .as_deref()
            .map_or(host.primary, |id| id == host.id)
    }

    pub fn environment_name(&self) -> &str {
        self.host_label(self.target.environment.as_deref())
    }

    pub fn show_connections(&mut self) {
        self.close_panel();
        self.connections.page = Page::List;
        self.connections.clear_form();
        self.panel = Panel::Connections;
    }

    pub fn pair_form(&mut self, method: Method, tx: &mut Tx) {
        self.connections.clear_form();
        self.connections.method = method;
        self.connections.page = Page::Pair;
        if method == Method::Ssh {
            self.connections.discovered.clear();
            self.connection_command(json!({"type":"discoverSsh"}));
        }
        tx.focus(
            if method == Method::Link {
                "pair-secret"
            } else {
                "pair-host"
            },
            false,
        );
    }

    pub fn answer_ssh(&mut self, accept: bool) {
        let Some(login) = self.connections.login.as_ref() else {
            return;
        };
        let value = accept.then_some(&self.connections.password.text);
        if value.is_some_and(|v| v.is_empty()) {
            return;
        }
        let request = json!({"type":"answerSsh","id":login.id,"value":value});
        if self
            .command(json!({"action":"connections","request":request}))
            .is_some()
        {
            self.connections.login = None;
            self.connections.password = TextEdit::new("").secure();
        }
    }

    pub fn pair(&mut self) {
        let c = &self.connections;
        let secret = c.secret.text.trim();
        if c.request.is_some() {
            return;
        }
        let host = c.host.text.trim();
        let request = match c.method {
            Method::Link if !secret.is_empty() => json!({"type":"pair","pairingUrl":secret}),
            Method::Code if !secret.is_empty() && !host.is_empty() => {
                let mut body = json!({"type":"pair","host":host,"pairingCode":secret});
                if let Some(id) = &c.expected {
                    body["expectedEnvironmentId"] = json!(id);
                }
                body
            }
            Method::Ssh if !host.is_empty() => json!({"type":"ssh","host":host}),
            _ => return,
        };
        self.connections.secret = TextEdit::new("").secure();
        self.connection_command(request);
    }

    pub fn connection_command(&mut self, request: Value) {
        if self.connections.request.is_some() {
            return;
        }
        if (request["type"] == "forget"
            || (request["type"] == "enable" && request["enabled"] == false))
            && request["environmentId"]
                .as_str()
                .is_some_and(|id| self.windows.on_host(id))
        {
            self.connections.error =
                Some("Close the thread windows on this environment first.".into());
            return;
        }
        let switching = request["type"] == "switch";
        if switching && self.action_in_progress() {
            self.connections.error =
                Some("Wait for the current action to finish before switching.".into());
            return;
        }
        if request["type"] == "forget"
            && let Some(id) = request["environmentId"].as_str()
            && self
                .connections
                .parked
                .get(&Some(id.to_owned()))
                .is_some_and(|p| p.files.tabs.iter().any(Editor::dirty))
        {
            self.connections.error =
                Some("Save or close the edited files on that environment first.".into());
            return;
        }
        self.connections.error = None;
        if let Some(id) = self.command(json!({"action":"connections","request":request})) {
            self.connections.request = Some(id);
            self.connections.switching = switching;
        } else {
            self.connections.error = self.error.take();
        }
    }

    pub fn connection_result(&mut self, paired: Option<String>, error: Option<String>) {
        self.connections.stop_request();
        if self.panel == Panel::Incoming {
            self.inbox.error = error;
            return;
        }
        if self.panel != Panel::Connections {
            self.error = error;
            return;
        }
        self.connections.error = error;
        if self.connections.error.is_some() {
            return;
        }
        if let Some(id) = paired {
            self.connections.clear_form();
            self.connections.page = Page::Manage(id);
        } else if matches!(self.connections.page, Page::Forget(_)) {
            self.connections.page = Page::List;
        }
    }

    pub fn enter_environment(&mut self, id: Option<String>, tx: &mut Tx) {
        self.inbox.reset_host();
        self.connections.stop_request();
        self.connections.clear_form();
        self.connections.page = Page::List;
        self.private_input = Default::default();
        self.peers = Default::default();
        self.tasks = Default::default();
        self.workflows = Default::default();
        self.moves = Default::default();
        self.projects_form = Default::default();
        self.capture.reset();
        self.usage.reset();
        self.panel = Panel::Closed;
        if self.target.environment == id {
            return;
        }
        self.alerts.dismiss_all();
        self.alerts.toast = None;
        // Before the target moves, so the read is released on the machine that holds it.
        self.release_forge();
        let left = self.selected_environment_id().map(str::to_owned);
        self.server_updates.left(left.as_deref());
        self.project_scripts = Default::default();
        self.mcp_servers = Default::default();
        self.storage = Default::default();
        self.diagnostics = Default::default();
        let previous = self.target.environment.clone();
        if !self.target.project.is_empty() {
            self.drafts
                .insert(self.target.clone(), std::mem::take(&mut self.draft));
            self.connections
                .recent
                .insert(previous.clone(), self.target.clone());
        }
        if let Some(resume) = self.profile.resume.take() {
            self.connections.recent.insert(previous.clone(), resume);
        }
        self.terminal.suspend();
        self.files.suspend();
        let height = self.terminal.height;
        let review = self.fresh_review();
        self.connections.parked.insert(
            previous,
            Parked {
                files: std::mem::take(&mut self.files),
                terminal: std::mem::take(&mut self.terminal),
                collapsed: std::mem::take(&mut self.collapsed),
                commit: review.message,
                cwd: review.cwd,
            },
        );
        if let Some(parked) = self.connections.parked.remove(&id) {
            self.files = parked.files;
            self.terminal = parked.terminal;
            self.collapsed = parked.collapsed;
            self.review.message = parked.commit;
            self.review.cwd = parked.cwd;
        }
        self.terminal.height = height;
        self.profile.resume = self.connections.recent.remove(&id);
        self.target = Target {
            environment: id,
            ..Default::default()
        };
        self.workspace = Default::default();
        self.library = Default::default();
        self.draft = Default::default();
        self.details = Default::default();
        self.tools.active = None;
        self.tools.maximized = false;
        self.checkpoints = Default::default();
        self.browser = Default::default();
        self.preview = None;
        self.catalog = Default::default();
        self.catalog_target = None;
        self.checking_paths.clear();
        self.references = Default::default();
        self.suggestion = Default::default();
        self.providers.clear();
        self.provider_settings = Default::default();
        self.fresh_context = false;
        self.default_model = None;
        self.default_access = "approval-required".into();
        self.draft_defaults = None;
        self.dispatch = "auto".into();
        self.archived = false;
        self.live = false;
        self.connections.failure = None;
        self.connection = "connecting".into();
        self.error = None;
        self.field.clear();
        self.feedback.clear();
        self.answer.clear();
        self.search.clear();
        self.profile_changed();
        tx.focus("composer", false);
    }
}
