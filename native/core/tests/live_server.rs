//! Drives the core against a real T3 Code server, the way the app's buttons do: send, approve and
//! stop. Opt in with a throwaway server that offers the free Replay (dev) provider:
//!
//! ```sh
//! ARMADA_LIVE_HOST=http://127.0.0.1:3791 ARMADA_LIVE_CODE=<pairing code> \
//! ARMADA_LIVE_APPROVAL_THREAD=<thread on the replay "approval" model> \
//!   cargo test --test live_server -- --ignored --nocapture
//! ```
//! The server needs one bot (a project with `.armada/bot.json`) whose chat uses a replay model.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use armada_core::{
    ApprovalState, ClientInfo, ConnectionPhase, Core, CoreListener, CredentialStore, Delivery,
    ThreadSnapshot, TimelineKind,
};

struct Store(Mutex<Option<String>>);
impl CredentialStore for Store {
    fn load(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, value: String) {
        *self.0.lock().unwrap() = Some(value);
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

#[derive(Default)]
struct Changes {
    count: Mutex<u64>,
    signal: Condvar,
}
impl CoreListener for Changes {
    fn changed(&self, _home: bool, _thread_ids: Vec<String>) {
        *self.count.lock().unwrap() += 1;
        self.signal.notify_all();
    }
}

impl Changes {
    /// Re-checks `found` after every change the core reports, until it returns a value.
    fn wait<T>(&self, what: &str, limit: Duration, mut found: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + limit;
        let mut count = self.count.lock().unwrap();
        loop {
            drop(count);
            if let Some(value) = found() {
                return value;
            }
            count = self.count.lock().unwrap();
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for {what}");
            let seen = *count;
            while *count == seen && !deadline.saturating_duration_since(Instant::now()).is_zero() {
                let left = deadline.saturating_duration_since(Instant::now());
                count = self.signal.wait_timeout(count, left).unwrap().0;
            }
        }
    }
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}"))
}

fn position_of_user(thread: &ThreadSnapshot, text: &str) -> Option<(usize, Delivery)> {
    thread
        .items
        .iter()
        .enumerate()
        .find_map(|(index, item)| match &item.kind {
            TimelineKind::User { text: t, delivery } if t == text => {
                Some((index, delivery.clone()))
            }
            _ => None,
        })
}

#[test]
#[ignore = "needs a real server, see the file comment"]
fn send_stream_approve_and_stop_on_a_real_server() {
    let changes = Arc::new(Changes::default());
    let core = Core::new(
        changes.clone(),
        Arc::new(Store(Mutex::new(None))),
        ClientInfo {
            device_label: "armada-core live test".into(),
        },
    );
    let started = Instant::now();
    core.pair(
        String::new(),
        env("ARMADA_LIVE_HOST"),
        env("ARMADA_LIVE_CODE"),
    );
    let bot = changes.wait("pairing and the bot list", Duration::from_secs(30), || {
        let home = core.home();
        if let armada_core::PairingStatus::Failed { message } = &home.pairing {
            panic!("pairing failed: {message}");
        }
        (home.connection.phase == ConnectionPhase::Connected && home.bots_loaded)
            .then(|| home.bots.first().cloned())
            .flatten()
    });
    println!(
        "paired and listed bot {:?} in {:?}",
        bot.name,
        started.elapsed()
    );

    let chat = bot.thread_id.clone();
    core.open_thread(chat.clone());
    changes.wait("the chat snapshot", Duration::from_secs(15), || {
        core.thread(chat.clone()).filter(|t| t.loaded)
    });

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let text = format!("Live check {stamp}");
    core.send_message(chat.clone(), text.clone());
    let echo = core.thread(chat.clone()).unwrap();
    assert_eq!(
        position_of_user(&echo, &text).map(|p| p.1),
        Some(Delivery::Sending)
    );
    println!("optimistic echo shown before the server answered");

    let mut saw_streaming = false;
    let reply = changes.wait("the streamed reply", Duration::from_secs(60), || {
        let thread = core.thread(chat.clone())?;
        let (index, delivery) = position_of_user(&thread, &text)?;
        if let Delivery::Failed { message } = &delivery {
            panic!("the message was not sent: {message}");
        }
        let reply = thread.items[index + 1..]
            .iter()
            .find_map(|item| match &item.kind {
                TimelineKind::Assistant { text, streaming } => Some((text.clone(), *streaming)),
                _ => None,
            });
        if let Some((_, true)) = reply {
            saw_streaming = true;
        }
        match reply {
            Some((reply, false)) if !thread.working && delivery == Delivery::Sent => Some(reply),
            _ => None,
        }
    });
    assert!(saw_streaming, "the reply should arrive in pieces");
    println!(
        "reply streamed, then settled: {:?}",
        reply.lines().next().unwrap_or("")
    );

    let approval_thread = env("ARMADA_LIVE_APPROVAL_THREAD");
    core.open_thread(approval_thread.clone());
    let known: Vec<String> = changes
        .wait(
            "the approval thread snapshot",
            Duration::from_secs(15),
            || core.thread(approval_thread.clone()).filter(|t| t.loaded),
        )
        .items
        .iter()
        .map(|item| item.id.clone())
        .collect();
    core.send_message(approval_thread.clone(), format!("Approval check {stamp}"));
    let request = changes.wait("an approval request", Duration::from_secs(60), || {
        core.thread(approval_thread.clone())?
            .items
            .iter()
            .find_map(|item| match &item.kind {
                TimelineKind::Approval {
                    request_id,
                    state: ApprovalState::Waiting,
                    ..
                } if !known.contains(&item.id) => Some(request_id.clone()),
                _ => None,
            })
    });
    println!("approval request {request} is waiting");
    core.respond(approval_thread.clone(), request.clone(), true);
    changes.wait("the approval to be recorded", Duration::from_secs(30), || {
        let thread = core.thread(approval_thread.clone())?;
        thread.items.iter().any(|item| {
            matches!(&item.kind, TimelineKind::Approval { request_id, state: ApprovalState::Approved, .. } if *request_id == request)
        })
        .then_some(())
    });
    println!("approval answered and the server recorded it");

    core.send_message(chat.clone(), format!("Stop check {stamp}"));
    changes.wait("the chat to start working", Duration::from_secs(30), || {
        core.thread(chat.clone()).filter(|t| t.working)
    });
    let stop_at = Instant::now();
    core.stop(chat.clone());
    let stopped = changes.wait("the turn to stop", Duration::from_secs(30), || {
        core.thread(chat.clone()).filter(|t| !t.working)
    });
    assert_eq!(stopped.error, None);
    println!("stopped the running turn in {:?}", stop_at.elapsed());
}
