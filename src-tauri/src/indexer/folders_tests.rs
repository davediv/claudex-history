//! Folders the person added beside the stores (FEAT-P2-003): read like a
//! store, each session kept once, watched, and never written (D-67, D-75).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;
use tauri::Manager;

use super::stores::extra_stores;
use super::watch::{self, WatchConfig};
use super::*;
use crate::reader::codex;
use crate::test_support::{Corpus, fixtures, mock_app, snapshot, stores_at};

const KNOWN: &str = "c0de0000-0000-7000-8000-000000000009";
const KNOWN_NAME: &str = "rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl";
const NEW: &str = "c0de0000-0000-7000-8000-0000000000aa";

/// A flat folder of Codex rollouts: a copy of one the stores hold, and one
/// they do not.
fn flat_backup() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let known = fixtures()
        .join("codex/sessions/2026/11/26")
        .join(KNOWN_NAME);
    fs::copy(&known, folder.path().join(KNOWN_NAME)).unwrap();
    add_rollout(folder.path(), NEW);
    folder
}

/// Writes a copy of the known rollout into `folder` as the session `id`.
fn add_rollout(folder: &Path, id: &str) -> PathBuf {
    let known = fixtures()
        .join("codex/sessions/2026/11/26")
        .join(KNOWN_NAME);
    let text = fs::read_to_string(known).unwrap().replace(KNOWN, id);
    let path = folder.join(format!("rollout-2026-11-28T10-00-00-{id}.jsonl"));
    fs::write(&path, text).unwrap();
    path
}

fn with_folder(corpus: &Corpus, folder: &Path) -> Vec<Store> {
    let mut stores = corpus.stores();
    stores.extend(extra_stores(folder));
    stores
}

fn codex_ids(index: &Index) -> Vec<String> {
    let mut ids: Vec<String> = index
        .read_states(&codex::SOURCE)
        .unwrap()
        .into_keys()
        .collect();
    ids.sort();
    ids
}

#[test]
fn an_extra_folder_adds_only_the_sessions_the_library_does_not_hold() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let before = codex_ids(&index);
    let backup = flat_backup();

    index_stores(&mut index, &with_folder(&corpus, backup.path()), |_| {}).unwrap();
    let after = codex_ids(&index);
    assert_eq!(
        after.len(),
        before.len() + 1,
        "only the unknown session is added"
    );
    assert!(after.contains(&NEW.to_owned()));
    let report = index
        .read_states(&codex::SOURCE)
        .unwrap()
        .into_values()
        .count();
    assert_eq!(report, after.len(), "each session once (D-75)");
}

#[test]
fn files_in_an_extra_folder_are_never_changed() {
    let corpus = Corpus::new();
    let backup = flat_backup();
    let before = snapshot(backup.path());
    let (_data, mut index) = corpus.indexed();
    index_stores(&mut index, &with_folder(&corpus, backup.path()), |_| {}).unwrap();
    index_stores(&mut index, &with_folder(&corpus, backup.path()), |_| {}).unwrap();
    assert_eq!(snapshot(backup.path()), before, "NFR-01");
}

#[test]
fn removing_an_extra_folder_keeps_its_sessions_marked_source_deleted() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let backup = flat_backup();
    index_stores(&mut index, &with_folder(&corpus, backup.path()), |_| {}).unwrap();

    // The folder is taken out of the list: only the stores are read.
    index_stores(&mut index, &corpus.stores(), |_| {}).unwrap();
    let new = index.session(&codex::SOURCE, NEW).unwrap().unwrap();
    assert_eq!(new.state, SessionState::SourceDeleted);
    let known = index.session(&codex::SOURCE, KNOWN).unwrap().unwrap();
    assert_eq!(
        known.state,
        SessionState::SourcePresent,
        "the store still has it"
    );
}

#[test]
fn an_extra_folder_is_watched_so_a_session_added_to_it_later_appears() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    let data = tempfile::tempdir().unwrap();
    let backup = tempfile::tempdir().unwrap();
    // The folder is in the settings before the app starts, with nothing in
    // it yet.
    let mut index = Index::open_in(data.path()).unwrap();
    let folders = json!({ "extraFolders": [backup.path()] });
    index.update_settings(folders.as_object().unwrap()).unwrap();

    let app = mock_app();
    app.manage(Indexing::default());
    let (claude, codex_store) = (corpus.claude(), corpus.codex());
    let config = WatchConfig {
        debounce: Duration::from_millis(50),
        heartbeat: Duration::from_millis(200),
        ..WatchConfig::default()
    };
    let service = watch::start(
        app.handle(),
        data.path().to_owned(),
        move || stores_at(&claude, &codex_store),
        config,
    )
    .unwrap();
    let wait_for = |done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) && !done() {
            std::thread::sleep(Duration::from_millis(20));
        }
        done()
    };
    assert!(wait_for(&|| app
        .state::<Indexing>()
        .status()
        .last_run
        .is_some()));

    add_rollout(backup.path(), NEW);
    let started = Instant::now();
    assert!(
        wait_for(&|| index.session(&codex::SOURCE, NEW).unwrap().is_some()),
        "picked up without a restart"
    );
    assert!(started.elapsed() < Duration::from_secs(5));

    app.state::<Indexing>().stop();
    service.join().unwrap();
}
