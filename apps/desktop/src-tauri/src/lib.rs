//! MIRRORA desktop backend (Tauri 2).
//!
//! Security posture:
//! - The MIRRORA Link listener is never started automatically.
//! - OS credential storage holds the Link private key, DB key, and vault key.
//! - ADB, files, mirroring and developer actions all re-check explicit per-device permissions.
//! - Emergency Privacy Lock stops mirrors, transfers, Link sessions and clipboard exchange at once.

pub mod automation;
pub mod clipboard;
pub mod commands;
pub mod db;
pub mod developer;
pub mod devices;
pub mod error;
pub mod files;
pub mod link;
pub mod mirror;
pub mod remote;
pub mod security;
pub mod settings;
pub mod state;
pub mod tray;

use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

use state::AppState;

fn spawn_background_tasks(app: AppHandle, state: Arc<AppState>) {
    // Device tracker: refreshes ADB state on a calm cadence (slower in low-resource mode).
    let tracker_app = app.clone();
    let tracker_state = state.clone();
    tauri::async_runtime::spawn(async move {
        // Let the window paint first; the frontend also triggers an initial refresh after bootstrap.
        tokio::time::sleep(Duration::from_secs(2)).await;
        loop {
            let (low_resource, locked) = {
                let s = tracker_state.settings.read().clone();
                (s.low_resource_mode, tracker_state.privacy.lock().locked)
            };
            if !locked {
                let _ = devices::refresh_devices(tracker_app.clone(), tracker_state.clone()).await;
            }
            let interval = if low_resource { 45 } else { 20 };
            tokio::time::sleep(Duration::from_secs(interval)).await;
        }
    });

    // Housekeeping: expired developer approvals and audit log age pruning.
    let house_app = app.clone();
    let house_state = state.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            developer::prune_expired(&house_state);
            security::apply_audit_retention(&house_state);
            let _ = house_app;
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
    });
}

pub fn run() {
    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_opener::init())
            .plugin(tauri_plugin_clipboard_manager::init());
    }

    let app = builder
        .setup(|app| {
            let handle = app.handle().clone();
            let state = AppState::initialize(&handle).map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            app.manage(state.clone());

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("MIRRORA");
            }

            tray::create_tray(&handle)?;

            // Starter automation templates are seeded disabled; nothing runs without an explicit opt-in.
            if let Err(e) = automation::seed_templates(&state.db) {
                tracing::warn!("workflow template seeding failed: {e}");
            }
            security::apply_audit_retention(&state);
            let stale_parts = mirrora_transfer::engine::cleanup_stale_local_parts(
                &files::downloads_dir(&state),
                Duration::from_secs(24 * 3600),
            );
            if stale_parts > 0 {
                tracing::info!("cleaned up {stale_parts} stale .mirrora-part file(s)");
            }

            state.audit(
                &handle,
                "app",
                "info",
                "System",
                "MIRRORA started",
                &format!(
                    "MIRRORA {} opened. Link listener is off by default. Identity: {}. ADB: {}.",
                    mirrora_core::APP_VERSION,
                    if state.identity.is_some() {
                        format!("ready ({})", crate::state::credential_store_name())
                    } else {
                        "unavailable".into()
                    },
                    state.adb.binary().display()
                ),
            );

            spawn_background_tasks(handle.clone(), state.clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.try_state::<Arc<AppState>>();
                let minimize_to_tray = state
                    .as_ref()
                    .map(|s| s.settings.read().minimize_to_tray)
                    .unwrap_or(false);
                if minimize_to_tray && !tray::is_exiting() {
                    api.prevent_close();
                    let _ = window.hide();
                    if let Some(s) = state {
                        s.audit(app, "app", "info", "You", "Window hidden to tray", "MIRRORA keeps running in the system tray. Use Quit from the tray menu to exit.");
                    }
                } else if let Some(s) = state {
                    mirror::shutdown(s.inner());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            // bootstrap / health / settings
            commands::bootstrap,
            commands::health_snapshot,
            commands::get_settings,
            commands::update_settings,
            // security
            commands::privacy_status,
            commands::privacy_lock,
            commands::privacy_unlock,
            commands::privacy_set_pin,
            commands::list_audit,
            commands::export_audit,
            commands::clear_audit,
            // devices & connectivity
            commands::list_devices,
            commands::refresh_devices,
            commands::adb_qr_pair_begin,
            commands::adb_qr_pair_cancel,
            commands::adb_pair,
            commands::adb_connect,
            commands::adb_disconnect,
            commands::adb_tcpip,
            commands::get_mdns_services,
            commands::set_permission,
            commands::rename_device,
            commands::revoke_device,
            commands::restore_device,
            commands::remove_device,
            // mirror studio & spaces
            commands::list_profiles,
            commands::save_profile,
            commands::delete_profile,
            commands::start_mirror,
            commands::stop_mirror,
            commands::stop_all_mirrors,
            commands::list_active_mirrors,
            commands::take_screenshot,
            commands::list_recordings,
            commands::delete_recording,
            commands::get_recordings_dir,
            commands::list_sessions,
            commands::list_spaces,
            commands::save_space,
            commands::delete_space,
            commands::restore_space,
            // file hub & vault
            commands::list_remote_dir,
            commands::enqueue_transfer,
            commands::pause_transfer,
            commands::resume_transfer,
            commands::cancel_transfer,
            commands::list_transfers,
            commands::get_downloads_dir,
            commands::vault_store,
            commands::vault_list,
            commands::vault_extract,
            commands::vault_delete,
            // clipboard
            commands::list_clipboard_history,
            commands::save_local_clipboard,
            commands::delete_clipboard_entry,
            commands::clear_clipboard_history,
            commands::get_last_clipboard,
            // MIRRORA Link
            commands::link_status,
            commands::link_start_server,
            commands::link_stop_server,
            commands::link_begin_pairing,
            commands::link_cancel_pairing,
            commands::link_discover,
            commands::link_pair,
            commands::link_send_clipboard,
            commands::link_close_session,
            commands::link_respond_approval,
            commands::link_ring_device,
            commands::link_panic_lock_all,
            commands::link_send_file,
            // TV Studio
            commands::tv_remote_key,
            commands::tv_cast_url,
            // Automation
            commands::list_workflows,
            commands::save_workflow,
            commands::delete_workflow,
            commands::toggle_workflow,
            commands::run_workflow,
            commands::list_workflow_runs,
            commands::export_workflow,
            commands::import_workflow,
            commands::get_workflow_templates,
            // Developer Console
            commands::dev_list_apps,
            commands::dev_request_approval,
            commands::dev_respond_approval,
            commands::dev_execute,
            commands::dev_list_approvals,
            commands::dev_device_diagnostics,
            commands::dev_measure_latency,
            commands::dev_export_report,
            commands::dev_logcat,
            commands::dev_network_info,
            commands::default_save_path,
        ])
        .build(tauri::generate_context!());

    let app = match app {
        Ok(a) => a,
        Err(e) => {
            eprintln!("MIRRORA failed to start: {e}");
            return;
        }
    };

    app.run(|handle, event| match event {
        RunEvent::ExitRequested { .. } => {
            if let Some(state) = handle.try_state::<Arc<AppState>>() {
                mirror::shutdown(state.inner());
            }
        }
        RunEvent::Exit => {
            if let Some(state) = handle.try_state::<Arc<AppState>>() {
                mirror::shutdown(state.inner());
            }
        }
        _ => {}
    });
}
