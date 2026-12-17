//! Background file watching. New files are debounced for two seconds so
//! partially downloaded files (.crdownload/.part/.tmp) are ignored until the
//! download completes, then analyzed with the active tier and moved through
//! the same reversible, SQLite-logged path as a manual apply.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

use chrono::Utc;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    commands::{analyze::analyze_files, files::apply_changes_with_progress, scan::describe_file},
    db,
    error::TidyError,
    models::{AppSettingsSnapshot, ApplyChange, WatchEvent, WatchStatus, WatchedFolder},
};

const DEBOUNCE: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(250);
/// Consecutive watch auto-moves from the same folder within this window are
/// grouped into one "Watch session" batch so History never fills up with
/// thousands of single-file rows.
const WATCH_SESSION_WINDOW: Duration = Duration::from_secs(300);
/// folder key -> (session batch id, last time this session was extended)
static WATCH_SESSIONS: LazyLock<Mutex<HashMap<String, (String, Instant)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
/// Watcher events for files TidyLocal itself just moved are ignored for this
/// long, covering the 2s debounce plus delayed OS notifications.
const RECENT_MOVE_TTL: Duration = Duration::from_secs(10);
const TEMP_EXTENSIONS: &[&str] = &[
    "crdownload",
    "part",
    "partial",
    "tmp",
    "temp",
    "download",
    "!ut",
];
/// Top-level folders TidyLocal sorts into. Even if an OS reports events from
/// inside them, files there are never treated as new downloads.
const GENERATED_FOLDER_NAMES: &[&str] = &[
    "documents",
    "images",
    "archives",
    "code",
    "photos",
    "media",
    "installers",
    "pictures",
    "finance",
    "videos",
    "audio",
    "music",
    "spreadsheets",
];

#[derive(Default)]
struct RecentMoves {
    recently_moved: HashSet<PathBuf>,
    moved_at: HashMap<PathBuf, Instant>,
}

impl RecentMoves {
    fn prune(&mut self, now: Instant) {
        let expired: Vec<PathBuf> = self
            .moved_at
            .iter()
            .filter(|(_, recorded)| now.saturating_duration_since(**recorded) >= RECENT_MOVE_TTL)
            .map(|(path, _)| path.clone())
            .collect();
        for path in expired {
            self.recently_moved.remove(&path);
            self.moved_at.remove(&path);
        }
    }

    fn insert(&mut self, path: PathBuf, now: Instant) {
        self.prune(now);
        self.moved_at.insert(path.clone(), now);
        self.recently_moved.insert(path);
    }

    fn contains(&mut self, path: &Path, now: Instant) -> bool {
        self.prune(now);
        self.recently_moved.contains(path)
    }
}

static RECENT_MOVES: LazyLock<Mutex<RecentMoves>> =
    LazyLock::new(|| Mutex::new(RecentMoves::default()));

/// Normalise a path for cross-platform comparisons in the watcher registry:
/// strip Windows verbatim prefixes and compare case-insensitively on Windows.
fn normalize_tracked_path(path: &Path) -> PathBuf {
    let stripped = crate::util::strip_verbatim_prefix(path.to_path_buf());
    #[cfg(windows)]
    {
        PathBuf::from(stripped.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    {
        stripped
    }
}

/// Record destination paths written by a move (`apply_changes` / undo) so the
/// watcher completely ignores their events for [`RECENT_MOVE_TTL`].
pub(crate) fn record_recent_moves<I>(paths: I)
where
    I: IntoIterator<Item = PathBuf>,
{
    let now = Instant::now();
    let mut registry = RECENT_MOVES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for path in paths {
        registry.insert(normalize_tracked_path(&path), now);
    }
}

pub(crate) fn was_recently_moved(path: &Path) -> bool {
    let key = normalize_tracked_path(path);
    let now = Instant::now();
    let mut registry = RECENT_MOVES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    registry.contains(&key, now)
}

/// True when a new watch move in the same folder belongs to the open session.
fn should_reuse_watch_session(last_used: Instant, now: Instant, still_undoable: bool) -> bool {
    still_undoable && now.duration_since(last_used) < WATCH_SESSION_WINDOW
}

/// Batch id for an automatic watch move. Files arriving in the same watched
/// folder within [`WATCH_SESSION_WINDOW`] share one `watch-<uuid>` session
/// batch (as long as that batch is still undoable), so History shows one row
/// per session instead of one row per file.
fn watch_session_batch_id(app: &AppHandle, folder: &str) -> String {
    let key = normalize_tracked_path(Path::new(folder))
        .to_string_lossy()
        .into_owned();
    let now = Instant::now();
    let mut sessions = WATCH_SESSIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((batch_id, last_used)) = sessions.get(&key) {
        let still_undoable = crate::db::database_path(app)
            .ok()
            .and_then(|path| crate::db::batch_info_at(&path, batch_id).ok().flatten())
            .map(|info| info.status == "applied" || info.status == "partial")
            .unwrap_or(false);
        if should_reuse_watch_session(*last_used, now, still_undoable) {
            let reused = batch_id.clone();
            sessions.insert(key, (reused.clone(), now));
            return reused;
        }
    }
    let fresh = format!("watch-{}", Uuid::new_v4());
    sessions.insert(key, (fresh.clone(), now));
    fresh
}

fn is_generated_folder_name(name: &str) -> bool {
    GENERATED_FOLDER_NAMES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

/// True only for files sitting directly in one of the watched root folders.
fn is_top_level_watch_path(path: &Path, roots: &[PathBuf]) -> bool {
    let Some(file_name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    if file_name.is_empty() || file_name.starts_with('.') {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let parent_key = normalize_tracked_path(parent);
    roots
        .iter()
        .any(|root| normalize_tracked_path(root) == parent_key)
}

/// True when `path` sits inside a category subfolder TidyLocal creates.
fn path_in_generated_subfolder(path: &Path, roots: &[PathBuf]) -> bool {
    let path_key = normalize_tracked_path(path);
    for root in roots {
        let root_key = normalize_tracked_path(root);
        if let Ok(relative) = path_key.strip_prefix(&root_key) {
            let mut components = relative.components();
            if let Some(Component::Normal(first)) = components.next() {
                if is_generated_folder_name(&first.to_string_lossy()) && components.next().is_some()
                {
                    return true;
                }
            }
        }
    }
    false
}

#[derive(Default)]
pub struct WatchState {
    watcher: Mutex<Option<RecommendedWatcher>>,
    pub(crate) running: AtomicBool,
    generation: AtomicU64,
}

fn is_temp_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.starts_with('.')
        || lower.starts_with("~$")
        || TEMP_EXTENSIONS
            .iter()
            .any(|extension| lower.ends_with(&format!(".{extension}")))
}

fn emit_event(
    app: &AppHandle,
    kind: &str,
    folder: &str,
    file: &str,
    message: &str,
    batch_id: Option<String>,
) {
    let _ = app.emit(
        "tidylocal://watch-event",
        WatchEvent {
            id: Uuid::new_v4().to_string(),
            kind: kind.to_string(),
            folder: folder.to_string(),
            file: file.to_string(),
            message: message.to_string(),
            batch_id,
            timestamp: Utc::now().to_rfc3339(),
        },
    );
}

fn folder_for(path: &Path, folders: &[WatchedFolder]) -> String {
    folders
        .iter()
        .find(|folder| path.starts_with(Path::new(&folder.path)))
        .map(|folder| folder.path.clone())
        .unwrap_or_default()
}

/// Full pipeline for one settled file: describe → analyze → reversible move.
async fn process_detected(
    app: &AppHandle,
    path: &Path,
    settings: &AppSettingsSnapshot,
    folders: &[WatchedFolder],
) {
    let folder = folder_for(path, folders);
    let name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("unknown")
        .to_string();

    if !path.is_file() || is_temp_file(&name) || was_recently_moved(path) {
        return;
    }

    emit_event(
        app,
        "detected",
        &folder,
        &name,
        "New file detected, waiting for analysis",
        None,
    );

    // Vision thumbnails are intentionally skipped in watch mode: background
    // work should stay cheap, even when a vision model is selected.
    let Some(meta) = describe_file(path, true, false) else {
        emit_event(
            app,
            "skipped",
            &folder,
            &name,
            "File could not be read",
            None,
        );
        return;
    };

    let options = settings.analysis_options();
    let suggestions = match analyze_files(vec![meta], options).await {
        Ok(suggestions) => suggestions,
        Err(error) => {
            emit_event(
                app,
                "error",
                &folder,
                &name,
                &format!("Analysis failed: {error}"),
                None,
            );
            return;
        }
    };

    let Some(suggestion) = suggestions.into_iter().next() else {
        emit_event(
            app,
            "skipped",
            &folder,
            &name,
            "No suggestion produced",
            None,
        );
        return;
    };

    if !settings.watch_auto_apply {
        emit_event(
            app,
            "suggested",
            &folder,
            &name,
            &format!(
                "Suggestion ready: {} → {} (review in Organize)",
                suggestion.suggested_name, suggestion.target_folder
            ),
            None,
        );
        return;
    }

    let change = ApplyChange {
        original_path: suggestion.original_path.clone(),
        suggested_name: suggestion.suggested_name.clone(),
        target_folder: suggestion.target_folder.clone(),
    };
    // The approved root for an unattended watch move is the watched folder
    // that contains the detected file (never an AI-supplied destination).
    let approved_root = if folder.is_empty() {
        path.parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        folder.clone()
    };
    let batch_id = watch_session_batch_id(app, &approved_root);

    // Watch-mode moves are blocking file I/O: keep them off the async runtime.
    let move_app = app.clone();
    let move_root = approved_root.clone();
    let move_batch = batch_id.clone();
    let move_change = change;
    let move_model = settings.effective_model();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let path = db::database_path(&move_app).map_err(String::from)?;
        apply_changes_with_progress(
            Some(&path),
            Path::new(&move_root),
            move_batch,
            vec![move_change],
            move_model,
            None,
        )
        .map_err(String::from)
    })
    .await
    .map_err(|error| format!("Watch move task failed: {error}"))
    .and_then(|inner| inner);
    match result {
        Ok(result) => {
            emit_event(
                app,
                "moved",
                &folder,
                &name,
                &format!(
                    "Moved to {} as {}",
                    suggestion.target_folder, suggestion.suggested_name
                ),
                Some(batch_id),
            );
            let _ = result.files_changed; // a failed move yields an Err above
            let _ = app.emit("tidylocal://history-updated", ());
        }
        Err(error) => emit_event(
            app,
            "error",
            &folder,
            &name,
            &format!("Move failed: {error}"),
            None,
        ),
    }
}

fn stop_inner(app: &AppHandle) -> Result<(), TidyError> {
    let state = app.state::<WatchState>();
    state.generation.fetch_add(1, Ordering::SeqCst);
    state.running.store(false, Ordering::SeqCst);
    // Dropping the watcher drops its event closure and therefore the sender;
    // the processing task sees a closed channel and exits.
    *state
        .watcher
        .lock()
        .map_err(|_| TidyError::other("watch", "Watcher lock is poisoned"))? = None;
    Ok(())
}

/// Start watch mode. Blocking filesystem checks and watcher registration run
/// on the blocking thread pool.
#[tauri::command]
pub async fn start_watch(
    app: AppHandle,
    settings: AppSettingsSnapshot,
) -> Result<WatchStatus, String> {
    tauri::async_runtime::spawn_blocking(move || start_watch_inner(app, settings))
        .await
        .map_err(|error| TidyError::other("watch", format!("Watch task failed: {error}")))?
}

pub(crate) fn start_watch_inner(
    app: AppHandle,
    settings: AppSettingsSnapshot,
) -> Result<WatchStatus, String> {
    let folders: Vec<WatchedFolder> = settings
        .watched_folders
        .iter()
        .filter(|folder| folder.enabled && Path::new(&folder.path).is_dir())
        .cloned()
        .collect();

    if folders.is_empty() {
        return Err(
            TidyError::other("watch", "Enable at least one folder that still exists").into(),
        );
    }

    stop_inner(&app)?;
    let state = app.state::<WatchState>();
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (sender, mut receiver) = mpsc::unbounded_channel::<PathBuf>();
    let watch_roots: Vec<PathBuf> = folders
        .iter()
        .map(|folder| {
            let path = Path::new(&folder.path);
            crate::util::strip_verbatim_prefix(
                fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            )
        })
        .collect();

    let event_roots = watch_roots.clone();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                return;
            }
            for path in event.paths {
                // Ignore moves TidyLocal itself performed and anything not
                // directly inside a watched root (subfolders are outputs).
                if was_recently_moved(&path)
                    || path_in_generated_subfolder(&path, &event_roots)
                    || !is_top_level_watch_path(&path, &event_roots)
                {
                    continue;
                }
                let name = path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("");
                if name.is_empty() || is_temp_file(name) {
                    continue;
                }
                let _ = sender.send(path);
            }
        }
    })
    .map_err(|error| TidyError::other("watch", format!("Could not start file watcher: {error}")))?;

    // Watch mode only reacts to new files arriving at the top level of each
    // watched folder. Sorted output subfolders must never feed back in.
    for folder in &folders {
        watcher
            .watch(Path::new(&folder.path), RecursiveMode::NonRecursive)
            .map_err(|error| {
                TidyError::other("watch", format!("Could not watch {}: {error}", folder.path))
            })?;
    }

    *state
        .watcher
        .lock()
        .map_err(|_| TidyError::other("watch", "Watcher lock is poisoned"))? = Some(watcher);
    state.running.store(true, Ordering::SeqCst);

    let task_app = app.clone();
    let task_settings = settings.clone();
    let task_folders = folders.clone();
    let task_roots = watch_roots;
    tauri::async_runtime::spawn(async move {
        let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
        loop {
            tokio::select! {
                incoming = receiver.recv() => match incoming {
                    Some(path) => { pending.insert(path, Instant::now()); }
                    None => break,
                },
                _ = tokio::time::sleep(TICK) => {}
            }

            let current_state = task_app.state::<WatchState>();
            if current_state.generation.load(Ordering::SeqCst) != generation {
                break;
            }

            let now = Instant::now();
            let ready: Vec<PathBuf> = pending
                .iter()
                .filter(|(_, seen)| now.duration_since(**seen) >= DEBOUNCE)
                .map(|(path, _)| path.clone())
                .collect();
            for path in ready {
                pending.remove(&path);
                if was_recently_moved(&path)
                    || path_in_generated_subfolder(&path, &task_roots)
                    || !is_top_level_watch_path(&path, &task_roots)
                {
                    continue;
                }
                process_detected(&task_app, &path, &task_settings, &task_folders).await;
            }
        }
    });

    emit_event(
        &app,
        "started",
        "",
        "",
        &format!("Watching {} folder(s)", folders.len()),
        None,
    );
    Ok(WatchStatus {
        running: true,
        folders,
    })
}

#[tauri::command]
pub async fn stop_watch(app: AppHandle) -> Result<WatchStatus, String> {
    tauri::async_runtime::spawn_blocking(move || stop_watch_inner(app))
        .await
        .map_err(|error| TidyError::other("watch", format!("Watch task failed: {error}")))?
}

pub(crate) fn stop_watch_inner(app: AppHandle) -> Result<WatchStatus, String> {
    stop_inner(&app)?;
    emit_event(&app, "stopped", "", "", "Watch mode paused", None);
    Ok(WatchStatus {
        running: false,
        folders: Vec::new(),
    })
}

#[tauri::command]
pub async fn get_watch_status(app: AppHandle) -> Result<WatchStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<WatchState>();
        let settings = crate::commands::settings::load_settings_inner(app.clone())?;
        Ok(WatchStatus {
            running: state.running.load(Ordering::SeqCst),
            folders: settings.watched_folders,
        })
    })
    .await
    .map_err(|error| TidyError::other("watch", format!("Watch task failed: {error}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recently_moved_destinations_are_ignored_for_ten_seconds() {
        let path = std::env::temp_dir().join(format!(
            "tidylocal-recent-move-{}-{}.pdf",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        record_recent_moves(std::iter::once(path.clone()));
        assert!(was_recently_moved(&path));

        let base = Instant::now();
        let key = normalize_tracked_path(&path);
        let mut registry = RecentMoves::default();
        registry.insert(key.clone(), base);
        assert!(registry.contains(&key, base + Duration::from_secs(9)));
        assert!(
            !registry.contains(&key, base + RECENT_MOVE_TTL + Duration::from_millis(1)),
            "entries must expire after the 10-second TTL"
        );
        assert!(registry.recently_moved.is_empty());
    }

    #[test]
    fn consecutive_watch_moves_group_into_one_session_within_five_minutes() {
        let base = Instant::now();
        assert!(should_reuse_watch_session(
            base,
            base + Duration::from_secs(60),
            true
        ));
        assert!(should_reuse_watch_session(
            base,
            base + Duration::from_secs(299),
            true
        ));
        // A new session starts after the 5-minute window...
        assert!(!should_reuse_watch_session(
            base,
            base + Duration::from_secs(300),
            true
        ));
        // ...or as soon as the previous batch is no longer undoable.
        assert!(!should_reuse_watch_session(
            base,
            base + Duration::from_secs(10),
            false
        ));
    }

    #[test]
    fn only_top_level_files_in_watched_roots_are_observed() {
        let root = std::env::temp_dir().join("tidylocal-watch-root-test");
        let roots = vec![root.clone()];

        assert!(is_top_level_watch_path(&root.join("new.pdf"), &roots));
        assert!(!is_top_level_watch_path(
            &root.join("Documents").join("moved.pdf"),
            &roots
        ));
        assert!(!is_top_level_watch_path(
            &root.join("Documents").join("2026").join("x.pdf"),
            &roots
        ));
        assert!(!is_top_level_watch_path(&root, &roots));
        assert!(!is_top_level_watch_path(&root.join(".hidden.pdf"), &roots));
        assert!(!is_top_level_watch_path(&root.join("new.pdf"), &[]));

        assert!(path_in_generated_subfolder(
            &root.join("Documents").join("moved.pdf"),
            &roots
        ));
        assert!(path_in_generated_subfolder(
            &root.join("Photos").join("2026").join("a.jpg"),
            &roots
        ));
        assert!(!path_in_generated_subfolder(&root.join("new.pdf"), &roots));
        assert!(!path_in_generated_subfolder(
            &root.join("Documents.pdf"),
            &roots
        ));
    }
}
