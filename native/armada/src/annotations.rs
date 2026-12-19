use crate::{
    context::Record,
    files::Editor,
    state::{Panel, State, Tool},
};
use rune::{TextEdit, Tx};
use rune_kit::diff::{FileDiff, LineKind, LineRange, LineRef, Side};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

const TOO_LARGE: &str =
    "Choose a smaller selection. A review excerpt can contain up to 32,000 characters.";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    change: &'static str,
    old_line_number: Option<u32>,
    new_line_number: Option<u32>,
    old_position: u32,
    new_position: u32,
    content: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    section_id: String,
    section_title: String,
    pub file_path: String,
    start_index: usize,
    lines: Vec<Row>,
}

pub enum Source {
    Selected(Target),
    Editing(Arc<Record>),
}

pub struct Comment {
    pub source: Source,
    pub input: TextEdit,
    pub excerpt: String,
    pub location: String,
    pub error: Option<String>,
}

impl Target {
    fn file(path: &str, contents: &str, range: (usize, usize)) -> Result<Self, &'static str> {
        let mut current = 1;
        let mut start = 0;
        let mut lines = vec![];
        let mut chars = 0;
        for (i, c) in contents.char_indices().chain([(contents.len(), '\n')]) {
            if c != '\n' && (c != '\r' || contents[i + 1..].starts_with('\n')) {
                continue;
            }
            if i >= range.0 {
                let line = contents[start..i].trim_end_matches('\r');
                chars += line.encode_utf16().count() + 1;
                if chars > 32_001 {
                    return Err(TOO_LARGE);
                }
                lines.push(Row {
                    change: "context",
                    old_line_number: Some(current),
                    new_line_number: Some(current),
                    old_position: current,
                    new_position: current,
                    content: line.to_owned(),
                });
                if i + 1 >= range.1 {
                    break;
                }
            }
            start = i + 1;
            current += 1;
        }
        let first = lines
            .first()
            .ok_or("Select a line in this file.")?
            .old_position;
        if lines.iter().all(|line| line.content.trim().is_empty()) {
            return Err("Select some code to include.");
        }
        Ok(Self {
            section_id: format!("file:{path}"),
            section_title: "File comment".into(),
            file_path: path.into(),
            start_index: first as usize - 1,
            lines,
        })
    }

    fn patch(
        file: &FileDiff,
        range: LineRange,
        section_id: String,
        section_title: String,
        path: String,
    ) -> Result<Self, &'static str> {
        let mut start_index = None;
        let mut rows = Vec::new();
        let mut chars = 0;
        let mut index = 0;
        for hunk in &file.hunks {
            let mut old = hunk.old_start + u32::from(hunk.old_count == 0);
            let mut new = hunk.new_start + u32::from(hunk.new_count == 0);
            for line in &hunk.lines {
                let matches = |at: LineRef| {
                    (if at.side == Side::Old {
                        line.old
                    } else {
                        line.new
                    }) == Some(at.line)
                };
                let first = matches(range.start);
                let last = matches(range.end);
                let collecting = start_index.is_some();
                if collecting || first || last {
                    start_index.get_or_insert(index);
                    chars += line.text.encode_utf16().count() + 2;
                    if chars > 32_000 {
                        return Err(TOO_LARGE);
                    }
                    let change = match line.kind {
                        LineKind::Context => "context",
                        LineKind::Added => "add",
                        LineKind::Removed => "delete",
                    };
                    rows.push(Row {
                        change,
                        old_line_number: line.old,
                        new_line_number: line.new,
                        old_position: old,
                        new_position: new,
                        content: line.text.clone(),
                    });
                    if (first && last) || (collecting && (first || last)) {
                        return Ok(Self {
                            section_id,
                            section_title,
                            file_path: path,
                            start_index: start_index.unwrap_or(index),
                            lines: rows,
                        });
                    }
                }
                old += u32::from(line.old.is_some());
                new += u32::from(line.new.is_some());
                index += 1;
            }
        }
        Err("This selection is no longer in the diff. Select the lines again.")
    }
    fn describe(&self) -> String {
        let line = |row: &Row| row.new_line_number.or(row.old_line_number).unwrap_or(1);
        let start = line(&self.lines[0]);
        let end = line(&self.lines[self.lines.len() - 1]);
        let mut result = format!("{}:{start}", self.file_path);
        if start != end {
            result.push_str(&format!("-{end}"));
        }
        if self.lines[0].change == "delete" {
            result.push_str(" (before)");
        }
        result
    }
    fn excerpt(&self) -> String {
        self.lines
            .iter()
            .map(|line| {
                let marker = match line.change {
                    "add" => "+",
                    "delete" => "-",
                    _ => " ",
                };
                let number = line.new_line_number.or(line.old_line_number).unwrap_or(1);
                format!("{number:>4} {marker} {}", line.content)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
impl Editor {
    fn quote(&self) -> Result<Target, &'static str> {
        Target::file(&self.path, &self.code.text, self.code.range())
    }
}

impl State {
    pub fn comment_file(&mut self, tx: &mut Tx) {
        if let Some(tab) = self.files.editor() {
            self.compose_review(tab.quote(), tx);
        }
    }
    pub fn comment_diff(&mut self, lines: LineRange, tx: &mut Tx) {
        let target = if self.tools.active == Some(Tool::Forge) {
            let r = &self.forge.reader;
            let Some(detail) = &r.detail else { return };
            let Some(file) = r.patch.diff.files().get(lines.file) else {
                return;
            };
            let path = if lines.start.side == Side::Old {
                file.old_path.as_deref().unwrap_or(file.path())
            } else {
                file.path()
            };
            let sha = r
                .patch
                .commit
                .as_ref()
                .or(detail.head_sha.as_ref())
                .map_or("HEAD", String::as_str);
            let id = format!("review:{}:{sha}", detail.item.url);
            let title = format!(
                "{} {} · {}",
                detail.item.scope,
                detail.item.display_key,
                sha.chars().take(9).collect::<String>()
            );
            Target::patch(file, lines, id, title, path.to_owned())
        } else if self.tools.active == Some(Tool::Checkpoints) {
            let Some(file) = self.checkpoints.diff.files().get(lines.file) else {
                return;
            };
            let relative = if lines.start.side == Side::Old {
                file.old_path.as_deref().unwrap_or(file.path())
            } else {
                file.path()
            };
            let root = self
                .checkpoints
                .section()
                .map_or("", |section| section.relative_path.trim_end_matches('/'));
            let path = if root.is_empty() || root == "." {
                relative.to_owned()
            } else {
                format!("{root}/{relative}")
            };
            let (id, title) = match self.checkpoints.page {
                crate::checkpoints::Page::Turn(turn) => {
                    (format!("turn:{turn}"), format!("Turn {turn}"))
                }
                _ => ("thread".into(), "Thread changes".into()),
            };
            Target::patch(file, lines, id, title, path)
        } else {
            let Some(change) = self.review.selected() else {
                return;
            };
            let Some(file) = self.review.diff.files().get(lines.file) else {
                return;
            };
            let path = if lines.start.side == Side::Old {
                change.previous_path.as_ref().unwrap_or(&change.path)
            } else {
                &change.path
            };
            let id = self.review.commit.as_ref().map_or_else(
                || self.review.page.source().to_owned(),
                |sha| format!("commit:{sha}"),
            );
            Target::patch(file, lines, id, self.review.title.clone(), path.clone())
        };
        self.compose_review(target, tx);
    }
    fn compose_review(&mut self, target: Result<Target, &'static str>, tx: &mut Tx) {
        if !self.can_attach() || self.references.busy() || self.sending() {
            return;
        }
        match target {
            Err(error) => self.error = Some(error.into()),
            Ok(target) => {
                self.close_panel();
                self.comment = Some(Comment {
                    input: TextEdit::new(""),
                    excerpt: target.excerpt(),
                    location: target.describe(),
                    source: Source::Selected(target),
                    error: None,
                });
                self.panel = Panel::Comment;
                tx.focus("review-note", false);
            }
        }
    }
    pub fn submit_comment(&mut self) {
        let Some(form) = self.comment.as_mut() else {
            return;
        };
        let page =
            matches!(&form.source,Source::Editing(record) if record.kind=="preview-annotation");
        if page && form.input.text.encode_utf16().count() > 8_000 {
            form.error = Some("Shorten the note to 8,000 characters.".into());
            return;
        }
        if form.input.text.encode_utf16().count() > 16_000 {
            form.error = Some("Shorten the comment to 16,000 characters.".into());
            return;
        }
        let mut request: Value = match &form.source {
            Source::Selected(target) => json!({"kind":"excerpt","target":target}),
            Source::Editing(record) => {
                json!({"kind":if page{"revisePage"}else{"revise"},"record":record})
            }
        };
        request["comment"] = json!(form.input.text);
        self.request_reference(request);
    }
}

impl State {
    pub fn revise_comment(&mut self, tx: &mut Tx) {
        let Some(record) = self
            .draft_reference()
            .filter(|r| matches!(r.kind.as_str(), "review-comment" | "preview-annotation"))
            .cloned()
        else {
            return;
        };
        let page = record.kind == "preview-annotation";
        let (comment, excerpt, location) = if page {
            (
                "comment",
                "targetSummary",
                record.data["pageUrl"].as_str().unwrap_or("").to_owned(),
            )
        } else {
            (
                "text",
                "diff",
                format!(
                    "{} · {}",
                    record.data["filePath"].as_str().unwrap_or(""),
                    record.data["rangeLabel"].as_str().unwrap_or("")
                ),
            )
        };
        let form = Comment {
            input: TextEdit::new(record.data[comment].as_str().unwrap_or("")),
            excerpt: record.data[excerpt].as_str().unwrap_or("").to_owned(),
            location,
            source: Source::Editing(record),
            error: None,
        };
        self.close_panel();
        self.comment = Some(form);
        self.panel = Panel::Comment;
        tx.focus("review-note", false);
    }

    pub fn insert_location(&mut self, tx: &mut Tx) {
        if !self.can_attach() || self.references.busy() || self.sending() {
            return;
        }
        if let Some(form) = self.comment.take_if(|form| {
            form.input.text.trim().is_empty() && matches!(form.source, Source::Selected(_))
        }) {
            let input = &mut self.draft.input;
            input.set_caret(input.text.len());
            if !input.text.is_empty() {
                input.insert("\n");
            }
            input.insert(&format!("{} ", form.location));
            self.close_panel();
            self.reveal_prompt(tx);
        }
    }

    pub fn reveal_prompt(&mut self, tx: &mut Tx) {
        if self.tools.maximized || self.tools.covers_chat {
            self.hide_tools(tx);
        }
        tx.focus("composer", false);
        self.profile_changed();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_range_uses_whole_lines_and_excludes_the_untouched_next_line() {
        let text = "前置\r\nconst attempt = 4;\rreturn retry();\nkeep\n";
        let start = text.find("attempt").unwrap();
        let end = text.find("keep").unwrap();
        let target = Target::file("test.ts", text, (start, end)).unwrap();
        assert_eq!(target.start_index, 1);
        assert_eq!(target.describe(), "test.ts:2-3");
        assert_eq!(target.lines[0].content, "const attempt = 4;");
        assert_eq!(target.lines[1].content, "return retry();");
        let caret = Target::file("test.ts", text, (end, end)).unwrap();
        assert_eq!(caret.describe(), "test.ts:4");
        assert!(Target::file("test.ts", text, (text.len(), text.len())).is_err());
        assert!(Target::file("emoji", &"🍓".repeat(16001), (0, 0)).is_err());
    }
    #[test]
    fn reverse_diff_selections_keep_patch_order_and_real_line_positions_across_gaps() {
        let patch = "--- a/lib.ts\n+++ b/lib.ts\n@@ -1,3 +1,2 @@\n start\n-remove\n-old\n+new\n@@ -20,2 +19,2 @@\n context\n-prev\n+after\n";
        let file = &rune_kit::diff::parse(patch)[0];
        let range = LineRange {
            file: 0,
            start: LineRef::new(Side::New, 19),
            end: LineRef::new(Side::Old, 3),
        };
        let target = |range| {
            Target::patch(
                file,
                range,
                "unstaged".into(),
                "Working tree".into(),
                "lib.ts".into(),
            )
        };
        let selection = target(range).unwrap();
        assert_eq!(selection.start_index, 2);
        assert_eq!(
            selection
                .lines
                .iter()
                .map(|line| (
                    line.change,
                    line.old_position,
                    line.new_position,
                    line.content.as_str()
                ))
                .collect::<Vec<_>>(),
            [
                ("delete", 3, 2, "old"),
                ("add", 4, 2, "new"),
                ("context", 20, 19, "context")
            ]
        );
        let deleted = target(LineRange::line(0, range.end)).unwrap();
        assert_eq!(deleted.describe(), "lib.ts:3 (before)");
        assert!(
            target(LineRange {
                end: LineRef::new(Side::Old, 18),
                ..range
            })
            .is_err()
        );
    }
}
