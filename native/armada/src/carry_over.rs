use crate::protocol::Workspace;
use crate::state::State;
use rune::Tx;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    source: Option<String>,
    bootstrap_root: Option<String>,
    result: Option<Counts>,
    error: Option<String>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Counts {
    pub projects: u64,
    pub threads: u64,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done(Counts),
    Failed(String),
}

#[derive(Default)]
pub struct CarryOver {
    pub source: Option<String>,
    bootstrap_root: Option<String>,
    pub dismissed: bool,
    pub confirming: bool,
    pub running: bool,
    pub outcome: Option<Outcome>,
    resync: bool,
}

impl CarryOver {
    /// The bridge checked Armada's database when it started; this applies the same rule to what
    /// the window has seen since, so a project or thread made in the meantime hides the offer.
    pub fn available(&self, workspace: &Workspace) -> bool {
        let root = self.bootstrap_root.as_deref();
        let bootstrap = |id: &str| {
            workspace
                .projects
                .iter()
                .any(|p| p.id == id && Some(p.workspace_root.as_str()) == root)
        };
        self.source.is_some()
            && !self.running
            && workspace
                .projects
                .iter()
                .all(|p| Some(p.workspace_root.as_str()) == root)
            && workspace.threads.iter().all(|t| bootstrap(&t.project_id))
    }

    pub fn receive(&mut self, status: Status) {
        self.source = status.source;
        self.bootstrap_root = status.bootstrap_root;
        if let Some(counts) = status.result {
            self.outcome = Some(Outcome::Done(counts));
        } else if let Some(error) = status.error {
            self.outcome = Some(Outcome::Failed(error));
        }
        self.running = false;
    }

    /// Whether a carry-over was cut short by its bridge stopping before it could report.
    pub fn stopped(&mut self) -> bool {
        std::mem::take(&mut self.running)
    }

    pub fn take_resync(&mut self) -> bool {
        std::mem::take(&mut self.resync)
    }
}

impl State {
    pub fn carry_over_offered(&self) -> bool {
        self.local() && !self.windows.detached() && self.carry_over.available(&self.workspace)
    }

    pub fn ask_carry_over(&mut self, tx: &mut Tx) {
        if !self.carry_over_offered() {
            return;
        }
        self.carry_over.dismissed = false;
        self.carry_over.confirming = true;
        self.carry_over.outcome = None;
        if self.target.thread.is_some() {
            self.new_thread(self.target.project.clone(), tx);
        }
    }

    pub fn cancel_carry_over(&mut self) {
        self.carry_over.confirming = false;
    }

    pub fn dismiss_carry_over(&mut self) {
        self.carry_over.confirming = false;
        self.carry_over.dismissed = true;
    }

    pub fn clear_carry_over_outcome(&mut self) {
        self.carry_over.outcome = None;
    }

    /// The copy replaces the database the server has open, so a fresh bridge does it before its
    /// server starts, and the window asks the new server for its view again.
    pub fn start_carry_over(&mut self) {
        if !self.carry_over.confirming || !self.live || !self.carry_over_offered() {
            return;
        }
        let environment = self.target.environment.clone();
        let Some(transport) = self.transport.as_mut() else {
            return;
        };
        let started = transport.spawn(environment, true);
        self.carry_over.confirming = false;
        self.carry_over.outcome = None;
        if let Err(error) = started {
            self.carry_over.outcome =
                Some(Outcome::Failed(format!("Could not start Node. {error}")));
            return;
        }
        self.carry_over.running = true;
        self.carry_over.resync = true;
        self.server_gone("Armada is restarting its server to bring over T3 Code data.");
        self.connection = "restarting".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Project, Thread};
    use serde_json::json;

    fn project(id: &str, root: &str) -> Project {
        serde_json::from_value(
            json!({"id":id,"title":id,"workspaceRoot":root,"pinned":false,"archived":false}),
        )
        .unwrap()
    }

    fn thread(id: &str, project: &str) -> Thread {
        serde_json::from_value(json!({
            "id":id,"title":id,"projectId":project,
            "modelSelection":{"instanceId":"codex","model":"gpt"},
            "runtimeMode":"full-access","interactionMode":"default","status":"idle",
            "updatedAt":0,"archived":false,"pinned":false,"settled":false,"attention":false
        }))
        .unwrap()
    }

    fn status(value: serde_json::Value) -> Status {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn offer_hides_once_armada_has_its_own_projects_or_threads() {
        let mut carry = CarryOver::default();
        let mut workspace = Workspace::default();
        assert!(!carry.available(&workspace), "the bridge found nothing");

        carry.receive(status(
            json!({"source":"/home/me/.t3","bootstrapRoot":"/repo"}),
        ));
        assert!(carry.available(&workspace));
        workspace.projects.push(project("dev", "/repo"));
        workspace.threads.push(thread("welcome", "dev"));
        assert!(carry.available(&workspace), "the dev bootstrap project");
        workspace.threads.push(thread("orphan", "missing"));
        assert!(!carry.available(&workspace), "a thread outside it");
        workspace.threads.pop();
        workspace.projects.push(project("own", "/own"));
        assert!(!carry.available(&workspace), "a project of its own");

        carry.receive(status(
            json!({"source":"/home/me/.t3","bootstrapRoot":null}),
        ));
        workspace.projects.retain(|p| p.id == "dev");
        assert!(
            !carry.available(&workspace),
            "a bundled app bootstraps nothing"
        );
        workspace = Workspace::default();
        assert!(carry.available(&workspace));
        carry.running = true;
        assert!(!carry.available(&workspace), "hidden while copying");
    }
}
