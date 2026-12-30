use async_trait::async_trait;
use base64::Engine;
use retinue_agent_core::*;
use retinue_process::{prepare_command, ErrorOutput, ProcessTree, StdinWriter};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex as StdMutex, Weak,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::{oneshot, Mutex},
};

mod antigravity_children;
mod catalog;
mod exec;
mod sha256;

/// How much of a stdout line that is not JSON is kept for the timeout
/// diagnostic (10 December 2026, reliability T4).
const UNPARSED_LINE_LIMIT: usize = 240;

#[doc(hidden)]
pub use sha256::sha256_hex;

async fn image_prompt_content(req: &PromptRequest) -> Result<Vec<Value>, AdapterError> {
    let mut content = vec![json!({"type":"text","text":req.text})];
    for image in &req.attachments {
        let bytes = tokio::fs::read(&image.path).await.map_err(|_| AdapterError::Process("An attached image is no longer readable.".into()))?;
        if bytes.is_empty() || bytes.len() > 20 * 1024 * 1024 { return Err(AdapterError::Unsupported("An image must be smaller than 20 MB.".into())); }
        content.push(json!({"type":"image","mimeType":image.media_type,"data":base64::engine::general_purpose::STANDARD.encode(bytes)}));
    }
    Ok(content)
}

struct Conn {
    process: Arc<SharedProcess>,
    process_key: String,
    detached: AtomicBool,
    runtime: RuntimeSpec,
    cwd: std::path::PathBuf,
    base_options: ExecOptions,
    incoming: Mutex<HashMap<String, Value>>,
    permission_options: Mutex<HashMap<String, Vec<Value>>>,
    session_id: Mutex<Option<String>>,
    can_resume: AtomicBool,
    turn_completed: AtomicBool,
    active_turn_id: Mutex<Option<String>>,
    cancelled_turn: AtomicBool,
    turn_lifecycle: Mutex<()>,
    prompt_ack_pending: AtomicBool,
    question_calls: Mutex<std::collections::HashSet<String>>,
    /// Antigravity's checklist calls (`Run update_steps`), by id, so a later
    /// update that names the call by id alone is still read (issue #15).
    plan_calls: Mutex<std::collections::HashSet<String>>,
    image_calls: Mutex<ImageCalls>,
    local_session_id: String,
    events: SessionEventSink,
    spawned_instructions: Option<String>,
    /// True only for a session this connection created (`session/new`): its
    /// first message may carry the instructions. A resumed session already has
    /// them in its history.
    fresh_session: AtomicBool,
    /// Instructions waiting to go at the top of the next prompt.
    instructions_preamble: Mutex<Option<String>>,
    spawned_env: BTreeMap<String, String>,
    config_options: Mutex<Vec<Value>>,
    default_mode: Mutex<Option<String>>,
    applied: Mutex<exec::Echoes>,
    usage: Mutex<exec::UsageSnap>,
    usage_seq: AtomicU64,
    /// Antigravity's own sub-agent launches in this conversation, newest last. It
    /// outlives a turn: a child started in an earlier turn may be the one working.
    antigravity: Mutex<antigravity_children::Launches>,
    /// Child transcript steps already turned into events, so a poll adds only
    /// what is new.
    antigravity_emitted: StdMutex<std::collections::BTreeSet<String>>,
    /// The profile folder the sub-agent records are read from; absent when the
    /// provider is not Antigravity or the folder could not be found.
    antigravity_profile: Option<PathBuf>,
    /// Set by `cancel`, so a turn held open for a child ends promptly instead of
    /// waiting for the 30-minute cap.
    stop_requested: AtomicBool,
    /// Set by `mark_stale`: this conversation's connection must not be reused.
    /// A new prompt re-establishes the provider session on a fresh process.
    stale: AtomicBool,
    /// True once `session/load` succeeded, so the user messages replayed for
    /// that load are the provider's own record rather than a fresh session.
    history_loaded: AtomicBool,
    /// True while `session/load` is answering. The agent replays the whole
    /// conversation as `session/update` notifications then: its old replies,
    /// tool calls and plans are history, never the next turn's output, so the
    /// reader keeps only the replayed user messages and drops the rest.
    loading_history: AtomicBool,
    /// The user messages replayed by the last `session/load`, oldest first,
    /// each capped. Read-only evidence for an unacknowledged delivery.
    loaded_user_messages: StdMutex<Vec<String>>,
    /// An error the agent reported for the running turn before its
    /// `session/prompt` answered (`state_update` idle with `stopReason:"error"`).
    /// The message is kept so the turn fails with it instead of completing empty.
    turn_error: Mutex<Option<String>>,
}

struct SharedProcess {
    stdin: Mutex<StdinWriter>,
    child: Mutex<Child>,
    process_tree: ProcessTree,
    /// The provider this process runs. Antigravity's PyInstaller launcher must
    /// have its tree stopped *before* ACP closes its pipes: once the launcher
    /// exits, taskkill cannot reach the children still holding its DLLs
    /// (T3 Code's `AntigravityInstallation.ts`, 11 December 2026).
    provider: String,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, AdapterError>>>>,
    next: AtomicU64,
    routes: Mutex<HashMap<String, Weak<Conn>>>,
    active_turns: Mutex<std::collections::HashSet<String>>,
    active_sessions: AtomicUsize,
    initialized: AtomicBool,
    load_session: AtomicBool,
    image_prompts: AtomicBool,
    /// OpenCode's interim `_session/steering` extension, advertised as
    /// `_meta.steering.supported` in `initialize`. A property of the CLI
    /// version, so it lives on the shared process, not the session.
    steering: AtomicBool,
    setup: Mutex<()>,
    alive: AtomicBool,
    shutdown_started: AtomicBool,
    intentional_shutdown: AtomicBool,
    /// 10 December 2026 (reliability T4): stdout lines that were not JSON, and
    /// the last of them, bounded. Only `diagnostic()` reads these.
    unparsed_lines: AtomicU32,
    unparsed_tail: Mutex<String>,
    /// Set when a wedged process is replaced: it keeps serving sessions already
    /// open on it, but no new connection may reuse it.
    retired: AtomicBool,
}

#[derive(Clone)]
struct SessionEventSink(Arc<QueueSender>);

/// What every copy of a sink shares. The relay itself holds only the queue, so when
/// the last copy goes the relay is told, passes on what is still queued and ends.
/// It used to wait for ever, and the listener of every conversation that was closed
/// or replaced waited with it (24 December 2026).
struct QueueSender(Arc<SessionForwardQueue>);

impl std::ops::Deref for QueueSender {
    type Target = SessionForwardQueue;
    fn deref(&self) -> &Self::Target { &self.0 }
}

impl Drop for QueueSender {
    fn drop(&mut self) {
        self.0.ended.store(true, Ordering::Release);
        self.0.notify.notify_one();
    }
}

struct SessionForwardQueue {
    events: StdMutex<VecDeque<QueuedEvent>>,
    notify: tokio::sync::Notify,
    /// The receiving side is gone.
    closed: AtomicBool,
    /// The sending side is gone.
    ended: AtomicBool,
}

struct QueuedEvent {
    event: AgentEvent,
    delivered: Option<oneshot::Sender<()>>,
}

impl SessionEventSink {
    fn new(target: EventSender) -> Self {
        let queue = Arc::new(SessionForwardQueue {
            events: StdMutex::new(VecDeque::new()),
            notify: tokio::sync::Notify::new(),
            closed: AtomicBool::new(false),
            ended: AtomicBool::new(false),
        });
        let reader = Arc::clone(&queue);
        tokio::spawn(async move {
            loop {
                let notified = reader.notify.notified();
                // Read before the queue: whoever ended it had already queued its last event.
                let ended = reader.ended.load(Ordering::Acquire);
                let item = reader.events.lock().unwrap().pop_front();
                let Some(item) = item else { if ended { break; } notified.await; continue; };
                if target.send(item.event).await.is_err() {
                    let mut queue = reader.events.lock().unwrap();
                    reader.closed.store(true, Ordering::Release);
                    queue.clear();
                    break;
                }
                if let Some(ack) = item.delivered { let _ = ack.send(()); }
            }
        });
        Self(Arc::new(QueueSender(queue)))
    }

    async fn send(&self, event: AgentEvent) -> Result<(), ()> {
        let (ack, delivered) = oneshot::channel();
        {
            let mut queue = self.0.events.lock().unwrap();
            if self.0.closed.load(Ordering::Acquire) { return Err(()); }
            queue.push_back(QueuedEvent { event, delivered: Some(ack) });
        }
        self.0.notify.notify_one();
        delivered.await.map_err(|_| ())
    }

    fn enqueue(&self, mut event: AgentEvent) -> Result<(), ()> {
        let mut queue = self.0.events.lock().unwrap();
        if self.0.closed.load(Ordering::Acquire) { return Err(()); }
        // Coalesce only stream updates; every other event is retained in order, even above the cap.
        if queue.len() >= SESSION_FORWARD_QUEUE_COALESCE_CAP && is_stream_event(&event) {
            for pending in queue.iter_mut().rev() {
                if pending.delivered.is_some() || !is_stream_event(&pending.event) { break; }
                match merge_stream_event(&mut pending.event, event) {
                    Ok(()) => {
                        drop(queue);
                        self.0.notify.notify_one();
                        return Ok(());
                    }
                    Err(unmatched) => event = unmatched,
                }
            }
        }
        queue.push_back(QueuedEvent { event, delivered: None });
        drop(queue);
        self.0.notify.notify_one();
        Ok(())
    }
}

const SHARED_PROCESS_IDLE_SHUTDOWN: Duration = Duration::from_secs(30);

/// A request that is not a start-up step: a short, ordinary answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// A start-up step may wait much longer. On a loaded machine `opencode` took
/// 23 s to answer a first prompt, and Retinue failed every new conversation at
/// 20 s (12 December 2026). T3 Code gives Claude's boot five minutes and
/// Codex's initialize thirty seconds; two minutes covers a slow cold start
/// without holding a stuck process forever.
const STARTUP_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// Test only: when above zero, every request except `session/prompt` times out after this many
/// milliseconds instead of its normal limit. A prompt has no timer, so the tests set it small to show that.
#[doc(hidden)]
pub static TEST_REQUEST_TIMEOUT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const SESSION_FORWARD_QUEUE_COALESCE_CAP: usize = 128;
/// How much of the replayed user history is kept: enough for a delivery check,
/// far below what a provider can send.
const USER_HISTORY_MESSAGES_LIMIT: usize = 500;
const USER_HISTORY_TEXT_LIMIT: usize = 20_000;

/// The text of a `user_message_chunk` update. Providers send `content` either
/// as one text block or as an array of blocks; anything else contributes
/// nothing rather than being guessed at.
fn user_message_text(update: &Value) -> Option<String> {
    if let Some(text) = update["content"]["text"].as_str() {
        if !text.is_empty() { return Some(text.to_owned()); }
    }
    let parts = update["content"].as_array()?;
    let text = parts.iter().filter_map(|part| part["text"].as_str()).collect::<String>();
    (!text.is_empty()).then_some(text)
}

/// The provider's own record answers a delivery question only when it carried
/// at least one user message: an empty replay means "no history", never
/// "absent". `None` keeps the caller's existing card.
fn history_verdict(messages: &[String], text: &str) -> Option<bool> {
    retinue_agent_core::delivery_verdict(messages.iter().map(String::as_str), text)
}

fn is_stream_event(event: &AgentEvent) -> bool {
    matches!(event, AgentEvent::AssistantDelta { .. } | AgentEvent::ThinkingDelta { .. } | AgentEvent::ToolUpdated { .. })
}

// The Err variant carries the whole AgentEvent; boxing would change the adapter's public event shape.
#[allow(clippy::result_large_err)]
fn merge_stream_event(previous: &mut AgentEvent, incoming: AgentEvent) -> Result<(), AgentEvent> {
    match (previous, incoming) {
        (AgentEvent::AssistantDelta { text: left }, AgentEvent::AssistantDelta { text: right })
        | (AgentEvent::ThinkingDelta { text: left }, AgentEvent::ThinkingDelta { text: right }) => {
            left.push_str(&right);
            Ok(())
        }
        (
            AgentEvent::ToolUpdated { tool_call_id: left_id, raw: left },
            AgentEvent::ToolUpdated { tool_call_id: right_id, raw: right },
        ) if *left_id == right_id => {
            *left = right;
            Ok(())
        }
        (_, incoming) => Err(incoming),
    }
}

#[derive(Default)]
pub struct AcpAdapter {
    sessions: Mutex<HashMap<String, Arc<Conn>>>,
    processes: Arc<Mutex<HashMap<String, Arc<SharedProcess>>>>,
    start_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    /// Zero keeps the 20s catalog bound. Tests set a shorter bound.
    catalog_timeout_ms: AtomicU64,
    idle_shutdown_ms: AtomicU64,
    /// Test only: a fixture profile folder for Antigravity's sub-agent records
    /// (the real one is found from the environment), and a shorter hold.
    antigravity_profile: Option<PathBuf>,
    antigravity_hold_ms: AtomicU64,
    antigravity_poll_ms: AtomicU64,
}

impl AcpAdapter {
    async fn process_gate(&self, key: &str) -> Arc<Mutex<()>> {
        let mut locks = self.start_locks.lock().await;
        locks.entry(key.to_owned()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }

    async fn acquire_process(
        &self,
        key: &str,
        runtime: &RuntimeSpec,
        cwd: &Path,
        options: &ExecOptions,
    ) -> Result<Arc<SharedProcess>, AdapterError> {
        let gate = self.process_gate(key).await;
        let _gate = gate.lock().await;
        {
            let processes = self.processes.lock().await;
            if let Some(process) = processes.get(key).filter(|process| process.alive.load(Ordering::Acquire) && !process.retired.load(Ordering::Acquire)) {
                process.active_sessions.fetch_add(1, Ordering::AcqRel);
                return Ok(process.clone());
            }
        }
        let process = Self::spawn_process(runtime, cwd, options).await?;
        {
            let mut processes = self.processes.lock().await;
            process.active_sessions.store(1, Ordering::Release);
            processes.insert(key.to_owned(), process.clone());
        }
        Ok(process)
    }

    pub fn with_catalog_timeout(timeout: Duration) -> Self {
        let adapter = Self::default();
        adapter
            .catalog_timeout_ms
            .store(timeout.as_millis().max(1) as u64, Ordering::Relaxed);
        adapter
    }

    /// Test only: reads Antigravity's sub-agent records from `profile` instead of
    /// the machine's own profile, with a hold short enough for a test.
    #[doc(hidden)]
    pub fn with_antigravity_records(profile: PathBuf, hold: Duration, poll: Duration) -> Self {
        let adapter = Self { antigravity_profile: Some(profile), ..Self::default() };
        adapter.antigravity_hold_ms.store(hold.as_millis().max(1) as u64, Ordering::Relaxed);
        adapter.antigravity_poll_ms.store(poll.as_millis().max(1) as u64, Ordering::Relaxed);
        adapter
    }

    fn antigravity_profile(&self) -> Option<PathBuf> {
        self.antigravity_profile.clone().or_else(antigravity_children::profile_root)
    }

    fn antigravity_hold(&self) -> Duration {
        let millis = self.antigravity_hold_ms.load(Ordering::Relaxed);
        if millis == 0 { antigravity_children::HOLD_LIMIT } else { Duration::from_millis(millis) }
    }

    fn antigravity_poll(&self) -> Duration {
        let millis = self.antigravity_poll_ms.load(Ordering::Relaxed);
        if millis == 0 { antigravity_children::POLL_INTERVAL } else { Duration::from_millis(millis) }
    }

    /// Holds a finished Antigravity prompt open while its own sub-agents work,
    /// emitting each child's steps under the launch row. Returns true when a Stop
    /// asked for the turn to end, so the caller sends `TurnCancelled` instead of
    /// `TurnCompleted`.
    ///
    /// This is the one place a turn is deliberately not finished by the
    /// provider's answer. Every read is the read-only record read in
    /// `antigravity_children`: bounded, inside the profile folder, and failing
    /// closed, so a missing or unreadable record means "none running" and the
    /// turn ends exactly as it did before.
    async fn hold_for_antigravity_children(&self, c: &Arc<Conn>) -> bool {
        let Some(profile) = c.antigravity_profile.clone() else { return false };
        let launches = c.antigravity.lock().await.clone();
        if launches.is_empty() { return false; }
        let Some(session) = c.session_id.lock().await.clone() else { return false };
        let deadline = Instant::now() + self.antigravity_hold();
        let poll = self.antigravity_poll();
        let mut quiet = 0u8;
        let mut proven = false;
        loop {
            if c.stop_requested.load(Ordering::Acquire) { return true; }
            // A child whose final steps were shown and which had reported is
            // already settled; a later turn does not wait on it again.
            let found = antigravity_children::children(&profile, &session, &launches)
                .into_iter()
                .filter(|child| !launches.settled(&child.child_id))
                .collect::<Vec<_>>();
            proven |= !found.is_empty();
            let cap = antigravity_children::child_byte_cap(found.len());
            let mut any_work = false;
            {
                let mut emitted = c.antigravity_emitted.lock().unwrap();
                for child in &found {
                    any_work |= child.at_work;
                    // A settled child's last steps are still shown once.
                    for event in antigravity_children::child_events(&profile, child, cap, !child.at_work, &mut emitted) {
                        let _ = c.events.enqueue(event);
                    }
                }
            }
            if found.iter().any(|child| !child.at_work) {
                let mut launches = c.antigravity.lock().await;
                for child in found.iter().filter(|child| !child.at_work) {
                    launches.mark_settled(&child.child_id);
                }
            }
            // The wake's follow-up reply has no prompt open, so the only proof it
            // ended is its own record: two quiet polls in a row.
            let pending = any_work || antigravity_children::pending_reply(&profile, &session);
            // A launch whose records prove no child is not held at all: the
            // amendment's rule is that no proof means none running.
            if !proven && !pending { return false; }
            if pending { quiet = 0; } else { quiet += 1; }
            if quiet >= 2 || Instant::now() >= deadline { return false; }
            // Sleep in slices so Stop is noticed within a quarter second.
            let mut slept = Duration::ZERO;
            while slept < poll {
                if c.stop_requested.load(Ordering::Acquire) { return true; }
                let slice = Duration::from_millis(250).min(poll - slept);
                tokio::time::sleep(slice).await;
                slept += slice;
            }
        }
    }

    fn catalog_timeout(&self) -> Duration {
        let millis = self.catalog_timeout_ms.load(Ordering::Relaxed);
        Duration::from_millis(if millis == 0 { 20_000 } else { millis })
    }

    /// The identity of a shared provider process: a hash of the launch inputs
    /// that a running `opencode acp` process cannot change after it starts.
    /// `spawn` and `reconnect` must agree on this construction, because the
    /// same key means the same process, and a different key means a new one.
    fn process_key(runtime: &RuntimeSpec, cwd: &Path, options: &ExecOptions) -> String {
        let config = exec::config_content(options);
        let inherited = std::env::vars_os()
            .map(|(key, value)| format!("{key:?}={value:?}\n"))
            .collect::<String>();
        let key_data = json!({
            "runtime": runtime.runtime_id,
            "executable": runtime.executable,
            "args": runtime.args,
            "cwd": cwd,
            "env": options.env,
            "config": config,
            "inheritedEnvironment": sha256_hex(inherited.as_bytes()),
        });
        sha256_hex(key_data.to_string().as_bytes())
    }

    async fn spawn(
        &self,
        runtime: &RuntimeSpec,
        cwd: &Path,
        events: EventSender,
        local_session_id: &str,
        options: &ExecOptions,
    ) -> Result<Arc<Conn>, AdapterError> {
        let key = Self::process_key(runtime, cwd, options);
        let process = self.acquire_process(&key, runtime, cwd, options).await?;
        let secret = exec::normalize_instructions(&options.instructions);
        Ok(Arc::new(Conn {
            process,
            process_key: key,
            detached: AtomicBool::new(false),
            runtime: runtime.clone(),
            cwd: cwd.to_path_buf(),
            base_options: options.clone(),
            incoming: Mutex::new(HashMap::new()),
            permission_options: Mutex::new(HashMap::new()),
            session_id: Mutex::new(None),
            can_resume: AtomicBool::new(false),
            turn_completed: AtomicBool::new(false),
            active_turn_id: Mutex::new(None),
            cancelled_turn: AtomicBool::new(false),
            turn_lifecycle: Mutex::new(()),
            prompt_ack_pending: AtomicBool::new(false),
            question_calls: Mutex::new(std::collections::HashSet::new()),
            plan_calls: Mutex::new(std::collections::HashSet::new()),
            image_calls: Mutex::new(ImageCalls::default()),
            local_session_id: local_session_id.to_owned(),
            events: SessionEventSink::new(events),
            spawned_instructions: secret,
            fresh_session: AtomicBool::new(false),
            instructions_preamble: Mutex::new(None),
            spawned_env: options.env.clone(),
            config_options: Mutex::new(Vec::new()),
            default_mode: Mutex::new(None),
            applied: Mutex::new(exec::Echoes::default()),
            usage: Mutex::new(exec::UsageSnap::default()),
            usage_seq: AtomicU64::new(0),
            antigravity: Mutex::new(antigravity_children::Launches::default()),
            antigravity_emitted: StdMutex::new(std::collections::BTreeSet::new()),
            antigravity_profile: if runtime.provider == "antigravity" { self.antigravity_profile() } else { None },
            stop_requested: AtomicBool::new(false),
            stale: AtomicBool::new(false),
            history_loaded: AtomicBool::new(false),
            loading_history: AtomicBool::new(false),
            loaded_user_messages: StdMutex::new(Vec::new()),
            turn_error: Mutex::new(None),
        }))
    }

    #[doc(hidden)]
    pub fn with_idle_shutdown(timeout: Duration) -> Self {
        let adapter = Self::default();
        adapter.idle_shutdown_ms.store(timeout.as_millis().max(1) as u64, Ordering::Relaxed);
        adapter
    }

    fn idle_shutdown(&self) -> Duration {
        let millis = self.idle_shutdown_ms.load(Ordering::Relaxed);
        if millis == 0 { SHARED_PROCESS_IDLE_SHUTDOWN } else { Duration::from_millis(millis) }
    }

    async fn spawn_process(
        runtime: &RuntimeSpec,
        cwd: &Path,
        options: &ExecOptions,
    ) -> Result<Arc<SharedProcess>, AdapterError> {
        let mut cmd = Command::new(&runtime.executable);
        prepare_command(&mut cmd);
        // OpenCode 1.x and 2.x both take the working directory from the process
        // cwd and from `session/new`; `acp --cwd` only exists on 1.x and makes a
        // 2.x CLI print help instead of answering JSON-RPC.
        cmd.args(&runtime.args)
            .args(retinue_runtime::acp_launch_args(&runtime.provider))
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // Real runs keep the user profile (credentials live there). Isolation
        // is the per-process config document, never a redirected data dir.
        exec::apply_child_env(&mut cmd, options);
        let mut child = cmd.spawn().map_err(|e| AdapterError::Process(e.to_string()))?;
        let process_tree = ProcessTree::attach(&mut child).map_err(|e| AdapterError::Process(e.to_string()))?;
        process_tree.lower_priority();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AdapterError::Process("ACP stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AdapterError::Process("ACP stdout unavailable".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| AdapterError::Process("ACP stderr unavailable".into()))?;
        let stderr = ErrorOutput::read(stderr);
        let process = Arc::new(SharedProcess {
            stdin: Mutex::new(StdinWriter::new(stdin)),
            child: Mutex::new(child),
            process_tree,
            provider: runtime.provider.clone(),
            pending: Mutex::new(HashMap::new()),
            next: AtomicU64::new(1),
            routes: Mutex::new(HashMap::new()),
            active_turns: Mutex::new(std::collections::HashSet::new()),
            active_sessions: AtomicUsize::new(0),
            initialized: AtomicBool::new(false),
            load_session: AtomicBool::new(false),
            image_prompts: AtomicBool::new(false),
            steering: AtomicBool::new(false),
            setup: Mutex::new(()),
            alive: AtomicBool::new(true),
            shutdown_started: AtomicBool::new(false),
            intentional_shutdown: AtomicBool::new(false),
            unparsed_lines: AtomicU32::new(0),
            unparsed_tail: Mutex::new(String::new()),
            retired: AtomicBool::new(false),
        });
        let reader = Arc::clone(&process);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    // T4 (10 December 2026): a CLI that prints its failure as
                    // text produced no event at all; keep the line as evidence.
                    reader.unparsed_lines.fetch_add(1, Ordering::Relaxed);
                    let mut tail = reader.unparsed_tail.lock().await;
                    *tail = line.chars().take(UNPARSED_LINE_LIMIT).collect();
                    continue;
                };
                if let Some(id) = msg.get("id") {
                    let key = id_key(id);
                    if let Some(method) = msg.get("method").and_then(Value::as_str) {
                        if method == "session/request_permission" {
                            let provider_id = msg["params"]["sessionId"].as_str().unwrap_or("");
                            if let Some(session) = reader.routes.lock().await.get(provider_id).and_then(Weak::upgrade) {
                                let request_key = format!("{}:{key}", session.local_session_id);
                                session.incoming.lock().await.insert(request_key.clone(), id.clone());
                                let options = msg["params"]["options"].as_array().cloned().unwrap_or_default();
                                session.permission_options.lock().await.insert(request_key.clone(), options);
                                emit_permission(&session.events, msg.get("params").unwrap_or(&Value::Null), &request_key).await;
                            } else {
                                let response = json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown session"}});
                                let mut bytes = serde_json::to_vec(&response).unwrap_or_default();
                                bytes.push(b'\n');
                                let _ = reader.stdin.lock().await.write(&bytes).await;
                            }
                        } else {
                            let response = json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "error": {"code": -32601, "message": "Method not supported by Retinue ACP client"}
                            });
                            let mut bytes = serde_json::to_vec(&response).unwrap_or_default();
                            bytes.push(b'\n');
                            let _ = reader.stdin.lock().await.write(&bytes).await;
                        }
                    } else if let Some(tx) = reader.pending.lock().await.remove(&key) {
                        if let Some(err) = msg.get("error") {
                            let _ = tx.send(Err(AdapterError::Protocol(err.to_string())));
                        } else {
                            let _ = tx.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
                        }
                    }
                }
                if msg.get("method").and_then(Value::as_str) == Some("session/update") {
                    let params = msg.get("params").cloned().unwrap_or(Value::Null);
                    let provider_id = params["sessionId"].as_str().unwrap_or("");
                    if let Some(session) = reader.routes.lock().await.get(provider_id).and_then(Weak::upgrade) {
                        // `session/load` replays the provider's own history as
                        // user message chunks. Keep them (capped) so an
                        // unacknowledged delivery can be resolved by asking the
                        // provider instead of guessing.
                        if params["update"]["sessionUpdate"].as_str() == Some("user_message_chunk") {
                            if let Some(text) = user_message_text(&params["update"]) {
                                let mut messages = session.loaded_user_messages.lock().unwrap();
                                if messages.len() < USER_HISTORY_MESSAGES_LIMIT {
                                    messages.push(text.chars().take(USER_HISTORY_TEXT_LIMIT).collect());
                                }
                            }
                        }
                        // Everything else a load replays is the conversation's
                        // history: old replies, tool calls and plans. Emitting it
                        // would put the last answer and the last plan into the
                        // next turn (owner report, 13 December 2026).
                        if session.loading_history.load(Ordering::Acquire) {
                            continue;
                        }
                        // ACP v2: the agent ends foreground work with an idle
                        // `state_update`, and `stopReason: "error"` carries the
                        // failure beside it (`error: {code, message}`). It is a
                        // failure even when the prompt's own answer says
                        // `end_turn`; remember it and fail the turn at once so it
                        // never completes with no text (T3 Code #14487).
                        if is_idle_error_update(&params["update"]) {
                            // Only a turn this adapter is watching owns the
                            // failure; an idle notice between turns changes nothing.
                            if session.active_turn_id.lock().await.is_some() {
                                let message = turn_error_message(&params["update"]);
                                let mut reported = session.turn_error.lock().await;
                                if reported.is_none() {
                                    *reported = Some(message.clone());
                                    let _ = session.events.enqueue(AgentEvent::Error { message });
                                }
                            }
                            continue;
                        }
                        // The first session/update after the prompt is written is
                        // positive evidence the provider took it. Enqueued after
                        // the update's own mapping so existing event order holds.
                        let prompt_accepted = session.prompt_ack_pending.swap(false, Ordering::SeqCst);
                        if is_child_usage_update(&params) {
                            if prompt_accepted { let _ = session.events.enqueue(AgentEvent::PromptAccepted); }
                            continue;
                        }
                        if params["update"]["sessionUpdate"].as_str() == Some("usage_update") {
                            let mut snap = session.usage.lock().await;
                            exec::record_usage_update(&mut snap, &params["update"], &line);
                        }
                        if params["update"]["sessionUpdate"].as_str() == Some("agent_turn_complete") {
                            session.turn_completed.store(true, Ordering::SeqCst);
                        }
                        if hides_question_card(&mut *session.question_calls.lock().await, &params["update"]) {
                            if prompt_accepted { let _ = session.events.enqueue(AgentEvent::PromptAccepted); }
                            continue;
                        }
                        // Issue #15: Antigravity's own checklist is a tool call, not an
                        // ACP `plan` update. Its list becomes the task list here, and a
                        // later update that names the call by id alone still carries it.
                        let checklist = steps_checklist(&mut *session.plan_calls.lock().await, &params["update"]);
                        // Phase 2: a request for an image, or its completion, is
                        // reported as its own event; the tool row is unchanged
                        // and nothing here depends on a turn being active.
                        emit_image_request(&session.events, &params["update"], &session.image_calls).await;
                        // Antigravity's own sub-agents: remember what this turn
                        // launched, so the end of the prompt can wait for them.
                        if session.runtime.provider == "antigravity" {
                            session.antigravity.lock().await.note(&params["update"]);
                        }
                        let context_model = session.applied.lock().await.model.clone();
                        emit_update(&session.events, &params, context_model, &session.runtime.provider, checklist.as_ref()).await;
                        if prompt_accepted { let _ = session.events.enqueue(AgentEvent::PromptAccepted); }
                    }
                }
            }
            reader.alive.store(false, Ordering::Release);
            let sessions = reader.routes.lock().await.values().filter_map(Weak::upgrade).collect::<Vec<_>>();
            let mut exited = "ACP process exited".to_owned();
            if !reader.intentional_shutdown.load(Ordering::Acquire) {
                let ending = retinue_process::how_it_ended(&mut *reader.child.lock().await).await;
                let last_words = stderr.last_words().await;
                exited.push_str(&last_words);
                let crash = retinue_agent_core::recovery::crash_message(agent_name(&reader.provider), ending.as_deref()) + &last_words;
                for session in sessions {
                    let turn_id = {
                        let _lifecycle = session.turn_lifecycle.lock().await;
                        session.turn_completed.store(true, Ordering::Release);
                        session.active_turn_id.lock().await.take()
                    };
                    if let Some(ref turn_id) = turn_id {
                        let seq = session.usage_seq.fetch_add(1, Ordering::Relaxed) + 1;
                        let report = exec::usage_report(true, &Value::Null, &exec::UsageSnap::default(), seq);
                        let _ = session.events.enqueue(AgentEvent::UsageReport { turn_id: turn_id.clone(), report });
                    }
                    // A process that exits with no turn in flight did not fail a
                    // turn: the exit is not reported as one, so a finished turn
                    // is never relabelled as a failure. A running turn keeps its
                    // terminal error.
                    if turn_id.is_some() {
                        // The prompt still waiting for its answer learns that the
                        // stream has already ended this turn.
                        *session.turn_error.lock().await = Some(crash.clone());
                        let _ = session.events.enqueue(AgentEvent::Error { message: crash.clone() });
                    }
                }
            }
            for (_, tx) in std::mem::take(&mut *reader.pending.lock().await) {
                let _ = tx.send(Err(AdapterError::Process(exited.clone())));
            }
            reader.shutdown().await;
        });
        Ok(process)
    }

    async fn ensure_initialized(c: &Conn) -> Result<bool, AdapterError> {
        let _guard = c.process.setup.lock().await;
        if c.process.initialized.load(Ordering::Acquire) {
            return Ok(c.process.load_session.load(Ordering::Acquire));
        }
        let init = Self::request(
            c,
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"Retinue","version":"0.1.0"}}),
        ).await?;
        c.process.image_prompts.store(init["agentCapabilities"]["promptCapabilities"]["image"].as_bool().unwrap_or(false), Ordering::Release);
        // OpenCode advertises mid-turn steering in the response's own `_meta`,
        // outside `agentCapabilities`; any other ACP agent simply omits it.
        c.process.steering.store(init["_meta"]["steering"]["supported"].as_bool().unwrap_or(false), Ordering::Release);
        let can_load = init["agentCapabilities"]["loadSession"].as_bool().unwrap_or(false);
        Self::notify(c, "initialized", json!({})).await?;
        c.process.load_session.store(can_load, Ordering::Release);
        c.process.initialized.store(true, Ordering::Release);
        Ok(can_load)
    }

    async fn schedule_idle_shutdown(&self, c: &Arc<Conn>) {
        let process = Arc::clone(&c.process);
        let key = c.process_key.clone();
        let processes = Arc::clone(&self.processes);
        let gate = self.process_gate(&key).await;
        let idle_shutdown = self.idle_shutdown();
        tokio::spawn(async move {
            tokio::time::sleep(idle_shutdown).await;
            let _gate = gate.lock().await;
            let removed = {
                let mut all = processes.lock().await;
                let still_current = all.get(&key).is_some_and(|current| Arc::ptr_eq(current, &process));
                if still_current && process.active_sessions.load(Ordering::Acquire) == 0 {
                    all.remove(&key);
                    true
                } else { false }
            };
            if removed { process.shutdown().await; }
        });
    }

    async fn abandon_setup(&self, c: &Arc<Conn>) {
        self.detach_route(c, None, true).await;
    }

    async fn detach_route(&self, c: &Arc<Conn>, provider_id: Option<&str>, shutdown_when_empty: bool) -> bool {
        let gate = self.process_gate(&c.process_key).await;
        let _gate = gate.lock().await;
        if let Some(provider_id) = provider_id { c.process.routes.lock().await.remove(provider_id); }
        if c.detached.swap(true, Ordering::AcqRel) { return false; }
        let (shutdown_now, idle) = {
            let mut processes = self.processes.lock().await;
            let prior = c.process.active_sessions.load(Ordering::Acquire);
            if prior == 0 {
                (false, false)
            } else {
                let remaining = c.process.active_sessions.fetch_sub(1, Ordering::AcqRel) - 1;
                if remaining == 0 {
                    let shutdown_now = shutdown_when_empty || c.process.retired.load(Ordering::Acquire);
                    // The normal path leaves the process in the map so
                    // `schedule_idle_shutdown` can reap it; a shutdown here
                    // removes it. A replacement process may already own this
                    // key, and is never removed for the old one.
                    if shutdown_now && processes.get(&c.process_key).is_some_and(|current| Arc::ptr_eq(current, &c.process)) {
                        processes.remove(&c.process_key);
                    }
                    (shutdown_now, true)
                } else {
                    (false, false)
                }
            }
        };
        if shutdown_now { c.process.shutdown().await; }
        idle
    }

    /// True when the requested turn needs a process started with a different
    /// configuration than the one this connection is on. Instructions only
    /// matter when the turn carries some (clearing them just returns to the
    /// provider's default mode on the running process), and `env` only when
    /// the turn sets any. Model and effort are *not* part of this: they are
    /// applied per session through `session/set_config_option`.
    fn needs_reconnect(c: &Conn, options: &ExecOptions) -> bool {
        if let Some(instructions) = exec::normalize_instructions(&options.instructions) {
            if c.spawned_instructions.as_deref() != Some(instructions.as_str()) {
                return true;
            }
        }
        !options.env.is_empty() && options.env != c.spawned_env
    }

    /// Builds a `Conn` on `process` and re-establishes the provider session:
    /// `session/load` for the existing provider id, falling back to
    /// `session/new` only where a provider cannot resume. The replacement is
    /// installed in `self.sessions` on success; on failure the freshly
    /// acquired process is released and the caller's old connection is left
    /// untouched. `options` is the configuration the new process was started
    /// with, not necessarily the old connection's.
    #[allow(clippy::too_many_arguments)]
    async fn establish_session(
        &self,
        session_id: &str,
        old: &Arc<Conn>,
        process: Arc<SharedProcess>,
        process_key: String,
        prior_id: String,
        options: &ExecOptions,
        try_load: bool,
    ) -> Result<Arc<Conn>, AdapterError> {
        let launches = old.antigravity.lock().await.clone();
        let emitted = old.antigravity_emitted.lock().unwrap().clone();
        let new = Arc::new(Conn {
            process,
            process_key,
            detached: AtomicBool::new(false),
            runtime: old.runtime.clone(),
            cwd: old.cwd.clone(),
            base_options: options.clone(),
            incoming: Mutex::new(HashMap::new()),
            permission_options: Mutex::new(HashMap::new()),
            session_id: Mutex::new(None),
            can_resume: AtomicBool::new(false),
            turn_completed: AtomicBool::new(true),
            active_turn_id: Mutex::new(None),
            cancelled_turn: AtomicBool::new(false),
            turn_lifecycle: Mutex::new(()),
            prompt_ack_pending: AtomicBool::new(false),
            question_calls: Mutex::new(std::collections::HashSet::new()),
            plan_calls: Mutex::new(std::collections::HashSet::new()),
            image_calls: Mutex::new(ImageCalls::default()),
            local_session_id: old.local_session_id.clone(),
            events: old.events.clone(),
            spawned_instructions: exec::normalize_instructions(&options.instructions),
            fresh_session: AtomicBool::new(false),
            instructions_preamble: Mutex::new(None),
            spawned_env: options.env.clone(),
            config_options: Mutex::new(Vec::new()),
            default_mode: Mutex::new(None),
            applied: Mutex::new(exec::Echoes::default()),
            usage: Mutex::new(exec::UsageSnap::default()),
            usage_seq: AtomicU64::new(0),
            antigravity: Mutex::new(launches),
            antigravity_emitted: StdMutex::new(emitted),
            antigravity_profile: old.antigravity_profile.clone(),
            stop_requested: AtomicBool::new(false),
            stale: AtomicBool::new(false),
            history_loaded: AtomicBool::new(false),
            loading_history: AtomicBool::new(false),
            loaded_user_messages: StdMutex::new(Vec::new()),
            turn_error: Mutex::new(None),
        });
        let setup = async {
            let can_load = Self::ensure_initialized(&new).await?;
            let result = if can_load && try_load {
                // Register the provider id first: `session/load` replays the
                // conversation's user messages as updates while it answers.
                *new.session_id.lock().await = Some(prior_id.clone());
                new.process.routes.lock().await.insert(prior_id.clone(), Arc::downgrade(&new));
                new.loading_history.store(true, Ordering::Release);
                let loaded = Self::request(&new, "session/load", json!({"sessionId":prior_id,"cwd":new.cwd.to_string_lossy(),"mcpServers":exec::acp_mcp_servers(&new.base_options.mcp_servers)})).await;
                new.loading_history.store(false, Ordering::Release);
                loaded.map_err(|error| match error {
                    AdapterError::Protocol(message) if resume_rejected_evidence(&message) => AdapterError::ResumeRejected,
                    AdapterError::Process(message) => AdapterError::ResumeFailed(message),
                    AdapterError::Timeout => AdapterError::ResumeFailed("session/load timed out".into()),
                    AdapterError::StepTimedOut(step) => AdapterError::ResumeFailed(format!("{step} timed out")),
                    other => other,
                })
            } else {
                Err(AdapterError::Unsupported("ACP agent did not advertise loadSession".into()))
            };
            let (provider_id, result, resumed) = match result {
                Ok(result) => (prior_id, result, true),
                Err(AdapterError::ResumeRejected | AdapterError::ResumeFailed(_) | AdapterError::Unsupported(_)) => {
                    new.process.routes.lock().await.remove(&prior_id);
                    new.session_id.lock().await.take();
                    let result = Self::request(&new, "session/new", json!({"cwd":new.cwd.to_string_lossy(),"mcpServers":exec::acp_mcp_servers(&new.base_options.mcp_servers)})).await?;
                    let id = result["sessionId"].as_str().ok_or_else(|| AdapterError::Protocol("session/new returned no sessionId".into()))?.to_owned();
                    (id, result, false)
                }
                Err(error) => return Err(error),
            };
            *new.session_id.lock().await = Some(provider_id.clone());
            new.can_resume.store(can_load, Ordering::Release);
            if resumed { new.history_loaded.store(true, Ordering::Release); }
            let config_options = exec::options_from_result(&result);
            *new.default_mode.lock().await = exec::default_provider_mode(&config_options);
            *new.config_options.lock().await = config_options;
            new.process.routes.lock().await.insert(provider_id.clone(), Arc::downgrade(&new));
            Self::apply_options(&new, &provider_id, &new.base_options, None).await?;
            Ok::<(String, bool), AdapterError>((provider_id, resumed))
        }.await;
        let (provider_id, resumed) = match setup {
            Ok(values) => values,
            Err(error) => {
                if let Some(provider_id) = new.session_id.lock().await.take() { new.process.routes.lock().await.remove(&provider_id); }
                self.abandon_setup(&new).await;
                return Err(error);
            }
        };
        if !resumed { new.turn_completed.store(true, Ordering::Release); }
        if !resumed {
            let _ = new.events.enqueue(AgentEvent::SessionStarted { provider_session_id: provider_id });
        }
        self.sessions.lock().await.insert(session_id.to_owned(), new.clone());
        Ok(new)
    }

    async fn resume_after_crash(&self, session_id: &str, old: &Arc<Conn>) -> Result<Arc<Conn>, AdapterError> {
        let prior_id = old.session_id.lock().await.clone().ok_or_else(|| AdapterError::Process("ACP session has no provider session id".into()))?;
        let options = old.base_options.clone();
        let process = self.acquire_process(&old.process_key, &old.runtime, &old.cwd, &options).await?;
        self.establish_session(session_id, old, process, old.process_key.clone(), prior_id, &options, true).await
    }

    /// One `session/prompt` attempt.
    async fn prompt_once(&self, handle: &SessionHandle, req: PromptRequest) -> Result<(), AdapterError> {
        let mut c = self
            .sessions
            .lock()
            .await
            .get(&handle.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("ACP session missing".into()))?;
        if c.stale.swap(false, Ordering::AcqRel) && !c.detached.load(Ordering::Acquire) {
            // A stale connection is detached here even if no close preceded it,
            // so the next prompt below re-establishes it on a fresh process.
            let _ = self.detach_route(&c, None, true).await;
        }
        if c.detached.load(Ordering::Acquire) || !c.process.alive.load(Ordering::Acquire) {
            c = self.resume_after_crash(&handle.session_id, &c).await?;
        }
        // A changed instruction text or environment needs a process started
        // with the new configuration. Reconnect before options are applied so
        // the turn runs on the right process instead of failing.
        if Self::needs_reconnect(&c, &req.exec_options) {
            c = self.reconnect(&handle.session_id, &c, &req.exec_options).await?;
        }
        let provider_id = c.session_id.lock().await.clone().ok_or_else(|| AdapterError::Process("ACP session missing provider id".into()))?;
        if !req.attachments.is_empty() && !c.process.image_prompts.load(Ordering::Acquire) {
            return Err(AdapterError::Unsupported("This coding agent did not advertise image support.".into()));
        }
        let mut prompt = image_prompt_content(&req).await?;
        Self::apply_options(&c, &provider_id, &req.exec_options, Some(&req.turn_id)).await?;
        let preamble = c.instructions_preamble.lock().await.take();
        if let Some(instructions) = preamble.as_deref() {
            prompt[0] = json!({"type":"text","text":exec::with_instructions(instructions, &req.text)});
        }
        *c.usage.lock().await = exec::UsageSnap::default();
        {
            let _lifecycle = c.turn_lifecycle.lock().await;
            c.turn_completed.store(false, Ordering::SeqCst);
            c.cancelled_turn.store(false, Ordering::Release);
            *c.active_turn_id.lock().await = Some(req.turn_id.clone());
            *c.turn_error.lock().await = None;
        }
        // A Stop left over from between turns must not end this one.
        c.stop_requested.store(false, Ordering::Release);
        c.process.active_turns.lock().await.insert(provider_id.clone());
        c.prompt_ack_pending.store(true, Ordering::SeqCst);
        let result = match Self::request(
            &c,
            "session/prompt",
            json!({"sessionId": provider_id, "prompt": prompt}),
        )
        .await
        {
            Ok(result) => result,
            Err(error) => {
                let value = serde_json::from_str::<Value>(&error.to_string().replace("provider protocol error: ", "")).unwrap_or_else(|_| json!({"message":error.to_string()}));
                // A refused prompt keeps the instructions for the next one.
                if let Some(instructions) = preamble.clone() { *c.instructions_preamble.lock().await = Some(instructions); }
                c.process.active_turns.lock().await.remove(&provider_id);
                let (was_cancelled, had_active_turn) = {
                    let _lifecycle = c.turn_lifecycle.lock().await;
                    (c.cancelled_turn.swap(false, Ordering::AcqRel), c.active_turn_id.lock().await.take().is_some())
                };
                if was_cancelled { return Ok(()); }
                // Refused for a session it no longer has, with nothing streamed:
                // the message never ran, so sending it again cannot repeat work.
                if c.prompt_ack_pending.load(Ordering::SeqCst) && resume_rejected_evidence(&Self::rpc_error_message(&c, &error)) {
                    return Err(AdapterError::ResumeRejected);
                }
                // The agent already reported this failure itself (an idle
                // `state_update` with `stopReason:"error"`); its `Error` is on
                // the stream, so this response adds no second terminal event.
                if let Some(message) = c.turn_error.lock().await.take() {
                    return Err(AdapterError::TurnErrorReported(message));
                }
                let temporary = matches!(&error, AdapterError::Protocol(raw) if c.runtime.provider == "opencode" && opencode_startup_fault(raw));
                // Retinue is giving this turn up. If the agent is still running it (the request failed on
                // our side, not because it answered), tell it to stop so nothing carries on unseen.
                // A "busy" refusal is about the previous turn, which must keep running.
                if !matches!(error, AdapterError::Process(_)) && !is_busy_reason(&Self::rpc_error_message(&c, &error)) { Self::stop_provider_turn(&c, &provider_id).await; }
                if had_active_turn {
                    // The hint and the terminal event share one ordered stream,
                    // and the hint is only sent when an Error actually follows
                    // it, so a cancelled turn never leaves a stale hint behind.
                    if let Some(kind) = retinue_agent_core::recovery::provider_recovery(&value)
                        .filter(|_| !temporary) {
                        let _ = c.events.send(AgentEvent::RecoveryHint { kind, retry_after_secs: retinue_agent_core::recovery::provider_retry_after(&value, chrono::Utc::now().timestamp()).map(|secs| secs.max(0) as u64) }).await;
                    }
                    Self::emit_turn_evidence(&c, &req.turn_id, &req.exec_options, None).await;
                    // TurnErrorReported keeps Result failure for callers while
                    // making that stream the daemon's only terminal owner.
                    let message = match &error {
                        AdapterError::Protocol(raw) if temporary => rpc_error_text(raw, true).unwrap_or_else(|| "OpenCode prompt failed".to_owned()),
                        _ => failed_prompt_message(agent_name(&c.runtime.provider), &Self::rpc_error_message(&c, &error)),
                    };
                    let _ = c.events.send(AgentEvent::Error { message }).await;
                    return Err(failed_prompt_terminal(agent_name(&c.runtime.provider), true));
                }
                // No active turn: no Error was queued, so the event stream has
                // no terminal owner and the daemon must finalize the turn.
                return Err(failed_prompt_terminal(agent_name(&c.runtime.provider), false));
            }
        };
        let was_cancelled = {
            let _lifecycle = c.turn_lifecycle.lock().await;
            if c.cancelled_turn.swap(false, Ordering::AcqRel) {
                true
            } else {
                c.turn_completed.store(true, Ordering::Release);
                false
            }
        };
        if was_cancelled {
            c.process.active_turns.lock().await.remove(&provider_id);
            c.active_turn_id.lock().await.take();
            return Ok(());
        }
        // A failure the agent reported during the turn (an idle `state_update`
        // with `stopReason:"error"`) already reached the daemon as `Error`.
        // The prompt's own `end_turn` must not override it with `TurnCompleted`.
        if let Some(message) = c.turn_error.lock().await.take() {
            c.process.active_turns.lock().await.remove(&provider_id);
            c.active_turn_id.lock().await.take();
            return Err(AdapterError::TurnErrorReported(message));
        }
        let stop = result["stopReason"].as_str().map(str::to_owned);
        // Antigravity's own sub-agents outlive `session/prompt` and the prompt
        // returns while they still work. The turn stays open until they settle
        // and the parent's follow-up reply ends, or until Stop, the daemon's own
        // silence limit or the 30-minute cap. Their steps are emitted meanwhile.
        let held = if stop.as_deref() == Some("end_turn") && c.runtime.provider == "antigravity" {
            self.hold_for_antigravity_children(&c).await
        } else {
            false
        };
        // Turn lifecycle events stay ahead of usage/evidence so existing
        // callers that take the next event still observe completion.
        if held || stop.as_deref() == Some("cancelled") {
            let _ = c.events.send(AgentEvent::TurnCancelled).await;
        } else if stop.as_deref() == Some("end_turn") {
            let _ = c.events.send(AgentEvent::TurnCompleted).await;
        } else {
            if let Some(kind) = retinue_agent_core::recovery::provider_recovery(&result) {
                let _ = c.events.send(AgentEvent::RecoveryHint { kind, retry_after_secs: retinue_agent_core::recovery::provider_retry_after(&result, chrono::Utc::now().timestamp()).map(|secs| secs.max(0) as u64) }).await;
            }
            let _ = c
                .events
                .send(AgentEvent::Error {
                    message: result["error"]["message"].as_str()
                        .map(|message| message.split_whitespace().collect::<Vec<_>>().join(" "))
                        .filter(|message| !message.is_empty())
                        .unwrap_or_else(|| format!("{} turn failed", agent_name(&c.runtime.provider))),
                })
                .await;
        }
        Self::emit_turn_evidence(&c, &req.turn_id, &req.exec_options, Some(&result)).await;
        c.process.active_turns.lock().await.remove(&provider_id);
        c.active_turn_id.lock().await.take();
        Ok(())
    }


    /// The agent refused a prompt because it no longer has the session, so the
    /// message never ran. Opens the session again (`session/load`, or a new one
    /// when `try_load` is false or the load is refused too). True when the same
    /// provider session came back with its history.
    async fn reopen_lost_session(&self, session_id: &str, try_load: bool) -> Result<bool, AdapterError> {
        let old = self.sessions.lock().await.get(session_id).cloned().ok_or_else(|| AdapterError::Process("ACP session missing".into()))?;
        let prior_id = old.session_id.lock().await.clone().ok_or_else(|| AdapterError::Process("ACP session has no provider session id".into()))?;
        let options = old.base_options.clone();
        let process = self.acquire_process(&old.process_key, &old.runtime, &old.cwd, &options).await?;
        // Instructions that travel inside the prompt are still owed to it.
        let preamble = old.instructions_preamble.lock().await.clone();
        old.process.routes.lock().await.remove(&prior_id);
        let new = self.establish_session(session_id, &old, process, old.process_key.clone(), prior_id.clone(), &options, try_load).await?;
        *new.instructions_preamble.lock().await = preamble;
        let resumed = new.session_id.lock().await.as_deref() == Some(prior_id.as_str()) && new.history_loaded.load(Ordering::Acquire);
        Ok(resumed)
    }

    /// Re-establishes the session on a process started with `options`, for when
    /// the blob's instructions or environment changed since the current
    /// process started (`OPENCODE_CONFIG_CONTENT` is read only at process
    /// start). The conversation continues on the new process through
    /// `session/load`. The old connection is detached only once the new one is
    /// live, so a shared process is never killed while another session uses it
    /// and a failed reconnect leaves the old connection usable.
    async fn reconnect(
        &self,
        session_id: &str,
        old: &Arc<Conn>,
        options: &ExecOptions,
    ) -> Result<Arc<Conn>, AdapterError> {
        // Same guarantee the crash path relies on: a turn is never in flight
        // while its connection is replaced.
        if old.active_turn_id.lock().await.is_some() {
            return Err(AdapterError::Protocol(format!("cannot reconfigure {} while a turn is running", agent_name(&old.runtime.provider))));
        }
        let prior_id = old.session_id.lock().await.clone().ok_or_else(|| AdapterError::Process("ACP session has no provider session id".into()))?;
        let key = Self::process_key(&old.runtime, &old.cwd, options);
        let process = self.acquire_process(&key, &old.runtime, &old.cwd, options).await?;
        let new = self.establish_session(session_id, old, process, key, prior_id.clone(), options, true).await?;
        self.detach_route(old, Some(&prior_id), true).await;
        Ok(new)
    }

    async fn detach_timed_out_cancel(&self, c: &Arc<Conn>, provider_id: &str) {
        let turn_id = {
            let _lifecycle = c.turn_lifecycle.lock().await;
            if c.turn_completed.load(Ordering::Acquire) { return; }
            c.cancelled_turn.store(true, Ordering::Release);
            c.turn_completed.store(true, Ordering::Release);
            c.active_turn_id.lock().await.take()
        };
        if let Some(turn_id) = turn_id {
            let seq = c.usage_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let report = exec::usage_report(true, &Value::Null, &exec::UsageSnap::default(), seq);
            let _ = c.events.enqueue(AgentEvent::UsageReport { turn_id, report });
        }
        let _ = c.events.enqueue(AgentEvent::TurnCancelled);
        c.process.active_turns.lock().await.remove(provider_id);
        self.detach_route(c, Some(provider_id), true).await;
    }

    async fn request(c: &Conn, method: &str, params: Value) -> Result<Value, AdapterError> {
        if c.runtime.provider == "opencode" && matches!(method, "session/new" | "session/load" | "session/set_config_option") {
            let result = Self::request_once(c, method, params.clone()).await;
            if !matches!(&result, Err(AdapterError::Protocol(raw)) if opencode_startup_fault(raw)) {
                return result;
            }
            // Keep the same server alive while its catalogue finishes starting.
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        Self::request_once(c, method, params).await
    }

    async fn request_once(c: &Conn, method: &str, params: Value) -> Result<Value, AdapterError> {
        let id = c.process.next.fetch_add(1, Ordering::Relaxed).to_string();
        let (tx, rx) = oneshot::channel();
        c.process.pending.lock().await.insert(id.clone(), tx);
        let msg = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
        let mut bytes = serde_json::to_vec(&msg).map_err(|e| AdapterError::Protocol(e.to_string()))?;
        bytes.push(b'\n');
        if let Err(e) = c.process.stdin.lock().await.write(&bytes).await {
            c.process.pending.lock().await.remove(&id);
            return Err(AdapterError::Process(e.to_string()));
        }
        // A turn has no time limit: a long one is legitimate, and the daemon's silence watchdog decides
        // when a quiet one is stuck. Every other request keeps a short timeout.
        match Self::request_timeout(method) {
            None => match rx.await {
                Ok(r) => r,
                Err(_) => Err(AdapterError::Process("ACP connection closed".into())),
            },
            Some(limit) => match tokio::time::timeout(limit, rx).await {
                Ok(Ok(r)) => r,
                Ok(Err(_)) => Err(AdapterError::Process("ACP connection closed".into())),
                Err(_) => {
                    c.process.pending.lock().await.remove(&id);
                    // Name the step: it is the protocol method, never content.
                    Err(AdapterError::StepTimedOut(method.to_owned()))
                }
            },
        }
    }

    /// How long a request may wait for its answer. `session/prompt` waits as long as the turn runs.
    /// The handshake and session start are start-up steps and get the long limit; everything else
    /// keeps the short one.
    fn request_timeout(method: &str) -> Option<Duration> {
        let test_ms = TEST_REQUEST_TIMEOUT_MS.load(Ordering::Relaxed);
        if method == "session/prompt" { return None; }
        if test_ms > 0 { return Some(Duration::from_millis(test_ms)); }
        Some(if matches!(method, "initialize" | "session/new" | "session/load" | "session/set_config_option") {
            STARTUP_REQUEST_TIMEOUT
        } else {
            REQUEST_TIMEOUT
        })
    }

    /// Best effort: tells OpenCode to stop `provider_id`'s turn, so no work carries on unseen after
    /// Retinue has stopped waiting for it.
    async fn stop_provider_turn(c: &Conn, provider_id: &str) {
        let _ = tokio::time::timeout(Duration::from_secs(2), Self::notify(c, "session/cancel", json!({"sessionId": provider_id}))).await;
    }

    async fn notify(c: &Conn, method: &str, params: Value) -> Result<(), AdapterError> {
        let msg = json!({"jsonrpc":"2.0","method":method,"params":params});
        let mut bytes = serde_json::to_vec(&msg).map_err(|e| AdapterError::Protocol(e.to_string()))?;
        bytes.push(b'\n');
        c.process.stdin
            .lock()
            .await
            .write(&bytes)
            .await
            .map_err(|e| AdapterError::Process(e.to_string()))
    }

    async fn fail_setting(
        c: &Conn,
        turn_id: Option<&str>,
        key: &str,
        requested: Value,
        reason: &str,
    ) {
        let mut outcomes = BTreeMap::new();
        outcomes.insert(key.into(), exec::rejected_outcome(requested, reason));
        let _ = c
            .events
            .send(AgentEvent::ExecApplied {
                turn_id: turn_id.unwrap_or("").to_owned(),
                outcomes,
            })
            .await;
    }

    // One positional argument per config axis keeps the three call sites explicit.
    #[allow(clippy::too_many_arguments)]
    async fn select(
        c: &Conn,
        provider_session_id: &str,
        config_id: &str,
        value: &str,
        outcome_key: &str,
        missing: &str,
        rejected: &str,
        turn_id: Option<&str>,
    ) -> Result<(), AdapterError> {
        // Effort is discovered by the `thought_level` category when the id is
        // not literally `effort`; model and mode resolve by their own id.
        let Some(resolved_id) = ({
            let options = c.config_options.lock().await;
            exec::resolve_option_id(&options, config_id)
        }) else {
            Self::fail_setting(c, turn_id, outcome_key, json!(value), missing).await;
            return Err(AdapterError::Protocol(missing.into()));
        };
        let offered = {
            let options = c.config_options.lock().await;
            exec::config_option(&options, &resolved_id)
                .map(exec::option_values)
                .unwrap_or_default()
        };
        if !offered.contains(value) {
            Self::fail_setting(c, turn_id, outcome_key, json!(value), missing).await;
            return Err(AdapterError::Protocol(missing.into()));
        }
        // OpenCode can publish a stale effort a moment after a mode switch, so
        // an effort that does not echo back is set again a couple of times.
        let attempts = if config_id == "effort" { 3 } else { 1 };
        let mut detail = String::new();
        for attempt in 0..attempts {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let updated = match Self::set_option(c, provider_session_id, &resolved_id, value).await {
                Ok(updated) => updated,
                Err(message) => {
                    detail = message;
                    break;
                }
            };
            let echoed = exec::config_option(&updated, &resolved_id).and_then(exec::current_value);
            if echoed.as_deref() == Some(value) {
                let mut applied = c.applied.lock().await;
                match config_id {
                    "model" => applied.model = echoed,
                    "mode" => applied.mode = echoed,
                    "effort" => applied.effort = echoed,
                    _ => {}
                }
                return Ok(());
            }
            detail = Self::echo_detail(echoed.as_deref(), value);
        }
        let reason = format!("{rejected}: {detail}");
        Self::fail_setting(c, turn_id, outcome_key, json!(value), &reason).await;
        Err(AdapterError::Protocol(reason))
    }

    /// One `session/set_config_option`; stores and returns the refreshed
    /// option list. The error is the provider's own message.
    async fn set_option(c: &Conn, provider_session_id: &str, option_id: &str, value: &str) -> Result<Vec<Value>, String> {
        let result = Self::request(
            c,
            "session/set_config_option",
            json!({"sessionId": provider_session_id, "configId": option_id, "value": value}),
        )
        .await
        .map_err(|error| Self::rpc_error_message(c, &error))?;
        let updated = exec::options_from_result(&result);
        *c.config_options.lock().await = updated.clone();
        Ok(updated)
    }

    fn rpc_error_message(c: &Conn, error: &AdapterError) -> String {
        let text = match error {
            AdapterError::Protocol(raw) => rpc_error_text(raw, c.runtime.provider == "opencode").unwrap_or_else(|| raw.clone()),
            other => other.to_string(),
        };
        text.chars().take(200).collect()
    }

    fn echo_detail(echoed: Option<&str>, wanted: &str) -> String {
        format!("OpenCode answered {} instead of {wanted}", echoed.map(|value| format!("\"{value}\"")).unwrap_or_else(|| "nothing".into()))
    }

    /// Effort goes in one call with the model (`provider/model/<effort>`),
    /// because OpenCode's agent switch republishes the model without its
    /// variant and would otherwise wipe an effort set on its own. Models
    /// without an effort option, and the `default` effort, use plain `select`.
    async fn select_effort(
        c: &Conn,
        provider_session_id: &str,
        model: Option<&str>,
        thinking: &str,
        turn_id: Option<&str>,
    ) -> Result<(), AdapterError> {
        // `model/effort` as the model value is OpenCode's own convention. Every
        // other ACP agent sets its effort option itself (Antigravity's
        // `thought_level`; 22 November 2026: "Unknown model ID: gemini-3.8-flash/high").
        if c.runtime.provider != "opencode" {
            return Self::select(c, provider_session_id, "effort", thinking, "thinking", exec::ERR_EFFORT_MISSING, exec::ERR_EFFORT_REJECTED, turn_id).await;
        }
        let (effort_id, model_id, offered, current_model) = {
            let options = c.config_options.lock().await;
            let effort_id = exec::resolve_option_id(&options, "effort");
            let model_id = exec::resolve_option_id(&options, "model");
            let offered = effort_id
                .as_deref()
                .and_then(|id| exec::config_option(&options, id))
                .map(exec::option_values)
                .unwrap_or_default();
            let current_model = model_id.as_deref().and_then(|id| exec::config_option(&options, id)).and_then(exec::current_value);
            (effort_id, model_id, offered, current_model)
        };
        let base = model.map(str::to_owned).or(current_model);
        let (Some(effort_id), Some(model_id), Some(base)) = (effort_id, model_id, base) else {
            return Self::select(c, provider_session_id, "effort", thinking, "thinking", exec::ERR_EFFORT_MISSING, exec::ERR_EFFORT_REJECTED, turn_id).await;
        };
        if thinking == "default" || !offered.contains(thinking) {
            return Self::select(c, provider_session_id, "effort", thinking, "thinking", exec::ERR_EFFORT_MISSING, exec::ERR_EFFORT_REJECTED, turn_id).await;
        }
        let wire = format!("{base}/{thinking}");
        let mut detail = String::new();
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            let updated = match Self::set_option(c, provider_session_id, &model_id, &wire).await {
                Ok(updated) => updated,
                Err(message) => {
                    detail = message;
                    break;
                }
            };
            let echoed_effort = exec::config_option(&updated, &effort_id).and_then(exec::current_value);
            if echoed_effort.as_deref() == Some(thinking) {
                let echoed_model = exec::config_option(&updated, &model_id).and_then(exec::current_value);
                let mut applied = c.applied.lock().await;
                if echoed_model.is_some() {
                    applied.model = echoed_model;
                }
                applied.effort = echoed_effort;
                return Ok(());
            }
            detail = Self::echo_detail(echoed_effort.as_deref(), thinking);
        }
        let reason = format!("{}: {detail}", exec::ERR_EFFORT_REJECTED);
        Self::fail_setting(c, turn_id, "thinking", json!(thinking), &reason).await;
        Err(AdapterError::Protocol(reason))
    }

    /// `session/new` or `session/load`, then model, then mode, then effort.
    /// A missing option or RPC error returns before the caller can prompt.
    async fn apply_options(
        c: &Conn,
        provider_session_id: &str,
        options: &ExecOptions,
        turn_id: Option<&str>,
    ) -> Result<(), AdapterError> {
        if let Some(reject) = exec::preflight(options) {
            let _ = c
                .events
                .send(AgentEvent::ExecApplied {
                    turn_id: turn_id.unwrap_or("").to_owned(),
                    outcomes: exec::single_outcome(reject, options),
                })
                .await;
            return Err(exec::preflight_error(reject));
        }
        if let Some(instructions) = exec::normalize_instructions(&options.instructions) {
            if c.spawned_instructions.as_deref() != Some(instructions.as_str()) {
                Self::fail_setting(c, turn_id, "instructions", json!(true), exec::ERR_INSTRUCTIONS_FIXED).await;
                return Err(AdapterError::Protocol(exec::ERR_INSTRUCTIONS_FIXED.into()));
            }
        }
        if !options.env.is_empty() && options.env != c.spawned_env {
            Self::fail_setting(c, turn_id, "env", json!(true), exec::ERR_ENV).await;
            return Err(AdapterError::Unsupported(exec::ERR_ENV.into()));
        }
        if let Some(model) = exec::nonempty(&options.model) {
            if c.applied.lock().await.model.as_deref() != Some(model) {
                Self::select(
                    c,
                    provider_session_id,
                    "model",
                    model,
                    "model",
                    exec::ERR_MODEL_MISSING,
                    exec::ERR_MODEL_REJECTED,
                    turn_id,
                )
                .await?;
            }
        }
        let applied_mode = c.applied.lock().await.mode.clone();
        // An agent with no `retinue` mode gets the instructions in the first
        // message of a new session instead (22 November 2026: every Antigravity
        // employee failed to start with "requested mode is not offered").
        let agent_mode = exec::offers_mode(&c.config_options.lock().await, exec::AGENT_NAME);
        if !agent_mode {
            if let Some(instructions) = exec::normalize_instructions(&options.instructions) {
                if c.fresh_session.swap(false, Ordering::AcqRel) {
                    *c.instructions_preamble.lock().await = Some(instructions);
                }
                c.applied.lock().await.instructions_in_prompt = true;
            }
        }
        let wanted_mode = if options.plan_mode {
            Some(exec::PLAN_MODE.to_owned())
        } else if agent_mode && exec::normalize_instructions(&options.instructions).is_some() {
            Some(exec::AGENT_NAME.to_owned())
        } else if matches!(applied_mode.as_deref(), Some(mode) if mode == exec::AGENT_NAME || mode == exec::PLAN_MODE) {
            let default_mode = c.default_mode.lock().await.clone();
            let Some(default_mode) = default_mode else {
                Self::fail_setting(c, turn_id, "instructions", json!(false), exec::ERR_MODE_MISSING).await;
                return Err(AdapterError::Protocol(exec::ERR_MODE_MISSING.into()));
            };
            Some(default_mode)
        } else { None };
        let mut mode_changed = false;
        if let Some(mode) = wanted_mode.filter(|mode| applied_mode.as_deref() != Some(mode.as_str())) {
            mode_changed = true;
            Self::select(
                c,
                provider_session_id,
                "mode",
                &mode,
                if options.plan_mode { "mode" } else { "instructions" },
                exec::ERR_MODE_MISSING,
                exec::ERR_MODE_REJECTED,
                turn_id,
            )
            .await?;
        }
        if let Some(thinking) = exec::nonempty(&options.thinking) {
            if mode_changed || c.applied.lock().await.effort.as_deref() != Some(thinking) {
                Self::select_effort(c, provider_session_id, exec::nonempty(&options.model), thinking, turn_id).await?;
            }
        }
        Ok(())
    }

    async fn emit_turn_evidence(c: &Conn, turn_id: &str, options: &ExecOptions, result: Option<&Value>) {
        let stop = result.and_then(|value| value["stopReason"].as_str());
        let failed = stop != Some("end_turn");
        let seq = c.usage_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let snap = if failed {
            exec::UsageSnap::default()
        } else {
            c.usage.lock().await.clone()
        };
        let report = exec::usage_report(failed, result.unwrap_or(&Value::Null), &snap, seq);
        let _ = c
            .events
            .send(AgentEvent::UsageReport {
                turn_id: turn_id.to_owned(),
                report,
            })
            .await;
        let echoes = c.applied.lock().await.clone();
        let outcomes = exec::turn_outcomes(options, &echoes, stop);
        if !outcomes.is_empty() {
            let _ = c
                .events
                .send(AgentEvent::ExecApplied {
                    turn_id: turn_id.to_owned(),
                    outcomes,
                })
                .await;
        }
    }
}

/// Whether a refused prompt means the agent is still running the previous turn.
fn is_busy_reason(reason: &str) -> bool {
    reason.to_ascii_lowercase().contains("busy")
}

fn opencode_fault(error: &Value) -> Option<&'static str> {
    let message = error["message"].as_str()?;
    let safe_message = error["data"]["safeMessage"].as_str().unwrap_or_default();
    let message = format!("{message} {safe_message}").to_ascii_lowercase().replace(['-', '_'], " ");
    let name = error["data"]["errorName"].as_str().unwrap_or_default();
    if ["catalog not ready", "catalog is not ready", "catalogue not ready", "catalogue is not ready"].iter().any(|text| message.contains(text))
        || name == "ACPCatalogNotReadyError" {
        Some("OpenCode’s model catalogue wasn’t ready")
    } else if message.contains("opencode server is unavailable") || name == "ACPServerUnavailableError"
        || error["code"].as_i64() == Some(503) || message.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|word| word == "503") {
        Some("OpenCode’s server was unavailable")
    } else if message.contains("internal service failure") || name == "ACPServiceFailureError" {
        Some("OpenCode had an internal error")
    } else {
        None
    }
}

fn opencode_startup_fault(raw: &str) -> bool {
    serde_json::from_str(raw).ok().as_ref().and_then(opencode_fault).is_some()
}

/// Only ACP’s public message and named diagnostic fields leave the error object.
pub fn rpc_error_text(raw: &str, opencode: bool) -> Option<String> {
    let error: Value = serde_json::from_str(raw).ok()?;
    let message = error["message"].as_str()?;
    let name = error["data"]["errorName"].as_str().filter(|name| !name.trim().is_empty());
    let service = error["data"]["service"].as_str().filter(|service| !service.trim().is_empty());
    let context = name.into_iter().chain(service).map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join(", ");
    let context = if context.is_empty() { String::new() } else { format!(" ({context})") };
    if let Some(fault) = opencode.then(|| opencode_fault(&error)).flatten() {
        Some(format!("{fault}{context}. This is usually temporary: retry the turn."))
    } else {
        Some(format!("{}{context}", message.split_whitespace().collect::<Vec<_>>().join(" ")))
    }
}

/// What the owner reads for a failed prompt: the provider's own reason, on one line, or the plain
/// fallback. A busy agent gets a plain sentence instead of a bare protocol error. The daemon redacts
/// credentials from this line before it is shown.
fn failed_prompt_message(agent: &str, reason: &str) -> String {
    let one_line = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    let one_line: String = one_line.chars().take(200).collect();
    let failed = format!("{agent} prompt failed");
    if one_line.is_empty() || one_line == failed { return failed; }
    if is_busy_reason(&one_line) {
        return format!("{agent} is still working on the previous message. Wait for it to finish or press Stop, then send this again.");
    }
    format!("{failed}: {one_line}")
}

/// What the owner calls this agent. One adapter runs three of them (R1-10).
fn agent_name(provider: &str) -> &'static str {
    retinue_runtime::provider_display_name(provider)
}

/// The terminal error for a failed `session/prompt`. When an `Error` event was
/// queued for an active turn the event stream owns the turn
/// (`TurnErrorReported`); when there was no active turn nothing was queued, so
/// the daemon must finalize the turn itself (`Protocol`), as it did before
/// recovery existed. Returning `TurnErrorReported` without a queued `Error`
/// would leave the turn stuck in `working`.
fn failed_prompt_terminal(agent: &str, had_active_turn: bool) -> AdapterError {
    let message = format!("{agent} prompt failed");
    if had_active_turn { AdapterError::TurnErrorReported(message) } else { AdapterError::Protocol(message) }
}

/// OpenCode's `question` tool cannot work through Retinue (it needs ACP
/// elicitation) and is denied in the injected config, so its refused or failed
/// card is dropped instead of shown as an error. The call id is remembered so
/// the later updates of the same call are dropped too.
fn hides_question_card(calls: &mut std::collections::HashSet<String>, update: &Value) -> bool {
    let id = update["toolCallId"].as_str().unwrap_or("");
    match update["sessionUpdate"].as_str() {
        Some("tool_call") => {
            let named = |key: &str| update[key].as_str().is_some_and(|value| value.eq_ignore_ascii_case("question"));
            if named("title") || named("name") {
                calls.insert(id.to_owned());
                return true;
            }
            false
        }
        Some("tool_call_update") => calls.contains(id),
        _ => false,
    }
}

/// The one tool whose structured output may name a file: OpenCode's image tool.
const IMAGE_TOOL: &str = "experimental_image_generate";

/// The whole task list a tool call carries: OpenCode's `todowrite` uses `todos`,
/// Antigravity's checklist uses `steps`. `input` is read beside `rawInput`
/// because a provider may put the call's arguments under either key.
fn plan_list(update: &Value) -> Option<Value> {
    ["todos", "steps"].iter().find_map(|key| {
        update["rawInput"].get(*key).or_else(|| update["input"].get(*key)).filter(|list| list.is_array()).cloned()
    })
}

/// Whether a tool name is Antigravity's checklist: `Run update_steps`, which is
/// how `agy` reports the list it keeps (T3 Code's
/// `makeAntigravityUpdateStepsPlans`, `docs/research/antigravity-subagents-2026-12/AntigravityProtocol.ts:646-673`).
/// `agy` never sends an ACP `plan` update, so this call is the provider's own
/// list, and its other updates name the call by id only.
fn is_steps_checklist(name: &str) -> bool {
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    name.ends_with("updatesteps")
}

/// Antigravity's checklist call, remembered by id so a later update that carries
/// only the id is still read. Returns the list this update carries, if any; the
/// call is forgotten when it completes or fails.
fn steps_checklist(calls: &mut std::collections::HashSet<String>, update: &Value) -> Option<Value> {
    let id = update["toolCallId"].as_str().unwrap_or("");
    match update["sessionUpdate"].as_str() {
        Some("tool_call") => {
            let named = |key: &str| update[key].as_str().is_some_and(is_steps_checklist);
            if named("title") || named("name") {
                calls.insert(id.to_owned());
                return plan_list(update);
            }
            None
        }
        Some("tool_call_update") if calls.contains(id) => {
            if matches!(update["status"].as_str(), Some("completed" | "failed")) { calls.remove(id); }
            plan_list(update)
        }
        _ => None,
    }
}

/// What this session has already reported about images.
///
/// OpenCode 2.2.2 names the tool only in the *started* update (`title` is the
/// tool name, `name` is absent) and puts `{path, model, jobID}` in
/// `rawOutput.metadata` of the *finished* one, which carries no name at all. So
/// the call id is remembered when the tool is named, and the finished update is
/// only read for a call that was named.
#[derive(Default)]
struct ImageCalls {
    /// Call ids this session identified as the image tool.
    known: std::collections::HashSet<String>,
    /// Calls whose stem was already reported, so a repeated update reports once.
    reported: std::collections::HashSet<String>,
    /// Calls whose failure was already reported.
    failed: std::collections::HashSet<String>,
    /// Every known call id, in order, so a completion notice can be attached to
    /// its request when there is exactly one candidate.
    ids: Vec<String>,
}

impl ImageCalls {
    fn remember(&mut self, id: &str) {
        if self.known.insert(id.to_owned()) { self.ids.push(id.to_owned()); }
    }
    /// The call a completion notice belongs to. A notice may only finish a call
    /// this session already knows: its own id, or the only call there is. Any
    /// other notice is ignored — it must never create a record or name a file,
    /// and the sweep finds the file on its own.
    fn call_for_notice(&self, job: Option<&str>) -> Option<String> {
        if let Some(job) = job {
            if self.ids.iter().any(|id| id == job) { return Some(job.to_owned()); }
        }
        (self.ids.len() == 1).then(|| self.ids[0].clone())
    }
}

/// Whether this update names OpenCode's image tool. Only the exact tool name
/// counts, and a shell call can never be it: OpenCode takes a shell call's title
/// from the model, so a model could title its own command after the tool. A bot
/// cannot get a file named by printing text either.
fn names_image_tool(u: &Value) -> bool {
    if u["kind"].as_str() == Some("execute") { return false; }
    let exact = |value: Option<&Value>| value.and_then(Value::as_str).is_some_and(|text| text.trim().eq_ignore_ascii_case(IMAGE_TOOL));
    exact(u.get("name"))
        || exact(u.get("toolName"))
        || exact(u.get("title"))
        || exact(u.get("rawInput").and_then(|input| input.get("tool")))
        || exact(u.get("rawInput").and_then(|input| input.get("name")))
        || exact(u.get("_meta").and_then(|meta| meta.get("opencode/tool")))
}

/// The stem from the tool's finished update. Only the real shape counts:
/// `rawOutput.metadata` is the tool's own `{path, model, jobID}`, and a job id
/// beside the path is what makes it that structured output. Nothing is ever
/// parsed out of text, and there is no other key this will read.
fn image_stem(u: &Value) -> Option<String> {
    let meta = u.get("rawOutput")?.get("metadata")?;
    meta.get("jobID").and_then(Value::as_str).filter(|job| !job.is_empty())?;
    meta.get("path").and_then(Value::as_str).map(str::trim).filter(|path| !path.is_empty()).map(str::to_owned)
}

/// The failure of a finished image tool call, as the runtime reports it.
fn image_failure(u: &Value) -> Option<String> {
    if u["status"].as_str() != Some("failed") { return None; }
    let reason = u["rawOutput"]["error"].as_str()
        .or_else(|| u["rawOutput"]["metadata"]["error"].as_str())
        .or_else(|| u["error"].as_str())
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    Some(reason.map(|reason| reason.lines().next().unwrap_or("").chars().take(200).collect())
        .unwrap_or_else(|| "The image request failed.".to_owned()))
}

/// Text a completion notice may carry, from the runtime's own fixed wording.
fn notice_text(description: &str) -> (Option<String>, Option<String>) {
    const SAVED: &str = "Image request finished. Saved image: ";
    const FAILED: &str = "Image request failed for ";
    if let Some(rest) = description.strip_prefix(SAVED) {
        // `<file> (<model>)`: the file is everything before the last " (".
        let file = rest.rsplit_once(" (").map(|(file, _)| file).unwrap_or(rest).trim();
        if std::path::Path::new(file).is_absolute() { return (Some(file.to_owned()), None); }
        return (None, None);
    }
    if let Some(rest) = description.strip_prefix(FAILED) {
        // `<stem>: <reason>`; the stem is a path and is never kept.
        let reason = rest.split_once(": ").map(|(_, reason)| reason).unwrap_or("").trim();
        let reason = if reason.is_empty() { "The image request failed." } else { reason };
        return (None, Some(reason.chars().take(200).collect()));
    }
    (None, None)
}

/// A completion notice, when one arrives. OpenCode's `notice` update carries a
/// title and description only; the structured metadata is on the session part,
/// not on the ACP update. The notice is never required: the daemon's sweep finds
/// the file when no notice arrives.
fn image_notice(u: &Value) -> Option<(Option<String>, Option<String>)> {
    if u["sessionUpdate"].as_str() != Some("notice") || u["title"].as_str() != Some("Image generation") { return None; }
    let meta = u.get("metadata").or_else(|| u.get("_meta"));
    if let Some(meta) = meta.filter(|meta| meta["source"].as_str() == Some(IMAGE_TOOL)) {
        let failed = meta["state"].as_str().is_some_and(|state| matches!(state, "failed" | "error" | "cancelled"));
        let path = meta["path"].as_str().filter(|path| std::path::Path::new(path).is_absolute());
        let failure = failed.then(|| meta["error"].as_str().unwrap_or("The image request failed.").chars().take(200).collect::<String>());
        if let (Some(path), false) = (path, failed) { return Some((Some(path.to_owned()), None)); }
        if failure.is_some() { return Some((None, failure)); }
    }
    let (saved, failure) = notice_text(u["description"].as_str().unwrap_or(""));
    (saved.is_some() || failure.is_some()).then_some((saved, failure))
}

/// Reports a request for an image, and nothing else: the tool row is left as it
/// is, a relative or absent path records nothing, and a notice is used when one
/// arrives. The event carries no image bytes; `inline_base64` is only for
/// providers that return the image itself.
async fn emit_image_request(tx: &SessionEventSink, u: &Value, calls: &tokio::sync::Mutex<ImageCalls>) {
    let mut state = calls.lock().await;
    if let Some((saved, failure)) = image_notice(u) {
        let job = u["metadata"]["jobID"].as_str().or_else(|| u["_meta"]["jobID"].as_str()).map(str::to_owned);
        // No known call means no record: the notice is dropped, not turned into one.
        let Some(tool_call_id) = state.call_for_notice(job.as_deref()) else { return; };
        let _ = tx.enqueue(AgentEvent::ImageRequested { tool_call_id, stem: None, saved_path: saved, inline_base64: None, failure });
        return;
    }
    let Some(tool_call_id) = u["toolCallId"].as_str().filter(|id| !id.is_empty()) else { return; };
    if names_image_tool(u) { state.remember(tool_call_id); }
    // The finished update carries no tool name, so only a call named earlier is read.
    if !state.known.contains(tool_call_id) { return; }
    if let Some(failure) = image_failure(u) {
        if !state.failed.insert(tool_call_id.to_owned()) { return; }
        let _ = tx.enqueue(AgentEvent::ImageRequested { tool_call_id: tool_call_id.to_owned(), stem: None, saved_path: None, inline_base64: None, failure: Some(failure) });
        return;
    }
    if state.reported.contains(tool_call_id) { return; }
    let Some(stem) = image_stem(u) else { return; };
    // A stem that is not absolute records nothing at all.
    if !std::path::Path::new(&stem).is_absolute() { return; }
    state.reported.insert(tool_call_id.to_owned());
    let _ = tx.enqueue(AgentEvent::ImageRequested {
        tool_call_id: tool_call_id.to_owned(),
        stem: Some(stem),
        saved_path: None,
        inline_base64: None,
        failure: None,
    });
}

/// ACP v2's idle `state_update` that ends foreground work with the `error` stop
/// reason. The failure itself is beside it in `error: {code, message}`.
fn is_idle_error_update(update: &Value) -> bool {
    update["sessionUpdate"].as_str() == Some("state_update")
        && update["state"].as_str() == Some("idle")
        && update["stopReason"].as_str() == Some("error")
}

/// What the owner reads for that failure: the agent's own message, on one line,
/// or a plain fallback. Never any provider payload beyond it.
fn turn_error_message(update: &Value) -> String {
    let message = update["error"]["message"]
        .as_str()
        .or_else(|| update["message"].as_str())
        .map(|message| message.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| "The agent reported an error".to_owned());
    message.chars().take(200).collect()
}

async fn emit_update(tx: &SessionEventSink, p: &Value, context_model: Option<String>, provider: &str, checklist: Option<&Value>) {
    let u = &p["update"];
    let kind = u["sessionUpdate"].as_str().unwrap_or("");
    let content = &u["content"];
    let text = content["text"].as_str().unwrap_or("");
    // Antigravity's checklist (issue #15): the call's list is the plan, before
    // the call's own row so the window draws the list and hides the row.
    if let Some(list) = checklist {
        let _ = tx.enqueue(AgentEvent::PlanUpdated { items: plan_items_from_todos(Some(list)) });
    }
    let event = match kind {
        "agent_message_chunk" => Some(AgentEvent::AssistantDelta { text: text.into() }),
        "agent_thought_chunk" => Some(AgentEvent::ThinkingDelta { text: text.into() }),
        "tool_call" => {
            let name = u["name"].as_str().or_else(|| u["title"].as_str()).unwrap_or("");
            let plan_tool = is_plan_tool(name) || checklist.is_some();
            // OpenCode's `todowrite` carries the whole list in its input; when it
            // does, that list is the plan, and its row is marked `plan` rather
            // than shown as a tool.
            if plan_tool {
                if let Some(todos) = u["rawInput"].get("todos").or_else(|| u["input"].get("todos")).filter(|todos| todos.is_array()) {
                    let _ = tx.enqueue(AgentEvent::PlanUpdated { items: plan_items_from_todos(Some(todos)) });
                }
            }
            // Antigravity's sub-agent calls get a row the owner can read: the
            // launch is titled from its role and prompt, and its children group
            // under it. Its management calls become quiet rows instead of
            // "Run manage_subagents".
            let antigravity = (provider == "antigravity").then(|| antigravity_children::tool_row(u)).flatten();
            let (kind, title, raw) = match antigravity {
                Some((kind, title, raw)) if !plan_tool => (kind, title, raw),
                _ => (
                    if plan_tool { "plan".to_owned() } else { u["kind"].as_str().unwrap_or("other").to_owned() },
                    if plan_tool { "Updated the task list".to_owned() } else { tool_activity(u["kind"].as_str().unwrap_or("other"), u, u["title"].as_str().unwrap_or("Tool call")).label },
                    u.clone(),
                ),
            };
            Some(AgentEvent::ToolStarted {
                tool_call_id: u["toolCallId"].as_str().unwrap_or("tool").into(),
                kind,
                title,
                raw,
                parent_tool_call_id: None,
            })
        }
        // The provider's own plan: the whole list each time, so an empty one
        // clears it. `entries` is `[{content, priority, status}]`.
        "plan" => u["entries"].is_array().then(|| AgentEvent::PlanUpdated {
            items: plan_items_from_todos(Some(&u["entries"])),
        }),
        "tool_call_update" => {
            let tool_call_id = u["toolCallId"].as_str().unwrap_or("tool").into();
            if matches!(u["status"].as_str(), Some("completed" | "failed")) {
                Some(AgentEvent::ToolCompleted { tool_call_id, raw: u.clone(), parent_tool_call_id: None })
            } else {
                Some(AgentEvent::ToolUpdated { tool_call_id, raw: u.clone() })
            }
        }
        // OpenCode 2 sends no summary text to a client that did not ask for it; it says
        // here that it compacted. A sub-agent's compaction is not this conversation's.
        "session_info_update" if u["_meta"]["opencode/compaction"]["status"] == "completed" => {
            if !u["_meta"]["opencode/child-session"].is_null() { return; }
            let _ = tx.enqueue(AgentEvent::ContextReset);
            Some(AgentEvent::ContextChanged { reason: ContextChangeReason::Compaction, context_lost: false })
        }
        "session_info_update" => u["title"]
            .as_str()
            .map(|title| AgentEvent::SessionTitle { title: title.to_owned() }),
        "usage_update" => {
            let used = u["used"].as_u64();
            let size = u["size"].as_u64();
            (used.is_some() || size.is_some()).then_some(AgentEvent::ContextUpdated { used, size, model: context_model, estimated: false, categories: Vec::new() })
        }
        "agent_turn_complete" | "current_mode_update" => None,
        _ => None,
    };
    if let Some(event) = event {
        let _ = tx.enqueue(event);
    }
}

/// OpenCode 1 names the child session by its id, OpenCode 2 by an object that holds it.
fn is_child_usage_update(params: &Value) -> bool {
    let child = &params["update"]["_meta"]["opencode/child-session"];
    params["update"]["sessionUpdate"].as_str() == Some("usage_update") && (child.is_string() || child.is_object())
}

fn id_key(id: &Value) -> String {
    id.as_str().map(str::to_owned).unwrap_or_else(|| id.to_string())
}

async fn emit_permission(tx: &SessionEventSink, p: &Value, id: &str) {
    let options = p["options"].as_array().cloned().unwrap_or_default();
    let choices = options
        .iter()
        .filter_map(|option| option["kind"].as_str().or(option["optionId"].as_str()).map(str::to_owned))
        .collect();
    let title = p["toolCall"]["title"]
        .as_str()
        .unwrap_or("Agent permission request")
        .to_owned();
    let _ = tx
        .enqueue(AgentEvent::PermissionRequested {
            provider_request_id: id.into(),
            title,
            detail: p["toolCall"]["rawInput"].as_str().map(str::to_owned),
            choices,
            raw: p.clone(),
        });
}

impl Conn {
    async fn pending_permission_options(&self, id: &str) -> Vec<Value> {
        self.permission_options.lock().await.get(id).cloned().unwrap_or_default()
    }
}

impl SharedProcess {
    async fn shutdown(&self) {
        if self.shutdown_started.swap(true, Ordering::AcqRel) { return; }
        self.intentional_shutdown.store(true, Ordering::Release);
        self.alive.store(false, Ordering::Release);
        // Antigravity's launcher is PyInstaller: its own exit can leave
        // children that hold its DLLs, and after that exit taskkill cannot walk
        // the tree any more. Stop the tree first, while the launcher is still
        // there to be the root, and only then close the pipes.
        if self.provider == "antigravity" {
            let _ = self.process_tree.kill_tree().await;
        }
        self.stdin
            .lock()
            .await
            .close(&mut *self.child.lock().await, &self.process_tree)
            .await;
    }
}

#[async_trait]
impl AgentAdapter for AcpAdapter {
    // `apply_options` selects the agent's model config option before each
    // prompt (836-850), and refuses with ERR_MODEL_MISSING/REJECTED instead of
    // prompting when the agent does not accept it.
    fn model_switch(&self) -> ModelSwitch { ModelSwitch::KeepsSession }
    async fn model_catalog(&self, runtime: &RuntimeSpec) -> Result<ModelCatalog, AdapterError> {
        self.model_catalog_for_version(runtime, None).await
    }

    async fn model_catalog_for_version(&self, runtime: &RuntimeSpec, version: Option<&str>) -> Result<ModelCatalog, AdapterError> {
        let skip_verbose = runtime.provider == "opencode" && !retinue_runtime::opencode_supports_verbose_models(version);
        catalog::fetch_model_catalog(runtime, self.catalog_timeout(), skip_verbose).await
    }

    async fn probe(&self, runtime: &RuntimeSpec) -> Result<ProbeResult, AdapterError> {
        let mut cmd = Command::new(&runtime.executable);
        prepare_command(&mut cmd);
        cmd.args(&runtime.args)
            .args(retinue_runtime::acp_launch_args(&runtime.provider))
            .arg("--help")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| AdapterError::Process(e.to_string()))?;
        let process_tree = ProcessTree::attach(&mut child).map_err(|e| AdapterError::Process(e.to_string()))?;
        let status = tokio::time::timeout(Duration::from_secs(5), child.wait())
            .await
            .map_err(|_| { let _ = process_tree.terminate(); AdapterError::Process("ACP probe timed out".into()) })?
            .map_err(|e| AdapterError::Process(e.to_string()))?;
        if !status.success() {
            return Err(AdapterError::Unsupported("OpenCode ACP is unavailable".into()));
        }
        Ok(ProbeResult {
            provider: runtime.provider.clone(),
            version: None,
            protocol: "acp-v1".into(),
            authenticated: None,
            capabilities: AgentCapabilities {
                resume: false,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }

    async fn new_session(
        &self,
        runtime: &RuntimeSpec,
        req: NewSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError> {
        if let Some(reject) = exec::preflight(&req.exec_options) {
            let _ = events
                .send(AgentEvent::ExecApplied {
                    turn_id: String::new(),
                    outcomes: exec::single_outcome(reject, &req.exec_options),
                })
                .await;
            return Err(exec::preflight_error(reject));
        }
        let c = self
            .spawn(runtime, &req.project_path, events, &req.session_id, &req.exec_options)
            .await?;
        c.fresh_session.store(true, Ordering::Release);
        let setup = async {
            let can_resume = Self::ensure_initialized(&c).await?;
            c.can_resume.store(can_resume, Ordering::Release);
            let result = Self::request(
                &c,
                "session/new",
                json!({"cwd": req.project_path, "mcpServers": exec::acp_mcp_servers(&req.exec_options.mcp_servers)}),
            )
            .await?;
            let provider_id = result["sessionId"]
                .as_str()
                .ok_or_else(|| AdapterError::Protocol("session/new returned no sessionId".into()))?
                .to_owned();
            *c.session_id.lock().await = Some(provider_id.clone());
            c.process.routes.lock().await.insert(provider_id.clone(), Arc::downgrade(&c));
            let config_options = exec::options_from_result(&result);
            *c.default_mode.lock().await = exec::default_provider_mode(&config_options);
            *c.config_options.lock().await = config_options;
            Self::apply_options(&c, &provider_id, &req.exec_options, None).await?;
            Ok::<String, AdapterError>(provider_id)
        }
        .await;
        let provider_id = match setup {
            Ok(provider_id) => provider_id,
            Err(error) => {
                if let Some(provider_id) = c.session_id.lock().await.take() {
                    c.process.routes.lock().await.remove(&provider_id);
                }
                self.abandon_setup(&c).await;
                return Err(error);
            }
        };
        let resume = c.can_resume.load(Ordering::Relaxed);
        self.sessions.lock().await.insert(req.session_id.clone(), c);
        Ok(SessionHandle {
            session_id: req.session_id,
            provider_session_id: provider_id,
            capabilities: AgentCapabilities {
                resume,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }

    async fn resume_session(
        &self,
        runtime: &RuntimeSpec,
        req: ResumeSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError> {
        if let Some(reject) = exec::preflight(&req.exec_options) {
            let _ = events
                .send(AgentEvent::ExecApplied {
                    turn_id: String::new(),
                    outcomes: exec::single_outcome(reject, &req.exec_options),
                })
                .await;
            return Err(exec::preflight_error(reject));
        }
        let c = self
            .spawn(runtime, &req.project_path, events, &req.session_id, &req.exec_options)
            .await?;
        let setup = async {
            if !Self::ensure_initialized(&c).await? {
                return Err(AdapterError::Unsupported("ACP agent did not advertise loadSession".into()));
            }
            c.can_resume.store(true, Ordering::Relaxed);
            // The route must exist before `session/load`: the agent replays the
            // conversation's history as `session/update` notifications while
            // answering that call, and an unknown session id would drop them.
            *c.session_id.lock().await = Some(req.provider_session_id.clone());
            c.process.routes.lock().await.insert(req.provider_session_id.clone(), Arc::downgrade(&c));
            c.loading_history.store(true, Ordering::Release);
            let loaded = Self::request(
                &c,
                "session/load",
                json!({"sessionId": req.provider_session_id, "cwd": req.project_path, "mcpServers": exec::acp_mcp_servers(&req.exec_options.mcp_servers)}),
            )
            .await;
            c.loading_history.store(false, Ordering::Release);
            let result = loaded.map_err(|error| match error {
                AdapterError::Protocol(message) if resume_rejected_evidence(&message) => {
                    AdapterError::ResumeRejected
                }
                // A load that never came up (the agent failed to initialize or
                // the call timed out) cannot be resumed either: report it so the
                // caller can start a fresh session instead of failing the turn.
                AdapterError::Process(message) => AdapterError::ResumeFailed(message),
                AdapterError::Timeout => {
                    AdapterError::ResumeFailed("session/load timed out".into())
                }
                AdapterError::StepTimedOut(step) => AdapterError::ResumeFailed(format!("{step} timed out")),
                other => other,
            })?;
            c.history_loaded.store(true, Ordering::Release);
            let config_options = exec::options_from_result(&result);
            *c.default_mode.lock().await = exec::default_provider_mode(&config_options);
            *c.config_options.lock().await = config_options;
            Self::apply_options(&c, &req.provider_session_id, &req.exec_options, None).await?;
            Ok::<(), AdapterError>(())
        }
        .await;
        if let Err(error) = setup {
            if let Some(provider_id) = c.session_id.lock().await.take() {
                c.process.routes.lock().await.remove(&provider_id);
            }
            self.abandon_setup(&c).await;
            return Err(error);
        }
        self.sessions.lock().await.insert(req.session_id.clone(), c);
        Ok(SessionHandle {
            session_id: req.session_id,
            provider_session_id: req.provider_session_id,
            capabilities: AgentCapabilities {
                resume: true,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }

    async fn prompt(&self, handle: &SessionHandle, req: PromptRequest) -> Result<(), AdapterError> {
        match self.prompt_once(handle, req.clone()).await {
            Err(AdapterError::ResumeRejected) => {}
            other => return other,
        }
        if self.reopen_lost_session(&handle.session_id, true).await? {
            match self.prompt_once(handle, req).await {
                Err(AdapterError::ResumeRejected) => {}
                other => return other,
            }
            // It loaded and still refused the prompt: only a new session is left.
            self.reopen_lost_session(&handle.session_id, false).await?;
        }
        // A new session is ready and holds no history. The daemon owns the
        // record of the conversation, so it sends the message again with a recap.
        Err(AdapterError::ResumeRejected)
    }
    /// Mid-turn steering through OpenCode's interim `_session/steering`
    /// extension: its `initialize` response advertises
    /// `_meta.steering.supported`, and the text joins the running turn at its
    /// next step. Every other ACP agent omits the advertisement and keeps the
    /// trait's `Unsupported`.
    async fn steer(&self, handle: &SessionHandle, req: SteerRequest) -> Result<SteerOutcome, AdapterError> {
        let c = self
            .sessions
            .lock()
            .await
            .get(&handle.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("ACP session missing".into()))?;
        // A process that went away took the turn with it. That is the same
        // answer as a finished turn: the caller queues the text instead of
        // losing it.
        if c.detached.load(Ordering::Acquire) || !c.process.alive.load(Ordering::Acquire) {
            return Ok(SteerOutcome::Stale);
        }
        if !c.process.steering.load(Ordering::Acquire) {
            return Err(AdapterError::Unsupported("This coding agent cannot add a message to a running turn.".into()));
        }
        if req.text.trim().is_empty() {
            return Err(AdapterError::Unsupported("A steering message needs text.".into()));
        }
        // The agent itself answers `promptRequired` when its turn has ended. A
        // turn this adapter no longer holds is stale for the same reason and
        // the request is not sent at all.
        if c.active_turn_id.lock().await.as_deref() != Some(req.turn_id.as_str()) {
            return Ok(SteerOutcome::Stale);
        }
        let provider_id = c.session_id.lock().await.clone().ok_or_else(|| AdapterError::Process("ACP session has no provider session id".into()))?;
        let result = Self::request(
            &c,
            "_session/steering",
            json!({"sessionId": provider_id, "prompt": [{"type": "text", "text": req.text}]}),
        )
        .await?;
        steer_outcome(result["outcome"].as_str())
    }

    async fn diagnostic(&self, session_id: &str) -> Option<AgentDiagnostic> {
        // T4 (10 December 2026): the last stdout line that was not JSON is the
        // only evidence an ACP CLI that went quiet was printing a failure.
        let conn = self.sessions.lock().await.get(session_id).cloned()?;
        let process = &conn.process;
        let unparsed_tail = process.unparsed_tail.lock().await.clone();
        Some(AgentDiagnostic {
            process_running: Some(process.alive.load(Ordering::Acquire)),
            unparsed_lines: process.unparsed_lines.load(Ordering::Relaxed),
            unparsed_tail: (!unparsed_tail.trim().is_empty()).then_some(unparsed_tail),
            ..AgentDiagnostic::default()
        })
    }

    async fn process_id(&self, session_id: &str) -> Option<u32> {
        // Lane 7 (preview): the shared ACP process serving this conversation. It
        // can serve several conversations at once, so the daemon attributes an
        // ambiguous pid to none of them.
        let conn = self.sessions.lock().await.get(session_id).cloned()?;
        let mut child = conn.process.child.lock().await;
        match child.try_wait() {
            Ok(Some(_)) => None,
            _ => child.id(),
        }
    }

    /// A wedged process is never reused: this conversation's connection is
    /// detached and its process retired, so the next prompt or retry starts a
    /// fresh one and continues through `session/load`. A process another
    /// conversation is still working on stays alive.
    async fn mark_stale(&self, session_id: &str) {
        let Some(c) = self.sessions.lock().await.get(session_id).cloned() else { return };
        c.stale.store(true, Ordering::Release);
        c.process.retired.store(true, Ordering::Release);
        if c.active_turn_id.lock().await.is_none() {
            let _ = self.detach_route(&c, None, true).await;
        }
    }

    async fn last_user_message_recorded(&self, handle: &SessionHandle, text: &str) -> Result<Option<bool>, AdapterError> {
        let Some(c) = self.sessions.lock().await.get(&handle.session_id).cloned() else { return Ok(None) };
        if !c.history_loaded.load(Ordering::Acquire) { return Ok(None); }
        let messages = c.loaded_user_messages.lock().unwrap().clone();
        Ok(history_verdict(&messages, text))
    }

    async fn cancel(&self, handle: &SessionHandle) -> Result<(), AdapterError> {
        let c = self
            .sessions
            .lock()
            .await
            .get(&handle.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("ACP session missing".into()))?;
        // A turn held open for Antigravity's children reads this and ends within
        // a quarter second, instead of the cancel timing out and killing the
        // process under a working child.
        c.stop_requested.store(true, Ordering::Release);
        let provider_id = c.session_id.lock().await.clone().unwrap_or_else(|| handle.provider_session_id.clone());
        let requests = std::mem::take(&mut *c.incoming.lock().await);
        for (key, id) in requests {
            let response = json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}});
            let mut bytes = serde_json::to_vec(&response).map_err(|e| AdapterError::Protocol(e.to_string()))?;
            bytes.push(b'\n');
            if c.process.stdin.lock().await.write(&bytes).await.is_err() {
                self.detach_timed_out_cancel(&c, &provider_id).await;
                return Ok(());
            }
            c.permission_options.lock().await.remove(&key);
        }
        let cancelled = tokio::time::timeout(
            Duration::from_secs(2),
            Self::notify(&c, "session/cancel", json!({"sessionId": provider_id})),
        ).await;
        if !matches!(cancelled, Ok(Ok(()))) {
            self.detach_timed_out_cancel(&c, &provider_id).await;
            return Ok(());
        }
        let completed = tokio::time::timeout(Duration::from_secs(2), async {
            while !c.turn_completed.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }).await;
        if completed.is_err() {
            self.detach_timed_out_cancel(&c, &provider_id).await;
            return Ok(());
        }
        c.process.active_turns.lock().await.remove(&provider_id);
        Ok(())
    }

    async fn reply_permission(&self, id: &str, choice: &str) -> Result<(), AdapterError> {
        let all = self.sessions.lock().await.values().cloned().collect::<Vec<_>>();
        for c in all {
            let mut incoming = c.incoming.lock().await;
            if let Some(rid) = incoming.get(id).cloned() {
                let option = c.pending_permission_options(id).await;
                let option_id = option
                    .iter()
                    .find(|candidate| {
                        candidate["kind"].as_str() == Some(choice) || candidate["optionId"].as_str() == Some(choice)
                    })
                    .and_then(|candidate| candidate["optionId"].as_str())
                    .ok_or_else(|| AdapterError::Unsupported("permission choice is not supported by ACP agent".into()))?;
                let result = json!({"outcome":{"outcome":"selected","optionId":option_id}});
                let msg = json!({"jsonrpc":"2.0","id":rid,"result":result});
                let mut bytes = serde_json::to_vec(&msg).map_err(|e| AdapterError::Protocol(e.to_string()))?;
                bytes.push(b'\n');
                c.process.stdin
                    .lock()
                    .await
                    .write(&bytes)
                    .await
                    .map_err(|e| AdapterError::Process(e.to_string()))?;
                incoming.remove(id);
                drop(incoming);
                c.permission_options.lock().await.remove(id);
                return Ok(());
            }
        }
        Err(AdapterError::RequestGone("ACP permission request not found".into()))
    }

    async fn close_session(&self, handle: &SessionHandle) -> Result<(), AdapterError> {
        // The connection is taken out of the map before anything is awaited: a
        // wedged process's shutdown must not hold the conversation map while
        // every other conversation's prompt waits on it.
        let closing = self.sessions.lock().await.remove(&handle.session_id);
        if let Some(c) = closing {
            let stale = c.stale.load(Ordering::Acquire);
            let provider_id = c.session_id.lock().await.clone().unwrap_or_else(|| handle.provider_session_id.clone());
            if c.process.alive.load(Ordering::Acquire) {
                // Closing a conversation whose turn is still running (the watchdog does this when it gives
                // up on a quiet turn) must stop that turn first, or OpenCode keeps working on it unseen.
                if c.active_turn_id.lock().await.is_some() || c.process.active_turns.lock().await.contains(&provider_id) {
                    Self::stop_provider_turn(&c, &provider_id).await;
                }
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    Self::request(&c, "session/close", json!({"sessionId": provider_id})),
                )
                .await;
            }
            // A stale connection's wedged process is replaced rather than
            // reused, so it is shut down as soon as its last session leaves.
            let became_idle = self.detach_route(&c, Some(&provider_id), stale).await;
            if became_idle && !stale { self.schedule_idle_shutdown(&c).await; }
        }
        Ok(())
    }

    async fn shutdown(&self) {
        let processes = {
            let mut map = self.processes.lock().await;
            std::mem::take(&mut *map)
        };
        for process in processes.into_values() {
            process.shutdown().await;
        }
    }
}

/// What `_session/steering` answered. `injected` means the text joined the
/// running turn; `promptRequired` means the agent's turn had already ended, so
/// the caller queues the text rather than dropping it. Anything else is a
/// protocol error, never a silent success.
fn steer_outcome(outcome: Option<&str>) -> Result<SteerOutcome, AdapterError> {
    match outcome {
        Some("injected") => Ok(SteerOutcome::Accepted),
        Some("promptRequired") => Ok(SteerOutcome::Stale),
        other => Err(AdapterError::Protocol(format!(
            "the agent answered steering with {}",
            other.map(|value| format!("\"{value}\"")).unwrap_or_else(|| "no outcome".into())
        ))),
    }
}

fn resume_rejected_evidence(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    // OpenCode 2 ties a session to its folder, and answers a load from any other
    // with "session ses_x does not belong to cwd". A conversation moves folder when
    // its task copy is merged, and it carries on in a fresh session.
    (message.contains("session") || message.contains("resume"))
        && [
            "not found", "expired", "does not exist", "unknown id", "unknown session", "not loaded",
            "does not belong to cwd", "is archived", "has been archived", "was archived",
        ]
            .iter()
            .any(|evidence| message.contains(evidence))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_grok_no_longer_has_loaded_counts_as_a_rejected_resume() {
        assert!(resume_rejected_evidence("unknown session id 7f3 is not loaded in this process; call session/load or session/resume first"));
    }

    #[test]
    fn an_archived_stored_session_counts_as_a_rejected_resume() {
        assert!(resume_rejected_evidence("session ses_1 is archived. Restore it before resuming."));
        assert!(!resume_rejected_evidence("the session archive contains three files"));
    }

    #[test]
    fn a_session_from_another_folder_counts_as_a_rejected_resume() {
        assert!(resume_rejected_evidence(r#"{"code":-32602,"message":"Invalid params: session ses_e6 does not belong to cwd: C:\\b"}"#));
        assert!(!resume_rejected_evidence(r#"{"code":-32602,"message":"Invalid params: cwd must be absolute"}"#));
    }

    /// A replayed history answers "present" or "absent" only when it carried at
    /// least one user message; an empty replay is "cannot tell", never "absent".
    /// Text too short to be evidence is also "cannot tell".
    #[test]
    fn replayed_user_history_resolves_delivery_only_when_it_has_history() {
        let history = vec!["Please fix the failing test".to_owned(), "Now use auto mode".to_owned()];
        assert_eq!(history_verdict(&history, "Now use auto mode"), Some(true));
        assert_eq!(history_verdict(&history, "A message that never arrived"), Some(false));
        assert_eq!(history_verdict(&[], "A message that never arrived"), None);
        assert_eq!(history_verdict(&history, "  "), None);
        // Short text sits inside half a conversation; it is never proof either way.
        assert_eq!(history_verdict(&history, "ok"), None);
        // The prompt the daemon sent may carry context after the owner's text.
        let wrapped = vec!["hello there\n\n<retinue_context>notes</retinue_context>".to_owned()];
        assert_eq!(history_verdict(&wrapped, "hello there"), Some(true));
        // A provider that re-wrapped the replayed text still matches, so a
        // message the agent already has is never sent a second time.
        let rewrapped = vec!["hello   there\nand more".to_owned()];
        assert_eq!(history_verdict(&rewrapped, "hello there"), Some(true));
    }

    /// OpenCode's `_session/steering` answer decides the caller's next step: an
    /// injected text joined the turn, a `promptRequired` turn had already ended
    /// (the daemon queues the text), and an unknown shape is never success.
    #[test]
    fn a_steering_answer_maps_to_accepted_stale_or_a_protocol_error() {
        assert_eq!(steer_outcome(Some("injected")).unwrap(), SteerOutcome::Accepted);
        assert_eq!(steer_outcome(Some("promptRequired")).unwrap(), SteerOutcome::Stale);
        assert!(matches!(steer_outcome(None), Err(AdapterError::Protocol(_))));
        assert!(matches!(steer_outcome(Some("queued")), Err(AdapterError::Protocol(_))));
    }

    #[test]
    fn question_tool_cards_are_hidden_with_their_updates() {
        let mut calls = std::collections::HashSet::new();
        assert!(hides_question_card(&mut calls, &json!({"sessionUpdate":"tool_call","toolCallId":"q1","name":"question","title":"question"})));
        assert!(hides_question_card(&mut calls, &json!({"sessionUpdate":"tool_call_update","toolCallId":"q1","status":"failed"})));
        assert!(!hides_question_card(&mut calls, &json!({"sessionUpdate":"tool_call","toolCallId":"r1","name":"read","title":"read"})));
        assert!(!hides_question_card(&mut calls, &json!({"sessionUpdate":"tool_call_update","toolCallId":"r1","status":"completed"})));
    }

    #[tokio::test]
    async fn images_are_encoded_as_acp_content_blocks_without_exposing_a_local_path() {
        let path = std::env::temp_dir().join(format!("acp-image-{}.png", uuid::Uuid::new_v4()));
        tokio::fs::write(&path, [137,80,78,71]).await.unwrap();
        let req = PromptRequest { turn_id:"image-test".into(), text:"Describe this".into(), exec_options:ExecOptions::default(), attachments:vec![PromptAttachment { path:path.clone(), name:"screenshot.png".into(), media_type:"image/png".into() }] };
        let content = image_prompt_content(&req).await.unwrap();
        assert_eq!(content, vec![json!({"type":"text","text":"Describe this"}), json!({"type":"image","mimeType":"image/png","data":"iVBORw=="})]);
        assert!(!serde_json::to_string(&content).unwrap().contains(path.to_str().unwrap()));
        tokio::fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    async fn activity_titles_include_the_tool_target() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        for (kind, input, expected) in [
            ("read", json!({"path":"README.md"}), "Read README.md"),
            ("execute", json!({"command":"cargo test\necho complete"}), "Ran cargo test"),
        ] {
            emit_update(&sink, &json!({"update":{"sessionUpdate":"tool_call","toolCallId":"tool","kind":kind,"title":kind,"rawInput":input}}), None, "opencode", None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { title, .. }) if title == expected), "{kind}");
        }
    }

    /// OpenCode reports its task list twice over: as an ACP `plan` update, and
    /// through its `todowrite` tool call. Both reach the daemon as one normalized
    /// list, and the tool row is marked `plan` so the window can hide it.
    #[tokio::test]
    async fn the_acp_plan_update_and_the_todowrite_tool_both_become_the_task_list() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let plan = json!({"update":{"sessionUpdate":"plan","entries":[
            {"content":"Read the parser","priority":"high","status":"completed"},
            {"content":"Fix the float totals","priority":"medium","status":"in_progress"},
            {"content":"Run the suite","priority":"low","status":"pending"}
        ]}});
        emit_update(&sink, &plan, None, "opencode", None).await;
        match rx.recv().await {
            Some(AgentEvent::PlanUpdated { items }) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[1], PlanItem { text: "Fix the float totals".into(), status: PlanItemStatus::InProgress });
                assert_eq!(items[0].status, PlanItemStatus::Completed);
            }
            _ => panic!("the plan update was expected"),
        }
        // An empty plan clears the list rather than being ignored.
        emit_update(&sink, &json!({"update":{"sessionUpdate":"plan","entries":[]}}), None, "opencode", None).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::PlanUpdated { items }) if items.is_empty()));
        // The tool call alone still gives the list, and its row is a plan row.
        let call = json!({"update":{"sessionUpdate":"tool_call","toolCallId":"todo-1","status":"in_progress","kind":"other","title":"todowrite","rawInput":{"todos":[
            {"content":"Write the fix","status":"in_progress"},
            {"content":"Run the suite","status":"pending"}
        ]}}});
        emit_update(&sink, &call, None, "opencode", None).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::PlanUpdated { items }) if items.len() == 2));
        assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, title, .. }) if kind == "plan" && title == "Updated the task list"));
        // 3 December 2026: Retinue's own `update_todos` reaches an ACP agent under
        // the MCP server's name. Its row is the plan row too, and it emits no
        // second list, because the daemon already wrote the plan for that call.
        let ours = json!({"update":{"sessionUpdate":"tool_call","toolCallId":"todo-2","status":"in_progress","kind":"other","title":"retinue_update_todos","rawInput":{"items":[{"text":"Write the fix","status":"in_progress"}]}}});
        emit_update(&sink, &ours, None, "opencode", None).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, title, .. }) if kind == "plan" && title == "Updated the task list"));
        assert!(rx.try_recv().is_err(), "Retinue's own tool adds no second list");
    }

    /// Issue #15 (8 December 2026, revised 13 December): Antigravity and Grok
    /// Build speak ACP through this same adapter. Whatever the CLI reports — an
    /// ACP `plan` update, its own checklist (the next test) or Retinue's
    /// `update_todos` — the bot keeps one list, and its row is the plan row.
    #[tokio::test]
    async fn the_table_providers_share_the_generic_plan_mapping() {
        for provider in ["antigravity", "grok"] {
            let (tx, mut rx) = tokio::sync::mpsc::channel(8);
            let sink = SessionEventSink::new(tx);
            emit_update(&sink, &json!({"update":{"sessionUpdate":"plan","entries":[{"content":"Scan the repo","priority":"high","status":"pending"}]}}), None, provider, None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::PlanUpdated { items }) if items.len() == 1 && items[0].text == "Scan the repo"), "{provider}");
            emit_update(&sink, &json!({"update":{"sessionUpdate":"tool_call","toolCallId":"t","status":"in_progress","kind":"other","title":"retinue_update_todos","rawInput":{"items":[{"text":"Write the fix","status":"in_progress"}]}}}), None, provider, None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, title, .. }) if kind == "plan" && title == "Updated the task list"), "{provider}");
        }
    }

    /// Issue #15: `agy` reports its checklist only as a tool call titled
    /// `Run update_steps` whose `rawInput.steps` holds `{title, status: "done"}`
    /// (T3 Code's `makeAntigravityUpdateStepsPlans`, read in
    /// `docs/research/antigravity-subagents-2026-12/AntigravityProtocol.ts:621-672`).
    /// It is the task list, the call is the plan row, and a later update that
    /// names the call by id alone still replaces the list. Grok Build has no such
    /// call, so the same payload from it is an ordinary tool row.
    #[tokio::test]
    async fn antigravitys_own_checklist_call_becomes_the_task_list() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let mut calls = std::collections::HashSet::new();
        let started = json!({"sessionUpdate":"tool_call","toolCallId":"steps-1","status":"in_progress","kind":"other","title":"Run update_steps","rawInput":{"steps":[
            {"title":"Read the parser","status":"done"},
            {"title":"Fix the totals","status":"pending"}
        ]}});
        let list = steps_checklist(&mut calls, &started).expect("the call carries the list");
        emit_update(&sink, &json!({"update": started}), None, "antigravity", Some(&list)).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::PlanUpdated { items }) if items[0].text == "Read the parser" && items[0].status == PlanItemStatus::Completed && items[1].status == PlanItemStatus::Pending));
        assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, .. }) if kind == "plan"), "the checklist is not a second tool row");
        // The call's later update names it by id: the list it carries still lands.
        let later = json!({"sessionUpdate":"tool_call_update","toolCallId":"steps-1","status":"in_progress","rawInput":{"steps":[
            {"title":"Read the parser","status":"done"},
            {"title":"Fix the totals","status":"done"}
        ]}});
        let list = steps_checklist(&mut calls, &later).expect("a known call keeps its list");
        emit_update(&sink, &json!({"update": later}), None, "antigravity", Some(&list)).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::PlanUpdated { items }) if items[1].status == PlanItemStatus::Completed));
        // The call is forgotten when it finishes, so a late update is not read.
        let finished = json!({"sessionUpdate":"tool_call_update","toolCallId":"steps-1","status":"completed"});
        assert!(steps_checklist(&mut calls, &finished).is_none());
        assert!(steps_checklist(&mut calls, &later).is_none(), "a finished call is not read again");
        // An unknown tool with a `steps` list is no plan at all.
        let other = json!({"sessionUpdate":"tool_call","toolCallId":"x","status":"in_progress","kind":"other","title":"run_build","rawInput":{"steps":[{"title":"Build","status":"done"}]}});
        assert!(steps_checklist(&mut calls, &other).is_none());
        assert!(calls.is_empty());
    }

    /// The image tool's finished update carries `rawOutput.metadata.path` (the
    /// stem, without an extension) and no tool name; the name arrives once, in
    /// the started update. The same call is reported once.
    #[tokio::test]
    async fn an_image_tool_update_reports_its_stem_once() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let stem = std::env::temp_dir().join("retinue-image-test").to_string_lossy().into_owned();
        let started = json!({"sessionUpdate":"tool_call","toolCallId":"img-1","status":"in_progress","kind":"other","title":"experimental_image_generate","locations":[],"rawInput":{"prompt":"a cat"}});
        emit_image_request(&sink, &started, &calls).await;
        assert!(rx.try_recv().is_err(), "a started call has no path yet");
        let finished = json!({"sessionUpdate":"tool_call_update","toolCallId":"img-1","status":"completed","locations":[],"content":[{"type":"content","content":{"type":"text","text":"Image job started."}}],"rawOutput":{"metadata":{"path":stem,"model":"provider/model","jobID":"job-1"}}});
        emit_image_request(&sink, &finished, &calls).await;
        let Some(AgentEvent::ImageRequested { tool_call_id, stem: reported, saved_path, inline_base64, failure }) = rx.recv().await else { panic!("an image request was expected") };
        assert_eq!(tool_call_id, "img-1");
        assert_eq!(reported.as_deref(), Some(stem.as_str()));
        assert!(saved_path.is_none() && inline_base64.is_none() && failure.is_none());
        emit_image_request(&sink, &finished, &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// Only that tool's structured output counts: a tool that merely mentions a
    /// saved image in its text, or names a path in its own output, does not.
    #[tokio::test]
    async fn only_the_image_tool_can_name_an_image() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let absolute = std::env::temp_dir().join("retinue-not-an-image.png").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"cmd-1","status":"in_progress","kind":"execute","title":"Ran a command"}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"cmd-1","status":"completed","content":[{"type":"content","content":{"type":"text","text":format!("Saved image: {absolute}")}}]}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"read-1","status":"in_progress","kind":"read","title":"read"}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"read-1","status":"completed","rawOutput":{"metadata":{"path":absolute}}}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A finished update for a call id that was never named as the image tool
    /// records nothing, even though it carries a structured path.
    #[tokio::test]
    async fn a_finished_update_for_an_unnamed_call_records_nothing() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let stem = std::env::temp_dir().join("retinue-unnamed").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"other-9","status":"completed","rawOutput":{"metadata":{"path":stem,"model":"m","jobID":"j"}}}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"other-9","status":"completed","rawOutput":{"path":stem}}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A shell call's title comes from the model, so a command titled after the
    /// image tool must never name a file — not even with JSON in its output.
    #[tokio::test]
    async fn a_shell_call_titled_like_the_image_tool_names_nothing() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let stem = std::env::temp_dir().join("retinue-shell-claim").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"sh-1","status":"in_progress","kind":"execute","title":"experimental_image_generate","rawInput":{"command":"echo hi"}}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"sh-1","status":"completed","kind":"execute","title":"experimental_image_generate","content":[{"type":"content","content":{"type":"text","text":format!(r#"{{"path":"{stem}"}}"#)}}],"rawOutput":{"metadata":{"path":stem,"jobID":"j-1"}}}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A notice may only finish a call this session already knows; alone, it
    /// records nothing and names no file.
    #[tokio::test]
    async fn a_notice_with_no_known_call_records_nothing() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let file = std::env::temp_dir().join("retinue-orphan.png").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"notice","severity":"info","title":"Image generation","description":format!("Image request finished. Saved image: {file} (provider/model).")}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"notice","severity":"error","title":"Image generation","description":"Image request failed for /tmp/x: nope"}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A stem that is not absolute records nothing at all.
    #[tokio::test]
    async fn a_relative_image_stem_records_nothing() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"img-2","status":"in_progress","title":"experimental_image_generate"}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"img-2","status":"completed","rawOutput":{"metadata":{"path":"images/out"}}}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A failed image names its reason, from the error the runtime put in the
    /// structured output.
    #[tokio::test]
    async fn a_failed_image_tool_update_reports_the_reason() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"img-3","status":"in_progress","title":"experimental_image_generate"}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"img-3","status":"failed","title":"experimental_image_generate","rawOutput":{"metadata":{},"error":"No image model is available.\ntry later"}}), &calls).await;
        let Some(AgentEvent::ImageRequested { failure, stem, .. }) = rx.recv().await else { panic!("a failed image was expected") };
        assert_eq!(failure.as_deref(), Some("No image model is available."));
        assert!(stem.is_none());
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"img-3","status":"failed","rawOutput":{"error":"No image model is available."}}), &calls).await;
        assert!(rx.try_recv().is_err());
    }

    /// A completion notice, when one arrives, gives the exact file or the reason;
    /// it is attached to the only request this session reported.
    #[tokio::test]
    async fn an_image_completion_notice_names_the_exact_file_or_the_failure() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let sink = SessionEventSink::new(tx);
        let calls = tokio::sync::Mutex::new(ImageCalls::default());
        let stem = std::env::temp_dir().join("retinue-notice").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call","toolCallId":"img-4","status":"in_progress","title":"experimental_image_generate"}), &calls).await;
        emit_image_request(&sink, &json!({"sessionUpdate":"tool_call_update","toolCallId":"img-4","status":"completed","rawOutput":{"metadata":{"path":stem,"model":"provider/model","jobID":"job-9"}}}), &calls).await;
        let _ = rx.recv().await;
        let file = std::env::temp_dir().join("retinue-notice.png").to_string_lossy().into_owned();
        emit_image_request(&sink, &json!({"sessionUpdate":"notice","severity":"info","title":"Image generation","description":format!("Image request finished. Saved image: {file} (provider/model).")}), &calls).await;
        let Some(AgentEvent::ImageRequested { tool_call_id, saved_path, failure, .. }) = rx.recv().await else { panic!("a finished image was expected") };
        assert_eq!(tool_call_id, "img-4");
        assert_eq!(saved_path.as_deref(), Some(file.as_str()));
        assert!(failure.is_none());
        emit_image_request(&sink, &json!({"sessionUpdate":"notice","severity":"error","title":"Image generation","description":"Image request failed for something: quota exhausted"}), &calls).await;
        let Some(AgentEvent::ImageRequested { failure, .. }) = rx.recv().await else { panic!("a failed image was expected") };
        assert_eq!(failure.as_deref(), Some("quota exhausted"));
    }

    /// A failed prompt with no active turn queues no `Error` event, so the
    /// adapter must not claim the stream owns the turn: it returns `Protocol`
    /// and lets the daemon finalize it. With an active turn the queued `Error`
    /// makes the stream the terminal owner, so it returns `TurnErrorReported`.
    #[test]
    fn a_failed_prompt_without_an_active_turn_is_a_protocol_error() {
        assert!(
            matches!(failed_prompt_terminal("OpenCode", false), AdapterError::Protocol(_)),
            "no Error event was queued, so the daemon finalizes the turn"
        );
        assert!(
            matches!(failed_prompt_terminal("OpenCode", true), AdapterError::TurnErrorReported(_)),
            "the queued Error event owns the turn"
        );
    }

    #[test]
    fn a_prompt_has_no_timer_and_a_start_up_step_gets_two_minutes() {
        assert_eq!(AcpAdapter::request_timeout("session/prompt"), None);
        // The loaded-machine failure of 12 December 2026 was `session/new` at
        // 20 s while a hand-run OpenCode needed 23 s. Start-up steps wait longer.
        assert_eq!(AcpAdapter::request_timeout("initialize"), Some(Duration::from_secs(120)));
        assert_eq!(AcpAdapter::request_timeout("session/new"), Some(Duration::from_secs(120)));
        assert_eq!(AcpAdapter::request_timeout("session/load"), Some(Duration::from_secs(120)));
        assert_eq!(AcpAdapter::request_timeout("session/set_config_option"), Some(Duration::from_secs(120)));
        assert_eq!(AcpAdapter::request_timeout("session/cancel"), Some(Duration::from_secs(20)));
        TEST_REQUEST_TIMEOUT_MS.store(300, Ordering::Relaxed);
        let (prompt, other) = (AcpAdapter::request_timeout("session/prompt"), AcpAdapter::request_timeout("session/set_config_option"));
        TEST_REQUEST_TIMEOUT_MS.store(0, Ordering::Relaxed);
        assert_eq!(prompt, None, "no setting gives a turn a timer");
        assert_eq!(other, Some(Duration::from_millis(300)), "a test still shortens every timed request");
    }

    #[test]
    fn a_step_timeout_names_the_protocol_method() {
        assert_eq!(AdapterError::StepTimedOut("session/new".into()).to_string(), "the session/new step timed out");
    }

    #[test]
    fn a_failed_prompt_message_gives_the_reason_a_busy_sentence_or_the_fallback() {
        assert_eq!(failed_prompt_message("OpenCode", "provider failed"), "OpenCode prompt failed: provider failed");
        assert_eq!(failed_prompt_message("OpenCode", "first line\n  second   line"), "OpenCode prompt failed: first line second line");
        assert_eq!(failed_prompt_message("OpenCode", ""), "OpenCode prompt failed");
        assert_eq!(failed_prompt_message("OpenCode", "   "), "OpenCode prompt failed");
        assert_eq!(failed_prompt_message("OpenCode", &"x".repeat(500)).chars().count(), "OpenCode prompt failed: ".len() + 200);
        let busy = failed_prompt_message("OpenCode", "Session is busy");
        assert!(busy.starts_with("OpenCode is still working on the previous message.") && !busy.contains("Session is busy"), "{busy}");
    }

    #[tokio::test]
    async fn session_relay_never_drops_critical_events_when_target_is_full() {
        let (target, mut receiver) = tokio::sync::mpsc::channel(1);
        target.try_send(AgentEvent::SessionIdle).unwrap();
        let sink = SessionEventSink::new(target);
        let stream_count = SESSION_FORWARD_QUEUE_COALESCE_CAP * 4;
        sink.enqueue(AgentEvent::ToolUpdated { tool_call_id: "tool".into(), raw: json!({"progress":1}) }).unwrap();
        for _ in 0..(SESSION_FORWARD_QUEUE_COALESCE_CAP / 2 - 1) {
            sink.enqueue(AgentEvent::AssistantDelta { text: "x".into() }).unwrap();
            sink.enqueue(AgentEvent::ThinkingDelta { text: "y".into() }).unwrap();
        }
        for _ in 0..stream_count {
            sink.enqueue(AgentEvent::AssistantDelta { text: "x".into() }).unwrap();
            sink.enqueue(AgentEvent::ThinkingDelta { text: "y".into() }).unwrap();
        }
        sink.enqueue(AgentEvent::ToolUpdated { tool_call_id: "tool".into(), raw: json!({"progress":2}) }).unwrap();
        let report = exec::usage_report(true, &Value::Null, &exec::UsageSnap::default(), 1);
        for event in [
            AgentEvent::PermissionRequested {
                provider_request_id: "permission".into(),
                title: "Approval".into(),
                detail: None,
                choices: vec!["allow_once".into()],
                raw: json!({}),
            },
            AgentEvent::UsageReport { turn_id: "turn".into(), report },
            AgentEvent::ToolCompleted { tool_call_id: "tool".into(), raw: json!({}), parent_tool_call_id: None },
            AgentEvent::Error { message: "provider failed".into() },
            AgentEvent::TurnCompleted,
        ] {
            sink.enqueue(event).unwrap();
        }
        assert!(sink.0.events.lock().unwrap().len() <= SESSION_FORWARD_QUEUE_COALESCE_CAP + 8);
        let drain = tokio::spawn(async move {
            let mut events = Vec::new();
            let mut delta_chars = 0;
            let mut thinking_chars = 0;
            let mut saw_merged_delta = false;
            let mut saw_merged_thinking = false;
            let mut tool_updates = 0;
            loop {
                let event = receiver.recv().await.expect("relay channel stays open");
                match &event {
                    AgentEvent::AssistantDelta { text } => {
                        delta_chars += text.len();
                        saw_merged_delta |= text.len() > 1;
                    }
                    AgentEvent::ThinkingDelta { text } => {
                        thinking_chars += text.len();
                        saw_merged_thinking |= text.len() > 1;
                    }
                    AgentEvent::ToolUpdated { raw, .. } => {
                        tool_updates += 1;
                        assert_eq!(raw["progress"], 2);
                    }
                    _ => {}
                }
                events.push(event);
                if matches!(events.last(), Some(AgentEvent::TurnCompleted)) {
                    break (events, delta_chars, thinking_chars, saw_merged_delta, saw_merged_thinking, tool_updates);
                }
            }
        });
        let (events, delta_chars, thinking_chars, saw_merged_delta, saw_merged_thinking, tool_updates) = tokio::time::timeout(Duration::from_secs(5), drain).await.unwrap().unwrap();
        assert_eq!(delta_chars, stream_count + SESSION_FORWARD_QUEUE_COALESCE_CAP / 2 - 1);
        assert_eq!(thinking_chars, stream_count + SESSION_FORWARD_QUEUE_COALESCE_CAP / 2 - 1);
        assert!(saw_merged_delta, "consecutive deltas merge after the queue cap");
        assert!(saw_merged_thinking, "consecutive thought deltas merge after the queue cap");
        assert_eq!(tool_updates, 1, "consecutive progress updates coalesce to the latest state");
        assert!(events.iter().any(|event| matches!(event, AgentEvent::PermissionRequested { .. })));
        assert!(events.iter().any(|event| matches!(event, AgentEvent::UsageReport { .. })));
        assert!(events.iter().any(|event| matches!(event, AgentEvent::ToolCompleted { .. })));
        assert!(events.iter().any(|event| matches!(event, AgentEvent::Error { .. })));
    }

    #[tokio::test]
    async fn relay_closes_after_target_is_dropped_and_later_enqueues_fail() {
        let (target, receiver) = tokio::sync::mpsc::channel(1);
        let sink = SessionEventSink::new(target);
        drop(receiver);
        assert!(sink.send(AgentEvent::SessionIdle).await.is_err());
        assert!(sink.enqueue(AgentEvent::AssistantDelta { text: "late".into() }).is_err());
    }

    /// 24 December 2026: a closed conversation's relay used to wait for ever on its
    /// own queue, so the daemon's listener for a replaced process never ended.
    #[tokio::test]
    async fn relay_ends_once_its_last_sender_is_dropped_and_its_queue_is_empty() {
        let (target, mut receiver) = tokio::sync::mpsc::channel(1);
        let sink = SessionEventSink::new(target);
        // A reconnect keeps the conversation's sink, so one of two is not the last.
        let kept = sink.clone();
        drop(sink);
        for text in ["one", "two", "three"] {
            kept.enqueue(AgentEvent::ToolStarted { tool_call_id: text.into(), kind: "exec".into(), title: text.into(), raw: json!({}), parent_tool_call_id: None }).unwrap();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(kept);
        let titles = tokio::time::timeout(Duration::from_secs(5), async {
            let mut titles = Vec::new();
            while let Some(event) = receiver.recv().await {
                if let AgentEvent::ToolStarted { title, .. } = event { titles.push(title); }
            }
            titles
        }).await.expect("the relay ends after its last sender");
        assert_eq!(titles, ["one", "two", "three"], "everything queued is delivered first");
        // With nothing queued, dropping the sink is enough to end it.
        let (target, mut receiver) = tokio::sync::mpsc::channel(1);
        let idle = SessionEventSink::new(target);
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(idle);
        assert!(tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await.expect("an idle relay ends too").is_none());
    }

    #[tokio::test]
    async fn stalled_relay_bounds_alternating_streams_and_tool_start_flood() {
        let (target, mut receiver) = tokio::sync::mpsc::channel(1);
        target.try_send(AgentEvent::SessionIdle).unwrap();
        let sink = SessionEventSink::new(target);
        for _ in 0..SESSION_FORWARD_QUEUE_COALESCE_CAP / 2 {
            sink.enqueue(AgentEvent::AssistantDelta { text: "a".into() }).unwrap();
            sink.enqueue(AgentEvent::ThinkingDelta { text: "t".into() }).unwrap();
        }
        for _ in 0..SESSION_FORWARD_QUEUE_COALESCE_CAP * 8 {
            sink.enqueue(AgentEvent::AssistantDelta { text: "a".into() }).unwrap();
            sink.enqueue(AgentEvent::ThinkingDelta { text: "t".into() }).unwrap();
        }
        {
            let events = sink.0.events.lock().unwrap();
            assert!(events.len() <= SESSION_FORWARD_QUEUE_COALESCE_CAP);
            assert!(events.iter().any(|item| matches!(item.event, AgentEvent::AssistantDelta { ref text } if text.len() > 1)));
            assert!(events.iter().any(|item| matches!(item.event, AgentEvent::ThinkingDelta { ref text } if text.len() > 1)));
        }
        const TOOL_STARTED_FLOOD: usize = SESSION_FORWARD_QUEUE_COALESCE_CAP * 8;
        for index in 0..TOOL_STARTED_FLOOD {
            sink.enqueue(AgentEvent::ToolStarted { tool_call_id: format!("tool-{index}"), kind: "exec".into(), title: "progress".into(), raw: json!({}), parent_tool_call_id: None }).unwrap();
        }
        assert_eq!(sink.0.events.lock().unwrap().iter().filter(|item| matches!(item.event, AgentEvent::ToolStarted { .. })).count(), TOOL_STARTED_FLOOD);
        assert!(matches!(receiver.recv().await, Some(AgentEvent::SessionIdle)));
        let delivered = tokio::time::timeout(Duration::from_secs(15), async {
            let mut started = 0;
            while started < TOOL_STARTED_FLOOD {
                if let Some(AgentEvent::ToolStarted { tool_call_id, .. }) = receiver.recv().await {
                    assert_eq!(tool_call_id, format!("tool-{started}"));
                    started += 1;
                }
            }
            started
        }).await.unwrap();
        assert_eq!(delivered, TOOL_STARTED_FLOOD);
    }

    #[test]
    fn parse_event_mapping_compiles_wire_schema() {
        let params = json!({"sessionId":"s","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"hello"}}});
        let usage = json!({"sessionId":"s","update":{"sessionUpdate":"usage_update","used":1,"size":2}});
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let (bounded, mut rx) = tokio::sync::mpsc::channel(1);
            let tx = SessionEventSink::new(bounded);
            emit_update(&tx, &params, None, "opencode", None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::AssistantDelta { text }) if text == "hello"));
            emit_update(&tx, &usage, Some("opencode-go/deepseek-v4.1-flash".into()), "opencode", None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::ContextUpdated { used: Some(1), size: Some(2), model: Some(ref model), estimated:false, .. }) if model == "opencode-go/deepseek-v4.1-flash"));
            emit_update(&tx, &json!({"sessionId":"s","update":{"sessionUpdate":"session_info_update","title":"ACP generated title"}}), None, "opencode", None).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::SessionTitle { title }) if title == "ACP generated title"));
            // 25 December 2026 (R2-09): what OpenCode 2.1.2 sends when it compacts.
            let compaction = |status: &str, child: Value| json!({"update":{"sessionUpdate":"session_info_update","_meta":{"opencode/compaction":{"status":status,"messageId":"m","reason":"auto"},"opencode/child-session":child}}});
            for update in [compaction("started", Value::Null), compaction("failed", Value::Null), compaction("completed", json!({"id":"c","parentID":"s","depth":1}))] {
                emit_update(&tx, &update, None, "opencode", None).await;
            }
            emit_update(&tx, &json!({"update":{"sessionUpdate":"compaction_summary_chunk","compactionId":"m","content":{"type":"text","text":"INTERNAL SUMMARY"}}}), None, "opencode", None).await;
            tokio::task::yield_now().await;
            assert!(rx.try_recv().is_err(), "nothing to say yet, and never the summary");
            emit_update(&tx, &compaction("completed", Value::Null), None, "opencode", None).await;
            let soon = std::time::Duration::from_secs(5);
            assert!(matches!(tokio::time::timeout(soon, rx.recv()).await, Ok(Some(AgentEvent::ContextReset))));
            assert!(matches!(tokio::time::timeout(soon, rx.recv()).await, Ok(Some(AgentEvent::ContextChanged { reason: ContextChangeReason::Compaction, context_lost: false }))));
            assert!(rx.try_recv().is_err());
        });
        assert_eq!(id_key(&json!("1")), "1");
        assert_eq!(id_key(&json!(1)), "1");
    }

    #[test]
    fn child_session_usage_is_not_attributed_to_parent_context() {
        let update = json!({"update":{"sessionUpdate":"usage_update","used":300,"size":1000,"_meta":{"opencode/child-session":"child-id"}}});
        assert!(is_child_usage_update(&update));
        // OpenCode 2.1.2 (25 December 2026).
        let update = json!({"update":{"sessionUpdate":"usage_update","used":300,"size":1000,"_meta":{"opencode/child-session":{"id":"child-id","parentID":"parent-id","depth":1,"title":"Look at the tests"}}}});
        assert!(is_child_usage_update(&update));
        let parent = json!({"update":{"sessionUpdate":"usage_update","used":300,"size":1000}});
        assert!(!is_child_usage_update(&parent));
    }
}
