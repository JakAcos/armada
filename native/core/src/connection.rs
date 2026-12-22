//! The one owner of the connection: opens it, keeps it alive, and reopens it after it drops, with
//! a growing wait between tries. Streams are subscribed again on every new socket; commands are
//! never resent on their own.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::http::{self, HttpError};
use crate::rpc::{self, Exit, ServerFrame};
use crate::{ConnectionPhase, ConnectionStatus, Inner, lock};

pub(crate) enum Outgoing {
    Call {
        tag: &'static str,
        payload: Value,
        reply: oneshot::Sender<Exit>,
    },
    Subscribe(String),
    Unsubscribe(String),
    /// Prove the socket still works, as after the app returns from the background.
    Probe,
}

enum Stream {
    Shell,
    Thread(String),
}

enum End {
    /// Worth trying again. `stable` when it had been connected long enough to reset the backoff.
    Retry {
        reason: String,
        stable: bool,
    },
    SignedOut(String),
}

/// No frame for this long means the socket is dead. Servers send a heartbeat every 20 seconds.
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
const PING_EVERY: Duration = Duration::from_secs(10);
const PROBE_LIMIT: Duration = Duration::from_secs(5);
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
const STABLE_AFTER: Duration = Duration::from_secs(10);

pub(crate) async fn supervise(inner: Arc<Inner>) {
    let mut attempt: u32 = 0;
    loop {
        set_status(
            &inner,
            if attempt == 0 {
                ConnectionPhase::Connecting
            } else {
                ConnectionPhase::Reconnecting
            },
            None,
            attempt,
        );
        match run_session(&inner).await {
            End::SignedOut(reason) => {
                set_status(&inner, ConnectionPhase::SignedOut, Some(reason), attempt);
                return;
            }
            End::Retry { reason, stable } => {
                attempt = if stable { 1 } else { attempt.saturating_add(1) };
                set_status(&inner, ConnectionPhase::Reconnecting, Some(reason), attempt);
            }
        }
        let wait = backoff(attempt);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = inner.wake.notified() => {}
        }
    }
}

/// 0.5 s doubling to 30 s, with jitter so many clients do not retry in step.
pub(crate) fn backoff(attempt: u32) -> Duration {
    let base_ms = 500u64
        .saturating_mul(1 << attempt.saturating_sub(1).min(6))
        .min(30_000);
    let jitter = (uuid::Uuid::new_v4().as_u128() % 1000) as u64; // 0..1000 per mille
    Duration::from_millis(base_ms * (800 + jitter * 400 / 1000) / 1000)
}

fn set_status(inner: &Arc<Inner>, phase: ConnectionPhase, detail: Option<String>, attempt: u32) {
    let status = ConnectionStatus {
        phase,
        detail,
        attempt,
    };
    let changed = {
        let mut state = lock(&inner.state);
        let changed = state.connection != status;
        state.connection = status;
        changed
    };
    if changed {
        inner.mark_home();
    }
}

async fn run_session(inner: &Arc<Inner>) -> End {
    let Some(credential) = lock(&inner.state).credential.clone() else {
        return End::SignedOut("Not paired.".into());
    };
    let retry = |reason: String| End::Retry {
        reason,
        stable: false,
    };

    // The address is only a hint: check it is still the same server before sending the token.
    match http::fetch_environment(&inner.http, &credential.http_base_url).await {
        Ok(environment) if environment.environment_id != credential.environment_id => {
            return retry("A different server now answers at this address.".into());
        }
        Ok(environment) => lock(&inner.state).thread_stop = environment.thread_stop,
        Err(error) => return retry(error.to_string()),
    }
    let ticket = match http::websocket_ticket(&inner.http, &credential).await {
        Ok(ticket) => ticket,
        Err(HttpError::Unauthorized(reason)) => return End::SignedOut(reason),
        Err(error) => return retry(error.to_string()),
    };
    let url = match http::socket_url(&credential.http_base_url, &ticket) {
        Ok(url) => url,
        Err(error) => return retry(error.to_string()),
    };
    let connector = tokio_tungstenite::Connector::Rustls(inner.tls.clone());
    let opened = tokio::time::timeout(
        OPEN_TIMEOUT,
        tokio_tungstenite::connect_async_tls_with_config(
            url.as_str(),
            None,
            false,
            Some(connector),
        ),
    )
    .await;
    let socket = match opened {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(tungstenite::Error::Http(response))) => {
            return match response.status().as_u16() {
                401 | 403 => End::SignedOut(
                    "This device is no longer signed in to the server. Pair it again.".into(),
                ),
                426 => retry(
                    "This server runs a different version of T3 Code than this app supports."
                        .into(),
                ),
                status => retry(format!("The server refused the connection ({status}).")),
            };
        }
        Ok(Err(error)) => return retry(format!("Could not open the connection: {error}")),
        Err(_) => return retry("The server did not answer in time.".into()),
    };
    let (mut sink, mut source) = socket.split();
    let (sender, mut outgoing) = mpsc::unbounded_channel();
    *lock(&inner.session) = Some(sender);

    let mut session = Session::default();
    let mut frames: Vec<String> = Vec::new();
    session.subscribe(
        &mut frames,
        Stream::Shell,
        "orchestration.subscribeShell",
        json!({}),
    );
    let open_threads: Vec<String> = {
        let mut state = lock(&inner.state);
        state.shell.loaded = false;
        state.bot_reads.clear();
        state.bot_reads_in_flight.clear();
        state
            .threads
            .iter_mut()
            .filter(|(_, open)| open.viewers > 0)
            .map(|(id, open)| {
                open.state.resubscribing();
                id.clone()
            })
            .collect()
    };
    for thread_id in open_threads {
        session.subscribe_thread(&mut frames, thread_id);
    }
    for frame in frames.drain(..) {
        if sink.send(Message::text(frame)).await.is_err() {
            lock(&inner.session).take();
            return retry("The connection dropped.".into());
        }
    }
    set_status(inner, ConnectionPhase::Connected, None, 0);
    let connected_at = Instant::now();

    let mut last_inbound = Instant::now();
    let mut probe_deadline: Option<Instant> = None;
    let mut ping = tokio::time::interval_at(Instant::now() + PING_EVERY, PING_EVERY);
    let reason = loop {
        let silence_deadline = last_inbound + SILENCE_LIMIT;
        let deadline = probe_deadline.map_or(silence_deadline, |probe| probe.min(silence_deadline));
        tokio::select! {
            frame = source.next() => {
                let text = match frame {
                    Some(Ok(Message::Text(text))) => text.to_string(),
                    Some(Ok(Message::Close(_))) | None => break "The server closed the connection.".to_owned(),
                    Some(Ok(_)) => { last_inbound = Instant::now(); probe_deadline = None; continue; }
                    Some(Err(error)) => break format!("The connection dropped: {error}"),
                };
                last_inbound = Instant::now();
                probe_deadline = None;
                match session.handle(inner, &text, &mut frames) {
                    Ok(()) => {}
                    Err(reason) => break reason,
                }
            }
            message = outgoing.recv() => {
                let Some(message) = message else { break "The connection was replaced.".to_owned() };
                match message {
                    Outgoing::Call { tag, payload, reply } => session.call(&mut frames, tag, &payload, reply),
                    Outgoing::Subscribe(thread_id) => session.subscribe_thread(&mut frames, thread_id),
                    Outgoing::Unsubscribe(thread_id) => session.unsubscribe_thread(&mut frames, &thread_id),
                    Outgoing::Probe => {
                        frames.push(rpc::ping());
                        probe_deadline.get_or_insert(Instant::now() + PROBE_LIMIT);
                    }
                }
            }
            _ = ping.tick() => frames.push(rpc::ping()),
            _ = tokio::time::sleep_until(deadline) => {
                break if probe_deadline.is_some_and(|probe| probe <= Instant::now()) {
                    "The server stopped answering.".to_owned()
                } else {
                    format!("No word from the server for {} seconds.", SILENCE_LIMIT.as_secs())
                };
            }
        }
        let mut failed = false;
        for frame in frames.drain(..) {
            if sink.send(Message::text(frame)).await.is_err() {
                failed = true;
                break;
            }
        }
        if failed {
            break "The connection dropped.".to_owned();
        }
    };
    lock(&inner.session).take();
    // Pending calls fail when their reply senders drop with the session.
    drop(session);
    let _ = sink.close().await;
    End::Retry {
        reason,
        stable: connected_at.elapsed() >= STABLE_AFTER,
    }
}

#[derive(Default)]
struct Session {
    next_id: u64,
    calls: HashMap<String, oneshot::Sender<Exit>>,
    streams: HashMap<String, Stream>,
    thread_requests: HashMap<String, String>,
}

impl Session {
    fn next(&mut self) -> String {
        self.next_id += 1;
        self.next_id.to_string()
    }

    fn call(
        &mut self,
        frames: &mut Vec<String>,
        tag: &str,
        payload: &Value,
        reply: oneshot::Sender<Exit>,
    ) {
        let id = self.next();
        frames.push(rpc::request(&id, tag, payload));
        self.calls.insert(id, reply);
    }

    fn subscribe(
        &mut self,
        frames: &mut Vec<String>,
        stream: Stream,
        tag: &str,
        payload: Value,
    ) -> String {
        let id = self.next();
        frames.push(rpc::request(&id, tag, &payload));
        self.streams.insert(id.clone(), stream);
        id
    }

    fn subscribe_thread(&mut self, frames: &mut Vec<String>, thread_id: String) {
        if self.thread_requests.contains_key(&thread_id) {
            return;
        }
        let id = self.subscribe(
            frames,
            Stream::Thread(thread_id.clone()),
            "orchestration.subscribeThread",
            json!({ "threadId": thread_id }),
        );
        self.thread_requests.insert(thread_id, id);
    }

    fn unsubscribe_thread(&mut self, frames: &mut Vec<String>, thread_id: &str) {
        if let Some(id) = self.thread_requests.remove(thread_id) {
            self.streams.remove(&id);
            frames.push(rpc::interrupt(&id));
        }
    }

    /// Applies one server frame. `Err` ends the session.
    fn handle(
        &mut self,
        inner: &Arc<Inner>,
        text: &str,
        frames: &mut Vec<String>,
    ) -> Result<(), String> {
        let frame = rpc::decode_server_frame(text)
            .map_err(|error| format!("The server sent a frame this app cannot read: {error}"))?;
        match frame {
            ServerFrame::Chunk { request_id, values } => {
                frames.push(rpc::ack(&request_id));
                match self.streams.get(&request_id) {
                    Some(Stream::Shell) => apply_shell(inner, &values)?,
                    Some(Stream::Thread(thread_id)) => apply_thread(inner, thread_id, &values),
                    None => {}
                }
            }
            ServerFrame::Exit { request_id, exit } => {
                if let Some(reply) = self.calls.remove(&request_id) {
                    let _ = reply.send(exit);
                } else if let Some(stream) = self.streams.remove(&request_id) {
                    match stream {
                        Stream::Shell => {
                            let reason = match exit {
                                Exit::Failure(message) => message,
                                Exit::Success(_) => "The server ended the thread list.".into(),
                            };
                            return Err(reason);
                        }
                        Stream::Thread(thread_id) => {
                            self.thread_requests.remove(&thread_id);
                            if let Exit::Failure(message) = exit {
                                let mut state = lock(&inner.state);
                                if let Some(open) = state.threads.get_mut(&thread_id) {
                                    open.error = Some(message);
                                }
                                drop(state);
                                inner.mark_thread(&thread_id);
                            }
                        }
                    }
                }
            }
            ServerFrame::ProtocolError {
                request_ids: None,
                message,
            }
            | ServerFrame::Defect { message } => {
                return Err(message);
            }
            ServerFrame::ProtocolError {
                request_ids: Some(ids),
                message,
            } => {
                for id in ids {
                    if let Some(reply) = self.calls.remove(&id) {
                        let _ = reply.send(Exit::Failure(message.clone()));
                    }
                    if self.streams.contains_key(&id) {
                        return Err(message);
                    }
                }
            }
            ServerFrame::Ping => frames.push(rpc::pong()),
            ServerFrame::Pong | ServerFrame::Other => {}
        }
        Ok(())
    }
}

fn apply_shell(inner: &Arc<Inner>, values: &[Value]) -> Result<(), String> {
    let mut projects_changed = false;
    {
        let mut state = lock(&inner.state);
        for value in values {
            let change = state
                .shell
                .apply(value)
                .map_err(|error| error.to_string())?;
            projects_changed |= change.projects;
        }
    }
    inner.mark_home();
    // Open threads show the shell's title and status, so they redraw too.
    let open: Vec<String> = lock(&inner.state).threads.keys().cloned().collect();
    for thread_id in open {
        inner.mark_thread(&thread_id);
    }
    let unread_projects = {
        let state = lock(&inner.state);
        state.shell.loaded && !crate::bots_loaded(&state)
    };
    if projects_changed || unread_projects {
        inner.read_bot_files();
    }
    Ok(())
}

fn apply_thread(inner: &Arc<Inner>, thread_id: &str, values: &[Value]) {
    {
        let mut state = lock(&inner.state);
        let Some(open) = state.threads.get_mut(thread_id) else {
            return;
        };
        for value in values {
            open.state.apply(value);
        }
    }
    inner.mark_thread(thread_id);
}
