mod find;
pub(crate) mod input;
pub mod links;
pub mod screen;

use crate::keybindings::Command;
use crate::state::{Panel, State};
use alacritty_terminal::term::TermMode;
use rune::{Drag, Key, KeyEvent, Phase, Tx, WheelEvent};
use screen::{Grid, Screen};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    #[default]
    Waiting,
    Denied,
    Read,
    Operate,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub terminal_id: String,
    pub thread_id: String,
    pub label: String,
    pub status: String,
    pub has_running_subprocess: bool,
}

#[derive(Default, Deserialize)]
pub struct Frame {
    pub id: u64,
    pub status: String,
    pub grid: Option<Grid>,
    pub pid: Option<u32>,
    pub error: Option<String>,
    #[serde(default)]
    pub reset: bool,
    #[serde(default)]
    pub data: String,
}

pub struct Pane {
    pub thread: String,
    pub id: String,
    pub screen: Screen,
    pub links: links::Links,
    pub find: find::Find,
    pub status: String,
    pub focused: bool,
    pub confirm_close: bool,
    pub paste: Option<String>,
    pub error: Option<String>,
    pid: Option<u32>,
    watch: Option<u64>,
    horizontal: f32,
    scroll_accumulator: f32,
}

#[derive(Clone, Default)]
struct Layout {
    ids: Vec<String>,
    active: usize,
    vertical: bool,
    hidden: bool,
}

#[derive(Default)]
pub struct Terminal {
    pub tabs: Vec<Tab>,
    pub panes: Vec<Pane>,
    pub active: usize,
    pub vertical: bool,
    pub maximized: bool,
    pub height: Option<f32>,
    layouts: HashMap<String, Layout>,
}

impl Terminal {
    pub fn pane(&self) -> Option<&Pane> {
        self.panes.get(self.active)
    }

    pub fn pane_mut(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(self.active)
    }

    pub fn focus(&self, tx: &mut Tx) {
        if let Some(pane) = self.pane() {
            tx.focus(pane.key(), false);
        }
    }

    pub fn suspend(&mut self) {
        self.remember(false);
        self.panes.clear();
        self.tabs.clear();
        self.maximized = false;
        self.active = 0;
    }
    fn remember(&mut self, hidden: bool) {
        if let Some(pane) = self.pane() {
            self.layouts.insert(
                pane.thread.clone(),
                Layout {
                    ids: self.panes.iter().map(|p| p.id.clone()).collect(),
                    active: self.active,
                    vertical: self.vertical,
                    hidden,
                },
            );
        }
    }
}

impl Pane {
    fn new(thread: String, id: String) -> Self {
        Self {
            id,
            thread,
            links: Default::default(),
            find: Default::default(),
            screen: Screen::new(Grid::new(80, 16)),
            status: "starting".into(),
            focused: false,
            confirm_close: false,
            pid: None,
            watch: None,
            horizontal: 0.,
            error: None,
            paste: None,
            scroll_accumulator: 0.,
        }
    }

    pub fn key(&self) -> String {
        format!("terminal-screen-{}", self.id)
    }
}

impl State {
    pub fn workspace_id(&self) -> &str {
        self.target.thread.as_deref().unwrap_or(&self.draft.id)
    }

    pub fn terminal_tabs(&self) -> impl Iterator<Item = &Tab> {
        self.terminal
            .tabs
            .iter()
            .filter(|tab| tab.thread_id == self.workspace_id())
    }

    pub fn attach_terminal(&mut self) {
        let Some(pane) = self.terminal.pane() else {
            return;
        };
        let Some((start, end, text)) = pane.screen.selected_output() else {
            self.error = Some("Select visible terminal output without hidden characters.".into());
            return;
        };
        if text.encode_utf16().take(64_001).count() > 64_000 {
            self.error = Some("Select up to 64,000 characters of terminal output.".into());
            return;
        }
        let name = self
            .terminal_tabs()
            .find(|tab| tab.terminal_id == pane.id)
            .map(|tab| tab.label.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(&pane.id);
        let request = json!({"kind":"terminal","terminalId":pane.id,"terminalLabel":name,
            "lineStart":start,"lineEnd":end,"text":text});
        self.request_reference(request);
    }

    pub fn validate_terminal(&mut self) {
        if self.workspace.terminal_access == Access::Denied {
            self.detach_terminal(true);
            self.terminal.tabs.clear();
        }
        if self.workspace.terminal_access != Access::Operate {
            for pane in &mut self.terminal.panes {
                pane.paste = None;
                pane.confirm_close = false;
            }
        }
    }

    pub fn toggle_terminal(&mut self, tx: &mut Tx) {
        self.panel = Panel::Closed;
        if self.terminal.pane().is_some() {
            self.hide_terminal(tx);
        } else if matches!(
            self.workspace.terminal_access,
            Access::Denied | Access::Waiting
        ) {
            self.error = Some(
                if self.workspace.terminal_access == Access::Waiting {
                    "Wait for the server to finish connecting."
                } else {
                    "This connection cannot read terminals."
                }
                .into(),
            );
        } else if self.workspace.terminal_access == Access::Read
            && self.terminal_tabs().next().is_none()
        {
            self.error = Some("This connection can only view existing terminals.".into());
        } else if !self.restore_terminal(true, tx) {
            let id = self
                .terminal_tabs()
                .next()
                .map(|tab| tab.terminal_id.clone())
                .unwrap_or_else(|| "term-1".into());
            self.open_terminal(id, tx);
        }
    }

    fn next_terminal_id(&self) -> String {
        (1..)
            .map(|i| format!("term-{i}"))
            .find(|id| {
                !self.terminal_tabs().any(|tab| tab.terminal_id == *id)
                    && !self.terminal.panes.iter().any(|pane| pane.id == *id)
            })
            .expect("an unused terminal number")
    }

    pub fn new_terminal(&mut self, tx: &mut Tx) {
        if self.workspace.terminal_access == Access::Operate {
            self.open_terminal(self.next_terminal_id(), tx);
        }
    }

    pub fn split_terminal(&mut self, vertical: bool, tx: &mut Tx) {
        if self.terminal.pane().is_none() || self.workspace.terminal_access != Access::Operate {
            return;
        }
        let id = self.next_terminal_id();
        self.terminal.vertical = vertical;
        self.terminal.active = self.terminal.panes.len();
        self.terminal
            .panes
            .push(Pane::new(self.workspace_id().to_owned(), id));
        self.terminal.focus(tx);
    }

    pub fn cycle_terminal(&mut self, next: bool, tx: &mut Tx) {
        let Some(current) = self.terminal.pane() else {
            return;
        };
        let tabs: Vec<_> = self
            .terminal_tabs()
            .map(|tab| tab.terminal_id.clone())
            .collect();
        let Some(index) = tabs.iter().position(|id| id == &current.id) else {
            return;
        };
        let to = if next {
            index + 1
        } else {
            index + tabs.len() - 1
        } % tabs.len();
        self.open_terminal(tabs[to].clone(), tx);
    }

    pub fn open_terminal(&mut self, id: String, tx: &mut Tx) {
        if self.project().is_none() || !self.live || self.thread().is_some_and(|t| t.archived) {
            return;
        }
        if self.workspace.terminal_access != Access::Operate
            && !(self.workspace.terminal_access == Access::Read
                && self.terminal_tabs().any(|tab| tab.terminal_id == id))
        {
            return;
        }
        let thread = self.workspace_id().to_string();
        if let Some(index) = self.terminal.panes.iter().position(|p| p.id == id) {
            self.terminal.active = index;
            if matches!(
                self.terminal.panes[index].status.as_str(),
                "exited" | "error"
            ) {
                let grid = self.terminal.panes[index].screen.viewport;
                self.replace_terminal(Pane::new(thread, id));
                if let Some(size) = grid {
                    self.measure_terminal(index, size);
                }
            }
        } else {
            self.replace_terminal(Pane::new(thread, id));
        }
        self.terminal.focus(tx);
    }

    fn replace_terminal(&mut self, pane: Pane) {
        if let Some(current) = self.terminal.pane_mut() {
            let old = std::mem::replace(current, pane);
            self.release(old.watch);
        } else {
            self.terminal.active = 0;
            self.terminal.panes.push(pane);
        }
    }

    fn terminal_request(&mut self, kind: &str, input: Value) -> Option<u64> {
        self.command(json!({"action":"terminal","request":{"type":kind,"input":input}}))
    }

    fn detach_terminal(&mut self, hidden: bool) {
        self.terminal.remember(hidden);
        for pane in std::mem::take(&mut self.terminal.panes) {
            self.release(pane.watch);
        }
        self.terminal.active = 0;
        self.terminal.maximized = false;
    }

    fn restore_terminal(&mut self, show: bool, tx: &mut Tx) -> bool {
        if self.project().is_none() || !self.live || self.thread().is_some_and(|t| t.archived) {
            return false;
        }
        if self.workspace.terminal_access != Access::Operate {
            return false;
        }
        let thread = self.workspace_id().to_string();
        let Some(layout) = self
            .terminal
            .layouts
            .get(&thread)
            .filter(|l| show || !l.hidden)
        else {
            return false;
        };
        self.terminal.active = layout.active;
        self.terminal.vertical = layout.vertical;
        self.terminal.panes = layout
            .ids
            .iter()
            .map(|id| Pane::new(thread.clone(), id.clone()))
            .collect();
        self.terminal.focus(tx);
        true
    }

    pub fn switch_terminal(&mut self, tx: &mut Tx) {
        if self
            .terminal
            .pane()
            .is_some_and(|p| p.thread == self.workspace_id())
        {
            return;
        }
        self.detach_terminal(false);
        self.restore_terminal(false, tx);
    }

    pub fn hide_terminal(&mut self, tx: &mut Tx) {
        self.detach_terminal(true);
        tx.focus("composer", false);
    }

    pub fn measure_terminal(&mut self, index: usize, size: Grid) {
        let Some(pane) = self.terminal.panes.get_mut(index) else {
            return;
        };
        if pane.screen.viewport == Some(size) {
            return;
        }
        let initial = pane.watch.is_none();
        pane.screen.viewport = Some(size);
        let mut input = json!({
            "threadId":pane.thread, "terminalId":pane.id, "cols":size.cols, "rows":size.rows
        });
        if !initial {
            if self.workspace.terminal_access == Access::Operate {
                self.terminal_request("resize", input);
            }
            return;
        }
        let Some(project) = self.project() else {
            return;
        };
        let worktree = self.thread().and_then(|t| t.worktree_path.as_ref());
        input["cwd"] = json!(worktree.unwrap_or(&project.workspace_root));
        input["worktreePath"] = json!(worktree);
        input["restartIfNotRunning"] = json!(true);
        if let Some(model) = self.model() {
            input["providerInstanceId"] = json!(model.instance_id);
        }
        let request = json!({"type":"attach","input":input,"projectRoot":project.workspace_root});
        self.terminal.panes[index].watch =
            self.command(json!({"action":"terminal","request":request}));
    }

    fn remove_terminal(&mut self, index: usize, tx: &mut Tx) {
        let pane = self.terminal.panes.remove(index);
        self.release(pane.watch);
        if self.terminal.panes.is_empty() {
            self.terminal.layouts.remove(&pane.thread);
            let next = self
                .terminal_tabs()
                .find(|tab| tab.terminal_id != pane.id)
                .map(|tab| tab.terminal_id.clone());
            if let Some(id) = next {
                self.open_terminal(id, tx);
            } else {
                self.hide_terminal(tx);
            }
        } else {
            if self.terminal.active > index || self.terminal.active == self.terminal.panes.len() {
                self.terminal.active -= 1;
            }
            self.terminal.focus(tx);
        }
    }

    pub fn terminal_output(&mut self, frame: Frame, tx: &mut Tx) {
        let Some(index) = self
            .terminal
            .panes
            .iter()
            .position(|p| p.watch == Some(frame.id))
        else {
            return;
        };
        if frame.status == "closed" {
            self.remove_terminal(index, tx);
            return;
        }
        let pane = &mut self.terminal.panes[index];
        if frame.reset || pane.pid != frame.pid {
            pane.links = Default::default();
            pane.paste = None;
            pane.confirm_close = false;
        }
        if pane.find.open
            && (frame.grid != Some(pane.screen.size) || !frame.data.is_empty() || frame.reset)
        {
            pane.find.stale = true;
        }
        pane.status = frame.status;
        pane.pid = frame.pid;
        pane.error = frame.error;
        for reply in pane.screen.update(frame.grid, &frame.data, frame.reset) {
            self.write_pane(index, reply, true);
        }
    }

    pub fn clear_terminal(&mut self) {
        if self.workspace.terminal_access == Access::Operate
            && let Some(pane) = self.terminal.pane()
        {
            self.terminal_request(
                "clear",
                json!({"threadId":pane.thread, "terminalId":pane.id}),
            );
        }
    }

    pub fn close_terminal(&mut self, tx: &mut Tx) {
        if self.workspace.terminal_access != Access::Operate {
            self.hide_terminal(tx);
            return;
        }
        let Some(pane) = self.terminal.pane() else {
            return;
        };
        if !pane.confirm_close
            && self
                .terminal_tabs()
                .any(|t| t.terminal_id == pane.id && t.has_running_subprocess)
        {
            self.terminal.pane_mut().unwrap().confirm_close = true;
            return;
        }
        if pane.status == "error" && !self.terminal_tabs().any(|t| t.terminal_id == pane.id) {
            self.remove_terminal(self.terminal.active, tx);
            return;
        }
        self.terminal_request(
            "close",
            json!({"threadId":pane.thread, "terminalId":pane.id}),
        );
    }

    fn write_terminal(&mut self, data: String, reply: bool) {
        self.write_pane(self.terminal.active, data, reply);
    }

    fn write_pane(&mut self, index: usize, data: String, reply: bool) {
        let Some(pane) = self.terminal.panes.get_mut(index) else {
            return;
        };
        if self.workspace.terminal_access != Access::Operate
            || pane.status != "running"
            || data.is_empty()
            || !self.live
        {
            return;
        }
        if !reply {
            pane.screen.scroll_to_bottom();
        }
        let mut input = json!({"threadId":pane.thread,"terminalId":pane.id,"data":data});
        if let Some(pid) = pane.pid {
            input["expectedPid"] = json!(pid);
        }
        if reply {
            input["reply"] = json!(true);
        }
        self.terminal_request("write", input);
    }

    pub fn paste_terminal(&mut self, data: &str) {
        if self.workspace.terminal_access != Access::Operate {
            return;
        }
        let Some(pane) = self.terminal.pane_mut() else {
            return;
        };
        if data.is_empty() {
            return;
        }
        let prepared = input::paste(data, pane.screen.mode(TermMode::BRACKETED_PASTE));
        if data.contains(['\r', '\n']) {
            pane.paste = Some(prepared);
        } else {
            self.write_terminal(prepared, false);
        }
    }

    pub fn confirm_paste(&mut self, tx: &mut Tx) {
        if let Some(data) = self.terminal.pane_mut().and_then(|p| p.paste.take()) {
            self.write_terminal(data, false);
        }
        self.terminal.focus(tx);
    }

    pub fn terminal_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if crate::shell::zoom_key(key).is_some() || crate::shell::fullscreen(key) {
            return false;
        }
        match self.bound_command(key, tx) {
            // A focused terminal owns Ctrl chords, such as tmux's Ctrl+B prefix; Cmd never reaches it.
            Some(Command::Sidebar) if key.mods.ctrl => {}
            Some(
                command @ (Command::Terminal
                | Command::TerminalNew
                | Command::TerminalClose
                | Command::TerminalSplit
                | Command::TerminalSplitDown
                | Command::TerminalPrevious
                | Command::TerminalNext),
            ) => return self.run_command(command, tx),
            Some(_) => return false,
            None => {}
        }
        let Some(pane) = self.terminal.pane_mut() else {
            return false;
        };
        if key.is_command('q') && !key.mods.ctrl {
            return false;
        }
        if key.key == Key::Escape && (pane.links.url.is_some() || pane.links.error.is_some()) {
            self.dismiss_terminal_link(tx);
            return true;
        }
        if pane.paste.is_some() || pane.confirm_close {
            if key.key == Key::Escape {
                pane.paste = None;
                pane.confirm_close = false;
            }
            return true;
        }
        if key.is_command('i') && key.mods.shift && pane.screen.term.selection.is_some() {
            self.attach_terminal();
            return true;
        }
        if find::shortcut(key, 'f') {
            self.show_terminal_find(tx);
            return true;
        }
        if pane.find.open && (key.key == Key::Escape || key.is_command('g')) {
            return self.terminal_find_key(key, tx);
        }
        if find::shortcut(key, 'a') {
            pane.screen.select_all();
            return true;
        }
        if key.is_command('c')
            && (key.mods.shift || key.mods.logo || pane.screen.term.selection.is_some())
            && pane
                .screen
                .term
                .selection
                .as_ref()
                .is_some_and(|selection| !selection.is_empty())
        {
            if let Some((_, _, text)) = pane.screen.selected_output() {
                tx.copy(text);
            } else {
                self.error =
                    Some("Select visible terminal output without hidden characters.".into());
            }
            pane.screen.term.selection = None;
        } else if key.is_command('v') || (key.key == Key::Insert && key.mods.shift) {
            if self.workspace.terminal_access != Access::Operate {
                return true;
            }
            let watch = pane.watch;
            tx.read_clipboard(move |s: &mut State, data, _| {
                if s.terminal.pane().is_some_and(|p| p.watch == watch) {
                    s.paste_terminal(data.text());
                }
            });
        } else if key.is_command('k') && key.mods.logo {
            self.clear_terminal();
        } else if key.mods.shift && matches!(key.key, Key::PageUp | Key::PageDown) {
            let rows = pane.screen.view().rows as i32;
            pane.screen
                .scroll(if key.key == Key::PageUp { rows } else { -rows });
        } else if let Some(bytes) = input::encode(key, pane.screen.mode(TermMode::APP_CURSOR)) {
            self.write_terminal(bytes, false);
        } else {
            return false;
        }
        true
    }

    pub fn terminal_focus(&mut self, index: usize, focused: bool) {
        if let Some(pane) = self.terminal.panes.get_mut(index) {
            if focused {
                self.terminal.active = index;
            }
            pane.focused = focused;
            if pane.screen.mode(TermMode::FOCUS_IN_OUT) {
                self.write_pane(
                    index,
                    if focused { "\x1b[I" } else { "\x1b[O" }.into(),
                    true,
                );
            }
        }
    }

    pub fn terminal_drag(
        &mut self,
        index: usize,
        drag: &Drag,
        tx: &mut Tx,
        width: f32,
        height: f32,
    ) {
        let start = drag.phase == Phase::Down;
        let Some(pane) = self.terminal.panes.get_mut(index) else {
            return;
        };
        if start {
            self.terminal.active = index;
            tx.focus(pane.key(), false);
        }
        let x = drag.x / width;
        let row = (drag.y / height) as usize;
        if pane.link_gesture(drag, tx, x, row) {
            if drag.phase == Phase::Up {
                self.request_terminal_link(index);
            }
            return;
        }
        if self.workspace.terminal_access == Access::Operate
            && pane.screen.mode(TermMode::MOUSE_MODE)
            && pane.screen.mode(TermMode::SGR_MOUSE)
            && !tx.mods().shift
        {
            if drag.phase == Phase::Move
                && !pane
                    .screen
                    .mode(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
            {
                return;
            }
            let code = if drag.phase == Phase::Move { 32 } else { 0 };
            let suffix = if drag.phase == Phase::Up { 'm' } else { 'M' };
            self.write_pane(
                index,
                format!("\x1b[<{code};{};{}{suffix}", x as usize + 1, row + 1),
                false,
            );
        } else {
            pane.screen.select(x, row, drag.clicks, start);
        }
    }

    pub fn terminal_wheel(
        &mut self,
        index: usize,
        event: WheelEvent,
        width: f32,
        height: f32,
    ) -> bool {
        let Some(pane) = self.terminal.panes.get_mut(index) else {
            return false;
        };
        if pane.screen.view().cols < pane.screen.size.cols && (event.dx != 0. || event.mods.shift) {
            pane.horizontal += if event.dx != 0. { event.dx } else { event.dy } / width;
            let columns = (pane.horizontal as i32).clamp(-100, 100);
            pane.horizontal -= columns as f32;
            pane.screen.pan(columns);
            return true;
        }
        pane.scroll_accumulator += event.dy / height;
        let lines = (pane.scroll_accumulator as i32).clamp(-50, 50);
        if lines == 0 {
            return true;
        }
        pane.scroll_accumulator -= lines as f32;
        if self.workspace.terminal_access == Access::Operate
            && pane.screen.mode(TermMode::MOUSE_MODE)
            && pane.screen.mode(TermMode::SGR_MOUSE)
            && !event.mods.shift
        {
            let x = (event.x / width) as usize + 1;
            let y = (event.y / height) as usize + 1;
            let code = if lines > 0 { 64 } else { 65 };
            self.write_pane(
                index,
                format!("\x1b[<{code};{x};{y}M").repeat(lines.unsigned_abs() as usize),
                false,
            );
        } else if self.workspace.terminal_access == Access::Operate
            && pane.screen.mode(TermMode::ALT_SCREEN)
            && !event.mods.shift
        {
            self.write_pane(
                index,
                if lines > 0 { "\x1bOA" } else { "\x1bOB" }.repeat(lines.unsigned_abs() as usize),
                false,
            );
        } else {
            pane.screen.scroll(lines);
        }
        true
    }
}
