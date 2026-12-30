//! Phase 4 storage, Gogo's lane: a project's repository identity (section 3) and, later, an
//! imported conversation (section 5). Sona's `machine_links` table lives in `phase4.rs`.
//!
//! The two overrides only the owner may set through their own methods live here too: the trusted
//! `.retinue.json` hash and the project's icon, neither reachable through `project.update`.
//!
//! A repository identity is derived, not the owner's: it is read from the project's folder when the
//! project is created, updated or cloned, and once at startup, so `project.list` never runs git. It
//! holds a host and a path only — never a user, a password or a token — and it is the one project
//! field that crosses to another machine.

use super::{params, project_rows, push_team_event, validate_lanes, validate_project_icon, Connection, OptionalExtension, SecondsFormat, Storage, StorageError, TransactionBehavior, Utc};
use serde_json::{json, Value};

/// Additive and idempotent, like every other `ensure_*` schema.
pub(super) fn ensure_phase4_sessions_schema(c: &Connection) -> Result<(), StorageError> {
    let has_repo_identity: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('projects') WHERE name='repo_identity')", [], |r| r.get(0))?;
    if !has_repo_identity { c.execute("ALTER TABLE projects ADD COLUMN repo_identity TEXT", [])?; }
    Ok(())
}

impl Storage {
    /// Store the repository identity read from the project's folder; `None` clears it. No event and
    /// no `updated_at`: it follows the folder rather than being an owner edit.
    pub fn project_set_repo_identity(&self, id: &str, identity: Option<&str>) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute("UPDATE projects SET repo_identity=?2 WHERE id=?1", params![id, identity])?;
        Ok(())
    }
    /// Insert a conversation taken from another machine under its own id. Coming back to a machine
    /// that already has the row updates it instead — its own `created_at` and every message it has are
    /// kept, and its provider session is cleared so the provider starts a fresh context. One
    /// transaction: a refused row inserts nothing.
    pub fn session_import(&self, row: &Value) -> Result<(), StorageError> {
        let id = row["id"].as_str().map(str::trim).filter(|id| !id.is_empty() && id.chars().count() <= 200).ok_or(StorageError::InvalidAgent)?;
        let provider = row["provider"].as_str().map(str::trim).filter(|provider| !provider.is_empty() && provider.chars().count() <= 40).ok_or(StorageError::InvalidAgent)?;
        let runtime_id = row["runtimeId"].as_str().map(str::trim).filter(|runtime| !runtime.is_empty() && runtime.chars().count() <= 200).ok_or(StorageError::InvalidAgent)?;
        let title = row["title"].as_str().unwrap_or("").trim();
        let title: String = title.chars().take(500).collect();
        let project = row["projectPath"].as_str().unwrap_or("");
        let state = row["state"].as_str().filter(|state| ["idle", "starting", "completed", "failed"].contains(state)).unwrap_or("idle");
        let link = row.get("link").filter(|link| link.is_object()).cloned().ok_or(StorageError::InvalidAgent)?;
        let agent = row["agentId"].as_str().filter(|agent| !agent.is_empty());
        let created = row["createdAt"].as_str().map(str::trim).filter(|created| !created.is_empty()).unwrap_or("").to_owned();
        let created = if created.is_empty() { Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true) } else { created };
        let mut data = row.get("data").filter(|data| data.is_object()).cloned().unwrap_or_else(|| json!({}));
        data["link"] = link;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(agent) = agent {
            let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM agents WHERE id=?1 AND archived=0)", [agent], |r| r.get(0))?;
            if !exists { return Err(StorageError::AgentNotFound); }
        }
        tx.execute(
            "INSERT INTO sessions(id,runtime_id,provider,project_path,title,state,created_at,updated_at,agent_id,provider_session_id,resumable,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,NULL,0,?10)
             ON CONFLICT(id) DO UPDATE SET runtime_id=excluded.runtime_id,provider=excluded.provider,project_path=excluded.project_path,title=excluded.title,state=excluded.state,agent_id=excluded.agent_id,provider_session_id=NULL,resumable=0,data=excluded.data,updated_at=excluded.updated_at",
            params![id, runtime_id, provider, project, title, state, created, now, agent, data.to_string()],
        )?;
        tx.commit()?;
        Ok(())
    }
    /// Copy the conversation text of `source` into the new conversation `target`, in order and under new
    /// ids: everything up to `until`, which is itself copied only when it is the agent's. Attached files
    /// stay with the original, which deletes them when it goes; how many were left is returned.
    pub fn session_copy_messages(&self, source: &str, target: &str, until: Option<&str>) -> Result<(usize, usize), StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let last: i64 = match until {
            None => i64::MAX,
            Some(id) => {
                let (role, sequence): (String, i64) = tx.query_row("SELECT role,sequence FROM messages WHERE session_id=?1 AND id=?2", params![source, id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?.ok_or(StorageError::AgentNotFound)?;
                if role == "user" { sequence - 1 } else { sequence }
            }
        };
        let full = crate::streaming::CONTENT_BARE;
        let copied_where = format!("session_id=?1 AND sequence<=?2 AND role IN ('user','assistant') AND trim({full})<>''");
        let files: i64 = tx.query_row(&format!("SELECT COALESCE(SUM(json_array_length(data,'$.attachments')),0) FROM messages WHERE {copied_where}"), params![source, last], |r| r.get(0))?;
        let copied = tx.execute(
            &format!("INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at,data) SELECT ?3||':'||sequence,?3,NULL,row_number() OVER (ORDER BY sequence),role,{full},created_at,'{{}}' FROM messages WHERE {copied_where}"),
            params![source, last, target],
        )?;
        tx.commit()?;
        Ok((copied, usize::try_from(files).unwrap_or(0)))
    }
    /// Insert the messages that came with an imported conversation, in one transaction: a message id
    /// that is already here is skipped, the rest take the next sequence numbers in the order given and
    /// keep their own `created_at`. A refused message leaves nothing behind.
    pub fn session_import_messages(&self, session_id: &str, messages: &Value) -> Result<Value, StorageError> {
        let messages = messages.as_array().ok_or(StorageError::InvalidAgent)?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let mut sequence: i64 = tx.query_row("SELECT COALESCE(MAX(sequence),0) FROM messages WHERE session_id=?1", [session_id], |r| r.get(0))?;
        let (mut inserted, mut skipped) = (0usize, 0usize);
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        for message in messages {
            let id = message["id"].as_str().map(str::trim).filter(|id| !id.is_empty() && id.chars().count() <= 200).ok_or(StorageError::InvalidAgent)?;
            let role = message["role"].as_str().filter(|role| ["user", "assistant", "notice"].contains(role)).ok_or(StorageError::InvalidAgent)?;
            let content = message["content"].as_str().ok_or(StorageError::InvalidAgent)?;
            let created = message["createdAt"].as_str().map(str::trim).filter(|created| !created.is_empty()).map(str::to_owned).unwrap_or_else(|| now.clone());
            let here: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE id=?1)", [id], |r| r.get(0))?;
            if here { skipped += 1; continue; }
            // 29 December 2026 (lane C): a handoff message carries its safe meta
            // allow-list (kind and who sent it). Older peers send none.
            let data = match message.get("meta").and_then(Value::as_object) {
                Some(meta) if !meta.is_empty() => json!({"meta": Value::Object(meta.clone())}).to_string(),
                _ => "{}".to_owned(),
            };
            sequence += 1;
            tx.execute(
                "INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at,data) VALUES(?1,?2,NULL,?3,?4,?5,?6,?7)",
                params![id, session_id, sequence, role, content, created, data],
            )?;
            inserted += 1;
        }
        tx.commit()?;
        Ok(json!({"inserted": inserted, "skipped": skipped}))
    }
    /// The one way the `.retinue.json` the owner trusted changes: `Some(hash)` trusts that content,
    /// `None` withdraws it. It is not reachable through `project.update`, whose overrides validator
    /// refuses the key, so trust can only come from `project.sharedSettings.trust` and `.write`.
    pub fn project_set_trusted_shared_hash(&self, id: &str, hash: Option<&str>) -> Result<(Value, Vec<Value>), StorageError> {
        if hash.is_some_and(|hash| hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        match hash {
            Some(hash) => tx.execute("UPDATE projects SET overrides_json=json_set(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.trustedSharedHash',?2),updated_at=?3 WHERE id=?1", params![id, hash, now])?,
            None => tx.execute("UPDATE projects SET overrides_json=json_remove(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.trustedSharedHash'),updated_at=?2 WHERE id=?1", params![id, now])?,
        };
        let project = project_rows(&tx)?.into_iter().find(|project| project["id"] == id).ok_or(StorageError::AgentNotFound)?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"updated","project":project}))?;
        tx.commit()?;
        Ok((project, vec![event]))
    }
    /// The project's own icon, stored in its overrides: `Some(icon)` sets it and `None` clears it. It
    /// is not reachable through `project.update`, whose overrides validator refuses the key, so the
    /// icon can only come from `project.icon.set`. A settings save keeps what is stored here.
    pub fn project_set_icon(&self, id: &str, icon: Option<&Value>) -> Result<(Value, Vec<Value>), StorageError> {
        let icon = icon.map(validate_project_icon).transpose()?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        match icon {
            Some(icon) => tx.execute("UPDATE projects SET overrides_json=json_set(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.icon',json(?2)),updated_at=?3 WHERE id=?1", params![id, icon.to_string(), now])?,
            None => tx.execute("UPDATE projects SET overrides_json=json_remove(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.icon'),updated_at=?2 WHERE id=?1", params![id, now])?,
        };
        let project = project_rows(&tx)?.into_iter().find(|project| project["id"] == id).ok_or(StorageError::AgentNotFound)?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"updated","project":project}))?;
        tx.commit()?;
        Ok((project, vec![event]))
    }
    /// This project's lane presets, stored in its overrides: `Some(lanes)` overrides
    /// the global `orchestrator.lanes` list for this project and `None` goes back to
    /// it. Stored-only like the icon, so `project.update` never sets or clears it and
    /// `orchestrator.lanes.set` is the one writer.
    pub fn project_set_lanes(&self, id: &str, lanes: Option<&Value>) -> Result<(Value, Vec<Value>), StorageError> {
        let lanes = lanes.map(validate_lanes).transpose()?;
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        match lanes {
            Some(lanes) => tx.execute("UPDATE projects SET overrides_json=json_set(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.lanes',json(?2)),updated_at=?3 WHERE id=?1", params![id, lanes.to_string(), now])?,
            None => tx.execute("UPDATE projects SET overrides_json=json_remove(CASE WHEN json_valid(overrides_json) THEN overrides_json ELSE '{}' END,'$.lanes'),updated_at=?2 WHERE id=?1", params![id, now])?,
        };
        let project = project_rows(&tx)?.into_iter().find(|project| project["id"] == id).ok_or(StorageError::AgentNotFound)?;
        let event = push_team_event(&tx, "project.changed", &json!({"action":"updated","project":project}))?;
        tx.commit()?;
        Ok((project, vec![event]))
    }
}
