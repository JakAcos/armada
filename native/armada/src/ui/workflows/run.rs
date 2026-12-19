use super::*;
use crate::workflows::{Heading, Question, Run, Step, ThreadRef};

fn other(t: Theme, id: &str, name: impl Into<String>) -> El {
    let pick = Pick::run(id);
    panels::line(t, format!("workflow-jump-{id}"), name, false)
        .on_press(move |s: &mut State, tx: &mut Tx| s.workflow_pick(pick.clone(), tx))
}
fn thread(t: Theme, id: impl rune::IntoMemoKey, thread: ThreadRef, caption: &str) -> El {
    t.button(id, caption)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if s.workflows.busy() {
                return;
            }
            s.close_panel();
            if let Some(url) = &thread.url {
                s.receive_url(url, tx)
            } else {
                s.open_related(thread.thread_id.clone(), tx)
            }
        })
}
fn link(t: Theme, id: impl rune::IntoMemoKey, caption: &str, url: &str) -> El {
    let url = url.to_owned();
    panels::line(t, id, format!("{caption}   ↗"), false)
        .help(url.clone())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if !(url.starts_with("https://") || url.starts_with("http://"))
                || tx.open_url(&url).is_err()
            {
                s.workflows.error = Some("Could not open this web link.".into());
            }
        })
}
fn question(f: &Workflows, t: Theme, q: &Question, can_answer: bool) -> El {
    let mut card = section(t)
        .key(format!("ask-{}", q.key))
        .fill(t.tint)
        .child(label(q.kind.as_deref().unwrap_or("Question"), 12., 600., t.accent).truncate())
        .child(title(t, &q.title));
    if let Some(text) = &q.body {
        card = card.child(body(t, text));
    }
    for (i, l) in q.links.iter().enumerate() {
        card = card.child(link(t, format!("{}-link-{i}", q.key), &l.label, &l.url));
    }
    if let Some(target) = q.thread.clone() {
        card = card.child(row().child(thread(
            t,
            format!("{}-thread", q.key),
            target,
            "Open conversation",
        )));
    }
    if !can_answer {
        return card.child(muted(t, "This connection cannot answer questions."));
    }
    let key = (q.key.clone(), q.asked_at.clone());
    if let Some(reason) = f.reasons.get(&key) {
        card = card.child(
            text_input(reason, TextStyle::new(13.5, 450.))
                .key(format!("workflow-reason-{}", q.key))
                .label("Reason")
                .placeholder("Add a reason", t.muted)
                .color(t.ink)
                .fill(t.bg)
                .border(1., t.line)
                .radius(7.)
                .padding(9.)
                .w_full()
                .h(62.)
                .wrap()
                .on_key_preview(|s: &mut State, key, tx| {
                    key.mods.alt
                        && matches!(key.key, rune::Key::Up | rune::Key::Down)
                        && s.workflow_keys(key, tx)
                })
                .on_edit_opt(move |s: &mut State| s.workflows.reasons.get_mut(&key)),
        );
    }
    for (index, c) in q.choices.iter().enumerate() {
        let (key, asked, value) = (q.key.clone(), q.asked_at.clone(), c.value.clone());
        let mut option = col()
            .w_full()
            .key(format!("wf-answer-{}-{index}", q.key))
            .padding(10.)
            .gap(2.)
            .radius(7.)
            .role("button")
            .label(value.clone())
            .focusable(true)
            .fill(t.surface)
            .hover_fill(t.hover)
            .child(label(&value, 13.5, 580., t.ink).w_full().wrap());
        if let Some(description) = &c.description {
            option = option.child(muted(t, description));
        }
        if c.require_reason {
            option = option.child(label("Reason required", 12., 510., t.accent));
        }
        card = card.child(option.on_press(move |s: &mut State, tx: &mut Tx| {
            s.workflow_answer(&key, &asked, &value, tx)
        }));
    }
    card
}
fn controls(t: Theme, run: &Run, a: &Access) -> El {
    let mut bar = row()
        .w_full()
        .gap(7.)
        .center_y()
        .child(
            label(&run.heading.workflow, 13., 560., t.accent)
                .truncate()
                .shrink(),
        )
        .child(label(&run.heading.status, 12., 540., t.muted))
        .child(spacer());
    let request = |kind: &str| json!({"type":kind,"input":{"runId":run.heading.run_id},"updatedAt":run.heading.updated_at});
    if !run.ended {
        if run.heading.status == "paused" && !run.retired && a.resume {
            bar = bar.child(change(
                t,
                "Resume",
                "Continue this run from its paused step?",
                request("resume"),
            ));
        }
        if a.cancel {
            bar = bar.child(change(
                t,
                "Cancel run",
                "Stop this run and its agents? A cancelled run cannot be resumed.",
                request("cancel"),
            ));
        }
    }
    bar
}
fn jump(t: Theme, r: &Heading) -> El {
    other(t, &r.run_id, format!("{}   ·   {}", r.title, r.status))
}
fn step(t: Theme, item: &Step, index: usize, expanded: bool) -> El {
    let color = match item.status.as_str() {
        "completed" => t.ok,
        "failed" => t.error,
        _ => t.accent,
    };
    let mut header = row()
        .w_full()
        .center_y()
        .gap(7.)
        .child(dot(color))
        .child(
            label(&item.name, 13.5, 540., t.ink)
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .child(label(&item.kind, 12., 470., t.muted));
    if item.parallel {
        header = header.child(label("Parallel", 12., 480., t.muted))
    }
    if item.attempts > 1 {
        header = header.child(label(
            format!("{} tries", item.attempts),
            12.,
            480.,
            t.warning,
        ));
    }
    if let Some(ahead) = item.ahead {
        header = header.child(label(format!("{ahead} ahead"), 12., 490., t.muted));
    }
    if !item.lines.is_empty() || item.said.is_some() {
        header = header.child(
            t.button(
                format!("wf-output-{index}"),
                if expanded { "Hide" } else { "Output" },
            )
            .on_press(move |s: &mut State| {
                if !s.workflows.expanded.remove(&index) {
                    s.workflows.expanded.insert(index);
                }
            }),
        );
    }
    let mut row = col()
        .w_full()
        .key(format!("wf-step-{index}"))
        .gap(5.)
        .py(8.)
        .child(header.key("step-title"));
    row = row.child(
        muted(
            t,
            format!("{}  ·  {} UTC", item.status, when(&item.started_at)),
        )
        .key("step-date"),
    );
    if let Some(detail) = &item.detail {
        row = row.child(body(t, detail).key("step-detail"));
    }
    if let Some(child) = &item.child {
        row = row.child(jump(t, child))
    }
    if let Some(target) = item.thread.clone() {
        row = row.child(rune::row().key("step-thread").child(thread(
            t,
            format!("wf-step-thread-{index}"),
            target,
            "Open conversation",
        )));
    }
    if expanded {
        for (i, line) in item.lines.iter().enumerate() {
            row = row.child(body(t, line).key(format!("step-line-{i}")));
        }
        if let Some(said) = &item.said {
            row = row.child(body(t, said).key("step-message"))
        }
    }
    row
}
fn empty(f: &Workflows, t: Theme) -> El {
    let (heading, subtitle) = if f.selected.is_some() {
        ("Reading run…", "")
    } else if f.tab == Tab::Inbox {
        (
            "No open questions",
            "When a workflow needs your input, its question will appear here.",
        )
    } else {
        (
            "No runs yet",
            "Open Files to review the workflows registered on this server.",
        )
    };
    col()
        .w_full()
        .gap(9.)
        .pt(40.)
        .child(title(t, heading))
        .child(muted(t, subtitle))
}
pub(super) fn view(f: &Workflows, t: Theme, a: &Access) -> El {
    let mut page = col()
        .key("workflow-run")
        .w(0.)
        .grow(1.)
        .shrink()
        .h_full()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .padding(20.)
        .gap(12.);
    let Some(run) = &f.run else {
        return page.child(empty(f, t).key("workflow-empty"));
    };
    page = page
        .child(controls(t, run, a).key("workflow-controls"))
        .child(title(t, &run.heading.title).key("workflow-run-title"));
    let mut meta = format!("Started {} UTC", when(&run.started_at));
    if !run.heading.tags.is_empty() {
        meta.push_str("  ·  ");
        meta.push_str(&run.heading.tags.join(", "));
    }
    page = page.child(muted(t, meta).key("workflow-meta"));
    if let Some(message) = &run.detail {
        page = page.child(body(t, message).key("workflow-detail"));
    }
    if run.retired && !run.ended {
        page = page.child(muted(t, "Restore this workflow version before resuming."));
    }
    if let Some(stamp) = &run.resumes_at {
        page = page.child(muted(t, format!("Resumes {} UTC", when(stamp))));
    }
    let current = f.selected.as_ref().and_then(|p| p.question.as_ref());
    if let Some(id) = current
        && !run.questions.iter().any(|q| &q.key == id)
    {
        page = page.child(muted(t, "The selected question is no longer open."));
    }
    let mut items = run.questions.iter().collect::<Vec<_>>();
    items.sort_by_key(|q| Some(&q.key) != current);
    for q in items {
        page = page.child(question(f, t, q, a.answer));
    }
    if let Some(parent) = &run.parent {
        page = page.child(other(t, parent, "Open parent run"));
    }
    for child in &run.children {
        if !run.steps.iter().any(|step| {
            step.child
                .as_ref()
                .is_some_and(|c| c.run_id == child.run_id)
        }) {
            page = page.child(jump(t, child));
        }
    }
    if !run.references.is_empty() {
        let mut refs = section(t).child(label("References", 13., 610., t.ink));
        for (i, r) in run.references.iter().enumerate() {
            let text = if r.label == r.title || r.title.is_empty() {
                r.label.clone()
            } else {
                format!("{}   {}", r.label, r.title)
            };
            refs = refs.child(if let Some(id) = &r.thread_id {
                row().child(thread(
                    t,
                    format!("wf-reference-{i}"),
                    ThreadRef {
                        thread_id: id.clone(),
                        url: None,
                    },
                    &text,
                ))
            } else if let Some(url) = &r.url {
                link(t, format!("wf-reference-{i}"), &text, url)
            } else {
                muted(t, format!("{}   {text}", r.kind))
            });
        }
        page = page.child(refs.key("workflow-refs"));
    }
    if !run.lines.is_empty() {
        let mut card = section(t).child(label("Result", 13., 600., t.ink));
        for line in &run.lines {
            card = card.child(body(t, line));
        }
        page = page.child(card.key("workflow-results"));
    }
    if !run.steps.is_empty() {
        let mut timeline = section(t).child(label(
            format!("Steps   {}", run.steps.len()),
            13.,
            610.,
            t.ink,
        ));
        for (i, item) in run.steps.iter().enumerate() {
            timeline =
                timeline
                    .child(t.separator())
                    .child(step(t, item, i, f.expanded.contains(&i)));
        }
        page = page.child(timeline.key("workflow-steps"));
    }
    page
}
