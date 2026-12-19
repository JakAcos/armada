use crate::state::{Panel, State};
use rune::Tx;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activation {
    pub id: u64,
    project_id: String,
    environment_id: String,
    #[serde(skip)]
    switching: bool,
}

impl State {
    pub fn open_local_folders(&mut self, paths: &[PathBuf], _: &mut Tx) {
        self.folder_drag = false;
        if self.panel != Panel::Closed || self.windows.detached() || paths.is_empty() {
            return;
        }
        if paths.len() > 16 {
            self.error = Some("Open up to 16 folders at a time.".into());
            return;
        }
        let Some(folders) = paths
            .iter()
            .map(|p| {
                p.to_str()
                    .filter(|s| !s.is_empty() && s.len() <= 65_536)
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()
        else {
            self.error = Some("Could not read a folder path.".into());
            return;
        };
        let sent = self
            .transport
            .as_ref()
            .ok_or("The desktop is still starting.")
            .and_then(|t| t.open_folders(folders));
        if let Err(message) = sent {
            self.error = Some(message.into())
        }
    }

    pub fn activate(&mut self, request: Activation) {
        if self.windows.detached() {
            return;
        }
        if let Some(transport) = &self.transport {
            transport.app.open();
        }
        self.activation = Some(request);
    }

    pub fn open_requested_workspace(&mut self, tx: &mut Tx) -> bool {
        let Some(request) = &self.activation else {
            return false;
        };
        if self.panel != Panel::Closed
            || self.connections.request.is_some()
            || self.connections.login.is_some()
            || self.action_in_progress()
        {
            return false;
        }
        if !self.local() {
            if !request.switching {
                self.connection_command(
                    json!({"type":"switch","environmentId":request.environment_id}),
                );
                if self.connections.switching() {
                    self.activation.as_mut().unwrap().switching = true;
                    return true;
                }
            }
            return self.finish_activation(false);
        }
        if !self.live
            || !self
                .workspace
                .projects
                .iter()
                .any(|p| p.id == request.project_id && !p.archived)
        {
            return false;
        }
        let project = request.project_id.clone();
        self.new_thread(project.clone(), tx);
        self.finish_activation(self.target.project == project && self.target.thread.is_none())
    }

    fn finish_activation(&mut self, opened: bool) -> bool {
        if let Some(request) = self.activation.take()
            && let Some(transport) = &self.transport
            && let Err(message) =
                transport.acknowledge(request.id, opened.then(|| self.draft.id.clone()))
        {
            self.error = Some(message.into());
        }
        true
    }
}
