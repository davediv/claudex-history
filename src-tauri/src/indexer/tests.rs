//! Indexing the fixture corpus (`fixtures/`), and runs over copies of it that
//! tests change. The corpus itself is only ever read.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use tauri::Manager;

use super::stores::StoreLocation;
use super::*;
use crate::db::{StoreOrigin, StoreState};
use crate::model::{Message, Session, SessionKind, TitleCandidates};
use crate::reader::claude;
use crate::reader::codex::{self, CodexReader};
use crate::reader::{ReadReport, Translation};
use crate::test_support::{
    Corpus, GENERATED_PROJECT, expected, expected_sessions, fixtures, heard, mock_app, mock_system,
    run, set_modified, snapshot, stores_at, temp_index, write_claude_session,
};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
const ROBUST: &str = "c1a0de00-0000-4000-8000-000000000007";
const CLI_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";
const COMPACT: &str = "c0de0000-0000-7000-8000-000000000009";

/// The rest of `cc-robust`'s unfinished last line.
const ROBUST_REST: &str = "ten.\"},\"uuid\":\"c1a0de07-0000-4000-9000-00000000000c\",\"timestamp\":\"2026-11-18T12:00:20.685Z\"}\n";

/// How far the session `id` from `source` has been read.
fn read_state(index: &Index, source: &Source, id: &str) -> ReadState {
    index.read_states(source).unwrap().remove(id).unwrap()
}

fn source_of(figure: &Value) -> Source {
    Source::from(figure["source"].as_str().unwrap().to_owned())
}

/// A reader that notes every read it is asked for: the session and the
/// offset it starts from.
struct Counting {
    inner: Box<dyn Reader>,
    reads: Arc<Mutex<Vec<(String, u64)>>>,
}

impl Reader for Counting {
    fn source(&self) -> Source {
        self.inner.source()
    }

    fn name(&self) -> &str {
        self.inner.name()
    }

    fn recognises(&self, folder: &Path) -> Result<bool, ReadError> {
        self.inner.recognises(folder)
    }

    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        self.inner.list(folder)
    }

    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        self.reads.lock().unwrap().push((file.id.clone(), offset));
        self.inner.translate(file, offset)
    }

    fn titles(&self, file: &SessionFile) -> Option<TitleCandidates> {
        self.inner.titles(file)
    }

    fn companions(&self, file: &SessionFile) -> Result<Vec<PathBuf>, ReadError> {
        self.inner.companions(file)
    }
}

/// `stores`, each reader wrapped to note its reads in `reads`.
fn counted(stores: Vec<Store>, reads: &Arc<Mutex<Vec<(String, u64)>>>) -> Vec<Store> {
    stores
        .into_iter()
        .map(|store| Store {
            location: store.location,
            reader: Box::new(Counting {
                inner: store.reader,
                reads: Arc::clone(reads),
            }),
        })
        .collect()
}

#[test]
fn indexing_the_fixture_stores_yields_the_expected_sessions() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    let summary = run(&mut index, &corpus.stores());
    assert_eq!(
        summary,
        IndexSummary {
            sessions: 21,
            read: 21,
            ..IndexSummary::default()
        }
    );

    let figures = expected_sessions(None);
    assert_eq!(figures.len(), 21);
    let mut kinds: Vec<(String, SessionKind)> = Vec::new();
    for figure in &figures {
        let key = figure["key"].as_str().unwrap();
        let id = figure["id"].as_str().unwrap();
        let source = source_of(figure);
        let stored = index
            .session(&source, id)
            .unwrap()
            .unwrap_or_else(|| panic!("{key} is indexed"));
        let session = &stored.session;
        let kind: SessionKind = serde_json::from_value(figure["kind"].clone()).unwrap();
        assert_eq!(session.kind, kind, "{key} kind");
        assert_eq!(
            session.title().as_deref(),
            figure["title"].as_str(),
            "{key} title"
        );
        assert_eq!(
            session.folder.as_deref(),
            figure["startFolder"].as_str(),
            "{key} starting folder"
        );
        // A guardian review records a parent but is no subagent (D-74).
        let parent = match kind {
            SessionKind::Subagent => figure["parent"].as_str(),
            _ => None,
        };
        assert_eq!(
            session
                .subagent
                .as_ref()
                .map(|link| link.parent_id.as_str()),
            parent,
            "{key} parent"
        );
        let messages = index.messages(stored.row_id).unwrap();
        let counted = messages.iter().filter(|m| !m.is_malformed()).count();
        assert_eq!(
            counted as u64,
            figure["messageCount"].as_u64().unwrap(),
            "{key} message count"
        );
        let orders: Vec<u64> = messages.iter().map(|m| m.order).collect();
        assert_eq!(
            orders,
            (0..messages.len() as u64).collect::<Vec<_>>(),
            "{key} order"
        );
        kinds.push((source.id().to_owned(), session.kind));
    }

    let expected = expected();
    for source in ["claudeCode", "codex"] {
        for (kind, name) in [
            (SessionKind::Mine, "mine"),
            (SessionKind::Headless, "headless"),
            (SessionKind::Subagent, "subagent"),
        ] {
            let found = kinds
                .iter()
                .filter(|k| k.0 == source && k.1 == kind)
                .count();
            assert_eq!(
                found as u64,
                expected["sessionCounts"][source][name].as_u64().unwrap(),
                "{source} {name}"
            );
        }
    }
    let sessions = index.sessions_by_last_active(100).unwrap();
    assert_eq!(sessions.len(), 21, "nothing else, such as the ghost thread");
}

#[test]
fn indexing_records_each_store_with_its_session_count() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    let mut updates = Vec::new();
    index_stores(&mut index, &corpus.stores(), |update| updates.push(update)).unwrap();

    let Update::Stores(reports) = &updates[0] else {
        panic!("the stores are reported first");
    };
    let found: Vec<(&str, StoreOrigin, StoreState, u64)> = reports
        .iter()
        .map(|r| (r.name.as_str(), r.origin, r.state, r.sessions))
        .collect();
    assert_eq!(
        found,
        [
            ("Claude Code", StoreOrigin::Relocated, StoreState::Found, 11),
            ("Codex", StoreOrigin::Relocated, StoreState::Found, 10),
        ]
    );
    let recorded: Vec<(String, StoreState, u64)> = index
        .stores()
        .unwrap()
        .into_iter()
        .map(|store| (store.source.id().to_owned(), store.state, store.sessions))
        .collect();
    assert_eq!(
        recorded,
        [
            ("claudeCode".into(), StoreState::Found, 11),
            ("codex".into(), StoreState::Found, 10),
        ]
    );

    let progress: Vec<(u64, u64)> = updates[1..]
        .iter()
        .map(|update| match update {
            Update::Progress { done, total, .. } => (*done, *total),
            Update::Stores(_) => panic!("the stores are reported once"),
        })
        .collect();
    assert_eq!(
        progress,
        (0..=21).map(|done| (done, 21)).collect::<Vec<_>>()
    );
}

#[test]
fn indexing_with_a_store_missing_indexes_the_other_and_reports_it_missing() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    let stores = stores_at(&corpus.claude().with_file_name("nowhere"), &corpus.codex());
    let mut reports = Vec::new();
    let summary = index_stores(&mut index, &stores, |update| {
        if let Update::Stores(stores) = update {
            reports = stores;
        }
    })
    .unwrap();
    assert_eq!(summary.sessions, 10);
    assert_eq!(reports[0].state, StoreState::Missing);
    assert_eq!(reports[0].problem, None);
    assert_eq!(reports[1].state, StoreState::Found);
}

#[test]
fn indexing_the_same_session_found_twice_keeps_the_plain_newest_copy() {
    let corpus = Corpus::new();
    let backup = tempfile::tempdir().unwrap();
    let rollout = |id: &str| -> PathBuf {
        let mut found = Vec::new();
        for entry in fs::read_dir(corpus.codex().join("sessions/2026/11")).unwrap() {
            for file in fs::read_dir(entry.unwrap().path()).unwrap() {
                let path = file.unwrap().path();
                if path.to_string_lossy().contains(id) {
                    found.push(path);
                }
            }
        }
        found.pop().unwrap()
    };
    // cx-cli-main is compressed in the store: a plain copy elsewhere wins.
    let compressed = rollout(CLI_MAIN);
    let plain = backup.path().join(
        compressed
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_end_matches(".zst"),
    );
    fs::write(
        &plain,
        zstd::decode_all(fs::File::open(&compressed).unwrap()).unwrap(),
    )
    .unwrap();
    // cx-compact is plain in both places: the newer copy wins.
    let older = rollout(COMPACT);
    let newer = backup.path().join(older.file_name().unwrap());
    fs::copy(&older, &newer).unwrap();
    // A copy keeps its source's modified time, so both are set.
    let now = SystemTime::now();
    set_modified(&older, now - Duration::from_secs(3_600));
    set_modified(&newer, now);

    let mut stores = corpus.stores();
    stores.push(Store {
        location: StoreLocation {
            source: codex::SOURCE,
            path: backup.path().to_owned(),
            origin: StoreOrigin::ExtraFolder,
        },
        reader: Box::new(CodexReader::default()),
    });
    let (_data, mut index) = temp_index();
    let summary = run(&mut index, &stores);
    assert_eq!(summary.sessions, 21, "each found twice is one session");

    let path_of =
        |id: &str| PathBuf::from(read_state(&index, &codex::SOURCE, id).file.unwrap().path);
    assert_eq!(path_of(CLI_MAIN), plain, "plain over compressed");
    assert_eq!(path_of(COMPACT), newer, "then the newest");
}

#[test]
fn a_second_index_run_reads_nothing_and_a_grown_file_is_read_on_from_its_offset() {
    let corpus = Corpus::new();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let stores = counted(corpus.stores(), &reads);
    let (_data, mut index) = temp_index();

    run(&mut index, &stores);
    assert_eq!(reads.lock().unwrap().len(), 21);
    assert!(reads.lock().unwrap().iter().all(|(_, offset)| *offset == 0));
    reads.lock().unwrap().clear();

    let again = run(&mut index, &stores);
    assert_eq!(
        again,
        IndexSummary {
            sessions: 21,
            unchanged: 21,
            ..IndexSummary::default()
        }
    );
    assert!(reads.lock().unwrap().is_empty(), "no session file is read");

    let before = read_state(&index, &claude::SOURCE, ROBUST);
    let stored = index.messages(before.row_id).unwrap().len();
    let path = PathBuf::from(&before.file.as_ref().unwrap().path);
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(ROBUST_REST.as_bytes())
        .unwrap();

    let grown = run(&mut index, &stores);
    assert_eq!(
        grown,
        IndexSummary {
            sessions: 21,
            resumed: 1,
            unchanged: 20,
            ..IndexSummary::default()
        }
    );
    assert_eq!(
        *reads.lock().unwrap(),
        [(ROBUST.to_owned(), before.position.offset)],
        "only the grown file is read, from where the last read stopped"
    );
    let after = read_state(&index, &claude::SOURCE, ROBUST);
    assert_eq!(after.position.offset, fs::metadata(&path).unwrap().len());
    assert_eq!(after.position.next_order, before.position.next_order + 1);
    assert_eq!(after.report, before.report, "counts carry over");
    let messages = index.messages(after.row_id).unwrap();
    assert_eq!(messages.len(), stored + 1);
    assert_eq!(messages.last().unwrap().order, before.position.next_order);
    let session = index.session(&claude::SOURCE, ROBUST).unwrap().unwrap();
    assert_eq!(
        session.session.title().as_deref(),
        Some("Check the reader against odd records")
    );
}

#[test]
fn a_session_file_that_changed_otherwise_is_read_again_from_the_start() {
    let corpus = Corpus::new();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let stores = counted(corpus.stores(), &reads);
    let (_data, mut index) = temp_index();
    run(&mut index, &stores);
    reads.lock().unwrap().clear();

    let state = read_state(&index, &claude::SOURCE, ROBUST);
    let path = PathBuf::from(&state.file.as_ref().unwrap().path);
    let contents = fs::read_to_string(&path).unwrap();
    let complete = &contents[..contents.rfind('\n').unwrap() + 1];
    fs::write(&path, complete).unwrap();

    let summary = run(&mut index, &stores);
    assert_eq!((summary.read, summary.unchanged), (1, 20));
    assert_eq!(*reads.lock().unwrap(), [(ROBUST.to_owned(), 0)]);
    let after = read_state(&index, &claude::SOURCE, ROBUST);
    assert_eq!(
        after.position, state.position,
        "the same records, read again"
    );
    assert_eq!(after.report, state.report, "counted once, not twice");
    assert_eq!(
        index.messages(after.row_id).unwrap().len() as u64,
        state.position.next_order,
        "the messages are replaced, not added to"
    );
}

#[test]
fn a_resumed_read_that_finds_a_result_for_a_stored_call_reads_the_session_again_whole() {
    let corpus = Corpus::new();
    let path = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app")
        .join(format!("{MAIN}.jsonl"));
    let whole = fs::read_to_string(&path).unwrap();
    // Cut before the first tool result, so its call is read first.
    let cut = whole
        .match_indices('\n')
        .map(|(at, _)| at + 1)
        .find(|&end| whole[end..].lines().next().unwrap().contains("tool_use_id"))
        .unwrap();
    fs::write(&path, &whole[..cut]).unwrap();
    let (_data, mut index) = temp_index();
    run(&mut index, &corpus.stores());

    fs::write(&path, &whole).unwrap();
    let summary = run(&mut index, &corpus.stores());
    assert_eq!((summary.read, summary.resumed), (1, 0));
    let stored = index.session(&claude::SOURCE, MAIN).unwrap().unwrap();
    let messages = index.messages(stored.row_id).unwrap();
    assert_eq!(messages.len(), 15, "the whole session, read once");
    assert!(
        messages
            .iter()
            .all(|message| !matches!(message.kind, MessageKind::ToolResult(_))),
        "every result is in its call"
    );
}

#[test]
fn a_codex_rename_reaches_an_unchanged_session_without_reading_it() {
    let corpus = Corpus::new();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let stores = counted(corpus.stores(), &reads);
    let (_data, mut index) = temp_index();
    run(&mut index, &stores);
    reads.lock().unwrap().clear();

    let rename = serde_json::json!({
        "id": CLI_MAIN,
        "thread_name": "Ranking, renamed",
        "updated_at": "2026-11-30T12:00:00.000000Z",
    });
    OpenOptions::new()
        .append(true)
        .open(corpus.codex().join("session_index.jsonl"))
        .unwrap()
        .write_all(format!("{rename}\n").as_bytes())
        .unwrap();

    let summary = run(&mut index, &stores);
    assert_eq!(summary.unchanged, 21);
    assert!(reads.lock().unwrap().is_empty(), "no session file is read");
    let session = index.session(&codex::SOURCE, CLI_MAIN).unwrap().unwrap();
    assert_eq!(session.session.title().as_deref(), Some("Ranking, renamed"));
    let claude = index.session(&claude::SOURCE, MAIN).unwrap().unwrap();
    assert_eq!(
        claude.session.title().as_deref(),
        Some("Fix search ranking"),
        "titles kept in the file stay"
    );
}

#[test]
fn indexing_stores_the_unrecognised_and_malformed_counts_with_each_session() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    run(&mut index, &corpus.stores());
    for figure in expected_sessions(None) {
        let key = figure["key"].as_str().unwrap();
        let state = read_state(&index, &source_of(&figure), figure["id"].as_str().unwrap());
        assert_eq!(
            state.report,
            ReadReport {
                unrecognised: figure["messages"]["unrecognised"].as_u64().unwrap(),
                malformed: figure["malformedLines"].as_u64().unwrap(),
            },
            "{key}"
        );
    }
}

#[test]
fn a_session_file_that_cannot_be_read_is_counted_and_the_run_goes_on() {
    let corpus = Corpus::new();
    let archived = corpus.codex().join("archived_sessions");
    let rollout = fs::read_dir(&archived)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut bytes = fs::read(&rollout).unwrap();
    bytes.truncate(bytes.len() / 2);
    fs::write(&rollout, bytes).unwrap();

    let (_data, mut index) = temp_index();
    let summary = run(&mut index, &corpus.stores());
    assert_eq!(
        (summary.sessions, summary.read, summary.failed),
        (21, 20, 1)
    );
}

#[test]
fn indexing_leaves_every_file_in_the_stores_as_it_was() {
    let stores = stores_at(&fixtures().join("claude"), &fixtures().join("codex"));
    let before = [
        snapshot(&fixtures().join("claude")),
        snapshot(&fixtures().join("codex")),
    ];
    let (_data, mut index) = temp_index();
    run(&mut index, &stores);
    run(&mut index, &stores);
    let after = [
        snapshot(&fixtures().join("claude")),
        snapshot(&fixtures().join("codex")),
    ];
    assert_eq!(
        after, before,
        "no file created, changed or deleted (NFR-01)"
    );
}

#[test]
fn indexing_runs_off_the_main_thread_reports_progress_and_leaves_the_app_responsive() {
    let corpus = Corpus::new();
    let large = corpus
        .claude()
        .join("projects")
        .join(GENERATED_PROJECT)
        .join("c1a0de00-0000-4000-8000-0000000000ff.jsonl");
    write_claude_session(&large, 32 * 1024 * 1024);
    let data = tempfile::tempdir().unwrap();
    let app = mock_app();
    app.manage(Indexing::default());
    let events = heard(&app, "indexStatus");

    let started = Instant::now();
    let (claude, codex) = (corpus.claude(), corpus.codex());
    let run = watch::start(
        app.handle(),
        data.path().to_owned(),
        move || stores_at(&claude, &codex),
        watch::WatchConfig::default(),
    )
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "start returns at once"
    );
    assert_ne!(run.thread().id(), std::thread::current().id());

    let mut slowest = Duration::ZERO;
    let mut seen_running = false;
    loop {
        let asked = Instant::now();
        let status = crate::bridge::index_status(app.state());
        slowest = slowest.max(asked.elapsed());
        seen_running |= status.running;
        if !status.running && status.last_run.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    app.state::<Indexing>().stop();
    run.join().unwrap();
    assert!(seen_running, "the status shows the run while it goes");
    assert!(
        slowest < Duration::from_millis(100),
        "the status answers at once while indexing ({slowest:?})"
    );

    let status = app.state::<Indexing>().status();
    assert!(!status.running);
    assert_eq!(status.problem, None);
    assert_eq!(
        status.last_run,
        Some(IndexSummary {
            sessions: 22,
            read: 22,
            ..IndexSummary::default()
        })
    );
    let progress = status.progress.unwrap();
    assert_eq!(
        (progress.job.as_str(), progress.done, progress.total),
        (JOB, 22, Some(22))
    );
    let counts: Vec<u64> = status.stores.iter().map(|store| store.sessions).collect();
    assert_eq!(counts, [12, 10]);

    let events: Vec<Value> = events.try_iter().collect();
    assert!(
        events.len() >= 3,
        "the run is announced, followed and finished"
    );
    assert_eq!(events[0]["running"], true);
    let done: Vec<u64> = events
        .iter()
        .filter_map(|event| event["progress"]["done"].as_u64())
        .collect();
    assert!(done.windows(2).all(|pair| pair[0] <= pair[1]), "{done:?}");
    let last = events.last().unwrap();
    assert_eq!(last["running"], false);
    assert_eq!(last["progress"]["done"], 22);
    assert_eq!(last["lastRun"]["sessions"], 22);
}

/// The data the interface's mock backend serves (`bun run mock:data`): the
/// fixture corpus as the core indexes it, with each session's transcript.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MockData {
    note: &'static str,
    /// The core's limits the mock serves within: rows per page, and the
    /// characters of a tool's output a transcript page carries.
    limits: MockLimits,
    index_status: IndexStatus,
    sessions: Vec<Session>,
    /// The library's list of every session, as the core pages it.
    library: Vec<crate::db::SessionRow>,
    /// The sidebar's projects, counted under Everything.
    projects: Vec<crate::db::ProjectSummary>,
    /// Each session's messages, by `<source>:<id>`.
    transcripts: std::collections::BTreeMap<String, Vec<Message>>,
    /// The version the mock runs as, the one its diagnostics name.
    app_version: String,
    /// The space the mock's archive and index take.
    storage: MockStorage,
    /// Every setting at its default, as on a fresh install.
    default_settings: crate::db::Settings,
    /// What Copy diagnostics copies, as the core writes it for the corpus on
    /// the [`mock_system`], with the archive and index sizes the mock
    /// serves.
    diagnostics: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MockLimits {
    max_page: u32,
    output_cap: usize,
}

/// The space the mock's archive takes, in bytes by source id, until it is
/// purged, and its index's, in bytes: a plausible size for the corpus.
#[derive(Serialize)]
struct MockStorage {
    archive: std::collections::BTreeMap<&'static str, u64>,
    index: u64,
}

/// Writes the mock backend's data from the fixture corpus, to
/// `MOCK_DATA_PATH` (`bun run mock:data` sets it).
#[test]
#[ignore = "writes the mock backend's data; run by `bun run mock:data`"]
fn export_mock_data() {
    crate::test_support::fixture_repos();
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    let mut status = IndexStatus::default();
    let summary = index_stores(&mut index, &corpus.stores(), |update| {
        apply(&mut status, update);
    })
    .unwrap();
    status.last_run = Some(summary);
    // The stores as the repository holds them, not the temporary copy.
    for store in &mut status.stores {
        let name = Path::new(&store.path)
            .file_name()
            .unwrap()
            .to_string_lossy();
        store.path = format!("fixtures/{name}");
    }

    // Newest first, as the library lists them, in an order that never varies.
    let mut stored = index.sessions_by_last_active(u32::MAX).unwrap();
    stored.sort_by(|a, b| {
        let (a, b) = (&a.session, &b.session);
        b.last_active
            .cmp(&a.last_active)
            .then_with(|| (a.source.id(), &a.id).cmp(&(b.source.id(), &b.id)))
    });
    let mut transcripts = std::collections::BTreeMap::new();
    for session in &stored {
        let key = format!("{}:{}", session.session.source.id(), session.session.id);
        transcripts.insert(key, index.messages(session.row_id).unwrap());
    }
    let library = index
        .session_page(
            crate::db::SessionFilter::Everything,
            None,
            0,
            u32::MAX,
            &Default::default(),
        )
        .unwrap()
        .rows;
    let projects = index
        .project_list(crate::db::SessionFilter::Everything)
        .unwrap()
        .projects;
    let storage = MockStorage {
        archive: [("claudeCode", 2_412_000), ("codex", 386_000)].into(),
        index: 1_250_000,
    };
    let archive: Vec<_> = storage
        .archive
        .iter()
        .map(|(source, bytes)| crate::bridge::SourceBytes {
            source: Source::from((*source).to_owned()),
            bytes: *bytes,
        })
        .collect();
    let diagnostics = crate::diagnostics::report(
        &mock_system(),
        &status.stores,
        Ok(&index.session_tallies().unwrap()),
        &archive,
        storage.index,
    );
    let data = MockData {
        note: "Generated from the fixture corpus by `bun run mock:data`. Synthetic data only (D-98).",
        limits: MockLimits {
            max_page: crate::bridge::MAX_PAGE,
            output_cap: crate::db::OUTPUT_CAP,
        },
        index_status: status,
        library,
        projects,
        sessions: stored.into_iter().map(|stored| stored.session).collect(),
        transcripts,
        app_version: mock_system().app,
        storage,
        default_settings: crate::db::Settings::default(),
        diagnostics,
    };
    let path = std::env::var_os("MOCK_DATA_PATH").expect("MOCK_DATA_PATH names the output file");
    let mut json = serde_json::to_string_pretty(&data).unwrap();
    json.push('\n');
    fs::write(path, json).unwrap();
}

#[test]
fn a_run_counts_the_files_it_writes_so_lists_refresh_only_on_change() {
    let corpus = Corpus::new();
    let (_data, mut index) = temp_index();
    let mut status = IndexStatus::default();
    let first = index_stores(&mut index, &corpus.stores(), |update| {
        apply(&mut status, update);
    })
    .unwrap();
    assert_eq!(status.written, first.read + first.resumed);
    assert!(status.written > 0);

    let mut again = IndexStatus::default();
    index_stores(&mut index, &corpus.stores(), |update| {
        apply(&mut again, update)
    })
    .unwrap();
    assert_eq!(again.written, 0, "nothing changed, so nothing to refresh");
}
