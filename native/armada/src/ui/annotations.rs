use super::*;
use crate::annotations::Source;
use rune::Key;

pub(super) fn view(s: &State, t: Theme, mut list: El, height: f32) -> El {
    let Some(form) = &s.comment else {
        return list;
    };
    let editing = matches!(form.source, Source::Editing(_));
    list = list
        .key("review-note-content")
        .gap(10.)
        .child(label(&form.location, 13., 560., t.ink).w_full().wrap())
        .child(
            col()
                .key("review-selection")
                .w_full()
                .max_h((height * 0.33).max(70.))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    label(&form.excerpt, 12.5, 430., t.ink)
                        .font(TextStyle::new(12.5, 430.).lh(19.).mono())
                        .fill(t.side)
                        .padding(10.)
                        .radius(6.)
                        .w_full()
                        .wrap()
                        .selectable(true),
                ),
        )
        .child(
            text_input(&form.input, TextStyle::new(14., 440.).lh(20.))
                .key("review-note")
                .label("Review comment")
                .placeholder(
                    if editing {
                        "Edit the note"
                    } else {
                        "Add a note, or leave blank to quote the selection"
                    },
                    t.muted,
                )
                .color(t.ink)
                .fill(t.bg)
                .border(1., t.line)
                .py(9.)
                .px(10.)
                .radius(7.)
                .h(90.)
                .wrap()
                .w_full()
                .on_edit_opt(|s: &mut State| s.comment.as_mut().map(|form| &mut form.input))
                .on_input_change(|s: &mut State, _| {
                    if let Some(form) = s.comment.as_mut() {
                        form.error = None;
                    }
                })
                .on_key_preview(|s: &mut State, key, tx| {
                    (key.key == Key::Escape || (key.mods.primary() && key.key == Key::Enter))
                        && crate::shortcuts(s, key, tx)
                })
                .disabled(s.references.busy()),
        );
    if let Some(error) = form.error.as_ref() {
        list = list.child(label(error, 12.5, 480., t.error).w_full().wrap());
    }
    let mut actions = row().key("review-note-actions").w_full().center_y().gap(8.);
    if !editing && form.input.text.trim().is_empty() {
        actions = actions.child(
            t.button("paste-location", "Location only")
                .disabled(s.references.busy())
                .on_press(State::insert_location),
        );
    }
    list.child(
        actions
            .child(spacer())
            .child(
                t.button("cancel-quote", "Cancel")
                    .on_press(super::panels::close),
            )
            .child(
                t.primary(
                    "save-quote",
                    if editing {
                        "Update comment"
                    } else {
                        "Add to prompt"
                    },
                )
                .help(if cfg!(target_os = "macos") {
                    "Cmd+Enter"
                } else {
                    "Ctrl+Enter"
                })
                .disabled(!s.can_attach() || s.references.busy() || s.sending())
                .on_press(State::submit_comment),
            ),
    )
}
