use super::*;
use crate::{library::Filter, protocol::Thread};
use std::collections::{HashMap, HashSet};

fn filters(s: &State, t: Theme) -> El {
    let mut bar = row().w_full().center_y().px(10.).gap(5.);
    if s.archived {
        bar = bar
            .child(label("Archived", 12.5, 600., t.ink).grow(1.).pl(8.))
            .child(
                t.chip("reload-archive", "Refresh", &ic::CLOCK)
                    .on_press(State::load_archive),
            );
    } else {
        bar = bar.child(
            t.chip(
                "sidebar-filter",
                s.library.filter.label(),
                if s.library.filters_open {
                    &ic::CHEVRON_UP
                } else {
                    &ic::CHEVRON_DOWN
                },
            )
            .on_press(|s: &mut State| s.library.filters_open = !s.library.filters_open),
        );
        if s.library.filter != Filter::All {
            bar = bar.child(t.tool("clear-filter", "Clear filter", &ic::CLOSE).on_press(
                |s: &mut State| {
                    s.library.filter = Filter::All;
                    s.library.filters_open = false;
                },
            ));
        }
        bar = bar.child(spacer()).child(
            t.tool("palette", "Command palette", &ic::KEYBOARD)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.toggle(Panel::Palette);
                    tx.focus("panel-field", false);
                }),
        );
    }
    let mut view = col().w_full().pb(4.).child(bar);
    if s.library.filters_open && !s.archived {
        let mut menu = col().w_full().px(12.).gap(2.);
        for pick in [
            Filter::All,
            Filter::Active,
            Filter::Unread,
            Filter::Working,
            Filter::Snoozed,
            Filter::Settled,
            Filter::Starred,
        ] {
            menu = menu.child(
                t.button(format!("choose-{}", pick.label()), pick.label())
                    .w_full()
                    .fill(if s.library.filter == pick {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.library.filter = pick;
                        s.library.filters_open = false;
                        tx.scroll_to_y("project-list", 0.);
                    }),
            );
        }
        view = view.child(menu);
    }
    view
}

fn thread_row(s: &State, t: Theme, thread: &Thread) -> El {
    let id = thread.id.clone();
    let selected = s.target.thread.as_ref() == Some(&id);
    let status = if thread.attention {
        dot(t.warning)
    } else if thread.active_run_id.is_some() {
        dot(t.ok)
    } else if thread.pinned {
        icon(&ic::STAR_FILLED, 12.).color(t.accent)
    } else if thread.status == "failed" {
        dot(t.error)
    } else if thread.snoozed_until.is_some() {
        icon(&ic::CLOCK, 13.).color(t.muted)
    } else if thread.settled {
        icon(&ic::CHECK, 13.).color(t.muted)
    } else if thread.unread {
        dot(t.accent)
    } else {
        el().size(5., 5.).radius(3.).fill(if selected {
            t.accent
        } else {
            t.muted.alpha(0.45)
        })
    };
    let hit = s.library.matches.get(&id).filter(|_| !s.archived);
    let mut copy = col().w(0.).grow(1.).min_w(0.).gap(2.).child(
        label(
            &thread.title,
            13.,
            if selected || thread.unread {
                610.
            } else {
                420.
            },
            if selected { t.accent } else { t.ink },
        )
        .w_full()
        .truncate(),
    );
    if let Some(hit) = hit {
        let author = if hit.source == "user" {
            "You"
        } else {
            "Assistant"
        };
        let suffix = hit
            .hits
            .filter(|count| *count > 1)
            .map(|count| format!("  ·  {count} hits"))
            .unwrap_or_default();
        copy = copy
            .child(label(format!("{author}{suffix}"), 11., 530., t.accent))
            .child(
                label(&hit.snippet, 12., 420., t.muted)
                    .w_full()
                    .wrap()
                    .max_lines(3),
            );
    } else if !thread.tags.is_empty() || thread.woke {
        let mut meta = thread
            .tags
            .iter()
            .map(|tag| format!("#{tag}"))
            .collect::<Vec<_>>();
        if thread.woke {
            meta.insert(0, "Woke".into());
        }
        copy = copy.child(
            label(
                meta.join("   "),
                11.5,
                490.,
                if thread.woke { t.accent } else { t.muted },
            )
            .w_full()
            .truncate(),
        );
    }
    row()
        .key(format!("thread-{id}"))
        .role("button")
        .focusable(true)
        .label(&thread.title)
        .w_full()
        .min_h(33.)
        .py(6.)
        .pl(12.)
        .pr(9.)
        .gap(7.)
        .radius(8.)
        .center_y()
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .hover_fill(if selected { t.tint } else { t.hover })
        .child(el().w(14.).center().child(status))
        .child(copy)
        .on_press(move |s: &mut State, tx: &mut Tx| s.open_match(id.clone(), tx))
}

pub(super) fn view(s: &State, t: Theme, width: f32) -> El {
    let query = s.search.text.trim().to_lowercase();
    let mut sidebar = col()
        .key("project-drop")
        .accepts_drag(|s: &State, _| s.panel == Panel::Closed && !s.windows.detached())
        .on_drop_files(State::open_local_folders)
        .on_drop_hover(|s: &mut State, over, tx| {
            s.folder_drag = over;
            if over {
                s.sidebar_drag = tx.drag_id().map(|id| (id, tx.frame_id()));
            } else if let Some((_, left)) = &mut s.sidebar_drag {
                *left = tx.frame_id();
            }
        })
        .w(width)
        .h_full()
        .fill(t.side)
        .child(
            row()
                .h(53.)
                .w_full()
                .px(16.)
                .gap(9.)
                .center_y()
                .child(icon(&LOGO, 24.).color(t.accent))
                .child(label("Armada", 16., 670., t.ink).grow(1.).window_drag())
                .child(if s.project_destination(&crate::projects::Page::Create) {
                    t.tool("create-project", "New project", &ic::PLUS)
                        .on_press(State::new_project)
                } else {
                    el()
                })
                .child(
                    t.tool("add-project", "Open project", &ic::FOLDER_OPEN)
                        .on_press(State::pick_project),
                ),
        )
        .child(
            row().w_full().px(12.).pb(6.).child(
                row()
                    .grow(1.)
                    .h(34.)
                    .px(10.)
                    .gap(8.)
                    .center_y()
                    .fill(t.surface)
                    .border(1., t.line)
                    .radius(9.)
                    .child(icon(&ic::SEARCH, 15.).color(t.muted))
                    .child(
                        text_input(&s.search, TextStyle::new(13., 400.))
                            .key("search")
                            .label("Search threads")
                            .single_line()
                            .placeholder(
                                if s.archived {
                                    "Search archive"
                                } else {
                                    "Search threads and messages"
                                },
                                t.muted,
                            )
                            .color(t.ink)
                            .grow(1.)
                            .shrink()
                            .on_edit(|s: &mut State| &mut s.search)
                            .on_input_change(|_: &mut State, tx| tx.request_poll()),
                    )
                    .child(if query.is_empty() {
                        el()
                    } else {
                        t.tool("clear-search", "Clear search", &ic::CLOSE)
                            .on_press(|s: &mut State| s.search.clear())
                    }),
            ),
        );
    if s.folder_drag && s.panel == Panel::Closed {
        sidebar = sidebar.child(
            col()
                .key("open-folders-hint")
                .w_full()
                .px(10.)
                .pb(6.)
                .child(
                    row()
                        .w_full()
                        .padding(12.)
                        .gap(8.)
                        .center_y()
                        .radius(9.)
                        .fill(t.tint)
                        .border(1., t.accent)
                        .child(icon(&ic::FOLDER_OPEN, 18.).color(t.accent))
                        .child(
                            label("Drop folders to open on this computer", 13., 560., t.accent)
                                .grow(1.)
                                .wrap(),
                        ),
                ),
        );
    }
    sidebar = sidebar.child(filters(s, t));
    let mut projects = s
        .projects()
        .filter(|p| (!p.archived || s.archived) && s.bot_folder(&p.id).is_none())
        .collect::<Vec<_>>();
    projects.sort_by_key(|p| !p.pinned);
    let mut list = col().w_full().px(10.).gap(9.);
    let bots = super::bots::section(s, t, &query);
    let mut found = bots.is_some();
    list = list.children(bots);
    let archived = &s.library.archives;
    let mut by_project: HashMap<&str, Vec<&Thread>> = HashMap::new();
    let mut listed = HashSet::new();
    for thread in s.workspace.threads.iter().chain(
        archived
            .data
            .iter()
            .filter(|_| s.archived)
            .flat_map(|data| &data.threads),
    ) {
        if !listed.insert(&thread.id) || thread.hidden || !s.library.filter.includes(thread) {
            continue;
        }
        if thread.listed == Some(false) && s.target.thread.as_ref() != Some(&thread.id) {
            continue;
        }
        by_project
            .entry(&thread.project_id)
            .or_default()
            .push(thread);
    }
    for p in projects {
        let id = p.id.clone();
        let collapsed = s.collapsed.contains(&id) && query.is_empty();
        let mut threads = by_project.remove(id.as_str()).unwrap_or_default();
        let all = query.is_empty() || p.title.to_lowercase().contains(&query);
        threads.retain(|thread| {
            (thread.archived || p.archived) == s.archived
                && (all
                    || thread.title.to_lowercase().contains(&query)
                    || thread
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(query.trim_start_matches('#')))
                    || thread
                        .group
                        .as_ref()
                        .filter(|_| s.workspace.groups)
                        .is_some_and(|group| group.name.to_lowercase().contains(&query))
                    || thread
                        .branch
                        .as_ref()
                        .is_some_and(|branch| branch.to_lowercase().contains(&query))
                    || (!s.archived
                        && (s.library.titles.contains(&thread.id)
                            || s.library.matches.contains_key(&thread.id))))
        });
        if threads.is_empty()
            && (!query.is_empty() || s.library.filter != Filter::All || (s.archived && !p.archived))
        {
            continue;
        }
        found = true;
        threads.sort_by_key(|thread| {
            (
                thread.section(),
                !s.library.matches.contains_key(&thread.id),
                !thread.pinned,
                std::cmp::Reverse(thread.updated_at),
            )
        });
        let project = id.clone();
        let menu = id.clone();
        let mut group = col().key(format!("group-{id}")).w_full().gap(1.).child(
            row()
                .w_full()
                .gap(1.)
                .center_y()
                .child(
                    row()
                        .key(format!("project-{id}"))
                        .h(31.)
                        .px(6.)
                        .gap(7.)
                        .center_y()
                        .radius(7.)
                        .grow(1.)
                        .shrink()
                        .hover_fill(t.hover)
                        .role("button")
                        .label(format!("Toggle {}", p.title))
                        .help(&p.workspace_root)
                        .child(
                            icon(
                                if collapsed {
                                    &ic::FOLDER
                                } else {
                                    &ic::FOLDER_OPEN
                                },
                                16.,
                            )
                            .color(t.muted),
                        )
                        .child(
                            label(&p.title, 13., 600., t.ink)
                                .truncate()
                                .grow(1.)
                                .shrink(),
                        )
                        .on_press(move |s: &mut State| {
                            if !s.collapsed.remove(&project) {
                                s.collapsed.insert(project.clone());
                            }
                        }),
                )
                .child(
                    t.tool(format!("options-{id}"), "Project settings", &MENU)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            if s.target.project != menu {
                                s.new_thread(menu.clone(), tx);
                            }
                            s.toggle(Panel::RenameProject);
                            if let Some(p) = s.project() {
                                s.field = rune::TextEdit::new(&p.title);
                            }
                            tx.focus("panel-field", false);
                        }),
                )
                .child(
                    t.tool(format!("new-{id}"), "New thread", &ic::PLUS)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.new_thread(id.clone(), tx)),
                ),
        );
        if !collapsed {
            let mut members: HashMap<(&str, &str), Vec<&Thread>> = HashMap::new();
            if s.workspace.groups {
                for thread in &threads {
                    if let Some(g) = &thread.group {
                        members
                            .entry((thread.section(), &g.id))
                            .or_default()
                            .push(thread);
                    }
                }
            }
            let mut current = "";
            for thread in threads {
                let section = thread.section();
                if current != section && !s.archived {
                    current = section;
                    group = group.child(
                        label(section, 11.5, 590., t.muted)
                            .key(format!("section-{}-{section}", p.id))
                            .pl(10.)
                            .pt(9.)
                            .pb(3.),
                    );
                }
                let Some(g) = thread.group.as_ref().filter(|_| s.workspace.groups) else {
                    group = group.child(thread_row(s, t, thread));
                    continue;
                };
                let Some(items) = members.remove(&(section, g.id.as_str())) else {
                    continue;
                };
                let key = (p.id.clone(), g.id.clone(), section);
                let folded = query.is_empty() && s.library.folded.contains(&key);
                group = group.child(
                    row()
                        .w_full()
                        .py(6.)
                        .gap(6.)
                        .pl(10.)
                        .pr(8.)
                        .center_y()
                        .key(format!("thread-group{section}-{}-{}", p.id, g.id))
                        .role("button")
                        .label(format!("Toggle {}", g.name))
                        .focusable(true)
                        .radius(7.)
                        .hover_fill(t.hover)
                        .child(
                            icon(
                                if folded {
                                    &ic::CHEVRON_RIGHT
                                } else {
                                    &ic::CHEVRON_DOWN
                                },
                                13.,
                            )
                            .color(t.muted),
                        )
                        .child(
                            label(&g.name, 12.5, 600., t.ink)
                                .grow(1.)
                                .shrink()
                                .truncate(),
                        )
                        .child(label(items.len().to_string(), 11.5, 460., t.muted))
                        .on_press(move |s: &mut State| {
                            if !s.library.folded.remove(&key) {
                                s.library.folded.insert(key.clone());
                            }
                        }),
                );
                if !folded {
                    let mut subset = col()
                        .key(format!("members{section}-{}-{}", p.id, g.id))
                        .w_full()
                        .pl(10.)
                        .gap(1.);
                    for member in items {
                        subset = subset.child(thread_row(s, t, member));
                    }
                    group = group.child(subset);
                }
            }
        }
        list = list.child(group);
    }
    let note = if s.archived && archived.failed {
        Some("Could not load the archive.")
    } else if s.archived && archived.loading {
        Some("Loading archived threads")
    } else if s.library.failed {
        Some("Message search unavailable")
    } else if s.library.searching {
        Some("Searching messages")
    } else if !found && !query.is_empty() {
        Some("No matching threads")
    } else if !found && s.archived {
        Some("No archived threads")
    } else if !found && s.library.filter != Filter::All {
        Some("No threads in this view")
    } else {
        None
    };
    if let Some(note) = note {
        list = list.child(
            label(note, 12.5, 480., t.muted)
                .px(8.)
                .py(10.)
                .w_full()
                .wrap(),
        );
    }
    if s.workspace.older > 0
        && !s.archived
        && query.is_empty()
        && matches!(s.library.filter, Filter::All | Filter::Settled)
    {
        let title = match s.workspace.paging.as_str() {
            "failed" => "Retry earlier threads".to_owned(),
            "pending" => "Loading threads".to_owned(),
            _ => format!("Load earlier threads ({})", s.workspace.older),
        };
        list = list.child(
            t.button("older-threads", title)
                .w_full()
                .disabled(s.workspace.paging == "pending")
                .on_press(State::more_settled),
        );
    }
    sidebar = sidebar.child(scroll("project-list").child(list)).child(
        col()
            .w_full()
            .padding(10.)
            .gap(4.)
            .child(t.separator())
            .child(
                row()
                    .w_full()
                    .center_y()
                    .child(
                        t.chip(
                            "archive-filter",
                            if s.archived {
                                "Active threads"
                            } else {
                                "Archived"
                            },
                            &ic::CLOCK,
                        )
                        .on_press(State::show_archive),
                    )
                    .child(spacer())
                    .child(
                        t.tool("pull-requests", "Pull requests", &forge::PULLS)
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                s.show_forge(crate::forge::Kind::Pulls, tx)
                            }),
                    )
                    .child(t.tool("issues", "Issues", &forge::ISSUES).on_press(
                        |s: &mut State, tx: &mut Tx| s.show_forge(crate::forge::Kind::Issues, tx),
                    ))
                    .child(
                        t.tool("settings", "Settings", &SETTINGS)
                            .on_press(|s: &mut State| s.toggle(Panel::Settings)),
                    ),
            )
            .child(
                row()
                    .key("connection-picker")
                    .label("Connections")
                    .role("button")
                    .focusable(true)
                    .w_full()
                    .radius(7.)
                    .hover_fill(t.hover)
                    .on_press(|s: &mut State| {
                        if s.server_update_offered() {
                            s.show_server_update()
                        } else {
                            s.show_connections()
                        }
                    })
                    .h(26.)
                    .px(9.)
                    .gap(8.)
                    .center_y()
                    .child(dot(if s.live { t.ok } else { t.warning }))
                    .child(
                        label(
                            if s.live || !s.local() {
                                s.environment_name()
                            } else {
                                &s.connection
                            },
                            12.,
                            470.,
                            t.muted,
                        )
                        .grow(1.)
                        .shrink()
                        .truncate(),
                    )
                    .children(s.server_update_offered().then(|| {
                        let text = if s.server_update_actionable() {
                            "Update"
                        } else {
                            "Outdated"
                        };
                        label(text, 11.5, 520., t.warning).key("sidebar-server-update")
                    }))
                    .child(icon(&ic::CHEVRON_DOWN, 13.).color(t.muted)),
            ),
    );
    sidebar
}
