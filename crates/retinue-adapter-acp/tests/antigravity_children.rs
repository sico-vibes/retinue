//! Antigravity's own sub-agents (3 December 2026): a prompt that returns while a
//! child still works stays open until the child reports and the parent's
//! follow-up reply ends, the child's steps arrive as rows under the launch row,
//! and records that prove nothing end the turn as it always did.
use retinue_adapter_acp::AcpAdapter;
use retinue_agent_core::{AgentAdapter, AgentEvent, ExecOptions, NewSessionRequest, PromptRequest, RuntimeSpec};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join("fake-acp-agent.mjs")
}

fn temp_dir(label: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = std::env::temp_dir().join(format!("retinue-agy-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `native-session-1` is the id the fixture's `session/new` answers, and the
/// folder the records must live under.
fn runtime(profile: &std::path::Path, report_delay_ms: u64) -> RuntimeSpec {
    RuntimeSpec {
        runtime_id: "fixture".into(),
        provider: "antigravity".into(),
        executable: PathBuf::from("node"),
        args: vec![
            fixture().to_string_lossy().into_owned(),
            "antigravity-children".into(),
            profile.to_string_lossy().into_owned(),
            report_delay_ms.to_string(),
        ],
        cwd: None,
    }
}

async fn open(adapter: &AcpAdapter, profile: &std::path::Path, report_delay_ms: u64) -> (retinue_agent_core::SessionHandle, mpsc::Receiver<AgentEvent>) {
    let (tx, rx) = mpsc::channel(64);
    let handle = adapter
        .new_session(&runtime(profile, report_delay_ms), NewSessionRequest { session_id: "agy".into(), project_path: std::env::temp_dir(), exec_options: ExecOptions::default() }, tx)
        .await
        .unwrap();
    (handle, rx)
}

fn prompt(adapter: Arc<AcpAdapter>, handle: retinue_agent_core::SessionHandle) -> tokio::task::JoinHandle<Result<(), retinue_agent_core::AdapterError>> {
    tokio::spawn(async move {
        adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: "turn-agy".into(), text: "audit the tests".into(), exec_options: ExecOptions::default() }).await
    })
}

#[tokio::test]
async fn a_turn_is_held_until_the_child_reports_and_its_steps_are_rows() {
    let profile = temp_dir("held");
    // The adapter reads the profile the fixture writes; a 100 ms poll keeps the
    // test quick while the 10 s cap keeps a failure from hanging.
    let adapter = Arc::new(AcpAdapter::with_antigravity_records(profile.clone(), Duration::from_secs(10), Duration::from_millis(100)));
    let (handle, mut events) = open(&adapter, &profile, 500).await;
    let started = Instant::now();
    let running = prompt(Arc::clone(&adapter), handle.clone());
    let mut seen = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(15), events.recv()).await.expect("the turn ends").expect("the stream stays open");
        let done = matches!(event, AgentEvent::TurnCompleted);
        seen.push(event);
        if done {
            break;
        }
    }
    let elapsed = started.elapsed();
    running.await.unwrap().expect("a held turn is not a failure");
    assert!(elapsed >= Duration::from_millis(450), "the turn waited for the child, not for the prompt: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(10), "the child settled the turn: {elapsed:?}");

    let launch = seen.iter().find_map(|event| match event {
        AgentEvent::ToolStarted { tool_call_id, title, raw, .. } if tool_call_id == "call-launch" => Some((title, raw)),
        _ => None,
    })
    .expect("the launch row");
    assert_eq!(launch.0, "researcher: Audit the tests");
    assert_eq!(launch.1["subagent"]["type"], "researcher");

    let child = seen
        .iter()
        .find_map(|event| match event {
            AgentEvent::ToolStarted { tool_call_id, kind, title, parent_tool_call_id, .. } if tool_call_id.starts_with("child:child-0001:") => Some((tool_call_id, kind, title, parent_tool_call_id)),
            _ => None,
        })
        .expect("the child's own step");
    assert_eq!((child.1.as_str(), child.2.as_str()), ("execute", "Ran npm test"));
    assert_eq!(child.3.as_deref(), Some("call-launch"), "the row nests under the launch");
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::SubagentText { parent_tool_call_id, text } if parent_tool_call_id == "call-launch" && text == "Checking the tests")));
    assert!(seen.iter().any(|event| matches!(event, AgentEvent::ToolCompleted { parent_tool_call_id: Some(parent), .. } if parent == "call-launch")));
    // The wake with no prompt open answers into the same turn.
    let reply = seen.iter().position(|event| matches!(event, AgentEvent::AssistantDelta { text } if text.contains("Every test passes.")));
    assert!(reply.is_some(), "the follow-up reply is part of the held turn");
    let _ = adapter.close_session(&handle).await;
    let _ = std::fs::remove_dir_all(profile);
}

#[tokio::test]
async fn records_that_prove_nothing_let_the_turn_finish_at_once() {
    let written = temp_dir("written");
    let read = temp_dir("empty");
    let adapter = Arc::new(AcpAdapter::with_antigravity_records(read.clone(), Duration::from_secs(10), Duration::from_millis(100)));
    // The fixture writes its records into `written`; the adapter looks in
    // `read`, which holds nothing, so no child is proven and the turn ends.
    let (handle, mut events) = open(&adapter, &written, 5_000).await;
    let started = Instant::now();
    let running = prompt(Arc::clone(&adapter), handle.clone());
    while let Some(event) = tokio::time::timeout(Duration::from_secs(10), events.recv()).await.expect("the turn ends") {
        if matches!(event, AgentEvent::TurnCompleted) {
            break;
        }
    }
    running.await.unwrap().expect("no records is not a failure");
    assert!(started.elapsed() < Duration::from_secs(3), "no proven child means no hold: {:?}", started.elapsed());
    let _ = adapter.close_session(&handle).await;
    let _ = std::fs::remove_dir_all(written);
    let _ = std::fs::remove_dir_all(read);
}
