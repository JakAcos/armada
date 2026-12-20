use super::*;
use crate::project_scripts::{Editor, ICONS};
use rune::TextEdit;

static PLAY: Icon = Icon {
    name: "script-play",
    view: 24.,
    body: r#"<path d="M7 4.5v15l12-7.5z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
static TEST: Icon = Icon {
    name: "script-test",
    view: 24.,
    body: r#"<path d="M10 3v6.5L4.7 19.4A1 1 0 0 0 5.6 21h12.8a1 1 0 0 0 .9-1.6L14 9.5V3M8.5 3h7M7 15h10" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static LINT: Icon = Icon {
    name: "script-lint",
    view: 24.,
    body: r#"<path d="m3 7 2 2 4-4m-6 12 2 2 4-4m4-7h8m-8 6h8m-8 6h8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static CONFIGURE: Icon = Icon {
    name: "script-configure",
    view: 24.,
    body: r#"<path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.8-3.8a6 6 0 0 1-7.9 7.9l-6.9 6.9a2.1 2.1 0 0 1-3-3l6.9-6.9a6 6 0 0 1 7.9-7.9z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static BUILD: Icon = Icon {
    name: "script-build",
    view: 24.,
    body: r#"<path d="m14 11-9 9a2.1 2.1 0 0 1-3-3l9-9m3-5 7 7-3 3-7-7z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static DEBUG: Icon = Icon {
    name: "script-debug",
    view: 24.,
    body: r#"<path d="M8 8a4 4 0 0 1 8 0v7a4 4 0 0 1-8 0zm4 0v11M4 10l4 1m12-1-4 1M3 15h5m13 0h-5M5 20l3-2m11 2-3-2M9 4 7.5 2.5M15 4l1.5-1.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

fn glyph(name: &str) -> &'static Icon {
    match name {
        "test" => &TEST,
        "lint" => &LINT,
        "configure" => &CONFIGURE,
        "build" => &BUILD,
        "debug" => &DEBUG,
        _ => &PLAY,
    }
}

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

pub(super) fn title(s: &State) -> (&'static str, Option<&'static str>) {
    let title = match &s.project_scripts.editor {
        Some(Editor {
            script: Some(_), ..
        }) => "Edit action",
        Some(_) => "Add action",
        None => "Project actions",
    };
    (title, None)
}

/// Runs the project's main action, beside a button for the rest; hidden where nothing applies.
pub(super) fn header(s: &State, t: Theme, width: f32) -> Option<El> {
    if !s.project_scripts_here() || (!s.project_scripts.writable && s.project_scripts().is_empty())
    {
        return None;
    }
    let mut controls = row().gap(2.).center_y();
    let mut more = &PLAY;
    if let Some(primary) = s.primary_project_script()
        && s.can_run_project_scripts()
        && width > 720.
    {
        let id = primary.id.clone();
        more = &ic::CHEVRON_DOWN;
        controls = controls.child(
            t.chip("run-primary-action", &primary.name, glyph(&primary.icon))
                .help(format!("Run action: {}", primary.name))
                .max_w(150.)
                .on_press(move |s: &mut State, tx: &mut Tx| s.run_project_script(id.clone(), tx)),
        );
    }
    Some(
        controls.child(
            t.tool("project-actions", "Project actions", more)
                .on_press(|s: &mut State| s.show_project_scripts()),
        ),
    )
}

fn script_row(s: &State, t: Theme, script: &crate::project_scripts::Script) -> El {
    let run = s.can_run_project_scripts();
    let id = script.id.clone();
    let mut line = row().w_full().gap(2.).center_y().child(
        row()
            .key(format!("run-action-{}", script.id))
            .role("button")
            .focusable(true)
            .label(format!("Run {}", script.name))
            .help(&script.command)
            .grow(1.)
            .shrink()
            .h(36.)
            .gap(8.)
            .px(10.)
            .center_y()
            .radius(7.)
            .hover_fill(t.hover)
            .opacity(if run { 1. } else { 0.5 })
            .disabled(!run)
            .child(icon(glyph(&script.icon), 15.).color(t.muted))
            .child(
                label(&script.label, 13.5, 480., t.ink)
                    .grow(1.)
                    .shrink()
                    .truncate(),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| s.run_project_script(id.clone(), tx)),
    );
    if s.project_scripts.writable {
        let id = script.id.clone();
        line = line.child(
            t.tool(
                format!("edit-action-{}", script.id),
                "Edit action",
                &SETTINGS,
            )
            .disabled(s.project_scripts.saving())
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.edit_project_script(Some(id.clone()), tx)
            }),
        );
    }
    line
}

fn list(s: &State, t: Theme, mut list: El) -> El {
    let scripts = &s.project_scripts;
    if let Some(error) = &scripts.error {
        list = list.child(label(error, 13., 500., t.error).w_full().wrap().padding(8.));
    }
    if s.project_scripts().is_empty() {
        list = list.child(hint(t, "No actions for this project yet.").padding(8.));
    } else if !s.can_run_project_scripts() {
        list = list.child(hint(t, "This connection cannot run commands in terminals.").padding(8.));
    }
    for script in s.project_scripts() {
        list = list.child(script_row(s, t, script));
    }
    if scripts.invalid_file {
        list = list.child(hint(t, "This project's t3.json could not be read.").padding(8.));
    }
    if !scripts.imports.is_empty() && scripts.writable {
        list = list
            .child(t.separator())
            .child(label("From t3.json", 12., 560., t.muted).padding(8.));
        for (index, script) in scripts.imports.iter().enumerate() {
            let name = script["name"].as_str().unwrap_or_default();
            let kind = script["icon"].as_str().unwrap_or("play");
            list = list.child(
                row()
                    .key(format!("import-action-{index}"))
                    .role("button")
                    .focusable(true)
                    .label(format!("Import {name}"))
                    .help(script["command"].as_str().unwrap_or_default())
                    .w_full()
                    .h(36.)
                    .gap(8.)
                    .px(10.)
                    .center_y()
                    .radius(7.)
                    .hover_fill(t.hover)
                    .disabled(scripts.saving())
                    .child(icon(glyph(kind), 15.).color(t.muted))
                    .child(label(name, 13.5, 480., t.ink).grow(1.).shrink().truncate())
                    .child(label("Import", 12., 540., t.accent))
                    .on_press(move |s: &mut State| s.import_project_script(index)),
            );
        }
    }
    if scripts.writable {
        list = list.child(t.separator()).child(
            panels::line(t, "add-action", "Add action", false)
                .disabled(scripts.saving())
                .on_press(|s: &mut State, tx: &mut Tx| s.edit_project_script(None, tx)),
        );
    }
    list
}

fn editor(s: &State, t: Theme, editor: &Editor, mut list: El) -> El {
    let saving = s.project_scripts.saving();
    let field = |value: &TextEdit, key: &'static str, name: &'static str| {
        text_input(value, TextStyle::new(14., 450.))
            .key(key)
            .label(name)
            .placeholder(name, t.muted)
            .color(t.ink)
            .fill(t.bg)
            .border(1., t.line)
            .py(9.)
            .px(10.)
            .radius(7.)
            .w_full()
    };
    list = list
        .gap(8.)
        .child(
            field(&editor.name, "script-name", "Name")
                .h(38.)
                .single_line()
                .on_edit_opt(|s: &mut State| s.project_scripts.editor.as_mut().map(|e| &mut e.name))
                .on_submit(|s: &mut State, _: &mut Tx| s.save_project_script()),
        )
        .child(
            field(&editor.command, "script-command", "Command")
                .h(84.)
                .wrap()
                .on_edit_opt(|s: &mut State| {
                    s.project_scripts.editor.as_mut().map(|e| &mut e.command)
                }),
        );
    let mut icons = row()
        .gap(4.)
        .center_y()
        .child(label("Icon", 13., 520., t.ink).pr(6.));
    for name in ICONS {
        icons = icons.child(
            t.tool(format!("action-icon-{name}"), name, glyph(name))
                .fill(if editor.icon == name {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State| {
                    if let Some(e) = &mut s.project_scripts.editor {
                        e.icon = name;
                    }
                }),
        );
    }
    list = list.child(icons).child(
        panels::line(
            t,
            "action-setup",
            "Run when a worktree is created",
            editor.setup,
        )
        .on_press(|s: &mut State| {
            if let Some(e) = &mut s.project_scripts.editor {
                e.setup = !e.setup;
            }
        }),
    );
    if editor.setup {
        list = list.child(hint(
            t,
            "One action runs on worktree creation. Saving moves that role to this one.",
        ));
    }
    if let Some(error) = &s.project_scripts.error {
        list = list.child(label(error, 13., 500., t.error).w_full().wrap());
    }
    let mut buttons = row().w_full().pt(4.).gap(6.).center_y();
    if editor.script.is_some() {
        buttons = buttons.child(
            t.button(
                "delete-action",
                if editor.deleting {
                    "Confirm delete"
                } else {
                    "Delete"
                },
            )
            .disabled(saving)
            .on_press(|s: &mut State| s.delete_project_script()),
        );
    }
    let blank = editor.name.text.trim().is_empty() || editor.command.text.trim().is_empty();
    list.child(
        buttons
            .child(spacer())
            .child(
                t.button("cancel-action", "Cancel")
                    .disabled(saving)
                    .on_press(|s: &mut State| {
                        s.project_scripts.editor = None;
                        s.project_scripts.error = None;
                    }),
            )
            .child(
                t.primary("save-action", if saving { "Saving…" } else { "Save" })
                    .disabled(saving || blank)
                    .opacity(if blank { 0.5 } else { 1. })
                    .on_press(|s: &mut State| s.save_project_script()),
            ),
    )
}

pub(super) fn view(s: &State, t: Theme, body: El) -> El {
    match &s.project_scripts.editor {
        Some(e) => editor(s, t, e, body),
        None => list(s, t, body),
    }
}
