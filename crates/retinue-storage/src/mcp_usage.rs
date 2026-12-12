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
        let at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        c.execute(
            "INSERT INTO mcp_usage(at,source,tool,outcome,error_class,duration_ms,session_id) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![at, source, tool, outcome, error_class, duration_ms as i64, session_id],
        )?;
        Ok(())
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
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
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
        for class in ["process_error", "provider_unavailable", "timeout", "context", "unauthenticated"] {
            storage.update_turn_outcome("failure-turn", "error", Some(class)).unwrap();
            assert_eq!(storage.turn_failure_class("failure-turn").unwrap().as_deref(), Some(class), "{class}");
        }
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
