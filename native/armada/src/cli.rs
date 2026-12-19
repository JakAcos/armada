use crate::state::{Panel, State};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize)]
pub struct PathSetup {
    pub file: String,
    pub added: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub supported: bool,
    pub installed_path: Option<String>,
    pub on_path: bool,
    pub launcher_path: Option<String>,
    pub path_setup: Option<PathSetup>,
    pub shadowed_by: Option<String>,
    pub wsl_distro: Option<String>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub state: Option<Status>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    State,
    Install,
    Uninstall,
    AddToPath,
}

#[derive(Default)]
pub struct Cli {
    pending: Option<(u64, Action)>,
    pub info: Option<Status>,
    pub error: Option<String>,
}

impl Cli {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn saving(&self) -> bool {
        self.pending
            .is_some_and(|(_, action)| action != Action::State)
    }

    pub fn receive(&mut self, reply: Reply) {
        if self.pending.take_if(|(id, _)| *id == reply.id).is_none() {
            return;
        }
        self.error = reply.error;
        if let Some(info) = reply.state {
            self.info = Some(info);
        }
    }
}

impl State {
    pub fn show_cli(&mut self) {
        if !self.local() || self.windows.detached() || self.cli.saving() {
            return;
        }
        self.close_panel();
        self.panel = Panel::Cli;
        self.cli_action(Action::State);
    }

    pub fn cli_action(&mut self, action: Action) {
        if !self.local() || self.panel != Panel::Cli || self.cli.busy() {
            return;
        }
        self.cli.error = None;
        let request = self.command(json!({"action":"cli","request":action}));
        if let Some(id) = request {
            self.cli.pending = Some((id, action));
        } else {
            self.cli.error = self.error.take();
        }
    }
}
