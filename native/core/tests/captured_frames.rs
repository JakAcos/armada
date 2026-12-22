//! Frames recorded from a real T3 Code server (see tests/fixtures), folded the way the app does.

use std::collections::HashMap;

use armada_core::bots::decode_bot;
use armada_core::home::{bot_rows, project_sections};
use armada_core::rpc::{Exit, ServerFrame, decode_server_frame};
use armada_core::shell::{RowStatus, ShellState};
use armada_core::thread::{ActivityStatus, ApprovalState, ThreadState, TimelineKind};

fn chunks(fixture: &str) -> Vec<serde_json::Value> {
    fixture
        .lines()
        .filter(|line| !line.trim().is_empty())
        .flat_map(|line| match decode_server_frame(line).unwrap() {
            ServerFrame::Chunk { values, .. } => values,
            other => panic!("expected a chunk, got {other:?}"),
        })
        .collect()
}

fn shell() -> ShellState {
    let mut shell = ShellState::default();
    for item in chunks(include_str!("fixtures/shell_stream.ndjson")) {
        shell.apply(&item).unwrap();
    }
    shell
}

#[test]
fn shell_stream_lists_the_bot_and_its_work() {
    let shell = shell();
    assert!(shell.loaded);
    assert_eq!(
        shell.projects.len(),
        4,
        "the identity refresh must not replace the snapshot"
    );

    let mut bots = HashMap::new();
    for line in include_str!("fixtures/read_file.ndjson").lines() {
        let ServerFrame::Exit {
            exit: Exit::Success(file),
            ..
        } = decode_server_frame(line).unwrap()
        else {
            panic!("readFile failed");
        };
        let exists = file["exists"].as_bool() != Some(false);
        if let Some(bot) = decode_bot(file["contents"].as_str().unwrap()).filter(|_| exists) {
            let project = shell
                .listed_projects()
                .find(|p| p.title == "Atlas")
                .unwrap();
            bots.insert(project.id.clone(), bot);
        }
    }
    assert_eq!(bots.len(), 1, "only the Atlas folder holds a bot file");

    let rows = bot_rows(&shell, &bots);
    assert_eq!(rows.len(), 1);
    let atlas = &rows[0];
    assert_eq!(atlas.name, "Atlas");
    assert!(atlas.chat_ready);
    let mut work: Vec<_> = atlas.work.iter().map(|row| row.title.as_str()).collect();
    work.sort();
    assert_eq!(
        work,
        [
            "Fix the header layout",
            "Update the copy on the pricing page"
        ]
    );
    let pricing = atlas
        .work
        .iter()
        .find(|row| row.title.starts_with("Update"))
        .unwrap();
    assert_eq!(
        pricing.status,
        RowStatus::Attention,
        "it waits on an approval"
    );
    assert_eq!(atlas.attention_count, 1);
    assert_eq!(
        atlas.status,
        RowStatus::Attention,
        "home shows the bot needs you"
    );

    let sections = project_sections(&shell, &bots);
    let titles: Vec<_> = sections
        .iter()
        .map(|section| section.title.as_str())
        .collect();
    assert!(titles.contains(&"Notes"));
    assert!(
        !titles.contains(&"Atlas") && !titles.contains(&"Website"),
        "{titles:?}"
    );
}

#[test]
fn a_streamed_turn_becomes_a_timeline() {
    let items = chunks(include_str!("fixtures/thread_showcase.ndjson"));
    let mut thread = ThreadState::default();
    let mut saw_streaming = false;
    for item in &items {
        thread.apply(item);
        saw_streaming |= thread.timeline().iter().any(|row| {
            matches!(&row.kind, TimelineKind::Assistant { streaming: true, text } if !text.is_empty())
        });
    }
    assert!(saw_streaming, "the answer streams in before it completes");
    assert!(thread.loaded);
    assert_eq!(thread.active_run_id(), None, "the run finished");

    let timeline = thread.timeline();
    let TimelineKind::User { text, .. } = &timeline[0].kind else {
        panic!("user first")
    };
    assert_eq!(text, "Show me what you can do");
    let answers: Vec<&String> = timeline
        .iter()
        .filter_map(|row| match &row.kind {
            TimelineKind::Assistant { text, streaming } => {
                assert!(!streaming);
                Some(text)
            }
            _ => None,
        })
        .collect();
    assert!(answers.len() >= 2);
    assert!(
        answers.iter().any(|text| text.contains("```")),
        "a code block survives intact"
    );
    let activities = timeline
        .iter()
        .filter(|row| matches!(row.kind, TimelineKind::Activity { .. }))
        .count();
    assert!(
        activities >= 4,
        "reasoning, plan, read, edit and command rows: {timeline:#?}"
    );
}

#[test]
fn an_approval_waits_then_shows_the_answer() {
    let items = chunks(include_str!("fixtures/thread_approval.ndjson"));
    let mut thread = ThreadState::default();
    thread.apply(&items[0]);
    let approval = |thread: &ThreadState| {
        thread
            .timeline()
            .into_iter()
            .find_map(|row| match row.kind {
                TimelineKind::Approval {
                    state,
                    request_kind,
                    prompt,
                    ..
                } => Some((state, request_kind, prompt)),
                _ => None,
            })
            .unwrap()
    };
    let (state, kind, prompt) = approval(&thread);
    assert_eq!(state, ApprovalState::Waiting);
    assert_eq!(kind, "command");
    assert!(prompt.contains("printf"));
    assert_eq!(thread.waiting_approvals(), 1);

    for item in &items[1..] {
        thread.apply(item);
    }
    assert_eq!(approval(&thread).0, ApprovalState::Approved);
    assert_eq!(thread.waiting_approvals(), 0);
    assert!(thread.timeline().iter().any(|row| matches!(
        &row.kind,
        TimelineKind::Assistant { text, .. } if text == "Created the requested probe file."
    )));
}

#[test]
fn an_optimistic_message_gives_way_to_the_real_one() {
    let items = chunks(include_str!("fixtures/thread_showcase.ndjson"));
    let mut thread = ThreadState::default();
    thread.apply(&items[0]);
    // The id the app sent with this message, as recorded.
    thread.add_pending(
        "122185c2-19cf-48ae-a5b0-77fe1121ceb7".into(),
        "Show me what you can do".into(),
    );
    let sending = thread.timeline();
    assert!(matches!(
        &sending.last().unwrap().kind,
        TimelineKind::User {
            delivery: armada_core::Delivery::Sending,
            ..
        }
    ));
    for item in &items[1..] {
        thread.apply(item);
    }
    let users = thread
        .timeline()
        .into_iter()
        .filter(|row| matches!(row.kind, TimelineKind::User { .. }))
        .count();
    assert_eq!(users, 1, "the echo is replaced, not duplicated");
}

#[test]
fn a_stopped_turn_says_so() {
    let mut thread = ThreadState::default();
    for item in chunks(include_str!("fixtures/thread_stopped.ndjson")) {
        thread.apply(&item);
    }
    assert_eq!(
        thread.active_run_id(),
        None,
        "nothing is running after the stop"
    );
    let timeline = thread.timeline();
    let last_user = timeline
        .iter()
        .rposition(|row| matches!(&row.kind, TimelineKind::User { text, .. } if text == "Start, then stop"))
        .expect("the message that was stopped");
    let after: Vec<_> = timeline[last_user..]
        .iter()
        .filter_map(|row| match &row.kind {
            TimelineKind::Notice { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(after, ["Stopped by user"]);
    let still_running: Vec<_> = timeline[last_user..]
        .iter()
        .filter(|row| {
            matches!(
                row.kind,
                TimelineKind::Activity {
                    status: ActivityStatus::Running,
                    ..
                }
            )
        })
        .collect();
    assert!(still_running.is_empty(), "{still_running:#?}");
}
