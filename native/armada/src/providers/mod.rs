pub mod protocol;
mod setup;

use crate::state::{Panel, State};
use protocol::*;
use rune::{TextEdit, Tx};
use serde_json::{Value, json};
pub use setup::AuthTerminal;

#[derive(Default, Clone, PartialEq)]
pub enum Page {
    #[default]
    List,
    Add,
    Create(String),
    Detail,
    Edit(Edit),
    Variables,
    Auth,
    Install,
}
#[derive(Clone, PartialEq)]
pub enum Edit {
    Rename,
    Accent,
    Field(String),
    Variable(Option<String>),
}
pub struct Confirmation {
    pub title: String,
    pub detail: String,
    pub request: Value,
}
#[derive(Default)]
pub struct Settings {
    watch: Option<u64>,
    sub: Option<u64>,
    pub pending: Option<u64>,
    pending_link: Option<String>,
    pub data: Option<Snapshot>,
    pub page: Page,
    pub selected: Option<String>,
    pub confirmation: Option<Confirmation>,
    pub field: TextEdit,
    pub key: TextEdit,
    pub sensitive: bool,
    pub error: Option<String>,
    pub auth: Option<Auth>,
    pub install: Option<Install>,
    pub answers: Vec<TextEdit>,
    pub terminal: Option<AuthTerminal>,
}
impl Settings {
    pub fn entry(&self) -> Option<&Entry> {
        let id = self.selected.as_ref()?;
        self.data.as_ref()?.entries.iter().find(|e| e.id == *id)
    }
    pub fn writable(&self) -> bool {
        self.data.as_ref().is_some_and(|d| d.writable)
    }
    pub fn failed(&mut self, id: u64, error: &str) {
        if self.pending == Some(id) {
            self.pending = None;
            self.pending_link = None;
            self.error = Some(error.into());
        } else if self.sub == Some(id) || self.watch == Some(id) {
            self.error = Some(error.into());
        } else if self
            .terminal
            .as_ref()
            .is_some_and(|t| t.pending == Some(id))
        {
            self.terminal = None;
            self.error = Some(error.into());
        }
    }
    fn clear_inputs(&mut self) {
        self.field = TextEdit::default();
        self.key = TextEdit::default();
        self.sensitive = false;
        self.answers.clear();
        self.terminal = None;
        self.confirmation = None;
    }
    pub fn edit(&self, mut edit: Value) -> Option<Value> {
        let instance = self.entry()?;
        edit["instanceId"] = json!(instance.id);
        edit["driver"] = json!(instance.driver);
        Some(json!({"type":"edit","edit":edit}))
    }
    pub fn can_save(&self) -> bool {
        if self.pending.is_some() || self.field.text.len() > 65_536 || !self.writable() {
            return false;
        }
        let empty = self.field.text.trim().is_empty();
        match &self.page {
            Page::Create(_) => !empty,
            Page::Edit(Edit::Variable(name)) => {
                (name.is_some() || !self.key.text.trim().is_empty()) && (!self.sensitive || !empty)
            }
            Page::Edit(Edit::Field(_)) => !self.sensitive || !empty,
            Page::Edit(_) => true,
            _ => false,
        }
    }
    pub fn change(&self) -> Option<Value> {
        if !self.can_save() {
            return None;
        }
        let value = &self.field.text;
        match &self.page {
            Page::Create(driver) if !value.trim().is_empty() => Some(
                json!({"type":"edit","edit":{"type":"create","driver":driver,"label":value.trim()}}),
            ),
            Page::Edit(mode) => self.edit(match mode {
                Edit::Rename => json!({"type":"rename","value":value}),
                Edit::Accent => json!({"type":"accent","value":value}),
                Edit::Field(key) => json!({"type":"field","key":key,"value":value}),
                Edit::Variable(existing) => {
                    let key = existing.as_deref().unwrap_or(self.key.text.trim());
                    if key.is_empty() || (self.sensitive && value.is_empty()) {
                        return None;
                    }
                    json!({"type":"variable","key":key,"value":value,"sensitive":self.sensitive})
                }
            }),
            _ => None,
        }
    }
    pub fn scroll_key(&self) -> &'static str {
        if self.confirmation.is_some() {
            return "provider-confirm";
        }
        match self.page {
            Page::List => "provider-list",
            Page::Add => "provider-add",
            Page::Create(_) => "provider-create",
            Page::Detail => "provider-detail",
            Page::Edit(_) => "provider-edit",
            Page::Variables => "provider-variables",
            Page::Auth => "provider-auth",
            Page::Install => "provider-install",
        }
    }
}

impl State {
    fn provider_request(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"providerSettings","request":request}))
    }
    pub fn show_providers(&mut self) {
        self.close_panel();
        if let Some(id) = self.provider_request(json!({"type":"observe"})) {
            self.provider_settings = Settings {
                watch: Some(id),
                ..Default::default()
            };
            self.panel = Panel::Providers;
        }
    }
    pub fn hide_providers(&mut self) {
        let old = std::mem::take(&mut self.provider_settings);
        self.release(old.sub);
        self.release(old.watch);
    }
    pub fn provider_page(&mut self, page: Page) {
        let p = &mut self.provider_settings;
        let prev = p.sub.take();
        p.pending = None;
        p.pending_link = None;
        p.clear_inputs();
        p.auth = None;
        p.install = None;
        p.error = None;
        p.page = page;
        if p.page == Page::List {
            p.selected = None;
        }
        let request = match p.page {
            Page::Auth if p.writable() => Some("auth"),
            Page::Install => Some("installInfo"),
            _ => None,
        }
        .map(|action| json!({"type":action,"input":{"instanceId":p.selected}}));
        self.release(prev);
        if let Some(req) = request {
            self.provider_settings.sub = self.provider_request(req);
        }
    }
    pub fn provider_back(&mut self, tx: &mut Tx) {
        if self.provider_settings.confirmation.take().is_some() {
            return;
        }
        let page = match self.provider_settings.page {
            Page::List => {
                self.close_panel();
                tx.focus("composer", false);
                return;
            }
            Page::Detail | Page::Add => Page::List,
            Page::Create(_) => Page::Add,
            Page::Edit(Edit::Variable(_)) => Page::Variables,
            _ => Page::Detail,
        };
        self.provider_page(page);
    }
    pub fn provider_form(&mut self, edit: Edit, tx: &mut Tx) {
        let Some(entry) = self.provider_settings.entry() else {
            return;
        };
        let (value, secret) = match &edit {
            Edit::Rename => (entry.label.as_deref().unwrap_or(&entry.name), false),
            Edit::Accent => (entry.color.as_deref().unwrap_or_default(), false),
            Edit::Field(key) => {
                let Some(f) = entry.fields.iter().find(|f| f.key == *key && !f.locked) else {
                    return;
                };
                (f.text(), f.secret)
            }
            Edit::Variable(None) => ("", true),
            Edit::Variable(Some(key)) => {
                let Some(v) = entry.variables.iter().find(|v| v.key == *key && !v.locked) else {
                    return;
                };
                (v.value.as_deref().unwrap_or_default(), v.secret)
            }
        };
        let input = TextEdit::new(value);
        let name = matches!(edit, Edit::Variable(None));
        self.provider_page(Page::Edit(edit));
        self.provider_settings.field = if secret { input.secure() } else { input };
        self.provider_settings.sensitive = secret;
        tx.focus(
            if name {
                "provider-name"
            } else {
                "provider-value"
            },
            false,
        );
    }
    pub fn provider_submit(&mut self, _: &mut Tx) {
        if let Some(request) = self.provider_settings.change() {
            self.provider_run(request)
        }
    }
    pub fn provider_run(&mut self, request: Value) {
        if self.provider_settings.pending.is_some() {
            return;
        }
        self.provider_settings.error = None;
        self.provider_settings.pending = self.provider_request(request);
    }
    pub fn provider_edit(&mut self, edit: Value) {
        if let Some(request) = self.provider_settings.edit(edit) {
            self.provider_run(request)
        }
    }
    pub fn provider_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let p = &mut self.provider_settings;
        let id = Some(reply.id);
        if p.watch == id {
            if let Some(data) = reply.data {
                let lost_access = !data.writable && p.writable();
                p.data = Some(data);
                if (p.selected.is_some() && p.entry().is_none()) || lost_access {
                    self.provider_page(Page::List);
                }
            } else {
                p.error = reply.error;
            }
        } else if p.sub == id {
            if let Some(auth) = reply.auth {
                self.update_provider_auth(auth, tx);
            } else if let Some(install) = reply.install {
                p.install = Some(install);
            } else {
                p.error = reply.error;
            }
        } else if p.pending == id {
            p.pending = None;
            let link = p.pending_link.take();
            p.error = reply.error;
            if p.error.is_some() {
                p.confirmation = None;
                return;
            }
            if let Some(created) = reply.created {
                p.selected = Some(created);
                self.provider_page(Page::Detail);
            } else if p
                .confirmation
                .take()
                .is_some_and(|c| c.request["edit"]["type"] == "remove")
            {
                self.provider_page(Page::List);
            } else if matches!(p.page, Page::Edit(_)) {
                self.provider_back(tx);
            } else if let Some(url) = link {
                self.open_provider_link(&url, tx);
            }
        } else if p.terminal.as_ref().is_some_and(|t| t.pending == id) {
            self.finish_provider_input(reply.error);
        }
    }
}

#[cfg(test)]
mod tests;
