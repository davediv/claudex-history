//! Excluding a project and including it again (FEAT-P2-007): its sessions
//! leave the index and the archive, no new one from its repository is
//! indexed from either source, and including it reads them again (D-51,
//! D-108).

use std::fs;
use std::path::Path;

use super::*;
use crate::reader::{claude, codex};
use crate::test_support::{Corpus, add_rollout, project_named, run};

const QUARTZ: &str = "quartz-app";

/// The row and root of the project named `name`.
fn project(index: &Index, name: &str) -> Option<(i64, String)> {
    project_named(index, name).map(|project| (project.id, project.root))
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
    add_rollout(&corpus.codex().join("sessions/2026/11/26"), rollout);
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
    run(&mut index, &corpus.stores());
    run(&mut index, &corpus.stores());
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
    run(&mut index, &corpus.stores());
    index.reread_all().unwrap();
    run(&mut index, &corpus.stores());
    assert!(project(&index, QUARTZ).is_none(), "still out");

    assert!(index.include_project(&root).unwrap());
    run(&mut index, &corpus.stores());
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

#[test]
fn an_excluded_project_takes_its_sessions_subagents_however_deeply_nested() {
    let (_data, mut index) = crate::test_support::temp_index();
    index
        .conn_for_tests()
        .execute_batch(
            "INSERT INTO projects (id, name, root_path) VALUES (1, 'app', '/work/app');
            INSERT INTO sessions (source, session_id, kind, project_id, parent_session_id)
            VALUES ('codex', 'top', 'mine', 1, NULL),
                ('codex', 'child', 'subagent', NULL, 'top'),
                ('codex', 'grandchild', 'subagent', NULL, 'child'),
                ('codex', 'other', 'mine', NULL, NULL);",
        )
        .unwrap();
    let mut left: Vec<String> = index
        .exclude_project(1)
        .unwrap()
        .unwrap()
        .into_iter()
        .map(|(_, id)| id)
        .collect();
    left.sort();
    assert_eq!(left, ["child", "grandchild", "top"]);
    assert!(index.session(&codex::SOURCE, "other").unwrap().is_some());
}
