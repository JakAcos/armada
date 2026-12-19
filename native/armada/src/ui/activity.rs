use super::*;
use crate::protocol::Item;
use rune::SurfaceFit;
use rune_kit::{CodeEditor, Kit};

pub(super) fn row_view(s: &State, item: &Item, t: Theme, mut block: El) -> El {
    let id = &item.id;
    let kind = item.kind.as_str();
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
    let expanded = s.details.activity.contains_key(&item.id);
    let toggle = item.id.clone();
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
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(number) = checkpoint {
                s.show_checkpoints(crate::checkpoints::Page::Turn(number));
            } else {
                s.toggle_activity(&toggle);
                tx.keep_on_screen(format!("toggle-{toggle}"));
            }
        });
    if let Some(n) = item.additions {
        summary = summary.child(label(format!("+{n}"), 12., 550., t.ok));
    }
    if let Some(n) = item.deletions {
        summary = summary.child(label(format!("-{n}"), 12., 550., t.error));
    }
    if let Some(code) = item.exit_code.filter(|c| *c != 0) {
        summary = summary.child(label(format!("Exit {code}"), 12., 550., t.error));
    }
    block = block.child(summary);

    let Some(view) = s.details.activity.get(id) else {
        return block;
    };
    let item = view.full.as_deref().unwrap_or(item);
    let mut info = col()
        .key("body")
        .w_full()
        .gap(7.)
        .padding(12.)
        .radius(9.)
        .fill(t.side);
    let mono = |value: &str| {
        text(value.to_owned())
            .font(TextStyle::new(12.5, 420.).lh(19.).mono())
            .color(t.ink)
            .w_full()
            .wrap()
            .selectable(true)
    };
    let reasoning = kind == "reasoning";
    if !reasoning && !item.text.is_empty() {
        info = info.child(mono(&item.text).key("input"));
    }
    if let Some(args) = &item.arguments {
        info = info.child(mono(args).key("arguments"));
    }
    if view.pending.is_some() {
        info = info.child(label("Loading full output…", 12.5, 450., t.muted).key("loading"));
    }
    if let Some(error) = &view.error {
        let retry = item.id.clone();
        info = info.child(
            row()
                .key("failure")
                .w_full()
                .center_y()
                .gap(5.)
                .child(label(error, 12.5, 460., t.error).grow(1.).shrink().wrap())
                .child(
                    t.button(format!("activity-retry-{id}"), "Retry")
                        .on_press(move |s: &mut State| s.load_activity(&retry)),
                ),
        );
    }
    let value = if reasoning {
        Some(item.text.as_str())
    } else {
        item.detail.as_deref()
    };
    if let Some(value) = value.filter(|v| !v.is_empty()) {
        let copy = item.id.clone();
        let title = if reasoning {
            "Reasoning"
        } else if kind == "file_change" {
            "Changes"
        } else {
            "Output"
        };
        info = info.child(
            row()
                .key("output-tools")
                .w_full()
                .center_y()
                .child(label(title, 12., 540., t.muted))
                .child(spacer())
                .child(
                    t.tool(format!("activity-copy-{id}"), "Copy output", &ic::COPY)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            let Some(view) = s.details.activity.get(&copy) else {
                                return;
                            };
                            if let Some(item) = view
                                .full
                                .as_deref()
                                .or_else(|| s.details.items.iter().find(|i| i.id == copy))
                            {
                                if reasoning {
                                    tx.copy(item.text.clone());
                                } else if let Some(value) = &item.detail {
                                    tx.copy(value.clone());
                                }
                            }
                        }),
                ),
        );
        if let Some(edit) = &view.editor {
            let key = item.id.clone();
            info = info.child(
                CodeEditor::new(edit)
                    .key(format!("activity-text-{id}"))
                    .label("Full output")
                    .height(210.)
                    .wrap_anywhere(true)
                    .read_only(true)
                    .highlight_active_line(false)
                    .on_edit_opt(move |s: &mut State| {
                        s.details.activity.get_mut(&key)?.editor.as_mut()
                    })
                    .build(&Kit::neutral(t.dark)),
            );
        } else {
            info = info.child(mono(value).key("detail"));
        }
    }
    for picture in &item.tool_images {
        let key = format!("tool-picture-{id}-{}", picture.index);
        let title = format!("Image {}", picture.index + 1);
        let open = picture.clone();
        let mut link = col()
            .role("button")
            .focusable(true)
            .label(title.clone())
            .border(1., t.line)
            .radius(6.)
            .padding(5.)
            .hover_fill(t.hover)
            .on_press(move |s: &mut State| s.show_tool_image(&open));
        if let Some(image) = s.details.pictures.image(&key)
            && let Some([w, h]) = image.size()
        {
            let scale = (400. / w.max(1) as f32).min(170. / h.max(1) as f32).min(1.);
            link = link.child(
                el().w(w as f32 * scale)
                    .max_w_full()
                    .h(h as f32 * scale)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            );
        } else {
            link = link.child(label(title, 12.5, 490., t.muted));
        }
        let image = picture.clone();
        info = info.child(super::media::visible(
            row().child(link).child(spacer()),
            s,
            key,
            move |_| image.request(),
        ));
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
        info = info.child(
            t.button(format!("child-{id}"), "Open subagent")
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_related(thread.clone(), tx)),
        );
    }

    block.child(info)
}
