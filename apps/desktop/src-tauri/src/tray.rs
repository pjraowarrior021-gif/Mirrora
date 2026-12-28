//! System tray: show the window, engage Emergency Privacy Lock, or quit MIRRORA.

use crate::mirror;
use crate::security;
use crate::state::AppState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

/// Set when the user explicitly quits (tray menu or window close when tray-minimize is off) so
/// the window close handler lets the app exit instead of hiding.
static EXITING: AtomicBool = AtomicBool::new(false);

pub fn is_exiting() -> bool {
    EXITING.load(Ordering::SeqCst)
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        let minimized = window.is_minimized().unwrap_or(false);
        if !visible || minimized {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        } else {
            let _ = window.set_focus();
        }
    }
}

/// Gracefully stop child processes and mark the app as exiting.
pub fn quit(app: &AppHandle) {
    EXITING.store(true, Ordering::SeqCst);
    if let Some(state) = app.try_state::<Arc<AppState>>() {
        mirror::shutdown(state.inner());
    }
    app.exit(0);
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "tray-show", "Show MIRRORA", true, None::<&str>)?;
    let lock_item = MenuItem::with_id(
        app,
        "tray-privacy-lock",
        "Engage Emergency Privacy Lock",
        true,
        None::<&str>,
    )?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "tray-quit", "Quit MIRRORA", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &lock_item, &separator, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("mirrora-tray")
        .tooltip("MIRRORA — Your Devices. One Connected Ecosystem.")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => show_main_window(app),
            "tray-privacy-lock" => {
                if let Some(state) = app.try_state::<Arc<AppState>>() {
                    security::privacy_lock(app, state.inner());
                }
                show_main_window(app);
            }
            "tray-quit" => quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
