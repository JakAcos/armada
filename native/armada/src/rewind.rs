use crate::attachments::{ATTACHMENT_LIMIT, Attachment, staging_directory};
use crate::state::{Draft, Panel, State, Target};
use rune::Tx;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Restore {
    Files,
    Repositories,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub text: String,
    pub turn_count: u32,
    pub restore: Option<Restore>,
    pub files: Vec<String>,
    checkpoint_id: String,
    last_run_id: String,
    worktree_path: Option<String>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    preview: Option<Preview>,
    error: Option<String>,
    recovered: Option<String>,
    context: Option<crate::context::Bundle>,
    #[serde(default)]
    unrestored: Vec<String>,
}

pub struct Request {
    id: u64,
    pub message: String,
    pub preview: Option<Preview>,
}

pub struct Pending {
    id: u64,
    target: Target,
    files: Vec<Attachment>,
    cwd: Option<String>,
}

fn stage_files(names: &[String]) -> std::io::Result<Vec<Attachment>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let directory = Arc::new(staging_directory()?);
    Ok(names
        .iter()
        .map(|name| Attachment::staged(Uuid::new_v4(), name.clone(), directory.clone()))
        .collect())
}

fn recover(draft: &mut Draft, text: &str, files: Vec<Attachment>) {
    if !text.is_empty() {
        draft.input.set_caret(draft.input.text.len());
        if !draft.input.text.is_empty() {
            draft.input.insert("\n\n");
        }
        draft.input.insert(text);
    }
    draft.attachments.extend(files);
}

impl State {
    pub fn rewinding(&self) -> bool {
        self.pending_rewind
            .as_ref()
            .is_some_and(|p| p.target == self.target)
    }

    pub fn can_rewind(&self, message: &str) -> bool {
        self.live
            && !self.busy()
            && self.pending_rewind.is_none()
            && self.can_edit_queue()
            && self.details.rewindable.contains(message)
            && self.thread().is_some_and(|thread| {
                self.providers.iter().any(|provider| {
                    provider.id == thread.model_selection.instance_id && provider.supports_rollback
                })
            })
    }

    pub fn preview_rewind(&mut self, message: String) {
        if !self.can_rewind(&message) {
            return;
        }
        self.close_panel();
        if let Some(id) = self
            .command(json!({"action":"rewind","threadId":self.target.thread,"messageId":message}))
        {
            self.error = None;
            self.rewind = Some(Request {
                id,
                message,
                preview: None,
            });
            self.panel = Panel::Rewind;
        }
    }

    pub fn cancel_rewind(&mut self) {
        if let Some(request) = self.rewind.take()
            && request.preview.is_none()
        {
            self.release(Some(request.id));
        }
    }

    pub fn rewind_blocked(&self) -> Option<&'static str> {
        let request = self.rewind.as_ref()?;
        let preview = request.preview.as_ref()?;
        if !self.can_rewind(&request.message) {
            return Some("This conversation changed. Select a message again.");
        }
        if preview.files.len() + self.draft.attachments.len() > ATTACHMENT_LIMIT {
            return Some(
                "Remove attachments from your draft to make room for the recovered files.",
            );
        }
        None
    }

    pub fn restoring_over_edits(&self) -> bool {
        self.files
            .tabs
            .iter()
            .any(|f| Some(f.cwd.as_str()) == self.workspace_cwd() && (f.dirty() || f.saving()))
    }

    pub fn confirm_rewind(&mut self, restore_files: bool) {
        if self.rewind_blocked().is_some() || (restore_files && self.restoring_over_edits()) {
            return;
        }
        let Some(request) = self.rewind.as_ref() else {
            return;
        };
        let Some(preview) = &request.preview else {
            return;
        };
        if restore_files && preview.restore.is_none() {
            return;
        }
        let files = match stage_files(&preview.files) {
            Ok(files) => files,
            Err(_) => {
                self.close_panel();
                self.error = Some("Could not set aside space for recovered attachments.".into());
                return;
            }
        };
        let cwd = if restore_files {
            preview.worktree_path.clone()
        } else {
            None
        };
        let command = json!({"action":"rewind","threadId":self.target.thread,"messageId":request.message,
            "confirm":{
                "checkpointId":preview.checkpoint_id,"lastRunId":preview.last_run_id,
                "worktreePath":preview.worktree_path,"restore":if restore_files{preview.restore}else{None},
                "localIds":files.iter().map(|file|file.id).collect::<Vec<_>>(),
                "destinations":files.iter().map(|a|a.path.as_ref()).collect::<Vec<_>>()
            }
        });
        self.close_panel();
        if let Some(id) = self.command(command) {
            self.pending_rewind = Some(Pending {
                id,
                target: self.target.clone(),
                files,
                cwd,
            });
        }
    }

    pub fn rewind_failure(&mut self, id: Option<u64>) {
        if self
            .rewind
            .as_ref()
            .is_some_and(|p| id.is_none_or(|id| id == p.id))
        {
            self.rewind = None;
            if self.panel == Panel::Rewind {
                self.panel = Panel::Closed;
            }
        }
        self.pending_rewind
            .take_if(|p| id.is_none_or(|id| id == p.id));
    }

    pub fn rewind_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if let Some(request) = self.rewind.as_mut().filter(|p| p.id == reply.id) {
            if let Some(preview) = reply.preview {
                request.preview = Some(preview);
            } else {
                self.rewind_failure(Some(reply.id));
                self.error = reply.error;
            }
            return;
        }
        let Some(mut pending) = self.pending_rewind.take_if(|p| p.id == reply.id) else {
            return;
        };
        let Some(text) = reply.recovered else {
            self.error = reply.error;
            return;
        };
        if let Some(cwd) = pending.cwd {
            for editor in self.files.tabs.iter_mut().filter(|f| f.cwd == cwd) {
                editor.error =
                    Some("Files were rewound. Reload this tab to see the current version.".into());
            }
            if self.files.cwd == cwd
                && self.tools.active == Some(crate::state::Tool::Files)
                && self.files.mode != crate::files::Mode::Edit
            {
                self.list_files();
            }
        }
        let active = self.target == pending.target;
        if active && let Some(transport) = self.transport.as_ref() {
            for file in &mut pending.files {
                file.load_thumbnail(&transport.images);
            }
        }
        if let Some(draft) = self.draft_mut(&pending.target) {
            recover(draft, &text, pending.files);
            if let Some(context) = reply.context {
                draft.restore_context(context, draft.input.text.len().saturating_sub(text.len()));
            }
            self.profile_changed();
        }
        if active {
            tx.scroll_to_bottom("conversation");
            tx.focus("composer", false);
        }
        if !reply.unrestored.is_empty() {
            self.error = Some(format!(
                "No snapshot was available for {}. Those repositories kept their changes.",
                reply.unrestored.join(", ")
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recovered_prompt_keeps_the_draft_and_uses_only_generated_download_paths() {
        let files = stage_files(&["../../original.png".into(), "notes.md".into()]).unwrap();
        let first = files[0].path.clone().unwrap();
        let other = files[1].path.clone().unwrap();
        assert_eq!(
            first.file_name().unwrap().to_str(),
            Some(files[0].id.to_string().as_str())
        );
        assert_eq!(first.parent(), other.parent());
        std::fs::write(&first, b"sample").unwrap();
        let mut draft = Draft::default();
        draft.input.insert("existing");
        draft.input.set_caret(0);
        recover(&mut draft, "restored", files);
        assert_eq!(draft.input.text, "existing\n\nrestored");
        assert_eq!(draft.attachments[1].name, "notes.md");
        assert_eq!(std::fs::read(&first).unwrap(), b"sample");
        drop(draft);
        assert!(!first.exists());
    }
}
