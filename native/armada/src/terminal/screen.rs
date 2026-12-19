use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{Config, Osc52, TermMode, cell::Flags, color::Colors},
    vte::ansi::{Color, NamedColor, Processor, Rgb},
};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
}

impl Grid {
    pub fn new(cols: usize, rows: usize) -> Self {
        Self {
            cols: cols.clamp(2, 1000),
            rows: rows.clamp(1, 500),
        }
    }
}

impl Dimensions for Grid {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Replies(Sender<Event>);

impl EventListener for Replies {
    fn send_event(&self, event: Event) {
        if matches!(
            event,
            Event::PtyWrite(_) | Event::TextAreaSizeRequest(_) | Event::ColorRequest(..)
        ) {
            let _ = self.0.send(event);
        }
    }
}

pub struct View {
    pub top: i32,
    pub left: usize,
    pub rows: usize,
    pub cols: usize,
}

pub struct Screen {
    pub term: Term<Replies>,
    pub size: Grid,
    pub viewport: Option<Grid>,
    top: Option<usize>,
    left: Option<usize>,
    parser: Processor,
    replies: Receiver<Event>,
}

impl Screen {
    pub fn new(size: Grid) -> Self {
        let (tx, replies) = mpsc::channel();
        let config = Config {
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        Self {
            term: Term::new(config, &size, Replies(tx)),
            size,
            viewport: None,
            top: None,
            left: None,
            parser: Processor::new(),
            replies,
        }
    }

    pub fn update(&mut self, size: Option<Grid>, data: &str, reset: bool) -> Vec<String> {
        let size = size.map_or(self.size, |g| Grid::new(g.cols, g.rows));
        if reset {
            *self = Self {
                viewport: self.viewport,
                ..Self::new(size)
            };
        } else if size != self.size {
            self.term.resize(size);
            self.size = size;
        }
        self.parser.advance(&mut self.term, data.as_bytes());
        // Replaying a snapshot must not send old device replies to the current process.
        self.replies
            .try_iter()
            .filter_map(|event| {
                if reset {
                    return None;
                }
                match event {
                    Event::PtyWrite(text) => Some(text),
                    Event::TextAreaSizeRequest(format) => Some(format(WindowSize {
                        num_cols: size.cols as u16,
                        num_lines: size.rows as u16,
                        cell_width: 8,
                        cell_height: 18,
                    })),
                    Event::ColorRequest(index, format) => {
                        Some(format(palette(self.term.colors(), index)))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    pub fn mode(&self, mode: TermMode) -> bool {
        self.term.mode().intersects(mode)
    }

    // A read-only viewer cannot resize the owner's PTY. Keep its grid intact and pan locally.
    pub fn view(&self) -> View {
        let viewport = self.viewport.unwrap_or(self.size);
        let rows = viewport.rows.min(self.size.rows);
        let cols = viewport.cols.min(self.size.cols);
        let grid = self.term.grid();
        let cursor = grid.cursor.point;
        let top = if grid.display_offset() > 0 {
            -(grid.display_offset() as i32)
        } else {
            self.top
                .unwrap_or_else(|| (cursor.line.0.max(0) as usize + 1).saturating_sub(rows))
                .min(self.size.rows - rows) as i32
        };
        let left = self
            .left
            .unwrap_or_else(|| (cursor.column.0 + 1).saturating_sub(cols))
            .min(self.size.cols - cols);
        View {
            top,
            left,
            rows,
            cols,
        }
    }

    fn set_top(&mut self, top: i32) {
        let offset = self.term.grid().display_offset() as i32;
        self.term
            .scroll_display(Scroll::Delta(-top.min(0) - offset));
        let max = (self.size.rows - self.view().rows) as i32;
        self.top = (top < max).then_some(top.max(0) as usize);
    }

    pub fn scroll(&mut self, lines: i32) {
        self.set_top(self.view().top - lines);
    }

    pub fn pan(&mut self, columns: i32) {
        let view = self.view();
        self.left = Some(
            (view.left as i32 - columns).clamp(0, (self.size.cols - view.cols) as i32) as usize,
        );
    }

    pub fn reveal(&mut self, point: Point) {
        let view = self.view();
        if point.line.0 < view.top || point.line.0 >= view.top + view.rows as i32 {
            self.set_top(point.line.0 - (view.rows / 2) as i32);
        }
        if point.column.0 < view.left || point.column.0 >= view.left + view.cols {
            self.left = Some(point.column.0.saturating_sub(view.cols / 3));
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.left = None;
        self.top = None;
        self.term.selection = None;
        self.term.scroll_display(Scroll::Bottom);
    }

    pub fn selected_output(&self) -> Option<(usize, usize, String)> {
        let selected = self.term.selection.as_ref()?.to_range(&self.term)?;
        // Alacritty copies cells hidden by SGR 8, including concealed output in scrollback.
        let grid = self.term.grid();
        for row in selected.start.line.0..=selected.end.line.0 {
            let line = Line(row);
            let start = if selected.is_block || line == selected.start.line {
                selected.start.column.0
            } else {
                0
            };
            let end = if selected.is_block || line == selected.end.line {
                selected.end.column.0
            } else {
                self.size.cols - 1
            };
            let start = if grid[line][Column(start)]
                .flags
                .contains(Flags::WIDE_CHAR_SPACER)
            {
                start.saturating_sub(1)
            } else {
                start
            };
            if (start..=end).any(|column| grid[line][Column(column)].flags.contains(Flags::HIDDEN))
            {
                return None;
            }
        }
        let row = |line: Line| {
            self.term
                .history_size()
                .saturating_add_signed(line.0 as isize)
                + 1
        };
        let text = self
            .term
            .selection_to_string()
            .filter(|text| !text.is_empty())?;
        Some((row(selected.start.line), row(selected.end.line), text))
    }

    pub fn select(&mut self, x: f32, row: usize, clicks: u32, start: bool) {
        let view = self.view();
        let line = view.top + row.min(view.rows - 1) as i32;
        let point = Point::new(
            Line(line),
            Column(view.left + (x as usize).min(view.cols - 1)),
        );
        let side = if x.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        if start {
            let ty = match clicks {
                2 => SelectionType::Semantic,
                3.. => SelectionType::Lines,
                _ => SelectionType::Simple,
            };
            self.term.selection = Some(Selection::new(ty, point, side));
        } else if let Some(selection) = &mut self.term.selection {
            selection.update(point, side);
        }
    }
}

pub fn color(colors: &Colors, value: Color) -> Rgb {
    match value {
        Color::Spec(rgb) => rgb,
        Color::Indexed(i) => palette(colors, i.into()),
        Color::Named(i) => palette(colors, i as usize),
    }
}

fn palette(colors: &Colors, i: usize) -> Rgb {
    const BASE: [u32; 16] = [
        0x1a1e26, 0xff767e, 0x8bd9a2, 0xebca82, 0x8bb0ff, 0xcba0f6, 0x74d1da, 0xd1d7e0, 0x8590a2,
        0xff939a, 0xb4efab, 0xffdf9a, 0xa7c6ff, 0xe0bafc, 0xa6ebed, 0xf6f7fa,
    ];
    let from_hex = |v: u32| Rgb {
        r: (v >> 16) as u8,
        g: (v >> 8) as u8,
        b: v as u8,
    };
    if i <= NamedColor::DimForeground as usize
        && let Some(rgb) = colors[i]
    {
        return rgb;
    }
    match i {
        0..=15 => from_hex(BASE[i]),
        16..=231 => {
            let v = i - 16;
            let channel = |n: usize| [0, 95, 135, 175, 215, 255][n % 6];
            Rgb {
                r: channel(v / 36),
                g: channel(v / 6),
                b: channel(v),
            }
        }
        232..=255 => {
            let c = (8 + (i - 232) * 10) as u8;
            Rgb { r: c, g: c, b: c }
        }
        257 => from_hex(0x151820),
        259..=266 => from_hex(BASE[i - 259]),
        _ => from_hex(0xe1e5ed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_observers_follow_the_prompt_without_resizing_the_pty() {
        let mut screen = Screen::new(Grid::new(16, 5));
        screen.viewport = Some(Grid::new(8, 2));
        screen.update(None, "start\r\nsecond\r\nthird\r\nfourth\r\nprompt", false);
        let selected = |screen: &mut Screen, row| {
            screen.select(0., row, 1, true);
            screen.select(5.9, row, 1, false);
            screen.term.selection_to_string().unwrap()
        };
        assert_eq!(selected(&mut screen, 1), "prompt");
        screen.scroll(3);
        assert_eq!(selected(&mut screen, 1), "second");
        screen.scroll(-3);
        assert_eq!(selected(&mut screen, 1), "prompt");
        screen.update(None, "\r\n0123456789abc", false);
        assert_eq!(selected(&mut screen, 1), "6789ab");
        assert_eq!(screen.selected_output(), Some((6, 6, "6789ab".to_owned())));
        screen.pan(5);
        assert_eq!(selected(&mut screen, 1), "123456");
        screen.reveal(Point::new(Line(-1), Column(0)));
        assert_eq!(selected(&mut screen, 1), "second");
        assert_eq!(screen.selected_output(), Some((2, 2, "second".to_owned())));
        assert_eq!(screen.size, Grid::new(16, 5));

        screen.update(None, "\x1b[2J\x1b[Hok\x1b[8mhide\x1b[0m", true);
        screen.viewport = None;
        assert_eq!(selected(&mut screen, 0), "okhide");
        assert!(screen.selected_output().is_none());
    }

    #[test]
    fn redraws_progress_and_only_answers_live_cursor_queries() {
        let mut screen = Screen::new(Grid::new(12, 3));
        assert!(
            screen
                .update(None, "queued\rready!\x1b[6n", true)
                .is_empty()
        );
        assert_eq!(screen.update(None, "\x1b[6n", false), ["\x1b[1;7R"]);
        screen.select(0., 0, 1, true);
        screen.select(5.9, 0, 1, false);
        assert_eq!(screen.term.selection_to_string().as_deref(), Some("ready!"));
        screen.update(None, "\x1b[?2004h\x1b[?1049hother", false);
        assert!(screen.mode(TermMode::ALT_SCREEN));
        screen.update(None, "\x1b[?1049l\x1b[H\x1b[2J\x1b[3J", false);
        assert!(!screen.mode(TermMode::ALT_SCREEN));
        assert!(screen.mode(TermMode::BRACKETED_PASTE));
        assert_eq!(screen.term.grid()[Line(0)][Column(0)].c, ' ');
    }
}
