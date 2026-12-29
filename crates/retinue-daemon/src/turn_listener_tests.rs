//! 24 December 2026: one listener per provider handle. A handle that was replaced
//! (a crash, an unconfirmed stop, a model change) can leave its listener behind,
//! and that listener must never touch the turn or the handle that came after it.

use super::*;
use crate::phase2a_tests::state;
use retinue_agent_core::{AgentCapabilities, NewSessionRequest, PromptRequest, ResumeSessionRequest, SessionHandle};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Longer than any test here: the window of a listener that must not time out.
const LONG: Duration = Duration::from_secs(30);

#[derive(Default)]
struct CountingAdapter { closes: AtomicUsize, resumes: AtomicUsize }

#[async_trait::async_trait]
impl AgentAdapter for CountingAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, _: NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn resume_session(&self, _: &RuntimeSpec, request: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        self.resumes.fetch_add(1, Ordering::SeqCst);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: request.provider_session_id, capabilities: AgentCapabilities::default() })
    }
    async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { self.closes.fetch_add(1, Ordering::SeqCst); Ok(()) }
}

/// Opens a handle for `sid` with its own listener, as every opening path does.
async fn open(st: &AppState, sid: &str, start: Duration) -> (Arc<CountingAdapter>, tokio::sync::mpsc::Sender<AgentEvent>, tokio::task::JoinHandle<()>) {
    open_with(st, sid, start, LONG).await
}

async fn open_with(st: &AppState, sid: &str, start: Duration, silence: Duration) -> (Arc<CountingAdapter>, tokio::sync::mpsc::Sender<AgentEvent>, tokio::task::JoinHandle<()>) {
    let runtime = RuntimeSpec { runtime_id: "rt-test".into(), provider: "codex".into(), executable: PathBuf::from("fake"), args: vec![], cwd: None };
    open_runtime(st, sid, runtime, start, silence).await
}

async fn open_runtime(st: &AppState, sid: &str, runtime: RuntimeSpec, start: Duration, silence: Duration) -> (Arc<CountingAdapter>, tokio::sync::mpsc::Sender<AgentEvent>, tokio::task::JoinHandle<()>) {
    let adapter = Arc::new(CountingAdapter::default());
    let handle = SessionHandle { session_id: sid.into(), provider_session_id: format!("native-{}", Uuid::new_v4()), capabilities: AgentCapabilities::default() };
    let provider = runtime.provider.clone();
    st.sessions.lock().await.insert(sid.into(), ActiveSession { handle, runtime, adapter: adapter.clone(), launch_approval_mode: ApprovalMode::Ask });
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    let listener = tokio::spawn(forward_events_with_timeouts(st.clone(), sid.into(), provider, "rt-test".into(), rx, start, silence));
    // The listener has read which handle is its own before anything else happens.
    tokio::time::sleep(Duration::from_millis(20)).await;
    (adapter, tx, listener)
}

async fn admit(st: &AppState, sid: &str, turn: &str) {
    st.db.create_turn(turn, sid).unwrap();
    st.db.update_session_state(sid, "working").unwrap();
    let mut turns = st.active_turns.lock().await;
    admit_turn(st, &mut turns, sid, turn);
}

fn turn_state(st: &AppState, sid: &str, turn: &str) -> String {
    let detail = st.db.session_detail(sid).unwrap();
    detail["turns"].as_array().unwrap().iter().find(|row| row["id"] == turn).map(|row| row["state"].as_str().unwrap_or("").to_owned()).unwrap_or_default()
}

async fn until(events: &mut tokio::sync::broadcast::Receiver<EventEnvelope>, kind: &str, sid: &str) -> EventEnvelope {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = events.recv().await.expect("the event bus is open");
            if event.event_type == kind && event.payload["sessionId"] == sid { return event; }
        }
    }).await.unwrap_or_else(|_| panic!("no {kind} for {sid}"))
}

#[tokio::test]
async fn an_old_listener_never_fails_a_turn_the_new_handle_finished() {
    let (st, _) = state();
    let mut events = st.events.subscribe();
    let sid = "listener-finished";
    st.db.create_session(sid, "rt-test", "codex", ".", "Listener").unwrap();
    st.db.update_session_state(sid, "idle").unwrap();
    // The first handle's adapter never closes its channel, as the relays did.
    let (_old, _old_tx, old_listener) = open(&st, sid, Duration::from_millis(200)).await;
    st.sessions.lock().await.remove(sid);
    let (new, new_tx, _new_listener) = open(&st, sid, LONG).await;
    admit(&st, sid, "turn-1").await;
    new_tx.send(AgentEvent::AssistantDelta { text: "Done.".into() }).await.unwrap();
    new_tx.send(AgentEvent::TurnCompleted).await.unwrap();
    until(&mut events, "turn.completed", sid).await;
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(turn_state(&st, sid, "turn-1"), "completed", "the old start window ran out after the turn ended");
    assert_eq!(st.db.turn_failure_class("turn-1").unwrap(), None);
    assert_eq!(st.db.session_state(sid).unwrap().as_deref(), Some("completed"));
    assert!(st.sessions.lock().await.contains_key(sid), "the new handle is still open");
    assert_eq!(new.closes.load(Ordering::SeqCst), 0, "nobody closed the new process");
    // The conversation goes on: the next turn runs on the same handle.
    admit(&st, sid, "turn-2").await;
    new_tx.send(AgentEvent::TurnCompleted).await.unwrap();
    until(&mut events, "turn.completed", sid).await;
    assert_eq!(turn_state(&st, sid, "turn-2"), "completed");
    assert!(old_listener.is_finished(), "the old listener has left");
}

#[tokio::test]
async fn an_old_listener_leaves_the_new_handles_running_turn_alone() {
    // What the old channel can still do: run out of time, deliver a late end, or close.
    for old_channel in ["silent", "late end", "closed"] {
        let (st, _) = state();
        let sid = "listener-running";
        st.db.create_session(sid, "rt-test", "codex", ".", "Listener").unwrap();
        st.db.update_session_state(sid, "idle").unwrap();
        let (_old, old_tx, old_listener) = open(&st, sid, Duration::from_millis(200)).await;
        st.sessions.lock().await.remove(sid);
        let (new, _new_tx, _new_listener) = open(&st, sid, LONG).await;
        admit(&st, sid, "turn-1").await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _held = match old_channel {
            "late end" => { old_tx.send(AgentEvent::TurnCancelled).await.unwrap(); Some(old_tx) }
            "closed" => { drop(old_tx); None }
            _ => Some(old_tx),
        };
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(turn_state(&st, sid, "turn-1"), "working", "{old_channel}");
        assert_eq!(st.active_turns.lock().await.get(sid).map(String::as_str), Some("turn-1"), "{old_channel}");
        assert_eq!(st.db.session_state(sid).unwrap().as_deref(), Some("working"), "{old_channel}");
        assert!(st.sessions.lock().await.contains_key(sid), "{old_channel}: the new handle is still open");
        assert_eq!(new.closes.load(Ordering::SeqCst), 0, "{old_channel}");
        assert!(old_listener.is_finished(), "{old_channel}: the old listener has left");
    }
}

/// While a new handle is being opened there is none at all. The turn is the prompt
/// path's then, so an old channel that closes in that gap must not fail it.
#[tokio::test]
async fn a_channel_that_closes_while_the_process_is_replaced_does_not_fail_the_turn() {
    let (st, _) = state();
    let sid = "listener-relaunch";
    st.db.create_session(sid, "rt-test", "claude", ".", "Listener").unwrap();
    st.db.update_session_state(sid, "idle").unwrap();
    let (_old, old_tx, old_listener) = open(&st, sid, LONG).await;
    admit(&st, sid, "turn-1").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    st.sessions.lock().await.remove(sid);
    drop(old_tx);
    tokio::time::timeout(Duration::from_secs(5), old_listener).await.expect("the old listener leaves").unwrap();
    assert_eq!(turn_state(&st, sid, "turn-1"), "working");
    assert_eq!(st.active_turns.lock().await.get(sid).map(String::as_str), Some("turn-1"));
}

/// A listener whose own turn was ended by somebody else still serves its handle.
#[tokio::test]
async fn a_turn_that_ended_elsewhere_is_not_failed_and_the_handle_stays_heard() {
    let (st, _) = state();
    let mut events = st.events.subscribe();
    let sid = "listener-stays";
    st.db.create_session(sid, "rt-test", "codex", ".", "Listener").unwrap();
    st.db.update_session_state(sid, "idle").unwrap();
    let (adapter, tx, listener) = open(&st, sid, Duration::from_millis(200)).await;
    admit(&st, sid, "turn-1").await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    finish_turn_cancelled(&st, sid, "turn-1").await;
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert_eq!(turn_state(&st, sid, "turn-1"), "cancelled", "a stopped turn is not failed later");
    assert_eq!(adapter.closes.load(Ordering::SeqCst), 0);
    assert!(!listener.is_finished());
    admit(&st, sid, "turn-2").await;
    tx.send(AgentEvent::TurnCompleted).await.unwrap();
    until(&mut events, "turn.completed", sid).await;
    assert_eq!(turn_state(&st, sid, "turn-2"), "completed");
}

/// A turn that ends late releases only itself.
#[tokio::test]
async fn a_late_end_of_one_turn_leaves_the_next_one_running() {
    for end in ["failed", "cancelled"] {
        let (st, _) = state();
        let sid = "listener-late";
        st.db.create_session(sid, "rt-test", "codex", ".", "Listener").unwrap();
        let (adapter, _tx, _listener) = open(&st, sid, LONG).await;
        st.db.create_turn("turn-1", sid).unwrap();
        // A crashed turn also drops the process, but only its own.
        st.db.merge_turn_data("turn-1", &json!({"watchdogCrashed": true})).unwrap();
        admit(&st, sid, "turn-2").await;
        if end == "failed" { finish_turn_failed(&st, sid, "turn-1", "provider_error", "The turn could not be completed.", None, "error").await; }
        else { finish_turn_cancelled(&st, sid, "turn-1").await; }
        assert_eq!(st.active_turns.lock().await.get(sid).map(String::as_str), Some("turn-2"), "{end}");
        assert_eq!(st.db.session_state(sid).unwrap().as_deref(), Some("working"), "{end}: the conversation is still working");
        assert_eq!(turn_state(&st, sid, "turn-2"), "working", "{end}");
        assert!(st.sessions.lock().await.contains_key(sid), "{end}");
        assert_eq!(adapter.closes.load(Ordering::SeqCst), 0, "{end}");
    }
}

/// Work the provider reports without words (Claude thinking, or its CLI trying an
/// overloaded provider again) keeps a turn past its short start limit, but it is
/// not a licence to hang: silence after it still ends the turn.
#[tokio::test]
async fn silent_work_carries_a_turn_past_its_start_limit_and_silence_after_it_still_ends_it() {
    let (st, _) = state();
    let mut events = st.events.subscribe();
    let sid = "listener-thinking";
    st.db.create_session(sid, "rt-test", "claude", ".", "Listener").unwrap();
    let silence = Duration::from_millis(1500);
    let (_adapter, tx, _listener) = open_with(&st, sid, Duration::from_millis(150), silence).await;
    admit(&st, sid, "turn-1").await;
    tx.send(AgentEvent::PromptAccepted).await.unwrap();
    let last_sign = std::time::Instant::now();
    tx.send(AgentEvent::Working).await.unwrap();
    tokio::time::sleep(Duration::from_millis(450)).await;
    assert_eq!(turn_state(&st, sid, "turn-1"), "working", "the start limit is over and the turn is at work");
    let error = until(&mut events, "turn.error", sid).await;
    assert!(last_sign.elapsed() >= silence, "ended after {:?}", last_sign.elapsed());
    assert_eq!(error.payload["failureClass"], "timeout");
}

/// 25 December 2026 (R1-10): the retry reads a crash from its words, so a new sentence in
/// an adapter could switch it off without any error. Every adapter builds the sentence with
/// `crash_message`, and this proves the retry still follows it.
#[tokio::test]
async fn a_crash_of_any_agent_is_tried_again() {
    use retinue_agent_core::recovery::crash_message;
    for (provider, message) in [
        ("claude", format!("{}: Illegal instruction", crash_message("Claude Code", Some("exit code 3")))),
        ("codex", crash_message("Codex", Some("stopped by signal 9"))),
        ("grok", crash_message("Grok Build", None)),
    ] {
        let (st, _) = state();
        st.db.set_setting("experimental.autoRetry", &json!(true)).unwrap();
        let mut events = st.events.subscribe();
        let sid = "listener-crash";
        st.db.create_session(sid, "rt-test", provider, ".", "Listener").unwrap();
        let (adapter, tx, _listener) = open(&st, sid, LONG).await;
        admit(&st, sid, "turn-1").await;
        tx.send(AgentEvent::PromptAccepted).await.unwrap();
        tx.send(AgentEvent::Error { message: message.clone() }).await.unwrap();
        let error = until(&mut events, "turn.error", sid).await;
        assert_eq!(error.payload["detail"], message, "the owner reads who crashed and how");
        assert_eq!(error.payload["recoveryHandled"], true, "{message}");
        assert_eq!(st.db.turn_data("turn-1").unwrap()["retryDecision"]["decision"], "retry", "{message}");
        assert!(st.db.queue_pending_retry(sid).unwrap().is_some(), "{message}");
        assert_eq!(adapter.closes.load(Ordering::SeqCst), 1, "{message}: the dead process is not kept for the next turn");
    }
}

/// A Claude Code that answers `claude auth status` and nothing else. A real one that is
/// signed out answers and exits with an error.
fn claude_that_says(answer: &str, exit: u8) -> (RuntimeSpec, PathBuf) {
    let dir = std::env::temp_dir().join(format!("retinue-claude-status-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (name, body) = if cfg!(windows) { ("claude.cmd", format!("@echo off\r\necho x>>\"%~dp0asked\"\r\necho {answer}\r\nexit /b {exit}\r\n")) }
        else { ("claude.sh", format!("echo x >> \"$(dirname \"$0\")/asked\"\nprintf '%s\\n' '{answer}'\nexit {exit}\n")) };
    let script = dir.join(name);
    std::fs::write(&script, body).unwrap();
    let script = script.to_string_lossy().into_owned();
    let (executable, args) = if cfg!(windows) { ("cmd", vec!["/C".to_owned(), script]) } else { ("sh", vec![script]) };
    (RuntimeSpec { runtime_id: "rt-test".into(), provider: "claude".into(), executable: executable.into(), args, cwd: None }, dir)
}

/// 25 December 2026 (R1-03): a Claude sign-in that expired ended every turn at its start
/// with a sentence nobody recognised. Several employees starting together can meet the same
/// sentence while one of them renews the sign-in, so Claude Code is asked first.
#[tokio::test]
async fn a_claude_sign_in_that_cannot_be_verified_is_asked_about_once() {
    const UNVERIFIED: &str = "Claude Code couldn't verify your sign-in with Anthropic yet (its sign-in token was still being refreshed, often by another Claude Code process), so it couldn't load your organization's settings.";
    const EXPIRED: &str = "Your Claude session has expired. Sign in again to continue (claude auth login).";
    for (sentence, answer, exit, signed_out) in [
        (UNVERIFIED, r#"{"loggedIn": false, "authMethod": "none"}"#, 1, true),
        (EXPIRED, r#"{"loggedIn": false, "authMethod": "none"}"#, 1, true),
        (UNVERIFIED, r#"{"loggedIn": true, "authMethod": "claude.ai"}"#, 0, false),
        // No clear answer is never read as signed out.
        (UNVERIFIED, "something else", 1, false),
    ] {
        let (st, _) = state();
        st.db.set_setting("experimental.autoRetry", &json!(true)).unwrap();
        let mut events = st.events.subscribe();
        let sid = "listener-sign-in";
        st.db.create_session(sid, "rt-test", "claude", ".", "Listener").unwrap();
        let (runtime, dir) = claude_that_says(answer, exit);
        let (_adapter, tx, _listener) = open_runtime(&st, sid, runtime, LONG, LONG).await;
        admit(&st, sid, "turn-1").await;
        tx.send(AgentEvent::PromptAccepted).await.unwrap();
        tx.send(AgentEvent::Error { message: sentence.into() }).await.unwrap();
        let error = until(&mut events, "turn.error", sid).await;
        let detail = error.payload["detail"].as_str().unwrap();
        assert!(detail.contains(&sentence[..40]), "{detail}");
        assert_eq!(std::fs::read_to_string(dir.join("asked")).unwrap().lines().count(), 1, "asked once");
        assert_eq!(error.payload["failureClass"], if signed_out { "unauthenticated" } else { "provider_error" }, "{sentence} / {answer}");
        assert_eq!(detail.contains("/login"), signed_out, "{detail}");
        assert_eq!(st.db.queue_pending_retry(sid).unwrap().is_some(), !signed_out, "a sign-in that is only being renewed is tried again: {answer}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
