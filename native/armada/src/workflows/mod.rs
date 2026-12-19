mod protocol;
use crate::state::{Panel, State};
pub use protocol::*;
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab {
    #[default]
    Inbox,
    Runs,
    Files,
    Settings,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Pick {
    pub run: String,
    pub question: Option<String>,
}

impl Pick {
    pub fn run(id: &str) -> Self {
        Self {
            run: id.to_owned(),
            question: None,
        }
    }
    pub fn question(q: &Waiting) -> Self {
        Self {
            run: q.run_id.clone(),
            question: Some(q.key.clone()),
        }
    }
}

#[derive(Clone)]
pub enum Destination {
    Tab(Tab),
    File(String, bool),
    Close,
    Quit(bool),
    Reload,
}

pub struct Change {
    pub label: &'static str,
    pub note: String,
    pub request: Value,
}

pub enum Confirm {
    Change(Change),
    Leave(Destination),
}

pub struct Editor {
    pub name: String,
    pub code: TextEdit,
    pub baseline: Option<String>,
    pub disk: Option<String>,
}

impl Editor {
    fn new(name: String, source: Option<String>) -> Self {
        let mut code = TextEdit::new(source.as_deref().unwrap_or_default());
        code.set_caret(0);
        Self {
            name,
            code,
            baseline: source.clone(),
            disk: source,
        }
    }
    pub fn dirty(&self) -> bool {
        self.code.text != self.baseline.as_deref().unwrap_or_default()
    }
    pub fn conflict(&self) -> bool {
        self.baseline != self.disk
    }
    fn update(&mut self, source: Option<String>, saving: bool) {
        if !saving
            && !self.dirty()
            && !self.conflict()
            && source.is_some()
            && source != self.baseline
        {
            *self = Self::new(self.name.clone(), source);
        } else {
            self.disk = source;
        }
    }
}

#[derive(Default)]
pub struct Workflows {
    pub watch: Option<u64>,
    pub read: Option<u64>,
    pub pending: Option<(u64, Change)>,
    pub confirm: Option<Confirm>,
    pub tab: Tab,
    pub access: Option<Access>,
    pub list: Option<List>,
    pub selected: Option<Pick>,
    pub run: Option<Run>,
    pub files: Option<Files>,
    pub editor: Option<Editor>,
    pub file: Option<String>,
    pub naming: bool,
    pub filename: TextEdit,
    pub kept: TextEdit,
    pub query: TextEdit,
    pub filter: Option<String>,
    pub show_filter: bool,
    pub newest: bool,
    pub skipped: bool,
    pub expanded: HashSet<usize>,
    pub reasons: HashMap<(String, String), TextEdit>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub shown: usize,
}

fn matches(query: &str, words: &[&str], tags: &[String]) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    let mut haystack = words.join(" ");
    for tag in tags {
        haystack.push(' ');
        haystack.push_str(tag)
    }
    let text = haystack.to_lowercase();
    query.split_whitespace().all(|word| text.contains(word))
}

impl Workflows {
    pub fn dirty(&self) -> bool {
        self.editor.as_ref().is_some_and(Editor::dirty)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn runs(&self) -> impl Iterator<Item = &Row> {
        let query = self.query.text.to_lowercase();
        self.list.iter().flat_map(|l| &l.runs).filter(move |row| {
            let run = &row.heading;
            (self.skipped || run.status != "skipped")
                && self.filter.as_ref().is_none_or(|f| f == &run.workflow)
                && matches(
                    &query,
                    &[
                        &run.title,
                        &run.workflow,
                        &run.run_id,
                        row.ask.as_deref().unwrap_or_default(),
                    ],
                    &run.tags,
                )
        })
    }
    pub fn inbox(&self) -> Vec<&Waiting> {
        let query = self.query.text.to_lowercase();
        let mut items: Vec<_> = self
            .list
            .iter()
            .flat_map(|l| &l.questions)
            .filter(|q| {
                self.filter.as_ref().is_none_or(|kind| kind == &q.kind)
                    && matches(&query, &[&q.title, &q.workflow, &q.context], &q.tags)
            })
            .collect();
        if self.newest {
            items.reverse()
        }
        items
    }
    pub fn picks(&self) -> Vec<Pick> {
        match self.tab {
            Tab::Inbox => self.inbox().into_iter().map(Pick::question).collect(),
            Tab::Runs => self
                .runs()
                .map(|row| Pick::run(&row.heading.run_id))
                .collect(),
            _ => vec![],
        }
    }
    pub fn failed(&mut self, id: u64, message: &str) {
        if self.pending.take_if(|(sent, _)| *sent == id).is_some()
            || self.read == Some(id)
            || self.watch == Some(id)
        {
            self.error = Some(message.to_owned());
        }
    }
}

impl State {
    fn workflow_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"workflows","request":request}))
    }
    pub fn show_workflows(&mut self) {
        if self.windows.detached() || self.workflows.busy() {
            return;
        }
        self.close_panel();
        let Some(id) = self.workflow_command(json!({"type":"observe"})) else {
            return;
        };
        self.workflows.watch = Some(id);
        self.workflows.shown = 80;
        self.panel = Panel::Workflows;
    }
    fn workflow_read(&mut self, request: Value) {
        let old = self.workflows.read.take();
        self.release(old);
        self.workflows.read = self.workflow_command(request);
        if self.workflows.read.is_none() {
            self.workflows.error = self.error.take();
        }
    }
    pub fn workflow_pick(&mut self, pick: Pick, tx: &mut Tx) {
        if self.workflows.busy() || self.workflows.editor.is_some() {
            return;
        }
        self.workflows.error = None;
        self.workflows.notice = None;
        self.workflows.show_filter = false;
        self.workflows.expanded.clear();
        self.workflows.run = None;
        self.workflow_read(json!({"type":"run","input":{"runId":pick.run}}));
        self.workflows.selected = Some(pick);
        tx.scroll_to_y("workflow-run", 0.);
    }
    pub fn workflow_step(&mut self, delta: i32, tx: &mut Tx) {
        let picks = self.workflows.picks();
        if picks.is_empty() {
            return;
        }
        let index = picks
            .iter()
            .position(|pick| Some(pick) == self.workflows.selected.as_ref());
        let next = match index {
            Some(i) => i.saturating_add_signed(delta as isize).min(picks.len() - 1),
            None if delta < 0 => picks.len() - 1,
            None => 0,
        };
        self.workflows.shown = self.workflows.shown.max(next + 1);
        self.workflow_pick(picks[next].clone(), tx);
        tx.scroll_into_view(format!("workflow-row-{next}"));
    }
    pub fn workflow_go(&mut self, where_to: Destination, tx: &mut Tx) {
        if self.workflows.busy() {
            return;
        }
        if self.workflows.dirty() {
            self.workflows.confirm = Some(Confirm::Leave(where_to));
            return;
        }
        self.workflow_leave(where_to, tx);
    }
    fn workflow_leave(&mut self, where_to: Destination, tx: &mut Tx) {
        self.workflows.error = None;
        self.workflows.notice = None;
        self.workflows.naming = false;
        self.workflows.filename.clear();
        match where_to {
            Destination::Close => {
                self.close_panel();
                tx.focus("composer", false);
            }
            Destination::Quit(window) => {
                self.close_panel();
                if window {
                    tx.request_user_close()
                } else {
                    tx.request_quit()
                }
            }
            Destination::File(name, new) => {
                self.workflows.editor = new.then(|| Editor::new(name.clone(), None));
                self.workflows.file = Some(name.clone());
                self.workflow_read(json!({"type":"files","name":name}));
                if new {
                    tx.focus_next_in("workflow-code", false);
                }
            }
            Destination::Reload => {
                if let Some(edit) = self.workflows.editor.as_mut() {
                    if edit.disk.is_some() {
                        *edit = Editor::new(edit.name.clone(), edit.disk.clone());
                    } else {
                        self.workflow_leave(Destination::Tab(Tab::Files), tx);
                    }
                }
            }
            Destination::Tab(tab) => {
                let f = &mut self.workflows;
                let old = f.read.take();
                f.tab = tab;
                f.shown = 80;
                f.filter = None;
                f.show_filter = false;
                f.query.clear();
                f.file = None;
                f.editor = None;
                f.run = None;
                f.selected = None;
                f.files = None;
                f.expanded.clear();
                f.kept = TextEdit::new(
                    f.access
                        .as_ref()
                        .map_or_else(String::new, |a| a.kept.to_string()),
                );
                self.release(old);
                match tab {
                    Tab::Inbox | Tab::Runs => self.workflow_step(1, tx),
                    Tab::Files => self.workflow_read(json!({"type":"files"})),
                    Tab::Settings => {}
                }
                tx.scroll_to_y("workflow-list", 0.);
            }
        }
    }
    pub fn workflow_back(&mut self, tx: &mut Tx) {
        if self.workflows.busy() || self.workflows.confirm.take().is_some() {
            return;
        }
        if std::mem::take(&mut self.workflows.show_filter) {
            return;
        }
        if self.workflows.naming {
            self.workflows.naming = false;
            return;
        }
        if self.workflows.file.is_some() {
            self.workflow_go(Destination::Tab(Tab::Files), tx);
        } else {
            self.workflow_go(Destination::Close, tx);
        }
    }
    pub fn workflow_keys(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.workflows.busy() {
            return true;
        }
        if key.key == Key::Escape {
            self.workflow_back(tx);
            return true;
        }
        if self.workflows.confirm.is_some() {
            return true;
        }
        if key.is_command('q') {
            tx.request_quit();
            return true;
        }
        if key.is_command('w') {
            self.workflow_back(tx);
            return true;
        }
        if key.is_command('s') {
            self.workflow_save();
            return true;
        }
        if matches!(self.workflows.tab, Tab::Inbox | Tab::Runs) {
            if key.is_command('f') {
                tx.focus("workflow-search", false);
                return true;
            }
            if matches!(key.key, Key::Up | Key::Down)
                && (key.mods.alt || self.workflows.query.focused)
            {
                self.workflow_step(if key.key == Key::Up { -1 } else { 1 }, tx);
                return true;
            }
        }
        key.mods.primary()
            && !['a', 'c', 'v', 'x', 'z', 'y']
                .iter()
                .any(|c| key.is_command(*c))
    }
    pub fn workflow_confirm(&mut self, tx: &mut Tx) {
        if let Some(confirm) = self.workflows.confirm.take() {
            match confirm {
                Confirm::Change(change) => self.workflow_send(change),
                Confirm::Leave(where_to) => self.workflow_leave(where_to, tx),
            }
        }
    }
    pub fn workflow_send(&mut self, change: Change) {
        if self.workflows.busy() {
            return;
        }
        self.workflows.error = None;
        self.workflows.notice = None;
        if let Some(id) = self.workflow_command(change.request.clone()) {
            self.workflows.pending = Some((id, change));
        } else {
            self.workflows.error = self.error.take();
        }
    }
    pub fn workflow_answer(&mut self, key: &str, asked: &str, choice: &str, tx: &mut Tx) {
        let f = &mut self.workflows;
        let Some(run) = &f.run else { return };
        let Some(q) = run
            .questions
            .iter()
            .find(|q| q.key == key && q.asked_at == asked)
        else {
            return;
        };
        let Some(option) = q.choices.iter().find(|c| c.value == choice) else {
            return;
        };
        let draft = (key.to_owned(), asked.to_owned());
        let reason = f.reasons.get(&draft).map_or("", |t| t.text.trim());
        if option.require_reason && reason.is_empty() {
            f.error = Some("Give a reason for this answer.".into());
            tx.focus(format!("workflow-reason-{key}"), false);
            return;
        }
        let mut input = json!({"runId":run.heading.run_id,"name":q.name,"choice":choice});
        if !reason.is_empty() {
            input["reason"] = json!(reason);
        }
        self.workflow_send(Change {
            label: "Send answer",
            note: String::new(),
            request: json!({"type":"answer","askedAt":asked,"input":input}),
        });
    }
    pub fn workflow_create(&mut self, tx: &mut Tx) {
        let f = &mut self.workflows;
        let mut name = f.filename.text.trim().to_owned();
        if name.is_empty() {
            return;
        }
        if ![".ts", ".mts", ".js", ".mjs"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            name.push_str(".ts");
        }
        if name.starts_with(['.', '-'])
            || name
                .chars()
                .any(|c| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '.' | '_'))
        {
            f.error = Some("Choose a file name such as release.ts, without a folder path.".into());
            return;
        }
        if f.files
            .as_ref()
            .is_some_and(|files| files.files.iter().any(|file| file.name == name))
        {
            f.error = Some("A file with this name already exists.".into());
            return;
        }
        self.workflow_go(Destination::File(name, true), tx);
    }
    pub fn workflow_save(&mut self) {
        let f = &mut self.workflows;
        let Some(edit) = &f.editor else { return };
        if !edit.dirty() || !f.access.as_ref().is_some_and(|a| a.enabled && a.save) || f.busy() {
            return;
        }
        let note = if edit.conflict() {
            "The file changed on disk. Saving replaces the version now on the server."
        } else {
            "The server loads this code as soon as you save. Only save code you trust."
        };
        f.confirm = Some(Confirm::Change(Change {
            label: "Save file",
            note: format!("Save {}? {note}", edit.name),
            request: json!({"type":"save","baseline":edit.disk,"input":{"name":edit.name,"source":edit.code.text}}),
        }));
    }
    pub fn workflow_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if self.panel != Panel::Workflows {
            return;
        }
        let f = &mut self.workflows;
        if f.watch == Some(reply.id) {
            f.access = reply.access;
        }
        if let Some(error) = reply.error {
            f.failed(reply.id, &error);
            return;
        }
        if f.watch == Some(reply.id) {
            let first = f.list.is_none();
            let enabled = f.access.as_ref().is_some_and(|a| a.enabled);
            if !enabled {
                f.list = None;
                if !f.dirty() {
                    self.workflow_leave(Destination::Tab(Tab::Settings), tx);
                }
                return;
            }
            if let Some(list) = reply.list {
                let tab = if list.questions.is_empty() {
                    Tab::Runs
                } else {
                    Tab::Inbox
                };
                f.list = Some(list);
                if first && !f.dirty() {
                    self.workflow_leave(Destination::Tab(tab), tx);
                }
            }
        } else if f.read == Some(reply.id) {
            if let Some(run) = reply.detail {
                if f.selected
                    .as_ref()
                    .is_none_or(|p| p.run != run.heading.run_id)
                {
                    return;
                }
                for q in &run.questions {
                    f.reasons
                        .entry((q.key.clone(), q.asked_at.clone()))
                        .or_default();
                }
                f.run = Some(run);
            }
            if let Some(files) = reply.files {
                if let Some(name) = &f.file {
                    let source = files
                        .files
                        .iter()
                        .find(|file| &file.name == name)
                        .and_then(|file| file.source.clone());
                    if let Some(edit) = &mut f.editor {
                        edit.update(source, f.pending.is_some());
                    } else if let Some(source) = source {
                        f.editor = Some(Editor::new(name.clone(), Some(source)));
                    } else {
                        f.error = Some("This file has been removed from the server.".into());
                    }
                }
                f.files = Some(files);
            }
        } else if let Some((_, change)) = f.pending.take_if(|(id, _)| *id == reply.id) {
            let action = change.request["type"].as_str().unwrap_or_default();
            if let Some(result) = reply.write {
                let damaged = !result.problems.is_empty();
                let problems = result
                    .problems
                    .iter()
                    .map(Problem::describe)
                    .collect::<Vec<_>>()
                    .join("\n");
                if !result.changed {
                    f.error = Some(if damaged {
                        problems
                    } else {
                        "No changes were saved.".into()
                    });
                    return;
                }
                if action == "remove" {
                    self.workflow_leave(Destination::Tab(Tab::Files), tx);
                } else if let Some(edit) = &mut f.editor {
                    if change.request["baseline"].as_str() == edit.disk.as_deref() {
                        edit.disk = Some(edit.code.text.clone());
                    }
                    edit.baseline = Some(edit.code.text.clone());
                }
                if damaged {
                    self.workflows.error = Some(format!(
                        "The file changed, but the server reported problems.\n{problems}"
                    ))
                } else {
                    self.workflows.notice = Some(
                        if action == "remove" {
                            "Deleted."
                        } else {
                            "Saved."
                        }
                        .into(),
                    );
                }
                return;
            }
            if reply.ok != Some(true) {
                return;
            }
            if action == "answer" {
                if let Some(selection) = &f.selected
                    && let Some(key) = &selection.question
                {
                    f.reasons.retain(|(k, _), _| k != key);
                }
                if f.tab == Tab::Inbox {
                    let picks = f.picks();
                    let pos = picks.iter().position(|p| Some(p) == f.selected.as_ref());
                    let next = pos.map_or_else(
                        || picks.first(),
                        |index| {
                            picks
                                .get(index + 1)
                                .or_else(|| picks.get(index.wrapping_sub(1)))
                        },
                    );
                    if let Some(pick) = next {
                        self.workflow_pick(pick.clone(), tx);
                    } else {
                        self.workflow_leave(Destination::Tab(Tab::Runs), tx);
                    }
                }
            }
            self.workflows.notice = Some(
                match action {
                    "answer" => "Answer sent.",
                    "cancel" => "Cancellation requested.",
                    "resume" => "Resume requested.",
                    _ => "Settings updated.",
                }
                .into(),
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Transport;
    use rune::{Env, Runtime};

    fn runtime() -> Runtime<State> {
        let mut s = State::default();
        s.panel = Panel::Workflows;
        s.workflows.access = Some(Access {
            enabled: true,
            answer: true,
            save: true,
            ..Default::default()
        });
        s.workflows.shown = 80;
        Runtime::new(s, crate::ui::view, (1090., 720.), Env::default())
    }
    #[test]
    fn an_unavailable_run_list_still_updates_server_permissions() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            s.workflows.watch = Some(66);
            s.workflow_reply(
                serde_json::from_value(json!({
                    "id": 66,
                    "error": "Disconnected",
                    "access": {
                        "enabled": true, "kept": 10, "configure": false, "answer": false,
                        "cancel": false, "resume": false, "save": false, "remove": false
                    }
                }))
                .unwrap(),
                tx,
            );
            assert_eq!(s.workflows.error.as_deref(), Some("Disconnected"));
            assert!(!s.workflows.access.as_ref().unwrap().save);
        });
    }

    #[test]
    fn an_external_write_during_save_stays_visible_after_the_response() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.update(|s, tx| {
            s.transport = Some(transport);
            let mut editor = Editor::new("draft.ts".into(), Some("original".into()));
            editor.code = TextEdit::new("mine");
            editor.update(Some("from disk".into()), false);
            assert!(editor.conflict() && editor.dirty());
            s.workflows.editor = Some(editor);
            s.workflows.tab = Tab::Files;
            s.workflow_save();
            s.workflow_confirm(tx);
            let op = receive().unwrap();
            assert_eq!(op["command"]["request"]["baseline"], "from disk");
            let edit = s.workflows.editor.as_mut().unwrap();
            edit.update(Some("original".into()), true);
            s.workflow_reply(
                serde_json::from_value(
                    json!({"id":op["id"],"write":{"changed":true,"problems":[]}}),
                )
                .unwrap(),
                tx,
            );
            let edit = s.workflows.editor.as_ref().unwrap();
            assert!(edit.conflict());
            assert_eq!(edit.code.text, "mine");
            assert_eq!(edit.disk.as_deref(), Some("original"));
            s.workflow_go(Destination::Reload, tx);
            assert_eq!(s.workflows.editor.as_ref().unwrap().code.text, "original");
        });
    }

    #[test]
    fn moving_from_a_reason_field_keeps_each_answer_on_its_original_question() {
        let mut rt = runtime();
        let (transport, receive) = Transport::recorded();
        rt.update(|s, tx| {
            s.transport = Some(transport);
            let waiting = |id: &str| json!({
                "runId": id, "key": id, "title": "Ready?", "context": "Review",
                "kind": "Test", "workflow": "Demo", "tags": [], "askedAt": "pending"
            });
            let f = &mut s.workflows;
            let list = json!({
                "questions": [waiting("first"), waiting("second")],
                "runs": [], "skipped": 0, "definitions": []
            });
            f.list = Some(serde_json::from_value(list).unwrap());
            f.read = Some(91);
            f.selected = Some(Pick { run: "first".into(), question: Some("first".into()) });
            let detail = json!({
                "runId": "first", "workflow": "Test", "title": "Review", "updatedAt": "now",
                "startedAt": "now", "status": "waiting", "tags": [], "retired": false, "ended": false,
                "lines": [], "children": [], "steps": [], "references": [],
                "questions": [{
                    "name": "ask", "key": "first", "askedAt": "pending",
                    "title": "Ready?", "links": [], "choices": [{"value":"No","requireReason":true}]
                }]
            });
            let reply = json!({"id": 91, "detail": detail});
            s.workflow_reply(serde_json::from_value(reply).unwrap(), tx);
            s.workflow_answer("first", "pending", "No", tx);
            assert!(receive().is_none() && s.workflows.error.is_some());
        });
        rt.frame(0.);
        rt.settle_all();
        rt.frame(0.);
        rt.key(KeyEvent::from(Key::Text("Needs a demo".into())));
        rt.frame(0.);
        let mut key = KeyEvent::from(Key::Down);
        key.mods.alt = true;
        rt.key(key);
        rt.frame(0.);
        assert_eq!(
            rt.state.workflows.reasons[&("first".into(), "pending".into())].text,
            "Needs a demo"
        );
        assert_eq!(rt.state.workflows.selected.as_ref().unwrap().run, "second");
        rt.update(|s, tx| {
            s.workflow_answer("first", "pending", "No", tx);
            assert!(!s.workflows.busy());
            s.workflow_reply(
                serde_json::from_value(json!({"id":91,"error":"Stale"})).unwrap(),
                tx,
            );
            assert!(s.workflows.error.is_none());
        });
    }
}
