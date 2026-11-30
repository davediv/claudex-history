//! The titles Codex keeps outside its rollouts: `session_index.jsonl` in the
//! store and the `threads` table of its newest state database (D-14, D-48,
//! D-76).
//!
//! Both are caches Codex writes beside the rollouts, and either can be stale,
//! absent or unreadable; content always comes from the rollouts. So nothing
//! here fails a read: a file that cannot be read simply gives no titles.
//!
//! # Reading the state database without writing to the store
//!
//! Codex's state database is in WAL mode. Opening it the usual way, even
//! read-only, makes SQLite create `-wal` and `-shm` files beside it and write
//! to the shared-memory file, which is a write to the store (NFR-01, D-20).
//! It is opened instead as an immutable, read-only URI (`mode=ro&
//! immutable=1`): SQLite then takes no lock, creates no file and reads only
//! the main database file. The other way, copying the database and its
//! `-wal` to a temporary folder, would see writes Codex has not yet
//! checkpointed, but costs a copy of the file on every reload and still
//! races Codex's writes. Immutable reading is chosen because the threads
//! table is only the second source of a title: the session index, read
//! first, is where Codex appends a name as it is set, and a name still in the
//! WAL appears once Codex checkpoints (D-48, D-76). A read that races a
//! checkpoint and fails gives no titles from the database, never an error.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;

use crate::model::TitleCandidates;
use crate::reader::lines::Lines;

/// The session index's file name in a store.
const SESSION_INDEX: &str = "session_index.jsonl";

/// The titles of each store read, reloaded when its index files change.
#[derive(Debug, Default)]
pub(super) struct Titles {
    /// Where the state databases are, when not in the store (D-45).
    state_folder: Option<PathBuf>,
    stores: Mutex<HashMap<PathBuf, Arc<StoreTitles>>>,
}

/// The titles of one store, as its index files were when last loaded.
#[derive(Debug, Default)]
struct StoreTitles {
    stamp: Stamp,
    /// Session id → `thread_name` of its last line in the session index.
    named: HashMap<String, String>,
    /// Session id → `threads.name` in the newest state database.
    threads: HashMap<String, String>,
}

/// What the index files were when loaded: a change to either reloads them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Stamp {
    index: Option<FileStamp>,
    database: Option<(PathBuf, FileStamp)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl FileStamp {
    /// The stamp of the file at `path`; `None` when it is missing or is not a
    /// file.
    fn of(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

impl Titles {
    /// Titles read from the store's own state databases, or from those in
    /// `state_folder` when Codex keeps them elsewhere (`CODEX_SQLITE_HOME`).
    pub(super) fn new(state_folder: Option<PathBuf>) -> Self {
        Self {
            state_folder,
            stores: Mutex::default(),
        }
    }

    /// The custom and generated titles of session `id` in `store`: the
    /// session index's name as custom, the threads table's name as generated
    /// (D-09, D-14). The index files are read once per change, not per
    /// session.
    pub(super) fn of(&self, store: &Path, id: &str) -> TitleCandidates {
        let titles = self.load(store);
        TitleCandidates {
            custom: titles.named.get(id).cloned(),
            generated: titles.threads.get(id).cloned(),
            first_prompt: None,
        }
    }

    fn load(&self, store: &Path) -> Arc<StoreTitles> {
        let index = store.join(SESSION_INDEX);
        let database = newest_state_database(self.state_folder.as_deref().unwrap_or(store));
        let stamp = Stamp {
            index: FileStamp::of(&index),
            database: database.and_then(|path| Some((path.clone(), FileStamp::of(&path)?))),
        };
        if let Some(cached) = self.lock().get(store)
            && cached.stamp == stamp
        {
            return Arc::clone(cached);
        }
        let named = match stamp.index {
            Some(_) => read_index(&index),
            None => HashMap::new(),
        };
        let threads = match &stamp.database {
            Some((path, _)) => read_threads(path).unwrap_or_default(),
            None => HashMap::new(),
        };
        let loaded = Arc::new(StoreTitles {
            stamp,
            named,
            threads,
        });
        self.lock().insert(store.to_owned(), Arc::clone(&loaded));
        loaded
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Arc<StoreTitles>>> {
        // A panic elsewhere leaves only a cache behind: keep using it.
        self.stores.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One line of the session index.
#[derive(Deserialize)]
struct IndexEntry {
    id: String,
    #[serde(default)]
    thread_name: Option<String>,
}

/// The name of each session in the session index: for an id listed more than
/// once, its last line. Lines that do not parse are passed over, and a read
/// that fails part-way keeps what it read.
fn read_index(path: &Path) -> HashMap<String, String> {
    let mut named = HashMap::new();
    let Ok(mut lines) = Lines::open_path(path, false, 0) else {
        return named;
    };
    while let Ok(Some(line)) = lines.next_line() {
        let Ok(entry) = serde_json::from_slice::<IndexEntry>(line) else {
            continue;
        };
        match entry.thread_name.filter(|name| !name.trim().is_empty()) {
            Some(name) => named.insert(entry.id, name),
            None => named.remove(&entry.id),
        };
    }
    named
}

/// The state database with the highest schema version in `folder`
/// (`state_<N>.sqlite`).
fn newest_state_database(folder: &Path) -> Option<PathBuf> {
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let version: u64 = name
                .to_str()?
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse()
                .ok()?;
            Some((version, entry.path()))
        })
        .filter(|(_, path)| path.is_file())
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

/// The named threads in the state database at `path`, opened immutable and
/// read-only so no file in the store is created or changed (see the module
/// documentation).
fn read_threads(path: &Path) -> rusqlite::Result<HashMap<String, String>> {
    let connection = Connection::open_with_flags(
        immutable_uri(path),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut statement = connection.prepare("SELECT id, name FROM threads WHERE name <> ''")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    })?;
    let mut threads = HashMap::new();
    for row in rows {
        if let (id, Some(name)) = row? {
            threads.insert(id, name);
        }
    }
    Ok(threads)
}

/// An SQLite URI opening `path` read-only and immutable. Every byte of the
/// path other than unreserved characters and `/` is percent-encoded, so `?`,
/// `#` and `%` in a folder name keep their meaning.
fn immutable_uri(path: &Path) -> String {
    let mut uri = String::from(if path.is_absolute() {
        "file://"
    } else {
        "file:"
    });
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    uri
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codex_state_database_uri_escapes_the_path() {
        assert_eq!(
            immutable_uri(Path::new("/tmp/a b/c?#%/state_5.sqlite")),
            "file:///tmp/a%20b/c%3F%23%25/state_5.sqlite?mode=ro&immutable=1"
        );
        assert_eq!(
            immutable_uri(Path::new("state_5.sqlite")),
            "file:state_5.sqlite?mode=ro&immutable=1"
        );
    }

    #[test]
    fn the_newest_codex_state_database_has_the_highest_version() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "state_3.sqlite",
            "state_12.sqlite",
            "state_12.sqlite-wal",
            "state_x.sqlite",
            "thread_history_1.sqlite",
        ] {
            fs::write(dir.path().join(name), b"").unwrap();
        }
        fs::create_dir(dir.path().join("state_40.sqlite")).unwrap();
        assert_eq!(
            newest_state_database(dir.path()),
            Some(dir.path().join("state_12.sqlite"))
        );
        assert_eq!(newest_state_database(&dir.path().join("missing")), None);
    }

    #[test]
    fn the_last_codex_session_index_line_for_an_id_wins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SESSION_INDEX);
        fs::write(
            &path,
            concat!(
                r#"{"id":"a","thread_name":"First","updated_at":"x"}"#,
                "\n",
                "not json\n",
                r#"{"id":"b","thread_name":"Bee"}"#,
                "\n",
                r#"{"id":"a","thread_name":"Second"}"#,
                "\n",
                r#"{"id":"b","thread_name":"  "}"#,
                "\n",
                r#"{"id":"c","thread_name":"Unfinished"#,
            ),
        )
        .unwrap();
        let named = read_index(&path);
        assert_eq!(named.get("a").map(String::as_str), Some("Second"));
        assert_eq!(named.get("b"), None, "a blank last name clears the name");
        assert_eq!(named.get("c"), None, "an unfinished last line is not read");
    }
}
