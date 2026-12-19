use super::*;
use crate::context::Record;
use crate::protocol::Item;

fn name(record: &Record) -> &str {
    match record.kind.as_str() {
        "response" => "Reply",
        "environment" => "Machine",
        "thread" => "Thread",
        "terminal" => "Terminal",
        "review-comment" => "Review",
        "preview-annotation" => "Page",
        "element" => "Element",
        "mention" => "Path",
        "skill" => "Skill",
        _ => "Reference",
    }
}

pub(super) fn prompt(item: &Item, t: Theme) -> El {
    let mut block = label(&item.text, 14.5, 450., t.ink)
        .w_full()
        .wrap()
        .selectable(true);
    let Some(context) = &item.context else {
        return block;
    };
    let style = rune::PillStyle::new().bg(t.tint).fg(t.accent);
    block = block.pills(
        context
            .spans
            .iter()
            .map(|span| (span.start..span.end, style)),
    );
    for span in &context.spans {
        block = block.link(rune::Link::new(
            span.start..span.end,
            span.context_id.clone(),
        ));
    }
    let records = context.records.clone();
    block.on_link(move |s: &mut State, id, _| {
        if let Some(record) = records.iter().find(|record| record.context_id == id) {
            s.inspect_reference(record.clone());
        }
    })
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let Some(record) = s.references.preview.as_ref() else {
        return list;
    };
    let data = &record.data;
    let heading = data["pageTitle"]
        .as_str()
        .filter(|title| !title.is_empty())
        .unwrap_or(&record.label);
    let mut list = list
        .key(record.context_id.clone())
        .gap(10.)
        .child(label(name(record), 12., 560., t.accent))
        .child(label(heading, 16., 580., t.ink).w_full().wrap());
    if let Some(record) = s.draft_reference() {
        let mut actions = row().center_y().gap(8.);
        if matches!(
            record.kind.as_str(),
            "review-comment" | "preview-annotation"
        ) {
            actions = actions.child(
                t.button("edit-reference", "Edit comment")
                    .on_press(State::revise_comment),
            );
        }
        list = list.child(
            actions.child(
                t.button("remove-reference", "Remove from prompt")
                    .on_press(State::remove_reference),
            ),
        );
    }
    for field in [
        "sectionTitle",
        "filePath",
        "rangeLabel",
        "path",
        "pageTitle",
        "pageUrl",
        "comment",
        "text",
        "diff",
        "selector",
        "html",
        "htmlPreview",
        "styles",
        "name",
        "targetSummary",
    ] {
        if let Some(value) = data[field]
            .as_str()
            .filter(|text| !text.is_empty() && *text != heading)
        {
            let mut detail = label(value, 13.5, 440., t.ink)
                .w_full()
                .wrap()
                .selectable(true);
            if record.kind == "terminal"
                || matches!(field, "diff" | "html" | "htmlPreview" | "styles")
            {
                detail = detail
                    .font(TextStyle::new(12.5, 430.).lh(19.).mono())
                    .fill(t.side)
                    .padding(10.)
                    .radius(6.);
            }
            list = list.child(detail);
        }
    }
    if let Some(image) = &s.references.image {
        list = list.child(
            el().key("note-picture")
                .w_full()
                .h(195.)
                .radius(8.)
                .fill(t.side)
                .pixels_fit(image.pixels(), rune::SurfaceFit::Fit),
        );
    }
    if let Some(elements) = data["elements"].as_array() {
        for (i, element) in elements.iter().enumerate() {
            let preview = format!(
                "{}\n{}\n{}",
                element["selector"].as_str().unwrap_or(""),
                element["htmlPreview"].as_str().unwrap_or(""),
                element["styles"].as_str().unwrap_or("")
            );
            list = list.child(
                col()
                    .key(format!("page-element-{i}"))
                    .w_full()
                    .max_h(138.)
                    .scroll(ScrollSpec {
                        stick_bottom: false,
                    })
                    .child(
                        label(preview, 12., 430., t.ink)
                            .font(TextStyle::new(12., 430.).mono().lh(18.))
                            .selectable(true)
                            .w_full()
                            .wrap()
                            .fill(t.side)
                            .padding(10.)
                            .radius(7.),
                    ),
            );
        }
    }
    if let Some(opening) = data["citation"]["text"].as_str() {
        list = list.child(
            label(opening, 14., 440., t.ink)
                .w_full()
                .wrap()
                .selectable(true),
        );
    }
    if let Some(thread) = data["threadId"].as_str() {
        let thread = thread.to_owned();
        if let Some(machine) = s
            .connections
            .hosts
            .iter()
            .find(|host| Some(host.id.as_str()) == data["environmentId"].as_str())
        {
            list = list.child(label(&machine.label, 12.5, 460., t.muted));
            if s.target
                .environment
                .as_deref()
                .map_or(machine.primary, |id| id == machine.id)
            {
                list = list.child(t.button("reference-thread", "Open thread").on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.open_related(thread.clone(), tx);
                    },
                ));
            }
        }
    }
    if let Some(value) = data["text"]
        .as_str()
        .or_else(|| data["citation"]["text"].as_str())
    {
        let text = value.to_owned();
        list = list.child(
            t.button("copy-reference", "Copy text")
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(text.clone())),
        );
    }
    list
}
