use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;

use crate::error::TidyError;

pub(crate) const INDEX_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS indexed_files (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  path            TEXT NOT NULL UNIQUE,
  name            TEXT NOT NULL,
  category        TEXT NOT NULL,
  extension       TEXT NOT NULL DEFAULT '',
  size            INTEGER NOT NULL DEFAULT 0,
  modified_at     TEXT NOT NULL,
  sha256          TEXT NOT NULL,
  extracted_text  TEXT NOT NULL DEFAULT '',
  embedding_blob  BLOB,
  embedding_model TEXT,
  indexed_at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_indexed_files_category ON indexed_files(category);
CREATE TABLE IF NOT EXISTS ocr_files (
  file_id      INTEGER PRIMARY KEY,
  processed_at TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
  name, path, category, extracted_text,
  tokenize = 'unicode61 remove_diacritics 2'
);
";

pub(crate) fn ensure_schema(connection: &Connection) -> Result<(), TidyError> {
    connection.execute_batch(INDEX_SCHEMA).map_err(|error| {
        TidyError::other(
            "index",
            format!("Could not initialise search index: {error}"),
        )
    })?;
    // The chunk table rides along so every database the indexer opens —
    // including ones created before the m4 migration existed — has it.
    super::chunk::ensure_chunk_schema(connection)
}

pub(crate) fn open_at(path: &Path) -> Result<Connection, TidyError> {
    let connection = Connection::open(path).map_err(|error| {
        TidyError::other("index", format!("Could not open search index: {error}"))
    })?;
    connection
        .busy_timeout(Duration::from_millis(5000))
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not configure search index: {error}"),
            )
        })?;
    connection
        .execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=NORMAL;
             PRAGMA foreign_keys=ON;
             PRAGMA busy_timeout=5000;",
        )
        .map_err(|error| {
            TidyError::other(
                "index",
                format!("Could not configure search index: {error}"),
            )
        })?;
    ensure_schema(&connection)?;
    Ok(connection)
}
