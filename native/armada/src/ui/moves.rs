use super::*;
use crate::protocol::Item;

pub(super) fn title(s: &State) -> &'static str {
    if s.moves.adopt {
        "Take ownership?"
    } else if s.moves.target.is_some() {
        "Review transfer"
    } else {
        "Move conversation"
    }
}

fn hint(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 450., t.muted).w_full().wrap()
}

pub(super) fn card(s: &State, t: Theme, item: &Item, mut block: El) -> El {
    block = block
        .padding(14.)
        .radius(11.)
        .border(1., t.line)
        .child(label(&item.text, 14., 590., t.ink).w_full().wrap());
    if let Some(detail) = &item.detail
        && !detail.is_empty()
    {
        block = block.child(hint(t, detail));
    }
    if item.handoff_request.is_none() {
        return block.child(label(&item.status, 13., 550., t.accent).w_full().wrap());
    }
    let id = item.id.clone();
    let allowed = s.live
        && s.workspace.move_threads
        && item.source_thread_id == s.target.thread
        && s.thread().is_some_and(|t| t.can_start && !t.archived);
    block.child(
        row()
            .center_y()
            .gap(8.)
            .w_full()
            .child(
                label(
                    if allowed {
                        "Waiting for your decision"
                    } else {
                        "Needs permission to move this conversation"
                    },
                    12.5,
                    490.,
                    t.muted,
                )
                .grow(1.)
                .shrink()
                .wrap(),
            )
            .child(
                t.primary(format!("review-move-{id}"), "Review move")
                    .disabled(!allowed || s.action_in_progress())
                    .on_press(move |s: &mut State| s.start_move(Some(id.clone()))),
            ),
    )
}

pub(super) fn banner(s: &State, t: Theme, pad: f32) -> El {
    let Some(thread) = s.thread() else {
        return el();
    };
    let bar = row()
        .w_full()
        .gap(7.)
        .center_y()
        .px(12.)
        .py(8.)
        .fill(t.side)
        .radius(10.);
    let wrap = |content: El| col().px(pad).py(5.).w_full().child(content);
    let blocked = !s.live || s.action_in_progress();
    let Some(m) = &thread.movement else {
        if !thread.adopt {
            return el();
        }
        return wrap(
            bar.child(
                hint(
                    t,
                    "This conversation still has the linked machine’s restrictions.",
                )
                .grow(1.)
                .shrink(),
            )
            .child(
                t.button("adopt-thread", "Take ownership")
                    .disabled(!s.workspace.adopt || blocked)
                    .on_press(State::review_adoption),
            ),
        );
    };
    let heading = match m.state.as_str() {
        "pending" => format!("Moving to {} when the agent finishes", m.label),
        "departing" => format!("Moving to {}…", m.label),
        "departed" => format!("Moved to {} · This copy is read-only", m.label),
        _ => format!("Could not move to {}", m.label),
    };
    let mut text = col()
        .grow(1.)
        .shrink()
        .gap(3.)
        .child(label(heading, 13.5, 550., t.ink).w_full().wrap());
    if let Some(error) = &m.error {
        text = text.child(
            label(error, 12.5, 450., t.error)
                .w_full()
                .wrap()
                .max_lines(4),
        );
    }
    let mut bar = bar.child(text);
    if m.state == "failed" && s.can_move() {
        bar = bar.child(
            t.button("retry-move", "Try again")
                .disabled(blocked)
                .on_press(State::show_move),
        );
    }
    if matches!(m.state.as_str(), "pending" | "failed") && s.workspace.cancel_move {
        bar = bar.child(
            t.button(
                "cancel-move",
                if m.state == "failed" {
                    "Dismiss"
                } else {
                    "Cancel move"
                },
            )
            .disabled(blocked)
            .on_press(State::cancel_move),
        );
    }
    if m.state == "departed" && m.thread_id.is_some() {
        if s.windows.detached() {
            bar = bar.child(
                t.button("reattach-move", "Return to main window")
                    .on_press(State::return_thread_window),
            );
        } else if s
            .connections
            .find(&m.environment_id)
            .is_some_and(|h| h.enabled)
        {
            bar = bar.child(
                t.primary("follow-move", "Open conversation")
                    .disabled(blocked)
                    .on_press(State::follow_move),
            );
        } else if s.workspace.peer_support {
            bar = bar.child(
                t.primary("read-departure", "Read conversation")
                    .disabled(blocked)
                    .on_press(State::read_departure),
            );
        } else {
            bar = bar.child(
                t.button("pair-move", "Connect to machine")
                    .disabled(blocked)
                    .on_press(State::show_connections),
            );
        }
        if !s.draft.input.text.is_empty() {
            bar = bar.child(
                t.button("copy-moved-draft", "Copy draft")
                    .on_press(|s: &mut State, tx: &mut Tx| tx.copy(s.draft.input.text.clone())),
            );
        }
    }
    wrap(bar)
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let m = &s.moves;
    list = list.gap(9.);
    if let Some(error) = &m.error {
        list = list.child(label(error, 13., 490., t.error).w_full().wrap());
    }
    if m.pending.is_some() {
        return list.child(hint(t, "Waiting for the server…"));
    }
    if m.adopt {
        let message = "The agent can work under your permissions once you remove the restrictions set by the link.";
        return list.child(hint(t, message)).child(
            t.primary("confirm-adopt", "Take ownership")
                .on_press(State::submit_move),
        );
    }
    let Some(data) = &m.options else {
        if m.error.is_some() {
            let card = m.card.clone();
            return list.child(
                t.button("retry-options", "Try again")
                    .on_press(move |s: &mut State| s.start_move(card.clone())),
            );
        }
        return list.child(hint(t, "Checking linked machines…"));
    };
    let suggestion = m
        .card
        .as_ref()
        .and_then(|id| s.handoff_card(id))
        .and_then(|c| c.environment_id.as_ref());
    let Some(target) = &m.target else {
        list = list.child(hint(
            t,
            if data.options.is_empty() {
                "Link a machine first, then return here to move this conversation."
            } else {
                "Choose a linked machine to continue on."
            },
        ));
        for opt in &data.options {
            let id = opt.environment_id.clone();
            let active = opt.reason.is_none() || opt.choose;
            let name = if suggestion == Some(&id) {
                format!("{} · Suggested", opt.label)
            } else {
                opt.label.clone()
            };
            list = list.child(
                super::panels::line(t, format!("move-{id}"), name, false)
                    .disabled(!active)
                    .on_press(move |s: &mut State| s.choose_machine(&id)),
            );
            if let Some(reason) = &opt.reason {
                list = list.child(hint(t, reason));
            }
        }
        let mut actions = row().w_full().center_y().gap(8.).child(
            t.button("move-peers", "Linked machines")
                .on_press(State::show_peers),
        );
        if m.card.is_some() {
            actions = actions.child(spacer()).child(
                t.button("decline-move", "Decline request")
                    .disabled(!s.workspace.cancel_move)
                    .on_press(State::decline_move),
            );
        }
        return list.child(t.separator()).child(actions);
    };
    list = list.child(
        label(format!("Continue on {}", target.label), 15., 590., t.ink)
            .w_full()
            .wrap(),
    );
    if target.choose {
        let guidance = if target.projects.is_empty() {
            "Enter the project ID from the destination machine."
        } else {
            "Choose a destination project or enter its ID."
        };
        list = list.child(hint(t, guidance));
        for p in &target.projects {
            let id = p.id.clone();
            list = list.child(
                super::panels::line(
                    t,
                    format!("move-project-{id}"),
                    format!("{} · {}", p.title, p.workspace_root),
                    m.project.text.trim() == id,
                )
                .on_press(move |s: &mut State| s.moves.project = rune::TextEdit::new(&id)),
            );
        }
        list = list.child(
            text_input(&m.project, TextStyle::new(14., 450.))
                .key("move-project")
                .label("Destination project ID")
                .single_line()
                .w_full()
                .h(40.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .placeholder("Project ID", t.muted)
                .on_edit(|s: &mut State| &mut s.moves.project),
        );
    }
    let files = if data.scratch {
        "Scratch files"
    } else {
        "unpushed commits and working files"
    };
    let warning = format!(
        "This moves the conversation and {files}. The original conversation becomes read-only."
    );
    list = list.child(hint(t, warning));
    if m.card.is_some() {
        list = list.child(hint(
            t,
            "The agent will continue there using the requested instructions.",
        ));
    }
    if s.files.tabs.iter().any(crate::files::Editor::dirty) {
        list = list.child(
            label(
                "Unsaved editor changes stay here. Save them first to include them.",
                13.,
                490.,
                t.warning,
            )
            .w_full()
            .wrap(),
        );
    }
    list.child(
        row()
            .w_full()
            .center_y()
            .gap(9.)
            .child(
                t.button("move-back", "Back")
                    .on_press(|s: &mut State| s.moves.back()),
            )
            .child(spacer())
            .child(
                t.primary("confirm-move", "Move conversation")
                    .disabled(!s.live || (target.choose && m.project.text.trim().is_empty()))
                    .on_press(State::submit_move),
            ),
    )
}
