//! Index-side OCR backfill.
//!
//! Only indexed files whose extracted text is empty and whose extension is a
//! scanned-image container are considered. A small per-run budget keeps local
//! vision inference bounded; later indexing runs continue where this one
//! stopped. A transcription updates `indexed_files`, `files_fts` and the chunk
//! table together, and clears the embedding so the next embedding pass picks
//! up the new text.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};

use crate::error::TidyError;

use super::chunk::split_into_chunks;
use super::schema::open_at;
use super::search::root_like_pattern;

/// Maximum number of pages transcribed per indexing run.
pub(crate) const MAX_OCR_PER_RUN: usize = 20;

pub(crate) struct OcrCandidate {
    pub id: i64,
    pub path: String,
    pub extension: String,
}

/// Files under `root` that have no extractable text at all. This intentionally
/// includes files indexed before OCR was enabled, so turning the feature on
/// does not require a re-scan from scratch.
pub(crate) fn load_ocr_candidates(
    connection: &Connection,
    root: &Path,
    limit: usize,
) -> Result<Vec<OcrCandidate>, TidyError> {
    let pattern = root_like_pattern(root);
    let mut statement = connection
        .prepare(
            "SELECT id, path, extension FROM indexed_files
             WHERE path LIKE ?1 ESCAPE '\\' AND TRIM(extracted_text) = ''
             ORDER BY path LIMIT ?2",
        )
        .map_err(|error| {
            TidyError::other("index", format!("Could not prepare OCR candidate query: {error}"))
        })?;
    let rows = statement
        .query_map(params![pattern, limit as i64], |row| {
            Ok(OcrCandidate {
                id: row.get(0)?,
                path: row.get(1)?,
                extension: row.get(2)?,
            })
        })
        .map_err(|error| {
            TidyError::other("index", format!("Could not query OCR candidates: {error}"))
        })?;
    let mut candidates = Vec::new();
    for row in rows {
        let candidate =
            row.map_err(|error| TidyError::other("index", format!("Could not read OCR row: {error}")))?;
        if crate::ocr::ocr_supported(&candidate.extension)
            && super::walk::is_regular_file(Path::new(&candidate.path))
        {
            candidates.push(candidate);
        }
    }
    Ok(candidates)
}

/// Remaining queue size after one bounded pass. Saturating subtraction keeps
/// the UI at zero when a file was transcribed by another path in the meantime.
pub(crate) fn remaining_after(candidate_count: usize, processed: usize) -> usize {
    candidate_count.saturating_sub(processed)
}

/// Row ids whose text came from local OCR. Used to render the subtle OCR badge
/// on search results without guessing from file extension.
pub(crate) fn ocr_file_ids(db_path: &Path) -> Result<HashSet<i64>, TidyError> {
    let connection = open_at(db_path)?;
    let mut statement = connection
        .prepare("SELECT file_id FROM ocr_files")
        .map_err(|error| TidyError::other("index", format!("Could not read OCR markers: {error}")))?;
    let rows = statement
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(|error| TidyError::other("index", format!("Could not query OCR markers: {error}")))?;
    let mut ids = HashSet::new();
    for row in rows {
        let id = row.map_err(|error| {
            TidyError::other("index", format!("Could not read OCR marker: {error}"))
        })?;
        ids.insert(id);
    }
    Ok(ids)
}

/// Number of OCR-eligible files still waiting under `root`. The bound matches
/// the indexer's file cap so a pathological folder cannot exhaust memory.
pub(crate) fn count_remaining_ocr(db_path: &Path, root: &Path) -> Result<usize, TidyError> {
    let normalized = super::walk::normalize_index_root(root);
    let connection = open_at(db_path)?;
    let candidates = load_ocr_candidates(&connection, &normalized, super::walk::MAX_INDEX_FILES)?;
    Ok(candidates.len())
}

/// Stores a transcription in every derived index structure in one transaction.
pub(crate) fn store_ocr_text(db_path: &Path, id: i64, text: &str) -> Result<(), TidyError> {
    let mut connection = open_at(db_path)?;
    let transaction = connection.transaction().map_err(|error| {
        TidyError::other("index", format!("Could not start OCR write transaction: {error}"))
    })?;
    transaction
        .execute(
            "UPDATE indexed_files SET extracted_text = ?1, embedding_blob = NULL,
             embedding_model = NULL WHERE id = ?2",
            params![text, id],
        )
        .map_err(|error| TidyError::other("index", format!("Could not store OCR text: {error}")))?;
    transaction
        .execute("DELETE FROM files_fts WHERE rowid = ?1", params![id])
        .map_err(|error| TidyError::other("index", format!("Could not clear OCR search row: {error}")))?;
    transaction
        .execute(
            "INSERT INTO files_fts (rowid, name, path, category, extracted_text)
             SELECT id, name, path, category, ?2 FROM indexed_files WHERE id = ?1",
            params![id, text],
        )
        .map_err(|error| TidyError::other("index", format!("Could not index OCR text: {error}")))?;
    super::vec::delete_vec_rows_for_file(&transaction, id)?;
    transaction
        .execute("DELETE FROM indexed_chunks WHERE file_id = ?1", params![id])
        .map_err(|error| TidyError::other("index", format!("Could not clear OCR chunks: {error}")))?;
    for (index, chunk) in split_into_chunks(text).into_iter().enumerate() {
        transaction
            .execute(
                "INSERT INTO indexed_chunks (file_id, chunk_index, text) VALUES (?1, ?2, ?3)",
                params![id, index as i64, chunk],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not store OCR chunk: {error}"))
            })?;
    }
    transaction
        .execute(
            "INSERT INTO ocr_files (file_id, processed_at) VALUES (?1, ?2)
             ON CONFLICT(file_id) DO UPDATE SET processed_at = excluded.processed_at",
            params![id, chrono::Utc::now().to_rfc3339()],
        )
        .map_err(|error| {
            TidyError::other("index", format!("Could not mark OCR source: {error}"))
        })?;
    transaction.commit().map_err(|error| {
        TidyError::other("index", format!("Could not commit OCR text: {error}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indexer::{index_directory_sync, open_at, search_at};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("tidylocal-ocr-index-{label}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn ocr_text_updates_index_fts_and_chunks_together() {
        let root = temp_path("root");
        let db = temp_path("db");
        fs::create_dir_all(&root).unwrap();
        image::DynamicImage::new_rgb8(64, 64).save(root.join("scan.png")).unwrap();
        fs::write(root.join("readme.txt"), b"keyword only").unwrap();
        index_directory_sync(&db, &root, false).unwrap();

        let connection = open_at(&db).unwrap();
        // `index_directory` normalises the root before storing paths; the
        // test helper calls the sync core directly, so mirror that here.
        let normalized = super::super::walk::normalize_index_root(&root);
        let candidates = load_ocr_candidates(&connection, &normalized, MAX_OCR_PER_RUN).unwrap();
        assert_eq!(candidates.len(), 1, "only the image needs OCR");
        assert_eq!(candidates[0].extension, "png");
        drop(connection);

        store_ocr_text(&db, candidates[0].id, "ACME Invoice 1042").unwrap();
        let connection = open_at(&db).unwrap();
        let text: String = connection
            .query_row("SELECT extracted_text FROM indexed_files WHERE id = ?1", params![candidates[0].id], |row| row.get(0))
            .unwrap();
        assert_eq!(text, "ACME Invoice 1042");
        let chunks: i64 = connection
            .query_row("SELECT COUNT(*) FROM indexed_chunks WHERE file_id = ?1", params![candidates[0].id], |row| row.get(0))
            .unwrap();
        assert_eq!(chunks, 1);
        let candidates_after =
            load_ocr_candidates(&connection, &normalized, MAX_OCR_PER_RUN).unwrap();
        assert!(candidates_after.is_empty(), "transcribed files leave the queue");
        assert!(
            ocr_file_ids(&db).unwrap().contains(&candidates[0].id),
            "OCR provenance must be stored for the result badge"
        );
        assert_eq!(remaining_after(25, 20), 5);
        assert_eq!(remaining_after(3, 20), 0);
        drop(connection);

        let response = search_at(&db, "ACME", "all", 10, None, None, None).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].name, "scan.png");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db);
        let _ = fs::remove_file(format!("{}-wal", db.display()));
        let _ = fs::remove_file(format!("{}-shm", db.display()));
    }

    /// Manual end-to-end check: indexes real scanned files, runs OCR backfill
    /// against a local vision model and searches for a known phrase.
    /// Requires `TIDYLOCAL_OCR_MODEL`, `TIDYLOCAL_OCR_FILES` (`;`-separated)
    /// and `TIDYLOCAL_OCR_EXPECT`.
    #[test]
    #[ignore = "needs a local vision model and real files"]
    fn real_files_become_searchable_after_ocr_backfill() {
        let model = std::env::var("TIDYLOCAL_OCR_MODEL").expect("set TIDYLOCAL_OCR_MODEL");
        let endpoint = std::env::var("TIDYLOCAL_OCR_ENDPOINT")
            .unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
        let phrase = std::env::var("TIDYLOCAL_OCR_EXPECT").expect("set TIDYLOCAL_OCR_EXPECT");
        let files = std::env::var("TIDYLOCAL_OCR_FILES").expect("set TIDYLOCAL_OCR_FILES");
        let root = temp_path("real-root");
        let db = temp_path("real-db");
        fs::create_dir_all(&root).unwrap();
        let mut count = 0usize;
        for (index, file) in files
            .split(';')
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .enumerate()
        {
            let source = std::path::Path::new(file);
            let extension = source
                .extension()
                .and_then(|value| value.to_str())
                .expect("real files need an extension");
            assert!(
                crate::ocr::ocr_supported(extension),
                "{file} is not an OCR container"
            );
            fs::copy(source, root.join(format!("scan-{index}.{extension}"))).unwrap();
            count += 1;
        }
        assert!(count > 0, "no real files were copied");

        let report = tauri::async_runtime::block_on(super::super::index_directory_with_ocr(
            &db,
            &root,
            false,
            None,
            Some((endpoint, model)),
            None,
        ))
        .unwrap();
        println!("Index report: {report:?}");
        assert_eq!(report.indexed, count);
        assert_eq!(report.ocr_processed, count);
        assert!(report.ocr_error.is_none());

        let response = search_at(&db, &phrase, "all", 10, None, None, None).unwrap();
        println!("Search {phrase:?}: {:?}", response.results);
        assert!(!response.results.is_empty(), "OCR text was not searchable");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db);
        let _ = fs::remove_file(format!("{}-wal", db.display()));
        let _ = fs::remove_file(format!("{}-shm", db.display()));
    }

    #[test]
    fn ocr_backfill_never_fails_indexing_when_vision_is_offline() {
        let root = temp_path("offline-root");
        let db = temp_path("offline-db");
        fs::create_dir_all(&root).unwrap();
        image::DynamicImage::new_rgb8(64, 64)
            .save(root.join("scan.png"))
            .unwrap();
        fs::write(root.join("notes.txt"), b"plain text stays searchable").unwrap();

        let report = tauri::async_runtime::block_on(super::super::index_directory_with_ocr(
            &db,
            &root,
            false,
            None,
            Some(("http://127.0.0.1:9".to_string(), "moondream".to_string())),
            None,
        ))
        .unwrap();
        assert_eq!(report.indexed, 2);
        assert_eq!(report.ocr_processed, 0);
        assert!(report.ocr_error.is_some(), "offline OCR must be reported");

        let response = search_at(&db, "searchable", "all", 10, None, None, None).unwrap();
        assert_eq!(response.results.len(), 1, "keyword index must survive OCR failure");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db);
        let _ = fs::remove_file(format!("{}-wal", db.display()));
        let _ = fs::remove_file(format!("{}-shm", db.display()));
    }
}
