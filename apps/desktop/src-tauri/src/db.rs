//! SQLite persistence. All long-lived records are stored as JSON documents keyed by id, which
//! keeps migrations straightforward for a single-user desktop application. When configured with
//! a 256-bit key from the OS credential store, JSON document payloads and audit details are
//! encrypted at rest with AES-256-GCM (`dbenc:v1:...`).

use crate::error::{AppError, AppResult};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use mirrora_core::AuditEntry;
use parking_lot::{Mutex, MutexGuard};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const DB_ENC_PREFIX: &str = "dbenc:v1:";

pub struct Db {
    conn: Mutex<Connection>,
    enc_key: Mutex<Option<[u8; 32]>>,
}

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
            enc_key: Mutex::new(None),
        };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
            enc_key: Mutex::new(None),
        };
        db.migrate()?;
        Ok(db)
    }

    /// Enable transparent AES-256-GCM encryption at rest for JSON rows and audit details.
    pub fn set_encryption_key(&self, key: [u8; 32]) {
        *self.enc_key.lock() = Some(key);
    }

    fn encrypt_field(&self, plaintext: &str) -> String {
        let key_opt = *self.enc_key.lock();
        let Some(key) = key_opt else {
            return plaintext.to_string();
        };
        let Ok(cipher) = Aes256Gcm::new_from_slice(&key) else {
            return plaintext.to_string();
        };
        let mut nonce_bytes = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let Ok(ct) = cipher.encrypt(nonce, plaintext.as_bytes()) else {
            return plaintext.to_string();
        };
        let mut blob = Vec::with_capacity(12 + ct.len());
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ct);
        format!(
            "{DB_ENC_PREFIX}{}",
            base64::engine::general_purpose::STANDARD_NO_PAD.encode(blob)
        )
    }

    fn decrypt_field(&self, stored: &str) -> String {
        let Some(encoded) = stored.strip_prefix(DB_ENC_PREFIX) else {
            return stored.to_string();
        };
        let key_opt = *self.enc_key.lock();
        let Some(key) = key_opt else {
            return String::new();
        };
        let Ok(blob) = base64::engine::general_purpose::STANDARD_NO_PAD.decode(encoded) else {
            return String::new();
        };
        if blob.len() < 12 + 16 {
            return String::new();
        }
        let Ok(cipher) = Aes256Gcm::new_from_slice(&key) else {
            return String::new();
        };
        let nonce = Nonce::from_slice(&blob[..12]);
        cipher
            .decrypt(nonce, &blob[12..])
            .ok()
            .and_then(|pt| String::from_utf8(pt).ok())
            .unwrap_or_default()
    }

    /// Encrypt any legacy plaintext rows across all JSON document tables and `audit_log.detail`.
    pub fn migrate_all_plaintext(&self) -> usize {
        if self.enc_key.lock().is_none() {
            return 0;
        }
        let tables = [
            ("devices", "id"),
            ("sessions", "id"),
            ("transfer_records", "id"),
            ("clipboard_history", "id"),
            ("workflows", "id"),
            ("workflow_runs", "id"),
            ("profiles", "id"),
            ("spaces", "id"),
            ("vault_entries", "id"),
            ("link_peers", "device_id"),
            ("workflow_defs_v2", "id"),
        ];
        let mut migrated = 0usize;
        for (table, pk) in tables {
            let rows: Vec<(String, String)> = {
                let conn = self.conn.lock();
                let sql = format!("SELECT {pk}, data FROM {table}");
                let Ok(mut stmt) = conn.prepare(&sql) else {
                    continue;
                };
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                    .ok()
                    .map(|iter| iter.filter_map(|r| r.ok()).collect())
                    .unwrap_or_default()
            };
            for (id, data) in rows {
                if data.starts_with(DB_ENC_PREFIX) {
                    continue;
                }
                let enc = self.encrypt_field(&data);
                if enc.starts_with(DB_ENC_PREFIX) {
                    let conn = self.conn.lock();
                    let sql = format!("UPDATE {table} SET data = ?1 WHERE {pk} = ?2");
                    if conn.execute(&sql, params![enc, id]).is_ok() {
                        migrated += 1;
                    }
                }
            }
        }
        let audit_rows: Vec<(String, String)> = {
            let conn = self.conn.lock();
            let Ok(mut stmt) = conn.prepare("SELECT id, detail FROM audit_log") else {
                return migrated;
            };
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .ok()
                .map(|iter| iter.filter_map(|r| r.ok()).collect())
                .unwrap_or_default()
        };
        for (id, detail) in audit_rows {
            if detail.starts_with(DB_ENC_PREFIX) {
                continue;
            }
            let enc = self.encrypt_field(&detail);
            if enc.starts_with(DB_ENC_PREFIX) {
                let conn = self.conn.lock();
                if conn
                    .execute(
                        "UPDATE audit_log SET detail = ?1 WHERE id = ?2",
                        params![enc, id],
                    )
                    .is_ok()
                {
                    migrated += 1;
                }
            }
        }
        migrated
    }

    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock()
    }

    fn migrate(&self) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS devices (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS audit_log (
                id TEXT PRIMARY KEY,
                ts INTEGER NOT NULL,
                category TEXT NOT NULL,
                severity TEXT NOT NULL,
                actor TEXT NOT NULL,
                action TEXT NOT NULL,
                detail TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts DESC);
            CREATE TABLE IF NOT EXISTS sessions (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                started_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_sessions_started ON sessions(started_at DESC);
            CREATE TABLE IF NOT EXISTS transfer_records (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS clipboard_history (
                id TEXT PRIMARY KEY,
                ts INTEGER NOT NULL,
                data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_clipboard_ts ON clipboard_history(ts DESC);
            CREATE TABLE IF NOT EXISTS workflows (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS workflow_runs (
                id TEXT PRIMARY KEY,
                workflow_id TEXT NOT NULL,
                ts INTEGER NOT NULL,
                data TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_runs_ts ON workflow_runs(ts DESC);
            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS spaces (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS vault_entries (
                id TEXT PRIMARY KEY,
                created_at INTEGER NOT NULL,
                data TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS link_peers (
                device_id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                paired_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS workflow_defs_v2 (
                id TEXT PRIMARY KEY,
                data TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );",
        )?;
        Ok(())
    }

    // ---- key/value ----
    pub fn kv_get(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.conn.lock();
        let value = conn
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| {
                row.get::<_, String>(0)
            })
            .optional()?;
        Ok(value)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn kv_delete(&self, key: &str) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM kv WHERE key = ?1", params![key])?;
        Ok(())
    }

    // ---- audit ----
    pub fn insert_audit(&self, entry: &AuditEntry, max_rows: i64) -> AppResult<()> {
        let enc_detail = self.encrypt_field(&entry.detail);
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audit_log (id, ts, category, severity, actor, action, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![entry.id, entry.ts, entry.category, entry.severity, entry.actor, entry.action, enc_detail],
        )?;
        // Retention pruning: keep the most recent `max_rows` entries.
        conn.execute(
            "DELETE FROM audit_log WHERE id IN (SELECT id FROM audit_log ORDER BY ts DESC, rowid DESC LIMIT -1 OFFSET ?1)",
            params![max_rows],
        )?;
        Ok(())
    }

    pub fn list_audit(&self, limit: usize) -> AppResult<Vec<AuditEntry>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, ts, category, severity, actor, action, detail FROM audit_log ORDER BY ts DESC, rowid DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(AuditEntry {
                id: row.get(0)?,
                ts: row.get(1)?,
                category: row.get(2)?,
                severity: row.get(3)?,
                actor: row.get(4)?,
                action: row.get(5)?,
                detail: row.get(6)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        drop(stmt);
        drop(conn);
        for entry in &mut out {
            entry.detail = self.decrypt_field(&entry.detail);
        }
        Ok(out)
    }

    pub fn clear_audit(&self) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM audit_log", [])?;
        Ok(())
    }

    // ---- JSON document helpers ----
    pub fn list_json<T: serde::de::DeserializeOwned>(
        &self,
        table: &str,
        order_by: &str,
    ) -> AppResult<Vec<T>> {
        let sql = format!("SELECT data FROM {table} ORDER BY {order_by}");
        let raws: Vec<String> = {
            let conn = self.conn.lock();
            let mut stmt = conn.prepare(&sql)?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            let mut list = Vec::new();
            for row in rows {
                list.push(row?);
            }
            list
        };
        let mut out = Vec::new();
        for raw in raws {
            let decoded = self.decrypt_field(&raw);
            match serde_json::from_str::<T>(&decoded) {
                Ok(v) => out.push(v),
                Err(e) => {
                    tracing::warn!("Skipping unreadable row in {table}: {e}");
                }
            }
        }
        Ok(out)
    }

    pub fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        table: &str,
        id: &str,
    ) -> AppResult<Option<T>> {
        let sql = format!("SELECT data FROM {table} WHERE id = ?1");
        let raw: Option<String> = {
            let conn = self.conn.lock();
            conn.query_row(&sql, params![id], |row| row.get(0))
                .optional()?
        };
        match raw {
            Some(raw) => {
                let decoded = self.decrypt_field(&raw);
                Ok(serde_json::from_str(&decoded).ok())
            }
            None => Ok(None),
        }
    }

    pub fn put_json(
        &self,
        table: &str,
        id: &str,
        data: &impl serde::Serialize,
        ts_col: &str,
    ) -> AppResult<()> {
        let json = serde_json::to_string(data)?;
        let stored = self.encrypt_field(&json);
        let sql = format!(
            "INSERT INTO {table} (id, data, {ts_col}) VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET data = excluded.data, {ts_col} = excluded.{ts_col}"
        );
        let conn = self.conn.lock();
        conn.execute(&sql, params![id, stored, mirrora_core::now_ms()])?;
        Ok(())
    }

    pub fn delete_row(&self, table: &str, id: &str) -> AppResult<()> {
        let sql = format!("DELETE FROM {table} WHERE id = ?1");
        let conn = self.conn.lock();
        conn.execute(&sql, params![id])?;
        Ok(())
    }

    pub fn count(&self, table: &str) -> AppResult<i64> {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        let conn = self.conn.lock();
        let n: i64 = conn.query_row(&sql, [], |row| row.get(0))?;
        Ok(n)
    }
}

pub fn now() -> i64 {
    mirrora_core::now_ms()
}

pub fn db_err(e: impl std::fmt::Display) -> AppError {
    AppError::new("database", e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SampleRow {
        id: String,
        secret: String,
    }

    #[test]
    fn encrypts_json_rows_and_audit_details_at_rest() {
        let db = Db::open_in_memory().unwrap();
        let key = [0x33u8; 32];
        // Write a legacy plaintext row + audit entry before enabling encryption.
        let legacy = SampleRow {
            id: "s1".into(),
            secret: "legacy-ip-192.168.1.5".into(),
        };
        db.put_json("spaces", &legacy.id, &legacy, "updated_at")
            .unwrap();
        let audit = AuditEntry {
            id: "a1".into(),
            ts: 1,
            category: "link".into(),
            severity: "info".into(),
            actor: "You".into(),
            action: "Paired".into(),
            detail: "secret-fingerprint-abcd".into(),
        };
        db.insert_audit(&audit, 100).unwrap();

        // Enable key and migrate legacy plaintext rows in place.
        db.set_encryption_key(key);
        let count = db.migrate_all_plaintext();
        assert_eq!(count, 2);

        // Verify raw SQLite storage contains only ciphertext.
        let raw_data: String = db
            .lock()
            .query_row("SELECT data FROM spaces WHERE id = 's1'", [], |r| r.get(0))
            .unwrap();
        assert!(raw_data.starts_with(DB_ENC_PREFIX));
        assert!(!raw_data.contains("legacy-ip-192.168.1.5"));
        let raw_detail: String = db
            .lock()
            .query_row("SELECT detail FROM audit_log WHERE id = 'a1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(raw_detail.starts_with(DB_ENC_PREFIX));
        assert!(!raw_detail.contains("secret-fingerprint-abcd"));

        // Verify transparent reads decrypt back identically.
        assert_eq!(
            db.get_json::<SampleRow>("spaces", "s1").unwrap(),
            Some(legacy)
        );
        assert_eq!(
            db.list_audit(10).unwrap()[0].detail,
            "secret-fingerprint-abcd"
        );
        // Second migration pass is a no-op.
        assert_eq!(db.migrate_all_plaintext(), 0);
    }
}
