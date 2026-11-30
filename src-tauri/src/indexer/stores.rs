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
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::db::{StoreOrigin, StoreState};
use crate::model::Source;
use crate::reader::claude::{self, ClaudeReader};
use crate::reader::codex::{self, CodexReader};
use crate::reader::{Reader, SessionFile};

/// Moves Claude Code's store (D-45).
pub const CLAUDE_CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

/// Moves Codex's store (D-45).
pub const CODEX_HOME: &str = "CODEX_HOME";

/// Moves Codex's SQLite files apart from its store (D-45).
pub const CODEX_SQLITE_HOME: &str = "CODEX_SQLITE_HOME";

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
    /// This process's home folder and environment.
    pub fn current() -> Self {
        let vars = [CLAUDE_CONFIG_DIR, CODEX_HOME, CODEX_SQLITE_HOME]
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), std::env::var_os(name)?)))
            .collect();
        Self {
            home: std::env::home_dir(),
            vars,
        }
    }

    /// The folder the variable `name` names, when it is set and not empty.
    fn folder(&self, name: &str) -> Option<PathBuf> {
        let value = self.vars.get(name)?.to_str()?;
        self.resolve(value)
    }

    /// `value` as an absolute folder, with a leading `~` meaning the home
    /// folder; `None` when it is empty.
    fn resolve(&self, value: &str) -> Option<PathBuf> {
        let value = value.trim();
        let path = match (value.strip_prefix('~'), &self.home) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                home.join(rest.trim_start_matches('/'))
            }
            _ if value.is_empty() => return None,
            _ => PathBuf::from(value),
        };
        Some(std::path::absolute(&path).unwrap_or(path))
    }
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
    /// For Codex, the folder its SQLite files were moved to, when they were
    /// (`CODEX_SQLITE_HOME`).
    pub state_folder: Option<PathBuf>,
}

impl StoreLocation {
    /// The reader for the store's files.
    pub fn reader(&self) -> Box<dyn Reader> {
        if self.source == claude::SOURCE {
            Box::new(ClaudeReader)
        } else {
            match &self.state_folder {
                Some(folder) => Box::new(CodexReader::new().with_state_folder(folder)),
                None => Box::new(CodexReader::new()),
            }
        }
    }
}

/// The store of each source: its default folder under `home`, unless its
/// settings name another (D-45). A source whose store cannot be placed, with
/// no home folder and no setting, is left out.
pub fn locate(env: &Environment) -> Vec<StoreLocation> {
    [claude_store(env), codex_store(env)]
        .into_iter()
        .flatten()
        .collect()
}

fn claude_store(env: &Environment) -> Option<StoreLocation> {
    let default = env.home.as_ref().map(|home| home.join(".claude"));
    let relocated = env.folder(CLAUDE_CONFIG_DIR).or_else(|| {
        let settings = default.as_ref()?.join("settings.json");
        env.resolve(settings_env(&settings, CLAUDE_CONFIG_DIR)?.as_str())
    });
    let (path, origin) = match relocated {
        Some(path) => (path, StoreOrigin::Relocated),
        None => (default?, StoreOrigin::Default),
    };
    Some(StoreLocation {
        source: claude::SOURCE,
        path,
        origin,
        state_folder: None,
    })
}

fn codex_store(env: &Environment) -> Option<StoreLocation> {
    let (path, origin) = match env.folder(CODEX_HOME) {
        Some(path) => (path, StoreOrigin::Relocated),
        None => (env.home.as_ref()?.join(".codex"), StoreOrigin::Default),
    };
    Some(StoreLocation {
        source: codex::SOURCE,
        path,
        origin,
        state_folder: env.folder(CODEX_SQLITE_HOME),
    })
}

/// The variable `name` in the `env` block of the Claude Code settings file at
/// `settings`, when the file can be read and sets it.
fn settings_env(settings: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(settings).ok()?;
    let settings: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(settings.get("env")?.get(name)?.as_str()?.to_owned())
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

/// Lists the sessions of the store at `location` with `reader`, and reports
/// what was found. A folder that is not there is reported missing, not as a
/// problem.
pub fn survey(location: &StoreLocation, reader: &dyn Reader) -> (StoreReport, Vec<SessionFile>) {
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

    fn surveyed(location: &StoreLocation) -> StoreReport {
        survey(location, location.reader().as_ref()).0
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
        assert!(stores.iter().all(|store| store.state_folder.is_none()));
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
            stores,
            [
                StoreLocation {
                    source: claude::SOURCE,
                    path: std::path::absolute(fixtures().join("claude")).unwrap(),
                    origin: StoreOrigin::Relocated,
                    state_folder: None,
                },
                StoreLocation {
                    source: codex::SOURCE,
                    path: std::path::absolute(fixtures().join("codex")).unwrap(),
                    origin: StoreOrigin::Relocated,
                    state_folder: Some(state.path().to_owned()),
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
        assert_eq!(store.path, std::path::absolute(&claude).unwrap());
        assert_eq!(store.origin, StoreOrigin::Relocated);
        assert_eq!(surveyed(store).sessions, 11);

        let elsewhere = tempfile::tempdir().unwrap();
        let env = with(env_at(home.path()), CLAUDE_CONFIG_DIR, elsewhere.path());
        assert_eq!(
            locate(&env)[0].path,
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

        let stores = locate(&env);
        assert_eq!(stores[0].path, home.path().join(".claude"));
        assert_eq!(stores[0].origin, StoreOrigin::Default);
        assert_eq!(stores[1].path, home.path().join(".codex"));
        assert_eq!(stores[1].origin, StoreOrigin::Default);
    }

    #[test]
    fn a_leading_tilde_is_the_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let env = env_at(home.path());
        assert_eq!(
            env.resolve("~/elsewhere/.claude"),
            Some(home.path().join("elsewhere/.claude"))
        );
        assert_eq!(env.resolve("~"), Some(home.path().to_owned()));
        assert_eq!(env.resolve("  "), None);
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

        let location = locate(&env).pop().unwrap();
        let reader = location.reader();
        let (_, files) = survey(&location, reader.as_ref());
        let guardian = files
            .iter()
            .find(|file| file.id == "c0de0000-0000-7000-8000-000000000005")
            .unwrap();
        let read =
            crate::reader::read(reader.as_ref(), guardian, crate::reader::Position::START).unwrap();
        assert_eq!(
            read.session.title().as_deref(),
            Some("Review the tag filter patch"),
            "titled only in the threads table"
        );
    }
}
