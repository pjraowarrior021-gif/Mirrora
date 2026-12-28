//! Resumable, verified file transfer engine.
//!
//! Transfers use the ADB transport directly with binary-safe byte streams instead of
//! `adb push/pull`, which lets MIRRORA report real byte progress and continue a paused or
//! interrupted transfer from a `.mirrora-part` file.
//!
//! Safety properties:
//! * Nothing is written to the final destination until the complete payload has arrived.
//! * An existing destination is never replaced unless `overwrite == true` (which the UI only
//!   sets after a conflict explanation and explicit confirmation).
//! * After completion, SHA-256 is computed on the source and destination. If the device lacks
//!   `sha256sum`, the result is marked `verified: None` rather than claiming verification.
//! * Uploads append to a remote `.mirrora-part` file; on pause we re-read the real remote part
//!   size, so bytes still buffered in the pipe are never mistaken for durable progress.

use crate::TransferError;
use mirrora_adb::parse::shell_quote;
use mirrora_adb::AdbClient;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::{mpsc::UnboundedSender, Notify};

const CHUNK: usize = 256 * 1024;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(140);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Upload,
    Download,
}

impl TransferDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            TransferDirection::Upload => "upload",
            TransferDirection::Download => "download",
        }
    }
}

/// UI-facing transfer queue record (also persisted by the backend).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRecord {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub serial: String,
    pub direction: TransferDirection,
    pub local_path: String,
    pub remote_path: String,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    /// queued | active | paused | completed | failed | cancelled | duplicate
    pub status: String,
    pub sha256_local: Option<String>,
    pub sha256_remote: Option<String>,
    /// `None` = not verified / unavailable, `Some(true)` = hashes match, `Some(false)` = mismatch.
    pub verified: Option<bool>,
    pub error: Option<String>,
    pub speed_bps: Option<u64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct TransferSpec {
    pub id: String,
    pub serial: String,
    pub direction: TransferDirection,
    pub local_path: PathBuf,
    pub remote_path: String,
    pub overwrite: bool,
}

#[derive(Debug, Clone)]
pub enum TransferEvent {
    Started {
        id: String,
        total_bytes: u64,
        resumed_from: u64,
    },
    Progress {
        id: String,
        transferred_bytes: u64,
        total_bytes: u64,
        speed_bps: u64,
    },
    Paused {
        id: String,
        transferred_bytes: u64,
        total_bytes: u64,
    },
    Completed {
        id: String,
        total_bytes: u64,
        local_sha256: Option<String>,
        remote_sha256: Option<String>,
        verified: Option<bool>,
    },
    Failed {
        id: String,
        error: String,
        transferred_bytes: u64,
        total_bytes: u64,
    },
    Cancelled {
        id: String,
        transferred_bytes: u64,
        total_bytes: u64,
    },
}

impl TransferEvent {
    pub fn id(&self) -> &str {
        match self {
            TransferEvent::Started { id, .. }
            | TransferEvent::Progress { id, .. }
            | TransferEvent::Paused { id, .. }
            | TransferEvent::Completed { id, .. }
            | TransferEvent::Failed { id, .. }
            | TransferEvent::Cancelled { id, .. } => id,
        }
    }
}

#[derive(Default)]
struct TransferControl {
    paused: AtomicBool,
    cancelled: AtomicBool,
    transferred: AtomicU64,
    total: AtomicU64,
    notify: Notify,
}

impl TransferControl {
    fn signal(&self) -> Option<Signal> {
        if self.cancelled.load(Ordering::SeqCst) {
            Some(Signal::Cancel)
        } else if self.paused.load(Ordering::SeqCst) {
            Some(Signal::Pause)
        } else {
            None
        }
    }
    fn set_progress(&self, transferred: u64, total: u64) {
        self.transferred.store(transferred, Ordering::SeqCst);
        self.total.store(total, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Signal {
    Pause,
    Cancel,
}

enum Finish {
    Completed {
        total: u64,
        local_sha256: Option<String>,
        remote_sha256: Option<String>,
        verified: Option<bool>,
    },
    Paused {
        transferred: u64,
        total: u64,
    },
    Cancelled {
        transferred: u64,
        total: u64,
    },
}

#[derive(Clone)]
pub struct TransferEngine {
    adb: AdbClient,
    active: Arc<Mutex<HashMap<String, Arc<TransferControl>>>>,
}

impl TransferEngine {
    pub fn new(adb: AdbClient) -> Self {
        Self {
            adb,
            active: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn is_active(&self, id: &str) -> bool {
        self.active.lock().contains_key(id)
    }

    pub fn active_count(&self) -> usize {
        self.active.lock().len()
    }

    /// Queue a new transfer (or resume one). Returns immediately; lifecycle is reported via events.
    pub fn start(
        &self,
        spec: TransferSpec,
        events: UnboundedSender<TransferEvent>,
    ) -> Result<(), TransferError> {
        if spec.id.is_empty() || spec.serial.is_empty() || spec.remote_path.is_empty() {
            return Err(TransferError::InvalidSpec(
                "Transfer request is incomplete.".into(),
            ));
        }
        let control = Arc::new(TransferControl::default());
        {
            let mut active = self.active.lock();
            if active.contains_key(&spec.id) {
                return Err(TransferError::AlreadyActive);
            }
            active.insert(spec.id.clone(), control.clone());
        }
        let engine = self.clone();
        tokio::spawn(async move {
            let id = spec.id.clone();
            let outcome = engine.run_worker(&spec, &control, &events).await;
            let total = control.total.load(Ordering::SeqCst);
            let transferred = control.transferred.load(Ordering::SeqCst);
            let event = match outcome {
                Ok(Finish::Completed {
                    total,
                    local_sha256,
                    remote_sha256,
                    verified,
                }) => {
                    control.set_progress(total, total);
                    TransferEvent::Completed {
                        id: id.clone(),
                        total_bytes: total,
                        local_sha256,
                        remote_sha256,
                        verified,
                    }
                }
                Ok(Finish::Paused { transferred, total }) => TransferEvent::Paused {
                    id: id.clone(),
                    transferred_bytes: transferred,
                    total_bytes: total,
                },
                Ok(Finish::Cancelled { transferred, total }) => TransferEvent::Cancelled {
                    id: id.clone(),
                    transferred_bytes: transferred,
                    total_bytes: total,
                },
                Err(e) => TransferEvent::Failed {
                    id: id.clone(),
                    error: e.to_string(),
                    transferred_bytes: transferred,
                    total_bytes: total,
                },
            };
            let _ = events.send(event);
            engine.active.lock().remove(&id);
        });
        Ok(())
    }

    /// Request a pause. The worker reports the durable paused offset in a `Paused` event.
    pub fn pause(&self, id: &str) -> bool {
        if let Some(c) = self.active.lock().get(id) {
            c.paused.store(true, Ordering::SeqCst);
            c.notify.notify_waiters();
            c.notify.notify_one();
            true
        } else {
            false
        }
    }

    pub fn cancel(&self, id: &str) -> bool {
        if let Some(c) = self.active.lock().get(id) {
            c.cancelled.store(true, Ordering::SeqCst);
            c.notify.notify_waiters();
            c.notify.notify_one();
            true
        } else {
            false
        }
    }

    async fn run_worker(
        &self,
        spec: &TransferSpec,
        ctl: &Arc<TransferControl>,
        events: &UnboundedSender<TransferEvent>,
    ) -> Result<Finish, TransferError> {
        match spec.direction {
            TransferDirection::Upload => self.run_upload(spec, ctl, events).await,
            TransferDirection::Download => self.run_download(spec, ctl, events).await,
        }
    }

    fn adb_command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(self.adb.binary());
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }
        cmd
    }

    async fn run_upload(
        &self,
        spec: &TransferSpec,
        ctl: &Arc<TransferControl>,
        events: &UnboundedSender<TransferEvent>,
    ) -> Result<Finish, TransferError> {
        let meta = tokio::fs::metadata(&spec.local_path)
            .await
            .map_err(|e| TransferError::Io(format!("Local file is not readable: {e}")))?;
        if !meta.is_file() {
            return Err(TransferError::InvalidSpec(
                "Only regular files can be uploaded.".into(),
            ));
        }
        let total = meta.len();
        ctl.set_progress(0, total);
        let remote = normalize_remote(&spec.remote_path)?;
        let (parent, _name) = split_remote(&remote)?;
        let parent_stat = self
            .adb
            .remote_stat(&spec.serial, &parent)
            .await
            .map_err(|e| TransferError::Device(e.to_string()))?;
        if !matches!(parent_stat, Some(s) if s.is_dir) {
            return Err(TransferError::InvalidSpec(format!(
                "Remote destination folder does not exist: {parent}"
            )));
        }
        if !spec.overwrite
            && self
                .adb
                .remote_exists(&spec.serial, &remote)
                .await
                .map_err(|e| TransferError::Device(e.to_string()))?
        {
            return Err(TransferError::DestinationExists(format!(
                "A file already exists on the device at {remote}"
            )));
        }
        let part = format!("{remote}.mirrora-part");
        let mut offset: u64 = match self
            .adb
            .remote_stat(&spec.serial, &part)
            .await
            .map_err(|e| TransferError::Device(e.to_string()))?
        {
            Some(stat) if stat.is_dir => {
                return Err(TransferError::InvalidSpec(
                    "Partial upload path is a directory.".into(),
                ))
            }
            Some(stat) => stat.size,
            None => 0,
        };
        if offset > total {
            return Err(TransferError::Protocol(format!("Partial upload on device ({offset} bytes) is larger than the local file ({total} bytes). Cancel the transfer to discard it.")));
        }
        let resumed_from = offset;
        ctl.set_progress(offset, total);
        let _ = events.send(TransferEvent::Started {
            id: spec.id.clone(),
            total_bytes: total,
            resumed_from,
        });

        if offset < total {
            let script = format!("cat >> {}", shell_quote(&part));
            let mut child = self
                .adb_command(&["-s", &spec.serial, "shell", &script])
                .spawn()
                .map_err(|e| TransferError::Io(format!("Unable to start adb: {e}")))?;
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| TransferError::Protocol("adb stdin pipe unavailable".into()))?;
            let mut file = tokio::fs::File::open(&spec.local_path).await?;
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            let mut buf = vec![0u8; CHUNK];
            let mut emitter = Emitter::new(events, spec.id.clone(), total);
            let mut stop: Option<Signal> = None;

            loop {
                if let Some(sig) = ctl.signal() {
                    stop = Some(sig);
                    break;
                }
                let n = file.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                let write_fut = stdin.write_all(&buf[..n]);
                tokio::pin!(write_fut);
                let sig = loop {
                    tokio::select! {
                        biased;
                        _ = ctl.notify.notified() => {
                            if let Some(sig) = ctl.signal() { break Some(sig); }
                        }
                        r = &mut write_fut => {
                            r.map_err(|e| TransferError::Io(format!("Device closed the upload stream: {e}")))?;
                            break ctl.signal();
                        }
                    }
                };
                if let Some(sig) = sig {
                    stop = Some(sig);
                    break;
                }
                offset += n as u64;
                ctl.transferred.store(offset, Ordering::SeqCst);
                emitter.progress(offset);
            }

            if let Some(sig) = stop {
                drop(stdin);
                let _ = child.start_kill();
                let _ = child.wait().await;
                // Bytes still in the pipe are not durable. Re-read the real remote part size.
                let durable = self
                    .adb
                    .remote_size(&spec.serial, &part)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(0)
                    .min(total);
                ctl.transferred.store(durable, Ordering::SeqCst);
                return match sig {
                    Signal::Pause => Ok(Finish::Paused {
                        transferred: durable,
                        total,
                    }),
                    Signal::Cancel => {
                        let _ = self
                            .adb
                            .shell_script(
                                &spec.serial,
                                &format!("rm -f {}", shell_quote(&part)),
                                Duration::from_secs(10),
                            )
                            .await;
                        Ok(Finish::Cancelled {
                            transferred: 0,
                            total,
                        })
                    }
                };
            }
            drop(stdin);
            let output = child.wait_with_output().await?;
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .chars()
                    .take(300)
                    .collect::<String>();
                // Correct the progress counter to durable bytes before failing.
                let durable = self
                    .adb
                    .remote_size(&spec.serial, &part)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(0)
                    .min(total);
                ctl.transferred.store(durable, Ordering::SeqCst);
                return Err(TransferError::Device(if err.is_empty() {
                    format!(
                        "Device closed the upload stream (exit {:?}).",
                        output.status.code()
                    )
                } else {
                    err
                }));
            }
        }

        // Verify all bytes reached the remote part before committing the file.
        let remote_part_size = self
            .adb
            .remote_size(&spec.serial, &part)
            .await
            .map_err(|e| TransferError::Device(e.to_string()))?;
        if remote_part_size != Some(total) {
            return Err(TransferError::Protocol(format!(
                "Upload size mismatch: expected {total} bytes, device has {}. Pause and resume may recover the transfer.",
                remote_part_size.map(|v| v.to_string()).unwrap_or_else(|| "no partial file".into())
            )));
        }
        let finalize = if spec.overwrite {
            format!("mv -f {} {}", shell_quote(&part), shell_quote(&remote))
        } else {
            format!(
                "if [ -e {f} ] || [ -L {f} ]; then exit 3; fi; mv {p} {f}",
                f = shell_quote(&remote),
                p = shell_quote(&part)
            )
        };
        let out = self
            .adb
            .shell_script(&spec.serial, &finalize, Duration::from_secs(30))
            .await
            .map_err(|e| TransferError::Device(e.to_string()))?;
        if out.exit_code == 3 {
            return Err(TransferError::DestinationExists(format!(
                "A file already exists on the device at {remote}"
            )));
        }
        if out.exit_code != 0 {
            return Err(TransferError::Device(format!(
                "Unable to finalize upload: {}",
                out.combined()
            )));
        }

        let local_hash = hash_file_async(spec.local_path.clone()).await?;
        let remote_hash = self.adb.remote_sha256(&spec.serial, &remote).await;
        let verified = remote_hash.as_ref().map(|b| *b == local_hash);
        ctl.set_progress(total, total);
        Ok(Finish::Completed {
            total,
            local_sha256: Some(local_hash),
            remote_sha256: remote_hash,
            verified,
        })
    }

    async fn run_download(
        &self,
        spec: &TransferSpec,
        ctl: &Arc<TransferControl>,
        events: &UnboundedSender<TransferEvent>,
    ) -> Result<Finish, TransferError> {
        let remote = normalize_remote(&spec.remote_path)?;
        let stat = self
            .adb
            .remote_stat(&spec.serial, &remote)
            .await
            .map_err(|e| TransferError::Device(e.to_string()))?
            .ok_or_else(|| {
                TransferError::InvalidSpec(format!("Remote file does not exist: {remote}"))
            })?;
        if !stat.is_file {
            return Err(TransferError::InvalidSpec(
                "Only regular remote files can be downloaded.".into(),
            ));
        }
        let total = stat.size;
        ctl.set_progress(0, total);
        let file_name = spec
            .local_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| {
                TransferError::InvalidSpec("Local destination filename is missing.".into())
            })?;
        let parent = spec
            .local_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        tokio::fs::create_dir_all(&parent).await?;
        if !spec.overwrite
            && tokio::fs::try_exists(&spec.local_path)
                .await
                .unwrap_or(false)
        {
            return Err(TransferError::DestinationExists(format!(
                "A local file already exists at {}",
                spec.local_path.display()
            )));
        }
        let part = parent.join(format!(".{file_name}.mirrora-part"));
        let mut offset: u64 = match tokio::fs::metadata(&part).await {
            Ok(m) if m.is_file() => m.len(),
            Ok(_) => {
                return Err(TransferError::InvalidSpec(
                    "Partial download path is not a file.".into(),
                ))
            }
            Err(_) => 0,
        };
        if offset > total {
            return Err(TransferError::Protocol(format!("Partial download ({offset} bytes) is larger than the remote file ({total} bytes). Cancel the transfer to discard it.")));
        }
        let resumed_from = offset;
        ctl.set_progress(offset, total);
        let _ = events.send(TransferEvent::Started {
            id: spec.id.clone(),
            total_bytes: total,
            resumed_from,
        });

        if offset < total {
            let script = if offset == 0 {
                format!("cat {}", shell_quote(&remote))
            } else {
                format!("tail -c +{} {}", offset + 1, shell_quote(&remote))
            };
            let mut child = self
                .adb_command(&["-s", &spec.serial, "exec-out", &script])
                .spawn()
                .map_err(|e| TransferError::Io(format!("Unable to start adb: {e}")))?;
            let mut stdout = child
                .stdout
                .take()
                .ok_or_else(|| TransferError::Protocol("adb stdout pipe unavailable".into()))?;
            let mut out = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part)
                .await?;
            let mut buf = vec![0u8; CHUNK];
            let mut emitter = Emitter::new(events, spec.id.clone(), total);
            let mut stop: Option<Signal> = None;

            loop {
                if let Some(sig) = ctl.signal() {
                    stop = Some(sig);
                    break;
                }
                let read_res = {
                    let read_fut = stdout.read(&mut buf);
                    tokio::pin!(read_fut);
                    tokio::select! {
                        biased;
                        _ = ctl.notify.notified() => {
                            if let Some(sig) = ctl.signal() { Err(Some(sig)) }
                            else { continue; }
                        }
                        r = &mut read_fut => Ok(r),
                    }
                };
                let n = match read_res {
                    Ok(Ok(n)) => n,
                    Ok(Err(e)) => {
                        return Err(TransferError::Io(format!("Download stream failed: {e}")))
                    }
                    Err(Some(sig)) => {
                        stop = Some(sig);
                        break;
                    }
                    Err(None) => continue,
                };
                if n == 0 {
                    break;
                }
                if offset + n as u64 > total {
                    // Remote file grew while streaming; fail rather than produce corrupt output.
                    let _ = child.start_kill();
                    let _ = child.wait().await;
                    let _ = out.flush().await;
                    return Err(TransferError::Protocol(
                        "The remote file changed while it was being downloaded.".into(),
                    ));
                }
                out.write_all(&buf[..n]).await?;
                offset += n as u64;
                ctl.transferred.store(offset, Ordering::SeqCst);
                emitter.progress(offset);
            }

            if let Some(sig) = stop {
                drop(stdout);
                let _ = child.start_kill();
                let _ = child.wait().await;
                let _ = out.flush().await;
                let _ = out.sync_all().await;
                drop(out);
                let durable = tokio::fs::metadata(&part)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .min(total);
                ctl.transferred.store(durable, Ordering::SeqCst);
                return match sig {
                    Signal::Pause => Ok(Finish::Paused {
                        transferred: durable,
                        total,
                    }),
                    Signal::Cancel => {
                        let _ = tokio::fs::remove_file(&part).await;
                        Ok(Finish::Cancelled {
                            transferred: 0,
                            total,
                        })
                    }
                };
            }
            let output = child.wait_with_output().await?;
            out.flush().await?;
            out.sync_all().await?;
            drop(out);
            if !output.status.success() {
                let err = String::from_utf8_lossy(&output.stderr)
                    .trim()
                    .chars()
                    .take(300)
                    .collect::<String>();
                let durable = tokio::fs::metadata(&part)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0)
                    .min(total);
                ctl.transferred.store(durable, Ordering::SeqCst);
                return Err(TransferError::Device(if err.is_empty() {
                    format!(
                        "Device closed the download stream (exit {:?}).",
                        output.status.code()
                    )
                } else {
                    err
                }));
            }
        }

        let part_len = tokio::fs::metadata(&part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if part_len != total {
            return Err(TransferError::Protocol(format!("Download ended early: expected {total} bytes, received {part_len}. The partial file is kept so the transfer can be resumed.")));
        }
        if tokio::fs::try_exists(&spec.local_path)
            .await
            .unwrap_or(false)
        {
            if spec.overwrite {
                tokio::fs::remove_file(&spec.local_path).await?;
            } else {
                return Err(TransferError::DestinationExists(format!(
                    "A local file already exists at {}",
                    spec.local_path.display()
                )));
            }
        }
        tokio::fs::rename(&part, &spec.local_path).await?;

        let local_hash = hash_file_async(spec.local_path.clone()).await?;
        let remote_hash = self.adb.remote_sha256(&spec.serial, &remote).await;
        let verified = remote_hash.as_ref().map(|b| *b == local_hash);
        ctl.set_progress(total, total);
        Ok(Finish::Completed {
            total,
            local_sha256: Some(local_hash),
            remote_sha256: remote_hash,
            verified,
        })
    }
}

struct Emitter<'a> {
    events: &'a UnboundedSender<TransferEvent>,
    id: String,
    total: u64,
    last_emit: Instant,
    last_bytes: u64,
    last_time: Instant,
}

impl<'a> Emitter<'a> {
    fn new(events: &'a UnboundedSender<TransferEvent>, id: String, total: u64) -> Self {
        let now = Instant::now();
        Self {
            events,
            id,
            total,
            last_emit: now - PROGRESS_INTERVAL,
            last_bytes: 0,
            last_time: now,
        }
    }

    fn progress(&mut self, bytes: u64) {
        let now = Instant::now();
        if now.duration_since(self.last_emit) < PROGRESS_INTERVAL && bytes < self.total {
            return;
        }
        let elapsed = now.duration_since(self.last_time).as_secs_f64().max(0.001);
        let speed = ((bytes.saturating_sub(self.last_bytes)) as f64 / elapsed) as u64;
        self.last_emit = now;
        self.last_bytes = bytes;
        self.last_time = now;
        let _ = self.events.send(TransferEvent::Progress {
            id: self.id.clone(),
            transferred_bytes: bytes,
            total_bytes: self.total,
            speed_bps: speed,
        });
    }
}

pub async fn hash_file_async(path: PathBuf) -> Result<String, TransferError> {
    tokio::task::spawn_blocking(move || hash_file(&path))
        .await
        .map_err(|e| TransferError::Io(format!("Hashing task failed: {e}")))?
}

pub fn hash_file(path: &Path) -> Result<String, TransferError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| {
        TransferError::Io(format!(
            "Unable to open {} for hashing: {e}",
            path.display()
        ))
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| TransferError::Io(format!("Unable to hash {}: {e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn normalize_remote(path: &str) -> Result<String, TransferError> {
    mirrora_adb::adb::normalize_remote_path(path)
        .map_err(|e| TransferError::InvalidSpec(e.to_string()))
}

fn split_remote(remote: &str) -> Result<(String, String), TransferError> {
    match remote.rsplit_once('/') {
        Some(("", name)) => Ok(("/".into(), name.to_string())),
        Some((parent, name)) => Ok((parent.to_string(), name.to_string())),
        None => Err(TransferError::InvalidSpec(
            "Remote path must be absolute.".into(),
        )),
    }
}

/// Generate a non-conflicting destination name for the "keep both" conflict policy.
pub fn unique_local_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
        _ => (file_name.to_string(), None),
    };
    for i in 1..=9999 {
        let name = match &ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
    }
    let nonce: u64 = rand::random();
    dir.join(format!("{stem}-{nonce:08x}"))
}

/// Build a non-conflicting remote filename candidate. The backend verifies availability with
/// `AdbClient::remote_exists` before using it (this helper performs no I/O).
pub fn numbered_remote_candidate(dir: &str, file_name: &str, index: u32) -> String {
    let join = |name: &str| {
        if dir.ends_with('/') {
            format!("{dir}{name}")
        } else {
            format!("{dir}/{name}")
        }
    };
    if index == 0 {
        return join(file_name);
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
        _ => (file_name.to_string(), None),
    };
    match ext {
        Some(e) => join(&format!("{stem} ({index}).{e}")),
        None => join(&format!("{stem} ({index})")),
    }
}

/// Remove abandoned `.mirrora-part` temporary transfer files older than `max_age`.
pub fn cleanup_stale_local_parts(dir: &Path, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".mirrora-part") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let stale = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .map(|age| age >= max_age)
            .unwrap_or(false);
        if stale && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_expected_event_ids_and_serde_shapes() {
        let ev = TransferEvent::Progress {
            id: "t1".into(),
            transferred_bytes: 10,
            total_bytes: 100,
            speed_bps: 5,
        };
        assert_eq!(ev.id(), "t1");
        let dir = TransferDirection::Upload;
        assert_eq!(serde_json::to_string(&dir).unwrap(), "\"upload\"");
    }

    #[test]
    fn splits_remote_paths() {
        assert_eq!(
            split_remote("/sdcard/a.txt").unwrap(),
            ("/sdcard".into(), "a.txt".into())
        );
        assert_eq!(
            split_remote("/a.txt").unwrap(),
            ("/".into(), "a.txt".into())
        );
        assert!(split_remote("relative.txt").is_err());
    }

    #[test]
    fn unique_local_path_avoids_overwrite() {
        let dir =
            std::env::temp_dir().join(format!("mirrora-unique-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = unique_local_path(&dir, "photo.jpg");
        assert_eq!(first.file_name().unwrap(), "photo.jpg");
        std::fs::write(&first, b"x").unwrap();
        let second = unique_local_path(&dir, "photo.jpg");
        assert_eq!(second.file_name().unwrap(), "photo (1).jpg");
        std::fs::write(&second, b"x").unwrap();
        let third = unique_local_path(&dir, "archive.tar.gz");
        assert_eq!(third.file_name().unwrap(), "archive.tar.gz");
        std::fs::write(&third, b"x").unwrap();
        let fourth = unique_local_path(&dir, "archive.tar.gz");
        assert_eq!(fourth.file_name().unwrap(), "archive.tar (1).gz");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_file_matches_known_sha256() {
        let p =
            std::env::temp_dir().join(format!("mirrora-hash-test-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            hash_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn cleanup_stale_local_parts_removes_only_matching_files() {
        let dir = std::env::temp_dir().join(format!("mirrora-part-clean-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let stale = dir.join(".video.mp4.mirrora-part");
        let keep = dir.join("video.mp4");
        std::fs::write(&stale, b"partial").unwrap();
        std::fs::write(&keep, b"real").unwrap();
        let count = cleanup_stale_local_parts(&dir, Duration::from_secs(0));
        assert_eq!(count, 1);
        assert!(!stale.exists());
        assert!(keep.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
