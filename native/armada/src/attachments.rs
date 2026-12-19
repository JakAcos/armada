use crate::state::{Panel, State, Target};
use rune::{ClipboardContent, ClipboardImage, Key, KeyEvent, Tx};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempPath;
use uuid::Uuid;

const ATTACHMENT_LIMIT: usize = 100;

#[derive(Clone, Serialize)]
pub struct Attachment {
    #[serde(skip)]
    pub id: Uuid,
    pub name: String,
    pub path: Option<PathBuf>,
    #[serde(skip)]
    temporary: Option<Arc<TempPath>>,
    #[serde(skip)]
    clipboard: bool,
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
            path: Some(path.to_owned()),
            clipboard: false,
            thumbnail: None,
            temporary: None,
        })
    }

    fn prepared(&mut self, file: TempPath) {
        self.clipboard = true;
        self.path = Some(file.to_path_buf());
        self.temporary = Some(Arc::new(file));
    }
}

#[derive(Serialize, Deserialize)]
pub enum SavedFile {
    Local(PathBuf),
    Clipboard {
        id: Uuid,
        #[serde(skip)]
        source: Option<Arc<TempPath>>,
    },
}

impl SavedFile {
    pub fn capture(file: &Attachment) -> Option<Self> {
        let path = file.path.as_ref()?;
        Some(if file.clipboard {
            Self::Clipboard {
                id: file.id,
                source: file.temporary.clone(),
            }
        } else {
            Self::Local(path.clone())
        })
    }

    pub fn restore(self, directory: &Path) -> Option<Attachment> {
        match self {
            Self::Local(path) => Attachment::path(&path),
            Self::Clipboard { id, .. } => Some(Attachment {
                id,
                name: "Pasted image.png".into(),
                path: Some(directory.join(format!("{id}.png"))),
                temporary: None,
                clipboard: true,
                thumbnail: None,
            }),
        }
    }
}

impl Attachment {
    pub fn load_thumbnail(&mut self, images: &rune::ImageCache) {
        if let Some(path) = &self.path
            && self.thumbnail.is_none()
            && let Some(ext) = path.extension().and_then(|s| s.to_str())
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        {
            self.thumbnail = Some(images.file_scaled(path, 24., 2.));
        }
    }
}

fn stage_png(image: &ClipboardImage) -> std::io::Result<TempPath> {
    let mut file = tempfile::Builder::new()
        .prefix("armada-")
        .suffix(".png")
        .tempfile()?;
    file.write_all(image.png())?;
    Ok(file.into_temp_path())
}

impl State {
    pub fn can_attach(&self) -> bool {
        self.project().is_some()
            && !self.thread().is_some_and(|thread| thread.archived)
            && !self.editing().is_some_and(crate::queue::Edit::saving)
    }

    pub fn can_send(&self) -> bool {
        self.live
            && !self.sending()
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
            if self.draft.attachments.len() >= ATTACHMENT_LIMIT {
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
                    Ok(Some(paths)) => s.attach_paths(&paths, tx),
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
        if !(key.is_command('v') || (key.mods.shift && key.key == Key::Insert)) {
            return false;
        }
        let target = self.target.clone();
        let plain = key.mods.shift && key.key != Key::Insert;
        tx.read_clipboard(move |s: &mut State, data, tx| {
            if target == s.target && s.can_attach() {
                s.paste_draft(data, plain, tx);
            }
        });
        true
    }

    fn paste_draft(&mut self, data: &ClipboardContent, plain: bool, tx: &mut Tx) {
        if !plain && !data.files().is_empty() {
            self.attach_paths(data.files(), tx);
        } else if !plain && let Some(image) = data.image() {
            self.stage_image(image.clone());
        } else if !data.text().is_empty() {
            self.draft.input.paste(data.text());
        }
    }

    fn stage_image(&mut self, image: ClipboardImage) {
        if self.draft.attachments.len() >= ATTACHMENT_LIMIT {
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
            name: "Pasted image.png".into(),
            path: None,
            clipboard: true,
            thumbnail: Some(transport.images.load_scaled(image.png().to_vec(), 24., 2.)),
            temporary: None,
        });
        if let Err(error) = rune::task::spawn("armada-clipboard", move || {
            let file = stage_png(&image);
            app.update(move |s, _| s.file_ready(&target, id, file));
        }) {
            self.file_ready(&self.target.clone(), id, Err(error));
        }
    }

    fn file_ready(&mut self, target: &Target, id: Uuid, result: std::io::Result<TempPath>) {
        let Some(draft) = self.draft_mut(target) else {
            return;
        };
        let Some(file) = draft.attachments.iter_mut().find(|item| item.id == id) else {
            return;
        };
        match result {
            Ok(path) => file.prepared(path),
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
        let temporary = stage_png(&image).unwrap();
        let path = temporary.to_path_buf();
        let mut file = Attachment::path(&path).unwrap();
        file.prepared(temporary);
        let sending = file.clone();
        drop(file);
        assert_eq!(std::fs::read(&path).unwrap(), image.png());
        drop(sending);
        assert!(!path.exists());
    }
}
