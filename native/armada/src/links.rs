mod registration;

use crate::protocol::Model;
use crate::state::{Panel, State, Target};
use rune::{TextEdit, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;

#[derive(Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Source {
    Url {
        url: String,
    },
    File {
        path: String,
    },
    #[serde(skip)]
    Moved {
        from: Target,
        environment: String,
        thread: String,
    },
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub text: String,
    pub hidden_characters: usize,
}

#[derive(Deserialize, Clone)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Link {
    Pair {
        origin: String,
        pairing_url: String,
    },
    Thread {
        environment_id: String,
        thread_id: String,
        linked_machine: Option<String>,
        prompt: Option<Prompt>,
    },
    Draft {
        prompt: Option<Prompt>,
        repository: Option<String>,
        projects: Vec<String>,
        thread_id: Option<String>,
        review: Option<String>,
        model: Option<Model>,
        fallback: bool,
    },
    Web {
        url: String,
        location: String,
    },
    File {
        path: String,
    },
}

#[derive(PartialEq, Eq)]
enum Step {
    Scratch,
    Create(String),
}

#[derive(Default)]
pub struct Inbox {
    queued: VecDeque<Source>,
    reading: Option<u64>,
    pending: Option<(u64, Step)>,
    copy: Option<u64>,
    pub lookup: Option<u64>,
    pub searched: bool,
    pub current: Option<Link>,
    pub error: Option<String>,
    pub field: TextEdit,
    pub registration: registration::Registration,
}

impl Inbox {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn count(&self) -> usize {
        self.queued.len()
    }

    fn push(&mut self, source: Source) {
        if self.queued.len() < 16 && !self.queued.contains(&source) {
            self.queued.push_back(source);
        }
    }

    pub fn dismiss(&mut self) {
        self.queued.pop_front();
        self.reset_host();
    }

    pub fn reset_host(&mut self) {
        self.lookup = None;
        self.searched = false;
        self.current = None;
        self.reading = None;
        self.error = None;
        self.pending = None;
    }
}

impl State {
    pub fn document_args(&mut self, launch: rune::LaunchArgs) {
        for arg in launch.args.iter().filter_map(|arg| arg.to_str()).take(16) {
            if arg.starts_with('-') || arg.contains("://") || arg.len() > 65_536 {
                continue;
            }
            let path = PathBuf::from(arg);
            let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if !matches!(ext.to_ascii_lowercase().as_str(), "htm" | "html" | "pdf") {
                continue;
            }
            let path = match &launch.cwd {
                Some(dir) => dir.join(path),
                None if path.is_absolute() => path,
                None => continue,
            };
            if let Some(path) = path.to_str() {
                self.inbox.push(Source::File { path: path.into() });
            }
        }
        if let Some(transport) = &self.transport {
            transport.app.open();
        }
    }

    pub fn receive_url(&mut self, url: &str, _: &mut Tx) {
        if url.is_empty() || url.len() > 65_536 {
            self.error = Some("This link is empty or too long.".into());
            return;
        }
        self.inbox.push(Source::Url {
            url: url.to_owned(),
        });
        if let Some(transport) = &self.transport {
            transport.app.open();
        }
    }

    pub fn receive_files(&mut self, files: &[PathBuf], _: &mut Tx) {
        for path in files.iter().filter_map(|p| p.to_str()).take(16) {
            if path.len() <= 65_536 {
                self.inbox.push(Source::File {
                    path: path.to_owned(),
                });
            }
        }
        if let Some(transport) = &self.transport {
            transport.app.open();
        }
    }

    pub fn open_link_panel(&mut self, tx: &mut Tx) {
        self.close_panel();
        self.inbox.field = TextEdit::new("").secure();
        self.panel = Panel::OpenLink;
        self.check_registration();
        tx.focus("open-link", false);
    }

    pub fn read_pasted_link(&mut self, tx: &mut Tx) {
        let field = std::mem::replace(&mut self.inbox.field, TextEdit::new("").secure());
        if !field.text.trim().is_empty() {
            self.close_panel();
            self.receive_url(field.text.trim(), tx);
        }
    }

    pub fn copy_thread_link(&mut self) {
        if let Some(id) = self.target.thread.as_ref() {
            self.inbox.copy = self
                .command(json!({"action":"library","request":{"type":"copyLink","threadId":id}}));
            self.close_panel();
        }
    }

    pub fn copied_link(&mut self, id: u64, url: String, tx: &mut Tx) {
        if self.inbox.copy.take_if(|pending| *pending == id).is_some() {
            tx.copy(url);
        }
    }

    pub fn preview_incoming_thread(&mut self, tx: &mut Tx) {
        let Some(Link::Thread {
            environment_id,
            thread_id,
            ..
        }) = &self.inbox.current
        else {
            return;
        };
        let Some(Source::Url { url }) = self.inbox.queued.front() else {
            return;
        };
        let target = crate::library::linked::Remote {
            environment_id: environment_id.clone(),
            thread_id: thread_id.clone(),
        };
        self.read_through(target, Some(url.clone()), tx);
    }

    pub fn open_directly(&mut self) {
        let Some(read) = &self.library.links.peer else {
            return;
        };
        if self.windows.detached()
            || self.connections.request.is_some()
            || !self.inbox.queued.is_empty()
        {
            return;
        }
        let Some(url) = read.source.clone() else {
            self.follow_move();
            return;
        };
        self.connection_command(
            json!({"type":"switch","environmentId":read.target.environment_id}),
        );
        if self.connections.switching() {
            self.inbox.push(Source::Url { url });
        } else {
            self.error = self.connections.error.take();
        }
    }

    pub fn follow_move(&mut self) {
        let Some(m) = self.thread().and_then(|t| t.movement.as_ref()) else {
            return;
        };
        if m.state == "departed"
            && let Some(id) = m.thread_id.as_ref()
        {
            let target = Source::Moved {
                from: self.target.clone(),
                environment: m.environment_id.clone(),
                thread: id.clone(),
            };
            if !self.inbox.queued.is_empty()
                || self.connections.request.is_some()
                || self.windows.detached()
            {
                return;
            }
            self.connection_command(json!({"type":"switch","environmentId":m.environment_id}));
            if self.connections.switching() {
                self.inbox.push(target);
            } else {
                self.error = self.connections.error.take();
            }
        }
    }

    pub fn next_link(&mut self, tx: &mut Tx) -> bool {
        if self.inbox.queued.is_empty()
            || self.inbox.reading.is_some()
            || self.panel != Panel::Closed
            || !self.live
            || self.transport.is_none()
            || self.connections.login.is_some()
            || self.connections.request.is_some()
            || self.action_in_progress()
        {
            return false;
        }
        if self.inbox.current.is_none()
            && let Some(Source::Moved {
                environment,
                thread,
                ..
            }) = self.inbox.queued.front()
        {
            self.inbox.current = Some(Link::Thread {
                environment_id: environment.clone(),
                thread_id: thread.clone(),
                linked_machine: None,
                prompt: None,
            });
            if self
                .connections
                .find(environment)
                .is_some_and(|host| self.selected_environment(host))
                && let Some(target) = self.lookup_thread(thread).filter(|t| !t.archived)
            {
                let (project, id) = (target.project_id.clone(), target.id.clone());
                self.panel = Panel::Incoming;
                self.apply_link(project, Some(id), tx);
                return true;
            }
        }
        if self.inbox.current.is_some() || self.inbox.error.is_some() {
            self.panel = Panel::Incoming;
        } else {
            self.inbox.reading = self.command(json!({"action":"library",
                "request":{"type":"inspectLink", "source":self.inbox.queued.front()}}));
            if self.inbox.reading.is_none() {
                self.inbox.dismiss();
            }
        }
        true
    }

    pub fn received_link(&mut self, id: u64, link: Option<Link>) {
        if self
            .inbox
            .reading
            .take_if(|pending| *pending == id)
            .is_some()
        {
            self.inbox.current = link;
            if self.inbox.current.is_none() {
                self.inbox.error = Some(
                    "Choose a valid Armada link, a web page, or an HTML or PDF document.".into(),
                );
            }
        }
    }

    pub fn link_pair(&mut self) {
        if let Some(Link::Pair { pairing_url, .. }) = self.inbox.current.take() {
            self.show_connections();
            self.connection_command(json!({"type":"pair","pairingUrl":pairing_url}));
        }
    }

    pub fn link_switch(&mut self, environment_id: &str) {
        self.connection_command(json!({"type":"switch","environmentId":environment_id}));
        if let Some(error) = self.connections.error.take() {
            self.inbox.error = Some(error);
        }
    }

    fn link_request(&mut self, command: Value, step: Step) {
        if let Some(id) = self.command(command) {
            self.inbox.error = None;
            self.inbox.pending = Some((id, step));
        } else {
            self.inbox.error = self.error.take();
        }
    }

    pub fn find_linked_thread(&mut self, thread: &str) {
        self.inbox.error = None;
        self.inbox.lookup = self.command(json!({"action":"library","request":{
            "type":"family","threadId":thread
        }}));
        if self.inbox.lookup.is_none() {
            self.inbox.error = self.error.take();
        }
    }

    // The server needs a model to create an empty thread, even when no agent will run.
    fn preview_model(&self, project: &str) -> Option<Model> {
        let preferred = self
            .workspace
            .projects
            .iter()
            .find(|p| p.id == project)
            .and_then(|p| p.default_model_selection.as_ref())
            .or(self.default_model.as_ref());
        let mut candidates = self.providers.iter().filter(|p| p.enabled_for(project));
        if let Some(model) = preferred
            && candidates.clone().any(|p| p.id == model.instance_id)
        {
            return Some(model.clone());
        }
        let provider = candidates
            .clone()
            .find(|p| p.status == "ready" && p.preview_model.is_some())
            .or_else(|| candidates.find(|p| p.preview_model.is_some()))?;
        Some(Model {
            instance_id: provider.id.clone(),
            model: provider.preview_model.clone()?,
            options: Vec::new(),
        })
    }

    pub fn link_scratch(&mut self) {
        if !self.inbox.busy() {
            self.link_request(json!({"action":"ensureScratch"}), Step::Scratch);
        }
    }

    pub fn link_result(
        &mut self,
        id: u64,
        project: Option<&str>,
        thread: Option<&str>,
        error: Option<&str>,
        tx: &mut Tx,
    ) -> bool {
        if self.inbox.reading == Some(id) {
            self.received_link(id, None);
            return true;
        }
        let Some((_, step)) = self.inbox.pending.take_if(|(key, _)| *key == id) else {
            return false;
        };
        if let Some(message) = error {
            self.inbox.error = Some(message.into());
            return true;
        }
        match step {
            Step::Scratch if let Some(project) = project => {
                if matches!(
                    self.inbox.current,
                    Some(Link::Web { .. } | Link::File { .. })
                ) {
                    let Some(model) = self.preview_model(project) else {
                        self.inbox.error =
                            Some("Enable a provider to create a preview thread.".into());
                        return true;
                    };
                    self.link_request(
                        json!({"action":"createThread","projectId":project,
                        "title":"Browser preview", "modelSelection":model}),
                        Step::Create(project.into()),
                    );
                } else {
                    self.apply_link(project.to_owned(), None, tx);
                }
            }
            Step::Create(project) if let Some(thread) = thread => {
                self.apply_link(project, Some(thread.into()), tx);
            }
            _ => self.inbox.error = Some("Could not prepare the link.".into()),
        }
        true
    }

    pub fn apply_link(&mut self, project: String, thread: Option<String>, tx: &mut Tx) {
        let Some(link) = self.inbox.current.take() else {
            return;
        };
        let target = Target {
            environment: self.target.environment.clone(),
            project,
            thread,
        };
        let moved = match self.inbox.queued.front() {
            Some(Source::Moved {
                from,
                environment,
                thread,
            }) if target.thread.as_ref() == Some(thread)
                && self
                    .connections
                    .find(environment)
                    .is_some_and(|host| self.selected_environment(host)) =>
            {
                Some(from.clone())
            }
            _ => None,
        };
        if let Some(child) = self.windows.child(&target) {
            self.close_panel();
            child.open();
            child.focus();
            child.update(move |s, tx| {
                if s.target == target {
                    s.apply_to_target(link, tx);
                }
            });
            return;
        }
        if let Some(id) = target
            .thread
            .as_ref()
            .filter(|id| self.lookup_thread(id).is_some())
        {
            self.select_thread(id.clone(), tx);
        } else {
            self.archived = false;
            self.switch(target.clone(), tx);
        }
        if self.target == target {
            if let Some(from) = moved {
                self.carry_draft(&from);
            }
            self.apply_to_target(link, tx);
        }
    }

    fn apply_to_target(&mut self, link: Link, tx: &mut Tx) {
        match link {
            Link::Draft {
                prompt,
                model,
                review,
                repository,
                projects,
                ..
            } => {
                if self.target.thread.is_none()
                    && self.draft.model.is_none()
                    && self.draft.input.text.is_empty()
                    && let Some(model) = model
                {
                    self.pick_model(model);
                }
                let source = review
                    .or_else(|| repository.filter(|_| !projects.contains(&self.target.project)));
                self.append_prompt(source.as_deref(), prompt.as_ref().map(|p| p.text.as_str()));
            }
            Link::Thread {
                prompt: Some(prompt),
                ..
            } => self.append_prompt(None, Some(&prompt.text)),
            Link::Web { url, .. } => self.preview_incoming(&url, false, tx),
            Link::File { path } if self.local() => self.preview_incoming(&path, true, tx),
            _ => (),
        }
    }

    fn append_prompt(&mut self, source: Option<&str>, text: Option<&str>) {
        let input = &mut self.draft.input;
        input.undo_group(|input| {
            input.set_caret(input.text.len());
            for part in source.into_iter().chain(text) {
                if !input.text.is_empty() {
                    input.insert("\n\n");
                }
                input.insert(part);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_results_cannot_replace_the_next_destination() {
        let mut s = State::default();
        let source = || Source::Url {
            url: "armada://new?prompt=one".into(),
        };
        s.inbox.push(source());
        s.inbox.push(source());
        s.inbox.push(Source::Url {
            url: "armada://new?prompt=two".into(),
        });
        assert_eq!(s.inbox.count(), 2);
        s.inbox.reading = Some(7);
        s.inbox.reset_host();
        s.inbox.reading = Some(8);
        s.received_link(7, None);
        assert_eq!(s.inbox.reading, Some(8));
        assert!(s.inbox.error.is_none());
        s.inbox.dismiss();
        assert_eq!(s.inbox.count(), 1);
    }

    #[test]
    fn a_local_preview_can_start_before_provider_setup_without_changing_send_defaults() {
        let mut s = State::default();
        s.providers = serde_json::from_value(json!([
            {"id":"first","name":"First","enabled":true,"installed":false,"status":"error",
             "overrides":{"scratch":false},"models":[],"previewModel":"one"},
            {"id":"second","name":"Second","enabled":true,"installed":false,"status":"error",
             "models":[],"previewModel":"two"}
        ]))
        .unwrap();
        assert_eq!(s.preview_model("scratch").unwrap().instance_id, "second");
        assert!(s.model().is_none());
        s.providers[1].enabled = false;
        assert!(s.preview_model("scratch").is_none());
    }

    #[test]
    fn linked_text_preserves_a_selected_draft() {
        let mut s = State::default();
        s.draft.input.insert("unfinished");
        s.draft.input.set_selection(0, 5);
        s.append_prompt(Some("https://example.org/repo"), Some("new request"));
        assert_eq!(
            s.draft.input.text,
            "unfinished\n\nhttps://example.org/repo\n\nnew request"
        );
        s.draft.input.undo();
        assert_eq!(s.draft.input.text, "unfinished");
    }
}
