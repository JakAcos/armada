mod find;
pub mod linked;
mod organize;
mod relations;
pub(super) use find::Find;
pub use find::Found;
pub use organize::{Options, Organizer, Page};
pub use relations::{Links, Preview, RelAction, Relation};

use crate::protocol::{Project, Thread, Workspace};
use crate::state::{State, Target};
use rune::{Tx, WakeKey};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Library {
    archive: Option<u64>,
    pub archives: Archives,
    family: Option<u64>,
    search: Option<u64>,
    last: String,
    due: Option<f64>,
    pub titles: HashSet<String>,
    pub matches: HashMap<String, Match>,
    pub searching: bool,
    pub failed: bool,
    pub find: Find,
    pub filter: Filter,
    pub filters_open: bool,
    pub organizer: organize::Organizer,
    pub links: relations::Related,
    pub folded: HashSet<(String, String, &'static str)>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Active,
    Unread,
    Working,
    Snoozed,
    Settled,
    Starred,
}

impl Library {
    pub(crate) fn disconnected(&mut self) {
        self.archive = None;
        self.archives.loading = false;
        self.family = None;
        self.search = None;
        self.searching = false;
        self.due = None;
        self.find = Default::default();
        self.organizer = Default::default();
        self.links = Default::default();
    }
}

impl Thread {
    pub fn section(&self) -> &'static str {
        if self.archived {
            ""
        } else if self.snoozed_until.is_some() {
            "Snoozed"
        } else if self.settled {
            "Settled"
        } else {
            ""
        }
    }
}

impl Filter {
    pub fn includes(self, t: &Thread) -> bool {
        match self {
            Self::All => true,
            Self::Active => !t.settled && t.snoozed_until.is_none(),
            Self::Unread => t.unread || t.attention,
            Self::Working => t.active_run_id.is_some() || t.attention,
            Self::Snoozed => t.snoozed_until.is_some(),
            Self::Settled => t.settled,
            Self::Starred => t.pinned,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All threads",
            Self::Active => "Active",
            Self::Unread => "Unread",
            Self::Working => "Working",
            Self::Snoozed => "Snoozed",
            Self::Settled => "Settled",
            Self::Starred => "Pinned",
        }
    }
}

#[derive(Deserialize, Default)]
pub struct Archives {
    pub id: u64,
    pub data: Option<Workspace>,
    pub loading: bool,
    pub failed: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub thread_id: String,
    pub source: String,
    pub snippet: String,
    pub message_id: Option<String>,
    pub hits: Option<usize>,
}

#[derive(Deserialize)]
pub struct Matches {
    pub id: u64,
    pub titles: HashSet<String>,
    pub matches: Vec<Match>,
    pub loading: bool,
    pub failed: bool,
}

impl State {
    fn read_library(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"library","request":request}))
    }

    pub fn projects(&self) -> impl Iterator<Item = &Project> {
        let active = &self.workspace.projects;
        active.iter().chain(
            self.library
                .archives
                .data
                .iter()
                .flat_map(|a| &a.projects)
                .filter(|p| !active.iter().any(|current| current.id == p.id)),
        )
    }

    pub fn lookup_thread(&self, id: &str) -> Option<&Thread> {
        self.workspace
            .threads
            .iter()
            .chain(self.library.archives.data.iter().flat_map(|s| &s.threads))
            .find(|t| t.id == id)
    }

    pub(crate) fn resync_library(&mut self) {
        self.library.last.clear();
        if self.archived {
            self.load_archive();
        }
        self.switch_family();
    }

    pub fn load_archive(&mut self) {
        let previous = self.library.archive.take();
        self.release(previous);
        self.library.archives.loading = true;
        self.library.archive = self.read_library(json!({"type":"archives"}));
    }

    pub fn archive_response(&mut self, reply: Archives) {
        if self.library.archive == Some(reply.id) {
            self.library.archives = reply;
        }
    }

    pub fn show_archive(&mut self) {
        self.archived = !self.archived;
        self.search.clear();
        self.library.filter = Filter::All;
        if self.archived {
            self.load_archive();
        }
    }

    pub fn more_settled(&mut self) {
        if self.workspace.paging != "pending" {
            self.read_library(json!({"type":"older"}));
        }
    }

    pub fn switch_family(&mut self) {
        self.clear_find();
        let prior = self.library.family.take();
        self.release(prior);
        if let Some(thread) = &self.target.thread
            && !self.archived
        {
            self.library.family = self.read_library(json!({"type":"family","threadId":thread}));
        }
    }

    pub fn family_response(&mut self, id: u64, failed: bool) {
        if self.inbox.lookup == Some(id) {
            if failed {
                self.release(self.inbox.lookup);
                self.inbox.lookup = None;
                self.inbox.error = Some("Could not look up this conversation.".into());
            } else {
                self.inbox.searched = true;
            }
        } else if self.library.family == Some(id) && failed {
            self.error = Some("Could not load related conversations.".to_owned());
        }
    }

    pub fn open_related(&mut self, id: String, tx: &mut Tx) {
        if self.lookup_thread(&id).is_some() {
            self.select_thread(id, tx);
        } else {
            self.archived = false;
            self.switch(
                Target {
                    thread: Some(id),
                    ..self.target.clone()
                },
                tx,
            );
        }
    }

    pub fn open_search(&mut self, tx: &mut Tx) {
        self.close_panel();
        if self.tools.active.is_some() && (self.tools.compact || self.tools.maximized) {
            self.hide_tools(tx);
        }
        self.sidebar = true;
        tx.focus("search", false);
    }

    pub fn search_result(&mut self, reply: Matches) {
        let lib = &mut self.library;
        if lib.search != Some(reply.id) || lib.last != self.search.text.trim() {
            return;
        }
        lib.matches = reply
            .matches
            .into_iter()
            .map(|hit| (hit.thread_id.clone(), hit))
            .collect();
        lib.titles = reply.titles;
        lib.searching = reply.loading;
        lib.failed = reply.failed;
    }

    pub fn open_match(&mut self, id: String, tx: &mut Tx) {
        let entry = self
            .library
            .matches
            .get(&id)
            .and_then(|hit| hit.message_id.clone());
        let child = self.lookup_thread(&id).and_then(|thread| {
            self.windows.child(&Target {
                environment: self.target.environment.clone(),
                project: thread.project_id.clone(),
                thread: Some(id.clone()),
            })
        });
        self.select_thread(id, tx);
        if let Some(entry) = entry {
            let query = self.search.text.trim().to_owned();
            if let Some(child) = child {
                child.update(move |s, tx| s.find_entry(entry, query, tx));
            } else {
                self.find_entry(entry, query, tx);
            }
        }
    }

    pub fn update_library(&mut self, now: f64, tx: &mut Tx) -> bool {
        let archive_open = self.archived || self.thread().is_some_and(|t| t.archived);
        if !archive_open && self.library.archive.is_some() {
            let archive = self.library.archive.take();
            self.release(archive);
            self.library.archives = Archives::default();
        }
        let query = if self.archived {
            ""
        } else {
            self.search.text.trim()
        };
        if self.library.last != query {
            let lib = &mut self.library;
            let previous = lib.search.take();
            lib.matches.clear();
            lib.titles.clear();
            lib.failed = false;
            lib.last = query.to_owned();
            lib.searching = query.chars().count() >= 2;
            lib.due = lib.searching.then_some(now + 0.18);
            if let Some(due) = lib.due {
                tx.wake_at_key(WakeKey::new(5), due);
            }
            self.release(previous);
            if self.search.text.is_empty() || self.search.text.chars().count() == 1 {
                tx.scroll_to_y("project-list", 0.);
            }
        } else if self.library.due.is_some_and(|due| due <= now) {
            self.library.due = None;
            self.library.search =
                self.read_library(json!({"type":"search","query":self.library.last}));
        }
        self.update_find(now, tx)
    }
}
