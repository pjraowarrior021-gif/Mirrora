//! MIRRORA domain models shared by the desktop backend, protocol adapters and tests.
//!
//! Design rules encoded here:
//! * A device has an explicit trust state and independent, optionally-expiring permissions.
//! * Capabilities are declared per device. A feature that is not declared must not be offered.
//! * Nothing in this crate fabricates device data; absent readings are `None`.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

pub const APP_NAME: &str = "MIRRORA";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LINK_PORT: u16 = 45_823;
pub const DISCOVERY_PORT: u16 = 45_824;
pub const LINK_ALPN: &[u8] = b"mirrora-link/1";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ScreenView,
    RemoteInput,
    FileAccess,
    Clipboard,
    Audio,
    Camera,
    Notifications,
    PersistentSession,
}

impl Permission {
    pub const ALL: [Permission; 8] = [
        Permission::ScreenView,
        Permission::RemoteInput,
        Permission::FileAccess,
        Permission::Clipboard,
        Permission::Audio,
        Permission::Camera,
        Permission::Notifications,
        Permission::PersistentSession,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Permission::ScreenView => "screen_view",
            Permission::RemoteInput => "remote_input",
            Permission::FileAccess => "file_access",
            Permission::Clipboard => "clipboard",
            Permission::Audio => "audio",
            Permission::Camera => "camera",
            Permission::Notifications => "notifications",
            Permission::PersistentSession => "persistent_session",
        }
    }

    pub fn parse(value: &str) -> Option<Permission> {
        Self::ALL.into_iter().find(|p| p.as_str() == value)
    }

    pub fn label(self) -> &'static str {
        match self {
            Permission::ScreenView => "Screen viewing",
            Permission::RemoteInput => "Remote input",
            Permission::FileAccess => "File access",
            Permission::Clipboard => "Clipboard access",
            Permission::Audio => "Audio access",
            Permission::Camera => "Camera access",
            Permission::Notifications => "Notifications",
            Permission::PersistentSession => "Persistent sessions",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Permission::ScreenView => {
                "Capture the device display, take screenshots and thumbnails."
            }
            Permission::RemoteInput => "Send keyboard, mouse, D-pad and remote-control key events.",
            Permission::FileAccess => "Browse device storage and send or receive files.",
            Permission::Clipboard => "Share explicitly selected clipboard text with this device.",
            Permission::Audio => "Forward device audio to this computer.",
            Permission::Camera => "Use the device camera as a stream (MIRRORA Lens).",
            Permission::Notifications => {
                "Read and mirror device notifications (requires companion)."
            }
            Permission::PersistentSession => {
                "Allow this authorized device to reconnect without asking again."
            }
        }
    }

    /// How sensitive the grant is; used by the UI to highlight high-impact permissions.
    pub fn sensitivity(self) -> &'static str {
        match self {
            Permission::RemoteInput
            | Permission::FileAccess
            | Permission::Clipboard
            | Permission::Camera => "high",
            Permission::ScreenView
            | Permission::Audio
            | Permission::Notifications
            | Permission::PersistentSession => "elevated",
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PermissionGrant {
    pub permission: Permission,
    pub granted_at: i64,
    /// Unix epoch milliseconds. `None` means granted until revoked.
    pub expires_at: Option<i64>,
}

impl PermissionGrant {
    pub fn is_active(&self, now: i64) -> bool {
        self.expires_at.map(|exp| exp > now).unwrap_or(true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    AndroidPhone,
    AndroidTablet,
    AndroidTv,
    WindowsPc,
    OtherMirrora,
    Unknown,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::AndroidPhone => "Android phone",
            DeviceKind::AndroidTablet => "Android tablet",
            DeviceKind::AndroidTv => "Android TV / Google TV",
            DeviceKind::WindowsPc => "Windows PC",
            DeviceKind::OtherMirrora => "MIRRORA device",
            DeviceKind::Unknown => "Other device",
        }
    }

    pub fn is_android(self) -> bool {
        matches!(
            self,
            DeviceKind::AndroidPhone | DeviceKind::AndroidTablet | DeviceKind::AndroidTv
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    AdbUsb,
    AdbWifi,
    MirroraLink,
    GoogleCast,
    Dlna,
    Miracast,
    Ethernet,
    WebRtc,
    Unknown,
}

impl Transport {
    pub fn label(self) -> &'static str {
        match self {
            Transport::AdbUsb => "USB · ADB",
            Transport::AdbWifi => "Wi-Fi · ADB",
            Transport::MirroraLink => "MIRRORA Link · TLS 1.3",
            Transport::GoogleCast => "Google Cast",
            Transport::Dlna => "DLNA",
            Transport::Miracast => "Miracast",
            Transport::Ethernet => "Ethernet",
            Transport::WebRtc => "WebRTC",
            Transport::Unknown => "Unknown transport",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceStatus {
    Online,
    Offline,
    Unauthorized,
    Connecting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustState {
    Discovered,
    Trusted,
    Revoked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SupportStatus {
    Supported,
    Partial,
    Experimental,
    Planned,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FeatureCapability {
    pub id: String,
    pub label: String,
    pub status: SupportStatus,
    pub detail: String,
}

impl FeatureCapability {
    pub fn new(id: &str, label: &str, status: SupportStatus, detail: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            status,
            detail: detail.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatteryInfo {
    pub level: Option<u8>,
    pub charging: bool,
    pub status: String,
    pub temperature_c: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScreenInfo {
    pub width: u32,
    pub height: u32,
    pub density_dpi: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl StorageInfo {
    pub fn used_bytes(&self) -> u64 {
        self.total_bytes.saturating_sub(self.available_bytes)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    /// Human-readable name reported by the device or its platform.
    pub name: String,
    /// Optional user-assigned label.
    pub alias: Option<String>,
    pub kind: DeviceKind,
    pub transport: Transport,
    pub serial: Option<String>,
    pub address: Option<String>,
    pub online: bool,
    pub status: DeviceStatus,
    pub trust: TrustState,
    /// Explains why the device is trusted, e.g. "ADB RSA-authorized" or "MIRRORA Link pin".
    pub trust_basis: String,
    pub fingerprint: Option<String>,
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub android_version: Option<String>,
    pub sdk: Option<u32>,
    pub abi: Option<String>,
    pub battery: Option<BatteryInfo>,
    pub screen: Option<ScreenInfo>,
    pub storage: Option<StorageInfo>,
    #[serde(default)]
    pub permissions: Vec<PermissionGrant>,
    #[serde(default)]
    pub clipboard_sync: bool,
    #[serde(default)]
    pub auto_reconnect: bool,
    #[serde(default)]
    pub default_profile_id: Option<String>,
    #[serde(default)]
    pub adb_round_trip_ms: Option<u32>,
    #[serde(default)]
    pub last_seen_at: Option<i64>,
    pub first_seen_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<FeatureCapability>,
}

impl Device {
    pub fn display_name(&self) -> &str {
        self.alias
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.name)
    }

    /// True only when there is an active, non-expired grant for `permission`.
    pub fn has_permission(&self, permission: Permission, now: i64) -> bool {
        self.permissions
            .iter()
            .any(|g| g.permission == permission && g.is_active(now))
    }

    /// True if a permission was granted at some point but is now expired.
    pub fn permission_expired(&self, permission: Permission, now: i64) -> bool {
        self.permissions
            .iter()
            .any(|g| g.permission == permission && !g.is_active(now))
    }

    pub fn grant(&mut self, permission: Permission, expires_at: Option<i64>, now: i64) {
        self.permissions.retain(|g| g.permission != permission);
        self.permissions.push(PermissionGrant {
            permission,
            granted_at: now,
            expires_at,
        });
    }

    pub fn revoke(&mut self, permission: Permission) {
        self.permissions.retain(|g| g.permission != permission);
        if permission == Permission::Clipboard {
            self.clipboard_sync = false;
        }
        if permission == Permission::PersistentSession {
            self.auto_reconnect = false;
        }
    }

    pub fn prune_expired(&mut self, now: i64) -> bool {
        let expired: Vec<Permission> = self
            .permissions
            .iter()
            .filter(|g| !g.is_active(now))
            .map(|g| g.permission)
            .collect();
        if expired.is_empty() {
            return false;
        }
        self.permissions.retain(|g| g.is_active(now));
        for permission in expired {
            if permission == Permission::Clipboard {
                self.clipboard_sync = false;
            }
            if permission == Permission::PersistentSession {
                self.auto_reconnect = false;
            }
        }
        true
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    /// "mirror", "link", or "recording"
    pub kind: String,
    pub transport: String,
    /// "active", "completed", "stopped", "failed"
    pub status: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: String,
    pub ts: i64,
    pub category: String,
    /// "info", "warning", "critical"
    pub severity: String,
    pub actor: String,
    pub action: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub name: String,
    pub purpose: String,
    pub path: Option<String>,
    pub version: Option<String>,
    pub available: bool,
    pub license: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityInfo {
    pub device_id: String,
    pub name: String,
    pub fingerprint: String,
    pub algorithm: String,
    pub storage: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityMatrixRow {
    pub combination: String,
    pub primary: String,
    pub adapter: String,
    pub status: SupportStatus,
    pub note: String,
}

/// Static protocol coverage. Kept beside the domain model so UI/docs/tests stay consistent.
pub fn connection_matrix() -> Vec<CapabilityMatrixRow> {
    vec![
        CapabilityMatrixRow { combination: "PC ↔ Android phone / tablet".into(), primary: "Screen mirroring, input, audio, files".into(), adapter: "ADB + scrcpy 5 (USB / Wi-Fi ADB)".into(), status: SupportStatus::Supported, note: "Requires USB debugging authorization and app-level permissions. Mirror opens in the scrcpy window.".into() },
        CapabilityMatrixRow { combination: "PC ↔ Android TV / Google TV".into(), primary: "ADB remote, media URL launch, mirroring".into(), adapter: "ADB + scrcpy".into(), status: SupportStatus::Partial, note: "Remote/media depend on installed TV apps and vendor Android build.".into() },
        CapabilityMatrixRow { combination: "PC ↔ PC".into(), primary: "Identity pairing, E2E channel, clipboard, discovery".into(), adapter: "MIRRORA Link (TLS 1.3, pinned P-256)".into(), status: SupportStatus::Partial, note: "No remote-desktop screen transport yet; clipboard and pairing are functional between MIRRORA Link peers.".into() },
        CapabilityMatrixRow { combination: "Windows screen → phone / TV".into(), primary: "Desktop streaming receiver".into(), adapter: "WebRTC / Miracast receiver".into(), status: SupportStatus::Planned, note: "Not implemented. No virtual display driver or receiver is bundled.".into() },
        CapabilityMatrixRow { combination: "Phone → TV casting".into(), primary: "Cast / mirror".into(), adapter: "Google Cast / Miracast / DLNA".into(), status: SupportStatus::Planned, note: "mDNS cast services are discovered via ADB but full casting is not implemented; DRM limits apply.".into() },
        CapabilityMatrixRow { combination: "TV → phone".into(), primary: "Media reception".into(), adapter: "Platform casting receiver".into(), status: SupportStatus::Planned, note: "Blocked in part by DRM and OS receiver restrictions; no receiver component ships yet.".into() },
        CapabilityMatrixRow { combination: "PC ↔ TV media sharing".into(), primary: "URL/media handoff".into(), adapter: "ADB intent launch".into(), status: SupportStatus::Partial, note: "http(s) URLs only; target TV needs a handler app. Google Cast / DLNA adapters are not implemented.".into() },
        CapabilityMatrixRow { combination: "Any → MIRRORA companion".into(), primary: "Android companion agent".into(), adapter: "MIRRORA Link (Android Keystore)".into(), status: SupportStatus::Planned, note: "Protocol is specified and tested desktop-to-desktop; Android companion is not shipped in this build.".into() },
        CapabilityMatrixRow { combination: "Phone / TV remote control".into(), primary: "D-pad, media, volume, power keys".into(), adapter: "ADB input keyevent".into(), status: SupportStatus::Partial, note: "Works on ADB-authorized devices; IR blasters and vendor-specific remotes are unsupported.".into() },
        CapabilityMatrixRow { combination: "Automatic reconnection".into(), primary: "Reconnect previously authorized devices".into(), adapter: "ADB connect + MIRRORA Link".into(), status: SupportStatus::Partial, note: "ADB Wi-Fi endpoints must be previously authorized; Link requires persistent-session permission and peer approval when approval mode is on.".into() },
    ]
}

/// Returns the static, honest list of platform-level feature support shown in the UI.
pub fn feature_checklist() -> HashMap<String, SupportStatus> {
    let mut m = HashMap::new();
    for (k, v) in [
        ("mirror.usb", SupportStatus::Supported),
        ("mirror.wireless_adb", SupportStatus::Partial),
        ("mirror.input", SupportStatus::Supported),
        ("mirror.audio", SupportStatus::Partial),
        ("mirror.clipboard_autosync", SupportStatus::Partial),
        ("mirror.screenshot", SupportStatus::Supported),
        ("mirror.recording", SupportStatus::Supported),
        ("mirror.virtual_display", SupportStatus::Experimental),
        ("mirror.gamepad", SupportStatus::Unsupported),
        ("pc_to_phone_stream", SupportStatus::Planned),
        ("phone_to_pc_camera", SupportStatus::Planned),
        ("notification_sync", SupportStatus::Planned),
        ("files_adb", SupportStatus::Supported),
        ("files_directory_transfer", SupportStatus::Planned),
        ("vault_aes_gcm", SupportStatus::Supported),
        ("clipboard_link", SupportStatus::Supported),
        ("clipboard_adb", SupportStatus::Experimental),
        ("tv_adb_remote", SupportStatus::Supported),
        ("tv_cast_discovery", SupportStatus::Partial),
        ("tv_cast_streaming", SupportStatus::Planned),
        ("dlna", SupportStatus::Planned),
        ("miracast", SupportStatus::Planned),
        ("webrtc", SupportStatus::Planned),
        ("automation", SupportStatus::Supported),
        ("developer_console", SupportStatus::Supported),
        ("link_pairing", SupportStatus::Supported),
        ("link_server", SupportStatus::Supported),
        ("nearby_discovery", SupportStatus::Supported),
        ("encrypted_transport", SupportStatus::Supported),
        ("android_companion", SupportStatus::Planned),
        ("signed_release", SupportStatus::Planned),
    ] {
        m.insert(k.to_string(), v);
    }
    m
}

pub fn error_code(err: &str) -> &str {
    err.split("::").next().unwrap_or(err)
}

pub fn coded_error(code: &str, message: &str) -> String {
    format!("{code}::{message}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device() -> Device {
        Device {
            id: "adb:abc".into(),
            name: "Pixel".into(),
            alias: None,
            kind: DeviceKind::AndroidPhone,
            transport: Transport::AdbUsb,
            serial: Some("abc".into()),
            address: None,
            online: true,
            status: DeviceStatus::Online,
            trust: TrustState::Trusted,
            trust_basis: "ADB RSA-authorized".into(),
            fingerprint: None,
            model: Some("Pixel 8".into()),
            manufacturer: Some("Google".into()),
            android_version: Some("15".into()),
            sdk: Some(35),
            abi: Some("arm64-v8a".into()),
            battery: None,
            screen: None,
            storage: None,
            permissions: vec![],
            clipboard_sync: false,
            auto_reconnect: false,
            default_profile_id: None,
            adb_round_trip_ms: Some(12),
            last_seen_at: None,
            first_seen_at: 1,
            updated_at: 1,
            last_error: None,
            capabilities: vec![],
        }
    }

    #[test]
    fn new_device_has_no_permissions() {
        let d = device();
        for p in Permission::ALL {
            assert!(!d.has_permission(p, now_ms()));
        }
    }

    #[test]
    fn temporary_permissions_expire_and_disable_dependent_features() {
        let mut d = device();
        let now = 1_000_000;
        d.grant(Permission::Clipboard, Some(now + 500), now);
        d.grant(Permission::PersistentSession, Some(now + 100), now);
        d.clipboard_sync = true;
        d.auto_reconnect = true;
        assert!(d.has_permission(Permission::Clipboard, now + 200));
        assert!(d.clipboard_sync);
        assert!(d.prune_expired(now + 200));
        assert!(!d.has_permission(Permission::PersistentSession, now + 200));
        assert!(!d.auto_reconnect);
        assert!(d.clipboard_sync); // clipboard still active until 500ms
        d.prune_expired(now + 700);
        assert!(!d.clipboard_sync);
        assert!(d.permissions.is_empty());
    }

    #[test]
    fn revoking_permissions_turns_off_opt_in_features() {
        let mut d = device();
        d.grant(Permission::Clipboard, None, 0);
        d.grant(Permission::PersistentSession, None, 0);
        d.clipboard_sync = true;
        d.auto_reconnect = true;
        d.revoke(Permission::Clipboard);
        assert!(!d.clipboard_sync);
        assert!(d.auto_reconnect);
        d.revoke(Permission::PersistentSession);
        assert!(!d.auto_reconnect);
    }

    #[test]
    fn permission_names_round_trip() {
        for p in Permission::ALL {
            assert_eq!(Permission::parse(p.as_str()), Some(p));
        }
        assert_eq!(Permission::parse("root"), None);
    }
}
