use super::*;
use crate::library::{RelAction, Relation};
use rune_kit::{Markdown, MarkdownStyle};

pub(super) static LINKS: Icon = Icon {
    name: "related-conversations",
    view: 24.,
    body: r#"<path d="M5 4h14v10H9l-4 3zM10 17h5l4 3v-3h2V9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn title(row: &Relation) -> &'static str {
    match row.kind.as_str() {
        "parent" => "Parent",
        "sideChat" => "Side chat",
        "fork" => "Fork",
        "subagent" => "Subagent",
        _ => "Context transfer",
    }
}

fn header(s: &State, t: Theme) -> El {
    let links = &s.library.links;
    let mut bar = row()
        .w_full()
        .h(53.)
        .gap(5.)
        .px(9.)
        .center_y()
        .window_drag();
    let mut name = "Related conversations";
    if let Some(read) = &links.peer {
        name = read
            .display
            .as_ref()
            .and_then(|d| d.title.as_deref())
            .unwrap_or("Linked conversation");
    } else if links.current.is_some() {
        bar = bar.child(
            t.tool(
                "relations-back",
                "Show all related threads",
                &ic::CHEVRON_LEFT,
            )
            .disabled(links.pending.is_some())
            .on_press(|s: &mut State| {
                s.related_back();
            }),
        );
        if let Some(active) = links.link() {
            name = &active.title;
        }
    }
    bar.child(label(name, 13.5, 620., t.ink).grow(1.).shrink().truncate())
        .child(
            t.tool("expand-links", "Resize related threads", &ic::FIT)
                .on_press(|s: &mut State| s.tools.maximized = !s.tools.maximized),
        )
        .child(
            t.tool("hide-links", "Hide related threads", &ic::CLOSE)
                .on_press(State::hide_tools),
        )
}

fn hint(t: Theme, copy: &str) -> El {
    label(copy, 13., 460., t.muted).w_full().wrap().padding(10.)
}

fn listing(s: &State, t: Theme) -> El {
    let links = &s.library.links;
    let mut list = col().w_full().gap(5.).padding(10.);
    if s.workspace.operate
        && s.thread()
            .is_some_and(|r| !r.archived && r.listed != Some(false))
    {
        list = list.child(
            t.chip("new-related", "New side chat", &ic::PLUS)
                .on_press(|s: &mut State| s.thread_action("sideChat")),
        );
    }
    if links.loading && links.rows.is_empty() {
        list = list.child(hint(t, "Loading conversations…"));
    } else if links.rows.is_empty() {
        list = list.child(hint(
            t,
            "Side chats, forks and subagent conversations appear here.",
        ));
    }
    for link in &links.rows {
        let id = link.thread_id.clone();
        let status = if link.archived {
            "archived"
        } else {
            link.status.as_deref().unwrap_or("idle")
        };
        let tone = match status {
            "running" | "starting" => t.ok,
            "failed" | "error" => t.error,
            "waiting" => t.warning,
            _ => t.muted,
        };
        let mut tile = col()
            .key(format!("relation-{id}"))
            .role("button")
            .label(&link.title)
            .focusable(true)
            .w_full()
            .gap(6.)
            .padding(11.)
            .radius(10.)
            .fill(t.surface)
            .border(1., t.line)
            .hover_fill(t.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| s.preview_related(id.clone(), tx))
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(6.)
                    .child(label(title(link), 12., 580., t.accent))
                    .child(spacer())
                    .child(dot(tone))
                    .child(label(status, 12., 470., tone)),
            )
            .child(
                label(&link.title, 14., 560., t.ink)
                    .w_full()
                    .wrap()
                    .max_lines(3),
            );
        if let Some(model) = &link.model {
            tile = tile.child(label(model, 12., 440., t.muted).w_full().truncate());
        }
        list = list.child(tile);
    }
    scroll("related-list").child(list)
}

fn actions(s: &State, t: Theme, link: &Relation) -> El {
    let pane = &s.library.links;
    let mut group = col().w_full().gap(6.).padding(10.);
    let busy = pane.pending.is_some();
    if let Some(confirm) = &pane.confirm {
        let (message, action) = match confirm {
            RelAction::Merge(_) => (
                "The parent will use this thread’s context for its next message. This leaves files and Git branches untouched.",
                "Merge context",
            ),
            RelAction::Stop(_) => (
                "Stop this subagent’s current work? Completed steps stay in its conversation.",
                "Stop subagent",
            ),
        };
        return group.key("relation-confirm").child(hint(t, message)).child(
            row()
                .w_full()
                .gap(6.)
                .center_y()
                .child(spacer())
                .child(
                    t.button("cancel-related", "Cancel")
                        .disabled(busy)
                        .on_press(|s: &mut State| s.library.links.confirm = None),
                )
                .child(
                    t.primary("confirm-related", if busy { "Working…" } else { action })
                        .disabled(busy || !s.workspace.operate || !s.live)
                        .on_press(State::act_on_link),
                ),
        );
    }
    let mut controls = row()
        .w_full()
        .gap(5.)
        .center_y()
        .child(
            t.primary("open-linked", "Open")
                .on_press(|s: &mut State, tx: &mut Tx| s.open_linked(false, tx)),
        )
        .child(
            t.button("swap-threads", "Swap sides")
                .on_press(|s: &mut State, tx: &mut Tx| s.open_linked(true, tx)),
        )
        .child(spacer());
    if s.workspace.operate {
        if let Some(agent) = link.stop.clone() {
            controls = controls.child(t.button("stop-child", "Stop").on_press(
                move |s: &mut State| s.library.links.choose(RelAction::Stop(agent.clone())),
            ));
        }
        if let Some(run) = link.merge_run.clone() {
            controls = controls.child(t.button("merge-back", "Merge back").on_press(
                move |s: &mut State| s.library.links.choose(RelAction::Merge(run.clone())),
            ));
        } else if link.source && !link.archived {
            group = group.child(hint(
                t,
                "Merge back is available after a reply finishes here and the parent is idle.",
            ));
        }
    }
    group
        .key("relation-actions")
        .child(controls.key("relation-buttons"))
}

fn preview(s: &State, t: Theme, link: Option<&Relation>) -> El {
    let d = &s.library.links.details;
    let mut content = col().w_full().padding(15.).gap(14.);
    let peer = s.library.links.peer.as_ref();
    if let Some(read) = peer
        && let Some(button) = super::linked::history(t, read)
    {
        content = content.child(button);
    }
    let mut shown = false;
    for item in &d.items {
        let (heading, shade) = match item.kind.as_str() {
            "user_message" => ("You", t.ink),
            "assistant_message" => ("Assistant", t.accent),
            "proposed_plan" => ("Proposed plan", t.accent),
            "error" => ("Error", t.error),
            "notification" => ("Update", t.muted),
            _ => {
                if let Some(read) = peer {
                    content = content.child(super::linked::work(t, read, item));
                    shown = true;
                }
                continue;
            }
        };
        shown = true;
        let mut block = col()
            .w_full()
            .gap(5.)
            .key(format!("relation-item-{}", item.id))
            .child(label(heading, 12., 590., shade));
        if !item.text.is_empty() {
            if matches!(item.kind.as_str(), "assistant_message" | "proposed_plan") {
                block = block.child(
                    Markdown::new(&item.text)
                        .key(format!("relation-text-{}", item.id))
                        .selectable(true)
                        .wrap_anywhere(true)
                        .render(&MarkdownStyle::neutral(t.dark)),
                );
            } else {
                block = block.child(
                    label(&item.text, 13.5, 450., t.ink)
                        .w_full()
                        .wrap()
                        .selectable(true),
                );
            }
        }
        for file in &item.attachments {
            block = block.child(label(&file.name, 12., 470., t.muted).w_full().truncate());
        }
        content = content.child(block);
    }
    if !shown {
        content = content.child(hint(
            t,
            if d.loading {
                "Loading messages…"
            } else {
                if peer.is_some() {
                    "This linked conversation has no messages to show."
                } else {
                    "No recent messages. Open this conversation to see its full history."
                }
            },
        ));
    }
    col()
        .w_full()
        .grow(1.)
        .shrink()
        .child(if let Some(read) = peer {
            super::linked::actions(s, t, read)
        } else if let Some(row) = link {
            actions(s, t, row)
        } else {
            el()
        })
        .child(t.separator())
        .child(
            col()
                .key("related-reader")
                .w_full()
                .grow(1.)
                .shrink()
                .scroll(ScrollSpec { stick_bottom: true })
                .child(content),
        )
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let pane = &s.library.links;
    let mut body = col()
        .key("relations-pane")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(header(s, t))
        .child(t.separator());
    if let Some(error) = pane.failure.as_ref().or(pane.error.as_ref()) {
        body = body.child(
            label(error, 13., 480., t.error)
                .key("relation-error")
                .padding(10.)
                .w_full()
                .wrap(),
        );
    }
    body.child(if pane.peer.is_some() || pane.link().is_some() {
        preview(s, t, pane.link()).key("relation-preview")
    } else {
        listing(s, t).key("relation-list-pane")
    })
}
