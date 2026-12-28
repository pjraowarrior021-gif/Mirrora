//! Clipboard history and approved clipboard exchange helpers.

use crate::error::{coded, AppResult};
use crate::state::AppState;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use mirrora_core::{new_id, now_ms};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

pub const MAX_ENTRY_CHARS: usize = 32_000;
pub const MAX_HISTORY: usize = 120;
const ENC_PREFIX: &str = "enc:v1:";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: String,
    pub ts: i64,
    /// "sent" | "received" | "local"
    pub direction: String,
    pub source: String,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub text: String,
    pub mime: String,
    pub applied: bool,
}

fn validate_text(text: &str) -> AppResult<String> {
    if text.is_empty() {
        return Err(coded("invalid_arguments", "Clipboard text is empty."));
    }
    if text.len() > mirrora_net::MAX_CLIPBOARD_BYTES {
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
    Ok(text.to_string())
}

fn encrypt_text(key: &[u8; 32], plaintext: &str) -> AppResult<String> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|_| coded("internal", "Invalid clipboard encryption key."))?;
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| coded("internal", "Failed to encrypt clipboard entry."))?;
    let mut blob = Vec::with_capacity(12 + ct.len());
    blob.extend_from_slice(&nonce_bytes);
    blob.extend_from_slice(&ct);
    Ok(format!(
        "{ENC_PREFIX}{}",
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(blob)
    ))
}

fn decrypt_text(key: Option<&[u8; 32]>, stored: &str) -> String {
    let Some(encoded) = stored.strip_prefix(ENC_PREFIX) else {
        // Legacy plaintext entry created before at-rest encryption was enabled.
        return stored.to_string();
    };
    let Some(key) = key else {
        return "[Encrypted clipboard item: unlock OS credential store]".to_string();
    };
    let Ok(blob) = base64::engine::general_purpose::STANDARD_NO_PAD.decode(encoded) else {
        return "[Corrupt encrypted clipboard item]".to_string();
    };
    if blob.len() < 12 + 16 {
        return "[Corrupt encrypted clipboard item]".to_string();
    }
    let Ok(cipher) = Aes256Gcm::new_from_slice(key) else {
        return "[Encrypted clipboard item unavailable]".to_string();
    };
    let nonce = Nonce::from_slice(&blob[..12]);
    match cipher.decrypt(nonce, &blob[12..]) {
        Ok(pt) => String::from_utf8(pt)
            .unwrap_or_else(|_| "[Invalid UTF-8 in clipboard item]".to_string()),
        Err(_) => "[Unable to decrypt clipboard item]".to_string(),
    }
}

pub fn list(db: &crate::db::Db) -> AppResult<Vec<ClipboardEntry>> {
    list_with_key(db, None)
}

pub fn list_with_key(db: &crate::db::Db, key: Option<&[u8; 32]>) -> AppResult<Vec<ClipboardEntry>> {
    let mut list: Vec<ClipboardEntry> = db.list_json("clipboard_history", "ts DESC")?;
    for entry in &mut list {
        entry.text = decrypt_text(key, &entry.text);
    }
    list.sort_by_key(|a| std::cmp::Reverse(a.ts));
    list.truncate(MAX_HISTORY);
    Ok(list)
}

/// Encrypt any legacy plaintext `clipboard_history` rows in place.
pub fn migrate_plaintext_entries(db: &crate::db::Db, key: &[u8; 32]) -> usize {
    let Ok(rows) = db.list_json::<ClipboardEntry>("clipboard_history", "ts DESC") else {
        return 0;
    };
    let mut migrated = 0usize;
    for mut entry in rows {
        if entry.text.starts_with(ENC_PREFIX) {
            continue;
        }
        if let Ok(encrypted) = encrypt_text(key, &entry.text) {
            entry.text = encrypted;
            if db
                .put_json("clipboard_history", &entry.id, &entry, "ts")
                .is_ok()
            {
                migrated += 1;
            }
        }
    }
    migrated
}

fn insert(app: &AppHandle, state: &AppState, entry: &ClipboardEntry) -> AppResult<()> {
    let key = state.clipboard_key.as_ref().ok_or_else(|| {
        coded(
            "secret_store_unavailable",
            format!(
                "{} is unavailable; refusing to store clipboard text unencrypted.",
                crate::state::credential_store_name()
            ),
        )
    })?;
    let mut stored = entry.clone();
    stored.text = encrypt_text(key, &entry.text)?;
    state
        .db
        .put_json("clipboard_history", &stored.id, &stored, "ts")?;
    // Trim old history beyond the cap.
    if let Ok(all) = state
        .db
        .list_json::<ClipboardEntry>("clipboard_history", "ts DESC")
    {
        for old in all.into_iter().skip(MAX_HISTORY) {
            let _ = state.db.delete_row("clipboard_history", &old.id);
        }
    }
    let _ = app.emit("clipboard-updated", ());
    Ok(())
}

pub fn save_local(app: &AppHandle, state: &AppState, text: String) -> AppResult<ClipboardEntry> {
    let text = validate_text(&text)?;
    let entry = ClipboardEntry {
        id: new_id(),
        ts: now_ms(),
        direction: "local".into(),
        source: "This computer".into(),
        device_id: None,
        device_name: None,
        text,
        mime: "text/plain".into(),
        applied: true,
    };
    insert(app, state, &entry)?;
    *state.last_clipboard.lock() = Some(entry.text.clone());
    Ok(entry)
}

pub fn store_sent(
    app: &AppHandle,
    state: &AppState,
    device_id: &str,
    device_name: &str,
    text: String,
) -> AppResult<ClipboardEntry> {
    let text = validate_text(&text)?;
    let entry = ClipboardEntry {
        id: new_id(),
        ts: now_ms(),
        direction: "sent".into(),
        source: "This computer".into(),
        device_id: Some(device_id.to_string()),
        device_name: Some(device_name.to_string()),
        text,
        mime: "text/plain".into(),
        applied: true,
    };
    insert(app, state, &entry)?;
    *state.last_clipboard.lock() = Some(entry.text.clone());
    Ok(entry)
}

pub fn store_received(
    app: &AppHandle,
    state: &AppState,
    device_id: &str,
    device_name: &str,
    text: String,
    mime: String,
    applied: bool,
) -> AppResult<ClipboardEntry> {
    let text = validate_text(&text)?;
    let entry = ClipboardEntry {
        id: new_id(),
        ts: now_ms(),
        direction: "received".into(),
        source: device_name.to_string(),
        device_id: Some(device_id.to_string()),
        device_name: Some(device_name.to_string()),
        text,
        mime: if mime.is_empty() {
            "text/plain".into()
        } else {
            mime
        },
        applied,
    };
    insert(app, state, &entry)?;
    let _ = app.emit("clipboard-received", &entry);
    Ok(entry)
}

pub fn delete(app: &AppHandle, state: &AppState, id: &str) -> AppResult<()> {
    state.db.delete_row("clipboard_history", id)?;
    let _ = app.emit("clipboard-updated", ());
    Ok(())
}

pub fn clear(app: &AppHandle, state: &AppState) -> AppResult<()> {
    let all: Vec<ClipboardEntry> = state.db.list_json("clipboard_history", "ts DESC")?;
    for entry in all {
        state.db.delete_row("clipboard_history", &entry.id)?;
    }
    *state.last_clipboard.lock() = None;
    state.audit(
        app,
        "clipboard",
        "info",
        "You",
        "Clipboard history cleared",
        "All local clipboard history entries were deleted.",
    );
    let _ = app.emit("clipboard-updated", ());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_text_encrypts_and_round_trips() {
        let key = [0x42u8; 32];
        let secret = "https://example.com/reset?token=supersecret";
        let enc = encrypt_text(&key, secret).unwrap();
        assert!(enc.starts_with(ENC_PREFIX));
        assert!(!enc.contains("supersecret"));
        assert_eq!(decrypt_text(Some(&key), &enc), secret);
        // Wrong key must not recover plaintext.
        let wrong = [0x99u8; 32];
        assert_ne!(decrypt_text(Some(&wrong), &enc), secret);
        // Legacy plaintext row stays readable.
        assert_eq!(
            decrypt_text(Some(&key), "legacy plain text"),
            "legacy plain text"
        );
    }

    #[test]
    fn migrates_legacy_plaintext_rows_in_db() {
        let db = crate::db::Db::open_in_memory().unwrap();
        let key = [0x55u8; 32];
        let legacy = ClipboardEntry {
            id: "legacy-1".into(),
            ts: 1,
            direction: "local".into(),
            source: "This computer".into(),
            device_id: None,
            device_name: None,
            text: "old-secret-token".into(),
            mime: "text/plain".into(),
            applied: true,
        };
        db.put_json("clipboard_history", &legacy.id, &legacy, "ts")
            .unwrap();
        let count = migrate_plaintext_entries(&db, &key);
        assert_eq!(count, 1);
        let raw = db
            .list_json::<ClipboardEntry>("clipboard_history", "ts DESC")
            .unwrap();
        assert!(raw[0].text.starts_with(ENC_PREFIX));
        assert!(!raw[0].text.contains("old-secret-token"));
        let dec = list_with_key(&db, Some(&key)).unwrap();
        assert_eq!(dec[0].text, "old-secret-token");
        // Running migration again is a no-op.
        assert_eq!(migrate_plaintext_entries(&db, &key), 0);
    }
}
