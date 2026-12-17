//! Safe, reversible file execution backed by the local SQLite history.
//!
//! Every entry point requires an explicit approved root. Destinations are
//! validated by [`util::resolve_safe_target`] (relative-only, canonical and
//! symlink-free) and batches are journalled as `pending` before any file is
//! touched, so a crash or DB error can never orphan a move.

use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Emitter};

use crate::{
    db::{self, RecordedMove, StoredMove},
    error::TidyError,
    models::{
        ApplyChange, ApplyOutcome, ApplyResult, ClearHistoryResult, FileProgressEvent,
        HistoryRecord, TrashResult, UndoOutcome, UndoResult,
    },
    util,
};

/// Returns folders this operation created, deepest first, for undo cleanup.
fn create_dirs_tracking(directory: &Path) -> Result<Vec<String>, TidyError> {
    if directory.as_os_str().is_empty() {
        return Ok(Vec::new());
    }

    let mut missing = Vec::new();
    let mut cursor = Some(directory);
    while let Some(path) = cursor {
        if path.as_os_str().is_empty() || fs::symlink_metadata(path).is_ok() {
            break;
        }
        missing.push(path.to_path_buf());
        cursor = path.parent();
    }

    fs::create_dir_all(directory).map_err(|error| {
        TidyError::other("files", format!("Could not create target folder: {error}"))
    })?;
    Ok(missing
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect())
}

fn is_cross_device(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    if error.raw_os_error() == Some(18) {
        // EXDEV
        return true;
    }
    #[cfg(windows)]
    if error.raw_os_error() == Some(17) {
        // ERROR_NOT_SAME_DEVICE
        return true;
    }
    let _ = error;
    false
}

/// Cross-volume move: copy to a temporary sibling file, verify the exact byte
/// size, flush it, publish without overwriting an existing destination, and
/// only then remove the source. Cleans up its temporary file on every failure.
pub(crate) fn copy_verify_publish(from: &Path, to: &Path) -> Result<(), TidyError> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(TidyError::other(
            "files",
            format!("Destination already exists: {}", to.display()),
        ));
    }
    let parent = to
        .parent()
        .ok_or_else(|| TidyError::other("files", "Destination has no parent folder"))?;
    let file_name = to
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| TidyError::other("files", "Destination has no file name"))?;
    let temporary = parent.join(format!(
        ".{}.{}.tidylocal.tmp",
        file_name,
        uuid::Uuid::new_v4()
    ));

    let result = (|| -> Result<(), TidyError> {
        let metadata = fs::metadata(from).map_err(|error| {
            TidyError::other("files", format!("Could not read source metadata: {error}"))
        })?;
        let expected_size = metadata.len();

        let mut source = fs::File::open(from).map_err(|error| {
            TidyError::other("files", format!("Could not open source file: {error}"))
        })?;
        let mut temp = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| {
                TidyError::other("files", format!("Could not create temporary copy: {error}"))
            })?;
        let copied = std::io::copy(&mut source, &mut temp)
            .map_err(|error| TidyError::other("files", format!("Could not copy file: {error}")))?;
        if copied != expected_size {
            return Err(TidyError::other(
                "files",
                format!("Copy size mismatch: expected {expected_size} bytes, copied {copied}"),
            ));
        }
        temp.sync_all().map_err(|error| {
            TidyError::other("files", format!("Could not flush temporary copy: {error}"))
        })?;
        drop(temp);

        let written = fs::metadata(&temporary)
            .map_err(|error| {
                TidyError::other("files", format!("Could not verify temporary copy: {error}"))
            })?
            .len();
        if written != expected_size {
            return Err(TidyError::other(
                "files",
                format!(
                    "Temporary copy size mismatch: expected {expected_size} bytes, found {written}"
                ),
            ));
        }

        // Publish without ever overwriting an existing destination. `hard_link`
        // is atomic and fails with AlreadyExists; volumes without hard links
        // fall back to rename after an explicit existence check.
        match fs::hard_link(&temporary, to) {
            Ok(()) => {
                let _ = fs::remove_file(&temporary);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(TidyError::other(
                    "files",
                    format!("Destination already exists: {}", to.display()),
                ));
            }
            Err(_) => {
                if fs::symlink_metadata(to).is_ok() {
                    return Err(TidyError::other(
                        "files",
                        format!("Destination already exists: {}", to.display()),
                    ));
                }
                fs::rename(&temporary, to).map_err(|error| {
                    TidyError::other("files", format!("Could not publish copied file: {error}"))
                })?;
            }
        }

        // Best-effort modification-time preservation.
        if let Ok(modified) = metadata.modified() {
            if let Ok(file) = fs::OpenOptions::new().write(true).open(to) {
                let _ = file.set_modified(modified);
            }
        }

        // Remove the source only after the destination is published and flushed.
        if let Err(error) = fs::remove_file(from) {
            let _ = fs::remove_file(to);
            return Err(TidyError::other(
                "files",
                format!("Could not remove source file after copy: {error}"),
            ));
        }
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn move_file(from: &Path, to: &Path) -> Result<(), TidyError> {
    // Never clobber an existing destination (Unix rename would silently overwrite).
    if fs::symlink_metadata(to).is_ok() {
        return Err(TidyError::other(
            "files",
            format!("Destination already exists: {}", to.display()),
        ));
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(error) if is_cross_device(&error) => copy_verify_publish(from, to),
        Err(error) => Err(TidyError::other(
            "files",
            format!("Could not move file: {error}"),
        )),
    }
}

struct PlannedMove {
    original_path: String,
    /// Exact path string the caller supplied, echoed back in per-file outcomes.
    client_path: String,
    new_path: String,
    suggested_name: String,
    target_folder: String,
    created_folders: Vec<String>,
    source: PathBuf,
    destination: PathBuf,
}

/// Headless apply core. `database` is optional so unit tests can exercise the
/// move logic without SQLite; MCP always passes a real path. `approved_root`
/// is the folder the user (or MCP caller) explicitly authorised: both sources
/// and destinations must stay inside it.
pub fn apply_changes_with(
    database: Option<&Path>,
    approved_root: &Path,
    batch_id: String,
    changes: Vec<ApplyChange>,
    model: String,
) -> Result<ApplyResult, TidyError> {
    apply_changes_with_progress(database, approved_root, batch_id, changes, model, None)
}

/// Progress callback receives (completed, total) per processed change.
pub fn apply_changes_with_progress(
    database: Option<&Path>,
    approved_root: &Path,
    batch_id: String,
    changes: Vec<ApplyChange>,
    model: String,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<ApplyResult, TidyError> {
    let total = changes.len();
    if let Some(callback) = on_progress {
        callback(0, total);
    }
    if changes.is_empty() {
        return Err(TidyError::other("files", "No changes were selected"));
    }
    if batch_id.trim().is_empty() {
        return Err(TidyError::other("files", "Batch id is required"));
    }

    let canonical_root = util::canonical_approved_root(approved_root)?;
    let mut planned: Vec<PlannedMove> = Vec::new();
    let mut planned_destinations: HashSet<PathBuf> = HashSet::new();
    let mut skipped = 0usize;
    let mut outcomes: Vec<ApplyOutcome> = Vec::new();
    let mut unchanged = 0usize;

    for (processed, change) in changes.into_iter().enumerate() {
        if let Some(callback) = on_progress {
            callback(processed + 1, total);
        }
        let source_input = PathBuf::from(&change.original_path);
        let outcome =
            |status: &str, new_path: Option<String>, message: Option<String>| ApplyOutcome {
                original_path: change.original_path.clone(),
                new_path,
                status: status.to_string(),
                message,
            };
        let destination = match util::resolve_safe_target(
            &canonical_root,
            &source_input,
            &change.target_folder,
            &change.suggested_name,
        ) {
            Ok(destination) => destination,
            Err(error) => {
                tracing::warn!("Skipping {}: {error}", change.original_path);
                skipped += 1;
                outcomes.push(outcome("skipped", None, Some(error.to_string())));
                continue;
            }
        };
        let canonical_source =
            match util::resolve_existing_within_root(&canonical_root, &source_input) {
                Ok(source) => source,
                Err(error) => {
                    tracing::warn!("Skipping {}: {error}", change.original_path);
                    skipped += 1;
                    outcomes.push(outcome("skipped", None, Some(error.to_string())));
                    continue;
                }
            };

        // Source == destination: nothing to move or rename. Report it as
        // `unchanged` instead of silently renaming to `name_1.ext`.
        if destination == canonical_source {
            unchanged += 1;
            outcomes.push(outcome(
                "unchanged",
                Some(change.original_path.clone()),
                Some("Same folder and name — nothing to change".to_string()),
            ));
            continue;
        }

        let directory = destination
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| canonical_root.clone());
        let created_folders = match create_dirs_tracking(&directory) {
            Ok(folders) => folders,
            Err(error) => {
                tracing::warn!("Skipping {}: {error}", change.original_path);
                skipped += 1;
                outcomes.push(outcome("skipped", None, Some(error.to_string())));
                continue;
            }
        };

        // Guard against two planned changes resolving to the same new path
        // before either has been written to disk.
        let mut destination = destination;
        if planned_destinations.contains(&destination) {
            let filename = destination
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("untitled")
                .to_string();
            let name = util::collision_safe_name(&filename, |candidate| {
                planned_destinations.contains(&directory.join(candidate))
                    || fs::symlink_metadata(directory.join(candidate)).is_ok()
            });
            destination = directory.join(name);
        }
        planned_destinations.insert(destination.clone());
        // Tell the watcher to ignore the destination it is about to create,
        // so its own output never feeds back into Watch Mode.
        crate::commands::watch::record_recent_moves(std::iter::once(destination.clone()));

        let filename = destination
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("untitled")
            .to_string();
        planned.push(PlannedMove {
            original_path: canonical_source.to_string_lossy().into_owned(),
            client_path: change.original_path.clone(),
            new_path: destination.to_string_lossy().into_owned(),
            suggested_name: filename,
            target_folder: change.target_folder,
            created_folders,
            source: canonical_source,
            destination,
        });
    }

    if planned.is_empty() {
        if unchanged > 0 {
            // Every requested row was already at its destination.
            return Ok(ApplyResult {
                batch_id,
                files_changed: 0,
                skipped,
                status: "unchanged".to_string(),
                outcomes,
            });
        }
        return Err(TidyError::other(
            "files",
            "None of the selected files could be moved",
        ));
    }

    // Journal the whole batch as pending BEFORE touching the filesystem.
    if let Some(database_path) = database {
        let records: Vec<RecordedMove> = planned
            .iter()
            .map(|item| RecordedMove {
                original_path: item.original_path.clone(),
                new_path: item.new_path.clone(),
                suggested_name: item.suggested_name.clone(),
                target_folder: item.target_folder.clone(),
                created_folders: item.created_folders.clone(),
            })
            .collect();
        db::record_pending_batch(
            database_path,
            &batch_id,
            &canonical_root.to_string_lossy(),
            &model,
            &records,
        )?;
    }

    let mut moved = 0usize;
    let mut failed = 0usize;
    for item in &planned {
        match move_file(&item.source, &item.destination) {
            Ok(()) => {
                moved += 1;
                outcomes.push(ApplyOutcome {
                    original_path: item.client_path.clone(),
                    new_path: Some(item.new_path.clone()),
                    status: "applied".to_string(),
                    message: None,
                });
                if let Some(database_path) = database {
                    if let Err(error) = db::update_move_status(
                        database_path,
                        &batch_id,
                        &item.original_path,
                        "applied",
                        &item.created_folders,
                    ) {
                        tracing::error!(
                            "Moved {} but could not update journal: {error}",
                            item.original_path
                        );
                    }
                }
            }
            Err(error) => {
                tracing::warn!("Skipping {}: {error}", item.source.display());
                failed += 1;
                outcomes.push(ApplyOutcome {
                    original_path: item.client_path.clone(),
                    new_path: None,
                    status: "failed".to_string(),
                    message: Some(error.to_string()),
                });
                if let Some(database_path) = database {
                    let _ = db::update_move_status(
                        database_path,
                        &batch_id,
                        &item.original_path,
                        "failed",
                        &item.created_folders,
                    );
                }
            }
        }
    }

    if moved == 0 {
        if let Some(database_path) = database {
            let _ = db::finalize_batch(database_path, &batch_id, "failed", 0);
        }
        return Err(TidyError::other(
            "files",
            "None of the selected files could be moved",
        ));
    }

    let status = match database {
        Some(database_path) => {
            // Count the whole batch (a reused Watch session batch may already
            // contain earlier applied/failed moves).
            let applied_total =
                db::count_moves_with_status(database_path, &batch_id, "applied")? as usize;
            let total_moves = db::count_batch_moves(database_path, &batch_id)? as usize;
            let status = if applied_total == 0 {
                "failed"
            } else if applied_total < total_moves || skipped > 0 {
                "partial"
            } else {
                "applied"
            };
            db::finalize_batch(database_path, &batch_id, status, applied_total)?;
            status.to_string()
        }
        None => {
            if failed > 0 {
                "partial".to_string()
            } else {
                "applied".to_string()
            }
        }
    };

    Ok(ApplyResult {
        batch_id,
        files_changed: moved,
        skipped: skipped + failed,
        status,
        outcomes,
    })
}

#[tauri::command]
pub async fn apply_changes(
    app: AppHandle,
    root: String,
    batch_id: String,
    changes: Vec<ApplyChange>,
    model: String,
) -> Result<ApplyResult, String> {
    if root.trim().is_empty() {
        return Err(TidyError::other("files", "An approved source folder is required").into());
    }
    // File moves and trash are blocking I/O: keep them off the async runtime.
    tauri::async_runtime::spawn_blocking(move || {
        let path = db::database_path(&app).map_err(String::from)?;
        let total = changes.len();
        apply_changes_with_progress(
            Some(&path),
            Path::new(&root),
            batch_id,
            changes,
            model,
            Some(&|completed: usize, _total: usize| {
                let _ = app.emit(
                    "tidylocal://apply-progress",
                    FileProgressEvent {
                        completed,
                        total,
                        stage: "apply".to_string(),
                    },
                );
            }),
        )
        .map_err(String::from)
    })
    .await
    .map_err(|error| TidyError::other("files", format!("Apply task failed: {error}")))?
}

fn remove_empty_tracked_folders(canonical_root: &Path, folders: &BTreeSet<String>) -> usize {
    let root_text = canonical_root.to_string_lossy().into_owned();
    let mut sorted: Vec<&String> = folders.iter().collect();
    sorted.sort_by_key(|left| std::cmp::Reverse(left.len()));
    let mut removed = 0usize;
    for folder in sorted {
        if !util::path_within(&root_text, folder) {
            continue;
        }
        let path = Path::new(folder);
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            continue;
        }
        let canonical = match fs::canonicalize(path) {
            Ok(canonical) => util::strip_verbatim_prefix(canonical),
            Err(_) => continue,
        };
        if !canonical.starts_with(canonical_root) {
            continue;
        }
        // remove_dir only succeeds for empty directories — never destroys data.
        if fs::remove_dir(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn restore_one(
    database: &Path,
    batch_id: &str,
    canonical_root: &Path,
    movement: &StoredMove,
    folders_to_remove: &mut BTreeSet<String>,
) -> UndoOutcome {
    let source = PathBuf::from(&movement.new_path);
    let original = PathBuf::from(&movement.original_path);

    let outcome = |status: &str, message: Option<String>| UndoOutcome {
        original_path: movement.original_path.clone(),
        new_path: movement.new_path.clone(),
        status: status.to_string(),
        message,
    };

    let source_metadata = match fs::symlink_metadata(&source) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if fs::symlink_metadata(&original).is_ok() {
                let _ = db::update_move_status(
                    database,
                    batch_id,
                    &movement.original_path,
                    "restored",
                    &movement.created_folders,
                );
                return outcome(
                    "already-restored",
                    Some("File is already back at its original location".to_string()),
                );
            }
            let _ = db::update_move_status(
                database,
                batch_id,
                &movement.original_path,
                "missing",
                &movement.created_folders,
            );
            return outcome(
                "missing",
                Some("File no longer exists at the moved location".to_string()),
            );
        }
        Err(error) => {
            return outcome(
                "failed",
                Some(format!("Could not inspect moved file: {error}")),
            );
        }
    };
    if source_metadata.file_type().is_symlink() || !source_metadata.is_file() {
        return outcome(
            "failed",
            Some("Refusing to restore a symlink or non-regular file".to_string()),
        );
    }
    if let Err(error) = util::resolve_existing_within_root(canonical_root, &source) {
        return outcome("failed", Some(error.to_string()));
    }

    // Never overwrite a file that now occupies the original path; report the
    // conflict instead of silently renaming to `name_1.ext`.
    if fs::symlink_metadata(&original).is_ok() {
        return outcome(
            "conflict",
            Some("Original path is already occupied by another file".to_string()),
        );
    }

    let destination = match util::resolve_restore_destination(canonical_root, &original) {
        Ok(destination) => destination,
        Err(error) => return outcome("failed", Some(error.to_string())),
    };
    if let Some(parent) = destination.parent() {
        if let Err(error) = fs::create_dir_all(parent) {
            return outcome(
                "failed",
                Some(format!("Could not restore original folder: {error}")),
            );
        }
    }

    // Restoring a file back into a watched folder must not make Watch Mode
    // pick it up again as a newly arrived download.
    crate::commands::watch::record_recent_moves(std::iter::once(destination.clone()));
    match move_file(&source, &destination) {
        Ok(()) => {
            let _ = db::update_move_status(
                database,
                batch_id,
                &movement.original_path,
                "restored",
                &movement.created_folders,
            );
            for folder in &movement.created_folders {
                folders_to_remove.insert(folder.clone());
            }
            outcome("restored", None)
        }
        Err(error) => outcome("failed", Some(error.to_string())),
    }
}

/// Undo a batch from an explicit database path. Returns per-file outcomes and
/// updates both move rows and the batch status accurately, enabling retries
/// after conflicts are resolved.
/// Test-only delegate; production callers use [`undo_batch_with_progress`].
#[cfg(test)]
pub fn undo_batch_with(database: &Path, batch_id: &str) -> Result<UndoResult, TidyError> {
    undo_batch_with_progress(database, batch_id, None)
}

/// Progress callback receives (completed, total) per processed movement.
pub fn undo_batch_with_progress(
    database: &Path,
    batch_id: &str,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<UndoResult, TidyError> {
    let batch = db::batch_info_at(database, batch_id)?
        .ok_or_else(|| TidyError::other("files", "Batch not found or already rolled back"))?;
    if batch.status != "applied" && batch.status != "partial" {
        return Err(TidyError::other(
            "files",
            "Batch not found or already rolled back",
        ));
    }

    let canonical_root =
        util::canonical_approved_root(Path::new(&batch.source_folder)).map_err(|error| {
            TidyError::other(
                "files",
                format!("Source folder is no longer available: {error}"),
            )
        })?;
    let movements = db::batch_moves_with_status(database, batch_id)?;

    let mut outcomes: Vec<UndoOutcome> = Vec::new();
    let mut files_restored = 0usize;
    let mut already_restored = 0usize;
    let mut conflicts = 0usize;
    let mut failed = 0usize;
    let mut folders_to_remove: BTreeSet<String> = BTreeSet::new();

    let total: usize = movements
        .iter()
        .filter(|movement| movement.status == "applied")
        .count();
    if let Some(callback) = on_progress {
        callback(0, total);
    }

    for movement in &movements {
        if movement.status != "applied" {
            continue;
        }
        let outcome = restore_one(
            database,
            batch_id,
            &canonical_root,
            movement,
            &mut folders_to_remove,
        );
        match outcome.status.as_str() {
            "restored" => files_restored += 1,
            "already-restored" => already_restored += 1,
            "conflict" => conflicts += 1,
            _ => failed += 1,
        }
        outcomes.push(outcome);
        if let Some(callback) = on_progress {
            callback(outcomes.len(), total);
        }
    }

    let remaining_applied = db::count_moves_with_status(database, batch_id, "applied")?;
    let status = if remaining_applied == 0 {
        "rolled-back".to_string()
    } else if files_restored + already_restored > 0 {
        "partial".to_string()
    } else {
        batch.status.clone()
    };
    if status != batch.status {
        db::set_batch_status(database, batch_id, &status)?;
    }

    let folders_removed = remove_empty_tracked_folders(&canonical_root, &folders_to_remove);

    Ok(UndoResult {
        batch_id: batch_id.to_string(),
        files_restored,
        folders_removed,
        conflicts,
        failed,
        already_restored,
        status,
        outcomes,
    })
}

#[tauri::command]
pub async fn undo_batch(app: AppHandle, batch_id: String) -> Result<UndoResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = db::database_path(&app).map_err(String::from)?;
        let total = db::batch_moves_with_status(&path, &batch_id)
            .map(|moves| {
                moves
                    .iter()
                    .filter(|movement| movement.status == "applied")
                    .count()
            })
            .unwrap_or(0);
        undo_batch_with_progress(
            &path,
            &batch_id,
            Some(&|completed: usize, _total: usize| {
                let _ = app.emit(
                    "tidylocal://undo-progress",
                    FileProgressEvent {
                        completed,
                        total,
                        stage: "undo".to_string(),
                    },
                );
            }),
        )
        .map_err(String::from)
    })
    .await
    .map_err(|error| TidyError::other("files", format!("Undo task failed: {error}")))?
}

#[tauri::command]
pub async fn get_history(app: AppHandle) -> Result<Vec<HistoryRecord>, String> {
    tauri::async_runtime::spawn_blocking(move || db::history(&app).map_err(String::from))
        .await
        .map_err(|error| TidyError::other("files", format!("History task failed: {error}")))?
}

#[tauri::command]
pub async fn get_database_path(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        db::database_path(&app)
            .map(|path| path.to_string_lossy().into_owned())
            .map_err(String::from)
    })
    .await
    .map_err(|error| {
        TidyError::other("files", format!("Could not resolve database path: {error}"))
    })?
}

/// Clear the local undo journal (batches + move entries). Only history rows
/// are deleted — no file or folder on disk is touched, and the search index
/// is preserved.
#[tauri::command]
pub async fn clear_history(app: AppHandle) -> Result<ClearHistoryResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = db::database_path(&app).map_err(String::from)?;
        db::clear_history_at(&path).map_err(String::from)
    })
    .await
    .map_err(|error| TidyError::other("files", format!("Clear task failed: {error}")))?
}

/// Move explicitly selected duplicate copies inside `root` to the OS Recycle
/// Bin / Trash. Only regular non-symlink files strictly inside the approved
/// folder are accepted.
#[tauri::command]
pub async fn move_duplicates_to_trash(
    app: AppHandle,
    root: String,
    paths: Vec<String>,
) -> Result<TrashResult, String> {
    if root.trim().is_empty() {
        return Err(TidyError::other("files", "An approved source folder is required").into());
    }
    let total = paths.len();
    // Trash calls are blocking OS operations: keep them off the async runtime.
    tauri::async_runtime::spawn_blocking(move || {
        move_duplicates_to_trash_inner(
            root,
            paths,
            Some(&|completed: usize, _total: usize| {
                let _ = app.emit(
                    "tidylocal://trash-progress",
                    FileProgressEvent {
                        completed,
                        total,
                        stage: "trash".to_string(),
                    },
                );
            }),
        )
        .map_err(String::from)
    })
    .await
    .map_err(|error| TidyError::other("files", format!("Trash task failed: {error}")))?
}

fn move_duplicates_to_trash_inner(
    root: String,
    paths: Vec<String>,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<TrashResult, TidyError> {
    let canonical_root = util::canonical_approved_root(Path::new(&root))?;
    let mut moved = 0usize;
    let mut skipped = 0usize;
    let total = paths.len();

    for (processed, path) in paths.into_iter().enumerate() {
        if let Some(callback) = on_progress {
            callback(processed + 1, total);
        }
        let candidate = PathBuf::from(&path);
        let safe_candidate = match util::resolve_existing_within_root(&canonical_root, &candidate) {
            Ok(candidate) => candidate,
            Err(error) => {
                tracing::warn!("Skipping trash request {}: {error}", candidate.display());
                skipped += 1;
                continue;
            }
        };
        match trash::delete(&safe_candidate) {
            Ok(()) => moved += 1,
            Err(error) => {
                tracing::warn!(
                    "Could not move {} to trash: {error}",
                    safe_candidate.display()
                );
                skipped += 1;
            }
        }
    }

    Ok(TrashResult { moved, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ApplyChange;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        let unique = format!(
            "tidylocal-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn change(original: &Path, name: &str, folder: &str) -> ApplyChange {
        ApplyChange {
            original_path: original.to_string_lossy().into_owned(),
            suggested_name: name.to_string(),
            target_folder: folder.to_string(),
        }
    }

    #[test]
    fn apply_moves_files_inside_the_approved_folder() {
        let root = temp_root("apply");
        let source = root.join("scan_0042.pdf");
        fs::write(&source, b"INVOICE").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-test".into(),
            vec![change(
                &source,
                "2026-03-02 Invoice.pdf",
                "Documents/Invoices",
            )],
            "rules".into(),
        )
        .unwrap();

        assert_eq!(result.files_changed, 1);
        assert_eq!(result.status, "applied");
        assert!(!source.exists());
        assert!(root
            .join("Documents")
            .join("Invoices")
            .join("2026-03-02 Invoice.pdf")
            .is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_reports_per_file_outcomes_and_leaves_unchanged_rows_in_place() {
        let root = temp_root("outcomes");
        let organized = root.join("Organized");
        fs::create_dir_all(&organized).unwrap();
        let already = organized.join("Report.pdf");
        fs::write(&already, b"REPORT").unwrap();
        let source = root.join("scan_0007.pdf");
        fs::write(&source, b"INVOICE").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-outcomes".into(),
            vec![
                change(&already, "Report.pdf", "Organized"),
                change(&source, "Invoice.pdf", "Documents"),
            ],
            "rules".into(),
        )
        .unwrap();

        assert_eq!(result.files_changed, 1);
        assert_eq!(result.skipped, 0);
        assert_eq!(result.outcomes.len(), 2);

        let unchanged = result
            .outcomes
            .iter()
            .find(|outcome| outcome.original_path.ends_with("Report.pdf"))
            .expect("unchanged outcome");
        assert_eq!(unchanged.status, "unchanged");
        assert!(unchanged
            .new_path
            .as_deref()
            .unwrap()
            .ends_with("Report.pdf"));
        assert!(unchanged.message.is_some());

        let applied = result
            .outcomes
            .iter()
            .find(|outcome| outcome.original_path.ends_with("scan_0007.pdf"))
            .expect("applied outcome");
        assert_eq!(applied.status, "applied");
        assert!(applied
            .new_path
            .as_deref()
            .unwrap()
            .ends_with("Invoice.pdf"));

        assert!(already.is_file(), "no-op source must stay put");
        assert!(!organized.join("Report_1.pdf").exists());
        assert!(root.join("Documents").join("Invoice.pdf").is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_all_unchanged_selects_nothing_and_never_renames_to_dot_one() {
        let root = temp_root("noop");
        let source = root.join("notes.txt");
        fs::write(&source, b"hello").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-noop".into(),
            vec![change(&source, "notes.txt", "")],
            "rules".into(),
        )
        .unwrap();

        assert_eq!(result.files_changed, 0);
        assert_eq!(result.status, "unchanged");
        assert_eq!(result.outcomes.len(), 1);
        assert_eq!(result.outcomes[0].status, "unchanged");
        assert!(source.is_file());
        assert!(!root.join("notes_1.txt").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_rejects_traversal_and_absolute_destinations() {
        let root = temp_root("traversal");
        let outside = temp_root("outside");
        let source = root.join("secret.pdf");
        fs::write(&source, b"DATA").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-traversal".into(),
            vec![
                change(&source, "a.pdf", "../outside"),
                change(&source, "b.pdf", outside.to_string_lossy().as_ref()),
                change(&source, "c.pdf", "D:/Sorted"),
            ],
            "rules".into(),
        );
        assert!(result.is_err());
        assert!(source.exists(), "source must not move on rejected targets");
        assert!(!outside.join("a.pdf").exists());
        assert!(!outside.join("b.pdf").exists());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn apply_refuses_sources_outside_the_approved_root() {
        let root = temp_root("root");
        let outside = temp_root("outsideroot");
        let source = outside.join("invoice.pdf");
        fs::write(&source, b"DATA").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-outside".into(),
            vec![change(&source, "invoice.pdf", "Documents")],
            "rules".into(),
        );
        assert!(result.is_err());
        assert!(source.exists());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn apply_refuses_extension_changing_suggested_names() {
        let root = temp_root("ext");
        let source = root.join("invoice.pdf");
        fs::write(&source, b"DATA").unwrap();

        let result = apply_changes_with(
            None,
            &root,
            "batch-ext".into(),
            vec![change(&source, "invoice.lnk", "Documents")],
            "rules".into(),
        );
        assert!(result.is_err());
        assert!(source.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn collision_cross_volume_copy_verifies_and_never_overwrites() {
        let root = temp_root("copy");
        let source = root.join("source.txt");
        fs::write(&source, b"payload-bytes").unwrap();
        let destination = root.join("published.txt");

        copy_verify_publish(&source, &destination).unwrap();
        assert!(!source.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"payload-bytes");
        // No temporary sibling files remain.
        let leftovers: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".tidylocal.tmp")
            })
            .collect();
        assert!(leftovers.is_empty());

        // Existing destination must never be overwritten and the source kept.
        let second = root.join("second.txt");
        fs::write(&second, b"new-data").unwrap();
        let error = copy_verify_publish(&second, &destination).unwrap_err();
        assert!(error.to_string().contains("already exists"));
        assert_eq!(fs::read(&destination).unwrap(), b"payload-bytes");
        assert!(second.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pending_batch_is_journalled_then_finalised() {
        let root = temp_root("journal");
        let db_dir = temp_root("journaldb");
        let db_path = db_dir.join("history.db");
        let source = root.join("report.pdf");
        fs::write(&source, b"REPORT").unwrap();

        let result = apply_changes_with(
            Some(&db_path),
            &root,
            "batch-journal".into(),
            vec![change(
                &source,
                "2026-03-02 Report.pdf",
                "Documents/Reports",
            )],
            "rules".into(),
        )
        .unwrap();
        assert_eq!(result.files_changed, 1);

        let batch = db::batch_info_at(&db_path, "batch-journal")
            .unwrap()
            .unwrap();
        assert_eq!(batch.status, "applied");
        let moves = db::batch_moves_with_status(&db_path, "batch-journal").unwrap();
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].status, "applied");

        let history = db::history_at(&db_path).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].status, "applied");
        assert_eq!(history[0].entries.len(), 1);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn reconciliation_finishes_a_crash_between_move_and_journal_update() {
        let root = temp_root("reconcile");
        let db_dir = temp_root("reconciledb");
        let db_path = db_dir.join("history.db");
        let source = root.join("notes.txt");
        fs::write(&source, b"NOTES").unwrap();
        let destination = root.join("Documents").join("Notes.txt");
        fs::create_dir_all(destination.parent().unwrap()).unwrap();

        db::record_pending_batch(
            &db_path,
            "batch-crash",
            &root.to_string_lossy(),
            "rules",
            &[RecordedMove {
                original_path: source.to_string_lossy().into_owned(),
                new_path: destination.to_string_lossy().into_owned(),
                suggested_name: "Notes.txt".into(),
                target_folder: "Documents".into(),
                created_folders: vec![root.join("Documents").to_string_lossy().into_owned()],
            }],
        )
        .unwrap();
        assert_eq!(
            db::batch_info_at(&db_path, "batch-crash")
                .unwrap()
                .unwrap()
                .status,
            "pending"
        );

        // Simulate the crash happening after the file was moved on disk.
        fs::rename(&source, &destination).unwrap();
        let reconciled = db::reconcile_pending_batches(&db_path).unwrap();
        assert_eq!(reconciled, 1);

        let batch = db::batch_info_at(&db_path, "batch-crash").unwrap().unwrap();
        assert_eq!(batch.status, "applied");
        let moves = db::batch_moves_with_status(&db_path, "batch-crash").unwrap();
        assert_eq!(moves[0].status, "applied");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn undo_reports_conflicts_and_can_be_retried() {
        let root = temp_root("undo");
        let db_dir = temp_root("undodb");
        let db_path = db_dir.join("history.db");
        let source = root.join("scan_0042.pdf");
        fs::write(&source, b"ORIGINAL").unwrap();

        apply_changes_with(
            Some(&db_path),
            &root,
            "batch-undo".into(),
            vec![change(&source, "Invoice.pdf", "Documents")],
            "rules".into(),
        )
        .unwrap();
        let moved_to = root.join("Documents").join("Invoice.pdf");
        assert!(moved_to.is_file());

        // Something else now occupies the original path: undo must report a
        // conflict and keep both files intact (no silent `_1` rename).
        let conflict_file = root.join("Invoice_1.pdf");
        fs::write(&source, b"NEW FILE").unwrap();
        let result = undo_batch_with(&db_path, "batch-undo").unwrap();
        assert_eq!(result.conflicts, 1);
        assert_eq!(result.files_restored, 0);
        assert_eq!(result.outcomes.len(), 1);
        assert_eq!(result.outcomes[0].status, "conflict");
        assert_eq!(result.status, "applied");
        assert!(moved_to.is_file());
        assert_eq!(fs::read(&source).unwrap(), b"NEW FILE");
        assert!(!conflict_file.exists());

        // Once the conflict is cleared, retrying undo succeeds and removes the
        // empty folder created by the batch.
        fs::remove_file(&source).unwrap();
        let result = undo_batch_with(&db_path, "batch-undo").unwrap();
        assert_eq!(result.conflicts, 0);
        assert_eq!(result.files_restored, 1);
        assert_eq!(result.status, "rolled-back");
        assert!(source.is_file());
        assert!(!moved_to.exists());
        assert!(!root.join("Documents").exists());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn undo_marks_batch_partial_when_some_entries_remain() {
        let root = temp_root("undopartial");
        let db_dir = temp_root("undopartialdb");
        let db_path = db_dir.join("history.db");
        let first = root.join("a.pdf");
        let second = root.join("b.pdf");
        fs::write(&first, b"A").unwrap();
        fs::write(&second, b"B").unwrap();

        apply_changes_with(
            Some(&db_path),
            &root,
            "batch-partial".into(),
            vec![
                change(&first, "a.pdf", "Docs"),
                change(&second, "b.pdf", "Docs"),
            ],
            "rules".into(),
        )
        .unwrap();

        // Block one original path only.
        fs::write(&first, b"BLOCK").unwrap();
        let result = undo_batch_with(&db_path, "batch-partial").unwrap();
        assert_eq!(result.files_restored, 1);
        assert_eq!(result.conflicts, 1);
        assert_eq!(result.status, "partial");
        let batch = db::batch_info_at(&db_path, "batch-partial")
            .unwrap()
            .unwrap();
        assert_eq!(batch.status, "partial");

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&db_dir);
    }

    #[test]
    fn trash_requires_paths_inside_the_approved_root() {
        let root = temp_root("trashroot");
        let outside = temp_root("trashoutside");
        let outside_file = outside.join("keep.pdf");
        let inside_missing = root.join("missing.pdf");
        fs::write(&outside_file, b"KEEP").unwrap();

        let result = move_duplicates_to_trash_inner(
            root.to_string_lossy().into_owned(),
            vec![
                inside_missing.to_string_lossy().into_owned(),
                outside_file.to_string_lossy().into_owned(),
            ],
            None,
        )
        .unwrap();
        assert_eq!(result.moved, 0);
        assert_eq!(result.skipped, 2);
        assert!(outside_file.exists());

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
    }
}
