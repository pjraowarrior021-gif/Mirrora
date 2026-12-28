//! Security Center backend: audit log, Emergency Privacy Lock, PIN protection and health data.

use crate::error::{coded, AppResult};
use crate::link;
use crate::mirror;
use crate::state::AppState;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use mirrora_core::{now_ms, SupportStatus, ToolInfo};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

const PIN_HASH_KEY: &str = "privacy_pin_hash";
const MAX_UNLOCK_FAILURES: u32 = 5;
const UNLOCK_LOCKOUT_MS: i64 = 60_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyStatus {
    pub locked: bool,
    pub locked_at: Option<i64>,
    pub pin_set: bool,
    pub failed_attempts: u32,
    pub lockout_until: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthSnapshot {
    pub version: String,
    pub os: String,
    pub uptime_ms: i64,
    pub data_dir: String,
    pub recordings_dir: String,
    pub db_bytes: u64,
    pub audit_count: i64,
    pub device_count: i64,
    pub workflow_count: i64,
    pub active_mirrors: usize,
    pub active_transfers: usize,
    pub link_running: bool,
    pub privacy_locked: bool,
    pub identity_available: bool,
    pub memory_total_mb: Option<u64>,
    pub memory_available_mb: Option<u64>,
    pub low_resource_mode: bool,
    pub tools: Vec<ToolInfo>,
    pub features: std::collections::HashMap<String, SupportStatus>,
}

pub fn is_locked(state: &AppState) -> bool {
    state.privacy.lock().locked
}

pub fn ensure_unlocked(state: &AppState) -> AppResult<()> {
    if is_locked(state) {
        Err(coded(
            "privacy_locked",
            "Emergency Privacy Lock is active. Unlock MIRRORA to continue.",
        ))
    } else {
        Ok(())
    }
}

pub fn pin_is_set(state: &AppState) -> bool {
    state.db.kv_get(PIN_HASH_KEY).ok().flatten().is_some()
}

pub fn privacy_status(state: &AppState) -> PrivacyStatus {
    let p = state.privacy.lock().clone();
    PrivacyStatus {
        locked: p.locked,
        locked_at: p.locked_at,
        pin_set: pin_is_set(state),
        failed_attempts: p.failed_unlocks,
        lockout_until: p.lockout_until,
    }
}

fn emit_privacy(app: &AppHandle, state: &AppState) {
    let _ = app.emit("privacy-changed", privacy_status(state));
}

fn hash_pin(pin: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(pin.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| coded("internal", format!("Unable to hash PIN: {e}")))
}

fn verify_pin(pin: &str, encoded_hash: &str) -> bool {
    match PasswordHash::new(encoded_hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(pin.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub(crate) fn validate_privacy_secret(raw: &str) -> Result<String, &'static str> {
    let secret = raw.trim();
    let len = secret.chars().count();
    if !(4..=64).contains(&len) {
        return Err("The Emergency Privacy Lock PIN or passphrase must be 4–64 characters.");
    }
    if secret.chars().any(|c| c.is_control()) {
        return Err(
            "The Emergency Privacy Lock PIN or passphrase cannot contain control characters.",
        );
    }
    Ok(secret.to_string())
}

pub fn privacy_set_pin(
    app: &AppHandle,
    state: &AppState,
    pin: Option<String>,
) -> AppResult<PrivacyStatus> {
    ensure_unlocked(state)?;
    match pin {
        Some(raw) => {
            let pin =
                validate_privacy_secret(&raw).map_err(|msg| coded("invalid_arguments", msg))?;
            let hash = hash_pin(&pin)?;
            state.db.kv_set(PIN_HASH_KEY, &hash)?;
            state.audit(app, "security", "warning", "You", "Privacy Lock secret changed", "A new PIN/passphrase was set for Emergency Privacy Lock. It is stored only as an Argon2id hash.");
        }
        None => {
            state.db.kv_delete(PIN_HASH_KEY)?;
            state.audit(
                app,
                "security",
                "warning",
                "You",
                "Privacy Lock PIN removed",
                "Emergency Privacy Lock can now be released without a PIN on this computer.",
            );
        }
    }
    emit_privacy(app, state);
    Ok(privacy_status(state))
}

pub fn privacy_lock(app: &AppHandle, state: &Arc<AppState>) {
    {
        let mut p = state.privacy.lock();
        if p.locked {
            return;
        }
        p.locked = true;
        p.locked_at = Some(now_ms());
    }

    // 1. Stop every mirror/recording process.
    mirror::kill_all(state, "emergency privacy lock");

    // 2. Pause running transfers and close the Link listener and all sessions.
    let transfer_ids: Vec<String> = crate::files::list_transfers(state)
        .into_iter()
        .filter(|r| r.status == "active" || r.status == "queued")
        .map(|r| r.id)
        .collect();
    let mut paused = 0usize;
    for id in &transfer_ids {
        if state.transfers.pause(id) {
            paused += 1;
        }
    }
    link::emergency_shutdown(app, state);

    // 3. Turn off clipboard exchange globally and for every device.
    {
        let mut s = state.settings.write();
        s.clipboard_sync_enabled = false;
        s.clipboard_auto_apply = false;
    }
    state.persist_settings(app);
    if let Ok(devices) = crate::devices::load_all(&state.db) {
        for mut dev in devices {
            let mut changed = false;
            for perm in [
                mirrora_core::Permission::Clipboard,
                mirrora_core::Permission::PersistentSession,
            ] {
                if dev.has_permission(perm, now_ms()) {
                    dev.revoke(perm);
                    changed = true;
                }
            }
            if dev.clipboard_sync {
                dev.clipboard_sync = false;
                changed = true;
            }
            if changed {
                dev.updated_at = now_ms();
                let _ = crate::devices::store(&state.db, &dev);
                let _ = app.emit("device-updated", &dev);
            }
        }
    }
    *state.last_clipboard.lock() = None;

    state.audit(
        app,
        "security",
        "critical",
        "You",
        "Emergency Privacy Lock engaged",
        &format!("All mirror windows were closed, {} active transfer(s) were paused, the Link listener and sessions were stopped, and clipboard exchange was switched off.", paused),
    );
    emit_privacy(app, state);
    let _ = app.emit("privacy-lock-engaged", ());
}

pub fn privacy_unlock(
    app: &AppHandle,
    state: &AppState,
    pin: Option<String>,
) -> AppResult<PrivacyStatus> {
    let now = now_ms();
    {
        let p = state.privacy.lock().clone();
        if !p.locked {
            return Ok(privacy_status(state));
        }
        if let Some(until) = p.lockout_until {
            if until > now {
                let secs = (until - now) / 1000 + 1;
                return Err(coded(
                    "rate_limited",
                    format!("Too many incorrect PIN attempts. Try again in {secs} seconds."),
                ));
            }
        }
    }
    let stored = state.db.kv_get(PIN_HASH_KEY).ok().flatten();
    if let Some(hash) = stored {
        let candidate = pin.unwrap_or_default();
        if candidate.trim().is_empty() {
            return Err(coded(
                "pin_required",
                "Enter your Emergency Privacy Lock PIN to unlock MIRRORA.",
            ));
        }
        if !verify_pin(candidate.trim(), &hash) {
            let mut p = state.privacy.lock();
            p.failed_unlocks += 1;
            let attempts = p.failed_unlocks;
            if attempts >= MAX_UNLOCK_FAILURES {
                p.failed_unlocks = 0;
                p.lockout_until = Some(now + UNLOCK_LOCKOUT_MS);
                drop(p);
                state.audit(
                    app,
                    "security",
                    "critical",
                    "System",
                    "Privacy Lock unlock locked out",
                    "Five incorrect PIN attempts were made. Unlocking is paused for 60 seconds.",
                );
                emit_privacy(app, state);
                return Err(coded(
                    "rate_limited",
                    "Too many incorrect PIN attempts. Unlocking is paused for 60 seconds.",
                ));
            }
            drop(p);
            state.audit(
                app,
                "security",
                "warning",
                "System",
                "Privacy Lock unlock failed",
                &format!(
                    "An incorrect PIN was entered ({attempts} of {MAX_UNLOCK_FAILURES} attempts)."
                ),
            );
            emit_privacy(app, state);
            return Err(coded(
                "invalid_pin",
                format!(
                    "Incorrect PIN. {} attempt(s) remaining.",
                    MAX_UNLOCK_FAILURES - attempts
                ),
            ));
        }
    }
    {
        let mut p = state.privacy.lock();
        p.locked = false;
        p.locked_at = None;
        p.failed_unlocks = 0;
        p.lockout_until = None;
    }
    state.audit(app, "security", "info", "You", "Emergency Privacy Lock released", "MIRRORA is unlocked. Mirrors, the Link listener and clipboard exchange stay off until you enable them again.");
    emit_privacy(app, state);
    Ok(privacy_status(state))
}

// ---------------- Audit log ----------------

pub fn list_audit(
    state: &AppState,
    limit: Option<u32>,
    category: Option<String>,
    severity: Option<String>,
    query: Option<String>,
) -> AppResult<Vec<mirrora_core::AuditEntry>> {
    let mut entries = state
        .db
        .list_audit(limit.unwrap_or(4000).clamp(1, 20_000) as usize)?;
    if let Some(cat) = category.filter(|c| !c.is_empty() && c != "all") {
        entries.retain(|e| e.category == cat);
    }
    if let Some(sev) = severity.filter(|s| !s.is_empty() && s != "all") {
        entries.retain(|e| e.severity == sev);
    }
    if let Some(q) = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty())
    {
        entries.retain(|e| {
            e.action.to_lowercase().contains(&q)
                || e.detail.to_lowercase().contains(&q)
                || e.actor.to_lowercase().contains(&q)
                || e.category.to_lowercase().contains(&q)
        });
    }
    Ok(entries)
}

pub fn clear_audit(app: &AppHandle, state: &AppState) -> AppResult<()> {
    state.db.clear_audit()?;
    state.audit(
        app,
        "security",
        "warning",
        "You",
        "Audit log cleared",
        "All previous audit entries were deleted by the user.",
    );
    Ok(())
}

pub fn export_audit(app: &AppHandle, state: &AppState, path: Option<String>) -> AppResult<String> {
    let entries = state.db.list_audit(20_000)?;
    let target = match path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty()) {
        Some(p) => {
            let pb = std::path::PathBuf::from(&p);
            if !pb.is_absolute() {
                return Err(coded("invalid_arguments", "Export path must be absolute."));
            }
            // Force a .json extension, replacing any user-supplied extension.
            pb.with_extension("json")
        }
        None => {
            let dir = state.data_dir.join("exports");
            std::fs::create_dir_all(&dir)?;
            dir.join(format!(
                "mirrora-audit-{}.json",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ))
        }
    };
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let payload = serde_json::json!({
        "product": "MIRRORA",
        "version": mirrora_core::APP_VERSION,
        "exportedAt": now_ms(),
        "count": entries.len(),
        "entries": entries,
    });
    let json = serde_json::to_string_pretty(&payload)?;
    let final_path = unique_destination(&target);
    std::fs::write(&final_path, json)?;
    state.audit(
        app,
        "security",
        "info",
        "You",
        "Audit log exported",
        &format!(
            "{} entries exported as plaintext JSON to {}.",
            entries.len(),
            final_path.display()
        ),
    );
    Ok(final_path.to_string_lossy().to_string())
}

fn unique_destination(target: &std::path::Path) -> std::path::PathBuf {
    if !target.exists() {
        return target.to_path_buf();
    }
    let stem = target
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "export".into());
    let ext = target
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "json".into());
    let parent = target.parent().unwrap_or(std::path::Path::new("."));
    for i in 1..=9999 {
        let candidate = parent.join(format!("{stem} ({i}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-{}.{ext}", mirrora_core::new_id()))
}

/// Prune audit entries older than the configured retention.
pub fn apply_audit_retention(state: &AppState) {
    let days = state.settings.read().audit_retention_days as i64;
    let cutoff = now_ms() - days.max(1) * 24 * 3600 * 1000;
    if let Ok(conn) = state.db.lock().execute(
        "DELETE FROM audit_log WHERE ts < ?1",
        rusqlite::params![cutoff],
    ) {
        let _ = conn;
    }
}

// ---------------- Health ----------------

#[cfg(windows)]
fn memory_info() -> (Option<u64>, Option<u64>) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    // SAFETY: MEMORYSTATUSEX is a plain-old-data struct with dwLength initialized as required.
    let ok = unsafe { GlobalMemoryStatusEx(&mut mem) };
    if ok != 0 {
        (
            Some(mem.ullTotalPhys / (1024 * 1024)),
            Some(mem.ullAvailPhys / (1024 * 1024)),
        )
    } else {
        (None, None)
    }
}

#[cfg(target_os = "linux")]
fn memory_info() -> (Option<u64>, Option<u64>) {
    let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
        return (None, None);
    };
    let mut total_kb: Option<u64> = None;
    let mut avail_kb: Option<u64> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|v| v.parse().ok());
        }
    }
    (total_kb.map(|k| k / 1024), avail_kb.map(|k| k / 1024))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn memory_info() -> (Option<u64>, Option<u64>) {
    (None, None)
}

pub fn health_snapshot(state: &AppState) -> HealthSnapshot {
    let db_path = state.data_dir.join("mirrora.db");
    let mut db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
    for suffix in ["-wal", "-shm"] {
        db_bytes += std::fs::metadata(format!("{}{suffix}", db_path.display()))
            .map(|m| m.len())
            .unwrap_or(0);
    }
    let (total, avail) = memory_info();
    let settings = state.settings.read().clone();
    HealthSnapshot {
        version: mirrora_core::APP_VERSION.to_string(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        uptime_ms: now_ms() - state.started_at,
        data_dir: state.data_dir.to_string_lossy().to_string(),
        recordings_dir: state.recordings_dir.to_string_lossy().to_string(),
        db_bytes,
        audit_count: state.db.count("audit_log").unwrap_or(0),
        device_count: state.db.count("devices").unwrap_or(0),
        workflow_count: state.db.count("workflows").unwrap_or(0),
        active_mirrors: state.mirrors.lock().len(),
        active_transfers: state.transfers.active_count(),
        link_running: link::server_running(state),
        privacy_locked: is_locked(state),
        identity_available: state.identity.is_some(),
        memory_total_mb: total,
        memory_available_mb: avail,
        low_resource_mode: settings.low_resource_mode,
        tools: mirrora_adb::tool_report(),
        features: mirrora_core::feature_checklist(),
    }
}

#[cfg(test)]
mod security_tests {
    use super::{hash_pin, validate_privacy_secret, verify_pin};

    #[test]
    fn validates_pins_and_passphrases() {
        assert!(validate_privacy_secret("1234").is_ok());
        assert!(validate_privacy_secret("Correct-Horse-Battery-99!").is_ok());
        assert!(validate_privacy_secret("123").is_err());
        assert!(validate_privacy_secret(&"a".repeat(65)).is_err());
        assert!(validate_privacy_secret("1234\n56").is_err());
    }

    #[test]
    fn argon2id_round_trips_passphrase_and_rejects_mismatch() {
        let h = hash_pin("Mirrora-Pass!2026").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_pin("Mirrora-Pass!2026", &h));
        assert!(!verify_pin("Mirrora-Pass!2027", &h));
        assert!(!verify_pin("1234", &h));
    }
}
