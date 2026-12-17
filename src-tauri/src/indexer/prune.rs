use std::path::Path;

use rusqlite::{params, Connection};

use crate::error::TidyError;

use super::search::root_like_pattern;
use super::walk::is_regular_file;

pub(crate) fn count_indexed_under(
    connection: &Connection,
    root: &Path,
) -> Result<usize, TidyError> {
    let pattern = root_like_pattern(root);
    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM indexed_files WHERE path LIKE ?1 ESCAPE '\\'",
            params![pattern],
            |row| row.get(0),
        )
        .map_err(|error| {
            TidyError::other("index", format!("Could not count indexed files: {error}"))
        })?;
    Ok(count.max(0) as usize)
}

/// Drops rows under `root` whose files vanished since the last run so deleted
/// files never linger in search results.
pub(crate) fn prune_missing(connection: &Connection, root: &Path) -> Result<usize, TidyError> {
    let pattern = root_like_pattern(root);
    let rows: Vec<(i64, String)> = {
        let mut statement = connection
            .prepare("SELECT id, path FROM indexed_files WHERE path LIKE ?1 ESCAPE '\\'")
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect indexed files: {error}"))
            })?;
        let mapped = statement
            .query_map(params![pattern], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|error| {
                TidyError::other("index", format!("Could not inspect indexed files: {error}"))
            })?;
        let mut rows = Vec::new();
        for row in mapped {
            rows.push(row.map_err(|error| {
                TidyError::other("index", format!("Could not read indexed file: {error}"))
            })?);
        }
        rows
    };

    let mut removed = 0usize;
    for (id, path) in rows {
        if is_regular_file(Path::new(&path)) {
            continue;
        }
        connection
            .execute("DELETE FROM indexed_files WHERE id = ?1", params![id])
            .map_err(|error| {
                TidyError::other("index", format!("Could not prune indexed row: {error}"))
            })?;
        connection
            .execute("DELETE FROM files_fts WHERE rowid = ?1", params![id])
            .map_err(|error| {
                TidyError::other("index", format!("Could not prune search row: {error}"))
            })?;
        removed += 1;
    }
    Ok(removed)
}
