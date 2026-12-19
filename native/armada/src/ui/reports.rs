use super::*;
use crate::protocol::Item;

pub(super) fn card(t: Theme, item: &Item, block: El) -> El {
    let id = item.id.clone();
    block
        .padding(14.)
        .radius(11.)
        .border(1., t.line)
        .child(label("Feedback report", 14., 620., t.ink))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(
                    label(&item.status, 13., 480., t.muted)
                        .wrap()
                        .shrink()
                        .grow(1.),
                )
                .child(
                    t.button(format!("review-report-{id}"), "Review report")
                        .border(1., t.line)
                        .on_press(move |s: &mut State| s.open_report(id.clone())),
                ),
        )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let Some(item) = s.current_report() else {
        return list.child(label(
            "This report is no longer available.",
            13.,
            500.,
            t.muted,
        ));
    };
    let Some(card) = &item.report else {
        return list;
    };
    let busy = s.report.pending.is_some();
    let include = s.report.include && card.conversation.is_some();
    let mut buttons = row()
        .key("report-actions")
        .w_full()
        .center_y()
        .gap(7.)
        .child(
            label(&item.status, 13., 520., t.muted)
                .grow(1.)
                .shrink()
                .wrap(),
        );
    if card.pending && item.source_thread_id == s.target.thread {
        buttons = buttons.child(
            t.button("decline-report", "Decline")
                .border(1., t.line)
                .disabled(!s.workspace.answer_report || !s.live || busy)
                .on_press(State::decline_report),
        );
    }
    list = list
        .gap(9.)
        .child(
            buttons.child(
                t.primary(
                    "copy-report",
                    if s.report.copied {
                        "Copied"
                    } else {
                        "Copy report"
                    },
                )
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(card) = s.current_report().and_then(|item| item.report.as_ref()) {
                        tx.copy(card.contents(s.report.include && card.conversation.is_some()));
                        s.report.copied = true;
                    }
                }),
            ),
        )
        .child(
            label(
                "Copying puts the preview on your clipboard. Armada doesn’t submit reports to T3.",
                12.5,
                470.,
                t.muted,
            )
            .w_full()
            .wrap(),
        );
    if let Some(error) = &s.report.error {
        list = list.child(
            label(error, 13., 500., t.error)
                .key("report-error")
                .w_full()
                .wrap(),
        );
    }
    for field in &card.fields {
        list = list.child(
            row()
                .key(format!("field-{}", field.label))
                .w_full()
                .gap(10.)
                .child(label(&field.label, 13., 550., t.muted).w(100.).wrap())
                .child(
                    label(&field.value, 14., 480., t.ink)
                        .grow(1.)
                        .shrink()
                        .wrap()
                        .selectable(true),
                ),
        );
    }
    if let Some(trace) = &card.conversation {
        list = list.child(
            row()
                .key("report-choice")
                .center_y()
                .w_full()
                .gap(8.)
                .child(
                    label(
                        trace.hint.as_deref().unwrap_or_default(),
                        12.5,
                        470.,
                        t.muted,
                    )
                    .grow(1.)
                    .shrink()
                    .wrap(),
                )
                .child(
                    t.button(
                        "report-include",
                        if include {
                            "Exclude messages"
                        } else {
                            "Include messages"
                        },
                    )
                    .border(1., t.line)
                    .on_press(|s: &mut State| {
                        s.report.include = !s.report.include;
                        s.report.copied = false;
                    }),
                ),
        );
    }
    if let Some(trace) = card.trace(include) {
        let mut lines = col()
            .key("trace")
            .padding(10.)
            .w_full()
            .radius(10.)
            .gap(7.)
            .fill(t.bg)
            .child(label(&trace.summary, 13., 540., t.ink).wrap().w_full());
        for (index, line) in trace.lines.iter().enumerate() {
            lines = lines.child(
                label(line, 13., 450., t.muted)
                    .key(format!("trace-{index}"))
                    .wrap()
                    .w_full()
                    .selectable(true),
            );
        }
        list = list.child(lines);
    }
    list
}
