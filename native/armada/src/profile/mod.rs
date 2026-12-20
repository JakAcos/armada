mod disk;
pub(crate) mod vault;

use crate::attachments::SavedFile;
use crate::protocol::Model;
use crate::state::{Draft, State, Target};
use rune::{TextEdit, Tx, WakeKey, WindowPlacement};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Placement {
    position: (i32, i32),
    size: (u32, u32),
    scale: f64,
    maximized: bool,
    full_screen: bool,
}

#[derive(Serialize, Deserialize)]
struct SavedDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<uuid::Uuid>,
    target: Target,
    prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<crate::context::Bundle>,
    attachments: Vec<SavedFile>,
    model: Option<Model>,
    access: String,
    interaction: String,
    worktree: bool,
    /// The user chose the checkout by hand; older profiles leave it out, so their drafts follow the project.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    local: bool,
    base: String,
    branch: String,
}

impl SavedDraft {
    fn capture((target, draft): (&Target, &Draft)) -> Option<Self> {
        if target.project.is_empty()
            || (draft.input.text.is_empty()
                && draft.attachments.is_empty()
                && draft.model.is_none()
                && draft.access.is_empty()
                && draft.worktree.is_none()
                && (target.thread.is_some() || draft.interaction == "default"))
        {
            return None;
        }
        Some(Self {
            id: if target.thread.is_none() {
                uuid::Uuid::parse_str(&draft.id).ok()
            } else {
                None
            },
            target: target.clone(),
            prompt: draft.input.text.clone(),
            context: draft.context(),
            attachments: draft
                .files_for_prompt()
                .filter_map(SavedFile::capture)
                .collect(),
            model: draft.model.clone(),
            access: draft.access.clone(),
            interaction: draft.interaction.clone(),
            worktree: draft.worktree == Some(true),
            local: draft.worktree == Some(false),
            base: draft.base.text.clone(),
            branch: draft.branch.text.clone(),
        })
    }

    fn restore(self, directory: &Path) -> (Target, Draft) {
        let mut draft = Draft {
            id: self.id.unwrap_or_else(uuid::Uuid::new_v4).to_string(),
            input: TextEdit::new(self.prompt),
            attachments: self
                .attachments
                .into_iter()
                .filter_map(|file| file.restore(directory))
                .collect(),
            model: self.model,
            access: self.access,
            interaction: self.interaction,
            worktree: (self.worktree || self.local).then_some(self.worktree),
            base: TextEdit::new(self.base),
            branch: TextEdit::new(self.branch),
            ..Default::default()
        };
        if let Some(context) = self.context {
            draft.restore_context(context, 0);
        }
        (self.target, draft)
    }
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    #[serde(skip)]
    sending: bool,
    target: Target,
    #[serde(default)]
    other_targets: Vec<Target>,
    drafts: Vec<SavedDraft>,
    theme: Option<bool>,
    #[serde(default)]
    themes: crate::themes::Chosen,
    #[serde(default)]
    zoom_level: i8,
    preferred_editor: Option<String>,
    capture_shortcut: Option<String>,
    #[serde(default)]
    hide_skills: bool,
    #[serde(default)]
    notifications: crate::alerts::Mode,
    #[serde(default)]
    in_app: bool,
    #[serde(default)]
    carry_over_dismissed: bool,
    sidebar: bool,
    collapsed: HashSet<String>,
    tool_width: Option<f32>,
    terminal_height: Option<f32>,
    placement: Option<Placement>,
}

impl Snapshot {
    fn capture(s: &State) -> Self {
        Self {
            sending: s.sending(),
            target: s.profile.resume.as_ref().unwrap_or(&s.target).clone(),
            other_targets: s.connections.recent.values().cloned().collect(),
            drafts: s
                .drafts
                .iter()
                .chain(std::iter::once((&s.target, &s.draft)))
                .filter_map(|(target, draft)| {
                    let draft = s
                        .queue_edits
                        .get(target)
                        .map_or(draft, |edit| &edit.original);
                    SavedDraft::capture((target, draft))
                })
                .collect(),
            theme: s.theme,
            themes: s.themes.chosen.clone(),
            zoom_level: s.zoom_level,
            preferred_editor: s.preferred_editor.clone(),
            capture_shortcut: s.capture.shortcut.clone(),
            hide_skills: s.hide_skills,
            notifications: s.alerts.mode,
            in_app: s.alerts.in_app,
            carry_over_dismissed: s.carry_over.dismissed,
            sidebar: s.sidebar,
            collapsed: s.collapsed.clone(),
            tool_width: s.tools.width,
            terminal_height: s.terminal.height,
            placement: s.profile.placement,
        }
    }
    fn apply(self, s: &mut State, directory: &Path) {
        for target in self.other_targets {
            s.connections
                .recent
                .insert(target.environment.clone(), target);
        }
        s.target.environment = self.target.environment.clone();
        s.profile.resume = Some(self.target);
        s.profile.placement = self.placement;
        s.theme = self.theme;
        s.themes.chosen = self.themes;
        s.preferred_editor = self.preferred_editor;
        s.capture.shortcut = self.capture_shortcut;
        s.zoom_level = self
            .zoom_level
            .clamp(crate::shell::Zoom::MIN, crate::shell::Zoom::MAX);
        s.hide_skills = self.hide_skills;
        s.alerts.mode = self.notifications;
        s.alerts.in_app = self.in_app;
        s.carry_over.dismissed = self.carry_over_dismissed;
        s.sidebar = self.sidebar;
        s.collapsed = self.collapsed;
        s.tools.width = self.tool_width;
        s.terminal.height = self.terminal_height;
        s.drafts = self
            .drafts
            .into_iter()
            .map(|draft| draft.restore(directory))
            .collect();
    }
}

#[derive(Default)]
pub struct Profile {
    writer: Option<disk::Writer>,
    placement: Option<Placement>,
    pub(crate) resume: Option<Target>,
    last: Option<u64>,
    due: Option<f64>,
}

const SAVE: WakeKey = WakeKey::new(1);

impl State {
    pub fn load_profile() -> Self {
        let mut s = Self::default();
        match disk::directory().and_then(|directory| disk::load(&mut s, directory)) {
            Ok(writer) => s.profile.writer = Some(writer),
            Err(_) => {
                s.error = Some(
                    "Could not open the desktop profile. Your existing drafts are unchanged."
                        .into(),
                )
            }
        }
        s
    }
    pub fn placement(&self) -> Option<WindowPlacement> {
        let p = self.profile.placement?;
        let (w, h) = p.size;
        if w == 0 || h == 0 || w > 32768 || h > 32768 || !(0.25..=8.).contains(&p.scale) {
            return None;
        }
        Some(WindowPlacement {
            position: p.position,
            content_size: p.size,
            scale: p.scale,
            maximized: p.maximized,
            full_screen: p.full_screen,
            ..Default::default()
        })
    }
    pub fn moved(&mut self, window: WindowPlacement, tx: &mut Tx) -> bool {
        if window.minimized || window.content_size.0 == 0 || window.content_size.1 == 0 {
            return false;
        }
        let previous = self.profile.placement;
        let (position, size) = window
            .restore
            .or_else(|| {
                if window.maximized || window.full_screen {
                    previous.map(|p| (p.position, p.size))
                } else {
                    None
                }
            })
            .unwrap_or((window.position, window.content_size));
        self.profile.placement = Some(Placement {
            position,
            size,
            scale: window.scale,
            maximized: window.maximized,
            full_screen: window.full_screen,
        });
        self.profile_changed();
        tx.request_poll();
        false
    }

    pub fn restore_target(&mut self, tx: &mut Tx) {
        let Some(target) = self.profile.resume.take() else {
            return;
        };
        if let Some(thread) = target.thread
            && self
                .workspace
                .threads
                .iter()
                .any(|t| t.id == thread && !t.archived)
        {
            self.select_thread(thread, tx);
        } else if self
            .workspace
            .projects
            .iter()
            .any(|p| p.id == target.project && !p.archived)
        {
            self.new_thread(target.project, tx);
        }
    }

    pub fn profile_changed(&mut self) {
        self.profile.last = None;
    }

    pub(crate) fn revision(&self) -> u64 {
        let mut stamp = DefaultHasher::new();
        self.target.hash(&mut stamp);
        self.target.project.hash(&mut stamp);
        self.sending().hash(&mut stamp);
        self.theme.hash(&mut stamp);
        self.themes.revision.hash(&mut stamp);
        self.zoom_level.hash(&mut stamp);
        self.preferred_editor.hash(&mut stamp);
        self.capture.shortcut.hash(&mut stamp);
        self.hide_skills.hash(&mut stamp);
        self.alerts.mode.hash(&mut stamp);
        self.alerts.in_app.hash(&mut stamp);
        self.carry_over.dismissed.hash(&mut stamp);
        self.sidebar.hash(&mut stamp);
        self.collapsed.len().hash(&mut stamp);
        self.tools.width.map(f32::to_bits).hash(&mut stamp);
        self.terminal.height.map(f32::to_bits).hash(&mut stamp);
        let draft = self.editing().map_or(&self.draft, |edit| &edit.original);
        draft.id.hash(&mut stamp);
        draft.input.content_revision().hash(&mut stamp);
        draft.branch.content_revision().hash(&mut stamp);
        draft.base.content_revision().hash(&mut stamp);
        draft.model.hash(&mut stamp);
        draft.interaction.hash(&mut stamp);
        draft.access.hash(&mut stamp);
        draft.worktree.hash(&mut stamp);
        for file in &draft.attachments {
            file.id.hash(&mut stamp);
            file.path.is_some().hash(&mut stamp);
        }
        stamp.finish()
    }

    pub fn save_if_changed(&mut self, now: f64, tx: &mut Tx) {
        self.publish_draft();
        let Some(writer) = &self.profile.writer else {
            return;
        };
        let stamp = self.revision();
        if self.profile.last != Some(stamp) {
            self.profile.last = Some(stamp);
            self.profile.due = Some(now + 0.45);
            tx.wake_at_key(SAVE, now + 0.45);
        } else if self.profile.due.is_some_and(|due| now >= due) {
            self.profile.due = None;
            if !writer.queue(
                Snapshot::capture(self),
                self.transport.as_ref().map(|t| t.app.clone()),
            ) {
                self.profile.last = None;
                tx.wake_at_key(SAVE, now + 0.45);
            }
        }
    }

    pub fn finish_profile(&mut self) -> impl FnOnce() + Send + 'static {
        self.collect_drafts();
        let final_save = self
            .profile
            .writer
            .take()
            .map(|writer| (writer, Snapshot::capture(self)));
        move || {
            if let Some((writer, snapshot)) = final_save {
                writer.finish(snapshot);
            }
        }
    }
}
