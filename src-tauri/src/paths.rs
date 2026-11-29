//! Where the app keeps its own files.

use std::ffi::OsString;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

/// Environment variable that relocates the app's data folder, so development
/// and test runs never touch the real library.
pub const DATA_DIR_ENV: &str = "CLAUDEX_DATA_DIR";

/// The app's data folder, resolved once at startup and held as managed state.
pub struct DataDir(pub PathBuf);

/// The app's data folder: `CLAUDEX_DATA_DIR` when set and non-empty, otherwise
/// the per-user application data folder for the bundle identifier.
pub fn data_dir<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<PathBuf> {
    resolve(std::env::var_os(DATA_DIR_ENV), || app.path().app_data_dir())
}

/// The file the window-state plugin keeps the window's frame in. The plugin
/// resolves it against the app's config folder, which on macOS is the data
/// folder; when `CLAUDEX_DATA_DIR` is set it is an absolute path inside that
/// folder instead, so a development run keeps its own window frame.
pub fn window_state_file() -> String {
    window_state_file_for(std::env::var_os(DATA_DIR_ENV))
}

const WINDOW_STATE_FILE: &str = "window-state.json";

fn window_state_file_for(override_dir: Option<OsString>) -> String {
    match relocated(override_dir) {
        Some(dir) => dir.join(WINDOW_STATE_FILE).to_string_lossy().into_owned(),
        None => WINDOW_STATE_FILE.to_owned(),
    }
}

fn resolve(
    override_dir: Option<OsString>,
    default_dir: impl FnOnce() -> tauri::Result<PathBuf>,
) -> tauri::Result<PathBuf> {
    relocated(override_dir).map_or_else(default_dir, Ok)
}

/// The relocated data folder, made absolute so the index and the
/// window-state plugin (which joins it onto its own folder) agree on it.
fn relocated(override_dir: Option<OsString>) -> Option<PathBuf> {
    let dir = PathBuf::from(override_dir.filter(|dir| !dir.is_empty())?);
    Some(std::path::absolute(&dir).unwrap_or(dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::test_support::mock_app as app;

    #[test]
    fn override_relocates_the_data_dir() {
        let app = app();
        let dir = resolve(Some("/tmp/claudex-test-data".into()), || {
            app.path().app_data_dir()
        })
        .unwrap();
        assert_eq!(dir, PathBuf::from("/tmp/claudex-test-data"));
    }

    #[test]
    fn unset_or_empty_uses_the_app_data_dir_for_the_identifier() {
        let app = app();
        assert_eq!(app.config().identifier, "com.div.claudex-history");
        let expected = app.path().app_data_dir().unwrap();
        assert!(expected.ends_with("com.div.claudex-history"));
        #[cfg(target_os = "macos")]
        assert!(expected.ends_with("Library/Application Support/com.div.claudex-history"));

        assert_eq!(
            resolve(None, || app.path().app_data_dir()).unwrap(),
            expected
        );
        assert_eq!(
            resolve(Some("".into()), || app.path().app_data_dir()).unwrap(),
            expected
        );
    }

    #[test]
    fn the_window_state_file_follows_the_relocated_data_dir() {
        assert_eq!(
            window_state_file_for(Some("/tmp/claudex-test-data".into())),
            "/tmp/claudex-test-data/window-state.json"
        );
        assert_eq!(window_state_file_for(None), "window-state.json");
        let relative = window_state_file_for(Some("dev-data".into()));
        assert!(relative.starts_with('/'), "{relative}");
        assert!(
            relative.ends_with("/dev-data/window-state.json"),
            "{relative}"
        );
        assert_eq!(window_state_file_for(Some("".into())), "window-state.json");
    }
}
