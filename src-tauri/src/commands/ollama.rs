//! Ollama health check and generation helpers.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::error::TidyError;
use crate::models::{ModelPullProgress, OllamaSnapshot};

#[derive(Debug, Deserialize)]
struct TagsResponse {
    models: Option<Vec<TagModel>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct TagModel {
    name: String,
    /// Ollama does not always return this, but newer builds and proxies may.
    #[serde(default)]
    capabilities: Vec<String>,
}

/// Capabilities inferred from an installed model tag (and optional metadata).
/// A multimodal model can satisfy more than one slot: `qwen2.5vl:3b` is both
/// vision and text, while `nomic-embed-text` is embedding only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModelCapabilities {
    pub embedding: bool,
    pub vision: bool,
    pub text: bool,
}

const EMBED_TOKENS: &[&str] = &[
    "embed",
    "nomic-embed",
    "bge",
    "mxbai",
    "snowflake-arctic",
    "minilm",
];
const VISION_TOKENS: &[&str] = &[
    "vl",
    "vision",
    "llava",
    "moondream",
    "minicpm",
    "gemma3",
];

fn matches_token(name: &str, tokens: &[&str]) -> bool {
    let lowered = name.to_ascii_lowercase();
    tokens.iter().any(|token| lowered.contains(token))
}

fn declared_capabilities(model: &TagModel) -> ModelCapabilities {
    let has = |needle: &str| {
        model
            .capabilities
            .iter()
            .any(|value| value.to_ascii_lowercase().contains(needle))
    };
    ModelCapabilities {
        embedding: has("embed"),
        vision: has("vision") || has("image"),
        text: has("text") || has("completion") || has("generate") || has("chat"),
    }
}

/// Pure classification helper, also used by unit tests.
pub fn classify_model(name: &str, declared: ModelCapabilities) -> ModelCapabilities {
    let embedding = declared.embedding || matches_token(name, EMBED_TOKENS);
    let vision = declared.vision || matches_token(name, VISION_TOKENS);
    // Pure embedding models must never be routed to chat generation. Anything
    // with vision, an explicit text capability or a non-embedding tag remains
    // a valid completion model.
    let embedding_only = embedding && !vision && !declared.text;
    let text = !embedding_only && (declared.text || !embedding || vision);
    ModelCapabilities {
        embedding,
        vision,
        text,
    }
}

/// Capability buckets for one `/api/tags` model list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelCatalog {
    pub models: Vec<String>,
    pub vision: Vec<String>,
    pub embedding: Vec<String>,
    pub text: Vec<String>,
}

pub fn classify_models(models: &[TagModel]) -> ModelCatalog {
    let mut catalog = ModelCatalog::default();
    for model in models {
        let capabilities = classify_model(&model.name, declared_capabilities(model));
        catalog.models.push(model.name.clone());
        if capabilities.vision {
            catalog.vision.push(model.name.clone());
        }
        if capabilities.embedding {
            catalog.embedding.push(model.name.clone());
        }
        if capabilities.text {
            catalog.text.push(model.name.clone());
        }
    }
    catalog
}

/// Picks a slot value: an explicit selection always wins, otherwise the first
/// installed compatible tag. Shared by the backend fallbacks and its tests.
#[cfg(test)]
pub fn select_model(preferred: &str, candidates: &[String]) -> Option<String> {
    let preferred = preferred.trim();
    if !preferred.is_empty() {
        return Some(preferred.to_string());
    }
    candidates
        .iter()
        .map(String::as_str)
        .find(|name| !name.trim().is_empty())
        .map(str::to_string)
}

/// Convenience wrapper for callers that only have plain tag names.
pub fn model_capabilities(name: &str) -> ModelCapabilities {
    classify_model(name, ModelCapabilities::default())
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
            vision_models: Vec::new(),
            embedding_models: Vec::new(),
            text_models: Vec::new(),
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
                vision_models: Vec::new(),
                embedding_models: Vec::new(),
                text_models: Vec::new(),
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
                vision_models: Vec::new(),
                embedding_models: Vec::new(),
                text_models: Vec::new(),
            }
        }
    };

    if !response.status().is_success() {
        return OllamaSnapshot {
            connected: false,
            models: Vec::new(),
            latency_ms: None,
            error: Some(format!("Ollama returned HTTP {}", response.status())),
            vision_models: Vec::new(),
            embedding_models: Vec::new(),
            text_models: Vec::new(),
        };
    }

    match response.json::<TagsResponse>().await {
        Ok(body) => {
            let catalog = classify_models(&body.models.unwrap_or_default());
            OllamaSnapshot {
                connected: true,
                models: catalog.models.clone(),
                latency_ms: Some(started.elapsed().as_millis() as u64),
                error: None,
                vision_models: catalog.vision,
                embedding_models: catalog.embedding,
                text_models: catalog.text,
            }
        }
        Err(error) => OllamaSnapshot {
            connected: false,
            models: Vec::new(),
            latency_ms: None,
            error: Some(format!("Unexpected /api/tags response: {error}")),
            vision_models: Vec::new(),
            embedding_models: Vec::new(),
            text_models: Vec::new(),
        },
    }
}

/// Pulls a model from the user's own Ollama endpoint. NDJSON progress lines
/// are emitted as `tidylocal://model-pull-progress`; the endpoint rule matches
/// every other Ollama call, so plaintext HTTP stays on loopback only.
#[tauri::command]
pub async fn install_ollama_model(
    app: AppHandle,
    endpoint: String,
    model: String,
) -> Result<String, String> {
    let model = model.trim().to_string();
    if model.is_empty() {
        return Err("Choose a model to install".to_string());
    }
    // Allow only plain model tags: no URL, path or shell metacharacters.
    if !model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
    {
        return Err("Invalid Ollama model name".to_string());
    }
    crate::commands::analyze::validate_http_endpoint(&endpoint, false)
        .map_err(|error| error.message())?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|error| format!("Could not build HTTP client: {error}"))?;
    let mut response = client
        .post(format!("{}/api/pull", base_url(&endpoint)))
        .json(&serde_json::json!({ "name": model, "stream": true }))
        .send()
        .await
        .map_err(|error| format!("Could not reach Ollama: {error}"))?;
    if !response.status().is_success() {
        // Keep the UI calm: never echo a raw body with endpoint internals.
        return Err(format!(
            "Ollama could not install {model} (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let mut last_status = String::new();
    let mut buffer: Vec<u8> = Vec::new();
    let mut handle_line = |line: &[u8]| -> Result<(), String> {
        if line.is_empty() {
            return Ok(());
        }
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
            return Ok(());
        };
        let status = value
            .get("status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !status.is_empty() {
            last_status = status.to_string();
        }
        let _ = app.emit(
            "tidylocal://model-pull-progress",
            ModelPullProgress {
                model: model.clone(),
                status: status.to_string(),
                completed: value.get("completed").and_then(serde_json::Value::as_u64),
                total: value.get("total").and_then(serde_json::Value::as_u64),
            },
        );
        if value.get("error").and_then(serde_json::Value::as_str).is_some() {
            return Err(format!("Ollama could not install {model}; see the Ollama log."));
        }
        Ok(())
    };
    loop {
        let chunk = match response.chunk().await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(error) => return Err(format!("Could not stream Ollama pull: {error}")),
        };
        buffer.extend_from_slice(&chunk);
        while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = buffer.drain(..=position).collect();
            handle_line(&line)?;
        }
    }
    handle_line(&buffer)?;
    Ok(if last_status.is_empty() {
        format!("{model} installed")
    } else {
        last_status
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(names: &[&str]) -> Vec<TagModel> {
        names
            .iter()
            .map(|name| TagModel {
                name: (*name).to_string(),
                capabilities: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn zero_installed_models_yield_empty_buckets() {
        let catalog = classify_models(&[]);
        assert!(catalog.models.is_empty());
        assert!(catalog.vision.is_empty());
        assert!(catalog.embedding.is_empty());
        assert!(catalog.text.is_empty());
        assert_eq!(select_model("", &catalog.text), None);
    }

    #[test]
    fn one_vision_model_is_also_a_text_model_but_not_an_embedding_model() {
        let capabilities = model_capabilities("qwen2.5vl:3b");
        assert!(capabilities.vision);
        assert!(capabilities.text);
        assert!(!capabilities.embedding);

        let catalog = classify_models(&tags(&["qwen2.5vl:3b"]));
        assert_eq!(catalog.vision, vec!["qwen2.5vl:3b"]);
        assert_eq!(catalog.text, vec!["qwen2.5vl:3b"]);
        assert!(catalog.embedding.is_empty());
        assert_eq!(
            select_model("", &catalog.vision),
            Some("qwen2.5vl:3b".to_string())
        );
        assert_eq!(
            select_model("chosen:latest", &catalog.vision),
            Some("chosen:latest".to_string())
        );
    }

    #[test]
    fn three_models_route_to_three_independent_slots() {
        let catalog = classify_models(&tags(&[
            "llama3.2",
            "qwen2.5vl:3b",
            "nomic-embed-text",
        ]));
        assert_eq!(catalog.text, vec!["llama3.2", "qwen2.5vl:3b"]);
        assert_eq!(catalog.vision, vec!["qwen2.5vl:3b"]);
        assert_eq!(catalog.embedding, vec!["nomic-embed-text"]);
        assert!(!model_capabilities("nomic-embed-text").text);
    }

    #[test]
    fn declared_capabilities_override_name_heuristics() {
        let model = TagModel {
            name: "internal-model".to_string(),
            capabilities: vec!["vision".to_string(), "embedding".to_string()],
        };
        let capabilities = declared_capabilities(&model);
        assert!(capabilities.vision);
        assert!(capabilities.embedding);
        assert!(!capabilities.text, "embedding-only models are not chat models");
    }
}
