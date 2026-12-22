mod activity;
mod annotations;
mod bots;
mod browser;
mod capture;
mod catalog;
mod checkpoints;
mod cli;
mod composer;
mod connections;
mod context;
mod devices;
mod diagnostics;
mod diff;
mod editors;
mod files;
mod find;
mod forge;
mod imports;
mod keybindings;
mod linked;
mod links;
mod mcp_servers;
mod media;
mod messages;
mod models;
mod moves;
mod network;
mod organize;
mod palette;
mod panels;
mod peers;
mod picker;
mod plans;
mod preferences;
mod private_input;
mod project_scripts;
mod projects;
mod providers;
mod queue;
mod relations;
mod reports;
mod requests;
mod review;
mod server_update;
mod sidebar;
mod storage_settings;
mod tasks;
mod terminal;
mod themes;
mod usage;
mod workflows;

use crate::files::Mode;
use crate::keybindings::Command;
use crate::state::Tool;
use crate::state::{Panel, State};
use rune::{
    Color, Cx, El, Icon, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text, text_input,
};
use rune_kit::glyphs as ic;
use serde_json::json;

static LOGO: Icon = Icon {
    name: "armada",
    view: 24.,
    body: r#"<path fill="currentColor" d="M2 17 13 2l-2 15zm11 0 2-11 7 11zM2 19h20l-3 3H6z"/>"#,
};
static SIDE: Icon = Icon {
    name: "sidebar",
    view: 24.,
    body: r#"<path d="M4 4h16v16H4zM10 4v16" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
};
static SEND: Icon = Icon {
    name: "send",
    view: 24.,
    body: r#"<path d="M12 20V4m-7 7 7-7 7 7" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static BRANCH: Icon = Icon {
    name: "branch",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="6" cy="5" r="2.4"/><circle cx="18" cy="5" r="2.4"/><circle cx="6" cy="19" r="2.4"/><path d="M6 7.4v9.2M18 7.4c0 7-10 2-12 9"/></g>"#,
};
static POPOUT: Icon = Icon {
    name: "thread-window",
    view: 24.,
    body: r#"<path d="M10 5H4v15h15v-6M13 4h7v7M20 4 10 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static MENU: Icon = Icon {
    name: "actions",
    view: 24.,
    body: r#"<g fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></g>"#,
};
static SETTINGS: Icon = Icon {
    name: "settings",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="9" cy="8" r="2.4"/><circle cx="15" cy="16" r="2.4"/><path d="M3 8h3.5m5 0H21M3 16h9.5m5 0H21"/></g>"#,
};
static PEN: Icon = Icon {
    name: "pen",
    view: 24.,
    body: r#"<path d="M12 4H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-7M9 15l1-4 9-9 3 3-9 9z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"/>"#,
};

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: Color,
    side: Color,
    surface: Color,
    hover: Color,
    line: Color,
    ink: Color,
    muted: Color,
    accent: Color,
    accent_ink: Color,
    tint: Color,
    ok: Color,
    warning: Color,
    error: Color,
}

impl Theme {
    fn new(dark: bool, colors: Option<crate::themes::Colors>) -> Self {
        let c = |light, night| Color::srgb(if dark { night } else { light });
        let native = Self {
            dark,
            bg: c(0xffffff, 0x18191c),
            side: c(0xf6f7f9, 0x131417),
            surface: c(0xffffff, 0x202226),
            hover: c(0xebeef3, 0x292c32),
            line: c(0xe3e6eb, 0x34373d),
            ink: c(0x1d222b, 0xf2f3f6),
            muted: c(0x656e7d, 0xa3a8b3),
            accent: c(0x345cde, 0x83a2ff),
            accent_ink: c(0xffffff, 0x121726),
            tint: c(0xe6ecfe, 0x233250),
            ok: c(0x12805c, 0x59ce9f),
            warning: c(0x995611, 0xffba71),
            error: c(0xc03737, 0xff8787),
        };
        let Some(p) = colors else {
            return native;
        };
        Self {
            bg: p.bg,
            side: p.side,
            surface: p.surface,
            hover: p.hover,
            line: p.line,
            ink: p.ink,
            muted: p.muted,
            accent: p.accent,
            accent_ink: p.accent_ink,
            tint: p.tint,
            warning: p.warning,
            error: p.error,
            ..native
        }
    }
    fn button(self, key: impl rune::IntoMemoKey, title: impl Into<String>) -> El {
        let title = title.into();
        row()
            .key(key)
            .role("button")
            .label(title.clone())
            .focusable(true)
            .h(30.)
            .px(10.)
            .gap(6.)
            .center()
            .radius(7.)
            .hover_fill(self.hover)
            .child(label(title, 13., 500., self.ink))
    }
    fn primary(self, key: impl rune::IntoMemoKey, title: impl Into<String>) -> El {
        let title = title.into();
        row()
            .key(key)
            .role("button")
            .label(title.clone())
            .focusable(true)
            .h(32.)
            .px(13.)
            .center()
            .radius(8.)
            .fill(self.accent)
            .hover_fill(self.accent.alpha(0.86))
            .child(label(title, 13., 600., self.accent_ink))
    }
    fn tool(self, key: impl rune::IntoMemoKey, title: &str, glyph: &'static Icon) -> El {
        el().key(key)
            .role("button")
            .label(title)
            .help(title)
            .focusable(true)
            .size(29., 29.)
            .radius(7.)
            .center()
            .hover_fill(self.hover)
            .child(icon(glyph, 17.).color(self.muted))
    }
    fn chip(
        self,
        key: impl rune::IntoMemoKey,
        title: impl Into<String>,
        glyph: &'static Icon,
    ) -> El {
        let title = title.into();
        row()
            .key(key)
            .role("button")
            .label(title.clone())
            .focusable(true)
            .h(29.)
            .px(7.)
            .gap(5.)
            .center_y()
            .radius(7.)
            .hover_fill(self.hover)
            .child(icon(glyph, 15.).color(self.muted))
            .child(label(title, 12.5, 500., self.muted).truncate().shrink())
    }
    fn separator(self) -> El {
        el().w_full().h(1.).fill(self.line)
    }
}

fn label(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * 1.42))
        .color(color)
}

fn dot(c: Color) -> El {
    el().size(7., 7.).radius(4.).fill(c)
}
fn scroll(key: &'static str) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
}

fn header(s: &State, t: Theme, width: f32) -> El {
    let title = s
        .thread()
        .map_or("New thread", |thread| thread.title.as_str());
    let mut bar = row()
        .key("header")
        .role("toolbar")
        .label("Thread actions")
        .w_full()
        .h(53.)
        .px(14.)
        .gap(9.)
        .center_y()
        .child(if s.windows.detached() {
            t.tool("reattach", "Return to main window", &ic::CHEVRON_LEFT)
                .help(s.hint("Return to main window", Command::Popout))
                .on_press(State::open_thread_window)
        } else {
            t.tool("sidebar", "Toggle sidebar", &SIDE)
                .help(s.hint("Toggle sidebar", Command::Sidebar))
                .on_press(State::toggle_sidebar)
        });
    if let Some(crumb) = bots::crumb(s, t, width) {
        bar = bar.child(crumb);
    } else if width > 596. {
        bar = bar
            .child(
                label(
                    s.project().map_or("Armada", |p| p.title.as_str()),
                    13.,
                    500.,
                    t.muted,
                )
                .max_w((width - 458.).min(224.))
                .truncate(),
            )
            .child(icon(&ic::CHEVRON_RIGHT, 12.).color(t.muted));
    }
    bar = bar.child(
        label(title, 13.5, 600., t.ink)
            .truncate()
            .grow(1.)
            .shrink()
            .window_drag(),
    );
    if s.popped() {
        return bar.child(
            t.tool("new", "New thread", &PEN)
                .help(s.hint("New thread", Command::NewThread))
                .on_press(|s: &mut State, tx: &mut Tx| s.new_thread(s.target.project.clone(), tx)),
        );
    }
    if let Some(settings) = bots::header(s, t, width) {
        bar = bar.child(settings);
    }
    if s.project().is_some() && width > 660. && (!s.local() || s.workspace.operate) {
        bar = bar.child(
            t.chip("open-workspace", "Open in", &editors::OPEN)
                .on_press(|s: &mut State| s.show_editors(false)),
        );
    }
    if s.thread().is_some() && width > 510. {
        if s.browser.available {
            bar = bar.child(
                t.tool("toggle-browser", "Browser preview", &browser::GLOBE)
                    .fill(if s.tools.active == Some(Tool::Browser) {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(State::toggle_browser),
            );
        }
        bar = bar
            .child(
                t.tool(
                    "thread-relations",
                    "Related conversations",
                    &relations::LINKS,
                )
                .fill(if s.tools.active == Some(Tool::Relations) {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(State::toggle_relations),
            )
            .child(
                t.tool("thread-changes", "Thread changes", &ic::CLOCK)
                    .fill(if s.tools.active == Some(Tool::Checkpoints) {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(State::toggle_checkpoints),
            );
    }
    if s.project().is_some() {
        bar = bar
            .child(
                t.tool("toggle-review", "Review changes", &BRANCH)
                    .help(s.hint("Review changes", Command::Review))
                    .fill(if s.tools.active == Some(Tool::Review) {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(State::toggle_review),
            )
            .child(
                t.tool("toggle-files", "Files", &ic::FOLDER)
                    .fill(if s.tools.active == Some(Tool::Files) {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(State::toggle_files),
            );
    }
    if let Some(actions) = project_scripts::header(s, t, width) {
        bar = bar.child(actions);
    }
    if s.project().is_some() && !s.thread().is_some_and(|t| t.archived) {
        bar = bar.child(
            t.tool("terminal-toggle", "Toggle terminal", &terminal::ICON)
                .help(s.hint("Toggle terminal", Command::Terminal))
                .fill(if s.terminal.pane().is_some() {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(State::toggle_terminal),
        );
    }
    if s.target.thread.is_some() {
        bar = bar.child(
            t.tool("actions", "Thread actions", &MENU)
                .on_press(|s: &mut State| s.toggle(Panel::Actions)),
        );
    }
    if s.windows.detached() {
        return bar;
    }
    bar.child(
        t.tool("new", "New thread", &PEN)
            .help(s.hint("New thread", Command::NewThread))
            .on_press(|s: &mut State, tx: &mut Tx| s.new_thread(s.target.project.clone(), tx)),
    )
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = s.theme.unwrap_or_else(|| cx.system_dark());
    let t = Theme::new(dark, s.themes.chosen.colors(dark));
    cx.zoom(s.zoom_factor());
    let (width, height) = cx.window_size();
    let mut root = row()
        .w_full()
        .h_full()
        .fill(t.bg)
        .on_layout(|s: &mut State, [_, _, w, _]| {
            s.tools.compact = w < 1310.;
            s.tools.overlay_sidebar = w < 720.;
            s.tools.covers_chat = w < 950.;
        });
    let with_tools = s.tools.active.is_some();
    let full = with_tools && (s.tools.maximized || width < 950.);
    let overlay = s.sidebar && !with_tools && width < 720.;
    let side = if s.sidebar && !overlay && (!with_tools || (!full && width >= 1310.)) {
        if width < 960. || (with_tools && width < 1460.) {
            230.
        } else {
            274.
        }
    } else {
        0.
    };
    if side > 0. {
        root = root
            .child(sidebar::view(s, t, side))
            .child(el().h_full().w(1.).fill(t.line));
    }
    let area = width - side;
    let tool_width = if full {
        area
    } else if with_tools {
        s.tools
            .width
            .unwrap_or(area * 0.45)
            .clamp(392., area - 516.)
    } else {
        0.
    };
    if !full {
        root = root.child(workspace(s, t, area - tool_width, height));
    }
    if let Some(tool) = s.tools.active {
        if !full {
            root = root.child(
                el().key("resize-tools")
                    .w(4.)
                    .h_full()
                    .fill(t.line)
                    .hover_fill(t.accent)
                    .on_drag(move |s: &mut State, drag, _| {
                        if drag.phase == rune::Phase::Down {
                            drag.data = tool_width;
                        }
                        s.tools.width = Some((drag.data - drag.dx).clamp(392., area - 516.));
                    }),
            );
        }
        let view = match tool {
            Tool::Browser => browser::view(s, t),
            Tool::Relations => relations::view(s, t),
            Tool::Files => files::view(s, t, height),
            Tool::Forge => forge::view(s, t),
            Tool::Review => review::view(s, t),
            Tool::Checkpoints => checkpoints::view(s, t),
        };
        root = root.child(
            view.w(if full { tool_width } else { tool_width - 4. })
                .h_full(),
        );
    }
    if overlay {
        root = root
            .child(
                el().key("sidebar-dismiss")
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .fill(Color::srgba(0x00000040))
                    .on_press(|s: &mut State| s.sidebar = false),
            )
            .child(sidebar::view(s, t, 268.).pin(Some(0.), Some(0.), None, Some(0.)));
    }
    if let Some(alert) = &s.alerts.toast
        && s.panel == Panel::Closed
    {
        let id = alert.thread_id.clone();
        root = root.child(
            row()
                .key("thread-notification")
                .pin(None, Some(62.), Some(16.), None)
                .w(332.)
                .padding(9.)
                .gap(4.)
                .center_y()
                .fill(t.surface)
                .border(1., t.line)
                .radius(10.)
                .child(
                    col()
                        .key("notification-open")
                        .grow(1.)
                        .shrink()
                        .gap(4.)
                        .padding(6.)
                        .role("button")
                        .focusable(true)
                        .hover_fill(t.hover)
                        .radius(6.)
                        .label(format!("{} · {}", alert.heading(), alert.title))
                        .child(label(alert.heading(), 13.5, 610., t.ink))
                        .child(label(&alert.title, 12.5, 470., t.muted).w_full().truncate())
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.select_thread(id.clone(), tx)
                        }),
                )
                .child(
                    t.tool("notification-close", "Dismiss", &ic::CLOSE)
                        .on_press(|s: &mut State| s.alerts.toast = None),
                ),
        );
    }
    if s.panel != Panel::Closed || s.connections.login.is_some() {
        root = root.child(panels::view(s, t, width, height).key("overlay"));
    }
    if let Some(popup) = s.popup.as_ref().filter(|popup| popup.is_open()) {
        let mut layer = vec![];
        let _ = rune_kit::Menu::from_popup_menu(
            "context-menu",
            popup,
            |s: &mut State, picked, tx: &mut Tx| {
                s.popup = None;
                tx.resolve_popup_menu(picked);
            },
        )
        .build(&rune_kit::Kit::neutral(t.dark), &mut layer);
        for item in layer {
            root = root.child(item);
        }
    }
    root
}

fn workspace(s: &State, t: Theme, available: f32, height: f32) -> El {
    let pad = ((available - 810.) / 2.).max(if available > 640. { 28. } else { 14. });
    let mut body = col()
        .key("workspace-main")
        .on_drop_files(|s: &mut State, paths, tx| {
            // X11 may sample the pointer after release. Use the last visible target for this drag.
            if let Some((id, left)) = s.sidebar_drag.take()
                && tx.drag_id() == Some(id)
                && tx.frame_id() == left
            {
                s.open_local_folders(paths, tx);
            } else if s.panel == Panel::Closed {
                s.drop_paths(paths, tx);
            }
        })
        .w(0.)
        .min_w(0.)
        .grow(1.)
        .h_full()
        .child(header(s, t, available))
        .child(t.separator());
    if s.popped() {
        return body.child(
            col()
                .key("popped-thread")
                .w_full()
                .grow(1.)
                .center()
                .gap(14.)
                .child(icon(&POPOUT, 30.).color(t.muted))
                .child(label(
                    "This thread is open in another window",
                    17.,
                    580.,
                    t.ink,
                ))
                .child(
                    row()
                        .center()
                        .gap(8.)
                        .child(
                            t.button("return-thread", "Bring it back")
                                .border(1., t.line)
                                .on_press(State::return_thread_window),
                        )
                        .child(
                            t.primary("show-thread", "Show window")
                                .on_press(State::open_thread_window),
                        ),
                ),
        );
    }
    let maximized = s.terminal.pane().is_some() && s.terminal.maximized;
    if !maximized {
        if s.library.find.open {
            body = body.child(find::view(s, t));
        }
        body = body.child(messages::view(s, t, pad));
    }
    if let Some(message) = &s.recovery.message {
        let status = if s.recovery.gave_up() {
            format!("{message} Armada could not restart it.")
        } else if s.windows.detached() {
            message.clone()
        } else {
            format!("{message} Restarting it…")
        };
        let mut notice = row()
            .key("server-down")
            .w_full()
            .px(pad)
            .center_y()
            .gap(10.)
            .child(icon(&ic::WARNING, 16.).color(t.error))
            .child(
                label(&status, 13., 500., t.error)
                    .grow(1.)
                    .shrink()
                    .wrap()
                    .max_lines(4),
            );
        if s.recovery.gave_up() {
            notice = notice.child(
                t.primary("restart-server", "Restart server")
                    .on_press(State::retry_server),
            );
        }
        body = body.child(notice);
    }
    if let Some(notice) = server_update::notice(s, t, pad) {
        body = body.child(notice);
    }
    if let Some(error) = s.error.as_ref().or(s.connections.failure.as_ref()) {
        body = body.child(
            row()
                .key("error")
                .w_full()
                .px(pad)
                .center_y()
                .gap(10.)
                .child(icon(&ic::WARNING, 16.).color(t.error))
                .child(
                    label(error, 13., 500., t.error)
                        .grow(1.)
                        .shrink()
                        .wrap()
                        .max_lines(4),
                )
                .child(t.tool("close-error", "Dismiss error", &ic::CLOSE).on_press(
                    |s: &mut State| {
                        if s.error.take().is_none() {
                            s.connections.failure = None;
                        }
                    },
                )),
        );
    }
    if !maximized {
        if s.thread()
            .is_some_and(|thread| thread.adopt || thread.movement.is_some())
        {
            body = body.child(moves::banner(s, t, pad).key("movement"));
        }
        if !s.move_closed() {
            body = body
                .child(requests::view(s, t, pad, height).key("requests"))
                .child(composer::view(s, t, pad, available).key("compose"));
        }
    }
    if let Some(pane) = s.terminal.pane() {
        body = body.child(terminal::view(s, pane, t, height));
    }
    body
}
