// 20 November 2026: the background cleanup, the size report and the one
// owner-started compaction. Included into the daemon's own test module.

#[tokio::test]
async fn storage_maintenance_reports_the_file_both_jobs_and_the_retention() {
    let (st, _) = state();
    let report = dispatch(&st, "storage.maintenance", json!({})).await.unwrap();
    assert!(report["fileBytes"].as_u64().is_some_and(|bytes| bytes > 0), "{report}");
    assert!(["none", "full", "incremental"].contains(&report["autoVacuum"].as_str().unwrap()), "{report}");
    assert_eq!(report["eventRetentionDays"], 3);
    assert!(report["compaction"]["estimateSeconds"].as_u64().unwrap() >= 5);
    assert!(report["compaction"]["requiredFreeBytes"].as_u64().is_some());
    assert!(report["sizes"]["toolCalls"]["rows"].as_u64().is_some(), "the per-table sizes are reported");
    assert!(report["sizes"]["events"]["bytes"].as_u64().is_some());
    assert!(report["toolSlim"].is_object() || report["toolSlim"].is_null());
}

#[tokio::test]
async fn compacting_the_database_needs_the_owners_confirmation() {
    let (st, _) = state();
    let refused = dispatch(&st, "storage.vacuum", json!({})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument", "without confirm nothing is rewritten");
    // The in-memory test database makes the work trivial; the reply still names
    // both sizes and the mode it leaves behind.
    let done = dispatch(&st, "storage.vacuum", json!({"confirm":true})).await.unwrap();
    assert!(done["beforeBytes"].as_u64().is_some() && done["afterBytes"].as_u64().is_some(), "{done}");
    assert_eq!(done["autoVacuum"], "incremental");
}

#[test]
fn the_compaction_estimate_is_bounded() {
    assert_eq!(super::upkeep::compaction_seconds(0), 5);
    assert_eq!(super::upkeep::compaction_seconds(1_300_000_000), 61);
    assert_eq!(super::upkeep::compaction_seconds(1_000_000_000_000), 900);
}

#[tokio::test]
async fn the_first_background_pass_backs_up_and_slims_old_rows() {
    let env = crate::test_env::TestEnv::new("upkeep");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    st.db.create_session("s-upkeep", "rt-test", "codex", ".", "Upkeep").unwrap();
    // A row exactly as the version before this wave wrote it, through its own
    // connection: the storage crate no longer writes a payload at all.
    let data = json!({
        "id": "old", "sessionId": "s-upkeep", "kind": "edit", "title": "Edit", "state": "completed",
        "raw": {"type":"tool_use","name":"Edit","input":{"file_path":"a.ts","old_string":"x".repeat(300_000)}},
        "startedAt": "2026-11-01T10:00:00.000Z",
        "detail": {"path": "a.ts", "label": "Edited a.ts"},
    });
    {
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES('old','s-upkeep',NULL,'completed',?1)", [data.to_string()]).unwrap();
    }
    assert_eq!(st.db.slim_candidates().unwrap(), 1);
    super::upkeep::slim_old_rows(&st, &path).await;
    let backups = cleanup_backups(&env.data_root().join("backups"));
    assert_eq!(backups, 1, "one verified backup is written before the first row changes");
    let row: String = rusqlite::Connection::open(&path).unwrap()
        .query_row("SELECT data FROM tool_calls WHERE id='old'", [], |r| r.get(0)).unwrap();
    assert!(!row.contains("\"raw\""), "the provider payload is gone");
    assert!(row.contains("\"path\":\"a.ts\""), "the detail the tool view shows stays");
    assert!(row.len() < 2_000, "the row is now the size of what the UI reads: {row}");
    assert_eq!(st.db.slim_candidates().unwrap(), 0);
    // A second pass has nothing to do, so it takes no second backup.
    super::upkeep::slim_old_rows(&st, &path).await;
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 1);
}

#[tokio::test]
async fn tool_output_days_is_validated_and_preview_changes_nothing() {
    let (st, _) = state();
    for bad in [json!(1), json!(14), json!(91), json!("30"), json!(null)] {
        let refused = dispatch(&st, "settings.set", json!({"key": "storage.toolOutputDays", "value": bad})).await.unwrap_err();
        assert_eq!(refused.1.code, "invalid_argument", "{bad}");
    }
    for good in [0, 7, 30, 90] {
        let saved = dispatch(&st, "settings.set", json!({"key": "storage.toolOutputDays", "value": good})).await.unwrap();
        assert_eq!(saved, json!({"saved": true}), "{good}");
        assert_eq!(st.db.settings().unwrap()["storage.toolOutputDays"], json!(good));
    }
    let (st, _) = state();
    let preview = dispatch(&st, "storage.toolOutput.preview", json!({})).await.unwrap();
    assert_eq!(preview, json!({"conversations": 0, "rows": 0, "bytes": 0, "backupBytes": 0}), "off by default: nothing would be cleared");
    let refused = dispatch(&st, "storage.toolOutput.preview", json!({"days": 14})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");
    for days in [0, 7, 30, 90] {
        assert_eq!(dispatch(&st, "storage.toolOutput.preview", json!({"days": days})).await.unwrap(), json!({"conversations": 0, "rows": 0, "bytes": 0, "backupBytes": 0}));
    }
}

#[tokio::test]
async fn clearing_old_tool_output_takes_a_verified_backup_and_stops_on_a_turn() {
    let env = crate::test_env::TestEnv::new("tool-output-clear");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    st.db.create_session("s-old-output", "rt-test", "codex", ".", "Old output").unwrap();
    st.db.update_session_state("s-old-output", "idle").unwrap();
    st.db.create_session("s-busy", "rt-test", "codex", ".", "Busy").unwrap();
    st.db.update_session_state("s-busy", "working").unwrap();
    let old = (chrono::Utc::now() - chrono::Duration::days(40)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    {
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute("UPDATE sessions SET updated_at=?2 WHERE id=?1", rusqlite::params!["s-old-output", old]).unwrap();
        for index in 0..3 {
            let data = json!({
                "id": format!("old-{index}"), "sessionId": "s-old-output", "kind": "commandExecution",
                "title": "Ran cargo test", "state": "completed", "startedAt": old, "completedAt": old,
                "detail": {"label": "Ran cargo test", "command": "cargo test", "exitCode": 0, "output": "x".repeat(300)},
            });
            writer.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,'s-old-output',NULL,'completed',?2)",
                rusqlite::params![format!("old-{index}"), data.to_string()]).unwrap();
        }
    }
    let preview = dispatch(&st, "storage.toolOutput.preview", json!({"days": 30})).await.unwrap();
    assert_eq!(preview, json!({"conversations": 1, "rows": 3, "bytes": 900, "backupBytes": 0}), "{preview}");
    // A turn is running elsewhere: the pass stops before a backup or any row change.
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 0, "no backup is taken while a turn runs");
    assert_eq!(dispatch(&st, "storage.toolOutput.preview", json!({"days": 30})).await.unwrap()["rows"], 3);
    // Once idle, the pass backs up once and clears the old conversation's rows.
    st.db.update_session_state("s-busy", "idle").unwrap();
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 1, "one verified backup before the first row changes");
    let backup_size = std::fs::read_dir(env.data_root().join("backups")).unwrap().flatten()
        .find(|entry| { let name = entry.file_name().to_string_lossy().into_owned(); name.starts_with("retinue-pre-cleanup-") && name.ends_with(".db") })
        .and_then(|entry| entry.metadata().ok()).map(|meta| meta.len()).unwrap_or(0);
    assert!(backup_size > 0);
    assert_eq!(
        dispatch(&st, "storage.toolOutput.preview", json!({"days": 30})).await.unwrap(),
        json!({"conversations": 0, "rows": 0, "bytes": 0, "backupBytes": backup_size}),
        "the preview reports the safety copy's size"
    );
    let row: String = rusqlite::Connection::open(&path).unwrap()
        .query_row("SELECT data FROM tool_calls WHERE id='old-0'", [], |r| r.get(0)).unwrap();
    let row: Value = serde_json::from_str(&row).unwrap();
    assert_eq!(row["outputRemoved"], json!(true));
    assert_eq!(row["outputBytes"], json!(300));
    assert_eq!(row["detail"]["exitCode"], json!(0));
    assert_eq!(row["detail"]["command"], "cargo test");
    assert_eq!(row["title"], "Ran cargo test");

    // A later pass within the day: an earlier-id conversation and one waiting for
    // permission. The waiting one is untouched and does not stop the pass, the
    // earlier one is cleared from the start of a new pass, and no second backup is taken.
    st.db.create_session("s-a-earlier", "rt-test", "codex", ".", "Earlier").unwrap();
    st.db.update_session_state("s-a-earlier", "idle").unwrap();
    st.db.create_session("s-waiting", "rt-test", "codex", ".", "Waiting").unwrap();
    st.db.update_session_state("s-waiting", "waiting_permission").unwrap();
    {
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute("UPDATE sessions SET updated_at=?2 WHERE id=?1", rusqlite::params!["s-a-earlier", old]).unwrap();
        writer.execute("UPDATE sessions SET updated_at=?2 WHERE id=?1", rusqlite::params!["s-waiting", old]).unwrap();
        for (id, session, size) in [("a-0", "s-a-earlier", 400), ("wait-0", "s-waiting", 500)] {
            let data = json!({
                "id": id, "sessionId": session, "kind": "commandExecution", "title": "Ran cargo test", "state": "completed",
                "startedAt": old, "completedAt": old, "detail": {"command": "cargo test", "output": "x".repeat(size)},
            });
            writer.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,?2,NULL,'completed',?3)",
                rusqlite::params![id, session, data.to_string()]).unwrap();
        }
    }
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 1, "no second backup within a day; one safety copy stays");
    let earlier: Value = serde_json::from_str(&rusqlite::Connection::open(&path).unwrap()
        .query_row("SELECT data FROM tool_calls WHERE id='a-0'", [], |r| r.get::<_, String>(0)).unwrap()).unwrap();
    assert_eq!(earlier["outputRemoved"], json!(true), "a new pass starts from the first conversation");
    let waiting: Value = serde_json::from_str(&rusqlite::Connection::open(&path).unwrap()
        .query_row("SELECT data FROM tool_calls WHERE id='wait-0'", [], |r| r.get::<_, String>(0)).unwrap()).unwrap();
    assert_eq!(waiting["detail"]["output"], json!("x".repeat(500)), "the waiting conversation is untouched");
}

#[test]
fn the_vacuum_pacing_yields_the_writer_and_comes_back_gently() {
    use std::time::Duration;
    // A quick step doubles (up to the 2048-page cap); a slow one halves (down to 128).
    assert_eq!(super::upkeep::next_vacuum_batch(128, Duration::from_millis(5)), 256);
    assert_eq!(super::upkeep::next_vacuum_batch(2048, Duration::from_millis(5)), 2048);
    assert_eq!(super::upkeep::next_vacuum_batch(256, Duration::from_millis(150)), 128);
    assert_eq!(super::upkeep::next_vacuum_batch(128, Duration::from_millis(150)), 128);
    assert_eq!(super::upkeep::next_vacuum_batch(512, Duration::from_millis(40)), 512, "an in-between step stays put");
    // The rest after a step is at least three times as long as the step held the writer,
    // and never less than the usual pause between batches.
    assert_eq!(super::upkeep::vacuum_rest(Duration::from_millis(40)), Duration::from_millis(150));
    assert_eq!(super::upkeep::vacuum_rest(Duration::from_millis(80)), Duration::from_millis(240));
}

#[tokio::test]
async fn vacuum_steps_stops_when_a_turn_starts_and_drains_when_idle() {
    let env = crate::test_env::TestEnv::new("vacuum-stops");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    // Switch the file to incremental auto-vacuum first, then leave free pages behind.
    st.db.compact_database().unwrap();
    st.db.create_session("s-vacuum-turn", "rt-test", "codex", ".", "Vacuum").unwrap();
    st.db.update_session_state("s-vacuum-turn", "idle").unwrap();
    {
        let writer = rusqlite::Connection::open(&path).unwrap();
        for index in 0..40 {
            let data = json!({"id": format!("vac-{index}"), "sessionId": "s-vacuum-turn", "detail": {"output": "x".repeat(3000)}});
            writer.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,'s-vacuum-turn',NULL,'completed',?2)",
                rusqlite::params![format!("vac-{index}"), data.to_string()]).unwrap();
        }
        writer.execute("DELETE FROM tool_calls WHERE id IN (SELECT id FROM tool_calls ORDER BY id LIMIT 30)", []).unwrap();
    }
    let before = st.db.database_shape().unwrap();
    assert!(before["freelistPages"].as_u64().unwrap() > 0, "{before}");
    // A running turn (here a conversation in `working`) stops the pass untouched.
    st.db.update_session_state("s-vacuum-turn", "working").unwrap();
    super::upkeep::vacuum_steps(&st).await;
    let during = st.db.database_shape().unwrap();
    assert_eq!(during["freelistPages"], before["freelistPages"], "no page returned while a turn runs");
    // Once idle the pass gives pages back and finishes, even with another
    // conversation waiting for the owner's permission.
    st.db.update_session_state("s-vacuum-turn", "idle").unwrap();
    st.db.create_session("s-vacuum-wait", "rt-test", "codex", ".", "Waiting").unwrap();
    st.db.update_session_state("s-vacuum-wait", "waiting_permission").unwrap();
    super::upkeep::vacuum_steps(&st).await;
    let after = st.db.database_shape().unwrap();
    assert_eq!(after["freelistPages"], 0, "the pass drained the free pages once no turn was working: {after}");
}

fn cleanup_backups(folder: &std::path::Path) -> usize {
    std::fs::read_dir(folder).map(|entries| entries.flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("retinue-pre-cleanup") && name.ends_with(".db")
        })
        .count()).unwrap_or(0)
}

const TOOL_OUTPUT_PROGRESS: &str = "internal.maintenance.tool_output.v1";
const SLIM_PROGRESS: &str = "internal.maintenance.slim.v1";

fn raw_setting(path: &std::path::Path, key: &str, value: &Value) {
    let writer = rusqlite::Connection::open(path).unwrap();
    writer.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", rusqlite::params![key, value.to_string()]).unwrap();
}

fn backup_names(folder: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).map(|entries| entries.flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name.starts_with("retinue-pre-cleanup-") && name.ends_with(".db")).then_some(name)
        }).collect()).unwrap_or_default();
    names.sort();
    names
}

fn set_backup_made_at(folder: &std::path::Path, at: chrono::DateTime<chrono::Utc>) {
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("retinue-pre-cleanup-") || !name.ends_with(".manifest.json") { continue; }
        let mut manifest: Value = serde_json::from_str(&std::fs::read_to_string(entry.path()).unwrap()).unwrap();
        manifest["timestamp"] = json!(at.to_rfc3339_opts(chrono::SecondsFormat::Nanos, true));
        std::fs::write(entry.path(), serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    }
}

fn stamp_at(offset: chrono::Duration) -> String {
    (chrono::Utc::now() + offset).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn seed_old_tool_output(st: &AppState, path: &std::path::Path) {
    st.db.create_session("s-old-output", "rt-test", "codex", ".", "Old output").unwrap();
    st.db.update_session_state("s-old-output", "idle").unwrap();
    let old = stamp_at(-chrono::Duration::days(40));
    let writer = rusqlite::Connection::open(path).unwrap();
    writer.execute("UPDATE sessions SET updated_at=?2 WHERE id=?1", rusqlite::params!["s-old-output", old]).unwrap();
    let data = json!({
        "id": "old-0", "sessionId": "s-old-output", "kind": "commandExecution",
        "title": "Ran cargo test", "state": "completed", "startedAt": old, "completedAt": old,
        "detail": {"label": "Ran cargo test", "command": "cargo test", "exitCode": 0, "output": "x".repeat(300)},
    });
    writer.execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES('old-0','s-old-output',NULL,'completed',?1)", rusqlite::params![data.to_string()]).unwrap();
}

fn seed_tool_output_pass_started(path: &std::path::Path, started_at: &str) {
    raw_setting(path, TOOL_OUTPUT_PROGRESS, &json!({
        "startedAt": started_at,
        "rows": 1, "bytes": 10, "conversations": 0,
        "lifetimeRows": 1, "lifetimeBytes": 10, "lifetimeConversations": 0,
        "lastSession": "", "doneAt": Value::Null,
    }));
}

fn tool_output_cleared(path: &std::path::Path) -> bool {
    let text: String = rusqlite::Connection::open(path).unwrap().query_row("SELECT data FROM tool_calls WHERE id='old-0'", [], |r| r.get(0)).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["outputRemoved"] == json!(true)
}

/// 30 December 2026 (lane G): a resumed old-output pass never clears a row
/// unless a verified copy exists that it may use: one from the last day, or one
/// made after the pass began. A missing copy, or one older than both, is
/// replaced first.
#[tokio::test]
async fn a_resumed_tool_output_pass_clears_only_with_a_usable_verified_copy() {
    // A recent copy (older than this resumed pass, but inside the day) is reused.
    let env = crate::test_env::TestEnv::new("resumed-output-recent");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_old_tool_output(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let before = backup_names(&env.data_root().join("backups"));
    assert_eq!(before.len(), 1);
    seed_tool_output_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(backup_names(&env.data_root().join("backups")), before, "a recent copy is reused: no second backup");
    assert!(tool_output_cleared(&path));

    // A resumed pass with no copy at all takes one before clearing.
    let env = crate::test_env::TestEnv::new("resumed-output-none");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_old_tool_output(&st, &path);
    seed_tool_output_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 1, "a missing copy is written before anything is cleared");
    assert!(tool_output_cleared(&path));

    // A copy older than the pass and older than a day is replaced.
    let env = crate::test_env::TestEnv::new("resumed-output-old");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_old_tool_output(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let old_name = backup_names(&env.data_root().join("backups"))[0].clone();
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    seed_tool_output_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    let after = backup_names(&env.data_root().join("backups"));
    assert_eq!(after.len(), 1);
    assert_ne!(after[0], old_name, "a copy older than the pass does not count: a new one is verified first");
    assert!(tool_output_cleared(&path));

    // A long pass keeps the copy made after it began, even once that is over a day old.
    let env = crate::test_env::TestEnv::new("resumed-output-long");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_old_tool_output(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let made = backup_names(&env.data_root().join("backups"));
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    raw_setting(&path, TOOL_OUTPUT_PROGRESS, &json!({
        "startedAt": stamp_at(-chrono::Duration::days(3)),
        "rows": 1, "bytes": 10, "conversations": 0,
        "lifetimeRows": 1, "lifetimeBytes": 10, "lifetimeConversations": 0,
        "lastSession": "", "doneAt": Value::Null,
    }));
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(backup_names(&env.data_root().join("backups")), made, "a copy made after the pass began is kept, however old");
    assert!(tool_output_cleared(&path));
}

fn seed_legacy_slim_row(st: &AppState, path: &std::path::Path) {
    st.db.create_session("s-slim", "rt-test", "codex", ".", "Slim").unwrap();
    let data = json!({
        "id": "old", "sessionId": "s-slim", "kind": "edit", "title": "Edit", "state": "completed",
        "raw": {"type":"tool_use","name":"Edit","input":{"file_path":"a.ts","old_string":"x".repeat(300_000)}},
        "startedAt": "2026-11-01T10:00:00.000Z",
        "detail": {"path": "a.ts", "label": "Edited a.ts"},
    });
    rusqlite::Connection::open(path).unwrap()
        .execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES('old','s-slim',NULL,'completed',?1)", rusqlite::params![data.to_string()])
        .unwrap();
}

fn seed_slim_pass_started(path: &std::path::Path, started_at: &str) {
    raw_setting(path, SLIM_PROGRESS, &json!({
        "startedAt": started_at, "stage": 0, "cursor": 0, "rows": 1, "bytesBefore": 0, "bytesAfter": 0,
    }));
}

fn legacy_slimmed(path: &std::path::Path) -> bool {
    let text: String = rusqlite::Connection::open(path).unwrap().query_row("SELECT data FROM tool_calls WHERE id='old'", [], |r| r.get(0)).unwrap();
    !text.contains("\"raw\"")
}

/// 30 December 2026 (lane G): the old-row slim pass has the same copy rule on
/// resume as the tool-output pass.
#[tokio::test]
async fn a_resumed_slim_pass_clears_only_with_a_usable_verified_copy() {
    // A recent copy (older than this resumed pass, but inside the day) is reused.
    let env = crate::test_env::TestEnv::new("resumed-slim-recent");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_legacy_slim_row(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let before = backup_names(&env.data_root().join("backups"));
    assert_eq!(before.len(), 1);
    seed_slim_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    assert!(super::upkeep::slim_old_rows(&st, &path).await);
    assert_eq!(backup_names(&env.data_root().join("backups")), before, "a recent copy is reused: no second backup");
    assert!(legacy_slimmed(&path));

    // A resumed pass with no copy at all takes one before clearing.
    let env = crate::test_env::TestEnv::new("resumed-slim-none");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_legacy_slim_row(&st, &path);
    seed_slim_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    assert!(super::upkeep::slim_old_rows(&st, &path).await);
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 1, "a missing copy is written before anything is cleared");
    assert!(legacy_slimmed(&path));

    // A copy older than the pass and older than a day is replaced.
    let env = crate::test_env::TestEnv::new("resumed-slim-old");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_legacy_slim_row(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let old_name = backup_names(&env.data_root().join("backups"))[0].clone();
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    seed_slim_pass_started(&path, &stamp_at(chrono::Duration::zero()));
    assert!(super::upkeep::slim_old_rows(&st, &path).await);
    let after = backup_names(&env.data_root().join("backups"));
    assert_eq!(after.len(), 1);
    assert_ne!(after[0], old_name, "a copy older than the pass does not count: a new one is verified first");
    assert!(legacy_slimmed(&path));

    // A long pass keeps the copy made after it began, even once that is over a day old.
    let env = crate::test_env::TestEnv::new("resumed-slim-long");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_legacy_slim_row(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    let made = backup_names(&env.data_root().join("backups"));
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    seed_slim_pass_started(&path, &stamp_at(-chrono::Duration::days(3)));
    assert!(super::upkeep::slim_old_rows(&st, &path).await);
    assert_eq!(backup_names(&env.data_root().join("backups")), made, "a copy made after the pass began is kept, however old");
    assert!(legacy_slimmed(&path));
}

fn stored_tool_data(path: &std::path::Path, id: &str) -> String {
    rusqlite::Connection::open(path).unwrap().query_row("SELECT data FROM tool_calls WHERE id=?1", [id], |r| r.get(0)).unwrap()
}

fn seed_over_cap_row(st: &AppState, path: &std::path::Path) {
    st.db.create_session("s-overcap", "rt-test", "codex", ".", "Over cap").unwrap();
    let data = json!({
        "id": "over-cap", "sessionId": "s-overcap", "kind": "edit", "title": "Edit", "state": "completed",
        "startedAt": "2026-11-01T10:00:00.000Z",
        "detail": {"blob": "x".repeat(70_000)},
    });
    rusqlite::Connection::open(path).unwrap()
        .execute("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES('over-cap','s-overcap',NULL,'completed',?1)", rusqlite::params![data.to_string()])
        .unwrap();
}

fn seed_finished_slim_progress(path: &std::path::Path, rows: u64) {
    raw_setting(path, SLIM_PROGRESS, &json!({
        "startedAt": stamp_at(-chrono::Duration::days(1)),
        "updatedAt": stamp_at(-chrono::Duration::days(1)),
        "stage": 3, "cursor": 0, "rows": rows, "bytesBefore": 10, "bytesAfter": 5,
    }));
}

/// 30 December 2026 (lane G): a finished slim pass stays finished. Even with a
/// row still over the cap, it records no start, checks no copy, writes none and
/// keeps its record, whether an old copy exists or there is none at all.
#[tokio::test]
async fn a_finished_slim_pass_makes_no_copy_and_keeps_its_progress() {
    // A finished pass that changed rows, with the newest copy two days old.
    let env = crate::test_env::TestEnv::new("finished-slim-old-copy");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_over_cap_row(&st, &path);
    st.db.pre_cleanup_backup(&path).unwrap();
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    let copies = backup_names(&env.data_root().join("backups"));
    seed_finished_slim_progress(&path, 5);
    let progress = st.db.slim_progress().unwrap();
    let row = stored_tool_data(&path, "over-cap");
    assert!(st.db.slim_pass_finished().unwrap());
    assert_eq!(st.db.slim_candidates().unwrap(), 1, "a row over the cap still counts as a candidate");
    assert!(!super::upkeep::slim_old_rows(&st, &path).await, "a finished pass answers false before its copy check");
    assert_eq!(backup_names(&env.data_root().join("backups")), copies, "no new copy for a finished pass");
    assert_eq!(st.db.slim_progress().unwrap(), progress, "the finished progress record is kept");
    assert_eq!(stored_tool_data(&path, "over-cap"), row, "the over-cap row is unchanged");
    assert_eq!(st.db.slim_candidates().unwrap(), 1);

    // Finished with nothing ever changed (rows = 0) and no copy at all.
    let env = crate::test_env::TestEnv::new("finished-slim-no-copy");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_over_cap_row(&st, &path);
    seed_finished_slim_progress(&path, 0);
    let progress = st.db.slim_progress().unwrap();
    let row = stored_tool_data(&path, "over-cap");
    assert!(st.db.slim_pass_finished().unwrap(), "stage 3 is finished even with rows = 0");
    assert!(!super::upkeep::slim_old_rows(&st, &path).await);
    assert_eq!(cleanup_backups(&env.data_root().join("backups")), 0, "no copy is written for a finished pass");
    assert_eq!(st.db.slim_progress().unwrap(), progress);
    assert_eq!(stored_tool_data(&path, "over-cap"), row);
}

/// 30 December 2026 (lane G): a row the old-output cleanup cleared is never
/// counted again by the preview, so a second pass with nothing to clear starts
/// no new pass and makes no copy.
#[tokio::test]
async fn a_second_old_output_pass_with_nothing_to_clear_makes_no_copy() {
    let env = crate::test_env::TestEnv::new("old-output-nothing-new");
    let path = env.data_root().join("retinue.db");
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    seed_old_tool_output(&st, &path);
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    let copies = backup_names(&env.data_root().join("backups"));
    assert_eq!(copies.len(), 1);
    assert!(tool_output_cleared(&path));
    for days in [7, 30, 90] {
        let estimate = st.db.tool_output_preview(days).unwrap();
        assert_eq!((estimate.conversations, estimate.rows, estimate.bytes), (0, 0, 0), "a cleared row is never counted again by the preview ({days} days)");
    }
    // Age the copy past the day: a new pass would write a new one if it started.
    set_backup_made_at(&env.data_root().join("backups"), chrono::Utc::now() - chrono::Duration::days(2));
    let progress = st.db.tool_output_progress().unwrap();
    let row = stored_tool_data(&path, "old-0");
    super::upkeep::clear_old_tool_output(&st, &path, 30, false).await;
    assert_eq!(backup_names(&env.data_root().join("backups")), copies, "with nothing to clear, the second pass makes no copy");
    assert_eq!(st.db.tool_output_progress().unwrap(), progress, "and does not start a new pass");
    assert_eq!(stored_tool_data(&path, "old-0"), row, "the cleared row stays cleared");
}
