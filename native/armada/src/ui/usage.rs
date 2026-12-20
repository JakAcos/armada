use super::*;
use crate::usage::{Breakdown, Chart, Limits, Metric, Period, Ready, Report};

const CHART_HEIGHT: f32 = 120.;

fn color(t: Theme, provider: &str) -> Color {
    match provider {
        "claude" | "claudeAgent" => Color::srgb(0xd97757),
        "grok" => t.ink.alpha(0.72),
        "cursor" => Color::srgb(0x8b8b8b),
        "opencode" => Color::srgb(0x5b9bbd),
        "antigravity" => Color::srgb(0x8c7bd1),
        "pi" => Color::srgb(0x4d9f8a),
        "muse" => Color::srgb(0x0866ff),
        _ => t.ink,
    }
}

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn tab(t: Theme, key: String, title: &str, selected: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .h(28.)
        .px(10.)
        .center()
        .radius(6.)
        .fill(if selected { t.tint } else { Color::TRANSPARENT })
        .hover_fill(t.hover)
        .child(label(
            title,
            12.5,
            520.,
            if selected { t.accent } else { t.muted },
        ))
}

fn controls(s: &State, t: Theme) -> El {
    let usage = &s.usage;
    let mut bar = row().key("usage-controls").w_full().gap(3.).center_y();
    for metric in Metric::ALL {
        bar = bar.child(
            tab(
                t,
                format!("usage-metric-{}", metric.title()),
                metric.title(),
                usage.metric == metric,
            )
            .on_press(move |s: &mut State| s.usage.metric = metric),
        );
    }
    bar = bar.child(spacer());
    if usage.metric != Metric::Limits {
        for period in Period::ALL {
            bar = bar.child(
                tab(
                    t,
                    format!("usage-period-{}", period.title()),
                    period.title(),
                    usage.period == period,
                )
                .on_press(move |s: &mut State| s.usage_period(period)),
            );
        }
    }
    bar
}

fn right(width: f32, body: El) -> El {
    row().w(width).justify_end().child(body)
}

fn providers(t: Theme, b: &Breakdown) -> El {
    let mut list = col().key("usage-providers").w_full().gap(8.);
    for p in &b.providers {
        list = list.child(
            col()
                .key(format!("usage-provider-{}", p.provider))
                .w_full()
                .gap(1.)
                .child(
                    row()
                        .w_full()
                        .gap(7.)
                        .center_y()
                        .child(dot(color(t, &p.provider)))
                        .child(label(&p.label, 13.5, 500., t.ink).truncate().shrink())
                        .child(label(&p.sessions, 11.5, 450., t.muted))
                        .child(spacer())
                        .child(label(&p.value, 13.5, 600., t.ink)),
                )
                .child(label(&p.detail, 12., 450., t.muted).pl(14.)),
        );
    }
    list
}

fn chart(t: Theme, chart: &Chart, metric: Metric) -> El {
    let tokens = metric == Metric::Tokens;
    let peak = chart
        .columns
        .iter()
        .map(|column| column.values(metric).0.iter().sum::<f32>())
        .fold(0., f32::max);
    let mut bars = row()
        .key("usage-chart")
        .w_full()
        .h(CHART_HEIGHT)
        .gap(if chart.columns.len() > 40 { 1. } else { 3. })
        .items_end();
    for (index, column) in chart.columns.iter().enumerate() {
        let (parts, figure) = column.values(metric);
        let mut bar = col()
            .key(format!("usage-bar-{index}"))
            .grow(1.)
            .h(CHART_HEIGHT)
            .justify_end()
            .help(format!("{} · {figure}", column.label));
        if peak <= 0. || parts.iter().all(|value| *value <= 0.) {
            bar = bar.child(el().w_full().h(1.).fill(t.line));
        }
        // The first provider sits at the bottom of each stack.
        for (provider, &value) in chart.providers.iter().zip(parts).rev() {
            if value > 0. && peak > 0. {
                bar = bar.child(
                    el().w_full()
                        .h((value / peak * CHART_HEIGHT).max(1.))
                        .fill(color(t, provider)),
                );
            }
        }
        bars = bars.child(bar);
    }
    let edge = |column: Option<&crate::usage::Column>| {
        label(column.map_or("", |c| c.label.as_str()), 11., 450., t.muted)
    };
    col()
        .w_full()
        .gap(5.)
        .child(label(
            match (chart.hourly, tokens) {
                (true, true) => "Hourly processed tokens",
                (true, false) => "Hourly cost",
                (false, true) => "Daily processed tokens",
                (false, false) => "Daily cost",
            },
            13.,
            560.,
            t.ink,
        ))
        .child(bars)
        .child(
            row()
                .w_full()
                .child(edge(chart.columns.first()))
                .child(spacer())
                .child(edge(chart.columns.last())),
        )
}

fn totals(t: Theme, ready: &Ready) -> El {
    let mut figures = row().key("usage-totals").w_full().gap(12.);
    for figure in &ready.totals {
        figures = figures.child(
            col()
                .grow(1.)
                .shrink()
                .gap(1.)
                .child(label(&figure.label, 11.5, 450., t.muted).truncate())
                .child(label(&figure.value, 14., 600., t.ink).truncate()),
        );
    }
    col()
        .w_full()
        .gap(6.)
        .child(label("Totals", 13., 560., t.ink))
        .child(figures)
}

fn models(t: Theme, b: &Breakdown) -> El {
    let head = |title: &str| label(title, 11.5, 450., t.muted);
    let mut table = col().key("usage-models").w_full().gap(2.).child(
        row()
            .w_full()
            .px(6.)
            .gap(8.)
            .child(head("#").w(22.))
            .child(head("Model").grow(1.))
            .child(right(78., head("Cost")))
            .child(right(56., head("Share")))
            .child(right(64., head("Tokens"))),
    );
    for (index, m) in b.models.iter().enumerate() {
        let shade = color(t, &m.provider);
        table = table.child(
            row()
                .key(format!("usage-model-{}-{}", m.provider, m.model))
                .w_full()
                .min_h(36.)
                .px(6.)
                .gap(8.)
                .center_y()
                .radius(6.)
                .hover_fill(t.hover)
                .child(label((index + 1).to_string(), 11.5, 450., t.muted).w(22.))
                .child(
                    col()
                        .grow(1.)
                        .shrink()
                        .gap(4.)
                        .child(label(&m.model, 13., 500., t.ink).truncate())
                        .child(
                            el().w_full().max_w(192.).h(2.).child(
                                el().w_full()
                                    .h(2.)
                                    .max_w_frac(m.bar.max(0.03))
                                    .radius(1.)
                                    .fill(shade),
                            ),
                        ),
                )
                .child(right(
                    78.,
                    label(
                        &m.cost,
                        12.5,
                        500.,
                        if m.cost == "Unpriced" { t.muted } else { t.ink },
                    ),
                ))
                .child(right(56., label(&m.share, 12.5, 450., t.muted)))
                .child(right(64., label(&m.tokens, 12.5, 450., t.muted))),
        );
    }
    col()
        .w_full()
        .gap(6.)
        .child(label("Models", 13., 560., t.ink))
        .child(table)
}

fn overview(s: &State, t: Theme, ready: &Ready, b: &Breakdown, mut list: El) -> El {
    let mut headline = col()
        .key("usage-total")
        .w_full()
        .gap(1.)
        .child(label(&b.total, 30., 650., t.ink))
        .child(label(&b.caption, 12., 450., t.muted));
    if let Some(unpriced) = &b.unpriced {
        headline = headline.child(label(unpriced, 12., 450., t.muted).w_full().wrap());
    }
    list = list.child(headline);
    for note in &ready.notes {
        list = list.child(label(note, 12.5, 480., t.warning).w_full().wrap());
    }
    if b.models.is_empty() {
        return list.child(hint(t, "No usage in this period yet.").py(12.));
    }
    list.child(providers(t, b))
        .child(chart(t, &ready.chart, s.usage.metric))
        .child(totals(t, ready))
        .child(models(t, b))
}

fn limits(t: Theme, limits: &Limits, mut list: El) -> El {
    if limits.pools.is_empty() && limits.notices.is_empty() {
        return list.child(hint(
            t,
            "No provider on this environment reports subscription limits.",
        ));
    }
    for pool in &limits.pools {
        let shade = color(t, &pool.driver);
        let mut section = col()
            .key(format!("usage-pool-{}", pool.driver))
            .w_full()
            .gap(8.)
            .child(row().gap(7.).center_y().child(dot(shade)).child(label(
                &pool.label,
                13.5,
                600.,
                t.ink,
            )));
        for (index, window) in pool.windows.iter().enumerate() {
            let mut track = el().w_full().h(8.).radius(4.).fill(t.hover).child(
                el().w_full()
                    .h(8.)
                    .max_w_frac(window.remaining.clamp(0., 1.))
                    .radius(4.)
                    .fill(shade),
            );
            if let Some(elapsed) = window.elapsed {
                track = track.child(
                    el().absolute_frac(elapsed.clamp(0., 1.), 0.)
                        .size(2., 8.)
                        .fill(t.ink)
                        .help("Where even spending would be"),
                );
            }
            let mut timing = col().w(130.).gap(1.);
            if let Some(pace) = &window.pace {
                timing = timing.child(label(pace, 11.5, 450., t.muted));
            }
            if let Some(resets) = &window.resets {
                timing = timing.child(label(resets, 11.5, 450., t.muted));
            }
            section = section.child(
                row()
                    .key(format!("usage-window-{index}"))
                    .w_full()
                    .gap(12.)
                    .center_y()
                    .child(
                        col()
                            .w(170.)
                            .gap(1.)
                            .child(label(&window.label, 12.5, 450., t.muted).truncate())
                            .child(label(&window.value, 15., 600., t.ink)),
                    )
                    .child(col().grow(1.).shrink().child(track))
                    .child(timing),
            );
        }
        list = list.child(section);
    }
    for notice in &limits.notices {
        list = list.child(label(notice, 12.5, 480., t.warning).w_full().wrap());
    }
    list
}

pub(super) fn view(s: &State, t: Theme, list: El) -> El {
    let usage = &s.usage;
    let mut list = list.gap(14.).padding(6.).child(controls(s, t));
    let Some(view) = &usage.view else {
        return list.child(hint(t, "Loading usage…"));
    };
    let updating = match &view.usage {
        _ if usage.stale() => Some("Updating…"),
        Report::Ready(ready) => ready.updating.as_deref(),
        _ => None,
    };
    let mut context = vec![view.environment.as_deref().unwrap_or("This environment")];
    if usage.metric != Metric::Limits {
        context.push(&view.window);
    }
    let mut about = row().key("usage-about").w_full().gap(8.).child(
        label(context.join(" · "), 12., 450., t.muted)
            .truncate()
            .shrink(),
    );
    if let Some(updating) = updating.filter(|_| usage.metric != Metric::Limits) {
        about = about
            .child(spacer())
            .child(label(updating, 12., 500., t.accent));
    }
    list = list.child(about);
    if usage.metric == Metric::Limits {
        return limits(t, &view.limits, list);
    }
    match &view.usage {
        Report::Loading => list.child(hint(t, "Loading usage…")),
        Report::Denied { message } => list.child(hint(t, message)),
        Report::Failed { message } => {
            list.child(label(message, 13., 500., t.error).w_full().wrap())
        }
        Report::Ready(ready) => {
            let b = if usage.metric == Metric::Tokens {
                &ready.tokens
            } else {
                &ready.cost
            };
            overview(s, t, ready, b, list)
        }
    }
}
