//! MIRRORA Link — device identity, mutual TLS 1.3 transport with certificate pinning,
//! short-lived pairing payloads, an authenticated JSON frame protocol and untrusted LAN discovery.
//!
//! Security model summary:
//! * Each installation owns a unique ECDSA P-256 identity certificate (rcgen/ring). The private key
//!   is persisted by the desktop backend in the OS credential store, never in SQLite.
//! * Trust is pinned to the SHA-256 fingerprint of the peer's certificate. Being on the same
//!   Wi-Fi/LAN never grants trust.
//! * During an active pairing window the server accepts an unknown client certificate at the TLS
//!   layer, but the first application frame must be a valid `pair_request` containing the
//!   short-lived code (and QR token when present). Without it the connection is closed. After
//!   pairing, both sides pin each other's certificate fingerprint.
//! * Post-pairing sessions require the client certificate fingerprint to be in the server's
//!   trusted set, and the client requires the exact pinned server fingerprint.
//! * All traffic is TLS 1.3 with AEAD ciphers negotiated by rustls/ring. No custom cryptography.

pub mod discovery;
pub mod tls;
pub mod transfer;

pub use discovery::{
    discover, spawn_responder, DiscoveredPeer, DiscoveryBeacon, DiscoveryResponder, DISCOVERY_MAGIC,
};
pub use tls::{accept_tls, client_config, connect_tls, server_config, VerifyMode};
pub use transfer::{LinkReceiveSession, LinkSendSession, ValidatedOffer};

use base64::Engine as _;
use mirrora_core::LINK_ALPN;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use url::Url;

pub const LINK_PROTOCOL_VERSION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 256 * 1024;
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;
/// Maximum raw bytes per `file_chunk` (base64 expands by ~4/3 to ~171 KB, fitting well under `MAX_FRAME_BYTES`).
pub const MAX_FILE_CHUNK_BYTES: usize = 128 * 1024;
pub const MAX_NOTIFICATION_TEXT_BYTES: usize = 4096;
pub const MAX_REMOTE_TEXT_BYTES: usize = 2048;

pub const CAP_CLIPBOARD: &str = "clipboard";
pub const CAP_FILE_TRANSFER: &str = "file_transfer";
pub const CAP_NOTIFICATIONS: &str = "notifications";
pub const CAP_REMOTE_CONTROL: &str = "remote_control";
pub const CAP_DEVICE_STATUS: &str = "device_status";
pub const CAP_WORKFLOW_TRIGGER: &str = "workflow_trigger";
pub const CAP_INCOMING_PAIR: &str = "incoming_pair";

pub const DESKTOP_CAPABILITIES: &[&str] = &[
    CAP_CLIPBOARD,
    CAP_FILE_TRANSFER,
    CAP_NOTIFICATIONS,
    CAP_REMOTE_CONTROL,
    CAP_DEVICE_STATUS,
    CAP_WORKFLOW_TRIGGER,
    CAP_INCOMING_PAIR,
];

pub const ANDROID_CAPABILITIES: &[&str] = &[
    CAP_CLIPBOARD,
    CAP_FILE_TRANSFER,
    CAP_NOTIFICATIONS,
    CAP_REMOTE_CONTROL,
    CAP_DEVICE_STATUS,
    CAP_WORKFLOW_TRIGGER,
    CAP_INCOMING_PAIR,
];

pub const ALLOWED_REMOTE_KEYS: &[&str] = &[
    "play_pause",
    "next",
    "prev",
    "vol_up",
    "vol_down",
    "mute",
    "slide_next",
    "slide_prev",
    "slide_start",
    "slide_end",
    "enter",
    "escape",
    "backspace",
    "tab",
    "space",
    "up",
    "down",
    "left",
    "right",
];

/// Returns the capabilities assumed for a legacy v1 peer that omits the `capabilities` field.
pub fn effective_capabilities(raw: &[String]) -> Vec<String> {
    if raw.is_empty() {
        vec![CAP_CLIPBOARD.to_string()]
    } else {
        raw.to_vec()
    }
}

/// Computes the sorted intersection of capabilities supported by both peers.
pub fn negotiate_capabilities(local: &[&str], remote: &[String]) -> Vec<String> {
    let effective = effective_capabilities(remote);
    let mut out: Vec<String> = local
        .iter()
        .filter(|cap| effective.iter().any(|r| r == *cap))
        .map(|cap| (*cap).to_string())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Sanitizes an incoming transfer filename to prevent path traversal, control-character injection,
/// and Windows reserved device names. Returns `None` if the result would be empty or unsafe.
pub fn sanitize_transfer_filename(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty() || base == "." || base == ".." {
        return None;
    }
    let cleaned: String = base
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let safe = if reserved {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    };
    let capped: String = safe.chars().take(180).collect();
    if capped.is_empty() {
        None
    } else {
        Some(capped)
    }
}

#[derive(Debug, Error)]
pub enum NetError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TLS error: {0}")]
    Tls(#[from] rustls::Error),
    #[error("Identity generation failed: {0}")]
    Identity(String),
    #[error("Invalid pairing payload: {0}")]
    InvalidPayload(String),
    #[error("Protocol error: {0}")]
    Protocol(String),
    #[error("Frame too large ({0} bytes; limit {MAX_FRAME_BYTES})")]
    FrameTooLarge(usize),
    #[error("Connection timed out.")]
    Timeout,
    #[error("Peer closed the connection.")]
    Closed,
    #[error("Invalid endpoint: {0}")]
    InvalidEndpoint(String),
}

/// A device's long-lived cryptographic identity. `key_der` is PKCS#8 DER for an ECDSA P-256 key.
#[derive(Clone)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub name: String,
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
}

impl std::fmt::Debug for DeviceIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print private key material.
        f.debug_struct("DeviceIdentity")
            .field("device_id", &self.device_id)
            .field("name", &self.name)
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

impl DeviceIdentity {
    pub fn generate(device_id: &str, name: &str) -> Result<Self, NetError> {
        let ck = rcgen::generate_simple_self_signed(vec!["mirrora-link".to_string()])
            .map_err(|e| NetError::Identity(e.to_string()))?;
        let cert_der = ck.cert.der().to_vec();
        let key_der = ck.key_pair.serialize_der();
        let fingerprint = fingerprint_hex(&cert_der);
        Ok(Self {
            device_id: device_id.to_string(),
            name: name.to_string(),
            cert_der,
            key_der,
            fingerprint,
        })
    }

    pub fn from_parts(
        device_id: &str,
        name: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, NetError> {
        if cert_der.is_empty() || key_der.is_empty() {
            return Err(NetError::Identity(
                "Certificate or private key is empty.".into(),
            ));
        }
        let fingerprint = fingerprint_hex(&cert_der);
        Ok(Self {
            device_id: device_id.to_string(),
            name: name.to_string(),
            cert_der,
            key_der,
            fingerprint,
        })
    }

    pub fn fingerprint_bytes(&self) -> [u8; 32] {
        Sha256::digest(&self.cert_der).into()
    }
}

/// Lower-case hex SHA-256 fingerprint of a DER certificate (64 hex chars).
pub fn fingerprint_hex(cert_der: &[u8]) -> String {
    hex::encode(Sha256::digest(cert_der))
}

/// Presentation format: uppercase hex in colon-separated groups of four characters.
pub fn format_fingerprint(hex_fp: &str) -> String {
    let upper = hex_fp.to_ascii_uppercase();
    let chars: Vec<char> = upper.chars().collect();
    let mut groups = Vec::new();
    for chunk in chars.chunks(4) {
        groups.push(chunk.iter().collect::<String>());
    }
    groups.join(":")
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LinkMessage {
    Hello {
        device_id: String,
        name: String,
        platform: String,
        fingerprint: String,
        protocol: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        capabilities: Vec<String>,
    },
    PairRequest {
        code: String,
        token: Option<String>,
        device_id: String,
        name: String,
        platform: String,
        /// Set when the joining device scanned a QR payload: the TLS server certificate must match.
        expected_server_fingerprint: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        capabilities: Vec<String>,
    },
    PairResponse {
        ok: bool,
        error: Option<String>,
        device_id: Option<String>,
        name: Option<String>,
        platform: Option<String>,
        fingerprint: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        capabilities: Vec<String>,
    },
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    Clipboard {
        text: String,
        mime: String,
    },
    ClipboardAck {
        ok: bool,
        error: Option<String>,
    },
    // --- M3: Chunked file transfer over Link ---
    FileOffer {
        id: String,
        name: String,
        size: u64,
        mime: String,
        sha256: String,
        chunk_size: u32,
    },
    FileAccept {
        id: String,
        resume_offset: u64,
    },
    FileReject {
        id: String,
        reason: String,
    },
    FileChunk {
        id: String,
        offset: u64,
        data_b64: String,
    },
    FileAck {
        id: String,
        next_offset: u64,
    },
    FilePause {
        id: String,
    },
    FileCancel {
        id: String,
        reason: String,
    },
    FileComplete {
        id: String,
        sha256: String,
        ok: bool,
        error: Option<String>,
    },
    // --- M5: Phone notifications on PC ---
    Notification {
        id: String,
        package_name: String,
        app_name: String,
        title: String,
        text: String,
        timestamp: i64,
        #[serde(default)]
        redacted: bool,
    },
    NotificationDismiss {
        id: String,
    },
    NotificationClearAll {},
    // --- M6: Remote control (fixed allow list, no shell) ---
    RemotePointer {
        dx: i32,
        dy: i32,
        button: String,
        action: String,
    },
    RemoteKey {
        action: String,
    },
    RemoteText {
        text: String,
    },
    RemoteWorkflow {
        workflow_id: String,
    },
    RemoteAck {
        ok: bool,
        error: Option<String>,
    },
    // --- M7: Device status, ring, one-way panic lock ---
    DeviceStatus {
        battery_pct: Option<u8>,
        charging: Option<bool>,
        platform: String,
        app_version: String,
    },
    RingRequest {
        action: String,
    },
    PanicLock {
        reason: String,
    },
    Disconnect {
        reason: String,
    },
    Error {
        code: String,
        message: String,
    },
}

impl LinkMessage {
    pub fn hello(identity: &DeviceIdentity, platform: &str) -> Self {
        LinkMessage::Hello {
            device_id: identity.device_id.clone(),
            name: identity.name.clone(),
            platform: platform.to_string(),
            fingerprint: identity.fingerprint.clone(),
            protocol: LINK_PROTOCOL_VERSION,
            capabilities: DESKTOP_CAPABILITIES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    message: &LinkMessage,
) -> Result<(), NetError> {
    let payload = serde_json::to_vec(message).map_err(|e| NetError::Protocol(e.to_string()))?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(payload.len()));
    }
    writer
        .write_all(&(payload.len() as u32).to_be_bytes())
        .await?;
    writer.write_all(&payload).await?;
    writer.flush().await?;
    Ok(())
}

pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Result<LinkMessage, NetError> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(NetError::Closed),
        Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => return Err(NetError::Closed),
        Err(e) => return Err(NetError::Io(e)),
    }
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(len));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await?;
    serde_json::from_slice(&buf).map_err(|e| NetError::Protocol(format!("Malformed frame: {e}")))
}

/// Contents of the MIRRORA pairing QR code. The token is a 256-bit one-time secret; `code` is a
/// six-digit code for manual entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PairingPayload {
    pub v: u32,
    pub host: String,
    pub port: u16,
    pub code: String,
    /// Base64url (no padding) 32-byte one-time token. Present in QR payloads.
    pub token: Option<String>,
    /// Server certificate fingerprint (hex) for QR pinning.
    pub fp: String,
    pub device_id: String,
    pub name: String,
}

impl PairingPayload {
    pub fn to_uri(&self) -> Result<String, NetError> {
        let mut url =
            Url::parse("mirrora://pair").map_err(|e| NetError::InvalidPayload(e.to_string()))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("v", &self.v.to_string());
            qp.append_pair("host", &self.host);
            qp.append_pair("port", &self.port.to_string());
            qp.append_pair("code", &self.code);
            if let Some(token) = &self.token {
                qp.append_pair("token", token);
            }
            qp.append_pair("fp", &self.fp);
            qp.append_pair("device_id", &self.device_id);
            qp.append_pair("name", &self.name);
        }
        Ok(url.to_string())
    }

    pub fn from_uri(uri: &str) -> Result<Self, NetError> {
        if uri.len() > 4096 {
            return Err(NetError::InvalidPayload("Pairing URI is too long.".into()));
        }
        let url = Url::parse(uri.trim())
            .map_err(|_| NetError::InvalidPayload("Not a valid MIRRORA pairing URI.".into()))?;
        if url.scheme() != "mirrora" || url.host_str() != Some("pair") {
            return Err(NetError::InvalidPayload(
                "Expected a mirrora://pair URI.".into(),
            ));
        }
        let get = |key: &str| {
            url.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.to_string())
        };
        let v: u32 = get("v")
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| NetError::InvalidPayload("Missing version.".into()))?;
        if v != 1 {
            return Err(NetError::InvalidPayload(
                "Unsupported pairing payload version.".into(),
            ));
        }
        let host = get("host")
            .filter(|h| !h.is_empty())
            .ok_or_else(|| NetError::InvalidPayload("Missing host.".into()))?;
        let port: u16 = get("port")
            .and_then(|s| s.parse().ok())
            .filter(|p| *p > 0)
            .ok_or_else(|| NetError::InvalidPayload("Invalid port.".into()))?;
        let code = get("code")
            .filter(|c| c.len() == 6 && c.chars().all(|ch| ch.is_ascii_digit()))
            .ok_or_else(|| NetError::InvalidPayload("Pairing code must be six digits.".into()))?;
        let fp = get("fp")
            .filter(|f| f.len() == 64 && f.chars().all(|ch| ch.is_ascii_hexdigit()))
            .ok_or_else(|| {
                NetError::InvalidPayload("Missing or invalid certificate fingerprint.".into())
            })?;
        let device_id = get("device_id")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| NetError::InvalidPayload("Missing device id.".into()))?;
        let name = get("name").unwrap_or_else(|| "MIRRORA device".into());
        let token = get("token").map(|t| t.to_string());
        Ok(Self {
            v,
            host,
            port,
            code,
            token,
            fp: fp.to_ascii_lowercase(),
            device_id,
            name,
        })
    }
}

pub fn random_pairing_code() -> String {
    use rand::Rng;
    format!("{:06}", rand::rngs::OsRng.gen_range(0..1_000_000u32))
}

pub fn random_pairing_token() -> String {
    let mut bytes = [0u8; 32];
    use rand::RngCore;
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn generate_device_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Constant-time byte comparison for secrets (pairing code/token). Length is allowed to leak.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Read the peer certificate fingerprint from an established TLS stream.
pub fn peer_fingerprint(
    stream: &tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
) -> Option<String> {
    let (_, conn) = stream.get_ref();
    conn.peer_certificates()
        .and_then(|certs| certs.first())
        .map(|c| fingerprint_hex(c.as_ref()))
}

#[allow(deprecated)] // ring is pinned to avoid C/NASM build requirements on Windows GNU.
pub fn ensure_ring_provider() {
    // Idempotent: installing twice is harmless; explicit provider usage also makes this optional.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

pub fn alpn() -> Vec<Vec<u8>> {
    vec![LINK_ALPN.to_vec()]
}

/// Frame read/write timeout wrapper for protocol steps.
pub async fn with_timeout<F, T>(duration: Duration, fut: F) -> Result<T, NetError>
where
    F: std::future::Future<Output = Result<T, NetError>>,
{
    match tokio::time::timeout(duration, fut).await {
        Ok(r) => r,
        Err(_) => Err(NetError::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_uri_round_trips() {
        let payload = PairingPayload {
            v: 1,
            host: "192.168.1.42".into(),
            port: 45823,
            code: "042917".into(),
            token: Some("abcDEF_-123".into()),
            fp: "ab".repeat(32),
            device_id: "dev-1".into(),
            name: "PJ's Laptop".into(),
        };
        let uri = payload.to_uri().unwrap();
        assert!(uri.starts_with("mirrora://pair?"));
        let parsed = PairingPayload::from_uri(&uri).unwrap();
        assert_eq!(parsed, payload);
    }

    #[test]
    fn pairing_uri_rejects_wrong_scheme_and_bad_fields() {
        assert!(PairingPayload::from_uri("https://example.com/pair").is_err());
        assert!(PairingPayload::from_uri("mirrora://notpair?code=123456").is_err());
        let base = "mirrora://pair?v=1&host=1.2.3.4&port=45823";
        assert!(
            PairingPayload::from_uri(&format!("{base}&code=12345&fp={}", "a".repeat(64))).is_err()
        );
        assert!(PairingPayload::from_uri(&format!("{base}&code=123456&fp=short")).is_err());
        assert!(
            PairingPayload::from_uri(&format!("{base}&code=123456&fp={}", "a".repeat(64))).is_err(),
            "missing device_id"
        );
        assert!(PairingPayload::from_uri(&format!(
            "mirrora://pair?v=2&host=1.2.3.4&port=45823&code=123456&fp={}&device_id=x",
            "a".repeat(64)
        ))
        .is_err());
    }

    #[test]
    fn fingerprint_formatting_and_identities_are_unique() {
        let a = DeviceIdentity::generate("a", "A").unwrap();
        let b = DeviceIdentity::generate("b", "B").unwrap();
        assert_eq!(a.fingerprint.len(), 64);
        assert_ne!(a.fingerprint, b.fingerprint);
        let formatted = format_fingerprint(&a.fingerprint);
        assert_eq!(formatted.len(), 79);
        assert!(formatted.contains(':'));
        let restored =
            DeviceIdentity::from_parts("a", "A", a.cert_der.clone(), a.key_der.clone()).unwrap();
        assert_eq!(restored.fingerprint, a.fingerprint);
        assert!(!format!("{a:?}").contains("key_der"));
    }

    #[test]
    fn timing_safe_comparison() {
        assert!(constant_time_eq(b"123456", b"123456"));
        assert!(!constant_time_eq(b"123456", b"123457"));
        assert!(!constant_time_eq(b"123", b"1234"));
    }

    #[test]
    fn shared_protocol_vectors_and_filename_sanitization() {
        let raw = include_str!("../tests/protocol_vectors.json");
        let root: serde_json::Value = serde_json::from_str(raw).unwrap();
        let vectors = root["vectors"].as_array().unwrap();
        for v in vectors {
            let name = v["name"].as_str().unwrap();
            let json = v["json"].as_str().unwrap();
            let msg: LinkMessage =
                serde_json::from_str(json).unwrap_or_else(|e| panic!("{name}: {e}"));
            if let Some(expected_caps) = v.get("expected_capabilities").and_then(|c| c.as_array()) {
                let expected: Vec<String> = expected_caps
                    .iter()
                    .map(|s| s.as_str().unwrap().to_string())
                    .collect();
                match msg {
                    LinkMessage::Hello {
                        ref capabilities, ..
                    } => {
                        assert_eq!(effective_capabilities(capabilities), expected, "{name}");
                    }
                    other => panic!("{name}: expected Hello, got {other:?}"),
                }
            }
            // Ensure re-serialization stays under frame cap
            let encoded = serde_json::to_vec(&msg).unwrap();
            assert!(encoded.len() <= MAX_FRAME_BYTES, "{name}");
        }

        let cases = root["filename_sanitization"].as_array().unwrap();
        for case in cases {
            let input = case["input"].as_str().unwrap();
            let expected = case["expected"].as_str();
            assert_eq!(
                sanitize_transfer_filename(input).as_deref(),
                expected,
                "filename case: {input}"
            );
        }
    }

    #[test]
    fn capability_negotiation_handles_legacy_peers() {
        let legacy: Vec<String> = vec![];
        assert_eq!(
            negotiate_capabilities(DESKTOP_CAPABILITIES, &legacy),
            vec!["clipboard".to_string()]
        );

        let peer = vec![
            "clipboard".to_string(),
            "file_transfer".to_string(),
            "future_unknown".to_string(),
        ];
        assert_eq!(
            negotiate_capabilities(DESKTOP_CAPABILITIES, &peer),
            vec!["clipboard".to_string(), "file_transfer".to_string()]
        );
    }
}
