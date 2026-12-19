use super::*;
use crate::devices::{Devices, Invite, Page, Snapshot};
use serde_json::Value;

pub(super) fn scroll_key(page: &Page) -> &'static str {
    match page {
        Page::List => "device-list",
        Page::Create => "pair-device",
        Page::Session(_) => "device-session",
        Page::Link(_) => "device-link",
        Page::Trusted(_) => "trusted-device",
        Page::SignOut => "device-signout",
    }
}

fn hint(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 450., t.muted).w_full().wrap()
}

fn heading(t: Theme, text: &str) -> El {
    label(text, 13., 610., t.ink).w_full().pt(5.).px(5.)
}

fn entry(t: Theme, key: String, title: &str, detail: &str, page: Page, active: bool) -> El {
    row()
        .key(key)
        .w_full()
        .h(50.)
        .radius(8.)
        .px(10.)
        .gap(9.)
        .center_y()
        .role("button")
        .focusable(true)
        .label(title.to_owned())
        .hover_fill(t.hover)
        .on_press(move |s: &mut State| s.devices.go(page.clone()))
        .child(dot(if active { t.ok } else { t.muted }))
        .child(
            col()
                .gap(1.)
                .grow(1.)
                .shrink()
                .child(label(title, 13.5, 540., t.ink).w_full().truncate())
                .child(label(detail, 12., 450., t.muted).w_full().truncate()),
        )
        .child(icon(&ic::CHEVRON_RIGHT, 15.).color(t.muted))
}

fn action(d: &Devices, t: Theme, key: &'static str, title: &str, request: Value) -> El {
    t.button(key, title)
        .border(1., t.line)
        .disabled(d.request.is_some())
        .on_press(move |s: &mut State| s.change_access(request.clone()))
}

fn listing(t: Theme, data: &Snapshot, mut list: El) -> El {
    if let Some(denial) = &data.denial {
        list = list.child(hint(t, denial));
    }
    if data.writable && data.denial.is_none() {
        list = list.child(t.primary("new-client", "Pair a device").on_press(
            |s: &mut State, tx: &mut Tx| {
                s.devices.go(Page::Create);
                tx.focus("device-name", false);
            },
        ));
    } else if !data.writable {
        list = list.child(hint(t, "This session has view-only access to devices."));
    }
    if !data.links.is_empty() {
        list = list
            .child(t.separator())
            .child(heading(t, "Pending requests and links"));
        for l in &data.links {
            let detail = if l.code.is_some() {
                "Review device approval".to_owned()
            } else {
                format!("Expires {}", l.expires)
            };
            list = list.child(entry(
                t,
                format!("client-link-{}", l.id),
                &l.name,
                &detail,
                Page::Link(l.id.clone()),
                true,
            ));
        }
    }
    list = list
        .child(t.separator())
        .child(heading(t, "Authorized clients"));
    for client in &data.sessions {
        let detail = if client.current {
            "This window".to_owned()
        } else if client.connected {
            "Connected".to_owned()
        } else if let Some(at) = &client.last_seen {
            format!("Last seen {at}")
        } else {
            "Offline".to_owned()
        };
        list = list.child(entry(
            t,
            format!("session-{}", client.id),
            &client.name,
            &detail,
            Page::Session(client.id.clone()),
            client.connected || client.current,
        ));
    }
    if data.writable && data.sessions.iter().any(|s| !s.current) {
        list = list.child(
            t.button("remove-others", "Sign out other clients")
                .on_press(|s: &mut State| s.devices.go(Page::SignOut)),
        );
    }
    if !data.devices.is_empty() {
        list = list
            .child(t.separator())
            .child(heading(t, "Trusted T3 Connect devices"));
        for trusted in &data.devices {
            list = list.child(entry(
                t,
                format!("trusted-{}", trusted.id),
                &trusted.name,
                &format!("Approved {}", trusted.approved),
                Page::Trusted(trusted.id.clone()),
                true,
            ));
        }
    }
    list
}

fn grant_summary(t: Theme, data: &Snapshot, grants: &[String], list: El) -> El {
    let names = grants
        .iter()
        .map(|id| {
            data.scopes
                .iter()
                .find(|g| g.id == *id)
                .map_or(id.as_str(), |g| g.title.as_str())
        })
        .collect::<Vec<_>>();
    list.child(heading(t, "Permissions"))
        .child(hint(t, names.join(" · ")))
}

fn create(d: &Devices, t: Theme, data: &Snapshot, mut list: El) -> El {
    let mut buttons = row().center_y().gap(4.).w_full();
    for (key, name, read_only) in [
        ("read-only", "Read only", true),
        ("standard", "Standard", false),
    ] {
        buttons = buttons.child(
            t.button(key, name)
                .border(1., t.line)
                .disabled(d.request.is_some())
                .on_press(move |s: &mut State| s.devices.preset(read_only)),
        );
    }
    buttons = buttons.child(spacer()).child(
        t.primary("invite", "Create pairing code")
            .disabled(d.selected.is_empty() || d.request.is_some())
            .on_press(State::issue_invite),
    );
    list = list
        .child(
            text_input(&d.name, TextStyle::new(14., 450.))
                .key("device-name")
                .single_line()
                .w_full()
                .h(39.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .label("Device name")
                .placeholder("Device name (optional)", t.muted)
                .on_edit(|s: &mut State| &mut s.devices.name),
        )
        .child(buttons);
    let selected = |f: fn(&crate::devices::Grant) -> bool| {
        data.scopes
            .iter()
            .any(|g| d.selected.contains(&g.id) && f(g))
    };
    if selected(|g| g.terminal) {
        list = list.child(
            label(
                "Terminal access lets this device run commands on the host.",
                12.5,
                500.,
                t.warning,
            )
            .w_full()
            .wrap(),
        );
    }
    if selected(|g| g.admin) {
        list = list.child(
            label(
                "Relay administrators can replace the trusted pairing issuer.",
                12.5,
                500.,
                t.warning,
            )
            .w_full()
            .wrap(),
        );
    }
    list = list.child(t.separator());
    for scope in data.scopes.iter().filter(|g| g.allowed) {
        let id = scope.id.clone();
        let chosen = d.selected.contains(&id);
        let mark = if chosen {
            icon(&ic::CHECK, 15.).color(t.accent)
        } else {
            el()
        };
        list = list.child(
            row()
                .key(format!("grant-{id}"))
                .w_full()
                .center_y()
                .px(9.)
                .py(6.)
                .radius(8.)
                .gap(10.)
                .role("button")
                .label(scope.title.clone())
                .focusable(true)
                .hover_fill(t.hover)
                .disabled(d.request.is_some())
                .on_press(move |s: &mut State| s.devices.toggle(&id))
                .child(
                    el().size(19., 19.)
                        .radius(5.)
                        .border(1., if chosen { t.accent } else { t.line })
                        .center()
                        .fill(if chosen { t.tint } else { t.bg })
                        .child(mark),
                )
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .gap(1.)
                        .child(label(&scope.title, 13.5, 550., t.ink))
                        .child(
                            label(&scope.description, 12., 430., t.muted)
                                .w_full()
                                .wrap(),
                        ),
                ),
        );
    }
    list.child(
        t.primary("invite-bottom", "Create pairing code")
            .disabled(d.selected.is_empty() || d.request.is_some())
            .on_press(State::issue_invite),
    )
}

fn share(d: &Devices, t: Theme, invite: &Invite, mut list: El) -> El {
    list = list.child(hint(
        t,
        format!(
            "Use this code once before {}. Keep it private.",
            invite.expires
        ),
    ));
    let target = invite.targets.get(d.address);
    for (index, address) in invite.targets.iter().enumerate() {
        let origin = if address.local {
            format!("{} · This computer only", address.origin)
        } else {
            address.origin.clone()
        };
        list = list.child(
            t.button(format!("invite-{index}"), origin)
                .w_full()
                .fill(if d.address == index { t.tint } else { t.side })
                .on_press(move |s: &mut State| s.devices.select_address(index)),
        );
    }
    if target.is_none_or(|a| a.local) {
        list=list.child(hint(t,"No network address is available. For another device, use a reachable server address with the code."));
    }
    let mut buttons = row().gap(5.).center_y().child(
        t.button(
            "reveal-device-code",
            if d.revealed { "Hide code" } else { "Show code" },
        )
        .on_press(|s: &mut State| s.devices.reveal()),
    );
    buttons = buttons.child(
        t.button("copy-device-code", "Copy code")
            .border(1., t.line)
            .on_press(|s: &mut State, tx: &mut Tx| {
                if let Some(i) = &s.devices.invite {
                    tx.copy(i.credential.clone());
                }
            }),
    );
    if target.is_some() {
        buttons = buttons.child(t.primary("copy-device-link", "Copy link").on_press(
            |s: &mut State, tx: &mut Tx| {
                if let Some(link) = s
                    .devices
                    .invite
                    .as_ref()
                    .and_then(|i| i.targets.get(s.devices.address))
                {
                    tx.copy(link.url.clone());
                }
            },
        ));
    }
    list = list.child(buttons);
    if d.revealed {
        let mut content = col()
            .w_full()
            .center()
            .gap(9.)
            .radius(10.)
            .padding(12.)
            .fill(t.side)
            .child(label(&invite.credential, 19., 630., t.ink).wrap());
        if let Some(pixels) = &d.qr {
            content = content.child(el().size(210., 210.).pixels(pixels));
        }
        list = list.child(content);
    }
    list
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let d = &s.devices;
    let mut header = row().center_y().gap(8.).w_full();
    if d.page != Page::List {
        header = header.child(
            t.chip("devices-back", "All devices", &ic::CHEVRON_LEFT)
                .disabled(d.request.is_some())
                .on_press(|s: &mut State| s.devices.go(Page::List)),
        );
    }
    list = list.gap(8.).child(
        header.child(spacer()).child(
            label(s.environment_name(), 12.5, 520., t.muted)
                .truncate()
                .shrink()
                .pr(6.),
        ),
    );
    if let Some(error) = &d.error {
        list = list.child(label(error, 13., 460., t.error).w_full().wrap());
    }
    let Some(data) = &d.data else {
        return if d.error.is_some() {
            list.child(
                t.button("reload-access", "Retry")
                    .on_press(State::show_devices),
            )
        } else {
            list.child(hint(t, "Loading device access…"))
        };
    };
    match &d.page {
        Page::List => listing(t, data, list),
        Page::Create => create(d, t, data, list),
        Page::Session(id) => {
            let Some(client) = data.sessions.iter().find(|c| c.id == *id) else {
                return list;
            };
            list = list.child(heading(t, &client.name));
            if let Some(ip) = &client.ip {
                list = list.child(hint(t, ip));
            }
            list = list.child(hint(
                t,
                format!("Authorized {} · Expires {}", client.issued, client.expires),
            ));
            if client.current {
                list = list.child(hint(t, "You’re using this session."));
            } else if data.writable {
                list = list
                    .child(hint(
                        t,
                        "Signing out this client disconnects it. It will need to pair again.",
                    ))
                    .child(action(
                        d,
                        t,
                        "sign-out",
                        "Sign out this client",
                        json!({"type":"revokeSession","sessionId":id}),
                    ));
            }
            grant_summary(t, data, &client.scopes, list)
        }
        Page::Link(id) => {
            let link = data.links.iter().find(|l| l.id == *id);
            if let Some(link) = link {
                list = list.child(heading(t, &link.name));
            }
            if let Some(invite) = d.invite.as_ref().filter(|i| i.id == *id) {
                list = share(d, t, invite, list);
            } else if let Some(link) = link {
                if let Some(code) = &link.code {
                    list=list.child(label(code,23.,600.,t.ink))
                        .child(hint(t,"Approve only if you requested access and this exact code is shown on the other device."));
                    if data.writable && data.denial.is_none() {
                        list = list.child(action(
                            d,
                            t,
                            "approve-device",
                            "Approve matching device",
                            json!({"type":"approve","id":id}),
                        ));
                    }
                } else {
                    list=list.child(hint(t,"This pairing code is hidden. Revoke this link and create another if needed."));
                }
                list = list.child(hint(t, format!("Expires {}", link.expires)));
            }
            if data.writable {
                let title = if link.is_some_and(|l| l.code.is_some()) {
                    "Reject request"
                } else {
                    "Revoke link"
                };
                list = list.child(action(
                    d,
                    t,
                    "revoke-link",
                    title,
                    json!({"type":"revokeLink","id":id}),
                ));
            }
            if let Some(link) = link {
                list = grant_summary(t, data, &link.scopes, list);
            }
            list
        }
        Page::Trusted(id) => {
            let Some(device) = data.devices.iter().find(|c| c.id == *id) else {
                return list;
            };
            list = list.child(heading(t, &device.name)).child(hint(
                t,
                format!("{} · Approved {}", device.code, device.approved),
            ));
            if data.writable {
                list = list
                    .child(hint(
                        t,
                        "Forgetting a device removes its approval for future T3 Connect sessions.",
                    ))
                    .child(action(
                        d,
                        t,
                        "forget-device",
                        "Forget trusted device",
                        json!({"type":"forgetDevice","proofKeyThumbprint":id}),
                    ));
            }
            list
        }
        Page::SignOut => list
            .child(heading(t, "Sign out every other client?"))
            .child(hint(
                t,
                "Only this session will keep its access. Other clients will need to pair again.",
            ))
            .child(action(
                d,
                t,
                "confirm-sign-out",
                "Sign out other clients",
                json!({"type":"revokeOtherSessions"}),
            )),
    }
}
