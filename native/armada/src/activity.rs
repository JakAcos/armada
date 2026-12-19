use crate::protocol::Item;
use crate::state::State;
use rune::TextEdit;
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub thread_id: String,
    pub item_id: String,
    pub index: usize,
}

impl Picture {
    pub fn request(&self) -> serde_json::Value {
        json!({"action":"toolImage", "threadId":self.thread_id, "itemId":self.item_id, "index":self.index})
    }
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    item: Option<Box<Item>>,
    error: Option<String>,
}

#[derive(Default)]
pub struct Activity {
    source: Option<String>,
    revision: Option<String>,
    pub pending: Option<u64>,
    pub full: Option<Box<Item>>,
    pub error: Option<String>,
    pub editor: Option<TextEdit>,
}

impl Activity {
    fn matches(&self, item: &Item) -> bool {
        self.source == item.source_thread_id && self.revision == item.fetch_revision
    }

    fn update_editor(&mut self, item: &Item) {
        let value = if item.kind == "reasoning" {
            Some(item.text.as_str())
        } else {
            item.detail.as_deref()
        };
        let Some(value) = value.filter(|v| v.len() > 1500 || v.lines().nth(9).is_some()) else {
            self.editor = None;
            return;
        };
        if self.editor.as_ref().is_none_or(|edit| edit.text != value) {
            self.editor = Some(TextEdit::new(value));
        }
    }
}

impl State {
    pub fn toggle_activity(&mut self, key: &str) {
        if let Some(previous) = self.details.activity.remove(key) {
            self.release(previous.pending);
        } else {
            self.load_activity(key);
        }
    }

    pub fn load_activity(&mut self, key: &str) {
        let Some(item) = self.details.items.iter().find(|i| i.id == key) else {
            return;
        };
        let mut view = Activity {
            source: item.source_thread_id.clone(),
            revision: item.fetch_revision.clone(),
            ..Default::default()
        };
        if let Some(revision) = &view.revision
            && let Some(thread) = &view.source
        {
            view.pending = self.command(json!({
                "action": "library",
                "request": {"type": "activity", "input": {
                    "threadId": thread, "itemId": key, "revision": revision
                }}
            }));
            if view.pending.is_none() {
                view.error = Some("Reconnect to load this activity.".into());
            }
        } else {
            view.update_editor(item);
        }
        self.details.activity.insert(key.to_owned(), view);
    }

    pub fn refresh_activity(&mut self) {
        if self.details.activity.is_empty() {
            return;
        }
        let mut reload = Vec::new();
        self.details.activity.retain(|key, view| {
            let item = self.details.items.iter().find(|i| i.id == *key);
            if let Some(item) = item
                && view.matches(item)
            {
                if view.revision.is_none() {
                    view.update_editor(item);
                }
                return true;
            }
            reload.push((key.clone(), view.pending, item.is_some()));
            false
        });
        for (key, previous, still_open) in reload {
            self.release(previous);
            if still_open {
                self.load_activity(&key);
            }
        }
    }

    pub fn release_activity(&mut self) {
        for view in std::mem::take(&mut self.details.activity).into_values() {
            self.release(view.pending);
        }
    }

    pub fn activity_reply(&mut self, reply: Reply) -> Option<String> {
        let (key, view) = self
            .details
            .activity
            .iter_mut()
            .find(|(_, v)| v.pending == Some(reply.id))?;
        view.pending = None;
        let Some(full) = reply.item.filter(|item| {
            item.id == *key
                && item.source_thread_id == view.source
                && item.fetch_revision.is_none()
                && self
                    .details
                    .items
                    .iter()
                    .any(|i| i.id == *key && i.kind == item.kind && view.matches(i))
        }) else {
            view.error = Some(
                reply
                    .error
                    .unwrap_or_else(|| "Full output is unavailable.".into()),
            );
            return Some(key.clone());
        };
        view.update_editor(&full);
        view.full = Some(full);
        Some(key.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Transport;

    #[test]
    fn expansion_uses_the_fork_source_refetches_on_completion_and_ignores_canceled_reads() {
        let (transport, sent) = Transport::recorded();
        let mut s = State::default();
        s.transport = Some(transport);
        let item = json!({
            "id": "build", "status": "running", "kind": "command_execution", "text": "build",
            "sourceThreadId": "original", "fetchRevision": "live"
        });
        s.details
            .items
            .push(serde_json::from_value(item.clone()).unwrap());
        s.target.thread = Some("fork".into());
        s.toggle_activity("build");
        let live = sent().unwrap();
        assert_eq!(live["command"]["request"]["input"]["threadId"], "original");
        s.refresh_activity();
        assert!(sent().is_none());
        s.details.items[0].fetch_revision = Some("settled".into());
        s.refresh_activity();
        assert_eq!(sent().unwrap()["command"]["watchId"], live["id"]);
        let settled = sent().unwrap();
        assert_eq!(
            settled["command"]["request"]["input"]["revision"],
            "settled"
        );
        let answer = |id: &serde_json::Value| {
            let mut row = item.clone();
            row["fetchRevision"] = serde_json::Value::Null;
            row["status"] = "completed".into();
            row["detail"] = "check\n".repeat(400).into();
            serde_json::from_value(json!({"id": id,"item":row})).unwrap()
        };
        assert!(s.activity_reply(answer(&live["id"])).is_none());
        assert!(s.details.activity["build"].full.is_none());
        assert_eq!(
            s.activity_reply(answer(&settled["id"])).as_deref(),
            Some("build")
        );
        assert_eq!(
            s.details.activity["build"]
                .editor
                .as_ref()
                .unwrap()
                .text
                .lines()
                .count(),
            400
        );
        s.toggle_activity("build");
        assert!(s.details.activity.is_empty());
        s.toggle_activity("build");
        let again = sent().unwrap();
        s.details.items.clear();
        s.refresh_activity();
        assert_eq!(sent().unwrap()["command"]["watchId"], again["id"]);
        assert!(s.activity_reply(answer(&again["id"])).is_none());
        assert!(s.details.activity.is_empty());
    }
}
