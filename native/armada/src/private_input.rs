use crate::protocol::Item;
use crate::state::{Panel, State};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize, Default)]
pub struct Permissions {
    pub answer: bool,
    pub store: bool,
    pub sources: Vec<Source>,
}

#[derive(Deserialize)]
pub struct Source {
    pub id: String,
    pub label: String,
    pub placeholder: String,
}

#[derive(Deserialize, PartialEq, Clone)]
pub struct Link {
    pub host: String,
    pub href: String,
}

#[derive(Deserialize, PartialEq, Clone)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub placeholder: String,
    pub secret: bool,
    pub optional: bool,
}

#[derive(Deserialize, PartialEq, Clone)]
pub struct Card {
    pub fields: Vec<Field>,
    pub reference: bool,
    pub note: String,
    pub link: Option<Link>,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub names: Option<Vec<String>>,
    pub single: Option<(usize, usize)>,
    pub reserved: Option<Vec<String>>,
    pub remaining: Option<String>,
    pub references: Option<Vec<String>>,
    pub error: Option<String>,
}

#[derive(PartialEq, Eq)]
pub struct Position(u64, u64, usize, usize);

impl From<&TextEdit> for Position {
    fn from(edit: &TextEdit) -> Self {
        Self(
            edit.model_id(),
            edit.content_revision(),
            edit.anchor,
            edit.focus,
        )
    }
}

pub struct Paste {
    text: TextEdit,
    pub remaining: String,
    pub keys: Vec<usize>,
    reserved: HashSet<String>,
    pub allow_plain: bool,
    pub confirm_plain: bool,
}

#[derive(Default)]
pub enum Stage {
    #[default]
    Closed,
    Inspect {
        text: TextEdit,
        origin: Position,
    },
    Paste(Paste),
    Answer {
        id: String,
        card: Card,
        source: Option<String>,
    },
}

#[derive(Default)]
pub struct PrivateInput {
    pub stage: Stage,
    pub pending: Option<u64>,
    pub fields: HashMap<usize, TextEdit>,
    pub error: Option<String>,
}

impl PrivateInput {
    pub fn name_conflicts(&self) -> bool {
        let Stage::Paste(paste) = &self.stage else {
            return false;
        };
        let mut names = HashSet::new();
        paste.keys.iter().any(|index| {
            let Some(field) = self.fields.get(index) else {
                return true;
            };
            let name = field.text.trim();
            name.is_empty() || paste.reserved.contains(name) || !names.insert(name)
        })
    }

    pub fn complete(&self) -> bool {
        let Stage::Answer { card, source, .. } = &self.stage else {
            return false;
        };
        let filled = |i| {
            self.fields
                .get(&i)
                .is_some_and(|edit| !edit.text.trim().is_empty())
        };
        if source.is_some() {
            return filled(0);
        }
        let mut any = false;
        for (i, field) in card.fields.iter().enumerate() {
            if filled(i) {
                any = true;
            } else if !field.optional {
                return false;
            }
        }
        any
    }

    pub fn saving(&self) -> bool {
        self.pending.is_some() && !matches!(self.stage, Stage::Inspect { .. })
    }
}

impl State {
    pub fn inspect_paste(&mut self, text: &str) {
        if text.is_empty() || self.panel != Panel::Closed || self.private_input.pending.is_some() {
            return;
        }
        let Some(id) = self
            .private_command(json!({"type":"inspect", "text":text, "draft":self.draft.input.text}))
        else {
            return;
        };
        self.private_input.stage = Stage::Inspect {
            text: TextEdit::new(text).secure(),
            origin: Position::from(&self.draft.input),
        };
        self.private_input.pending = Some(id);
    }

    fn private_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"privateInput", "request":request}))
    }

    pub fn private_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if self.private_input.pending != Some(reply.id) {
            return;
        }
        self.private_input.pending = None;
        match &mut self.private_input.stage {
            Stage::Closed => return,
            Stage::Inspect { text, origin } => {
                let Some(names) = reply.names else {
                    self.private_input = Default::default();
                    self.error = Some("Could not check clipboard text. Try pasting again.".into());
                    return;
                };
                if self.panel != Panel::Closed
                    || *origin != Position::from(&self.draft.input)
                    || !self.draft.input.focused
                {
                    self.private_input = Default::default();
                    self.error = Some(
                        "The insertion point changed. Paste again where you want the text.".into(),
                    );
                    return;
                }
                if names.is_empty() {
                    self.draft.input.paste(&text.text);
                    self.private_input = Default::default();
                    return;
                }
                if let Some((start, end)) = reply.single
                    && self.live
                    && self.workspace.private_inputs.answer
                    && let Some(value) = text.text.get(start..end)
                    && let Some((id, i)) = self.details.items.iter().rev().find_map(|item| {
                        if item.source_thread_id != self.target.thread {
                            return None;
                        }
                        let i = item.secret.as_ref()?.fields.iter().position(|f| f.secret)?;
                        Some((item.id.clone(), i))
                    })
                {
                    let edit = TextEdit::new(value).secure();
                    self.open_private(&id, tx);
                    self.private_input.fields.insert(i, edit);
                    tx.focus(format!("private-field-{i}"), false);
                    return;
                }
                let keys = (0..names.len()).collect();
                self.private_input.fields = names
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (i, TextEdit::new(&name)))
                    .collect();
                self.private_input.stage = Stage::Paste(Paste {
                    text: std::mem::take(text),
                    keys,
                    remaining: reply.remaining.unwrap_or_default(),
                    allow_plain: true,
                    confirm_plain: false,
                    reserved: reply.reserved.unwrap_or_default().into_iter().collect(),
                });
                self.panel = Panel::Private;
                tx.focus("key-name-0", false);
                return;
            }
            Stage::Paste(paste) => {
                if let Some(references) = reply.references
                    && !references.is_empty()
                {
                    let mut safe = std::mem::take(&mut paste.remaining);
                    if !safe.is_empty() && !safe.ends_with(char::is_whitespace) {
                        safe.push('\n');
                    }
                    if safe.is_empty()
                        && self
                            .draft
                            .input
                            .text
                            .get(..self.draft.input.focus)
                            .is_some_and(|s| !s.is_empty() && !s.ends_with(char::is_whitespace))
                    {
                        safe.push(' ');
                    }
                    safe.push_str(&references.join(" "));
                    safe.push(' ');
                    self.draft.input.paste(&safe);
                    paste.allow_plain = false;
                    for index in paste.keys.drain(..references.len().min(paste.keys.len())) {
                        if let Some(edit) = self.private_input.fields.remove(&index) {
                            paste.reserved.insert(edit.text.trim().to_owned());
                        }
                    }
                }
            }
            Stage::Answer { .. } => (),
        }
        if reply.error.is_some() {
            self.private_input.error = reply.error;
        } else {
            self.dismiss_private(tx);
        }
    }

    pub fn dismiss_private(&mut self, tx: &mut Tx) {
        if self.private_input.saving() {
            return;
        }
        self.close_panel();
        tx.focus("composer", false);
    }

    pub fn paste_without_keys(&mut self, tx: &mut Tx) {
        if self.private_input.saving() {
            return;
        }
        if let Stage::Paste(paste) = &self.private_input.stage
            && !paste.remaining.is_empty()
        {
            self.draft.input.paste(&paste.remaining);
        }
        self.dismiss_private(tx);
    }

    pub fn paste_exposed(&mut self, tx: &mut Tx) {
        if self.private_input.saving() {
            return;
        }
        let Stage::Paste(paste) = &mut self.private_input.stage else {
            return;
        };
        if !paste.allow_plain {
            return;
        }
        if !paste.confirm_plain {
            paste.confirm_plain = true;
            return;
        }
        self.draft.input.paste(&paste.text.text);
        self.dismiss_private(tx);
    }

    pub fn store_paste(&mut self) {
        let form = &self.private_input;
        let Stage::Paste(paste) = &form.stage else {
            return;
        };
        if !self.workspace.private_inputs.store
            || !self.live
            || form.pending.is_some()
            || paste.keys.is_empty()
            || form.name_conflicts()
        {
            return;
        }
        let keys: Vec<_> = paste
            .keys
            .iter()
            .map(|i| json!({"index":i,"name":form.fields[i].text.trim()}))
            .collect();
        let request = json!({"type":"store","text":paste.text.text,"draft":self.draft.input.text,
            "threadId":self.target.thread.as_ref().unwrap_or(&self.draft.id), "keys":keys});
        self.submit_private(request);
    }

    fn submit_private(&mut self, request: Value) {
        self.private_input.pending = self.private_command(request);
        self.private_input.error = if self.private_input.pending.is_none() {
            self.error.take()
        } else {
            None
        };
    }

    pub fn private_item(&self, id: &str) -> Option<&Item> {
        self.details.items.iter().find(|item| {
            item.id == id && item.secret.is_some() && item.source_thread_id == self.target.thread
        })
    }

    pub fn open_private(&mut self, id: &str, tx: &mut Tx) {
        if !self.live || !self.workspace.private_inputs.answer {
            return;
        }
        let Some(card) = self.private_item(id).and_then(|item| item.secret.clone()) else {
            return;
        };
        self.close_panel();
        self.panel = Panel::Private;
        self.private_input.stage = Stage::Answer {
            id: id.to_string(),
            card,
            source: None,
        };
        self.choose_source(None, tx);
    }

    pub fn choose_source(&mut self, source: Option<String>, tx: &mut Tx) {
        if self.private_input.saving() {
            return;
        }
        let Stage::Answer {
            card,
            source: current,
            ..
        } = &mut self.private_input.stage
        else {
            return;
        };
        *current = source;
        self.private_input.error = None;
        self.private_input.fields = card
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| (i, TextEdit::new("").secure().revealed(!f.secret)))
            .collect();
        tx.focus("private-field-0", false);
    }

    pub fn validate_private(&mut self, tx: &mut Tx) {
        let Stage::Answer { id, card, source } = &self.private_input.stage else {
            return;
        };
        if !self.workspace.private_inputs.answer
            || self.private_item(id).and_then(|item| item.secret.as_ref()) != Some(card)
            || source.as_ref().is_some_and(|id| {
                !self
                    .workspace
                    .private_inputs
                    .sources
                    .iter()
                    .any(|s| &s.id == id)
            })
        {
            self.close_panel();
            tx.focus("composer", false);
        }
    }

    pub fn answer_private(&mut self, decline: bool) {
        let form = &self.private_input;
        let Stage::Answer { id, card, source } = &form.stage else {
            return;
        };
        if !self.live
            || !self.workspace.private_inputs.answer
            || form.pending.is_some()
            || (!decline && !form.complete())
        {
            return;
        }
        let reply = if decline {
            json!({"type":"decline"})
        } else if let Some(source) = source {
            json!({"type":"reference","source":source,"reference":form.fields[&0].text})
        } else {
            let values: HashMap<_, _> = card
                .fields
                .iter()
                .enumerate()
                .filter_map(|(i, f)| form.fields.get(&i).map(|edit| (&f.key, &edit.text)))
                .collect();
            json!({"type":"save","values":values})
        };
        let request =
            json!({"type":"answer","threadId":self.target.thread,"itemId":id,"reply":reply});
        self.submit_private(request);
    }
}
