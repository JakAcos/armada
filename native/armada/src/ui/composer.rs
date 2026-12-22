use super::*;

static CAMERA: Icon = Icon {
    name: "camera",
    view: 24.,
    body: r#"<g stroke="currentColor" fill="none" stroke-width="1.8" stroke-linejoin="round"><path d="M3.5 6.5h4l2-3h5l2 3h4a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-17A1.5 1.5 0 0 1 2 19V8a1.5 1.5 0 0 1 1.5-1.5Z"/><circle cx="12" cy="13" r="4"/></g>"#,
};

static ATTACH: Icon = Icon {
    name: "attach",
    view: 24.,
    body: r#"<path d="M20 12 11.4 20.6a6 6 0 0 1-8.5-8.5L13.1 1.9a4 4 0 0 1 5.7 5.7L8.6 17.8a2 2 0 0 1-2.8-2.8l9-9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn attachments(s: &State, t: Theme) -> El {
    let mut strip = row()
        .key("attachments")
        .w_full()
        .h(36.)
        .center_y()
        .gap(7.)
        .scroll_x();
    for file in &s.draft.attachments {
        let id = file.id;
        let name = if file.path.is_none() {
            "Preparing image…"
        } else {
            file.name.as_str()
        };
        let chip = row()
            .key(format!("attachment-{id}"))
            .center_y()
            .pl(9.)
            .h(34.)
            .gap(6.)
            .fill(t.side)
            .radius(8.)
            .border(1., t.line)
            .child(super::media::thumbnail(t, file))
            .child(label(name, 12.5, 510., t.ink).max_w(184.).max_lines(1))
            .child(
                t.tool(
                    format!("detach-{id}"),
                    &format!("Remove {name}"),
                    &ic::CLOSE,
                )
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.draft.attachments.retain(|entry| entry.id != id);
                    tx.focus("composer", false);
                }),
            );
        strip = strip.child(chip);
    }
    strip.child(spacer())
}

pub(super) fn view(s: &State, t: Theme, pad: f32, available: f32) -> El {
    if s.project().is_none() {
        return el();
    }
    if s.target.thread.is_some() && s.thread().is_none() {
        return el();
    }
    if s.live && s.workspace.authorizing {
        return el();
    }
    if s.live && !s.workspace.operate {
        return row().center().w_full().padding(18.).child(label(
            "Read-only access to conversations",
            13.,
            480.,
            t.muted,
        ));
    }
    if s.thread().is_some_and(|thread| thread.archived) {
        return row().center().w_full().padding(22.).child(
            t.primary("unarchive", "Restore thread")
                .on_press(|s: &mut State| s.thread_action("unarchive")),
        );
    }
    let model = s.model();
    let name = model.as_ref().map(|m| {
        s.providers
            .iter()
            .find(|p| p.id == m.instance_id)
            .and_then(|p| s.catalog.models(p).iter().find(|info| info.slug == m.model))
            .map_or(&m.model, |info| &info.name)
    });
    let editing = s.editing().is_some();
    let saving = s.editing().is_some_and(crate::queue::Edit::saving);
    let busy = s.busy();
    let enabled = s.can_send();
    let bot = s.current_bot().filter(|(_, chat)| *chat);
    let input = text_input(&s.draft.input, TextStyle::new(14.5, 420.).lh(22.))
        .key("composer")
        .label("Message")
        .placeholder(
            if editing {
                "Edit message".into()
            } else if let Some((bot, _)) = bot {
                format!("Message {}", bot.name)
            } else if busy {
                "Send a follow-up".into()
            } else {
                "Ask anything, or describe a change".into()
            },
            t.muted,
        )
        .color(t.ink)
        .w_full()
        .h((s.draft.input.text.lines().count() as f32 * 22. + 18.).clamp(62., 158.))
        .px(7.)
        .pt(6.)
        .wrap()
        .on_edit(|s: &mut State| &mut s.draft.input)
        .pill_colors(t.tint, Some(t.accent))
        .on_pill_press(|s: &mut State, id, _, _| {
            if let Some(record) = s.draft.records.get(id).cloned() {
                s.inspect_reference(record);
                return true;
            }
            false
        })
        .on_input_paste(State::paste_draft)
        .on_key_preview(State::composer_key)
        .on_submit(State::send);
    let mut controls = row()
        .w_full()
        .gap(4.)
        .center_y()
        .child(
            t.tool("attach-files", "Attach files", &ATTACH)
                .on_press(State::pick_attachments),
        )
        .child(if s.can_capture() {
            t.tool("capture-window", "Capture a window", &CAMERA)
                .on_press(State::show_capture)
        } else {
            el()
        })
        .child(
            t.chip(
                "models",
                name.map_or("Choose model", String::as_str),
                &ic::SPARKLE,
            )
            .shrink()
            .max_w(225.)
            .on_press(|s: &mut State, tx: &mut Tx| {
                s.toggle(Panel::Models);
                tx.focus("panel-field", false);
            }),
        );
    controls = super::catalog::controls(s, t, controls, available);
    let plan = s.draft.interaction == "plan";
    let plan_button = t
        .chip(
            "plan",
            if plan { "Planning" } else { "Plan" },
            &ic::FILE_TEXT,
        )
        .fill(if plan { t.tint } else { Color::TRANSPARENT })
        .on_press(|s: &mut State| {
            s.draft.interaction = if s.draft.interaction == "plan" {
                "default"
            } else {
                "plan"
            }
            .into();
            if let Some(id) = &s.target.thread {
                s.command(json!({
                    "action": "setInteraction",
                    "threadId": id,
                    "interactionMode": s.draft.interaction
                }));
            }
        });
    if editing {
        controls = controls.child(spacer()).child(
            t.primary("save-edit", if saving { "Saving…" } else { "Save edit" })
                .disabled(!enabled)
                .on_press(State::send),
        );
    } else {
        controls = controls.child(plan_button).child(spacer());
        if busy {
            controls = controls
                .child(t.button("dispatch", &s.dispatch).on_press(|s: &mut State| {
                    s.dispatch = match s.dispatch.as_str() {
                        "auto" => "queue",
                        "queue" => "steer",
                        "steer" => "restart",
                        _ => "auto",
                    }
                    .into();
                }))
                .child(
                    t.button("stop", "Stop")
                        .on_press(|s: &mut State| s.thread_action("stop")),
                );
        }
        controls = controls.child(
            el().key("send")
                .role("button")
                .label("Send message")
                .focusable(true)
                .size(32., 32.)
                .center()
                .radius(10.)
                .disabled(!enabled)
                .fill(if enabled { t.accent } else { t.hover })
                .child(icon(&SEND, 18.).color(if enabled { t.accent_ink } else { t.muted }))
                .on_press(State::send),
        );
    }
    let branch = s
        .thread()
        .and_then(|thread| thread.branch.as_deref())
        .unwrap_or(if s.worktree() {
            "New worktree"
        } else if s.local() {
            "Local checkout"
        } else {
            "Checkout"
        });
    let workspace = if s.local() {
        branch.to_string()
    } else {
        format!("{} / {branch}", s.environment_name())
    };
    let permission = match s.access() {
        "full-access" => "Full access",
        "auto" => "Auto",
        "auto-accept-edits" => "Accept edits",
        _ => "Ask for approval",
    };
    let mut footer = row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(
            t.chip("workspace", workspace, &BRANCH)
                .shrink()
                .max_w(280.)
                .on_press(|s: &mut State| s.toggle(Panel::Workspace)),
        )
        .child(
            t.chip("permission", permission, &ic::LOCK)
                .on_press(|s: &mut State| s.toggle(Panel::Access)),
        )
        .child(spacer());
    if s.sending() {
        footer = footer.child(label(
            if s.rewinding() {
                "Rewinding…"
            } else {
                "Sending…"
            },
            11.5,
            480.,
            t.muted,
        ));
    } else if available > 660. {
        footer = footer.child(label("Shift + Enter for a new line", 11.5, 400., t.muted));
    }
    let mut composer = col()
        .w_full()
        .gap(8.)
        .padding(10.)
        .radius(16.)
        .fill(t.surface)
        .border(1., t.line);
    composer = super::queue::editor(s, t, composer);
    composer = super::catalog::suggestions(s, t, composer);
    if !s.draft.attachments.is_empty() {
        composer = composer.child(attachments(s, t));
    }
    col()
        .w_full()
        .px(pad)
        .pt(8.)
        .pb(12.)
        .gap(6.)
        .child(
            composer
                .key("composer-card")
                .child(input)
                .child(controls)
                .disabled(saving),
        )
        .child((if editing { el() } else { footer }).key("composer-footer"))
}
