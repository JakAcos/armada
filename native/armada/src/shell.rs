use crate::keybindings::{Command, Keybindings};
use crate::state::State;
use rune::{App, Key, KeyEvent, MenuItem, Shortcut, Tx};

#[derive(Clone, Copy)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

impl Zoom {
    pub const MIN: i8 = -6;
    pub const MAX: i8 = 7;
}

impl State {
    pub fn zoom_factor(&self) -> f32 {
        1.2_f32.powf(f32::from(self.zoom_level) / 2.)
    }

    pub fn zoom(&mut self, direction: Zoom) {
        if let Some(main) = self.windows.main() {
            main.update(move |s, _| s.zoom(direction));
            return;
        }
        self.zoom_level = match direction {
            Zoom::In => (self.zoom_level + 1).min(Zoom::MAX),
            Zoom::Out => (self.zoom_level - 1).max(Zoom::MIN),
            Zoom::Reset => 0,
        };
        self.windows
            .update_appearance(self.theme, self.hide_skills, self.zoom_level);
    }
}

pub fn zoom_key(key: &KeyEvent) -> Option<Zoom> {
    if key.mods.alt {
        return None;
    }
    match key.key {
        Key::Command('=' | '+') => Some(Zoom::In),
        Key::Command('-' | '_') => Some(Zoom::Out),
        Key::Command('0') => Some(Zoom::Reset),
        _ => None,
    }
}

pub fn fullscreen(key: &KeyEvent) -> bool {
    key.key == Key::Function(11)
        || (cfg!(target_os = "macos") && key.mods.ctrl && key.is_command('f'))
}

fn command(menu: &str, title: &str, letter: char, shift: bool) -> MenuItem<State> {
    shortcut(menu, title, letter, if shift { "mod+shift" } else { "mod" })
}

fn shortcut(menu: &str, title: &str, letter: char, chord: &str) -> MenuItem<State> {
    let shortcut = format!("{chord}+{letter}")
        .parse::<Shortcut>()
        .expect("desktop menu shortcut");
    let event = KeyEvent {
        key: Key::Command(letter),
        mods: shortcut.modifiers(),
    };
    MenuItem::with_action(title, move |_, tx| tx.send_key(event.clone()))
        .menu(menu)
        .key_equivalent(shortcut)
}

// The window sees the key first, so where a binding does not apply the menu item still runs.
fn bound(menu: &str, title: &str, command: Command, keys: &Keybindings) -> MenuItem<State> {
    let item = MenuItem::with_action(title, move |s: &mut State, tx: &mut Tx| {
        s.run_command(command, tx);
    })
    .menu(menu)
    .keys_first();
    match keys.rule(command).and_then(|rule| rule.key.parse().ok()) {
        Some(shortcut) => item.key_equivalent(shortcut),
        None => item,
    }
}

pub fn items(detached: bool, keys: &Keybindings) -> Vec<MenuItem<State>> {
    let mut items = vec![
        bound("File", "New Thread", Command::NewThread, keys),
        shortcut("File", "Capture a Window…", 'u', "mod+alt"),
        shortcut("File", "New Project…", 'n', "mod+alt"),
        shortcut("File", "Change Workspace…", 'o', "mod+alt"),
        command("File", "Open Project…", 'o', false),
        command("File", "Open Link…", 'u', true),
        bound("File", "Find File…", Command::Files, keys),
        command("File", "Open in Editor…", 'e', true),
        command("File", "Save", 's', false),
        command("File", "Save As…", 's', true),
        MenuItem::separator().menu("File"),
        shortcut("File", "Scheduled Tasks…", 't', "mod+alt"),
        command("File", "Settings…", ',', false),
        MenuItem::new("Close Window", |_, tx: &mut Tx| tx.request_user_close()).menu("File"),
    ];
    if !cfg!(target_os = "macos") {
        items.extend([
            MenuItem::new("Quit Armada", |_, tx| tx.request_quit())
                .menu("File")
                .key_equivalent("mod+q".parse().expect("quit shortcut")),
            command("Edit", "Undo", 'z', false),
            command("Edit", "Redo", 'z', true),
            MenuItem::separator().menu("Edit"),
            command("Edit", "Cut", 'x', false),
            command("Edit", "Copy", 'c', false),
            command("Edit", "Paste", 'v', false),
            command("Edit", "Select All", 'a', false),
        ]);
    }
    items.extend([
        command("Edit", "Paste as Text", 'v', true),
        bound("Edit", "Find in Thread…", Command::Find, keys),
        bound("Edit", "Search in Files…", Command::Search, keys),
        bound("View", "Command Palette…", Command::Palette, keys),
        bound("View", "Toggle Sidebar", Command::Sidebar, keys),
        bound("View", "Toggle Terminal", Command::Terminal, keys),
        bound("View", "Review Changes", Command::Review, keys),
        bound("View", "Browser Preview", Command::Preview, keys),
        bound("View", "Usage", Command::Usage, keys),
        MenuItem::separator().menu("View"),
        command("View", "Actual Size", '0', false),
        command("View", "Zoom In", '=', false),
        command("View", "Zoom Out", '-', false),
        MenuItem::new("Toggle Full Screen", |_, tx| tx.toggle_full_screen())
            .menu("View")
            .key_equivalent(
                if cfg!(target_os = "macos") {
                    "ctrl+mod+f"
                } else {
                    "f11"
                }
                .parse()
                .expect("full screen shortcut"),
            ),
        bound(
            "Window",
            if detached {
                "Return to Main Window"
            } else {
                "Open Thread in New Window"
            },
            Command::Popout,
            keys,
        ),
        MenuItem::new("Minimize", |_, tx| tx.minimize()).menu("Window"),
        MenuItem::new("Maximize or Restore", |_, tx| tx.toggle_maximized()).menu("Window"),
        command("Window", "Connections…", 'l', true),
    ]);
    items
}

pub fn menu(app: App<State>, detached: bool) -> App<State> {
    items(detached, &Keybindings::default())
        .into_iter()
        .fold(app, App::menu_item)
        .on_popup_menu(|s, request, _| s.popup = Some(request))
}
