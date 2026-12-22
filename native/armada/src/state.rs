use crate::attachments::Attachment;
use crate::protocol::*;
use crate::transport::Transport;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Closed,
    Models,
    Traits,
    Commands,
    Access,
    Attach,
    Attachment,
    SaveAttachment,
    SavePlan,
    Rewind,
    Settings,
    Imports,
    Preferences,
    Report,
    Cli,
    Editors,
    ProjectScripts,
    Bot,
    Keybindings,
    McpServers,
    Storage,
    Diagnostics,
    Usage,
    Themes,
    OpenLink,
    Incoming,
    Connections,
    SshLogin,
    Devices,
    Peers,
    Tasks,
    Workflows,
    Move,
    Providers,
    Network,
    Private,
    Project,
    Projects,
    Capture,
    Reference,
    Comment,
    Markup,
    Rename,
    RenameProject,
    Workspace,
    Actions,
    Organize,
    Palette,
    Quit,
}

#[derive(Clone, Default, Eq, serde::Serialize, serde::Deserialize)]
pub struct Target {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    pub project: String,
    pub thread: Option<String>,
}

impl Target {
    // A saved thread keeps its identity when it moves. New drafts belong to a project.
    fn key(&self) -> (Option<&str>, bool, &str) {
        (
            self.environment.as_deref(),
            self.thread.is_some(),
            self.thread.as_deref().unwrap_or(&self.project),
        )
    }
}

impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl std::hash::Hash for Target {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

#[derive(Clone)]
pub struct Draft {
    pub id: String,
    pub input: TextEdit,
    pub records: crate::context::Records,
    pub screenshots: HashMap<String, Attachment>,
    pub attachments: Vec<Attachment>,
    pub model: Option<Model>,
    pub fresh: Option<uuid::Uuid>,
    pub access: String,
    pub interaction: String,
    /// None until the user picks a workspace, so the project's default applies.
    pub worktree: Option<bool>,
    pub branch: TextEdit,
    pub base: TextEdit,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            input: TextEdit::new(""),
            records: Default::default(),
            screenshots: Default::default(),
            attachments: Vec::new(),
            model: None,
            fresh: None,
            access: String::new(),
            interaction: "default".into(),
            worktree: None,
            branch: TextEdit::new(""),
            base: TextEdit::new(""),
        }
    }
}

struct PendingSend {
    id: u64,
    target: Target,
    text: String,
    spans: Vec<crate::context::Span>,
    fresh: Option<uuid::Uuid>,
    attachments: Vec<Attachment>,
}

#[derive(Default)]
pub struct Details {
    pub items: Vec<Item>,
    pub activity: HashMap<String, crate::activity::Activity>,
    pub follow: Option<crate::file_links::Pending>,
    pub pictures: crate::pictures::Pictures,
    pub approvals: Vec<Approval>,
    pub questions: Vec<Questionnaire>,
    pub queue: Vec<crate::queue::QueuedRun>,
    pub rewindable: HashSet<String>,
    pending_fork_runs: Vec<String>,
    pub gaps: HashMap<String, Vec<String>>,
    pub loading: bool,
    pub has_more: bool,
    pub expanded: HashSet<String>,
    pub answers: HashMap<String, Vec<String>>,
    pub question: usize,
}

impl Details {
    pub fn fork_source<'a>(&self, item: &'a Item) -> Option<(&'a str, &'a str)> {
        let run = item.run_id.as_ref()?;
        if !item.forkable || self.pending_fork_runs.contains(run) {
            return None;
        }
        Some((item.source_thread_id.as_deref()?, run))
    }

    pub fn latest_fork(&self) -> Option<(&str, &str)> {
        let item = self
            .items
            .iter()
            .rev()
            .find(|item| item.kind == "assistant_message" && item.status == "completed")?;
        self.fork_source(item)
    }

    pub(crate) fn apply(&mut self, patch: Patch) -> bool {
        if patch.reset {
            self.items.clear();
        }
        let Some(end) = patch.start.checked_add(patch.remove) else {
            return false;
        };
        if end > self.items.len() {
            return false;
        }
        self.items.splice(patch.start..end, patch.insert);
        if self.questions.first().map(|q| &q.request_id)
            != patch.user_inputs.first().map(|q| &q.request_id)
        {
            self.question = 0;
            self.answers.clear();
            for q in patch.user_inputs.iter().flat_map(|q| &q.questions) {
                if let Some(value) = &q.initial_answer {
                    self.answers.insert(q.id.clone(), vec![value.clone()]);
                }
            }
        }
        self.approvals = patch.approvals;
        self.questions = patch.user_inputs;
        if let Some(queue) = patch.queued {
            self.queue = queue;
        } else if patch.reset {
            self.queue.clear();
        }
        if let Some(eligible) = patch.rewindable {
            self.rewindable = eligible;
        } else if patch.reset {
            self.rewindable.clear();
        }
        self.pending_fork_runs = patch.pending_fork_runs;
        self.gaps = patch.gaps;
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Browser,
    Relations,
    Checkpoints,
    Files,
    Forge,
    Review,
}

#[derive(Default)]
pub struct Tools {
    pub active: Option<Tool>,
    pub maximized: bool,
    pub width: Option<f32>,
    pub compact: bool,
    pub overlay_sidebar: bool,
    pub covers_chat: bool,
}

pub struct State {
    pub windows: crate::windows::Windows,
    pub alerts: crate::alerts::Alerts,
    pub popup: Option<rune::PopupMenuRequest>,
    pub preview: Option<crate::media::Preview>,
    pub export: crate::plans::Export,
    pub downloads: HashSet<u64>,
    pub transport: Option<Transport>,
    pub checkpoints: crate::checkpoints::Checkpoints,
    pub forge: crate::forge::Forge,
    pub review: crate::review::Review,
    pub files: crate::files::Files,
    pub tools: Tools,
    pub terminal: crate::terminal::Terminal,
    pub connection: String,
    pub connections: crate::connections::Connections,
    pub browser: crate::browser::Browser,
    pub capture: crate::capture::Capture,
    pub projects_form: crate::projects::Form,
    pub moves: crate::moves::Moves,
    pub peers: crate::peers::Peers,
    pub imports: crate::imports::Imports,
    pub carry_over: crate::carry_over::CarryOver,
    pub preferences: crate::preferences::Preferences,
    pub report: crate::reports::Preview,
    pub tasks: crate::tasks::Tasks,
    pub workflows: crate::workflows::Workflows,
    pub devices: crate::devices::Devices,
    pub network: crate::network::Network,
    pub cli: crate::cli::Cli,
    pub editors: crate::editors::Picker,
    pub inbox: crate::links::Inbox,
    pub activation: Option<crate::activation::Activation>,
    pub folder_drag: bool,
    pub sidebar_drag: Option<(rune::FileDragId, u64)>,
    pub preferred_editor: Option<String>,
    pub private_input: crate::private_input::PrivateInput,
    pub references: crate::context::References,
    pub comment: Option<crate::annotations::Comment>,
    pub markup: Option<crate::browser::markup::Markup>,
    pub provider_settings: crate::providers::Settings,
    pub recovery: crate::recovery::Recovery,
    pub server_updates: crate::server_update::ServerUpdates,
    pub project_scripts: crate::project_scripts::ProjectScripts,
    pub bots: crate::bots::Bots,
    pub keybindings: crate::keybindings::Keybindings,
    pub mcp_servers: crate::mcp_servers::McpServers,
    pub storage: crate::storage_settings::StorageSettings,
    pub diagnostics: crate::diagnostics::Diagnostics,
    pub usage: crate::usage::Usage,
    pub themes: crate::themes::Themes,
    pub live: bool,
    pub error: Option<String>,
    pub workspace: Workspace,
    pub providers: Vec<Provider>,
    pub catalog: crate::catalog::Catalog,
    pub catalog_target: Option<(String, Model)>,
    pub suggestion: crate::completion::Suggestion,
    pub hide_skills: bool,
    pub fresh_context: bool,
    pub target: Target,
    pub details: Details,
    pub checking_paths: HashMap<u64, String>,
    pub draft: Draft,
    pub queue_edits: HashMap<Target, crate::queue::Edit>,
    pub queue_busy: Option<u64>,
    pub rewind: Option<crate::rewind::Request>,
    pub pending_rewind: Option<crate::rewind::Pending>,
    pub library: crate::library::Library,
    pub search: TextEdit,
    pub field: TextEdit,
    pub picker_key: Option<String>,
    pub feedback: TextEdit,
    pub answer: TextEdit,
    pub panel: Panel,
    pub sidebar: bool,
    pub archived: bool,
    pub collapsed: HashSet<String>,
    pub theme: Option<bool>,
    pub zoom_level: i8,
    pub dispatch: String,
    pub default_model: Option<Model>,
    pub default_access: String,
    pub draft_defaults: Option<crate::protocol::DraftDefaults>,
    pub(crate) drafts: HashMap<Target, Draft>,
    pub profile: crate::profile::Profile,
    pending: Option<PendingSend>,
    opening_client: Option<u64>,
    next_id: u64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            windows: Default::default(),
            alerts: Default::default(),
            popup: None,
            preview: None,
            export: Default::default(),
            downloads: HashSet::new(),
            transport: None,
            checkpoints: Default::default(),
            forge: Default::default(),
            review: Default::default(),
            files: Default::default(),
            tools: Default::default(),
            terminal: Default::default(),
            connection: "starting".into(),
            connections: Default::default(),
            browser: Default::default(),
            devices: Default::default(),
            peers: Default::default(),
            imports: Default::default(),
            server_updates: Default::default(),
            project_scripts: Default::default(),
            bots: Default::default(),
            keybindings: Default::default(),
            mcp_servers: Default::default(),
            storage: Default::default(),
            diagnostics: Default::default(),
            usage: Default::default(),
            themes: Default::default(),
            carry_over: Default::default(),
            preferences: Default::default(),
            report: Default::default(),
            tasks: Default::default(),
            workflows: Default::default(),
            capture: Default::default(),
            projects_form: Default::default(),
            moves: Default::default(),
            network: Default::default(),
            cli: Default::default(),
            editors: Default::default(),
            inbox: Default::default(),
            activation: None,
            folder_drag: false,
            sidebar_drag: None,
            preferred_editor: None,
            private_input: Default::default(),
            references: Default::default(),
            comment: None,
            markup: None,
            provider_settings: Default::default(),
            recovery: Default::default(),
            live: false,
            error: None,
            workspace: Workspace::default(),
            providers: Vec::new(),
            catalog: Default::default(),
            catalog_target: None,
            suggestion: Default::default(),
            hide_skills: false,
            fresh_context: false,
            target: Target::default(),
            details: Details::default(),
            checking_paths: Default::default(),
            draft: Draft::default(),
            queue_edits: HashMap::new(),
            queue_busy: None,
            rewind: None,
            pending_rewind: None,
            library: Default::default(),
            search: TextEdit::new(""),
            field: TextEdit::new(""),
            picker_key: None,
            feedback: TextEdit::new(""),
            answer: TextEdit::new(""),
            panel: Panel::Closed,
            sidebar: true,
            archived: false,
            collapsed: HashSet::new(),
            theme: None,
            zoom_level: 0,
            dispatch: "auto".into(),
            default_model: None,
            default_access: "approval-required".into(),
            draft_defaults: None,
            profile: Default::default(),
            drafts: HashMap::new(),
            pending: None,
            opening_client: None,
            next_id: 0,
        }
    }
}

impl State {
    pub fn workspace_cwd(&self) -> Option<&str> {
        self.thread()
            .and_then(|t| t.worktree_path.as_deref())
            .or_else(|| self.project().map(|p| p.workspace_root.as_str()))
    }

    pub fn toggle_sidebar(&mut self, tx: &mut Tx) {
        if self.tools.active.is_some() && (self.tools.compact || self.tools.maximized) {
            self.hide_tools(tx);
            self.sidebar = true;
        } else {
            self.sidebar = !self.sidebar;
        }
    }

    fn release_tool(&mut self) {
        match self.tools.active.take() {
            Some(Tool::Files) => self.release_files(),
            Some(Tool::Forge) => self.release_forge(),
            Some(Tool::Review) => self.release_review(),
            Some(Tool::Checkpoints) => self.release_checkpoints(),
            Some(Tool::Browser) => self.release_browser(),
            Some(Tool::Relations) => self.release_relations(),
            None => {}
        }
    }
    pub fn activate_tool(&mut self, tool: Tool) {
        self.close_panel();
        if self.tools.active != Some(tool) {
            self.release_tool();
            self.tools.active = Some(tool);
        }
    }
    pub fn hide_tools(&mut self, tx: &mut Tx) {
        self.release_tool();
        self.tools.maximized = false;
        tx.focus("composer", false);
    }

    pub fn project(&self) -> Option<&Project> {
        self.projects().find(|p| p.id == self.target.project)
    }
    pub fn thread(&self) -> Option<&Thread> {
        let id = self.target.thread.as_ref()?;
        self.lookup_thread(id)
    }
    /// The project's resolved defaults, once the bridge has sent them for this new draft.
    fn draft_defaults(&self) -> Option<&crate::protocol::DraftDefaults> {
        self.draft_defaults
            .as_ref()
            .filter(|d| self.target.thread.is_none() && d.project_id == self.target.project)
    }
    pub fn model(&self) -> Option<Model> {
        self.draft
            .model
            .as_ref()
            .or_else(|| self.thread().map(|t| &t.model_selection))
            .or_else(|| match self.draft_defaults() {
                Some(defaults) => defaults.model_selection.as_ref(),
                None => self
                    .project()
                    .and_then(|p| p.default_model_selection.as_ref())
                    .or(self.default_model.as_ref()),
            })
            .cloned()
            .or_else(|| {
                let p = self.providers.iter().find(|p| {
                    p.enabled_for(&self.target.project)
                        && p.status == "ready"
                        && !p.models.is_empty()
                })?;
                let m = p
                    .models
                    .iter()
                    .find(|m| m.is_default)
                    .or_else(|| p.models.first())?;
                Some(Model {
                    instance_id: p.id.clone(),
                    model: m.slug.clone(),
                    options: Vec::new(),
                })
            })
    }
    pub fn access(&self) -> &str {
        if !self.draft.access.is_empty() {
            return &self.draft.access;
        }
        self.thread()
            .map(|t| &t.runtime_mode)
            .or_else(|| self.draft_defaults().map(|d| &d.runtime_mode))
            .unwrap_or(&self.default_access)
    }
    pub fn worktree(&self) -> bool {
        self.target.thread.is_none()
            && self
                .draft
                .worktree
                .unwrap_or_else(|| self.draft_defaults().is_some_and(|d| d.worktree))
    }
    pub fn select_command(&self) -> serde_json::Value {
        let mut command = json!({"action":"select","threadId":self.target.thread});
        if self.target.thread.is_none() && !self.target.project.is_empty() {
            command["projectId"] = json!(self.target.project);
        }
        command
    }
    pub fn busy(&self) -> bool {
        self.thread().is_some_and(|t| t.active_run_id.is_some())
    }
    pub fn sending(&self) -> bool {
        self.rewinding()
            || self.pending.is_some()
            || self.editing().is_some_and(crate::queue::Edit::saving)
    }
    pub fn action_in_progress(&self) -> bool {
        self.sending()
            || self.pending_rewind.is_some()
            || self.queue_busy.is_some()
            || self.queue_edits.values().any(crate::queue::Edit::saving)
            || self.review.busy()
            || self.private_input.pending.is_some()
            || self.peers.pending.is_some()
            || self.report.pending.is_some()
            || self.imports.busy()
            || self.preferences.pending.is_some()
            || self.tasks.pending.is_some()
            || self.workflows.busy()
            || self.moves.pending.is_some()
            || self.projects_form.pending.is_some()
            || self
                .library
                .links
                .peer
                .as_ref()
                .is_some_and(|p| p.pair.is_some())
            || self.provider_settings.pending.is_some()
            || self.network.saving.is_some()
            || self.cli.saving()
            || self.inbox.busy()
            || self.export.pending.is_some()
            || self.opening_client.is_some()
            || !self.downloads.is_empty()
            || self.files.tabs.iter().any(crate::files::Editor::saving)
            || self.draft.attachments.iter().any(|a| a.path.is_none())
            || self.suggestion.expanding()
    }
    pub fn toggle(&mut self, panel: Panel) {
        self.picker_key = None;
        if self.preview.is_some()
            || self.rewind.is_some()
            || matches!(
                self.panel,
                Panel::Connections
                    | Panel::Devices
                    | Panel::Peers
                    | Panel::Report
                    | Panel::Imports
                    | Panel::Preferences
                    | Panel::Tasks
                    | Panel::Workflows
                    | Panel::Move
                    | Panel::Projects
                    | Panel::Capture
                    | Panel::Network
                    | Panel::Cli
                    | Panel::Editors
                    | Panel::ProjectScripts
                    | Panel::Bot
                    | Panel::Keybindings
                    | Panel::McpServers
                    | Panel::Storage
                    | Panel::Diagnostics
                    | Panel::Usage
                    | Panel::SavePlan
                    | Panel::Providers
                    | Panel::Private
            )
        {
            self.close_panel();
        }
        self.panel = if self.panel == panel {
            Panel::Closed
        } else {
            panel
        };
        self.field.clear();
    }
    pub fn command(&mut self, command: Value) -> Option<u64> {
        if self.connections.switching() {
            return None;
        }
        self.next_id += 1;
        let request = Request {
            environment_id: self.target.environment.clone(),
            id: self.next_id,
            command,
        };
        let result = self
            .transport
            .as_ref()
            .ok_or("The server is still starting.")
            .and_then(|t| t.send(request));
        if let Err(message) = result {
            self.error = Some(message.into());
            return None;
        }
        Some(self.next_id)
    }
    pub fn close_panel(&mut self) {
        if self.panel == Panel::Quit {
            self.windows.cancel_close();
        }
        self.private_input = Default::default();
        if self.panel == Panel::Comment {
            self.cancel_reference();
            self.comment = None;
        }
        self.dismiss_markup();
        self.references.preview = None;
        self.references.image = None;
        self.library.organizer = Default::default();
        self.cancel_rewind();
        if self.panel == Panel::Providers {
            self.hide_providers();
        }
        if self.panel == Panel::SavePlan {
            self.export = Default::default();
        }
        if self.panel == Panel::Incoming {
            self.release(self.inbox.lookup);
            self.inbox.dismiss();
        }
        if self.panel == Panel::OpenLink {
            self.inbox.field = TextEdit::new("").secure();
        }
        if self.panel == Panel::ProjectScripts && !self.project_scripts.saving() {
            let scripts = &mut self.project_scripts;
            scripts.editor = None;
            scripts.error = None;
            scripts.imports.clear();
            scripts.file = None;
        }
        if self.panel == Panel::Bot {
            self.close_bot_form();
        }
        if self.panel == Panel::Keybindings {
            self.cancel_keybinding();
        }
        if self.panel == Panel::McpServers {
            self.release_mcp_servers();
        }
        if self.panel == Panel::Storage {
            self.release_storage();
        }
        if self.panel == Panel::Diagnostics {
            self.release_diagnostics();
        }
        if self.panel == Panel::Usage {
            self.hide_usage();
        }
        if self.panel == Panel::Editors {
            let picker = std::mem::take(&mut self.editors);
            self.release(picker.watch);
        }
        if self.panel == Panel::Cli && !self.cli.saving() {
            self.cli = Default::default();
        }
        if self.panel == Panel::Network {
            self.close_network();
        }
        if self.panel == Panel::Capture {
            self.capture.reset();
        }
        if self.panel == Panel::Projects {
            self.projects_form = Default::default();
        }
        if self.panel == Panel::Move {
            let form = std::mem::take(&mut self.moves);
            self.release(form.watch);
        }
        if self.panel == Panel::Workflows {
            let flows = std::mem::take(&mut self.workflows);
            self.release(flows.watch);
            self.release(flows.read);
        }
        if self.panel == Panel::Report {
            self.report = Default::default();
        }
        if self.panel == Panel::Imports {
            let form = std::mem::take(&mut self.imports);
            self.release(form.watch);
        }
        if self.panel == Panel::Preferences {
            let old = std::mem::take(&mut self.preferences);
            self.preferences.pending = old.pending;
            self.release(old.watch);
        }
        if self.panel == Panel::Tasks {
            let tasks = std::mem::take(&mut self.tasks);
            self.release(tasks.watch);
            self.release(tasks.catalog.id);
        }
        if self.panel == Panel::Peers {
            let peers = std::mem::take(&mut self.peers);
            self.release(peers.watch);
        }
        if self.panel == Panel::Devices {
            self.hide_devices();
        }
        if self.panel == Panel::Connections {
            self.connections.clear_form();
        }
        self.panel = Panel::Closed;
        if let Some(preview) = self.preview.take()
            && matches!(preview.content, crate::media::Content::Loading)
        {
            self.release(Some(preview.request));
        }
    }

    pub fn open_client(&mut self) {
        self.close_panel();
        if self.opening_client.is_none() {
            self.opening_client = self.command(json!({"action":"openClient"}));
        }
    }

    fn failed_to_open(&mut self, link_id: &str) {
        self.command(json!({"action":"cancelPairing","linkId":link_id}));
        self.error = Some("Could not open the system browser.".into());
    }

    pub fn release(&mut self, watch: Option<u64>) {
        if let Some(watch_id) = watch {
            self.command(json!({"action":"release","watchId":watch_id}));
        }
    }

    pub fn thread_action(&mut self, action: &str) {
        if let Some(id) = &self.target.thread {
            self.command(json!({"action":action,"threadId":id}));
        }
        // The lists leave out archived projects, so the thread alone would come back to nowhere.
        if action == "unarchive"
            && let Some(id) = self.project().filter(|p| p.archived).map(|p| p.id.clone())
        {
            self.command(json!({"action":"project","projectId":id,"archived":false}));
        }
        self.close_panel();
    }
    pub(crate) fn draft_mut(&mut self, target: &Target) -> Option<&mut Draft> {
        if *target == self.target {
            Some(&mut self.draft)
        } else {
            self.profile_changed();
            self.drafts.get_mut(target)
        }
    }

    pub fn switch(&mut self, target: Target, tx: &mut Tx) {
        self.left_landing();
        self.close_panel();
        self.error = None;
        if self.tools.overlay_sidebar {
            self.sidebar = false;
        }
        let changed = self.target != target;
        if self.windows.focus(&target) || (changed && self.redirect(target.clone())) {
            return;
        }
        if changed {
            self.release_pictures();
            self.release_activity();
            let follow = self.details.follow.take();
            self.release(follow.map(|p| p.id));
            self.cancel_reference();
            for id in std::mem::take(&mut self.checking_paths).into_keys() {
                self.release(Some(id));
            }
            let old = std::mem::take(&mut self.draft);
            if !self.target.project.is_empty() {
                self.drafts.insert(self.target.clone(), old);
            }
            if self.target.project != target.project
                || self.target.environment != target.environment
            {
                self.switch_forge_project();
            }
            self.target = target;
            self.draft = self.drafts.remove(&self.target).unwrap_or_else(|| {
                let mut draft = Draft::default();
                if let Some(thread) = self.thread() {
                    draft.interaction.clone_from(&thread.interaction_mode);
                }
                draft
            });
            // A crash can leave a saved draft whose first send already created the thread.
            if self.target.thread.is_none() && self.lookup_thread(&self.draft.id).is_some() {
                self.draft.id = uuid::Uuid::new_v4().to_string();
            }
            if let Some(transport) = &self.transport {
                for file in &mut self.draft.attachments {
                    file.load_thumbnail(&transport.images);
                }
            }
            self.cancel_completions();
            self.sync_catalog();
            self.switch_terminal(tx);
            self.switch_files();
            self.switch_review();
            self.switch_checkpoints();
            self.switch_browser();
            self.switch_family();
            self.switch_relations();
            self.details = Details {
                loading: self.target.thread.is_some(),
                ..Details::default()
            };
            self.feedback.clear();
            self.answer.clear();
            self.dispatch = "auto".into();
            self.command(self.select_command());
        }
        if changed || self.thread().is_some_and(|thread| thread.unread) {
            self.visit_thread();
        }
        tx.focus("composer", false);
        tx.scroll_to_bottom("conversation");
    }
    fn visit_thread(&mut self) {
        if self.workspace.operate
            && self.live
            && let Some(thread) = self.thread()
            && !thread.archived
        {
            self.command(json!({"action":"visit","threadId":thread.id}));
        }
    }
    pub fn select_thread(&mut self, id: String, tx: &mut Tx) {
        self.alerts.dismiss(&id);
        let Some(thread) = self.lookup_thread(&id) else {
            return;
        };
        let target = Target {
            environment: self.target.environment.clone(),
            project: thread.project_id.clone(),
            thread: Some(id),
        };
        self.archived = thread.archived
            || self
                .projects()
                .any(|p| p.id == target.project && p.archived);
        self.switch(target, tx);
    }
    pub fn new_thread(&mut self, project: String, tx: &mut Tx) {
        self.archived = false;
        self.switch(
            Target {
                environment: self.target.environment.clone(),
                project,
                thread: None,
            },
            tx,
        );
    }
    pub fn submit_project(&mut self, tx: &mut Tx) {
        let path = self.field.text.trim();
        if self.local() && std::path::Path::new(path).is_absolute() {
            let folder = path.into();
            self.close_panel();
            self.open_local_folders(&[folder], tx);
        } else if !path.is_empty() {
            self.command(json!({"action":"addProject","path":path}));
        }
    }
    pub fn pick_project(&mut self, tx: &mut Tx) {
        if !self.local() {
            self.toggle(Panel::Project);
            tx.focus("panel-field", false);
            return;
        }
        self.close_panel();
        tx.open_folder(
            rune::FileDialogOptions {
                title: "Open project".into(),
                ..Default::default()
            },
            |s: &mut Self, answer, tx| match answer {
                _ if !s.local() => {}
                Ok(Some(folder)) => s.open_local_folders(&[folder], tx),
                Ok(None) => {}
                Err(_) => {
                    s.toggle(Panel::Project);
                    tx.focus("panel-field", false);
                }
            },
        );
    }
    pub fn send(&mut self, tx: &mut Tx) {
        if !self.can_send() {
            return;
        }
        if self.editing().is_some() {
            self.save_queue_edit();
            return;
        }
        if self.local_command(tx) {
            return;
        }
        let Some(model) = self.model() else {
            self.error = Some("Choose a model before sending.".into());
            self.toggle(Panel::Models);
            tx.focus("panel-field", false);
            return;
        };
        if self
            .providers
            .iter()
            .any(|p| p.id == model.instance_id && !p.enabled_for(&self.target.project))
        {
            self.error = Some(
                "This provider is disabled here. Choose another model or enable it in Providers."
                    .into(),
            );
            self.toggle(Panel::Models);
            tx.focus("panel-field", false);
            return;
        }
        let text = self.draft.input.text.clone();
        let files = self.draft.files_for_prompt().cloned().collect::<Vec<_>>();
        let mut request = json!({"action":"send","cwd":self.workspace_cwd(),"projectId":self.target.project, "threadId": self.target.thread,
            "draftId":self.draft.id,"text":text,"attachments":files,"modelSelection":model,"runtimeMode":self.access(),
            "interactionMode":self.draft.interaction,"dispatch":self.dispatch});
        let mut spans = vec![];
        if let Some(context) = self.draft.context() {
            request["context"] = json!(&context);
            spans = context.spans;
        }
        if self.draft.fresh.is_some() {
            request["freshContext"] = json!(true);
        }
        if self.target.thread.is_none()
            && self.worktree()
            && let Some(project) = self.project()
        {
            let mut workspace = json!({"projectCwd":project.workspace_root});
            for (field, value) in [
                ("baseBranch", &self.draft.base.text),
                ("branch", &self.draft.branch.text),
            ] {
                if !value.trim().is_empty() {
                    workspace[field] = json!(value.trim());
                }
            }
            request["worktree"] = workspace;
        }
        if let Some(id) = self.command(request) {
            self.pending = Some(PendingSend {
                id,
                target: self.target.clone(),
                text,
                spans,
                attachments: files,
                fresh: self.draft.fresh,
            });
            self.close_panel();
            self.error = None;
        }
    }
    fn finish(
        &mut self,
        id: u64,
        thread_id: Option<String>,
        project_id: Option<String>,
        error: Option<String>,
        tx: &mut Tx,
    ) {
        self.checking_paths.remove(&id);
        self.references.failed(id);
        self.opening_client.take_if(|request| *request == id);
        self.queue_result(id, error.is_none(), tx);
        let pending = self.pending.take_if(|p| p.id == id);
        if let Some(message) = error {
            if self.plan_finished(id, Some(message.clone())) {
                return;
            }
            self.browser.failed(id, &message);
            self.network.failed(id, &message);
            self.editor_reply(crate::editors::Reply {
                id,
                error: Some(message.clone()),
                ..Default::default()
            });
            self.cli.receive(crate::cli::Reply {
                id,
                state: None,
                error: Some(message.clone()),
            });
            self.provider_settings.failed(id, &message);
            self.peers.failed(id, &message);
            self.bots.failed(id, &message);
            self.tasks.failed(id, &message);
            self.workflows.failed(id, &message);
            self.move_failed(id, &message);
            self.devices.failed(id, &message);
            self.files.failed(Some(id), &message);
            self.forge.failed(Some(id), &message);
            self.review.failed(Some(id), &message);
            self.rewind_failure(Some(id));
            if self.checkpoints.read == Some(id) {
                self.checkpoints.read = None;
                self.checkpoints.error = Some(message.clone());
            }
            self.error = Some(message);
            return;
        }
        if let Some(pending) = pending {
            let active = pending.target == self.target;
            if let Some(draft) = self.draft_mut(&pending.target) {
                draft
                    .attachments
                    .retain(|item| !pending.attachments.iter().any(|sent| sent.id == item.id));
                if draft.fresh == pending.fresh {
                    draft.fresh = None;
                }
                if draft.input.text == pending.text && draft.spans() == pending.spans {
                    draft.input.clear();
                    draft.records.clear();
                    draft.screenshots.clear();
                }
                if thread_id.as_deref() == Some(&draft.id) {
                    draft.id = uuid::Uuid::new_v4().to_string();
                }
            }
            if !active {
                return;
            }
            self.dispatch = "auto".into();
            tx.scroll_to_bottom("conversation");
        }
        if let Some(id) = project_id {
            self.new_thread(id, tx);
        }
        if let Some(id) = thread_id
            && self.target.thread.as_deref() != Some(&id)
        {
            let project = self
                .workspace
                .threads
                .iter()
                .find(|t| t.id == id)
                .map_or_else(|| self.target.project.clone(), |t| t.project_id.clone());
            self.switch(
                Target {
                    environment: self.target.environment.clone(),
                    project,
                    thread: Some(id),
                },
                tx,
            );
        }
    }

    pub fn receive(&mut self, event: Event, tx: &mut Tx) {
        match event {
            Event::Window { .. } | Event::SaveConnections { .. } => {
                unreachable!("handled by the private transport")
            }
            Event::Reference(reply) => self.reference_reply(reply, tx),
            Event::SshPrompt(login) => {
                self.connections.login = Some(login);
                self.connections.password = TextEdit::new("").secure();
                tx.focus("ssh-password", false);
            }
            Event::SshPromptClosed { id } => {
                if self.connections.login.take_if(|p| p.id == id).is_some() {
                    self.connections.password = TextEdit::new("").secure();
                }
            }
            Event::Activation(request) => self.activate(request),
            Event::ActivationCancelled { id } => {
                self.activation.take_if(|p| p.id == id);
            }
            Event::StorageUnavailable => self.connections.temporary = true,
            Event::Environments { environments } => self.connections.update(environments),
            Event::EnvironmentStatus(status) => {
                self.connections
                    .statuses
                    .insert(status.environment_id.clone(), status);
            }
            Event::EnvironmentChanged {
                id,
                environment_id,
                primary,
            } => {
                if self.connections.request == id {
                    self.enter_environment((!primary).then_some(environment_id), tx);
                }
            }
            Event::Relations(reply) => self.relations_reply(reply, tx),
            Event::RelatedPreview(reply) => self.related_preview(*reply, tx),
            Event::Linked(reply) => self.linked_update(*reply, tx),
            Event::LinkedDetail(reply) => self.linked_body(reply),
            Event::LinkedPair(reply) => self.linked_connection(reply, tx),
            Event::Move(reply) => self.move_reply(*reply, tx),
            Event::Peers(reply) => self.peer_reply(*reply, tx),
            Event::Workflows(reply) => self.workflow_reply(*reply, tx),
            Event::Tasks(reply) => self.task_reply(*reply, tx),
            Event::Imports(reply) => self.import_reply(reply, tx),
            Event::Preferences(reply) => self.preferences_reply(reply),
            Event::ServerVersion(version) => self.server_version(version),
            Event::ServerUpdate(reply) => self.server_update_reply(reply),
            Event::Bots(observed) => self.bots_observed(observed, tx),
            Event::Bot(reply) => self.bot_reply(*reply, tx),
            Event::ProjectScripts(observed) => self.project_scripts_observed(observed),
            Event::ProjectScript(reply) => self.project_script_reply(reply, tx),
            Event::Keybindings(observed) => self.keybindings_observed(observed),
            Event::Keybinding(reply) => self.keybinding_reply(reply),
            Event::McpServers(reply) => self.mcp_servers_reply(reply),
            Event::StorageSettings(reply) => self.storage_reply(*reply),
            Event::Diagnostics(reply) => self.diagnostics_reply(*reply),
            Event::Themes(observed) => self.themes_observed(observed),
            Event::Usage(reply) => self.usage_reply(*reply),
            Event::Devices(reply) => self.device_reply(*reply, tx),
            Event::PrivateInput(reply) => self.private_reply(reply, tx),
            Event::Network(reply) => self.network_reply(reply, tx),
            Event::Cli(reply) => self.cli.receive(reply),
            Event::Editors(reply) => self.editor_reply(*reply),
            Event::Incoming { id, link } => self.received_link(id, link.map(|l| *l)),
            Event::CopyLink { id, url } => self.copied_link(id, url, tx),
            Event::ProviderSettings(reply) => self.provider_reply(*reply, tx),
            Event::BrowserTabs(update) => self.browser_tabs(update, tx),
            Event::Browser(reply) => self.browser_reply(*reply, tx),
            Event::BrowserFrame(_) => unreachable!("decoded on the browser worker"),
            Event::Notification(alert) => self.notify(alert, tx),
            Event::Attachment { id, result } => self.attachment_reply(id, result),
            Event::OpenClient { url, link_id } => {
                self.opening_client = None;
                let id = link_id.clone();
                if tx
                    .open_url_redacted_then(&url, move |s: &mut Self, result, _| {
                        if result.is_err() {
                            s.failed_to_open(&id);
                        }
                    })
                    .is_err()
                {
                    self.failed_to_open(&link_id);
                }
            }
            Event::Terminals { terminals } => self.terminal.tabs = terminals,
            Event::Archives(reply) => self.archive_response(reply),
            Event::Family { id, failed } => self.family_response(id, failed),
            Event::Matches(reply) => self.search_result(reply),
            Event::Found(reply) => self.found(reply, tx),
            Event::Forge(reply) => self.forge_reply(*reply, tx),
            Event::Review(reply) => self.review_reply(reply),
            Event::CheckpointDiff(reply) => self.checkpoint_reply(reply),
            Event::Rewind(reply) => self.rewind_reply(*reply, tx),
            Event::Catalog(catalog) => self.receive_catalog(catalog),
            Event::DroppedPaths(result) => self.dropped_paths(result, tx),
            Event::Completion(reply) => self.complete(reply, tx),
            Event::Files(reply) => self.file_reply(reply, tx),
            Event::Terminal(frame) => self.terminal_output(frame, tx),
            Event::TerminalLink(link) => self.terminal_link(link, tx),
            Event::Activity(reply) => {
                if let Some(key) = self.activity_reply(reply) {
                    tx.keep_on_screen(format!("toggle-{key}"));
                }
            }
            Event::FileLink(link) => self.file_link(link, tx),
            Event::Connection { status, error } => {
                if status != "connected" {
                    self.live = false;
                }
                self.connections.failure = error;
                self.connection = status;
            }
            Event::Shell {
                status,
                data,
                error,
            } => {
                self.live = status == "live";
                if error.is_some() {
                    self.error = error;
                }
                if let Some(data) = data {
                    let was_archived = self.thread().map(|t| t.archived);
                    let gained_access = !self.workspace.operate && data.operate;
                    self.workspace = data;
                    self.validate_terminal();
                    if let Some(thread) = self.thread()
                        && thread.project_id != self.target.project
                    {
                        self.target.project = thread.project_id.clone();
                    }
                    self.validate_private(tx);
                    self.validate_peers();
                    self.validate_move();
                    self.validate_project_form();
                    self.check_popout(tx);
                    if self.live {
                        if gained_access {
                            self.visit_thread();
                        }
                        match (was_archived, self.thread().map(|t| t.archived)) {
                            (Some(true), Some(false)) => {
                                self.archived = false;
                                self.switch_family();
                            }
                            (Some(false), Some(true)) => self.archived = true,
                            (Some(false), None)
                                if self.workspace.removed.as_ref()
                                    == self.target.thread.as_ref() =>
                            {
                                self.archived = true;
                                self.load_archive();
                            }
                            _ => (),
                        }
                        self.restore_target(tx);
                        let restarted = self.recovery.live(tx.clock());
                        let replaced = self.carry_over.take_resync();
                        if replaced && self.project().is_none() {
                            // The copied database has other ids; a project that exists is picked below.
                            self.target.project.clear();
                            self.target.thread = None;
                        }
                        if replaced || restarted {
                            self.resync(tx);
                        }
                    }
                    let fallback = self.target.project.is_empty();
                    if fallback
                        && let Some(p) = self.workspace.projects.iter().find(|p| !p.archived)
                    {
                        self.new_thread(p.id.clone(), tx);
                    }
                    if self.live {
                        self.land(fallback, tx);
                    }
                    if !self.target.project.is_empty() {
                        self.switch_files();
                        self.switch_review();
                    }
                }
                self.sync_catalog();
            }
            Event::Providers {
                providers,
                fresh_context,
                default_model_selection,
                default_runtime_mode,
            } => {
                self.fresh_context = fresh_context;
                self.providers = providers;
                self.default_model = default_model_selection;
                self.sync_catalog();
                if let Some(mode) = default_runtime_mode {
                    self.default_access = mode;
                }
            }
            Event::DraftDefaults(defaults) => self.draft_defaults = Some(defaults),
            Event::Thread {
                thread_id,
                status,
                has_more,
                loading,
                patch,
                error,
            } => {
                if self.popped() || self.target.thread.as_ref() != Some(&thread_id) {
                    return;
                }
                if status == "deleted" {
                    if self.deleted_popout(tx) {
                        return;
                    }
                    let deleted = self.target.clone();
                    self.new_thread(self.target.project.clone(), tx);
                    self.drafts.remove(&deleted);
                    self.profile_changed();
                    return;
                }
                if error.is_some() {
                    self.error = error;
                }
                self.details.has_more = has_more;
                self.details.loading = loading || (patch.is_none() && status != "live");
                if let Some(mut patch) = patch {
                    let first = patch.reset;
                    if !first
                        && patch.insert.len() > patch.remove
                        && let Some(next) = self
                            .details
                            .items
                            .get(patch.start.saturating_add(patch.remove))
                    {
                        tx.keep_on_screen(format!("item-{}", next.id));
                    }
                    if let Some(turns) = patch.turns.take() {
                        self.update_checkpoints(turns);
                    }
                    if !self.details.apply(patch) {
                        self.command(json!({"action":"select","threadId":thread_id}));
                        return;
                    }
                    self.refresh_activity();
                    if first {
                        tx.scroll_to_bottom("conversation");
                    }
                }
                self.validate_private(tx);
                self.validate_peers();
                self.validate_move();
                self.reveal_hit(tx);
            }
            Event::Result {
                id,
                paired,
                snooze,
                ssh_hosts,
                thread_id,
                project_id,
                commit_error,
                error,
            } => {
                if self.workspace_changed(
                    id,
                    project_id.as_deref(),
                    commit_error.as_deref(),
                    error.as_deref(),
                    tx,
                ) {
                    return;
                }
                if self.link_result(
                    id,
                    project_id.as_deref(),
                    thread_id.as_deref(),
                    error.as_deref(),
                    tx,
                ) {
                    return;
                }
                if self.report.pending == Some(id) {
                    self.report.pending = None;
                    if error.is_some() {
                        self.report.error = error;
                    } else {
                        self.close_panel();
                        tx.focus("composer", false);
                    }
                    return;
                }
                if self.private_input.pending == Some(id) {
                    self.private_input.pending = None;
                    if self.panel == Panel::Private {
                        self.private_input.error = error;
                    } else {
                        self.private_input = Default::default();
                        self.error = error;
                    }
                    return;
                }
                if self.mcp_servers.pending == Some(id) {
                    self.mcp_servers.pending = None;
                    self.mcp_servers.error = error;
                    return;
                }
                if self.storage_failed(id, error.as_deref())
                    || self.diagnostics_failed(id, error.as_deref())
                {
                    return;
                }
                if self.relation_result(id, error.as_deref(), tx)
                    || self.organization_result(id, snooze, error.as_deref())
                {
                    return;
                }
                if self.connections.request == Some(id) {
                    if let Some(hosts) = ssh_hosts {
                        self.connections.discovered = hosts;
                    }
                    self.connection_result(paired, error);
                } else {
                    self.finish(id, thread_id, project_id, error, tx)
                }
            }
            Event::Error { message } => self.error = Some(message),
            Event::Fatal { message } => {
                self.server_gone(&message);
                if self.carry_over.stopped() {
                    self.error = Some(
                        "The local server stopped while bringing over T3 Code data. Try again."
                            .into(),
                    );
                }
                self.server_lost(message, tx);
            }
            Event::CarryOver(status) => self.carry_over.receive(status),
        }
    }

    /// Drops what only the server that just went away could finish or answer.
    pub(crate) fn server_gone(&mut self, message: &str) {
        self.activation = None;
        self.queue_failed();
        self.browser = Default::default();
        self.network = Default::default();
        self.cli = Default::default();
        self.editors = Default::default();
        self.inbox.reset_host();
        self.export = Default::default();
        self.provider_settings = Default::default();
        self.private_input = Default::default();
        self.peers = Default::default();
        self.report = Default::default();
        self.imports = Default::default();
        self.preferences = Default::default();
        self.server_updates.server_gone();
        self.project_scripts = Default::default();
        self.bots.server_gone(message);
        self.mcp_servers = Default::default();
        self.storage = Default::default();
        self.diagnostics = Default::default();
        self.usage.reset();
        let keys = &mut self.keybindings;
        (keys.writable, keys.saving, keys.edit) = (false, None, None);
        self.tasks = Default::default();
        if self.panel == Panel::Workflows {
            self.workflows.pending = None;
            self.workflows.confirm = None;
            self.workflows.error = Some(message.to_owned());
            self.workflows.access = None;
        }
        self.moves = Default::default();
        self.projects_form = Default::default();
        self.capture.reset();
        self.devices = Default::default();
        if matches!(
            self.panel,
            Panel::Devices
                | Panel::Usage
                | Panel::Peers
                | Panel::Report
                | Panel::Imports
                | Panel::Preferences
                | Panel::Tasks
                | Panel::Move
                | Panel::Projects
                | Panel::Capture
                | Panel::Network
                | Panel::Cli
                | Panel::Editors
                | Panel::ProjectScripts
                | Panel::McpServers
                | Panel::Storage
                | Panel::Diagnostics
                | Panel::SavePlan
                | Panel::Incoming
                | Panel::OpenLink
                | Panel::Providers
                | Panel::Organize
                | Panel::Private
        ) {
            self.panel = Panel::Closed;
        }
        self.connections.stop_request();
        self.connections.login = None;
        self.connections.password = TextEdit::new("").secure();
        self.rewind_failure(None);
        self.files.failed(None, message);
        self.forge.failed(None, message);
        self.review.failed(None, message);
        if self.checkpoints.read.take().is_some() {
            self.checkpoints.error = Some(message.to_owned());
        }
        self.opening_client = None;
        self.checking_paths.clear();
        self.references = Default::default();
        self.suggestion = Default::default();
        self.connection = "offline".into();
        self.live = false;
        self.pending = None;
        self.details.loading = false;
        self.details.follow = None;
        self.details.pictures = Default::default();
        self.details
            .activity
            .retain(|_, view| view.pending.is_none());
        self.terminal.suspend();
        self.library.disconnected();
        self.catalog.id = None;
        self.downloads.clear();
        if let Some(preview) = &mut self.preview {
            preview.disconnected();
        }
        self.dismiss_markup();
        if self.panel == Panel::Markup {
            self.panel = Panel::Closed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime() -> Runtime<State> {
        let mut state = State::default();
        state.target.project = "project".into();
        state.live = true;
        state.workspace = serde_json::from_value(
            json!({"operate":true,"terminalAccess":"operate","projects":[{
            "id":"project","title":"Armada","workspaceRoot":"/work","pinned":false,"archived":false
        },{
            "id":"second","title":"Other","workspaceRoot":"/another","pinned":false,"archived":false
        }],"threads":[]}),
        )
        .unwrap();
        Runtime::new(state, crate::ui::view, (960., 680.), Env::default())
    }

    #[test]
    fn switching_from_a_commit_to_the_whole_pull_request_replaces_reused_diff_rows() {
        use crate::forge::Reference;
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let target = Reference::Pull {
            project_id: "project".into(),
            host: "forge.test".into(),
            repository: "owner/app".into(),
            number: 39,
        };
        rt.update(|s, tx| s.read_forge(target, tx));
        let request = receive().unwrap();
        let item = json!({
            "project":"Armada","scope":"owner/app","displayKey":"#39","title":"Verify release",
            "state":"open","labels":[],"updatedAt":"2026-05-01","url":"https://forge.test/owner/app/pull/39"
        });
        let reply = |id: serde_json::Value, kind: &str, data: serde_json::Value| {
            serde_json::from_value(
                json!({"type":"forge","id":id,"result":{"kind":kind,"data":data}}),
            )
            .unwrap()
        };
        rt.update(|s, tx| {
            s.receive(
                reply(
                    request["id"].clone(),
                    "pull",
                    json!({
                        "item":item,"body":"","headSha":"head-sha","supportsDiff":true
                    }),
                ),
                tx,
            );
        });
        let mut patch = |commit: Option<&str>, path: &str, first: &str| {
            rt.update(|s, tx| s.forge_patch(commit.map(String::from), tx));
            rt.frame(0.);
            let sent = receive().unwrap();
            assert_eq!(sent["command"]["request"]["input"]["commit"], json!(commit));
            let patch = format!(
                "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,2 +1,3 @@\n {first}\n common\n+another\n"
            );
            rt.update(|s, tx| {
                s.receive(
                    reply(
                        sent["id"].clone(),
                        "diff",
                        json!({"patch":patch,"truncated":false}),
                    ),
                    tx,
                )
            });
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            rt.elements()
                .into_iter()
                .filter(|el| !el.exiting)
                .filter_map(|el| el.text)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let first = patch(Some("rev-1"), "a.txt", "old-header");
        assert!(first.contains("old-header"), "{first}");
        let second = patch(None, "b.txt", "new-header");
        assert!(
            second.contains("new-header") && !second.contains("old-header"),
            "{second}"
        );
    }

    #[test]
    fn an_unreadable_forge_reply_ends_the_read_and_a_machine_switch_drops_the_reader() {
        use crate::forge::{Reference, Tab};
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.state.live = true;
        let reply = |id: &serde_json::Value, kind: &str, data: serde_json::Value| {
            serde_json::from_value(
                json!({"type":"forge","id":id,"result":{"kind":kind,"data":data}}),
            )
            .unwrap()
        };
        let note = |id: &str| json!({"id":id,"body":id,"createdAt":"2026-05-01T00:00:00Z"});
        rt.update(|s, tx| {
            let target = Reference::Pull {
                project_id: "project".into(),
                host: "forge.test".into(),
                repository: "owner/app".into(),
                number: 39,
            };
            s.read_forge(target, tx);
            let item = json!({
                "project":"Armada","scope":"owner/app","displayKey":"#39","title":"Verify release",
                "state":"open","labels":[],"updatedAt":"2026-05-01","url":"https://forge.test/owner/app/pull/39"
            });
            let detail = json!({"item":item,"body":"","supportsDiff":true});
            s.receive(reply(&receive().unwrap()["id"], "pull", detail), tx);

            s.forge_tab(Tab::Checks, tx);
            s.receive(reply(&receive().unwrap()["id"], "checks", json!(null)), tx);
            assert!(!s.forge.loading());
            assert!(s.forge.error.is_some());

            s.forge_tab(Tab::Conversation, tx);
            let thread = json!({
                "id":"thread","isResolved":false,"isOutdated":false,
                "comments":[note("first")],"nextCommentsCursor":"next"
            });
            let activity =
                json!({"truncated":false,"comments":[],"commits":[],"threads":[thread]});
            s.receive(reply(&receive().unwrap()["id"], "activity", activity), tx);
            s.older_comments(Some(0));
            let page = json!({"comments":[note("first"), note("second")]});
            s.receive(reply(&receive().unwrap()["id"], "replies", page), tx);
            let replies = &s.forge.reader.activity.as_ref().unwrap().threads[0].comments;
            let order: Vec<_> = replies.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(order, ["first", "second"]);

            s.forge_tab(Tab::Checks, tx);
            let held = receive().unwrap();
            s.enter_environment(Some("build".into()), tx);
            let released = receive().unwrap();
            assert_eq!(released["command"]["watchId"], held["id"]);
            assert_eq!(released["environmentId"], held["environmentId"]);
            assert!(s.forge.selected.is_none() && !s.forge.loading());
        });
    }

    #[test]
    fn carrying_data_over_restarts_the_server_and_rereads_the_view_once_it_is_live() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value| serde_json::from_value::<Event>(value).unwrap();
        let dev = json!({"operate":true,"projects":[{
            "id":"dev","title":"armada","workspaceRoot":"/repo","pinned":false,"archived":false
        }],"threads":[]});
        rt.update(move |s, tx| {
            s.receive(
                event(json!({"type":"shell","status":"live","data":dev})),
                tx,
            );
            assert!(!s.carry_over_offered(), "the bridge offered nothing");
            s.receive(
                event(json!({"type":"carryOver","source":"/home/me/.t3","bootstrapRoot":"/repo"})),
                tx,
            );
            s.start_carry_over();
            assert!(
                !s.carry_over.running,
                "nothing starts without the confirmation"
            );
            s.ask_carry_over(tx);
            s.start_carry_over();
            assert!(s.carry_over.running && !s.live && !s.carry_over_offered());
            assert_eq!(s.connection, "restarting");
            assert!(
                s.recovery.message.is_none(),
                "a requested restart is not a crash"
            );

            let done = json!({"type":"carryOver","source":null,"bootstrapRoot":"/repo",
                "result":{"projects":4,"threads":12}});
            s.receive(event(done), tx);
            while receive().is_some() {}
            let copied = json!({"operate":true,"projects":[{
                "id":"app","title":"app","workspaceRoot":"/work/app","pinned":false,"archived":false
            }],"threads":[]});
            s.receive(
                event(json!({"type":"shell","status":"live","data":copied})),
                tx,
            );
            let sent: Vec<_> = std::iter::from_fn(&receive)
                .map(|w| w["command"].clone())
                .collect();
            assert!(sent.contains(&json!({"action":"select","threadId":null,"projectId":"app"})));
            assert_eq!(s.target.project, "app", "the project that was open is gone");
            assert!(!s.carry_over_offered());
            assert_eq!(
                s.carry_over.outcome,
                Some(crate::carry_over::Outcome::Done(
                    crate::carry_over::Counts {
                        projects: 4,
                        threads: 12
                    }
                ))
            );
        });
    }

    #[test]
    fn a_lost_server_ends_every_wait_and_the_next_live_shell_reopens_the_same_thread() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let shell = || {
            serde_json::from_value::<Event>(json!({"type":"shell","status":"live","data":{
                "operate":true,"projects":[
                {"id":"project","title":"Armada","workspaceRoot":"/work","pinned":false,"archived":false}],
                "threads":[{"id":"one","title":"Review","projectId":"project",
                "modelSelection":{"instanceId":"test","model":"test"},"runtimeMode":"approval-required",
                "interactionMode":"default","status":"completed","updatedAt":50,
                "archived":false,"pinned":false,"settled":false,"attention":false}]}}))
            .unwrap()
        };
        rt.update(|s, tx| {
            s.receive(shell(), tx);
            s.select_thread("one".into(), tx);
            s.draft.input.insert("keep this");
            s.send(tx);
            s.read_forge(
                crate::forge::Reference::Pull {
                    project_id: "project".into(),
                    host: "forge.test".into(),
                    repository: "owner/app".into(),
                    number: 39,
                },
                tx,
            );
            assert!(s.sending() && s.details.loading && s.forge.loading());
            while receive().is_some() {}

            s.receive(
                Event::Fatal {
                    message: "The local server disconnected.".into(),
                },
                tx,
            );
            assert!(!s.action_in_progress() && !s.details.loading && !s.forge.loading());
            assert_eq!(s.connection, "restarting");
            assert!(s.recovery.message.is_some() && !s.recovery.gave_up());

            s.receive(shell(), tx);
            let mut sent = std::iter::from_fn(&receive).map(|wire| wire["command"].clone());
            assert!(sent.any(|c| c == json!({"action":"select","threadId":"one"})));
            assert_eq!(s.target.thread.as_deref(), Some("one"));
            assert_eq!(s.draft.input.text, "keep this");
            assert!(s.details.loading && s.recovery.message.is_none());
        });
    }

    #[test]
    fn a_server_update_never_stays_running_after_a_switch_or_a_lost_server() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value: serde_json::Value| serde_json::from_value::<Event>(value).unwrap();
        let host = |id: &str, primary: bool, outdated: bool| json!({"id":id,"label":id,"primary":primary,"enabled":true,"pinned":false,"outdated":outdated});
        let version = |offer: serde_json::Value, progress: serde_json::Value| {
            event(
                json!({"type":"serverVersion","environmentId":"local","offer":offer,"progress":progress}),
            )
        };
        let offer = |update: bool| {
            json!({"serverVersion":"0.1.10","targetVersion":"0.1.17","update":update,
                "note":(!update).then_some("This connection cannot update this server.")})
        };
        let idle = json!({"status":"idle"});
        let running = json!({"status":"running","stage":"resuming","targetVersion":"0.1.17"});
        rt.update(|s, tx| {
            s.receive(event(json!({"type":"environments","environments":[
                host("local", true, false), host("build", false, false), host("old", false, true)
            ]})), tx);
            s.receive(version(offer(false), idle.clone()), tx);
            assert!(!s.server_update_actionable());
            s.update_server("local".into(), false);
            assert!(receive().is_none(), "a read-only connection sends no update");

            s.receive(version(offer(true), idle.clone()), tx);
            s.update_server("local".into(), false);
            let sent = receive().unwrap();
            assert_eq!(sent["command"]["request"]["type"], "update");
            s.receive(version(offer(true), running), tx);
            s.receive(version(offer(true), idle), tx);
            assert!(s.server_updates.busy("local"), "the reply settles a pending update");
            s.update_server("old".into(), false);
            assert_eq!(receive().unwrap()["command"]["request"]["type"], "updateOutdated");

            s.enter_environment(Some("build".into()), tx);
            assert!(!s.server_updates.busy("local"));
            assert!(s.server_updates.busy("old"), "a blocked host updates across switches");
            let late = json!({"type":"serverUpdate","id":sent["id"],"environmentId":"local","error":"Stopped."});
            s.receive(event(late), tx);
            assert!(s.server_updates.failure("local").is_none());

            s.receive(event(json!({"type":"fatal","message":"Stopped."})), tx);
            assert!(!s.server_updates.busy("old"));
        });
    }

    #[test]
    fn a_project_action_opens_its_terminal_only_in_the_workspace_that_ran_it() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value: serde_json::Value| serde_json::from_value::<Event>(value).unwrap();
        let observed = |writable: bool| {
            event(
                json!({"type":"projectScripts","writable":writable,"projects":[{
                "id":"project","primary":"test","scripts":[{"id":"test","name":"Test",
                "label":"Test","command":"vp test","icon":"test","runOnWorktreeCreate":false}]}]}),
            )
        };
        rt.update(|s, tx| {
            s.receive(observed(false), tx);
            assert_eq!(s.primary_project_script().unwrap().id, "test");
            s.run_project_script("test".into(), tx);
            let sent = receive().unwrap();
            let request = &sent["command"]["request"];
            assert_eq!(request["threadId"], json!(s.draft.id));
            assert_eq!(request["active"], serde_json::Value::Null);
            let reply = |id: &serde_json::Value, terminal: &str| {
                event(json!({"type":"projectScript","id":id,"terminalId":terminal}))
            };
            s.receive(reply(&sent["id"], "term-2"), tx);
            assert_eq!(s.terminal.pane().unwrap().id, "term-2");

            s.run_project_script("test".into(), tx);
            let late = receive().unwrap();
            s.target.thread = Some("elsewhere".into());
            s.receive(reply(&late["id"], "term-3"), tx);
            assert_eq!(
                s.terminal.pane().unwrap().id,
                "term-2",
                "a late reply stays put"
            );
            s.target.thread = None;

            s.edit_project_script(Some("test".into()), tx);
            assert!(
                s.project_scripts.editor.is_none(),
                "a read-only connection cannot edit"
            );
            s.receive(observed(true), tx);
            s.show_project_scripts();
            receive().unwrap();
            s.edit_project_script(Some("test".into()), tx);
            let editor = s.project_scripts.editor.as_mut().unwrap();
            editor.name = TextEdit::new("Unit tests");
            s.save_project_script();
            let save = receive().unwrap();
            assert_eq!(
                save["command"]["request"],
                json!({"type":"save","projectId":"project","scriptId":"test","fields":{
                    "name":"Unit tests","command":"vp test","icon":"test",
                    "runOnWorktreeCreate":false}})
            );
            s.receive(
                event(json!({"type":"projectScript","id":save["id"],"saved":true})),
                tx,
            );
            assert!(s.project_scripts.editor.is_none());
            assert!(s.panel == Panel::ProjectScripts);
        });
    }

    #[test]
    fn storage_rules_save_in_their_scope_and_cleanup_runs_only_after_confirming() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value: serde_json::Value| serde_json::from_value::<Event>(value).unwrap();
        let rule = |key: &str, control: serde_json::Value| json!({"key":key,"title":key,"description":"","locked":null,"control":control});
        let view = |id: &serde_json::Value, writable: bool| {
            let rules = json!({"notice":null,"advanced":[],
                "rules":[rule("worktreeOnDelete", json!({"kind":"switch","on":false})),
                    rule("worktreeAfterDays", json!({"kind":"days","days":null}))]});
            let mut environment = rules.clone();
            environment["retention"] =
                json!([rule("logsAfterDays", json!({"kind":"days","days":14}))]);
            let mut project = rules;
            project["mode"] = json!("custom");
            project["modeNote"] = json!("Use these rules for this project.");
            project["modeLocked"] = json!(null);
            event(
                json!({"type":"storageSettings","id":id,"view":{"writable":writable,
                "reason":null,"environment":environment,"project":project,"database":null,
                "cleanup":{"allowed":true,"hasRules":true,"note":null,"finishedAt":null,
                "detail":"Cleanup hasn't run yet.","report":null}}}),
            )
        };
        rt.update(|s, tx| {
            s.target.project.clear();
            s.show_storage();
            assert_eq!(receive().unwrap()["command"]["request"], json!({"type":"observe"}));
            s.close_panel();
            receive().unwrap();

            s.target.project = "project".into();
            s.show_storage();
            let observe = receive().unwrap();
            assert_eq!(
                observe["command"],
                json!({"action":"storageSettings","request":{"type":"observe","projectId":"project"}})
            );
            let watch = observe["id"].clone();
            s.receive(view(&watch, true), tx);

            s.toggle_storage_rule("worktreeAfterDays", tx);
            assert!(receive().is_none() && s.storage.drafts.contains_key("worktreeAfterDays"));
            s.save_storage_days("worktreeAfterDays");
            let save = receive().unwrap();
            assert_eq!(
                save["command"]["request"],
                json!({"type":"set","change":{"key":"worktreeAfterDays","value":8}})
            );
            s.receive(event(json!({"type":"storageSettings","id":save["id"],"saved":true})), tx);
            assert!(s.storage.drafts.is_empty());
            s.toggle_storage_rule("logsAfterDays", tx);
            assert_eq!(
                receive().unwrap()["command"]["request"]["change"],
                json!({"key":"logsAfterDays","value":null})
            );
            s.storage.pending = None;

            s.storage_scope(true);
            s.toggle_storage_rule("worktreeOnDelete", tx);
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"set","projectId":"project",
                    "change":{"key":"worktreeOnDelete","value":true}})
            );
            s.storage.pending = None;
            s.storage_mode("inherit");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"mode","projectId":"project","mode":"inherit"})
            );
            s.storage.pending = None;

            s.run_storage_cleanup();
            assert!(receive().is_none() && s.storage.confirming);
            s.run_storage_cleanup();
            assert_eq!(receive().unwrap()["command"]["request"], json!({"type":"run"}));

            s.receive(view(&watch, false), tx);
            s.storage_scope(false);
            s.toggle_storage_rule("worktreeOnDelete", tx);
            s.toggle_storage_rule("worktreeAfterDays", tx);
            assert!(receive().is_none() && s.storage.drafts.is_empty());
            s.close_panel();
            assert_eq!(receive().unwrap()["command"], json!({"action":"release","watchId":watch}));
        });
    }

    #[test]
    fn diagnostics_signals_only_after_a_second_press_and_only_with_permission() {
        use crate::diagnostics::Signal;
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value: serde_json::Value| serde_json::from_value::<Event>(value).unwrap();
        let access = |id: &serde_json::Value, read: bool, reason: serde_json::Value| {
            event(json!({"type":"diagnostics","id":id,
                "access":{"canRead":read,"message":null,"signalReason":reason}}))
        };
        let processes = |id: &serde_json::Value| {
            event(
                json!({"type":"diagnostics","id":id,"processes":{"refreshing":false,
                "checkedAt":null,"stats":[],"errors":[],"more":0,"empty":"",
                "rows":[{"pid":42,"startTimeMs":1000,"name":"node","command":"node x",
                    "kind":"Process","cpu":"0.0%","memory":"1 MB","age":"0:01","depth":0}]}}),
            )
        };
        rt.update(|s, tx| {
            s.show_diagnostics();
            let observe = receive().unwrap();
            assert_eq!(
                observe["command"],
                json!({"action":"diagnostics","request":{"type":"observe","windowMs":900000}})
            );
            let watch = observe["id"].clone();
            s.receive(access(&watch, true, json!(null)), tx);
            s.receive(processes(&watch), tx);

            s.signal_process(42, 1000, Signal::Kill);
            assert!(receive().is_none());
            s.diagnostics.confirming = None;
            s.signal_process(42, 1000, Signal::Int);
            s.signal_process(42, 1000, Signal::Kill);
            assert!(receive().is_none());
            s.signal_process(42, 1000, Signal::Kill);
            let signal = receive().unwrap();
            assert_eq!(
                signal["command"]["request"],
                json!({"type":"signal","pid":42,"startTimeMs":1000,"signal":"SIGKILL"})
            );
            s.signal_process(42, 1000, Signal::Int);
            s.signal_process(42, 1000, Signal::Int);
            assert!(receive().is_none());
            s.receive(
                event(json!({"type":"diagnostics","id":signal["id"],"error":"gone"})),
                tx,
            );
            assert_eq!(s.diagnostics.message, Some(("gone".into(), true)));

            s.refresh_diagnostics("processes");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"refresh","section":"processes"})
            );
            s.diagnostics_window(300_000);
            assert_eq!(
                receive().unwrap()["command"],
                json!({"action":"release","watchId":watch})
            );
            let observe = receive().unwrap();
            assert_eq!(
                observe["command"]["request"],
                json!({"type":"observe","windowMs":300000})
            );
            let watch = observe["id"].clone();

            s.receive(access(&watch, true, json!("No signals here.")), tx);
            s.receive(processes(&watch), tx);
            s.signal_process(42, 1000, Signal::Int);
            s.signal_process(42, 1000, Signal::Int);
            assert!(receive().is_none() && s.diagnostics.confirming.is_none());

            s.receive(access(&watch, false, json!(null)), tx);
            assert!(s.diagnostics.processes.is_none());
            s.refresh_diagnostics("traces");
            assert!(receive().is_none());
            s.close_panel();
            assert_eq!(
                receive().unwrap()["command"],
                json!({"action":"release","watchId":watch})
            );
        });
    }

    #[test]
    fn mcp_server_secrets_stay_masked_and_read_only_connections_cannot_edit() {
        use crate::mcp_servers::Mode;
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let event = |value: serde_json::Value| serde_json::from_value::<Event>(value).unwrap();
        let view = |id: &serde_json::Value, writable: bool| {
            event(
                json!({"type":"mcpServers","id":id,"view":{"writable":writable,"reason":null,
                "addLocked":null,"agents":null,"servers":[{"name":"tracker",
                "summary":"https://tracker.example/mcp","enabled":true,"locked":null,"status":null,
                "form":{"name":"tracker","kind":"http","command":"","args":"",
                "url":"https://tracker.example/mcp","variables":[{"name":"Authorization",
                "value":"","sensitive":true,"savedAs":"Authorization"}]}}]}}),
            )
        };
        rt.update(|s, tx| {
            s.show_mcp_servers();
            let watch = receive().unwrap()["id"].clone();
            s.receive(view(&watch, true), tx);
            s.edit_mcp_server(Mode::Edit("tracker".into()), tx);
            s.add_mcp_variable(tx);
            let editor = s.mcp_servers.editor.as_mut().unwrap();
            assert!(editor.variables[0].value.is_secure() && editor.variables[0].keeps_saved());
            editor.variables[1].name = TextEdit::new("X-Key");
            editor.variables[1].value.insert("fictional");
            assert!(editor.variables[1].value.is_secure() && !editor.variables[1].value.is_revealed());
            s.save_mcp_server();
            let save = receive().unwrap();
            assert_eq!(
                save["command"]["request"]["form"]["variables"],
                json!([{"name":"Authorization","value":"","sensitive":true,"savedAs":"Authorization"},
                    {"name":"X-Key","value":"fictional","sensitive":true}])
            );
            s.receive(event(json!({"type":"mcpServers","id":save["id"],"saved":true})), tx);
            assert!(s.mcp_servers.editor.is_none());

            s.receive(view(&watch, false), tx);
            s.edit_mcp_server(Mode::Edit("tracker".into()), tx);
            s.toggle_mcp_server("tracker");
            assert!(s.mcp_servers.editor.is_none() && s.mcp_servers.pending.is_none());
            s.close_panel();
            assert_eq!(receive().unwrap()["command"], json!({"action":"release","watchId":watch}));
        });
    }

    #[test]
    fn import_retries_keep_their_project_and_check_permissions_before_advancing() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.state.workspace.can_import = true;
        rt.update(State::show_imports);
        let watch = receive().unwrap()["id"].as_u64().unwrap();
        let rows = [2, 0, 1].map(|index| {
            json!({
                "index":index,"path":format!("/project-{index}"),"title":"Project","sources":["pi"],
                "count":4,"suggested":index!=1,"known":index==1,
            })
        });
        rt.update(|s, tx| {
            s.receive(serde_json::from_value(json!({
                "type":"imports", "id":watch, "scan":{"scannedAt":"today","truncated":false,"rows":rows}
            })).unwrap(),tx);
            assert_eq!(s.imports.selected.len(), 2);
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        let mut submit = rune::KeyEvent::from(rune::Key::Enter);
        submit.mods = rune::Mods::CMD;
        rt.key(submit);
        rt.frame(0.);
        assert!(rt.state.imports.busy());
        rt.update(|s, tx| {
            let reply = |id: u64| {
                let result = json!({"projectId":"new","importedCount":4,"skippedCount":0});
                serde_json::from_value(json!({"type":"imports","id":id,"result":result})).unwrap()
            };
            let first = receive().unwrap();
            let id = first["id"].as_u64().unwrap();
            assert_eq!(first["command"]["request"]["index"], 2);
            s.receive(reply(id + 1), tx);
            assert!(s.imports.busy());
            assert!(receive().is_none());
            s.imports.queue.clear();
            s.receive(
                serde_json::from_value(json!({
                    "type":"imports","id":id,"error":"Read interrupted"
                }))
                .unwrap(),
                tx,
            );
            assert!(s.imports.failed.contains_key(&2));
            assert!(receive().is_none());
            s.start_imports(tx);
            let second = receive().unwrap();
            assert_eq!(first["command"], second["command"]);
            s.workspace.can_import = false;
            s.receive(reply(second["id"].as_u64().unwrap()), tx);
            assert!(!s.imports.busy());
            assert!(s.imports.error.is_some());
            assert!(s.imports.failed.is_empty());
            assert_eq!(s.imports.selected.iter().copied().collect::<Vec<_>>(), [0]);
            assert!(s.imports.done.contains_key(&2));
            assert!(receive().is_none());
            s.close_panel();
            assert_eq!(receive().unwrap()["command"]["watchId"], watch);
        });
    }

    #[test]
    fn a_server_permission_change_cancels_a_pending_settings_confirmation() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.update(State::show_preferences);
        let watch = receive().unwrap()["id"].as_u64().unwrap();
        let update = |id: u64, writable: bool| {
            serde_json::from_value(json!({
                "type":"preferences","id":id, "rows":[{"key":"enablePreviewTunnel","group":"Access",
                "title":"Preview", "writable":writable, "confirm":"Allow?",
                "control":{"kind":"switch","on":false}}]
            }))
            .unwrap()
        };
        rt.update(|s, tx| {
            s.receive(update(watch, true), tx);
            s.toggle_preference("enablePreviewTunnel", false, false);
            assert!(s.preferences.warning.is_some());
            s.receive(update(watch, false), tx);
            assert!(s.preferences.warning.is_none());
            s.toggle_preference("enablePreviewTunnel", false, true);
            assert!(receive().is_none());
            s.receive(update(watch, true), tx);
            s.toggle_preference("enablePreviewTunnel", false, true);
            assert!(receive().is_none());
            s.toggle_preference("enablePreviewTunnel", false, true);
            s.toggle_preference("enablePreviewTunnel", false, true);
            let sent = receive().unwrap();
            assert_eq!(sent["command"]["request"]["previous"], false);
            assert!(receive().is_none());
            s.close_panel();
            assert_eq!(receive().unwrap()["command"]["watchId"], watch);
            s.receive(update(watch, true), tx);
            assert!(s.preferences.rows.is_none());
        });
    }

    #[test]
    fn server_setting_values_send_only_on_save_or_choice_with_the_value_drawn() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.update(State::show_preferences);
        let watch = receive().unwrap()["id"].as_u64().unwrap();
        let rows = |id: u64, days: serde_json::Value, title: &str| {
            serde_json::from_value(json!({"type":"preferences","id":id,"rows":[
                {"key":"defaultThreadEnvMode","group":"Threads","title":"Default workspace",
                "writable":true,"control":{"kind":"choice","value":"","options":[
                    {"value":"","label":"Default","disabled":false},
                    {"value":"worktree","label":"New worktree","disabled":false},
                    {"value":"local","label":"Current checkout","disabled":true}]}},
                {"key":"sidebarAutoSettleAfterDays","group":"Threads","title":"Auto-settle",
                "writable":true,"control":{"kind":"number","value":days,"unit":"days",
                    "optional":true,"start":7}},
                {"key":"threadTitleInstructions","group":"Threads","title":"Titles",
                "writable":true,"control":{"kind":"text","value":title,"placeholder":"",
                    "multiline":true}}]}))
            .unwrap()
        };
        let sent = |id: u64| {
            serde_json::from_value(json!({"type":"preferences","id":id,"ok":true})).unwrap()
        };
        rt.update(|s, tx| {
            s.receive(rows(watch, json!(null), ""), tx);
            s.choose_preference("defaultThreadEnvMode", "local");
            s.choose_preference("defaultThreadEnvMode", "");
            assert!(receive().is_none());
            s.choose_preference("defaultThreadEnvMode", "worktree");
            let choice = receive().unwrap();
            assert_eq!(
                choice["command"],
                json!({"action":"preferences","request":{"type":"set",
                    "key":"defaultThreadEnvMode","value":"worktree","previous":""}})
            );
            s.receive(sent(choice["id"].as_u64().unwrap()), tx);

            s.switch_preference_number("sidebarAutoSettleAfterDays", tx);
            assert!(receive().is_none());
            s.preferences
                .drafts
                .get_mut("sidebarAutoSettleAfterDays")
                .unwrap()
                .edit = rune::TextEdit::new(" 30 ");
            s.save_preference("sidebarAutoSettleAfterDays");
            let save = receive().unwrap();
            assert_eq!(
                save["command"]["request"],
                json!({"type":"set","key":"sidebarAutoSettleAfterDays","value":"30","previous":""})
            );
            s.receive(sent(save["id"].as_u64().unwrap()), tx);
            assert!(s.preferences.drafts.is_empty());
            s.receive(rows(watch, json!(30), ""), tx);
            s.switch_preference_number("sidebarAutoSettleAfterDays", tx);
            let off = receive().unwrap();
            assert_eq!(
                off["command"]["request"],
                json!({"type":"set","key":"sidebarAutoSettleAfterDays","value":"","previous":"30"})
            );
            s.receive(sent(off["id"].as_u64().unwrap()), tx);

            s.edit_preference("threadTitleInstructions", tx);
            s.preferences
                .drafts
                .get_mut("threadTitleInstructions")
                .unwrap()
                .edit = rune::TextEdit::new("Short.\nPlain.");
            s.receive(rows(watch, json!(30), "Changed elsewhere"), tx);
            assert!(receive().is_none());
            s.save_preference("threadTitleInstructions");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"set","key":"threadTitleInstructions",
                    "value":"Short.\nPlain.","previous":""})
            );
            s.preferences.pending = None;
            s.cancel_preference("threadTitleInstructions");
            s.save_preference("threadTitleInstructions");
            assert!(receive().is_none());
        });
    }

    #[test]
    fn a_model_setting_sends_only_a_listed_model_it_accepts_or_its_way_back() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.state.providers = serde_json::from_value(json!([
            {"id":"codex","name":"Codex","enabled":true,"installed":true,"status":"ready",
            "models":[{"slug":"gpt-5","name":"GPT-5"},{"slug":"gpt-mini","name":"Mini"},
                {"slug":"gpt-image","name":"Image"}]},
            {"id":"claudeAgent","name":"Claude","enabled":true,"installed":true,
            "status":"ready","models":[{"slug":"opus","name":"Opus"}]}]))
        .unwrap();
        rt.update(State::show_preferences);
        let watch = receive().unwrap()["id"].as_u64().unwrap();
        let chosen = json!(["codex", "gpt-5"]).to_string();
        let model = |instance: &str, slug: &str| crate::protocol::Model {
            instance_id: instance.into(),
            model: slug.into(),
            options: Vec::new(),
        };
        let key = "sourceControlWriterModelSelection";
        rt.update(|s, tx| {
            s.receive(
                serde_json::from_value(json!({"type":"preferences","id":watch,"rows":[
                    {"key":key,"group":"Source control","title":"Writer model","writable":true,
                    "control":{"kind":"model","value":chosen,
                        "selection":{"instanceId":"codex","model":"gpt-5"},
                        "label":"Codex · GPT-5","unset":"Use text generation model",
                        "accepts":[{"id":"codex","skip":["gpt-image"]}]}}]}))
                .unwrap(),
                tx,
            );
            s.choose_model_preference(key, tx);
            assert!(s.preferences.choosing.is_some());
            for (instance, slug) in [
                ("claudeAgent", "opus"),
                ("codex", "gpt-image"),
                ("codex", "gpt-5"),
            ] {
                s.pick_model_preference(key, &model(instance, slug));
                assert!(receive().is_none());
            }
            s.choose_model_preference(key, tx);
            s.pick_model_preference(key, &model("codex", "gpt-mini"));
            let pick = receive().unwrap();
            assert_eq!(
                pick["command"],
                json!({"action":"preferences","request":{"type":"model","key":key,
                    "previous":chosen,"selection":{"instanceId":"codex","model":"gpt-mini"}}})
            );
            assert!(s.preferences.choosing.is_none());
            s.receive(
                serde_json::from_value(json!({"type":"preferences","id":pick["id"],"ok":true}))
                    .unwrap(),
                tx,
            );
            s.unset_model_preference(key);
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"model","key":key,"previous":chosen})
            );
        });
    }

    #[test]
    fn project_scoped_server_settings_name_the_project_and_clear_its_override() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.state.target.project = "project".into();
        rt.update(State::show_preferences);
        let observe = receive().unwrap();
        assert_eq!(
            observe["command"],
            json!({"action":"preferences","request":{"type":"observe","projectId":"project"}})
        );
        let watch = observe["id"].as_u64().unwrap();
        let row = |source: &str, overridden: bool, mode: &str| {
            json!({"key":"defaultThreadEnvMode","group":"Threads","title":"Default workspace",
                "writable":true,"source":source,"overridden":overridden,
                "control":{"kind":"choice","value":mode,"options":[
                    {"value":"local","label":"Current checkout","disabled":false},
                    {"value":"worktree","label":"New worktree","disabled":false}]}})
        };
        let view = |project: serde_json::Value| {
            serde_json::from_value(json!({"type":"preferences","id":watch,"rows":[
                {"key":"defaultThreadEnvMode","group":"Threads","title":"Default workspace",
                "writable":true,"control":{"kind":"choice","value":"","options":[
                    {"value":"","label":"Default","disabled":false},
                    {"value":"local","label":"Current checkout","disabled":false},
                    {"value":"worktree","label":"New worktree","disabled":false}]}}],
                "project":project}))
            .unwrap()
        };
        rt.update(|s, tx| {
            s.receive(
                view(json!({"notice":null,"rows":[
                    row("Inherited from the repository's t3.json", false, "worktree")]})),
                tx,
            );
            s.clear_preference("defaultThreadEnvMode");
            assert!(receive().is_none());
            s.choose_preference("defaultThreadEnvMode", "local");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"set","key":"defaultThreadEnvMode","value":"local","previous":""})
            );
            s.preferences.pending = None;

            s.preferences_scope(true);
            s.clear_preference("defaultThreadEnvMode");
            assert!(receive().is_none());
            s.choose_preference("defaultThreadEnvMode", "local");
            let set = receive().unwrap();
            assert_eq!(
                set["command"]["request"],
                json!({"type":"set","key":"defaultThreadEnvMode","value":"local",
                    "previous":"worktree","projectId":"project"})
            );
            s.receive(
                serde_json::from_value(json!({"type":"preferences","id":set["id"],"ok":true}))
                    .unwrap(),
                tx,
            );
            s.receive(
                view(json!({"notice":null,"rows":[
                    row("Overridden for this project", true, "local")]})),
                tx,
            );
            assert!(s.preferences.project);
            s.clear_preference("defaultThreadEnvMode");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"clear","key":"defaultThreadEnvMode","previous":"local",
                    "projectId":"project"})
            );
            s.preferences_scope(false);
            assert!(s.preferences.project);
            s.preferences.pending = None;

            s.receive(
                view(
                    json!({"notice":"Update this environment's server to set project overrides.",
                    "rows":[]}),
                ),
                tx,
            );
            s.choose_preference("defaultThreadEnvMode", "worktree");
            assert!(receive().is_none());
            s.receive(view(json!(null)), tx);
            assert!(!s.preferences.project);
            s.choose_preference("defaultThreadEnvMode", "worktree");
            assert_eq!(
                receive().unwrap()["command"]["request"],
                json!({"type":"set","key":"defaultThreadEnvMode","value":"worktree","previous":""})
            );
        });
    }

    #[test]
    fn usage_follows_the_chosen_period_and_reads_the_bridge_report() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        rt.update(|s, _| s.show_usage());
        let first = receive().unwrap();
        assert_eq!(first["command"]["request"]["days"], 30);
        let breakdown = json!({
            "total": "$0.92", "caption": "11 sessions", "unpriced": null,
            "providers": [{"provider": "claude", "label": "Claude Code", "sessions": "10 sessions",
                "value": "$0.79", "detail": "86.1% of cost"}],
            "models": [{"provider": "claude", "model": "claude-opus-4-1", "cost": "$0.54",
                "share": "58.4%", "tokens": "68K", "bar": 1}]
        });
        let report = |id: &Value| {
            serde_json::from_value(json!({
                "type": "usage", "id": id, "environment": "home", "window": "Nov 21 to Dec 20",
                "usage": {"status": "ready", "updating": null, "notes": [],
                    "totals": [{"label": "Processed tokens", "value": "261K"}],
                    "cost": breakdown, "tokens": breakdown,
                    "chart": {"hourly": false, "providers": ["codex", "claude"], "columns": [
                        {"label": "Dec 19", "cost": [0.1275, 0], "tokens": [96000, 0],
                            "costLabel": "$0.13", "tokensLabel": "96K"}]}},
                "limits": {"pools": [{"driver": "claudeAgent", "label": "Claude", "windows": [
                    {"label": "Session", "remaining": 0.42, "elapsed": 0.5, "value": "42% left",
                        "pace": "Ahead of pace", "resets": "resets in 2h 5m"}]}],
                    "notices": []}
            }))
            .unwrap()
        };
        rt.update(|s, tx| {
            s.receive(report(&first["id"]), tx);
            assert!(!s.usage.stale());
            assert!(matches!(
                s.usage.view.as_ref().map(|v| &v.usage),
                Some(crate::usage::Report::Ready(_))
            ));
            s.usage_period(crate::usage::Period::Day);
            assert_eq!(receive().unwrap()["command"]["watchId"], first["id"]);
            let second = receive().unwrap();
            assert_eq!(second["command"]["request"]["days"], 1);
            s.receive(report(&first["id"]), tx);
            assert!(s.usage.stale());
            s.receive(report(&second["id"]), tx);
            assert!(!s.usage.stale());
            s.close_panel();
            assert_eq!(receive().unwrap()["command"]["watchId"], second["id"]);
            assert!(s.usage.view.is_none());
        });
    }

    #[test]
    fn workspace_requests_wait_for_dialogs_and_preserve_the_draft_returned_to_the_cli() {
        let mut rt = runtime();
        let open = |id| {
            serde_json::from_value(
                json!({"type":"activation","id":id,"environmentId":"local","projectId":"second"}),
            )
            .unwrap()
        };
        rt.update(|s, tx| {
            s.draft.input.insert("Save my first project draft");
            s.toggle(Panel::Settings);
            s.receive(open(1), tx);
            assert!(!s.open_requested_workspace(tx));
            s.receive(Event::ActivationCancelled { id: 1 }, tx);
            s.close_panel();
            assert!(!s.open_requested_workspace(tx));
            assert_eq!(s.target.project, "project");
            s.receive(open(2), tx);
            s.receive(Event::ActivationCancelled { id: 1 }, tx);
            assert!(s.open_requested_workspace(tx));
            assert_eq!(s.target.project, "second");
            let draft = s.draft.id.clone();
            s.draft.input.insert("Keep this one too");
            s.new_thread("project".into(), tx);
            assert_eq!(s.draft.input.text, "Save my first project draft");
            s.receive(open(3), tx);
            assert!(s.open_requested_workspace(tx));
            assert_eq!(s.draft.id, draft);
            assert_eq!(s.draft.input.text, "Keep this one too");

            s.new_thread("project".into(), tx);
            s.workspace.threads = serde_json::from_value(json!([{
                "id":draft, "projectId":"second", "title":"Already sent",
                "runtimeMode":"approval-required", "interactionMode":"default",
                "status":"completed", "updatedAt":50,
                "modelSelection":{"instanceId":"test","model":"test"},
                "archived":false,"pinned":false,"settled":false,"attention":false
            }]))
            .unwrap();
            s.receive(open(4), tx);
            assert!(s.open_requested_workspace(tx));
            assert_ne!(s.draft.id, draft);
            assert_eq!(s.draft.input.text, "Keep this one too");
        });
    }

    #[test]
    fn the_palette_activates_the_visible_command_and_tracks_the_selection_by_identity() {
        let mut rt = runtime();
        fn open(rt: &mut Runtime<State>, query: &str) {
            rt.update(|s, tx| {
                s.toggle(Panel::Palette);
                tx.focus("panel-field", false)
            });
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            rt.key(rune::KeyEvent::from(rune::Key::Text(query.into())));
            rt.frame(0.);
            assert_eq!(rt.state.field.text, query);
        }
        open(&mut rt, "settings");
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert!(rt.state.panel == Panel::Settings);
        open(&mut rt, "zoom");
        rt.key(rune::KeyEvent::from(rune::Key::Down));
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert_eq!(rt.state.zoom_level, -1);
        open(&mut rt, "zoom");
        rt.key(rune::KeyEvent::from(rune::Key::Up));
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert_eq!(rt.state.zoom_level, 0);
        rt.update(|s, _| {
            s.workspace.threads = ["one", "two"]
                .map(|id| {
                    serde_json::from_value(json!({
                        "id":id, "projectId":"project", "title":format!("Deploy {id}"),
                        "runtimeMode":"approval-required", "interactionMode":"default",
                        "status":"completed", "updatedAt":50,
                        "modelSelection":{"instanceId":"test", "model":"test"},
                        "archived":false, "pinned":false, "settled":false, "attention":false
                    }))
                    .unwrap()
                })
                .into();
        });
        open(&mut rt, "deploy");
        rt.key(rune::KeyEvent::from(rune::Key::Down));
        rt.frame(0.);
        rt.update(|s, _| {
            assert_eq!(s.picker_key.as_deref(), Some("jump-two"));
            s.workspace.threads.pop();
        });
        rt.frame(0.);
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert!(rt.state.panel == Panel::Palette && rt.state.thread().is_none());
        rt.key(rune::KeyEvent::from(rune::Key::Down));
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert_eq!(rt.state.target.thread.as_deref(), Some("one"));
        open(&mut rt, "unavailable action");
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        rt.frame(0.);
        assert!(rt.state.panel == Panel::Palette);
    }

    #[test]
    fn inspected_keys_stay_out_of_drafts_and_cannot_cross_a_thread_switch() {
        use crate::private_input::{Position, Stage};
        let mut rt = runtime();
        rt.update(|s,tx|{
            let inspect=|s:&mut State,id:u64|{
                s.draft.input.focused=true;
                s.private_input.stage=Stage::Inspect{text:TextEdit::new("first\nsecond").secure(),origin:Position::from(&s.draft.input)};
                s.private_input.pending=Some(id);
                serde_json::from_value(json!({"type":"privateInput","id":id,"names":["KEY","KEY"],"remaining":"keep"})).unwrap()
            };
            let moved=inspect(s,7);
            s.draft.input.insert("changed");
            s.receive(moved,tx);
            assert!(s.panel==Panel::Closed && s.draft.input.text=="changed");
            let event=inspect(s,8);
            s.receive(event,tx);
            assert!(s.panel==Panel::Private && s.private_input.name_conflicts() && !s.can_send());
            s.private_input.fields.insert(1,TextEdit::new("OTHER"));
            assert!(!s.private_input.name_conflicts());
            s.private_input.pending=Some(9);
            s.receive(serde_json::from_value(json!({"type":"privateInput","id":9,"references":["safe path"],"error":"storage full"})).unwrap(),tx);
            assert_eq!(s.draft.input.text,"changedkeep\nsafe path ");
            assert_eq!(s.private_input.fields.len(),1);
            s.paste_exposed(tx);
            s.paste_exposed(tx);
            assert!(!s.draft.input.text.contains("first"));
            s.paste_without_keys(tx);
            let late=inspect(s,10);
            s.new_thread("second".into(),tx);
            s.receive(late,tx);
            assert!(s.panel==Panel::Closed && s.draft.input.text.is_empty());
            s.new_thread("project".into(),tx);
            assert_eq!(s.draft.input.text,"changedkeep\nsafe path ");
        });
    }

    #[test]
    fn pending_private_input_is_wiped_when_another_client_answers() {
        use crate::private_input::{Position, Stage};
        let mut rt = runtime();
        rt.update(|s,tx|{
            s.target.thread=Some("one".into());
            s.workspace.private_inputs.answer=true;
            s.details.items.push(serde_json::from_value(json!({"id":"card","sourceThreadId":"one","kind":"secret_request","text":"Example","status":"pending","secret":{
                "note":"Private","reference":false,"fields":[
                {"key":"email","label":"Account","placeholder":"","secret":false,"optional":false},
                {"key":"key","label":"Access key","placeholder":"","secret":true,"optional":false}]}})).unwrap());
            s.draft.input.focused=true;
            s.private_input.stage=Stage::Inspect{text:TextEdit::new("KEY=fixture").secure(),origin:Position::from(&s.draft.input)};
            s.private_input.pending=Some(3);
            s.receive(serde_json::from_value(json!({"type":"privateInput","id":3,"names":["KEY"],"single":[4,11]})).unwrap(),tx);
            assert!(s.panel==Panel::Private && !s.private_input.complete());
            assert!(s.private_input.fields[&1].is_masked());
            assert_eq!(s.private_input.fields[&1].text,"fixture");
            assert!(s.draft.input.text.is_empty() && s.private_input.pending.is_none());
            s.private_input.fields.get_mut(&0).unwrap().insert("example");
            assert!(s.private_input.complete());
            s.receive(serde_json::from_value(json!({"type":"thread","threadId":"one","status":"live","hasMore":false,"loading":false,"patch":{
                "reset":false,"start":0,"remove":1,"insert":[],"approvals":[],"userInputs":[]}})).unwrap(),tx);
            assert!(s.panel==Panel::Closed && s.private_input.fields.is_empty());
            assert!(s.draft.input.text.is_empty());
        });
    }

    #[test]
    fn an_acknowledgement_after_a_switch_leaves_the_active_draft_alone() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.draft.input.insert("first");
            s.attach_paths(&[std::env::temp_dir().join("first.md")], tx);
            s.pending = Some(PendingSend {
                id: 7,
                target: s.target.clone(),
                text: "first".into(),
                attachments: s.draft.attachments.clone(),
                spans: s.draft.spans(),
                fresh: s.draft.fresh,
            });
            s.new_thread("second".into(), tx);
            s.draft.input.insert("still typing");
            s.attach_paths(&[std::env::temp_dir().join("second.md")], tx);
            s.finish(7, Some("thread".into()), None, None, tx);
            assert_eq!(s.target.project, "second");
            assert_eq!(s.draft.input.text, "still typing");
            assert_eq!(s.draft.attachments[0].name, "second.md");
            s.new_thread("project".into(), tx);
            assert!(s.draft.input.text.is_empty());
            assert!(s.draft.attachments.is_empty());
        });
    }

    #[test]
    fn typing_during_a_send_and_a_failed_send_both_preserve_edits() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            for error in [None, Some("denied".to_owned())] {
                s.draft.input = TextEdit::new("text");
                s.draft.fresh = Some(uuid::Uuid::new_v4());
                s.attach_paths(&[std::env::temp_dir().join("queued.md")], tx);
                s.pending = Some(PendingSend {
                    id: 2,
                    target: s.target.clone(),
                    text: "text".into(),
                    attachments: s.draft.attachments.clone(),
                    spans: s.draft.spans(),
                    fresh: s.draft.fresh,
                });
                if error.is_none() {
                    s.draft.input.insert(" and more");
                    s.attach_paths(&[std::env::temp_dir().join("new.md")], tx);
                }
                let submitted = s.draft.attachments[0].id;
                let failed = error.is_some();
                let expected = s.draft.input.text.clone();
                s.finish(2, None, None, error, tx);
                assert_eq!(s.draft.input.text, expected);
                assert_eq!(s.draft.fresh.is_some(), failed);
                assert_eq!(
                    s.draft.attachments.iter().any(|a| a.id == submitted),
                    failed
                );
                assert_eq!(s.draft.attachments[0].name, "new.md");
                assert!(!s.sending());
            }
        });
    }

    #[test]
    fn dropping_and_removing_the_only_file_changes_whether_a_draft_can_be_sent() {
        let mut rt = runtime();
        rt.frame(0.);
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let file = std::env::temp_dir().join("example.md");
        let at = rt.find("composer").expect("composer");
        let sidebar = rt.find("project-drop").expect("sidebar");
        let folder = std::env::temp_dir().join("project");
        rt.drag_files(vec![folder.clone()], Some(sidebar));
        rt.frame(0.);
        assert!(rt.state.folder_drag);
        rt.drag_files_to(Some(at));
        rt.drop_files(vec![folder.clone()], Some(at));
        rt.frame(0.);
        assert!(rt.state.draft.attachments.is_empty());
        assert_eq!(receive().unwrap()["openFolders"], json!([folder]));

        rt.drag_files(vec![file.clone()], Some(sidebar));
        rt.frame(0.);
        rt.drag_files_to(Some(at));
        rt.frame(0.);
        rt.drop_files(vec![file.clone(), file.clone()], Some(at));
        rt.frame(0.);
        let request = receive().expect("classify files in conversation");
        assert_eq!(request["command"]["action"], "prepareDrop");
        rt.update(|s, tx| {
            s.draft.input.insert("Read it");
            assert!(!s.can_send());
            s.draft.input.clear();
            s.receive(
                serde_json::from_value(json!({
                    "type":"droppedPaths","id":request["id"],"files":[file,file],"links":[]
                }))
                .unwrap(),
                tx,
            );
        });
        rt.settle_all();
        rt.frame(0.);
        assert!(rt.state.can_send());
        assert_eq!(rt.state.draft.attachments.len(), 1);
        rt.update(|s, _| s.workspace.operate = false);
        rt.frame(0.);
        assert!(!rt.state.can_send());
        assert!(rt.find("composer").is_none());
        rt.update(|s, _| s.workspace.operate = true);
        rt.frame(0.);
        assert!(rt.state.can_send());
        let id = rt.state.draft.attachments[0].id;
        let remove = rt.find(&format!("detach-{id}")).expect("remove file");
        rt.pointer_down(remove.0, remove.1);
        rt.pointer_up(remove.0, remove.1);
        rt.frame(0.);
        assert!(rt.state.draft.attachments.is_empty());
        assert!(!rt.state.can_send());
        rt.update(|s, tx| {
            s.draft.input.insert("Look in");
            let reply = |id: &Value| {
                serde_json::from_value(json!({
                    "type":"droppedPaths", "id":id, "files":[], "links":["[folder](/work/folder)"]
                }))
                .unwrap()
            };
            s.drop_paths(std::slice::from_ref(&folder), tx);
            let request = receive().unwrap();
            s.receive(reply(&request["id"]), tx);
            assert_eq!(s.draft.input.text, "Look in [folder](/work/folder) ");
            s.drop_paths(&[folder], tx);
            let stale = receive().unwrap();
            s.new_thread("second".into(), tx);
            s.receive(reply(&stale["id"]), tx);
            assert!(s.draft.input.text.is_empty());
        });
    }

    #[test]
    fn project_changes_follow_the_thread_but_new_drafts_stay_with_their_project() {
        let mut rt = runtime();
        rt.update(|s,tx| {
            let shell=|project:&str|serde_json::from_value::<Event>(json!({
                "type":"shell","status":"live","data":{"operate":true,"projects":[
                {"id":"project","title":"Source","workspaceRoot":"/work","pinned":false,"archived":false},
                {"id":"second","title":"Other","workspaceRoot":"/other","pinned":false,"archived":false}],
                "threads":[{"id":"one","title":"Review","projectId":project,
                "modelSelection":{"instanceId":"test","model":"test"},"runtimeMode":"approval-required",
                "interactionMode":"default","status":"completed","updatedAt":50,
                "archived":false,"pinned":false,"settled":false,"attention":false}]}
            })).unwrap();
            s.draft.input.insert("start here");
            s.receive(shell("project"),tx);
            s.select_thread("one".into(),tx);
            s.draft.input.insert("follow me");
            s.receive(shell("second"),tx);
            assert_eq!(s.target.project,"second");
            assert_eq!(s.workspace_cwd(),Some("/other"));
            assert_eq!(s.draft.input.text,"follow me");
            s.new_thread("second".into(),tx);
            assert!(s.draft.input.text.is_empty());
            s.receive(shell("project"),tx);
            s.select_thread("one".into(),tx);
            assert_eq!(s.draft.input.text,"follow me");
            s.new_thread("project".into(),tx);
            assert_eq!(s.draft.input.text,"start here");

            let defaults=|project:&str,mode:&str,worktree:bool|serde_json::from_value::<Event>(json!({
                "type":"draftDefaults","projectId":project,"runtimeMode":mode,"worktree":worktree,
                "modelSelection":{"instanceId":"test","model":project}})).unwrap();
            let chosen=|s:&State|(s.access().to_owned(),s.worktree(),s.model().map(|m|m.model));
            s.receive(defaults("project","full-access",true),tx);
            assert_eq!(chosen(s),("full-access".into(),true,Some("project".into())));
            s.draft.access="auto".into();
            s.draft.worktree=Some(false);
            s.receive(defaults("project","approval-required",true),tx);
            s.receive(serde_json::from_value(json!({"type":"providers","providers":[],
                "defaultRuntimeMode":"full-access","defaultModelSelection":null})).unwrap(),tx);
            assert_eq!(chosen(s),("auto".into(),false,Some("project".into())),"a hand choice outlives a resend");
            s.new_thread("second".into(),tx);
            assert_eq!(chosen(s),("full-access".into(),false,None),"another project's defaults never apply");
            s.receive(defaults("second","auto-accept-edits",true),tx);
            assert_eq!(chosen(s),("auto-accept-edits".into(),true,Some("second".into())));
            s.select_thread("one".into(),tx);
            assert_eq!(chosen(s),("approval-required".into(),false,Some("test".into())),"saved threads keep their own");
            s.new_thread("project".into(),tx);
            assert_eq!((s.access(),s.draft.worktree),("auto",Some(false)));
        });
    }

    #[test]
    fn starting_the_transfer_locks_the_old_composer_with_its_draft_intact() {
        let mut rt = runtime();
        rt.update(|s,_|{
            s.workspace.threads.push(serde_json::from_value(json!({
                "id":"here","title":"Planning","projectId":"project",
                "modelSelection":{"instanceId":"test","model":"test"},
                "runtimeMode":"approval-required","interactionMode":"default","status":"completed",
                "updatedAt":50,"archived":false,"pinned":false,"settled":false,"attention":false,
                "move":{"id":"transfer","environmentId":"there","label":"Build","state":"pending","closed":false}
            })).unwrap());
            s.target.thread=Some("here".into());
            s.draft.input.insert("unsent notes");
        });
        rt.frame(0.);
        assert!(rt.state.can_send() && rt.find("composer").is_some());
        rt.update(|s, _| {
            let movement = s.workspace.threads[0].movement.as_mut().unwrap();
            movement.state = "departing".into();
            movement.closed = true;
        });
        rt.frame(0.);
        assert!(!rt.state.can_send() && rt.find("composer").is_none());
        assert_eq!(rt.state.draft.input.text, "unsent notes");
    }

    #[test]
    fn a_blocked_login_keeps_the_workspace_switcher_reachable() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.target.environment = Some("remote".into());
            s.receive(
                Event::Connection {
                    status: "blocked".into(),
                    error: Some("Authentication cancelled".into()),
                },
                tx,
            );
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        let (x, y) = rt.find("switch-workspace").expect("switch environment");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!(rt.state.panel == Panel::Connections);
        rt.update(|s, tx| {
            s.receive(
                Event::Connection {
                    status: "connected".into(),
                    error: None,
                },
                tx,
            );
            assert!(s.error.is_none());
            assert!(s.connections.failure.is_none());
        });
    }

    #[test]
    fn escape_closes_the_focused_connection_dialog_and_clears_its_secret() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.show_connections();
            s.pair_form(crate::connections::Method::Link, tx);
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        rt.key(rune::KeyEvent::from(rune::Key::Text("one-time".into())));
        rt.frame(0.);
        assert_eq!(rt.state.connections.secret.text, "one-time");
        rt.key(rune::KeyEvent::from(rune::Key::Escape));
        rt.frame(0.);
        assert!(rt.state.panel == Panel::Closed);
        assert!(rt.state.connections.secret.text.is_empty());
        assert!(rt.state.draft.input.text.is_empty());
    }

    #[test]
    fn loading_a_gap_keeps_the_next_prompt_in_place() {
        let mut rt = runtime();
        let page = |reset: bool, start: usize, first: usize, count: usize| {
            let insert=(first..first+count).map(|n|json!({
                "id":n.to_string(),"kind":"user_message","status":"completed","text":format!("Prompt {n}")
            })).collect::<Vec<_>>();
            serde_json::from_value(json!({"type":"thread","threadId":"reading","status":"live",
                "loading":false,"hasMore":false,"patch":{"start":start,"remove":0,"reset":reset,
                "insert":insert,"approvals":[],"userInputs":[]}}))
            .unwrap()
        };
        rt.update(|s, tx| {
            s.target.thread = Some("reading".into());
            s.receive(page(true, 0, 20, 30), tx);
        });
        rt.frame(0.);
        rt.settle_all();
        rt.update(|_, tx| tx.scroll_center("item-35"));
        rt.frame(0.);
        rt.settle_all();
        let (_, y) = rt.find("item-35").unwrap();
        assert!((100.0..580.0).contains(&y));
        rt.update(|s, tx| s.receive(page(false, 15, 0, 10), tx));
        rt.frame(0.);
        rt.settle_all();
        let (_, after) = rt.find("item-35").unwrap();
        assert!((after - y).abs() < 1., "Prompt moved from {y} to {after}");
    }

    #[test]
    fn folding_a_group_keeps_its_snoozed_members_in_their_own_section() {
        let mut rt = runtime();
        rt.update(|s, _| {
            s.sidebar = true;
            s.workspace.groups = true;
            for (id, snooze) in [("active", None), ("later", Some(999_999))] {
                s.workspace.threads.push(
                    serde_json::from_value(json!({
                        "id": id, "projectId":"project", "title":id, "snoozedUntil":snooze,
                        "group":{"id":"team","name":"Release"}, "runtimeMode":"approval-required",
                        "interactionMode":"default","status":"completed","updatedAt":50,
                        "modelSelection":{"instanceId":"test","model":"test"},
                        "archived":false,"pinned":false,"settled":false,"attention":false
                    }))
                    .unwrap(),
                );
            }
        });
        rt.frame(0.);
        rt.settle_all();
        assert!(rt.find("thread-active").is_some() && rt.find("thread-later").is_some());
        let (x, y) = rt.find("thread-group-project-team").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        rt.settle_all();
        assert!(rt.find("thread-active").is_none());
        assert!(rt.find("thread-later").is_some());
        rt.update(|s, _| s.workspace.groups = false);
        rt.frame(0.);
        rt.settle_all();
        assert!(rt.find("thread-active").is_some());
        assert!(rt.find("thread-group-project-team").is_none());
    }

    #[test]
    fn evicting_a_search_row_does_not_archive_the_conversation() {
        let mut rt = runtime();
        rt.update(|s,tx|{
            let row=json!({"id":"old","projectId":"project","title":"Old match",
                "modelSelection":{"instanceId":"test","model":"test"},
                "runtimeMode":"approval-required","interactionMode":"default","status":"completed",
                "updatedAt":50,"archived":false,"pinned":false,"settled":true,"attention":false});
            let workspace=|rows:Value|serde_json::from_value(json!({"type":"shell","status":"live","data":{
                "projects":[{"id":"project","title":"Armada","workspaceRoot":"/work","pinned":false,"archived":false}],
                "threads":rows,"older":20
            }})).unwrap();
            s.receive(workspace(json!([row])),tx);
            s.select_thread("old".into(),tx);
            s.draft.input.insert("keep this draft");
            s.receive(workspace(json!([])),tx);
            assert!(!s.archived);
            assert_eq!(s.target.thread.as_deref(),Some("old"));
            s.receive(workspace(json!([row])),tx);
            assert_eq!(s.draft.input.text,"keep this draft");
            assert_eq!(s.thread().unwrap().title,"Old match");
            s.workspace.operate=true;
            s.organize();
            s.library.organizer.pending=Some(234);
            s.new_thread("project".into(),tx);
            s.select_thread("old".into(),tx);
            s.organize();
            s.library.organizer.tag.insert("another");
            assert!(!s.organization_result(234,None,Some("out of date")));
            assert!(s.library.organizer.error.is_none());
            assert_eq!(s.library.organizer.tag.text,"another");
            s.close_panel();

            let mut archived = workspace(json!([]));
            if let Event::Shell{data:Some(data),..}=&mut archived{data.removed=Some("old".into());}
            s.receive(archived,tx);
            assert!(s.archived);
            let mut entry=row.clone();
            entry["archived"]=json!(true);
            let archive=json!({"threads":[entry]});
            s.library.archives.data=Some(serde_json::from_value(archive).unwrap());
            assert!(s.thread().unwrap().archived);
            s.receive(workspace(json!([row])),tx);
            assert!(!s.archived);
            assert!(!s.thread().unwrap().archived);
            assert_eq!(s.draft.input.text,"keep this draft");
        });
    }

    #[test]
    fn late_history_from_another_thread_cannot_replace_the_current_timeline() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.target.thread = Some("wanted".into());
            let event = |id: &str| {
                serde_json::from_value(json!({"type":"thread","threadId":id,"status":"live",
                "loading":false,"hasMore":true,"patch":{"start":0,"remove":0,"reset":true,
                    "insert":[{"id":"a","kind":"assistant_message","status":"completed","text":id}],
                    "approvals":[],"userInputs":[],"queued":[]}}))
                .unwrap()
            };
            s.receive(event("wanted"), tx);
            s.receive(event("stale"), tx);
            assert_eq!(s.details.items[0].text, "wanted");
            assert!(!s.details.apply(Patch {
                start: usize::MAX,
                remove: 1,
                ..Default::default()
            }));
            assert_eq!(s.details.items.len(), 1);
        });
    }

    #[test]
    fn terminal_rows_fit_below_the_composer_when_the_panel_shrinks() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.open_terminal("term-1".into(), tx);
            s.terminal.height = Some(170.);
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        let [_, y, width, h] = rt.presented("terminal-screen-term-1").unwrap().0;
        assert!(
            h > 0. && y + h <= 680.,
            "terminal exceeds the window at {y} + {h}"
        );
        rt.update(|s, tx| {
            s.split_terminal(false, tx);
            s.hide_terminal(tx);
            s.toggle_terminal(tx);
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        let [x1, _, w1, _] = rt.presented("terminal-screen-term-1").unwrap().0;
        let [x2, _, w2, _] = rt.presented("terminal-screen-term-2").unwrap().0;
        assert!(x1 + w1 <= x2 && w1 > 0. && w2 > 0. && w1 + w2 <= width);
        assert_eq!(rt.state.terminal.pane().unwrap().id, "term-2");
    }

    #[test]
    fn picking_a_model_routes_the_next_turn_to_that_provider_instance() {
        let mut rt = runtime();
        let event = serde_json::from_value(json!({
            "type":"providers","providers":[{"id":"my-instance","name":"Local","enabled":true,"installed":true,
                "status":"ready","models":[{"slug":"first","name":"First"},{"slug":"other","name":"Other"}]}]
        })).unwrap();
        rt.update(|s, tx| s.receive(event, tx));
        for key in ["models", "model-11:my-instance:other"] {
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.);
        }
        let model = rt.state.model().unwrap();
        assert_eq!(model.instance_id, "my-instance");
        assert_eq!(model.model, "other");
        rt.update(|s, tx| {
            s.catalog.id = Some(21);
            for (id, choice) in [(21,"High"),(20,"Old")]{
                s.receive(serde_json::from_value(json!({
                    "type":"catalog","id":id,"scanning":false,"models":{},
                    "traits":[{"id":"depth","name":"Reasoning","mode":false,"reasoning":true,"choices":[{"id":choice,"label":choice}]}],
                    "commands":[{"insert":"$check"},{"insert":"$check-all"}],
                })).unwrap(),tx);
            }
            s.select_option("fastMode",Some(json!(false)));
        });
        for key in ["traits", "option-depth-0"] {
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.);
        }
        assert_eq!(
            json!(rt.state.model().unwrap().options),
            json!([{"id":"fastMode","value":false},{"id":"depth","value":"High"}])
        );
        rt.update(|s, _| s.select_option("depth", None));
        assert_eq!(
            json!(rt.state.model().unwrap().options),
            json!([{"id":"fastMode","value":false}])
        );
        fn choose(rt: &mut Runtime<State>, panel: Panel, query: &str, direction: rune::Key) {
            rt.update(|s, tx| {
                s.toggle(panel);
                tx.focus("panel-field", false)
            });
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            for key in [rune::Key::Text(query.into()), direction, rune::Key::Enter] {
                rt.key(rune::KeyEvent::from(key));
                rt.frame(0.);
            }
        }
        choose(&mut rt, Panel::Models, "local", rune::Key::Up);
        assert!(rt.state.panel == Panel::Closed);
        assert_eq!(
            json!(rt.state.model().unwrap().options),
            json!([{"id":"fastMode","value":false}])
        );
        choose(&mut rt, Panel::Models, "first", rune::Key::Down);
        assert_eq!(rt.state.model().unwrap().model, "first");
        assert!(rt.state.model().unwrap().options.is_empty());
        choose(&mut rt, Panel::Commands, "$check", rune::Key::Down);
        assert_eq!(rt.state.draft.input.text, "$check-all ");
    }

    #[test]
    fn a_queued_edit_keeps_the_ordinary_draft_when_saved_after_navigation() {
        let mut rt = runtime();
        rt.update(|s,tx|{
            s.target.thread=Some("thread".into());
            let original=s.target.clone();
            s.draft.input.insert("private draft");
            s.details.queue=serde_json::from_value(json!([{
                "id":"queued","text":"check","version":"one","moves":[],"canStart":true,"held":true,
                "attachments":[{"id":"file","name":"test.png","mimeType":"image/png","sizeBytes":90}]
            }])).unwrap();
            s.edit_queued("queued",tx);
            s.draft.input.clear();
            assert!(s.can_send());
            s.toggle_queued_file("file");
            assert!(!s.can_send());
            s.draft.input.insert("updated");
            s.details.queue[0].version=Some("two".into());
            assert!(!s.can_send());
            s.details.queue[0].version=Some("one".into());
            s.queue_edits.get_mut(&original).unwrap().saving=Some(7);
            s.queue_result(7,false,tx);
            assert_eq!(s.draft.input.text,"updated");
            s.queue_edits.get_mut(&original).unwrap().saving=Some(8);
            s.new_thread("second".into(),tx);
            s.draft.input.insert("unrelated");
            s.queue_result(8,true,tx);
            assert_eq!(s.draft.input.text,"unrelated");
            s.switch(original,tx);
            assert_eq!(s.draft.input.text,"private draft");
            assert!(s.editing().is_none());
        });
    }

    #[test]
    fn inherited_replies_fork_from_the_source_and_must_finish_first() {
        let mut details = Details::default();
        let row=serde_json::from_value(json!({"id":"item","runId":"reply","sourceThreadId":"original","kind":"assistant_message","status":"completed","text":"done","forkable":true})).unwrap();
        assert!(details.apply(Patch {
            reset: true,
            insert: vec![row],
            pending_fork_runs: vec!["reply".into()],
            ..Default::default()
        }));
        assert!(details.latest_fork().is_none());
        assert!(details.apply(Patch {
            start: 1,
            ..Default::default()
        }));
        assert_eq!(details.latest_fork(), Some(("original", "reply")));
    }

    #[test]
    fn a_rebound_shortcut_moves_to_its_new_key_and_saves_over_the_rule_it_replaced() {
        use crate::keybindings::{Command, Rule};
        use rune::{Key, KeyEvent, Mods};
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.state.transport = Some(transport);
        let press = |letter: char, shift: bool| KeyEvent {
            key: Key::Command(letter),
            mods: Mods {
                cmd: true,
                ctrl: !cfg!(target_os = "macos"),
                shift,
                ..Mods::default()
            },
        };
        let rule = |key: &str| {
            json!({"command":"sidebar.toggle","key":key,"when":"!terminalFocus",
                "whenAst":{"type":"not","node":{"type":"identifier","name":"terminalFocus"}},
                "custom":key != "mod+b","default":{"key":"mod+b","when":"!terminalFocus"}})
        };
        // A command Armada does not run must not shadow the key for one it does.
        let other = json!({"command":"script.lint.run","key":"mod+b","when":"","whenAst":null,
            "custom":true,"default":null});
        let observed = json!({"type":"keybindings","writable":true,"rules":[rule("mod+b"), other]});
        rt.update(|s, tx| {
            s.receive(serde_json::from_value(observed).unwrap(), tx);
            assert!(s.sidebar && crate::shortcuts(s, &press('b', false), tx) && !s.sidebar);
            let current = s.keybindings.rule(Command::Sidebar).map(Rule::binding);
            s.record_keybinding(Command::Sidebar, current, tx);
            s.keybinding_key(&press('y', true), tx);
            s.keybinding_key(
                &KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                },
                tx,
            );
        });
        let sent = receive().unwrap();
        assert_eq!(
            sent["command"],
            json!({"action":"keybindings","request":{"command":"sidebar.toggle","key":"mod+shift+y",
                "when":"!terminalFocus","replace":{"command":"sidebar.toggle","key":"mod+b",
                "when":"!terminalFocus"}}})
        );
        let reply = json!({"type":"keybinding","id":sent["id"],"rules":[rule("mod+shift+y")]});
        rt.update(|s, tx| {
            s.receive(serde_json::from_value(reply).unwrap(), tx);
            assert!(s.keybindings.edit.is_none() && s.keybindings.saving.is_none());
            assert!(!crate::shortcuts(s, &press('b', false), tx) && !s.sidebar);
            assert!(crate::shortcuts(s, &press('y', true), tx) && s.sidebar);
        });
    }

    #[test]
    fn skill_picker_replaces_only_the_completed_token_and_ignores_paths() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.catalog.commands =
                serde_json::from_value(json!([{"insert":"$check"},{"insert":"$check-all"}]))
                    .unwrap();
            let input = &mut s.draft.input;
            input.insert("Δ /ch 词");
            input.set_caret("Δ /ch".len());
            input.focused = true;
            for key in [rune::Key::Down, rune::Key::Tab] {
                assert!(s.suggestion_key(
                    &rune::KeyEvent {
                        key,
                        mods: Default::default()
                    },
                    tx
                ));
            }
            assert_eq!(s.draft.input.text, "Δ $check-all 词");
            s.hide_skills = true;
            assert_eq!(s.commands("/check").count(), 0);
            assert_eq!(s.commands("$check").count(), 2);
            s.draft.input.clear();
            s.draft.input.insert("/model");
            assert!(s.local_command(tx));
            assert!(s.panel == Panel::Models && s.draft.input.text.is_empty());
            s.close_panel();
            s.draft.input.insert("hello");
            s.draft.input.set_caret(usize::MAX);
            s.draft.input.insert(" /dir/ch");
            assert!(s.suggestions().is_empty());
        });
    }
}
