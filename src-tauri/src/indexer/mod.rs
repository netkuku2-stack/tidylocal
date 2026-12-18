//! Incremental, local-first document indexer and hybrid search engine.
//!
//! Everything lives in the existing `tidylocal_history.db` SQLite file:
//! `indexed_files` holds metadata, extracted text (capped at 8 KB) and an
//! optional f32 embedding blob; `files_fts` is an FTS5 virtual table used for
//! BM25 keyword search. Semantic search embeds the query through local Ollama
//! (`/api/embeddings` with an `/api/embed` fallback) and ranks by cosine
//! similarity in Rust. When Ollama is unreachable, search degrades gracefully
//! to FTS5 keyword results only — it never fails and never leaves the machine.

#[cfg(test)]
mod bench;
mod chunk;
mod embed;
mod ocr;
mod prune;
mod run;
mod schema;
mod search;
mod text;
mod vec;
mod walk;

pub(crate) use chunk::ensure_chunk_schema;
pub(crate) use embed::*;
pub(crate) use ocr::*;
pub(crate) use run::*;
pub(crate) use schema::*;
pub(crate) use search::*;
pub(crate) use walk::*;

#[cfg(test)]
use rusqlite::params;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::fs::File;
#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::time::Duration;
#[cfg(test)]
pub(crate) use text::INDEX_TEXT_LIMIT;
pub(crate) use vec::register_vec_extension;

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_index_path(label: &str) -> PathBuf {
        let unique = format!(
            "tidylocal-index-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        std::env::temp_dir().join(unique)
    }

    #[test]
    fn indexes_files_extracts_text_and_skips_unchanged() {
        let root = temp_index_path("root");
        let db_path = temp_index_path("db");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("notes.txt"),
            b"Quarterly project notes about local search and embeddings",
        )
        .unwrap();
        fs::write(
            root.join("budget.csv"),
            b"item,amount\nserver hosting,420\n",
        )
        .unwrap();
        fs::write(root.join("image.bin"), [0u8, 1, 2, 3]).unwrap();

        // Make sure the three writes have distinct, observable timestamps.
        // (The indexer compares RFC 3339 strings produced from mtime.)

        let (first, pending) = index_directory_sync(&db_path, &root, false).unwrap();
        assert_eq!(first.indexed, 3, "all three files should be indexed");
        assert_eq!(first.updated, 0);
        assert_eq!(first.unchanged, 0);
        assert_eq!(first.total_files, 3);
        assert_eq!(first.total_indexed, 3);
        assert_eq!(pending.len(), 3);

        let connection = open_at(&db_path).unwrap();
        let notes_text: String = connection
            .query_row(
                "SELECT extracted_text FROM indexed_files WHERE name = 'notes.txt'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(notes_text.contains("embeddings"));
        let notes_category: String = connection
            .query_row(
                "SELECT category FROM indexed_files WHERE name = 'notes.txt'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(notes_category, "document");
        let sheet_category: String = connection
            .query_row(
                "SELECT category FROM indexed_files WHERE name = 'budget.csv'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(sheet_category, "sheet");

        let fts_count: i64 = connection
            .query_row("SELECT COUNT(*) FROM files_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(fts_count, 3, "FTS5 table mirrors indexed rows");
        drop(connection);

        // Second pass touches nothing: same mtime + size and no re-extraction.
        let (second, pending_again) = index_directory_sync(&db_path, &root, false).unwrap();
        assert_eq!(second.indexed, 0);
        assert_eq!(second.updated, 0);
        assert_eq!(second.unchanged, 3);
        assert!(pending_again.is_empty());

        // Rewriting one file bumps the mtime and changes its SHA-256.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(
            root.join("notes.txt"),
            b"Quarterly project notes about hybrid search and reciprocal rank fusion",
        )
        .unwrap();
        let (third, pending_third) = index_directory_sync(&db_path, &root, false).unwrap();
        assert_eq!(third.indexed, 0);
        assert_eq!(third.updated, 1);
        assert_eq!(third.unchanged, 2);
        assert_eq!(pending_third.len(), 1);

        // Deleting a file removes both its row and its FTS entry.
        fs::remove_file(root.join("image.bin")).unwrap();
        let (fourth, _) = index_directory_sync(&db_path, &root, false).unwrap();
        assert_eq!(fourth.removed, 1);
        assert_eq!(fourth.total_files, 2);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    #[test]
    fn fts5_keyword_search_ranks_snippets_and_filters() {
        let root = temp_index_path("fts-root");
        let db_path = temp_index_path("fts-db");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("invoice_2026.txt"),
            b"ACME invoice number 1042 for consulting services",
        )
        .unwrap();
        fs::write(
            root.join("receipt.txt"),
            b"Corner shop receipt for coffee and a sandwich invoice copy",
        )
        .unwrap();
        fs::write(root.join("readme.md"), b"Unrelated notes about gardening").unwrap();

        index_directory_sync(&db_path, &root, false).unwrap();

        let response = search_at(&db_path, "invoice", "all", 10, None, None, None).unwrap();
        assert!(response.total_indexed >= 3);
        assert!(!response.results.is_empty());
        assert_eq!(response.results[0].name, "invoice_2026.txt");
        assert_eq!(response.results[0].matched_by, "keyword");
        assert!(response.results[0].keyword_score.unwrap() > 0.0);
        assert!(
            response.results[0].snippet.contains("[[invoice]]")
                || response.results[0]
                    .snippet
                    .to_lowercase()
                    .contains("[[invoice"),
            "snippet should highlight the matched token: {}",
            response.results[0].snippet
        );
        assert!(response.results.iter().all(|hit| hit.name != "readme.md"));

        // Unknown words return nothing (no fake matches).
        let empty = search_at(&db_path, "zzzznotpresent", "all", 10, None, None, None).unwrap();
        assert!(empty.results.is_empty());

        // Category filters narrow the candidate set.
        for extension in ["pdf", "image", "sheet"] {
            let filtered = search_at(&db_path, "invoice", extension, 10, None, None, None).unwrap();
            assert!(
                filtered.results.iter().all(|hit| hit.category == extension),
                "filter {extension} leaked another category"
            );
        }

        // FTS operator characters in the raw query must never cause syntax errors.
        let weird = search_at(
            &db_path,
            "\"invoice\" OR (NEAR)",
            "all",
            10,
            None,
            None,
            None,
        )
        .unwrap();
        assert!(!weird.results.is_empty());
        assert!(weird.results[0].name.contains("invoice"));

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    #[test]
    fn embedding_roundtrip_and_cosine_similarity() {
        let vector = vec![0.25f32, -0.5, 0.75, 1.0];
        let bytes = encode_embedding(&vector);
        assert_eq!(bytes.len(), vector.len() * 4);
        assert_eq!(decode_embedding(&bytes), vector);
        // Trailing bytes that cannot form an f32 are ignored safely.
        let mut padded = bytes.clone();
        padded.extend_from_slice(&[1, 2]);
        assert_eq!(decode_embedding(&padded), vector);

        let parallel = cosine_similarity(&[1.0, 2.0, 3.0], &[2.0, 4.0, 6.0]);
        assert!(
            (parallel - 1.0).abs() < 1e-6,
            "parallel vectors ≈ 1, got {parallel}"
        );
        let opposite = cosine_similarity(&[1.0, 0.0], &[-1.0, 0.0]);
        assert!(
            (opposite + 1.0).abs() < 1e-6,
            "opposite vectors ≈ -1, got {opposite}"
        );
        let orthogonal = cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]);
        assert!(
            orthogonal.abs() < 1e-6,
            "orthogonal vectors = 0, got {orthogonal}"
        );
        assert_eq!(cosine_similarity(&[], &[]), 0.0);
        assert_eq!(cosine_similarity(&[1.0, 2.0], &[1.0]), 0.0);
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 1.0]), 0.0);
    }

    #[test]
    fn rrf_ranking_prefers_documents_found_by_both_lists() {
        // doc 1 is #1 in keyword and #1 in semantic; doc 2 leads keyword only;
        // doc 3 leads semantic only; doc 4 appears in both but lower.
        let fused = reciprocal_rank_fusion(&[1, 2, 4], &[1, 3, 4], 60.0);
        assert_eq!(fused[0].0, 1, "dual #1 must rank first");
        assert_eq!(
            fused[1].0, 4,
            "doc 4 appears in both lists, so it beats single-list #2 hits"
        );
        let score_for = |id: i64| fused.iter().find(|(hit, _)| *hit == id).unwrap().1;
        assert!((score_for(1) - (1.0 / 61.0 + 1.0 / 61.0)).abs() < 1e-12);
        assert!((score_for(2) - 1.0 / 62.0).abs() < 1e-12);
        assert!((score_for(3) - 1.0 / 62.0).abs() < 1e-12);
        assert!((score_for(4) - (1.0 / 63.0 + 1.0 / 63.0)).abs() < 1e-12);
        assert!(score_for(4) > score_for(2));
        // Ties are deterministic (lower id first).
        assert_eq!(fused[2].0, 2, "equal scores break ties by lower id first");
        assert_eq!(fused[3].0, 3);
        let tied = reciprocal_rank_fusion(&[2], &[3], 60.0);
        assert_eq!(tied[0].0, 2);
        assert_eq!(tied[1].0, 3);
    }

    #[test]
    fn semantic_ranking_uses_embedding_blobs_and_falls_back_to_keyword() {
        let root = temp_index_path("sem-root");
        let db_path = temp_index_path("sem-db");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("alpha.txt"), b"invoice payment finance").unwrap();
        fs::write(root.join("beta.txt"), b"garden flowers sunshine").unwrap();
        index_directory_sync(&db_path, &root, false).unwrap();

        // Attach synthetic embeddings: alpha ≈ query [1, 0], beta opposite.
        let connection = open_at(&db_path).unwrap();
        connection
            .execute(
                "UPDATE indexed_files SET embedding_blob = ?1, embedding_model = 'test-embed'
                 WHERE name = 'alpha.txt'",
                params![encode_embedding(&[1.0, 0.0])],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE indexed_files SET embedding_blob = ?1, embedding_model = 'test-embed'
                 WHERE name = 'beta.txt'",
                params![encode_embedding(&[-1.0, 0.0])],
            )
            .unwrap();
        drop(connection);

        // A query with no keyword overlap still finds alpha semantically.
        let semantic = search_at(
            &db_path,
            "settlement",
            "all",
            10,
            Some(&[1.0, 0.0]),
            Some("test-embed"),
            None,
        )
        .unwrap();
        assert!(semantic.semantic_available);
        assert_eq!(semantic.semantic_matches, 1);
        assert_eq!(semantic.results.len(), 1);
        assert_eq!(semantic.results[0].name, "alpha.txt");
        assert_eq!(semantic.results[0].matched_by, "semantic");
        let score = semantic.results[0].semantic_score.unwrap();
        assert!(score > 0.99, "cosine should be ~1, got {score}");

        // Without an embedding the same query degrades to keyword-only.
        let keywords_only = search_at(
            &db_path,
            "settlement",
            "all",
            10,
            None,
            None,
            Some("Ollama offline".to_string()),
        )
        .unwrap();
        assert!(!keywords_only.semantic_available);
        assert!(keywords_only.results.is_empty());
        assert_eq!(keywords_only.notice.as_deref(), Some("Ollama offline"));

        // With both signals the best doc is labelled hybrid.
        let hybrid = search_at(
            &db_path,
            "invoice",
            "all",
            10,
            Some(&[1.0, 0.0]),
            Some("test-embed"),
            None,
        )
        .unwrap();
        assert_eq!(hybrid.results[0].name, "alpha.txt");
        assert_eq!(hybrid.results[0].matched_by, "hybrid");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    #[test]
    fn indexes_xlsx_and_indexes_known_paths_only() {
        use std::io::Write;

        let root = temp_index_path("xlsx-root");
        let db_path = temp_index_path("xlsx-db");
        fs::create_dir_all(&root).unwrap();
        let xlsx_path = root.join("report.xlsx");
        {
            let file = File::create(&xlsx_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file(
                    "xl/sharedStrings.xml",
                    zip::write::FileOptions::<()>::default(),
                )
                .unwrap();
            writer
                .write_all(
                    b"<sst><si><t>Revenue Summary</t></si><si><t>Operating Margin</t></si></sst>",
                )
                .unwrap();
            writer.finish().unwrap();
        }

        let (report, _) = index_directory_sync(&db_path, &root, false).unwrap();
        assert_eq!(report.indexed, 1);
        let connection = open_at(&db_path).unwrap();
        let (text, category): (String, String) = connection
            .query_row(
                "SELECT extracted_text, category FROM indexed_files WHERE name = 'report.xlsx'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(
            text.contains("Revenue Summary"),
            "xlsx text was not indexed: {text}"
        );
        assert_eq!(category, "sheet");
        drop(connection);

        let response = search_at(&db_path, "revenue", "sheet", 10, None, None, None).unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].name, "report.xlsx");
        assert_eq!(response.results[0].category, "sheet");

        let canonical_root = normalize_index_root(&root);
        assert!(is_indexed(
            &db_path,
            &canonical_root.join("report.xlsx").to_string_lossy()
        )
        .unwrap());
        assert!(!is_indexed(&db_path, "/etc/passwd").unwrap());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    #[test]
    fn extracted_text_is_capped_at_eight_kilobytes() {
        let root = temp_index_path("cap-root");
        let db_path = temp_index_path("cap-db");
        fs::create_dir_all(&root).unwrap();
        let mut content = "word ".repeat(4000);
        content.push_str("TAIL_MARKER_SHOULD_BE_CUT");
        fs::write(root.join("long.txt"), content).unwrap();
        index_directory_sync(&db_path, &root, false).unwrap();

        let connection = open_at(&db_path).unwrap();
        let text: String = connection
            .query_row("SELECT extracted_text FROM indexed_files", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(
            text.len() <= INDEX_TEXT_LIMIT + 8,
            "text too large: {}",
            text.len()
        );
        assert!(!text.contains("TAIL_MARKER_SHOULD_BE_CUT"));
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    /// Minimal local HTTP server that speaks the Ollama embedding routes, so
    /// the real `embed_text` / `index_directory` HTTP path can be tested without
    /// a model installed. Vectors are deterministic: invoice/payment/acme →
    /// [1,0,0], garden → [0,1,0], anything else → [0,0,1].
    struct MockOllama {
        endpoint: String,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        requests: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl MockOllama {
        fn start() -> Self {
            use std::io::{Read, Write};
            use std::net::TcpListener;
            use std::sync::{
                atomic::{AtomicBool, Ordering as AtomicOrdering},
                Arc, Mutex,
            };

            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock Ollama");
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let thread_stop = Arc::clone(&stop);
            let thread_requests = Arc::clone(&requests);
            let handle = std::thread::spawn(move || {
                while !thread_stop.load(AtomicOrdering::Relaxed) {
                    let (mut stream, _) = match listener.accept() {
                        Ok(pair) => pair,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        Err(_) => break,
                    };
                    let _ = stream.set_nonblocking(false);
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let header_end = loop {
                        match stream.read(&mut chunk) {
                            Ok(0) => break None,
                            Ok(read) => {
                                buffer.extend_from_slice(&chunk[..read]);
                                if let Some(position) =
                                    buffer.windows(4).position(|window| window == b"\r\n\r\n")
                                {
                                    break Some(position + 4);
                                }
                                if buffer.len() > 1_000_000 {
                                    break None;
                                }
                            }
                            Err(_) => break None,
                        }
                    };
                    let Some(header_end) = header_end else {
                        continue;
                    };
                    let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    while buffer.len() < header_end + content_length {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                            Err(_) => break,
                        }
                    }
                    let body = String::from_utf8_lossy(&buffer[header_end..]).to_string();
                    let path = headers
                        .lines()
                        .next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("")
                        .to_string();
                    if let Ok(mut list) = thread_requests.lock() {
                        list.push(format!("{path} {body}"));
                    }
                    let embedding = if body.contains("invoice")
                        || body.contains("payment")
                        || body.contains("acme")
                    {
                        [1.0f32, 0.0, 0.0]
                    } else if body.contains("garden") {
                        [0.0f32, 1.0, 0.0]
                    } else {
                        [0.0f32, 0.0, 1.0]
                    };
                    let broken = body.contains("broken-embed");
                    let (code, payload) = if broken {
                        (
                            500,
                            r#"{"error":"model does not support embeddings"}"#.to_string(),
                        )
                    } else if path == "/api/embeddings" && !body.contains("fallback-embed") {
                        (
                            200,
                            format!(
                                r#"{{"embedding":[{},{},{}]}}"#,
                                embedding[0], embedding[1], embedding[2]
                            ),
                        )
                    } else if path == "/api/embed" {
                        (
                            200,
                            format!(
                                r#"{{"embeddings":[[{},{},{}]]}}"#,
                                embedding[0], embedding[1], embedding[2]
                            ),
                        )
                    } else {
                        (404, r#"{"error":"not found"}"#.to_string())
                    };
                    let reason = if code == 200 { "OK" } else { "Error" };
                    let reply = format!(
                        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                        payload.len()
                    );
                    let _ = stream.write_all(reply.as_bytes());
                    let _ = stream.flush();
                }
            });
            Self {
                endpoint: format!("http://{address}"),
                stop,
                requests,
                handle: Some(handle),
            }
        }
    }

    impl Drop for MockOllama {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn cleanup_index(label: &str, root: &Path, db: &Path) {
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_file(db);
        let _ = fs::remove_file(format!("{}-wal", db.display()));
        let _ = fs::remove_file(format!("{}-shm", db.display()));
        let _ = label;
    }

    #[test]
    fn embeddings_backfill_unchanged_files_and_use_embed_fallback() {
        let root = temp_index_path("embed-root");
        let db = temp_index_path("embed-db");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("alpha.txt"), b"invoice alpha from acme").unwrap();
        fs::write(root.join("beta.txt"), b"garden beta flowers").unwrap();
        let mock = MockOllama::start();

        // First run without an embedding model: keyword index only.
        let initial =
            tauri::async_runtime::block_on(index_directory(&db, &root, false, None, None)).unwrap();
        assert_eq!(initial.indexed, 2);
        assert_eq!(initial.embedded, 0);

        // Second run: files are unchanged, but embeddings must be backfilled.
        let backfill = tauri::async_runtime::block_on(index_directory(
            &db,
            &root,
            false,
            Some((mock.endpoint.clone(), "nomic-embed-text".into())),
            None,
        ))
        .unwrap();
        assert_eq!(backfill.unchanged, 2);
        assert_eq!(
            backfill.embedded, 2,
            "already-indexed files must be embedded on a later run"
        );
        assert_eq!(backfill.embedding_error, None);

        let connection = open_at(&db).unwrap();
        let missing: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM indexed_files WHERE embedding_blob IS NULL",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(missing, 0);
        drop(connection);

        // Semantic-only hit: "payment" has no keyword overlap with the docs.
        let query_vector = tauri::async_runtime::block_on(embed_text(
            &mock.endpoint,
            "nomic-embed-text",
            "payment settlement",
        ))
        .unwrap();
        let response = search_at(
            &db,
            "payment",
            "all",
            10,
            Some(&query_vector),
            Some("nomic-embed-text"),
            None,
        )
        .unwrap();
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].name, "alpha.txt");
        assert_eq!(response.results[0].matched_by, "semantic");
        assert!(response.results[0].semantic_score.unwrap() > 0.99);

        // A model without /api/embeddings still works through /api/embed.
        let fallback =
            tauri::async_runtime::block_on(embed_text(&mock.endpoint, "fallback-embed", "invoice"))
                .unwrap();
        assert_eq!(fallback, vec![1.0, 0.0, 0.0]);
        let paths: Vec<String> = mock
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|entry| entry.split_whitespace().next().unwrap_or("").to_string())
            .collect();
        assert!(paths.contains(&"/api/embeddings".to_string()));
        assert!(paths.contains(&"/api/embed".to_string()));

        // A failing embedding model surfaces an error but keeps keyword search working.
        let broken = tauri::async_runtime::block_on(index_directory(
            &db,
            &root,
            false,
            Some((mock.endpoint.clone(), "broken-embed".into())),
            None,
        ))
        .unwrap();
        assert!(
            broken.embedding_error.is_some(),
            "a failing embedding model must be reported"
        );
        let connection = open_at(&db).unwrap();
        let keywords: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM indexed_files WHERE sha256 IS NOT NULL AND extracted_text != ''",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(keywords, 2, "keyword index must survive embedding failures");

        cleanup_index("embed", &root, &db);
    }

    #[test]
    fn semantic_search_only_compares_embeddings_from_the_same_model() {
        let root = temp_index_path("model-root");
        let db = temp_index_path("model-db");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("alpha.txt"), b"invoice alpha").unwrap();
        fs::write(root.join("beta.txt"), b"garden beta").unwrap();
        index_directory_sync(&db, &root, false).unwrap();

        let connection = open_at(&db).unwrap();
        connection
            .execute(
                "UPDATE indexed_files SET embedding_blob = ?1, embedding_model = 'model-a' WHERE name = 'alpha.txt'",
                params![encode_embedding(&[1.0, 0.0, 0.0])],
            )
            .unwrap();
        connection
            .execute(
                "UPDATE indexed_files SET embedding_blob = ?1, embedding_model = 'model-b' WHERE name = 'beta.txt'",
                params![encode_embedding(&[1.0, 0.0, 0.0])],
            )
            .unwrap();
        drop(connection);

        // Both blobs have cosine 1.0 with the query, but only alpha was made by
        // the query's embedding model, so only alpha may be returned.
        let response = search_at(
            &db,
            "settlement",
            "all",
            10,
            Some(&[1.0, 0.0, 0.0]),
            Some("model-a"),
            None,
        )
        .unwrap();
        assert_eq!(
            response.semantic_matches,
            1,
            "embeddings from other models must not be compared: {:?}",
            response
                .results
                .iter()
                .map(|hit| &hit.name)
                .collect::<Vec<_>>()
        );
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].name, "alpha.txt");

        cleanup_index("model", &root, &db);
    }

    #[test]
    fn embedding_endpoint_rejects_remote_plaintext_http() {
        for endpoint in [
            "http://192.0.2.10:11434",
            "http://example.com:11434",
            "http://127.0.0.1.evil.example",
            "file:///etc/passwd",
            "ftp://127.0.0.1:11434",
        ] {
            let error =
                tauri::async_runtime::block_on(embed_text(endpoint, "nomic-embed-text", "invoice"))
                    .expect_err("unsafe endpoint must be rejected");
            assert!(
                error.to_string().contains("rejected") || error.to_string().contains("Endpoint"),
                "endpoint {endpoint}: {error}"
            );
        }
        // Loopback plain http passes validation: the failure is a network error.
        let error = tauri::async_runtime::block_on(embed_text(
            "http://127.0.0.1:9",
            "nomic-embed-text",
            "invoice",
        ))
        .expect_err("nothing listens on port 9");
        assert!(
            !error.to_string().contains("rejected"),
            "loopback http must pass validation: {error}"
        );
    }

    #[test]
    fn large_files_use_metadata_fingerprint_without_reading_contents() {
        let path = temp_index_path("large-fingerprint");
        {
            let file = File::create(&path).unwrap();
            file.set_len(MAX_CONTENT_HASH_BYTES + 1).unwrap();
        }
        let metadata = fs::metadata(&path).unwrap();
        let fingerprint = file_fingerprint(&path, &metadata).unwrap();
        assert!(
            fingerprint.starts_with(&format!("meta:{}:", MAX_CONTENT_HASH_BYTES + 1)),
            "unexpected fingerprint {fingerprint}"
        );

        let small = temp_index_path("small-fingerprint");
        fs::write(&small, b"hello").unwrap();
        let small_metadata = fs::metadata(&small).unwrap();
        let small_hash = file_fingerprint(&small, &small_metadata).unwrap();
        assert_eq!(
            small_hash.len(),
            64,
            "small files keep sha256: {small_hash}"
        );

        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&small);
    }

    #[test]
    fn concurrent_index_runs_on_the_same_database_are_rejected() {
        let db = temp_index_path("guard-db");
        let first = IndexingGuard::acquire(&db).unwrap();
        assert!(IndexingGuard::acquire(&db).is_err());
        drop(first);
        assert!(IndexingGuard::acquire(&db).is_ok());
    }

    #[test]
    fn is_regular_file_rejects_directories_symlinks_and_missing_paths() {
        let root = temp_index_path("regular-file");
        fs::create_dir_all(&root).unwrap();
        let file = root.join("file.txt");
        fs::write(&file, b"x").unwrap();
        assert!(is_regular_file(&file));
        assert!(!is_regular_file(&root));
        assert!(!is_regular_file(&root.join("missing.txt")));
        let link = root.join("link.txt");
        let linked = {
            #[cfg(windows)]
            {
                std::os::windows::fs::symlink_file(&file, &link).is_ok()
            }
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(&file, &link).is_ok()
            }
            #[cfg(not(any(windows, unix)))]
            {
                false
            }
        };
        if linked {
            assert!(
                !is_regular_file(&link),
                "symlinks must never be treated as regular files"
            );
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mixed_separator_roots_store_canonical_paths_without_duplicates() {
        let root = temp_index_path("mixed-root");
        let db = temp_index_path("mixed-db");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("doc.txt"), b"slashes and canonical paths invoice").unwrap();
        let canonical = normalize_index_root(&root);
        let first = index_directory_sync(&db, &root, false).unwrap();
        assert_eq!(first.0.indexed, 1);

        // Alternate spelling of the same root must reuse the existing row.
        let alternate = PathBuf::from(canonical.to_string_lossy().replace('\\', "/"));
        let second = index_directory_sync(&db, &alternate, false).unwrap();
        assert_eq!(
            second.0.indexed, 0,
            "alternate spelling must not create duplicate rows"
        );
        assert_eq!(second.0.unchanged, 1);

        let connection = open_at(&db).unwrap();
        let (count, stored): (i64, String) = connection
            .query_row("SELECT COUNT(*), MIN(path) FROM indexed_files", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(count, 1);
        assert!(
            stored.starts_with(&canonical.to_string_lossy().to_string()),
            "stored path {stored} should start with canonical root {}",
            canonical.display()
        );
        drop(connection);
        cleanup_index("mixed", &root, &db);
    }

    #[test]
    fn chunk_semantic_search_prefers_best_passage_with_file_fallback() {
        let db = temp_index_path("chunk-search");
        let connection = open_at(&db).unwrap();
        connection
            .execute(
                "INSERT INTO indexed_files (path, name, category, extension, size, modified_at, sha256, extracted_text, indexed_at) \
                 VALUES ('/r/garden.txt', 'garden.txt', 'document', 'txt', 10, 'm', 'h1', 'garden text', 't')",
                [],
            )
            .unwrap();
        let garden_id = connection.last_insert_rowid();
        connection
            .execute(
                "INSERT INTO indexed_files (path, name, category, extension, size, modified_at, sha256, extracted_text, indexed_at) \
                 VALUES ('/r/acrobat.txt', 'acrobat.txt', 'document', 'txt', 10, 'm', 'h2', 'acme invoice text', 't')",
                [],
            )
            .unwrap();
        let acrobat_id = connection.last_insert_rowid();

        let model = "test-model";
        let insert_chunk = |file_id: i64, index: i64, blob: &[u8]| {
            connection
                .execute(
                    "INSERT INTO indexed_chunks (file_id, chunk_index, text, embedding_blob, embedding_model) \
                     VALUES (?1, ?2, 'chunk', ?3, ?4)",
                    params![file_id, index, blob, model],
                )
                .unwrap();
        };

        // garden.txt: one chunk clearly about gardens; acrobat.txt: mixed
        // chunks where only one is garden-adjacent (partial match below the
        // file-level exact one).
        insert_chunk(garden_id, 0, &encode_embedding(&[0.0, 1.0, 0.0]));
        insert_chunk(acrobat_id, 0, &encode_embedding(&[1.0, 0.0, 0.0]));
        insert_chunk(acrobat_id, 1, &encode_embedding(&[0.6, 0.8, 0.0]));

        let query = [0.0_f32, 1.0, 0.0];
        let chunk_hits =
            chunk_semantic_search(&connection, &query, "all", Some(model), 10).unwrap();
        assert_eq!(chunk_hits.len(), 2, "both files have scored chunks");
        assert_eq!(chunk_hits[0].0, garden_id, "exact garden chunk ranks first");
        assert!((chunk_hits[0].1 - 1.0).abs() < 1e-6);

        // Files without any chunk embedding for the model fall back to the
        // file-level embedding path.
        connection
            .execute(
                "INSERT INTO indexed_files (path, name, category, extension, size, modified_at, sha256, extracted_text, embedding_blob, embedding_model, indexed_at) \
                 VALUES ('/r/legacy.txt', 'legacy.txt', 'document', 'txt', 10, 'm', 'h3', 'legacy garden notes', ?1, ?2, 't')",
                params![encode_embedding(&[0.0, 1.0, 0.0]), model],
            )
            .unwrap();
        let legacy_id = connection.last_insert_rowid();
        let fallback =
            file_semantic_search_fallback(&connection, &query, "all", Some(model), 10).unwrap();
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].0, legacy_id);

        let merged = merge_semantic_hits(chunk_hits, fallback);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].0, garden_id);
        assert_eq!(merged[1].0, legacy_id);
        assert_eq!(merged[2].0, acrobat_id);

        drop(connection);
        cleanup_index("chunk-search", std::path::Path::new("/r"), &db);
    }
}
