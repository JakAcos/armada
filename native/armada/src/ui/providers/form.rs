use super::*;

pub(super) fn field_link(
    t: Theme,
    key: impl rune::IntoMemoKey,
    title: &str,
    detail: &str,
    edit: Edit,
) -> El {
    item(t, key, title, detail)
        .on_press(move |s: &mut State, tx: &mut Tx| s.provider_form(edit.clone(), tx))
}
fn input(p: &Settings, t: Theme, title: &str, placeholder: &str, multiline: bool) -> El {
    let edit = text_input(&p.field, TextStyle::new(14., 450.))
        .key("provider-value")
        .label(title)
        .placeholder(placeholder, t.muted)
        .color(t.ink)
        .fill(t.bg)
        .w_full()
        .h(if multiline { 112. } else { 38. })
        .px(10.)
        .radius(7.)
        .border(1., t.line)
        .on_edit(|s: &mut State| &mut s.provider_settings.field);
    if multiline {
        edit.py(7.)
    } else {
        edit.py(10.).single_line().on_submit(State::provider_submit)
    }
}
fn save(p: &Settings, t: Theme, title: &str) -> El {
    row()
        .w_full()
        .gap(7.)
        .center_y()
        .child(spacer())
        .child(
            t.button("cancel-edit", "Cancel")
                .on_press(State::provider_back),
        )
        .child(
            t.primary("save-edit", title)
                .disabled(!p.can_save())
                .on_press(State::provider_submit),
        )
}
pub(super) fn create(p: &Settings, t: Theme, list: El, name: &str) -> El {
    list.child(heading(t, format!("Add {name}")))
        .child(hint(
            t,
            "The new provider starts disabled. Check its settings before enabling it.",
        ))
        .child(input(p, t, "Display name", "Name this provider", false))
        .child(save(p, t, "Add provider"))
}
pub(super) fn variables(t: Theme, e: &Entry, mut list: El) -> El {
    list = list.child(heading(t, "Environment variables")).child(hint(
        t,
        "These variables are passed to this provider when the server starts its process.",
    ));
    for row in &e.variables {
        let value = if row.locked {
            "Managed"
        } else if row.secret {
            "Secret"
        } else {
            row.value.as_deref().unwrap_or("")
        };
        list = list.child(
            field_link(
                t,
                format!("variable-{}", row.key),
                &row.key,
                value,
                Edit::Variable(Some(row.key.clone())),
            )
            .disabled(row.locked),
        );
    }
    if !e.whole_environment {
        list = list.child(
            t.button("add-var", "Add variable")
                .on_press(|s: &mut State, tx: &mut Tx| s.provider_form(Edit::Variable(None), tx)),
        );
    }
    list
}
pub(super) fn edit(p: &Settings, t: Theme, e: &Entry, mut list: El, edit: &Edit) -> El {
    match edit {
        Edit::Rename => {
            list = list.child(heading(t, "Display name")).child(input(
                p,
                t,
                "Display name",
                "Use the default name",
                false,
            ))
        }
        Edit::Accent => {
            list = list.child(heading(t, "Accent color")).child(input(
                p,
                t,
                "Hex color",
                "#4466CC",
                false,
            ))
        }
        Edit::Variable(key) => {
            if let Some(key) = key {
                list = list.child(heading(t, key));
            } else {
                list = list.child(heading(t, "New environment variable")).child(
                    text_input(&p.key, TextStyle::new(14., 450.))
                        .key("provider-name")
                        .label("Variable name")
                        .placeholder("Variable name", t.muted)
                        .w_full()
                        .h(38.)
                        .py(10.)
                        .px(10.)
                        .radius(7.)
                        .border(1., t.line)
                        .fill(t.bg)
                        .color(t.ink)
                        .single_line()
                        .on_edit(|s: &mut State| &mut s.provider_settings.key)
                        .on_submit(|_: &mut State, tx: &mut Tx| tx.focus("provider-value", false)),
                );
            }
            list = list.child(input(
                p,
                t,
                "Variable value",
                if p.sensitive {
                    "Enter a new secret value"
                } else {
                    "Value"
                },
                false,
            ));
            if key.is_none() {
                list = list.child(
                    choice(t, "sensitive", "Store as a secret", p.sensitive).on_press(
                        |s: &mut State| {
                            let p = &mut s.provider_settings;
                            p.sensitive = !p.sensitive;
                            p.field.set_secure(p.sensitive);
                        },
                    ),
                );
            }
            if let Some(key) = key
                && let Some(request) = p
                    .edit(json!({"type":"variable","key":key,"value":null,"sensitive":p.sensitive}))
            {
                list = list.child(confirm(
                    t,
                    "remove-variable",
                    "Remove variable",
                    format!("Remove {key} from this provider?"),
                    request,
                ));
            }
        }
        Edit::Field(key) => {
            let Some(field) = e.fields.iter().find(|f| f.key == *key && !f.locked) else {
                return list.child(hint(t, "This setting is no longer editable."));
            };
            list = list.child(heading(t, &field.label));
            if let Some(help) = &field.description {
                list = list.child(hint(t, help));
            }
            if field.control == "switch" {
                let current = field
                    .value
                    .as_ref()
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                for (title, value) in [("On", true), ("Off", false)] {
                    let key = key.clone();
                    list = list.child(
                        choice(t, format!("toggle-{value}"), title, current == value)
                            .disabled(p.pending.is_some())
                            .on_press(move |s: &mut State| {
                                s.provider_edit(json!({"type":"field","key":key,"value":value}))
                            }),
                    );
                }
                return list;
            }
            if let Some(options) = &field.options {
                for option in options {
                    let key = key.clone();
                    let value = option.value.clone();
                    list = list.child(
                        choice(
                            t,
                            format!("choice-{value}"),
                            &option.label,
                            field.text() == value,
                        )
                        .disabled(p.pending.is_some())
                        .on_press(move |s: &mut State| {
                            s.provider_edit(json!({"type":"field","key":key,"value":value}))
                        }),
                    );
                }
                return list;
            }
            list = list.child(input(
                p,
                t,
                &field.label,
                field.placeholder.as_deref().unwrap_or(""),
                field.control == "textarea",
            ));
            if field.secret && field.configured {
                list=list.child(hint(t,"A value is saved. Enter a replacement or clear the stored value."))
                    .child(confirm(t,"clear-secret","Clear stored value","Clear this setting for the provider?",
                        json!({"type":"edit","edit":{"type":"field","driver":e.driver,"instanceId":e.id,"key":key,"value":""}})));
            }
        }
    }
    list.child(save(p, t, "Save"))
}
