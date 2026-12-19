use crate::private_input::Position;
use crate::state::{Draft, Panel, State};
use rune::{Mark, MarkRange, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub context_id: String,
    pub kind: String,
    pub label: String,
    #[serde(flatten)]
    pub data: Value,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub context_id: String,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Bundle {
    pub records: Vec<Arc<Record>>,
    pub spans: Vec<Span>,
}

pub type Records = HashMap<String, Arc<Record>>;

#[derive(Deserialize)]
pub struct Reply {
    id: u64,
    record: Option<Arc<Record>>,
    label: Option<String>,
    error: Option<String>,
}

#[derive(Default)]
pub struct References {
    pending: Option<(u64, Position)>,
    pub preview: Option<Arc<Record>>,
}

impl References {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn failed(&mut self, id: u64) {
        self.pending.take_if(|(expected, _)| *expected == id);
    }
}

impl Draft {
    pub fn change_reference(&mut self, old: &Record, update: Option<(Arc<Record>, &str)>) {
        let ranges = self
            .input
            .pills()
            .filter_map(|(range, id)| (id == old.context_id).then_some(range))
            .collect::<Vec<_>>();
        self.input.undo_group(|input| {
            for range in ranges.into_iter().rev() {
                if let Some((record, label)) = &update {
                    input.replace_with_pill(range, record.context_id.clone(), label);
                    if input.text[input.focus..].starts_with(' ') {
                        input.set_caret(input.focus + 1);
                    }
                } else {
                    let end = range.end + usize::from(input.text[range.end..].starts_with(' '));
                    input.set_selection(range.start, end);
                    input.paste("");
                }
            }
        });
        if let Some((record, _)) = update {
            self.records.insert(record.context_id.clone(), record);
        }
    }

    pub fn spans(&self) -> Vec<Span> {
        self.input
            .pills()
            .map(|(range, id)| Span {
                context_id: id.to_owned(),
                start: range.start,
                end: range.end,
            })
            .collect()
    }

    // Deleted records may still be reachable through Undo. Only live pills leave the editor.
    pub fn context(&self) -> Option<Bundle> {
        let spans = self.spans();
        if spans.is_empty() {
            return None;
        }
        let mut seen = HashSet::new();
        let records = spans
            .iter()
            .filter(|span| seen.insert(&span.context_id))
            .filter_map(|span| self.records.get(&span.context_id).cloned())
            .collect();
        Some(Bundle { records, spans })
    }

    pub fn restore_context(&mut self, bundle: Bundle, offset: usize) {
        let mut marks = self.input.marks().to_vec();
        for record in bundle.records {
            self.records.insert(record.context_id.clone(), record);
        }
        for span in bundle.spans {
            let range = span.start.saturating_add(offset)..span.end.saturating_add(offset);
            if self.records.contains_key(&span.context_id)
                && self
                    .input
                    .text
                    .get(range.clone())
                    .is_some_and(|text| !text.is_empty() && !text.contains('\n'))
            {
                marks.push(MarkRange::new(range, Mark::Pill(span.context_id)));
            }
        }
        self.input.set_marks(marks);
    }

    pub fn insert_reference(&mut self, record: Arc<Record>, label: &str) {
        let id = record.context_id.clone();
        let label = if let Some(old) = self.records.get(&id) {
            &old.label
        } else {
            label
        };
        let (start, end) = self.input.range();
        let prefix = self.input.text[..start].ends_with(|c: char| !c.is_whitespace());
        let suffix = !self.input.text[end..].starts_with(char::is_whitespace);
        self.input.undo_group(|input| {
            if prefix {
                input.insert(" ");
            }
            input.insert_pill(id.clone(), label);
            if suffix {
                input.insert(" ");
            } else if input.text[input.focus..].starts_with(' ') {
                input.set_caret(input.focus + 1);
            }
        });
        self.records.entry(id).or_insert(record);
    }
}

impl State {
    pub fn draft_reference(&self) -> Option<&Arc<Record>> {
        let preview = self.references.preview.as_ref()?;
        self.draft
            .records
            .get(&preview.context_id)
            .filter(|record| {
                Arc::ptr_eq(preview, record)
                    && self.can_attach()
                    && !self.sending()
                    && self
                        .draft
                        .input
                        .pills()
                        .any(|(_, id)| id == preview.context_id)
            })
    }

    pub fn remove_reference(&mut self, tx: &mut Tx) {
        let Some(record) = self.draft_reference().cloned() else {
            return;
        };
        self.draft.change_reference(&record, None);
        self.close_panel();
        self.reveal_prompt(tx);
    }

    pub fn request_reference(&mut self, request: Value) {
        if self.references.busy() || !self.can_attach() || self.sending() {
            return;
        }
        if let Some(id) = self.command(json!({"action":"reference","request":request})) {
            self.references.pending = Some((id, Position::from(&self.draft.input)));
        }
    }

    pub fn reference_reply(&mut self, reply: Reply, tx: &mut Tx) {
        let Some((_, origin)) = self.references.pending.take_if(|(id, _)| *id == reply.id) else {
            return;
        };
        if !self.can_attach()
            || !matches!(self.panel, Panel::Closed | Panel::Comment)
            || origin != Position::from(&self.draft.input)
        {
            self.error = Some("The draft changed. Attach the reference again.".into());
            return;
        }
        if let (Some(record), Some(label)) = (reply.record, reply.label) {
            self.cancel_completions();
            if let Some(crate::annotations::Source::Editing(old)) =
                self.comment.as_ref().map(|form| &form.source)
            {
                self.draft.change_reference(old, Some((record, &label)));
            } else {
                self.draft.insert_reference(record, &label);
            }
            if self.panel == Panel::Comment {
                self.close_panel();
            }
            self.error = None;
            self.reveal_prompt(tx);
        } else if let Some(form) = self.comment.as_mut() {
            form.error = reply.error;
            tx.focus("review-note", false);
        } else {
            self.error = reply.error;
        }
    }

    pub fn cancel_reference(&mut self) {
        if let Some((id, _)) = self.references.pending.take() {
            self.release(Some(id));
        }
    }

    pub fn inspect_reference(&mut self, record: Arc<Record>) {
        self.close_panel();
        self.references.preview = Some(record);
        self.panel = Panel::Reference;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    fn record(id: &str, text: &str) -> Arc<Record> {
        Arc::new(
            serde_json::from_value(
                json!({"version":1,"kind":"terminal","label":"Build","contextId":id,"text":text}),
            )
            .unwrap(),
        )
    }

    #[test]
    fn deleted_selections_stay_in_undo_but_out_of_the_next_message() {
        let mut draft = Draft::default();
        draft.input.insert("Find 🦊 that error");
        draft
            .input
            .set_selection("Find 🦊 ".len(), "Find 🦊 that".len());
        draft.insert_reference(record("build", "first"), "Build");
        assert_eq!(draft.input.text, "Find 🦊 Build error");
        assert_eq!(draft.input.focus, "Find 🦊 Build ".len());
        assert_eq!(draft.context().unwrap().records.len(), 1);
        draft.input.undo();
        assert_eq!(draft.input.text, "Find 🦊 that error");
        assert!(draft.context().is_none());
        draft.input.redo();
        let span = &draft.context().unwrap().spans[0];
        draft.input.set_selection(span.start, span.end);
        draft.input.insert("Build");
        assert!(draft.context().is_none());
        draft.input.undo();
        assert_eq!(draft.context().unwrap().records[0].data["text"], "first");
    }

    #[test]
    fn revising_and_removing_a_draft_selection_are_independent_undo_steps() {
        let mut draft = Draft::default();
        let first = record("one", "first");
        let second = record("two", "second");
        draft.input.insert("Fix 🪲");
        draft.insert_reference(first.clone(), "Old");
        draft.input.insert("please");
        draft.change_reference(&first, Some((second.clone(), "New text")));
        assert_eq!(draft.input.text, "Fix 🪲 New text please");
        assert_eq!(draft.context().unwrap().records[0].data["text"], "second");
        draft.change_reference(&second, None);
        assert_eq!(draft.input.text, "Fix 🪲 please");
        assert!(draft.context().is_none());
        draft.input.undo();
        assert_eq!(draft.context().unwrap().records[0].data["text"], "second");
        draft.input.undo();
        assert_eq!(draft.input.text, "Fix 🪲 Old please");
        assert_eq!(draft.context().unwrap().records[0].data["text"], "first");
    }

    #[test]
    fn recovered_records_use_their_own_ranges_after_an_existing_prompt() {
        let mut draft = Draft::default();
        draft.insert_reference(record("one", "first"), "Build");
        let mut old = Draft {
            input: TextEdit::new("check"),
            ..Default::default()
        };
        old.input.set_caret(5);
        old.insert_reference(record("two", "second"), "Build");
        let offset = draft.input.text.len();
        draft.input.insert(&old.input.text);
        draft.restore_context(old.context().unwrap(), offset);
        let bundle = draft.context().unwrap();
        assert_eq!(bundle.spans.len(), 2);
        assert_eq!(bundle.records[0].data["text"], "first");
        assert_eq!(bundle.records[1].data["text"], "second");
        assert_eq!(
            &draft.input.text[bundle.spans[1].start..bundle.spans[1].end],
            "Build"
        );
    }
}
