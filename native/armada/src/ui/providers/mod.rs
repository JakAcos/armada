mod form;
mod setup;

use super::*;
use crate::providers::{Confirmation, Edit, Page, Settings, protocol::*};
use serde_json::Value;

fn hint(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 450., t.muted).w_full().wrap().px(6.)
}
fn heading(t: Theme, text: impl Into<String>) -> El {
    label(text, 13., 620., t.ink).w_full().pt(7.).px(6.)
}
fn item(t: Theme, key: impl rune::IntoMemoKey, title: impl Into<String>, detail: &str) -> El {
    let title = title.into();
    row()
        .key(key)
        .role("button")
        .focusable(true)
        .label(title.clone())
        .w_full()
        .h(36.)
        .px(8.)
        .radius(7.)
        .center_y()
        .gap(10.)
        .hover_fill(t.hover)
        .child(label(title, 13.5, 500., t.ink).grow(1.).shrink().truncate())
        .child(label(detail, 12.5, 460., t.muted).max_w(230.).truncate())
        .child(icon(&ic::CHEVRON_RIGHT, 14.).color(t.muted))
}
fn link(t: Theme, key: &'static str, title: &str, detail: &str, page: Page) -> El {
    item(t, key, title, detail).on_press(move |s: &mut State| s.provider_page(page.clone()))
}
fn run(p: &Settings, t: Theme, key: impl rune::IntoMemoKey, title: &str, request: Value) -> El {
    t.button(key, title)
        .disabled(p.pending.is_some())
        .on_press(move |s: &mut State| s.provider_run(request.clone()))
}
fn confirm(
    t: Theme,
    key: impl rune::IntoMemoKey,
    title: &str,
    detail: impl Into<String>,
    request: Value,
) -> El {
    let title = title.to_owned();
    let detail = detail.into();
    t.button(key, &title).on_press(move |s: &mut State| {
        if s.provider_settings.pending.is_none() {
            s.provider_settings.confirmation = Some(Confirmation {
                title: title.clone(),
                detail: detail.clone(),
                request: request.clone(),
            });
        }
    })
}
fn choice(t: Theme, key: impl rune::IntoMemoKey, title: &str, selected: bool) -> El {
    let button = t.button(key, title);
    if selected {
        button.fill(t.tint).border(1., t.accent)
    } else {
        button.border(1., t.line)
    }
}
fn models(count: usize) -> String {
    if count == 1 {
        "1 model".into()
    } else {
        format!("{count} models")
    }
}
fn providers(s: &State, t: Theme, data: &Snapshot, mut list: El) -> El {
    let p = &s.provider_settings;
    let mut header = row()
        .key("provider-header")
        .w_full()
        .gap(6.)
        .center_y()
        .child(
            label(
                if s.local() {
                    "This computer"
                } else {
                    "Remote environment"
                },
                13.,
                550.,
                t.muted,
            )
            .pl(6.),
        )
        .child(spacer());
    if data.refresh {
        header = header.child(run(
            p,
            t,
            "refresh-all",
            "Refresh",
            json!({"type":"refresh"}),
        ));
    }
    if data.writable && !data.drivers.is_empty() {
        header = header.child(
            t.primary("provider-add-btn", "Add provider")
                .on_press(|s: &mut State| s.provider_page(Page::Add)),
        );
    }
    list = list
        .child(header)
        .child(t.separator().key("provider-divider"));
    if !data.writable {
        list = list.child(
            hint(t, "This connection can view provider status only.").key("provider-denied"),
        );
    }
    for entry in &data.entries {
        let id = entry.id.clone();
        let mut caption = Vec::new();
        if !entry.is_default || entry.name != entry.driver_name {
            caption.push(entry.driver_name.clone());
        }
        if let Some(v) = &entry.version {
            caption.push(format!("v{v}"));
        }
        if entry.enabled && entry.model_count > 0 {
            caption.push(models(entry.model_count));
        }
        let mut name = col()
            .grow(1.)
            .shrink()
            .gap(2.)
            .child(label(&entry.name, 14., 570., t.ink).w_full().truncate());
        if !caption.is_empty() {
            name = name.child(
                label(caption.join("  ·  "), 12., 440., t.muted)
                    .key("caption")
                    .w_full()
                    .truncate(),
            );
        }
        list = list.child(
            row()
                .key(format!("instance-{id}"))
                .role("button")
                .label(&entry.name)
                .w_full()
                .h(42.)
                .gap(10.)
                .px(10.)
                .radius(9.)
                .center_y()
                .hover_fill(t.hover)
                .focusable(true)
                .child(dot(if !entry.enabled {
                    t.muted
                } else if entry.status == "ready" {
                    t.ok
                } else {
                    t.warning
                }))
                .child(name)
                .child(label(entry.status(), 12.5, 480., t.muted))
                .child(icon(&ic::CHEVRON_RIGHT, 15.).color(t.muted))
                .on_press(move |s: &mut State| {
                    s.provider_settings.selected = Some(id.clone());
                    s.provider_page(Page::Detail);
                }),
        );
    }
    list
}

fn detail(s: &State, t: Theme, data: &Snapshot, e: &Entry, mut list: El) -> El {
    let p = &s.provider_settings;
    let writable = e.editable && data.writable;
    let mut bar = row()
        .key("provider-bar")
        .w_full()
        .center_y()
        .gap(7.)
        .px(6.)
        .child(
            label(&e.name, 16., 620., t.ink)
                .grow(1.)
                .shrink()
                .truncate(),
        )
        .child(label(e.status(), 12.5, 460., t.muted));
    if data.refresh {
        bar = bar.child(run(
            p,
            t,
            "refresh-provider",
            "Refresh",
            json!({"type":"refresh","instanceId":e.id}),
        ));
    }
    if writable && (e.allowed || e.enabled) {
        bar = bar.child(
            t.primary(
                "provider-enabled",
                if e.enabled { "Disable" } else { "Enable" },
            )
            .disabled(p.pending.is_some())
            .on_press(|s: &mut State| {
                if let Some(entry) = s.provider_settings.entry() {
                    s.provider_edit(json!({"type":"enabled","enabled":!entry.enabled}));
                }
            }),
        );
    }
    list = list.child(bar);
    if !e.allowed {
        list = list.child(hint(
            t,
            format!(
                "{} restricts this provider.",
                data.organization.as_deref().unwrap_or("Your organization")
            ),
        ));
    }
    if e.enabled
        && let Some(message) = &e.message
    {
        list = list.child(hint(t, message).key("provider-warning"));
    }
    if let Some(message) = &e.update_message {
        list = list.child(hint(t, message).key("provider-update"));
    }
    let mut info = vec![e.driver_name.clone()];
    if let Some(version) = &e.version {
        info.push(format!("Version {version}"));
    }
    if e.model_count > 0 {
        info.push(models(e.model_count));
    }
    list = list.child(hint(t, info.join("  ·  ")).key("provider-version"));
    if writable && (e.can_install || e.can_update || e.updating) {
        list = list.child(link(
            t,
            "setup-install",
            "Installation",
            e.latest.as_deref().unwrap_or("Manage"),
            Page::Install,
        ));
    }
    if writable && (e.can_auth || e.can_logout) {
        let status = match e.auth.as_deref() {
            Some("authenticated") => "Signed in",
            Some("unauthenticated") => "Sign in",
            _ => "Manage",
        };
        list = list.child(link(
            t,
            "setup-auth",
            "Account",
            e.account.as_deref().unwrap_or(status),
            Page::Auth,
        ));
    }
    if data.project_access
        && e.editable
        && e.allowed
        && let Some(project) = s.project()
    {
        let state = s
            .providers
            .iter()
            .find(|provider| provider.id == e.id)
            .and_then(|provider| provider.overrides.get(&project.id))
            .copied();
        let mut row = row().w_full().gap(5.).px(6.).center_y().child(
            label(format!("In {}", project.title), 13., 500., t.ink)
                .grow(1.)
                .shrink()
                .truncate(),
        );
        for (label, enabled) in [("Inherit", None), ("On", Some(true)), ("Off", Some(false))] {
            let req = json!({"type":"project","instanceId":e.id,"projectId":project.id,"enabled":enabled});
            row = row.child(
                choice(t, format!("project-{label}"), label, state == enabled)
                    .disabled(p.pending.is_some())
                    .on_press(move |s: &mut State| s.provider_run(req.clone())),
            );
        }
        list = list
            .child(t.separator().key("project-rule"))
            .child(row.key("project-provider"));
    }
    if !writable {
        return list;
    }
    list = list
        .child(t.separator())
        .child(heading(t, "Configuration"))
        .child(form::field_link(
            t,
            "display-name",
            "Display name",
            &e.name,
            Edit::Rename,
        ))
        .child(form::field_link(
            t,
            "accent-color",
            "Accent color",
            e.color.as_deref().unwrap_or("Default"),
            Edit::Accent,
        ));
    for field in &e.fields {
        list = list.child(
            form::field_link(
                t,
                format!("config-{}", field.key),
                &field.label,
                if field.locked {
                    "Managed"
                } else {
                    field.summary()
                },
                Edit::Field(field.key.clone()),
            )
            .disabled(field.locked),
        );
    }
    list = list
        .child(link(
            t,
            "provider-env",
            "Environment variables",
            &e.variables.len().to_string(),
            Page::Variables,
        ))
        .child(t.separator())
        .child(heading(t, "Usage access"))
        .child(hint(
            t,
            "Allow the server to read usage files and the sign-in for this provider.",
        ));
    let mut controls = row().gap(8.).px(6.);
    for (title, mode, allowed) in [("Allow", "allowed", true), ("Deny", "denied", false)] {
        controls = controls.child(
            choice(
                t,
                format!("usage-{mode}"),
                title,
                e.usage.as_deref() == Some(mode),
            )
            .disabled(p.pending.is_some())
            .on_press(move |s: &mut State| {
                s.provider_edit(json!({"type":"usage","allowed":allowed}))
            }),
        );
    }
    list = list.child(controls);
    if e.changed
        && let Some(request) = p.edit(json!({"type":"remove"}))
    {
        let (title, detail) = if e.is_default {
            (
                "Reset to defaults",
                format!(
                    "Reset all settings for {}? This may also disable the provider.",
                    e.name
                ),
            )
        } else {
            (
                "Remove provider",
                format!(
                    "Remove {} from this server? Existing conversations keep their history.",
                    e.name
                ),
            )
        };
        list = list
            .child(t.separator().key("reset-divider"))
            .child(confirm(t, "remove-provider", title, detail, request));
    }
    list
}
pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let p = &s.provider_settings;
    if let Some(error) = &p.error {
        list = list.child(
            label(error, 13., 510., t.error)
                .key("provider-error")
                .w_full()
                .wrap()
                .px(6.),
        );
    }
    if let Some(c) = &p.confirmation {
        let request = c.request.clone();
        return list
            .child(heading(t, &c.title))
            .child(hint(t, &c.detail))
            .child(
                row()
                    .w_full()
                    .gap(6.)
                    .child(spacer())
                    .child(
                        t.button("cancel-provider", "Cancel")
                            .on_press(State::provider_back),
                    )
                    .child(
                        t.primary("confirm-provider", &c.title)
                            .disabled(p.pending.is_some())
                            .on_press(move |s: &mut State| s.provider_run(request.clone())),
                    ),
            );
    }
    let Some(data) = &p.data else {
        return list.child(hint(t, "Reading providers…").key("reading-providers"));
    };
    if p.page != Page::List {
        let title = match p.page {
            Page::Create(_) => "Choose driver",
            Page::Edit(Edit::Variable(_)) => "Environment variables",
            Page::Add | Page::Detail => "All providers",
            _ => p.entry().map_or("Provider", |e| e.name.as_str()),
        };
        let mut row = row()
            .key("provider-location")
            .w_full()
            .center_y()
            .gap(8.)
            .child(
                t.chip("provider-back", title, &ic::CHEVRON_LEFT)
                    .on_press(State::provider_back),
            )
            .child(spacer());
        if p.pending.is_some() {
            row = row.child(label("Working…", 12., 450., t.muted).key("provider-busy"));
        }
        list = list.child(row);
    }
    match &p.page {
        Page::List => providers(s, t, data, list),
        Page::Add => {
            list = list.child(heading(t, "Choose a driver"));
            for driver in &data.drivers {
                let id = driver.id.clone();
                list = list.child(item(t, format!("add-{id}"), &driver.label, "").on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        s.provider_page(Page::Create(id.clone()));
                        tx.focus("provider-value", false);
                    },
                ));
            }
            list
        }
        Page::Create(driver) => form::create(
            p,
            t,
            list,
            data.drivers
                .iter()
                .find(|d| d.id == *driver)
                .map_or(driver.as_str(), |d| d.label.as_str()),
        ),
        page => {
            let Some(entry) = p.entry() else {
                return list.child(hint(t, "Reading provider settings…").key("reading-provider"));
            };
            match page {
                Page::Detail => detail(s, t, data, entry, list),
                Page::Edit(edit) => form::edit(p, t, entry, list, edit),
                Page::Variables => form::variables(t, entry, list),
                Page::Install => setup::install(p, t, entry, list),
                Page::Auth => setup::auth(p, t, entry, list),
                _ => list,
            }
        }
    }
}
