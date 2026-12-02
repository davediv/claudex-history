//! Indexing: reads every session in the stores into the index, in the
//! background, reading only what changed since the last run (US-01, NFR-05).
//!
//! A run finds the stores (`stores.rs`), lists each one, keeps one copy of
//! each session (D-75), and then looks at each session file against what the
//! index recorded about it last time:
//!
//! - unchanged (same path, size and modified time): not read at all;
//! - a plain file that grew: read on from where the last read stopped, the
//!   new messages added to those stored (NFR-11);
//! - anything else (new, moved, shrunk, a compressed file rewritten): read
//!   from the start, replacing what was stored.
//!
//! A session last read by an older version of its reader than the one at
//! hand is read again from the start, as is every session after a rebuild
//! asks for it (`Index::reread_all`): from its file, or, once its source is
//! deleted, from its archive copy (D-50, D-93, NFR-10).
//!
//! A session the person removed is not read again, and one started in a
//! project they excluded is read only to learn its folder, then left out:
//! neither is indexed or archived (D-51).
//!
//! As it goes, a run puts each session it reads into its project
//! (`projects.rs`) when its folder is there, so the sidebar fills with the
//! list, and the rest once every session is read (D-95).
//!
//! While the archive is on, a run also copies each session it has not copied
//! as it now is into the archive (`archive.rs`, D-50). A session whose file
//! is no longer in any store is then marked source deleted and kept, read
//! from the index and the archive; with the archive off it leaves the
//! library (D-22, D-86).
//!
//! A run never creates, changes or deletes a file in a store (NFR-01); it
//! writes only to the index and the archive in the app's data folder.

#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod exclude_tests;
#[cfg(test)]
mod folders_tests;
#[cfg(test)]
mod read_only_tests;
#[cfg(test)]
mod rebuild_tests;
#[cfg(test)]
mod remove_tests;
pub mod stores;
#[cfg(test)]
mod tests;
pub mod watch;
#[cfg(test)]
mod watch_tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::archive::Archive;
use crate::bridge::{self, CoreEvent, Progress};
use crate::db::{
    ArchiveRead, DbError, FileStamp, Index, ReadState, RecordedRead, SessionState, Settings,
};
use crate::model::{MessageKind, Source};
use crate::projects::{Exclusion, Resolver};
use crate::reader::{self, Position, ReadError, Reader, SessionFile, SessionRead};
use stores::{Store, StoreReport};

/// The name indexing's progress goes by.
pub const JOB: &str = "index";

/// How often a run tells the interface how far it has got, at most.
const UPDATE_INTERVAL: Duration = Duration::from_millis(100);

/// What one run did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct IndexSummary {
    /// The sessions in the stores, each counted once.
    pub sessions: u64,
    /// Session files read from the start: new ones, and those changed in a
    /// way only a full read can follow.
    pub read: u64,
    /// Session files that grew, read on from where the last read stopped.
    pub resumed: u64,
    /// Session files unchanged since the last run, and not read.
    pub unchanged: u64,
    /// Session files that could not be read, such as a corrupt compressed
    /// file. What the index already held for them is kept.
    pub failed: u64,
}

/// Where indexing stands, as the interface shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    /// Whether a run is going on.
    pub running: bool,
    /// The stores the current or last run found, or found missing.
    pub stores: Vec<StoreReport>,
    /// How many sessions the current or last run has handled, of how many.
    pub progress: Option<Progress>,
    /// How many session files the current or last run has read, from the
    /// start or on from where it stopped: lists fetch again when it changes,
    /// not on every file handled.
    pub written: u64,
    /// Whether indexing is paused: nothing is read until it is resumed,
    /// across a relaunch too (D-94).
    pub paused: bool,
    /// What the last finished run did.
    pub last_run: Option<IndexSummary>,
    /// Why the last run stopped short, if it did.
    pub problem: Option<String>,
    /// How many times a command has changed the sessions listed, such as
    /// removing one: lists fetch again when it changes, paused or not.
    pub revision: u64,
    /// How many times the person has changed a session's star or tags
    /// (US-33, US-34): the lists and the sidebar's counts fetch again when
    /// it changes.
    pub marks: u64,
}

/// How far a run has got, as it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// The stores were found and listed.
    Stores(Vec<StoreReport>),
    /// `done` of `total` sessions were handled, `written` of them read.
    Progress {
        /// Sessions handled.
        done: u64,
        /// Sessions to handle.
        total: u64,
        /// Session files read so far, from the start or on.
        written: u64,
    },
}

/// What indexing one session file did: for a read, the session's row.
enum Outcome {
    Read(i64),
    Resumed(i64),
    Unchanged,
    /// It belongs to an excluded project, and was left out.
    Excluded,
    Failed(ReadError),
}

/// How a run treats what changes under it while the app watches the stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOptions {
    /// How old a session's archive copy must be before a run that finds it
    /// behind copies the session again, so a session being written is copied
    /// again every so often rather than on every message. Zero copies at
    /// once.
    pub copy_after: Duration,
    /// How long a session's file may be missing before the session is
    /// settled as having lost it: a file being renamed or moved meanwhile is
    /// found again first (D-46, D-94). Zero settles at once.
    pub grace: Duration,
}

impl RunOptions {
    /// Copies and settles at once, as a one-off run does.
    pub const IMMEDIATE: Self = Self {
        copy_after: Duration::ZERO,
        grace: Duration::ZERO,
    };
}

/// What runs remember between them: when each session's file was first
/// found missing, and which files were read and left out as belonging to an
/// excluded project, so they are not read again until they change or the
/// excluded projects do.
#[derive(Debug, Default)]
pub struct Memory {
    missing_since: HashMap<(Source, String), Instant>,
    left_out: HashMap<(Source, String), FileStamp>,
    left_out_for: Vec<Exclusion>,
}

/// What a run did, and what it left for a later run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutcome {
    /// What it did.
    pub summary: IndexSummary,
    /// When a run is next due for what this one left: a copy it put off, or
    /// a missing file whose grace runs out.
    pub next: Option<Instant>,
    /// Whether it stopped before reading every session, because indexing
    /// was paused.
    pub stopped: bool,
}

/// Indexes the sessions in `stores` into `index`, telling `update` how far it
/// has got. Reading a session file can fail without stopping the run; only a
/// failing index does. The app indexes through its service; tests and the
/// benchmark call this directly.
#[cfg(test)]
pub fn index_stores(
    index: &mut Index,
    stores: &[Store],
    update: impl FnMut(Update),
) -> Result<IndexSummary, DbError> {
    tidy_after_exit(index.data_dir());
    index_run(
        index,
        &stores.iter().collect::<Vec<_>>(),
        RunOptions::IMMEDIATE,
        &mut Memory::default(),
        &|| false,
        update,
    )
    .map(|outcome| outcome.summary)
}

/// Clears what a run the app's last exit cut short left in `data_dir`: copies
/// half written to the archive, and copies unpacked to be read again. A run
/// that ends normally leaves neither, so this is done once, before the first.
pub fn tidy_after_exit(data_dir: &Path) {
    if let Err(error) = Archive::in_data_dir(data_dir).clean_partials() {
        eprintln!("Claudex History: the archive could not be tidied: {error}");
    }
    let _ = std::fs::remove_dir_all(data_dir.join(UNPACKED));
}

/// Gives a run its turns, one per session it reads and writes.
pub trait Turns {
    /// Leave to read and write the next session, held until it is written;
    /// `None` when the run should stop instead.
    fn next(&self) -> Option<Turn<'_>>;
}

/// Leave to read and write one session, given back when dropped.
pub struct Turn<'a> {
    _gate: Option<std::sync::MutexGuard<'a, ()>>,
}

/// Turns for a run nothing else changes the library under, such as a
/// test's: a closure that says when to stop.
impl<F: Fn() -> bool> Turns for F {
    fn next(&self) -> Option<Turn<'_>> {
        (!self()).then_some(Turn { _gate: None })
    }
}

/// The turns of a run of the app's indexing service: it stops once indexing
/// is paused or the library is changed under it.
pub struct IndexingTurns<'a> {
    indexing: &'a Indexing,
    /// The changes made before the run started.
    changes: u64,
}

impl Turns for IndexingTurns<'_> {
    fn next(&self) -> Option<Turn<'_>> {
        let gate = crate::lock(&self.indexing.gate);
        let changed = self.indexing.changes.load(Ordering::SeqCst) != self.changes;
        (!self.indexing.paused() && !changed).then_some(Turn { _gate: Some(gate) })
    }
}

/// Indexes the sessions in `stores` into `index` as [`index_stores`] does,
/// with `options`, remembering in `memory` what a later run needs, and
/// stopping between sessions once `stop` says so.
pub fn index_run(
    index: &mut Index,
    stores: &[&Store],
    options: RunOptions,
    memory: &mut Memory,
    turns: &dyn Turns,
    mut update: impl FnMut(Update),
) -> Result<RunOutcome, DbError> {
    let archiving = index.settings()?.archive_enabled;
    let archive = Archive::in_data_dir(index.data_dir());
    let mut reports = Vec::with_capacity(stores.len());
    let mut store_rows = Vec::with_capacity(stores.len());
    let mut found: Vec<(usize, SessionFile)> = Vec::new();
    // Sources a store of which could not be listed: whether their sessions'
    // files are gone cannot be told this run.
    let mut unlisted: HashSet<Source> = HashSet::new();
    for (store, at) in stores.iter().zip(0..) {
        let (report, files) = stores::survey(store);
        if report.problem.is_some() {
            unlisted.insert(report.source.clone());
        }
        store_rows.push(index.upsert_store(
            &report.source,
            &report.path,
            report.origin,
            report.state,
            report.sessions,
        )?);
        reports.push(report);
        found.extend(files.into_iter().map(|file| (at, file)));
    }
    update(Update::Stores(reports));

    // A session the person removed is not read again (D-51).
    let removed = index.removed_keys()?;
    let excluded = index.exclusions()?;
    if memory.left_out_for != excluded {
        memory.left_out.clear();
        memory.left_out_for = excluded.clone();
    }
    if !removed.is_empty() {
        found.retain(|(_, file)| !removed.contains(&(file.source.clone(), file.id.clone())));
    }
    // One copy of each session, whichever store it was found in (D-75), the
    // most recently active first, so the library fills from the top.
    let mut files = reader::keep_preferred(found, |(_, file)| file);
    files.sort_by(|(_, a), (_, b)| b.modified.cmp(&a.modified).then(a.id.cmp(&b.id)));
    // What the index holds about each source's sessions, read at once.
    let mut states: HashMap<Source, HashMap<String, ReadState>> = HashMap::new();
    for store in stores {
        let source = &store.location.source;
        if !states.contains_key(source) {
            states.insert(source.clone(), index.read_states(source)?);
        }
    }

    // The sessions whose files this run lists.
    let listed: HashSet<(Source, String)> = files
        .iter()
        .map(|(_, file)| (file.source.clone(), file.id.clone()))
        .collect();

    // Sessions whose source is gone, to read again from their archive
    // copies: those an older reader read, or a rebuild asked for. One whose
    // file is back is read from the file instead.
    let rereads: Vec<(&Store, &String, &ReadState)> = states
        .iter()
        .filter_map(|(source, sessions)| {
            let store = stores
                .iter()
                .find(|store| &store.location.source == source)
                .copied()?;
            Some(
                sessions
                    .iter()
                    .filter(|(id, state)| {
                        state.state == SessionState::SourceDeleted
                            && !read_by(state, store.reader.as_ref())
                            && !listed.contains(&(source.clone(), (*id).clone()))
                    })
                    .map(move |(id, state)| (store, id, state)),
            )
        })
        .flatten()
        .collect();

    let total = (files.len() + rereads.len()) as u64;
    let mut summary = IndexSummary {
        sessions: files.len() as u64,
        ..IndexSummary::default()
    };
    update(Update::Progress {
        done: 0,
        total,
        written: 0,
    });
    let mut resolver = Resolver::default();
    let mut next: Option<Instant> = None;
    let mut stopped = false;
    for ((at, file), done) in files.iter().zip(1..) {
        let Some(_turn) = turns.next() else {
            stopped = true;
            break;
        };
        let store = &stores[*at];
        let state = states
            .get(&file.source)
            .and_then(|states| states.get(&file.id));
        let key = (file.source.clone(), file.id.clone());
        let stamp = FileStamp::of(file);
        let outcome = if memory.left_out.get(&key) == Some(&stamp) {
            Outcome::Excluded
        } else {
            index_file(index, store, store_rows[*at], file, state, &excluded)?
        };
        let row = match outcome {
            Outcome::Read(row) => {
                summary.read += 1;
                resolver.place(index, row)?;
                Some(row)
            }
            Outcome::Resumed(row) => {
                summary.resumed += 1;
                resolver.place(index, row)?;
                Some(row)
            }
            Outcome::Unchanged => {
                summary.unchanged += 1;
                let state = state.expect("an unchanged session was read before");
                // Its file is back, as it was before it went.
                if state.state == SessionState::SourceDeleted {
                    index.set_state(state.row_id, SessionState::SourcePresent)?;
                }
                Some(state.row_id)
            }
            Outcome::Excluded => {
                // Not a session of the library's.
                summary.sessions -= 1;
                memory.left_out.insert(key, stamp);
                None
            }
            Outcome::Failed(error) => {
                eprintln!("Claudex History: {error}");
                summary.failed += 1;
                None
            }
        };
        if let Some(row) = row
            && archiving
            && let Some(due) = archive_file(index, &archive, options, store, file, row, state)?
        {
            next = earliest(next, due);
        }
        update(Update::Progress {
            done,
            total,
            written: summary.read + summary.resumed,
        });
    }
    for ((store, id, state), done) in rereads.into_iter().zip(files.len() as u64 + 1..) {
        let turn = if stopped { None } else { turns.next() };
        let Some(_turn) = turn else {
            stopped = true;
            break;
        };
        if reread_from_archive(index, &archive, store.reader.as_ref(), id, state)? {
            summary.read += 1;
        } else {
            summary.failed += 1;
        }
        update(Update::Progress {
            done,
            total,
            written: summary.read + summary.resumed,
        });
    }
    resolver.place_all(index)?;

    memory
        .missing_since
        .retain(|session, _| !listed.contains(session));
    let now = Instant::now();
    for (source, sessions) in &states {
        if unlisted.contains(source) {
            continue;
        }
        for (id, state) in sessions {
            let key = (source.clone(), id.clone());
            if state.state != SessionState::SourcePresent || listed.contains(&key) {
                continue;
            }
            // A file renamed, moved or rewritten may be missing for a moment:
            // only one missing past its grace has lost its session's source.
            let due = *memory.missing_since.entry(key.clone()).or_insert(now) + options.grace;
            if due <= now {
                memory.missing_since.remove(&key);
                lose_source(index, &archive, archiving, source, id, state)?;
            } else {
                next = earliest(next, due);
            }
        }
    }
    Ok(RunOutcome {
        summary,
        next,
        stopped,
    })
}

/// The earlier of `next`, if any, and `due`.
fn earliest(next: Option<Instant>, due: Instant) -> Option<Instant> {
    Some(next.map_or(due, |next| next.min(due)))
}

/// Copies `file`, the session at `row`, with the files read with it into
/// the archive, unless its copy already holds it as it is now, or is behind
/// but younger than `options` lets a copy be replaced: then it returns when
/// the copy may be replaced. A copy that fails is reported and tried again
/// on the next run; the run goes on.
fn archive_file(
    index: &Index,
    archive: &Archive,
    options: RunOptions,
    store: &Store,
    file: &SessionFile,
    row: i64,
    state: Option<&ReadState>,
) -> Result<Option<Instant>, DbError> {
    let stamp = FileStamp::of(file);
    if let Some(copied) = state.and_then(|state| state.archived.as_ref()) {
        if copied == &stamp {
            return Ok(None);
        }
        if let Some(age) = archive.age(&file.source, &file.id)
            && age < options.copy_after
        {
            return Ok(Some(Instant::now() + (options.copy_after - age)));
        }
    }
    let copied = store
        .reader
        .companions(file)
        .map_err(|error| error.to_string())
        .and_then(|companions| {
            let files: Vec<PathBuf> = std::iter::once(file.path.clone())
                .chain(companions)
                .collect();
            archive
                .store(&file.source, &file.id, &store.location.path, &files)
                .map_err(|error| error.to_string())
        });
    match copied {
        Ok(_) => index.record_archived(row, &stamp)?,
        Err(error) => eprintln!(
            "Claudex History: session {} could not be archived: {error}",
            file.id
        ),
    }
    Ok(None)
}

/// Settles the session `id` from `source`, whose file is in no store any
/// more: with the archive on it stays, marked source deleted and read from
/// the index and its copy (D-22); with the archive off it leaves the
/// library, and its copy, if one was kept, with it (D-86).
fn lose_source(
    index: &Index,
    archive: &Archive,
    archiving: bool,
    source: &Source,
    id: &str,
    state: &ReadState,
) -> Result<(), DbError> {
    if archiving {
        return index.set_state(state.row_id, SessionState::SourceDeleted);
    }
    index.delete_session(state.row_id)?;
    if let Err(error) = archive.remove(source, id) {
        eprintln!(
            "Claudex History: the archive copy of session {id} could not be deleted: {error}"
        );
    }
    Ok(())
}

/// Brings the index up to date with one session file, given what the index
/// holds about its session.
fn index_file(
    index: &mut Index,
    store: &Store,
    store_row: i64,
    file: &SessionFile,
    state: Option<&ReadState>,
    excluded: &[Exclusion],
) -> Result<Outcome, DbError> {
    let stamp = FileStamp::of(file);
    // A session an older reader read, or one a rebuild asked for, is read
    // again whole.
    let state = state.filter(|state| read_by(state, store.reader.as_ref()));
    if let Some(state) = state
        && state.file.as_ref() == Some(&stamp)
    {
        // The file is as last read, but titles kept outside it may not be.
        if let Some(titles) = store.reader.titles(file) {
            index.set_titles(state.row_id, &titles)?;
        }
        return Ok(Outcome::Unchanged);
    }
    let resume = state.filter(|state| grew(state, &stamp, file.compressed));
    let (read, resume) = match read_file(store.reader.as_ref(), file, resume) {
        Ok(read) => read,
        Err(error) => return Ok(Outcome::Failed(error)),
    };
    let (session, report) = match resume {
        Some(state) => {
            let mut report = state.report;
            report += read.report;
            let session = match index.session(&file.source, &file.id)? {
                Some(stored) => {
                    let mut session = stored.session;
                    session.merge(read.session);
                    session
                }
                None => read.session,
            };
            (session, report)
        }
        None => (read.session, read.report),
    };
    // A session started in an excluded project is left out (D-51).
    if session.folder.as_deref().is_some_and(|folder| {
        crate::projects::is_excluded(folder, session.remote.as_deref(), excluded)
    }) {
        return Ok(Outcome::Excluded);
    }
    let row = index.record_read(&RecordedRead {
        session: &session,
        store_row,
        file,
        messages: &read.messages,
        position: read.position,
        report,
        replace: resume.is_none(),
        reader_version: store.reader.version(),
    })?;
    Ok(match resume {
        Some(_) => Outcome::Resumed(row),
        None => Outcome::Read(row),
    })
}

/// Whether the session `state` describes was last read by `reader` as it
/// is now, so it needs no reading again but for what its file gained.
fn read_by(state: &ReadState, reader: &dyn Reader) -> bool {
    state.reader_version == Some(reader.version())
}

/// Reads the session `id`, whose source is gone, again from its archive
/// copy with `reader`, keeping the titles its source kept outside its file
/// when the copy has none. A copy that cannot be read leaves the session as
/// it was, with the reason recorded for its transcript to show. Whether it
/// was read.
fn reread_from_archive(
    index: &mut Index,
    archive: &Archive,
    reader: &dyn Reader,
    id: &str,
    state: &ReadState,
) -> Result<bool, DbError> {
    let source = reader.source();
    let unpacked = Unpacked::new(index.data_dir());
    let read = archive
        .extract(&source, id, unpacked.path())
        .map_err(|error| error.to_string())
        .and_then(|paths| {
            let transcript = paths
                .into_iter()
                .next()
                .ok_or_else(|| "it holds no file".to_owned())?;
            let compressed = transcript.extension().is_some_and(|ext| ext == "zst");
            SessionFile::stat(source.clone(), id, transcript, compressed)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| "it holds no transcript".to_owned())
        })
        .and_then(|file| {
            reader::read(reader, &file, Position::START).map_err(|error| error.to_string())
        });
    let mut read = match read {
        Ok(read) => read,
        Err(problem) => {
            let problem = format!("Its archive copy could not be read: {problem}");
            index.record_read_problem(state.row_id, &problem, reader.version())?;
            return Ok(false);
        }
    };
    if let Some(stored) = index.session(&source, id)? {
        let titles = &mut read.session.titles;
        titles.custom = titles.custom.take().or(stored.session.titles.custom);
        titles.generated = titles.generated.take().or(stored.session.titles.generated);
    }
    index.record_archive_read(&ArchiveRead {
        row_id: state.row_id,
        session: &read.session,
        messages: &read.messages,
        report: read.report,
        reader_version: reader.version(),
    })?;
    Ok(true)
}

/// A folder in the data folder an archive copy is unpacked into to be read,
/// deleted with it.
struct Unpacked(PathBuf);

/// The data folder's folder for unpacked copies.
const UNPACKED: &str = "unpacked";

impl Unpacked {
    /// A folder of its own under `data_dir`'s folder for unpacked copies.
    fn new(data_dir: &Path) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(data_dir.join(UNPACKED).join(format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    /// Where the copy is unpacked.
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Reads `file` on from where `resume` stopped, or from the start without
/// it; returns the read and the state it went on from. A read on that finds
/// a result whose call an earlier read stored cannot pair them, so the
/// session is read again whole instead.
fn read_file<'a>(
    reader: &dyn Reader,
    file: &SessionFile,
    resume: Option<&'a ReadState>,
) -> Result<(SessionRead, Option<&'a ReadState>), ReadError> {
    if let Some(state) = resume {
        let read = reader::read(reader, file, state.position)?;
        let unpaired = read
            .messages
            .iter()
            .any(|message| matches!(message.kind, MessageKind::ToolResult(_)));
        if !unpaired {
            return Ok((read, Some(state)));
        }
    }
    Ok((reader::read(reader, file, Position::START)?, None))
}

/// Whether the file stamped `stamp` is the plain file last read, grown
/// since: its new records follow the ones read, so the read goes on from
/// where it stopped. A compressed file is rewritten whole, and is read again
/// from the start.
fn grew(state: &ReadState, stamp: &FileStamp, compressed: bool) -> bool {
    state
        .file
        .as_ref()
        .is_some_and(|last| !compressed && last.path == stamp.path && stamp.size > last.size)
}

/// The app's indexing: its status, shared between the runs and the
/// commands, whether it is paused, and the way to signal the service that
/// keeps the library current ([`watch`]).
#[derive(Default)]
pub struct Indexing {
    status: Mutex<IndexStatus>,
    paused: AtomicBool,
    signals: Mutex<Option<mpsc::Sender<watch::Signal>>>,
    /// Held by a run while it reads and writes one session, and by a change
    /// to what runs may write while it is made: the two never interleave.
    gate: Mutex<()>,
    /// How many such changes there have been. A run that sees it move stops,
    /// and the next starts from the change.
    changes: AtomicU64,
}

impl Indexing {
    /// Makes `change` to what runs may write — removing a session,
    /// excluding a project, purging the archive — between two sessions of a
    /// run in progress, which then stops: it read the library as it was
    /// before (D-51). A run starts again from the change, and the lists
    /// fetch again even while indexing is paused.
    pub fn change<T, R: Runtime>(&self, app: &AppHandle<R>, change: impl FnOnce() -> T) -> T {
        let result = {
            let _gate = crate::lock(&self.gate);
            let result = change();
            self.changes.fetch_add(1, Ordering::SeqCst);
            result
        };
        self.lock().revision += 1;
        send(app);
        self.rescan();
        result
    }

    /// Tells every window a session's star or tags changed, so what shows
    /// them fetches again. Marks are the person's own data, which no run
    /// reads (D-26): unlike [`Indexing::change`], nothing is read again.
    pub fn marks_changed<R: Runtime>(&self, app: &AppHandle<R>) {
        self.lock().marks += 1;
        send(app);
    }

    /// The turns of a run starting now: one per session while indexing is
    /// not paused and nothing changes under it.
    pub(crate) fn turns(&self) -> IndexingTurns<'_> {
        IndexingTurns {
            indexing: self,
            changes: self.changes.load(Ordering::SeqCst),
        }
    }

    /// Where indexing stands now.
    pub fn status(&self) -> IndexStatus {
        self.lock().clone()
    }

    /// Whether indexing is paused.
    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, IndexStatus> {
        // A run that panicked leaves a status worth showing.
        crate::lock(&self.status)
    }

    /// Sends the service `signal`; nothing when it is not running.
    fn signal(&self, signal: watch::Signal) {
        let signals = crate::lock(&self.signals);
        if let Some(signals) = signals.as_ref() {
            let _ = signals.send(signal);
        }
    }

    /// Asks the service to look at every store again now.
    pub fn rescan(&self) {
        self.signal(watch::Signal::Rescan);
    }

    /// Stops the service, which finishes the session it is reading first.
    pub fn stop(&self) {
        self.signal(watch::Signal::Stop);
    }
}

/// Follows the settings indexing acts on: pausing stops reading between
/// sessions, and resuming looks at every store again (D-94).
pub fn follow_settings<R: Runtime>(app: &AppHandle<R>, settings: &Settings) {
    let Some(indexing) = app.try_state::<Indexing>() else {
        return;
    };
    let paused = settings.indexing_paused;
    if indexing.paused.swap(paused, Ordering::SeqCst) == paused {
        return;
    }
    set_status(app, |status| status.paused = paused);
    if !paused {
        indexing.rescan();
    }
}

/// Folds `update` into the status.
fn apply(status: &mut IndexStatus, update: Update) {
    match update {
        Update::Stores(stores) => status.stores = stores,
        Update::Progress {
            done,
            total,
            written,
        } => {
            status.progress = Some(Progress {
                job: JOB.into(),
                done,
                total: Some(total),
            });
            status.written = written;
        }
    }
}

fn set_status<R: Runtime>(app: &AppHandle<R>, change: impl FnOnce(&mut IndexStatus)) {
    change(&mut app.state::<Indexing>().lock());
    send(app);
}

/// Sends the interface where indexing stands. A window that is gone does not
/// stop the run.
fn send<R: Runtime>(app: &AppHandle<R>) {
    let status = app.state::<Indexing>().status();
    let _ = bridge::emit(app, &CoreEvent::IndexStatus(status));
}
