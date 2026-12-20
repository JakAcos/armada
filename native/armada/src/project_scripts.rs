use crate::state::{Panel, State};
use crate::terminal::Access;
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

pub const ICONS: [&str; 6] = ["play", "test", "lint", "configure", "build", "debug"];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Script {
    pub id: String,
    pub name: String,
    pub label: String,
    pub command: String,
    pub icon: String,
    pub run_on_worktree_create: bool,
}

#[derive(Deserialize)]
pub struct Project {
    id: String,
    primary: Option<String>,
    scripts: Vec<Script>,
}

#[derive(Deserialize)]
pub struct Observed {
    writable: bool,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    id: u64,
    terminal_id: Option<String>,
    file: Option<Vec<Value>>,
    #[serde(default)]
    invalid: bool,
    #[serde(default)]
    saved: bool,
    error: Option<String>,
}

pub struct Editor {
    pub project: String,
    pub script: Option<String>,
    pub name: TextEdit,
    pub command: TextEdit,
    pub icon: &'static str,
    pub setup: bool,
    pub deleting: bool,
}

#[derive(Default)]
pub struct ProjectScripts {
    projects: HashMap<String, Project>,
    pub writable: bool,
    run: Option<(u64, String)>,
    pub file: Option<u64>,
    /// t3.json scripts this project has no action for, as the bridge sent them, to import as is.
    pub imports: Vec<Value>,
    pub invalid_file: bool,
    pub editor: Option<Editor>,
    pub saving: Option<u64>,
    pub error: Option<String>,
}

impl ProjectScripts {
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }
}

impl State {
    pub fn project_scripts(&self) -> &[Script] {
        self.project_scripts
            .projects
            .get(&self.target.project)
            .map_or(&[], |p| &p.scripts)
    }

    pub fn primary_project_script(&self) -> Option<&Script> {
        let project = self.project_scripts.projects.get(&self.target.project)?;
        let id = project.primary.as_ref()?;
        project.scripts.iter().find(|s| &s.id == id)
    }

    /// The thread's own window runs its actions; a popped-out thread's main window does not.
    pub fn project_scripts_here(&self) -> bool {
        self.project().is_some()
            && self.live
            && !self.popped()
            && !self.thread().is_some_and(|t| t.archived)
    }

    pub fn can_run_project_scripts(&self) -> bool {
        self.project_scripts_here() && self.workspace.terminal_access == Access::Operate
    }

    pub fn show_project_scripts(&mut self) {
        if !self.project_scripts_here() {
            return;
        }
        self.close_panel();
        self.panel = Panel::ProjectScripts;
        let Some(cwd) = self.workspace_cwd().map(str::to_owned) else {
            return;
        };
        let request = json!({"type":"file","projectId":self.target.project,"cwd":cwd});
        self.project_scripts.file =
            self.command(json!({"action":"projectScripts","request":request}));
    }

    pub fn run_project_script(&mut self, id: String, tx: &mut Tx) {
        if !self.can_run_project_scripts() {
            return;
        }
        let thread = self.workspace_id().to_owned();
        let panes: Vec<_> = self
            .terminal
            .panes
            .iter()
            .filter(|p| p.thread == thread)
            .map(|p| p.id.clone())
            .collect();
        let active = self
            .terminal
            .pane()
            .filter(|p| p.thread == thread)
            .map(|p| p.id.clone());
        let worktree = self.thread().and_then(|t| t.worktree_path.clone());
        let request = json!({"type":"run","projectId":self.target.project,"threadId":thread,
            "worktreePath":worktree,"scriptId":id,"panes":panes,"active":active});
        let sent = self.command(json!({"action":"projectScripts","request":request}));
        self.project_scripts.run = sent.map(|id| (id, thread));
        if self.panel == Panel::ProjectScripts {
            self.close_panel();
            tx.focus("composer", false);
        }
    }

    pub fn edit_project_script(&mut self, id: Option<String>, tx: &mut Tx) {
        if !self.project_scripts.writable || self.project_scripts.saving() {
            return;
        }
        let script = id
            .as_ref()
            .and_then(|id| self.project_scripts().iter().find(|s| &s.id == id));
        let editor = Editor {
            project: self.target.project.clone(),
            name: TextEdit::new(script.map_or("", |s| s.name.as_str())),
            command: TextEdit::new(script.map_or("", |s| s.command.as_str())),
            icon: script
                .and_then(|s| ICONS.into_iter().find(|i| *i == s.icon))
                .unwrap_or(ICONS[0]),
            setup: script.is_some_and(|s| s.run_on_worktree_create),
            script: script.map(|s| s.id.clone()),
            deleting: false,
        };
        self.project_scripts.error = None;
        self.project_scripts.editor = Some(editor);
        tx.focus("script-name", false);
    }

    fn send_project_scripts(&mut self, request: Value) {
        if self.project_scripts.saving() {
            return;
        }
        self.project_scripts.error = None;
        self.project_scripts.saving =
            self.command(json!({"action":"projectScripts","request":request}));
        if self.project_scripts.saving.is_none() {
            self.project_scripts.error = self.error.take();
        }
    }

    pub fn save_project_script(&mut self) {
        let Some(editor) = &self.project_scripts.editor else {
            return;
        };
        let (name, command) = (editor.name.text.trim(), editor.command.text.trim());
        if name.is_empty() || command.is_empty() {
            self.project_scripts.error = Some("Give the action a name and a command.".into());
            return;
        }
        let request = json!({"type":"save","projectId":editor.project,"scriptId":editor.script,
            "fields":{"name":name,"command":command,"icon":editor.icon,
            "runOnWorktreeCreate":editor.setup}});
        self.send_project_scripts(request);
    }

    pub fn delete_project_script(&mut self) {
        let Some(editor) = &mut self.project_scripts.editor else {
            return;
        };
        let Some(id) = editor.script.clone() else {
            return;
        };
        if !editor.deleting {
            editor.deleting = true;
            return;
        }
        let request = json!({"type":"delete","projectId":editor.project,"scriptId":id});
        self.send_project_scripts(request);
    }

    pub fn import_project_script(&mut self, index: usize) {
        let Some(script) = self.project_scripts.imports.get(index).cloned() else {
            return;
        };
        let request = json!({"type":"import","projectId":self.target.project,"script":script});
        self.send_project_scripts(request);
    }

    pub fn project_scripts_observed(&mut self, observed: Observed) {
        let scripts = &mut self.project_scripts;
        scripts.writable = observed.writable;
        scripts.projects = observed
            .projects
            .into_iter()
            .map(|p| (p.id.clone(), p))
            .collect();
        if !scripts.writable && scripts.saving.is_none() {
            scripts.editor = None;
        }
    }

    pub fn project_script_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let scripts = &mut self.project_scripts;
        if scripts.file == Some(reply.id) {
            scripts.file = None;
            scripts.imports = reply.file.unwrap_or_default();
            scripts.invalid_file = reply.invalid;
        } else if scripts.saving == Some(reply.id) {
            scripts.saving = None;
            scripts.error = reply.error;
            if reply.saved {
                scripts.editor = None;
                scripts.imports.clear();
                if self.panel == Panel::ProjectScripts {
                    self.show_project_scripts();
                }
            }
        } else if let Some((_, thread)) = scripts.run.take_if(|(id, _)| *id == reply.id) {
            if let Some(error) = reply.error {
                self.error = Some(error);
            }
            if let Some(id) = reply.terminal_id
                && thread == self.workspace_id()
            {
                self.open_terminal(id, tx);
            }
        }
    }
}
