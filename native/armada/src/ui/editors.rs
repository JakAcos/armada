use super::*;

pub(super) static OPEN: Icon = Icon {
    name: "external-editor",
    view: 24.,
    body: r#"<path d="M14 3h7v7M10 14 21 3M10 5H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub(super) fn view(s: &State, t: Theme, mut list: El) -> El {
    let data = &s.editors.reply;
    if let Some(error) = s.editors.error.as_ref().or(data.error.as_ref()) {
        list = list.child(label(error, 13., 500., t.error).w_full().wrap().padding(8.));
    }
    let Some(path) = &data.path else {
        return if s.editors.error.is_none() && data.error.is_none() {
            list.child(label("Looking for editors…", 13., 480., t.muted).padding(8.))
        } else {
            list
        };
    };
    if let Some(host) = &data.destination {
        list = list.child(
            label(
                format!("Connect from this computer over SSH to {host}"),
                13.,
                550.,
                t.ink,
            )
            .w_full()
            .wrap()
            .padding(8.),
        );
    }
    list = list
        .child(
            label(path, 12.5, 460., t.muted)
                .w_full()
                .wrap()
                .padding(8.)
                .selectable(true),
        )
        .child(t.separator());
    if data.choices.is_empty() {
        return list.child(
            label(
                "No compatible editors found. Check the app’s PATH.",
                13.,
                480.,
                t.muted,
            )
            .w_full()
            .wrap()
            .padding(8.),
        );
    }
    for choice in &data.choices {
        let id = choice.id.clone();
        list = list.child(
            panels::line(
                t,
                format!("open-editor-{id}"),
                &choice.label,
                s.preferred_editor.as_ref() == Some(&id),
            )
            .disabled(s.editors.opening.is_some())
            .on_press(move |s: &mut State| s.launch_editor(&id)),
        );
    }
    list
}
