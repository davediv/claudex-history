//! Finding the stores: the folders where Claude Code and Codex keep their
//! sessions on this machine, wherever their settings moved them (US-01,
//! D-45).
//!
//! Claude Code keeps its sessions under `~/.claude` unless
//! `CLAUDE_CONFIG_DIR` names another folder, in the environment or in the
//! `env` block of its settings file. Codex keeps its rollouts under
//! `~/.codex` unless `CODEX_HOME` names another folder, and its SQLite files
//! beside them unless `CODEX_SQLITE_HOME` moves those apart. Codex's archived
//! rollouts are inside its store and are listed with it (D-47).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use serde::Serialize;

use crate::db::{StoreOrigin, StoreState};
use crate::model::Source;
use crate::paths::folder_from;
use crate::reader::claude::{self, ClaudeReader};
use crate::reader::codex::{self, CodexReader};
use crate::reader::{Reader, SessionFile};

/// Moves Claude Code's store (D-45).
pub const CLAUDE_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

/// Moves Codex's store (D-45).
pub const CODEX_HOME: &str = "CODEX_HOME";

/// Moves Codex's SQLite files apart from its store (D-45).
pub const CODEX_SQLITE_HOME: &str = "CODEX_SQLITE_HOME";

/// The variables that move a store or its files (D-45).
const RELOCATION: [&str; 3] = [CLAUDE_CONFIG_DIR, CODEX_HOME, CODEX_SQLITE_HOME];

/// How long the login shell may take to report its environment.
const SHELL_TIMEOUT: Duration = Duration::from_secs(3);

/// What finding the stores reads from the process: the home folder and the
/// environment variables that move a store. Tests supply their own.
#[derive(Debug, Clone, Default)]
pub struct Environment {
    /// The person's home folder.
    pub home: Option<PathBuf>,
    /// Environment variables, by name.
    pub vars: HashMap<String, OsString>,
}

impl Environment {
    /// This process's home folder and environment, completed from the
    /// person's login shell for any relocation variable the process lacks:
    /// an app opened from Finder or the Dock does not inherit what the
    /// shell's startup files export (D-45). Asking the shell can take a
    /// moment, so this belongs off the main thread.
    pub fn current() -> Self {
        let vars = RELOCATION
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), std::env::var_os(name)?)))
            .collect();
        let mut env = Self {
            home: std::env::home_dir(),
            vars,
        };
        env.complete_from(login_shell_vars);
        env
    }

    /// Sets each relocation variable not yet set to its value in `shell`,
    /// which is asked only when one is missing.
    fn complete_from(&mut self, shell: impl FnOnce() -> HashMap<String, OsString>) {
        if RELOCATION.iter().all(|name| self.vars.contains_key(*name)) {
            return;
        }
        for (name, value) in shell() {
            if RELOCATION.contains(&name.as_str()) {
                self.vars.entry(name).or_insert(value);
            }
        }
    }

    /// The folder the variable `name` names, when it is set and not blank.
    fn folder(&self, name: &str) -> Option<PathBuf> {
        folder_from(self.vars.get(name)?, self.home.as_deref())
    }
}

/// The environment an interactive login shell of the person's sets up
/// (`$SHELL -l -i -c 'env -0'`); empty when there is no shell, it fails, or
/// it takes longer than [`SHELL_TIMEOUT`].
fn login_shell_vars() -> HashMap<String, OsString> {
    let Some(shell) = std::env::var_os("SHELL") else {
        return HashMap::new();
    };
    let Ok(mut child) = Command::new(shell)
        .args(["-l", "-i", "-c", "env -0"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return HashMap::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        return HashMap::new();
    };
    // Read on a thread of its own, so a shell that never finishes is left
    // behind at the timeout instead of holding the run up.
    let (sender, received) = mpsc::channel();
    thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stdout.read_to_end(&mut output);
        let _ = sender.send(output);
    });
    let output = received.recv_timeout(SHELL_TIMEOUT);
    let _ = child.kill();
    let _ = child.wait();
    output.map(|output| parse_env(&output)).unwrap_or_default()
}

/// The variables in `env -0` output: `NAME=value` entries, each ended by a
/// NUL byte.
fn parse_env(output: &[u8]) -> HashMap<String, OsString> {
    output
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            let (name, value) = entry.split_once('=')?;
            Some((name.to_owned(), OsString::from(value)))
        })
        .collect()
}

/// Where one source keeps its sessions, and how that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreLocation {
    /// The source whose sessions it holds.
    pub source: Source,
    /// The store's folder.
    pub path: PathBuf,
    /// Whether it is the source's default folder or one it was moved to.
    pub origin: StoreOrigin,
}

/// A store and the reader for its files.
pub struct Store {
    /// Where it is and how it was found.
    pub location: StoreLocation,
    /// The reader for its source, set up for this store.
    pub reader: Box<dyn Reader>,
}

/// The store of each source, with its reader: its default folder under
/// `home`, unless its settings name another (D-45). A source whose store
/// cannot be placed, with no home folder and no setting, is left out.
pub fn locate(env: &Environment) -> Vec<Store> {
    [claude_store(env), codex_store(env)]
        .into_iter()
        .flatten()
        .collect()
}

fn claude_store(env: &Environment) -> Option<Store> {
    let default = env.home.as_ref().map(|home| home.join(".claude"));
    let relocated = env.folder(CLAUDE_CONFIG_DIR).or_else(|| {
        let settings = default.as_ref()?.join("settings.json");
        let value = settings_env(&settings, CLAUDE_CONFIG_DIR)?;
        folder_from(OsStr::new(&value), env.home.as_deref())
    });
    let (path, origin) = match relocated {
        Some(path) => (path, StoreOrigin::Relocated),
        None => (default?, StoreOrigin::Default),
    };
    Some(Store {
        location: StoreLocation {
            source: claude::SOURCE,
            path,
            origin,
        },
        reader: Box::new(ClaudeReader),
    })
}

fn codex_store(env: &Environment) -> Option<Store> {
    let (path, origin) = match env.folder(CODEX_HOME) {
        Some(path) => (path, StoreOrigin::Relocated),
        None => (env.home.as_ref()?.join(".codex"), StoreOrigin::Default),
    };
    Some(Store {
        location: StoreLocation {
            source: codex::SOURCE,
            path,
            origin,
        },
        reader: Box::new(CodexReader::new(env.folder(CODEX_SQLITE_HOME))),
    })
}

/// The variable `name` in the `env` block of the Claude Code settings file at
/// `settings`, when the file can be read and sets it.
fn settings_env(settings: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(settings).ok()?;
    let settings: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(settings.get("env")?.get(name)?.as_str()?.to_owned())
}

/// A reader for each source the app knows, as it reads a folder the person
/// added rather than a store it found.
fn readers() -> Vec<Box<dyn Reader>> {
    vec![Box::new(ClaudeReader), Box::new(CodexReader::new(None))]
}

/// The stores in `folder`, a folder the person added (D-67): one for each
/// source whose session files it holds, laid out as a store or flat; none
/// when it holds none, or is not there.
pub fn extra_stores(folder: &Path) -> Vec<Store> {
    readers()
        .into_iter()
        .filter(|reader| reader.recognises(folder).unwrap_or(false))
        .map(|reader| Store {
            location: StoreLocation {
                source: reader.source(),
                path: folder.to_owned(),
                origin: StoreOrigin::ExtraFolder,
            },
            reader,
        })
        .collect()
}

/// A folder the person added, as settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FolderReport {
    /// The folder.
    pub path: String,
    /// Whether it is there.
    pub state: StoreState,
    /// The sources whose session files it holds; none when it holds none
    /// that are recognised.
    pub sources: Vec<Source>,
}

/// What `folder`, a folder the person added, holds.
pub fn folder_report(folder: &Path) -> FolderReport {
    FolderReport {
        path: folder.to_string_lossy().into_owned(),
        state: if folder.is_dir() {
            StoreState::Found
        } else {
            StoreState::Missing
        },
        sources: extra_stores(folder)
            .into_iter()
            .map(|store| store.location.source)
            .collect(),
    }
}

/// How many days Claude Code keeps a session when its settings say nothing
/// (D-42).
pub const DEFAULT_RETENTION_DAYS: u32 = 30;

/// The setting in Claude Code's settings file that says how many days it
/// keeps a session before deleting it (D-42).
pub const RETENTION_SETTING: &str = "cleanupPeriodDays";

/// How long Claude Code keeps sessions, as its settings say (US-24, D-42).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Retention {
    /// How many days a session is kept.
    pub days: u32,
    /// Whether the settings file sets it, rather than the default holding.
    pub set: bool,
    /// The settings file that sets it.
    pub settings_file: String,
    /// The setting's name, for the vendor's advice to raise it.
    pub setting: String,
}

/// How long Claude Code keeps the sessions in its store at `store`, read
/// from the store's settings file, which is only ever read (D-56): the
/// default when the file or the setting is missing or not a whole number of
/// days from 1 up.
pub fn retention(store: &Path) -> Retention {
    let file = store.join("settings.json");
    let days = fs::read_to_string(&file)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|settings| settings.get(RETENTION_SETTING)?.as_u64())
        .filter(|days| *days >= 1)
        .and_then(|days| u32::try_from(days).ok());
    Retention {
        days: days.unwrap_or(DEFAULT_RETENTION_DAYS),
        set: days.is_some(),
        settings_file: file.to_string_lossy().into_owned(),
        setting: RETENTION_SETTING.to_owned(),
    }
}

/// A store as the first run and settings report it: where it is, how it was
/// found, and how many sessions it holds (US-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct StoreReport {
    /// The source whose sessions it holds.
    pub source: Source,
    /// The source's name, such as "Claude Code".
    pub name: String,
    /// The store's folder.
    pub path: String,
    /// Whether it is the source's default folder or one it was moved to.
    pub origin: StoreOrigin,
    /// Whether the folder is there. A missing store is normal: the person may
    /// use only one of the sources.
    pub state: StoreState,
    /// How many sessions it holds.
    pub sessions: u64,
    /// Why its sessions could not be listed, when they could not.
    pub problem: Option<String>,
}

/// Lists the sessions of `store`, and reports what was found. A folder that
/// is not there is reported missing, not as a problem.
pub fn survey(store: &Store) -> (StoreReport, Vec<SessionFile>) {
    let (location, reader) = (&store.location, store.reader.as_ref());
    let mut report = StoreReport {
        source: location.source.clone(),
        name: reader.name().to_owned(),
        path: location.path.to_string_lossy().into_owned(),
        origin: location.origin,
        state: StoreState::Missing,
        sessions: 0,
        problem: None,
    };
    if !location.path.is_dir() {
        return (report, Vec::new());
    }
    report.state = StoreState::Found;
    match reader.list(&location.path) {
        Ok(files) => {
            report.sessions = files.len() as u64;
            (report, files)
        }
        Err(error) => {
            report.problem = Some(error.to_string());
            (report, Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{copy_tree, fixtures};

    /// A home folder with nothing set in the environment.
    fn env_at(home: &Path) -> Environment {
        Environment {
            home: Some(home.to_owned()),
            vars: HashMap::new(),
        }
    }

    fn with(mut env: Environment, name: &str, value: &Path) -> Environment {
        env.vars
            .insert(name.to_owned(), value.as_os_str().to_owned());
        env
    }

    fn surveyed(store: &Store) -> StoreReport {
        survey(store).0
    }

    fn locations(stores: &[Store]) -> Vec<StoreLocation> {
        stores.iter().map(|store| store.location.clone()).collect()
    }

    #[test]
    fn relocation_variables_the_process_lacks_come_from_the_login_shell() {
        let mut env = with(
            env_at(Path::new("/home/someone")),
            CLAUDE_CONFIG_DIR,
            Path::new("/from/process"),
        );
        env.complete_from(|| {
            parse_env(b"CLAUDE_CONFIG_DIR=/from/shell\0CODEX_HOME=/a=b\0PATH=/bin\0\0")
        });
        assert_eq!(
            env.vars[CLAUDE_CONFIG_DIR], "/from/process",
            "the process wins"
        );
        assert_eq!(env.vars[CODEX_HOME], "/a=b");
        assert!(
            !env.vars.contains_key("PATH"),
            "only the relocation variables"
        );
        assert!(!env.vars.contains_key(CODEX_SQLITE_HOME));

        let mut complete = env_at(Path::new("/home/someone"));
        for name in RELOCATION {
            complete.vars.insert(name.into(), "/set".into());
        }
        complete.complete_from(|| panic!("the shell is not asked when nothing is missing"));
    }

    #[test]
    fn the_default_stores_are_found_with_their_session_counts() {
        let home = tempfile::tempdir().unwrap();
        copy_tree(&fixtures().join("claude"), &home.path().join(".claude"));
        copy_tree(&fixtures().join("codex"), &home.path().join(".codex"));

        let stores = locate(&env_at(home.path()));
        let reports: Vec<StoreReport> = stores.iter().map(surveyed).collect();
        assert_eq!(
            reports,
            [
                StoreReport {
                    source: claude::SOURCE,
                    name: "Claude Code".into(),
                    path: home.path().join(".claude").to_string_lossy().into(),
                    origin: StoreOrigin::Default,
                    state: StoreState::Found,
                    sessions: 11,
                    problem: None,
                },
                StoreReport {
                    source: codex::SOURCE,
                    name: "Codex".into(),
                    path: home.path().join(".codex").to_string_lossy().into(),
                    origin: StoreOrigin::Default,
                    state: StoreState::Found,
                    sessions: 10,
                    problem: None,
                },
            ]
        );
    }

    #[test]
    fn an_absent_store_is_reported_missing_not_as_an_error() {
        let home = tempfile::tempdir().unwrap();
        let reports: Vec<StoreReport> = locate(&env_at(home.path())).iter().map(surveyed).collect();
        assert_eq!(reports.len(), 2);
        for report in reports {
            assert_eq!(report.state, StoreState::Missing);
            assert_eq!(report.sessions, 0);
            assert_eq!(report.problem, None);
        }
    }

    #[test]
    fn the_relocation_variables_in_the_environment_are_honoured() {
        let home = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        let env = with(
            env_at(home.path()),
            CLAUDE_CONFIG_DIR,
            &fixtures().join("claude"),
        );
        let env = with(env, CODEX_HOME, &fixtures().join("codex"));
        let env = with(env, CODEX_SQLITE_HOME, state.path());

        let stores = locate(&env);
        assert_eq!(
            locations(&stores),
            [
                StoreLocation {
                    source: claude::SOURCE,
                    path: std::path::absolute(fixtures().join("claude")).unwrap(),
                    origin: StoreOrigin::Relocated,
                },
                StoreLocation {
                    source: codex::SOURCE,
                    path: std::path::absolute(fixtures().join("codex")).unwrap(),
                    origin: StoreOrigin::Relocated,
                },
            ]
        );
        let counts: Vec<u64> = stores
            .iter()
            .map(|store| surveyed(store).sessions)
            .collect();
        assert_eq!(counts, [11, 10]);
    }

    #[test]
    fn claude_config_dir_in_the_settings_env_block_is_honoured() {
        let home = tempfile::tempdir().unwrap();
        let claude = fixtures().join("claude");
        fs::create_dir(home.path().join(".claude")).unwrap();
        let settings = serde_json::json!({ "env": { CLAUDE_CONFIG_DIR: claude } });
        fs::write(
            home.path().join(".claude/settings.json"),
            settings.to_string(),
        )
        .unwrap();

        let store = &locate(&env_at(home.path()))[0];
        assert_eq!(store.location.path, std::path::absolute(&claude).unwrap());
        assert_eq!(store.location.origin, StoreOrigin::Relocated);
        assert_eq!(surveyed(store).sessions, 11);

        let elsewhere = tempfile::tempdir().unwrap();
        let env = with(env_at(home.path()), CLAUDE_CONFIG_DIR, elsewhere.path());
        assert_eq!(
            locate(&env)[0].location.path,
            elsewhere.path(),
            "the environment wins over the settings file"
        );
    }

    #[test]
    fn an_unreadable_settings_file_and_empty_variables_are_ignored() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir(home.path().join(".claude")).unwrap();
        fs::write(home.path().join(".claude/settings.json"), "{ not json").unwrap();
        let env = with(env_at(home.path()), CODEX_HOME, Path::new(""));

        let stores = locations(&locate(&env));
        assert_eq!(stores[0].path, home.path().join(".claude"));
        assert_eq!(stores[0].origin, StoreOrigin::Default);
        assert_eq!(stores[1].path, home.path().join(".codex"));
        assert_eq!(stores[1].origin, StoreOrigin::Default);
    }

    #[test]
    fn extra_folders_are_recognised_as_stores_or_flat_and_labelled_with_their_source() {
        let codex = tempfile::tempdir().unwrap();
        let rollouts = fixtures().join("codex/sessions/2026/11/24");
        for entry in fs::read_dir(&rollouts).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), codex.path().join(entry.file_name())).unwrap();
        }
        let flat = folder_report(codex.path());
        assert_eq!(flat.state, StoreState::Found);
        assert_eq!(flat.sources, [codex::SOURCE], "a flat folder of rollouts");
        let stores = extra_stores(codex.path());
        assert_eq!(stores[0].location.origin, StoreOrigin::ExtraFolder);
        assert_eq!(surveyed(&stores[0]).sessions, 3);

        let claude = tempfile::tempdir().unwrap();
        copy_tree(&fixtures().join("claude"), claude.path());
        assert_eq!(
            folder_report(claude.path()).sources,
            [claude::SOURCE],
            "a store copy"
        );

        // A flat folder of both sources' session files is both.
        let project = fixtures().join("claude/projects/-tmp-claudex-fixtures-harbor-cli");
        for entry in fs::read_dir(project).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), codex.path().join(entry.file_name())).unwrap();
        }
        assert_eq!(
            folder_report(codex.path()).sources,
            [claude::SOURCE, codex::SOURCE]
        );

        let empty = tempfile::tempdir().unwrap();
        fs::write(empty.path().join("notes.txt"), "nothing here").unwrap();
        let none = folder_report(empty.path());
        assert_eq!((none.state, none.sources.len()), (StoreState::Found, 0));
        let gone = folder_report(&empty.path().join("gone"));
        assert_eq!((gone.state, gone.sources.len()), (StoreState::Missing, 0));
    }

    #[test]
    fn the_archive_section_reads_claude_codes_retention_and_never_writes_it() {
        let settings = fixtures().join("claude/settings.json");
        let before = fs::read(&settings).unwrap();
        let read = retention(&fixtures().join("claude"));
        assert_eq!(
            read,
            Retention {
                days: 45,
                set: true,
                settings_file: settings.to_string_lossy().into_owned(),
                setting: "cleanupPeriodDays".into(),
            }
        );
        assert_eq!(fs::read(&settings).unwrap(), before, "D-56");

        let home = tempfile::tempdir().unwrap();
        let unset = retention(home.path());
        assert_eq!((unset.days, unset.set), (30, false), "D-42");
        for bad in [
            "{ not json",
            "{\"cleanupPeriodDays\": 0}",
            "{\"cleanupPeriodDays\": \"9\"}",
        ] {
            fs::write(home.path().join("settings.json"), bad).unwrap();
            assert_eq!(retention(home.path()).days, 30, "{bad}");
        }
    }

    #[test]
    fn codex_titles_are_read_from_a_moved_state_database() {
        let store = tempfile::tempdir().unwrap();
        let state = tempfile::tempdir().unwrap();
        copy_tree(&fixtures().join("codex"), store.path());
        fs::rename(
            store.path().join("state_5.sqlite"),
            state.path().join("state_5.sqlite"),
        )
        .unwrap();
        let env = with(Environment::default(), CODEX_HOME, store.path());
        let env = with(env, CODEX_SQLITE_HOME, state.path());

        let store = locate(&env).pop().unwrap();
        let reader = store.reader.as_ref();
        let (_, files) = survey(&store);
        let guardian = files
            .iter()
            .find(|file| file.id == "c0de0000-0000-7000-8000-000000000005")
            .unwrap();
        let read = crate::reader::read(reader, guardian, crate::reader::Position::START).unwrap();
        assert_eq!(
            read.session.title().as_deref(),
            Some("Review the tag filter patch"),
            "titled only in the threads table"
        );
    }
}
