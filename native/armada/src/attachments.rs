use crate::state::{Panel, State, Target};
use rune::{ClipboardContent, ClipboardImage, KeyEvent, Tx};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use uuid::Uuid;

pub const ATTACHMENT_LIMIT: usize = 100;

#[derive(Deserialize)]
pub struct DroppedPaths {
    id: u64,
    files: Vec<PathBuf>,
    links: Vec<String>,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Attachment {
    #[serde(rename = "localId")]
    pub id: Uuid,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<crate::capture::Info>,
    pub path: Option<PathBuf>,
    #[serde(skip)]
    temporary: Option<Arc<TempDir>>,
    #[serde(skip)]
    managed: bool,
    #[serde(skip)]
    pub thumbnail: Option<rune::Image>,
}

impl Attachment {
    fn path(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_str()?.to_owned();
        if !path.is_absolute() || path.to_str().is_none() {
            return None;
        }
        Some(Self {
            id: Uuid::new_v4(),
            name,
            capture: None,
            path: Some(path.to_owned()),
            managed: false,
            thumbnail: None,
            temporary: None,
        })
    }

    pub fn staged(id: Uuid, name: String, directory: Arc<TempDir>) -> Self {
        Self {
            id,
            name,
            capture: None,
            managed: true,
            thumbnail: None,
            path: Some(directory.path().join(id.to_string())),
            temporary: Some(directory),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub enum SavedFile {
    Local(PathBuf),
    #[serde(alias = "Clipboard")]
    Managed {
        id: Uuid,
        #[serde(default = "pasted_image")]
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        capture: Option<crate::capture::Info>,
        #[serde(skip)]
        source: Option<Arc<TempDir>>,
    },
}

fn pasted_image() -> String {
    "Pasted image.png".into()
}

fn managed_name(id: Uuid, name: &str) -> String {
    // Older profiles stored pasted images under their UUID with a PNG extension.
    let ext = if name == "Pasted image.png" {
        "png"
    } else {
        "bin"
    };
    format!("{id}.{ext}")
}

impl SavedFile {
    pub fn managed_path(&self, directory: &Path) -> Option<PathBuf> {
        match self {
            Self::Managed { id, name, .. } => Some(directory.join(managed_name(*id, name))),
            Self::Local(_) => None,
        }
    }

    pub fn capture(file: &Attachment) -> Option<Self> {
        let path = file.path.as_ref()?;
        Some(if file.managed {
            Self::Managed {
                name: file.name.clone(),
                id: file.id,
                source: file.temporary.clone(),
                capture: file.capture.clone(),
            }
        } else {
            Self::Local(path.clone())
        })
    }

    pub fn restore(self, directory: &Path) -> Option<Attachment> {
        match self {
            Self::Local(path) => Attachment::path(&path),
            Self::Managed {
                id, name, capture, ..
            } => Some(Attachment {
                id,
                capture,
                path: Some(directory.join(managed_name(id, &name))),
                name,
                temporary: None,
                managed: true,
                thumbnail: None,
            }),
        }
    }
}

impl Attachment {
    // The session writer unlinks removed screenshots. A restored editor still owns them for Undo.
    pub fn retain_for_undo(&mut self) {
        if !self.managed || self.temporary.is_some() {
            return;
        }
        let Some((path, parent)) = self
            .path
            .as_ref()
            .and_then(|path| path.parent().map(|parent| (path, parent)))
        else {
            return;
        };
        let Ok(dir) = tempfile::Builder::new()
            .prefix(".annotation-")
            .tempdir_in(parent)
        else {
            return;
        };
        let copy = dir.path().join(self.id.to_string());
        if std::fs::hard_link(path, &copy)
            .or_else(|_| std::fs::copy(path, &copy).map(|_| ()))
            .is_ok()
        {
            self.path = Some(copy);
            self.temporary = Some(Arc::new(dir));
        }
    }

    pub fn load_thumbnail(&mut self, images: &rune::ImageCache) {
        if let Some(path) = &self.path
            && self.thumbnail.is_none()
            && let Some(ext) = Path::new(&self.name).extension().and_then(|s| s.to_str())
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        {
            self.thumbnail = Some(images.file_scaled(path, 24., 2.));
        }
    }
}

pub fn staging_directory() -> std::io::Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    builder.prefix("armada-").tempdir()
}

fn stage_png(image: &ClipboardImage, id: Uuid) -> std::io::Result<TempDir> {
    let directory = staging_directory()?;
    std::fs::write(directory.path().join(id.to_string()), image.png())?;
    Ok(directory)
}

impl State {
    pub fn can_attach(&self) -> bool {
        self.project().is_some()
            && !self.popped()
            && !self.move_closed()
            && (!self.live || self.workspace.operate)
            && !self.rewinding()
            && !self.thread().is_some_and(|thread| thread.archived)
            && !self.editing().is_some_and(crate::queue::Edit::saving)
    }

    pub fn can_send(&self) -> bool {
        self.live
            && !self.sending()
            && !self
                .checking_paths
                .values()
                .any(|draft| draft == &self.draft.id)
            && !self.references.busy()
            && self.private_input.pending.is_none()
            && self.panel != Panel::Private
            && !self.suggestion.expanding()
            && self.can_attach()
            && !self.editing_stale()
            && (!self.draft.input.text.trim().is_empty()
                || !self.draft.attachments.is_empty()
                || self.editing().is_some_and(crate::queue::Edit::has_files))
            && self
                .draft
                .attachments
                .iter()
                .all(|file| file.path.is_some())
    }

    pub fn drop_paths(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        if paths.is_empty() || !self.can_attach() {
            return;
        }
        if paths.len() > ATTACHMENT_LIMIT || self.checking_paths.len() >= 4 {
            self.error = Some("Choose a smaller batch or wait for the previous files.".into());
            return;
        }
        if paths
            .iter()
            .any(|p| p.to_str().is_none_or(|s| s.is_empty() || s.len() > 65_536))
        {
            self.error = Some("Could not read a dropped path.".into());
            return;
        }
        if let Some(id) = self.command(serde_json::json!({"action":"prepareDrop","paths":paths})) {
            self.checking_paths.insert(id, self.draft.id.clone());
            self.close_panel();
            tx.focus("composer", false);
        }
    }

    pub fn dropped_paths(&mut self, result: DroppedPaths, tx: &mut Tx) {
        if self.checking_paths.remove(&result.id).as_ref() != Some(&self.draft.id)
            || !self.can_attach()
            || self.panel != Panel::Closed
        {
            return;
        }
        self.error = result.error;
        if self.local() && !result.links.is_empty() {
            let input = &mut self.draft.input;
            let space = if input.text.is_empty() || input.text.ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            input.set_caret(input.text.len());
            input.paste(&format!("{space}{} ", result.links.join(" ")));
        }
        self.attach_paths(&result.files, tx);
    }

    pub fn attach_paths(&mut self, paths: &[PathBuf], tx: &mut Tx) {
        if !self.can_attach() {
            return;
        }
        for path in paths {
            if self
                .draft
                .attachments
                .iter()
                .any(|file| file.path.as_ref() == Some(path))
            {
                continue;
            }
            if self.draft.file_count() >= ATTACHMENT_LIMIT {
                self.error = Some(format!(
                    "Attach up to {ATTACHMENT_LIMIT} files per message."
                ));
                break;
            }
            let Some(mut file) = Attachment::path(path) else {
                self.error = Some("Select a file using its full path.".into());
                continue;
            };
            if let Some(transport) = &self.transport {
                file.load_thumbnail(&transport.images);
            }
            self.draft.attachments.push(file);
        }
        self.close_panel();
        tx.focus("composer", false);
    }

    pub fn pick_attachments(&mut self, tx: &mut Tx) {
        let target = self.target.clone();
        self.close_panel();
        tx.open_files(
            rune::FileDialogOptions {
                title: "Attach files".into(),
                ..Default::default()
            },
            move |s: &mut Self, result, tx| {
                if s.target != target {
                    return;
                }
                match result {
                    Ok(Some(paths)) => s.drop_paths(&paths, tx),
                    Ok(None) => {}
                    Err(_) => {
                        s.toggle(Panel::Attach);
                        tx.focus("panel-field", false);
                    }
                }
            },
        );
    }

    pub fn composer_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.suggestion_key(key, tx) || self.queue_key(key, tx) {
            return true;
        }
        if !(key.is_command('v') && key.mods.shift) {
            return false;
        }
        let target = self.target.clone();
        tx.read_clipboard(move |s: &mut State, data, _| {
            if target == s.target
                && s.panel == Panel::Closed
                && s.connections.login.is_none()
                && s.can_attach()
            {
                s.inspect_paste(data.text());
            }
        });
        true
    }

    pub fn paste_draft(&mut self, data: &ClipboardContent, tx: &mut Tx) -> bool {
        if self.panel != Panel::Closed || self.connections.login.is_some() || !self.can_attach() {
            return true;
        }
        if !data.files().is_empty() {
            self.drop_paths(data.files(), tx);
        } else if let Some(image) = data.image() {
            self.stage_image(image.clone());
        } else if !data.text().is_empty() {
            self.inspect_paste(data.text());
        }
        true
    }

    fn stage_image(&mut self, image: ClipboardImage) {
        if self.draft.file_count() >= ATTACHMENT_LIMIT {
            self.error = Some(format!(
                "Attach up to {ATTACHMENT_LIMIT} files per message."
            ));
            return;
        }
        if image.png().len() > 10 * 1024 * 1024 {
            self.error = Some("Choose an image up to 10 MiB.".into());
            return;
        }
        let Some(transport) = &self.transport else {
            self.error = Some("Wait for the server before pasting an image.".into());
            return;
        };
        let app = transport.app.clone();
        let target = self.target.clone();
        let id = Uuid::new_v4();
        self.draft.attachments.push(Attachment {
            id,
            name: pasted_image(),
            capture: None,
            path: None,
            managed: true,
            thumbnail: Some(transport.images.load_scaled(image.png().to_vec(), 24., 2.)),
            temporary: None,
        });
        if let Err(error) = rune::task::spawn("armada-clipboard", move || {
            let file = stage_png(&image, id);
            app.update(move |s, _| s.file_ready(&target, id, file));
        }) {
            self.file_ready(&self.target.clone(), id, Err(error));
        }
    }

    fn file_ready(&mut self, target: &Target, id: Uuid, result: std::io::Result<TempDir>) {
        let Some(draft) = self.draft_mut(target) else {
            return;
        };
        let Some(file) = draft.attachments.iter_mut().find(|item| item.id == id) else {
            return;
        };
        match result {
            Ok(dir) => {
                let mut staged = Attachment::staged(id, file.name.clone(), Arc::new(dir));
                staged.thumbnail = file.thumbnail.take();
                *file = staged;
            }
            Err(_) => {
                draft.attachments.retain(|item| item.id != id);
                self.error = Some("Could not prepare the clipboard image.".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_files_outlive_the_draft_only_while_a_send_needs_the_bytes() {
        let image = ClipboardImage::from_rgba(1, 1, &[10, 30, 80, 255]).unwrap();
        let id = Uuid::new_v4();
        let temporary = stage_png(&image, id).unwrap();
        let file = Attachment::staged(id, pasted_image(), Arc::new(temporary));
        let path = file.path.clone().unwrap();
        let sending = file.clone();
        drop(file);
        assert_eq!(std::fs::read(&path).unwrap(), image.png());
        drop(sending);
        assert!(!path.exists());
    }
}
