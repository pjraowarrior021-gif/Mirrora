//! File Hub backend: remote browsing, verified resumable transfers (ADB) and the encrypted vault.

use crate::automation::{self, EventKind};
use crate::devices;
use crate::error::{coded, from_adb, from_transfer, AppError, AppResult};
use crate::security;
use crate::state::{load_vault_key, AppState};
use mirrora_adb::parse::{remote_join, shell_quote};
use mirrora_adb::RemoteEntry;
use mirrora_core::{new_id, now_ms, DeviceStatus, Permission, TrustState};
use mirrora_transfer::engine::numbered_remote_candidate;
use mirrora_transfer::vault::{self, VaultMeta};
use mirrora_transfer::{TransferDirection, TransferEvent, TransferRecord, TransferSpec};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub const MAX_VAULT_FILE_BYTES: u64 = 8 * 1024 * 1024 * 1024;

// ---------------- Remote browsing ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteListing {
    pub path: String,
    pub entries: Vec<RemoteEntry>,
}

fn file_device(state: &AppState, device_id: &str) -> AppResult<(mirrora_core::Device, String)> {
    let dev = devices::get(state, device_id)?;
    if dev.trust != TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "Authorize this device before accessing its files.",
        ));
    }
    if dev.id.starts_with("link:") {
        return Err(coded("unsupported", "File transfer over MIRRORA Link is not implemented. Use an ADB-authorized Android device."));
    }
    if !dev.online || dev.status != DeviceStatus::Online {
        return Err(coded("device_unavailable", "The device is not online."));
    }
    if !dev.has_permission(Permission::FileAccess, now_ms()) {
        return Err(coded(
            "permission_denied",
            "File access permission is required. Grant it on the device's detail panel first.",
        ));
    }
    let serial = dev
        .serial
        .clone()
        .ok_or_else(|| coded("unsupported", "This device has no ADB serial."))?;
    Ok((dev, serial))
}

pub async fn list_remote_dir(
    state: &Arc<AppState>,
    device_id: String,
    path: Option<String>,
) -> AppResult<RemoteListing> {
    security::ensure_unlocked(state)?;
    let (_dev, serial) = file_device(state, &device_id)?;
    let requested = path.unwrap_or_else(|| "/sdcard".into());
    let (normalized, entries) = state
        .adb
        .list_dir(&serial, &requested)
        .await
        .map_err(from_adb)?;
    Ok(RemoteListing {
        path: normalized,
        entries,
    })
}

// ---------------- Transfers ----------------

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    pub device_id: String,
    pub direction: TransferDirection,
    pub local_path: String,
    pub remote_path: String,
    pub conflict_policy: Option<String>,
}

fn persist_record(state: &AppState, rec: &TransferRecord) -> AppResult<()> {
    state
        .db
        .put_json("transfer_records", &rec.id, rec, "updated_at")
}

fn emit_record(app: &AppHandle, rec: &TransferRecord) {
    let _ = app.emit("transfer-updated", rec);
}

pub fn list_transfers(state: &AppState) -> Vec<TransferRecord> {
    let mut list: Vec<TransferRecord> = state.transfer_records.lock().values().cloned().collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    list
}

pub fn get_transfer(state: &AppState, id: &str) -> AppResult<TransferRecord> {
    state
        .transfer_records
        .lock()
        .get(id)
        .cloned()
        .ok_or_else(|| coded("not_found", "Transfer not found."))
}

pub fn downloads_dir(state: &AppState) -> PathBuf {
    if let Some(dir) = &state.settings.read().downloads_dir {
        let p = PathBuf::from(dir);
        if p.is_absolute() {
            return p;
        }
    }
    // Prefer the OS Downloads folder across Windows, Linux (XDG/HOME), and macOS.
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let candidate = Path::new(&profile).join("Downloads");
        if candidate.is_dir() {
            return candidate;
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_DOWNLOAD_DIR") {
            let candidate = PathBuf::from(xdg);
            if candidate.is_absolute() && candidate.is_dir() {
                return candidate;
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            let candidate = Path::new(&home).join("Downloads");
            if candidate.is_dir() {
                return candidate;
            }
        }
    }
    state.data_dir.join("downloads")
}

pub async fn enqueue_transfer(
    app: AppHandle,
    state: Arc<AppState>,
    req: TransferRequest,
) -> AppResult<TransferRecord> {
    security::ensure_unlocked(&state)?;
    let (dev, serial) = file_device(&state, &req.device_id)?;
    let policy = req.conflict_policy.unwrap_or_else(|| "ask".into());
    if !["ask", "overwrite", "keep_both"].contains(&policy.as_str()) {
        return Err(coded(
            "invalid_arguments",
            "Conflict policy must be ask, overwrite or keep_both.",
        ));
    }
    if req.local_path.trim().is_empty() || req.remote_path.trim().is_empty() {
        return Err(coded(
            "invalid_arguments",
            "Both a local path and a remote path are required.",
        ));
    }

    let now = now_ms();
    let (local_final, remote_final, total, overwrite): (PathBuf, String, u64, bool) =
        match req.direction {
            TransferDirection::Upload => {
                let local = PathBuf::from(&req.local_path);
                let meta = std::fs::metadata(&local)
                    .map_err(|e| coded("not_found", format!("Local file is not readable: {e}")))?;
                if !meta.is_file() {
                    return Err(coded(
                        "invalid_arguments",
                        "Only regular files can be uploaded.",
                    ));
                }
                let file_name = local
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .filter(|n| !n.is_empty() && n != "." && n != "..")
                    .ok_or_else(|| coded("invalid_arguments", "Local file name is invalid."))?;
                let remote_dir = mirrora_adb::adb::normalize_remote_path(&req.remote_path)
                    .map_err(|e| coded("invalid_arguments", e.to_string()))?;
                let stat = state
                    .adb
                    .remote_stat(&serial, &remote_dir)
                    .await
                    .map_err(from_adb)?;
                if !matches!(stat, Some(s) if s.is_dir) {
                    return Err(coded(
                        "not_found",
                        format!("Remote destination folder does not exist: {remote_dir}"),
                    ));
                }
                let candidate = remote_join(&remote_dir, &file_name);
                let mut dest = candidate.clone();
                let mut ow = policy == "overwrite";
                if policy == "keep_both" {
                    let mut found = None;
                    for i in 0..2000u32 {
                        let c = numbered_remote_candidate(&remote_dir, &file_name, i);
                        if !state
                            .adb
                            .remote_exists(&serial, &c)
                            .await
                            .map_err(from_adb)?
                        {
                            found = Some(c);
                            break;
                        }
                    }
                    dest = found.ok_or_else(|| {
                        coded(
                            "conflict",
                            "Unable to find an unused filename on the device.",
                        )
                    })?;
                    ow = false;
                } else if policy == "ask"
                    && state
                        .adb
                        .remote_exists(&serial, &candidate)
                        .await
                        .map_err(from_adb)?
                {
                    return Err(coded(
                        "conflict",
                        format!(
                        "A file named “{file_name}” already exists in {remote_dir} on the device."
                    ),
                    ));
                }
                (local, dest, meta.len(), ow)
            }
            TransferDirection::Download => {
                let remote = mirrora_adb::adb::normalize_remote_path(&req.remote_path)
                    .map_err(|e| coded("invalid_arguments", e.to_string()))?;
                let stat = state
                    .adb
                    .remote_stat(&serial, &remote)
                    .await
                    .map_err(from_adb)?
                    .ok_or_else(|| {
                        coded("not_found", format!("Remote file does not exist: {remote}"))
                    })?;
                if !stat.is_file {
                    return Err(coded(
                        "invalid_arguments",
                        "Only regular remote files can be downloaded.",
                    ));
                }
                let file_name = remote.rsplit('/').next().unwrap_or("").to_string();
                if file_name.is_empty() || file_name == "." || file_name == ".." {
                    return Err(coded("invalid_arguments", "Remote file name is invalid."));
                }
                let dir = PathBuf::from(&req.local_path);
                if !dir.is_absolute() {
                    return Err(coded(
                        "invalid_arguments",
                        "Choose an absolute local destination folder.",
                    ));
                }
                std::fs::create_dir_all(&dir)
                    .map_err(|e| coded("io", format!("Unable to create {}: {e}", dir.display())))?;
                let candidate = dir.join(&file_name);
                let mut dest = candidate.clone();
                let mut ow = policy == "overwrite";
                if policy == "keep_both" {
                    dest = mirrora_transfer::engine::unique_local_path(&dir, &file_name);
                    ow = false;
                } else if policy == "ask" && candidate.exists() {
                    return Err(coded(
                        "conflict",
                        format!(
                            "A file named “{file_name}” already exists in {} on this computer.",
                            dir.display()
                        ),
                    ));
                }
                (dest, remote, stat.size, ow)
            }
        };

    let rec = TransferRecord {
        id: new_id(),
        device_id: dev.id.clone(),
        device_name: dev.display_name().to_string(),
        serial: serial.clone(),
        direction: req.direction,
        local_path: local_final.to_string_lossy().to_string(),
        remote_path: remote_final.clone(),
        total_bytes: total,
        transferred_bytes: 0,
        status: "queued".into(),
        sha256_local: None,
        sha256_remote: None,
        verified: None,
        error: None,
        speed_bps: None,
        created_at: now,
        updated_at: now,
        completed_at: None,
    };
    {
        let mut map = state.transfer_records.lock();
        map.insert(rec.id.clone(), rec.clone());
        // Keep the persisted queue bounded to recent history.
        let mut ids: Vec<(String, i64)> =
            map.iter().map(|(k, v)| (k.clone(), v.created_at)).collect();
        ids.sort_by_key(|a| std::cmp::Reverse(a.1));
        for (old_id, _) in ids.into_iter().skip(300) {
            if map
                .get(&old_id)
                .map(|r| matches!(r.status.as_str(), "completed" | "failed" | "cancelled"))
                .unwrap_or(false)
            {
                map.remove(&old_id);
                let _ = state.db.delete_row("transfer_records", &old_id);
            }
        }
    }
    persist_record(&state, &rec)?;
    emit_record(&app, &rec);

    start_transfer_worker(app, state, rec.clone(), overwrite).await?;
    Ok(rec)
}

async fn start_transfer_worker(
    app: AppHandle,
    state: Arc<AppState>,
    rec: TransferRecord,
    overwrite: bool,
) -> AppResult<()> {
    let spec = TransferSpec {
        id: rec.id.clone(),
        serial: rec.serial.clone(),
        direction: rec.direction,
        local_path: PathBuf::from(&rec.local_path),
        remote_path: rec.remote_path.clone(),
        overwrite,
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TransferEvent>();
    if let Err(e) = state.transfers.start(spec, tx) {
        let err = from_transfer(e);
        let mut failed = rec.clone();
        failed.status = "failed".into();
        failed.error = Some(err.message.clone());
        failed.updated_at = now_ms();
        {
            let mut map = state.transfer_records.lock();
            map.insert(failed.id.clone(), failed.clone());
        }
        let _ = persist_record(&state, &failed);
        emit_record(&app, &failed);
        return Err(err);
    }

    let app_task = app.clone();
    let state_task = state.clone();
    let id = rec.id.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            let mut terminal: Option<&'static str> = None;
            let mut completed_snapshot: Option<TransferRecord> = None;
            let updated = {
                let mut map = state_task.transfer_records.lock();
                let Some(r) = map.get_mut(&id) else { continue };
                match &event {
                    TransferEvent::Started {
                        total_bytes,
                        resumed_from,
                        ..
                    } => {
                        r.status = "active".into();
                        r.total_bytes = *total_bytes;
                        r.transferred_bytes = *resumed_from;
                        r.error = None;
                        r.speed_bps = None;
                    }
                    TransferEvent::Progress {
                        transferred_bytes,
                        total_bytes,
                        speed_bps,
                        ..
                    } => {
                        r.status = "active".into();
                        r.transferred_bytes = *transferred_bytes;
                        r.total_bytes = *total_bytes;
                        r.speed_bps = Some(*speed_bps);
                        r.error = None;
                    }
                    TransferEvent::Paused {
                        transferred_bytes,
                        total_bytes,
                        ..
                    } => {
                        r.status = "paused".into();
                        r.transferred_bytes = *transferred_bytes;
                        r.total_bytes = *total_bytes;
                        r.speed_bps = None;
                        terminal = Some("paused");
                    }
                    TransferEvent::Completed {
                        total_bytes,
                        local_sha256,
                        remote_sha256,
                        verified,
                        ..
                    } => {
                        r.status = "completed".into();
                        r.transferred_bytes = *total_bytes;
                        r.total_bytes = *total_bytes;
                        r.sha256_local = local_sha256.clone();
                        r.sha256_remote = remote_sha256.clone();
                        r.verified = *verified;
                        r.speed_bps = None;
                        r.error = None;
                        r.completed_at = Some(now_ms());
                        terminal = Some("completed");
                    }
                    TransferEvent::Failed {
                        error,
                        transferred_bytes,
                        total_bytes,
                        ..
                    } => {
                        r.status = "failed".into();
                        r.transferred_bytes = (*transferred_bytes).min(*total_bytes);
                        r.total_bytes = *total_bytes;
                        r.speed_bps = None;
                        r.error = Some(error.clone());
                        terminal = Some("failed");
                    }
                    TransferEvent::Cancelled {
                        transferred_bytes,
                        total_bytes,
                        ..
                    } => {
                        r.status = "cancelled".into();
                        r.transferred_bytes = *transferred_bytes;
                        r.total_bytes = *total_bytes;
                        r.speed_bps = None;
                        r.error = None;
                        terminal = Some("cancelled");
                    }
                }
                r.updated_at = now_ms();
                let snap = r.clone();
                if terminal == Some("completed") {
                    completed_snapshot = Some(snap.clone());
                }
                snap
            };
            let _ = persist_record(&state_task, &updated);
            emit_record(&app_task, &updated);

            if let Some(kind) = terminal {
                match kind {
                    "completed" => {
                        let verify_text = match updated.verified {
                            Some(true) => "SHA-256 verified: source and destination match.",
                            Some(false) => "WARNING: SHA-256 mismatch between source and destination.",
                            None => "SHA-256 verification was unavailable on the device (sha256sum missing).",
                        };
                        let verb = match updated.direction {
                            TransferDirection::Upload => "Uploaded",
                            TransferDirection::Download => "Downloaded",
                        };
                        state_task.audit(
                            &app_task,
                            "files",
                            if updated.verified == Some(false) {
                                "critical"
                            } else {
                                "info"
                            },
                            "You",
                            "Transfer completed",
                            &format!(
                                "{verb} {} to {}. {verify_text}",
                                updated.device_name, updated.remote_path
                            ),
                        );
                        let _ = app_task.emit(
                            "toast",
                            serde_json::json!({"kind": if updated.verified == Some(false) { "error" } else { "success" }, "title": "Transfer completed", "message": format!("{verb} {} · {verify_text}", updated.device_name)}),
                        );
                        automation::trigger_event(
                            &app_task,
                            &state_task,
                            EventKind::TransferCompleted,
                            Some(updated.device_id.clone()),
                        );
                    }
                    "failed" => {
                        state_task.audit(
                            &app_task,
                            "files",
                            "warning",
                            "System",
                            "Transfer failed",
                            &format!(
                                "{} · {}: {}",
                                updated.device_name,
                                updated.remote_path,
                                updated.error.clone().unwrap_or_default()
                            ),
                        );
                    }
                    "cancelled" => {
                        state_task.audit(
                            &app_task,
                            "files",
                            "info",
                            "You",
                            "Transfer cancelled",
                            &format!("{} · {}", updated.device_name, updated.remote_path),
                        );
                    }
                    _ => {}
                }
                let _ = completed_snapshot;
                break;
            }
        }
    });
    Ok(())
}

pub async fn pause_transfer(state: &AppState, id: String) -> AppResult<TransferRecord> {
    let rec = get_transfer(state, &id)?;
    if state.transfers.pause(&id) {
        return Ok(rec);
    }
    if rec.status == "paused" {
        return Ok(rec);
    }
    Err(coded(
        "not_active",
        "This transfer is not currently running.",
    ))
}

async fn cleanup_partial(state: &AppState, rec: &TransferRecord) {
    match rec.direction {
        TransferDirection::Upload => {
            let part = format!("{}.mirrora-part", rec.remote_path);
            let _ = state
                .adb
                .shell_script(
                    &rec.serial,
                    &format!("rm -f {}", shell_quote(&part)),
                    std::time::Duration::from_secs(10),
                )
                .await;
        }
        TransferDirection::Download => {
            let local = Path::new(&rec.local_path);
            if let (Some(parent), Some(name)) = (local.parent(), local.file_name()) {
                let part = parent.join(format!(".{}.mirrora-part", name.to_string_lossy()));
                let _ = tokio::fs::remove_file(part).await;
            }
        }
    }
}

pub async fn cancel_transfer(
    app: AppHandle,
    state: Arc<AppState>,
    id: String,
) -> AppResult<TransferRecord> {
    let rec = get_transfer(&state, &id)?;
    if state.transfers.cancel(&id) {
        return Ok(rec);
    }
    if matches!(rec.status.as_str(), "completed" | "failed" | "cancelled") {
        return Err(coded("not_active", "This transfer has already finished."));
    }
    cleanup_partial(&state, &rec).await;
    let updated = {
        let mut map = state.transfer_records.lock();
        let r = map
            .get_mut(&id)
            .ok_or_else(|| coded("not_found", "Transfer not found."))?;
        r.status = "cancelled".into();
        r.transferred_bytes = 0;
        r.speed_bps = None;
        r.error = None;
        r.updated_at = now_ms();
        r.clone()
    };
    persist_record(&state, &updated)?;
    emit_record(&app, &updated);
    state.audit(
        &app,
        "files",
        "info",
        "You",
        "Transfer cancelled",
        &format!("{} · {}", updated.device_name, updated.remote_path),
    );
    Ok(updated)
}

pub async fn resume_transfer(
    app: AppHandle,
    state: Arc<AppState>,
    id: String,
) -> AppResult<TransferRecord> {
    security::ensure_unlocked(&state)?;
    let rec = get_transfer(&state, &id)?;
    if !matches!(rec.status.as_str(), "paused" | "failed") {
        return Err(coded(
            "invalid_state",
            "Only paused or failed transfers can be resumed.",
        ));
    }
    let (_dev, serial) = file_device(&state, &rec.device_id)?;
    if serial != rec.serial {
        return Err(coded(
            "device_unavailable",
            "The device's ADB serial changed. Start a new transfer instead.",
        ));
    }
    if state.transfers.is_active(&id) {
        return Err(coded("already_active", "This transfer is already active."));
    }
    let updated = {
        let mut map = state.transfer_records.lock();
        let r = map
            .get_mut(&id)
            .ok_or_else(|| coded("not_found", "Transfer not found."))?;
        r.status = "queued".into();
        r.error = None;
        r.speed_bps = None;
        r.updated_at = now_ms();
        r.clone()
    };
    persist_record(&state, &updated)?;
    emit_record(&app, &updated);
    start_transfer_worker(app, state, updated.clone(), false).await?;
    Ok(updated)
}

// ---------------- Encrypted vault ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultEntry {
    pub id: String,
    pub original_name: String,
    pub stored_name: String,
    pub plaintext_bytes: u64,
    pub stored_bytes: u64,
    pub sha256: String,
    pub chunk_count: u64,
    pub created_at: i64,
    pub local_source_path: Option<String>,
}

fn vault_dir(state: &AppState) -> PathBuf {
    state.data_dir.join("vault")
}

fn vault_error(e: vault::VaultError) -> AppError {
    match e {
        vault::VaultError::DestinationExists(_) => coded(
            "conflict",
            "A file with that name already exists at the destination.",
        ),
        other => coded("vault_error", other.to_string()),
    }
}

pub fn vault_list(state: &AppState) -> AppResult<Vec<VaultEntry>> {
    let mut list: Vec<VaultEntry> = state.db.list_json("vault_entries", "created_at DESC")?;
    list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    Ok(list)
}

pub async fn vault_store(
    app: AppHandle,
    state: Arc<AppState>,
    local_path: String,
) -> AppResult<VaultEntry> {
    security::ensure_unlocked(&state)?;
    let src = PathBuf::from(&local_path);
    let meta = std::fs::metadata(&src)
        .map_err(|e| coded("not_found", format!("Local file is not readable: {e}")))?;
    if !meta.is_file() {
        return Err(coded(
            "invalid_arguments",
            "Only regular files can be stored in the vault.",
        ));
    }
    if meta.len() == 0 {
        return Err(coded(
            "invalid_arguments",
            "Empty files cannot be stored in the vault.",
        ));
    }
    if meta.len() > MAX_VAULT_FILE_BYTES {
        return Err(coded("too_large", "Vault files are limited to 8 GB each."));
    }
    let _original_name = src
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .ok_or_else(|| coded("invalid_arguments", "Invalid source filename."))?;
    let key = load_vault_key().map_err(|e| coded("keyring_unavailable", e))?;
    let dir = vault_dir(&state);
    std::fs::create_dir_all(&dir)?;
    let id = new_id();
    let stored_name = format!("{id}.mrvlt");
    let dst = dir.join(&stored_name);
    let src_clone = src.clone();
    let dst_clone = dst.clone();
    let meta: VaultMeta =
        tokio::task::spawn_blocking(move || vault::encrypt_file(&src_clone, &dst_clone, &key))
            .await
            .map_err(|e| coded("vault_error", format!("Encryption task failed: {e}")))?
            .map_err(vault_error)?;
    let stored_bytes = std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    let entry = VaultEntry {
        id: id.clone(),
        original_name: meta.original_name.clone(),
        stored_name,
        plaintext_bytes: meta.plaintext_bytes,
        stored_bytes,
        sha256: meta.sha256.clone(),
        chunk_count: meta.chunk_count,
        created_at: now_ms(),
        local_source_path: Some(src.to_string_lossy().to_string()),
    };
    state
        .db
        .put_json("vault_entries", &id, &entry, "created_at")?;
    state.audit(
        &app,
        "vault",
        "info",
        "You",
        "File encrypted in vault",
        &format!(
            "“{}” was encrypted with AES-256-GCM ({} bytes plaintext, {} bytes container).",
            entry.original_name, entry.plaintext_bytes, entry.stored_bytes
        ),
    );
    let _ = app.emit("vault-changed", ());
    Ok(entry)
}

pub async fn vault_extract(
    app: AppHandle,
    state: Arc<AppState>,
    id: String,
    destination_dir: String,
    overwrite: bool,
) -> AppResult<String> {
    security::ensure_unlocked(&state)?;
    let entry: VaultEntry = state
        .db
        .get_json("vault_entries", &id)?
        .ok_or_else(|| coded("not_found", "Vault entry not found."))?;
    let dest_dir = PathBuf::from(destination_dir.trim());
    if destination_dir.trim().is_empty() || !dest_dir.is_absolute() {
        return Err(coded(
            "invalid_arguments",
            "Choose an absolute destination folder.",
        ));
    }
    std::fs::create_dir_all(&dest_dir)?;
    let dest = dest_dir.join(&entry.original_name);
    if dest.exists() && !overwrite {
        return Err(coded(
            "conflict",
            format!(
                "A file named “{}” already exists in {}.",
                entry.original_name,
                dest_dir.display()
            ),
        ));
    }
    // Ensure the ciphertext still resolves inside the vault folder.
    let dir = vault_dir(&state);
    let src = dir.join(&entry.stored_name);
    let canonical_dir = std::fs::canonicalize(&dir)
        .map_err(|_| coded("vault_error", "Vault folder is missing."))?;
    let canonical_src = std::fs::canonicalize(&src)
        .map_err(|_| coded("vault_error", "Vault container is missing."))?;
    if canonical_src.parent() != Some(canonical_dir.as_path()) {
        return Err(coded(
            "vault_error",
            "Refusing to read a container outside the vault folder.",
        ));
    }
    let key = load_vault_key().map_err(|e| coded("keyring_unavailable", e))?;
    let src_clone = canonical_src.clone();
    let dest_clone = dest.clone();
    let meta = tokio::task::spawn_blocking(move || {
        vault::decrypt_file(&src_clone, &dest_clone, &key, overwrite)
    })
    .await
    .map_err(|e| coded("vault_error", format!("Decryption task failed: {e}")))?
    .map_err(vault_error)?;
    state.audit(
        &app,
        "vault",
        "info",
        "You",
        "Vault file extracted",
        &format!(
            "“{}” decrypted to {} ({} bytes, SHA-256 verified by container).",
            meta.original_name,
            dest.display(),
            meta.plaintext_bytes
        ),
    );
    Ok(dest.to_string_lossy().to_string())
}

pub fn vault_delete(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    let entry: VaultEntry = state
        .db
        .get_json("vault_entries", id)?
        .ok_or_else(|| coded("not_found", "Vault entry not found."))?;
    let dir = vault_dir(state);
    if dir.exists() {
        if let Ok(canonical_dir) = std::fs::canonicalize(&dir) {
            if let Ok(canonical_file) = std::fs::canonicalize(dir.join(&entry.stored_name)) {
                if canonical_file.parent() == Some(canonical_dir.as_path()) {
                    std::fs::remove_file(&canonical_file)?;
                }
            }
        }
    }
    state.db.delete_row("vault_entries", id)?;
    state.audit(
        app,
        "vault",
        "info",
        "You",
        "Vault entry deleted",
        &format!(
            "“{}” was removed from the vault and its container deleted.",
            entry.original_name
        ),
    );
    let _ = app.emit("vault-changed", ());
    Ok(())
}

/// Shared helper used by the UI to open a vault file's folder after extraction.
#[allow(dead_code)]
pub fn reveal_target(path: &str) -> Option<PathBuf> {
    Path::new(path).is_file().then(|| PathBuf::from(path))
}
