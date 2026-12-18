//! TidyLocal backend entry point. All heavy operations run in Rust: scanning,
//! content extraction, tiered analysis, reversible file moves, background
//! watching and local persistence.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod cli;
mod commands;
mod db;
mod error;
mod extract;
mod indexer;
pub mod mcp;
mod models;
mod ocr;
mod project_rules;
pub mod recipes;
mod rules;
mod secrets;
mod similar;
mod tray;
mod util;
mod watch;

use tauri::Manager;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

use commands::{
    analyze::analyze_files,
    files::{
        apply_changes, clear_history, get_database_path, get_history, move_duplicates_to_trash,
        undo_batch,
    },
    ollama::{check_ollama_status, install_ollama_model},
    recipes::{delete_recipe, list_recipes, save_recipe},
    scan::{cancel_operation, scan_directory},
    search::{
        index_folder, open_indexed_file, remaining_ocr_count, run_remaining_ocr, search_files,
    },
    settings::{
        clear_cloud_api_key, export_rule_pack, import_rule_pack, load_settings,
        load_settings_inner, save_cloud_api_key, save_settings,
    },
    system::get_system_info,
    watch::{get_watch_status, start_watch, start_watch_inner, stop_watch},
};
use watch::WatchState;

/// Installs the global `tracing` subscriber. Severity comes from `RUST_LOG`
/// (standard env-filter syntax, default `info`). Output goes to stderr so the
/// `--mcp` JSON-RPC stream on stdout stays clean. Safe to call more than once;
/// later calls are no-ops.
pub fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // P2.6 startup trace: every budget-relevant phase reports its elapsed
    // time against a single anchor, so regressions show up in the logs.
    let startup_started = std::time::Instant::now();
    let elapsed_ms = || startup_started.elapsed().as_millis() as u64;
    init_tracing();
    indexer::register_vec_extension();
    tracing::info!(elapsed_ms = elapsed_ms(), "startup: backend initialised");
    tracing::info!("TidyLocal starting");
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(WatchState::default())
        .invoke_handler(tauri::generate_handler![
            scan_directory,
            cancel_operation,
            analyze_files,
            check_ollama_status,
            install_ollama_model,
            apply_changes,
            undo_batch,
            get_history,
            clear_history,
            get_database_path,
            load_settings,
            save_settings,
            export_rule_pack,
            import_rule_pack,
            list_recipes,
            save_recipe,
            delete_recipe,
            save_cloud_api_key,
            clear_cloud_api_key,
            start_watch,
            stop_watch,
            get_watch_status,
            move_duplicates_to_trash,
            search_files,
            index_folder,
            open_indexed_file,
            remaining_ocr_count,
            run_remaining_ocr,
            get_system_info
        ])
        .setup(move |app| {
            let handle = app.handle().clone();

            // Window title carries the version from the single source of truth
            // (CARGO_PKG_VERSION) so it can never drift from the About card.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title(&format!("TidyLocal v{}", env!("CARGO_PKG_VERSION")));
            }

            // Minimize to tray instead of quitting, when the user opted in.
            if let Some(window) = app.get_webview_window("main") {
                let close_handle = handle.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        let minimize = load_settings_inner(close_handle.clone())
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

            // Reconcile any batch left pending by a crash, then resume
            // watching on launch if it was enabled before.
            let boot_handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(database) = db::database_path(&boot_handle) {
                    match db::reconcile_pending_batches(&database) {
                        Ok(0) => {}
                        Ok(count) => {
                            tracing::info!("Reconciled {count} pending move(s) after restart")
                        }
                        Err(error) => tracing::warn!("Could not reconcile pending moves: {error}"),
                    }
                }
                if let Ok(settings) = load_settings_inner(boot_handle.clone()) {
                    let has_folders = settings.watched_folders.iter().any(|folder| folder.enabled);
                    if settings.auto_start_watch && has_folders {
                        if let Err(error) = start_watch_inner(boot_handle, settings) {
                            tracing::warn!("Could not resume watch mode: {error}");
                        }
                    }
                }
            });

            crate::tray::setup_tray(app)?;
            // A conflicting global hotkey (second instance, another app
            // holding Alt+Shift+T) must never prevent startup: log and
            // continue, the tray menu still exposes the same action.
            if let Err(error) = app
                .global_shortcut()
                .on_shortcut("Alt+Shift+T", |app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        crate::tray::handle_shortcut(app);
                    }
                })
            {
                tracing::warn!("Global shortcut unavailable: {error}");
            }
            tracing::info!(
                elapsed_ms = startup_started.elapsed().as_millis() as u64,
                "startup: window, tray and shortcuts ready"
            );
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = result {
        tracing::error!("TidyLocal could not start: {error}");
    }
}
