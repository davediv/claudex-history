//! Where the app keeps its own files.

use std::ffi::OsString;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

/// Environment variable that relocates the app's data folder, so development
/// and test runs never touch the real library.
pub const DATA_DIR_ENV: &str = "CLAUDEX_DATA_DIR";

/// The app's data folder, resolved once at startup and held as managed state.
#[allow(dead_code)] // read by the index and archive once they land
pub struct DataDir(pub PathBuf);

/// The app's data folder: `CLAUDEX_DATA_DIR` when set and non-empty, otherwise
/// the per-user application data folder for the bundle identifier.
pub fn data_dir<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<PathBuf> {
    resolve(std::env::var_os(DATA_DIR_ENV), || app.path().app_data_dir())
}

fn resolve(
    override_dir: Option<OsString>,
    default_dir: impl FnOnce() -> tauri::Result<PathBuf>,
) -> tauri::Result<PathBuf> {
    match override_dir {
        Some(dir) if !dir.is_empty() => Ok(PathBuf::from(dir)),
        _ => default_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mock app built from this app's real configuration and identifier.
    fn app() -> tauri::App<tauri::test::MockRuntime> {
        tauri::test::mock_builder()
            .build(tauri::generate_context!(test = true))
            .expect("mock app")
    }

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
}
