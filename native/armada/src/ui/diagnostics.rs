use super::*;
use crate::diagnostics::{History, Processes, Signal, Span, Stat, Traces};
use crate::storage_settings::ago;

const CHART_HEIGHT: f32 = 96.;
const SIGNAL_WIDTH: f32 = 76.;

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn problem(key: String, body: &str, color: Color) -> El {
    label(body, 12.5, 480., color)
        .key(key)
        .w_full()
        .wrap()
        .px(8.)
}

fn checked(at: Option<f64>) -> String {
    match at {
        Some(at) => format!("Checked {}", ago(at)),
        None => "Checking".into(),
    }
}

fn heading(t: Theme, key: &str, title: &str, at: Option<f64>, refresh: Option<El>) -> El {
    let mut line = row()
        .key(key)
        .w_full()
        .center_y()
        .gap(8.)
        .px(8.)
        .pt(12.)
        .child(label(title, 12., 640., t.accent))
        .child(spacer());
    if refresh.is_some() || at.is_some() {
        line = line.child(label(checked(at), 11.5, 450., t.muted));
    }
    match refresh {
        Some(button) => line.child(button),
        None => line,
    }
}

fn refresh(t: Theme, key: &'static str, section: &'static str, busy: bool, live: bool) -> El {
    t.button(key, if busy { "Refreshing…" } else { "Refresh" })
        .h(26.)
        .disabled(busy || !live)
        .on_press(move |s: &mut State| s.refresh_diagnostics(section))
}

fn stats(t: Theme, key: &str, stats: &[Stat]) -> El {
    let mut figures = row().key(key).w_full().gap(12.).px(8.);
    for stat in stats {
        let color = match stat.tone.as_str() {
            "danger" => t.error,
            "warning" => t.warning,
            _ => t.ink,
        };
        let mut figure = col()
            .grow(1.)
            .shrink()
            .gap(1.)
            .child(label(&stat.label, 11.5, 450., t.muted).truncate())
            .child(label(&stat.value, 14., 600., color).truncate());
        if let Some(help) = &stat.help {
            figure = figure.help(help);
        }
        figures = figures.child(figure);
    }
    figures
}

fn cell(width: f32, body: &str, color: Color) -> El {
    row()
        .w(width)
        .justify_end()
        .child(label(body, 12.5, 450., color).truncate())
}

fn head(t: Theme, key: &str, name: &str, columns: &[(&str, f32)], trailing: f32) -> El {
    let mut line = row()
        .key(key)
        .w_full()
        .gap(6.)
        .px(8.)
        .child(label(name, 11., 560., t.muted).grow(1.).shrink());
    for (title, width) in columns {
        line = line.child(cell(*width, title, t.muted));
    }
    if trailing > 0. {
        line = line.child(el().w(trailing));
    }
    line
}

fn signal_buttons(s: &State, t: Theme, pid: u64, start: u64) -> El {
    let d = &s.diagnostics;
    let busy = d.signaling.is_some_and(|(_, p)| p == pid);
    let disabled = busy || d.signaling.is_some() || !s.live;
    let button = |signal: Signal| {
        let key = format!("diagnostics-{}-{pid}", signal.short().to_lowercase());
        let base = if signal == Signal::Kill {
            t.button(key, signal.short()).border(1., t.error.alpha(0.5))
        } else {
            t.button(key, signal.short()).border(1., t.line)
        };
        base.w(SIGNAL_WIDTH)
            .label(format!("Send {} to process {pid}", signal.name()))
            .help(format!("Send {}", signal.name()))
            .disabled(disabled)
            .on_press(move |s: &mut State| s.signal_process(pid, start, signal))
    };
    let confirm = |signal: Signal| {
        t.primary(
            format!("diagnostics-confirm-{pid}"),
            format!("Send {}", signal.short()),
        )
        .w(SIGNAL_WIDTH)
        .label(format!("Send {} to process {pid}", signal.name()))
        .disabled(!s.live)
        .on_press(move |s: &mut State| s.signal_process(pid, start, signal))
    };
    let cancel = || {
        t.button(format!("diagnostics-cancel-{pid}"), "Cancel")
            .border(1., t.line)
            .w(SIGNAL_WIDTH)
            .on_press(|s: &mut State| s.diagnostics.confirming = None)
    };
    let pair = row().gap(4.).center_y();
    // Cancel sits where the first press landed, so a double click does not send the signal.
    match d.confirming {
        Some((p, st, Signal::Int)) if p == pid && st == start => {
            pair.child(cancel()).child(confirm(Signal::Int))
        }
        Some((p, st, Signal::Kill)) if p == pid && st == start => {
            pair.child(confirm(Signal::Kill)).child(cancel())
        }
        _ if busy => pair.child(label("Sending…", 12.5, 500., t.muted).w(SIGNAL_WIDTH * 2. + 4.)),
        _ => pair.child(button(Signal::Int)).child(button(Signal::Kill)),
    }
}

fn processes(s: &State, t: Theme, p: &Processes, mut list: El) -> El {
    let d = &s.diagnostics;
    let signal = d.can_signal();
    list = list
        .child(heading(
            t,
            "diagnostics-processes",
            "Live Processes",
            p.checked_at,
            Some(refresh(
                t,
                "diagnostics-refresh-processes",
                "processes",
                p.refreshing,
                s.live,
            )),
        ))
        .child(stats(t, "diagnostics-process-stats", &p.stats));
    for (index, error) in p.errors.iter().enumerate() {
        list = list.child(problem(
            format!("diagnostics-process-error-{index}"),
            error,
            t.error,
        ));
    }
    if let Some(reason) = d.access.as_ref().and_then(|a| a.signal_reason.as_ref()) {
        list = list.child(hint(t, reason).key("diagnostics-signal-reason").px(8.));
    }
    if let Some((message, error)) = &d.message {
        list = list.child(problem(
            "diagnostics-message".into(),
            message,
            if *error { t.error } else { t.muted },
        ));
    }
    if p.rows.is_empty() {
        return list.child(hint(t, &p.empty).key("diagnostics-processes-empty").px(8.));
    }
    let columns = [
        ("CPU", 56.),
        ("Memory", 72.),
        ("PID", 60.),
        ("Type", 76.),
        ("Age", 56.),
    ];
    list = list.child(head(
        t,
        "diagnostics-process-head",
        "Name",
        &columns,
        if signal { SIGNAL_WIDTH * 2. + 4. } else { 0. },
    ));
    for process in &p.rows {
        let confirming = d
            .confirming
            .filter(|(pid, start, _)| *pid == process.pid && *start == process.start_time_ms);
        let mut name = col()
            .grow(1.)
            .shrink()
            .gap(1.)
            .pl(f32::from(process.depth) * 10.)
            .child(
                row().w_full().gap(6.).center_y().child(dot(t.ok)).child(
                    label(&process.name, 13., 510., t.ink)
                        .truncate()
                        .shrink()
                        .help(&process.command),
                ),
            );
        if process.command != process.name {
            name = name.child(
                label(&process.command, 11.5, 430., t.muted)
                    .truncate()
                    .selectable(true),
            );
        }
        if let Some((pid, _, signal)) = confirming {
            let text = match signal {
                Signal::Kill => {
                    format!("Send SIGKILL to process {pid}? This cannot be handled by the process.")
                }
                Signal::Int => format!("Send SIGINT to process {pid}?"),
            };
            name = name.child(label(text, 12.5, 500., t.ink).w_full().wrap());
        }
        let mut line = row()
            .key(format!("diagnostics-process-{}", process.pid))
            .w_full()
            .gap(6.)
            .px(8.)
            .py(4.)
            .center_y()
            .child(name)
            .child(cell(56., &process.cpu, t.ink))
            .child(cell(72., &process.memory, t.ink))
            .child(cell(60., &process.pid.to_string(), t.muted))
            .child(cell(76., &process.kind, t.muted))
            .child(cell(56., &process.age, t.muted));
        if signal {
            line = line.child(signal_buttons(s, t, process.pid, process.start_time_ms));
        }
        list = list.child(line);
    }
    if p.more > 0 {
        list = list.child(hint(t, format!("{} more processes not shown.", p.more)).px(8.));
    }
    list
}

fn chart(t: Theme, h: &History) -> El {
    let peak = h.bars.iter().map(|b| b.peak).fold(1., f32::max);
    let mut bars = row()
        .key("diagnostics-chart")
        .w_full()
        .h(CHART_HEIGHT)
        .gap(3.)
        .px(8.)
        .items_end();
    for (index, bar) in h.bars.iter().enumerate() {
        let average = (bar.average.max(0.) / peak * CHART_HEIGHT).max(2.);
        let top = ((bar.peak.max(0.) / peak * CHART_HEIGHT).max(2.) - average).max(0.);
        bars = bars.child(
            col()
                .key(format!("diagnostics-bar-{index}"))
                .grow(1.)
                .h(CHART_HEIGHT)
                .justify_end()
                .help(&bar.label)
                .child(el().w_full().h(top).fill(t.ink.alpha(0.15)))
                .child(el().w_full().h(average).fill(t.ink.alpha(0.6))),
        );
    }
    bars
}

fn history(s: &State, t: Theme, h: &History, mut list: El) -> El {
    let mut windows = row().key("diagnostics-windows").gap(3.).center_y().px(8.);
    for window in &h.windows {
        let ms = window.ms;
        let selected = s.diagnostics.window_ms == ms;
        windows = windows.child(
            t.button(format!("diagnostics-window-{ms}"), &window.label)
                .h(26.)
                .fill(if selected { t.tint } else { Color::TRANSPARENT })
                .on_press(move |s: &mut State| s.diagnostics_window(ms)),
        );
    }
    list = list
        .child(heading(
            t,
            "diagnostics-history",
            "Resource History",
            None,
            None,
        ))
        .child(windows)
        .child(stats(t, "diagnostics-history-stats", &h.stats));
    for (index, error) in h.errors.iter().enumerate() {
        list = list.child(problem(
            format!("diagnostics-history-error-{index}"),
            error,
            t.error,
        ));
    }
    if !h.bars.is_empty() {
        list = list.child(chart(t, h));
    }
    if h.rows.is_empty() {
        return list.child(hint(t, &h.empty).key("diagnostics-history-empty").px(8.));
    }
    let columns = [
        ("CPU Time", 64.),
        ("Current", 56.),
        ("Average", 56.),
        ("Peak", 56.),
        ("Max Mem", 72.),
        ("PID", 60.),
    ];
    list = list.child(head(t, "diagnostics-history-head", "Process", &columns, 0.));
    for row_data in &h.rows {
        list = list.child(
            row()
                .key(format!("diagnostics-history-{}", row_data.key))
                .w_full()
                .gap(6.)
                .px(8.)
                .py(3.)
                .center_y()
                .child(
                    row()
                        .grow(1.)
                        .shrink()
                        .gap(6.)
                        .center_y()
                        .pl(f32::from(row_data.depth) * 10.)
                        .help(&row_data.command)
                        .child(dot(if row_data.root { t.warning } else { t.ok }))
                        .child(label(&row_data.name, 13., 510., t.ink).truncate().shrink()),
                )
                .child(cell(64., &row_data.cpu_time, t.ink))
                .child(cell(56., &row_data.current, t.ink))
                .child(cell(56., &row_data.average, t.ink))
                .child(cell(56., &row_data.peak, t.ink))
                .child(cell(72., &row_data.memory, t.ink))
                .child(cell(60., &row_data.pid.to_string(), t.muted)),
        );
    }
    list
}

fn spans(t: Theme, key: &str, title: &str, rows: &[Span], empty: &str, mut list: El) -> El {
    list = list.child(heading(t, key, title, None, None));
    if rows.is_empty() {
        return list.child(hint(t, empty).key(format!("{key}-empty")).px(8.));
    }
    for (index, span) in rows.iter().enumerate() {
        let mut text = col().grow(1.).shrink().gap(2.).child(
            label(&span.name, 13., 510., t.ink)
                .wrap()
                .w_full()
                .selectable(true),
        );
        if let Some(cause) = &span.cause {
            text = text.child(
                label(cause, 12., 430., t.muted)
                    .wrap()
                    .w_full()
                    .selectable(true),
            );
        }
        let mut figures = col().gap(1.).items_end();
        if let Some(count) = &span.count {
            figures = figures.child(label(format!("{count}×"), 12.5, 560., t.ink));
        }
        if let Some(duration) = &span.duration {
            figures = figures.child(label(duration, 12.5, 560., t.ink));
        }
        list = list.child(
            row()
                .key(format!("{key}-{index}"))
                .w_full()
                .gap(10.)
                .px(8.)
                .py(4.)
                .child(text)
                .child(figures.child(label(ago(span.at), 11.5, 450., t.muted))),
        );
    }
    list
}

fn traces(s: &State, t: Theme, tr: &Traces, mut list: El) -> El {
    list = list
        .child(heading(
            t,
            "diagnostics-traces",
            "Trace Diagnostics",
            tr.checked_at,
            Some(refresh(
                t,
                "diagnostics-refresh-traces",
                "traces",
                tr.refreshing,
                s.live,
            )),
        ))
        .child(stats(t, "diagnostics-trace-stats", &tr.stats));
    if let Some(warning) = &tr.warning {
        list = list.child(problem(
            "diagnostics-trace-warning".into(),
            warning,
            t.warning,
        ));
    }
    for (index, error) in tr.errors.iter().enumerate() {
        list = list.child(problem(
            format!("diagnostics-trace-error-{index}"),
            error,
            t.error,
        ));
    }
    list = spans(
        t,
        "diagnostics-latest-failures",
        "Latest Failures",
        &tr.latest_failures,
        &tr.empty.latest_failures,
        list,
    );
    list = spans(
        t,
        "diagnostics-common-failures",
        "Most Common Failures",
        &tr.common_failures,
        &tr.empty.common_failures,
        list,
    );
    spans(
        t,
        "diagnostics-slowest-spans",
        "Slowest Spans",
        &tr.slowest_spans,
        &tr.empty.slowest_spans,
        list,
    )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let d = &s.diagnostics;
    list = list.child(
        hint(
            t,
            format!(
                "{} · Processes and traces of this environment's server.",
                s.environment_name()
            ),
        )
        .px(8.),
    );
    let Some(access) = &d.access else {
        return list.child(hint(t, "Checking diagnostics access…").px(8.));
    };
    if !access.can_read {
        let reason = access
            .message
            .as_deref()
            .unwrap_or("This connection does not have access to diagnostics and usage.");
        return list.child(hint(t, reason).key("diagnostics-denied").px(8.));
    }
    if let Some(p) = &d.processes {
        list = processes(s, t, p, list);
    }
    if let Some(h) = &d.history {
        list = history(s, t, h, list);
    }
    if let Some(tr) = &d.traces {
        list = traces(s, t, tr, list);
    }
    list
}
