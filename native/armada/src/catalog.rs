use crate::protocol::{Model, ModelInfo, Provider, Selection};
use crate::state::{Panel, State};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct Choice {
    pub id: Value,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Deserialize)]
pub struct Control {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub mode: bool,
    pub reasoning: bool,
    pub value: Option<Value>,
    pub choices: Vec<Choice>,
}

#[derive(Deserialize)]
pub struct Entry {
    pub insert: String,
    pub description: Option<String>,
}

#[derive(Default, Deserialize)]
pub struct Catalog {
    pub id: Option<u64>,
    pub scanning: bool,
    pub traits: Vec<Control>,
    pub commands: Vec<Entry>,
    models: HashMap<String, Vec<ModelInfo>>,
}

#[derive(Default)]
pub struct Suggestion {
    pub index: usize,
    dismissed: bool,
}

impl Catalog {
    pub fn models<'a>(&'a self, provider: &'a Provider) -> &'a [ModelInfo] {
        self.models.get(&provider.id).unwrap_or(&provider.models)
    }

    pub fn search(&self, query: &str) -> impl Iterator<Item = &Entry> {
        let skills_only = query.starts_with('$');
        let query = query.trim_start_matches(['/', '$']).to_lowercase();
        self.commands.iter().filter(move |entry| {
            (!skills_only || entry.insert.starts_with('$'))
                && (query.is_empty()
                    || entry.insert.to_lowercase().contains(&query)
                    || entry
                        .description
                        .as_ref()
                        .is_some_and(|d| d.to_lowercase().contains(&query)))
        })
    }

    pub fn summary(&self) -> &str {
        self.traits
            .iter()
            .find(|control| control.reasoning)
            .and_then(|control| {
                control
                    .choices
                    .iter()
                    .find(|c| Some(&c.id) == control.value.as_ref())
            })
            .map_or("Options", |c| &c.label)
    }
}

fn trigger(input: &TextEdit) -> Option<&str> {
    if input.anchor != input.focus || input.preedit().is_some() {
        return None;
    }
    let before = input.text.get(..input.focus)?;
    let token = before.rsplit(char::is_whitespace).next()?;
    let name = token.strip_prefix(['/', '$'])?;
    if name.contains('/')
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

impl State {
    pub fn sync_catalog(&mut self) {
        if self.transport.is_none() {
            return;
        }
        let next = self.workspace_cwd().map(str::to_owned).zip(self.model());
        if next == self.catalog_target {
            return;
        }
        self.release(self.catalog.id);
        let same_model = matches!((&self.catalog_target,&next),(Some((a,old)),Some((b,new))) if a==b && old.instance_id==new.instance_id && old.model==new.model);
        if !same_model {
            self.catalog = Catalog::default();
        }
        self.catalog.id = next.as_ref().and_then(|(cwd, model)| {
            self.command(json!({"action":"catalog","cwd":cwd,"modelSelection":model}))
        });
        self.catalog_target = next;
    }

    pub fn receive_catalog(&mut self, catalog: Catalog) {
        if catalog.id.is_some() && catalog.id == self.catalog.id {
            self.catalog = catalog;
        }
    }

    pub fn pick_model(&mut self, model: Model) {
        self.draft.model = Some(model);
        self.sync_catalog();
    }

    pub fn select_option(&mut self, id: &str, value: Option<Value>) {
        let Some(mut model) = self.model() else {
            return;
        };
        let options = &mut model.options;
        options.retain(|o| o.id != id);
        if let Some(value) = value {
            options.push(Selection {
                id: id.into(),
                value,
            });
        }
        self.pick_model(model);
    }

    pub fn suggestions(&self) -> Vec<&Entry> {
        if self.panel != Panel::Closed || self.suggestion.dismissed || !self.draft.input.focused {
            return vec![];
        }
        let Some(query) = trigger(&self.draft.input) else {
            return vec![];
        };
        self.catalog.search(query).take(5).collect()
    }

    pub fn insert_command(&mut self, insert: &str, tx: &mut Tx) {
        let input = &mut self.draft.input;
        if let Some(token) = trigger(input) {
            let end = input.focus + usize::from(input.text[input.focus..].starts_with(' '));
            input.set_selection(input.focus - token.len(), end);
        }
        input.paste(&format!("{insert} "));
        self.suggestion = Suggestion::default();
        self.close_panel();
        tx.focus("composer", false);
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
            self.suggestion = Suggestion::default();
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
            Key::Tab | Key::Enter => self.insert_command(&matches[index].insert.clone(), tx),
            _ => return false,
        }
        true
    }
}
