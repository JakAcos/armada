use crate::completion::Entry;
use crate::protocol::{Model, ModelInfo, Provider, Selection};
use crate::state::State;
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

#[derive(Default, Deserialize)]
pub struct Catalog {
    pub id: Option<u64>,
    pub scanning: bool,
    pub traits: Vec<Control>,
    pub commands: Vec<Entry>,
    models: HashMap<String, Vec<ModelInfo>>,
}

impl Catalog {
    pub fn models<'a>(&'a self, provider: &'a Provider) -> &'a [ModelInfo] {
        self.models.get(&provider.id).unwrap_or(&provider.models)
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
        self.cancel_completions();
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
        } else if catalog.id.is_some() && catalog.id == self.tasks.catalog.id {
            self.tasks.catalog = catalog;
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
}
