use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime};

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension};

use crate::error::TidyError;
use crate::extract::{extract_text_with_limit, index_category_for_extension};
use crate::models::IndexReport;

use super::embed::{
    embed_text, encode_embedding, load_missing_embeddings, store_embedding, PendingEmbedding,
    MAX_EMBED_PER_RUN,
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
    index_directory_sync_inner(db_path, root, recursive)
}

pub(crate) fn index_directory_sync_inner(
    db_path: &Path,
    root: &Path,
    recursive: bool,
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

    // Phase 1 (reads + file I/O, no write transaction): decide what changed.
    // Hashing and extraction happen outside any write transaction so the
    // SQLite write lock is never held while reading files.
    let mut new_files: Vec<NewFile> = Vec::new();
    let mut changed_files: Vec<ChangedFile> = Vec::new();
    let mut refreshed_files: Vec<RefreshedFile> = Vec::new();
    let mut unchanged = 0usize;

    for file_path in &paths {
        // Never follow or index symlinks — only regular files inside the tree.
        let metadata = match fs::symlink_metadata(file_path) {
            Ok(metadata) if metadata.file_type().is_file() => metadata,
            _ => continue,
        };
        let path_string = file_path.to_string_lossy().into_owned();
        let name = match file_path.file_name().and_then(|value| value.to_str()) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => continue,
        };
        let extension = file_path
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

        let existing: Option<(i64, String, i64, String)> = connection
            .query_row(
                "SELECT id, modified_at, size, sha256 FROM indexed_files WHERE path = ?1",
                params![path_string],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect index entry: {error}"))
            })?;

        if let Some((id, stored_modified, stored_size, stored_fingerprint)) = existing {
            // Fast path: unchanged mtime + size skip hashing entirely, so
            // re-indexing thousands of untouched files stays in milliseconds.
            if stored_modified == modified_at && stored_size == size {
                unchanged += 1;
                continue;
            }
            let fingerprint = match file_fingerprint(file_path, &metadata) {
                Some(fingerprint) => fingerprint,
                None => continue,
            };
            if fingerprint == stored_fingerprint {
                refreshed_files.push(RefreshedFile {
                    id,
                    name,
                    category,
                    extension,
                    size,
                    modified_at,
                });
                unchanged += 1;
                continue;
            }
            let text = extract_text_with_limit(file_path, &extension, INDEX_TEXT_LIMIT)
                .unwrap_or_default();
            changed_files.push(ChangedFile {
                id,
                path: path_string,
                name,
                category,
                extension,
                size,
                modified_at,
                fingerprint,
                text,
            });
        } else {
            let fingerprint = match file_fingerprint(file_path, &metadata) {
                Some(fingerprint) => fingerprint,
                None => continue,
            };
            let text = extract_text_with_limit(file_path, &extension, INDEX_TEXT_LIMIT)
                .unwrap_or_default();
            new_files.push(NewFile {
                path: path_string,
                name,
                category,
                extension,
                size,
                modified_at,
                fingerprint,
                text,
            });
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
            embedding_error: None,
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
pub(crate) async fn index_directory(
    db_path: &Path,
    root: &Path,
    recursive: bool,
    embed: Option<(String, String)>,
) -> Result<IndexReport, TidyError> {
    let started = Instant::now();
    let _guard = IndexingGuard::acquire(db_path)?;
    let normalized_root = normalize_index_root(root);
    let db_owned = db_path.to_path_buf();
    let root_for_sync = normalized_root.clone();
    // Hashing and extraction are blocking I/O: keep them off the async runtime.
    let (mut report, pending) = tauri::async_runtime::spawn_blocking(move || {
        index_directory_sync_inner(&db_owned, &root_for_sync, recursive)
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
                    error = Some(embed_error.to_string());
                    break;
                }
            }
        }
        report.embedded = embedded;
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
