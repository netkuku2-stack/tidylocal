//! Persistent application settings, stored as a single JSON row in SQLite.
//! The cloud API key is never stored here — it lives in the OS keychain.

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::{
    db,
    models::{AppSettingsSnapshot, CloudKeyStatus},
    secrets,
};

const SETTINGS_KEY: &str = "app_settings";

/// Strip keychain-derived fields and any legacy plaintext key before writing.
fn sanitized_settings_json(settings: &AppSettingsSnapshot) -> Result<String, String> {
    let mut value = serde_json::to_value(settings)
        .map_err(|error| format!("Could not serialize settings: {error}"))?;
    if let Value::Object(map) = &mut value {
        map.remove("cloudApiKey");
        map.remove("hasCloudApiKey");
        map.remove("cloudApiKeyMasked");
    }
    serde_json::to_string(&value)
        .map_err(|error| format!("Could not serialize settings: {error}"))
}

/// Missing fields are filled from defaults, so older databases keep working
/// when a new setting is introduced. Legacy plaintext API keys are migrated to
/// the OS keychain and removed from SQLite.
#[tauri::command(async)]
pub fn load_settings(app: AppHandle) -> Result<AppSettingsSnapshot, String> {
    let defaults = AppSettingsSnapshot::default();
    let raw = match db::get_setting(&app, SETTINGS_KEY) {
        Some(raw) => raw,
        None => {
            let mut snapshot = defaults;
            let status = secrets::key_status();
            snapshot.has_cloud_api_key = status.has_cloud_api_key;
            snapshot.cloud_api_key_masked = status.cloud_api_key_masked;
            return Ok(snapshot);
        }
    };

    let mut stored: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    let mut needs_rewrite = false;
    if let Value::Object(map) = &mut stored {
        if let Some(legacy) = map.remove("cloudApiKey") {
            let legacy_key = legacy.as_str().unwrap_or("").trim().to_string();
            if !legacy_key.is_empty() {
                match secrets::store_cloud_api_key(&legacy_key) {
                    Ok(()) => log::info!("Migrated legacy cloud API key from SQLite to the OS keychain"),
                    Err(error) => log::warn!("Could not migrate legacy cloud API key: {error}"),
                }
            }
            needs_rewrite = true;
        }
        if map.remove("hasCloudApiKey").is_some() {
            needs_rewrite = true;
        }
        if map.remove("cloudApiKeyMasked").is_some() {
            needs_rewrite = true;
        }
    }
    let default_value = serde_json::to_value(&defaults)
        .map_err(|error| format!("Could not build default settings: {error}"))?;

    if let (Value::Object(map), Value::Object(default_map)) = (&mut stored, default_value) {
        for (key, value) in default_map {
            map.entry(key).or_insert(value);
        }
    }

    let mut snapshot: AppSettingsSnapshot = serde_json::from_value(stored)
        .map_err(|error| format!("Stored settings are invalid: {error}"))?;

    if needs_rewrite {
        let clean = sanitized_settings_json(&snapshot)?;
        db::set_setting(&app, SETTINGS_KEY, &clean)?;
    }

    let status = secrets::key_status();
    snapshot.has_cloud_api_key = status.has_cloud_api_key;
    snapshot.cloud_api_key_masked = status.cloud_api_key_masked;
    Ok(snapshot)
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, settings: AppSettingsSnapshot) -> Result<(), String> {
    let json = sanitized_settings_json(&settings)?;
    db::set_setting(&app, SETTINGS_KEY, &json)
}

/// Store a cloud API key in the OS keychain. Returns only a masked preview.
#[tauri::command(async)]
pub fn save_cloud_api_key(key: String) -> Result<CloudKeyStatus, String> {
    secrets::store_cloud_api_key(&key)?;
    Ok(secrets::key_status())
}

/// Delete the cloud API key from the OS keychain.
#[tauri::command(async)]
pub fn clear_cloud_api_key() -> Result<CloudKeyStatus, String> {
    secrets::delete_cloud_api_key()?;
    Ok(CloudKeyStatus {
        has_cloud_api_key: false,
        cloud_api_key_masked: None,
    })
}
