use super::*;
use crate::capture::portal;
use rune::SurfaceFit;
use rune_kit::{Checkbox, Kit, ShortcutRecorder};

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

pub(super) fn view(s: &State, t: Theme, mut list: El, height: f32) -> El {
    let c = &s.capture;
    let picker = portal();
    list = list.gap(10.);
    if let Some(message) = &c.notice {
        list = list.child(label(message.clone(), 13., 500., t.ink).w_full().wrap());
    }
    if c.waiting() {
        return list.child(hint(
            t,
            if picker {
                "Choose an image in the desktop screenshot picker."
            } else {
                "Switch to the window you want to capture. Press Escape here to cancel."
            },
        ));
    }
    if let Some(p) = &c.preview {
        let (w, h) = p.dimensions;
        if p.image.error().is_some() {
            list = list.child(hint(
                t,
                "Could not load the preview. Retake the screenshot to try again.",
            ));
        }
        list = list
            .child(
                el().w_full()
                    .h((height * 0.78 - 304.).clamp(110., 380.))
                    .radius(8.)
                    .fill(t.bg)
                    .pixels_fit(p.image.pixels(), SurfaceFit::Fit),
            )
            .child(hint(
                t,
                format!("{w} × {h}   ·   Draft on {}", s.environment_name()),
            ));
        if !picker {
            let details = if p.info.window_title.is_empty() {
                p.info.app_name.clone()
            } else {
                format!("{}  ·  {}", p.info.app_name, p.info.window_title)
            };
            list = list.child(
                Checkbox::new(c.include_details)
                    .label("Include app name and window title")
                    .description(details)
                    .wrap_anywhere()
                    .on_toggle(|s: &mut State| {
                        s.capture.include_details = !s.capture.include_details
                    })
                    .build(&Kit::neutral(t.dark)),
            );
        }
        return list.child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(t.button("retake", "Retake").on_press(State::start_capture))
                .child(spacer())
                .child(
                    t.button("discard-capture", "Discard")
                        .on_press(State::close_panel),
                )
                .child(if s.can_capture() && p.image.is_ready() {
                    t.primary("attach-capture", "Add to draft")
                        .on_press(State::attach_capture)
                } else {
                    el()
                }),
        );
    }
    if s.can_capture() {
        let (explanation, button) = if picker {
            (
                "Use the desktop picker, then review the screenshot before adding it to your draft.",
                "Choose screenshot…",
            )
        } else {
            (
                "Switch to the window you want within three seconds. Review the screenshot here before adding it to your draft.",
                "Capture in 3 seconds",
            )
        };
        list = list.child(hint(t, explanation)).child(
            row().w_full().child(
                t.primary("begin-capture", button)
                    .on_press(State::start_capture),
            ),
        );
    } else {
        list = list.child(hint(
            t,
            "Open a draft with room for an attachment to capture a window.",
        ));
    }
    if s.windows.detached() {
        return list;
    }
    list = list
        .child(t.separator())
        .child(label("Global shortcut", 13., 600., t.ink))
        .child(hint(
            t,
            if picker {
                "Open the screenshot picker from another app."
            } else {
                "Capture the focused window immediately from another app. You still review it here."
            },
        ))
        .child(
            row()
                .w_full()
                .gap(10.)
                .center_y()
                .child(
                    ShortcutRecorder::new("capture-key", &c.recorder, |s: &mut State| {
                        &mut s.capture.recorder
                    })
                    .label("Global capture shortcut")
                    .on_change(|s: &mut State, key, _| s.bind_capture(key))
                    .build(&Kit::neutral(t.dark)),
                )
                .child(spacer())
                .child(if c.shortcut.is_some() {
                    t.button("remove-hotkey", "Disable")
                        .on_press(State::clear_capture_shortcut)
                } else {
                    el()
                }),
        );
    list
}
