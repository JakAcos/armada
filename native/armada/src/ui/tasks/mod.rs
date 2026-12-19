mod editor;
mod webhook;
use super::*;
use crate::tasks::{Action, Form, Page, Snapshot, Task};
use rune::TextEdit;

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 12.5, 450., t.muted).w_full().wrap()
}
fn heading(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 610., t.ink).w_full().wrap().pt(5.)
}
fn warn(t: Theme, body: impl Into<String>) -> El {
    label(body, 12.5, 480., t.warning).w_full().wrap()
}
fn section(t: Theme) -> El {
    col().w_full().gap(6.).padding(12.).radius(9.).fill(t.side)
}
fn nav(t: Theme, page: Page, title: impl Into<String>) -> El {
    panels::line(t, page.title(), title, false).on_press(move |s: &mut State| s.tasks.go(page))
}
fn entry(t: Theme, title: &'static str, detail: impl Into<String>, page: Page) -> El {
    row()
        .w_full()
        .h(41.)
        .center_y()
        .gap(10.)
        .px(10.)
        .radius(7.)
        .hover_fill(t.hover)
        .key(title)
        .role("button")
        .label(title)
        .focusable(true)
        .child(label(title, 13.5, 540., t.ink))
        .child(
            label(detail, 13., 460., t.muted)
                .truncate()
                .shrink()
                .grow(1.),
        )
        .child(icon(&ic::CHEVRON_RIGHT, 16.).color(t.muted))
        .on_press(move |s: &mut State| s.tasks.go(page))
}
fn field(
    t: Theme,
    value: &TextEdit,
    key: &'static str,
    name: &'static str,
    select: fn(&mut Form) -> &mut TextEdit,
) -> El {
    let input = text_input(value, TextStyle::new(14., 450.))
        .key(key)
        .label(name)
        .placeholder(name, t.muted)
        .color(t.ink)
        .fill(t.bg)
        .border(1., t.line)
        .py(9.)
        .px(10.)
        .radius(7.)
        .w_full()
        .on_edit(move |s: &mut State| select(&mut s.tasks.form));
    if key == "task-prompt" {
        input.h(113.).wrap()
    } else {
        input.h(38.).single_line()
    }
}
fn search(s: &State, t: Theme) -> El {
    text_input(&s.tasks.query, TextStyle::new(14., 450.))
        .key("tasks-query")
        .label("Search")
        .placeholder("Search", t.muted)
        .single_line()
        .color(t.ink)
        .fill(t.bg)
        .border(1., t.line)
        .h(38.)
        .py(9.)
        .px(10.)
        .radius(7.)
        .w_full()
        .on_edit(|s: &mut State| &mut s.tasks.query)
}
fn project<'a>(s: &'a State, id: &str) -> &'a str {
    s.projects()
        .find(|p| p.id == id)
        .map_or("Choose a project", |p| p.title.as_str())
}
fn thread<'a>(s: &'a State, id: &str) -> &'a str {
    s.lookup_thread(id).map_or("Saved thread", |t| {
        if t.title.is_empty() {
            "Untitled thread"
        } else {
            &t.title
        }
    })
}

fn indicator(t: Theme, task: &Task) -> El {
    let (status, color) = if task.blocked.is_some() {
        ("Blocked", t.error)
    } else if !task.enabled {
        ("Paused", t.muted)
    } else if task.status == "failed" {
        ("Failed", t.error)
    } else if task.status == "running" {
        ("Running", t.accent)
    } else if task.status == "queued" {
        ("Queued", t.accent)
    } else {
        ("Enabled", t.ok)
    };
    row()
        .gap(5.)
        .center_y()
        .child(dot(color))
        .child(label(status, 12., 520., color))
}

fn listing(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let p = &s.tasks;
    let mut top = row()
        .key("tasks-toolbar")
        .w_full()
        .center_y()
        .gap(6.)
        .child(
            label(s.environment_name(), 13., 600., t.ink)
                .truncate()
                .shrink(),
        )
        .child(spacer());
    if s.thread().is_some() {
        top = top.child(
            t.button(
                "filter-tasks",
                if p.scoped {
                    "Show all tasks"
                } else {
                    "This thread only"
                },
            )
            .on_press(|s: &mut State| s.tasks.scoped = !s.tasks.scoped),
        );
    }
    if data.writable {
        top = top.child(
            t.primary("task-new", "New task")
                .on_press(|s: &mut State| s.task_request(json!({"type":"edit"}))),
        );
    }
    list = list.child(top);
    if !data.writable {
        list = list.child(hint(t, "This connection is read-only."))
    }
    if data.rows.len() > 4 || !p.query.text.is_empty() {
        list = list.child(search(s, t))
    }
    let query = p.query.text.trim().to_lowercase();
    let mut found = false;
    for task in &data.rows {
        if p.scoped && task.thread_id.as_ref() != s.target.thread.as_ref() {
            continue;
        }
        let project = project(s, &task.project_id);
        if !query.is_empty()
            && !task.title.to_lowercase().contains(&query)
            && !project.to_lowercase().contains(&query)
        {
            continue;
        }
        let target = task.target.clone();
        let mut card = section(t)
            .key(format!("task-{}", target.id))
            .role("button")
            .label(&task.title)
            .focusable(true)
            .hover_fill(t.hover)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(7.)
                    .child(
                        label(&task.title, 14., 620., t.ink)
                            .grow(1.)
                            .shrink()
                            .truncate(),
                    )
                    .child(indicator(t, task)),
            )
            .child(hint(t, format!("{project}  ·  {}", task.schedule)));
        if let Some(problem) = &task.blocked {
            card = card.child(warn(t, problem))
        } else if let Some(next) = &task.next
            && task.enabled
        {
            card = card.child(hint(
                t,
                format!("Next run {} {}", next.replace('T', " "), data.local_zone),
            ));
        }
        list = list.child(card.on_press(move |s: &mut State| s.task_detail(target.clone())));
        found = true;
    }
    if !found {
        let title = if !query.is_empty() {
            "No matching tasks"
        } else if p.scoped {
            "No tasks in this thread"
        } else {
            "No scheduled tasks"
        };
        let explanation = "Run a prompt once, on a schedule or when a webhook arrives. The selected machine must be online to run it.";
        list = list.child(
            section(t)
                .key("tasks-empty")
                .child(heading(t, title))
                .child(hint(t, explanation)),
        );
    }
    list
}

fn detail(s: &State, t: Theme, data: &Snapshot, task: &Task, mut list: El) -> El {
    let mut card = section(t)
        .child(heading(t, &task.title))
        .child(indicator(t, task))
        .child(hint(
            t,
            format!("{}  ·  {}", project(s, &task.project_id), task.schedule),
        ));
    if let Some(why) = &task.blocked {
        card = card.child(warn(t, why))
    }
    if let Some(next) = &task.next
        && task.enabled
    {
        card = card.child(hint(
            t,
            format!("Next run {} {}", next.replace('T', " "), data.local_zone),
        ));
    }
    if let Some(last) = &task.last {
        card = card.child(hint(
            t,
            format!(
                "Last run {} {}  ·  {}  ·  {} total",
                last.replace('T', " "),
                data.local_zone,
                task.status,
                task.count
            ),
        ));
    }
    if let Some(error) = &task.error {
        card = card.child(warn(t, error))
    }
    list = list.child(card);
    if let Some(id) = task.thread_id.as_ref() {
        let id = id.clone();
        list = list.child(
            panels::line(t, "task-thread", format!("Open {}", thread(s, &id)), false)
                .disabled(s.lookup_thread(&id).is_none() || s.windows.detached())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.close_panel();
                    s.select_thread(id.clone(), tx);
                }),
        );
    }
    if !data.writable {
        return list;
    }
    list = list.child(
        panels::line(t, "task-edit", "Edit task", false)
            .on_press(|s: &mut State| s.task_request(json!({"type":"edit"}))),
    );
    if task.blocked.is_none() && !task.webhook {
        list = list.child(nav(t, Page::Confirm(Action::Run), "Run now"));
    }
    if task.enabled || task.blocked.is_none() {
        let action = if task.enabled {
            Action::Pause
        } else {
            Action::Resume
        };
        list = list.child(nav(t, Page::Confirm(action), action.title()));
    }
    if task.webhook {
        list = list
            .child(
                panels::line(t, "task-copy", "Copy private webhook URL", false)
                    .on_press(|s: &mut State| s.task_request(json!({"type":"copy"}))),
            )
            .child(nav(t, Page::Confirm(Action::Rotate), "Rotate URL"))
            .child(
                panels::line(t, "task-history", "View deliveries", false)
                    .on_press(|s: &mut State| s.task_request(json!({"type":"deliveries"}))),
            );
    }
    list.child(nav(t, Page::Confirm(Action::Delete), "Delete task"))
}

fn confirm(t: Theme, task: &Task, action: Action, list: El) -> El {
    let note = match action {
        Action::Run => {
            "This starts an agent turn immediately and may incur provider charges. A scheduled precondition does not run for a manual start."
        }
        Action::Rotate => {
            "The current webhook URL will stop working. Update the sender after rotating."
        }
        Action::Delete => "This permanently removes the task and its schedule.",
        Action::Pause => "Scheduled runs stop until you enable this task again.",
        Action::Resume => "This lets the selected machine run the saved prompt automatically.",
    };
    list.child(heading(t, &task.title))
        .child(hint(t, &task.schedule))
        .child(warn(t, note))
        .child(
            t.primary("task-confirm", action.title())
                .on_press(State::task_action),
        )
}

pub(super) fn footer(s: &State, t: Theme) -> El {
    let p = &s.tasks;
    let mut bar = row()
        .key("tasks-footer")
        .w_full()
        .gap(8.)
        .center_y()
        .min_h(36.);
    if p.page != Page::List {
        bar = bar.child(
            t.button(
                "task-back",
                if p.page == Page::Edit {
                    "Cancel"
                } else {
                    "Back"
                },
            )
            .disabled(p.pending.is_some())
            .on_press(State::task_back),
        );
    }
    if let Some(message) = p.error.as_ref().or(p.message.as_ref()) {
        bar = bar.child(
            label(
                message,
                12.5,
                480.,
                if p.error.is_some() { t.error } else { t.ok },
            )
            .wrap()
            .shrink(),
        );
    }
    bar = bar.child(spacer());
    if p.pending.is_some() {
        return bar.child(hint(t, "Working…"));
    }
    if p.stale() {
        return bar;
    }
    match p.page {
        Page::Edit => bar.child(
            t.primary("review-task", "Review task")
                .on_press(State::review_task),
        ),
        Page::Review => bar.child(
            t.primary("save-task", "Save task")
                .on_press(State::save_task),
        ),
        Page::Schedule | Page::Destination | Page::Filter(_) | Page::Webhook => {
            bar.child(t.primary("task-done", "Done").on_press(State::task_back))
        }
        _ => bar,
    }
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let p = &s.tasks;
    let list = list.gap(7.).px(3.).pb(3.);
    let Some(data) = p.data.as_ref() else {
        return if p.error.is_some() {
            list.child(
                t.button("retry-tasks", "Reconnect")
                    .on_press(State::show_tasks),
            )
        } else {
            list.child(hint(t, "Loading scheduled tasks…").key("task-loading"))
        };
    };
    if p.stale() {
        return list.child(warn(
            t,
            "This task changed or was removed on another client. Reopen it from the task list.",
        ));
    }
    if p.pending.is_some() {
        return list.child(hint(t, "Waiting for the selected machine…").key("task-wait"));
    }
    match p.page {
        Page::List => listing(s, t, data, list),
        Page::Detail => detail(s, t, data, p.selected().unwrap(), list),
        Page::Confirm(action) => confirm(t, p.selected().unwrap(), action, list),
        Page::Discard => list
            .child(warn(t, "Your unsaved changes will be lost."))
            .child(
                t.primary("task-discard", "Discard changes")
                    .on_press(State::task_list),
            ),
        Page::Webhook | Page::Filter(_) | Page::Deliveries | Page::Delivery => {
            webhook::view(s, t, list)
        }
        _ => editor::view(s, t, data, list),
    }
}
