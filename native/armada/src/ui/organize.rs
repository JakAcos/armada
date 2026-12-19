use super::panels::line;
use super::*;
use crate::library::{Organizer, Page};
use rune::TextEdit;
use std::collections::{BTreeSet, HashSet};

fn field(
    value: &TextEdit,
    t: Theme,
    name: &'static str,
    edit: fn(&mut Organizer) -> &mut TextEdit,
    send: fn(&mut State),
) -> El {
    text_input(value, TextStyle::new(13.5, 440.))
        .key(name)
        .label(name)
        .single_line()
        .placeholder(name, t.muted)
        .grow(1.)
        .w(0.)
        .min_w(0.)
        .h(34.)
        .py(8.)
        .px(10.)
        .radius(7.)
        .color(t.ink)
        .border(1., t.line)
        .fill(t.bg)
        .on_edit(move |s: &mut State| edit(&mut s.library.organizer))
        .on_submit(move |s: &mut State, _| send(s))
}

fn heading(t: Theme, title: &str) -> El {
    label(title, 12.5, 590., t.muted).w_full().pt(8.).pb(5.)
}

fn labels(s: &State, t: Theme, mut list: El) -> El {
    let Some(thread) = s.thread() else {
        return list;
    };
    let f = &s.library.organizer;
    let pending = f.pending.is_some();
    list = list.child(heading(t, "Tags")).child(
        row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(field(
                &f.tag,
                t,
                "Add a tag",
                |f| &mut f.tag,
                State::add_tag,
            ))
            .child(
                t.primary("add-tag", "Add")
                    .disabled(pending)
                    .on_press(State::add_tag),
            ),
    );
    let query = f.tag.text.trim().to_lowercase();
    let mut tags = BTreeSet::new();
    let mut groups = Vec::new();
    let mut asleep = HashSet::new();
    let mut seen = HashSet::new();
    let mut awake = HashSet::new();
    for row in &s.workspace.threads {
        if row.hidden {
            continue;
        }
        for tag in &row.tags {
            if !thread.tags.contains(tag) && tag.to_lowercase().contains(&query) {
                tags.insert(tag);
            }
        }
        if let Some(group) = &row.group
            && !row.archived
            && row.listed != Some(false)
        {
            if row.snoozed_until.is_none() && !row.settled {
                awake.insert(&group.id);
            } else if row.snoozed_until.is_some() {
                asleep.insert(&group.id);
            }
            if seen.insert(&group.id) {
                groups.push(group);
            }
        }
    }
    for (index, tag) in thread
        .tags
        .iter()
        .chain(tags.into_iter().take(6))
        .enumerate()
    {
        let picked = index < thread.tags.len();
        let tag = tag.clone();
        list = list.child(
            line(t, format!("tag-{index}"), format!("#{tag}"), picked)
                .disabled(pending)
                .on_press(move |s: &mut State| s.tag_thread(&tag, !picked)),
        );
    }
    let groups_on = s.workspace.groups;
    let mut controls = row()
        .w_full()
        .center_y()
        .child(label("Thread groups", 13.5, 600., t.ink))
        .child(spacer());
    if s.workspace.configure {
        controls = controls.child(
            t.button(
                "enable-groups",
                if groups_on {
                    "Disable on server"
                } else {
                    "Enable on server"
                },
            )
            .disabled(pending)
            .on_press(move |s: &mut State| s.change_groups(!groups_on)),
        );
    }
    list = list.child(t.separator()).child(controls).child(
        label(
            if groups_on {
                "Joining a snoozed group can snooze this thread too. Disabling groups keeps memberships."
            } else {
                "Grouping is off for all clients connected to this server."
            },
            12.5,
            430.,
            t.muted,
        )
        .w_full()
        .wrap()
        .pb(6.),
    );
    if !groups_on {
        return list;
    }
    list = list.child(
        row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(field(
                &f.group,
                t,
                "New group name",
                |f| &mut f.group,
                State::new_group,
            ))
            .child(
                t.primary("add-group", "Create")
                    .disabled(pending)
                    .on_press(State::new_group),
            ),
    );
    if thread.group.is_some() {
        list = list.child(
            line(t, "ungroup", "Remove from group", false)
                .disabled(pending)
                .on_press(|s: &mut State| s.join_group(None)),
        );
    }
    groups.sort_by_key(|g| g.name.to_lowercase());
    for group in groups {
        let picked = thread.group.as_ref().is_some_and(|g| g.id == group.id);
        let title = if asleep.contains(&group.id) && !awake.contains(&group.id) {
            format!("{}  ·  Snoozed", group.name)
        } else {
            group.name.clone()
        };
        let group = group.clone();
        list = list.child(
            line(t, format!("join-{}", group.id), title, picked)
                .disabled(pending || picked)
                .on_press(move |s: &mut State| s.join_group(Some(group.clone()))),
        );
    }
    list
}

fn snooze(s: &State, t: Theme, mut list: El) -> El {
    let Some(thread) = s.thread() else {
        return list;
    };
    let f = &s.library.organizer;
    let pending = f.pending.is_some();
    if thread.snoozed_until.is_some() {
        list = list.child(
            t.primary("wake-now", "Wake now")
                .disabled(pending)
                .on_press(|s: &mut State| s.thread_action("unsnooze")),
        );
    }
    if !thread.can_snooze {
        return list.child(
            label(
                "Respond to pending requests before snoozing.",
                13.,
                480.,
                t.warning,
            )
            .wrap(),
        );
    }
    for preset in &f.presets {
        let mut choice = json!(preset);
        choice["mode"] = json!("preset");
        list = list.child(
            row()
                .key(format!("snooze-{}", preset.id))
                .w_full()
                .h(35.)
                .radius(7.)
                .px(10.)
                .center_y()
                .role("button")
                .focusable(true)
                .label(&preset.label)
                .hover_fill(t.hover)
                .child(label(&preset.label, 13.5, 510., t.ink))
                .child(spacer())
                .child(label(&preset.when_label, 12.5, 460., t.muted))
                .disabled(pending)
                .on_press(move |s: &mut State| s.snooze(choice.clone())),
        );
    }
    let mut duration = row().w_full().center_y().gap(4.).child(field(
        &f.amount,
        t,
        "Amount",
        |f| &mut f.amount,
        State::snooze_for,
    ));
    for (unit, name) in Organizer::UNITS.iter().enumerate() {
        duration = duration.child(
            t.button(*name, *name)
                .fill(if unit == f.unit {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| s.library.organizer.unit = unit),
        );
    }
    list.child(t.separator())
        .child(heading(t, "For a duration"))
        .child(
            duration.child(
                t.primary("snooze-for", "Snooze")
                    .disabled(pending)
                    .on_press(State::snooze_for),
            ),
        )
        .child(heading(t, "Until a local date and time"))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(field(
                    &f.date,
                    t,
                    "YYYY-MM-DD",
                    |f| &mut f.date,
                    State::snooze_until,
                ))
                .child(field(
                    &f.time,
                    t,
                    "HH:MM",
                    |f| &mut f.time,
                    State::snooze_until,
                ))
                .child(
                    t.primary("snooze-until", "Snooze")
                        .disabled(pending)
                        .on_press(State::snooze_until),
                ),
        )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let Some(thread) = s.thread() else {
        return list.child(label(
            "This thread is no longer available.",
            13.,
            480.,
            t.muted,
        ));
    };
    let f = &s.library.organizer;
    list = list.child(
        label(&thread.title, 13.5, 540., t.ink)
            .w_full()
            .wrap()
            .max_lines(2)
            .pb(6.),
    );
    if let Some(error) = &f.error {
        list = list.child(
            label(error, 12.5, 480., t.error)
                .key("organize-error")
                .w_full()
                .wrap(),
        );
    }
    if !s.live || !s.workspace.operate {
        return list.child(
            label(
                "You cannot edit this thread on this connection.",
                13.,
                480.,
                t.muted,
            )
            .wrap(),
        );
    }
    match f.page {
        Page::Labels=>labels(s,t,list),
        Page::Snooze=>snooze(s,t,list),
        Page::Delete=>list.child(label("This permanently removes the conversation and its draft. Project files and the worktree stay on disk.",13.,460.,t.muted).w_full().wrap())
            .child(row().w_full().center_y().pt(10.).gap(8.).child(spacer())
            .child(t.button("cancel-delete","Cancel").on_press(State::close_panel))
            .child(t.primary("confirm-delete","Delete conversation").fill(t.error)
                .hover_fill(t.error.alpha(0.84))
                .disabled(s.busy()||s.sending()||f.pending.is_some())
                .on_press(State::delete_thread))),
    }
}
