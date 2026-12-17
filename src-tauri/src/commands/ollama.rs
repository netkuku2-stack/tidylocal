//! Ollama health check and generation helpers.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::TidyError;
use crate::models::OllamaSnapshot;

#[derive(Debug, Deserialize)]
struct TagsResponse {
    models: Option<Vec<TagModel>>,
}

#[derive(Debug, Deserialize)]
struct TagModel {
    name: String,
}

#[derive(Debug, Serialize)]
pub struct GenerateRequest<'a> {
    pub model: &'a str,
    pub prompt: &'a str,
    pub stream: bool,
    pub format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct GenerateResponse {
    response: String,
}

fn base_url(endpoint: &str) -> String {
    endpoint.trim().trim_end_matches('/').to_string()
}

fn valid_endpoint(endpoint: &str) -> bool {
    let trimmed = endpoint.trim();
    trimmed.starts_with("http://") || trimmed.starts_with("https://")
}

/// Pings `/api/tags` and returns the installed models with real latency.
#[tauri::command]
pub async fn check_ollama_status(endpoint: String) -> OllamaSnapshot {
    let started = Instant::now();
    if !valid_endpoint(&endpoint) {
        return OllamaSnapshot {
            connected: false,
            models: Vec::new(),
            latency_ms: None,
            error: Some("Ollama endpoint must be an http:// or https:// URL".to_string()),
        };
    }
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            return OllamaSnapshot {
                connected: false,
                models: Vec::new(),
                latency_ms: None,
                error: Some(format!("Could not build HTTP client: {error}")),
            }
        }
    };

    let url = format!("{}/api/tags", base_url(&endpoint));
    let response = match client.get(&url).send().await {
        Ok(response) => response,
        Err(error) => {
            return OllamaSnapshot {
                connected: false,
                models: Vec::new(),
                latency_ms: None,
                error: Some(format!("Ollama is unreachable: {error}")),
            }
        }
    };

    if !response.status().is_success() {
        return OllamaSnapshot {
            connected: false,
            models: Vec::new(),
            latency_ms: None,
            error: Some(format!("Ollama returned HTTP {}", response.status())),
        };
    }

    match response.json::<TagsResponse>().await {
        Ok(body) => OllamaSnapshot {
            connected: true,
            models: body
                .models
                .unwrap_or_default()
                .into_iter()
                .map(|model| model.name)
                .collect(),
            latency_ms: Some(started.elapsed().as_millis() as u64),
            error: None,
        },
        Err(error) => OllamaSnapshot {
            connected: false,
            models: Vec::new(),
            latency_ms: None,
            error: Some(format!("Unexpected /api/tags response: {error}")),
        },
    }
}

/// Calls Ollama's `/api/generate` in strict JSON mode.
pub async fn generate(
    endpoint: &str,
    model: &str,
    prompt: &str,
    images: Vec<String>,
) -> Result<String, TidyError> {
    if !valid_endpoint(endpoint) {
        return Err(TidyError::Ai(
            "Ollama endpoint must be an http:// or https:// URL".to_string(),
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|error| TidyError::Ai(format!("Could not build HTTP client: {error}")))?;

    let url = format!("{}/api/generate", base_url(endpoint));
    let response = client
        .post(url)
        .json(&GenerateRequest {
            model,
            prompt,
            stream: false,
            format: "json",
            images: if images.is_empty() {
                None
            } else {
                Some(images)
            },
        })
        .send()
        .await
        .map_err(|error| TidyError::Ai(format!("Ollama generation failed: {error}")))?;

    if !response.status().is_success() {
        return Err(TidyError::Ai(format!(
            "Ollama returned HTTP {}: {}",
            response.status(),
            response.text().await.unwrap_or_default()
        )));
    }

    let parsed = response
        .json::<GenerateResponse>()
        .await
        .map_err(|error| TidyError::Ai(format!("Could not parse Ollama response: {error}")))?;
    Ok(parsed.response)
}
