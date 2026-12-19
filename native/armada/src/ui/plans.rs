use super::*;
use crate::protocol::Item;

pub(super) fn preview<'a>(s: &State, item: &'a Item) -> Option<&'a str> {
    if s.library.find.open || s.details.expanded.contains(&item.id) {
        return None;
    }
    item.plan.as_ref()?.preview.as_deref()
}

pub(super) fn header(s: &State, item: &Item, t: Theme) -> El {
    let title = if preview(s, item).is_some() {
        item.plan.as_ref().and_then(|p| p.title.as_deref())
    } else {
        None
    };
    let mut line = row()
        .w_full()
        .center_y()
        .gap(7.)
        .child(icon(&ic::FILE_TEXT, 16.).color(t.accent))
        .child(label("Plan", 13., 600., t.accent));
    if let Some(title) = title {
        line = line.child(label(title, 15., 620., t.ink).shrink().truncate());
    }
    line
}

pub(super) fn actions(s: &State, item: &Item, t: Theme, mut tools: El) -> El {
    let Some(plan) = item.plan.as_ref() else {
        return tools;
    };
    let id = item.id.clone();
    tools = tools.child(
        t.chip(format!("save-plan-{id}"), "Save plan…", &ic::FILE_TEXT)
            .on_press(move |s: &mut State, tx: &mut Tx| s.save_plan(&id, tx)),
    );
    if plan.preview.is_some() && !s.library.find.open {
        let id = item.id.clone();
        let (text, arrow) = if s.details.expanded.contains(&id) {
            ("Collapse", &ic::CHEVRON_UP)
        } else {
            ("Expand", &ic::CHEVRON_DOWN)
        };
        tools = tools.child(t.chip(format!("toggle-plan-{id}"), text, arrow).on_press(
            move |s: &mut State, tx: &mut Tx| {
                if !s.details.expanded.remove(&id) {
                    s.details.expanded.insert(id.clone());
                }
                tx.scroll_into_view(format!("item-{id}"));
            },
        ));
    }
    tools
}

pub(super) fn save(s: &State, t: Theme, mut list: El) -> El {
    if let Some(message) = &s.export.error {
        list = list.child(
            label(message, 13., 480., t.warning)
                .w_full()
                .wrap()
                .padding(5.),
        );
    }
    if s.export.pending.is_some() {
        return list.child(label("Saving…", 13., 480., t.muted));
    }
    let local = s.export.local;
    let title = if local {
        "Save on this computer"
    } else {
        "Save in workspace"
    };
    let where_to = if local {
        "This computer".to_owned()
    } else {
        format!(
            "{} · {}",
            s.environment_name(),
            s.workspace_cwd().unwrap_or_default()
        )
    };
    let mut actions = row().w_full().gap(8.).center_y();
    if !local {
        actions = actions.child(
            t.button("plan-local", "Save on this computer…")
                .on_press(State::choose_plan_destination),
        );
    }
    list.child(
        label(where_to, 13., 480., t.muted)
            .w_full()
            .wrap()
            .padding(5.),
    )
    .child(
        actions.child(spacer()).child(
            t.primary("write-plan", title)
                .disabled(s.field.text.trim().is_empty() || (!local && !s.workspace.writable))
                .on_press(State::write_plan),
        ),
    )
}
