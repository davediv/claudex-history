//! Settings: the person's choices, kept in an own-data table so clearing the
//! derived tables for a rebuild leaves them in place (US-43, NFR-10).
//!
//! Each setting is one row holding its value as JSON. A setting with no row,
//! or with a value this version cannot read (one a newer version wrote),
//! has its default; later features add their settings as fields here.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{DbError, Index};
use crate::resume::Terminal;

/// The app's theme (D-62, D-109).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Dark, the default.
    #[default]
    Dark,
    /// Light.
    Light,
    /// Whichever macOS's appearance is, following it as it changes.
    System,
}

/// Every setting, each at its stored value or its default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The interface's theme.
    pub theme: Theme,
    /// Whether every session is copied into the archive, so it outlives its
    /// source file; on by default (D-22, D-86).
    pub archive_enabled: bool,
    /// Whether indexing is paused: nothing is read until it is resumed
    /// (D-94).
    pub indexing_paused: bool,
    /// Folders the person added beside the stores, read and watched like
    /// them: backups, relocated stores, flat folders of session files
    /// (D-67).
    pub extra_folders: Vec<String>,
    /// Whether the app opens when the person logs in; never turned on
    /// without their asking (D-40).
    pub launch_at_login: bool,
    /// The system-wide shortcut that opens the quick-search panel (US-18),
    /// in the form the shortcut plugin reads, or none.
    pub quick_search_hotkey: Option<String>,
    /// The terminal Resume opens (D-82); Terminal until another is chosen.
    pub terminal: Terminal,
    /// Whether the app checks its release feed for a newer version at launch
    /// and once a day: its only network request, on by default (D-66, D-96).
    pub update_check: bool,
    /// Whether the person has been through the first run, which says what
    /// the app found and will do before it does it; it shows on a fresh data
    /// folder and never again once finished (US-41, D-85).
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            archive_enabled: true,
            indexing_paused: false,
            extra_folders: Vec::new(),
            launch_at_login: false,
            quick_search_hotkey: Some(crate::panel::DEFAULT_HOTKEY.to_owned()),
            terminal: Terminal::default(),
            update_check: true,
            first_run_done: false,
        }
    }
}

/// Settings as JSON, by name.
fn to_map(settings: &Settings) -> Map<String, Value> {
    match serde_json::to_value(settings) {
        Ok(Value::Object(map)) => map,
        _ => unreachable!("settings serialise as an object"),
    }
}

/// `base` with the setting `key` set to `value`, when that is a value the
/// setting can take.
fn with(base: &Map<String, Value>, key: &str, value: Value) -> Option<Map<String, Value>> {
    let mut changed = base.clone();
    changed.insert(key.to_owned(), value);
    serde_json::from_value::<Settings>(Value::Object(changed.clone())).ok()?;
    Some(changed)
}

impl Index {
    /// Every setting: its stored value, or its default when none is stored
    /// or the stored one cannot be read.
    pub fn settings(&self) -> Result<Settings, DbError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT key, value FROM own_settings")?;
        let stored = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut map = to_map(&Settings::default());
        for (key, json) in stored {
            if !map.contains_key(&key) {
                continue;
            }
            if let Some(changed) = serde_json::from_str(&json)
                .ok()
                .and_then(|value| with(&map, &key, value))
            {
                map = changed;
            }
        }
        Ok(serde_json::from_value(Value::Object(map))?)
    }

    /// Sets the one setting `key` to `value`, as [`Index::update_settings`]
    /// sets several.
    pub fn set_setting(&mut self, key: &str, value: impl Serialize) -> Result<Settings, DbError> {
        let mut changes = Map::new();
        changes.insert(key.to_owned(), serde_json::to_value(value)?);
        self.update_settings(&changes)
    }

    /// Sets each setting `changes` names to its value, all or none, and
    /// returns every setting as it now stands. A name that is not a setting,
    /// or a value it cannot take, changes nothing.
    pub fn update_settings(&mut self, changes: &Map<String, Value>) -> Result<Settings, DbError> {
        let mut map = to_map(&self.settings()?);
        for (key, value) in changes {
            if !map.contains_key(key) {
                return Err(DbError::InvalidSetting(format!(
                    "There is no setting {key}."
                )));
            }
            map = with(&map, key, value.clone()).ok_or_else(|| {
                DbError::InvalidSetting(format!("{value} is not a value {key} can take."))
            })?;
        }
        let tx = self.conn.transaction()?;
        {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO own_settings (key, value) VALUES (?1, ?2)
                ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )?;
            for key in changes.keys() {
                upsert.execute(params![key, serde_json::to_string(&map[key])?])?;
            }
        }
        tx.commit()?;
        Ok(serde_json::from_value(Value::Object(map))?)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_support::temp_index;

    fn changes(value: Value) -> Map<String, Value> {
        match value {
            Value::Object(map) => map,
            _ => panic!("changes are an object"),
        }
    }

    #[test]
    fn a_fresh_install_has_the_default_settings_with_dark_theme() {
        let (_dir, index) = temp_index();
        let settings = index.settings().unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.theme, Theme::Dark);
        assert!(settings.archive_enabled, "the archive is on by default");
        assert!(!settings.launch_at_login, "never on unasked (D-40)");
        assert_eq!(settings.terminal, Terminal::Terminal, "Terminal (D-82)");
        assert!(settings.update_check, "the update check is on (D-66)");
        assert!(!settings.first_run_done, "the first run is still to come");
    }

    #[test]
    fn settings_are_stored_and_read_back_after_reopening() {
        let (dir, mut index) = temp_index();
        let updated = index
            .update_settings(&changes(json!({ "theme": "light" })))
            .unwrap();
        assert_eq!(updated.theme, Theme::Light);
        drop(index);

        let reopened = Index::open_in(dir.path()).unwrap();
        assert_eq!(reopened.settings().unwrap().theme, Theme::Light);
    }

    #[test]
    fn settings_cross_the_bridge_by_their_camel_case_names() {
        assert_eq!(
            serde_json::to_value(Settings {
                theme: Theme::System,
                archive_enabled: false,
                indexing_paused: true,
                extra_folders: vec!["/backups/codex".into()],
                launch_at_login: true,
                quick_search_hotkey: Some("Alt+KeyK".into()),
                terminal: Terminal::ITerm2,
                update_check: false,
                first_run_done: true,
            })
            .unwrap(),
            json!({
                "theme": "system",
                "archiveEnabled": false,
                "indexingPaused": true,
                "extraFolders": ["/backups/codex"],
                "launchAtLogin": true,
                "quickSearchHotkey": "Alt+KeyK",
                "terminal": "iTerm2",
                "updateCheck": false,
                "firstRunDone": true
            })
        );
    }

    #[test]
    fn an_unknown_setting_or_value_changes_nothing() {
        let (_dir, mut index) = temp_index();
        index
            .update_settings(&changes(json!({ "theme": "light" })))
            .unwrap();
        for bad in [
            json!({ "theme": "sepia" }),
            json!({ "theme": "dark", "volume": 11 }),
        ] {
            let error = index.update_settings(&changes(bad)).unwrap_err();
            assert!(matches!(error, DbError::InvalidSetting(_)), "{error}");
        }
        assert_eq!(index.settings().unwrap().theme, Theme::Light);
    }

    #[test]
    fn a_stored_value_this_version_cannot_read_falls_back_to_its_default() {
        let (_dir, index) = temp_index();
        index
            .conn
            .execute_batch(
                "INSERT INTO own_settings VALUES ('theme', '\"sepia\"');
                INSERT INTO own_settings VALUES ('fromNewerVersion', 'true');",
            )
            .unwrap();
        assert_eq!(index.settings().unwrap(), Settings::default());
    }

    #[test]
    fn clearing_the_derived_tables_leaves_every_setting_in_place() {
        let (_corpus, _data, mut index) = crate::test_support::indexed_corpus();
        let chosen = index
            .update_settings(&changes(json!({ "theme": "system" })))
            .unwrap();
        index.clear_derived().unwrap();
        assert_eq!(index.settings().unwrap(), chosen);
        assert!(index.sessions_by_last_active(1).unwrap().is_empty());
    }
}
