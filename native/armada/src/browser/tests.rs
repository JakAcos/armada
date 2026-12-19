use super::*;
use rune::{Env, Runtime};

#[test]
fn documents_opened_before_the_first_scratch_snapshot_have_no_workspace_root() {
    let mut s = State::default();
    s.target.thread = Some("new".into());
    let request = s.incoming_request("/tmp/launch.html", true);
    assert!(request["cwd"].is_null());
}

#[test]
fn replying_to_a_select_menu_dismisses_only_that_offer() {
    let mut s = State::default();
    s.browser.view.watch = Some(5);
    s.browser.view.connected = true;
    s.browser.view.control = Some(Control {
        controller: "you".into(),
        can_operate: true,
        dialog: None,
    });
    for index in [2, -1] {
        s.browser.view.menu = Some(Menu {
            id: "latest".into(),
            options: vec![],
            selected_index: 0,
        });
        s.browser_input(json!({"type":"selectMenu","id":"stale","index":index}));
        assert!(s.browser.view.menu.is_some());
        s.browser_input(json!({"type":"selectMenu","id":"latest","index":index}));
        assert!(s.browser.view.menu.is_none());
    }
}

#[test]
fn losing_control_forgets_prompts_file_requests_and_pending_menu_choices() {
    let mut rt = Runtime::new(
        State::default(),
        crate::ui::view,
        (1060., 720.),
        Env::default(),
    );
    rt.update(|s, tx| {
        let v = &mut s.browser.view;
        v.watch = Some(5);
        v.connected = true;
        v.control = Some(Control {
            controller: "you".into(),
            can_operate: true,
            dialog: None,
        });
        v.menu = Some(Menu {
            id: "latest".into(),
            options: vec![],
            selected_index: 0,
        });
        v.chooser = Some(Chooser {
            id: 7,
            multiple: false,
            accept: "".into(),
        });
        v.password = TextEdit::new("private").secure();
        s.browser.field = TextEdit::new("/private");
        s.browser.sheet = Sheet::Upload;
        s.browser_reply(
            Reply {
                id: 5,
                event: Update::Connected { connected: false },
            },
            tx,
        );
        let v = &s.browser.view;
        assert!(v.password.text.is_empty());
        assert!(v.menu.is_none() && v.chooser.is_none());
        assert!(s.browser.field.text.is_empty());
        assert!(s.browser.sheet == Sheet::None);
    });
}

#[test]
fn rejected_navigation_restores_the_displayed_pages_address() {
    let mut runtime = Runtime::new(
        State::default(),
        crate::ui::view,
        (1060., 720.),
        Env::default(),
    );
    runtime.update(|s, tx| {
        s.browser.active = Some("tab".into());
        let tab = json!({
            "tabId": "tab",
            "navStatus": { "_tag": "Success", "url": "http://localhost:4321/", "title": "Preview" },
            "canGoBack": false, "canGoForward": false
        });
        s.browser.tabs.push(serde_json::from_value(tab).unwrap());
        s.browser.address = TextEdit::new("file:///example.txt");
        s.browser.pending.insert(11);
        let event = Update::Error {
            message: "Unsupported address".into(),
        };
        s.browser_reply(Reply { id: 11, event }, tx);
        assert_eq!(s.browser.address.text, "http://localhost:4321/");
        assert_eq!(s.browser.error.as_deref(), Some("Unsupported address"));

        s.browser.editing = true;
        s.browser.address = TextEdit::new("http://localhost:4322");
        s.navigate_browser(tx);
        assert_eq!(s.browser.address.text, "http://localhost:4321/");
        assert!(!s.browser.editing);
    });
}
