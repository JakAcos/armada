use super::*;
use rune::Key;
use rune_kit::{CodeEditor, Kit, syntax::lang_for_path};

fn toolbar(s: &State, t: Theme) -> El {
    let mut bar = row()
        .w_full()
        .h(53.)
        .px(10.)
        .gap(3.)
        .center_y()
        .window_drag();
    for (key, title, mode, glyph) in [
        ("browse", "Files", Mode::Browse, &ic::FOLDER_OPEN),
        ("find", "Find", Mode::Find, &ic::FILE_CODE),
        ("grep", "Search", Mode::Search, &ic::SEARCH),
    ] {
        bar = bar.child(
            t.chip(key, title, glyph)
                .fill(if mode == s.files.mode {
                    t.tint
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |s: &mut State, tx: &mut Tx| s.show_files(mode, tx)),
        );
    }
    bar.child(spacer())
        .child(
            t.tool("new-file", "New file", &ic::PLUS)
                .disabled(!s.workspace.writable)
                .on_press(|s: &mut State, tx: &mut Tx| s.show_files(Mode::New, tx)),
        )
        .child(
            t.tool(
                "fit-files",
                if s.tools.maximized {
                    "Restore"
                } else {
                    "Maximize"
                },
                &ic::FIT,
            )
            .on_press(|s: &mut State| s.tools.maximized = !s.tools.maximized),
        )
        .child(
            t.tool("hide-files", "Hide files", &ic::CLOSE)
                .on_press(State::hide_tools),
        )
}

fn tabs(s: &State, t: Theme) -> El {
    let mut tabs = row()
        .key("file-tabs")
        .w_full()
        .h(39.)
        .px(7.)
        .gap(3.)
        .center_y()
        .scroll_x();
    for (index, tab) in s
        .files
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, f)| f.cwd == s.files.cwd)
    {
        let name = base(&tab.path);
        let selected = s.files.current == Some(index) && s.files.mode == Mode::Edit;
        let mut item = row()
            .key(format!("tab-{}", tab.id))
            .role("button")
            .focusable(true)
            .label(tab.path.clone())
            .help(tab.path.clone())
            .radius(6.)
            .fill(if selected { t.tint } else { Color::TRANSPARENT })
            .hover_fill(t.hover)
            .h(28.)
            .px(9.)
            .gap(6.)
            .center_y()
            .child(icon(&ic::FILE_CODE, 14.).color(t.muted))
            .child(
                label(name, 12., 500., if selected { t.accent } else { t.muted })
                    .truncate()
                    .max_w(160.),
            )
            .on_press(move |s: &mut State, tx: &mut Tx| s.select_editor(index, tx));
        if tab.dirty() {
            item = item.child(dot(t.warning));
        }
        tabs = tabs.child(crate::file_links::workspace_file(item, s, &tab.path));
    }
    tabs
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn search(s: &State, t: Theme) -> El {
    let files = &s.files;
    let path = matches!(files.mode, Mode::New | Mode::SaveAs);
    let hint = match files.mode {
        Mode::Search => "Search file contents",
        Mode::New => "New file path, relative to the project",
        Mode::SaveAs => "Save a copy at a new path",
        _ => "Find a file by name or path",
    };
    let mut input = row().w_full().gap(6.).center_y().child(
        text_input(&files.query, TextStyle::new(13.5, 450.))
            .key("file-query")
            .label(hint)
            .single_line()
            .grow(1.)
            .w(0.)
            .min_w(0.)
            .h(35.)
            .px(10.)
            .color(t.ink)
            .border(1., t.line)
            .radius(7.)
            .placeholder(hint, t.muted)
            .fill(t.bg)
            .on_edit(|s: &mut State| &mut s.files.query)
            .on_input_change(|s: &mut State, _| s.list_files())
            .on_submit(State::submit_file)
            .on_key_preview(move |s: &mut State, key, tx| {
                if !path && matches!(key.key, Key::Up | Key::Down) {
                    s.files.move_selection(key.key == Key::Down);
                    tx.scroll_into_view(format!("result-{}", s.files.selected));
                    true
                } else {
                    false
                }
            }),
    );
    if path {
        input = input.child(
            t.primary(
                "create-file",
                if files.mode == Mode::New {
                    "Create"
                } else {
                    "Save copy"
                },
            )
            .disabled(!s.workspace.writable || files.query.text.trim().is_empty())
            .on_press(State::submit_file),
        );
    }
    let mut view = col()
        .key("search-area")
        .w_full()
        .padding(10.)
        .gap(6.)
        .child(input.key("search-field"));
    if files.mode == Mode::Search {
        let mut options = row().key("search-options").w_full().gap(4.);
        for (key, title, checked) in [
            ("case", "Match case", files.case_sensitive),
            ("word", "Whole word", files.whole_word),
            ("regex", "Regex", files.regex),
        ] {
            options = options.child(
                t.button(key, title)
                    .fill(if checked { t.tint } else { Color::TRANSPARENT })
                    .on_press(move |s: &mut State| {
                        match key {
                            "case" => s.files.case_sensitive = !checked,
                            "word" => s.files.whole_word = !checked,
                            _ => s.files.regex = !checked,
                        }
                        s.list_files();
                    }),
            );
        }
        view = view.child(options);
    }
    view
}

fn directory(s: &State, t: Theme) -> El {
    let dir = &s.files.directory;
    let parent = dir
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent)
        .to_owned();
    let name = if dir.is_empty() {
        s.project().map_or("Workspace", |p| p.title.as_str())
    } else {
        dir
    };
    row()
        .w_full()
        .h(45.)
        .px(9.)
        .center_y()
        .gap(4.)
        .child(
            t.tool("parent", "Parent directory", &ic::CHEVRON_LEFT)
                .disabled(dir.is_empty())
                .on_press(move |s: &mut State, tx: &mut Tx| s.browse_directory(parent.clone(), tx)),
        )
        .child(label(name, 13., 600., t.ink).truncate().grow(1.).shrink())
        .child(
            t.button("refresh-files", "Refresh")
                .on_press(State::list_files),
        )
}

fn results(s: &State, t: Theme) -> El {
    let f = &s.files;
    let browse = f.mode == Mode::Browse;
    let mut list = scroll("file-results").h(0.).min_h(0.).px(8.).pb(8.);
    let result = |index: usize, title: &str| {
        row()
            .key(format!("result-{index}"))
            .role("button")
            .label(title)
            .focusable(true)
            .w_full()
            .px(9.)
            .gap(8.)
            .center_y()
            .radius(6.)
            .fill(if !browse && f.selected == index {
                t.tint
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(t.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| s.choose_entry(index, tx))
    };
    for (i, entry) in f.entries.iter().enumerate() {
        let folder = entry.kind == "directory";
        let glyph = if folder {
            &ic::FOLDER
        } else if lang_for_path(&entry.path).is_some() {
            &ic::FILE_CODE
        } else {
            &ic::FILE_TEXT
        };
        let color = if folder && !entry.ignored {
            t.accent
        } else {
            t.muted
        };
        let path = if browse {
            base(&entry.path)
        } else {
            &entry.path
        };
        let mut line = result(i, &entry.path)
            .h(31.)
            .child(icon(glyph, 15.).color(color))
            .child(
                label(path, 13., 450., if entry.ignored { t.muted } else { t.ink })
                    .truncate()
                    .grow(1.)
                    .shrink(),
            );
        if folder {
            line = line.child(icon(&ic::CHEVRON_RIGHT, 12.).color(t.muted));
        } else {
            line = crate::file_links::workspace_file(line, s, &entry.path);
        }
        list = list.child(line);
    }
    for (i, hit) in f.hits.iter().enumerate() {
        let line = format!("{}:{}", hit.path, hit.line_number);
        list = list.child(
            result(i, &line).h(52.).child(
                col()
                    .w_full()
                    .gap(2.)
                    .child(label(line, 12., 500., t.muted).truncate().w_full())
                    .child(
                        label(hit.line_content.trim(), 13., 450., t.ink)
                            .truncate()
                            .w_full(),
                    ),
            ),
        );
    }
    let message = if f.loading() {
        Some("Loading…")
    } else if f.truncated {
        Some("Showing the first results. Narrow your search to see more.")
    } else if f.entries.is_empty() && f.hits.is_empty() && f.error.is_none() {
        if browse {
            Some("Empty folder")
        } else if f.query.text.is_empty() {
            None
        } else {
            Some("No matches")
        }
    } else {
        None
    };
    if let Some(msg) = message {
        list = list.child(el().padding(12.).child(label(msg, 13., 430., t.muted)));
    }
    list
}

fn editor(s: &State, t: Theme, area: El, mut available: f32) -> El {
    let f = &s.files;
    let Some(tab) = f.editor() else {
        return area;
    };
    let readonly = tab.readonly || !s.workspace.writable;
    let save = if tab.saving() {
        "Saving…"
    } else if tab.truncated {
        "Truncated"
    } else if readonly {
        "Read only"
    } else if tab.dirty() {
        "Save"
    } else {
        "Saved"
    };
    let bar = row()
        .key("file-actions")
        .w_full()
        .px(10.)
        .h(43.)
        .gap(4.)
        .center_y()
        .child(
            label(&tab.path, 12., 480., t.muted)
                .help(tab.path.clone())
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .child(
            t.button("toggle-wrap", "Wrap")
                .fill(if f.wrap { t.tint } else { Color::TRANSPARENT })
                .on_press(|s: &mut State| s.files.wrap = !s.files.wrap),
        )
        .child(
            t.tool(
                "comment-file",
                if cfg!(target_os = "macos") {
                    "Quote lines (Cmd+Shift+I)"
                } else {
                    "Quote lines (Ctrl+Shift+I)"
                },
                &ic::PLUS,
            )
            .disabled(!s.can_attach() || s.sending() || s.references.busy())
            .on_press(State::comment_file),
        )
        .child(
            t.tool("open-file-in", "Open file in editor", &super::editors::OPEN)
                .disabled(tab.saving())
                .on_press(|s: &mut State| s.show_editors(true)),
        )
        .child(
            t.button("reload-file", "Reload")
                .disabled(tab.saving())
                .on_press(State::reload_file),
        )
        .child(
            t.tool("copy-file", "Save a copy", &ic::COPY)
                .disabled(tab.saving() || tab.truncated || !s.workspace.writable)
                .on_press(|s: &mut State, tx: &mut Tx| s.show_files(Mode::SaveAs, tx)),
        )
        .child(
            if !tab.saving() && tab.dirty() && !readonly && !f.loading() {
                t.primary("save-file", save)
                    .on_press(|s: &mut State| s.save_file(None))
            } else {
                t.button("save-file", save).disabled(true)
            },
        )
        .child(
            t.tool("close-file", "Close file", &ic::CLOSE)
                .disabled(tab.saving())
                .on_press(State::close_file),
        );
    let mut area = area.child(bar);
    available -= 43.;
    if let Some(message) = &tab.error {
        area = area.child(warning(t, message));
        available -= 44.;
    }
    if tab.confirm_close || tab.confirm_reload {
        let reload = tab.confirm_reload;
        let accept = if reload {
            t.primary("reload-discard", "Reload")
                .on_press(State::discard_and_reload)
        } else {
            t.primary("close-discard", "Discard")
                .on_press(State::discard_file)
        };
        area = area.child(
            row()
                .h(43.)
                .w_full()
                .px(10.)
                .gap(6.)
                .center_y()
                .child(
                    label("Discard unsaved changes?", 13., 500., t.warning)
                        .grow(1.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    t.button("cancel-discard", "Cancel")
                        .on_press(|s: &mut State| {
                            if let Some(f) = s.files.editor_mut() {
                                f.confirm_close = false;
                                f.confirm_reload = false;
                            }
                        }),
                )
                .child(accept),
        );
        available -= 43.;
    }
    let id = tab.id.clone();
    area.child(
        CodeEditor::new(&tab.code)
            .key("file-editor")
            .label(tab.path.clone())
            .language(lang_for_path(&tab.path).unwrap_or_default())
            .height(available.max(90.))
            .wrap_anywhere(f.wrap)
            .read_only(readonly)
            .reveal_caret_on_focus(true)
            .on_edit_opt(move |s: &mut State| {
                s.files
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id)
                    .map(|t| &mut t.code)
            })
            .on_change(|s: &mut State, _| {
                if let Some(tab) = s.files.editor_mut() {
                    tab.confirm_close = false;
                    tab.confirm_reload = false;
                }
            })
            .on_key(|s: &mut State, k, tx| {
                (k.is_command('s')
                    || k.is_command('w')
                    || k.is_command('p')
                    || (k.mods.shift && (k.is_command('f') || k.is_command('i'))))
                    && crate::shortcuts(s, k, tx)
            })
            .build(&Kit::neutral(t.dark)),
    )
}

fn warning(t: Theme, message: &str) -> El {
    row()
        .w_full()
        .px(12.)
        .h(44.)
        .gap(7.)
        .center_y()
        .child(icon(&ic::WARNING, 15.).color(t.warning))
        .child(
            label(message, 12.5, 470., t.warning)
                .wrap()
                .max_lines(2)
                .shrink(),
        )
}

pub(super) fn view(s: &State, t: Theme, height: f32) -> El {
    let f = &s.files;
    let mut area = col()
        .key("file-panel")
        .fill(t.side)
        .child(toolbar(s, t))
        .child(t.separator());
    let mut available = height - 54.;
    if f.tabs.iter().any(|tab| tab.cwd == f.cwd) {
        area = area.child(tabs(s, t)).child(t.separator());
        available -= 40.;
    }
    if let Some(message) = &f.error {
        area = area.child(warning(t, message));
        available -= 44.;
    }
    match f.mode {
        Mode::Edit => editor(s, t, area, available),
        Mode::Browse => area.child(directory(s, t)).child(results(s, t)),
        Mode::New | Mode::SaveAs => area.child(search(s, t)),
        Mode::Search | Mode::Find => area.child(search(s, t)).child(results(s, t)),
    }
}
