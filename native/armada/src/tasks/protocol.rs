use crate::protocol::Model;
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod input {
    use super::*;
    use serde::{Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &TextEdit, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&value.text)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TextEdit, D::Error> {
        Ok(TextEdit::new(String::deserialize(deserializer)?))
    }
}

#[derive(Deserialize, Serialize, Default)]
pub struct Filter {
    #[serde(with = "input")]
    pub path: TextEdit,
    pub op: String,
    #[serde(with = "input")]
    pub value: TextEdit,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    #[serde(with = "input")]
    pub title: TextEdit,
    #[serde(with = "input")]
    pub prompt: TextEdit,
    pub enabled: bool,
    pub schedule_mode: String,
    #[serde(with = "input")]
    pub time_of_day: TextEdit,
    pub weekdays: Vec<u8>,
    #[serde(with = "input")]
    pub run_at: TextEdit,
    #[serde(with = "input")]
    pub interval_minutes: TextEdit,
    pub project_id: String,
    pub model_selection: Option<Model>,
    pub runtime_mode: String,
    pub interaction_mode: String,
    pub thread_id: String,
    pub thread_mode: String,
    pub send_mode: String,
    pub workspace_mode: String,
    #[serde(with = "input")]
    pub existing_worktree_path: TextEdit,
    #[serde(with = "input")]
    pub base_ref: TextEdit,
    pub start_from_origin: bool,
    #[serde(with = "input")]
    pub gate_script: TextEdit,
    #[serde(skip_serializing)]
    pub has_secret: bool,
    pub signature_enabled: bool,
    #[serde(with = "input")]
    pub signature_header: TextEdit,
    pub signature_encoding: String,
    #[serde(with = "input")]
    pub signature_prefix: TextEdit,
    #[serde(with = "input")]
    pub signature_secret: TextEdit,
    #[serde(with = "input")]
    pub max_delivery_age_minutes: TextEdit,
    #[serde(with = "input")]
    pub replay_key: TextEdit,
    #[serde(with = "input")]
    pub coalesce_key: TextEdit,
    #[serde(with = "input")]
    pub coalesce_window_seconds: TextEdit,
    pub filters: Vec<Filter>,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    updated_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    #[serde(flatten)]
    pub target: Target,
    pub title: String,
    pub enabled: bool,
    pub schedule: String,
    pub webhook: bool,
    pub project_id: String,
    pub thread_id: Option<String>,
    pub status: String,
    pub next: Option<String>,
    pub last: Option<String>,
    pub count: u64,
    pub error: Option<String>,
    pub blocked: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub time_zone: Option<String>,
    pub local_zone: String,
    pub rows: Vec<Task>,
    pub writable: bool,
    pub once: bool,
    pub modes: bool,
    pub gate: bool,
    pub steer: bool,
    pub webhook_denial: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Review {
    pub schedule: String,
    pub workspace: String,
    pub mode: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    pub id: String,
    pub received_at: String,
    pub method: String,
    pub outcome: String,
    pub signature_verified: bool,
    pub body_bytes: u64,
    pub missing_fields: Vec<String>,
    pub error: Option<String>,
    #[serde(default)]
    pub pending_window: bool,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    pub query: Option<String>,
    pub body: Option<String>,
    pub rendered_prompt: Option<String>,
    #[serde(default)]
    pub body_truncated: bool,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub data: Option<Snapshot>,
    pub draft: Option<Box<Form>>,
    pub review: Option<Review>,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub clipboard: Option<String>,
    pub deliveries: Option<Vec<Delivery>>,
    pub delivery: Option<Delivery>,
}
