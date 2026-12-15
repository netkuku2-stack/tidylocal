//! Persistent application settings, stored as a single JSON row in SQLite.

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::{db, models::AppSettingsSnapshot};

const SETTINGS_KEY: &str = "app_settings";

/// Missing fields are filled from defaults, so older databases keep working
/// when a new setting is introduced.
#[tauri::command(async)]
pub fn load_settings(app: AppHandle) -> Result<AppSettingsSnapshot, String> {
    let defaults = AppSettingsSnapshot::default();
    let raw = match db::get_setting(&app, SETTINGS_KEY) {
        Some(raw) => raw,
        None => return Ok(defaults),
    };

    let mut stored: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    let default_value = serde_json::to_value(&defaults)
        .map_err(|error| format!("Could not build default settings: {error}"))?;

    if let (Value::Object(map), Value::Object(default_map)) = (&mut stored, default_value) {
        for (key, value) in default_map {
            map.entry(key).or_insert(value);
        }
    }

    serde_json::from_value(stored)
        .map_err(|error| format!("Stored settings are invalid: {error}"))
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, settings: AppSettingsSnapshot) -> Result<(), String> {
    let json = serde_json::to_string(&settings)
        .map_err(|error| format!("Could not serialize settings: {error}"))?;
    db::set_setting(&app, SETTINGS_KEY, &json)
}
