mod protocol;
pub use protocol::*;

use crate::state::{State, Tool};
use rune::{TextEdit, Tx};
use rune_kit::diff::{self, DiffState};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Pulls,
    Issues,
}

impl Kind {
    pub fn filters(self) -> &'static [&'static str] {
        match self {
            Self::Issues => &["open", "closed", "all"],
            Self::Pulls => &["open", "merged", "closed", "all"],
        }
    }
    pub fn involvement(self) -> &'static [&'static str] {
        match self {
            Self::Issues => &["all", "assigned", "authored", "mentioned"],
            Self::Pulls => &["all", "reviewing", "authored"],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Overview,
    Conversation,
    Commits,
    Checks,
    Patch,
    Stack,
    Threads,
}

#[derive(Default)]
pub struct Patch {
    pub diff: DiffState,
    pub commit: Option<String>,
    pub next: Option<String>,
    previous: Vec<Option<String>>,
    pub omitted: Vec<Omitted>,
    pub truncated: bool,
}

impl Patch {
    pub fn page(&self) -> usize {
        self.previous.len()
    }
    // The diff view caches rows by this state's revision, which a new `DiffState` restarts,
    // so another patch would be drawn with the rows of the last one.
    fn restart(&mut self, commit: Option<String>) {
        let mut diff = std::mem::take(&mut self.diff);
        diff.set_files(Vec::new());
        *self = Patch {
            diff,
            commit,
            ..Default::default()
        };
    }
}

#[derive(Default)]
pub struct Reader {
    pub tab: Tab,
    pub detail: Option<Box<Detail>>,
    pub activity: Option<Activity>,
    pub patch: Patch,
    pub threads: Vec<Thread>,
    pub stack: Option<Stack>,
    pub visible: usize,
}

impl Reader {
    fn restart(&mut self, visible: usize) {
        let mut patch = std::mem::take(&mut self.patch);
        patch.restart(None);
        *self = Reader {
            patch,
            visible,
            ..Default::default()
        };
    }
}

pub const PAGE: usize = 24;

enum Request {
    Load,
    More,
    Replies(usize),
    Patch(Vec<Option<String>>),
    Refresh(Tab, Option<String>),
}

pub struct Forge {
    pub kind: Kind,
    pub all_projects: bool,
    pub state: &'static str,
    pub author: &'static str,
    pub search: TextEdit,
    query: String,
    pub listing: Option<Listing>,
    pub selected: Option<Reference>,
    pub reader: Reader,
    pub error: Option<String>,
    pending: Option<(u64, Request)>,
}

impl Default for Forge {
    fn default() -> Self {
        Self {
            kind: Kind::Pulls,
            all_projects: false,
            state: "open",
            author: "all",
            search: TextEdit::new(""),
            query: String::new(),
            listing: None,
            selected: None,
            reader: Reader::default(),
            error: None,
            pending: None,
        }
    }
}

impl Forge {
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub fn dirty(&self) -> bool {
        self.search.text.trim() != self.query
    }
    pub fn failed(&mut self, id: Option<u64>, message: &str) {
        if self
            .pending
            .take_if(|(current, _)| id.is_none_or(|id| id == *current))
            .is_some()
        {
            self.error = Some(message.to_owned());
        }
    }
    fn append(&mut self, mut page: Listing) {
        let Some(held) = &mut self.listing else {
            self.listing = Some(page);
            return;
        };
        let mut indices: HashMap<_, _> = held
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.reference.clone(), i))
            .collect();
        for row in page.rows {
            if let Some(i) = indices.get(&row.reference) {
                held.rows[*i] = row;
            } else {
                indices.insert(row.reference.clone(), held.rows.len());
                held.rows.push(row);
            }
        }
        held.rows
            .sort_by(|a, b| b.item.updated_at.cmp(&a.item.updated_at));
        if held.cursors == page.cursors {
            page.cursors.clear();
        }
        held.cursors = page.cursors;
        held.truncated = page.truncated;
        held.errors.extend(page.errors);
        held.errors.sort();
        held.errors.dedup();
    }
}

fn unseen(held: &[Comment], comments: &mut Vec<Comment>) {
    let mut ids: HashSet<_> = held.iter().map(|c| c.id.clone()).collect();
    comments.retain(|c| ids.insert(c.id.clone()));
}

impl State {
    fn cancel_forge_read(&mut self) {
        let pending = self.forge.pending.take();
        self.release(pending.map(|p| p.0));
    }

    pub fn release_forge(&mut self) {
        self.restart_forge(Kind::default(), false);
    }

    fn restart_forge(&mut self, kind: Kind, all_projects: bool) {
        self.cancel_forge_read();
        let mut reader = std::mem::take(&mut self.forge.reader);
        reader.restart(0);
        self.forge = Forge {
            kind,
            all_projects,
            reader,
            ..Forge::default()
        };
    }

    pub fn switch_forge_project(&mut self) {
        if self.tools.active == Some(Tool::Forge) {
            self.release_forge();
            self.tools.active = None;
            self.tools.maximized = false;
        }
    }

    fn request_forge(&mut self, request: Value, refresh: bool, mode: Request) {
        self.cancel_forge_read();
        self.forge.error = None;
        if !self.live {
            self.forge.error = Some("Reconnect to this machine, then refresh.".into());
            return;
        }
        let message = json!({"action":"forge","request":request,"refresh":refresh});
        if let Some(id) = self.command(message) {
            self.forge.pending = Some((id, mode));
        } else {
            self.forge.error = Some(
                self.error
                    .take()
                    .unwrap_or_else(|| "Try again in a moment.".into()),
            );
        }
    }

    pub fn show_forge(&mut self, kind: Kind, tx: &mut Tx) {
        self.activate_tool(Tool::Forge);
        self.restart_forge(kind, self.project().is_none());
        self.search_forge(tx);
        tx.focus("forge-search", false);
    }

    pub fn search_forge(&mut self, tx: &mut Tx) {
        self.load_forge(false, false, tx);
    }

    pub fn load_forge(&mut self, more: bool, refresh: bool, tx: &mut Tx) {
        let browser = &mut self.forge;
        if more && (browser.loading() || browser.dirty()) {
            return;
        }
        if !more {
            browser.query = browser.search.text.trim().to_owned();
            browser.selected = None;
            browser.reader.restart(0);
            browser.listing = None;
            tx.scroll_to_y("forge-list", 0.);
        }
        if browser.query.encode_utf16().count() > 200 {
            self.cancel_forge_read();
            self.forge.error = Some("Shorten the search to 200 characters.".into());
            return;
        }
        let mut input = json!({"state":browser.state,"involvement":browser.author,"limit":30});
        if !browser.query.is_empty() {
            input["query"] = json!(browser.query);
        }
        if !browser.all_projects && !self.target.project.is_empty() {
            input["projectId"] = json!(self.target.project);
        }
        let operation = if browser.kind == Kind::Pulls {
            "pulls"
        } else {
            "issues"
        };
        if more {
            let Some(listing) = &browser.listing else {
                return;
            };
            if listing.cursors.is_empty() {
                return;
            }
            input["cursors"] = json!(listing.cursors);
        }
        self.request_forge(
            json!({"type":operation,"input":input}),
            refresh,
            if more { Request::More } else { Request::Load },
        );
    }

    pub fn read_forge(&mut self, reference: Reference, tx: &mut Tx) {
        self.activate_tool(Tool::Forge);
        self.forge.kind = if reference.pull() {
            Kind::Pulls
        } else {
            Kind::Issues
        };
        self.forge.selected = Some(reference);
        self.request_forge_detail(false, tx);
    }

    fn request_forge_detail(&mut self, refresh: bool, tx: &mut Tx) {
        let Some(reference) = self.forge.selected.as_ref() else {
            return;
        };
        let kind = if reference.pull() { "pull" } else { "issue" };
        let mode = if refresh {
            Request::Refresh(
                self.forge.reader.tab,
                self.forge.reader.patch.commit.clone(),
            )
        } else {
            Request::Load
        };
        let request = json!({"type":kind,"input":reference});
        self.forge.reader.restart(PAGE);
        tx.scroll_to_y("forge-reader", 0.);
        self.request_forge(request, refresh, mode);
    }

    pub fn refresh_forge(&mut self, tx: &mut Tx) {
        if self.forge.selected.is_some() {
            self.request_forge_detail(true, tx);
        } else {
            self.load_forge(false, true, tx);
        }
    }

    pub fn forge_back(&mut self, tx: &mut Tx) {
        let r = &self.forge.reader;
        if r.tab == Tab::Patch && r.patch.commit.is_some() {
            self.forge_tab(Tab::Commits, tx);
        } else if r.tab != Tab::Overview {
            self.forge_tab(Tab::Overview, tx);
        } else if self.forge.selected.is_some() {
            self.cancel_forge_read();
            self.forge.reader.restart(0);
            self.forge.selected = None;
            self.forge.error = None;
            if self.forge.listing.is_none() {
                self.search_forge(tx);
            }
            tx.focus("forge-search", false);
        } else {
            self.hide_tools(tx);
        }
    }

    pub fn forge_tab(&mut self, tab: Tab, tx: &mut Tx) {
        self.load_forge_tab(tab, false, tx);
    }
    fn load_forge_tab(&mut self, tab: Tab, refresh: bool, tx: &mut Tx) {
        self.cancel_forge_read();
        self.forge.error = None;
        let Some(reference) = self.forge.selected.as_ref() else {
            return;
        };
        let r = &mut self.forge.reader;
        if r.detail.is_none() {
            return;
        }
        r.tab = tab;
        r.visible = PAGE;
        tx.scroll_to_y("forge-reader", 0.);
        let kind = match tab {
            Tab::Overview => return,
            Tab::Checks => "checks",
            Tab::Threads => {
                if reference.pull() {
                    "pullLinks"
                } else {
                    "issueLinks"
                }
            }
            Tab::Stack => "stack",
            Tab::Conversation | Tab::Commits => {
                if !reference.pull() || (r.activity.is_some() && !refresh) {
                    return;
                }
                "activity"
            }
            Tab::Patch => {
                self.forge_patch(None, tx);
                return;
            }
        };
        self.request_forge(
            json!({"type":kind,"input":reference}),
            refresh,
            Request::Load,
        );
    }

    pub fn forge_patch(&mut self, commit: Option<String>, tx: &mut Tx) {
        let r = &mut self.forge.reader;
        if r.detail.as_ref().is_none_or(|d| !d.supports_diff) {
            return;
        }
        r.tab = Tab::Patch;
        r.patch.restart(commit);
        tx.scroll_to_y("forge-reader", 0.);
        self.request_patch(vec![None]);
    }
    pub fn forge_patch_page(&mut self, next: bool) {
        if self.forge.loading() {
            return;
        }
        let patch = &self.forge.reader.patch;
        let mut pages = patch.previous.clone();
        if next {
            if let Some(cursor) = &patch.next {
                pages.push(Some(cursor.clone()));
            } else {
                return;
            }
        } else if pages.len() > 1 {
            pages.pop();
        } else {
            return;
        }
        self.request_patch(pages);
    }
    fn request_patch(&mut self, pages: Vec<Option<String>>) {
        let Some(reference) = self.forge.selected.as_ref() else {
            return;
        };
        let r = &self.forge.reader;
        let mut request = json!({"type":"diff","input":reference});
        if let Some(commit) = &r.patch.commit {
            request["input"]["commit"] = json!(commit);
        }
        if let Some(Some(cursor)) = pages.last() {
            request["input"]["cursor"] = json!(cursor);
        }
        if let Some(head) = r.detail.as_ref().and_then(|d| d.head_sha.as_deref()) {
            request["headSha"] = json!(head);
        }
        self.request_forge(request, false, Request::Patch(pages));
    }

    pub fn older_comments(&mut self, thread: Option<usize>) {
        if self.forge.loading() {
            return;
        }
        let Some(reference) = self.forge.selected.as_ref() else {
            return;
        };
        let mut input = json!(reference);
        let r = &self.forge.reader;
        if let Some(index) = thread {
            let Some(discussion) = r.activity.as_ref().and_then(|a| a.threads.get(index)) else {
                return;
            };
            let Some(cursor) = &discussion.next_comments_cursor else {
                return;
            };
            input["threadId"] = json!(discussion.id);
            input["cursor"] = json!(cursor);
            self.request_forge(
                json!({"type":"replies","input":input}),
                false,
                Request::Replies(index),
            );
        } else {
            let Some(cursor) = r.detail.as_ref().and_then(|d| d.comments_cursor.as_ref()) else {
                return;
            };
            input["cursor"] = json!(cursor);
            self.request_forge(
                json!({"type":"olderComments","input":input}),
                false,
                Request::Load,
            );
        }
    }

    pub fn forge_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let browser = &mut self.forge;
        let Some((_, request)) = browser.pending.take_if(|(id, _)| *id == reply.id) else {
            return;
        };
        let Some(payload) = reply
            .result
            .and_then(|value| serde_json::from_value::<Payload>(value).ok())
        else {
            browser.error = Some(
                reply
                    .error
                    .unwrap_or_else(|| "Could not read this repository.".into()),
            );
            return;
        };
        let r = &mut browser.reader;
        match payload {
            Payload::Pulls(page) => {
                if matches!(request, Request::More) {
                    browser.append(page);
                } else {
                    browser.listing = Some(page);
                }
            }
            Payload::Pull(detail) => {
                if let Some(reference) = &browser.selected
                    && let Some(row) = browser
                        .listing
                        .as_mut()
                        .and_then(|p| p.rows.iter_mut().find(|row| row.reference == *reference))
                {
                    row.item.title.clone_from(&detail.item.title);
                    row.item.state.clone_from(&detail.item.state);
                }
                r.detail = Some(detail);
                if let Request::Refresh(tab, commit) = request {
                    if tab == Tab::Patch {
                        self.forge_patch(commit, tx);
                    } else {
                        self.load_forge_tab(tab, true, tx);
                    }
                }
            }
            Payload::Activity(activity) => r.activity = Some(activity),
            Payload::Stack { stack } => r.stack = stack,
            Payload::PullLinks { threads } => r.threads = threads,
            Payload::Checks { checks } => {
                if let Some(detail) = r.detail.as_mut() {
                    detail.checks = checks;
                }
            }
            Payload::Diff {
                patch,
                truncated,
                next_cursor,
                omitted_file_stats,
            } => {
                let Request::Patch(previous) = request else {
                    return;
                };
                r.patch.diff.set_files(diff::parse(&patch));
                r.patch.next =
                    next_cursor.filter(|cursor| !previous.iter().flatten().any(|p| p == cursor));
                r.patch.previous = previous;
                r.patch.truncated = truncated;
                r.patch.omitted = omitted_file_stats;
            }
            Payload::OlderComments {
                mut comments,
                next_cursor,
            } => {
                if let Some(detail) = r.detail.as_mut() {
                    unseen(&detail.comments, &mut comments);
                    r.visible += comments.len();
                    comments.append(&mut detail.comments);
                    detail.comments = comments;
                    detail.comments_cursor = next_cursor;
                }
            }
            Payload::Replies {
                mut comments,
                next_cursor,
            } => {
                if let Request::Replies(index) = request
                    && let Some(discussion) =
                        r.activity.as_mut().and_then(|a| a.threads.get_mut(index))
                {
                    // Issue comments page backwards from the newest; thread replies page forwards.
                    unseen(&discussion.comments, &mut comments);
                    discussion.comments.append(&mut comments);
                    discussion.next_comments_cursor = next_cursor;
                }
            }
        }
    }
}
