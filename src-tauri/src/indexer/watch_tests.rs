//! Keeping the library current while the app runs (FEAT-P2-002): the
//! service watching copies of the fixture stores, and runs over files that
//! change under them (D-46, D-94).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::Manager;
use tauri::test::MockRuntime;

use super::watch::{self, WatchConfig};
use super::*;
use crate::db::ArchiveState;
use crate::reader::{claude, codex};
use crate::test_support::{
    Corpus, GENERATED_PROJECT, mock_app, stores_at, until, write_claude_session,
};

const PLAIN_ROLLOUT: &str = "c0de0000-0000-7000-8000-000000000009";
const ROLLOUT_NAME: &str = "rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl";

/// The rest of the plain rollout's unfinished last line: the person's
/// prompt, "half-written".
const ROLLOUT_REST: &str = "ten\"}]}}\n";

/// A complete record a Codex rollout can gain: the agent saying `text` at
/// `time`.
fn agent_line(time: &str, text: &str) -> String {
    format!(
        "{}\n",
        json!({
            "timestamp": time,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": text }]
            }
        })
    )
}

fn append(path: &Path, text: &str) {
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

fn rollout(corpus: &Corpus) -> PathBuf {
    corpus
        .codex()
        .join("sessions/2026/11/26")
        .join(ROLLOUT_NAME)
}

/// Paces the service quickly, so the tests need not wait on it.
fn quick() -> WatchConfig {
    WatchConfig {
        debounce: Duration::from_millis(50),
        heartbeat: Duration::from_millis(200),
        run: RunOptions {
            copy_after: Duration::ZERO,
            grace: Duration::from_millis(300),
        },
    }
}

/// The service watching `corpus`, indexing into `data`.
struct Watched {
    app: tauri::App<MockRuntime>,
    service: Option<JoinHandle<()>>,
}

impl Watched {
    fn start(corpus: &Corpus, data: &Path) -> Self {
        let app = mock_app();
        app.manage(Indexing::default());
        let (claude, codex) = (corpus.claude(), corpus.codex());
        let service = watch::start(
            app.handle(),
            data.to_owned(),
            move || stores_at(&claude, &codex),
            quick(),
        )
        .unwrap();
        Self {
            app,
            service: Some(service),
        }
    }

    fn status(&self) -> IndexStatus {
        self.app.state::<Indexing>().status()
    }

    /// Waits for a finished run.
    fn settled(&self) {
        until(Duration::from_secs(20), || {
            let status = self.status();
            !status.running && status.last_run.is_some()
        })
        .expect("a run finishes");
    }

    /// Pauses or resumes indexing as the settings screen does.
    fn set_paused(&self, data: &Path, paused: bool) {
        let mut index = Index::open_in(data).unwrap();
        let changes = json!({ "indexingPaused": paused });
        let settings = index.update_settings(changes.as_object().unwrap()).unwrap();
        follow_settings(self.app.handle(), &settings);
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.app.state::<Indexing>().stop();
        if let Some(service) = self.service.take() {
            let _ = service.join();
        }
    }
}

#[test]
fn a_new_session_file_is_in_the_library_within_five_seconds_without_a_restart() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    let data = tempfile::tempdir().unwrap();
    let watched = Watched::start(&corpus, data.path());
    watched.settled();

    let id = "c1a0de00-0000-4000-8000-0000000000aa";
    let file = corpus
        .claude()
        .join("projects")
        .join(GENERATED_PROJECT)
        .join(format!("{id}.jsonl"));
    write_claude_session(&file, 64 * 1024);
    let index = Index::open_in(data.path()).unwrap();
    let took = until(Duration::from_secs(5), || {
        index.session(&claude::SOURCE, id).unwrap().is_some()
    });
    assert!(took.is_some(), "listed within 5 seconds");
}

#[test]
fn a_message_appended_while_watched_is_read_on_from_its_offset_and_archived_again() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    let data = tempfile::tempdir().unwrap();
    let watched = Watched::start(&corpus, data.path());
    watched.settled();
    let index = Index::open_in(data.path()).unwrap();
    let before = index.read_states(&codex::SOURCE).unwrap()[PLAIN_ROLLOUT].clone();
    let session = || {
        index
            .session(&codex::SOURCE, PLAIN_ROLLOUT)
            .unwrap()
            .unwrap()
    };
    let was_active = session().session.last_active;

    append(&rollout(&corpus), ROLLOUT_REST);
    until(Duration::from_secs(5), || {
        index.read_states(&codex::SOURCE).unwrap()[PLAIN_ROLLOUT].archive_state()
            == Some(ArchiveState::Current)
            && session().session.last_active != was_active
    })
    .expect("read and archived again");

    let after = index.read_states(&codex::SOURCE).unwrap()[PLAIN_ROLLOUT].clone();
    assert!(after.position.offset > before.position.offset);
    let summary = watched.status().last_run.unwrap();
    assert_eq!((summary.resumed, summary.read), (1, 0), "read on, not over");
    let newest = index
        .session_page(
            crate::db::SessionFilter::Everything,
            None,
            0,
            1,
            &Default::default(),
        )
        .unwrap();
    assert_eq!(newest.rows[0].id, PLAIN_ROLLOUT, "it moves to the top");
}

#[test]
fn an_unfinished_last_line_waits_and_is_read_once_when_complete_while_watching() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index_with_corpus(&corpus);
    let row = index
        .session_row(&codex::SOURCE, PLAIN_ROLLOUT)
        .unwrap()
        .unwrap();
    let count = |index: &Index| index.messages(row).unwrap().len();
    let messages = count(&index);

    let run = |index: &mut Index| {
        index_stores(index, &corpus.stores(), |_| {}).unwrap();
        count(index)
    };
    // The rollout ends in a line still being written.
    assert_eq!(run(&mut index), messages, "the unfinished line waits");
    append(&rollout(&corpus), ROLLOUT_REST);
    assert_eq!(run(&mut index), messages + 1, "read once complete");
    assert_eq!(run(&mut index), messages + 1, "and only once");

    let line = agent_line("2026-11-30T09:00:00.000Z", "Written in two parts.");
    let (head, tail) = line.split_at(line.len() / 2);
    append(&rollout(&corpus), head);
    assert_eq!(run(&mut index), messages + 1);
    append(&rollout(&corpus), tail);
    assert_eq!(run(&mut index), messages + 2);
    assert_eq!(run(&mut index), messages + 2);
}

#[test]
fn a_rollout_compressed_or_moved_to_the_archived_folder_while_watched_stays_one_unmarked_session() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index_with_corpus(&corpus);
    let options = RunOptions {
        copy_after: Duration::ZERO,
        grace: Duration::from_secs(60),
    };
    let mut memory = Memory::default();
    let mut run = |index: &mut Index| {
        index_run(
            index,
            &corpus.stores().iter().collect::<Vec<_>>(),
            options,
            &mut memory,
            &|| false,
            |_| {},
        )
        .unwrap()
    };
    let sessions = |index: &Index| index.read_states(&codex::SOURCE).unwrap().len();
    let count = sessions(&index);

    // Compressed: the plain file gives way to a .jsonl.zst.
    let plain = rollout(&corpus);
    let compressed = PathBuf::from(format!("{}.zst", plain.display()));
    fs::write(
        &compressed,
        zstd::encode_all(fs::read(&plain).unwrap().as_slice(), 3).unwrap(),
    )
    .unwrap();
    fs::remove_file(&plain).unwrap();
    run(&mut index);
    // Archived: moved into the archived folder.
    let archived = corpus
        .codex()
        .join("archived_sessions")
        .join(format!("{ROLLOUT_NAME}.zst"));
    fs::rename(&compressed, &archived).unwrap();
    let outcome = run(&mut index);

    assert_eq!(sessions(&index), count, "still one session");
    let state = index.read_states(&codex::SOURCE).unwrap()[PLAIN_ROLLOUT].clone();
    assert_eq!(
        state.state,
        SessionState::SourcePresent,
        "never marked deleted"
    );
    assert_eq!(state.file.unwrap().path, archived.to_string_lossy());
    assert_eq!(outcome.next, None, "nothing is missing");
}

#[test]
fn a_file_missing_for_less_than_the_grace_is_looked_for_again_before_anything_changes() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index_with_corpus(&corpus);
    let grace = Duration::from_millis(300);
    let options = RunOptions {
        copy_after: Duration::ZERO,
        grace,
    };
    let mut memory = Memory::default();
    let mut run = |index: &mut Index| {
        index_run(
            index,
            &corpus.stores().iter().collect::<Vec<_>>(),
            options,
            &mut memory,
            &|| false,
            |_| {},
        )
        .unwrap()
    };
    let state = |index: &Index| index.read_states(&codex::SOURCE).unwrap()[PLAIN_ROLLOUT].state;
    let file = rollout(&corpus);
    let aside = corpus.codex().join("aside");

    // Briefly gone, then back: nothing changes.
    fs::rename(&file, &aside).unwrap();
    let outcome = run(&mut index);
    assert_eq!(state(&index), SessionState::SourcePresent);
    let due = outcome.next.expect("a run to look again is due");
    assert!(due <= Instant::now() + grace);
    fs::rename(&aside, &file).unwrap();
    assert_eq!(run(&mut index).next, None);
    assert_eq!(state(&index), SessionState::SourcePresent);

    // Gone past the grace: the session has lost its source.
    fs::rename(&file, &aside).unwrap();
    run(&mut index);
    assert_eq!(state(&index), SessionState::SourcePresent);
    std::thread::sleep(grace);
    run(&mut index);
    assert_eq!(state(&index), SessionState::SourceDeleted);
}

#[test]
fn pausing_stops_reading_within_a_second_and_holds_across_a_relaunch_until_resumed() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    // Enough sessions that a run takes a while.
    let project = corpus.claude().join("projects").join(GENERATED_PROJECT);
    for n in 0..120 {
        let id = format!("c1a0de00-0000-4000-8000-1000000{n:05}");
        write_claude_session(&project.join(format!("{id}.jsonl")), 256 * 1024);
    }
    let data = tempfile::tempdir().unwrap();
    let watched = Watched::start(&corpus, data.path());
    until(Duration::from_secs(10), || {
        watched
            .status()
            .progress
            .is_some_and(|progress| progress.done > 2)
    })
    .expect("the run gets going");

    watched.set_paused(data.path(), true);
    let stopped =
        until(Duration::from_secs(5), || !watched.status().running).expect("reading stops");
    assert!(
        stopped < Duration::from_secs(1),
        "within a second: {stopped:?}"
    );
    let status = watched.status();
    assert!(status.paused);
    let progress = status.progress.clone().unwrap();
    assert!(
        progress.total.is_some_and(|total| progress.done < total),
        "it stopped short"
    );
    std::thread::sleep(Duration::from_millis(400));
    assert!(!watched.status().running, "and stays stopped");
    drop(watched);

    // Relaunched, it stays paused: nothing is read.
    let relaunched = Watched::start(&corpus, data.path());
    std::thread::sleep(Duration::from_millis(500));
    let status = relaunched.status();
    assert!(status.paused && !status.running);
    assert_eq!(status.last_run, None);

    relaunched.set_paused(data.path(), false);
    relaunched.settled();
    let status = relaunched.status();
    assert!(!status.paused);
    assert_eq!(status.last_run.unwrap().sessions, 21 + 120);
}

#[test]
fn a_store_that_is_missing_is_reported_while_the_other_is_watched() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    fs::remove_dir_all(corpus.codex()).unwrap();
    let data = tempfile::tempdir().unwrap();
    let watched = Watched::start(&corpus, data.path());
    watched.settled();
    let states: Vec<_> = watched
        .status()
        .stores
        .iter()
        .map(|store| (store.name.clone(), store.state))
        .collect();
    assert_eq!(
        states,
        [
            ("Claude Code".to_owned(), crate::db::StoreState::Found),
            ("Codex".to_owned(), crate::db::StoreState::Missing)
        ]
    );
}

/// A new index in a temporary data folder, holding `corpus` indexed whole.
fn temp_index_with_corpus(corpus: &Corpus) -> (tempfile::TempDir, Index) {
    let (data, mut index) = crate::test_support::temp_index();
    crate::test_support::run(&mut index, &corpus.stores());
    (data, index)
}

#[test]
fn a_change_to_the_library_stops_a_run_at_its_next_session_and_refreshes_the_lists() {
    let app = mock_app();
    app.manage(Indexing::default());
    let indexing = app.state::<Indexing>();
    let turns = indexing.turns();
    assert!(turns.next().is_some(), "a run reads session after session");

    indexing.change(app.handle(), || ());
    assert!(
        turns.next().is_none(),
        "the run stops: it read the library as it was before"
    );
    assert!(indexing.turns().next().is_some(), "the next run goes on");
    assert_eq!(indexing.status().revision, 1, "the lists fetch again");

    // Paused, a run stops too, and the lists still follow a change.
    indexing
        .paused
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(indexing.turns().next().is_none());
    indexing.change(app.handle(), || ());
    assert_eq!(indexing.status().revision, 2);
}
