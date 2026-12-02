//! Read-only (NFR-01, D-20): everything the app does over the stores and a
//! folder added beside them — indexing, watching, archiving, rebuilding and
//! building resume commands — leaves every file there, Codex's SQLite
//! database included, as it was, and adds none. The release gate
//! (`bun run gate`, TEST-P5-002) runs this test, and checks the same of the
//! built app.

use std::collections::BTreeSet;

use serde_json::json;

use super::*;
use crate::db::ArchiveState;
use crate::test_support::{
    BACKUP_ROLLOUT, Corpus, Watched, expected_sessions, fixture_repos, flat_backup, read_states,
    snapshot,
};

#[test]
fn nothing_the_app_does_over_the_stores_and_an_extra_folder_changes_a_file_there() {
    fixture_repos();
    let corpus = Corpus::new();
    let extra = flat_backup();
    let data = tempfile::tempdir().unwrap();
    let folders = json!({ "extraFolders": [extra.path()] });
    Index::open_in(data.path())
        .unwrap()
        .update_settings(folders.as_object().unwrap())
        .unwrap();
    let snapshots =
        || [corpus.claude(), corpus.codex(), extra.path().to_owned()].map(|root| snapshot(&root));
    let before = snapshots();

    // The service indexes, archives and watches, as the app runs it.
    let watched = Watched::start(&corpus, data.path());
    let app = &watched.app;
    let index = Index::open_in(data.path()).unwrap();
    let settled_with = |each: fn(&ReadState) -> bool| {
        watched.settled_when(|| read_states(&index).iter().all(|(_, _, state)| each(state)))
    };
    assert!(
        settled_with(|state| state.archive_state() == Some(ArchiveState::Current)),
        "every session indexed and archived"
    );
    // Both stores and the extra folder were read: every fixture session,
    // and the one only the folder holds.
    let ids: BTreeSet<String> = read_states(&index)
        .into_iter()
        .map(|(_, id, _)| id)
        .collect();
    for figure in expected_sessions(None) {
        assert!(
            ids.contains(figure["id"].as_str().unwrap()),
            "{}",
            figure["key"]
        );
    }
    assert!(ids.contains(BACKUP_ROLLOUT), "the extra folder's session");

    crate::bridge::rebuild_index(app.state(), app.state()).unwrap();
    assert!(
        settled_with(|state| state.reader_version.is_some()),
        "every session read again"
    );

    let built = read_states(&index)
        .into_iter()
        .filter(|(source, id, _)| {
            crate::bridge::resume_command(
                app.handle().clone(),
                app.state(),
                source.clone(),
                id.clone(),
            )
            .is_ok()
        })
        .count();
    assert!(built > 0, "resume commands were built");

    drop(watched);
    // Every file and folder, Codex's state database and any side file
    // SQLite would leave beside it included.
    assert_eq!(snapshots(), before, "NFR-01");
}
