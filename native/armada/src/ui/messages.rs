use super::*;
use crate::protocol::Item;
use rune_kit::MarkdownStyle;

fn empty(s: &State, t: Theme) -> El {
    let mut page = col().grow(1.).shrink().w_full().center().gap(14.);
    if !s.live {
        let status = match s.connection.as_str() {
            "offline" => "Server offline",
            "blocked" => "Connection blocked",
            "backoff" => "Reconnecting to your workspace",
            _ => "Connecting to your workspace",
        };
        page = page
            .key("connecting")
            .child(icon(&LOGO, 36.).color(t.accent))
            .child(label(status, 16., 540., t.ink));
        if !s.local() || matches!(s.connection.as_str(), "blocked" | "backoff" | "offline") {
            let mut actions = row().center().gap(7.);
            if let Some(host) = s
                .connections
                .hosts
                .iter()
                .find(|host| s.selected_environment(host))
                && matches!(s.connection.as_str(), "blocked" | "backoff" | "offline")
            {
                let id = host.id.clone();
                actions = actions.child(
                    t.primary("retry-workspace", "Retry connection")
                        .disabled(s.connections.request.is_some())
                        .on_press(move |s: &mut State| {
                            s.connection_command(json!({"type":"retry","environmentId":id}))
                        }),
                );
            }
            page = page.child(
                actions.child(
                    t.button("switch-workspace", "Switch environment")
                        .border(1., t.line)
                        .on_press(State::show_connections),
                ),
            );
        }
        return page;
    }
    let Some(project) = s.project() else {
        return page
            .key("choose-project")
            .child(icon(&LOGO, 40.).color(t.accent))
            .child(label("Open your first project", 24., 600., t.ink))
            .child(
                t.primary("open-project", "Choose folder")
                    .on_press(State::pick_project),
            );
    };
    if s.details.loading {
        return page
            .key("loading")
            .child(label("Loading conversation", 14., 500., t.muted));
    }
    page = page
        .child(icon(&LOGO, 39.).color(t.accent))
        .child(label("What would you like to build?", 26., 610., t.ink))
        .child(
            row()
                .center()
                .gap(6.)
                .child(icon(&ic::FOLDER, 15.).color(t.muted))
                .child(label(&project.title, 13., 480., t.muted)),
        );
    let mut quick = row().center().pt(8.).gap(7.);
    for (key, name, prompt) in [
        (
            "explore",
            "Explore code",
            "Walk me through this project and its main entry points.",
        ),
        (
            "review",
            "Review changes",
            "Review the current diff for bugs and missing tests.",
        ),
        (
            "test",
            "Run tests",
            "Find and run the tests for my changes. Explain any failures.",
        ),
    ] {
        quick = quick.child(t.button(key, name).border(1., t.line).on_press(
            move |s: &mut State, tx: &mut Tx| {
                s.draft.input.insert(prompt);
                tx.focus("composer", false);
            },
        ));
    }
    page.key("welcome").child(quick)
}

fn message(s: &State, item: &Item, t: Theme) -> El {
    let id = item.id.clone();
    let mut block = col().key(format!("item-{id}")).w_full().gap(7.);
    match item.kind.as_str() {
        "user_message" => {
            if item.fresh_context {
                block = block.child(
                    row()
                        .key(format!("fresh-{id}"))
                        .center_y()
                        .gap(9.)
                        .w_full()
                        .py(10.)
                        .child(t.separator().grow(1.).shrink())
                        .child(label("New session", 12.5, 530., t.muted))
                        .child(t.separator().grow(1.).shrink()),
                );
            }
            let mut bubble = col()
                .w_full()
                .gap(5.)
                .padding(14.)
                .fill(t.side)
                .radius(12.)
                .child(super::find::plain(
                    s,
                    t,
                    item,
                    super::context::prompt(item, t),
                ));
            bubble = super::media::links(s, bubble, item, t);
            block = block.pt(8.).pb(2.).child(bubble);
            if let Some(message) = item
                .message_id
                .as_ref()
                .filter(|message| s.can_rewind(message))
            {
                let message = message.clone();
                block = block.child(
                    row().w_full().child(spacer()).child(
                        t.chip(format!("rewind-{id}"), "Edit from here", &ic::CLOCK)
                            .on_press(move |s: &mut State| s.preview_rewind(message.clone())),
                    ),
                );
            }
        }
        "assistant_message" | "proposed_plan" => {
            if item.kind == "proposed_plan" {
                block = block.child(super::plans::header(s, item, t));
            }
            let links = item.inline_files.clone();
            let rendered = super::media::images(s, item, super::find::markdown(s, item))
                .code_link(t.accent, move |code| {
                    links
                        .iter()
                        .find(|(span, _)| span == code)
                        .map(|(_, file)| file.clone())
                })
                .link_help(|href| Some(href.chars().take(512).collect()))
                .on_link_secondary(State::link_menu)
                .key(format!("content-{id}"))
                .selectable(true)
                .wrap_anywhere(true)
                .on_link_tx(State::message_link)
                .render(&MarkdownStyle::neutral(t.dark));
            let copy = id.clone();
            let mut tools = row().center_y().gap(4.).child(
                t.tool(format!("copy-{id}"), "Copy message", &ic::COPY)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if let Some(item) = s.details.items.iter().find(|i| i.id == copy) {
                            tx.copy(item.text.clone());
                        }
                    }),
            );
            if item.kind == "assistant_message"
                && !item.text.trim().is_empty()
                && s.can_attach()
                && s.target.thread.is_some()
            {
                let reply = id.clone();
                tools=tools.child(t.button(format!("reply-{id}"),"Reply")
                    .disabled(s.references.busy()||s.sending())
                    .on_press(move|s:&mut State|s.request_reference(json!({"kind":"response","threadId":s.target.thread,"itemId":reply}))));
            }
            tools = super::plans::actions(s, item, t, tools);
            if let Some((source, run_id)) = s.details.fork_source(item) {
                let run_id = run_id.to_owned();
                let source = source.to_owned();
                tools = tools.child(t.chip(format!("fork-{id}"), "Fork", &BRANCH).on_press(
                    move |s: &mut State| {
                        s.command(json!({"action":"fork","threadId":source,"runId":run_id}));
                    },
                ));
            }
            if let Some(turn) = item
                .run_id
                .as_deref()
                .and_then(|run| s.checkpoints.for_run(run))
                && turn.count > 0
            {
                tools = tools.child(super::checkpoints::link(
                    turn,
                    t,
                    format!("turn-patch-{id}"),
                ));
            }
            block = super::media::links(s, block.pt(5.).child(rendered), item, t).child(tools);
        }
        "handoff_request" => return super::moves::card(s, t, item, block),
        "link_request" => return super::peers::card(s, t, item, block),
        "secret_request" => return super::private_input::card(s, t, item, block),
        "todo_list" => {
            block = block.padding(12.).radius(10.).border(1., t.line);
            if !item.text.is_empty() {
                block = block.child(label(&item.text, 13., 500., t.ink).w_full().wrap());
            }
            for step in &item.steps {
                let done = step.status == "completed";
                block = block.child(
                    row()
                        .center_y()
                        .gap(8.)
                        .child(if done {
                            icon(&ic::CIRCLE_CHECK, 14.).color(t.ok)
                        } else {
                            el().size(14., 14.).radius(7.).border(
                                1.5,
                                if step.status == "running" {
                                    t.accent
                                } else {
                                    t.line
                                },
                            )
                        })
                        .child(
                            label(&step.text, 13., 450., if done { t.muted } else { t.ink })
                                .grow(1.)
                                .shrink()
                                .wrap(),
                        ),
                );
            }
        }
        "error" | "system_notice" => {
            block = block.child(
                label(
                    &item.text,
                    13.,
                    450.,
                    if item.kind == "error" {
                        t.error
                    } else {
                        t.muted
                    },
                )
                .w_full()
                .wrap()
                .selectable(true),
            );
        }
        kind => {
            let title = match kind {
                "command_execution" => "Command",
                "reasoning" => "Reasoning",
                "file_change" => "Edit",
                "approval_request" => "Approval",
                "user_input_request" => "Question",
                "file_search" => "Search",
                "web_search" => "Web",
                "checkpoint" => "Checkpoint",
                "subagent" => "Subagent",
                "dynamic_tool" => "Tool",
                "notification" => "Update",
                "run_interrupt_request" | "run_interrupt_result" => "Stop",
                _ => "Activity",
            };
            let expanded = s.details.expanded.contains(&item.id);
            let toggle = id.clone();
            let checkpoint = if kind == "checkpoint" {
                item.run_id
                    .as_deref()
                    .and_then(|run| s.checkpoints.for_run(run))
                    .map(|turn| turn.turn)
            } else {
                None
            };
            let tint = if item.status == "failed" || item.exit_code.is_some_and(|c| c != 0) {
                t.error
            } else if item.status == "running" {
                t.accent
            } else {
                t.muted
            };
            let summary_text = item.text.lines().next().unwrap_or_default();
            let summary_text = if matches!(kind, "file_change" | "approval_request") {
                s.workspace_cwd()
                    .and_then(|cwd| std::path::Path::new(summary_text).strip_prefix(cwd).ok())
                    .and_then(|path| path.to_str())
                    .filter(|path| !path.is_empty())
                    .unwrap_or(summary_text)
            } else {
                summary_text
            };
            let mut summary = row()
                .key(format!("toggle-{id}"))
                .role("button")
                .label(format!("{title} details"))
                .focusable(true)
                .center_y()
                .w_full()
                .gap(7.)
                .px(5.)
                .h(26.)
                .radius(6.)
                .hover_fill(t.hover)
                .child(
                    icon(
                        if expanded {
                            &ic::CHEVRON_DOWN
                        } else {
                            &ic::CHEVRON_RIGHT
                        },
                        13.,
                    )
                    .color(tint),
                )
                .child(label(title, 12.5, 580., tint))
                .child(
                    label(summary_text, 12.5, 430., t.muted)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .on_press(move |s: &mut State| {
                    if let Some(number) = checkpoint {
                        s.show_checkpoints(crate::checkpoints::Page::Turn(number));
                    } else if !s.details.expanded.remove(&toggle) {
                        s.details.expanded.insert(toggle.clone());
                    }
                });
            if let Some(n) = item.additions {
                summary = summary.child(label(format!("+{n}"), 12., 550., t.ok));
            }
            if let Some(n) = item.deletions {
                summary = summary.child(label(format!("-{n}"), 12., 550., t.error));
            }
            block = block.child(summary);
            if expanded {
                let mut info = col().w_full().gap(7.).padding(12.).radius(9.).fill(t.side);
                for value in [Some(&item.text), item.detail.as_ref()]
                    .into_iter()
                    .flatten()
                {
                    info = info.child(
                        text(value.clone())
                            .font(TextStyle::new(12.5, 420.).lh(19.).mono())
                            .color(t.ink)
                            .w_full()
                            .wrap()
                            .selectable(true),
                    );
                }
                if kind == "file_change" {
                    let path = item.text.clone();
                    let open = t
                        .chip(format!("open-changed-{id}"), "Open file", &ic::FILE_CODE)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.follow(&path, true, crate::file_links::Open::Default, tx)
                        });
                    info = info.child(crate::file_links::workspace_file(open, s, &item.text));
                }
                if let Some(thread) = &item.child_thread_id {
                    let thread = thread.clone();
                    info = info.child(t.button(format!("child-{id}"), "Open subagent").on_press(
                        move |s: &mut State, tx: &mut Tx| s.open_related(thread.clone(), tx),
                    ));
                }
                block = block.child(info);
            }
        }
    }
    block
}

fn gap(s: &State, t: Theme, mut list: El, before: &str) -> El {
    if let Some(seams) = s.details.gaps.get(before) {
        for seam in seams {
            let id = seam.clone();
            list = list.child(
                t.button(
                    format!("gap-{id}"),
                    if s.details.loading {
                        "Loading messages"
                    } else {
                        "Load messages between these turns"
                    },
                )
                .disabled(s.details.loading)
                .w_full()
                .border(1., t.line)
                .on_press(move |s: &mut State| {
                    s.command(
                        json!({"action":"history","threadId":s.target.thread,"gapSeamItemId":id}),
                    );
                }),
            );
        }
    }
    list
}

pub(super) fn view(s: &State, t: Theme, pad: f32) -> El {
    if s.details.items.is_empty() && !s.details.has_more && s.details.queue.is_empty() {
        return empty(s, t);
    }
    let mut list = col().w_full().px(pad).py(18.).gap(9.);
    if s.details.has_more {
        list = list.child(
            t.button(
                "older",
                if s.details.loading {
                    "Loading history"
                } else {
                    "Load earlier messages"
                },
            )
            .disabled(s.details.loading)
            .on_press(|s: &mut State| s.thread_action("history")),
        );
    }
    for item in &s.details.items {
        list = gap(s, t, list, &item.id);
        list = list.child(message(s, item, t));
        if let Some(count) = item.deferred {
            let id = item.id.clone();
            list = list.child(
                t.button(
                    format!("work-{id}"),
                    format!("Show {count} more activities"),
                )
                .disabled(s.details.loading)
                .on_press(move |s: &mut State| {
                    s.command(
                        json!({"action":"history","threadId":s.target.thread,"workAnchorId":id}),
                    );
                }),
            );
        }
    }
    list = gap(s, t, list, "");
    if let Some(thread) = s.thread() {
        if let Some(error) = &thread.error {
            list = list.child(
                label(error, 13., 450., t.error)
                    .key("run-error")
                    .wrap()
                    .w_full(),
            );
        }
        if s.busy() {
            list = list.child(
                row()
                    .key("run-state")
                    .gap(8.)
                    .h(26.)
                    .center_y()
                    .child(dot(t.ok))
                    .child(label(&thread.status, 13., 470., t.muted)),
            );
        }
    }
    let list = super::queue::rows(s, t, list);
    col()
        .key("conversation")
        .grow(1.)
        .shrink()
        .w_full()
        .scroll(ScrollSpec { stick_bottom: true })
        .child(list.key("timeline"))
}
