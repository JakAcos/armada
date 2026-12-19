use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Choose,
    Create,
    Project {
        id: String,
        root: String,
    },
    Scratch,
    Promote,
    Directory,
    Repair,
}

impl Page {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Choose => "Change workspace",
            Self::Create => "New project",
            Self::Project { .. } => "Move thread to project",
            Self::Scratch => "Continue without a project",
            Self::Promote => "Create a project from this thread",
            Self::Directory => "Change thread folder",
            Self::Repair => "Repair missing project folder",
        }
    }
}

#[derive(Default)]
pub struct Form {
    pub page: Page,
    pub field: TextEdit,
    pub pending: Option<u64>,
    pub error: Option<String>,
    source: Option<String>,
}

impl State {
    pub fn project_destination(&self, page: &Page) -> bool {
        if !self.live {
            return false;
        }
        if *page == Page::Create {
            return self.workspace.create && !self.windows.detached();
        }
        let Some(thread) = self.thread() else {
            return false;
        };
        let Some(project) = self.project() else {
            return false;
        };
        if self.popped() || !thread.can_start || thread.archived || self.busy() {
            return false;
        }
        let directory = self.workspace.relocate && thread.change_directory;
        let relocate = directory && thread.change_project;
        let promote = self.workspace.promote
            && project.scratch
            && thread.worktree_path.is_some()
            && thread.change_project;
        match page {
            Page::Choose => directory || promote,
            Page::Project { id, root } => {
                relocate
                    && self.workspace.projects.iter().any(|p| {
                        p.id == *id
                            && !p.scratch
                            && !p.archived
                            && p.workspace_root == *root
                            && (p.id != thread.project_id || thread.worktree_path.is_some())
                    })
            }
            Page::Scratch => relocate && !project.scratch,
            Page::Promote => promote,
            Page::Directory => directory,
            Page::Repair => directory && !project.scratch && thread.worktree_path.is_none(),
            Page::Create => false,
        }
    }

    pub fn can_change_workspace(&self) -> bool {
        self.project_destination(&Page::Choose)
    }

    pub fn new_project(&mut self, tx: &mut Tx) {
        self.project_page(Page::Create, tx);
    }

    pub fn change_workspace(&mut self, tx: &mut Tx) {
        self.project_page(Page::Choose, tx);
    }

    pub fn project_page(&mut self, page: Page, tx: &mut Tx) {
        if self.action_in_progress() || !self.project_destination(&page) {
            return;
        }
        self.close_panel();
        let focus = matches!(
            page,
            Page::Choose | Page::Create | Page::Directory | Page::Repair
        );
        self.projects_form = Form {
            page,
            source: self.workspace_cwd().map(str::to_owned),
            ..Default::default()
        };
        self.panel = Panel::Projects;
        if focus {
            tx.focus("project-field", false);
        }
    }

    fn project_form_valid(&self) -> bool {
        let f = &self.projects_form;
        self.panel == Panel::Projects
            && self.project_destination(&f.page)
            && (f.page == Page::Create || f.source.as_deref() == self.workspace_cwd())
    }

    pub fn validate_project_form(&mut self) {
        if self.panel == Panel::Projects
            && self.projects_form.pending.is_none()
            && !self.project_form_valid()
        {
            self.close_panel();
            self.error = Some(
                "The workspace or its permissions changed. Review the destination again.".into(),
            );
        }
    }

    fn workspace_change(&self) -> Option<Value> {
        let field = self.projects_form.field.text.trim();
        let thread = &self.target.thread;
        let destination = match &self.projects_form.page {
            Page::Choose => return None,
            Page::Create => {
                if field.is_empty() || field.encode_utf16().count() > 200 {
                    return None;
                }
                return Some(json!({"action":"createProject","input":{"name":field}}));
            }
            Page::Promote => return Some(json!({"action":"promote","input":{"threadId":thread}})),
            Page::Project { id, .. } => json!({"type":"project","projectId":id}),
            Page::Scratch => json!({"type":"scratch"}),
            Page::Directory | Page::Repair => {
                if field.is_empty() {
                    return None;
                }
                let kind = if self.projects_form.page == Page::Repair {
                    "project-directory"
                } else {
                    "directory"
                };
                json!({"type":kind,"path":field})
            }
        };
        Some(json!({"action":"relocate","input":{"threadId":thread,"target":destination}}))
    }

    pub fn submit_workspace(&mut self, _tx: &mut Tx) {
        if self.projects_form.pending.is_some() || !self.project_form_valid() {
            return;
        }
        let Some(request) = self.workspace_change() else {
            return;
        };
        self.projects_form.error = None;
        self.projects_form.pending = self.command(request);
        if self.projects_form.pending.is_none() {
            self.projects_form.error = self.error.take();
        }
    }

    pub fn choose_working_folder(&self, tx: &mut Tx) {
        if !self.local() || !matches!(self.projects_form.page, Page::Directory | Page::Repair) {
            return;
        }
        let page = self.projects_form.page.clone();
        let target = self.target.clone();
        tx.open_folder(
            rune::FileDialogOptions {
                title: page.title().into(),
                ..Default::default()
            },
            move |s: &mut State, answer, tx| {
                if !s.project_form_valid() || s.projects_form.page != page || target != s.target {
                    return;
                }
                match answer {
                    Ok(Some(folder)) => {
                        s.projects_form.field = TextEdit::new(folder.to_string_lossy())
                    }
                    Ok(None) => (),
                    Err(_) => {
                        s.projects_form.error = Some("Type the full folder path below.".into())
                    }
                }
                tx.focus("project-field", false);
            },
        );
    }

    pub fn workspace_changed(
        &mut self,
        id: u64,
        project_id: Option<&str>,
        commit: Option<&str>,
        error: Option<&str>,
        tx: &mut Tx,
    ) -> bool {
        if self.projects_form.pending.take_if(|v| *v == id).is_none() {
            return false;
        }
        if let Some(error) = error {
            self.projects_form.error = Some(error.into());
            return true;
        }
        self.close_panel();
        if let Some(id) = project_id {
            self.new_thread(id.into(), tx);
            if let Some(message) = commit {
                self.error = Some(format!(
                    "Project created. The initial Git commit failed. {message}"
                ));
            }
        } else {
            tx.focus("composer", false);
        }
        true
    }
}
