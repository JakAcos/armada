use crate::connections::Page;
use crate::state::State;
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Progress {
    Idle,
    Running {
        stage: String,
        target_version: String,
    },
    Failed {
        message: String,
    },
}

#[derive(Deserialize)]
pub struct Copy {
    pub command: String,
    pub label: String,
    pub hint: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub server_version: String,
    pub target_version: String,
    #[serde(default)]
    pub update: bool,
    pub confirm: Option<String>,
    pub copy: Option<Copy>,
    pub note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub environment_id: String,
    pub offer: Option<Offer>,
    pub progress: Progress,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub environment_id: String,
    pub id: Option<u64>,
    pub progress: Option<Progress>,
    pub updated: Option<String>,
    pub error: Option<String>,
}

struct Request {
    environment: String,
    /// Runs in the bridge session instead of the selected environment's workspace.
    outdated: bool,
}

#[derive(Default)]
pub struct ServerUpdates {
    offer: Option<(String, Offer)>,
    progress: HashMap<String, Progress>,
    pending: HashMap<u64, Request>,
    pub confirming: Option<String>,
    dismissed: HashSet<String>,
    done: Option<(String, String)>,
}

pub fn stage_label(stage: &str) -> &'static str {
    if stage == "resuming" {
        "Restarting…"
    } else {
        "Downloading…"
    }
}

impl ServerUpdates {
    pub fn offer(&self, environment: &str) -> Option<&Offer> {
        self.offer
            .as_ref()
            .filter(|(id, _)| id == environment)
            .map(|(_, offer)| offer)
    }

    pub fn busy(&self, environment: &str) -> bool {
        self.pending.values().any(|r| r.environment == environment)
            || matches!(
                self.progress.get(environment),
                Some(Progress::Running { .. })
            )
    }

    pub fn running(&self, environment: &str) -> Option<&Progress> {
        self.progress
            .get(environment)
            .filter(|p| matches!(p, Progress::Running { .. }))
    }

    pub fn failure(&self, environment: &str) -> Option<&str> {
        match self.progress.get(environment) {
            Some(Progress::Failed { message }) => Some(message),
            _ => None,
        }
    }

    /// The status area hides a dismissed failure; Connections and the palette still offer it.
    pub fn notice_failure(&self, environment: &str) -> Option<&str> {
        self.failure(environment)
            .filter(|_| !self.dismissed.contains(environment))
    }

    pub fn done(&self, environment: &str) -> Option<&str> {
        self.done
            .as_ref()
            .filter(|(id, _)| id == environment)
            .map(|(_, version)| version.as_str())
    }

    fn set(&mut self, environment: String, progress: Progress) {
        if progress == Progress::Idle {
            self.progress.remove(&environment);
            return;
        }
        if matches!(progress, Progress::Running { .. }) {
            self.dismissed.remove(&environment);
        }
        self.progress.insert(environment, progress);
    }

    /// The workspace that ran the selected environment's update closed, which stops it.
    pub fn left(&mut self, environment: Option<&str>) {
        self.offer = None;
        self.confirming = None;
        self.done = None;
        let Some(environment) = environment else {
            return;
        };
        self.pending
            .retain(|_, r| r.outdated || r.environment != environment);
        if !self.pending.values().any(|r| r.environment == environment) {
            self.progress
                .retain(|id, p| id != environment || !matches!(p, Progress::Running { .. }));
        }
    }

    /// Nothing the old bridge was running can report back.
    pub fn server_gone(&mut self) {
        self.offer = None;
        self.confirming = None;
        self.pending.clear();
        self.progress
            .retain(|_, p| !matches!(p, Progress::Running { .. }));
    }
}

impl State {
    pub fn selected_environment_id(&self) -> Option<&str> {
        self.target.environment.as_deref().or_else(|| {
            self.connections
                .hosts
                .iter()
                .find(|h| h.primary)
                .map(|h| h.id.as_str())
        })
    }

    pub fn update_server(&mut self, environment: String, confirmed: bool) {
        let updates = &self.server_updates;
        if updates.busy(&environment) || self.windows.detached() {
            return;
        }
        let outdated = self
            .connections
            .find(&environment)
            .is_some_and(|h| h.outdated);
        if !outdated {
            let Some(offer) = updates.offer(&environment).filter(|o| o.update) else {
                return;
            };
            if offer.confirm.is_some() && !confirmed {
                self.server_updates.confirming = Some(environment);
                return;
            }
        }
        let kind = if outdated { "updateOutdated" } else { "update" };
        let request = json!({"type":kind,"environmentId":environment});
        let Some(id) = self.command(json!({"action":"serverUpdate","request":request})) else {
            return;
        };
        let updates = &mut self.server_updates;
        updates.confirming = None;
        updates.done = None;
        updates.dismissed.remove(&environment);
        updates.progress.remove(&environment);
        updates.pending.insert(
            id,
            Request {
                environment,
                outdated,
            },
        );
    }

    pub fn dismiss_server_update(&mut self, environment: &str) {
        let updates = &mut self.server_updates;
        updates.dismissed.insert(environment.to_owned());
        updates.done.take_if(|(id, _)| id == environment);
    }

    pub fn server_version(&mut self, version: Version) {
        let updates = &mut self.server_updates;
        let id = version.environment_id;
        updates.offer = version.offer.map(|offer| (id.clone(), offer));
        if updates.offer.as_ref().is_none_or(|(_, o)| !o.update) {
            updates.confirming.take_if(|c| *c == id);
        }
        updates.set(id, version.progress);
    }

    pub fn server_update_reply(&mut self, reply: Reply) {
        let updates = &mut self.server_updates;
        let environment = reply.environment_id;
        let Some(id) = reply.id else {
            if let Some(progress) = reply.progress {
                updates.set(environment, progress);
            }
            return;
        };
        if updates.pending.remove(&id).is_none() {
            return;
        }
        if let Some(version) = reply.updated {
            updates.progress.remove(&environment);
            updates.done = Some((environment, version));
        } else if let Some(message) = reply.error
            && updates.failure(&environment).is_none()
        {
            updates.set(environment, Progress::Failed { message });
        } else if updates.running(&environment).is_some() {
            updates.progress.remove(&environment);
        }
    }

    /// Where Rune offers the selected environment's update: its row in Connections.
    pub fn show_server_update(&mut self) {
        let Some(id) = self.selected_environment_id().map(str::to_owned) else {
            return self.show_connections();
        };
        self.show_connections();
        self.connections.page = Page::Manage(id);
    }

    /// Opens the environment's Connections page, where a confirmation would appear, and starts.
    pub fn start_server_update(&mut self) {
        self.show_server_update();
        if let Some(id) = self.selected_environment_id().map(str::to_owned) {
            self.update_server(id, false);
        }
    }

    /// Whether the selected environment has anything to say about its server version.
    pub fn server_update_offered(&self) -> bool {
        let Some(id) = self.selected_environment_id() else {
            return false;
        };
        let updates = &self.server_updates;
        updates.offer(id).is_some()
            || updates.failure(id).is_some()
            || self.connections.find(id).is_some_and(|h| h.outdated)
    }

    /// Whether this window can do something about it: update, retry or copy a command.
    pub fn server_update_actionable(&self) -> bool {
        let Some(id) = self.selected_environment_id() else {
            return false;
        };
        !self.windows.detached()
            && (self.connections.find(id).is_some_and(|h| h.outdated)
                || self
                    .server_updates
                    .offer(id)
                    .is_some_and(|o| o.update || o.copy.is_some()))
    }
}
