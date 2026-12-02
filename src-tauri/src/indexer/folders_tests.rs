//! Folders the person added beside the stores (FEAT-P2-003): read like a
//! store, each session kept once, watched, and never written (D-67, D-75).

use std::path::Path;
use std::time::Duration;

use serde_json::json;

use super::stores::extra_stores;
use super::*;
use crate::reader::codex;
use crate::test_support::{
    BACKUP_ROLLOUT, Corpus, PLAIN_ROLLOUT, Watched, add_rollout, flat_backup, snapshot, until,
};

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
    assert!(after.contains(&BACKUP_ROLLOUT.to_owned()));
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
    crate::test_support::run(&mut index, &corpus.stores());
    let new = index
        .session(&codex::SOURCE, BACKUP_ROLLOUT)
        .unwrap()
        .unwrap();
    assert_eq!(new.state, SessionState::SourceDeleted);
    let known = index
        .session(&codex::SOURCE, PLAIN_ROLLOUT)
        .unwrap()
        .unwrap();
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

    let watched = Watched::start(&corpus, data.path());
    watched.settled();

    add_rollout(backup.path(), BACKUP_ROLLOUT);
    let took = until(Duration::from_secs(10), || {
        index
            .session(&codex::SOURCE, BACKUP_ROLLOUT)
            .unwrap()
            .is_some()
    })
    .expect("picked up without a restart");
    assert!(took < Duration::from_secs(5), "{took:?}");
}
