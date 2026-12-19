use super::*;
use crate::browser::protocol::Dialog;

fn title(t: Theme, value: &str) -> El {
    label(value, 15., 600., t.ink).w_full().wrap()
}
fn detail(t: Theme, value: &str) -> El {
    label(value, 13., 460., t.muted).w_full().wrap()
}
fn body(key: &'static str) -> El {
    scroll(key).padding(18.).gap(10.)
}
fn done(t: Theme) -> El {
    t.button("browser-done", "Done")
        .on_press(|s: &mut State| s.browser_sheet(Sheet::None))
}
fn field(t: Theme, edit: &rune::TextEdit, key: &'static str, hint: &str) -> El {
    text_input(edit, TextStyle::new(14., 450.))
        .key(key)
        .single_line()
        .h(37.)
        .w_full()
        .px(10.)
        .py(9.)
        .radius(7.)
        .border(1., t.line)
        .color(t.ink)
        .fill(t.bg)
        .placeholder(hint, t.muted)
        .label(hint)
}
fn dialog(b: &Browser, t: Theme, d: &Dialog) -> El {
    let auth = d.auth_challenge_id.is_some();
    let mut panel = body("browser-dialog")
        .child(title(
            t,
            if auth {
                "Sign in to this page"
            } else {
                "This page says"
            },
        ))
        .child(detail(t, &d.message));
    if auth || d.kind == "prompt" {
        panel = panel.child(
            field(
                t,
                &b.view.prompt,
                "browser-answer",
                if auth { "Username" } else { "Response" },
            )
            .on_edit(|s: &mut State| &mut s.browser.view.prompt)
            .on_submit(move |s: &mut State, tx: &mut Tx| {
                if auth {
                    tx.focus("browser-password", false)
                } else {
                    s.answer_browser_dialog(true)
                }
            }),
        );
    }
    if auth {
        panel = panel.child(
            field(t, &b.view.password, "browser-password", "Password")
                .on_edit(|s: &mut State| &mut s.browser.view.password)
                .on_submit(|s: &mut State, _| s.answer_browser_dialog(true)),
        );
    }
    let mut buttons = row().w_full().center_y().gap(7.).child(spacer());
    if d.kind != "alert" {
        buttons = buttons.child(
            t.button("browser-dismiss", "Cancel")
                .on_press(|s: &mut State| s.answer_browser_dialog(false)),
        );
    }
    panel.child(
        buttons.child(
            t.primary("browser-accept", if auth { "Sign in" } else { "OK" })
                .on_press(|s: &mut State| s.answer_browser_dialog(true)),
        ),
    )
}

fn option(t: Theme, key: &str, text: &str, active: bool) -> El {
    t.button(key.to_owned(), text)
        .border(1., if active { t.accent } else { t.line })
        .fill(if active { t.tint } else { Color::TRANSPARENT })
}

fn options(b: &Browser, t: Theme) -> El {
    let mut panel = body("browser-options-list").child(
        row()
            .w_full()
            .center_y()
            .child(label("Preview settings", 16., 600., t.ink))
            .child(spacer())
            .child(done(t)),
    );
    if b.allowed {
        panel = panel.child(
            t.button("browser-servers", "Choose a local server")
                .border(1., t.line)
                .on_press(|s: &mut State| s.browser_sheet(Sheet::Servers)),
        );
    }
    let Some(tab) = b.tab() else { return panel };
    if !tab.nav_status.url.is_empty() {
        let url = tab.nav_status.url.clone();
        panel = panel.child(
            t.button("browser-copy-url", "Copy page address")
                .border(1., t.line)
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(url.clone())),
        );
    }
    if b.view.image.is_some() {
        panel = panel.child(
            t.button("browser-copy-frame", "Copy screenshot")
                .border(1., t.line)
                .on_press(|s: &mut State, tx: &mut Tx| s.copy_browser_image(tx)),
        );
    }
    if b.view.owned() {
        let size = tab.viewport.as_ref().and_then(|v| v.width.zip(v.height));
        panel = panel.child(t.separator()).child(title(t, "Viewport"));
        for (name, dimensions) in [
            ("Fit panel", None),
            ("Phone   393 × 852", Some((393, 852))),
            ("Tablet   768 × 1024", Some((768, 1024))),
            ("Laptop   1440 × 900", Some((1440, 900))),
            ("Desktop   1920 × 1080", Some((1920, 1080))),
        ] {
            panel = panel.child(option(t, name, name, size == dimensions).on_press(
                move |s: &mut State| {
                    let setting = match dimensions {
                        None => json!({"_tag":"fill"}),
                        Some((w, h)) => json!({"_tag":"freeform","width":w,"height":h}),
                    };
                    s.browser_input(json!({"type":"viewport","setting":setting}));
                    s.browser_sheet(Sheet::None);
                },
            ));
        }
    }
    if !b.allowed {
        return panel;
    }
    let mut looks = row().center_y().gap(6.);
    for (style, name) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
        looks = looks.child(
            option(
                t,
                style,
                name,
                tab.color_scheme.as_deref().unwrap_or("system") == style,
            )
            .on_press(move |s: &mut State| s.adjust_browser(json!({"colorScheme":style}))),
        );
    }
    let mut zoom = row().w_full().center_y().gap(5.).scroll_x();
    for zoom_factor in [0.5, 0.75, 1., 1.25, 1.5, 2.] {
        let name = format!("{}%", (zoom_factor * 100.) as u32);
        zoom = zoom.child(
            option(
                t,
                &name,
                &name,
                tab.zoom_factor.unwrap_or(1.) == zoom_factor,
            )
            .on_press(move |s: &mut State| s.adjust_browser(json!({"zoomFactor":zoom_factor}))),
        );
    }
    panel = panel
        .child(title(t, "Appearance"))
        .child(looks)
        .child(title(t, "Page zoom"))
        .child(zoom)
        .child(t.separator())
        .child(
            t.button("browser-hard", "Reload without cache")
                .on_press(|s: &mut State| s.adjust_browser(json!({"hardReload":true}))),
        );
    for kind in ["cache", "cookies"] {
        panel = panel.child(
            t.button(format!("browser-clear-{kind}"), format!("Clear {kind}…"))
                .on_press(move |s: &mut State| s.browser_sheet(Sheet::Clear(kind))),
        );
    }
    panel
}
fn servers(b: &Browser, t: Theme) -> El {
    let mut list = body("browser-servers-list").child(
        row()
            .w_full()
            .center_y()
            .child(label("Local servers", 16., 600., t.ink))
            .child(spacer())
            .child(done(t)),
    );
    if b.servers.is_empty() {
        return list.child(detail(
            t,
            "Waiting for a development server. You can also enter an address above.",
        ));
    }
    for server in &b.servers {
        let url = server.url.clone();
        list = list.child(
            col()
                .key(format!("open-{}", server.url))
                .w_full()
                .gap(3.)
                .padding(10.)
                .radius(8.)
                .hover_fill(t.hover)
                .border(1., t.line)
                .role("button")
                .label(&server.url)
                .focusable(true)
                .child(label(&server.url, 14., 540., t.ink).w_full().truncate())
                .child(detail(
                    t,
                    server.process_name.as_deref().unwrap_or("Local server"),
                ))
                .on_press(move |s: &mut State| s.open_browser_url(&url)),
        );
    }
    list
}

pub(super) fn view(b: &Browser, t: Theme) -> Option<El> {
    let v = &b.view;
    match b.sheet {
        Sheet::Options => return Some(options(b, t)),
        Sheet::Servers => return Some(servers(b, t)),
        Sheet::Clear(kind) => return Some(
            body("confirm-clear")
                .child(title(t, &format!("Clear browser {kind}?")))
                .child(detail(
                    t,
                    "This affects pages sharing this profile. Clearing cookies can sign you out.",
                ))
                .child(
                    row()
                        .w_full()
                        .gap(6.)
                        .child(spacer())
                        .child(
                            t.button("cancel-clear", "Cancel")
                                .on_press(|s: &mut State| s.browser_sheet(Sheet::None)),
                        )
                        .child(t.primary("clear-now", format!("Clear {kind}")).on_press(
                            move |s: &mut State| s.adjust_browser(json!({"clear":kind})),
                        )),
                ),
        ),
        Sheet::Upload | Sheet::Save(_) => {
            let upload = b.sheet == Sheet::Upload;
            return Some(
                body("browser-file-path")
                    .child(title(
                        t,
                        if upload {
                            "Choose a file to send to this page"
                        } else {
                            "Save download"
                        },
                    ))
                    .child(
                        field(t, &b.field, "browser-path", "Absolute file path")
                            .on_edit(|s: &mut State| &mut s.browser.field)
                            .on_submit(|s: &mut State, _| s.submit_browser_path()),
                    )
                    .child(
                        row()
                            .w_full()
                            .gap(6.)
                            .child(spacer())
                            .child(
                                t.button("browser-file-cancel", "Cancel")
                                    .on_press(|s: &mut State| s.browser_sheet(Sheet::None)),
                            )
                            .child(
                                t.primary(
                                    "browser-file-ok",
                                    if upload { "Upload" } else { "Save" },
                                )
                                .on_press(State::submit_browser_path),
                            ),
                    ),
            );
        }
        Sheet::None => {}
    }
    if v.owned() {
        if let Some(dialogue) = v.control.as_ref().and_then(|c| c.dialog.as_ref()) {
            return Some(dialog(b, t, dialogue));
        }
        if let Some(menu) = &v.menu {
            let mut list = body("browser-menu").child(title(t, "Select an option"));
            for (index, item) in menu.options.iter().enumerate() {
                let id = menu.id.clone();
                list = list.child(
                    option(
                        t,
                        &format!("item-{index}"),
                        &item.label,
                        index as i32 == menu.selected_index,
                    )
                    .disabled(item.disabled)
                    .opacity(if item.disabled { 0.45 } else { 1. })
                    .on_press(move |s: &mut State| {
                        s.browser_input(json!({"type":"selectMenu","id":id,"index":index}))
                    }),
                );
            }
            let id = menu.id.clone();
            return Some(list.child(t.button("select-cancel", "Cancel").on_press(
                move |s: &mut State| {
                    s.browser_input(json!({"type":"selectMenu","id":id,"index":-1}))
                },
            )));
        }
        if let Some(chooser) = &v.chooser {
            let prompt = if chooser.multiple {
                "Choose files for this page"
            } else {
                "Choose a file for this page"
            };
            let mut panel = body("browser-file-chooser").child(title(t, prompt));
            if !chooser.accept.is_empty() {
                panel = panel.child(detail(t, &chooser.accept))
            }
            return Some(
                panel
                    .child(detail(
                        t,
                        "Selected files are sent to the environment running this page.",
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.)
                            .child(spacer())
                            .child(
                                t.button("browser-picker-cancel", "Cancel")
                                    .on_press(|s: &mut State| s.upload_browser_files(&[])),
                            )
                            .child(
                                t.primary("browser-picker", "Choose…")
                                    .on_press(State::pick_browser_files),
                            ),
                    ),
            );
        }
    }
    if let Some(file) = v.downloads.first() {
        let id = file.download_id;
        return Some(
            body("browser-download")
                .child(title(t, "Download ready"))
                .child(detail(
                    t,
                    &format!("{}   ·   {} bytes", file.file_name, file.size_bytes),
                ))
                .child(
                    row()
                        .w_full()
                        .gap(8.)
                        .child(spacer())
                        .child(t.button("browser-discard", "Dismiss").on_press(
                            move |s: &mut State| {
                                s.browser.view.downloads.retain(|d| d.download_id != id)
                            },
                        ))
                        .child(t.primary("browser-save", "Save as…").on_press(
                            move |s: &mut State, tx: &mut Tx| s.save_browser_download(id, tx),
                        )),
                ),
        );
    }
    None
}
