use super::*;
use crate::storage_settings::{Cleanup, Control, ProjectRules, Report, Rule, Rules, ago};

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn heading(t: Theme, key: &str, title: &str) -> El {
    label(title, 12., 640., t.accent).key(key).px(8.).pt(12.)
}

fn days(n: u32) -> String {
    format!("{n} {}", if n == 1 { "day" } else { "days" })
}

fn switch(t: Theme, key: String, name: &str, on: bool) -> El {
    let state = if on { "On" } else { "Off" };
    if on {
        t.primary(key, state)
    } else {
        t.button(key, state).border(1., t.line).h(32.)
    }
    .w(58.)
    .label(format!("{state} · {name}"))
}

/// A row of choices, such as a panel's scope switch.
pub(super) fn options<'a>(
    t: Theme,
    key: &str,
    selected: &str,
    choices: impl Iterator<Item = (&'a str, &'a str)>,
    disabled: bool,
    press: fn(&mut State, &str),
) -> El {
    let mut line = row()
        .key(format!("{key}-options"))
        .gap(4.)
        .center_y()
        .px(8.);
    for (value, title) in choices {
        let value = value.to_owned();
        let chosen = value == selected;
        line = line.child(
            t.button(format!("{key}-{value}"), title)
                .fill(if chosen { t.tint } else { Color::TRANSPARENT })
                // The tint alone disappears on a highlighted row, which is tinted too.
                .border(1., if chosen { t.accent } else { Color::TRANSPARENT })
                .disabled(disabled)
                .on_press(move |s: &mut State| press(s, &value)),
        );
    }
    line
}

fn rule_row(s: &State, t: Theme, rule: &Rule) -> El {
    let storage = &s.storage;
    let editable = storage.writable() && rule.locked.is_none();
    let disabled = !editable || !s.live || storage.pending.is_some();
    let mut text = col()
        .grow(1.)
        .shrink()
        .gap(3.)
        .child(label(&rule.title, 14., 510., t.ink).wrap().w_full());
    if !rule.description.is_empty() {
        text = text.child(
            label(&rule.description, 12.5, 450., t.muted)
                .wrap()
                .w_full(),
        );
    }
    if let Some(locked) = &rule.locked {
        text = text.child(label(locked, 12.5, 450., t.muted).wrap().w_full());
    }
    let key = rule.key.clone();
    let line = row()
        .key(format!("storage-rule-{key}"))
        .w_full()
        .center_y()
        .gap(8.)
        .px(8.)
        .py(6.)
        .child(text);
    match &rule.control {
        Control::Switch { on } => line.child(
            switch(t, format!("storage-toggle-{key}"), &rule.title, *on)
                .disabled(disabled)
                .opacity(if editable { 1. } else { 0.65 })
                .on_press(move |s: &mut State, tx: &mut Tx| s.toggle_storage_rule(&key, tx)),
        ),
        Control::Days { days: saved } => {
            let draft = storage.drafts.get(&rule.key);
            let mut line = line;
            if let Some(draft) = draft {
                let (submit, save, cancel) = (key.clone(), key.clone(), key.clone());
                line = line
                    .child(
                        text_input(draft, TextStyle::new(13.5, 450.))
                            .key(format!("storage-days-{key}"))
                            .single_line()
                            .label(format!("{} in days", rule.title))
                            .color(t.ink)
                            .fill(t.bg)
                            .border(1., t.line)
                            .h(32.)
                            .w(64.)
                            .px(8.)
                            .py(7.)
                            .radius(7.)
                            .disabled(disabled)
                            .on_edit_opt(move |s: &mut State| s.storage.drafts.get_mut(&key))
                            .on_submit(move |s: &mut State, _: &mut Tx| {
                                s.save_storage_days(&submit)
                            }),
                    )
                    .child(label("days", 12.5, 450., t.muted))
                    .child(
                        t.primary(format!("storage-save-{save}"), "Save")
                            .disabled(disabled)
                            .on_press(move |s: &mut State| s.save_storage_days(&save)),
                    )
                    .child(
                        t.button(format!("storage-cancel-{cancel}"), "Cancel")
                            .disabled(storage.pending.is_some())
                            .on_press(move |s: &mut State| {
                                s.storage.drafts.remove(&cancel);
                                s.storage.error = None;
                            }),
                    );
            } else if let Some(n) = saved {
                let edit = rule.key.clone();
                line = line.child(
                    t.button(format!("storage-edit-{edit}"), days(*n))
                        .label(format!("{} · {}", days(*n), rule.title))
                        .disabled(disabled)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.edit_storage_days(&edit, tx)),
                );
            }
            let toggle = rule.key.clone();
            line.child(
                switch(
                    t,
                    format!("storage-toggle-{toggle}"),
                    &rule.title,
                    saved.is_some() || draft.is_some(),
                )
                .disabled(disabled)
                .opacity(if editable { 1. } else { 0.65 })
                .on_press(move |s: &mut State, tx: &mut Tx| s.toggle_storage_rule(&toggle, tx)),
            )
        }
        Control::Choice {
            value,
            options: choices,
        } => col()
            .key(format!("storage-choice-{key}"))
            .w_full()
            .child(line)
            .child(options(
                t,
                &format!("storage-{key}"),
                value,
                choices.iter().map(|c| (c.value.as_str(), c.label.as_str())),
                disabled,
                |s, value| s.choose_storage("worktreeKeepWhen", value),
            )),
    }
}

fn rules(s: &State, t: Theme, rules: &Rules, mut list: El) -> El {
    if let Some(notice) = &rules.notice {
        return list.child(hint(t, notice).key("storage-notice").px(8.));
    }
    for rule in &rules.rules {
        list = list.child(rule_row(s, t, rule));
    }
    if rules.advanced.is_empty() {
        return list;
    }
    let open = s.storage.advanced;
    list = list.child(
        row()
            .key("storage-advanced")
            .role("button")
            .focusable(true)
            .label("Advanced")
            .center_y()
            .gap(6.)
            .px(8.)
            .h(30.)
            .radius(6.)
            .hover_fill(t.hover)
            .child(
                icon(
                    if open {
                        &ic::CHEVRON_DOWN
                    } else {
                        &ic::CHEVRON_RIGHT
                    },
                    13.,
                )
                .color(t.muted),
            )
            .child(label("Advanced", 12.5, 560., t.muted))
            .on_press(|s: &mut State| s.storage.advanced = !s.storage.advanced),
    );
    if open {
        for rule in &rules.advanced {
            list = list.child(rule_row(s, t, rule));
        }
    }
    list
}

fn project(s: &State, t: Theme, project: &ProjectRules, mut list: El) -> El {
    list = list.child(heading(t, "storage-worktrees", "Worktree cleanup"));
    if let Some(notice) = &project.rules.notice {
        return list.child(hint(t, notice).key("storage-notice").px(8.));
    }
    let editable = s.storage.writable() && project.mode_locked.is_none();
    let mut text = col()
        .grow(1.)
        .shrink()
        .gap(3.)
        .child(
            label("Automatic worktree cleanup", 14., 510., t.ink)
                .wrap()
                .w_full(),
        )
        .child(
            label(&project.mode_note, 12.5, 450., t.muted)
                .wrap()
                .w_full(),
        );
    if let Some(locked) = &project.mode_locked {
        text = text.child(label(locked, 12.5, 450., t.muted).wrap().w_full());
    }
    list = list
        .child(row().key("storage-mode").w_full().px(8.).py(6.).child(text))
        .child(options(
            t,
            "storage-mode",
            &project.mode,
            [("inherit", "Inherit"), ("off", "Off"), ("custom", "Custom")].into_iter(),
            !editable || !s.live || s.storage.pending.is_some(),
            State::storage_mode,
        ));
    rules(s, t, &project.rules, list)
}

fn report(s: &State, t: Theme, report: &Report, mut list: El) -> El {
    let open = s.storage.last_run;
    list = list.child(
        row()
            .key("storage-last-run")
            .role("button")
            .focusable(true)
            .label(format!("Last run {}", report.summary))
            .w_full()
            .center_y()
            .gap(6.)
            .px(8.)
            .h(30.)
            .radius(6.)
            .hover_fill(t.hover)
            .child(
                icon(
                    if open {
                        &ic::CHEVRON_DOWN
                    } else {
                        &ic::CHEVRON_RIGHT
                    },
                    13.,
                )
                .color(t.muted),
            )
            .child(label("Last run", 12.5, 560., t.muted))
            .child(
                label(&report.summary, 12.5, 430., t.muted)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
            .on_press(|s: &mut State| s.storage.last_run = !s.storage.last_run),
    );
    if !open {
        return list;
    }
    for (index, entry) in report.entries.iter().enumerate() {
        let mut detail = col()
            .grow(1.)
            .shrink()
            .gap(3.)
            .child(
                label(&entry.title, 13.5, 510., t.ink)
                    .wrap()
                    .w_full()
                    .selectable(true),
            )
            .child(
                label(
                    &entry.reason,
                    12.5,
                    450.,
                    if entry.failed { t.error } else { t.muted },
                )
                .wrap()
                .w_full(),
            );
        for (name, value) in [
            ("Project", &entry.project),
            ("Folder", &entry.folder),
            ("Thread", &entry.thread),
        ] {
            if let Some(value) = value {
                detail = detail.child(
                    label(format!("{name}: {value}"), 12., 430., t.muted)
                        .wrap()
                        .w_full()
                        .selectable(true),
                );
            }
        }
        let mut line = row()
            .key(format!("storage-entry-{index}"))
            .w_full()
            .gap(8.)
            .px(8.)
            .py(5.)
            .child(detail);
        if let Some(size) = &entry.size {
            line = line.child(label(size, 12., 450., t.muted));
        }
        list = list.child(line);
    }
    if let Some(note) = &report.note {
        list = list.child(hint(t, note).key("storage-report-note").px(8.));
    }
    list
}

fn cleanup(s: &State, t: Theme, cleanup: &Cleanup, mut list: El) -> El {
    let storage = &s.storage;
    let running = storage.running.is_some();
    let status = match (&cleanup.note, cleanup.finished_at) {
        (Some(note), _) => note.clone(),
        (None, Some(at)) => format!("Last run {}. {}", ago(at), cleanup.detail),
        (None, None) => cleanup.detail.clone(),
    };
    let (status, color) = if storage.confirming {
        (
            format!(
                "Delete what your cleanup rules match on {} now? Removed worktrees, browser artifacts and logs can't be restored.",
                s.environment_name()
            ),
            t.ink,
        )
    } else {
        (status, t.muted)
    };
    let mut line = row()
        .key("storage-run")
        .w_full()
        .center_y()
        .gap(8.)
        .px(8.)
        .py(6.)
        .child(
            col()
                .grow(1.)
                .shrink()
                .gap(3.)
                .child(label("Delete now", 14., 510., t.ink))
                .child(label(status, 12.5, 450., color).wrap().w_full()),
        );
    line = if storage.confirming {
        // Cancel sits where the first press landed, so a double click does not delete.
        line.child(
            t.primary("storage-confirm-run", "Delete now")
                .disabled(!s.live)
                .on_press(State::run_storage_cleanup),
        )
        .child(
            t.button("storage-cancel-run", "Cancel")
                .on_press(|s: &mut State| s.storage.confirming = false),
        )
    } else {
        line.child(
            t.button(
                "storage-delete-now",
                if running { "Deleting…" } else { "Delete now" },
            )
            .border(1., t.line)
            .disabled(running || !cleanup.has_rules || !cleanup.allowed || !s.live)
            .on_press(State::run_storage_cleanup),
        )
    };
    list = list
        .child(heading(t, "storage-cleanup", "Cleanup"))
        .child(line);
    match &cleanup.report {
        Some(last) => report(s, t, last, list),
        None => list,
    }
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let storage = &s.storage;
    let Some(view) = &storage.view else {
        return list.child(hint(t, "Loading storage settings…").padding(8.));
    };
    list = list.child(
        hint(
            t,
            format!(
                "{} · Cleanup runs on this environment.",
                s.environment_name()
            ),
        )
        .px(8.),
    );
    if let Some(reason) = &view.reason {
        list = list.child(hint(t, reason).key("storage-reason").px(8.));
    }
    if let Some(error) = &storage.error {
        list = list.child(
            label(error, 13., 500., t.error)
                .key("storage-error")
                .w_full()
                .wrap()
                .px(8.),
        );
    }
    if let Some(project) = &view.project {
        let title = s.project().map_or("This project", |p| p.title.as_str());
        list = list.child(options(
            t,
            "storage-scope",
            if storage.project {
                "project"
            } else {
                "environment"
            },
            [("environment", "All projects"), ("project", title)].into_iter(),
            storage.pending.is_some(),
            |s, scope| s.storage_scope(scope == "project"),
        ));
        if storage.project {
            return self::project(s, t, project, list);
        }
    }
    list = list.child(heading(t, "storage-worktrees", "Worktree cleanup"));
    list = rules(s, t, &view.environment, list);
    list = list.child(heading(t, "storage-artifacts", "Artifacts and logs"));
    if let Some(notice) = &view.environment.notice {
        list = list.child(hint(t, notice).px(8.));
    }
    for rule in &view.environment.retention {
        list = list.child(rule_row(s, t, rule));
    }
    if let Some(state) = &view.cleanup {
        list = cleanup(s, t, state, list);
    }
    if let Some(database) = &view.database {
        list = list
            .child(heading(
                t,
                "storage-database",
                "Reclaim freed database space",
            ))
            .child(hint(t, &database.note).px(8.))
            .child(
                label(&database.command, 12.5, 430., t.ink)
                    .font(TextStyle::new(12.5, 430.).lh(19.).mono())
                    .key("storage-database-command")
                    .fill(t.side)
                    .padding(8.)
                    .radius(6.)
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        if let Some(failure) = &database.failure {
            list = list.child(hint(t, failure).px(8.));
        }
    }
    list
}
