use super::*;
use crate::protocol::Item;
use rune_kit::MarkdownStyle;

fn setup(t: Theme) -> El {
    row()
        .key("welcome-setup")
        .center()
        .gap(6.)
        .child(
            t.button("welcome-agents", "Providers")
                .on_press(State::show_providers),
        )
        .child(
            t.button("welcome-import", "Import projects and threads")
                .on_press(State::show_imports),
        )
        .child(
            t.button("welcome-devices", "Device access")
                .on_press(State::show_devices),
        )
}

fn plural(count: u64, one: &str) -> String {
    format!("{count} {one}{}", if count == 1 { "" } else { "s" })
}

fn carry_over(s: &State, t: Theme) -> Option<El> {
    use crate::carry_over::Outcome;
    let carry = &s.carry_over;
    let notice = |key: &'static str, glyph, color, text: String| {
        row()
            .key(key)
            .w_full()
            .max_w(520.)
            .center_y()
            .gap(8.)
            .child(icon(glyph, 15.).color(color))
            .child(label(text, 13., 480., color).grow(1.).shrink().wrap())
            .child(
                t.tool("carry-over-clear", "Dismiss", &ic::CLOSE)
                    .on_press(State::clear_carry_over_outcome),
            )
    };
    match &carry.outcome {
        Some(Outcome::Done(counts)) => {
            let text = format!(
                "Brought over {} and {} from T3 Code. T3 Connect and network access need \
                 turning on again.",
                plural(counts.projects, "project"),
                plural(counts.threads, "thread"),
            );
            return Some(notice("carry-over-done", &ic::CIRCLE_CHECK, t.ok, text));
        }
        Some(Outcome::Failed(error)) => {
            let text = format!("{error} T3 Code data was not brought over.");
            return Some(notice("carry-over-failed", &ic::WARNING, t.error, text));
        }
        None => (),
    }
    if !s.carry_over_offered() {
        return None;
    }
    let source = carry.source.as_deref().unwrap_or("~/.t3");
    if carry.confirming {
        let para = |text: String| label(text, 13., 460., t.muted).w_full().wrap();
        let copied = format!(
            "Armada copies your projects, threads, settings, keybindings, attachments, \
             workflows and saved sign-ins from {source}. T3 Code's own data is only read and \
             stays as it is."
        );
        let restart = "The local server restarts while it copies. Anything Armada already \
                       keeps there moves to a backup folder in its data folder.";
        let actions = row()
            .gap(7.)
            .child(
                t.primary("carry-over-start", "Bring over")
                    .disabled(!s.live)
                    .on_press(State::start_carry_over),
            )
            .child(
                t.button("carry-over-cancel", "Cancel")
                    .border(1., t.line)
                    .on_press(State::cancel_carry_over),
            );
        return Some(
            col()
                .key("carry-over-confirm")
                .max_w(520.)
                .gap(10.)
                .padding(14.)
                .fill(t.side)
                .radius(10.)
                .child(label("Bring over T3 Code data?", 14., 600., t.ink))
                .child(para(copied))
                .child(para(restart.into()))
                .child(actions),
        );
    }
    if carry.dismissed {
        return None;
    }
    Some(
        row()
            .key("carry-over-offer")
            .center()
            .gap(4.)
            .child(
                t.button("carry-over", "Bring over T3 Code data")
                    .on_press(State::ask_carry_over),
            )
            .child(
                t.tool("carry-over-dismiss", "Hide this offer", &ic::CLOSE)
                    .on_press(State::dismiss_carry_over),
            ),
    )
}

fn empty(s: &State, t: Theme) -> El {
    let mut page = col().grow(1.).shrink().w_full().center().gap(14.);
    if !s.live {
        let status = match s.connection.as_str() {
            _ if s.carry_over.running => "Bringing over T3 Code data",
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
                && s.recovery.message.is_none()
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
            )
            .children(super::bots::welcome(s, t))
            .child(setup(t))
            .children(carry_over(s, t));
    };
    if s.details.loading {
        return page
            .key("loading")
            .child(label("Loading conversation", 14., 500., t.muted));
    }
    if let Some(chat) = super::bots::empty_chat(s, t) {
        return page.key("welcome-bot-chat").child(chat);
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
    page = page
        .key("welcome")
        .child(quick)
        .children(super::bots::welcome(s, t));
    if s.workspace.older == 0 && s.workspace.threads.len() <= 1 && !s.windows.detached() {
        page = page.child(setup(t));
    }
    page.children(carry_over(s, t))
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
        "feedback_request" => return super::reports::card(t, item, block),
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
        _ => return super::activity::row_view(s, item, t, block),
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
