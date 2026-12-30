//! Bounded conversation reads for `session_reader` (29 December 2026, lane C;
//! reworked 30 December 2026 after the Director's review).
//!
//! A conversation's weight is its tool output and file diffs; what the owner and
//! the agent said is tiny. These reads fetch only the turns a page covers and
//! never the stored `detail` body of a tool row for the compact views. Owner
//! messages and each turn's last assistant answer are selected per turn and
//! step counts come from `GROUP BY`, so no row cap can hide an answer.
//!
//! Nothing here changes a row or loads a whole transcript on the daemon's
//! writing connection: every read runs on the small-read connection, with the
//! same transaction-per-call rule as `Storage::read_in`.

use super::*;
use super::streaming::CONTENT_BARE;

/// The most characters of one message the reader reads from disk. The largest
/// reply is `maxTokens` 12,000, about 48 KB of text, so a longer message could
/// never be sent whole anyway; the tail is never read.
pub const READER_TEXT_CAP: usize = 48_000;
/// The most rows any bounded list read returns at once.
const MAX_READ_ROWS: usize = 500;
/// The most messages one `turn` view reads from disk (newest ones first).
const MAX_TURN_MESSAGES: usize = 5_000;

/// One item's place in the old item page: the time in epoch milliseconds (a
/// missing or unparsable time sorts last, `i64::MAX`), then a kind group (0
/// tool, 1 failed turn, 2 message), then the table's own row number or sequence.
/// This is a total order: two steps in the same millisecond, or a step and a
/// message at the same instant, never compare equal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct OrderKey {
    pub time: i64,
    pub group: u8,
    pub tie: i64,
}

/// Which side of a cursor the legacy page wants.
#[derive(Clone, Copy, Debug)]
pub enum ReaderSide {
    /// The newest items.
    Newest,
    /// Items strictly older than this key.
    OlderThan(OrderKey),
    /// Items strictly newer than this key.
    NewerThan(OrderKey),
}

/// Milliseconds since the epoch, parsed by SQLite from an RFC 3339 text column:
/// `Z`, `+00:00` and any fractional precision compare as one instant. A NULL or
/// unreadable value sorts after every real time.
fn time_ms(expr: &str) -> String {
    format!("(CASE WHEN strftime('%Y-%m-%dT%H:%M:%f',{expr}) IS NULL THEN 9223372036854775807 ELSE CAST(strftime('%s',{expr}) AS INTEGER)*1000 + CAST(substr(strftime('%f',{expr}),4,3) AS INTEGER) END)")
}

fn side_clause(time_expr: &str, group: u8, tie_expr: &str, side: &ReaderSide, first: usize) -> (String, Vec<rusqlite::types::Value>) {
    match side {
        ReaderSide::Newest => (String::new(), Vec::new()),
        ReaderSide::OlderThan(key) => (
            format!("({time_expr} < ?{first} OR ({time_expr} = ?{first} AND (?{} > {group} OR (?{} = {group} AND {tie_expr} < ?{}))))", first + 1, first + 1, first + 2),
            vec![key.time.into(), (key.group as i64).into(), key.tie.into()],
        ),
        ReaderSide::NewerThan(key) => (
            format!("({time_expr} > ?{first} OR ({time_expr} = ?{first} AND (?{} < {group} OR (?{} = {group} AND {tie_expr} > ?{}))))", first + 1, first + 1, first + 2),
            vec![key.time.into(), (key.group as i64).into(), key.tie.into()],
        ),
    }
}

fn message_json(time_expr: &str) -> String {
    format!("json_object('id',id,'turnId',turn_id,'sequence',sequence,'role',role,'content',CASE WHEN length(assembled)>?2 THEN substr(assembled,1,?2) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?2 THEN 'true' ELSE 'false' END),'createdAt',created_at,'meta',json_extract(data,'$.meta'),'attachments',json_extract(data,'$.attachments'),'_kTime',{time_expr},'_kGroup',2,'_kTie',sequence)")
}

fn tool_json(time_expr: &str) -> String {
    format!("json_object('id',id,'sessionId',session_id,'turnId',turn_id,'kind',json_extract(data,'$.kind'),'title',json_extract(data,'$.title'),'state',state,'startedAt',json_extract(data,'$.startedAt'),'completedAt',json_extract(data,'$.completedAt'),'parentToolCallId',json_extract(data,'$.parentToolCallId'),'detail',json(COALESCE(json_extract(data,'$.detail'),'{{}}')),'_kTime',{time_expr},'_kGroup',0,'_kTie',tool_calls.rowid)")
}

fn turn_json(time_expr: &str) -> String {
    format!("json_object('id',t.id,'state',t.state,'createdAt',t.created_at,'completedAt',t.completed_at,'failureClass',COALESCE(t.failure_class_v2,t.failure_class),'failureStep',json_extract(t.data,'$.failureStep'),'failureMessage',CASE COALESCE(t.failure_class_v2,t.failure_class) WHEN 'context' THEN 'Context window is full. Start a new conversation.' WHEN 'timeout' THEN 'The provider stopped making progress before the turn completed.' WHEN 'permission_denied' THEN 'A required permission was denied.' WHEN 'cancelled' THEN 'The turn was cancelled.' WHEN 'budget_stop' THEN 'The turn stopped because an applicable budget was reached.' WHEN 'config_unsupported' THEN 'Requested execution settings were unsupported.' WHEN 'provider_error' THEN 'The provider reported a turn error.' WHEN 'process_error' THEN 'The coding agent stopped unexpectedly.' WHEN 'other' THEN 'The turn could not be completed.' ELSE NULL END,'_kTime',{time_expr},'_kGroup',1,'_kTie',t.rowid)")
}

/// The turn row the reader builds on, with the plain sentence for a failure.
const TURN_JSON: &str = "json_object('id',t.id,'state',t.state,'createdAt',t.created_at,'completedAt',t.completed_at,'failureClass',COALESCE(t.failure_class_v2,t.failure_class),'failureStep',json_extract(t.data,'$.failureStep'),'failureMessage',CASE COALESCE(t.failure_class_v2,t.failure_class) WHEN 'context' THEN 'Context window is full. Start a new conversation.' WHEN 'timeout' THEN 'The provider stopped making progress before the turn completed.' WHEN 'permission_denied' THEN 'A required permission was denied.' WHEN 'cancelled' THEN 'The turn was cancelled.' WHEN 'budget_stop' THEN 'The turn stopped because an applicable budget was reached.' WHEN 'config_unsupported' THEN 'Requested execution settings were unsupported.' WHEN 'provider_error' THEN 'The provider reported a turn error.' WHEN 'process_error' THEN 'The coding agent stopped unexpectedly.' WHEN 'other' THEN 'The turn could not be completed.' ELSE NULL END)";

impl Storage {
    /// How many real turns a conversation has.
    pub fn session_reader_turn_count(&self, id: &str) -> Result<i64, StorageError> {
        self.read_in(&self.read_conn, |c| {
            Ok(c.query_row("SELECT COUNT(*) FROM turns WHERE session_id=?1", [id], |r| r.get::<_, i64>(0))?.max(0))
        })
    }

    /// The newest `limit` turns of a conversation, newest first, or the newest
    /// `limit` strictly older than `before_turn_id`. A missing anchor is
    /// [`StorageError::MessageCursorNotFound`].
    pub fn session_reader_turns(&self, id: &str, before_turn_id: Option<&str>, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, MAX_READ_ROWS) as i64;
        self.read_in(&self.read_conn, |c| {
            let rows = match before_turn_id {
                Some(before) => {
                    let anchor: Option<(String, i64)> = c.query_row("SELECT created_at,rowid FROM turns WHERE session_id=?1 AND id=?2", params![id, before], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
                    let (created, rowid) = anchor.ok_or(StorageError::MessageCursorNotFound)?;
                    let sql = format!("SELECT {TURN_JSON} FROM turns t WHERE t.session_id=?1 AND (t.created_at<?2 OR (t.created_at=?2 AND t.rowid<?3)) ORDER BY t.created_at DESC,t.rowid DESC LIMIT ?4");
                    let mut statement = c.prepare(&sql)?;
                    let found = statement.query_map(params![id, created, rowid, limit], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    found
                }
                None => {
                    let sql = format!("SELECT {TURN_JSON} FROM turns t WHERE t.session_id=?1 ORDER BY t.created_at DESC,t.rowid DESC LIMIT ?2");
                    let mut statement = c.prepare(&sql)?;
                    let found = statement.query_map(params![id, limit], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
                    found
                }
            };
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// One turn's row, or `None`.
    pub fn session_reader_turn(&self, id: &str, turn_id: &str) -> Result<Option<Value>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let sql = format!("SELECT {TURN_JSON} FROM turns t WHERE t.session_id=?1 AND t.id=?2");
            let raw: Option<String> = c.query_row(&sql, params![id, turn_id], |row| row.get(0)).optional()?;
            raw.map(|text| Ok(serde_json::from_str::<Value>(&text)?)).transpose()
        })
    }

    /// How many turns are newer than `turn_id`, so an outline page can number
    /// each turn from the start of the conversation.
    pub fn session_reader_turns_newer_count(&self, id: &str, turn_id: &str) -> Result<i64, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let anchor: Option<(String, i64)> = c.query_row("SELECT created_at,rowid FROM turns WHERE session_id=?1 AND id=?2", params![id, turn_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let Some((created, rowid)) = anchor else { return Err(StorageError::MessageCursorNotFound); };
            Ok(c.query_row("SELECT COUNT(*) FROM turns WHERE session_id=?1 AND (created_at>?2 OR (created_at=?2 AND rowid>?3))", params![id, created, rowid], |r| r.get::<_, i64>(0))?.max(0))
        })
    }

    /// The owner's messages (`role = 'user'`) of the given turns, oldest first.
    pub fn session_reader_owner_messages(&self, id: &str, turn_ids: &[String]) -> Result<Vec<Value>, StorageError> {
        if turn_ids.is_empty() { return Ok(Vec::new()); }
        let turns = serde_json::to_string(turn_ids)?;
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH selected AS MATERIALIZED (SELECT id,turn_id,role,created_at,sequence,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND turn_id IN (SELECT value FROM json_each(?3)) AND role='user') SELECT json_object('id',id,'turnId',turn_id,'role',role,'content',CASE WHEN length(assembled)>?2 THEN substr(assembled,1,?2) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?2 THEN 'true' ELSE 'false' END),'createdAt',created_at) FROM selected ORDER BY sequence");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, READER_TEXT_CAP as i64, turns], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// Each turn's last non-empty assistant message, selected per turn so a
    /// turn with hundreds of assistant messages still gives its final answer.
    pub fn session_reader_final_answers(&self, id: &str, turn_ids: &[String]) -> Result<Vec<Value>, StorageError> {
        if turn_ids.is_empty() { return Ok(Vec::new()); }
        let turns = serde_json::to_string(turn_ids)?;
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH ranked AS MATERIALIZED (SELECT id,turn_id,sequence,role,created_at,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND turn_id IN (SELECT value FROM json_each(?3)) AND role='assistant'), picked AS (SELECT id,turn_id,sequence,role,created_at,assembled,ROW_NUMBER() OVER (PARTITION BY turn_id ORDER BY sequence DESC) AS rn FROM ranked WHERE trim(COALESCE(assembled,''))<>'') SELECT json_object('id',id,'turnId',turn_id,'role',role,'content',CASE WHEN length(assembled)>?2 THEN substr(assembled,1,?2) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?2 THEN 'true' ELSE 'false' END),'createdAt',created_at) FROM picked WHERE rn=1 ORDER BY sequence");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, READER_TEXT_CAP as i64, turns], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// A turn's messages (user, assistant and notice), in order: every owner
    /// message plus the newest `MAX_TURN_MESSAGES` rows, so a very long turn
    /// still carries its opening owner message and its final answer.
    pub fn session_reader_turn_messages(&self, id: &str, turn_id: &str) -> Result<Vec<Value>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH newest AS (SELECT id FROM messages WHERE session_id=?1 AND turn_id=?2 AND role IN ('user','assistant','notice') ORDER BY sequence DESC LIMIT ?4), selected AS MATERIALIZED (SELECT id,turn_id,sequence,role,created_at,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND turn_id=?2 AND role IN ('user','assistant','notice') AND (role='user' OR id IN (SELECT id FROM newest))) SELECT json_object('id',id,'turnId',turn_id,'sequence',sequence,'role',role,'content',CASE WHEN length(assembled)>?3 THEN substr(assembled,1,?3) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?3 THEN 'true' ELSE 'false' END),'createdAt',created_at) FROM selected ORDER BY sequence");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, turn_id, READER_TEXT_CAP as i64, MAX_TURN_MESSAGES as i64], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// Step counts of the given turns, grouped by turn and category. No row cap:
    /// a turn with thousands of steps still counts every one.
    pub fn session_reader_step_counts(&self, id: &str, turn_ids: &[String]) -> Result<Vec<Value>, StorageError> {
        if turn_ids.is_empty() { return Ok(Vec::new()); }
        let turns = serde_json::to_string(turn_ids)?;
        self.read_in(&self.read_conn, |c| {
            let kind = "lower(COALESCE(json_extract(data,'$.kind'),''))";
            let title = "lower(COALESCE(json_extract(data,'$.title'),''))";
            let category = format!(
                "CASE WHEN {kind} IN ('commandexecution','exec','execute','shell','bash','command','terminal') THEN 'commands' \
                 WHEN {kind} IN ('edit','write','file_edit','file_write','filechange','notebookedit','apply_patch','patch') THEN 'edits' \
                 WHEN {kind} IN ('websearch','search','web_search','fetch','webfetch','codesearch','grep','glob') THEN 'searches' \
                 WHEN {kind} IN ('read','imageview','notebook_read','notebookread','list','ls') THEN 'reads' \
                 WHEN {title} LIKE 'searched%' THEN 'searches' \
                 WHEN {title} LIKE 'ran %' THEN 'commands' \
                 WHEN {title} LIKE 'edited%' OR {title} LIKE 'wrote%' OR {title} LIKE 'worked on%' THEN 'edits' \
                 WHEN {title} LIKE 'read %' THEN 'reads' \
                 ELSE 'other' END"
            );
            let sql = format!("SELECT json_object('turnId',turn_id,'category',{category},'count',COUNT(*)) FROM tool_calls WHERE session_id=?1 AND turn_id IN (SELECT value FROM json_each(?2)) GROUP BY turn_id,{category}");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, turns], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// The newest `limit` tool rows of one turn, oldest first, with their titles
    /// and whether Lane D cleared their output (`outputRemoved: true` at the top
    /// of the row's data), never the detail body.
    pub fn session_reader_tool_titles(&self, id: &str, turn_id: &str, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, MAX_READ_ROWS) as i64;
        self.read_in(&self.read_conn, |c| {
            let sql = "SELECT json_object('id',id,'turnId',turn_id,'kind',json_extract(data,'$.kind'),'title',json_extract(data,'$.title'),'state',state,'startedAt',json_extract(data,'$.startedAt'),'outputRemoved',json(CASE WHEN json_type(data,'$.outputRemoved')='true' THEN 'true' ELSE 'false' END)) FROM tool_calls WHERE session_id=?1 AND turn_id=?2 ORDER BY rowid DESC LIMIT ?3";
            let mut statement = c.prepare(sql)?;
            let rows = statement.query_map(params![id, turn_id, limit], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            let mut parsed: Vec<Value> = rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect::<Result<Vec<_>, StorageError>>()?;
            parsed.reverse();
            Ok(parsed)
        })
    }

    /// How many files each of the given turns changed, as `{turnId, count}`.
    pub fn session_reader_file_counts(&self, id: &str, turn_ids: &[String]) -> Result<Vec<Value>, StorageError> {
        if turn_ids.is_empty() { return Ok(Vec::new()); }
        let turns = serde_json::to_string(turn_ids)?;
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare("SELECT json_object('turnId',turn_id,'count',COUNT(*)) FROM file_changes WHERE session_id=?1 AND turn_id IN (SELECT value FROM json_each(?2)) GROUP BY turn_id")?;
            let rows = statement.query_map(params![id, turns], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// The light index of messages with no turn (`turn_id` NULL or empty):
    /// id, role, sequence and time only, never their text. The reader groups
    /// imported history from this and loads text only for the groups a page shows.
    pub fn session_reader_orphan_index(&self, id: &str) -> Result<Vec<Value>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let sql = "SELECT json_object('id',id,'role',role,'sequence',sequence,'createdAt',created_at) FROM messages WHERE session_id=?1 AND (turn_id IS NULL OR turn_id='') AND role!='thinking' ORDER BY sequence";
            let mut statement = c.prepare(sql)?;
            let rows = statement.query_map([id], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// The text of the named messages only (capped per message), in order.
    pub fn session_reader_messages_by_ids(&self, id: &str, ids: &[String]) -> Result<Vec<Value>, StorageError> {
        if ids.is_empty() { return Ok(Vec::new()); }
        let ids = serde_json::to_string(ids)?;
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH selected AS MATERIALIZED (SELECT id,turn_id,sequence,role,created_at,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND id IN (SELECT value FROM json_each(?3))) SELECT json_object('id',id,'turnId',COALESCE(turn_id,''),'sequence',sequence,'role',role,'content',CASE WHEN length(assembled)>?2 THEN substr(assembled,1,?2) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?2 THEN 'true' ELSE 'false' END),'createdAt',created_at) FROM selected ORDER BY sequence");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, READER_TEXT_CAP as i64, ids], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// The last non-empty assistant message among the named messages, if any.
    pub fn session_reader_last_nonempty_assistant(&self, id: &str, ids: &[String]) -> Result<Option<Value>, StorageError> {
        if ids.is_empty() { return Ok(None); }
        let ids = serde_json::to_string(ids)?;
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH selected AS MATERIALIZED (SELECT id,turn_id,sequence,role,created_at,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND role='assistant' AND id IN (SELECT value FROM json_each(?3))) SELECT json_object('id',id,'turnId',COALESCE(turn_id,''),'sequence',sequence,'role',role,'content',CASE WHEN length(assembled)>?2 THEN substr(assembled,1,?2) ELSE assembled END,'contentClipped',json(CASE WHEN length(assembled)>?2 THEN 'true' ELSE 'false' END),'createdAt',created_at) FROM selected WHERE trim(COALESCE(assembled,''))<>'' ORDER BY sequence DESC LIMIT 1");
            let raw: Option<String> = c.query_row(&sql, params![id, READER_TEXT_CAP as i64, ids], |row| row.get(0)).optional()?;
            raw.map(|text| Ok(serde_json::from_str::<Value>(&text)?)).transpose()
        })
    }

    /// How many synthetic turns the orphan messages make: each owner (`user`)
    /// message starts one, and non-owner messages before the first owner message
    /// make one earlier group.
    pub fn session_reader_orphan_group_count(&self, id: &str) -> Result<i64, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let users: i64 = c.query_row("SELECT COUNT(*) FROM messages WHERE session_id=?1 AND (turn_id IS NULL OR turn_id='') AND role='user'", [id], |r| r.get(0))?;
            let any: i64 = c.query_row("SELECT COUNT(*) FROM messages WHERE session_id=?1 AND (turn_id IS NULL OR turn_id='') AND role!='thinking'", [id], |r| r.get(0))?;
            if any == 0 { return Ok(0); }
            if users == 0 { return Ok(1); }
            let first_user: Option<i64> = c.query_row("SELECT MIN(sequence) FROM messages WHERE session_id=?1 AND (turn_id IS NULL OR turn_id='') AND role='user'", [id], |r| r.get(0))?;
            let leading: bool = match first_user {
                Some(at) => c.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE session_id=?1 AND (turn_id IS NULL OR turn_id='') AND role!='user' AND role!='thinking' AND sequence<?2)", params![id, at], |r| r.get::<_, i64>(0))? != 0,
                None => false,
            };
            Ok(users + i64::from(leading))
        })
    }

    /// Messages of the conversation matching `needle` (ASCII case-insensitive),
    /// newest first, at most `limit`. SQL takes the characters around the match
    /// (`instr`/`substr`, counted in characters) so a match deep in a long
    /// message still comes back with its text.
    pub fn session_reader_find(&self, id: &str, needle: &str, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, 20) as i64;
        self.read_in(&self.read_conn, |c| {
            let sql = format!("WITH texts AS MATERIALIZED (SELECT id,turn_id,sequence,role,created_at,{CONTENT_BARE} AS assembled FROM messages WHERE session_id=?1 AND role IN ('user','assistant','notice')) SELECT json_object('id',id,'turnId',turn_id,'sequence',sequence,'role',role,'content',substr(assembled, max(1, instr(lower(assembled), lower(?2)) - 70), 420),'createdAt',created_at) FROM texts WHERE instr(lower(assembled),lower(?2))>0 ORDER BY sequence DESC LIMIT ?3");
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(params![id, needle, limit], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// The place of an item in the old page's total order: a message by its id,
    /// a tool row by its id, or a failed turn as `<turnId>-error`.
    pub fn session_reader_key(&self, id: &str, item_id: &str) -> Result<Option<OrderKey>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let msg_sql = format!("SELECT {}, sequence FROM messages WHERE session_id=?1 AND id=?2", time_ms("created_at"));
            if let Some((time, tie)) = c.query_row(&msg_sql, params![id, item_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional()? {
                return Ok(Some(OrderKey { time, group: 2, tie }));
            }
            let tool_sql = format!("SELECT {}, rowid FROM tool_calls WHERE session_id=?1 AND id=?2", time_ms("json_extract(data,'$.startedAt')"));
            if let Some((time, tie)) = c.query_row(&tool_sql, params![id, item_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional()? {
                return Ok(Some(OrderKey { time, group: 0, tie }));
            }
            if let Some(turn_id) = item_id.strip_suffix("-error") {
                let turn_sql = format!("SELECT {}, rowid FROM turns WHERE session_id=?1 AND id=?2", time_ms("completed_at"));
                if let Some((time, tie)) = c.query_row(&turn_sql, params![id, turn_id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).optional()? {
                    return Ok(Some(OrderKey { time, group: 1, tie }));
                }
            }
            Ok(None)
        })
    }

    /// A bounded pool of message rows on one side of a cursor, each carrying
    /// `_kTime`, `_kGroup` and `_kTie` for the total order. The order keys are
    /// computed once in a small inner query; only the chosen rows build their
    /// JSON (and read their text).
    pub fn session_reader_pool_messages(&self, id: &str, side: ReaderSide, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, MAX_READ_ROWS * 2) as i64;
        let time = time_ms("created_at");
        // ?2 is the outer text cap; cursor parameters start at ?3.
        let (clause, mut extra) = side_clause("k", 2, "seq", &side, 3);
        let dir = match side { ReaderSide::NewerThan(_) => "ASC", _ => "DESC" };
        let limit_pos = 3 + extra.len();
        let chosen = format!(
            "SELECT rid, seq, k FROM (SELECT rowid AS rid, sequence AS seq, {time} AS k FROM messages WHERE session_id=?1 AND role!='thinking'){} ORDER BY k {dir}, seq {dir} LIMIT ?{limit_pos}",
            if clause.is_empty() { String::new() } else { format!(" WHERE {clause}") }
        );
        let sql = format!("WITH picked AS MATERIALIZED (SELECT messages.id,messages.turn_id,messages.sequence,messages.role,messages.created_at,messages.data,{CONTENT_BARE} AS assembled,chosen.k AS k FROM messages JOIN ({chosen}) chosen ON messages.rowid=chosen.rid) SELECT {} FROM picked ORDER BY k {dir}, sequence {dir}", message_json("k"));
        let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(id.to_owned()), (READER_TEXT_CAP as i64).into()];
        values.append(&mut extra);
        values.push(limit.into());
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(values), |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// A bounded pool of tool rows on one side of a cursor (with their stored
    /// detail, for the old page's title derivation and a machine's work log).
    /// The time order is computed on a small key row first, so the detail body
    /// of every row is never turned into JSON just to be sorted and dropped.
    pub fn session_reader_pool_tools(&self, id: &str, side: ReaderSide, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, MAX_READ_ROWS * 2) as i64;
        let time = time_ms("json_extract(data,'$.startedAt')");
        let (clause, mut extra) = side_clause("k", 0, "rid", &side, 2);
        let dir = match side { ReaderSide::NewerThan(_) => "ASC", _ => "DESC" };
        let limit_pos = 2 + extra.len();
        let chosen = format!(
            "SELECT rid, k FROM (SELECT rowid AS rid, {time} AS k FROM tool_calls WHERE session_id=?1){} ORDER BY k {dir}, rid {dir} LIMIT ?{limit_pos}",
            if clause.is_empty() { String::new() } else { format!(" WHERE {clause}") }
        );
        let sql = format!("SELECT {} FROM tool_calls JOIN ({chosen}) chosen ON tool_calls.rowid=chosen.rid ORDER BY chosen.k {dir}, chosen.rid {dir}", tool_json("chosen.k"));
        let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(id.to_owned())];
        values.append(&mut extra);
        values.push(limit.into());
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(values), |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect()
        })
    }

    /// A bounded pool of failed turns (with their recorded error detail) on one
    /// side of a cursor.
    pub fn session_reader_pool_errors(&self, id: &str, side: ReaderSide, limit: usize) -> Result<Vec<Value>, StorageError> {
        let limit = limit.clamp(1, MAX_READ_ROWS * 2) as i64;
        let time = time_ms("completed_at");
        let (clause, mut extra) = side_clause("k", 1, "rid", &side, 2);
        let dir = match side { ReaderSide::NewerThan(_) => "ASC", _ => "DESC" };
        let limit_pos = 2 + extra.len();
        let chosen = format!(
            "SELECT rid, k FROM (SELECT rowid AS rid, {time} AS k FROM turns WHERE session_id=?1 AND state='error'){} ORDER BY k {dir}, rid {dir} LIMIT ?{limit_pos}",
            if clause.is_empty() { String::new() } else { format!(" WHERE {clause}") }
        );
        let sql = format!("SELECT {} FROM turns t JOIN ({chosen}) chosen ON t.rowid=chosen.rid ORDER BY chosen.k {dir}, chosen.rid {dir}", turn_json("chosen.k"));
        let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(id.to_owned())];
        values.append(&mut extra);
        values.push(limit.into());
        self.read_in(&self.read_conn, |c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(values), |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            let mut turns: Vec<Value> = rows.into_iter().map(|text| Ok(serde_json::from_str::<Value>(&text)?)).collect::<Result<Vec<_>, StorageError>>()?;
            let mut detail = c.prepare("SELECT json_extract(payload,'$.detail') FROM app_events WHERE event_type='turn.error' AND json_valid(payload) AND json_extract(payload,'$.turnId')=?1 ORDER BY sequence DESC LIMIT 1")?;
            for turn in turns.iter_mut() {
                let turn_id = turn["id"].as_str().unwrap_or("").to_owned();
                let raw: Option<String> = detail.query_row([&turn_id], |row| row.get::<_, Option<String>>(0)).optional()?.flatten();
                turn["detail"] = match raw {
                    Some(text) => serde_json::from_str(&text).unwrap_or(Value::String(text)),
                    None => Value::Null,
                };
            }
            Ok(turns)
        })
    }

    /// Whether any page item (message, step or failed turn) lies strictly beyond
    /// `key` in that direction. A page ends exactly when this is false.
    pub fn session_reader_exists_beyond(&self, id: &str, newer: bool, key: OrderKey) -> Result<bool, StorageError> {
        let side = if newer { ReaderSide::NewerThan(key) } else { ReaderSide::OlderThan(key) };
        self.read_in(&self.read_conn, |c| {
            let checks: [(&str, String, String, usize); 3] = [
                ("messages", time_ms("created_at"), "sequence".to_owned(), 2),
                ("tool_calls", time_ms("json_extract(data,'$.startedAt')"), "rowid".to_owned(), 2),
                ("turns", time_ms("completed_at"), "rowid".to_owned(), 2),
            ];
            for (table, time, tie, first) in checks {
                let (clause, extra) = side_clause(&time, if table == "messages" { 2 } else if table == "turns" { 1 } else { 0 }, &tie, &side, first);
                let sql = format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE session_id=?1{} AND {clause})", if table == "messages" { " AND role!='thinking'" } else if table == "turns" { " AND state='error'" } else { "" });
                let mut values: Vec<rusqlite::types::Value> = vec![rusqlite::types::Value::Text(id.to_owned())];
                values.extend(extra);
                if c.query_row(&sql, rusqlite::params_from_iter(values), |r| r.get::<_, i64>(0))? != 0 { return Ok(true); }
            }
            Ok(false)
        })
    }

    /// The number of messages the old page counts as items.
    pub fn session_reader_message_count(&self, id: &str) -> Result<i64, StorageError> {
        self.read_in(&self.read_conn, |c| Ok(c.query_row("SELECT COUNT(*) FROM messages WHERE session_id=?1 AND role!='thinking'", [id], |r| r.get::<_, i64>(0))?))
    }

    /// The number of tool rows and failed turns the old page counts as items.
    pub fn session_reader_tool_and_error_count(&self, id: &str) -> Result<i64, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let tools: i64 = c.query_row("SELECT COUNT(*) FROM tool_calls WHERE session_id=?1", [id], |r| r.get(0))?;
            let errors: i64 = c.query_row("SELECT COUNT(*) FROM turns WHERE session_id=?1 AND state='error'", [id], |r| r.get(0))?;
            Ok(tools + errors)
        })
    }

    /// The title of the step a conversation is running right now, if any, for
    /// the one-phrase "doing now" of a list row without loading the transcript.
    pub fn session_running_tool_title(&self, id: &str) -> Result<Option<String>, StorageError> {
        self.read_in(&self.read_conn, |c| {
            let raw: Option<String> = c.query_row(
                "SELECT json_extract(data,'$.title') FROM tool_calls WHERE session_id=?1 AND state IN ('running','started','pending','in_progress') ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| r.get(0),
            ).optional()?;
            Ok(raw.map(|title| title.trim().to_owned()).filter(|title| !title.is_empty()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db_with_unfolded_pieces() -> (Storage, String, String, String) {
        let db = Storage::open_in_memory().unwrap();
        db.create_session("stream", "rt-test", "codex", ".", "Streaming").unwrap();
        db.create_turn("stream-turn", "stream").unwrap();
        // The owner message and the newest assistant reply exist only as pieces;
        // an older assistant row with folded text must not hide the newer one.
        let owner = db.append_typed_message_piece("stream", "stream-turn", "user", "Owner asks ").unwrap();
        db.append_typed_message_piece("stream", "stream-turn", "user", "about streaming").unwrap();
        let earlier = db.append_message("stream", "stream-turn", "assistant", "Earlier assistant text").unwrap();
        let streamed = db.append_message_piece_block("stream", "stream-turn", "The answer ", true).unwrap();
        db.append_message_piece_block("stream", "stream-turn", "spans pieces.", false).unwrap();
        assert!(db.message_piece_count("stream").unwrap() >= 4, "the pieces are still unfolded");
        let streamed_id = streamed["id"].as_str().unwrap().to_owned();
        let earlier_id = earlier["id"].as_str().unwrap().to_owned();
        let owner_id = owner["id"].as_str().unwrap().to_owned();
        (db, owner_id, earlier_id, streamed_id)
    }

    #[test]
    fn every_reader_assembles_unfolded_pieces() {
        let (db, owner_id, earlier_id, streamed_id) = db_with_unfolded_pieces();
        let turn_ids = vec!["stream-turn".to_owned()];

        let owners = db.session_reader_owner_messages("stream", &turn_ids).unwrap();
        assert_eq!(owners.len(), 1);
        assert_eq!(owners[0]["content"], "Owner asks about streaming");

        let answers = db.session_reader_final_answers("stream", &turn_ids).unwrap();
        assert_eq!(answers.len(), 1, "one final answer per turn: {answers:?}");
        assert_eq!(answers[0]["id"], streamed_id.as_str());
        assert_eq!(answers[0]["content"], "The answer spans pieces.");

        let turn = db.session_reader_turn_messages("stream", "stream-turn").unwrap();
        let texts: Vec<(&str, &str)> = turn.iter().map(|message| (message["role"].as_str().unwrap(), message["content"].as_str().unwrap())).collect();
        assert_eq!(
            texts,
            vec![
                ("user", "Owner asks about streaming"),
                ("assistant", "Earlier assistant text"),
                ("assistant", "The answer spans pieces."),
            ]
        );

        let by_ids = db.session_reader_messages_by_ids("stream", &[owner_id.clone(), streamed_id.clone()]).unwrap();
        assert_eq!(by_ids[0]["content"], "Owner asks about streaming");
        assert_eq!(by_ids[1]["content"], "The answer spans pieces.");

        let last = db.session_reader_last_nonempty_assistant("stream", &[earlier_id, streamed_id.clone()]).unwrap().unwrap();
        assert_eq!(last["id"], streamed_id.as_str());
        assert_eq!(last["content"], "The answer spans pieces.");

        let found = db.session_reader_find("stream", "answer spans", 10).unwrap();
        assert_eq!(found.len(), 1, "a match across two pieces: {found:?}");
        assert_eq!(found[0]["id"], streamed_id.as_str());
        assert!(found[0]["content"].as_str().unwrap().contains("answer spans pieces"), "{found:?}");

        let pool = db.session_reader_pool_messages("stream", ReaderSide::Newest, 10).unwrap();
        let streamed = pool.iter().find(|row| row["id"] == streamed_id.as_str()).expect("the streamed row is in the pool");
        assert_eq!(streamed["content"], "The answer spans pieces.");
        let owner = pool.iter().find(|row| row["id"] == owner_id.as_str()).expect("the owner row is in the pool");
        assert_eq!(owner["content"], "Owner asks about streaming");
    }

    /// A guard for future readers: `session_read.rs` may only read message text
    /// through the assembled expression, never a bare `messages.content`. JSON
    /// keys in single quotes and comments are ignored.
    #[test]
    fn no_query_reads_bare_message_text() {
        let source = include_str!("session_read.rs");
        let production = &source[..source.find("#[cfg(test)]").expect("the test module is at the end")];
        for (number, raw) in production.lines().enumerate() {
            let code = raw.split("//").next().unwrap_or("");
            let mut outside_literals = String::new();
            let mut in_literal = false;
            for ch in code.chars() {
                if ch == '\'' { in_literal = !in_literal; continue; }
                if !in_literal { outside_literals.push(ch); }
            }
            let bytes = outside_literals.as_bytes();
            let mut from = 0;
            while let Some(at) = outside_literals[from..].find("content").map(|at| from + at) {
                let before = at.checked_sub(1).and_then(|index| bytes.get(index)).copied();
                let after = bytes.get(at + "content".len()).copied();
                let boundary = |byte: Option<u8>| byte.is_none_or(|byte| !(byte.is_ascii_alphanumeric() || byte == b'_'));
                assert!(
                    !(boundary(before) && boundary(after)),
                    "line {} reads bare message text instead of the assembled expression: {}",
                    number + 1,
                    raw.trim()
                );
                from = at + "content".len();
            }
        }
    }
}
