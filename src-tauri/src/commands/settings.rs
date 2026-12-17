//! Persistent application settings, stored as a single JSON row in SQLite.
//! The cloud API key is never stored here — it lives in the OS keychain.

use serde_json::{json, Value};
use tauri::AppHandle;

use crate::{
    db,
    error::TidyError,
    models::{AnalysisRule, AppSettingsSnapshot, CloudKeyStatus, RulePackImport},
    secrets,
};

const SETTINGS_KEY: &str = "app_settings";
/// Rule packs are tiny JSON files; anything bigger is rejected outright.
const MAX_RULE_PACK_BYTES: u64 = 512 * 1024;

/// Strip keychain-derived fields and any legacy plaintext key before writing.
fn sanitized_settings_json(settings: &AppSettingsSnapshot) -> Result<String, TidyError> {
    let mut value = serde_json::to_value(settings).map_err(|error| {
        TidyError::other("settings", format!("Could not serialize settings: {error}"))
    })?;
    if let Value::Object(map) = &mut value {
        map.remove("cloudApiKey");
        map.remove("hasCloudApiKey");
        map.remove("cloudApiKeyMasked");
    }
    serde_json::to_string(&value).map_err(|error| {
        TidyError::other("settings", format!("Could not serialize settings: {error}"))
    })
}

/// Missing fields are filled from defaults, so older databases keep working
/// when a new setting is introduced. Legacy plaintext API keys are migrated to
/// the OS keychain and removed from SQLite.
pub(crate) fn load_settings_inner(app: AppHandle) -> Result<AppSettingsSnapshot, String> {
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
                    Ok(()) => {
                        tracing::info!(
                            "Migrated legacy cloud API key from SQLite to the OS keychain"
                        )
                    }
                    Err(error) => tracing::warn!("Could not migrate legacy cloud API key: {error}"),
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
    let default_value = serde_json::to_value(&defaults).map_err(|error| {
        TidyError::other(
            "settings",
            format!("Could not build default settings: {error}"),
        )
    })?;

    if let (Value::Object(map), Value::Object(default_map)) = (&mut stored, default_value) {
        for (key, value) in default_map {
            map.entry(key).or_insert(value);
        }
    }

    let mut snapshot: AppSettingsSnapshot = serde_json::from_value(stored).map_err(|error| {
        TidyError::other("settings", format!("Stored settings are invalid: {error}"))
    })?;

    if needs_rewrite {
        let clean = sanitized_settings_json(&snapshot)?;
        db::set_setting(&app, SETTINGS_KEY, &clean)?;
    }

    let status = secrets::key_status();
    snapshot.has_cloud_api_key = status.has_cloud_api_key;
    snapshot.cloud_api_key_masked = status.cloud_api_key_masked;
    Ok(snapshot)
}

/// Command entry: settings and keychain reads are blocking I/O, so they run
/// on the blocking thread pool instead of the async runtime workers.
#[tauri::command]
pub async fn load_settings(app: AppHandle) -> Result<AppSettingsSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || load_settings_inner(app))
        .await
        .map_err(|error| TidyError::other("settings", format!("Settings task failed: {error}")))?
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: AppSettingsSnapshot) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let json = sanitized_settings_json(&settings)?;
        db::set_setting(&app, SETTINGS_KEY, &json)?;
        Ok(())
    })
    .await
    .map_err(|error| TidyError::other("settings", format!("Settings task failed: {error}")))?
}

/// Store a cloud API key in the OS keychain. Returns only a masked preview.
#[tauri::command]
pub async fn save_cloud_api_key(key: String) -> Result<CloudKeyStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        secrets::store_cloud_api_key(&key)?;
        Ok(secrets::key_status())
    })
    .await
    .map_err(|error| TidyError::other("settings", format!("Keychain task failed: {error}")))?
}

/// Export the user's custom rules as a portable community rule-pack JSON file.
fn export_rule_pack_inner(path: String, rules: Vec<AnalysisRule>) -> Result<String, String> {
    let target = path.trim();
    if target.is_empty() {
        return Err(TidyError::other("rule_pack", "Choose where to save the rule pack").into());
    }
    let target_path = std::path::Path::new(target);
    let has_json_extension = target_path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
    if !has_json_extension {
        return Err(
            TidyError::other("rule_pack", "Rule packs must be saved as .json files").into(),
        );
    }
    let payload = json!({
        "tidylocalRulePack": 1,
        "exportedAt": chrono::Utc::now().to_rfc3339(),
        "rules": rules,
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|error| {
        TidyError::other(
            "rule_pack",
            format!("Could not serialize rule pack: {error}"),
        )
    })?;
    std::fs::write(target_path, text).map_err(|error| {
        TidyError::other("rule_pack", format!("Could not write rule pack: {error}"))
    })?;
    Ok(target.to_string())
}

/// Command entry: rule-pack export writes to the filesystem, so it runs on
/// the blocking thread pool.
#[tauri::command]
pub async fn export_rule_pack(path: String, rules: Vec<AnalysisRule>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || export_rule_pack_inner(path, rules))
        .await
        .map_err(|error| TidyError::other("rule_pack", format!("Rule pack task failed: {error}")))?
}

/// Import a community rule pack. Every rule is validated before it is
/// returned: destinations must be safe relative folders, patterns non-empty.
fn import_rule_pack_inner(path: String) -> Result<RulePackImport, String> {
    let target = path.trim();
    if target.is_empty() {
        return Err(TidyError::other("rule_pack", "Choose a rule pack file to import").into());
    }
    let metadata = std::fs::metadata(target).map_err(|error| {
        TidyError::other("rule_pack", format!("Could not open rule pack: {error}"))
    })?;
    if !metadata.is_file() {
        return Err(TidyError::other("rule_pack", "Rule pack must be a file").into());
    }
    if metadata.len() > MAX_RULE_PACK_BYTES {
        return Err(TidyError::other("rule_pack", "Rule pack is larger than 512 KB").into());
    }
    let raw = std::fs::read_to_string(target).map_err(|error| {
        TidyError::other("rule_pack", format!("Could not read rule pack: {error}"))
    })?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|_| TidyError::other("rule_pack", "Rule pack is not valid JSON"))?;
    let items = value
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| value.as_array().cloned())
        .ok_or_else(|| {
            TidyError::other(
                "rule_pack",
                "Rule pack must be a JSON array or an object with a \"rules\" array",
            )
        })?;

    let mut rules = Vec::new();
    let mut skipped = 0usize;
    for item in items {
        let name: String = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(60)
            .collect();
        let pattern = match item
            .get("match")
            .or_else(|| item.get("matchPattern"))
            .or_else(|| item.get("pattern"))
            .and_then(Value::as_str)
            .map(str::trim)
        {
            Some(pattern) if !pattern.is_empty() => pattern.chars().take(120).collect::<String>(),
            _ => {
                skipped += 1;
                continue;
            }
        };
        let destination_raw = match item
            .get("destination")
            .or_else(|| item.get("targetFolder"))
            .and_then(Value::as_str)
            .map(str::trim)
        {
            Some(destination) => destination,
            None => {
                skipped += 1;
                continue;
            }
        };
        let components = match crate::util::validate_relative_folder(destination_raw, false) {
            Ok(components) if !components.is_empty() => components,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let enabled = item.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        rules.push(AnalysisRule {
            id: format!("import-{}", uuid::Uuid::new_v4()),
            name: if name.is_empty() {
                format!("Rule {}", rules.len() + 1)
            } else {
                name
            },
            enabled,
            match_pattern: pattern,
            destination: components.join("/"),
        });
    }
    if rules.is_empty() {
        return Err(TidyError::other("rule_pack", "No valid rules found in this pack").into());
    }
    Ok(RulePackImport { rules, skipped })
}

/// Command entry: rule-pack import reads from the filesystem, so it runs on
/// the blocking thread pool.
#[tauri::command]
pub async fn import_rule_pack(path: String) -> Result<RulePackImport, String> {
    tauri::async_runtime::spawn_blocking(move || import_rule_pack_inner(path))
        .await
        .map_err(|error| TidyError::other("rule_pack", format!("Rule pack task failed: {error}")))?
}

/// Delete the cloud API key from the OS keychain.
#[tauri::command]
pub async fn clear_cloud_api_key() -> Result<CloudKeyStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        secrets::delete_cloud_api_key()?;
        Ok(CloudKeyStatus {
            has_cloud_api_key: false,
            cloud_api_key_masked: None,
        })
    })
    .await
    .map_err(|error| TidyError::other("settings", format!("Keychain task failed: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AnalysisRule;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_json(label: &str) -> std::path::PathBuf {
        let unique = format!(
            "tidylocal-pack-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        std::env::temp_dir().join(format!("{unique}.json"))
    }

    fn rule(name: &str, pattern: &str, destination: &str) -> AnalysisRule {
        AnalysisRule {
            id: format!("rule-{name}"),
            name: name.to_string(),
            enabled: true,
            match_pattern: pattern.to_string(),
            destination: destination.to_string(),
        }
    }

    #[test]
    fn exported_rule_pack_round_trips_through_import_with_validation() {
        let path = temp_json("roundtrip");
        let path_string = path.to_string_lossy().into_owned();
        let saved = export_rule_pack_inner(
            path_string.clone(),
            vec![
                rule("Invoices", "*.pdf", "Documents/Invoices"),
                rule("Screenshots", "screenshot*", "Pictures/Screenshots"),
            ],
        )
        .unwrap();
        assert_eq!(saved, path_string);

        let raw: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            raw.get("tidylocalRulePack").and_then(Value::as_u64),
            Some(1)
        );
        assert!(raw.get("exportedAt").and_then(Value::as_str).is_some());
        assert_eq!(raw["rules"].as_array().unwrap().len(), 2);

        let imported = import_rule_pack_inner(path_string).unwrap();
        assert_eq!(imported.skipped, 0);
        assert_eq!(imported.rules.len(), 2);
        assert_eq!(imported.rules[0].name, "Invoices");
        assert_eq!(imported.rules[0].match_pattern, "*.pdf");
        assert_eq!(imported.rules[0].destination, "Documents/Invoices");
        assert!(imported.rules[0].enabled);
        assert!(imported.rules[0].id.starts_with("import-"));
        assert_ne!(imported.rules[0].id, imported.rules[1].id);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn import_accepts_bare_arrays_and_skips_unsafe_or_incomplete_entries() {
        let path = temp_json("validation");
        let pack = json!([
            {"name": "Good", "match": "*.docx", "destination": "Documents/Work"},
            {"name": "Traversal", "match": "*.exe", "destination": "../escape"},
            {"name": "Absolute", "match": "*.exe", "destination": "D:/Sorted"},
            {"name": "Empty dest", "match": "*.exe", "destination": ""},
            {"match": "", "destination": "Documents"},
            {"name": "Pattern only", "match": "*.png"},
            {"name": "Folder variant", "matchPattern": "*.log", "targetFolder": "Logs/Apps", "enabled": false}
        ]);
        std::fs::write(&path, serde_json::to_string(&pack).unwrap()).unwrap();

        let imported = import_rule_pack_inner(path.to_string_lossy().into_owned()).unwrap();
        assert_eq!(imported.rules.len(), 2);
        assert_eq!(imported.skipped, 5);
        assert_eq!(imported.rules[0].name, "Good");
        assert_eq!(imported.rules[1].name, "Folder variant");
        assert_eq!(imported.rules[1].match_pattern, "*.log");
        assert_eq!(imported.rules[1].destination, "Logs/Apps");
        assert!(!imported.rules[1].enabled);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rule_pack_export_and_import_reject_bad_inputs() {
        assert!(export_rule_pack_inner("rule-pack.txt".into(), vec![]).is_err());
        assert!(export_rule_pack_inner("   ".into(), vec![]).is_err());
        assert!(import_rule_pack_inner("   ".into()).is_err());

        let missing = temp_json("missing");
        assert!(import_rule_pack_inner(missing.to_string_lossy().into_owned()).is_err());

        let bad = temp_json("badjson");
        std::fs::write(&bad, "not json").unwrap();
        assert!(import_rule_pack_inner(bad.to_string_lossy().into_owned()).is_err());

        let empty = temp_json("empty");
        std::fs::write(&empty, r#"{"rules": []}"#).unwrap();
        let error = import_rule_pack_inner(empty.to_string_lossy().into_owned()).unwrap_err();
        assert!(error.contains("No valid rules"));

        let _ = std::fs::remove_file(&bad);
        let _ = std::fs::remove_file(&empty);
    }
}
