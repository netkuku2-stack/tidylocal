//! Native directory scanning with metadata, content previews and duplicate
//! detection. Fast partial hashes shortlist candidates, then full SHA-256
//! hashing confirms byte-identical files.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;
use walkdir::WalkDir;

/// Cooperative cancellation token for long-running scan/analyze operations.
/// The UI calls `cancel_operation`; the scan loop and analysis pipeline check
/// it between files and return `"Operation cancelled"`.
static OPERATION_CANCELLED: AtomicBool = AtomicBool::new(false);

pub const CANCELLED_MESSAGE: &str = "Operation cancelled";

/// Reset the token before a new scan starts.
pub fn reset_cancel() {
    OPERATION_CANCELLED.store(false, Ordering::SeqCst);
}

/// True once the user pressed Cancel for the current operation.
pub fn is_cancelled() -> bool {
    OPERATION_CANCELLED.load(Ordering::SeqCst)
}

#[tauri::command(async)]
pub fn cancel_operation() {
    OPERATION_CANCELLED.store(true, Ordering::SeqCst);
}

use crate::{
    error::TidyError,
    extract::{category_for_extension, extract_text, make_thumbnail_with_hash, read_exif},
    models::{FileMeta, ScanOptions, ScanProgressEvent},
};

const SKIP_DIRECTORIES: &[&str] = &[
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
const PARTIAL_READ_BYTES: usize = 64 * 1024;
/// Default cap on how many files a single scan collects.
const MAX_SCAN_FILES: usize = 5000;

#[cfg(windows)]
fn hidden_by_attribute(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;
    match fs::metadata(path) {
        Ok(metadata) => {
            metadata.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
        }
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn hidden_by_attribute(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with('.'))
        .unwrap_or(false)
}

fn skip_entry(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    name.starts_with('.') || SKIP_DIRECTORIES.contains(&name)
}

fn collect_paths(root: &Path, recursive: bool) -> Vec<PathBuf> {
    collect_paths_with_limit(root, recursive, MAX_SCAN_FILES)
}

fn collect_paths_with_limit(root: &Path, recursive: bool, limit: usize) -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if recursive {
        for entry in WalkDir::new(root)
            .max_depth(8)
            .follow_links(false)
            .into_iter()
            .filter_entry(|item| !skip_entry(item.path()))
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
            // Do not follow symlinks in top-level scans either.
            let is_file = entry
                .file_type()
                .map(|kind| kind.is_file())
                .unwrap_or(false);
            if is_file {
                paths.push(entry.path());
            }
        }
    }

    paths
}

/// Build one FileMeta. Reused by scan_directory and the background watcher.
pub(crate) fn describe_file(
    file_path: &Path,
    extract_content: bool,
    include_thumbnails: bool,
) -> Option<FileMeta> {
    let name = file_path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_string();
    if name.is_empty() || skip_entry(file_path) || hidden_by_attribute(file_path) {
        return None;
    }

    let metadata = fs::metadata(file_path).ok()?;
    if !metadata.is_file() {
        return None;
    }

    let extension = file_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_lowercase();
    let category = category_for_extension(&extension).to_string();

    let modified_at = metadata
        .modified()
        .ok()
        .map(|time| DateTime::<Utc>::from(time).to_rfc3339())
        .unwrap_or_else(|| Utc::now().to_rfc3339());

    let content_preview = if extract_content {
        extract_text(file_path, &extension)
    } else {
        None
    };

    let thumbnail_and_hash = if include_thumbnails && category == "image" {
        make_thumbnail_with_hash(file_path)
    } else {
        None
    };
    let (thumbnail_base64, image_hash) = match thumbnail_and_hash {
        Some((encoded, hash)) => (Some(encoded), Some(hash)),
        None => (None, None),
    };

    // Near-duplicate fingerprint. Images reuse the thumbnail's decode (dHash
    // on the thumbnail pixels); text uses SimHash over the extracted preview.
    // Both are stored as 16-hex strings for the UI.
    let (similar_hash, similar_kind) = match image_hash {
        Some(hash) => (Some(format!("{hash:016x}")), Some("image".to_string())),
        None => {
            let text_hash = content_preview
                .as_deref()
                .map(crate::similar::simhash64)
                .filter(|hash| *hash != 0)
                .map(|hash| format!("{hash:016x}"));
            let kind = text_hash.as_ref().map(|_| "text".to_string());
            (text_hash, kind)
        }
    };

    // EXIF is read once during scanning; Tier 1 and the MCP preview both reuse
    // it, so photo sorting never needs AI or a second disk pass.
    let exif = read_exif(file_path, &extension);

    Some(FileMeta {
        id: Uuid::new_v4().to_string(),
        name,
        path: file_path.to_string_lossy().into_owned(),
        size: metadata.len(),
        extension,
        modified_at,
        category_hint: category,
        content_preview,
        thumbnail_base64,
        duplicate_group: None,
        duplicate_of: None,
        similar_hash,
        similar_kind,
        similar_group: None,
        similar_of: None,
        exif_date: exif.as_ref().and_then(|info| info.date.clone()),
        exif_camera: exif.and_then(|info| info.camera),
    })
}

/// Hash of the leading bytes plus the exact size. Cheap enough for every file.
fn partial_fingerprint(path: &Path) -> Option<(String, u64)> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let mut buffer = vec![0u8; PARTIAL_READ_BYTES];
    let mut hasher = Sha256::new();
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        if size > PARTIAL_READ_BYTES as u64 {
            break;
        }
    }
    Some((format!("{size}:{}", hex::encode(hasher.finalize())), size))
}

fn full_sha256(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut hasher = Sha256::new();
    loop {
        let read = file.read(&mut buffer).ok()?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// Two-phase duplicate detection: shortlist by (size, head hash), then confirm
/// with a full hash only for shortlisted files. The shortest path is kept as
/// the original; every other identical file points to it via `duplicate_of`.
fn mark_duplicates(files: &mut [FileMeta]) {
    let mut by_partial: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, file) in files.iter().enumerate() {
        if let Some((fingerprint, _)) = partial_fingerprint(Path::new(&file.path)) {
            by_partial.entry(fingerprint).or_default().push(index);
        }
    }

    let mut by_full: HashMap<String, Vec<usize>> = HashMap::new();
    for indices in by_partial.into_values() {
        if indices.len() < 2 {
            continue;
        }
        for index in indices {
            if let Some(hash) = full_sha256(Path::new(&files[index].path)) {
                by_full.entry(hash).or_default().push(index);
            }
        }
    }

    for (hash, mut indices) in by_full {
        if indices.len() < 2 {
            continue;
        }
        indices.sort_by(|a, b| {
            files[*a]
                .path
                .len()
                .cmp(&files[*b].path.len())
                .then_with(|| files[*a].path.cmp(&files[*b].path))
        });
        let original = files[indices[0]].path.clone();
        for index in indices {
            files[index].duplicate_group = Some(hash.clone());
            if files[index].path != original {
                files[index].duplicate_of = Some(original.clone());
            }
        }
    }
}

/// Headless scan core, shared by the Tauri command and the MCP server.
/// Progress is optional so stdio mode never emits UI events.
pub fn scan_files_with_progress<F>(
    path: &str,
    options: ScanOptions,
    progress: Option<F>,
) -> Result<Vec<FileMeta>, TidyError>
where
    F: Fn(u32, &str),
{
    let root = PathBuf::from(path);
    if !root.is_dir() {
        return Err(TidyError::other("scan", format!("Not a directory: {path}")));
    }
    reset_cancel();

    let recursive = options.recursive.unwrap_or(false);
    let extract_content = options.extract_content.unwrap_or(true);
    let include_thumbnails = options.include_thumbnails.unwrap_or(false);

    let paths = collect_paths(&root, recursive);
    let total = paths.len().max(1);
    let mut files = Vec::with_capacity(paths.len());

    if is_cancelled() {
        return Err(TidyError::Cancelled);
    }
    for (index, file_path) in paths.iter().enumerate() {
        if is_cancelled() {
            return Err(TidyError::Cancelled);
        }
        if let Some(meta) = describe_file(file_path, extract_content, include_thumbnails) {
            files.push(meta);
        }
        if let Some(report) = &progress {
            let value = (((index + 1) * 100) / total) as u32;
            report(value, "Reading files and hashing content");
        }
    }
    if is_cancelled() {
        return Err(TidyError::Cancelled);
    }

    if let Some(report) = &progress {
        report(92, "Detecting exact duplicates");
    }
    mark_duplicates(&mut files);
    crate::similar::mark_similar(&mut files);
    if is_cancelled() {
        return Err(TidyError::Cancelled);
    }

    if let Some(report) = &progress {
        report(100, "Scan complete");
    }

    Ok(files)
}

#[tauri::command]
pub async fn scan_directory(
    app: AppHandle,
    path: String,
    options: ScanOptions,
) -> Result<Vec<FileMeta>, String> {
    reset_cancel();
    // Walking and hashing are blocking I/O: keep them off the async runtime.
    tauri::async_runtime::spawn_blocking(move || {
        scan_files_with_progress(
            &path,
            options,
            Some(move |progress: u32, stage: &str| {
                let _ = app.emit(
                    "tidylocal://scan-progress",
                    ScanProgressEvent {
                        progress,
                        stage: stage.to_string(),
                    },
                );
            }),
        )
        .map_err(String::from)
    })
    .await
    .map_err(|error| TidyError::other("scan", format!("Scan task failed: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_collection_respects_the_file_cap() {
        let unique = format!(
            "tidylocal-scan-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        let root = std::env::temp_dir().join(unique);
        fs::create_dir_all(&root).unwrap();
        for index in 0..5 {
            fs::write(root.join(format!("file_{index}.txt")), b"x").unwrap();
        }
        let collected = collect_paths_with_limit(&root, false, 3);
        assert_eq!(collected.len(), 3);
        let all = collect_paths_with_limit(&root, false, 100);
        assert_eq!(all.len(), 5);
        let _ = fs::remove_dir_all(&root);
    }
}
