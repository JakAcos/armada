//! The shell stream (`orchestration.subscribeShell`): every project and thread row, kept current by
//! snapshots and per-row updates. Fields this client does not show are ignored, so newer servers
//! can add more.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use crate::time::parse_iso_ms;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectShell {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingRequest {
    pub id: String,
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadShell {
    pub id: String,
    pub project_id: String,
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub active_run_id: Option<String>,
    #[serde(default)]
    pub pending_runtime_request: Option<PendingRequest>,
    #[serde(default)]
    pub group: Option<Group>,
    #[serde(default)]
    pub archived_at: Option<String>,
    #[serde(default)]
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub pinned_at: Option<String>,
    #[serde(default)]
    pub last_visited_at: Option<String>,
    #[serde(default)]
    pub latest_run_completed_at: Option<String>,
    #[serde(default)]
    pub latest_run_quiet: bool,
    #[serde(default)]
    pub latest_user_message_at: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub runtime_mode: Option<String>,
    #[serde(default)]
    pub model_selection: Option<Value>,
    #[serde(default)]
    pub last_error: Option<Value>,
}

/// What a row means to someone scanning the list, most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RowStatus {
    /// Waits on the user: an approval or a question.
    Attention,
    Failed,
    Working,
    /// Finished since the user last looked.
    Unread,
    Idle,
}

impl ThreadShell {
    pub fn is_listed(&self) -> bool {
        self.archived_at.is_none() && self.deleted_at.is_none()
    }

    pub fn is_working(&self) -> bool {
        self.active_run_id.is_some()
            || matches!(
                self.status.as_str(),
                "preparing" | "queued" | "starting" | "running" | "waiting"
            )
    }

    pub fn row_status(&self) -> RowStatus {
        if self.pending_runtime_request.is_some() {
            return RowStatus::Attention;
        }
        if self.is_working() {
            return RowStatus::Working;
        }
        if self.status == "failed" {
            return RowStatus::Failed;
        }
        if self.has_unseen_completion() {
            return RowStatus::Unread;
        }
        RowStatus::Idle
    }

    /// Same rule as the T3 Code clients: a run finished after the user's last visit.
    fn has_unseen_completion(&self) -> bool {
        if self.latest_run_quiet || matches!(self.status.as_str(), "interrupted" | "cancelled") {
            return false;
        }
        let Some(completed) = self
            .latest_run_completed_at
            .as_deref()
            .and_then(parse_iso_ms)
        else {
            return false;
        };
        match self.last_visited_at.as_deref() {
            None => false,
            Some(visited) => parse_iso_ms(visited).is_none_or(|visited| completed > visited),
        }
    }

    pub fn updated_ms(&self) -> i64 {
        [
            &self.updated_at,
            &self.latest_user_message_at,
            &self.created_at,
        ]
        .into_iter()
        .filter_map(|value| value.as_deref().and_then(parse_iso_ms))
        .max()
        .unwrap_or(0)
    }

    pub fn model_label(&self) -> String {
        self.model_selection
            .as_ref()
            .and_then(|selection| selection.get("model"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }
}

#[derive(Debug, Default, Clone)]
pub struct ShellState {
    pub projects: HashMap<String, ProjectShell>,
    pub threads: HashMap<String, ThreadShell>,
    pub sequence: u64,
    /// A snapshot arrived on the current subscription.
    pub loaded: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ShellChange {
    pub rows: bool,
    /// Projects appeared or their folders changed, so bot files may need reading.
    pub projects: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("shell item could not be read: {0}")]
pub struct ShellDecodeError(#[from] serde_json::Error);

impl ShellState {
    pub fn apply(&mut self, item: &Value) -> Result<ShellChange, ShellDecodeError> {
        let sequence = item.get("sequence").and_then(Value::as_u64);
        let mut change = ShellChange::default();
        match item.get("kind").and_then(Value::as_str) {
            // Only refreshes repository identities of the listed folders. It lists just those
            // projects and no threads, so applying it as a snapshot would empty the lists.
            Some("snapshot") if item.get("resolvedRepositoryIdentityRoots").is_some() => {}
            Some("snapshot") => {
                let snapshot = item.get("snapshot").unwrap_or(&Value::Null);
                let projects: Vec<ProjectShell> = decode_array(snapshot.get("projects"))?;
                let mut threads: Vec<ThreadShell> = decode_array(snapshot.get("threads"))?;
                threads.extend(decode_array::<ThreadShell>(
                    snapshot.get("archivedThreads"),
                )?);
                let before: Vec<(String, String)> = self.project_roots();
                self.projects = projects.into_iter().map(|p| (p.id.clone(), p)).collect();
                self.threads = threads.into_iter().map(|t| (t.id.clone(), t)).collect();
                if let Some(sequence) = snapshot.get("snapshotSequence").and_then(Value::as_u64) {
                    self.sequence = sequence;
                }
                self.loaded = true;
                change.rows = true;
                change.projects = before != self.project_roots();
            }
            Some("project.updated") => {
                let project: ProjectShell =
                    serde_json::from_value(item.get("project").cloned().unwrap_or_default())?;
                let previous = self.projects.insert(project.id.clone(), project.clone());
                change.rows = true;
                change.projects = previous.is_none_or(|previous| {
                    previous.workspace_root != project.workspace_root
                        || previous.archived_at.is_some() != project.archived_at.is_some()
                });
            }
            Some("project.removed") => {
                if let Some(id) = item.get("projectId").and_then(Value::as_str) {
                    change.rows = self.projects.remove(id).is_some();
                    change.projects = change.rows;
                }
            }
            Some("thread.updated") => {
                let mut thread: ThreadShell =
                    serde_json::from_value(item.get("thread").cloned().unwrap_or_default())?;
                // An archived row can arrive without its own archivedAt on older servers.
                if item.get("location").and_then(Value::as_str) == Some("archive")
                    && thread.archived_at.is_none()
                {
                    thread.archived_at = Some(String::new());
                }
                self.threads.insert(thread.id.clone(), thread);
                change.rows = true;
            }
            Some("thread.removed") => {
                if let Some(id) = item.get("threadId").and_then(Value::as_str) {
                    change.rows = self.threads.remove(id).is_some();
                }
            }
            // `synchronized`, `cursor` and anything newer carry no rows.
            _ => {}
        }
        if let Some(sequence) = sequence {
            self.sequence = self.sequence.max(sequence);
        }
        Ok(change)
    }

    fn project_roots(&self) -> Vec<(String, String)> {
        let mut roots: Vec<_> = self
            .projects
            .values()
            .filter(|project| project.archived_at.is_none())
            .map(|project| (project.id.clone(), project.workspace_root.clone()))
            .collect();
        roots.sort();
        roots
    }

    pub fn listed_projects(&self) -> impl Iterator<Item = &ProjectShell> {
        self.projects
            .values()
            .filter(|project| project.archived_at.is_none())
    }
}

fn decode_array<T: serde::de::DeserializeOwned>(
    value: Option<&Value>,
) -> Result<Vec<T>, serde_json::Error> {
    match value {
        Some(Value::Array(rows)) => rows.iter().map(|row| T::deserialize(row)).collect(),
        _ => Ok(Vec::new()),
    }
}
