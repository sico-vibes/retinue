//! Notices that stay one row and are updated in place: the usage-limit notice
//! and the background-work notice. Their text is a plain fallback; the times,
//! steps and state live in `meta`.

use crate::{Storage, StorageError};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};

fn notice_row(
    id: String,
    session: String,
    sequence: i64,
    content: String,
    created_at: String,
    data: &str,
) -> Value {
    let data: Value = serde_json::from_str(data).unwrap_or(Value::Null);
    let mut message = json!({
        "id": id,
        "sessionId": session,
        "turnId": "",
        "sequence": sequence,
        "role": "notice",
        "content": content,
        "createdAt": created_at,
    });
    if let Some(meta) = data.get("meta") { message["meta"] = meta.clone(); }
    message
}

type StoredNotice = (String, i64, String, String, String);

fn latest_notice(c: &rusqlite::Connection, session: &str, kind: &str) -> Result<Option<StoredNotice>, StorageError> {
    Ok(c.query_row(
        "SELECT id,sequence,created_at,COALESCE(content,''),COALESCE(data,'{}') FROM messages WHERE session_id=?1 AND role='notice' AND json_extract(data,'$.meta.kind')=?2 ORDER BY sequence DESC LIMIT 1",
        params![session, kind],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).optional()?)
}

impl Storage {
    /// Create or update a conversation's one usage-limit notice. While the
    /// notice is still waiting or resumed it is the same row and its `attempts`
    /// count rises by one; a notice that already ended lets a later limit make
    /// a new row. `meta` carries kind/resetAt/guessed/source; this sets
    /// `attempts` and `state: "waiting"`.
    pub fn limit_notice_upsert(&self, session: &str, content: &str, meta: &Value) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if let Some((id, sequence, created_at, _, data)) = latest_notice(&c, session, "usage_limit")? {
            let stored: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
            let state = stored["meta"]["state"].as_str().unwrap_or("waiting");
            if state != "ended" {
                let attempts = stored["meta"]["attempts"].as_u64().unwrap_or(0) + 1;
                let mut next = meta.clone();
                if let Some(object) = next.as_object_mut() {
                    object.insert("attempts".into(), json!(attempts));
                    object.insert("state".into(), json!("waiting"));
                }
                let data = json!({"meta": next}).to_string();
                c.execute("UPDATE messages SET content=?2,data=?3 WHERE id=?1", params![id, content, data])?;
                return Ok(Some(notice_row(id, session.to_owned(), sequence, content.to_owned(), created_at, &data)));
            }
        }
        let exists: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)", [session], |r| r.get(0))?;
        if !exists { return Ok(None); }
        let sequence: i64 = c.query_row("SELECT COALESCE(MAX(sequence),0)+1 FROM messages WHERE session_id=?1", [session], |r| r.get(0))?;
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let mut next = meta.clone();
        if let Some(object) = next.as_object_mut() {
            object.insert("attempts".into(), json!(1));
            object.insert("state".into(), json!("waiting"));
        }
        let data = json!({"meta": next}).to_string();
        c.execute("INSERT INTO messages(id,session_id,turn_id,sequence,role,content,created_at,data) VALUES(?1,?2,NULL,?3,'notice',?4,?5,?6)", params![id, session, sequence, content, now, data])?;
        Ok(Some(notice_row(id, session.to_owned(), sequence, content.to_owned(), now, &data)))
    }

    /// Move the latest usage-limit notice to `state` (`waiting`, `resumed` or
    /// `ended`). `None` when there is no such notice or it already has that state.
    pub fn limit_notice_set_state(&self, session: &str, state: &str) -> Result<Option<Value>, StorageError> {
        self.notice_set_state(session, "usage_limit", state)
    }

    /// Move the latest notice of `kind` to `state`. Used for background work
    /// (`running` -> `done`) and a watchdog continuation (`running` -> `done`).
    pub fn notice_set_state(&self, session: &str, kind: &str, state: &str) -> Result<Option<Value>, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let Some((id, sequence, created_at, content, data)) = latest_notice(&c, session, kind)? else { return Ok(None); };
        let mut stored: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
        if stored["meta"]["state"].as_str() == Some(state) { return Ok(None); }
        if !stored["meta"].is_object() { stored["meta"] = json!({}); }
        stored["meta"]["state"] = json!(state);
        let data = stored.to_string();
        c.execute("UPDATE messages SET data=?2 WHERE id=?1", params![id, data])?;
        Ok(Some(notice_row(id, session.to_owned(), sequence, content, created_at, &data)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A database from before the owner-choice columns migrates without losing
    /// today's effective resume choice or a waiting window.
    #[test]
    fn migrating_the_current_schema_keeps_todays_limit_values() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-mig", "provider": "codex"})).unwrap();
        db.create_session("s-off", "rt-mig", "codex", ".", "Off").unwrap();
        db.create_session("s-on", "rt-mig", "codex", ".", "On").unwrap();
        db.set_setting("experimental.resumeAfterUsageLimits", &json!(false)).unwrap();
        let reset = "2030-01-01T00:00:00.000Z";
        db.watchdog_limit("s-off", Some(reset)).unwrap();
        db.watchdog_limit("s-on", Some(reset)).unwrap();
        // Before the new columns existed, s-on had been armed by the owner
        // while the global switch was off; s-off followed the global setting.
        db.session_limit_auto_resume("s-on", true).unwrap();
        {
            let c = db.conn.lock().unwrap();
            c.execute_batch("ALTER TABLE sessions DROP COLUMN limit_auto_resume_choice; ALTER TABLE sessions DROP COLUMN limit_guessed;").unwrap();
            c.execute("UPDATE sessions SET limit_auto_resume=0 WHERE id='s-off'", []).unwrap();
            c.execute("UPDATE sessions SET limit_auto_resume=1 WHERE id='s-on'", []).unwrap();
            crate::ensure_queue_schema(&c).unwrap();
            crate::ensure_queue_schema(&c).unwrap();
        }
        let off = db.session_event_summary("s-off").unwrap();
        let on = db.session_event_summary("s-on").unwrap();
        assert_eq!(off["limitedUntil"], reset);
        assert_eq!(on["limitedUntil"], reset);
        assert_eq!(off["limitAutoResume"], false, "follows the global switch it was seeded from");
        assert_eq!(on["limitAutoResume"], true, "the owner's armed choice is kept");
        assert_eq!(on["limitAutoResumeChoice"], true);
        assert_eq!(off["limitAutoResumeChoice"], Value::Null);
        assert_eq!(off["limitGuessed"], false);
        // A new episode follows the global switch for a conversation with no owner choice,
        // while the owner's own choice survives it.
        db.set_setting("experimental.resumeAfterUsageLimits", &json!(true)).unwrap();
        assert_eq!(db.session_event_summary("s-off").unwrap()["limitAutoResume"], false, "the running episode keeps its seed");
        db.watchdog_limit("s-off", Some(reset)).unwrap();
        db.watchdog_limit("s-on", Some(reset)).unwrap();
        assert_eq!(db.session_event_summary("s-off").unwrap()["limitAutoResume"], true, "null follows the global setting");
        assert_eq!(db.session_event_summary("s-on").unwrap()["limitAutoResume"], true);
        db.set_setting("experimental.resumeAfterUsageLimits", &json!(false)).unwrap();
        db.watchdog_limit("s-on", Some(reset)).unwrap();
        assert_eq!(db.session_event_summary("s-on").unwrap()["limitAutoResume"], true, "the owner's choice survives the global switch");
    }

    #[test]
    fn a_limit_notice_is_one_row_updated_in_place() {
        let db = Storage::open_in_memory().unwrap();
        db.upsert_runtime(&json!({"id": "rt-n", "provider": "codex"})).unwrap();
        db.create_session("s-n", "rt-n", "codex", ".", "Notice").unwrap();
        let meta = json!({"kind": "usage_limit", "resetAt": "2030-01-01T00:00:00.000Z", "guessed": false, "source": "provider"});
        let first = db.limit_notice_upsert("s-n", "Usage limit reached.", &meta).unwrap().unwrap();
        assert_eq!((first["meta"]["attempts"].clone(), first["meta"]["state"].clone()), (json!(1), json!("waiting")));
        let resumed = db.limit_notice_set_state("s-n", "resumed").unwrap().unwrap();
        assert_eq!((&resumed["id"], &resumed["meta"]["state"]), (&first["id"], &json!("resumed")));
        let second = db.limit_notice_upsert("s-n", "Usage limit reached.", &meta).unwrap().unwrap();
        assert_eq!(second["id"], first["id"], "one notice in one window");
        assert_eq!((second["meta"]["attempts"].clone(), second["meta"]["state"].clone()), (json!(2), json!("waiting")));
        let ended = db.limit_notice_set_state("s-n", "ended").unwrap().unwrap();
        assert_eq!(ended["meta"]["state"], "ended");
        let third = db.limit_notice_upsert("s-n", "Usage limit reached.", &meta).unwrap().unwrap();
        assert_ne!(third["id"], first["id"], "a later episode has its own notice");
        assert_eq!(third["meta"]["attempts"], 1);
    }
}
