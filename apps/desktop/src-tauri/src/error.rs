//! Unified command error type. Errors cross the Tauri IPC boundary as `"code::message"`
//! strings so the frontend can react to specific conditions (for example `conflict::...`).

use serde::{Serialize, Serializer};
use std::fmt;

#[derive(Debug, Clone)]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }

    pub fn coded(raw: String) -> Self {
        match raw.split_once("::") {
            Some((code, msg)) => Self {
                code: code.to_string(),
                message: msg.to_string(),
            },
            None => Self {
                code: "error".to_string(),
                message: raw,
            },
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}::{}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("{}::{}", self.code, self.message))
    }
}

impl From<String> for AppError {
    fn from(value: String) -> Self {
        AppError::coded(value)
    }
}

impl From<&str> for AppError {
    fn from(value: &str) -> Self {
        AppError::coded(value.to_string())
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::new("database", format!("Local database error: {e}"))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::new("serialization", format!("Serialization error: {e}"))
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::new("io", format!("File system error: {e}"))
    }
}

pub type AppResult<T> = Result<T, AppError>;

pub fn coded(code: &str, message: impl Into<String>) -> AppError {
    AppError::new(code, message)
}

pub fn from_adb(e: mirrora_adb::AdbError) -> AppError {
    use mirrora_adb::AdbError;
    match e {
        AdbError::ToolNotFound(t) => AppError::new("tool_missing", format!("Required tool `{t}` was not found. Install Android platform-tools and scrcpy, or set the matching MIRRORA_* environment variable.")),
        AdbError::Timeout(s) => AppError::new("timeout", format!("The operation timed out after {s} seconds.")),
        AdbError::CommandFailed(m) => AppError::new("adb_error", m),
        AdbError::DeviceUnavailable(m) => AppError::new("device_unavailable", m),
        AdbError::DeviceError(m) => AppError::new("device_error", m),
        AdbError::InvalidArgument(m) => AppError::new("invalid_arguments", m),
        AdbError::Io(m) => AppError::new("adb_io", m.to_string()),
    }
}

pub fn from_transfer(e: mirrora_transfer::TransferError) -> AppError {
    use mirrora_transfer::TransferError;
    match e {
        TransferError::DestinationExists(m) => AppError::new("conflict", m),
        TransferError::InvalidSpec(m) => AppError::new("invalid_arguments", m),
        TransferError::AlreadyActive => {
            AppError::new("already_active", "This transfer is already active.")
        }
        TransferError::Device(m) => AppError::new("device_error", m),
        TransferError::Protocol(m) => AppError::new("transfer_failed", m),
        TransferError::Io(m) => AppError::new("io", m),
    }
}

pub fn from_net(e: mirrora_net::NetError) -> AppError {
    AppError::new("link_error", e.to_string())
}
