//! Phase 8 storage: sub-bots.
//!
//! A sub-bot is a hidden `agents` row with a `parent_agent_id`. It is created in
//! one transaction with its parent's look and instructions already applied by the
//! caller, and its `name_key` carries the row id, so two parents' "helper 1" never
//! collide on the global unique-name index while the visible name stays plain.

use super::{
    agent_read, insert_agent, params, push_agent_event, Connection, SecondsFormat, Storage, StorageError,
    OptionalExtension, TransactionBehavior, Utc,
};
use serde_json::Value;

/// Additive and idempotent, like every other `ensure_*` schema.
pub(super) fn ensure_phase8_schema(c: &Connection) -> Result<(), StorageError> {
    let has: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('agents') WHERE name='parent_agent_id')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        c.execute_batch("ALTER TABLE agents ADD COLUMN parent_agent_id TEXT")?;
    }
    c.execute_batch("CREATE INDEX IF NOT EXISTS idx_agents_parent ON agents(parent_agent_id) WHERE parent_agent_id IS NOT NULL;")?;
    Ok(())
}

/// Reads the agent rows for `ids`, skipping any row that vanished before it
/// could be read (for example after a concurrent purge).
fn read_surviving_agents(c: &Connection, ids: &[String]) -> Result<Vec<Value>, StorageError> {
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match agent_read(c, id) {
            Ok(agent) => out.push(agent),
            Err(StorageError::AgentNotFound) => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(out)
}

impl Storage {
    /// Creates a hidden sub-bot of `parent_id`. `input` is an ordinary agent
    /// create body (name, runtimeId, model, thinking, approvalMode, instructions,
    /// color, look, role, accountId).
    pub fn subbot_create(&self, parent_id: &str, input: &Value) -> Result<(Value, Vec<Value>), StorageError> {
        super::validate_agent_fields(input, true)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let parent = agent_read(&tx, parent_id)?;
        // No depth: a sub-bot never has sub-bots, and the Manager never does.
        if !parent["parentAgentId"].is_null() || parent["archived"] == true { return Err(StorageError::AgentConflict); }
        let runtime = input["runtimeId"].as_str().unwrap_or("");
        if !super::runtime_exists(&tx, runtime)? { return Err(StorageError::AgentNotFound); }
        let id = super::Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let name = input["name"].as_str().unwrap_or("").trim().to_owned();
        let key = format!("{}\u{1f}{id}", name.to_lowercase());
        // Sub-bots never join a roster, but the table wants a unique order per
        // runtime. They count up from two billion, far above any bot a person can
        // see, and every query that places a visible bot leaves them out.
        let pos: i64 = tx.query_row("SELECT COALESCE(MAX(sort_order),1999999999)+1 FROM agents WHERE runtime_id=?1 AND parent_agent_id IS NOT NULL", [runtime], |r| r.get(0))?;
        insert_agent(&tx, &id, input, &name, &key, pos, &now)?;
        tx.execute("UPDATE agents SET hidden=1,parent_agent_id=?2 WHERE id=?1", params![id, parent_id])?;
        let agent = agent_read(&tx, &id)?;
        let event = push_agent_event(&tx, "created", &agent)?;
        tx.commit()?;
        Ok((agent, vec![event]))
    }

    /// Every sub-bot row of one parent (or of any parent), archived ones included.
    pub fn subbot_agents(&self, parent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let ids: Vec<String> = {
                let mut q = c.prepare("SELECT id FROM agents WHERE parent_agent_id IS NOT NULL AND (?1 IS NULL OR parent_agent_id=?1) ORDER BY created_at,id")?;
                let rows = q.query_map([parent_id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
                rows
            };
            read_surviving_agents(c, &ids)
        })
    }

    /// Archives every live sub-bot of a parent. Returns the rows and their events.
    pub fn subbot_archive_all(&self, parent_id: &str) -> Result<(Vec<Value>, Vec<Value>), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids: Vec<String> = {
            let mut q = tx.prepare("SELECT id FROM agents WHERE parent_agent_id=?1 AND archived=0")?;
            let rows = q.query_map([parent_id], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
            rows
        };
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let (mut agents, mut events) = (Vec::new(), Vec::new());
        for id in ids {
            tx.execute("UPDATE agents SET archived=1,updated_at=?2 WHERE id=?1", params![id, now])?;
            let agent = agent_read(&tx, &id)?;
            events.push(push_agent_event(&tx, "archived", &agent)?);
            agents.push(agent);
        }
        tx.commit()?;
        Ok((agents, events))
    }

    /// Every assignment whose target is a sub-bot of `parent_id`, oldest first.
    pub fn subbot_delegations(&self, parent_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        super::delegation_list(
            &c,
            &format!("SELECT json_object({}) FROM delegations WHERE target_agent_id IN (SELECT id FROM agents WHERE parent_agent_id=?1) ORDER BY created_at,rowid", super::DELEGATION_COLUMNS),
            parent_id,
        )
    }

    /// The title of the tool a conversation is running right now, if any.
    pub fn running_tool_title(&self, session_id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let title: Option<Option<String>> = c
            .query_row(
                "SELECT json_extract(data,'$.title') FROM tool_calls WHERE session_id=?1 AND state='running' ORDER BY rowid DESC LIMIT 1",
                [session_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(title.flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };

    #[test]
    fn subbot_agents_skips_purged_ids_and_tolerates_concurrent_purge() {
        let dir = std::env::temp_dir().join(format!("retinue-subbot-purge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        let db = Arc::new(Storage::open(&path).unwrap());
        db.upsert_runtime(&json!({"id":"rt-8","provider":"codex","status":"offline"})).unwrap();
        let (parent, _) = db.agent_create(&json!({"name":"Lead","runtimeId":"rt-8"})).unwrap();
        let parent_id = parent["id"].as_str().unwrap().to_owned();

        // Direct check: missing/purged IDs in the list are skipped without failing.
        let (survivor, _) = db.subbot_create(&parent_id, &json!({"name":"Survivor","runtimeId":"rt-8"})).unwrap();
        let survivor_id = survivor["id"].as_str().unwrap().to_owned();
        let (gone, _) = db.subbot_create(&parent_id, &json!({"name":"Gone","runtimeId":"rt-8"})).unwrap();
        let gone_id = gone["id"].as_str().unwrap().to_owned();
        db.agent_purge(&gone_id).unwrap();
        {
            let c = db.conn.lock().unwrap();
            let listed = read_surviving_agents(&c, &[gone_id, survivor_id.clone()]).unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0]["id"], survivor_id.as_str());
        }

        // Concurrent check: listing sub-bots while another thread creates and purges them never fails.
        let stop = Arc::new(AtomicBool::new(false));
        let reader_db = Arc::clone(&db);
        let reader_stop = Arc::clone(&stop);
        let reader_parent = parent_id.clone();
        let reader = std::thread::spawn(move || {
            let mut reads = 0usize;
            while !reader_stop.load(Ordering::Relaxed) || reads < 5 {
                let by_parent = reader_db.subbot_agents(Some(&reader_parent)).unwrap();
                assert!(by_parent.iter().any(|row| row["id"] == survivor_id.as_str()));
                let all = reader_db.subbot_agents(None).unwrap();
                assert!(all.iter().any(|row| row["id"] == survivor_id.as_str()));
                reads += 1;
            }
        });

        for index in 0..20 {
            let (child, _) = db
                .subbot_create(&parent_id, &json!({"name": format!("Helper {index}"), "runtimeId": "rt-8"}))
                .unwrap();
            let child_id = child["id"].as_str().unwrap();
            db.agent_purge(child_id).unwrap();
        }
        stop.store(true, Ordering::Relaxed);
        reader.join().unwrap();

        let remaining = db.subbot_agents(Some(&parent_id)).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0]["name"], "Survivor");
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
