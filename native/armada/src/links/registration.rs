use crate::state::State;
use rune::{UrlSchemeStatus, task};

const SCHEME: &str = "armada";

#[derive(Default)]
pub struct Registration {
    pub busy: bool,
    pub error: Option<String>,
    pub status: Option<UrlSchemeStatus>,
}

impl State {
    pub fn check_registration(&mut self) {
        self.change_registration(None);
    }

    pub fn change_registration(&mut self, enable: Option<bool>) {
        if self.inbox.registration.busy || self.windows.detached() {
            return;
        }
        let Some(transport) = &self.transport else {
            return;
        };
        let app = transport.app.clone();
        self.inbox.registration.busy = true;
        self.inbox.registration.error = None;
        if let Err(error) = task::spawn("armada-app-links", move || {
            let result = task::block_on(async {
                if let Some(enable) = enable {
                    if enable {
                        let status = app.url_scheme_status(SCHEME).await?;
                        if status.handler.is_none() && status.can_claim {
                            app.register_url_scheme(SCHEME).await?;
                        }
                    } else {
                        app.unregister_url_scheme(SCHEME).await?;
                    }
                }
                app.url_scheme_status(SCHEME).await
            });
            app.update(move |s, _| {
                let registration = &mut s.inbox.registration;
                registration.busy = false;
                match result {
                    Ok(status) => registration.status = Some(status),
                    Err(error) => registration.error = Some(error.to_string()),
                }
            });
        }) {
            self.inbox.registration.busy = false;
            self.inbox.registration.error = Some(error.to_string());
        }
    }
}
