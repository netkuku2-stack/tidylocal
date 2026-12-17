//! OS keychain storage for the optional cloud API key.
//!
//! The key lives in Windows Credential Manager, macOS Keychain or the Linux
//! Secret Service via the `keyring` crate. It is never written to SQLite and
//! never returned to the webview — only a boolean/ masked preview is exposed.

use std::env;

const KEYCHAIN_SERVICE: &str = "io.github.netkuku2.tidylocal";
const KEYCHAIN_ACCOUNT: &str = "cloud-api-key";
/// Headless override for MCP/CLI usage.
const ENV_VAR: &str = "TIDYLOCAL_CLOUD_API_KEY";

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .map_err(|error| format!("OS keychain is unavailable: {error}"))
}

pub fn store_cloud_api_key(key: &str) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("API key must not be empty".to_string());
    }
    if trimmed.len() > 4096 {
        return Err("API key is too long".to_string());
    }
    entry()?
        .set_password(trimmed)
        .map_err(|error| format!("Could not store API key in the OS keychain: {error}"))
}

pub fn load_cloud_api_key() -> Result<Option<String>, String> {
    let entry = entry()?;
    match entry.get_password() {
        Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
        Ok(_) => Ok(None),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(format!(
            "Could not read API key from the OS keychain: {error}"
        )),
    }
}

pub fn delete_cloud_api_key() -> Result<(), String> {
    let entry = entry()?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!(
            "Could not remove API key from the OS keychain: {error}"
        )),
    }
}

/// Resolve the cloud API key for an outbound request. The environment
/// variable exists for headless MCP/CLI runs; the desktop app uses the keychain.
pub fn resolve_cloud_api_key() -> Result<Option<String>, String> {
    if let Ok(value) = env::var(ENV_VAR) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    load_cloud_api_key()
}

pub fn mask_key(key: &str) -> String {
    let characters: Vec<char> = key.chars().collect();
    if characters.len() <= 8 {
        return "••••••••".to_string();
    }
    let tail: String = characters[characters.len() - 4..].iter().collect();
    format!("••••••••{tail}")
}

/// Safe status for the frontend: never includes the raw key.
pub fn key_status() -> crate::models::CloudKeyStatus {
    match load_cloud_api_key() {
        Ok(Some(key)) => crate::models::CloudKeyStatus {
            has_cloud_api_key: true,
            cloud_api_key_masked: Some(mask_key(&key)),
        },
        _ => crate::models::CloudKeyStatus {
            has_cloud_api_key: false,
            cloud_api_key_masked: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_keys_without_exposing_them() {
        assert_eq!(mask_key("sk-secret-1234abcd"), "••••••••abcd");
        assert_eq!(mask_key("short"), "••••••••");
        assert!(!mask_key("sk-secret-1234abcd").contains("secret"));
    }
}
