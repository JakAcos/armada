use crate::state::{Panel, State};
use qrcodegen::{QrCode, QrCodeEcc};
use rune::{Pixels, TextEdit, Tx, WakeKey};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub id: String,
    pub title: String,
    pub description: String,
    pub standard: bool,
    pub read_only: bool,
    pub admin: bool,
    pub terminal: bool,
    pub requires: Option<String>,
    pub allowed: bool,
}

#[derive(Deserialize)]
pub struct Link {
    pub id: String,
    pub name: String,
    pub code: Option<String>,
    pub expires: String,
    pub scopes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub name: String,
    pub current: bool,
    pub connected: bool,
    pub ip: Option<String>,
    pub last_seen: Option<String>,
    pub issued: String,
    pub expires: String,
    pub scopes: Vec<String>,
}

#[derive(Deserialize)]
pub struct Trusted {
    pub id: String,
    pub name: String,
    pub code: String,
    pub approved: String,
}

#[derive(Deserialize)]
pub struct Snapshot {
    pub writable: bool,
    pub denial: Option<String>,
    pub scopes: Vec<Grant>,
    pub links: Vec<Link>,
    pub sessions: Vec<Session>,
    pub devices: Vec<Trusted>,
}

#[derive(Deserialize)]
pub struct Address {
    pub origin: String,
    pub url: String,
    pub local: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub credential: String,
    expires_at: u64,
    pub expires: String,
    pub targets: Vec<Address>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub data: Option<Snapshot>,
    pub invite: Option<Invite>,
    pub error: Option<String>,
}

#[derive(Default, Clone, PartialEq, Eq)]
pub enum Page {
    #[default]
    List,
    Create,
    Session(String),
    Link(String),
    Trusted(String),
    SignOut,
}

#[derive(Default)]
pub struct Devices {
    watch: Option<u64>,
    pub request: Option<u64>,
    pub page: Page,
    pub data: Option<Snapshot>,
    pub selected: HashSet<String>,
    pub name: TextEdit,
    pub invite: Option<Invite>,
    pub address: usize,
    pub revealed: bool,
    pub qr: Option<Pixels>,
    pub error: Option<String>,
    deadline: Option<f64>,
}

impl Devices {
    pub fn failed(&mut self, id: u64, message: &str) {
        if self.watch == Some(id) {
            *self = Self::default();
        } else if self.request.take_if(|r| *r == id).is_none() {
            return;
        }
        self.error = Some(message.into());
    }

    pub fn preset(&mut self, read_only: bool) {
        if let Some(data) = &self.data {
            self.selected = data
                .scopes
                .iter()
                .filter(|g| g.allowed && if read_only { g.read_only } else { g.standard })
                .map(|g| g.id.clone())
                .collect();
        }
    }

    pub fn toggle(&mut self, id: &str) {
        let Some(data) = &self.data else { return };
        let Some(grant) = data.scopes.iter().find(|g| g.id == id && g.allowed) else {
            return;
        };
        if self.selected.remove(id) {
            for g in &data.scopes {
                if g.requires.as_deref() == Some(id) {
                    self.selected.remove(&g.id);
                }
            }
        } else {
            if let Some(required) = &grant.requires {
                if !data.scopes.iter().any(|g| g.allowed && &g.id == required) {
                    return;
                }
                self.selected.insert(required.clone());
            }
            self.selected.insert(grant.id.clone());
        }
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.error = None;
        self.revealed = false;
        self.qr = None;
        self.address = 0;
        if self.page == Page::Create {
            self.preset(false);
            self.name = TextEdit::new("");
        }
    }

    pub fn select_address(&mut self, index: usize) {
        self.address = index;
        self.revealed = false;
        self.qr = None;
    }

    pub fn reveal(&mut self) {
        self.revealed = !self.revealed;
        self.qr = None;
        if self.revealed
            && let Some(target) = self
                .invite
                .as_ref()
                .and_then(|i| i.targets.get(self.address))
            && !target.local
        {
            self.qr = qr_pixels(&target.url);
        }
    }

    fn clear_invite(&mut self) {
        if let Some(invite) = self.invite.take()
            && self.page == Page::Link(invite.id)
        {
            self.go(Page::List);
        }
        self.deadline = None;
        self.qr = None;
        self.revealed = false;
    }

    pub fn expire(&mut self, now: f64) -> bool {
        if self.deadline.is_some_and(|at| now >= at) {
            self.clear_invite();
            return true;
        }
        false
    }

    fn update(&mut self, data: Snapshot) {
        let exists = |id: &str| data.links.iter().any(|link| link.id == id);
        if self.invite.as_ref().is_some_and(|i| {
            !exists(&i.id)
                && self
                    .data
                    .as_ref()
                    .is_some_and(|s| s.links.iter().any(|l| l.id == i.id))
        }) {
            self.clear_invite();
        }
        let stale = match &self.page {
            Page::Session(id) => !data.sessions.iter().any(|s| s.id == *id),
            Page::Link(id) => !exists(id) && self.invite.as_ref().is_none_or(|i| i.id != *id),
            Page::Trusted(id) => !data.devices.iter().any(|s| s.id == *id),
            Page::Create => !data.writable || data.denial.is_some(),
            Page::SignOut => !data.writable || !data.sessions.iter().any(|s| !s.current),
            Page::List => false,
        };
        if stale {
            self.go(Page::List)
        }
        if !data.writable || data.denial.is_some() {
            self.clear_invite()
        }
        self.selected
            .retain(|id| data.scopes.iter().any(|g| g.id == *id && g.allowed));
        self.data = Some(data);
    }
}

fn qr_pixels(url: &str) -> Option<Pixels> {
    let qr = QrCode::encode_text(url, QrCodeEcc::Medium).ok()?;
    let modules = qr.size() + 8;
    let scale = (320 / modules).max(1);
    let side = modules * scale;
    let mut pixels = vec![255u8; (side * side * 4) as usize];
    for y in 0..side {
        for x in 0..side {
            if qr.get_module(x / scale - 4, y / scale - 4) {
                let start = ((y * side + x) * 4) as usize;
                pixels[start..start + 3].fill(0);
            }
        }
    }
    Some(Pixels::from_rgba(side as u32, side as u32, pixels))
}

impl State {
    pub fn show_devices(&mut self) {
        self.close_panel();
        self.devices.watch = self.command(json!({"action":"devices","request":{"type":"observe"}}));
        if self.devices.watch.is_some() {
            self.panel = Panel::Devices;
        }
    }

    pub fn hide_devices(&mut self) {
        let devices = std::mem::take(&mut self.devices);
        self.release(devices.watch);
    }

    pub fn change_access(&mut self, request: Value) {
        let d = &self.devices;
        if d.request.is_some() || d.data.as_ref().is_none_or(|s| !s.writable) {
            return;
        }
        self.devices.error = None;
        self.devices.request = self.command(json!({"action":"devices","request":request}));
        if self.devices.request.is_none() {
            self.devices.error = self.error.take();
        }
    }

    pub fn issue_invite(&mut self) {
        let d = &self.devices;
        if d.page != Page::Create || d.selected.is_empty() {
            return;
        }
        let mut request = json!({"type":"create","scopes":d.selected});
        let label = d.name.text.trim();
        if !label.is_empty() {
            request["label"] = json!(label);
        }
        self.change_access(request);
    }

    pub fn device_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let d = &mut self.devices;
        if Some(reply.id) == d.watch {
            if let Some(data) = reply.data {
                d.update(data);
            }
            if let Some(error) = reply.error {
                d.clear_invite();
                d.data = None;
                d.error = Some(error);
            }
            return;
        }
        if d.request != Some(reply.id) || d.data.is_none() {
            if let Some(invite) = reply.invite {
                self.command(json!({"action":"cancelPairing","linkId":invite.id}));
            }
            return;
        }
        d.request = None;
        if let Some(error) = reply.error {
            d.error = Some(error);
            return;
        }
        if let Some(invite) = reply.invite {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs_f64();
            let deadline = tx.clock() + (invite.expires_at as f64 / 1000. - now).max(0.);
            tx.wake_at_key(WakeKey::new(3), deadline);
            d.deadline = Some(deadline);
            d.go(Page::Link(invite.id.clone()));
            d.invite = Some(invite);
        } else {
            if let Page::Link(id) = &d.page
                && d.invite.as_ref().is_some_and(|i| i.id == *id)
            {
                d.clear_invite();
            }
            d.go(Page::List);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        serde_json::from_value(json!({
            "writable":true,"devices":[],"sessions":[],
            "links":[{"id":"secret","name":"Phone","scopes":[],"expires":"tomorrow"}],
            "scopes":[
                {"id":"read","title":"Read","standard":true,"readOnly":true,"allowed":true,"terminal":false,"admin":false,"description":""},
                {"id":"operate","title":"Operate","standard":true,"readOnly":false,"allowed":true,"terminal":true,"admin":false,"requires":"read","description":""},
                {"id":"admin","title":"Admin","standard":true,"readOnly":false,"allowed":false,"terminal":false,"admin":true,"description":""}
            ]
        })).unwrap()
    }
    #[test]
    fn pairs_terminal_permissions_and_drops_grants_the_session_lost() {
        let mut d = Devices::default();
        d.update(snapshot());
        d.go(Page::Create);
        assert_eq!(d.selected.len(), 2);
        d.toggle("read");
        assert!(d.selected.is_empty());
        d.toggle("operate");
        assert!(d.selected.contains("read"));
        d.toggle("admin");
        assert!(!d.selected.contains("admin"));
        let mut smaller = snapshot();
        smaller.scopes[1].allowed = false;
        d.update(smaller);
        assert_eq!(d.selected, HashSet::from(["read".to_owned()]));
    }

    #[test]
    fn a_consumed_or_expired_invite_discards_the_visible_code_and_qr() {
        for expired in [true, false] {
            let mut d = Devices::default();
            d.update(snapshot());
            d.go(Page::Link("secret".into()));
            d.deadline = Some(100.);
            d.invite = Some(Invite {
                id: "secret".into(),
                credential: "test".into(),
                expires_at: 0,
                expires: String::new(),
                targets: vec![Address {
                    origin: "https://test.invalid".into(),
                    url: "https://test.invalid/pair#token=test".into(),
                    local: false,
                }],
            });
            d.reveal();
            assert!(d.qr.is_some());
            if expired {
                assert!(d.expire(100.));
            } else {
                let mut next = snapshot();
                next.links.clear();
                d.update(next);
            }
            assert!(d.invite.is_none() && d.qr.is_none() && !d.revealed);
            assert!(d.page == Page::List);
        }
    }
}
