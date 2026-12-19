use super::*;
use crate::connections::{Environment, Method, Page};
use rune::TextEdit;
use serde_json::Value;

fn command(s: &State, t: Theme, key: &'static str, title: &str, request: Value) -> El {
    t.button(key, title)
        .disabled(s.connections.request.is_some())
        .on_press(move |s: &mut State| s.connection_command(request.clone()))
}

fn back(s: &State, t: Theme) -> El {
    t.chip("connections-back", "All environments", &ic::CHEVRON_LEFT)
        .disabled(s.connections.request.is_some())
        .on_press(State::show_connections)
}

fn status(s: &State, host: &Environment, t: Theme) -> El {
    let phase = s
        .connections
        .statuses
        .get(&host.id)
        .map_or("connecting", |st| st.phase.as_str());
    let (state, color) = if !host.enabled {
        ("Disconnected", t.muted)
    } else {
        match phase {
            "connected" => ("Connected", t.ok),
            "blocked" => ("Blocked", t.error),
            "offline" => ("Offline", t.muted),
            "backoff" => ("Retrying", t.warning),
            _ => ("Connecting", t.warning),
        }
    };
    let mut detail = state.to_string();
    if let Some(address) = &host.address {
        detail.push_str(" · ");
        detail.push_str(address);
    }
    row().center_y().gap(10.).w_full().child(dot(color)).child(
        col()
            .gap(1.)
            .grow(1.)
            .shrink()
            .child(label(host.name(), 13.5, 540., t.ink).w_full().truncate())
            .child(label(detail, 12., 450., t.muted).w_full().truncate()),
    )
}

fn listing(s: &State, t: Theme, mut list: El) -> El {
    for host in &s.connections.hosts {
        let id = host.id.clone();
        let selected = s.selected_environment(host);
        let mut item = row()
            .key(format!("environment-{id}"))
            .role("button")
            .label(host.name().to_string())
            .focusable(true)
            .gap(6.)
            .px(10.)
            .center_y()
            .w_full()
            .h(54.)
            .radius(8.)
            .fill(if selected { t.tint } else { Color::TRANSPARENT })
            .hover_fill(t.hover)
            .disabled(s.connections.request.is_some())
            .on_press(move |s: &mut State| {
                s.connections.error = None;
                s.connections.page = Page::Manage(id.clone());
            })
            .child(status(s, host, t).grow(1.).shrink());
        if let Some(badge) = super::server_update::badge(s, t, host) {
            item = item.child(badge);
        }
        if host.pinned {
            item = item.child(label("Pinned", 11.5, 490., t.muted));
        }
        if selected {
            item = item.child(icon(&ic::CHECK, 16.).color(t.accent));
        }
        list = list.child(item.child(icon(&ic::CHEVRON_RIGHT, 14.).color(t.muted)));
    }
    list.child(t.separator()).child(
        t.chip("pair-environment", "Add environment", &ic::PLUS)
            .disabled(s.connections.request.is_some())
            .on_press(|s: &mut State, tx: &mut Tx| s.pair_form(Method::Link, tx)),
    )
}

fn pairing(s: &State, t: Theme, mut list: El) -> El {
    let c = &s.connections;
    let mut selector = row().w_full().gap(5.);
    for (method, title) in [
        (Method::Link, "Pairing link"),
        (Method::Code, "Address and code"),
        (Method::Ssh, "SSH"),
    ] {
        selector = selector.child(
            t.button(format!("pair-mode-{method:?}"), title)
                .fill(if c.method == method {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .disabled(c.request.is_some())
                .on_press(move |s: &mut State, tx: &mut Tx| s.pair_form(method, tx)),
        );
    }
    list = list.gap(10.).child(back(s, t)).child(selector);
    if c.method == Method::Ssh {
        return ssh(s, t, list);
    }
    list = list.child(
        label(
            if c.expected.is_some(){"Enter a pairing code from the linked machine. Armada will verify its identity before using the code."}else{"Use a link or code from the T3 server you want to control."},
            13.,
            450.,
            t.muted,
        )
        .w_full()
        .wrap(),
    );
    if c.method == Method::Code {
        list = list.child(
            text_input(&c.host, TextStyle::new(14., 450.))
                .key("pair-host")
                .single_line()
                .w_full()
                .h(40.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .label("Server address")
                .placeholder("Server address", t.muted)
                .on_edit(|s: &mut State| &mut s.connections.host)
                .on_submit(|_: &mut State, tx: &mut Tx| tx.focus("pair-secret", false)),
        );
    }
    let title = if c.method == Method::Code {
        "Pairing code"
    } else {
        "One-time pairing link"
    };
    list.child(
        text_input(&c.secret, TextStyle::new(14., 450.))
            .key("pair-secret")
            .single_line()
            .secure()
            .w_full()
            .h(40.)
            .px(10.)
            .radius(8.)
            .border(1., t.line)
            .color(t.ink)
            .fill(t.bg)
            .label(title)
            .placeholder(title, t.muted)
            .on_edit(|s: &mut State| &mut s.connections.secret)
            .on_submit(|s: &mut State, _: &mut Tx| s.pair()),
    )
    .child(
        row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(icon(&ic::LOCK, 14.).color(t.muted))
            .child(
                label("The code is used once.", 12., 460., t.muted)
                    .grow(1.)
                    .shrink(),
            )
            .child(
                t.primary(
                    "submit-pair",
                    if c.request.is_some() {
                        "Pairing…"
                    } else {
                        "Pair environment"
                    },
                )
                .disabled(
                    c.request.is_some()
                        || c.secret.text.trim().is_empty()
                        || (c.method == Method::Code && c.host.text.trim().is_empty()),
                )
                .on_press(State::pair),
            ),
    )
}

fn ssh(s: &State, t: Theme, mut list: El) -> El {
    let c = &s.connections;
    let input = c.host.text.trim().to_lowercase();
    let busy = c.request.is_some();
    list = list
        .child(
            label(
                "Armada starts or reuses a T3 server on the host and connects over SSH.",
                13.,
                450.,
                t.muted,
            )
            .w_full()
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(
                    text_input(&c.host, TextStyle::new(14., 450.))
                        .key("pair-host")
                        .single_line()
                        .grow(1.)
                        .shrink()
                        .h(40.)
                        .px(10.)
                        .radius(8.)
                        .border(1., t.line)
                        .fill(t.bg)
                        .color(t.ink)
                        .label("SSH host or alias")
                        .placeholder("Alias or user@host:port", t.muted)
                        .on_edit(|s: &mut State| &mut s.connections.host)
                        .on_submit(|s: &mut State, _: &mut Tx| s.pair()),
                )
                .child(
                    t.primary(
                        "connect-ssh",
                        if busy && !input.is_empty() {
                            "Connecting…"
                        } else {
                            "Connect"
                        },
                    )
                    .disabled(busy || input.is_empty())
                    .on_press(State::pair),
                ),
        );
    let mut hosts = col().w_full().gap(3.).key("ssh-hosts");
    let mut found = false;
    for host in c
        .discovered
        .iter()
        .filter(|host| {
            host.alias.to_lowercase().contains(&input)
                || host.hostname.to_lowercase().contains(&input)
        })
        .take(30)
    {
        let alias = host.alias.clone();
        let source = if host.source == "ssh-config" {
            "SSH config"
        } else {
            "Known host"
        };
        found = true;
        hosts = hosts.child(
            row()
                .key(format!("ssh-host-{alias}"))
                .w_full()
                .h(40.)
                .px(9.)
                .gap(9.)
                .center_y()
                .radius(7.)
                .hover_fill(t.hover)
                .role("button")
                .focusable(true)
                .label(alias.clone())
                .fill(if alias == c.host.text {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .child(label(&alias, 13.5, 520., t.ink).truncate().shrink())
                .child(spacer())
                .child(label(source, 12., 450., t.muted))
                .child(icon(&ic::CHEVRON_RIGHT, 15.).color(t.muted))
                .disabled(busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.connections.host = TextEdit::new(&alias);
                    s.connections.error = None;
                    tx.focus("pair-host", false);
                }),
        );
    }
    if found {
        list.child(t.separator().key("ssh-divider")).child(hosts)
    } else {
        list
    }
}

pub(super) fn login(s: &State, t: Theme, list: El) -> El {
    let c = &s.connections;
    let Some(prompt) = &c.login else { return list };
    let host = prompt.username.as_ref().map_or_else(
        || prompt.destination.clone(),
        |user| format!("{user}@{}", prompt.destination),
    );
    let title = if prompt.attempt > 1 {
        "Try another password or verification code"
    } else {
        "Password or verification code"
    };
    list.key(format!("login-{}", prompt.id))
        .gap(12.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(7.)
                .child(icon(&ic::LOCK, 16.).color(t.muted))
                .child(label(host, 14., 550., t.ink).wrap().shrink()),
        )
        .child(
            text_input(&c.password, TextStyle::new(14., 450.))
                .key("ssh-password")
                .single_line()
                .secure()
                .w_full()
                .h(40.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .fill(t.bg)
                .color(t.ink)
                .label(title)
                .placeholder(title, t.muted)
                .on_edit(|s: &mut State| &mut s.connections.password)
                .on_submit(|s: &mut State, _: &mut Tx| s.answer_ssh(true)),
        )
        .child(
            row()
                .w_full()
                .gap(7.)
                .center_y()
                .child(spacer())
                .child(
                    t.button("cancel-ssh", "Cancel")
                        .on_press(|s: &mut State| s.answer_ssh(false)),
                )
                .child(
                    t.primary("answer-ssh", "Continue")
                        .disabled(c.password.text.is_empty())
                        .on_press(|s: &mut State| s.answer_ssh(true)),
                ),
        )
}

fn manage(s: &State, t: Theme, mut list: El, host: &Environment) -> El {
    let c = &s.connections;
    let active = s.selected_environment(host);
    let status_info = c.statuses.get(&host.id);
    list = list
        .gap(10.)
        .child(back(s, t))
        .child(status(s, host, t).padding(9.).radius(8.).fill(t.side));
    if let Some(detail) = status_info.and_then(|info| info.detail.as_deref()) {
        list = list.child(
            label(detail, 13., 470., t.warning)
                .key("connection-detail")
                .w_full()
                .wrap(),
        );
    }
    if matches!(c.page, Page::Manage(_))
        && let Some(section) = super::server_update::section(s, t, host)
    {
        list = list.child(section);
    }
    if matches!(c.page, Page::Forget(_)) {
        return list.child(label("Forget this connection on this device? You’ll need a new pairing code to reconnect. Files and threads on the server stay in place.",13.,450.,t.ink).w_full().wrap())
            .child(command(s,t,"forget-confirm","Forget connection",json!({"type":"forget","environmentId":host.id})));
    }
    if active {
        list = list.child(
            row()
                .center_y()
                .w_full()
                .child(label("Current environment", 13., 510., t.accent))
                .child(spacer())
                .child(
                    t.button("connection-devices", "Device access")
                        .on_press(State::show_devices),
                ),
        );
        if s.workspace.peer_support {
            list = list.child(
                t.button("manage-peers", "Linked machines")
                    .on_press(State::show_peers),
            );
        }
    } else if host.enabled {
        let id = host.id.clone();
        list = list.child(
            t.primary("switch-environment", "Switch to this environment")
                .disabled(c.request.is_some())
                .on_press(move |s: &mut State| {
                    s.connection_command(json!({"type":"switch","environmentId":id}))
                }),
        );
    }
    if host.enabled && status_info.is_none_or(|st| st.phase != "connected") {
        list = list.child(command(
            s,
            t,
            "retry-connection",
            "Retry connection",
            json!({"type":"retry","environmentId":host.id}),
        ));
    }
    if !host.primary {
        let mut actions = row()
            .key("environment-actions")
            .w_full()
            .center_y()
            .gap(5.)
            .child(command(
                s,
                t,
                "pin-environment",
                if host.pinned { "Unpin" } else { "Pin" },
                json!({"type":"pin","environmentId":host.id,"enabled":!host.pinned}),
            ));
        if !active {
            let id = host.id.clone();
            actions = actions
                .child(command(
                    s,
                    t,
                    "enable-environment",
                    if host.enabled {
                        "Disconnect"
                    } else {
                        "Reconnect"
                    },
                    json!({"type":"enable","environmentId":host.id,"enabled":!host.enabled}),
                ))
                .child(spacer())
                .child(
                    t.button("forget-environment", "Forget…")
                        .disabled(c.request.is_some())
                        .on_press(move |s: &mut State| {
                            s.connections.page = Page::Forget(id.clone());
                            s.connections.error = None;
                        }),
                );
        }
        list = list.child(t.separator()).child(actions);
    }
    list
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let c = &s.connections;
    list = match &c.page {
        Page::List => listing(s, t, list.key("connections-list")),
        Page::Pair => pairing(s, t, list.key(format!("pair-{:?}", c.method))),
        Page::Manage(id) | Page::Forget(id) => {
            if let Some(host) = c.find(id) {
                manage(
                    s,
                    t,
                    list.key(if matches!(c.page, Page::Forget(_)) {
                        "forget-environment"
                    } else {
                        "manage-environment"
                    }),
                    host,
                )
            } else {
                listing(s, t, list)
            }
        }
    };
    if c.temporary {
        list = list.child(
            label(
                "Secure storage is unavailable. Connection changes last until you quit.",
                13.,
                470.,
                t.warning,
            )
            .key("storage-unavailable")
            .w_full()
            .wrap()
            .padding(7.),
        );
    }
    if let Some(error) = &c.error {
        list = list.child(
            label(error, 13., 470., t.error)
                .key("connection-error")
                .w_full()
                .wrap()
                .padding(7.),
        );
    }
    list
}
