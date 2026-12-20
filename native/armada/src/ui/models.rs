use super::*;
use crate::protocol::{Model, ModelInfo, Provider};

pub(super) struct Row<'a> {
    name: &'a str,
    key: String,
    pub(super) model: Model,
    selected: bool,
}

fn pick(model: Model, selected: bool, s: &mut State, tx: &mut Tx) {
    if s.panel == Panel::Tasks {
        if !selected {
            s.task_model(model)
        }
        s.task_back(tx);
    } else {
        if !selected {
            s.pick_model(model)
        }
        panels::close(s, tx);
    }
}

/// The offered providers and models that match `query`, with `selected` marked.
pub(super) fn search<'a>(
    offered: impl Iterator<Item = (&'a Provider, Vec<&'a ModelInfo>)>,
    query: String,
    selected: Option<Model>,
) -> impl Iterator<Item = (&'a Provider, Vec<Row<'a>>)> {
    offered.filter_map(move |(provider, models)| {
        let provider_match = query.is_empty() || provider.name.to_lowercase().contains(&query);
        let models = models
            .into_iter()
            .filter(|m| {
                provider_match
                    || format!("{} {} {}", provider.name, m.slug, m.name)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|m| Row {
                name: &m.name,
                key: format!("model-{}:{}:{}", provider.id.len(), provider.id, m.slug),
                selected: selected
                    .as_ref()
                    .is_some_and(|pick| pick.instance_id == provider.id && pick.model == m.slug),
                model: Model {
                    instance_id: provider.id.clone(),
                    model: m.slug.clone(),
                    options: Vec::new(),
                },
            })
            .collect::<Vec<_>>();
        (provider_match || !models.is_empty()).then_some((provider, models))
    })
}

fn groups(s: &State) -> impl Iterator<Item = (&Provider, Vec<Row<'_>>)> {
    let task = s.panel == Panel::Tasks;
    let (selected, query, project, catalog) = if task {
        (
            s.tasks.form.model_selection.clone(),
            s.tasks.query.text.trim().to_lowercase(),
            &s.tasks.form.project_id,
            &s.tasks.catalog,
        )
    } else {
        (
            s.model(),
            s.field.text.trim().to_lowercase(),
            &s.target.project,
            &s.catalog,
        )
    };
    let offered = s
        .providers
        .iter()
        .filter(move |p| p.enabled_for(project))
        .map(move |p| (p, catalog.models(p).iter().collect()));
    search(offered, query, selected)
}

fn rows(s: &State) -> impl Iterator<Item = Row<'_>> {
    groups(s).flat_map(|(_, models)| models)
}

pub(super) fn keys(s: &State) -> Vec<String> {
    rows(s).map(|row| row.key).collect()
}

pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let choice = rows(s)
        .enumerate()
        .find(|(index, row)| picker::highlighted(s, *index, &row.key))
        .map(|(_, item)| (item.model, item.selected));
    if let Some((model, selected)) = choice {
        pick(model, selected, s, tx)
    }
}

/// Draws provider groups and their model rows; `setup` offers a way to fix a provider that is
/// not ready, and `highlight` follows the panel's keyboard selection.
pub(super) fn draw<'a>(
    s: &State,
    t: Theme,
    mut list: El,
    groups: impl Iterator<Item = (&'a Provider, Vec<Row<'a>>)>,
    setup: bool,
    highlight: bool,
    pick: impl Fn(Model, bool, &mut State, &mut Tx) + Clone + 'static,
) -> El {
    let mut index = 0;
    let mut empty = true;
    for (provider, models) in groups {
        empty = false;
        list = list.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .h(30.)
                .px(9.)
                .child(dot(if provider.status == "ready" {
                    t.ok
                } else {
                    t.warning
                }))
                .child(label(&provider.name, 12.5, 620., t.muted)),
        );
        if setup && (!provider.installed || provider.status != "ready") {
            let id = provider.id.clone();
            list = list.child(
                t.button(format!("setup-{id}"), format!("Set up {}", provider.name))
                    .on_press(move |s: &mut State| {
                        s.show_providers();
                        if s.panel == Panel::Providers {
                            s.provider_settings.selected = Some(id.clone());
                            s.provider_page(crate::providers::Page::Detail);
                        }
                    }),
            );
        }
        if models.is_empty() {
            list = list.child(
                label(
                    provider.message.as_deref().unwrap_or("No models available"),
                    12.,
                    440.,
                    t.muted,
                )
                .w_full()
                .wrap()
                .px(9.),
            );
        }
        for item in models {
            let highlighted = highlight && picker::highlighted(s, index, &item.key);
            index += 1;
            let mut button =
                panels::line(t, item.key, item.name, item.selected).fill(if highlighted {
                    t.tint
                } else {
                    Color::TRANSPARENT
                });
            if highlighted {
                button = button.child(label("Enter", 11.5, 540., t.accent));
            }
            let pick = pick.clone();
            list = list.child(button.on_press(move |s: &mut State, tx: &mut Tx| {
                pick(item.model.clone(), item.selected, s, tx)
            }));
        }
    }
    if empty {
        list =
            list.child(label("No matching providers or models", 13., 460., t.muted).padding(10.));
    }
    list
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let task = s.panel == Panel::Tasks;
    draw(s, t, list, groups(s), !task, true, pick)
}
