use super::*;
use crate::tasks::{Delivery, Filter};

fn settings(s: &State, t: Theme, mut list: El) -> El {
    let f = &s.tasks.form;
    list = list.child(
        panels::line(
            t,
            "sign-hook",
            "Require an HMAC signature",
            f.signature_enabled,
        )
        .on_press(|s: &mut State| {
            let f = &mut s.tasks.form;
            f.signature_enabled = !f.signature_enabled;
            if !f.signature_enabled {
                f.signature_secret = TextEdit::new("").secure()
            }
        }),
    );
    if f.signature_enabled {
        list = list
            .child(heading(t, "Signature header"))
            .child(field(
                t,
                &f.signature_header,
                "hook-header",
                "Signature header",
                |f| &mut f.signature_header,
            ))
            .child(heading(t, "Prefix"))
            .child(field(
                t,
                &f.signature_prefix,
                "hook-prefix",
                "Optional prefix",
                |f| &mut f.signature_prefix,
            ))
            .child(
                panels::line(
                    t,
                    "hook-base64",
                    "Use base64 instead of hex",
                    f.signature_encoding == "base64",
                )
                .on_press(|s: &mut State| {
                    let enc = &mut s.tasks.form.signature_encoding;
                    *enc = if enc == "base64" { "hex" } else { "base64" }.into()
                }),
            )
            .child(heading(t, "Signing secret"))
            .child(field(
                t,
                &f.signature_secret,
                "hook-secret",
                if f.has_secret {
                    "Leave blank to keep the stored secret"
                } else {
                    "Required secret"
                },
                |f| &mut f.signature_secret,
            ));
    }
    list = list
        .child(t.separator())
        .child(heading(t, "Delivery filters"))
        .child(hint(
            t,
            "All filters must match. Paths begin with body, headers or query.",
        ));
    for (i, filter) in f.filters.iter().enumerate() {
        let text = format!(
            "{}  ·  {}  {}",
            filter.path.text, filter.op, filter.value.text
        );
        list = list.child(
            panels::line(t, format!("hook-filter-{i}"), text, false)
                .on_press(move |s: &mut State| s.tasks.go(Page::Filter(i))),
        );
    }
    list.child(
        t.button("hook-add", "Add filter")
            .disabled(f.filters.len() >= 16)
            .on_press(|s: &mut State| {
                let filters = &mut s.tasks.form.filters;
                let index = filters.len();
                filters.push(Filter {
                    op: "equals".into(),
                    ..Default::default()
                });
                s.tasks.go(Page::Filter(index));
            }),
    )
    .child(t.separator())
    .child(heading(t, "Maximum age in minutes"))
    .child(field(
        t,
        &f.max_delivery_age_minutes,
        "age",
        "No limit",
        |f| &mut f.max_delivery_age_minutes,
    ))
    .child(heading(t, "Ignore repeated requests with the same key"))
    .child(field(
        t,
        &f.replay_key,
        "replay-key",
        "Optional, for example {{headers.delivery-id}}",
        |f| &mut f.replay_key,
    ))
    .child(heading(t, "Combine requests with the same key"))
    .child(field(
        t,
        &f.coalesce_key,
        "coalesce-key",
        "Optional, for example {{body.id}}",
        |f| &mut f.coalesce_key,
    ))
    .child(field(
        t,
        &f.coalesce_window_seconds,
        "window-seconds",
        "Window in seconds (default 120)",
        |f| &mut f.coalesce_window_seconds,
    ))
}

fn filter(s: &State, t: Theme, i: usize, mut list: El) -> El {
    let Some(filter) = s.tasks.form.filters.get(i) else {
        return list;
    };
    let entry = |value: &TextEdit,
                 key: &'static str,
                 name: &'static str,
                 select: fn(&mut Filter) -> &mut TextEdit| {
        text_input(value, TextStyle::new(14., 450.))
            .key(key)
            .label(name)
            .placeholder(name, t.muted)
            .color(t.ink)
            .fill(t.bg)
            .border(1., t.line)
            .h(38.)
            .px(10.)
            .radius(7.)
            .w_full()
            .single_line()
            .on_edit_opt(move |s: &mut State| s.tasks.form.filters.get_mut(i).map(select))
    };
    list = list.child(heading(t, "Request field")).child(entry(
        &filter.path,
        "hook-path",
        "body.action",
        |f| &mut f.path,
    ));
    for (id, name) in [
        ("equals", "Equals"),
        ("notEquals", "Does not equal"),
        ("in", "Is one of"),
        ("startsWith", "Starts with"),
        ("exists", "Exists"),
    ] {
        list = list.child(panels::line(t, id, name, filter.op == id).on_press(
            move |s: &mut State| {
                if let Some(f) = s.tasks.form.filters.get_mut(i) {
                    f.op = id.into()
                }
            },
        ));
    }
    if filter.op != "exists" {
        list = list.child(entry(
            &filter.value,
            "hook-value",
            if filter.op == "in" {
                "Values separated by commas"
            } else {
                "Value"
            },
            |f| &mut f.value,
        ));
    }
    list.child(
        t.button("remove-filter", "Remove filter")
            .on_press(move |s: &mut State| {
                if i < s.tasks.form.filters.len() {
                    s.tasks.form.filters.remove(i);
                }
                s.tasks.go(Page::Webhook);
            }),
    )
}

fn summary(t: Theme, d: &Delivery) -> El {
    let mut card = section(t)
        .child(heading(
            t,
            format!(
                "{}  ·  {}",
                d.method,
                if d.pending_window {
                    "Opened window".into()
                } else {
                    d.outcome.replace('_', " ")
                }
            ),
        ))
        .child(hint(
            t,
            format!(
                "{}  ·  {} bytes  ·  {}",
                d.received_at,
                d.body_bytes,
                if d.signature_verified {
                    "Signature verified"
                } else {
                    "Signature unverified"
                }
            ),
        ));
    if !d.missing_fields.is_empty() {
        card = card.child(warn(
            t,
            format!("Missing fields  ·  {}", d.missing_fields.join(", ")),
        ))
    }
    if let Some(error) = &d.error {
        card = card.child(warn(t, error))
    }
    card
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let p = &s.tasks;
    match p.page {
        Page::Webhook => settings(s, t, list),
        Page::Filter(i) => filter(s, t, i, list),
        Page::Deliveries => {
            list = list.child(
                t.button("refresh-hook", "Refresh")
                    .on_press(|s: &mut State| s.task_request(json!({"type":"deliveries"}))),
            );
            if p.deliveries.is_empty() {
                list = list.child(hint(t, "No deliveries yet."))
            }
            for d in &p.deliveries {
                let id = d.id.clone();
                list = list.child(
                    summary(t, d)
                        .key(format!("hook-{id}"))
                        .role("button")
                        .label("Inspect delivery")
                        .focusable(true)
                        .hover_fill(t.hover)
                        .on_press(move |s: &mut State| {
                            s.task_request(json!({"type":"delivery","deliveryId":id}))
                        }),
                );
            }
            list
        }
        Page::Delivery => {
            let Some(d) = &p.delivery else { return list };
            list = list.child(summary(t, d));
            for (title, text) in [
                ("Rendered prompt", &d.rendered_prompt),
                ("Query", &d.query),
                ("Request body", &d.body),
            ] {
                if let Some(value) = text
                    && !value.is_empty()
                {
                    list = list.child(heading(t, title)).child(hint(t, value));
                }
            }
            if d.body_truncated {
                list = list.child(warn(t, "Only the first part of the body was retained."))
            }
            if !d.headers.is_empty() {
                list = list.child(heading(t, "Headers"));
                for (key, value) in &d.headers {
                    list = list.child(hint(t, format!("{key}  ·  {value}")));
                }
            }
            list
        }
        _ => list,
    }
}
