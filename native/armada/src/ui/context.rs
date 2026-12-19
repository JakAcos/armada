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

pub(super) fn references(bubble: El, item: &Item, t: Theme) -> El {
    let Some(context) = &item.context else {
        return bubble;
    };
    let mut links = row()
        .w_full()
        .gap(6.)
        .scroll_x()
        .key(format!("references-{}", item.id));
    let mut empty = true;
    for record in &context.records {
        if matches!(record.kind.as_str(), "image" | "file") {
            continue;
        }
        let record = record.clone();
        empty = false;
        links = links.child(
            t.chip(
                format!("context-{}-{}", item.id, record.context_id),
                format!("{} · {}", name(&record), record.label),
                &ic::FILE_TEXT,
            )
            .max_w(285.)
            .fill(t.tint)
            .on_press(move |s: &mut State| s.inspect_reference(record.clone())),
        );
    }
    if empty {
        bubble
    } else {
        bubble.child(links.child(spacer()))
    }
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let Some(record) = s.references.preview.as_ref() else {
        return list;
    };
    let data = &record.data;
    let mut list = list
        .gap(10.)
        .child(label(name(record), 12., 560., t.accent))
        .child(label(&record.label, 16., 580., t.ink).w_full().wrap());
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
        "name",
        "targetSummary",
    ] {
        if let Some(value) = data[field]
            .as_str()
            .filter(|text| !text.is_empty() && *text != record.label)
        {
            list = list.child(
                label(value, 13.5, 440., t.ink)
                    .w_full()
                    .wrap()
                    .selectable(true),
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
