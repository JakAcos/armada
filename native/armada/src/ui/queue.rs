use super::*;

pub(super) fn rows(s: &State, t: Theme, mut list: El) -> El {
    if s.details.queue.is_empty() {
        return list;
    }
    let held = s.details.queue.iter().any(|row| row.held);
    let mut title = row()
        .key("queue-title")
        .w_full()
        .center_y()
        .gap(6.)
        .child(label(
            if held {
                "Queue paused"
            } else {
                "Queued messages"
            },
            13.,
            560.,
            t.muted,
        ))
        .child(spacer());
    if held && !s.busy() {
        title = title.child(
            t.button("resume-queue", "Resume queue")
                .disabled(s.queue_busy.is_some() || s.editing().is_some())
                .on_press(|s: &mut State| s.thread_action("resume")),
        );
    }
    list = list.child(title);
    for run in &s.details.queue {
        let id = run.id.clone();
        let active = s.editing().is_some_and(|edit| edit.row.id == id);
        let disabled = active || s.queue_busy.is_some();
        let mut card = col()
            .key(format!("queued-{id}"))
            .w_full()
            .radius(10.)
            .gap(6.)
            .padding(10.)
            .border(1., if active { t.accent } else { t.line });
        if !run.text.is_empty() {
            card = card.child(
                label(&run.text, 13.5, 440., t.ink)
                    .wrap()
                    .max_lines(4)
                    .w_full()
                    .selectable(true),
            );
        }
        if !run.attachments.is_empty() {
            let mut files = row()
                .key(format!("queued-files-{id}"))
                .w_full()
                .gap(5.)
                .scroll_x();
            for file in &run.attachments {
                files = files.child(
                    label(file.description(), 12., 470., t.muted)
                        .truncate()
                        .max_w(196.)
                        .px(6.)
                        .py(4.)
                        .fill(t.side)
                        .radius(5.),
                );
            }
            card = card.child(files);
        }
        let mut actions = row()
            .key(format!("queue-actions-{id}"))
            .w_full()
            .center_y()
            .gap(4.);
        for action in &run.moves {
            let before = action.before_run_id.clone();
            let entry = id.clone();
            let icon = if action.id == "moveUp" {
                &ic::CHEVRON_UP
            } else {
                &ic::CHEVRON_DOWN
            };
            actions = actions.child(
                t.tool(format!("{}-{id}", action.id), &action.title, icon)
                    .disabled(disabled)
                    .on_press(move |s: &mut State| {
                        s.queue_command(&entry, json!({"type":"move","beforeRunId":before}))
                    }),
            );
        }
        actions = actions.child(spacer());
        if active {
            actions = actions.child(label("Editing", 12., 550., t.accent).px(9.));
        } else {
            if let Some(request) = run.send_now() {
                let entry = id.clone();
                actions = actions.child(
                    t.button(format!("now-{id}"), "Send now")
                        .disabled(disabled)
                        .on_press(move |s: &mut State| s.queue_command(&entry, request.clone())),
                );
            }
            if run.version.is_some() {
                let entry = id.clone();
                actions = actions.child(
                    t.button(format!("edit-{id}"), "Edit")
                        .disabled(disabled || !s.can_edit_queue())
                        .on_press(move |s: &mut State, tx: &mut Tx| s.edit_queued(&entry, tx)),
                );
            }
            actions = actions.child(
                t.button(format!("cancel-{id}"), "Remove")
                    .disabled(disabled)
                    .on_press(move |s: &mut State| s.queue_command(&id, json!({"type":"cancel"}))),
            );
        }
        list = list.child(card.child(actions));
    }
    list
}

pub(super) fn editor(s: &State, t: Theme, mut composer: El) -> El {
    let Some(edit) = s.editing() else {
        return composer;
    };
    let mut bar = row()
        .key("editing-queue")
        .w_full()
        .center_y()
        .gap(6.)
        .child(label("Editing queued message", 12.5, 550., t.accent).px(6.))
        .child(spacer());
    if s.editing_stale() && !edit.saving() {
        bar = bar.child(
            t.button("copy-queue-edit", "Copy text")
                .on_press(|s: &mut State, tx: &mut Tx| tx.copy(s.draft.input.text.clone())),
        );
    }
    composer = composer.child(
        bar.child(
            t.button("cancel-queue-edit", "Cancel edit")
                .disabled(edit.saving())
                .on_press(State::cancel_queue_edit),
        ),
    );
    if s.editing_stale() && !edit.saving() && !s.details.loading {
        composer=composer.child(label("This message changed or left the queue. Copy your edit before returning to your draft.",12.5,480.,t.warning)
            .key("stale-queue-edit").w_full().wrap().px(6.));
    }
    if !edit.row.attachments.is_empty() {
        let mut files = row()
            .key("queued-attachments")
            .w_full()
            .center_y()
            .gap(6.)
            .h(32.)
            .scroll_x();
        for file in &edit.row.attachments {
            let id = file.id.clone();
            let removed = edit.removed.contains(&id);
            let action = if removed { "Restore" } else { "Remove" };
            let name = format!("{action} {}", file.name);
            let title = if removed {
                name.clone()
            } else {
                file.name.clone()
            };
            files = files.child(
                row()
                    .key(format!("stored-{id}"))
                    .center_y()
                    .gap(6.)
                    .pl(10.)
                    .radius(7.)
                    .fill(t.side)
                    .child(
                        label(title, 12.5, 460., if removed { t.muted } else { t.ink })
                            .truncate()
                            .max_w(190.),
                    )
                    .child(
                        t.tool(
                            format!("keep-{id}"),
                            &name,
                            if removed { &ic::PLUS } else { &ic::CLOSE },
                        )
                        .disabled(edit.saving())
                        .on_press(move |s: &mut State| s.toggle_queued_file(&id)),
                    ),
            );
        }
        composer = composer.child(files.child(spacer()));
    }
    composer
}
