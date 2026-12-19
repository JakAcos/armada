use super::*;

fn matching(s: &State) -> impl Iterator<Item = &crate::preferences::Row> {
    let query = s.field.text.trim().to_lowercase();
    s.preferences.rows.iter().flatten().filter(move |entry| {
        query.is_empty()
            || [
                entry.group.as_str(),
                &entry.title,
                entry.note.as_deref().unwrap_or_default(),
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
    if let Some((_, entry)) = matching(s)
        .enumerate()
        .find(|(i, entry)| picker::highlighted(s, *i, &format!("setting-{}", entry.key)))
        && entry.writable
    {
        tx.focus(format!("toggle-{}", entry.key), false);
    }
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let form = &s.preferences;
    if form.rows.is_none() {
        return list.child(label("Loading server settings…", 13., 480., t.muted));
    };
    list = list.child(
        label(
            format!("{} · Project overrides still apply.", s.environment_name()),
            13.,
            470.,
            t.muted,
        )
        .w_full()
        .wrap()
        .px(8.),
    );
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
        let key = entry.key.clone();
        let enabled = entry.enabled;
        let disabled = !entry.writable || !s.live || form.pending.is_some();
        let mut description = col()
            .grow(1.)
            .shrink()
            .gap(3.)
            .child(label(&entry.title, 14., 510., t.ink).wrap().w_full());
        let detail = entry
            .blocked
            .as_deref()
            .or_else(|| (!entry.writable).then_some("Read only"))
            .or(entry.note.as_deref());
        if let Some(note) = detail {
            description = description.child(label(note, 12.5, 450., t.muted).wrap().w_full());
        }
        let button = if enabled {
            t.primary(format!("toggle-{key}"), "On")
        } else {
            t.button(format!("toggle-{key}"), "Off")
                .border(1., t.line)
                .h(32.)
        }
        .w(58.)
        .label(format!(
            "{} · {}",
            entry.title,
            if enabled { "On" } else { "Off" }
        ))
        .disabled(disabled)
        .opacity(if entry.writable { 1. } else { 0.65 })
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.toggle_preference(&key, enabled, false);
            if s.preferences.warning.is_some() {
                tx.scroll_into_view_in("preferences-scroll", "setting-confirm");
            }
        });
        let name = format!("setting-{}", entry.key);
        let selected = picker::highlighted(s, index, &name)
            && (s.picker_key.is_some() || !s.field.text.is_empty());
        list = list.child(
            row()
                .key(name)
                .radius(8.)
                .fill(if selected { t.tint } else { Color::TRANSPARENT })
                .w_full()
                .center_y()
                .gap(12.)
                .px(8.)
                .py(6.)
                .child(description)
                .child(button),
        );
        if form.confirming(entry)
            && let Some(warning) = &entry.confirm
        {
            let key = entry.key.clone();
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
