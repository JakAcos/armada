use crate::protocol::Item;
use crate::state::State;
use rune::{TextEdit, Tx, WakeKey};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    entry_id: String,
    run_id: Option<String>,
    occurrence: usize,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Found {
    pub id: u64,
    pub complete: Option<bool>,
    pub total_matches: usize,
    pub active_index: usize,
    pub error: Option<String>,
    #[serde(rename = "match")]
    hit: Option<Hit>,
}

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub field: TextEdit,
    pub result: Found,
    pub pending: bool,
    query: String,
    due: Option<f64>,
    watch: Option<u64>,
    pending_entry: Option<String>,
    scroll: bool,
    requested: Option<u64>,
    pub selected: Option<(String, usize)>,
}

impl Find {
    pub fn active(&self, item: &Item) -> Option<usize> {
        if !self.open || self.query != self.field.text.trim() {
            return None;
        }
        self.selected
            .as_ref()
            .filter(|(id, _)| id == &item.id)
            .map(|x| x.1)
    }
}

impl State {
    pub fn clear_find(&mut self) {
        let find = std::mem::take(&mut self.library.find);
        self.release(find.watch);
    }

    pub fn show_find(&mut self, tx: &mut Tx) {
        if self.target.thread.is_none() {
            self.open_search(tx);
            return;
        }
        self.close_panel();
        if self.tools.maximized || self.tools.covers_chat {
            self.hide_tools(tx);
        }
        self.terminal.maximized = false;
        self.library.find.open = true;
        let input = &mut self.library.find.field;
        input.set_selection(0, input.text.len());
        tx.focus("find-thread", false);
    }

    pub(super) fn find_entry(&mut self, entry: String, tx: &mut Tx) {
        self.clear_find();
        self.show_find(tx);
        let f = &mut self.library.find;
        f.query = self.search.text.trim().to_owned();
        f.field = TextEdit::new(&f.query);
        f.pending_entry = Some(entry);
        f.scroll = true;
        self.reveal_hit(tx);
        self.find_by(0);
    }

    fn find_by(&mut self, step: i32) {
        let Some(thread) = self.target.thread.as_ref() else {
            return;
        };
        let f = &mut self.library.find;
        if !f.open || f.query.is_empty() {
            return;
        }
        f.due = None;
        let mut input = json!({"threadId":thread,"query":f.query,"offset":step,"theme":if self.theme==Some(true){"dark"}else{"light"}});
        if let Some(entry) = &f.pending_entry {
            input["start"] = json!({"entryId":entry,"occurrence":0});
        } else if let Some(hit) = &f.result.hit {
            input["start"] = json!({"entryId":hit.entry_id,"occurrence":hit.occurrence});
        }
        let watch = f.watch.take();
        self.release(watch);
        let id = self.read_library(json!({"type":"find","input":input}));
        self.library.find.watch = id;
        self.library.find.pending = id.is_some();
    }

    pub fn next_hit(&mut self, back: bool) {
        let f = &self.library.find;
        if f.field.text.trim() != f.query || f.pending {
            return;
        }
        self.find_by(if f.due.is_some() {
            0
        } else if back {
            -1
        } else {
            1
        });
    }

    pub fn found(&mut self, reply: Found, tx: &mut Tx) {
        let f = &mut self.library.find;
        if f.watch != Some(reply.id) || !f.open || f.query != f.field.text.trim() {
            return;
        }
        f.pending = reply.complete == Some(false);
        if !f.pending {
            f.scroll = reply.hit.is_some() || f.pending_entry.is_some();
            if reply.hit.is_some() {
                f.pending_entry = None;
                f.requested = None;
            }
        }
        f.result = reply;
        self.reveal_hit(tx);
    }

    pub fn reveal_hit(&mut self, tx: &mut Tx) {
        let f = &mut self.library.find;
        if !f.open || !f.scroll {
            return;
        }
        let (entry, run, occurrence) = if let Some(entry) = &f.pending_entry {
            (entry, None, 0)
        } else if let Some(hit) = &f.result.hit {
            (&hit.entry_id, hit.run_id.as_deref(), hit.occurrence)
        } else {
            return;
        };
        if let Some(item) = self
            .details
            .items
            .iter()
            .find(|item| item.message_id.as_ref() == Some(entry) || item.id == *entry)
        {
            f.selected = Some((item.id.clone(), occurrence));
            tx.release_stick_bottom("conversation");
            tx.scroll_center(format!("item-{}", item.id));
            tx.scroll_center("active-thread-hit");
            f.scroll = false;
            f.requested = None;
            return;
        }
        if self.details.loading || f.requested.is_some() {
            return;
        }
        let command = json!({"action":"history","threadId":self.target.thread,"throughEntryId":entry,"runId":run});
        self.library.find.requested = self.command(command);
    }

    pub(super) fn update_find(&mut self, now: f64, tx: &mut Tx) -> bool {
        let f = &mut self.library.find;
        if !f.open {
            return false;
        }
        let text = f.field.text.trim();
        if text != f.query {
            let prior = f.watch.take();
            f.query = text.to_owned();
            f.selected = None;
            f.pending_entry = None;
            f.requested = None;
            f.scroll = false;
            f.result = Found::default();
            f.pending = false;
            f.due = None;
            if text.encode_utf16().count() > 200 {
                f.result.error = Some("Search for up to 200 characters.".into());
            } else if !text.is_empty() {
                f.due = Some(now + 0.15);
                tx.wake_at_key(WakeKey::new(6), now + 0.15);
            }
            self.release(prior);
            return true;
        }
        if f.due.is_some_and(|due| due <= now) {
            self.find_by(0);
            return true;
        }
        false
    }
}
