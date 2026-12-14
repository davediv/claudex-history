//! The index: the app's own SQLite database in its data folder (D-93).
//!
//! It holds every session and its messages in structured form, so the
//! transcript, search and stats read from the index alone; the archive and
//! the stores are needed only to build it. Derived tables can be cleared and
//! rebuilt without touching the person's own data (NFR-10); see
//! `schema/0001_base.sql` for how the two are told apart.

mod content;
mod diagnostics;
mod find;
mod library;
pub mod migrations;
mod privacy;
mod projects;
mod search;
mod settings;
mod subagents;
mod tags;
mod transcript;
mod usage;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::model::{
    Message, MessageKind, Session, SessionKind, Source, SubagentLink, Timestamp, TitleCandidates,
    TokenCounts, Usage,
};
use crate::reader::{Position, ReadReport, SessionFile};

pub use diagnostics::SessionTally;
pub use find::{FindHit, FindPart};
pub use library::{ChipFilters, SessionFilter, SessionPage, SessionRow};
pub use privacy::{ExcludedProject, RemovedSession};
pub use projects::{ProjectList, ProjectSummary, ProjectTimeline, SourceCount, UnplacedSession};
pub use search::{
    SearchGroup, SearchHit, SearchKind, SearchOrder, SearchQuery, SearchResults, Searched,
    SnippetPiece, SuggestKind, quoted, searched,
};
pub use settings::{Settings, Theme};
pub use subagents::SubagentSummary;
pub use tags::{MarkCounts, SessionMarks, TAG_MAX_CHARS, TagCount, TagName};
pub use transcript::{OUTPUT_CAP, SessionDetail, TranscriptEntry, TranscriptPage, TranscriptView};
pub use usage::{
    Activity, ActivityDay, Bucket, DayRange, ModelSpend, ProjectSpend, SourceSpend, Spend,
    UsagePoint, UsageQuery, UsageStats, UsageSummary,
};

/// A query over messages, with the columns [`read_messages`] reads.
macro_rules! select_messages {
    ($tail:literal) => {
        concat!(
            "SELECT ord, time, author, context, abandoned, content, compressed, usage_model,
                input_tokens, cache_read_tokens, cache_write_tokens, output_tokens,
                reasoning_tokens
            FROM messages ",
            $tail
        )
    };
}
pub(crate) use select_messages;

/// One step of a walk down a family of sessions: as `child`, the subagents
/// of each session the walk `$walk` reached, by its `source` and
/// `session_id`. Each step starts from the row it reached, as `CROSS JOIN`
/// keeps it, and finds a session's subagents by their parent, as the `+`
/// before their kind keeps it: left to choose, SQLite scans every subagent
/// for each row instead.
macro_rules! subagents_of {
    ($walk:literal) => {
        concat!(
            "CROSS JOIN sessions AS child ON child.source = ",
            $walk,
            ".source AND child.parent_session_id = ",
            $walk,
            ".session_id AND +child.kind = 'subagent'"
        )
    };
}
use subagents_of;

/// The index's file name in the data folder.
pub const FILE_NAME: &str = "index.sqlite";

/// The bytes the index in `data_dir` takes, its write-ahead log included.
pub fn index_bytes(data_dir: &Path) -> u64 {
    ["", "-wal", "-shm"]
        .iter()
        .filter_map(|suffix| std::fs::metadata(data_dir.join(format!("{FILE_NAME}{suffix}"))).ok())
        .map(|metadata| metadata.len())
        .sum()
}

/// Why the index could not be opened, read or written.
#[derive(Debug)]
pub enum DbError {
    /// The database was written by a newer version of the app. It is left
    /// exactly as it was.
    NewerVersion {
        /// The database file.
        path: PathBuf,
        /// Its schema version.
        found: u32,
        /// The newest schema this build reads.
        supported: u32,
    },
    /// SQLite reported an error.
    Sqlite(rusqlite::Error),
    /// Stored content could not be encoded or decoded.
    Content(io::Error),
    /// A setting was given a name or value it cannot take; nothing changed.
    InvalidSetting(String),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NewerVersion {
                path,
                found,
                supported,
            } => write!(
                f,
                "The library at {} was written by a newer version of Claudex History \
                 (schema {found}; this version reads up to {supported}). Update the app to \
                 open it. The library was left unchanged.",
                path.display()
            ),
            Self::Sqlite(error) => write!(f, "The library database failed: {error}"),
            Self::Content(error) => write!(f, "A stored message could not be read: {error}"),
            Self::InvalidSetting(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for DbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NewerVersion { .. } | Self::InvalidSetting(_) => None,
            Self::Sqlite(error) => Some(error),
            Self::Content(error) => Some(error),
        }
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl From<io::Error> for DbError {
    fn from(error: io::Error) -> Self {
        Self::Content(error)
    }
}

impl From<serde_json::Error> for DbError {
    fn from(error: serde_json::Error) -> Self {
        Self::Content(error.into())
    }
}

/// Where a session's original file stands (§5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SessionState {
    /// Its file is still in the store.
    SourcePresent,
    /// Its file is gone; it is served from the archive (D-22).
    SourceDeleted,
    /// The person removed it from the app.
    Removed,
}

/// How a store was found (§5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum StoreOrigin {
    /// The source's default location.
    Default,
    /// A location the source was configured to use instead.
    Relocated,
    /// A folder the person added in settings (D-67).
    ExtraFolder,
}

/// Whether a store's folder is there (§5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum StoreState {
    /// The folder exists.
    Found,
    /// The folder is gone.
    Missing,
}

/// A session as the index holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredSession {
    /// Its row in the index, which its messages refer to.
    pub row_id: i64,
    /// What was read about it.
    pub session: Session,
    /// Where its original file stands.
    pub state: SessionState,
    /// Its project's row, once resolved.
    pub project_id: Option<i64>,
}

/// A store as the index records it.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredStore {
    /// The source whose sessions it holds.
    pub source: Source,
    /// Its folder.
    pub path: String,
    /// How it was found.
    pub origin: StoreOrigin,
    /// Whether its folder was there when last looked at.
    pub state: StoreState,
    /// How many sessions it held when last listed.
    pub sessions: u64,
}

/// Which file a session was read from, as it was then: when the file still
/// matches, it has nothing new to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp {
    /// Where the file is.
    pub path: String,
    /// Its size on disk, in bytes.
    pub size: u64,
    /// When it was last modified, in milliseconds since the Unix epoch.
    pub modified: i64,
}

impl FileStamp {
    /// The stamp of a listed session file.
    pub fn of(file: &SessionFile) -> Self {
        Self {
            path: file.path.to_string_lossy().into_owned(),
            size: file.size,
            modified: file.modified.timestamp_millis(),
        }
    }
}

/// Whether a session's archive copy holds its file as it is now.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveState {
    /// The copy was made from the file as it was last read.
    Current,
    /// The file has changed since the copy was made: it is copied again.
    Behind,
}

/// How far a session has been read, and from which file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadState {
    /// The session's row.
    pub row_id: i64,
    /// Where its original file stands.
    pub state: SessionState,
    /// The file it was last read from; `None` before its first read.
    pub file: Option<FileStamp>,
    /// The file its archive copy was made from, as it was then; `None`
    /// while it has no copy.
    pub archived: Option<FileStamp>,
    /// The version of the reader that last read it; `None` once a rebuild
    /// asked for it to be read again.
    pub reader_version: Option<u32>,
    /// Where the next read of that file resumes.
    pub position: Position,
    /// The records its reads so far could not read.
    pub report: ReadReport,
}

impl ReadState {
    /// Whether its archive copy is current or behind; `None` without one.
    #[cfg(test)]
    pub fn archive_state(&self) -> Option<ArchiveState> {
        let archived = self.archived.as_ref()?;
        Some(match &self.file {
            Some(file) if file == archived => ArchiveState::Current,
            _ => ArchiveState::Behind,
        })
    }
}

/// One read of a session file, to record (see [`Index::record_read`]).
#[derive(Debug, Clone, Copy)]
pub struct RecordedRead<'a> {
    /// The session as now known, every read so far folded together.
    pub session: &'a Session,
    /// The row of the store its file was listed in.
    pub store_row: i64,
    /// The file it was read from.
    pub file: &'a SessionFile,
    /// The messages this read found.
    pub messages: &'a [Message],
    /// Where the next read resumes.
    pub position: Position,
    /// The records every read so far could not read.
    pub report: ReadReport,
    /// Whether this read started over, so the messages stored before it are
    /// replaced rather than added to.
    pub replace: bool,
    /// The version of the reader that read it.
    pub reader_version: u32,
}

/// A read of a session whose source was deleted, from its archive copy (see
/// [`Index::record_archive_read`]).
#[derive(Debug, Clone, Copy)]
pub struct ArchiveRead<'a> {
    /// The session's row.
    pub row_id: i64,
    /// The session as the copy shows it.
    pub session: &'a Session,
    /// Every message the copy holds.
    pub messages: &'a [Message],
    /// The records the read could not read.
    pub report: ReadReport,
    /// The version of the reader that read it.
    pub reader_version: u32,
}

/// The index as the app holds it: open, or unavailable with the reason the
/// person is shown — such as a library from a newer version of the app,
/// which is then left untouched.
pub enum Library {
    /// The index is open.
    Open(Mutex<Index>),
    /// The index could not be opened, for this reason.
    Unavailable(String),
}

impl Library {
    /// Opens the index in `data_dir`, keeping the reason when it cannot be.
    pub fn open_in(data_dir: &Path) -> Self {
        match Index::open_in(data_dir) {
            Ok(index) => Self::Open(Mutex::new(index)),
            Err(error) => Self::Unavailable(error.to_string()),
        }
    }

    /// Why the index could not be opened, if it could not.
    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Open(_) => None,
            Self::Unavailable(reason) => Some(reason),
        }
    }

    /// Runs `read` on the index: what it returns, or why the index could not
    /// be opened or the read failed, in a sentence a person can read.
    pub fn read<T>(&self, read: impl FnOnce(&Index) -> Result<T, DbError>) -> Result<T, String> {
        self.write(|index| read(index))
    }

    /// Runs `write` on the index, as [`read`](Self::read) runs a read.
    pub fn write<T>(
        &self,
        write: impl FnOnce(&mut Index) -> Result<T, DbError>,
    ) -> Result<T, String> {
        match self {
            // A caller that panicked mid-write leaves the index usable.
            Self::Open(index) => write(&mut crate::lock(index)).map_err(|error| error.to_string()),
            Self::Unavailable(reason) => Err(reason.clone()),
        }
    }

    /// The settings as saved; none when the index is unavailable or they
    /// cannot be read.
    pub fn settings(&self) -> Option<Settings> {
        self.read(Index::settings).ok()
    }
}

/// The app's index database.
pub struct Index {
    conn: Connection,
    /// The folder it is in: the app's data folder, which the archive is in
    /// too (D-93).
    folder: PathBuf,
}

impl Index {
    /// Opens the index in `data_dir`, creating it on first use.
    pub fn open_in(data_dir: &Path) -> Result<Self, DbError> {
        Self::open(&data_dir.join(FILE_NAME))
    }

    /// Opens the index at `path`, creating it if needed and applying any
    /// migrations it lacks. A database from a newer version of the app is
    /// refused before anything is written to it.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let mut conn = Connection::open(path)?;
        let found = migrations::current_version(&conn)?;
        let supported = migrations::latest_version();
        if found > supported {
            return Err(DbError::NewerVersion {
                path: path.to_owned(),
                found,
                supported,
            });
        }
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // Reading a session uses more statements than the default room of
        // 16: past it, each would be set up again for every session.
        conn.set_prepared_statement_cache_capacity(64);
        migrations::migrate(&mut conn, now_ms())?;
        let folder = path.parent().map(Path::to_owned).unwrap_or_default();
        Ok(Self { conn, folder })
    }

    /// What stops a statement running on this connection from another
    /// thread, such as a search a newer one replaces.
    pub fn interrupt_handle(&self) -> rusqlite::InterruptHandle {
        self.conn.get_interrupt_handle()
    }

    /// The index's connection, for tests that reach past its methods.
    #[cfg(test)]
    pub fn conn_for_tests(&self) -> &Connection {
        &self.conn
    }

    /// The folder the index is in: the app's data folder.
    pub fn data_dir(&self) -> &Path {
        &self.folder
    }

    /// Adds `session`, or updates it when its source and id are already
    /// indexed, and returns its row.
    pub fn upsert_session(&self, session: &Session, state: SessionState) -> Result<i64, DbError> {
        upsert_session(&self.conn, session, state)
    }

    /// The session `id` from `source`, if indexed.
    pub fn session(&self, source: &Source, id: &str) -> Result<Option<StoredSession>, DbError> {
        let found = self
            .conn
            .prepare_cached(SESSION_BY_ID)?
            .query_row(params![source.id(), id], read_session)
            .optional()?;
        Ok(found)
    }

    /// The row of the session `id` from `source`, if indexed.
    pub fn session_row(&self, source: &Source, id: &str) -> Result<Option<i64>, DbError> {
        let row = self
            .conn
            .prepare_cached("SELECT id FROM sessions WHERE source = ?1 AND session_id = ?2")?
            .query_row(params![source.id(), id], |row| row.get(0))
            .optional()?;
        Ok(row)
    }

    /// The most recently active sessions, newest first.
    pub fn sessions_by_last_active(&self, limit: u32) -> Result<Vec<StoredSession>, DbError> {
        self.sessions(SESSIONS_BY_LAST_ACTIVE, params![limit])
    }

    /// A project's most recently active sessions, newest first.
    pub fn sessions_by_project(
        &self,
        project_id: i64,
        limit: u32,
    ) -> Result<Vec<StoredSession>, DbError> {
        self.sessions(SESSIONS_BY_PROJECT, params![project_id, limit])
    }

    fn sessions(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<StoredSession>, DbError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let sessions = statement
            .query_map(params, read_session)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sessions)
    }

    /// Deletes a session and, with it, its messages.
    pub fn delete_session(&self, row_id: i64) -> Result<(), DbError> {
        self.conn
            .prepare_cached("DELETE FROM sessions WHERE id = ?1")?
            .execute([row_id])?;
        Ok(())
    }

    /// Puts a session in a project, or in none.
    pub fn set_session_project(&self, row_id: i64, project_id: Option<i64>) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE sessions SET project_id = ?2 WHERE id = ?1")?
            .execute(params![row_id, project_id])?;
        Ok(())
    }

    /// Adds the project rooted at `root_path`, or updates its name and remote,
    /// and returns its row.
    pub fn upsert_project(
        &self,
        root_path: &str,
        name: &str,
        remote: Option<&str>,
    ) -> Result<i64, DbError> {
        let row_id = self
            .conn
            .prepare_cached(
                "INSERT INTO projects (root_path, name, remote) VALUES (?1, ?2, ?3)
                ON CONFLICT (root_path) DO UPDATE SET name = excluded.name, remote = excluded.remote
                RETURNING id",
            )?
            .query_row(params![root_path, name, remote], |row| row.get(0))?;
        Ok(row_id)
    }

    /// Adds the store at `path` for `source`, or updates how it was found,
    /// whether it is there and how many sessions it holds, and returns its
    /// row.
    pub fn upsert_store(
        &self,
        source: &Source,
        path: &str,
        origin: StoreOrigin,
        state: StoreState,
        sessions: u64,
    ) -> Result<i64, DbError> {
        let row_id = self
            .conn
            .prepare_cached(
                "INSERT INTO stores (source, path, origin, state, session_count)
                VALUES (?1, ?2, ?3, ?4, ?5)
                ON CONFLICT (source, path) DO UPDATE SET origin = excluded.origin,
                    state = excluded.state, session_count = excluded.session_count
                RETURNING id",
            )?
            .query_row(
                params![
                    source.id(),
                    path,
                    to_text(&origin),
                    to_text(&state),
                    sessions
                ],
                |row| row.get(0),
            )?;
        Ok(row_id)
    }

    /// Every store recorded, by source and folder.
    #[cfg(test)]
    pub fn stores(&self) -> Result<Vec<StoredStore>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT source, path, origin, state, session_count FROM stores ORDER BY source, path",
        )?;
        let stores = statement
            .query_map([], |row| {
                Ok(StoredStore {
                    source: Source::from(row.get::<_, String>(0)?),
                    path: row.get(1)?,
                    origin: from_text(row.get(2)?)?,
                    state: from_text(row.get(3)?)?,
                    sessions: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(stores)
    }

    /// Appends `messages` to a session's, in one transaction. Each keeps its
    /// order; content is stored compressed when large.
    pub fn append_messages(
        &mut self,
        session_row: i64,
        messages: &[Message],
    ) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        insert_messages(&tx, session_row, messages)?;
        tx.commit()?;
        Ok(())
    }

    /// How far each indexed session from `source` has been read, and from
    /// which file, by session id.
    pub fn read_states(&self, source: &Source) -> Result<HashMap<String, ReadState>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT session_id, id, file_path, file_size, file_modified, read_offset,
                next_order, unrecognised_count, malformed_count, state, archived_path,
                archived_size, archived_modified, reader_version
            FROM sessions WHERE source = ?1",
        )?;
        let states = statement
            .query_map([source.id()], |row| {
                let state = ReadState {
                    row_id: row.get(1)?,
                    state: from_text(row.get(9)?)?,
                    file: file_stamp(row, 2)?,
                    archived: file_stamp(row, 10)?,
                    reader_version: row.get(13)?,
                    position: Position {
                        offset: row.get(5)?,
                        next_order: row.get(6)?,
                    },
                    report: ReadReport {
                        unrecognised: row.get(7)?,
                        malformed: row.get(8)?,
                    },
                };
                Ok((row.get(0)?, state))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(states)
    }

    /// Records that the session at `row_id` has an archive copy made from
    /// its file as `copied` stamps it.
    pub fn record_archived(&self, row_id: i64, copied: &FileStamp) -> Result<(), DbError> {
        self.conn
            .prepare_cached(
                "UPDATE sessions SET archived_path = ?2, archived_size = ?3,
                    archived_modified = ?4
                WHERE id = ?1",
            )?
            .execute(params![row_id, copied.path, copied.size, copied.modified])?;
        Ok(())
    }

    /// Sets where the original file of the session at `row_id` stands.
    pub fn set_state(&self, row_id: i64, state: SessionState) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE sessions SET state = ?2 WHERE id = ?1")?
            .execute(params![row_id, to_text(&state)])?;
        Ok(())
    }

    /// Sets a session's custom and generated titles to `titles`, the ones its
    /// source keeps outside its file (see
    /// [`Reader::titles`](crate::reader::Reader::titles)). Titles as they
    /// were write nothing, so a run that finds them unchanged costs no write.
    pub fn set_titles(&self, row_id: i64, titles: &TitleCandidates) -> Result<(), DbError> {
        self.conn
            .prepare_cached(
                "UPDATE sessions SET custom_title = ?2, generated_title = ?3
                WHERE id = ?1 AND (custom_title IS NOT ?2 OR generated_title IS NOT ?3)",
            )?
            .execute(params![row_id, titles.custom, titles.generated])?;
        Ok(())
    }

    /// Records one read of a session file in one transaction: the session as
    /// now known, the messages read (replacing those stored before when the
    /// read started over), the file it came from, where the next read
    /// resumes, and what its reads could not read. Returns the session's row.
    pub fn record_read(&mut self, read: &RecordedRead<'_>) -> Result<i64, DbError> {
        let tx = self.conn.transaction()?;
        let row_id = upsert_session(&tx, read.session, SessionState::SourcePresent)?;
        if read.replace {
            delete_messages(&tx, row_id)?;
        }
        insert_messages(&tx, row_id, read.messages)?;
        let file = FileStamp::of(read.file);
        tx.prepare_cached(
            "UPDATE sessions SET store_id = ?2, file_path = ?3, file_size = ?4,
                file_modified = ?5, read_offset = ?6, next_order = ?7,
                unrecognised_count = ?8, malformed_count = ?9, reader_version = ?10,
                read_problem = NULL
            WHERE id = ?1",
        )?
        .execute(params![
            row_id,
            read.store_row,
            file.path,
            file.size,
            file.modified,
            read.position.offset,
            read.position.next_order,
            read.report.unrecognised,
            read.report.malformed,
            read.reader_version,
        ])?;
        tx.commit()?;
        Ok(row_id)
    }

    /// Records a read of a session whose source was deleted from its archive
    /// copy, in one transaction: the session and its messages replace what
    /// was stored, and it stays marked source deleted. Where its file was is
    /// kept as it was.
    pub fn record_archive_read(&mut self, read: &ArchiveRead<'_>) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        upsert_session(&tx, read.session, SessionState::SourceDeleted)?;
        delete_messages(&tx, read.row_id)?;
        insert_messages(&tx, read.row_id, read.messages)?;
        tx.prepare_cached(
            "UPDATE sessions SET unrecognised_count = ?2, malformed_count = ?3,
                reader_version = ?4, read_problem = NULL
            WHERE id = ?1",
        )?
        .execute(params![
            read.row_id,
            read.report.unrecognised,
            read.report.malformed,
            read.reader_version,
        ])?;
        tx.commit()?;
        Ok(())
    }

    /// Records that the session at `row_id` could not be read again by the
    /// reader at `reader_version`, and why: it keeps what was stored, and
    /// is not tried again until a newer reader or a rebuild.
    pub fn record_read_problem(
        &self,
        row_id: i64,
        problem: &str,
        reader_version: u32,
    ) -> Result<(), DbError> {
        self.conn
            .prepare_cached(
                "UPDATE sessions SET read_problem = ?2, reader_version = ?3 WHERE id = ?1",
            )?
            .execute(params![row_id, problem, reader_version])?;
        Ok(())
    }

    /// How many sessions the library lists whose source was deleted: those
    /// a purge of the archive takes out of it.
    pub fn source_deleted_count(&self) -> Result<u32, DbError> {
        let count = self
            .conn
            .prepare_cached(
                "SELECT count(*) FROM sessions
                WHERE state = 'sourceDeleted' AND kind <> 'subagent'",
            )?
            .query_row([], |row| row.get(0))?;
        Ok(count)
    }

    /// Forgets every archive copy (D-86): the sessions only a copy kept,
    /// those whose source was deleted, leave the index with their messages,
    /// and no session is recorded as copied. Returns how many left.
    pub fn purge_archived(&mut self) -> Result<usize, DbError> {
        let tx = self.conn.transaction()?;
        let gone = tx.execute("DELETE FROM sessions WHERE state = 'sourceDeleted'", [])?;
        tx.execute(
            "UPDATE sessions SET archived_path = NULL, archived_size = NULL,
                archived_modified = NULL
            WHERE archived_path IS NOT NULL",
            [],
        )?;
        tx.commit()?;
        Ok(gone)
    }

    /// Asks for every session to be read again from the start, from its
    /// source or its archive copy: what a rebuild does (NFR-10). The request
    /// is kept in the index, so a rebuild cut short by quitting goes on at
    /// the next launch. The person's own data is not touched.
    pub fn reread_all(&self) -> Result<(), DbError> {
        self.conn
            .prepare_cached("UPDATE sessions SET reader_version = NULL")?
            .execute([])?;
        Ok(())
    }

    /// A session's messages, in order.
    pub fn messages(&self, session_row: i64) -> Result<Vec<Message>, DbError> {
        let mut statement = self
            .conn
            .prepare_cached(select_messages!("WHERE session_id = ?1 ORDER BY ord"))?;
        read_messages(statement.query([session_row])?)
    }

    /// Empties every derived table, keeping own-data tables and the schema's
    /// history, so a rebuild can refill the index (NFR-10).
    pub fn clear_derived(&mut self) -> Result<(), DbError> {
        // Every derived table is emptied together, so there is nothing for
        // foreign keys to enforce. With them off, SQLite empties each table
        // whole instead of row by row, and no cascade can reach own data.
        self.conn.pragma_update(None, "foreign_keys", false)?;
        let cleared = self.delete_derived();
        self.conn.pragma_update(None, "foreign_keys", true)?;
        cleared
    }

    fn delete_derived(&mut self) -> Result<(), DbError> {
        let tx = self.conn.transaction()?;
        for table in derived_tables(&tx)? {
            // The trigram index reads the text it removes from the word
            // index, which may be gone already: it is emptied whole.
            if table == search::TRIGRAM_TABLE {
                tx.execute(
                    &format!("INSERT INTO {table} ({table}) VALUES ('delete-all')"),
                    [],
                )?;
            } else {
                tx.execute(&format!("DELETE FROM \"{table}\""), [])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// Adds `session`, or updates it when its source and id are already indexed,
/// and returns its row.
fn upsert_session(
    conn: &Connection,
    session: &Session,
    state: SessionState,
) -> Result<i64, DbError> {
    let link = session.subagent.as_ref();
    let row_id = conn
        .prepare_cached(
            "INSERT INTO sessions (
            source, session_id, kind, state, parent_session_id, spawned_by, agent_type,
            agent_description, custom_title, generated_title, first_prompt, folder, folders,
            branch, models, started, last_active, usage, remote, agent_task, cli_versions
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
            ?19, ?20, ?21)
        ON CONFLICT (source, session_id) DO UPDATE SET
            kind = excluded.kind, state = excluded.state,
            parent_session_id = excluded.parent_session_id, spawned_by = excluded.spawned_by,
            agent_type = excluded.agent_type, agent_description = excluded.agent_description,
            custom_title = excluded.custom_title, generated_title = excluded.generated_title,
            first_prompt = excluded.first_prompt, folder = excluded.folder,
            folders = excluded.folders, branch = excluded.branch, models = excluded.models,
            started = excluded.started, last_active = excluded.last_active,
            usage = excluded.usage, remote = excluded.remote,
            agent_task = excluded.agent_task, cli_versions = excluded.cli_versions
        RETURNING id",
        )?
        .query_row(
            params![
                session.source.id(),
                session.id,
                to_text(&session.kind),
                to_text(&state),
                link.map(|link| &link.parent_id),
                link.and_then(|link| link.spawned_by.as_ref()),
                link.and_then(|link| link.agent_type.as_ref()),
                link.and_then(|link| link.description.as_ref()),
                session.titles.custom,
                session.titles.generated,
                session.titles.first_prompt,
                session.folder,
                serde_json::to_string(&session.folders)?,
                session.branch,
                serde_json::to_string(&session.models)?,
                session.started.map(|time| time.timestamp_millis()),
                session.last_active.map(|time| time.timestamp_millis()),
                serde_json::to_string(&session.usage)?,
                session.remote,
                link.and_then(|link| link.task.as_ref()),
                serde_json::to_string(&session.cli_versions)?,
            ],
            |row| row.get(0),
        )?;
    Ok(row_id)
}

/// Deletes the messages of the session at `row`, and their text from the
/// search index, as they are about to be read again.
fn delete_messages(conn: &Connection, row: i64) -> Result<(), DbError> {
    search::delete_text(conn, row)?;
    conn.prepare_cached("DELETE FROM messages WHERE session_id = ?1")?
        .execute([row])?;
    Ok(())
}

/// Inserts `messages` into a session's. Each keeps its order; content is
/// stored compressed when large.
fn insert_messages(
    conn: &Connection,
    session_row: i64,
    messages: &[Message],
) -> Result<(), DbError> {
    let mut encoder = content::Encoder::new()?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO messages (
            session_id, ord, time, author, context, kind, abandoned, content, compressed,
            usage_model, input_tokens, cache_read_tokens, cache_write_tokens,
            output_tokens, reasoning_tokens, marker
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
    )?;
    for message in messages {
        let (content, compressed) = encoder.encode(&message.kind)?;
        let usage = message.usage.as_ref();
        let tokens = usage.map(|usage| usage.tokens);
        insert.execute(params![
            session_row,
            message.order,
            message.time.map(|time| time.timestamp_millis()),
            to_text(&message.author),
            message.context.as_ref().map(to_text),
            message.kind.tag(),
            message.abandoned,
            content,
            compressed,
            usage.and_then(|usage| usage.model.as_ref()),
            tokens.map(|tokens| tokens.input),
            tokens.map(|tokens| tokens.cache_read),
            tokens.map(|tokens| tokens.cache_write),
            tokens.map(|tokens| tokens.output),
            tokens.map(|tokens| tokens.reasoning),
            match &message.kind {
                MessageKind::Marker(marker) => Some(to_text(&marker.kind)),
                _ => None,
            },
        ])?;
    }
    search::index_texts(conn, session_row, messages)?;
    Ok(())
}

/// The derived tables: every ordinary or virtual table that is neither own
/// data (`own_`) nor the schema's history. Shadow tables belong to their
/// virtual table and are cleared through it.
fn derived_tables(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut statement = conn.prepare(
        "SELECT name FROM pragma_table_list
        WHERE schema = 'main' AND type IN ('table', 'virtual')
            AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'
            AND name NOT LIKE 'own\\_%' ESCAPE '\\'
            AND name <> 'migrations'
        ORDER BY name",
    )?;
    statement.query_map([], |row| row.get(0))?.collect()
}

/// The messages a query over messages selected, decoding each one's content.
fn read_messages(rows: rusqlite::Rows<'_>) -> Result<Vec<Message>, DbError> {
    let mut messages = Vec::new();
    each_message(rows, |message| messages.push(message))?;
    Ok(messages)
}

/// Hands each message a query over messages selected to `visit`, decoded one
/// at a time, so a whole session is never held at once.
fn each_message(
    mut rows: rusqlite::Rows<'_>,
    mut visit: impl FnMut(Message),
) -> Result<(), DbError> {
    let mut decoder = content::Decoder::new()?;
    while let Some(row) = rows.next()? {
        let content = row.get_ref(5)?.as_blob().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(5, Type::Blob, Box::new(error))
        })?;
        let usage = match row.get::<_, Option<u64>>(8)? {
            None => None,
            Some(input) => Some(Usage {
                model: row.get(7)?,
                tokens: TokenCounts {
                    input,
                    cache_read: row.get(9)?,
                    cache_write: row.get(10)?,
                    output: row.get(11)?,
                    reasoning: row.get(12)?,
                },
            }),
        };
        visit(Message {
            order: row.get(0)?,
            time: to_time(row.get(1)?),
            author: from_text(row.get(2)?)?,
            context: row
                .get::<_, Option<String>>(3)?
                .map(from_text)
                .transpose()?,
            kind: decoder.decode(content, row.get(6)?)?,
            usage,
            abandoned: row.get(4)?,
        });
    }
    Ok(())
}

/// A query over sessions, with the columns [`read_session`] reads.
macro_rules! select_session {
    ($tail:literal) => {
        concat!(
            "SELECT id, source, session_id, kind, state, project_id, parent_session_id,
            spawned_by, agent_type, agent_description, custom_title, generated_title,
            first_prompt, folder, folders, branch, models, started, last_active, usage,
            remote, agent_task, cli_versions
            FROM sessions ",
            $tail
        )
    };
}

const SESSION_BY_ID: &str = select_session!("WHERE source = ?1 AND session_id = ?2");
const SESSIONS_BY_LAST_ACTIVE: &str = select_session!("ORDER BY last_active DESC LIMIT ?1");
const SESSIONS_BY_PROJECT: &str =
    select_session!("WHERE project_id = ?1 ORDER BY last_active DESC LIMIT ?2");

fn read_session(row: &Row<'_>) -> rusqlite::Result<StoredSession> {
    let subagent = row
        .get::<_, Option<String>>(6)?
        .map(|parent_id| -> rusqlite::Result<_> {
            Ok(SubagentLink {
                parent_id,
                spawned_by: row.get(7)?,
                agent_type: row.get(8)?,
                description: row.get(9)?,
                task: row.get(21)?,
            })
        })
        .transpose()?;
    let session = Session {
        source: Source::from(row.get::<_, String>(1)?),
        id: row.get(2)?,
        kind: from_text::<SessionKind>(row.get(3)?)?,
        subagent,
        titles: TitleCandidates {
            custom: row.get(10)?,
            generated: row.get(11)?,
            first_prompt: row.get(12)?,
        },
        folder: row.get(13)?,
        folders: from_json(row.get(14)?)?,
        branch: row.get(15)?,
        remote: row.get(20)?,
        models: from_json(row.get(16)?)?,
        cli_versions: from_json(row.get(22)?)?,
        started: to_time(row.get(17)?),
        last_active: to_time(row.get(18)?),
        usage: from_json(row.get(19)?)?,
    };
    Ok(StoredSession {
        row_id: row.get(0)?,
        session,
        state: from_text(row.get(4)?)?,
        project_id: row.get(5)?,
    })
}

/// The file stamp in the three columns from `at` (path, size, modified
/// time), when all three are set.
fn file_stamp(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<FileStamp>> {
    Ok(match (row.get(at)?, row.get(at + 1)?, row.get(at + 2)?) {
        (Some(path), Some(size), Some(modified)) => Some(FileStamp {
            path,
            size,
            modified,
        }),
        _ => None,
    })
}

/// A fieldless enum as the string it crosses the bridge as.
pub(crate) fn to_text<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        _ => unreachable!("a fieldless enum serialises as a string"),
    }
}

fn from_text<T: DeserializeOwned>(text: String) -> rusqlite::Result<T> {
    serde_json::from_value(serde_json::Value::String(text)).map_err(conversion_error)
}

fn from_json<T: DeserializeOwned>(json: String) -> rusqlite::Result<T> {
    serde_json::from_str(&json).map_err(conversion_error)
}

fn conversion_error(error: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
}

fn to_time(ms: Option<i64>) -> Option<Timestamp> {
    ms.and_then(Timestamp::from_timestamp_millis)
}

fn now_ms() -> i64 {
    Timestamp::from(std::time::SystemTime::now()).timestamp_millis()
}

#[cfg(test)]
mod tests;
