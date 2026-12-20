use crate::state::{Panel, State};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Period {
    Day,
    Week,
    #[default]
    Month,
    Quarter,
}

impl Period {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Quarter];

    fn days(self) -> u8 {
        match self {
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Day => "Past 24h",
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::Quarter => "90 days",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Metric {
    #[default]
    Cost,
    Tokens,
    Limits,
}

impl Metric {
    pub const ALL: [Self; 3] = [Self::Cost, Self::Tokens, Self::Limits];

    pub fn title(self) -> &'static str {
        match self {
            Self::Cost => "Cost",
            Self::Tokens => "Tokens",
            Self::Limits => "Limits",
        }
    }
}

#[derive(Deserialize)]
pub struct Figure {
    pub label: String,
    pub value: String,
}

#[derive(Deserialize)]
pub struct ProviderRow {
    pub provider: String,
    pub label: String,
    pub sessions: String,
    pub value: String,
    pub detail: String,
}

#[derive(Deserialize)]
pub struct ModelRow {
    pub provider: String,
    pub model: String,
    pub cost: String,
    pub share: String,
    pub tokens: String,
    pub bar: f32,
}

#[derive(Deserialize)]
pub struct Breakdown {
    pub total: String,
    pub caption: String,
    pub unpriced: Option<String>,
    pub providers: Vec<ProviderRow>,
    pub models: Vec<ModelRow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub label: String,
    pub cost: Vec<f32>,
    pub tokens: Vec<f32>,
    pub cost_label: String,
    pub tokens_label: String,
}

impl Column {
    pub fn values(&self, metric: Metric) -> (&[f32], &str) {
        if metric == Metric::Tokens {
            (&self.tokens, &self.tokens_label)
        } else {
            (&self.cost, &self.cost_label)
        }
    }
}

#[derive(Deserialize)]
pub struct Chart {
    pub hourly: bool,
    pub providers: Vec<String>,
    pub columns: Vec<Column>,
}

#[derive(Deserialize)]
pub struct Ready {
    pub updating: Option<String>,
    pub notes: Vec<String>,
    pub totals: Vec<Figure>,
    pub cost: Breakdown,
    pub tokens: Breakdown,
    pub chart: Chart,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Report {
    Loading,
    Denied { message: String },
    Failed { message: String },
    Ready(Box<Ready>),
}

#[derive(Deserialize)]
pub struct Window {
    pub label: String,
    pub remaining: f32,
    pub elapsed: Option<f32>,
    pub value: String,
    pub pace: Option<String>,
    pub resets: Option<String>,
}

#[derive(Deserialize)]
pub struct Pool {
    pub driver: String,
    pub label: String,
    pub windows: Vec<Window>,
}

#[derive(Deserialize)]
pub struct Limits {
    pub pools: Vec<Pool>,
    pub notices: Vec<String>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    pub environment: Option<String>,
    pub window: String,
    pub usage: Report,
    pub limits: Limits,
}

#[derive(Default)]
pub struct Usage {
    pub period: Period,
    pub metric: Metric,
    watch: Option<u64>,
    pub view: Option<Reply>,
}

impl Usage {
    /// Still showing the previous period while the chosen one loads.
    pub fn stale(&self) -> bool {
        self.view.as_ref().map(|view| view.id) != self.watch
    }

    /// What the bridge was answering for, now that its connection is gone.
    pub fn reset(&mut self) {
        self.watch = None;
        self.view = None;
    }
}

impl State {
    pub fn show_usage(&mut self) {
        self.close_panel();
        self.panel = Panel::Usage;
        self.watch_usage();
    }

    fn watch_usage(&mut self) {
        let old = self.usage.watch.take();
        self.release(old);
        let days = self.usage.period.days();
        self.usage.watch = self.command(json!({"action":"usage","request":{"days":days}}));
    }

    pub fn usage_period(&mut self, period: Period) {
        if self.usage.period != period {
            self.usage.period = period;
            self.watch_usage();
        }
    }

    pub fn hide_usage(&mut self) {
        let old = self.usage.watch.take();
        self.release(old);
        self.usage.view = None;
    }

    pub fn usage_reply(&mut self, reply: Reply) {
        if self.usage.watch == Some(reply.id) {
            self.usage.view = Some(reply);
        }
    }
}
