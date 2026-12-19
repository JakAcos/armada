pub mod frames;
mod input;
pub mod markup;
pub mod protocol;
#[cfg(test)]
mod tests;
mod transfers;

use crate::state::{State, Tool};
use protocol::{Chooser, Control, Download, Menu, Reply, Server, Tab, Tabs, Update};
use rune::{Pixels, TextEdit, Tx, WakeKey};
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub enum Sheet {
    #[default]
    None,
    Options,
    Servers,
    Upload,
    Save(u64),
    Clear(&'static str),
}

#[derive(Default)]
pub struct View {
    pub watch: Option<u64>,
    pub connected: bool,
    pub control: Option<Control>,
    pub viewport: [u32; 2],
    pub image: Option<Pixels>,
    pub setup: Option<String>,
    pub fault: Option<String>,
    pub menu: Option<Menu>,
    pub chooser: Option<Chooser>,
    pub downloads: Vec<Download>,
    pub prompt: TextEdit,
    pub password: TextEdit,
    pub pointer: Option<(f32, f32, bool)>,
    pub dragging: bool,
    copy_until: Option<f64>,
    pointer_until: Option<f64>,
    last_resize: Option<[u32; 2]>,
    refresh_at: Option<f64>,
}

impl View {
    pub fn stale_frame(&self) -> bool {
        let Some(image) = self.image.as_ref() else {
            return false;
        };
        let (w, h) = image.size();
        let [vw, vh] = self.viewport.map(u64::from);
        // Chromium rounds downscaled JPEG dimensions independently.
        (u64::from(w) * vh).abs_diff(u64::from(h) * vw) > 2 * (vw + vh)
    }

    pub fn owned(&self) -> bool {
        self.connected
            && self
                .control
                .as_ref()
                .is_some_and(|c| c.can_operate && c.controller == "you")
    }
}

#[derive(Default)]
pub struct Browser {
    pub available: bool,
    pub loaded: bool,
    pub allowed: bool,
    pub tabs: Vec<Tab>,
    pub active: Option<String>,
    pub address: TextEdit,
    pub editing: bool,
    pub sheet: Sheet,
    pub field: TextEdit,
    pub view: View,
    screenshot: Option<rune::Image>,
    pub servers: Vec<Server>,
    pub error: Option<String>,
    pub last_closed: Option<String>,
    pub size: [u32; 2],
    server_watch: Option<u64>,
    pending: HashSet<u64>,
    blank: bool,
    retries: u8,
    inspection_id: u64,
}

impl Browser {
    pub fn tab(&self) -> Option<&Tab> {
        let active = self.active.as_ref()?;
        self.tabs.iter().find(|t| t.tab_id == *active)
    }
    pub fn sync_address(&mut self) {
        if !self.editing {
            let url = self
                .tab()
                .map(|tab| tab.nav_status.url.as_str())
                .unwrap_or("");
            if url != self.address.text {
                self.address = TextEdit::new(url);
            }
        }
    }
    fn forget_input(&mut self) {
        let v = &mut self.view;
        v.copy_until = None;
        v.dragging = false;
        v.last_resize = None;
        v.menu = None;
        v.chooser = None;
        v.prompt = TextEdit::new("");
        v.password = TextEdit::new("").secure();
        if self.sheet == Sheet::Upload {
            self.sheet = Sheet::None;
            self.field.clear();
        }
    }

    pub fn tick(&mut self, now: f64, tx: &mut Tx) -> bool {
        if let Some(image) = self
            .screenshot
            .take_if(|i| i.is_ready() || i.error().is_some())
        {
            tx.copy_image_then(&image, |s: &mut State, result, _| {
                if result.is_err() {
                    s.browser.error = Some("Could not copy the screenshot.".into());
                }
            });
            return true;
        }
        if self.view.pointer_until.is_some_and(|t| t <= now) {
            self.view.pointer = None;
            self.view.pointer_until = None;
            return true;
        }
        false
    }
    pub fn failed(&mut self, id: u64, message: &str) {
        if self.pending.remove(&id) || self.server_watch == Some(id) {
            self.error = Some(message.into());
        } else if self.view.watch == Some(id) {
            self.view = View {
                fault: Some(message.into()),
                ..Default::default()
            };
        }
    }
}

impl State {
    pub fn refresh_resized_view(&mut self, now: f64) -> bool {
        let view = &mut self.browser.view;
        let Some(watch) = view.watch else {
            return false;
        };
        if view.refresh_at.take_if(|at| *at <= now).is_none()
            || self.markup.is_some()
            || !view.connected
            || view.dragging
            || !view.stale_frame()
        {
            return false;
        }
        // A static page can keep the old screencast frame after resize. Resume requests a fresh still.
        for paused in [true, false] {
            self.browser_command(json!({"type":"pause","watchId":watch,"paused":paused}));
        }
        true
    }

    pub fn copy_browser_image(&mut self, _tx: &mut Tx) {
        if let (Some(transport), Some(frame)) = (&self.transport, &self.browser.view.image)
            && let Some((w, h, rgba)) = frame.to_rgba()
        {
            self.browser.screenshot = Some(transport.images.rgba(w, h, rgba));
            self.browser_sheet(Sheet::None);
        }
    }

    fn browser_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"browser","request":request}))
    }

    fn browser_action(&mut self, request: Value) {
        if let Some(id) = self.browser_command(request) {
            self.browser.pending.insert(id);
            self.browser.error = None;
        }
    }

    pub fn browser_input(&mut self, input: Value) {
        let Some(id) = self.browser.view.watch else {
            return;
        };
        if !self.browser.view.owned() && input["type"] != "takeControl" {
            return;
        }
        if input["type"] == "selectMenu"
            && self
                .browser
                .view
                .menu
                .take_if(|menu| input["id"] == menu.id)
                .is_none()
        {
            return;
        }
        self.browser_command(json!({"type":"input","watchId":id,"input":input}));
    }

    pub fn browser_sheet(&mut self, sheet: Sheet) {
        let watch = self.browser.server_watch.take();
        self.release(watch);
        self.browser.servers.clear();
        self.browser.sheet = sheet;
        self.browser.field.clear();
        self.browser.error = None;
        if sheet == Sheet::Servers {
            self.browser.server_watch = self.browser_command(json!({"type":"servers"}));
        }
    }

    pub fn release_browser(&mut self) {
        let watch = self.browser.view.watch;
        self.release(watch);
        self.browser.view = View::default();
        self.browser.editing = false;
        self.browser_sheet(Sheet::None);
    }

    pub fn switch_browser(&mut self) {
        self.release_browser();
        self.browser = Default::default();
        if self.tools.active == Some(Tool::Browser) && self.target.thread.is_none() {
            self.tools.active = None;
        }
    }

    pub fn toggle_browser(&mut self, tx: &mut Tx) {
        if self.tools.active == Some(Tool::Browser) {
            self.hide_tools(tx)
        } else {
            self.show_browser(tx)
        }
    }

    pub fn show_browser(&mut self, tx: &mut Tx) {
        if self.target.thread.is_none() {
            return;
        }
        self.activate_tool(Tool::Browser);
        self.start_browser_view();
        if self.browser.active.is_none() {
            self.focus_address(tx)
        }
    }

    pub fn focus_address(&mut self, tx: &mut Tx) {
        self.browser.editing = true;
        self.browser
            .address
            .set_selection(0, self.browser.address.text.len());
        tx.focus("browser-address", false);
    }

    pub fn browser_blank(&mut self, tx: &mut Tx) {
        self.release_browser();
        self.browser.active = None;
        self.browser.blank = true;
        self.browser.address.clear();
        self.focus_address(tx);
    }

    pub fn choose_tab(&mut self, id: String) {
        if self.browser.active.as_ref() != Some(&id) {
            self.release_browser();
            self.browser.active = Some(id);
            self.browser.blank = false;
            self.browser.retries = 0;
            self.browser.sync_address();
        }
        self.start_browser_view();
    }

    pub fn browser_tabs(&mut self, update: Tabs, tx: &mut Tx) {
        if self.target.thread.as_ref() != Some(&update.thread_id) {
            return;
        }
        let b = &mut self.browser;
        b.available = update.available;
        b.allowed = update.allowed;
        if !update.available {
            self.release_browser();
            self.browser = Default::default();
            return;
        }
        let reveal = update
            .tabs
            .iter()
            .rev()
            .find(|tab| {
                let previous = b.tabs.iter().find(|old| old.tab_id == tab.tab_id);
                if !b.loaded {
                    return false;
                }
                if let Some(request) = &tab.reveal_request {
                    return (request.force || tab.reveal != Some(false))
                        && previous
                            .and_then(|t| t.reveal_request.as_ref())
                            .is_none_or(|old| old.id != request.id);
                }
                previous.is_none() && tab.reveal == Some(true)
            })
            .map(|t| t.tab_id.clone());
        let old = b
            .tab()
            .map(|tab| (tab.opener_tab_id.clone(), tab.nav_status.url.clone()));
        let fallback = b
            .tabs
            .iter()
            .position(|tab| Some(&tab.tab_id) == b.active.as_ref())
            .unwrap_or(0);
        b.tabs = update.tabs;
        b.loaded = update.loaded;
        if let Some(id) = reveal {
            self.choose_tab(id);
            if self.tools.active != Some(Tool::Browser) && self.panel == crate::state::Panel::Closed
            {
                self.show_browser(tx);
            }
            return;
        }
        if b.tab().is_none() && !b.blank {
            let mut next = None;
            if let Some((opener, url)) = old {
                if !url.is_empty() {
                    b.last_closed = Some(url)
                }
                next = opener.filter(|id| b.tabs.iter().any(|tab| &tab.tab_id == id));
            }
            let next = next.or_else(|| {
                b.tabs
                    .get(fallback)
                    .or_else(|| b.tabs.last())
                    .map(|tab| tab.tab_id.clone())
            });
            if let Some(id) = next {
                self.choose_tab(id);
            } else if self.browser.active.is_some() {
                self.release_browser();
                self.browser.active = None;
                self.browser.address.clear();
            }
            return;
        }
        b.sync_address();
        self.start_browser_view();
        self.sync_browser_size();
    }

    fn start_browser_view(&mut self) {
        let b = &self.browser;
        if self.tools.active != Some(Tool::Browser)
            || b.view.watch.is_some()
            || b.view.fault.is_some()
            || b.size.contains(&0)
        {
            return;
        }
        let Some(tab) = b.tab() else { return };
        let request = json!({"type":"attach","threadId":self.target.thread,"tabId":tab.tab_id,"width":b.size[0],"height":b.size[1]});
        self.browser.view.watch = self.browser_command(request);
    }
    pub fn retry_browser(&mut self) {
        self.release_browser();
        self.start_browser_view();
    }

    pub fn size_browser(&mut self, [_, _, w, h]: [f32; 4]) {
        if w < 1. || h < 1. {
            return;
        }
        let size = [
            w.round().clamp(1., 3840.) as u32,
            h.round().clamp(1., 2160.) as u32,
        ];
        if self.browser.size == size {
            return;
        }
        self.browser.size = size;
        if let Some(watch) = self.browser.view.watch {
            self.browser_command(
                json!({"type":"view","watchId":watch,"width":size[0],"height":size[1]}),
            );
            self.sync_browser_size();
        } else {
            self.start_browser_view();
        }
    }
    fn sync_browser_size(&mut self) {
        let b = &self.browser;
        let fill = b
            .tab()
            .is_some_and(|t| t.viewport.as_ref().is_none_or(|v| v.width.is_none()));
        if !b.view.owned() || !fill {
            self.browser.view.last_resize = None;
        } else if b.view.last_resize != Some(b.size) && !b.size.contains(&0) {
            let [width, height] = b.size;
            self.browser.view.last_resize = Some([width, height]);
            self.browser_input(json!({"type":"resize","width":width,"height":height}));
        }
    }

    fn incoming_request(&self, location: &str, file: bool) -> Value {
        if file {
            json!({"type":"openFile","threadId":self.target.thread,"path":location,"cwd":self.workspace_cwd()})
        } else {
            json!({"type":"open","input":{"threadId":self.target.thread,"url":location}})
        }
    }

    pub fn preview_incoming(&mut self, location: &str, file: bool, tx: &mut Tx) {
        if self.target.thread.is_none() || (file && !self.local()) {
            return;
        }
        self.show_browser(tx);
        let request = self.incoming_request(location, file);
        self.browser_action(request);
    }

    pub fn open_browser_url(&mut self, url: &str) {
        if !self.browser.allowed || url.trim().is_empty() {
            return;
        }
        self.browser_sheet(Sheet::None);
        self.browser_action(
            json!({"type":"open","input":{"threadId":self.target.thread,"url":url}}),
        );
    }

    pub fn navigate_browser(&mut self, tx: &mut Tx) {
        let url = self.browser.address.text.trim().to_owned();
        if url.is_empty() {
            return;
        }
        if self.browser.active.is_none() {
            self.open_browser_url(&url);
        } else if self.browser.view.owned() {
            self.browser.error = None;
            self.browser_action(json!({"type":"input","watchId":self.browser.view.watch,"input":{"type":"navigate","url":url}}));
        } else {
            self.browser.error = Some("Take control to navigate this tab.".into());
        }
        self.browser.editing = false;
        self.browser.sync_address();
        tx.focus("browser-page", false);
    }

    pub fn close_browser_tab(&mut self, id: &str) {
        self.browser_action(
            json!({"type":"close","input":{"threadId":self.target.thread,"tabId":id}}),
        );
    }

    pub fn adjust_browser(&mut self, mut input: Value) {
        let Some(tab) = self.browser.tab() else {
            return;
        };
        input["threadId"] = json!(self.target.thread);
        input["tabId"] = json!(tab.tab_id);
        self.browser_sheet(Sheet::None);
        self.browser_action(json!({"type":"adjust","input":input}));
    }

    pub fn browser_frame(&mut self, id: u64, sequence: u64, pixels: Option<Pixels>) {
        if self.browser.view.watch != Some(id) {
            return;
        }
        self.browser.retries = 0;
        if let Some(image) = pixels {
            self.browser.view.image = Some(image);
            self.browser.view.fault = None;
        } else {
            self.browser.view.fault = Some("Unable to decode the browser frame.".into());
        }
        self.browser_command(json!({"type":"painted","watchId":id,"sequence":sequence}));
    }

    pub fn browser_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let id = reply.id;
        let b = &mut self.browser;
        let current = b.view.watch == Some(id);
        if !(current || b.server_watch == Some(id) || b.pending.remove(&id)) {
            return;
        }
        let v = &mut b.view;
        match reply.event {
            Update::Opened { tab } => {
                let id = tab.tab_id.clone();
                if b.tabs.iter().all(|t| t.tab_id != id) {
                    b.tabs.push(*tab)
                }
                self.choose_tab(id);
            }
            Update::Closed { tab_id } => {
                if b.active.as_ref() == Some(&tab_id) {
                    self.release_browser()
                }
            }
            Update::Updated => {}
            Update::Inspection { request_id, target } => self.inspected(id, request_id, target),
            Update::Connected { connected } => {
                v.connected = connected;
                if !connected {
                    v.control = None;
                    b.forget_input();
                }
            }
            Update::Viewport { width, height } => {
                if v.viewport != [width, height] {
                    v.viewport = [width, height];
                    let at = tx.clock() + 0.45;
                    v.refresh_at = Some(at);
                    tx.wake_at_key(WakeKey::new(9), at);
                }
            }
            Update::Control(control) => {
                let old = v.control.as_ref().and_then(|c| c.dialog.as_ref());
                let new = control.dialog.as_ref();
                let key = |d: &protocol::Dialog| (d.dialog_id.clone(), d.auth_challenge_id.clone());
                if old.map(key) != new.map(key) && control.controller == "you" {
                    v.prompt = TextEdit::new(new.map_or("", |d| d.default_value.as_str()));
                    v.password = TextEdit::new("").secure();
                }
                v.control = Some(control);
                if v.owned() {
                    v.pointer = None;
                } else {
                    b.forget_input();
                }
                self.sync_browser_size();
            }
            Update::Unauthorized => {
                if b.retries < 2 {
                    b.retries += 1;
                    self.retry_browser();
                } else {
                    v.fault =
                        Some("The server refused browser access. Reconnect and try again.".into());
                }
            }
            Update::Gone => v.fault = Some("This tab is no longer on the server.".into()),
            Update::Setup { command } => {
                v.setup = Some(command);
                v.fault = Some(
                  "This environment needs browser setup. Review the command before running it on the host.".into(),
              );
            }
            Update::Error { message } => {
                if current {
                    v.fault = Some(message)
                } else {
                    if b.tab().is_some() {
                        b.sync_address();
                    }
                    b.error = Some(message)
                }
            }
            Update::Servers { servers } => b.servers = servers,
            Update::Popup { tab_id } => self.choose_tab(tab_id),
            Update::Select { menu } => v.menu = menu,
            Update::Chooser { chooser } => {
                v.chooser = chooser;
                if b.sheet == Sheet::Upload {
                    b.sheet = Sheet::None;
                    b.field.clear();
                }
            }
            Update::Download(file) => {
                if v.downloads.len() >= 10 {
                    v.downloads.remove(0);
                }
                v.downloads.push(file);
            }
            Update::Uploaded => b.sheet = Sheet::None,
            Update::Saved { download_id } => {
                v.downloads.retain(|d| d.download_id != download_id);
                b.sheet = Sheet::None;
            }
            Update::Pointer { x, y, phase } => {
                let end = tx.clock() + 1.4;
                v.pointer = Some((x, y, phase == "click"));
                v.pointer_until = Some(end);
                tx.wake_at_key(WakeKey::new(4), end);
            }
            Update::Clipboard { text } => {
                if v.owned() && v.copy_until.take().is_some_and(|until| tx.clock() <= until) {
                    tx.copy(text);
                }
            }
        }
    }
}
