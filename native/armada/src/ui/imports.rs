use super::*;
use crate::imports::{Candidate, PAGE};

fn matches(s: &State) -> impl Iterator<Item = &Candidate> {
    let filter = s.field.text.trim().to_lowercase();
    s.imports
        .scan
        .iter()
        .flat_map(|scan| &scan.rows)
        .filter(move |row| {
            filter.is_empty()
                || row.title.to_lowercase().contains(&filter)
                || row.path.to_lowercase().contains(&filter)
                || row
                    .repository
                    .as_deref()
                    .is_some_and(|name| name.to_lowercase().contains(&filter))
                || row
                    .sources
                    .iter()
                    .any(|source| source.to_lowercase().contains(&filter))
        })
}

pub(super) fn keys(s: &State) -> Vec<String> {
    matches(s)
        .take(s.imports.shown)
        .map(|row| format!("import-{}", row.index))
        .collect()
}

pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let index = matches(s)
        .take(s.imports.shown)
        .enumerate()
        .find_map(|(i, row)| {
            picker::highlighted(s, i, &format!("import-{}", row.index)).then_some(row.index)
        });
    if let Some(index) = index {
        choose(s, index, tx);
    }
}

fn choose(s: &mut State, index: usize, tx: &mut Tx) {
    if s.imports.busy() {
        return;
    }
    if let Some(done) = s.imports.done.get(&index) {
        let id = done.project_id.clone();
        if s.workspace
            .projects
            .iter()
            .any(|p| p.id == id && !p.archived)
        {
            s.new_thread(id, tx);
        }
    } else if s.workspace.can_import && s.live {
        s.imports.select(index);
    }
}

fn source_name(source: &str) -> &str {
    match source {
        "claudeAgent" => "Claude Code",
        "codex" => "Codex",
        "pi" => "Pi",
        source => source,
    }
}

fn entry(s: &State, t: Theme, position: usize, item: &Candidate) -> El {
    let index = item.index;
    let key = format!("import-{index}");
    let active = picker::highlighted(s, position, &key)
        && (s.picker_key.is_some() || !s.field.text.is_empty());
    let state = &s.imports;
    let selected = s.workspace.can_import && state.selected.contains(&index);
    let saved = state.done.get(&index);
    let mut sources = item
        .sources
        .iter()
        .map(|source| source_name(source))
        .collect::<Vec<_>>()
        .join(", ");
    if let Some(date) = &item.last_active {
        sources.push_str(" · ");
        sources.push_str(date);
    }
    if item.known {
        sources.push_str(" · Already added");
    }
    let count = if item.count == 1 {
        "1 conversation".to_owned()
    } else {
        format!("{} conversations", item.count)
    };
    let mut column = col()
        .key("candidate")
        .grow(1.)
        .shrink()
        .gap(4.)
        .child(label(&item.title, 14., 580., t.ink).w_full().truncate())
        .child(
            label(&item.path, 12.5, 440., t.muted)
                .w_full()
                .truncate()
                .help(item.path.clone()),
        )
        .child(
            label(format!("{count} · {sources}"), 12., 470., t.muted)
                .w_full()
                .wrap(),
        );
    if let Some(error) = state.failed.get(&index) {
        column = column.child(
            label(error, 12.5, 500., t.error)
                .key("import-error")
                .w_full()
                .wrap(),
        );
    }
    if let Some(result) = saved {
        let text = if result.skipped_count > 0 {
            format!(
                "{} imported · {} skipped. Scan again to retry.",
                result.imported_count, result.skipped_count
            )
        } else if result.imported_count == 0 {
            "Up to date".into()
        } else {
            format!("{} imported", result.imported_count)
        };
        column = column.child(
            label(
                text,
                12.5,
                520.,
                if result.skipped_count > 0 {
                    t.warning
                } else {
                    t.ok
                },
            )
            .key("import-result")
            .w_full()
            .wrap(),
        );
    }
    let mut line = row()
        .key(key)
        .label(format!("{} · {count}", item.title))
        .role("button")
        .focusable(true)
        .w_full()
        .center_y()
        .px(10.)
        .py(9.)
        .gap(11.)
        .radius(9.)
        .fill(if selected || active {
            t.tint
        } else {
            Color::TRANSPARENT
        })
        .border(1., if active { t.accent } else { Color::TRANSPARENT })
        .hover_fill(t.hover);
    let open = saved.is_some_and(|result| {
        s.workspace
            .projects
            .iter()
            .any(|p| p.id == result.project_id && !p.archived)
    });
    if s.workspace.can_import && saved.is_none() {
        let mut box_mark = el()
            .key("check")
            .w(18.)
            .h(18.)
            .radius(5.)
            .border(1., if selected { t.accent } else { t.muted })
            .center();
        if selected {
            box_mark = box_mark
                .fill(t.accent)
                .child(icon(&ic::CHECK, 14.).color(t.accent_ink));
        }
        line = line.child(box_mark);
    }
    line = line.child(column);
    if open {
        line = line.child(label("Open project", 13., 500., t.accent).key("open"));
    } else if state.pending.is_some_and(|(_, pending)| pending == index) {
        line = line.child(label("Importing…", 13., 500., t.accent).key("progress"));
    }
    line.disabled(
        state.busy() || !s.live || (!open && (saved.is_some() || !s.workspace.can_import)),
    )
    .on_press(move |s: &mut State, tx: &mut Tx| choose(s, index, tx))
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let state = &s.imports;
    if let Some(reason) = &state.error {
        list = list.child(
            label(reason, 13., 520., t.error)
                .key("scan-error")
                .w_full()
                .wrap()
                .padding(8.),
        );
    }
    let Some(scan) = &state.scan else {
        return if state.error.is_none() {
            list.child(
                label(
                    "Looking for Claude Code, Codex and Pi conversations…",
                    13.,
                    480.,
                    t.muted,
                )
                .padding(10.)
                .w_full()
                .wrap(),
            )
        } else {
            list
        };
    };
    if scan.truncated {
        list = list.child(
            label(
                "This scan reached its limit. Some projects may be missing.",
                13.,
                490.,
                t.warning,
            )
            .key("scan-cut")
            .wrap()
            .w_full(),
        );
    }
    if scan.rows.is_empty() {
        return list.child(
            label(
                "No projects found. Check that the agent you used is enabled in Providers.",
                13.,
                490.,
                t.muted,
            )
            .w_full()
            .wrap()
            .padding(10.),
        );
    }
    let mut rows = matches(s).peekable();
    if rows.peek().is_none() {
        return list.child(label("No matching projects.", 13., 490., t.muted).padding(10.));
    }
    let mut group = None;
    for (i, item) in rows.by_ref().take(state.shown).enumerate() {
        if group != item.repository.as_ref() {
            group = item.repository.as_ref();
            if let Some(name) = group {
                list = list.child(
                    label(name, 13., 560., t.muted)
                        .key(format!("repo-{}", item.index))
                        .padding(8.)
                        .w_full()
                        .truncate(),
                );
            }
        }
        list = list.child(entry(s, t, i, item));
    }
    if rows.next().is_some() {
        list = list.child(
            t.button("import-more", "Show more projects")
                .on_press(|s: &mut State| s.imports.shown += PAGE),
        );
    }
    list
}

pub(super) fn footer(s: &State, t: Theme) -> El {
    let form = &s.imports;
    let busy = form.busy();
    let mut footer = col()
        .key("import-footer")
        .w_full()
        .gap(8.)
        .child(t.separator());
    let summary = if !s.workspace.can_import {
        "This connection can review projects but cannot import history.".into()
    } else if !form.done.is_empty() || !form.failed.is_empty() {
        let total: u64 = form.done.values().map(|row| row.imported_count).sum();
        let projects = form.done.len();
        let mut summary = format!(
            "{projects} project{} complete · {total} conversation{} imported",
            if projects == 1 { "" } else { "s" },
            if total == 1 { "" } else { "s" },
        );
        if !form.failed.is_empty() {
            summary.push_str(&format!(" · {} failed", form.failed.len()));
        }
        summary
    } else {
        format!(
            "{} · Last 30 days · Messages only · Up to 100 conversations per project",
            s.environment_name()
        )
    };
    footer = footer.child(label(summary, 12.5, 460., t.muted).w_full().wrap());
    let mut actions = row()
        .key(if busy {
            "import-progress"
        } else {
            "import-actions"
        })
        .w_full()
        .center_y()
        .gap(5.);
    if busy {
        return footer.child(
            actions
                .child(label(
                    format!("{} remaining", form.queue.len() + 1),
                    13.,
                    490.,
                    t.muted,
                ))
                .child(spacer())
                .child(
                    t.button("stop-imports", "Stop after this project")
                        .border(1., t.line)
                        .disabled(form.queue.is_empty())
                        .on_press(|s: &mut State| s.imports.queue.clear()),
                ),
        );
    }
    if form.scan.is_some() || form.error.is_some() {
        actions = actions.child(
            t.button("scan-projects", "Scan again")
                .disabled(!s.live)
                .on_press(State::show_imports),
        );
    }
    if s.workspace.can_import && form.scan.as_ref().is_some_and(|scan| !scan.rows.is_empty()) {
        let hint =
            "Select new Git projects active in the past 30 days with at least three conversations.";
        actions = actions
            .child(
                t.button("recent-projects", "Choose recent")
                    .help(hint)
                    .on_press(|s: &mut State| s.imports.recent()),
            )
            .child(
                t.button("clear-imports", "Clear")
                    .disabled(form.selected.is_empty())
                    .on_press(|s: &mut State| s.imports.selected.clear()),
            );
    }
    actions = actions.child(spacer());
    if form.selected.is_empty() || !s.workspace.can_import {
        actions = actions.child(
            t.button("close-imports", "Done")
                .border(1., t.line)
                .on_press(panels::close),
        );
    } else {
        let count = form.selected.len();
        let title = if count == 1 {
            "Import 1 project".into()
        } else {
            format!("Import {count} projects")
        };
        actions = actions.child(
            t.primary("start-imports", title)
                .disabled(!s.live)
                .on_press(State::start_imports),
        );
    }
    footer.child(actions)
}
