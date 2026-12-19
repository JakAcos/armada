use super::*;
use crate::library::linked::Reading;
use crate::protocol::Item;

fn hint(t: Theme, copy: impl Into<String>) -> El {
    label(copy, 13., 460., t.muted).w_full().wrap()
}

pub(super) fn actions(s: &State, t: Theme, read: &Reading) -> El {
    let mut group = col().key("linked-controls").w_full().gap(9.).padding(12.);
    let Some(current) = &read.display else {
        return group.child(hint(t, "Reading through the current machine…").key("linked-loading"));
    };
    let status = if current.error.is_some() {
        "Offline"
    } else if !current.live {
        "Connecting…"
    } else if current.working {
        "Working"
    } else {
        "Read only"
    };
    group = group.child(
        label(
            format!("{}   ·   {status}", current.machine),
            13.,
            580.,
            t.ink,
        )
        .key("linked-status")
        .w_full()
        .truncate(),
    );
    if let Some(error) = &current.error {
        group = group.child(hint(t, error).max_lines(4)).child(
            t.button("retry-linked", "Try again")
                .on_press(State::retry_linked),
        );
    }
    if read.pair.is_some() {
        return group.child(hint(t, "Connecting this desktop…"));
    }
    if read.confirm && read.may_pair() {
        let prompt = format!(
            "Add {} to this desktop? This saves a connection so you can open the conversation directly.",
            current.machine
        );
        return group.child(hint(t, prompt).key("linked-confirm")).child(
            row()
                .key("linked-pair-actions")
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    t.button("cancel-linked", "Cancel")
                        .on_press(State::confirm_linked_connection),
                )
                .child(
                    t.primary("pair-linked", "Connect desktop")
                        .on_press(State::pair_linked),
                ),
        );
    }
    if s.windows.detached() {
        return group;
    }
    let saved = s.connections.find(&read.target.environment_id);
    if saved.is_some_and(|entry| entry.enabled) {
        return group.child(
            t.primary("open-linked", "Open directly")
                .disabled(s.action_in_progress() || s.connections.request.is_some())
                .on_press(State::open_directly),
        );
    }
    if saved.is_none() && read.may_pair() {
        return group.child(
            row()
                .key("linked-via")
                .w_full()
                .center_y()
                .gap(6.)
                .child(
                    hint(
                        t,
                        if s.local() {
                            "Via this computer".to_owned()
                        } else {
                            format!("Via {}", s.environment_name())
                        },
                    )
                    .shrink(),
                )
                .child(spacer())
                .child(
                    t.button("connect-linked", "Connect directly…")
                        .on_press(State::confirm_linked_connection),
                ),
        );
    }
    group.child(
        t.button("manage-linked", "Manage connections")
            .on_press(State::show_connections),
    )
}

pub(super) fn history(t: Theme, read: &Reading) -> Option<El> {
    let current = read.display.as_ref()?;
    if !current.has_more {
        return None;
    }
    Some(
        t.button(
            "linked-earlier",
            if current.history_busy {
                "Loading earlier messages…"
            } else if current.history_failed {
                "Try loading earlier messages again"
            } else {
                "Load earlier messages"
            },
        )
        .disabled(!current.live || current.history_busy)
        .on_press(State::linked_history),
    )
}

pub(super) fn work(t: Theme, read: &Reading, item: &Item) -> El {
    let id = item.id.clone();
    let expanded = read.expanded.as_ref() == Some(&id);
    let kind = match item.kind.as_str() {
        "command_execution" => "Command".into(),
        "file_change" => "File change".into(),
        "checkpoint" => "Checkpoint".into(),
        "approval_request" => "Approval".into(),
        "user_input_request" => "Question".into(),
        _ => item.kind.replace('_', " "),
    };
    let name = if item.text.trim().is_empty() {
        kind
    } else {
        format!("{kind}   {}", item.text.lines().next().unwrap_or_default())
    };
    let mut block = col()
        .key(format!("work-linked-{id}"))
        .w_full()
        .gap(7.)
        .child(
            t.chip(
                format!("detail-linked-{id}"),
                name,
                if expanded {
                    &ic::CHEVRON_DOWN
                } else {
                    &ic::CHEVRON_RIGHT
                },
            )
            .shrink()
            .on_press(move |s: &mut State| s.linked_item(&id)),
        );
    if !expanded {
        return block;
    }
    let Some(body) = &read.body else {
        return block.child(hint(t, "Loading details…"));
    };
    if let Some(error) = &body.error {
        return block.child(hint(t, error));
    }
    for value in [body.text.as_deref(), body.detail.as_deref()]
        .into_iter()
        .flatten()
        .filter(|v| !v.is_empty())
    {
        block = block.child(
            label(value, 12.5, 430., t.ink)
                .font(TextStyle::new(12.5, 420.).lh(19.).mono())
                .w_full()
                .wrap()
                .selectable(true)
                .padding(10.)
                .radius(8.)
                .fill(t.side),
        );
    }
    block
}
