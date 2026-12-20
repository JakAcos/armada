use crate::state::{Panel, State};
use serde::Deserialize;
use serde_json::{Value, json};

const DEFAULT_WINDOW: u64 = 15 * 60_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Signal {
    Int,
    Kill,
}

impl Signal {
    pub fn name(self) -> &'static str {
        match self {
            Self::Int => "SIGINT",
            Self::Kill => "SIGKILL",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::Int => "INT",
            Self::Kill => "KILL",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Access {
    pub can_read: bool,
    pub message: Option<String>,
    pub signal_reason: Option<String>,
}

#[derive(Deserialize)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub help: Option<String>,
    pub tone: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Process {
    pub pid: u64,
    pub start_time_ms: u64,
    pub name: String,
    pub command: String,
    pub kind: String,
    pub cpu: String,
    pub memory: String,
    pub age: String,
    pub depth: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Processes {
    pub refreshing: bool,
    pub checked_at: Option<f64>,
    pub stats: Vec<Stat>,
    pub errors: Vec<String>,
    pub rows: Vec<Process>,
    pub more: u32,
    pub empty: String,
}

#[derive(Deserialize)]
pub struct Bar {
    pub average: f32,
    pub peak: f32,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub key: String,
    pub name: String,
    pub command: String,
    pub root: bool,
    pub depth: u8,
    pub pid: u64,
    pub cpu_time: String,
    pub current: String,
    pub average: String,
    pub peak: String,
    pub memory: String,
}

#[derive(Deserialize)]
pub struct Window {
    pub ms: u64,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    pub window_ms: u64,
    pub windows: Vec<Window>,
    pub stats: Vec<Stat>,
    pub errors: Vec<String>,
    pub bars: Vec<Bar>,
    pub rows: Vec<HistoryRow>,
    pub empty: String,
}

#[derive(Deserialize)]
pub struct Span {
    pub name: String,
    pub cause: Option<String>,
    pub count: Option<String>,
    pub duration: Option<String>,
    pub at: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Empty {
    pub latest_failures: String,
    pub common_failures: String,
    pub slowest_spans: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Traces {
    pub refreshing: bool,
    pub checked_at: Option<f64>,
    pub stats: Vec<Stat>,
    pub warning: Option<String>,
    pub errors: Vec<String>,
    pub latest_failures: Vec<Span>,
    pub common_failures: Vec<Span>,
    pub slowest_spans: Vec<Span>,
    pub empty: Empty,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    access: Option<Access>,
    processes: Option<Processes>,
    history: Option<History>,
    traces: Option<Traces>,
    #[serde(default)]
    signaled: bool,
    notice: Option<String>,
    error: Option<String>,
}

pub struct Diagnostics {
    watch: Option<u64>,
    pub window_ms: u64,
    pub access: Option<Access>,
    pub processes: Option<Processes>,
    pub history: Option<History>,
    pub traces: Option<Traces>,
    /// The process and signal whose first press is waiting for a second.
    pub confirming: Option<(u64, u64, Signal)>,
    pub signaling: Option<(u64, u64)>,
    pub message: Option<(String, bool)>,
}

impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            watch: None,
            window_ms: DEFAULT_WINDOW,
            access: None,
            processes: None,
            history: None,
            traces: None,
            confirming: None,
            signaling: None,
            message: None,
        }
    }
}

impl Diagnostics {
    pub fn readable(&self) -> bool {
        self.access.as_ref().is_some_and(|a| a.can_read)
    }

    pub fn can_signal(&self) -> bool {
        self.readable()
            && self
                .access
                .as_ref()
                .is_some_and(|a| a.signal_reason.is_none())
    }
}

impl State {
    pub fn show_diagnostics(&mut self) {
        self.close_panel();
        self.panel = Panel::Diagnostics;
        self.watch_diagnostics();
    }

    fn diagnostics_command(&mut self, request: Value) -> Option<u64> {
        self.command(json!({"action":"diagnostics","request":request}))
    }

    fn watch_diagnostics(&mut self) {
        let old = self.diagnostics.watch.take();
        self.release(old);
        let window = self.diagnostics.window_ms;
        self.diagnostics.watch =
            self.diagnostics_command(json!({"type":"observe","windowMs":window}));
    }

    pub fn release_diagnostics(&mut self) {
        let old = std::mem::take(&mut self.diagnostics);
        self.release(old.watch);
    }

    pub fn diagnostics_window(&mut self, window_ms: u64) {
        if self.diagnostics.window_ms != window_ms {
            self.diagnostics.window_ms = window_ms;
            self.watch_diagnostics();
        }
    }

    pub fn refresh_diagnostics(&mut self, section: &str) {
        if self.diagnostics.readable() && self.live {
            self.diagnostics_command(json!({"type":"refresh","section":section}));
        }
    }

    /// Signals a server child process, but only on the second press of the same choice.
    pub fn signal_process(&mut self, pid: u64, start_time_ms: u64, signal: Signal) {
        let d = &mut self.diagnostics;
        if !d.can_signal() || d.signaling.is_some() || !self.live {
            return;
        }
        if d.confirming != Some((pid, start_time_ms, signal)) {
            d.confirming = Some((pid, start_time_ms, signal));
            d.message = None;
            return;
        }
        d.confirming = None;
        d.message = None;
        let id = self.diagnostics_command(json!({"type":"signal","pid":pid,
            "startTimeMs":start_time_ms,"signal":signal.name()}));
        let d = &mut self.diagnostics;
        match id {
            Some(id) => d.signaling = Some((id, pid)),
            None => d.message = self.error.take().map(|e| (e, true)),
        }
    }

    pub fn diagnostics_failed(&mut self, id: u64, error: Option<&str>) -> bool {
        let d = &mut self.diagnostics;
        if d.signaling.is_none_or(|(pending, _)| pending != id) {
            return false;
        }
        d.signaling = None;
        d.message = error.map(|e| (e.to_owned(), true));
        true
    }

    pub fn diagnostics_reply(&mut self, reply: Reply) {
        let d = &mut self.diagnostics;
        if d.watch == Some(reply.id) {
            if let Some(access) = reply.access {
                d.access = Some(access);
            }
            if !d.readable() {
                (d.processes, d.history, d.traces) = (None, None, None);
            }
            if !d.can_signal() {
                d.confirming = None;
            }
            if let Some(processes) = reply.processes {
                if d.confirming.is_some_and(|(pid, start, _)| {
                    !processes
                        .rows
                        .iter()
                        .any(|p| p.pid == pid && p.start_time_ms == start)
                }) {
                    d.confirming = None;
                }
                d.processes = Some(processes);
            }
            if let Some(history) = reply.history.filter(|h| h.window_ms == d.window_ms) {
                d.history = Some(history);
            }
            if let Some(traces) = reply.traces {
                d.traces = Some(traces);
            }
        } else if d.signaling.is_some_and(|(pending, _)| pending == reply.id) {
            d.signaling = None;
            d.message = match (reply.signaled, reply.notice, reply.error) {
                (true, _, _) => None,
                (_, Some(notice), _) => Some((notice, false)),
                (_, _, error) => error.map(|e| (e, true)),
            };
        }
    }
}
