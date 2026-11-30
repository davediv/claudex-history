//! Archiving while indexing (FEAT-P2-001): every session copied as it is
//! read, copied again as it grows, and kept, marked source deleted, once its
//! file is gone (D-22, D-50, D-86).

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::json;

use super::*;
use crate::db::{ArchiveState, SessionFilter};
use crate::reader::claude;
use crate::reader::codex;
use crate::test_support::{Corpus, fixtures, snapshot, stores_at, temp_index};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
const SUBAGENT: &str = "ac0ffee0000000001";
const PLAIN_ROLLOUT: &str = "c0de0000-0000-7000-8000-000000000009";

fn run(index: &mut Index, stores: &[Store]) -> IndexSummary {
    index_stores(index, stores, |_| {}).unwrap()
}

fn archive_of(index: &Index) -> Archive {
    Archive::in_data_dir(index.data_dir())
}

fn set_archive(index: &mut Index, enabled: bool) {
    let changes = json!({ "archiveEnabled": enabled });
    index.update_settings(changes.as_object().unwrap()).unwrap();
}

fn state_of(index: &Index, source: &Source, id: &str) -> ReadState {
    index.read_states(source).unwrap().remove(id).unwrap()
}

/// Every file under `root`, by its path inside it.
fn files_under(root: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                found.insert(path.strip_prefix(root).unwrap().to_owned());
            }
        }
    }
    found
}

#[test]
fn every_session_is_archived_byte_for_byte_with_its_subagents_metadata_and_tool_results() {
    let corpus = Corpus::new();
    let (_data, index) = corpus.indexed();
    let archive = archive_of(&index);
    let unpacked = tempfile::tempdir().unwrap();

    for (source, store) in [
        (claude::SOURCE, corpus.claude()),
        (codex::SOURCE, corpus.codex()),
    ] {
        let into = unpacked.path().join(source.id());
        let states = index.read_states(&source).unwrap();
        assert!(!states.is_empty());
        for (id, state) in &states {
            assert_eq!(
                state.archive_state(),
                Some(ArchiveState::Current),
                "{id} is archived as it is"
            );
            for path in archive.extract(&source, id, &into).unwrap() {
                let inside = path.strip_prefix(&into).unwrap();
                assert_eq!(
                    fs::read(&path).unwrap(),
                    fs::read(store.join(inside)).unwrap(),
                    "{} decompresses to its source's bytes",
                    inside.display()
                );
            }
        }
    }

    // Every Claude Code file a session reads is in some copy: transcripts,
    // subagent transcripts and their metadata, and stored tool results.
    let claude = corpus.claude().join("projects");
    assert_eq!(
        files_under(&unpacked.path().join("claudeCode/projects")),
        files_under(&claude)
    );
    let main = archive
        .extract(&claude::SOURCE, MAIN, &unpacked.path().join("main"))
        .unwrap();
    assert!(main.iter().any(|path| path.ends_with(
        "c1a0de00-0000-4000-8000-000000000001/tool-results/toolu_01FX01000000000000000013.txt"
    )));
    assert!(
        main.iter()
            .all(|path| !path.to_string_lossy().contains("/subagents/")),
        "a subagent is a session of its own, with a copy of its own"
    );
    let subagent = archive
        .extract(&claude::SOURCE, SUBAGENT, &unpacked.path().join("subagent"))
        .unwrap();
    assert_eq!(subagent.len(), 2, "its transcript and its metadata");
    assert!(subagent[1].ends_with("agent-ac0ffee0000000001.meta.json"));
}

#[test]
fn the_archive_size_is_known_per_source() {
    let corpus = Corpus::new();
    let (_data, index) = corpus.indexed();
    let sizes = archive_of(&index).sizes().unwrap();
    assert_eq!(
        sizes.keys().map(String::as_str).collect::<Vec<_>>(),
        ["claudeCode", "codex"]
    );
    assert!(sizes.values().all(|size| *size > 0));
}

#[test]
fn a_session_that_grows_is_archived_again_and_its_copy_tracked_as_current_or_behind() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let archive = archive_of(&index);
    let rollout = corpus
        .codex()
        .join("sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl");
    let line = "{\"timestamp\":\"2026-11-26T12:30:00.000Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"agent_message\",\"message\":\"Archived again.\"}}\n";

    // With copying paused, the grown file is read on but its copy is behind.
    set_archive(&mut index, false);
    OpenOptions::new()
        .append(true)
        .open(&rollout)
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    run(&mut index, &corpus.stores());
    assert_eq!(
        state_of(&index, &codex::SOURCE, PLAIN_ROLLOUT).archive_state(),
        Some(ArchiveState::Behind)
    );

    set_archive(&mut index, true);
    let summary = run(&mut index, &corpus.stores());
    assert_eq!(summary.read + summary.resumed, 0, "nothing new to read");
    assert_eq!(
        state_of(&index, &codex::SOURCE, PLAIN_ROLLOUT).archive_state(),
        Some(ArchiveState::Current)
    );
    let out = tempfile::tempdir().unwrap();
    let copy = archive
        .extract(&codex::SOURCE, PLAIN_ROLLOUT, out.path())
        .unwrap();
    assert_eq!(fs::read(&copy[0]).unwrap(), fs::read(&rollout).unwrap());
    assert!(
        String::from_utf8(fs::read(&copy[0]).unwrap())
            .unwrap()
            .ends_with(line)
    );
}

#[test]
fn a_session_whose_source_is_deleted_stays_archived_marked_and_reads_as_before() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let row = index.session_row(&claude::SOURCE, MAIN).unwrap().unwrap();
    let messages = index.messages(row).unwrap();
    let page = |index: &Index| index.transcript_page(&claude::SOURCE, MAIN, true, 0, 500);
    let before = page(&index).unwrap();

    // The vendor deletes the session: its transcript and its folder.
    let project = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app");
    fs::remove_file(project.join(format!("{MAIN}.jsonl"))).unwrap();
    fs::remove_dir_all(project.join(MAIN)).unwrap();
    run(&mut index, &corpus.stores());

    let stored = index.session(&claude::SOURCE, MAIN).unwrap().unwrap();
    assert_eq!(stored.state, SessionState::SourceDeleted);
    assert_eq!(index.messages(row).unwrap(), messages, "NFR-09");
    assert_eq!(page(&index).unwrap(), before);
    let subagent = index.session(&claude::SOURCE, SUBAGENT).unwrap().unwrap();
    assert_eq!(subagent.state, SessionState::SourceDeleted);
    assert!(archive_of(&index).has(&claude::SOURCE, MAIN));

    let listed = index
        .session_page(SessionFilter::Everything, None, 0, 500, &Default::default())
        .unwrap();
    let marked: Vec<_> = listed
        .rows
        .iter()
        .filter(|row| row.state == SessionState::SourceDeleted)
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(marked, [MAIN], "the list row carries the mark");
    let detail = index
        .session_detail(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    assert_eq!(
        detail.state,
        SessionState::SourceDeleted,
        "so does the header"
    );

    // Deleted again, nothing changes; restored, the mark goes.
    run(&mut index, &corpus.stores());
    assert_eq!(index.messages(row).unwrap(), messages);
    let fresh = Corpus::new();
    crate::test_support::copy_tree(
        &fresh
            .claude()
            .join("projects/-tmp-claudex-fixtures-quartz-app"),
        &project,
    );
    run(&mut index, &corpus.stores());
    let stored = index.session(&claude::SOURCE, MAIN).unwrap().unwrap();
    assert_eq!(stored.state, SessionState::SourcePresent);
}

#[test]
fn with_the_archive_off_nothing_is_copied_and_a_session_whose_source_goes_leaves_the_index() {
    let corpus = Corpus::new();
    let (data, mut index) = temp_index();
    set_archive(&mut index, false);
    crate::test_support::fixture_repos();
    run(&mut index, &corpus.stores());
    assert!(
        !data.path().join(crate::archive::FOLDER).exists()
            || archive_of(&index)
                .sizes()
                .unwrap()
                .values()
                .all(|size| *size == 0),
        "no copy is written while the archive is off"
    );

    let rollout = corpus
        .codex()
        .join("sessions/2026/11/26/rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl");
    fs::remove_file(rollout).unwrap();
    run(&mut index, &corpus.stores());
    assert_eq!(index.session(&codex::SOURCE, PLAIN_ROLLOUT).unwrap(), None);
    assert!(index.session(&claude::SOURCE, MAIN).unwrap().is_some());
}

#[test]
fn a_store_that_cannot_be_listed_marks_none_of_its_sessions_deleted() {
    use std::os::unix::fs::PermissionsExt;

    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    // Codex's sessions folder cannot be read this run.
    let sessions = corpus.codex().join("sessions");
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o000)).unwrap();
    let summary = run(&mut index, &corpus.stores());
    fs::set_permissions(&sessions, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(summary.sessions > 0, "Claude Code's store is still read");
    let states = index.read_states(&codex::SOURCE).unwrap();
    assert!(
        states
            .values()
            .all(|state| state.state == SessionState::SourcePresent),
        "a store that could not be listed says nothing about its files"
    );
}

#[test]
fn archiving_leaves_every_file_in_the_fixture_stores_as_it_was() {
    let claude = fixtures().join("claude");
    let codex = fixtures().join("codex");
    let before = [snapshot(&claude), snapshot(&codex)];
    let (_data, mut index) = temp_index();
    let stores = stores_at(&claude, &codex);
    run(&mut index, &stores);
    assert!(archive_of(&index).has(&claude::SOURCE, MAIN));
    run(&mut index, &stores);
    assert_eq!([snapshot(&claude), snapshot(&codex)], before, "NFR-01");
}
