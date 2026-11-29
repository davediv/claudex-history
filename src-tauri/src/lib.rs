pub mod bridge;
pub mod db;
pub mod model;
pub mod paths;
pub mod reader;

use tauri::{AppHandle, Manager};
use tauri_plugin_window_state::StateFlags;

/// The main window's label.
const MAIN_WINDOW: &str = "main";

/// Brings the main window forward, for a second launch of the app (D-89).
fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First, so a second launch hands over before anything else starts.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app)
        }))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .with_filename(paths::window_state_file())
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = paths::data_dir(app.handle())?;
            std::fs::create_dir_all(&data_dir)?;
            let index = db::Index::open_in(&data_dir)?;
            app.manage(std::sync::Mutex::new(index));
            app.manage(paths::DataDir(data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![bridge::app_info])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    #[test]
    fn placeholder() {
        assert_eq!(1 + 1, 2);
    }
}
