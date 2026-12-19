mod protocol;
pub use protocol::*;

use crate::{
    catalog::Catalog,
    protocol::{Model, Selection},
    state::{Panel, State},
};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Action {
    Delete,
    Run,
    Rotate,
    Pause,
    Resume,
}

impl Action {
    pub fn title(self) -> &'static str {
        match self {
            Self::Delete => "Delete task",
            Self::Run => "Run now",
            Self::Rotate => "Rotate webhook URL",
            Self::Pause => "Pause task",
            Self::Resume => "Enable task",
        }
    }
    fn request(self) -> Value {
        match self {
            Self::Delete => json!({"type":"delete"}),
            Self::Run => json!({"type":"run"}),
            Self::Rotate => json!({"type":"rotate"}),
            Self::Pause | Self::Resume => json!({"type":"enabled","enabled":self==Self::Resume}),
        }
    }
}

#[derive(Copy, Clone, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    List,
    Detail,
    Edit,
    Schedule,
    Destination,
    Projects,
    Threads,
    Model,
    Traits,
    Webhook,
    Filter(usize),
    Review,
    Confirm(Action),
    Deliveries,
    Delivery,
    Discard,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::List => "Scheduled tasks",
            Self::Detail => "Task details",
            Self::Edit => "Task editor",
            Self::Schedule => "Schedule",
            Self::Destination => "Run settings",
            Self::Projects => "Choose a project",
            Self::Threads => "Choose a thread",
            Self::Model => "Choose a model",
            Self::Traits => "Model options",
            Self::Webhook => "Webhook settings",
            Self::Filter(_) => "Webhook filter",
            Self::Review => "Review task",
            Self::Confirm(action) => action.title(),
            Self::Deliveries => "Webhook deliveries",
            Self::Delivery => "Delivery details",
            Self::Discard => "Discard this draft?",
        }
    }
}

#[derive(Default)]
struct Binding {
    project: String,
    thread: String,
    mode: String,
    path: String,
    base: String,
    origin: bool,
}

impl Form {
    pub fn detach(&mut self) {
        if !self.thread_id.is_empty() && self.workspace_mode == "root" {
            self.workspace_mode = "worktree".into();
            self.start_from_origin = true;
        }
        self.thread_id.clear();
    }
    fn binding(&self) -> Binding {
        Binding {
            project: self.project_id.clone(),
            thread: self.thread_id.clone(),
            mode: self.workspace_mode.clone(),
            path: self.existing_worktree_path.text.clone(),
            base: self.base_ref.text.clone(),
            origin: self.start_from_origin,
        }
    }
    fn change_project(&mut self, project: String, saved: &Binding) {
        if self.project_id == project {
            return;
        }
        self.project_id = project;
        if self.project_id == saved.project {
            self.thread_id.clone_from(&saved.thread);
            self.workspace_mode.clone_from(&saved.mode);
            self.existing_worktree_path = TextEdit::new(&saved.path);
            self.base_ref = TextEdit::new(&saved.base);
            self.start_from_origin = saved.origin;
            if self.thread_mode == "new_thread" {
                self.detach()
            }
        } else {
            self.detach();
            self.existing_worktree_path = TextEdit::default();
            self.base_ref = TextEdit::default();
        }
    }
}

#[derive(Default)]
pub struct Tasks {
    pub watch: Option<u64>,
    pub pending: Option<u64>,
    pub page: Page,
    pub data: Option<Snapshot>,
    pub form: Box<Form>,
    pub catalog: Catalog,
    pub query: TextEdit,
    pub model_key: Option<String>,
    pub review: Option<Review>,
    pub deliveries: Vec<Delivery>,
    pub delivery: Option<Delivery>,
    pub message: Option<String>,
    pub error: Option<String>,
    pub scoped: bool,
    target: Option<Target>,
    saved: Binding,
    command: Option<uuid::Uuid>,
}

impl Tasks {
    pub fn selected(&self) -> Option<&Task> {
        let target = self.target.as_ref()?;
        self.data
            .as_ref()?
            .rows
            .iter()
            .find(|t| t.target == *target)
    }
    pub fn editing(&self) -> bool {
        self.target.is_some()
    }
    pub fn stale(&self) -> bool {
        self.editing() && self.selected().is_none()
    }
    pub fn go(&mut self, page: Page) {
        self.query = TextEdit::default();
        self.model_key = None;
        self.error = None;
        self.message = None;
        self.page = page;
        if page != Page::Review {
            self.command = None;
            self.review = None;
        }
    }
    fn update(&mut self, data: Snapshot) {
        if !data.writable {
            *self.form = Form::default();
            self.delivery = None;
            self.deliveries.clear();
            if !matches!(self.page, Page::List | Page::Detail) {
                self.go(Page::List);
                self.target = None;
            }
        }
        self.data = Some(data);
    }
    pub fn failed(&mut self, id: u64, error: &str) {
        if self.watch == Some(id) {
            self.data = None;
            self.watch = None;
        } else if self.pending.take_if(|v| *v == id).is_none() {
            return;
        }
        self.error = Some(error.into());
    }
}

impl State {
    pub fn show_tasks(&mut self) {
        self.open_tasks(false);
    }
    pub fn open_tasks(&mut self, scoped: bool) {
        if self.tasks.pending.is_some() {
            return;
        }
        self.close_panel();
        let Some(id) = self.command(json!({"action":"tasks","request":{"type":"observe"}})) else {
            return;
        };
        self.tasks.watch = Some(id);
        self.tasks.scoped = scoped;
        self.panel = Panel::Tasks;
    }
    pub fn task_list(&mut self) {
        let old = std::mem::take(&mut self.tasks);
        self.release(old.catalog.id);
        self.tasks.watch = old.watch;
        self.tasks.data = old.data;
        self.tasks.scoped = old.scoped;
    }
    pub fn task_back(&mut self, tx: &mut Tx) {
        use Page::*;
        if self.tasks.pending.is_some() {
            return;
        }
        if self.tasks.stale() {
            self.task_list();
            return;
        }
        let next = match self.tasks.page {
            List => {
                self.close_panel();
                tx.focus("composer", false);
                return;
            }
            Detail => {
                self.task_list();
                return;
            }
            Edit => Discard,
            Review | Discard | Schedule | Destination => Edit,
            Projects | Threads | Model | Traits => Destination,
            Webhook => Schedule,
            Filter(_) => Webhook,
            Delivery => {
                self.tasks.delivery = None;
                Deliveries
            }
            Confirm(_) | Deliveries => Detail,
        };
        self.tasks.go(next);
    }
    pub fn task_detail(&mut self, target: Target) {
        self.tasks.target = Some(target);
        self.tasks.go(Page::Detail);
    }
    pub fn task_request(&mut self, mut request: Value) {
        let p = &self.tasks;
        if self.panel != Panel::Tasks
            || p.pending.is_some()
            || p.stale()
            || !p.data.as_ref().is_some_and(|d| d.writable)
        {
            return;
        }
        if let Some(target) = &p.target {
            request["target"] = json!(target)
        }
        self.tasks.error = None;
        self.tasks.message = None;
        self.tasks.pending = self.command(json!({"action":"tasks","request":request}));
    }
    pub fn task_action(&mut self) {
        if let Page::Confirm(action) = self.tasks.page {
            self.task_request(action.request());
        }
    }
    pub fn task_project(&mut self, id: String) {
        let p = &mut self.tasks;
        p.form.change_project(id, &p.saved);
        if p.form.model_selection.as_ref().is_some_and(|m| {
            !self.providers.iter().any(|provider| {
                provider.id == m.instance_id && provider.enabled_for(&p.form.project_id)
            })
        }) {
            p.form.model_selection = None;
        }
        p.go(Page::Destination);
        self.task_catalog();
    }
    fn task_catalog(&mut self) {
        self.release(self.tasks.catalog.id);
        self.tasks.catalog = Catalog::default();
        let f = &self.tasks.form;
        let Some(model) = &f.model_selection else {
            return;
        };
        let Some(project) = self.projects().find(|p| p.id == f.project_id) else {
            return;
        };
        let cwd = project.workspace_root.clone();
        self.tasks.catalog.id =
            self.command(json!({"action":"catalog","cwd":cwd,"modelSelection":model}));
    }
    pub fn task_model(&mut self, model: Model) {
        self.tasks.form.model_selection = Some(model);
        self.task_catalog();
    }
    pub fn task_option(&mut self, id: &str, value: Option<Value>) {
        let Some(model) = self.tasks.form.model_selection.as_mut() else {
            return;
        };
        model.options.retain(|opt| opt.id != id);
        if let Some(value) = value {
            model.options.push(Selection {
                id: id.into(),
                value,
            })
        }
        self.task_catalog();
    }
    pub fn review_task(&mut self) {
        if self.tasks.form.model_selection.is_none() || self.tasks.form.project_id.is_empty() {
            self.tasks.error = Some("Choose a project and model in Run settings.".into());
            return;
        }
        self.task_request(json!({"type":"review","fields":self.tasks.form}));
    }
    pub fn save_task(&mut self) {
        if self.tasks.page != Page::Review {
            return;
        }
        if let (Some(command), Some(review)) = (&self.tasks.command, &self.tasks.review) {
            self.task_request(json!({
                "type":"save",
                "fields":self.tasks.form,
                "review":review,
                "commandId":command.to_string()
            }));
        }
    }
    pub fn task_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if self.panel != Panel::Tasks {
            return;
        }
        let id = reply.id;
        if let Some(error) = reply.error {
            self.tasks.failed(id, &error);
            return;
        }
        if self.tasks.watch == Some(id) {
            if let Some(data) = reply.data {
                if !data.writable {
                    self.release(self.tasks.catalog.id);
                    self.tasks.catalog = Catalog::default();
                }
                self.tasks.update(data);
            }
            return;
        }
        if self.tasks.pending.take_if(|v| *v == id).is_none()
            || !self.tasks.data.as_ref().is_some_and(|d| d.writable)
        {
            return;
        }
        if let Some(mut form) = reply.draft {
            if self.tasks.stale() {
                return;
            }
            form.signature_secret = TextEdit::new("").secure();
            if !self.tasks.editing() {
                form.project_id = self
                    .project()
                    .filter(|p| !p.archived)
                    .or_else(|| self.projects().find(|p| !p.archived))
                    .map(|p| p.id.clone())
                    .unwrap_or_default();
                form.model_selection = self.model();
                form.runtime_mode = self.access().into();
                form.interaction_mode.clone_from(&self.draft.interaction);
                if self.tasks.scoped
                    && self.tasks.data.as_ref().is_some_and(|d| d.modes)
                    && let Some(thread) = self
                        .thread()
                        .filter(|t| !t.archived && t.project_id == form.project_id)
                {
                    form.thread_id.clone_from(&thread.id);
                    form.thread_mode = "continue".into();
                    form.model_selection = Some(thread.model_selection.clone());
                }
            }
            self.tasks.saved = form.binding();
            self.tasks.form = form;
            self.tasks.go(Page::Edit);
            self.task_catalog();
            tx.focus("task-title", false);
        } else if let Some(review) = reply.review {
            self.tasks.go(Page::Review);
            self.tasks.review = Some(review);
            self.tasks.command = Some(uuid::Uuid::new_v4());
        } else if let Some(deliveries) = reply.deliveries {
            self.tasks.go(Page::Deliveries);
            self.tasks.deliveries = deliveries;
        } else if let Some(delivery) = reply.delivery {
            self.tasks.go(Page::Delivery);
            self.tasks.delivery = Some(delivery);
        } else if let Some(message) = reply.notice {
            if let Some(url) = reply.clipboard {
                if self.tasks.stale() {
                    return;
                }
                tx.copy(url);
            } else {
                self.task_list()
            }
            self.tasks.message = Some(message);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_tasks_never_reuses_another_projects_bound_checkout() {
        let mut f = Form {
            project_id: "one".into(),
            thread_id: "thread-1".into(),
            thread_mode: "continue".into(),
            workspace_mode: "existing_worktree".into(),
            existing_worktree_path: TextEdit::new("/work/one"),
            ..Default::default()
        };
        let saved = f.binding();
        f.change_project("two".into(), &saved);
        assert!(f.thread_id.is_empty() && f.existing_worktree_path.text.is_empty());
        f.change_project("one".into(), &saved);
        assert_eq!(f.thread_id, "thread-1");
        assert_eq!(f.existing_worktree_path.text, "/work/one");
        f.workspace_mode = "root".into();
        f.detach();
        assert!(f.thread_id.is_empty() && f.start_from_origin);
        assert_eq!(f.workspace_mode, "worktree");
    }

    #[test]
    fn a_version_change_blocks_old_confirmations_and_revocation_removes_the_secret() {
        let row = |at: &str| {
            serde_json::from_value::<Task>(json!({
              "id":"1","updatedAt":at,"title":"Renew","enabled":true,"schedule":"Webhook",
              "webhook":true,"projectId":"one","status":"never","count":0
            }))
            .unwrap()
        };
        let mut tasks = Tasks::default();
        tasks.update(Snapshot {
            writable: true,
            rows: vec![row("first")],
            ..Default::default()
        });
        tasks.target = Some(row("first").target);
        tasks.go(Page::Review);
        tasks.form.signature_secret = TextEdit::new("temporary").secure();
        tasks.command = Some(uuid::Uuid::new_v4());
        assert!(!tasks.stale());
        tasks.update(Snapshot {
            writable: true,
            rows: vec![row("later")],
            ..Default::default()
        });
        assert!(tasks.stale());
        tasks.update(Snapshot::default());
        assert!(tasks.target.is_none() && tasks.command.is_none());
        assert!(tasks.form.signature_secret.text.is_empty() && tasks.page == Page::List);
    }
}
