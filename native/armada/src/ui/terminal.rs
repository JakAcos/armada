use super::*;
use crate::terminal::{
    Access, Pane,
    screen::{Grid, Screen, color},
};
use alacritty_terminal::{
    index::{Column, Line, Point},
    term::cell::Flags,
    vte::ansi::{CursorShape, Rgb},
};
use rune::{Phase, Span, rich};

pub(super) static ICON: Icon = Icon {
    name: "terminal",
    view: 24.,
    body: r#"<path d="M3 4h18v16H3zM7 9l3 3-3 3m6 0h4" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static SPLIT_DOWN: Icon = Icon {
    name: "split-down",
    view: 24.,
    body: r#"<path d="M3 4h18v16H3zM3 12h18" fill="none" stroke="currentColor" stroke-width="1.7"/>"#,
};
static TRASH: Icon = Icon {
    name: "trash",
    view: 24.,
    body: r#"<path d="M4 6h16M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub(super) const LINE: f32 = 18.;

fn rgb(value: Rgb) -> Color {
    Color::srgb_u8(value.r, value.g, value.b)
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    fg: Color,
    bg: Color,
    flags: Flags,
}

impl Style {
    fn span(self, start: usize, end: usize) -> Span {
        let mut span = Span::new(start, end).color(self.fg);
        if self.bg != Color::srgb(0x151820) {
            span = span.bg(self.bg, 0.);
        }
        if self.flags.contains(Flags::BOLD) {
            span = span.bold();
        }
        if self.flags.contains(Flags::ITALIC) {
            span = span.italic();
        }
        if self.flags.intersects(Flags::ALL_UNDERLINES) {
            span = span.underline(self.fg);
        }
        span
    }
}

pub(super) fn metrics() -> (TextStyle, f32) {
    let font = TextStyle::new(13., 430.).mono().lh(LINE);
    let advance = rune::text::ascii_metrics(font)
        .map(|(advance, _, _)| advance[(b'0' - b' ') as usize])
        .filter(|n| n.is_finite() && *n > 0.)
        .unwrap_or_else(|| {
            rune::text::measure("0000000000", &[], font, None)
                .0
                .max(10.)
                / 10.
        });
    (font, advance)
}
fn screen(pane: &Pane, index: usize) -> El {
    let (font, advance) = metrics();
    let body = col()
        .key(pane.key())
        .role("textbox")
        .label("Shell input and output")
        .focusable(true)
        .h(0.)
        .min_h(0.)
        .w_full()
        .grow(1.)
        .shrink()
        .clip_x()
        .clip_y()
        .on_layout(move |s: &mut State, [_, _, w, h]| {
            if w > 0. && h > 0. {
                s.measure_terminal(
                    index,
                    Grid::new((w / advance) as usize, (h / LINE) as usize),
                );
            }
        })
        .on_key_preview(State::terminal_key)
        .on_focus_change(move |s: &mut State, focused, _| s.terminal_focus(index, focused))
        .on_paste(|s: &mut State, text, _| s.paste_terminal(text))
        .on_drag(move |s: &mut State, drag, tx| s.terminal_drag(index, drag, tx, advance, LINE))
        .on_wheel(move |s: &mut State, event, _| s.terminal_wheel(index, event, advance, LINE));
    cells(
        body,
        &pane.screen,
        font,
        advance,
        pane.status == "running",
        pane.focused,
    )
}
pub(super) fn cells(
    mut body: El,
    screen: &Screen,
    font: TextStyle,
    advance: f32,
    running: bool,
    focused: bool,
) -> El {
    let content = screen.term.renderable_content();
    let grid = screen.term.grid();
    let view = screen.view();
    for y in 0..view.rows {
        let row_index = Line(view.top + y as i32);
        let mut line = String::with_capacity(screen.size.cols);
        let mut spans = Vec::new();
        let mut current: Option<Style> = None;
        let mut start = 0;
        for x in view.left..view.left + view.cols {
            let point = Point::new(row_index, Column(x));
            let cell = &grid[point];
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let mut fg = rgb(color(content.colors, cell.fg));
            let mut bg = rgb(color(content.colors, cell.bg));
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.contains(Flags::DIM) {
                fg = fg.mix(bg, 0.38);
            }
            if content.selection.is_some_and(|range| range.contains(point)) {
                bg = Color::srgb(0x3c5487);
                fg = Color::WHITE;
            } else if point == content.cursor.point
                && content.cursor.shape != CursorShape::Hidden
                && running
            {
                bg = Color::srgb(if focused { 0xaec9ff } else { 0x646e83 });
                fg = Color::srgb(0x151820);
            }
            let style = Style {
                fg,
                bg,
                flags: cell.flags,
            };
            if current != Some(style) {
                if let Some(old) = current {
                    spans.push(old.span(start, line.len()));
                }
                start = line.len();
                current = Some(style);
            }
            if cell.flags.contains(Flags::HIDDEN) {
                line.push(' ');
            } else {
                line.push(cell.c);
                if let Some(chars) = cell.zerowidth() {
                    line.extend(chars);
                }
            }
        }
        if let Some(style) = current {
            spans.push(style.span(start, line.len()));
        }
        body = body.child(
            rich(line, spans)
                .key(format!("line-{y}"))
                .font(font)
                .h(LINE)
                .w(view.cols as f32 * advance + 1.)
                .max_lines(1),
        );
    }
    body
}

fn search(pane: &Pane, index: usize, t: Theme) -> El {
    row()
        .key("terminal-find-bar")
        .w_full()
        .h(38.)
        .center_y()
        .px(12.)
        .gap(6.)
        .child(
            text_input(&pane.find.field, TextStyle::new(13.5, 440.))
                .key("terminal-find")
                .label("Find in terminal")
                .single_line()
                .w(0.)
                .min_w(0.)
                .grow(1.)
                .h(30.)
                .px(8.)
                .radius(6.)
                .fill(t.bg)
                .color(t.ink)
                .placeholder("Find in terminal", t.muted)
                .on_edit(move |s: &mut State| &mut s.terminal.panes[index].find.field)
                .on_input_change(|_: &mut State, tx| tx.request_poll())
                .on_key_preview(State::terminal_find_key),
        )
        .child(label(pane.find.label(), 12., 470., t.muted))
        .child(
            t.tool("terminal-previous", "Previous match", &ic::CHEVRON_UP)
                .on_press(|s: &mut State, tx: &mut Tx| s.step_terminal_find(true, tx)),
        )
        .child(
            t.tool("terminal-next", "Next match", &ic::CHEVRON_DOWN)
                .on_press(|s: &mut State, tx: &mut Tx| s.step_terminal_find(false, tx)),
        )
        .child(
            t.tool("close-terminal-find", "Close search", &ic::CLOSE)
                .on_press(State::close_terminal_find),
        )
}

fn toolbar(s: &State, pane: &Pane, t: Theme) -> El {
    let mut tabs = row()
        .key("shell-tabs")
        .center_y()
        .grow(1.)
        .shrink()
        .clip_x()
        .gap(3.);
    for tab in s.terminal_tabs() {
        let id = tab.terminal_id.clone();
        let selected = id == pane.id;
        let name = if tab.label.trim().is_empty() {
            id.replace("term-", "Shell ")
        } else {
            tab.label.clone()
        };
        tabs = tabs.child(
            row()
                .key(format!("shell-{id}"))
                .role("button")
                .label(name.clone())
                .focusable(true)
                .h(27.)
                .px(8.)
                .center_y()
                .gap(7.)
                .radius(6.)
                .shrink()
                .fill(if selected { t.tint } else { Color::TRANSPARENT })
                .hover_fill(t.hover)
                .child(dot(if tab.status != "running" {
                    t.muted
                } else if tab.has_running_subprocess {
                    t.warning
                } else {
                    t.ok
                }))
                .child(
                    label(name, 12., 480., if selected { t.accent } else { t.muted })
                        .max_w(138.)
                        .truncate()
                        .shrink(),
                )
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_terminal(id.clone(), tx)),
        );
    }
    let mut bar = row()
        .key("terminal-toolbar")
        .w_full()
        .h(36.)
        .center_y()
        .px(12.)
        .gap(4.)
        .child(
            icon(&ICON, 16.)
                .color(t.muted)
                .help(if cfg!(target_os = "macos") {
                    "Cmd-click a path or web address"
                } else {
                    "Ctrl-click a path or web address"
                }),
        )
        .child(tabs);
    let read_only = s.workspace.terminal_access != Access::Operate;
    if read_only {
        bar = bar.child(label("Read only", 12., 520., t.muted));
    } else if pane.status == "error" || pane.status == "exited" {
        let id = pane.id.clone();
        bar = bar.child(
            t.button("terminal-restart", "Restart shell")
                .on_press(move |s: &mut State, tx: &mut Tx| s.open_terminal(id.clone(), tx)),
        );
    } else if pane.status != "running" {
        bar = bar.child(label("Starting shell", 12., 450., t.muted));
    }
    if s.can_attach()
        && pane
            .screen
            .term
            .selection
            .as_ref()
            .is_some_and(|selection| !selection.is_empty())
    {
        bar = bar.child(
            t.chip("attach-terminal", "Add to prompt", &ic::PLUS)
                .help(if cfg!(target_os = "macos") {
                    "Add selected output (Cmd+Shift+I)"
                } else {
                    "Add selected output (Ctrl+Shift+I)"
                })
                .disabled(s.references.busy() || s.sending())
                .on_press(State::attach_terminal),
        );
    }
    bar = bar
        .child(
            t.tool(
                "find-terminal",
                if cfg!(target_os = "macos") {
                    "Find in terminal (Cmd+F)"
                } else {
                    "Find in terminal (Ctrl+Shift+F)"
                },
                &ic::SEARCH,
            )
            .on_press(State::show_terminal_find),
        )
        .child(
            t.tool("split-terminal", "Split right", &SIDE)
                .disabled(read_only)
                .on_press(|s: &mut State, tx: &mut Tx| s.split_terminal(false, tx)),
        )
        .child(
            t.tool("split-terminal-down", "Split down", &SPLIT_DOWN)
                .disabled(read_only)
                .on_press(|s: &mut State, tx: &mut Tx| s.split_terminal(true, tx)),
        );
    bar.child(
        t.tool("terminal-new", "New terminal", &ic::PLUS)
            .disabled(read_only)
            .on_press(State::new_terminal),
    )
    .child(
        t.tool("terminal-clear", "Clear terminal", &ic::DASH)
            .disabled(read_only)
            .on_press(State::clear_terminal),
    )
    .child(
        t.tool("terminal-kill", "Close terminal", &TRASH)
            .disabled(read_only)
            .on_press(State::close_terminal),
    )
    .child(
        t.tool(
            "terminal-fit",
            if s.terminal.maximized {
                "Restore panel"
            } else {
                "Maximize panel"
            },
            &ic::FIT,
        )
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.terminal.maximized = !s.terminal.maximized;
            s.terminal.focus(tx);
        }),
    )
    .child(
        t.tool("terminal-hide", "Hide terminal", &ic::CLOSE)
            .on_press(State::hide_terminal),
    )
}

pub(super) fn view(s: &State, pane: &Pane, t: Theme, height: f32) -> El {
    let max = (height - 315.).max(142.);
    let h = s.terminal.height.unwrap_or(height * 0.36).clamp(142., max);
    let mut panel = col().key("terminal").w_full().fill(t.side);
    if s.terminal.maximized {
        panel = panel.h(0.).min_h(0.).grow(1.).shrink();
    } else {
        panel = panel.h(h).child(
            el().key("terminal-resize")
                .w_full()
                .h(4.)
                .fill(t.line)
                .hover_fill(t.accent)
                .on_drag(move |s: &mut State, drag, tx| {
                    if drag.phase == Phase::Up {
                        s.terminal.focus(tx);
                    }
                    if drag.phase == Phase::Down {
                        drag.data = h;
                    }
                    s.terminal.height = Some((drag.data - drag.dy).clamp(142., max));
                }),
        );
    }
    panel = panel.child(toolbar(s, pane, t));
    if pane.find.open {
        panel = panel.child(search(pane, s.terminal.active, t));
    }
    if let Some(text) = pane.links.url.as_ref().or(pane.links.error.as_ref()) {
        let mut actions = row()
            .key("shell-link")
            .w_full()
            .px(12.)
            .gap(6.)
            .center_y()
            .h(36.)
            .child(
                label(
                    text,
                    13.,
                    500.,
                    if pane.links.error.is_some() {
                        t.warning
                    } else {
                        t.ink
                    },
                )
                .grow(1.)
                .shrink()
                .truncate()
                .help(text.clone())
                .selectable(true),
            );
        if let Some(url) = &pane.links.url {
            let copy = url.clone();
            actions = actions.child(
                t.button("copy-terminal-url", "Copy")
                    .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copy.clone())),
            );
            if s.target.thread.is_some() && s.browser.allowed {
                actions =
                    actions
                        .child(t.button("preview-terminal-url", "Preview").on_press(
                            |s: &mut State, tx: &mut Tx| s.launch_terminal_url(true, tx),
                        ));
            }
            actions = actions.child(
                t.button("visit-terminal-url", "Open in browser")
                    .on_press(|s: &mut State, tx: &mut Tx| s.launch_terminal_url(false, tx)),
            );
        }
        panel = panel.child(
            actions.child(
                t.tool("dismiss-terminal-url", "Dismiss", &ic::CLOSE)
                    .on_press(State::dismiss_terminal_link),
            ),
        );
    }
    if let Some(message) = &pane.error {
        panel = panel.child(
            label(message, 12., 450., t.error)
                .key("terminal-error")
                .px(12.)
                .wrap()
                .max_lines(2),
        );
    }
    if pane.paste.is_some() || pane.confirm_close {
        let paste = pane.paste.is_some();
        let confirm = if paste {
            t.primary("paste-lines", "Paste")
                .on_press(State::confirm_paste)
        } else {
            t.primary("close-process", "Close terminal")
                .on_press(State::close_terminal)
        };
        panel = panel.child(
            row()
                .key("terminal-confirm")
                .w_full()
                .px(12.)
                .py(4.)
                .center_y()
                .gap(8.)
                .child(
                    label(
                        if paste {
                            "Paste multiple lines into the shell?"
                        } else {
                            "A process is still running. Close it?"
                        },
                        12.,
                        500.,
                        t.ink,
                    )
                    .grow(1.)
                    .shrink()
                    .wrap(),
                )
                .child(t.button("cancel-terminal", "Cancel").on_press(
                    |s: &mut State, tx: &mut Tx| {
                        if let Some(p) = s.terminal.pane_mut() {
                            p.confirm_close = false;
                            p.paste = None;
                        }
                        s.terminal.focus(tx);
                    },
                ))
                .child(confirm),
        );
    }
    let vertical = s.terminal.vertical;
    let mut panes = (if vertical { col() } else { row() })
        .key("terminal-panes")
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .shrink()
        .w_full()
        .gap(1.)
        .fill(t.line);
    for (index, pane) in s.terminal.panes.iter().enumerate() {
        let cell = col()
            .key(format!("terminal-{}-{}", pane.thread, pane.id))
            .grow(1.)
            .shrink()
            .fill(Color::srgb(0x151820))
            .px(12.)
            .py(8.);
        let cell = if vertical {
            cell.h(0.).min_h(0.).w_full()
        } else {
            cell.w(0.).min_w(0.).h_full()
        };
        panes = panes.child(cell.child(screen(pane, index)));
    }
    panel.child(panes)
}
