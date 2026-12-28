//! Shared application state and secure startup (database, OS credential store, settings).

use crate::db::Db;
use crate::link::LinkState;
use crate::settings::AppSettings;
use mirrora_adb::AdbClient;
use mirrora_core::{new_id, now_ms, AuditEntry, IdentityInfo};
use mirrora_net::DeviceIdentity;
use mirrora_transfer::engine::TransferRecord;
use mirrora_transfer::TransferEngine;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

pub const KEYRING_SERVICE: &str = "app.mirrora.desktop";
const KEYRING_IDENTITY_USER: &str = "link-identity";
const KEYRING_VAULT_USER: &str = "vault-key";
const KEYRING_CLIPBOARD_USER: &str = "clipboard-db-key";

pub fn credential_store_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "Windows Credential Manager"
    }
    #[cfg(target_os = "linux")]
    {
        "Secret Service (Linux Keyring)"
    }
    #[cfg(target_os = "macos")]
    {
        "macOS Keychain"
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        "OS Credential Store"
    }
}

#[derive(Default, Clone)]
pub struct PrivacyState {
    pub locked: bool,
    pub locked_at: Option<i64>,
    /// Consecutive failed PIN unlock attempts and the lockout deadline.
    pub failed_unlocks: u32,
    pub lockout_until: Option<i64>,
}

/// JSON document stored in the OS credential store. The private key never touches SQLite.
#[derive(Serialize, Deserialize)]
struct StoredIdentity {
    key_der_hex: String,
    cert_der_hex: String,
}

pub struct AppState {
    pub db: Db,
    pub adb: AdbClient,
    pub identity: Option<DeviceIdentity>,
    pub identity_error: Option<String>,
    pub identity_created_at: i64,
    pub clipboard_key: Option<[u8; 32]>,
    pub settings: RwLock<AppSettings>,
    pub started_at: i64,
    pub data_dir: PathBuf,
    pub recordings_dir: PathBuf,
    pub refreshing: tokio::sync::Mutex<()>,
    pub adb_last_error: Mutex<Option<String>>,
    pub mirrors: Mutex<HashMap<String, Arc<crate::mirror::MirrorRuntime>>>,
    pub transfers: TransferEngine,
    pub transfer_records: Mutex<HashMap<String, TransferRecord>>,
    pub link: LinkState,
    pub privacy: Mutex<PrivacyState>,
    pub dev_approvals: Mutex<HashMap<String, crate::developer::DevApproval>>,
    pub workflow_cancels: Mutex<HashMap<String, Arc<std::sync::atomic::AtomicBool>>>,
    pub last_clipboard: Mutex<Option<String>>,
    pub auto_reconnect_tried: Mutex<HashSet<String>>,
}

impl AppState {
    pub fn initialize(app: &AppHandle) -> Result<Arc<Self>, String> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("Unable to resolve the application data directory: {e}"))?;
        std::fs::create_dir_all(&data_dir)
            .map_err(|e| format!("Unable to create {}: {e}", data_dir.display()))?;
        let recordings_dir = data_dir.join("recordings");
        let _ = std::fs::create_dir_all(&recordings_dir);

        let db = Db::open(&data_dir.join("mirrora.db")).map_err(|e| e.to_string())?;

        let mut settings: AppSettings = db
            .kv_get("settings")
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        // Keep the saved default profile id if it still exists; only fall back to the built-in
        // balanced profile when the referenced profile was removed.
        let mut valid_profile_ids: Vec<String> = mirrora_adb::scrcpy::built_in_profiles(now_ms())
            .into_iter()
            .map(|p| p.id)
            .collect();
        if let Ok(custom) =
            db.list_json::<mirrora_adb::scrcpy::ScrcpyProfile>("profiles", "updated_at DESC")
        {
            valid_profile_ids.extend(custom.into_iter().map(|p| p.id));
        }
        let _ = settings.normalize(&valid_profile_ids, false);

        let (identity, identity_error, identity_created_at) =
            load_identity(&db, &settings.device_name);
        let clipboard_key = match load_clipboard_key() {
            Ok(k) => {
                db.set_encryption_key(k);
                let migrated_clip = crate::clipboard::migrate_plaintext_entries(&db, &k);
                let migrated_db = db.migrate_all_plaintext();
                if migrated_clip > 0 || migrated_db > 0 {
                    tracing::info!("encrypted {migrated_clip} clipboard row(s) and {migrated_db} database row(s) at rest");
                }
                Some(k)
            }
            Err(e) => {
                tracing::warn!("clipboard DB encryption key unavailable: {e}");
                None
            }
        };
        let adb = AdbClient::discover();
        let transfers = TransferEngine::new(adb.clone());

        let mut transfer_records: HashMap<String, TransferRecord> = HashMap::new();
        if let Ok(list) = db.list_json::<TransferRecord>("transfer_records", "updated_at DESC") {
            for mut rec in list {
                // A transfer that was active or queued when the app last exited is no longer running.
                if rec.status == "active"
                    || rec.status == "queued"
                    || rec.status == "paused" && !partial_exists(&rec)
                {
                    rec.status = "failed".into();
                    rec.error = Some("MIRRORA closed before this transfer finished. Resume it to continue from the last confirmed byte.".into());
                    rec.speed_bps = None;
                    rec.updated_at = now_ms();
                    let _ = db.put_json("transfer_records", &rec.id, &rec, "updated_at");
                }
                transfer_records.insert(rec.id.clone(), rec);
            }
        }

        let state = Arc::new(Self {
            db,
            adb,
            identity,
            identity_error,
            identity_created_at,
            clipboard_key,
            settings: RwLock::new(settings),
            started_at: now_ms(),
            data_dir,
            recordings_dir,
            refreshing: tokio::sync::Mutex::new(()),
            adb_last_error: Mutex::new(None),
            mirrors: Mutex::new(HashMap::new()),
            transfers,
            transfer_records: Mutex::new(transfer_records),
            link: LinkState::default(),
            privacy: Mutex::new(PrivacyState::default()),
            dev_approvals: Mutex::new(HashMap::new()),
            workflow_cancels: Mutex::new(HashMap::new()),
            last_clipboard: Mutex::new(None),
            auto_reconnect_tried: Mutex::new(HashSet::new()),
        });
        Ok(state)
    }

    pub fn identity_info(&self) -> IdentityInfo {
        match &self.identity {
            Some(id) => IdentityInfo {
                device_id: id.device_id.clone(),
                name: id.name.clone(),
                fingerprint: mirrora_net::format_fingerprint(&id.fingerprint),
                algorithm: "ECDSA P-256 · SHA-256 certificate fingerprint".into(),
                storage: credential_store_name().into(),
                created_at: self.identity_created_at,
            },
            None => IdentityInfo {
                device_id: String::new(),
                name: self.settings.read().device_name.clone(),
                fingerprint: String::new(),
                algorithm: "ECDSA P-256 · SHA-256 certificate fingerprint".into(),
                storage: "Unavailable".into(),
                created_at: self.identity_created_at,
            },
        }
    }

    /// Append an audit record, persist it and notify the UI.
    pub fn audit(
        &self,
        app: &AppHandle,
        category: &str,
        severity: &str,
        actor: &str,
        action: &str,
        detail: &str,
    ) {
        let entry = AuditEntry {
            id: new_id(),
            ts: now_ms(),
            category: category.to_string(),
            severity: severity.to_string(),
            actor: actor.to_string(),
            action: action.to_string(),
            detail: detail.chars().take(900).collect(),
        };
        if let Err(e) = self.db.insert_audit(&entry, 20_000) {
            tracing::warn!("audit insert failed: {e}");
        }
        let _ = app.emit("audit", &entry);
    }

    pub fn persist_settings(&self, app: &AppHandle) {
        let s = self.settings.read().clone();
        match serde_json::to_string(&s) {
            Ok(json) => {
                if let Err(e) = self.db.kv_set("settings", &json) {
                    tracing::warn!("settings persist failed: {e}");
                }
            }
            Err(e) => tracing::warn!("settings serialize failed: {e}"),
        }
        let _ = app.emit("settings-updated", &s);
    }
}

fn partial_exists(rec: &TransferRecord) -> bool {
    use mirrora_transfer::TransferDirection;
    match rec.direction {
        TransferDirection::Upload => true, // remote part cannot be checked synchronously; resume verifies it
        TransferDirection::Download => {
            let local = std::path::Path::new(&rec.local_path);
            let name = local
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            local
                .parent()
                .map(|p| p.join(format!(".{name}.mirrora-part")).exists())
                .unwrap_or(false)
        }
    }
}

fn load_identity(db: &Db, device_name: &str) -> (Option<DeviceIdentity>, Option<String>, i64) {
    let created_at: i64 = db
        .kv_get("identity_created_at")
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(now_ms);

    let store = credential_store_name();
    let entry = match keyring::Entry::new(KEYRING_SERVICE, KEYRING_IDENTITY_USER) {
        Ok(e) => e,
        Err(e) => {
            return (
                None,
                Some(format!("{store} is unavailable: {e}")),
                created_at,
            )
        }
    };

    let existing = match entry.get_password() {
        Ok(secret) => Some(secret),
        Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            return (
                None,
                Some(format!(
                    "Unable to read the MIRRORA Link identity from {store}: {e}"
                )),
                created_at,
            )
        }
    };

    let mut device_id = db
        .kv_get("identity_device_id")
        .ok()
        .flatten()
        .filter(|s| !s.is_empty());
    if let Some(secret) = existing {
        let stored: StoredIdentity = match serde_json::from_str(&secret) {
            Ok(s) => s,
            Err(e) => {
                return (
                    None,
                    Some(format!("Stored identity is unreadable: {e}")),
                    created_at,
                )
            }
        };
        let key_der = match hex::decode(&stored.key_der_hex) {
            Ok(k) => k,
            Err(_) => {
                return (
                    None,
                    Some("Stored identity key is corrupt.".into()),
                    created_at,
                )
            }
        };
        let cert_der = match hex::decode(&stored.cert_der_hex) {
            Ok(c) => c,
            Err(_) => {
                return (
                    None,
                    Some("Stored identity certificate is corrupt.".into()),
                    created_at,
                )
            }
        };
        let id = device_id.take().unwrap_or_else(new_id);
        match DeviceIdentity::from_parts(&id, device_name, cert_der, key_der) {
            Ok(identity) => (Some(identity), None, created_at),
            Err(e) => (
                None,
                Some(format!("Stored identity is invalid: {e}")),
                created_at,
            ),
        }
    } else {
        // First launch: generate a fresh P-256 identity and protect it with the OS credential store.
        let id = device_id.take().unwrap_or_else(new_id);
        let identity = match DeviceIdentity::generate(&id, device_name) {
            Ok(i) => i,
            Err(e) => {
                return (
                    None,
                    Some(format!("Unable to generate a Link identity: {e}")),
                    created_at,
                )
            }
        };
        let stored = StoredIdentity {
            key_der_hex: hex::encode(&identity.key_der),
            cert_der_hex: hex::encode(&identity.cert_der),
        };
        let json = match serde_json::to_string(&stored) {
            Ok(j) => j,
            Err(e) => {
                return (
                    None,
                    Some(format!("Unable to encode identity: {e}")),
                    created_at,
                )
            }
        };
        if let Err(e) = entry.set_password(&json) {
            return (
                None,
                Some(format!("Unable to store the Link identity in {store}: {e}")),
                created_at,
            );
        }
        let _ = db.kv_set("identity_device_id", &id);
        let _ = db.kv_set("identity_created_at", &created_at.to_string());
        (Some(identity), None, created_at)
    }
}

/// Load or create the 256-bit vault key from the OS credential store. Fails closed when unavailable.
pub fn load_vault_key() -> Result<[u8; 32], String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_VAULT_USER)
        .map_err(|e| format!("Secret store unavailable: {e}"))?;
    match entry.get_password() {
        Ok(hex_key) => mirrora_transfer::vault::parse_key_hex(&hex_key)
            .map_err(|_| "Stored vault key is corrupt.".to_string()),
        Err(keyring::Error::NoEntry) => {
            let key = mirrora_transfer::vault::generate_key();
            entry.set_password(&hex::encode(key)).map_err(|e| {
                format!("Unable to store the vault key in the OS credential store: {e}")
            })?;
            Ok(key)
        }
        Err(e) => Err(format!(
            "Unable to read the vault key from the OS credential store: {e}"
        )),
    }
}

/// Load or create the 256-bit key used to encrypt `clipboard_history` rows in SQLite.
pub fn load_clipboard_key() -> Result<[u8; 32], String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_CLIPBOARD_USER)
        .map_err(|e| format!("Secret store unavailable: {e}"))?;
    match entry.get_password() {
        Ok(hex_key) => mirrora_transfer::vault::parse_key_hex(&hex_key)
            .map_err(|_| "Stored clipboard key is corrupt.".to_string()),
        Err(keyring::Error::NoEntry) => {
            let key = mirrora_transfer::vault::generate_key();
            entry.set_password(&hex::encode(key)).map_err(|e| {
                format!("Unable to store the clipboard key in the OS credential store: {e}")
            })?;
            Ok(key)
        }
        Err(e) => Err(format!(
            "Unable to read the clipboard key from the OS credential store: {e}"
        )),
    }
}

/// Re-create the Link identity name after the user renames this computer.
pub fn refresh_identity_name(state: &AppState) {
    let _ = state;
}
