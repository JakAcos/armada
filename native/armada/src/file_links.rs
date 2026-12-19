use crate::files::Location;
use crate::state::{Panel, State};
use rune::{PointerPress, PopupItem, PopupMenu, Tx};
use serde::Deserialize;
use serde_json::json;
use std::path::{Component, Path, PathBuf};

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    file: Option<File>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub path: String,
    pub relative: Option<String>,
    kind: String,
    line: Option<usize>,
    column: Option<usize>,
    name: Option<String>,
    mime_type: Option<String>,
    size_bytes: Option<u64>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Open {
    Default,
    Editor,
    Browser,
    Copy,
    Reveal,
}

pub struct Pending {
    pub id: u64,
    cwd: Option<String>,
    action: Open,
}

pub(crate) fn web(href: &str) -> Option<url::Url> {
    url::Url::parse(href).ok().filter(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
    })
}

fn app(href: &str) -> bool {
    href.split_once(':').is_some_and(|(scheme, _)| {
        matches!(
            scheme.to_ascii_lowercase().as_str(),
            "armada" | "t3code" | "t3code-dev" | "t3code-nightly" | "t3code-beta"
        )
    })
}

fn drag_path(cwd: &str, name: &str) -> Option<PathBuf> {
    let root = Path::new(cwd);
    if !root.is_absolute()
        || [cwd, name]
            .iter()
            .any(|s| s.starts_with("//") || s.starts_with(r"\\"))
        || name.contains('\0')
    {
        return None;
    }
    let file = Path::new(name);
    let inside = if file.is_absolute() {
        file.strip_prefix(root).ok()?
    } else {
        file
    };
    if inside.as_os_str().is_empty()
        || inside
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    Some(root.join(inside))
}

pub fn workspace_file(el: rune::El, s: &State, path: &str) -> rune::El {
    let name = path.to_owned();
    let el = el.on_secondary_press(move |s: &mut State, press, tx| {
        s.destination_menu(&name, true, press, tx)
    });
    if !s.local() || !s.workspace.operate {
        return el;
    }
    let Some(root) = s.workspace_cwd() else {
        return el;
    };
    let Some(destination) = drag_path(root, path) else {
        return el;
    };
    let root = root.to_owned();
    el.drag_out(move |s: &State| {
        (s.local() && s.workspace.operate && s.workspace_cwd() == Some(root.as_str()))
            .then(|| rune::DragItem::new().file(&destination))
    })
}

impl State {
    pub fn link_menu(&mut self, href: &str, press: PointerPress, tx: &mut Tx) {
        self.destination_menu(href, false, press, tx);
    }

    fn destination_menu(&mut self, href: &str, literal: bool, press: PointerPress, tx: &mut Tx) {
        let mut menu = PopupMenu::new().item(PopupItem::new("open", "Open"));
        if !literal && web(href).is_some() {
            if self.browser.allowed && self.target.thread.is_some() {
                menu = menu.item(PopupItem::new("preview", "Open in preview"));
            }
        } else if literal || !app(href) {
            let lower = href.to_ascii_lowercase();
            if self.local()
                && self.target.thread.is_some()
                && self.browser.allowed
                && [".pdf", ".html", ".htm"]
                    .iter()
                    .any(|ext| lower.ends_with(ext))
            {
                menu = menu.item(PopupItem::new("preview", "Open in preview"));
            }
            menu = menu.item(PopupItem::new("editor", "Open in editor…"));
            if self.local() && self.workspace.operate {
                menu = menu.item(PopupItem::new("reveal", "Show in folder"));
            }
            menu = menu.item(PopupItem::new("path", "Copy full path"));
        }
        let menu = menu.separator().item(PopupItem::new(
            "copy",
            if literal {
                "Copy relative path"
            } else {
                "Copy link"
            },
        ));
        let href = href.to_owned();
        let target = self.target.clone();
        tx.popup_menu(menu, press, move |s: &mut State, picked, tx: &mut Tx| {
            if s.target != target {
                return;
            }
            let action = match picked {
                Some("open") => Open::Default,
                Some("preview") => Open::Browser,
                Some("editor") => Open::Editor,
                Some("reveal") => Open::Reveal,
                Some("path") => Open::Copy,
                Some("copy") => return tx.copy(href.clone()),
                _ => return,
            };
            s.follow(&href, literal, action, tx);
        });
    }

    pub fn message_link(&mut self, href: &str, tx: &mut Tx) {
        let action = if tx.mods().primary() {
            if web(href).is_some() {
                Open::Browser
            } else {
                Open::Editor
            }
        } else {
            Open::Default
        };
        self.follow(href, false, action, tx);
    }

    pub fn follow(&mut self, href: &str, literal: bool, action: Open, tx: &mut Tx) {
        if href.is_empty() || href.len() > 16384 || href.chars().any(char::is_control) {
            self.error = Some("This link is invalid or too long.".into());
            return;
        }
        self.close_panel();
        let old = self.details.follow.take();
        self.release(old.map(|r| r.id));
        if !literal {
            if app(href) {
                return self.receive_url(href, tx);
            }
            if let Some(url) = web(href) {
                if action == Open::Browser && self.browser.allowed && self.target.thread.is_some() {
                    self.preview_incoming(url.as_str(), false, tx);
                } else if tx.open_url(url.as_str()).is_err() {
                    self.error = Some("Could not open the web browser.".into());
                }
                return;
            }
        }
        let cwd = self.workspace_cwd().map(str::to_owned);
        if let Some(id) = self
            .command(json!({"action":"openPath","input":{"href":href,"cwd":cwd,"literal":literal}}))
        {
            self.details.follow = Some(Pending { id, cwd, action });
        }
    }

    pub fn file_link(&mut self, reply: Reply, tx: &mut Tx) {
        let Some(pending) = self.details.follow.take_if(|p| p.id == reply.id) else {
            return;
        };
        if self.panel != Panel::Closed || pending.cwd.as_deref() != self.workspace_cwd() {
            return;
        }
        let Some(file) = reply.file else {
            self.error = reply.error;
            return;
        };
        let position = file.line.map(|line| Location {
            line,
            column: file.column,
        });
        if pending.action == Open::Copy {
            return tx.copy(file.path);
        }
        if pending.action == Open::Reveal {
            if !self.local() || !self.workspace.operate || tx.reveal_path(&file.path).is_err() {
                self.error = Some("Could not reveal this file on this computer.".into());
            }
            return;
        }
        if self.local()
            && (file.kind == "pdf" && pending.action == Open::Default
                || pending.action == Open::Browser && matches!(file.kind.as_str(), "pdf" | "html"))
            && self.target.thread.is_some()
            && self.browser.allowed
        {
            return self.preview_incoming(&file.path, true, tx);
        }
        if let Some(relative) = file.relative.as_deref() {
            if file.kind == "directory" {
                self.switch_files();
                return self.browse_directory(
                    if relative == "." {
                        String::new()
                    } else {
                        relative.to_owned()
                    },
                    tx,
                );
            }
            if pending.action == Open::Editor {
                return self.linked_editor(relative, position);
            }
            if matches!(file.kind.as_str(), "text" | "markdown" | "html") {
                return self.open_file(relative.to_owned(), position, tx);
            }
        } else if pending.action == Open::Editor {
            self.error = Some("Only workspace files can open in the editor picker.".into());
            return;
        }
        let input = json!({"cwd":pending.cwd,"href":file.path,"literal":true});
        self.show_linked_file(
            file.name.unwrap_or_else(|| file.path.clone()),
            file.mime_type.unwrap_or_default(),
            file.size_bytes,
            input,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_require_a_credential_free_web_origin() {
        assert_eq!(
            web("https://example.org/docs?q=3").unwrap().host_str(),
            Some("example.org")
        );
        for bad in [
            "https://me:pass@example.org",
            "file:///tmp/readme",
            "javascript:alert(1)",
            "data:text/plain,hello",
            "//host",
            "mailto:abc@example.org",
        ] {
            assert!(web(bad).is_none());
        }
    }

    #[test]
    fn local_drags_stay_in_the_workspace_and_use_the_name_on_disk() {
        let root = if cfg!(windows) { r"D:\work" } else { "/work" };
        let path = Path::new(root).join("report#2.txt");
        assert_eq!(drag_path(root, "report#2.txt"), Some(path.clone()));
        assert_eq!(drag_path(root, path.to_str().unwrap()), Some(path));
        for bad in [
            "",
            "../outside.txt",
            "sub/../../vault",
            "//host/share",
            r"\\host\share",
            "/elsewhere",
        ] {
            assert!(drag_path(root, bad).is_none(), "{bad}");
        }
    }
}
