mod actions;
mod protocol;
use actions::Operation;
pub use actions::{Action, Confirmation};
pub use protocol::Reply;
use protocol::{Branch, Change, Commit, Payload, Status};

use crate::state::{State, Tool};
use rune::{TextEdit, Tx};
use rune_kit::diff::{self, DiffState};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Changes,
    Branch,
    History,
    Commit,
    Branches,
}

impl Page {
    pub(crate) fn source(self) -> &'static str {
        match self {
            Self::Branch => "branch-range",
            Self::Commit => "commit",
            _ => "working-tree",
        }
    }
}

pub struct Review {
    pub cwd: String,
    pub page: Page,
    pub status: Option<Box<Status>>,
    pub changes: Vec<Change>,
    pub branches: Vec<Branch>,
    pub next_cursor: Option<usize>,
    pub commits: Vec<Commit>,
    pub commit: Option<String>,
    pub title: String,
    pub totals: Option<(usize, usize)>,
    pub truncated: bool,
    pub ignored: HashSet<String>,
    pub whitespace: bool,
    pub file: Option<usize>,
    pub diff: DiffState,
    pub query: TextEdit,
    pub message: TextEdit,
    pub base: Option<String>,
    pub confirmation: Option<Confirmation>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub url: Option<String>,
    pub progress: Option<String>,
    pub cancellable: bool,
    pub note: Option<String>,
    subscription: Option<u64>,
    read: Option<u64>,
    pending: Option<Operation>,
    merge_base: Option<String>,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            cwd: String::new(),
            page: Page::Changes,
            status: None,
            changes: vec![],
            branches: vec![],
            next_cursor: None,
            commits: vec![],
            commit: None,
            title: String::new(),
            totals: None,
            truncated: false,
            ignored: HashSet::new(),
            whitespace: false,
            file: None,
            diff: DiffState::default(),
            query: TextEdit::new(""),
            message: TextEdit::new(""),
            base: None,
            confirmation: None,
            error: None,
            notice: None,
            url: None,
            progress: None,
            cancellable: false,
            note: None,
            subscription: None,
            read: None,
            pending: None,
            merge_base: None,
        }
    }
}

impl Review {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn loading(&self) -> bool {
        self.read.is_some()
    }
    pub fn writable(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.can_write)
    }
    pub fn selected(&self) -> Option<&Change> {
        self.changes.get(self.file?)
    }
    pub fn selected_paths(&self) -> Vec<&str> {
        self.changes
            .iter()
            .filter(|c| !self.ignored.contains(&c.path))
            .map(|c| c.path.as_str())
            .collect()
    }
    fn diff_input(&self) -> Value {
        let mut input = json!({"cwd":self.cwd,"ignoreWhitespace":self.whitespace});
        if self.page == Page::Commit {
            input["commitSha"] = json!(self.commit);
        } else {
            input["sourceKind"] = json!(self.page.source());
            if self.page == Page::Branch
                && let Some(base) = &self.base
            {
                input["baseRef"] = json!(base);
            }
        }
        input
    }

    pub fn failed(&mut self, id: Option<u64>, message: &str) {
        let matches = |n| id.is_none_or(|i| i == n);
        let pending = self.pending.take_if(|p| matches(p.id)).is_some();
        let watched = self.subscription.take_if(|n| matches(*n)).is_some();
        let read = self.read.take_if(|n| matches(*n)).is_some();
        if pending {
            self.progress = None;
            self.cancellable = false;
        }
        if pending || watched || read {
            self.error = Some(message.to_owned());
        }
    }
}

impl State {
    fn release_review_read(&mut self) {
        let id = self.review.read.take();
        self.release(id);
    }

    pub fn release_review(&mut self) {
        self.release_review_read();
        let id = self.review.subscription.take();
        self.release(id);
    }

    // The diff view caches rows by its state's revision, which a new `DiffState` restarts,
    // so the emptied state carries over and the next patch cannot reuse the last one's rows.
    pub fn fresh_review(&mut self) -> Review {
        let mut old = std::mem::take(&mut self.review);
        old.diff.set_files(Vec::new());
        std::mem::swap(&mut self.review.diff, &mut old.diff);
        old
    }

    pub fn switch_review(&mut self) {
        let visible = self.tools.active == Some(Tool::Review);
        if self.review.cwd != self.workspace_cwd().unwrap_or_default() {
            self.release_review();
            let cwd = self.workspace_cwd().unwrap_or_default().to_owned();
            let pending = self.fresh_review().pending;
            self.review.cwd = cwd;
            self.review.pending = pending;
        }
        if visible && self.review.subscription.is_none() && !self.review.cwd.is_empty() {
            self.review.subscription =
                self.review_request("status", json!({"cwd":self.review.cwd}));
        }
    }

    pub fn show_review(&mut self, page: Page, tx: &mut Tx) {
        self.activate_tool(Tool::Review);
        self.switch_review();
        self.review.page = page;
        self.review.confirmation = None;
        self.review.query.clear();
        self.review.notice = None;
        self.review.url = None;
        self.review.error = None;
        if page == Page::Branches {
            tx.focus("branch-search", false);
        }
        self.read_review();
    }

    pub fn toggle_review(&mut self, tx: &mut Tx) {
        if self.tools.active == Some(Tool::Review) {
            self.hide_tools(tx);
        } else {
            self.show_review(Page::Changes, tx);
        }
    }

    fn review_request(&mut self, kind: &str, input: Value) -> Option<u64> {
        self.command(json!({"action":"review","request":{"type":kind,"input":input}}))
    }

    pub fn load_branches(&mut self, more: bool) {
        self.release_review_read();
        let r = &mut self.review;
        if !more {
            r.branches.clear();
            r.next_cursor = None;
        }
        r.error = None;
        let mut input = json!({"cwd":r.cwd,"limit":100});
        let query = r.query.text.trim();
        if !query.is_empty() {
            input["query"] = json!(query);
            input["includeMatchingRemoteRefs"] = json!(true);
        }
        if let Some(cursor) = r.next_cursor {
            input["cursor"] = json!(cursor);
        }
        self.review.read = self.review_request("refs", input);
    }

    pub fn read_review(&mut self) {
        self.release_review_read();
        let r = &mut self.review;
        r.note = None;
        r.file = None;
        r.diff.set_files(vec![]);
        r.title.clear();
        r.totals = None;
        r.truncated = false;
        r.merge_base = None;
        r.commits.clear();
        r.changes.clear();
        r.error = None;
        if r.status.as_ref().is_none_or(|status| !status.is_repo) {
            return;
        }
        match r.page {
            Page::Branches => self.load_branches(false),
            Page::History => {
                let mut input = json!({"cwd":r.cwd});
                if let Some(base) = &r.base {
                    input["baseRef"] = json!(base);
                }
                self.review.read = self.review_request("commits", input);
            }
            _ => {
                let mut input = r.diff_input();
                input["metadataOnly"] = json!(true);
                self.review.read = self.review_request("diff", input);
            }
        }
    }

    pub fn show_patch(&mut self, index: usize) {
        self.release_review_read();
        let r = &mut self.review;
        let Some(change) = r.changes.get(index) else {
            return;
        };
        let mut input = r.diff_input();
        input["file"] = json!({"path":change.path,"previousPath":change.previous_path,"sourceKind":r.page.source()});
        if let Some(change_type) = &change.change_type {
            input["file"]["changeType"] = json!(change_type);
        }
        if let Some(base) = &r.merge_base {
            input["mergeBase"] = json!(base);
        }
        r.file = Some(index);
        r.error = None;
        r.note = None;
        r.diff.set_files(vec![]);
        self.review.read = self.review_request("diff", input);
    }

    pub fn leave_patch(&mut self) {
        self.read_review();
    }

    pub fn review_reply(&mut self, reply: Reply) {
        let Reply { id, result, error } = reply;
        let r = &mut self.review;
        if r.pending.as_ref().is_some_and(|op| op.id == id) {
            self.action_reply(result, error);
            return;
        }
        if r.subscription == Some(id) {
            let Some(Payload::Status(status)) = result else {
                r.subscription = None;
                r.error = error;
                return;
            };
            let changed = r.status.as_ref().is_none_or(|previous| {
                previous.ref_name != status.ref_name
                    || previous.head_sha != status.head_sha
                    || previous.files_digest != status.files_digest
                    || previous.changes != status.changes
                    || previous.additions != status.additions
                    || previous.deletions != status.deletions
                    || previous.is_repo != status.is_repo
            });
            let first = r.status.is_none();
            r.status = Some(status);
            if changed && r.confirmation.is_none() && !r.busy() {
                if let Some(index) = r.file {
                    self.show_patch(index);
                } else if first || matches!(r.page, Page::Changes | Page::Branch) {
                    self.read_review();
                }
            }
            return;
        }
        if r.read != Some(id) {
            return;
        }
        r.read = None;
        if error.is_some() {
            r.error = error;
        }
        match result {
            Some(Payload::Diff { sources }) => {
                let Some(source) = sources
                    .into_iter()
                    .find(|source| source.kind == r.page.source())
                else {
                    if r.file.is_some() {
                        r.note = Some("No patch is available for this file.".into());
                    }
                    return;
                };
                if r.file.is_some() {
                    let files = diff::parse(&source.diff);
                    if source.truncated {
                        r.note = Some("Showing a partial diff.".into());
                    } else if files.is_empty() {
                        r.note = Some("No text changes to display.".into());
                    }
                    r.diff.set_files(files);
                } else {
                    r.title = source.title;
                    r.truncated = source.truncated;
                    r.merge_base = source.merge_base;
                    r.changes = source.files.unwrap_or_default();
                    r.totals = (!r.changes.is_empty()).then(|| {
                        r.changes
                            .iter()
                            .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions))
                    });
                    if r.page == Page::Changes {
                        let paths: HashSet<&str> =
                            r.changes.iter().map(|f| f.path.as_str()).collect();
                        r.ignored.retain(|path| paths.contains(path.as_str()));
                    }
                }
            }
            Some(Payload::Refs { refs, next_cursor }) => {
                r.branches.extend(refs);
                r.next_cursor = next_cursor;
            }
            Some(Payload::Commits { commits, truncated }) => {
                r.commits = commits;
                r.truncated = truncated;
            }
            _ => {}
        }
    }
}
