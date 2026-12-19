use crate::media::Stored;
use crate::protocol::Model;
use crate::state::{Draft, State, Target};
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub id: String,
    pub title: String,
    pub before_run_id: Option<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedRun {
    pub id: String,
    pub version: Option<String>,
    pub text: String,
    pub context: Option<crate::context::Bundle>,
    pub attachments: Vec<Stored>,
    pub model_selection: Option<Model>,
    pub moves: Vec<Move>,
    pub can_start: bool,
    pub promote_to: Option<String>,
    pub held: bool,
}

impl QueuedRun {
    pub fn send_now(&self) -> Option<Value> {
        if self.can_start {
            return Some(json!({"type":"start"}));
        }
        self.promote_to
            .as_ref()
            .map(|target| json!({"type":"promote","targetRunId":target}))
    }
}

pub struct Edit {
    pub original: Draft,
    pub row: QueuedRun,
    pub removed: HashSet<String>,
    pub(super) saving: Option<u64>,
}

impl Edit {
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }
    pub fn has_files(&self) -> bool {
        self.row.attachments.len() > self.removed.len()
    }
}

impl State {
    pub fn editing(&self) -> Option<&Edit> {
        self.queue_edits.get(&self.target)
    }

    pub fn editing_stale(&self) -> bool {
        self.editing().is_some_and(|edit| {
            !self
                .details
                .queue
                .iter()
                .any(|row| row.id == edit.row.id && row.version == edit.row.version)
        })
    }

    pub fn queue_command(&mut self, id: &str, request: Value) {
        if self.queue_busy.is_some() || self.editing().is_some_and(|e| e.row.id == id) {
            return;
        }
        self.queue_busy = self.command(
            json!({"action":"queue","threadId":self.target.thread,"runId":id,"request":request}),
        );
    }

    pub fn can_edit_queue(&self) -> bool {
        self.can_attach()
            && !self.sending()
            && self.editing().is_none()
            && self.details.questions.is_empty()
            && !self.suggestion.expanding()
            && self.draft.attachments.iter().all(|a| a.path.is_some())
    }

    pub fn edit_queued(&mut self, id: &str, tx: &mut Tx) {
        if !self.can_edit_queue() {
            return;
        }
        let Some(row) = self
            .details
            .queue
            .iter()
            .find(|row| row.id == id && row.version.is_some())
            .cloned()
        else {
            return;
        };
        let mut draft = Draft {
            input: TextEdit::new(&row.text),
            model: row.model_selection.clone(),
            ..Default::default()
        };
        if let Some(context) = &row.context {
            draft.restore_context(context.clone(), 0);
        }
        let original = std::mem::replace(&mut self.draft, draft);
        self.queue_edits.insert(
            self.target.clone(),
            Edit {
                original,
                row,
                removed: HashSet::new(),
                saving: None,
            },
        );
        self.error = None;
        self.cancel_completions();
        self.sync_catalog();
        tx.focus("composer", false);
    }

    pub fn toggle_queued_file(&mut self, id: &str) {
        if let Some(edit) = self.queue_edits.get_mut(&self.target)
            && !edit.saving()
            && !edit.removed.remove(id)
        {
            edit.removed.insert(id.into());
        }
    }

    fn restore_queue_draft(&mut self, target: &Target, tx: &mut Tx) {
        let Some(edit) = self.queue_edits.remove(target) else {
            return;
        };
        if &self.target == target {
            self.draft = edit.original;
            self.cancel_completions();
            self.sync_catalog();
            tx.focus("composer", false);
        } else {
            self.drafts.insert(target.clone(), edit.original);
        }
        self.profile_changed();
    }

    pub fn cancel_queue_edit(&mut self, tx: &mut Tx) {
        if self.editing().is_some_and(|edit| !edit.saving()) {
            self.restore_queue_draft(&self.target.clone(), tx);
            self.error = None;
        }
    }

    pub fn save_queue_edit(&mut self) {
        let Some(edit) = self.editing() else { return };
        if edit.saving() || self.editing_stale() {
            return;
        }
        let mut request = json!({"type":"edit","version":edit.row.version,"text":self.draft.input.text,
            "removed":edit.removed,"attachments":self.draft.files_for_prompt().collect::<Vec<_>>(),"cwd":self.workspace_cwd()});
        let context = self.draft.context();
        if context.is_some() || edit.row.context.is_some() {
            request["context"] = json!(context.unwrap_or_default());
        }
        if let Some(selection) = &self.draft.model
            && Some(selection) != edit.row.model_selection.as_ref()
        {
            request["modelSelection"] = json!(selection);
        }
        let cmd = json!({"action":"queue","threadId":self.target.thread,"runId":edit.row.id,"request":request});
        if let Some(id) = self.command(cmd)
            && let Some(edit) = self.queue_edits.get_mut(&self.target)
        {
            edit.saving = Some(id);
            self.error = None;
        }
    }

    pub fn queue_result(&mut self, id: u64, success: bool, tx: &mut Tx) {
        self.queue_busy.take_if(|i| *i == id);
        let target = self
            .queue_edits
            .iter_mut()
            .find_map(|(target, edit)| edit.saving.take_if(|i| *i == id).map(|_| target.clone()));
        if success && let Some(target) = target {
            self.restore_queue_draft(&target, tx);
        }
    }

    pub fn queue_failed(&mut self) {
        self.queue_busy = None;
        for edit in self.queue_edits.values_mut() {
            edit.saving = None;
        }
    }

    pub fn queue_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.key == Key::Escape && self.editing().is_some() {
            self.cancel_queue_edit(tx);
            return true;
        }
        if key.key == Key::Up
            && key.mods.alt
            && self.can_edit_queue()
            && self.draft.input.focus == 0
            && self.draft.input.anchor == 0
            && let Some(row) = self.details.queue.last()
            && row.version.is_some()
        {
            self.edit_queued(&row.id.clone(), tx);
            return true;
        }
        if key.key == Key::Enter
            && key.mods.cmd
            && key.mods.shift
            && let Some(row) = self.details.queue.first()
        {
            if let Some(request) = row.send_now() {
                self.queue_command(&row.id.clone(), request)
            }
            return true;
        }
        false
    }
}
