use crate::protocol::Group;
use crate::state::{Panel, State};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    #[default]
    Labels,
    Snooze,
    Delete,
}

#[derive(Default)]
pub struct Organizer {
    pub page: Page,
    pub tag: TextEdit,
    pub group: TextEdit,
    pub presets: Vec<Preset>,
    pub date: TextEdit,
    pub time: TextEdit,
    pub amount: TextEdit,
    pub unit: usize,
    pub error: Option<String>,
    pub pending: Option<u64>,
    expected: Option<Group>,
    close_after_save: bool,
    submitted_tag: Option<String>,
}

#[derive(Deserialize)]
pub struct Options {
    presets: Vec<Preset>,
    date: String,
    time: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub label: String,
    pub when_label: String,
    snoozed_until: String,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Labels => "Tags and groups",
            Self::Snooze => "Snooze conversation",
            Self::Delete => "Delete conversation?",
        }
    }
}

impl Organizer {
    pub const UNITS: [&'static str; 3] = ["minutes", "hours", "days"];

    fn set_defaults(&mut self, values: Options) {
        self.presets = values.presets;
        self.date = TextEdit::new(values.date);
        self.time = TextEdit::new(values.time);
    }
}

impl State {
    fn start_organizing(&mut self, page: Page) -> bool {
        if !self.live || !self.workspace.operate || self.thread().is_none() {
            return false;
        }
        self.close_panel();
        self.library.organizer = Organizer {
            page,
            expected: self.thread().and_then(|thread| thread.group.clone()),
            ..Default::default()
        };
        self.panel = Panel::Organize;
        true
    }

    pub fn organize(&mut self) {
        self.start_organizing(Page::Labels);
    }

    pub fn snooze_menu(&mut self) {
        if self
            .thread()
            .is_some_and(|t| t.can_snooze || t.snoozed_until.is_some())
            && self.start_organizing(Page::Snooze)
        {
            self.save_organization(json!({"action":"snoozeOptions"}), false);
        }
    }

    pub fn confirm_delete(&mut self) {
        if !self.busy() && !self.sending() {
            self.start_organizing(Page::Delete);
        }
    }

    pub fn delete_thread(&mut self) {
        if self.library.organizer.page == Page::Delete && !self.busy() && !self.sending() {
            self.save_organization(json!({"action":"deleteThread"}), true);
        }
    }

    fn save_organization(&mut self, mut command: Value, close: bool) {
        if self.panel != Panel::Organize
            || !self.workspace.operate
            || !self.live
            || self.library.organizer.pending.is_some()
            || self.thread().is_none()
        {
            return;
        }
        command["threadId"] = json!(self.target.thread);
        let pending = self.command(command);
        let form = &mut self.library.organizer;
        form.error = if pending.is_none() {
            self.error.clone()
        } else {
            None
        };
        form.pending = pending;
        form.close_after_save = close;
    }

    pub fn organization_result(
        &mut self,
        id: u64,
        options: Option<Options>,
        error: Option<&str>,
    ) -> bool {
        let form = &mut self.library.organizer;
        if self.panel != Panel::Organize || form.pending != Some(id) {
            return false;
        }
        form.pending = None;
        let submitted_tag = form.submitted_tag.take();
        if let Some(message) = error {
            form.error = Some(message.into());
        } else if let Some(values) = options {
            form.set_defaults(values);
        } else if form.close_after_save {
            self.close_panel();
        } else if submitted_tag.as_ref() == Some(&form.tag.text) {
            form.tag.clear();
        }
        true
    }

    pub fn change_groups(&mut self, enabled: bool) {
        if self.workspace.configure {
            self.save_organization(json!({"action":"groupsEnabled","enabled":enabled}), false);
        }
    }

    pub fn tag_thread(&mut self, tag: &str, tagged: bool) {
        let tag = tag.trim();
        if tag.is_empty() || tag.encode_utf16().count() > 64 || tag.chars().any(char::is_control) {
            self.library.organizer.error =
                Some("Enter a tag of 1 to 64 characters on one line.".into());
            return;
        }
        self.save_organization(json!({"action":"tag","tag":tag,"tagged":tagged}), false);
    }

    pub fn add_tag(&mut self) {
        let tag = self.library.organizer.tag.text.clone();
        if self.library.organizer.pending.is_none() {
            self.tag_thread(&tag, true);
            if self.library.organizer.pending.is_some() {
                self.library.organizer.submitted_tag = Some(tag);
            }
        }
    }

    pub fn new_group(&mut self) {
        let name = self.library.organizer.group.text.trim();
        if name.is_empty() || name.encode_utf16().count() > 80 || name.chars().any(char::is_control)
        {
            self.library.organizer.error =
                Some("Enter a group name of 1 to 80 characters on one line.".into());
            return;
        }
        self.join_group(Some(Group {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            icon: None,
        }));
    }

    pub fn join_group(&mut self, group: Option<Group>) {
        if self.workspace.groups {
            self.save_organization(json!({"action":"group","group":group,"expectedGroup":self.library.organizer.expected}),true);
        }
    }

    pub fn snooze(&mut self, choice: Value) {
        if self.thread().is_some_and(|t| t.can_snooze) {
            self.save_organization(json!({"action":"snooze","choice":choice}), true);
        }
    }

    pub fn snooze_for(&mut self) {
        let form = &self.library.organizer;
        self.snooze(json!({"mode":"duration","amount":form.amount.text.trim(),"unit":Organizer::UNITS[form.unit]}));
    }

    pub fn snooze_until(&mut self) {
        let form = &self.library.organizer;
        self.snooze(
            json!({"mode":"date","date":form.date.text.trim(),"time":form.time.text.trim()}),
        );
    }
}
