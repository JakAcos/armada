use super::*;
use crate::protocol::Questionnaire;
use serde_json::{Map, Value};

fn approve(s: &mut State, decision: &str) {
    if let Some(a) = s.details.approvals.first() {
        let mut action = json!({"action":"approve","threadId":s.target.thread,"requestId":a.request_id,"decision":decision});
        if a.supports_feedback && !s.feedback.text.trim().is_empty() {
            action["feedback"] = json!(s.feedback.text);
        }
        if s.command(action).is_some() {
            s.feedback.clear();
        }
    }
}

fn next(s: &mut State, tx: &mut Tx) {
    let Some(request) = s.details.questions.first() else {
        return;
    };
    let Some(q) = request.questions.get(s.details.question) else {
        return;
    };
    if !s.answer.text.trim().is_empty() {
        s.details
            .answers
            .insert(q.id.clone(), vec![s.answer.text.clone()]);
    }
    if s.details.question + 1 < request.questions.len() {
        s.details.question += 1;
        s.answer.clear();
        tx.focus("answer", false);
        return;
    }
    let mut answers = Map::new();
    for field in &request.questions {
        let choices = s
            .details
            .answers
            .get(&field.id)
            .map_or(&[][..], Vec::as_slice);
        if field.required != Some(false)
            && choices.is_empty()
            && (!field.multi_select || field.required == Some(true))
            || field.multi_select
                && !choices.is_empty()
                && choices.len() < field.min_selections.unwrap_or(1)
        {
            s.error = Some(format!("Check the answer to {}.", field.header));
            s.details.question = request
                .questions
                .iter()
                .position(|f| f.id == field.id)
                .unwrap_or(0);
            s.answer.clear();
            return;
        }
        let value = if field.multi_select
            && choices.iter().all(|value| {
                field
                    .options
                    .iter()
                    .any(|o| value == o.value.as_ref().unwrap_or(&o.label))
            }) {
            json!(choices)
        } else {
            Value::String(choices.first().cloned().unwrap_or_default())
        };
        answers.insert(field.id.clone(), value);
    }
    s.command(json!({"action":"answer","threadId":s.target.thread,"requestId":request.request_id,"answers":answers}));
    s.answer.clear();
}

fn questionnaire(s: &State, t: Theme, request: &Questionnaire) -> El {
    let mut card = col().w_full().gap(8.).padding(14.);
    let Some(q) = request.questions.get(s.details.question) else {
        return card;
    };
    card = card
        .child(label(&q.header, 13., 550., t.muted))
        .child(label(&q.question, 14., 560., t.ink).w_full().wrap());
    if request.response_capability == "not_resumable" {
        return card.child(label(
            "This request is no longer active.",
            13.,
            460.,
            t.muted,
        ));
    }
    for (i, choice) in q.options.iter().enumerate() {
        let value = choice.value.clone().unwrap_or_else(|| choice.label.clone());
        let checked = s
            .details
            .answers
            .get(&q.id)
            .is_some_and(|values| values.contains(&value));
        let id = q.id.clone();
        let multiple = q.multi_select;
        card = card.child(
            row()
                .w_full()
                .key(format!("answer-option-{i}"))
                .role("button")
                .label(&choice.label)
                .focusable(true)
                .radius(8.)
                .fill(if checked { t.tint } else { t.side })
                .hover_fill(t.hover)
                .padding(9.)
                .gap(10.)
                .center_y()
                .child(
                    icon(
                        if checked {
                            &ic::CIRCLE_CHECK
                        } else {
                            &ic::CHEVRON_RIGHT
                        },
                        15.,
                    )
                    .color(if checked { t.accent } else { t.muted }),
                )
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .child(label(&choice.label, 13., 600., t.ink).w_full().wrap())
                        .child(
                            label(&choice.description, 12., 430., t.muted)
                                .w_full()
                                .wrap(),
                        ),
                )
                .on_press(move |s: &mut State| {
                    s.answer.clear();
                    let choices = s.details.answers.entry(id.clone()).or_default();
                    if multiple && choices.contains(&value) {
                        choices.retain(|v| *v != value);
                    } else {
                        if !multiple {
                            choices.clear();
                        }
                        choices.push(value.clone());
                    }
                }),
        );
    }
    if q.allow_custom_answer != Some(false) {
        card = card.child(
            text_input(&s.answer, TextStyle::new(14., 420.))
                .key("answer")
                .label("Custom answer")
                .color(t.ink)
                .w_full()
                .placeholder("Type an answer", t.muted)
                .h(45.)
                .padding(10.)
                .radius(8.)
                .border(1., t.line)
                .on_edit(|s: &mut State| &mut s.answer)
                .on_submit(next),
        );
    }
    let mut actions = row().w_full().gap(6.).center_y();
    if request.dismissible {
        let id = request.request_id.clone();
        actions = actions.child(
            t.button("dismiss", "Dismiss")
                .on_press(move |s: &mut State| {
                    s.command(
                        json!({"action":"dismiss","threadId":s.target.thread,"requestId":id}),
                    );
                }),
        );
    }
    if s.details.question > 0 {
        actions = actions.child(t.button("back", "Back").on_press(|s: &mut State| {
            s.details.question -= 1;
            s.answer.clear();
        }));
    }
    card.child(
        actions.child(spacer()).child(
            t.primary(
                "submit-answer",
                if s.details.question + 1 < request.questions.len() {
                    "Next"
                } else {
                    "Submit answer"
                },
            )
            .on_press(next),
        ),
    )
}

pub(super) fn view(s: &State, t: Theme, pad: f32, height: f32) -> El {
    if s.live && !s.workspace.operate {
        return el();
    }
    let content = if let Some(a) = s.details.approvals.first() {
        let mut card = col().w_full().padding(15.).gap(9.).child(label(
            format!("Approval required · {}", a.request_kind),
            14.,
            620.,
            t.ink,
        ));
        for text in [a.reason.as_ref(), a.detail.as_ref()].into_iter().flatten() {
            card = card.child(
                label(text, 13., 470., t.ink)
                    .w_full()
                    .wrap()
                    .selectable(true),
            );
        }
        if a.response_capability == "not_resumable" {
            card.child(label(
                "This request is no longer active.",
                13.,
                460.,
                t.muted,
            ))
        } else {
            if a.supports_feedback {
                card = card.child(
                    text_input(&s.feedback, TextStyle::new(13., 430.))
                        .key("feedback")
                        .label("Feedback")
                        .placeholder("Optional feedback", t.muted)
                        .color(t.ink)
                        .w_full()
                        .h(36.)
                        .padding(8.)
                        .border(1., t.line)
                        .radius(7.)
                        .on_edit(|s: &mut State| &mut s.feedback),
                );
            }
            if let Some(options) = &a.options
                && !options.is_empty()
            {
                for option in options {
                    let decision = option.decision.clone();
                    if let Some(warning) = &option.warning {
                        card = card.child(label(warning, 12., 500., t.warning).w_full().wrap());
                    }
                    card = card.child(
                        t.button(format!("approval-{decision}"), &option.label)
                            .border(1., t.line)
                            .on_press(move |s: &mut State| approve(s, &decision)),
                    );
                }
                card
            } else {
                card.child(
                    row()
                        .w_full()
                        .gap(7.)
                        .center_y()
                        .child(
                            t.button("decline", "Decline")
                                .on_press(|s: &mut State| approve(s, "decline")),
                        )
                        .child(spacer())
                        .child(
                            t.button("allow-session", "Allow for session")
                                .on_press(|s: &mut State| approve(s, "acceptForSession")),
                        )
                        .child(
                            t.primary("allow", "Allow once")
                                .on_press(|s: &mut State| approve(s, "accept")),
                        ),
                )
            }
        }
    } else if let Some(request) = s.details.questions.first() {
        questionnaire(s, t, request)
    } else {
        return el();
    };
    col().w_full().px(pad).child(
        col()
            .w_full()
            .key("request")
            .max_h(height * 0.42)
            .radius(12.)
            .border(1., t.line)
            .fill(t.surface)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(content),
    )
}
