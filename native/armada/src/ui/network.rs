use super::*;
use crate::network::{Change, Config};

fn message(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn toggle(t: Theme, key: &'static str, title: &str, on: bool, change: Change, denied: bool) -> El {
    row()
        .w_full()
        .center_y()
        .gap(8.)
        .child(dot(if on { t.ok } else { t.muted }))
        .child(label(title, 14., 560., t.ink))
        .child(spacer())
        .child(
            t.button(key, if on { "Turn off" } else { "Set up" })
                .border(1., t.line)
                .opacity(if !on && denied { 0.5 } else { 1. })
                .disabled(!on && denied)
                .on_press(move |s: &mut State| s.network.confirm(Some(change))),
        )
}

fn confirm(s: &State, t: Theme, mut list: El, change: Change) -> El {
    let (title, detail) = match change {
        Change::Lan(true) => (
            "Allow network access?",
            "The local server will listen on all IPv4 interfaces. Only enable this on a trusted network. LAN traffic uses HTTP. Other devices still need to pair.",
        ),
        Change::Lan(false) => (
            "Turn off network access?",
            "The server will listen only on this computer. This leaves any separate Tailscale Serve or relay connection unchanged.",
        ),
        Change::Serve(true) => (
            "Set up Tailscale Serve?",
            "Tailscale will serve Armada over HTTPS to your tailnet. Sign in to Tailscale and enable HTTPS first. Other devices still need to pair.",
        ),
        Change::Serve(false) => (
            "Turn off Tailscale Serve?",
            "Armada will stop serving this address over Tailscale HTTPS. This leaves your LAN and relay settings unchanged.",
        ),
    };
    list = list
        .child(label(title, 16., 610., t.ink))
        .child(message(t, detail));
    if change == Change::Serve(true) {
        list = list.child(label("HTTPS port", 13., 550., t.ink)).child(
            text_input(&s.network.port, TextStyle::new(14., 450.))
                .key("https-port")
                .single_line()
                .w_full()
                .h(38.)
                .px(10.)
                .radius(7.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .label("HTTPS port")
                .on_edit(|s: &mut State| &mut s.network.port),
        );
        if s.network.port().is_none() {
            list = list.child(message(t, "Use a port from 1 to 65535.").key("port-warning"));
        }
    }
    list = list.child(t.separator()).child(message(
        t,
        "Applying this change restarts Armada and its local server. Other clients will disconnect until the server returns.",
    ));
    let runs = s
        .workspace
        .threads
        .iter()
        .filter(|thread| thread.active_run_id.is_some())
        .count();
    let processes = s
        .terminal
        .tabs
        .iter()
        .filter(|tab| tab.has_running_subprocess)
        .count();
    if runs + processes > 0 {
        list = list.child(label(
            format!("Restarting may interrupt active work ({runs} agent runs, {processes} terminal processes)."),
            13., 500., t.warning,
        ).key("running-work").w_full().wrap());
    }
    let saving = s.network.saving.is_some();
    let blocker = s.restart_blocker().filter(|_| !saving);
    let disabled =
        saving || blocker.is_some() || change == Change::Serve(true) && s.network.port().is_none();
    if let Some(reason) = blocker {
        list = list.child(
            label(reason, 13., 500., t.warning)
                .key("restart-blocker")
                .w_full()
                .wrap(),
        );
    }
    list.child(
        row()
            .w_full()
            .center_y()
            .gap(7.)
            .child(spacer())
            .child(
                t.button("cancel-network", "Cancel")
                    .disabled(saving)
                    .on_press(|s: &mut State| s.network.confirm(None)),
            )
            .child(
                t.primary(
                    "apply-network",
                    if saving {
                        "Applying…"
                    } else {
                        "Apply and restart"
                    },
                )
                .opacity(if disabled { 0.5 } else { 1. })
                .disabled(disabled)
                .on_press(State::apply_network),
            ),
    )
}

fn addresses(t: Theme, info: &Config, mut list: El) -> El {
    list = list.child(t.separator()).child(
        row()
            .w_full()
            .center_y()
            .child(label("Server addresses", 13., 590., t.ink))
            .child(spacer())
            .child(
                t.button("refresh-network", "Refresh")
                    .on_press(State::show_network),
            ),
    );
    for (index, entry) in info.addresses.iter().enumerate() {
        let address = entry.origin.clone();
        let available = entry.status != "unavailable";
        let mut line = row()
            .center_y()
            .key(format!("address-line-{index}"))
            .gap(8.)
            .w_full()
            .px(9.)
            .py(7.)
            .radius(8.)
            .fill(t.side)
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .gap(2.)
                    .child(label(&entry.label, 13., 540., t.ink).w_full().truncate())
                    .child(label(&entry.origin, 12.5, 460., t.muted).w_full().wrap()),
            )
            .child(
                t.button(format!("address-{index}"), "Copy")
                    .border(1., t.line)
                    .opacity(if available { 1. } else { 0.5 })
                    .disabled(!available)
                    .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(address.clone())),
            );
        if let Some(detail) = &entry.detail {
            line = line.help(detail.clone());
        }
        list = list.child(line);
        if !available {
            list = list.child(message(t, entry.detail.as_deref().unwrap_or("Unavailable")));
        }
    }
    list.child(
        t.primary("network-pair", "Manage device access")
            .on_press(State::show_devices),
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    list = list
        .key(if s.network.config.is_some() {
            "network-panel"
        } else {
            "network-loading"
        })
        .gap(10.);
    if let Some(error) = &s.network.error {
        list = list.child(
            label(error, 13., 470., t.error)
                .key("network-error")
                .w_full()
                .wrap(),
        );
    }
    let Some(info) = &s.network.config else {
        return if s.network.error.is_some() {
            list.child(
                t.button("reload-network", "Retry")
                    .on_press(State::show_network),
            )
        } else {
            list.child(message(t, "Reading server addresses…"))
        };
    };
    if let Some(change) = s.network.change {
        return confirm(s, t, list, change);
    }
    if let Some(reason) = &info.denial {
        list = list.child(message(t, reason));
    }
    let denied = info.denial.is_some();
    list = list
        .child(toggle(
            t,
            "lan",
            "Local network",
            info.lan(),
            Change::Lan(!info.lan()),
            denied,
        ))
        .child(message(
            t,
            if info.lan() {
                "Paired devices can use this server over the local network."
            } else {
                "The local server listens on this computer only."
            },
        ))
        .child(t.separator())
        .child(toggle(
            t,
            "serve",
            "Tailscale Serve",
            info.serve,
            Change::Serve(!info.serve),
            denied,
        ));
    if info.serve {
        list = list.child(
            row()
                .w_full()
                .center_y()
                .child(label(
                    format!("HTTPS port {}", info.port),
                    13.,
                    460.,
                    t.muted,
                ))
                .child(spacer())
                .child(
                    t.button("edit-serve", "Edit or retry")
                        .disabled(denied)
                        .on_press(|s: &mut State| s.network.confirm(Some(Change::Serve(true)))),
                ),
        );
    } else {
        list = list.child(message(
            t,
            "Use HTTPS on your tailnet without opening the local network listener.",
        ));
    }
    addresses(t, info, list)
}
