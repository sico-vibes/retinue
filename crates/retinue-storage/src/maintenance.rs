//! Keeping the database small after the fact (20 November 2026).
//!
//! The database grew to 1.3 GB because two things were written for ever:
//! `tool_calls.data.raw` held every provider's own payload (982 MB in 2,410
//! edit rows; the largest 2.4 MB), and `app_events` was never trimmed
//! (166 MB). New rows are already slim (`lib.rs`, `upsert_tool_in_turn`), so
//! this module handles what is already stored:
//!
//! * `slim_storage_batch` strips the provider payload from old `tool_calls`,
//!   `file_changes` and `permission_requests` rows and caps what is left. It
//!   works in rowid batches bounded by rows and by bytes read, and records its
//!   cursor, so the lock is held briefly, an interrupted run resumes and a
//!   finished run touches nothing again.
//! * `trim_events_batch` drops events the window no longer replays. The window
//!   loads `app.snapshot` and then replays from that snapshot's sequence, and a
//!   gap (`replayAvailable: false`) makes it load a fresh snapshot, so an event
//!   log older than a few days is not needed by any reader. Three event types
//!   are never trimmed, because storage reads them for as long as the row they
//!   describe exists: `turn.error` (a turn's detail), and the newest
//!   `session.context.updated` / `session.context.reset` (a conversation's
//!   context counters).
//! * `compact` is the one full `VACUUM` that both gives the freed pages back to
//!   the disk and switches the file to incremental auto-vacuum. It is an owner
//!   action (Doctor), never automatic: it rewrites the whole file and needs
//!   about its own size in free space. `incremental_vacuum` then returns a few
//!   pages at a time in the background.
//!
//! Nothing here runs inside `Storage::open`. The daemon starts it from a
//! background task after its ready line (`crates/retinue-daemon/src/upkeep.rs`).

use super::*;

/// The row cap of one cleanup batch. The byte cap below is the bound that
/// matters on the owner's database, where an old edit row averaged about
/// 400 KB; 200 stays as a ceiling, so a table of tiny rows still moves in
/// transactions of a sensible size.
pub const SLIM_BATCH: usize = 200;
/// The byte cap of one cleanup batch: about 4 MB of rows are read and rewritten
/// while the storage lock is held, so a message, tool or approval write waits
/// for a fraction of a second instead of for 80 MB at 13 MB/s. At least one
/// row is always taken, so a single oversized row still advances the cursor.
pub const SLIM_BATCH_BYTES: u64 = 4 * 1024 * 1024;
/// Events dropped per transaction. The trim selects only `sequence` and deletes
/// by primary key, so its lock time does not grow with an event's payload; 500
/// is fine for the small payloads the log carries.
pub const EVENT_TRIM_BATCH: usize = 500;
/// How long the event log is kept. The window and the phone replay from a fresh
/// snapshot, so this only has to cover a socket that dropped and reconnected;
/// three days also covers a weekend. T3 Code keeps about one day.
pub const EVENT_RETENTION_DAYS: i64 = 3;
/// Pages returned per background step of `PRAGMA incremental_vacuum` (4 KB
/// pages: 8 MB a step).
pub const VACUUM_STEP_PAGES: u32 = 2048;
/// How many tool rows one batch of the old-output cleanup may rewrite. One
/// conversation at a time: the batch is rewritten under one short transaction
/// and the pass can stop between batches.
pub const TOOL_OUTPUT_BATCH: usize = 100;
/// The accepted ages, in days, for `storage.toolOutputDays` besides 0 (keep
/// for ever).
pub const TOOL_OUTPUT_DAYS: [i64; 3] = [7, 30, 90];

const SLIM_KEY: &str = "internal.maintenance.slim.v1";
const EVENTS_KEY: &str = "internal.maintenance.events.v1";
const TOOL_OUTPUT_KEY: &str = "internal.maintenance.tool_output.v1";
/// A session with a running turn is never touched, and its writing stops the
/// whole pass until a later one.
const SESSION_NOT_ACTIVE: &str = "(s.state NOT IN ('starting','working','waiting_permission','cancelling') \
    AND NOT EXISTS(SELECT 1 FROM active_turn_reservations r WHERE r.session_id=s.id) \
    AND NOT EXISTS(SELECT 1 FROM turns t WHERE t.session_id=s.id AND t.state IN ('starting','working','waiting_permission','cancelling')))";
/// The latest sign of life in one session: its own row, its last message and
/// its last finished turn, whichever is newer.
const SESSION_LAST_ACTIVE: &str = "MAX(COALESCE(s.updated_at,''), \
    COALESCE((SELECT MAX(m.created_at) FROM messages m WHERE m.session_id=s.id),''), \
    COALESCE((SELECT MAX(COALESCE(t.completed_at,t.created_at)) FROM turns t WHERE t.session_id=s.id),''))";
/// A tool row that still holds an output body: `detail.output` or `detail.result`
/// as non-empty text. The byte count is the UTF-8 size of those texts.
const TOOL_OUTPUT_ROW: &str = "json_valid(tc.data) \
    AND (COALESCE(CASE WHEN json_type(tc.data,'$.detail.output')='text' THEN length(CAST(json_extract(tc.data,'$.detail.output') AS BLOB)) ELSE 0 END,0) \
       + COALESCE(CASE WHEN json_type(tc.data,'$.detail.result')='text' THEN length(CAST(json_extract(tc.data,'$.detail.result') AS BLOB)) ELSE 0 END,0)) > 0";
const TOOL_OUTPUT_BYTES: &str = "(COALESCE(CASE WHEN json_type(tc.data,'$.detail.output')='text' THEN length(CAST(json_extract(tc.data,'$.detail.output') AS BLOB)) ELSE 0 END,0) \
    + COALESCE(CASE WHEN json_type(tc.data,'$.detail.result')='text' THEN length(CAST(json_extract(tc.data,'$.detail.result') AS BLOB)) ELSE 0 END,0))";
/// Matches rusqlite's initial connection timeout (5 s) and `open_reader` in
/// `lib.rs`, so compaction restores the writer's wait instead of leaving it at
/// 0 ms.
const DEFAULT_BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const COMPACT_BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// The event types a reader still asks for, by name or payload, after the window
/// has moved on.
const PROTECTED_EVENTS: &str = "'turn.error','session.context.updated','session.context.reset'";
/// The three tables that once carried a provider payload beside their detail.
const SLIM_TABLES: [(&str, &str); 3] = [("tool_calls", "tool"), ("file_changes", "file"), ("permission_requests", "permission")];

struct RestoreBusyTimeout<'a> {
    conn: &'a Connection,
    timeout: std::time::Duration,
}

impl Drop for RestoreBusyTimeout<'_> {
    fn drop(&mut self) {
        let _ = self.conn.busy_timeout(self.timeout);
    }
}

fn progress_in(c: &Connection, key: &str) -> Result<Value, StorageError> {
    let raw: Option<String> = c.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0)).optional()?;
    Ok(raw.and_then(|text| serde_json::from_str::<Value>(&text).ok()).unwrap_or_else(|| json!({})))
}

fn save_progress_in(c: &Connection, key: &str, value: &Value) -> Result<(), StorageError> {
    c.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![key, value.to_string()])?;
    Ok(())
}

/// One batch of the old-row cleanup.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlimStep {
    /// `tool`, `file`, `permission` or `done`.
    pub stage: String,
    pub scanned: u64,
    pub changed: u64,
    pub bytes_before: u64,
    pub bytes_after: u64,
    pub done: bool,
}

/// What clearing old tool output would touch, without changing anything.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOutputEstimate {
    pub conversations: u64,
    pub rows: u64,
    pub bytes: u64,
}

/// One batch of the old tool-output cleanup: one conversation at a time, and
/// `stopped` when a turn is running (the pass waits for a later one). `rows`,
/// `bytes` and `conversations` are the pass's totals so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOutputStep {
    pub session: Option<String>,
    pub rows: u64,
    pub bytes: u64,
    pub conversations: u64,
    pub done: bool,
    pub stopped: bool,
}

/// One verified pre-cleanup copy in `<database dir>/backups`: the stamp in its
/// name, its paths and its size on disk.
#[derive(Clone, Debug)]
pub struct PreCleanupBackup {
    pub stamp: String,
    pub db: PathBuf,
    pub manifest: PathBuf,
    pub bytes: u64,
}

/// The stamp and kind of one exact `retinue-pre-cleanup-<stamp>.db` or
/// `.manifest.json` name: `YYYYMMDDTHHMMSS.NNNNNNNZ`. Anything else is not ours.
fn pre_cleanup_parts(name: &str) -> Option<(&str, bool)> {
    let rest = name.strip_prefix("retinue-pre-cleanup-")?;
    let (stamp, is_db) = if let Some(stamp) = rest.strip_suffix(".manifest.json") {
        (stamp, false)
    } else if let Some(stamp) = rest.strip_suffix(".db") {
        (stamp, true)
    } else {
        return None;
    };
    let bytes = stamp.as_bytes();
    if bytes.len() != 24 || bytes[8] != b'T' || bytes[15] != b'.' || bytes[23] != b'Z' { return None; }
    let digits = |slice: &[u8]| slice.iter().all(|byte| byte.is_ascii_digit());
    if !digits(&bytes[..8]) || !digits(&bytes[9..15]) || !digits(&bytes[16..23]) { return None; }
    Some((stamp, is_db))
}

/// The pre-cleanup copies made by the cleanup itself, newest stamp first. Only
/// exact names in this database's own `backups` folder count.
pub fn pre_cleanup_backups(database: &Path) -> Vec<PreCleanupBackup> {
    let dir = database.parent().unwrap_or_else(|| Path::new(".")).join("backups");
    let Ok(entries) = fs::read_dir(&dir) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((stamp, is_db)) = pre_cleanup_parts(&name) else { continue };
        if !is_db { continue; }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
        if !meta.is_file() || meta.file_type().is_symlink() { continue; }
        let manifest = dir.join(format!("retinue-pre-cleanup-{stamp}.manifest.json"));
        found.push(PreCleanupBackup { stamp: stamp.to_owned(), db: entry.path(), manifest, bytes: meta.len() });
    }
    found.sort_by(|left, right| right.stamp.cmp(&left.stamp));
    found
}

/// One batch of the event-log trim.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventStep {
    pub scanned: u64,
    pub deleted: u64,
    /// The highest sequence this pass may look at: a fixed ceiling, so events
    /// written while the pass runs are left for the next one.
    pub through: i64,
    pub done: bool,
}

/// What one database costs on disk now, and what it could give back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StorageStats {
    pub database_bytes: u64,
    pub page_size: u64,
    pub page_count: u64,
    pub freelist_pages: u64,
    /// 0 none, 1 full, 2 incremental.
    pub auto_vacuum: u8,
    pub tool_rows: u64,
    pub tool_bytes: u64,
    pub file_rows: u64,
    pub file_bytes: u64,
    pub permission_bytes: u64,
    pub event_rows: u64,
    pub event_bytes: u64,
    pub message_bytes: u64,
    pub turn_bytes: u64,
    pub session_bytes: u64,
}

impl Storage {
    fn progress(&self, key: &str) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        progress_in(&c, key)
    }

    fn save_progress(&self, key: &str, value: &Value) -> Result<(), StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        save_progress_in(&c, key, value)
    }

    /// The cleanup's own record: what it has done so far, for a restart and for
    /// the Doctor. It holds counts only.
    pub fn slim_progress(&self) -> Result<Value, StorageError> {
        self.progress(SLIM_KEY)
    }

    /// Whether the old-row cleanup's one-time pass has finished (`stage` is at
    /// the end of its tables), even when no row was changed (`rows` = 0). A
    /// finished pass is never started again, whatever `slim_candidates` says.
    pub fn slim_pass_finished(&self) -> Result<bool, StorageError> {
        let progress = self.slim_progress()?;
        Ok(progress["stage"].as_u64().unwrap_or(0) as usize >= SLIM_TABLES.len())
    }

    /// Marks when a slim pass began, before its verified copy is checked. An
    /// interrupted pass keeps its original start so the caller can tell a copy
    /// made for this pass from an older one; a finished pass is never reset and
    /// keeps its record. Returns the pass's RFC 3339 start stamp.
    pub fn begin_slim_pass(&self) -> Result<String, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let progress = progress_in(&c, SLIM_KEY)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let stage = progress["stage"].as_u64().unwrap_or(0) as usize;
        if stage >= SLIM_TABLES.len() {
            return Ok(progress["startedAt"].as_str().filter(|stamp| !stamp.is_empty()).map(str::to_owned).unwrap_or(now));
        }
        let running = progress["rows"].as_u64().is_some();
        if running {
            if let Some(stamp) = progress["startedAt"].as_str().filter(|stamp| !stamp.is_empty()) {
                return Ok(stamp.to_owned());
            }
            // A pass left by an older version has no start: record one now, keeping its cursor.
            let mut updated = progress.clone();
            updated["startedAt"] = json!(now);
            save_progress_in(&c, SLIM_KEY, &updated)?;
            return Ok(now);
        }
        save_progress_in(&c, SLIM_KEY, &json!({
            "startedAt": &now,
            "stage": 0,
            "cursor": 0,
            "rows": 0,
            "bytesBefore": 0,
            "bytesAfter": 0,
        }))?;
        Ok(now)
    }

    /// The event trim's own record. `cursor` is where an interrupted pass
    /// stopped; `doneAt` marks a finished pass and clears the cursor.
    pub fn event_trim_progress(&self) -> Result<Value, StorageError> {
        self.progress(EVENTS_KEY)
    }

    /// How many rows still carry a provider payload or exceed the row cap, so
    /// the caller can take one verified backup and then know when to stop
    /// asking. Counts only.
    pub fn slim_candidates(&self) -> Result<u64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let mut total = 0u64;
        for (table, _) in SLIM_TABLES {
            let sql = format!(
                "SELECT COUNT(*) FROM {table} WHERE json_valid(data) \
                 AND (json_extract(data,'$.raw') IS NOT NULL OR length(CAST(data AS BLOB))>?1)"
            );
            total += c.query_row(&sql, [TOOL_ROW_BYTES as i64], |r| r.get::<_, i64>(0))?.max(0) as u64;
        }
        Ok(total)
    }

    /// A verified copy of the database, taken once before the cleanup changes
    /// its first row. It uses the same copy, integrity check and row-count
    /// manifest as a migration's backup, under `backups/retinue-pre-cleanup-*`.
    /// Only once the new copy is verified are older copies of this cleanup
    /// removed (one safety copy stays), by exact name pattern only.
    pub fn pre_cleanup_backup(&self, db_path: &Path) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let version: i64 = c.query_row("SELECT COALESCE(MAX(version),0) FROM schema_migrations", [], |r| r.get(0))?;
        let path = verified_backup_named(&c, db_path, version, "retinue-pre-cleanup")?;
        let bytes = fs::metadata(&path).map(|entry| entry.len()).unwrap_or(0);
        let stem = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_suffix(".db")).and_then(|stem| stem.strip_prefix("retinue-pre-cleanup-"));
        if let (Some(new_stamp), Some(dir)) = (stem, path.parent()) {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    let Some((stamp, _)) = pre_cleanup_parts(&name) else { continue };
                    if stamp >= new_stamp { continue; }
                    let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
                    if !meta.is_file() || meta.file_type().is_symlink() { continue; }
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(json!({"backupPath": path.to_string_lossy().into_owned(), "bytes": bytes, "schemaVersion": version}))
    }

    /// One batch of the old-row cleanup, resuming from the recorded cursor.
    /// A batch stops at `batch` rows or at `SLIM_BATCH_BYTES` of stored rows,
    /// whichever comes first, and always takes at least one row. The stage
    /// advances when neither bound stopped the batch (the table's candidates
    /// are exhausted); the cursor advances to the last rowid examined, changed
    /// or not, so no row is visited twice.
    pub fn slim_storage_batch(&self, batch: usize) -> Result<SlimStep, StorageError> {
        if batch == 0 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let progress = progress_in(&c, SLIM_KEY)?;
        let mut stage = progress["stage"].as_u64().unwrap_or(0) as usize;
        if stage >= SLIM_TABLES.len() {
            return Ok(SlimStep { stage: "done".into(), done: true, ..SlimStep::default() });
        }
        let mut cursor = progress["cursor"].as_i64().unwrap_or(0);
        let mut rows = progress["rows"].as_u64().unwrap_or(0);
        let mut before = progress["bytesBefore"].as_u64().unwrap_or(0);
        let mut after = progress["bytesAfter"].as_u64().unwrap_or(0);
        let mut step = SlimStep { stage: SLIM_TABLES[stage].1.to_owned(), ..SlimStep::default() };
        let mut read_bytes = 0u64;
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (table, _) = SLIM_TABLES[stage];
        // The stored size is selected beside the text, so the byte bound is
        // decided before a row is parsed. A row is a candidate when it still
        // carries `raw` or is larger than the row cap.
        let found = {
            let sql = format!(
                "SELECT rowid, data, length(CAST(data AS BLOB)) FROM {table} WHERE rowid>?1 AND json_valid(data) \
                 AND (json_extract(data,'$.raw') IS NOT NULL OR length(CAST(data AS BLOB))>?3) \
                 ORDER BY rowid LIMIT ?2"
            );
            let mut q = tx.prepare(&sql)?;
            let mut query = q.query(params![cursor, batch as i64, TOOL_ROW_BYTES as i64])?;
            let mut found = Vec::new();
            while let Some(row) = query.next()? {
                let rowid: i64 = row.get(0)?;
                let text: String = row.get(1)?;
                let size: i64 = row.get(2)?;
                read_bytes = read_bytes.saturating_add(size.max(0) as u64);
                found.push((rowid, text));
                // Checked after the push, so one oversized row always advances.
                if found.len() >= batch || read_bytes >= SLIM_BATCH_BYTES { break; }
            }
            found
        };
        step.scanned = found.len() as u64;
        {
            let mut update = tx.prepare(&format!("UPDATE {table} SET data=?2 WHERE rowid=?1"))?;
            for (rowid, text) in &found {
                cursor = *rowid;
                let Ok(mut data) = serde_json::from_str::<Value>(text) else { continue };
                let size_before = text.len() as u64;
                slim_stored_row(&mut data);
                let slim = data.to_string();
                let size_after = slim.len() as u64;
                if slim != *text {
                    update.execute(params![rowid, slim])?;
                    step.changed += 1;
                    step.bytes_before += size_before;
                    step.bytes_after += size_after;
                }
            }
        }
        // A batch stopped by the byte bound may hold the table's last row;
        // the next call then reads nothing and moves the stage on.
        if found.len() < batch && read_bytes < SLIM_BATCH_BYTES {
            stage += 1;
            cursor = 0;
        }
        rows += step.changed;
        before += step.bytes_before;
        after += step.bytes_after;
        if stage >= SLIM_TABLES.len() {
            step.stage = "done".into();
            step.done = true;
        }
        let started_at = progress["startedAt"].as_str().filter(|stamp| !stamp.is_empty()).map(str::to_owned).unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
        save_progress_in(&tx, SLIM_KEY, &json!({
            "stage": stage,
            "cursor": cursor,
            "rows": rows,
            "bytesBefore": before,
            "bytesAfter": after,
            "startedAt": started_at,
            "updatedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        }))?;
        tx.commit()?;
        Ok(step)
    }

    /// One batch of the event-log trim, up to `through`. `done` is true when a
    /// batch came back short, so the caller stops and waits for the next pass.
    /// The newest events are always left behind, so `replay_events` never sees
    /// an empty log for a client that is connected right now.
    pub fn trim_events_batch(&self, batch: usize, through: i64) -> Result<EventStep, StorageError> {
        if batch == 0 { return Err(StorageError::InvalidAgent); }
        let cutoff = (Utc::now() - Duration::days(EVENT_RETENTION_DAYS)).to_rfc3339_opts(SecondsFormat::Millis, true);
        let progress = self.progress(EVENTS_KEY)?;
        let mut cursor = progress["cursor"].as_i64().unwrap_or(0).min(through);
        let mut step = EventStep { through, ..EventStep::default() };
        {
            let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
            let sql = format!(
                "SELECT sequence FROM app_events WHERE sequence>?1 AND sequence<=?2 AND timestamp<?3 \
                 AND event_type NOT IN ({PROTECTED_EVENTS}) ORDER BY sequence LIMIT ?4"
            );
            let mut q = c.prepare(&sql)?;
            let ids = q.query_map(params![cursor, through, cutoff, batch as i64], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>()?;
            step.scanned = ids.len() as u64;
            if let Some(last) = ids.last() {
                let placeholders = vec!["?"; ids.len()].join(",");
                let deleted = c.execute(&format!("DELETE FROM app_events WHERE sequence IN ({placeholders})"), rusqlite::params_from_iter(ids.iter()))?;
                step.deleted = deleted as u64;
                cursor = *last;
            }
            step.done = ids.len() < batch;
        }
        // How far events have been dropped, so a reader with an older cursor is
        // told that something is missing (22 December 2026).
        let trimmed = progress["trimmedThrough"].as_i64().unwrap_or(0).max(if step.deleted > 0 { cursor } else { 0 });
        let record = if step.done {
            json!({"cursor": 0, "trimmedThrough": trimmed, "deleted": progress["deleted"].as_u64().unwrap_or(0) + step.deleted, "doneAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)})
        } else {
            json!({"cursor": cursor, "trimmedThrough": trimmed, "deleted": progress["deleted"].as_u64().unwrap_or(0) + step.deleted, "doneAt": progress["doneAt"].clone()})
        };
        self.save_progress(EVENTS_KEY, &record)?;
        Ok(step)
    }

    /// The newest sequence the trim has dropped, or 0 when it has dropped none.
    pub fn events_trimmed_through(&self) -> Result<u64, StorageError> {
        Ok(self.progress(EVENTS_KEY)?["trimmedThrough"].as_u64().unwrap_or(0))
    }

    /// The newest sequence in the log, which bounds one trim pass.
    pub fn event_head(&self) -> Result<i64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        Ok(c.query_row("SELECT COALESCE(MAX(sequence),0) FROM app_events", [], |r| r.get(0))?)
    }

    /// The file's shape only: SQLite's own page counts, so the Doctor can say
    /// how much compaction would give back without reading a single row.
    pub fn database_shape(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let page_size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let page_count: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let freelist: i64 = c.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        let auto_vacuum: i64 = c.query_row("PRAGMA auto_vacuum", [], |r| r.get(0))?;
        Ok(json!({
            "sizeBytes": page_size.max(0) * page_count.max(0),
            "pageSize": page_size.max(0),
            "pageCount": page_count.max(0),
            "freelistPages": freelist.max(0),
            "reclaimableBytes": page_size.max(0) * freelist.max(0),
            "autoVacuum": auto_vacuum.clamp(0, 2),
        }))
    }

    /// What the database holds and what it could give back. Counts and bytes
    /// only; no user data crosses this read.
    pub fn storage_stats(&self) -> Result<StorageStats, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let page_size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let page_count: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let freelist: i64 = c.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        let auto_vacuum: i64 = c.query_row("PRAGMA auto_vacuum", [], |r| r.get(0))?;
        let mut stats = StorageStats {
            database_bytes: (page_size * page_count).max(0) as u64,
            page_size: page_size.max(0) as u64,
            page_count: page_count.max(0) as u64,
            freelist_pages: freelist.max(0) as u64,
            auto_vacuum: auto_vacuum.clamp(0, 2) as u8,
            ..StorageStats::default()
        };
        let (rows, bytes): (i64, i64) = c.query_row("SELECT COUNT(*), COALESCE(SUM(length(CAST(data AS BLOB))),0) FROM tool_calls", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        (stats.tool_rows, stats.tool_bytes) = (rows.max(0) as u64, bytes.max(0) as u64);
        let (rows, bytes): (i64, i64) = c.query_row("SELECT COUNT(*), COALESCE(SUM(length(CAST(data AS BLOB))),0) FROM file_changes", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        (stats.file_rows, stats.file_bytes) = (rows.max(0) as u64, bytes.max(0) as u64);
        stats.permission_bytes = c.query_row("SELECT COALESCE(SUM(length(CAST(data AS BLOB))),0) FROM permission_requests", [], |r| r.get::<_, i64>(0))?.max(0) as u64;
        let (rows, bytes): (i64, i64) = c.query_row("SELECT COUNT(*), COALESCE(SUM(length(CAST(payload AS BLOB))),0) FROM app_events", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
        (stats.event_rows, stats.event_bytes) = (rows.max(0) as u64, bytes.max(0) as u64);
        stats.message_bytes = c.query_row("SELECT COALESCE(SUM(length(CAST(content AS BLOB))+length(CAST(data AS BLOB))),0) FROM messages", [], |r| r.get::<_, i64>(0))?.max(0) as u64
            + c.query_row("SELECT COALESCE(SUM(length(CAST(text AS BLOB))),0) FROM message_pieces", [], |r| r.get::<_, i64>(0))?.max(0) as u64;
        stats.turn_bytes = c.query_row("SELECT COALESCE(SUM(length(CAST(data AS BLOB))),0) FROM turns", [], |r| r.get::<_, i64>(0))?.max(0) as u64;
        stats.session_bytes = c.query_row("SELECT COALESCE(SUM(length(CAST(data AS BLOB))),0) FROM sessions", [], |r| r.get::<_, i64>(0))?.max(0) as u64;
        Ok(stats)
    }

    /// The one full `VACUUM`: it rewrites the file, giving the freed pages back
    /// to the disk, and leaves the file in incremental auto-vacuum mode so
    /// later deletions can be returned a few pages at a time. It needs free
    /// space of about the file's own size, holds the write lock, and can take
    /// minutes on a gigabyte; only the owner starts it.
    pub fn compact_database(&self) -> Result<Value, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let page_size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        let before: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let started = std::time::Instant::now();
        // A reader (a snapshot) can hold the file for a moment; wait instead of
        // failing the owner's one compaction, and restore the writer's wait on
        // every exit path (including error or unwind).
        let restore = c
            .query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0))
            .ok()
            .filter(|&ms| ms > 0)
            .map_or(DEFAULT_BUSY_TIMEOUT, |ms| std::time::Duration::from_millis(ms as u64));
        let busy_guard = RestoreBusyTimeout { conn: &c, timeout: restore };
        c.busy_timeout(COMPACT_BUSY_TIMEOUT)?;
        c.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        drop(busy_guard);
        let after: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        Ok(json!({
            "beforeBytes": before.max(0) * page_size.max(0),
            "afterBytes": after.max(0) * page_size.max(0),
            "millis": started.elapsed().as_millis() as u64,
        }))
    }

    /// A few pages back to the disk, only meaningful once the file is in
    /// incremental auto-vacuum mode (`compact_database` is what switches it).
    /// Returns the pages actually freed, so the caller stops when it is zero.
    pub fn incremental_vacuum(&self, pages: u32) -> Result<u64, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let before: i64 = c.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        c.execute_batch(&format!("PRAGMA incremental_vacuum({})", pages.max(1)))?;
        let after: i64 = c.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        Ok(before.saturating_sub(after).max(0) as u64)
    }

    /// What clearing tool output older than `days` would touch: conversations
    /// with no activity for that long and no running turn, the rows that still
    /// hold `detail.output` or `detail.result`, and the UTF-8 bytes of those
    /// texts. Reads only; nothing changes.
    pub fn tool_output_preview(&self, days: i64) -> Result<ToolOutputEstimate, StorageError> {
        if days <= 0 { return Err(StorageError::InvalidAgent); }
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let cutoff = tool_output_cutoff(days);
        let sql = format!(
            "SELECT COUNT(DISTINCT s.id), COUNT(tc.rowid), COALESCE(SUM({TOOL_OUTPUT_BYTES}),0) \
             FROM sessions s JOIN tool_calls tc ON tc.session_id=s.id \
             WHERE {SESSION_NOT_ACTIVE} AND {SESSION_LAST_ACTIVE} <= ?1 AND {TOOL_OUTPUT_ROW}"
        );
        let (conversations, rows, bytes): (i64, i64, i64) = c.query_row(&sql, [&cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(ToolOutputEstimate { conversations: conversations.max(0) as u64, rows: rows.max(0) as u64, bytes: bytes.max(0) as u64 })
    }

    /// The old tool-output cleanup's own record: counts, a cursor and timestamps
    /// only. `doneAt` is null while a pass is still running.
    pub fn tool_output_progress(&self) -> Result<Value, StorageError> {
        self.progress(TOOL_OUTPUT_KEY)
    }

    /// Marks when an old-output pass began, before its verified copy is checked.
    /// A running pass keeps its original start; a finished one starts a fresh
    /// pass from the first conversation while keeping the lifetime totals.
    /// Returns the pass's RFC 3339 start stamp.
    pub fn begin_tool_output_pass(&self) -> Result<String, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        let progress = progress_in(&c, TOOL_OUTPUT_KEY)?;
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let running = progress["doneAt"].is_null() && progress["rows"].as_u64().is_some();
        if running {
            if let Some(stamp) = progress["startedAt"].as_str().filter(|stamp| !stamp.is_empty()) {
                return Ok(stamp.to_owned());
            }
            // A pass left by an older version has no start: record one now, keeping its cursor.
            let mut updated = progress.clone();
            updated["startedAt"] = json!(now);
            save_progress_in(&c, TOOL_OUTPUT_KEY, &updated)?;
            return Ok(now);
        }
        let lifetime_rows = progress["lifetimeRows"].as_u64().or_else(|| progress["rows"].as_u64()).unwrap_or(0);
        let lifetime_bytes = progress["lifetimeBytes"].as_u64().or_else(|| progress["bytes"].as_u64()).unwrap_or(0);
        let lifetime_conversations = progress["lifetimeConversations"].as_u64().or_else(|| progress["conversations"].as_u64()).unwrap_or(0);
        save_progress_in(&c, TOOL_OUTPUT_KEY, &json!({
            "startedAt": &now,
            "rows": 0,
            "bytes": 0,
            "conversations": 0,
            "lifetimeRows": lifetime_rows,
            "lifetimeBytes": lifetime_bytes,
            "lifetimeConversations": lifetime_conversations,
            "lastSession": "",
            "doneAt": Value::Null,
        }))?;
        Ok(now)
    }

    /// The database file this store was opened from, or `None` in memory.
    pub fn database_path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Whether any conversation is running a turn, by the rows every writer keeps.
    pub fn turn_running(&self) -> Result<bool, StorageError> {
        let c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        any_turn_running(&c)
    }

    /// One batch of the old tool-output cleanup: up to `batch` rows of a single
    /// conversation, replacing `detail.output` and `detail.result` with
    /// `outputRemoved: true` and `outputBytes` (the removed texts' UTF-8 size).
    /// Everything else in the row stays: title, state, exit code, file names and
    /// counts, `detail.error`, and every message, approval and turn row. Stops
    /// at once (changing nothing) while any turn is running. The cursor in
    /// `settings` makes an interrupted pass resume where it stopped, and one
    /// conversation is finished before the next begins.
    pub fn tool_output_clear_batch(&self, batch: usize, days: i64) -> Result<ToolOutputStep, StorageError> {
        if batch == 0 || days <= 0 { return Err(StorageError::InvalidAgent); }
        let mut c = self.conn.lock().map_err(|_| StorageError::Poisoned)?;
        if any_turn_running(&c)? {
            return Ok(ToolOutputStep { stopped: true, ..ToolOutputStep::default() });
        }
        let cutoff = tool_output_cutoff(days);
        let tx = c.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let progress = progress_in(&tx, TOOL_OUTPUT_KEY)?;
        // A finished pass leaves `doneAt`; the next call starts a new pass from
        // the first conversation again, with its own counters. Lifetime totals
        // stay in their own fields.
        let fresh_pass = progress["doneAt"].is_string();
        let pass_started_at = if fresh_pass {
            Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
        } else {
            progress["startedAt"].as_str().filter(|stamp| !stamp.is_empty()).map(str::to_owned).unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true))
        };
        let (mut rows, mut bytes, mut conversations) = if fresh_pass {
            (0, 0, 0)
        } else {
            (
                progress["rows"].as_u64().unwrap_or(0),
                progress["bytes"].as_u64().unwrap_or(0),
                progress["conversations"].as_u64().unwrap_or(0),
            )
        };
        let mut lifetime_rows = progress["lifetimeRows"].as_u64().unwrap_or_else(|| if fresh_pass { progress["rows"].as_u64().unwrap_or(0) } else { rows });
        let mut lifetime_bytes = progress["lifetimeBytes"].as_u64().unwrap_or_else(|| if fresh_pass { progress["bytes"].as_u64().unwrap_or(0) } else { bytes });
        let mut lifetime_conversations = progress["lifetimeConversations"].as_u64().unwrap_or_else(|| if fresh_pass { progress["conversations"].as_u64().unwrap_or(0) } else { conversations });
        let mut last_session = if fresh_pass { String::new() } else { progress["lastSession"].as_str().unwrap_or("").to_owned() };
        let mut session: Option<String> = if fresh_pass { None } else { progress["session"].as_str().filter(|id| !id.is_empty()).map(str::to_owned) };
        let mut cursor = if fresh_pass { 0 } else { progress["rowid"].as_i64().unwrap_or(0) };
        let mut session_rows = if fresh_pass { 0 } else { progress["sessionRows"].as_u64().unwrap_or(0) };

        if let Some(current) = session.clone() {
            let still: bool = tx.query_row(
                &format!("SELECT EXISTS(SELECT 1 FROM sessions s WHERE s.id=?1 AND {SESSION_NOT_ACTIVE} AND {SESSION_LAST_ACTIVE} <= ?2)"),
                params![current, cutoff],
                |r| r.get(0),
            )?;
            if !still {
                // It became active or was touched: leave it, move on after it.
                last_session = current;
                session = None;
                cursor = 0;
                session_rows = 0;
            }
        }
        if session.is_none() {
            session = tx.query_row(
                &format!(
                    "SELECT s.id FROM sessions s WHERE s.id > ?1 AND {SESSION_NOT_ACTIVE} AND {SESSION_LAST_ACTIVE} <= ?2 \
                     AND EXISTS(SELECT 1 FROM tool_calls tc WHERE tc.session_id=s.id AND {TOOL_OUTPUT_ROW}) \
                     ORDER BY s.id LIMIT 1"
                ),
                params![last_session, cutoff],
                |r| r.get(0),
            ).optional()?;
            cursor = 0;
            session_rows = 0;
        }
        let Some(current) = session else {
            save_progress_in(&tx, TOOL_OUTPUT_KEY, &json!({
                "startedAt": pass_started_at,
                "rows": rows,
                "bytes": bytes,
                "conversations": conversations,
                "lifetimeRows": lifetime_rows,
                "lifetimeBytes": lifetime_bytes,
                "lifetimeConversations": lifetime_conversations,
                "lastSession": last_session,
                "doneAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            }))?;
            tx.commit()?;
            return Ok(ToolOutputStep { rows, bytes, conversations, done: true, ..ToolOutputStep::default() });
        };

        let found: Vec<(i64, String)> = {
            let sql = format!(
                "SELECT tc.rowid, tc.data FROM tool_calls tc WHERE tc.session_id=?1 AND tc.rowid>?2 AND {TOOL_OUTPUT_ROW} \
                 ORDER BY tc.rowid LIMIT ?3"
            );
            let mut q = tx.prepare(&sql)?;
            let collected = q
                .query_map(params![current, cursor, batch as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            collected
        };
        let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        let mut changed_rows = 0u64;
        let mut changed_bytes = 0u64;
        {
            let mut update = tx.prepare("UPDATE tool_calls SET data=?2 WHERE rowid=?1")?;
            for (rowid, text) in &found {
                cursor = *rowid;
                let Ok(mut data) = serde_json::from_str::<Value>(text) else { continue };
                let Some(detail) = data.get_mut("detail").and_then(Value::as_object_mut) else { continue };
                let mut removed = 0u64;
                for key in ["output", "result"] {
                    if let Some(Value::String(body)) = detail.remove(key) { removed += body.len() as u64; }
                }
                if removed == 0 { continue; }
                data["outputRemoved"] = json!(true);
                data["outputBytes"] = json!(removed);
                data["outputRemovedAt"] = json!(now);
                update.execute(params![rowid, data.to_string()])?;
                changed_rows += 1;
                changed_bytes += removed;
            }
        }
        rows += changed_rows;
        bytes += changed_bytes;
        session_rows += changed_rows;
        lifetime_rows += changed_rows;
        lifetime_bytes += changed_bytes;
        let exhausted = found.len() < batch;
        if exhausted {
            if session_rows > 0 {
                conversations += 1;
                lifetime_conversations += 1;
            }
            session_rows = 0;
        }
        let step = ToolOutputStep {
            session: (!exhausted).then(|| current.clone()),
            rows,
            bytes,
            conversations,
            done: false,
            stopped: false,
        };
        if exhausted {
            save_progress_in(&tx, TOOL_OUTPUT_KEY, &json!({
                "startedAt": pass_started_at,
                "rows": rows,
                "bytes": bytes,
                "conversations": conversations,
                "lifetimeRows": lifetime_rows,
                "lifetimeBytes": lifetime_bytes,
                "lifetimeConversations": lifetime_conversations,
                "lastSession": current,
                "doneAt": Value::Null,
            }))?;
        } else {
            save_progress_in(&tx, TOOL_OUTPUT_KEY, &json!({
                "startedAt": pass_started_at,
                "rows": rows,
                "bytes": bytes,
                "conversations": conversations,
                "lifetimeRows": lifetime_rows,
                "lifetimeBytes": lifetime_bytes,
                "lifetimeConversations": lifetime_conversations,
                "lastSession": last_session,
                "session": current,
                "rowid": cursor,
                "sessionRows": session_rows,
                "doneAt": Value::Null,
            }))?;
        }
        tx.commit()?;
        Ok(step)
    }
}

fn tool_output_cutoff(days: i64) -> String {
    (Utc::now() - Duration::days(days)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Whether any conversation is running a turn, by the rows every writer keeps.
/// Only `starting`, `working` and `cancelling` stop the cleanup and the vacuum:
/// a conversation waiting for the owner's permission may wait for days and is
/// left untouched by the eligibility check, not by stopping everyone else.
fn any_turn_running(c: &Connection) -> Result<bool, StorageError> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sessions WHERE state IN ('starting','working','cancelling')) \
         OR EXISTS(SELECT 1 FROM turns WHERE state IN ('starting','working','cancelling'))",
        [],
        |r| r.get(0),
    )?)
}

/// One stored row as it is now kept: no provider payload, every content field
/// clipped with an honest note, and the whole row under `TOOL_ROW_BYTES`.
fn slim_stored_row(row: &mut Value) {
    let Some(object) = row.as_object_mut() else { return };
    object.remove("raw");
    let long = object.get("detail").and_then(Value::as_str).filter(|detail| detail.chars().count() > DETAIL_TEXT_LIMIT).map(str::to_owned);
    if let Some(detail) = long { object.insert("detail".into(), json!(clip_body(&detail, DETAIL_TEXT_LIMIT))); }
    cap_row(row, TOOL_ROW_BYTES);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Storage { Storage::open_in_memory().unwrap() }

    fn session(db: &Storage, id: &str) {
        db.upsert_runtime(&json!({"id":"rt-maint","provider":"codex"})).unwrap();
        db.create_session(id, "rt-maint", "codex", ".", "Maintenance").unwrap();
    }

    /// A row exactly as the version before 20 November 2026 wrote it.
    fn legacy_tool(db: &Storage, session_id: &str, id: &str, raw: Value, detail: Value) {
        let data = json!({
            "id": id, "sessionId": session_id, "kind": "edit", "title": "Edit", "state": "completed",
            "raw": raw, "startedAt": "2026-11-01T10:00:00.000Z", "completedAt": "2026-11-01T10:00:01.000Z",
            "detail": detail,
        });
        let c = db.conn.lock().unwrap();
        c.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,?2,NULL,'completed',?3)", params![id, session_id, data.to_string()]).unwrap();
    }

    fn stored(db: &Storage, table: &str, id: &str) -> Value {
        let c = db.conn.lock().unwrap();
        let text: String = c.query_row(&format!("SELECT data FROM {table} WHERE id=?1"), [id], |r| r.get(0)).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn stored_file(db: &Storage, path: &str) -> Value {
        let c = db.conn.lock().unwrap();
        let text: String = c.query_row("SELECT data FROM file_changes WHERE path=?1", [path], |r| r.get(0)).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn event(db: &Storage, kind: &str, payload: Value, at: &str) {
        let c = db.conn.lock().unwrap();
        c.execute("INSERT INTO app_events(event_id,timestamp,event_type,payload) VALUES(?1,?2,?3,?4)",
            params![Uuid::new_v4().to_string(), at, kind, payload.to_string()]).unwrap();
    }

    fn old_stamp() -> String { (Utc::now() - Duration::days(EVENT_RETENTION_DAYS + 1)).to_rfc3339_opts(SecondsFormat::Millis, true) }

    #[test]
    fn every_provider_keeps_a_bounded_detail_and_never_the_raw_payload() {
        let db = db();
        session(&db, "s-providers");
        let huge = 2_400_000;
        let cases = [
            ("claude", json!({"type":"tool_use","name":"Edit","input":{"file_path":"src/a.ts","old_string":"x".repeat(huge),"new_string":"y"}})),
            ("codex", json!({"type":"commandExecution","command":"npm test","aggregatedOutput":"z".repeat(huge),"exitCode":0})),
            ("opencode", json!({"sessionUpdate":"tool_call","toolCallId":"c1","title":"Edit","rawInput":{"filePath":"src/a.ts"},"content":[{"type":"content","content":{"type":"text","text":"w".repeat(huge)}}]})),
            ("grok", json!({"name":"write","path":"src/a.ts","content":"v".repeat(huge)})),
        ];
        for (provider, raw) in cases {
            let id = format!("call-{provider}");
            let tool = db.upsert_tool_in_turn("s-providers", None, &id, "edit", "Edit", "completed", &raw, None).unwrap();
            assert!(tool.get("raw").is_none(), "{provider}: the provider payload is not stored");
            let row = stored(&db, "tool_calls", &id);
            assert!(row.get("raw").is_none(), "{provider}: the stored row has no raw payload");
            assert!(row["payloadBytes"].as_u64().unwrap() >= huge as u64, "{provider}: the payload's size is kept");
            assert!(serde_json::to_vec(&row).unwrap().len() <= TOOL_ROW_BYTES, "{provider}: the row stays under the cap");
            assert!(!row["detail"].as_object().unwrap().is_empty(), "{provider}: the tool view still has a detail");
        }
    }

    #[test]
    fn an_oversized_output_says_how_much_was_not_kept() {
        let db = db();
        session(&db, "s-output");
        let raw = json!({"type":"commandExecution","command":"cat big.log","aggregatedOutput":"x".repeat(DETAIL_TEXT_LIMIT + 5_000)});
        let tool = db.upsert_tool_in_turn("s-output", None, "big", "commandExecution", "Ran cat big.log", "completed", &raw, None).unwrap();
        let output = tool["detail"]["output"].as_str().unwrap();
        assert!(output.chars().count() <= DETAIL_TEXT_LIMIT, "the field keeps its cap");
        assert!(output.contains("truncated"), "{output}");
        assert!(output.contains("KB not kept"), "{output}");
        assert!(tool["detail"]["command"] == "cat big.log", "the command itself is unchanged");
    }

    #[test]
    fn a_row_never_exceeds_the_row_cap_whatever_the_characters() {
        let db = db();
        session(&db, "s-row");
        // Six fields at the field limit, each of four-byte characters: 96 KB.
        let wide: String = "😀".repeat(DETAIL_TEXT_LIMIT);
        let raw = json!({
            "type": "tool_result",
            "command": wide, "aggregatedOutput": wide, "result": wide, "error": wide,
            "progress": wide, "contentItems": [{"text": wide}],
            "arguments": {"blob": wide},
        });
        let tool = db.upsert_tool_in_turn("s-row", None, "wide", "exec", "Ran wide", "completed", &raw, None).unwrap();
        assert!(serde_json::to_vec(&tool).unwrap().len() <= TOOL_ROW_BYTES, "{} bytes", serde_json::to_vec(&tool).unwrap().len());
        assert_eq!(tool["detailTruncated"], true, "the row says it was trimmed");
        let output = tool["detail"]["output"].as_str().unwrap();
        assert!(output.contains("truncated"), "the output still says what was dropped: {output}");
    }

    #[test]
    fn updating_an_old_row_drops_its_payload_too() {
        let db = db();
        session(&db, "s-append");
        legacy_tool(&db, "s-append", "old", json!({"aggregatedOutput":"x".repeat(500_000)}), json!({"command":"npm test"}));
        let updated = db.append_tool_output("old", "a sub-agent's words").unwrap().unwrap();
        assert!(updated.get("raw").is_none(), "the row is slimmed when it is next written");
        assert!(updated["detail"]["output"].as_str().unwrap().contains("a sub-agent's words"));
    }

    #[test]
    fn the_cleanup_resumes_never_rewrites_a_clean_row_and_leaves_messages_alone() {
        let dir = std::env::temp_dir().join(format!("retinue-maint-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        {
            let db = Storage::open(&path).unwrap();
            session(&db, "s-clean");
            db.append_message("s-clean", "t", "user", "a message that must survive").unwrap();
            for index in 0..5 {
                legacy_tool(&db, "s-clean", &format!("legacy-{index}"), json!({"aggregatedOutput":"x".repeat(200_000)}), json!({"command":"npm test"}));
            }
            db.upsert_tool_in_turn("s-clean", None, "clean", "commandExecution", "Ran ls", "completed", &json!({"command":"ls","aggregatedOutput":"a.txt"}), None).unwrap();
            assert_eq!(db.slim_candidates().unwrap(), 5, "the clean row and the message are not candidates");
            let first = db.slim_storage_batch(2).unwrap();
            assert_eq!((first.stage.as_str(), first.changed), ("tool", 2));
            db.slim_progress().unwrap();
        }
        // A restart continues from the recorded cursor.
        let db = Storage::open(&path).unwrap();
        let mut steps = 0;
        loop {
            steps += 1;
            let step = db.slim_storage_batch(2).unwrap();
            assert!(steps < 20, "the cleanup terminates");
            if step.done { break; }
        }
        assert_eq!(db.slim_candidates().unwrap(), 0, "every row that carried a payload was rewritten");
        let progress = db.slim_progress().unwrap();
        assert_eq!(progress["stage"], 3);
        assert_eq!(progress["rows"], 5, "five rows changed, once each");
        let clean_before = stored(&db, "tool_calls", "clean");
        let again = db.slim_storage_batch(2).unwrap();
        assert!(again.done && again.changed == 0, "a finished cleanup touches nothing again");
        assert_eq!(stored(&db, "tool_calls", "clean"), clean_before);
        assert_eq!(db.session_detail("s-clean").unwrap()["messages"][0]["content"], "a message that must survive");
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_batch_of_large_rows_stops_at_the_byte_bound_and_resumes_at_the_next_row() {
        let db = db();
        session(&db, "s-byte-batch");
        // Six rows of about 1.1 MB: the 4 MB bound can take only four of them,
        // although the 200-row cap would take all six.
        for index in 0..6 {
            legacy_tool(&db, "s-byte-batch", &format!("large-{index}"), json!({"aggregatedOutput":"x".repeat(1_100_000)}), json!({"command":"npm test"}));
        }
        let first = db.slim_storage_batch(SLIM_BATCH).unwrap();
        assert_eq!(first.stage, "tool");
        assert_eq!(first.scanned, 4, "four rows are about 4.4 MB; the byte bound stops the batch");
        assert!(first.bytes_before >= SLIM_BATCH_BYTES, "the batch rewrote at least the byte bound: {}", first.bytes_before);
        assert!(!first.done);
        let progress = db.slim_progress().unwrap();
        assert_eq!(progress["cursor"], 4, "the cursor is the last rowid examined, so the next batch starts at row five");
        let mut scanned = first.scanned;
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 10, "the cleanup terminates");
            let step = db.slim_storage_batch(SLIM_BATCH).unwrap();
            scanned += step.scanned;
            if step.done { break; }
        }
        assert_eq!(scanned, 6, "the second call took the two remaining rows, and no row was visited twice");
        assert_eq!(db.slim_candidates().unwrap(), 0, "every large row was slimmed");
        assert_eq!(db.slim_progress().unwrap()["rows"], 6);
    }

    #[test]
    fn the_cleanup_handles_a_fixture_database_written_before_it_existed() {
        let dir = std::env::temp_dir().join(format!("retinue-fixture-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        let backup;
        {
            let db = Storage::open(&path).unwrap();
            session(&db, "s-fixture");
            legacy_tool(&db, "s-fixture", "edit-1", json!({"type":"tool_use","name":"Edit","input":{"file_path":"a.ts","old_string":"x".repeat(1_800_000)}}), json!({"path":"a.ts","label":"Edited a.ts"}));
            db.insert_file_in_turn("s-fixture", None, "a.ts", &json!({"changes":[{"path":"a.ts","kind":"update","diff":"+x".repeat(120_000)}]})).unwrap();
            db.insert_permission("perm-1", "s-fixture", "req-1", "Write a.ts", Some("Writes a file."), &["allow".into(), "deny".into()], &json!({"request":{"input":{"content":"y".repeat(900_000)}}}), &json!({})).unwrap();
            backup = db.pre_cleanup_backup(&path).unwrap();
            assert!(Path::new(backup["backupPath"].as_str().unwrap()).is_file(), "the verified copy exists");
            assert!(backup["bytes"].as_u64().unwrap() > 0);
        }
        let db = Storage::open(&path).unwrap();
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 30);
            if db.slim_storage_batch(10).unwrap().done { break; }
        }
        let tool = stored(&db, "tool_calls", "edit-1");
        assert!(tool.get("raw").is_none());
        assert_eq!(tool["detail"]["path"], "a.ts");
        let file = stored_file(&db, "a.ts");
        assert!(file.get("raw").is_none(), "a file change's payload is not kept either");
        assert!(serde_json::to_vec(&file).unwrap().len() <= TOOL_ROW_BYTES);
        let card = stored(&db, "permission_requests", "perm-1");
        assert!(card.get("raw").is_none());
        assert_eq!(card["choices"], json!(["allow","deny"]), "the card still shows its choices");
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_event_trim_keeps_what_readers_still_ask_for() {
        let db = db();
        session(&db, "s-events");
        db.create_turn("t-1", "s-events").unwrap();
        let old = old_stamp();
        event(&db, "message.delta", json!({"sessionId":"s-events","delta":"old"}), &old);
        event(&db, "tool.changed", json!({"sessionId":"s-events","detail":{}}), &old);
        event(&db, "turn.error", json!({"turnId":"t-1","detail":{"message":"failed"}}), &old);
        event(&db, "session.context.updated", json!({"sessionId":"s-events","contextUsed":10}), &old);
        event(&db, "session.context.reset", json!({"sessionId":"s-events"}), &old);
        let recent = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
        event(&db, "session.changed", json!({"id":"s-events"}), &recent);
        let through = db.event_head().unwrap();
        let last_dropped: u64 = db.conn.lock().unwrap().query_row("SELECT sequence FROM app_events WHERE event_type='tool.changed'", [], |r| r.get(0)).unwrap();
        let mut guard = 0;
        let mut deleted = 0;
        loop {
            guard += 1;
            assert!(guard < 20);
            let step = db.trim_events_batch(1, through).unwrap();
            deleted += step.deleted;
            if step.done { break; }
        }
        assert_eq!(deleted, 2, "only the two old events with no reader are dropped");
        assert_eq!(db.events_trimmed_through().unwrap(), last_dropped, "a later, empty batch keeps how far the trim went");
        let c = db.conn.lock().unwrap();
        let kept: Vec<String> = c.prepare("SELECT event_type FROM app_events ORDER BY sequence").unwrap()
            .query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<_, _>>().unwrap();
        for kind in ["turn.error", "session.context.updated", "session.context.reset", "session.changed"] {
            assert!(kept.iter().any(|event| event == kind), "{kind} is kept: {kept:?}");
        }
        assert!(!kept.iter().any(|event| event == "message.delta" || event == "tool.changed"), "{kept:?}");
        // The two readers behind the kept types still answer.
        drop(c);
        assert_eq!(db.session_context_state("s-events").unwrap(), (None, None, None, false), "a reset clears the counters");
        let detail = db.session_detail("s-events").unwrap();
        let turn = detail["turns"].as_array().unwrap().iter().find(|turn| turn["id"] == "t-1").expect("the turn");
        assert_eq!(turn["detail"]["message"], "failed", "a failure detail outlives the trim");
    }

    #[test]
    fn compaction_gives_pages_back_and_leaves_the_file_incremental() {
        let dir = std::env::temp_dir().join(format!("retinue-vacuum-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        let db = Storage::open(&path).unwrap();
        session(&db, "s-vacuum");
        for index in 0..12 {
            legacy_tool(&db, "s-vacuum", &format!("row-{index}"), json!({"aggregatedOutput":"x".repeat(120_000)}), json!({"command":"npm test"}));
        }
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 20);
            if db.slim_storage_batch(4).unwrap().done { break; }
        }
        let before = db.database_shape().unwrap();
        assert_eq!(before["autoVacuum"], 0, "a database written before this wave is not incremental");
        assert!(before["freelistPages"].as_u64().unwrap() > 0, "the cleanup left free pages inside the file");
        let done = db.compact_database().unwrap();
        assert!(done["afterBytes"].as_u64().unwrap() < done["beforeBytes"].as_u64().unwrap(), "{done}");
        let after = db.database_shape().unwrap();
        assert_eq!(after["autoVacuum"], 2, "the file is now in incremental auto-vacuum mode");
        assert_eq!(after["freelistPages"], 0, "everything was given back");
        assert_eq!(db.incremental_vacuum(VACUUM_STEP_PAGES).unwrap(), 0);
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compaction_restores_busy_timeout_on_success_and_failure() {
        let dir = std::env::temp_dir().join(format!("retinue-busy-timeout-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        let db = Storage::open(&path).unwrap();
        let expected_ms = DEFAULT_BUSY_TIMEOUT.as_millis() as i64;
        let initial_ms: i64 = db.conn.lock().unwrap().query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
        assert!(initial_ms > 0, "writer starts with a non-zero busy_timeout");
        db.compact_database().unwrap();
        let after_ok_ms: i64 = db.conn.lock().unwrap().query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
        assert_eq!(after_ok_ms, initial_ms, "busy_timeout is preserved after compaction");
        assert_eq!(after_ok_ms, expected_ms);
        // VACUUM cannot run inside a transaction; the drop guard must still restore busy_timeout.
        db.conn.lock().unwrap().execute_batch("BEGIN IMMEDIATE").unwrap();
        assert!(db.compact_database().is_err(), "compaction fails inside an active transaction");
        {
            let c = db.conn.lock().unwrap();
            let after_err_ms: i64 = c.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
            assert_eq!(after_err_ms, initial_ms, "busy_timeout is restored after failed compaction");
            c.execute_batch("ROLLBACK").unwrap();
        }
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn slim_storage_batch_is_atomic_for_rows_and_cursor() {
        let db = db();
        session(&db, "s-atomic");
        for index in 0..3 {
            legacy_tool(&db, "s-atomic", &format!("legacy-{index}"), json!({"aggregatedOutput":"x".repeat(50_000)}), json!({"command":"npm test"}));
        }
        // Fail on the second row's UPDATE to verify the first row's UPDATE rolls back too.
        db.conn.lock().unwrap().execute_batch(
            "CREATE TRIGGER fail_second_slim BEFORE UPDATE ON tool_calls \
             WHEN OLD.id = 'legacy-1' BEGIN SELECT RAISE(ABORT, 'mid-batch failure'); END;"
        ).unwrap();
        assert!(db.slim_storage_batch(3).is_err());
        assert!(stored(&db, "tool_calls", "legacy-0").get("raw").is_some(), "first row update rolled back");
        assert_eq!(db.slim_candidates().unwrap(), 3);
        assert_eq!(db.slim_progress().unwrap(), json!({}));
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_second_slim;").unwrap();

        // Fail on writing the progress cursor to verify all row updates roll back with it.
        db.conn.lock().unwrap().execute_batch(
            "CREATE TRIGGER fail_slim_cursor BEFORE INSERT ON settings \
             WHEN NEW.key = 'internal.maintenance.slim.v1' BEGIN SELECT RAISE(ABORT, 'cursor failure'); END;"
        ).unwrap();
        assert!(db.slim_storage_batch(3).is_err());
        for index in 0..3 {
            assert!(stored(&db, "tool_calls", &format!("legacy-{index}")).get("raw").is_some(), "row {index} rolled back with cursor");
        }
        assert_eq!(db.slim_candidates().unwrap(), 3);
        assert_eq!(db.slim_progress().unwrap(), json!({}));
        db.conn.lock().unwrap().execute_batch("DROP TRIGGER fail_slim_cursor;").unwrap();

        // Once clear, the batch commits rows and cursor together.
        let step = db.slim_storage_batch(3).unwrap();
        assert_eq!(step.changed, 3);
        assert_eq!(db.slim_candidates().unwrap(), 0);
        assert_eq!(db.slim_progress().unwrap()["rows"], 3);
    }

    // -----------------------------------------------------------------------
    // 29 December 2026: clearing old tool output

    fn days_ago_stamp(days: i64) -> String {
        (Utc::now() - Duration::days(days)).to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    fn set_session_old(db: &Storage, id: &str, days: i64, state: &str) {
        let c = db.conn.lock().unwrap();
        c.execute("UPDATE sessions SET state=?2, updated_at=?3 WHERE id=?1", params![id, state, days_ago_stamp(days)]).unwrap();
    }

    fn output_row(id: &str, session: &str, output: Option<&str>) -> Value {
        let mut data = json!({
            "id": id, "sessionId": session, "kind": "commandExecution", "title": "Ran cargo test",
            "state": "completed", "startedAt": "2026-11-01T10:00:00.000Z", "completedAt": "2026-11-01T10:00:01.000Z",
            "detail": {
                "label": "Ran cargo test", "command": "cargo test", "exitCode": 101, "fileCount": 3,
                "path": "src/a.ts", "error": "the test failed", "output": output.unwrap_or(""),
            },
        });
        if output.is_none() { data["detail"].as_object_mut().unwrap().remove("output"); }
        data
    }

    fn insert_tool(db: &Storage, id: &str, session: &str, data: &Value) {
        let c = db.conn.lock().unwrap();
        c.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,?2,NULL,'completed',?3)", params![id, session, data.to_string()]).unwrap();
    }

    #[test]
    fn a_preview_counts_what_clearing_would_touch_and_changes_nothing() {
        let db = db();
        session(&db, "s-old");
        session(&db, "s-new");
        session(&db, "s-busy");
        session(&db, "s-clean");
        set_session_old(&db, "s-old", 40, "idle");
        set_session_old(&db, "s-clean", 40, "idle");
        set_session_old(&db, "s-busy", 40, "working");
        set_session_old(&db, "s-new", 10, "idle");
        insert_tool(&db, "old-1", "s-old", &output_row("old-1", "s-old", Some(&"x".repeat(1200))));
        insert_tool(&db, "old-2", "s-old", &output_row("old-2", "s-old", Some("short")));
        insert_tool(&db, "old-none", "s-old", &output_row("old-none", "s-old", None));
        insert_tool(&db, "busy-1", "s-busy", &output_row("busy-1", "s-busy", Some("busy output")));
        insert_tool(&db, "new-1", "s-new", &output_row("new-1", "s-new", Some("recent output")));
        insert_tool(&db, "clean-1", "s-clean", &output_row("clean-1", "s-clean", None));
        db.append_message("s-old", "t", "assistant", "an answer that stays").unwrap();
        db.conn.lock().unwrap().execute("UPDATE messages SET created_at=?1 WHERE session_id='s-old'", [days_ago_stamp(40)]).unwrap();
        let before: Vec<String> = {
            let c = db.conn.lock().unwrap();
            let mut q = c.prepare("SELECT data FROM tool_calls ORDER BY id").unwrap();
            let tools = q.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
            let mut m = c.prepare("SELECT content FROM messages ORDER BY id").unwrap();
            let messages = m.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
            let settings: String = c.query_row("SELECT COALESCE(COUNT(*),0) FROM settings", [], |r| r.get::<_, i64>(0)).unwrap().to_string();
            tools.into_iter().chain(messages).chain(std::iter::once(settings)).collect()
        };
        let estimate = db.tool_output_preview(30).unwrap();
        assert_eq!(estimate, ToolOutputEstimate { conversations: 1, rows: 2, bytes: 1205 }, "only the old idle conversation with output counts");
        assert_eq!(db.tool_output_preview(7).unwrap(), ToolOutputEstimate { conversations: 2, rows: 3, bytes: 1205 + "recent output".len() as u64 }, "seven days includes the ten-day-old conversation too");
        // Nothing changed: no row, no message, no setting (no cursor either).
        let after: Vec<String> = {
            let c = db.conn.lock().unwrap();
            let mut q = c.prepare("SELECT data FROM tool_calls ORDER BY id").unwrap();
            let tools = q.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
            let mut m = c.prepare("SELECT content FROM messages ORDER BY id").unwrap();
            let messages = m.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
            let settings: String = c.query_row("SELECT COALESCE(COUNT(*),0) FROM settings", [], |r| r.get::<_, i64>(0)).unwrap().to_string();
            tools.into_iter().chain(messages).chain(std::iter::once(settings)).collect()
        };
        assert_eq!(before, after, "a preview changes nothing");
        assert_eq!(db.tool_output_progress().unwrap(), json!({}), "no cursor is written by a preview");
    }

    #[test]
    fn clearing_old_output_keeps_messages_answers_approvals_and_errors_byte_identical() {
        let db = db();
        session(&db, "s-clear");
        set_session_old(&db, "s-clear", 45, "idle");
        let mut with_result = output_row("row-a", "s-clear", Some(&"A".repeat(500)));
        with_result["detail"]["result"] = json!("the result body");
        insert_tool(&db, "row-a", "s-clear", &with_result);
        insert_tool(&db, "row-b", "s-clear", &output_row("row-b", "s-clear", None));
        db.append_message("s-clear", "t-1", "user", "the question").unwrap();
        db.append_message("s-clear", "t-1", "assistant", "the answer, byte for byte").unwrap();
        db.conn.lock().unwrap().execute("UPDATE messages SET created_at=?1 WHERE session_id='s-clear'", [days_ago_stamp(45)]).unwrap();
        let approval = json!({"id": "perm-1", "sessionId": "s-clear", "title": "Write a.ts", "detail": "Writes a file.", "error": "denied", "choices": ["allow", "deny"], "status": "pending"});
        db.insert_permission("perm-1", "s-clear", "req-1", "Write a.ts", Some("Writes a file."), &["allow".into(), "deny".into()], &approval, &json!({})).unwrap();
        let before_messages: Vec<String> = { let c = db.conn.lock().unwrap(); let mut q = c.prepare("SELECT id||'|'||content||'|'||role FROM messages ORDER BY sequence").unwrap(); q.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<_, _>>().unwrap() };
        let before_permission: String = { let c = db.conn.lock().unwrap(); c.query_row("SELECT data FROM permission_requests WHERE id='perm-1'", [], |r| r.get(0)).unwrap() };
        let before_error: String = stored(&db, "tool_calls", "row-a")["detail"]["error"].as_str().unwrap().to_owned();
        let before_title: String = stored(&db, "tool_calls", "row-a")["title"].as_str().unwrap().to_owned();
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 20);
            if db.tool_output_clear_batch(1, 30).unwrap().done { break; }
        }
        let cleared = stored(&db, "tool_calls", "row-a");
        assert_eq!(cleared["outputRemoved"], json!(true));
        assert_eq!(cleared["outputBytes"], json!(500 + "the result body".len() as u64));
        assert!(cleared["detail"].get("output").is_none() && cleared["detail"].get("result").is_none());
        assert_eq!(cleared["detail"]["command"], "cargo test");
        assert_eq!(cleared["detail"]["exitCode"], 101);
        assert_eq!(cleared["detail"]["path"], "src/a.ts");
        assert_eq!(cleared["detail"]["fileCount"], 3);
        assert_eq!(cleared["detail"]["error"], before_error, "an error is never touched");
        assert_eq!(cleared["title"], before_title);
        assert_eq!(cleared["state"], "completed");
        let untouched = stored(&db, "tool_calls", "row-b");
        assert_eq!(untouched, output_row("row-b", "s-clear", None), "a row with no output is left exactly as it was");
        let after_permission: String = { let c = db.conn.lock().unwrap(); c.query_row("SELECT data FROM permission_requests WHERE id='perm-1'", [], |r| r.get(0)).unwrap() };
        assert_eq!(before_permission, after_permission, "the approval row is byte-identical");
        let after_messages: Vec<String> = { let c = db.conn.lock().unwrap(); let mut q = c.prepare("SELECT id||'|'||content||'|'||role FROM messages ORDER BY sequence").unwrap(); q.query_map([], |r| r.get::<_, String>(0)).unwrap().collect::<Result<_, _>>().unwrap() };
        assert_eq!(before_messages, after_messages, "messages and answers are byte-identical");
        assert_eq!(db.tool_output_preview(30).unwrap(), ToolOutputEstimate::default(), "nothing left to clear");
        // A second pass touches nothing again.
        let again = db.tool_output_clear_batch(10, 30).unwrap();
        assert!(again.done);
        assert_eq!(stored(&db, "tool_calls", "row-a"), cleared);
    }

    #[test]
    fn a_turn_that_starts_mid_cleanup_stops_it_and_a_later_pass_resumes() {
        let db = db();
        session(&db, "s-a");
        session(&db, "s-b");
        set_session_old(&db, "s-a", 60, "idle");
        set_session_old(&db, "s-b", 60, "idle");
        for index in 0..3 {
            insert_tool(&db, &format!("a-{index}"), "s-a", &output_row(&format!("a-{index}"), "s-a", Some(&"a".repeat(100))));
        }
        insert_tool(&db, "b-0", "s-b", &output_row("b-0", "s-b", Some(&"b".repeat(100))));
        let first = db.tool_output_clear_batch(1, 30).unwrap();
        assert!(!first.stopped && !first.done && first.rows == 1, "{first:?}");
        assert_eq!(first.session.as_deref(), Some("s-a"), "one conversation is finished before the next begins");
        // A turn starts: the next batch changes nothing and says it stopped.
        set_session_old(&db, "s-b", 60, "working");
        let before_b = stored(&db, "tool_calls", "b-0");
        let before_a1 = stored(&db, "tool_calls", "a-1");
        let stopped = db.tool_output_clear_batch(1, 30).unwrap();
        assert!(stopped.stopped && stopped.rows == 0 && stopped.bytes == 0, "{stopped:?}");
        assert_eq!(stored(&db, "tool_calls", "b-0"), before_b, "nothing changed while the turn ran");
        assert_eq!(stored(&db, "tool_calls", "a-1"), before_a1, "the cursor stayed where it was");
        // The turn ends: the pass resumes at the cursor and finishes both.
        set_session_old(&db, "s-b", 60, "idle");
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 20);
            let step = db.tool_output_clear_batch(1, 30).unwrap();
            assert!(!step.stopped);
            if step.done { break; }
        }
        assert_eq!(db.tool_output_preview(30).unwrap(), ToolOutputEstimate::default());
        assert_eq!(stored(&db, "tool_calls", "b-0")["outputRemoved"], json!(true));
        let progress = db.tool_output_progress().unwrap();
        assert_eq!(progress["conversations"], 2);
        assert!(progress["doneAt"].as_str().is_some());
    }

    #[test]
    fn storage_tool_output_days_takes_only_zero_seven_thirty_or_ninety() {
        for good in [0, 7, 30, 90] {
            assert!(validate_setting_value("storage.toolOutputDays", &json!(good)).is_ok(), "{good}");
        }
        for bad in [json!(1), json!(14), json!(91), json!("30"), json!(null), json!(true)] {
            assert!(validate_setting_value("storage.toolOutputDays", &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_finished_pass_starts_the_next_one_from_the_first_conversation() {
        let db = db();
        session(&db, "b-later");
        set_session_old(&db, "b-later", 60, "idle");
        insert_tool(&db, "b-1", "b-later", &output_row("b-1", "b-later", Some("later output")));
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 10);
            if db.tool_output_clear_batch(2, 30).unwrap().done { break; }
        }
        assert_eq!(stored(&db, "tool_calls", "b-1")["outputRemoved"], json!(true));
        let first = db.tool_output_progress().unwrap();
        assert!(first["doneAt"].as_str().is_some(), "the pass finished: {first}");
        assert_eq!(first["lifetimeRows"], 1);
        // A conversation whose id sorts before the finished pass's last one
        // becomes old later; a new pass must still reach it.
        session(&db, "a-earlier");
        set_session_old(&db, "a-earlier", 60, "idle");
        insert_tool(&db, "a-1", "a-earlier", &output_row("a-1", "a-earlier", Some("earlier output")));
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 10);
            if db.tool_output_clear_batch(2, 30).unwrap().done { break; }
        }
        assert_eq!(stored(&db, "tool_calls", "a-1")["outputRemoved"], json!(true), "a new pass starts from the first conversation again");
        let progress = db.tool_output_progress().unwrap();
        assert_eq!(progress["rows"], 1, "this pass has its own counter: {progress}");
        assert_eq!(progress["lifetimeRows"], 2, "{progress}");
        assert_eq!(progress["lifetimeConversations"], 2, "{progress}");
    }

    #[test]
    fn a_conversation_waiting_for_permission_is_left_alone_and_does_not_stop_others() {
        let db = db();
        session(&db, "s-wait");
        session(&db, "s-go");
        set_session_old(&db, "s-wait", 60, "waiting_permission");
        set_session_old(&db, "s-go", 60, "idle");
        insert_tool(&db, "wait-1", "s-wait", &output_row("wait-1", "s-wait", Some("keep the waiting output")));
        insert_tool(&db, "go-1", "s-go", &output_row("go-1", "s-go", Some("old output")));
        let before = stored(&db, "tool_calls", "wait-1");
        let first = db.tool_output_clear_batch(10, 30).unwrap();
        assert!(!first.stopped, "waiting_permission does not stop the pass");
        assert_eq!(stored(&db, "tool_calls", "wait-1"), before, "the waiting conversation is untouched");
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 10);
            if db.tool_output_clear_batch(10, 30).unwrap().done { break; }
        }
        assert_eq!(stored(&db, "tool_calls", "go-1")["outputRemoved"], json!(true), "another conversation is still cleared");
        assert_eq!(stored(&db, "tool_calls", "wait-1"), before);
        assert_eq!(db.tool_output_preview(30).unwrap(), ToolOutputEstimate::default());
    }

    #[test]
    fn one_verified_pre_cleanup_copy_stays_and_other_files_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("retinue-backups-{}", Uuid::new_v4()));
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).unwrap();
        let path = dir.join("retinue.db");
        let db = Storage::open(&path).unwrap();
        session(&db, "s-backup");
        let old_db = backups.join("retinue-pre-cleanup-20200101T000000.0000000Z.db");
        let old_manifest = backups.join("retinue-pre-cleanup-20200101T000000.0000000Z.manifest.json");
        let migration = backups.join("retinue-pre-v1-20200101T000000.0000000Z.db");
        let bogus = backups.join("retinue-pre-cleanup-not-a-stamp.db");
        let notes = backups.join("notes.txt");
        for file in [&old_db, &old_manifest, &migration, &bogus, &notes] { fs::write(file, b"x").unwrap(); }
        let first = db.pre_cleanup_backup(&path).unwrap();
        let first_path = PathBuf::from(first["backupPath"].as_str().unwrap());
        assert!(first_path.is_file(), "the new copy is verified");
        assert!(!old_db.exists() && !old_manifest.exists(), "an older exact pair is removed");
        for kept in [&migration, &bogus, &notes] { assert!(kept.exists(), "{} is not ours and stays", kept.display()); }
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = db.pre_cleanup_backup(&path).unwrap();
        let second_path = PathBuf::from(second["backupPath"].as_str().unwrap());
        assert_ne!(first_path, second_path);
        assert!(!first_path.exists(), "the older copy is removed only after the new one is verified");
        assert!(!first_path.with_extension("manifest.json").exists(), "with its manifest");
        let listed = pre_cleanup_backups(&path);
        assert_eq!(listed.len(), 1, "one safety copy stays: {listed:?}");
        assert_eq!(listed[0].db, second_path);
        assert_eq!(listed[0].bytes, fs::metadata(&second_path).unwrap().len());
        assert_eq!(listed[0].manifest, second_path.with_extension("manifest.json"));
        drop(db);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_finished_slim_pass_stays_finished_even_with_zero_rows_changed() {
        let db = db();
        session(&db, "s-finished");
        let data = json!({"id": "over-cap", "sessionId": "s-finished", "kind": "edit", "title": "Edit", "state": "completed", "detail": {"blob": "x".repeat(70_000)}});
        db.conn.lock().unwrap()
            .execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES('over-cap','s-finished',NULL,'completed',?1)", params![data.to_string()])
            .unwrap();
        assert_eq!(db.slim_candidates().unwrap(), 1, "a row over the cap still counts as a candidate");
        for rows in [0u64, 5] {
            {
                let c = db.conn.lock().unwrap();
                save_progress_in(&c, SLIM_KEY, &json!({"stage": 3, "cursor": 0, "rows": rows, "bytesBefore": 10, "bytesAfter": 5, "startedAt": "2026-12-29T10:00:00.000Z", "updatedAt": "2026-12-29T10:00:00.000Z"})).unwrap();
            }
            let before = db.slim_progress().unwrap();
            assert!(db.slim_pass_finished().unwrap());
            assert_eq!(db.begin_slim_pass().unwrap(), "2026-12-29T10:00:00.000Z");
            assert_eq!(db.slim_progress().unwrap(), before, "a finished pass is never reset");
            assert!(db.slim_storage_batch(10).unwrap().done, "a finished pass stays done");
            assert_eq!(db.slim_candidates().unwrap(), 1, "the over-cap row is untouched");
        }
        {
            let c = db.conn.lock().unwrap();
            save_progress_in(&c, SLIM_KEY, &json!({"stage": 3, "rows": 0})).unwrap();
        }
        let before = db.slim_progress().unwrap();
        assert!(db.slim_pass_finished().unwrap(), "finished with no rows changed and no start stamp");
        let _ = db.begin_slim_pass().unwrap();
        assert_eq!(db.slim_progress().unwrap(), before, "begin never writes over a finished pass");
    }

    #[test]
    fn a_cleared_row_is_never_counted_again_by_the_preview() {
        let db = db();
        session(&db, "s-cleared-preview");
        set_session_old(&db, "s-cleared-preview", 45, "idle");
        insert_tool(&db, "cleared-0", "s-cleared-preview", &output_row("cleared-0", "s-cleared-preview", Some(&"x".repeat(2000))));
        assert_eq!(db.tool_output_preview(30).unwrap().rows, 1);
        let mut guard = 0;
        loop {
            guard += 1;
            assert!(guard < 10);
            if db.tool_output_clear_batch(10, 30).unwrap().done { break; }
        }
        let row = stored(&db, "tool_calls", "cleared-0");
        assert_eq!(row["outputRemoved"], json!(true));
        assert!(row["detail"].get("output").is_none() && row["detail"].get("result").is_none());
        for days in [7, 30, 90] {
            assert_eq!(db.tool_output_preview(days).unwrap(), ToolOutputEstimate::default(), "a cleared row is never counted again ({days} days)");
        }
    }
}