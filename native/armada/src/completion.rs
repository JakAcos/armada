use crate::state::{Panel, State};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Default, Deserialize)]
pub struct Entry {
    pub insert: String,
    pub label: Option<String>,
    pub description: Option<String>,
    record: Option<std::sync::Arc<crate::context::Record>>,
    #[serde(default)]
    local: bool,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    error: Option<String>,
    text: Option<String>,
    entries: Option<Vec<Entry>>,
}

struct Expansion {
    id: u64,
    original: String,
    cursor: usize,
}

#[derive(Default)]
pub struct Suggestion {
    pub index: usize,
    dismissed: bool,
    expansion: Option<Expansion>,
    query: Option<String>,
    pending: Option<u64>,
    paths: Vec<Entry>,
}

impl Suggestion {
    pub fn expanding(&self) -> bool {
        self.expansion.is_some()
    }
}

fn trigger(input: &TextEdit) -> Option<&str> {
    if input.anchor != input.focus || input.preedit().is_some() {
        return None;
    }
    if input
        .pills()
        .any(|(range, _)| range.start < input.focus && range.end >= input.focus)
    {
        return None;
    }
    let before = input.text.get(..input.focus)?;
    let token = before.rsplit(char::is_whitespace).next()?;
    let name = token.strip_prefix(['/', '$', ':', '@'])?;
    if (name.contains('/') && !token.starts_with('@'))
        || input
            .text
            .get(input.focus..)?
            .chars()
            .next()
            .is_some_and(|ch| !ch.is_whitespace())
    {
        return None;
    }
    Some(token)
}

fn replace(input: &mut TextEdit, replacement: &str) {
    if let Some(token) = trigger(input) {
        let end = input.focus
            + usize::from(!replacement.is_empty() && input.text[input.focus..].starts_with(' '));
        input.set_selection(input.focus - token.len(), end);
    }
    input.paste(replacement);
}

impl State {
    fn allow_clear(&self) -> bool {
        self.fresh_context
            && self.editing().is_none()
            && self.target.thread.is_some()
            && self
                .details
                .items
                .iter()
                .any(|item| item.kind == "user_message")
    }

    pub fn commands(&self, query: &str) -> impl Iterator<Item = Entry> {
        let input = &self.draft.input;
        let at_start = input.text[..input
            .focus
            .saturating_sub(trigger(input).map_or(0, str::len))]
            .trim()
            .is_empty();
        let skills_only = query.starts_with(['$', ':']);
        let expand = query.starts_with(':');
        let show_skills = skills_only || !self.hide_skills;
        let descriptions = !query.starts_with(['/', '$', ':']);
        let query = query.trim_start_matches(['/', '$', ':']).to_lowercase();
        let builtins = [
            ("/model", "Choose a model", true),
            (
                "/fork",
                "Fork from the last completed reply",
                at_start && self.editing().is_none() && self.details.latest_fork().is_some(),
            ),
            (
                "/clear",
                "Start a new session with your next message",
                at_start && self.allow_clear(),
            ),
        ];
        builtins
            .into_iter()
            .filter(move |(_, _, enabled)| *enabled && !skills_only)
            .map(|(command, description, _)| Entry {
                insert: command.into(),
                description: Some(description.into()),
                ..Entry::default()
            })
            .chain(
                self.catalog
                    .commands
                    .iter()
                    .filter(move |item| {
                        if item.insert.starts_with('$') {
                            show_skills && (!expand || item.local)
                        } else {
                            at_start
                                && !skills_only
                                && !matches!(item.insert.as_str(), "/clear" | "/model" | "/fork")
                        }
                    })
                    .cloned(),
            )
            .filter(move |entry| {
                query.is_empty()
                    || entry.insert.to_lowercase().contains(&query)
                    || descriptions
                        && entry
                            .description
                            .as_ref()
                            .is_some_and(|d| d.to_lowercase().contains(&query))
            })
            .map(move |mut entry| {
                if expand {
                    entry.insert.replace_range(..1, ":");
                }
                entry
            })
    }

    pub fn suggestions(&self) -> Vec<Entry> {
        if self.panel != Panel::Closed
            || self.suggestion.dismissed
            || self.suggestion.expanding()
            || !self.draft.input.focused
        {
            return vec![];
        }
        let Some(token) = trigger(&self.draft.input) else {
            return vec![];
        };
        if let Some(query) = token.strip_prefix('@') {
            if self.suggestion.query.as_deref() != Some(query) {
                return vec![];
            }
            return self.suggestion.paths.clone();
        }
        self.commands(token).take(5).collect()
    }

    pub fn cancel_completions(&mut self) {
        let old = std::mem::take(&mut self.suggestion);
        self.release(old.pending);
        self.release(old.expansion.map(|request| request.id));
    }

    pub fn sync_paths(&mut self) {
        let input = &self.draft.input;
        let query = if self.panel == Panel::Closed
            && input.focused
            && !self.suggestion.dismissed
            && self.live
        {
            trigger(input)
                .and_then(|t| t.strip_prefix('@'))
                .filter(|query| query.encode_utf16().take(257).count() <= 256)
        } else {
            None
        };
        if query == self.suggestion.query.as_deref() {
            return;
        }
        let query = query.map(str::to_owned);
        let pending = self.suggestion.pending.take();
        self.release(pending);
        self.suggestion.paths.clear();
        self.suggestion.index = 0;
        if let Some(query) = &query
            && let Some(cwd) = self.workspace_cwd()
        {
            self.suggestion.pending = self.command(
                json!({"action":"complete","cwd":cwd,"request":{"type":"paths","query":query,"threadId":self.target.thread}}),
            );
        }
        self.suggestion.query = query;
    }

    pub fn complete(&mut self, reply: Reply, tx: &mut Tx) {
        if self.suggestion.pending == Some(reply.id) {
            self.suggestion.pending = None;
            self.suggestion.paths = reply.entries.unwrap_or_default();
        } else if let Some(request) = self.suggestion.expansion.take_if(|req| req.id == reply.id) {
            let input = &mut self.draft.input;
            if input.text != request.original
                || input.anchor != request.cursor
                || input.focus != request.cursor
            {
                return;
            }
            if let Some(text) = reply.text {
                replace(input, &format!("{text}\n"));
                tx.focus("composer", false);
            }
        } else {
            return;
        }
        if let Some(message) = reply.error {
            self.error = Some(message);
        }
    }

    pub fn local_command(&mut self, tx: &mut Tx) -> bool {
        if !self.draft.attachments.is_empty() {
            return false;
        }
        let cmd = self.draft.input.text.trim();
        if !matches!(cmd, "/model" | "/clear" | "/fork") {
            return false;
        }
        let cmd = cmd.to_owned();
        self.draft
            .input
            .set_caret(self.draft.input.text.trim_end().len());
        self.insert_command(&cmd, tx);
        true
    }

    pub fn insert_command(&mut self, insert: &str, tx: &mut Tx) {
        let record = self
            .suggestion
            .paths
            .iter()
            .find(|row| row.insert == insert)
            .and_then(|row| row.record.clone());
        self.cancel_completions();
        if let Some(record) = record {
            let input = &mut self.draft.input;
            let Some(query) = trigger(input).filter(|token| token.starts_with('@')) else {
                return;
            };
            input.set_selection(input.focus - query.len(), input.focus);
            self.draft.insert_reference(record.clone(), &record.label);
            tx.focus("composer", false);
            self.profile_changed();
            return;
        }
        self.close_panel();
        tx.focus("composer", false);
        if let Some(name) = insert.strip_prefix(':') {
            let Some(model) = self.model() else { return };
            let Some(cwd) = self.workspace_cwd() else {
                return;
            };
            if let Some(id)=self.command(json!({"action":"complete","cwd":cwd,"request":{"type":"skill","name":name,"instanceId":model.instance_id}})){
                self.suggestion.expansion=Some(Expansion{id,original:self.draft.input.text.clone(),cursor:self.draft.input.focus});
            }
            return;
        }
        match insert {
            "/model" => {
                replace(&mut self.draft.input, "");
                self.toggle(Panel::Models);
                tx.focus("panel-field", false);
            }
            "/clear" => {
                if self.allow_clear() {
                    replace(&mut self.draft.input, "");
                    self.draft.fresh = Some(uuid::Uuid::new_v4());
                } else {
                    self.error = Some(
                        "A fresh session requires an existing conversation on a supported server."
                            .into(),
                    );
                }
            }
            "/fork" => {
                let Some((source, run)) = self.details.latest_fork() else {
                    self.error = Some("No completed reply available to fork.".into());
                    return;
                };
                if self
                    .command(json!({"action":"fork","threadId":source,"runId":run}))
                    .is_some()
                {
                    replace(&mut self.draft.input, "");
                }
            }
            _ => replace(&mut self.draft.input, &format!("{insert} ")),
        }
    }

    pub fn suggestion_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.mods.shift
            || key.mods.cmd
            || key.mods.alt
            || !matches!(
                key.key,
                Key::Tab | Key::Escape | Key::Up | Key::Down | Key::Enter
            )
        {
            self.suggestion.dismissed = false;
            self.suggestion.index = 0;
            return false;
        }
        let matches = self.suggestions();
        let count = matches.len();
        if count == 0 {
            return false;
        }
        let index = self.suggestion.index.min(count - 1);
        match key.key {
            Key::Escape => self.suggestion.dismissed = true,
            Key::Up => self.suggestion.index = (index + count - 1) % count,
            Key::Down => self.suggestion.index = (index + 1) % count,
            Key::Tab | Key::Enter => self.insert_command(&matches[index].insert, tx),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    #[test]
    fn stale_skill_reads_never_replace_a_newer_prompt() {
        let mut rt = Runtime::new(
            State::default(),
            crate::ui::view,
            (960., 680.),
            Env::default(),
        );
        rt.update(|s, tx| {
            s.draft.input.insert("Inspect :check");
            for id in [1, 2] {
                s.suggestion.expansion = Some(Expansion {
                    id,
                    original: s.draft.input.text.clone(),
                    cursor: s.draft.input.focus,
                });
                if id == 1 {
                    s.draft.input.insert("-all");
                }
                s.complete(
                    Reply {
                        id,
                        text: Some("Follow these steps.".into()),
                        entries: None,
                        error: None,
                    },
                    tx,
                );
                assert!(!s.suggestion.expanding());
                if id == 1 {
                    assert_eq!(s.draft.input.text, "Inspect :check-all");
                }
            }
            assert_eq!(s.draft.input.text, "Inspect Follow these steps.\n");
        });
    }
}
