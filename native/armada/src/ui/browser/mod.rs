pub(super) mod markup;
mod sheets;

use super::*;
use crate::browser::{Browser, Sheet};
use rune::{PointerButton, SurfaceFit};

pub(super) static GLOBE: Icon = Icon {
    name: "browser",
    view: 24.,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.75"><circle cx="12" cy="12" r="9"/><ellipse cx="12" cy="12" rx="4.2" ry="9"/><path d="M3 12h18"/></g>"#,
};
static REFRESH: Icon = Icon {
    name: "reload",
    view: 24.,
    body: r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" d="M20 10a8 8 0 1 0-.8 6.2M20 4v6h-6"/>"#,
};

fn button(t: Theme, key: &'static str, title: &str, glyph: &'static Icon, enabled: bool) -> El {
    t.tool(key, title, glyph)
        .disabled(!enabled)
        .opacity(if enabled { 1. } else { 0.38 })
}

fn tabs(s: &State, t: Theme) -> El {
    let b = &s.browser;
    let mut strip = row()
        .key("browser-tabs")
        .center_y()
        .grow(1.)
        .shrink()
        .h(38.)
        .gap(4.)
        .scroll_x();
    for tab in &b.tabs {
        let id = tab.tab_id.clone();
        let current = b.active.as_ref() == Some(&id);
        let nav = &tab.nav_status;
        let title = if !nav.title.is_empty() {
            nav.title.as_str()
        } else if nav.url.is_empty() {
            "New tab"
        } else {
            nav.url.as_str()
        };
        let mut entry = row()
            .key(format!("browser-tab-{id}"))
            .h(31.)
            .center_y()
            .radius(7.)
            .px(4.)
            .fill(if current {
                t.surface
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(t.hover)
            .child(
                row()
                    .role("button")
                    .label(title)
                    .focusable(true)
                    .h_full()
                    .center_y()
                    .px(6.)
                    .gap(7.)
                    .child(icon(&GLOBE, 14.).color(if current { t.accent } else { t.muted }))
                    .child(
                        label(title, 12.5, 520., if current { t.ink } else { t.muted })
                            .max_w(138.)
                            .truncate(),
                    )
                    .help(nav.url.clone())
                    .on_press(move |s: &mut State| s.choose_tab(id.clone())),
            );
        if b.allowed {
            let id = tab.tab_id.clone();
            entry = entry.child(
                t.tool(format!("close-tab-{id}"), "Close tab", &ic::CLOSE)
                    .size(22., 22.)
                    .on_press(move |s: &mut State| s.close_browser_tab(&id)),
            );
        }
        strip = strip.child(entry);
    }
    if b.active.is_none() {
        strip = strip.child(
            t.chip("empty-tab", "New tab", &GLOBE)
                .fill(t.surface)
                .on_press(State::focus_address),
        );
    }
    row()
        .w_full()
        .h(46.)
        .px(9.)
        .gap(4.)
        .center_y()
        .window_drag()
        .fill(t.side)
        .child(strip)
        .child(
            button(t, "browser-new", "New tab", &ic::PLUS, b.allowed)
                .on_press(State::browser_blank),
        )
        .child(
            t.tool(
                "browser-fit",
                if s.tools.maximized {
                    "Restore"
                } else {
                    "Maximize"
                },
                &ic::FIT,
            )
            .on_press(|s: &mut State| s.tools.maximized = !s.tools.maximized),
        )
        .child(
            t.tool("browser-hide", "Hide preview", &ic::CLOSE)
                .on_press(State::hide_tools),
        )
}

fn address(b: &Browser, t: Theme) -> El {
    let tab = b.tab();
    let owned = b.view.owned();
    let loading = tab.is_some_and(|t| t.nav_status.status == "Loading");
    row()
        .w_full()
        .h(46.)
        .px(8.)
        .gap(3.)
        .center_y()
        .child(
            button(
                t,
                "browser-back",
                "Back",
                &ic::CHEVRON_LEFT,
                owned && tab.is_some_and(|t| t.can_go_back),
            )
            .on_press(|s: &mut State| s.browser_input(json!({"type":"history","delta":-1}))),
        )
        .child(
            button(
                t,
                "browser-forward",
                "Forward",
                &ic::CHEVRON_RIGHT,
                owned && tab.is_some_and(|t| t.can_go_forward),
            )
            .on_press(|s: &mut State| s.browser_input(json!({"type":"history","delta":1}))),
        )
        .child(
            button(
                t,
                "browser-reload",
                if loading { "Stop loading" } else { "Reload" },
                if loading { &ic::CLOSE } else { &REFRESH },
                owned,
            )
            .on_press(move |s: &mut State| {
                s.browser_input(json!({"type":if loading{"stopLoading"}else{"reload"}}))
            }),
        )
        .child(
            text_input(&b.address, TextStyle::new(13., 460.))
                .key("browser-address")
                .h(31.)
                .grow(1.)
                .shrink()
                .px(10.)
                .py(7.)
                .radius(8.)
                .fill(t.side)
                .border(1., if b.editing { t.accent } else { t.line })
                .color(t.ink)
                .single_line()
                .placeholder("Search or enter address", t.muted)
                .label("Browser address")
                .on_edit(|s: &mut State| &mut s.browser.address)
                .on_focus_change(|s: &mut State, focus, _| s.browser.editing = focus)
                .on_submit(State::navigate_browser),
        )
        .child(
            button(
                t,
                "browser-go",
                "Go",
                &ic::ARROW_RIGHT,
                b.allowed && (owned || tab.is_none()),
            )
            .on_press(State::navigate_browser),
        )
        .child(
            t.tool("browser-options", "Preview settings", &MENU)
                .on_press(|s: &mut State| {
                    s.browser_sheet(if s.browser.sheet == Sheet::Options {
                        Sheet::None
                    } else {
                        Sheet::Options
                    })
                }),
        )
}

fn page(s: &State, t: Theme) -> El {
    let b = &s.browser;
    let v = &b.view;
    let mut canvas = el()
        .key("browser-page")
        .label("Browser page")
        .role("application")
        .focusable(true)
        .w_full()
        .grow(1.)
        .shrink()
        .min_h(0.)
        .fill(t.side)
        .clip_x()
        .clip_y()
        .center()
        .on_layout(State::size_browser)
        .on_key_preview(|s: &mut State, key, tx| s.browser_key(key, tx, true))
        .on_key_up(|s: &mut State, key, tx| s.browser_key(key, tx, false))
        .on_paste(|s: &mut State, text, _| s.browser_input(json!({"type":"text","text":text})))
        .pointer_buttons([PointerButton::Middle, PointerButton::Secondary])
        .on_drag(|s: &mut State, e, tx| s.browser_drag(e, tx))
        .on_pointer_move_local(|s: &mut State, point, tx| {
            if !point.pressing {
                s.browser_hover(point.x, point.y, tx)
            }
        })
        .on_button(|s: &mut State, button, _| {
            match button {
                PointerButton::Back => s.browser_input(json!({"type":"history","delta":-1})),
                PointerButton::Forward => s.browser_input(json!({"type":"history","delta":1})),
                _ => return false,
            }
            true
        })
        .on_wheel(|s: &mut State, e, _| s.browser_wheel(e));
    if let Some(message) = &v.fault {
        let mut body = col()
            .key("browser-fault")
            .w_full()
            .padding(24.)
            .gap(12.)
            .child(label("Preview unavailable", 16., 580., t.ink))
            .child(label(message, 13., 460., t.muted).w_full().wrap());
        if let Some(command) = &v.setup {
            let command = command.clone();
            body = body
                .child(label(&command, 13., 500., t.ink).w_full().wrap())
                .child(
                    t.button("copy-setup", "Copy command")
                        .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(command.clone())),
                );
        }
        return canvas.child(
            body.child(
                t.primary("retry-preview", "Try again")
                    .on_press(State::retry_browser),
            ),
        );
    }
    if let Some(image) = &v.image {
        canvas = canvas.pixels_fit(image, SurfaceFit::Fit);
        if let Some((x, y, click)) = v.pointer
            && let Some(fit) = b.fit()
        {
            let left = fit.offset[0] + x * fit.scale;
            let top = fit.offset[1] + y * fit.scale;
            canvas = canvas.child(
                el().key("browser-pointer")
                    .pin(Some(left - 6.), Some(top - 6.), None, None)
                    .size(13., 13.)
                    .radius(7.)
                    .fill(if click { t.warning } else { t.accent })
                    .border(2., Color::srgb(0xffffff)),
            );
        }
    } else if b.active.is_some() {
        canvas = canvas.child(label(
            if v.connected {
                "Loading page…"
            } else {
                "Starting browser…"
            },
            14.,
            480.,
            t.muted,
        ));
    }
    canvas
}

fn welcome(b: &Browser, t: Theme) -> El {
    let (title, detail) = if !b.available {
        (
            "Browser unavailable",
            "This environment does not offer server browser previews.",
        )
    } else if !b.loaded {
        ("Connecting…", "Reading this thread’s tabs.")
    } else if !b.allowed {
        (
            "No tabs open",
            "You can watch a preview when someone on this thread opens one.",
        )
    } else {
        (
            "Preview a page",
            "Enter an address above or choose a local server. Pages run on the selected environment.",
        )
    };
    let mut body = col()
        .key("browser-welcome")
        .w_full()
        .grow(1.)
        .shrink()
        .padding(30.)
        .gap(11.)
        .center()
        .child(icon(&GLOBE, 29.).color(t.accent))
        .child(label(title, 17., 590., t.ink))
        .child(label(detail, 13., 460., t.muted).max_w(312.).wrap());
    if b.allowed {
        body = body.child(
            t.primary("show-servers", "Local servers")
                .on_press(|s: &mut State| s.browser_sheet(Sheet::Servers)),
        );
        if let Some(url) = &b.last_closed {
            let url = url.clone();
            body = body.child(
                t.button("reopen-tab", "Reopen closed tab")
                    .on_press(move |s: &mut State| s.open_browser_url(&url)),
            );
        }
    }
    body
}

fn status(s: &State, t: Theme) -> El {
    let b = &s.browser;
    let v = &b.view;
    let control = v.control.as_ref();
    let owned = v.owned();
    let claim = control.is_some_and(|c| c.can_operate);
    let title = if !v.connected {
        "Disconnected"
    } else if owned {
        "You control this tab"
    } else if !claim {
        "View only"
    } else {
        match control.map(|c| c.controller.as_str()) {
            Some("agent") => "Agent is browsing",
            Some("another-viewer") => "Another viewer has control",
            _ => "Watching",
        }
    };
    let mut bar = row()
        .key("browser-status")
        .w_full()
        .h(37.)
        .px(10.)
        .center_y()
        .gap(7.)
        .child(dot(if !v.connected {
            t.muted
        } else if owned {
            t.ok
        } else {
            t.accent
        }))
        .child(label(title, 12., 500., t.muted).shrink().truncate())
        .child(spacer());
    if v.connected && !v.viewport.contains(&0) {
        bar = bar.child(label(
            format!("{} × {}", v.viewport[0], v.viewport[1]),
            12.,
            470.,
            t.muted,
        ));
    }
    if v.connected
        && v.image.is_some()
        && s.can_attach()
        && v.control.as_ref().is_some_and(|c| c.dialog.is_none())
    {
        bar = bar.child(
            t.button("mark-browser", "Annotate")
                .h(26.)
                .border(1., t.line)
                .disabled(s.sending() || s.references.busy() || v.stale_frame())
                .on_press(State::open_markup),
        );
    }
    if v.connected && claim {
        bar = bar.child(
            t.button(
                "control-preview",
                if owned { "Release" } else { "Take control" },
            )
            .h(26.)
            .border(1., t.line)
            .on_press(move |s: &mut State| {
                s.browser_input(json!({"type":if owned{"releaseControl"}else{"takeControl"}}))
            }),
        );
    }
    bar
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let b = &s.browser;
    let mut pane = col()
        .key("browser")
        .fill(t.bg)
        .child(tabs(s, t))
        .child(address(b, t))
        .child(t.separator());
    if let Some(message) = b
        .error
        .as_deref()
        .or_else(|| b.tab()?.nav_status.description.as_deref())
    {
        pane = pane.child(
            row()
                .key("browser-error")
                .w_full()
                .padding(10.)
                .gap(6.)
                .center_y()
                .child(label(message, 13., 490., t.error).grow(1.).shrink().wrap())
                .child(if b.error.is_some() {
                    t.tool("dismiss-error", "Dismiss", &ic::CLOSE)
                        .on_press(|s: &mut State| s.browser.error = None)
                } else {
                    t.tool("retry-load", "Reload", &REFRESH)
                        .disabled(!b.view.owned())
                        .on_press(|s: &mut State| s.browser_input(json!({"type":"reload"})))
                }),
        );
    }
    if let Some(sheet) = sheets::view(b, t) {
        pane = pane.child(sheet);
    } else if b.active.is_none() {
        pane = pane.child(welcome(b, t));
    } else {
        pane = pane.child(page(s, t));
    }
    if b.active.is_some() {
        pane = pane.child(t.separator()).child(status(s, t));
    }
    pane
}
