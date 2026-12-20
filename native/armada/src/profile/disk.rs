use super::{SavedFile, Snapshot, State};
use rune::AppHandle;
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};
use std::thread;
use tempfile::NamedTempFile;

const FILE: &str = "session-v1.json";

pub(super) fn directory() -> io::Result<PathBuf> {
    let root = match std::env::var("ARMADA_HOME")
        .ok()
        .filter(|p| !p.trim().is_empty())
    {
        Some(path) => PathBuf::from(path.trim()),
        None if cfg!(debug_assertions) => {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.t3/armada")
        }
        None => std::env::home_dir()
            .ok_or(io::ErrorKind::NotFound)?
            .join(".armada"),
    };
    if !root.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(root.join("rune"))
}

pub(super) fn load(s: &mut State, directory: PathBuf) -> io::Result<Writer> {
    let mut owned = HashSet::new();
    match fs::File::open(directory.join(FILE)) {
        Ok(file) => {
            let saved: Snapshot = serde_json::from_reader(BufReader::new(file))?;
            for file in saved.drafts.iter().flat_map(|d| &d.attachments) {
                if let Some(path) = file.managed_path(&directory) {
                    owned.insert(path);
                }
            }
            saved.apply(s, &directory);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    Writer::new(directory, owned)
}

pub(super) fn ensure_directory(directory: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(directory)
}

impl Snapshot {
    fn save(&self, directory: &Path, owned: &mut HashSet<PathBuf>) -> io::Result<()> {
        ensure_directory(directory)?;
        let mut retained = HashSet::new();
        for file in self.drafts.iter().flat_map(|d| &d.attachments) {
            if let SavedFile::Managed { id, source, .. } = file
                && let Some(path) = file.managed_path(directory)
            {
                retained.insert(path.clone());
                if let Some(source) = source
                    && !path.try_exists()?
                {
                    let mut temp = NamedTempFile::new_in(directory)?;
                    io::copy(
                        &mut fs::File::open(source.path().join(id.to_string()))?,
                        &mut temp,
                    )?;
                    temp.as_file().sync_all()?;
                    temp.persist_noclobber(&path)?;
                    owned.insert(path);
                }
            }
        }
        let mut temp = NamedTempFile::new_in(directory)?;
        {
            let mut writer = BufWriter::new(&mut temp);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(directory.join(FILE))?;
        // An upload can still need a removed image until the send completes.
        if self.sending {
            owned.extend(retained);
        } else {
            for path in owned.difference(&retained) {
                match fs::remove_file(path) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => (),
                }
            }
            *owned = retained;
        }
        Ok(())
    }
}

struct Job {
    snapshot: Snapshot,
    app: Option<AppHandle<State>>,
}

pub(super) struct Writer {
    sender: SyncSender<Job>,
    thread: thread::JoinHandle<()>,
}

impl Writer {
    fn new(directory: PathBuf, mut owned: HashSet<PathBuf>) -> io::Result<Self> {
        let (sender, jobs) = sync_channel::<Job>(1);
        let thread = thread::Builder::new()
            .name("armada-profile".into())
            .spawn(move || {
                for job in jobs {
                    if job.snapshot.save(&directory, &mut owned).is_err() {
                        if let Some(app) = job.app {
                            app.update(|s, _| {
                                s.error =
                                    Some("Could not save desktop preferences and drafts.".into())
                            });
                        } else {
                            eprintln!("Could not save the desktop profile.");
                        }
                    }
                }
            })?;
        Ok(Self { sender, thread })
    }

    pub(super) fn queue(&self, snapshot: Snapshot, app: Option<AppHandle<State>>) -> bool {
        !matches!(
            self.sender.try_send(Job { snapshot, app }),
            Err(TrySendError::Full(_))
        )
    }

    pub(super) fn finish(self, snapshot: Snapshot) {
        let _ = self.sender.send(Job {
            snapshot,
            app: None,
        });
        drop(self.sender);
        let _ = self.thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Draft, Target};
    use std::sync::Arc;
    use uuid::Uuid;

    #[test]
    fn screenshots_follow_live_notes_across_restart_removal_and_undo() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = HashSet::new();
        let mut original = State::default();
        original.target.project = "demo".into();
        let folder = Arc::new(tempfile::tempdir().unwrap());
        let id = Uuid::new_v4();
        fs::write(folder.path().join(id.to_string()), b"selected pixels").unwrap();
        let screenshot =
            crate::attachments::Attachment::staged(id, "Browser annotation.png".into(), folder);
        let note=Arc::new(serde_json::from_value(serde_json::json!({"kind":"preview-annotation","label":"Mark","contextId":"a","screenshotContextId":"img"})).unwrap());
        let image=Arc::new(serde_json::from_value(serde_json::json!({"kind":"image","label":"Frame","contextId":"img","attachmentId":id})).unwrap());
        original.draft.input.insert("Look");
        original.draft.screenshots.insert("img".into(), screenshot);
        original.draft.records.insert("img".into(), image);
        original.draft.insert_reference(note, "Mark");
        Snapshot::capture(&original)
            .save(root.path(), &mut writer)
            .unwrap();
        let file = root.path().join(format!("{id}.bin"));
        assert_eq!(fs::read(&file).unwrap(), b"selected pixels");
        let saved: Snapshot =
            serde_json::from_slice(&fs::read(root.path().join(FILE)).unwrap()).unwrap();
        let mut restored = State::default();
        saved.apply(&mut restored, root.path());
        let draft = restored.drafts.get_mut(&original.target).unwrap();
        assert!(draft.attachments.is_empty());
        assert_eq!(draft.context().unwrap().records.len(), 2);
        let note = draft.records["a"].clone();
        draft.change_reference(&note, None);
        assert!(draft.context().is_none());
        assert_eq!(draft.file_count(), 0);
        Snapshot::capture(&restored)
            .save(root.path(), &mut writer)
            .unwrap();
        assert!(!file.exists());
        let draft = restored.drafts.get_mut(&original.target).unwrap();
        draft.input.undo();
        assert_eq!(draft.file_count(), 1);
        assert_eq!(
            fs::read(
                draft
                    .files_for_prompt()
                    .next()
                    .unwrap()
                    .path
                    .as_ref()
                    .unwrap()
            )
            .unwrap(),
            b"selected pixels"
        );
        Snapshot::capture(&restored)
            .save(root.path(), &mut writer)
            .unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"selected pixels");
    }

    #[test]
    fn restored_drafts_keep_their_files_until_the_last_send_releases_them() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path();
        let mut state = State::default();
        state.target.project = "one".into();
        state.draft.input.insert("pending");
        state.zoom(crate::shell::Zoom::In);
        state.prefer_editor("vscode".into());
        let colors: std::collections::HashMap<_, _> = [
            "bg",
            "side",
            "surface",
            "hover",
            "line",
            "ink",
            "muted",
            "accent",
            "accentInk",
            "tint",
            "warning",
            "error",
        ]
        .map(|role| (role, "#2b1d14"))
        .into();
        state.themes.chosen = serde_json::from_value(serde_json::json!({
            "dark": {"id": "ember", "label": "Ember", "colors": colors}
        }))
        .unwrap();
        let other = Target {
            environment: None,
            project: "two".into(),
            thread: Some("t".into()),
        };
        let mut draft = Draft::default();
        draft.input.insert("other 🫖");
        draft.insert_reference(Arc::new(serde_json::from_value(serde_json::json!({"kind":"terminal","version":1,"label":"Output","contextId":"terminal-build","text":"build log"})).unwrap()),"Output");
        state.drafts.insert(other.clone(), draft);
        let source = Arc::new(tempfile::tempdir().unwrap());
        let id = Uuid::new_v4();
        fs::write(source.path().join(id.to_string()), b"original").unwrap();
        let user_path = directory.join(format!("{}.png", Uuid::new_v4()));
        fs::write(&user_path, b"user file").unwrap();
        let mut saved = Snapshot::capture(&state);
        let files = &mut saved
            .drafts
            .iter_mut()
            .find(|d| d.target == state.target)
            .unwrap()
            .attachments;
        let note = Uuid::new_v4();
        fs::write(source.path().join(note.to_string()), b"draft notes").unwrap();
        files.push(SavedFile::Managed {
            capture: None,
            name: "Pasted image.png".into(),
            id,
            source: Some(source.clone()),
        });
        files.push(SavedFile::Managed {
            capture: None,
            name: "../notes.md".into(),
            id: note,
            source: Some(source),
        });
        files.push(SavedFile::Local(user_path.clone()));
        let mut owned = HashSet::new();
        saved.save(directory, &mut owned).unwrap();
        drop(saved);
        let mut restored = State::default();
        let saved: Snapshot =
            serde_json::from_slice(&fs::read(directory.join(FILE)).unwrap()).unwrap();
        saved.apply(&mut restored, directory);
        let saved = &restored.drafts[&other];
        assert_eq!(saved.input.text, "other 🫖 Output ");
        let selection = saved.context().unwrap();
        assert_eq!(selection.records[0].data["text"], "build log");
        assert_eq!(
            &saved.input.text[selection.spans[0].start..selection.spans[0].end],
            "Output"
        );
        assert_eq!(restored.zoom_level, 1);
        assert_eq!(restored.themes.chosen, state.themes.chosen);
        assert_eq!(restored.preferred_editor.as_deref(), Some("vscode"));
        let draft = restored.drafts.get_mut(&state.target).unwrap();
        assert_eq!(draft.input.text, "pending");
        assert_eq!(draft.id, state.draft.id);
        let clip_path = draft.attachments[0].path.clone().unwrap();
        assert_eq!(fs::read(&clip_path).unwrap(), b"original");
        let recovered = draft.attachments[1].path.clone().unwrap();
        assert_eq!(recovered.parent(), Some(directory));
        assert_eq!(fs::read(&recovered).unwrap(), b"draft notes");
        assert_eq!(draft.attachments[1].name, "../notes.md");
        draft.attachments.clear();
        let mut newer = Snapshot::capture(&restored);
        newer.sending = true;
        newer.save(directory, &mut owned).unwrap();
        assert!(clip_path.is_file());
        newer.sending = false;
        newer.save(directory, &mut owned).unwrap();
        assert!(!clip_path.exists());
        assert!(!recovered.exists());
        assert_eq!(fs::read(user_path).unwrap(), b"user file");
    }

    #[test]
    fn invalid_or_incomplete_saves_leave_the_previous_session_untouched() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path();
        let file = directory.join(FILE);
        fs::write(&file, b"incomplete").unwrap();
        assert!(load(&mut State::default(), directory.to_owned()).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"incomplete");
        let mut s = State::default();
        s.target.project = "one".into();
        s.draft.input.insert("saved");
        let mut owned = HashSet::new();
        let mut snapshot = Snapshot::capture(&s);
        snapshot.save(directory, &mut owned).unwrap();
        let previous = fs::read(&file).unwrap();
        let temp = tempfile::tempdir().unwrap();
        snapshot.drafts[0].attachments.push(SavedFile::Managed {
            capture: None,
            name: "Pasted image.png".into(),
            id: Uuid::new_v4(),
            source: Some(Arc::new(temp)),
        });
        assert!(snapshot.save(directory, &mut owned).is_err());
        assert_eq!(fs::read(file).unwrap(), previous);
    }
}
