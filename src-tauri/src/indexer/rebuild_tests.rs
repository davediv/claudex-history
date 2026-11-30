//! Rebuilding the index from the archive and the stores (FEAT-P2-004), and
//! reading again what an older reader read (D-50, D-93, NFR-10).

use std::cell::Cell;
use std::fs;
use std::path::Path;

use serde_json::json;

use super::*;
use crate::model::{Message, MessageKind, Unrecognised, UnrecognisedReason};
use crate::reader::{Translation, claude};
use crate::test_support::{Corpus, fixture_repos, temp_index};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
const SUBAGENT: &str = "ac0ffee0000000001";

fn run(index: &mut Index, stores: &[Store]) -> IndexSummary {
    index_stores(index, stores, |_| {}).unwrap()
}

/// A session as [`dump`] lists it: its source, id, state, title and
/// messages.
type Dumped = (String, String, SessionState, Option<String>, Vec<Message>);

/// Every session, with its state and messages, as a list to compare.
fn dump(index: &Index) -> Vec<Dumped> {
    let mut dumped = Vec::new();
    for source in [claude::SOURCE, crate::reader::codex::SOURCE] {
        let mut states: Vec<_> = index.read_states(&source).unwrap().into_iter().collect();
        states.sort_by(|a, b| a.0.cmp(&b.0));
        for (id, state) in states {
            let stored = index.session(&source, &id).unwrap().unwrap();
            dumped.push((
                source.id().to_owned(),
                id,
                stored.state,
                stored.session.title(),
                index.messages(state.row_id).unwrap(),
            ));
        }
    }
    dumped
}

/// The vendor deletes MAIN, with its subagents, and a run notices.
fn delete_main(corpus: &Corpus, index: &mut Index) {
    let project = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app");
    fs::remove_file(project.join(format!("{MAIN}.jsonl"))).unwrap();
    fs::remove_dir_all(project.join(MAIN)).unwrap();
    run(index, &corpus.stores());
    let state = index.session(&claude::SOURCE, MAIN).unwrap().unwrap().state;
    assert_eq!(state, SessionState::SourceDeleted);
}

fn stale(index: &Index) -> usize {
    [claude::SOURCE, crate::reader::codex::SOURCE]
        .iter()
        .flat_map(|source| index.read_states(source).unwrap().into_values())
        .filter(|state| state.reader_version.is_none())
        .count()
}

#[test]
fn a_rebuild_reads_every_session_again_from_its_store_or_its_archive_and_ends_where_it_began() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    delete_main(&corpus, &mut index);
    let before = dump(&index);

    // What the index holds for the deleted session is lost before the
    // rebuild: only its archive copy can bring it back.
    let row = index.session_row(&claude::SOURCE, MAIN).unwrap().unwrap();
    index
        .conn_for_tests()
        .execute("DELETE FROM messages WHERE session_id = ?1", [row])
        .unwrap();

    index.reread_all().unwrap();
    let summary = run(&mut index, &corpus.stores());
    assert_eq!(
        summary.unchanged, 0,
        "every session in a store is read again"
    );
    assert_eq!(
        summary.read,
        before.len() as u64,
        "and each deleted one from its copy"
    );
    assert_eq!(dump(&index), before);
    assert_eq!(stale(&index), 0);
    let subagent = index.session(&claude::SOURCE, SUBAGENT).unwrap().unwrap();
    assert_eq!(subagent.state, SessionState::SourceDeleted);
}

#[test]
fn a_rebuild_leaves_settings_and_every_own_data_table_as_they_were() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let settings = index
        .update_settings(json!({ "theme": "light" }).as_object().unwrap())
        .unwrap();
    index
        .conn_for_tests()
        .execute_batch(
            "CREATE TABLE own_marks (session TEXT PRIMARY KEY);
            INSERT INTO own_marks VALUES ('kept');",
        )
        .unwrap();

    index.reread_all().unwrap();
    run(&mut index, &corpus.stores());
    assert_eq!(index.settings().unwrap(), settings);
    let marks: String = index
        .conn_for_tests()
        .query_row("SELECT session FROM own_marks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(marks, "kept");
}

#[test]
fn a_rebuild_cut_short_by_quitting_completes_at_the_next_launch() {
    let corpus = Corpus::new();
    let (data, mut index) = corpus.indexed();
    delete_main(&corpus, &mut index);
    let before = dump(&index);

    index.reread_all().unwrap();
    let read = Cell::new(0);
    let outcome = index_run(
        &mut index,
        &corpus.stores().iter().collect::<Vec<_>>(),
        RunOptions::IMMEDIATE,
        &mut Memory::default(),
        &|| {
            read.set(read.get() + 1);
            read.get() > 5
        },
        |_| {},
    )
    .unwrap();
    assert!(outcome.stopped);
    assert!(stale(&index) > 0, "the rest still wait");
    drop(index);

    // The next launch opens the same index and finishes the rebuild.
    let mut index = Index::open_in(data.path()).unwrap();
    run(&mut index, &corpus.stores());
    assert_eq!(stale(&index), 0);
    assert_eq!(dump(&index), before);
}

#[test]
fn a_rebuild_keeps_a_session_whose_archive_copy_cannot_be_read_with_a_notice() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    delete_main(&corpus, &mut index);
    let before = dump(&index);
    let archive = Archive::in_data_dir(index.data_dir());
    fs::write(archive.path(&claude::SOURCE, MAIN), b"not a copy").unwrap();

    index.reread_all().unwrap();
    let summary = run(&mut index, &corpus.stores());
    assert_eq!(summary.failed, 1);
    assert_eq!(dump(&index), before, "kept, with what it held");
    let detail = index
        .session_detail(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    let problem = detail.read_problem.expect("a notice says why");
    assert!(
        problem.contains("archive copy could not be read"),
        "{problem}"
    );

    // It is not tried again on every run.
    assert_eq!(run(&mut index, &corpus.stores()).failed, 0);
}

/// Claude Code's reader as two versions of it: the first does not know
/// thinking blocks, and keeps them as unrecognised records; the second
/// does.
struct Versioned {
    version: u32,
}

impl Reader for Versioned {
    fn source(&self) -> Source {
        claude::SOURCE
    }

    fn name(&self) -> &str {
        "Claude Code"
    }

    fn version(&self) -> u32 {
        self.version
    }

    fn recognises(&self, folder: &Path) -> Result<bool, ReadError> {
        claude::ClaudeReader.recognises(folder)
    }

    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        claude::ClaudeReader.list(folder)
    }

    fn companions(&self, file: &SessionFile) -> Result<Vec<std::path::PathBuf>, ReadError> {
        claude::ClaudeReader.companions(file)
    }

    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        let mut translation = claude::ClaudeReader.translate(file, offset)?;
        if self.version == 1 {
            for message in &mut translation.messages {
                if let MessageKind::Thinking { text } = &message.kind {
                    message.kind = MessageKind::Unrecognised(Unrecognised {
                        reason: UnrecognisedReason::Unknown,
                        record_type: Some("thinking".into()),
                        raw: text.clone(),
                    });
                }
            }
        }
        Ok(translation)
    }
}

fn stores_with(corpus: &Corpus, version: u32) -> Vec<Store> {
    let mut stores = corpus.stores();
    stores[0].reader = Box::new(Versioned { version });
    stores
}

fn unrecognised(index: &Index, id: &str) -> u32 {
    index
        .session_detail(&claude::SOURCE, id)
        .unwrap()
        .unwrap()
        .unrecognised
}

#[test]
fn a_newer_reader_version_reads_its_sessions_again_at_the_next_launch_without_being_asked() {
    fixture_repos();
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    run(&mut index, &stores_with(&corpus, 1));
    assert!(
        unrecognised(&index, MAIN) > 0,
        "version 1 misses the thinking"
    );

    // MAIN's source goes, so its copy is all that is left to read again.
    let project = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app");
    fs::remove_file(project.join(format!("{MAIN}.jsonl"))).unwrap();
    fs::remove_dir_all(project.join(MAIN)).unwrap();
    run(&mut index, &stores_with(&corpus, 1));
    let unchanged = run(&mut index, &stores_with(&corpus, 1));
    assert_eq!(unchanged.read, 0, "the same version reads nothing again");

    // The app updates: the next launch reads every Claude Code session again.
    let launch = run(&mut index, &stores_with(&corpus, 2));
    assert!(launch.read > 0);
    assert_eq!(unrecognised(&index, MAIN), 0, "read again from its copy");
    assert_eq!(
        unrecognised(&index, "c1a0de00-0000-4000-8000-000000000002"),
        0,
        "and from its store"
    );
    let main = index.session(&claude::SOURCE, MAIN).unwrap().unwrap();
    assert_eq!(main.state, SessionState::SourceDeleted);
    assert!(
        index
            .messages(main.row_id)
            .unwrap()
            .iter()
            .any(|message| matches!(message.kind, MessageKind::Thinking { .. }))
    );
    assert_eq!(run(&mut index, &stores_with(&corpus, 2)).read, 0);
}
