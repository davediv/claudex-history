//! Updating the app from inside it (US-43, D-66). The core checks the release
//! feed at launch and once a day while the check is on, and offers the newer
//! version the feed lists; Install downloads it, verifies its signature
//! against the app's updater key, installs it and relaunches. The check is
//! the app's only network request, it sends nothing about the person or
//! their sessions, and it can be turned off (D-96, NFR-07).
//!
//! The feed and the key are build configuration: `plugins.updater` in
//! `tauri.conf.json`. A debug build can be pointed at a feed served on this
//! Mac instead, with that feed's own key ([`FEED_ENV`], [`PUBKEY_ENV`]);
//! `bun scripts/update-feed.ts` serves one.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, Url};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

use crate::bridge::{CoreEvent, Progress, emit};
use crate::db::Library;
use crate::lock;

/// How long after one scheduled check the next is due (D-66).
pub const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How often the schedule looks whether a check is due. It goes by the wall
/// clock, so a Mac that slept through the day checks soon after it wakes.
pub const POLL_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// In a debug build, the feed the updater reads in place of the release
/// endpoint, such as `http://127.0.0.1:1431/latest.json`.
pub const FEED_ENV: &str = "CLAUDEX_UPDATE_FEED";

/// In a debug build, the public key a download is verified against in place
/// of the app's, written as the updater's configuration writes one: the
/// base64 of a minisign public key file.
pub const PUBKEY_ENV: &str = "CLAUDEX_UPDATE_PUBKEY";

/// The job the `progress` event names while an update downloads.
pub const DOWNLOAD_JOB: &str = "update";

/// A newer version the feed lists, as the prompt offers it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UpdateOffer {
    /// The newer version.
    pub version: String,
    /// The version running now.
    pub current_version: String,
    /// What the release says about itself, as written; none when it says
    /// nothing.
    pub notes: Option<String>,
}

impl UpdateOffer {
    fn of(update: &Update) -> Self {
        Self {
            version: update.version.clone(),
            current_version: update.current_version.clone(),
            notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        }
    }
}

/// Where a debug build looks for updates, and the key it trusts, in place of
/// the build configuration's. A release build never has one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedOverride {
    /// The feed's URL.
    pub feed: Option<Url>,
    /// The public key that feed's downloads are signed with.
    pub pubkey: Option<String>,
}

impl FeedOverride {
    /// The override this process's environment asks for: [`FEED_ENV`] and
    /// [`PUBKEY_ENV`] in a debug build. One that cannot be read is the error,
    /// so a mistyped feed is never quietly swapped for the release endpoint.
    #[cfg(debug_assertions)]
    pub fn from_env() -> Result<Self, String> {
        Self::read(std::env::var_os(FEED_ENV), std::env::var_os(PUBKEY_ENV))
    }

    /// A release build reads no override, whatever its environment holds.
    #[cfg(not(debug_assertions))]
    pub fn from_env() -> Result<Self, String> {
        Ok(Self::default())
    }

    /// The override the values of [`FEED_ENV`] and [`PUBKEY_ENV`] ask for; a
    /// blank one is not set.
    #[cfg(debug_assertions)]
    fn read(
        feed: Option<std::ffi::OsString>,
        pubkey: Option<std::ffi::OsString>,
    ) -> Result<Self, String> {
        let text = |value: Option<std::ffi::OsString>| {
            value
                .map(|value| value.to_string_lossy().trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let feed = text(feed)
            .map(|url| {
                Url::parse(&url)
                    .map_err(|error| format!("{FEED_ENV} is not a feed address ({url}): {error}."))
            })
            .transpose()?;
        Ok(Self {
            feed,
            pubkey: text(pubkey),
        })
    }
}

/// The updater's state: where a debug build's feed is, and the newer version
/// the last check found.
pub struct Updates {
    /// The override in place of the build's feed and key, or why the one
    /// asked for cannot be read.
    feed: Result<FeedOverride, String>,
    /// The newer version the last check found, if it found one.
    found: Mutex<Option<Found>>,
}

/// A newer version a check found.
struct Found {
    offer: UpdateOffer,
    /// Whether the person put it off with Later; the next check that finds
    /// it offers it again.
    dismissed: bool,
    update: Update,
}

impl Updates {
    /// The state for a build reading its feed and key as `feed` says.
    pub fn new(feed: Result<FeedOverride, String>) -> Self {
        Self {
            feed,
            found: Mutex::new(None),
        }
    }

    /// The update on offer: the newer version the last check found, unless it
    /// was put off with Later.
    pub fn offer(&self) -> Option<UpdateOffer> {
        lock(&self.found)
            .as_ref()
            .filter(|found| !found.dismissed)
            .map(|found| found.offer.clone())
    }

    /// Keeps what a check found: a newer version, offered even after Later,
    /// or none.
    fn record(&self, update: Option<Update>) -> Option<UpdateOffer> {
        let found = update.map(|update| Found {
            offer: UpdateOffer::of(&update),
            dismissed: false,
            update,
        });
        let offer = found.as_ref().map(|found| found.offer.clone());
        *lock(&self.found) = found;
        offer
    }

    /// The newer version the last check found, to install.
    fn to_install(&self) -> Option<Update> {
        lock(&self.found).as_ref().map(|found| found.update.clone())
    }

    /// The updater for the build's feed and key, or the override's.
    fn updater<R: Runtime>(&self, app: &AppHandle<R>) -> Result<Updater, String> {
        let feed = self.feed.as_ref().map_err(Clone::clone)?;
        let mut builder = app.updater_builder();
        if let Some(url) = &feed.feed {
            // A feed served on this Mac is read directly, never through a
            // proxy.
            builder = builder
                .endpoints(vec![url.clone()])
                .map_err(|error| error.to_string())?
                .no_proxy();
        }
        if let Some(pubkey) = &feed.pubkey {
            builder = builder.pubkey(pubkey);
        }
        builder.build().map_err(|error| error.to_string())
    }
}

/// Asks the feed whether a newer version exists, keeps the answer, and tells
/// every window what is now on offer in the `updateOffer` event: a newer
/// version is offered again even after Later. A feed that cannot be read is
/// the error, saying why, and leaves what was on offer as it was.
pub async fn check<R: Runtime>(app: &AppHandle<R>) -> Result<Option<UpdateOffer>, String> {
    let updates = app.state::<Updates>();
    let update = updates
        .updater(app)?
        .check()
        .await
        .map_err(|error| error.to_string())?;
    let offer = updates.record(update);
    announce(app, &updates);
    Ok(offer)
}

/// Puts the update on offer off until the next check (Later), in every
/// window.
pub fn dismiss<R: Runtime>(app: &AppHandle<R>) {
    let updates = app.state::<Updates>();
    if let Some(found) = lock(&updates.found).as_mut() {
        found.dismissed = true;
    }
    announce(app, &updates);
}

/// Tells every window what is on offer now.
fn announce<R: Runtime>(app: &AppHandle<R>, updates: &Updates) {
    let _ = emit(app, &CoreEvent::UpdateOffer(updates.offer()));
}

/// Downloads the newer version the last check found, verifies its signature
/// against the app's updater key, installs it over this copy of the app and
/// relaunches (US-43, D-66). A download whose signature does not verify is
/// refused, and nothing is installed; so is an update for a copy that is not
/// an installed app bundle, such as a development build. The download's
/// progress is the `progress` event's [`DOWNLOAD_JOB`].
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let update = app
        .state::<Updates>()
        .to_install()
        .ok_or("There is no update to install. Check for updates again.")?;
    let mut progress = DownloadProgress::default();
    // Verified as it finishes downloading.
    let bytes = update
        .download(|chunk, total| progress.add(app, chunk, total), || {})
        .await
        .map_err(download_failure)?;
    let exe = std::env::current_exe()
        .map_err(|error| format!("This copy of the app could not be found: {error}"))?;
    if app_bundle(&exe).is_none() {
        return Err(format!(
            "Version {} was downloaded and its signature verified, but this copy of the app is not an installed app bundle, so it was not replaced.",
            update.version
        ));
    }
    // Installing moves the app bundle, and may wait on macOS asking for an
    // administrator's password: off the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || update.install(bytes))
        .await
        .map_err(not_installed)?
        .map_err(not_installed)?;
    app.request_restart();
    Ok(())
}

/// What an install that failed with `error` says.
fn not_installed(error: impl std::fmt::Display) -> String {
    format!("The update could not be installed: {error}")
}

/// What a failed download says: one whose signature does not verify against
/// the app's updater key is refused.
fn download_failure(error: tauri_plugin_updater::Error) -> String {
    use tauri_plugin_updater::Error;
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => format!(
            "The download was refused: its signature does not verify against the app's updater key ({error}). Nothing was installed."
        ),
        error => format!("The update could not be downloaded: {error}"),
    }
}

/// How much of an update has downloaded, sent in the `progress` event each
/// time it moves on by a percent, or by a megabyte when its size is unknown.
#[derive(Default)]
struct DownloadProgress {
    done: u64,
    sent: Option<u64>,
}

impl DownloadProgress {
    fn add<R: Runtime>(&mut self, app: &AppHandle<R>, chunk: usize, total: Option<u64>) {
        self.done += chunk as u64;
        let step = total.map_or(self.done >> 20, |total| self.done * 100 / total.max(1));
        if self.sent == Some(step) {
            return;
        }
        self.sent = Some(step);
        let progress = Progress {
            job: DOWNLOAD_JOB.to_owned(),
            done: self.done,
            total,
        };
        let _ = emit(app, &CoreEvent::Progress(progress));
    }
}

/// The app bundle `exe` runs from: the `<name>.app` that holds it in
/// `Contents/MacOS`. None for a development build, which runs from its build
/// folder, where an update has nothing to replace.
fn app_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then_some(bundle)
}

/// When the scheduled checks fall due: at launch, then a day after the last
/// one (D-66).
#[derive(Debug, Default)]
pub struct Schedule {
    /// When the last scheduled check ran, this launch.
    last: Option<SystemTime>,
}

impl Schedule {
    /// Runs `check` when one is due at `now` and `enabled` says the check is
    /// on, and says whether it ran. `enabled` is asked only when a check is
    /// due. While the check is off none runs; turned on, the next poll runs
    /// the one due.
    pub fn tick(
        &mut self,
        now: SystemTime,
        enabled: impl FnOnce() -> bool,
        check: impl FnOnce(),
    ) -> bool {
        let due = match self.last {
            None => true,
            Some(last) => match now.duration_since(last) {
                Ok(gone) => gone >= CHECK_INTERVAL,
                // The clock went back: the day is counted from now.
                Err(_) => {
                    self.last = Some(now);
                    false
                }
            },
        };
        if !due || !enabled() {
            return false;
        }
        self.last = Some(now);
        check();
        true
    }
}

/// Runs the schedule: a tick at once, then one each [`POLL_INTERVAL`], for as
/// long as `wait` says to go on after waiting. `now` reads the clock,
/// `enabled` the switch, and `check` asks the feed.
fn serve(
    now: impl Fn() -> SystemTime,
    enabled: impl Fn() -> bool,
    mut check: impl FnMut(),
    mut wait: impl FnMut(Duration) -> bool,
) {
    let mut schedule = Schedule::default();
    loop {
        schedule.tick(now(), &enabled, &mut check);
        if !wait(POLL_INTERVAL) {
            return;
        }
    }
}

/// Starts the scheduled checks: at launch, and a day after each, for as long
/// as the app runs and the check is on (D-66).
pub fn start<R: Runtime>(app: &AppHandle<R>) -> std::io::Result<()> {
    let app = app.clone();
    std::thread::Builder::new()
        .name("updates".into())
        .spawn(move || {
            serve(
                SystemTime::now,
                || check_enabled(&app),
                || scheduled_check(&app),
                |pause| {
                    std::thread::sleep(pause);
                    true
                },
            );
        })?;
    Ok(())
}

/// Whether the update check is on. Settings that cannot be read count as off:
/// the person may have turned it off (NFR-07).
fn check_enabled<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.state::<Library>()
        .settings()
        .is_some_and(|settings| settings.update_check)
}

/// A scheduled check. Its failure is only logged: nobody asked for it, so
/// nobody is interrupted by it.
fn scheduled_check<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = tauri::async_runtime::block_on(check(app)) {
        eprintln!("Claudex History: the update check failed: {error}");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    use tauri::async_runtime::block_on;
    use tauri::test::MockRuntime;

    use super::*;
    use crate::test_support::{app_with, files_under, heard, mock_app, temp_index};

    /// A throwaway minisign key pair's public half, written as the updater's
    /// configuration writes one; its secret half was discarded once it had
    /// signed [`ARTIFACT`].
    const TEST_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEQyRDJGQjUyMjNCNjk4Q0QKUldUTm1MWWpVdnZTMHFkUlJpcnkxekFDZjVxNG5nRDBCU010U2FRbWVqUUk4NmhudFlTaklabzUK";

    /// The download the test feed serves for version 9.9.9.
    const ARTIFACT: &[u8] = b"Claudex History 9.9.9: a test artifact the updater verifies.\n";

    /// [`ARTIFACT`]'s signature by [`TEST_PUBKEY`]'s secret half, bound to
    /// version 9.9.9, as `tauri signer sign --app-version 9.9.9` writes it.
    const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUTm1MWWpVdnZTMG1JcGxNK2xXcUpNVEZxUVpMbkFTTUwxNTN2K0lLRFFFNjdwTnR5RWF5L2RGVlhlclptNnJ3akt4WVJwMlVJcE5FZ2lmbGxKSEJRTlVDeUVDYlR5RVFFPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2MjE4Nzg3CWZpbGU6YXJ0aWZhY3QudGFyLmd6CXZlcnNpb246OS45LjkKeURrbU1uSitYcUE1MmZ6aWdFT0lNMFFRa1JXcTBLSnpsNWUzWWl2YTBGeFMvOFJlQTQ4emtaU0h4L2FZaysxSHZPUkVPQWhVVzZlaDZiTTMwbGxmQ3c9PQo=";

    /// The release notes the test feed lists.
    const NOTES: &str = "Faster search.\nA new stats view.";

    /// What a path of a [`LocalFeed`] answers: its status and body.
    type Routes = Arc<Mutex<Vec<(String, u16, Vec<u8>)>>>;

    /// A feed served on the loopback interface, as `scripts/update-feed.ts`
    /// serves one for a debug build: each path answers as its route says,
    /// any other with 404, and every path asked for is logged.
    struct LocalFeed {
        base: String,
        routes: Routes,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl LocalFeed {
        /// A feed with no routes yet.
        fn serve() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let routes = Routes::default();
            let requests = Arc::new(Mutex::new(Vec::new()));
            let (answers, log) = (routes.clone(), requests.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut stream) = stream else { continue };
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    let _ = reader.read_line(&mut line);
                    let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                    // The rest of the request, to the blank line ending it.
                    let mut header = String::new();
                    while reader.read_line(&mut header).is_ok_and(|read| read > 2) {
                        header.clear();
                    }
                    lock(&log).push(path.clone());
                    let (status, body) = lock(&answers)
                        .iter()
                        .find(|(route, ..)| *route == path)
                        .map_or((404, Vec::new()), |(_, status, body)| {
                            (*status, body.clone())
                        });
                    let head = format!(
                        "HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                }
            });
            Self {
                base,
                routes,
                requests,
            }
        }

        /// A feed listing `version` with [`NOTES`], whose download for this
        /// Mac is `artifact`, signed with `signature`.
        fn listing(version: &str, artifact: &[u8], signature: &str) -> Self {
            let feed = Self::serve();
            let target = tauri_plugin_updater::target().expect("an updater target");
            let manifest = serde_json::json!({
                "version": version,
                "notes": NOTES,
                "pub_date": "2026-12-01T00:00:00Z",
                "platforms": {
                    target: {
                        "url": format!("{}/download.tar.gz", feed.base),
                        "signature": signature,
                    }
                }
            });
            feed.route("/latest.json", 200, serde_json::to_vec(&manifest).unwrap());
            feed.route("/download.tar.gz", 200, artifact.to_vec());
            feed
        }

        fn route(&self, path: &str, status: u16, body: Vec<u8>) {
            lock(&self.routes).push((path.to_owned(), status, body));
        }

        fn url(&self) -> Url {
            Url::parse(&format!("{}/latest.json", self.base)).unwrap()
        }

        fn requests(&self) -> Vec<String> {
            lock(&self.requests).clone()
        }
    }

    /// A mock app with the updater plugin, reading the feed `feed` and
    /// verifying downloads against `pubkey`, or the build's own key.
    fn app_reading(feed: &LocalFeed, pubkey: Option<&str>) -> tauri::App<MockRuntime> {
        let app = mock_app();
        app.handle()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .unwrap();
        app.manage(Updates::new(Ok(FeedOverride {
            feed: Some(feed.url()),
            pubkey: pubkey.map(str::to_owned),
        })));
        app
    }

    /// The hours since launch the schedule checks at, run over `days` with
    /// the switch as `on` says it is that many hours since launch.
    fn checks_over(days: u64, on: impl Fn(u64) -> bool) -> Vec<u64> {
        let launch = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_000_000);
        let clock = Cell::new(launch);
        let hours = || clock.get().duration_since(launch).unwrap().as_secs() / 3600;
        let ran = RefCell::new(Vec::new());
        serve(
            || clock.get(),
            || on(hours()),
            || ran.borrow_mut().push(hours()),
            |pause| {
                clock.set(clock.get() + pause);
                hours() < days * 24
            },
        );
        ran.into_inner()
    }

    #[test]
    fn the_update_scheduler_checks_at_launch_and_once_a_day() {
        assert_eq!(checks_over(3, |_| true), [0, 24, 48]);
    }

    #[test]
    fn with_the_update_check_off_the_scheduler_makes_no_request() {
        assert_eq!(checks_over(3, |_| false), Vec::<u64>::new());
        assert_eq!(
            checks_over(3, |hour| hour < 1),
            [0],
            "turned off after the launch check, none runs again"
        );
        assert_eq!(
            checks_over(3, |hour| hour >= 30),
            [30, 54],
            "turned on, the next poll checks, then a day later"
        );
    }

    #[test]
    fn the_update_schedule_goes_by_the_wall_clock() {
        let launch = SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_000_000);
        let at = |hours: u64| launch + Duration::from_secs(hours * 3600);
        let mut schedule = Schedule::default();
        let ran = Cell::new(0);
        let check = || ran.set(ran.get() + 1);
        assert!(schedule.tick(at(0), || true, check));
        assert!(
            !schedule.tick(at(23), || panic!("asked when no check is due"), check),
            "the switch is read only when a check is due"
        );
        assert!(
            schedule.tick(at(31), || true, check),
            "a Mac that slept through the day checks once it wakes"
        );
        assert!(
            !schedule.tick(at(20), || true, check),
            "a clock set back counts the day from then"
        );
        assert!(!schedule.tick(at(43), || true, check));
        assert!(schedule.tick(at(44), || true, check));
        assert_eq!(ran.get(), 3);
    }

    #[test]
    fn the_update_check_is_on_for_a_fresh_install_and_off_once_turned_off_or_unreadable() {
        let (_dir, index) = temp_index();
        let app = app_with(index);
        assert!(check_enabled(app.handle()), "on by default (D-66)");
        app.state::<Library>()
            .write(|index| index.set_setting("updateCheck", false))
            .unwrap();
        assert!(!check_enabled(app.handle()));

        let unreadable = mock_app();
        unreadable.manage(Library::Unavailable("The library is newer.".into()));
        assert!(!check_enabled(unreadable.handle()), "it may have been off");
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_debug_build_reads_the_update_feed_override_from_its_environment() {
        assert_eq!(FeedOverride::read(None, None), Ok(FeedOverride::default()));
        assert_eq!(
            FeedOverride::read(Some(" ".into()), Some(String::new().into())),
            Ok(FeedOverride::default()),
            "a blank one is not set"
        );
        let read = FeedOverride::read(
            Some("http://127.0.0.1:1431/latest.json".into()),
            Some(TEST_PUBKEY.into()),
        )
        .unwrap();
        assert_eq!(
            read.feed.map(String::from).as_deref(),
            Some("http://127.0.0.1:1431/latest.json")
        );
        assert_eq!(read.pubkey.as_deref(), Some(TEST_PUBKEY));

        let mistyped = FeedOverride::read(Some("127.0.0.1:1431".into()), None).unwrap_err();
        assert!(mistyped.contains(FEED_ENV), "{mistyped}");
        let app = mock_app();
        app.manage(Updates::new(Err(mistyped.clone())));
        assert_eq!(
            block_on(check(app.handle())),
            Err(mistyped),
            "never the release endpoint instead"
        );
    }

    #[test]
    fn a_newer_version_on_the_feed_is_offered_with_its_notes_until_put_off() {
        let feed = LocalFeed::listing("9.9.9", ARTIFACT, SIGNATURE);
        let app = app_reading(&feed, Some(TEST_PUBKEY));
        let offers = heard(&app, "updateOffer");

        let offer = block_on(check(app.handle())).unwrap();
        let expected = UpdateOffer {
            version: "9.9.9".into(),
            current_version: env!("CARGO_PKG_VERSION").into(),
            notes: Some(NOTES.into()),
        };
        assert_eq!(offer.as_ref(), Some(&expected));
        assert_eq!(app.state::<Updates>().offer().as_ref(), Some(&expected));
        assert_eq!(offers.recv().unwrap()["version"], "9.9.9");
        assert_eq!(feed.requests(), ["/latest.json"], "one request a check");

        dismiss(app.handle());
        assert_eq!(app.state::<Updates>().offer(), None, "Later puts it off");
        assert_eq!(offers.recv().unwrap(), serde_json::Value::Null);

        block_on(check(app.handle())).unwrap();
        assert_eq!(
            app.state::<Updates>().offer(),
            Some(expected),
            "the next check offers it again"
        );
        assert_eq!(offers.recv().unwrap()["notes"], NOTES);
    }

    #[test]
    fn a_feed_listing_this_version_offers_no_update() {
        let feed = LocalFeed::listing(env!("CARGO_PKG_VERSION"), ARTIFACT, SIGNATURE);
        let app = app_reading(&feed, Some(TEST_PUBKEY));
        assert_eq!(block_on(check(app.handle())), Ok(None));
        assert_eq!(app.state::<Updates>().offer(), None);
        assert_eq!(
            block_on(install(app.handle())).unwrap_err(),
            "There is no update to install. Check for updates again."
        );
    }

    #[test]
    fn a_failed_update_check_is_silent_in_the_background_and_an_error_when_asked() {
        let feed = LocalFeed::serve();
        feed.route("/latest.json", 503, b"Service Unavailable".to_vec());
        let app = app_reading(&feed, Some(TEST_PUBKEY));
        let offers = heard(&app, "updateOffer");

        scheduled_check(app.handle());
        assert_eq!(feed.requests(), ["/latest.json"]);
        assert!(offers.try_recv().is_err(), "nothing is shown");

        let asked = block_on(check(app.handle())).unwrap_err();
        assert!(!asked.is_empty());
        assert_eq!(app.state::<Updates>().offer(), None);
    }

    #[test]
    fn an_update_download_whose_signature_does_not_verify_is_refused() {
        // The download served is not the one signed.
        let tampered = LocalFeed::listing("9.9.9", b"Claudex History 9.9.9, altered.\n", SIGNATURE);
        let app = app_reading(&tampered, Some(TEST_PUBKEY));
        block_on(check(app.handle())).unwrap().unwrap();
        let refused = block_on(install(app.handle())).unwrap_err();
        assert!(
            refused.starts_with("The download was refused")
                && refused.contains("The signature verification failed"),
            "{refused}"
        );
        assert_eq!(tampered.requests(), ["/latest.json", "/download.tar.gz"]);

        // Signed, but not with the app's updater key.
        let feed = LocalFeed::listing("9.9.9", ARTIFACT, SIGNATURE);
        let app = app_reading(&feed, None);
        block_on(check(app.handle())).unwrap().unwrap();
        let refused = block_on(install(app.handle())).unwrap_err();
        assert!(
            refused.starts_with("The download was refused") && refused.contains("a different key"),
            "{refused}"
        );
    }

    #[test]
    fn a_verified_update_is_not_installed_over_a_copy_outside_an_app_bundle() {
        let feed = LocalFeed::listing("9.9.9", ARTIFACT, SIGNATURE);
        let app = app_reading(&feed, Some(TEST_PUBKEY));
        let progress = heard(&app, "progress");
        block_on(check(app.handle())).unwrap().unwrap();

        let error = block_on(install(app.handle())).unwrap_err();
        assert_eq!(
            error,
            "Version 9.9.9 was downloaded and its signature verified, but this copy of the app is not an installed app bundle, so it was not replaced."
        );
        let last = progress.try_iter().last().expect("the download's progress");
        assert_eq!(last["job"], DOWNLOAD_JOB);
        assert_eq!(last["done"], ARTIFACT.len());
    }

    #[test]
    fn only_an_installed_app_bundle_is_updated_in_place() {
        assert_eq!(
            app_bundle(Path::new(
                "/Applications/Claudex History.app/Contents/MacOS/claudex-history"
            )),
            Some(Path::new("/Applications/Claudex History.app"))
        );
        for development in [
            "/Users/you/claudex-history/src-tauri/target/debug/claudex-history",
            "/Applications/Claudex History/Contents/MacOS/claudex-history",
            "/claudex-history",
        ] {
            assert_eq!(app_bundle(Path::new(development)), None, "{development}");
        }
    }

    #[test]
    fn the_update_offer_crosses_the_bridge_by_its_camel_case_names() {
        let offer = UpdateOffer {
            version: "9.9.9".into(),
            current_version: "0.1.0".into(),
            notes: None,
        };
        assert_eq!(
            serde_json::to_value(CoreEvent::UpdateOffer(Some(offer))).unwrap(),
            serde_json::json!({
                "event": "updateOffer",
                "payload": { "version": "9.9.9", "currentVersion": "0.1.0", "notes": null }
            })
        );
    }

    #[test]
    fn the_update_feed_and_key_are_build_configuration_and_the_feed_the_only_remote_origin() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        let endpoints: Vec<Url> = updater["endpoints"]
            .as_array()
            .expect("the release endpoint")
            .iter()
            .map(|endpoint| Url::parse(endpoint.as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(endpoints.len(), 1, "{endpoints:?}");
        assert_eq!(
            (endpoints[0].scheme(), endpoints[0].host_str()),
            ("https", Some("github.com"))
        );
        assert!(
            updater["pubkey"]
                .as_str()
                .is_some_and(|key| !key.is_empty())
        );
        for dangerous in [
            "dangerousInsecureTransportProtocol",
            "dangerousAcceptInvalidCerts",
            "dangerousAcceptInvalidHostnames",
        ] {
            assert!(updater.get(dangerous).is_none(), "{dangerous}");
        }

        // The interface itself can reach nothing remote: every source its
        // content security policies allow is the app's own.
        let local = |source: &str| {
            source.starts_with('\'')
                || (source.ends_with(':') && !source.contains('/'))
                || Url::parse(source)
                    .ok()
                    .and_then(|url| url.host_str().map(|host| host.ends_with("localhost")))
                    .unwrap_or(false)
        };
        for policy in ["csp", "devCsp"] {
            let directives = config["app"]["security"][policy].as_object().unwrap();
            for (directive, sources) in directives {
                for source in sources.as_str().unwrap().split_whitespace() {
                    assert!(local(source), "{policy} {directive} allows {source}");
                }
            }
        }
        // And its windows hold no permission that reaches the network: they
        // use the core, which alone runs the updater, and open links in the
        // person's browser.
        let capabilities = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        for file in files_under(&capabilities) {
            if file.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let capability: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(capabilities.join(&file)).unwrap())
                    .unwrap();
            for permission in capability["permissions"].as_array().unwrap() {
                let name = permission
                    .as_str()
                    .or(permission["identifier"].as_str())
                    .unwrap_or_default();
                assert!(
                    name.starts_with("core:") || name.starts_with("opener:"),
                    "{} grants {name}",
                    file.display()
                );
            }
        }
    }

    #[test]
    fn only_the_updater_can_reach_the_network() {
        // NFR-07, from the source: no code built into the app opens a socket,
        // and only the app's setup and this file name the updater. A network
        // client crate would have to be a dependency of the core, which the
        // release gate's dependency check catches. Test files, the benchmark
        // and each file's own test module, which ends it, are not built into
        // the app; nor are comments.
        let socket = regex::Regex::new(
            r"\b(?:std::net|TcpStream|TcpListener|UdpSocket|libc::(?:socket|connect))\b",
        )
        .unwrap();
        let test_module = regex::Regex::new(r"(?m)^#\[cfg\(test\)\]\s*\nmod \w+ \{").unwrap();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        for file in files_under(&src) {
            let name = file.to_string_lossy();
            let test_only = name.ends_with("tests.rs")
                || name == "test_support.rs"
                || name.starts_with("perf/");
            if test_only || file.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let may_name_updater = name == "lib.rs" || name == "update.rs";
            let text = std::fs::read_to_string(src.join(&file)).unwrap();
            let built = test_module
                .find(&text)
                .map_or(&*text, |tests| &text[..tests.start()]);
            for (at, line) in built.lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default();
                if socket.is_match(code)
                    || (!may_name_updater && code.contains("tauri_plugin_updater"))
                {
                    found.push(format!("{name}:{}", at + 1));
                }
            }
        }
        assert_eq!(found, Vec::<String>::new());
    }
}
