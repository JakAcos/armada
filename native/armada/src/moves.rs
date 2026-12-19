use crate::state::{Panel, State, Target};
use rune::{TextEdit, Tx};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Movement {
    pub id: String,
    pub state: String,
    pub environment_id: String,
    pub label: String,
    pub closed: bool,
    pub thread_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub environment_id: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub title: String,
    pub workspace_root: String,
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub environment_id: String,
    pub label: String,
    pub reason: Option<String>,
    pub choose: bool,
    pub projects: Vec<Project>,
}

#[derive(Deserialize)]
pub struct Options {
    pub scratch: bool,
    pub options: Vec<Destination>,
}

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    data: Option<Options>,
    error: Option<String>,
}

#[derive(Default)]
pub struct Moves {
    pub watch: Option<u64>,
    pub pending: Option<u64>,
    pub card: Option<String>,
    pub adopt: bool,
    pub options: Option<Options>,
    pub target: Option<Destination>,
    pub project: TextEdit,
    pub error: Option<String>,
}

impl Moves {
    fn update(&mut self, data: Options) {
        if self.pending.is_none()
            && self.target.as_ref().is_some_and(|t| {
                !data.options.contains(t)
                    || self
                        .options
                        .as_ref()
                        .is_some_and(|last| last.scratch != data.scratch)
            })
        {
            self.back();
            self.error = Some("The available projects changed. Choose a destination again.".into());
        }
        self.options = Some(data);
    }

    pub fn back(&mut self) {
        self.target = None;
        self.project.clear();
        self.error = None;
    }

    pub fn failed(&mut self, id: u64, message: &str) {
        if self.watch == Some(id) {
            self.watch = None;
            self.back();
            self.options = None;
        } else if self.pending.take_if(|p| *p == id).is_none() {
            return;
        }
        self.error = Some(message.into());
    }

    fn start(&self) -> Option<Value> {
        let target = self.target.as_ref()?;
        if !self.options.as_ref()?.options.contains(target) || self.pending.is_some() {
            return None;
        }
        let mut request = json!({"type":"start","environmentId":target.environment_id});
        if target.choose {
            let project = self.project.text.trim();
            if project.is_empty() {
                return None;
            }
            request["projectId"] = json!(project);
        } else if target.reason.is_some() {
            return None;
        }
        if let Some(card) = &self.card {
            request["turnItemId"] = json!(card);
        }
        Some(request)
    }
}

impl State {
    pub fn move_closed(&self) -> bool {
        self.thread()
            .and_then(|t| t.movement.as_ref())
            .is_some_and(|m| m.closed)
    }

    pub fn can_move(&self) -> bool {
        self.workspace.move_threads
            && self.live
            && !self.popped()
            && self.thread().is_some_and(|t| t.can_move)
    }

    pub fn handoff_card(&self, id: &str) -> Option<&Card> {
        self.details
            .items
            .iter()
            .find(|row| row.id == id && row.source_thread_id == self.target.thread)?
            .handoff_request
            .as_ref()
    }

    fn allow_move(&self, card: Option<&str>) -> bool {
        match card {
            Some(id) => {
                self.live
                    && self.workspace.move_threads
                    && self.thread().is_some_and(|t| t.can_start && !t.archived)
                    && self.handoff_card(id).is_some()
            }
            None => self.can_move(),
        }
    }

    pub fn show_move(&mut self) {
        self.start_move(None);
    }

    pub fn start_move(&mut self, card: Option<String>) {
        if !self.allow_move(card.as_deref()) || self.action_in_progress() {
            return;
        }
        self.close_panel();
        let Some(watch) = self.command(
            json!({"action":"move","request":{"type":"options","threadId":self.target.thread}}),
        ) else {
            return;
        };
        self.moves = Moves {
            watch: Some(watch),
            card,
            ..Default::default()
        };
        self.panel = Panel::Move;
    }

    pub fn choose_machine(&mut self, id: &str) {
        if self.moves.pending.is_some() {
            return;
        }
        let Some(target) = self
            .moves
            .options
            .as_ref()
            .and_then(|o| {
                o.options
                    .iter()
                    .find(|t| t.environment_id == id && (t.reason.is_none() || t.choose))
            })
            .cloned()
        else {
            return;
        };
        self.moves.back();
        if target.choose
            && let Some(card) = self
                .moves
                .card
                .as_deref()
                .and_then(|c| self.handoff_card(c))
            && card.environment_id.as_deref() == Some(id)
            && let Some(project) = &card.project_id
        {
            self.moves.project = TextEdit::new(project);
        }
        self.moves.target = Some(target);
    }

    pub fn review_adoption(&mut self) {
        if !self.live
            || !self.workspace.adopt
            || !self.thread().is_some_and(|t| t.adopt)
            || self.action_in_progress()
        {
            return;
        }
        self.close_panel();
        self.moves.adopt = true;
        self.panel = Panel::Move;
    }

    pub fn validate_move(&mut self) {
        if self.panel != Panel::Move || self.moves.pending.is_some() {
            return;
        }
        let valid = if self.moves.adopt {
            self.workspace.adopt && self.thread().is_some_and(|t| t.adopt)
        } else {
            self.allow_move(self.moves.card.as_deref())
        };
        if !valid {
            self.close_panel();
        }
    }

    pub fn submit_move(&mut self) {
        if self.panel != Panel::Move || !self.live {
            return;
        }
        self.validate_move();
        if self.panel != Panel::Move {
            return;
        }
        if self.moves.adopt {
            self.move_action(json!({"type":"adopt"}));
        } else if let Some(request) = self.moves.start() {
            self.move_action(request);
        }
    }

    pub fn decline_move(&mut self) {
        if let Some(id) = self.moves.card.as_ref()
            && self.workspace.cancel_move
            && self.handoff_card(id).is_some()
        {
            self.move_action(json!({"type":"decline","turnItemId":id}));
        }
    }

    pub fn cancel_move(&mut self) {
        if self.workspace.cancel_move
            && let Some(m) = self.thread().and_then(|t| t.movement.as_ref())
            && matches!(m.state.as_str(), "pending" | "failed")
        {
            self.move_action(json!({"type":"cancel","handoffId":m.id}));
        }
    }

    fn move_action(&mut self, mut request: Value) {
        if self.moves.pending.is_some() || !self.live || self.target.thread.is_none() {
            return;
        }
        request["threadId"] = json!(self.target.thread);
        self.moves.error = None;
        self.moves.pending = self.command(json!({"action":"move","request":request}));
        if self.moves.pending.is_none() && self.panel == Panel::Move {
            self.moves.error = self.error.take();
        }
    }

    pub fn move_reply(&mut self, reply: Reply, tx: &mut Tx) {
        if let Some(error) = reply.error {
            self.move_failed(reply.id, &error);
        } else if self.moves.watch == Some(reply.id) {
            if let Some(data) = reply.data {
                self.moves.update(data);
            }
        } else if self.moves.pending.take_if(|id| *id == reply.id).is_some()
            && self.panel == Panel::Move
        {
            self.close_panel();
            tx.focus("composer", false);
        }
    }

    pub fn move_failed(&mut self, id: u64, message: &str) {
        if self.panel != Panel::Move && self.moves.pending == Some(id) {
            self.moves.pending = None;
            self.error = Some(message.into());
        } else {
            self.moves.failed(id, message);
        }
    }

    pub fn carry_draft(&mut self, source: &Target) {
        if self.popped()
            || self.editing().is_some()
            || !self.draft.input.text.is_empty()
            || !self.draft.attachments.is_empty()
        {
            return;
        }
        let Some(previous) = self.drafts.get_mut(source) else {
            return;
        };
        if previous.input.text.is_empty() && previous.attachments.is_empty() {
            return;
        }
        // The destination keeps its own permission mode, model and provider session.
        self.draft.input = std::mem::take(&mut previous.input);
        self.draft.records = std::mem::take(&mut previous.records);
        self.draft.screenshots = std::mem::take(&mut previous.screenshots);
        self.draft.attachments = std::mem::take(&mut previous.attachments);
        if let Some(transport) = &self.transport {
            for file in &mut self.draft.attachments {
                file.load_thumbnail(&transport.images);
            }
        }
        self.profile_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Draft;

    #[test]
    fn moving_a_draft_preserves_permissions_and_never_overwrites_another_draft() {
        let mut s = State::default();
        let source = Target {
            thread: Some("before".into()),
            ..Default::default()
        };
        let mut draft = Draft {
            access: "full-access".into(),
            ..Default::default()
        };
        draft.input.insert("release on Friday");
        s.drafts.insert(source.clone(), draft);
        s.target.thread = Some("after".into());
        s.draft.access = "approval-required".into();
        s.draft.input.insert("verify changelog");
        s.carry_draft(&source);
        assert_eq!(s.draft.input.text, "verify changelog");
        assert_eq!(s.drafts[&source].input.text, "release on Friday");
        s.draft.input.clear();
        s.carry_draft(&source);
        assert_eq!(s.draft.input.text, "release on Friday");
        assert_eq!(s.draft.access, "approval-required");
        assert!(s.drafts[&source].input.text.is_empty());
    }

    #[test]
    fn refresh_during_review_requires_a_new_selection_if_a_project_changed() {
        let options = |path: &str| {
            serde_json::from_value::<Options>(json!({"scratch":false,
        "options":[{"environmentId":"build","label":"Build","choose":true,"projects":[{"id":"one","title":"One","workspaceRoot":path}]}]})).unwrap()
        };
        let mut form = Moves {
            card: Some("request".into()),
            ..Default::default()
        };
        form.update(options("/first"));
        form.target = Some(form.options.as_ref().unwrap().options[0].clone());
        assert!(form.start().is_none());
        form.project.insert("one");
        let request = form.start().unwrap();
        assert_eq!(request["turnItemId"], "request");
        assert_eq!(request["projectId"], "one");
        form.update(options("/second"));
        assert!(form.start().is_none());
        assert!(form.project.text.is_empty());
    }
}
