//! Default agents (28 November 2026): one bot per usable coding agent, for
//! Professional mode.
//!
//! The window asks the daemon for them with `agent.ensureDefaults`; the daemon
//! never learns which mode the window is in. Two markers keep the call
//! idempotent and the owner's delete final:
//!
//! - `agents.default_for` is the runtime id the bot is the default for. It is set
//!   once, when the default is made, and no edit (`agent.update`) writes it, so a
//!   renamed or edited default is still recognised and never duplicated. The
//!   daemon may instead adopt a bot the owner already had (`agent_claim_default`),
//!   which sets the same marker and creates nothing.
//! - `agent_default_tombstones` remembers the coding agent whose default the
//!   owner deleted. It is keyed by **provider**, not runtime id: an installed CLI
//!   that moves or updates gets a new runtime id, and the delete must still
//!   stick. It is written inside `agent_purge`'s own transaction, because a
//!   purged bot leaves no row to hold the marker.
//!
//! Additive and idempotent, like every other `ensure_*` schema.

use super::{params, Connection, Storage, StorageError, Transaction};
use rusqlite::OptionalExtension;
use serde_json::Value;

/// Longest accepted `defaultFor` runtime id, in characters.
pub(super) const MAX_DEFAULT_FOR_CHARS: usize = 64;

pub(super) fn ensure_schema(c: &Connection) -> Result<(), StorageError> {
    let has: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='default_for')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        c.execute("ALTER TABLE agents ADD COLUMN default_for TEXT", [])?;
    }
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS agent_default_tombstones(
            provider TEXT PRIMARY KEY NOT NULL,
            runtime_id TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        -- One bot per runtime id is the default, and the marker is a runtime id,
        -- so two rows can never answer for it.
        CREATE UNIQUE INDEX IF NOT EXISTS agents_default_for_unique
            ON agents(default_for) WHERE default_for IS NOT NULL;",
    )?;
    Ok(())
}

/// A marker is a runtime id, or null/absent for an ordinary bot.
pub(super) fn default_for_is_valid(value: &Value) -> bool {
    value.is_null()
        || value
            .as_str()
            .is_some_and(|id| !id.is_empty() && id.chars().count() <= MAX_DEFAULT_FOR_CHARS)
}

/// Whether another bot already holds this runtime id's marker.
pub(super) fn runtime_taken(
    tx: &Transaction<'_>,
    runtime_id: &str,
    except: Option<&str>,
) -> Result<bool, StorageError> {
    Ok(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM agents WHERE default_for=?1 AND (?2 IS NULL OR id<>?2))",
        params![runtime_id, except],
        |r| r.get(0),
    )?)
}

/// Records the tombstone of a default bot that is being purged, inside
/// `agent_purge`'s own transaction and before the row goes. A bot that is not a
/// default, or whose runtime row has gone, records nothing.
pub(super) fn tombstone_on_purge(
    tx: &Transaction<'_>,
    agent_id: &str,
    now: &str,
) -> Result<(), StorageError> {
    tx.execute(
        "INSERT OR IGNORE INTO agent_default_tombstones(provider,runtime_id,created_at)
         SELECT r.provider, a.default_for, ?2 FROM agents a JOIN runtimes r ON r.id=a.default_for WHERE a.id=?1",
        params![agent_id, now],
    )?;
    Ok(())
}

impl Storage {
    /// The providers whose default bot the owner deleted, alphabetically. The
    /// daemon creates no default for one of these, ever.
    pub fn agent_default_tombstones(&self) -> Result<Vec<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT provider FROM agent_default_tombstones ORDER BY provider")?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// The default bot for one runtime id, active or archived, or `None`. The
    /// first one by creation time, so two markers for one runtime have one answer.
    pub fn agent_default_for(&self, runtime_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let id: Option<String> = c
            .query_row(
                "SELECT id FROM agents WHERE default_for=?1 ORDER BY created_at, id LIMIT 1",
                [runtime_id],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => Ok(Some(super::agent_read(&c, &id)?)),
            None => Ok(None),
        }
    }

    /// Makes an existing bot its coding agent's default bot. The daemon calls
    /// this when the owner already has a bot on that runtime, so a team made
    /// before Professional mode is adopted instead of duplicated. A manager is
    /// never a default, and a runtime whose marker another bot holds is refused
    /// rather than moved: the caller asks once per coding agent.
    pub fn agent_claim_default(
        &self,
        agent_id: &str,
        runtime_id: &str,
    ) -> Result<(Value, Vec<Value>), StorageError> {
        super::validate_agent_id(agent_id)?;
        if runtime_id.is_empty() || runtime_id.chars().count() > MAX_DEFAULT_FOR_CHARS {
            return Err(StorageError::InvalidAgent);
        }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(super::TransactionBehavior::Immediate)?;
        let old = super::agent_read(&tx, agent_id)?;
        if old["defaultFor"].as_str() == Some(runtime_id) {
            tx.commit()?;
            return Ok((old, vec![]));
        }
        if old["systemRole"].as_str() == Some("manager") {
            return Err(StorageError::AgentConflict);
        }
        if runtime_taken(&tx, runtime_id, Some(agent_id))? {
            return Err(StorageError::AgentConflict);
        }
        if !super::runtime_exists(&tx, runtime_id)? {
            return Err(StorageError::AgentNotFound);
        }
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        tx.execute(
            "UPDATE agents SET default_for=?2,updated_at=?3 WHERE id=?1",
            params![agent_id, runtime_id, now],
        )?;
        let agent = super::agent_read(&tx, agent_id)?;
        let event = super::push_agent_event(&tx, "updated", &agent)?;
        tx.commit()?;
        Ok((agent, vec![event]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A default bot's marker survives an edit, and its purge records a tombstone
    /// keyed by the coding agent, so the default is never made again.
    #[test]
    fn a_purged_default_leaves_a_tombstone_one_edit_does_not() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-claude", "provider": "claude", "status": "online"})).unwrap();
        let (agent, _) = db
            .agent_create(&json!({"name": "Claude Code", "runtimeId": "rt-claude", "defaultFor": "rt-claude"}))
            .unwrap();
        let id = agent["id"].as_str().unwrap();
        assert_eq!(agent["defaultFor"], "rt-claude");
        // An edit never moves the marker, so the default is still recognised.
        let (renamed, _) = db.agent_update(id, &json!({"name": "Claude Code 2"})).unwrap();
        assert_eq!(renamed["defaultFor"], "rt-claude");
        assert_eq!(db.agent_default_for("rt-claude").unwrap().unwrap()["id"], id);
        // Archiving keeps the row, so the marker still answers for it.
        db.agent_archive(id).unwrap();
        assert!(db.agent_default_for("rt-claude").unwrap().is_some());
        assert!(db.agent_default_tombstones().unwrap().is_empty());
        // A purge removes the row, so the tombstone is what keeps it deleted.
        db.agent_purge(id).unwrap();
        assert!(db.agent_default_for("rt-claude").unwrap().is_none());
        assert_eq!(db.agent_default_tombstones().unwrap(), vec!["claude".to_owned()]);
    }

    /// A bot that is not a default records no tombstone when purged.
    #[test]
    fn an_ordinary_bot_leaves_no_tombstone() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-codex", "provider": "codex", "status": "online"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name": "Helper", "runtimeId": "rt-codex"})).unwrap();
        db.agent_purge(agent["id"].as_str().unwrap()).unwrap();
        assert!(db.agent_default_tombstones().unwrap().is_empty());
    }

    #[test]
    fn a_marker_must_be_a_short_runtime_id() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-codex", "provider": "codex", "status": "online"})).unwrap();
        for bad in [json!(""), json!(7), json!("x".repeat(MAX_DEFAULT_FOR_CHARS + 1))] {
            let created = db.agent_create(&json!({"name": "Odd", "runtimeId": "rt-codex", "defaultFor": bad}));
            assert!(matches!(created, Err(StorageError::InvalidAgent)), "{bad}");
        }
        assert!(db.agent_create(&json!({"name": "Fine", "runtimeId": "rt-codex", "defaultFor": "rt-codex"})).is_ok());
    }

    /// One bot per runtime answers for it: a second default for the same runtime
    /// is a conflict, whether it is created or claimed.
    #[test]
    fn a_runtime_has_one_default_bot() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-codex", "provider": "codex", "status": "online"})).unwrap();
        let (first, _) = db.agent_create(&json!({"name": "Codex", "runtimeId": "rt-codex", "defaultFor": "rt-codex"})).unwrap();
        let second = db.agent_create(&json!({"name": "Codex 2", "runtimeId": "rt-codex", "defaultFor": "rt-codex"}));
        assert!(matches!(second, Err(StorageError::AgentConflict)), "a second created default is refused");
        assert_eq!(db.agent_default_for("rt-codex").unwrap().unwrap()["id"], first["id"]);
        // Claiming a bot that is not the default is refused while the marker is held.
        let (other, _) = db.agent_create(&json!({"name": "Helper", "runtimeId": "rt-codex"})).unwrap();
        let claimed = db.agent_claim_default(other["id"].as_str().unwrap(), "rt-codex");
        assert!(matches!(claimed, Err(StorageError::AgentConflict)), "a claim cannot take another bot's marker");
        assert!(db.agent_claim_default(first["id"].as_str().unwrap(), "rt-codex").is_ok(), "the holder asks again and nothing moves");
    }

    /// Adopting an existing bot makes it the default once, and announces it.
    #[test]
    fn claiming_an_existing_bot_marks_it_and_says_so() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-opencode", "provider": "opencode", "status": "online"})).unwrap();
        let (agent, _) = db.agent_create(&json!({"name": "Reviewer", "runtimeId": "rt-opencode"})).unwrap();
        let id = agent["id"].as_str().unwrap();
        assert!(agent["defaultFor"].is_null());
        let (claimed, events) = db.agent_claim_default(id, "rt-opencode").unwrap();
        assert_eq!(claimed["defaultFor"], "rt-opencode");
        assert_eq!(events.len(), 1, "the window is told the bot changed");
        assert_eq!(events[0]["type"], "agent.changed");
        assert_eq!(db.agent_default_for("rt-opencode").unwrap().unwrap()["id"], id);
        // The same claim again changes nothing and sends nothing.
        let (again, events) = db.agent_claim_default(id, "rt-opencode").unwrap();
        assert_eq!(again["defaultFor"], "rt-opencode");
        assert!(events.is_empty());
        // A marker naming a runtime this machine does not have is refused.
        assert!(matches!(db.agent_claim_default(id, "rt-gone"), Err(StorageError::AgentNotFound)));
    }

    /// The manager is never a default bot.
    #[test]
    fn the_manager_is_never_a_default() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-claude", "provider": "claude", "status": "online"})).unwrap();
        let (boss, _) = db.agent_create(&json!({"name": "CEO", "runtimeId": "rt-claude", "systemRole": "manager"})).unwrap();
        assert!(matches!(db.agent_claim_default(boss["id"].as_str().unwrap(), "rt-claude"), Err(StorageError::AgentConflict)));
    }
}
