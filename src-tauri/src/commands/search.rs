//! Hybrid search IPC commands: local index building, keyword + semantic
//! search with graceful fallback, and safe opening of indexed files.

use std::{path::Path, path::PathBuf, time::Instant};

use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::{
    error::TidyError,
    indexer,
    models::{FileProgressEvent, IndexReport, SearchResponse},
};

const DEFAULT_OLLAMA_ENDPOINT: &str = "http://127.0.0.1:11434";

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// Hybrid search across the local index. The query embedding is requested from
/// local Ollama when an embedding model is provided; any failure degrades to
/// FTS5 keyword results with an explanatory `notice` instead of an error.
#[tauri::command(async)]
pub async fn search_files(
    app: AppHandle,
    query: String,
    filter: Option<String>,
    limit: Option<usize>,
    embed_model: Option<String>,
    ollama_endpoint: Option<String>,
) -> Result<SearchResponse, String> {
    let started = Instant::now();
    let db_path = crate::db::database_path(&app)?;
    let trimmed = query.trim().to_string();
    let model = non_empty(embed_model);

    let mut query_embedding: Option<Vec<f32>> = None;
    let mut model_used: Option<String> = None;
    let mut notice: Option<String> = None;

    if !trimmed.is_empty() {
        match model {
            Some(model_name) => {
                let endpoint = non_empty(ollama_endpoint)
                    .unwrap_or_else(|| DEFAULT_OLLAMA_ENDPOINT.to_string());
                match indexer::embed_text(&endpoint, &model_name, &trimmed).await {
                    Ok(vector) if !vector.is_empty() => {
                        query_embedding = Some(vector);
                        model_used = Some(model_name);
                    }
                    Ok(_) => {
                        notice = Some(
                            "Ollama returned an empty embedding — showing keyword matches only."
                                .to_string(),
                        );
                    }
                    Err(error) => {
                        notice = Some(format!(
                            "Semantic search unavailable ({error}) — showing keyword matches only."
                        ));
                    }
                }
            }
            None => {
                notice = Some(
                    "No embedding model available — showing keyword matches only. Install \
                     nomic-embed-text in Ollama to enable semantic search."
                        .to_string(),
                );
            }
        }
    }

    // FTS + similarity ranking are blocking database work: keep them off the
    // async runtime so watch events and other tasks keep flowing.
    let mut response = tauri::async_runtime::spawn_blocking(move || {
        indexer::search_at(
            &db_path,
            &query,
            filter.as_deref().unwrap_or("all"),
            limit.unwrap_or(20),
            query_embedding.as_deref(),
            model_used.as_deref(),
            notice,
        )
    })
    .await
    .map_err(|error| TidyError::other("search", format!("Search task failed: {error}")))?
    .map_err(String::from)?;
    response.took_ms = started.elapsed().as_millis() as u64;
    Ok(response)
}

/// Incrementally index a folder (recursive by default), optionally generating
/// Ollama embeddings for new or changed files.
#[tauri::command(async)]
pub async fn index_folder(
    app: AppHandle,
    root: String,
    recursive: Option<bool>,
    embed_model: Option<String>,
    ollama_endpoint: Option<String>,
) -> Result<IndexReport, String> {
    let root_path = PathBuf::from(root.trim());
    if !root_path.is_dir() {
        return Err(TidyError::other(
            "search",
            format!("Not a directory: {}", root_path.display()),
        )
        .into());
    }
    let db_path = crate::db::database_path(&app)?;
    let embed = non_empty(embed_model).map(|model| {
        let endpoint =
            non_empty(ollama_endpoint).unwrap_or_else(|| DEFAULT_OLLAMA_ENDPOINT.to_string());
        (endpoint, model)
    });
    let progress_app = app.clone();
    Ok(indexer::index_directory(
        &db_path,
        &root_path,
        recursive.unwrap_or(true),
        embed,
        Some(Box::new(move |completed: usize, total: usize| {
            let _ = progress_app.emit(
                "tidylocal://index-progress",
                FileProgressEvent {
                    completed,
                    total,
                    stage: "index".to_string(),
                },
            );
        })),
    )
    .await?)
}

/// Opens an indexed file with the OS default application. The path must be an
/// exact entry in the local `indexed_files` table, so arbitrary paths can
/// never be launched from the UI.
#[tauri::command(async)]
pub fn open_indexed_file(app: AppHandle, path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(TidyError::other("search", "No file path provided").into());
    }
    let db_path = crate::db::database_path(&app)?;
    if !indexer::is_indexed(&db_path, trimmed)? {
        return Err(TidyError::other(
            "search",
            "Refusing to open a path that is not in the local search index",
        )
        .into());
    }
    let target = Path::new(trimmed);
    // Reject symlinks and non-regular files: the OS opener must never follow a
    // link that replaced an indexed file after indexing.
    if !indexer::is_regular_file(target) {
        return Err(TidyError::other(
            "search",
            format!("File no longer exists or is not a regular file: {trimmed}"),
        )
        .into());
    }
    app.opener()
        .open_path(trimmed.to_string(), None::<&str>)
        .map_err(|error| TidyError::other("search", format!("Could not open file: {error}")).into())
}
