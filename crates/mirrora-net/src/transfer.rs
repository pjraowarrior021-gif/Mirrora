//! Chunked, SHA-256-verified file transfer state machines for MIRRORA Link.
//!
//! All chunks are bounded by `MAX_FILE_CHUNK_BYTES` (128 KB raw, ~171 KB base64) so every JSON
//! frame fits comfortably under `MAX_FRAME_BYTES` (256 KB) and keeps the Link connection
//! responsive for pings, clipboard, and control frames during large transfers.

use crate::{sanitize_transfer_filename, LinkMessage, NetError, MAX_FILE_CHUNK_BYTES};
use base64::Engine as _;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Metadata describing an offered Link file transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedOffer {
    pub id: String,
    pub safe_name: String,
    pub size: u64,
    pub mime: String,
    pub sha256: String,
    pub chunk_size: usize,
}

/// Validates and sanitizes an incoming `file_offer` before creating any temp file.
pub fn validate_offer(
    id: &str,
    name: &str,
    size: u64,
    mime: &str,
    sha256: &str,
    chunk_size: u32,
) -> Result<ValidatedOffer, NetError> {
    if id.trim().is_empty() || id.len() > 128 || id.chars().any(char::is_control) {
        return Err(NetError::InvalidPayload("Invalid transfer id.".into()));
    }
    let safe_name = sanitize_transfer_filename(name)
        .ok_or_else(|| NetError::InvalidPayload("Unsafe or empty filename.".into()))?;
    let fp = sha256.trim().to_ascii_lowercase();
    if fp.len() != 64 || !fp.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(NetError::InvalidPayload(
            "Invalid SHA-256 digest in file offer.".into(),
        ));
    }
    let cs = chunk_size as usize;
    if cs == 0 || cs > MAX_FILE_CHUNK_BYTES {
        return Err(NetError::InvalidPayload(format!(
            "Chunk size {cs} is out of bounds (1..={MAX_FILE_CHUNK_BYTES})."
        )));
    }
    Ok(ValidatedOffer {
        id: id.trim().to_string(),
        safe_name,
        size,
        mime: if mime.trim().is_empty() {
            "application/octet-stream".into()
        } else {
            mime.trim().to_string()
        },
        sha256: fp,
        chunk_size: cs,
    })
}

/// Computes the lowercase hex SHA-256 digest of a file on disk.
pub fn sha256_file(path: &Path) -> Result<String, NetError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Returns a non-colliding destination path inside `dir` (e.g. `photo.jpg` -> `photo (1).jpg`).
pub fn unique_dest_path(dir: &Path, safe_name: &str) -> PathBuf {
    let candidate = dir.join(safe_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match safe_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (safe_name, String::new()),
    };
    for i in 1..10_000u32 {
        let next = dir.join(format!("{stem} ({i}){ext}"));
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", uuid::Uuid::new_v4()))
}

/// Receiving state machine backed by a `.mirrora-part` temporary file.
pub struct LinkReceiveSession {
    pub offer: ValidatedOffer,
    pub dest_dir: PathBuf,
    pub part_path: PathBuf,
    file: File,
    pub received_bytes: u64,
}

impl LinkReceiveSession {
    /// Opens or resumes a receiving `.mirrora-part` file inside `dest_dir`.
    pub fn open(offer: ValidatedOffer, dest_dir: &Path) -> Result<Self, NetError> {
        fs::create_dir_all(dest_dir)?;
        let part_path = dest_dir.join(format!("{}.{}.mirrora-part", offer.safe_name, offer.id));
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&part_path)?;
        let existing_len = file.metadata()?.len();
        let received_bytes = if existing_len <= offer.size {
            existing_len
        } else {
            // Corrupt oversized temp file: reset cleanly.
            file.set_len(0)?;
            0
        };
        file.seek(SeekFrom::Start(received_bytes))?;
        Ok(Self {
            offer,
            dest_dir: dest_dir.to_path_buf(),
            part_path,
            file,
            received_bytes,
        })
    }

    pub fn accept_frame(&self) -> LinkMessage {
        LinkMessage::FileAccept {
            id: self.offer.id.clone(),
            resume_offset: self.received_bytes,
        }
    }

    /// Writes a single base64-encoded chunk at the exact expected offset.
    pub fn write_chunk(&mut self, offset: u64, data_b64: &str) -> Result<u64, NetError> {
        if offset != self.received_bytes {
            return Err(NetError::Protocol(format!(
                "Chunk offset mismatch: expected {}, got {offset}.",
                self.received_bytes
            )));
        }
        let raw = base64::engine::general_purpose::STANDARD
            .decode(data_b64)
            .map_err(|_| NetError::Protocol("Invalid base64 in file_chunk.".into()))?;
        if raw.len() > MAX_FILE_CHUNK_BYTES {
            return Err(NetError::FrameTooLarge(raw.len()));
        }
        let new_total = self
            .received_bytes
            .checked_add(raw.len() as u64)
            .ok_or_else(|| NetError::Protocol("Transfer size overflow.".into()))?;
        if new_total > self.offer.size {
            return Err(NetError::Protocol(
                "Received chunk exceeds declared file size.".into(),
            ));
        }
        self.file.write_all(&raw)?;
        self.file.flush()?;
        self.received_bytes = new_total;
        Ok(self.received_bytes)
    }

    pub fn is_complete(&self) -> bool {
        self.received_bytes == self.offer.size
    }

    /// Verifies the full SHA-256 digest and atomically moves `.mirrora-part` to its final path.
    /// Removes the partial file on checksum failure.
    pub fn finalize(self) -> Result<PathBuf, NetError> {
        if self.received_bytes != self.offer.size {
            return Err(NetError::Protocol(format!(
                "Transfer incomplete ({}/{} bytes).",
                self.received_bytes, self.offer.size
            )));
        }
        drop(self.file);
        let actual = sha256_file(&self.part_path)?;
        if !crate::constant_time_eq(actual.as_bytes(), self.offer.sha256.as_bytes()) {
            let _ = fs::remove_file(&self.part_path);
            return Err(NetError::Protocol(
                "SHA-256 checksum mismatch; partial file deleted.".into(),
            ));
        }
        let dest = unique_dest_path(&self.dest_dir, &self.offer.safe_name);
        fs::rename(&self.part_path, &dest)?;
        Ok(dest)
    }

    /// Cancels the transfer and removes the temporary `.mirrora-part` file.
    pub fn cancel(self) {
        drop(self.file);
        let _ = fs::remove_file(&self.part_path);
    }
}

/// Sending helper reading a local file in bounded chunks.
pub struct LinkSendSession {
    pub id: String,
    pub safe_name: String,
    pub size: u64,
    pub sha256: String,
    pub chunk_size: usize,
    file: File,
    pub offset: u64,
}

impl LinkSendSession {
    pub fn open(
        id: String,
        path: &Path,
        mime: &str,
        chunk_size: usize,
    ) -> Result<(Self, LinkMessage), NetError> {
        let meta = fs::metadata(path)?;
        if !meta.is_file() {
            return Err(NetError::InvalidPayload(
                "Only regular files can be transferred over Link.".into(),
            ));
        }
        let raw_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let safe_name = sanitize_transfer_filename(&raw_name)
            .ok_or_else(|| NetError::InvalidPayload("Filename is invalid.".into()))?;
        let cs = chunk_size.clamp(1, MAX_FILE_CHUNK_BYTES);
        let sha256 = sha256_file(path)?;
        let size = meta.len();
        let file = File::open(path)?;
        let offer = LinkMessage::FileOffer {
            id: id.clone(),
            name: safe_name.clone(),
            size,
            mime: if mime.trim().is_empty() {
                "application/octet-stream".into()
            } else {
                mime.trim().to_string()
            },
            sha256: sha256.clone(),
            chunk_size: cs as u32,
        };
        Ok((
            Self {
                id,
                safe_name,
                size,
                sha256,
                chunk_size: cs,
                file,
                offset: 0,
            },
            offer,
        ))
    }

    pub fn seek_resume(&mut self, resume_offset: u64) -> Result<(), NetError> {
        if resume_offset > self.size {
            return Err(NetError::Protocol(
                "Resume offset exceeds file size.".into(),
            ));
        }
        self.file.seek(SeekFrom::Start(resume_offset))?;
        self.offset = resume_offset;
        Ok(())
    }

    pub fn next_chunk(&mut self) -> Result<Option<LinkMessage>, NetError> {
        if self.offset >= self.size {
            return Ok(None);
        }
        let mut buf = vec![0u8; self.chunk_size];
        let n = self.file.read(&mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        let chunk_offset = self.offset;
        self.offset += n as u64;
        let data_b64 = base64::engine::general_purpose::STANDARD.encode(&buf[..n]);
        Ok(Some(LinkMessage::FileChunk {
            id: self.id.clone(),
            offset: chunk_offset,
            data_b64,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mirrora-link-transfer-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_chunked_transfer_and_resume() {
        let src_dir = temp_dir("src");
        let dst_dir = temp_dir("dst");
        let src_file = src_dir.join("report.bin");
        let data: Vec<u8> = (0..10_000).map(|i| (i % 251) as u8).collect();
        fs::write(&src_file, &data).unwrap();

        let (mut sender, offer_msg) =
            LinkSendSession::open("tr-1".into(), &src_file, "application/octet-stream", 2048)
                .unwrap();
        let LinkMessage::FileOffer {
            id,
            name,
            size,
            mime,
            sha256,
            chunk_size,
        } = offer_msg
        else {
            panic!("expected FileOffer");
        };
        let offer = validate_offer(&id, &name, size, &mime, &sha256, chunk_size).unwrap();
        let mut receiver = LinkReceiveSession::open(offer.clone(), &dst_dir).unwrap();

        // Send first two chunks, then simulate a drop and resume.
        for _ in 0..2 {
            if let Some(LinkMessage::FileChunk {
                offset, data_b64, ..
            }) = sender.next_chunk().unwrap()
            {
                receiver.write_chunk(offset, &data_b64).unwrap();
            }
        }
        let partial_len = receiver.received_bytes;
        assert!(partial_len > 0 && partial_len < size);
        drop(receiver);

        let mut resumed = LinkReceiveSession::open(offer, &dst_dir).unwrap();
        assert_eq!(resumed.received_bytes, partial_len);
        sender.seek_resume(resumed.received_bytes).unwrap();
        while let Some(LinkMessage::FileChunk {
            offset, data_b64, ..
        }) = sender.next_chunk().unwrap()
        {
            resumed.write_chunk(offset, &data_b64).unwrap();
        }
        assert!(resumed.is_complete());
        let final_path = resumed.finalize().unwrap();
        assert_eq!(fs::read(&final_path).unwrap(), data);

        let _ = fs::remove_dir_all(&src_dir);
        let _ = fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn rejects_traversal_oversized_chunk_and_corrupted_checksum() {
        let valid_sha = "a".repeat(64);
        let offer = validate_offer("id-1", "../../etc/passwd", 10, "", &valid_sha, 1024).unwrap();
        assert_eq!(offer.safe_name, "passwd");
        assert!(validate_offer("id-1", "..", 10, "", &valid_sha, 1024).is_err());
        assert!(validate_offer(
            "id-1",
            "ok.txt",
            10,
            "",
            &valid_sha,
            (MAX_FILE_CHUNK_BYTES + 1) as u32
        )
        .is_err());

        let dst_dir = temp_dir("corrupt");
        let mut rx = LinkReceiveSession::open(offer, &dst_dir).unwrap();
        let part_path = rx.part_path.clone();
        let bad_b64 = base64::engine::general_purpose::STANDARD.encode(b"0123456789");
        rx.write_chunk(0, &bad_b64).unwrap();
        assert!(rx.finalize().is_err());
        assert!(
            !part_path.exists(),
            "partial file must be removed on SHA mismatch"
        );
        let _ = fs::remove_dir_all(&dst_dir);
    }

    #[test]
    fn cancel_removes_part_file() {
        let dst_dir = temp_dir("cancel");
        let offer =
            validate_offer("id-2", "note.txt", 100, "text/plain", &"b".repeat(64), 1024).unwrap();
        let rx = LinkReceiveSession::open(offer, &dst_dir).unwrap();
        let part_path = rx.part_path.clone();
        assert!(part_path.exists());
        rx.cancel();
        assert!(!part_path.exists());
        let _ = fs::remove_dir_all(&dst_dir);
    }
}
