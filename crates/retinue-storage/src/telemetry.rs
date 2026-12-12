//! The opt-in telemetry queue (12 December 2026).
//!
//! Rows are counts and codes, never content. A row has a name from Retinue's
//! own allowlist, an outcome, a duration, a provider family, an error class and
//! a time. The install id lives in its own small meta table so it never appears
//! in settings, a backup or the diagnostics bundle.
//!
//! The queue keeps at most [`TELEMETRY_QUEUE_LIMIT`] rows, dropping the oldest.
//! Turning telemetry off clears it. Nothing in this module sends anything: the
//! daemon's `telemetry` module owns the one HTTPS call.

use super::{params, Connection, OptionalExtension, Storage, StorageError, Utc};
use chrono::SecondsFormat;
use serde_json::{json, Value};
use uuid::Uuid;

/// The most events kept locally while telemetry is on.
pub const TELEMETRY_QUEUE_LIMIT: i64 = 2_000;

// Meta keys. They are not settings and never travel.
pub const META_INSTALL_ID: &str = "installId";
pub const META_FAILURES: &str = "failures";
pub const META_BACKOFF_UNTIL: &str = "backoffUntil";
pub const META_LAST_ATTEMPT: &str = "lastAttempt";
pub const META_LAST_ERROR: &str = "lastError";

/// Additive and idempotent, like every other `ensure_*` schema.
pub(super) fn ensure_telemetry_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS telemetry_events(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        outcome TEXT NOT NULL,
        duration_ms INTEGER NOT NULL DEFAULT 0,
        provider TEXT,
        error_class TEXT,
        at TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_telemetry_events_id ON telemetry_events(id);
    CREATE TABLE IF NOT EXISTS telemetry_meta(
        key TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );",
    )?;
    Ok(())
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Storage {
    /// The random install id, made on first use. It is linked to no account.
    pub fn telemetry_install_id(&self) -> Result<String, StorageError> {
        if let Some(id) = self.telemetry_meta(META_INSTALL_ID)? {
            if !id.is_empty() {
                return Ok(id);
            }
        }
        self.telemetry_reset_install_id()
    }

    /// Makes a new install id. Queued events are kept and go under the new id.
    pub fn telemetry_reset_install_id(&self) -> Result<String, StorageError> {
        let id = Uuid::new_v4().to_string();
        self.telemetry_set_meta(META_INSTALL_ID, Some(&id))?;
        Ok(id)
    }

    pub fn telemetry_meta(&self, key: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT value FROM telemetry_meta WHERE key=?1", [key], |row| row.get(0)).optional()?)
    }

    pub fn telemetry_set_meta(&self, key: &str, value: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        match value {
            Some(value) => {
                c.execute("INSERT INTO telemetry_meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value])?;
            }
            None => {
                c.execute("DELETE FROM telemetry_meta WHERE key=?1", [key])?;
            }
        }
        Ok(())
    }

    /// Queues one event, dropping the oldest rows past the cap. Every argument is
    /// a code or a number; the caller has already held `name` and `error_class`
    /// to their allowlists.
    pub fn telemetry_enqueue(&self, name: &str, outcome: &str, duration_ms: i64, provider: Option<&str>, error_class: Option<&str>) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction()?;
        tx.execute(
            "INSERT INTO telemetry_events(name,outcome,duration_ms,provider,error_class,at) VALUES(?1,?2,?3,?4,?5,?6)",
            params![name, outcome, duration_ms.max(0), provider, error_class, now()],
        )?;
        tx.execute(
            "DELETE FROM telemetry_events WHERE id NOT IN (SELECT id FROM telemetry_events ORDER BY id DESC LIMIT ?1)",
            [TELEMETRY_QUEUE_LIMIT],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The oldest events, in the order they would be sent.
    pub fn telemetry_queue(&self, limit: i64) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut statement = c.prepare(
            "SELECT id,name,outcome,duration_ms,provider,error_class,at FROM telemetry_events ORDER BY id LIMIT ?1",
        )?;
        let rows = statement
            .query_map([limit.clamp(0, TELEMETRY_QUEUE_LIMIT)], |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "name": row.get::<_, String>(1)?,
                    "outcome": row.get::<_, String>(2)?,
                    "durationMs": row.get::<_, i64>(3)?,
                    "provider": row.get::<_, Option<String>>(4)?,
                    "errorClass": row.get::<_, Option<String>>(5)?,
                    "at": row.get::<_, String>(6)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn telemetry_count(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COUNT(*) FROM telemetry_events", [], |row| row.get(0))?)
    }

    pub fn telemetry_oldest_at(&self) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT MIN(at) FROM telemetry_events", [], |row| row.get(0)).optional()?.flatten())
    }

    pub fn telemetry_clear(&self) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("DELETE FROM telemetry_events", [])?;
        Ok(())
    }

    /// Removes exactly the rows the endpoint accepted.
    pub fn telemetry_delete(&self, ids: &[i64]) -> Result<(), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM telemetry_events WHERE id=?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_install_id_is_random_resettable_and_not_a_setting() {
        let storage = Storage::open_in_memory().unwrap();
        let first = storage.telemetry_install_id().unwrap();
        assert_eq!(first.len(), 36, "{first}");
        assert_eq!(storage.telemetry_install_id().unwrap(), first, "the id is stable");
        let second = storage.telemetry_reset_install_id().unwrap();
        assert_ne!(first, second);
        assert_eq!(storage.telemetry_install_id().unwrap(), second);
        assert!(!storage.settings().unwrap().to_string().contains(&second), "the id is not a setting");
    }

    #[test]
    fn the_queue_is_bounded_and_oldest_first() {
        let storage = Storage::open_in_memory().unwrap();
        for index in 0..(TELEMETRY_QUEUE_LIMIT + 3) {
            storage.telemetry_enqueue(&format!("mcp.tool_{index}"), "ok", index, None, None).unwrap();
        }
        assert_eq!(storage.telemetry_count().unwrap(), TELEMETRY_QUEUE_LIMIT);
        let first = storage.telemetry_queue(1).unwrap();
        assert_eq!(first[0]["name"], "mcp.tool_3", "the oldest three were dropped: {first:?}");
        storage.telemetry_clear().unwrap();
        assert_eq!(storage.telemetry_count().unwrap(), 0);
    }
}
