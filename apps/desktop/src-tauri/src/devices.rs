//! Device discovery, live state, permissions and trust management.

use crate::automation::{self, EventKind};
use crate::error::{coded, from_adb, AppError, AppResult};
use crate::link;
use crate::state::AppState;
use mirrora_adb::{AdbDeviceSnapshot, AdbEntry, MdnsService};
use mirrora_core::{
    now_ms, BatteryInfo, Device, DeviceKind, DeviceStatus, FeatureCapability, Permission,
    ScreenInfo, StorageInfo, SupportStatus, Transport, TrustState,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub fn load_all(db: &crate::db::Db) -> AppResult<Vec<Device>> {
    let mut devices: Vec<Device> = db.list_json("devices", "updated_at DESC")?;
    devices.sort_by(|a, b| {
        b.online.cmp(&a.online).then_with(|| {
            a.display_name()
                .to_lowercase()
                .cmp(&b.display_name().to_lowercase())
        })
    });
    Ok(devices)
}

pub fn get(state: &AppState, device_id: &str) -> AppResult<Device> {
    state
        .db
        .get_json::<Device>("devices", device_id)?
        .ok_or_else(|| coded("not_found", "That device is no longer known to MIRRORA."))
}

pub fn store(db: &crate::db::Db, device: &Device) -> AppResult<()> {
    db.put_json("devices", &device.id, device, "updated_at")
}

pub fn save_and_emit(app: &AppHandle, state: &AppState, device: &Device) -> AppResult<()> {
    let mut d = device.clone();
    d.updated_at = now_ms();
    d.capabilities = capabilities_for(&d);
    store(&state.db, &d)?;
    let _ = app.emit("device-updated", &d);
    Ok(())
}

pub fn emit_all(app: &AppHandle, devices: &[Device]) {
    let _ = app.emit("devices-snapshot", devices);
}

pub fn classify_transport(serial: &str) -> Transport {
    if serial.contains(':')
        || serial.contains("_adb-tls-connect")
        || serial.ends_with(".local")
        || serial.starts_with("adb-") && serial.contains("-") && serial.contains('.')
    {
        Transport::AdbWifi
    } else {
        Transport::AdbUsb
    }
}

fn new_adb_device(serial: &str, now: i64) -> Device {
    Device {
        id: format!("adb:{serial}"),
        name: serial.to_string(),
        alias: None,
        kind: DeviceKind::AndroidPhone,
        transport: classify_transport(serial),
        serial: Some(serial.to_string()),
        address: None,
        online: false,
        status: DeviceStatus::Connecting,
        trust: TrustState::Discovered,
        trust_basis: "Newly seen ADB endpoint".into(),
        fingerprint: None,
        model: None,
        manufacturer: None,
        android_version: None,
        sdk: None,
        abi: None,
        battery: None,
        screen: None,
        storage: None,
        permissions: Vec::new(),
        clipboard_sync: false,
        auto_reconnect: false,
        default_profile_id: None,
        adb_round_trip_ms: None,
        last_seen_at: None,
        first_seen_at: now,
        updated_at: now,
        last_error: None,
        capabilities: Vec::new(),
    }
}

fn apply_snapshot(dev: &mut Device, snap: AdbDeviceSnapshot) {
    dev.name = snap.name;
    dev.model = snap.model;
    dev.manufacturer = snap.manufacturer;
    dev.android_version = snap.android_version;
    dev.sdk = snap.sdk;
    dev.abi = snap.abi;
    dev.kind = snap.kind;
    dev.battery = snap.battery;
    dev.screen = snap.screen;
    dev.storage = snap.storage;
    dev.adb_round_trip_ms = snap.adb_round_trip_ms;
    dev.last_error = None;
}

/// Recompute the honest capability list for a device from real observed facts.
pub fn capabilities_for(dev: &Device) -> Vec<FeatureCapability> {
    use FeatureCapability as F;
    let mut caps: Vec<F> = Vec::new();
    match dev.transport {
        Transport::AdbUsb | Transport::AdbWifi => {
            caps.push(F::new(
                "mirror",
                "Screen mirroring",
                SupportStatus::Supported,
                "Launches the scrcpy window for this ADB-authorized device.",
            ));
            caps.push(F::new(
                "input",
                "Keyboard & mouse control",
                SupportStatus::Supported,
                "Forwarded through scrcpy when Remote input is granted.",
            ));
            let audio = match dev.sdk {
                Some(v) if v >= 30 => F::new(
                    "audio",
                    "Audio forwarding",
                    SupportStatus::Supported,
                    "Android 11+ audio capture through scrcpy (Opus).",
                ),
                Some(_) => F::new(
                    "audio",
                    "Audio forwarding",
                    SupportStatus::Unsupported,
                    "Audio capture requires Android 11 (API 30) or newer.",
                ),
                None => F::new(
                    "audio",
                    "Audio forwarding",
                    SupportStatus::Partial,
                    "Audio support depends on the device's Android version.",
                ),
            };
            caps.push(audio);
            caps.push(F::new("files", "File transfer", SupportStatus::Supported, "Resumable streaming transfer with SHA-256 verification when the device provides sha256sum."));
            caps.push(F::new(
                "screenshot",
                "Screenshots",
                SupportStatus::Supported,
                "Capture the display to a PNG through Android's screencap.",
            ));
            let virtual_display = match dev.sdk {
                Some(v) if v >= 33 => F::new("virtual_display", "Virtual display", SupportStatus::Experimental, "scrcpy --new-display; depends on device Android build (tested only on selected Android 13+ devices)."),
                _ => F::new("virtual_display", "Virtual display", SupportStatus::Experimental, "Requires a recent Android build; scrcpy may reject it on this device."),
            };
            caps.push(virtual_display);
            if dev.kind == DeviceKind::AndroidTv {
                caps.push(F::new(
                    "tv_remote",
                    "TV remote",
                    SupportStatus::Supported,
                    "D-pad, media, volume and power key events via ADB.",
                ));
                caps.push(F::new(
                    "media_url",
                    "Media URL handoff",
                    SupportStatus::Partial,
                    "Opens http(s) URLs with a target app installed on the TV; not Google Cast.",
                ));
            } else {
                caps.push(F::new(
                    "media_url",
                    "Media URL handoff",
                    SupportStatus::Partial,
                    "Opens http(s) URLs with an installed app; not Chromecast or DLNA.",
                ));
            }
            caps.push(F::new(
                "recording",
                "Screen recording",
                SupportStatus::Supported,
                "Records through scrcpy to MP4/MKV in the recordings folder.",
            ));
            caps.push(F::new(
                "camera",
                "Camera stream (MIRRORA Lens)",
                SupportStatus::Planned,
                "Not implemented yet.",
            ));
            caps.push(F::new(
                "notifications",
                "Notification mirroring",
                SupportStatus::Planned,
                "Requires the MIRRORA Android companion, which is not shipped in this build.",
            ));
        }
        Transport::MirroraLink => {
            caps.push(F::new(
                "link_channel",
                "Encrypted Link channel",
                SupportStatus::Supported,
                "TLS 1.3 with pinned ECDSA P-256 certificates and manual pairing.",
            ));
            caps.push(F::new("link_clipboard", "Clipboard text exchange", SupportStatus::Supported, "Explicit text only, gated by the Clipboard permission and the global clipboard opt-in."));
            caps.push(F::new(
                "link_screen",
                "Remote desktop stream",
                SupportStatus::Planned,
                "Screen transport over MIRRORA Link is not implemented.",
            ));
            caps.push(F::new(
                "link_remote_input",
                "Remote mouse & keyboard",
                SupportStatus::Planned,
                "Not implemented.",
            ));
            caps.push(F::new(
                "link_files",
                "File transfer over Link",
                SupportStatus::Planned,
                "File transfer over MIRRORA Link is not implemented; use ADB file access.",
            ));
        }
        _ => {
            caps.push(F::new(
                "unknown",
                "Capabilities unknown",
                SupportStatus::Unsupported,
                "This transport is not supported by any adapter in this build.",
            ));
        }
    }
    caps
}

async fn refresh_entries(
    app: &AppHandle,
    state: &Arc<AppState>,
    entries: &[AdbEntry],
) -> AppResult<Vec<Device>> {
    let now = now_ms();
    let mut all = load_all(&state.db)?;
    let listed: HashSet<String> = entries.iter().map(|e| e.serial.clone()).collect();
    let mut transitions: Vec<(String, bool)> = Vec::new();

    for entry in entries {
        let id = format!("adb:{}", entry.serial);
        let existing = all.iter().find(|d| d.id == id).cloned();
        let mut dev = existing
            .clone()
            .unwrap_or_else(|| new_adb_device(&entry.serial, now));
        let was_online = dev.online && dev.status == DeviceStatus::Online;
        let was_revoked = dev.trust == TrustState::Revoked;

        dev.serial = Some(entry.serial.clone());
        dev.transport = classify_transport(&entry.serial);
        if dev.transport == Transport::AdbWifi {
            dev.address = Some(entry.serial.clone());
        }
        dev.updated_at = now;

        if was_revoked {
            // Revocation is sticky: an ADB endpoint never regains trust implicitly.
            dev.online = false;
            dev.status = DeviceStatus::Offline;
            dev.last_error = Some("Access was revoked. Remove the device, then reconnect and re-authorize it to use it again.".into());
        } else if entry.is_unauthorized() {
            dev.online = false;
            dev.status = DeviceStatus::Unauthorized;
            dev.trust = TrustState::Discovered;
            dev.trust_basis = "Waiting for USB debugging authorization on the device".into();
            dev.last_error =
                Some("Authorize this computer in the device's USB debugging dialog.".into());
        } else if entry.is_online() {
            dev.online = true;
            dev.status = DeviceStatus::Online;
            dev.trust = TrustState::Trusted;
            dev.trust_basis = match dev.transport {
                Transport::AdbWifi if entry.serial.contains("_adb-tls-connect") => {
                    "ADB key authorized (Android 11+ Wireless Debugging · TLS 1.3)".into()
                }
                Transport::AdbWifi => {
                    "ADB key authorized (legacy TCP/IP · unencrypted Wi-Fi)".into()
                }
                _ => "ADB key authorized on the device (USB debugging)".into(),
            };
            dev.last_error = None;
            dev.last_seen_at = Some(now);
            if dev.name.trim().is_empty() || dev.name == entry.serial {
                dev.name = entry
                    .model
                    .clone()
                    .unwrap_or_else(|| "Android device".into());
            }
            if dev.model.is_none() {
                dev.model = entry.model.clone();
            }
            match state.adb.fetch_snapshot(&entry.serial).await {
                Ok(snap) => apply_snapshot(&mut dev, snap),
                Err(e) => {
                    // The transport is up but a telemetry command failed. Keep the device online and
                    // report the error; do not fabricate missing values.
                    dev.last_error = Some(format!("Some device details could not be read: {e}"));
                }
            }
        } else {
            dev.online = false;
            dev.status = if entry.state == "connecting" {
                DeviceStatus::Connecting
            } else {
                DeviceStatus::Offline
            };
            dev.last_error = Some(match entry.state.as_str() {
                "offline" => {
                    "Device is offline. Reconnect the cable or re-enable wireless debugging.".into()
                }
                "no permissions" => "The host lacks permission to access the USB device.".into(),
                other => format!("ADB reports state: {other}"),
            });
        }

        dev.prune_expired(now);
        dev.capabilities = capabilities_for(&dev);

        if dev.online && !was_online && !was_revoked && dev.trust == TrustState::Trusted {
            transitions.push((dev.id.clone(), true));
        }

        if let Some(slot) = all.iter_mut().find(|d| d.id == id) {
            *slot = dev.clone();
        } else {
            all.push(dev.clone());
        }
        store(&state.db, &dev)?;
        let _ = app.emit("device-updated", &dev);
    }

    // ADB devices that disappeared from `adb devices` become offline.
    for dev in all.iter_mut() {
        if !dev.id.starts_with("adb:") {
            continue;
        }
        let serial = dev.serial.clone().unwrap_or_default();
        if listed.contains(&serial) {
            continue;
        }
        let had_stale_error = dev.last_error.as_deref() == Some("Not currently visible to ADB.");
        let changed = dev.online || dev.status != DeviceStatus::Offline || had_stale_error;
        if changed {
            dev.online = false;
            dev.status = DeviceStatus::Offline;
            dev.updated_at = now;
            if had_stale_error {
                dev.last_error = None;
            }
            dev.capabilities = capabilities_for(dev);
            let copy = dev.clone();
            store(&state.db, &copy)?;
            let _ = app.emit("device-updated", &copy);
        }
    }

    all.sort_by(|a, b| {
        b.online.cmp(&a.online).then_with(|| {
            a.display_name()
                .to_lowercase()
                .cmp(&b.display_name().to_lowercase())
        })
    });
    emit_all(app, &all);

    for (device_id, trusted) in transitions {
        automation::trigger_event(
            app,
            state,
            if trusted {
                EventKind::TrustedDeviceConnected
            } else {
                EventKind::DeviceConnected
            },
            Some(device_id),
        );
    }
    Ok(all)
}

/// Force a fresh device refresh. Called by the UI and by the ADB tracker.
pub async fn refresh_devices(app: AppHandle, state: Arc<AppState>) -> AppResult<Vec<Device>> {
    refresh_inner(app, state, true).await
}

async fn refresh_inner(
    app: AppHandle,
    state: Arc<AppState>,
    allow_reconnect: bool,
) -> AppResult<Vec<Device>> {
    if crate::security::is_locked(&state) {
        return load_all(&state.db);
    }
    let entries = {
        let _guard = state.refreshing.lock().await;
        match state.adb.list_devices().await {
            Ok(entries) => {
                *state.adb_last_error.lock() = None;
                entries
            }
            Err(e) => {
                let msg = e.to_string();
                *state.adb_last_error.lock() = Some(msg.clone());
                // Mark known ADB devices offline so stale "online" states are not shown.
                let mut all = load_all(&state.db)?;
                for dev in all.iter_mut().filter(|d| d.id.starts_with("adb:")) {
                    if dev.online || dev.status != DeviceStatus::Offline {
                        dev.online = false;
                        dev.status = DeviceStatus::Offline;
                        dev.updated_at = now_ms();
                        dev.last_error = Some(
                            "ADB is unavailable. Check that Android platform-tools are installed."
                                .into(),
                        );
                        let copy = dev.clone();
                        store(&state.db, &copy)?;
                        let _ = app.emit("device-updated", &copy);
                    }
                }
                emit_all(&app, &all);
                return Err(from_adb(e));
            }
        }
    };

    let _guard = state.refreshing.lock().await;
    let mut devices = refresh_entries(&app, &state, &entries).await?;
    drop(_guard);

    // Attempt automatic reconnection only for previously authorized Wi-Fi ADB devices that hold an
    // active persistent-session permission and have opted in (global + per-device flags).
    let mut reconnected = false;
    if allow_reconnect && !crate::security::is_locked(&state) {
        let auto = {
            let s = state.settings.read().clone();
            s.auto_reconnect
        };
        if auto {
            let now = now_ms();
            let candidates: Vec<String> = devices
                .iter()
                .filter(|d| {
                    d.id.starts_with("adb:")
                        && !d.online
                        && d.trust == TrustState::Trusted
                        && d.auto_reconnect
                        && !d.permissions.is_empty()
                        && d.has_permission(Permission::PersistentSession, now)
                        && d.address.is_some()
                })
                .filter_map(|d| d.address.clone())
                .collect();
            for address in candidates {
                let should_try = state.auto_reconnect_tried.lock().insert(address.clone());
                if should_try {
                    state.audit(
                        &app,
                        "connectivity",
                        "info",
                        "System",
                        "Auto-reconnect attempt",
                        &format!("Trying to reconnect previously authorized device at {address}."),
                    );
                    if state.adb.connect(&address).await.is_ok() {
                        reconnected = true;
                    }
                }
            }
        }
    }
    if reconnected {
        devices = Box::pin(refresh_inner(app, state, false)).await?;
    }
    Ok(devices)
}

// ---- Commands ----

pub(crate) fn is_local_adb_host(addr: &str) -> bool {
    let trimmed = addr.trim();
    // Strip port for IPv6 ([::1]:5555) or IPv4/hostname (192.168.1.5:5555)
    let host = if let Some(rest) = trimmed.strip_prefix('[') {
        match rest.split_once(']') {
            Some((h, _)) => h,
            None => return false,
        }
    } else if let Some((h, _)) = trimmed.rsplit_once(':') {
        h
    } else {
        trimmed
    };
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return crate::link::is_local_ip(ip);
    }
    let lower = host.to_ascii_lowercase();
    lower == "localhost" || lower.ends_with(".local")
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPairInfo {
    pub service_name: String,
    pub qr_payload: String,
    pub expires_at: i64,
    pub ttl_seconds: u32,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPairStatusEvent {
    pub status: String,
    pub message: String,
    pub address: Option<String>,
}

static QR_PAIR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn random_alnum(len: usize) -> String {
    use rand::RngCore;
    const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut bytes = vec![0u8; len];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes
        .into_iter()
        .map(|b| CHARSET[(b as usize) % CHARSET.len()] as char)
        .collect()
}

pub fn adb_qr_pair_cancel(app: &AppHandle) {
    QR_PAIR_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let _ = app.emit(
        "adb-qr-status",
        QrPairStatusEvent {
            status: "cancelled".into(),
            message: "QR pairing cancelled.".into(),
            address: None,
        },
    );
}

fn ip_only(addr: &str) -> &str {
    if let Some(rest) = addr.strip_prefix('[') {
        rest.split_once(']').map(|(h, _)| h).unwrap_or(addr)
    } else {
        addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr)
    }
}

pub async fn adb_qr_pair_begin(app: AppHandle, state: Arc<AppState>) -> AppResult<QrPairInfo> {
    crate::security::ensure_unlocked(&state)?;
    let token = QR_PAIR_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let ttl_seconds: u32 = 120;
    let service_name = format!("mirrora-{}", random_alnum(10));
    let password = random_alnum(22);
    let qr_payload = format!("WIFI:T:ADB;S:{service_name};P:{password};;");
    let expires_at = now_ms() + (ttl_seconds as i64) * 1000;

    let app_bg = app.clone();
    let state_bg = state.clone();
    let svc_match = service_name.clone();
    tauri::async_runtime::spawn(async move {
        let started_ms = now_ms();
        let _ = app_bg.emit(
            "adb-qr-status",
            QrPairStatusEvent {
                status: "waiting".into(),
                message: "Scan this QR code with your phone (Wireless debugging -> Pair device with QR code).".into(),
                address: None,
            },
        );
        while now_ms() < expires_at {
            if QR_PAIR_SEQ.load(std::sync::atomic::Ordering::SeqCst) != token {
                return;
            }
            if crate::security::is_locked(&state_bg) {
                let _ = app_bg.emit(
                    "adb-qr-status",
                    QrPairStatusEvent {
                        status: "cancelled".into(),
                        message: "Cancelled because Privacy Lock engaged.".into(),
                        address: None,
                    },
                );
                return;
            }
            if let Ok(services) = state_bg.adb.mdns_services().await {
                if let Some(target) = services.iter().find(|s| {
                    s.service_type == "adb_pairing"
                        && (s.service_name == svc_match || s.service_name.contains(&svc_match))
                        && is_local_adb_host(&s.address)
                }) {
                    let pair_addr = target.address.clone();
                    match state_bg.adb.pair_qr(&pair_addr, &password).await {
                        Ok(_) => {
                            // Never log the QR password.
                            state_bg.audit(
                                &app_bg,
                                "connectivity",
                                "info",
                                "You",
                                "Wireless debugging QR paired (TLS)",
                                &format!("Paired securely with {pair_addr} using Android Wireless Debugging QR (TLS 1.3 + SPAKE2+)."),
                            );
                            let _ = app_bg.emit(
                                "adb-qr-status",
                                QrPairStatusEvent {
                                    status: "paired".into(),
                                    message: "Paired over TLS 1.3! Connecting...".into(),
                                    address: Some(pair_addr.clone()),
                                },
                            );
                            let target_ip = ip_only(&pair_addr).to_string();
                            // Check immediately (using already-fetched services first), then fast-poll every 250ms.
                            if let Some(conn_svc) = services.iter().find(|s| {
                                s.service_type == "adb"
                                    && is_local_adb_host(&s.address)
                                    && ip_only(&s.address) == target_ip
                            }) {
                                let conn_addr = conn_svc.address.clone();
                                if state_bg.adb.connect(&conn_addr).await.is_ok() {
                                    let _ = app_bg.emit(
                                        "adb-qr-status",
                                        QrPairStatusEvent {
                                            status: "connected".into(),
                                            message: format!("Connected securely to {conn_addr}. Ready to mirror!"),
                                            address: Some(conn_addr),
                                        },
                                    );
                                    let _ = refresh_devices(app_bg.clone(), state_bg.clone()).await;
                                    return;
                                }
                            }
                            for attempt in 0..20 {
                                if QR_PAIR_SEQ.load(std::sync::atomic::Ordering::SeqCst) != token {
                                    return;
                                }
                                if attempt > 0 {
                                    let delay = if attempt < 12 { 250 } else { 500 };
                                    tokio::time::sleep(Duration::from_millis(delay)).await;
                                }
                                if let Ok(svcs) = state_bg.adb.mdns_services().await {
                                    if let Some(conn_svc) = svcs.into_iter().find(|s| {
                                        s.service_type == "adb"
                                            && is_local_adb_host(&s.address)
                                            && ip_only(&s.address) == target_ip
                                    }) {
                                        let conn_addr = conn_svc.address;
                                        if state_bg.adb.connect(&conn_addr).await.is_ok() {
                                            let _ = app_bg.emit(
                                                "adb-qr-status",
                                                QrPairStatusEvent {
                                                    status: "connected".into(),
                                                    message: format!("Connected securely to {conn_addr}. Ready to mirror!"),
                                                    address: Some(conn_addr),
                                                },
                                            );
                                            let _ =
                                                refresh_devices(app_bg.clone(), state_bg.clone())
                                                    .await;
                                            return;
                                        }
                                    }
                                }
                            }
                            let _ = refresh_devices(app_bg.clone(), state_bg.clone()).await;
                            let _ = app_bg.emit(
                                "adb-qr-status",
                                QrPairStatusEvent {
                                    status: "paired".into(),
                                    message: "Paired over TLS 1.3. Click Refresh or enter the connect IP:port if it does not auto-connect.".into(),
                                    address: Some(pair_addr),
                                },
                            );
                            return;
                        }
                        Err(e) => {
                            let _ = app_bg.emit(
                                "adb-qr-status",
                                QrPairStatusEvent {
                                    status: "error".into(),
                                    message: format!("QR pairing failed: {e}"),
                                    address: Some(pair_addr),
                                },
                            );
                            return;
                        }
                    }
                }
            }
            let elapsed = now_ms() - started_ms;
            let poll_ms = if elapsed < 20_000 { 250 } else { 500 };
            tokio::time::sleep(Duration::from_millis(poll_ms)).await;
        }
        if QR_PAIR_SEQ.load(std::sync::atomic::Ordering::SeqCst) == token {
            let _ = app_bg.emit(
                "adb-qr-status",
                QrPairStatusEvent {
                    status: "expired".into(),
                    message: "QR code expired. Generate a new one to pair.".into(),
                    address: None,
                },
            );
        }
    });

    Ok(QrPairInfo {
        service_name,
        qr_payload,
        expires_at,
        ttl_seconds,
    })
}

pub async fn adb_pair(
    app: AppHandle,
    state: Arc<AppState>,
    address: String,
    code: String,
) -> AppResult<String> {
    crate::security::ensure_unlocked(&state)?;
    let addr = address.trim().to_string();
    if !is_local_adb_host(&addr) {
        state.audit(
            &app,
            "connectivity",
            "warning",
            "System",
            "Non-LAN ADB pair blocked",
            &format!("Refused Wireless Debugging pairing to non-local address {addr}."),
        );
        return Err(coded(
            "invalid_arguments",
            "Wireless debugging pairing is restricted to local LAN, loopback, or .local addresses.",
        ));
    }
    let out = state.adb.pair(&addr, &code).await.map_err(from_adb)?;
    // Never write the pairing code to the audit log.
    state.audit(
        &app,
        "connectivity",
        "info",
        "You",
        "Wireless debugging paired (TLS)",
        &format!(
            "Paired securely with {addr} using Android Wireless Debugging (TLS 1.3 + SPAKE2+)."
        ),
    );
    Ok(out)
}

pub async fn adb_connect(
    app: AppHandle,
    state: Arc<AppState>,
    address: String,
) -> AppResult<Vec<Device>> {
    crate::security::ensure_unlocked(&state)?;
    let addr = address.trim().to_string();
    if !is_local_adb_host(&addr) {
        state.audit(
            &app,
            "connectivity",
            "warning",
            "System",
            "Non-LAN ADB connect blocked",
            &format!("Refused plaintext ADB TCP connection to non-local address {addr}."),
        );
        return Err(coded(
            "invalid_arguments",
            "Wi-Fi ADB connections are restricted to local LAN, loopback, or .local addresses to prevent exposing plaintext ADB over the internet.",
        ));
    }
    let out = state.adb.connect(&addr).await.map_err(from_adb)?;
    state.audit(
        &app,
        "connectivity",
        "warning",
        "You",
        "ADB connect (Wi-Fi)",
        &format!("Connected to {addr} (plaintext TCP ADB; prefer USB or Android 11+ Wireless Debugging on untrusted Wi-Fi): {out}"),
    );
    refresh_devices(app, state).await
}

pub async fn adb_disconnect(
    app: AppHandle,
    state: Arc<AppState>,
    address: String,
) -> AppResult<Vec<Device>> {
    let addr = address.trim().to_string();
    let out = state.adb.disconnect(Some(&addr)).await.map_err(from_adb)?;
    state.audit(
        &app,
        "connectivity",
        "info",
        "You",
        "ADB disconnect",
        &format!("Disconnected {addr}: {out}"),
    );
    refresh_devices(app, state).await
}

pub async fn adb_tcpip(
    app: AppHandle,
    state: Arc<AppState>,
    device_id: String,
    port: u16,
) -> AppResult<String> {
    crate::security::ensure_unlocked(&state)?;
    if port == 0 {
        return Err(coded(
            "invalid_arguments",
            "Port must be between 1 and 65535.",
        ));
    }
    let dev = get(&state, &device_id)?;
    if dev.trust != TrustState::Trusted || !dev.online {
        return Err(coded(
            "device_unavailable",
            "Connect and authorize the device over USB before enabling wireless ADB.",
        ));
    }
    let serial = dev
        .serial
        .clone()
        .ok_or_else(|| coded("device_unavailable", "Device has no ADB serial."))?;
    let out = state.adb.tcpip(&serial, port).await.map_err(from_adb)?;
    let host = dev.address.clone();
    let hint = match host {
        Some(h) => format!(" Then run `adb connect {h}` after switching to wireless debugging."),
        None => format!(" On the device, open Wireless debugging to read its IP address, then connect to <ip>:{port}."),
    };
    state.audit(&app, "connectivity", "warning", "You", "Wireless ADB enabled", &format!("ADB over TCP/IP requested on port {port} for {}. Plaintext TCP ADB is LAN-only; prefer USB or Android 11+ Wireless Debugging on untrusted networks.", dev.display_name()));
    Ok(format!("{out}{hint} Security note: legacy TCP ADB is unencrypted; use it only on trusted home/office Wi-Fi."))
}

pub async fn mdns_services(state: &AppState) -> AppResult<Vec<MdnsService>> {
    state.adb.mdns_services().await.map_err(from_adb)
}

pub fn set_permission(
    app: &AppHandle,
    state: &AppState,
    device_id: String,
    permission: String,
    granted: bool,
    duration_minutes: Option<u32>,
) -> AppResult<Device> {
    crate::security::ensure_unlocked(state)?;
    let perm = Permission::parse(&permission)
        .ok_or_else(|| coded("invalid_arguments", "Unknown permission."))?;
    let mut dev = get(state, &device_id)?;
    if dev.trust == TrustState::Revoked {
        return Err(coded(
            "revoked",
            "This device has been revoked. Restore trust before granting permissions.",
        ));
    }
    let now = now_ms();
    let name = dev.display_name().to_string();
    if granted {
        let expires_at = duration_minutes.map(|m| now + (m.clamp(1, 10_080) as i64) * 60_000);
        dev.grant(perm, expires_at, now);
        match perm {
            Permission::Clipboard => dev.clipboard_sync = true,
            Permission::PersistentSession => dev.auto_reconnect = true,
            _ => {}
        }
        let expiry = match duration_minutes {
            Some(m) => format!("expires in {} min", m.clamp(1, 10_080)),
            None => "until revoked".into(),
        };
        state.audit(
            app,
            "permissions",
            if perm.sensitivity() == "high" {
                "warning"
            } else {
                "info"
            },
            "You",
            "Permission granted",
            &format!("{} granted to {name} ({expiry}).", perm.label()),
        );
    } else {
        dev.revoke(perm);
        state.audit(
            app,
            "permissions",
            "info",
            "You",
            "Permission revoked",
            &format!("{} revoked from {name}.", perm.label()),
        );
    }
    save_and_emit(app, state, &dev)?;
    Ok(dev)
}

pub fn rename_device(
    app: &AppHandle,
    state: &AppState,
    device_id: String,
    alias: Option<String>,
) -> AppResult<Device> {
    let mut dev = get(state, &device_id)?;
    let alias = alias
        .map(|a| a.trim().to_string())
        .filter(|a| !a.is_empty());
    if let Some(a) = &alias {
        if a.chars().count() > 48 || a.chars().any(|c| c.is_control()) {
            return Err(coded(
                "invalid_arguments",
                "Alias must be 48 characters or fewer without control characters.",
            ));
        }
    }
    dev.alias = alias;
    save_and_emit(app, state, &dev)?;
    Ok(dev)
}

pub fn revoke_device(app: &AppHandle, state: &AppState, device_id: String) -> AppResult<Device> {
    let mut dev = get(state, &device_id)?;
    let name = dev.display_name().to_string();
    for perm in Permission::ALL {
        dev.revoke(perm);
    }
    dev.permissions.clear();
    dev.trust = TrustState::Revoked;
    dev.trust_basis = "Revoked by user".into();
    dev.online = false;
    dev.status = DeviceStatus::Offline;
    dev.last_error = Some(
        "Access revoked. All permissions were removed and active sessions were closed.".into(),
    );
    dev.clipboard_sync = false;
    dev.auto_reconnect = false;
    link::revoke_peer(app, state, &device_id);
    // Stop mirror windows belonging to the revoked device.
    let to_stop: Vec<String> = state
        .mirrors
        .lock()
        .values()
        .filter(|m| m.info.device_id == device_id)
        .map(|m| m.info.id.clone())
        .collect();
    for id in to_stop {
        let _ = crate::mirror::stop_mirror(app, state, &id, "device revoked");
    }
    save_and_emit(app, state, &dev)?;
    state.audit(
        app,
        "security",
        "critical",
        "You",
        "Device revoked",
        &format!("All trust and permissions for {name} were revoked. Active sessions were closed."),
    );
    Ok(dev)
}

/// Restore trust for a revoked ADB device. Link devices must be re-paired instead.
pub async fn restore_device(
    app: AppHandle,
    state: Arc<AppState>,
    device_id: String,
) -> AppResult<Vec<Device>> {
    let mut dev = get(&state, &device_id)?;
    if dev.trust != TrustState::Revoked {
        return load_all(&state.db);
    }
    if dev.id.starts_with("link:") {
        return Err(coded(
            "invalid_arguments",
            "Revoked Link devices must be paired again from Connectivity.",
        ));
    }
    dev.trust = TrustState::Discovered;
    dev.trust_basis = "Trust restoration requested".into();
    dev.last_error = None;
    save_and_emit(&app, &state, &dev)?;
    state.audit(
        &app,
        "security",
        "warning",
        "You",
        "Trust restored",
        &format!(
            "Trust was restored for {}. No permissions were re-granted.",
            dev.display_name()
        ),
    );
    refresh_devices(app, state).await
}

pub fn remove_device(app: &AppHandle, state: &AppState, device_id: String) -> AppResult<()> {
    let dev = get(state, &device_id)?;
    let name = dev.display_name().to_string();
    let to_stop: Vec<String> = state
        .mirrors
        .lock()
        .values()
        .filter(|m| m.info.device_id == device_id)
        .map(|m| m.info.id.clone())
        .collect();
    for id in to_stop {
        let _ = crate::mirror::stop_mirror(app, state, &id, "device removed");
    }
    link::forget_peer(app, state, &device_id);
    state.db.delete_row("devices", &device_id)?;
    state.audit(
        app,
        "devices",
        "info",
        "You",
        "Device removed",
        &format!("{name} was removed from the device list."),
    );
    let _ = app.emit("device-removed", &device_id);
    Ok(())
}

#[allow(dead_code)]
pub fn battery_summary(battery: &BatteryInfo) -> String {
    match battery.level {
        Some(l) => format!("{l}% · {}", battery.status),
        None => battery.status.clone(),
    }
}

#[allow(dead_code)]
pub fn storage_summary(storage: &StorageInfo) -> String {
    format!(
        "{:.1} GB free of {:.1} GB",
        storage.available_bytes as f64 / 1e9,
        storage.total_bytes as f64 / 1e9
    )
}

#[allow(dead_code)]
pub fn screen_summary(screen: &ScreenInfo) -> String {
    format!(
        "{}×{} @ {} dpi",
        screen.width, screen.height, screen.density_dpi
    )
}

#[allow(dead_code)]
pub fn ensure_trusted(dev: &Device) -> Result<(), AppError> {
    if dev.trust != TrustState::Trusted {
        return Err(coded(
            "untrusted",
            "This device is not trusted. Authorize or pair it first.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod security_tests {
    use super::is_local_adb_host;

    #[test]
    fn adb_host_allows_only_local_lan_loopback_and_mdns() {
        for ok in [
            "192.168.1.45:5555",
            "10.0.0.8:5555",
            "172.16.0.9:5555",
            "127.0.0.1:5555",
            "[::1]:5555",
            "[fe80::1]:5555",
            "localhost:5555",
            "pixel-8.local:5555",
        ] {
            assert!(
                is_local_adb_host(ok),
                "expected local ADB host allowed: {ok}"
            );
        }
        for blocked in [
            "8.8.8.8:5555",
            "203.0.113.5:5555",
            "attacker.example.com:5555",
            "[2001:4860:4860::8888]:5555",
            "172.32.1.1:5555",
        ] {
            assert!(
                !is_local_adb_host(blocked),
                "expected non-local ADB host blocked: {blocked}"
            );
        }
    }
}
