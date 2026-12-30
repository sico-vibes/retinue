//! Keeping the stored database small, in the background (20 November 2026).
//!
//! The owner's database reached 1.3 GB: every tool call kept its provider's raw
//! payload for ever (982 MB in 2,410 edit rows) and the event log was never
//! trimmed (166 MB). New rows are slim at write time; this module deals with
//! what was already stored, and it is careful about when:
//!
//! * **Never inside `Storage::open` and never before the ready line.** Startup
//!   already misses the shell's ten-second limit on a busy disk; the cleanup
//!   would make that worse. `start_at_boot` is called once, after the ready
//!   line, and its first pass waits `FIRST_PASS` so the window can open.
//! * **A verified backup first.** The first pass copies the database with the
//!   storage crate's own verified backup (integrity check and row counts into a
//!   manifest under `backups/`), and skips the whole cleanup with one log line
//!   when the disk cannot hold the copy.
//! * **Small batches, resumable.** 200 rows a transaction with a short pause,
//!   and a cursor in `settings`, so a restart continues where it stopped.
//! * **Compaction is the owner's.** Giving the pages back needs one full
//!   `VACUUM`, which rewrites the file; that is offered as a Doctor action with
//!   a size and a time estimate and never run automatically. Once the file is
//!   in incremental auto-vacuum mode, `PRAGMA incremental_vacuum` returns a few
//!   pages per step here.

use std::path::Path;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use chrono::{SecondsFormat, Utc};
use retinue_storage::maintenance::{EVENT_RETENTION_DAYS, EVENT_TRIM_BATCH, SLIM_BATCH, TOOL_OUTPUT_BATCH, VACUUM_STEP_PAGES};
use serde_json::{json, Value};

use crate::{derr, AppState, DispatchError};

/// The first pass waits this long after the ready line, so opening the window
/// and the first snapshot never share the disk with the cleanup.
const FIRST_PASS: Duration = Duration::from_secs(45);
/// A short yield between batches: the point is to stay out of a turn's way.
const BETWEEN_BATCHES: Duration = Duration::from_millis(150);
/// After a finished pass, look again this often for events that have become
/// older than the retention window while the app stayed open.
const PASS_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Free space kept beside the backup copy, on top of its own size.
const BACKUP_MARGIN_BYTES: u64 = 64 * 1024 * 1024;
/// The compaction estimate assumes this write speed; the owner's disk measured
/// slower under load, so it is deliberately conservative.
const COMPACTION_BYTES_PER_SECOND: u64 = 20 * 1024 * 1024;
/// The smallest and largest `PRAGMA incremental_vacuum` steps, in 4 KB pages.
/// A step starts small and doubles while it stays quick, so returning a large
/// backlog never holds the writer for one long call (T3 Code #66665).
const VACUUM_STEP_FIRST_PAGES: u32 = 128;
/// A step taking at least this long halves the next step.
const VACUUM_SLOW_STEP: Duration = Duration::from_millis(100);
/// A step finishing within this long doubles the next step.
const VACUUM_FAST_STEP: Duration = Duration::from_millis(20);
/// While the WAL is larger than this, a pass stops: a long-held reader cannot
/// recycle it, and each write makes it longer (T3 Code #64302).
const WAL_PAUSE_BYTES: u64 = 128 * 1024 * 1024;
/// At most one verified pre-cleanup copy is written this often; one safety copy
/// stays in `backups/` and older copies of the cleanup are removed once a newer
/// verified one exists.
const BACKUP_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Called once from `run()` after the ready line. It only spawns.
pub fn start_at_boot(st: &AppState) {
    let state = st.clone();
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_PASS).await;
        loop {
            pass(&state).await;
            tokio::time::sleep(PASS_INTERVAL).await;
        }
    });
}

async fn pass(st: &AppState) {
    let database = crate::paths::database();
    let backup_ready = slim_old_rows(st, &database).await;
    trim_old_events(st).await;
    if let Err(error) = st.db.mcp_usage_prune() { tracing::warn!(error = %error, "old MCP usage rows could not be removed"); }
    let days = tool_output_days(st);
    if days > 0 {
        clear_old_tool_output(st, &database, days, backup_ready).await;
    }
    vacuum_steps(st).await;
}

/// `storage.toolOutputDays`: 0 keeps old tool output for ever (the default);
/// 7, 30 or 90 days lets the background pass clear it from conversations idle
/// that long. An unreadable value means 0, so nothing is deleted by accident.
fn tool_output_days(st: &AppState) -> i64 {
    st.db
        .settings()
        .ok()
        .and_then(|settings| settings["storage.toolOutputDays"].as_u64())
        .filter(|days| [7, 30, 90].contains(days))
        .map(|days| days as i64)
        .unwrap_or(0)
}

/// Whether a turn is live in memory (the storage rows are checked by the batch
/// itself). A turn that starts stops the cleanup and the vacuum pass; a
/// conversation waiting for the owner's permission does not (it can wait days),
/// and that conversation itself stays untouched by the eligibility check.
async fn has_live_turn(st: &AppState) -> bool {
    let active: Vec<String> = st.active_turns.lock().await.keys().cloned().collect();
    active.iter().any(|session_id| {
        !matches!(st.db.session_state(session_id).ok().flatten().as_deref(), Some("waiting_permission"))
    })
}

/// When a verified pre-cleanup copy was made, from its manifest. A copy with no
/// readable manifest is not a verified copy and is never relied on.
fn cleanup_backup_made_at(backup: &retinue_storage::maintenance::PreCleanupBackup) -> Option<chrono::DateTime<Utc>> {
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(&backup.manifest).ok()?).ok()?;
    if manifest["integrity"].as_str() != Some("ok") { return None; }
    chrono::DateTime::parse_from_rfc3339(manifest["timestamp"].as_str()?).ok().map(|at| at.with_timezone(&Utc))
}

fn parse_pass_start(stamp: &str) -> Option<chrono::DateTime<Utc>> {
    chrono::DateTime::parse_from_rfc3339(stamp).ok().map(|at| at.with_timezone(&Utc))
}

/// Whether a verified pre-cleanup copy exists that this pass may rely on: made
/// within the last day, or made after the pass began (a resumed pass keeps the
/// copy its own start produced, however long ago). A resumed pass with no copy,
/// or with only one older than the pass and the day, takes a new copy before
/// clearing anything.
fn usable_cleanup_backup(database: &Path, pass_started: Option<chrono::DateTime<Utc>>) -> bool {
    let now = Utc::now();
    retinue_storage::maintenance::pre_cleanup_backups(database).into_iter().any(|backup| {
        let Some(made) = cleanup_backup_made_at(&backup) else { return false };
        let recent = now.signed_duration_since(made).to_std().is_ok_and(|age| age < BACKUP_EVERY);
        recent || pass_started.is_some_and(|start| made >= start)
    })
}

/// Clear old tool output from conversations idle for at least `days` and with
/// no running turn: the stored output body is replaced by `outputRemoved: true`
/// and its size, while title, status, exit code, file names and counts, errors,
/// messages and approvals stay. Same rules as the slim cleanup: a verified
/// backup before the first row changes, small batches of one conversation at a
/// time, a resumable cursor, and it stops when a turn starts.
pub(crate) async fn clear_old_tool_output(st: &AppState, database: &Path, days: i64, backup_ready: bool) {
    let estimate = match st.db.tool_output_preview(days) {
        Ok(estimate) => estimate,
        Err(error) => {
            tracing::warn!(error = %error, "the tool-output cleanup could not count its rows");
            return;
        }
    };
    if estimate.rows == 0 {
        return;
    }
    // A turn already running stops the pass before it takes a backup or touches
    // anything; the next pass tries again.
    if has_live_turn(st).await || st.db.turn_running().unwrap_or(false) {
        return;
    }
    let pass_started = match st.db.begin_tool_output_pass() {
        Ok(stamp) => parse_pass_start(&stamp),
        Err(error) => {
            tracing::warn!(error = %error, "the tool-output cleanup could not record its pass start");
            return;
        }
    };
    if !backup_ready && !usable_cleanup_backup(database, pass_started) {
        let size = std::fs::metadata(database).map(|entry| entry.len()).unwrap_or(0);
        if let Some(free) = free_bytes(database) {
            if free < size + BACKUP_MARGIN_BYTES {
                tracing::warn!(
                    free_bytes = free,
                    database_bytes = size,
                    rows = estimate.rows,
                    "tool-output cleanup skipped: not enough free disk space for the verified backup"
                );
                return;
            }
        }
        match st.db.pre_cleanup_backup(database) {
            Ok(backup) => {
                tracing::info!(bytes = backup["bytes"].as_u64().unwrap_or(0), "tool-output cleanup: verified backup written");
            }
            Err(error) => {
                tracing::warn!(error = %error, rows = estimate.rows, "tool-output cleanup skipped: the verified backup could not be written");
                return;
            }
        }
    }
    loop {
        if has_live_turn(st).await || st.db.turn_running().unwrap_or(false) {
            break;
        }
        match st.db.tool_output_clear_batch(TOOL_OUTPUT_BATCH, days) {
            Ok(step) if step.stopped => break,
            Ok(step) if step.done => {
                if step.rows > 0 {
                    tracing::info!(
                        rows = step.rows,
                        bytes = step.bytes,
                        conversations = step.conversations,
                        "tool-output cleanup finished"
                    );
                }
                break;
            }
            Ok(_) => tokio::time::sleep(BETWEEN_BATCHES).await,
            Err(error) => {
                tracing::warn!(error = %error, "tool-output cleanup stopped; it resumes after the next start");
                break;
            }
        }
    }
}

/// Strip the provider payload from rows written before 20 November 2026, one
/// batch at a time. The verified backup is taken once, before the first row
/// changes, and a disk that cannot hold it skips the work with one log line.
/// Answers whether a verified pre-cleanup backup is in place for this pass (so
/// the tool-output cleanup that follows can share it instead of copying again).
pub(crate) async fn slim_old_rows(st: &AppState, database: &Path) -> bool {
    let remaining = match st.db.slim_candidates() {
        Ok(count) => count,
        Err(error) => {
            tracing::warn!(error = %error, "the tool-call cleanup could not count its rows");
            return false;
        }
    };
    if remaining == 0 {
        return false;
    }
    // This cleanup is one-time. A finished pass stays finished even when a row
    // still counts as a candidate (a write can end a few bytes over the cap):
    // it records no start, checks no copy, copies nothing and answers false so
    // the old-output cleanup checks for its own copy.
    match st.db.slim_pass_finished() {
        Ok(true) => return false,
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(error = %error, "the tool-call cleanup could not read its progress");
            return false;
        }
    }
    let pass_started = match st.db.begin_slim_pass() {
        Ok(stamp) => parse_pass_start(&stamp),
        Err(error) => {
            tracing::warn!(error = %error, "the tool-call cleanup could not record its pass start");
            return false;
        }
    };
    if !usable_cleanup_backup(database, pass_started) {
        let size = std::fs::metadata(database).map(|entry| entry.len()).unwrap_or(0);
        if let Some(free) = free_bytes(database) {
            if free < size + BACKUP_MARGIN_BYTES {
                tracing::warn!(
                    free_bytes = free,
                    database_bytes = size,
                    rows = remaining,
                    "tool-call cleanup skipped: not enough free disk space for the verified backup"
                );
                return false;
            }
        }
        match st.db.pre_cleanup_backup(database) {
            Ok(backup) => {
                tracing::info!(bytes = backup["bytes"].as_u64().unwrap_or(0), "tool-call cleanup: verified backup written");
            }
            Err(error) => {
                // The backup is the line that must not be crossed: without it,
                // nothing is rewritten.
                tracing::warn!(error = %error, rows = remaining, "tool-call cleanup skipped: the verified backup could not be written");
                return false;
            }
        }
    }
    let backup_ready = true;
    loop {
        match st.db.slim_storage_batch(SLIM_BATCH) {
            Ok(step) if step.done => {
                let progress = st.db.slim_progress().unwrap_or(Value::Null);
                tracing::info!(
                    rows = progress["rows"].as_u64().unwrap_or(0),
                    freed_bytes = progress["bytesBefore"].as_u64().unwrap_or(0).saturating_sub(progress["bytesAfter"].as_u64().unwrap_or(0)),
                    "tool-call cleanup finished"
                );
                break;
            }
            Ok(_) => tokio::time::sleep(BETWEEN_BATCHES).await,
            Err(error) => {
                tracing::warn!(error = %error, "tool-call cleanup stopped; it resumes after the next start");
                break;
            }
        }
    }
    backup_ready
}

/// Drop events the window no longer replays. `turn.error` and both context
/// events are never dropped (storage still reads them for their row); everything
/// older than the retention window goes, in batches.
async fn trim_old_events(st: &AppState) {
    let through = match st.db.event_head() {
        Ok(head) => head,
        Err(error) => {
            tracing::warn!(error = %error, "the event-log trim could not read the newest sequence");
            return;
        }
    };
    if through == 0 {
        return;
    }
    loop {
        match st.db.trim_events_batch(EVENT_TRIM_BATCH, through) {
            Ok(step) if step.done => {
                if step.deleted > 0 {
                    tracing::info!(deleted = step.deleted, retention_days = EVENT_RETENTION_DAYS, "event log trimmed");
                }
                break;
            }
            Ok(_) => tokio::time::sleep(BETWEEN_BATCHES).await,
            Err(error) => {
                tracing::warn!(error = %error, "the event-log trim stopped; it resumes after the next start");
                break;
            }
        }
    }
}

/// Once the file is in incremental auto-vacuum mode, hand pages back a step at
/// a time, gently (T3 Code #64302, #66665, #68395). A step starts at 128 pages
/// and doubles while it stays quick, halving again when a step holds the writer
/// for 100 ms or more; after each step the loop rests at least three times as
/// long as the step held the database connection, so a writer waiting behind it
/// runs between steps. A running turn stops the pass, and so does a WAL past
/// 128 MiB (a held reader cannot recycle it). The cap (200 steps) keeps a pass
/// finite; another pass continues after it.
pub(crate) async fn vacuum_steps(st: &AppState) {
    let Ok(shape) = st.db.database_shape() else { return };
    if shape["autoVacuum"].as_u64() != Some(2) || shape["freelistPages"].as_u64().unwrap_or(0) == 0 {
        return;
    }
    let mut batch = VACUUM_STEP_FIRST_PAGES.clamp(1, VACUUM_STEP_PAGES);
    for _ in 0..200 {
        if has_live_turn(st).await || st.db.turn_running().unwrap_or(false) {
            break;
        }
        if wal_bytes().is_some_and(|bytes| bytes > WAL_PAUSE_BYTES) {
            break;
        }
        let started = Instant::now();
        match st.db.incremental_vacuum(batch) {
            Ok(0) => break,
            Ok(pages) => {
                let held = started.elapsed();
                tracing::debug!(pages, "incremental vacuum returned pages to the disk");
                batch = next_vacuum_batch(batch, held);
                // Rest at least three times as long as the step held the writer.
                tokio::time::sleep(vacuum_rest(held)).await;
            }
            Err(error) => {
                tracing::warn!(error = %error, "incremental vacuum failed");
                break;
            }
        }
    }
}

/// The next step's page count: double a quick step (up to the cap), halve a
/// slow one (down to the floor), leave an in-between one alone.
pub(crate) fn next_vacuum_batch(current: u32, held: Duration) -> u32 {
    let smallest = VACUUM_STEP_FIRST_PAGES.clamp(1, VACUUM_STEP_PAGES);
    if held <= VACUUM_FAST_STEP {
        current.saturating_mul(2).clamp(smallest, VACUUM_STEP_PAGES)
    } else if held >= VACUUM_SLOW_STEP {
        (current / 2).max(smallest)
    } else {
        current.max(smallest)
    }
}

/// How long the vacuum loop rests after a step: at least three times how long
/// the step held the writer, and never less than the usual pause.
pub(crate) fn vacuum_rest(held: Duration) -> Duration {
    held.saturating_mul(3).max(BETWEEN_BATCHES)
}

/// The size of the database's write-ahead log now, when it can be read.
fn wal_bytes() -> Option<u64> {
    let mut path = crate::paths::database().into_os_string();
    path.push("-wal");
    std::fs::metadata(Path::new(&path)).ok().map(|entry| entry.len())
}

/// A rough time for the one compaction: the file has to be read and written once.
pub(crate) fn compaction_seconds(bytes: u64) -> u64 {
    (bytes / COMPACTION_BYTES_PER_SECOND).clamp(5, 900)
}

/// What the Doctor and `storage.maintenance` report: the file's size, what
/// compaction would give back, both background jobs' progress, and the
/// compaction offer.
pub fn summary(st: &AppState) -> Result<Value, DispatchError> {
    let shape = st.db.database_shape().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    let size = shape["sizeBytes"].as_u64().unwrap_or(0);
    let reclaimable = shape["reclaimableBytes"].as_u64().unwrap_or(0);
    let mode = shape["autoVacuum"].as_u64().unwrap_or(0);
    let database = crate::paths::database();
    let free = free_bytes(&database);
    Ok(json!({
        "fileBytes": size,
        "pageBytes": shape["pageSize"],
        "pageCount": shape["pageCount"],
        "freelistPages": shape["freelistPages"],
        "reclaimableBytes": reclaimable,
        "autoVacuum": match mode { 1 => "full", 2 => "incremental", _ => "none" },
        "freeBytes": free,
        "compaction": {
            "needed": reclaimable >= 8 * 1024 * 1024,
            // A full VACUUM writes a new copy beside the old one.
            "requiredFreeBytes": size + BACKUP_MARGIN_BYTES,
            "estimateSeconds": compaction_seconds(size),
        },
        "toolSlim": st.db.slim_progress().unwrap_or(Value::Null),
        "eventTrim": st.db.event_trim_progress().unwrap_or(Value::Null),
        "eventRetentionDays": EVENT_RETENTION_DAYS,
        "checkedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
    }))
}

/// `storage.maintenance` (status) and `storage.vacuum` (the owner's compaction).
/// Both are desktop-only: sizes and the free-space reading are the owner's at
/// the computer, and the compaction rewrites the database file.
pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "storage.maintenance" => {
            let mut summary = summary(st)?;
            let stats = st.db.storage_stats().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            summary["sizes"] = json!({
                "toolCalls": {"rows": stats.tool_rows, "bytes": stats.tool_bytes},
                "fileChanges": {"rows": stats.file_rows, "bytes": stats.file_bytes},
                "permissions": {"bytes": stats.permission_bytes},
                "events": {"rows": stats.event_rows, "bytes": stats.event_bytes},
                "messages": {"bytes": stats.message_bytes},
                "turns": {"bytes": stats.turn_bytes},
                "sessions": {"bytes": stats.session_bytes},
            });
            Ok(summary)
        }
        // 29 December 2026: what clearing old tool output would touch, without
        // changing anything. `days` defaults to `storage.toolOutputDays`; 7, 30
        // and 90 are accepted (0 means nothing to clear).
        "storage.toolOutput.preview" => {
            let days = match p.get("days") {
                None | Some(Value::Null) => tool_output_days(st),
                Some(value) => value.as_i64().filter(|days| matches!(days, 0 | 7 | 30 | 90)).ok_or_else(|| {
                    derr("invalid_argument", "days must be 0 (none), 7, 30 or 90", StatusCode::BAD_REQUEST)
                })?,
            };
            let backup_bytes = st
                .db
                .database_path()
                .and_then(|database| retinue_storage::maintenance::pre_cleanup_backups(database).into_iter().next())
                .map(|backup| backup.bytes)
                .unwrap_or(0);
            if days == 0 {
                return Ok(json!({"conversations": 0, "rows": 0, "bytes": 0, "backupBytes": backup_bytes}));
            }
            let estimate = st
                .db
                .tool_output_preview(days)
                .map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"conversations": estimate.conversations, "rows": estimate.rows, "bytes": estimate.bytes, "backupBytes": backup_bytes}))
        }
        "storage.vacuum" => {
            if p["confirm"] != true {
                return Err(derr("invalid_argument", "Compacting the database rewrites the file. Confirm it first.", StatusCode::BAD_REQUEST));
            }
            let shape = st.db.database_shape().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            let size = shape["sizeBytes"].as_u64().unwrap_or(0);
            let reclaimable = shape["reclaimableBytes"].as_u64().unwrap_or(0);
            let database = crate::paths::database();
            if let Some(free) = free_bytes(&database) {
                if free < size + BACKUP_MARGIN_BYTES {
                    return Err(derr(
                        "conflict",
                        "There is not enough free disk space for the compaction. Free some space and try again; nothing was changed.",
                        StatusCode::CONFLICT,
                    ));
                }
            }
            let db = st.db.clone();
            let done = tokio::task::spawn_blocking(move || db.compact_database())
                .await
                .map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?
                .map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({
                "beforeBytes": done["beforeBytes"],
                "afterBytes": done["afterBytes"],
                "reclaimedBytes": reclaimable,
                "millis": done["millis"],
                "autoVacuum": "incremental",
            }))
        }
        _ => Err(derr("unsupported", "That storage method does not exist.", StatusCode::NOT_FOUND)),
    }
}

/// Free bytes on the volume that holds `path`. `None` where the platform has no
/// cheap answer for it; the verified backup's own failure is then the guard.
#[cfg(windows)]
pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut free: u64 = 0;
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that lives for the call,
    // and the two optional output pointers are null.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

/// Free bytes on the volume that holds `path`. On Unix this is `statvfs` on the
/// path itself (the same answer `df` prints); a path with no accessible volume
/// answers `None`, which only means the guard is skipped, never that space is
/// short.
#[cfg(unix)]
pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c_path` is a NUL-terminated C string that lives for the call, and
    // `stat` is a zeroed struct of the right type for the call to fill.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    // The fields are `u64` on 64-bit Linux but narrower on 32-bit targets.
    #[allow(clippy::unnecessary_cast)]
    let free = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
    (ok == 0).then_some(free)
}

#[cfg(not(any(windows, unix)))]
pub(crate) fn free_bytes(_path: &Path) -> Option<u64> {
    None
}
