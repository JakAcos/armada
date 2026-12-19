use crate::state::{Panel, State};
use rune::Tx;
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub index: usize,
    pub title: String,
    pub path: String,
    pub sources: Vec<String>,
    pub count: u64,
    pub repository: Option<String>,
    pub last_active: Option<String>,
    pub suggested: bool,
    pub known: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scan {
    pub scanned_at: String,
    pub truncated: bool,
    pub rows: Vec<Candidate>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub project_id: String,
    pub imported_count: u64,
    pub skipped_count: u64,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    scan: Option<Scan>,
    result: Option<Imported>,
    error: Option<String>,
}

pub const PAGE: usize = 40;

#[derive(Default)]
pub struct Imports {
    pub watch: Option<u64>,
    pub scan: Option<Scan>,
    pub error: Option<String>,
    pub selected: HashSet<usize>,
    pub shown: usize,
    pub done: HashMap<usize, Imported>,
    pub failed: HashMap<usize, String>,
    pub pending: Option<(u64, usize)>,
    pub queue: VecDeque<usize>,
    attempts: HashMap<usize, String>,
}

impl Imports {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn select(&mut self, index: usize) {
        if self.busy() || self.done.contains_key(&index) {
            return;
        }
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
    }

    pub fn recent(&mut self) {
        if let Some(scan) = &self.scan
            && !self.busy()
        {
            self.selected = scan
                .rows
                .iter()
                .filter(|row| row.suggested && !self.done.contains_key(&row.index))
                .map(|row| row.index)
                .collect();
        }
    }
}

impl State {
    pub fn show_imports(&mut self, tx: &mut Tx) {
        if self.imports.busy() {
            return;
        }
        self.close_panel();
        if !self.live {
            self.error = Some("Reconnect to this machine before scanning for projects.".into());
            return;
        }
        let Some(id) = self.command(json!({"action":"imports","request":{"type":"scan"}})) else {
            return;
        };
        self.panel = Panel::Imports;
        self.field.clear();
        self.picker_key = None;
        self.imports = Imports {
            watch: Some(id),
            shown: PAGE,
            ..Default::default()
        };
        tx.focus("panel-field", false);
        tx.scroll_to_y("imports-scroll", 0.);
    }

    pub fn start_imports(&mut self, tx: &mut Tx) {
        if self.panel != Panel::Imports
            || self.imports.busy()
            || !self.live
            || !self.workspace.can_import
        {
            return;
        }
        let Some(scan) = &self.imports.scan else {
            return;
        };
        self.imports.queue = scan
            .rows
            .iter()
            .map(|row| row.index)
            .filter(|index| {
                self.imports.selected.contains(index) && !self.imports.done.contains_key(index)
            })
            .collect();
        self.imports.error = None;
        self.import_next(tx);
    }

    fn import_next(&mut self, tx: &mut Tx) {
        let Some(index) = self.imports.queue.pop_front() else {
            return;
        };
        if !self.live || !self.workspace.can_import {
            self.imports.queue.clear();
            self.imports.error =
                Some("Import stopped. Check the connection and your permissions.".into());
            return;
        }
        let Some(scan) = &self.imports.scan else {
            return;
        };
        let attempt = self
            .imports
            .attempts
            .entry(index)
            .or_insert_with(|| uuid::Uuid::new_v4().to_string());
        let request =
            json!({"type":"import","scannedAt":scan.scanned_at,"index":index,"attempt":attempt});
        let Some(id) = self.command(json!({"action":"imports","request":request})) else {
            self.imports.error = self.error.take();
            self.imports.queue.clear();
            return;
        };
        self.imports.pending = Some((id, index));
        self.imports.failed.remove(&index);
        tx.scroll_into_view_in("imports-scroll", format!("import-{index}"));
    }

    pub fn import_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if self.panel != Panel::Imports {
            return;
        }
        let form = &mut self.imports;
        if form.watch == Some(reply.id) {
            if form.scan.is_none() {
                form.scan = reply.scan;
                form.error = reply.error;
                form.recent();
            }
            return;
        }
        let Some((_, index)) = form.pending.take_if(|(id, _)| *id == reply.id) else {
            return;
        };
        if let Some(result) = reply.result {
            form.selected.remove(&index);
            form.done.insert(index, result);
        } else {
            form.failed.insert(
                index,
                reply
                    .error
                    .unwrap_or_else(|| "Could not import this project.".into()),
            );
        }
        self.import_next(tx);
    }
}
