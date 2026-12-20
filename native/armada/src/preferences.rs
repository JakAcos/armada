use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Control {
    Switch {
        on: bool,
    },
    Choice {
        value: String,
        options: Vec<Choice>,
    },
    Number {
        value: Option<u32>,
        unit: String,
        optional: bool,
        start: u32,
    },
    Text {
        value: String,
        placeholder: String,
        multiline: bool,
    },
}

impl Control {
    /// The value as the bridge compares it before a write.
    fn current(&self) -> String {
        match self {
            Control::Switch { on } => on.to_string(),
            Control::Choice { value, .. } | Control::Text { value, .. } => value.clone(),
            Control::Number { value, .. } => value.map(|n| n.to_string()).unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
pub struct Row {
    pub key: String,
    pub group: String,
    pub title: String,
    pub note: Option<String>,
    pub confirm: Option<String>,
    pub blocked: Option<String>,
    pub writable: bool,
    pub control: Control,
}

impl Row {
    pub fn on(&self) -> bool {
        matches!(self.control, Control::Switch { on: true })
    }
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    rows: Option<Vec<Row>>,
    #[serde(default)]
    ok: bool,
    error: Option<String>,
}

/// An open number or text editor and the value it started from.
pub struct Draft {
    pub edit: TextEdit,
    base: String,
}

#[derive(Default)]
pub struct Preferences {
    pub watch: Option<u64>,
    pub pending: Option<(u64, String)>,
    pub rows: Option<Vec<Row>>,
    pub warning: Option<(String, bool)>,
    pub drafts: HashMap<String, Draft>,
    pub error: Option<String>,
}

impl Preferences {
    pub fn confirming(&self, row: &Row) -> bool {
        self.warning
            .as_ref()
            .is_some_and(|(key, old)| key == &row.key && *old == row.on())
    }

    fn row(&self, key: &str) -> Option<&Row> {
        self.rows.iter().flatten().find(|row| row.key == key)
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

    fn writable_preference(&self, key: &str) -> Option<&Row> {
        let form = &self.preferences;
        if self.panel != Panel::Preferences || form.pending.is_some() || !self.live {
            return None;
        }
        form.row(key).filter(|row| row.writable)
    }

    fn send_preference(&mut self, key: &str, request: serde_json::Value) {
        let form = &mut self.preferences;
        form.warning = None;
        form.error = None;
        let id = self.command(json!({"action":"preferences","request":request}));
        self.preferences.pending = id.map(|id| (id, key.to_owned()));
    }

    pub fn toggle_preference(&mut self, key: &str, previous: bool, confirm: bool) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        if !matches!(row.control, Control::Switch { on } if on == previous) {
            return;
        }
        if row.confirm.is_some() && !(confirm && self.preferences.confirming(row)) {
            self.preferences.warning = Some((key.into(), previous));
            return;
        }
        self.send_preference(key, json!({"type":"toggle","key":key,"previous":previous}));
    }

    /// A choice applies on press.
    pub fn choose_preference(&mut self, key: &str, value: &str) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        let Control::Choice {
            value: current,
            options,
        } = &row.control
        else {
            return;
        };
        if current == value || !options.iter().any(|o| o.value == value && !o.disabled) {
            return;
        }
        let previous = current.clone();
        self.send_preference(
            key,
            json!({"type":"set","key":key,"value":value,"previous":previous}),
        );
    }

    pub fn edit_preference(&mut self, key: &str, tx: &mut Tx) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        let text = match &row.control {
            Control::Number { value, start, .. } => value.unwrap_or(*start).to_string(),
            Control::Text { value, .. } => value.clone(),
            _ => return,
        };
        let base = row.control.current();
        let form = &mut self.preferences;
        form.error = None;
        form.drafts.insert(
            key.into(),
            Draft {
                edit: TextEdit::new(&text),
                base,
            },
        );
        tx.focus(format!("preference-input-{key}"), false);
        tx.scroll_into_view_in("preferences-scroll", format!("save-{key}"));
    }

    pub fn cancel_preference(&mut self, key: &str) {
        let form = &mut self.preferences;
        form.drafts.remove(key);
        form.error = None;
    }

    /// Sends nothing until Save, and nothing when the draft matches the saved value.
    pub fn save_preference(&mut self, key: &str) {
        let Some(draft) = self.preferences.drafts.get(key) else {
            return;
        };
        let value = draft.edit.text.trim().to_owned();
        let previous = draft.base.clone();
        if self.writable_preference(key).is_none() {
            return;
        }
        if value == previous {
            self.preferences.drafts.remove(key);
            return;
        }
        self.send_preference(
            key,
            json!({"type":"set","key":key,"value":value,"previous":previous}),
        );
    }

    /// Turns off a number that can be off; turning one on only opens its editor.
    pub fn switch_preference_number(&mut self, key: &str, tx: &mut Tx) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        let Control::Number {
            value,
            optional: true,
            ..
        } = row.control
        else {
            return;
        };
        if self.preferences.drafts.remove(key).is_some() && value.is_none() {
            return;
        }
        match value {
            Some(n) => self.send_preference(
                key,
                json!({"type":"set","key":key,"value":"","previous":n.to_string()}),
            ),
            None => self.edit_preference(key, tx),
        }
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
            let rows = &form.rows;
            form.drafts.retain(|key, _| {
                rows.iter()
                    .flatten()
                    .any(|row| &row.key == key && row.writable)
            });
        } else if let Some((_, key)) = form.pending.take_if(|(id, _)| *id == reply.id) {
            if reply.ok {
                form.drafts.remove(&key);
            }
            if self.panel == Panel::Preferences {
                form.error = reply.error;
            } else if reply.error.is_some() {
                self.error = reply.error;
            }
        }
    }
}
