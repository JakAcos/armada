use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Card {
    pub access: String,
}

#[derive(Deserialize, PartialEq, Eq, Clone)]
pub struct Destination {
    pub id: String,
    pub name: String,
    pub origins: Vec<String>,
    pub access: Option<String>,
    pub preset: Option<String>,
    pub mint: bool,
    pub initial: bool,
}

#[derive(Deserialize)]
pub struct Link {
    pub id: String,
    pub name: String,
    pub origins: Vec<String>,
    pub access: String,
    pub status: String,
    pub detail: Option<String>,
    pub expires: String,
}

#[derive(Deserialize)]
pub struct Snapshot {
    pub writable: bool,
    pub remove: bool,
    pub targets: Vec<Destination>,
    pub links: Vec<Link>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    data: Option<Snapshot>,
    origin: Option<String>,
    notice: Option<String>,
    error: Option<String>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    List,
    Choose,
    Access,
    Confirm,
    Remove(String),
}

#[derive(Default)]
pub struct Peers {
    pub page: Page,
    pub watch: Option<u64>,
    pub pending: Option<u64>,
    pub card: Option<String>,
    pub data: Option<Snapshot>,
    pub target: Option<Destination>,
    pub address: TextEdit,
    pub access: String,
    pub origin: Option<String>,
    pub paste: bool,
    pub code: TextEdit,
    pub error: Option<String>,
    pub notice: Option<String>,
}

impl Peers {
    pub fn manual(&self) -> bool {
        self.paste || self.target.as_ref().is_none_or(|target| !target.mint)
    }

    pub fn existing(&self) -> Option<&str> {
        self.card.as_ref()?;
        self.target.as_ref()?.access.as_deref()
    }

    pub fn go(&mut self, page: Page) {
        if self.pending.is_some() {
            return;
        }
        self.code = TextEdit::new("").secure();
        self.paste = false;
        self.error = None;
        self.notice = None;
        self.origin = None;
        if !matches!(page, Page::Access | Page::Confirm) {
            if self.target.take().is_some() {
                self.access = "approval-required".into();
            }
            self.address.clear();
        }
        self.page = page;
    }

    pub fn select(&mut self, id: &str) {
        let Some(data) = self
            .data
            .as_ref()
            .filter(|d| d.writable && self.pending.is_none())
        else {
            return;
        };
        let Some(target) = data.targets.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        self.target = Some(target);
        self.address.clear();
        self.go(if self.existing().is_some() {
            Page::Confirm
        } else {
            Page::Access
        });
    }

    fn update(&mut self, data: Snapshot) {
        if self.pending.is_none() {
            if let Page::Remove(id) = &self.page
                && (!data.remove || !data.links.iter().any(|l| l.id == *id))
            {
                self.go(Page::List);
            } else if self
                .target
                .as_ref()
                .is_some_and(|t| !data.writable || !data.targets.contains(t))
            {
                self.go(Page::Choose);
                self.error = Some("The connection changed. Review the destination again.".into());
            }
        }
        self.data = Some(data);
    }

    pub fn failed(&mut self, id: u64, message: &str) {
        if self.watch == Some(id) {
            self.data = None;
            self.watch = None;
        } else if self.pending.take_if(|p| *p == id).is_none() {
            return;
        }
        self.code = TextEdit::new("").secure();
        self.error = Some(message.into());
    }
}

impl State {
    pub fn show_peers(&mut self) {
        self.start_peers(None);
    }

    pub fn start_peers(&mut self, card: Option<String>) {
        if !self.workspace.peer_support || self.peers.pending.is_some() {
            return;
        }
        let mut request = json!({"type":"observe"});
        let mut access = "approval-required".to_owned();
        if let Some(id) = &card {
            let Some(row) = self
                .details
                .items
                .iter()
                .find(|i| i.id == *id && i.source_thread_id == self.target.thread)
            else {
                return;
            };
            let Some(info) = &row.link_request else {
                return;
            };
            if !self.workspace.peer_answer {
                return;
            }
            request["card"] = json!({"threadId":self.target.thread,"itemId":id});
            access = info.access.clone();
        }
        self.close_panel();
        let Some(watch) = self.command(json!({"action":"peers","request":request})) else {
            return;
        };
        self.peers = Peers {
            card,
            watch: Some(watch),
            access,
            ..Default::default()
        };
        self.peers.go(if self.peers.card.is_some() {
            Page::Choose
        } else {
            Page::List
        });
        self.panel = Panel::Peers;
    }

    pub fn validate_peers(&mut self) {
        if self.panel != Panel::Peers {
            return;
        }
        if !self.workspace.peer_support
            || self.peers.card.as_ref().is_some_and(|id| {
                !self.workspace.peer_answer
                    || !self.details.items.iter().any(|item| {
                        &item.id == id
                            && item.link_request.is_some()
                            && item.source_thread_id == self.target.thread
                    })
            })
        {
            self.close_panel();
        }
    }

    pub fn review_peer(&mut self, tx: &mut Tx) {
        if self.peers.pending.is_some() {
            return;
        }
        let Some(t) = &self.peers.target else { return };
        if t.origins.is_empty() && t.preset.is_none() {
            let address = self.peers.address.text.trim();
            if address.is_empty() {
                return;
            }
            self.peer_action(json!({"type":"address","value":address}));
            return;
        }
        self.peers.go(Page::Confirm);
        if self.peers.manual() {
            tx.focus("peer-code", false);
        }
    }

    pub fn submit_peer(&mut self) {
        let p = &self.peers;
        if p.page != Page::Confirm || p.data.as_ref().is_none_or(|d| !d.writable) {
            return;
        }
        let Some(target) = &p.target else { return };
        if p.existing().is_some() {
            self.peer_action(json!({"type":"use","environmentId":target.id}));
            return;
        }
        let mut request =
            json!({"type":"link","access":p.access,"target":target.id,"origins":target.origins});
        if let Some(origin) = p.origin.as_ref().or(target.preset.as_ref()) {
            request["address"] = json!(origin);
        }
        if p.manual() {
            let code = p.code.text.trim();
            if code.is_empty() {
                return;
            }
            request["code"] = json!(code);
        }
        self.peer_action(request);
    }

    pub fn peer_action(&mut self, mut request: Value) {
        if self.peers.pending.is_some() || self.panel != Panel::Peers {
            return;
        }
        if let Some(id) = &self.peers.card
            && request["type"] != "address"
        {
            request["card"] = json!({"threadId":self.target.thread,"itemId":id});
        }
        self.peers.error = None;
        self.peers.notice = None;
        self.peers.pending = self.command(json!({"action":"peers","request":request}));
        self.peers.code = TextEdit::new("").secure();
        if self.peers.pending.is_none() {
            self.peers.error = self.error.take();
        }
    }

    pub fn peer_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let p = &mut self.peers;
        if let Some(message) = reply.error {
            p.failed(reply.id, &message);
        } else if p.watch == Some(reply.id) {
            if let Some(data) = reply.data {
                p.update(data);
            }
        } else if p.pending.take_if(|id| *id == reply.id).is_some() {
            if let Some(origin) = reply.origin {
                p.go(Page::Confirm);
                p.origin = Some(origin);
                tx.focus("peer-code", false);
            } else if p.card.is_some() {
                self.close_panel();
                tx.focus("composer", false);
            } else {
                p.go(Page::List);
                p.notice = reply.notice;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_destination_discards_the_code_and_previous_grant() {
        let snapshot = |origin: &str| {
            serde_json::from_value::<Snapshot>(json!({
            "writable":true,"remove":true,"links":[],
            "targets":[{"id":"build","name":"Build machine","origins":[origin],"mint":false,"initial":false}]
        })).unwrap()
        };
        let mut form = Peers::default();
        form.update(snapshot("https://before.example"));
        form.select("build");
        form.access = "full-access".into();
        form.go(Page::Confirm);
        form.code.insert("sensitive");
        form.update(snapshot("https://after.example"));
        assert!(form.page == Page::Choose && form.target.is_none());
        assert!(form.code.is_masked() && form.code.text.is_empty());
        form.select("build");
        assert_eq!(form.access, "approval-required");
        form.go(Page::Confirm);
        form.code.insert("another");
        form.go(Page::Access);
        assert!(form.code.text.is_empty());
    }
}
