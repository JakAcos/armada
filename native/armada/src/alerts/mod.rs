mod sound;

use crate::state::State;
use rune::{AppHandle, Tx, WakeKey};
use rune_notify::{self as notify, Permission};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::SyncSender;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    Off,
    Notifications,
    Sound,
    NotificationsAndSound,
}

impl Mode {
    pub fn desktop(self) -> bool {
        matches!(self, Self::Notifications | Self::NotificationsAndSound)
    }
    pub fn sound(self) -> bool {
        matches!(self, Self::Sound | Self::NotificationsAndSound)
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Completion,
    Input,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub thread_id: String,
    pub title: String,
    pub tag: String,
    kind: Kind,
    status: Option<String>,
}

impl Alert {
    pub fn heading(&self) -> &'static str {
        if self.kind == Kind::Completion {
            return "Thread completed";
        }
        match self.status.as_deref() {
            Some("approval") => "Approval needed",
            Some("limited") => "Usage limit reached",
            Some("failed") => "Thread failed",
            Some("request") => "Guest request",
            _ => "Input needed",
        }
    }
}

#[derive(Default)]
pub struct Alerts {
    pub mode: Mode,
    pub in_app: bool,
    pub permission: Option<Permission>,
    pub audio_failed: bool,
    pub toast: Option<Alert>,
    focused: bool,
    registered: bool,
    visible: HashMap<String, String>,
    sound: Option<SyncSender<Kind>>,
    expires: f64,
}

impl Alerts {
    pub fn expire(&mut self, now: f64) -> bool {
        now >= self.expires && self.toast.take().is_some()
    }

    fn badge(&self) {
        let count = self.visible.len() as u32;
        let _ = rune::taskbar::set_app_badge((count > 0).then_some(count));
    }
    pub fn dismiss(&mut self, thread: &str) {
        if let Some(tag) = self.visible.remove(thread) {
            notify::remove(&[&tag]);
            self.badge();
        }
        self.toast.take_if(|item| item.thread_id == thread);
    }

    pub fn dismiss_all(&mut self) {
        if !self.visible.is_empty() {
            notify::remove(
                &self
                    .visible
                    .values()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            );
            self.visible.clear();
            self.badge();
        }
    }

    pub fn register(&mut self, app: AppHandle<State>, ask: bool) {
        if !self.mode.desktop() {
            return;
        }
        if !self.registered {
            let identity = notify::Identity::new("com.jakacos.armada", "Armada");
            if notify::register(&identity).is_err() {
                self.permission = Some(Permission::Unavailable);
                return;
            }
            let click_app = app.clone();
            notify::on_click(move |click| {
                let Some(id) = click.get("thread") else {
                    return;
                };
                if let Some(token) = click.activation_token() {
                    click_app.activate(token);
                } else {
                    click_app.open();
                }
                let id = id.to_owned();
                let environment = click.get("environment").unwrap_or_default().to_owned();
                click_app.update(move |s, tx| {
                    if s.alerts.mode.desktop()
                        && s.target.environment.as_deref().unwrap_or_default() == environment
                    {
                        s.select_thread(id, tx);
                    }
                });
            });
            let listener = app.clone();
            notify::on_permission_change(move |permission| {
                listener.update(move |s, _| s.alerts.permission = Some(permission))
            });
            self.registered = true;
        }
        let update =
            move |permission| app.update(move |s, _| s.alerts.permission = Some(permission));
        if ask {
            notify::request_permission(update);
        } else {
            notify::permission(update);
        }
    }
}

impl State {
    pub fn set_notifications(&mut self, mode: Mode) {
        self.alerts.mode = mode;
        if !mode.sound() {
            self.alerts.sound = None;
            self.alerts.audio_failed = false;
        }
        if !mode.desktop() {
            self.alerts.dismiss_all();
        }
        if let Some(t) = &self.transport {
            self.alerts.register(t.app.clone(), true);
        }
    }

    pub fn focus_changed(&mut self, focused: bool, _tx: &mut Tx) {
        self.alerts.focused = focused;
        if focused && let Some(id) = &self.target.thread {
            self.alerts.dismiss(id);
        }
        if !focused {
            self.alerts.toast = None;
        }
    }

    pub fn notify(&mut self, alert: Alert, tx: &mut Tx) {
        let alerts = &mut self.alerts;
        if alerts.mode.sound() {
            if alerts.sound.is_none()
                && let Some(t) = &self.transport
            {
                alerts.sound = sound::start(t.app.clone());
            }
            if let Some(sound) = &alerts.sound {
                let _ = sound.try_send(alert.kind);
            }
        }
        if alerts.focused {
            if alerts.in_app && self.target.thread.as_ref() != Some(&alert.thread_id) {
                alerts.toast = Some(alert);
                alerts.expires = tx.clock() + 7.;
                tx.wake_at_key(WakeKey::new(2), alerts.expires);
            }
        } else if alerts.mode.desktop() && alerts.permission.is_some_and(Permission::is_allowed) {
            let message = notify::Notification::new(&alert.tag, alert.heading())
                .body(alert.title)
                .info("thread", &alert.thread_id)
                .info(
                    "environment",
                    self.target.environment.as_deref().unwrap_or_default(),
                );
            if notify::post(&message) {
                alerts.visible.insert(alert.thread_id, alert.tag);
                alerts.badge();
            }
        }
    }
}
