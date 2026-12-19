use super::*;
use crate::checkpoints::{Page, Turn};

fn summary(turn: &Turn, t: Theme) -> El {
    let caption = match (turn.count, turn.status.as_str()) {
        (0, "missing") => "No snapshot".to_owned(),
        (0, "error") => "Snapshot failed".to_owned(),
        (1, _) => "1 file".to_owned(),
        (n, _) => format!("{n} files"),
    };
    row()
        .center_y()
        .gap(7.)
        .child(label(caption, 12.5, 480., t.muted))
        .child(label(format!("+{}", turn.additions), 12.5, 520., t.ok))
        .child(label(format!("-{}", turn.deletions), 12.5, 520., t.error))
}

pub(super) fn link(turn: &Turn, t: Theme, key: String) -> El {
    let n = turn.turn;
    row()
        .key(key)
        .role("button")
        .label(format!("View changes for turn {n}"))
        .focusable(true)
        .center_y()
        .gap(8.)
        .h(28.)
        .px(7.)
        .radius(6.)
        .hover_fill(t.hover)
        .child(icon(&ic::CLOCK, 14.).color(t.muted))
        .child(summary(turn, t))
        .on_press(move |s: &mut State| s.show_checkpoints(Page::Turn(n)))
}

fn toolbar(s: &State, t: Theme) -> El {
    let c = &s.checkpoints;
    let mut bar = row()
        .key("checkpoint-head")
        .h(53.)
        .w_full()
        .px(9.)
        .center_y()
        .gap(3.)
        .window_drag()
        .child(
            t.button("checkpoint-all", "Full thread")
                .fill(if c.page == Page::All {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(|s: &mut State| s.read_checkpoints(Page::All)),
        )
        .child(
            t.button(
                "checkpoint-turns",
                if let Page::Turn(n) = c.page {
                    format!("Turn {n}")
                } else {
                    "Turns".into()
                },
            )
            .fill(if c.page != Page::All {
                t.tint
            } else {
                Color::TRANSPARENT
            })
            .on_press(|s: &mut State| s.read_checkpoints(Page::List)),
        );
    if let Some(position) = c.index() {
        for (id, title, glyph, direction) in [
            ("previous-turn", "Previous turn", &ic::CHEVRON_LEFT, -1isize),
            ("next-turn", "Next turn", &ic::CHEVRON_RIGHT, 1),
        ] {
            let to = position
                .checked_add_signed(direction)
                .and_then(|i| c.turns.get(i))
                .map(|t| t.turn);
            bar = bar.child(t.tool(id, title, glyph).disabled(to.is_none()).on_press(
                move |s: &mut State| {
                    if let Some(turn) = to {
                        s.read_checkpoints(Page::Turn(turn))
                    }
                },
            ));
        }
    }
    bar.child(spacer())
        .child(
            t.tool(
                "fit-checkpoints",
                if s.tools.maximized {
                    "Restore"
                } else {
                    "Maximize"
                },
                &ic::FIT,
            )
            .on_press(|s: &mut State| s.tools.maximized = !s.tools.maximized),
        )
        .child(
            t.tool("hide-checkpoints", "Hide thread changes", &ic::CLOSE)
                .on_press(State::hide_tools),
        )
}

fn turns(s: &State, t: Theme) -> El {
    let mut list = scroll("checkpoint-turn-list")
        .h(0.)
        .min_h(0.)
        .padding(9.)
        .gap(3.);
    for turn in s.checkpoints.turns.iter().rev() {
        let n = turn.turn;
        list = list.child(
            row()
                .key(format!("review-turn-{n}"))
                .role("button")
                .focusable(true)
                .label(format!("Turn {n}"))
                .w_full()
                .h(42.)
                .center_y()
                .gap(9.)
                .px(8.)
                .radius(7.)
                .hover_fill(t.hover)
                .child(label(format!("Turn {n}"), 13., 550., t.ink))
                .child(spacer())
                .child(summary(turn, t))
                .child(icon(&ic::CHEVRON_RIGHT, 14.).color(t.muted))
                .on_press(move |s: &mut State| s.read_checkpoints(Page::Turn(n))),
        );
    }
    list
}

fn repositories(s: &State, t: Theme) -> El {
    let c = &s.checkpoints;
    let at = c.selected;
    let name = c
        .section()
        .map_or("Thread folder", |item| item.name.as_str());
    row()
        .key("diff-repository")
        .h(40.)
        .px(9.)
        .gap(6.)
        .w_full()
        .center_y()
        .child(label(name, 13., 560., t.ink).grow(1.).shrink().truncate())
        .child(label(
            format!("{} / {}", at + 1, c.sections.len()),
            12.,
            450.,
            t.muted,
        ))
        .child(
            t.tool("repo-prev", "Previous repository", &ic::CHEVRON_UP)
                .disabled(at == 0)
                .on_press(move |s: &mut State| s.checkpoints.select(at.saturating_sub(1))),
        )
        .child(
            t.tool("repo-next", "Next repository", &ic::CHEVRON_DOWN)
                .disabled(at + 1 >= c.sections.len())
                .on_press(move |s: &mut State| s.checkpoints.select(at + 1)),
        )
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let c = &s.checkpoints;
    let mut panel = col()
        .key("checkpoints")
        .fill(t.side)
        .child(toolbar(s, t))
        .child(t.separator());
    let empty = |message: &str, color| {
        col()
            .w_full()
            .grow(1.)
            .padding(22.)
            .center()
            .gap(12.)
            .child(icon(&ic::CLOCK, 25.).color(color))
            .child(label(message, 14., 490., color).wrap())
    };
    if c.turns.is_empty() {
        return panel.child(empty("No checkpoints yet", t.muted));
    }
    if c.page == Page::List {
        return panel.child(turns(s, t));
    }
    if c.sections.len() > 1 || c.section().is_some_and(|r| !r.relative_path.is_empty()) {
        panel = panel.child(repositories(s, t));
    }
    panel = panel.child(diff::controls(s, t));
    if let Some(error) = c.error.as_ref() {
        return panel.child(
            empty(error, t.error).child(
                t.button("retry-checkpoint", "Try again")
                    .on_press(|s: &mut State| s.read_checkpoints(s.checkpoints.page)),
            ),
        );
    }
    if c.read.is_some() {
        return panel.child(empty("Loading changes", t.muted));
    }
    if c.sections.is_empty() {
        return panel.child(empty("No changes in this range", t.muted));
    }
    if c.section().is_some_and(|p| p.truncated) {
        panel = panel.child(
            label("Showing a partial diff.", 13., 480., t.muted)
                .px(10.)
                .py(5.),
        );
    }
    panel.child(diff::patch(s, t))
}
