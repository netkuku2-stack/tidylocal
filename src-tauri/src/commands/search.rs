//! Hybrid search IPC commands: local index building, keyword + semantic
//! search with graceful fallback, and safe opening of indexed files.

use std::{path::Path, path::PathBuf, time::Instant};

use tauri::{AppHandle, Emitter};
use tauri_plugin_opener::OpenerExt;

use crate::{
    commands::ollama::model_capabilities,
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
    let app_for_rerank = app.clone();

    let mut query_embedding: Option<Vec<f32>> = None;
    let mut model_used: Option<String> = None;
    let mut notice: Option<String> = None;

    if !trimmed.is_empty() {
        // Strict routing: a non-embedding model never reaches /api/embeddings.
        let usable_model = model.filter(|name| model_capabilities(name).embedding);
        match usable_model {
            Some(model_name) => {
                let endpoint = non_empty(ollama_endpoint)
                    .unwrap_or_else(|| DEFAULT_OLLAMA_ENDPOINT.to_string());
                match indexer::embed_text(&endpoint, &model_name, &trimmed).await {
                    Ok(vector) if !vector.is_empty() => {
                        query_embedding = Some(vector);
                        model_used = Some(model_name);
                    }
                    Ok(_) => notice = Some(indexer::SEMANTIC_NOTICE.to_string()),
                    // HTTP 501 and similar capability failures are mapped to
                    // one calm, actionable message — never raw Ollama text.
                    Err(_) => notice = Some(indexer::SEMANTIC_NOTICE.to_string()),
                }
            }
            None => notice = Some(indexer::SEMANTIC_NOTICE.to_string()),
        }
    }

    // FTS + similarity ranking are blocking database work: keep them off the
    // async runtime so watch events and other tasks keep flowing.
    let mut response = tauri::async_runtime::spawn_blocking(move || {
        let mut response = indexer::search_at(
            &db_path,
            &query,
            filter.as_deref().unwrap_or("all"),
            limit.unwrap_or(20),
            query_embedding.as_deref(),
            model_used.as_deref(),
            notice,
        )?;
        let ocr_ids = indexer::ocr_file_ids(&db_path).unwrap_or_default();
        for item in &mut response.results {
            item.from_ocr = ocr_ids.contains(&item.id);
        }
        Ok::<_, TidyError>(response)
    })
    .await
    .map_err(|error| TidyError::other("search", format!("Search task failed: {error}")))?
    .map_err(String::from)?;
    // Optional local-LLM rerank: reorder the fused top results with the
    // configured analysis (chat) model. Purely best-effort — an offline or
    // unparseable rerank keeps the rank-fusion ordering untouched.
    let rerank_settings = tauri::async_runtime::spawn_blocking(move || {
        crate::commands::settings::load_settings_inner(app_for_rerank)
            .ok()
            .filter(|settings| settings.analysis_mode != "cloud")
            .filter(|settings| {
                let model = settings.effective_model();
                !model.trim().is_empty() && model_capabilities(&model).text
            })
    })
    .await
    .unwrap_or(None);

    if let (Some(settings), true) = (rerank_settings, response.results.len() >= 2) {
        let endpoint = settings.ollama_endpoint.clone();
        let chat_model = settings.effective_model();
        let documents: Vec<String> = response
            .results
            .iter()
            .map(|item| format!("{} — {}", item.name, item.text_preview))
            .collect();
        let query_text = response.query.clone();
        if let Some(scores) =
            indexer::rerank_with_ollama(&endpoint, &chat_model, &query_text, &documents).await
        {
            let mut ordered: Vec<(usize, f64)> = scores.into_iter().enumerate().collect();
            ordered.sort_by(|left, right| {
                right
                    .1
                    .partial_cmp(&left.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let reranked_results: Vec<_> = ordered
                .into_iter()
                .filter_map(|(index, _)| response.results.get(index).cloned())
                .collect();
            if reranked_results.len() == response.results.len() {
                response.results = reranked_results;
                response.reranked = true;
            }
        }
    }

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
    ocr_enabled: Option<bool>,
    ocr_model: Option<String>,
) -> Result<IndexReport, String> {
    let root_path = PathBuf::from(root.trim());
    if !root_path.is_dir() {
        return Err(TidyError::other(
            "search",
            format!("Not a directory: {}", root_path.display()),
        )
        .into());
    }
    crate::commands::scan::reset_cancel();
    let db_path = crate::db::database_path(&app)?;
    let endpoint = non_empty(ollama_endpoint).unwrap_or_else(|| DEFAULT_OLLAMA_ENDPOINT.to_string());
    let embed = non_empty(embed_model)
        .filter(|model| model_capabilities(model).embedding)
        .map(|model| (endpoint.clone(), model));
    let ocr = non_empty(ocr_model)
        .filter(|_| ocr_enabled.unwrap_or(false))
        .map(|model| (endpoint, model));
    let progress_app = app.clone();
    let ocr_app = app.clone();
    Ok(indexer::index_directory_with_ocr_and_progress(
        &db_path,
        &root_path,
        recursive.unwrap_or(true),
        embed,
        ocr,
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
        Some(Box::new(move |completed: usize, total: usize| {
            let _ = ocr_app.emit(
                "tidylocal://ocr-progress",
                FileProgressEvent {
                    completed,
                    total,
                    stage: "ocr".to_string(),
                },
            );
        })),
    )
    .await?)
}

/// Counts scanned images / raster PDFs under `root` still waiting for OCR.
#[tauri::command(async)]
pub fn remaining_ocr_count(app: tauri::AppHandle, root: String) -> Result<usize, String> {
    let db_path = crate::db::database_path(&app)?;
    indexer::count_remaining_ocr(&db_path, Path::new(root.trim())).map_err(String::from)
}

/// Runs only the OCR backfill on an already-indexed folder. Cancellation is
/// checked between pages; completed transcriptions are already committed.
#[tauri::command(async)]
pub async fn run_remaining_ocr(
    app: AppHandle,
    root: String,
    ocr_model: String,
    ollama_endpoint: Option<String>,
) -> Result<IndexReport, String> {
    let root_path = PathBuf::from(root.trim());
    if !root_path.is_dir() {
        return Err(TidyError::other("search", "Not a directory").into());
    }
    crate::commands::scan::reset_cancel();
    let db_path = crate::db::database_path(&app)?;
    let endpoint =
        non_empty(ollama_endpoint).unwrap_or_else(|| DEFAULT_OLLAMA_ENDPOINT.to_string());
    let model = non_empty(Some(ocr_model));
    let ocr_app = app.clone();
    Ok(indexer::index_directory_with_ocr_and_progress(
        &db_path,
        &root_path,
        true,
        None,
        model.map(|name| (endpoint, name)),
        None,
        Some(Box::new(move |completed: usize, total: usize| {
            let _ = ocr_app.emit(
                "tidylocal://ocr-progress",
                FileProgressEvent {
                    completed,
                    total,
                    stage: "ocr".to_string(),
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
