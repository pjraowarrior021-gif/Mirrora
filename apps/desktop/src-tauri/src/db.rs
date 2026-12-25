//! SQLite persistence. All long-lived records are stored as JSON documents keyed by id, which
//! keeps migrations straightforward for a single-user desktop application. Secrets (identity
//! private key, vault key) are never written here; they live in Windows Credential Manager.

use crate::error::{AppError, AppResult};
use mirrora_core::AuditEntry;
use parking_lot::{Mutex, MutexGuard};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct Db {
    conn: Mutex<Connection>,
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
        let db = Self { conn: Mutex::new(conn) };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn: Mutex::new(conn) };
        db.migrate()?;
        Ok(db)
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
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| row.get::<_, String>(0))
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
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO audit_log (id, ts, category, severity, actor, action, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![entry.id, entry.ts, entry.category, entry.severity, entry.actor, entry.action, entry.detail],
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
        Ok(out)
    }

    pub fn clear_audit(&self) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM audit_log", [])?;
        Ok(())
    }

    // ---- JSON document helpers ----
    pub fn list_json<T: serde::de::DeserializeOwned>(&self, table: &str, order_by: &str) -> AppResult<Vec<T>> {
        let sql = format!("SELECT data FROM {table} ORDER BY {order_by}");
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            match serde_json::from_str::<T>(&raw) {
                Ok(v) => out.push(v),
                Err(e) => {
                    tracing::warn!("Skipping unreadable row in {table}: {e}");
                }
            }
        }
        Ok(out)
    }

    pub fn get_json<T: serde::de::DeserializeOwned>(&self, table: &str, id: &str) -> AppResult<Option<T>> {
        let sql = format!("SELECT data FROM {table} WHERE id = ?1");
        let conn = self.conn.lock();
        let raw: Option<String> = conn.query_row(&sql, params![id], |row| row.get(0)).optional()?;
        match raw {
            Some(raw) => Ok(serde_json::from_str(&raw).ok()),
            None => Ok(None),
        }
    }

    pub fn put_json(&self, table: &str, id: &str, data: &impl serde::Serialize, ts_col: &str) -> AppResult<()> {
        let json = serde_json::to_string(data)?;
        let sql = format!(
            "INSERT INTO {table} (id, data, {ts_col}) VALUES (?1, ?2, ?3) ON CONFLICT(id) DO UPDATE SET data = excluded.data, {ts_col} = excluded.{ts_col}"
        );
        let conn = self.conn.lock();
        conn.execute(&sql, params![id, json, mirrora_core::now_ms()])?;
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
