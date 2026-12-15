//! Tiered analysis: deterministic rules → local Ollama → optional cloud API.

use std::time::Duration;

use serde_json::{json, Value};

use crate::{
    commands::ollama::generate,
    models::{AnalysisOptions, AnalysisRule, FileMeta, Suggestion},
    rules, util,
};

#[tauri::command]
pub async fn analyze_files(
    files: Vec<FileMeta>,
    options: AnalysisOptions,
) -> Result<Vec<Suggestion>, String> {
    match options.mode.as_str() {
        "ollama" => analyze_ollama(&files, &options).await,
        "cloud" => analyze_cloud(&files, &options).await,
        _ => Ok(rules::analyze(&files, &options.custom_rules)),
    }
}

fn build_prompt(files: &[FileMeta], custom_rules: &[AnalysisRule]) -> String {
    let mut prompt = String::from(
        "You are TidyLocal, a privacy-first file organizer. Suggest a clean file name and a destination folder for each file.\n\
         Destination folders must be short relative paths like Documents/Invoices or Pictures/Screenshots.\n\
         Prefer date-prefixed names in YYYY-MM-DD form when a date is available.\n\
         Return ONLY a JSON array; each object MUST contain: id, suggested_name, target_folder, confidence (0-100), reason (one short sentence).\n\
         Use the exact id provided. Do not include markdown.\n\nCUSTOM USER RULES (highest priority):\n",
    );

    let enabled: Vec<&AnalysisRule> = custom_rules.iter().filter(|rule| rule.enabled).collect();
    if enabled.is_empty() {
        prompt.push_str("- none\n");
    } else {
        for rule in enabled {
            prompt.push_str(&format!(
                "- '{}': if name matches '{}', use destination '{}'\n",
                rule.name, rule.match_pattern, rule.destination
            ));
        }
    }

    prompt.push_str("\nFILES:\n");
    for file in files {
        let preview: String = file
            .content_preview
            .clone()
            .unwrap_or_default()
            .chars()
            .take(700)
            .collect();
        let escaped = serde_json::to_string(&preview).unwrap_or_else(|_| "\"\"".to_string());
        prompt.push_str(&format!(
            "{{\"id\":\"{}\",\"name\":\"{}\",\"extension\":\"{}\",\"modified\":\"{}\",\"content\":{}}}\n",
            file.id, file.name, file.extension, file.modified_at, escaped
        ));
    }
    prompt
}

fn unwrap_json(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with("```") {
        trimmed
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim()
    } else {
        trimmed
    }
}

/// Accepts a bare array or `{ "suggestions": [...] }` and merges into the
/// deterministic baseline, so a malformed model reply never loses suggestions.
fn parse_suggestions(raw: &str, baseline: &[Suggestion]) -> Vec<Suggestion> {
    let value: Value = match serde_json::from_str(unwrap_json(raw)) {
        Ok(value) => value,
        Err(_) => return baseline.to_vec(),
    };

    let items = match &value {
        Value::Array(items) => Some(items),
        Value::Object(_) => value
            .get("suggestions")
            .and_then(|item| item.as_array())
            .or_else(|| value.get("files").and_then(|item| item.as_array())),
        _ => None,
    };
    let items = match items {
        Some(items) => items,
        None => return baseline.to_vec(),
    };

    let mut result = baseline.to_vec();
    for item in items {
        let id = item.get("id").and_then(|value| value.as_str()).unwrap_or("");
        let index = match result.iter().position(|suggestion| suggestion.id == id) {
            Some(index) => index,
            None => continue,
        };

        if let Some(name) = item
            .get("suggested_name")
            .or_else(|| item.get("suggestedName"))
            .and_then(|value| value.as_str())
        {
            if !name.trim().is_empty() {
                result[index].suggested_name = util::safe_filename(name.trim());
            }
        }
        if let Some(folder) = item
            .get("target_folder")
            .or_else(|| item.get("targetFolder"))
            .and_then(|value| value.as_str())
        {
            if !folder.trim().is_empty() {
                result[index].target_folder = folder.trim().to_string();
            }
        }
        if let Some(confidence) = item.get("confidence").and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()))
        }) {
            result[index].confidence = confidence.min(100) as u8;
        }
        if let Some(reason) = item.get("reason").and_then(|value| value.as_str()) {
            result[index].reason = reason.chars().take(180).collect();
        }
    }

    result
}

async fn analyze_ollama(
    files: &[FileMeta],
    options: &AnalysisOptions,
) -> Result<Vec<Suggestion>, String> {
    let mut result = rules::analyze(files, &options.custom_rules);

    let text_files: Vec<FileMeta> = files
        .iter()
        .filter(|file| file.thumbnail_base64.is_none())
        .cloned()
        .collect();
    if !text_files.is_empty() {
        let prompt = build_prompt(&text_files, &options.custom_rules);
        match generate(
            &options.ollama_endpoint,
            &options.model,
            &prompt,
            Vec::new(),
        )
        .await
        {
            Ok(raw) => {
                let parsed = parse_suggestions(
                    &raw,
                    &rules::analyze(&text_files, &options.custom_rules),
                );
                for suggestion in parsed {
                    if let Some(slot) = result.iter_mut().find(|item| item.id == suggestion.id) {
                        *slot = suggestion;
                    }
                }
            }
            Err(error) => log::warn!("Ollama text analysis failed, using rules: {error}"),
        }
    }

    // Vision models get one request per image with an actual thumbnail.
    for file in files.iter().filter(|file| file.thumbnail_base64.is_some()) {
        let single = vec![file.clone()];
        let prompt = format!(
            "Inspect this image together with its file name. Return ONLY a JSON array with one object containing \
             id \"{}\", suggested_name, target_folder, confidence (0-100) and reason. \
             File name: {}\n",
            file.id, file.name
        );
        match generate(
            &options.ollama_endpoint,
            &options.model,
            &prompt,
            vec![file.thumbnail_base64.clone().unwrap_or_default()],
        )
        .await
        {
            Ok(raw) => {
                let parsed = parse_suggestions(
                    &raw,
                    &rules::analyze(&single, &options.custom_rules),
                );
                for suggestion in parsed {
                    if let Some(slot) = result.iter_mut().find(|item| item.id == suggestion.id) {
                        *slot = suggestion;
                    }
                }
            }
            Err(error) => log::warn!("Ollama vision analysis failed, using rules: {error}"),
        }
    }

    Ok(result)
}

async fn analyze_cloud(
    files: &[FileMeta],
    options: &AnalysisOptions,
) -> Result<Vec<Suggestion>, String> {
    if options.cloud_api_key.trim().is_empty() {
        return Err("Cloud API key is empty".to_string());
    }

    let endpoint = options.cloud_endpoint.trim();
    let url = if endpoint.ends_with("/chat/completions") {
        endpoint.to_string()
    } else {
        format!("{}/chat/completions", endpoint.trim_end_matches('/'))
    };

    let prompt = build_prompt(files, &options.custom_rules);
    let body = json!({
        "model": options.cloud_model,
        "messages": [
            {
                "role": "system",
                "content": "You are TidyLocal. Return only valid JSON, no markdown."
            },
            { "role": "user", "content": prompt }
        ],
        "response_format": { "type": "json_object" }
    });

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| format!("Could not build HTTP client: {error}"))?;

    let response = client
        .post(url)
        .header("Authorization", format!("Bearer {}", options.cloud_api_key))
        .json(&body)
        .send()
        .await
        .map_err(|error| format!("Cloud request failed: {error}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Cloud API returned HTTP {}: {}",
            response.status(),
            response.text().await.unwrap_or_default()
        ));
    }

    let payload: Value = response
        .json()
        .await
        .map_err(|error| format!("Could not parse cloud response: {error}"))?;
    let content = payload
        .get("choices")
        .and_then(|value| value.get(0))
        .and_then(|value| value.get("message"))
        .and_then(|value| value.get("content"))
        .and_then(|value| value.as_str())
        .unwrap_or("");

    let baseline = rules::analyze(files, &options.custom_rules);
    Ok(parse_suggestions(content, &baseline))
}
