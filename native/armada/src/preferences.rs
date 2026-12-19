use crate::state::{Panel, State};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Row {
    pub key: String,
    pub group: String,
    pub title: String,
    pub note: Option<String>,
    pub confirm: Option<String>,
    pub blocked: Option<String>,
    pub enabled: bool,
    pub writable: bool,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    rows: Option<Vec<Row>>,
    error: Option<String>,
}

#[derive(Default)]
pub struct Preferences {
    pub watch: Option<u64>,
    pub pending: Option<u64>,
    pub rows: Option<Vec<Row>>,
    pub warning: Option<(String, bool)>,
    pub error: Option<String>,
}

impl Preferences {
    pub fn confirming(&self, row: &Row) -> bool {
        self.warning
            .as_ref()
            .is_some_and(|(key, old)| key == &row.key && *old == row.enabled)
    }
}

impl State {
    pub fn show_preferences(&mut self, tx: &mut rune::Tx) {
        self.close_panel();
        let Some(id) = self.command(json!({"action":"preferences","request":{"type":"observe"}}))
        else {
            return;
        };
        self.field.clear();
        self.picker_key = None;
        self.panel = Panel::Preferences;
        self.preferences.watch = Some(id);
        tx.focus("panel-field", false);
    }

    pub fn toggle_preference(&mut self, key: &str, previous: bool, confirm: bool) {
        let form = &mut self.preferences;
        if self.panel != Panel::Preferences || form.pending.is_some() || !self.live {
            return;
        }
        let Some(row) = form.rows.iter().flatten().find(|row| row.key == key) else {
            return;
        };
        if !row.writable || row.enabled != previous {
            return;
        }
        if row.confirm.is_some() && !(confirm && form.confirming(row)) {
            form.warning = Some((key.into(), previous));
            return;
        }
        form.warning = None;
        form.error = None;
        self.preferences.pending = self.command(json!({"action":"preferences","request":{"type":"toggle","key":key,"previous":previous}}));
    }

    pub fn preferences_reply(&mut self, reply: Reply) {
        let form = &mut self.preferences;
        if form.watch == Some(reply.id) {
            if !reply
                .rows
                .iter()
                .flatten()
                .any(|row| row.writable && form.confirming(row))
            {
                form.warning = None;
            }
            form.rows = reply.rows;
        } else if form.pending == Some(reply.id) {
            form.pending = None;
            if self.panel == Panel::Preferences {
                form.error = reply.error;
            } else if reply.error.is_some() {
                self.error = reply.error;
            }
        }
    }
}
