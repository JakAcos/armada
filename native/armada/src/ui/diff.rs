use super::*;
use rune_kit::{
    Kit,
    diff::{DiffMode, DiffState, DiffView},
};

fn current(s: &State) -> &DiffState {
    if s.tools.active == Some(Tool::Checkpoints) {
        &s.checkpoints.diff
    } else if s.tools.active == Some(Tool::Forge) {
        &s.forge.reader.patch.diff
    } else {
        &s.review.diff
    }
}
fn current_mut(s: &mut State) -> &mut DiffState {
    if s.tools.active == Some(Tool::Checkpoints) {
        &mut s.checkpoints.diff
    } else if s.tools.active == Some(Tool::Forge) {
        &mut s.forge.reader.patch.diff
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
    let mut controls = row()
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
        );
    if s.tools.active == Some(Tool::Forge) {
        let count = current(s).files().len();
        controls = controls.child(label(
            format!("{count} file{}", if count == 1 { "" } else { "s" }),
            12.,
            460.,
            t.muted,
        ));
    } else {
        controls = controls.child(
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
        );
    }
    if let Some(range) = current(s).selection()
        && s.can_attach()
    {
        controls = controls.child(
            t.tool("comment-diff", "Comment on selection", &ic::PLUS)
                .disabled(s.sending() || s.references.busy())
                .on_press(move |s: &mut State, tx: &mut Tx| s.comment_diff(range, tx)),
        );
    }
    controls
}
pub(super) fn patch(s: &State, t: Theme) -> El {
    let mut view =
        DiffView::new(current, current_mut).key(if s.tools.active == Some(Tool::Checkpoints) {
            "checkpoint-patch"
        } else if s.tools.active == Some(Tool::Forge) {
            "forge-patch"
        } else {
            "review-patch"
        });
    if s.can_attach() {
        view = view.on_comment(State::comment_diff);
    }
    view.build(s, &Kit::neutral(t.dark))
        .grow(1.)
        .h(0.)
        .min_h(0.)
        .shrink()
}
