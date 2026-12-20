use super::*;
use crate::preferences::{Control, Row};

fn matching(s: &State) -> impl Iterator<Item = &Row> {
    let query = s.field.text.trim().to_lowercase();
    s.preferences
        .shown()
        .into_iter()
        .flatten()
        .filter(move |entry| {
            query.is_empty()
                || [
                    entry.group.as_str(),
                    &entry.title,
                    entry.note.as_deref().unwrap_or_default(),
                    entry.source.as_deref().unwrap_or_default(),
                    match &entry.control {
                        Control::Model { label, .. } => label,
                        _ => "",
                    },
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
        })
}

pub(super) fn keys(s: &State) -> Vec<String> {
    matching(s)
        .map(|row| format!("setting-{}", row.key))
        .collect()
}

pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let Some((_, entry)) = matching(s)
        .enumerate()
        .find(|(i, entry)| picker::highlighted(s, *i, &format!("setting-{}", entry.key)))
    else {
        return;
    };
    if !entry.writable {
        return;
    }
    let key = &entry.key;
    let target = match &entry.control {
        Control::Switch { .. } => format!("toggle-{key}"),
        Control::Choice { value, .. } => format!("choice-{key}-{value}"),
        Control::Number { value: None, .. } => format!("toggle-{key}"),
        Control::Number { .. } | Control::Text { .. } => format!("edit-{key}"),
        Control::Model { .. } => format!("change-{key}"),
    };
    tx.focus(target, false);
}

fn switch(t: Theme, key: String, title: &str, on: bool) -> El {
    let state = if on { "On" } else { "Off" };
    if on {
        t.primary(key, state)
    } else {
        t.button(key, state).border(1., t.line).h(32.)
    }
    .w(58.)
    .label(format!("{title} · {state}"))
}

fn field(t: Theme, s: &State, entry: &Row, disabled: bool, multiline: bool) -> Option<El> {
    let draft = s.preferences.drafts.get(&entry.key)?;
    let key = entry.key.clone();
    let input = text_input(&draft.edit, TextStyle::new(13.5, 450.))
        .key(format!("preference-input-{key}"))
        .label(entry.title.clone())
        .color(t.ink)
        .fill(t.bg)
        .border(1., t.line)
        .px(8.)
        .py(7.)
        .radius(7.)
        .disabled(disabled)
        .on_edit_opt(move |s: &mut State| s.preferences.drafts.get_mut(&key).map(|d| &mut d.edit));
    let submit = entry.key.clone();
    Some(if multiline {
        input.w_full().h(96.).wrap().return_inserts_newline(true)
    } else {
        input
            .single_line()
            .h(32.)
            .on_submit(move |s: &mut State, _: &mut Tx| s.save_preference(&submit))
    })
}

fn actions(t: Theme, s: &State, key: &str, disabled: bool) -> [El; 2] {
    let (save, cancel) = (key.to_owned(), key.to_owned());
    [
        t.primary(format!("save-{key}"), "Save")
            .disabled(disabled)
            .on_press(move |s: &mut State| s.save_preference(&save)),
        t.button(format!("cancel-{key}"), "Cancel")
            .disabled(s.preferences.pending.is_some())
            .on_press(move |s: &mut State| s.cancel_preference(&cancel)),
    ]
}

fn control(s: &State, t: Theme, entry: &Row, disabled: bool, line: El) -> El {
    let key = entry.key.clone();
    let opacity = if entry.writable { 1. } else { 0.65 };
    match &entry.control {
        Control::Switch { on } => {
            let on = *on;
            line.child(
                switch(t, format!("toggle-{key}"), &entry.title, on)
                    .disabled(disabled)
                    .opacity(opacity)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.toggle_preference(&key, on, false);
                        if s.preferences.warning.is_some() {
                            tx.scroll_into_view_in("preferences-scroll", "setting-confirm");
                        }
                    }),
            )
        }
        Control::Choice { value, options } => {
            let mut choices = row()
                .key(format!("choices-{key}"))
                .gap(4.)
                .flex_wrap()
                .px(8.)
                .pb(6.);
            for option in options {
                let (key, chosen) = (key.clone(), option.value.clone());
                choices = choices.child(
                    t.button(format!("choice-{key}-{chosen}"), &option.label)
                        .fill(if &option.value == value {
                            t.tint
                        } else {
                            Color::TRANSPARENT
                        })
                        // The tint alone disappears on the highlighted row, which is tinted too.
                        .border(
                            1.,
                            if &option.value == value {
                                t.accent
                            } else {
                                Color::TRANSPARENT
                            },
                        )
                        .label(format!("{} · {}", entry.title, option.label))
                        .disabled(disabled || option.disabled)
                        .opacity(if option.disabled { 0.65 } else { opacity })
                        .on_press(move |s: &mut State| s.choose_preference(&key, &chosen)),
                );
            }
            col().w_full().child(line).child(choices)
        }
        Control::Number {
            value,
            unit,
            optional,
            ..
        } => {
            let mut line = line;
            if let Some(input) = field(t, s, entry, disabled, false) {
                let [save, cancel] = actions(t, s, &key, disabled);
                line = line
                    .child(input.w(64.))
                    .child(label(unit, 12.5, 450., t.muted))
                    .child(save)
                    .child(cancel);
            } else if let Some(n) = value {
                let edit = key.clone();
                line = line.child(
                    t.button(format!("edit-{key}"), format!("{n} {unit}"))
                        .border(1., t.line)
                        .label(format!("{} · {n} {unit}", entry.title))
                        .disabled(disabled)
                        .opacity(opacity)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.edit_preference(&edit, tx)),
                );
            }
            if !optional {
                return line;
            }
            let on = value.is_some() || s.preferences.drafts.contains_key(&key);
            line.child(
                switch(t, format!("toggle-{key}"), &entry.title, on)
                    .disabled(disabled)
                    .opacity(opacity)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.switch_preference_number(&key, tx)
                    }),
            )
        }
        Control::Model {
            label: shown,
            unset,
            ..
        } => {
            let mut line = line;
            if let Some(unset) = unset {
                let clear = key.clone();
                line = line.child(
                    t.button(format!("unset-{key}"), unset)
                        .border(1., t.line)
                        .fill(t.bg)
                        .label(format!("{} · {unset}", entry.title))
                        .disabled(disabled)
                        .opacity(opacity)
                        .on_press(move |s: &mut State| s.unset_model_preference(&clear)),
                );
            }
            let open = s.preferences.choosing.as_ref().filter(|(k, _)| k == &key);
            let change = key.clone();
            line = line.child(
                t.button(
                    format!("change-{key}"),
                    if open.is_some() { "Close" } else { "Change" },
                )
                .border(1., t.line)
                .fill(t.bg)
                .label(if open.is_some() {
                    format!("Close the models for {}", entry.title)
                } else {
                    format!("Change {}", entry.title)
                })
                .disabled(disabled)
                .opacity(opacity)
                .on_press(move |s: &mut State, tx: &mut Tx| s.choose_model_preference(&change, tx)),
            );
            let current = label(shown, 12.5, 450., t.ink)
                .wrap()
                .w_full()
                .px(8.)
                .pb(6.);
            let Some((_, query)) = open else {
                return col().w_full().child(line).child(current);
            };
            col()
                .w_full()
                .child(line)
                .child(current)
                .child(model_list(s, t, entry, query))
        }
        Control::Text {
            value,
            placeholder,
            multiline,
        } => {
            let Some(input) = field(t, s, entry, disabled, *multiline) else {
                let edit = key.clone();
                let shown = if value.is_empty() {
                    label(format!("Not set · {placeholder}"), 12.5, 450., t.muted)
                } else {
                    label(value, 12.5, 450., t.ink).selectable(true)
                };
                return col()
                    .w_full()
                    .child(
                        line.child(
                            t.button(format!("edit-{key}"), "Edit")
                                .border(1., t.line)
                                .label(format!("Edit {}", entry.title))
                                .disabled(disabled)
                                .opacity(opacity)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    s.edit_preference(&edit, tx)
                                }),
                        ),
                    )
                    .child(shown.wrap().w_full().px(8.).pb(4.));
            };
            let [save, cancel] = actions(t, s, &key, disabled);
            col().w_full().gap(6.).child(line).child(
                col().w_full().gap(6.).px(8.).pb(6.).child(input).child(
                    row()
                        .w_full()
                        .gap(5.)
                        .child(spacer())
                        .child(cancel)
                        .child(save),
                ),
            )
        }
    }
}

/// The open model list of one row: a fixed height with its own scroll, so the panel stays put.
fn model_list(s: &State, t: Theme, entry: &Row, query: &rune::TextEdit) -> El {
    let key = entry.key.clone();
    let Control::Model { selection, .. } = &entry.control else {
        return el();
    };
    let matches = || {
        models::search(
            entry.control.offered(&s.providers),
            query.text.trim().to_lowercase(),
            selection.clone(),
        )
    };
    let first = matches()
        .flat_map(|(_, rows)| rows)
        .next()
        .map(|row| row.model);
    let submit = key.clone();
    let search = text_input(query, TextStyle::new(13.5, 450.))
        .key(format!("model-search-{key}"))
        .label(format!("Search models for {}", entry.title))
        .placeholder("Search models", t.muted)
        .color(t.ink)
        .fill(t.bg)
        .border(1., t.line)
        .px(8.)
        .py(7.)
        .radius(7.)
        .single_line()
        .h(32.)
        .w_full()
        .on_edit_opt(|s: &mut State| s.preferences.choosing.as_mut().map(|(_, q)| q))
        .on_submit(move |s: &mut State, _: &mut Tx| {
            if let Some(model) = &first {
                s.pick_model_preference(&submit, model)
            }
        });
    let pick = move |model: crate::protocol::Model, _: bool, s: &mut State, _: &mut Tx| {
        s.pick_model_preference(&key, &model)
    };
    let rows = models::draw(s, t, col().w_full(), matches(), false, false, pick);
    col().w_full().gap(6.).px(8.).pb(8.).child(search).child(
        col()
            .key(format!("model-list-{}", entry.key))
            .w_full()
            .h(220.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .fill(t.bg)
            .radius(7.)
            .child(rows),
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let form = &s.preferences;
    if form.rows.is_none() {
        return list.child(label("Loading server settings…", 13., 480., t.muted));
    };
    let title = s.project().map_or("This project", |p| p.title.as_str());
    let project = form.project_view.as_ref().filter(|_| form.project);
    if form.project_view.is_some() {
        list = list.child(super::storage_settings::options(
            t,
            "preferences-scope",
            if form.project {
                "project"
            } else {
                "environment"
            },
            [("environment", "All projects"), ("project", title)].into_iter(),
            form.pending.is_some(),
            |s, scope| s.preferences_scope(scope == "project"),
        ));
    }
    let scope = if project.is_some() {
        format!(
            "{} · {title} · Values this project uses.",
            s.environment_name()
        )
    } else {
        format!(
            "{} · All projects · Project overrides still apply.",
            s.environment_name()
        )
    };
    list = list.child(label(scope, 13., 470., t.muted).w_full().wrap().px(8.));
    if let Some(notice) = project.and_then(|p| p.notice.as_deref()) {
        return list.child(
            label(notice, 13., 470., t.muted)
                .key("preferences-notice")
                .w_full()
                .wrap()
                .px(8.),
        );
    }
    if let Some(error) = &form.error {
        list = list.child(
            label(error, 13., 510., t.error)
                .key("preference-error")
                .wrap()
                .w_full()
                .px(8.),
        );
    }
    let mut group = "";
    for (index, entry) in matching(s).enumerate() {
        if group != entry.group {
            group = &entry.group;
            list = list.child(
                label(group, 12., 640., t.accent)
                    .key(format!("category-{group}"))
                    .px(8.)
                    .pt(10.),
            );
        }
        let disabled = !entry.writable || !s.live || form.pending.is_some();
        let mut description = col()
            .grow(1.)
            .shrink()
            .gap(3.)
            .child(label(&entry.title, 14., 510., t.ink).wrap().w_full());
        if let Some(source) = &entry.source {
            let mut origin = row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(label(source, 12.5, 510., t.muted));
            if entry.overridden {
                let key = entry.key.clone();
                origin = origin.child(
                    t.button(format!("reset-{key}"), "Use inherited value")
                        .border(1., t.line)
                        .fill(t.bg)
                        .label(format!("{} · Use inherited value", entry.title))
                        .disabled(disabled)
                        .on_press(move |s: &mut State| s.clear_preference(&key)),
                );
            }
            description = description.child(origin);
        }
        let detail = entry
            .blocked
            .as_deref()
            .or_else(|| (!entry.writable).then_some("Read only"))
            .or(entry.note.as_deref());
        if let Some(note) = detail {
            description = description.child(label(note, 12.5, 450., t.muted).wrap().w_full());
        }
        let name = format!("setting-{}", entry.key);
        let selected = picker::highlighted(s, index, &name)
            && (s.picker_key.is_some() || !s.field.text.is_empty());
        let line = row()
            .w_full()
            .center_y()
            .gap(8.)
            .px(8.)
            .py(6.)
            .child(description);
        list = list.child(
            col()
                .key(name)
                .radius(8.)
                .fill(if selected { t.tint } else { Color::TRANSPARENT })
                .w_full()
                .child(control(s, t, entry, disabled, line)),
        );
        if form.confirming(entry)
            && let Some(warning) = &entry.confirm
        {
            let key = entry.key.clone();
            let enabled = entry.on();
            list = list.child(
                col()
                    .key("setting-confirm")
                    .w_full()
                    .padding(10.)
                    .radius(8.)
                    .fill(t.bg)
                    .gap(8.)
                    .child(label(warning, 13., 510., t.ink).wrap().w_full())
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .gap(5.)
                            .child(spacer())
                            .child(
                                t.button("cancel-preference", "Cancel")
                                    .on_press(|s: &mut State| s.preferences.warning = None),
                            )
                            .child(
                                t.primary(
                                    "apply-preference",
                                    if enabled { "Turn off" } else { "Turn on" },
                                )
                                .disabled(disabled)
                                .on_press(move |s: &mut State| {
                                    s.toggle_preference(&key, enabled, true)
                                }),
                            ),
                    ),
            );
        }
    }
    if group.is_empty() {
        list = list.child(
            label("No matching settings.", 13., 470., t.muted)
                .key("no-settings")
                .padding(8.),
        );
    }
    list
}
