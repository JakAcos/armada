#![forbid(unsafe_code)]
mod protocol;
mod state;
mod terminal;
mod transport;
mod ui;

use rune::{App, AppSpec, Key, KeyEvent, Tx};
use state::{Panel, State};
use std::time::Duration;
use transport::Transport;

fn shortcuts(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.is_command('`') || (key.is_command('j') && !key.mods.shift) {
        s.toggle_terminal(tx);
    } else if key.is_command('n') {
        s.new_thread(s.target.project.clone(), tx);
    } else if key.is_command('o') {
        s.pick_project(tx);
    } else if key.is_command('k') {
        s.toggle(Panel::Palette);
        tx.focus("panel-field", false);
    } else if key.is_command('b') {
        s.sidebar = !s.sidebar;
    } else if key.is_command(',') {
        s.toggle(Panel::Settings);
    } else if key.is_command('f') {
        s.sidebar = true;
        tx.focus("search", false);
    } else if key.is_command('q') {
        tx.quit();
    } else if key.key == Key::Escape {
        s.panel = Panel::Closed;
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
    spec
}

fn main() {
    let app = App::new(spec());
    let handle = app.handle();
    app.on_ready(move |_| {
        let session = handle.clone();
        handle.update(move |s, _| {
            if s.transport.is_none() {
                match Transport::start(session) {
                    Ok(transport) => s.transport = Some(transport),
                    Err(error) => {
                        s.connection = "offline".into();
                        s.error = Some(format!("Could not start Node. {error}"))
                    }
                }
            }
        });
    })
    .on_quit_cleanup(Duration::from_secs(9), |s, cleanup, _| {
        let transport = s.transport.take();
        std::thread::spawn(move || {
            if let Some(transport) = transport {
                transport.shutdown();
            }
            cleanup.finish();
        });
    })
    .run();
}
