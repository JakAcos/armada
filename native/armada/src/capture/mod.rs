mod platform;

use crate::attachments::{ATTACHMENT_LIMIT, Attachment, staging_directory};
use crate::state::{Panel, State, Target};
use rune::{Shortcut, ShortcutError, ShortcutId, Tx};
use rune_kit::ShortcutRecorderState;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub use platform::portal;

struct Frame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    app: String,
    title: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub app_name: String,
    pub window_title: String,
    captured_at: u64,
}

struct Prepared {
    attachment: Attachment,
    info: Info,
    bytes: Arc<[u8]>,
    dimensions: (u32, u32),
}

pub struct Preview {
    pub image: rune::Image,
    pub info: Info,
    pub dimensions: (u32, u32),
    file: Attachment,
}

struct Pending {
    id: Uuid,
    target: Target,
    draft: String,
    _cancel: mpsc::Sender<()>,
    _picker: Option<std::io::PipeWriter>,
}

#[derive(Default)]
pub struct Capture {
    pub shortcut: Option<String>,
    registered: Option<ShortcutId>,
    pub recorder: ShortcutRecorderState,
    pub notice: Option<String>,
    pending: Option<Pending>,
    pub preview: Option<Preview>,
    pub include_details: bool,
}

fn check_size(w: u32, h: u32) -> Result<(), String> {
    if w == 0 || h == 0 || w > 16384 || h > 16384 || u64::from(w) * u64::from(h) > 36_000_000 {
        Err("The capture is empty or too large.".into())
    } else {
        Ok(())
    }
}

fn visible(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn encode(
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(Vec<u8>, (u32, u32)), String> {
    let mut scale = (2560. / width as f64).min(1600. / height as f64).min(1.);
    let (bytes, dimensions) = loop {
        let w = ((width as f64 * scale).round() as u32).max(1);
        let h = ((height as f64 * scale).round() as u32).max(1);
        let smaller;
        let rgba = if (w, h) == (width, height) {
            pixels
        } else {
            smaller =
                rune::downsample_rgba(width, height, pixels, w, h).map_err(|e| e.to_string())?;
            &smaller
        };
        let png = rune::encode_png_rgba8(w, h, rgba).map_err(|e| e.to_string())?;
        if png.len() <= 10 * 1024 * 1024 {
            break (png, (w, h));
        }
        scale *= 0.75;
    };

    Ok((bytes, dimensions))
}

impl Frame {
    fn prepare(self, id: Uuid) -> Result<Prepared, String> {
        check_size(self.width, self.height)?;
        let captured_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Check the system clock.")?
            .as_millis() as u64;
        let name = visible(&self.app, 125);
        let info = Info {
            app_name: if name.is_empty() {
                "Window".into()
            } else {
                name
            },
            window_title: visible(&self.title, 500),
            captured_at,
        };
        let (bytes, dimensions) = encode(self.width, self.height, &self.rgba)?;
        let dir = staging_directory().map_err(|e| e.to_string())?;
        std::fs::write(dir.path().join(id.to_string()), &bytes).map_err(|e| e.to_string())?;
        let attachment = Attachment::staged(id, "Screenshot.png".into(), Arc::new(dir));
        Ok(Prepared {
            info,
            attachment,
            bytes: bytes.into(),
            dimensions,
        })
    }
}

impl Capture {
    pub fn reset(&mut self) {
        self.pending = None;
        self.preview = None;
        self.notice = None;
        self.include_details = false;
        self.recorder =
            ShortcutRecorderState::new(self.shortcut.as_deref().and_then(|v| v.parse().ok()));
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    fn matches(&self, id: Uuid, target: &Target, draft: &str) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.target == *target && p.draft == draft)
    }
}

impl State {
    pub fn can_capture(&self) -> bool {
        self.can_attach()
            && !self.action_in_progress()
            && self.draft.file_count() < ATTACHMENT_LIMIT
    }

    pub fn show_capture(&mut self) {
        self.close_panel();
        self.capture.reset();
        self.panel = Panel::Capture;
    }

    pub fn start_capture(&mut self) {
        self.run_capture(!portal());
    }

    fn run_capture(&mut self, delayed: bool) {
        if !self.can_capture()
            || self.capture.waiting()
            || self.connections.login.is_some()
            || !matches!(self.panel, Panel::Closed | Panel::Capture)
        {
            return;
        }
        let Some(transport) = &self.transport else {
            return;
        };
        let handle = transport.app.clone();
        let id = Uuid::new_v4();
        let (cancel, rx) = mpsc::channel();
        let (picker, close) = if portal() {
            let Ok((reader, writer)) = std::io::pipe() else {
                self.error = Some("Could not open the screenshot picker.".into());
                return;
            };
            (Some(reader), Some(writer))
        } else {
            (None, None)
        };
        self.capture.reset();
        self.capture.pending = Some(Pending {
            id,
            target: self.target.clone(),
            draft: self.draft.id.clone(),
            _cancel: cancel,
            _picker: close,
        });
        self.panel = Panel::Capture;
        if let Err(e) = rune::task::spawn("armada-capture", move || {
            if delayed
                && rx.recv_timeout(Duration::from_secs(3)) != Err(mpsc::RecvTimeoutError::Timeout)
            {
                return;
            }
            let result = platform::capture(picker)
                .and_then(|frame| frame.map(|frame| frame.prepare(id)).transpose());
            handle.update(move |s, tx| s.captured(id, result, tx));
        }) {
            self.capture.pending = None;
            self.capture.notice = Some(format!("Could not start capture. {e}"));
        }
    }

    fn captured(&mut self, id: Uuid, result: Result<Option<Prepared>, String>, tx: &mut Tx) {
        if self.panel != Panel::Capture || !self.capture.matches(id, &self.target, &self.draft.id) {
            return;
        }
        self.capture.pending = None;
        if !self.can_capture() {
            self.close_panel();
            return;
        }
        let Some(transport) = self.transport.as_ref() else {
            self.close_panel();
            return;
        };
        match result {
            Ok(Some(mut ready)) => {
                ready.attachment.thumbnail =
                    Some(transport.images.load_scaled(ready.bytes.clone(), 24., 2.));
                self.capture.preview = Some(Preview {
                    image: transport.images.load_scaled(ready.bytes, 1200., 1.),
                    info: ready.info,
                    dimensions: ready.dimensions,
                    file: ready.attachment,
                });
            }
            Ok(None) => {
                self.close_panel();
                tx.focus("composer", false);
                return;
            }
            Err(message) => self.capture.notice = Some(message),
        }
        transport.app.open();
        transport.app.focus();
    }

    pub fn attach_capture(&mut self, tx: &mut Tx) {
        if self.panel != Panel::Capture || !self.can_capture() {
            return;
        }
        if let Some(mut preview) = self.capture.preview.take() {
            if self.capture.include_details {
                preview.file.capture = Some(preview.info);
            }
            self.draft.attachments.push(preview.file);
            self.close_panel();
            tx.focus("composer", false);
        }
    }

    pub fn bind_capture(&mut self, key: Option<&Shortcut>) -> Result<(), ShortcutError> {
        let app = &self
            .transport
            .as_ref()
            .ok_or(ShortcutError::NotRunning)?
            .app;
        let chord = key.map(ToString::to_string);
        if self.capture.shortcut == chord && self.capture.registered.is_some() {
            return Ok(());
        }
        let registration = if let Some(key) = key {
            let expected = key.to_string();
            let shortcut = app.register_shortcut_named(
                key.clone(),
                format!("capture-window-{}", expected.replace('+', "-")),
                "Capture a window for the current Armada draft",
                move |s, _| {
                    if s.panel == Panel::Closed && s.capture.shortcut.as_ref() == Some(&expected) {
                        s.run_capture(false);
                    }
                },
            )?;
            Some(shortcut)
        } else {
            None
        };
        if let Some(old) = self.capture.registered
            && let Err(error) = app.unregister_shortcut(old)
        {
            if let Some(new) = registration {
                let _ = app.unregister_shortcut(new);
            }
            return Err(error);
        }
        self.capture.registered = registration;
        self.capture.shortcut = chord;
        self.capture.notice = None;
        Ok(())
    }

    pub fn restore_capture(&mut self) {
        if let Some(saved) = self.capture.shortcut.take()
            && let Err(e) = saved.parse().and_then(|key| self.bind_capture(Some(&key)))
        {
            self.error = Some(format!("Could not restore the capture shortcut. {e}"));
        }
    }

    pub fn clear_capture_shortcut(&mut self) {
        match self.bind_capture(None) {
            Ok(()) => self.capture.reset(),
            Err(e) => self.capture.notice = Some(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_or_stale_captures_never_enter_another_draft() {
        let id = Uuid::new_v4();
        let mut c = Capture::default();
        let target = Target {
            project: "p".into(),
            ..Default::default()
        };
        let (_cancel, _) = mpsc::channel();
        c.pending = Some(Pending {
            id,
            target: target.clone(),
            draft: "d".into(),
            _cancel,
            _picker: None,
        });
        assert!(c.matches(id, &target, "d"));
        assert!(!c.matches(id, &target, "replacement"));
        assert!(!c.matches(
            id,
            &Target {
                environment: Some("other".into()),
                ..target.clone()
            },
            "d"
        ));
        c.reset();
        assert!(!c.matches(id, &target, "d"));
    }

    #[test]
    fn capture_scales_down_to_fit_and_dismissal_removes_the_staged_file() {
        let frame = Frame {
            width: 3200,
            height: 40,
            rgba: vec![255; 3200 * 40 * 4],
            app: "Test".into(),
            title: "  Build\u{202e} report\n".into(),
        };
        let data = frame.prepare(Uuid::new_v4()).unwrap();
        assert_eq!(data.dimensions, (2560, 32));
        assert_eq!(data.info.window_title, "Build report");
        let path = data.attachment.path.clone().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), &*data.bytes);
        drop(data);
        assert!(!path.exists());
    }
}
