//! Native system tray, close-to-tray behavior and global shortcut handling.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{
    menu::{MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Manager,
};

use crate::{
    commands::{
        settings::load_settings,
        watch::{start_watch, stop_watch},
    },
    watch::WatchState,
};

static LAST_SHORTCUT_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn toggle_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        let focused = window.is_focused().unwrap_or(false);
        if visible && focused {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

/// Registered for Alt+Shift+T. Debounced because some platforms deliver both
/// press and release to the handler.
pub fn handle_shortcut(app: &AppHandle) {
    let now = now_ms();
    let previous = LAST_SHORTCUT_MS.load(Ordering::SeqCst);
    if now.saturating_sub(previous) < 300 {
        return;
    }
    LAST_SHORTCUT_MS.store(now, Ordering::SeqCst);
    toggle_window(app);
}

pub fn toggle_watch(app: &AppHandle) {
    let state = app.state::<WatchState>();
    if state.running.load(Ordering::SeqCst) {
        let _ = stop_watch(app.clone());
    } else if let Ok(settings) = load_settings(app.clone()) {
        if let Err(error) = start_watch(app.clone(), settings) {
            log::warn!("Tray could not start watch mode: {error}");
        }
    }
}

pub fn setup_tray(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let open_item = MenuItem::with_id(app, "tray-open", "Open TidyLocal", true, None::<&str>)?;
    let watch_item = MenuItem::with_id(
        app,
        "tray-watch",
        "Toggle Watch Mode",
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "Quit TidyLocal", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .items(&[&open_item, &watch_item, &quit_item])
        .build()?;

    let mut builder = TrayIconBuilder::with_id("main-tray")
        .menu(&menu)
        .tooltip("TidyLocal — private file organizer")
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-open" => show_window(app),
            "tray-watch" => toggle_watch(app),
            "tray-quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    Ok(())
}
