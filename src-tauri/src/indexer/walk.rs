use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use walkdir::WalkDir;

use crate::error::TidyError;

/// Hard cap on the number of files a single indexing run will visit.
pub(crate) const MAX_INDEX_FILES: usize = 5000;

/// Tracks databases with an indexing run in flight so two runs cannot race.
pub(crate) static ACTIVE_INDEXES: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

pub(crate) const SKIP_DIRECTORIES: &[&str] = &[
    "node_modules",
    "target",
    ".git",
    ".svn",
    "__pycache__",
    ".venv",
    "AppData",
    "System Volume Information",
    "$Recycle.Bin",
];

pub(crate) fn skip_directory_entry(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    name.starts_with('.') || SKIP_DIRECTORIES.contains(&name)
}

pub(crate) fn collect_paths(root: &Path, recursive: bool, limit: usize) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if recursive {
        for entry in WalkDir::new(root)
            .max_depth(8)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| entry.depth() == 0 || !skip_directory_entry(entry.path()))
        {
            if paths.len() >= limit {
                break;
            }
            if let Ok(entry) = entry {
                if entry.file_type().is_file() {
                    paths.push(entry.into_path());
                }
            }
        }
    } else if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            if paths.len() >= limit {
                break;
            }
            if entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false)
            {
                paths.push(entry.path());
            }
        }
    }
    paths.sort();
    paths
}

pub(crate) fn normalize_index_root(root: &Path) -> PathBuf {
    crate::util::canonical_approved_root(root).unwrap_or_else(|_| root.to_path_buf())
}

/// True only for a regular file that is not a symlink (never follows links).
pub(crate) fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_file())
        .unwrap_or(false)
}

/// Per-database single-flight guard: rejects a second indexing run while one
/// is already hashing/extracting/embedding for the same SQLite file.
pub(crate) struct IndexingGuard {
    key: PathBuf,
}

impl IndexingGuard {
    pub(crate) fn acquire(db_path: &Path) -> Result<Self, TidyError> {
        let key = fs::canonicalize(db_path).unwrap_or_else(|_| db_path.to_path_buf());
        let active = ACTIVE_INDEXES.get_or_init(|| Mutex::new(HashSet::new()));
        let mut active = active
            .lock()
            .map_err(|_| TidyError::other("index", "Index lock is poisoned"))?;
        if !active.insert(key.clone()) {
            return Err(TidyError::other(
                "index",
                "An indexing run is already in progress for this database",
            ));
        }
        Ok(Self { key })
    }
}

impl Drop for IndexingGuard {
    fn drop(&mut self) {
        if let Some(active) = ACTIVE_INDEXES.get() {
            if let Ok(mut active) = active.lock() {
                active.remove(&self.key);
            }
        }
    }
}
