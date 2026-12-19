mod listing;
mod reader;
use super::*;
use crate::forge::{Kind, Summary, Tab};
use crate::review::Page;

pub(super) static PULLS: Icon = Icon {
    name: "pull-requests",
    view: 24.,
    body: r#"<path d="M5 8v8M18 16V9a4 4 0 0 0-4-4h-3m3-3-3 3 3 3M8 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub(super) static ISSUES: Icon = Icon {
    name: "issues",
    view: 24.,
    body: r#"<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="1.8"/><circle cx="12" cy="12" r="2.5" fill="currentColor"/>"#,
};

fn title(value: &str) -> String {
    let text = value.replace(['-', '_'], " ");
    let mut chars = text.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().chain(chars).collect(),
    }
}
fn date(value: &str) -> &str {
    value.get(..10).unwrap_or(value)
}
fn tone(t: Theme, status: &str) -> Color {
    match status {
        "passing" | "success" | "approved" | "open" | "Open" => t.ok,
        "failed" | "failure" | "failing" | "conflicting" | "changes-requested" => t.error,
        "pending" | "action-required" | "review-required" => t.warning,
        "merged" => t.accent,
        _ => t.muted,
    }
}
fn counter(t: Theme, key: &str, positive: Option<u64>, negative: Option<u64>) -> El {
    let mut counts = row().key(key).center_y().gap(5.);
    if let (Some(add), Some(del)) = (positive, negative) {
        counts = counts
            .child(label(format!("+{add}"), 12., 560., t.ok))
            .child(label(format!("−{del}"), 12., 560., t.error));
    }
    counts
}
fn badge(t: Theme, item: &Summary) -> El {
    let color = tone(t, &item.state);
    label(title(&item.state), 12., 570., color)
        .px(7.)
        .py(2.)
        .radius(9.)
        .fill(color.alpha(0.1))
}
fn info(t: Theme, value: impl Into<String>) -> El {
    label(value, 12.5, 450., t.muted).w_full().wrap_anywhere()
}
fn caption(item: &Summary) -> String {
    let mut words = vec![format!("{} {}", item.scope, item.display_key)];
    if let Some(author) = &item.author {
        words.push(author.clone());
    }
    words.push(date(&item.updated_at).to_owned());
    words.join(" · ")
}
fn link(t: Theme, key: &str, name: &str, url: &str) -> El {
    let url = crate::file_links::web(url);
    t.button(key, name)
        .disabled(url.is_none())
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if let Some(url) = &url
                && tx.open_url(url.as_str()).is_err()
            {
                s.forge.error = Some("Could not open this link in your browser.".into());
            }
        })
}
fn toolbar(s: &State, t: Theme) -> El {
    let browser = &s.forge;
    let mut bar = row()
        .key("forge-toolbar")
        .w_full()
        .h(53.)
        .px(9.)
        .center_y()
        .gap(3.)
        .window_drag();
    if browser.selected.is_some() {
        bar = bar.child(t.button("forge-back", "‹ Back").on_press(State::forge_back));
        let name = if browser.kind == Kind::Pulls {
            "Pull request"
        } else {
            "Issue"
        };
        if let Some(detail) = &browser.reader.detail {
            let item = &detail.item;
            let url = item.url.clone();
            bar = bar
                .child(
                    label(format!("{name} {}", item.display_key), 13.5, 560., t.ink)
                        .shrink()
                        .truncate(),
                )
                .child(spacer())
                .child(
                    t.tool("copy-forge-link", "Copy link", &ic::COPY)
                        .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(url.clone())),
                )
                .child(link(t, "forge-web", "Open", &item.url).help("Open in browser"));
        } else {
            bar = bar.child(spacer());
        }
    } else {
        for (kind, key, name) in [
            (Kind::Pulls, "pr-list", "Pull requests"),
            (Kind::Issues, "issue-list", "Issues"),
        ] {
            bar = bar.child(
                t.button(key, name)
                    .fill(if kind == browser.kind {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        if kind != s.forge.kind {
                            s.show_forge(kind, tx)
                        }
                    }),
            );
        }
        bar = bar.child(spacer());
        if s.project().is_some() {
            bar = bar.child(
                t.tool("forge-git", "Local changes", &BRANCH)
                    .on_press(|s: &mut State, tx: &mut Tx| s.show_review(Page::Changes, tx)),
            );
        }
    }
    bar.child(
        t.tool("refresh-forge", "Refresh from host", &review::REFRESH)
            .disabled(!s.live)
            .on_press(State::refresh_forge),
    )
    .child(
        t.tool(
            "fit-forge",
            if s.tools.maximized {
                "Restore"
            } else {
                "Maximize"
            },
            &ic::FIT,
        )
        .on_press(|s: &mut State| s.tools.maximized = !s.tools.maximized),
    )
    .child(
        t.tool("close-forge", "Close panel", &ic::CLOSE)
            .on_press(State::hide_tools),
    )
}
pub(super) fn view(s: &State, t: Theme) -> El {
    let mut panel = col()
        .key("forge")
        .fill(t.side)
        .child(toolbar(s, t))
        .child(t.separator());
    if let Some(error) = &s.forge.error {
        panel = panel.child(
            row()
                .key("forge-error")
                .w_full()
                .px(13.)
                .py(6.)
                .gap(5.)
                .center_y()
                .child(
                    label(error, 13., 480., t.error)
                        .grow(1.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .child(
                    t.tool("dismiss-forge", "Dismiss error", &ic::CLOSE)
                        .on_press(|s: &mut State| s.forge.error = None),
                ),
        );
    }
    if s.forge.loading() {
        panel = panel.child(info(t, "Loading…").key("forge-loading").px(14.).py(7.));
    }
    if s.forge.selected.is_none() {
        listing::view(s, t, panel)
    } else if let Some(detail) = &s.forge.reader.detail {
        reader::view(s, t, detail, panel)
    } else {
        panel
    }
}
