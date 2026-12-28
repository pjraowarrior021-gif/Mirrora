//! Developer Console backend.
//!
//! Mutating developer commands are two-step: the UI requests an approval record describing the
//! exact action, the user explicitly approves it (short-lived, single-use), and only then can it
//! execute. Read-only diagnostics run directly against trusted, online devices. Arguments are
//! validated before an approval can even be requested.

use crate::devices;
use crate::error::{coded, from_adb, AppResult};
use crate::security;
use crate::state::AppState;
use mirrora_adb::adb::{validate_media_url, validate_mime, validate_package};
use mirrora_adb::AppInfo;
use mirrora_core::{new_id, now_ms, Device, DeviceStatus, Permission, TrustState};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DevAction {
    #[serde(rename_all = "camelCase")]
    Keyevent { keycode: u32 },
    #[serde(rename_all = "camelCase")]
    LaunchApp { package: String },
    #[serde(rename_all = "camelCase")]
    ForceStop { package: String },
    #[serde(rename_all = "camelCase")]
    Uninstall { package: String },
    #[serde(rename_all = "camelCase")]
    InstallApk { local_path: String },
    #[serde(rename_all = "camelCase")]
    OpenUrl { url: String, mime: Option<String> },
}

impl DevAction {
    pub fn label(&self) -> &'static str {
        match self {
            DevAction::Keyevent { .. } => "Send key event",
            DevAction::LaunchApp { .. } => "Launch app",
            DevAction::ForceStop { .. } => "Force-stop app",
            DevAction::Uninstall { .. } => "Uninstall app",
            DevAction::InstallApk { .. } => "Install APK",
            DevAction::OpenUrl { .. } => "Open URL",
        }
    }

    fn risk(&self) -> &'static str {
        match self {
            DevAction::Keyevent { .. } => "low",
            DevAction::LaunchApp { .. }
            | DevAction::ForceStop { .. }
            | DevAction::OpenUrl { .. } => "moderate",
            DevAction::InstallApk { .. } => "high",
            DevAction::Uninstall { .. } => "destructive",
        }
    }

    fn summary(&self) -> String {
        match self {
            DevAction::Keyevent { keycode } => format!("Send Android key event {keycode}"),
            DevAction::LaunchApp { package } => format!("Launch {package} on the device"),
            DevAction::ForceStop { package } => {
                format!("Force-stop {package} (unsaved app state may be lost)")
            }
            DevAction::Uninstall { package } => {
                format!("Uninstall {package} and remove its app data from the device")
            }
            DevAction::InstallApk { local_path } => format!(
                "Install APK {}",
                Path::new(local_path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| local_path.clone())
            ),
            DevAction::OpenUrl { url, .. } => format!("Open {url} in an app on the device"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevApproval {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub action: DevAction,
    pub risk: String,
    pub summary: String,
    pub detail: String,
    pub created_at: i64,
    pub expires_at: i64,
    /// "pending" | "approved" | "denied" | "expired" | "used" | "failed"
    pub decision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevExecutionResult {
    pub approval_id: String,
    pub summary: String,
    pub output: String,
    pub executed_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatencyResult {
    pub samples_ms: Vec<u32>,
    pub min_ms: u32,
    pub avg_ms: f64,
    pub max_ms: u32,
    pub note: String,
}

const APPROVAL_TTL_MS: i64 = 120_000;

fn android_device(state: &AppState, device_id: &str) -> AppResult<(Device, String)> {
    let dev = devices::get(state, device_id)?;
    if dev.trust != TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "Authorize this device before using developer tools.",
        ));
    }
    if !dev.online || dev.status != DeviceStatus::Online {
        return Err(coded("device_unavailable", "The device is not online."));
    }
    if !dev.kind.is_android() {
        return Err(coded(
            "unsupported",
            "Developer tools are available for ADB-authorized Android devices.",
        ));
    }
    let serial = dev
        .serial
        .clone()
        .ok_or_else(|| coded("unsupported", "This device has no ADB serial."))?;
    Ok((dev, serial))
}

fn validate_action(action: &DevAction) -> AppResult<()> {
    match action {
        DevAction::Keyevent { keycode } => {
            if *keycode == 0 || *keycode > 1000 {
                return Err(coded(
                    "invalid_arguments",
                    "Key code must be between 1 and 1000.",
                ));
            }
        }
        DevAction::LaunchApp { package }
        | DevAction::ForceStop { package }
        | DevAction::Uninstall { package } => {
            validate_package(package).map_err(from_adb)?;
        }
        DevAction::InstallApk { local_path } => {
            let p = Path::new(local_path);
            if !p.is_absolute() {
                return Err(coded("invalid_arguments", "APK path must be absolute."));
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext != "apk" {
                return Err(coded(
                    "invalid_arguments",
                    "Only .apk files can be installed.",
                ));
            }
            let meta = std::fs::metadata(p)
                .map_err(|e| coded("not_found", format!("APK file is not readable: {e}")))?;
            if !meta.is_file() {
                return Err(coded(
                    "invalid_arguments",
                    "APK path is not a regular file.",
                ));
            }
            if meta.len() == 0 || meta.len() > 4 * 1024 * 1024 * 1024 {
                return Err(coded(
                    "invalid_arguments",
                    "APK file is empty or larger than 4 GB.",
                ));
            }
        }
        DevAction::OpenUrl { url, mime } => {
            validate_media_url(url).map_err(from_adb)?;
            if let Some(m) = mime {
                validate_mime(m).map_err(from_adb)?;
            }
        }
    }
    Ok(())
}

fn action_detail(action: &DevAction) -> String {
    match action {
        DevAction::Keyevent { keycode } => format!("input keyevent {keycode} via ADB shell"),
        DevAction::LaunchApp { package } => {
            format!("monkey / launcher intent for package {package}")
        }
        DevAction::ForceStop { package } => format!("am force-stop {package}"),
        DevAction::Uninstall { package } => format!("pm uninstall {package}"),
        DevAction::InstallApk { local_path } => format!("adb install -r {}", local_path),
        DevAction::OpenUrl { url, mime } => format!(
            "am start VIEW {url} ({})",
            mime.clone().unwrap_or_else(|| "text/uri-list".into())
        ),
    }
}

pub fn prune_expired(state: &AppState) {
    let now = now_ms();
    let mut approvals = state.dev_approvals.lock();
    let expired: Vec<String> = approvals
        .iter()
        .filter(|(_, a)| a.decision == "pending" && a.expires_at <= now)
        .map(|(id, _)| id.clone())
        .collect();
    for id in expired {
        if let Some(a) = approvals.get_mut(&id) {
            a.decision = "expired".into();
        }
    }
}

pub fn list_approvals(state: &AppState) -> Vec<DevApproval> {
    prune_expired(state);
    let mut list: Vec<DevApproval> = state.dev_approvals.lock().values().cloned().collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    list.truncate(24);
    list
}

pub async fn dev_request_approval(
    app: AppHandle,
    state: Arc<AppState>,
    device_id: String,
    action: DevAction,
) -> AppResult<DevApproval> {
    security::ensure_unlocked(&state)?;
    let (dev, _serial) = android_device(&state, &device_id)?;
    let now = now_ms();
    if action.risk() != "low" || true {
        // Every developer action changes device state, so it always needs Remote input permission.
        if !dev.has_permission(Permission::RemoteInput, now) {
            return Err(coded("permission_denied", "Remote input permission is required for developer actions. Grant it on the device's detail panel first."));
        }
    }
    validate_action(&action)?;
    prune_expired(&state);
    let approval = DevApproval {
        id: new_id(),
        device_id: dev.id.clone(),
        device_name: dev.display_name().to_string(),
        action: action.clone(),
        risk: action.risk().to_string(),
        summary: action.summary(),
        detail: action_detail(&action),
        created_at: now,
        expires_at: now + APPROVAL_TTL_MS,
        decision: "pending".into(),
    };
    state
        .dev_approvals
        .lock()
        .insert(approval.id.clone(), approval.clone());
    let _ = app.emit("dev-approval-request", &approval);
    state.audit(
        &app,
        "developer",
        "info",
        "You",
        "Developer action requested",
        &format!(
            "{} · {} · awaiting explicit approval.",
            approval.summary, approval.device_name
        ),
    );
    Ok(approval)
}

pub fn dev_respond_approval(
    app: &AppHandle,
    state: &AppState,
    approval_id: String,
    approve: bool,
) -> AppResult<DevApproval> {
    prune_expired(state);
    let mut approvals = state.dev_approvals.lock();
    let approval = approvals.get_mut(&approval_id).ok_or_else(|| {
        coded(
            "not_found",
            "That developer approval request is no longer available.",
        )
    })?;
    if approval.decision != "pending" {
        return Err(coded(
            "invalid_state",
            format!("This request is already {}.", approval.decision),
        ));
    }
    if now_ms() >= approval.expires_at {
        approval.decision = "expired".into();
        return Err(coded(
            "expired",
            "This approval request expired. Request it again.",
        ));
    }
    approval.decision = if approve {
        "approved".into()
    } else {
        "denied".into()
    };
    let out = approval.clone();
    drop(approvals);
    let _ = app.emit("dev-approval-updated", &out);
    state.audit(
        app,
        "developer",
        if approve { "warning" } else { "info" },
        "You",
        if approve {
            "Developer action approved"
        } else {
            "Developer action denied"
        },
        &format!("{} on {}.", out.summary, out.device_name),
    );
    Ok(out)
}

pub async fn dev_execute(
    app: AppHandle,
    state: Arc<AppState>,
    approval_id: String,
) -> AppResult<DevExecutionResult> {
    security::ensure_unlocked(&state)?;
    prune_expired(&state);
    let now = now_ms();
    let approval = {
        let mut approvals = state.dev_approvals.lock();
        let Some(a) = approvals.get_mut(&approval_id) else {
            return Err(coded(
                "not_found",
                "That developer approval request is no longer available. Request it again.",
            ));
        };
        if a.decision == "used" {
            return Err(coded(
                "already_used",
                "This approval was already used. Request the action again.",
            ));
        }
        if a.decision != "approved" {
            return Err(coded(
                "not_approved",
                format!("This action was not approved (status: {}).", a.decision),
            ));
        }
        if now >= a.expires_at {
            a.decision = "expired".into();
            return Err(coded(
                "expired",
                "This approval expired before it was executed. Request it again.",
            ));
        }
        a.decision = "used".into();
        a.clone()
    };
    // Re-check the device and permission at execution time (state may have changed since approval).
    let (dev, serial) = match android_device(&state, &approval.device_id) {
        Ok(v) => v,
        Err(e) => {
            mark_failed(&app, &state, &approval_id);
            return Err(e);
        }
    };
    if !dev.has_permission(Permission::RemoteInput, now) {
        mark_failed(&app, &state, &approval_id);
        return Err(coded(
            "permission_denied",
            "Remote input permission was revoked before execution.",
        ));
    }
    if let Err(e) = validate_action(&approval.action) {
        mark_failed(&app, &state, &approval_id);
        return Err(e);
    }

    let result = match &approval.action {
        DevAction::Keyevent { keycode } => state.adb.keyevent(&serial, *keycode).await,
        DevAction::LaunchApp { package } => state.adb.launch_app(&serial, package).await,
        DevAction::ForceStop { package } => state.adb.force_stop(&serial, package).await,
        DevAction::Uninstall { package } => state.adb.uninstall(&serial, package).await,
        DevAction::InstallApk { local_path } => {
            state.adb.install_apk(&serial, Path::new(local_path)).await
        }
        DevAction::OpenUrl { url, mime } => {
            state
                .adb
                .open_url(&serial, url, mime.as_deref().unwrap_or("text/uri-list"))
                .await
        }
    };
    let executed_at = now_ms();
    match result {
        Ok(output) => {
            let output = output.trim().chars().take(8000).collect::<String>();
            state.audit(
                &app,
                "developer",
                "warning",
                "You",
                "Developer command executed",
                &format!(
                    "{} on {}. {}",
                    approval.summary,
                    approval.device_name,
                    output.chars().take(180).collect::<String>()
                ),
            );
            let _ = app.emit(
                "dev-approval-updated",
                serde_json::json!({"id": approval_id, "decision": "used"}),
            );
            Ok(DevExecutionResult {
                approval_id,
                summary: approval.summary,
                output,
                executed_at,
            })
        }
        Err(e) => {
            mark_failed(&app, &state, &approval_id);
            let err = from_adb(e);
            state.audit(
                &app,
                "developer",
                "warning",
                "You",
                "Developer command failed",
                &format!(
                    "{} on {}: {}",
                    approval.summary, approval.device_name, err.message
                ),
            );
            Err(err)
        }
    }
}

fn mark_failed(app: &AppHandle, state: &AppState, approval_id: &str) {
    if let Some(a) = state.dev_approvals.lock().get_mut(approval_id) {
        a.decision = "failed".into();
    }
    let _ = app.emit(
        "dev-approval-updated",
        serde_json::json!({"id": approval_id, "decision": "failed"}),
    );
}

// ---------------- Read-only tools ----------------

pub async fn dev_list_apps(
    state: &Arc<AppState>,
    device_id: String,
    include_system: bool,
) -> AppResult<Vec<AppInfo>> {
    security::ensure_unlocked(state)?;
    let (_dev, serial) = android_device(state, &device_id)?;
    state
        .adb
        .list_apps(&serial, include_system)
        .await
        .map_err(from_adb)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogcatResult {
    pub text: String,
    pub line_limit: u32,
    pub filter: Option<String>,
}

pub async fn dev_logcat(
    state: &Arc<AppState>,
    device_id: String,
    lines: Option<u32>,
    filter: Option<String>,
) -> AppResult<LogcatResult> {
    security::ensure_unlocked(state)?;
    let (_dev, serial) = android_device(state, &device_id)?;
    let lines = lines.unwrap_or(250).clamp(10, 2000);
    let filter = filter
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty());
    if let Some(f) = &filter {
        if f.len() > 100 || f.chars().any(|c| c.is_control()) {
            return Err(coded(
                "invalid_arguments",
                "Log filter must be 100 characters or fewer.",
            ));
        }
    }
    let text = state
        .adb
        .logcat(&serial, lines, filter.as_deref())
        .await
        .map_err(from_adb)?;
    Ok(LogcatResult {
        text: text.chars().take(200_000).collect(),
        line_limit: lines,
        filter,
    })
}

pub async fn dev_network_info(
    state: &Arc<AppState>,
    device_id: String,
) -> AppResult<HashMap<String, String>> {
    security::ensure_unlocked(state)?;
    let (_dev, serial) = android_device(state, &device_id)?;
    state.adb.network_summary(&serial).await.map_err(from_adb)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceDiagnostics {
    pub generated_at: i64,
    pub device: Device,
    pub network: HashMap<String, String>,
    pub note: String,
}

pub async fn dev_device_diagnostics(
    state: &Arc<AppState>,
    device_id: String,
) -> AppResult<DeviceDiagnostics> {
    security::ensure_unlocked(state)?;
    let (dev, serial) = android_device(state, &device_id)?;
    let network = state.adb.network_summary(&serial).await.unwrap_or_default();
    Ok(DeviceDiagnostics {
        generated_at: now_ms(),
        device: dev,
        network,
        note: "Readings come directly from the device through ADB. Values the device does not report are omitted rather than estimated.".into(),
    })
}

pub async fn dev_measure_latency(
    state: &Arc<AppState>,
    device_id: String,
    samples: Option<u32>,
) -> AppResult<LatencyResult> {
    security::ensure_unlocked(state)?;
    let (_dev, serial) = android_device(state, &device_id)?;
    let count = samples.unwrap_or(3).clamp(1, 5);
    let mut out = Vec::new();
    for i in 0..count {
        match state.adb.round_trip_ms(&serial).await {
            Some(ms) => out.push(ms),
            None => {
                return Err(coded(
                    "device_unavailable",
                    "The device did not answer the ADB round-trip probe.",
                ))
            }
        }
        if i + 1 < count {
            tokio::time::sleep(Duration::from_millis(160)).await;
        }
    }
    let min_ms = *out.iter().min().unwrap_or(&0);
    let max_ms = *out.iter().max().unwrap_or(&0);
    let avg_ms = out.iter().map(|v| *v as f64).sum::<f64>() / out.len().max(1) as f64;
    Ok(LatencyResult {
        samples_ms: out,
        min_ms,
        avg_ms,
        max_ms,
        note: "Measured by timing `adb shell echo` round trips through the connected transport. This is ADB latency, not Wi-Fi throughput or internet speed.".into(),
    })
}

pub async fn dev_export_report(
    app: AppHandle,
    state: Arc<AppState>,
    device_id: String,
    path: Option<String>,
) -> AppResult<String> {
    security::ensure_unlocked(&state)?;
    let (dev, serial) = android_device(&state, &device_id)?;
    let network = state.adb.network_summary(&serial).await.unwrap_or_default();
    let apps = state
        .adb
        .list_apps(&serial, false)
        .await
        .unwrap_or_default();
    let target = match path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) {
        Some(p) => {
            let pb = PathBuf::from(&p);
            if !pb.is_absolute() {
                return Err(coded("invalid_arguments", "Export path must be absolute."));
            }
            pb.with_extension("json")
        }
        None => {
            let dir = state.data_dir.join("reports");
            std::fs::create_dir_all(&dir)?;
            dir.join(format!(
                "mirrora-report-{}.json",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ))
        }
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut final_path = target.clone();
    if final_path.exists() {
        let stem = target
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "report".into());
        let parent = target.parent().unwrap_or(Path::new("."));
        for i in 1..=9999 {
            let c = parent.join(format!("{stem} ({i}).json"));
            if !c.exists() {
                final_path = c;
                break;
            }
        }
    }
    let report = serde_json::json!({
        "product": "MIRRORA",
        "version": mirrora_core::APP_VERSION,
        "generatedAt": now_ms(),
        "note": "Diagnostic report generated locally by MIRRORA. It contains no credentials, private keys, pairing codes, clipboard contents or audit log.",
        "device": dev,
        "network": network,
        "userInstalledApps": apps,
    });
    let json = serde_json::to_string_pretty(&report)?;
    std::fs::write(&final_path, json)?;
    state.audit(
        &app,
        "developer",
        "info",
        "You",
        "Diagnostic report exported",
        &format!(
            "Report for {} saved to {}.",
            dev.display_name(),
            final_path.display()
        ),
    );
    Ok(final_path.to_string_lossy().to_string())
}
