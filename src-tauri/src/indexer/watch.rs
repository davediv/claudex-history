//! Keeping the library current while the app runs (US-05, D-94).
//!
//! One service thread owns indexing. It looks at every store when it starts
//! and when the Mac wakes from sleep, and watches the stores' session
//! folders: a change there brings a run a moment later, which reads only
//! what changed (see [`index_run`]). It runs at low priority, can be paused
//! between sessions, and with nothing changing it sleeps.
//!
//! Files change under it: a session being written ends in an unfinished
//! line, which is left until it is complete; a Codex rollout is renamed when
//! it is compressed or moved when it is archived (D-46). A session whose file
//! is missing is looked for again before anything changes, and only one
//! missing past a short grace has lost its source.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Manager, Runtime};

use super::stores::extra_stores;
use super::{
    Indexing, Memory, RunOptions, Store, UPDATE_INTERVAL, apply, index_run, send, set_status,
};
use crate::db::Index;

/// What the service is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Something changed in a watched folder.
    Changed,
    /// Every store should be looked at again now, such as on resuming.
    Rescan,
    /// The service should end.
    Stop,
}

/// How the service paces itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchConfig {
    /// How long after a change the run starts, so a burst of writes brings
    /// one run.
    pub debounce: Duration,
    /// How often the service wakes with nothing to do, to tell whether the
    /// Mac slept.
    pub heartbeat: Duration,
    /// How runs treat what changes under them.
    pub run: RunOptions,
}

impl Default for WatchConfig {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(250),
            heartbeat: Duration::from_secs(30),
            run: RunOptions {
                copy_after: Duration::from_secs(60),
                grace: Duration::from_secs(3),
            },
        }
    }
}

/// How much further the wall clock may run than the time the process was
/// awake before the gap counts as sleep.
const WAKE_GAP: Duration = Duration::from_secs(10);

/// Starts the service on a thread of its own, so the window stays
/// responsive while it finds the stores with `find_stores` and reads them
/// (NFR-05). It writes through its own connection to the index in
/// `data_dir`, and keeps the app's [`Indexing`] status, which the app must
/// manage, and the interface's `indexStatus` event up to date as it goes.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    data_dir: PathBuf,
    find_stores: impl Fn() -> Vec<Store> + Send + 'static,
    config: WatchConfig,
) -> std::io::Result<thread::JoinHandle<()>> {
    let (sender, signals) = mpsc::channel();
    *crate::lock(&app.state::<Indexing>().signals) = Some(sender.clone());
    set_status(app, |status| {
        status.running = true;
        status.problem = None;
    });
    let service = Service {
        app: app.clone(),
        data_dir,
        find_stores: Box::new(find_stores),
        config,
        sender,
    };
    thread::Builder::new()
        .name("indexer".into())
        .spawn(move || service.serve(&signals))
}

/// The indexing service: what it runs for, where it writes, how it finds the
/// stores and paces itself.
struct Service<R: Runtime> {
    app: AppHandle<R>,
    data_dir: PathBuf,
    find_stores: Box<dyn Fn() -> Vec<Store> + Send>,
    config: WatchConfig,
    /// Where the watcher sends what it sees.
    sender: Sender<Signal>,
}

impl<R: Runtime> Service<R> {
    fn indexing(&self) -> tauri::State<'_, Indexing> {
        self.app.state::<Indexing>()
    }

    fn serve(self, signals: &Receiver<Signal>) {
        lower_priority();
        let mut index = match Index::open_in(&self.data_dir) {
            Ok(index) => index,
            Err(error) => {
                set_status(&self.app, |status| {
                    status.running = false;
                    status.problem = Some(error.to_string());
                });
                return;
            }
        };
        super::tidy_after_exit(&self.data_dir);
        // A pause holds across a relaunch.
        let paused = index
            .settings()
            .is_ok_and(|settings| settings.indexing_paused);
        self.indexing()
            .paused
            .store(paused, std::sync::atomic::Ordering::SeqCst);
        set_status(&self.app, |status| {
            status.paused = paused;
            status.running &= !paused;
        });

        let mut stores = Vec::new();
        let mut watching = Watching::default();
        let mut memory = Memory::default();
        let mut clock = Clock::now();
        // Every store is looked at when the service starts.
        let mut full = true;
        let mut due = Some(Instant::now());
        loop {
            let wait = match due {
                Some(due) if !self.indexing().paused() => due
                    .saturating_duration_since(Instant::now())
                    .min(self.config.heartbeat),
                _ => self.config.heartbeat,
            };
            match signals.recv_timeout(wait) {
                Ok(Signal::Changed) => {
                    let soon = Instant::now() + self.config.debounce;
                    due = Some(due.map_or(soon, |due| due.min(soon)));
                }
                Ok(Signal::Rescan) => {
                    full = true;
                    due = Some(Instant::now());
                }
                Ok(Signal::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if clock.woke() {
                full = true;
                due = Some(Instant::now());
            }
            if self.indexing().paused() || due.is_none_or(|due| due > Instant::now()) {
                continue;
            }
            if full {
                stores = (self.find_stores)();
            }
            // The folders the person added are looked at on every run: one
            // may have been added or removed, or gained its first session.
            let extra = extra_folders(&index);
            let all: Vec<&Store> = stores
                .iter()
                .chain(extra.iter().flat_map(|(_, stores)| stores))
                .collect();
            watching.follow(&all, extra.iter().map(|(folder, _)| folder), &self.sender);
            let outcome = self.run(&mut index, &all, &mut memory);
            full = outcome.is_none_or(|(_, stopped)| stopped);
            due = outcome.and_then(|(next, _)| next);
        }
    }

    /// One run over `stores`, its status kept as it goes: when the next is
    /// due, and whether it stopped short. `None` when the index failed.
    fn run(
        &self,
        index: &mut Index,
        stores: &[&Store],
        memory: &mut Memory,
    ) -> Option<(Option<Instant>, bool)> {
        set_status(&self.app, |status| {
            status.running = true;
            status.problem = None;
        });
        let indexing = self.indexing();
        let mut last_sent: Option<Instant> = None;
        let result = index_run(
            index,
            stores,
            self.config.run,
            memory,
            &indexing.turns(),
            |update| {
                apply(&mut indexing.lock(), update);
                // The run's last state is sent when it ends.
                if last_sent.is_none_or(|sent| sent.elapsed() >= UPDATE_INTERVAL) {
                    last_sent = Some(Instant::now());
                    send(&self.app);
                }
            },
        );
        set_status(&self.app, |status| {
            status.running = false;
            match &result {
                Ok(outcome) if !outcome.stopped => status.last_run = Some(outcome.summary),
                Ok(_) => {}
                Err(error) => status.problem = Some(error.to_string()),
            }
        });
        result.ok().map(|outcome| (outcome.next, outcome.stopped))
    }
}

/// The folders being watched, and the watcher.
#[derive(Default)]
struct Watching {
    folders: Vec<PathBuf>,
    watcher: Option<RecommendedWatcher>,
}

impl Watching {
    /// Watches the session folders of `stores`, and the folders the person
    /// added in `extra` even while they hold no session, that are there,
    /// telling `signals` of each change.
    fn follow<'a>(
        &mut self,
        stores: &[&Store],
        extra: impl Iterator<Item = &'a PathBuf>,
        signals: &Sender<Signal>,
    ) {
        let mut folders: Vec<PathBuf> = stores
            .iter()
            .map(|store| store.reader.watched(&store.location.path))
            .chain(extra.cloned())
            .filter(|folder| folder.is_dir())
            .collect();
        folders.sort();
        folders.dedup();
        // A folder inside another watched one is watched with it.
        let all = folders.clone();
        folders.retain(|folder| {
            !all.iter()
                .any(|other| other != folder && folder.starts_with(other))
        });
        if self.watcher.is_some() && folders == self.folders {
            return;
        }
        self.watcher = None;
        let sender = signals.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // Reading a file is no change.
            if event.is_ok_and(|event| !matches!(event.kind, EventKind::Access(_))) {
                let _ = sender.send(Signal::Changed);
            }
        });
        let mut watcher = match watcher {
            Ok(watcher) => watcher,
            Err(error) => {
                eprintln!("Claudex History: the stores cannot be watched: {error}");
                return;
            }
        };
        for folder in &folders {
            if let Err(error) = watcher.watch(folder, RecursiveMode::Recursive) {
                eprintln!(
                    "Claudex History: {} cannot be watched: {error}",
                    folder.display()
                );
            }
        }
        self.watcher = Some(watcher);
        self.folders = folders;
    }
}

/// The folders the person added, each with the stores in it (D-67).
fn extra_folders(index: &Index) -> Vec<(PathBuf, Vec<Store>)> {
    index
        .settings()
        .map(|settings| settings.extra_folders)
        .unwrap_or_default()
        .into_iter()
        .map(|folder| {
            let folder = PathBuf::from(folder);
            let stores = extra_stores(&folder);
            (folder, stores)
        })
        .collect()
}

/// Tells when the Mac slept: the wall clock goes on through sleep, the
/// process's own clock does not.
struct Clock {
    awake: Instant,
    wall: SystemTime,
}

impl Clock {
    fn now() -> Self {
        Self {
            awake: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// Whether the Mac slept since this was last asked.
    fn woke(&mut self) -> bool {
        let slept = slept(
            self.wall.elapsed().unwrap_or_default(),
            self.awake.elapsed(),
        );
        *self = Self::now();
        slept
    }
}

/// Whether `wall` of wall-clock time passing while the process was awake for
/// `awake` means the Mac slept in between.
fn slept(wall: Duration, awake: Duration) -> bool {
    wall > awake + WAKE_GAP
}

/// Runs this thread at a priority for work the person is not waiting on
/// (D-94): macOS gives it the cores and the disk when nothing more urgent
/// wants them.
fn lower_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: sets this thread's own quality of service; it takes no pointers.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_tells_a_wake_from_sleep_by_the_wall_clock_running_ahead() {
        let minute = Duration::from_secs(60);
        assert!(!slept(minute, minute));
        assert!(!slept(minute + Duration::from_secs(2), minute));
        assert!(slept(Duration::from_secs(3_600), minute));
    }
}
