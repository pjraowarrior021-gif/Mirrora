//! Clipboard history and approved clipboard exchange helpers.

use crate::error::{coded, AppResult};
use crate::state::AppState;
use mirrora_core::{new_id, now_ms};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

pub const MAX_ENTRY_CHARS: usize = 32_000;
pub const MAX_HISTORY: usize = 120;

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
        return Err(coded("too_large", "Clipboard text exceeds the 64 KB Link limit."));
    }
    if text.contains('\0') {
        return Err(coded("invalid_arguments", "Clipboard text contains unsupported control characters."));
    }
    Ok(text.to_string())
}

pub fn list(db: &crate::db::Db) -> AppResult<Vec<ClipboardEntry>> {
    let mut list: Vec<ClipboardEntry> = db.list_json("clipboard_history", "ts DESC")?;
    list.sort_by(|a, b| b.ts.cmp(&a.ts));
    list.truncate(MAX_HISTORY);
    Ok(list)
}

fn insert(app: &AppHandle, state: &AppState, entry: &ClipboardEntry) -> AppResult<()> {
    state.db.put_json("clipboard_history", &entry.id, entry, "ts")?;
    // Trim old history beyond the cap.
    if let Ok(all) = state.db.list_json::<ClipboardEntry>("clipboard_history", "ts DESC") {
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

pub fn store_sent(app: &AppHandle, state: &AppState, device_id: &str, device_name: &str, text: String) -> AppResult<ClipboardEntry> {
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

pub fn store_received(app: &AppHandle, state: &AppState, device_id: &str, device_name: &str, text: String, mime: String, applied: bool) -> AppResult<ClipboardEntry> {
    let text = validate_text(&text)?;
    let entry = ClipboardEntry {
        id: new_id(),
        ts: now_ms(),
        direction: "received".into(),
        source: device_name.to_string(),
        device_id: Some(device_id.to_string()),
        device_name: Some(device_name.to_string()),
        text,
        mime: if mime.is_empty() { "text/plain".into() } else { mime },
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
    state.audit(app, "clipboard", "info", "You", "Clipboard history cleared", "All local clipboard history entries were deleted.");
    let _ = app.emit("clipboard-updated", ());
    Ok(())
}
