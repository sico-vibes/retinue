//! Groups storage (14 December 2026): owner-owned channels of AI employees.
//!
//! A group is its own record, not a conversation: `"groups"` holds the group, its
//! one fixed project and its lead; `group_members` is the roster (in roster order,
//! which is the order `@everyone` wakes members); `group_messages` is the single
//! visible thread, scoped by `group_id`. A member's turns run in ordinary
//! `sessions` stamped with the group's project and linked with
//! `link.kind = "group"`, so the thread only ever holds the final replies.
//!
//! `group_members.last_seen_seq` records how far a member has been shown the
//! thread; it is how the daemon finds a member's unseen messages without storing a
//! second copy of the thread anywhere.

use super::{params, Connection, OptionalExtension, SecondsFormat, Storage, StorageError, TransactionBehavior, Utc};
use rusqlite::Row;
use serde_json::{json, Value};
use uuid::Uuid;

/// Additive and idempotent, like every other `ensure_*` schema, so it runs on
/// every open after the versioned migrations.
pub(super) fn ensure_groups_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS \"groups\"(
            id TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            name_key TEXT NOT NULL,
            project_id TEXT NOT NULL,
            lead_agent_id TEXT,
            preset TEXT,
            archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE UNIQUE INDEX IF NOT EXISTS idx_groups_project_name ON \"groups\"(project_id, name_key);
        CREATE INDEX IF NOT EXISTS idx_groups_project ON \"groups\"(project_id);
        CREATE TABLE IF NOT EXISTS group_members(
            group_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            added_at TEXT NOT NULL,
            last_seen_seq INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(group_id, agent_id)
        );
        CREATE INDEX IF NOT EXISTS idx_group_members_agent ON group_members(agent_id);
        CREATE TABLE IF NOT EXISTS group_messages(
            seq INTEGER PRIMARY KEY AUTOINCREMENT,
            id TEXT NOT NULL UNIQUE,
            group_id TEXT NOT NULL,
            author_kind TEXT NOT NULL CHECK(author_kind IN ('owner','agent','system')),
            agent_id TEXT,
            text TEXT NOT NULL,
            mentions_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(mentions_json)),
            created_at TEXT NOT NULL,
            member_session_id TEXT,
            turn_id TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_group_messages_group_seq ON group_messages(group_id, seq);
        CREATE INDEX IF NOT EXISTS idx_group_messages_turn ON group_messages(member_session_id, turn_id);
        CREATE TABLE IF NOT EXISTS group_receipts(
            message_id TEXT NOT NULL,
            agent_id TEXT NOT NULL,
            group_id TEXT NOT NULL,
            state TEXT NOT NULL CHECK(state IN ('queued','working','replied','passed','failed','stopped','interrupted')),
            turn_id TEXT,
            seen_at TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY(message_id, agent_id)
        );
        CREATE INDEX IF NOT EXISTS idx_group_receipts_member ON group_receipts(group_id, agent_id, state);
        CREATE TABLE IF NOT EXISTS group_reactions(
            message_id TEXT NOT NULL,
            group_id TEXT NOT NULL,
            author_kind TEXT NOT NULL CHECK(author_kind IN ('owner','agent')),
            author_id TEXT NOT NULL DEFAULT '',
            emoji TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY(message_id, author_kind, author_id, emoji)
        );",
    )?;
    // 23 December 2026: the key that makes an owner's send safe to repeat.
    let has_client_id: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('group_messages') WHERE name='client_message_id')", [], |r| r.get(0))?;
    if !has_client_id { c.execute("ALTER TABLE group_messages ADD COLUMN client_message_id TEXT", [])?; }
    c.execute("CREATE UNIQUE INDEX IF NOT EXISTS idx_group_messages_client ON group_messages(group_id, client_message_id) WHERE client_message_id IS NOT NULL", [])?;
    Ok(())
}

/// The reactions a group message can carry. Checked here rather than by the
/// table, so adding one later needs no migration.
pub const GROUP_REACTIONS: [&str; 8] = ["👍", "👎", "❤️", "😂", "🎉", "😮", "👀", "✅"];
/// Most different reactions one person may leave on one message.
const MAX_REACTIONS_PER_AUTHOR: i64 = 3;

fn receipt_row(r: &Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "groupId": r.get::<_, String>(0)?, "messageId": r.get::<_, String>(1)?, "agentId": r.get::<_, String>(2)?,
        "state": r.get::<_, String>(3)?, "turnId": r.get::<_, Option<String>>(4)?,
        "seenAt": r.get::<_, Option<String>>(5)?, "updatedAt": r.get::<_, String>(6)?,
    }))
}

const RECEIPT_SQL: &str = "SELECT r.group_id,r.message_id,r.agent_id,r.state,r.turn_id,r.seen_at,r.updated_at FROM group_receipts r";

/// Adds each message's receipts and reactions to a page, in two queries.
fn attach_activity(c: &Connection, messages: &mut [Value]) -> Result<(), StorageError> {
    if messages.is_empty() { return Ok(()); }
    let ids = json!(messages.iter().map(|message| message["id"].clone()).collect::<Vec<_>>()).to_string();
    let mut q = c.prepare(&format!("{RECEIPT_SQL} WHERE r.message_id IN (SELECT value FROM json_each(?1)) ORDER BY r.rowid"))?;
    let receipts = q.query_map([&ids], receipt_row)?.collect::<Result<Vec<_>, _>>()?;
    let mut q = c.prepare(
        "SELECT message_id,author_kind,author_id,emoji FROM group_reactions
         WHERE message_id IN (SELECT value FROM json_each(?1)) ORDER BY created_at,rowid",
    )?;
    let reactions = q.query_map([&ids], |r| Ok((r.get::<_, String>(0)?, json!({
        "authorKind": r.get::<_, String>(1)?,
        "agentId": Some(r.get::<_, String>(2)?).filter(|id| !id.is_empty()),
        "emoji": r.get::<_, String>(3)?,
    }))))?.collect::<Result<Vec<_>, _>>()?;
    for message in messages {
        let id = message["id"].as_str().unwrap_or("").to_owned();
        message["receipts"] = json!(receipts.iter().filter(|row| row["messageId"] == id.as_str()).collect::<Vec<_>>());
        message["reactions"] = json!(reactions.iter().filter(|(of, _)| *of == id).map(|(_, row)| row).collect::<Vec<_>>());
    }
    Ok(())
}

/// Longest group name, in characters.
pub(super) const MAX_GROUP_NAME_CHARS: usize = 80;
/// Longest stored message text, in characters.
pub(super) const MAX_GROUP_MESSAGE_CHARS: usize = 200_000;
/// Most members one group may hold (daemon `groups::MAX_MEMBERS`).
const MAX_GROUP_MEMBERS: i64 = 50;

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_GROUP_NAME_CHARS && !name.contains('\0')
}

fn valid_preset(preset: &str) -> bool {
    !preset.is_empty()
        && preset.len() <= 40
        && preset.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

const MESSAGE_SQL: &str = "SELECT m.seq,m.id,m.group_id,m.author_kind,m.agent_id,(SELECT a.name FROM agents a WHERE a.id=m.agent_id),m.text,m.mentions_json,m.created_at,m.member_session_id,m.turn_id FROM group_messages m";

fn message_row(r: &Row<'_>) -> rusqlite::Result<Value> {
    let mentions: String = r.get(7)?;
    Ok(json!({
        "seq": r.get::<_, i64>(0)?,
        "id": r.get::<_, String>(1)?,
        "groupId": r.get::<_, String>(2)?,
        "authorKind": r.get::<_, String>(3)?,
        "agentId": r.get::<_, Option<String>>(4)?,
        "agentName": r.get::<_, Option<String>>(5)?,
        "text": r.get::<_, String>(6)?,
        "mentions": serde_json::from_str::<Value>(&mentions).unwrap_or_else(|_| json!([])),
        "createdAt": r.get::<_, String>(8)?,
        "memberSessionId": r.get::<_, Option<String>>(9)?,
        "turnId": r.get::<_, Option<String>>(10)?,
    }))
}

fn member_rows(c: &Connection, group_id: &str, lead_agent_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
    let mut q = c.prepare(
        "SELECT m.agent_id,m.added_at,COALESCE(a.name,''),COALESCE(a.role,''),CASE WHEN a.archived=1 THEN 1 ELSE 0 END
         FROM group_members m LEFT JOIN agents a ON a.id=m.agent_id
         WHERE m.group_id=?1 ORDER BY m.rowid",
    )?;
    let mut seen = q.query_map([group_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut members = Vec::new();
    while let Some((agent_id, added_at, name, role, archived)) = seen.next().transpose()? {
        let lead = lead_agent_id == Some(agent_id.as_str());
        members.push(json!({
            "agentId": agent_id, "name": name, "role": role, "archived": archived == 1,
            "lead": lead, "addedAt": added_at,
        }));
    }
    Ok(members)
}

fn group_from_row(c: &Connection, r: &Row<'_>) -> Result<Value, StorageError> {
    let id: String = r.get(0)?;
    let name: String = r.get(1)?;
    let project_id: String = r.get(2)?;
    let project_name: Option<String> = r.get(3)?;
    let lead_agent_id: Option<String> = r.get(4)?;
    let preset: Option<String> = r.get(5)?;
    let archived: i64 = r.get(6)?;
    let created_at: String = r.get(7)?;
    let members = member_rows(c, &id, lead_agent_id.as_deref())?;
    Ok(json!({
        "id": id, "name": name, "projectId": project_id, "projectName": project_name,
        "leadAgentId": lead_agent_id, "preset": preset, "archived": archived == 1,
        "createdAt": created_at, "members": members,
    }))
}

const GROUP_SQL: &str = "SELECT g.id,g.name,g.project_id,(SELECT p.name FROM projects p WHERE p.id=g.project_id),g.lead_agent_id,g.preset,g.archived,g.created_at FROM \"groups\" g";

fn group_get_locked(c: &Connection, id: &str) -> Result<Value, StorageError> {
    let mut q = c.prepare(&format!("{GROUP_SQL} WHERE g.id=?1"))?;
    let mut rows = q.query([id])?;
    let Some(row) = rows.next()? else { return Err(StorageError::AgentNotFound) };
    group_from_row(c, row)
}

impl Storage {
    /// Creates one group and its roster in one transaction. The project must
    /// exist, the name is unique per project (case-insensitive), `preset` is a
    /// short lowercase id, and the lead, when given, is one of the members.
    pub fn group_create(
        &self,
        id: &str,
        name: &str,
        project_id: &str,
        preset: Option<&str>,
        lead_agent_id: Option<&str>,
        member_ids: &[String],
    ) -> Result<Value, StorageError> {
        let name = name.trim();
        if !valid_name(name) || project_id.is_empty() || id.is_empty() { return Err(StorageError::InvalidAgent); }
        let preset = match preset.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) if valid_preset(value) => Some(value.to_owned()),
            Some(_) => return Err(StorageError::InvalidAgent),
            None => None,
        };
        let mut unique: Vec<&str> = Vec::with_capacity(member_ids.len());
        for member in member_ids {
            if member.is_empty() || unique.contains(&member.as_str()) { return Err(StorageError::InvalidAgent); }
            unique.push(member);
        }
        if let Some(lead) = lead_agent_id.filter(|lead| !lead.is_empty()) {
            if !unique.contains(&lead) { return Err(StorageError::InvalidAgent); }
        }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)", [project_id], |r| r.get::<_, bool>(0))? {
            return Err(StorageError::AgentNotFound);
        }
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE project_id=?1 AND name_key=?2)",
            params![project_id, name.to_lowercase()],
            |r| r.get(0),
        )?;
        if duplicate { return Err(StorageError::AgentConflict); }
        let stamp = now();
        tx.execute(
            "INSERT INTO \"groups\"(id,name,name_key,project_id,lead_agent_id,preset,archived,created_at,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,0,?7,?7)",
            params![id, name, name.to_lowercase(), project_id, lead_agent_id.filter(|lead| !lead.is_empty()), preset, stamp],
        )?;
        for member in member_ids {
            tx.execute(
                "INSERT INTO group_members(group_id,agent_id,added_at,last_seen_seq) VALUES(?1,?2,?3,0)",
                params![id, member, stamp],
            )?;
        }
        let group = group_get_locked(&tx, id)?;
        tx.commit()?;
        Ok(group)
    }

    pub fn group_list(&self, include_archived: bool) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!("{GROUP_SQL} WHERE (?1 OR g.archived=0) ORDER BY g.created_at, g.id"))?;
        let mut rows = q.query([include_archived])?;
        let mut groups = Vec::new();
        while let Some(row) = rows.next()? {
            groups.push(group_from_row(&c, row)?);
        }
        Ok(groups)
    }

    pub fn group_get(&self, id: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        group_get_locked(&c, id)
    }

    pub fn group_rename(&self, id: &str, name: &str) -> Result<Value, StorageError> {
        let name = name.trim();
        if !valid_name(name) { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let project_id: String = tx
            .query_row("SELECT project_id FROM \"groups\" WHERE id=?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(StorageError::AgentNotFound)?;
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE project_id=?1 AND name_key=?2 AND id<>?3)",
            params![project_id, name.to_lowercase(), id],
            |r| r.get(0),
        )?;
        if duplicate { return Err(StorageError::AgentConflict); }
        tx.execute(
            "UPDATE \"groups\" SET name=?2,name_key=?3,updated_at=?4 WHERE id=?1",
            params![id, name, name.to_lowercase(), now()],
        )?;
        let group = group_get_locked(&tx, id)?;
        tx.commit()?;
        Ok(group)
    }

    /// Sets the lead to a current member, or clears it with `None`.
    pub fn group_set_lead(&self, id: &str, agent_id: Option<&str>) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE id=?1)", [id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        if let Some(agent_id) = agent_id.filter(|id| !id.is_empty()) {
            let member: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id=?1 AND agent_id=?2)",
                params![id, agent_id],
                |r| r.get(0),
            )?;
            if !member { return Err(StorageError::InvalidAgent); }
        } else if agent_id.is_some() { return Err(StorageError::InvalidAgent); }
        tx.execute(
            "UPDATE \"groups\" SET lead_agent_id=?2,updated_at=?3 WHERE id=?1",
            params![id, agent_id.filter(|id| !id.is_empty()), now()],
        )?;
        let group = group_get_locked(&tx, id)?;
        tx.commit()?;
        Ok(group)
    }

    pub fn group_archive(&self, id: &str) -> Result<Value, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = tx.execute("UPDATE \"groups\" SET archived=1,updated_at=?2 WHERE id=?1", params![id, now()])?;
        if changed == 0 { return Err(StorageError::AgentNotFound); }
        let group = group_get_locked(&tx, id)?;
        tx.commit()?;
        Ok(group)
    }

    /// Adds one member; adding an existing member changes nothing. A group holds
    /// at most 50 members, the same cap `group.create` enforces.
    pub fn group_member_add(&self, group_id: &str, agent_id: &str) -> Result<(Value, bool), StorageError> {
        if group_id.is_empty() || agent_id.is_empty() { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE id=?1)", [group_id], |r| r.get::<_, bool>(0))? {
            return Err(StorageError::AgentNotFound);
        }
        let already: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM group_members WHERE group_id=?1 AND agent_id=?2)",
            params![group_id, agent_id],
            |r| r.get(0),
        )?;
        if !already {
            let count: i64 = tx.query_row("SELECT COUNT(*) FROM group_members WHERE group_id=?1", [group_id], |r| r.get(0))?;
            if count >= MAX_GROUP_MEMBERS { return Err(StorageError::InvalidAgent); }
        }
        let added = tx.execute(
            "INSERT OR IGNORE INTO group_members(group_id,agent_id,added_at,last_seen_seq) VALUES(?1,?2,?3,0)",
            params![group_id, agent_id, now()],
        )? > 0;
        if added { tx.execute("UPDATE \"groups\" SET updated_at=?2 WHERE id=?1", params![group_id, now()])?; }
        let group = group_get_locked(&tx, group_id)?;
        tx.commit()?;
        Ok((group, added))
    }

    /// Removes one member. When the member was the lead, the group has no lead
    /// until the owner chooses one.
    pub fn group_member_remove(&self, group_id: &str, agent_id: &str) -> Result<(Value, bool), StorageError> {
        if group_id.is_empty() || agent_id.is_empty() { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !tx.query_row("SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE id=?1)", [group_id], |r| r.get::<_, bool>(0))? {
            return Err(StorageError::AgentNotFound);
        }
        let removed = tx.execute("DELETE FROM group_members WHERE group_id=?1 AND agent_id=?2", params![group_id, agent_id])? > 0;
        if removed {
            tx.execute(
                "UPDATE \"groups\" SET lead_agent_id=CASE WHEN lead_agent_id=?2 THEN NULL ELSE lead_agent_id END,updated_at=?3 WHERE id=?1",
                params![group_id, agent_id, now()],
            )?;
        }
        let group = group_get_locked(&tx, group_id)?;
        tx.commit()?;
        Ok((group, removed))
    }

    /// Adds one thread message and returns its DTO (with `seq` and `agentName`).
    #[allow(clippy::too_many_arguments)]
    pub fn group_message_add(
        &self,
        group_id: &str,
        author_kind: &str,
        agent_id: Option<&str>,
        text: &str,
        mentions: &Value,
        member_session_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Result<Value, StorageError> {
        self.group_message_insert(group_id, author_kind, agent_id, text, mentions, member_session_id, turn_id, None)
    }

    /// Adds the owner's message. `client_id` is the key of this send: a second
    /// one with the same key is refused with `AgentConflict`, never stored twice.
    pub fn group_owner_message_add(&self, group_id: &str, text: &str, mentions: &Value, client_id: Option<&str>) -> Result<Value, StorageError> {
        self.group_message_insert(group_id, "owner", None, text, mentions, None, None, client_id).map_err(|error| match error {
            StorageError::Sql(rusqlite::Error::SqliteFailure(code, _)) if code.code == rusqlite::ErrorCode::ConstraintViolation => StorageError::AgentConflict,
            other => other,
        })
    }

    /// The message an earlier send with this key stored.
    pub fn group_message_by_client_id(&self, group_id: &str, client_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row(&format!("{MESSAGE_SQL} WHERE m.group_id=?1 AND m.client_message_id=?2"), params![group_id, client_id], message_row).optional().map_err(Into::into)
    }

    #[allow(clippy::too_many_arguments)]
    fn group_message_insert(
        &self,
        group_id: &str,
        author_kind: &str,
        agent_id: Option<&str>,
        text: &str,
        mentions: &Value,
        member_session_id: Option<&str>,
        turn_id: Option<&str>,
        client_id: Option<&str>,
    ) -> Result<Value, StorageError> {
        if !matches!(author_kind, "owner" | "agent" | "system") { return Err(StorageError::InvalidAgent); }
        if !mentions.is_array() { return Err(StorageError::InvalidAgent); }
        if text.trim().is_empty() || text.chars().count() > MAX_GROUP_MESSAGE_CHARS || text.contains('\0') {
            return Err(StorageError::InvalidAgent);
        }
        let agent_id = agent_id.filter(|id| !id.is_empty());
        let member_session_id = member_session_id.filter(|id| !id.is_empty());
        let turn_id = turn_id.filter(|id| !id.is_empty());
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE id=?1)", [group_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let id = Uuid::new_v4().to_string();
        c.execute(
            "INSERT INTO group_messages(id,group_id,author_kind,agent_id,text,mentions_json,created_at,member_session_id,turn_id,client_message_id)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![id, group_id, author_kind, agent_id, text, mentions.to_string(), now(), member_session_id, turn_id, client_id],
        )?;
        let seq = c.last_insert_rowid();
        let message = c.query_row(&format!("{MESSAGE_SQL} WHERE m.seq=?1"), [seq], message_row)?;
        Ok(message)
    }

    /// One page of a group's thread, oldest first within the page. `before` is a
    /// message id in the same group; the page holds the messages before it.
    pub fn group_messages_page(&self, group_id: &str, before: Option<&str>, limit: usize) -> Result<(Vec<Value>, bool), StorageError> {
        if limit == 0 || limit > 1_000 { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM \"groups\" WHERE id=?1)", [group_id], |r| r.get(0))?;
        if !exists { return Err(StorageError::AgentNotFound); }
        let before_seq: Option<i64> = match before.filter(|id| !id.is_empty()) {
            Some(id) => Some(
                c.query_row("SELECT seq FROM group_messages WHERE id=?1 AND group_id=?2", params![id, group_id], |r| r.get(0))
                    .optional()?
                    .ok_or(StorageError::MessageCursorNotFound)?,
            ),
            None => None,
        };
        let mut rows = match before_seq {
            Some(seq) => {
                let mut q = c.prepare(&format!("{MESSAGE_SQL} WHERE m.group_id=?1 AND m.seq<?2 ORDER BY m.seq DESC LIMIT ?3"))?;
                let found = q.query_map(params![group_id, seq, (limit + 1) as i64], message_row)?.collect::<Result<Vec<_>, _>>()?;
                found
            }
            None => {
                let mut q = c.prepare(&format!("{MESSAGE_SQL} WHERE m.group_id=?1 ORDER BY m.seq DESC LIMIT ?2"))?;
                let found = q.query_map(params![group_id, (limit + 1) as i64], message_row)?.collect::<Result<Vec<_>, _>>()?;
                found
            }
        };
        let has_more = rows.len() > limit;
        if has_more { rows.truncate(limit); }
        rows.reverse();
        attach_activity(&c, &mut rows)?;
        Ok((rows, has_more))
    }

    /// The newest `limit` messages after `after_seq` and up to `up_to_seq`,
    /// oldest first: one member's unseen window for a turn.
    pub fn group_messages_since(&self, group_id: &str, after_seq: i64, up_to_seq: i64, limit: usize) -> Result<Vec<Value>, StorageError> {
        if limit == 0 { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!(
            "{MESSAGE_SQL} WHERE m.group_id=?1 AND m.seq>?2 AND m.seq<=?3 ORDER BY m.seq DESC LIMIT ?4"
        ))?;
        let mut rows = q.query_map(params![group_id, after_seq, up_to_seq, limit as i64], message_row)?.collect::<Result<Vec<_>, _>>()?;
        rows.reverse();
        Ok(rows)
    }

    /// How many messages after `after_seq` this member has not been shown, its
    /// own replies left out, so a window that is cut can say by how much.
    pub fn group_unseen_count(&self, group_id: &str, after_seq: i64, agent_id: &str, session_id: &str) -> Result<usize, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let count: i64 = c.query_row(
            "SELECT COUNT(*) FROM group_messages WHERE group_id=?1 AND seq>?2
               AND NOT (author_kind='agent' AND (agent_id IS ?3 OR member_session_id IS ?4))",
            params![group_id, after_seq, agent_id, session_id],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Records where a member stands with each of these messages and returns the
    /// receipts. `working` is the moment the member is shown them.
    pub fn group_receipts_put(&self, group_id: &str, message_ids: &[String], agent_id: &str, state: &str, turn_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let at = now();
        let mut rows = Vec::with_capacity(message_ids.len());
        for message_id in message_ids {
            tx.execute(
                "INSERT INTO group_receipts(message_id,agent_id,group_id,state,turn_id,seen_at,updated_at)
                 VALUES(?1,?2,?3,?4,?5,CASE WHEN ?4='working' THEN ?6 END,?6)
                 ON CONFLICT(message_id,agent_id) DO UPDATE SET state=excluded.state,turn_id=excluded.turn_id,
                   seen_at=COALESCE(group_receipts.seen_at,excluded.seen_at),updated_at=excluded.updated_at",
                params![message_id, agent_id, group_id, state, turn_id, at],
            )?;
            rows.push(tx.query_row(&format!("{RECEIPT_SQL} WHERE r.message_id=?1 AND r.agent_id=?2"), params![message_id, agent_id], receipt_row)?);
        }
        tx.commit()?;
        Ok(rows)
    }

    /// Ends the messages one member's turn answered, oldest first, and returns
    /// their receipts. A turn ends the messages it was started for and those an
    /// earlier attempt of the same work left open, but never those of `active`,
    /// a newer turn already running in the same conversation.
    pub fn group_receipts_settle(&self, group_id: &str, agent_id: &str, turn_id: &str, active: Option<&str>, state: &str) -> Result<Vec<Value>, StorageError> {
        self.group_receipts_move(
            "r.group_id=?1 AND r.agent_id=?2 AND r.state='working' AND (r.turn_id IS ?3 OR ?4 IS NULL OR r.turn_id IS NOT ?4)",
            params![group_id, agent_id, turn_id, active],
            state,
            Some(turn_id),
        )
    }

    /// Reopens the outcome of an earlier turn with that of the turn that
    /// continued it: the one named, or else whatever was interrupted.
    pub fn group_receipts_continue(&self, group_id: &str, agent_id: &str, earlier: Option<&str>, turn_id: &str, state: &str) -> Result<Vec<Value>, StorageError> {
        self.group_receipts_move(
            "r.group_id=?1 AND r.agent_id=?2 AND CASE WHEN ?3 IS NULL THEN r.state='interrupted' ELSE r.turn_id=?3 AND r.state IN ('passed','failed','interrupted') END",
            params![group_id, agent_id, earlier],
            state,
            Some(turn_id),
        )
    }

    /// Drops messages that were still waiting for a member (every member with
    /// `None`), because their turn will never start.
    pub fn group_receipts_drop_queued(&self, group_id: &str, agent_id: Option<&str>, state: &str) -> Result<Vec<Value>, StorageError> {
        self.group_receipts_move("r.group_id=?1 AND r.state='queued' AND (?2 IS NULL OR r.agent_id=?2)", params![group_id, agent_id], state, None)
    }

    fn group_receipts_move(&self, filter: &str, values: &[&dyn rusqlite::ToSql], state: &str, turn_id: Option<&str>) -> Result<Vec<Value>, StorageError> {
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut rows = {
            let mut q = tx.prepare(&format!("{RECEIPT_SQL} LEFT JOIN group_messages m ON m.id=r.message_id WHERE {filter} ORDER BY m.seq"))?;
            let found = q.query_map(values, receipt_row)?.collect::<Result<Vec<_>, _>>()?;
            found
        };
        let at = now();
        for row in &mut rows {
            tx.execute(
                "UPDATE group_receipts SET state=?3,turn_id=COALESCE(?4,turn_id),updated_at=?5 WHERE message_id=?1 AND agent_id=?2",
                params![row["messageId"].as_str(), row["agentId"].as_str(), state, turn_id, at],
            )?;
            row["state"] = json!(state);
            row["updatedAt"] = json!(at);
            if let Some(turn_id) = turn_id { row["turnId"] = json!(turn_id); }
        }
        tx.commit()?;
        Ok(rows)
    }

    /// The receipts of one message, in the order its members were asked.
    pub fn group_receipts_of(&self, message_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!("{RECEIPT_SQL} WHERE r.message_id=?1 ORDER BY r.rowid"))?;
        let rows = q.query_map([message_id], receipt_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Every message a member has not finished with, for the check at start.
    pub fn group_receipts_open(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(&format!("{RECEIPT_SQL} WHERE r.state IN ('queued','working') ORDER BY r.rowid"))?;
        let rows = q.query_map([], receipt_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// When a member last wrote in each group, by group id, so a window opened
    /// later knows which threads hold something new.
    pub fn group_last_replies(&self) -> Result<std::collections::HashMap<String, String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare("SELECT g.id,(SELECT m.created_at FROM group_messages m WHERE m.group_id=g.id AND m.author_kind='agent' ORDER BY m.seq DESC LIMIT 1) FROM \"groups\" g")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows.into_iter().filter_map(|(id, at)| Some((id, at?))).collect())
    }

    /// The reply one member's turn posted.
    pub fn group_turn_reply(&self, group_id: &str, turn_id: &str) -> Result<Option<String>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row("SELECT text FROM group_messages WHERE group_id=?1 AND turn_id=?2 AND author_kind='agent'", params![group_id, turn_id], |r| r.get(0)).optional().map_err(Into::into)
    }

    /// Sets or clears one reaction and says whether anything changed. Setting it
    /// twice is the same as once, so a repeated request does no harm.
    pub fn group_reaction_set(&self, group_id: &str, message_id: &str, author: Option<&str>, emoji: &str, on: bool) -> Result<bool, StorageError> {
        if !GROUP_REACTIONS.contains(&emoji) || author == Some("") { return Err(StorageError::InvalidAgent); }
        let (kind, author) = author.map_or(("owner", ""), |id| ("agent", id));
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let of: Option<String> = tx.query_row("SELECT author_kind FROM group_messages WHERE id=?1 AND group_id=?2", params![message_id, group_id], |r| r.get(0)).optional()?;
        match of.as_deref() {
            None => return Err(StorageError::MessageCursorNotFound),
            Some("system") => return Err(StorageError::InvalidAgent),
            Some(_) => {}
        }
        let changed = if on {
            let others: i64 = tx.query_row(
                "SELECT COUNT(*) FROM group_reactions WHERE message_id=?1 AND author_kind=?2 AND author_id=?3 AND emoji<>?4",
                params![message_id, kind, author, emoji],
                |r| r.get(0),
            )?;
            if others >= MAX_REACTIONS_PER_AUTHOR { return Err(StorageError::AgentConflict); }
            tx.execute(
                "INSERT OR IGNORE INTO group_reactions(message_id,group_id,author_kind,author_id,emoji,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![message_id, group_id, kind, author, emoji, now()],
            )?
        } else {
            tx.execute("DELETE FROM group_reactions WHERE message_id=?1 AND author_kind=?2 AND author_id=?3 AND emoji=?4", params![message_id, kind, author, emoji])?
        };
        tx.commit()?;
        Ok(changed > 0)
    }

    /// The message with this id in the group, if it exists.
    pub fn group_message_get(&self, group_id: &str, message_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.query_row(&format!("{MESSAGE_SQL} WHERE m.group_id=?1 AND m.id=?2"), params![group_id, message_id], message_row).optional().map_err(Into::into)
    }

    /// Whether this turn's reply was already posted to the group (one reply per
    /// turn, even if a turn end is reported twice).
    pub fn group_reply_exists(&self, group_id: &str, member_session_id: &str, turn_id: &str) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row(
            "SELECT EXISTS(SELECT 1 FROM group_messages WHERE group_id=?1 AND member_session_id=?2 AND turn_id=?3)",
            params![group_id, member_session_id, turn_id],
            |r| r.get(0),
        )?)
    }

    /// The member's latest open conversation in this group, with its live state.
    pub fn group_member_session(&self, group_id: &str, agent_id: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let raw: Option<String> = c
            .query_row(
                "SELECT json_object('id',id,'agentId',agent_id,'state',state,'createdAt',created_at)
                 FROM sessions WHERE agent_id=?1 AND archived=0
                   AND json_extract(data,'$.link.kind')='group' AND json_extract(data,'$.link.groupId')=?2
                 ORDER BY created_at DESC, rowid DESC LIMIT 1",
                params![agent_id, group_id],
                |r| r.get(0),
            )
            .optional()?;
        raw.map(|value| serde_json::from_str(&value).map_err(StorageError::from)).transpose()
    }

    /// Every open group conversation of one group (for counting active turns).
    pub fn group_sessions(&self, group_id: &str) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(
            "SELECT json_object('id',id,'agentId',agent_id,'state',state) FROM sessions
             WHERE archived=0 AND json_extract(data,'$.link.kind')='group' AND json_extract(data,'$.link.groupId')=?1",
        )?;
        let rows = q.query_map([group_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|raw| serde_json::from_str::<Value>(&raw).map_err(StorageError::from)).collect()
    }

    /// How far a member has been shown the thread (`0` before its first turn).
    pub fn group_member_seen(&self, group_id: &str, agent_id: &str) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let seen: Option<i64> = c
            .query_row("SELECT last_seen_seq FROM group_members WHERE group_id=?1 AND agent_id=?2", params![group_id, agent_id], |r| r.get(0))
            .optional()?;
        Ok(seen.unwrap_or(0))
    }

    /// Marks the member as shown through this message sequence; never moves it back.
    pub fn group_member_mark_seen(&self, group_id: &str, agent_id: &str, seq: i64) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "UPDATE group_members SET last_seen_seq=MAX(last_seen_seq,?3) WHERE group_id=?1 AND agent_id=?2",
            params![group_id, agent_id, seq],
        )?;
        Ok(())
    }

    /// Waiting group turns in the durable team queue, in the order they were
    /// queued (`rowid`), so a restart restores each `@everyone` wave's wait list.
    pub fn group_turn_queue_rows(&self) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut q = c.prepare(
            "SELECT json_object('id',id,'sessionId',session_id,'text',text,'meta',json(meta_json),'depth',depth,'seq',rowid)
             FROM team_queue WHERE json_extract(meta_json,'$.kind')='group_turn' ORDER BY rowid",
        )?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|raw| serde_json::from_str::<Value>(&raw).map_err(StorageError::from)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Storage, String, String) {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-test", "provider": "codex", "status": "offline"})).unwrap();
        let project = db.project_create("Retinue", None).unwrap().0["id"].as_str().unwrap().to_owned();
        let agent = db.agent_create(&json!({"name": "Ada", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        (db, project, agent)
    }

    #[test]
    fn groups_migrate_and_round_trip_with_members_and_messages() {
        let (db, project, ada) = setup();
        let grey = db.agent_create(&json!({"name": "Grey", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        let group = db
            .group_create("g-1", "Design", &project, Some("design"), Some(&ada), &[ada.clone(), grey.clone()])
            .unwrap();
        assert_eq!(group["name"], "Design");
        assert_eq!(group["projectId"], project.as_str());
        assert_eq!(group["projectName"], "Retinue");
        assert_eq!(group["preset"], "design");
        assert_eq!(group["leadAgentId"], ada.as_str());
        assert_eq!(group["archived"], false);
        let members = group["members"].as_array().unwrap();
        assert_eq!(members.len(), 2);
        assert_eq!(members[0]["agentId"], ada.as_str());
        assert_eq!(members[0]["name"], "Ada");
        assert_eq!(members[0]["lead"], true);
        assert_eq!(members[1]["lead"], false);

        // Rename keeps the group and refuses a duplicate name in the same project.
        let renamed = db.group_rename("g-1", "  Design council  ").unwrap();
        assert_eq!(renamed["name"], "Design council");
        let other = db.project_create("Website", None).unwrap().0["id"].as_str().unwrap().to_owned();
        assert!(db.group_create("g-2", "design council", &other, None, None, &[]).is_ok(), "another project may reuse the name");
        assert!(matches!(db.group_create("g-3", "DESIGN COUNCIL", &project, None, None, &[]), Err(StorageError::AgentConflict)));

        // Membership and lead.
        let (unchanged, added) = db.group_member_add("g-1", &grey).unwrap();
        assert!(!added, "already a member");
        assert_eq!(unchanged["members"].as_array().unwrap().len(), 2);
        let mira = db.agent_create(&json!({"name": "Mira", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        let (grown, added) = db.group_member_add("g-1", &mira).unwrap();
        assert!(added);
        assert_eq!(grown["members"].as_array().unwrap().len(), 3);
        let led = db.group_set_lead("g-1", Some(&grey)).unwrap();
        assert_eq!(led["leadAgentId"], grey.as_str());
        assert!(matches!(db.group_set_lead("g-1", Some("not-a-member")), Err(StorageError::InvalidAgent)));
        let (removed_lead, removed) = db.group_member_remove("g-1", &grey).unwrap();
        assert!(removed);
        assert!(removed_lead["leadAgentId"].is_null(), "removing the lead clears it");
        let (group, removed) = db.group_member_remove("g-1", &mira).unwrap();
        assert!(removed);
        assert_eq!(group["members"].as_array().unwrap().len(), 1);

        // Messages: chronological pages and the member's unseen window.
        let first = db.group_message_add("g-1", "system", None, "Created the group.", &json!([]), None, None).unwrap();
        assert_eq!(first["seq"], 1);
        assert_eq!(first["authorKind"], "system");
        let second = db
            .group_message_add("g-1", "owner", None, "@Ada polish it", &json!([{"kind":"agent","agentId":ada,"name":"Ada"}]), None, None)
            .unwrap();
        let third = db
            .group_message_add("g-1", "agent", Some(&ada), "Done.", &json!([]), Some("sess-1"), Some("turn-1"))
            .unwrap();
        assert_eq!(third["agentName"], "Ada");
        assert_eq!(third["memberSessionId"], "sess-1");
        assert_eq!(third["turnId"], "turn-1");
        let (page, has_more) = db.group_messages_page("g-1", None, 2).unwrap();
        assert!(has_more);
        assert_eq!(page.len(), 2);
        assert_eq!(page[0]["id"], second["id"]);
        assert_eq!(page[1]["id"], third["id"]);
        let (older, has_more) = db.group_messages_page("g-1", Some(second["id"].as_str().unwrap()), 2).unwrap();
        assert!(!has_more);
        assert_eq!(older.len(), 1);
        assert_eq!(older[0]["id"], first["id"]);
        assert!(matches!(db.group_messages_page("g-1", Some("nope"), 2), Err(StorageError::MessageCursorNotFound)));
        let unseen = db.group_messages_since("g-1", 1, 3, 12).unwrap();
        assert_eq!(unseen.len(), 2);
        assert_eq!(unseen[0]["id"], second["id"]);
        assert_eq!(db.group_member_seen("g-1", &ada).unwrap(), 0);
        db.group_member_mark_seen("g-1", &ada, 2).unwrap();
        db.group_member_mark_seen("g-1", &ada, 1).unwrap();
        assert_eq!(db.group_member_seen("g-1", &ada).unwrap(), 2, "seen never moves back");
        assert!(db.group_reply_exists("g-1", "sess-1", "turn-1").unwrap());
        assert!(!db.group_reply_exists("g-1", "sess-1", "turn-2").unwrap());

        // Archive hides from the default list but keeps history readable.
        let archived = db.group_archive("g-1").unwrap();
        assert_eq!(archived["archived"], true);
        assert!(db.group_list(false).unwrap().iter().all(|group| group["id"] != "g-1"));
        assert_eq!(db.group_list(true).unwrap().len(), 2);
        assert_eq!(db.group_messages_page("g-1", None, 10).unwrap().0.len(), 3);
    }

    #[test]
    fn archiving_or_purging_a_member_clears_its_group_lead_and_membership() {
        let (db, project, ada) = setup();
        let grey = db.agent_create(&json!({"name": "Grey", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        db.group_create("g-1", "Design", &project, None, Some(&grey), &[ada.clone(), grey.clone()]).unwrap();
        let (_archived, events) = db.agent_archive(&grey).unwrap();
        assert!(events.iter().any(|event| event["type"] == "group.changed" && event["payload"]["action"] == "leadCleared"));
        let group = db.group_get("g-1").unwrap();
        assert!(group["leadAgentId"].is_null(), "an archived lead clears the lead");
        assert_eq!(group["members"].as_array().unwrap().len(), 2, "an archived member stays on the roster");
        db.group_set_lead("g-1", Some(&ada)).unwrap();
        db.group_message_add("g-1", "agent", Some(&ada), "hello", &json!([]), None, None).unwrap();
        db.agent_purge(&ada).unwrap();
        let group = db.group_get("g-1").unwrap();
        assert!(group["leadAgentId"].is_null(), "a purged lead clears the lead");
        assert_eq!(group["members"].as_array().unwrap().len(), 1, "a purged member leaves the roster");
        let message = db.group_messages_page("g-1", None, 10).unwrap().0.into_iter().find(|message| message["authorKind"] == "agent").unwrap();
        assert_eq!(message["text"], "hello", "the thread keeps its text");
        assert!(message["agentId"].is_null(), "the purged author id is cleared");
    }

    #[test]
    fn purging_a_member_announces_each_group_it_touched() {
        let (db, project, ada) = setup();
        let grey = db.agent_create(&json!({"name": "Grey", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        let other = db.project_create("Website", None).unwrap().0["id"].as_str().unwrap().to_owned();
        db.group_create("g-member", "Design", &project, None, Some(&ada), &[ada.clone(), grey.clone()]).unwrap();
        db.group_create("g-lead", "Launch", &other, None, Some(&grey), &[ada.clone(), grey.clone()]).unwrap();
        let (_sessions, events) = db.agent_purge(&grey).unwrap();
        let changed: Vec<(&str, &str)> = events.iter().filter(|event| event["type"] == "group.changed").filter_map(|event| Some((event["payload"]["groupId"].as_str()?, event["payload"]["action"].as_str()?))).collect();
        assert!(changed.contains(&("g-lead", "leadCleared")), "a purged lead announces leadCleared: {events:?}");
        assert!(changed.contains(&("g-member", "memberRemoved")), "a purged member announces memberRemoved: {events:?}");
        assert_eq!(changed.len(), 2, "one event per group touched: {events:?}");
        // Purge the remaining member: now Design clears its lead and Launch loses a member.
        let (_sessions, events) = db.agent_purge(&ada).unwrap();
        let changed: Vec<(&str, &str)> = events.iter().filter(|event| event["type"] == "group.changed").filter_map(|event| Some((event["payload"]["groupId"].as_str()?, event["payload"]["action"].as_str()?))).collect();
        assert!(changed.contains(&("g-member", "leadCleared")), "{events:?}");
        assert!(changed.contains(&("g-lead", "memberRemoved")), "{events:?}");
        assert_eq!(changed.len(), 2);
    }

    #[test]
    fn deleting_a_project_archives_its_groups_and_keeps_the_thread() {
        let (db, project, ada) = setup();
        let other = db.project_create("Website", None).unwrap().0["id"].as_str().unwrap().to_owned();
        db.group_create("g-a", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.group_create("g-b", "Launch", &other, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.group_message_add("g-a", "owner", None, "Keep me", &json!([]), None, None).unwrap();
        let events = db.project_delete(&project).unwrap();
        assert!(events.iter().any(|event| event["type"] == "group.changed" && event["payload"]["groupId"] == "g-a"));
        let archived = db.group_get("g-a").unwrap();
        assert_eq!(archived["archived"], true);
        assert_eq!(archived["projectName"], Value::Null);
        assert_eq!(db.group_get("g-b").unwrap()["archived"], false);
        assert_eq!(db.group_messages_page("g-a", None, 10).unwrap().0[0]["text"], "Keep me");
    }

    #[test]
    fn group_create_validates_names_presets_members_and_duplicate_projects() {
        let (db, project, ada) = setup();
        let other = db.project_create("Website", None).unwrap().0["id"].as_str().unwrap().to_owned();
        assert!(db.group_create("g-80", &"g".repeat(80), &project, Some("design-2"), Some(&ada), std::slice::from_ref(&ada)).is_ok());
        assert!(matches!(db.group_create("g-81", &"g".repeat(81), &project, None, None, &[]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-blank", "   ", &project, None, None, &[]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-nul", "a\0b", &project, None, None, &[]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-preset", "Bad preset", &project, Some("Design"), None, &[]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-longpreset", "Long preset", &project, Some(&"a".repeat(41)), None, &[]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-dupmember", "Dup member", &project, None, None, &[ada.clone(), ada.clone()]), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-badlead", "Bad lead", &project, None, Some("not-member"), std::slice::from_ref(&ada)), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_create("g-noproject", "No project", "missing", None, None, &[]), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_create("", "No id", &project, None, None, &[]), Err(StorageError::InvalidAgent)));
        let empty_lead = db.group_create("g-empty-lead", "Empty lead", &project, None, Some(""), &[]).unwrap();
        assert!(empty_lead["leadAgentId"].is_null());
        assert!(matches!(db.group_create("g-dup", "EMPTY LEAD", &project, None, None, &[]), Err(StorageError::AgentConflict)));
        assert!(db.group_create("g-other", "empty lead", &other, None, None, &[]).is_ok(), "another project may reuse the name");
        db.group_archive("g-empty-lead").unwrap();
        assert!(matches!(db.group_create("g-after-archive", "empty lead", &project, None, None, &[]), Err(StorageError::AgentConflict)), "an archived group still reserves its name");
    }

    #[test]
    fn group_rename_collisions_are_per_project_and_case_insensitive() {
        let (db, project, ada) = setup();
        let other = db.project_create("Website", None).unwrap().0["id"].as_str().unwrap().to_owned();
        db.group_create("g-a", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.group_create("g-b", "Launch", &project, None, None, &[]).unwrap();
        db.group_create("g-c", "Design", &other, None, None, &[]).unwrap();
        assert!(matches!(db.group_rename("g-b", "design"), Err(StorageError::AgentConflict)));
        assert!(matches!(db.group_rename("g-b", "  DESIGN  "), Err(StorageError::AgentConflict)));
        assert_eq!(db.group_rename("g-a", "Design").unwrap()["name"], "Design", "the same name is allowed");
        assert_eq!(db.group_rename("g-a", "DESIGN").unwrap()["name"], "DESIGN", "a case change is the same group");
        assert_eq!(db.group_rename("g-c", "Launch").unwrap()["name"], "Launch", "another project may reuse the name");
        assert!(matches!(db.group_rename("missing", "Whatever"), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_rename("g-a", ""), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_rename("g-a", "a\0b"), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_rename("g-a", &"n".repeat(81)), Err(StorageError::InvalidAgent)));
    }

    #[test]
    fn group_membership_and_lead_edges() {
        let (db, project, ada) = setup();
        let grey = db.agent_create(&json!({"name": "Grey", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        let mira = db.agent_create(&json!({"name": "Mira", "runtimeId": "rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
        db.group_create("g-1", "Design", &project, None, Some(&ada), &[ada.clone(), grey.clone()]).unwrap();
        assert!(matches!(db.group_member_add("missing", &ada), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_member_add("g-1", ""), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_member_add("", &ada), Err(StorageError::InvalidAgent)));
        let (unchanged, added) = db.group_member_add("g-1", &grey).unwrap();
        assert!(!added && unchanged["members"].as_array().unwrap().len() == 2);
        let (grown, added) = db.group_member_add("g-1", &mira).unwrap();
        assert!(added && grown["members"].as_array().unwrap().len() == 3);
        assert!(matches!(db.group_member_remove("missing", &ada), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_member_remove("g-1", ""), Err(StorageError::InvalidAgent)));
        let (same, removed) = db.group_member_remove("g-1", "not-a-member").unwrap();
        assert!(!removed && same["members"].as_array().unwrap().len() == 3);
        assert!(matches!(db.group_set_lead("missing", Some(&ada)), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_set_lead("g-1", Some("not-a-member")), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_set_lead("g-1", Some("")), Err(StorageError::InvalidAgent)));
        assert_eq!(db.group_set_lead("g-1", Some(&mira)).unwrap()["leadAgentId"], mira.as_str());
        assert!(db.group_set_lead("g-1", None).unwrap()["leadAgentId"].is_null(), "the lead can be cleared");
        assert_eq!(db.group_set_lead("g-1", Some(&ada)).unwrap()["leadAgentId"], ada.as_str());
        let (cleared, removed) = db.group_member_remove("g-1", &ada).unwrap();
        assert!(removed && cleared["leadAgentId"].is_null(), "removing the lead clears it");
        assert!(matches!(db.group_archive("missing"), Err(StorageError::AgentNotFound)));
        assert_eq!(db.group_archive("g-1").unwrap()["archived"], true);
        assert_eq!(db.group_archive("g-1").unwrap()["archived"], true, "archive is idempotent");
    }

    #[test]
    fn group_message_bounds_and_paging_edges() {
        let (db, project, ada) = setup();
        db.group_create("g-a", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.group_create("g-b", "Other", &project, None, None, &[]).unwrap();
        assert!(matches!(db.group_message_add("missing", "owner", None, "hi", &json!([]), None, None), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_message_add("g-a", "bot", None, "hi", &json!([]), None, None), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_message_add("g-a", "owner", None, "hi", &json!({}), None, None), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_message_add("g-a", "owner", None, "   ", &json!([]), None, None), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_message_add("g-a", "owner", None, "a\0b", &json!([]), None, None), Err(StorageError::InvalidAgent)));
        let long = db.group_message_add("g-a", "owner", None, &"x".repeat(200_000), &json!([]), None, None).unwrap();
        assert_eq!(long["text"].as_str().unwrap().chars().count(), 200_000);
        assert!(matches!(db.group_message_add("g-a", "owner", None, &"x".repeat(200_001), &json!([]), None, None), Err(StorageError::InvalidAgent)));
        let second = db.group_message_add("g-a", "owner", None, "second", &json!([]), None, None).unwrap();
        let other = db.group_message_add("g-b", "owner", None, "other", &json!([]), None, None).unwrap();
        assert!(matches!(db.group_messages_page("missing", None, 10), Err(StorageError::AgentNotFound)));
        assert!(matches!(db.group_messages_page("g-a", None, 0), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_messages_page("g-a", None, 1_001), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_messages_page("g-a", Some(other["id"].as_str().unwrap()), 10), Err(StorageError::MessageCursorNotFound)));
        assert!(matches!(db.group_messages_page("g-a", Some("nope"), 10), Err(StorageError::MessageCursorNotFound)));
        let (latest, more) = db.group_messages_page("g-a", None, 10).unwrap();
        assert_eq!(latest.len(), 2);
        assert!(!more);
        let (empty, more) = db.group_messages_page("g-a", Some(latest[0]["id"].as_str().unwrap()), 10).unwrap();
        assert!(empty.is_empty() && !more);
        let (newest, more) = db.group_messages_page("g-a", Some(""), 1).unwrap();
        assert_eq!(newest.len(), 1);
        assert_eq!(newest[0]["id"], second["id"]);
        assert!(more, "the longer earlier message is still older than the newest page");
        assert!(matches!(db.group_messages_since("g-a", 0, 10, 0), Err(StorageError::InvalidAgent)));
        let since = db.group_messages_since("g-a", 0, second["seq"].as_i64().unwrap(), 1).unwrap();
        assert_eq!(since.len(), 1);
        assert_eq!(since[0]["id"], second["id"], "the newest message in the unseen window");
        let reply = db.group_message_add("g-a", "agent", Some(&ada), "done", &json!([]), Some("sess-1"), Some("turn-1")).unwrap();
        assert!(db.group_reply_exists("g-a", "sess-1", "turn-1").unwrap());
        assert!(!db.group_reply_exists("g-a", "sess-1", "turn-2").unwrap());
        assert!(db.group_message_get("g-a", reply["id"].as_str().unwrap()).unwrap().is_some());
        assert!(db.group_message_get("g-b", reply["id"].as_str().unwrap()).unwrap().is_none());
    }

    #[test]
    fn group_turn_queue_rows_keep_order_and_skip_other_kinds() {
        let (db, project, ada) = setup();
        db.group_create("g-1", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.create_session_for_agent("s1", "rt-test", "codex", ".", "One", Some(&ada)).unwrap();
        db.create_session_for_agent("s2", "rt-test", "codex", ".", "Two", Some(&ada)).unwrap();
        db.team_queue_add("s1", "first", &json!({"kind": "group_turn", "groupId": "g-1", "triggerMessageId": "m1"}), 1, false).unwrap();
        db.team_queue_add("s1", "other", &json!({"kind": "blob_message"}), 0, false).unwrap();
        db.team_queue_add("s2", "second", &json!({"kind": "group_turn", "groupId": "g-1", "triggerMessageId": "m2"}), 1, false).unwrap();
        let rows = db.group_turn_queue_rows().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["sessionId"], "s1");
        assert_eq!(rows[0]["meta"]["triggerMessageId"], "m1");
        assert_eq!(rows[1]["sessionId"], "s2");
        assert_eq!(rows[1]["meta"]["triggerMessageId"], "m2");
    }

    #[test]
    fn receipts_follow_the_turn_that_answers_and_never_a_newer_one() {
        let (db, project, ada) = setup();
        db.group_create("g-1", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        let ask = |text: &str| db.group_message_add("g-1", "owner", None, text, &json!([]), None, None).unwrap()["id"].as_str().unwrap().to_owned();
        let (first, second) = (ask("one"), ask("two"));
        let state_of = |id: &str| db.group_receipts_of(id).unwrap().first().map(|row| (row["state"].as_str().unwrap().to_owned(), row["turnId"].as_str().map(str::to_owned)));

        let waiting = db.group_receipts_put("g-1", &[first.clone(), second.clone()], &ada, "queued", None).unwrap();
        assert!(waiting.iter().all(|row| row["state"] == "queued" && row["seenAt"].is_null()));
        let started = db.group_receipts_put("g-1", std::slice::from_ref(&first), &ada, "working", Some("t1")).unwrap();
        assert!(started[0]["seenAt"].is_string(), "starting the turn is when the member sees the message");

        // The retry t2 ends what t1 left open; the message still waiting stays.
        let ended = db.group_receipts_settle("g-1", &ada, "t2", None, "replied").unwrap();
        assert_eq!(ended.len(), 1);
        assert_eq!(state_of(&first), Some(("replied".into(), Some("t2".into()))));
        assert_eq!(state_of(&second), Some(("queued".into(), None)));

        // A late report of t2 does not end the newer turn t3.
        db.group_receipts_put("g-1", std::slice::from_ref(&second), &ada, "working", Some("t3")).unwrap();
        assert!(db.group_receipts_settle("g-1", &ada, "t2", Some("t3"), "failed").unwrap().is_empty());
        assert_eq!(state_of(&second), Some(("working".into(), Some("t3".into()))));
        db.group_receipts_settle("g-1", &ada, "t3", None, "interrupted").unwrap();
        assert!(db.group_receipts_open().unwrap().is_empty());
        // Whatever continues an interrupted turn gives the message its answer.
        assert_eq!(db.group_receipts_continue("g-1", &ada, None, "t4", "replied").unwrap().len(), 1);
        assert_eq!(state_of(&second), Some(("replied".into(), Some("t4".into()))));
        // A named earlier turn is reopened, and an answered message never is.
        assert!(db.group_receipts_continue("g-1", &ada, Some("t4"), "t5", "passed").unwrap().is_empty());

        let (page, _) = db.group_messages_page("g-1", None, 10).unwrap();
        assert_eq!(page[0]["receipts"][0]["state"], "replied");
        assert_eq!(page[0]["receipts"][0]["agentId"], ada.as_str());
        assert_eq!(page[0]["reactions"], json!([]));
    }

    #[test]
    fn reactions_are_set_once_limited_and_never_on_a_system_line() {
        let (db, project, ada) = setup();
        db.group_create("g-1", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        db.group_create("g-2", "Other", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        let id = db.group_message_add("g-1", "owner", None, "hello", &json!([]), None, None).unwrap()["id"].as_str().unwrap().to_owned();
        let system = db.group_message_add("g-1", "system", None, "note", &json!([]), None, None).unwrap()["id"].as_str().unwrap().to_owned();
        assert!(db.group_reaction_set("g-1", &id, None, "👍", true).unwrap());
        assert!(!db.group_reaction_set("g-1", &id, None, "👍", true).unwrap(), "a repeated request changes nothing");
        assert!(db.group_reaction_set("g-1", &id, Some(&ada), "👍", true).unwrap(), "each person has their own");
        for emoji in ["🎉", "✅"] { db.group_reaction_set("g-1", &id, None, emoji, true).unwrap(); }
        assert!(matches!(db.group_reaction_set("g-1", &id, None, "👀", true), Err(StorageError::AgentConflict)), "three from one person");
        assert!(matches!(db.group_reaction_set("g-1", &id, None, "🔥", true), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_reaction_set("g-1", &system, None, "👍", true), Err(StorageError::InvalidAgent)));
        assert!(matches!(db.group_reaction_set("g-2", &id, None, "👍", true), Err(StorageError::MessageCursorNotFound)), "only through its own group");
        assert!(db.group_reaction_set("g-1", &id, None, "👍", false).unwrap());
        let (page, _) = db.group_messages_page("g-1", None, 10).unwrap();
        let left: Vec<(&str, bool)> = page[0]["reactions"].as_array().unwrap().iter().map(|row| (row["emoji"].as_str().unwrap(), row["authorKind"] == "owner")).collect();
        assert_eq!(left, vec![("👍", false), ("🎉", true), ("✅", true)]);
    }

    #[test]
    fn a_repeated_owner_send_is_stored_once_and_the_schema_step_repeats_safely() {
        let (db, project, ada) = setup();
        db.group_create("g-1", "Design", &project, None, Some(&ada), std::slice::from_ref(&ada)).unwrap();
        ensure_groups_schema(&db.conn.lock().unwrap()).unwrap();
        let sent = db.group_owner_message_add("g-1", "hello", &json!([]), Some("m-12345678")).unwrap();
        assert!(matches!(db.group_owner_message_add("g-1", "hello", &json!([]), Some("m-12345678")), Err(StorageError::AgentConflict)));
        assert_eq!(db.group_message_by_client_id("g-1", "m-12345678").unwrap().unwrap()["id"], sent["id"]);
        for _ in 0..2 { db.group_owner_message_add("g-1", "no key", &json!([]), None).unwrap(); }
        assert_eq!(db.group_messages_page("g-1", None, 10).unwrap().0.len(), 3);
        assert_eq!(db.group_unseen_count("g-1", sent["seq"].as_i64().unwrap(), &ada, "s-ada").unwrap(), 2);
        assert!(db.group_last_replies().unwrap().is_empty(), "the owner's own messages are not news");
        db.group_message_add("g-1", "agent", Some(&ada), "mine", &json!([]), Some("s-ada"), Some("t")).unwrap();
        assert_eq!(db.group_unseen_count("g-1", sent["seq"].as_i64().unwrap(), &ada, "s-ada").unwrap(), 2, "its own reply is not news to it");
        assert!(db.group_last_replies().unwrap().contains_key("g-1"));
    }
}
