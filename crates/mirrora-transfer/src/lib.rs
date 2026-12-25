//! Verified resumable file transfers, ADB streaming helpers, and the encrypted local vault.

pub mod engine;
pub mod vault;

pub use engine::{
    hash_file, TransferDirection, TransferEngine, TransferEvent, TransferRecord, TransferSpec,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TransferError {
    #[error("Invalid transfer request: {0}")]
    InvalidSpec(String),
    #[error("Transfer is already active.")]
    AlreadyActive,
    #[error("{0}")]
    DestinationExists(String),
    #[error("Device error: {0}")]
    Device(String),
    #[error("Transfer protocol error: {0}")]
    Protocol(String),
    #[error("File system error: {0}")]
    Io(String),
}

impl From<std::io::Error> for TransferError {
    fn from(e: std::io::Error) -> Self {
        TransferError::Io(e.to_string())
    }
}
