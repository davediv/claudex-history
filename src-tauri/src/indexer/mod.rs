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
//! A run never creates, changes or deletes a file in a store (NFR-01); it
//! writes only to the index in the app's data folder.

pub mod stores;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use crate::bridge::{self, CoreEvent, Progress};
use crate::db::{DbError, FileStamp, Index, ReadState, RecordedRead};
use crate::reader::{self, ReadError, Reader, SessionFile};
use stores::{Environment, StoreLocation, StoreReport};

/// The name indexing's progress goes by.
pub const JOB: &str = "index";

/// How often a run tells the interface how far it has got, at most.
const UPDATE_INTERVAL: Duration = Duration::from_millis(100);

/// A store and the reader for its files.
pub struct Store {
    /// Where it is and how it was found.
    pub location: StoreLocation,
    /// The reader for its source.
    pub reader: Box<dyn Reader>,
}

impl Store {
    /// The store at `location`, read by its source's reader.
    pub fn new(location: StoreLocation) -> Self {
        let reader = location.reader();
        Self { location, reader }
    }
}

/// The stores on this machine (see `stores.rs`), each with its reader.
pub fn find_stores(env: &Environment) -> Vec<Store> {
    stores::locate(env).into_iter().map(Store::new).collect()
}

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
    /// `done` of `total` sessions were handled.
    Progress {
        /// Sessions handled.
        done: u64,
        /// Sessions to handle.
        total: u64,
    },
}

/// What indexing one session file did.
enum Outcome {
    Read,
    Resumed,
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
    let mut reports = Vec::with_capacity(stores.len());
    let mut store_rows = Vec::with_capacity(stores.len());
    // One copy of each session, whichever store it was found in (D-75).
    let mut chosen: HashMap<(String, String), (usize, SessionFile)> = HashMap::new();
    for (store, at) in stores.iter().zip(0..) {
        let (report, files) = stores::survey(&store.location, store.reader.as_ref());
        store_rows.push(index.upsert_store(
            &report.source,
            &report.path,
            report.origin,
            report.state,
            report.sessions,
        )?);
        reports.push(report);
        for file in files {
            match chosen.entry((file.source.id().to_owned(), file.id.clone())) {
                Entry::Vacant(entry) => {
                    entry.insert((at, file));
                }
                Entry::Occupied(mut entry) => {
                    if file.is_preferred_to(&entry.get().1) {
                        entry.insert((at, file));
                    }
                }
            }
        }
    }
    update(Update::Stores(reports));

    // The most recently active first, so the library fills from the top.
    let mut files: Vec<(usize, SessionFile)> = chosen.into_values().collect();
    files.sort_by(|(_, a), (_, b)| b.modified.cmp(&a.modified).then(a.id.cmp(&b.id)));
    let total = files.len() as u64;
    let mut summary = IndexSummary {
        sessions: total,
        ..IndexSummary::default()
    };
    update(Update::Progress { done: 0, total });
    for ((at, file), done) in files.iter().zip(1..) {
        let store = &stores[*at];
        match index_file(index, store, store_rows[*at], file)? {
            Outcome::Read => summary.read += 1,
            Outcome::Resumed => summary.resumed += 1,
            Outcome::Unchanged => summary.unchanged += 1,
            Outcome::Failed(error) => {
                eprintln!("Claudex History: {error}");
                summary.failed += 1;
            }
        }
        update(Update::Progress { done, total });
    }
    Ok(summary)
}

/// Brings the index up to date with one session file.
fn index_file(
    index: &mut Index,
    store: &Store,
    store_row: i64,
    file: &SessionFile,
) -> Result<Outcome, DbError> {
    let state = index.read_state(&file.source, &file.id)?;
    let resume = match &state {
        Some(state) if state.file == Some(FileStamp::of(file)) => return Ok(Outcome::Unchanged),
        Some(state) if grew(state, file) => Some(state),
        _ => None,
    };
    let from = resume.map_or(reader::Position::START, |state| state.position);
    let read = match reader::read(store.reader.as_ref(), file, from) {
        Ok(read) => read,
        Err(error) => return Ok(Outcome::Failed(error)),
    };
    let (session, report) = match resume {
        Some(state) => {
            let mut report = state.report;
            report += read.report;
            let mut session = index
                .session(&file.source, &file.id)?
                .map(|stored| stored.session)
                .unwrap_or_else(|| read.session.clone());
            session.merge(read.session);
            (session, report)
        }
        None => (read.session, read.report),
    };
    index.record_read(&RecordedRead {
        session: &session,
        store_row: Some(store_row),
        file,
        messages: &read.messages,
        position: read.position,
        report,
        replace: resume.is_none(),
    })?;
    Ok(match resume {
        Some(_) => Outcome::Resumed,
        None => Outcome::Read,
    })
}

/// Whether `file` is the plain file last read, grown since: its new records
/// follow the ones read, so the read goes on from where it stopped. A
/// compressed file is rewritten whole, and is read again from the start.
fn grew(state: &ReadState, file: &SessionFile) -> bool {
    let Some(last) = &state.file else {
        return false;
    };
    !file.compressed && last.path == FileStamp::of(file).path && file.size > last.size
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
/// it reads (NFR-05). It writes through its own connection to the index in
/// `data_dir`, and keeps the app's [`Indexing`] status and the interface's
/// `indexStatus` event up to date as it goes.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    data_dir: PathBuf,
    stores: Vec<Store>,
) -> std::io::Result<thread::JoinHandle<()>> {
    set_status(app, |status| {
        status.running = true;
        status.problem = None;
    });
    let app = app.clone();
    thread::Builder::new()
        .name("indexer".into())
        .spawn(move || {
            let result = Index::open_in(&data_dir).and_then(|mut index| {
                let mut last_sent: Option<Instant> = None;
                index_stores(&mut index, &stores, |update| {
                    let finished = matches!(
                        update,
                        Update::Progress { done, total } if done == total
                    );
                    apply(&mut app.state::<Indexing>().lock(), update);
                    let due = last_sent.is_none_or(|sent| sent.elapsed() >= UPDATE_INTERVAL);
                    if due || finished {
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
        Update::Progress { done, total } => {
            status.progress = Some(Progress {
                job: JOB.into(),
                done,
                total: Some(total),
            });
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
