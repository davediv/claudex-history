//! What crosses between the core and the interface: the commands the interface
//! calls, the events it hears, and the error a failing command returns (D-92).
//!
//! Every type that crosses — here, in the [model](crate::model) and in the
//! modules whose status the interface shows, such as the indexer — is
//! exported to TypeScript by ts-rs (`bun run bindings`), so the interface's
//! types cannot drift from the core's without `bun run typecheck` failing.

use std::fmt;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};

use crate::db::{DbError, Index, Library, ProjectList, SessionFilter, SessionPage};
use crate::indexer::{IndexStatus, Indexing};
use crate::paths::DataDir;

/// The error a failing command returns to the interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    /// What went wrong, in a sentence a person can read.
    pub message: String,
}

impl CommandError {
    /// An error saying `message`.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<DbError> for CommandError {
    fn from(error: DbError) -> Self {
        Self::new(error.to_string())
    }
}

/// What a command returns.
pub type CommandResult<T> = Result<T, CommandError>;

/// The most rows one page of a list holds, whatever is asked for.
pub const MAX_PAGE: u32 = 500;

/// Runs `read` on the index, which is the command's error when the library
/// could not be opened or the read fails.
fn read_index<T>(
    library: &Library,
    read: impl FnOnce(&Index) -> Result<T, DbError>,
) -> CommandResult<T> {
    match library {
        Library::Open(index) => {
            // A command that panicked mid-read leaves the index usable.
            let index = index
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Ok(read(&index)?)
        }
        Library::Unavailable(reason) => Err(CommandError::new(reason.clone())),
    }
}

/// The app's version and where it keeps its own files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// The app's version.
    pub version: String,
    /// The app's data folder.
    pub data_dir: String,
}

/// The app's version and data folder.
#[tauri::command]
pub fn app_info<R: Runtime>(
    app: AppHandle<R>,
    data_dir: State<'_, DataDir>,
) -> CommandResult<AppInfo> {
    let data_dir = data_dir.0.to_str().ok_or_else(|| {
        CommandError::new(format!(
            "The data folder {} is not valid UTF-8.",
            data_dir.0.display()
        ))
    })?;
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        data_dir: data_dir.to_owned(),
    })
}

/// Why the library could not be opened, if it could not; the interface
/// shows it in place of the library.
#[tauri::command]
pub fn library_problem(library: State<'_, Library>) -> Option<String> {
    library.problem().map(str::to_owned)
}

/// Where indexing stands: the stores found, how far the current run has
/// got, and what the last run did. The interface asks once when it starts and
/// follows the `indexStatus` event from then on.
#[tauri::command]
pub fn index_status(indexing: State<'_, Indexing>) -> IndexStatus {
    indexing.status()
}

/// A page of the library's list: up to `limit` (at most [`MAX_PAGE`]) of
/// the sessions `filter` lists, in `project` or in every project, newest
/// first, from `offset` on, and how many it lists in all (US-06, US-07,
/// US-25). It runs off the main thread, so a long list never holds up the
/// window.
#[tauri::command(async)]
pub fn session_page(
    library: State<'_, Library>,
    filter: SessionFilter,
    project: Option<i64>,
    offset: u32,
    limit: u32,
) -> CommandResult<SessionPage> {
    read_index(&library, |index| {
        index.session_page(filter, project, offset, limit.min(MAX_PAGE))
    })
}

/// The sidebar's projects, most recently active first, each with how many
/// sessions `filter` lists in it, and how many it lists in all (US-08, D-57).
#[tauri::command(async)]
pub fn projects(library: State<'_, Library>, filter: SessionFilter) -> CommandResult<ProjectList> {
    read_index(&library, |index| index.project_list(filter))
}

/// The events the core sends the interface, each named by its tag and
/// carrying its payload. The interface's event names and payload types are
/// generated from this one declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "event", content = "payload", rename_all = "camelCase")]
pub enum CoreEvent {
    /// A long-running job moved on.
    Progress(Progress),
    /// Indexing moved on: where it stands now, whole.
    IndexStatus(IndexStatus),
}

/// How far a long-running job has got.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Which job, such as `index`.
    pub job: String,
    /// How many steps are done.
    pub done: u64,
    /// How many steps there are, when known.
    pub total: Option<u64>,
}

/// Sends `event` to every window, under its name and with its payload.
pub fn emit<R: Runtime>(app: &AppHandle<R>, event: &CoreEvent) -> tauri::Result<()> {
    let tagged = serde_json::to_value(event)?;
    let name = tagged["event"]
        .as_str()
        .expect("a core event serialises with its name");
    app.emit(name, &tagged["payload"])
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;

    use tauri::test::MockRuntime;
    use tauri::{Listener, Manager};

    use super::*;
    use crate::test_support::mock_app;

    fn app(data_dir: &str) -> tauri::App<MockRuntime> {
        let app = mock_app();
        app.manage(DataDir(PathBuf::from(data_dir)));
        app
    }

    #[test]
    fn a_core_event_serialises_tagged_with_its_name_and_payload() {
        let event = CoreEvent::Progress(Progress {
            job: "index".into(),
            done: 1,
            total: None,
        });
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "event": "progress",
                "payload": { "job": "index", "done": 1, "total": null }
            })
        );
    }

    #[test]
    fn app_info_reports_the_version_and_data_folder() {
        let app = app("/tmp/claudex-bridge-test");
        let info = app_info(app.handle().clone(), app.state::<DataDir>()).unwrap();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.data_dir, "/tmp/claudex-bridge-test");
    }

    #[test]
    fn library_problem_reports_why_the_library_is_unavailable() {
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Unavailable("The library is newer.".into()));
        assert_eq!(
            library_problem(app.state::<Library>()).as_deref(),
            Some("The library is newer.")
        );
    }

    #[test]
    fn the_library_page_command_serves_the_index_in_pages() {
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Open(std::sync::Mutex::new(index)));
        let page = session_page(app.state::<Library>(), SessionFilter::Mine, None, 2, 5).unwrap();
        assert_eq!((page.offset, page.rows.len(), page.total), (2, 5, 13));
        let json = serde_json::to_value(&page.rows[0]).unwrap();
        for field in [
            "source",
            "id",
            "kind",
            "title",
            "folder",
            "projectId",
            "project",
            "branch",
            "lastActive",
            "subagents",
        ] {
            assert!(json.get(field).is_some(), "a row carries {field}");
        }
        let capped = session_page(
            app.state::<Library>(),
            SessionFilter::Everything,
            None,
            0,
            u32::MAX,
        );
        assert_eq!(capped.unwrap().rows.len(), 17);
    }

    #[test]
    fn the_projects_command_counts_each_project_under_the_filter() {
        let (_corpus, _data, index) = crate::test_support::indexed_corpus();
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Open(std::sync::Mutex::new(index)));
        let mine = projects(app.state::<Library>(), SessionFilter::Mine).unwrap();
        let everything = projects(app.state::<Library>(), SessionFilter::Everything).unwrap();
        assert_eq!((mine.all, everything.all), (13, 17));
        let quartz = |list: &ProjectList| {
            list.projects
                .iter()
                .find(|project| project.name == "quartz-app")
                .unwrap()
                .clone()
        };
        let (mine_quartz, all_quartz) = (quartz(&mine), quartz(&everything));
        assert_eq!((mine_quartz.sessions, all_quartz.sessions), (6, 8));
        let narrowed = session_page(
            app.state::<Library>(),
            SessionFilter::Everything,
            Some(all_quartz.id),
            0,
            100,
        )
        .unwrap();
        assert_eq!(narrowed.total, 8);
        assert!(
            narrowed
                .rows
                .iter()
                .all(|row| row.project.as_deref() == Some("quartz-app"))
        );
    }

    #[test]
    fn the_library_page_command_reports_an_unavailable_library() {
        let app = app("/tmp/claudex-bridge-test");
        app.manage(Library::Unavailable("The library is newer.".into()));
        let error =
            session_page(app.state::<Library>(), SessionFilter::Mine, None, 0, 10).unwrap_err();
        assert_eq!(error.message, "The library is newer.");
    }

    #[test]
    fn a_command_error_serialises_with_its_message() {
        assert_eq!(
            serde_json::to_value(CommandError::new("No such session.")).unwrap(),
            serde_json::json!({ "message": "No such session." })
        );
    }

    #[test]
    fn progress_is_emitted_under_its_name() {
        let app = app("/tmp/claudex-bridge-test");
        let (sender, received) = mpsc::channel();
        app.listen("progress", move |event| {
            sender.send(event.payload().to_owned()).unwrap();
        });
        let progress = Progress {
            job: "index".into(),
            done: 3,
            total: Some(10),
        };
        emit(app.handle(), &CoreEvent::Progress(progress)).unwrap();
        let payload: serde_json::Value = serde_json::from_str(&received.recv().unwrap()).unwrap();
        assert_eq!(
            payload,
            serde_json::json!({ "job": "index", "done": 3, "total": 10 })
        );
    }
}
