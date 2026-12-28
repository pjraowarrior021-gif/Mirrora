//! Tauri command surface. Every command returns `AppResult<T>`; the frontend receives
//! `"code::message"` strings on failure and maps them to user-facing notices.

use crate::automation::{self, WorkflowRun};
use crate::clipboard::{self, ClipboardEntry};
use crate::developer::{
    self, DevAction, DevApproval, DevExecutionResult, DeviceDiagnostics, LatencyResult,
    LogcatResult,
};
use crate::devices;
use crate::error::{coded, from_adb, AppResult};
use crate::files::{self, RemoteListing, TransferRequest, VaultEntry};
use crate::link::{
    self, BeginPairingRequest, LinkPairRequest, LinkStatus, PairResult, PairingInfo,
};
use crate::mirror::{
    self, MirrorInfo, RecordingInfo, RestoreResult, ScreenshotResult, Space, StartMirrorRequest,
};
use crate::security::{self, HealthSnapshot, PrivacyStatus};
use crate::settings::AppSettings;
use crate::state::AppState;
use mirrora_adb::scrcpy::ScrcpyProfile;
use mirrora_adb::MdnsService;
use mirrora_automation::Workflow;
use mirrora_core::{
    now_ms, AuditEntry, CapabilityMatrixRow, Device, DeviceStatus, IdentityInfo, Permission,
    Session, SupportStatus, ToolInfo,
};
use mirrora_net::DiscoveredPeer;
use mirrora_transfer::TransferRecord;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

type AppStateHandle<'a> = State<'a, Arc<AppState>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub app_name: String,
    pub version: String,
    pub platform: String,
    pub devices: Vec<Device>,
    pub settings: AppSettings,
    pub identity: IdentityInfo,
    pub tools: Vec<ToolInfo>,
    pub connection_matrix: Vec<CapabilityMatrixRow>,
    pub feature_checklist: HashMap<String, SupportStatus>,
    pub privacy: PrivacyStatus,
    pub link: LinkStatus,
    pub profiles: Vec<ScrcpyProfile>,
    pub active_mirrors: Vec<MirrorInfo>,
    pub sessions: Vec<Session>,
    pub transfers: Vec<TransferRecord>,
    pub clipboard: Vec<ClipboardEntry>,
    pub workflows: Vec<Workflow>,
    pub workflow_runs: Vec<WorkflowRun>,
    pub spaces: Vec<Space>,
    pub recordings: Vec<RecordingInfo>,
    pub vault: Vec<VaultEntry>,
    pub audit: Vec<AuditEntry>,
    pub dev_approvals: Vec<DevApproval>,
    pub mdns_services: Vec<MdnsService>,
    pub adb_error: Option<String>,
    pub downloads_dir: String,
    pub data_dir: String,
    pub recordings_dir: String,
    pub local_addresses: Vec<String>,
}

#[tauri::command]
pub async fn bootstrap(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<Bootstrap> {
    let s = state.inner().clone();
    let mdns: Vec<mirrora_adb::MdnsService> = s.adb.mdns_services().await.unwrap_or_default();
    let _ = app;
    let settings_snapshot = s.settings.read().clone();
    let adb_error = s.adb_last_error.lock().clone();
    Ok(Bootstrap {
        app_name: mirrora_core::APP_NAME.to_string(),
        version: mirrora_core::APP_VERSION.to_string(),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        devices: devices::load_all(&s.db)?,
        settings: settings_snapshot,
        identity: s.identity_info(),
        tools: mirrora_adb::tool_report(),
        connection_matrix: mirrora_core::connection_matrix(),
        feature_checklist: mirrora_core::feature_checklist(),
        privacy: security::privacy_status(&s),
        link: link::link_status(&s),
        profiles: mirror::all_profiles(&s)?,
        active_mirrors: mirror::list_active_info(&s),
        sessions: mirror::list_sessions(&s, Some(80))?,
        transfers: files::list_transfers(&s),
        clipboard: clipboard::list(&s.db)?,
        workflows: automation::list_workflows(&s.db)?,
        workflow_runs: automation::list_runs(&s.db, Some(40))?,
        spaces: mirror::list_spaces(&s)?,
        recordings: mirror::list_recordings(&s)?,
        vault: files::vault_list(&s)?,
        audit: s.db.list_audit(1200)?,
        dev_approvals: developer::list_approvals(&s),
        mdns_services: mdns,
        adb_error,
        downloads_dir: files::downloads_dir(&s).to_string_lossy().to_string(),
        data_dir: s.data_dir.to_string_lossy().to_string(),
        recordings_dir: s.recordings_dir.to_string_lossy().to_string(),
        local_addresses: mirrora_adb::local_ipv4_addresses(),
    })
}

// ---------------- Settings & health ----------------

#[tauri::command]
pub fn health_snapshot(state: AppStateHandle<'_>) -> HealthSnapshot {
    security::health_snapshot(state.inner())
}

#[tauri::command]
pub fn get_settings(state: AppStateHandle<'_>) -> AppSettings {
    state.settings.read().clone()
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: AppStateHandle<'_>,
    mut settings: AppSettings,
) -> AppResult<AppSettings> {
    let s = state.inner();
    let profile_ids = mirror::profile_ids(s)?;
    let link_running = link::server_running(s);
    let before = s.settings.read().clone();
    settings.normalize(&profile_ids, link_running)?;
    // Listener state is controlled only by link_start_server / link_stop_server.
    settings.link_listen_enabled = link_running;
    let mut changed: Vec<&'static str> = Vec::new();
    if before.theme != settings.theme {
        changed.push("theme");
    }
    if before.minimize_to_tray != settings.minimize_to_tray {
        changed.push("tray behavior");
    }
    if before.auto_reconnect != settings.auto_reconnect {
        changed.push("auto reconnect");
    }
    if before.low_resource_mode != settings.low_resource_mode {
        changed.push("low resource mode");
    }
    if before.clipboard_sync_enabled != settings.clipboard_sync_enabled {
        changed.push("clipboard exchange");
    }
    if before.clipboard_auto_apply != settings.clipboard_auto_apply {
        changed.push("clipboard auto-apply");
    }
    if before.require_connection_approval != settings.require_connection_approval {
        changed.push("connection approval");
    }
    if before.device_name != settings.device_name {
        changed.push("computer name");
    }
    if before.downloads_dir != settings.downloads_dir {
        changed.push("download folder");
    }
    if before.files_default_remote_path != settings.files_default_remote_path {
        changed.push("default device folder");
    }
    if before.default_mirror_profile_id != settings.default_mirror_profile_id {
        changed.push("default mirror profile");
    }
    if before.automation_enabled != settings.automation_enabled {
        changed.push("automation");
    }
    if before.dashboard_layout != settings.dashboard_layout
        || before.dashboard_hidden != settings.dashboard_hidden
    {
        changed.push("dashboard layout");
    }
    if before.sidebar_width != settings.sidebar_width {
        changed.push("sidebar width");
    }
    if before.reduce_motion != settings.reduce_motion {
        changed.push("reduced motion");
    }
    if before.audit_retention_days != settings.audit_retention_days {
        changed.push("audit retention");
    }
    *s.settings.write() = settings.clone();
    s.persist_settings(&app);
    if !changed.is_empty() {
        s.audit(
            &app,
            "settings",
            "info",
            "You",
            "Settings updated",
            &format!("Changed: {}.", changed.join(", ")),
        );
    }
    Ok(settings)
}

// ---------------- Security ----------------

#[tauri::command]
pub fn privacy_status(state: AppStateHandle<'_>) -> PrivacyStatus {
    security::privacy_status(state.inner())
}

#[tauri::command]
pub fn privacy_lock(app: AppHandle, state: AppStateHandle<'_>) -> PrivacyStatus {
    let s = state.inner().clone();
    security::privacy_lock(&app, &s);
    security::privacy_status(&s)
}

#[tauri::command]
pub fn privacy_unlock(
    app: AppHandle,
    state: AppStateHandle<'_>,
    pin: Option<String>,
) -> AppResult<PrivacyStatus> {
    security::privacy_unlock(&app, state.inner(), pin)
}

#[tauri::command]
pub fn privacy_set_pin(
    app: AppHandle,
    state: AppStateHandle<'_>,
    pin: Option<String>,
) -> AppResult<PrivacyStatus> {
    security::privacy_set_pin(&app, state.inner(), pin)
}

#[tauri::command]
pub fn list_audit(
    state: AppStateHandle<'_>,
    limit: Option<u32>,
    category: Option<String>,
    severity: Option<String>,
    query: Option<String>,
) -> AppResult<Vec<AuditEntry>> {
    security::list_audit(state.inner(), limit, category, severity, query)
}

#[tauri::command]
pub fn export_audit(
    app: AppHandle,
    state: AppStateHandle<'_>,
    path: Option<String>,
) -> AppResult<String> {
    security::export_audit(&app, state.inner(), path)
}

#[tauri::command]
pub fn clear_audit(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<()> {
    security::clear_audit(&app, state.inner())
}

// ---------------- Devices ----------------

#[tauri::command]
pub fn list_devices(state: AppStateHandle<'_>) -> AppResult<Vec<Device>> {
    devices::load_all(&state.db)
}

#[tauri::command]
pub async fn refresh_devices(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<Vec<Device>> {
    devices::refresh_devices(app, state.inner().clone()).await
}

#[tauri::command]
pub async fn adb_qr_pair_begin(
    app: AppHandle,
    state: AppStateHandle<'_>,
) -> AppResult<devices::QrPairInfo> {
    devices::adb_qr_pair_begin(app, state.inner().clone()).await
}

#[tauri::command]
pub fn adb_qr_pair_cancel(app: AppHandle) {
    devices::adb_qr_pair_cancel(&app);
}

#[tauri::command]
pub async fn adb_pair(
    app: AppHandle,
    state: AppStateHandle<'_>,
    address: String,
    code: String,
) -> AppResult<String> {
    devices::adb_pair(app, state.inner().clone(), address, code).await
}

#[tauri::command]
pub async fn adb_connect(
    app: AppHandle,
    state: AppStateHandle<'_>,
    address: String,
) -> AppResult<Vec<Device>> {
    devices::adb_connect(app, state.inner().clone(), address).await
}

#[tauri::command]
pub async fn adb_disconnect(
    app: AppHandle,
    state: AppStateHandle<'_>,
    address: String,
) -> AppResult<Vec<Device>> {
    devices::adb_disconnect(app, state.inner().clone(), address).await
}

#[tauri::command]
pub async fn adb_tcpip(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    port: u16,
) -> AppResult<String> {
    devices::adb_tcpip(app, state.inner().clone(), device_id, port).await
}

#[tauri::command]
pub async fn get_mdns_services(state: AppStateHandle<'_>) -> AppResult<Vec<MdnsService>> {
    devices::mdns_services(state.inner()).await
}

#[tauri::command]
pub fn set_permission(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    permission: String,
    granted: bool,
    duration_minutes: Option<u32>,
) -> AppResult<Device> {
    devices::set_permission(
        &app,
        state.inner(),
        device_id,
        permission,
        granted,
        duration_minutes,
    )
}

#[tauri::command]
pub fn rename_device(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    alias: Option<String>,
) -> AppResult<Device> {
    devices::rename_device(&app, state.inner(), device_id, alias)
}

#[tauri::command]
pub fn revoke_device(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<Device> {
    devices::revoke_device(&app, state.inner(), device_id)
}

#[tauri::command]
pub async fn restore_device(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<Vec<Device>> {
    devices::restore_device(app, state.inner().clone(), device_id).await
}

#[tauri::command]
pub fn remove_device(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<()> {
    devices::remove_device(&app, state.inner(), device_id)
}

// ---------------- Mirror Studio ----------------

#[tauri::command]
pub fn list_profiles(state: AppStateHandle<'_>) -> AppResult<Vec<ScrcpyProfile>> {
    mirror::all_profiles(state.inner())
}

#[tauri::command]
pub fn save_profile(
    app: AppHandle,
    state: AppStateHandle<'_>,
    profile: ScrcpyProfile,
) -> AppResult<ScrcpyProfile> {
    mirror::save_profile(&app, state.inner(), profile)
}

#[tauri::command]
pub fn delete_profile(app: AppHandle, state: AppStateHandle<'_>, id: String) -> AppResult<()> {
    mirror::delete_profile(&app, state.inner(), &id)
}

#[tauri::command]
pub async fn start_mirror(
    app: AppHandle,
    state: AppStateHandle<'_>,
    request: StartMirrorRequest,
) -> AppResult<MirrorInfo> {
    mirror::start_mirror(app, state.inner().clone(), request).await
}

#[tauri::command]
pub fn stop_mirror(app: AppHandle, state: AppStateHandle<'_>, session_id: String) -> AppResult<()> {
    mirror::stop_mirror(&app, state.inner(), &session_id, "stopped by user")
}

#[tauri::command]
pub fn stop_all_mirrors(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<()> {
    mirror::stop_all_mirrors(&app, state.inner())
}

#[tauri::command]
pub fn list_active_mirrors(state: AppStateHandle<'_>) -> Vec<MirrorInfo> {
    mirror::list_active_info(state.inner())
}

#[tauri::command]
pub async fn take_screenshot(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<ScreenshotResult> {
    mirror::take_screenshot(app, state.inner().clone(), device_id).await
}

#[tauri::command]
pub fn list_recordings(state: AppStateHandle<'_>) -> AppResult<Vec<RecordingInfo>> {
    mirror::list_recordings(state.inner())
}

#[tauri::command]
pub fn delete_recording(app: AppHandle, state: AppStateHandle<'_>, path: String) -> AppResult<()> {
    mirror::delete_recording(&app, state.inner(), path)
}

#[tauri::command]
pub fn get_recordings_dir(state: AppStateHandle<'_>) -> String {
    state.recordings_dir.to_string_lossy().to_string()
}

#[tauri::command]
pub fn list_sessions(state: AppStateHandle<'_>, limit: Option<u32>) -> AppResult<Vec<Session>> {
    mirror::list_sessions(state.inner(), limit)
}

#[tauri::command]
pub fn list_spaces(state: AppStateHandle<'_>) -> AppResult<Vec<Space>> {
    mirror::list_spaces(state.inner())
}

#[tauri::command]
pub fn save_space(app: AppHandle, state: AppStateHandle<'_>, space: Space) -> AppResult<Space> {
    mirror::save_space(&app, state.inner(), space)
}

#[tauri::command]
pub fn delete_space(app: AppHandle, state: AppStateHandle<'_>, id: String) -> AppResult<()> {
    mirror::delete_space(&app, state.inner(), &id)
}

#[tauri::command]
pub async fn restore_space(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
) -> AppResult<RestoreResult> {
    mirror::restore_space(app, state.inner().clone(), id).await
}

// ---------------- File Hub ----------------

#[tauri::command]
pub async fn list_remote_dir(
    state: AppStateHandle<'_>,
    device_id: String,
    path: Option<String>,
) -> AppResult<RemoteListing> {
    files::list_remote_dir(state.inner(), device_id, path).await
}

#[tauri::command]
pub async fn enqueue_transfer(
    app: AppHandle,
    state: AppStateHandle<'_>,
    request: TransferRequest,
) -> AppResult<TransferRecord> {
    files::enqueue_transfer(app, state.inner().clone(), request).await
}

#[tauri::command]
pub async fn pause_transfer(state: AppStateHandle<'_>, id: String) -> AppResult<TransferRecord> {
    files::pause_transfer(state.inner(), id).await
}

#[tauri::command]
pub async fn resume_transfer(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
) -> AppResult<TransferRecord> {
    files::resume_transfer(app, state.inner().clone(), id).await
}

#[tauri::command]
pub async fn cancel_transfer(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
) -> AppResult<TransferRecord> {
    files::cancel_transfer(app, state.inner().clone(), id).await
}

#[tauri::command]
pub fn list_transfers(state: AppStateHandle<'_>) -> Vec<TransferRecord> {
    files::list_transfers(state.inner())
}

#[tauri::command]
pub fn get_downloads_dir(state: AppStateHandle<'_>) -> String {
    files::downloads_dir(state.inner())
        .to_string_lossy()
        .to_string()
}

#[tauri::command]
pub async fn vault_store(
    app: AppHandle,
    state: AppStateHandle<'_>,
    local_path: String,
) -> AppResult<VaultEntry> {
    files::vault_store(app, state.inner().clone(), local_path).await
}

#[tauri::command]
pub fn vault_list(state: AppStateHandle<'_>) -> AppResult<Vec<VaultEntry>> {
    files::vault_list(state.inner())
}

#[tauri::command]
pub async fn vault_extract(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
    destination_dir: String,
    overwrite: Option<bool>,
) -> AppResult<String> {
    files::vault_extract(
        app,
        state.inner().clone(),
        id,
        destination_dir,
        overwrite.unwrap_or(false),
    )
    .await
}

#[tauri::command]
pub fn vault_delete(app: AppHandle, state: AppStateHandle<'_>, id: String) -> AppResult<()> {
    files::vault_delete(&app, state.inner(), &id)
}

// ---------------- Clipboard ----------------

#[tauri::command]
pub fn list_clipboard_history(state: AppStateHandle<'_>) -> AppResult<Vec<ClipboardEntry>> {
    clipboard::list_with_key(&state.db, state.clipboard_key.as_ref())
}

#[tauri::command]
pub fn save_local_clipboard(
    app: AppHandle,
    state: AppStateHandle<'_>,
    text: String,
) -> AppResult<ClipboardEntry> {
    clipboard::save_local(&app, state.inner(), text)
}

#[tauri::command]
pub fn delete_clipboard_entry(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
) -> AppResult<()> {
    clipboard::delete(&app, state.inner(), &id)
}

#[tauri::command]
pub fn clear_clipboard_history(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<()> {
    clipboard::clear(&app, state.inner())
}

#[tauri::command]
pub fn get_last_clipboard(state: AppStateHandle<'_>) -> Option<String> {
    state.last_clipboard.lock().clone()
}

// ---------------- MIRRORA Link ----------------

#[tauri::command]
pub fn link_status(state: AppStateHandle<'_>) -> LinkStatus {
    link::link_status(state.inner())
}

#[tauri::command]
pub async fn link_start_server(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<LinkStatus> {
    link::link_start_server(app, state.inner().clone()).await
}

#[tauri::command]
pub fn link_stop_server(app: AppHandle, state: AppStateHandle<'_>) -> LinkStatus {
    link::link_stop_server(&app, state.inner());
    link::link_status(state.inner())
}

#[tauri::command]
pub fn link_begin_pairing(
    app: AppHandle,
    state: AppStateHandle<'_>,
    ttl_seconds: Option<u32>,
) -> AppResult<PairingInfo> {
    let _ = BeginPairingRequest { ttl_seconds };
    link::link_begin_pairing(app, state.inner().clone(), ttl_seconds)
}

#[tauri::command]
pub fn link_cancel_pairing(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<()> {
    link::link_cancel_pairing(&app, state.inner())
}

#[tauri::command]
pub async fn link_discover(state: AppStateHandle<'_>) -> AppResult<Vec<DiscoveredPeer>> {
    link::link_discover(state.inner()).await
}

#[tauri::command]
pub async fn link_pair(
    app: AppHandle,
    state: AppStateHandle<'_>,
    request: LinkPairRequest,
) -> AppResult<PairResult> {
    link::link_pair(app, state.inner().clone(), request).await
}

#[tauri::command]
pub fn link_send_clipboard(
    app: AppHandle,
    state: AppStateHandle<'_>,
    session_id: String,
    text: String,
) -> AppResult<ClipboardEntry> {
    link::link_send_clipboard(&app, state.inner(), session_id, text)
}

#[tauri::command]
pub fn link_close_session(
    app: AppHandle,
    state: AppStateHandle<'_>,
    session_id: String,
) -> AppResult<()> {
    link::link_close_session(&app, state.inner(), &session_id)
}

#[tauri::command]
pub fn link_respond_approval(
    app: AppHandle,
    state: AppStateHandle<'_>,
    approval_id: String,
    approve: bool,
) -> AppResult<()> {
    link::link_respond_approval(&app, state.inner(), approval_id, approve)
}

#[tauri::command]
pub fn link_ring_device(
    app: AppHandle,
    state: AppStateHandle<'_>,
    session_id: String,
    action: String,
) -> AppResult<()> {
    link::link_ring_device(&app, state.inner(), &session_id, &action)
}

#[tauri::command]
pub fn link_panic_lock_all(app: AppHandle, state: AppStateHandle<'_>) -> AppResult<u32> {
    link::link_panic_lock_all(&app, state.inner())
}

#[tauri::command]
pub async fn link_send_file(
    app: AppHandle,
    state: AppStateHandle<'_>,
    session_id: String,
    local_path: String,
) -> AppResult<String> {
    link::link_send_file(app, state.inner().clone(), session_id, local_path).await
}

// ---------------- TV Studio ----------------

const TV_KEYCODES: &[u32] = &[
    3, 4, 19, 20, 21, 22, 23, 24, 25, 26, 66, 82, 85, 86, 87, 88, 89, 90, 126, 127, 164, 165, 166,
    167, 172, 176, 178,
];

#[tauri::command]
pub async fn tv_remote_key(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    keycode: u32,
) -> AppResult<String> {
    let s = state.inner().clone();
    security::ensure_unlocked(&s)?;
    if !TV_KEYCODES.contains(&keycode) {
        return Err(coded(
            "invalid_arguments",
            "That key is not part of the supported TV remote set.",
        ));
    }
    let (dev, serial) = trusted_android(&s, &device_id, Permission::RemoteInput)?;
    let out = s.adb.keyevent(&serial, keycode).await.map_err(from_adb)?;
    s.audit(
        &app,
        "tv",
        "info",
        "You",
        "TV remote key sent",
        &format!("Key code {keycode} sent to {}.", dev.display_name()),
    );
    Ok(out)
}

#[tauri::command]
pub async fn tv_cast_url(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    url: String,
    mime: Option<String>,
) -> AppResult<String> {
    let s = state.inner().clone();
    security::ensure_unlocked(&s)?;
    let (dev, serial) = trusted_android(&s, &device_id, Permission::RemoteInput)?;
    let mime = mime.unwrap_or_else(|| "text/uri-list".into());
    mirrora_adb::adb::validate_media_url(&url).map_err(from_adb)?;
    mirrora_adb::adb::validate_mime(&mime).map_err(from_adb)?;
    let out = s
        .adb
        .open_url(&serial, &url, &mime)
        .await
        .map_err(from_adb)?;
    s.audit(
        &app,
        "tv",
        "info",
        "You",
        "Media URL sent",
        &format!(
            "Opened {url} on {} through an Android VIEW intent (not Google Cast).",
            dev.display_name()
        ),
    );
    Ok(out)
}

fn trusted_android(
    state: &AppState,
    device_id: &str,
    perm: Permission,
) -> AppResult<(Device, String)> {
    let dev = devices::get(state, device_id)?;
    if dev.trust != mirrora_core::TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "Authorize this device before using remote controls.",
        ));
    }
    if !dev.online || dev.status != DeviceStatus::Online {
        return Err(coded("device_unavailable", "The device is not online."));
    }
    if !dev.kind.is_android() {
        return Err(coded(
            "unsupported",
            "This control requires an ADB-authorized Android device.",
        ));
    }
    if !dev.has_permission(perm, now_ms()) {
        return Err(coded(
            "permission_denied",
            format!(
                "{} permission is required. Grant it on the device's detail panel first.",
                perm.label()
            ),
        ));
    }
    let serial = dev
        .serial
        .clone()
        .ok_or_else(|| coded("unsupported", "This device has no ADB serial."))?;
    Ok((dev, serial))
}

// ---------------- Automation ----------------

#[tauri::command]
pub fn list_workflows(state: AppStateHandle<'_>) -> AppResult<Vec<Workflow>> {
    automation::list_workflows(&state.db)
}

#[tauri::command]
pub fn save_workflow(
    app: AppHandle,
    state: AppStateHandle<'_>,
    workflow: Workflow,
) -> AppResult<Workflow> {
    automation::save_workflow(&app, state.inner(), workflow)
}

#[tauri::command]
pub fn delete_workflow(app: AppHandle, state: AppStateHandle<'_>, id: String) -> AppResult<()> {
    automation::delete_workflow(&app, state.inner(), &id)
}

#[tauri::command]
pub fn toggle_workflow(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
    enabled: bool,
) -> AppResult<Workflow> {
    automation::toggle_workflow(&app, state.inner(), &id, enabled)
}

#[tauri::command]
pub async fn run_workflow(
    app: AppHandle,
    state: AppStateHandle<'_>,
    id: String,
    device_id: Option<String>,
) -> AppResult<WorkflowRun> {
    automation::run_workflow(app, state.inner().clone(), id, device_id, None).await
}

#[tauri::command]
pub fn list_workflow_runs(
    state: AppStateHandle<'_>,
    limit: Option<u32>,
) -> AppResult<Vec<WorkflowRun>> {
    automation::list_runs(&state.db, limit)
}

#[tauri::command]
pub fn export_workflow(state: AppStateHandle<'_>, id: String) -> AppResult<String> {
    automation::export_workflow(&state.db, &id)
}

#[tauri::command]
pub fn import_workflow(
    app: AppHandle,
    state: AppStateHandle<'_>,
    json: String,
) -> AppResult<Workflow> {
    automation::import_workflow(&app, state.inner(), &json)
}

#[tauri::command]
pub fn get_workflow_templates() -> Vec<Workflow> {
    mirrora_automation::templates()
}

// ---------------- Developer Console ----------------

#[tauri::command]
pub async fn dev_list_apps(
    state: AppStateHandle<'_>,
    device_id: String,
    include_system: Option<bool>,
) -> AppResult<Vec<mirrora_adb::AppInfo>> {
    developer::dev_list_apps(state.inner(), device_id, include_system.unwrap_or(false)).await
}

#[tauri::command]
pub async fn dev_request_approval(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    action: DevAction,
) -> AppResult<DevApproval> {
    developer::dev_request_approval(app, state.inner().clone(), device_id, action).await
}

#[tauri::command]
pub fn dev_respond_approval(
    app: AppHandle,
    state: AppStateHandle<'_>,
    approval_id: String,
    approve: bool,
) -> AppResult<DevApproval> {
    developer::dev_respond_approval(&app, state.inner(), approval_id, approve)
}

#[tauri::command]
pub async fn dev_execute(
    app: AppHandle,
    state: AppStateHandle<'_>,
    approval_id: String,
) -> AppResult<DevExecutionResult> {
    developer::dev_execute(app, state.inner().clone(), approval_id).await
}

#[tauri::command]
pub fn dev_list_approvals(state: AppStateHandle<'_>) -> Vec<DevApproval> {
    developer::list_approvals(state.inner())
}

#[tauri::command]
pub async fn dev_device_diagnostics(
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<DeviceDiagnostics> {
    developer::dev_device_diagnostics(state.inner(), device_id).await
}

#[tauri::command]
pub async fn dev_measure_latency(
    state: AppStateHandle<'_>,
    device_id: String,
    samples: Option<u32>,
) -> AppResult<LatencyResult> {
    developer::dev_measure_latency(state.inner(), device_id, samples).await
}

#[tauri::command]
pub async fn dev_export_report(
    app: AppHandle,
    state: AppStateHandle<'_>,
    device_id: String,
    path: Option<String>,
) -> AppResult<String> {
    developer::dev_export_report(app, state.inner().clone(), device_id, path).await
}

#[tauri::command]
pub async fn dev_logcat(
    state: AppStateHandle<'_>,
    device_id: String,
    lines: Option<u32>,
    filter: Option<String>,
) -> AppResult<LogcatResult> {
    developer::dev_logcat(state.inner(), device_id, lines, filter).await
}

#[tauri::command]
pub async fn dev_network_info(
    state: AppStateHandle<'_>,
    device_id: String,
) -> AppResult<HashMap<String, String>> {
    developer::dev_network_info(state.inner(), device_id).await
}

/// Suggests an absolute, timestamped save path inside MIRRORA's data folder for exported
/// artifacts. The frontend uses this as the default for "Save As" dialogs so exports never
/// silently overwrite an existing file (the backend also de-duplicates).
#[tauri::command]
pub fn default_save_path(
    state: AppStateHandle<'_>,
    kind: String,
    name: Option<String>,
) -> AppResult<String> {
    let (ext, folder, prefix) = match kind.as_str() {
        "audit" => ("json", "exports", "mirrora-audit"),
        "report" => ("json", "reports", "mirrora-report"),
        "workflow" => ("json", "exports", "mirrora-workflow"),
        _ => return Err(coded("invalid_arguments", "Unknown file kind.")),
    };
    let dir = state.inner().data_dir.join(folder);
    std::fs::create_dir_all(&dir)
        .map_err(|e| coded("io_error", format!("Unable to create export folder: {e}")))?;
    let safe_name: String = name
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(48)
        .collect();
    let stem = if safe_name.is_empty() {
        format!("{prefix}-{}", chrono::Local::now().format("%Y%m%d-%H%M%S"))
    } else {
        format!(
            "{prefix}-{safe_name}-{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        )
    };
    Ok(dir
        .join(format!("{stem}.{ext}"))
        .to_string_lossy()
        .to_string())
}

#[allow(dead_code)]
fn _window_handle(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    app.get_webview_window("main")
}
