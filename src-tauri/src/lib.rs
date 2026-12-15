//! TidyLocal backend entry point. All heavy operations run in Rust: scanning,
//! content extraction, tiered analysis, reversible file moves, background
//! watching and local persistence.

mod commands;
mod db;
mod extract;
pub mod mcp;
mod models;
mod rules;
mod tray;
mod util;
mod watch;

use tauri::Manager;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use commands::{
    analyze::analyze_files,
    files::{
        apply_changes, get_database_path, get_history, move_duplicates_to_trash, undo_batch,
    },
    ollama::check_ollama_status,
    scan::scan_directory,
    settings::{load_settings, save_settings},
    system::get_system_info,
    watch::{get_watch_status, start_watch, stop_watch},
};
use watch::WatchState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(WatchState::default())
        .invoke_handler(tauri::generate_handler![
            scan_directory,
            analyze_files,
            check_ollama_status,
            apply_changes,
            undo_batch,
            get_history,
            get_database_path,
            load_settings,
            save_settings,
            start_watch,
            stop_watch,
            get_watch_status,
            move_duplicates_to_trash,
            get_system_info
        ])
        .setup(|app| {
            let handle = app.handle().clone();

            // Minimize to tray instead of quitting, when the user opted in.
            if let Some(window) = app.get_webview_window("main") {
                let close_handle = handle.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let minimize = load_settings(close_handle.clone())
                            .map(|settings| settings.minimize_to_tray)
                            .unwrap_or(false);
                        if minimize {
                            if let Some(main) = close_handle.get_webview_window("main") {
                                let _ = main.hide();
                            }
                            api.prevent_close();
                        }
                    }
                });
            }

            // Resume watching on launch if it was enabled before.
            let boot_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(settings) = load_settings(boot_handle.clone()) {
                    let has_folders = settings.watched_folders.iter().any(|folder| folder.enabled);
                    if settings.auto_start_watch && has_folders {
                        if let Err(error) = start_watch(boot_handle, settings) {
                            log::warn!("Could not resume watch mode: {error}");
                        }
                    }
                }
            });

            crate::tray::setup_tray(app)?;
            app.global_shortcut().on_shortcut(
                "Alt+Shift+T",
                |app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        crate::tray::handle_shortcut(app);
                    }
                },
            )?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running TidyLocal");
}
