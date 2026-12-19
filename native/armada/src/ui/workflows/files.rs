use super::*;
use crate::workflows::{Editor, Files, Problem};
use rune_kit::{CodeEditor, Kit, syntax::lang_for_path};

fn problems(t: Theme, items: &[Problem]) -> El {
    let mut issues = col().w_full().gap(4.);
    for issue in items {
        issues = issues.child(
            label(issue.describe(), 12.5, 470., t.warning)
                .w_full()
                .wrap()
                .selectable(true),
        );
    }
    issues
}
fn directory(f: &Workflows, t: Theme, files: &Files) -> El {
    let mut head = row()
        .w_full()
        .gap(7.)
        .center_y()
        .child(
            label(&files.directory, 13., 520., t.ink)
                .shrink()
                .grow(1.)
                .truncate()
                .selectable(true),
        )
        .child(
            t.button("copy-folder", "Copy path")
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(files) = &s.workflows.files {
                        tx.copy(files.directory.clone());
                    }
                }),
        );
    if !files.single && f.access.as_ref().is_some_and(|a| a.save) && !f.naming {
        head = head.child(t.primary("workflow-new-file", "New file").on_press(
            |s: &mut State, tx: &mut Tx| {
                s.workflows.naming = true;
                s.workflows.error = None;
                tx.focus("workflow-filename", false);
            },
        ));
    }
    let mut page = scroll("workflow-files")
        .padding(18.)
        .gap(12.)
        .child(head)
        .child(muted(
            t,
            "The server loads these files automatically. Review code before saving.",
        ))
        .child(problems(t, &files.problems));
    if f.naming {
        page = page.child(
            row()
                .key("workflow-new")
                .w_full()
                .gap(8.)
                .center_y()
                .child(
                    text_input(&f.filename, TextStyle::new(14., 450.))
                        .key("workflow-filename")
                        .label("File name")
                        .placeholder("release.ts", t.muted)
                        .single_line()
                        .grow(1.)
                        .shrink()
                        .h(37.)
                        .py(9.)
                        .px(9.)
                        .color(t.ink)
                        .fill(t.bg)
                        .border(1., t.line)
                        .radius(7.)
                        .on_edit(|s: &mut State| &mut s.workflows.filename)
                        .on_submit(State::workflow_create),
                )
                .child(
                    t.button("cancel-file", "Cancel")
                        .on_press(State::workflow_back),
                )
                .child(
                    t.primary("create-workflow-file", "Create")
                        .on_press(State::workflow_create),
                ),
        );
    }
    if files.files.is_empty() {
        page = page.child(muted(t, "No workflow files on this server."));
    }
    for file in &files.files {
        let name = file.name.clone();
        let detail = if file.workflows.is_empty() {
            "No registered workflows".into()
        } else {
            file.workflows.join("  ·  ")
        };
        page = page.child(
            section(t)
                .key(format!("workflow-file-{name}"))
                .role("button")
                .focusable(true)
                .hover_fill(t.hover)
                .label(name.clone())
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(10.)
                        .child(icon(&ic::FILE, 17.).color(t.muted))
                        .child(label(&name, 14., 590., t.ink).shrink().truncate())
                        .child(spacer())
                        .child(icon(&ic::CHEVRON_RIGHT, 16.).color(t.muted)),
                )
                .child(muted(t, detail))
                .child(problems(t, &file.problems))
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.workflow_go(Destination::File(name.clone(), false), tx)
                }),
        );
    }
    page
}

fn editor(f: &Workflows, t: Theme, edit: &Editor, height: f32) -> El {
    let access = f.access.as_ref().filter(|a| a.enabled);
    let writable = access.is_some_and(|a| a.save) && !f.busy();
    let mut bar = row()
        .w_full()
        .center_y()
        .h(40.)
        .gap(7.)
        .child(navigate(
            t,
            "workflow-files-back",
            "Files",
            Destination::Tab(Tab::Files),
        ))
        .child(label(&edit.name, 14., 600., t.ink).truncate().shrink())
        .child(label(
            if !writable {
                "Read only"
            } else if edit.dirty() {
                "Edited"
            } else if edit.baseline.is_none() {
                "New"
            } else {
                ""
            },
            12.,
            460.,
            t.muted,
        ))
        .child(spacer())
        .child(
            t.button("copy-source", "Copy")
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(edit) = &s.workflows.editor {
                        tx.copy(edit.code.text.clone());
                    }
                }),
        );
    if edit.disk.is_some()
        && access.is_some_and(|a| a.remove)
        && f.files.as_ref().is_some_and(|files| !files.single)
        && !edit.conflict()
    {
        bar = bar.child(t.button("remove-definition", "Delete").on_press(|s: &mut State| {
            if let Some(edit) = &s.workflows.editor {
                let note = format!(
                    "Delete {} and discard any unsaved edits? Its workflows can no longer be started.",
                    edit.name,
                );
                let request = json!({"type":"remove","input":{"name":edit.name},"baseline":edit.disk});
                s.workflows.confirm = Some(Confirm::Change(Change { label: "Delete file", note, request }));
            }
        }));
    }
    if writable && edit.dirty() {
        bar = bar.child(
            t.primary("save-definition", "Save")
                .on_press(State::workflow_save),
        );
    }
    let mut area = col().w_full().h(height).gap(9.).px(14.).pb(12.).child(bar);
    let mut space = height - 69.;
    if edit.conflict() {
        let message = if edit.disk.is_none() {
            "This file was removed. Saving will create it again."
        } else {
            "This file changed on the server. Saving will replace that change."
        };
        area = area.child(
            row()
                .w_full()
                .gap(8.)
                .h(36.)
                .center_y()
                .child(
                    label(message, 12.5, 510., t.warning)
                        .grow(1.)
                        .shrink()
                        .truncate()
                        .help(message),
                )
                .child(navigate(
                    t,
                    "workflow-reload",
                    "Reload",
                    Destination::Reload,
                )),
        );
        space -= 45.;
    }
    if let Some(file) = f
        .files
        .as_ref()
        .and_then(|files| files.files.iter().find(|file| file.name == edit.name))
        && !file.problems.is_empty()
    {
        area = area.child(
            col()
                .key("workflow-diagnostics")
                .h(63.)
                .w_full()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(problems(t, &file.problems)),
        );
        space -= 72.;
    }
    area.child(
        CodeEditor::new(&edit.code)
            .key("workflow-code")
            .label(edit.name.clone())
            .language(lang_for_path(&edit.name).unwrap_or_default())
            .height(space.max(90.))
            .wrap_anywhere(true)
            .read_only(!writable)
            .reveal_caret_on_focus(true)
            .on_edit_opt(|s: &mut State| s.workflows.editor.as_mut().map(|e| &mut e.code))
            .on_change(|s: &mut State, _| {
                s.workflows.notice = None;
            })
            .on_key(|s: &mut State, key, tx| {
                (key.is_command('s') || key.is_command('w') || key.key == rune::Key::Escape)
                    && s.workflow_keys(key, tx)
            })
            .build(&Kit::neutral(t.dark)),
    )
}

pub(super) fn view(f: &Workflows, t: Theme, height: f32) -> El {
    if let Some(edit) = &f.editor {
        return editor(f, t, edit, height).key("workflow-editor");
    }
    if let Some(files) = &f.files {
        return directory(f, t, files);
    }
    muted(t, "Reading workflow files…").padding(20.)
}
