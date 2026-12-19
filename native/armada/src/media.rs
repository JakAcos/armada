use crate::state::{Panel, State};
use base64::{Engine, engine::general_purpose::STANDARD};
use rune::{FileDialogOptions, Image, Tx};
use serde::{Deserialize, Deserializer};
use serde_json::json;
use std::path::Path;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stored {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

impl Stored {
    pub(super) fn request(&self) -> serde_json::Value {
        json!({
            "action":"attachment", "attachmentId":self.id, "fileName":self.name,
            "mimeType":self.mime_type, "sizeBytes":self.size_bytes,
        })
    }

    pub fn description(&self) -> String {
        let size = match self.size_bytes {
            n if n < 1024 => format!("{n} B"),
            n if n < 1024 * 1024 => format!("{:.1} KB", n as f64 / 1024.),
            n => format!("{:.1} MB", n as f64 / 1_048_576.),
        };
        format!("{}  ·  {size}", self.name)
    }
}

pub fn suggested_name(name: &str) -> String {
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim_matches([' ', '.']);
    let name = name.replace(|c: char| c.is_control() || r#"<>:"|?*"#.contains(c), "_");
    if name.is_empty() {
        "attachment".into()
    } else {
        name
    }
}

fn image_bytes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    STANDARD
        .decode(<&str>::deserialize(d)?)
        .map_err(serde::de::Error::custom)
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reply {
    Image {
        #[serde(deserialize_with = "image_bytes")]
        data: Vec<u8>,
        #[serde(rename = "mimeType")]
        mime_type: Option<String>,
    },
    Text {
        text: String,
    },
    Binary,
    Failed,
    Saved,
    Exists,
}

pub enum Content {
    Loading,
    Image(Image),
    Text(String),
    Unavailable,
    Failed,
}

pub struct Preview {
    source: serde_json::Value,
    name: String,
    pub description: String,
    pub downloadable: bool,
    pub content: Content,
    pub saving: Option<u64>,
    pub notice: Option<&'static str>,
    pub(crate) request: u64,
}

impl Preview {
    pub(crate) fn disconnected(&mut self) {
        if matches!(self.content, Content::Loading) {
            self.content = Content::Failed;
        }
        if self.saving.take().is_some() {
            self.notice = Some("Could not save the attachment. Try again.");
        }
    }
}

impl State {
    pub fn show_attachment(&mut self, file: Stored) {
        self.show_preview(file.request(), file.description(), file.name, true);
    }

    pub fn show_tool_image(&mut self, image: &crate::activity::Picture) {
        let name = format!("Tool image {}", image.index + 1);
        self.show_preview(image.request(), name.clone(), name, false);
    }

    pub fn show_linked_file(
        &mut self,
        name: String,
        mime_type: String,
        size: Option<u64>,
        input: serde_json::Value,
    ) {
        let request = json!({
            "action": "filePreview",
            "threadId": self.target.thread,
            "input": input,
            "mimeType": mime_type,
            "sizeBytes": size.unwrap_or_default(),
        });
        self.show_preview(request, name.clone(), name, size.is_some());
    }

    fn show_preview(
        &mut self,
        source: serde_json::Value,
        description: String,
        name: String,
        downloadable: bool,
    ) {
        self.close_panel();
        if let Some(request) = self.command(source.clone()) {
            self.panel = Panel::Attachment;
            self.preview = Some(Preview {
                request,
                source,
                description,
                name,
                downloadable,
                content: Content::Loading,
                saving: None,
                notice: None,
            });
        }
    }

    pub fn save_attachment(&mut self, path: &Path) {
        let Some(p) = &mut self.preview else { return };
        if p.saving.is_some() || !p.downloadable {
            return;
        }
        let Some(path) = path.to_str().filter(|_| path.is_absolute()) else {
            p.notice = Some("Choose an absolute path including a file name.");
            return;
        };
        let mut request = p.source.clone();
        request["destination"] = path.into();
        if let Some(id) = self.command(request) {
            self.downloads.insert(id);
            if let Some(p) = &mut self.preview {
                p.saving = Some(id);
                p.notice = None;
            }
            self.panel = Panel::Attachment;
        }
    }

    pub fn choose_destination(&mut self, tx: &mut Tx) {
        let Some(p) = &self.preview else { return };
        if p.saving.is_some() || !p.downloadable {
            return;
        }
        let request = p.request;
        tx.save_file(
            FileDialogOptions {
                title: "Save attachment".into(),
                file_name: Some(suggested_name(&p.name)),
                ..Default::default()
            },
            move |s: &mut Self, answer, tx| {
                if s.preview.as_ref().is_none_or(|p| p.request != request) {
                    return;
                }
                match answer {
                    Ok(Some(path)) => s.save_attachment(&path),
                    Ok(None) => (),
                    Err(_) => {
                        s.panel = Panel::SaveAttachment;
                        s.field.clear();
                        tx.focus("panel-field", false);
                    }
                }
            },
        );
    }

    pub fn attachment_reply(&mut self, id: u64, mut reply: Reply) {
        if self.receive_picture(id, &mut reply) {
            return;
        }
        if self.export.pending == Some(id) {
            let error = match reply {
                Reply::Saved => None,
                Reply::Exists => Some("That file already exists. Choose another name.".into()),
                _ => Some("Could not save the plan. Check the folder and try again.".into()),
            };
            self.plan_finished(id, error);
            return;
        }
        if self.downloads.remove(&id) {
            let message = match reply {
                Reply::Saved => "Saved",
                Reply::Exists => "This file already exists. Choose a new name.",
                _ => "Could not save the attachment. Check the folder and try again.",
            };
            if let Some(p) = &mut self.preview
                && p.saving == Some(id)
            {
                p.saving = None;
                p.notice = Some(message);
            } else if !matches!(reply, Reply::Saved) {
                self.error = Some(message.into());
            }
            return;
        }
        let Some(p) = &mut self.preview else { return };
        if id != p.request {
            return;
        }
        p.content = match reply {
            Reply::Image { data, mime_type } => {
                if p.source["action"] == "toolImage" {
                    let suffix = match mime_type.as_deref() {
                        Some("image/jpeg") => ".jpg",
                        Some("image/png") => ".png",
                        Some("image/webp") => ".webp",
                        Some("image/gif") => ".gif",
                        _ => "",
                    };
                    p.name.push_str(suffix);
                    p.source["sizeBytes"] = data.len().into();
                    p.downloadable = true;
                }
                self.transport
                    .as_ref()
                    .map_or(Content::Failed, |transport| {
                        Content::Image(transport.images.load_scaled(data, 1440., 1.))
                    })
            }
            Reply::Text { text } => Content::Text(text),
            Reply::Binary => Content::Unavailable,
            _ => Content::Failed,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_download_name_stays_in_the_chosen_directory() {
        assert_eq!(suggested_name(r"../..\Downloads\test.md"), "test.md");
        assert_eq!(suggested_name("../../.ssh/key"), "key");
        assert_eq!(suggested_name(".."), "attachment");
        assert_eq!(suggested_name("/tmp/"), "attachment");
        assert_eq!(suggested_name("file.bin:stream"), "file.bin_stream");
    }
}
