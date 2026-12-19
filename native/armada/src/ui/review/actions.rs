use super::*;
use crate::review::Confirmation;

pub(super) fn bar(s: &State, t: Theme) -> El {
    let r = &s.review;
    let Some(status) = r.status.as_ref() else {
        return el();
    };
    if !status.can_write {
        return info(
            "git-read-only",
            "This session has read-only source control access.",
            t.muted,
        );
    }
    let mut bar = row()
        .key("git-toolbar")
        .w_full()
        .h(54.)
        .px(12.)
        .gap(5.)
        .center_y();
    if status.has_upstream {
        bar = bar.child(
            t.button("git-pull", "Pull")
                .disabled(r.busy())
                .on_press(|s: &mut State, tx: &mut Tx| s.confirm_review(Action::Pull, tx)),
        );
    }
    bar = bar.child(spacer());
    for item in &status.actions {
        let action = match item.action.as_str() {
            "commit" if r.page == Page::Changes => Action::Commit,
            "push" => Action::Push,
            "create_pr" => Action::Pr,
            _ => continue,
        };
        let commit = action == Action::Commit;
        let n = r.selected_paths().len();
        let name = if commit {
            format!("{} ({n})", item.label)
        } else {
            item.label.clone()
        };
        bar = bar.child(
            t.primary(format!("git-{}", item.action), name)
                .disabled(r.busy() || (commit && (r.truncated || r.loading() || n == 0)))
                .on_press(move |s: &mut State, tx: &mut Tx| s.confirm_review(action.clone(), tx)),
        );
    }
    bar
}

pub(super) fn confirm(s: &State, t: Theme, confirm: &Confirmation) -> El {
    let r = &s.review;
    let branch = confirm.branch.as_deref().unwrap_or("Detached HEAD");
    let title = confirm.action.label();
    let detail = match &confirm.action {
        Action::Switch(name) => format!("Switch from {branch} to {name} in this checkout?"),
        Action::Create(name) => format!("Create {name} from {branch} and switch to it?"),
        Action::Commit => format!("Commit {} on {branch}", file_count(confirm.paths.len())),
        Action::Init => "Initialize a repository in this workspace?".into(),
        Action::Push => format!("Push the local commits on {branch} to its remote?"),
        Action::Pull => format!("Pull remote changes into {branch}?"),
        Action::Pr => format!("Push {branch} and open a pull request?"),
        Action::Refresh => String::new(),
    };
    let mut view = col()
        .key("confirm-git")
        .w_full()
        .h(0.)
        .min_h(0.)
        .grow(1.)
        .padding(15.)
        .gap(12.)
        .child(label(title, 16., 620., t.ink))
        .child(label(detail, 13.5, 460., t.ink).wrap().w_full());
    if confirm.default_warning {
        view = view.child(
            label(
                "This is the default branch. Continuing can affect everyone using it.",
                13.,
                500.,
                t.warning,
            )
            .wrap()
            .w_full(),
        );
    }
    if matches!(
        confirm.action,
        Action::Create(_) | Action::Switch(_) | Action::Pull
    ) && s
        .files
        .tabs
        .iter()
        .any(|tab| tab.cwd == r.cwd && tab.dirty())
    {
        view = view.child(
            label(
                "Unsaved editor tabs will keep their current contents. Check them against the new checkout before saving.",
                13.,
                480.,
                t.warning,
            )
            .wrap()
            .w_full(),
        );
    }
    let commit = confirm.action == Action::Commit;
    if commit {
        view = view.child(
            text_input(&r.message, TextStyle::new(14., 450.).lh(21.))
                .key("commit-message")
                .label("Commit message")
                .w_full()
                .h(88.)
                .padding(10.)
                .radius(7.)
                .border(1., t.line)
                .fill(t.bg)
                .color(t.ink)
                .wrap()
                .placeholder("Describe the change", t.muted)
                .on_edit(|s: &mut State| &mut s.review.message),
        );
    }
    view = view.child(
        row()
            .w_full()
            .gap(8.)
            .child(spacer())
            .child(
                t.button("cancel-action", "Cancel")
                    .on_press(|s: &mut State| {
                        s.review.confirmation = None;
                        s.read_review();
                    }),
            )
            .child(
                t.primary("run-action", title)
                    .disabled(
                        r.busy() || !r.writable() || (commit && r.message.text.trim().is_empty()),
                    )
                    .on_press(State::submit_review),
            ),
    );
    if commit {
        let mut list = scroll("selected-files").min_h(0.).h(0.).gap(7.);
        for path in &confirm.paths {
            list = list.child(label(path, 13., 470., t.muted).w_full().truncate());
        }
        view = view.child(t.separator()).child(list);
    }
    view
}
