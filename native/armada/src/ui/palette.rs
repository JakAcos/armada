use super::*;
use crate::{keybindings::Command, review::Page as Review, shell::Zoom};
use std::borrow::Cow;

#[derive(Clone)]
enum Action {
    Run(fn(&mut State, &mut Tx)),
    Panel(Panel),
    Review(Review),
    Files(Mode),
    Zoom(Zoom),
    Thread(String),
    Bot(String),
    Script(String),
}
impl Action {
    fn run(self, s: &mut State, tx: &mut Tx) {
        match self {
            Self::Run(f) => f(s, tx),
            Self::Panel(panel) => {
                s.toggle(panel);
                if matches!(
                    panel,
                    Panel::Project | Panel::Models | Panel::Commands | Panel::Attach
                ) {
                    tx.focus("panel-field", false)
                }
            }
            Self::Review(page) => s.show_review(page, tx),
            Self::Files(mode) => s.show_files(mode, tx),
            Self::Zoom(action) => {
                s.close_panel();
                s.zoom(action);
            }
            Self::Thread(id) => s.select_thread(id, tx),
            Self::Bot(id) => {
                s.close_panel();
                s.open_bot(&id, tx);
            }
            Self::Script(id) => {
                s.close_panel();
                s.run_project_script(id, tx);
            }
        }
    }
}

struct Choice<'a> {
    key: Cow<'static, str>,
    title: Cow<'a, str>,
    action: Action,
    score: u8,
}

fn bound(key: &str) -> Option<Command> {
    Some(match key {
        "palette-new-thread" => Command::NewThread,
        "palette-sidebar" => Command::Sidebar,
        "palette-copy-link" => Command::CopyLink,
        "palette-find" => Command::Find,
        "palette-popout" => Command::Popout,
        "palette-preview" => Command::Preview,
        "palette-models" => Command::Models,
        "palette-diff" => Command::Review,
        "palette-branches" => Command::Branches,
        "palette-find-file" => Command::Files,
        "palette-search" => Command::Search,
        "palette-terminal" => Command::Terminal,
        "palette-usage" => Command::Usage,
        _ => return None,
    })
}

fn score(query: &str, title: &str, aliases: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let title = title.to_lowercase();
    if title == query {
        Some(0)
    } else if title.starts_with(query) {
        Some(1)
    } else if title.contains(query) {
        Some(2)
    } else if query
        .split_whitespace()
        .all(|word| title.contains(word) || aliases.contains(word))
    {
        Some(3)
    } else {
        None
    }
}

fn choices<'a>(s: &'a State) -> Vec<Choice<'a>> {
    use Action::Run;
    let query = s.field.text.trim().to_lowercase();
    let mut rows: Vec<Choice<'a>> = Vec::new();
    let mut add = |key: &'static str, title: &'static str, aliases: &str, action: Action| {
        if let Some(score) = score(&query, title, aliases) {
            rows.push(Choice {
                key: Cow::Borrowed(key),
                title: Cow::Borrowed(title),
                action,
                score,
            });
        }
    };
    let here = !s.popped();
    let thread = s.thread();
    let project = s.project().is_some();
    if project && s.workspace.operate {
        add(
            "palette-new-thread",
            "New thread",
            "chat conversation",
            Run(|s, tx| s.new_thread(s.target.project.clone(), tx)),
        );
    }
    if s.local() {
        add(
            "palette-open-folder",
            "Open project",
            "folder",
            Run(|s, tx| {
                s.close_panel();
                s.pick_project(tx);
            }),
        );
    }
    if s.recovery.gave_up() {
        add(
            "palette-restart-server",
            "Restart local server",
            "reconnect retry offline backend",
            Run(|s, tx| {
                s.close_panel();
                s.retry_server(tx);
            }),
        );
    }
    if here && s.server_update_actionable() {
        let failed = s
            .selected_environment_id()
            .is_some_and(|id| s.server_updates.failure(id).is_some());
        add(
            "palette-server-update",
            if failed {
                "Retry server update"
            } else {
                "Update server"
            },
            "upgrade version outdated t3 environment",
            Run(|s, _| s.start_server_update()),
        );
    }
    add(
        "palette-sidebar",
        "Toggle sidebar",
        "show hide",
        Run(|s, tx| {
            s.close_panel();
            s.toggle_sidebar(tx);
        }),
    );
    if !s.windows.detached() {
        add(
            "palette-new-bot",
            "New bot",
            "create agent assistant",
            Run(|s, tx| s.new_bot(tx)),
        );
        if s.current_bot().is_some() {
            add(
                "palette-bot-settings",
                "Bot settings",
                "agent assistant machines projects instructions remove",
                Run(|s, tx| {
                    let id = s.current_bot().map(|(bot, _)| bot.id.clone());
                    s.show_bot(id, tx);
                }),
            );
        }
    }
    if s.project_destination(&crate::projects::Page::Create) {
        add(
            "palette-create-project",
            "New project",
            "create",
            Run(State::new_project),
        );
    }
    if s.can_change_workspace() {
        add(
            "palette-project-move",
            "Change workspace",
            "move thread to project folder scratch promote",
            Run(State::change_workspace),
        );
    }
    add(
        "palette-link",
        "Open link",
        "paste url armada",
        Run(State::open_link_panel),
    );
    if let Some(thread) = thread {
        add(
            "palette-copy-link",
            "Copy thread link",
            "",
            Run(|s, _| s.copy_thread_link()),
        );
        if here && s.workspace.operate && !thread.archived {
            add(
                "palette-organize",
                "Tags and groups",
                "organize",
                Run(|s, _| s.organize()),
            );
            if thread.can_snooze || thread.snoozed_until.is_some() {
                add(
                    "palette-snooze",
                    "Snooze or wake thread",
                    "",
                    Run(|s, _| s.snooze_menu()),
                );
            }
        }
        if here {
            add(
                "palette-links",
                "Related conversations",
                "side chats forks subagents merge back",
                Run(|s, _| s.show_relations()),
            );
            add(
                "palette-find",
                "Find in conversation",
                "",
                Run(State::show_find),
            );
        }
    }
    add(
        "search-threads",
        "Search threads and messages",
        "",
        Run(State::open_search),
    );
    add(
        "palette-pulls",
        "Pull requests",
        "PRs merge requests review stack checks source control",
        Run(|s, tx| s.show_forge(crate::forge::Kind::Pulls, tx)),
    );
    add(
        "palette-issues",
        "Issues",
        "tracker assigned mentions source control",
        Run(|s, tx| s.show_forge(crate::forge::Kind::Issues, tx)),
    );
    add(
        "palette-import",
        "Import projects and threads",
        "agent history codex claude pi sessions conversations onboarding",
        Run(State::show_imports),
    );
    if s.carry_over_offered() {
        add(
            "palette-carry-over",
            "Bring over T3 Code data",
            "import migrate copy history settings keybindings electron desktop",
            Run(|s, tx| {
                s.close_panel();
                s.ask_carry_over(tx);
            }),
        );
    }
    add(
        "palette-usage",
        "Usage",
        "cost tokens spend limits quota rate billing models",
        Run(|s, _| s.show_usage()),
    );
    add(
        "palette-themes",
        "Theme",
        "appearance colors color scheme palette dark light mode custom",
        Run(|s, _| s.show_themes()),
    );
    add(
        "palette-mcp-servers",
        "MCP servers",
        "mcp tools servers agents gateway model context protocol",
        Run(|s, _| s.show_mcp_servers()),
    );
    add(
        "palette-storage",
        "Storage",
        "storage cleanup delete worktrees browser artifacts rotated logs disk space database retention",
        Run(|s, _| s.show_storage()),
    );
    add(
        "palette-diagnostics",
        "Diagnostics",
        "diagnostics processes signal kill stop cpu memory resource history traces spans failures slow server health",
        Run(|s, _| s.show_diagnostics()),
    );
    add(
        "palette-keybindings",
        "Keyboard shortcuts",
        "keybindings hotkeys keys bind rebind",
        Run(|s, _| s.show_keybindings()),
    );
    add(
        "palette-preferences",
        "Server settings",
        "preferences access updates worktrees devices sleep compaction permissions branch merge instructions",
        Run(State::show_preferences),
    );
    add(
        "palette-workflows",
        "Workflows",
        "runs inbox questions definitions",
        Run(|s, _| s.show_workflows()),
    );
    add(
        "palette-tasks",
        "Scheduled tasks",
        "automations webhooks",
        Run(|s, _| s.show_tasks()),
    );
    add(
        "palette-capture",
        "Window capture",
        "screenshot snapshot global shortcut",
        Run(|s, _| s.show_capture()),
    );
    if s.can_attach() {
        add(
            "palette-attach",
            "Attach files",
            "",
            Run(State::pick_attachments),
        );
        add(
            "palette-attach-path",
            "Attach a file by path",
            "",
            Action::Panel(Panel::Attach),
        );
    }
    if here && s.workspace.operate && thread.is_some() && !s.busy() {
        add(
            "palette-restart-session",
            "Restart agent session",
            "",
            Run(|s, _| s.thread_action("restartSession")),
        );
    }
    add(
        "palette-providers",
        "Providers",
        "settings accounts sign in models configure",
        Run(|s, _| s.show_providers()),
    );
    add(
        "palette-connections",
        "Connections",
        "pair remote environment",
        Run(|s, _| s.show_connections()),
    );
    if thread.is_some_and(|t| !t.archived) {
        let title = if here {
            "Open thread in a new window"
        } else {
            "Show thread window"
        };
        add(
            "palette-popout",
            title,
            "pop out thread open in new window",
            Run(State::open_thread_window),
        );
    }
    if s.can_move() {
        add(
            "palette-move",
            "Move to another machine",
            "transfer conversation handoff",
            Run(|s, _| s.show_move()),
        );
    }
    if s.workspace.peer_support {
        add(
            "palette-peers",
            "Linked machines",
            "link environment agent peer",
            Run(|s, _| s.show_peers()),
        );
    }
    add(
        "palette-devices",
        "Device access",
        "pair permissions authorized clients revoke",
        Run(|s, _| s.show_devices()),
    );
    if here && project && (!s.local() || s.workspace.operate) {
        add(
            "palette-open-workspace",
            "Open workspace in editor",
            "file manager",
            Run(|s, _| s.show_editors(false)),
        );
        if s.external_file() {
            add(
                "palette-open-file",
                "Open file in editor",
                "reveal",
                Run(|s, _| s.show_editors(true)),
            );
        }
    }
    if s.local() {
        add(
            "palette-cli",
            "Command line",
            "t3 cli install path",
            Run(|s, _| s.show_cli()),
        );
        add(
            "palette-network",
            "Network access",
            "lan tailscale serve",
            Run(|s, _| s.show_network()),
        );
    }
    if here && thread.is_some() && s.browser.available {
        add(
            "palette-preview",
            "Browser preview",
            "web page local server",
            Run(State::show_browser),
        );
    }
    if s.local() {
        add(
            "palette-browser",
            "Open in browser",
            "",
            Run(|s, _| s.open_client()),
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
        if here || matches!(panel, Panel::Project | Panel::Settings) {
            add(key, title, "", Action::Panel(panel))
        }
    }
    if here && project {
        if thread.is_some() {
            add(
                "palette-checkpoints",
                "Thread changes and checkpoints",
                "",
                Run(|s, _| s.show_checkpoints(crate::checkpoints::Page::All)),
            );
        }
        add(
            "palette-diff",
            "Review changes",
            "diff",
            Action::Review(Review::Changes),
        );
        add(
            "palette-history",
            "Commit history",
            "",
            Action::Review(Review::History),
        );
        add(
            "palette-branches",
            "Switch or create branch",
            "",
            Action::Review(Review::Branches),
        );
        add(
            "palette-files",
            "Browse files",
            "",
            Action::Files(Mode::Browse),
        );
        add(
            "palette-find-file",
            "Find file",
            "",
            Action::Files(Mode::Find),
        );
        add(
            "palette-search",
            "Search in files",
            "",
            Action::Files(Mode::Search),
        );
        if s.workspace.writable {
            add(
                "palette-create",
                "Create file",
                "",
                Action::Files(Mode::New),
            );
        }
        if !thread.is_some_and(|t| t.archived) {
            add(
                "palette-terminal",
                "Toggle terminal",
                "",
                Run(State::toggle_terminal),
            );
        }
    }
    if s.project_scripts_here() && (s.project_scripts.writable || !s.project_scripts().is_empty()) {
        add(
            "palette-project-actions",
            "Project actions",
            "scripts run add edit t3.json",
            Run(|s, _| s.show_project_scripts()),
        );
    }
    add("palette-zoom-in", "Zoom in", "", Action::Zoom(Zoom::In));
    add("palette-zoom-out", "Zoom out", "", Action::Zoom(Zoom::Out));
    add(
        "palette-zoom-reset",
        "Actual size (reset zoom)",
        "",
        Action::Zoom(Zoom::Reset),
    );
    add(
        "fullscreen",
        "Toggle full screen",
        "fullscreen",
        Run(|s, tx| {
            s.close_panel();
            tx.toggle_full_screen();
        }),
    );
    if s.can_run_project_scripts() {
        for script in s.project_scripts() {
            let title = format!("Run action: {}", script.name);
            if let Some(score) = score(&query, &title, "script") {
                rows.push(Choice {
                    key: Cow::Owned(format!("palette-action-{}", script.id)),
                    title: Cow::Owned(title),
                    action: Action::Script(script.id.clone()),
                    score,
                });
            }
        }
    }
    for bot in s.bots.list.iter().filter(|_| !s.windows.detached()) {
        if let Some(score) = score(&query, &bot.name, "bot") {
            rows.push(Choice {
                key: Cow::Owned(format!("jump-bot-{}", bot.id)),
                title: Cow::Borrowed(&bot.name),
                action: Action::Bot(bot.id.clone()),
                score,
            });
        }
    }
    for thread in s
        .workspace
        .threads
        .iter()
        .filter(|t| !t.hidden && s.bot_folder(&t.project_id).is_none())
    {
        let title = if thread.title.is_empty() {
            "Untitled thread"
        } else {
            &thread.title
        };
        if let Some(score) = score(&query, title, "") {
            rows.push(Choice {
                key: Cow::Owned(format!("jump-{}", thread.id)),
                title: Cow::Borrowed(title),
                action: Action::Thread(thread.id.clone()),
                score,
            });
        }
    }
    if !query.is_empty() {
        rows.sort_by_key(|row| row.score)
    }
    rows
}

pub(super) fn keys(s: &State) -> Vec<String> {
    choices(s)
        .into_iter()
        .map(|item| item.key.into_owned())
        .collect()
}
pub(super) fn submit(s: &mut State, tx: &mut Tx) {
    let action = choices(s)
        .into_iter()
        .enumerate()
        .find(|(index, item)| picker::highlighted(s, *index, &item.key))
        .map(|(_, item)| item.action);
    if let Some(action) = action {
        action.run(s, tx)
    }
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let choices = choices(s);
    if choices.is_empty() {
        return list
            .child(label("No matching commands or threads", 13., 460., t.muted).padding(10.));
    }
    let mut separated = false;
    for (index, item) in choices.into_iter().enumerate() {
        let selected = picker::highlighted(s, index, &item.key);
        let kind = match item.action {
            Action::Thread(_) => Some("Thread"),
            Action::Bot(_) => Some("Bot"),
            _ => None,
        };
        let is_thread = kind.is_some();
        let shortcut = bound(&item.key).and_then(|command| s.keybindings.label(command));
        if is_thread && s.field.text.trim().is_empty() && !separated {
            list = list.child(t.separator().key("palette-threads"));
            separated = true;
        }
        let mut button = row()
            .key(item.key.into_owned())
            .role("button")
            .label(item.title.to_string())
            .focusable(true)
            .w_full()
            .h(36.)
            .gap(8.)
            .px(10.)
            .center_y()
            .radius(7.)
            .fill(if selected { t.tint } else { Color::TRANSPARENT })
            .hover_fill(if selected { t.tint } else { t.hover })
            .child(
                label(
                    item.title,
                    13.5,
                    if selected { 570. } else { 480. },
                    if selected { t.accent } else { t.ink },
                )
                .grow(1.)
                .shrink()
                .truncate(),
            );
        if let Some(kind) = kind {
            button = button.child(label(kind, 11.5, 470., t.muted).key("kind"));
        }
        if let Some(shortcut) = shortcut {
            button = button.child(label(shortcut, 11.5, 470., t.muted).key("shortcut"));
        }
        if selected {
            button = button.child(label("Enter", 11.5, 540., t.accent).key("enter"));
        }
        list = list.child(
            button.on_press(move |s: &mut State, tx: &mut Tx| item.action.clone().run(s, tx)),
        );
    }
    list
}
