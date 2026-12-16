//! Background file watching. New files are debounced for two seconds so
//! partially downloaded files (.crdownload/.part/.tmp) are ignored until the
//! download completes, then analyzed with the active tier and moved through
//! the same reversible, SQLite-logged path as a manual apply.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use chrono::Utc;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::{
    commands::{analyze::analyze_files, files::apply_changes, scan::describe_file},
    models::{AppSettingsSnapshot, ApplyChange, WatchEvent, WatchStatus, WatchedFolder},
};

const DEBOUNCE: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(250);
const TEMP_EXTENSIONS: &[&str] = &[
    "crdownload", "part", "partial", "tmp", "temp", "download", "!ut",
];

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
        || TEMP_EXTENSIONS.iter().any(|extension| lower.ends_with(&format!(".{extension}")))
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

    if !path.is_file() || is_temp_file(&name) {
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
        emit_event(app, "skipped", &folder, &name, "File could not be read", None);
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
        emit_event(app, "skipped", &folder, &name, "No suggestion produced", None);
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

    let batch_id = format!("watch-{}", Uuid::new_v4());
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

    match apply_changes(
        app.clone(),
        approved_root,
        batch_id.clone(),
        vec![change],
        settings.effective_model(),
    ) {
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

fn stop_inner(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<WatchState>();
    state.generation.fetch_add(1, Ordering::SeqCst);
    state.running.store(false, Ordering::SeqCst);
    // Dropping the watcher drops its event closure and therefore the sender;
    // the processing task sees a closed channel and exits.
    *state
        .watcher
        .lock()
        .map_err(|_| "Watcher lock is poisoned".to_string())? = None;
    Ok(())
}

#[tauri::command(async)]
pub fn start_watch(app: AppHandle, settings: AppSettingsSnapshot) -> Result<WatchStatus, String> {
    let folders: Vec<WatchedFolder> = settings
        .watched_folders
        .iter()
        .filter(|folder| folder.enabled && Path::new(&folder.path).is_dir())
        .cloned()
        .collect();

    if folders.is_empty() {
        return Err("Enable at least one folder that still exists".to_string());
    }

    stop_inner(&app)?;
    let state = app.state::<WatchState>();
    let generation = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (sender, mut receiver) = mpsc::unbounded_channel::<PathBuf>();

    let mut watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            if !matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                return;
            }
            for path in event.paths {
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
    .map_err(|error| format!("Could not start file watcher: {error}"))?;

    let mode = if settings.recursive_scan {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    };
    for folder in &folders {
        watcher
            .watch(Path::new(&folder.path), mode)
            .map_err(|error| format!("Could not watch {}: {error}", folder.path))?;
    }

    *state
        .watcher
        .lock()
        .map_err(|_| "Watcher lock is poisoned".to_string())? = Some(watcher);
    state.running.store(true, Ordering::SeqCst);

    let task_app = app.clone();
    let task_settings = settings.clone();
    let task_folders = folders.clone();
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

#[tauri::command(async)]
pub fn stop_watch(app: AppHandle) -> Result<WatchStatus, String> {
    stop_inner(&app)?;
    emit_event(&app, "stopped", "", "", "Watch mode paused", None);
    Ok(WatchStatus {
        running: false,
        folders: Vec::new(),
    })
}

#[tauri::command(async)]
pub fn get_watch_status(app: AppHandle) -> Result<WatchStatus, String> {
    let state = app.state::<WatchState>();
    let settings = crate::commands::settings::load_settings(app.clone())?;
    Ok(WatchStatus {
        running: state.running.load(Ordering::SeqCst),
        folders: settings.watched_folders,
    })
}
