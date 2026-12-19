pub mod draw;

use super::Browser;
use crate::attachments::ATTACHMENT_LIMIT;
use crate::context::Record;
use crate::state::{Panel, State};
use rune::{Drag, Phase, Pixels, TextEdit, Tx, WakeKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

type Point = [f32; 2];
const MAX_MARKS: usize = 50;
const MAX_POINTS: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Element,
    Region,
    Pen,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
#[derive(Deserialize, Serialize, Clone)]
pub struct Size {
    width: u32,
    height: u32,
}
#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub tag_name: String,
    pub selector: String,
    pub html_preview: String,
    pub styles: String,
    url: String,
    rect: Rect,
    viewport: Size,
}

#[derive(Clone)]
pub struct Mark {
    pub mode: Mode,
    pub points: Vec<Point>,
    pub element: Option<Box<Element>>,
}

#[derive(Clone, Copy)]
pub struct Fit {
    pub origin: Point,
    pub scale: f32,
}
impl Fit {
    pub fn project(&self, [x, y]: Point) -> Point {
        [
            x * self.scale + self.origin[0],
            y * self.scale + self.origin[1],
        ]
    }
    fn local(&self, [x, y]: Point) -> Point {
        [
            (x - self.origin[0]) / self.scale,
            (y - self.origin[1]) / self.scale,
        ]
    }
}

pub struct Markup {
    pub frame: Pixels,
    pub url: String,
    pub title: String,
    pub mode: Mode,
    pub comment: TextEdit,
    pub marks: Vec<Mark>,
    redo: Vec<Mark>,
    pub active: Option<Mark>,
    pub include: bool,
    pub details: bool,
    pub error: Option<String>,
    pub canvas: [f32; 2],
    pub watch: u64,
    tab: String,
    draft: String,
    viewport: [u32; 2],
    picking: Option<(u64, f64)>,
    staging: Option<Uuid>,
    pub(crate) staged: Option<draw::Staged>,
}

fn clean_url(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    url.set_fragment(None);
    url.set_query(None);
    if url.path().starts_with("/api/") {
        url.set_path("/");
    }
    Some(url.into())
}
impl Markup {
    pub fn fit(&self) -> Option<Fit> {
        let [w, h] = self.canvas;
        let (iw, ih) = self.frame.size();
        let (iw, ih) = (iw as f32, ih as f32);
        if w * h * iw * ih <= 0. {
            return None;
        }
        let scale = (w / iw).min(h / ih);
        Some(Fit {
            origin: [(w - iw * scale) / 2., (h - ih * scale) / 2.],
            scale,
        })
    }
    pub fn cropping(&self) -> draw::Crop {
        draw::bounds(&self.marks, self.frame.size())
    }
    pub fn focused(&self) -> Option<&Element> {
        self.marks
            .iter()
            .rev()
            .find_map(|mark| mark.element.as_deref())
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn picking(&self) -> bool {
        self.picking.is_some()
    }
    pub fn staging(&self) -> bool {
        self.staging.is_some()
    }
    pub fn expire(&mut self, now: f64) -> bool {
        if self.picking.take_if(|(_, end)| *end <= now).is_none() {
            return false;
        }
        self.error = Some("No element details from this server. Try marking a region.".into());
        true
    }
    pub fn undo(&mut self) {
        if let Some(mark) = self.marks.pop() {
            self.redo.push(mark);
        }
        if self.focused().is_none() {
            self.details = false;
        }
    }
    pub fn redo(&mut self) {
        if let Some(mark) = self.redo.pop() {
            self.marks.push(mark);
        }
    }
    fn push(&mut self, mark: Mark) {
        self.redo.clear();
        self.error = None;
        self.marks.push(mark);
    }
    fn matches(&self, b: &Browser) -> bool {
        b.view.watch == Some(self.watch)
            && b.active.as_ref() == Some(&self.tab)
            && b.view.viewport == self.viewport
            && b.tab()
                .and_then(|tab| clean_url(&tab.nav_status.url))
                .as_ref()
                == Some(&self.url)
    }

    fn choose(&mut self, id: u64, picked: Option<Box<Element>>) {
        if self
            .picking
            .take_if(|(pending, _)| *pending == id)
            .is_none()
        {
            return;
        }
        let Some(element) = picked else {
            self.error = Some("No inspectable element here. Mark a region instead.".into());
            return;
        };
        let Size { width, height } = element.viewport;
        if element.url != self.url || [width, height] != self.viewport || width == 0 || height == 0
        {
            self.error = Some("The page moved. Reopen the annotation tool.".into());
            return;
        }
        let (w, h) = self.frame.size();
        let scale = |x: f32, y: f32| {
            [
                (x / width as f32).clamp(0., 1.) * w as f32,
                (y / height as f32).clamp(0., 1.) * h as f32,
            ]
        };
        let Rect {
            x,
            y,
            width,
            height,
        } = element.rect;
        let points = vec![scale(x, y), scale(x + width, y + height)];
        if points[0][0] >= points[1][0] || points[0][1] >= points[1][1] {
            self.error = Some("The element is out of view.".into());
            return;
        }
        self.push(Mark {
            mode: Mode::Element,
            points,
            element: Some(element),
        });
    }

    fn drag(&mut self, drag: &Drag) -> Option<Point> {
        if self.staging() || self.picking() {
            return None;
        }
        let fit = self.fit()?;
        let (w, h) = self.frame.size();
        let [x, y] = fit.local([drag.x, drag.y]);
        let p = [x.clamp(0., w as f32 - 1.), y.clamp(0., h as f32 - 1.)];
        match drag.phase {
            Phase::Down => {
                if x < 0. || y < 0. || x >= w as f32 || y >= h as f32 {
                    return None;
                }
                if self.marks.len() >= MAX_MARKS {
                    self.error = Some("Remove a mark before adding another.".into());
                    return None;
                }
                self.error = None;
                if self.mode == Mode::Element {
                    return Some([
                        x / w as f32 * self.viewport[0] as f32,
                        y / h as f32 * self.viewport[1] as f32,
                    ]);
                }
                self.active = Some(Mark {
                    mode: self.mode,
                    points: vec![p],
                    element: None,
                });
            }
            Phase::Move | Phase::Up => {
                let mark = self.active.as_mut()?;
                if mark.mode == Mode::Region {
                    mark.points.truncate(1);
                    mark.points.push(p);
                } else if mark.points.len() < MAX_POINTS
                    && mark
                        .points
                        .last()
                        .is_some_and(|[a, b]| (p[0] - a).abs() + (p[1] - b).abs() >= 1.)
                {
                    mark.points.push(p);
                }
                if drag.phase == Phase::Up {
                    let mark = self.active.take()?;
                    if mark.mode == Mode::Region
                        && ((mark.points[0][0] - p[0]).abs() < 2.
                            || (mark.points[0][1] - p[1]).abs() < 2.)
                    {
                        self.error = Some("Drag across the region to include.".into());
                    } else {
                        self.push(mark);
                    }
                }
            }
        }
        None
    }

    pub fn request(&self) -> Value {
        let count = |mode| self.marks.iter().filter(|mark| mark.mode == mode).count();
        let image = self
            .staged
            .as_ref()
            .map(|staged| json!({"id":staged.file.id,"sizeBytes":staged.bytes}));
        json!({"kind":"page","pageUrl":self.url,"pageTitle":self.title,"comment":self.comment.text,
          "regions":count(Mode::Region),"strokes":count(Mode::Pen),
          "elements":self.marks.iter().filter_map(|mark|mark.element.as_ref()).collect::<Vec<_>>(),
          "screenshot":image})
    }
}
impl State {
    pub fn open_markup(&mut self, tx: &mut Tx) {
        if self.panel != Panel::Closed
            || !self.can_attach()
            || self.sending()
            || self.references.busy()
        {
            return;
        }
        let b = &self.browser;
        let (Some(tab), Some(watch), Some(frame)) = (b.tab(), b.view.watch, b.view.image.clone())
        else {
            return;
        };
        if !b.view.connected
            || b.view.viewport.contains(&0)
            || b.view.stale_frame()
            || b.view
                .control
                .as_ref()
                .is_some_and(|control| control.dialog.is_some())
        {
            return;
        }
        let Some(url) = clean_url(&tab.nav_status.url) else {
            self.browser.error = Some("Open a web page to annotate it.".into());
            return;
        };
        self.markup = Some(Markup {
            frame,
            url,
            title: tab.nav_status.title.clone(),
            mode: if b.view.owned() {
                Mode::Element
            } else {
                Mode::Region
            },
            comment: TextEdit::new(""),
            marks: vec![],
            redo: vec![],
            active: None,
            include: true,
            details: false,
            error: None,
            canvas: [0.; 2],
            watch,
            tab: tab.tab_id.clone(),
            draft: self.draft.id.clone(),
            viewport: b.view.viewport,
            picking: None,
            staging: None,
            staged: None,
        });
        self.browser_command(json!({"type":"pause","watchId":watch,"paused":true}));
        self.panel = Panel::Markup;
        tx.focus("page-comment", false);
    }

    pub fn dismiss_markup(&mut self) {
        if let Some(note) = self.markup.take() {
            self.cancel_reference();
            if self.browser.view.watch == Some(note.watch) {
                self.browser_command(json!({"type":"pause","watchId":note.watch,"paused":false}));
            }
        }
    }

    pub fn markup_drag(&mut self, drag: &Drag, tx: &mut Tx) {
        if self.references.busy() {
            return;
        }
        let Some(note) = self.markup.as_mut() else {
            return;
        };
        if drag.phase == Phase::Down {
            tx.focus("annotate-page", false);
        }
        let Some([x, y]) = note.drag(drag) else {
            return;
        };
        if !note.matches(&self.browser) || !self.browser.view.owned() {
            note.error = Some(
                "The tab or its controller changed. Reopen the annotation tool to inspect it."
                    .into(),
            );
            return;
        }
        self.browser.inspection_id += 1;
        let request_id = self.browser.inspection_id;
        let end = tx.clock() + 3.;
        note.picking = Some((request_id, end));
        tx.wake_at_key(WakeKey::new(8), end);
        self.browser_input(json!({"type":"inspect","requestId":request_id,"x":x,"y":y}));
    }

    pub fn inspected(&mut self, watch: u64, request_id: u64, target: Option<Box<Element>>) {
        let Some(note) = self.markup.as_mut().filter(|note| note.watch == watch) else {
            return;
        };
        let target = target.filter(|_| note.matches(&self.browser) && self.browser.view.owned());
        note.choose(request_id, target);
    }

    pub fn submit_page(&mut self) {
        if !self.can_attach() || self.references.busy() || self.sending() {
            return;
        }
        let Some(note) = self
            .markup
            .as_mut()
            .filter(|note| !note.staging() && !note.picking() && note.draft == self.draft.id)
        else {
            return;
        };
        if note.comment.text.encode_utf16().count() > 8_000 {
            note.error = Some("Shorten the note to 8,000 characters.".into());
            return;
        }
        note.error = None;
        note.staged = None;
        if !note.include {
            let request = note.request();
            self.request_reference(request);
            return;
        }
        if self.draft.file_count() >= ATTACHMENT_LIMIT {
            note.error = Some("Remove an attachment or turn off the screenshot.".into());
            return;
        }
        let Some(handle) = self
            .transport
            .as_ref()
            .map(|transport| transport.app.clone())
        else {
            return;
        };
        let frame = note.frame.clone();
        let marks = note.marks.clone();
        let id = Uuid::new_v4();
        note.staging = Some(id);
        if let Err(err) = rune::task::spawn("armada-browser-annotation", move || {
            let result = draw::stage(frame, marks, id);
            handle.update(move |s, _| s.page_staged(id, result));
        }) {
            note.staging = None;
            note.error = Some(err.to_string());
        }
    }

    fn page_staged(&mut self, id: Uuid, result: Result<draw::Staged, String>) {
        let Some(note) = self.markup.as_mut().filter(|note| note.staging == Some(id)) else {
            return;
        };
        note.staging = None;
        if note.draft != self.draft.id || self.panel != Panel::Markup {
            return;
        }
        match result {
            Ok(staged) => {
                note.staged = Some(staged);
                let request = note.request();
                self.request_reference(request);
            }
            Err(error) => note.error = Some(error),
        }
    }

    pub fn link_image(&mut self, note: &Record, image: Option<Arc<Record>>) -> bool {
        let Some(form) = self.markup.as_mut() else {
            return false;
        };
        if form.draft != self.draft.id || note.kind != "preview-annotation" {
            return false;
        }
        if !form.include {
            return image.is_none() && note.screenshot_id().is_none();
        }
        let (Some(staged), Some(image)) = (form.staged.take(), image) else {
            return false;
        };
        if image.kind != "image"
            || image.data["attachmentId"] != staged.file.id.to_string()
            || note.screenshot_id() != Some(&image.context_id)
        {
            return false;
        }
        self.draft
            .screenshots
            .insert(image.context_id.clone(), staged.file);
        self.draft.records.insert(image.context_id.clone(), image);
        true
    }
}
