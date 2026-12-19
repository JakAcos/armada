use super::*;
use crate::links::{Link, Prompt};

fn note(t: Theme, message: impl Into<String>) -> El {
    label(message, 13., 460., t.muted)
        .w_full()
        .wrap()
        .padding(7.)
}

fn warning(t: Theme, message: impl Into<String>) -> El {
    label(message, 13., 480., t.warning)
        .w_full()
        .wrap()
        .padding(7.)
}

pub(super) fn enter(s: &State, t: Theme, list: El) -> El {
    let reg = &s.inbox.registration;
    let input = text_input(&s.inbox.field, TextStyle::new(14., 450.))
        .key("open-link")
        .label("Link")
        .single_line()
        .secure()
        .placeholder("Paste a link", t.muted)
        .w_full()
        .h(40.)
        .px(10.)
        .radius(8.)
        .border(1., t.line)
        .fill(t.bg)
        .color(t.ink)
        .on_edit(|s: &mut State| &mut s.inbox.field)
        .on_submit(State::read_pasted_link);
    let hint = "Paste an Armada or T3 Code link, a pairing link, or a web address. Review it before opening.";
    let list = list
        .child(note(t, hint))
        .child(input)
        .child(
            t.primary("review-link", "Review link")
                .disabled(s.inbox.field.text.trim().is_empty())
                .on_press(State::read_pasted_link),
        )
        .child(t.separator());
    if let Some(error) = &reg.error {
        return list.child(warning(t, error));
    }
    if reg.busy {
        return list.child(note(t, "Checking link settings…"));
    }
    let Some(status) = &reg.status else {
        return list;
    };
    if let Some(handler) = &status.handler {
        if handler.is_current_app {
            return list
                .child(note(t, "This copy of Armada handles armada:// links."))
                .child(
                    t.button("unlink-app", "Stop handling links")
                        .on_press(|s: &mut State| s.change_registration(Some(false))),
                );
        }
        return list.child(note(
            t,
            format!(
                "{} handles armada:// links. You can paste them here.",
                handler.name.as_deref().unwrap_or("Another app")
            ),
        ));
    }
    if !status.can_claim || cfg!(debug_assertions) {
        return list.child(note(
            t,
            "Use the packaged app to register armada:// links on this computer.",
        ));
    }
    let hint =
        "Open armada:// links with this installation. T3 Code links keep their current handler.";
    list.child(note(t, hint)).child(
        t.button("link-app", "Handle Armada links")
            .on_press(|s: &mut State| s.change_registration(Some(true))),
    )
}

fn prompt(mut list: El, t: Theme, prompt: Option<&Prompt>) -> El {
    if let Some(p) = prompt {
        list = list
            .child(note(
                t,
                "Review the prompt below. It will be added to the draft without sending.",
            ))
            .child(
                col().w_full().padding(10.).radius(8.).fill(t.side).child(
                    label(&p.text, 14., 450., t.ink)
                        .wrap()
                        .w_full()
                        .selectable(true),
                ),
            );
        if p.hidden_characters > 0 {
            list = list.child(warning(
                t,
                "Hidden characters were removed from this prompt.",
            ));
        }
    }
    list
}

fn change_host(s: &State, t: Theme, list: El, id: &str) -> El {
    let Some(host) = s.connections.find(id).filter(|e| e.enabled) else {
        return list
            .child(warning(
                t,
                "Connect to this machine to open the conversation.",
            ))
            .child(
                t.button("connect-linked", "Manage connections")
                    .on_press(State::show_connections),
            );
    };
    let id = id.to_owned();
    list.child(
        t.primary("switch-link", format!("Switch to {}", host.name()))
            .on_press(move |s: &mut State| s.link_switch(&id)),
    )
}

fn thread(s: &State, t: Theme, list: El, thread_id: &str, append: bool) -> El {
    let Some(thread) = s.lookup_thread(thread_id) else {
        if s.inbox.lookup.is_none() {
            let id = thread_id.to_owned();
            return list
                .child(note(
                    t,
                    format!("Look for this conversation on {}?", s.environment_name()),
                ))
                .child(
                    t.primary("link-find-thread", "Look up conversation")
                        .on_press(move |s: &mut State| s.find_linked_thread(&id)),
                );
        }
        let archive = &s.library.archives;
        if !s.inbox.searched || archive.loading {
            return list.child(note(t, "Looking up the conversation…"));
        }
        if archive.data.is_some() && !archive.failed {
            return list.child(warning(
                t,
                "This conversation was not found on this server.",
            ));
        }
        return list
            .child(note(t, "This conversation may be archived."))
            .child(
                t.button("link-archive", "Check archive")
                    .on_press(State::load_archive),
            );
    };
    let id = thread.id.clone();
    let project = thread.project_id.clone();
    let text = if append {
        "Add to conversation draft"
    } else {
        "Open conversation"
    };
    list.child(note(t, &thread.title))
        .child(
            t.primary("open-thread-link", text)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.apply_link(project.clone(), Some(id.clone()), tx)
                }),
        )
}

fn scratch(s: &State, t: Theme, list: El, title: &'static str) -> El {
    if !s.workspace.operate {
        return list;
    }
    list.child(
        t.button("scratch-link", title)
            .on_press(State::link_scratch),
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    if s.inbox.count() > 1 {
        let waiting = s.inbox.count() - 1;
        list = list.child(note(
            t,
            if waiting == 1 {
                "One more link is waiting".into()
            } else {
                format!("{waiting} more links are waiting")
            },
        ));
    }
    if let Some(error) = &s.inbox.error {
        list = list.child(warning(t, error));
    }
    if s.inbox.busy() || s.connections.switching() {
        return list.child(note(t, "Preparing your workspace…"));
    }
    let Some(link) = &s.inbox.current else {
        return list;
    };
    match link {
        Link::Pair { origin, .. } => list
            .child(note(
                t,
                "Add this environment to Armada? Only pair with servers you trust.",
            ))
            .child(label(origin, 14., 580., t.ink).w_full().wrap().padding(8.))
            .child(
                t.primary("accept-pair-link", "Pair with server")
                    .on_press(State::link_pair),
            ),
        Link::Thread {
            environment_id,
            thread_id,
            linked_machine,
            prompt: body,
        } => {
            list = prompt(list, t, body.as_ref());
            if !s
                .connections
                .find(environment_id)
                .is_some_and(|host| s.selected_environment(host))
            {
                if let Some(machine) = linked_machine
                    && !s
                        .connections
                        .find(environment_id)
                        .is_some_and(|e| e.enabled)
                {
                    let where_from = if s.local() {
                        "this computer"
                    } else {
                        s.environment_name()
                    };
                    let description = format!(
                        "Read the conversation on {machine} through the link from {where_from}. Your current draft stays here."
                    );
                    return list
                        .child(note(t, description))
                        .child(
                            t.primary("read-linked", "Read conversation")
                                .on_press(State::preview_incoming_thread),
                        )
                        .child(
                            t.button("connect-linked", "Manage connections")
                                .on_press(State::show_connections),
                        );
                }
                return change_host(s, t, list, environment_id);
            }
            thread(s, t, list, thread_id, body.is_some())
        }
        Link::Draft {
            prompt: body,
            repository,
            projects,
            thread_id,
            model,
            fallback,
            review,
        } => {
            if let Some(url) = review.as_ref().or(repository.as_ref()) {
                list = list.child(note(t, url));
            }
            if let Some(model) = model {
                list = list.child(note(t, format!("Suggested model · {}", model.model)));
            }
            if *fallback {
                list = list.child(warning(
                    t,
                    "The requested model is unavailable. Review your model choice before sending.",
                ));
            }
            list = prompt(list, t, body.as_ref());
            if let Some(id) = thread_id {
                return thread(s, t, list, id, body.is_some() || review.is_some());
            }
            if repository.is_some() && projects.is_empty() {
                let message = "No checkout found here. You can add the link to a Scratch draft.";
                list = list.child(warning(t, message));
            }
            list = list.child(note(
                t,
                format!("Choose a project on {}", s.environment_name()),
            ));
            for project in s.workspace.projects.iter().filter(|p| {
                !p.archived && !p.scratch && (repository.is_none() || projects.contains(&p.id))
            }) {
                let id = project.id.clone();
                list = list.child(
                    panels::line(
                        t,
                        format!("link-project-{id}"),
                        &project.title,
                        s.target.project == id,
                    )
                    .on_press(move |s: &mut State, tx: &mut Tx| s.apply_link(id.clone(), None, tx)),
                );
            }
            scratch(s, t, list, "Use Scratch")
        }
        Link::Web { location, .. } | Link::File { path: location } => {
            let file = matches!(link, Link::File { .. });
            list = list.child(
                label(location, 14., 510., t.ink)
                    .w_full()
                    .wrap()
                    .padding(8.),
            );
            if file && !s.local() {
                return match s.connections.hosts.iter().find(|host| host.primary) {
                    Some(host) => change_host(s, t, list, &host.id),
                    None => list.child(warning(t, "Open local files on This computer.")),
                };
            }
            list = list.child(note(
                t,
                format!("Open in the browser on {}?", s.environment_name()),
            ));
            if let Some(id) = s.target.thread.clone()
                && s.browser.available
                && s.browser.allowed
            {
                list = list.child(
                    t.primary("browser-link", "Open in this conversation")
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.apply_link(s.target.project.clone(), Some(id.clone()), tx)
                        }),
                );
            }
            scratch(s, t, list, "New preview in Scratch")
        }
    }
}
