use super::*;
use crate::connections::Environment;
use crate::server_update::{Progress, stage_label};

fn running_text(progress: Option<&Progress>) -> String {
    match progress {
        Some(Progress::Running {
            stage,
            target_version,
        }) => format!("Updating to t3@{target_version} · {}", stage_label(stage)),
        _ => "Updating…".into(),
    }
}

/// A short word for the Connections list row.
pub(super) fn badge(s: &State, t: Theme, host: &Environment) -> Option<El> {
    let updates = &s.server_updates;
    let (text, color) = if updates.busy(&host.id) {
        ("Updating", t.warning)
    } else if updates.failure(&host.id).is_some() {
        ("Update failed", t.error)
    } else if host.outdated {
        ("Needs update", t.error)
    } else if let Some(offer) = updates.offer(&host.id) {
        if offer.update || offer.copy.is_some() {
            ("Update available", t.warning)
        } else {
            ("Outdated", t.warning)
        }
    } else if !s.selected_environment(host)
        && s.connections
            .statuses
            .get(&host.id)
            .is_some_and(|st| st.phase == "connected" && st.server_behind)
    {
        // Whether it can be updated is only known once it is the selected environment.
        ("Outdated", t.warning)
    } else {
        return None;
    };
    Some(label(text, 11.5, 520., color).key(format!("update-badge-{}", host.id)))
}

/// The update section of an environment's Connections page.
pub(super) fn section(s: &State, t: Theme, host: &Environment) -> Option<El> {
    let updates = &s.server_updates;
    let id = host.id.as_str();
    let selected = s.selected_environment(host);
    let offer = updates.offer(id);
    let behind = !selected
        && s.connections
            .statuses
            .get(id)
            .is_some_and(|st| st.phase == "connected" && st.server_behind);
    let busy = updates.busy(id);
    let failure = updates.failure(id);
    let done = updates.done(id);
    if !busy && failure.is_none() && done.is_none() && offer.is_none() && !host.outdated && !behind
    {
        return None;
    }
    let mut card = col()
        .key("server-update")
        .w_full()
        .gap(8.)
        .padding(10.)
        .radius(8.)
        .fill(t.side);
    if busy {
        return Some(
            card.child(
                label(running_text(updates.running(id)), 13., 500., t.ink)
                    .key("server-update-progress")
                    .w_full()
                    .wrap(),
            ),
        );
    }
    if let Some(message) = failure {
        card = card.child(
            label(format!("Update failed. {message}"), 13., 470., t.error)
                .key("server-update-failure")
                .w_full()
                .wrap(),
        );
    } else if let Some(version) = done {
        card = card.child(
            label(format!("Updated to t3@{version}."), 13., 500., t.ok)
                .key("server-update-done")
                .w_full()
                .wrap(),
        );
    } else if let Some(offer) = offer {
        card = card.child(
            label(
                format!(
                    "This server runs t3@{}. Armada expects t3@{}.",
                    offer.server_version, offer.target_version
                ),
                13.,
                470.,
                t.ink,
            )
            .w_full()
            .wrap(),
        );
    } else if behind {
        card = card.child(
            label(
                "This server runs an older version. Switch to this environment to update it.",
                13.,
                470.,
                t.ink,
            )
            .w_full()
            .wrap(),
        );
    }
    if s.windows.detached() || done.is_some() {
        return Some(card);
    }
    let retry = if failure.is_some() {
        "Retry update"
    } else {
        "Update"
    };
    let owned = id.to_owned();
    if updates.confirming.as_deref() == Some(id)
        && let Some(prompt) = offer.and_then(|o| o.confirm.as_deref())
    {
        return Some(
            card.child(label(prompt, 13., 470., t.warning).w_full().wrap())
                .child(
                    row()
                        .w_full()
                        .gap(7.)
                        .child(spacer())
                        .child(
                            t.button("server-update-cancel", "Cancel")
                                .on_press(|s: &mut State| s.server_updates.confirming = None),
                        )
                        .child(
                            t.primary("server-update-confirm", "Update and relaunch")
                                .on_press(move |s: &mut State| {
                                    s.update_server(owned.clone(), true)
                                }),
                        ),
                ),
        );
    }
    if host.outdated || offer.is_some_and(|o| o.update) {
        return Some(
            card.child(
                t.primary("server-update", retry)
                    .disabled(s.connections.request.is_some())
                    .on_press(move |s: &mut State| s.update_server(owned.clone(), false)),
            ),
        );
    }
    if let Some(copy) = offer.and_then(|o| o.copy.as_ref()) {
        let command = copy.command.clone();
        card = card
            .child(
                label(&copy.command, 12.5, 480., t.ink)
                    .w_full()
                    .wrap()
                    .selectable(true),
            )
            .child(label(&copy.hint, 12., 450., t.muted).w_full().wrap())
            .child(
                t.button("server-update-copy", &copy.label)
                    .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(command.clone())),
            );
    } else if let Some(note) = offer.and_then(|o| o.note.as_deref()) {
        card = card.child(
            label(note, 12.5, 470., t.muted)
                .key("server-update-note")
                .w_full()
                .wrap(),
        );
    }
    Some(card)
}

/// The selected environment's update while it runs, fails or finishes.
pub(super) fn notice(s: &State, t: Theme, pad: f32) -> Option<El> {
    let id = s.selected_environment_id()?;
    let updates = &s.server_updates;
    let server = if s.local() {
        "the local server".to_owned()
    } else {
        format!("the {} server", s.environment_name())
    };
    let (text, glyph, color, retry) = if updates.busy(id) {
        let progress = match updates.running(id) {
            Some(Progress::Running { stage, .. }) => stage_label(stage),
            _ => "Starting…",
        };
        (
            format!("Updating {server} · {progress}"),
            &ic::CLOCK,
            t.ink,
            false,
        )
    } else if let Some(message) = updates.notice_failure(id) {
        let text = format!("Could not update {server}. {message}");
        (text, &ic::WARNING, t.error, true)
    } else {
        let version = updates.done(id)?;
        let text = format!("Updated {server} to t3@{version}.");
        (text, &ic::CIRCLE_CHECK, t.ok, false)
    };
    let mut notice = row()
        .key("server-update-notice")
        .w_full()
        .px(pad)
        .center_y()
        .gap(10.)
        .child(icon(glyph, 16.).color(color))
        .child(
            label(text, 13., 500., color)
                .grow(1.)
                .shrink()
                .wrap()
                .max_lines(4),
        );
    if updates.busy(id) || s.windows.detached() {
        return Some(notice);
    }
    let owned = id.to_owned();
    if retry {
        let can_retry = updates.offer(id).is_some_and(|o| o.update)
            || s.connections.find(id).is_some_and(|h| h.outdated);
        if can_retry {
            notice = notice.child(
                t.button("server-update-retry", "Retry")
                    .on_press(State::start_server_update),
            );
        }
    }
    Some(
        notice.child(
            t.tool("server-update-dismiss", "Dismiss update notice", &ic::CLOSE)
                .on_press(move |s: &mut State| s.dismiss_server_update(&owned)),
        ),
    )
}
