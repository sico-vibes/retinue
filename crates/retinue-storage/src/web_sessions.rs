//! Retinue Web sessions (28 November 2026): a browser signed in by a one-time
//! link, on this computer's loopback listener.
//!
//! A row holds the session id, the SHA-256 of the cookie token (never the
//! token), and the name the browser's User-Agent gave. It is a separate table
//! from `remote_devices` on purpose: a web session is the owner's own window in
//! another container, not a paired device, and Remote's screens, its tier table
//! and its activity ledger must keep meaning what they mean.
//!
//! Additive and idempotent, like every other `ensure_*` schema.

use super::{params, Connection, Storage, StorageError};
use serde_json::{json, Value};

pub(super) fn ensure_web_sessions_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS web_sessions(
            id TEXT PRIMARY KEY NOT NULL,
            token_sha256 TEXT NOT NULL UNIQUE,
            name TEXT NOT NULL,
            created_at TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            revoked_at TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_web_sessions_last_seen ON web_sessions(last_seen_at);",
    )?;
    Ok(())
}

fn row(value: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": value.get::<_, String>(0)?,
        "name": value.get::<_, String>(1)?,
        "createdAt": value.get::<_, String>(2)?,
        "lastSeenAt": value.get::<_, String>(3)?,
        "revokedAt": value.get::<_, Option<String>>(4)?,
    }))
}
impl Storage {
    pub fn web_session_create(&self, id: &str, token_sha256: &str, name: &str, now: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO web_sessions(id,token_sha256,name,created_at,last_seen_at) VALUES(?1,?2,?3,?4,?4)",
            params![id, token_sha256, name, now],
        )?;
        let mut q = c.prepare("SELECT id,name,created_at,last_seen_at,revoked_at FROM web_sessions WHERE id=?1")?;
        Ok(q.query_row(params![id], row)?)
    }

    /// The row for a cookie token's hash, or `None` when unknown. A revoked row
    /// is still returned, so the caller can answer `device_revoked` rather than
    /// pretending the session never existed.
    pub fn web_session_by_hash(&self, token_sha256: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT id,name,created_at,last_seen_at,revoked_at, token_sha256 FROM web_sessions WHERE token_sha256=?1")?;
        let mut rows = q.query_map(params![token_sha256], |value| {
            let mut row = row(value)?;
            row["tokenSha256"] = json!(value.get::<_, String>(5)?);
            Ok(row)
        })?;
        match rows.next() {
            Some(value) => Ok(Some(value?)),
            None => Ok(None),
        }
    }

    pub fn web_session_touch(&self, id: &str, now: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE web_sessions SET last_seen_at=?2 WHERE id=?1", params![id, now])?;
        Ok(())
    }

    /// Every live session, newest first, without its token hash.
    pub fn web_session_list(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(
            "SELECT id,name,created_at,last_seen_at,revoked_at FROM web_sessions WHERE revoked_at IS NULL ORDER BY last_seen_at DESC",
        )?;
        let rows = q.query_map([], row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// `true` when a live row was revoked by this call.
    pub fn web_session_revoke(&self, id: &str, now: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let changed = c.execute(
            "UPDATE web_sessions SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL",
            params![id, now],
        )?;
        Ok(changed > 0)
    }

    pub fn web_session_revoke_all(&self, now: &str) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE web_sessions SET revoked_at=?1 WHERE revoked_at IS NULL", params![now])?;
        Ok(())
    }

    /// Drop rows nobody can use: revoked ones older than `revoked_before`, and
    /// live ones untouched since `idle_before`. Called when the listener starts.
    pub fn web_session_prune(&self, idle_before: &str, revoked_before: &str) -> Result<usize, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let removed = c.execute(
            "DELETE FROM web_sessions WHERE (revoked_at IS NOT NULL AND revoked_at < ?2) OR (revoked_at IS NULL AND last_seen_at < ?1)",
            params![idle_before, revoked_before],
        )?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_created_found_touched_and_revoked() {
        let storage = Storage::open_in_memory().unwrap();
        let created = storage.web_session_create("wss_1", "digest-1", "Chrome", "2026-11-28T10:00:00.000Z").unwrap();
        assert_eq!(created["id"], "wss_1");
        assert_eq!(created["name"], "Chrome");
        assert!(created["revokedAt"].is_null());
        assert_eq!(created["lastSeenAt"], "2026-11-28T10:00:00.000Z");

        let found = storage.web_session_by_hash("digest-1").unwrap().expect("the row");
        assert_eq!(found["id"], "wss_1");
        assert_eq!(found["tokenSha256"], "digest-1", "the digest is returned for the constant-time confirm");
        assert!(storage.web_session_by_hash("other").unwrap().is_none());

        storage.web_session_touch("wss_1", "2026-11-28T11:00:00.000Z").unwrap();
        let live = storage.web_session_list().unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0]["lastSeenAt"], "2026-11-28T11:00:00.000Z");
        assert!(live[0].get("tokenSha256").is_none(), "the list never carries a digest");

        assert!(storage.web_session_revoke("wss_1", "2026-11-28T12:00:00.000Z").unwrap());
        assert!(!storage.web_session_revoke("wss_1", "2026-11-28T12:30:00.000Z").unwrap(), "revoking twice is a no-op");
        assert!(storage.web_session_list().unwrap().is_empty(), "a revoked session is not listed");
        let revoked = storage.web_session_by_hash("digest-1").unwrap().unwrap();
        assert_eq!(revoked["revokedAt"], "2026-11-28T12:00:00.000Z");
    }

    #[test]
    fn the_prune_drops_only_rows_nobody_can_use() {
        let storage = Storage::open_in_memory().unwrap();
        storage.web_session_create("old-live", "a", "A", "2026-10-01T00:00:00.000Z").unwrap();
        storage.web_session_create("fresh", "b", "B", "2026-11-28T00:00:00.000Z").unwrap();
        storage.web_session_create("revoked-old", "c", "C", "2026-11-20T00:00:00.000Z").unwrap();
        storage.web_session_revoke("revoked-old", "2026-11-20T00:00:00.000Z").unwrap();
        let removed = storage.web_session_prune("2026-11-27T00:00:00.000Z", "2026-11-27T00:00:00.000Z").unwrap();
        assert_eq!(removed, 2);
        let left = storage.web_session_list().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["id"], "fresh");
        assert!(storage.web_session_by_hash("c").unwrap().is_none(), "a pruned row is gone, not merely hidden");
    }

    #[test]
    fn revoking_everything_ends_every_live_row() {
        let storage = Storage::open_in_memory().unwrap();
        storage.web_session_create("one", "a", "A", "2026-11-28T00:00:00.000Z").unwrap();
        storage.web_session_create("two", "b", "B", "2026-11-28T00:00:00.000Z").unwrap();
        storage.web_session_revoke_all("2026-11-28T01:00:00.000Z").unwrap();
        assert!(storage.web_session_list().unwrap().is_empty());
        assert!(storage.web_session_by_hash("a").unwrap().unwrap()["revokedAt"].is_string());
    }
}
