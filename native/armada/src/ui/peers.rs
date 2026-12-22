use super::*;
use crate::peers::{Destination, Link, Page, Peers, Snapshot};
use crate::protocol::Item;

pub(super) const ACCESS: [(&str, &str, &str); 5] = [
    (
        "read-only",
        "Read only",
        "Read projects and threads. Cannot start work or make changes.",
    ),
    (
        "approval-required",
        "Ask for approval",
        "Ask before commands and file changes.",
    ),
    (
        "auto-accept-edits",
        "Accept edits",
        "Approve edits automatically and ask before other actions.",
    ),
    (
        "auto",
        "Auto",
        "Supported providers approve routine actions. Others still ask.",
    ),
    (
        "full-access",
        "Full access",
        "Allow commands and edits without prompts.",
    ),
];

fn access(id: &str) -> (&'static str, &'static str) {
    ACCESS
        .iter()
        .find(|(key, _, _)| *key == id)
        .map(|(_, title, text)| (*title, *text))
        .unwrap_or(("Unknown access", ""))
}

pub(super) fn title(s: &State) -> &'static str {
    match s.peers.page {
        Page::List => "Linked machines",
        Page::Choose => "Choose a machine",
        Page::Access => "Choose access",
        Page::Confirm => "Review link",
        Page::Remove(_) => "Unlink machine?",
    }
}

fn hint(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 450., t.muted).w_full().wrap()
}

fn heading(t: Theme, text: impl Into<String>) -> El {
    label(text, 14., 590., t.ink).w_full().wrap()
}

pub(super) fn card(s: &State, t: Theme, item: &Item, mut block: El) -> El {
    block = block
        .padding(14.)
        .radius(11.)
        .border(1., t.line)
        .child(heading(
            t,
            item.detail
                .as_ref()
                .filter(|v| !v.is_empty())
                .map(|d| format!("Link machine · {d}"))
                .unwrap_or_else(|| "Link a machine".into()),
        ));
    if !item.text.is_empty() {
        block = block.child(hint(t, &item.text));
    }
    if item.link_request.is_none() {
        return block.child(label(&item.status, 13., 550., t.accent).w_full().wrap());
    }
    let allowed = s.workspace.peer_support && s.workspace.peer_answer && s.live;
    let id = item.id.clone();
    block.child(
        row()
            .w_full()
            .center_y()
            .gap(10.)
            .child(
                label(
                    if allowed {
                        "Waiting for your decision"
                    } else {
                        "Needs permission to manage access"
                    },
                    12.5,
                    490.,
                    t.muted,
                )
                .grow(1.)
                .shrink()
                .wrap(),
            )
            .child(
                t.primary(format!("review-peer-{id}"), "Review request")
                    .disabled(!allowed)
                    .on_press(move |s: &mut State| s.start_peers(Some(id.clone()))),
            ),
    )
}

fn info(t: Theme, link: &Link) -> El {
    let ok = link.status == "reachable";
    let status = match link.status.as_str() {
        "reachable" => "Connected",
        "unreachable" => "Offline",
        "expired" => "Expired",
        _ => "Needs attention",
    };
    let mut block = col()
        .w_full()
        .gap(4.)
        .padding(10.)
        .radius(9.)
        .fill(t.side)
        .child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(dot(if ok { t.ok } else { t.warning }))
                .child(label(&link.name, 14., 600., t.ink).grow(1.).shrink().wrap())
                .child(label(status, 12.5, 500., t.muted)),
        )
        .child(hint(
            t,
            format!(
                "{} · Expires {}",
                access(&link.access).0,
                link.expires.get(..10).unwrap_or(&link.expires)
            ),
        ));
    for origin in &link.origins {
        block = block.child(hint(t, origin).selectable(true));
    }
    if let Some(detail) = &link.detail {
        block = block.child(hint(t, detail));
    }
    block
}

fn source(s: &State) -> &str {
    if s.local() {
        "this computer"
    } else {
        s.environment_name()
    }
}

fn listing(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    list = list.child(hint(
        t,
        format!("Agents on {} can use the machines linked here.", source(s)),
    ));
    let mut buttons = row()
        .w_full()
        .center_y()
        .gap(6.)
        .child(
            t.button("refresh-peers", "Refresh")
                .on_press(|s: &mut State| s.peer_action(json!({"type":"refresh"}))),
        )
        .child(spacer());
    if data.writable {
        buttons = buttons.child(
            t.primary("create-peer", "Link a machine")
                .on_press(|s: &mut State| s.peers.go(Page::Choose)),
        );
    }
    list = list.child(buttons);
    if data.links.is_empty() {
        return list.child(hint(t, "No machines linked yet."));
    }
    for link in &data.links {
        let id = link.id.clone();
        let mut item = info(t, link).key(format!("peer-{id}"));
        if data.remove {
            item = item.child(
                row().w_full().child(spacer()).child(
                    t.button(format!("unlink-{id}"), "Unlink…")
                        .on_press(move |s: &mut State| s.peers.go(Page::Remove(id.clone()))),
                ),
            );
        }
        list = list.child(item);
    }
    list
}

fn back(page: Page, t: Theme) -> El {
    t.button("back-peer", "Back")
        .on_press(move |s: &mut State| s.peers.go(page.clone()))
}

fn choices(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let env = source(s);
    list = list.child(hint(
        t,
        format!("Linking gives every agent on {env} access to the machine you choose."),
    ));
    if data.targets.is_empty() {
        list = list.child(hint(t, "The requested address is invalid."));
    }
    for target in &data.targets {
        let id = target.id.clone();
        let title = if let Some(grant) = &target.access {
            format!("{} · Linked · {}", target.name, access(grant).0)
        } else if target.initial && data.targets.len() > 1 {
            format!("{} · Suggested", target.name)
        } else {
            target.name.clone()
        };
        list = list.child(
            super::panels::line(t, format!("choose-peer-{id}"), title, false)
                .disabled(!data.writable)
                .on_press(move |s: &mut State| s.peers.select(&id)),
        );
        if let Some(origin) = target.origins.first() {
            list = list.child(hint(t, origin).px(10.));
        }
    }
    if !data.writable {
        list = list.child(hint(t, "This connection cannot manage linked machines."));
    }
    list.child(t.separator()).child(if s.peers.card.is_some() {
        t.button("decline-link", "Decline request")
            .disabled(!data.writable)
            .on_press(|s: &mut State| s.peer_action(json!({"type":"decline"})))
    } else {
        back(Page::List, t)
    })
}

fn permissions(p: &Peers, t: Theme, target: &Destination, mut list: El) -> El {
    let needs = target.preset.is_none() && target.origins.is_empty();
    list = list.child(heading(t, &target.name));
    if needs {
        list = list.child(
            text_input(&p.address, TextStyle::new(14., 450.))
                .key("peer-address")
                .label("Server address")
                .single_line()
                .w_full()
                .h(40.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .placeholder("https://machine.example", t.muted)
                .on_edit(|s: &mut State| &mut s.peers.address)
                .on_submit(State::review_peer),
        );
    }
    for (id, title, _) in ACCESS {
        list = list.child(
            super::panels::line(t, id, title, p.access == id)
                .on_press(move |s: &mut State| s.peers.access = id.into()),
        );
    }
    list.child(hint(t, access(&p.access).1)).child(
        row()
            .w_full()
            .center_y()
            .child(back(Page::Choose, t))
            .child(spacer())
            .child(
                t.primary("review-peer", "Review link")
                    .disabled(needs && p.address.text.trim().is_empty())
                    .on_press(State::review_peer),
            ),
    )
}

fn review(s: &State, t: Theme, target: &Destination, mut list: El) -> El {
    let p = &s.peers;
    let existing = p.existing();
    let (level, detail) = access(existing.unwrap_or(&p.access));
    list = list.child(heading(
        t,
        format!(
            "{} → {}",
            s.environment_name(),
            p.origin.as_ref().unwrap_or(&target.name)
        ),
    ));
    for origin in &target.origins {
        list = list.child(hint(t, origin).selectable(true));
    }
    list = list
        .child(hint(t, format!("All agents on {} · {level}", source(s))))
        .child(hint(t, detail))
        .child(t.separator());
    if existing.is_some() {
        list = list.child(hint(
            t,
            "Use the existing link with its current permissions.",
        ));
    } else if p.manual() {
        let instructions = "Enter a one-time code from Device access on the machine shown above.";
        list = list.child(hint(t, instructions)).child(
            text_input(&p.code, TextStyle::new(14., 450.))
                .key("peer-code")
                .secure()
                .single_line()
                .w_full()
                .h(40.)
                .px(10.)
                .radius(8.)
                .border(1., t.line)
                .color(t.ink)
                .fill(t.bg)
                .label("Pairing code")
                .placeholder("One-time pairing code", t.muted)
                .on_edit(|s: &mut State| &mut s.peers.code)
                .on_submit(|s: &mut State, _: &mut Tx| s.submit_peer()),
        );
    } else {
        list = list
            .child(hint(
                t,
                "When you link, Armada will create a one-time code using your saved connection.",
            ))
            .child(t.button("manual-peer", "Enter a code instead").on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.peers.paste = true;
                    tx.focus("peer-code", false);
                },
            ));
    }
    list.child(
        row()
            .w_full()
            .center_y()
            .child(back(
                if existing.is_some() {
                    Page::Choose
                } else {
                    Page::Access
                },
                t,
            ))
            .child(spacer())
            .child(
                t.primary(
                    "link-peer",
                    if existing.is_some() {
                        "Use existing link"
                    } else {
                        "Link machine"
                    },
                )
                .disabled(existing.is_none() && p.manual() && p.code.text.trim().is_empty())
                .on_press(State::submit_peer),
            ),
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let p = &s.peers;
    list = list.gap(9.).padding(5.);
    if let Some(message) = &p.error {
        list = list.child(label(message, 13., 500., t.error).w_full().wrap());
    }
    if let Some(notice) = &p.notice {
        list = list.child(hint(t, notice));
    }
    if p.pending.is_some() {
        return list.child(hint(t, "Updating…"));
    }
    let Some(data) = &p.data else {
        return if p.error.is_none() {
            list.child(hint(t, "Loading linked machines…"))
        } else {
            list.child(
                t.button("retry-peers", "Retry")
                    .on_press(|s: &mut State| s.start_peers(s.peers.card.clone())),
            )
        };
    };
    match &p.page {
        Page::List => listing(s, t, data, list),
        Page::Choose => choices(s, t, data, list),
        Page::Access | Page::Confirm => {
            let Some(target) = &p.target else { return list };
            if p.page == Page::Confirm {
                review(s, t, target, list)
            } else {
                permissions(p, t, target, list)
            }
        }
        Page::Remove(id) => {
            let Some(link) = data.links.iter().find(|l| l.id == *id) else {
                return list;
            };
            let id = id.clone();
            let warning = format!(
                "Agents on {} will lose this link. If the machine is offline, revoke its session there too.",
                source(s)
            );
            list.child(info(t, link)).child(hint(t, warning)).child(
                row()
                    .w_full()
                    .center_y()
                    .child(back(Page::List, t))
                    .child(spacer())
                    .child(
                        t.primary("remove-peer", "Unlink")
                            .disabled(!data.remove)
                            .on_press(move |s: &mut State| {
                                s.peer_action(json!({"type":"unlink","environmentId":id}))
                            }),
                    ),
            )
        }
    }
}
