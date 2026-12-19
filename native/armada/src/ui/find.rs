use super::*;
use crate::protocol::Item;
use rune::{Key, TextHighlight};
use rune_kit::headless::markdown::find_source_ranges;

pub(super) fn view(s: &State, t: Theme) -> El {
    let f = &s.library.find;
    let count = if f.pending {
        "Searching".to_owned()
    } else if f.field.text.trim().is_empty() {
        String::new()
    } else if f.result.total_matches == 0 {
        "No matches".to_owned()
    } else {
        format!(
            "{} of {}",
            f.result.active_index + 1,
            f.result.total_matches
        )
    };
    let disable = f.pending || f.result.total_matches == 0;
    col()
        .w_full()
        .child(
            row()
                .w_full()
                .h(46.)
                .center_y()
                .px(14.)
                .gap(6.)
                .child(icon(&ic::SEARCH, 16.).color(t.muted))
                .child(
                    text_input(&f.field, TextStyle::new(13.5, 440.))
                        .key("find-thread")
                        .label("Find in conversation")
                        .single_line()
                        .w(0.)
                        .min_w(0.)
                        .grow(1.)
                        .h(32.)
                        .px(7.)
                        .color(t.ink)
                        .placeholder("Find in conversation", t.muted)
                        .on_edit(|s: &mut State| &mut s.library.find.field)
                        .on_input_change(|_: &mut State, tx| tx.request_poll())
                        .on_key_preview(|s: &mut State, key, _| {
                            if key.key == Key::Enter {
                                s.next_hit(key.mods.shift);
                                true
                            } else {
                                false
                            }
                        }),
                )
                .child(
                    label(
                        f.result.error.as_ref().unwrap_or(&count),
                        12.5,
                        460.,
                        if f.result.error.is_some() {
                            t.error
                        } else {
                            t.muted
                        },
                    )
                    .max_w(156.)
                    .truncate(),
                )
                .child(
                    t.tool("previous-match", "Previous match", &ic::CHEVRON_UP)
                        .disabled(disable)
                        .on_press(|s: &mut State| s.next_hit(true)),
                )
                .child(
                    t.tool("next-match", "Next match", &ic::CHEVRON_DOWN)
                        .disabled(disable)
                        .on_press(|s: &mut State| s.next_hit(false)),
                )
                .child(t.tool("close-find", "Close find", &ic::CLOSE).on_press(
                    |s: &mut State, tx: &mut Tx| {
                        s.clear_find();
                        tx.focus("composer", false)
                    },
                )),
        )
        .child(t.separator())
}

pub(super) fn plain(s: &State, t: Theme, item: &Item, block: El) -> El {
    let f = &s.library.find;
    let query = f.field.text.trim();
    if !f.open || query.is_empty() || f.result.error.is_some() {
        return block;
    }
    let active = f.active(item);
    block.text_highlights(
        find_source_ranges(&item.text, query, false)
            .into_iter()
            .enumerate()
            .map(|(index, range)| {
                if Some(index) == active {
                    TextHighlight::new(range, t.warning.alpha(0.57))
                        .radius(3.)
                        .key("active-thread-hit")
                } else {
                    TextHighlight::new(range, t.warning.alpha(0.23)).radius(3.)
                }
            }),
    )
}

pub(super) fn markdown(s: &State, item: &Item) -> rune_kit::Markdown {
    use rune_kit::markdown::{self, Case, Highlight};
    if let Some(preview) = super::plans::preview(s, item) {
        return rune_kit::Markdown::new(preview);
    }
    let block = rune_kit::Markdown::new(&item.text);
    let f = &s.library.find;
    let query = f.field.text.trim();
    if !f.open || query.is_empty() || f.result.error.is_some() {
        return block;
    }
    let active = f.active(item);
    let ranges = markdown::find(&item.text, query, Case::Insensitive);
    block.highlights(ranges.into_iter().enumerate().map(|(index, ranges)| {
        let style = if Some(index) == active {
            Highlight::current().key("active-thread-hit")
        } else {
            Highlight::new().key(format!("{}-mark-{index}", item.id))
        };
        (ranges, style)
    }))
}
