use crate::protocol::{Model, ModelInfo, Provider};
use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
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
    /// A model chosen from the providers this app already lists, filtered by the bridge.
    Model {
        value: String,
        selection: Option<Model>,
        label: String,
        /// The way back to nothing chosen, while something is.
        unset: Option<String>,
        accepts: Vec<Accept>,
    },
}

/// A provider a model setting accepts, and the models of it the setting refuses.
#[derive(Deserialize)]
pub struct Accept {
    pub id: String,
    pub skip: Vec<String>,
}

impl Control {
    /// The listed providers and models this setting accepts.
    pub fn offered<'a>(
        &'a self,
        providers: &'a [Provider],
    ) -> impl Iterator<Item = (&'a Provider, Vec<&'a ModelInfo>)> {
        let accepts = match self {
            Control::Model { accepts, .. } => accepts.as_slice(),
            _ => &[],
        };
        providers.iter().filter_map(move |provider| {
            let accept = accepts.iter().find(|a| a.id == provider.id)?;
            let models = provider
                .models
                .iter()
                .filter(|m| !accept.skip.contains(&m.slug))
                .collect();
            Some((provider, models))
        })
    }
}

impl Control {
    /// The value as the bridge compares it before a write.
    fn current(&self) -> String {
        match self {
            Control::Switch { on } => on.to_string(),
            Control::Choice { value, .. }
            | Control::Text { value, .. }
            | Control::Model { value, .. } => value.clone(),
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
    /// In a project: where the value comes from, and whether the project overrides it.
    pub source: Option<String>,
    #[serde(default)]
    pub overridden: bool,
    pub control: Control,
}

impl Row {
    pub fn on(&self) -> bool {
        matches!(self.control, Control::Switch { on: true })
    }
}

/// The rows one project can override, or why this environment cannot store them.
#[derive(Deserialize)]
pub struct Project {
    pub notice: Option<String>,
    pub rows: Vec<Row>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    rows: Option<Vec<Row>>,
    project: Option<Project>,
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
    pub project_view: Option<Project>,
    project_id: Option<String>,
    /// Shows the selected project's values instead of the whole environment's.
    pub project: bool,
    pub warning: Option<(String, bool)>,
    pub drafts: HashMap<String, Draft>,
    /// The model row whose list is open, and its search.
    pub choosing: Option<(String, TextEdit)>,
    pub error: Option<String>,
}

impl Preferences {
    pub fn confirming(&self, row: &Row) -> bool {
        self.warning
            .as_ref()
            .is_some_and(|(key, old)| key == &row.key && *old == row.on())
    }

    /// The rows the panel shows: the project's while it shows the project.
    pub fn shown(&self) -> Option<&Vec<Row>> {
        match (&self.project_view, self.project) {
            (Some(project), true) => Some(&project.rows),
            _ => self.rows.as_ref(),
        }
    }

    fn row(&self, key: &str) -> Option<&Row> {
        self.shown()
            .into_iter()
            .flatten()
            .find(|row| row.key == key)
    }

    fn scoped(&self, mut request: Value) -> Value {
        if self.project
            && let Some(id) = &self.project_id
        {
            request["projectId"] = json!(id);
        }
        request
    }
}

impl State {
    pub fn show_preferences(&mut self, tx: &mut rune::Tx) {
        self.close_panel();
        let project = Some(self.target.project.clone()).filter(|p| !p.is_empty());
        let mut request = json!({"type":"observe"});
        if let Some(id) = &project {
            request["projectId"] = json!(id);
        }
        let Some(id) = self.command(json!({"action":"preferences","request":request})) else {
            return;
        };
        self.field.clear();
        self.picker_key = None;
        self.panel = Panel::Preferences;
        self.preferences.watch = Some(id);
        self.preferences.project_id = project;
        tx.focus("panel-field", false);
    }

    pub fn preferences_scope(&mut self, project: bool) {
        let form = &mut self.preferences;
        if form.pending.is_some() || form.project == project || form.project_view.is_none() {
            return;
        }
        form.project = project;
        form.drafts.clear();
        form.choosing = None;
        form.warning = None;
        form.error = None;
        self.picker_key = None;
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
        let request = form.scoped(request);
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

    /// Opens or closes the model list of one row.
    pub fn choose_model_preference(&mut self, key: &str, tx: &mut Tx) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        if !matches!(row.control, Control::Model { .. }) {
            return;
        }
        let form = &mut self.preferences;
        form.error = None;
        if form.choosing.take_if(|(open, _)| open == key).is_some() {
            return;
        }
        form.choosing = Some((key.into(), TextEdit::new("")));
        tx.focus(format!("model-search-{key}"), false);
        tx.scroll_into_view_in("preferences-scroll", format!("setting-{key}"));
    }

    /// Sends the listed model; the bridge checks it against what the setting accepts.
    pub fn pick_model_preference(&mut self, key: &str, model: &Model) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        let Control::Model {
            value, selection, ..
        } = &row.control
        else {
            return;
        };
        let listed = row.control.offered(&self.providers).any(|(p, models)| {
            p.id == model.instance_id && models.iter().any(|m| m.slug == model.model)
        });
        let same = selection
            .as_ref()
            .is_some_and(|s| s.instance_id == model.instance_id && s.model == model.model);
        if !listed || same {
            self.preferences.choosing = None;
            return;
        }
        let previous = value.clone();
        self.preferences.choosing = None;
        self.send_preference(
            key,
            json!({"type":"model","key":key,"previous":previous,
                "selection":{"instanceId":model.instance_id,"model":model.model}}),
        );
    }

    /// Goes back to nothing chosen, for a setting that can be unset.
    pub fn unset_model_preference(&mut self, key: &str) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        let Control::Model {
            value,
            unset: Some(_),
            ..
        } = &row.control
        else {
            return;
        };
        let previous = value.clone();
        self.preferences.choosing = None;
        self.send_preference(key, json!({"type":"model","key":key,"previous":previous}));
    }

    /// Drops this project's override of one row, so it follows the environment again.
    pub fn clear_preference(&mut self, key: &str) {
        let Some(row) = self.writable_preference(key) else {
            return;
        };
        if !self.preferences.project || !row.overridden {
            return;
        }
        let previous = row.control.current();
        self.preferences.drafts.remove(key);
        self.preferences.choosing = None;
        self.send_preference(key, json!({"type":"clear","key":key,"previous":previous}));
    }

    pub fn preferences_reply(&mut self, reply: Reply) {
        let form = &mut self.preferences;
        if form.watch == Some(reply.id) {
            form.rows = reply.rows;
            form.project_view = reply.project;
            if form.project_view.is_none() {
                form.project = false;
            }
            if !form
                .shown()
                .into_iter()
                .flatten()
                .any(|row| row.writable && form.confirming(row))
            {
                form.warning = None;
            }
            let rows: Vec<String> = form
                .shown()
                .into_iter()
                .flatten()
                .filter(|row| row.writable)
                .map(|row| row.key.clone())
                .collect();
            form.drafts.retain(|key, _| rows.contains(key));
            form.choosing.take_if(|(key, _)| !rows.contains(key));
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
