use super::*;
use crate::{attachments::Attachment, media::Content, protocol::Item};
use rune::SurfaceFit;

pub(super) fn visible(
    row: El,
    s: &State,
    key: String,
    request: impl Fn(&State) -> serde_json::Value + 'static,
) -> El {
    let target = s.target.clone();
    let watch = key.clone();
    let mounted = target.clone();
    row.key(key.clone())
        .on_visible(move |s: &mut State, on, _| {
            if s.target == target {
                let input = on.then(|| request(s));
                s.picture_visibility(&watch, input);
            }
        })
        .on_unmount(move |s: &mut State, _| {
            if s.target == mounted {
                s.picture_visibility(&key, None);
            }
        })
}

fn image_key(item: &Item, href: &str) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    href.hash(&mut hash);
    format!("embed-{}-{:x}", item.id, hash.finish())
}

pub(super) fn images(s: &State, item: &Item, md: rune_kit::Markdown) -> rune_kit::Markdown {
    if item.pictures.is_empty() {
        return md;
    }
    let loaded = item
        .pictures
        .iter()
        .filter_map(|href| {
            let image = s.details.pictures.image(&image_key(item, href))?;
            Some((href.clone(), image.clone()))
        })
        .collect::<Vec<_>>();
    md.missing_image(rune_kit::markdown::MissingImage::AltText)
        .images(move |src| {
            loaded
                .iter()
                .find(|(href, _)| href == src)
                .map(|(_, image)| image.clone())
        })
        .image_frame(|el, frame| {
            let src = frame.src.to_owned();
            el.on_press(move |s: &mut State, tx: &mut Tx| s.message_link(&src, tx))
        })
}

pub(super) fn links(s: &State, mut block: El, item: &Item, t: Theme) -> El {
    for href in &item.pictures {
        let key = image_key(item, href);
        let url = href.clone();
        let external = href.starts_with("https://") || href.starts_with("http://");
        let title = if external {
            "Open linked image"
        } else {
            href.rsplit(['/', '\\']).next().unwrap_or("Open image")
        };
        let link = t
            .chip(format!("open-{key}"), title, &ic::FILE_IMAGE)
            .help(href.chars().take(512).collect::<String>())
            .border(1., t.line)
            .shrink()
            .on_press(move |s: &mut State, tx: &mut Tx| s.message_link(&url, tx));
        let line = row().w_full().child(link).child(spacer());
        let href = href.clone();
        let link = if external || s.target.thread.is_none() {
            line
        } else {
            visible(line, s, key, move |s| {
                json!({
                    "action": "inlineImage",
                    "threadId": s.target.thread,
                    "input": {"cwd": s.workspace_cwd(), "href": href, "literal": false}
                })
            })
        };
        block = block.child(link);
    }
    for file in &item.attachments {
        let image = file.mime_type.starts_with("image/");
        let key = format!("attachment-{}-{}", item.id, file.id);
        let mut button = col()
            .gap(5.)
            .focusable(true)
            .role("button")
            .label(file.name.clone())
            .radius(7.)
            .border(1., t.line)
            .hover_fill(t.hover)
            .shrink()
            .padding(6.);
        if image
            && let Some(preview) = s.details.pictures.image(&key)
            && let Some([w, h]) = preview.size()
        {
            let scale = (340. / w.max(1) as f32).min(182. / h.max(1) as f32).min(1.);
            button = button.child(
                el().w(w as f32 * scale)
                    .max_w_full()
                    .h(h as f32 * scale)
                    .radius(4.)
                    .pixels_fit(preview.pixels(), SurfaceFit::Fit),
            );
        }
        let glyph = if image { &ic::FILE_IMAGE } else { &ic::FILE };
        let stored = file.clone();
        button = button
            .child(
                row()
                    .center_y()
                    .gap(6.)
                    .child(icon(glyph, 14.).color(t.muted))
                    .child(
                        label(file.description(), 12.5, 480., t.muted)
                            .shrink()
                            .truncate(),
                    ),
            )
            .on_press(move |s: &mut State| s.show_attachment(stored.clone()));
        let file = file.clone();
        let line = row().w_full().child(button).child(spacer());
        block = block.child(if image && file.size_bytes <= 10 * 1024 * 1024 {
            visible(line, s, key, move |_| file.request())
        } else {
            line.key(key)
        });
    }
    block
}

pub(super) fn thumbnail(t: Theme, file: &Attachment) -> El {
    if let Some(image) = &file.thumbnail
        && image.is_ready()
    {
        el().size(24., 24.)
            .pixels_fit(image.pixels(), SurfaceFit::Fit)
    } else {
        icon(&ic::FILE, 14.).color(t.muted)
    }
}

fn copy(s: &mut State, tx: &mut Tx) {
    let Some(preview) = &s.preview else { return };
    match &preview.content {
        Content::Text(text) => tx.copy(text.clone()),
        Content::Image(image) => tx.copy_image_then(image, |s: &mut State, result, _| {
            if result.is_err() {
                s.error = Some("Could not copy the image.".into());
            }
        }),
        _ => (),
    }
}

pub(super) fn view(s: &State, t: Theme, mut list: El, height: f32) -> El {
    let Some(p) = &s.preview else {
        return list;
    };
    list = list
        .gap(10.)
        .child(label(&p.description, 13., 550., t.ink).w_full().truncate());
    if let Some(notice) = p.notice {
        list = list.child(
            label(notice, 13., 500., t.muted)
                .key("attachment-notice")
                .w_full()
                .wrap(),
        );
    }
    if s.panel == Panel::SaveAttachment {
        return list.child(
            t.primary("save-file", "Save")
                .on_press(super::panels::submit),
        );
    }
    let mut actions = row().key("attachment-actions").w_full().center_y().gap(8.);
    if matches!(p.content, Content::Text(_))
        || matches!(&p.content, Content::Image(image) if image.is_ready())
    {
        actions = actions.child(t.chip("copy-attachment", "Copy", &ic::COPY).on_press(copy));
    }
    list = list.child(actions.child(spacer()).child(if !p.downloadable {
        spacer()
    } else if p.saving.is_some() {
        label("Saving…", 13., 500., t.muted)
    } else {
        t.primary("save-attachment", "Save as…")
            .on_press(State::choose_destination)
    }));
    let hint = |message: &str| {
        label(message, 13., 450., t.muted)
            .w_full()
            .wrap()
            .padding(14.)
    };
    list.child(match &p.content {
        Content::Image(image) if image.error().is_some() => hint("Could not decode this image."),
        Content::Image(image) if image.is_ready() => el()
            .w_full()
            .h((height * 0.78 - 250.).clamp(126., 540.))
            .fill(t.side)
            .radius(8.)
            .pixels_fit(image.pixels(), SurfaceFit::Fit),
        Content::Loading | Content::Image(_) => hint("Preparing preview…"),
        Content::Text(text) => label(text, 13., 440., t.ink)
            .w_full()
            .wrap()
            .padding(12.)
            .fill(t.side)
            .radius(8.)
            .selectable(true),
        Content::Unavailable => hint("Save the file to view it in another app."),
        Content::Failed => hint("Could not load the attachment. Reopen it to try again."),
    })
}
