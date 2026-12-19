use super::*;
use crate::private_input::{Card, Paste, PrivateInput, Stage};
use crate::protocol::Item;

fn hint(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 450., t.muted).w_full().wrap()
}

pub(super) fn card(s: &State, t: Theme, item: &Item, block: El) -> El {
    let mut block = block
        .padding(14.)
        .radius(11.)
        .border(1., t.line)
        .child(label(&item.text, 14., 600., t.ink).w_full().wrap());
    if let Some(reason) = &item.detail {
        block = block.child(hint(t, reason));
    }
    let mut tools = row().w_full().center_y().gap(8.).child(
        label(&item.status, 12.5, 540., t.muted)
            .grow(1.)
            .shrink()
            .wrap(),
    );
    if let Some(card) = &item.secret {
        if let Some(link) = &card.link {
            let url = link.href.clone();
            tools = tools.child(
                t.button(format!("private-url-{}", item.id), &link.host)
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if tx.open_url(&url).is_err() {
                            s.error = Some("Could not open this link.".into())
                        }
                    }),
            );
        }
        let id = item.id.clone();
        tools = tools.child(
            t.primary(format!("private-reply-{id}"), "Answer privately")
                .disabled(!s.live || !s.workspace.private_inputs.answer)
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_private(&id, tx)),
        );
    }
    block.child(tools)
}

pub(super) fn title(s: &State) -> &'static str {
    match s.private_input.stage {
        Stage::Paste(_) => "Review pasted keys",
        _ => "Private request",
    }
}

fn input(form: &PrivateInput, t: Theme, i: usize, name: &str, placeholder: &str) -> El {
    let Some(field) = form.fields.get(&i) else {
        return el();
    };
    let key = if field.is_secure() {
        format!("private-field-{i}")
    } else {
        format!("key-name-{i}")
    };
    let mut line = row().w_full().center_y().gap(5.).child(
        text_input(field, TextStyle::new(14., 450.))
            .key(key)
            .single_line()
            .label(name)
            .placeholder(placeholder, t.muted)
            .color(t.ink)
            .fill(t.bg)
            .border(1., t.line)
            .h(38.)
            .py(10.)
            .px(10.)
            .radius(7.)
            .grow(1.)
            .shrink()
            .disabled(form.saving())
            .on_edit_opt(move |s: &mut State| s.private_input.fields.get_mut(&i)),
    );
    if field.is_secure() {
        line = line.child(
            t.button(
                format!("reveal-{i}"),
                if field.is_revealed() { "Hide" } else { "Show" },
            )
            .disabled(form.saving())
            .on_press(move |s: &mut State| {
                if let Some(edit) = s.private_input.fields.get_mut(&i) {
                    edit.set_revealed(!edit.is_revealed());
                }
            }),
        );
    } else {
        line = line.child(
            t.tool(format!("omit-{i}"), "Remove key", &ic::CLOSE)
                .disabled(form.saving())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if let Stage::Paste(paste) = &mut s.private_input.stage {
                        paste.allow_plain = false;
                        paste.keys.retain(|j| *j != i);
                        if paste.keys.is_empty() {
                            s.paste_without_keys(tx);
                        }
                    }
                }),
        );
    }
    line
}

fn answer(s: &State, t: Theme, mut list: El, id: &str, card: &Card, source: Option<&str>) -> El {
    let form = &s.private_input;
    if let Some(item) = s.private_item(id) {
        list = list.child(label(&item.text, 15., 590., t.ink).w_full().wrap());
        if let Some(reason) = &item.detail {
            list = list.child(hint(t, reason));
        }
    }
    list = list.child(label(&card.note, 13., 500., t.accent).w_full().wrap());
    let sources = &s.workspace.private_inputs.sources;
    if card.reference && !sources.is_empty() {
        list = list.child(
            panels::line(t, "private-value", "Enter a value", source.is_none())
                .disabled(form.saving())
                .on_press(|s: &mut State, tx: &mut Tx| s.choose_source(None, tx)),
        );
        for src in sources {
            let key = src.id.clone();
            list = list.child(
                panels::line(
                    t,
                    format!("source-{key}"),
                    format!("Read once from {}", src.label),
                    source == Some(key.as_str()),
                )
                .disabled(form.saving())
                .on_press(move |s: &mut State, tx: &mut Tx| s.choose_source(Some(key.clone()), tx)),
            );
        }
    }
    if let Some(provider) = sources.iter().find(|src| Some(src.id.as_str()) == source) {
        list = list.child(input(form, t, 0, "Secret reference", &provider.placeholder));
    } else {
        for (i, f) in card.fields.iter().enumerate() {
            if !card.reference {
                list = list.child(label(&f.label, 13., 540., t.ink).w_full().wrap().pt(6.));
            }
            list = list.child(input(form, t, i, &f.label, &f.placeholder));
        }
    }
    let enabled = s.live && !form.saving() && s.workspace.private_inputs.answer;
    list.child(
        row()
            .w_full()
            .gap(6.)
            .center_y()
            .pt(8.)
            .child(
                t.button("private-decline", "Decline")
                    .disabled(!enabled)
                    .on_press(|s: &mut State| s.answer_private(true)),
            )
            .child(spacer())
            .child(
                t.button("private-cancel", "Cancel")
                    .disabled(form.saving())
                    .on_press(State::dismiss_private),
            )
            .child(
                t.primary(
                    "private-submit",
                    if form.saving() {
                        "Saving…"
                    } else {
                        "Save privately"
                    },
                )
                .disabled(!enabled || !form.complete())
                .on_press(|s: &mut State| s.answer_private(false)),
            ),
    )
}

fn paste(s: &State, t: Theme, mut list: El, paste: &Paste) -> El {
    let form = &s.private_input;
    if paste.confirm_plain {
        return list.child(label("Paste keys as plain text?",15.,590.,t.ink))
            .child(hint(t,"This puts the original keys in your saved draft. Sending it will expose them in the conversation and to your model."))
            .child(row().w_full().pt(7.).center_y().gap(8.).child(spacer())
                .child(t.button("plain-back","Back").on_press(|s:&mut State|{
                    if let Stage::Paste(paste)=&mut s.private_input.stage{paste.confirm_plain=false;}
                }))
                .child(t.primary("plain-confirm","Paste original text").on_press(State::paste_exposed)));
    }
    list=list.child(hint(t,"Store each key in a private file on this environment. The agent’s commands can read it for 24 hours. Only the file path goes into your message."));
    for &i in &paste.keys {
        list = list.child(input(form, t, i, "Key name", "Environment variable name"));
    }
    let available = s.live && s.workspace.private_inputs.store;
    let duplicate = form.name_conflicts();
    if !available {
        list = list.child(hint(t, "This connection cannot store keys."));
    } else if duplicate {
        list = list.child(hint(
            t,
            "Use a different name for each key, including keys already in your draft.",
        ));
    }
    let mut footer = row().w_full().center_y().gap(5.).pt(7.);
    if paste.allow_plain {
        footer = footer.child(
            t.button("plain", "Paste as text…")
                .disabled(form.saving())
                .on_press(State::paste_exposed),
        );
    }
    list.child(
        footer
            .child(spacer())
            .child(
                t.button(
                    "drop-keys",
                    if paste.remaining.is_empty() {
                        "Discard"
                    } else {
                        "Keep other text"
                    },
                )
                .disabled(form.saving())
                .on_press(State::paste_without_keys),
            )
            .child(
                t.primary(
                    "save-keys",
                    if form.saving() {
                        "Storing…"
                    } else if paste.keys.len() == 1 {
                        "Store key"
                    } else {
                        "Store keys"
                    },
                )
                .disabled(!available || form.saving() || duplicate)
                .on_press(State::store_paste),
            ),
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    list = list
        .gap(9.)
        .px(6.)
        .child(label(s.environment_name(), 12., 520., t.muted));
    if let Some(error) = &s.private_input.error {
        list = list.child(label(error, 13., 480., t.error).w_full().wrap());
    }
    match &s.private_input.stage {
        Stage::Paste(data) => paste(s, t, list, data),
        Stage::Answer { id, card, source } => answer(s, t, list, id, card, source.as_deref()),
        _ => list,
    }
}
