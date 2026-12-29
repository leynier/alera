use std::collections::HashMap;
use std::time::Duration;

use super::super::actor_test_harness::test_actor;
use super::super::server_command_inbox::ServerInboxReceiver;
use super::super::{ServerActor, ServerCommand, ServerInbox};
use crate::terminal_host::session::{PtyEvent, Session, DURABLE_OUTPUT_BATCH_MAX_BYTES};

const LIMIT: u64 = 1_000;

/// An actor whose sessions already have a stored checkpoint row, with the
/// inbox its workers report to.
async fn actor_with_sessions(
    dir: &tempfile::TempDir,
    ids: &[&str],
) -> (ServerActor, ServerInboxReceiver) {
    let sessions = ids
        .iter()
        .map(|id| (id.to_string(), Session::driver_test_stub(id, 80, 24)))
        .collect();
    let mut actor = test_actor(dir, HashMap::new(), sessions).await;
    actor.config.scrollback_bytes = LIMIT;
    for id in ids {
        let row = actor.sessions[*id].checkpoint_snapshot();
        actor.store.upsert(row).await.unwrap();
    }
    let (inbox, receiver) = ServerInbox::channel();
    actor.inbox = inbox;
    (actor, receiver)
}

async fn database(dir: &tempfile::TempDir) -> sqlx::SqlitePool {
    let path = dir
        .path()
        .join(crate::terminal_host::history_store::HISTORY_DATABASE_FILE_NAME);
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(path);
    sqlx::SqlitePool::connect_with(options).await.unwrap()
}

async fn stored(actor: &ServerActor, id: &str) -> Vec<u8> {
    let row = actor.store.read(id, usize::MAX).await.unwrap();
    row.expect("the session keeps its checkpoint row").buffer
}

async fn tick(actor: &mut ServerActor, id: &str) {
    let generation = actor.sessions[id].checkpoint_generation();
    actor.sessions.get_mut(id).unwrap().rearm_checkpoint();
    actor
        .handle_checkpoint_tick(id.to_string(), generation)
        .await;
}

fn busy(actor: &ServerActor, id: &str) -> bool {
    let session = &actor.sessions[id];
    session.checkpoint_job_active()
        || session.checkpoint_waits_for_history()
        || session.durable_output_batch_len() > 0
        || session.durable_output_failure_count() > 0
        || actor
            .history_writers
            .get(id)
            .is_some_and(|writer| writer.pending_len() > 0)
}

async fn next_command(receiver: &mut ServerInboxReceiver) -> ServerCommand {
    tokio::time::timeout(Duration::from_secs(3), receiver.recv())
        .await
        .expect("history work must end without the 5 s checkpoint tick")
        .unwrap()
}

/// Handles commands until nothing of the session's history is in flight.
async fn settle(actor: &mut ServerActor, receiver: &mut ServerInboxReceiver, id: &str) {
    while busy(actor, id) {
        let command = next_command(receiver).await;
        actor.handle(command).await;
    }
}

async fn print(actor: &mut ServerActor, id: &str, data: &[u8]) {
    actor
        .handle_pty_event(id.to_string(), PtyEvent::Output(data.to_vec()))
        .await;
}

#[tokio::test]
async fn a_due_checkpoint_runs_when_the_pending_write_ends_while_output_continues() {
    let dir = tempfile::tempdir().unwrap();
    let ids = ["one", "two", "three"];
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &ids).await;
    for round in 1..=3 {
        for id in ids {
            print(&mut actor, id, &[b'x'; 5_000]).await;
            tick(&mut actor, id).await;
        }
        // The tick has just handed output to the writer, so the checkpoint
        // cannot run inside it. It has to follow that write, not wait 5 s.
        let mut left = ids.len();
        tokio::time::timeout(Duration::from_secs(2), async {
            while left > 0 {
                let command = receiver.recv().await.unwrap();
                left -= usize::from(matches!(
                    command,
                    ServerCommand::CheckpointJobFinished { .. }
                ));
                for id in ids {
                    print(&mut actor, id, b"more").await;
                }
                actor.handle(command).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("round {round}: {left} checkpoints did not run"));
    }
    for id in ids {
        settle(&mut actor, &mut receiver, id).await;
        tick(&mut actor, id).await;
        settle(&mut actor, &mut receiver, id).await;
        assert_eq!(stored(&actor, id).await.len(), LIMIT as usize);
    }
}

#[tokio::test]
async fn a_waiting_checkpoint_survives_a_failed_write() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    let database = database(&dir).await;
    sqlx::query("ALTER TABLE outputChunks RENAME TO hidden")
        .execute(&database)
        .await
        .unwrap();
    print(&mut actor, "s", &[b'a'; 1_500]).await;
    tick(&mut actor, "s").await;
    while actor.sessions["s"].durable_output_failure_count() == 0 {
        let command = next_command(&mut receiver).await;
        actor.handle(command).await;
    }
    assert!(actor.sessions["s"].checkpoint_waits_for_history());
    assert!(!actor.sessions["s"].checkpoint_job_active());
    sqlx::query("ALTER TABLE hidden RENAME TO outputChunks")
        .execute(&database)
        .await
        .unwrap();
    settle(&mut actor, &mut receiver, "s").await;
    assert_eq!(stored(&actor, "s").await, [b'a'; LIMIT as usize]);
}

#[tokio::test]
async fn a_waiting_checkpoint_runs_without_the_writers_wake() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    print(&mut actor, "s", &[b'a'; 1_500]).await;
    tick(&mut actor, "s").await;
    while busy(&actor, "s") {
        let command = next_command(&mut receiver).await;
        if !matches!(command, ServerCommand::HistoryWriterReady { .. }) {
            actor.handle(command).await;
        }
    }
    assert_eq!(stored(&actor, "s").await.len(), LIMIT as usize);
}

#[tokio::test]
async fn an_immediate_checkpoint_takes_the_place_of_the_waiting_one() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    print(&mut actor, "s", &[b'a'; 1_500]).await;
    tick(&mut actor, "s").await;
    assert!(actor.sessions["s"].checkpoint_waits_for_history());
    // The write has ended, but its wake is not handled yet.
    let wake = next_command(&mut receiver).await;
    actor.immediate_checkpoint("s").await;
    assert!(actor.sessions["s"].checkpoint_job_active());
    assert!(!actor.sessions["s"].checkpoint_waits_for_history());
    actor.handle(wake).await;
    settle(&mut actor, &mut receiver, "s").await;
    assert_eq!(stored(&actor, "s").await.len(), LIMIT as usize);
}

#[tokio::test]
async fn the_snapshot_never_counts_output_that_is_not_stored_yet() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    actor.config.scrollback_bytes = 1_000_000;
    for _ in 0..5 {
        print(&mut actor, "s", &[b'a'; 700]).await;
        tick(&mut actor, "s").await;
        print(&mut actor, "s", b"arrives while the checkpoint waits").await;
        while !actor.sessions["s"].checkpoint_job_active() {
            let command = next_command(&mut receiver).await;
            actor.handle(command).await;
        }
        print(&mut actor, "s", b"arrives while the checkpoint runs").await;
        loop {
            let command = next_command(&mut receiver).await;
            if matches!(command, ServerCommand::CheckpointJobFinished { .. }) {
                let row = actor.store.read("s", usize::MAX).await.unwrap().unwrap();
                assert_eq!(row.output_stream_bytes, row.buffer.len() as u64);
                actor.handle(command).await;
                break;
            }
            actor.handle(command).await;
        }
        settle(&mut actor, &mut receiver, "s").await;
    }
}

#[tokio::test]
async fn a_program_keeps_printing_within_a_bound_while_a_checkpoint_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    actor.config.scrollback_bytes = 10_000_000;
    let (release, wait) = tokio::sync::oneshot::channel();
    let job = tokio::spawn(async move { wait.await.map_err(|error| error.to_string()) });
    let session = actor.sessions.get_mut("s").unwrap();
    assert!(session.begin_checkpoint_job(job));

    let mut printed = Vec::new();
    let mut accepted = 0;
    let held = loop {
        let chunk = vec![b'a' + accepted as u8; DURABLE_OUTPUT_BATCH_MAX_BYTES];
        printed.extend_from_slice(&chunk);
        let (handled, reader) = std::sync::mpsc::sync_channel(1);
        actor
            .handle(ServerCommand::Pty {
                session_id: "s".to_string(),
                event: PtyEvent::Output(chunk),
                handled,
            })
            .await;
        if reader.try_recv().is_err() {
            break reader;
        }
        accepted += 1;
        assert!(accepted < 8, "unstored output must stay bounded");
    };
    assert!(accepted > 1, "a running checkpoint must not stop a program");

    release.send(()).unwrap();
    tokio::task::yield_now().await;
    let id = "s".to_string();
    let generation = actor.sessions["s"].checkpoint_generation();
    actor.handle_checkpoint_tick(id, generation).await;
    settle(&mut actor, &mut receiver, "s").await;
    held.try_recv()
        .expect("the program continues once its output is with the writer");
    assert_eq!(stored(&actor, "s").await, printed);
}

#[tokio::test]
async fn a_checkpoint_asked_for_while_one_runs_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    print(&mut actor, "s", &[b'a'; 900]).await;
    tick(&mut actor, "s").await;
    while !actor.sessions["s"].checkpoint_job_active() {
        let command = next_command(&mut receiver).await;
        actor.handle(command).await;
    }
    actor.config.scrollback_bytes = 100;
    actor.immediate_checkpoint("s").await;
    settle(&mut actor, &mut receiver, "s").await;
    assert_eq!(stored(&actor, "s").await.len(), 100);
}

/// Storage that does not answer fills the writer's queue. The checkpoint
/// still waits for it, the program is paused at the bound, and nothing is
/// lost or reordered once storage answers again.
#[tokio::test]
async fn a_checkpoint_waits_for_slow_storage_with_a_full_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    actor.config.scrollback_bytes = 200_000;
    let database = database(&dir).await;
    let mut lock = database.acquire().await.unwrap();
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let mut printed = Vec::new();
    for part in 0..7_u8 {
        let chunk = [b'a' + part; DURABLE_OUTPUT_BATCH_MAX_BYTES];
        printed.extend_from_slice(&chunk);
        print(&mut actor, "s", &chunk).await;
    }
    tick(&mut actor, "s").await;
    assert!(actor.sessions["s"].checkpoint_waits_for_history());
    let (handled, reader) = std::sync::mpsc::sync_channel(1);
    let last = [b'z'; DURABLE_OUTPUT_BATCH_MAX_BYTES];
    printed.extend_from_slice(&last);
    actor
        .handle(ServerCommand::Pty {
            session_id: "s".to_string(),
            event: PtyEvent::Output(last.to_vec()),
            handled,
        })
        .await;
    assert!(reader.try_recv().is_err(), "the bound pauses the program");
    assert!(!actor.sessions["s"].checkpoint_job_active());

    sqlx::query("ROLLBACK").execute(&mut *lock).await.unwrap();
    settle(&mut actor, &mut receiver, "s").await;
    reader.try_recv().expect("the program continues");
    tick(&mut actor, "s").await;
    settle(&mut actor, &mut receiver, "s").await;
    assert_eq!(
        stored(&actor, "s").await,
        printed[printed.len() - 200_000..]
    );
}

#[tokio::test]
async fn a_host_that_dies_while_a_checkpoint_waits_leaves_readable_history() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    print(&mut actor, "s", &[b'a'; 1_500]).await;
    tick(&mut actor, "s").await;
    let _written = next_command(&mut receiver).await;
    print(&mut actor, "s", b"never stored").await;
    drop(actor);
    let store = crate::terminal_host::history_store::TerminalHostHistoryStore::open(dir.path())
        .await
        .unwrap();
    let row = store.read("s", LIMIT as usize).await.unwrap().unwrap();
    assert_eq!(row.buffer, [b'a'; LIMIT as usize]);
}

#[tokio::test]
async fn an_exit_while_a_checkpoint_waits_keeps_all_output() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    actor.config.scrollback_bytes = 1_000_000;
    print(&mut actor, "s", &[b'a'; 70_000]).await;
    tick(&mut actor, "s").await;
    print(&mut actor, "s", &[b'b'; 70_000]).await;
    print(&mut actor, "s", b"last words").await;
    actor
        .handle_pty_event("s".to_string(), PtyEvent::Exit(3))
        .await;
    while actor.sessions["s"].running() || busy(&actor, "s") {
        let command = next_command(&mut receiver).await;
        actor.handle(command).await;
    }
    let row = actor.store.read("s", usize::MAX).await.unwrap().unwrap();
    assert_eq!(row.exit_code, Some(3));
    assert_eq!(row.buffer.len(), 140_010);
    assert_eq!(row.output_stream_bytes, 140_010);
    assert!(row.buffer.ends_with(b"last words"));
}

#[tokio::test]
async fn a_session_can_be_removed_while_its_checkpoint_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    print(&mut actor, "s", &[b'a'; 1_500]).await;
    tick(&mut actor, "s").await;
    print(&mut actor, "s", b"more").await;
    actor.terminate_sessions(vec!["s".to_string()]).await;
    while actor.sessions.contains_key("s") {
        let command = next_command(&mut receiver).await;
        actor.handle(command).await;
    }
    assert!(actor.history_writers.is_empty());
    assert!(actor.store.read("s", 10).await.unwrap().is_none());
    while let Ok(command) = receiver.try_recv() {
        actor.handle(command).await;
    }
}

async fn check(
    actor: &mut ServerActor,
    receiver: &mut ServerInboxReceiver,
    expected: &mut Vec<u8>,
) {
    actor.immediate_checkpoint("s").await;
    settle(actor, receiver, "s").await;
    let limit = actor.config.scrollback_bytes as usize;
    expected.drain(..expected.len().saturating_sub(limit));
    assert_eq!(&stored(actor, "s").await, expected);
}

/// Every mix of output, due and immediate checkpoints, limit changes and
/// restarts leaves exactly the newest bytes that fit in the limit.
#[tokio::test]
async fn stored_history_is_the_newest_output_within_the_limit() {
    for seed in 1..=12_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut random = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % below
        };
        let dir = tempfile::tempdir().unwrap();
        let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
        let mut expected = Vec::<u8>::new();
        let mut next = 0_u8;
        for _ in 0..60 {
            match random(10) {
                0..=4 => {
                    let chunk: Vec<u8> = (0..=random(900))
                        .map(|_| {
                            next = next.wrapping_add(1);
                            next
                        })
                        .collect();
                    expected.extend_from_slice(&chunk);
                    print(&mut actor, "s", &chunk).await;
                }
                5 | 6 => tick(&mut actor, "s").await,
                7 => actor.immediate_checkpoint("s").await,
                step => {
                    check(&mut actor, &mut receiver, &mut expected).await;
                    if step == 8 {
                        actor.config.scrollback_bytes = 1 + random(3_000);
                    } else {
                        // A new host continues after the stored sequence.
                        let sequence = actor.store.next_output_sequence("s").await.unwrap();
                        let mut session = Session::driver_test_stub("s", 80, 24);
                        session.set_durable_output_sequence_for_test(sequence);
                        actor.sessions.insert("s".to_string(), session);
                        actor.history_writers.clear();
                    }
                    check(&mut actor, &mut receiver, &mut expected).await;
                }
            }
        }
    }
}

/// More output than the writer's queue holds may wait for a checkpoint. An
/// exit is handled once all of it is stored, because removing the terminal
/// fails while a write is pending and nothing would try again.
#[tokio::test]
async fn an_exit_waits_for_output_beyond_the_writers_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (mut actor, mut receiver) = actor_with_sessions(&dir, &["s"]).await;
    actor.config.scrollback_bytes = 10_000_000;
    let (release, wait) = tokio::sync::oneshot::channel();
    let job = tokio::spawn(async move { wait.await.map_err(|error| error.to_string()) });
    assert!(actor
        .sessions
        .get_mut("s")
        .unwrap()
        .begin_checkpoint_job(job));
    for part in 0..8_u8 {
        print(
            &mut actor,
            "s",
            &[b'a' + part; DURABLE_OUTPUT_BATCH_MAX_BYTES],
        )
        .await;
    }
    actor
        .handle_pty_event("s".to_string(), PtyEvent::Exit(0))
        .await;
    release.send(()).unwrap();
    tokio::task::yield_now().await;
    let generation = actor.sessions["s"].checkpoint_generation();
    actor
        .handle_checkpoint_tick("s".to_string(), generation)
        .await;
    while actor.sessions["s"].running() {
        let command = next_command(&mut receiver).await;
        actor.handle(command).await;
    }
    assert_eq!(actor.sessions["s"].durable_output_batch_len(), 0);
    assert!(actor
        .history_writers
        .get("s")
        .is_none_or(|writer| writer.pending_len() == 0));
    settle(&mut actor, &mut receiver, "s").await;
    assert_eq!(
        stored(&actor, "s").await.len(),
        8 * DURABLE_OUTPUT_BATCH_MAX_BYTES
    );
}
