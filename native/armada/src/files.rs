use crate::state::{State, Tool};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Browse,
    Find,
    Search,
    New,
    SaveAs,
    Edit,
}

#[derive(Deserialize)]
pub struct Entry {
    pub path: String,
    pub kind: String,
    #[serde(default)]
    pub ignored: bool,
    #[serde(default)]
    pub preview: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub path: String,
    pub line_number: usize,
    pub line_content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    relative_path: String,
    contents: String,
    truncated: bool,
    #[serde(default)]
    read_only: bool,
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
enum Payload {
    #[serde(alias = "list", rename = "search")]
    Entries {
        entries: Vec<Entry>,
        truncated: bool,
    },
    Grep {
        matches: Vec<Hit>,
        truncated: bool,
        #[serde(rename = "regexFallbackError")]
        regex_error: Option<String>,
    },
    Read(File),
    Write {
        #[serde(rename = "relativePath")]
        relative_path: String,
    },
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    result: Option<Payload>,
    error: Option<String>,
}

struct Saving {
    id: u64,
    text: String,
    copy: bool,
}

pub struct Editor {
    pub id: String,
    pub cwd: String,
    pub path: String,
    pub code: TextEdit,
    pub readonly: bool,
    pub truncated: bool,
    pub confirm_close: bool,
    pub confirm_reload: bool,
    pub error: Option<String>,
    original: Option<String>,
    saving: Option<Saving>,
}

impl Editor {
    fn new(cwd: String, path: String, contents: Option<String>) -> Self {
        let mut code = TextEdit::new(contents.as_deref().unwrap_or(""));
        code.set_caret(0);
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            cwd,
            path,
            code,
            readonly: false,
            truncated: false,
            confirm_close: false,
            confirm_reload: false,
            error: None,
            original: contents,
            saving: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.original.as_deref() != Some(self.code.text.as_str())
    }

    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    fn goto(&mut self, Location { line, column }: Location) {
        let start = if line < 2 {
            0
        } else {
            self.code
                .text
                .match_indices('\n')
                .nth(line - 2)
                .map_or(self.code.text.len(), |(i, _)| i + 1)
        };
        let end = start
            + self.code.text[start..]
                .find('\n')
                .unwrap_or(self.code.text.len() - start);
        let Some(column) = column else {
            self.code.set_selection(end, start);
            return;
        };
        let mut remaining = column.saturating_sub(1);
        let mut offset = start;
        for c in self.code.text[start..end].trim_end_matches('\r').chars() {
            if remaining < c.len_utf16() {
                break;
            }
            remaining -= c.len_utf16();
            offset += c.len_utf8();
        }
        self.code.set_caret(offset);
    }
}

#[derive(Clone, Copy)]
pub struct Location {
    pub line: usize,
    pub column: Option<usize>,
}

struct Read {
    id: u64,
    cwd: String,
    location: Option<Location>,
    reload: Option<(String, String)>,
}

pub struct Files {
    pub mode: Mode,
    pub cwd: String,
    pub directory: String,
    pub query: TextEdit,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub wrap: bool,
    pub tabs: Vec<Editor>,
    pub current: Option<usize>,
    pub entries: Vec<Entry>,
    pub hits: Vec<Hit>,
    pub truncated: bool,
    pub error: Option<String>,
    pub selected: usize,
    loading: Option<u64>,
    read: Option<Read>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            mode: Mode::Browse,
            cwd: String::new(),
            directory: String::new(),
            query: TextEdit::new(""),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            wrap: false,
            tabs: Vec::new(),
            current: None,
            entries: Vec::new(),
            hits: Vec::new(),
            truncated: false,
            error: None,
            selected: 0,
            loading: None,
            read: None,
        }
    }
}

impl Files {
    pub fn suspend(&mut self) {
        self.loading = None;
        self.read = None;
    }
    pub fn editor(&self) -> Option<&Editor> {
        self.tabs.get(self.current?)
    }

    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.tabs.get_mut(self.current?)
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some() || self.read.is_some()
    }

    pub fn failed(&mut self, id: Option<u64>, message: &str) {
        let failed = |n| id.is_none_or(|i| i == n);
        if self.loading.is_some_and(failed) || self.read.as_ref().is_some_and(|r| failed(r.id)) {
            self.loading = None;
            self.read = None;
            self.error = Some(message.to_owned());
        }
        for tab in &mut self.tabs {
            if tab.saving.take_if(|s| failed(s.id)).is_some() {
                tab.error = Some(message.to_owned());
            }
        }
    }

    pub fn move_selection(&mut self, down: bool) {
        let count = self.entries.len() + self.hits.len();
        if count == 0 {
            return;
        }
        self.selected = if down {
            self.selected + 1
        } else {
            self.selected + count - 1
        } % count;
    }

    fn find(&self, path: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.cwd == self.cwd && tab.path == path)
    }
}

impl State {
    pub fn release_files(&mut self) {
        let read = self.files.read.take();
        let query = self.files.loading.take();
        self.release(read.map(|r| r.id));
        self.release(query);
    }

    pub fn switch_files(&mut self) {
        let cwd = self.workspace_cwd().unwrap_or_default();
        if cwd == self.files.cwd {
            return;
        }
        let cwd = cwd.to_owned();
        self.release_files();
        self.files.cwd = cwd;
        self.files.directory.clear();
        self.files.query.clear();
        self.files.mode = Mode::Browse;
        self.files.current = None;
        self.files.entries.clear();
        self.files.hits.clear();
        if self.tools.active == Some(Tool::Files) {
            self.list_files();
        }
    }

    pub fn show_files(&mut self, mode: Mode, tx: &mut Tx) {
        if matches!(mode, Mode::New | Mode::SaveAs) && !self.workspace.writable {
            self.error = Some("You need file write access on this server.".into());
            return;
        }
        self.activate_tool(Tool::Files);
        self.release_files();
        let cwd = self.workspace_cwd().unwrap_or_default().to_owned();
        if self.files.cwd != cwd {
            self.files.cwd = cwd;
            self.files.directory.clear();
            self.files.current = None;
        }
        if self.files.mode != mode {
            self.files.query.clear();
        }
        self.files.mode = mode;
        self.files.error = None;
        match mode {
            Mode::Browse => self.list_files(),
            Mode::Edit => tx.focus_next_in("file-editor", false),
            Mode::Find | Mode::Search => {
                self.list_files();
                tx.focus("file-query", false);
            }
            Mode::New | Mode::SaveAs => {
                if mode == Mode::New && !self.files.directory.is_empty() {
                    self.files.query = TextEdit::new(format!("{}/", self.files.directory));
                }
                tx.focus("file-query", false);
            }
        }
    }

    pub fn toggle_files(&mut self, tx: &mut Tx) {
        if self.tools.active == Some(Tool::Files) {
            self.hide_tools(tx);
        } else {
            self.show_files(self.files.mode, tx);
        }
    }

    pub fn browse_directory(&mut self, directory: String, tx: &mut Tx) {
        self.files.directory = directory;
        self.show_files(Mode::Browse, tx);
    }

    pub fn list_files(&mut self) {
        self.release_files();
        let files = &mut self.files;
        files.entries.clear();
        files.hits.clear();
        files.truncated = false;
        files.error = None;
        files.selected = 0;
        if files.cwd.is_empty() {
            return;
        }
        let request = match files.mode {
            Mode::Browse => {
                json!({"type":"list","input":{"cwd":files.cwd,"directoryPath":files.directory}})
            }
            Mode::Find => json!({"type":"search","input":{"cwd":files.cwd,
                "query":files.query.text.trim(),"limit":160}}),
            Mode::Search if !files.query.text.is_empty() => json!({"type":"grep","input":{
                "cwd":files.cwd, "query":files.query.text, "caseSensitive":files.case_sensitive,
                "wholeWord":files.whole_word,"useRegex":files.regex,"limit":200
            }}),
            _ => return,
        };
        self.files.loading = self.command(json!({"action":"files", "request":request}));
    }

    pub fn choose_entry(&mut self, index: usize, tx: &mut Tx) {
        if let Some(entry) = self.files.entries.get(index) {
            if entry.kind == "directory" {
                self.browse_directory(entry.path.clone(), tx);
            } else if entry.preview {
                self.follow(
                    &entry.path.clone(),
                    true,
                    crate::file_links::Open::Default,
                    tx,
                );
            } else {
                self.open_file(entry.path.clone(), None, tx);
            }
        } else if let Some(hit) = self.files.hits.get(index) {
            self.open_file(
                hit.path.clone(),
                Some(Location {
                    line: hit.line_number,
                    column: None,
                }),
                tx,
            );
        }
    }

    pub fn submit_file(&mut self, tx: &mut Tx) {
        if matches!(self.files.mode, Mode::New | Mode::SaveAs) {
            if !self.workspace.writable {
                return;
            }
            let path = self.files.query.text.trim().to_owned();
            if path.is_empty() {
                return;
            }
            if self.files.find(&path).is_some() {
                self.files.error = Some("This file is already open.".into());
                return;
            }
            if self.files.mode == Mode::New {
                let index = self.files.tabs.len();
                self.files
                    .tabs
                    .push(Editor::new(self.files.cwd.clone(), path, None));
                self.select_editor(index, tx);
            } else {
                self.save_file(Some(path));
            }
        } else {
            self.choose_entry(self.files.selected, tx);
        }
    }

    pub fn select_editor(&mut self, index: usize, tx: &mut Tx) {
        if self
            .files
            .tabs
            .get(index)
            .is_none_or(|tab| tab.cwd != self.files.cwd)
        {
            return;
        }
        self.files.current = Some(index);
        let tab = &mut self.files.tabs[index];
        tab.confirm_reload = false;
        tab.confirm_close = false;
        tx.scroll_into_view(format!("tab-{}", tab.id));
        self.show_files(Mode::Edit, tx);
    }

    pub fn open_file(&mut self, path: String, location: Option<Location>, tx: &mut Tx) {
        self.switch_files();
        self.activate_tool(Tool::Files);
        if let Some(index) = self.files.find(&path) {
            if let Some(position) = location {
                self.files.tabs[index].goto(position);
            }
            self.select_editor(index, tx);
            return;
        }
        self.read_file(path, location, None);
    }

    fn read_file(
        &mut self,
        path: String,
        location: Option<Location>,
        reload: Option<(String, String)>,
    ) {
        self.release_files();
        let cwd = self.files.cwd.clone();
        self.files.error = None;
        if let Some(id) = self.command(json!({"action":"files",
            "request":{"type":"read","input":{"cwd":cwd,"relativePath":path}}
        })) {
            self.files.read = Some(Read {
                id,
                cwd,
                location,
                reload,
            });
        }
    }

    pub fn reload_file(&mut self) {
        let Some(tab) = self.files.editor_mut() else {
            return;
        };
        if tab.saving() {
            return;
        }
        if tab.dirty() {
            tab.confirm_close = false;
            tab.confirm_reload = true;
            return;
        }
        self.discard_and_reload();
    }

    pub fn discard_and_reload(&mut self) {
        let Some(tab) = self.files.editor_mut() else {
            return;
        };
        if tab.saving() {
            return;
        }
        tab.confirm_reload = false;
        let reload = (tab.id.clone(), tab.code.text.clone());
        let path = tab.path.clone();
        self.read_file(path, None, Some(reload));
    }

    pub fn save_file(&mut self, copy_path: Option<String>) {
        if self.files.read.is_some() || !self.workspace.writable {
            return;
        }
        let Some(tab) = self.files.editor() else {
            return;
        };
        let copy = copy_path.is_some();
        if tab.saving() || tab.truncated || (!copy && (!tab.dirty() || tab.readonly)) {
            return;
        }
        let text = tab.code.text.clone();
        let original = if copy { None } else { tab.original.as_deref() };
        let action = json!({"action":"files","request":{
            "type":"write","original":original,"input":{
                "cwd":tab.cwd,"relativePath": copy_path.as_ref().unwrap_or(&tab.path),"contents":text
            }
        }});
        if let Some(id) = self.command(action)
            && let Some(tab) = self.files.editor_mut()
        {
            tab.saving = Some(Saving { id, text, copy });
            tab.confirm_close = false;
            tab.confirm_reload = false;
            tab.error = None;
            self.files.mode = Mode::Edit;
        }
    }

    pub fn close_file(&mut self, tx: &mut Tx) {
        let Some(tab) = self.files.editor_mut() else {
            return;
        };
        if tab.saving() {
            return;
        }
        if tab.dirty() {
            tab.confirm_reload = false;
            tab.confirm_close = true;
            return;
        }
        self.discard_file(tx);
    }

    pub fn discard_file(&mut self, tx: &mut Tx) {
        if self.files.editor().is_some_and(Editor::saving) {
            return;
        }
        if let Some(index) = self.files.current {
            self.files.tabs.remove(index);
        }
        self.files.current = self
            .files
            .tabs
            .iter()
            .rposition(|tab| tab.cwd == self.files.cwd);
        self.show_files(
            if self.files.current.is_some() {
                Mode::Edit
            } else {
                Mode::Browse
            },
            tx,
        );
    }

    pub fn file_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let Reply { id, result, error } = reply;
        if self.export.pending == Some(id) {
            if let Some(Payload::Write { relative_path }) = result {
                self.plan_finished(id, None);
                self.open_file(relative_path, None, tx);
            } else {
                self.plan_finished(
                    id,
                    Some(error.unwrap_or_else(|| "Could not save the plan.".into())),
                );
            }
            return;
        }
        if let Some(tab) = self
            .files
            .tabs
            .iter_mut()
            .find(|t| t.saving.as_ref().is_some_and(|s| s.id == id))
        {
            let saved = tab.saving.take().unwrap();
            if let Some(Payload::Write { relative_path }) = result {
                tab.path = relative_path;
                tab.original = Some(saved.text);
                if saved.copy {
                    tab.readonly = false;
                }
                tab.confirm_close = false;
                tab.error = None;
            } else {
                tab.error = Some(error.unwrap_or_else(|| "Could not save the file.".into()));
            }
            return;
        }
        if let Some(read) = self.files.read.take_if(|r| r.id == id) {
            if read.cwd != self.files.cwd {
                return;
            }
            let Some(Payload::Read(file)) = result else {
                self.files.error = error;
                return;
            };
            let mut tab = Editor::new(read.cwd, file.relative_path, Some(file.contents));
            tab.truncated = file.truncated;
            tab.readonly = file.read_only || tab.truncated || tab.code.text.contains('\0');
            if let Some(position) = read.location {
                tab.goto(position);
            }
            let index = if let Some((key, before)) = read.reload {
                let Some(i) = self
                    .files
                    .tabs
                    .iter()
                    .position(|t| t.id == key && t.code.text == before)
                else {
                    return;
                };
                self.files.tabs[i] = tab;
                i
            } else {
                self.files.tabs.push(tab);
                self.files.tabs.len() - 1
            };
            self.select_editor(index, tx);
        } else if self.files.loading == Some(id) {
            self.files.loading = None;
            self.files.error = error;
            match result {
                Some(Payload::Entries {
                    mut entries,
                    truncated,
                }) => {
                    if self.files.mode == Mode::Browse {
                        entries.sort_by_cached_key(|entry| {
                            (entry.kind != "directory", entry.path.to_lowercase())
                        });
                    }
                    self.files.entries = entries;
                    self.files.truncated = truncated;
                }
                Some(Payload::Grep {
                    matches,
                    truncated,
                    regex_error,
                }) => {
                    self.files.hits = matches;
                    self.files.truncated = truncated;
                    self.files.error = regex_error;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn runtime() -> Runtime<State> {
        let mut state = State::default();
        state.target.project = "project".into();
        state.workspace = serde_json::from_value(json!({"projects":[{
            "id":"project","title":"Armada","workspaceRoot":"/work","pinned":false,"archived":false
        }],"threads":[]}))
        .unwrap();
        state.files.cwd = "/work".into();
        state.files.tabs.push(Editor::new(
            "/work".into(),
            "src/first.rs".into(),
            Some("old".into()),
        ));
        state.files.current = Some(0);
        state.files.mode = Mode::Edit;
        state.tools.active = Some(Tool::Files);
        Runtime::new(state, crate::ui::view, (960., 680.), Env::default())
    }

    #[test]
    fn jumps_use_utf16_columns_and_stop_at_the_requested_line() {
        let mut tab = Editor::new(
            "cwd".into(),
            "main.ts".into(),
            Some("first\n📦 ok\r\nend".into()),
        );
        let location = |column| Location {
            line: 2,
            column: Some(column),
        };
        tab.goto(Location {
            line: 2,
            column: None,
        });
        assert_eq!(tab.code.focus, "first\n".len());
        tab.goto(location(4));
        assert_eq!(&tab.code.text[tab.code.focus..], "ok\r\nend");
        tab.goto(location(2));
        assert_eq!(&tab.code.text[tab.code.focus..], "📦 ok\r\nend");
        tab.goto(location(64));
        assert_eq!(&tab.code.text[tab.code.focus..], "\r\nend");
    }

    #[test]
    fn save_reply_tracks_the_snapshot_even_after_editing_and_switching_tabs() {
        runtime().update(|s,tx|{
            let first=&mut s.files.tabs[0];
            first.code=TextEdit::new("first revision");
            first.saving=Some(Saving{id:7,text:first.code.text.clone(),copy:false});
            first.code.insert(" and second");
            s.files.tabs.push(Editor::new("/work".into(),"src/next.rs".into(),None));
            s.select_editor(1,tx);
            s.file_reply(serde_json::from_value(json!({"id":7,"result":{"kind":"write","data":{"relativePath":"src/first.rs"}}})).unwrap(),tx);
            assert_eq!(s.files.current,Some(1));
            assert!(s.files.tabs[0].dirty());
            assert_eq!(s.files.tabs[0].original.as_deref(),Some("first revision"));
            assert_eq!(s.files.tabs[0].code.text,"first revision and second");
            assert!(s.files.tabs[1].original.is_none());
        });
    }

    #[test]
    fn stale_reads_cannot_replace_an_edit_or_open_a_file_in_another_project() {
        runtime().update(|s, tx| {
            let first = &mut s.files.tabs[0];
            let reload = (first.id.clone(), first.code.text.clone());
            first.code.insert("modified");
            let local = first.code.text.clone();
            let reply = || {
                serde_json::from_value(json!({"id":8,"result":{"kind":"read","data":{
                "relativePath":"src/first.rs","contents":"external","truncated":false}}}))
                .unwrap()
            };
            s.files.read = Some(Read {
                id: 8,
                cwd: "/work".into(),
                location: None,
                reload: Some(reload),
            });
            s.file_reply(reply(), tx);
            assert_eq!(s.files.tabs[0].code.text, local);
            s.files.read = Some(Read {
                id: 8,
                cwd: "/work".into(),
                location: None,
                reload: None,
            });
            s.new_thread("other".into(), tx);
            s.file_reply(reply(), tx);
            assert_eq!(s.files.current, None);
            assert_eq!(s.files.tabs.len(), 1);
            assert_eq!(s.files.tabs[0].code.text, local);
        });
    }

    #[test]
    fn matching_paths_and_project_ids_keep_separate_edits_and_drafts_on_each_host() {
        runtime().update(|s, tx| {
            s.files.tabs[0].code = TextEdit::new("local edit");
            s.draft.input = TextEdit::new("local draft");
            let remote = Some("build".to_owned());
            s.enter_environment(remote.clone(), tx);
            s.new_thread("project".into(), tx);
            assert!(s.files.tabs.is_empty());
            assert!(s.draft.input.text.is_empty());
            assert!(
                s.editors()
                    .any(|(host, f)| host == "This computer" && f.dirty())
            );
            assert!(s.restart_blocker().is_some());
            s.files.tabs.push(Editor::new(
                "/work".into(),
                "src/first.rs".into(),
                Some("remote".into()),
            ));
            s.files.tabs[0].code = TextEdit::new("remote edit");
            s.draft.input = TextEdit::new("remote draft");
            s.enter_environment(None, tx);
            s.new_thread("project".into(), tx);
            assert_eq!(s.files.tabs[0].code.text, "local edit");
            assert_eq!(s.draft.input.text, "local draft");
            assert_eq!(s.editors().filter(|(_, f)| f.dirty()).count(), 2);
            s.files.tabs[0].code = TextEdit::new("old");
            assert!(!s.files.tabs[0].dirty());
            assert!(s.restart_blocker().is_some());
            s.files.tabs[0].code = TextEdit::new("local edit");
            s.connection_command(json!({"type":"forget","environmentId":"build"}));
            assert!(
                s.connections
                    .error
                    .as_deref()
                    .unwrap()
                    .contains("edited files")
            );
            s.enter_environment(remote, tx);
            s.new_thread("project".into(), tx);
            assert_eq!(s.files.tabs[0].code.text, "remote edit");
            assert_eq!(s.draft.input.text, "remote draft");
        });
    }

    #[test]
    fn repeat_close_shortcuts_never_confirm_discarding_unsaved_work() {
        runtime().update(|s, tx| {
            s.files.tabs[0].code.insert("modified");
            s.close_file(tx);
            s.close_file(tx);
            assert_eq!(s.files.tabs.len(), 1);
            assert!(s.files.tabs[0].confirm_close);
        });
    }

    #[test]
    fn malformed_requests_and_disconnects_do_not_leave_files_saving_forever() {
        runtime().update(|s, tx| {
            for event in [
                json!({"type":"result","id":9,"error":"Invalid path"}),
                json!({"type":"fatal","message":"Connection lost"}),
            ] {
                let first = &mut s.files.tabs[0];
                first.code.insert("more");
                first.saving = Some(Saving {
                    id: 9,
                    text: first.code.text.clone(),
                    copy: false,
                });
                s.receive(serde_json::from_value(event).unwrap(), tx);
                assert!(s.files.tabs[0].dirty());
                assert!(!s.files.tabs[0].saving());
            }
        });
    }
}
