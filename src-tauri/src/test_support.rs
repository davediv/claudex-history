//! Builders the unit tests share.

use crate::model::{Author, Message, MessageKind, Source, Timestamp};

/// The source test sessions come from.
pub const TEST: Source = Source::new("test");

/// `time` (`HH:MM:SS`) on 2026-11-29, UTC.
pub fn at(time: &str) -> Timestamp {
    format!("2026-11-29T{time}Z").parse().unwrap()
}

/// A text message from `author`, with no time.
pub fn text(author: Author, text: &str) -> Message {
    Message::new(
        None,
        author,
        MessageKind::Text {
            text: text.into(),
            images: Vec::new(),
        },
    )
}

/// A text message from `author`, recorded at `time` (`HH:MM:SS`).
pub fn text_at(time: &str, author: Author, body: &str) -> Message {
    Message {
        time: Some(at(time)),
        ..text(author, body)
    }
}

/// A new, empty index in a temporary data folder, which it lives as long as.
pub fn temp_index() -> (tempfile::TempDir, crate::db::Index) {
    let dir = tempfile::tempdir().unwrap();
    let index = crate::db::Index::open_in(dir.path()).unwrap();
    (dir, index)
}

/// The fixture repositories the corpus's sessions worked in, created under
/// `/tmp/claudex-fixtures` by `fixtures/setup-repos.sh` when not there yet
/// (it does nothing once they are): their root.
pub fn fixture_repos() -> std::path::PathBuf {
    static SETUP: std::sync::Once = std::sync::Once::new();
    SETUP.call_once(|| {
        let status = std::process::Command::new("sh")
            .arg(fixtures().join("setup-repos.sh"))
            .stdout(std::process::Stdio::null())
            .status()
            .expect("sh runs fixtures/setup-repos.sh");
        assert!(status.success(), "fixtures/setup-repos.sh failed");
    });
    std::path::PathBuf::from("/tmp/claudex-fixtures")
}

/// The stores under `claude` and `codex`, found as the app finds them when
/// `CLAUDE_CONFIG_DIR` and `CODEX_HOME` point there.
pub fn stores_at(
    claude: &std::path::Path,
    codex: &std::path::Path,
) -> Vec<crate::indexer::stores::Store> {
    use crate::indexer::stores::{CLAUDE_CONFIG_DIR, CODEX_HOME, Environment, locate};

    let mut env = Environment::default();
    env.vars.insert(CLAUDE_CONFIG_DIR.into(), claude.into());
    env.vars.insert(CODEX_HOME.into(), codex.into());
    locate(&env)
}

/// Indexes `stores` into `index` in one run, as the app's first run does.
pub fn run(
    index: &mut crate::db::Index,
    stores: &[crate::indexer::stores::Store],
) -> crate::indexer::IndexSummary {
    crate::indexer::index_stores(index, stores, |_| {}).unwrap()
}

/// Every session in `index`, Claude Code's then Codex's, each by id: its
/// source, id and read state.
pub fn read_states(index: &crate::db::Index) -> Vec<(Source, String, crate::db::ReadState)> {
    [crate::reader::claude::SOURCE, crate::reader::codex::SOURCE]
        .into_iter()
        .flat_map(|source| {
            let mut states: Vec<_> = index.read_states(&source).unwrap().into_iter().collect();
            states.sort_by(|a, b| a.0.cmp(&b.0));
            states
                .into_iter()
                .map(move |(id, state)| (source.clone(), id, state))
        })
        .collect()
}

/// Waits up to `limit` for `done`, looking every 10 ms: how long it took, or
/// `None` if it never came.
pub fn until(
    limit: std::time::Duration,
    mut done: impl FnMut() -> bool,
) -> Option<std::time::Duration> {
    let started = std::time::Instant::now();
    while started.elapsed() < limit {
        if done() {
            return Some(started.elapsed());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    None
}

/// A copy of both fixture stores, to change freely.
pub struct Corpus {
    dir: tempfile::TempDir,
}

impl Corpus {
    /// A fresh copy of both fixture stores, in a folder of its own.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        copy_fixture_stores(dir.path());
        Self { dir }
    }

    /// The copy's Claude Code store.
    pub fn claude(&self) -> std::path::PathBuf {
        self.dir.path().join("claude")
    }

    /// The copy's Codex store.
    pub fn codex(&self) -> std::path::PathBuf {
        self.dir.path().join("codex")
    }

    /// The plain rollout's file in the copy (`cx-compact`).
    pub fn plain_rollout(&self) -> std::path::PathBuf {
        folders::plain_rollout_in(&self.codex())
    }

    /// Both of the copy's stores, with their readers.
    pub fn stores(&self) -> Vec<crate::indexer::stores::Store> {
        stores_at(&self.claude(), &self.codex())
    }

    /// The copy indexed whole into a new index, with the fixture
    /// repositories in place so its sessions resolve to their projects: the
    /// index's data folder, which the index lives as long as, and the index.
    pub fn indexed(&self) -> (tempfile::TempDir, crate::db::Index) {
        fixture_repos();
        let (data, mut index) = temp_index();
        run(&mut index, &self.stores());
        (data, index)
    }
}

/// The fixture corpus copied and indexed whole, as the app's first run
/// leaves it (see [`Corpus::indexed`]): the copy, the index's data folder and
/// the index.
pub fn indexed_corpus() -> (Corpus, tempfile::TempDir, crate::db::Index) {
    let corpus = Corpus::new();
    let (data, index) = corpus.indexed();
    (corpus, data, index)
}

/// The project named `name` as the sidebar lists it under Everything, if it
/// is there.
pub fn project_named(index: &crate::db::Index, name: &str) -> Option<crate::db::ProjectSummary> {
    index
        .project_list(crate::db::SessionFilter::Everything)
        .unwrap()
        .projects
        .into_iter()
        .find(|project| project.name == name)
}

/// The row of the project named `name`, which must be in the sidebar.
pub fn project_id(index: &crate::db::Index, name: &str) -> i64 {
    project_named(index, name)
        .unwrap_or_else(|| panic!("{name} is a project"))
        .id
}

/// A mock app built from this app's real configuration and identifier.
pub fn mock_app() -> tauri::App<tauri::test::MockRuntime> {
    tauri::test::mock_builder()
        .build(tauri::generate_context!(test = true))
        .expect("mock app")
}

/// A [mock app](mock_app) whose library is `index`, open, as the commands
/// find it.
pub fn app_with(index: crate::db::Index) -> tauri::App<tauri::test::MockRuntime> {
    use tauri::Manager;

    let app = mock_app();
    app.manage(crate::db::Library::Open(std::sync::Mutex::new(index)));
    app
}

/// Every payload `app` sends in `event`, as it sends them.
pub fn heard(
    app: &tauri::App<tauri::test::MockRuntime>,
    event: &str,
) -> std::sync::mpsc::Receiver<serde_json::Value> {
    use tauri::Listener;

    let (sender, received) = std::sync::mpsc::channel();
    app.listen(event, move |event| {
        let _ = sender.send(serde_json::from_str(event.payload()).unwrap());
    });
    received
}

/// The machine the mock backend's diagnostics name, and the tests', the
/// same wherever they run: its version is the one the mock's `appInfo`
/// gives.
pub fn mock_system() -> crate::diagnostics::System {
    crate::diagnostics::System {
        app: "0.1.0-mock".into(),
        os: "mock".into(),
        arch: "aarch64".into(),
    }
}

/// Asserts that `read`, a whole session, matches its `figure` in
/// fixtures/expected.json in what the figures of every source hold alike:
/// its kind, title, folders, branch and CLI versions, its messages counted
/// by author and kind, the records it could not read, and its usage by
/// model.
pub fn assert_matches_figure(read: &crate::reader::SessionRead, figure: &serde_json::Value) {
    use serde_json::{Value, json};

    let key = figure["key"].as_str().unwrap_or_default();
    let session = &read.session;
    assert_eq!(
        crate::db::to_text(&session.kind),
        figure["kind"],
        "{key} kind"
    );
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
    assert_eq!(json!(session.folders), figure["folders"], "{key} folders");
    assert_eq!(
        session.branch.as_deref(),
        figure["branch"].as_str(),
        "{key} branch"
    );
    assert_eq!(
        json!(session.cli_versions),
        figure["cliVersions"],
        "{key} CLI versions"
    );

    // The figures count messages without malformed lines, which the reader
    // keeps as unrecognised messages so they can be counted.
    let messages: Vec<&Message> = read.messages.iter().filter(|m| !m.is_malformed()).collect();
    let counts = &figure["messages"];
    assert_eq!(
        json!(messages.len()),
        figure["messageCount"],
        "{key} message count"
    );
    for tag in ["person", "agent", "context"] {
        let count = messages
            .iter()
            .filter(|m| crate::db::to_text(&m.author) == tag)
            .count();
        assert_eq!(json!(count), counts[tag], "{key} {tag} messages");
    }
    for tag in ["text", "thinking", "toolCall", "marker", "unrecognised"] {
        let count = messages.iter().filter(|m| m.kind.tag() == tag).count();
        assert_eq!(json!(count), counts[tag], "{key} {tag} messages");
    }
    let abandoned = messages.iter().filter(|m| m.abandoned).count();
    assert_eq!(json!(abandoned), counts["abandoned"], "{key} abandoned");
    assert_eq!(
        read.report,
        crate::reader::ReadReport {
            unrecognised: counts["unrecognised"].as_u64().unwrap(),
            malformed: figure["malformedLines"].as_u64().unwrap(),
        },
        "{key} report"
    );

    let by_model: serde_json::Map<String, Value> = session
        .usage
        .iter()
        .map(|usage| {
            let crate::model::TokenCounts {
                input,
                cache_read,
                cache_write,
                output,
                reasoning,
            } = usage.tokens;
            (
                usage.model.clone().unwrap_or_default(),
                json!({
                    "input": input,
                    "cacheRead": cache_read,
                    "cacheWrite": cache_write,
                    "output": output,
                    "reasoning": reasoning,
                    "total": input + cache_read + cache_write + output,
                }),
            )
        })
        .collect();
    assert_eq!(
        Value::Object(by_model),
        figure["tokensByModel"],
        "{key} usage by model"
    );
}

pub use folders::{
    BACKUP_ROLLOUT, CODEX_GRANDCHILD, CODEX_MAIN, CODEX_SUBAGENT, MAIN, PLAIN_ROLLOUT, SUBAGENT,
    SUBAGENTS, add_rollout, copy_fixture_stores, copy_tree, expected, expected_sessions,
    files_under, fill_flat_backup, fixtures, flat_backup, set_modified, snapshot,
};
pub use generated::{
    GENERATED_FOLDER, GENERATED_PROJECT, GeneratedSession, claude_record, write_claude_session,
};
pub use memory::{MemoryUse, measure_memory};
pub use watched::Watched;

/// The fixture corpus, and folder trees to copy and compare.
mod folders {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::hash::{DefaultHasher, Hasher};
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    /// The fixture corpus (`fixtures/` at the repository root). Tests read
    /// it in place and never write there; copy it to change it.
    pub fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures")
    }

    /// The fixture store's main Claude Code session (`cc-main`), and the
    /// subagents it started.
    pub const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
    pub const SUBAGENTS: [&str; 2] = ["ac0ffee0000000001", "ac0ffee0000000002"];
    pub const SUBAGENT: &str = SUBAGENTS[0];

    /// A plain Codex rollout the fixture store holds (`cx-compact`): its id,
    /// and its file's name.
    pub const PLAIN_ROLLOUT: &str = "c0de0000-0000-7000-8000-000000000009";
    const PLAIN_ROLLOUT_NAME: &str =
        "rollout-2026-11-26T12-00-00-c0de0000-0000-7000-8000-000000000009.jsonl";

    /// The fixture store's main Codex rollout (`cx-cli-main`), the subagent
    /// it started, and the subagent that one started.
    pub const CODEX_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";
    pub const CODEX_SUBAGENT: &str = "c0de0000-0000-7000-8000-000000000002";
    pub const CODEX_GRANDCHILD: &str = "c0de0000-0000-7000-8000-000000000003";

    /// The session a [flat backup](fill_flat_backup) holds that the stores
    /// do not.
    pub const BACKUP_ROLLOUT: &str = "c0de0000-0000-7000-8000-0000000000aa";

    /// Copies both fixture stores into `into`, as `into/claude` and
    /// `into/codex`.
    pub fn copy_fixture_stores(into: &Path) {
        copy_tree(&fixtures().join("claude"), &into.join("claude"));
        copy_tree(&fixtures().join("codex"), &into.join("codex"));
    }

    /// Fills `folder` as a flat folder of Codex rollouts, such as one the
    /// person added beside the stores (D-67): a copy of the plain rollout,
    /// which the stores hold too, and [`BACKUP_ROLLOUT`], which they do not.
    pub fn fill_flat_backup(folder: &Path) {
        fs::copy(plain_rollout(), folder.join(PLAIN_ROLLOUT_NAME)).unwrap();
        add_rollout(folder, BACKUP_ROLLOUT);
    }

    /// A [flat backup](fill_flat_backup) in a folder of its own.
    pub fn flat_backup() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        fill_flat_backup(folder.path());
        folder
    }

    /// Writes a copy of the plain rollout into `folder` as the session `id`.
    pub fn add_rollout(folder: &Path, id: &str) {
        let text = fs::read_to_string(plain_rollout())
            .unwrap()
            .replace(PLAIN_ROLLOUT, id);
        let path = folder.join(format!("rollout-2026-11-28T10-00-00-{id}.jsonl"));
        fs::write(path, text).unwrap();
    }

    /// The plain rollout's file in the Codex store `codex`.
    pub(super) fn plain_rollout_in(codex: &Path) -> PathBuf {
        codex.join("sessions/2026/11/26").join(PLAIN_ROLLOUT_NAME)
    }

    fn plain_rollout() -> PathBuf {
        plain_rollout_in(&fixtures().join("codex"))
    }

    /// Every file under `root`, by its path inside it.
    pub fn files_under(root: &Path) -> BTreeSet<PathBuf> {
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

    /// The figures the corpus must produce (`fixtures/expected.json`).
    pub fn expected() -> serde_json::Value {
        serde_json::from_slice(&fs::read(fixtures().join("expected.json")).unwrap()).unwrap()
    }

    /// The expected figures of each session from `source` (`claudeCode` or
    /// `codex`), or of every session.
    pub fn expected_sessions(source: Option<&str>) -> Vec<serde_json::Value> {
        let all = expected();
        all["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|session| source.is_none_or(|source| session["source"] == source))
            .cloned()
            .collect()
    }

    /// Sets the modified time of the file at `path`.
    pub fn set_modified(path: &Path, time: SystemTime) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// Copies the folder tree at `from` into `to`.
    pub fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    /// Each path under a folder, with its content hash (files only) and
    /// modified time.
    pub type Snapshot = BTreeMap<PathBuf, (Option<u64>, SystemTime)>;

    /// Every file and folder under `root`, with a hash of each file's
    /// content and each entry's modified time: two snapshots differ when
    /// anything was created, changed or deleted there (NFR-01).
    pub fn snapshot(root: &Path) -> Snapshot {
        fn visit(root: &Path, dir: &Path, into: &mut Snapshot) {
            let metadata = fs::metadata(dir).unwrap();
            let relative = dir.strip_prefix(root).unwrap().to_owned();
            into.insert(relative, (None, metadata.modified().unwrap()));
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(root, &path, into);
                } else {
                    let mut hasher = DefaultHasher::new();
                    hasher.write(&fs::read(&path).unwrap());
                    let modified = fs::metadata(&path).unwrap().modified().unwrap();
                    let relative = path.strip_prefix(root).unwrap().to_owned();
                    into.insert(relative, (Some(hasher.finish()), modified));
                }
            }
        }
        let mut entries = BTreeMap::new();
        visit(root, root, &mut entries);
        entries
    }
}

/// Heap use per thread, for tests that assert how much memory a read holds
/// (NFR-11).
mod memory {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    /// Counts what each thread has allocated, in every test build of the
    /// crate. The counts are per thread, so tests running in parallel do not
    /// see each other's allocations. The crate has no other allocator.
    #[global_allocator]
    static ALLOCATOR: CountingAllocator = CountingAllocator;

    thread_local! {
        /// Bytes allocated on this thread and not yet freed. Memory freed by
        /// another thread than the one that allocated it skews both threads'
        /// counts, which a single-threaded read never does.
        static LIVE: Cell<isize> = const { Cell::new(0) };
        /// The most `LIVE` has been since [`measure_memory`] reset it.
        static PEAK: Cell<isize> = const { Cell::new(0) };
    }

    struct CountingAllocator;

    fn count(change: isize) {
        // `try_with`: a thread being torn down may still free memory.
        let _ = LIVE.try_with(|live| {
            let now = live.get() + change;
            live.set(now);
            let _ = PEAK.try_with(|peak| peak.set(peak.get().max(now)));
        });
    }

    fn size(bytes: usize) -> isize {
        isize::try_from(bytes).unwrap_or(isize::MAX)
    }

    // SAFETY: every call is passed straight to the system allocator; the
    // counting around it neither allocates nor touches the memory.
    unsafe impl GlobalAlloc for CountingAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: the caller upholds `alloc`'s contract.
            let pointer = unsafe { System.alloc(layout) };
            if !pointer.is_null() {
                count(size(layout.size()));
            }
            pointer
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            // SAFETY: the caller upholds `alloc_zeroed`'s contract.
            let pointer = unsafe { System.alloc_zeroed(layout) };
            if !pointer.is_null() {
                count(size(layout.size()));
            }
            pointer
        }

        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            // SAFETY: the caller upholds `dealloc`'s contract.
            unsafe { System.dealloc(pointer, layout) };
            count(-size(layout.size()));
        }

        unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: the caller upholds `realloc`'s contract.
            let moved = unsafe { System.realloc(pointer, layout, new_size) };
            if !moved.is_null() {
                count(size(new_size) - size(layout.size()));
            }
            moved
        }
    }

    /// The heap use of a call, on the calling thread.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MemoryUse {
        /// The most it held at once beyond what was live when it began.
        pub peak: usize,
        /// What it still held when it returned, such as the value returned.
        pub retained: usize,
    }

    impl MemoryUse {
        /// What it held at its peak beyond what it returned: its working
        /// memory.
        pub fn working(&self) -> usize {
            self.peak.saturating_sub(self.retained)
        }
    }

    /// Calls `f` and measures its heap use on this thread.
    pub fn measure_memory<T>(f: impl FnOnce() -> T) -> (T, MemoryUse) {
        let start = LIVE.with(Cell::get);
        PEAK.with(|peak| peak.set(start));
        let value = f();
        let end = LIVE.with(Cell::get);
        let peak = PEAK.with(Cell::get);
        let above = |bytes: isize| usize::try_from(bytes - start).unwrap_or(0);
        let used = MemoryUse {
            peak: above(peak),
            retained: above(end),
        };
        (value, used)
    }
}

/// Long synthetic sessions, for tests of large input (NFR-11) and indexing.
mod generated {
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::path::Path;

    use chrono::{SecondsFormat, TimeDelta};
    use serde_json::{Value, json};

    use crate::model::Timestamp;

    /// What [`write_claude_session`] wrote.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct GeneratedSession {
        /// The file's size, in bytes.
        pub bytes: u64,
        /// The prompts written, one per turn.
        pub turns: u64,
        /// The messages a read of the whole file returns, each tool result
        /// in its call: four per turn.
        pub messages: u64,
        /// The replies, each recording its usage once (D-106): two per turn.
        pub replies: u64,
        /// The longest line, in bytes, line ending included.
        pub longest_line: u64,
    }

    /// The folder the session records, one of the fixture folders.
    pub const GENERATED_FOLDER: &str = "/tmp/claudex-fixtures/scratch-notes";

    /// The project folder Claude Code keeps sessions from
    /// [`GENERATED_FOLDER`] in, under its store's `projects/`.
    pub const GENERATED_PROJECT: &str = "-tmp-claudex-fixtures-scratch-notes";

    /// A Claude Code conversation record of `kind` in session `session_id`,
    /// `uuid` after `parent`, written at `time`, with the fields every one
    /// carries — in [`GENERATED_FOLDER`] on branch `main`, from entrypoint
    /// `cli` — and `fields`.
    pub fn claude_record(
        kind: &str,
        session_id: &str,
        uuid: &str,
        parent: Option<&str>,
        time: &str,
        fields: Value,
    ) -> Value {
        let mut record = json!({
            "parentUuid": parent,
            "isSidechain": false,
            "userType": "external",
            "cwd": GENERATED_FOLDER,
            "sessionId": session_id,
            "version": "2.1.332",
            "gitBranch": "main",
            "entrypoint": "cli",
            "type": kind,
            "uuid": uuid,
            "timestamp": time,
        });
        if let (Some(record), Value::Object(fields)) = (record.as_object_mut(), fields) {
            record.extend(fields);
        }
        record
    }

    /// Writes a synthetic Claude Code transcript of at least `size` bytes to
    /// `path`, whose file name should be `<session id>.jsonl`.
    ///
    /// It is shaped like a long real session (D-07, D-08): each turn is a
    /// typed prompt; a reply in two records, thinking then a command, that
    /// repeat one usage; the command's output, recorded twice as Claude Code
    /// does (in the result and in its structured copy); a closing reply; and
    /// plumbing that holds no message (a file-history snapshot, an
    /// attachment in the uuid chain, and a request blob). Its records chain
    /// by uuid with no branch, start at 2026-11-20T09:00:00Z in
    /// [`GENERATED_FOLDER`] on branch `main`, from entrypoint `cli`.
    /// Everything is synthetic (D-98).
    pub fn write_claude_session(path: &Path, size: u64) -> GeneratedSession {
        let session_id = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_suffix(".jsonl"))
            .unwrap_or("c1a0de00-0000-4000-8000-0000000000ff")
            .to_owned();
        let start: Timestamp = "2026-11-20T09:00:00Z".parse().expect("a valid time");
        let mut out = BufWriter::new(File::create(path).expect("create the session file"));
        let mut written = GeneratedSession {
            bytes: 0,
            turns: 0,
            messages: 0,
            replies: 0,
            longest_line: 0,
        };
        let mut record = 0_u64;
        let mut parent: Option<String> = None;
        let mut write = |line: Value, written: &mut GeneratedSession| {
            let line = format!("{line}\n");
            out.write_all(line.as_bytes())
                .expect("write the session file");
            written.bytes += line.len() as u64;
            written.longest_line = written.longest_line.max(line.len() as u64);
        };
        while written.bytes < size {
            let turn = written.turns;
            let mut next = || {
                record += 1;
                let uuid = format!("c1a0de99-0000-4000-9000-{record:012x}");
                let time = (start + TimeDelta::seconds(record as i64 * 2))
                    .to_rfc3339_opts(SecondsFormat::Millis, true);
                let previous = parent.replace(uuid.clone());
                (uuid, previous, time)
            };
            let entry = |kind: &str,
                         (uuid, parent, time): (String, Option<String>, String),
                         fields: Value| {
                claude_record(kind, &session_id, &uuid, parent.as_deref(), &time, fields)
            };
            let usage = json!({
                "input_tokens": 4,
                "cache_creation_input_tokens": 200,
                "cache_read_input_tokens": 9_000,
                "output_tokens": 300,
                "output_tokens_details": { "thinking_tokens": 40 },
            });
            let call_id = format!("toolu_01GEN{turn:019}");
            let output = filler(turn, 6_000, "\n");

            let prompt = format!("Turn {turn}: {}", filler(turn + 1, 400, " "));
            write(
                entry(
                    "user",
                    next(),
                    json!({ "message": { "role": "user", "content": prompt } }),
                ),
                &mut written,
            );
            let reply = format!("msg_01GEN{turn:015}A");
            for (index, block) in [
                json!({ "type": "thinking", "thinking": filler(turn + 2, 1_000, " "), "signature": "R0VORVJBVEVE" }),
                json!({ "type": "tool_use", "id": call_id, "name": "Bash", "input": { "command": format!("bun run build --step {turn}"), "description": "Run one build step" } }),
            ]
            .into_iter()
            .enumerate()
            {
                write(
                    entry(
                        "assistant",
                        next(),
                        json!({
                            "message": { "id": reply, "type": "message", "role": "assistant", "model": "claude-opus-4-5-20251101", "content": [block], "stop_reason": "tool_use", "usage": usage },
                            "requestId": format!("req_01GEN{turn:015}A"),
                            "apiBlockIndex": index,
                        }),
                    ),
                    &mut written,
                );
            }
            write(
                entry(
                    "user",
                    next(),
                    json!({
                        "message": { "role": "user", "content": [{ "tool_use_id": call_id, "type": "tool_result", "content": output, "is_error": false }] },
                        "toolUseResult": { "stdout": output, "stderr": "", "interrupted": false, "isImage": false },
                    }),
                ),
                &mut written,
            );
            write(
                entry(
                    "attachment",
                    next(),
                    json!({ "attachment": { "type": "edited_text_file", "filename": format!("{GENERATED_FOLDER}/build-{turn}.log"), "snippet": filler(turn + 3, 1_500, "\n") } }),
                ),
                &mut written,
            );
            write(
                entry(
                    "assistant",
                    next(),
                    json!({
                        "message": { "id": format!("msg_01GEN{turn:015}B"), "type": "message", "role": "assistant", "model": "claude-opus-4-5-20251101", "content": [{ "type": "text", "text": filler(turn + 4, 800, " ") }], "stop_reason": "end_turn", "usage": usage },
                        "requestId": format!("req_01GEN{turn:015}B"),
                        "apiBlockIndex": 0,
                    }),
                ),
                &mut written,
            );
            write(
                json!({ "type": "file-history-snapshot", "messageId": format!("c1a0de99-0000-4000-9000-{record:012x}"), "snapshot": { "trackedFileBackups": { format!("build-{turn}.log"): { "backupFileName": filler(turn + 5, 1_200, "-"), "version": turn } } }, "isSnapshotUpdate": false }),
                &mut written,
            );
            write(
                json!({ "type": "api-request-blob", "hash": format!("blob_GEN{turn:012}"), "message": { "role": "user", "content": filler(turn + 6, 4_000, " ") } }),
                &mut written,
            );
            written.turns += 1;
            written.messages += 4;
            written.replies += 2;
        }
        out.flush().expect("write the session file");
        written
    }

    /// About `bytes` bytes of words, chosen from `seed`, joined by
    /// `separator` every eight words and by spaces otherwise.
    fn filler(seed: u64, bytes: usize, separator: &str) -> String {
        const WORDS: [&str; 16] = [
            "build", "step", "linker", "crate", "checksum", "passed", "cached", "nightly",
            "ranking", "index", "harbor", "quartz", "notes", "fixture", "warm", "cold",
        ];
        let mut text = String::with_capacity(bytes + 16);
        let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let mut word = 0;
        while text.len() < bytes {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            if word > 0 {
                text.push_str(if word % 8 == 0 { separator } else { " " });
            }
            text.push_str(WORDS[(state >> 60) as usize]);
            word += 1;
        }
        text
    }
}

/// The indexing service watching a copy of the fixture stores, as the app
/// runs it (FEAT-P2-002), quickly paced.
mod watched {
    use std::path::{Path, PathBuf};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use serde_json::json;
    use tauri::Manager;
    use tauri::test::MockRuntime;

    use super::{Corpus, mock_app, stores_at, until};
    use crate::db::{Index, Library};
    use crate::indexer::watch::{self, WatchConfig};
    use crate::indexer::{IndexStatus, Indexing, RunOptions, follow_settings};

    /// Paces the service quickly, so the tests need not wait on it.
    fn quick() -> WatchConfig {
        WatchConfig {
            debounce: Duration::from_millis(50),
            heartbeat: Duration::from_millis(200),
            run: RunOptions {
                copy_after: Duration::ZERO,
                grace: Duration::from_millis(300),
            },
        }
    }

    /// The service watching a corpus, indexing into a data folder whose
    /// library the app's commands find, as the app's do.
    pub struct Watched {
        /// The app the service runs in, for its state and commands.
        pub app: tauri::App<MockRuntime>,
        data: PathBuf,
        service: Option<JoinHandle<()>>,
    }

    impl Watched {
        /// Starts the service on `corpus`, indexing into `data`, with the
        /// library there open for the app's commands.
        pub fn start(corpus: &Corpus, data: &Path) -> Self {
            let app = mock_app();
            app.manage(Indexing::default());
            app.manage(Library::open_in(data));
            let (claude, codex) = (corpus.claude(), corpus.codex());
            let service = watch::start(
                app.handle(),
                data.to_owned(),
                move || stores_at(&claude, &codex),
                quick(),
            )
            .unwrap();
            Self {
                app,
                data: data.to_owned(),
                service: Some(service),
            }
        }

        /// Where indexing has got to.
        pub fn status(&self) -> IndexStatus {
            self.app.state::<Indexing>().status()
        }

        /// Waits for a finished run.
        pub fn settled(&self) {
            assert!(self.settled_when(|| true), "a run finishes");
        }

        /// Waits up to 20 s for a finished run after which `done` holds:
        /// whether one came.
        pub fn settled_when(&self, done: impl Fn() -> bool) -> bool {
            until(Duration::from_secs(20), || {
                let status = self.status();
                !status.running && status.last_run.is_some() && done()
            })
            .is_some()
        }

        /// Pauses or resumes indexing as the settings screen does.
        pub fn set_paused(&self, paused: bool) {
            let mut index = Index::open_in(&self.data).unwrap();
            let changes = json!({ "indexingPaused": paused });
            let settings = index.update_settings(changes.as_object().unwrap()).unwrap();
            follow_settings(self.app.handle(), &settings);
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            self.app.state::<Indexing>().stop();
            if let Some(service) = self.service.take() {
                let _ = service.join();
            }
        }
    }
}
