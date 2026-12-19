use crate::state::{State, Tool};
use rune::Tx;
use rune_kit::diff::{self, DiffState};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Turn {
    pub run_id: String,
    pub turn: u32,
    pub status: String,
    pub count: u32,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub name: String,
    pub relative_path: String,
    pub diff: String,
    pub truncated: bool,
}

#[derive(Deserialize)]
pub struct Reply {
    pub id: u64,
    pub error: Option<String>,
    #[serde(default)]
    pub sections: Vec<Section>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    List,
    #[default]
    All,
    Turn(u32),
}

#[derive(Default)]
pub struct Checkpoints {
    pub turns: Vec<Turn>,
    by_run: std::collections::HashMap<String, usize>,
    pub page: Page,
    pub read: Option<u64>,
    pub error: Option<String>,
    pub sections: Vec<Section>,
    pub selected: usize,
    pub diff: DiffState,
    pub whitespace: bool,
}

impl Checkpoints {
    pub fn for_run(&self, id: &str) -> Option<&Turn> {
        self.turns.get(*self.by_run.get(id)?)
    }

    pub fn index(&self) -> Option<usize> {
        let Page::Turn(turn) = self.page else {
            return None;
        };
        self.turns.binary_search_by_key(&turn, |t| t.turn).ok()
    }

    fn range(&self) -> Option<(u32, u32)> {
        match self.page {
            Page::List => None,
            Page::All => Some((0, self.turns.last()?.turn)),
            Page::Turn(to) => {
                let index = self.index()?;
                // Rolled-back turns leave holes in run ordinals.
                let from = index.checked_sub(1).map_or(0, |i| self.turns[i].turn);
                Some((from, to))
            }
        }
    }

    pub fn section(&self) -> Option<&Section> {
        self.sections.get(self.selected)
    }

    pub fn select(&mut self, index: usize) {
        let Some(section) = self.sections.get(index) else {
            return;
        };
        let files = diff::parse(&section.diff);
        self.selected = index;
        self.error = files
            .is_empty()
            .then(|| "This patch could not be displayed.".to_string());
        self.diff.set_files(files);
    }

    fn clear(&mut self) {
        self.error = None;
        self.sections.clear();
        self.selected = 0;
        self.diff.set_files(Vec::new());
    }
}

impl State {
    pub fn release_checkpoints(&mut self) {
        let id = self.checkpoints.read.take();
        self.release(id);
        self.checkpoints.clear();
    }

    pub fn switch_checkpoints(&mut self) {
        self.release_checkpoints();
        self.checkpoints.turns.clear();
        self.checkpoints.by_run.clear();
        self.checkpoints.page = Page::All;
        if self.tools.active == Some(Tool::Checkpoints) && self.target.thread.is_none() {
            self.tools.active = None;
            self.tools.maximized = false;
        }
    }

    pub fn update_checkpoints(&mut self, turns: Vec<Turn>) {
        if self.checkpoints.turns == turns {
            return;
        }
        self.checkpoints.by_run = turns
            .iter()
            .enumerate()
            .map(|(i, t)| (t.run_id.clone(), i))
            .collect();
        self.checkpoints.turns = turns;
        if matches!(self.checkpoints.page, Page::Turn(_)) && self.checkpoints.index().is_none() {
            self.checkpoints.page = Page::All;
        }
        if self.tools.active == Some(Tool::Checkpoints) {
            self.read_checkpoints(self.checkpoints.page);
        }
    }

    pub fn show_checkpoints(&mut self, page: Page) {
        if self.target.thread.is_none() {
            return;
        }
        self.close_panel();
        self.release_files();
        self.release_review();
        self.tools.active = Some(Tool::Checkpoints);
        self.read_checkpoints(page);
    }

    pub fn toggle_checkpoints(&mut self, tx: &mut Tx) {
        if self.tools.active == Some(Tool::Checkpoints) {
            self.hide_tools(tx);
        } else {
            self.show_checkpoints(Page::All);
        }
    }

    pub fn read_checkpoints(&mut self, page: Page) {
        self.release_checkpoints();
        self.checkpoints.page = page;
        let Some((from, to)) = self.checkpoints.range() else {
            return;
        };
        self.checkpoints.read = self.command(json!({
            "action":"checkpointDiff","input":{
                "threadId":self.target.thread,"fromTurnCount":from,"toTurnCount":to,
                "ignoreWhitespace":self.checkpoints.whitespace
            }
        }));
    }

    pub fn checkpoint_reply(&mut self, reply: Reply) {
        let c = &mut self.checkpoints;
        if c.read != Some(reply.id) {
            return;
        }
        c.read = None;
        c.error = reply.error;
        c.sections = reply.sections;
        c.select(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rewind_skips_stale_ordinals_and_late_diffs_cannot_replace_newer_ones() {
        let mut s = State::default();
        s.checkpoints.turns = [1, 3, 4]
            .map(|turn| Turn {
                run_id: turn.to_string(),
                turn,
                status: "ready".into(),
                count: 1,
                additions: 1,
                deletions: 0,
            })
            .into();
        assert_eq!(s.checkpoints.range(), Some((0, 4)));
        s.checkpoints.page = Page::Turn(3);
        assert_eq!(s.checkpoints.range(), Some((1, 3)));
        s.checkpoints.read = Some(2);
        s.checkpoint_reply(Reply {
            id: 1,
            error: Some("old error".into()),
            sections: Vec::new(),
        });
        assert_eq!(s.checkpoints.read, Some(2));
        assert!(s.checkpoints.error.is_none());
        s.checkpoint_reply(Reply{id:2,error:None,sections:vec![Section{
            name:"App".into(),relative_path:"app".into(),truncated:false,
            diff:"diff --git a/file b/file\n--- a/file\n+++ b/file\n@@ -1 +1 @@\n-before\n+after\n".into()
        }]});
        assert_eq!(s.checkpoints.diff.files()[0].path(), "file");
        s.update_checkpoints(vec![]);
        assert!(s.checkpoints.range().is_none());
    }
}
