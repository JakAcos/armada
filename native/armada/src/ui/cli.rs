use super::*;
use crate::cli::Action;

fn note(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 460., t.muted).w_full().wrap()
}

fn path(t: Theme, key: &'static str, location: &str) -> El {
    let copy = location.to_owned();
    row()
        .w_full()
        .center_y()
        .gap(8.)
        .padding(8.)
        .fill(t.side)
        .radius(8.)
        .child(
            label(location, 12.5, 480., t.ink)
                .grow(1.)
                .shrink()
                .wrap()
                .selectable(true),
        )
        .child(
            t.tool(key, "Copy path", &ic::COPY)
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copy.clone())),
        )
}

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let cli = &s.cli;
    if let Some(error) = &cli.error {
        list = list.child(label(error, 13., 500., t.error).wrap().w_full());
    }
    if cli.busy() {
        return list.child(note(
            t,
            if cli.saving() {
                "Updating the t3 command…"
            } else {
                "Checking this computer…"
            },
        ));
    }
    let refresh = t
        .button("refresh-cli", "Check again")
        .on_press(State::show_cli);
    let Some(info) = &cli.info else {
        return list.child(refresh);
    };
    if let Some(launcher) = &info.launcher_path {
        list = list
            .child(label("Bundled launcher", 14., 580., t.ink))
            .child(note(
                t,
                "Run this file directly to use the t3 CLI included with Armada.",
            ))
            .child(path(t, "copy-launcher", launcher));
    }
    if !info.supported {
        return list
            .child(note(
                t,
                "Install the packaged app to manage the t3 command.",
            ))
            .child(refresh);
    }
    if let Some(distro) = &info.wsl_distro {
        list = list.child(note(t, format!("This command runs inside {distro}.")));
    }
    list = list
        .child(t.separator())
        .child(label("Terminal command", 14., 580., t.ink));
    if let Some(other) = &info.shadowed_by {
        list = list.child(note(t,"Another t3 command runs first. You can keep using it or remove it before installing Armada’s command."))
            .child(path(t,"copy-other-cli",other));
    } else if info.on_path {
        list = list.child(note(t, "Run t3 in a new terminal to use Armada’s CLI."));
    }
    if let Some(installed) = &info.installed_path {
        list = list.child(path(t, "copy-installed-cli", installed));
        if let Some(setup) = &info.path_setup {
            if setup.added {
                list = list.child(note(
                    t,
                    format!(
                        "PATH updated in {}. Open a new terminal to load it.",
                        setup.file
                    ),
                ));
            } else {
                list = list
                    .child(note(
                        t,
                        format!(
                            "Add the command’s folder to PATH by appending a line to {}.",
                            setup.file
                        ),
                    ))
                    .child(
                        t.primary("add-cli-path", "Add to PATH")
                            .on_press(|s: &mut State| s.cli_action(Action::AddToPath)),
                    );
            }
        } else if !info.on_path && info.shadowed_by.is_none() {
            list = list.child(note(
                t,
                "Add the containing folder to PATH in your shell to run t3 by name.",
            ));
        }
        list = list.child(
            t.button("remove-cli", "Remove terminal command")
                .on_press(|s: &mut State| s.cli_action(Action::Uninstall)),
        );
    } else if info.shadowed_by.is_none() && !info.on_path {
        list = list
            .child(note(
                t,
                if cfg!(windows) {
                    "Add the launcher's folder to your user PATH."
                } else {
                    "Link t3 into your personal bin folder. Existing commands are left in place."
                },
            ))
            .child(
                t.primary("install-cli", "Install t3 command")
                    .on_press(|s: &mut State| s.cli_action(Action::Install)),
            );
    }
    list.child(refresh)
}
