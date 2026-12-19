use super::*;
use crate::terminal::{
    input,
    screen::{Grid, Screen},
};
use alacritty_terminal::term::TermMode;
use rune::{Key, KeyEvent};
use std::collections::VecDeque;

pub struct AuthTerminal {
    pub screen: Screen,
    offset: usize,
    pub(super) pending: Option<u64>,
    queued: VecDeque<Value>,
}
impl AuthTerminal {
    fn new() -> Self {
        Self {
            screen: Screen::new(Grid::new(80, 12)),
            offset: 0,
            pending: None,
            queued: VecDeque::new(),
        }
    }
    fn render(&mut self, data: &str, offset: Option<usize>) -> Vec<String> {
        // The server's sliding buffer counts JavaScript UTF-16 code units.
        let len = data.encode_utf16().count();
        let to = offset.unwrap_or(len);
        let delta = to.checked_sub(self.offset);
        self.offset = to;
        if delta == Some(0) {
            return Vec::new();
        }
        if let Some(take) = delta.filter(|n| *n <= len) {
            let mut skip = len - take;
            for (start, c) in data.char_indices() {
                if skip == 0 {
                    return self.screen.update(None, &data[start..], false);
                }
                if c.len_utf16() > skip {
                    break;
                }
                skip -= c.len_utf16();
            }
        }
        self.screen.update(None, data, true)
    }
}

impl Settings {
    fn response(&self, response: Value) -> Option<Value> {
        let auth = self.auth.as_ref()?;
        Some(
            json!({"type":"respond","input":{"instanceId":auth.instance_id,"flowId":auth.flow_id.as_ref()?,
            "interactionId":auth.interaction.as_ref()?.id(),"response":response}}),
        )
    }
}
impl State {
    pub(super) fn update_provider_auth(&mut self, auth: Auth, tx: &mut Tx) {
        let p = &mut self.provider_settings;
        if p.page != Page::Auth || p.selected.as_ref() != Some(&auth.instance_id) {
            return;
        }
        let changed = p.auth.as_ref().is_none_or(|old| !old.same_form(&auth));
        if changed || !auth.active() {
            p.clear_inputs();
            p.field = TextEdit::new("").secure();
            if let Some(Interaction::Credentials { fields, .. }) = &auth.interaction {
                p.answers = fields
                    .iter()
                    .map(|f| {
                        if f.secret {
                            TextEdit::new("").secure()
                        } else {
                            TextEdit::default()
                        }
                    })
                    .collect();
            }
        }
        let mut replies = Vec::new();
        if auth.active()
            && let Some(Interaction::Terminal {
                output,
                output_offset,
                ..
            }) = &auth.interaction
        {
            let term = p.terminal.get_or_insert_with(AuthTerminal::new);
            replies = term.render(output, *output_offset);
            if changed {
                tx.focus("provider-terminal", false);
            }
        }
        p.auth = Some(auth);
        for data in replies {
            self.provider_input(data, None);
        }
    }
    pub fn open_provider_link(&mut self, url: &str, tx: &mut Tx) {
        let watch = self.provider_settings.sub;
        let failed = move |s: &mut State| {
            if watch.is_some() && s.provider_settings.sub == watch {
                s.provider_settings.error =
                    Some("Could not open the sign-in link. Copy it into your browser.".into());
            }
        };
        if tx
            .open_url_redacted_then(url, move |s: &mut State, res, _| {
                if res.is_err() {
                    failed(s);
                }
            })
            .is_err()
        {
            failed(self);
        }
    }
    pub fn provider_consent(&mut self, accept: bool) {
        let p = &self.provider_settings;
        let Some(Interaction::Browser {
            url,
            requires_consent: true,
            ..
        }) = p.auth.as_ref().and_then(|a| a.interaction.as_ref())
        else {
            return;
        };
        if p.pending.is_some() {
            return;
        }
        let link = accept.then(|| url.clone());
        self.provider_respond(
            json!({"type":"browser","action":if accept{"accept"}else{"decline"}}),
        );
        if self.provider_settings.pending.is_some() {
            self.provider_settings.pending_link = link;
        }
    }
    pub fn provider_respond(&mut self, response: Value) {
        if let Some(request) = self.provider_settings.response(response) {
            self.provider_run(request);
        }
    }
    pub fn provider_credentials(&mut self, _: &mut Tx) {
        let p = &self.provider_settings;
        let Some(Interaction::Credentials { fields, .. }) =
            p.auth.as_ref().and_then(|a| a.interaction.as_ref())
        else {
            return;
        };
        let values: serde_json::Map<_, _> = fields
            .iter()
            .zip(&p.answers)
            .map(|(f, e)| (f.name.clone(), json!(e.text)))
            .collect();
        self.provider_respond(json!({"type":"credentials","values":values}));
        for field in &mut self.provider_settings.answers {
            field.clear();
        }
    }
    pub fn provider_callback(&mut self, _: &mut Tx) {
        let p = &self.provider_settings;
        let Some(auth) = &p.auth else {
            return;
        };
        let Some(flow) = &auth.flow_id else {
            return;
        };
        let text = p.field.text.trim();
        if text.is_empty() {
            return;
        }
        self.provider_run(json!({"type":"complete","input":{"instanceId":auth.instance_id,"flowId":flow,"callbackUrl":text}}));
        self.provider_settings.field = TextEdit::new("").secure();
    }
    pub fn provider_key(&mut self, event: &KeyEvent, _: &mut Tx) -> bool {
        if event.key == Key::Tab || event.is_command('v') || event.is_command('q') {
            return false;
        }
        let Some(t) = &self.provider_settings.terminal else {
            return false;
        };
        let Some(data) = input::encode(event, t.screen.mode(TermMode::APP_CURSOR)) else {
            return false;
        };
        self.provider_input(data, None);
        true
    }
    pub fn provider_paste(&mut self, text: &str) {
        let Some(t) = &self.provider_settings.terminal else {
            return;
        };
        if text.contains(['\r', '\n']) || text.len() > 4000 {
            self.provider_settings.error =
                Some("Paste one line at a time, up to 4,000 bytes.".into());
            return;
        }
        self.provider_input(
            input::paste(text, t.screen.mode(TermMode::BRACKETED_PASTE)),
            None,
        );
    }
    pub fn provider_resize(&mut self, cols: usize, rows: usize) {
        let Some(t) = &mut self.provider_settings.terminal else {
            return;
        };
        let size = Grid::new(cols.clamp(2, 500), rows.clamp(1, 200));
        if size == t.screen.size {
            return;
        }
        t.screen.update(Some(size), "", false);
        self.provider_input(String::new(), Some(size));
    }
    fn provider_input(&mut self, data: String, size: Option<Grid>) {
        let Some(t) = &mut self.provider_settings.terminal else {
            return;
        };
        let mut input = json!({"type":"terminal","data":data});
        if let Some(size) = size {
            input["size"] = json!(size);
        }
        if t.queued.len() >= 256 {
            self.provider_settings.error =
                Some("Waiting for the sign-in terminal to catch up.".into());
            return;
        }
        t.queued.push_back(input);
        if t.pending.is_none() {
            self.finish_provider_input(None);
        }
    }
    pub(super) fn finish_provider_input(&mut self, error: Option<String>) {
        let p = &mut self.provider_settings;
        let Some(t) = &mut p.terminal else {
            return;
        };
        t.pending = None;
        if let Some(message) = error {
            t.queued.clear();
            p.error = Some(message);
            return;
        }
        if let Some(input) = t.queued.pop_front()
            && let Some(request) = p.response(input)
        {
            let id = self.provider_request(request);
            if let Some(t) = &mut self.provider_settings.terminal {
                t.pending = id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::{Column, Line, Point};
    #[test]
    fn overlapping_utf16_windows_append_terminal_output_once_and_reset_on_gaps() {
        let mut t = AuthTerminal::new();
        t.render("🚢a", Some(3));
        t.render("ab", Some(4));
        t.render("ab", Some(4));
        let grid = t.screen.term.grid();
        assert_eq!(grid[Point::new(Line(0), Column(2))].c, 'a');
        assert_eq!(grid[Point::new(Line(0), Column(3))].c, 'b');
        assert_eq!(grid[Point::new(Line(0), Column(4))].c, ' ');
        t.render("ready", Some(100));
        assert_eq!(t.screen.term.grid()[Point::new(Line(0), Column(0))].c, 'r');
    }
}
