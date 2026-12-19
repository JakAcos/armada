use super::*;
use crate::protocol::Model;

pub(super) fn line(
    t: Theme,
    key: impl rune::IntoMemoKey,
    title: impl Into<String>,
    checked: bool,
) -> El {
    let title = title.into();
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(title.clone())
        .w_full()
        .h(36.)
        .gap(8.)
        .px(10.)
        .center_y()
        .radius(7.)
        .fill(if checked { t.tint } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .child(
            label(title, 13.5, 480., if checked { t.accent } else { t.ink })
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .child(if checked {
            icon(&ic::CHECK, 16.).color(t.accent)
        } else {
            el()
        })
}

fn close(s: &mut State, tx: &mut Tx) {
    if s.cli.saving()
        || s.export.pending.is_some()
        || s.peers.pending.is_some()
        || s.tasks.pending.is_some()
        || s.moves.pending.is_some()
        || s.projects_form.pending.is_some()
        || (s.panel == Panel::Incoming && (s.inbox.busy() || s.connections.switching()))
        || (s.panel == Panel::Network && s.network.saving.is_some())
        || (s.panel == Panel::Private && s.private_input.saving() && s.connections.login.is_none())
    {
        return;
    }
    if s.panel == Panel::Tasks {
        s.task_back(tx);
        return;
    }
    if s.connections.login.is_some() {
        s.answer_ssh(false);
        return;
    }
    s.close_panel();
    tx.focus("composer", false);
}
pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let title = s.field.text.trim();
    if title.is_empty() {
        return;
    }
    match s.panel {
        Panel::Rename => {
            s.command(json!({"action":"rename","threadId":s.target.thread,"title":title}));
        }
        Panel::RenameProject => {
            s.command(json!({"action":"project","projectId":s.target.project,"title":title}));
        }
        Panel::SavePlan => {
            s.write_plan();
            return;
        }
        Panel::SaveAttachment => {
            let path = std::path::PathBuf::from(title);
            s.save_attachment(&path);
            return;
        }
        Panel::Project => s.submit_project(tx),
        Panel::Attach => s.attach_paths(&[title.into()], tx),
        Panel::Commands => {
            let Some(item) = s.commands(title).next() else {
                return;
            };
            s.insert_command(&item.insert, tx);
            return;
        }
        Panel::Models | Panel::Palette => {
            if let Some(thread) = s
                .workspace
                .threads
                .iter()
                .find(|t| !t.hidden && t.title.to_lowercase().contains(&title.to_lowercase()))
                && s.panel == Panel::Palette
            {
                s.select_thread(thread.id.clone(), tx);
            } else {
                return;
            }
        }
        _ => return,
    }
    close(s, tx);
}

pub(super) fn models(s: &State, t: Theme, mut list: El) -> El {
    let task = s.panel == Panel::Tasks;
    let (selected, query, project, catalog) = if task {
        (
            s.tasks.form.model_selection.clone(),
            s.tasks.query.text.to_lowercase(),
            &s.tasks.form.project_id,
            &s.tasks.catalog,
        )
    } else {
        (
            s.model(),
            s.field.text.to_lowercase(),
            &s.target.project,
            &s.catalog,
        )
    };
    for provider in &s.providers {
        if !provider.enabled_for(project) {
            continue;
        }
        let models = catalog
            .models(provider)
            .iter()
            .filter(|m| {
                format!("{} {} {}", provider.name, m.slug, m.name)
                    .to_lowercase()
                    .contains(&query)
            })
            .collect::<Vec<_>>();
        if !query.is_empty() && models.is_empty() && !provider.name.to_lowercase().contains(&query)
        {
            continue;
        }
        list = list.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .h(30.)
                .px(9.)
                .child(dot(if provider.status == "ready" {
                    t.ok
                } else {
                    t.warning
                }))
                .child(label(&provider.name, 12.5, 620., t.muted)),
        );
        if !task && (!provider.installed || provider.status != "ready") {
            let id = provider.id.clone();
            list = list.child(
                t.button(format!("setup-{id}"), format!("Set up {}", provider.name))
                    .on_press(move |s: &mut State| {
                        s.show_providers();
                        if s.panel == Panel::Providers {
                            s.provider_settings.selected = Some(id.clone());
                            s.provider_page(crate::providers::Page::Detail);
                        }
                    }),
            );
        }
        if models.is_empty() {
            list = list.child(
                label(
                    provider.message.as_deref().unwrap_or("No models available"),
                    12.,
                    440.,
                    t.muted,
                )
                .w_full()
                .wrap()
                .px(9.),
            );
        }
        for model in models {
            let pick = Model {
                instance_id: provider.id.clone(),
                model: model.slug.clone(),
                options: Vec::new(),
            };
            let active = selected
                .as_ref()
                .is_some_and(|m| m.instance_id == pick.instance_id && m.model == pick.model);
            list = list.child(
                line(
                    t,
                    format!("model-{}-{}", pick.instance_id, pick.model),
                    &model.name,
                    active,
                )
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    if task {
                        if !active {
                            s.task_model(pick.clone())
                        }
                        s.task_back(tx);
                    } else {
                        if !active {
                            s.pick_model(pick.clone())
                        }
                        close(s, tx);
                    }
                }),
            );
        }
    }
    list
}

fn access(s: &State, t: Theme, mut list: El) -> El {
    let model = s.model();
    let supported = model
        .as_ref()
        .and_then(|m| s.providers.iter().find(|p| p.id == m.instance_id))
        .and_then(|p| p.runtime_modes.as_ref());
    for (id, name) in [
        ("approval-required", "Ask for approval"),
        ("auto-accept-edits", "Accept edits automatically"),
        ("auto", "Auto"),
        ("full-access", "Full access"),
    ] {
        if supported.is_some_and(|modes| !modes.iter().any(|mode| mode == id)) {
            continue;
        }
        list = list.child(
            line(t, format!("access-{id}"), name, s.access() == id).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    if let Some(thread) = &s.target.thread {
                        s.command(json!({"action":"setMode","threadId":thread,"runtimeMode":id}));
                    } else {
                        s.draft.access = id.into();
                    }
                    close(s, tx);
                },
            ),
        );
    }
    list.child(
        label(
            "Full access allows the agent to run commands without asking first.",
            12.5,
            470.,
            t.warning,
        )
        .w_full()
        .wrap()
        .padding(9.),
    )
}

fn settings(s: &State, t: Theme, mut list: El) -> El {
    list = list
        .child(line(t, "settings-providers", "Providers", false).on_press(State::show_providers))
        .child(line(t, "settings-tasks", "Scheduled tasks", false).on_press(State::show_tasks))
        .child(line(t, "connections", "Connections", false).on_press(State::show_connections))
        .child(line(t, "capture-settings", "Window capture", false).on_press(State::show_capture))
        .child(line(t, "open-links", "Open link", false).on_press(State::open_link_panel))
        .child(line(t, "settings-devices", "Device access", false).on_press(State::show_devices));
    if s.workspace.peer_support {
        list = list
            .child(line(t, "settings-peers", "Linked machines", false).on_press(State::show_peers));
    }
    if s.local() {
        list = list
            .child(
                line(t, "network-settings", "Network access", false).on_press(State::show_network),
            )
            .child(line(t, "cli-settings", "Command line", false).on_press(State::show_cli))
            .child(
                line(t, "open-client", "Open in browser", false)
                    .help("Pair the web client with this computer in your default browser")
                    .on_press(State::open_client),
            );
    }
    list = list
        .child(t.separator())
        .child(
            line(
                t,
                "skills-in-menu",
                "Show skills in slash menu",
                !s.hide_skills,
            )
            .on_press(|s: &mut State| {
                s.hide_skills = !s.hide_skills;
                s.windows
                    .update_appearance(s.theme, s.hide_skills, s.zoom_level);
            }),
        )
        .child(t.separator())
        .child(label("Appearance", 13., 620., t.muted).padding(9.));
    for (mode, name) in [
        (None, "System"),
        (Some(false), "Light"),
        (Some(true), "Dark"),
    ] {
        list = list.child(
            line(t, format!("theme-{name}"), name, s.theme == mode).on_press(
                move |s: &mut State| {
                    s.theme = mode;
                    s.windows
                        .update_appearance(s.theme, s.hide_skills, s.zoom_level);
                },
            ),
        );
    }
    use crate::shell::Zoom;
    list = list.child(
        row()
            .w_full()
            .center_y()
            .px(9.)
            .gap(4.)
            .child(label("Zoom", 13.5, 480., t.ink))
            .child(spacer())
            .child(
                t.tool("zoom-out", "Zoom out", &ic::MINUS)
                    .disabled(s.zoom_level <= Zoom::MIN)
                    .on_press(|s: &mut State| s.zoom(Zoom::Out)),
            )
            .child(
                t.button("zoom-reset", format!("{:.0}%", s.zoom_factor() * 100.))
                    .help("Actual size")
                    .on_press(|s: &mut State| s.zoom(Zoom::Reset)),
            )
            .child(
                t.tool("zoom-in", "Zoom in", &ic::PLUS)
                    .disabled(s.zoom_level >= Zoom::MAX)
                    .on_press(|s: &mut State| s.zoom(Zoom::In)),
            ),
    );
    use crate::alerts::Mode;
    list = list
        .child(t.separator())
        .child(label("Notifications", 13., 620., t.muted).padding(9.));
    for (mode, title) in [
        (Mode::Off, "Off"),
        (Mode::Notifications, "Notifications only"),
        (Mode::Sound, "Sound only"),
        (Mode::NotificationsAndSound, "Notifications with sound"),
    ] {
        list = list.child(
            line(
                t,
                format!("notifications-{title}"),
                title,
                s.alerts.mode == mode,
            )
            .on_press(move |s: &mut State| s.set_notifications(mode)),
        );
    }
    if s.alerts.mode.desktop()
        && let Some(permission) = s.alerts.permission
        && !permission.is_allowed()
    {
        let reason = if permission == rune_notify::Permission::Denied {
            "Allow notifications for Armada in system settings."
        } else {
            "Desktop notifications are unavailable on this system."
        };
        list = list.child(
            label(reason, 12., 460., t.warning)
                .key("notification-warning")
                .wrap()
                .w_full()
                .px(9.),
        );
    }
    if s.alerts.audio_failed {
        list = list.child(
            label("Check your audio output device.", 12., 460., t.warning)
                .key("audio-warning")
                .wrap()
                .w_full()
                .px(9.),
        );
    }
    list = list.child(
        line(
            t,
            "in-app",
            "Show alerts for other threads while using Armada",
            s.alerts.in_app,
        )
        .on_press(|s: &mut State| {
            s.alerts.in_app = !s.alerts.in_app;
            if !s.alerts.in_app {
                s.alerts.toast = None;
            }
        }),
    );
    list
}

fn actions(s: &State, t: Theme, mut list: El) -> El {
    let Some(thread) = s.thread() else {
        return list;
    };
    if !thread.archived {
        let title = if s.windows.detached() {
            "Return to main window"
        } else {
            "Open thread in a new window"
        };
        list =
            list.child(line(t, "thread-window", title, false).on_press(State::open_thread_window));
    }
    list = list
        .child(line(t, "copy-link", "Copy thread link", false).on_press(State::copy_thread_link))
        .child(
            line(t, "thread-tasks", "Scheduled tasks for this thread", false)
                .on_press(|s: &mut State| s.open_tasks(true)),
        );
    list = list
        .child(line(t, "find-in-thread", "Find in conversation", false).on_press(State::show_find));
    list = list.child(
        line(t, "thread-links", "Related conversations", false).on_press(State::show_relations),
    );
    list = list.child(
        line(t, "thread-checkpoints", "Thread changes", false).on_press(State::toggle_checkpoints),
    );
    if s.browser.available {
        list = list.child(
            line(t, "thread-browser", "Browser preview", false).on_press(State::show_browser),
        );
    }
    if let Some(id) = thread.parent.clone()
        && s.lookup_thread(&id).is_some_and(|thread| !thread.hidden)
    {
        list = list.child(
            line(t, "parent-thread", "Open parent thread", false)
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_related(id.clone(), tx)),
        );
    }
    if s.can_change_workspace() {
        list = list.child(
            line(t, "thread-project", "Change workspace", false).on_press(State::change_workspace),
        );
    }
    if s.move_closed() {
        return list;
    }
    if s.can_move() {
        list = list.child(
            line(t, "thread-move", "Move to another machine", false).on_press(State::show_move),
        );
    }
    if !s.workspace.operate {
        return list.child(
            label(
                "This connection has read-only access to conversations.",
                12.5,
                450.,
                t.muted,
            )
            .w_full()
            .wrap()
            .padding(9.),
        );
    }
    if !thread.archived {
        list =
            list.child(line(t, "thread-tags", "Tags and groups", false).on_press(State::organize));
        if thread.can_snooze || thread.snoozed_until.is_some() {
            list = list.child(
                line(
                    t,
                    "thread-snooze",
                    if thread.snoozed_until.is_some() {
                        "Change snooze or wake now"
                    } else {
                        "Snooze"
                    },
                    false,
                )
                .on_press(State::snooze_menu),
            );
        }
    }
    list = list.child(line(t, "rename", "Rename thread", false).on_press(
        |s: &mut State, tx: &mut Tx| {
            s.panel = Panel::Rename;
            s.field = rune::TextEdit::new(s.thread().map_or("", |t| t.title.as_str()));
            tx.focus("panel-field", false);
        },
    ));
    if !s.busy() {
        list = list
            .child(
                line(t, "regenerate-title", "Regenerate title", false)
                    .on_press(|s: &mut State| s.thread_action("regenerateTitle")),
            )
            .child(
                line(t, "restart-session", "Restart agent session", false)
                    .on_press(|s: &mut State| s.thread_action("restartSession")),
            );
    }
    for (action, title) in [
        if thread.pinned {
            ("unpin", "Unpin")
        } else {
            ("pin", "Pin thread")
        },
        ("unread", "Mark unread"),
        if thread.settled {
            ("unsettle", "Mark active")
        } else {
            ("settle", "Mark settled")
        },
        ("sideChat", "Create side chat"),
        ("resume", "Resume queue"),
        if thread.archived {
            ("unarchive", "Restore thread")
        } else {
            ("archive", "Archive thread")
        },
    ] {
        list = list.child(
            line(t, action, title, false).on_press(move |s: &mut State| s.thread_action(action)),
        );
    }
    if !s.busy() && !s.sending() {
        list = list.child(
            line(t, "delete-thread", "Delete conversation…", false).on_press(State::confirm_delete),
        );
    }
    list
}

fn palette(s: &State, t: Theme, mut list: El) -> El {
    let query = s.field.text.to_lowercase();
    let here = !s.popped();
    if s.project_destination(&crate::projects::Page::Create)
        && "new project create project".contains(&query)
    {
        list = list.child(
            line(t, "palette-create-project", "New project", false).on_press(State::new_project),
        );
    }
    if s.can_change_workspace()
        && "move thread to project change workspace folder scratch promote".contains(&query)
    {
        list = list.child(
            line(t, "palette-project-move", "Change workspace", false)
                .on_press(State::change_workspace),
        );
    }
    if "open link paste url armada".contains(&query) {
        list = list
            .child(line(t, "palette-link", "Open link", false).on_press(State::open_link_panel));
    }
    if s.thread().is_some() && "copy thread link".contains(&query) {
        list = list.child(
            line(t, "palette-copy-link", "Copy thread link", false)
                .on_press(State::copy_thread_link),
        );
    }
    if here
        && s.workspace.operate
        && let Some(thread) = s.thread()
        && !thread.archived
    {
        if "tags and groups organize".contains(&query) {
            list = list.child(
                line(t, "palette-organize", "Tags and groups", false).on_press(State::organize),
            );
        }
        if "snooze wake".contains(&query) && (thread.can_snooze || thread.snoozed_until.is_some()) {
            list = list.child(
                line(t, "palette-snooze", "Snooze or wake thread", false)
                    .on_press(State::snooze_menu),
            );
        }
    }
    if here
        && s.thread().is_some()
        && "related conversations side chats forks subagents merge back".contains(&query)
    {
        list = list.child(
            line(t, "palette-links", "Related conversations", false)
                .on_press(State::show_relations),
        );
    }
    if "search threads and messages".contains(&query) {
        list = list.child(
            line(t, "search-threads", "Search threads and messages", false)
                .on_press(State::open_search),
        );
    }
    if here && s.thread().is_some() && "find in conversation".contains(&query) {
        list = list.child(
            line(t, "palette-find", "Find in conversation", false).on_press(State::show_find),
        );
    }
    if "scheduled tasks automations webhooks".contains(&query) {
        list = list
            .child(line(t, "palette-tasks", "Scheduled tasks", false).on_press(State::show_tasks));
    }
    if "capture window screenshot snapshot global shortcut".contains(&query) {
        list = list.child(
            line(t, "palette-capture", "Window capture", false).on_press(State::show_capture),
        );
    }
    if s.can_attach() && "attach files".contains(&query) {
        list = list.child(
            line(t, "palette-attach", "Attach files", false).on_press(State::pick_attachments),
        );
    }
    if s.can_attach() && "attach a file by path".contains(&query) {
        list = list.child(
            line(t, "palette-attach-path", "Attach a file by path", false).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.toggle(Panel::Attach);
                    tx.focus("panel-field", false);
                },
            ),
        );
    }
    if here
        && s.workspace.operate
        && s.thread().is_some()
        && !s.busy()
        && "restart agent session".contains(&query)
    {
        list = list.child(
            line(t, "palette-restart-session", "Restart agent session", false)
                .on_press(|s: &mut State| s.thread_action("restartSession")),
        );
    }
    if "providers settings accounts sign in models configure".contains(&query) {
        list = list.child(
            line(t, "palette-providers", "Providers", false).on_press(State::show_providers),
        );
    }
    if "connections pair remote environment".contains(&query) {
        list = list.child(
            line(t, "palette-connections", "Connections", false).on_press(State::show_connections),
        );
    }
    if s.thread().is_some_and(|thread| !thread.archived)
        && "pop out thread open in new window".contains(&query)
    {
        list = list.child(
            line(
                t,
                "palette-popout",
                if here {
                    "Open thread in a new window"
                } else {
                    "Show thread window"
                },
                false,
            )
            .on_press(State::open_thread_window),
        );
    }
    if s.can_move() && "move to another machine transfer conversation handoff".contains(&query) {
        list = list.child(
            line(t, "palette-move", "Move to another machine", false).on_press(State::show_move),
        );
    }
    if s.workspace.peer_support && "linked machines link environment agent peer".contains(&query) {
        list = list
            .child(line(t, "palette-peers", "Linked machines", false).on_press(State::show_peers));
    }
    if "device access pair permissions authorized clients revoke".contains(&query) {
        list = list.child(
            line(t, "palette-devices", "Device access", false).on_press(State::show_devices),
        );
    }
    if here && s.project().is_some() && (!s.local() || s.workspace.operate) {
        if "open workspace in editor file manager".contains(&query) {
            list = list.child(
                line(
                    t,
                    "palette-open-workspace",
                    "Open workspace in editor",
                    false,
                )
                .on_press(|s: &mut State| s.show_editors(false)),
            );
        }
        if s.external_file() && "open file in editor reveal".contains(&query) {
            list = list.child(
                line(t, "palette-open-file", "Open file in editor", false)
                    .on_press(|s: &mut State| s.show_editors(true)),
            );
        }
    }
    if s.local() && "command line t3 cli install path".contains(&query) {
        list = list.child(line(t, "palette-cli", "Command line", false).on_press(State::show_cli));
    }
    if s.local() && "network access lan tailscale serve".contains(&query) {
        list = list.child(
            line(t, "palette-network", "Network access", false).on_press(State::show_network),
        );
    }
    if here
        && s.thread().is_some()
        && s.browser.available
        && "browser preview web page local server".contains(&query)
    {
        list = list.child(
            line(t, "palette-preview", "Browser preview", false).on_press(State::show_browser),
        );
    }
    if s.local() && "open in browser".contains(&query) {
        list = list.child(
            line(t, "palette-browser", "Open in browser", false).on_press(State::open_client),
        );
    }
    for (key, title, panel) in [
        ("palette-models", "Choose model", Panel::Models),
        (
            "palette-traits",
            "Model options and reasoning",
            Panel::Traits,
        ),
        (
            "palette-commands",
            "Provider commands and skills",
            Panel::Commands,
        ),
        ("palette-permission", "Change permissions", Panel::Access),
        ("palette-settings", "Settings", Panel::Settings),
        ("palette-project", "Open project by path", Panel::Project),
        ("palette-workspace", "Workspace", Panel::Workspace),
    ] {
        if (here || matches!(panel, Panel::Project | Panel::Settings))
            && title.to_lowercase().contains(&query)
        {
            list = list.child(line(t, key, title, false).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.toggle(panel);
                    tx.focus("panel-field", false);
                },
            ));
        }
    }
    if here && s.project().is_some() {
        if s.thread().is_some() && "thread changes and checkpoints".contains(&query) {
            list = list.child(
                line(
                    t,
                    "palette-checkpoints",
                    "Thread changes and checkpoints",
                    false,
                )
                .on_press(|s: &mut State| s.show_checkpoints(crate::checkpoints::Page::All)),
            );
        }
        for (key, title, page) in [
            (
                "palette-diff",
                "Review changes",
                crate::review::Page::Changes,
            ),
            (
                "palette-history",
                "Commit history",
                crate::review::Page::History,
            ),
            (
                "palette-branches",
                "Switch or create branch",
                crate::review::Page::Branches,
            ),
        ] {
            if title.to_lowercase().contains(&query) {
                list = list.child(
                    line(t, key, title, false)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.show_review(page, tx)),
                );
            }
        }
        for (key, title, mode) in [
            ("palette-files", "Browse files", Mode::Browse),
            ("palette-find-file", "Find file", Mode::Find),
            ("palette-search", "Search in files", Mode::Search),
            ("palette-create", "Create file", Mode::New),
        ] {
            if (mode != Mode::New || s.workspace.writable) && title.to_lowercase().contains(&query)
            {
                list = list.child(
                    line(t, key, title, false)
                        .on_press(move |s: &mut State, tx: &mut Tx| s.show_files(mode, tx)),
                );
            }
        }
    }
    if here
        && s.project().is_some()
        && !s.thread().is_some_and(|t| t.archived)
        && "toggle terminal".contains(&query)
    {
        list = list.child(
            line(t, "palette-terminal", "Toggle terminal", false).on_press(State::toggle_terminal),
        );
    }
    use crate::shell::Zoom;
    for (key, title, action) in [
        ("palette-zoom-in", "Zoom in", Zoom::In),
        ("palette-zoom-out", "Zoom out", Zoom::Out),
        (
            "palette-zoom-reset",
            "Actual size (reset zoom)",
            Zoom::Reset,
        ),
    ] {
        if title.to_lowercase().contains(&query) {
            list = list.child(line(t, key, title, false).on_press(move |s: &mut State| {
                s.close_panel();
                s.zoom(action);
            }));
        }
    }
    if "toggle full screen fullscreen".contains(&query) {
        list = list.child(line(t, "fullscreen", "Toggle full screen", false).on_press(
            |s: &mut State, tx: &mut Tx| {
                s.close_panel();
                tx.toggle_full_screen();
            },
        ));
    }
    if query.is_empty() {
        list = list.child(t.separator());
    }
    for thread in s
        .workspace
        .threads
        .iter()
        .filter(|thread| !thread.hidden && thread.title.to_lowercase().contains(&query))
    {
        let id = thread.id.clone();
        list = list.child(
            line(t, format!("jump-{id}"), &thread.title, false)
                .on_press(move |s: &mut State, tx: &mut Tx| s.select_thread(id.clone(), tx)),
        );
    }
    list
}

fn workspace(s: &State, t: Theme, mut list: El) -> El {
    if s.project().is_some() && (!s.local() || s.workspace.operate) {
        list = list.child(
            line(t, "workspace-open-in", "Open workspace in editor", false)
                .on_press(|s: &mut State| s.show_editors(false)),
        );
    }
    if let Some(path) = s
        .thread()
        .and_then(|th| th.worktree_path.as_ref())
        .or_else(|| s.project().map(|p| &p.workspace_root))
    {
        list = list.child(
            label(path, 12.5, 450., t.muted)
                .w_full()
                .wrap()
                .padding(9.)
                .selectable(true),
        );
    }
    if s.can_change_workspace() {
        list = list.child(
            line(t, "workspace-move", "Change workspace", false).on_press(State::change_workspace),
        );
    }
    if s.target.thread.is_none() {
        for (name, on) in [
            (
                if s.local() {
                    "Local checkout"
                } else {
                    "Server checkout"
                },
                false,
            ),
            ("New worktree", true),
        ] {
            list = list.child(
                line(t, format!("worktree-{on}"), name, s.draft.worktree == on)
                    .on_press(move |s: &mut State| s.draft.worktree = on),
            );
        }
        if s.draft.worktree {
            list = list
                .child(
                    text_input(&s.draft.base, TextStyle::new(13., 430.))
                        .key("base")
                        .label("Base branch")
                        .w_full()
                        .color(t.ink)
                        .placeholder("Base branch (optional)", t.muted)
                        .h(36.)
                        .padding(8.)
                        .single_line()
                        .radius(8.)
                        .border(1., t.line)
                        .on_edit(|s: &mut State| &mut s.draft.base),
                )
                .child(
                    text_input(&s.draft.branch, TextStyle::new(13., 430.))
                        .key("branch")
                        .label("New branch")
                        .w_full()
                        .color(t.ink)
                        .placeholder("New branch (optional)", t.muted)
                        .h(36.)
                        .padding(8.)
                        .single_line()
                        .radius(8.)
                        .border(1., t.line)
                        .on_edit(|s: &mut State| &mut s.draft.branch),
                );
        }
    }
    list.child(t.primary("done", "Done").on_press(close))
}

fn rewind(s: &State, t: Theme, mut list: El) -> El {
    let Some(preview) = s.rewind.as_ref().and_then(|r| r.preview.as_ref()) else {
        return list.child(label(
            "Checking the conversation and workspace…",
            13.,
            480.,
            t.muted,
        ));
    };
    let boundary = if preview.turn_count == 0 {
        "the beginning".to_owned()
    } else {
        format!("turn {}", preview.turn_count)
    };
    let description = if preview.files.is_empty() {
        preview.text.clone()
    } else {
        format!("{}\n{}", preview.text, preview.files.join(", "))
    };
    list=list.gap(11.)
        .child(label(&description,13.5,520.,t.ink).w_full().wrap().max_lines(3).padding(10.).radius(7.).fill(t.side))
        .child(label(format!("Rewind to {boundary}. This removes the selected message and everything after it. The message and its attachments will be added to your draft."),13.,450.,t.ink).w_full().wrap());
    if let Some(reason) = s.rewind_blocked() {
        return list
            .child(label(reason, 13., 500., t.warning).w_full().wrap())
            .child(t.button("rewind-close", "Close").on_press(close));
    }
    if let Some(mode) = preview.restore {
        let edits = s.restoring_over_edits();
        let title = match mode {
            crate::rewind::Restore::Files => "Rewind and restore files",
            crate::rewind::Restore::Repositories => "Rewind and restore repositories",
        };
        let warning = if edits {
            "Save or discard your editor changes before restoring files."
        } else {
            "Restoring files replaces later changes in this worktree, including your own edits."
        };
        list = list
            .child(label(warning, 13., 480., t.warning).w_full().wrap())
            .child(
                t.button("restore-files", title)
                    .w_full()
                    .border(1., t.line)
                    .disabled(edits)
                    .on_press(|s: &mut State| s.confirm_rewind(true)),
            );
    }
    list.child(
        row()
            .w_full()
            .gap(8.)
            .child(spacer())
            .child(t.button("cancel-rewind", "Cancel").on_press(close))
            .child(
                t.primary("keep-files", "Rewind and keep files")
                    .on_press(|s: &mut State| s.confirm_rewind(false)),
            ),
    )
}

pub(super) fn view(s: &State, t: Theme, width: f32, height: f32) -> El {
    let panel = if s.connections.login.is_some() {
        Panel::SshLogin
    } else {
        s.panel
    };
    let (title, placeholder) = match panel {
        Panel::Private => (super::private_input::title(s), None),
        Panel::SshLogin => ("SSH authentication", None),
        Panel::Models => ("Choose a model", Some("Search providers and models")),
        Panel::Traits => ("Model options", None),
        Panel::Commands => ("Commands and skills", Some("Search commands and skills")),
        Panel::Access => ("Permissions", None),
        Panel::Settings => ("Settings", None),
        Panel::Providers => ("Providers", None),
        Panel::Network => ("Network access", None),
        Panel::Cli => ("Command line", None),
        Panel::Editors => ("Open in", None),
        Panel::OpenLink => ("Open link", None),
        Panel::Incoming => ("Review link", None),
        Panel::Capture => ("Window capture", None),
        Panel::Projects => (s.projects_form.page.title(), None),
        Panel::Move => (super::moves::title(s), None),
        Panel::Peers => (super::peers::title(s), None),
        Panel::Tasks => (s.tasks.page.title(), None),
        Panel::Devices => ("Device access", None),
        Panel::Connections => ("Connections", None),
        Panel::Project => ("Open project", Some("Absolute path to a folder")),
        Panel::Attachment => ("Attachment", None),
        Panel::Rewind => ("Edit from here?", None),
        Panel::SaveAttachment => ("Save attachment", Some("Absolute path for a new file")),
        Panel::SavePlan => (
            "Save plan",
            Some(if s.export.local {
                "Absolute path for a new file"
            } else {
                "Path relative to the workspace"
            }),
        ),
        Panel::Attach => ("Attach a file", Some("Absolute path to a file")),
        Panel::Rename => ("Rename thread", Some("Thread title")),
        Panel::RenameProject => ("Project settings", Some("Project name")),
        Panel::Workspace => ("Workspace", None),
        Panel::Actions => ("Thread actions", None),
        Panel::Organize => (s.library.organizer.page.title(), None),
        Panel::Quit => ("Unsaved changes", None),
        Panel::Palette => ("Commands and threads", Some("Search commands and threads")),
        Panel::Closed => return el(),
    };
    let mut content = col()
        .key("panel")
        .role("dialog")
        .a11y_modal()
        .label(title)
        .w(if matches!(panel, Panel::Peers | Panel::Move) {
            538f32
        } else if matches!(panel, Panel::Providers | Panel::Tasks) {
            632f32
        } else if panel == Panel::Capture && s.capture.preview.is_some() {
            680f32
        } else if panel == Panel::Attachment {
            760f32
        } else {
            480f32
        }
        .min(width - 36.))
        .max_h(height * 0.78)
        .padding(14.)
        .radius(15.)
        .fill(t.surface)
        .border(1., t.line)
        .gap(9.)
        .child(
            row()
                .w_full()
                .center_y()
                .pl(7.)
                .child(label(title, 15., 620., t.ink))
                .child(spacer())
                .child(t.tool("close-panel", "Close", &ic::CLOSE).on_press(close)),
        );
    if matches!(
        panel,
        Panel::Private
            | Panel::SshLogin
            | Panel::Connections
            | Panel::Devices
            | Panel::Capture
            | Panel::Projects
            | Panel::Move
            | Panel::Peers
            | Panel::Tasks
            | Panel::Network
            | Panel::Cli
            | Panel::Editors
            | Panel::OpenLink
            | Panel::SavePlan
            | Panel::Incoming
            | Panel::Organize
    ) {
        content = content.modal_tx(true, close).on_escape(close);
    } else if panel == Panel::Providers {
        content = content
            .modal_tx(true, close)
            .on_escape(State::provider_back);
    }
    if let Some(placeholder) = placeholder {
        content = content.child(
            text_input(&s.field, TextStyle::new(14., 450.))
                .key("panel-field")
                .label(placeholder)
                .single_line()
                .h(40.)
                .w_full()
                .color(t.ink)
                .placeholder(placeholder, t.muted)
                .px(12.)
                .radius(8.)
                .border(1., t.line)
                .fill(t.bg)
                .on_edit(|s: &mut State| &mut s.field)
                .on_submit(submit),
        );
    }
    let list = col().w_full().gap(3.);
    let list = match panel {
        Panel::Private => super::private_input::view(s, t, list),
        Panel::SshLogin => super::connections::login(s, t, list),
        Panel::Models => models(s, t, list),
        Panel::Traits => super::catalog::traits(s, t, list),
        Panel::Commands => super::catalog::commands(s, t, list),
        Panel::Access => access(s, t, list),
        Panel::Settings => settings(s, t, list),
        Panel::Providers => super::providers::view(s, t, list),
        Panel::Network => super::network::view(s, t, list),
        Panel::Cli => super::cli::view(s, t, list),
        Panel::Editors => super::editors::view(s, t, list),
        Panel::OpenLink => super::links::enter(s, t, list),
        Panel::Incoming => super::links::view(s, t, list),
        Panel::SavePlan => super::plans::save(s, t, list),
        Panel::Capture => super::capture::view(s, t, list, height),
        Panel::Projects => super::projects::view(s, t, list),
        Panel::Move => super::moves::view(s, t, list),
        Panel::Peers => super::peers::view(s, t, list),
        Panel::Tasks => super::tasks::view(s, t, list),
        Panel::Devices => super::devices::view(s, t, list),
        Panel::Connections => super::connections::view(s, t, list),
        Panel::Workspace => workspace(s, t, list),
        Panel::Actions => actions(s, t, list),
        Panel::Organize => super::organize::view(s, t, list),
        Panel::Palette => palette(s, t, list),
        Panel::Rewind => rewind(s, t, list),
        Panel::Quit => {
            let saving = s.editors().any(|(_, f)| f.saving());
            let mut list = list.child(label(
                if saving {
                    "Waiting for files to finish saving."
                } else {
                    "Closing will discard your edits to these files."
                },
                13.,
                450.,
                t.muted,
            ));
            for (host, f) in s.editors().filter(|(_, f)| f.dirty() || f.saving()) {
                list =
                    list.child(label(format!("{host} / {}", f.path), 13., 520., t.ink).truncate());
            }
            list.child(
                row()
                    .w_full()
                    .pt(8.)
                    .gap(6.)
                    .child(spacer())
                    .child(t.button("cancel-quit", "Keep working").on_press(close))
                    .child(
                        t.primary(
                            "discard-quit",
                            if s.windows.closing && s.windows.detached() {
                                "Discard and close"
                            } else {
                                "Discard and quit"
                            },
                        )
                        .disabled(saving)
                        .on_press(State::discard_and_close),
                    ),
            )
        }
        Panel::Project if !s.local() => list
            .child(
                label(
                    format!("Choose a folder on {}", s.environment_name()),
                    13.,
                    480.,
                    t.muted,
                )
                .w_full()
                .wrap(),
            )
            .child(t.primary("open", "Open project").on_press(submit))
            .child(super::projects::create(s, t)),
        Panel::Project => list
            .child(
                t.button("choose-folder", "Browse folders")
                    .on_press(State::pick_project),
            )
            .child(t.primary("open", "Open project").on_press(submit))
            .child(super::projects::create(s, t)),
        Panel::Attachment | Panel::SaveAttachment => super::media::view(s, t, list, height),
        Panel::Attach => list.child(t.primary("attach", "Attach").on_press(submit)),
        Panel::Rename => list.child(t.primary("save", "Save").on_press(submit)),
        Panel::RenameProject => {
            let Some(p) = s.project() else {
                return el();
            };
            let mut list = list.child(t.primary("save", "Rename project").on_press(submit));
            for (key, name, update) in [
                (
                    "project-pin",
                    if p.pinned {
                        "Unpin project"
                    } else {
                        "Pin project"
                    },
                    json!({"action":"project","projectId":p.id,"pinned":!p.pinned}),
                ),
                (
                    "project-archive",
                    if p.archived {
                        "Restore project"
                    } else {
                        "Archive project"
                    },
                    json!({"action":"project","projectId":p.id,"archived":!p.archived}),
                ),
            ] {
                list = list.child(line(t, key, name, false).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.command(update.clone());
                        close(s, tx);
                    },
                ));
            }
            list
        }
        Panel::Closed => return el(),
    };
    content = content.child(
        col()
            .key(if panel == Panel::Providers {
                s.provider_settings.scroll_key()
            } else if panel == Panel::Organize {
                s.library.organizer.page.title()
            } else if panel == Panel::Projects {
                s.projects_form.page.title()
            } else if panel == Panel::Move {
                super::moves::title(s)
            } else if panel == Panel::Tasks {
                s.tasks.page.title()
            } else if panel == Panel::Peers {
                super::peers::title(s)
            } else if panel == Panel::Devices {
                super::devices::scroll_key(&s.devices.page)
            } else if panel == Panel::Network && s.network.change.is_some() {
                "confirm-network"
            } else {
                "panel-scroll"
            })
            .w_full()
            .shrink()
            .max_h((height * 0.78 - 131.).max(120.))
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(list),
    );
    if panel == Panel::Tasks
        && (s.tasks.page != crate::tasks::Page::List
            || s.tasks.message.is_some()
            || s.tasks.error.is_some())
    {
        content = content.child(super::tasks::footer(s, t))
    }
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .child(
            el().key("scrim")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(Color::BLACK.alpha(0.33))
                .on_press(close),
        )
        .child(content)
}
