use super::*;
use crate::bots::{Bot, Candidate, Form, Project, Work};
use rune::TextEdit;

pub(super) static BOT: Icon = Icon {
    name: "bot",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="8" width="16" height="12" rx="3"/><path d="M12 8V4.5M9 14h.01M15 14h.01M2 13v3M22 13v3"/><circle cx="12" cy="3.5" r="1"/></g>"#,
};

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 12.5, 450., t.muted).w_full().wrap()
}

fn heading(t: Theme, body: &str) -> El {
    label(body, 13., 620., t.ink).pt(8.).pl(2.)
}

fn status(t: Theme, attention: bool, working: bool, failed: bool, unread: bool) -> Option<El> {
    Some(if attention {
        dot(t.warning)
    } else if working {
        dot(t.ok)
    } else if failed {
        dot(t.error)
    } else if unread {
        dot(t.accent)
    } else {
        return None;
    })
}

fn work_row(s: &State, t: Theme, work: &Work) -> El {
    let selected = s.viewing(&work.environment_id, &work.thread_id);
    let mark =
        status(t, work.attention, work.working, work.failed, work.unread).unwrap_or_else(|| {
            if work.settled {
                icon(&ic::CHECK, 13.).color(t.muted)
            } else {
                el().size(5., 5.).radius(3.).fill(t.muted.alpha(0.45))
            }
        });
    let (environment, project, thread) = (
        work.environment_id.clone(),
        work.project_id.clone(),
        work.thread_id.clone(),
    );
    row()
        .key(format!(
            "bot-work-{}-{}",
            work.environment_id, work.thread_id
        ))
        .role("button")
        .focusable(true)
        .label(&work.title)
        .w_full()
        .py(5.)
        .pl(12.)
        .pr(9.)
        .gap(7.)
        .radius(8.)
        .center_y()
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .hover_fill(if selected { t.tint } else { t.hover })
        .child(el().w(14.).center().child(mark))
        .child(
            col()
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .child(
                    label(
                        &work.title,
                        12.5,
                        if selected || work.unread { 600. } else { 430. },
                        if selected { t.accent } else { t.ink },
                    )
                    .w_full()
                    .truncate(),
                )
                .child(
                    label(
                        format!("{} · {}", work.project, work.environment),
                        11.,
                        460.,
                        t.muted,
                    )
                    .w_full()
                    .truncate(),
                ),
        )
        .on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_thread_on(&environment, project.clone(), thread.clone(), tx)
        })
}

fn bot_row(s: &State, t: Theme, bot: &Bot, open: bool) -> El {
    let selected = s.viewing(&bot.environment_id, &bot.thread_id);
    let needs = bot.work.iter().filter(|w| w.attention).count() + usize::from(bot.attention);
    let working = bot.work.iter().filter(|w| w.working).count();
    let (note, tone) = if bot.missing() {
        ("Chat archived · Restart".to_owned(), t.warning)
    } else if needs > 0 {
        let verb = if needs == 1 { "needs" } else { "need" };
        (format!("{needs} {verb} you"), t.warning)
    } else if working > 0 {
        (format!("{working} working"), t.ok)
    } else {
        (bot.environment.clone(), t.muted)
    };
    let mark = if bot.missing() {
        icon(&ic::WARNING, 13.).color(t.warning)
    } else {
        status(t, bot.attention(), bot.working(), bot.failed, bot.unread)
            .unwrap_or_else(|| icon(&BOT, 15.).color(if selected { t.accent } else { t.muted }))
    };
    let id = bot.id.clone();
    let mut line = row()
        .w_full()
        .radius(8.)
        .center_y()
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .child(
            row()
                .key(format!("bot-{}", bot.id))
                .role("button")
                .focusable(true)
                .label(if bot.missing() {
                    format!("Restart {}'s chat", bot.name)
                } else {
                    format!("Open {}", bot.name)
                })
                .grow(1.)
                .shrink()
                .min_h(40.)
                .py(5.)
                .pl(12.)
                .pr(6.)
                .gap(7.)
                .radius(8.)
                .center_y()
                .hover_fill(if selected { t.tint } else { t.hover })
                .disabled(bot.missing() && s.bots.restarting())
                .child(el().w(14.).center().child(mark))
                .child(
                    col()
                        .w(0.)
                        .grow(1.)
                        .min_w(0.)
                        .child(
                            label(
                                &bot.name,
                                13.,
                                if selected || bot.unread { 640. } else { 560. },
                                if selected { t.accent } else { t.ink },
                            )
                            .w_full()
                            .truncate(),
                        )
                        .child(label(note, 11.5, 480., tone).w_full().truncate()),
                )
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_bot(&id, tx)),
        );
    if !bot.work.is_empty() {
        let id = bot.id.clone();
        line = line.child(
            row()
                .key(format!("bot-expand-{}", bot.id))
                .role("button")
                .focusable(true)
                .label(if open {
                    format!("Hide {}'s threads", bot.name)
                } else {
                    format!("Show {}'s threads", bot.name)
                })
                .help(if open { "Hide threads" } else { "Show threads" })
                .h(29.)
                .px(6.)
                .gap(3.)
                .radius(7.)
                .center_y()
                .hover_fill(t.hover)
                .child(label(bot.work.len().to_string(), 11.5, 500., t.muted))
                .child(
                    icon(
                        if open {
                            &ic::CHEVRON_UP
                        } else {
                            &ic::CHEVRON_DOWN
                        },
                        13.,
                    )
                    .color(t.muted),
                )
                .on_press(move |s: &mut State| {
                    if !s.bots.expanded.remove(&id) {
                        s.bots.expanded.insert(id.clone());
                    }
                }),
        );
    }
    line
}

fn found(work: &Work, query: &str) -> bool {
    [&work.title, &work.project, &work.environment]
        .iter()
        .any(|text| text.to_lowercase().contains(query))
}

/// The bots above the projects, or the offer to make the first one.
pub(super) fn section(s: &State, t: Theme, query: &str) -> Option<El> {
    if s.archived || (s.bots.list.is_empty() && !s.bots.ready) {
        return None;
    }
    let mut view = col().key("bots").w_full().gap(1.).child(
        row()
            .w_full()
            .h(31.)
            .pl(6.)
            .center_y()
            .child(icon(&BOT, 16.).color(t.muted))
            .child(label("Bots", 13., 600., t.ink).pl(7.).grow(1.))
            .child(
                t.tool("new-bot", "New bot", &ic::PLUS)
                    .on_press(|s: &mut State, tx: &mut Tx| s.new_bot(tx)),
            ),
    );
    if s.bots.list.is_empty() {
        if !query.is_empty() {
            return None;
        }
        return Some(
            view.child(
                col()
                    .key("first-bot")
                    .w_full()
                    .gap(8.)
                    .padding(10.)
                    .radius(9.)
                    .border(1., t.line)
                    .child(hint(
                        t,
                        "Talk to one bot. It runs the work as threads on your machines.",
                    ))
                    .child(
                        t.button("create-first-bot", "Create a bot")
                            .border(1., t.line)
                            .on_press(|s: &mut State, tx: &mut Tx| s.new_bot(tx)),
                    ),
            ),
        );
    }
    let mut any = false;
    for bot in &s.bots.list {
        let named = query.is_empty() || bot.name.to_lowercase().contains(query);
        let matching = query.is_empty() || bot.work.iter().any(|w| found(w, query));
        if !named && !matching {
            continue;
        }
        any = true;
        let open = s.bots.expanded.contains(&bot.id) || (!query.is_empty() && matching);
        view = view.child(bot_row(s, t, bot, open));
        // A folded bot still shows the thread in view, so the selection never disappears.
        let shown: Vec<_> = bot
            .work
            .iter()
            .filter(|w| {
                if open {
                    query.is_empty() || named || found(w, query)
                } else {
                    s.viewing(&w.environment_id, &w.thread_id)
                }
            })
            .collect();
        if !shown.is_empty() {
            let mut work = col()
                .key(format!("bot-work-{}", bot.id))
                .w_full()
                .pl(12.)
                .gap(1.);
            for item in shown {
                work = work.child(work_row(s, t, item));
            }
            view = view.child(work);
        }
    }
    any.then_some(view)
}

/// What the main view offers when there is no bot yet.
pub(super) fn welcome(s: &State, t: Theme) -> Option<El> {
    if !s.bots.ready || !s.bots.list.is_empty() || s.windows.detached() {
        return None;
    }
    Some(
        t.button("welcome-bot", "Create your first bot")
            .border(1., t.line)
            .on_press(|s: &mut State, tx: &mut Tx| s.new_bot(tx)),
    )
}

/// A bot's chat before its first message, in place of the suggestions for a project.
pub(super) fn empty_chat(s: &State, t: Theme) -> Option<El> {
    let (bot, true) = s.current_bot()? else {
        return None;
    };
    let names = |items: Vec<&str>| items.join(", ");
    let mut about = col().center().gap(4.);
    if !bot.projects.is_empty() {
        let projects = names(bot.projects.iter().map(|p| p.title.as_str()).collect());
        about = about.child(label(format!("Works on {projects}"), 13., 480., t.muted).wrap());
    }
    if !bot.machines.is_empty() {
        let machines = names(bot.machines.iter().map(|m| m.name.as_str()).collect());
        about = about.child(label(format!("Runs on {machines}"), 13., 480., t.muted).wrap());
    }
    let mut quick = row().center().pt(8.).gap(7.);
    for (key, name, prompt) in [
        (
            "bot-tour",
            "Tour the projects",
            "Give me a short tour of each project.",
        ),
        (
            "bot-open-work",
            "Find open work",
            "Which branches and pull requests are unfinished in these projects?",
        ),
        (
            "bot-tests",
            "Run the tests",
            "Run the tests in every project and tell me what fails.",
        ),
    ] {
        quick = quick.child(t.button(key, name).border(1., t.line).on_press(
            move |s: &mut State, tx: &mut Tx| {
                s.draft.input.insert(prompt);
                tx.focus("composer", false);
            },
        ));
    }
    Some(
        col()
            .center()
            .gap(12.)
            .child(icon(&BOT, 39.).color(t.accent))
            .child(label(&bot.name, 26., 610., t.ink))
            .child(about)
            .child(quick),
    )
}

/// Shows a bot's chat as the bot, and leads from its work back to it.
pub(super) fn crumb(s: &State, t: Theme, width: f32) -> Option<El> {
    let (bot, chat) = s.current_bot()?;
    let id = bot.id.clone();
    let wide = width > 596.;
    if chat {
        let mut crumb = row()
            .gap(5.)
            .center_y()
            .help("Bot")
            .child(icon(&BOT, 15.).color(t.accent));
        if wide {
            crumb = crumb
                .child(label("Bot", 13., 560., t.accent))
                .child(icon(&ic::CHEVRON_RIGHT, 12.).color(t.muted));
        }
        return Some(crumb);
    }
    let back = format!("Back to {}", bot.name);
    let button = if wide {
        t.chip(format!("back-to-bot-{id}"), &bot.name, &BOT)
            .label(back.clone())
            .help(back)
            .max_w(170.)
    } else {
        t.tool(format!("back-to-bot-{id}"), &back, &BOT)
    };
    let mut crumb = row()
        .gap(5.)
        .center_y()
        .child(button.on_press(move |s: &mut State, tx: &mut Tx| s.open_bot(&id, tx)));
    if width > 760.
        && let Some(project) = s.project()
    {
        crumb = crumb
            .child(icon(&ic::CHEVRON_RIGHT, 12.).color(t.muted))
            .child(
                label(&project.title, 13., 500., t.muted)
                    .max_w(160.)
                    .truncate(),
            );
    }
    if wide {
        crumb = crumb.child(icon(&ic::CHEVRON_RIGHT, 12.).color(t.muted));
    }
    Some(crumb)
}

/// Bot settings, one press away while its chat is open.
pub(super) fn header(s: &State, t: Theme, width: f32) -> Option<El> {
    if s.windows.detached() {
        return None;
    }
    let (bot, true) = s.current_bot()? else {
        return None;
    };
    let id = bot.id.clone();
    let button = if width > 760. {
        t.chip("bot-settings", "Bot settings", &SETTINGS)
    } else {
        t.tool("bot-settings", "Bot settings", &SETTINGS)
    };
    Some(button.on_press(move |s: &mut State, tx: &mut Tx| s.show_bot(Some(id.clone()), tx)))
}

pub(super) fn title(s: &State) -> &'static str {
    match &s.bots.form {
        Some(form) if !form.creating() => "Bot settings",
        _ => "New bot",
    }
}

fn check(t: Theme, on: bool, disabled: bool) -> El {
    let mut mark = el()
        .size(16., 16.)
        .radius(4.)
        .center()
        .border(1., if on { t.accent } else { t.muted })
        .opacity(if disabled { 0.45 } else { 1. });
    if on {
        mark = mark
            .fill(t.accent)
            .child(icon(&ic::CHECK_SMALL, 14.).color(t.accent_ink));
    }
    mark
}

fn machine_name<'a>(s: &'a State, form: &'a Form, id: &str) -> &'a str {
    form.options
        .as_ref()
        .and_then(|o| o.machines.iter().find(|m| m.environment_id == id))
        .map(|m| m.name.as_str())
        .or_else(|| {
            form.machines
                .iter()
                .find(|m| m.environment_id == id)
                .map(|m| m.name.as_str())
        })
        .or_else(|| s.connections.find(id).map(|h| h.label.as_str()))
        .unwrap_or("Unknown machine")
}

fn size(machine: &Candidate) -> Option<String> {
    let cpus = machine.cpus.map(|c| format!("{c:.0} CPUs"));
    let memory = machine.memory_gb.map(|m| format!("{m:.0} GB"));
    match (cpus, memory) {
        (Some(c), Some(m)) => Some(format!("{c} · {m}")),
        (c, m) => c.or(m),
    }
}

/// The repository says which one this is when the title alone does not.
fn repository<'a>(project: &'a Project, all: &[Project]) -> Option<&'a str> {
    let repository = project.repository.as_deref()?;
    let tail = repository.rsplit('/').next().unwrap_or(repository);
    let shared = all
        .iter()
        .filter(|p| p.title.eq_ignore_ascii_case(&project.title))
        .count()
        > 1;
    (shared || !tail.eq_ignore_ascii_case(&project.title)).then_some(repository)
}

fn project_row(
    s: &State,
    t: Theme,
    form: &Form,
    project: &Project,
    all: &[Project],
    key: String,
    on: bool,
) -> El {
    let mut places: Vec<&str> = project
        .places
        .iter()
        .map(|p| machine_name(s, form, &p.environment_id))
        .collect();
    places.dedup();
    let mut copy = col().w(0.).grow(1.).min_w(0.).gap(1.).child(
        row()
            .w_full()
            .gap(6.)
            .center_y()
            .child(label(&project.title, 13.5, 520., t.ink).shrink().truncate())
            .children(
                repository(project, all)
                    .map(|r| label(r, 11.5, 450., t.muted).grow(1.).shrink().truncate()),
            ),
    );
    copy = copy.child(
        label(
            if places.is_empty() {
                "Not on a connected machine".to_owned()
            } else {
                format!("On {}", places.join(", "))
            },
            11.5,
            460.,
            t.muted,
        )
        .w_full()
        .truncate(),
    );
    row()
        .key(key)
        .role("checkbox")
        .checked(on)
        .focusable(true)
        .label(format!("Use {}", project.title))
        .w_full()
        .min_h(44.)
        .py(5.)
        .px(9.)
        .gap(10.)
        .radius(7.)
        .center_y()
        .hover_fill(t.hover)
        .child(check(t, on, false))
        .child(copy)
}

fn projects(s: &State, t: Theme, form: &Form, mut list: El) -> El {
    list = list.child(heading(t, "Projects"));
    let Some(options) = &form.options else {
        return list;
    };
    for (index, project) in options.projects.iter().enumerate() {
        let on = form.chosen(project);
        list = list.child(
            project_row(
                s,
                t,
                form,
                project,
                &options.projects,
                format!("bot-project-{index}"),
                on,
            )
            .on_press(move |s: &mut State| s.toggle_bot_project(index)),
        );
    }
    for (index, project) in form.projects.iter().enumerate() {
        if options.projects.iter().any(|p| p.same(project)) {
            continue;
        }
        list = list.child(
            project_row(
                s,
                t,
                form,
                project,
                &form.projects,
                format!("bot-old-project-{index}"),
                true,
            )
            .on_press(move |s: &mut State| s.drop_bot_project(index)),
        );
    }
    if options.projects.is_empty() && form.projects.is_empty() {
        list = list.child(hint(t, "No projects on the connected machines yet.").padding(8.));
    }
    list
}

fn machines(s: &State, t: Theme, form: &Form, mut list: El) -> El {
    list = list.child(heading(t, "Machines")).child(
        hint(
            t,
            "Work goes to the first machine in this list that is not busy. If all of them are \
             busy, it goes to the one with the most free.",
        )
        .px(2.)
        .pb(4.),
    );
    let Some(options) = &form.options else {
        return list;
    };
    let count = form.machines.len();
    for (index, machine) in form.machines.iter().enumerate() {
        let id = machine.environment_id.clone();
        let known = options
            .machines
            .iter()
            .find(|m| m.environment_id == machine.environment_id);
        let detail = match known {
            Some(m) if m.access == "unlinked" => "No longer linked".to_owned(),
            Some(m) => size(m).unwrap_or_default(),
            None => "Not connected".to_owned(),
        };
        list = list.child(
            row()
                .key(format!("bot-machine-{}", machine.environment_id))
                .w_full()
                .h(40.)
                .gap(2.)
                .center_y()
                .child(
                    row()
                        .key(format!("bot-machine-use-{}", machine.environment_id))
                        .role("checkbox")
                        .checked(true)
                        .focusable(true)
                        .label(format!("Use {}", machine.name))
                        .grow(1.)
                        .shrink()
                        .h_full()
                        .px(9.)
                        .gap(10.)
                        .radius(7.)
                        .center_y()
                        .hover_fill(t.hover)
                        .child(check(t, true, false))
                        .child(label(format!("{}.", index + 1), 12.5, 520., t.muted).w(16.))
                        .child(label(&machine.name, 13.5, 520., t.ink).shrink().truncate())
                        .child(spacer())
                        .child(label(detail, 11.5, 460., t.muted).shrink().truncate())
                        .on_press(move |s: &mut State| s.toggle_bot_machine(id.clone())),
                )
                .child(
                    t.tool(
                        format!("bot-machine-up-{}", machine.environment_id),
                        "Move up",
                        &ic::CHEVRON_UP,
                    )
                    .disabled(index == 0)
                    .opacity(if index == 0 { 0.35 } else { 1. })
                    .on_press(move |s: &mut State| s.move_bot_machine(index, true)),
                )
                .child(
                    t.tool(
                        format!("bot-machine-down-{}", machine.environment_id),
                        "Move down",
                        &ic::CHEVRON_DOWN,
                    )
                    .disabled(index + 1 == count)
                    .opacity(if index + 1 == count { 0.35 } else { 1. })
                    .on_press(move |s: &mut State| s.move_bot_machine(index, false)),
                ),
        );
    }
    let mut unlinked = false;
    for machine in options.machines.iter().filter(|m| {
        !form
            .machines
            .iter()
            .any(|chosen| chosen.environment_id == m.environment_id)
    }) {
        let blocked = machine.access == "unlinked";
        unlinked |= blocked;
        let id = machine.environment_id.clone();
        let detail = if blocked {
            "Not linked".to_owned()
        } else {
            size(machine).unwrap_or_default()
        };
        list = list.child(
            row()
                .key(format!("bot-machine-use-{}", machine.environment_id))
                .role("checkbox")
                .checked(false)
                .focusable(!blocked)
                .disabled(blocked)
                .label(format!("Use {}", machine.name))
                .w_full()
                .h(40.)
                .px(9.)
                .gap(10.)
                .radius(7.)
                .center_y()
                .hover_fill(if blocked { Color::TRANSPARENT } else { t.hover })
                .child(check(t, false, blocked))
                .child(el().w(16.))
                .child(
                    label(
                        &machine.name,
                        13.5,
                        480.,
                        if blocked { t.muted } else { t.ink },
                    )
                    .shrink()
                    .truncate(),
                )
                .child(spacer())
                .child(label(detail, 11.5, 460., t.muted).shrink().truncate())
                .on_press(move |s: &mut State| s.toggle_bot_machine(id.clone())),
        );
    }
    if unlinked {
        let home = machine_name(s, form, &options.home);
        let mut note = row().w_full().gap(8.).center_y().px(2.).child(
            hint(
                t,
                format!("Only machines linked to {home} can take this bot's work."),
            )
            .w(0.)
            .grow(1.),
        );
        if s.workspace.peer_support && s.on_environment(&options.home) {
            note = note.child(
                t.button("bot-linked-machines", "Linked machines")
                    .border(1., t.line)
                    .on_press(State::show_peers),
            );
        }
        list = list.child(note);
    }
    list
}

fn home(s: &State, t: Theme, form: &Form, mut list: El) -> El {
    let Some(options) = &form.options else {
        return list.child(hint(t, "Looking at your machines…").padding(8.));
    };
    if options.home.is_empty() {
        return list;
    }
    let name = machine_name(s, form, &options.home).to_owned();
    let mut line = row()
        .w_full()
        .gap(8.)
        .center_y()
        .px(2.)
        .child(label("Lives on", 13., 620., t.ink))
        .child(label(&name, 13., 520., t.ink).shrink().truncate())
        .child(spacer());
    if form.creating() && options.homes.len() > 1 {
        line = line.child(
            t.button("bot-change-home", "Change")
                .border(1., t.line)
                .on_press(|s: &mut State| {
                    if let Some(form) = &mut s.bots.form {
                        form.choosing_home = !form.choosing_home;
                    }
                }),
        );
    }
    list = list.child(line).child(
        hint(
            t,
            if form.creating() {
                "Its chat and files stay on this machine. This cannot change later."
            } else {
                "Its chat and files stay on this machine."
            },
        )
        .px(2.),
    );
    if form.choosing_home {
        for home in &options.homes {
            let id = home.environment_id.clone();
            list = list.child(
                panels::line(
                    t,
                    format!("bot-home-{}", home.environment_id),
                    &home.name,
                    home.environment_id == options.home,
                )
                .on_press(move |s: &mut State| s.choose_bot_home(id.clone())),
            );
        }
    }
    list
}

fn access(s: &State, t: Theme, form: &Form, mut list: El) -> El {
    list = list.child(heading(t, "Permissions"));
    let here = form.home().is_some_and(|home| s.on_environment(home));
    let current = form
        .access
        .or_else(|| here.then_some(s.default_access.as_str()));
    for (id, name, text) in super::peers::ACCESS
        .into_iter()
        .filter(|(id, ..)| *id != "read-only")
    {
        let on = current == Some(id);
        list = list.child(
            row()
                .key(format!("bot-access-{id}"))
                .role("radio")
                .checked(on)
                .focusable(true)
                .label(name)
                .w_full()
                .py(6.)
                .px(10.)
                .gap(10.)
                .radius(7.)
                .center_y()
                .fill(if on { t.tint } else { Color::TRANSPARENT })
                .hover_fill(t.hover)
                .child(
                    col()
                        .w(0.)
                        .grow(1.)
                        .child(label(name, 13.5, 520., if on { t.accent } else { t.ink }))
                        .child(label(text, 12., 450., t.muted).w_full().wrap()),
                )
                .child(if on {
                    icon(&ic::CHECK, 16.).color(t.accent)
                } else {
                    el()
                })
                .on_press(move |s: &mut State| {
                    if let Some(form) = &mut s.bots.form {
                        form.access = Some(id);
                    }
                }),
        );
    }
    if current.is_none() {
        list = list.child(hint(t, "Until you choose, the home machine's default applies.").px(2.));
    }
    list
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let Some(form) = &s.bots.form else {
        return list;
    };
    let field = |value: &TextEdit, key: &'static str, name: &'static str| {
        text_input(value, TextStyle::new(14., 450.))
            .key(key)
            .label(name)
            .placeholder(name, t.muted)
            .color(t.ink)
            .fill(t.bg)
            .border(1., t.line)
            .py(9.)
            .px(10.)
            .radius(7.)
            .w_full()
    };
    let mut list = list.gap(4.).child(
        field(&form.name, "bot-name", "Name")
            .h(38.)
            .single_line()
            .on_edit_opt(|s: &mut State| s.bots.form.as_mut().map(|f| &mut f.name))
            .on_submit(|s: &mut State, _: &mut Tx| s.save_bot()),
    );
    let bot = form
        .bot
        .as_ref()
        .and_then(|id| s.bots.list.iter().find(|b| &b.id == id));
    let locked = s.bot_locked();
    if let Some(bot) = bot.filter(|b| locked && !b.missing()) {
        list = list.child(hint(
            t,
            format!(
                "This connection cannot change {}'s files on {}.",
                bot.name, bot.environment
            ),
        ));
    }
    if let Some(bot) = bot.filter(|b| b.missing() && b.writable) {
        let id = bot.id.clone();
        list = list.child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .padding(8.)
                .radius(8.)
                .fill(t.side)
                .child(icon(&ic::WARNING, 15.).color(t.warning))
                .child(
                    hint(t, "This bot's chat was archived or deleted.")
                        .w(0.)
                        .grow(1.),
                )
                .child(
                    t.button("bot-restart-chat", "Restart chat")
                        .border(1., t.line)
                        .disabled(s.bots.restarting())
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.close_panel();
                            s.open_bot(&id, tx);
                        }),
                ),
        );
    }
    list = home(s, t, form, list.child(el().h(4.)));
    if form.options.is_some() {
        list = projects(s, t, form, list);
        list = machines(s, t, form, list);
        if form.creating() {
            list = access(s, t, form, list);
        }
    }
    list = list.child(heading(t, "Instructions")).child(
        field(
            &form.instructions,
            "bot-instructions",
            "Anything the bot should know (optional)",
        )
        .h(96.)
        .wrap()
        .return_inserts_newline(true)
        .on_edit_opt(|s: &mut State| s.bots.form.as_mut().map(|f| &mut f.instructions)),
    );
    list = list.child(
        hint(
            t,
            "Saving turns on Thread groups, so the T3 Code app shows the bot and its work \
             together.",
        )
        .pt(6.)
        .px(2.),
    );
    for note in form.options.iter().flat_map(|o| &o.notes) {
        list = list.child(hint(t, note).px(2.));
    }
    list
}

/// Kept below the scrolling form, so an error and the buttons stay in view.
pub(super) fn footer(s: &State, t: Theme) -> El {
    let Some(form) = &s.bots.form else {
        return el();
    };
    let busy = form.pending.is_some();
    let locked = s.bot_locked();
    let mut footer = col().w_full().gap(6.).pt(4.);
    if form.removing {
        footer = footer.child(
            label(
                "Removing archives the bot's folder and chat. Nothing is deleted from disk.",
                12.5,
                500.,
                t.warning,
            )
            .w_full()
            .wrap()
            .px(2.),
        );
    }
    if let Some(error) = &form.error {
        footer = footer.child(
            label(error, 13., 500., t.error)
                .key("bot-error")
                .w_full()
                .wrap()
                .px(2.),
        );
    }
    let mut buttons = row().w_full().gap(6.).center_y();
    if !form.creating() {
        buttons = buttons.child(
            t.button(
                "bot-remove",
                if form.removing {
                    "Confirm remove"
                } else {
                    "Remove bot"
                },
            )
            .disabled(busy || locked)
            .opacity(if locked { 0.5 } else { 1. })
            .on_press(State::remove_bot),
        );
    }
    let blank = form.name.text.trim().is_empty() || form.home().is_none_or(str::is_empty) || locked;
    footer.child(
        buttons
            .child(spacer())
            .child(t.button("bot-cancel", "Cancel").disabled(busy).on_press(
                |s: &mut State, tx: &mut Tx| {
                    s.close_panel();
                    tx.focus("composer", false);
                },
            ))
            .child(
                t.primary(
                    "bot-save",
                    match (busy, form.creating()) {
                        (true, _) => "Saving…",
                        (false, true) => "Create bot",
                        (false, false) => "Save",
                    },
                )
                .disabled(busy || blank)
                .opacity(if blank { 0.5 } else { 1. })
                .on_press(State::save_bot),
            ),
    )
}
