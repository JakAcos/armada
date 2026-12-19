use super::*;
use rune::{Env, Runtime};

fn auth(id: u64, instance: &str, flow: &str, secret: bool) -> Reply {
    serde_json::from_value(json!({"id":id,"auth":{"instanceId":instance,"phase":"waiting","flowId":flow,
        "interaction":{"type":"credentials","id":"login","fields":[{"name":"token","label":"Value","secret":secret}]}}})).unwrap()
}
#[test]
fn closing_or_switching_sign_in_drops_secrets_and_ignores_old_watchers() {
    let mut runtime = Runtime::new(
        State::default(),
        crate::ui::view,
        (1100., 700.),
        Env::default(),
    );
    runtime.update(|s, tx| {
        s.panel = Panel::Providers;
        s.provider_settings.page = Page::Auth;
        s.provider_settings.selected = Some("work".into());
        s.provider_settings.sub = Some(42);
        s.provider_reply(auth(42, "work", "first", true), tx);
        assert!(s.provider_settings.answers[0].is_secure());
        s.provider_settings.answers[0] = TextEdit::new("example").secure();
        s.provider_reply(auth(42, "work", "first", true), tx);
        assert_eq!(s.provider_settings.answers[0].text, "example");
        s.provider_reply(auth(42, "work", "second", false), tx);
        assert!(s.provider_settings.answers[0].text.is_empty());
        assert!(!s.provider_settings.answers[0].is_secure());
        s.provider_settings.pending = Some(49);
        s.provider_page(Page::List);
        s.provider_settings.selected = Some("other".into());
        s.provider_settings.page = Page::Auth;
        s.provider_settings.sub = Some(52);
        s.provider_reply(auth(42, "work", "first", true), tx);
        s.provider_reply(auth(52, "work", "first", true), tx);
        assert!(s.provider_settings.auth.is_none());
        s.provider_reply(auth(52, "other", "third", true), tx);
        s.provider_settings.answers[0] = TextEdit::new("other answer").secure();
        s.provider_reply(serde_json::from_value(json!({"id":49})).unwrap(), tx);
        assert_eq!(s.provider_settings.answers[0].text, "other answer");
        s.close_panel();
        assert!(s.provider_settings.answers.is_empty() && s.provider_settings.auth.is_none());
    });
}
#[test]
fn credential_visibility_change_does_not_reuse_an_old_field() {
    let mut runtime = Runtime::new(
        State::default(),
        crate::ui::view,
        (1100., 700.),
        Env::default(),
    );
    runtime.update(|s, tx| {
        s.provider_settings.page = Page::Auth;
        s.provider_settings.selected = Some("work".into());
        s.provider_settings.sub = Some(42);
        s.provider_reply(auth(42, "work", "login", false), tx);
        s.provider_settings.answers[0] = TextEdit::new("username");
        s.provider_reply(auth(42, "work", "login", true), tx);
        assert!(s.provider_settings.answers[0].is_secure());
        assert!(s.provider_settings.answers[0].text.is_empty());
    });
}
