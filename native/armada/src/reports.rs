use crate::state::{Panel, State};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Field {
    pub label: String,
    pub value: String,
}

#[derive(Deserialize)]
pub struct Trace {
    pub summary: String,
    pub lines: Vec<String>,
    pub hint: Option<String>,
}

#[derive(Deserialize)]
pub struct Card {
    pub pending: bool,
    pub fields: Vec<Field>,
    pub outline: Option<Trace>,
    pub conversation: Option<Trace>,
}

impl Card {
    pub fn trace(&self, include: bool) -> Option<&Trace> {
        if include {
            self.conversation.as_ref()
        } else {
            self.outline.as_ref()
        }
    }

    pub fn contents(&self, include: bool) -> String {
        let mut lines: Vec<_> = self
            .fields
            .iter()
            .map(|field| format!("{}\n{}", field.label, field.value))
            .collect();
        if let Some(trace) = self.trace(include) {
            lines.push(trace.summary.clone());
            lines.extend(trace.lines.iter().cloned());
        }
        lines.join("\n\n")
    }
}

#[derive(Default)]
pub struct Preview {
    pub item_id: String,
    pub include: bool,
    pub copied: bool,
    pub pending: Option<u64>,
    pub error: Option<String>,
}

impl State {
    pub fn open_report(&mut self, id: String) {
        self.close_panel();
        self.report = Preview {
            item_id: id,
            ..Default::default()
        };
        self.panel = Panel::Report;
    }

    pub fn current_report(&self) -> Option<&crate::protocol::Item> {
        self.details
            .items
            .iter()
            .find(|item| item.id == self.report.item_id && item.report.is_some())
    }

    pub fn decline_report(&mut self) {
        if self.panel != Panel::Report
            || !self.live
            || !self.workspace.answer_report
            || self.report.pending.is_some()
        {
            return;
        }
        let Some(item) = self.current_report() else {
            return;
        };
        if item.source_thread_id != self.target.thread
            || !item.report.as_ref().is_some_and(|card| card.pending)
        {
            return;
        }
        self.report.pending=self.command(json!({"action":"declineReport","threadId":self.target.thread,"itemId":self.report.item_id}));
        self.report.error = None;
    }
}
