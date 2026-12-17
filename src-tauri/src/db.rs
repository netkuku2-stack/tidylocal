//! Local SQLite history. One database per user, stored in the OS app-data dir.
//! Nothing here ever leaves the machine.
//!
//! Every connection enables WAL, a busy timeout and foreign keys so the GUI and
//! the `--mcp` process can share the file safely. Batches are journalled as
//! `pending` before any file is touched and finalised afterwards; a startup /
//! history reconciliation inspects disk state for any batch left pending by a
//! crash.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::Manager;

use crate::error::TidyError;
use crate::models::HistoryRecord;

/// Must match `identifier` in tauri.conf.json so CLI/MCP and GUI share one DB.
const APP_IDENTIFIER: &str = "io.github.netkuku2.tidylocal";

/// Monotonically increasing schema version, stamped via `PRAGMA user_version`.
///
/// - 1: `m1_init` — batches / moves / settings journal tables (v0.1.0).
/// - 2: `m2_moves_status` — per-move status column for crash reconciliation (v0.2.0).
/// - 3: `m3_search_index` — local search index tables + FTS5 (v0.2.0).
/// - 4: `m4_chunks` — chunk-level embeddings for precise retrieval (v0.3.0).
const LATEST_SCHEMA_VERSION: i64 = 4;

/// v0.1.0 base journal: batches, moves and settings.
fn m1_init(connection: &Connection) -> Result<(), TidyError> {
    connection
        .execute_batch(
            "
CREATE TABLE IF NOT EXISTS batches (
  id            TEXT PRIMARY KEY,
  created_at    TEXT NOT NULL,
  source_folder TEXT NOT NULL,
  model         TEXT NOT NULL,
  files_changed INTEGER NOT NULL,
  status        TEXT NOT NULL DEFAULT 'pending'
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
  status          TEXT NOT NULL DEFAULT 'pending',
  FOREIGN KEY(batch_id) REFERENCES batches(id)
);
CREATE INDEX IF NOT EXISTS idx_moves_batch ON moves(batch_id);
CREATE TABLE IF NOT EXISTS settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
",
        )
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not initialise history database: {error}"),
            )
        })
}

/// v0.2.0: per-move status so a crash can leave honest `pending` rows behind.
/// Databases created before this migration have no `status` column.
fn m2_moves_status(connection: &Connection) -> Result<(), TidyError> {
    let mut statement = connection
        .prepare("PRAGMA table_info(moves)")
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not inspect moves table: {error}"),
            )
        })?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not inspect moves table: {error}"),
            )
        })?;
    let mut has_status = false;
    for column in columns {
        if column.map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not inspect moves table: {error}"),
            )
        })? == "status"
        {
            has_status = true;
        }
    }
    drop(statement);
    if !has_status {
        connection
            .execute_batch("ALTER TABLE moves ADD COLUMN status TEXT NOT NULL DEFAULT 'applied'")
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not migrate moves table: {error}"),
                )
            })?;
    }
    Ok(())
}

/// v0.2.0: search index tables (`indexed_files` + FTS5 `files_fts`) in the
/// same local SQLite file. `indexer::ensure_schema` is idempotent.
fn m3_search_index(connection: &Connection) -> Result<(), TidyError> {
    crate::indexer::ensure_schema(connection)
}

/// v0.3.0: chunk-level embedding table for precise passage retrieval.
/// `indexer::ensure_chunk_schema` is idempotent; existing rows keep working.
fn m4_chunks(connection: &Connection) -> Result<(), TidyError> {
    crate::indexer::ensure_chunk_schema(connection)
}

/// Bring any database — brand new, v0.1.0 or v0.2.x — up to
/// `LATEST_SCHEMA_VERSION`, then stamp the version. Every step is idempotent,
/// so databases created before `user_version` was tracked migrate safely from
/// version 0 without touching data that is already in its final shape.
fn migrate(connection: &Connection) -> Result<(), TidyError> {
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not read schema version: {error}"),
            )
        })?;

    if version < 1 {
        m1_init(connection)?;
    }
    if version < 2 {
        m2_moves_status(connection)?;
    }
    if version < 3 {
        m3_search_index(connection)?;
    }
    if version < 4 {
        m4_chunks(connection)?;
    }
    if version < LATEST_SCHEMA_VERSION {
        connection
            .pragma_update(None, "user_version", LATEST_SCHEMA_VERSION)
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not stamp schema version: {error}"),
                )
            })?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct RecordedMove {
    pub original_path: String,
    pub new_path: String,
    pub suggested_name: String,
    pub target_folder: String,
    pub created_folders: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BatchInfo {
    pub source_folder: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct StoredMove {
    pub original_path: String,
    pub new_path: String,
    pub created_folders: Vec<String>,
    pub status: String,
}

pub fn database_path(app: &tauri::AppHandle) -> Result<PathBuf, crate::error::TidyError> {
    let directory = app.path().app_data_dir().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not resolve app data directory: {error}"),
        )
    })?;
    fs::create_dir_all(&directory).map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not create app data directory: {error}"),
        )
    })?;
    Ok(directory.join("tidylocal_history.db"))
}

/// Resolve the same database without a Tauri handle (used by `--mcp`).
pub fn database_path_standalone() -> Result<PathBuf, crate::error::TidyError> {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
    };

    let directory = base
        .or_else(|| std::env::current_dir().ok())
        .ok_or_else(|| {
            TidyError::other(
                "database",
                "Could not resolve app data directory".to_string(),
            )
        })?
        .join(APP_IDENTIFIER);
    fs::create_dir_all(&directory).map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not create app data directory: {error}"),
        )
    })?;
    Ok(directory.join("tidylocal_history.db"))
}

/// Apply all pending schema migrations. Kept as the historical entry point
/// used by `open_at` and callers outside this module.
fn ensure_schema(connection: &Connection) -> Result<(), TidyError> {
    migrate(connection)
}

fn open_at(path: &Path) -> Result<Connection, crate::error::TidyError> {
    let connection = Connection::open(path).map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not open history database: {error}"),
        )
    })?;
    connection
        .busy_timeout(Duration::from_millis(5000))
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not configure history database: {error}"),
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
                "database",
                format!("Could not configure history database: {error}"),
            )
        })?;
    ensure_schema(&connection)?;
    Ok(connection)
}

fn open(app: &tauri::AppHandle) -> Result<Connection, crate::error::TidyError> {
    open_at(&database_path(app)?)
}

/// Record a batch as `pending` together with every planned move before any
/// filesystem operation runs. This guarantees that a moved file is never
/// orphaned by a later DB failure or crash.
pub fn record_pending_batch(
    path: &Path,
    batch_id: &str,
    source_folder: &str,
    model: &str,
    moves: &[RecordedMove],
) -> Result<(), crate::error::TidyError> {
    if moves.is_empty() {
        return Err(TidyError::other(
            "database",
            "No moves to record".to_string(),
        ));
    }
    let mut connection = open_at(path)?;
    let now = Utc::now().to_rfc3339();
    let transaction = connection.transaction().map_err(|error| {
        TidyError::other("database", format!("Could not start transaction: {error}"))
    })?;

    transaction
        .execute(
            "INSERT INTO batches (id, created_at, source_folder, model, files_changed, status)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending')
             ON CONFLICT(id) DO UPDATE SET files_changed = excluded.files_changed, status = 'pending'",
            params![batch_id, now, source_folder, model, moves.len() as i64],
        )
        .map_err(|error| TidyError::other("database", format!("Could not record batch: {error}")))?;

    for move_record in moves {
        let folders = serde_json::to_string(&move_record.created_folders)
            .unwrap_or_else(|_| "[]".to_string());
        transaction
            .execute(
                "INSERT INTO moves
                 (batch_id, original_path, new_path, suggested_name, target_folder, created_folders, moved_at, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')",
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
            .map_err(|error| TidyError::other("database", format!("Could not record file move: {error}")))?;
    }

    transaction.commit().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not commit pending batch: {error}"),
        )
    })?;
    Ok(())
}

/// Atomically update one move's status (`applied`, `failed`, `restored`,
/// `missing`) after the corresponding filesystem action.
pub fn update_move_status(
    path: &Path,
    batch_id: &str,
    original_path: &str,
    status: &str,
    created_folders: &[String],
) -> Result<(), crate::error::TidyError> {
    let connection = open_at(path)?;
    let folders = serde_json::to_string(created_folders).unwrap_or_else(|_| "[]".to_string());
    let changed = connection
        .execute(
            "UPDATE moves SET status = ?1, created_folders = ?2
             WHERE batch_id = ?3 AND original_path = ?4",
            params![status, folders, batch_id, original_path],
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not update move status: {error}"))
        })?;
    if changed == 0 {
        return Err(TidyError::other(
            "database",
            "Recorded move was not found".to_string(),
        ));
    }
    Ok(())
}

/// Set the final status and moved-file count for a batch.
pub fn finalize_batch(
    path: &Path,
    batch_id: &str,
    status: &str,
    files_changed: usize,
) -> Result<(), crate::error::TidyError> {
    let connection = open_at(path)?;
    connection
        .execute(
            "UPDATE batches SET status = ?1, files_changed = ?2 WHERE id = ?3",
            params![status, files_changed as i64, batch_id],
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not finalise batch: {error}"))
        })?;
    Ok(())
}

pub fn set_batch_status(
    path: &Path,
    batch_id: &str,
    status: &str,
) -> Result<(), crate::error::TidyError> {
    let connection = open_at(path)?;
    connection
        .execute(
            "UPDATE batches SET status = ?1 WHERE id = ?2",
            params![status, batch_id],
        )
        .map_err(|error| {
            TidyError::other(
                "database",
                format!("Could not update batch status: {error}"),
            )
        })?;
    Ok(())
}

pub fn batch_info_at(
    path: &Path,
    batch_id: &str,
) -> Result<Option<BatchInfo>, crate::error::TidyError> {
    let connection = open_at(path)?;
    connection
        .query_row(
            "SELECT source_folder, status FROM batches WHERE id = ?1",
            params![batch_id],
            |row| {
                Ok(BatchInfo {
                    source_folder: row.get(0)?,
                    status: row.get(1)?,
                })
            },
        )
        .optional()
        .map_err(|error| TidyError::other("database", format!("Could not look up batch: {error}")))
}

/// Moves for a batch, newest first so undo can restore in reverse order.
pub fn batch_moves_with_status(
    path: &Path,
    batch_id: &str,
) -> Result<Vec<StoredMove>, crate::error::TidyError> {
    let connection = open_at(path)?;
    let mut statement = connection
        .prepare(
            "SELECT original_path, new_path, created_folders, status
             FROM moves WHERE batch_id = ?1 ORDER BY id DESC",
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not read batch moves: {error}"))
        })?;
    let rows = statement
        .query_map(params![batch_id], |row| {
            let folders_json: String = row.get(2)?;
            let folders: Vec<String> = serde_json::from_str(&folders_json).unwrap_or_default();
            Ok(StoredMove {
                original_path: row.get(0)?,
                new_path: row.get(1)?,
                created_folders: folders,
                status: row.get(3)?,
            })
        })
        .map_err(|error| {
            TidyError::other("database", format!("Could not read batch moves: {error}"))
        })?;
    let mut moves = Vec::new();
    for row in rows {
        moves.push(row.map_err(|error| {
            TidyError::other("database", format!("Could not read batch move: {error}"))
        })?);
    }
    Ok(moves)
}

pub fn count_moves_with_status(
    path: &Path,
    batch_id: &str,
    status: &str,
) -> Result<i64, crate::error::TidyError> {
    let connection = open_at(path)?;
    connection
        .query_row(
            "SELECT COUNT(*) FROM moves WHERE batch_id = ?1 AND status = ?2",
            params![batch_id, status],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not count batch moves: {error}"))
        })
}

pub fn count_batch_moves(path: &Path, batch_id: &str) -> Result<i64, crate::error::TidyError> {
    let connection = open_at(path)?;
    connection
        .query_row(
            "SELECT COUNT(*) FROM moves WHERE batch_id = ?1",
            params![batch_id],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not count batch moves: {error}"))
        })
}

/// Delete every history batch and move row in one transaction. Files on disk
/// and the local search index are never touched.
pub fn clear_history_at(
    path: &Path,
) -> Result<crate::models::ClearHistoryResult, crate::error::TidyError> {
    let mut connection = open_at(path)?;
    let transaction = connection.transaction().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not start history clear: {error}"),
        )
    })?;
    let moves_cleared = transaction
        .execute("DELETE FROM moves", [])
        .map_err(|error| {
            TidyError::other("database", format!("Could not clear move log: {error}"))
        })?;
    let batches_cleared = transaction
        .execute("DELETE FROM batches", [])
        .map_err(|error| {
            TidyError::other("database", format!("Could not clear batches: {error}"))
        })?;
    transaction.commit().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not commit history clear: {error}"),
        )
    })?;
    Ok(crate::models::ClearHistoryResult {
        batches_cleared,
        moves_cleared,
    })
}

/// Inspect disk state for batches/moves left `pending` by a crash or DB error,
/// mark each move accordingly and finalise the batch. Returns the number of
/// pending move rows reconciled.
pub fn reconcile_pending_batches(path: &Path) -> Result<usize, crate::error::TidyError> {
    let mut connection = open_at(path)?;
    let transaction = connection.transaction().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not start reconciliation: {error}"),
        )
    })?;

    let mut batch_ids: Vec<String> = Vec::new();
    {
        let mut statement = transaction
            .prepare(
                "SELECT DISTINCT batch_id FROM moves WHERE status = 'pending'
                 UNION
                 SELECT id FROM batches WHERE status = 'pending'",
            )
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not find pending batches: {error}"),
                )
            })?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not find pending batches: {error}"),
                )
            })?;
        for row in rows {
            batch_ids.push(row.map_err(|error| {
                TidyError::other("database", format!("Could not read pending batch: {error}"))
            })?);
        }
    }

    let mut reconciled = 0usize;
    for batch_id in batch_ids {
        let pending: Vec<(String, String)> = {
            let mut statement = transaction
                .prepare(
                    "SELECT original_path, new_path FROM moves
                     WHERE batch_id = ?1 AND status = 'pending'",
                )
                .map_err(|error| {
                    TidyError::other("database", format!("Could not read pending moves: {error}"))
                })?;
            let rows = statement
                .query_map(params![&batch_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|error| {
                    TidyError::other("database", format!("Could not read pending moves: {error}"))
                })?;
            let mut pending = Vec::new();
            for row in rows {
                pending.push(row.map_err(|error| {
                    TidyError::other("database", format!("Could not read pending move: {error}"))
                })?);
            }
            pending
        };

        for (original_path, new_path) in pending {
            let original_exists = Path::new(&original_path).exists();
            let new_exists = Path::new(&new_path).exists();
            let status = if new_exists && !original_exists {
                "applied"
            } else {
                "failed"
            };
            transaction
                .execute(
                    "UPDATE moves SET status = ?1 WHERE batch_id = ?2 AND original_path = ?3 AND status = 'pending'",
                    params![status, &batch_id, &original_path],
                )
                .map_err(|error| TidyError::other("database", format!("Could not reconcile move: {error}")))?;
            reconciled += 1;
        }

        let applied: i64 = transaction
            .query_row(
                "SELECT COUNT(*) FROM moves WHERE batch_id = ?1 AND status = 'applied'",
                params![&batch_id],
                |row| row.get(0),
            )
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not count reconciled moves: {error}"),
                )
            })?;
        let total: i64 = transaction
            .query_row(
                "SELECT COUNT(*) FROM moves WHERE batch_id = ?1 AND status != 'pending'",
                params![&batch_id],
                |row| row.get(0),
            )
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not count reconciled moves: {error}"),
                )
            })?;
        let batch_status = if applied > 0 {
            if applied == total {
                "applied"
            } else {
                "partial"
            }
        } else {
            "failed"
        };
        transaction
            .execute(
                "UPDATE batches SET status = ?1, files_changed = ?2 WHERE id = ?3",
                params![batch_status, applied, &batch_id],
            )
            .map_err(|error| {
                TidyError::other(
                    "database",
                    format!("Could not finalise reconciled batch: {error}"),
                )
            })?;
    }

    transaction.commit().map_err(|error| {
        TidyError::other(
            "database",
            format!("Could not commit reconciliation: {error}"),
        )
    })?;
    Ok(reconciled)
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

pub fn set_setting(
    app: &tauri::AppHandle,
    key: &str,
    value: &str,
) -> Result<(), crate::error::TidyError> {
    let connection = open(app)?;
    connection
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map_err(|error| {
            TidyError::other("database", format!("Could not save setting: {error}"))
        })?;
    Ok(())
}

pub fn history(app: &tauri::AppHandle) -> Result<Vec<HistoryRecord>, crate::error::TidyError> {
    let path = database_path(app)?;
    // Recover any batch left pending by a crash before reporting history.
    let _ = reconcile_pending_batches(&path);
    history_at(&path)
}

pub fn history_at(path: &Path) -> Result<Vec<HistoryRecord>, crate::error::TidyError> {
    let connection = open_at(path)?;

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
        .map_err(|error| {
            TidyError::other("database", format!("Could not read history: {error}"))
        })?;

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
        .map_err(|error| {
            TidyError::other("database", format!("Could not read history: {error}"))
        })?;

    let mut batches = Vec::new();
    for row in rows {
        batches.push(row.map_err(|error| {
            TidyError::other("database", format!("Could not read history row: {error}"))
        })?);
    }

    let mut result = Vec::new();
    for batch in batches {
        let mut entry_statement = connection
            .prepare(
                "SELECT id, original_path, new_path, suggested_name, target_folder, moved_at
                 FROM moves WHERE batch_id = ?1 ORDER BY id ASC",
            )
            .map_err(|error| {
                TidyError::other("database", format!("Could not read batch entries: {error}"))
            })?;

        let entry_rows = entry_statement
            .query_map(params![&batch.id], |row| {
                let row_id: i64 = row.get(0)?;
                let original_path: String = row.get(1)?;
                let new_path: String = row.get(2)?;
                let suggested_name: String = row.get(3)?;
                let target_folder: String = row.get(4)?;
                let moved_at: String = row.get(5)?;
                let original_name = std::path::Path::new(&original_path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&original_path)
                    .to_string();
                Ok(crate::models::HistoryEntry {
                    // Unique per row, even when a whole batch shares one timestamp.
                    id: format!("{}-{}", batch.id, row_id),
                    original_name,
                    original_path,
                    new_path,
                    suggested_name,
                    target_folder,
                    moved_at,
                })
            })
            .map_err(|error| {
                TidyError::other("database", format!("Could not read batch entries: {error}"))
            })?;

        let mut entries = Vec::new();
        for entry in entry_rows {
            entries.push(entry.map_err(|error| {
                TidyError::other("database", format!("Could not read batch entry: {error}"))
            })?);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_db(label: &str) -> PathBuf {
        let unique = format!(
            "tidylocal-db-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        std::env::temp_dir().join(format!("{unique}.db"))
    }

    fn recorded(original: &str, new_path: &str) -> RecordedMove {
        RecordedMove {
            original_path: original.to_string(),
            new_path: new_path.to_string(),
            suggested_name: "invoice.pdf".to_string(),
            target_folder: "Documents".to_string(),
            created_folders: vec!["/tmp/Documents".to_string()],
        }
    }

    #[test]
    fn record_pending_batch_upserts_a_reused_watch_session_batch() {
        let path = temp_db("upsert");
        record_pending_batch(
            &path,
            "watch-session",
            "/tmp",
            "rules",
            &[recorded("/tmp/a.pdf", "/tmp/Documents/invoice.pdf")],
        )
        .unwrap();
        update_move_status(&path, "watch-session", "/tmp/a.pdf", "applied", &[]).unwrap();
        finalize_batch(&path, "watch-session", "applied", 1).unwrap();
        assert_eq!(
            count_moves_with_status(&path, "watch-session", "applied").unwrap(),
            1
        );

        // A second file in the same watch session reuses the batch id. The
        // batch is re-opened as pending while the new move is in flight, and
        // the earlier applied move stays in the same session.
        record_pending_batch(
            &path,
            "watch-session",
            "/tmp",
            "rules",
            &[recorded("/tmp/b.pdf", "/tmp/Documents/invoice-b.pdf")],
        )
        .unwrap();
        assert_eq!(count_batch_moves(&path, "watch-session").unwrap(), 2);
        assert_eq!(
            count_moves_with_status(&path, "watch-session", "applied").unwrap(),
            1
        );
        let info = batch_info_at(&path, "watch-session").unwrap().unwrap();
        assert_eq!(info.status, "pending");

        update_move_status(&path, "watch-session", "/tmp/b.pdf", "applied", &[]).unwrap();
        finalize_batch(&path, "watch-session", "applied", 2).unwrap();
        let info = batch_info_at(&path, "watch-session").unwrap().unwrap();
        assert_eq!(info.status, "applied");

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn clear_history_deletes_journal_rows_only() {
        let path = temp_db("clear");
        // Seed an unrelated setting and an indexed file to prove they survive.
        {
            let connection = open_at(&path).unwrap();
            connection
                .execute(
                    "INSERT INTO settings (key, value) VALUES ('app_settings', '{}')",
                    [],
                )
                .unwrap();
            connection
                .execute(
                    "INSERT INTO indexed_files
                     (path, name, category, extension, size, modified_at, sha256, extracted_text, indexed_at)
                     VALUES ('/tmp/keep.txt', 'keep.txt', 'document', 'txt', 4, '2026-01-01', 'abc', 'keep', '2026-01-01')",
                    [],
                )
                .unwrap();
        }
        record_pending_batch(
            &path,
            "batch-1",
            "/tmp",
            "rules",
            &[
                recorded("/tmp/a.pdf", "/tmp/Documents/a.pdf"),
                recorded("/tmp/b.pdf", "/tmp/Documents/b.pdf"),
            ],
        )
        .unwrap();
        finalize_batch(&path, "batch-1", "applied", 2).unwrap();

        let cleared = clear_history_at(&path).unwrap();
        assert_eq!(cleared.batches_cleared, 1);
        assert_eq!(cleared.moves_cleared, 2);
        assert!(history_at(&path).unwrap().is_empty());

        let connection = open_at(&path).unwrap();
        let settings: i64 = connection
            .query_row("SELECT COUNT(*) FROM settings", [], |row| row.get(0))
            .unwrap();
        let indexed: i64 = connection
            .query_row("SELECT COUNT(*) FROM indexed_files", [], |row| row.get(0))
            .unwrap();
        assert_eq!(settings, 1, "settings must survive clearing history");
        assert_eq!(indexed, 1, "search index must survive clearing history");

        // Clearing an already-empty history is a harmless no-op.
        let again = clear_history_at(&path).unwrap();
        assert_eq!(again.batches_cleared, 0);
        assert_eq!(again.moves_cleared, 0);

        let _ = std::fs::remove_file(&path);
    }

    fn schema_version(connection: &Connection) -> i64 {
        connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    /// A database exactly as v0.1.0 created it: journal tables without the
    /// per-move status column, no search index, user_version never stamped.
    fn v010_fixture(path: &Path) {
        let connection = Connection::open(path).unwrap();
        connection
            .execute_batch(
                "
CREATE TABLE batches (
  id            TEXT PRIMARY KEY,
  created_at    TEXT NOT NULL,
  source_folder TEXT NOT NULL,
  model         TEXT NOT NULL,
  files_changed INTEGER NOT NULL,
  status        TEXT NOT NULL DEFAULT 'pending'
);
CREATE TABLE moves (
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
CREATE INDEX idx_moves_batch ON moves(batch_id);
CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO batches (id, created_at, source_folder, model, files_changed, status)
                 VALUES ('old-batch', '2026-01-01T00:00:00Z', '/tmp', 'rules', 1, 'applied')",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO moves (batch_id, original_path, new_path, suggested_name, target_folder, created_folders, moved_at)
                 VALUES ('old-batch', '/tmp/a.pdf', '/tmp/Documents/a.pdf', 'a.pdf', 'Documents', '[\"/tmp/Documents\"]', '2026-01-01T00:00:00Z')",
                [],
            )
            .unwrap();
    }

    #[test]
    fn migrates_a_v010_database_and_preserves_history() {
        let path = temp_db("migrate-v010");
        v010_fixture(&path);

        // Opening through the normal entry point runs the migration ladder.
        let connection = open_at(&path).unwrap();
        assert_eq!(schema_version(&connection), LATEST_SCHEMA_VERSION);

        // The status column now exists and old rows got the applied default.
        let status: String = connection
            .query_row(
                "SELECT status FROM moves WHERE original_path = '/tmp/a.pdf'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "applied");

        // The batch row survived, and journal operations work on the migrated
        // database as if it had always been current.
        let info = batch_info_at(&path, "old-batch").unwrap().unwrap();
        assert_eq!(info.status, "applied");
        record_pending_batch(
            &path,
            "new-batch",
            "/tmp",
            "rules",
            &[recorded("/tmp/b.pdf", "/tmp/Documents/b.pdf")],
        )
        .unwrap();
        assert_eq!(count_batch_moves(&path, "new-batch").unwrap(), 1);

        // The search index tables exist after migration.
        let indexed_tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
                 AND name IN ('indexed_files', 'files_fts')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(indexed_tables, 2);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn migration_is_idempotent_and_never_regresses() {
        let path = temp_db("migrate-idempotent");
        v010_fixture(&path);

        {
            let connection = open_at(&path).unwrap();
            assert_eq!(schema_version(&connection), LATEST_SCHEMA_VERSION);
        }
        // Reopen: no step runs again, the version stays put and data is intact.
        {
            let connection = open_at(&path).unwrap();
            assert_eq!(schema_version(&connection), LATEST_SCHEMA_VERSION);
            let moves: i64 = connection
                .query_row("SELECT COUNT(*) FROM moves", [], |row| row.get(0))
                .unwrap();
            assert_eq!(moves, 1);
        }

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_current_database_opened_by_an_older_binary_stamps_cleanly() {
        // Simulates a v0.2.x database: fully migrated shape but user_version
        // still 0 because older binaries never tracked it.
        let path = temp_db("migrate-unstamped");
        {
            let connection = Connection::open(&path).unwrap();
            connection
                .execute_batch(
                    "
CREATE TABLE batches (id TEXT PRIMARY KEY, created_at TEXT NOT NULL, source_folder TEXT NOT NULL, model TEXT NOT NULL, files_changed INTEGER NOT NULL, status TEXT NOT NULL DEFAULT 'pending');
CREATE TABLE moves (id INTEGER PRIMARY KEY AUTOINCREMENT, batch_id TEXT NOT NULL, original_path TEXT NOT NULL, new_path TEXT NOT NULL, suggested_name TEXT NOT NULL, target_folder TEXT NOT NULL, created_folders TEXT NOT NULL DEFAULT '[]', moved_at TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'pending', FOREIGN KEY(batch_id) REFERENCES batches(id));
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
",
                )
                .unwrap();
        }

        let connection = open_at(&path).unwrap();
        assert_eq!(schema_version(&connection), LATEST_SCHEMA_VERSION);

        // The pre-existing pending default is untouched — m2 must not ALTER a
        // table that already has the column.
        let default_sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'moves'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(default_sql.contains("DEFAULT 'pending'"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn fresh_database_opens_at_latest_schema_version() {
        let path = temp_db("migrate-fresh");
        let connection = open_at(&path).unwrap();
        assert_eq!(schema_version(&connection), LATEST_SCHEMA_VERSION);

        let journal_tables: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table'
                 AND name IN ('batches', 'moves', 'settings')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(journal_tables, 3);

        let _ = std::fs::remove_file(&path);
    }
}
