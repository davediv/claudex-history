//! Copy diagnostics (US-44, D-96): what the maintainer needs to follow a bug
//! report, and none of the person's conversations. It holds versions and
//! counts only: the app's, macOS's and the machine's architecture, the CLI
//! versions the sessions were written by, the stores and sessions by source
//! and kind, the records not recognised and the lines not well formed by CLI
//! version, and the space the index and the archive take. Never a message, a
//! title, a project's name or a folder's path; the person pastes it where
//! they choose (NFR-07).

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::sync::OnceLock;

use crate::bridge::SourceBytes;
use crate::db::{SessionState, SessionTally, StoreOrigin, to_text};
use crate::indexer::stores::StoreReport;
use crate::reader::source_name;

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
            os: macos_version().to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
        }
    }
}

/// macOS's version, or `unknown`: asked of `sw_vers` once, as it does not
/// change while the app runs.
fn macos_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| sw_vers().unwrap_or_else(|| "unknown".to_owned()))
}

/// macOS's version, as `sw_vers` gives it.
fn sw_vers() -> Option<String> {
    let output = std::process::Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let version = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (!version.is_empty()).then_some(version)
}

/// How many of each there are, by name: in order, for a stable report.
type Counts = BTreeMap<String, u64>;

/// Counts one more `key`.
fn add(counts: &mut Counts, key: impl Into<String>) {
    *counts.entry(key.into()).or_default() += 1;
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
    // Rounded as the interface rounds, which `{:.1}` and `{:.0}` alone do not
    // at a tie: they round 1.25 and 12.5 to even, 1.2 and 12.
    if value < 10.0 {
        // `toFixed(1)` rounds the exact value, a tie up. A tie is exact only
        // in quarters: an odd number of them, such as 1.25 or 2.75. Any
        // other value, such as 1.45 (just under, in binary), `{:.1}` rounds
        // as `toFixed(1)` does.
        let quarters = value * 4.0;
        let tie = quarters.fract() == 0.0 && quarters % 2.0 == 1.0;
        let value = if tie {
            (value * 10.0).ceil() / 10.0
        } else {
            value
        };
        format!("{value:.1} {}", UNITS[unit])
    } else {
        // `Math.round`, a half up.
        format!("{:.0} {}", value.round(), UNITS[unit])
    }
}

/// `count` with `word`, plural when it is not one: "1 session", "3 sessions".
fn plural(count: u64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

/// How a store was found, as the report says it.
fn origin_name(origin: StoreOrigin) -> &'static str {
    match origin {
        StoreOrigin::Default => "default folder",
        StoreOrigin::Relocated => "relocated",
        StoreOrigin::ExtraFolder => "extra folder",
    }
}

/// What one version of a source's CLI wrote: the sessions it wrote, and the
/// records not recognised and the lines not well formed in those it was the
/// last to write.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct VersionTally {
    written: u64,
    unrecognised: u64,
    malformed: u64,
}

/// The sessions counted by their source's name: by kind, those only the
/// archive keeps, and by the CLI version that wrote them.
#[derive(Debug, Default)]
struct SessionCounts {
    kinds: BTreeMap<String, Counts>,
    archived: Counts,
    versions: BTreeMap<(String, String), VersionTally>,
}

impl SessionCounts {
    /// `sessions`, counted.
    fn of(sessions: &[SessionTally]) -> Self {
        // What a session whose records name no version was written by.
        let not_recorded = ["version not recorded".to_owned()];
        let mut counts = Self::default();
        for session in sessions {
            let source = source_name(&session.source).to_owned();
            add(
                counts.kinds.entry(source.clone()).or_default(),
                &session.kind,
            );
            if session.state == SessionState::SourceDeleted {
                add(&mut counts.archived, &source);
            }
            let versions: &[String] = if session.cli_versions.is_empty() {
                &not_recorded
            } else {
                &session.cli_versions
            };
            for (at, version) in versions.iter().enumerate() {
                let tally = counts
                    .versions
                    .entry((source.clone(), version.clone()))
                    .or_default();
                tally.written += 1;
                // What the session's records held that could not be read
                // is put to the version that last wrote it.
                if at + 1 == versions.len() {
                    tally.unrecognised += session.unrecognised;
                    tally.malformed += session.malformed;
                }
            }
        }
        counts
    }
}

/// Why the library could not be opened, as the report gives it: `reason`
/// with the data folder `data_dir`, which names the person, left out.
pub fn without_folder(reason: &str, data_dir: &Path) -> String {
    reason.replace(&*data_dir.to_string_lossy(), "<data folder>")
}

/// The report, from the machine, the stores found, every session the
/// library holds or why it could not be opened (see [`without_folder`]), and
/// the space the app's own copies take: the archive's, by source, and the
/// index's, in bytes.
pub fn report(
    system: &System,
    stores: &[StoreReport],
    sessions: Result<&[SessionTally], &str>,
    archive: &[SourceBytes],
    index: u64,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Claudex History diagnostics");
    let _ = writeln!(out, "App version: {}", system.app);
    let _ = writeln!(out, "macOS: {}", system.os);
    let _ = writeln!(out, "Architecture: {}", system.arch);

    // Stores, by source: how many found and missing, and how each was found.
    let mut by_source: BTreeMap<String, Counts> = BTreeMap::new();
    for store in stores {
        add(
            by_source.entry(store.name.clone()).or_default(),
            format!("{} ({})", to_text(&store.state), origin_name(store.origin)),
        );
    }
    let _ = writeln!(out, "\nStores: {}", stores.len());
    for (source, counts) in &by_source {
        let _ = writeln!(out, "- {source}: {}", listed(counts));
    }

    match sessions {
        Ok(sessions) => write_sessions(&mut out, sessions),
        Err(reason) => {
            let _ = writeln!(
                out,
                "\nThe library could not be opened, so no session is counted: {reason}"
            );
        }
    }

    let _ = writeln!(out, "\nIndex: {}", size(index));
    let archive = archive
        .iter()
        .map(|entry| format!("{} {}", source_name(&entry.source), size(entry.bytes)))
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

/// Writes the report's sessions to `out`: by source and kind, those only the
/// archive keeps, and the CLI versions that wrote them.
fn write_sessions(out: &mut String, sessions: &[SessionTally]) {
    // Sessions by source and kind, and those only the archive keeps.
    let counts = SessionCounts::of(sessions);
    let _ = writeln!(out, "\nSessions: {}", sessions.len());
    for (source, kinds) in &counts.kinds {
        let total: u64 = kinds.values().sum();
        let _ = writeln!(out, "- {source}: {total} ({})", listed(kinds));
    }
    if !counts.archived.is_empty() {
        let _ = writeln!(
            out,
            "- Kept only by the archive: {}",
            listed(&counts.archived)
        );
    }

    // The CLI versions that wrote the sessions, and the records not
    // recognised or not well formed, put to the version that last wrote each
    // session.
    let _ = writeln!(
        out,
        "\nCLI versions seen (sessions written; then the records not recognised and the lines not well formed, by the version that last wrote the session):"
    );
    for ((source, version), tally) in &counts.versions {
        let _ = writeln!(
            out,
            "- {source} {version}: {}; {}; {}",
            plural(tally.written, "session"),
            plural(tally.unrecognised, "unrecognised record"),
            plural(tally.malformed, "malformed line")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DbError;
    use crate::indexer::stores::survey;
    use crate::model::Source;
    use crate::test_support::{Corpus, expected, indexed_corpus, mock_system};

    /// The stores of `corpus`, as the last run found them.
    fn surveyed(corpus: &Corpus) -> Vec<StoreReport> {
        corpus
            .stores()
            .iter()
            .map(|store| survey(store).0)
            .collect()
    }

    /// The archive the reports below name.
    fn archive() -> [SourceBytes; 1] {
        [SourceBytes {
            source: Source::from("claudeCode".to_owned()),
            bytes: 2_412_000,
        }]
    }

    /// The report on the fixture corpus, indexed whole.
    fn corpus_report() -> String {
        let (corpus, _data, index) = indexed_corpus();
        report(
            &mock_system(),
            &surveyed(&corpus),
            Ok(&index.session_tallies().unwrap()),
            &archive(),
            1_380_000,
        )
    }

    #[test]
    fn diagnostics_hold_versions_and_counts() {
        let report = corpus_report();
        for line in [
            "App version: 0.1.0-mock",
            "macOS: mock",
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
        let versions = SessionCounts::of(&tallies).versions;
        let counted =
            |count: fn(&VersionTally) -> u64| -> u64 { versions.values().map(count).sum() };
        assert_eq!(counted(|tally| tally.unrecognised), unrecognised);
        assert_eq!(counted(|tally| tally.malformed), malformed);
        // Each session is written by each version it names, or by one not
        // recorded.
        let written: u64 = tallies
            .iter()
            .map(|session| session.cli_versions.len().max(1) as u64)
            .sum();
        assert_eq!(counted(|tally| tally.written), written);
        let report = report(&mock_system(), &[], Ok(&tallies), &[], 0);
        assert!(report.contains("Archive: empty"), "{report}");
    }

    #[test]
    fn diagnostics_say_why_the_library_could_not_be_opened_and_hold_the_rest() {
        let corpus = Corpus::new();
        let data_dir = Path::new("/Users/someone/Library/Application Support/claudex");
        let reason = DbError::NewerVersion {
            path: data_dir.join("index.sqlite"),
            found: 9,
            supported: 8,
        }
        .to_string();
        let report = report(
            &mock_system(),
            &surveyed(&corpus),
            Err(&without_folder(&reason, data_dir)),
            &archive(),
            1_380_000,
        );
        for line in [
            "App version: 0.1.0-mock",
            "macOS: mock",
            "Architecture: aarch64",
            "Stores: 2",
            "- Claude Code: 1 found (relocated)",
            "The library could not be opened, so no session is counted: The library at <data folder>/index.sqlite was written by a newer version",
            "Index: 1.4 MB",
            "Archive: Claude Code 2.4 MB",
        ] {
            assert!(report.contains(line), "{line:?} missing from:\n{report}");
        }
        assert!(!report.contains("someone"), "no folder:\n{report}");
        assert!(!report.contains("Sessions:"), "{report}");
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
        // A tie up, as `toFixed(1)` and `Math.round` round it, not to even;
        // the rest as the exact value rounds (src/ui/bytes.ts gives the same).
        assert_eq!(size(1_250_000), "1.3 MB");
        assert_eq!(size(3_250_000), "3.3 MB");
        assert_eq!(size(2_750_000), "2.8 MB");
        assert_eq!(size(1_450_000), "1.4 MB");
        assert_eq!(size(1_050_000), "1.1 MB");
        assert_eq!(size(9_950_000), "9.9 MB");
        assert_eq!(size(12_500), "13 KB");
        assert_eq!(size(999_500), "1000 KB");
    }

    #[test]
    fn diagnostics_find_this_machine() {
        let system = System::current("0.1.0");
        assert_eq!(system.arch, std::env::consts::ARCH);
        assert_ne!(system.os, "", "a version, or unknown");
    }
}
