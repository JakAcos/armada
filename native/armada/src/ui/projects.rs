use super::*;
use crate::projects::Page;

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn entry(t: Theme, key: impl rune::IntoMemoKey, label: impl Into<String>, page: Page) -> El {
    panels::line(t, key, label, false)
        .on_press(move |s: &mut State, tx: &mut Tx| s.project_page(page.clone(), tx))
}

fn field(s: &State, t: Theme, name: &str) -> El {
    text_input(&s.projects_form.field, TextStyle::new(14., 450.))
        .key("project-field")
        .label(name.to_owned())
        .single_line()
        .w_full()
        .h(40.)
        .radius(8.)
        .px(10.)
        .fill(t.bg)
        .color(t.ink)
        .border(1., t.line)
        .placeholder(name.to_owned(), t.muted)
        .on_edit(|s: &mut State| &mut s.projects_form.field)
        .on_submit(State::submit_workspace)
}

pub(super) fn create(s: &State, t: Theme) -> El {
    if !s.project_destination(&Page::Create) {
        return el();
    }
    t.button("new-project", "Create a new project")
        .on_press(State::new_project)
}

fn choices(s: &State, t: Theme, mut list: El) -> El {
    let query = s.projects_form.field.text.to_lowercase();
    if query.trim().is_empty() {
        for page in [Page::Promote, Page::Scratch, Page::Directory, Page::Repair] {
            if s.project_destination(&page) {
                let title = page.title();
                list = list.child(entry(t, title, title, page));
            }
        }
    }
    if !s.workspace.relocate || !s.thread().is_some_and(|thread| thread.change_project) {
        return list;
    }
    list = list
        .child(t.separator())
        .child(hint(t, "Move thread to project"))
        .child(field(s, t, "Search projects"));
    let mut any = false;
    for project in s.workspace.projects.iter().filter(|p| {
        !p.archived
            && !p.scratch
            && (p.id != s.target.project
                || s.thread()
                    .is_some_and(|thread| thread.worktree_path.is_some()))
            && (query.is_empty()
                || p.title.to_lowercase().contains(&query)
                || p.workspace_root.to_lowercase().contains(&query))
    }) {
        any = true;
        let page = Page::Project {
            id: project.id.clone(),
            root: project.workspace_root.clone(),
        };
        list = list.child(
            entry(
                t,
                format!("change-project-{}", project.id),
                &project.title,
                page,
            )
            .help(&project.workspace_root),
        );
    }
    if !any {
        list = list.child(hint(t, "No matching projects here."));
    }
    list
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let f = &s.projects_form;
    if f.pending.is_some() {
        return list.child(hint(t, "Waiting for the server…"));
    }
    list = list.gap(8.);
    if let Some(error) = &f.error {
        list = list.child(label(error, 13., 500., t.error).w_full().wrap());
    }
    let (commit, disabled) = match &f.page {
        Page::Choose => return choices(s, t, list),
        Page::Create => {
            list = list
                .child(hint(
                    t,
                    format!(
                        "Create a Git repository with a README and an icon on {}.",
                        s.environment_name()
                    ),
                ))
                .child(field(s, t, "Project name"));
            let long = f.field.text.trim().encode_utf16().count() > 200;
            if long {
                list = list.child(hint(t, "Use a shorter name."));
            }
            ("Create project", long || f.field.text.trim().is_empty())
        }
        Page::Project { id, root } => {
            let Some(project) = s.workspace.projects.iter().find(|p| &p.id == id) else {
                return list;
            };
            let message = "The conversation will continue in this project. Files stay in their current folder.";
            list = list
                .child(label(&project.title, 14., 580., t.ink).w_full().wrap())
                .child(hint(t, root))
                .child(hint(t, message));
            ("Move thread", false)
        }
        Page::Scratch => {
            let message = "Continue this conversation in a new, empty folder. Existing files stay in the current project.";
            list = list.child(hint(t, message));
            ("Continue without a project", false)
        }
        Page::Promote => {
            let message = "The current folder and its conversations will become a project. Files stay where they are.";
            list = list
                .child(hint(t, message))
                .child(hint(t, s.workspace_cwd().unwrap_or_default()));
            ("Create project", false)
        }
        Page::Directory | Page::Repair => {
            let message = if f.page == Page::Repair {
                "If the project folder moved, select its new location. This affects all threads that use the project folder."
            } else {
                "Choose a folder for this thread. Its files and project membership will stay where they are."
            };
            list = list
                .child(hint(t, message))
                .child(hint(
                    t,
                    format!("Current folder · {}", s.workspace_cwd().unwrap_or_default()),
                ))
                .child(field(s, t, "New folder path"));
            if s.local() {
                list = list.child(
                    t.button("pick-thread-folder", "Browse folders")
                        .on_press(|s: &mut State, tx: &mut Tx| s.choose_working_folder(tx)),
                );
            }
            ("Change folder", f.field.text.trim().is_empty())
        }
    };
    if f.page != Page::Create && s.terminal_tabs().next().is_some() {
        list = list.child(hint(
            t,
            "Existing terminals keep their current working directories.",
        ));
    }
    list.child(
        row()
            .w_full()
            .gap(9.)
            .center_y()
            .child(if f.page == Page::Create {
                t.button("project-cancel", "Cancel")
                    .on_press(State::close_panel)
            } else {
                t.button("project-back", "Back")
                    .on_press(State::change_workspace)
            })
            .child(spacer())
            .child(
                t.primary("apply-project", commit)
                    .disabled(disabled)
                    .on_press(State::submit_workspace),
            ),
    )
}
