//! ADB + scrcpy adapters. Commands are always passed as argument vectors, never through a
//! host shell. Device-side shell fragments only contain validated arguments or shell-quoted paths.

pub mod adb;
pub mod parse;
pub mod scrcpy;

pub use adb::{AdbClient, ShellOutput};
pub use scrcpy::{build_scrcpy_args, built_in_profiles, ScrcpyOptions, ScrcpyProfile};

use mirrora_core::{BatteryInfo, DeviceKind, ScreenInfo, StorageInfo, SupportStatus, ToolInfo};
use serde::{Deserialize, Serialize};
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdbError {
    #[error("Required tool `{0}` was not found. Install it or set the matching MIRRORA_* environment variable.")]
    ToolNotFound(String),
    #[error("The operation timed out after {0} seconds.")]
    Timeout(u64),
    #[error("ADB command failed: {0}")]
    CommandFailed(String),
    #[error("Device is not available or not authorized: {0}")]
    DeviceUnavailable(String),
    #[error("Device reported an error: {0}")]
    DeviceError(String),
    #[error("Invalid argument: {0}")]
    InvalidArgument(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, AdbError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdbEntry {
    pub serial: String,
    /// Raw state reported by ADB: device, unauthorized, offline, authorizing, recovery, ...
    pub state: String,
    pub model: Option<String>,
    pub product: Option<String>,
    pub device: Option<String>,
    pub transport_id: Option<String>,
}

impl AdbEntry {
    pub fn is_online(&self) -> bool {
        self.state == "device"
    }
    pub fn is_unauthorized(&self) -> bool {
        self.state == "unauthorized" || self.state == "authorizing"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MdnsService {
    pub service_name: String,
    pub service_type: String,
    pub address: String,
    pub connectable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AdbDeviceSnapshot {
    pub serial: String,
    pub name: String,
    pub model: Option<String>,
    pub manufacturer: Option<String>,
    pub android_version: Option<String>,
    pub sdk: Option<u32>,
    pub abi: Option<String>,
    pub kind: DeviceKind,
    pub battery: Option<BatteryInfo>,
    pub screen: Option<ScreenInfo>,
    pub storage: Option<StorageInfo>,
    pub adb_round_trip_ms: Option<u32>,
    pub props: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified_epoch_s: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStat {
    pub is_dir: bool,
    pub is_file: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub package: String,
    pub apk_path: Option<String>,
    pub is_system: bool,
}

/// Resolve an executable from an explicit env override or the host PATH without invoking a shell.
pub fn resolve_tool(name: &str, env_var: &str) -> Option<PathBuf> {
    if let Ok(custom) = std::env::var(env_var) {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    find_on_path(name)
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let candidate = PathBuf::from(name);
    if candidate.components().count() > 1 || candidate.is_absolute() {
        return candidate.is_file().then_some(candidate);
    }
    let path_var = std::env::var_os("PATH")?;
    let mut extensions: Vec<String> = Vec::new();
    if cfg!(windows) {
        if let Ok(pathext) = std::env::var("PATHEXT") {
            extensions = pathext
                .split(';')
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_lowercase())
                .collect();
        }
        if extensions.is_empty() {
            extensions = vec![".exe".into(), ".cmd".into(), ".bat".into()];
        }
        if let Some(p) = direct_path_name(&candidate) {
            let c = candidate.with_file_name(p);
            if c.is_file() {
                return Some(c);
            }
        }
    }
    for dir in std::env::split_paths(&path_var) {
        let direct = dir.join(&candidate);
        if direct.is_file() {
            return Some(direct);
        }
        if cfg!(windows) {
            let stem = candidate.to_string_lossy();
            for ext in &extensions {
                let c = dir.join(format!("{stem}{ext}"));
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    None
}

fn direct_path_name(p: &Path) -> Option<std::ffi::OsString> {
    p.file_name().map(|n| n.to_os_string())
}

pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(program);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        cmd
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

/// Probe a local tool for the About/Tooling screens. Never fabricates availability.
pub fn probe_tool(
    name: &str,
    env_var: &str,
    version_args: &[&str],
    purpose: &str,
    license: &str,
    note: &str,
) -> ToolInfo {
    let path = resolve_tool(name, env_var);
    let Some(path) = path else {
        return ToolInfo {
            name: name.into(),
            purpose: purpose.into(),
            path: None,
            version: None,
            available: false,
            license: license.into(),
            note: note.into(),
        };
    };
    let output = hidden_command(&path).args(version_args).output().ok();
    let version = output.and_then(|o| {
        let text = if o.stdout.is_empty() {
            String::from_utf8_lossy(&o.stderr).to_string()
        } else {
            String::from_utf8_lossy(&o.stdout).to_string()
        };
        text.lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().chars().take(140).collect::<String>())
    });
    ToolInfo {
        name: name.into(),
        purpose: purpose.into(),
        path: Some(path.to_string_lossy().to_string()),
        version,
        available: true,
        license: license.into(),
        note: note.into(),
    }
}

/// Best-effort primary IPv4 LAN addresses (no packets are sent by UDP `connect`).
pub fn local_ipv4_addresses() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();
    for target in ["192.0.2.1:80", "10.255.255.255:80", "172.16.0.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    let ip = addr.ip().to_string();
                    if !ip.starts_with("127.") && !ips.contains(&ip) {
                        ips.push(ip);
                    }
                }
            }
        }
    }
    if ips.is_empty() {
        ips.push("127.0.0.1".into());
    }
    ips
}

pub fn tool_report() -> Vec<ToolInfo> {
    let mut tools = vec![
        probe_tool("adb", "MIRRORA_ADB", &["version"], "Android Debug Bridge: discovery, authorized device communication and file transport", "Apache-2.0", "Part of Android SDK Platform Tools. MIRRORA never bundles or modifies adb."),
        probe_tool("scrcpy", "MIRRORA_SCRCPY", &["--version"], "Android screen mirroring, input, audio and recording engine", "Apache-2.0", "MIRRORA launches scrcpy with validated arguments; it does not reimplement or rebrand scrcpy."),
        probe_tool("ffmpeg", "MIRRORA_FFMPEG", &["-version"], "Optional media tooling; not required for core mirroring", "LGPL/GPL (build dependent)", "Detected for diagnostics and future media adapters only."),
    ];
    tools.shrink_to_fit();
    tools
}

/// Static honest status of optional capabilities surfaced by the adapter layer.
pub fn adapter_status() -> Vec<(String, SupportStatus, String)> {
    vec![
        ("adb".into(), SupportStatus::Supported, "Device discovery, diagnostics, apps, remote keys, resumable file streams.".into()),
        ("scrcpy".into(), SupportStatus::Supported, "Screen mirroring window, input, audio forwarding, screenshots, recording.".into()),
        ("mirrora_link".into(), SupportStatus::Supported, "TLS 1.3 mutual-auth pairing, encrypted session channel, clipboard text, discovery beacon.".into()),
        ("google_cast".into(), SupportStatus::Partial, "mDNS service discovery via adb only. Cast streaming/control is not implemented.".into()),
        ("dlna".into(), SupportStatus::Planned, "No UPnP/DLNA control point or renderer is implemented.".into()),
        ("miracast".into(), SupportStatus::Planned, "No Wi-Fi Direct / Miracast sink or source is implemented.".into()),
        ("webrtc".into(), SupportStatus::Planned, "Signalling and media transport are not implemented.".into()),
    ]
}
