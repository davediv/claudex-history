//! What crosses between the core and the interface: the commands the interface
//! calls, the events it hears, and the error a failing command returns (D-92).
//!
//! Every type here and in the [model](crate::model) is exported to TypeScript
//! by ts-rs (`bun run bindings`), so the interface's types cannot drift from
//! the core's without `bun run typecheck` failing.

use std::fmt;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Runtime, State};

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

/// What a command returns.
pub type CommandResult<T> = Result<T, CommandError>;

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

/// The events the core sends the interface, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum EventName {
    /// A long-running job moved on; the payload is [`Progress`].
    Progress,
}

impl EventName {
    /// The name the event is sent under.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Progress => "progress",
        }
    }
}

/// An event payload, sent under its own name.
pub trait Event: Serialize + Clone {
    /// The name it is sent under.
    const NAME: EventName;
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

impl Event for Progress {
    const NAME: EventName = EventName::Progress;
}

/// Sends `event` to every window.
pub fn emit<R: Runtime, E: Event>(app: &AppHandle<R>, event: &E) -> tauri::Result<()> {
    app.emit(E::NAME.as_str(), event)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;

    use tauri::Listener;
    use tauri::Manager;
    use tauri::test::{MockRuntime, mock_builder};

    use super::*;

    fn app(data_dir: &str) -> tauri::App<MockRuntime> {
        let app = mock_builder()
            .build(tauri::generate_context!(test = true))
            .expect("mock app");
        app.manage(DataDir(PathBuf::from(data_dir)));
        app
    }

    #[test]
    fn event_names_serialise_as_they_are_sent() {
        assert_eq!(
            serde_json::to_value(EventName::Progress).unwrap(),
            EventName::Progress.as_str()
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
        app.listen(EventName::Progress.as_str(), move |event| {
            sender.send(event.payload().to_owned()).unwrap();
        });
        let progress = Progress {
            job: "index".into(),
            done: 3,
            total: Some(10),
        };
        emit(app.handle(), &progress).unwrap();
        assert_eq!(
            received.recv().unwrap(),
            r#"{"job":"index","done":3,"total":10}"#
        );
    }
}
