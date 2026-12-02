pub mod archive;
pub mod bridge;
pub mod db;
pub mod diagnostics;
pub mod export;
pub mod indexer;
pub mod model;
pub mod panel;
pub mod paths;
#[cfg(all(test, target_os = "macos"))]
mod perf;
pub mod projects;
pub mod reader;
pub mod resume;
#[cfg(test)]
mod test_support;
pub mod tray;
pub mod update;

use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_window_state::StateFlags;

/// The main window's label.
pub(crate) const MAIN_WINDOW: &str = "main";

/// Locks `mutex`, going on with what it holds if a thread panicked while
/// holding it: everything kept behind one is still worth using.
pub(crate) fn lock<T>(mutex: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First, so a second launch hands over before anything else starts.
        // A second launch brings the main window forward instead (D-89).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app)
        }))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED)
                .with_filename(paths::window_state_file())
                // The panel is placed where the pointer is, each time.
                .with_denylist(&[panel::PANEL_WINDOW])
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        panel::summon(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        // The release feed and the key a download must be signed with are
        // its configuration, `plugins.updater` in tauri.conf.json (D-66).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = paths::data_dir(app.handle())?;
            std::fs::create_dir_all(&data_dir)?;
            // A library that cannot be opened is reported in the window,
            // not by failing to start (DB-P1-001).
            let library = db::Library::open_in(&data_dir);
            let open = library.problem().is_none();
            panel::create(app.handle())?;
            // The settings as saved, read once for everything set up here.
            let saved = match &library {
                db::Library::Open(index) => lock(index).settings().ok(),
                db::Library::Unavailable(_) => None,
            };
            // Managed first, so following the settings sets a pause at once.
            app.manage(indexer::Indexing::default());
            app.manage(bridge::Searching::default());
            app.manage(update::Updates::from_env());
            if let Some(settings) = &saved {
                bridge::apply_settings(app.handle(), settings);
            }
            // The quick-search hotkey, as saved; the default before any is.
            let hotkey = saved.as_ref().map_or_else(
                || Some(panel::DEFAULT_HOTKEY.to_owned()),
                |settings| settings.quick_search_hotkey.clone(),
            );
            panel::register_hotkey(app.handle(), hotkey.as_deref());
            let login = saved
                .as_ref()
                .is_some_and(|settings| settings.launch_at_login);
            // A login item asked for points at this copy of the app, wherever
            // it was moved since.
            if login && let Err(error) = tray::login::set_for_this_app(true) {
                eprintln!("Claudex History: launch at login could not be kept: {error}");
            }
            app.manage(library);
            if open {
                indexer::watch::start(
                    app.handle(),
                    data_dir.clone(),
                    || indexer::stores::locate(&indexer::stores::Environment::current()),
                    indexer::watch::WatchConfig::default(),
                )?;
            }
            app.manage(paths::DataDir(data_dir));
            tray::setup(app.handle())?;
            // At launch and once a day, while the check is on (D-66).
            update::start(app.handle())?;
            Ok(())
        })
        // Closing the window leaves the app in the menu bar, still indexing
        // (US-20); only Quit ends it.
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW => {
                api.prevent_close();
                tray::hide_main_window(window);
            }
            // The panel is only ever hidden.
            WindowEvent::CloseRequested { api, .. } if window.label() == panel::PANEL_WINDOW => {
                api.prevent_close();
                panel::hide(window.app_handle());
            }
            // Clicking elsewhere puts the panel away (US-18).
            WindowEvent::Focused(false) if window.label() == panel::PANEL_WINDOW => {
                panel::hide(window.app_handle());
            }
            _ => {}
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
            bridge::message_markdown,
            bridge::panel_copy,
            bridge::project_timeline,
            bridge::usage_stats,
            bridge::activity,
            bridge::set_starred,
            bridge::add_tag,
            bridge::remove_tag,
            bridge::mark_counts,
            bridge::terminals,
            bridge::resume_session,
            bridge::resume_command,
            bridge::open_in_desktop,
            bridge::session_markdown,
            bridge::save_session_markdown,
            bridge::settings,
            bridge::update_settings,
            bridge::hotkey_problem,
            bridge::rebuild_index,
            bridge::storage,
            bridge::diagnostics,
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
            bridge::include_project,
            bridge::search,
            bridge::transcript_position,
            bridge::chip_values,
            bridge::panel_shown,
            bridge::hide_panel,
            bridge::open_hit,
            bridge::update_offer,
            bridge::check_for_update,
            bridge::dismiss_update,
            bridge::install_update
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // Clicking the app in the Dock opens its window again.
            if let RunEvent::Reopen { .. } = event {
                tray::show_main_window(app);
            }
        });
}
