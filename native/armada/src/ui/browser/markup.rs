use super::*;
use crate::browser::markup::{Markup, Mode, draw};
use crate::ui::panels::close;
use rune::{Cursor, Key, Shape, SurfaceFit, canvas};
use rune_kit::{Checkbox, Kit};

fn overlay(note: &Markup) -> Shape {
    let mut shape = Shape::new();
    let Some(fit) = note.fit() else {
        return shape;
    };
    if note.include && !note.marks.is_empty() && note.active.is_none() {
        let crop = note.cropping();
        let [x, y] = fit.project([crop.left as f32, crop.top as f32]);
        let [w, h] = note.canvas;
        let cw = crop.width as f32 * fit.scale;
        let ch = crop.height as f32 * fit.scale;
        for rect in [
            [0., 0., w, y],
            [0., y + ch, w, h - y - ch],
            [0., y, x, ch],
            [x + cw, y, w - x - cw, ch],
        ] {
            if rect[2] > 0. && rect[3] > 0. {
                shape = shape.rect(rect, Color::BLACK.alpha(0.39));
            }
        }
    }
    for mark in note.marks.iter().chain(&note.active) {
        let mut path = mark
            .path()
            .into_iter()
            .map(|point| fit.project(point))
            .collect::<Vec<_>>();
        if path.len() == 1 {
            let [x, y] = path[0];
            path.push([x + 0.5, y]);
        }
        let width = (3. * fit.scale).max(1.8);
        shape = shape.stroke(path.clone(), width + 2., Color::WHITE).stroke(
            path,
            width,
            Color::srgb(draw::ink(mark.mode)),
        );
    }
    shape
}

fn toolbar(s: &State, t: Theme, note: &Markup, busy: bool) -> El {
    let mut tools = row().key("mark-tools").w_full().center_y().gap(5.);
    for (mode, title) in [
        (Mode::Element, "Element"),
        (Mode::Region, "Region"),
        (Mode::Pen, "Draw"),
    ] {
        if mode == Mode::Element && !s.browser.view.owned() {
            continue;
        }
        let active = mode == note.mode;
        tools = tools.child(
            t.button(format!("mark-{title}"), title)
                .fill(if active { t.tint } else { Color::TRANSPARENT })
                .disabled(busy)
                .on_press(move |s: &mut State| {
                    if let Some(note) = s.markup.as_mut() {
                        note.mode = mode;
                        note.error = None;
                        note.active = None;
                    }
                }),
        );
    }
    tools = tools
        .child(spacer())
        .child(
            t.button("mark-undo", "Undo")
                .disabled(busy || note.marks.is_empty())
                .on_press(|s: &mut State| {
                    if let Some(note) = s.markup.as_mut() {
                        note.undo();
                    }
                }),
        )
        .child(
            t.button("mark-redo", "Redo")
                .disabled(busy || !note.can_redo())
                .on_press(|s: &mut State| {
                    if let Some(note) = s.markup.as_mut() {
                        note.redo();
                    }
                }),
        );
    if note.focused().is_some() {
        tools = tools.child(
            t.button(
                "mark-info",
                if note.details {
                    "Hide details"
                } else {
                    "Details"
                },
            )
            .on_press(|s: &mut State| {
                if let Some(note) = s.markup.as_mut() {
                    note.details = !note.details;
                }
            }),
        );
    }
    tools
}

fn stage(t: Theme, note: &Markup) -> El {
    let glass = canvas(overlay(note))
        .key("annotate-page")
        .label("Mark page")
        .role("application")
        .focusable(true)
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .cursor(Cursor::Crosshair)
        .on_layout(|s: &mut State, [_, _, w, h]| {
            if let Some(note) = s.markup.as_mut() {
                note.canvas = [w, h];
            }
        })
        .on_key_preview(|s: &mut State, key, _| {
            if key.is_command('z')
                && !s.references.busy()
                && let Some(note) = s.markup.as_mut()
                && !note.picking()
                && !note.staging()
            {
                if key.mods.shift {
                    note.redo();
                } else {
                    note.undo();
                }
                return true;
            }
            false
        })
        .on_drag(|s: &mut State, drag, tx| s.markup_drag(drag, tx));
    let frame = el()
        .key("annotation-frame")
        .grow(1.)
        .w(0.)
        .min_w(0.)
        .h_full()
        .clip_x()
        .clip_y()
        .fill(t.side)
        .pixels_fit(&note.frame, SurfaceFit::Fit)
        .child(glass);
    let mut stage = row()
        .key("annotation-stage")
        .w_full()
        .grow(1.)
        .h(0.)
        .min_h(0.)
        .gap(10.)
        .child(frame);
    if note.details
        && let Some(element) = note.focused()
    {
        stage = stage.child(
            col()
                .key("inspected-element")
                .w(242.)
                .h_full()
                .gap(8.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(label("Selected element", 12., 570., t.muted))
                .child(
                    label(&element.selector, 13., 560., t.ink)
                        .wrap()
                        .w_full()
                        .selectable(true),
                )
                .child(
                    label(
                        format!("{}\n\n{}", element.html_preview, element.styles),
                        12.,
                        430.,
                        t.ink,
                    )
                    .font(TextStyle::new(12., 430.).mono().lh(18.))
                    .wrap()
                    .w_full()
                    .selectable(true),
                ),
        );
    }
    stage
}

pub(in crate::ui) fn view(s: &State, t: Theme, width: f32, height: f32) -> El {
    let Some(note) = s.markup.as_ref() else {
        return el();
    };
    let busy = note.staging() || note.picking() || s.references.busy();
    let (caption, color) = if let Some(message) = &note.error {
        (message.clone(), t.error)
    } else if note.picking() {
        ("Reading the element…".into(), t.muted)
    } else if busy {
        ("Preparing annotation…".into(), t.muted)
    } else if let Some(element) = note.focused() {
        (
            format!("{}  ·  {}", element.tag_name, element.selector),
            t.accent,
        )
    } else if note.mode == Mode::Pen {
        (
            "Drag to draw. The bright area is the screenshot.".into(),
            t.muted,
        )
    } else if note.mode == Mode::Region {
        (
            "Drag to mark a region. The bright area is the screenshot.".into(),
            t.muted,
        )
    } else {
        (
            "Select an element to include its selector and styles.".into(),
            t.muted,
        )
    };
    let crop = note.cropping();
    let image = if note.marks.is_empty() {
        "Full screenshot"
    } else {
        "Cropped screenshot"
    };
    let panel = col()
        .key("page-note")
        .role("dialog")
        .a11y_modal()
        .label("Annotate page")
        .modal_tx(true, close)
        .on_escape(close)
        .w((width - 36.).min(1060.))
        .h((height - 36.).min(860.))
        .padding(15.)
        .radius(14.)
        .border(1., t.line)
        .fill(t.surface)
        .gap(9.)
        .child(
            row()
                .key("page-title")
                .w_full()
                .center_y()
                .gap(12.)
                .child(label("Annotate page", 15., 620., t.ink))
                .child(
                    label(&note.url, 12.5, 440., t.muted)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .child(t.tool("dismiss-page", "Close", &ic::CLOSE).on_press(close)),
        )
        .child(toolbar(s, t, note, busy))
        .child(stage(t, note))
        .child(
            label(caption, 12.5, 490., color)
                .key("mark-message")
                .w_full()
                .max_lines(2)
                .wrap(),
        )
        .child(
            text_input(&note.comment, TextStyle::new(14., 440.).lh(20.))
                .key("page-comment")
                .label("Page comment")
                .placeholder("What should change here?", t.muted)
                .color(t.ink)
                .fill(t.bg)
                .border(1., t.line)
                .py(8.)
                .px(10.)
                .radius(7.)
                .h(if height < 620. { 48. } else { 65. })
                .wrap()
                .w_full()
                .on_edit_opt(|s: &mut State| s.markup.as_mut().map(|note| &mut note.comment))
                .on_key_preview(|s: &mut State, key, tx| {
                    (key.key == Key::Escape || (key.mods.primary() && key.key == Key::Enter))
                        && crate::shortcuts(s, key, tx)
                })
                .on_input_change(|s: &mut State, _| {
                    if let Some(note) = s.markup.as_mut() {
                        note.error = None;
                    }
                })
                .disabled(note.staging() || s.references.busy()),
        )
        .child(
            row()
                .key("annotation-actions")
                .w_full()
                .center_y()
                .gap(9.)
                .child(
                    Checkbox::new(note.include)
                        .label(format!("{image}  ·  {} × {}", crop.width, crop.height))
                        .on_toggle(|s: &mut State| {
                            if let Some(note) = s.markup.as_mut()
                                && !note.staging()
                                && !s.references.busy()
                            {
                                note.include = !note.include;
                            }
                        })
                        .build(&Kit::neutral(t.dark)),
                )
                .child(spacer())
                .child(t.button("discard-page", "Cancel").on_press(close))
                .child(
                    t.primary("attach-page", "Add to prompt")
                        .disabled(busy || !s.can_attach() || s.sending())
                        .help(if cfg!(target_os = "macos") {
                            "Cmd+Enter"
                        } else {
                            "Ctrl+Enter"
                        })
                        .on_press(State::submit_page),
                ),
        );
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .center()
        .child(
            el().key("markup-scrim")
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(Color::BLACK.alpha(0.32))
                .on_press(close),
        )
        .child(panel)
}
