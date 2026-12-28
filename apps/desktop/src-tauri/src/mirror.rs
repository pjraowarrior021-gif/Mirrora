//! Mirror Studio backend: scrcpy process supervision, profiles, screenshots, recordings and
//! multi-screen spaces. scrcpy is launched as an external process with a validated argument
//! vector; MIRRORA never executes a host shell to start it.

use crate::devices;
use crate::error::{coded, AppResult};
use crate::state::AppState;
use mirrora_adb::scrcpy::{build_scrcpy_args, built_in_profiles, ScrcpyOptions, ScrcpyProfile};
use mirrora_core::{new_id, now_ms, DeviceStatus, Permission, Session, TrustState};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub struct MirrorRuntime {
    pub info: MirrorInfo,
    pub child: Arc<Mutex<Child>>,
    pub stop_requested: Arc<AtomicBool>,
    pub stop_reason: Mutex<String>,
    pub session_id: String,
    pub log_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorInfo {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub serial: String,
    pub pid: u32,
    pub started_at: i64,
    pub recording: bool,
    pub record_path: Option<String>,
    pub record_format: Option<String>,
    pub profile_name: String,
    pub no_window: bool,
    pub window_title: String,
    pub audio: bool,
    pub control: bool,
    pub experimental_virtual_display: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingRequest {
    pub file_name: Option<String>,
    pub format: Option<String>,
    pub no_window: Option<bool>,
    pub time_limit_s: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartMirrorRequest {
    pub device_id: String,
    pub profile_id: Option<String>,
    pub options: Option<ScrcpyOptions>,
    /// "mirror" | "multi" | "recording" | "automation"
    pub origin: Option<String>,
    pub record: Option<RecordingRequest>,
}

// ---------- Profiles ----------

pub fn custom_profiles(db: &crate::db::Db) -> AppResult<Vec<ScrcpyProfile>> {
    let mut list: Vec<ScrcpyProfile> = db.list_json("profiles", "updated_at DESC")?;
    list.sort_by_key(|a| a.name.to_lowercase());
    Ok(list)
}

pub fn all_profiles(state: &AppState) -> AppResult<Vec<ScrcpyProfile>> {
    let mut profiles = built_in_profiles(0);
    profiles.extend(custom_profiles(&state.db)?);
    Ok(profiles)
}

pub fn profile_ids(state: &AppState) -> AppResult<Vec<String>> {
    Ok(all_profiles(state)?.into_iter().map(|p| p.id).collect())
}

pub fn find_profile(state: &AppState, id: &str) -> AppResult<Option<ScrcpyProfile>> {
    Ok(all_profiles(state)?.into_iter().find(|p| p.id == id))
}

pub fn save_profile(
    app: &AppHandle,
    state: &AppState,
    mut profile: ScrcpyProfile,
) -> AppResult<ScrcpyProfile> {
    let name = profile.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(coded(
            "invalid_arguments",
            "Profile name must be 1–60 characters.",
        ));
    }
    if profile.description.chars().count() > 300 {
        return Err(coded(
            "invalid_arguments",
            "Profile description must be 300 characters or fewer.",
        ));
    }
    if profile.id.starts_with("builtin-") {
        return Err(coded(
            "invalid_arguments",
            "Built-in profiles cannot be modified. Duplicate it as a custom profile instead.",
        ));
    }
    // Validate the full option set by building arguments (also validates crop, codecs, etc.).
    build_scrcpy_args(&profile.options).map_err(|e| coded("invalid_arguments", e.to_string()))?;
    let now = now_ms();
    let existing = if profile.id.is_empty() {
        None
    } else {
        state
            .db
            .get_json::<ScrcpyProfile>("profiles", &profile.id)?
    };
    profile.name = name;
    profile.description = profile.description.trim().to_string();
    profile.built_in = false;
    match existing {
        Some(prev) => {
            profile.id = prev.id;
            profile.created_at = prev.created_at;
        }
        None => {
            profile.id = if profile.id.is_empty() {
                format!("custom-{}", new_id())
            } else {
                profile.id
            };
            profile.created_at = now;
        }
    }
    profile.updated_at = now;
    state
        .db
        .put_json("profiles", &profile.id, &profile, "updated_at")?;
    state.audit(
        app,
        "mirroring",
        "info",
        "You",
        "Mirror profile saved",
        &format!("Profile “{}” was saved.", profile.name),
    );
    Ok(profile)
}

pub fn delete_profile(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    if id.starts_with("builtin-") {
        return Err(coded(
            "invalid_arguments",
            "Built-in profiles cannot be deleted.",
        ));
    }
    if state.settings.read().default_mirror_profile_id == id {
        return Err(coded(
            "invalid_arguments",
            "This profile is the default. Choose another default in Settings first.",
        ));
    }
    if state
        .db
        .get_json::<ScrcpyProfile>("profiles", id)?
        .is_none()
    {
        return Err(coded("not_found", "Profile not found."));
    }
    state.db.delete_row("profiles", id)?;
    state.audit(
        app,
        "mirroring",
        "info",
        "You",
        "Mirror profile deleted",
        &format!("Custom profile {id} was deleted."),
    );
    Ok(())
}

// ---------- scrcpy supervision ----------

fn sanitize_file_stem(input: &str) -> String {
    let cleaned: String = input
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let truncated: String = trimmed.chars().take(60).collect();
    if truncated.is_empty() {
        "recording".into()
    } else {
        truncated
    }
}

pub fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let candidate = dir.join(format!("{stem}.{ext}"));
    if !candidate.exists() {
        return candidate;
    }
    for i in 1..=9999 {
        let p = dir.join(format!("{stem} ({i}).{ext}"));
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{stem}-{}.{ext}", new_id()))
}

pub fn list_active_info(state: &AppState) -> Vec<MirrorInfo> {
    let mut list: Vec<MirrorInfo> = state
        .mirrors
        .lock()
        .values()
        .map(|m| m.info.clone())
        .collect();
    list.sort_by_key(|m| m.started_at);
    list
}

fn emit_mirrors(app: &AppHandle, state: &AppState) {
    let _ = app.emit("mirrors-changed", list_active_info(state));
}

pub async fn start_mirror(
    app: AppHandle,
    state: Arc<AppState>,
    req: StartMirrorRequest,
) -> AppResult<MirrorInfo> {
    crate::security::ensure_unlocked(&state)?;
    let now = now_ms();
    let dev = devices::get(&state, &req.device_id)?;
    if dev.trust == TrustState::Revoked {
        return Err(coded(
            "revoked",
            "This device has been revoked. Restore trust before mirroring.",
        ));
    }
    if dev.trust != TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "Authorize or pair this device before mirroring.",
        ));
    }
    if !dev.online || dev.status != DeviceStatus::Online {
        return Err(coded(
            "device_unavailable",
            "The device is not online. Reconnect it and try again.",
        ));
    }
    if !dev.kind.is_android() {
        return Err(coded("unsupported", "MIRRORA Link screen transport is not implemented; screen mirroring is available for ADB-authorized Android devices."));
    }
    let serial = dev
        .serial
        .clone()
        .ok_or_else(|| coded("device_unavailable", "The device has no ADB serial."))?;
    if !dev.has_permission(Permission::ScreenView, now) {
        return Err(coded(
            "permission_denied",
            "Screen viewing permission is required. Grant it on the device's detail panel first.",
        ));
    }
    let scrcpy_bin = mirrora_adb::resolve_tool("scrcpy", "MIRRORA_SCRCPY")
        .ok_or_else(|| coded("tool_missing", "scrcpy was not found. Install scrcpy 3+ and make sure it is on PATH, or set MIRRORA_SCRCPY."))?;

    // Resolve options from an explicit override or a saved profile.
    let (mut opts, profile_name) = match (&req.options, &req.profile_id) {
        (Some(o), _) => (o.clone(), "Custom".to_string()),
        (None, pid) => {
            let target_id = pid
                .clone()
                .unwrap_or_else(|| state.settings.read().default_mirror_profile_id.clone());
            match find_profile(&state, &target_id)? {
                Some(p) => (p.options.clone(), p.name),
                None => {
                    return Err(coded(
                        "not_found",
                        "The selected mirror profile no longer exists.",
                    ))
                }
            }
        }
    };

    // Permission gating: requested capabilities are removed unless the matching permission exists.
    let mut notes: Vec<String> = Vec::new();
    if opts.control && !dev.has_permission(Permission::RemoteInput, now) {
        opts.control = false;
        notes.push("Remote input was disabled: the Remote input permission is not granted.".into());
    }
    if opts.audio && !dev.has_permission(Permission::Audio, now) {
        opts.audio = false;
        notes.push(
            "Audio forwarding was disabled: the Audio access permission is not granted.".into(),
        );
    }
    if opts.clipboard_autosync && !dev.has_permission(Permission::Clipboard, now) {
        opts.clipboard_autosync = false;
        notes.push(
            "Clipboard autosync was disabled: the Clipboard access permission is not granted."
                .into(),
        );
    }

    let display_name = dev.display_name().to_string();
    let default_title = format!("MIRRORA · {display_name}");
    let window_title = opts
        .window_title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| default_title.clone());
    opts.window_title = Some(window_title.clone());

    let origin = req.origin.clone().unwrap_or_else(|| "mirror".into());
    let mut recording = req.record.is_some() || opts.record_path.is_some();
    let mut record_format = opts.record_format.clone();

    if let Some(rec) = &req.record {
        let fmt = rec
            .format
            .clone()
            .unwrap_or_else(|| "mp4".into())
            .to_lowercase();
        if fmt != "mp4" && fmt != "mkv" {
            return Err(coded(
                "invalid_arguments",
                "Recording format must be mp4 or mkv.",
            ));
        }
        std::fs::create_dir_all(&state.recordings_dir)?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let raw_name = rec
            .file_name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{}-{}",
                    sanitize_file_stem(&device_safe(&display_name)),
                    stamp
                )
            });
        let stem = sanitize_file_stem(&raw_name);
        let path = unique_path(&state.recordings_dir, &stem, &fmt);
        opts.record_path = Some(path.to_string_lossy().to_string());
        opts.record_format = Some(fmt.clone());
        record_format = Some(fmt);
        if let Some(nw) = rec.no_window {
            opts.no_window = nw;
        }
        if let Some(t) = rec.time_limit_s {
            opts.time_limit_s = Some(t.clamp(1, 86_400));
        }
        if opts.no_window && opts.time_limit_s.is_none() {
            return Err(coded(
                "invalid_arguments",
                "Headless recording needs a duration limit so it cannot run invisibly forever.",
            ));
        }
        recording = true;
    } else {
        // Recording started via options (e.g. from a custom profile) still needs a bounded headless mode.
        if opts.no_window && opts.record_path.is_some() && opts.time_limit_s.is_none() {
            return Err(coded(
                "invalid_arguments",
                "Headless recording needs a duration limit.",
            ));
        }
    }
    if opts.new_display.is_some() {
        notes.push("Virtual display (--new-display) is experimental and depends on the device's Android build.".into());
    }

    let args = build_scrcpy_args(&opts).map_err(|e| coded("invalid_arguments", e.to_string()))?;
    let session_id = new_id();
    let logs_dir = state.data_dir.join("logs");
    std::fs::create_dir_all(&logs_dir)?;
    let log_path = logs_dir.join(format!("mirror-{session_id}.log"));
    let log_file = std::fs::File::create(&log_path)?;

    let mut cmd = Command::new(&scrcpy_bin);
    cmd.arg("-s").arg(&serial).args(&args);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));
    if state.adb.binary().is_file() {
        cmd.env("ADB", state.adb.binary());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Hide scrcpy's console window while keeping its SDL mirror window visible.
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd.spawn().map_err(|e| {
        coded(
            "tool_missing",
            format!("Unable to start scrcpy at {}: {e}", scrcpy_bin.display()),
        )
    })?;
    let pid = child.id();

    // Brief startup probe so immediate failures (device gone, bad option) are reported truthfully.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    if let Ok(Some(status)) = child.try_wait() {
        let log = std::fs::read_to_string(&log_path).unwrap_or_default();
        let _ = std::fs::remove_file(&log_path);
        let detail = summarize_log(&log);
        let msg = if detail.is_empty() {
            format!("scrcpy exited immediately (exit code {:?}).", status.code())
        } else {
            format!("scrcpy exited immediately: {detail}")
        };
        state.audit(
            &app,
            "mirroring",
            "warning",
            "System",
            "Mirror failed to start",
            &format!("{display_name}: {msg}"),
        );
        return Err(coded("mirror_failed", msg));
    }

    let started_at = now_ms();
    let info = MirrorInfo {
        id: session_id.clone(),
        device_id: dev.id.clone(),
        device_name: display_name.clone(),
        serial: serial.clone(),
        pid,
        started_at,
        recording,
        record_path: opts.record_path.clone(),
        record_format: record_format.clone(),
        profile_name: profile_name.clone(),
        no_window: opts.no_window,
        window_title: window_title.clone(),
        audio: opts.audio,
        control: opts.control,
        experimental_virtual_display: opts.new_display.is_some(),
        notes: notes.clone(),
    };

    let kind = if recording { "recording" } else { "mirror" };
    let mut detail = format!("{profile_name} profile · scrcpy {}", args.join(" "));
    if detail.chars().count() > 320 {
        detail = detail.chars().take(317).collect::<String>() + "…";
    }
    if !notes.is_empty() {
        detail.push_str(" · ");
        detail.push_str(&notes.join(" "));
    }
    let session = Session {
        id: session_id.clone(),
        device_id: dev.id.clone(),
        device_name: display_name.clone(),
        kind: kind.to_string(),
        transport: dev.transport.label().to_string(),
        status: "active".into(),
        started_at,
        ended_at: None,
        detail: detail.clone(),
    };
    state
        .db
        .put_json("sessions", &session.id, &session, "started_at")?;

    let rt = Arc::new(MirrorRuntime {
        info: info.clone(),
        child: Arc::new(Mutex::new(child)),
        stop_requested: Arc::new(AtomicBool::new(false)),
        stop_reason: Mutex::new(String::new()),
        session_id: session_id.clone(),
        log_path: log_path.clone(),
    });
    state.mirrors.lock().insert(session_id.clone(), rt.clone());

    let action = if recording {
        "Recording started"
    } else {
        "Mirror session started"
    };
    let audit_detail = match &info.record_path {
        Some(p) if recording => format!("{display_name} · {profile_name} profile · saving to {p}"),
        _ => format!(
            "{display_name} · {profile_name} profile ({})",
            if opts.control {
                "control on"
            } else {
                "view only"
            }
        ),
    };
    state.audit(&app, "mirroring", "info", "You", action, &audit_detail);
    let _ = app.emit("session-updated", &session);
    emit_mirrors(&app, &state);
    let origin_for_event = origin.clone();
    if origin_for_event != "mirror" && origin_for_event != "recording" {
        // Multi-screen/automation callers still receive the usual mirrors-changed event.
    }

    spawn_monitor(app.clone(), state.clone(), rt);
    Ok(info)
}

fn summarize_log(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let tail: Vec<&str> = lines.iter().rev().take(5).rev().cloned().collect();
    let text = tail.join(" | ");
    text.chars().take(400).collect()
}

fn spawn_monitor(app: AppHandle, state: Arc<AppState>, rt: Arc<MirrorRuntime>) {
    tauri::async_runtime::spawn(async move {
        let mut exit_success = false;
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let status = {
                let mut child = rt.child.lock();
                child.try_wait()
            };
            match status {
                Ok(Some(s)) => {
                    exit_success = s.success();
                    break;
                }
                Ok(None) => {}
                Err(_) => break,
            }
        }
        let stopped = rt.stop_requested.load(Ordering::SeqCst);
        let reason = rt.stop_reason.lock().clone();
        state.mirrors.lock().remove(&rt.session_id);
        let log = std::fs::read_to_string(&rt.log_path).unwrap_or_default();
        let _ = std::fs::remove_file(&rt.log_path);
        let ok = stopped || exit_success;
        let (status, detail) = if ok {
            (
                "completed",
                if stopped && !reason.is_empty() {
                    format!("Session stopped ({reason}).")
                } else {
                    "scrcpy exited normally.".to_string()
                },
            )
        } else {
            let tail = summarize_log(&log);
            (
                "failed",
                if tail.is_empty() {
                    "scrcpy exited unexpectedly.".to_string()
                } else {
                    format!("scrcpy exited unexpectedly: {tail}")
                },
            )
        };
        if let Ok(Some(mut session)) = state.db.get_json::<Session>("sessions", &rt.session_id) {
            session.status = status.to_string();
            session.ended_at = Some(now_ms());
            if status == "failed" {
                session.detail = format!(
                    "{} · {detail}",
                    session.detail.chars().take(180).collect::<String>()
                );
            }
            let _ = state
                .db
                .put_json("sessions", &session.id, &session, "started_at");
            let _ = app.emit("session-updated", &session);
        }
        state.audit(
            &app,
            "mirroring",
            if ok { "info" } else { "warning" },
            "System",
            if ok {
                "Mirror session ended"
            } else {
                "Mirror session failed"
            },
            &format!(
                "{} ({}){}",
                rt.info.device_name,
                rt.info.profile_name,
                if status == "completed" {
                    String::new()
                } else {
                    format!(": {detail}")
                }
            ),
        );
        if !ok {
            let _ = app.emit("toast", &serde_json::json!({"kind": "error", "title": "Mirror session failed", "message": format!("{}: {detail}", rt.info.device_name)}));
        }
        emit_mirrors(&app, &state);
        if rt.info.recording {
            let _ = app.emit("recordings-changed", ());
        }
    });
}

pub fn stop_mirror(
    app: &AppHandle,
    state: &AppState,
    session_id: &str,
    reason: &str,
) -> AppResult<()> {
    let rt = state
        .mirrors
        .lock()
        .get(session_id)
        .cloned()
        .ok_or_else(|| coded("not_found", "No active mirror session with that id."))?;
    rt.stop_requested.store(true, Ordering::SeqCst);
    *rt.stop_reason.lock() = reason.to_string();
    let mut child = rt.child.lock();
    let _ = child.kill();
    let _ = app;
    Ok(())
}

pub fn stop_all_mirrors(app: &AppHandle, state: &AppState) -> AppResult<()> {
    let ids: Vec<String> = state.mirrors.lock().keys().cloned().collect();
    for id in ids {
        let _ = stop_mirror(app, state, &id, "stopped by user");
    }
    Ok(())
}

/// Kill every mirror child process synchronously (used on app exit and emergency privacy lock).
pub fn kill_all(state: &AppState, reason: &str) {
    let runtimes: Vec<Arc<MirrorRuntime>> = state.mirrors.lock().values().cloned().collect();
    for rt in runtimes {
        rt.stop_requested.store(true, Ordering::SeqCst);
        *rt.stop_reason.lock() = reason.to_string();
        if let Some(mut child) = rt.child.try_lock_for(Duration::from_millis(200)) {
            let _ = child.kill();
        }
    }
}

pub fn shutdown(state: &AppState) {
    let runtimes: Vec<Arc<MirrorRuntime>> = state.mirrors.lock().values().cloned().collect();
    for rt in runtimes {
        rt.stop_requested.store(true, Ordering::SeqCst);
        *rt.stop_reason.lock() = "MIRRORA is closing".into();
        let mut child = rt.child.lock();
        let _ = child.kill();
    }
}

// ---------- Screenshots ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotResult {
    pub path: String,
    pub data_url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

fn png_dimensions(bytes: &[u8]) -> (Option<u32>, Option<u32>) {
    if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        (Some(w), Some(h))
    } else {
        (None, None)
    }
}

fn device_safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = s.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "device".into()
    } else {
        trimmed.chars().take(28).collect()
    }
}

pub async fn take_screenshot(
    app: AppHandle,
    state: Arc<AppState>,
    device_id: String,
) -> AppResult<ScreenshotResult> {
    crate::security::ensure_unlocked(&state)?;
    let dev = devices::get(&state, &device_id)?;
    if dev.trust != TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "Authorize or pair this device before capturing its screen.",
        ));
    }
    if !dev.online || dev.status != DeviceStatus::Online {
        return Err(coded("device_unavailable", "The device is not online."));
    }
    if !dev.has_permission(Permission::ScreenView, now_ms()) {
        return Err(coded(
            "permission_denied",
            "Screen viewing permission is required to take a screenshot.",
        ));
    }
    let serial = dev.serial.clone().ok_or_else(|| {
        coded(
            "unsupported",
            "Screenshots require an ADB-authorized Android device.",
        )
    })?;
    let bytes = state
        .adb
        .screenshot_png(&serial)
        .await
        .map_err(crate::error::from_adb)?;
    let dir = state.data_dir.join("screenshots");
    std::fs::create_dir_all(&dir)?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let path = unique_path(
        &dir,
        &format!("mirrora-{}-{stamp}", device_safe(dev.display_name())),
        "png",
    );
    std::fs::write(&path, &bytes)?;
    let (width, height) = png_dimensions(&bytes);
    use base64::Engine as _;
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    );
    state.audit(
        &app,
        "mirroring",
        "info",
        "You",
        "Screenshot captured",
        &format!("{} · saved to {}", dev.display_name(), path.display()),
    );
    Ok(ScreenshotResult {
        path: path.to_string_lossy().to_string(),
        data_url,
        width,
        height,
    })
}

// ---------- Recordings ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingInfo {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_at: i64,
    pub format: String,
}

pub fn list_recordings(state: &AppState) -> AppResult<Vec<RecordingInfo>> {
    let dir = &state.recordings_dir;
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let format = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if format != "mp4" && format != "mkv" {
            continue;
        }
        let meta = entry.metadata()?;
        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push(RecordingInfo {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            path: path.to_string_lossy().to_string(),
            size_bytes: meta.len(),
            modified_at,
            format,
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.modified_at));
    Ok(out)
}

pub fn delete_recording(app: &AppHandle, state: &AppState, path: String) -> AppResult<()> {
    let canonical_dir = std::fs::canonicalize(&state.recordings_dir)
        .map_err(|_| coded("not_found", "Recordings folder does not exist."))?;
    let canonical_file =
        std::fs::canonicalize(&path).map_err(|_| coded("not_found", "Recording not found."))?;
    if canonical_file.parent() != Some(canonical_dir.as_path()) {
        return Err(coded(
            "invalid_arguments",
            "Only recordings inside MIRRORA's recordings folder can be deleted.",
        ));
    }
    let ext = canonical_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "mp4" && ext != "mkv" {
        return Err(coded(
            "invalid_arguments",
            "Only MP4 and MKV recordings can be deleted here.",
        ));
    }
    std::fs::remove_file(&canonical_file)?;
    state.audit(
        app,
        "mirroring",
        "warning",
        "You",
        "Recording deleted",
        &format!("Deleted recording {}", canonical_file.display()),
    );
    let _ = app.emit("recordings-changed", ());
    Ok(())
}

// ---------- Sessions list ----------

pub fn list_sessions(state: &AppState, limit: Option<u32>) -> AppResult<Vec<Session>> {
    let mut sessions: Vec<Session> = state.db.list_json("sessions", "started_at DESC")?;
    sessions.truncate(limit.unwrap_or(120).clamp(1, 500) as usize);
    Ok(sessions)
}

// ---------- Multi-Screen Studio spaces ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub device_ids: Vec<String>,
    #[serde(default = "default_layout")]
    pub layout: String,
    #[serde(default = "default_columns")]
    pub columns: u32,
    pub profile_id: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
}

fn default_layout() -> String {
    "grid".into()
}
fn default_columns() -> u32 {
    2
}

pub fn list_spaces(state: &AppState) -> AppResult<Vec<Space>> {
    let mut spaces: Vec<Space> = state.db.list_json("spaces", "updated_at DESC")?;
    spaces.sort_by_key(|a| a.name.to_lowercase());
    Ok(spaces)
}

pub fn save_space(_app: &AppHandle, state: &AppState, mut space: Space) -> AppResult<Space> {
    let name = space.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(coded(
            "invalid_arguments",
            "Space name must be 1–60 characters.",
        ));
    }
    if space.description.chars().count() > 240 {
        return Err(coded(
            "invalid_arguments",
            "Space description must be 240 characters or fewer.",
        ));
    }
    if !["grid", "horizontal", "vertical"].contains(&space.layout.as_str()) {
        return Err(coded(
            "invalid_arguments",
            "Layout must be grid, horizontal or vertical.",
        ));
    }
    space.columns = space.columns.clamp(1, 4);
    let mut seen = Vec::new();
    for id in &space.device_ids {
        if !seen.contains(id) {
            seen.push(id.clone());
        }
    }
    space.device_ids = seen;
    if space.device_ids.is_empty() || space.device_ids.len() > 4 {
        return Err(coded(
            "invalid_arguments",
            "A space needs between 1 and 4 devices.",
        ));
    }
    for id in &space.device_ids {
        devices::get(state, id)?;
    }
    if let Some(pid) = &space.profile_id {
        if find_profile(state, pid)?.is_none() {
            return Err(coded(
                "invalid_arguments",
                "The selected profile no longer exists.",
            ));
        }
    }
    let now = now_ms();
    let existing = if space.id.is_empty() {
        None
    } else {
        state.db.get_json::<Space>("spaces", &space.id)?
    };
    space.name = name;
    space.description = space.description.trim().to_string();
    match existing {
        Some(prev) => {
            space.id = prev.id;
            space.created_at = prev.created_at;
        }
        None => {
            if space.id.is_empty() {
                space.id = format!("space-{}", new_id());
            }
            space.created_at = now;
        }
    }
    space.updated_at = now;
    state
        .db
        .put_json("spaces", &space.id, &space, "updated_at")?;
    Ok(space)
}

pub fn delete_space(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    let _ = app;
    if state.db.get_json::<Space>("spaces", id)?.is_none() {
        return Err(coded("not_found", "Space not found."));
    }
    state.db.delete_row("spaces", id)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub started: Vec<MirrorInfo>,
    pub errors: Vec<String>,
}

pub async fn restore_space(
    app: AppHandle,
    state: Arc<AppState>,
    id: String,
) -> AppResult<RestoreResult> {
    crate::security::ensure_unlocked(&state)?;
    let space = state
        .db
        .get_json::<Space>("spaces", &id)?
        .ok_or_else(|| coded("not_found", "Space not found."))?;
    let mut started = Vec::new();
    let mut errors = Vec::new();
    let active_ids: Vec<String> = state
        .mirrors
        .lock()
        .values()
        .map(|m| m.info.device_id.clone())
        .collect();
    for (index, device_id) in space.device_ids.iter().enumerate() {
        if active_ids.contains(device_id) {
            errors.push(format!(
                "{} already has an active mirror window.",
                device_id
            ));
            continue;
        }
        match devices::get(&state, device_id) {
            Ok(dev) => {
                let profile_id = space
                    .profile_id
                    .clone()
                    .or(dev.default_profile_id.clone())
                    .unwrap_or_else(|| state.settings.read().default_mirror_profile_id.clone());
                let mut options = match find_profile(&state, &profile_id)? {
                    Some(p) => p.options,
                    None => {
                        return Err(coded(
                            "not_found",
                            "The space's mirror profile no longer exists.",
                        ))
                    }
                };
                // Approximate tiling in the primary display area; scrcpy clamps windows to the screen.
                let (col, row) = if space.layout == "horizontal" {
                    (index as u32, 0)
                } else if space.layout == "vertical" {
                    (0, index as u32)
                } else {
                    (index as u32 % space.columns, index as u32 / space.columns)
                };
                options.window_width = Some(420);
                options.window_height = Some(470);
                options.window_x = Some(40 + (col as i32) * 440);
                options.window_y = Some(40 + (row as i32) * 490);
                options.no_window = false;
                let req = StartMirrorRequest {
                    device_id: device_id.clone(),
                    profile_id: None,
                    options: Some(options),
                    origin: Some("multi".into()),
                    record: None,
                };
                match start_mirror(app.clone(), state.clone(), req).await {
                    Ok(info) => started.push(info),
                    Err(e) => errors.push(format!("{}: {}", dev.display_name(), e.message)),
                }
            }
            Err(e) => errors.push(e.message),
        }
    }
    if started.is_empty() && !errors.is_empty() {
        return Err(coded("mirror_failed", errors.join(" ")));
    }
    if !started.is_empty() {
        state.audit(
            &app,
            "mirroring",
            "info",
            "You",
            "Space restored",
            &format!(
                "Space “{}” started {} mirror window(s).",
                space.name,
                started.len()
            ),
        );
    }
    Ok(RestoreResult { started, errors })
}
