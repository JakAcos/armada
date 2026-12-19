use super::*;
use rune_kit::{
    Kit,
    diff::{DiffMode, DiffView, Side},
};

pub(super) fn files(s: &State, t: Theme) -> El {
    let r = &s.review;
    let committing = r.page == Page::Changes && r.writable();
    let mut panel = col().key("changes-list").h(0.).min_h(0.).grow(1.).w_full();
    if r.changes.is_empty() {
        return if r.loading() || r.error.is_some() {
            panel
        } else {
            panel
                .center()
                .gap(10.)
                .child(icon(&ic::CIRCLE_CHECK, 24.).color(t.ok))
                .child(label(
                    if r.page == Page::Changes {
                        "Working tree is clean"
                    } else {
                        "No changes to show"
                    },
                    14.,
                    490.,
                    t.muted,
                ))
        };
    }
    let mut head = row()
        .key("diff-title")
        .w_full()
        .h(39.)
        .px(12.)
        .center_y()
        .gap(8.);
    if committing {
        let all = r.ignored.is_empty();
        head = head.child(
            t.button("select-changes", if all { "Clear" } else { "Select all" })
                .on_press(move |s: &mut State| {
                    if all {
                        s.review.ignored =
                            s.review.changes.iter().map(|c| c.path.clone()).collect();
                    } else {
                        s.review.ignored.clear();
                    }
                }),
        );
    }
    head = head
        .child(
            label(&r.title, 12.5, 540., t.ink)
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .child(label(file_count(r.changes.len()), 12., 490., t.muted));
    let mut list = scroll("files-changed").h(0.).min_h(0.).px(9.).gap(2.);
    for (i, change) in r.changes.iter().enumerate() {
        let path = change.path.clone();
        let mut line = row()
            .key(format!("change-{i}"))
            .w_full()
            .h(38.)
            .center_y()
            .radius(6.)
            .hover_fill(t.hover);
        if committing {
            let selected = !r.ignored.contains(&path);
            let mut check = el()
                .size(16., 16.)
                .radius(4.)
                .center()
                .border(1., if selected { t.accent } else { t.muted });
            if selected {
                check = check
                    .fill(t.accent)
                    .child(icon(&ic::CHECK_SMALL, 14.).color(t.accent_ink));
            }
            line = line.child(
                el().key(format!("toggle-change-{i}"))
                    .role("checkbox")
                    .label(format!("Commit {path}"))
                    .focusable(true)
                    .checked(selected)
                    .size(32., 34.)
                    .center()
                    .child(check)
                    .on_press(move |s: &mut State| {
                        if !s.review.ignored.remove(&path) {
                            s.review.ignored.insert(path.clone());
                        }
                    }),
            );
        }
        let (symbol, color) = match change.change_type.as_deref() {
            Some("new") => ("A", t.ok),
            Some("deleted") => ("D", t.error),
            Some("rename-pure" | "rename-changed") => ("R", t.accent),
            _ => ("M", t.warning),
        };
        let name = match &change.previous_path {
            Some(old) if *old != change.path => format!("{old} → {}", change.path),
            _ => change.path.clone(),
        };
        line = line.child(
            row()
                .key(format!("show-patch-{i}"))
                .role("button")
                .focusable(true)
                .label(name.clone())
                .help(name.clone())
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .h_full()
                .center_y()
                .gap(8.)
                .px(7.)
                .child(label(symbol, 11., 650., color))
                .child(label(name, 13., 490., t.ink).truncate().grow(1.).shrink())
                .child(label(format!("+{}", change.additions), 12., 530., t.ok))
                .child(label(format!("−{}", change.deletions), 12., 530., t.error))
                .child(icon(&ic::CHEVRON_RIGHT, 13.).color(t.muted))
                .on_press(move |s: &mut State| s.show_patch(i)),
        );
        list = list.child(line);
    }
    panel = panel.child(head).child(list);
    panel
}

fn editor_path(s: &State, path: &str) -> Option<String> {
    let cwd = &s.review.cwd;
    let Some(root) = s.review.status.as_ref().and_then(|st| st.root.as_ref()) else {
        return Some(path.into());
    };
    if root == cwd {
        return Some(path.into());
    }
    let relative = cwd
        .strip_prefix(root)?
        .trim_start_matches(['/', '\\'])
        .replace('\\', "/");
    path.strip_prefix(&format!("{relative}/"))
        .map(str::to_owned)
}

pub(super) fn patch(s: &State, t: Theme) -> El {
    let r = &s.review;
    let Some(change) = r.selected() else {
        return el();
    };
    let index = r.file.unwrap_or_default();
    let path = editor_path(s, &change.path);
    let mut header = row()
        .key("patch-navigation")
        .w_full()
        .h(37.)
        .center_y()
        .gap(6.)
        .px(8.)
        .child(
            t.tool("changes-back", "Back to files", &ic::CHEVRON_LEFT)
                .on_press(State::leave_patch),
        )
        .child(
            label(&change.path, 13., 520., t.ink)
                .grow(1.)
                .shrink()
                .truncate()
                .help(change.path.clone()),
        )
        .child(label(
            format!("{} / {}", index + 1, r.changes.len()),
            12.,
            440.,
            t.muted,
        ))
        .child(
            t.tool("previous-patch", "Previous file", &ic::CHEVRON_UP)
                .disabled(index == 0)
                .on_press(move |s: &mut State| s.show_patch(index.saturating_sub(1))),
        )
        .child(
            t.tool("next-patch", "Next file", &ic::CHEVRON_DOWN)
                .disabled(index + 1 >= r.changes.len())
                .on_press(move |s: &mut State| s.show_patch(index + 1)),
        );
    if let Some(file) = path
        && change.change_type.as_deref() != Some("deleted")
    {
        header = header.child(
            t.tool("open-diff-file", "Open in editor", &ic::FILE_CODE)
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_file(file.clone(), None, tx)),
        );
    }
    let split = r.diff.mode() == DiffMode::Split;
    let wrap = r.diff.wrap();
    let whitespace = r.whitespace;
    let controls = row()
        .key("diff-options")
        .w_full()
        .h(39.)
        .px(9.)
        .gap(5.)
        .center_y()
        .child(
            t.button("diff-split", if split { "Unified" } else { "Split" })
                .on_press(move |s: &mut State| {
                    s.review.diff.set_mode(if split {
                        DiffMode::Unified
                    } else {
                        DiffMode::Split
                    })
                }),
        )
        .child(
            t.button("diff-wrap", "Wrap")
                .fill(if wrap { t.tint } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| s.review.diff.set_wrap(!wrap)),
        )
        .child(
            t.button("diff-whitespace", "Ignore whitespace")
                .fill(if whitespace {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    s.review.whitespace = !whitespace;
                    s.show_patch(index);
                }),
        );
    let mut body = col()
        .key("patch")
        .w_full()
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .child(header)
        .child(controls);
    if let Some(note) = &r.note {
        body = body.child(info("diff-note", note, t.muted));
    }
    let mut view = DiffView::new(
        |s: &State| &s.review.diff,
        |s: &mut State| &mut s.review.diff,
    )
    .key("review-patch");
    if !s.archived {
        view = view.on_comment(|s: &mut State, lines, tx| {
            let Some(change) = s.review.selected() else {
                return;
            };
            let path = if lines.start.side == Side::Old {
                change.previous_path.as_ref().unwrap_or(&change.path)
            } else {
                &change.path
            };
            let start = lines.start.line.min(lines.end.line);
            let end = lines.start.line.max(lines.end.line);
            let range = if end == start {
                start.to_string()
            } else {
                format!("{start}-{end}")
            };
            let side = if lines.start.side == Side::Old {
                " (before)"
            } else {
                ""
            };
            let reference = format!("{}:{range}{side} ", path);
            let input = &mut s.draft.input;
            input.set_caret(input.text.len());
            if !input.text.is_empty() {
                input.insert("\n");
            }
            input.insert(&reference);
            if s.tools.maximized || s.tools.compact {
                s.hide_tools(tx);
            }
            tx.focus("composer", false);
        });
    }
    body.child(
        view.build(s, &Kit::neutral(t.dark))
            .grow(1.)
            .h(0.)
            .min_h(0.)
            .shrink(),
    )
}
