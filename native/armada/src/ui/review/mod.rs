mod actions;
mod changes;
use super::*;
use crate::review::{Action, Page};

fn file_count(n: usize) -> String {
    if n == 1 {
        "1 file".into()
    } else {
        format!("{n} files")
    }
}

fn toolbar(s: &State, t: Theme) -> El {
    let r = &s.review;
    let mut bar = row()
        .key("review-bar")
        .w_full()
        .h(53.)
        .center_y()
        .gap(3.)
        .px(9.)
        .window_drag();
    for (page, key, name) in [
        (Page::Changes, "changes", "Changes"),
        (Page::Branch, "branch-diff", "Branch"),
        (Page::History, "commits", "Commits"),
    ] {
        let active = r.page == page || (r.page == Page::Commit && page == Page::History);
        bar = bar.child(
            t.button(key, name)
                .fill(if active { t.tint } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State, tx: &mut Tx| s.show_review(page, tx)),
        );
    }
    bar.child(spacer())
        .child(
            t.tool("refresh-review", "Refresh", &REFRESH)
                .disabled(r.busy() || r.confirmation.is_some())
                .on_press(State::refresh_review),
        )
        .child(
            t.tool(
                "fit-review",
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
            t.tool("hide-review", "Hide source control", &ic::CLOSE)
                .on_press(State::hide_tools),
        )
}

pub(super) static REFRESH: Icon = Icon {
    name: "refresh",
    view: 24.,
    body: r#"<path d="M4 10a8.2 8.2 0 0 1 14-4l2 3m0-6v6h-6M20 14a8.2 8.2 0 0 1-14 4l-2-3m0 6v-6h6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn link(t: Theme, key: &str, title: &str, url: &str) -> El {
    let url = url.to_owned();
    t.chip(key, title, &ic::ARROW_RIGHT)
        .help(url.clone())
        .shrink()
        .max_w(168.)
        .on_press(move |s: &mut State, tx: &mut Tx| {
            if !(url.starts_with("https://") || url.starts_with("http://"))
                || tx.open_url(&url).is_err()
            {
                s.review.error = Some("Could not open the pull request.".into());
            }
        })
}

fn status(s: &State, t: Theme) -> El {
    let r = &s.review;
    let Some(status) = r.status.as_deref() else {
        return el();
    };
    if !status.is_repo {
        return el();
    }
    let branch = status.ref_name.as_deref().unwrap_or("Detached HEAD");
    let mut bar = row()
        .key("review-status")
        .w_full()
        .h(43.)
        .px(10.)
        .gap(6.)
        .center_y()
        .child(
            t.chip("branch-picker", branch, &BRANCH)
                .shrink()
                .max_w(250.)
                .help("Switch branch or compare")
                .fill(if r.page == Page::Branches {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(|s: &mut State, tx: &mut Tx| s.show_review(Page::Branches, tx)),
        );
    if status.has_upstream || status.ahead > 0 || status.behind > 0 {
        bar = bar.child(label(
            format!("↑{}  ↓{}", status.ahead, status.behind),
            12.,
            500.,
            t.muted,
        ));
    }
    bar = bar.child(spacer());
    if let Some(pr) = &status.pr
        && pr.state == "open"
    {
        let label = format!("#{}", pr.number);
        let open = if let (Some(host), Some(repository)) = (&pr.host, &pr.repository) {
            let target = crate::forge::Reference::Pull {
                project_id: s.target.project.clone(),
                host: host.clone(),
                repository: repository.clone(),
                number: pr.number,
            };
            let url = pr.url.clone();
            t.chip("open-pr", label, &forge::PULLS)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if tx.mods().primary() {
                        if let Some(url) = crate::file_links::web(&url)
                            && tx.open_url(url.as_str()).is_err()
                        {
                            s.review.error = Some("Could not open this pull request.".into());
                        }
                    } else {
                        s.read_forge(target.clone(), tx);
                    }
                })
        } else {
            link(t, "open-pr", &label, &pr.url)
        };
        bar = bar.child(open.help(pr.title.clone()));
    }
    if let Some((additions, deletions)) = r.totals {
        bar = bar
            .child(label(format!("+{additions}"), 12., 600., t.ok))
            .child(label(format!("−{deletions}"), 12., 600., t.error));
    }
    if !status.can_write {
        bar = bar.child(icon(&ic::LOCK, 14.).color(t.muted));
    }
    bar
}

fn info(key: &str, msg: &str, color: Color) -> El {
    row()
        .key(key)
        .w_full()
        .px(12.)
        .py(8.)
        .center_y()
        .gap(5.)
        .child(
            label(msg, 13., 470., color)
                .wrap()
                .max_lines(4)
                .grow(1.)
                .shrink(),
        )
}

fn branches(s: &State, t: Theme) -> El {
    let r = &s.review;
    let query = r.query.text.trim();
    let name = query.to_owned();
    let mut view = col()
        .key("branches")
        .w_full()
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .gap(5.)
        .padding(9.)
        .child(
            text_input(&r.query, TextStyle::new(13., 450.))
                .key("branch-search")
                .single_line()
                .w_full()
                .h(36.)
                .px(10.)
                .color(t.ink)
                .fill(t.bg)
                .radius(7.)
                .border(1., t.line)
                .label("Find branch")
                .placeholder("Find or create a branch", t.muted)
                .on_edit(|s: &mut State| &mut s.review.query)
                .on_input_change(|s: &mut State, _| s.load_branches(false)),
        );
    if !query.is_empty()
        && !r.loading()
        && r.writable()
        && !r.branches.iter().any(|b| b.name == query)
    {
        view = view.child(
            t.chip("create-branch", format!("Create {query}"), &ic::PLUS)
                .disabled(r.busy())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.confirm_review(Action::Create(name.clone()), tx)
                }),
        );
    }
    let mut list = scroll("refs").min_h(0.).h(0.).gap(2.);
    for (i, b) in r.branches.iter().enumerate() {
        let name = b.name.clone();
        let base = name.clone();
        let other = !b.current && b.worktree_path.is_some();
        let detail = if b.current {
            "Checked out"
        } else if other {
            "In another worktree"
        } else if b.is_default {
            "Default"
        } else if b.is_remote {
            "Remote"
        } else {
            ""
        };
        let mut item = row()
            .key(format!("ref-{i}"))
            .w_full()
            .px(6.)
            .h(47.)
            .gap(6.)
            .center_y()
            .child(
                icon(if b.current { &ic::CHECK } else { &BRANCH }, 14.).color(if b.current {
                    t.ok
                } else {
                    t.muted
                }),
            )
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .w(0.)
                    .child(
                        label(&name, 13., 510., t.ink)
                            .w_full()
                            .truncate()
                            .help(name.clone()),
                    )
                    .child(label(detail, 11.5, 440., t.muted).w_full().truncate()),
            );
        if !b.current {
            item = item.child(t.button(format!("compare-{i}"), "Compare").on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.review.base = Some(base.clone());
                    s.show_review(Page::Branch, tx);
                },
            ));
            if r.writable() && !other {
                item = item.child(
                    t.button(format!("checkout-{i}"), "Switch")
                        .disabled(r.busy())
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.confirm_review(Action::Switch(name.clone()), tx)
                        }),
                );
            }
        }
        list = list.child(item);
    }
    if r.next_cursor.is_some() {
        list = list.child(
            t.button("more-branches", "More branches")
                .disabled(r.loading())
                .on_press(|s: &mut State| s.load_branches(true)),
        );
    }
    view.child(list)
}

fn history(s: &State, t: Theme) -> El {
    let r = &s.review;
    let mut list = scroll("history").min_h(0.).h(0.).padding(9.);
    if r.commits.is_empty() && !r.loading() && r.error.is_none() {
        list = list.child(info(
            "no-commits",
            "No commits ahead of this base.",
            t.muted,
        ));
    }
    for commit in &r.commits {
        let sha = commit.sha.clone();
        let detail = format!(
            "{}  ·  {}",
            sha.get(..8).unwrap_or(&sha),
            commit.committed_at.split('T').next().unwrap_or_default()
        );
        list = list.child(
            col()
                .key(format!("commit-{sha}"))
                .w_full()
                .px(8.)
                .py(7.)
                .gap(3.)
                .role("button")
                .label(commit.subject.clone())
                .focusable(true)
                .radius(7.)
                .hover_fill(t.hover)
                .child(label(&commit.subject, 13., 530., t.ink).w_full().truncate())
                .child(label(detail, 12., 420., t.muted))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.review.commit = Some(sha.clone());
                    s.show_review(Page::Commit, tx);
                }),
        );
    }
    list
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let r = &s.review;
    let mut panel = col()
        .key("review")
        .fill(t.side)
        .child(toolbar(s, t))
        .child(t.separator());
    if let Some(message) = &r.error {
        panel = panel.child(
            info("review-error", message, t.error).child(
                t.tool("dismiss-review", "Dismiss", &ic::CLOSE)
                    .on_press(|s: &mut State| s.review.error = None),
            ),
        );
    }
    if let Some(message) = &r.notice {
        let mut notice = info("review-notice", message, t.ok);
        if let Some(url) = &r.url {
            notice = notice.child(link(t, "result-pr", "View PR", url));
        }
        panel = panel.child(
            notice.child(
                t.tool("dismiss-notice", "Dismiss", &ic::CLOSE)
                    .on_press(|s: &mut State| s.review.notice = None),
            ),
        );
    }
    if let Some(message) = &r.progress {
        let mut progress = info("git-progress", message, t.accent);
        if r.cancellable {
            progress = progress.child(
                t.button("cancel-git", "Cancel")
                    .on_press(State::cancel_review),
            );
        }
        panel = panel.child(progress);
    }
    if let Some(confirm) = &r.confirmation {
        return panel.child(actions::confirm(s, t, confirm));
    }
    let Some(repo) = &r.status else {
        if r.error.is_none() {
            panel = panel.child(info("loading-status", "Checking source control…", t.muted));
        }
        return panel;
    };
    if !repo.is_repo {
        let mut empty = col().center().gap(12.).w_full().grow(1.).child(label(
            "No repository in this workspace",
            14.,
            520.,
            t.ink,
        ));
        if repo.can_write {
            empty = empty.child(
                t.primary("git-init", "Initialize Git")
                    .disabled(r.busy())
                    .on_press(|s: &mut State, tx: &mut Tx| s.confirm_review(Action::Init, tx)),
            );
        }
        return panel.child(empty);
    }
    panel = panel.child(status(s, t));
    if r.loading() {
        panel = panel.child(info("review-loading", "Loading…", t.muted));
    }
    if r.truncated {
        panel = panel.child(info(
            "review-truncated",
            "Only part of this comparison is available.",
            t.warning,
        ));
    }
    if r.file.is_some() {
        return panel.child(changes::patch(s, t));
    }
    if matches!(r.page, Page::Branch | Page::History) {
        let base = r
            .base
            .as_ref()
            .or(repo.base.as_ref())
            .map_or("default branch", String::as_str);
        let mut bar = info("base-name", &format!("Compared with {base}"), t.muted);
        if r.base.is_some() {
            bar = bar.child(
                t.button("reset-base", "Reset base")
                    .on_press(|s: &mut State| {
                        s.review.base = None;
                        s.read_review();
                    }),
            );
        }
        panel = panel.child(bar);
    }
    match r.page {
        Page::Branches => panel.child(branches(s, t)),
        Page::History => panel.child(history(s, t)),
        _ => panel.child(changes::files(s, t)).child(actions::bar(s, t)),
    }
}
