pub mod archive;
pub mod bridge;
pub mod db;
pub mod indexer;
pub mod model;
pub mod paths;
pub mod projects;
pub mod reader;
#[cfg(test)]
mod test_support;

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
            // A library that cannot be opened is reported in the window,
            // not by failing to start (DB-P1-001).
            let library = db::Library::open_in(&data_dir);
            let open = library.problem().is_none();
            if let db::Library::Open(index) = &library
                && let Ok(settings) = index
                    .lock()
                    .map_err(drop)
                    .and_then(|index| index.settings().map_err(drop))
            {
                bridge::apply_settings(app.handle(), &settings);
            }
            app.manage(library);
            app.manage(indexer::Indexing::default());
            if open {
                indexer::watch::start(
                    app.handle(),
                    data_dir.clone(),
                    || indexer::stores::locate(&indexer::stores::Environment::current()),
                    indexer::watch::WatchConfig::default(),
                )?;
            }
            app.manage(paths::DataDir(data_dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::app_info,
            bridge::library_problem,
            bridge::index_status,
            bridge::session_page,
            bridge::projects,
            bridge::session_detail,
            bridge::transcript_page,
            bridge::transcript_message,
            bridge::unrecognised_records,
            bridge::subagents,
            bridge::transcript_find,
            bridge::settings,
            bridge::update_settings,
            bridge::rebuild_index,
            bridge::storage,
            bridge::purge_archive,
            bridge::vendor_retention,
            bridge::pick_folder,
            bridge::extra_folders,
            bridge::add_folder,
            bridge::remove_folder,
            bridge::remove_session,
            bridge::removed_sessions,
            bridge::restore_session,
            bridge::project_session_count,
            bridge::exclude_project,
            bridge::excluded_projects,
            bridge::include_project
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
