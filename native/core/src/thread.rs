//! One thread's stream (`orchestration.subscribeThread`) folded into the rows a chat screen shows.
//!
//! This client asks for the plain stream: a full snapshot, then events that each carry a whole
//! record (`turn-item.updated`, `runtime-request.updated`, `run.updated`). A streaming answer
//! arrives as the same turn item again with longer text, so applying an event is an upsert.

use std::collections::HashMap;

use serde_json::Value;

use crate::time::parse_iso_ms;

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Delivery {
    Sent,
    Sending,
    Failed { message: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ActivityIcon {
    Thinking,
    Plan,
    Tool,
    File,
    Command,
    Search,
    Agent,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ActivityStatus {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ApprovalState {
    Waiting,
    /// This client sent an answer the server has not confirmed yet.
    Answering,
    Approved,
    Denied,
    Closed,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum TimelineKind {
    User {
        text: String,
        delivery: Delivery,
    },
    Assistant {
        text: String,
        streaming: bool,
    },
    Activity {
        icon: ActivityIcon,
        title: String,
        detail: Option<String>,
        status: ActivityStatus,
    },
    Approval {
        request_id: String,
        request_kind: String,
        prompt: String,
        state: ApprovalState,
    },
    Notice {
        text: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TimelineItem {
    pub id: String,
    pub kind: TimelineKind,
}

#[derive(Debug, Clone)]
struct PendingSend {
    message_id: String,
    text: String,
    failed: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct RuntimeRequest {
    status: String,
    decision: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct ThreadState {
    /// A snapshot arrived on the current subscription.
    pub loaded: bool,
    pub sequence: u64,
    items: HashMap<String, Value>,
    requests: HashMap<String, RuntimeRequest>,
    active_runs: HashMap<String, bool>,
    pending: Vec<PendingSend>,
    answering: HashMap<String, bool>,
}

impl ThreadState {
    pub fn apply(&mut self, item: &Value) {
        match item.get("kind").and_then(Value::as_str) {
            Some("snapshot") => {
                let projection = item.get("projection").unwrap_or(&Value::Null);
                self.items.clear();
                self.requests.clear();
                self.active_runs.clear();
                for turn_item in array(projection.get("turnItems")) {
                    self.upsert_item(turn_item);
                }
                for request in array(projection.get("runtimeRequests")) {
                    self.upsert_request(request);
                }
                for run in array(projection.get("runs")) {
                    self.upsert_run(run);
                }
                self.sequence = item
                    .get("snapshotSequence")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                self.loaded = true;
            }
            Some("event") => {
                if let Some(sequence) = item.get("sequence").and_then(Value::as_u64) {
                    self.sequence = self.sequence.max(sequence);
                }
                let event = item.get("event").unwrap_or(&Value::Null);
                let payload = event.get("payload").unwrap_or(&Value::Null);
                match event.get("type").and_then(Value::as_str) {
                    Some("turn-item.updated") => self.upsert_item(payload),
                    Some("runtime-request.updated") => self.upsert_request(payload),
                    Some("run.created" | "run.updated") => self.upsert_run(payload),
                    _ => {}
                }
            }
            _ => {
                if let Some(sequence) = item.get("sequence").and_then(Value::as_u64) {
                    self.sequence = self.sequence.max(sequence);
                }
            }
        }
    }

    /// Marks the state stale for a new subscription; rows stay readable until its snapshot lands.
    pub fn resubscribing(&mut self) {
        self.loaded = false;
    }

    fn upsert_item(&mut self, item: &Value) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return;
        };
        if item.get("type").and_then(Value::as_str) == Some("user_message")
            && let Some(message_id) = item.get("messageId").and_then(Value::as_str)
        {
            self.pending
                .retain(|pending| pending.message_id != message_id);
        }
        self.items.insert(id.to_owned(), item.clone());
    }

    fn upsert_request(&mut self, request: &Value) {
        let Some(id) = request.get("id").and_then(Value::as_str) else {
            return;
        };
        let status = request
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending")
            .to_owned();
        if status != "pending" {
            self.answering.remove(id);
        }
        let decision = request
            .get("decision")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.requests
            .insert(id.to_owned(), RuntimeRequest { status, decision });
    }

    fn upsert_run(&mut self, run: &Value) {
        let Some(id) = run.get("id").and_then(Value::as_str) else {
            return;
        };
        let status = run
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let active = matches!(
            status,
            "preparing" | "queued" | "starting" | "running" | "waiting"
        );
        self.active_runs.insert(id.to_owned(), active);
    }

    fn run_ended(&self, item: &Value) -> bool {
        item.get("runId")
            .and_then(Value::as_str)
            .and_then(|run| self.active_runs.get(run))
            .is_some_and(|active| !active)
    }

    /// The id of a run still going, which a stop interrupts.
    pub fn active_run_id(&self) -> Option<String> {
        self.active_runs
            .iter()
            .find(|(_, active)| **active)
            .map(|(id, _)| id.clone())
    }

    pub fn add_pending(&mut self, message_id: String, text: String) {
        self.pending.push(PendingSend {
            message_id,
            text,
            failed: None,
        });
    }

    pub fn fail_pending(&mut self, message_id: &str, message: String) {
        if let Some(pending) = self.pending.iter_mut().find(|p| p.message_id == message_id) {
            pending.failed = Some(message);
        }
    }

    /// Removes a failed send and returns its text, to send again.
    pub fn take_failed(&mut self, message_id: &str) -> Option<String> {
        let index = self
            .pending
            .iter()
            .position(|p| p.message_id == message_id && p.failed.is_some())?;
        Some(self.pending.remove(index).text)
    }

    pub fn set_answering(&mut self, request_id: &str, answering: bool) {
        if answering {
            self.answering.insert(request_id.to_owned(), true);
        } else {
            self.answering.remove(request_id);
        }
    }

    pub fn timeline(&self) -> Vec<TimelineItem> {
        let mut rows: Vec<&Value> = self
            .items
            .values()
            // Children of subagents and similar nested work stay inside their parent row. A stop's
            // result is the child of its hidden request, and is the only sign the turn was stopped.
            .filter(|item| {
                item.get("parentItemId").is_none_or(Value::is_null)
                    || item.get("type").and_then(Value::as_str) == Some("run_interrupt_result")
            })
            .collect();
        rows.sort_by_key(|item| {
            (
                item.get("ordinal")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX),
                item.get("startedAt")
                    .and_then(Value::as_str)
                    .and_then(parse_iso_ms)
                    .unwrap_or(0),
            )
        });
        let mut timeline: Vec<TimelineItem> = rows
            .into_iter()
            .filter_map(|item| self.timeline_item(item))
            .collect();
        timeline.extend(self.pending.iter().map(|pending| TimelineItem {
            id: format!("pending:{}", pending.message_id),
            kind: TimelineKind::User {
                text: pending.text.clone(),
                delivery: match &pending.failed {
                    Some(message) => Delivery::Failed {
                        message: message.clone(),
                    },
                    None => Delivery::Sending,
                },
            },
        }));
        timeline
    }

    fn timeline_item(&self, item: &Value) -> Option<TimelineItem> {
        let text = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let title = item.get("title").and_then(Value::as_str).map(str::to_owned);
        let status = match item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "failed" | "declined" | "error" => ActivityStatus::Failed,
            "completed" | "cancelled" | "interrupted" | "skipped" => ActivityStatus::Done,
            // A stopped run can leave its rows "in progress" for good.
            _ if self.run_ended(item) => ActivityStatus::Done,
            _ => ActivityStatus::Running,
        };
        let activity = |icon, title: String, detail: Option<String>| TimelineKind::Activity {
            icon,
            title,
            detail: detail.filter(|detail| !detail.trim().is_empty()),
            status,
        };
        let kind = match item.get("type").and_then(Value::as_str)? {
            "user_message" => TimelineKind::User {
                text: text("text"),
                delivery: Delivery::Sent,
            },
            "assistant_message" => TimelineKind::Assistant {
                text: text("text"),
                streaming: item
                    .get("streaming")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            "proposed_plan" => TimelineKind::Assistant {
                text: text("markdown"),
                streaming: item
                    .get("streaming")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            "reasoning" => activity(
                ActivityIcon::Thinking,
                "Thinking".into(),
                first_line(&text("text")),
            ),
            "todo_list" => {
                let steps = array(item.get("steps"));
                let done = steps
                    .iter()
                    .filter(|step| step.get("status").and_then(Value::as_str) == Some("completed"))
                    .count();
                let current = steps
                    .iter()
                    .find(|step| step.get("status").and_then(Value::as_str) == Some("running"))
                    .and_then(|step| step.get("text").and_then(Value::as_str))
                    .map(str::to_owned);
                activity(
                    ActivityIcon::Plan,
                    format!("Plan, {done} of {} done", steps.len()),
                    current,
                )
            }
            "command_execution" => activity(
                ActivityIcon::Command,
                title.unwrap_or_else(|| "Ran command".into()),
                Some(text("input")),
            ),
            "file_change" => {
                let file = text("fileName");
                let name = file.rsplit('/').next().unwrap_or(&file).to_owned();
                let operation = match text("operation").as_str() {
                    "add" | "create" => "Created",
                    "delete" => "Deleted",
                    _ => "Edited",
                };
                activity(ActivityIcon::File, format!("{operation} {name}"), None)
            }
            "dynamic_tool" => activity(
                ActivityIcon::Tool,
                title.unwrap_or_else(|| text("toolName")),
                None,
            ),
            "file_search" | "web_search" => activity(
                ActivityIcon::Search,
                title.unwrap_or_else(|| "Searched".into()),
                item.get("pattern")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            ),
            "subagent" => activity(
                ActivityIcon::Agent,
                title.unwrap_or_else(|| "Subagent".into()),
                first_line(&text("prompt")),
            ),
            "approval_request" => {
                let request_id = text("requestId");
                TimelineKind::Approval {
                    state: self.approval_state(&request_id),
                    request_id,
                    request_kind: text("requestKind"),
                    prompt: text("prompt"),
                }
            }
            "user_input_request" => TimelineKind::Notice {
                text: "The agent asked a question. Answer it in T3 Code on another device.".into(),
                is_error: false,
            },
            "error" => TimelineKind::Notice {
                text: item
                    .get("failure")
                    .map(crate::rpc::describe)
                    .unwrap_or_else(|| "The agent stopped with an error.".into()),
                is_error: true,
            },
            "system_notice" | "run_interrupt_result" => TimelineKind::Notice {
                text: text("message"),
                is_error: false,
            },
            // Bookkeeping rows with nothing to read.
            "checkpoint"
            | "run_interrupt_request"
            | "thread_created"
            | "fork"
            | "handoff"
            | "compaction"
            | "notification" => return None,
            other => activity(
                ActivityIcon::Other,
                title.unwrap_or_else(|| other.replace('_', " ")),
                None,
            ),
        };
        Some(TimelineItem {
            id: item.get("id")?.as_str()?.to_owned(),
            kind,
        })
    }

    fn approval_state(&self, request_id: &str) -> ApprovalState {
        let Some(request) = self.requests.get(request_id) else {
            return ApprovalState::Closed;
        };
        match (request.status.as_str(), request.decision.as_deref()) {
            ("pending", _) if self.answering.contains_key(request_id) => ApprovalState::Answering,
            ("pending", _) => ApprovalState::Waiting,
            ("resolved", Some("accept" | "acceptForSession" | "acceptAlways")) => {
                ApprovalState::Approved
            }
            ("resolved", Some("decline" | "cancel")) => ApprovalState::Denied,
            _ => ApprovalState::Closed,
        }
    }

    pub fn waiting_approvals(&self) -> usize {
        self.requests
            .values()
            .filter(|request| request.status == "pending")
            .count()
    }
}

fn first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    Some(line.chars().take(160).collect())
}

fn array(value: Option<&Value>) -> &[Value] {
    value
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}
