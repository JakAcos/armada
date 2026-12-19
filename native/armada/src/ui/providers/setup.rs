use super::*;

pub(super) fn install(p: &Settings, t: Theme, e: &Entry, mut list: El) -> El {
    list = list.child(heading(t, format!("{} installation", e.driver_name)));
    let input = json!({"instanceId":e.id});
    if e.can_update {
        let version = e.latest.as_deref().unwrap_or("the latest version");
        list = list.child(
            confirm(
                t,
                "update",
                "Update provider",
                format!(
                    "Update {} to {version} on this server? Running sessions may need to restart.",
                    e.driver_name
                ),
                json!({"type":"update","input":input}),
            )
            .disabled(e.updating),
        );
    }
    if !e.can_install {
        return list;
    }
    let Some(info) = &p.install else {
        return list.child(hint(t, "Checking the installation…"));
    };
    if let Some(v) = &info.installed_version {
        let kind = if info.source.as_deref() == Some("managed") {
            "Managed"
        } else {
            "Local"
        };
        list = list.child(hint(t, format!("{kind} version {v}")));
    }
    if let Some(message) = &info.message {
        list = list.child(hint(t, message));
    }
    if let Some(op) = &info.operation_id
        && matches!(
            info.phase.as_str(),
            "downloading" | "extracting" | "verifying"
        )
    {
        let progress = info.total_bytes.filter(|n| *n != 0).map_or_else(
            || format!("{} KiB", info.downloaded_bytes / 1024),
            |n| format!("{:.0}%", 100. * info.downloaded_bytes as f64 / n as f64),
        );
        return list
            .child(hint(t, format!("{}  ·  {progress}", info.phase)))
            .child(run(
                p,
                t,
                "cancel-install",
                "Cancel installation",
                json!({"type":"cancelInstall","input":{"instanceId":e.id,"operationId":op}}),
            ));
    }
    list = list.child(confirm(
        t,
        "install",
        if info.can_remove {
            "Reinstall"
        } else {
            "Install provider"
        },
        format!(
            "Download and install {} on the selected server?",
            e.driver_name
        ),
        json!({"type":"install","input":input}),
    ));
    if info.can_remove {
        list = list.child(confirm(
            t,
            "uninstall",
            "Uninstall provider",
            format!(
                "Remove the managed installation of {} from the selected server?",
                e.driver_name
            ),
            json!({"type":"uninstall","input":input}),
        ));
    }
    list
}

fn open(t: Theme, url: &str) -> El {
    let copy = url.to_owned();
    let open = copy.clone();
    row()
        .w_full()
        .gap(7.)
        .center_y()
        .child(
            t.primary("sign-in-url", "Open sign-in page")
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_provider_link(&open, tx)),
        )
        .child(
            t.button("sign-in-copy", "Copy link")
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copy.clone())),
        )
}

fn terminal(p: &Settings) -> El {
    let Some(term) = &p.terminal else {
        return el();
    };
    let (font, advance) = super::super::terminal::metrics();
    let line = super::super::terminal::LINE;
    let body = col()
        .key("provider-terminal")
        .role("textbox")
        .label("Sign-in terminal")
        .focusable(true)
        .w_full()
        .h(12. * line)
        .fill(Color::srgb(0x151820))
        .clip_x()
        .clip_y()
        .on_layout(move |s: &mut State, [_, _, w, h]| {
            if w > 0. && h > 0. {
                s.provider_resize((w / advance) as usize, (h / line) as usize);
            }
        })
        .on_key_preview(State::provider_key)
        .on_paste(|s: &mut State, text, _| s.provider_paste(text));
    super::super::terminal::cells(body, &term.screen, font, advance, true, true)
}

fn callback(p: &Settings, t: Theme, title: &str) -> El {
    col()
        .w_full()
        .gap(5.)
        .child(heading(t, title))
        .child(
            text_input(&p.field, TextStyle::new(14., 450.))
                .key("provider-callback")
                .label(title)
                .single_line()
                .color(t.ink)
                .fill(t.bg)
                .w_full()
                .h(38.)
                .py(10.)
                .px(10.)
                .radius(7.)
                .border(1., t.line)
                .on_edit(|s: &mut State| &mut s.provider_settings.field)
                .on_submit(State::provider_callback),
        )
        .child(
            t.primary("finish-auth", "Complete sign-in")
                .disabled(p.pending.is_some() || p.field.text.trim().is_empty())
                .on_press(State::provider_callback),
        )
}

fn active(p: &Settings, t: Theme, a: &Auth, mut list: El) -> El {
    match &a.interaction {
        Some(Interaction::DeviceCode { url, user_code, .. }) => {
            let code = user_code.clone();
            list = list
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(9.)
                        .px(6.)
                        .child(label(user_code, 18., 640., t.ink).shrink().truncate())
                        .child(
                            t.button("copy-device-code", "Copy code")
                                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(code.clone())),
                        ),
                )
                .child(open(t, url));
        }
        Some(Interaction::Browser {
            url,
            requires_consent,
            origin,
            accepts_callback,
            callback_kind,
            ..
        }) => {
            if *requires_consent {
                let origin = origin.as_deref().unwrap_or("the requested site");
                list = list.child(hint(
                    t,
                    format!("Allow this provider to request sign-in at {origin}?"),
                ));
                let mut controls = row().w_full().gap(7.);
                for (title, accept) in [("Allow and open", true), ("Decline", false)] {
                    controls = controls.child(
                        t.button(format!("respond-{accept}"), title)
                            .disabled(p.pending.is_some())
                            .on_press(move |s: &mut State| s.provider_consent(accept)),
                    );
                }
                list = list.child(controls);
            } else {
                list = list.child(open(t, url));
                if *accepts_callback {
                    list = list.child(callback(
                        p,
                        t,
                        if callback_kind.as_deref() == Some("code") {
                            "One-time code"
                        } else {
                            "Final redirect URL"
                        },
                    ));
                }
            }
        }
        Some(Interaction::Credentials { fields, .. }) => {
            for (index, (field, answer)) in fields.iter().zip(&p.answers).enumerate() {
                list = list.child(heading(t, &field.label)).child(
                    text_input(answer, TextStyle::new(14., 450.))
                        .key(format!("credential-{index}"))
                        .label(&field.label)
                        .single_line()
                        .w_full()
                        .h(38.)
                        .py(10.)
                        .px(10.)
                        .radius(7.)
                        .border(1., t.line)
                        .color(t.ink)
                        .fill(t.bg)
                        .on_edit(move |s: &mut State| &mut s.provider_settings.answers[index])
                        .on_submit(State::provider_credentials),
                );
            }
            list = list.child(
                t.primary("auth-enter", "Continue")
                    .disabled(p.pending.is_some())
                    .on_press(State::provider_credentials),
            );
        }
        Some(Interaction::Terminal { .. }) => list = list.child(terminal(p)),
        None => {
            if let Some(url) = &a.authorization_url {
                list = list
                    .child(open(t, url))
                    .child(callback(p, t, "Final redirect URL"));
            }
        }
    }
    if let Some(flow) = &a.flow_id {
        list = list.child(run(
            p,
            t,
            "auth-cancel",
            "Cancel sign-in",
            json!({"type":"cancel","input":{"instanceId":a.instance_id,"flowId":flow}}),
        ));
    }
    list
}

pub(super) fn auth(p: &Settings, t: Theme, e: &Entry, mut list: El) -> El {
    list = list.child(heading(t, format!("{} account", e.name)));
    let Some(a) = &p.auth else {
        return list.child(hint(t, "Reading sign-in methods…"));
    };
    if let Some(msg) = &a.message {
        list = list.child(hint(t, msg));
    }
    if a.active() {
        return active(p, t, a, list);
    }
    if let Some(account) = &e.account {
        list = list.child(hint(t, account));
    }
    if !e.installed || !e.enabled {
        list = list.child(hint(t, "Install and enable the provider to sign in."));
    } else if e.can_auth {
        let req = json!({"type":"start","input":{"instanceId":e.id}});
        if a.methods.is_empty() {
            list = list.child(run(p, t, "sign-in", "Sign in", req.clone()));
        }
        for method in &a.methods {
            let mut request = req.clone();
            request["input"]["methodId"] = json!(method.id);
            list = list.child(run(
                p,
                t,
                format!("auth-{}", method.id),
                &method.name,
                request,
            ));
            if let Some(desc) = method
                .account_email
                .as_ref()
                .or(method.description.as_ref())
            {
                list = list.child(hint(t, desc));
            }
            if method.can_remove {
                list=list.child(confirm(t,format!("remove-account-{}",method.id),"Remove account",format!("Remove {} on this server?",method.name),
                    json!({"type":"removeAccount","input":{"instanceId":e.id,"methodId":method.id}})));
            }
        }
    }
    if e.can_logout && (e.auth.as_deref() == Some("authenticated") || a.phase == "succeeded") {
        list = list.child(confirm(
            t,
            "sign-out",
            "Sign out",
            format!("Sign out of {} on this server?", e.name),
            json!({"type":"logout","input":{"instanceId":e.id}}),
        ));
    }
    list
}
