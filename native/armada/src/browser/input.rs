use super::{Browser, Sheet};
use crate::state::{Panel, State, Tool};
use rune::{Drag, Key, KeyEvent, Mods, Phase, PointerButton, Tx, WheelEvent};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Fit {
    pub offset: [f32; 2],
    pub scale: f32,
}

impl Browser {
    pub fn fit(&self) -> Option<Fit> {
        let [w, h] = self.size.map(|d| d as f32);
        let [pw, ph] = self.view.viewport.map(|d| d as f32);
        if w * h * pw * ph == 0. {
            return None;
        }
        let scale = (w / pw).min(h / ph);
        Some(Fit {
            offset: [(w - pw * scale) * 0.5, (h - ph * scale) * 0.5],
            scale,
        })
    }

    fn page_point(&self, x: f32, y: f32, capture: bool) -> Option<[f32; 2]> {
        if !capture && self.view.stale_frame() {
            return None;
        }
        let fit = self.fit()?;
        let [x, y] = [
            (x - fit.offset[0]) / fit.scale,
            (y - fit.offset[1]) / fit.scale,
        ];
        let [w, h] = self.view.viewport.map(|d| d as f32);
        if !capture && (x < 0. || y < 0. || x >= w || y >= h) {
            return None;
        }
        Some([x.clamp(0., w - 1.), y.clamp(0., h - 1.)])
    }
}

fn modifiers(m: Mods) -> u8 {
    u8::from(m.alt) | (u8::from(m.ctrl) << 1) | (u8::from(m.logo) << 2) | (u8::from(m.shift) << 3)
}

fn printable(key: &str) -> (String, u32) {
    let Some(c) = key.chars().next() else {
        return (String::new(), 0);
    };
    let upper = c.to_ascii_uppercase();
    if upper.is_ascii_alphabetic() {
        return (format!("Key{upper}"), upper as u32);
    }
    if upper.is_ascii_digit() {
        return (format!("Digit{upper}"), upper as u32);
    }
    let (code, id) = match c {
        ' ' => ("Space", 32),
        ';' | ':' => ("Semicolon", 186),
        '=' | '+' => ("Equal", 187),
        ',' | '<' => ("Comma", 188),
        '-' | '_' => ("Minus", 189),
        '.' | '>' => ("Period", 190),
        '/' | '?' => ("Slash", 191),
        '`' | '~' => ("Backquote", 192),
        '[' | '{' => ("BracketLeft", 219),
        '\\' | '|' => ("Backslash", 220),
        ']' | '}' => ("BracketRight", 221),
        '\'' | '"' => ("Quote", 222),
        _ => ("", 0),
    };
    (code.into(), id)
}

fn key_message(event: &KeyEvent, down: bool) -> Option<Value> {
    let fields = match &event.key {
        Key::Enter => ("Enter", 13),
        Key::Escape => ("Escape", 27),
        Key::Backspace => ("Backspace", 8),
        Key::Tab => ("Tab", 9),
        Key::Left => ("ArrowLeft", 37),
        Key::Up => ("ArrowUp", 38),
        Key::Right => ("ArrowRight", 39),
        Key::Down => ("ArrowDown", 40),
        Key::Home => ("Home", 36),
        Key::End => ("End", 35),
        Key::PageUp => ("PageUp", 33),
        Key::PageDown => ("PageDown", 34),
        Key::Insert => ("Insert", 45),
        Key::Delete => ("Delete", 46),
        Key::Text(_) | Key::Command(_) | Key::Function(_) => ("", 0),
        _ => return None,
    };
    let (key, code, id) = match &event.key {
        Key::Text(text) => {
            let (code, id) = printable(text);
            (text.clone(), code, id)
        }
        Key::Command(c) => {
            let text = c.to_string();
            let (code, id) = printable(&text);
            (text, code, id)
        }
        Key::Function(n) => (format!("F{n}"), format!("F{n}"), 111 + u32::from(*n)),
        _ => (fields.0.into(), fields.0.into(), fields.1),
    };
    let mut message = json!({"type":"key","action":if down{"down"}else{"up"},"key":key,"code":code,"keyCode":id,"modifiers":modifiers(event.mods)});
    if down && !event.mods.logo && !(event.mods.ctrl && !event.mods.alt) {
        match &event.key {
            Key::Text(text) => message["text"] = json!(text),
            Key::Enter => message["text"] = json!("\r"),
            _ => {}
        }
    }
    Some(message)
}

impl State {
    pub fn browser_shortcut(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.panel != Panel::Closed || self.tools.active != Some(Tool::Browser) {
            return false;
        }
        if key.is_command('l') && !key.mods.alt && !key.mods.shift {
            self.browser_sheet(Sheet::None);
            self.focus_address(tx);
        } else if key.is_command('t') && key.mods.shift {
            if let Some(url) = self.browser.last_closed.take() {
                self.open_browser_url(&url);
            }
        } else if key.is_command('t') {
            self.browser_blank(tx);
        } else if key.is_command('w') {
            if let Some(id) = self.browser.active.clone()
                && self.browser.allowed
            {
                self.close_browser_tab(&id);
            } else if self.browser.active.is_none() && !self.browser.tabs.is_empty() {
                self.choose_tab(self.browser.tabs.last().unwrap().tab_id.clone());
            } else {
                self.hide_tools(tx);
            }
        } else if key.is_command('r') {
            self.browser_input(json!({"type":"reload","ignoreCache":key.mods.shift}));
        } else if (key.mods.alt && matches!(key.key, Key::Left | Key::Right))
            || key.is_command('[')
            || key.is_command(']')
        {
            self.browser_input(json!({"type":"history","delta":if key.key==Key::Left || key.is_command('['){-1}else{1}}));
        } else if key.key == Key::Escape && self.browser.sheet != Sheet::None {
            self.browser_sheet(Sheet::None);
        } else {
            return false;
        }
        true
    }

    pub fn browser_key(&mut self, key: &KeyEvent, tx: &mut Tx, down: bool) -> bool {
        if crate::shell::zoom_key(key).is_some()
            || crate::shell::fullscreen(key)
            || key.is_command('v')
            || key.is_command('q')
            || key.is_command('k')
            || key.is_command('b')
            || key.is_command('l')
            || key.is_command('w')
            || key.is_command('t')
            || key.is_command('r')
            || key.is_command('n')
            || key.is_command('p')
            || key.is_command(',')
            || key.is_command('[')
            || key.is_command(']')
            || key.mods.alt && matches!(key.key, Key::Left | Key::Right)
        {
            return false;
        }
        if !self.browser.view.owned() {
            return false;
        }
        if down && (key.is_command('c') || key.is_command('x')) {
            self.browser.view.copy_until = Some(tx.clock() + 5.);
        }
        if let Some(message) = key_message(key, down) {
            self.browser_input(message);
            return true;
        }
        false
    }

    pub fn browser_drag(&mut self, drag: &Drag, tx: &mut Tx) {
        let v = &mut self.browser.view;
        if !v.owned() {
            return;
        }
        let capture = v.dragging;
        let (button, mask) = match tx.button() {
            PointerButton::Middle => ("middle", 4),
            PointerButton::Secondary => ("right", 2),
            _ => ("left", 1),
        };
        let Some([x, y]) = self.browser.page_point(drag.x, drag.y, capture) else {
            return;
        };
        let action = match drag.phase {
            Phase::Down => {
                tx.focus("browser-page", false);
                self.browser.view.dragging = true;
                "down"
            }
            Phase::Move if capture => "move",
            Phase::Up if capture => {
                self.browser.view.dragging = false;
                "up"
            }
            _ => return,
        };
        self.browser_input(json!({"type":"mouse","action":action,"x":x,"y":y,"button":button,"buttons":if action=="up"{0}else{mask},"clickCount":drag.clicks.clamp(1,3),"modifiers":modifiers(tx.mods())}));
    }

    pub fn browser_hover(&mut self, x: f32, y: f32, tx: &mut Tx) {
        if !self.browser.view.owned() || self.browser.view.dragging {
            return;
        }
        let Some([x, y]) = self.browser.page_point(x, y, false) else {
            return;
        };
        self.browser_input(json!({"type":"mouse","action":"move","x":x,"y":y,"button":"none","buttons":0,"clickCount":0,"modifiers":modifiers(tx.mods())}));
        tx.live_only();
    }
    pub fn browser_wheel(&mut self, e: WheelEvent) -> bool {
        let Some([x, y]) = self.browser.page_point(e.x, e.y, false) else {
            return false;
        };
        let Some(fit) = self.browser.fit() else {
            return false;
        };
        self.browser_input(json!({"type":"wheel","x":x,"y":y,"deltaX":-e.dx/fit.scale,"deltaY":-e.dy/fit.scale,"modifiers":modifiers(e.mods)}));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_coordinates_exclude_bars_and_clamp_an_active_drag_to_the_page() {
        let mut browser = Browser {
            size: [600, 600],
            ..Default::default()
        };
        browser.view.viewport = [400, 800];
        assert_eq!(browser.page_point(300., 300., false), Some([200., 400.]));
        assert_eq!(browser.page_point(130., 300., false), None);
        assert_eq!(browser.page_point(540., 300., true), Some([399., 400.]));
        browser.view.viewport = [800, 400];
        assert_eq!(browser.page_point(300., 145., false), None);
        assert_eq!(browser.page_point(0., 150., false), Some([0., 0.]));
        browser.view.image = Some(rune::Pixels::from_rgba(101, 50, vec![0; 101 * 50 * 4]));
        assert_eq!(browser.page_point(300., 300., false), Some([400., 200.]));
        browser.view.viewport = [563, 689];
        assert_eq!(browser.page_point(300., 300., false), None);
        assert_eq!(browser.page_point(300., 300., true), Some([281.5, 344.5]));
    }
    #[test]
    fn text_is_sent_once_and_control_keys_do_not_type_into_inputs() {
        let mut event = KeyEvent {
            key: Key::Text("a".into()),
            mods: Default::default(),
        };
        assert_eq!(key_message(&event, true).unwrap()["text"], "a");
        assert!(key_message(&event, false).unwrap().get("text").is_none());
        event.mods.ctrl = true;
        let key = key_message(&event, true).unwrap();
        assert!(key.get("text").is_none());
        assert_eq!(key["code"], "KeyA");
        assert_eq!(key["modifiers"], 2);
    }
}
