//! The local MCP usage log (11 December 2026).
//!
//! Every tool call over the Retinue MCP — the external server an outside coding
//! agent connects to, and the team bridge a bot calls — leaves one content-free
//! row: when, which surface, which tool, whether it succeeded, its error class,
//! how long it took and the conversation it was about. Message text, prompts,
//! file paths, arguments and tool output are never written. Settings reads a
//! summary from here; the diagnostics bundle carries the same summary.
//!
//! Nothing in this module can upload a row: there is no network code and no
//! caller that sends them anywhere. The opt-in telemetry sender (12 December
//! 2026) is a separate queue and never reads this table; this local log stays
//! local even when telemetry is on.

use super::{params, Connection, Storage, StorageError, Utc};
use chrono::SecondsFormat;
use serde_json::{json, Value};

/// The summary keeps at most this many tools, by calls.
const SUMMARY_TOOLS: usize = 40;
/// How long a usage row is kept: a day longer than the longest summary.
const USAGE_RETENTION_DAYS: i64 = 366;

/// Additive and idempotent, like every other `ensure_*` schema.
pub(super) fn ensure_mcp_usage_schema(c: &Connection) -> Result<(), StorageError> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS mcp_usage(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        at TEXT NOT NULL,
        source TEXT NOT NULL,
        tool TEXT NOT NULL,
        outcome TEXT NOT NULL,
        error_class TEXT,
        duration_ms INTEGER NOT NULL,
        session_id TEXT
    );
    CREATE INDEX IF NOT EXISTS idx_mcp_usage_at ON mcp_usage(at);
    CREATE INDEX IF NOT EXISTS idx_mcp_usage_tool ON mcp_usage(tool, at);",
    )?;
    // 22 December 2026 (C-10): which outside client made the call, by the name
    // it gave. Null for an in-app employee's call and for every older row.
    let has_client: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('mcp_usage') WHERE name='client')", [], |row| row.get(0))?;
    if !has_client { c.execute_batch("ALTER TABLE mcp_usage ADD COLUMN client TEXT;")?; }
    Ok(())
}

impl Storage {
    /// Records one call. Every field is metadata; a caller must never pass a
    /// message, a prompt, an argument, a path or tool output.
    pub fn mcp_usage_record(
        &self,
        source: &str,
        tool: &str,
        outcome: &str,
        error_class: Option<&str>,
        duration_ms: u64,
        session_id: Option<&str>,
    ) -> Result<(), StorageError> {
        self.mcp_usage_record_from(source, None, tool, outcome, error_class, duration_ms, session_id).map(|_| ())
    }

    /// The same row with the outside client's name, answering its id and time so
    /// a live copy of the row can carry both.
    #[allow(clippy::too_many_arguments)]
    pub fn mcp_usage_record_from(
        &self,
        source: &str,
        client: Option<&str>,
        tool: &str,
        outcome: &str,
        error_class: Option<&str>,
        duration_ms: u64,
        session_id: Option<&str>,
    ) -> Result<(i64, String), StorageError> {
        let at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO mcp_usage(at,source,tool,outcome,error_class,duration_ms,session_id,client) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![at, source, tool, outcome, error_class, duration_ms as i64, session_id, client],
        )?;
        Ok((c.last_insert_rowid(), at))
    }

    /// Drops rows older than any view reads: the summary goes back a year at most.
    pub fn mcp_usage_prune(&self) -> Result<usize, StorageError> {
        let cutoff = (Utc::now() - chrono::Duration::days(USAGE_RETENTION_DAYS)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.execute("DELETE FROM mcp_usage WHERE at<?1", [cutoff])?)
    }

    /// The newest outside calls that name their client, newest first, at most
    /// `limit` (500 at most). Time, client, action, outcome and duration only:
    /// the error class turns an error into a refusal and is not returned.
    pub fn mcp_activity(&self, limit: usize) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut statement = c.prepare(
            "SELECT id,at,client,tool,outcome,error_class,duration_ms FROM mcp_usage WHERE source='external' AND client IS NOT NULL ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map([limit.clamp(1, 500) as i64], |row| {
                let outcome: String = row.get(4)?;
                let refused = outcome == "refused" || (outcome != "ok" && row.get::<_, Option<String>>(5)?.as_deref() == Some("forbidden"));
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "at": row.get::<_, String>(1)?,
                    "client": row.get::<_, String>(2)?,
                    "action": row.get::<_, String>(3)?,
                    "outcome": if refused { "refused" } else if outcome == "ok" { "ok" } else { "error" },
                    "durationMs": row.get::<_, i64>(6)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Stored events of the given kinds after `after`, oldest first, at most
    /// `limit`; with no cursor, the newest `limit`. Each row is `{sequence, at,
    /// kind, payload}`; the caller turns a payload into ids and fixed words and
    /// never passes it on (`what_changed`, 22 December 2026).
    pub fn events_of_kinds(&self, after: Option<u64>, kinds: &[&str], limit: usize) -> Result<Vec<Value>, StorageError> {
        if kinds.is_empty() { return Ok(Vec::new()); }
        let marks = vec!["?"; kinds.len()].join(",");
        let order = if after.is_some() { "ASC" } else { "DESC" };
        let sql = format!("SELECT sequence,timestamp,event_type,payload FROM app_events WHERE event_type IN ({marks}) AND sequence>? ORDER BY sequence {order} LIMIT ?");
        let mut values: Vec<rusqlite::types::Value> = kinds.iter().map(|kind| rusqlite::types::Value::Text((*kind).to_owned())).collect();
        values.push(rusqlite::types::Value::Integer(after.unwrap_or(0).min(i64::MAX as u64) as i64));
        values.push(rusqlite::types::Value::Integer(limit.clamp(1, 2_000) as i64));
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare(&sql)?;
            let mut rows = statement
                .query_map(rusqlite::params_from_iter(values), |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?)))?
                .map(|row| row.map(|(sequence, at, kind, payload)| json!({"sequence": sequence, "at": at, "kind": kind, "payload": serde_json::from_str::<Value>(&payload).unwrap_or(Value::Null)})))
                .collect::<Result<Vec<_>, _>>()?;
            if after.is_none() { rows.reverse(); }
            Ok(rows)
        })
    }

    /// When each waiting card was first announced, by card id. A card whose
    /// announcement has been pruned is simply not in the map: its age is unknown.
    pub fn permission_announced_at(&self) -> Result<std::collections::HashMap<String, String>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare(
                "SELECT p.id, MIN(e.timestamp) FROM permission_requests p JOIN app_events e ON e.event_type='permission.requested' AND json_extract(e.payload,'$.id')=p.id WHERE p.status='pending' GROUP BY p.id",
            )?;
            let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?.collect::<Result<_, _>>()?;
            Ok(rows)
        })
    }

    /// The newest rows, for the Settings page and a diagnostics bundle. Metadata only.
    pub fn mcp_usage_recent(&self, limit: usize) -> Result<Vec<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut statement = c.prepare(
            "SELECT at,source,tool,outcome,error_class,duration_ms,session_id FROM mcp_usage ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map([limit.min(2_000) as i64], |row| {
                Ok(json!({
                    "at": row.get::<_, String>(0)?,
                    "source": row.get::<_, String>(1)?,
                    "tool": row.get::<_, String>(2)?,
                    "outcome": row.get::<_, String>(3)?,
                    "errorClass": row.get::<_, Option<String>>(4)?,
                    "durationMs": row.get::<_, i64>(5)?,
                    "sessionId": row.get::<_, Option<String>>(6)?,
                }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Calls, failure rates by tool and the slowest tools over the last `days`.
    /// It reads counts, outcomes and durations only.
    pub fn mcp_usage_summary(&self, days: i64) -> Result<Value, StorageError> {
        let days = days.clamp(1, 365);
        let since = (Utc::now() - chrono::Duration::days(days)).to_rfc3339_opts(SecondsFormat::Millis, true);
        self.read_in(&self.read_conn, |c| {
            let (calls, failures, last_at): (i64, i64, Option<String>) = c.query_row(
                "SELECT COUNT(*), COALESCE(SUM(CASE WHEN outcome<>'ok' THEN 1 ELSE 0 END),0), MAX(at) FROM mcp_usage WHERE at>=?1",
                [&since],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            let mut statement = c.prepare(
                "SELECT tool, COUNT(*), COALESCE(SUM(CASE WHEN outcome<>'ok' THEN 1 ELSE 0 END),0),
                        COALESCE(CAST(AVG(duration_ms) AS INTEGER),0), COALESCE(MAX(duration_ms),0)
                 FROM mcp_usage WHERE at>=?1 GROUP BY tool ORDER BY COUNT(*) DESC, tool LIMIT ?2",
            )?;
            let tools = statement
                .query_map(params![since, SUMMARY_TOOLS as i64], |row| {
                    let count: i64 = row.get(1)?;
                    let errors: i64 = row.get(2)?;
                    let avg: i64 = row.get(3)?;
                    let max: i64 = row.get(4)?;
                    Ok(json!({
                        "tool": row.get::<_, String>(0)?,
                        "calls": count,
                        "errors": errors,
                        "failureRate": if count == 0 { 0.0 } else { errors as f64 / count as f64 },
                        "avgMs": avg,
                        "maxMs": max,
                    }))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut slowest = tools.clone();
            slowest.sort_by(|a, b| b["avgMs"].as_i64().cmp(&a["avgMs"].as_i64()).then_with(|| b["maxMs"].as_i64().cmp(&a["maxMs"].as_i64())));
            slowest.truncate(10);
            let sources = {
                let mut statement = c.prepare("SELECT source, COUNT(*) FROM mcp_usage WHERE at>=?1 GROUP BY source")?;
                let rows = statement
                    .query_map([&since], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?;
                rows.into_iter().map(|(source, count)| (source, json!(count))).collect::<serde_json::Map<_, _>>()
            };
            Ok(json!({
                "localOnly": true,
                "days": days,
                "since": since,
                "calls": calls,
                "failures": failures,
                "failureRate": if calls == 0 { 0.0 } else { failures as f64 / calls as f64 },
                "lastAt": last_at,
                "tools": tools,
                "slowest": slowest,
                "sources": Value::Object(sources),
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_classified_failure_is_never_silently_written_as_null() {
        let storage = Storage::open_in_memory().unwrap();
        storage.create_session("failure-session", "rt", "codex", ".", "Failure").unwrap();
        storage.create_turn("failure-turn", "failure-session").unwrap();
        for class in ["process_error", "provider_unavailable", "timeout", "context", "unauthenticated", "usage_limit"] {
            storage.update_turn_outcome("failure-turn", "error", Some(class)).unwrap();
            assert_eq!(storage.turn_failure_class("failure-turn").unwrap().as_deref(), Some(class), "{class}");
        }
    }

    #[test]
    fn the_activity_list_names_the_client_and_stays_bounded() {
        let storage = Storage::open_in_memory().unwrap();
        storage.mcp_usage_record("team", "message_blob", "ok", None, 3, Some("s")).unwrap();
        storage.mcp_usage_record("external", "older_row", "ok", None, 3, None).unwrap();
        let (first, at) = storage.mcp_usage_record_from("external", Some("Claude Code"), "session.rename", "ok", None, 7, Some("s")).unwrap();
        storage.mcp_usage_record_from("external", Some("Codex"), "agent.create", "error", Some("forbidden"), 1, None).unwrap();
        storage.mcp_usage_record_from("external", Some("Codex"), "task.create", "error", Some("invalid_argument"), 1, None).unwrap();
        let rows = storage.mcp_activity(50).unwrap();
        assert_eq!(rows.len(), 3, "an employee's call and a row with no client are not outside activity");
        assert_eq!(rows[0]["outcome"], "error");
        assert_eq!(rows[1]["outcome"], "refused");
        assert_eq!(rows[2], json!({"id": first, "at": at, "client": "Claude Code", "action": "session.rename", "outcome": "ok", "durationMs": 7}));
        assert_eq!(storage.mcp_activity(1).unwrap().len(), 1);
        // The schema step runs on every open and adds the column once.
        let c = storage.conn.lock().unwrap();
        ensure_mcp_usage_schema(&c).unwrap();
    }

    #[test]
    fn events_of_kinds_reads_forward_from_a_cursor_and_the_newest_without_one() {
        let storage = Storage::open_in_memory().unwrap();
        for index in 0..5 { storage.push_event("task.changed", &json!({"task": {"id": index}})).unwrap(); }
        storage.push_event("message.delta", &json!({"delta": "private"})).unwrap();
        let newest = storage.events_of_kinds(None, &["task.changed"], 2).unwrap();
        assert_eq!(newest.iter().map(|row| row["payload"]["task"]["id"].clone()).collect::<Vec<_>>(), [json!(3), json!(4)]);
        let first = storage.events_of_kinds(Some(0), &["task.changed"], 2).unwrap();
        assert_eq!(first[0]["payload"]["task"]["id"], 0);
        let next = storage.events_of_kinds(first[1]["sequence"].as_u64(), &["task.changed"], 50).unwrap();
        assert_eq!(next.len(), 3);
        assert!(storage.events_of_kinds(None, &[], 10).unwrap().is_empty());
    }

    #[test]
    fn the_usage_log_drops_only_rows_no_summary_can_reach() {
        let storage = Storage::open_in_memory().unwrap();
        for tool in ["old", "kept"] { storage.mcp_usage_record("external", tool, "ok", None, 1, None).unwrap(); }
        let aged = |days: i64| (Utc::now() - chrono::Duration::days(days)).to_rfc3339_opts(SecondsFormat::Millis, true);
        for (tool, days) in [("old", 367), ("kept", 364)] {
            storage.conn.lock().unwrap().execute("UPDATE mcp_usage SET at=?1 WHERE tool=?2", params![aged(days), tool]).unwrap();
        }
        assert_eq!(storage.mcp_usage_prune().unwrap(), 1);
        assert_eq!(storage.mcp_usage_summary(365).unwrap()["calls"], 1);
    }

    #[test]
    fn the_usage_log_keeps_metadata_only_and_summarises_it() {
        let storage = Storage::open_in_memory().unwrap();
        storage.mcp_usage_record("external", "send_message", "ok", None, 12, Some("session-a")).unwrap();
        storage.mcp_usage_record("external", "wait_for_turn", "ok", None, 40, Some("session-a")).unwrap();
        storage.mcp_usage_record("team", "update_todos", "error", Some("conflict"), 0, Some("session-b")).unwrap();
        let summary = storage.mcp_usage_summary(7).unwrap();
        assert_eq!(summary["calls"], 3);
        assert_eq!(summary["failures"], 1);
        assert_eq!(summary["sources"]["external"], 2);
        let wait = summary["tools"].as_array().unwrap().iter().find(|row| row["tool"] == "wait_for_turn").unwrap();
        assert_eq!(wait["avgMs"], 40);
        assert_eq!(summary["slowest"][0]["tool"], "wait_for_turn");
        let rows = storage.mcp_usage_recent(10).unwrap();
        assert_eq!(rows[0]["tool"], "update_todos");
        assert_eq!(rows[0]["errorClass"], "conflict");
        assert_eq!(rows[0]["durationMs"], 0);
        // A row names no text: the columns are the tool, the outcome and the id.
        for row in &rows {
            let keys = row.as_object().expect("a row is an object").keys().map(String::as_str).collect::<Vec<_>>();
            assert!(keys.iter().all(|key| ["at", "source", "tool", "outcome", "errorClass", "durationMs", "sessionId"].contains(key)), "{keys:?}");
        }
        assert!(Value::Array(rows).to_string().len() < 2_000);
    }
}
