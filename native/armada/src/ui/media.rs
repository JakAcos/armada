use super::*;
use crate::{attachments::Attachment, media::Content, protocol::Item};
use rune::SurfaceFit;

pub(super) fn links(mut block: El, item: &Item, t: Theme) -> El {
    for file in &item.attachments {
        let glyph = if file.mime_type.starts_with("image/") {
            &ic::FILE_IMAGE
        } else {
            &ic::FILE
        };
        let file = file.clone();
        block = block.child(
            row()
                .w_full()
                .child(
                    t.chip(
                        format!("attachment-{}-{}", item.id, file.id),
                        file.description(),
                        glyph,
                    )
                    .border(1., t.line)
                    .shrink()
                    .on_press(move |s: &mut State| s.show_attachment(file.clone())),
                )
                .child(spacer()),
        );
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
    list = list.gap(10.).child(
        label(p.file.description(), 13., 550., t.ink)
            .w_full()
            .truncate(),
    );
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
    list = list.child(actions.child(spacer()).child(if p.saving.is_some() {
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
