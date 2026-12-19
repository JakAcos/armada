use serde::Deserialize;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub is_repo: bool,
    pub can_write: bool,
    pub ref_name: Option<String>,
    pub head_sha: Option<String>,
    pub is_default_ref: bool,
    pub has_primary_remote: bool,
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    pub changes: bool,
    pub files_digest: Option<String>,
    pub root: Option<String>,
    pub additions: usize,
    pub deletions: usize,
    pub base: Option<String>,
    pub actions: Vec<Action>,
    pub pr: Option<PullRequest>,
}

#[derive(Deserialize, PartialEq, Eq)]
pub struct PullRequest {
    pub repository: Option<String>,
    pub host: Option<String>,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub action: String,
    pub label: String,
    pub confirm_default: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub is_default: bool,
    #[serde(default)]
    pub is_remote: bool,
    pub worktree_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    pub subject: String,
    pub committed_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub kind: String,
    pub title: String,
    pub merge_base: Option<String>,
    pub files: Option<Vec<Change>>,
    pub diff: String,
    pub truncated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    pub previous_path: Option<String>,
    pub change_type: Option<String>,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "data",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Payload {
    Status(Box<Status>),
    Diff {
        sources: Vec<Source>,
    },
    Refs {
        refs: Vec<Branch>,
        next_cursor: Option<usize>,
    },
    Commits {
        commits: Vec<Commit>,
        truncated: bool,
    },
    Progress {
        label: Option<String>,
        phase: Option<String>,
        cancel: bool,
    },
    Run {
        title: String,
        description: Option<String>,
        url: Option<String>,
    },
    Pull {
        status: String,
    },
    #[serde(alias = "switch")]
    Create {
        ref_name: Option<String>,
    },
    Init {},
    Refresh {},
    Cancel {},
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub result: Option<Payload>,
    pub error: Option<String>,
}
