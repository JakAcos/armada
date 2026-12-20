use super::*;
use crate::mcp_servers::{Editor, Mode, Server};
use rune::TextEdit;

fn hint(t: Theme, body: impl Into<String>) -> El {
    label(body, 13., 450., t.muted).w_full().wrap()
}

fn error_line(t: Theme, error: &str) -> El {
    label(error, 13., 500., t.error)
        .key("mcp-error")
        .w_full()
        .wrap()
}

pub(super) fn title(s: &State) -> &'static str {
    match s.mcp_servers.editor.as_ref().map(|e| &e.mode) {
        Some(Mode::Add) => "Add an MCP server",
        Some(Mode::Edit(_)) => "Edit MCP server",
        Some(Mode::Import(_)) => "Add to Armada",
        None => "MCP servers",
    }
}

fn server_row(s: &State, t: Theme, server: &Server) -> El {
    let mcp = &s.mcp_servers;
    let busy = mcp.pending.is_some() || !s.live;
    let editable = mcp.writable() && server.locked.is_none();
    let mut text = col()
        .grow(1.)
        .shrink()
        .gap(2.)
        .child(label(&server.name, 14., 520., t.ink).truncate())
        .child(
            label(&server.summary, 12., 450., t.muted)
                .truncate()
                .help(&server.summary),
        );
    if let Some(note) = server.locked.as_ref().or(server.status.as_ref()) {
        text = text.child(label(note, 12., 450., t.muted).wrap().w_full());
    }
    let mut line = row()
        .key(format!("mcp-server-{}", server.name))
        .w_full()
        .center_y()
        .gap(8.)
        .px(8.)
        .py(6.)
        .opacity(if server.enabled { 1. } else { 0.7 })
        .child(text);
    let name = server.name.clone();
    let state = if server.enabled { "On" } else { "Off" };
    let toggle = if server.enabled {
        t.primary(format!("mcp-toggle-{}", server.name), state)
    } else {
        t.button(format!("mcp-toggle-{}", server.name), state)
            .border(1., t.line)
            .h(32.)
    };
    line = line.child(
        toggle
            .w(58.)
            .label(format!("{} · {state}", server.name))
            .disabled(busy || !editable)
            .opacity(if editable { 1. } else { 0.65 })
            .on_press(move |s: &mut State| s.toggle_mcp_server(&name)),
    );
    if editable {
        let name = server.name.clone();
        line = line.child(
            t.tool(
                format!("mcp-edit-{}", server.name),
                "Edit server",
                &SETTINGS,
            )
            .disabled(busy)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                s.edit_mcp_server(Mode::Edit(name.clone()), tx)
            }),
        );
    }
    line
}

fn agents(s: &State, t: Theme, mut list: El) -> El {
    let mcp = &s.mcp_servers;
    let Some(found) = mcp.view.as_ref().and_then(|v| v.agents.as_ref()) else {
        return list;
    };
    list = list
        .child(t.separator())
        .child(label("Found in your agents", 12., 560., t.muted).padding(8.))
        .child(
            hint(
                t,
                "Servers from your agents' own configs. Adding one copies it to Armada without changing their files.",
            )
            .px(8.),
        );
    if let Some(error) = &found.error {
        return list.child(error_line(t, error).padding(8.));
    }
    let Some(rows) = &found.rows else {
        return list.child(hint(t, "Reading your agents' configs…").padding(8.));
    };
    if rows.is_empty() {
        return list.child(hint(t, "None of your agents configure an MCP server.").padding(8.));
    }
    let can_add = mcp.writable() && mcp.view.as_ref().is_some_and(|v| v.add_locked.is_none());
    for agent in rows {
        let status = match agent.state.as_str() {
            "added" => Some("Added"),
            "unsupported" => Some("Uses SSE, which Armada doesn't support"),
            "off" => Some("Turned off for agents in Armada"),
            _ => None,
        };
        let mut line = row()
            .key(format!("mcp-agent-{}", agent.name))
            .w_full()
            .center_y()
            .gap(8.)
            .px(8.)
            .py(6.)
            .opacity(if status.is_some() { 0.7 } else { 1. })
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .gap(2.)
                    .child(label(&agent.name, 14., 520., t.ink).truncate())
                    .child(
                        label(&agent.from, 12., 450., t.muted)
                            .truncate()
                            .help(&agent.detail),
                    ),
            );
        line = match status {
            Some(status) => line.child(label(status, 12., 480., t.muted).shrink().truncate()),
            None if can_add => {
                let name = agent.name.clone();
                line.child(
                    t.button(format!("mcp-import-{}", agent.name), "Add")
                        .label(format!("Add {} to Armada", agent.name))
                        .disabled(mcp.pending.is_some() || !s.live)
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            s.edit_mcp_server(Mode::Import(name.clone()), tx)
                        }),
                )
            }
            None => line,
        };
        list = list.child(line);
    }
    list
}

fn list(s: &State, t: Theme, mut list: El) -> El {
    let mcp = &s.mcp_servers;
    let Some(view) = &mcp.view else {
        return list.child(hint(t, "Loading MCP servers…").padding(8.));
    };
    list = list.child(
        hint(
            t,
            format!(
                "{} · Every agent in this environment gets these.",
                s.environment_name()
            ),
        )
        .px(8.),
    );
    if let Some(reason) = &view.reason {
        list = list.child(hint(t, reason).key("mcp-reason").px(8.));
    }
    if let Some(error) = &mcp.error {
        list = list.child(error_line(t, error).padding(8.));
    }
    if view.servers.is_empty() {
        list = list.child(hint(t, "No MCP servers yet.").key("mcp-empty").padding(8.));
    }
    for server in &view.servers {
        list = list.child(server_row(s, t, server));
    }
    if view.writable {
        list = list.child(t.separator());
        list = match &view.add_locked {
            Some(locked) => list.child(hint(t, locked).padding(8.)),
            None => list.child(
                panels::line(t, "mcp-add", "Add server", false)
                    .disabled(mcp.pending.is_some() || !s.live)
                    .on_press(|s: &mut State, tx: &mut Tx| s.edit_mcp_server(Mode::Add, tx)),
            ),
        };
    }
    agents(s, t, list)
}

fn field(t: Theme, value: &TextEdit, key: impl rune::IntoMemoKey, name: &str) -> El {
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
}

fn variable(t: Theme, editor: &Editor, index: usize, saving: bool) -> El {
    let entry = &editor.variables[index];
    let secret = entry.value.is_secure();
    let value_name = if editor.http {
        "Header value"
    } else {
        "Variable value"
    };
    let placeholder = if entry.keeps_saved() {
        "Saved. Type to replace it."
    } else {
        "Value"
    };
    let mut value = text_input(&entry.value, TextStyle::new(13.5, 450.))
        .key(format!("mcp-variable-value-{index}"))
        .single_line()
        .label(value_name)
        .placeholder(placeholder, t.muted)
        .color(t.ink)
        .fill(t.bg)
        .border(1., t.line)
        .h(36.)
        .py(9.)
        .px(10.)
        .radius(7.)
        .grow(1.)
        .shrink()
        .disabled(saving)
        .on_edit_opt(move |s: &mut State| {
            Some(
                &mut s
                    .mcp_servers
                    .editor
                    .as_mut()?
                    .variables
                    .get_mut(index)?
                    .value,
            )
        });
    if !secret {
        value = value.help("Saved in settings as plain text");
    }
    let mut line = row()
        .key(format!("mcp-variable-{index}"))
        .w_full()
        .center_y()
        .gap(5.)
        .child(
            text_input(&entry.name, TextStyle::new(13.5, 450.))
                .key(format!("mcp-variable-name-{index}"))
                .single_line()
                .label(if editor.http {
                    "Header name"
                } else {
                    "Variable name"
                })
                .placeholder(
                    if editor.http {
                        "Authorization"
                    } else {
                        "API_KEY"
                    },
                    t.muted,
                )
                .color(t.ink)
                .fill(t.bg)
                .border(1., t.line)
                .h(36.)
                .w(150.)
                .py(9.)
                .px(10.)
                .radius(7.)
                .disabled(saving)
                .on_edit_opt(move |s: &mut State| {
                    Some(
                        &mut s
                            .mcp_servers
                            .editor
                            .as_mut()?
                            .variables
                            .get_mut(index)?
                            .name,
                    )
                }),
        )
        .child(value);
    if secret {
        line = line.child(
            t.button(
                format!("mcp-variable-reveal-{index}"),
                if entry.value.is_revealed() {
                    "Hide"
                } else {
                    "Show"
                },
            )
            .disabled(saving)
            .on_press(move |s: &mut State| {
                if let Some(v) = s
                    .mcp_servers
                    .editor
                    .as_mut()
                    .and_then(|e| e.variables.get_mut(index))
                {
                    v.value.set_revealed(!v.value.is_revealed());
                }
            }),
        );
    }
    line.child(
        t.button(
            format!("mcp-variable-secret-{index}"),
            if secret { "Secret" } else { "Plain" },
        )
        .help(if secret {
            "Kept in the server's secret store. Press to save it as plain text."
        } else {
            "Saved in settings as plain text. Press to keep it secret."
        })
        .fill(if secret { t.tint } else { Color::TRANSPARENT })
        .disabled(saving || entry.keeps_saved())
        .on_press(move |s: &mut State| {
            if let Some(v) = s
                .mcp_servers
                .editor
                .as_mut()
                .and_then(|e| e.variables.get_mut(index))
            {
                let secret = !v.value.is_secure();
                v.value.set_secure(secret);
                v.value.set_revealed(false);
            }
        }),
    )
    .child(
        t.tool(
            format!("mcp-variable-remove-{index}"),
            if editor.http {
                "Remove header"
            } else {
                "Remove variable"
            },
            &ic::CLOSE,
        )
        .disabled(saving)
        .on_press(move |s: &mut State| {
            if let Some(e) = &mut s.mcp_servers.editor
                && index < e.variables.len()
            {
                e.variables.remove(index);
            }
        }),
    )
}

fn editor(s: &State, t: Theme, editor: &Editor, mut list: El) -> El {
    let saving = s.mcp_servers.pending.is_some();
    let description = match &editor.mode {
        Mode::Import(_) => {
            "Every agent gets it from Armada. The agent's own config stays as it is."
        }
        _ => "Every agent in this environment gets it.",
    };
    list = list
        .gap(8.)
        .child(hint(t, description).key("mcp-description"));
    let name = field(t, &editor.name, "mcp-name", "Name")
        .h(38.)
        .single_line()
        .disabled(saving || matches!(editor.mode, Mode::Edit(_)))
        .on_edit_opt(|s: &mut State| s.mcp_servers.editor.as_mut().map(|e| &mut e.name))
        .on_submit(|s: &mut State, _: &mut Tx| s.save_mcp_server());
    list = list.child(name);
    if editor.mode == Mode::Add {
        let mut kinds = row().key("mcp-kinds").gap(4.).center_y();
        for (http, title) in [(false, "Command"), (true, "URL")] {
            kinds = kinds.child(
                t.button(format!("mcp-kind-{title}"), title)
                    .fill(if editor.http == http {
                        t.tint
                    } else {
                        Color::TRANSPARENT
                    })
                    .disabled(saving)
                    .on_press(move |s: &mut State| {
                        if let Some(e) = &mut s.mcp_servers.editor {
                            e.http = http;
                        }
                    }),
            );
        }
        list = list.child(kinds);
    }
    if editor.http {
        list = list.child(
            field(t, &editor.url, "mcp-url", "URL")
                .h(38.)
                .single_line()
                .placeholder("https://", t.muted)
                .disabled(saving)
                .on_edit_opt(|s: &mut State| s.mcp_servers.editor.as_mut().map(|e| &mut e.url))
                .on_submit(|s: &mut State, _: &mut Tx| s.save_mcp_server()),
        );
    } else {
        list = list
            .child(
                field(t, &editor.command, "mcp-command", "Command")
                    .h(38.)
                    .single_line()
                    .placeholder("npx", t.muted)
                    .disabled(saving)
                    .on_edit_opt(|s: &mut State| {
                        s.mcp_servers.editor.as_mut().map(|e| &mut e.command)
                    }),
            )
            .child(
                field(t, &editor.args, "mcp-args", "Arguments, one per line")
                    .h(84.)
                    .wrap()
                    .return_inserts_newline(true)
                    .disabled(saving)
                    .on_edit_opt(|s: &mut State| {
                        s.mcp_servers.editor.as_mut().map(|e| &mut e.args)
                    }),
            );
    }
    list = list.child(
        label(
            if editor.http {
                "Headers"
            } else {
                "Environment variables"
            },
            13.,
            520.,
            t.ink,
        )
        .key("mcp-variables")
        .pt(4.),
    );
    for index in 0..editor.variables.len() {
        list = list.child(variable(t, editor, index, saving));
    }
    list = list.child(
        panels::line(
            t,
            "mcp-add-variable",
            if editor.http {
                "Add header"
            } else {
                "Add variable"
            },
            false,
        )
        .disabled(saving)
        .on_press(|s: &mut State, tx: &mut Tx| s.add_mcp_variable(tx)),
    );
    if !editor.dropped.is_empty() {
        let dropped = editor.dropped.join(", ");
        list = list.child(
            hint(t, format!("Armada doesn't keep these settings: {dropped}.")).key("mcp-dropped"),
        );
    }
    if let Some(error) = &s.mcp_servers.error {
        list = list.child(error_line(t, error));
    }
    let mut buttons = row().key("mcp-buttons").w_full().pt(4.).gap(6.).center_y();
    if matches!(editor.mode, Mode::Edit(_)) {
        buttons = buttons.child(
            t.button(
                "mcp-remove",
                if editor.removing {
                    "Confirm remove"
                } else {
                    "Remove"
                },
            )
            .disabled(saving)
            .on_press(|s: &mut State| s.remove_mcp_server()),
        );
    }
    let primary = match (&editor.mode, saving) {
        (_, true) => "Saving…",
        (Mode::Edit(_), false) => "Save",
        _ => "Add server",
    };
    list.child(
        buttons
            .child(spacer())
            .child(
                t.button("mcp-cancel", "Cancel")
                    .disabled(saving)
                    .on_press(|s: &mut State| {
                        s.mcp_servers.editor = None;
                        s.mcp_servers.error = None;
                    }),
            )
            .child(
                t.primary("mcp-save", primary)
                    .disabled(saving || !s.live)
                    .on_press(|s: &mut State| s.save_mcp_server()),
            ),
    )
}

pub(super) fn view(s: &State, t: Theme, body: El) -> El {
    match &s.mcp_servers.editor {
        Some(e) => editor(s, t, e, body),
        None => list(s, t, body),
    }
}
