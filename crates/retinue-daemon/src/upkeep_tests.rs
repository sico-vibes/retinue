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
