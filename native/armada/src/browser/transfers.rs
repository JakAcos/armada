use super::Sheet;
use crate::state::State;
use rune::{FileDialogOptions, Tx};
use serde_json::json;
use std::path::PathBuf;

impl State {
    pub fn answer_browser_dialog(&mut self, accept: bool) {
        let view = &self.browser.view;
        let Some(d) = view.control.as_ref().and_then(|c| c.dialog.as_ref()) else {
            return;
        };
        let mut input = json!({"type":"dialog","accept":accept});
        if let Some(id) = &d.auth_challenge_id {
            input["authChallengeId"] = json!(id);
            if accept {
                input["username"] = json!(view.prompt.text);
                input["password"] = json!(view.password.text);
            }
        } else if d.kind == "prompt" && accept {
            input["promptText"] = json!(view.prompt.text);
        }
        self.browser.view.password.clear();
        self.browser_input(input);
    }
    pub fn upload_browser_files(&mut self, paths: &[PathBuf]) {
        let view = &self.browser.view;
        let Some(chooser) = &view.chooser else { return };
        if !view.owned() {
            return;
        }
        let request =
            json!({"type":"upload","watchId":view.watch,"chooserId":chooser.id,"paths":paths});
        self.browser_action(request);
    }
    pub fn pick_browser_files(&mut self, tx: &mut Tx) {
        let v = &self.browser.view;
        let Some(chooser) = v.chooser.as_ref() else {
            return;
        };
        let id = chooser.id;
        let watch = v.watch;
        tx.open_files(
            FileDialogOptions {
                title: "Choose files for this page".into(),
                ..Default::default()
            },
            move |s: &mut State, result, tx| {
                if s.browser.view.watch != watch
                    || s.browser.view.chooser.as_ref().is_none_or(|c| c.id != id)
                {
                    return;
                }
                match result {
                    Ok(files) => s.upload_browser_files(&files.unwrap_or_default()),
                    Err(_) => {
                        s.browser_sheet(Sheet::Upload);
                        tx.focus("browser-path", false);
                    }
                }
            },
        );
    }

    fn save_browser_file(&mut self, id: u64, path: &std::path::Path) {
        self.browser_action(json!({"type":"download","watchId":self.browser.view.watch,"downloadId":id,"destination":path}));
    }
    pub fn save_browser_download(&mut self, id: u64, tx: &mut Tx) {
        let v = &self.browser.view;
        let Some(file) = v.downloads.iter().find(|f| f.download_id == id) else {
            return;
        };
        let watch = v.watch;
        tx.save_file(
            FileDialogOptions {
                title: "Save browser download".into(),
                file_name: Some(crate::media::suggested_name(&file.file_name)),
                ..Default::default()
            },
            move |s: &mut State, result, tx| {
                if s.browser.view.watch != watch {
                    return;
                }
                match result {
                    Ok(Some(path)) => s.save_browser_file(id, &path),
                    Ok(None) => {}
                    Err(_) => {
                        s.browser_sheet(Sheet::Save(id));
                        tx.focus("browser-path", false);
                    }
                }
            },
        );
    }
    pub fn submit_browser_path(&mut self) {
        let path = PathBuf::from(self.browser.field.text.trim());
        if !path.is_absolute() {
            self.browser.error = Some("Enter an absolute file path.".into());
            return;
        }
        match self.browser.sheet {
            Sheet::Upload => self.upload_browser_files(&[path]),
            Sheet::Save(id) => self.save_browser_file(id, &path),
            _ => {}
        }
    }
}
