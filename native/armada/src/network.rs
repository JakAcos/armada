use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Address {
    pub label: String,
    pub origin: String,
    pub status: String,
    pub detail: Option<String>,
}

#[derive(Deserialize)]
pub struct Config {
    pub mode: String,
    pub serve: bool,
    pub port: u16,
    pub denial: Option<String>,
    pub addresses: Vec<Address>,
}

impl Config {
    pub fn lan(&self) -> bool {
        self.mode == "network-accessible"
    }
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    data: Option<Config>,
    #[serde(default)]
    relaunch: bool,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Lan(bool),
    Serve(bool),
}

#[derive(Default)]
pub struct Network {
    read: Option<u64>,
    pub saving: Option<u64>,
    pub config: Option<Config>,
    pub change: Option<Change>,
    pub port: TextEdit,
    pub error: Option<String>,
}

impl Network {
    pub fn failed(&mut self, id: u64, message: &str) {
        if self.saving == Some(id) || self.read == Some(id) {
            self.saving = None;
            self.read = None;
            self.error = Some(message.into());
        }
    }
    pub fn port(&self) -> Option<u16> {
        let raw = self.port.text.trim();
        raw.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| raw.parse::<u16>().ok().filter(|p| *p != 0))
            .flatten()
    }
    pub fn confirm(&mut self, change: Option<Change>) {
        if self.saving.is_some() {
            return;
        }
        self.error = None;
        self.change = change;
        if let Some(config) = &self.config {
            self.port = TextEdit::new(config.port.to_string());
        }
    }
}

impl State {
    pub fn show_network(&mut self) {
        if !self.local() || self.network.saving.is_some() {
            return;
        }
        self.close_panel();
        let Some(read) = self.command(json!({"action":"network","request":{"type":"read"}})) else {
            return;
        };
        self.network = Network {
            read: Some(read),
            ..Default::default()
        };
        self.panel = Panel::Network;
    }

    pub fn close_network(&mut self) {
        let read = self.network.read.take();
        self.release(read);
        self.network.confirm(None);
    }

    pub fn restart_blocker(&self) -> Option<&'static str> {
        if self.windows.has_children() {
            return Some("Bring back or close all thread windows before restarting the server.");
        }
        if self.editors().any(|(_, f)| f.dirty() || f.saving()) {
            return Some("Save or close edited files on every environment before restarting.");
        }
        if self.action_in_progress() || self.connections.request.is_some() {
            return Some("Wait for the current action to finish before restarting.");
        }
        None
    }

    pub fn apply_network(&mut self) {
        if !self.local() || self.panel != Panel::Network || self.network.saving.is_some() {
            return;
        }
        let (Some(config), Some(change)) = (&self.network.config, self.network.change) else {
            return;
        };
        if let Some(reason) = self.restart_blocker() {
            self.network.error = Some(reason.into());
            return;
        }
        if matches!(change, Change::Serve(true) | Change::Lan(true)) && config.denial.is_some() {
            return;
        }
        let request = match change {
            Change::Lan(enabled) => {
                json!({"type":"lan","mode":if enabled{"network-accessible"}else{"local-only"}})
            }
            Change::Serve(enabled) => {
                let Some(port) = self.network.port() else {
                    self.network.error = Some("Enter an HTTPS port from 1 to 65535.".into());
                    return;
                };
                json!({"type":"serve","enabled":enabled,"port":port})
            }
        };
        self.network.error = None;
        self.network.saving = self.command(json!({"action":"network","request":request}));
        if self.network.saving.is_none() {
            self.network.error = self.error.take();
        }
    }

    pub fn network_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let applying = self.network.saving == Some(reply.id);
        if !applying && self.network.read != Some(reply.id) {
            return;
        }
        self.network.read = None;
        self.network.saving = None;
        self.network.error = reply.error;
        if self.network.error.is_some() {
            return;
        }
        if applying && reply.relaunch {
            self.close_panel();
            tx.request_relaunch();
            return;
        }
        self.network.config = reply.data;
        self.network.confirm(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_connection_clears_pending_changes_and_visible_credentials() {
        use rune::{Env, Runtime};
        Runtime::new(
            State::default(),
            crate::ui::view,
            (960., 680.),
            Env::default(),
        )
        .update(|s, tx| {
            for panel in [Panel::Network, Panel::Devices] {
                s.panel = panel;
                s.network.saving = Some(9);
                s.devices.revealed = true;
                s.devices.request = Some(11);
                s.receive(
                    crate::protocol::Event::Fatal {
                        message: "Disconnected".into(),
                    },
                    tx,
                );
                assert!(s.network.saving.is_none());
                assert!(!s.devices.revealed);
                assert!(s.devices.request.is_none());
                assert!(s.panel == Panel::Closed);
            }
        });
    }

    #[test]
    fn invalid_requests_clear_only_the_matching_network_change() {
        use rune::{Env, Runtime};
        Runtime::new(
            State::default(),
            crate::ui::view,
            (960., 680.),
            Env::default(),
        )
        .update(|s, tx| {
            s.panel = Panel::Network;
            s.network.saving = Some(9);
            for id in [8, 9] {
                s.receive(
                    serde_json::from_value(json!({"type":"result","id":id,"error":"Try again"}))
                        .unwrap(),
                    tx,
                );
                assert_eq!(s.network.saving.is_none(), id == 9);
            }
            assert_eq!(s.network.error.as_deref(), Some("Try again"));
        });
    }

    #[test]
    fn canceling_a_serve_change_restores_the_port_and_rejects_invalid_values() {
        let mut n = Network {
            config: Some(Config {
                mode: "local-only".into(),
                port: 8443,
                serve: false,
                denial: None,
                addresses: vec![],
            }),
            ..Default::default()
        };
        n.confirm(Some(Change::Serve(true)));
        assert_eq!(n.port(), Some(8443));
        for text in ["0", "-1", "65536", "+443", "https", ""] {
            n.port = TextEdit::new(text);
            assert_eq!(n.port(), None);
        }
        n.confirm(None);
        assert_eq!(n.port(), Some(8443));
        assert!(n.change.is_none());
    }
}
