//! Excluding a project and including it again (FEAT-P2-007): its sessions
//! leave the index and the archive, no new one from its repository is
//! indexed from either source, and including it reads them again (D-51,
//! D-108).

use std::fs;
use std::path::Path;

use super::*;
use crate::db::SessionFilter;
use crate::reader::{claude, codex};
use crate::test_support::Corpus;

const QUARTZ: &str = "quartz-app";

/// The row of the project named `name`.
fn project(index: &Index, name: &str) -> Option<(i64, String)> {
    index
        .project_list(SessionFilter::Everything)
        .unwrap()
        .projects
        .into_iter()
        .find(|project| project.name == name)
        .map(|project| (project.id, project.root))
}

fn run(index: &mut Index, corpus: &Corpus) {
    index_stores(index, &corpus.stores(), |_| {}).unwrap();
}

/// Copies the session file at `from` to `to`, as the session `id` instead
/// of `was`.
fn copy_as(from: &Path, to: &Path, was: &str, id: &str) {
    let text = fs::read_to_string(from).unwrap().replace(was, id);
    fs::write(to, text).unwrap();
}

/// New sessions started in the quartz-app repository: one in a subfolder,
/// one in its worktree, from Claude Code, and one from Codex.
fn start_new_sessions(corpus: &Corpus) -> [(Source, &'static str); 3] {
    let projects = corpus.claude().join("projects");
    let subfolder = "c1a0de00-0000-4000-8000-0000000000e1";
    copy_as(
        &projects.join("-tmp-claudex-fixtures-quartz-app-packages-api/c1a0de00-0000-4000-8000-000000000002.jsonl"),
        &projects.join(format!("-tmp-claudex-fixtures-quartz-app-packages-api/{subfolder}.jsonl")),
        "c1a0de00-0000-4000-8000-000000000002",
        subfolder,
    );
    let worktree = "c1a0de00-0000-4000-8000-0000000000e2";
    copy_as(
        &projects.join(
            "-tmp-claudex-fixtures-quartz-app-feature/c1a0de00-0000-4000-8000-000000000003.jsonl",
        ),
        &projects.join(format!(
            "-tmp-claudex-fixtures-quartz-app-feature/{worktree}.jsonl"
        )),
        "c1a0de00-0000-4000-8000-000000000003",
        worktree,
    );
    let rollout = "c0de0000-0000-7000-8000-0000000000e3";
    let day = corpus.codex().join("sessions/2026/11/26");
    copy_as(
        &day.join("rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl"),
        &day.join(format!("rollout-2026-11-28T12-00-00-{rollout}.jsonl")),
        "c0de0000-0000-7000-8000-000000000009",
        rollout,
    );
    [
        (claude::SOURCE, subfolder),
        (claude::SOURCE, worktree),
        (codex::SOURCE, rollout),
    ]
}

#[test]
fn an_excluded_project_leaves_the_index_and_the_archive_and_keeps_new_sessions_out() {
    let corpus = Corpus::new();
    let (data, mut index) = corpus.indexed();
    let (quartz, root) = project(&index, QUARTZ).unwrap();
    let count = index.project_session_count(quartz).unwrap();
    assert!(count >= 8, "{count}");

    let left = index.exclude_project(quartz).unwrap().unwrap();
    assert_eq!(left.len() as u32, count, "every session the count named");
    let archive = Archive::in_data_dir(data.path());
    for (source, id) in &left {
        archive.remove(source, id).unwrap();
        assert!(index.session(source, id).unwrap().is_none());
    }
    assert!(project(&index, QUARTZ).is_none(), "gone from the sidebar");
    assert_eq!(index.excluded_projects().unwrap()[0].root, root);

    // New sessions in a subfolder, a worktree, and from Codex stay out.
    let new = start_new_sessions(&corpus);
    run(&mut index, &corpus);
    run(&mut index, &corpus);
    for (source, id) in new
        .iter()
        .cloned()
        .chain(left.iter().map(|(s, i)| (s.clone(), i.as_str())))
    {
        assert!(
            index.session(&source, id).unwrap().is_none(),
            "{id} stays out"
        );
        assert!(!archive.has(&source, id), "{id} is not archived");
    }
    assert!(project(&index, QUARTZ).is_none());
}

#[test]
fn an_exclusion_survives_a_relaunch_and_a_rebuild_and_including_it_reads_it_again() {
    let corpus = Corpus::new();
    let (data, mut index) = corpus.indexed();
    let (quartz, root) = project(&index, QUARTZ).unwrap();
    let count = index.project_session_count(quartz).unwrap();
    index.exclude_project(quartz).unwrap().unwrap();
    let new = start_new_sessions(&corpus);

    drop(index);
    let mut index = Index::open_in(data.path()).unwrap();
    run(&mut index, &corpus);
    index.reread_all().unwrap();
    run(&mut index, &corpus);
    assert!(project(&index, QUARTZ).is_none(), "still out");

    assert!(index.include_project(&root).unwrap());
    run(&mut index, &corpus);
    let (quartz, _) = project(&index, QUARTZ).expect("back in the sidebar");
    assert_eq!(index.project_session_count(quartz).unwrap(), count + 3);
    for (source, id) in new {
        assert!(
            index.session(&source, id).unwrap().is_some(),
            "{id} is read"
        );
        assert!(Archive::in_data_dir(data.path()).has(&source, id));
    }
    assert!(index.excluded_projects().unwrap().is_empty());
    assert!(!index.include_project(&root).unwrap());
}
