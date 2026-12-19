use super::{Page, Payload, Review, State, Tool};
use rune::Tx;
use serde_json::{Value, json};

#[derive(Clone, PartialEq, Eq)]
pub enum Action {
    Commit,
    Push,
    Pr,
    Pull,
    Create(String),
    Switch(String),
    Init,
    Refresh,
}

impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Commit => "Commit",
            Self::Push => "Push",
            Self::Pr => "Create PR",
            Self::Pull => "Pull",
            Self::Switch(_) => "Switch branch",
            Self::Create(_) => "Create and switch",
            Self::Init => "Initialize Git",
            Self::Refresh => "Refresh",
        }
    }
}

pub struct Confirmation {
    pub action: Action,
    pub branch: Option<String>,
    pub default_warning: bool,
    pub paths: Vec<String>,
    head: Option<String>,
    digest: Option<String>,
}

pub(super) struct Operation {
    pub id: u64,
    key: String,
    cwd: String,
    thread: Option<String>,
    action: Action,
}

impl Review {
    fn confirmation(&self, action: Action) -> Option<Confirmation> {
        let status = self.status.as_ref()?;
        if self.busy() || !status.can_write {
            return None;
        }
        let name = match &action {
            Action::Commit => "commit",
            Action::Push => "push",
            Action::Pr => "create_pr",
            _ => "",
        };
        let item = status.actions.iter().find(|a| a.action == name);
        if !name.is_empty() && item.is_none() {
            return None;
        }
        let mut paths = vec![];
        if action == Action::Commit {
            if self.page != Page::Changes || self.truncated || self.loading() {
                return None;
            }
            paths = self
                .selected_paths()
                .into_iter()
                .map(str::to_owned)
                .collect();
            if paths.is_empty() {
                return None;
            }
        }
        Some(Confirmation {
            action,
            branch: status.ref_name.clone(),
            head: status.head_sha.clone(),
            digest: status.files_digest.clone(),
            default_warning: item.is_some_and(|a| a.confirm_default),
            paths,
        })
    }

    fn request_input(&self, confirm: &Confirmation, key: &str) -> Option<(&'static str, Value)> {
        let status = self.status.as_ref()?;
        if status.ref_name != confirm.branch
            || status.head_sha != confirm.head
            || !status.can_write
            || self.busy()
        {
            return None;
        }
        let mut input = json!({"cwd":self.cwd});
        let kind = match &confirm.action {
            Action::Init => "init",
            Action::Pull => "pull",
            Action::Refresh => "refresh",
            Action::Create(name) => {
                input["refName"] = json!(name);
                input["switchRef"] = json!(true);
                "create"
            }
            Action::Switch(name) => {
                input["refName"] = json!(name);
                "switch"
            }
            action => {
                let operation = match action {
                    Action::Commit => {
                        if confirm.digest != status.files_digest
                            || confirm.paths.is_empty()
                            || self.message.text.trim().is_empty()
                        {
                            return None;
                        }
                        input["filePaths"] = json!(confirm.paths);
                        input["commitMessage"] = json!(self.message.text.trim());
                        "commit"
                    }
                    Action::Push => "push",
                    _ => "create_pr",
                };
                if !status.actions.iter().any(|a| a.action == operation) {
                    return None;
                }
                input["action"] = json!(operation);
                input["actionId"] = json!(key);
                if let Some(branch) = &confirm.branch {
                    input["expectedBranch"] = json!(branch);
                }
                "run"
            }
        };
        Some((kind, input))
    }
}

impl State {
    pub fn confirm_review(&mut self, action: Action, tx: &mut Tx) {
        self.review.error = None;
        self.review.notice = None;
        self.review.url = None;
        let commit = action == Action::Commit;
        self.review.confirmation = self.review.confirmation(action);
        if commit && self.review.confirmation.is_some() {
            tx.focus("commit-message", false);
        }
    }

    pub fn submit_review(&mut self) {
        let key = uuid::Uuid::new_v4().to_string();
        let Some(confirm) = self.review.confirmation.take() else {
            return;
        };
        let Some((kind, mut input)) = self.review.request_input(&confirm, &key) else {
            self.read_review();
            self.review.error =
                Some("The checkout changed. Review the latest state and try again.".into());
            return;
        };
        if kind == "run" {
            if let Some(thread) = &self.target.thread {
                input["threadId"] = json!(thread);
            }
            input["projectId"] = json!(self.target.project);
        }
        self.start_review_action(confirm.action, kind, input, key);
    }

    fn start_review_action(&mut self, action: Action, kind: &str, input: Value, key: String) {
        if self.review.busy() {
            return;
        }
        let Some(id) = self.review_request(kind, input) else {
            return;
        };
        self.review.progress = Some(format!("{}…", action.label()));
        self.review.cancellable = false;
        self.review.pending = Some(Operation {
            id,
            key,
            cwd: self.review.cwd.clone(),
            thread: self.target.thread.clone(),
            action,
        });
    }

    pub fn refresh_review(&mut self) {
        self.review.error = None;
        self.review.notice = None;
        self.review.url = None;
        if self.review.subscription.is_none() {
            self.switch_review();
            return;
        }
        self.start_review_action(
            Action::Refresh,
            "refresh",
            json!({"cwd":self.review.cwd}),
            String::new(),
        );
    }

    pub fn cancel_review(&mut self) {
        if let Some(op) = &self.review.pending
            && self.review.cancellable
        {
            self.command(json!({"action":"review","request":{
                "type":"cancel","input":{"cwd":op.cwd},"actionId":op.key
            }}));
        }
    }

    pub(super) fn action_reply(&mut self, result: Option<Payload>, error: Option<String>) {
        if let Some(Payload::Progress {
            label,
            phase,
            cancel,
        }) = result
        {
            self.review.progress = phase.or(label);
            self.review.cancellable = cancel;
            return;
        }
        let r = &mut self.review;
        let Some(op) = r.pending.take() else {
            return;
        };
        r.progress = None;
        r.cancellable = false;
        let same = op.cwd == r.cwd;
        if let Some(message) = error {
            if same && self.tools.active == Some(Tool::Review) {
                self.read_review();
                self.review.error = Some(message);
            } else {
                self.error = Some(message);
            }
            return;
        }
        let mut changed = None;
        let mut url = None;
        let notice = match result {
            Some(Payload::Run {
                title,
                description,
                url: link,
            }) => {
                url = link;
                if same && op.action == Action::Commit {
                    r.message.clear();
                    r.ignored.clear();
                }
                Some(match description {
                    Some(text) => format!("{title} · {text}"),
                    None => title,
                })
            }
            Some(Payload::Create { ref_name }) => {
                let note = ref_name.as_ref().map(|name| format!("Switched to {name}"));
                changed = ref_name;
                note
            }
            Some(Payload::Pull { status }) => Some(
                if status == "pulled" {
                    "Pulled updates"
                } else {
                    "Already up to date"
                }
                .into(),
            ),
            Some(Payload::Init {}) => Some("Git initialized".into()),
            _ => None,
        };
        if same {
            r.url = url;
            r.notice = notice;
            if changed.is_some() {
                r.page = Page::Changes;
                r.ignored.clear();
                r.base = None;
            }
            if self.tools.active == Some(Tool::Review) {
                self.read_review();
            }
        }
        if let (Some(thread), Some(name)) = (op.thread, changed)
            && self.workspace.threads.iter().any(|t| {
                t.id == thread
                    && t.worktree_path.as_deref().or_else(|| {
                        self.workspace
                            .projects
                            .iter()
                            .find(|p| p.id == t.project_id)
                            .map(|p| p.workspace_root.as_str())
                    }) == Some(&op.cwd)
            })
        {
            self.command(json!({"action":"branch","threadId":thread,"branch":name}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    fn runtime() -> Runtime<State> {
        let mut state = State::default();
        state.workspace = serde_json::from_value(json!({"projects":[{
            "id":"project","title":"Armada","workspaceRoot":"/work","pinned":false,"archived":false
        }],"threads":[]}))
        .unwrap();
        state.target.project = "project".into();
        state.tools.active = Some(Tool::Review);
        state.review.cwd = "/work".into();
        state.review.status=Some(serde_json::from_value(json!({
            "isRepo":true,"canWrite":true,"refName":"topic","headSha":"old","isDefaultRef":false,
            "hasPrimaryRemote":false,"hasUpstream":false,"ahead":0,"behind":0,"changes":true,
            "filesDigest":"first","additions":1,"deletions":0,"actions":[{"action":"commit","label":"Commit","confirmDefault":false}]
        })).unwrap());
        state.review.read = Some(7);
        state.review_reply(
            serde_json::from_value(json!({
                "id":7,"result":{"kind":"diff","data":{"sources":[{
                    "kind":"working-tree","title":"Changes","diff":"","truncated":false,"files":[
                        {"path":"notes","changeType":"new","additions":1,"deletions":0},
                        {"path":"sum.ts","changeType":"change","additions":1,"deletions":0}
                    ]
                }]}}
            }))
            .unwrap(),
        );
        Runtime::new(state, crate::ui::view, (1100., 720.), Env::default())
    }

    #[test]
    fn clicking_the_center_of_a_checkbox_excludes_only_that_file_from_the_commit() {
        let mut rt = runtime();
        for key in ["toggle-change-0", "git-commit"] {
            rt.frame(0.);
            rt.settle_all();
            rt.frame(0.);
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.);
        }
        let r = &mut rt.state.review;
        assert_eq!(r.totals, Some((2, 0)));
        r.message.insert("keep only the source change");
        let confirm = r.confirmation.as_ref().unwrap();
        let (_, input) = r.request_input(confirm, "action").unwrap();
        assert_eq!(input["filePaths"], json!(["sum.ts"]));
        assert_eq!(input["expectedBranch"], "topic");
        r.status.as_mut().unwrap().files_digest = Some("second".into());
        assert!(r.request_input(confirm, "action").is_none());
        r.status.as_mut().unwrap().files_digest = Some("first".into());
        r.status.as_mut().unwrap().ref_name = Some("other".into());
        assert!(r.request_input(confirm, "action").is_none());
    }

    #[test]
    fn delayed_patch_for_another_checkout_cannot_replace_the_review() {
        let mut rt = runtime();
        rt.update(|s,tx|{
            s.review.file=Some(0);
            s.review.read=Some(8);
            s.new_thread("elsewhere".into(),tx);
            s.review_reply(serde_json::from_value(json!({
                "id":8,"result":{"kind":"diff","data":{"sources":[{
                    "kind":"working-tree","title":"Previous checkout","diff":"diff --git a/path b/path\n","truncated":false
                }]}}
            })).unwrap());
            assert!(s.review.title.is_empty());
            assert!(s.review.diff.files().is_empty());
            assert!(s.review.status.is_none());
        });
    }
}
