use super::*;

fn schedule(f: &Form) -> String {
    match f.schedule_mode.as_str() {
        "fixed" => {
            let days = if f.weekdays.is_empty() || f.weekdays.len() == 7 {
                "Every day".into()
            } else if (1..=5).all(|d| f.weekdays.contains(&d)) && f.weekdays.len() == 5 {
                "Weekdays".into()
            } else {
                format!("{} days a week", f.weekdays.len())
            };
            format!("{days} at {}", f.time_of_day.text)
        }
        "interval" => format!("Every {} min", f.interval_minutes.text),
        "once" => f.run_at.text.replace('T', " "),
        _ => if f.signature_enabled {
            "Signed webhook"
        } else {
            "Webhook"
        }
        .into(),
    }
}
fn access(mode: &str) -> &str {
    match mode {
        "full-access" => "Full access",
        "approval-required" => "Ask for approval",
        "auto-accept-edits" => "Accept edits",
        "auto" => "Auto",
        other => other,
    }
}
fn target(s: &State) -> String {
    let f = &s.tasks.form;
    let mode = match f.thread_mode.as_str() {
        "new_thread" => "New thread each run",
        "fresh_session" => "One thread, fresh session",
        _ => "Continue one thread",
    };
    if f.thread_id.is_empty() {
        mode.into()
    } else {
        format!("{mode}  ·  {}", thread(s, &f.thread_id))
    }
}
fn model(s: &State) -> String {
    let f = &s.tasks.form;
    let source = s
        .lookup_thread(&f.thread_id)
        .map(|t| &t.model_selection)
        .or(f.model_selection.as_ref());
    let Some(m) = source else {
        return "Choose a model".into();
    };
    let provider = s.providers.iter().find(|p| p.id == m.instance_id);
    let name = provider
        .and_then(|p| {
            s.tasks
                .catalog
                .models(p)
                .iter()
                .find(|opt| opt.slug == m.model)
        })
        .map_or(&m.model, |m| &m.name);
    format!(
        "{}  ·  {name}",
        provider.map_or(&m.instance_id, |p| &p.name)
    )
}
fn edit(s: &State, t: Theme, mut list: El) -> El {
    let f = &s.tasks.form;
    list = list
        .child(field(t, &f.title, "task-title", "Task name", |f| {
            &mut f.title
        }))
        .child(field(
            t,
            &f.prompt,
            "task-prompt",
            "What should the agent do?",
            |f| &mut f.prompt,
        ));
    if f.schedule_mode == "webhook" {
        let help = "Use {{body}}, {{body.path}}, {{headers.name}}, {{query.name}} or {{request}} for incoming data. Treat that data as untrusted.";
        list = list.child(hint(t, help).key("webhook-help"));
    }
    list.child(t.separator())
        .child(entry(t, "Schedule", schedule(f), Page::Schedule))
        .child(entry(
            t,
            "Project",
            project(s, &f.project_id),
            Page::Projects,
        ))
        .child(entry(t, "Run settings", target(s), Page::Destination))
        .child(entry(t, "Model", model(s), Page::Model).disabled(!f.thread_id.is_empty()))
        .child(
            panels::line(t, "task-enabled", "Enable automatic runs", f.enabled)
                .on_press(|s: &mut State| s.tasks.form.enabled = !s.tasks.form.enabled),
        )
}
fn timing(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let f = &s.tasks.form;
    let mut modes = row().gap(5.).center_y().w_full();
    for (mode, name) in [
        ("fixed", "Weekly"),
        ("interval", "Interval"),
        ("once", "Once"),
        ("webhook", "Webhook"),
    ] {
        if mode == "once" && !data.once && f.schedule_mode != "once" {
            continue;
        }
        let active = f.schedule_mode == mode;
        let button = if active {
            t.primary(mode, name)
        } else {
            t.button(mode, name)
        };
        modes = modes.child(
            button
                .disabled(mode == "webhook" && data.webhook_denial.is_some())
                .on_press(move |s: &mut State| {
                    let f = &mut s.tasks.form;
                    if mode != "webhook" {
                        f.signature_secret = TextEdit::new("").secure();
                    }
                    f.schedule_mode = mode.into();
                }),
        );
    }
    list = list.child(modes);
    if let Some(why) = &data.webhook_denial {
        list = list.child(warn(t, why))
    }
    match f.schedule_mode.as_str() {
        "fixed" => {
            list = list
                .child(heading(
                    t,
                    format!(
                        "Time on the server ({})",
                        data.time_zone.as_deref().unwrap_or("local time")
                    ),
                ))
                .child(field(t, &f.time_of_day, "task-time", "HH:MM", |f| {
                    &mut f.time_of_day
                }))
                .child(heading(t, "Days"));
            let mut days = row().w_full().center_y().gap(3.);
            for (i, day) in ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
                .into_iter()
                .enumerate()
            {
                let n = i as u8;
                let selected = f.weekdays.contains(&n);
                let button = if selected {
                    t.primary(day, day)
                } else {
                    t.button(day, day)
                };
                days = days.child(button.on_press(move |s: &mut State| {
                    let d = &mut s.tasks.form.weekdays;
                    if selected {
                        d.retain(|v| *v != n)
                    } else {
                        d.push(n)
                    }
                }));
            }
            list = list.child(days).child(
                row()
                    .gap(4.)
                    .child(
                        t.button("weekdays", "Weekdays")
                            .on_press(|s: &mut State| s.tasks.form.weekdays = (1..=5).collect()),
                    )
                    .child(
                        t.button("daily", "Every day")
                            .on_press(|s: &mut State| s.tasks.form.weekdays = (0..7).collect()),
                    ),
            );
            if f.weekdays.is_empty() {
                list = list.child(warn(t, "No days selected means every day."))
            }
        }
        "once" => {
            list = list
                .child(heading(
                    t,
                    format!("Date and time on this device ({})", data.local_zone),
                ))
                .child(field(t, &f.run_at, "task-once", "YYYY-MM-DDTHH:MM", |f| {
                    &mut f.run_at
                }))
                .child(hint(
                    t,
                    "Use the 24-hour clock, for example 2027-08-12T09:30.",
                ))
        }
        "interval" => {
            list = list
                .child(heading(t, "Repeat every (minutes)"))
                .child(field(
                    t,
                    &f.interval_minutes,
                    "task-interval",
                    "At least one minute",
                    |f| &mut f.interval_minutes,
                ))
        }
        _ => {
            list = list
                .child(hint(
                    t,
                    "Each accepted request can start an agent. Keep the URL private.",
                ))
                .child(entry(
                    t,
                    "Webhook settings",
                    if f.signature_enabled {
                        "Signature required"
                    } else {
                        "URL token only"
                    },
                    Page::Webhook,
                ))
        }
    }
    if data.gate && f.schedule_mode != "webhook" {
        list = list
            .child(t.separator())
            .child(heading(t, "Before each scheduled run"))
            .child(field(
                t,
                &f.gate_script,
                "task-gate",
                "Optional shell command",
                |f| &mut f.gate_script,
            ))
            .child(hint(
                t,
                "The command runs on the selected machine. Only exit code 0 starts the agent.",
            ));
    }
    list
}
fn destination(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let f = &s.tasks.form;
    list = list.child(entry(
        t,
        "Project",
        project(s, &f.project_id),
        Page::Projects,
    ));
    if data.modes {
        list = list.child(heading(t, "Where should the prompt go?"));
        for (id, name) in [
            ("new_thread", "New thread each run"),
            ("continue", "Continue one thread"),
            ("fresh_session", "One thread, fresh session each run"),
        ] {
            list = list.child(panels::line(t, id, name, f.thread_mode == id).on_press(
                move |s: &mut State| {
                    let f = &mut s.tasks.form;
                    if id == "new_thread" {
                        f.detach()
                    }
                    f.thread_mode = id.into();
                },
            ));
        }
        if f.thread_mode != "new_thread" {
            list = list.child(entry(
                t,
                "Destination",
                if f.thread_id.is_empty() {
                    "Start one on the first run"
                } else {
                    thread(s, &f.thread_id)
                },
                Page::Threads,
            ));
        }
        if data.steer && f.thread_mode == "continue" {
            list = list.child(
                panels::line(
                    t,
                    "task-steer",
                    "Steer when busy instead of queueing",
                    f.send_mode == "auto",
                )
                .on_press(|s: &mut State| {
                    let mode = &mut s.tasks.form.send_mode;
                    *mode = if mode == "auto" { "queue" } else { "auto" }.into()
                }),
            );
        }
    }
    list = list.child(t.separator());
    if !f.thread_id.is_empty() {
        return list
            .child(heading(t, thread(s, &f.thread_id)))
            .child(hint(t, "Runs use the thread’s current checkout and model."));
    }
    list = list
        .child(entry(t, "Model", model(s), Page::Model))
        .child(entry(
            t,
            "Model options",
            s.tasks.catalog.summary(),
            Page::Traits,
        ))
        .child(heading(t, "Checkout"));
    for (id, name) in [
        ("worktree", "New worktree"),
        ("root", "Project checkout"),
        ("existing_worktree", "Existing checkout"),
    ] {
        list = list.child(
            panels::line(t, id, name, f.workspace_mode == id)
                .on_press(move |s: &mut State| s.tasks.form.workspace_mode = id.into()),
        );
        if f.workspace_mode != id {
            continue;
        }
        list = match id {
            "worktree" => list
                .child(field(
                    t,
                    &f.base_ref,
                    "task-base",
                    "Base branch (automatic)",
                    |f| &mut f.base_ref,
                ))
                .child(
                    panels::line(t, "task-origin", "Start from origin", f.start_from_origin)
                        .on_press(|s: &mut State| {
                            s.tasks.form.start_from_origin = !s.tasks.form.start_from_origin
                        }),
                ),
            "existing_worktree" => list.child(field(
                t,
                &f.existing_worktree_path,
                "task-path",
                "Checkout path on the server",
                |f| &mut f.existing_worktree_path,
            )),
            _ => list.child(warn(
                t,
                "Each run shares the project checkout with your other work.",
            )),
        };
    }
    list = list.child(t.separator()).child(heading(t, "Agent access"));
    let supported = f
        .model_selection
        .as_ref()
        .and_then(|m| s.providers.iter().find(|p| p.id == m.instance_id))
        .and_then(|p| p.runtime_modes.as_ref());
    for mode in [
        "approval-required",
        "auto-accept-edits",
        "auto",
        "full-access",
    ] {
        if supported.is_some_and(|modes| !modes.iter().any(|v| v == mode)) {
            continue;
        }
        list = list.child(
            panels::line(t, mode, access(mode), f.runtime_mode == mode)
                .on_press(move |s: &mut State| s.tasks.form.runtime_mode = mode.into()),
        );
    }
    list.child(
        panels::line(t, "task-plan", "Plan mode", f.interaction_mode == "plan").on_press(
            |s: &mut State| {
                let mode = &mut s.tasks.form.interaction_mode;
                *mode = if mode == "plan" { "default" } else { "plan" }.into()
            },
        ),
    )
}
fn review(s: &State, t: Theme, mut list: El) -> El {
    let Some(review) = &s.tasks.review else {
        return list;
    };
    let f = &s.tasks.form;
    let mut summary = section(t)
        .child(heading(t, &f.title.text))
        .child(hint(
            t,
            format!("{}  ·  {}", s.environment_name(), project(s, &f.project_id)),
        ))
        .child(hint(
            t,
            format!(
                "{}  ·  {}",
                review.schedule,
                if f.enabled { "Enabled" } else { "Paused" }
            ),
        ))
        .child(hint(t, target(s)))
        .child(hint(t, &review.workspace))
        .child(hint(t, model(s)));
    if f.thread_id.is_empty() {
        summary = summary.child(hint(
            t,
            format!(
                "{}  ·  {}",
                access(&review.mode),
                if f.interaction_mode == "plan" {
                    "Plan mode"
                } else {
                    "Default mode"
                }
            ),
        ));
        if review.mode == "full-access" {
            summary = summary.child(warn(t, "Full access allows commands without approval."))
        }
    } else {
        if let Some(thread) = s.lookup_thread(&f.thread_id) {
            summary = summary.child(hint(
                t,
                format!("Current thread access  ·  {}", access(&thread.runtime_mode)),
            ));
            if thread.runtime_mode == "full-access" {
                summary = summary.child(warn(t, "Full access allows commands without approval."));
            }
        } else {
            summary = summary.child(hint(
                t,
                "The thread controls the model and access at run time.",
            ));
        }
    }
    if f.thread_mode == "continue" {
        summary = summary.child(hint(
            t,
            if f.send_mode == "auto" {
                "May steer a running turn."
            } else {
                "Queues behind a running turn."
            },
        ));
    }
    if f.schedule_mode == "webhook" {
        summary = summary.child(warn(
            t,
            "An accepted webhook can start a turn with external input.",
        ));
    } else if !f.gate_script.text.trim().is_empty() {
        summary = summary.child(warn(
            t,
            format!("Runs this shell command first\n{}", f.gate_script.text),
        ));
    }
    list = list.child(summary);
    list.child(heading(t, "Prompt"))
        .child(label(&f.prompt.text, 13., 450., t.ink).wrap().w_full())
}

pub(super) fn view(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let p = &s.tasks;
    let query = p.query.text.to_lowercase();
    match p.page {
        Page::Edit => edit(s, t, list),
        Page::Schedule => timing(s, t, data, list),
        Page::Destination => destination(s, t, data, list),
        Page::Projects => {
            list = list.child(search(s, t));
            for project in s.projects().filter(|project| {
                (!project.archived || project.id == p.form.project_id)
                    && project.title.to_lowercase().contains(&query)
            }) {
                let id = project.id.clone();
                list = list.child(
                    panels::line(
                        t,
                        format!("task-project-{id}"),
                        &project.title,
                        id == p.form.project_id,
                    )
                    .on_press(move |s: &mut State| s.task_project(id.clone())),
                );
            }
            list
        }
        Page::Threads => {
            list = list.child(search(s, t)).child(
                panels::line(
                    t,
                    "task-unbound",
                    "Start one on the first run",
                    p.form.thread_id.is_empty(),
                )
                .on_press(|s: &mut State| {
                    s.tasks.form.detach();
                    s.tasks.go(Page::Destination)
                }),
            );
            for row in s.workspace.threads.iter().filter(|row| {
                !row.archived
                    && row.project_id == p.form.project_id
                    && row.title.to_lowercase().contains(&query)
            }) {
                let id = row.id.clone();
                list = list.child(
                    panels::line(
                        t,
                        format!("task-dest-{id}"),
                        thread(s, &id),
                        id == p.form.thread_id,
                    )
                    .on_press(move |s: &mut State| {
                        let Some(current) = s.lookup_thread(&id) else {
                            return;
                        };
                        let model = current.model_selection.clone();
                        s.tasks.form.thread_id.clone_from(&id);
                        s.task_model(model);
                        s.tasks.go(Page::Destination);
                    }),
                );
            }
            list
        }
        Page::Model => models::view(
            s,
            t,
            list.child(
                search(s, t)
                    .on_input_change(picker::changed)
                    .on_key_preview(picker::navigate)
                    .on_submit(models::submit),
            ),
        ),
        Page::Traits => catalog::traits(s, t, list),
        Page::Review => review(s, t, list),
        _ => list,
    }
}
