use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering},
    Mutex,
};
use std::time::{Instant, SystemTime};

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension};

use crate::error::TidyError;
use crate::extract::{extract_text_with_limit, index_category_for_extension};
use crate::models::IndexReport;

use super::chunk::split_into_chunks;
use super::embed::{
    embed_text, encode_embedding, friendly_embedding_error, load_missing_chunk_embeddings,
    load_missing_embeddings, store_chunk_embedding, store_embedding, PendingEmbedding,
    MAX_EMBED_PER_RUN,
};
use super::ocr::{
    count_remaining_ocr, load_ocr_candidates, remaining_after, store_ocr_text, MAX_OCR_PER_RUN,
};
use super::prune::{count_indexed_under, prune_missing};
use super::schema::open_at;
use super::text::{embedding_input, file_sha256, INDEX_TEXT_LIMIT};
use super::walk::{collect_paths, normalize_index_root, IndexingGuard, MAX_INDEX_FILES};

/// Files up to this size are content-hashed with SHA-256 for change
/// detection; larger files use a metadata fingerprint instead of reading
/// gigabytes of data that is never parsed for text anyway.
pub(crate) const MAX_CONTENT_HASH_BYTES: u64 = 50 * 1024 * 1024;

/// Change detector stored in `sha256`. Files up to 50 MB are hashed with
/// streaming SHA-256; larger files (never parsed for content) use a metadata
/// fingerprint so indexing never reads gigabytes of video/archives.
pub(crate) fn file_fingerprint(path: &Path, metadata: &fs::Metadata) -> Option<String> {
    let size = metadata.len();
    if size <= MAX_CONTENT_HASH_BYTES {
        return file_sha256(path);
    }
    let stamp = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|duration| format!("{}.{}", duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or_else(|| "0".to_string());
    Some(format!("meta:{size}:{stamp}"))
}

pub(crate) struct NewFile {
    path: String,
    name: String,
    category: &'static str,
    extension: String,
    size: i64,
    modified_at: String,
    fingerprint: String,
    text: String,
}

pub(crate) struct ChangedFile {
    id: i64,
    path: String,
    name: String,
    category: &'static str,
    extension: String,
    size: i64,
    modified_at: String,
    fingerprint: String,
    text: String,
}

pub(crate) struct RefreshedFile {
    id: i64,
    name: String,
    category: &'static str,
    extension: String,
    size: i64,
    modified_at: String,
}

#[cfg(test)]
pub(crate) fn index_directory_sync(
    db_path: &Path,
    root: &Path,
    recursive: bool,
) -> Result<(IndexReport, Vec<PendingEmbedding>), TidyError> {
    let _guard = IndexingGuard::acquire(db_path)?;
    index_directory_sync_inner(db_path, root, recursive, None)
}

/// A file discovered by the parallel stat pass — everything needed for the
/// serial classify step except the fingerprint.
struct ScannedEntry {
    path_string: String,
    name: String,
    extension: String,
    category: &'static str,
    modified_at: String,
    size: i64,
}

/// A stat-pass survivor that needs fingerprinting: either brand new or
/// metadata-changed. Files whose mtime + size still match the index never
/// reach this struct, so re-indexing untouched trees stays cheap.
struct FingerprintCandidate {
    entry: ScannedEntry,
    existing_id: Option<i64>,
    stored_fingerprint: Option<String>,
}

enum PreparedFile {
    Refresh(RefreshedFile),
    Changed(ChangedFile),
    New(NewFile),
}

/// Replaces the chunk rows of one indexed file. Called inside the write
/// transaction for new and changed files; metadata-only refreshes keep their
/// existing chunks. Chunk rows start without an embedding and are filled by
/// the embedding phase until the per-run budget runs out.
fn write_chunks(
    transaction: &rusqlite::Transaction<'_>,
    file_id: i64,
    text: &str,
) -> Result<(), TidyError> {
    super::vec::delete_vec_rows_for_file(transaction, file_id)?;
    transaction
        .execute(
            "DELETE FROM indexed_chunks WHERE file_id = ?1",
            params![file_id],
        )
        .map_err(|error| {
            TidyError::other("index", format!("Could not clear old chunks: {error}"))
        })?;
    for (index, chunk) in split_into_chunks(text).into_iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO indexed_chunks (file_id, chunk_index, text) VALUES (?1, ?2, ?3)",
                params![file_id, index as i64, chunk],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not store index chunks: {error}"))
            })?;
    }
    Ok(())
}

/// Runs `worker` over every item on a small pool of blocking threads. Workers
/// pull the next index from a shared cursor as they finish, so slow files
/// never stall fast ones and no queue can grow unbounded. Results arrive in
/// completion order — the write phase is order-independent. Bounded worker
/// count caps concurrent disk I/O; the shared cancel flag (plus the scan
/// cancellation flag) stops the whole pool early.
fn run_parallel<T, R>(items: Vec<T>, worker: impl Fn(&T) -> Option<R> + Sync) -> Vec<R>
where
    T: Sync,
    R: Send,
{
    let next = AtomicUsize::new(0);
    let cancelled = AtomicBool::new(false);
    let results: Mutex<Vec<R>> = Mutex::new(Vec::with_capacity(items.len()));
    let worker_count = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(2)
        .clamp(1, 8);
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                if cancelled.load(AtomicOrdering::Relaxed) {
                    return;
                }
                let index = next.fetch_add(1, AtomicOrdering::Relaxed);
                if index >= items.len() {
                    return;
                }
                if let Some(value) = worker(&items[index]) {
                    let mut guard = match results.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard.push(value);
                }
            });
        }
    });
    match results.into_inner() {
        Ok(values) => values,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub(crate) fn index_directory_sync_inner(
    db_path: &Path,
    root: &Path,
    recursive: bool,
    progress: Option<&(dyn Fn(usize, usize) + Send + Sync)>,
) -> Result<(IndexReport, Vec<PendingEmbedding>), TidyError> {
    let normalized_root = normalize_index_root(root);
    if !normalized_root.is_dir() {
        return Err(TidyError::other(
            "index",
            format!("Not a directory: {}", root.display()),
        ));
    }
    let root = normalized_root.as_path();
    let root_display = root.to_string_lossy().into_owned();
    let paths = collect_paths(root, recursive, MAX_INDEX_FILES);
    let mut connection = open_at(db_path)?;

    let total = paths.len();
    let cancelled = AtomicBool::new(false);
    let stat_done = AtomicUsize::new(0);

    // Phase 1 (parallel stat pass): metadata, names and timestamps only — no
    // hashing, no extraction. Unchanged files are detected by mtime + size and
    // never reach the expensive passes at all.
    let scanned: Vec<ScannedEntry> = run_parallel(paths, |path: &PathBuf| {
        if cancelled.load(AtomicOrdering::Relaxed) || crate::commands::scan::is_cancelled() {
            cancelled.store(true, AtomicOrdering::Relaxed);
            return None;
        }
        // Never follow or index symlinks — only regular files inside the tree.
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_file() => metadata,
            _ => return None,
        };
        let path_string = path.to_string_lossy().into_owned();
        let name = match path.file_name().and_then(|value| value.to_str()) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => return None,
        };
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_lowercase();
        let category = index_category_for_extension(&extension);
        let modified_at = metadata
            .modified()
            .ok()
            .map(|time| DateTime::<Utc>::from(time).to_rfc3339())
            .unwrap_or_else(|| Utc::now().to_rfc3339());
        let size = metadata.len() as i64;

        if let Some(progress) = progress {
            let done = stat_done.fetch_add(1, AtomicOrdering::Relaxed) + 1;
            progress(done, total);
        }
        Some(ScannedEntry {
            path_string,
            name,
            extension,
            category,
            modified_at,
            size,
        })
    });

    // Phase 2 (serial classify pass): one indexed-row lookup per scanned file.
    // DB reads stay on one connection; only cheap comparisons happen here.
    let mut candidates: Vec<FingerprintCandidate> = Vec::new();
    let mut unchanged = 0usize;
    for entry in scanned {
        let existing: Option<(i64, String, i64, String)> = connection
            .query_row(
                "SELECT id, modified_at, size, sha256 FROM indexed_files WHERE path = ?1",
                params![entry.path_string],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect index entry: {error}"))
            })?;

        match existing {
            Some((id, stored_modified, stored_size, stored_fingerprint)) => {
                // Fast path: unchanged mtime + size skip hashing entirely, so
                // re-indexing thousands of untouched files stays in milliseconds.
                if stored_modified == entry.modified_at && stored_size == entry.size {
                    unchanged += 1;
                    continue;
                }
                candidates.push(FingerprintCandidate {
                    entry,
                    existing_id: Some(id),
                    stored_fingerprint: Some(stored_fingerprint),
                });
            }
            None => candidates.push(FingerprintCandidate {
                entry,
                existing_id: None,
                stored_fingerprint: None,
            }),
        }
    }

    let mut refreshed_files: Vec<RefreshedFile> = Vec::new();
    let mut changed_files: Vec<ChangedFile> = Vec::new();
    let mut new_files: Vec<NewFile> = Vec::new();

    // Phase 3 (parallel fingerprint + extraction pass): only new and
    // metadata-changed files are hashed and parsed. A fingerprint that still
    // matches the stored one downgrades to a metadata refresh — no extraction.
    let extract_done = AtomicUsize::new(unchanged);
    let prepared: Vec<PreparedFile> =
        run_parallel(candidates, |candidate: &FingerprintCandidate| {
            if cancelled.load(AtomicOrdering::Relaxed) || crate::commands::scan::is_cancelled() {
                cancelled.store(true, AtomicOrdering::Relaxed);
                return None;
            }
            let path = Path::new(&candidate.entry.path_string);
            let metadata = fs::symlink_metadata(path).ok()?;
            let fingerprint = file_fingerprint(path, &metadata)?;
            let entry = &candidate.entry;

            let result = if let Some(id) = candidate.existing_id {
                if candidate
                    .stored_fingerprint
                    .as_deref()
                    .is_some_and(|stored| stored == fingerprint)
                {
                    PreparedFile::Refresh(RefreshedFile {
                        id,
                        name: entry.name.clone(),
                        category: entry.category,
                        extension: entry.extension.clone(),
                        size: entry.size,
                        modified_at: entry.modified_at.clone(),
                    })
                } else {
                    let text = extract_text_with_limit(path, &entry.extension, INDEX_TEXT_LIMIT)
                        .unwrap_or_default();
                    PreparedFile::Changed(ChangedFile {
                        id,
                        path: entry.path_string.clone(),
                        name: entry.name.clone(),
                        category: entry.category,
                        extension: entry.extension.clone(),
                        size: entry.size,
                        modified_at: entry.modified_at.clone(),
                        fingerprint,
                        text,
                    })
                }
            } else {
                let text = extract_text_with_limit(path, &entry.extension, INDEX_TEXT_LIMIT)
                    .unwrap_or_default();
                PreparedFile::New(NewFile {
                    path: entry.path_string.clone(),
                    name: entry.name.clone(),
                    category: entry.category,
                    extension: entry.extension.clone(),
                    size: entry.size,
                    modified_at: entry.modified_at.clone(),
                    fingerprint,
                    text,
                })
            };

            if let Some(progress) = progress {
                let done = extract_done.fetch_add(1, AtomicOrdering::Relaxed) + 1;
                progress(done, total);
            }
            Some(result)
        });

    for file in prepared {
        match file {
            PreparedFile::Refresh(file) => refreshed_files.push(file),
            PreparedFile::Changed(file) => changed_files.push(file),
            PreparedFile::New(file) => new_files.push(file),
        }
    }

    // Phase 2: apply everything in one short write transaction.
    let indexed = new_files.len();
    let updated = changed_files.len();
    let mut pending: Vec<PendingEmbedding> = Vec::with_capacity(indexed + updated);
    let transaction = connection.transaction().map_err(|error| {
        TidyError::other(
            "index",
            format!("Could not start index transaction: {error}"),
        )
    })?;

    for refresh in refreshed_files {
        transaction
            .execute(
                "UPDATE indexed_files SET modified_at = ?1, size = ?2, name = ?3, category = ?4, extension = ?5 WHERE id = ?6",
                params![
                    refresh.modified_at,
                    refresh.size,
                    refresh.name,
                    refresh.category,
                    refresh.extension,
                    refresh.id
                ],
            )
            .map_err(|error| TidyError::other("index", format!("Could not refresh index metadata: {error}")))?;
    }

    for file in changed_files {
        let indexed_at = Utc::now().to_rfc3339();
        transaction
            .execute(
                "UPDATE indexed_files
                 SET name = ?1, category = ?2, extension = ?3, size = ?4, modified_at = ?5,
                     sha256 = ?6, extracted_text = ?7, embedding_blob = NULL,
                     embedding_model = NULL, indexed_at = ?8
                 WHERE id = ?9",
                params![
                    file.name,
                    file.category,
                    file.extension,
                    file.size,
                    file.modified_at,
                    file.fingerprint,
                    file.text,
                    indexed_at,
                    file.id
                ],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not update indexed file: {error}"))
            })?;
        transaction
            .execute("DELETE FROM files_fts WHERE rowid = ?1", params![file.id])
            .map_err(|error| {
                TidyError::other("index", format!("Could not refresh search row: {error}"))
            })?;
        transaction
            .execute(
                "INSERT INTO files_fts (rowid, name, path, category, extracted_text)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![file.id, file.name, file.path, file.category, file.text],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not index file text: {error}"))
            })?;
        write_chunks(&transaction, file.id, &file.text)?;
        pending.push(PendingEmbedding {
            id: file.id,
            text: embedding_input(&file.name, &file.text),
        });
    }

    for file in new_files {
        let indexed_at = Utc::now().to_rfc3339();
        transaction
            .execute(
                "INSERT INTO indexed_files
                 (path, name, category, extension, size, modified_at, sha256, extracted_text, indexed_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    file.path,
                    file.name,
                    file.category,
                    file.extension,
                    file.size,
                    file.modified_at,
                    file.fingerprint,
                    file.text,
                    indexed_at
                ],
            )
            .map_err(|error| TidyError::other("index", format!("Could not insert indexed file: {error}")))?;
        let id = transaction.last_insert_rowid();
        write_chunks(&transaction, id, &file.text)?;
        transaction
            .execute(
                "INSERT INTO files_fts (rowid, name, path, category, extracted_text)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, file.name, file.path, file.category, file.text],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not index file text: {error}"))
            })?;
        pending.push(PendingEmbedding {
            id,
            text: embedding_input(&file.name, &file.text),
        });
    }

    let removed = prune_missing(&transaction, root)?;
    transaction.commit().map_err(|error| {
        TidyError::other("index", format!("Could not commit search index: {error}"))
    })?;

    let total_files = count_indexed_under(&connection, root)?;
    let total_indexed: i64 = connection
        .query_row("SELECT COUNT(*) FROM indexed_files", [], |row| row.get(0))
        .map_err(|error| {
            TidyError::other("index", format!("Could not count indexed files: {error}"))
        })?;

    Ok((
        IndexReport {
            root: root_display,
            indexed,
            updated,
            unchanged,
            removed,
            embedded: 0,
            chunk_embedded: 0,
            embedding_error: None,
            ocr_processed: 0,
            ocr_error: None,
            ocr_remaining: 0,
            total_files,
            total_indexed,
            took_ms: 0,
        },
        pending,
    ))
}

/// Incrementally indexes a folder, then optionally embeds new/changed files
/// and backfills indexed files that do not yet have an embedding for `model`
/// through Ollama. Embedding failures never fail the indexing run: they are
/// reported in `embedding_error` and keyword search still works.
///
/// `progress` receives (completed, total) per processed file when given.
pub(crate) async fn index_directory(
    db_path: &Path,
    root: &Path,
    recursive: bool,
    embed: Option<(String, String)>,
    progress: Option<Box<dyn Fn(usize, usize) + Send + Sync>>,
) -> Result<IndexReport, TidyError> {
    let started = Instant::now();
    let _guard = IndexingGuard::acquire(db_path)?;
    let normalized_root = normalize_index_root(root);
    let db_owned = db_path.to_path_buf();
    let root_for_sync = normalized_root.clone();
    // Hashing and extraction are blocking I/O: keep them off the async runtime.
    let (mut report, pending) = tauri::async_runtime::spawn_blocking(move || {
        index_directory_sync_inner(&db_owned, &root_for_sync, recursive, progress.as_deref())
    })
    .await
    .map_err(|error| TidyError::other("index", format!("Indexing task failed: {error}")))??;

    if let Some((endpoint, model)) = embed {
        let mut items = pending;
        let pending_ids: HashSet<i64> = items.iter().map(|item| item.id).collect();
        items.truncate(MAX_EMBED_PER_RUN);
        if items.len() < MAX_EMBED_PER_RUN {
            let remaining = MAX_EMBED_PER_RUN - items.len();
            let backfill = load_missing_embeddings(db_path, &normalized_root, &model)?;
            items.extend(
                backfill
                    .into_iter()
                    .filter(|item| !pending_ids.contains(&item.id))
                    .take(remaining),
            );
        }

        let mut embedded = 0usize;
        let mut error: Option<String> = None;
        for item in items {
            match embed_text(&endpoint, &model, &item.text).await {
                Ok(vector) => {
                    let blob = encode_embedding(&vector);
                    match store_embedding(db_path, item.id, &blob, &model) {
                        Ok(()) => embedded += 1,
                        Err(store_error) => {
                            error = Some(store_error.to_string());
                            break;
                        }
                    }
                }
                Err(embed_error) => {
                    error = Some(friendly_embedding_error(&embed_error));
                    break;
                }
            }
        }
        // Chunk-level embeddings: precise passage retrieval for the next
        // semantic search, subject to the same per-run budget. Brand-new
        // chunk rows have no embedding yet, so this covers this run's
        // output first and backfills older files afterwards.
        let mut chunk_embedded = 0usize;
        let chunk_budget = MAX_EMBED_PER_RUN.saturating_sub(embedded);
        if chunk_budget > 0 {
            match load_missing_chunk_embeddings(db_path, &normalized_root, &model, chunk_budget) {
                Ok(chunks) => {
                    for item in chunks {
                        match embed_text(&endpoint, &model, &item.text).await {
                            Ok(vector) => {
                                let blob = encode_embedding(&vector);
                                match store_chunk_embedding(db_path, item.chunk_id, &blob, &model) {
                                    Ok(()) => chunk_embedded += 1,
                                    Err(store_error) => {
                                        error = Some(store_error.to_string());
                                        break;
                                    }
                                }
                            }
                            Err(embed_error) => {
                                error = Some(friendly_embedding_error(&embed_error));
                                break;
                            }
                        }
                    }
                }
                Err(load_error) => error = Some(load_error.to_string()),
            }
        }
        report.embedded = embedded;
        report.chunk_embedded = chunk_embedded;
        report.embedding_error = error;
    }

    report.took_ms = started.elapsed().as_millis() as u64;
    tracing::info!(
        indexed = report.indexed,
        updated = report.updated,
        unchanged = report.unchanged,
        embedded = report.embedded,
        took_ms = report.took_ms,
        "Indexing run complete"
    );
    if let Some(error) = &report.embedding_error {
        tracing::warn!(error = %error, "Embedding backfill stopped early");
    }
    Ok(report)
}

/// Indexing with opt-in OCR backfill. After the normal incremental pass this
/// transcribes up to `MAX_OCR_PER_RUN` indexed images / raster PDFs whose text
/// is still empty, using the local Ollama vision model. OCR never fails the
/// indexing run: a missing model or offline server is reported in the result.
#[cfg(test)]
pub(crate) async fn index_directory_with_ocr(
    db_path: &Path,
    root: &Path,
    recursive: bool,
    embed: Option<(String, String)>,
    ocr: Option<(String, String)>,
    progress: Option<Box<dyn Fn(usize, usize) + Send + Sync>>,
) -> Result<IndexReport, TidyError> {
    index_directory_with_ocr_and_progress(db_path, root, recursive, embed, ocr, progress, None).await
}

/// Variant that also reports OCR progress (`0 / N` … `N / N`) and accepts a
/// cancellation check between pages. Already-stored transcriptions stay in
/// SQLite when the user presses Stop OCR.
pub(crate) async fn index_directory_with_ocr_and_progress(
    db_path: &Path,
    root: &Path,
    recursive: bool,
    embed: Option<(String, String)>,
    ocr: Option<(String, String)>,
    progress: Option<Box<dyn Fn(usize, usize) + Send + Sync>>,
    ocr_progress: Option<Box<dyn Fn(usize, usize) + Send + Sync>>,
) -> Result<IndexReport, TidyError> {
    let started = Instant::now();
    let mut report = index_directory(db_path, root, recursive, embed, progress).await?;
    let Some((endpoint, model)) = ocr else {
        return Ok(report);
    };
    if model.trim().is_empty() {
        return Ok(report);
    }

    let candidates = tauri::async_runtime::spawn_blocking({
        let db_path = db_path.to_path_buf();
        let root = normalize_index_root(root);
        move || {
            let connection = open_at(&db_path)?;
            load_ocr_candidates(&connection, &root, MAX_OCR_PER_RUN)
        }
    })
    .await
    .map_err(|error| TidyError::other("index", format!("OCR task failed: {error}")))??;

    let total = candidates.len();
    let emit_ocr_progress = |done: usize| {
        if let Some(callback) = &ocr_progress {
            callback(done, total);
        }
    };
    emit_ocr_progress(0);
    let mut processed = 0usize;
    let mut error: Option<String> = None;
    for candidate in candidates {
        if crate::commands::scan::is_cancelled() {
            break;
        }
        let id = candidate.id;
        let path = PathBuf::from(&candidate.path);
        let extension = candidate.extension.clone();
        let thumbnail = match tauri::async_runtime::spawn_blocking(move || {
            crate::ocr::thumbnail_for_ocr(&path, &extension, None)
        })
        .await
        {
            Ok(Some(value)) => value,
            Ok(None) => {
                emit_ocr_progress(processed);
                continue;
            }
            Err(join_error) => {
                error = Some(format!("OCR thumbnail task failed: {join_error}"));
                break;
            }
        };
        match crate::ocr::ocr_text(&endpoint, &model, &thumbnail).await {
            Ok(text) if !text.is_empty() => match store_ocr_text(db_path, id, &text) {
                Ok(()) => processed += 1,
                Err(store_error) => {
                    error = Some(store_error.to_string());
                    break;
                }
            },
            Ok(_) => {}
            Err(ocr_error) => {
                error = Some(ocr_error.to_string());
                break;
            }
        }
        emit_ocr_progress(processed);
    }
    emit_ocr_progress(processed);
    report.ocr_processed = processed;
    report.ocr_error = error;
    report.ocr_remaining = match count_remaining_ocr(db_path, root) {
        Ok(count) => count,
        Err(count_error) => {
            tracing::warn!(error = %count_error, "Could not count remaining OCR pages");
            remaining_after(total, processed)
        }
    };
    report.took_ms = started.elapsed().as_millis() as u64;
    Ok(report)
}
