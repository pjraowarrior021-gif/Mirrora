//! MIRRORA Link: pinned TLS 1.3 sessions, explicit pairing, LAN discovery and clipboard exchange.
//!
//! The listener never starts automatically. Pairing opens a short-lived window with a six-digit
//! code and a one-time QR token; after pairing both certificates are pinned. Clipboard exchange
//! is text-only, opt-in globally and per device, and gated by the Clipboard permission.

use crate::automation::{self, EventKind};
use crate::clipboard;
use crate::devices;
use crate::error::{coded, AppError, AppResult};
use crate::settings::AppSettings;
use crate::state::AppState;
use mirrora_core::{
    new_id, now_ms, Device, DeviceKind, DeviceStatus, Permission, Session, Transport, TrustState,
};
use mirrora_net::discovery::{discover, spawn_responder, DiscoveredPeer, DiscoveryResponder};
use mirrora_net::tls::{accepted_peer_fingerprint, fp_bytes};
use mirrora_net::{
    accept_tls, connect_tls, constant_time_eq, format_fingerprint, peer_fingerprint,
    random_pairing_code, random_pairing_token, read_frame, write_frame, DeviceIdentity,
    LinkMessage, PairingPayload, VerifyMode, LINK_PROTOCOL_VERSION, MAX_CLIPBOARD_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, Notify, Semaphore};

pub const LINK_PORT: u16 = mirrora_core::LINK_PORT;
const MAX_SESSIONS: usize = 32;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);
const PAIRING_LOCKOUT_MS: i64 = 5 * 60_000;
const MAX_PAIR_FAILURES: usize = 5;
const IP_RATE_WINDOW_MS: i64 = 10_000;
const IP_RATE_MAX_CONNS: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPeerRecord {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub fingerprint: String,
    pub paired_at: i64,
}

#[derive(Clone)]
struct PairingWindow {
    info: PairingInfo,
    token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInfo {
    pub code: String,
    pub uri: String,
    pub host: String,
    pub port: u16,
    pub fingerprint: String,
    pub device_name: String,
    pub expires_at: i64,
    pub ttl_seconds: u32,
}

#[derive(Clone)]
struct LinkSession {
    id: String,
    device_id: String,
    device_name: String,
    fingerprint: String,
    platform: String,
    established_at: i64,
    direction: String,
    tx: mpsc::UnboundedSender<LinkMessage>,
    shutdown: Arc<Notify>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub fingerprint: String,
    pub platform: String,
    pub established_at: i64,
    /// "incoming" | "outgoing"
    pub direction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalInfo {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub fingerprint: String,
    pub platform: String,
    pub requested_at: i64,
    pub expires_at: i64,
}

struct PendingApproval {
    info: ApprovalInfo,
    reply: oneshot::Sender<bool>,
}

struct LinkRuntime {
    task: tauri::async_runtime::JoinHandle<()>,
    responder: Option<DiscoveryResponder>,
    discovery_active: bool,
}

#[derive(Default)]
pub struct LinkState {
    runtime: parking_lot::Mutex<Option<LinkRuntime>>,
    pairing: parking_lot::Mutex<Option<PairingWindow>>,
    sessions: parking_lot::Mutex<HashMap<String, LinkSession>>,
    pending_approvals: parking_lot::Mutex<HashMap<String, PendingApproval>>,
    connecting: parking_lot::Mutex<HashSet<String>>,
    failed_attempts: parking_lot::Mutex<Vec<i64>>,
    lockout_until: parking_lot::Mutex<Option<i64>>,
    ip_hits: parking_lot::Mutex<HashMap<std::net::IpAddr, Vec<i64>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkStatus {
    pub running: bool,
    pub port: u16,
    pub discovery_active: bool,
    pub identity_available: bool,
    pub identity_error: Option<String>,
    pub device_name: String,
    pub device_id: String,
    pub fingerprint: String,
    pub host_addresses: Vec<String>,
    pub pairing: Option<PairingInfo>,
    pub sessions: Vec<SessionInfo>,
    pub pending_approvals: Vec<ApprovalInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPairRequest {
    pub uri: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub code: Option<String>,
    pub expected_fingerprint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResult {
    pub device: Device,
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginPairingRequest {
    pub ttl_seconds: Option<u32>,
}

fn emit_link_status(app: &AppHandle, state: &AppState) {
    let _ = app.emit("link-status", link_status(state));
}

pub(crate) fn is_local_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return mapped.is_loopback() || mapped.is_private() || mapped.is_link_local();
            }
            let seg0 = v6.segments()[0];
            v6.is_loopback()
                || (seg0 & 0xfe00) == 0xfc00 // Unique Local Address (fc00::/7)
                || (seg0 & 0xffc0) == 0xfe80 // Link-local (fe80::/10)
        }
    }
}

fn check_ip_rate_limit(state: &AppState, ip: std::net::IpAddr) -> bool {
    let now = now_ms();
    let mut hits = state.link.ip_hits.lock();
    hits.retain(|_, list| {
        list.retain(|t| now - *t < IP_RATE_WINDOW_MS);
        !list.is_empty()
    });
    let entry = hits.entry(ip).or_default();
    if entry.len() >= IP_RATE_MAX_CONNS {
        return false;
    }
    entry.push(now);
    true
}

/// True while the incoming Link listener task is running.
pub fn server_running(state: &AppState) -> bool {
    state.link.runtime.lock().is_some()
}

pub fn link_status(state: &AppState) -> LinkStatus {
    let (running, discovery_active) = {
        let rt = state.link.runtime.lock();
        match &*rt {
            Some(r) => (true, r.discovery_active),
            None => (false, false),
        }
    };
    let now = now_ms();
    let pairing = state
        .link
        .pairing
        .lock()
        .clone()
        .filter(|w| w.info.expires_at > now)
        .map(|w| w.info);
    let mut sessions: Vec<SessionInfo> = state
        .link
        .sessions
        .lock()
        .values()
        .map(|s| SessionInfo {
            id: s.id.clone(),
            device_id: s.device_id.clone(),
            device_name: s.device_name.clone(),
            fingerprint: format_fingerprint(&s.fingerprint),
            platform: s.platform.clone(),
            established_at: s.established_at,
            direction: s.direction.clone(),
        })
        .collect();
    sessions.sort_by_key(|s| s.established_at);
    let mut pending_approvals: Vec<ApprovalInfo> = state
        .link
        .pending_approvals
        .lock()
        .values()
        .map(|p| p.info.clone())
        .collect();
    pending_approvals.sort_by_key(|p| p.requested_at);
    let (device_name, device_id, fingerprint) = match &state.identity {
        Some(id) => (
            state.settings.read().device_name.clone(),
            id.device_id.clone(),
            format_fingerprint(&id.fingerprint),
        ),
        None => (
            state.settings.read().device_name.clone(),
            String::new(),
            String::new(),
        ),
    };
    LinkStatus {
        running,
        port: LINK_PORT,
        discovery_active,
        identity_available: state.identity.is_some(),
        identity_error: state.identity_error.clone(),
        device_name,
        device_id,
        fingerprint,
        host_addresses: mirrora_adb::local_ipv4_addresses(),
        pairing,
        sessions,
        pending_approvals,
    }
}

fn identity(state: &AppState) -> AppResult<DeviceIdentity> {
    let mut id = state.identity.clone().ok_or_else(|| {
        coded(
            "identity_unavailable",
            state
                .identity_error
                .clone()
                .unwrap_or_else(|| "The MIRRORA Link identity is unavailable.".into()),
        )
    })?;
    id.name = state.settings.read().device_name.clone();
    Ok(id)
}

fn trusted_fingerprints(state: &AppState) -> Vec<String> {
    let peers: Vec<LinkPeerRecord> = state
        .db
        .list_json("link_peers", "paired_at DESC")
        .unwrap_or_default();
    peers
        .into_iter()
        .filter(|p| {
            p.fingerprint.len() == 64 && p.fingerprint.chars().all(|c| c.is_ascii_hexdigit())
        })
        .map(|p| p.fingerprint.to_ascii_lowercase())
        .collect()
}

fn peer_by_fingerprint(state: &AppState, fp: &str) -> Option<LinkPeerRecord> {
    let peers: Vec<LinkPeerRecord> = state
        .db
        .list_json("link_peers", "paired_at DESC")
        .unwrap_or_default();
    peers
        .into_iter()
        .find(|p| p.fingerprint.eq_ignore_ascii_case(fp))
}

fn save_peer(state: &AppState, record: &LinkPeerRecord) -> AppResult<()> {
    let now = now_ms();
    let _ = now;
    state
        .db
        .put_json("link_peers", &record.device_id, record, "paired_at")
}

fn short_fp(fp: &str) -> String {
    if fp.len() >= 16 {
        format!(
            "{}…{}",
            fp[..8].to_ascii_uppercase(),
            fp[fp.len() - 8..].to_ascii_uppercase()
        )
    } else {
        fp.to_ascii_uppercase()
    }
}

fn local_capabilities() -> Vec<String> {
    mirrora_net::DESKTOP_CAPABILITIES
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

fn hello_message(identity: &DeviceIdentity, settings: &AppSettings) -> LinkMessage {
    LinkMessage::Hello {
        device_id: identity.device_id.clone(),
        name: settings.device_name.clone(),
        platform: std::env::consts::OS.into(),
        fingerprint: identity.fingerprint.clone(),
        protocol: LINK_PROTOCOL_VERSION,
        capabilities: local_capabilities(),
    }
}

fn new_link_device(peer_id: &str, name: &str, fingerprint: &str, now: i64) -> Device {
    Device {
        id: format!("link:{peer_id}"),
        name: name.to_string(),
        alias: None,
        kind: DeviceKind::OtherMirrora,
        transport: Transport::MirroraLink,
        serial: None,
        address: None,
        online: false,
        status: DeviceStatus::Offline,
        trust: TrustState::Trusted,
        trust_basis: "Paired via MIRRORA Link · pinned certificate".into(),
        fingerprint: Some(fingerprint.to_string()),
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

fn upsert_link_device(
    app: &AppHandle,
    state: &AppState,
    peer_id: &str,
    name: &str,
    fingerprint: &str,
    platform: &str,
    address: Option<String>,
) -> AppResult<Device> {
    let now = now_ms();
    let id = format!("link:{peer_id}");
    let mut dev = match state.db.get_json::<Device>("devices", &id)? {
        Some(d) => d,
        None => new_link_device(peer_id, name, fingerprint, now),
    };
    if dev.trust == TrustState::Revoked {
        return Err(coded(
            "revoked",
            "This device was revoked. Pair it again from Connectivity to restore trust.",
        ));
    }
    dev.name = if name.trim().is_empty() {
        "MIRRORA device".into()
    } else {
        name.trim().chars().take(64).collect()
    };
    dev.platform_hint(platform);
    dev.fingerprint = Some(fingerprint.to_ascii_lowercase());
    dev.trust = TrustState::Trusted;
    dev.trust_basis = "Paired via MIRRORA Link · pinned certificate".into();
    dev.online = true;
    dev.status = DeviceStatus::Online;
    dev.last_seen_at = Some(now);
    dev.last_error = None;
    dev.updated_at = now;
    if let Some(addr) = address {
        dev.address = Some(addr);
    }
    dev.capabilities = devices::capabilities_for(&dev);
    devices::store(&state.db, &dev)?;
    if let Err(e) = app.emit("device-updated", &dev) {
        tracing::debug!("device-updated emit failed: {e}");
    }
    Ok(dev)
}

/// Local helper trait to keep the kind honest without storing extra platform fields.
trait PlatformHint {
    fn platform_hint(&mut self, _platform: &str);
}

impl PlatformHint for Device {
    fn platform_hint(&mut self, platform: &str) {
        if platform.eq_ignore_ascii_case("android") {
            self.kind = DeviceKind::AndroidPhone;
        } else if self.kind == DeviceKind::Unknown || !self.kind.is_android() {
            self.kind = DeviceKind::OtherMirrora;
        }
    }
}

fn mark_offline_if_no_sessions(app: &AppHandle, state: &AppState, device_id: &str) {
    let still_active = state
        .link
        .sessions
        .lock()
        .values()
        .any(|s| s.device_id == device_id);
    if still_active {
        return;
    }
    if let Ok(Some(mut dev)) = state.db.get_json::<Device>("devices", device_id) {
        if dev.online {
            dev.online = false;
            dev.status = DeviceStatus::Offline;
            dev.updated_at = now_ms();
            dev.last_error = Some("Not currently connected via MIRRORA Link.".into());
            dev.capabilities = devices::capabilities_for(&dev);
            let _ = devices::store(&state.db, &dev);
            let _ = app.emit("device-updated", &dev);
        }
    }
}

// ---------------- Client pairing & session ----------------

struct ConnectingGuard {
    state: Arc<AppState>,
    key: String,
}
impl Drop for ConnectingGuard {
    fn drop(&mut self) {
        self.state.link.connecting.lock().remove(&self.key);
    }
}

pub async fn link_pair(
    app: AppHandle,
    state: Arc<AppState>,
    req: LinkPairRequest,
) -> AppResult<PairResult> {
    crate::security::ensure_unlocked(&state)?;
    let identity = identity(&state)?;

    let mut uri_expected_device: Option<String> = None;
    let mut uri_expected_fp: Option<String> = None;
    let (host, port, code, token, expected_fp) =
        if let Some(uri) = req.uri.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let payload = PairingPayload::from_uri(uri)
                .map_err(|e| coded("invalid_arguments", e.to_string()))?;
            uri_expected_device = Some(payload.device_id.clone());
            uri_expected_fp = Some(payload.fp.to_ascii_lowercase());
            (
                payload.host,
                payload.port,
                payload.code,
                payload.token,
                Some(payload.fp.to_ascii_lowercase()),
            )
        } else {
            let host = req.host.as_deref().unwrap_or("").trim().to_string();
            if host.is_empty()
                || host.len() > 253
                || host
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace() || c == '/')
            {
                return Err(coded(
                    "invalid_arguments",
                    "Enter the host name or IP address shown on the other device.",
                ));
            }
            let port = req.port.ok_or_else(|| {
                coded(
                    "invalid_arguments",
                    "Enter the MIRRORA Link port (default 45823).",
                )
            })?;
            if port == 0 {
                return Err(coded(
                    "invalid_arguments",
                    "Port must be between 1 and 65535.",
                ));
            }
            let code = req.code.as_deref().unwrap_or("").trim().to_string();
            if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
                return Err(coded(
                    "invalid_arguments",
                    "The pairing code must be exactly six digits.",
                ));
            }
            let expected_fp = match req
                .expected_fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(fp) => {
                    let fp = fp.replace([':', ' '], "").to_ascii_lowercase();
                    if fp.len() != 64 || !fp.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Err(coded(
                        "invalid_arguments",
                        "The expected certificate fingerprint must be 64 hexadecimal characters.",
                    ));
                    }
                    Some(fp)
                }
                None => None,
            };
            (host, port, code, None, expected_fp)
        };

    if expected_fp.as_deref() == Some(identity.fingerprint.as_str()) {
        return Err(coded("invalid_arguments", "That pairing payload belongs to this computer. Open the pairing screen on the other device."));
    }

    {
        let key = format!("{host}:{port}");
        let inserted = { state.link.connecting.lock().insert(key.clone()) };
        if !inserted {
            return Err(coded(
                "already_active",
                "A pairing attempt to that device is already in progress.",
            ));
        }
        let _guard = ConnectingGuard {
            state: state.clone(),
            key,
        };

        let addr = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|e| {
                coded(
                    "invalid_arguments",
                    format!("Unable to resolve {host}: {e}"),
                )
            })?
            .next()
            .ok_or_else(|| coded("invalid_arguments", format!("No address found for {host}.")))?;
        let mode = match &expected_fp {
            Some(fp) => VerifyMode::Pinned(
                fp_bytes(fp).map_err(|e| coded("invalid_arguments", e.to_string()))?,
            ),
            None => VerifyMode::Pairing,
        };
        let mut stream = connect_tls(addr, &identity, mode)
            .await
            .map_err(|e| coded("link_error", format!("Could not reach {host}:{port}: {e}")))?;
        let peer_fp = peer_fingerprint(&stream)
            .ok_or_else(|| coded("link_error", "The peer did not present a certificate."))?;
        if peer_fp == identity.fingerprint {
            return Err(coded(
                "link_error",
                "The endpoint presented this computer's own identity; self-pairing is not allowed.",
            ));
        }
        if let Some(fp) = &expected_fp {
            if fp != &peer_fp {
                return Err(coded(
                    "link_error",
                    "The server certificate does not match the fingerprint in the pairing payload.",
                ));
            }
        }

        let has_token = token.is_some();
        let mdns_name = state.settings.read().device_name.clone();
        let pair_req = LinkMessage::PairRequest {
            code,
            token,
            device_id: identity.device_id.clone(),
            name: mdns_name,
            platform: std::env::consts::OS.into(),
            expected_server_fingerprint: expected_fp.clone(),
            capabilities: local_capabilities(),
        };
        write_frame(&mut stream, &pair_req)
            .await
            .map_err(|e| coded("link_error", e.to_string()))?;
        let pair_timeout = if has_token {
            Duration::from_secs(15)
        } else {
            Duration::from_secs(70)
        };
        let response = tokio::time::timeout(pair_timeout, read_frame(&mut stream))
            .await
            .map_err(|_| {
                coded(
                    "timeout",
                    "The other device did not answer the pairing request in time.",
                )
            })?
            .map_err(|e| coded("link_error", e.to_string()))?;
        let (ok, error, r_device_id, r_name, r_platform, r_fp) = match response {
            LinkMessage::PairResponse {
                ok,
                error,
                device_id,
                name,
                platform,
                fingerprint,
                ..
            } => (ok, error, device_id, name, platform, fingerprint),
            LinkMessage::Error { code, message } => {
                return Err(coded("pairing_rejected", format!("{code}: {message}")))
            }
            _ => return Err(coded("link_error", "Unexpected response during pairing.")),
        };
        if !ok {
            return Err(coded("pairing_rejected", error.unwrap_or_else(|| "The other device rejected the pairing request. Check the code and try again.".into())));
        }
        let r_fp = r_fp.unwrap_or_default().to_ascii_lowercase();
        if r_fp != peer_fp {
            return Err(coded(
                "link_error",
                "The pairing response fingerprint does not match the TLS peer certificate.",
            ));
        }
        if let Some(expected_dev) = &uri_expected_device {
            if r_device_id.as_deref() != Some(expected_dev.as_str()) {
                return Err(coded(
                    "link_error",
                    "The paired device identity does not match the pairing payload.",
                ));
            }
        }
        if expected_fp.is_some() && uri_expected_fp.is_some() && expected_fp != uri_expected_fp {
            return Err(coded(
                "link_error",
                "Pairing payload fingerprints disagree.",
            ));
        }
        let peer_device_id = r_device_id
            .filter(|d| {
                !d.trim().is_empty() && d.len() <= 128 && !d.chars().any(|c| c.is_control())
            })
            .ok_or_else(|| {
                coded(
                    "link_error",
                    "The other device did not provide a valid identity.",
                )
            })?;
        if peer_device_id == identity.device_id {
            return Err(coded("link_error", "Self-pairing is not allowed."));
        }
        let peer_name = r_name.unwrap_or_else(|| "MIRRORA device".into());
        let peer_platform = r_platform.unwrap_or_else(|| "unknown".into());
        if peer_platform.chars().count() > 32 {
            return Err(coded("link_error", "Peer platform identifier is invalid."));
        }

        // Pin the peer only after the pairing exchange succeeded inside this TLS channel.
        let now = now_ms();
        let record = LinkPeerRecord {
            device_id: peer_device_id.clone(),
            name: peer_name.clone(),
            platform: peer_platform.clone(),
            fingerprint: peer_fp.clone(),
            paired_at: now,
        };
        save_peer(&state, &record)?;
        let dev = upsert_link_device(
            &app,
            &state,
            &peer_device_id,
            &peer_name,
            &peer_fp,
            &peer_platform,
            Some(format!("{host}:{port}")),
        )?;
        state.audit(
            &app,
            "link",
            "info",
            "You",
            "Device paired",
            &format!(
                "Paired with {} ({}) using a short-lived code. Certificate {} is now pinned.",
                dev.display_name(),
                peer_platform,
                short_fp(&peer_fp)
            ),
        );
        state.audit(
            &app,
            "link",
            "info",
            "You",
            "Link session established",
            &format!(
                "Outgoing TLS 1.3 session to {} ({}:{}).",
                dev.display_name(),
                host,
                port
            ),
        );
        let _ = app.emit("pairing-changed", ());

        let session_id = spawn_session(
            app.clone(),
            state.clone(),
            stream,
            identity.clone(),
            &dev,
            peer_fp,
            peer_platform,
            "outgoing",
            "client",
        )?;
        emit_link_status(&app, &state);
        Ok(PairResult {
            device: dev,
            session_id,
        })
    }
}

// ---------------- Server ----------------

pub async fn link_start_server(app: AppHandle, state: Arc<AppState>) -> AppResult<LinkStatus> {
    crate::security::ensure_unlocked(&state)?;
    let identity = identity(&state)?;
    {
        let rt = state.link.runtime.lock();
        if rt.is_some() {
            return Ok(link_status(&state));
        }
    }
    let listener = TcpListener::bind(("0.0.0.0", LINK_PORT))
        .await
        .map_err(|e| coded("port_in_use", format!("Unable to listen on port {LINK_PORT}: {e}. Another MIRRORA instance or program may be using it.")))?;

    let beacon_name = state.settings.read().device_name.clone();
    let beacon = mirrora_net::DiscoveryBeacon {
        v: 1,
        device_id: identity.device_id.clone(),
        name: beacon_name,
        platform: "windows".into(),
        kind: "windows_pc".into(),
        port: LINK_PORT,
        fingerprint: identity.fingerprint.clone(),
    };
    let (responder, discovery_active) = match spawn_responder(beacon) {
        Ok(r) => (Some(r), true),
        Err(e) => {
            tracing::warn!("discovery responder unavailable: {e}");
            (None, false)
        }
    };

    let semaphore = Arc::new(Semaphore::new(MAX_SESSIONS));
    let accept_app = app.clone();
    let accept_state = state.clone();
    let accept_identity = identity.clone();
    let task = tauri::async_runtime::spawn(async move {
        accept_loop(
            accept_app,
            accept_state,
            listener,
            accept_identity,
            semaphore,
        )
        .await;
    });
    {
        let mut rt = state.link.runtime.lock();
        *rt = Some(LinkRuntime {
            task,
            responder,
            discovery_active,
        });
    }
    state.settings.write().link_listen_enabled = true;
    state.persist_settings(&app);
    state.audit(
        &app,
        "link",
        "warning",
        "You",
        "MIRRORA Link listener started",
        &format!("Listening on 0.0.0.0:{LINK_PORT} with TLS 1.3 and pinned certificates. Incoming connections need approval unless a persistent session is granted. LAN discovery is {}.", if discovery_active { "active" } else { "unavailable" }),
    );
    emit_link_status(&app, &state);
    Ok(link_status(&state))
}

async fn accept_loop(
    app: AppHandle,
    state: Arc<AppState>,
    listener: TcpListener,
    identity: DeviceIdentity,
    semaphore: Arc<Semaphore>,
) {
    loop {
        match listener.accept().await {
            Ok((tcp, addr)) => {
                // Fail closed: reject non-LAN/public IPs and rate-limit per IP before TLS handshake.
                if !is_local_ip(addr.ip()) {
                    drop(tcp);
                    state.audit(
                        &app,
                        "link",
                        "warning",
                        "System",
                        "Non-LAN connection blocked",
                        &format!("Dropped incoming connection from non-local address {addr} before TLS handshake."),
                    );
                    continue;
                }
                if !check_ip_rate_limit(&state, addr.ip()) {
                    drop(tcp);
                    tracing::warn!(
                        "rate-limited incoming Link connection flood from {}",
                        addr.ip()
                    );
                    continue;
                }
                let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                    drop(tcp);
                    continue;
                };
                let app = app.clone();
                let state = state.clone();
                let identity = identity.clone();
                tauri::async_runtime::spawn(async move {
                    let _permit = permit;
                    if let Err(e) =
                        handle_incoming(app.clone(), state.clone(), tcp, addr, identity).await
                    {
                        tracing::warn!("incoming Link connection from {addr} ended: {e}");
                        let log_dir = state.data_dir.join("logs");
                        let _ = std::fs::create_dir_all(&log_dir);
                        let log_path = log_dir.join("link-errors.log");
                        let truncate = std::fs::metadata(&log_path)
                            .map(|m| m.len() >= 256 * 1024)
                            .unwrap_or(false);
                        let line = format!("{} | {addr} | {}\n", now_ms(), e.message);
                        let _ = std::fs::OpenOptions::new()
                            .create(true)
                            .write(true)
                            .append(!truncate)
                            .truncate(truncate)
                            .open(log_path)
                            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
                        state.audit(
                            &app,
                            "link",
                            "warning",
                            "System",
                            "Incoming Link connection failed",
                            &format!("{addr}: {}", e.message),
                        );
                    }
                });
            }
            Err(e) => {
                tracing::warn!("Link accept error: {e}");
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
        }
    }
}

struct AdmittedPeer {
    device_id: String,
    platform: String,
    fingerprint: String,
}

async fn send_error(stream: &mut mirrora_net::tls::ServerStream, message: &str) {
    let _ = write_frame(
        stream,
        &LinkMessage::Error {
            code: "rejected".into(),
            message: message.into(),
        },
    )
    .await;
}

async fn handle_incoming(
    app: AppHandle,
    state: Arc<AppState>,
    tcp: TcpStream,
    peer_addr: std::net::SocketAddr,
    identity: DeviceIdentity,
) -> AppResult<()> {
    let trusted = trusted_fingerprints(&state);
    let pairing_open = state
        .link
        .pairing
        .lock()
        .as_ref()
        .map(|w| w.info.expires_at > now_ms())
        .unwrap_or(false);
    let mode = if pairing_open {
        VerifyMode::Pairing
    } else if trusted.is_empty() {
        return Err(coded(
            "untrusted",
            "No trusted Link peers are paired and no pairing window is open.",
        ));
    } else {
        let mut set = HashSet::new();
        for fp in &trusted {
            if let Ok(bytes) = fp_bytes(fp) {
                set.insert(bytes);
            }
        }
        VerifyMode::PinnedAny(set)
    };
    let mut stream = accept_tls(tcp, &identity, mode)
        .await
        .map_err(|e| coded("link_error", format!("TLS handshake failed: {e}")))?;
    let peer_fp = accepted_peer_fingerprint(&stream)
        .ok_or_else(|| coded("link_error", "Incoming client presented no certificate."))?;
    let is_trusted = trusted.iter().any(|fp| fp == &peer_fp);

    let first = tokio::time::timeout(Duration::from_secs(12), read_frame(&mut stream))
        .await
        .map_err(|_| {
            coded(
                "timeout",
                "The connecting device did not start the protocol in time.",
            )
        })?
        .map_err(|e| coded("link_error", format!("Protocol error: {e}")))?;

    let admitted = match first {
        LinkMessage::PairRequest {
            code,
            token,
            device_id,
            name,
            platform,
            expected_server_fingerprint,
            ..
        } => {
            handle_pair_request(
                &app,
                &state,
                &identity,
                &mut stream,
                &peer_fp,
                is_trusted,
                code,
                token,
                device_id,
                name,
                platform,
                expected_server_fingerprint,
            )
            .await?
        }
        LinkMessage::Hello {
            device_id,
            name,
            platform,
            fingerprint,
            protocol,
            ..
        } => {
            if !is_trusted {
                send_error(&mut stream, "This device is not paired with this computer.").await;
                state.audit(&app, "link", "warning", "System", "Untrusted Link connection rejected", &format!("Rejected an incoming connection from {peer_addr} with unpinned certificate {}.", short_fp(&peer_fp)));
                return Err(coded("untrusted", "Unpinned client certificate."));
            }
            if protocol != LINK_PROTOCOL_VERSION {
                send_error(&mut stream, "Unsupported MIRRORA Link protocol version.").await;
                return Err(coded("protocol", "Unsupported protocol version."));
            }
            if fingerprint.to_ascii_lowercase() != peer_fp {
                send_error(
                    &mut stream,
                    "Hello fingerprint does not match the TLS client certificate.",
                )
                .await;
                return Err(coded("untrusted", "Hello fingerprint mismatch."));
            }
            let device_id = match validate_peer_text(&device_id, 128) {
                Some(v) => v,
                None => {
                    send_error(&mut stream, "Invalid device identity.").await;
                    return Err(coded("protocol", "Invalid device id."));
                }
            };
            let name = validate_peer_text(&name, 64).unwrap_or_else(|| "MIRRORA device".into());
            let platform = validate_peer_text(&platform, 32).unwrap_or_else(|| "unknown".into());
            if device_id == identity.device_id {
                send_error(&mut stream, "Self-connections are not allowed.").await;
                return Err(coded("protocol", "Self-connection refused."));
            }
            let dev_id = format!("link:{device_id}");
            let existing = state.db.get_json::<Device>("devices", &dev_id)?;
            if let Some(dev) = &existing {
                if dev.trust == TrustState::Revoked {
                    send_error(
                        &mut stream,
                        "This device has been revoked on this computer.",
                    )
                    .await;
                    return Err(coded("revoked", "Revoked device attempted to connect."));
                }
            }
            let now = now_ms();
            let trusted_without_prompt = existing
                .as_ref()
                .map(|d| d.auto_reconnect && d.has_permission(Permission::PersistentSession, now))
                .unwrap_or(false);
            let approval_needed =
                state.settings.read().require_connection_approval && !trusted_without_prompt;
            if approval_needed {
                let (tx, rx) = oneshot::channel();
                let approval_id = new_id();
                let info = ApprovalInfo {
                    id: approval_id.clone(),
                    device_id: dev_id.clone(),
                    device_name: name.clone(),
                    fingerprint: format_fingerprint(&peer_fp),
                    platform: platform.clone(),
                    requested_at: now,
                    expires_at: now + APPROVAL_TIMEOUT.as_millis() as i64,
                };
                state.link.pending_approvals.lock().insert(
                    approval_id.clone(),
                    PendingApproval {
                        info: info.clone(),
                        reply: tx,
                    },
                );
                let _ = app.emit("link-approval-request", &info);
                emit_link_status(&app, &state);
                let approved = match tokio::time::timeout(APPROVAL_TIMEOUT, rx).await {
                    Ok(Ok(v)) => v,
                    _ => false,
                };
                state.link.pending_approvals.lock().remove(&approval_id);
                emit_link_status(&app, &state);
                if !approved {
                    let _ = write_frame(
                        &mut stream,
                        &LinkMessage::Error {
                            code: "approval_denied".into(),
                            message: "The connection was not approved on this computer.".into(),
                        },
                    )
                    .await;
                    state.audit(
                        &app,
                        "link",
                        "warning",
                        "System",
                        "Incoming Link connection declined",
                        &format!(
                            "{} ({}) from {peer_addr} was not approved.",
                            name,
                            short_fp(&peer_fp)
                        ),
                    );
                    return Err(coded("approval_denied", "Connection not approved."));
                }
            }
            let dev =
                upsert_link_device(&app, &state, &device_id, &name, &peer_fp, &platform, None)?;
            let hello_settings = state.settings.read().clone();
            let _ = write_frame(&mut stream, &hello_message(&identity, &hello_settings)).await;
            state.audit(
                &app,
                "link",
                "info",
                "System",
                "Link session established",
                &format!(
                    "Incoming TLS 1.3 session from {} ({peer_addr}). Certificate {}.{}",
                    dev.display_name(),
                    short_fp(&peer_fp),
                    if hello_settings.require_connection_approval {
                        " Approved by user."
                    } else if trusted_without_prompt {
                        " Persistent session."
                    } else {
                        ""
                    }
                ),
            );
            AdmittedPeer {
                device_id,
                platform,
                fingerprint: peer_fp.clone(),
            }
        }
        _ => {
            send_error(&mut stream, "Unexpected first message.").await;
            return Err(coded("protocol", "Unexpected first frame."));
        }
    };

    // Re-check revocation right before admitting the session.
    if state
        .db
        .get_json::<Device>("devices", &format!("link:{}", admitted.device_id))?
        .map(|d| d.trust == TrustState::Revoked)
        .unwrap_or(false)
    {
        return Err(coded("revoked", "Device is revoked."));
    }
    let dev = state
        .db
        .get_json::<Device>("devices", &format!("link:{}", admitted.device_id))?
        .ok_or_else(|| coded("internal", "Paired device record missing."))?;
    spawn_session(
        app.clone(),
        state.clone(),
        stream,
        identity.clone(),
        &dev,
        admitted.fingerprint,
        admitted.platform,
        "incoming",
        "server",
    )?;
    emit_link_status(&app, &state);
    Ok(())
}

fn validate_peer_text(value: &str, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > max
        || trimmed.chars().any(|c| c.is_control())
    {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_pair_request(
    app: &AppHandle,
    state: &Arc<AppState>,
    identity: &DeviceIdentity,
    stream: &mut mirrora_net::tls::ServerStream,
    peer_fp: &str,
    is_trusted: bool,
    code: String,
    token: Option<String>,
    device_id: String,
    name: String,
    platform: String,
    expected_server_fingerprint: Option<String>,
) -> AppResult<AdmittedPeer> {
    let fail = |msg: &str| -> AppError { coded("pairing_rejected", msg.to_string()) };
    let now = now_ms();
    let locked_until = *state.link.lockout_until.lock();
    if let Some(until) = locked_until {
        if now < until {
            let secs = ((until - now) / 1000).max(1);
            let msg = format!("Too many failed pairing attempts. Try again in {secs} seconds.");
            let _ = write_frame(
                stream,
                &LinkMessage::PairResponse {
                    ok: false,
                    error: Some(msg.clone()),
                    device_id: None,
                    name: None,
                    platform: None,
                    fingerprint: None,
                    capabilities: Vec::new(),
                },
            )
            .await;
            return Err(fail(&msg));
        }
    }
    let window = state
        .link
        .pairing
        .lock()
        .clone()
        .filter(|w| w.info.expires_at > now);
    let Some(window) = window else {
        let msg = "No pairing window is open on this computer. Start pairing there first.";
        let _ = write_frame(
            stream,
            &LinkMessage::PairResponse {
                ok: false,
                error: Some(msg.into()),
                device_id: None,
                name: None,
                platform: None,
                fingerprint: None,
                capabilities: Vec::new(),
            },
        )
        .await;
        state.audit(
            app,
            "link",
            "warning",
            "System",
            "Pairing rejected",
            &format!(
                "A pairing attempt from {peer_fp_short} arrived with no pairing window open.",
                peer_fp_short = short_fp(peer_fp)
            ),
        );
        return Err(fail(msg));
    };

    let reject = |reason: String| -> AppError {
        // Count every failed application-layer authentication attempt.
        let mut attempts = state.link.failed_attempts.lock();
        let now2 = now_ms();
        attempts.retain(|t| now2 - *t < 120_000);
        attempts.push(now2);
        let count = attempts.len();
        if count >= MAX_PAIR_FAILURES {
            *state.link.lockout_until.lock() = Some(now2 + PAIRING_LOCKOUT_MS);
            *state.link.pairing.lock() = None;
            attempts.clear();
            let _ = app.emit("pairing-changed", ());
            state.audit(
                app,
                "link",
                "critical",
                "System",
                "Pairing locked out",
                &format!(
                    "{count} failed pairing attempts. Pairing was closed and locked for 5 minutes."
                ),
            );
        }
        state.audit(
            app,
            "link",
            "warning",
            "System",
            "Pairing attempt rejected",
            &reason,
        );
        coded("pairing_rejected", reason)
    };

    if let Some(expected) = expected_server_fingerprint.as_deref() {
        if !constant_time_eq(
            expected.to_ascii_lowercase().as_bytes(),
            identity.fingerprint.as_bytes(),
        ) {
            let reason =
                reject("The pairing request expected a different server certificate.".into());
            let _ = write_frame(
                stream,
                &LinkMessage::PairResponse {
                    ok: false,
                    error: Some("Server certificate does not match the pairing payload.".into()),
                    device_id: None,
                    name: None,
                    platform: None,
                    fingerprint: None,
                    capabilities: Vec::new(),
                },
            )
            .await;
            return Err(reason);
        }
    }
    if !constant_time_eq(code.as_bytes(), window.info.code.as_bytes()) {
        let reason = reject("Incorrect pairing code.".into());
        let _ = write_frame(
            stream,
            &LinkMessage::PairResponse {
                ok: false,
                error: Some("Incorrect pairing code.".into()),
                device_id: None,
                name: None,
                platform: None,
                fingerprint: None,
                capabilities: Vec::new(),
            },
        )
        .await;
        return Err(reason);
    }
    match (&window.token, token.as_deref()) {
        // Manual six-digit entry without a QR token is allowed, but we require explicit host-side
        // fingerprint confirmation below to block LAN MITM relay during the pairing window.
        (_, None) => {}
        (Some(expected), Some(provided)) => {
            if !constant_time_eq(expected.as_bytes(), provided.as_bytes()) {
                let reason = reject("The QR pairing token is invalid or expired.".into());
                let _ = write_frame(
                    stream,
                    &LinkMessage::PairResponse {
                        ok: false,
                        error: Some("The QR pairing token is invalid or expired.".into()),
                        device_id: None,
                        name: None,
                        platform: None,
                        fingerprint: None,
                        capabilities: Vec::new(),
                    },
                )
                .await;
                return Err(reason);
            }
        }
        (None, Some(_)) => {
            let reason = reject("Unexpected pairing token.".into());
            let _ = write_frame(
                stream,
                &LinkMessage::PairResponse {
                    ok: false,
                    error: Some("Unexpected pairing token.".into()),
                    device_id: None,
                    name: None,
                    platform: None,
                    fingerprint: None,
                    capabilities: Vec::new(),
                },
            )
            .await;
            return Err(reason);
        }
    }
    let is_manual_pairing = token.is_none();
    if peer_fp == identity.fingerprint {
        let reason = reject("Self-pairing is not allowed.".into());
        let _ = write_frame(
            stream,
            &LinkMessage::PairResponse {
                ok: false,
                error: Some("Self-pairing is not allowed.".into()),
                device_id: None,
                name: None,
                platform: None,
                fingerprint: None,
                capabilities: Vec::new(),
            },
        )
        .await;
        return Err(reason);
    }

    // Prefer the already pinned identity for this certificate; otherwise accept validated claims.
    let existing = peer_by_fingerprint(state, peer_fp);
    let claimed_name = validate_peer_text(&name, 64).unwrap_or_else(|| "MIRRORA device".into());
    let claimed_platform = validate_peer_text(&platform, 32).unwrap_or_else(|| "unknown".into());
    let peer_device_id = match &existing {
        Some(rec) => rec.device_id.clone(),
        None => validate_peer_text(&device_id, 128)
            .ok_or_else(|| reject("Invalid device identity in pairing request.".into()))?,
    };
    if peer_device_id == identity.device_id {
        let _ = write_frame(
            stream,
            &LinkMessage::PairResponse {
                ok: false,
                error: Some("Self-pairing is not allowed.".into()),
                device_id: None,
                name: None,
                platform: None,
                fingerprint: None,
                capabilities: Vec::new(),
            },
        )
        .await;
        return Err(fail("Self-pairing is not allowed."));
    }
    // Block revoked devices BEFORE persisting link_peers, closing the pairing window, or returning ok: true.
    if state
        .db
        .get_json::<Device>("devices", &format!("link:{peer_device_id}"))?
        .map(|d| d.trust == TrustState::Revoked)
        .unwrap_or(false)
    {
        let reason = reject("Revoked device attempted to re-pair.".into());
        let _ = write_frame(
            stream,
            &LinkMessage::PairResponse {
                ok: false,
                error: Some("This device has been revoked on this computer.".into()),
                device_id: None,
                name: None,
                platform: None,
                fingerprint: None,
                capabilities: Vec::new(),
            },
        )
        .await;
        return Err(reason);
    }

    // Manual 6-digit pairing has no QR token or pinned server fingerprint, so require explicit
    // host-side approval showing the peer's certificate fingerprint before pinning trust.
    if is_manual_pairing {
        let (tx, rx) = oneshot::channel();
        let approval_id = new_id();
        let info = ApprovalInfo {
            id: approval_id.clone(),
            device_id: format!("link:{peer_device_id}"),
            device_name: format!("{claimed_name} (verify fingerprint)"),
            fingerprint: format_fingerprint(peer_fp),
            platform: claimed_platform.clone(),
            requested_at: now,
            expires_at: now + APPROVAL_TIMEOUT.as_millis() as i64,
        };
        state.link.pending_approvals.lock().insert(
            approval_id.clone(),
            PendingApproval {
                info: info.clone(),
                reply: tx,
            },
        );
        let _ = app.emit("link-approval-request", &info);
        emit_link_status(app, state);
        let approved = match tokio::time::timeout(APPROVAL_TIMEOUT, rx).await {
            Ok(Ok(v)) => v,
            _ => false,
        };
        state.link.pending_approvals.lock().remove(&approval_id);
        emit_link_status(app, state);
        if !approved {
            let reason =
                reject("Manual pairing fingerprint was not approved on this computer.".into());
            let _ = write_frame(
                stream,
                &LinkMessage::PairResponse {
                    ok: false,
                    error: Some("Pairing fingerprint was not approved on this computer.".into()),
                    device_id: None,
                    name: None,
                    platform: None,
                    fingerprint: None,
                    capabilities: Vec::new(),
                },
            )
            .await;
            return Err(reason);
        }
    }
    let rec = if let Some(rec) = existing {
        rec
    } else {
        LinkPeerRecord {
            device_id: peer_device_id.clone(),
            name: claimed_name.clone(),
            platform: claimed_platform.clone(),
            fingerprint: peer_fp.to_string(),
            paired_at: now,
        }
    };
    save_peer(state, &rec)?;

    // Close the pairing window immediately: codes and tokens are single-use.
    *state.link.pairing.lock() = None;
    state.link.failed_attempts.lock().clear();
    let _ = app.emit("pairing-changed", ());

    let response = LinkMessage::PairResponse {
        ok: true,
        error: None,
        device_id: Some(identity.device_id.clone()),
        name: Some(state.settings.read().device_name.clone()),
        platform: Some(std::env::consts::OS.into()),
        fingerprint: Some(identity.fingerprint.clone()),
        capabilities: local_capabilities(),
    };
    write_frame(stream, &response)
        .await
        .map_err(|e| coded("link_error", e.to_string()))?;
    let hello_settings = state.settings.read().clone();
    let _ = write_frame(stream, &hello_message(identity, &hello_settings)).await;

    // The client session sends its own Hello frame; the pairing itself established the pin.
    state.audit(
        app,
        "link",
        "info",
        "You",
        "Device paired",
        &format!(
            "Paired with {} ({}){}. Certificate {} is now pinned. Pairing window closed.",
            rec.name,
            rec.platform,
            if is_trusted { " (re-pinned)" } else { "" },
            short_fp(peer_fp)
        ),
    );
    let dev = upsert_link_device(
        app,
        state,
        &peer_device_id,
        &rec.name,
        peer_fp,
        &rec.platform,
        None,
    )?;
    let _ = dev;
    Ok(AdmittedPeer {
        device_id: peer_device_id,
        platform: rec.platform,
        fingerprint: peer_fp.to_string(),
    })
}

// ---------------- Shared session plumbing ----------------

#[allow(clippy::too_many_arguments)]
fn spawn_session<S>(
    app: AppHandle,
    state: Arc<AppState>,
    stream: S,
    identity: DeviceIdentity,
    dev: &Device,
    peer_fp: String,
    platform: String,
    direction: &'static str,
    role: &'static str,
) -> AppResult<String>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let now = now_ms();
    let session_id = new_id();
    let session = Session {
        id: session_id.clone(),
        device_id: dev.id.clone(),
        device_name: dev.display_name().to_string(),
        kind: "link".into(),
        transport: "MIRRORA Link · TLS 1.3".into(),
        status: "active".into(),
        started_at: now,
        ended_at: None,
        detail: format!(
            "TLS 1.3 mutual authentication · peer {} · {}",
            if platform.is_empty() {
                "unknown"
            } else {
                &platform
            },
            short_fp(&peer_fp)
        ),
    };
    state
        .db
        .put_json("sessions", &session.id, &session, "started_at")?;
    let _ = app.emit("session-updated", &session);

    let (reader, mut writer) = tokio::io::split(stream);
    let (tx, mut rx) = mpsc::unbounded_channel::<LinkMessage>();
    let shutdown = Arc::new(Notify::new());
    let link_session = LinkSession {
        id: session_id.clone(),
        device_id: dev.id.clone(),
        device_name: dev.display_name().to_string(),
        fingerprint: peer_fp.clone(),
        platform: platform.clone(),
        established_at: now,
        direction: direction.to_string(),
        tx: tx.clone(),
        shutdown: shutdown.clone(),
    };
    state
        .link
        .sessions
        .lock()
        .insert(session_id.clone(), link_session);

    // If this is the outgoing (client) side, greet the server inside the encrypted channel.
    if role == "client" {
        let _ = tx.send(hello_message(&identity, &state.settings.read().clone()));
    }

    let writer_shutdown = shutdown.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if write_frame(&mut writer, &msg).await.is_err() {
                break;
            }
        }
        writer_shutdown.notify_one();
    });

    let app_task = app.clone();
    let state_task = state.clone();
    let sid = session_id.clone();
    tauri::async_runtime::spawn(async move {
        session_read_loop(
            app_task.clone(),
            state_task.clone(),
            reader,
            sid.clone(),
            tx,
            shutdown,
        )
        .await;
        finalize_session(&app_task, &state_task, &sid).await;
    });
    Ok(session_id)
}

async fn session_read_loop<R: AsyncRead + Unpin>(
    app: AppHandle,
    state: Arc<AppState>,
    mut reader: R,
    session_id: String,
    tx: mpsc::UnboundedSender<LinkMessage>,
    shutdown: Arc<Notify>,
) {
    let mut incoming_files: HashMap<String, mirrora_net::LinkReceiveSession> = HashMap::new();
    loop {
        tokio::select! {
            biased;
            _ = shutdown.notified() => break,
            frame = read_frame(&mut reader) => {
                let Ok(msg) = frame else { break };
                let Some(sess) = state.link.sessions.lock().get(&session_id).cloned() else { break };
                match msg {
                    LinkMessage::Ping { nonce } => {
                        let _ = tx.send(LinkMessage::Pong { nonce });
                    }
                    LinkMessage::Pong { .. } | LinkMessage::Hello { .. } | LinkMessage::PairResponse { .. } | LinkMessage::ClipboardAck { .. } => {}
                    LinkMessage::Disconnect { .. } => break,
                    LinkMessage::Error { .. } => break,
                    LinkMessage::Clipboard { text, mime } => {
                        let now = now_ms();
                        let settings = state.settings.read().clone();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = settings.clipboard_sync_enabled
                            && !state.privacy.lock().locked
                            && dev.as_ref().map(|d| d.trust == TrustState::Trusted && d.clipboard_sync && d.has_permission(Permission::Clipboard, now)).unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::ClipboardAck { ok: false, error: Some("Clipboard exchange is not enabled for this device.".into()) });
                            continue;
                        }
                        if text.len() > MAX_CLIPBOARD_BYTES {
                            let _ = tx.send(LinkMessage::ClipboardAck { ok: false, error: Some("Clipboard item exceeds 64 KB.".into()) });
                            continue;
                        }
                        match clipboard::store_received(&app, &state, &sess.device_id, &sess.device_name, text.clone(), mime, settings.clipboard_auto_apply) {
                            Ok(_entry) => {
                                if settings.clipboard_auto_apply {
                                    if let Err(e) = app.clipboard().write_text(text) {
                                        tracing::warn!("clipboard auto-apply failed: {e}");
                                    }
                                }
                                let _ = tx.send(LinkMessage::ClipboardAck { ok: true, error: None });
                                state.audit(&app, "clipboard", "info", &sess.device_name, "Clipboard text received", &format!("Received {} bytes of text from {}.", _entry.text.len(), sess.device_name));
                                automation::trigger_event(&app, &state, EventKind::ClipboardReceived, Some(sess.device_id.clone()));
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::ClipboardAck { ok: false, error: Some(e.message) });
                            }
                        }
                    }
                    LinkMessage::PairRequest { .. } => {
                        // Pairing requests are only valid as the first frame.
                        break;
                    }
                    LinkMessage::FileOffer {
                        id,
                        name,
                        size,
                        mime,
                        sha256,
                        chunk_size,
                    } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::FileAccess, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::FileReject {
                                id,
                                reason: "File access permission is not enabled for this device."
                                    .into(),
                            });
                            continue;
                        }
                        if incoming_files.len() >= 8 {
                            let _ = tx.send(LinkMessage::FileReject {
                                id,
                                reason: "Too many simultaneous incoming transfers.".into(),
                            });
                            continue;
                        }
                        let offer = match mirrora_net::transfer::validate_offer(
                            &id, &name, size, &mime, &sha256, chunk_size,
                        ) {
                            Ok(o) => o,
                            Err(e) => {
                                let _ = tx.send(LinkMessage::FileReject {
                                    id,
                                    reason: e.to_string(),
                                });
                                continue;
                            }
                        };
                        let dest_dir = crate::files::downloads_dir(&state);
                        match mirrora_net::LinkReceiveSession::open(offer, &dest_dir) {
                            Ok(rx_sess) => {
                                let accept = rx_sess.accept_frame();
                                state.audit(
                                    &app,
                                    "files",
                                    "info",
                                    &sess.device_name,
                                    "Link file transfer accepted",
                                    &format!(
                                        "Accepted {} ({} bytes) from {}.",
                                        rx_sess.offer.safe_name,
                                        rx_sess.offer.size,
                                        sess.device_name
                                    ),
                                );
                                incoming_files.insert(id, rx_sess);
                                let _ = tx.send(accept);
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::FileReject {
                                    id,
                                    reason: format!("Unable to prepare destination: {e}"),
                                });
                            }
                        }
                    }
                    LinkMessage::FileChunk {
                        id,
                        offset,
                        data_b64,
                    } => {
                        if state.privacy.lock().locked {
                            if let Some(rx_sess) = incoming_files.remove(&id) {
                                rx_sess.cancel();
                            }
                            let _ = tx.send(LinkMessage::FileCancel {
                                id,
                                reason: "Privacy Lock engaged.".into(),
                            });
                            continue;
                        }
                        let Some(rx_sess) = incoming_files.get_mut(&id) else {
                            let _ = tx.send(LinkMessage::FileCancel {
                                id,
                                reason: "Unknown transfer id.".into(),
                            });
                            continue;
                        };
                        match rx_sess.write_chunk(offset, &data_b64) {
                            Ok(next_offset) => {
                                let _ = tx.send(LinkMessage::FileAck {
                                    id: id.clone(),
                                    next_offset,
                                });
                                if rx_sess.is_complete() {
                                    if let Some(done) = incoming_files.remove(&id) {
                                        let expected_sha = done.offer.sha256.clone();
                                        let safe_name = done.offer.safe_name.clone();
                                        match done.finalize() {
                                            Ok(final_path) => {
                                                let _ = tx.send(LinkMessage::FileComplete {
                                                    id,
                                                    sha256: expected_sha,
                                                    ok: true,
                                                    error: None,
                                                });
                                                state.audit(
                                                    &app,
                                                    "files",
                                                    "info",
                                                    &sess.device_name,
                                                    "Link file received",
                                                    &format!(
                                                        "Verified and saved {} to {}.",
                                                        safe_name,
                                                        final_path.display()
                                                    ),
                                                );
                                                let _ = app.emit("transfers-changed", ());
                                            }
                                            Err(e) => {
                                                let _ = tx.send(LinkMessage::FileComplete {
                                                    id,
                                                    sha256: expected_sha,
                                                    ok: false,
                                                    error: Some(e.to_string()),
                                                });
                                                state.audit(
                                                    &app,
                                                    "files",
                                                    "warning",
                                                    &sess.device_name,
                                                    "Link file verification failed",
                                                    &format!("{safe_name}: {e}"),
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                if let Some(bad) = incoming_files.remove(&id) {
                                    bad.cancel();
                                }
                                let _ = tx.send(LinkMessage::FileCancel {
                                    id,
                                    reason: e.to_string(),
                                });
                            }
                        }
                    }
                    LinkMessage::FilePause { id } => {
                        // Drop handle cleanly while keeping .mirrora-part on disk for resume.
                        incoming_files.remove(&id);
                    }
                    LinkMessage::FileCancel { id, .. } => {
                        if let Some(rx_sess) = incoming_files.remove(&id) {
                            rx_sess.cancel();
                        }
                    }
                    LinkMessage::Notification {
                        id,
                        package_name,
                        app_name,
                        title,
                        text,
                        timestamp,
                        redacted,
                    } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::Notifications, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            continue;
                        }
                        let safe_title: String = title.chars().take(120).collect();
                        let safe_text: String = if redacted {
                            String::new()
                        } else {
                            text.chars()
                                .take(mirrora_net::MAX_NOTIFICATION_TEXT_BYTES)
                                .collect()
                        };
                        let _ = app.emit(
                            "notification-received",
                            serde_json::json!({
                                "deviceId": sess.device_id,
                                "deviceName": sess.device_name,
                                "id": id,
                                "packageName": package_name,
                                "appName": app_name,
                                "title": safe_title,
                                "text": safe_text,
                                "timestamp": timestamp,
                                "redacted": redacted,
                            }),
                        );
                        // Never write notification contents to logs or audit detail.
                        state.audit(
                            &app,
                            "notifications",
                            "info",
                            &sess.device_name,
                            "Notification received",
                            &format!(
                                "From {} (redacted: {}).",
                                app_name,
                                if redacted { "yes" } else { "no" }
                            ),
                        );
                    }
                    LinkMessage::NotificationDismiss { id } => {
                        let _ = app.emit(
                            "notification-dismissed",
                            serde_json::json!({
                                "deviceId": sess.device_id,
                                "id": id,
                            }),
                        );
                    }
                    LinkMessage::NotificationClearAll {} => {
                        let _ = app.emit(
                            "notifications-cleared",
                            serde_json::json!({ "deviceId": sess.device_id }),
                        );
                    }
                    LinkMessage::DeviceStatus {
                        battery_pct,
                        charging,
                        platform,
                        app_version,
                    } => {
                        let _ = app.emit(
                            "device-status-updated",
                            serde_json::json!({
                                "deviceId": sess.device_id,
                                "deviceName": sess.device_name,
                                "batteryPct": battery_pct,
                                "charging": charging,
                                "platform": platform,
                                "appVersion": app_version,
                            }),
                        );
                    }
                    LinkMessage::RingRequest { action } => {
                        let _ = app.emit(
                            "ring-requested",
                            serde_json::json!({
                                "deviceId": sess.device_id,
                                "deviceName": sess.device_name,
                                "action": action,
                            }),
                        );
                    }
                    LinkMessage::FileAccept { .. }
                    | LinkMessage::FileReject { .. }
                    | LinkMessage::FileAck { .. }
                    | LinkMessage::FileComplete { .. }
                    | LinkMessage::RemoteAck { .. } => {}
                    LinkMessage::RemoteKey { action } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::RemoteInput, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::RemoteAck {
                                ok: false,
                                error: Some("Remote input permission is not enabled.".into()),
                            });
                            continue;
                        }
                        let _ = app.emit(
                            "remote-control-active",
                            serde_json::json!({
                                "deviceId": sess.device_id,
                                "deviceName": sess.device_name,
                                "action": action,
                            }),
                        );
                        match crate::remote::execute_key_action(&action) {
                            Ok(()) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: true,
                                    error: None,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some(e),
                                });
                            }
                        }
                    }
                    LinkMessage::RemotePointer {
                        dx,
                        dy,
                        button,
                        action,
                    } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::RemoteInput, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::RemoteAck {
                                ok: false,
                                error: Some("Remote input permission is not enabled.".into()),
                            });
                            continue;
                        }
                        match crate::remote::validate_pointer(dx, dy, &button, &action) {
                            Ok(()) => {
                                let _ = app.emit(
                                    "remote-control-active",
                                    serde_json::json!({
                                        "deviceId": sess.device_id,
                                        "deviceName": sess.device_name,
                                        "action": format!("pointer:{action}"),
                                    }),
                                );
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: true,
                                    error: None,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some(e),
                                });
                            }
                        }
                    }
                    LinkMessage::RemoteText { text } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::RemoteInput, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::RemoteAck {
                                ok: false,
                                error: Some("Remote input permission is not enabled.".into()),
                            });
                            continue;
                        }
                        match crate::remote::validate_remote_text(&text) {
                            Ok(()) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: true,
                                    error: None,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some(e),
                                });
                            }
                        }
                    }
                    LinkMessage::RemoteWorkflow { workflow_id } => {
                        let now = now_ms();
                        let dev = devices::get(&state, &sess.device_id).ok();
                        let allowed = !state.privacy.lock().locked
                            && dev
                                .as_ref()
                                .map(|d| {
                                    d.trust == TrustState::Trusted
                                        && d.has_permission(Permission::RemoteInput, now)
                                })
                                .unwrap_or(false);
                        if !allowed {
                            let _ = tx.send(LinkMessage::RemoteAck {
                                ok: false,
                                error: Some("Remote control permission is not enabled.".into()),
                            });
                            continue;
                        }
                        let wf = match automation::get_workflow(&state.db, &workflow_id) {
                            Ok(w) if w.enabled => w,
                            Ok(_) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some("Workflow is disabled.".into()),
                                });
                                continue;
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some(e.message),
                                });
                                continue;
                            }
                        };
                        match automation::run_workflow(
                            app.clone(),
                            state.clone(),
                            wf.id,
                            Some(sess.device_id.clone()),
                            Some(format!("Remote ({})", sess.device_name)),
                        )
                        .await
                        {
                            Ok(_) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: true,
                                    error: None,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(LinkMessage::RemoteAck {
                                    ok: false,
                                    error: Some(e.message),
                                });
                            }
                        }
                    }
                    LinkMessage::PanicLock { reason } => {
                        let dev = devices::get(&state, &sess.device_id).ok();
                        if dev.as_ref().map(|d| d.trust == TrustState::Trusted).unwrap_or(false) {
                            crate::security::privacy_lock(&app, &state);
                            state.audit(
                                &app,
                                "security",
                                "warning",
                                &sess.device_name,
                                "Remote panic lock engaged",
                                &format!("Locked by trusted peer {}: {}", sess.device_name, reason),
                            );
                        }
                    }
                }
            }
        }
    }
}

async fn finalize_session(app: &AppHandle, state: &AppState, session_id: &str) {
    let removed = state.link.sessions.lock().remove(session_id);
    let device_name = removed
        .as_ref()
        .map(|s| s.device_name.clone())
        .unwrap_or_default();
    let device_id = removed
        .as_ref()
        .map(|s| s.device_id.clone())
        .unwrap_or_default();
    if removed.is_some() {
        if let Ok(Some(mut session)) = state.db.get_json::<Session>("sessions", session_id) {
            session.status = "completed".into();
            session.ended_at = Some(now_ms());
            let _ = state
                .db
                .put_json("sessions", &session.id, &session, "started_at");
            let _ = app.emit("session-updated", &session);
        }
        if !device_id.is_empty() {
            state.audit(
                app,
                "link",
                "info",
                "System",
                "Link session ended",
                &format!("TLS session with {device_name} was closed."),
            );
            mark_offline_if_no_sessions(app, state, &device_id);
        }
    }
    emit_link_status(app, state);
}

pub fn link_close_session(app: &AppHandle, state: &AppState, session_id: &str) -> AppResult<()> {
    let sess = state
        .link
        .sessions
        .lock()
        .remove(session_id)
        .ok_or_else(|| coded("not_found", "That Link session is no longer active."))?;
    let _ = sess.tx.send(LinkMessage::Disconnect {
        reason: "Closed on this computer.".into(),
    });
    // Give the writer a brief chance to flush the Disconnect frame before the reader finalizes.
    let shutdown = sess.shutdown.clone();
    shutdown.notify_one();
    emit_link_status(app, state);
    Ok(())
}

fn close_sessions_for_device(app: &AppHandle, state: &AppState, device_id: &str) {
    let targets: Vec<String> = state
        .link
        .sessions
        .lock()
        .values()
        .filter(|s| s.device_id == device_id)
        .map(|s| s.id.clone())
        .collect();
    for id in targets {
        let _ = link_close_session(app, state, &id);
    }
    // Mark the device offline immediately; finalize_session will confirm later.
    mark_offline_if_no_sessions(app, state, device_id);
}

// ---------------- Command services ----------------

pub fn link_begin_pairing(
    app: AppHandle,
    state: Arc<AppState>,
    ttl_seconds: Option<u32>,
) -> AppResult<PairingInfo> {
    crate::security::ensure_unlocked(&state)?;
    let identity = identity(&state)?;
    {
        let rt = state.link.runtime.lock();
        if rt.is_none() {
            return Err(coded(
                "not_running",
                "Start the MIRRORA Link listener before opening a pairing window.",
            ));
        }
    }
    {
        let until = *state.link.lockout_until.lock();
        if let Some(u) = until.filter(|u| *u > now_ms()) {
            return Err(coded("rate_limited", format!("Pairing is temporarily locked after repeated failures. Try again in {} seconds.", (u - now_ms()) / 1000 + 1)));
        }
    }
    let ttl = ttl_seconds.unwrap_or(120).clamp(30, 300);
    let host = mirrora_adb::local_ipv4_addresses()
        .into_iter()
        .find(|ip| !ip.starts_with("127."))
        .unwrap_or_else(|| "127.0.0.1".into());
    let code = random_pairing_code();
    let token = random_pairing_token();
    let name = state.settings.read().device_name.clone();
    let payload = PairingPayload {
        v: 1,
        host: host.clone(),
        port: LINK_PORT,
        code: code.clone(),
        token: Some(token.clone()),
        fp: identity.fingerprint.clone(),
        device_id: identity.device_id.clone(),
        name: name.clone(),
    };
    let uri = payload
        .to_uri()
        .map_err(|e| coded("link_error", e.to_string()))?;
    let expires_at = now_ms() + (ttl as i64) * 1000;
    let info = PairingInfo {
        code,
        uri,
        host,
        port: LINK_PORT,
        fingerprint: format_fingerprint(&identity.fingerprint),
        device_name: name,
        expires_at,
        ttl_seconds: ttl,
    };
    *state.link.pairing.lock() = Some(PairingWindow {
        info: info.clone(),
        token: Some(token),
    });
    state.audit(&app, "link", "info", "You", "Pairing window opened", &format!("A single-use pairing window is open for {ttl} seconds. The code and QR token are shown only in MIRRORA."));
    let _ = app.emit("pairing-changed", ());
    emit_link_status(&app, &state);
    Ok(info)
}

pub fn link_cancel_pairing(app: &AppHandle, state: &AppState) -> AppResult<()> {
    let had = state.link.pairing.lock().take().is_some();
    if had {
        state.audit(
            app,
            "link",
            "info",
            "You",
            "Pairing window closed",
            "The active pairing code and token were invalidated.",
        );
    }
    let _ = app.emit("pairing-changed", ());
    emit_link_status(app, state);
    Ok(())
}

pub async fn link_discover(state: &Arc<AppState>) -> AppResult<Vec<DiscoveredPeer>> {
    let exclude = state.identity.as_ref().map(|i| i.device_id.clone());
    let peers = discover(Duration::from_millis(1300), exclude.as_deref())
        .await
        .map_err(|e| coded("link_error", format!("Discovery failed: {e}")))?;
    Ok(peers)
}

pub fn link_send_clipboard(
    app: &AppHandle,
    state: &AppState,
    session_id: String,
    text: String,
) -> AppResult<clipboard::ClipboardEntry> {
    crate::security::ensure_unlocked(state)?;
    if text.is_empty() {
        return Err(coded("invalid_arguments", "Clipboard text is empty."));
    }
    if text.len() > MAX_CLIPBOARD_BYTES {
        return Err(coded(
            "too_large",
            "Clipboard text exceeds the 64 KB Link limit.",
        ));
    }
    if text.contains('\0') {
        return Err(coded(
            "invalid_arguments",
            "Clipboard text contains unsupported control characters.",
        ));
    }
    let sess = state
        .link
        .sessions
        .lock()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| coded("not_found", "That Link session is no longer active."))?;
    let settings = state.settings.read().clone();
    if !settings.clipboard_sync_enabled {
        return Err(coded(
            "disabled",
            "Clipboard exchange is disabled. Enable it in Settings or on the Clipboard page first.",
        ));
    }
    let now = now_ms();
    let dev = devices::get(state, &sess.device_id)?;
    if dev.trust != TrustState::Trusted {
        return Err(coded("untrusted", "This device is not trusted."));
    }
    if !dev.clipboard_sync || !dev.has_permission(Permission::Clipboard, now) {
        return Err(coded("permission_denied", "Clipboard access is not enabled for this device. Grant the Clipboard permission and enable clipboard sync for it first."));
    }
    sess.tx
        .send(LinkMessage::Clipboard {
            text: text.clone(),
            mime: "text/plain".into(),
        })
        .map_err(|_| {
            coded(
                "session_closed",
                "The Link session closed before the clipboard text could be sent.",
            )
        })?;
    let entry = clipboard::store_sent(app, state, &sess.device_id, &sess.device_name, text)?;
    state.audit(
        app,
        "clipboard",
        "info",
        "You",
        "Clipboard text sent",
        &format!(
            "Sent {} bytes of text to {}.",
            entry.text.len(),
            sess.device_name
        ),
    );
    Ok(entry)
}

pub fn link_respond_approval(
    app: &AppHandle,
    state: &AppState,
    approval_id: String,
    approve: bool,
) -> AppResult<()> {
    let pending = state
        .link
        .pending_approvals
        .lock()
        .remove(&approval_id)
        .ok_or_else(|| {
            coded(
                "not_found",
                "That connection request has already expired or was answered.",
            )
        })?;
    let _ = pending.reply.send(approve);
    state.audit(
        app,
        "link",
        if approve { "info" } else { "warning" },
        "You",
        if approve {
            "Incoming connection approved"
        } else {
            "Incoming connection denied"
        },
        &format!(
            "{} ({}) from {}",
            pending.info.device_name, pending.info.platform, pending.info.fingerprint
        ),
    );
    emit_link_status(app, state);
    Ok(())
}

pub fn link_stop_server(app: &AppHandle, state: &AppState) {
    *state.link.pairing.lock() = None;
    let pending: Vec<PendingApproval> = state
        .link
        .pending_approvals
        .lock()
        .drain()
        .map(|(_, v)| v)
        .collect();
    for p in pending {
        let _ = p.reply.send(false);
    }
    // Close sessions before stopping the listener so peers receive a clean Disconnect.
    let session_ids: Vec<String> = state.link.sessions.lock().keys().cloned().collect();
    for id in session_ids {
        let _ = link_close_session(app, state, &id);
    }
    let runtime = state.link.runtime.lock().take();
    if let Some(rt) = runtime {
        rt.task.abort();
        if let Some(responder) = rt.responder {
            responder.stop();
        }
        state.audit(
            app,
            "link",
            "warning",
            "You",
            "MIRRORA Link listener stopped",
            "The listener, LAN discovery and all active Link sessions were stopped.",
        );
    }
    state.settings.write().link_listen_enabled = false;
    state.persist_settings(app);
    emit_link_status(app, state);
}

/// Called by device revocation/removal: deletes the pin and drops sessions. The caller owns the
/// device record update.
pub fn revoke_peer(app: &AppHandle, state: &AppState, device_id: &str) {
    let _ = state.db.delete_row("link_peers", device_id);
    close_sessions_for_device(app, state, device_id);
    let _ = app.emit("pairing-changed", ());
    emit_link_status(app, state);
}

pub fn forget_peer(app: &AppHandle, state: &AppState, device_id: &str) {
    let _ = state.db.delete_row("link_peers", device_id);
    close_sessions_for_device(app, state, device_id);
    let _ = app.emit("pairing-changed", ());
    emit_link_status(app, state);
}

/// Emergency privacy lock: stop everything and forget transient pairing/approval state.
pub fn emergency_shutdown(app: &AppHandle, state: &AppState) {
    link_stop_server(app, state);
}

/// Sends a one-way `RingRequest` ("start" | "stop") to a connected trusted peer.
pub fn link_ring_device(
    app: &AppHandle,
    state: &AppState,
    session_id: &str,
    action: &str,
) -> AppResult<()> {
    crate::security::ensure_unlocked(state)?;
    let safe_action = match action {
        "start" | "stop" => action,
        _ => {
            return Err(coded(
                "invalid_arguments",
                "Ring action must be 'start' or 'stop'.",
            ))
        }
    };
    let sess = state
        .link
        .sessions
        .lock()
        .get(session_id)
        .cloned()
        .ok_or_else(|| coded("not_found", "Link session is not active."))?;
    sess.tx
        .send(LinkMessage::RingRequest {
            action: safe_action.into(),
        })
        .map_err(|_| coded("link_error", "Unable to send ring request to peer."))?;
    state.audit(
        app,
        "devices",
        "info",
        "You",
        "Ring request sent",
        &format!("Sent ring '{safe_action}' to {}.", sess.device_name),
    );
    Ok(())
}

/// Sends one-way `PanicLock` to every connected peer and immediately locks this desktop app.
pub fn link_panic_lock_all(app: &AppHandle, state: &Arc<AppState>) -> AppResult<u32> {
    let sessions: Vec<_> = state.link.sessions.lock().values().cloned().collect();
    let mut sent = 0u32;
    for sess in sessions {
        if sess
            .tx
            .send(LinkMessage::PanicLock {
                reason: "Panic lock triggered from desktop".into(),
            })
            .is_ok()
        {
            sent += 1;
        }
    }
    crate::security::privacy_lock(app, state);
    state.audit(
        app,
        "security",
        "warning",
        "You",
        "Panic lock broadcast",
        &format!("Sent one-way panic lock to {sent} connected peer(s) and locked this PC."),
    );
    Ok(sent)
}

/// Streams a local file in encrypted 64 KB chunks over an active MIRRORA Link TLS 1.3 session.
pub async fn link_send_file(
    app: AppHandle,
    state: Arc<AppState>,
    session_id: String,
    local_path: String,
) -> AppResult<String> {
    crate::security::ensure_unlocked(&state)?;
    let sess = state
        .link
        .sessions
        .lock()
        .get(&session_id)
        .cloned()
        .ok_or_else(|| coded("not_found", "Link session is not active."))?;
    let path = std::path::PathBuf::from(&local_path);
    let transfer_id = mirrora_core::new_id();
    let (mut sender, offer) = mirrora_net::LinkSendSession::open(
        transfer_id.clone(),
        &path,
        "application/octet-stream",
        64 * 1024,
    )
    .map_err(|e| coded("invalid_arguments", e.to_string()))?;

    let safe_name = sender.safe_name.clone();
    let size = sender.size;
    sess.tx
        .send(offer)
        .map_err(|_| coded("link_error", "Unable to send file offer."))?;
    while let Some(chunk) = sender
        .next_chunk()
        .map_err(|e| coded("io", e.to_string()))?
    {
        if state.privacy.lock().locked {
            let _ = sess.tx.send(LinkMessage::FileCancel {
                id: transfer_id.clone(),
                reason: "Privacy Lock engaged.".into(),
            });
            return Err(coded("locked", "Privacy Lock interrupted file transfer."));
        }
        sess.tx
            .send(chunk)
            .map_err(|_| coded("link_error", "Link connection closed during transfer."))?;
        tokio::task::yield_now().await;
    }
    state.audit(
        &app,
        "files",
        "info",
        "You",
        "Link file sent",
        &format!(
            "Sent {safe_name} ({size} bytes) to {} over TLS 1.3.",
            sess.device_name
        ),
    );
    Ok(transfer_id)
}

#[cfg(test)]
mod security_tests {
    use super::is_local_ip;
    use std::net::IpAddr;

    #[test]
    fn allows_only_local_lan_and_loopback_ips() {
        for allowed in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.4.12",
            "192.168.1.45",
            "169.254.10.2",
            "::1",
            "fe80::1",
            "fd12:3456:789a::1",
            "::ffff:192.168.1.10",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(
                is_local_ip(ip),
                "expected local IP to be allowed: {allowed}"
            );
        }
    }

    #[test]
    fn blocks_public_and_routable_ips() {
        for blocked in [
            "8.8.8.8",
            "1.1.1.1",
            "203.0.113.5",
            "172.32.0.1",
            "198.51.100.7",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            let ip: IpAddr = blocked.parse().unwrap();
            assert!(
                !is_local_ip(ip),
                "expected public IP to be blocked: {blocked}"
            );
        }
    }
}
