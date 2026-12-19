use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Cursors = BTreeMap<String, String>;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Reference {
    Pull {
        project_id: String,
        host: String,
        repository: String,
        number: u64,
    },
    Issue {
        project_id: String,
        host: String,
        tracker: String,
        scope: String,
        key: String,
    },
}

impl Reference {
    pub fn pull(&self) -> bool {
        matches!(self, Self::Pull { .. })
    }
    pub fn number(&self) -> Option<u64> {
        if let Self::Pull { number, .. } = self {
            Some(*number)
        } else {
            None
        }
    }
    pub fn with_number(&self, n: u64) -> Option<Self> {
        let mut copy = self.clone();
        let Self::Pull { number, .. } = &mut copy else {
            return None;
        };
        *number = n;
        Some(copy)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub title: String,
    pub display_key: String,
    pub scope: String,
    pub project: String,
    pub author: Option<String>,
    pub state: String,
    pub updated_at: String,
    pub url: String,
    pub head: Option<String>,
    pub base: Option<String>,
    pub checks: Option<String>,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub decision: Option<String>,
    #[serde(default)]
    pub conflict: bool,
    pub labels: Vec<String>,
    #[serde(default)]
    pub assigned: Vec<String>,
    pub comment_count: Option<u64>,
    pub stack: Option<Position>,
}

#[derive(Deserialize)]
pub struct Position {
    pub number: u64,
    pub position: u64,
    pub size: u64,
}

#[derive(Deserialize)]
pub struct Row {
    #[serde(rename = "ref")]
    pub reference: Reference,
    #[serde(flatten)]
    pub item: Summary,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Listing {
    pub rows: Vec<Row>,
    pub errors: Vec<String>,
    pub cursors: Cursors,
    pub truncated: bool,
    pub unconfigured: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub item: Summary,
    pub body: String,
    pub viewer: Option<String>,
    pub head_sha: Option<String>,
    pub changed_files: Option<usize>,
    #[serde(default)]
    pub review_by: Vec<String>,
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default)]
    pub supports_diff: bool,
    #[serde(default)]
    pub supports_stacks: bool,
    pub auto_merge: Option<bool>,
    pub behind: Option<u64>,
    #[serde(default)]
    pub comments: Vec<Comment>,
    pub comments_cursor: Option<String>,
    #[serde(default)]
    pub comments_unavailable: bool,
    #[serde(default)]
    pub linked: Vec<LinkedPull>,
    #[serde(default)]
    pub events: Vec<Event>,
}

#[derive(Deserialize)]
pub struct LinkedPull {
    pub title: String,
    pub repository: String,
    pub number: u64,
    pub state: String,
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub kind: String,
    pub actor: Option<Actor>,
    pub detail: Option<String>,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct Check {
    pub name: String,
    pub description: Option<String>,
    pub url: Option<String>,
    pub status: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Deserialize)]
pub struct Actor {
    pub login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Option<Actor>,
    pub body: String,
    pub created_at: String,
    pub url: Option<String>,
    pub review_state: Option<String>,
    pub path: Option<String>,
    #[serde(default)]
    pub internal: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Discussion {
    pub id: String,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub is_resolved: bool,
    pub is_outdated: bool,
    pub comments: Vec<Comment>,
    pub next_comments_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub oid: String,
    pub message_headline: String,
    pub committed_date: String,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
}

#[derive(Deserialize)]
pub struct Activity {
    pub truncated: bool,
    pub comments: Vec<Comment>,
    pub commits: Vec<Commit>,
    pub threads: Vec<Discussion>,
}

#[derive(Deserialize)]
pub struct Stack {
    pub number: u64,
    pub url: String,
    pub base: String,
    pub layers: Vec<Layer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    pub number: u64,
    pub title: Option<String>,
    pub head_branch: String,
    pub state: String,
    pub is_draft: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub project_id: String,
    pub id: String,
    pub title: String,
    pub archived_at: Option<String>,
    pub settled: Option<bool>,
}

#[derive(Deserialize)]
pub struct Omitted {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "data",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Payload {
    #[serde(alias = "issues")]
    Pulls(Listing),
    #[serde(alias = "issue")]
    Pull(Box<Detail>),
    Activity(Activity),
    Checks {
        checks: Vec<Check>,
    },
    Diff {
        patch: String,
        truncated: bool,
        next_cursor: Option<String>,
        #[serde(default)]
        omitted_file_stats: Vec<Omitted>,
    },
    Stack {
        stack: Option<Stack>,
    },
    #[serde(alias = "issueLinks")]
    PullLinks {
        threads: Vec<Thread>,
    },
    OlderComments {
        comments: Vec<Comment>,
        next_cursor: Option<String>,
    },
    Replies {
        comments: Vec<Comment>,
        next_cursor: Option<String>,
    },
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    // Decoded when the reply is matched to its request, so a shape this build cannot read
    // fails that request instead of leaving it pending.
    pub result: Option<serde_json::Value>,
    pub error: Option<String>,
}
