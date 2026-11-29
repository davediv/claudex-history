pub mod bridge;
pub mod db;
pub mod model;
pub mod paths;
pub mod reader;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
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
