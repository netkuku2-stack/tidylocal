//! Local SQLite history. One database per user, stored in the OS app-data dir.
//! Nothing here ever leaves the machine.

use std::{
    fs,
    path::{Path, PathBuf},
};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::Manager;

use crate::models::HistoryRecord;

/// Must match `identifier` in tauri.conf.json so CLI/MCP and GUI share one DB.
const APP_IDENTIFIER: &str = "com.tidylocal.app";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS batches (
  id            TEXT PRIMARY KEY,
  created_at    TEXT NOT NULL,
  source_folder TEXT NOT NULL,
  model         TEXT NOT NULL,
  files_changed INTEGER NOT NULL,
  status        TEXT NOT NULL DEFAULT 'applied'
);
CREATE TABLE IF NOT EXISTS moves (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  batch_id        TEXT NOT NULL,
  original_path   TEXT NOT NULL,
  new_path        TEXT NOT NULL,
  suggested_name  TEXT NOT NULL,
  target_folder   TEXT NOT NULL,
  created_folders TEXT NOT NULL DEFAULT '[]',
  moved_at        TEXT NOT NULL,
  FOREIGN KEY(batch_id) REFERENCES batches(id)
);
CREATE INDEX IF NOT EXISTS idx_moves_batch ON moves(batch_id);
CREATE TABLE IF NOT EXISTS settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
";

#[derive(Debug, Clone)]
pub struct RecordedMove {
    pub original_path: String,
    pub new_path: String,
    pub suggested_name: String,
    pub target_folder: String,
    pub created_folders: Vec<String>,
}

pub fn database_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve app data directory: {error}"))?;
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create app data directory: {error}"))?;
    Ok(directory.join("tidylocal_history.db"))
}

/// Resolve the same database without a Tauri handle (used by `--mcp`).
pub fn database_path_standalone() -> Result<PathBuf, String> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
    };

    let directory = base
        .or_else(|| std::env::current_dir().ok())
        .ok_or_else(|| "Could not resolve app data directory".to_string())?
        .join(APP_IDENTIFIER);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Could not create app data directory: {error}"))?;
    Ok(directory.join("tidylocal_history.db"))
}

fn open_at(path: &Path) -> Result<Connection, String> {
    let connection = Connection::open(path)
        .map_err(|error| format!("Could not open history database: {error}"))?;
    connection
        .execute_batch(SCHEMA)
        .map_err(|error| format!("Could not initialise history database: {error}"))?;
    Ok(connection)
}

fn open(app: &tauri::AppHandle) -> Result<Connection, String> {
    open_at(&database_path(app)?)
}

/// Record a batch into an explicitly supplied database path (headless mode).
pub fn record_batch_at(
    path: &Path,
    batch_id: &str,
    source_folder: &str,
    model: &str,
    moves: &[RecordedMove],
) -> Result<(), String> {
    let mut connection = open_at(path)?;
    let now = Utc::now().to_rfc3339();
    let transaction = connection
        .transaction()
        .map_err(|error| format!("Could not start transaction: {error}"))?;

    transaction
        .execute(
            "INSERT INTO batches (id, created_at, source_folder, model, files_changed, status)
             VALUES (?1, ?2, ?3, ?4, ?5, 'applied')",
            params![
                batch_id,
                now,
                source_folder,
                model,
                moves.len() as i64
            ],
        )
        .map_err(|error| format!("Could not record batch: {error}"))?;

    for move_record in moves {
        let folders = serde_json::to_string(&move_record.created_folders).unwrap_or_else(|_| "[]".into());
        transaction
            .execute(
                "INSERT INTO moves
                 (batch_id, original_path, new_path, suggested_name, target_folder, created_folders, moved_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    batch_id,
                    move_record.original_path,
                    move_record.new_path,
                    move_record.suggested_name,
                    move_record.target_folder,
                    folders,
                    now
                ],
            )
            .map_err(|error| format!("Could not record file move: {error}"))?;
    }

    transaction
        .commit()
        .map_err(|error| format!("Could not commit batch: {error}"))?;
    Ok(())
}

/// Original path, new path and folders created for each move, newest first.
/// Undo must run in reverse order so nested folders can be removed safely.
pub fn batch_moves(
    app: &tauri::AppHandle,
    batch_id: &str,
) -> Result<Vec<(String, String, Vec<String>)>, String> {
    let connection = open(app)?;
    let mut statement = connection
        .prepare(
            "SELECT original_path, new_path, created_folders FROM moves
             WHERE batch_id = ?1 ORDER BY id DESC",
        )
        .map_err(|error| format!("Could not read batch moves: {error}"))?;

    let rows = statement
        .query_map(params![batch_id], |row| {
            let original: String = row.get(0)?;
            let destination: String = row.get(1)?;
            let folders_json: String = row.get(2)?;
            let folders: Vec<String> =
                serde_json::from_str(&folders_json).unwrap_or_default();
            Ok((original, destination, folders))
        })
        .map_err(|error| format!("Could not read batch moves: {error}"))?;

    let mut result = Vec::new();
    for row in rows {
        result.push(row.map_err(|error| format!("Could not read batch move: {error}"))?);
    }
    Ok(result)
}

pub fn mark_rolled_back(app: &tauri::AppHandle, batch_id: &str) -> Result<(), String> {
    let connection = open(app)?;
    connection
        .execute(
            "UPDATE batches SET status = 'rolled-back' WHERE id = ?1",
            params![batch_id],
        )
        .map_err(|error| format!("Could not update batch status: {error}"))?;
    Ok(())
}

pub fn batch_exists_and_applied(
    app: &tauri::AppHandle,
    batch_id: &str,
) -> Result<bool, String> {
    let connection = open(app)?;
    let status: Option<String> = connection
        .query_row(
            "SELECT status FROM batches WHERE id = ?1",
            params![batch_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| format!("Could not look up batch: {error}"))?;
    Ok(status.as_deref() == Some("applied"))
}

/// Generic key/value settings store inside the same local SQLite database.
pub fn get_setting(app: &tauri::AppHandle, key: &str) -> Option<String> {
    let connection = open(app).ok()?;
    connection
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

pub fn set_setting(app: &tauri::AppHandle, key: &str, value: &str) -> Result<(), String> {
    let connection = open(app)?;
    connection
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|error| format!("Could not save setting: {error}"))?;
    Ok(())
}

pub fn history(app: &tauri::AppHandle) -> Result<Vec<HistoryRecord>, String> {
    let connection = open(app)?;

    #[derive(Debug)]
    struct BatchRow {
        id: String,
        created_at: String,
        source_folder: String,
        model: String,
        files_changed: i64,
        status: String,
    }

    let mut statement = connection
        .prepare(
            "SELECT id, created_at, source_folder, model, files_changed, status
             FROM batches ORDER BY created_at DESC",
        )
        .map_err(|error| format!("Could not read history: {error}"))?;

    let rows = statement
        .query_map([], |row| {
            Ok(BatchRow {
                id: row.get(0)?,
                created_at: row.get(1)?,
                source_folder: row.get(2)?,
                model: row.get(3)?,
                files_changed: row.get(4)?,
                status: row.get(5)?,
            })
        })
        .map_err(|error| format!("Could not read history: {error}"))?;

    let mut batches = Vec::new();
    for row in rows {
        batches.push(row.map_err(|error| format!("Could not read history row: {error}"))?);
    }

    let mut result = Vec::new();
    for batch in batches {
        let mut entry_statement = connection
            .prepare(
                "SELECT original_path, new_path, suggested_name, target_folder, moved_at
                 FROM moves WHERE batch_id = ?1 ORDER BY id ASC",
            )
            .map_err(|error| format!("Could not read batch entries: {error}"))?;

        let entry_rows = entry_statement
            .query_map(params![&batch.id], |row| {
                let original_path: String = row.get(0)?;
                let new_path: String = row.get(1)?;
                let suggested_name: String = row.get(2)?;
                let target_folder: String = row.get(3)?;
                let moved_at: String = row.get(4)?;
                let original_name = std::path::Path::new(&original_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&original_path)
                    .to_string();
                Ok(crate::models::HistoryEntry {
                    id: format!("{}-{}", batch.id, moved_at),
                    original_name,
                    original_path,
                    new_path,
                    suggested_name,
                    target_folder,
                    moved_at,
                })
            })
            .map_err(|error| format!("Could not read batch entries: {error}"))?;

        let mut entries = Vec::new();
        for entry in entry_rows {
            entries.push(
                entry.map_err(|error| format!("Could not read batch entry: {error}"))?,
            );
        }

        result.push(HistoryRecord {
            id: batch.id,
            created_at: batch.created_at,
            source_folder: batch.source_folder,
            model: batch.model,
            files_changed: batch.files_changed,
            status: batch.status,
            entries,
        });
    }

    Ok(result)
}
