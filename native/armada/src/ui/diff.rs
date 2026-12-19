use super::*;
use rune_kit::{
    Kit,
    diff::{DiffMode, DiffState, DiffView, Side},
};

fn current(s: &State) -> &DiffState {
    if s.tools.active == Some(Tool::Checkpoints) {
        &s.checkpoints.diff
    } else {
        &s.review.diff
    }
}
fn current_mut(s: &mut State) -> &mut DiffState {
    if s.tools.active == Some(Tool::Checkpoints) {
        &mut s.checkpoints.diff
    } else {
        &mut s.review.diff
    }
}
pub(super) fn controls(s: &State, t: Theme) -> El {
    let split = current(s).mode() == DiffMode::Split;
    let wrap = current(s).wrap();
    let whitespace = if s.tools.active == Some(Tool::Checkpoints) {
        s.checkpoints.whitespace
    } else {
        s.review.whitespace
    };
    row()
        .key("diff-options")
        .w_full()
        .h(39.)
        .px(9.)
        .gap(5.)
        .center_y()
        .child(
            t.button("diff-split", if split { "Unified" } else { "Split" })
                .on_press(move |s: &mut State| {
                    current_mut(s).set_mode(if split {
                        DiffMode::Unified
                    } else {
                        DiffMode::Split
                    })
                }),
        )
        .child(
            t.button("diff-wrap", "Wrap")
                .fill(if wrap { t.tint } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| current_mut(s).set_wrap(!wrap)),
        )
        .child(
            t.button("diff-whitespace", "Ignore whitespace")
                .fill(if whitespace {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    if s.tools.active == Some(Tool::Checkpoints) {
                        s.checkpoints.whitespace = !whitespace;
                        s.read_checkpoints(s.checkpoints.page);
                    } else if let Some(index) = s.review.file {
                        s.review.whitespace = !whitespace;
                        s.show_patch(index);
                    }
                }),
        )
}
pub(super) fn patch(s: &State, t: Theme) -> El {
    let mut view =
        DiffView::new(current, current_mut).key(if s.tools.active == Some(Tool::Checkpoints) {
            "checkpoint-patch"
        } else {
            "review-patch"
        });
    if !s.thread().is_some_and(|thread| thread.archived) {
        view = view.on_comment(|s: &mut State, lines, tx| {
            let path = if s.tools.active == Some(Tool::Checkpoints) {
                let Some(item) = s.checkpoints.diff.files().get(lines.file) else {
                    return;
                };
                let relative = if lines.start.side == Side::Old {
                    item.old_path.as_deref().unwrap_or(item.path())
                } else {
                    item.path()
                };
                let root = s
                    .checkpoints
                    .section()
                    .map_or("", |section| section.relative_path.trim_end_matches('/'));
                if root.is_empty() || root == "." {
                    relative.to_owned()
                } else {
                    format!("{root}/{relative}")
                }
            } else {
                let Some(change) = s.review.selected() else {
                    return;
                };
                if lines.start.side == Side::Old {
                    change.previous_path.as_ref().unwrap_or(&change.path)
                } else {
                    &change.path
                }
                .clone()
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
            if s.tools.maximized || s.tools.covers_chat {
                s.hide_tools(tx);
            }
            tx.focus("composer", false);
        });
    }
    view.build(s, &Kit::neutral(t.dark))
        .grow(1.)
        .h(0.)
        .min_h(0.)
        .shrink()
}
