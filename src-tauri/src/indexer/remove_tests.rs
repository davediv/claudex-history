//! Removing a session and restoring it (FEAT-P2-006): it leaves the index
//! and the archive with its subagents, stays out through rescans, relaunches
//! and rebuilds, and comes back from its source file (D-20, D-51, D-108).

use std::fs;

use super::*;
use crate::reader::{claude, codex};
use crate::test_support::{Corpus, fixtures, snapshot, stores_at, temp_index};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
const SUBAGENTS: [&str; 2] = ["ac0ffee0000000001", "ac0ffee0000000002"];
const ROLLOUT: &str = "c0de0000-0000-7000-8000-000000000009";

fn run(index: &mut Index, stores: &[Store]) {
    index_stores(index, stores, |_| {}).unwrap();
}

fn indexed(index: &Index, source: &Source, id: &str) -> bool {
    index.session(source, id).unwrap().is_some()
}

#[test]
fn a_removed_session_leaves_the_index_and_the_archive_with_its_subagents() {
    let claude_store = fixtures().join("claude");
    let codex_store = fixtures().join("codex");
    let stores = stores_at(&claude_store, &codex_store);
    let before = [snapshot(&claude_store), snapshot(&codex_store)];
    let (_data, mut index) = temp_index();
    run(&mut index, &stores);
    let archive = Archive::in_data_dir(index.data_dir());
    assert!(archive.has(&claude::SOURCE, MAIN));

    let removed = index
        .remove_session(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    assert_eq!(removed, [MAIN, SUBAGENTS[0], SUBAGENTS[1]]);
    for id in &removed {
        archive.remove(&claude::SOURCE, id).unwrap();
        assert!(!indexed(&index, &claude::SOURCE, id));
        assert!(!archive.has(&claude::SOURCE, id));
    }
    assert_eq!(
        [snapshot(&claude_store), snapshot(&codex_store)],
        before,
        "the vendor's files are untouched (D-20)"
    );
    assert_eq!(index.remove_session(&claude::SOURCE, "nope").unwrap(), None);
}

#[test]
fn a_rescan_a_relaunch_and_a_rebuild_do_not_bring_a_removed_session_back() {
    let corpus = Corpus::new();
    let (data, mut index) = corpus.indexed();
    index
        .remove_session(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    index
        .remove_session(&codex::SOURCE, ROLLOUT)
        .unwrap()
        .unwrap();

    run(&mut index, &corpus.stores());
    drop(index);
    let mut index = Index::open_in(data.path()).unwrap();
    run(&mut index, &corpus.stores());
    index.reread_all().unwrap();
    run(&mut index, &corpus.stores());

    let archive = Archive::in_data_dir(data.path());
    for (source, id) in [
        (claude::SOURCE, MAIN),
        (claude::SOURCE, SUBAGENTS[0]),
        (codex::SOURCE, ROLLOUT),
    ] {
        assert!(!indexed(&index, &source, id), "{id} stays out");
        let _ = archive.remove(&source, id);
    }
    // A run after the copies are gone does not copy them again.
    run(&mut index, &corpus.stores());
    assert!(!archive.has(&claude::SOURCE, MAIN));
}

#[test]
fn removed_sessions_are_listed_and_restored_from_their_source_files() {
    let corpus = Corpus::new();
    let (data, mut index) = corpus.indexed();
    index
        .remove_session(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    let listed = index.removed_sessions().unwrap();
    assert_eq!(listed.len(), 1, "its subagents go with it, unlisted");
    let entry = &listed[0];
    assert_eq!((entry.source.id(), entry.id.as_str()), ("claudeCode", MAIN));
    assert_eq!(entry.title.as_deref(), Some("Fix search ranking"));
    assert!(entry.last_active.is_some() && entry.removed_at.is_some());
    assert!(entry.restorable);

    assert!(index.restore_session(&claude::SOURCE, MAIN).unwrap());
    run(&mut index, &corpus.stores());
    assert!(index.removed_sessions().unwrap().is_empty());
    for id in [MAIN, SUBAGENTS[0], SUBAGENTS[1]] {
        assert!(indexed(&index, &claude::SOURCE, id), "{id} is back");
        assert!(Archive::in_data_dir(data.path()).has(&claude::SOURCE, id));
    }
    assert!(!index.restore_session(&claude::SOURCE, MAIN).unwrap());
}

#[test]
fn a_removed_session_whose_source_is_gone_cannot_be_restored() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let rollout = corpus
        .codex()
        .join("sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl");
    fs::remove_file(rollout).unwrap();
    run(&mut index, &corpus.stores());
    let state = index
        .session(&codex::SOURCE, ROLLOUT)
        .unwrap()
        .unwrap()
        .state;
    assert_eq!(state, SessionState::SourceDeleted);

    index
        .remove_session(&codex::SOURCE, ROLLOUT)
        .unwrap()
        .unwrap();
    let listed = index.removed_sessions().unwrap();
    assert!(!listed[0].restorable, "its file is gone (D-108)");
}
