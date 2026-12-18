use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::TidyError;
use crate::models::{SearchResponse, SearchResultItem};

use super::embed::{cosine_similarity, decode_embedding};
use super::schema::open_at;
use super::text::preview_text;

/// Candidate pool fetched from FTS5 before rank fusion.
pub(crate) const KEYWORD_CANDIDATES: usize = 60;

/// Candidate pool kept from semantic similarity before rank fusion.
pub(crate) const SEMANTIC_CANDIDATES: usize = 30;

/// Minimum cosine similarity for a semantic-only hit to be shown.
pub(crate) const MIN_SEMANTIC_SIMILARITY: f32 = 0.20;

/// Reciprocal Rank Fusion constant (Cormack et al. recommend 60).
pub(crate) const RRF_K: f64 = 60.0;

#[derive(Debug)]
pub(crate) struct KeywordHit {
    id: i64,
    name: String,
    path: String,
    category: String,
    extension: String,
    size: i64,
    modified_at: String,
    extracted_text: String,
    snippet: String,
    bm25: f64,
}

pub(crate) type IndexedRow = (String, String, String, String, i64, String, String, String);

pub(crate) fn escape_like(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub(crate) fn root_like_pattern(root: &Path) -> String {
    let raw = root
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string();
    let separator = std::path::MAIN_SEPARATOR;
    format!("{}%", escape_like(&format!("{raw}{separator}")))
}

/// Reciprocal Rank Fusion: each list contributes `1 / (k + rank)` (1-based).
/// Documents ranked highly by both keyword and semantic lists float to the top.
pub(crate) fn reciprocal_rank_fusion(
    keyword_ids: &[i64],
    semantic_ids: &[i64],
    k: f64,
) -> Vec<(i64, f64)> {
    let mut scores: HashMap<i64, f64> = HashMap::new();
    for (index, id) in keyword_ids.iter().enumerate() {
        *scores.entry(*id).or_insert(0.0) += 1.0 / (k + (index + 1) as f64);
    }
    for (index, id) in semantic_ids.iter().enumerate() {
        *scores.entry(*id).or_insert(0.0) += 1.0 / (k + (index + 1) as f64);
    }
    let mut fused: Vec<(i64, f64)> = scores.into_iter().collect();
    fused.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    fused
}

/// Turns arbitrary user text into a safe FTS5 MATCH expression. Only
/// alphanumeric runs are kept, each as a quoted prefix token joined with OR,
/// so no FTS5 operator, column filter or syntax error can be injected.
pub(crate) fn build_fts_query(query: &str) -> String {
    let mut seen = HashSet::new();
    let mut terms = Vec::new();
    for token in query.split(|character: char| !character.is_alphanumeric()) {
        if token.is_empty() {
            continue;
        }
        let key = token.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        // Quoting keeps FTS5 keywords (OR/AND/NOT/NEAR) as plain prefix tokens
        // and prevents any operator or column-filter syntax from leaking in.
        terms.push(format!("\"{token}\"*"));
        if terms.len() >= 12 {
            break;
        }
    }
    terms.join(" OR ")
}

pub(crate) fn normalize_filter(filter: &str) -> &'static str {
    match filter.trim().to_ascii_lowercase().as_str() {
        "pdf" => "pdf",
        "document" | "docs" => "document",
        "sheet" | "sheets" => "sheet",
        "image" | "images" | "photo" | "photos" => "image",
        _ => "all",
    }
}

pub(crate) fn keyword_search(
    connection: &Connection,
    fts_query: &str,
    filter: &str,
    limit: usize,
) -> Result<Vec<KeywordHit>, TidyError> {
    let mut statement = connection
        .prepare(
            "SELECT files_fts.rowid, files_fts.name, files_fts.path, files_fts.category,
                    i.extension, i.size, i.modified_at, i.extracted_text,
                    bm25(files_fts, 8.0, 2.0, 1.0, 1.0) AS rank,
                    snippet(files_fts, -1, '[[', ']]', ' … ', 24) AS snippet
             FROM files_fts
             JOIN indexed_files i ON i.id = files_fts.rowid
             WHERE files_fts MATCH ?1 AND (?2 = 'all' OR files_fts.category = ?2)
             ORDER BY rank ASC
             LIMIT ?3",
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not prepare keyword search: {error}"),
            )
        })?;

    let rows = statement
        .query_map(params![fts_query, filter, limit as i64], |row| {
            Ok(KeywordHit {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                category: row.get(3)?,
                extension: row.get(4)?,
                size: row.get(5)?,
                modified_at: row.get(6)?,
                extracted_text: row.get(7)?,
                bm25: row.get(8)?,
                snippet: row.get(9)?,
            })
        })
        .map_err(|error| {
            TidyError::other("index", format!("Could not run keyword search: {error}"))
        })?;

    let mut hits = Vec::new();
    for row in rows {
        hits.push(row.map_err(|error| {
            TidyError::other("index", format!("Could not read keyword result: {error}"))
        })?);
    }
    Ok(hits)
}

/// Best-passage semantic search over chunk-level embeddings: each file scores
/// by its most similar chunk, so a query matching one paragraph outranks a
/// file whose overall text is only vaguely similar.
pub(crate) fn chunk_semantic_search(
    connection: &Connection,
    query_vector: &[f32],
    filter: &str,
    embedding_model: Option<&str>,
    limit: usize,
) -> Result<Vec<(i64, f32)>, TidyError> {
    if query_vector.is_empty() {
        return Ok(Vec::new());
    }
    // ANN (sqlite-vec) above the brute-force threshold; brute-force below it
    // or whenever the extension is missing or a KNN query fails. Semantic
    // search never depends on ANN being available.
    let chunk_count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM indexed_chunks WHERE embedding_blob IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not count chunk embeddings: {error}"),
            )
        })?;
    if super::vec::should_use_ann(chunk_count.max(0) as usize)
        && super::vec::vec_available(connection)
    {
        match super::vec::ann_chunk_search(connection, query_vector, filter, embedding_model, limit)
        {
            Ok(hits) => return Ok(hits),
            Err(error) => {
                tracing::warn!("ANN search failed, using brute force: {error}");
            }
        }
    }
    let mut statement = connection
        .prepare(
            "SELECT f.id, c.embedding_blob FROM indexed_chunks c
             JOIN indexed_files f ON f.id = c.file_id
             WHERE c.embedding_blob IS NOT NULL
               AND (?1 = 'all' OR f.category = ?1)
               AND (?2 IS NULL OR c.embedding_model = ?2)",
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not prepare chunk semantic search: {error}"),
            )
        })?;
    let rows = statement
        .query_map(params![filter, embedding_model], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not run chunk semantic search: {error}"),
            )
        })?;

    let mut best: HashMap<i64, f32> = HashMap::new();
    for row in rows {
        let (file_id, blob) = row.map_err(|error| {
            TidyError::other("index", format!("Could not read chunk embedding: {error}"))
        })?;
        let vector = decode_embedding(&blob);
        let similarity = cosine_similarity(query_vector, &vector);
        if similarity < MIN_SEMANTIC_SIMILARITY {
            continue;
        }
        let slot = best.entry(file_id).or_insert(similarity);
        if similarity > *slot {
            *slot = similarity;
        }
    }
    let mut scored: Vec<(i64, f32)> = best.into_iter().collect();
    scored.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    scored.truncate(limit);
    Ok(scored)
}

/// File-level semantic search restricted to files that have *no* chunk
/// embedding for the query model — the offline fallback for freshly indexed
/// or partially embedded files. Keeps the single-embedding path alive.
pub(crate) fn file_semantic_search_fallback(
    connection: &Connection,
    query_vector: &[f32],
    filter: &str,
    embedding_model: Option<&str>,
    limit: usize,
) -> Result<Vec<(i64, f32)>, TidyError> {
    if query_vector.is_empty() {
        return Ok(Vec::new());
    }
    let mut statement = connection
        .prepare(
            "SELECT id, embedding_blob FROM indexed_files f
             WHERE embedding_blob IS NOT NULL
               AND NOT EXISTS (
                 SELECT 1 FROM indexed_chunks c
                 WHERE c.file_id = f.id
                   AND c.embedding_blob IS NOT NULL
                   AND (?2 IS NULL OR c.embedding_model = ?2)
               )
               AND (?1 = 'all' OR category = ?1)
               AND (?2 IS NULL OR embedding_model = ?2)",
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not prepare semantic fallback: {error}"),
            )
        })?;
    let rows = statement
        .query_map(params![filter, embedding_model], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|error| {
            TidyError::other("index", format!("Could not run semantic fallback: {error}"))
        })?;

    let mut scored: Vec<(i64, f32)> = Vec::new();
    for row in rows {
        let (id, blob) = row.map_err(|error| {
            TidyError::other("index", format!("Could not read embedding: {error}"))
        })?;
        let vector = decode_embedding(&blob);
        let similarity = cosine_similarity(query_vector, &vector);
        if similarity >= MIN_SEMANTIC_SIMILARITY {
            scored.push((id, similarity));
        }
    }
    scored.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    scored.truncate(limit);
    Ok(scored)
}

/// Merges chunk-derived and file-fallback semantic candidates (ids cannot
/// overlap by construction, but fusion is defensive) and keeps the top hits.
pub(crate) fn merge_semantic_hits(
    chunk_hits: Vec<(i64, f32)>,
    fallback_hits: Vec<(i64, f32)>,
) -> Vec<(i64, f32)> {
    let mut merged: HashMap<i64, f32> = chunk_hits.into_iter().collect();
    for (id, score) in fallback_hits {
        let slot = merged.entry(id).or_insert(score);
        if score > *slot {
            *slot = score;
        }
    }
    let mut scored: Vec<(i64, f32)> = merged.into_iter().collect();
    scored.sort_by(|left, right| {
        right
            .1
            .partial_cmp(&left.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.0.cmp(&right.0))
    });
    scored
}

pub(crate) fn load_indexed_row(
    connection: &Connection,
    id: i64,
) -> Result<Option<IndexedRow>, TidyError> {
    connection
        .query_row(
            "SELECT name, path, category, extension, size, modified_at, extracted_text
             FROM indexed_files WHERE id = ?1",
            params![id],
            |row| {
                let text: String = row.get(6)?;
                let snippet = preview_text(&text, 180);
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    text,
                    snippet,
                ))
            },
        )
        .optional()
        .map_err(|error| TidyError::other("index", format!("Could not load indexed file: {error}")))
}

/// Runs hybrid search against an already-open SQLite database. `query_embedding`
/// is `None` when Ollama is offline or no embedding model is configured; the
/// keyword list then drives the results alone.
#[allow(clippy::too_many_arguments)]
pub(crate) fn search_at(
    db_path: &Path,
    query: &str,
    filter: &str,
    limit: usize,
    query_embedding: Option<&[f32]>,
    embedding_model: Option<&str>,
    semantic_notice: Option<String>,
) -> Result<SearchResponse, TidyError> {
    let started = Instant::now();
    let connection = open_at(db_path)?;
    let trimmed = query.trim();
    let limit = limit.clamp(1, 100);
    let filter = normalize_filter(filter);
    let total_indexed: i64 = connection
        .query_row("SELECT COUNT(*) FROM indexed_files", [], |row| row.get(0))
        .map_err(|error| {
            TidyError::other("index", format!("Could not count indexed files: {error}"))
        })?;

    if trimmed.is_empty() {
        return Ok(SearchResponse {
            query: String::new(),
            results: Vec::new(),
            total_indexed: total_indexed.max(0) as usize,
            keyword_matches: 0,
            semantic_matches: 0,
            semantic_available: query_embedding.is_some(),
            reranked: false,
            embedding_model: embedding_model.map(str::to_string),
            took_ms: started.elapsed().as_millis() as u64,
            notice: None,
        });
    }

    let fts_query = build_fts_query(trimmed);
    let keyword_hits = if fts_query.is_empty() {
        Vec::new()
    } else {
        keyword_search(&connection, &fts_query, filter, KEYWORD_CANDIDATES)?
    };
    let semantic_hits = match query_embedding {
        Some(vector) => {
            // Chunk-level first (best passage per file), file-level fallback
            // for files whose chunks are not embedded yet.
            let chunk_hits = chunk_semantic_search(
                &connection,
                vector,
                filter,
                embedding_model,
                SEMANTIC_CANDIDATES,
            )?;
            let fallback_hits = file_semantic_search_fallback(
                &connection,
                vector,
                filter,
                embedding_model,
                SEMANTIC_CANDIDATES,
            )?;
            merge_semantic_hits(chunk_hits, fallback_hits)
        }
        None => Vec::new(),
    };

    let keyword_ids: Vec<i64> = keyword_hits.iter().map(|hit| hit.id).collect();
    let semantic_ids: Vec<i64> = semantic_hits.iter().map(|(id, _)| *id).collect();
    let fused = reciprocal_rank_fusion(&keyword_ids, &semantic_ids, RRF_K);

    let keyword_matches = keyword_ids.len();
    let semantic_matches = semantic_ids.len();
    let mut keyword_map: HashMap<i64, KeywordHit> =
        keyword_hits.into_iter().map(|hit| (hit.id, hit)).collect();
    let semantic_map: HashMap<i64, f32> = semantic_hits.into_iter().collect();

    let mut results = Vec::new();
    for (id, score) in fused.into_iter().take(limit) {
        let has_keyword = keyword_map.contains_key(&id);
        let semantic_score = semantic_map.get(&id).copied();
        let keyword_score = keyword_map.get(&id).map(|hit| -hit.bm25);

        let (name, path, category, extension, size, modified_at, extracted_text, snippet) =
            if let Some(hit) = keyword_map.remove(&id) {
                (
                    hit.name,
                    hit.path,
                    hit.category,
                    hit.extension,
                    hit.size,
                    hit.modified_at,
                    hit.extracted_text,
                    hit.snippet,
                )
            } else {
                match load_indexed_row(&connection, id)? {
                    Some(row) => row,
                    None => continue,
                }
            };

        let matched_by = match (has_keyword, semantic_score.is_some()) {
            (true, true) => "hybrid",
            (true, false) => "keyword",
            _ => "semantic",
        };
        let trimmed_snippet = snippet.trim();
        let snippet_text = if trimmed_snippet.is_empty() {
            preview_text(&extracted_text, 180)
        } else {
            trimmed_snippet.to_string()
        };

        results.push(SearchResultItem {
            id,
            path,
            name,
            category,
            extension,
            size: size.max(0) as u64,
            modified_at,
            snippet: snippet_text,
            text_preview: preview_text(&extracted_text, 420),
            score,
            keyword_score,
            semantic_score,
            matched_by: matched_by.to_string(),
            from_ocr: false,
        });
    }

    Ok(SearchResponse {
        query: trimmed.to_string(),
        results,
        total_indexed: total_indexed.max(0) as usize,
        keyword_matches,
        semantic_matches,
        semantic_available: query_embedding.is_some(),
        reranked: false,
        embedding_model: embedding_model.map(str::to_string),
        took_ms: started.elapsed().as_millis() as u64,
        notice: semantic_notice,
    })
}

/// Whether an exact path is present in the local index. Used before opening a
/// file from search results so the UI can never launch arbitrary paths.
pub(crate) fn is_indexed(db_path: &Path, path: &str) -> Result<bool, TidyError> {
    let connection = open_at(db_path)?;
    let exists: i64 = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM indexed_files WHERE path = ?1)",
            params![path],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not check the search index: {error}"),
            )
        })?;
    Ok(exists != 0)
}
