use super::*;
use crate::forge::Row;

fn filters(s: &State, t: Theme) -> El {
    let f = &s.forge;
    let mut options = col().key("forge-filters").w_full().padding(10.).gap(5.);
    options = options.child(
        row()
            .w_full()
            .gap(5.)
            .center_y()
            .child(
                text_input(&f.search, TextStyle::new(13.5, 450.))
                    .key("forge-search")
                    .label("Search by title or number")
                    .single_line()
                    .h(35.)
                    .w(0.)
                    .grow(1.)
                    .color(t.ink)
                    .placeholder(
                        if f.kind == Kind::Pulls {
                            "Search pull requests…"
                        } else {
                            "Search issues…"
                        },
                        t.muted,
                    )
                    .px(10.)
                    .py(8.)
                    .radius(8.)
                    .fill(t.bg)
                    .border(1., t.line)
                    .on_edit(|s: &mut State| &mut s.forge.search)
                    .on_submit(State::search_forge),
            )
            .child(
                t.tool("forge-find", "Search", &ic::SEARCH)
                    .on_press(State::search_forge),
            )
            .child(
                t.button(
                    "forge-scope",
                    if f.all_projects {
                        "All projects"
                    } else {
                        "This project"
                    },
                )
                .help(s.project().map_or("All projects", |p| &p.title))
                .disabled(s.project().is_none())
                .on_press(|s: &mut State, tx: &mut Tx| {
                    s.forge.all_projects = !s.forge.all_projects;
                    s.search_forge(tx);
                }),
            ),
    );
    let mut state = row().w_full().gap(2.);
    for &filter in f.kind.filters() {
        state = state.child(
            t.button(format!("state-{filter}"), title(filter))
                .px(9.)
                .fill(if f.state == filter {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.forge.state = filter;
                    s.search_forge(tx);
                }),
        );
    }
    options.child(state).child({
        let mut line = row().w_full().gap(2.);
        for &filter in f.kind.involvement() {
            let name = match filter {
                "all" => "Everyone",
                "authored" => "By me",
                "reviewing" => "My reviews",
                "mentioned" => "Mentions",
                _ => "Assigned to me",
            };
            line = line.child(
                t.button(format!("involved-{filter}"), name)
                    .px(7.)
                    .fill(if f.author == filter {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .on_press(move |s: &mut State, tx: &mut Tx| {
                        s.forge.author = filter;
                        s.search_forge(tx);
                    }),
            );
        }
        line
    })
}

fn entry(t: Theme, row_data: &Row, all: bool) -> El {
    let item = &row_data.item;
    let reference = row_data.reference.clone();
    let mut data = col()
        .key(format!("forge-row-{reference:?}"))
        .w_full()
        .gap(5.)
        .label(format!("{} · {}", item.display_key, item.title))
        .role("button")
        .focusable(true)
        .padding(11.)
        .radius(9.)
        .fill(t.surface)
        .border(1., t.line)
        .hover_fill(t.hover)
        .on_press(move |s: &mut State, tx: &mut Tx| s.read_forge(reference.clone(), tx))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .child(badge(t, item))
                .child(
                    label(&item.scope, 12.5, 500., t.muted)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .child(label(&item.display_key, 12.5, 580., t.muted)),
        )
        .child(
            label(&item.title, 14.5, 590., t.ink)
                .w_full()
                .wrap_anywhere(),
        );
    let mut metadata = vec![];
    if all {
        metadata.push(item.project.clone());
    }
    if let Some(author) = &item.author {
        metadata.push(author.clone());
    }
    metadata.push(date(&item.updated_at).to_owned());
    if let Some(count) = item.comment_count
        && count != 0
    {
        metadata.push(format!(
            "{count} comment{}",
            if count == 1 { "" } else { "s" }
        ));
    }
    data = data.child(
        row()
            .w_full()
            .center_y()
            .gap(5.)
            .child(
                label(metadata.join(" · "), 12., 460., t.muted)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
            .child(counter(t, "delta", item.additions, item.deletions)),
    );
    let mut details = vec![];
    if let Some(stack) = &item.stack {
        details.push(format!(
            "Stack #{} · {} of {}",
            stack.number, stack.position, stack.size
        ));
    }
    if let Some(checks) = &item.checks {
        details.push(format!("Checks {checks}"));
    }
    if let Some(decision) = &item.decision {
        details.push(title(decision));
    }
    if item.conflict {
        details.push("Conflicts".into());
    }
    if !details.is_empty() {
        data = data.child(
            label(
                details.join(" · "),
                12.,
                510.,
                if item.conflict {
                    t.error
                } else {
                    tone(t, item.checks.as_deref().unwrap_or(""))
                },
            )
            .key("signals")
            .w_full()
            .wrap_anywhere(),
        );
    }
    if !item.labels.is_empty() {
        data = data.child(info(t, item.labels.join("   ")).key("labels"));
    }
    data
}

pub(super) fn view(s: &State, t: Theme, panel: El) -> El {
    let f = &s.forge;
    let panel = panel.child(filters(s, t)).child(t.separator());
    let Some(result) = &f.listing else {
        return panel;
    };
    let mut body = col().w_full().padding(10.).gap(7.);
    for (index, message) in result
        .errors
        .iter()
        .chain(result.unconfigured.iter())
        .enumerate()
    {
        body = body.child(
            label(message, 13., 490., t.warning)
                .key(format!("host-{index}"))
                .w_full()
                .wrap_anywhere(),
        );
    }
    for item in &result.rows {
        body = body.child(entry(t, item, f.all_projects));
    }
    if result.rows.is_empty() && result.errors.is_empty() {
        let subject = if f.kind == Kind::Pulls {
            "pull requests"
        } else {
            "issues"
        };
        body = body.child(
            info(t, format!("No {subject} match this view."))
                .key("forge-empty")
                .padding(10.),
        );
    }
    if !result.cursors.is_empty() {
        body = body.child(
            t.button("forge-more", "Load more")
                .disabled(f.dirty() || f.loading())
                .on_press(|s: &mut State, tx: &mut Tx| s.load_forge(true, false, tx)),
        );
    } else if result.truncated {
        body = body.child(
            info(t, "Some results are missing. Narrow your search.").key("truncated-results"),
        );
    }
    panel.child(scroll("forge-list").child(body))
}
