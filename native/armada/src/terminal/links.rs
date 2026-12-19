use super::{Pane, screen::Screen};
use crate::{
    files::Location,
    state::{Panel, State},
};
use alacritty_terminal::{
    grid::Dimensions,
    index::{Column, Line, Point},
    term::cell::Flags,
};
use rune::{Drag, Phase, Tx};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Debug, Eq, PartialEq)]
#[serde(untagged)]
enum Hit {
    Explicit { hyperlink: String },
    Text { line: String, offset: usize },
}

#[derive(Default)]
pub struct Links {
    press: Option<Hit>,
    handling: bool,
    pending: Option<(u64, String)>,
    pub url: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    file: Option<File>,
    url: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct File {
    path: String,
    line: Option<usize>,
    column: Option<usize>,
    kind: String,
}

impl Screen {
    fn hit(&self, column: usize, row: usize) -> Option<Hit> {
        let view = self.view();
        if column >= view.cols || row >= view.rows {
            return None;
        }
        let grid = self.term.grid();
        let last = grid.last_column();
        let y = Line(view.top + row as i32);
        let column = view.left + column;
        let mut point = Point::new(y, Column(column));
        if grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) {
            point.column = Column(column.checked_sub(1)?);
        }
        let cell = &grid[point];
        if cell
            .flags
            .intersects(Flags::HIDDEN | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            return None;
        }
        if let Some(link) = cell.hyperlink() {
            let url = link.uri();
            return (1..=16384).contains(&url.len()).then(|| Hit::Explicit {
                hyperlink: url.into(),
            });
        }

        let wrapped = |line| grid[Point::new(line, last)].flags.contains(Flags::WRAPLINE);
        let mut first = y;
        while first > grid.topmost_line() && wrapped(first - 1) {
            first -= 1;
            if (y.0 - first.0) as usize * self.size.cols > 16384 {
                return None;
            }
        }

        let mut line = String::new();
        let mut offset = 0;
        for i in first.0..=grid.bottommost_line().0 {
            let current = Line(i);
            for col in 0..self.size.cols {
                let at = Point::new(current, Column(col));
                let cell = &grid[at];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                if at == point {
                    // The shared parser uses JavaScript string offsets, not bytes or grid columns.
                    offset = line.encode_utf16().count();
                }
                if cell.flags.contains(Flags::HIDDEN) {
                    line.push(' ');
                } else {
                    line.push(cell.c);
                    if let Some(extra) = cell.zerowidth() {
                        line.extend(extra);
                    }
                }
                if line.len() > 16384 {
                    return None;
                }
            }
            if !wrapped(current) {
                break;
            }
        }
        line.truncate(line.trim_end().len());
        (offset < line.encode_utf16().count()).then_some(Hit::Text { line, offset })
    }
}

impl Pane {
    pub(super) fn link_gesture(&mut self, drag: &Drag, tx: &Tx, x: f32, row: usize) -> bool {
        let mods = tx.mods();
        let enabled = mods.primary() && mods.logo != mods.ctrl && !mods.alt && !mods.shift;
        if drag.phase == Phase::Down {
            self.links.pending = None;
            self.links.handling = enabled;
            self.links.press = None;
            self.links.url = None;
            self.links.error = None;
            if enabled {
                self.links.press = self.screen.hit(x as usize, row);
            }
        }
        if !self.links.handling {
            return false;
        }
        if !enabled || drag.cancelled || drag.escaped || drag.dx.hypot(drag.dy) > 4. {
            self.links.press = None;
        }
        if drag.phase == Phase::Up {
            self.links.handling = false;
            if self.links.press.is_some() && self.screen.hit(x as usize, row) != self.links.press {
                self.links.press = None;
            }
        }
        true
    }
}

impl State {
    pub(super) fn request_terminal_link(&mut self, index: usize) {
        let Some(pane) = self.terminal.panes.get_mut(index) else {
            return;
        };
        let Some(hit) = pane.links.press.take() else {
            return;
        };
        let Some(cwd) = self.workspace_cwd().map(str::to_owned) else {
            return;
        };
        let sent = self.terminal_request("link", json!({"hit":hit,"cwd":cwd}));
        self.terminal.panes[index].links.pending = sent.map(|id| (id, cwd));
    }

    pub fn terminal_link(&mut self, reply: Reply, tx: &mut Tx) {
        let Some(pane) = self.terminal.pane_mut() else {
            return;
        };
        let Some((_, root)) = pane.links.pending.take_if(|(id, _)| *id == reply.id) else {
            return;
        };
        if self.panel != Panel::Closed || self.workspace_cwd() != Some(&root) {
            return;
        }
        if let Some(file) = reply.file {
            self.terminal.maximized = false;
            if file.kind == "directory" {
                self.switch_files();
                self.browse_directory(
                    if file.path == "." {
                        String::new()
                    } else {
                        file.path
                    },
                    tx,
                );
            } else {
                let position = file.line.map(|line| Location {
                    line,
                    column: file.column,
                });
                self.open_file(file.path, position, tx);
            }
        } else if let Some(pane) = self.terminal.pane_mut() {
            pane.links.url = reply.url;
            pane.links.error = reply.error;
        }
    }

    pub fn dismiss_terminal_link(&mut self, tx: &mut Tx) {
        if let Some(pane) = self.terminal.pane_mut() {
            pane.links = Default::default();
        }
        self.terminal.focus(tx);
    }

    pub fn launch_terminal_url(&mut self, preview: bool, tx: &mut Tx) {
        let Some(url) = self.terminal.pane_mut().and_then(|p| p.links.url.take()) else {
            return;
        };
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return;
        }
        if preview && self.browser.allowed && self.target.thread.is_some() {
            self.terminal.maximized = false;
            self.show_browser(tx);
            self.open_browser_url(&url);
        } else if !preview {
            if tx.open_url(&url).is_err() {
                self.error = Some("Could not open the web browser.".into());
            }
            self.terminal.focus(tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::screen::Grid;

    #[test]
    fn a_wrapped_click_uses_utf16_after_combining_and_double_width_cells() {
        let mut screen = Screen::new(Grid::new(10, 3));
        let line = "e\u{301} 🦀 ./report.rs:42";
        screen.update(None, line, false);
        let text = |offset| {
            Some(Hit::Text {
                line: line.into(),
                offset,
            })
        };
        assert_eq!(screen.hit(2, 0), text(3));
        assert_eq!(screen.hit(3, 0), text(3));
        assert_eq!(screen.hit(2, 1), text(13));
        screen.update(None, "\r\nsecond\r\nthird", false);
        assert_eq!(screen.hit(2, 0), text(13));
        screen
            .term
            .scroll_display(alacritty_terminal::grid::Scroll::Top);
        assert_eq!(screen.hit(2, 1), text(13));
    }

    #[test]
    fn explicit_links_end_at_the_close_marker_and_concealed_output_never_leaves_the_grid() {
        let mut screen = Screen::new(Grid::new(40, 3));
        screen.update(
            None,
            "\x1b]8;;https://example.org\x1b\\Open\x1b]8;;\x1b\\ \x1b[8mhidden\x1b[0m ./ok",
            false,
        );
        assert_eq!(
            screen.hit(0, 0),
            Some(Hit::Explicit {
                hyperlink: "https://example.org".into()
            })
        );
        assert_eq!(screen.hit(7, 0), None);
        assert_eq!(
            screen.hit(13, 0),
            Some(Hit::Text {
                line: "Open        ./ok".into(),
                offset: 13
            })
        );
        assert_eq!(screen.hit(39, 0), None);
    }
}
