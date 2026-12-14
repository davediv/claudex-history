use std::sync::mpsc;
use std::thread;

use super::*;
use crate::model::{Author, ContextKind, MessageKind, ToolCall, ToolName, ToolOutput, ToolStatus};
use crate::test_support::{TEST, at, temp_index, text_at};

fn session(id: &str, last_active: &str) -> Session {
    let mut session = Session::new(TEST, id, SessionKind::Mine);
    session.see_folder("/work/app");
    session.see_time(at("09:00:00"));
    session.see_time(at(last_active));
    session
}

fn text(order: u64, author: Author, body: &str) -> Message {
    Message {
        order,
        ..text_at("10:00:00", author, body)
    }
}

fn count(index: &Index, table: &str) -> i64 {
    index
        .conn
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn the_db_is_created_in_the_data_folder_and_a_second_launch_applies_no_migration() {
    let dir = tempfile::tempdir().unwrap();
    let first = Index::open_in(dir.path()).unwrap();
    assert!(dir.path().join(FILE_NAME).is_file());
    let recorded = migrations::recorded(&first.conn).unwrap();
    assert_eq!(recorded.len(), migrations::MIGRATIONS.len());
    drop(first);

    let second = Index::open_in(dir.path()).unwrap();
    assert_eq!(migrations::recorded(&second.conn).unwrap(), recorded);
    assert_eq!(
        migrations::current_version(&second.conn).unwrap(),
        migrations::latest_version()
    );
}

#[test]
fn a_db_from_a_newer_version_is_refused_and_left_unmodified() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    drop(Index::open(&path).unwrap());
    let newer = migrations::latest_version() + 1;
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", newer)
        .unwrap();
    let before = std::fs::read(&path).unwrap();

    let error = Index::open(&path)
        .err()
        .expect("a newer database is refused");
    assert!(matches!(
        error,
        DbError::NewerVersion { found, supported, .. }
            if found == newer && supported == migrations::latest_version()
    ));
    assert!(
        error
            .to_string()
            .contains("newer version of Claudex History")
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_db_library_keeps_the_reason_it_cannot_open() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(Library::open_in(dir.path()).problem(), None);

    let path = dir.path().join(FILE_NAME);
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", migrations::latest_version() + 1)
        .unwrap();
    let library = Library::open_in(dir.path());
    let problem = library.problem().expect("a newer database is refused");
    assert!(
        problem.contains("newer version of Claudex History"),
        "{problem}"
    );
}

#[test]
fn the_db_runs_in_wal_mode_with_foreign_keys_on() {
    let (_dir, index) = temp_index();
    let mode: String = index
        .conn
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let foreign_keys: bool = index
        .conn
        .pragma_query_value(None, "foreign_keys", |row| row.get(0))
        .unwrap();
    assert!(foreign_keys);
}

#[test]
fn a_db_session_round_trips_with_every_field_and_state() {
    let (_dir, index) = temp_index();
    let mut child = Session::new(TEST, "child", SessionKind::Subagent);
    child.subagent = Some(SubagentLink {
        parent_id: "parent".into(),
        spawned_by: Some("call-1".into()),
        agent_type: Some("Explore".into()),
        description: Some("Find the config".into()),
        task: Some("/root/explore".into()),
    });
    child.titles = TitleCandidates {
        custom: Some("Custom".into()),
        generated: Some("Generated".into()),
        first_prompt: Some("find the config".into()),
    };
    child.see_folder("/work/app");
    child.see_folder("/work/app/web");
    child.branch = Some("main".into());
    child.see_time(at("10:00:00"));
    child.see_time(at("10:05:00"));
    child.add_usage(&Usage {
        model: Some("model-a".into()),
        tokens: TokenCounts {
            input: 10,
            cache_read: 20,
            cache_write: 30,
            output: 40,
            reasoning: 5,
        },
    });

    for state in [
        SessionState::SourcePresent,
        SessionState::SourceDeleted,
        SessionState::Removed,
    ] {
        let row_id = index.upsert_session(&child, state).unwrap();
        let stored = index.session(&TEST, "child").unwrap().unwrap();
        assert_eq!(stored.row_id, row_id);
        assert_eq!(stored.session, child);
        assert_eq!(stored.state, state);
        assert_eq!(stored.project_id, None);
    }
    assert!(index.session(&TEST, "missing").unwrap().is_none());
}

#[test]
fn a_db_session_is_unique_by_source_and_id() {
    let (_dir, index) = temp_index();
    let first = index
        .upsert_session(&session("s1", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    let again = index
        .upsert_session(&session("s1", "11:00:00"), SessionState::SourcePresent)
        .unwrap();
    assert_eq!(first, again);
    assert_eq!(count(&index, "sessions"), 1);

    let other_source = Session::new(Source::new("other"), "s1", SessionKind::Mine);
    index
        .upsert_session(&other_source, SessionState::SourcePresent)
        .unwrap();
    assert_eq!(count(&index, "sessions"), 2);

    let duplicate = index.conn.execute(
        "INSERT INTO sessions (source, session_id, kind) VALUES ('test', 's1', 'mine')",
        [],
    );
    assert!(duplicate.is_err());
}

#[test]
fn db_foreign_keys_are_enforced() {
    let (_dir, index) = temp_index();
    let orphan = index.conn.execute(
        "INSERT INTO messages (session_id, ord, author, kind, content) VALUES (999, 0, 'agent', 'text', x'')",
        [],
    );
    assert!(orphan.is_err());
}

#[test]
fn deleting_a_db_session_deletes_its_messages() {
    let (_dir, mut index) = temp_index();
    let kept = index
        .upsert_session(&session("kept", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    let gone = index
        .upsert_session(&session("gone", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    let messages = [
        text(0, Author::Person, "hello"),
        text(1, Author::Agent, "hi"),
    ];
    index.append_messages(kept, &messages).unwrap();
    index.append_messages(gone, &messages).unwrap();

    index.delete_session(gone).unwrap();

    assert_eq!(count(&index, "messages"), 2);
    assert!(index.messages(gone).unwrap().is_empty());
    assert_eq!(index.messages(kept).unwrap(), messages);
}

#[test]
fn db_messages_keep_their_order_author_kind_time_content_and_usage() {
    let (_dir, mut index) = temp_index();
    let row = index
        .upsert_session(&session("s1", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    let mut reminder = text(0, Author::Context, "<system-reminder>");
    reminder.context = Some(ContextKind::SystemReminder);
    let mut reply = text(2, Author::Agent, "Done.");
    reply.usage = Some(Usage {
        model: Some("model-a".into()),
        tokens: TokenCounts {
            input: 1,
            cache_read: 2,
            cache_write: 3,
            output: 4,
            reasoning: 0,
        },
    });
    reply.abandoned = true;
    let mut thinking = Message::new(
        None,
        Author::Agent,
        MessageKind::Thinking {
            text: "Look at the middleware.".into(),
        },
    );
    thinking.order = 1;
    let messages = vec![reminder, thinking, reply];

    index.append_messages(row, &messages).unwrap();
    assert_eq!(index.messages(row).unwrap(), messages);
}

#[test]
fn a_2mb_tool_output_is_stored_compressed_in_the_db_and_read_back_intact() {
    let (_dir, mut index) = temp_index();
    let row = index
        .upsert_session(&session("s1", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    let text_output: String = (0..90_000)
        .map(|line| format!("test {line:05} passed in {}ms\n", line % 97))
        .collect();
    assert!(text_output.len() >= 2 * 1024 * 1024);
    let mut call = ToolCall::new(
        "call-1",
        ToolName::Command,
        "Bash",
        Some("cargo test"),
        serde_json::json!({ "command": "cargo test" }),
    );
    call.output = Some(ToolOutput::text(ToolStatus::Succeeded, &text_output));
    let mut message = Message::new(
        Some(at("10:00:00")),
        Author::Agent,
        MessageKind::ToolCall(call),
    );
    message.order = 0;

    index
        .append_messages(row, std::slice::from_ref(&message))
        .unwrap();

    let (stored_len, compressed): (i64, bool) = index
        .conn
        .query_row(
            "SELECT length(content), compressed FROM messages WHERE session_id = ?1",
            [row],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(compressed);
    assert!(stored_len < 512 * 1024, "stored {stored_len} bytes");
    assert_eq!(index.messages(row).unwrap(), [message]);
}

#[test]
fn listing_db_sessions_by_last_activity_and_by_project_uses_an_index() {
    let (_dir, index) = temp_index();
    let project = index.upsert_project("/work/app", "app", None).unwrap();
    for (id, last_active) in [("a", "10:00:00"), ("b", "12:00:00"), ("c", "11:00:00")] {
        let row = index
            .upsert_session(&session(id, last_active), SessionState::SourcePresent)
            .unwrap();
        if id != "c" {
            index.set_session_project(row, Some(project)).unwrap();
        }
    }

    let ids = |sessions: Vec<StoredSession>| -> Vec<String> {
        sessions
            .into_iter()
            .map(|stored| stored.session.id)
            .collect()
    };
    assert_eq!(
        ids(index.sessions_by_last_active(10).unwrap()),
        ["b", "c", "a"]
    );
    assert_eq!(
        ids(index.sessions_by_project(project, 10).unwrap()),
        ["b", "a"]
    );

    for (sql, index_name) in [
        (SESSIONS_BY_LAST_ACTIVE, "sessions_by_last_active"),
        (SESSIONS_BY_PROJECT, "sessions_by_project"),
    ] {
        let plan = query_plan(&index, sql);
        assert!(
            plan.contains(&format!("USING INDEX {index_name}")),
            "{sql}\n{plan}"
        );
        assert!(!plan.contains("TEMP B-TREE"), "{sql}\n{plan}");
    }
}

#[test]
fn the_library_and_transcript_queries_read_by_index_without_sorting() {
    let (_dir, index) = temp_index();
    let count = |view| {
        format!(
            "SELECT count(*) FROM messages WHERE session_id = ?1 AND {}",
            transcript::shown(view)
        )
    };
    let before = |view| format!("{} AND ord < ?2", count(view));
    for (sql, index_name) in [
        (library::rows_query(false), "sessions_by_last_active"),
        (library::rows_query(true), "sessions_by_project"),
        (library::total_query(false, false), "sessions_by_kind"),
        (library::total_query(true, false), "sessions_by_project"),
        (
            transcript::shown_query(TranscriptView::Conversation),
            "messages_shown",
        ),
        (count(TranscriptView::Conversation), "messages_shown"),
        (
            transcript::shown_query(TranscriptView::Prompts),
            "messages_typed",
        ),
        (count(TranscriptView::Prompts), "messages_typed"),
        (before(TranscriptView::Prompts), "messages_typed"),
    ] {
        let plan = query_plan(&index, &sql);
        assert!(
            plan.contains(&format!("INDEX {index_name}")),
            "{sql}\n{plan}"
        );
        assert!(!plan.contains("TEMP B-TREE"), "{sql}\n{plan}");
    }
}

fn query_plan(index: &Index, sql: &str) -> String {
    let mut statement = index
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let parameters = statement.parameter_count();
    let values: Vec<i64> = vec![1; parameters];
    statement
        .query_map(rusqlite::params_from_iter(values), |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
        .join("\n")
}

#[test]
fn clearing_the_db_empties_derived_tables_and_keeps_own_data() {
    let (_dir, mut index) = temp_index();
    index
        .conn
        .execute_batch(
            "CREATE TABLE own_marks (session TEXT PRIMARY KEY);
            INSERT INTO own_marks VALUES ('s1');",
        )
        .unwrap();
    let store = index
        .upsert_store(
            &TEST,
            "/stores/test",
            StoreOrigin::Default,
            StoreState::Found,
            1,
        )
        .unwrap();
    let project = index
        .upsert_project("/work/app", "app", Some("git@example.com:app.git"))
        .unwrap();
    let row = index
        .upsert_session(&session("s1", "10:00:00"), SessionState::SourcePresent)
        .unwrap();
    index.set_session_project(row, Some(project)).unwrap();
    index
        .conn
        .execute("UPDATE sessions SET store_id = ?1", [store])
        .unwrap();
    index
        .append_messages(row, &[text(0, Author::Person, "hello")])
        .unwrap();

    let derived = derived_tables(&index.conn).unwrap();
    assert_eq!(
        derived,
        [
            "context_text",
            "message_text",
            "message_trigram",
            "messages",
            "projects",
            "sessions",
            "stores",
            "tool_text"
        ],
        "the search index is derived, its shadow tables with it"
    );

    index.clear_derived().unwrap();

    for table in &derived {
        assert_eq!(count(&index, table), 0, "{table}");
    }
    assert_eq!(count(&index, "own_marks"), 1);
    assert_eq!(
        migrations::recorded(&index.conn).unwrap().len(),
        migrations::MIGRATIONS.len()
    );
}

#[test]
fn a_db_read_completes_while_a_bulk_insert_is_running() {
    let dir = tempfile::tempdir().unwrap();
    let mut writer = Index::open_in(dir.path()).unwrap();
    let reader = Index::open_in(dir.path()).unwrap();
    let row = writer
        .upsert_session(&session("s1", "10:00:00"), SessionState::SourcePresent)
        .unwrap();

    let (inserting, insert_started) = mpsc::channel();
    let (read_done, may_commit) = mpsc::channel::<()>();
    let bulk = thread::spawn(move || {
        let tx = writer.conn.transaction().unwrap();
        {
            let mut insert = tx
                .prepare(
                    "INSERT INTO messages (session_id, ord, author, kind, content)
                    VALUES (?1, ?2, 'agent', 'text', ?3)",
                )
                .unwrap();
            // Large enough to spill SQLite's page cache, which in rollback
            // journal mode would lock readers out.
            let content = vec![b'x'; 2048];
            for order in 0..10_000 {
                insert.execute(params![row, order, content]).unwrap();
            }
        }
        inserting.send(()).unwrap();
        may_commit.recv().unwrap();
        tx.commit().unwrap();
    });

    insert_started.recv().unwrap();
    reader.conn.busy_timeout(Duration::ZERO).unwrap();
    assert_eq!(count(&reader, "messages"), 0);
    assert_eq!(reader.sessions_by_last_active(10).unwrap().len(), 1);
    read_done.send(()).unwrap();
    bulk.join().unwrap();

    assert_eq!(count(&reader, "messages"), 10_000);
}
