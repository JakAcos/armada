use super::*;

pub(super) fn view(s: &State, t: Theme, width: f32) -> El {
    let query = s.search.text.to_lowercase();
    let mut sidebar = col()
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
                .child(
                    t.tool("add-project", "Open project", &ic::PLUS)
                        .on_press(State::pick_project),
                ),
        )
        .child(
            row().w_full().px(12.).pb(14.).child(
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
                            .placeholder("Search threads", t.muted)
                            .color(t.ink)
                            .grow(1.)
                            .shrink()
                            .on_edit(|s: &mut State| &mut s.search),
                    )
                    .child(if query.is_empty() {
                        t.tool("palette", "Command palette", &ic::KEYBOARD)
                            .on_press(|s: &mut State, tx: &mut Tx| {
                                s.toggle(Panel::Palette);
                                tx.focus("panel-field", false);
                            })
                    } else {
                        t.tool("clear-search", "Clear search", &ic::CLOSE)
                            .on_press(|s: &mut State| s.search.clear())
                    }),
            ),
        );
    let mut projects = s
        .workspace
        .projects
        .iter()
        .filter(|p| !p.archived || s.archived)
        .collect::<Vec<_>>();
    projects.sort_by_key(|p| !p.pinned);
    let mut list = col().w_full().px(10.).gap(9.);
    for p in projects {
        let id = p.id.clone();
        let collapsed = s.collapsed.contains(&id) && query.is_empty();
        let mut threads = s
            .workspace
            .threads
            .iter()
            .filter(|thread| {
                thread.project_id == p.id
                    && (thread.archived || p.archived) == s.archived
                    && (thread.title.to_lowercase().contains(&query)
                        || p.title.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        if threads.is_empty() && (!query.is_empty() || (s.archived && !p.archived)) {
            continue;
        }
        threads.sort_by_key(|thread| (!thread.pinned, std::cmp::Reverse(thread.updated_at)));
        let project = id.clone();
        let menu = id.clone();
        let mut group = col().w_full().gap(1.).child(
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
            for thread in threads {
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
                } else {
                    el().size(5., 5.).radius(3.).fill(if selected {
                        t.accent
                    } else {
                        t.muted.alpha(0.45)
                    })
                };
                group = group.child(
                    row()
                        .key(format!("thread-{id}"))
                        .role("button")
                        .focusable(true)
                        .label(&thread.title)
                        .w_full()
                        .h(33.)
                        .pl(12.)
                        .pr(9.)
                        .gap(7.)
                        .radius(8.)
                        .center_y()
                        .fill(if selected { t.tint } else { Color::TRANSPARENT })
                        .hover_fill(if selected { t.tint } else { t.hover })
                        .child(el().w(14.).center().child(status))
                        .child(
                            label(
                                &thread.title,
                                13.,
                                if selected { 560. } else { 420. },
                                if selected { t.accent } else { t.ink },
                            )
                            .grow(1.)
                            .shrink()
                            .truncate(),
                        )
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.select_thread(id.clone(), tx)
                        }),
                );
            }
        }
        list = list.child(group);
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
                        .on_press(|s: &mut State| s.archived = !s.archived),
                    )
                    .child(spacer())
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
                    .on_press(State::show_connections)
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
                    .child(icon(&ic::CHEVRON_DOWN, 13.).color(t.muted)),
            ),
    );
    sidebar
}
