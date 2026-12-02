//! Copy diagnostics (US-44, D-96): what the maintainer needs to follow a bug
//! report, and none of the person's conversations. It holds versions and
//! counts only: the app's, macOS's and the machine's architecture, the CLI
//! versions the sessions were written by, the stores and sessions by source
//! and kind, the records not recognised and the lines not well formed by CLI
//! version, and the space the index and the archive take. Never a message, a title, a project's name or
//! a folder's path; the person pastes it where they choose (NFR-07).

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::bridge::Storage;
use crate::db::{SessionState, SessionTally, StoreOrigin, StoreState};
use crate::indexer::stores::StoreReport;
use crate::model::{SessionKind, Source};

/// The machine the app runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct System {
    /// The app's version.
    pub app: String,
    /// macOS's version, such as `15.1`, or why it is not known.
    pub os: String,
    /// The processor's architecture, such as `aarch64`.
    pub arch: String,
}

impl System {
    /// This machine, running this copy of the app, version `app`.
    pub fn current(app: &str) -> Self {
        Self {
            app: app.to_owned(),
            os: macos_version().unwrap_or_else(|| "unknown".to_owned()),
            arch: std::env::consts::ARCH.to_owned(),
        }
    }
}

/// macOS's version, as `sw_vers` gives it.
fn macos_version() -> Option<String> {
    let output = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let version = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!version.is_empty()).then_some(version)
}

/// What the person's source is called: its tool's name, or its id for one
/// the app has no reader of its own for.
fn name(source: &str) -> String {
    crate::reader::known(&Source::from(source.to_owned()))
        .map_or_else(|| source.to_owned(), |known| known.tool.to_owned())
}

/// How many of each there are, by name: in order, for a stable report.
type Counts = BTreeMap<String, u64>;

fn add(counts: &mut Counts, key: impl Into<String>, by: u64) {
    *counts.entry(key.into()).or_default() += by;
}

/// `counts` in a line, such as `8 mine, 1 headless`.
fn listed(counts: &Counts) -> String {
    counts
        .iter()
        .map(|(key, count)| format!("{count} {key}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `bytes` as a person reads a size, as the interface writes it: "0 bytes",
/// "820 KB", "1.4 GB".
fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} {}", if bytes == 1 { "byte" } else { "bytes" });
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// `count` with `word`, plural when it is not one: "1 session", "3 sessions".
fn plural(count: u64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

fn kind_name(kind: SessionKind) -> &'static str {
    match kind {
        SessionKind::Mine => "mine",
        SessionKind::Headless => "headless",
        SessionKind::Subagent => "subagent",
    }
}

fn origin_name(origin: StoreOrigin) -> &'static str {
    match origin {
        StoreOrigin::Default => "default folder",
        StoreOrigin::Relocated => "relocated",
        StoreOrigin::ExtraFolder => "extra folder",
    }
}

/// The report, from the machine, the stores the last run found, every
/// session the library holds, and the space the app's own copies take.
pub fn report(
    system: &System,
    stores: &[StoreReport],
    sessions: &[SessionTally],
    storage: &Storage,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Claudex History diagnostics");
    let _ = writeln!(out, "App version: {}", system.app);
    let _ = writeln!(out, "macOS: {}", system.os);
    let _ = writeln!(out, "Architecture: {}", system.arch);

    // Stores, by source: how many found and missing, and how each was found.
    let mut by_source: BTreeMap<String, Counts> = BTreeMap::new();
    for store in stores {
        let state = match store.state {
            StoreState::Found => "found",
            StoreState::Missing => "missing",
        };
        add(
            by_source.entry(store.name.clone()).or_default(),
            format!("{state} ({})", origin_name(store.origin)),
            1,
        );
    }
    let _ = writeln!(out, "\nStores: {}", stores.len());
    for (source, counts) in &by_source {
        let _ = writeln!(out, "- {source}: {}", listed(counts));
    }

    // Sessions by source and kind, and those only the archive keeps.
    let mut kinds: BTreeMap<String, Counts> = BTreeMap::new();
    let mut archived: Counts = Counts::new();
    for session in sessions {
        add(
            kinds.entry(name(&session.source)).or_default(),
            kind_name(session.kind),
            1,
        );
        if session.state == SessionState::SourceDeleted {
            add(&mut archived, name(&session.source), 1);
        }
    }
    let _ = writeln!(out, "\nSessions: {}", sessions.len());
    for (source, counts) in &kinds {
        let total: u64 = counts.values().sum();
        let _ = writeln!(out, "- {source}: {total} ({})", listed(counts));
    }
    if !archived.is_empty() {
        let _ = writeln!(out, "- Kept only by the archive: {}", listed(&archived));
    }

    // The CLI versions that wrote the sessions, and the records not
    // recognised or not well formed, put to the version that last wrote each
    // session.
    let mut versions: BTreeMap<(String, String), (u64, u64, u64)> = BTreeMap::new();
    for session in sessions {
        let source = name(&session.source);
        for version in &session.cli_versions {
            versions
                .entry((source.clone(), version.clone()))
                .or_default()
                .0 += 1;
        }
        let last = session
            .cli_versions
            .last()
            .cloned()
            .unwrap_or_else(|| "version not recorded".to_owned());
        let entry = versions.entry((source, last)).or_default();
        if session.cli_versions.is_empty() {
            entry.0 += 1;
        }
        entry.1 += session.unrecognised;
        entry.2 += session.malformed;
    }
    let _ = writeln!(
        out,
        "\nCLI versions seen (sessions written; then the records not recognised and the lines not well formed, by the version that last wrote the session):"
    );
    for ((source, version), (written, unrecognised, malformed)) in &versions {
        let _ = writeln!(
            out,
            "- {source} {version}: {}; {}; {}",
            plural(*written, "session"),
            plural(*unrecognised, "unrecognised record"),
            plural(*malformed, "malformed line")
        );
    }

    let _ = writeln!(out, "\nIndex: {}", size(storage.index));
    let archive = storage
        .archive
        .iter()
        .map(|entry| format!("{} {}", name(entry.source.id()), size(entry.bytes)))
        .collect::<Vec<_>>();
    let _ = writeln!(
        out,
        "Archive: {}",
        if archive.is_empty() {
            "empty".to_owned()
        } else {
            archive.join(", ")
        }
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::SourceBytes;
    use crate::indexer::stores::survey;
    use crate::test_support::{expected, indexed_corpus};

    fn system() -> System {
        System {
            app: "0.1.0".into(),
            os: "15.1".into(),
            arch: "aarch64".into(),
        }
    }

    /// The report on the fixture corpus, indexed whole.
    fn corpus_report() -> String {
        let (corpus, _data, index) = indexed_corpus();
        let stores: Vec<StoreReport> = corpus
            .stores()
            .iter()
            .map(|store| survey(store).0)
            .collect();
        let storage = Storage {
            archive: vec![SourceBytes {
                source: Source::from("claudeCode".to_owned()),
                bytes: 2_412_000,
            }],
            index: 1_380_000,
            source_deleted: 0,
        };
        report(
            &system(),
            &stores,
            &index.session_tallies().unwrap(),
            &storage,
        )
    }

    #[test]
    fn diagnostics_hold_versions_and_counts() {
        let report = corpus_report();
        for line in [
            "App version: 0.1.0",
            "macOS: 15.1",
            "Architecture: aarch64",
            "Stores: 2",
            "- Claude Code: 1 found (relocated)",
            "- Codex: 1 found (relocated)",
            "Sessions: 21",
            "- Claude Code: 11 (1 headless, 8 mine, 2 subagent)",
            "- Codex: 10 (3 headless, 5 mine, 2 subagent)",
            "- Claude Code 2.1.284: 3 sessions; ",
            "- Claude Code 2.1.332: 9 sessions; ",
            "- Codex 0.104.0: 1 session; ",
            "- Codex 0.172.0: 8 sessions; ",
            "- Codex version not recorded: 1 session; ",
            "Index: 1.4 MB",
            "Archive: Claude Code 2.4 MB",
        ] {
            assert!(report.contains(line), "{line:?} missing from:\n{report}");
        }
        // Each version the corpus's sessions name is reported.
        for session in expected()["sessions"].as_array().unwrap() {
            for version in session["cliVersions"].as_array().unwrap() {
                assert!(report.contains(version.as_str().unwrap()), "{version}");
            }
        }
    }

    #[test]
    fn diagnostics_count_every_unread_record_once_by_cli_version() {
        let (_corpus, _data, index) = indexed_corpus();
        let tallies = index.session_tallies().unwrap();
        let unrecognised: u64 = tallies.iter().map(|session| session.unrecognised).sum();
        let malformed: u64 = tallies.iter().map(|session| session.malformed).sum();
        assert!(unrecognised > 0, "the corpus holds records no reader knows");
        assert!(malformed > 0, "and lines that are not records");
        let storage = Storage {
            archive: Vec::new(),
            index: 0,
            source_deleted: 0,
        };
        let report = report(&system(), &[], &tallies, &storage);
        // Each version's line ends with its two counts, such as
        // "1 unrecognised record; 0 malformed lines".
        let counted = |at: usize| -> u64 {
            report
                .lines()
                .filter(|line| line.contains(" unrecognised record"))
                .map(|line| {
                    let part = line.rsplit("; ").nth(at).unwrap();
                    part.split(' ').next().unwrap().parse::<u64>().unwrap()
                })
                .sum()
        };
        assert_eq!(counted(1), unrecognised, "{report}");
        assert_eq!(counted(0), malformed, "{report}");
        assert!(report.contains("Archive: empty"), "{report}");
    }

    #[test]
    fn diagnostics_hold_no_message_title_project_or_folder() {
        let report = corpus_report();
        let expected = expected();
        let mut private: Vec<String> = Vec::new();
        for session in expected["sessions"].as_array().unwrap() {
            for field in ["title", "project", "startFolder", "branch", "label"] {
                if let Some(value) = session[field].as_str() {
                    private.push(value.to_owned());
                }
            }
            for folder in session["folders"].as_array().unwrap() {
                private.push(folder.as_str().unwrap().to_owned());
            }
        }
        for marker in expected["markers"].as_object().unwrap().values() {
            private.push(marker.as_str().unwrap().to_owned());
        }
        private.push(expected["fixtureRoot"].as_str().unwrap().to_owned());
        private.push("fixtures/".to_owned());
        private.push("/tmp".to_owned());
        assert!(private.len() > 50, "the corpus's names and phrases");
        for value in private.iter().filter(|value| value.len() > 3) {
            assert!(
                !report.contains(value.as_str()),
                "the diagnostics name {value:?}:\n{report}"
            );
        }
    }

    #[test]
    fn diagnostics_sizes_read_as_the_interface_writes_them() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(820_000), "820 KB");
        assert_eq!(size(1_400_000_000), "1.4 GB");
    }

    #[test]
    fn diagnostics_find_this_machine() {
        let system = System::current("0.1.0");
        assert_eq!(system.arch, std::env::consts::ARCH);
        assert_ne!(system.os, "", "a version, or unknown");
    }
}
