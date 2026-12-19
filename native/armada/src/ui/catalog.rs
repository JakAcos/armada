use super::*;
use crate::completion::Entry;

static SLIDERS: Icon = Icon {
    name: "model-options",
    view: 20.,
    body: r#"<path d="M2 6h7m4 0h5m-16 8h4m4 0h8M13 6a2 2 0 1 1-4 0 2 2 0 1 1 4 0M10 14a2 2 0 1 1-4 0 2 2 0 1 1 4 0" fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="1.6"/>"#,
};
static SLASH: Icon = Icon {
    name: "commands",
    view: 20.,
    body: r#"<rect x="2" y="2" width="16" height="16" rx="4" stroke="currentColor" fill="none" stroke-width="1.5"/><path d="M8 14l4-8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>"#,
};

pub(super) fn controls(s: &State, t: Theme, mut controls: El, available: f32) -> El {
    if !s.catalog.traits.is_empty() {
        let button = if available < 610. || s.busy() {
            t.tool("traits", "Model options", &SLIDERS)
        } else {
            t.chip("traits", s.catalog.summary(), &SLIDERS)
                .max_w(132.)
                .shrink()
        };
        controls = controls.child(button.on_press(|s: &mut State| s.toggle(Panel::Traits)));
    }
    if !s.busy() {
        controls = controls.child(t.tool("commands", "Commands and skills", &SLASH).on_press(
            |s: &mut State, tx: &mut Tx| {
                s.toggle(Panel::Commands);
                tx.focus("panel-field", false);
            },
        ));
    }
    controls
}

fn hint(t: Theme, body: &str) -> El {
    label(body, 12.5, 430., t.muted)
        .wrap()
        .w_full()
        .px(8.)
        .py(3.)
}

fn entry(t: Theme, item: &Entry, key: String, selected: bool) -> El {
    let insert = item.insert.clone();
    let title = item.label.as_deref().unwrap_or(&insert);
    let mut button = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .w_full()
        .h(32.)
        .center_y()
        .gap(10.)
        .px(9.)
        .radius(7.)
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .child(
            label(title, 13., 550., if selected { t.accent } else { t.ink })
                .max_w(if item.label.is_some() { 450. } else { 210. })
                .shrink()
                .truncate(),
        );
    if let Some(detail) = &item.description {
        button = button.child(label(detail, 12., 430., t.muted).shrink().truncate());
    }
    button.on_press(move |s: &mut State, tx: &mut Tx| s.insert_command(&insert, tx))
}

fn key(item: &Entry) -> String {
    format!("insert-{}", item.insert)
}

pub(super) fn keys(s: &State) -> Vec<String> {
    s.commands(s.field.text.trim())
        .map(|item| key(&item))
        .collect()
}

pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let choice = s
        .commands(s.field.text.trim())
        .enumerate()
        .find(|(index, item)| picker::highlighted(s, *index, &key(item)));
    if let Some((_, item)) = choice {
        s.insert_command(&item.insert, tx);
    }
}

pub(super) fn commands(s: &State, t: Theme, mut list: El) -> El {
    let mut empty = true;
    for (index, item) in s.commands(s.field.text.trim()).enumerate() {
        let key = key(&item);
        let selected = picker::highlighted(s, index, &key);
        list = list.child(entry(t, &item, key, selected));
        empty = false;
    }
    if s.catalog.scanning {
        list = list.child(hint(t, "Checking this workspace…"));
    } else if empty {
        list = list.child(hint(
            t,
            "No matching commands or skills for this workspace.",
        ));
    }
    list
}

pub(super) fn suggestions(s: &State, t: Theme, composer: El) -> El {
    let mut composer = composer;
    if s.draft.fresh.is_some() {
        composer = composer.child(
            row()
                .key("fresh-context")
                .w_full()
                .center_y()
                .child(
                    hint(
                        t,
                        "Your next message starts a fresh session. Earlier messages stay visible.",
                    )
                    .shrink(),
                )
                .child(
                    t.button("cancel-fresh", "Cancel")
                        .on_press(|s: &mut State| s.draft.fresh = None),
                ),
        );
    }
    if s.suggestion.expanding() {
        return composer.child(
            row()
                .key("expanding-skill")
                .w_full()
                .center_y()
                .child(hint(t, "Reading skill…").shrink())
                .child(
                    t.button("cancel-skill", "Cancel")
                        .on_press(State::cancel_completions),
                ),
        );
    }
    let entries = s.suggestions();
    if entries.is_empty() {
        return composer;
    }
    let mut menu = col().key("suggestions").w_full().gap(2.);
    let selected = s.suggestion.index.min(entries.len() - 1);
    let offset = selected.saturating_sub(4);
    for (index, item) in entries.into_iter().enumerate().skip(offset).take(5) {
        menu = menu.child(entry(
            t,
            &item,
            format!("command-{index}"),
            index == selected,
        ));
    }
    composer
        .child(menu)
        .child(el().key("suggestions-divider").w_full().h(1.).fill(t.line))
}

pub(super) fn traits(s: &State, t: Theme, mut list: El) -> El {
    let task = s.panel == Panel::Tasks;
    let (model, catalog) = if task {
        (s.tasks.form.model_selection.clone(), &s.tasks.catalog)
    } else {
        (s.model(), &s.catalog)
    };
    let select = if task {
        State::task_option
    } else {
        State::select_option
    };
    if catalog.traits.is_empty() {
        return list.child(hint(
            t,
            if catalog.scanning {
                "Checking model options…"
            } else {
                "This model has no configurable options."
            },
        ));
    }
    for control in &catalog.traits {
        let mut title = row()
            .w_full()
            .h(30.)
            .center_y()
            .px(8.)
            .child(label(&control.name, 13., 620., t.ink))
            .child(spacer());
        if model
            .as_ref()
            .is_some_and(|m| m.options.iter().any(|o| o.id == control.id))
        {
            let id = control.id.clone();
            title = title.child(
                t.button(format!("reset-{id}"), "Reset")
                    .on_press(move |s: &mut State| select(s, &id, None)),
            );
        }
        list = list.child(title);
        if control.mode {
            list = list.child(
                label(
                    "The provider’s mode can change which actions require approval.",
                    12.5,
                    520.,
                    t.warning,
                )
                .w_full()
                .wrap()
                .px(8.),
            );
        }
        if let Some(description) = &control.description {
            list = list.child(hint(t, description));
        }
        for (index, choice) in control.choices.iter().enumerate() {
            let id = control.id.clone();
            let value = choice.id.clone();
            let selected = Some(&value) == control.value.as_ref();
            let mut button = row()
                .key(format!("option-{id}-{index}"))
                .role("button")
                .label(&choice.label)
                .focusable(true)
                .w_full()
                .h(33.)
                .center_y()
                .gap(8.)
                .px(10.)
                .radius(7.)
                .fill(if selected { t.tint } else { Color::TRANSPARENT })
                .hover_fill(t.hover)
                .child(
                    label(
                        &choice.label,
                        13.,
                        510.,
                        if selected { t.accent } else { t.ink },
                    )
                    .truncate()
                    .max_w(236.),
                );
            if let Some(description) = &choice.description {
                button = button.child(label(description, 12., 430., t.muted).shrink().truncate());
            }
            button = button.child(spacer());
            if selected {
                button = button.child(icon(&ic::CHECK, 16.).color(t.accent))
            }
            list = list
                .child(button.on_press(move |s: &mut State| select(s, &id, Some(value.clone()))));
        }
    }
    list.child(
        t.primary("traits-done", "Done")
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if task {
                    s.task_back(tx);
                    return;
                }
                s.close_panel();
                tx.focus("composer", false);
            }),
    )
}
