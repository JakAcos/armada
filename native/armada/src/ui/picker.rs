use super::*;
use crate::tasks::Page;
use rune::{Key, KeyEvent};

fn task(s: &State) -> bool {
    s.panel == Panel::Tasks && s.tasks.page == Page::Model
}

fn cursor(s: &mut State) -> &mut Option<String> {
    if task(s) {
        &mut s.tasks.model_key
    } else {
        &mut s.picker_key
    }
}

fn scroll(s: &State) -> &'static str {
    if task(s) {
        Page::Model.title()
    } else if s.panel == Panel::Imports {
        "imports-scroll"
    } else if s.panel == Panel::Preferences {
        "preferences-scroll"
    } else {
        "panel-scroll"
    }
}

pub(super) fn highlighted(s: &State, index: usize, key: &str) -> bool {
    let selection = if task(s) {
        &s.tasks.model_key
    } else {
        &s.picker_key
    };
    selection
        .as_deref()
        .map_or(index == 0, |selected| selected == key)
}

pub(super) fn changed(s: &mut State, tx: &mut Tx) {
    if s.panel == Panel::Imports {
        s.imports.shown = crate::imports::PAGE;
    }
    if s.panel == Panel::Preferences {
        s.preferences.warning = None;
    }
    if matches!(
        s.panel,
        Panel::Palette | Panel::Models | Panel::Commands | Panel::Preferences | Panel::Imports
    ) || task(s)
    {
        *cursor(s) = None;
        tx.scroll_to_y(scroll(s), 0.);
    }
}

pub(super) fn navigate(s: &mut State, key: &KeyEvent, tx: &mut Tx) -> bool {
    if s.panel == Panel::Imports
        && (key.key == Key::Escape || (key.mods.primary() && key.key == Key::Enter))
    {
        return crate::shortcuts(s, key, tx);
    }
    if !matches!(key.key, Key::Up | Key::Down)
        || key.mods.primary()
        || key.mods.alt
        || key.mods.shift
    {
        return false;
    }
    let mut rows = match s.panel {
        Panel::Palette => palette::keys(s),
        Panel::Commands => catalog::keys(s),
        Panel::Models => models::keys(s),
        Panel::Imports => imports::keys(s),
        Panel::Preferences => preferences::keys(s),
        _ if task(s) => models::keys(s),
        _ => return false,
    };
    if rows.is_empty() {
        return true;
    }
    let active = rows
        .iter()
        .enumerate()
        .position(|(index, key)| highlighted(s, index, key));
    let next = match (active, key.key == Key::Down) {
        (Some(i), true) => (i + 1) % rows.len(),
        (Some(i), false) => (i + rows.len() - 1) % rows.len(),
        (None, true) => 0,
        (None, false) => rows.len() - 1,
    };
    let selected = rows.swap_remove(next);
    tx.scroll_into_view_in(scroll(s), &selected);
    *cursor(s) = Some(selected);
    true
}
