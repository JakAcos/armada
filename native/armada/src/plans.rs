use crate::state::{Panel, State};
use rune::{FileDialogOptions, TextEdit, Tx};
use serde::Deserialize;
use serde_json::json;
use std::path::Path;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub title: Option<String>,
    pub preview: Option<String>,
    pub file_name: String,
}

#[derive(Default)]
pub struct Export {
    token: uuid::Uuid,
    name: String,
    markdown: String,
    pub local: bool,
    pub pending: Option<u64>,
    pub error: Option<String>,
}

impl State {
    pub fn save_plan(&mut self, item_id: &str, tx: &mut Tx) {
        let Some(item) = self.details.items.iter().find(|item| item.id == item_id) else {
            return;
        };
        let Some(plan) = &item.plan else { return };
        let export = Export {
            token: uuid::Uuid::new_v4(),
            name: plan.file_name.clone(),
            markdown: item.text.clone(),
            local: !self.workspace.writable || self.workspace_cwd().is_none(),
            ..Default::default()
        };
        self.close_panel();
        self.panel = Panel::SavePlan;
        self.export = export;
        self.field = TextEdit::new(self.export.name.clone());
        if self.export.local {
            self.choose_plan_destination(tx);
        } else {
            self.field.set_selection(0, self.field.text.len());
            tx.focus("panel-field", false);
        }
    }

    pub fn choose_plan_destination(&mut self, tx: &mut Tx) {
        if self.export.pending.is_some() {
            return;
        }
        let token = self.export.token;
        tx.save_file(
            FileDialogOptions {
                title: "Save plan".into(),
                file_name: Some(self.export.name.clone()),
                ..Default::default()
            },
            move |s: &mut Self, result, tx| {
                if s.panel != Panel::SavePlan || s.export.token != token {
                    return;
                }
                match result {
                    Ok(Some(path)) => {
                        s.export.local = true;
                        let Some(name) = path.to_str() else {
                            s.export.error =
                                Some("Choose a file name with valid Unicode characters.".into());
                            return;
                        };
                        s.field = TextEdit::new(name);
                        s.write_plan();
                    }
                    Ok(None) if s.export.local => s.close_panel(),
                    Ok(None) => (),
                    Err(_) => {
                        s.export.local = true;
                        s.field.clear();
                        s.export.error = None;
                        tx.focus("panel-field", false);
                    }
                }
            },
        );
    }

    pub fn write_plan(&mut self) {
        if self.panel != Panel::SavePlan || self.export.pending.is_some() {
            return;
        }
        let path = self.field.text.trim();
        if path.is_empty() {
            return;
        }
        let request = if self.export.local {
            if !Path::new(path).is_absolute() {
                self.export.error = Some("Enter the full path for a new file.".into());
                return;
            }
            json!({"action":"exportPlan","destination":path,"markdown":self.export.markdown})
        } else {
            let Some(cwd) = self.workspace_cwd().filter(|_| self.workspace.writable) else {
                self.export.error = Some("You need write access to this workspace.".into());
                return;
            };
            if self
                .files
                .tabs
                .iter()
                .any(|f| f.cwd == cwd && f.path == path)
            {
                self.export.error = Some("This file is already open. Choose another name.".into());
                return;
            }
            json!({"action":"files","request":{"type":"write","original":null,"input":{
                "cwd":cwd,"relativePath":path,"contents":self.export.markdown
            }}})
        };
        self.export.pending = self.command(request);
        self.export.error = if self.export.pending.is_some() {
            None
        } else {
            self.error.take()
        };
    }

    pub fn plan_finished(&mut self, id: u64, error: Option<String>) -> bool {
        if self.export.pending != Some(id) {
            return false;
        }
        self.export.pending = None;
        if let Some(error) = error {
            self.export.error = Some(error);
        } else {
            self.close_panel();
        }
        true
    }
}
