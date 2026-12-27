use retinue_adapter_claude::ClaudeAdapter;
use retinue_agent_core::{AgentAdapter, AgentCapabilities, AgentEvent, BackgroundTask, BackgroundTaskKind, ContextChangeReason, ExecOptions, Liveness, ModelCatalog, NewSessionRequest, PromptRequest, RuntimeSpec, SessionHandle, SteerOutcome, SteerRequest};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tokio::sync::mpsc;
use uuid::Uuid;

fn paths() -> (PathBuf, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("retinue-claude-fake-{}", Uuid::new_v4()));
    let private = root.join("private-tmp");
    let audit = root.join("argv.jsonl");
    std::fs::create_dir_all(&root).unwrap();
    (root, private, audit)
}

fn runtime(audit: &std::path::Path, extra: &[&str]) -> RuntimeSpec {
    let mut args = vec![format!("--fake-audit={}", audit.display())];
    args.extend(extra.iter().map(|v| (*v).to_owned()));
    RuntimeSpec { runtime_id: "claude-test".into(), provider: "claude".into(), executable: PathBuf::from(env!("CARGO_BIN_EXE_fake-claude")), args, cwd: None }
}

fn setup_test_acl(root: &std::path::Path) -> PathBuf {
    let system_root = root.join("fake-system");
    let system32 = system_root.join("System32");
    std::fs::create_dir_all(&system32).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_fake-icacls"), system32.join("icacls.exe")).unwrap();
    system_root
}

async fn events_through_turn(rx: &mut mpsc::Receiver<AgentEvent>) -> Vec<AgentEvent> {
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
        let done = matches!(event, AgentEvent::TurnCompleted | AgentEvent::Error { .. });
        seen.push(event);
        if done { return seen; }
    }
}

async fn wait_session_start(rx: &mut mpsc::Receiver<AgentEvent>) {
    loop { if matches!(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap(), AgentEvent::SessionStarted { .. }) { return; } }
}

fn audit(path: &std::path::Path) -> Vec<Value> {
    std::fs::read_to_string(path).unwrap_or_default().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn index(args: &[String], flag: &str) -> usize { args.iter().position(|arg| arg == flag).unwrap() }

#[tokio::test]
async fn compact_boundary_emits_context_reset_then_a_compaction_context_change() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-compact-boundary"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest { session_id: "s-compact".into(), project_path: root.clone(), exec_options: ExecOptions::default() },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-compact".into(), text: "hello".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    let reset = seen.iter().position(|event| matches!(event, AgentEvent::ContextReset)).expect("context reset");
    let changed = seen.iter().position(|event| matches!(event, AgentEvent::ContextChanged { reason: ContextChangeReason::Compaction, context_lost: false })).expect("compaction context change");
    assert!(reset < changed, "the reset is sent before the context-change notice");
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn fake_process_launches_bypass_flags_only_for_bypass_mode(){
    for (mode,name) in [(retinue_agent_core::ApprovalMode::Ask,"ask"),(retinue_agent_core::ApprovalMode::Auto,"auto"),(retinue_agent_core::ApprovalMode::Bypass,"bypass")]{
        let(root,_,audit_path)=paths();let system=setup_test_acl(&root);let adapter=ClaudeAdapter::with_test_acl_executable(root.join("private-tmp"),system);let rt=runtime(&audit_path,&[]);let(tx,mut rx)=mpsc::channel(32);
        let handle=adapter.new_session(&rt,NewSessionRequest{session_id:name.into(),project_path:root.clone(),exec_options:ExecOptions{approval_mode:mode,..ExecOptions::default()}},tx).await.unwrap();wait_session_start(&mut rx).await;adapter.close_session(&handle).await.unwrap();
        let rows=audit(&audit_path);assert_eq!(rows.len(),1);let args=rows[0]["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
        assert!(!args.contains(&"--permission-prompt-tool"), "the host control protocol does not require an MCP permission tool");
        if mode==retinue_agent_core::ApprovalMode::Bypass{assert!(args.windows(2).any(|w|w==["--permission-mode","bypassPermissions"]));assert!(args.contains(&"--allow-dangerously-skip-permissions"));}
        else{assert!(args.windows(2).any(|w|w==["--permission-mode","default"]));assert!(!args.contains(&"bypassPermissions"));assert!(!args.contains(&"--allow-dangerously-skip-permissions"));}
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[tokio::test]
async fn default_permission_uses_the_stream_json_host_control_protocol() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-permission-roundtrip"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest {
                session_id: "s-permission-roundtrip".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-permission-roundtrip".into(),
                text: "hello".into(),
                exec_options: ExecOptions::default(),
            },
        )
        .await
        .unwrap();

    let permission_id = loop {
        if let AgentEvent::PermissionRequested { provider_request_id, .. } = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap() { break provider_request_id }
    };
    assert_eq!(permission_id, "s-permission-roundtrip:17");
    adapter.reply_permission(&permission_id, "allow").await.unwrap();
    let completed = events_through_turn(&mut rx).await;
    assert!(completed.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    let rows = audit(&audit_path);
    let args = rows[0]["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
    assert!(!args.contains(&"--permission-prompt-tool"));
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

/// T3 Code #41174 (23 November 2026): an idle conversation's Claude CLI holds
/// about 140 MB. It is released after two minutes with no turn running, and the
/// next message resumes it natively with `--resume`.
#[tokio::test]
async fn an_idle_conversation_releases_its_cli_and_resumes_on_the_next_message() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root)
        .with_idle_release(Duration::from_millis(120));
    let rt = runtime(&audit_path, &[]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-idle".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let first_pid = adapter.process_id(&handle.session_id).await.expect("a live process after the first turn");
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-idle-1".into(), text: "hello".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)), "{seen:?}");
    // The release fires with no turn running; the fake exits when its stdin closes.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while adapter.process_id(&handle.session_id).await == Some(first_pid) {
        assert!(tokio::time::Instant::now() < deadline, "the idle CLI is released");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(adapter.liveness(&handle.session_id).await, Liveness::Dead, "the released connection reports its process gone");
    // The next message restarts the CLI with `--resume <provider id>`.
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-idle-2".into(), text: "again".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)), "the resumed turn completes: {seen:?}");
    let rows = audit(&audit_path);
    assert_eq!(rows.len(), 2, "one start, one resume: {rows:?}");
    let resumed = rows[1]["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
    let at = resumed.iter().position(|arg| *arg == "--resume").expect("a resumed start");
    assert!(at + 1 < resumed.len(), "the resumed CLI carries its provider session id: {resumed:?}");
    assert!(!resumed.contains(&"--session-id"), "a resume is not a fresh session: {resumed:?}");
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

/// 14 December 2026: a turn that starts a background Bash (`run_in_background`)
/// keeps its CLI after the idle timeout, because closing it would kill the dev
/// server or watcher; a plain idle turn is still released.
#[tokio::test]
async fn background_work_keeps_the_idle_cli_alive_but_a_plain_turn_is_released() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    // A background Bash started by the turn: the process must stay.
    let adapter = ClaudeAdapter::with_test_acl_executable(private.clone(), system_root.clone())
        .with_idle_release(Duration::from_millis(120));
    let rt = runtime(&audit_path, &["--fake-background-bash"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-background".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let pid = adapter.process_id(&handle.session_id).await.expect("a live process");
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-background".into(), text: "start the server".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::ToolStarted { .. })), "the background call is a tool row: {seen:?}");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(adapter.process_id(&handle.session_id).await, Some(pid), "a background Bash keeps its CLI after the idle timeout");
    assert_eq!(adapter.liveness(&handle.session_id).await, Liveness::Alive);
    adapter.close_session(&handle).await.unwrap();

    // The same setup without background work is released as before.
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root)
        .with_idle_release(Duration::from_millis(120));
    let rt = runtime(&audit_path, &[]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-plain-idle".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let pid = adapter.process_id(&handle.session_id).await.expect("a live process");
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-plain-idle".into(), text: "hello".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    events_through_turn(&mut rx).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while adapter.process_id(&handle.session_id).await == Some(pid) {
        assert!(tokio::time::Instant::now() < deadline, "a plain idle turn is released");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::fs::remove_dir_all(root).unwrap();
}

/// 25 December 2026, R3-05: the CLI sends its whole list of background work. It was kept
/// as a number, so nobody could see what ran or end one piece of it.
#[tokio::test]
async fn background_work_is_a_list_and_one_piece_of_it_can_be_stopped() {
    async fn changed(rx: &mut mpsc::Receiver<AgentEvent>) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !matches!(rx.recv().await.expect("the session is open"), AgentEvent::BackgroundTasksChanged) {}
        }).await.expect("the list changed");
    }
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-background-tasks"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-tasks".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    assert_eq!(adapter.background_tasks("s-tasks").await, Some(vec![]));
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-tasks".into(), text: "start the server".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::BackgroundTasksChanged)), "{seen:?}");
    let server = BackgroundTask { id: "b1".into(), kind: BackgroundTaskKind::Command, title: Some("Run the dev server".into()) };
    let helper = BackgroundTask { id: "a1".into(), kind: BackgroundTaskKind::Agent, title: None };
    assert_eq!(adapter.background_tasks("s-tasks").await, Some(vec![server, helper.clone()]), "without the CLI's own housekeeping");

    let refused = adapter.stop_background_task("s-tasks", "a1").await;
    assert!(refused.is_err(), "a refusal is not a stop: {refused:?}");
    adapter.stop_background_task("s-tasks", "b1").await.unwrap();
    changed(&mut rx).await;
    assert_eq!(adapter.background_tasks("s-tasks").await, Some(vec![helper]), "the CLI's own list says it is gone");

    // Stopping the turn ends the process, and what it ran ends with it.
    adapter.cancel(&handle).await.unwrap();
    changed(&mut rx).await;
    assert_eq!(adapter.background_tasks("s-tasks").await, Some(vec![]));
    adapter.close_session(&handle).await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

/// 23 December 2026: a background task that finishes makes Claude answer with
/// nobody asking. That is a turn of its own, and its end is never the end of a
/// turn the owner started meanwhile.
#[tokio::test]
async fn a_turn_claude_begins_itself_is_a_turn_and_does_not_end_the_owners() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-own-turn"]);
    let (tx, mut rx) = mpsc::channel(64);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-own".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let prompt = |turn: &str| PromptRequest { attachments: Vec::new(), turn_id: turn.into(), text: "hello".into(), exec_options: ExecOptions::default() };
    adapter.prompt(&handle, prompt("turn-1")).await.unwrap();
    assert!(!events_through_turn(&mut rx).await.iter().any(|event| matches!(event, AgentEvent::OwnTurnStarted { .. })), "the owner's own turn is not one");
    let own = tokio::time::timeout(Duration::from_secs(10), async {
        loop { if let Some(AgentEvent::OwnTurnStarted { turn_id }) = rx.recv().await { return turn_id; } }
    }).await.expect("the task's report opens a turn");
    assert!(!own.is_empty());
    // The owner writes while that turn still runs. Two results follow: only the second is the owner's.
    adapter.prompt(&handle, prompt("turn-2")).await.unwrap();
    let seen = events_through_turn(&mut rx).await;
    let reports = seen.iter().filter(|event| matches!(event, AgentEvent::UsageReport { .. })).count();
    assert_eq!(reports, 2, "both results are counted and one turn ended: {seen:?}");
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::fs::remove_dir_all(root).unwrap();
}

/// One reply can answer the background task and the owner's message together. An
/// unrelated line after it must not leave the owner's turn open for ever.
#[tokio::test]
async fn one_reply_for_both_still_ends_the_owners_turn() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-own-turn", "--fake-one-reply-for-both"]);
    let (tx, mut rx) = mpsc::channel(64);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-both".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let prompt = |turn: &str| PromptRequest { attachments: Vec::new(), turn_id: turn.into(), text: "hello".into(), exec_options: ExecOptions::default() };
    adapter.prompt(&handle, prompt("turn-1")).await.unwrap();
    events_through_turn(&mut rx).await;
    let mut wait_for = async |limit: u64, wanted: fn(&AgentEvent) -> bool| tokio::time::timeout(Duration::from_secs(limit), async {
        while !wanted(&rx.recv().await.expect("the conversation is open")) {}
    }).await;
    wait_for(10, |event| matches!(event, AgentEvent::OwnTurnStarted { .. })).await.expect("the task's report opens a turn");
    adapter.prompt(&handle, prompt("turn-2")).await.unwrap();
    wait_for(30, |event| matches!(event, AgentEvent::TurnCompleted)).await.expect("the owner's turn ends");
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stderr_only_turn_exit_is_forwarded_as_actionable_error() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-stderr-error"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest {
                session_id: "s-stderr-error".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-stderr-error".into(),
                text: "hello".into(),
                exec_options: ExecOptions::default(),
            },
        )
        .await
        .unwrap();

    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::Error { message } if message.contains("429 rate limit exceeded"))));
    assert!(!seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    let diagnostic = adapter.diagnostic("s-stderr-error").await.unwrap();
    assert!(diagnostic.process_running.is_some());
    assert!(diagnostic.stderr_tail.unwrap().contains("429 rate limit exceeded"));
    adapter.close_session(&handle).await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

/// 25 December 2026 (R1-10): Claude's crash sentence was one the shared rule does not
/// know, so a crash was marked as interrupted and never tried again.
#[tokio::test]
async fn a_crash_says_how_it_ended_and_is_tried_again() {
    use retinue_agent_core::{recovery::provider_recovery, RecoveryHintKind};
    const CRASH: &str = "Claude Code process exited unexpectedly (exit code 3)";
    for (words, message, hint) in [
        ("", CRASH.to_owned(), RecoveryHintKind::Overloaded),
        ("Illegal instruction", format!("{CRASH}: Illegal instruction"), RecoveryHintKind::Overloaded),
        // What the CLI said before it died still decides.
        ("HTTP 429 rate limit exceeded", format!("{CRASH}: HTTP 429 rate limit exceeded"), RecoveryHintKind::RateLimited),
    ] {
        let (adapter, handle, mut rx, root) = started("s-crash", &[&format!("--fake-crash={words}")]).await;
        let seen = turn(&adapter, &handle, &mut rx, "turn-crash").await;
        let Some(AgentEvent::Error { message: reported }) = seen.last() else { panic!("a crash fails its turn: {seen:?}") };
        assert_eq!(*reported, message);
        assert_eq!(provider_recovery(&serde_json::json!({"message":reported})), Some(hint), "{reported}");
        adapter.close_session(&handle).await.unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
    // Retinue closing the process is not a crash, so nothing may run it again.
    let (adapter, handle, mut rx, root) = started("s-closed", &["--fake-hold-turn"]).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-closed".into(), text: "harmless test prompt".into(), exec_options: ExecOptions::default() }).await.unwrap();
    while !matches!(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap(), AgentEvent::AssistantMessage { .. }) {}
    adapter.close_session(&handle).await.unwrap();
    let seen = events_through_turn(&mut rx).await;
    let Some(AgentEvent::Error { message }) = seen.last() else { panic!("the turn still ends: {seen:?}") };
    assert_eq!(provider_recovery(&serde_json::json!({"message":message})), None, "{message}");
    std::fs::remove_dir_all(root).unwrap();
}

/// One fake conversation that has started, and what its adapter needs to be closed.
async fn started(session: &str, extra: &[&str]) -> (ClaudeAdapter, SessionHandle, mpsc::Receiver<AgentEvent>, PathBuf) {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let (tx, mut rx) = mpsc::channel(64);
    let handle = adapter
        .new_session(&runtime(&audit_path, extra), NewSessionRequest { session_id: session.into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    (adapter, handle, rx, root)
}

async fn turn(adapter: &ClaudeAdapter, handle: &SessionHandle, rx: &mut mpsc::Receiver<AgentEvent>, id: &str) -> Vec<AgentEvent> {
    adapter.prompt(handle, PromptRequest { attachments: Vec::new(), turn_id: id.into(), text: "harmless test prompt".into(), exec_options: ExecOptions::default() }).await.unwrap();
    events_through_turn(rx).await
}

/// 24 December 2026: a model that thinks for a minute before its first word looked
/// silent, and its healthy turn was stopped at 45 seconds. Its frames say it is
/// working, and nothing of what they hold is passed on.
#[tokio::test]
async fn thinking_counts_as_work_and_its_text_is_never_sent() {
    let (adapter, handle, mut rx, root) = started("s-thinking", &["--fake-thinking"]).await;
    let seen = turn(&adapter, &handle, &mut rx, "turn-thinking").await;
    let working = seen.iter().filter(|event| matches!(event, AgentEvent::Working)).count();
    // The block, its two deltas, the status and the finished block. Not the
    // opening "requesting", which every turn starts with, nor a sub-agent's.
    assert_eq!(working, 5, "{seen:?}");
    let first = seen.iter().position(|event| matches!(event, AgentEvent::Working)).unwrap();
    let words = seen.iter().position(|event| matches!(event, AgentEvent::AssistantMessage { .. })).unwrap();
    assert!(first < words);
    assert!(!format!("{seen:?}").contains("PRIVATE"), "no thinking text leaves the adapter");
    adapter.close_session(&handle).await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn the_clis_own_retries_count_as_work() {
    let (adapter, handle, mut rx, root) = started("s-retrying", &["--fake-api-retry-count=11"]).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-retrying".into(), text: "harmless test prompt".into(), exec_options: ExecOptions::default() }).await.unwrap();
    let mut working = 0;
    while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await {
        if matches!(event, AgentEvent::Working) { working += 1; }
        if working == 11 { break; }
    }
    assert_eq!(working, 11);
    adapter.close_session(&handle).await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

/// 24 December 2026: the CLI names the reset time in an event of its own and ends the
/// turn without it, so a weekly limit was guessed at 1, 2 and 4 hours.
#[tokio::test]
async fn a_rejected_limit_event_gives_the_failed_turn_its_reset_time() {
    let (adapter, handle, mut rx, root) = started("s-limit", &["--fake-limit-turns=rejected-limit,warning-limit,rejected-warning-limit,rejected-ok,limit"]).await;
    let mut waits = Vec::new();
    for index in 0..5 {
        let seen = turn(&adapter, &handle, &mut rx, &format!("turn-{index}")).await;
        waits.push(seen.iter().find_map(|event| match event { AgentEvent::RecoveryHint { retry_after_secs, .. } => Some(*retry_after_secs), _ => None }));
    }
    let days = |wait: &Option<Option<u64>>| wait.is_some_and(|wait| wait.is_some_and(|secs| (431_900..=432_000).contains(&secs)));
    assert!(days(&waits[0]), "the refused window's reset: {waits:?}");
    assert_eq!(waits[1], Some(None), "a warning is not a limit, and says nothing about one");
    assert!(days(&waits[2]), "a warning after it takes nothing back: {waits:?}");
    assert_eq!(waits[3], None, "a turn that ends well is not a limit");
    assert_eq!(waits[4], Some(None), "an earlier turn's reset is not carried over");
    adapter.close_session(&handle).await.unwrap();
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn system_api_retry_updates_only_safe_diagnostic_summary() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-api-retry-count=11"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest {
                session_id: "s-api-retry".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-api-retry".into(),
                text: "harmless test prompt".into(),
                exec_options: ExecOptions::default(),
            },
        )
        .await
        .unwrap();
    let diagnostic = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let diagnostic = adapter.diagnostic("s-api-retry").await.unwrap();
            if diagnostic.api_retry_count == Some(11) { break diagnostic; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    assert_eq!(diagnostic.api_retry_count, Some(11));
    assert!(!diagnostic.api_retry_http_status_seen);
    assert!(diagnostic.api_retry_connection_failure);
    assert!(diagnostic.stderr_tail.is_none(), "raw retry JSON is not stored as stderr");

    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn liveness_is_free_and_finds_a_wedged_or_dead_idle_process() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = std::sync::Arc::new(ClaudeAdapter::with_test_acl_executable(private, system_root));
    let open = |extra: &[&str], session: &'static str| {
        let rt = runtime(&audit_path, extra);
        let adapter = adapter.clone();
        let root = root.clone();
        async move {
            let (tx, mut rx) = mpsc::channel(16);
            let handle = adapter.new_session(&rt, NewSessionRequest { session_id: session.into(), project_path: root, exec_options: ExecOptions::default() }, tx).await.unwrap();
            wait_session_start(&mut rx).await;
            (handle, rx)
        }
    };

    // Alive: the fake answers `get_context_usage` from its own state, and the
    // probe sends no user message (so no model call, no tokens).
    let (handle, _rx) = open(&[], "s-liveness-alive").await;
    assert_eq!(adapter.liveness(&handle.session_id).await, Liveness::Alive);
    adapter.close_session(&handle).await.unwrap();

    // Wedged: the process is alive and reads stdin, but never answers.
    let (handle, _rx) = open(&["--fake-heartbeat-silent"], "s-liveness-wedged").await;
    let wedged = tokio::time::timeout(Duration::from_secs(15), adapter.liveness(&handle.session_id)).await.unwrap();
    assert_eq!(wedged, Liveness::Unresponsive);
    adapter.close_session(&handle).await.unwrap();

    // Dead: the process exits after its turn; the probe finds the closed child.
    let rt = runtime(&audit_path, &["--fake-exit-after-turn"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter.new_session(&rt, NewSessionRequest { session_id: "s-liveness-dead".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx).await.unwrap();
    wait_session_start(&mut rx).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-liveness-dead".into(), text: "hello".into(), exec_options: ExecOptions::default() }).await.unwrap();
    events_through_turn(&mut rx).await;
    let dead = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            if adapter.liveness(&handle.session_id).await == Liveness::Dead { break; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await;
    assert!(dead.is_ok(), "the dead child is found without a prompt");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fake_provider_proves_argv_order_hash_restart_secure_file_lifecycle_and_catalog() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let acl_audit = system_root.join("acl-audit.jsonl"); let acl_arg = format!("--fake-acl-audit={}", acl_audit.display());
    let adapter = ClaudeAdapter::with_test_acl_executable(private.clone(), system_root.clone());
    let rt = runtime(&audit_path, &[acl_arg.as_str()]);
    let (tx, mut rx) = mpsc::channel(64);
    let handle = adapter.new_session(&rt, NewSessionRequest { session_id: "s-fake".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx).await.unwrap();
    wait_session_start(&mut rx).await;
    let requested = ExecOptions { model: Some("claude-sonnet-test".into()), thinking: Some("high".into()), instructions: Some("PRIVATE_SENTINEL_NEVER_IN_ARGS".into()), ..ExecOptions::default() };
    adapter.set_instruction_hash_context("s-fake", Some("hash-one".into()), None).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-1".into(), text: "hello".into(), exec_options: requested.clone() }).await.unwrap();
    let first = events_through_turn(&mut rx).await;
    let applied = first.iter().find_map(|e| if let AgentEvent::ExecApplied { outcomes, .. } = e { Some(outcomes) } else { None }).unwrap();
    assert_eq!(applied["model"].applied, Some(true));
    assert_eq!(applied["model"].evidence_kind, retinue_agent_core::EvidenceKind::ProviderEcho);
    assert_eq!(applied["thinking"].applied, Some(true));
    assert_eq!(applied["thinking"].evidence_kind, retinue_agent_core::EvidenceKind::UsageEffect);
    assert_eq!(applied["thinking"].evidence_value, Some(serde_json::json!(3)));
    assert_eq!(applied["instructions"].evidence_value, Some(serde_json::json!("hash-one")));

    let changed = ExecOptions { model: Some("claude-opus-test".into()), ..requested.clone() };
    adapter.set_instruction_hash_context("s-fake", Some("hash-one".into()), Some("hash-one".into())).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-2".into(), text: "again".into(), exec_options: changed.clone() }).await.unwrap();
    let _ = events_through_turn(&mut rx).await;
    adapter.set_instruction_hash_context("s-fake", Some("hash-two".into()), Some("hash-one".into())).await;
    let changed_instruction = ExecOptions { instructions: Some("PRIVATE_SENTINEL_CHANGED".into()), ..changed };
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-3".into(), text: "third".into(), exec_options: changed_instruction }).await.unwrap();
    let _ = events_through_turn(&mut rx).await;

    let rows = audit(&audit_path);
    assert_eq!(rows.len(), 4, "session launch plus each changed option set must start a provider process");
    let first_turn = rows.iter().find(|row| row["instructionExists"] == true).unwrap();
    assert_eq!(first_turn["aclRestricted"], true, "instruction file permissions must be restrictive while the provider runs");
    let args = first_turn["args"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let model_at = index(&args, "--model");
    let effort_at = index(&args, "--effort");
    let file_at = index(&args, "--append-system-prompt-file");
    let session_at = index(&args, "--session-id");
    assert!(model_at < effort_at && effort_at < file_at && file_at < session_at);
    assert!(!args.iter().any(|arg| arg == "--resume"), "option changes before the first prompt start a fresh provider session");
    assert_eq!(&args[model_at..model_at + 2], &["--model", "claude-sonnet-test"]);
    assert_eq!(&args[effort_at..effort_at + 2], &["--effort", "high"]);
    assert!(!args.iter().any(|arg| arg.contains("PRIVATE_SENTINEL")));
    assert_eq!(args.iter().filter(|arg| arg.as_str() == "--system-prompt-snapshot").count(), 0, "unchanged baseline keeps the default prompt snapshot");
    let changed_hash = rows.iter().find(|row| row["args"].as_array().unwrap().iter().any(|v| v == "hash-two"));
    assert!(changed_hash.is_none(), "hashes must not be passed on argv");
    let changed_args = rows.last().unwrap()["args"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect::<Vec<_>>();
    let off = changed_args.iter().position(|arg| *arg == "--system-prompt-snapshot").unwrap();
    let resume = changed_args.iter().position(|arg| *arg == "--resume").unwrap();
    assert_eq!(&changed_args[off..off + 2], &["--system-prompt-snapshot", "off"]);
    let changed_model = changed_args.iter().position(|arg| *arg == "--model").unwrap();
    let changed_effort = changed_args.iter().position(|arg| *arg == "--effort").unwrap();
    let changed_file = changed_args.iter().position(|arg| *arg == "--append-system-prompt-file").unwrap();
    assert!(changed_model < changed_effort && changed_effort < changed_file && changed_file < off && off < resume);
    let second_turn = rows.iter().find(|row| row["args"].as_array().unwrap().windows(2).any(|pair| pair[0] == "--model" && pair[1] == "claude-opus-test")).unwrap();
    assert!(second_turn["args"].as_array().unwrap().iter().any(|arg| arg == "--resume"), "option changes after a completed provider turn resume the saved session");
    assert_eq!(std::fs::read_to_string(rows.last().unwrap()["instructionPath"].as_str().map(PathBuf::from).unwrap()).unwrap(), "PRIVATE_SENTINEL_CHANGED");

    let catalog: ModelCatalog = adapter.model_catalog(&rt).await.unwrap();
    assert!(!catalog.fallback);
    assert_eq!(catalog.source, "live_query");
    assert!(catalog.validated);
    assert_eq!(catalog.models[0].id, "claude-sonnet-test");
    let audit_rows = audit(&audit_path);
    let catalog_args = audit_rows.last().unwrap()["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
    assert!(!catalog_args.contains(&"--permission-prompt-tool"));
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(std::fs::read_dir(&private).map(|rows| rows.count()).unwrap_or(0), 0, "child shutdown removes instruction and lock files");
    assert!(audit_path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn fake_provider_error_keeps_usage_and_applied_outcomes_unreported() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let acl_audit = system_root.join("acl-audit.jsonl"); let acl_arg = format!("--fake-acl-audit={}", acl_audit.display());
    let adapter = ClaudeAdapter::with_test_acl_executable(private.clone(), system_root.clone());
    let rt = runtime(&audit_path, &["--fake-error", acl_arg.as_str()]);
    let (tx, mut rx) = mpsc::channel(64);
    let handle = adapter.new_session(&rt, NewSessionRequest { session_id: "s-error".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx).await.unwrap();
    wait_session_start(&mut rx).await;
    let options = ExecOptions { model: Some("requested-model".into()), thinking: Some("high".into()), instructions: Some("never-persist-this".into()), ..ExecOptions::default() };
    adapter.set_instruction_hash_context("s-error", Some("desired-hash".into()), None).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-error".into(), text: "hello".into(), exec_options: options }).await.unwrap();
    let seen = events_through_turn(&mut rx).await;
    let usage = seen.iter().find_map(|e| if let AgentEvent::UsageReport { report, .. } = e { Some(report) } else { None }).unwrap();
    assert_eq!(usage.usage_status, "unreported");
    assert_eq!(usage.input_tokens, None);
    assert_eq!(usage.output_tokens, None);
    let outcomes = seen.iter().find_map(|e| if let AgentEvent::ExecApplied { outcomes, .. } = e { Some(outcomes) } else { None }).unwrap();
    assert!(outcomes.values().all(|outcome| outcome.applied.is_none()));
    assert_eq!(audit(&audit_path).iter().filter(|row| row["instructionExists"] == true).count(), 1);
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(std::fs::read_dir(&private).map(|rows| rows.count()).unwrap_or(0), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn failed_option_resume_reports_changed_names_and_provider_reason_without_values() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-resume-reject"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest {
                session_id: "s-option-resume-reject".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;

    adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-before-option-change".into(),
                text: "hello".into(),
                exec_options: ExecOptions::default(),
            },
        )
        .await
        .unwrap();
    assert!(events_through_turn(&mut rx)
        .await
        .iter()
        .any(|event| matches!(event, AgentEvent::TurnCompleted)));

    let instructions = "PRIVATE_BLOB_INSTRUCTIONS_SHOULD_NOT_LEAK";
    let options = ExecOptions {
        model: Some("private-model-value".into()),
        instructions: Some(instructions.into()),
        env: std::collections::BTreeMap::from([("LANG".into(), "PRIVATE_ENV_VALUE".into())]),
        ..ExecOptions::default()
    };
    adapter
        .set_instruction_hash_context(
            "s-option-resume-reject",
            retinue_agent_core::instruction_sha256(instructions),
            Some("prior-instruction-hash".into()),
        )
        .await;
    let error = adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-option-resume-reject".into(),
                text: "hello".into(),
                exec_options: options,
            },
        )
        .await
        .unwrap_err();

    let detail = error.to_string();
    for field in ["model", "instructions", "customEnv", "instruction hash"] {
        assert!(detail.contains(field), "missing changed field {field}: {detail}");
    }
    assert!(detail.contains("provider rejected the stored session id"), "underlying resume reason is retained: {detail}");
    for private_value in [instructions, "private-model-value", "PRIVATE_ENV_VALUE", "hello"] {
        assert!(!detail.contains(private_value), "private value leaked in resume diagnostic: {private_value}");
    }
    let rows = audit(&audit_path);
    assert_eq!(rows.len(), 2);
    assert!(rows[1]["args"].as_array().unwrap().iter().any(|arg| arg == "--resume"));
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn model_change_before_first_prompt_starts_fresh_when_resume_is_rejected() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-resume-reject"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest {
                session_id: "s-first-model-change".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    let instructions = "fresh session instructions";
    adapter
        .set_instruction_hash_context(
            "s-first-model-change",
            retinue_agent_core::instruction_sha256(instructions),
            Some("previous-session-instruction-hash".into()),
        )
        .await;
    let changed_options = ExecOptions {
        model: Some("claude-sonnet-test".into()),
        instructions: Some(instructions.into()),
        ..ExecOptions::default()
    };
    adapter
        .prompt(
            &handle,
            PromptRequest { attachments: Vec::new(),
                turn_id: "turn-first-model-change".into(),
                text: "hello".into(),
                exec_options: changed_options,
            },
        )
        .await
        .unwrap();

    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    assert!(!seen.iter().any(|event| matches!(event, AgentEvent::Error { .. })));
    let fresh_provider_id = seen.iter().find_map(|event| match event {
        AgentEvent::SessionStarted { provider_session_id } => Some(provider_session_id),
        _ => None,
    }).expect("fresh process announces its provider session ID");
    let rows = audit(&audit_path);
    assert_eq!(rows.len(), 2, "model changes before the first prompt restart once");
    let first_id = rows[0]["args"].as_array().unwrap().windows(2).find(|pair| pair[0] == "--session-id").unwrap()[1].as_str().unwrap();
    let fresh_args = rows[1]["args"].as_array().unwrap();
    let fresh_id = fresh_args.windows(2).find(|pair| pair[0] == "--session-id").unwrap()[1].as_str().unwrap();
    assert_ne!(first_id, fresh_id);
    assert_eq!(fresh_provider_id.as_str(), fresh_id);
    assert!(!fresh_args.iter().any(|arg| arg == "--resume"));
    assert!(fresh_args.windows(2).any(|pair| pair[0] == "--model" && pair[1] == "claude-sonnet-test"));
    assert!(!fresh_args.iter().any(|arg| arg == "--system-prompt-snapshot"));
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn init_model_echo_alone_is_not_model_application_evidence() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let acl_audit = system_root.join("acl-audit.jsonl"); let acl_arg = format!("--fake-acl-audit={}", acl_audit.display());
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root.clone());
    let rt = runtime(&audit_path, &["--fake-no-model-usage", acl_arg.as_str()]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter.new_session(&rt, NewSessionRequest { session_id: "s-init-echo".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx).await.unwrap();
    wait_session_start(&mut rx).await;
    let options = ExecOptions { model: Some("echoed-request-model".into()), ..ExecOptions::default() };
    adapter.set_instruction_hash_context("s-init-echo", None, None).await;
    adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-init-only".into(), text: "hello".into(), exec_options: options }).await.unwrap();
    let seen = events_through_turn(&mut rx).await;
    let outcomes = seen.iter().find_map(|event| if let AgentEvent::ExecApplied { outcomes, .. } = event { Some(outcomes) } else { None }).unwrap();
    assert_eq!(outcomes["model"].applied, Some(false));
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn fake_provider_catalog_failure_returns_static_suggestions() {
    let (root, _private, _audit) = paths();
    let adapter = ClaudeAdapter::with_private_tmp_dir(root.join("private"));
    let missing = RuntimeSpec { runtime_id: "missing".into(), provider: "claude".into(), executable: root.join("absent.exe"), args: vec![], cwd: None };
    let catalog = adapter.model_catalog(&missing).await.unwrap();
    assert!(catalog.fallback);
    assert_eq!(catalog.source, "fallback");
    assert!(!catalog.validated);
    assert_eq!(catalog.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["sonnet", "opus", "fable", "haiku"]);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn resume_rejection_requires_the_observed_zero_turn_session_error_shape() {
    for (mode, rejected) in [
        ("--fake-resume-reject", true),
        ("--fake-startup-generic-error", false),
        ("--fake-startup-phrase-error", false),
    ] {
        let (root, private, audit_path) = paths();
        let system_root = setup_test_acl(&root);
        let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
        let rt = runtime(&audit_path, &[mode]);
        let (tx, mut rx) = mpsc::channel(16);
        let result = adapter
            .resume_session(
                &rt,
                retinue_agent_core::ResumeSessionRequest {
                    session_id: format!("resume-{mode}"),
                    provider_session_id: "00000000-0000-4000-8000-000000000000".into(),
                    project_path: root.clone(),
                    exec_options: ExecOptions::default(),
                },
                tx,
            )
            .await;
        if rejected {
            assert!(matches!(result, Err(retinue_agent_core::AdapterError::ResumeRejected)));
            while let Ok(event) = rx.try_recv() {
                assert!(
                    !matches!(event, AgentEvent::UsageReport { .. }),
                    "rejection zeros must not be emitted as usage"
                );
            }
        } else {
            let handle = result.expect("a generic or embedded phrase error is not resume rejection");
            adapter.close_session(&handle).await.unwrap();
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[tokio::test]
async fn resume_that_never_initializes_is_reported_for_a_fresh_retry() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-resume-no-init"]);
    let (tx, _rx) = mpsc::channel(16);
    let result = adapter
        .resume_session(
            &rt,
            retinue_agent_core::ResumeSessionRequest {
                session_id: "resume-no-init".into(),
                provider_session_id: "00000000-0000-4000-8000-000000000000".into(),
                project_path: root.clone(),
                exec_options: ExecOptions::default(),
            },
            tx,
        )
        .await;
    assert!(
        matches!(result, Err(retinue_agent_core::AdapterError::ResumeFailed(_))),
        "a resume that never initializes must be reported so the caller can start fresh"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn fake_provider_emits_prompt_accepted_once_per_prompt_and_not_without_a_stream_event() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &[]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest { session_id: "s-accept".into(), project_path: root.clone(), exec_options: ExecOptions::default() },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    for turn in ["turn-accept-1", "turn-accept-2"] {
        adapter
            .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: turn.into(), text: "hello".into(), exec_options: ExecOptions::default() })
            .await
            .unwrap();
        let seen = events_through_turn(&mut rx).await;
        assert_eq!(seen.iter().filter(|event| matches!(event, AgentEvent::PromptAccepted)).count(), 1, "exactly one acceptance per prompt");
        assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    }
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();

    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-stderr-error"]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(
            &rt,
            NewSessionRequest { session_id: "s-no-accept".into(), project_path: root.clone(), exec_options: ExecOptions::default() },
            tx,
        )
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-no-accept".into(), text: "hello".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(!seen.iter().any(|event| matches!(event, AgentEvent::PromptAccepted)), "a process exit without a stream event is not acceptance");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}


/// FIX39 P13: a permission-mode change on a running Claude conversation
/// relaunches the process with the new mode and resumes the same provider
/// session. The real CLI answers a control request at once but emits
/// `system/init` only once a turn begins, so the resume must be proven without
/// waiting for an init that never arrives.
#[tokio::test]
async fn changed_mode_resumes_a_silent_session_without_waiting_for_init() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-lazy-resume-init"]);
    let (tx, mut rx) = mpsc::channel(32);
    let first = ExecOptions { model: Some("claude-sonnet-test".into()), ..ExecOptions::default() };
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-lazy-resume".into(), project_path: root.clone(), exec_options: first.clone() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-one".into(), text: "one".into(), exec_options: first.clone() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)), "the first turn completes: {seen:?}");

    let changed = ExecOptions { approval_mode: retinue_agent_core::ApprovalMode::Auto, ..first };
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-two".into(), text: "two".into(), exec_options: changed })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)), "the changed-mode turn completes once the resume probe wakes the silent session: {seen:?}");

    let rows = audit(&audit_path);
    assert!(
        rows.iter().any(|row| row["args"].as_array().unwrap().iter().any(|value| value == "--resume")),
        "the changed mode relaunches by resuming the same provider session"
    );
    adapter.close_session(&handle).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::remove_dir_all(root).unwrap();
}

/// Claude Code reads one more stream-json user message with `priority: "next"`
/// into the running turn (Agent SDK reference, `SDKUserMessage.priority`), so a
/// steer reaches the turn at its next step without ending it.
#[tokio::test]
async fn steering_joins_the_running_turn_without_ending_it() {
    let (root, private, audit_path) = paths();
    let steer_audit = root.join("steer.jsonl");
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-hold-turn", &format!("--fake-steer-audit={}", steer_audit.display())]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-steer".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-steer".into(), text: "start".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let held = loop {
        let event = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
        if let AgentEvent::AssistantMessage { text } = event { break text; }
    };
    assert_eq!(held, "fake turn in progress");
    let outcome = adapter
        .steer(&handle, SteerRequest { turn_id: "turn-steer".into(), text: "add this".into() })
        .await
        .unwrap();
    assert_eq!(outcome, SteerOutcome::Accepted);
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::AssistantMessage { text } if text == "steered add this")), "the steer joins the held turn: {seen:?}");
    let rows = std::fs::read_to_string(&steer_audit).unwrap_or_default().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    assert_eq!(rows.len(), 2, "one prompt and one steer reached the provider");
    let steer = rows.last().unwrap();
    assert_eq!(steer["type"], "user");
    assert_eq!(steer["priority"], "next", "the message joins the running turn instead of starting the next one");
    assert_eq!(steer["parent_tool_use_id"], Value::Null);
    assert_eq!(steer["message"]["role"], "user");
    assert_eq!(steer["message"]["content"], "add this");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// 25 December 2026, R3-02: a steer counted as sent once it was written, so one that a
/// stopped turn never read still looked read. A CLI that repeats the messages it reads
/// settles it; one that does not is started and written to exactly as before.
#[tokio::test]
async fn a_message_the_stopped_turn_never_read_comes_back() {
    for repeats in [true, false] {
        let (root, private, audit_path) = paths();
        let steer_audit = root.join("steer.jsonl");
        let system_root = setup_test_acl(&root);
        let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
        let audit = format!("--fake-steer-audit={}", steer_audit.display());
        let mut args = vec!["--fake-hold-turn", "--fake-long-step", audit.as_str()];
        if repeats { args.push("--fake-repeats-messages"); }
        let rt = runtime(&audit_path, &args);
        let (tx, mut rx) = mpsc::channel(32);
        let handle = adapter
            .new_session(&rt, NewSessionRequest { session_id: "s-unread".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
            .await
            .unwrap();
        wait_session_start(&mut rx).await;
        adapter
            .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-unread".into(), text: "start".into(), exec_options: ExecOptions::default() })
            .await
            .unwrap();
        while !matches!(tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap(), AgentEvent::AssistantMessage { .. }) {}
        for text in ["read this", "later: and this"] {
            assert_eq!(adapter.steer(&handle, SteerRequest { turn_id: "turn-unread".into(), text: text.into() }).await.unwrap(), SteerOutcome::Accepted);
        }
        let written = || std::fs::read_to_string(&steer_audit).unwrap_or_default().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
        for _ in 0..100 { if written().len() == 3 { break; } tokio::time::sleep(Duration::from_millis(20)).await; }
        assert_eq!(written().iter().filter(|row| row["uuid"].is_string()).count(), if repeats { 3 } else { 0 });
        tokio::time::sleep(Duration::from_millis(100)).await;
        adapter.cancel(&handle).await.unwrap();
        let mut unread = Vec::new();
        loop {
            match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap() {
                AgentEvent::SteersUnread { turn_id, texts } => { assert_eq!(turn_id, "turn-unread"); unread = texts; }
                AgentEvent::TurnCancelled => break,
                AgentEvent::PromptAccepted | AgentEvent::AssistantMessage { .. } => panic!("a repeated message is no answer"),
                _ => {}
            }
        }
        assert_eq!(unread, if repeats { vec!["later: and this".to_owned()] } else { vec![] }, "repeats: {repeats}");
        let started = std::fs::read_to_string(&audit_path).unwrap();
        assert_eq!(started.contains("--replay-user-messages"), repeats, "the flag is passed only where the CLI has it");
        adapter.close_session(&handle).await.unwrap();
        let _ = std::fs::remove_dir_all(root);
    }
}

/// A message written after the turn ended would start a new turn Claude never
/// asked for, so it is reported stale and never written.
#[tokio::test]
async fn steering_a_turn_that_has_ended_is_stale_and_writes_nothing() {
    let (root, private, audit_path) = paths();
    let steer_audit = root.join("steer.jsonl");
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &[&format!("--fake-steer-audit={}", steer_audit.display())]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-steer-stale".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    assert_eq!(
        adapter.steer(&handle, SteerRequest { turn_id: "turn-never".into(), text: "before a turn".into() }).await.unwrap(),
        SteerOutcome::Stale,
        "nothing is running to steer"
    );
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-done".into(), text: "hello".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    assert_eq!(
        adapter.steer(&handle, SteerRequest { turn_id: "turn-done".into(), text: "too late".into() }).await.unwrap(),
        SteerOutcome::Stale,
        "the turn ended before this arrived"
    );
    let rows = std::fs::read_to_string(&steer_audit).unwrap_or_default().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    assert_eq!(rows.len(), 1, "only the prompt reached the provider");
    assert_eq!(rows[0]["message"]["content"], "hello");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// The daemon's turn id is checked against the running one, so a steer for a
/// turn that is no longer the live turn never reaches a newer one.
#[tokio::test]
async fn steering_a_turn_id_that_is_not_running_is_stale() {
    let (root, private, audit_path) = paths();
    let steer_audit = root.join("steer.jsonl");
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-hold-turn", &format!("--fake-steer-audit={}", steer_audit.display())]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-steer-wrong-turn".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-right".into(), text: "start".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), rx.recv()).await.unwrap().unwrap();
        if matches!(event, AgentEvent::AssistantMessage { .. }) { break; }
    }
    assert_eq!(
        adapter.steer(&handle, SteerRequest { turn_id: "turn-other".into(), text: "wrong turn".into() }).await.unwrap(),
        SteerOutcome::Stale
    );
    assert_eq!(
        adapter.steer(&handle, SteerRequest { turn_id: "turn-right".into(), text: "add this".into() }).await.unwrap(),
        SteerOutcome::Accepted,
        "the right turn is still steerable"
    );
    let seen = events_through_turn(&mut rx).await;
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::AssistantMessage { text } if text == "steered add this")));
    let rows = std::fs::read_to_string(&steer_audit).unwrap_or_default().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>();
    assert_eq!(rows.len(), 2, "the stale steer wrote nothing");
    assert_eq!(rows[1]["message"]["content"], "add this");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// A refusal is an error, never `Accepted`: no session to write to, or empty
/// text the provider would treat as a new (empty) turn.
#[tokio::test]
async fn steering_refuses_a_missing_session_and_empty_text() {
    let missing = SessionHandle { session_id: "not-open".into(), provider_session_id: "p".into(), capabilities: AgentCapabilities::default() };
    assert!(matches!(
        ClaudeAdapter::default().steer(&missing, SteerRequest { turn_id: "t".into(), text: "hi".into() }).await,
        Err(retinue_agent_core::AdapterError::Process(_))
    ));
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &[]);
    let (tx, mut rx) = mpsc::channel(16);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-steer-empty".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    assert!(matches!(
        adapter.steer(&handle, SteerRequest { turn_id: "t".into(), text: "   ".into() }).await,
        Err(retinue_agent_core::AdapterError::Unsupported(_))
    ));
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// T3 (10 December 2026): a Claude process that died while idle is replaced by
/// the next prompt, in the same shape Codex and the ACP adapters already use.
#[tokio::test]
async fn a_process_that_died_between_turns_is_restarted_for_the_next_prompt() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-exit-after-turn"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-dead-idle".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-1".into(), text: "first".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(matches!(seen.last(), Some(AgentEvent::TurnCompleted)), "the first turn completes");
    // The fake exits after its result: the process is gone while the conversation is idle.
    let mut gone = false;
    for _ in 0..100 {
        if adapter.diagnostic(&handle.session_id).await.is_some_and(|diagnostic| diagnostic.process_running == Some(false)) { gone = true; break; }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(gone, "the process exited while idle");
    // The next prompt restarts it (resuming the provider session) and completes,
    // instead of failing every later turn against a dead pipe.
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-2".into(), text: "second".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    let seen = events_through_turn(&mut rx).await;
    assert!(matches!(seen.last(), Some(AgentEvent::TurnCompleted)), "the prompt runs on a fresh process");
    // The fake exits after every turn, so "is it running this instant" is a
    // race the fixture loses by design. Two launches in the audit are the
    // proof the dead idle process was replaced (11 December 2026).
    assert_eq!(audit(&audit_path).len(), 2, "the next prompt started a fresh process");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// T3 fallback: when the provider no longer has the session a dead process was
/// resuming, the prompt continues on a fresh provider session instead of failing.
#[tokio::test]
async fn a_dead_process_whose_session_expired_continues_on_a_fresh_one() {
    let (root, private, audit_path) = paths();
    let system_root = setup_test_acl(&root);
    let adapter = ClaudeAdapter::with_test_acl_executable(private, system_root);
    let rt = runtime(&audit_path, &["--fake-exit-after-turn", "--fake-resume-reject"]);
    let (tx, mut rx) = mpsc::channel(32);
    let handle = adapter
        .new_session(&rt, NewSessionRequest { session_id: "s-dead-expired".into(), project_path: root.clone(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    wait_session_start(&mut rx).await;
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-1".into(), text: "first".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    assert!(matches!(events_through_turn(&mut rx).await.last(), Some(AgentEvent::TurnCompleted)));
    for _ in 0..100 {
        if adapter.diagnostic(&handle.session_id).await.is_some_and(|diagnostic| diagnostic.process_running == Some(false)) { break; }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    adapter
        .prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-2".into(), text: "second".into(), exec_options: ExecOptions::default() })
        .await
        .unwrap();
    assert!(matches!(events_through_turn(&mut rx).await.last(), Some(AgentEvent::TurnCompleted)), "the prompt runs on a fresh provider session");
    adapter.close_session(&handle).await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}
