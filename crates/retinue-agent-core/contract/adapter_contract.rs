//! What every agent adapter must do, whichever program it drives. Each adapter's `tests/contract.rs` includes this
//! file and says how its stand-in program answers, holds a turn open and is stopped; the cases are the same for all
//! of them, so a new adapter cannot forget one. What a program really sends is covered by the recorded transcripts
//! (`tests/live`, `tests/wire`), and one adapter's own behaviour stays in its own tests.
use retinue_agent_core::{AgentAdapter, AgentEvent, ExecOptions, NewSessionRequest, PromptRequest, RuntimeSpec, SessionHandle};
use std::{path::{Path, PathBuf}, sync::Arc, time::Duration};
use tokio::{sync::mpsc, time::{sleep, timeout, Instant}};

/// Long enough for a loaded test machine; nothing waits this long when it works.
const LIMIT: Duration = Duration::from_secs(20);
/// How long a finished conversation is watched for something that must not come.
const QUIET: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, PartialEq)]
pub enum Peer {
    /// Answers every message and ends the turn.
    Answers,
    /// Starts the turn and never ends it by itself.
    Holds,
}

pub struct Rig<A> {
    pub adapter: Arc<A>,
    pub runtime: fn(Peer, &Path) -> RuntimeSpec,
}

struct Conversation<A> {
    adapter: Arc<A>,
    handle: SessionHandle,
    events: mpsc::Receiver<AgentEvent>,
    root: PathBuf,
}

fn ends_a_turn(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::TurnCompleted | AgentEvent::TurnCancelled | AgentEvent::Error { .. })
}

impl<A: AgentAdapter + 'static> Rig<A> {
    async fn open(&self, peer: Peer) -> Conversation<A> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let name = format!("contract-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let root = std::env::temp_dir().join(format!("retinue-{name}"));
        std::fs::create_dir_all(&root).unwrap();
        let (tx, events) = mpsc::channel(256);
        let request = NewSessionRequest { session_id: name, project_path: root.clone(), exec_options: ExecOptions::default() };
        let handle = timeout(LIMIT, self.adapter.new_session(&(self.runtime)(peer, &root), request, tx)).await.expect("a session opens in time").unwrap();
        Conversation { adapter: self.adapter.clone(), handle, events, root }
    }
}

impl<A: AgentAdapter + 'static> Conversation<A> {
    /// Some adapters answer when the message is accepted and others when the turn ends, so it is sent beside the events.
    fn send(&self, turn: &str) -> tokio::task::JoinHandle<Result<(), retinue_agent_core::AdapterError>> {
        let (adapter, handle, turn) = (self.adapter.clone(), self.handle.clone(), turn.to_owned());
        tokio::spawn(async move { adapter.prompt(&handle, PromptRequest { attachments: Vec::new(), turn_id: turn, text: "hello".into(), exec_options: ExecOptions::default() }).await })
    }

    /// Every event up to and including the one that ends the turn.
    async fn through_the_end(&mut self) -> Vec<AgentEvent> {
        let mut seen = Vec::new();
        loop {
            let event = timeout(LIMIT, self.events.recv()).await.unwrap_or_else(|_| panic!("the turn never ended: {seen:?}")).unwrap_or_else(|| panic!("the events closed inside a turn: {seen:?}"));
            seen.push(event);
            if seen.last().is_some_and(ends_a_turn) { return seen; }
        }
    }

    /// Everything that still arrives in a short while.
    async fn afterwards(&mut self) -> Vec<AgentEvent> {
        let (mut seen, end) = (Vec::new(), Instant::now() + QUIET);
        while let Ok(Some(event)) = tokio::time::timeout_at(end, self.events.recv()).await { seen.push(event); }
        seen
    }

    async fn pid(&self) -> u32 {
        let end = Instant::now() + LIMIT;
        loop {
            if let Some(pid) = self.adapter.process_id(&self.handle.session_id).await { return pid; }
            assert!(Instant::now() < end, "a conversation with a turn has a process");
            sleep(Duration::from_millis(20)).await;
        }
    }

    async fn close(self) {
        timeout(LIMIT, self.adapter.close_session(&self.handle)).await.expect("closing finishes in time").unwrap();
        timeout(LIMIT, self.adapter.shutdown()).await.expect("shutting down finishes in time");
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn runs(pid: u32) -> bool {
    if cfg!(windows) {
        let listed = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        return String::from_utf8_lossy(&listed.stdout).contains(&pid.to_string());
    }
    // A zombie has ended: it only waits to be collected.
    let state = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    let state = String::from_utf8_lossy(&state.stdout).trim().to_owned();
    !state.is_empty() && !state.starts_with('Z')
}

fn kill(pid: u32) {
    let status = if cfg!(windows) { std::process::Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).status() } else { std::process::Command::new("kill").args(["-9", &pid.to_string()]).status() };
    assert!(status.unwrap().success());
}

/// Two messages, one after the other: each has an answer and exactly one end, and the session outlives the first.
pub async fn every_turn_answers_and_ends_once<A: AgentAdapter + 'static>(rig: Rig<A>) {
    let mut talk = rig.open(Peer::Answers).await;
    for turn in ["turn-1", "turn-2"] {
        let sent = talk.send(turn);
        let seen = talk.through_the_end().await;
        assert!(matches!(seen.last(), Some(AgentEvent::TurnCompleted)), "{turn} should complete: {seen:?}");
        assert!(seen.iter().any(|event| matches!(event, AgentEvent::AssistantDelta { .. } | AgentEvent::AssistantMessage { .. })), "{turn} has an answer: {seen:?}");
        timeout(LIMIT, sent).await.expect("the message settles").unwrap().unwrap();
        let after = talk.afterwards().await;
        assert!(!after.iter().any(ends_a_turn), "{turn} ended twice: {after:?}");
    }
    talk.close().await;
}

/// Stop ends the turn once, promptly, and is never reported as a finished answer or a fault.
pub async fn stop_ends_the_turn_as_stopped<A: AgentAdapter + 'static>(rig: Rig<A>) {
    let mut talk = rig.open(Peer::Holds).await;
    let sent = talk.send("turn-stopped");
    talk.pid().await;
    sleep(QUIET).await;
    timeout(LIMIT, talk.adapter.cancel(&talk.handle)).await.expect("Stop answers in time").unwrap();
    let seen = talk.through_the_end().await;
    assert!(matches!(seen.last(), Some(AgentEvent::TurnCancelled)), "a stopped turn is stopped: {seen:?}");
    assert!(timeout(LIMIT, sent).await.is_ok(), "the message settles after Stop");
    let after = talk.afterwards().await;
    assert!(!after.iter().any(ends_a_turn), "the stopped turn ended twice: {after:?}");
    talk.close().await;
}

/// The program dies in the middle of a turn: that is reported once, and the next message starts it again.
pub async fn a_crash_is_reported_once_and_recovered_from<A: AgentAdapter + 'static>(rig: Rig<A>) {
    let mut talk = rig.open(Peer::Holds).await;
    let sent = talk.send("turn-crashed");
    let pid = talk.pid().await;
    sleep(QUIET).await;
    kill(pid);
    let seen = talk.through_the_end().await;
    assert!(matches!(seen.last(), Some(AgentEvent::Error { .. })), "a crash is an error: {seen:?}");
    let _ = timeout(LIMIT, sent).await.expect("the message settles after a crash");
    let after = talk.afterwards().await;
    assert!(!after.iter().any(ends_a_turn), "the crash was reported twice: {after:?}");
    let _again = talk.send("turn-after");
    assert_ne!(talk.pid().await, pid, "a new process serves the next message");
    let after = talk.afterwards().await;
    assert!(!after.iter().any(|event| matches!(event, AgentEvent::Error { .. })), "the next message works: {after:?}");
    talk.close().await;
}

/// Closing a conversation while its turn runs neither waits for the turn nor leaves the program running.
pub async fn closing_mid_turn_leaves_nothing_running<A: AgentAdapter + 'static>(rig: Rig<A>) {
    let talk = rig.open(Peer::Holds).await;
    let sent = talk.send("turn-closed");
    let pid = talk.pid().await;
    assert!(runs(pid), "the check below would mean nothing");
    sleep(QUIET).await;
    let (adapter, id) = (talk.adapter.clone(), talk.handle.session_id.clone());
    talk.close().await;
    assert!(timeout(LIMIT, sent).await.is_ok(), "the message settles when its conversation closes");
    assert_eq!(adapter.process_id(&id).await, None);
    let end = Instant::now() + LIMIT;
    while runs(pid) { assert!(Instant::now() < end, "the program is still running"); sleep(Duration::from_millis(50)).await; }
}

/// The four cases as tests of the including file; `$rig` builds a fresh adapter for each.
#[macro_export]
macro_rules! adapter_contract {
    ($rig:expr) => {
        #[tokio::test]
        async fn every_turn_answers_and_ends_once() { contract::every_turn_answers_and_ends_once($rig).await }
        #[tokio::test]
        async fn stop_ends_the_turn_as_stopped() { contract::stop_ends_the_turn_as_stopped($rig).await }
        #[tokio::test]
        async fn a_crash_is_reported_once_and_recovered_from() { contract::a_crash_is_reported_once_and_recovered_from($rig).await }
        #[tokio::test]
        async fn closing_mid_turn_leaves_nothing_running() { contract::closing_mid_turn_leaves_nothing_running($rig).await }
    };
}
