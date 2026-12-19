use super::{Pane, Terminal, screen::Screen};
use crate::state::State;
use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Direction, Point, Side},
    selection::{Selection, SelectionType},
    term::search::{Match, RegexIter, RegexSearch},
};
use rune::{Key, KeyEvent, TextEdit, Tx, WakeKey};

const LIMIT: usize = 10000;
const SEARCH: WakeKey = WakeKey::new(7);

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub field: TextEdit,
    query: String,
    due: Option<f64>,
    matches: Vec<Match>,
    index: usize,
    pub stale: bool,
    more: bool,
    invalid: bool,
}

impl Find {
    pub fn label(&self) -> String {
        if self.field.text.is_empty() {
            String::new()
        } else if self.due.is_some() || self.query != self.field.text {
            "Searching".into()
        } else if self.invalid {
            "Shorten your search".into()
        } else if self.matches.is_empty() {
            "No matches".into()
        } else {
            format!(
                "{} of {}{}",
                self.index + 1,
                self.matches.len(),
                if self.more { "+" } else { "" }
            )
        }
    }

    fn scan(&mut self, screen: &Screen) {
        self.query.clone_from(&self.field.text);
        self.due = None;
        self.stale = false;
        self.matches.clear();
        self.index = 0;
        self.more = false;
        self.invalid = false;
        if self.query.is_empty() {
            return;
        }
        if self.query.len() > 4096 {
            self.invalid = true;
            return;
        }
        let text = regex_syntax::escape(&self.query);
        let Ok(mut needle) = RegexSearch::new(&format!("(?i:{text})")) else {
            self.invalid = true;
            return;
        };
        let term = &screen.term;
        // Start at the prompt so a repeated character cannot allocate a result for every cell.
        let found = RegexIter::new(
            Point::new(term.bottommost_line(), term.last_column()),
            Point::new(term.topmost_line(), Column(0)),
            Direction::Left,
            term,
            &mut needle,
        );
        self.matches.extend(found.take(LIMIT + 1));
        if self.matches.len() > LIMIT {
            self.more = true;
            self.matches.pop();
        }
        self.matches.reverse();
        self.index = self.matches.len().saturating_sub(1);
    }
}

impl Screen {
    fn select_range(&mut self, start: Point, end: Point) {
        let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
        selection.update(end, Side::Right);
        self.term.selection = Some(selection);
    }

    pub(super) fn select_all(&mut self) {
        self.select_range(
            Point::new(self.term.topmost_line(), Column(0)),
            Point::new(self.term.bottommost_line(), self.term.last_column()),
        );
    }
}

impl Pane {
    fn search(&mut self, step: Option<bool>) {
        let find = &mut self.find;
        let changed = find.due.is_some() || find.query != find.field.text;
        let previous = self
            .screen
            .term
            .selection
            .as_ref()
            .and_then(|selection| selection.to_range(&self.screen.term))
            .map(|range| range.start);
        if changed || find.stale {
            find.scan(&self.screen);
        }
        let count = find.matches.len();
        if count == 0 {
            self.screen.term.selection = None;
            return;
        }
        if !changed && let Some(back) = step {
            let index = previous.map_or(count, |point| {
                find.matches
                    .partition_point(|m| *m.start() < point || (!back && *m.start() == point))
            });
            find.index = if back {
                (index + count - 1) % count
            } else {
                index % count
            };
        }
        let selected = &find.matches[find.index];
        self.screen.term.scroll_to_point(*selected.start());
        self.screen.select_range(*selected.start(), *selected.end());
    }
}

impl Terminal {
    pub fn search_tick(&mut self, now: f64, tx: &mut Tx) -> bool {
        let Some(pane) = self.pane_mut().filter(|pane| pane.find.open) else {
            return false;
        };
        let find = &mut pane.find;
        if find.query != find.field.text && find.due.is_none() {
            find.due = Some(now + 0.08);
            tx.wake_at_key(SEARCH, now + 0.08);
        }
        if find.due.is_some_and(|due| due <= now) {
            pane.search(None);
            return true;
        }
        false
    }
}

pub fn shortcut(key: &KeyEvent, letter: char) -> bool {
    key.is_command(letter)
        && !key.mods.alt
        && if cfg!(target_os = "macos") {
            key.mods.logo && !key.mods.ctrl && !key.mods.shift
        } else {
            key.mods.ctrl && !key.mods.logo && key.mods.shift
        }
}

impl State {
    pub fn show_terminal_find(&mut self, tx: &mut Tx) {
        if let Some(pane) = self.terminal.pane_mut() {
            pane.find.open = true;
            pane.find.field.set_selection(0, pane.find.field.text.len());
            tx.focus("terminal-find", false);
        }
    }

    pub fn close_terminal_find(&mut self, tx: &mut Tx) {
        if let Some(pane) = self.terminal.pane_mut() {
            if !pane.find.matches.is_empty() {
                pane.screen.term.selection = None;
            }
            pane.find = Find::default();
        }
        self.terminal.focus(tx);
    }

    pub fn step_terminal_find(&mut self, back: bool, tx: &mut Tx) {
        if let Some(pane) = self.terminal.pane_mut() {
            pane.search(Some(back));
            tx.focus("terminal-find", false);
        }
    }

    pub fn terminal_find_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key == Key::Escape {
            self.close_terminal_find(tx);
        } else if key.key == Key::Enter || key.is_command('g') {
            self.step_terminal_find(key.mods.shift, tx);
        } else if shortcut(key, 'f') {
            self.show_terminal_find(tx);
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::screen::Grid;

    #[test]
    fn literal_matches_cross_wraps_and_advance_after_scrollback_changes() {
        let mut pane = Pane::new("thread".into(), "sh".into());
        pane.screen.update(
            Some(Grid::new(12, 3)),
            "first release.[2]\r\nreleaseX2\r\nlast RELEASE.[2]\r\nshell",
            true,
        );
        pane.find.field = TextEdit::new("release.[2]");
        pane.search(None);
        assert_eq!(pane.find.label(), "2 of 2");
        assert_eq!(
            pane.screen.term.selection_to_string().unwrap(),
            "RELEASE.[2]"
        );
        pane.search(Some(false));
        assert_eq!(pane.find.label(), "1 of 2");
        assert_eq!(
            pane.screen.term.selection_to_string().unwrap(),
            "release.[2]"
        );
        assert!(pane.screen.term.grid().display_offset() > 0);
        pane.screen.update(None, "\r\nRelease.[2]", false);
        pane.find.stale = true;
        pane.search(Some(true));
        assert_eq!(pane.find.label(), "3 of 3");
        assert_eq!(
            pane.screen.term.selection_to_string().unwrap(),
            "Release.[2]"
        );
        pane.find.field = TextEdit::new("absent");
        pane.search(None);
        assert_eq!(pane.find.label(), "No matches");
        assert!(pane.screen.term.selection.is_none());
    }
}
