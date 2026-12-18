//! Reproducible performance harness for the README benchmark table.
//!
//! Normal `cargo test` skips it. Run the release build explicitly:
//!
//! ```text
//! cargo test --release --lib indexer::bench::benchmark -- --ignored --nocapture
//! ```
//!
//! The corpus is generated locally (no network, no Ollama) so the numbers are
//! comparable across machines. Semantic search is intentionally excluded: it
//! depends on a locally running Ollama instance and is not deterministic.

use super::*;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

const FILE_COUNT: usize = 5_000;
const QUERY_COUNT: usize = 200;
const QUERIES: [&str; 4] = ["quarterly", "project notes", "local search", "embeddings"];

fn temp_paths(label: &str) -> (PathBuf, PathBuf) {
    let unique = format!(
        "tidylocal-bench-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    );
    let base = std::env::temp_dir().join(unique);
    (base.join("corpus"), base.join("index.db"))
}

fn percentile(samples: &mut [u128], pct: usize) -> u128 {
    samples.sort_unstable();
    let index = ((samples.len().saturating_sub(1)) * pct) / 100;
    samples[index]
}

#[test]
#[ignore = "performance harness; run explicitly with --ignored --nocapture"]
fn benchmark_index_and_search() {
    let (root, db_path) = temp_paths("main");
    fs::create_dir_all(&root).expect("create benchmark corpus");

    // ~1.5 KB of realistic, queryable text per file. Distinct file names
    // exercise the parallel stat and classify passes without making the
    // corpus expensive to create on slower disks.
    let body = "quarterly project notes about local search and embeddings\n"
        .repeat(24);
    for index in 0..FILE_COUNT {
        fs::write(root.join(format!("doc-{index:05}.txt")), &body)
            .expect("write benchmark file");
    }

    let started = Instant::now();
    let (report, _pending) = index_directory_sync(&db_path, &root, false)
        .expect("cold index run");
    let cold_ms = started.elapsed().as_millis();
    assert_eq!(report.indexed, FILE_COUNT, "every corpus file is indexed");

    let started = Instant::now();
    let (second, _pending) = index_directory_sync(&db_path, &root, false)
        .expect("incremental index run");
    let incremental_ms = started.elapsed().as_millis();
    assert_eq!(
        second.unchanged, FILE_COUNT,
        "a second run skips every unchanged file"
    );

    let mut samples = Vec::with_capacity(QUERY_COUNT);
    for number in 0..QUERY_COUNT {
        let query = QUERIES[number % QUERIES.len()];
        let started = Instant::now();
        let response = search_at(&db_path, query, "all", 20, None, None, None)
            .expect("keyword search");
        samples.push(started.elapsed().as_millis());
        assert!(
            !response.results.is_empty(),
            "query {query:?} should match generated documents"
        );
    }
    let p50 = percentile(&mut samples, 50);
    let p95 = percentile(&mut samples, 95);

    let db_mb = fs::metadata(&db_path)
        .map(|metadata| metadata.len() as f64 / (1024.0 * 1024.0))
        .unwrap_or(0.0);

    println!();
    println!("| Metric | Result | Conditions |");
    println!("| --- | ---: | --- |");
    println!(
        "| Cold index throughput | {:.0} files/s | {FILE_COUNT} local .txt files, 4-pass parallel indexer |",
        FILE_COUNT as f64 / (cold_ms.max(1) as f64 / 1000.0)
    );
    println!(
        "| Cold index latency | {cold_ms} ms | same run, wall clock |"
    );
    println!(
        "| Incremental re-index | {incremental_ms} ms | {FILE_COUNT} unchanged files, fingerprint-only |"
    );
    println!(
        "| Keyword search p50 | {p50} ms | {QUERY_COUNT} queries, 20 results, FTS5 |"
    );
    println!(
        "| Keyword search p95 | {p95} ms | {QUERY_COUNT} queries, 20 results, FTS5 |"
    );
    println!("| Index database | {db_mb:.1} MB | SQLite file after indexing |");
    println!();

    let _ = fs::remove_dir_all(root.parent().expect("benchmark base directory"));
}
