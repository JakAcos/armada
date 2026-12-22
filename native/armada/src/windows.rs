use crate::state::{Draft, Panel, State, Target};
use rune::{App, AppHandle, CloseResponse, QuitResponse, Tx, WindowHandle, WindowSpec};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Changes = Arc<Mutex<Option<Draft>>>;

struct Popout {
    id: u64,
    window: WindowHandle,
    app: AppHandle<State>,
    changes: Changes,
}

struct Owner {
    id: u64,
    main: AppHandle<State>,
    changes: Changes,
    last: Option<u64>,
    restore: bool,
    deleted: bool,
}

#[derive(Default)]
pub struct Windows {
    next_id: u64,
    children: HashMap<Target, Popout>,
    owner: Option<Owner>,
    pub closing: bool,
}

impl Windows {
    pub fn detached(&self) -> bool {
        self.owner.is_some()
    }

    pub fn contains(&self, target: &Target) -> bool {
        self.children.contains_key(target)
    }

    pub fn on_host(&self, environment: &str) -> bool {
        self.children
            .keys()
            .any(|target| target.environment.as_deref() == Some(environment))
    }

    pub fn focus(&self, target: &Target) -> bool {
        let Some(child) = self.children.get(target) else {
            return false;
        };
        child.window.open();
        child.window.focus();
        true
    }

    pub fn cancel_close(&mut self) {
        self.closing = false;
        if let Some(owner) = &mut self.owner {
            owner.restore = false;
        }
    }

    pub fn child(&self, target: &Target) -> Option<AppHandle<State>> {
        self.children.get(target).map(|child| child.app.clone())
    }

    pub fn has_children(&self) -> bool {
        !self.children.is_empty()
    }

    pub fn main(&self) -> Option<AppHandle<State>> {
        self.owner.as_ref().map(|owner| owner.main.clone())
    }
}

impl State {
    pub fn sync_appearance(&self) {
        let (theme, zoom_level, hide_skills) = (self.theme, self.zoom_level, self.hide_skills);
        for child in self.windows.children.values() {
            let chosen = self.themes.chosen.clone();
            child.app.update(move |s, _| {
                s.theme = theme;
                s.themes.chosen = chosen;
                s.zoom_level = zoom_level;
                s.hide_skills = hide_skills;
            });
        }
    }

    pub fn prefer_editor(&mut self, id: String) {
        if let Some(main) = self.windows.main() {
            main.update(move |s, _| s.prefer_editor(id));
            return;
        }
        for child in self.windows.children.values() {
            let id = id.clone();
            child.app.update(move |s, _| s.preferred_editor = Some(id));
        }
        self.preferred_editor = Some(id);
    }

    pub fn popped(&self) -> bool {
        self.windows.contains(&self.target)
    }

    pub fn open_thread_window(&mut self, tx: &mut Tx) {
        if self.windows.focus(&self.target) {
            self.close_panel();
            return;
        }
        if self.action_in_progress() || self.editing().is_some() {
            self.error =
                Some("Finish the current edit or action before moving this thread.".into());
            return;
        }
        self.close_panel();
        if let Some(owner) = self.windows.owner.as_mut() {
            owner.restore = true;
            tx.request_user_close();
            return;
        }
        if self.thread().is_none_or(|t| t.archived || t.hidden) {
            return;
        }
        if !self.live {
            self.error = Some("Reconnect before opening another window.".into());
            return;
        }
        let Some(transport) = self.transport.as_ref() else {
            return;
        };
        self.windows.next_id += 1;
        let id = self.windows.next_id;
        let mut spec = crate::spec();
        spec.title = "Armada thread";
        spec.size = (944., 740.);
        let app = crate::shell::menu(App::new(spec), true).recover_panics(true);
        let handle = app.handle();
        let child = match transport.for_window(handle.clone(), id, self.target.environment.clone())
        {
            Ok(child) => child,
            Err(error) => {
                self.error = Some(error.into());
                return;
            }
        };
        let changes = Changes::default();
        let mut state = State::default();
        state.windows.owner = Some(Owner {
            id,
            main: transport.app.clone(),
            changes: changes.clone(),
            last: None,
            restore: false,
            deleted: false,
        });
        state.transport = Some(child);
        state.sidebar = false;
        state.theme = self.theme;
        state.themes.chosen = self.themes.chosen.clone();
        state.zoom_level = self.zoom_level;
        state.preferred_editor.clone_from(&self.preferred_editor);
        state.hide_skills = self.hide_skills;
        state.target = self.target.clone();
        state.draft = self.draft.clone();
        state.draft.input.focused = false;
        state.terminal.height = self.terminal.height;
        state.tools.width = self.tools.width;
        state.details.loading = true;
        let title = self
            .thread()
            .map_or("Armada thread", |t| &t.title)
            .to_owned();
        let session = handle.clone();
        let app = app
            .with_state(state)
            .on_ready(move |_| {
                let title = title.clone();
                session.update(move |s, tx| {
                    tx.set_title(title);
                    s.command(json!({"action":"select","threadId":s.target.thread}));
                    s.switch_family();
                    tx.focus("composer", false);
                });
            })
            .on_focus(State::focus_changed)
            .on_close_request(Self::close_requested)
            .on_quit_request(Self::quit_requested)
            .on_quit(|s, _| s.publish_draft())
            .on_close(Self::window_closed);
        let window = rune::open_window(WindowSpec::from_app(format!("thread-{id}"), app));
        self.windows.children.insert(
            self.target.clone(),
            Popout {
                id,
                window,
                changes,
                app: handle,
            },
        );
        self.hide_terminal(tx);
        self.hide_tools(tx);
        self.clear_find();
        self.cancel_completions();
        self.command(json!({"action":"select","threadId":null}));
        self.details = Default::default();
    }

    pub fn return_thread_window(&mut self) {
        if let Some(child) = self.windows.children.get(&self.target) {
            child.window.focus();
            child.app.update(Self::open_thread_window);
        }
    }

    pub fn redirect(&self, target: Target) -> bool {
        let Some(main) = self.windows.main() else {
            return false;
        };
        main.open();
        main.focus();
        main.update(move |s, tx| s.reveal_target(target, tx));
        true
    }

    pub(crate) fn reveal_target(&mut self, target: Target, tx: &mut Tx) {
        if self.windows.focus(&target) {
            return;
        }
        if self.target.environment == target.environment {
            self.archived = false;
            self.switch(target, tx);
            return;
        }
        let id = self
            .connections
            .hosts
            .iter()
            .find(|host| {
                target
                    .environment
                    .as_ref()
                    .map_or(host.primary, |id| id == &host.id)
            })
            .map(|host| host.id.clone());
        let Some(id) = id else {
            self.error = Some("The thread’s environment is no longer available.".into());
            return;
        };
        self.connections
            .recent
            .insert(target.environment.clone(), target);
        self.connection_command(json!({"type":"switch","environmentId":id}));
        if self.connections.error.is_some() {
            self.error = self.connections.error.take();
        }
    }

    // Only the primary window writes the profile. The last edit must also survive a process-wide quit.
    pub fn publish_draft(&mut self) {
        if self.windows.owner.is_none() {
            return;
        }
        let stamp = self.revision();
        if self
            .windows
            .owner
            .as_ref()
            .is_some_and(|owner| owner.last == Some(stamp))
        {
            return;
        }
        let draft = self
            .editing()
            .map_or(&self.draft, |edit| &edit.original)
            .clone();
        let Some(owner) = self.windows.owner.as_mut() else {
            return;
        };
        owner.last = Some(stamp);
        *owner.changes.lock().unwrap_or_else(|p| p.into_inner()) = Some(draft);
        let target = self.target.clone();
        let id = owner.id;
        owner.main.update(move |s, tx| {
            s.receive_draft(&target, id);
            tx.request_poll();
        });
    }

    fn receive_draft(&mut self, target: &Target, id: u64) {
        let Some(child) = self.windows.children.get(target).filter(|w| w.id == id) else {
            return;
        };
        let draft = child
            .changes
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(mut draft) = draft {
            draft.input.focused = false;
            if let Some(current) = self.draft_mut(target) {
                *current = draft;
            }
            self.profile_changed();
        }
    }

    pub fn collect_drafts(&mut self) {
        let children: Vec<_> = self
            .windows
            .children
            .iter()
            .map(|(target, child)| (target.clone(), child.id))
            .collect();
        for (target, id) in children {
            self.receive_draft(&target, id);
        }
    }

    pub fn check_popout(&mut self, tx: &mut Tx) {
        if !self.windows.detached() || !self.live {
            return;
        }
        if let Some(thread) = self.thread() {
            if thread.hidden || thread.archived {
                tx.request_user_close();
            } else {
                tx.set_title(thread.title.clone());
            }
        }
    }

    pub fn deleted_popout(&mut self, tx: &mut Tx) -> bool {
        let Some(owner) = self.windows.owner.as_mut() else {
            return false;
        };
        owner.deleted = true;
        tx.request_user_close();
        true
    }

    fn window_closed(&mut self, _: &mut Tx) {
        self.publish_draft();
        if let Some(mut transport) = self.transport.take() {
            transport.disconnect_window();
        }
        let Some(owner) = self.windows.owner.take() else {
            return;
        };
        let target = self.target.clone();
        if owner.restore {
            owner.main.open();
            owner.main.focus();
        }
        owner.main.update(move |s, tx| {
            if !s
                .windows
                .children
                .get(&target)
                .is_some_and(|child| child.id == owner.id)
            {
                return;
            }
            s.receive_draft(&target, owner.id);
            if let Some(child) = s.windows.children.remove(&target)
                && child.window.failure().is_some()
            {
                s.error = Some("Could not open the thread window.".into());
            }
            if owner.deleted {
                if s.target == target {
                    s.new_thread(target.project.clone(), tx);
                }
                s.drafts.remove(&target);
                s.profile_changed();
            } else if s.target == target {
                s.details.loading = true;
                s.command(json!({"action":"select","threadId":target.thread}));
                tx.focus("composer", false);
            } else if owner.restore {
                s.reveal_target(target, tx);
            }
        });
    }

    fn allow_close(&mut self, local: bool) -> bool {
        if self.workflows.dirty() && !self.workflows.busy() {
            self.windows.cancel_close();
            self.workflows.confirm = Some(crate::workflows::Confirm::Leave(
                crate::workflows::Destination::Quit(local),
            ));
            if let Some(transport) = &self.transport {
                transport.app.focus();
            }
            return false;
        }
        if self.workflows.busy()
            || self.private_input.saving()
            || self.peers.pending.is_some()
            || self.imports.busy()
            || self.tasks.pending.is_some()
            || self.moves.pending.is_some()
            || self.projects_form.pending.is_some()
            || self.export.pending.is_some()
            || self.cli.saving()
            || self.pending_rewind.is_some()
            || (self.windows.detached() && self.action_in_progress())
        {
            self.windows.cancel_close();
            self.error = Some("Wait for the current action to finish before closing.".into());
            return false;
        }
        if self.editors().any(|(_, f)| f.dirty() || f.saving()) {
            self.close_panel();
            self.windows.closing = local;
            self.panel = Panel::Quit;
            if let Some(transport) = &self.transport {
                transport.app.focus();
            }
            return false;
        }
        true
    }

    pub fn close_requested(&mut self, tx: &mut Tx) -> CloseResponse {
        if self.windows.has_children() {
            tx.request_quit();
            return CloseResponse::Defer;
        }
        if self.allow_close(true) {
            CloseResponse::Close
        } else {
            CloseResponse::Defer
        }
    }

    pub fn quit_requested(&mut self, _: &mut Tx) -> QuitResponse {
        if self.allow_close(false) {
            self.publish_draft();
            QuitResponse::Quit
        } else {
            QuitResponse::Defer
        }
    }

    pub fn discard_and_close(&mut self, tx: &mut Tx) {
        if self.editors().any(|(_, f)| f.saving()) {
            return;
        }
        if self.windows.closing && self.windows.detached() {
            tx.close_window();
        } else {
            self.discard_unsaved_files();
            self.close_panel();
            tx.request_quit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime, TextEdit};

    #[test]
    fn canceling_a_return_keeps_the_editor_and_clears_the_navigation_request() {
        let main = App::new(crate::spec());
        let mut state = State::default();
        state.windows.owner = Some(Owner {
            id: 2,
            main: main.handle(),
            changes: Changes::default(),
            last: None,
            restore: false,
            deleted: false,
        });
        let mut rt = Runtime::new(state, crate::ui::view, (900., 670.), Env::default());
        rt.update(|s, tx| {
            s.files.mode = crate::files::Mode::New;
            s.files.query = TextEdit::new("new.txt");
            s.workspace.writable = true;
            s.submit_file(tx);
            s.files
                .editor_mut()
                .unwrap()
                .code
                .insert("keep this change");
            s.workspace.writable = false;
            s.open_thread_window(tx);
            assert!(s.windows.owner.as_ref().unwrap().restore);
            assert!(matches!(s.close_requested(tx), CloseResponse::Defer));
            assert!(s.panel == Panel::Quit);
            s.close_panel();
            assert!(!s.windows.owner.as_ref().unwrap().restore);
            assert_eq!(s.files.editor().unwrap().code.text, "keep this change");
            assert!(matches!(s.quit_requested(tx), QuitResponse::Defer));
            assert!(!s.windows.closing);
        });
    }

    #[test]
    fn old_windows_cannot_replace_a_new_draft_or_the_same_thread_on_another_host() {
        let mut state = State::default();
        state.target = Target {
            project: "p".into(),
            thread: Some("thread".into()),
            environment: None,
        };
        let remote = Target {
            environment: Some("build".into()),
            ..state.target.clone()
        };
        state.draft.input.insert("local");
        state.drafts.insert(remote.clone(), Draft::default());
        let app = App::new(crate::spec());
        let handle = app.handle();
        let changes = Changes::default();
        let mut draft = Draft::default();
        draft.input.insert("remote");
        draft.input.focused = true;
        *changes.lock().unwrap() = Some(draft);
        let window = rune::open_window(WindowSpec::from_app("draft-test", app));
        state.windows.children.insert(
            remote.clone(),
            Popout {
                id: 3,
                window,
                app: handle,
                changes,
            },
        );
        state.receive_draft(&remote, 2);
        assert!(state.drafts[&remote].input.text.is_empty());
        state.collect_drafts();
        assert_eq!(state.drafts[&remote].input.text, "remote");
        assert!(!state.drafts[&remote].input.focused);
        assert_eq!(state.draft.input.text, "local");
    }
}
