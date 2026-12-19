use super::*;
use crate::forge::{Comment, Detail, PAGE};
use crate::state::Target;
use rune_kit::{Markdown, MarkdownStyle};

fn markdown(t: Theme, key: &str, content: &str) -> El {
    Markdown::new(content)
        .key(key.to_owned())
        .selectable(true)
        .wrap_anywhere(true)
        // Remote text: only web links open, never a path on this machine.
        .on_link_tx(|s: &mut State, href, tx| {
            if let Some(url) = crate::file_links::web(href)
                && tx.open_url(url.as_str()).is_err()
            {
                s.forge.error = Some("Could not open this link in your browser.".into());
            }
        })
        .render(&MarkdownStyle::neutral(t.dark))
}
fn tab(t: Theme, current: Tab, next: Tab, name: &str) -> El {
    t.button(format!("forge-{}", name), name)
        .px(8.)
        .fill(if current == next {
            t.tint
        } else {
            Color::TRANSPARENT
        })
        .on_press(move |s: &mut State, tx: &mut Tx| s.forge_tab(next, tx))
}
fn overview(t: Theme, detail: &Detail, mut body: El) -> El {
    let item = &detail.item;
    body = body
        .child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(badge(t, item))
                .child(
                    label(caption(item), 12., 500., t.muted)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(
            label(&item.title, 19., 620., t.ink)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    if let (Some(head), Some(base)) = (&item.head, &item.base) {
        body = body.child(
            row()
                .w_full()
                .center_y()
                .gap(6.)
                .child(
                    label(format!("{head} → {base}"), 13., 540., t.accent)
                        .grow(1.)
                        .shrink()
                        .truncate()
                        .help(format!("{head} → {base}")),
                )
                .child(counter(t, "diff-count", item.additions, item.deletions)),
        );
        let mut bits = vec![];
        if let Some(sha) = &detail.head_sha {
            bits.push(sha.chars().take(9).collect::<String>());
        }
        if let Some(count) = detail.changed_files {
            bits.push(format!(
                "{count} changed file{}",
                if count == 1 { "" } else { "s" }
            ));
        }
        if let Some(behind) = detail.behind
            && behind > 0
        {
            bits.push(format!("{behind} behind"));
        }
        if detail.auto_merge == Some(true) {
            bits.push("Auto-merge on".into());
        }
        if let Some(decision) = &item.decision {
            bits.push(title(decision));
        }
        if !bits.is_empty() {
            body = body.child(info(t, bits.join(" · ")).key("pr-revision"));
        }
        if item.conflict {
            body = body.child(label("Merge conflicts", 13., 560., t.error).key("pr-conflicts"));
        }
    }
    for (name, values) in [
        ("Reviewers", &detail.review_by),
        ("Assigned", &item.assigned),
        ("Labels", &item.labels),
    ] {
        if !values.is_empty() {
            body = body.child(info(t, format!("{name} · {}", values.join(", "))).key(name));
        }
    }
    if !detail.body.is_empty() {
        body = body.child(
            col()
                .key("description")
                .w_full()
                .padding(12.)
                .radius(9.)
                .fill(t.surface)
                .border(1., t.line)
                .child(markdown(t, "description-body", &detail.body)),
        );
    }
    if let Some(viewer) = &detail.viewer {
        body = body.child(info(t, format!("Signed in as {viewer}")).key("host-viewer"));
    }
    for link_data in &detail.linked {
        body = body.child(
            row()
                .key(format!("linked-{}", link_data.url))
                .w_full()
                .center_y()
                .gap(5.)
                .child(
                    label(
                        format!(
                            "{} #{} · {} · {}",
                            link_data.repository,
                            link_data.number,
                            link_data.title,
                            link_data.state
                        ),
                        13.,
                        510.,
                        t.ink,
                    )
                    .grow(1.)
                    .shrink()
                    .wrap_anywhere(),
                )
                .child(link(t, "change-link", "Open", &link_data.url)),
        );
    }
    checks(t, detail, body)
}
fn checks(t: Theme, detail: &Detail, mut body: El) -> El {
    for (i, check) in detail.checks.iter().enumerate() {
        let shade = tone(t, &check.status);
        let mut card = col()
            .grow(1.)
            .shrink()
            .gap(3.)
            .child(
                label(&check.name, 13.5, 560., t.ink)
                    .w_full()
                    .wrap_anywhere(),
            )
            .child(label(
                format!(
                    "{}{}",
                    title(&check.status),
                    if check.required { " · Required" } else { "" }
                ),
                12.5,
                530.,
                shade,
            ));
        if let Some(text) = &check.description {
            card = card.child(info(t, text).key("check-description"));
        }
        let mut line = row()
            .key(format!("check-{i}"))
            .w_full()
            .center_y()
            .padding(10.)
            .gap(10.)
            .radius(7.)
            .fill(t.surface)
            .child(dot(shade))
            .child(card);
        if let Some(url) = &check.url {
            line = line.child(link(t, "check-url", "Details", url));
        }
        body = body.child(line);
    }
    body
}

fn comment(t: Theme, item: &Comment) -> El {
    let author = item.author.as_ref().map_or("Unknown", |a| a.login.as_str());
    let mut meta = format!("{author} · {}", date(&item.created_at));
    if item.internal {
        meta.push_str(" · Internal");
    }
    if let Some(state) = &item.review_state {
        meta.push_str(" · ");
        meta.push_str(&title(state));
    }
    let mut line = row().w_full().center_y().child(
        label(meta, 12.5, 560., t.muted)
            .grow(1.)
            .shrink()
            .truncate(),
    );
    if let Some(url) = &item.url {
        line = line.child(link(t, "comment-link", "Open", url));
    }
    let mut block = col()
        .key(format!("comment-{}", item.id))
        .w_full()
        .padding(11.)
        .gap(6.)
        .fill(t.surface)
        .radius(9.)
        .child(line);
    if let Some(path) = &item.path {
        block = block.child(info(t, path).key("comment-path"));
    }
    if !item.body.is_empty() {
        block = block.child(markdown(t, "comment-body", &item.body));
    }
    block
}

fn more(t: Theme, body: El, rest: usize) -> El {
    if rest == 0 {
        return body;
    }
    body.child(
        t.button("more-entries", format!("Show more ({rest} left)"))
            .on_press(|s: &mut State| s.forge.reader.visible += PAGE),
    )
}
fn conversation(s: &State, t: Theme, detail: &Detail, mut body: El) -> El {
    let r = &s.forge.reader;
    let limit = r.visible;
    if s.forge.kind == Kind::Issues {
        if detail.comments_unavailable {
            body = body.child(info(t, "The tracker could not load comments.").key("unavailable"));
        }
        let mut entries: Vec<_> = detail
            .comments
            .iter()
            .map(|item| (item.created_at.as_str(), comment(t, item)))
            .chain(detail.events.iter().map(|event| {
                let actor = event.actor.as_ref().map_or("Tracker", |a| &a.login);
                let mut text = format!(
                    "{} · {actor} · {}",
                    date(&event.created_at),
                    title(&event.kind)
                );
                if let Some(detail) = &event.detail {
                    text.push_str(" · ");
                    text.push_str(detail);
                }
                (
                    event.created_at.as_str(),
                    info(t, text).key(format!("event-{}", event.id)),
                )
            }))
            .collect();
        if entries.is_empty() && !detail.comments_unavailable {
            return body.child(info(t, "No comments or events yet."));
        }
        entries.sort_by(|a, b| a.0.cmp(b.0));
        let hidden = entries.len().saturating_sub(limit);
        if hidden > 0 {
            body = body.child(
                t.button("more-entries", format!("Show earlier ({hidden} more)"))
                    .on_press(|s: &mut State| s.forge.reader.visible += PAGE),
            );
        } else if detail.comments_cursor.is_some() {
            body = body.child(
                t.button("older-comments", "Earlier comments")
                    .disabled(s.forge.loading())
                    .on_press(|s: &mut State| s.older_comments(None)),
            );
        }
        return body.children(entries.into_iter().skip(hidden).map(|entry| entry.1));
    }
    let Some(activity) = &r.activity else {
        return body;
    };
    if activity.truncated {
        body=body.child(info(t,"This host returned part of the discussion. Open in your browser for the full history.").key("partial"));
    }
    for item in activity.comments.iter().take(limit) {
        body = body.child(comment(t, item));
    }
    for (index, discussion) in activity
        .threads
        .iter()
        .enumerate()
        .take(limit.saturating_sub(activity.comments.len()))
    {
        let mut heading = discussion
            .path
            .clone()
            .unwrap_or_else(|| "Discussion".into());
        if let Some(n) = discussion.line {
            heading.push_str(&format!(":{n}"));
        }
        if discussion.is_resolved {
            heading.push_str(" · Resolved");
        }
        if discussion.is_outdated {
            heading.push_str(" · Outdated");
        }
        let mut card = col()
            .key(format!("discussion-{}", discussion.id))
            .w_full()
            .gap(5.)
            .pt(5.)
            .child(label(heading, 13., 540., t.accent).w_full().wrap_anywhere());
        for item in &discussion.comments {
            card = card.child(comment(t, item));
        }
        if discussion.next_comments_cursor.is_some() {
            card = card.child(
                t.button("earlier-replies", "Load more replies")
                    .disabled(s.forge.loading())
                    .on_press(move |s: &mut State| s.older_comments(Some(index))),
            );
        }
        body = body.child(card);
    }
    let count = activity.comments.len() + activity.threads.len();
    if count == 0 && !activity.truncated {
        return body.child(info(t, "No comments yet."));
    }
    more(t, body, count.saturating_sub(limit))
}
fn commits(s: &State, t: Theme, detail: &Detail, mut body: El) -> El {
    let r = &s.forge.reader;
    let Some(activity) = &r.activity else {
        return body;
    };
    if activity.commits.is_empty() {
        return body.child(info(t, "No commits reported."));
    }
    for commit in activity.commits.iter().take(r.visible) {
        let oid = commit.oid.clone();
        let copy = oid.clone();
        let short: String = oid.chars().take(9).collect();
        body = body.child(
            col()
                .key(format!("commit-{oid}"))
                .w_full()
                .padding(11.)
                .gap(6.)
                .radius(9.)
                .fill(t.surface)
                .child(
                    label(&commit.message_headline, 14., 560., t.ink)
                        .w_full()
                        .wrap_anywhere(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(4.)
                        .center_y()
                        .child(
                            label(
                                format!("{short} · {}", date(&commit.committed_date)),
                                12.,
                                480.,
                                t.muted,
                            )
                            .shrink()
                            .truncate(),
                        )
                        .child(
                            t.tool("copy-commit", "Copy commit ID", &ic::COPY)
                                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copy.clone())),
                        )
                        .child(spacer())
                        .child(counter(t, "diff", commit.additions, commit.deletions))
                        .child(
                            t.button("read-commit", "Diff")
                                .disabled(!detail.supports_diff)
                                .on_press(move |s: &mut State, tx: &mut Tx| {
                                    s.forge_patch(Some(oid.clone()), tx)
                                }),
                        ),
                ),
        );
    }
    more(t, body, activity.commits.len().saturating_sub(r.visible))
}
fn stack(s: &State, t: Theme, mut body: El) -> El {
    let Some(stack) = &s.forge.reader.stack else {
        return empty(s, t, body, "This pull request is not stacked.");
    };
    let Some(current) = s.forge.selected.as_ref() else {
        return body;
    };
    body = body.child(
        row()
            .w_full()
            .center_y()
            .child(
                info(t, format!("Stack #{} · {}", stack.number, stack.base))
                    .grow(1.)
                    .shrink(),
            )
            .child(link(t, "stack-link", "Open", &stack.url)),
    );
    for layer in &stack.layers {
        let Some(reference) = current.with_number(layer.number) else {
            continue;
        };
        let active = current.number() == Some(layer.number);
        let status = if layer.is_draft == Some(true) {
            "Draft"
        } else {
            &layer.state
        };
        let name = layer.title.as_ref().unwrap_or(&layer.head_branch);
        body = body.child(
            col()
                .key(format!("layer-{}", layer.number))
                .role("button")
                .focusable(true)
                .label(name.clone())
                .padding(11.)
                .radius(8.)
                .gap(3.)
                .w_full()
                .fill(if active { t.tint } else { t.surface })
                .hover_fill(t.hover)
                .child(
                    label(format!("#{} · {name}", layer.number), 14., 550., t.ink)
                        .w_full()
                        .wrap_anywhere(),
                )
                .child(info(
                    t,
                    format!("{} · {}", layer.head_branch, title(status)),
                ))
                .on_press(move |s: &mut State, tx: &mut Tx| s.read_forge(reference.clone(), tx)),
        );
    }
    body
}
fn empty(s: &State, t: Theme, body: El, message: &str) -> El {
    if s.forge.loading() || s.forge.error.is_some() {
        body
    } else {
        body.child(info(t, message))
    }
}
fn threads(s: &State, t: Theme, mut body: El) -> El {
    let threads = &s.forge.reader.threads;
    if threads.is_empty() {
        return empty(s, t, body, "No linked threads on this machine.");
    }
    for thread in threads {
        let id = thread.id.clone();
        let project = thread.project_id.clone();
        let archived = thread.archived_at.is_some();
        let status = if archived {
            "Archived"
        } else if thread.settled == Some(true) {
            "Settled"
        } else {
            "Active"
        };
        body = body.child(
            col()
                .key(format!("thread-{id}"))
                .w_full()
                .padding(11.)
                .radius(8.)
                .gap(4.)
                .fill(t.surface)
                .hover_fill(t.hover)
                .role("button")
                .focusable(true)
                .label(thread.title.clone())
                .child(
                    label(&thread.title, 14., 550., t.ink)
                        .w_full()
                        .wrap_anywhere(),
                )
                .child(info(t, status))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.hide_tools(tx);
                    if s.lookup_thread(&id).is_some() {
                        s.select_thread(id.clone(), tx);
                    } else {
                        s.archived = archived;
                        s.switch(
                            Target {
                                environment: s.target.environment.clone(),
                                project: project.clone(),
                                thread: Some(id.clone()),
                            },
                            tx,
                        );
                    }
                }),
        );
    }
    body
}
fn patch(s: &State, t: Theme, mut panel: El) -> El {
    let p = &s.forge.reader.patch;
    if let Some(sha) = &p.commit {
        panel = panel.child(
            info(
                t,
                format!("Commit {}", sha.chars().take(10).collect::<String>()),
            )
            .key("forge-commit")
            .px(14.),
        );
    }
    if p.next.is_some() || p.page() > 1 {
        panel = panel.child(
            row()
                .key("patch-pages")
                .w_full()
                .center_y()
                .px(10.)
                .gap(4.)
                .child(
                    t.button("prev-patch", "Previous")
                        .disabled(s.forge.loading() || p.page() <= 1)
                        .on_press(|s: &mut State| s.forge_patch_page(false)),
                )
                .child(spacer())
                .child(label(format!("Page {}", p.page()), 13., 520., t.muted))
                .child(spacer())
                .child(
                    t.button("next-patch", "More files")
                        .disabled(s.forge.loading() || p.next.is_none())
                        .on_press(|s: &mut State| s.forge_patch_page(true)),
                ),
        );
    }
    if p.truncated || !p.omitted.is_empty() {
        let message = if let Some(first) = p.omitted.first() {
            format!(
                "Partial diff · {} omitted, including {} (+{} −{})",
                p.omitted.len(),
                first.path,
                first.additions,
                first.deletions
            )
        } else {
            "The host returned a partial diff.".into()
        };
        panel = panel.child(
            label(message, 12., 490., t.warning)
                .key("partial-patch")
                .w_full()
                .truncate()
                .px(14.)
                .py(4.),
        );
    }
    if p.diff.files().is_empty() {
        return empty(s, t, panel, "This page contains no text changes.");
    }
    panel.child(diff::controls(s, t)).child(diff::patch(s, t))
}
pub(super) fn view(s: &State, t: Theme, detail: &Detail, mut panel: El) -> El {
    let current = s.forge.reader.tab;
    let mut tabs = row()
        .key("reader-tabs")
        .w_full()
        .gap(2.)
        .center_y()
        .px(9.)
        .py(5.)
        .scroll_x()
        .child(tab(t, current, Tab::Overview, "Overview"))
        .child(tab(t, current, Tab::Conversation, "Discussion"));
    if s.forge.kind == Kind::Pulls {
        tabs = tabs.child(tab(t, current, Tab::Commits, "Commits"));
        if detail.supports_diff {
            tabs = tabs.child(tab(t, current, Tab::Patch, "Code"));
        }
        tabs = tabs.child(tab(t, current, Tab::Checks, "Checks"));
        if detail.supports_stacks {
            tabs = tabs.child(tab(t, current, Tab::Stack, "Stack"));
        }
    }
    tabs = tabs.child(tab(t, current, Tab::Threads, "Threads"));
    panel = panel.child(tabs).child(t.separator());
    let body = col().w_full().padding(14.).gap(10.);
    let body = match current {
        Tab::Overview => overview(t, detail, body),
        Tab::Conversation => conversation(s, t, detail, body),
        Tab::Checks => {
            if detail.checks.is_empty() {
                empty(s, t, body, "No checks reported.")
            } else {
                checks(t, detail, body)
            }
        }
        Tab::Commits => commits(s, t, detail, body),
        Tab::Patch => return patch(s, t, panel),
        Tab::Threads => threads(s, t, body),
        Tab::Stack => stack(s, t, body),
    };
    panel.child(scroll("forge-reader").child(body))
}
