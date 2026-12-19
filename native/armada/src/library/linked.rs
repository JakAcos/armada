use crate::protocol::Patch;
use crate::state::{State, Tool};
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Remote {
    pub environment_id: String,
    pub thread_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    id: u64,
    pub title: Option<String>,
    pub machine: String,
    pub live: bool,
    pub may_pair: bool,
    pub working: bool,
    pub has_more: bool,
    pub history_busy: bool,
    pub history_failed: bool,
    pub error: Option<String>,
    patch: Option<Patch>,
}

#[derive(Deserialize)]
pub struct Body {
    id: u64,
    pub text: Option<String>,
    pub detail: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct Connection {
    id: u64,
    #[serde(default)]
    paired: bool,
    #[serde(default)]
    manual: bool,
    error: Option<String>,
    host: Option<String>,
}

pub struct Reading {
    pub target: Remote,
    pub source: Option<String>,
    watch: u64,
    pub display: Option<Update>,
    pub confirm: bool,
    pub pair: Option<u64>,
    pub expanded: Option<String>,
    pub body: Option<Body>,
    detail: Option<u64>,
}

impl Reading {
    fn new(target: Remote, source: Option<String>, watch: u64) -> Self {
        Self {
            target,
            source,
            watch,
            display: None,
            confirm: false,
            pair: None,
            expanded: None,
            body: None,
            detail: None,
        }
    }

    pub fn may_pair(&self) -> bool {
        self.display
            .as_ref()
            .is_some_and(|data| data.live && data.may_pair)
    }

    pub fn release(self, state: &mut State) {
        state.release(Some(self.watch));
        state.release(self.detail);
        state.release(self.pair);
    }
}

impl State {
    pub fn read_departure(&mut self, tx: &mut Tx) {
        if let Some(m) = self.thread().and_then(|t| t.movement.as_ref())
            && m.state == "departed"
            && let Some(thread) = &m.thread_id
        {
            let target = Remote {
                environment_id: m.environment_id.clone(),
                thread_id: thread.clone(),
            };
            self.read_through(target, None, tx);
        }
    }

    pub fn retry_linked(&mut self, tx: &mut Tx) {
        if let Some(r) = &self.library.links.peer
            && r.pair.is_none()
        {
            self.read_through(r.target.clone(), r.source.clone(), tx);
        }
    }

    pub fn read_through(&mut self, target: Remote, source: Option<String>, tx: &mut Tx) {
        if self.connections.switching() || !self.live || self.library.links.pending.is_some() {
            return;
        }
        let Some(watch) =
            self.command(json!({"action":"linked","request":{"type":"observe","target":target}}))
        else {
            return;
        };
        self.activate_tool(Tool::Relations);
        self.release_relations();
        let pane = &mut self.library.links;
        pane.peer = Some(Reading::new(target, source, watch));
        pane.details.loading = true;
        tx.scroll_to_bottom("related-reader");
    }

    pub fn linked_update(&mut self, mut update: Update, tx: &mut Tx) {
        let pane = &mut self.library.links;
        let Some(read) = pane.peer.as_mut().filter(|r| r.watch == update.id) else {
            return;
        };
        if !update.may_pair || !update.live {
            read.confirm = false;
        }
        let mut canceled = None;
        if let Some(patch) = update.patch.take() {
            let first = pane.details.items.is_empty();
            if !pane.details.apply(patch) {
                pane.failure = Some("Reopen the linked conversation to refresh it.".into());
                return;
            }
            if first {
                tx.scroll_to_bottom("related-reader");
            }
            if read
                .expanded
                .as_ref()
                .is_some_and(|id| !pane.details.items.iter().any(|i| i.id == *id))
            {
                read.expanded = None;
                read.body = None;
                canceled = read.detail.take();
            }
        }
        pane.details.loading =
            !update.live && update.error.is_none() && pane.details.items.is_empty();
        read.display = Some(update);
        self.release(canceled);
    }

    pub fn linked_history(&mut self) {
        if let Some(read) = &self.library.links.peer
            && read
                .display
                .as_ref()
                .is_some_and(|d| d.live && d.has_more && !d.history_busy)
        {
            self.command(
                json!({"action":"linked","request":{"type":"history","target":read.target}}),
            );
        }
    }

    pub fn linked_item(&mut self, id: &str) {
        let pane = &mut self.library.links;
        let Some(r) = pane.peer.as_mut() else { return };
        let close = r.expanded.as_deref() == Some(id);
        let Some(item) = pane.details.items.iter().find(|row| row.id == id) else {
            return;
        };
        let mut target = r.target.clone();
        if let Some(source) = &item.source_thread_id {
            target.thread_id = source.clone();
        }
        r.expanded = None;
        r.body = None;
        let previous = r.detail.take();
        self.release(previous);
        if !close
            && let Some(next) = self.command(
                json!({"action":"linked","request":{"type":"detail","target":target,"itemId":id}}),
            )
            && let Some(r) = &mut self.library.links.peer
        {
            r.detail = Some(next);
            r.expanded = Some(id.into());
        }
    }

    pub fn linked_body(&mut self, body: Body) {
        if let Some(r) = &mut self.library.links.peer
            && r.detail.take_if(|id| *id == body.id).is_some()
        {
            r.body = Some(body);
        }
    }

    pub fn confirm_linked_connection(&mut self) {
        if let Some(r) = &mut self.library.links.peer
            && r.may_pair()
            && r.pair.is_none()
        {
            r.confirm = !r.confirm;
        }
    }

    pub fn pair_linked(&mut self) {
        let Some(read) = &self.library.links.peer else {
            return;
        };
        if !read.may_pair() || !read.confirm || self.windows.detached() || read.pair.is_some() {
            return;
        }
        let pending =
            self.command(json!({"action":"linked","request":{"type":"pair","target":read.target}}));
        if let Some(read) = &mut self.library.links.peer {
            read.pair = pending;
            read.confirm = false;
            self.library.links.failure = None;
        }
    }

    pub fn linked_connection(&mut self, result: Connection, tx: &mut Tx) {
        let Some(r) = &mut self.library.links.peer else {
            return;
        };
        if r.pair.take_if(|id| *id == result.id).is_none() {
            return;
        }
        if result.manual {
            let expected = r.target.environment_id.clone();
            self.show_connections();
            self.pair_form(crate::connections::Method::Code, tx);
            self.connections.expected = Some(expected);
            if let Some(host) = result.host {
                self.connections.host = TextEdit::new(&host);
                tx.focus("pair-secret", false);
            }
        } else if !result.paired {
            self.library.links.failure = result.error;
        }
    }

    pub fn close_linked(&mut self, tx: &mut Tx) {
        if self.library.links.peer.as_ref().is_some_and(|r| r.confirm) {
            self.confirm_linked_connection();
        } else if let Some(id) = self
            .library
            .links
            .peer
            .as_ref()
            .and_then(|r| r.expanded.clone())
        {
            self.linked_item(&id);
        } else {
            self.hide_tools(tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn stale_read_and_pairing_replies_cannot_redirect_the_next_conversation() {
        let mut rt = Runtime::new(
            State::default(),
            crate::ui::view,
            (1180., 760.),
            Env::default(),
        );
        rt.update(|s, tx| {
            let target = Remote {
                environment_id: "build".into(),
                thread_id: "plan".into(),
            };
            let state = |id, live| {
                serde_json::from_value(
                    json!({"id":id,"live":live,"mayPair":live,"machine":"Builder",
                "working":false,"hasMore":false,"historyBusy":false,"historyFailed":false}),
                )
                .unwrap()
            };
            s.library.links.peer = Some(Reading::new(target, None, 12));
            s.linked_update(state(12, true), tx);
            s.confirm_linked_connection();
            s.linked_update(state(11, false), tx);
            assert!(s.library.links.peer.as_ref().unwrap().confirm);
            s.linked_update(state(12, false), tx);
            let view = s.library.links.peer.as_mut().unwrap();
            assert!(!view.confirm && !view.may_pair());
            view.pair = Some(17);
            let manual = |id| {
                serde_json::from_value(json!({"id":id,"manual":true,"host":"https://builder.test"}))
                    .unwrap()
            };
            s.linked_connection(manual(16), tx);
            assert_eq!(s.library.links.peer.as_ref().unwrap().pair, Some(17));
            assert!(s.connections.expected.is_none());
            s.linked_connection(manual(17), tx);
            assert_eq!(s.connections.expected.as_deref(), Some("build"));
            assert_eq!(s.connections.host.text, "https://builder.test");
            s.close_panel();
            assert!(s.connections.expected.is_none() && s.connections.host.text.is_empty());
        });
    }
}
