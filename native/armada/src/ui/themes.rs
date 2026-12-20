use super::*;
use crate::themes::Colors;

fn preview(t: Theme, dark: bool, colors: Option<Colors>) -> El {
    let p = Theme::new(dark, colors);
    row()
        .size(46., 28.)
        .radius(6.)
        .border(1., t.line)
        .fill(p.bg)
        .child(el().w(13.).h_full().radius(5.).fill(p.side))
        .child(
            col()
                .grow(1.)
                .px(5.)
                .gap(4.)
                .center_y()
                .h_full()
                .child(el().w(18.).h(3.).radius(2.).fill(p.ink))
                .child(el().w(11.).h(5.).radius(3.).fill(p.accent)),
        )
}

fn option(t: Theme, key: String, title: &str, note: Option<&str>, picked: bool, look: El) -> El {
    let mut text = col()
        .grow(1.)
        .shrink()
        .child(label(title, 13.5, 480., if picked { t.accent } else { t.ink }).truncate());
    if let Some(note) = note {
        text = text.child(label(note, 12., 450., t.muted).truncate());
    }
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(title)
        .w_full()
        .gap(10.)
        .px(8.)
        .py(6.)
        .center_y()
        .radius(7.)
        .fill(if picked { t.tint } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .child(look)
        .child(text)
        .child(if picked {
            icon(&ic::CHECK, 16.).color(t.accent)
        } else {
            el()
        })
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    for (dark, heading) in [(false, "Light"), (true, "Dark")] {
        let current = s.themes.chosen.get(dark);
        list = list
            .child(label(heading, 13., 620., t.muted).padding(9.))
            .child(
                option(
                    t,
                    format!("theme-{heading}-armada"),
                    "Armada",
                    None,
                    current.is_none(),
                    preview(t, dark, None),
                )
                .on_press(move |s: &mut State| s.choose_theme(dark, None)),
            );
        if let Some(picked) = current.filter(|p| !s.themes.list.iter().any(|c| c.id == p.id)) {
            list = list.child(option(
                t,
                format!("theme-{heading}-saved"),
                &picked.label,
                Some("Saved colors, waiting for the server"),
                true,
                preview(t, dark, Some(picked.colors)),
            ));
        }
        for choice in &s.themes.list {
            let Some(colors) = choice.colors(dark) else {
                continue;
            };
            let note = if choice.css {
                Some("Custom theme. Its custom CSS does not apply here")
            } else if choice.custom {
                Some("Custom theme")
            } else {
                None
            };
            let id = choice.id.clone();
            list = list.child(
                option(
                    t,
                    format!("theme-{heading}-{}", choice.id),
                    &choice.label,
                    note,
                    current.is_some_and(|p| p.id == choice.id),
                    preview(t, dark, Some(colors)),
                )
                .on_press(move |s: &mut State| s.choose_theme(dark, Some(id.clone()))),
            );
        }
    }
    list
}
