use crate::state::{Panel, State, Tool};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

#[derive(Deserialize, Default)]
pub struct Reply {
    pub id: u64,
    #[serde(default)]
    pub choices: Vec<Choice>,
    pub path: Option<String>,
    pub destination: Option<String>,
    pub error: Option<String>,
    pub opened: Option<String>,
}

#[derive(Serialize, PartialEq, Eq)]
struct File {
    path: String,
    line: usize,
    column: usize,
}

#[derive(Serialize, PartialEq, Eq)]
struct Target {
    cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<File>,
}

#[derive(Default)]
pub struct Picker {
    target: Option<Target>,
    linked: bool,
    pub watch: Option<u64>,
    pub opening: Option<u64>,
    pub reply: Reply,
    pub error: Option<String>,
}

fn position(text: &str, focus: usize) -> (usize, usize) {
    let prefix = &text[..text.floor_char_boundary(focus)];
    let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .unwrap_or("")
        .encode_utf16()
        .count()
        + 1;
    (line, column)
}

impl State {
    pub fn external_file(&self) -> bool {
        self.tools.active == Some(Tool::Files)
            && self.files.mode == crate::files::Mode::Edit
            && self.files.editor().is_some()
    }

    fn editor_target(&self, file: bool) -> Result<Target, &'static str> {
        let cwd = self
            .workspace_cwd()
            .ok_or("Choose a project first.")?
            .to_owned();
        let file = if file {
            let tab = self
                .files
                .editor()
                .filter(|tab| self.external_file() && tab.cwd == cwd)
                .ok_or("Select a file in this workspace.")?;
            if tab.dirty() || tab.saving() {
                return Err("Save the file before opening it in another editor.");
            }
            let (line, column) = position(&tab.code.text, tab.code.focus);
            Some(File {
                path: tab.path.clone(),
                line,
                column,
            })
        } else {
            None
        };
        Ok(Target { cwd, file })
    }

    fn link_valid(&self, target: &Target) -> bool {
        let Some(file) = target.file.as_ref() else {
            return false;
        };
        self.workspace_cwd() == Some(target.cwd.as_str())
            && !self.files.tabs.iter().any(|tab| {
                tab.cwd == target.cwd && tab.path == file.path && (tab.saving() || tab.dirty())
            })
    }

    pub fn linked_editor(&mut self, path: &str, position: Option<crate::files::Location>) {
        let Some(cwd) = self.workspace_cwd() else {
            return;
        };
        let point = position.unwrap_or(crate::files::Location {
            line: 1,
            column: None,
        });
        let target = Target {
            cwd: cwd.to_owned(),
            file: Some(File {
                path: path.into(),
                line: point.line,
                column: point.column.unwrap_or(1),
            }),
        };
        if !self.link_valid(&target) {
            self.error = Some("Save the open file before opening it in another editor.".into());
            return;
        }
        self.close_panel();
        self.panel = Panel::Editors;
        self.editors.linked = true;
        self.request_editors(target);
    }

    pub fn show_editors(&mut self, file: bool) {
        self.close_panel();
        self.panel = Panel::Editors;
        let target = match self.editor_target(file) {
            Ok(target) => target,
            Err(error) => {
                self.editors.error = Some(error.into());
                return;
            }
        };
        self.editors.linked = false;
        self.request_editors(target);
    }

    fn request_editors(&mut self, target: Target) {
        self.editors.watch = self.command(json!({"action":"editors","request":target}));
        if self.editors.watch.is_none() {
            self.editors.error = self.error.take();
        }
        self.editors.target = Some(target);
    }

    pub fn launch_editor(&mut self, editor: &str) {
        let Some(target) = &self.editors.target else {
            return;
        };
        if self.panel != Panel::Editors || self.editors.opening.is_some() {
            return;
        }
        let current = if self.editors.linked {
            self.link_valid(target)
        } else {
            self.editor_target(target.file.is_some()).as_ref() == Ok(target)
        };
        if !current {
            self.editors.error =
                Some("The file or workspace changed. Reopen the editor picker.".into());
            return;
        }
        self.editors.error = None;
        let mut request = json!(target);
        request["open"] = json!({"editor":editor,"destination":self.editors.reply.destination});
        self.editors.opening = self.command(json!({"action":"editors","request":request}));
        if self.editors.opening.is_none() {
            self.editors.error = self.error.take();
        }
    }

    pub fn editor_reply(&mut self, reply: Reply) {
        if self.editors.watch == Some(reply.id) {
            self.editors.reply = reply;
        } else if self.editors.opening == Some(reply.id) {
            self.editors.opening = None;
            if let Some(id) = reply.opened {
                self.prefer_editor(id);
                self.close_panel();
            } else {
                self.editors.error = reply.error;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_uses_one_based_utf16_editor_coordinates() {
        let text = "π\r\n📘 e\u{301}\n";
        assert_eq!(position(text, "π\r\n📘 e\u{301}".len()), (2, 6));
        assert_eq!(position(text, 6), (2, 1));
        assert_eq!(position(text, usize::MAX), (3, 1));
    }
}
