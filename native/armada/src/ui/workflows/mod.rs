mod files;
mod run;

use super::*;
use crate::workflows::{Access, Change, Confirm, Destination, Pick, Tab, Workflows};
use std::collections::BTreeSet;

fn muted(t: Theme, text: impl Into<String>) -> El {
    label(text, 12.5, 450., t.muted).w_full().wrap()
}
fn title(t: Theme, text: impl Into<String>) -> El {
    label(text, 16., 610., t.ink).w_full().wrap()
}
fn body(t: Theme, text: impl Into<String>) -> El {
    label(text, 13.5, 460., t.ink)
        .w_full()
        .wrap()
        .selectable(true)
}
fn section(t: Theme) -> El {
    col()
        .w_full()
        .padding(14.)
        .radius(10.)
        .gap(8.)
        .fill(t.side)
        .border(1., t.line)
}
fn when(stamp: &str) -> String {
    stamp.get(..16).unwrap_or(stamp).replace('T', " ")
}
fn choice(t: Theme, id: impl rune::IntoMemoKey, title: impl Into<String>, active: bool) -> El {
    let title = title.into();
    row()
        .key(id)
        .role("button")
        .focusable(true)
        .label(title.clone())
        .h(31.)
        .px(10.)
        .center_y()
        .radius(7.)
        .fill(if active { t.tint } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .child(
            label(
                title,
                13.,
                if active { 610. } else { 490. },
                if active { t.accent } else { t.muted },
            )
            .truncate()
            .shrink(),
        )
}
fn navigate(
    t: Theme,
    key: impl rune::IntoMemoKey,
    caption: impl Into<String>,
    dest: Destination,
) -> El {
    t.button(key, caption)
        .on_press(move |s: &mut State, tx: &mut Tx| s.workflow_go(dest.clone(), tx))
}
fn change(
    t: Theme,
    label: &'static str,
    note: impl Into<String>,
    request: serde_json::Value,
) -> El {
    let note = note.into();
    t.button(label, label).on_press(move |s: &mut State| {
        if !s.workflows.busy() {
            s.workflows.confirm = Some(Confirm::Change(Change {
                label,
                note: note.clone(),
                request: request.clone(),
            }));
        }
    })
}
fn toolbar(s: &State, t: Theme) -> El {
    let f = &s.workflows;
    let mut bar = row()
        .w_full()
        .center_y()
        .h(53.)
        .px(15.)
        .gap(5.)
        .child(label("Workflows", 15., 630., t.ink))
        .child(
            label(s.environment_name(), 12.5, 450., t.muted)
                .shrink()
                .truncate(),
        )
        .child(spacer());
    if f.access.as_ref().is_some_and(|a| a.enabled) {
        for (tab, name) in [
            (
                Tab::Inbox,
                format!(
                    "Needs you  {}",
                    f.list.as_ref().map_or(0, |l| l.questions.len())
                ),
            ),
            (Tab::Runs, "All runs".into()),
            (Tab::Files, "Files".into()),
            (Tab::Settings, "Settings".into()),
        ] {
            bar = bar.child(
                choice(t, format!("wf-{tab:?}"), name, tab == f.tab).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        if s.workflows.tab != tab || s.workflows.file.is_some() {
                            s.workflow_go(Destination::Tab(tab), tx)
                        }
                    },
                ),
            );
        }
    }
    bar.child(
        t.tool("close-workflows", "Close workflows", &ic::CLOSE)
            .on_press(close),
    )
}
fn close(s: &mut State, tx: &mut Tx) {
    if s.workflows.confirm.take().is_none() {
        s.workflow_go(Destination::Close, tx);
    }
}
fn confirm(t: Theme, dialog: &Confirm) -> El {
    let (label, note) = match dialog {
        Confirm::Leave(_) => (
            "Discard changes",
            "The workflow file has unsaved changes. Discard them?",
        ),
        Confirm::Change(change) => (change.label, change.note.as_str()),
    };
    col().w_full().grow(1.).center().child(
        section(t)
            .w(430.)
            .padding(20.)
            .gap(14.)
            .child(title(t, "Confirm change"))
            .child(body(t, note))
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .center_y()
                    .child(spacer())
                    .child(
                        t.button("cancel-change", "Cancel")
                            .on_press(|s: &mut State| s.workflows.confirm = None),
                    )
                    .child(
                        t.primary("confirm-workflow", label)
                            .on_press(State::workflow_confirm),
                    ),
            ),
    )
}
fn settings(f: &Workflows, t: Theme, access: &Access) -> El {
    let mut page = scroll("workflow-settings").padding(22.).gap(16.);
    let heading = if access.enabled {
        "Workflows are on"
    } else {
        "Workflows are off"
    };
    let info = "Workflows run code from this server’s workflows folder. Turning them off pauses the work until you turn them back on.";
    let mut toggle = section(t).child(title(t, heading)).child(body(t, info));
    if access.configure {
        let (label, note) = if access.enabled {
            ("Turn off", "Pause all workflows on this server?")
        } else {
            (
                "Turn on",
                "Start loading and running code in this server’s workflows folder? Only enable workflows you trust.",
            )
        };
        let request = json!({"type":"enabled","enabled":!access.enabled});
        toggle = toggle.child(row().child(change(t, label, note, request)));
    } else {
        toggle = toggle.child(muted(t, "This connection cannot change server settings."));
    }
    page = page.child(toggle);
    if access.enabled {
        let limit = format!(
            "Each workflow keeps up to {} skipped runs. Lowering this number deletes older skipped runs. Runs that performed work are kept.",
            access.kept,
        );
        let mut retention = section(t)
            .child(title(t, "Skipped runs"))
            .child(body(t, limit));
        if access.configure {
            let mut actions = row().w_full().gap(8.).center_y().child(
                text_input(&f.kept, TextStyle::new(14., 450.))
                    .key("workflow-kept")
                    .label("Skipped runs kept")
                    .single_line()
                    .w(100.)
                    .h(36.)
                    .py(9.)
                    .px(9.)
                    .color(t.ink)
                    .fill(t.bg)
                    .border(1., t.line)
                    .radius(6.)
                    .on_edit(|s: &mut State| &mut s.workflows.kept),
            );
            if let Ok(count @ 0..=10000) = f.kept.text.trim().parse::<u32>() {
                if count != access.kept {
                    let prompt = format!(
                        "Keep up to {count} skipped runs per workflow? Older skipped runs beyond the limit will be removed."
                    );
                    let request = json!({"type":"keep","previous":access.kept,"count":count});
                    actions = actions.child(change(t, "Save limit", prompt, request));
                }
            } else {
                actions = actions.child(label("Enter 0 to 10000.", 13., 480., t.warning));
            }
            retention = retention.child(actions);
        }
        page = page.child(retention);
        if let Some(list) = &f.list {
            for d in &list.definitions {
                page = page.child(
                    section(t)
                        .child(title(t, format!("{}  ·  v{}", d.name, d.version)))
                        .child(muted(
                            t,
                            if d.triggers.is_empty() {
                                "Started manually".into()
                            } else {
                                d.triggers.join("  ·  ")
                            },
                        )),
                );
            }
        }
    }
    page
}

fn search(f: &Workflows, t: Theme) -> El {
    text_input(&f.query, TextStyle::new(13.5, 450.))
        .key("workflow-search")
        .label("Search workflows")
        .single_line()
        .placeholder("Search titles, tags or workflows", t.muted)
        .w_full()
        .h(36.)
        .py(9.)
        .color(t.ink)
        .px(10.)
        .radius(7.)
        .fill(t.bg)
        .border(1., t.line)
        .on_edit(|s: &mut State| &mut s.workflows.query)
        .on_input_change(|s: &mut State, tx| {
            s.workflows.shown = 80;
            tx.scroll_to_y("workflow-list", 0.)
        })
        .on_key_preview(|s: &mut State, key, tx| {
            matches!(key.key, rune::Key::Up | rune::Key::Down) && s.workflow_keys(key, tx)
        })
        .on_submit(|s: &mut State, tx: &mut Tx| {
            if let Some(first) = s.workflows.picks().into_iter().next() {
                s.workflow_pick(first, tx)
            }
        })
}
fn filter(f: &Workflows, t: Theme) -> El {
    let inbox = f.tab == Tab::Inbox;
    let current = f.filter.clone();
    let filter = current
        .as_deref()
        .unwrap_or(if inbox { "All kinds" } else { "All workflows" });
    let mut bar = row()
        .w_full()
        .center_y()
        .gap(5.)
        .child(
            choice(
                t,
                "workflow-filter",
                format!("{filter}  ▾"),
                current.is_some(),
            )
            .shrink()
            .on_press(|s: &mut State| s.workflows.show_filter = !s.workflows.show_filter),
        )
        .child(spacer());
    if inbox {
        bar = bar.child(
            choice(
                t,
                "workflow-sort",
                if f.newest { "Newest" } else { "Oldest" },
                false,
            )
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.workflows.newest = !s.workflows.newest;
                tx.scroll_to_y("workflow-list", 0.)
            }),
        )
    } else if let Some(data) = &f.list
        && data.skipped > 0
    {
        bar = bar.child(
            choice(
                t,
                "workflow-skipped",
                format!("Skipped  {}", data.skipped),
                f.skipped,
            )
            .on_press(|s: &mut State| s.workflows.skipped = !s.workflows.skipped),
        )
    }
    bar
}
fn line(
    t: Theme,
    index: usize,
    selected: bool,
    pick: Pick,
    caption: &str,
    detail: &str,
    status: (&str, Color),
) -> El {
    let (word, color) = status;
    col()
        .key(format!("workflow-row-{index}"))
        .label(caption.to_owned())
        .role("button")
        .focusable(true)
        .w_full()
        .padding(10.)
        .gap(4.)
        .radius(8.)
        .hover_fill(t.hover)
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(dot(color))
                .child(label(word, 11.5, 560., color).truncate().shrink()),
        )
        .child(label(caption, 13.5, 560., t.ink).truncate().w_full())
        .child(label(detail, 12., 450., t.muted).truncate().w_full())
        .on_press(move |s: &mut State, tx: &mut Tx| s.workflow_pick(pick.clone(), tx))
}
fn listing(f: &Workflows, t: Theme, width: f32) -> El {
    let mut pane = col()
        .w((width * 0.32).clamp(223., 325.))
        .h_full()
        .fill(t.side)
        .child(
            col()
                .w_full()
                .padding(10.)
                .gap(6.)
                .child(search(f, t))
                .child(filter(f, t)),
        );
    let mut list = scroll("workflow-list").px(8.).pb(10.).gap(3.);
    if f.show_filter
        && let Some(data) = &f.list
    {
        let inbox = f.tab == Tab::Inbox;
        let kinds: BTreeSet<_> = if inbox {
            data.questions
                .iter()
                .map(|q| q.kind.as_str())
                .filter(|k| !k.is_empty())
                .collect()
        } else {
            data.runs
                .iter()
                .map(|r| r.heading.workflow.as_str())
                .collect()
        };
        for value in std::iter::once(None).chain(kinds.into_iter().map(Some)) {
            let label = value.unwrap_or(if inbox { "All kinds" } else { "All workflows" });
            let choice = value.map(str::to_owned);
            list = list.child(
                panels::line(
                    t,
                    format!("filter-option-{label}"),
                    label,
                    f.filter == choice,
                )
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.workflows.filter = choice.clone();
                    s.workflows.show_filter = false;
                    s.workflows.shown = 80;
                    tx.scroll_to_y("workflow-list", 0.);
                    if let Some(pick) = s.workflows.picks().into_iter().next() {
                        s.workflow_pick(pick, tx)
                    }
                }),
            );
        }
        return pane.child(list);
    }
    let count = if f.tab == Tab::Inbox {
        let items = f.inbox();
        for (i, q) in items.iter().take(f.shown).enumerate() {
            let item = Pick::question(q);
            let caption = if q.kind.is_empty() {
                &q.workflow
            } else {
                &q.kind
            };
            list = list.child(line(
                t,
                i,
                f.selected.as_ref() == Some(&item),
                item,
                &q.title,
                &q.context,
                (
                    &format!("{}   ·   {}", caption, when(&q.asked_at)),
                    t.accent,
                ),
            ));
        }
        items.len()
    } else {
        let mut n = 0;
        for (i, row) in f.runs().enumerate() {
            n += 1;
            if i >= f.shown {
                continue;
            }
            let item = Pick::run(&row.heading.run_id);
            let color = match row.tone.as_str() {
                "input" => t.accent,
                "failed" => t.error,
                "done" => t.ok,
                "working" => t.warning,
                _ => t.muted,
            };
            list = list.child(line(
                t,
                i,
                f.selected.as_ref() == Some(&item),
                item,
                &row.heading.title,
                row.ask.as_deref().unwrap_or(&row.now),
                (
                    &format!("{}   ·   {}", row.word, row.heading.workflow),
                    color,
                ),
            ));
        }
        n
    };
    if count == 0 {
        list = list.child(muted(t, "No matches").padding(10.))
    }
    if count > f.shown {
        list = list.child(
            t.button("workflow-more", "Show more")
                .on_press(|s: &mut State| s.workflows.shown += 80),
        );
    }
    pane = pane.child(list);
    if let Some(u) = f.list.as_ref().and_then(|l| l.unlisted.as_ref()) {
        pane = pane.child(
            muted(
                t,
                format!(
                    "{} earlier runs and {} questions are outside this list.",
                    u.runs, u.questions
                ),
            )
            .padding(10.),
        );
    }
    pane
}

pub(super) fn view(s: &State, t: Theme, width: f32, height: f32) -> El {
    let f = &s.workflows;
    let w = (width - 36.).min(1070.);
    let h = (height - 40.).min(780.);
    let mut panel = col()
        .key("workflow-panel")
        .w(w)
        .h(h)
        .role("dialog")
        .a11y_modal()
        .label("Workflows")
        .modal_tx(true, close)
        .on_escape(State::workflow_back)
        .radius(14.)
        .fill(t.surface)
        .border(1., t.line);
    if let Some(dialog) = &f.confirm {
        panel = panel.child(confirm(t, dialog).key("workflow-confirm"));
    } else {
        panel = panel
            .child(toolbar(s, t).key("workflow-bar"))
            .child(t.separator().key("workflow-divider"));
        let mut available = h - 58.;
        let notice = if f.busy() {
            Some(("Saving changes…", t.muted))
        } else if let Some(message) = f.error.as_deref() {
            Some((message, t.error))
        } else if let Some(message) = f.list.as_ref().and_then(|l| l.problem.as_deref()) {
            Some((message, t.warning))
        } else {
            f.notice.as_deref().map(|text| (text, t.ok))
        };
        let footer = notice.map(|(message, color)| {
            available -= 45.;

            row()
                .key("workflow-notice")
                .w_full()
                .h(44.)
                .center_y()
                .px(16.)
                .gap(5.)
                .child(
                    label(message, 13., 510., color)
                        .truncate()
                        .shrink()
                        .grow(1.)
                        .help(message.to_owned())
                        .selectable(true),
                )
                .child(
                    t.tool("dismiss-workflow-notice", "Dismiss", &ic::CLOSE)
                        .on_press(|s: &mut State| {
                            s.workflows.error = None;
                            s.workflows.notice = None
                        }),
                )
        });
        let page = match &f.access {
            _ if f.tab == Tab::Files && f.editor.is_some() => files::view(f, t, available),
            None => muted(t, "Connecting…").padding(20.).key("workflow-connect"),
            Some(access) if !access.enabled || f.tab == Tab::Settings => settings(f, t, access),
            Some(_) if f.tab == Tab::Files => files::view(f, t, available),
            Some(_) if f.list.is_none() => muted(t, "Reading workflows…")
                .padding(20.)
                .key("workflow-reading"),
            Some(access) => row()
                .key("workflow-browse")
                .w_full()
                .h(available)
                .child(listing(f, t, w))
                .child(el().h_full().w(1.).fill(t.line))
                .child(run::view(f, t, access)),
        };
        panel = panel.child(page);
        if let Some(note) = footer {
            panel = panel.child(note)
        }
    }
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .child(
            el().key("workflow-scrim")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(Color::BLACK.alpha(0.32))
                .on_press(close),
        )
        .child(panel)
}
