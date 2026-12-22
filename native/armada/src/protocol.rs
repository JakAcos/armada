use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Hash)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub instance_id: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Selection>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Hash)]
pub struct Selection {
    pub id: String,
    pub value: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub overrides: std::collections::HashMap<String, bool>,
    pub installed: bool,
    pub status: String,
    pub message: Option<String>,
    pub models: Vec<ModelInfo>,
    pub preview_model: Option<String>,
    pub runtime_modes: Option<Vec<String>>,
    #[serde(default)]
    pub supports_rollback: bool,
}

impl Provider {
    pub fn enabled_for(&self, project: &str) -> bool {
        self.overrides.get(project).copied().unwrap_or(self.enabled)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    #[serde(default)]
    pub scratch: bool,
    pub default_model_selection: Option<Model>,
    pub pinned: bool,
    pub archived: bool,
}

/// What a new draft in a project starts with until the user chooses otherwise.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftDefaults {
    pub project_id: String,
    pub runtime_mode: String,
    pub worktree: bool,
    pub model_selection: Option<Model>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub model_selection: Model,
    pub runtime_mode: String,
    pub interaction_mode: String,
    pub status: String,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub active_run_id: Option<String>,
    pub updated_at: i64,
    pub archived: bool,
    pub pinned: bool,
    pub settled: bool,
    pub snoozed_until: Option<i64>,
    #[serde(default)]
    pub can_snooze: bool,
    #[serde(default)]
    pub can_move: bool,
    #[serde(default)]
    pub change_directory: bool,
    #[serde(default)]
    pub change_project: bool,
    #[serde(default)]
    pub can_start: bool,
    #[serde(default)]
    pub adopt: bool,
    #[serde(rename = "move")]
    pub movement: Option<crate::moves::Movement>,
    #[serde(default)]
    pub woke: bool,
    pub attention: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub unread: bool,
    pub listed: Option<bool>,
    pub parent: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub group: Option<Group>,
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Workspace {
    #[serde(rename = "canImport")]
    pub can_import: bool,
    #[serde(rename = "peerSupport")]
    pub peer_support: bool,
    #[serde(rename = "peerAnswer")]
    pub peer_answer: bool,
    #[serde(rename = "answerReport")]
    pub answer_report: bool,
    #[serde(rename = "move")]
    pub move_threads: bool,
    pub promote: bool,
    pub create: bool,
    pub relocate: bool,
    #[serde(rename = "cancelMove")]
    pub cancel_move: bool,
    pub adopt: bool,
    pub authorizing: bool,
    pub operate: bool,
    #[serde(rename = "terminalAccess")]
    pub terminal_access: crate::terminal::Access,
    #[serde(rename = "privateInputs")]
    pub private_inputs: crate::private_input::Permissions,
    pub configure: bool,
    pub writable: bool,
    pub groups: bool,
    pub removed: Option<String>,
    pub older: usize,
    pub paging: String,
    pub projects: Vec<Project>,
    pub threads: Vec<Thread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub run_id: Option<String>,
    pub source_thread_id: Option<String>,
    pub message_id: Option<String>,
    pub deferred: Option<u32>,
    #[serde(default)]
    pub forkable: bool,
    #[serde(default)]
    pub fresh_context: bool,
    pub kind: String,
    pub status: String,
    pub text: String,
    pub detail: Option<String>,
    pub fetch_revision: Option<String>,
    pub arguments: Option<String>,
    #[serde(default)]
    pub tool_images: Vec<crate::activity::Picture>,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub exit_code: Option<i32>,
    pub child_thread_id: Option<String>,
    pub handoff_request: Option<crate::moves::Card>,
    pub link_request: Option<crate::peers::Card>,
    pub secret: Option<crate::private_input::Card>,
    pub report: Option<Box<crate::reports::Card>>,
    pub context: Option<crate::context::Bundle>,
    pub plan: Option<crate::plans::Plan>,
    #[serde(default)]
    pub attachments: Vec<crate::media::Stored>,
    #[serde(default)]
    pub pictures: Vec<String>,
    #[serde(default)]
    pub inline_files: Vec<(String, String)>,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Deserialize)]
pub struct Step {
    pub text: String,
    pub status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub request_id: String,
    pub request_kind: String,
    pub response_capability: String,
    pub detail: Option<String>,
    pub reason: Option<String>,
    pub options: Option<Vec<Decision>>,
    #[serde(default)]
    pub supports_feedback: bool,
}

#[derive(Deserialize)]
pub struct Decision {
    pub decision: String,
    pub label: String,
    pub warning: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Questionnaire {
    pub request_id: String,
    pub response_capability: String,
    pub questions: Vec<Question>,
    pub dismissible: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub header: String,
    pub question: String,
    pub multi_select: bool,
    pub min_selections: Option<usize>,
    pub allow_custom_answer: Option<bool>,
    pub initial_answer: Option<String>,
    pub required: Option<bool>,
    pub options: Vec<Choice>,
}

#[derive(Deserialize)]
pub struct Choice {
    pub label: String,
    pub description: String,
    pub value: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub reset: bool,
    pub start: usize,
    pub remove: usize,
    pub insert: Vec<Item>,
    pub approvals: Vec<Approval>,
    pub user_inputs: Vec<Questionnaire>,
    pub turns: Option<Vec<crate::checkpoints::Turn>>,
    pub rewindable: Option<std::collections::HashSet<String>>,
    pub queued: Option<Vec<crate::queue::QueuedRun>>,
    #[serde(default)]
    pub pending_fork_runs: Vec<String>,
    #[serde(default)]
    pub gaps: std::collections::HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Window {
        window_id: u64,
        event: Box<Event>,
    },
    SaveConnections {
        document: String,
    },
    Activation(crate::activation::Activation),
    ActivationCancelled {
        id: u64,
    },
    StorageUnavailable,
    SshPrompt(crate::connections::Login),
    SshPromptClosed {
        id: u64,
    },
    Environments {
        environments: Vec<crate::connections::Environment>,
    },
    EnvironmentStatus(crate::connections::Status),
    EnvironmentChanged {
        id: Option<u64>,
        environment_id: String,
        primary: bool,
    },
    Peers(Box<crate::peers::Reply>),
    Imports(crate::imports::Reply),
    CarryOver(crate::carry_over::Status),
    Preferences(crate::preferences::Reply),
    ServerVersion(crate::server_update::Version),
    ServerUpdate(crate::server_update::Reply),
    Bots(crate::bots::Observed),
    Bot(Box<crate::bots::Reply>),
    ProjectScripts(crate::project_scripts::Observed),
    ProjectScript(crate::project_scripts::Reply),
    Keybindings(crate::keybindings::Observed),
    Keybinding(crate::keybindings::Reply),
    McpServers(crate::mcp_servers::Reply),
    StorageSettings(Box<crate::storage_settings::Reply>),
    Diagnostics(Box<crate::diagnostics::Reply>),
    Themes(crate::themes::Observed),
    Usage(Box<crate::usage::Reply>),
    Tasks(Box<crate::tasks::Reply>),
    Workflows(Box<crate::workflows::Reply>),
    Move(Box<crate::moves::Reply>),
    Devices(Box<crate::devices::Reply>),
    PrivateInput(crate::private_input::Reply),
    Reference(crate::context::Reply),
    Network(crate::network::Reply),
    Cli(crate::cli::Reply),
    Editors(Box<crate::editors::Reply>),
    Incoming {
        id: u64,
        link: Option<Box<crate::links::Link>>,
    },
    CopyLink {
        id: u64,
        url: String,
    },
    Archives(crate::library::Archives),
    Relations(crate::library::Links),
    RelatedPreview(Box<crate::library::Preview>),
    Linked(Box<crate::library::linked::Update>),
    LinkedDetail(crate::library::linked::Body),
    LinkedPair(crate::library::linked::Connection),
    Family {
        id: u64,
        failed: bool,
    },
    Matches(crate::library::Matches),
    Found(crate::library::Found),
    ProviderSettings(Box<crate::providers::protocol::Reply>),
    BrowserTabs(crate::browser::protocol::Tabs),
    Browser(Box<crate::browser::protocol::Reply>),
    BrowserFrame(crate::browser::protocol::Frame),
    Notification(crate::alerts::Alert),
    Attachment {
        id: u64,
        result: crate::media::Reply,
    },
    OpenClient {
        url: String,
        link_id: String,
    },
    Files(crate::files::Reply),
    Forge(Box<crate::forge::Reply>),
    Review(crate::review::Reply),
    CheckpointDiff(crate::checkpoints::Reply),
    Rewind(Box<crate::rewind::Reply>),
    Catalog(crate::catalog::Catalog),
    Completion(crate::completion::Reply),
    DroppedPaths(crate::attachments::DroppedPaths),
    Terminals {
        terminals: Vec<crate::terminal::Tab>,
    },
    Terminal(crate::terminal::Frame),
    TerminalLink(crate::terminal::links::Reply),
    Activity(crate::activity::Reply),
    FileLink(crate::file_links::Reply),
    Connection {
        status: String,
        error: Option<String>,
    },
    Shell {
        status: String,
        data: Option<Workspace>,
        error: Option<String>,
    },
    Providers {
        providers: Vec<Provider>,
        #[serde(default)]
        fresh_context: bool,
        default_model_selection: Option<Model>,
        default_runtime_mode: Option<String>,
    },
    DraftDefaults(DraftDefaults),
    Thread {
        thread_id: String,
        status: String,
        has_more: bool,
        loading: bool,
        patch: Option<Patch>,
        error: Option<String>,
    },
    Result {
        id: u64,
        paired: Option<String>,
        snooze: Option<crate::library::Options>,
        ssh_hosts: Option<Vec<crate::connections::Host>>,
        thread_id: Option<String>,
        project_id: Option<String>,
        commit_error: Option<String>,
        error: Option<String>,
    },
    Error {
        message: String,
    },
    Fatal {
        message: String,
    },
}

#[derive(Serialize)]
pub struct Request {
    pub id: u64,
    #[serde(rename = "environmentId", skip_serializing_if = "Option::is_none")]
    pub environment_id: Option<String>,
    pub command: Value,
}
