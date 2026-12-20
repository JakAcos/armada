use super::*;
use crate::keybindings::{COMMANDS, Command, Rule};

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn pill(t: Theme, key: impl rune::IntoMemoKey, body: impl Into<String>, color: Color) -> El {
    row()
        .key(key)
        .h(26.)
        .px(8.)
        .center()
        .radius(6.)
        .border(1., t.line)
        .fill(t.bg)
        .child(label(body, 12.5, 540., color))
}

fn warning(t: Theme, conflicts: &[String]) -> El {
    label(
        format!("Also runs: {}", conflicts.join(", ")),
        12.,
        480.,
        t.warning,
    )
    .w_full()
    .wrap()
    .pl(10.)
}

fn recorder(s: &State, t: Theme, edit: &crate::keybindings::Edit) -> El {
    let saving = s.keybindings.saving.is_some();
    let draft = edit.draft.as_deref();
    let shown = draft
        .and_then(|key| key.parse::<rune::Chord>().ok())
        .map(|chord| chord.label());
    let mut body = col().w_full().gap(6.).child(
        row()
            .w_full()
            .gap(6.)
            .center_y()
            .child(
                row()
                    .key("keybinding-recorder")
                    .role("textbox")
                    .label("Press the new shortcut")
                    .focusable(true)
                    .grow(1.)
                    .h(34.)
                    .px(10.)
                    .center_y()
                    .radius(7.)
                    .border(1., t.accent)
                    .fill(t.bg)
                    .on_key_preview(State::keybinding_key)
                    .child(label(
                        shown.unwrap_or_else(|| "Press the new shortcut…".into()),
                        13.,
                        520.,
                        if draft.is_some() { t.ink } else { t.muted },
                    )),
            )
            .child(
                t.button("cancel-keybinding", "Cancel")
                    .disabled(saving)
                    .on_press(|s: &mut State| s.cancel_keybinding()),
            )
            .child(
                t.primary("save-keybinding", if saving { "Saving…" } else { "Save" })
                    .disabled(saving || draft.is_none())
                    .opacity(if draft.is_some() { 1. } else { 0.5 })
                    .on_press(|s: &mut State| s.save_keybinding()),
            ),
    );
    if let Some(key) = draft {
        let conflicts =
            s.keybindings
                .conflicts(edit.command, key, &edit.when, edit.replace.as_ref());
        if !conflicts.is_empty() {
            body = body.child(warning(t, &conflicts));
        }
    }
    body
}

fn line(s: &State, t: Theme, command: Command, rule: Option<&Rule>, index: usize) -> El {
    let keys = &s.keybindings;
    let binding = rule.map(Rule::binding);
    let editing = keys
        .edit
        .as_ref()
        .filter(|e| e.command == command && e.replace == binding);
    let mut title = col().grow(1.).shrink().child(
        label(command.title(), 13.5, 480., t.ink)
            .truncate()
            .w_full(),
    );
    if let Some(rule) = rule.filter(|r| !r.when.is_empty() && !r.unassigned()) {
        title = title.child(label(format!("When {}", rule.when), 11.5, 450., t.muted).truncate());
    }
    let mut row_el = row()
        .key(format!("keybinding-{}-{index}", command.id()))
        .w_full()
        .min_h(40.)
        .gap(6.)
        .px(10.)
        .center_y()
        .radius(7.)
        .hover_fill(t.hover)
        .child(title);
    if editing.is_none() {
        let shown = rule.filter(|r| !r.unassigned()).and_then(Rule::label);
        row_el = row_el.child(match shown {
            Some(chord) => pill(t, "chord", chord, t.ink),
            None => pill(t, "chord", "Not assigned", t.muted),
        });
        if keys.writable {
            let replace = binding.clone();
            row_el = row_el.child(
                t.button("change", "Change")
                    .disabled(keys.saving.is_some() || keys.edit.is_some())
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.record_keybinding(command, replace.clone(), tx)
                    }),
            );
            if let Some(rule) = rule.filter(|r| r.custom && r.default.is_some()) {
                let current = rule.binding();
                row_el = row_el.child(
                    t.button("reset", "Reset")
                        .help(format!(
                            "Back to {}",
                            rule.default
                                .as_ref()
                                .and_then(|d| d.key.parse::<rune::Chord>().ok())
                                .map_or_else(String::new, |c| c.label())
                        ))
                        .disabled(keys.saving.is_some() || keys.edit.is_some())
                        .on_press(move |s: &mut State| {
                            s.reset_keybinding(command, current.clone())
                        }),
                );
            }
        }
    }
    let mut block = col().w_full().gap(4.).child(row_el);
    if let Some(edit) = editing {
        block = block.child(recorder(s, t, edit));
    } else if let Some(rule) = rule.filter(|r| !r.unassigned()) {
        let conflicts = keys.conflicts(command, &rule.key, &rule.when, binding.as_ref());
        if !conflicts.is_empty() {
            block = block.child(warning(t, &conflicts));
        }
    }
    block
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let keys = &s.keybindings;
    if keys.rules.is_empty() {
        return list.child(hint(t, "Connecting to the server…").padding(8.));
    }
    list = list.child(
        hint(
            t,
            if keys.writable {
                "Shared with T3 Code on this machine's server. Other shortcuts stay as they are."
            } else {
                "This connection can view shortcuts but cannot change them."
            },
        )
        .padding(8.),
    );
    if let Some(error) = &keys.error {
        list = list.child(label(error, 13., 500., t.error).w_full().wrap().padding(8.));
    }
    for (command, _, _) in COMMANDS {
        let rules: Vec<_> = keys
            .rules
            .iter()
            .filter(|r| r.native() == Some(command) && r.shown())
            .collect();
        if rules.is_empty() {
            list = list.child(line(s, t, command, None, 0));
        }
        for (index, rule) in rules.into_iter().enumerate() {
            list = list.child(line(s, t, command, Some(rule), index));
        }
    }
    list
}
