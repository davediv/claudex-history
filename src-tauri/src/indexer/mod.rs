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
pub mod stores;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::archive::Archive;
use crate::bridge::{self, CoreEvent, Progress};
use crate::db::{DbError, FileStamp, Index, ReadState, RecordedRead, SessionState};
use crate::model::{MessageKind, Source};
use crate::projects::Resolver;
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
    /// What the last finished run did.
    pub last_run: Option<IndexSummary>,
    /// Why the last run stopped short, if it did.
    pub problem: Option<String>,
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
    Failed(ReadError),
}

/// Indexes the sessions in `stores` into `index`, telling `update` how far it
/// has got. Reading a session file can fail without stopping the run; only a
/// failing index does.
pub fn index_stores(
    index: &mut Index,
    stores: &[Store],
    mut update: impl FnMut(Update),
) -> Result<IndexSummary, DbError> {
    let archiving = index.settings()?.archive_enabled;
    let archive = Archive::in_data_dir(index.data_dir());
    if let Err(error) = archive.clean_partials() {
        eprintln!("Claudex History: the archive could not be tidied: {error}");
    }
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

    let total = files.len() as u64;
    let mut summary = IndexSummary {
        sessions: total,
        ..IndexSummary::default()
    };
    update(Update::Progress {
        done: 0,
        total,
        written: 0,
    });
    let mut resolver = Resolver::default();
    for ((at, file), done) in files.iter().zip(1..) {
        let store = &stores[*at];
        let state = states
            .get(&file.source)
            .and_then(|states| states.get(&file.id));
        let row = match index_file(index, store, store_rows[*at], file, state)? {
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
            Outcome::Failed(error) => {
                eprintln!("Claudex History: {error}");
                summary.failed += 1;
                None
            }
        };
        if let Some(row) = row
            && archiving
        {
            archive_file(index, &archive, store, file, row, state)?;
        }
        update(Update::Progress {
            done,
            total,
            written: summary.read + summary.resumed,
        });
    }
    resolver.place_all(index)?;

    let listed: HashSet<(&Source, &str)> = files
        .iter()
        .map(|(_, file)| (&file.source, file.id.as_str()))
        .collect();
    for (source, sessions) in &states {
        if unlisted.contains(source) {
            continue;
        }
        for (id, state) in sessions {
            if state.state == SessionState::SourcePresent
                && !listed.contains(&(source, id.as_str()))
            {
                lose_source(index, &archive, archiving, source, id, state)?;
            }
        }
    }
    Ok(summary)
}

/// Copies `file`, the session at `row`, with the files read with it into
/// the archive, unless its copy already holds it as it is now. A copy that
/// fails is reported and tried again on the next run; the run goes on.
fn archive_file(
    index: &Index,
    archive: &Archive,
    store: &Store,
    file: &SessionFile,
    row: i64,
    state: Option<&ReadState>,
) -> Result<(), DbError> {
    let stamp = FileStamp::of(file);
    if state.and_then(|state| state.archived.as_ref()) == Some(&stamp) {
        return Ok(());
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
        Ok(_) => index.record_archived(row, &stamp),
        Err(error) => {
            eprintln!(
                "Claudex History: session {} could not be archived: {error}",
                file.id
            );
            Ok(())
        }
    }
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
) -> Result<Outcome, DbError> {
    let stamp = FileStamp::of(file);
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
    let row = index.record_read(&RecordedRead {
        session: &session,
        store_row,
        file,
        messages: &read.messages,
        position: read.position,
        report,
        replace: resume.is_none(),
    })?;
    Ok(match resume {
        Some(_) => Outcome::Resumed(row),
        None => Outcome::Read(row),
    })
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

/// The app's indexing status, shared between the run and the commands.
#[derive(Default)]
pub struct Indexing(Mutex<IndexStatus>);

impl Indexing {
    /// Where indexing stands now.
    pub fn status(&self) -> IndexStatus {
        self.lock().clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, IndexStatus> {
        // A run that panicked leaves a status worth showing.
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Starts a run on a thread of its own, so the window stays responsive while
/// it finds the stores with `find_stores` and reads them (NFR-05). It writes
/// through its own connection to the index in `data_dir`, and keeps the
/// app's [`Indexing`] status, which the app must manage, and the interface's
/// `indexStatus` event up to date as it goes.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    data_dir: PathBuf,
    find_stores: impl FnOnce() -> Vec<Store> + Send + 'static,
) -> std::io::Result<thread::JoinHandle<()>> {
    set_status(app, |status| {
        status.running = true;
        status.problem = None;
    });
    let app = app.clone();
    thread::Builder::new()
        .name("indexer".into())
        .spawn(move || {
            let stores = find_stores();
            let result = Index::open_in(&data_dir).and_then(|mut index| {
                let mut last_sent: Option<Instant> = None;
                index_stores(&mut index, &stores, |update| {
                    apply(&mut app.state::<Indexing>().lock(), update);
                    // The run's last state is sent when it ends.
                    if last_sent.is_none_or(|sent| sent.elapsed() >= UPDATE_INTERVAL) {
                        last_sent = Some(Instant::now());
                        send(&app);
                    }
                })
            });
            set_status(&app, |status| {
                status.running = false;
                match result {
                    Ok(summary) => status.last_run = Some(summary),
                    Err(error) => status.problem = Some(error.to_string()),
                }
            });
        })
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
