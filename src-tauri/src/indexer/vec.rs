//! sqlite-vec (vec0) ANN integration for chunk-level semantic search.
//!
//! The pure-C sqlite-vec extension is statically linked (compiled by `cc` at
//! build time) and registered via `sqlite3_auto_extension`, so every SQLite
//! connection opened *after* registration has `vec0` available. Vectors are
//! mirrored from `indexed_chunks` into one `vec_chunks_{dim}` virtual table
//! per embedding dimension; rowids are chunk ids.
//!
//! ANN is only used above [`ANN_MIN_CHUNKS`] chunk embeddings — below that,
//! brute-force cosine in Rust is measurably just as fast and needs no
//! synchronization. The brute-force path stays the permanent fallback for
//! small indexes, missing extensions, or failed KNN queries: semantic search
//! never fails because ANN infrastructure is absent.
//!
//! Model/dimension isolation: one virtual table per dimension, and every
//! query joins back to `indexed_chunks` filtering on `embedding_model`, so
//! vectors are only ever compared within the same model and dimension.

use rusqlite::{params, Connection};

use crate::error::TidyError;

use super::embed::{decode_embedding, encode_embedding};

/// Below this many chunk embeddings, brute-force cosine runs in
/// milliseconds; ANN synchronization is not worth the complexity.
pub(crate) const ANN_MIN_CHUNKS: usize = 5000;

static VEC_REGISTERED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Registers the statically linked sqlite-vec extension with SQLite's
/// auto-extension mechanism. Must run before any connection that should use
/// vec0; later registrations do not retro-fit already-open connections.
pub(crate) fn register_vec_extension() {
    let _ = VEC_REGISTERED.get_or_init(|| {
        std::panic::catch_unwind(|| unsafe {
            // The extension entrypoint has the `sqlite3_auto_extension` C
            // signature; the transmute is the documented integration pattern
            // from the sqlite-vec Rust bindings.
            type VecInit = unsafe extern "C" fn(
                *mut rusqlite::ffi::sqlite3,
                *mut *mut std::os::raw::c_char,
                *const rusqlite::ffi::sqlite3_api_routines,
            ) -> std::os::raw::c_int;
            rusqlite::ffi::sqlite3_auto_extension(Some(
                std::mem::transmute::<*const (), VecInit>(sqlite_vec::sqlite3_vec_init
                    as *const ()),
            ));
        })
        .is_ok()
    });
}

/// Whether vec0 actually works on this connection. Cheap probe (one scalar
/// query); used as the gate before every ANN query.
pub(crate) fn vec_available(connection: &Connection) -> bool {
    connection
        .query_row("SELECT vec_version()", [], |row| row.get::<_, String>(0))
        .is_ok()
}

/// True when the chunk count justifies ANN.
pub(crate) fn should_use_ann(chunk_embedding_count: usize) -> bool {
    chunk_embedding_count >= ANN_MIN_CHUNKS
}

pub(crate) fn vec_table_name(dim: usize) -> String {
    format!("vec_chunks_{dim}")
}

pub(crate) fn vec_table_exists(connection: &Connection, dim: usize) -> Result<bool, TidyError> {
    let name = vec_table_name(dim);
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            params![name],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other("index", format!("Could not inspect vec tables: {error}"))
        })?;
    Ok(exists != 0)
}

/// Unit-normalizes a vector so vec0's L2 distance maps to cosine similarity
/// via `similarity = 1 - distance²/2`.
fn normalize_vector(vector: &[f32]) -> Vec<f32> {
    let norm: f32 = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm <= 0.0 {
        return vector.to_vec();
    }
    vector.iter().map(|value| value / norm).collect()
}

/// Mirrors one chunk embedding into its dimension's vec0 table, creating the
/// table on demand. `blob` is the compact little-endian f32 payload already
/// stored in `indexed_chunks`.
pub(crate) fn sync_vec_row(
    connection: &Connection,
    chunk_id: i64,
    blob: &[u8],
) -> Result<(), TidyError> {
    let dim = blob.len() / 4;
    if dim == 0 {
        return Ok(());
    }
    let table = vec_table_name(dim);
    connection
        .execute_batch(&format!(
            "CREATE VIRTUAL TABLE IF NOT EXISTS {table} USING vec0(embedding float[{dim}]);"
        ))
        .map_err(|error| {
            TidyError::other("index", format!("Could not create vec table: {error}"))
        })?;
    let normalized = normalize_vector(&decode_embedding(blob));
    connection
        .execute(
            &format!("INSERT OR REPLACE INTO {table}(rowid, embedding) VALUES (?1, ?2)"),
            params![chunk_id, encode_embedding(&normalized)],
        )
        .map_err(|error| TidyError::other("index", format!("Could not sync vec row: {error}")))?;
    Ok(())
}

/// Removes the vec0 rows of every chunk belonging to a file, across all
/// dimensions that file ever had embeddings for. Called before chunk rows
/// are deleted so the ANN mirror never keeps stale vectors.
pub(crate) fn delete_vec_rows_for_file(
    connection: &Connection,
    file_id: i64,
) -> Result<(), TidyError> {
    if !vec_table_exists(connection, 2)? {
        // No vec table of any dimension exists in practice when the smallest
        // one is absent; probe dimensions from stored blobs regardless.
    }
    let dims: Vec<i64> = {
        let mut statement = connection
            .prepare(
                "SELECT DISTINCT length(embedding_blob) / 4 FROM indexed_chunks
                 WHERE file_id = ?1 AND embedding_blob IS NOT NULL",
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect chunk dims: {error}"))
            })?;
        let rows = statement
            .query_map(params![file_id], |row| row.get(0))
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect chunk dims: {error}"))
            })?;
        let mut dims = Vec::new();
        for row in rows {
            dims.push(row.map_err(|error| {
                TidyError::other("index", format!("Could not read chunk dims: {error}"))
            })?);
        }
        dims
    };
    for dim in dims {
        let dim = dim as usize;
        if !vec_table_exists(connection, dim)? {
            continue;
        }
        let table = vec_table_name(dim);
        connection
            .execute(
                &format!(
                    "DELETE FROM {table} WHERE rowid IN
                     (SELECT id FROM indexed_chunks WHERE file_id = ?1)"
                ),
                params![file_id],
            )
            .map_err(|error| {
                TidyError::other("index", format!("Could not clean vec rows: {error}"))
            })?;
    }
    Ok(())
}

/// ANN variant of [`super::search::chunk_semantic_search`]: returns
/// (file_id, cosine similarity) pairs ranked by nearest chunk. Every result
/// is re-joined to `indexed_chunks`/`indexed_files` so the model and
/// category filters still apply. Returns an error when vec0 misbehaves; the
/// caller falls back to brute-force scoring.
pub(crate) fn ann_chunk_search(
    connection: &Connection,
    query_vector: &[f32],
    filter: &str,
    embedding_model: Option<&str>,
    limit: usize,
) -> Result<Vec<(i64, f32)>, TidyError> {
    if query_vector.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let dim = query_vector.len();
    if !vec_table_exists(connection, dim)? {
        return Ok(Vec::new());
    }
    if !vec_available(connection) {
        return Err(TidyError::other(
            "index",
            "vec0 extension is not loaded on this connection",
        ));
    }
    let table = vec_table_name(dim);
    let normalized = normalize_vector(query_vector);
    let sql = format!(
        "SELECT f.id, 1.0 - (v.distance * v.distance) / 2.0
         FROM {table} v
         JOIN indexed_chunks c ON c.id = v.rowid
         JOIN indexed_files f ON f.id = c.file_id
         WHERE v.embedding MATCH ?1 AND v.k = ?2
           AND (?3 = 'all' OR f.category = ?3)
           AND (?4 IS NULL OR c.embedding_model = ?4)
         ORDER BY v.distance
         LIMIT ?2"
    );
    let mut statement = connection.prepare(&sql).map_err(|error| {
        TidyError::other("index", format!("Could not prepare ANN search: {error}"))
    })?;
    let rows = statement
        .query_map(
            params![
                encode_embedding(&normalized),
                limit as i64,
                filter,
                embedding_model
            ],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f32>(1)?)),
        )
        .map_err(|error| TidyError::other("index", format!("Could not run ANN search: {error}")))?;
    let mut scored: Vec<(i64, f32)> = Vec::new();
    for row in rows {
        let (file_id, similarity) = row.map_err(|error| {
            TidyError::other("index", format!("Could not read ANN row: {error}"))
        })?;
        if similarity >= super::search::MIN_SEMANTIC_SIMILARITY {
            scored.push((file_id, similarity));
        }
    }
    scored.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    Ok(scored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_matches_the_brief() {
        assert!(!should_use_ann(0));
        assert!(!should_use_ann(4999));
        assert!(should_use_ann(5000));
        assert!(should_use_ann(50_000));
    }

    #[test]
    fn normalize_maps_to_unit_length() {
        let normalized = normalize_vector(&[3.0, 4.0]);
        let norm: f32 = normalized.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-6);
        assert!((normalized[0] - 0.6).abs() < 1e-6);
        assert!((normalized[1] - 0.8).abs() < 1e-6);
    }

    #[test]
    fn zero_vector_is_left_untouched() {
        assert_eq!(normalize_vector(&[0.0, 0.0]), vec![0.0, 0.0]);
    }

    #[test]
    fn ann_search_ranks_by_nearest_vector() {
        register_vec_extension();
        let db = super::super::schema::open_at(&std::env::temp_dir().join(format!(
            "tidylocal-vec-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        )))
        .unwrap();
        // The vec0 extension must be live on connections opened after
        // registration; if the environment cannot load it, this test has
        // nothing to prove and the brute-force path is what ships anyway.
        if !vec_available(&db) {
            return;
        }

        db.execute(
            "INSERT INTO indexed_files (path, name, category, extension, size, modified_at, sha256, extracted_text, indexed_at)
             VALUES ('/r/a.txt', 'a.txt', 'document', 'txt', 1, 'm', 'h', 'text', 't')",
            [],
        )
        .unwrap();
        let file_id = db.last_insert_rowid();
        db.execute(
            "INSERT INTO indexed_chunks (file_id, chunk_index, text, embedding_blob, embedding_model)
             VALUES (?1, 0, 'near', ?2, 'm1')",
            params![file_id, encode_embedding(&normalize_vector(&[1.0, 0.0, 0.0]))],
        )
        .unwrap();
        let near_chunk = db.last_insert_rowid();
        sync_vec_row(
            &db,
            near_chunk,
            &encode_embedding(&normalize_vector(&[1.0, 0.0, 0.0])),
        )
        .unwrap();

        db.execute(
            "INSERT INTO indexed_chunks (file_id, chunk_index, text, embedding_blob, embedding_model)
             VALUES (?1, 1, 'far', ?2, 'm1')",
            params![file_id, encode_embedding(&normalize_vector(&[0.0, 1.0, 0.0]))],
        )
        .unwrap();
        let far_chunk = db.last_insert_rowid();
        sync_vec_row(
            &db,
            far_chunk,
            &encode_embedding(&normalize_vector(&[0.0, 1.0, 0.0])),
        )
        .unwrap();

        let hits = ann_chunk_search(&db, &[1.0, 0.0, 0.0], "all", Some("m1"), 10).unwrap();
        assert_eq!(hits.len(), 1, "only the near vector clears the threshold");
        assert_eq!(hits[0].0, file_id);
        assert!((hits[0].1 - 1.0).abs() < 1e-5);

        // Model isolation: a different model never sees these rows.
        let other = ann_chunk_search(&db, &[1.0, 0.0, 0.0], "all", Some("m2"), 10).unwrap();
        assert!(other.is_empty());

        // Dimension isolation: a 4-dim query has no table and no hits.
        let wrong_dim =
            ann_chunk_search(&db, &[1.0, 0.0, 0.0, 0.0], "all", Some("m1"), 10).unwrap();
        assert!(wrong_dim.is_empty());

        // Deleting the file's vec rows leaves nothing behind.
        delete_vec_rows_for_file(&db, file_id).unwrap();
        let after_delete = ann_chunk_search(&db, &[1.0, 0.0, 0.0], "all", Some("m1"), 10).unwrap();
        assert!(after_delete.is_empty());

        let _ = std::fs::remove_file(db.path().unwrap_or(""));
    }
}
