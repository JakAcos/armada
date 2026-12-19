#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod activation;
mod activity;
mod alerts;
mod annotations;
mod attachments;
mod browser;
mod capture;
mod catalog;
mod checkpoints;
mod cli;
mod completion;
mod connections;
mod context;
mod devices;
mod editors;
mod file_links;
mod files;
mod forge;
mod imports;
mod library;
mod links;
mod media;
mod moves;
mod network;
mod peers;
mod pictures;
mod plans;
mod preferences;
mod private_input;
mod profile;
mod projects;
mod protocol;
mod providers;
mod queue;
mod reports;
mod review;
mod rewind;
mod shell;
mod state;
mod tasks;
mod terminal;
mod transport;
mod ui;
mod windows;
mod workflows;

use files::Mode;
use rune::{App, AppSpec, Key, KeyEvent, Tx};
use state::Tool;
use state::{Panel, State};
use std::time::Duration;
use transport::Transport;

fn shortcuts(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    if let Some(direction) = shell::zoom_key(key) {
        s.zoom(direction);
        return true;
    }
    if shell::fullscreen(key) {
        tx.toggle_full_screen();
        return true;
    }
    if s.connections.login.is_some() {
        if key.key == Key::Escape || key.is_command('q') {
            s.answer_ssh(false);
            if key.is_command('q') {
                tx.request_quit();
            }
            return true;
        }
        return false;
    }
    if s.panel == Panel::Private {
        if key.key == Key::Escape || key.is_command('q') {
            s.dismiss_private(tx);
            if key.is_command('q') && !s.private_input.saving() {
                tx.request_quit();
            }
            return true;
        }
        return s.private_input.saving();
    }
    if s.panel == Panel::Markup && key.mods.primary() && key.key == Key::Enter {
        s.submit_page();
        return true;
    }
    if s.panel == Panel::Comment && key.mods.primary() && key.key == Key::Enter {
        s.submit_comment();
        return true;
    }
    if s.panel == Panel::Workflows {
        return s.workflow_keys(key, tx);
    }
    if s.panel == Panel::Tasks {
        if s.tasks.pending.is_some() {
            return true;
        }
        if key.key == Key::Escape {
            s.task_back(tx);
            return true;
        }
        if key.is_command('q') {
            tx.request_quit();
            return true;
        }
        if key.is_command('s') && s.tasks.page == tasks::Page::Edit {
            s.review_task();
            return true;
        }
        return key.mods.primary() && !['a', 'c', 'v', 'x', 'z'].iter().any(|c| key.is_command(*c));
    }
    if matches!(
        s.panel,
        Panel::Incoming
            | Panel::OpenLink
            | Panel::Imports
            | Panel::Preferences
            | Panel::Report
            | Panel::SavePlan
            | Panel::Comment
            | Panel::Markup
            | Panel::Peers
            | Panel::Move
            | Panel::Projects
            | Panel::Capture
    ) {
        if s.imports.busy() {
            if key.key == Key::Escape {
                s.imports.queue.clear();
            }
            return true;
        }
        if s.panel == Panel::Imports && key.mods.primary() && key.key == Key::Enter {
            s.start_imports(tx);
            return true;
        }
        if s.export.pending.is_some()
            || s.report.pending.is_some()
            || s.peers.pending.is_some()
            || s.moves.pending.is_some()
            || s.projects_form.pending.is_some()
        {
            return true;
        }
        if key.key == Key::Escape && !s.inbox.busy() && !s.connections.switching() {
            s.close_panel();
            tx.focus("composer", false);
            return true;
        }
        if key.is_command('q') {
            tx.request_quit();
            return true;
        }
        return s.inbox.busy()
            || s.connections.switching()
            || (key.mods.primary()
                && !['a', 'c', 'v', 'x', 'z'].iter().any(|c| key.is_command(*c)));
    }
    if s.panel == Panel::Providers && key.key == Key::Escape {
        s.provider_back(tx);
        return true;
    }
    if s.network.saving.is_some() || s.cli.saving() {
        return true;
    }
    if s.panel == Panel::Editors && key.mods.primary() && key.key == Key::Enter {
        if let Some(id) = s.preferred_editor.clone()
            && s.editors.reply.choices.iter().any(|choice| choice.id == id)
        {
            s.launch_editor(&id);
        }
        return true;
    }
    if key.mods.shift && key.is_command('n') && s.target.thread.is_some() {
        s.open_thread_window(tx);
        return true;
    }
    if s.panel == Panel::Closed
        && let Some(child) = s.windows.child(&s.target)
        && (['/', 'u', 'j', '`', 'd', 'p', 'm', 'g']
            .iter()
            .any(|c| key.is_command(*c))
            || key.is_command('b') && (key.mods.shift || key.mods.alt)
            || key.is_command('f') && !key.mods.alt
            || key.mods.alt && key.is_command('o')
            || key.mods.shift && ['r', 's', 'o', 'e'].iter().any(|c| key.is_command(*c)))
        && !(key.mods.alt && key.is_command('p'))
    {
        let key = key.clone();
        child.open();
        child.focus();
        child.update(move |s, tx| {
            shortcuts(s, &key, tx);
        });
        return true;
    }
    if let Some(main) = s.windows.main() {
        if key.is_command('k')
            || key.mods.shift && key.is_command('u')
            || key.is_command(',')
            || key.is_command('b') && !key.mods.shift && !key.mods.alt
            || key.is_command('o') && !key.mods.shift && !key.mods.alt
            || key.mods.alt && (key.is_command('n') || key.is_command('w'))
            || (key.mods.alt && key.is_command('f'))
            || (key.is_command('l') && (key.mods.shift || key.mods.alt))
            || (key.mods.alt && key.is_command('p'))
        {
            let key = key.clone();
            main.open();
            main.focus();
            main.update(move |s, tx| {
                shortcuts(s, &key, tx);
            });
            return true;
        }
        if key.is_command('w')
            && s.panel == Panel::Closed
            && s.tools.active.is_none()
            && s.terminal.pane().is_none()
        {
            tx.request_user_close();
            return true;
        }
    }
    if s.browser_shortcut(key, tx) {
        return true;
    }
    if key.mods.alt && !key.mods.shift && key.is_command('r') {
        s.show_forge(forge::Kind::Pulls, tx);
    } else if key.mods.alt && !key.mods.shift && key.is_command('i') {
        s.show_forge(forge::Kind::Issues, tx);
    } else if s.panel == Panel::Closed
        && s.tools.active == Some(Tool::Forge)
        && (key.is_command('w')
            || key.key == Key::Escape && !s.library.find.open && !s.search.focused)
    {
        s.forge_back(tx);
    } else if key.mods.shift && key.is_command('b') && s.thread().is_some() {
        s.toggle_browser(tx);
    } else if key.mods.alt && !key.mods.shift && key.is_command('u') {
        s.show_capture();
    } else if key.mods.alt && key.is_command('w') {
        s.show_workflows();
    } else if key.mods.alt && key.is_command('t') {
        s.show_tasks();
    } else if key.mods.alt && key.is_command('n') {
        s.new_project(tx);
    } else if key.mods.alt && key.is_command('o') {
        s.change_workspace(tx);
    } else if key.mods.alt && key.is_command('m') && s.can_move() {
        s.show_move();
    } else if key.mods.alt && key.is_command('p') {
        s.show_providers();
    } else if key.mods.alt && key.mods.shift && key.is_command('l') {
        s.show_peers();
    } else if key.mods.alt && key.is_command('l') {
        s.show_devices();
    } else if key.mods.shift && key.is_command('l') {
        s.show_connections();
    } else if s.panel == Panel::Attachment && key.is_command('s') {
        s.choose_destination(tx);
    } else if key.is_command('u') && key.mods.shift {
        s.open_link_panel(tx);
    } else if key.is_command('u') && !key.mods.shift && s.can_attach() {
        s.pick_attachments(tx);
    } else if key.is_command('`') || (key.is_command('j') && !key.mods.shift) {
        s.toggle_terminal(tx);
    } else if s.project().is_some() && key.mods.shift && !key.mods.alt && key.is_command('e') {
        s.show_editors(s.external_file());
    } else if s.project().is_some() && key.mods.shift && key.is_command('g') {
        s.show_review(review::Page::Branches, tx);
    } else if s.thread().is_some() && key.mods.shift && key.is_command('r') {
        s.toggle_relations(tx);
    } else if s.tools.active == Some(Tool::Relations) && key.is_command('w') {
        s.hide_tools(tx);
    } else if s.thread().is_some() && key.mods.shift && key.is_command('d') {
        s.toggle_checkpoints(tx);
    } else if s.tools.active == Some(Tool::Checkpoints) && key.is_command('w') {
        s.hide_tools(tx);
    } else if s.project().is_some() && !key.mods.shift && key.is_command('d') {
        s.toggle_review(tx);
    } else if s.panel == Panel::Closed
        && key.mods.shift
        && key.is_command('i')
        && s.tools.active == Some(Tool::Files)
        && s.files.mode == Mode::Edit
    {
        s.comment_file(tx);
    } else if s.project().is_some() && key.is_command('p') {
        s.show_files(Mode::Find, tx);
    } else if s.project().is_some() && key.mods.shift && key.is_command('f') {
        s.show_files(Mode::Search, tx);
    } else if s.tools.active.is_some() && key.mods.alt && key.is_command('e') {
        s.tools.maximized = !s.tools.maximized;
    } else if s.project().is_some() && key.mods.alt && key.is_command('b') {
        if s.tools.active.is_some() {
            s.hide_tools(tx);
        } else {
            s.toggle_files(tx);
        }
    } else if s.tools.active == Some(Tool::Review) && key.is_command('w') {
        if s.review.file.is_some() {
            s.leave_patch();
        } else {
            s.hide_tools(tx);
        }
    } else if s.tools.active == Some(Tool::Files)
        && s.files.mode == Mode::Edit
        && key.is_command('s')
    {
        if key.mods.shift {
            s.show_files(Mode::SaveAs, tx);
        } else {
            s.save_file(None);
        }
    } else if s.tools.active == Some(Tool::Files) && key.is_command('w') {
        if s.files.mode == Mode::Edit {
            s.close_file(tx);
        } else {
            s.hide_tools(tx);
        }
    } else if key.is_command('/') && s.project().is_some() {
        s.toggle(Panel::Commands);
        tx.focus("panel-field", false);
    } else if key.is_command('m') && key.mods.shift && s.project().is_some() {
        s.toggle(Panel::Traits);
    } else if key.is_command('n') {
        s.new_thread(s.target.project.clone(), tx);
    } else if key.mods.shift && key.is_command('o') && s.thread().is_some() {
        s.organize();
    } else if key.mods.shift && key.is_command('s') && s.thread().is_some() {
        s.snooze_menu();
    } else if key.is_command('o') {
        s.pick_project(tx);
    } else if key.is_command('k') {
        s.toggle(Panel::Palette);
        tx.focus("panel-field", false);
    } else if key.is_command('b') {
        s.toggle_sidebar(tx);
    } else if key.is_command(',') {
        s.toggle(Panel::Settings);
    } else if key.is_command('f') && key.mods.alt {
        s.open_search(tx);
    } else if key.is_command('f') {
        s.show_find(tx);
    } else if key.is_command('g') && s.library.find.open {
        s.next_hit(key.mods.shift);
    } else if key.key == Key::Escape && s.panel == Panel::Closed && s.library.find.open {
        s.clear_find();
        tx.focus("composer", false);
    } else if key.key == Key::Escape && s.search.focused {
        s.search.clear();
        tx.focus("composer", false);
    } else if key.is_command('w') && s.panel == Panel::Closed {
        tx.request_user_close();
    } else if key.is_command('q') {
        tx.request_quit();
    } else if key.key == Key::Escape {
        if s.panel == Panel::Closed
            && s.tools.active == Some(Tool::Relations)
            && s.library.links.peer.is_some()
        {
            s.close_linked(tx);
            return true;
        }
        if s.panel == Panel::Closed && s.tools.active == Some(Tool::Relations) && s.related_back() {
            return true;
        }
        if s.panel == Panel::Closed && s.tools.active == Some(Tool::Review) {
            if s.review.confirmation.take().is_some() {
                s.read_review();
                return true;
            }
            if s.review.file.is_some() {
                s.leave_patch();
                return true;
            }
        }
        if s.panel == Panel::Closed && s.tools.active.is_some() {
            s.hide_tools(tx);
            return true;
        }
        s.close_panel();
        s.error = None;
        tx.focus("composer", false);
    } else {
        return false;
    }
    true
}

fn spec() -> AppSpec<State> {
    let mut spec = AppSpec::new("Armada", (1260., 820.), State::default, ui::view);
    spec.min_size = Some((720., 510.));
    spec.on_key = Some(shortcuts);
    spec.poll = Some(|s, now, tx| {
        s.sync_paths();
        s.save_if_changed(now, tx);
        s.update_library(now, tx)
            | s.open_requested_workspace(tx)
            | s.next_link(tx)
            | s.devices.expire(now)
            | s.alerts.expire(now)
            | s.browser.tick(now, tx)
            | s.refresh_resized_view(now)
            | s.markup.as_mut().is_some_and(|note| note.expire(now))
            | s.terminal.search_tick(now, tx)
    });
    spec
}

fn main() {
    rune::url_schemes([
        "armada",
        "t3code",
        "t3code-dev",
        "t3code-nightly",
        "t3code-beta",
        "http",
        "https",
    ]);
    if !cfg!(debug_assertions) && !rune::single_instance("com.jakacos.armada") {
        return;
    }
    let mut state = State::load_profile();
    state.document_args(rune::LaunchArgs::new(
        std::env::args_os().skip(1).collect(),
        std::env::current_dir().ok(),
    ));
    let placement = state.placement();
    let mut app = shell::menu(App::new(spec()), false)
        .with_state(state)
        .on_open_url(State::receive_url)
        .on_open_files(State::receive_files)
        .on_open_args(|s, launch, _| s.document_args(launch))
        .on_power(|s, event, _| {
            if matches!(event, rune::PowerEvent::DidWake { .. }) && s.transport.is_some() {
                s.command(serde_json::json!({"action":"connections","request":{"type":"resume"}}));
            }
        })
        .on_placement(State::moved)
        .on_focus(State::focus_changed);
    if let Some(placement) = placement {
        app = app.window_placement(placement);
    }
    let handle = app.handle();
    app.on_ready(move |_| {
        let session = handle.clone();
        handle.update(move |s, _| {
            if s.transport.is_none() {
                s.alerts.register(session.clone(), false);
                match Transport::start(session, s.target.environment.clone()) {
                    Ok(transport) => {
                        s.transport = Some(transport);
                        s.restore_capture();
                    }
                    Err(error) => {
                        s.connection = "offline".into();
                        s.error = Some(format!("Could not start Node. {error}"))
                    }
                }
            }
        });
    })
    .on_close_request(State::close_requested)
    .on_quit_request(State::quit_requested)
    .on_quit_cleanup(Duration::from_secs(9), |s, cleanup, _| {
        s.alerts.dismiss_all();
        let transport = s.transport.take();
        let save = s.finish_profile();
        std::thread::spawn(move || {
            save();
            if let Some(transport) = transport {
                transport.shutdown();
            }
            cleanup.finish();
        });
    })
    .run();
}
