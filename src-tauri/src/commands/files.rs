//! Safe, reversible file execution backed by the local SQLite history.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use tauri::AppHandle;

use crate::{
    db::{self, RecordedMove},
    models::{ApplyChange, ApplyResult, HistoryRecord, UndoResult},
    util,
};

/// Resolve a target folder relative to the folder that contains the source
/// file (the picked folder for a top-level scan).
///
/// Relative targets are reduced to plain path components so values such as
/// `../../Windows` from a cloud model or a custom rule can never escape the
/// source folder. An absolute target is honoured as written.
fn resolve_target(source: &Path, target_folder: &str) -> PathBuf {
    let base = source.parent().unwrap_or(Path::new(""));
    let trimmed = target_folder.trim();
    if trimmed.is_empty() {
        return base.to_path_buf();
    }

    let normalized = util::normalize_separators(trimmed);
    let candidate = PathBuf::from(&normalized);
    if candidate.is_absolute() {
        return candidate;
    }

    let relative: PathBuf = candidate
        .components()
        .filter(|component| matches!(component, std::path::Component::Normal(_)))
        .collect();
    if relative.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(relative)
    }
}

/// Returns folders this operation created, deepest first, for undo cleanup.
fn create_dirs_tracking(directory: &Path) -> Result<Vec<String>, String> {
    if directory.as_os_str().is_empty() {
        return Ok(Vec::new());
    }

    let mut missing = Vec::new();
    let mut cursor = Some(directory);
    while let Some(path) = cursor {
        if path.as_os_str().is_empty() || path.exists() {
            break;
        }
        missing.push(path.to_path_buf());
        cursor = path.parent();
    }

    fs::create_dir_all(directory)
        .map_err(|error| format!("Could not create target folder: {error}"))?;
    Ok(missing
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect())
}

fn move_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Ok(()) = fs::rename(from, to) {
        return Ok(());
    }
    // Cross-volume moves need an explicit copy + delete.
    fs::copy(from, to).map_err(|error| format!("Could not copy file: {error}"))?;
    fs::remove_file(from).map_err(|error| format!("Could not remove source file: {error}"))?;
    Ok(())
}

/// Headless apply core. `database` is optional so unit tests can exercise the
/// move logic without touching SQLite; MCP always passes a real path.
pub fn apply_changes_with(
    database: Option<&Path>,
    batch_id: String,
    changes: Vec<ApplyChange>,
    model: String,
) -> Result<ApplyResult, String> {
    if changes.is_empty() {
        return Err("No changes were selected".to_string());
    }

    let mut recorded: Vec<RecordedMove> = Vec::new();
    let mut skipped = 0usize;

    for change in changes {
        let source = PathBuf::from(&change.original_path);
        if !source.is_file() {
            skipped += 1;
            continue;
        }

        let directory = resolve_target(&source, &change.target_folder);
        let created_folders = create_dirs_tracking(&directory)?;
        let filename = util::safe_filename(&change.suggested_name);
        let destination = util::unique_path(&directory, &filename);

        if let Err(error) = move_file(&source, &destination) {
            log::warn!("Skipping {}: {error}", source.display());
            skipped += 1;
            continue;
        }

        recorded.push(RecordedMove {
            original_path: source.to_string_lossy().into_owned(),
            new_path: destination.to_string_lossy().into_owned(),
            suggested_name: filename,
            target_folder: change.target_folder,
            created_folders,
        });
    }

    if recorded.is_empty() {
        return Err("None of the selected files could be moved".to_string());
    }

    let source_folder = Path::new(&recorded[0].original_path)
        .parent()
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .into_owned();
    if let Some(path) = database {
        db::record_batch_at(path, &batch_id, &source_folder, &model, &recorded)?;
    }

    Ok(ApplyResult {
        batch_id,
        files_changed: recorded.len(),
        skipped,
    })
}

#[tauri::command(async)]
pub fn apply_changes(
    app: AppHandle,
    batch_id: String,
    changes: Vec<ApplyChange>,
    model: String,
) -> Result<ApplyResult, String> {
    let path = db::database_path(&app)?;
    apply_changes_with(Some(&path), batch_id, changes, model)
}

#[tauri::command(async)]
pub fn undo_batch(app: AppHandle, batch_id: String) -> Result<UndoResult, String> {
    if !db::batch_exists_and_applied(&app, &batch_id)? {
        return Err("Batch not found or already rolled back".to_string());
    }

    let moves = db::batch_moves(&app, &batch_id)?;
    let mut files_restored = 0usize;
    let mut created_folders: HashSet<String> = HashSet::new();

    // Reverse order so nested folders can be removed after their contents.
    for (original_path, new_path, folders) in moves {
        let destination = PathBuf::from(&original_path);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Could not restore original folder: {error}"))?;
        }

        let source = PathBuf::from(&new_path);
        if source.exists() {
            let filename = destination
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("restored");
            let directory = destination.parent().unwrap_or(Path::new(""));
            let target = util::unique_path(directory, filename);
            move_file(&source, &target)?;
            files_restored += 1;
        }

        for folder in folders {
            created_folders.insert(folder);
        }
    }

    let mut folders: Vec<String> = created_folders.into_iter().collect();
    folders.sort_by(|left, right| right.len().cmp(&left.len()));
    let mut folders_removed = 0usize;
    for folder in folders {
        // remove_dir only succeeds for empty directories — never destroys data.
        if fs::remove_dir(&folder).is_ok() {
            folders_removed += 1;
        }
    }

    db::mark_rolled_back(&app, &batch_id)?;
    Ok(UndoResult {
        batch_id,
        files_restored,
        folders_removed,
    })
}

#[tauri::command(async)]
pub fn get_history(app: AppHandle) -> Result<Vec<HistoryRecord>, String> {
    db::history(&app)
}

#[tauri::command(async)]
pub fn get_database_path(app: AppHandle) -> Result<String, String> {
    Ok(db::database_path(&app)?
        .to_string_lossy()
        .into_owned())
}

/// Move explicitly selected duplicate copies to the OS Recycle Bin / Trash.
/// Only regular files are accepted; the original file is never included by the
/// frontend, and trashed items remain recoverable from the operating system.
#[tauri::command(async)]
pub fn move_duplicates_to_trash(paths: Vec<String>) -> Result<crate::models::TrashResult, String> {
    let mut moved = 0usize;
    let mut skipped = 0usize;

    for path in paths {
        let candidate = PathBuf::from(&path);
        if !candidate.is_file() {
            skipped += 1;
            continue;
        }
        match trash::delete(&candidate) {
            Ok(()) => moved += 1,
            Err(error) => {
                log::warn!("Could not move {} to trash: {error}", candidate.display());
                skipped += 1;
            }
        }
    }

    Ok(crate::models::TrashResult { moved, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_target_stays_inside_the_source_folder() {
        let source = Path::new("C:/Users/me/Downloads/scan_0042.pdf");
        let base = Path::new("C:/Users/me/Downloads");

        // Regression: the base used to be parent.parent(), which placed files
        // in a sibling folder such as C:/Users/me/Documents.
        assert_eq!(
            resolve_target(source, "Documents/Invoices"),
            base.join("Documents").join("Invoices")
        );
        assert_eq!(resolve_target(source, ""), base);

        // Traversal segments are dropped instead of climbing out of base.
        let sneaky = resolve_target(source, "../../Windows/System32");
        assert_eq!(sneaky, base.join("Windows").join("System32"));
        assert!(!sneaky.to_string_lossy().contains(".."));

        // Absolute destinations are still honoured as written.
        assert_eq!(
            resolve_target(source, "D:/Sorted"),
            Path::new("D:/Sorted")
        );
    }

    #[test]
    fn apply_moves_files_inside_the_scanned_folder() {
        let unique = format!(
            "tidylocal-apply-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(&root).unwrap();
        let source = root.join("scan_0042.pdf");
        fs::write(&source, b"INVOICE").unwrap();

        let result = apply_changes_with(
            None,
            "batch-test".into(),
            vec![ApplyChange {
                original_path: source.to_string_lossy().into_owned(),
                suggested_name: "2026-03-02 Invoice.pdf".into(),
                target_folder: "Documents/Invoices".into(),
            }],
            "rules".into(),
        )
        .unwrap();

        assert_eq!(result.files_changed, 1);
        assert!(!source.exists());
        assert!(root
            .join("Documents")
            .join("Invoices")
            .join("2026-03-02 Invoice.pdf")
            .is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
