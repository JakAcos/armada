use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

const FIRST_DAYS: u32 = 8;

#[derive(Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Control {
    Switch { on: bool },
    Days { days: Option<u32> },
    Choice { value: String, options: Vec<Choice> },
}

#[derive(Deserialize)]
pub struct Rule {
    pub key: String,
    pub title: String,
    pub description: String,
    pub locked: Option<String>,
    pub control: Control,
}

#[derive(Deserialize)]
pub struct Rules {
    pub notice: Option<String>,
    pub rules: Vec<Rule>,
    pub advanced: Vec<Rule>,
    #[serde(default)]
    pub retention: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRules {
    #[serde(flatten)]
    pub rules: Rules,
    pub mode: String,
    pub mode_note: String,
    pub mode_locked: Option<String>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub title: String,
    pub reason: String,
    pub failed: bool,
    pub project: Option<String>,
    pub folder: Option<String>,
    pub thread: Option<String>,
    pub size: Option<String>,
}

#[derive(Deserialize)]
pub struct Report {
    pub summary: String,
    pub entries: Vec<Entry>,
    pub note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleanup {
    pub allowed: bool,
    pub has_rules: bool,
    pub note: Option<String>,
    pub finished_at: Option<f64>,
    pub detail: String,
    pub report: Option<Report>,
}

#[derive(Deserialize)]
pub struct Database {
    pub note: String,
    pub command: String,
    pub failure: Option<String>,
}

#[derive(Deserialize)]
pub struct View {
    pub writable: bool,
    pub reason: Option<String>,
    pub environment: Rules,
    pub project: Option<ProjectRules>,
    pub cleanup: Option<Cleanup>,
    pub database: Option<Database>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    view: Option<View>,
    #[serde(default)]
    saved: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct StorageSettings {
    watch: Option<u64>,
    project_id: Option<String>,
    pub view: Option<View>,
    pub project: bool,
    pub advanced: bool,
    pub last_run: bool,
    pub drafts: HashMap<String, TextEdit>,
    pub pending: Option<(u64, String)>,
    pub running: Option<u64>,
    pub confirming: bool,
    pub error: Option<String>,
}

impl StorageSettings {
    pub fn writable(&self) -> bool {
        self.view.as_ref().is_some_and(|v| v.writable)
    }

    /// The rules the panel edits: the project's own while it shows the project.
    pub fn scope(&self) -> Option<&Rules> {
        let view = self.view.as_ref()?;
        match (&view.project, self.project) {
            (Some(project), true) => Some(&project.rules),
            _ => Some(&view.environment),
        }
    }

    fn rule(&self, key: &str) -> Option<&Rule> {
        let rules = self.scope()?;
        rules
            .rules
            .iter()
            .chain(&rules.advanced)
            .chain(&rules.retention)
            .find(|r| r.key == key)
    }
}

/// How long ago a cleanup finished, as the web says it.
pub fn ago(finished_at: f64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0., |d| d.as_millis() as f64);
    let minutes = ((now - finished_at).max(0.) / 60_000.).floor() as u64;
    match minutes {
        0 => "just now".into(),
        1..60 => format!("{minutes}m ago"),
        60..1440 => format!("{}h ago", minutes / 60),
        _ => format!("{}d ago", minutes / 1440),
    }
}

impl State {
    pub fn show_storage(&mut self) {
        self.close_panel();
        self.panel = Panel::Storage;
        let project = Some(self.target.project.clone()).filter(|p| !p.is_empty());
        let mut request = json!({"type":"observe"});
        if let Some(id) = &project {
            request["projectId"] = json!(id);
        }
        self.storage.project_id = project;
        self.storage.watch = self.storage_command(request);
    }

    fn storage_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"storageSettings","request":request}))
    }

    pub fn release_storage(&mut self) {
        let old = std::mem::take(&mut self.storage);
        self.release(old.watch);
    }

    pub fn storage_scope(&mut self, project: bool) {
        let storage = &mut self.storage;
        if storage.pending.is_some() || storage.project == project {
            return;
        }
        storage.project = project;
        storage.drafts.clear();
        storage.error = None;
        storage.confirming = false;
    }

    fn send_storage(&mut self, key: &str, request: Value) {
        let storage = &self.storage;
        if storage.pending.is_some() || !storage.writable() || !self.live {
            return;
        }
        let id = self.storage_command(request);
        let storage = &mut self.storage;
        storage.error = None;
        match id {
            Some(id) => storage.pending = Some((id, key.into())),
            None => storage.error = self.error.take(),
        }
    }

    fn set_storage(&mut self, key: &str, value: Value) {
        if self
            .storage
            .rule(key)
            .is_none_or(|rule| rule.locked.is_some())
        {
            return;
        }
        let mut request = json!({"type":"set","change":{"key":key,"value":value}});
        if self.storage.project
            && let Some(id) = &self.storage.project_id
        {
            request["projectId"] = json!(id);
        }
        self.send_storage(key, request);
    }

    /// Switches a rule. A day rule switched on only opens its age, since saving one can start a cleanup.
    pub fn toggle_storage_rule(&mut self, key: &str, tx: &mut Tx) {
        let Some(rule) = self.storage.rule(key) else {
            return;
        };
        match rule.control {
            Control::Switch { on } => self.set_storage(key, json!(!on)),
            Control::Days { days } => {
                if self.storage.drafts.remove(key).is_some() && days.is_none() {
                    return;
                }
                if days.is_some() {
                    self.set_storage(key, Value::Null);
                } else {
                    self.edit_storage_days(key, tx);
                }
            }
            Control::Choice { .. } => {}
        }
    }

    pub fn edit_storage_days(&mut self, key: &str, tx: &mut Tx) {
        let storage = &self.storage;
        let Some(Rule {
            control: Control::Days { days },
            locked: None,
            ..
        }) = storage.rule(key)
        else {
            return;
        };
        if !storage.writable() || storage.pending.is_some() {
            return;
        }
        let text = days.unwrap_or(FIRST_DAYS).to_string();
        self.storage.drafts.insert(key.into(), TextEdit::new(&text));
        tx.focus(format!("storage-days-{key}"), false);
    }

    pub fn save_storage_days(&mut self, key: &str) {
        let Some(draft) = self.storage.drafts.get(key) else {
            return;
        };
        let saved = match self.storage.rule(key).map(|r| &r.control) {
            Some(Control::Days { days }) => *days,
            _ => None,
        };
        match draft.text.trim().parse::<u32>() {
            Ok(days) if saved == Some(days) => {
                self.storage.drafts.remove(key);
            }
            Ok(days) => self.set_storage(key, json!(days)),
            Err(_) => self.storage.error = Some("Enter a whole number of days.".into()),
        }
    }

    pub fn choose_storage(&mut self, key: &str, value: &str) {
        self.set_storage(key, json!(value));
    }

    pub fn storage_mode(&mut self, mode: &str) {
        let Some(project) = self.storage.view.as_ref().and_then(|v| v.project.as_ref()) else {
            return;
        };
        if project.mode == mode || project.mode_locked.is_some() || project.rules.notice.is_some() {
            return;
        }
        let Some(id) = self.storage.project_id.clone() else {
            return;
        };
        self.send_storage("mode", json!({"type":"mode","projectId":id,"mode":mode}));
    }

    /// Deletes worktrees, so the first press only asks.
    pub fn run_storage_cleanup(&mut self) {
        let storage = &mut self.storage;
        let ready = storage
            .view
            .as_ref()
            .and_then(|v| v.cleanup.as_ref())
            .is_some_and(|c| c.allowed && c.has_rules);
        if !ready || storage.running.is_some() || !self.live {
            return;
        }
        if !storage.confirming {
            storage.confirming = true;
            return;
        }
        storage.confirming = false;
        storage.error = None;
        let id = self.storage_command(json!({"type":"run"}));
        let storage = &mut self.storage;
        match id {
            Some(id) => storage.running = Some(id),
            None => storage.error = self.error.take(),
        }
    }

    pub fn storage_failed(&mut self, id: u64, error: Option<&str>) -> bool {
        let storage = &mut self.storage;
        if storage.running == Some(id) {
            storage.running = None;
        } else if storage.pending.as_ref().is_some_and(|(p, _)| *p == id) {
            storage.pending = None;
        } else {
            return false;
        }
        storage.error = error.map(str::to_owned);
        true
    }

    pub fn storage_reply(&mut self, reply: Reply) {
        let storage = &mut self.storage;
        if storage.watch == Some(reply.id) {
            if let Some(view) = reply.view {
                storage.view = Some(view);
            }
            if storage.view.as_ref().is_some_and(|v| v.project.is_none()) {
                storage.project = false;
            }
            if !storage.writable() {
                storage.drafts.clear();
            }
        } else if storage.running == Some(reply.id) {
            storage.running = None;
            storage.error = reply.error;
            storage.last_run = true;
        } else if let Some((_, key)) = storage.pending.take_if(|(pending, _)| *pending == reply.id)
        {
            storage.error = reply.error;
            if reply.saved {
                storage.drafts.remove(&key);
            }
        }
    }
}
