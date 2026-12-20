use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Variable {
    name: String,
    value: String,
    sensitive: bool,
    saved_as: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct Form {
    name: String,
    kind: String,
    command: String,
    args: String,
    url: String,
    variables: Vec<Variable>,
}

#[derive(Deserialize)]
pub struct Server {
    pub name: String,
    pub summary: String,
    pub enabled: bool,
    pub locked: Option<String>,
    pub status: Option<String>,
    form: Form,
}

#[derive(Deserialize)]
pub struct Agent {
    pub name: String,
    pub from: String,
    pub detail: String,
    pub state: String,
    dropped: Vec<String>,
    form: Option<Form>,
}

#[derive(Deserialize)]
pub struct Agents {
    pub error: Option<String>,
    pub rows: Option<Vec<Agent>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub writable: bool,
    pub reason: Option<String>,
    pub add_locked: Option<String>,
    pub servers: Vec<Server>,
    pub agents: Option<Agents>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    view: Option<View>,
    #[serde(default)]
    saved: bool,
    error: Option<String>,
}

#[derive(Clone, PartialEq)]
pub enum Mode {
    Add,
    Edit(String),
    Import(String),
}

pub struct VariableEdit {
    pub name: TextEdit,
    pub value: TextEdit,
    pub saved_as: Option<String>,
}

impl VariableEdit {
    fn new(name: &str, value: &str, sensitive: bool, saved_as: Option<String>) -> Self {
        let mut value = TextEdit::new(value);
        value.set_secure(sensitive);
        Self {
            name: TextEdit::new(name),
            value,
            saved_as,
        }
    }

    /// A value the environment holds as a secret, left empty so the save keeps it.
    pub fn keeps_saved(&self) -> bool {
        self.saved_as.is_some() && self.value.text.is_empty()
    }
}

pub struct Editor {
    pub mode: Mode,
    pub name: TextEdit,
    pub http: bool,
    pub command: TextEdit,
    pub args: TextEdit,
    pub url: TextEdit,
    pub variables: Vec<VariableEdit>,
    pub dropped: Vec<String>,
    pub removing: bool,
}

#[derive(Default)]
pub struct McpServers {
    watch: Option<u64>,
    pub view: Option<View>,
    pub editor: Option<Editor>,
    pub pending: Option<u64>,
    pub error: Option<String>,
}

impl McpServers {
    pub fn writable(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.writable)
    }

    pub fn server(&self, name: &str) -> Option<&Server> {
        self.view.as_ref()?.servers.iter().find(|s| s.name == name)
    }
}

impl State {
    pub fn show_mcp_servers(&mut self) {
        self.close_panel();
        self.panel = Panel::McpServers;
        self.mcp_servers.watch = self.mcp_command(json!({"type":"observe"}));
    }

    fn mcp_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"mcpServers","request":request}))
    }

    pub fn release_mcp_servers(&mut self) {
        let old = std::mem::take(&mut self.mcp_servers);
        self.release(old.watch);
    }

    fn send_mcp(&mut self, request: Value) {
        if self.mcp_servers.pending.is_some() || !self.mcp_servers.writable() {
            return;
        }
        self.mcp_servers.error = None;
        self.mcp_servers.pending = self.mcp_command(request);
        if self.mcp_servers.pending.is_none() {
            self.mcp_servers.error = self.error.take();
        }
    }

    pub fn toggle_mcp_server(&mut self, name: &str) {
        let Some(server) = self.mcp_servers.server(name) else {
            return;
        };
        if server.locked.is_some() {
            return;
        }
        let request = json!({"type":"toggle","name":name,"enabled":!server.enabled});
        self.send_mcp(request);
    }

    pub fn edit_mcp_server(&mut self, mode: Mode, tx: &mut Tx) {
        let mcp = &self.mcp_servers;
        if !mcp.writable() || mcp.pending.is_some() {
            return;
        }
        let (form, dropped) = match &mode {
            Mode::Add => (None, Vec::new()),
            Mode::Edit(name) => match mcp.server(name) {
                Some(server) if server.locked.is_none() => (Some(server.form.clone()), Vec::new()),
                _ => return,
            },
            Mode::Import(name) => {
                let agent = mcp
                    .view
                    .as_ref()
                    .and_then(|v| v.agents.as_ref()?.rows.as_ref())
                    .and_then(|rows| rows.iter().find(|a| &a.name == name));
                match agent {
                    Some(Agent {
                        form: Some(form),
                        dropped,
                        ..
                    }) => (Some(form.clone()), dropped.clone()),
                    _ => return,
                }
            }
        };
        let text = |pick: fn(&Form) -> &str| TextEdit::new(form.as_ref().map_or("", pick));
        let editor = Editor {
            name: text(|f| &f.name),
            http: form.as_ref().is_some_and(|f| f.kind == "http"),
            command: text(|f| &f.command),
            args: text(|f| &f.args),
            url: text(|f| &f.url),
            variables: form
                .iter()
                .flat_map(|f| &f.variables)
                .map(|v| VariableEdit::new(&v.name, &v.value, v.sensitive, v.saved_as.clone()))
                .collect(),
            dropped,
            removing: false,
            mode,
        };
        let focus = match (&editor.mode, editor.http) {
            (Mode::Edit(_), true) => "mcp-url",
            (Mode::Edit(_), false) => "mcp-command",
            _ => "mcp-name",
        };
        self.mcp_servers.error = None;
        self.mcp_servers.editor = Some(editor);
        tx.focus(focus, false);
    }

    pub fn add_mcp_variable(&mut self, tx: &mut Tx) {
        let Some(editor) = &mut self.mcp_servers.editor else {
            return;
        };
        editor.variables.push(VariableEdit::new("", "", true, None));
        tx.focus(
            format!("mcp-variable-name-{}", editor.variables.len() - 1),
            false,
        );
    }

    pub fn save_mcp_server(&mut self) {
        let Some(editor) = &self.mcp_servers.editor else {
            return;
        };
        let mode = match &editor.mode {
            Mode::Add => json!({"kind":"add"}),
            Mode::Edit(name) => json!({"kind":"edit","name":name}),
            Mode::Import(agent) => json!({"kind":"import","agent":agent}),
        };
        let variables: Vec<_> = editor
            .variables
            .iter()
            .map(|v| {
                let mut variable = json!({"name":v.name.text,"value":v.value.text,
                    "sensitive":v.value.is_secure()});
                if let Some(saved_as) = &v.saved_as {
                    variable["savedAs"] = json!(saved_as);
                }
                variable
            })
            .collect();
        let form = json!({"name":editor.name.text,"kind":if editor.http {"http"} else {"stdio"},
            "command":editor.command.text,"args":editor.args.text,"url":editor.url.text,
            "variables":variables});
        self.send_mcp(json!({"type":"save","mode":mode,"form":form}));
    }

    pub fn remove_mcp_server(&mut self) {
        let Some(editor) = &mut self.mcp_servers.editor else {
            return;
        };
        let Mode::Edit(name) = editor.mode.clone() else {
            return;
        };
        if !editor.removing {
            editor.removing = true;
            return;
        }
        self.send_mcp(json!({"type":"remove","name":name}));
    }

    pub fn mcp_servers_reply(&mut self, reply: Reply) {
        let mcp = &mut self.mcp_servers;
        if mcp.watch == Some(reply.id) {
            if let Some(view) = reply.view {
                mcp.view = Some(view);
            }
            if !mcp.writable() && mcp.pending.is_none() {
                mcp.editor = None;
            }
        } else if mcp.pending == Some(reply.id) {
            mcp.pending = None;
            mcp.error = reply.error;
            if reply.saved {
                mcp.editor = None;
            }
        }
    }
}
