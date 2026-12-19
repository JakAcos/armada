use crate::protocol::Event;
use crate::state::{State, Tool};
use rune::{Tx, WakeKey};
use serde_json::json;

const RESTART: WakeKey = WakeKey::new(10);
// Seconds on the app clock. An orphaned server needs about 7 s to notice its bridge is gone and
// release the T3 home, so the last attempt lands after that.
const DELAYS: [f64; 4] = [1., 2., 4., 8.];
const STABLE: f64 = 30.;

#[derive(Default)]
pub struct Recovery {
    pub message: Option<String>,
    attempts: usize,
    live_since: Option<f64>,
    due: Option<f64>,
    gave_up: bool,
}

impl Recovery {
    /// Returns whether the server had been lost, so the window must ask for its view again.
    pub fn live(&mut self, now: f64) -> bool {
        self.gave_up = false;
        self.live_since.get_or_insert(now);
        self.message.take().is_some()
    }

    /// Returns when to start the next server, or `None` once the attempts are spent.
    pub fn failed(&mut self, message: String, now: f64) -> Option<f64> {
        if self
            .live_since
            .take()
            .is_some_and(|since| now - since >= STABLE)
        {
            self.attempts = 0;
        }
        self.message = Some(message);
        self.due = None;
        let Some(delay) = DELAYS.get(self.attempts) else {
            self.gave_up = true;
            return None;
        };
        self.attempts += 1;
        self.due = Some(now + delay);
        self.due
    }

    pub fn due(&mut self, now: f64) -> bool {
        self.due.take_if(|due| now >= *due).is_some()
    }

    pub fn retry(&mut self) -> bool {
        if !self.gave_up {
            return false;
        }
        self.gave_up = false;
        self.attempts = 0;
        true
    }

    pub fn gave_up(&self) -> bool {
        self.gave_up
    }
}

impl State {
    pub(crate) fn server_lost(&mut self, message: String, tx: &mut Tx) {
        if self.windows.detached() || self.transport.is_none() {
            self.recovery.message = Some(message);
            return;
        }
        if let Some(due) = self.recovery.failed(message, tx.clock()) {
            self.connection = "restarting".into();
            tx.wake_at_key(RESTART, due);
        }
    }

    pub fn start_server(&mut self, tx: &mut Tx) {
        let environment = self.target.environment.clone();
        let Some(transport) = self.transport.as_mut() else {
            return;
        };
        if let Err(error) = transport.spawn(environment, false) {
            let message = format!("Could not start Node. {error}");
            self.receive(Event::Fatal { message }, tx);
        }
    }

    pub fn restart_due(&mut self, now: f64, tx: &mut Tx) -> bool {
        if !self.recovery.due(now) {
            return false;
        }
        self.start_server(tx);
        true
    }

    pub fn retry_server(&mut self, tx: &mut Tx) {
        if self.recovery.retry() {
            self.connection = "restarting".into();
            self.start_server(tx);
        }
    }

    /// The new server knows nothing this window asked the old one for.
    pub(crate) fn resync(&mut self, tx: &mut Tx) {
        self.catalog_target = None;
        if self.target.project.is_empty() {
            return;
        }
        self.switch_terminal(tx);
        if self.tools.active == Some(Tool::Files) && self.files.mode != crate::files::Mode::Edit {
            self.list_files();
        }
        self.switch_review();
        self.resync_library();
        self.switch_relations();
        if !self.popped() {
            self.details.loading = self.target.thread.is_some();
            self.command(json!({"action":"select","threadId":self.target.thread}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarts_back_off_give_up_and_reset_after_staying_live() {
        let mut r = Recovery::default();
        let mut now = 100.;
        for delay in DELAYS {
            let due = r.failed("Stopped".into(), now).unwrap();
            assert_eq!(due, now + delay);
            assert!(!r.due(due - 0.01));
            assert!(r.due(due));
            assert!(!r.due(due), "a restart fires once");
            now = due + 0.5;
        }
        assert_eq!(r.failed("Stopped".into(), now), None);
        assert!(r.gave_up());
        assert!(!r.due(now + 60.));

        assert!(r.retry());
        assert!(!r.retry(), "a retry is already starting");
        assert!(r.live(now));
        assert!(!r.gave_up() && r.message.is_none());
        let due = r.failed("Stopped".into(), now + 5.).unwrap();
        assert_eq!(
            due,
            now + 5. + DELAYS[0],
            "a manual retry starts a fresh cycle"
        );
        assert!(r.due(due) && r.live(due));
        let due = r.failed("Stopped".into(), due + 5.).unwrap();
        assert!(r.due(due) && r.live(due));
        assert!(
            !r.live(due + 10.),
            "only the first live shell after a loss resyncs"
        );
        let short = r.failed("Stopped".into(), due + STABLE - 1.).unwrap();
        assert_eq!(
            short,
            due + STABLE - 1. + DELAYS[2],
            "a short live spell keeps counting"
        );
        assert!(r.due(short) && r.live(short));
        let later = short + STABLE;
        assert_eq!(r.failed("Stopped".into(), later), Some(later + DELAYS[0]));
    }
}
