use crate::protocol::Patch;
use crate::state::{Details, State, Target, Tool};
use rune::Tx;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Relation {
    pub thread_id: String,
    project_id: Option<String>,
    pub kind: String,
    pub title: String,
    pub status: Option<String>,
    pub archived: bool,
    pub model: Option<String>,
    pub stop: Option<String>,
    pub source: bool,
    pub merge_run: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    id: u64,
    thread_id: String,
    rows: Vec<Relation>,
    loading: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    id: u64,
    thread_id: String,
    status: String,
    patch: Option<Patch>,
    error: Option<String>,
}

#[derive(Clone)]
pub enum RelAction {
    Merge(String),
    Stop(String),
}

#[derive(Default)]
pub struct Related {
    reader: Option<u64>,
    pub peer: Option<super::linked::Reading>,
    preview: Option<u64>,
    pub current: Option<String>,
    pub rows: Vec<Relation>,
    pub loading: bool,
    pub error: Option<String>,
    pub details: Details,
    pub confirm: Option<RelAction>,
    pub pending: Option<u64>,
    pub failure: Option<String>,
}

impl Related {
    pub fn link(&self) -> Option<&Relation> {
        let selected = self.current.as_ref()?;
        self.rows.iter().find(|link| link.thread_id == *selected)
    }

    pub fn choose(&mut self, action: RelAction) {
        if self.pending.is_none() && self.still_current(&action) {
            self.failure = None;
            self.confirm = Some(action);
        }
    }

    fn still_current(&self, action: &RelAction) -> bool {
        self.link().is_some_and(|link| match action {
            RelAction::Merge(run) => link.merge_run.as_ref() == Some(run),
            RelAction::Stop(agent) => link.stop.as_ref() == Some(agent),
        })
    }
}

impl State {
    pub fn release_relations(&mut self) {
        let old = std::mem::take(&mut self.library.links);
        self.release(old.reader);
        self.release(old.preview);
        if let Some(peer) = old.peer {
            peer.release(self);
        }
    }

    pub fn switch_relations(&mut self) {
        if self.tools.active != Some(Tool::Relations) {
            return;
        }
        self.release_relations();
        if let Some(id) = self.target.thread.clone() {
            self.library.links.reader =
                self.read_library(json!({"type":"relations","threadId":id}));
            self.library.links.loading = self.library.links.reader.is_some();
        } else {
            self.tools.active = None;
        }
    }

    pub fn show_relations(&mut self) {
        self.activate_tool(Tool::Relations);
        self.switch_relations();
    }

    pub fn toggle_relations(&mut self, tx: &mut Tx) {
        if self.tools.active == Some(Tool::Relations) {
            self.hide_tools(tx)
        } else {
            self.show_relations();
        }
    }

    pub fn relations_reply(&mut self, links: Links, tx: &mut Tx) {
        let pane = &mut self.library.links;
        if pane.reader != Some(links.id) || self.target.thread.as_ref() != Some(&links.thread_id) {
            return;
        }
        pane.rows = links.rows;
        pane.loading = links.loading;
        pane.error = links.error;
        if pane.pending.is_none()
            && pane
                .confirm
                .as_ref()
                .is_some_and(|op| !pane.still_current(op))
        {
            pane.confirm = None;
            pane.failure =
                Some("This conversation changed. Check its latest state before continuing.".into());
        }
        if let Some(id) = pane.current.clone() {
            if pane.link().is_none() && !pane.loading {
                self.clear_related();
            } else if pane.link().is_some() && pane.preview.is_none() {
                self.preview_related(id, tx);
            }
        }
    }

    pub fn preview_related(&mut self, id: String, tx: &mut Tx) {
        if !self.library.links.rows.iter().any(|r| r.thread_id == id)
            || self.library.links.pending.is_some()
        {
            return;
        }
        self.clear_related();
        let read = self.read_library(json!({"type":"preview","threadId":id}));
        let pane = &mut self.library.links;
        pane.current = Some(id);
        pane.details.loading = read.is_some();
        pane.preview = read;
        tx.scroll_to_bottom("related-reader");
    }

    pub fn related_preview(&mut self, update: Preview, tx: &mut Tx) {
        let pane = &mut self.library.links;
        if pane.preview != Some(update.id) || pane.current.as_ref() != Some(&update.thread_id) {
            return;
        }
        if update.status == "deleted" {
            self.clear_related();
            return;
        }
        if let Some(error) = update.error {
            pane.failure = Some(error);
        }
        if let Some(patch) = update.patch {
            let first = pane.details.items.is_empty();
            if pane.details.apply(patch) {
                if first {
                    tx.scroll_to_bottom("related-reader");
                }
            } else {
                pane.failure = Some("The conversation changed. Reopen it to refresh.".into());
            }
        }
        pane.details.loading =
            pane.details.items.is_empty() && update.status != "live" && pane.failure.is_none();
    }

    fn clear_related(&mut self) {
        let pane = &mut self.library.links;
        let previous = pane.preview.take();
        pane.current = None;
        pane.confirm = None;
        pane.failure = None;
        pane.details = Details::default();
        self.release(previous);
    }

    pub fn related_back(&mut self) -> bool {
        if self.library.links.pending.is_some() || self.library.links.confirm.take().is_some() {
            return true;
        }
        if self.library.links.current.is_none() {
            return false;
        }
        self.clear_related();
        true
    }

    pub fn open_linked(&mut self, swap: bool, tx: &mut Tx) {
        let Some(row) = self.library.links.link() else {
            return;
        };
        let target = Target {
            project: row
                .project_id
                .clone()
                .unwrap_or_else(|| self.target.project.clone()),
            thread: Some(row.thread_id.clone()),
            environment: self.target.environment.clone(),
        };
        let old = self.target.thread.clone();
        self.archived = row.archived;
        if self.archived {
            self.load_archive();
        }
        if !swap {
            self.hide_tools(tx);
        }
        self.switch(target, tx);
        if swap {
            self.library.links.current = old;
        }
    }

    pub fn act_on_link(&mut self) {
        if !self.live || !self.workspace.operate {
            return;
        }
        let pane = &self.library.links;
        let Some(row) = pane.link() else {
            return;
        };
        let Some(action) = &pane.confirm else {
            return;
        };
        if pane.pending.is_some() || !pane.still_current(action) {
            return;
        }
        let request = match action {
            RelAction::Merge(run) => {
                json!({"action":"mergeBack","threadId":self.target.thread,"targetThreadId":row.thread_id,"runId":run})
            }
            RelAction::Stop(agent) => {
                json!({"action":"stopChild","threadId":self.target.thread,"subagentId":agent})
            }
        };
        self.library.links.failure = None;
        self.library.links.pending = self.command(request);
    }

    pub fn relation_result(&mut self, id: u64, error: Option<&str>, tx: &mut Tx) -> bool {
        let pane = &mut self.library.links;
        if pane.pending != Some(id) {
            return false;
        }
        pane.pending = None;
        let action = pane.confirm.take();
        if let Some(message) = error {
            pane.failure = Some(message.into());
        } else if matches!(action, Some(RelAction::Merge(_))) {
            self.open_linked(false, tx);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    fn links(id: u64, run: &str) -> Links {
        serde_json::from_value(json!({"threadId":"fork","id":id,"loading":false,"rows":[
        {"threadId":"source","title":"Original","archived":false,"source":true,"kind":"parent","mergeRun":run}
        ]})).unwrap()
    }

    #[test]
    fn a_new_reply_retires_the_previous_confirmation_but_an_old_stream_cannot() {
        let mut rt = Runtime::new(
            State::default(),
            crate::ui::view,
            (1080., 710.),
            Env::default(),
        );
        rt.update(|s, tx| {
            s.target.thread = Some("fork".into());
            s.tools.active = Some(Tool::Relations);
            s.workspace.operate = true;
            s.live = true;
            s.library.links.reader = Some(4);
            s.library.links.preview = Some(9);
            s.library.links.current = Some("source".into());
            s.relations_reply(links(4, "first"), tx);
            s.library.links.confirm = Some(RelAction::Merge("first".into()));
            s.relations_reply(links(3, "stale"), tx);
            assert!(s.library.links.confirm.is_some());
            s.relations_reply(links(4, "latest"), tx);
            assert!(s.library.links.confirm.is_none());
            assert!(s.library.links.failure.is_some());
        });
        rt.frame(0.);
        rt.settle_all();
        let (x, y) = rt.find("merge-back").expect("merge the newest turn");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!(
            matches!(&rt.state.library.links.confirm,Some(RelAction::Merge(run)) if run=="latest")
        );
        assert!(rt.state.library.links.failure.is_none());
    }
}
