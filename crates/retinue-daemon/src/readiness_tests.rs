use super::phase2a_tests::state;
use super::*;

/// The shell names this type itself (it does not depend on
/// `retinue-protocol`), so a rename must break here as well as there.
#[test]
fn the_shell_and_the_daemon_agree_on_the_starting_line() {
    assert_eq!(DAEMON_STARTING_TYPE, "retinued.starting");
    assert_eq!(DAEMON_READY_TYPE, "retinued.ready");
}

/// A protocol version and nothing else: no address, no capability, no path.
#[test]
fn the_starting_line_carries_a_protocol_version_and_nothing_else() {
    let line = serde_json::to_string(&DaemonStarting {
        message_type: DAEMON_STARTING_TYPE.to_string(),
        protocol_version: PROTOCOL_VERSION,
    })
    .unwrap();
    assert_eq!(line, r#"{"type":"retinued.starting","protocolVersion":1}"#);
}

/// Everything settled before the ready line must still happen, once: a
/// durable team brief is restored and a retry that missed its window while
/// the daemon was down is dropped.
#[tokio::test]
async fn the_previous_process_is_settled_before_the_ready_line() {
    let (st, _events) = state();
    let agent = st.db.agent_create(&json!({"name":"Worker","runtimeId":"rt-test"})).unwrap().0;
    st.db
        .create_session_for_agent("resume-side", "rt-test", "codex", ".", "Side", agent["id"].as_str())
        .unwrap();
    // Busy, so the drain the restore starts leaves the brief where it is and
    // the assertion below is about the restore alone.
    st.db.update_session_state("resume-side", "working").unwrap();
    st.db
        .team_queue_add("resume-side", "Do it", &json!({"kind":"blob_message"}), 1, false)
        .unwrap();
    let missed = (Utc::now() - chrono::Duration::seconds(600)).to_rfc3339_opts(SecondsFormat::Millis, true);
    st.db
        .queue_add("resume-side", &json!({"text":"Please continue.","meta":{"retryOf":"turn-a"}}), "retry", Some(missed.as_str()))
        .unwrap();
    assert_eq!(st.db.team_queue_rows(None).unwrap().len(), 1);
    assert_eq!(st.db.queue_list("resume-side").unwrap().len(), 1);

    settle_previous_process(&st).await;

    assert_eq!(st.team.queued_texts("resume-side").await, vec!["Do it".to_owned()], "the waiting brief is back in memory");
    assert_eq!(st.db.team_queue_rows(None).unwrap().len(), 1, "the durable row stays until it is delivered");
    assert!(st.db.queue_list("resume-side").unwrap().is_empty(), "the retry that missed its window is gone");
}

/// The deferred half really does the sweeps it owns, and only after the
/// ready line: an old saved tool output is removed with its empty folder.
#[tokio::test]
async fn the_deferred_sweeps_run_after_the_ready_line() {
    let (st, _events) = state();
    let dir = std::env::temp_dir().join(format!("retinue-ready-{}", Uuid::new_v4()));
    let conversation = dir.join("tool-output").join("conv");
    std::fs::create_dir_all(&conversation).unwrap();
    let stale = conversation.join("old.txt");
    std::fs::write(&stale, "old").unwrap();
    let file = std::fs::File::options().write(true).open(&stale).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(8 * 24 * 60 * 60)).unwrap();
    drop(file);
    *st.team.data_dir.lock().unwrap() = Some(dir.clone());

    let (_delete_armed, delete_waits) = tokio::sync::mpsc::unbounded_channel();
    resume_after_ready(st.clone(), delete_waits).await;

    assert!(!stale.exists(), "a saved output older than the week is pruned");
    assert!(!conversation.exists(), "the folder it empties goes with it");
    let _ = std::fs::remove_dir_all(&dir);
}
