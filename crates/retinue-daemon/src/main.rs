use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use retinue_adapter_acp::AcpAdapter;
use retinue_adapter_claude::ClaudeAdapter;
use retinue_adapter_codex::CodexAdapter;
use retinue_agent_core::{
    AgentAdapter, AgentEvent, ApprovalMode, ContextChangeReason, ExecOptions, Liveness, ModelSwitch, NewSessionRequest, PLAN_ITEMS_LIMIT, PromptAttachment, PromptRequest, ResumeSessionRequest, RuntimeSpec,
    SessionHandle, SteerOutcome, SteerRequest,
};
use retinue_protocol::{
    DaemonReady, DaemonStarting, EventEnvelope, RpcError, RpcRequest, RpcResponse,
    DAEMON_READY_TYPE, DAEMON_STARTING_TYPE, PROTOCOL_VERSION,
};
use retinue_security::{capability_matches, is_loopback, new_capability};
use retinue_storage::Storage;
use base64::Engine as _;
use chrono::{SecondsFormat, Utc};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet}, future::IntoFuture, net::SocketAddr, path::{Path, PathBuf}, sync::Arc,
    time::Instant,
};
use tokio::{
    net::TcpListener,
    sync::{broadcast, Mutex, RwLock},
};
#[cfg(test)]
use std::sync::Mutex as StdMutex;
use uuid::Uuid;

mod catalog;
mod accounts;
// 3 December 2026: in-app sign-in for Antigravity and Grok Build, whose own
// login commands print a link (and, for a device code, a short code).
mod signin;
#[cfg(test)]
mod signin_tests;
// 11 November 2026: the main providers are always on, the rest behind switches.
mod provider_gate;
// 28 November 2026: one default bot per coding agent, for Professional mode.
mod default_bots;
#[cfg(test)]
mod default_bots_tests;
mod custom_models;
mod diagnostics;
// Test-only: a test's own data folder and a quiet environment (plan idea 5).
#[cfg(test)]
mod test_env;
mod fanout;
// 14 December 2026: groups of employees (channels), their members and thread.
mod groups;
#[cfg(test)]
mod groups_tests;
mod issue_report;
mod troubleshoot;
mod stash;
mod scaffold;
mod mcp_bridge;
mod model_presentation;
mod team;
// Phase 9: the 28 preset employees the owner hires into projects.
mod presets;
mod subbots;
#[cfg(test)]
mod subbots_tests;
mod queue;
mod retry;
mod spent_accounts;
// 4 December 2026: a delivery that was never acknowledged is resolved from the
// provider's own record, and a process left behind by a sleep is replaced.
mod delivery;
mod sleep_watch;
// 29 December 2026 (lane C): one compact reader for conversations, everywhere.
mod session_reader;
mod experiments;
// Lane 6 (11 November 2026): what the owner is looking at, and the snooze that
// keeps a conversation quiet until it needs them.
mod attention;
// 21 November 2026: streamed assistant text is packed into one row update and
// one `message.delta` per window instead of one per token.
mod coalesce;
// Authorised media preview and the per-turn checkpoint report.
mod media;
mod checkpoints;
mod quota;
mod quota_sources;
mod automations;
mod outside;
// Wave 14: the Retinue MCP, an MCP server that lets an outside Claude Code session see and drive this app.
mod external;
mod external_webhook;
mod agent_actions;
mod approval_card;
mod auto_approve;
mod setting_catalog;
// Durable task board (expansion-v2 slice 1A): owner dispatch, queue and runs.
mod tasks;
// FIX47: the durable ledger of Manager assignments into side conversations.
mod delegations;
// 28 November 2026 (orchestration): lane presets, the CEO's routing block, and the
// answer a conversation remembers.
mod orchestrator;
mod backup;
mod memory;
mod questions;
mod proposals;
mod knowledge;
mod skill_library;
mod skills;
mod suggestions;
// 21 November 2026: the composer's follow-up suggestion, held in memory only.
mod follow_up;
mod model_title;
mod commands;
// Wave 12, part F: the Doctor's read-only checks and their safe fixes.
mod doctor;
// FIX39 P10: linked git worktrees so parallel code tasks in one repo cannot clash.
// 22 December 2026: the agent tools' search by words.
mod word_search;
mod worktree;
mod worktree_cleanup;
mod project_clone;
mod project_icon;
mod project_search;
mod project_setup;
mod repo_identity;
mod shared_settings;
// Phase 4: section 6 (the handoff) is the caller of `attach_branch`.
#[allow(dead_code)]
mod worktree_attach;
mod workspace;
// Lane 7: the local dev servers one conversation started (`preview.servers`).
mod preview;
// 28 November 2026 (lane B): the daemon's own terminal. Its output lives on its
// own live-only channel, never on `events`, so it is never persisted and never
// reaches a paired device.
mod terminal;
// FIX45: the actual repository changes of a conversation's project folder.
mod repository;
mod git_ops;
// Review scopes: this turn, uncommitted, the branch and the last commit, for the review screen.
mod review_scopes;
mod pull_request;
// Remote mode (P1): the gateway, its policy and its `remote.*` API.
mod remote;
/// Retinue Web (28 November 2026): the main window served to the owner's own
/// browser from a loopback listener. A separate surface from Remote.
mod web;
mod machine_client;
mod machines;
// Step 1: one live socket per online machine link.
mod machine_stream;
// 18 November 2026: the Retinue MCP's tools for the linked machines (diagnose and
// test the laptop, the home PC, the VPS and the phone without the window).
mod machine_mcp;
mod handoff;
// 17 November 2026: a project started on this machine by one of the owner's paired devices, confined
// to the one folder the owner set here. Distinct from `workspace.rs`, which reports where a
// conversation works.
mod project_share;
#[cfg(test)]
mod machines_tests;
#[cfg(test)]
mod machine_phone_tests;
// 21 November 2026: no process Retinue starts may show a console window.
#[cfg(test)]
mod spawn_window_tests;
// 14 December 2026: a signed commit for the tests that read `git log`.
#[cfg(test)]
mod git_sign_tests;
// Phase 5: secrets in the credential store and one-use secret requests.
mod secrets;
// Section D: connectors, owner-added MCP servers the daemon calls.
mod connectors;
// Section D, wave 3: MCP OAuth for a connector (discovery, DCR, PKCE, loopback callback).
mod connectors_oauth;

/// 3 December 2026: the coding agents Retinue no longer supports, their stored
/// bots, and the one-time cleanup of the Pi keys it used to hold.
mod retired;

/// 16 November 2026: Telegram and WhatsApp channels to the CEO.
mod channels;

mod vault;
// The owner's linked VPS computer (Harbor) and its employee tools.
mod computer;
// The browser employees get on that computer (14 November 2026).
mod browser;
// Phase C: the owner's own Windows computer, behind `owner_*` tools and a card.
mod owner_computer;
/// Phase 5, section 8: webhook triggers and their signature.
mod webhooks;
/// Phase 10: conversations imported from Claude Code, Codex and OpenCode.
mod import;
/// Wave 2 (nod idea 2): the one-line status a bot writes while its turn runs.
mod working_note;
/// Wave 2 (nod idea 4): a plan kept on the conversation, not just the turn.
mod plan;
/// Wave 2 (nod idea 6): the documentation library, searchable offline by bots.
mod docs_search;
/// 17 November 2026 (multi-device piece 8): where this host keeps Retinue's data.
mod paths;
/// Installing and updating the coding-agent CLIs from inside Retinue
/// (21 November 2026): Adopt the owner's own copy, or Manage one Retinue owns.
mod agent_install;
#[cfg(test)]
mod provider_install_tests;
/// 17 November 2026 (multi-device piece 8): the console of a host with no window.
mod console;
/// 20 November 2026: the background cleanup of old tool payloads and events,
/// and the owner-started compaction of the database file.
mod upkeep;
/// 21 November 2026: the whole-file database check, after the ready line, once a
/// day or when the file changed, with a marker the next start reads.
mod integrity;

// main.rs areas, split out on 29 November 2026. Each re-exports into the crate root so
// existing paths (`crate::dispatch`, `super::new_session`) keep working.
mod provider_errors;
mod problem;
mod network;
mod background_work;
mod turn_now;
mod telemetry;
mod runtimes;
mod quota_poll;
mod quota_reset;
mod router;
mod setting_rules;
mod exec_rules;
mod sessions;
mod prompting;
mod attachments;
mod turn_events;
/// 14 December 2026: a turn that produced nothing gets one bounded continuation.
mod empty_turn;
/// 14 December 2026: settled conversations in the daemon and their optional
/// automatic deletion.
mod settled;
/// 14 December 2026: a worktree folder belongs to the project whose repository
/// it checks out.
mod worktree_projects;
/// 14 December 2026: refusals carry a machine-readable object beside their
/// sentence (employee-ades idea 3).
mod refusals;
use provider_errors::*;
use runtimes::*;
use quota_poll::*;
use router::*;
use setting_rules::*;
use exec_rules::*;
use sessions::*;
use prompting::*;
use attachments::*;
use turn_events::*;

use quota::{normalize_codex_quota, PollFailure, PollOutcome, QuotaPollGate, QUOTA_POLL_INTERVAL, QUOTA_REQUEST_TIMEOUT};

#[derive(Clone)]
struct AppState {
    token: Arc<String>,
    started: Instant,
    db: Arc<Storage>,
    events: broadcast::Sender<EventEnvelope>,
    runtimes: Arc<RwLock<Vec<Value>>>,
    catalog: Arc<catalog::CatalogCache>,
    // Cache entry (fetch time plus discovery rows) reads clearer inline than as a one-use alias.
    #[allow(clippy::type_complexity)]
    discovery: Arc<Mutex<Option<(Instant, Vec<Value>)>>>,
    adapters: Arc<Adapters>,
    sessions: Arc<Mutex<Handles>>,
    active_turns: Arc<Mutex<HashMap<String, String>>>,
    /// P-03 (10 December 2026): one wake for an idle event forwarder when a turn
    /// is admitted to `active_turns`, so it can sleep on its channel instead of
    /// polling the session's SQLite state every 100 ms. `notify_waiters` wakes
    /// every forwarder that is currently asleep; each re-reads its own session.
    turn_admitted: Arc<tokio::sync::Notify>,
    /// 10 December 2026 (reliability item 7): a stop was recorded for a session.
    /// A setup step waits on this (and re-reads the state) instead of polling the
    /// session row every 100 ms; every write of `cancelling` and every entry in
    /// `starting_cancels` notifies it.
    session_cancelled: Arc<tokio::sync::Notify>,
    /// 10 December 2026 (reliability item 15): the setup steps' time limit, per
    /// state rather than a process-wide static, so a test that shortens it cannot
    /// leak into a test running at the same time. Zero means `project_setup::LIMIT`.
    project_setup_limit_ms: Arc<std::sync::atomic::AtomicU64>,
    /// 10 December 2026 (reliability item 7): a conversation deletion was
    /// scheduled, so the delete timer re-reads the next deadline instead of a
    /// 250 ms sweep. The receiver lives in `delete_loop`.
    delete_armed: Arc<tokio::sync::mpsc::UnboundedSender<()>>,
    denied_turns: Arc<Mutex<HashSet<String>>>,
    accepted_turns: Arc<Mutex<HashSet<String>>>,
    /// 4 December 2026: deliveries resolved from the provider's own record and
    /// waiting for their one automatic resend. Memory only, ids only.
    delivery: Arc<delivery::Pending>,
    session_gates: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    deleted_sessions: Arc<Mutex<HashSet<String>>>,
    quota_poll_gate: Arc<Mutex<QuotaPollGate>>,
    /// Accounts whose provider said they are used up, and until when.
    spent: Arc<spent_accounts::SpentAccounts>,
    /// What each conversation's process runs in the background now.
    background: Arc<background_work::Live>,
    stopping: Arc<tokio::sync::Notify>,
    team: Arc<team::Team>,
    queue: Arc<queue::Queue>,
    /// 14 December 2026: the ordered `@everyone` wave queues of each group.
    groups: Arc<groups::Groups>,
    automations: Arc<automations::Automations>,
    /// Wave 13: Claude Code sessions started outside Retinue, and their hook token.
    outside: Arc<outside::Outside>,
    /// Wave 14: the Retinue MCP's token, last client and last call.
    external: Arc<external::External>,
    memory: Arc<memory::Memory>,
    knowledge: Arc<knowledge::Knowledge>,
    skills: Arc<skills::Skills>,
    backup_previews: Arc<backup::BackupPreviews>,
    /// Remote mode (FIX29 WP6b): the listener, the live offer, the device
    /// sockets and the security options.
    remote: Arc<remote::RemoteState>,
    /// Retinue Web (28 November 2026): the loopback listener that serves the
    /// main window to the owner's own browser, and its one-time sign-in links.
    web: Arc<web::WebState>,
    /// Phase 4: machine links, pairing jobs and what the other machines showed.
    machines: Arc<machines::Machines>,
    /// Serialises provider activation per session so a warm-up and a first send
    /// cannot resume the same conversation twice.
    activation_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    /// Turn ids cancelled while their session was still starting. The turn
    /// driver checks this set after activation and before delivering a prompt.
    starting_cancels: Arc<Mutex<HashSet<String>>>,
    /// Warmed sessions that have had no turn since warming, oldest first (LRU).
    warm_lru: Arc<Mutex<Vec<String>>>,
    /// Lane 6: the focus the desktop last reported and when the owner last typed
    /// in each conversation. Memory only.
    attention: Arc<attention::Attention>,
    /// Lane 7: who is watching a conversation's local servers, and what they were
    /// told last. It holds no conversation content.
    preview: Arc<preview::Preview>,
    /// The linked VPS computer (Harbor): the last status announced, so an
    /// unchanged read is not announced twice.
    computer: Arc<computer::Computer>,
    /// The conversations with an open browser context on that computer, and the
    /// last browser readiness read and announced.
    browser: Arc<browser::Browser>,
    /// Phase C: live grants for the owner's own computer, the cards in flight and
    /// the driver process a call is running. Memory only.
    owner_computer: Arc<owner_computer::OwnerComputer>,
    /// 16 November 2026: the chat channels to the CEO. Memory only: the status,
    /// the paired sender and the conversation are in `Storage`.
    channels: Arc<channels::Channels>,
    /// 17 November 2026: the console token of a host started without a desktop
    /// shell, so a VPS can be paired and turned on from its own terminal.
    console: Arc<console::Console>,
    /// 21 November 2026: the composer's follow-up suggestion, one per
    /// conversation. Memory only: never in the database, a log or a backup.
    follow_up: Arc<follow_up::FollowUp>,
    /// 21 November 2026: the version and protocol probes, remembered per binary
    /// so a relaunch reuses yesterday's answer (performance item 7).
    probe_cache: Arc<Mutex<retinue_runtime::ProbeCache>>,
    /// 21 November 2026: whether the window has sent its first request since
    /// launch, so work it does not need waits for that request.
    first_request: Arc<FirstRequest>,
    /// 21 November 2026: the agent installs this boot has run, and the one job
    /// each provider may have at a time. Memory only.
    agent_install: Arc<agent_install::Installs>,
    /// 28 November 2026 (lane B): the daemon's terminal sessions, their replay
    /// rings and the live-only frame channel. Memory only, never remote.
    terminal: Arc<terminal::Terminals>,
    /// 12 December 2026: the opt-in telemetry sender's wake and send lock. The
    /// queue and install id live in storage; nothing here holds content.
    telemetry: Arc<telemetry::Telemetry>,
}

/// Whether the window's first request has arrived (21 November 2026).
/// `app.snapshot`, `session.get` and `settings.get` are the first three calls
/// the window makes, and catalogue warming stands behind them.
#[derive(Default)]
struct FirstRequest {
    seen: std::sync::atomic::AtomicBool,
    notify: tokio::sync::Notify,
}

impl FirstRequest {
    fn note(&self) {
        if !self.seen.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.notify.notify_waiters();
        }
    }

    fn seen(&self) -> bool {
        self.seen.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Waits until the window has asked for something, or `cap` passes (a
    /// headless host or a phone may never send one of those three methods).
    async fn wait(&self, cap: std::time::Duration) {
        if self.seen() {
            return;
        }
        let notified = self.notify.notified();
        tokio::pin!(notified);
        // Register first, then read again: a request that landed between the two
        // reads still wakes this wait instead of being missed.
        notified.as_mut().enable();
        if self.seen() {
            return;
        }
        let _ = tokio::time::timeout(cap, notified).await;
    }
}
#[derive(Clone)]
struct Adapters {
    acp: Arc<dyn AgentAdapter>,
    codex: Arc<dyn AgentAdapter>,
    claude: Arc<dyn AgentAdapter>,
}
#[derive(Clone)]
struct ActiveSession {
    handle: SessionHandle,
    runtime: RuntimeSpec,
    adapter: Arc<dyn AgentAdapter>,
    launch_approval_mode: ApprovalMode,
}
/// The open provider handles, one per conversation. Every handle that is opened
/// gets a number of its own (24 December 2026): the listener that serves it keeps
/// the number, so a listener left behind by a replaced handle can tell that the
/// one open now is not its own. A conversation id cannot say that, and neither can
/// the provider session id, which a resume keeps.
#[derive(Default)]
struct Handles {
    open: HashMap<String, ActiveSession>,
    numbers: HashMap<String, u64>,
    last: u64,
}
impl Handles {
    /// Opens a handle and returns its number, for the listener that will serve it.
    fn insert(&mut self, sid: String, active: ActiveSession) -> u64 {
        self.last += 1;
        self.numbers.insert(sid.clone(), self.last);
        self.open.insert(sid, active);
        self.last
    }
    fn remove(&mut self, sid: &str) -> Option<ActiveSession> {
        self.numbers.remove(sid);
        self.open.remove(sid)
    }
    fn get_mut(&mut self, sid: &str) -> Option<&mut ActiveSession> {
        self.open.get_mut(sid)
    }
    /// Every open handle, taken out to be closed. The numbering goes on.
    fn take(&mut self) -> HashMap<String, ActiveSession> {
        self.numbers.clear();
        std::mem::take(&mut self.open)
    }
    /// The number of the handle open now, if there is one.
    fn number(&self, sid: &str) -> Option<u64> {
        self.numbers.get(sid).copied()
    }
    /// Whether the handle open now is the one numbered `own`.
    fn is_open(&self, sid: &str, own: Option<u64>) -> bool {
        own.is_some() && self.number(sid) == own
    }
}
impl std::ops::Deref for Handles {
    type Target = HashMap<String, ActiveSession>;
    fn deref(&self) -> &Self::Target { &self.open }
}
/// Who is asking for a provider activation. A turn may activate a session that
/// is still `starting`; a warm-up refuses anything busy; the RPC keeps its
/// extra conflict on an already-active session.
#[derive(Clone)]
enum Owner {
    Rpc,
    Turn(String),
    Warm,
}
impl AppState {
    async fn emit(&self, kind: &str, payload: Value) {
        if kind != "session.deleted" {
            let id = payload.get("sessionId").and_then(Value::as_str)
                .or_else(|| (kind == "session.changed").then(|| payload.get("id").and_then(Value::as_str)).flatten());
            if let Some(id) = id {
                if self.deleted_sessions.lock().await.contains(id) { return; }
            }
        }
        // Lane 6, task B: the first approval, question or failure in a snoozed
        // conversation wakes it. The wake is announced after the event itself;
        // it must not come back through `emit`, which would recurse.
        let woken = crate::attention::wake_if_snoozed(self, kind, &payload);
        // Phase 5, section 7: a permission card or a failed turn may reach the
        // owner's phone. Content-free, and only when the owner turned it on and
        // is not already looking at that conversation (`crate::attention`).
        crate::remote::push::on_event(self, kind, &payload).await;
        // Issue #15 (7 December 2026): the owner's own dashboard may follow the
        // task list and turn changes from outside this computer. Content-free,
        // off by default, and queued without waiting on the network.
        crate::external_webhook::on_event(self, kind, &payload);
        self.persist_event(kind, &payload);
        if let Some(summary) = woken { self.persist_event("session.changed", &summary); }
        // 11 December 2026: the MCP waits are notifications, not polls. A turn
        // ending, a card appearing or a tool completing wakes every waiter.
        // After persistence, so a waiter woken by `turn.error` can read the
        // turn's detail and timed-out step in the same pass (12 December 2026).
        self.external.changed();
    }
    /// A live-only event (21 November 2026). The follow-up suggestion is held in
    /// memory only, but the window's event stream is ordered by a sequence taken
    /// from `app_events`. A content-free marker row takes that sequence, and this
    /// broadcasts the real payload without storing it; a window that reconnects
    /// replays the marker (which it ignores) and reads the text back through
    /// `session.suggestion.get`. Nothing here logs a payload.
    async fn emit_live(&self, marker_kind: &str, marker: Value, kind: &str, payload: Value) {
        if let Some(id) = payload.get("sessionId").and_then(Value::as_str) {
            if self.deleted_sessions.lock().await.contains(id) { return; }
        }
        let Ok((sequence, event_id, _)) = self.db.push_event(marker_kind, &marker) else { return };
        self.terminal.note_sequence(sequence);
        let _ = self.events.send(EventEnvelope {
            v: 1,
            event_id,
            sequence,
            timestamp: Utc::now().to_rfc3339(),
            event_type: kind.into(),
            payload,
        });
    }
    /// The one way an event reaches the log and the live sockets.
    fn persist_event(&self, kind: &str, payload: &Value) {
        if let Ok((sequence, event_id, timestamp)) = self.db.push_event(kind, payload) {
            // Lane B: live terminal frames carry the current global sequence as
            // context only, so the socket keeps it current without a read per frame.
            self.terminal.note_sequence(sequence);
            let _ = self.events.send(EventEnvelope {
                v: 1,
                event_id,
                sequence,
                timestamp,
                event_type: kind.into(),
                payload: payload.clone(),
            });
        }
    }
    fn broadcast_persisted(&self, events: Vec<Value>) {
        for event in events {
            self.terminal.note_sequence(event["sequence"].as_u64().unwrap_or(0));
            let _ = self.events.send(EventEnvelope { v:1,event_id:event["eventId"].as_str().unwrap_or("").to_owned(),sequence:event["sequence"].as_u64().unwrap_or(0),timestamp:event["timestamp"].as_str().unwrap_or("").to_owned(),event_type:event["type"].as_str().unwrap_or("").to_owned(),payload:event["payload"].clone() });
        }
    }
}

fn auth(headers: &HeaderMap, token: &str) -> bool {
    let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(supplied) = value.strip_prefix("Bearer ") else {
        return false;
    };
    capability_matches(token, supplied)
}
async fn main_rpc(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<RpcRequest>,
) -> impl IntoResponse {
    if !is_loopback(peer) {
        return (
            StatusCode::FORBIDDEN,
            Json(error(req.id, "unauthorized", "loopback clients only")),
        );
    }
    // Wave 13: a Claude Code hook from a session started outside Retinue. Its
    // token can only report that session's state; it is never the capability.
    if req.method == "outside.hook" {
        let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
        if !st.outside.accepts(bearer) || st.db.settings().ok().is_none_or(|settings| settings[outside::SETTING] != true) {
            return (StatusCode::UNAUTHORIZED, Json(error(req.id, "unauthorized", "outside watching is off or the hook token is wrong")));
        }
        let result = outside::hook(&st, &req.params["event"]).await;
        return (StatusCode::OK, Json(RpcResponse { v: PROTOCOL_VERSION, id: req.id, ok: true, result: Some(result), error: None }));
    }
    // Wave 14: the Retinue MCP. Its token is its own (never the capability) and
    // it works only while the owner has switched the MCP on.
    if req.method.starts_with("ext.") {
        let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
        if !st.external.accepts(bearer) || !external::enabled(&st) {
            return (StatusCode::UNAUTHORIZED, Json(error(req.id, "unauthorized", "the Retinue MCP is off or its token is wrong")));
        }
        let id = req.id.clone();
        // Boxed: the tool calls reach the whole prompt path, and an inline future
        // that size overflows a worker thread's stack in a debug build.
        return match Box::pin(external::route(&st, &req.method, &req.params)).await {
            Ok(v) => (StatusCode::OK, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: true, result: Some(v), error: None })),
            Err((status, e)) => (status, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: false, result: None, error: Some(e) })),
        };
    }
    if req.method.starts_with("mcp.") {
        let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
        let Some(session) = st.team.grant(bearer) else {
            return (StatusCode::UNAUTHORIZED, Json(error(req.id, "unauthorized", "missing or invalid team capability")));
        };
        let id = req.id.clone();
        // The `vps-computer` bridge shares the conversation's capability; its
        // tools are the linked computer's, and the Harbor token stays here.
        let result = if req.method.starts_with("mcp.computer.") {
            computer::mcp_rpc(&st, &session, &req.method, &req.params).await
        } else if req.method.starts_with("mcp.browser.") {
            // The `vps-browser` bridge: the browser on that same linked computer.
            browser::mcp_rpc(&st, &session, &req.method, &req.params).await
        } else if req.method.starts_with("mcp.owner.") {
            // Phase C: the owner's own computer. Same capability, its own gates.
            owner_computer::mcp_rpc(&st, &session, &req.method, &req.params).await
        } else {
            team::mcp_rpc(&st, &session, &req.method, &req.params).await
        };
        return match result {
            Ok(v) => (StatusCode::OK, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: true, result: Some(v), error: None })),
            Err((status, e)) => (status, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: false, result: None, error: Some(e) })),
        };
    }
    // 17 November 2026 (multi-device piece 8): the console of a host with no
    // window. Its token is its own — never the daemon capability — and it opens
    // only the `console.*` methods, which are a headless host's own decisions.
    if req.method.starts_with("console.") {
        let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("");
        if !st.console.accepts(bearer) {
            return (StatusCode::UNAUTHORIZED, Json(error(req.id, "unauthorized", "missing or invalid console token")));
        }
        let id = req.id.clone();
        return match console::route(&st, &req.method, &req.params).await {
            Ok(v) => (StatusCode::OK, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: true, result: Some(v), error: None })),
            Err(e) => (e.0, Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: false, result: None, error: Some(e.1) })),
        };
    }
    if !auth(&headers, &st.token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(error(
                req.id,
                "unauthorized",
                "missing or invalid daemon capability",
            )),
        );
    }
    if req.v != PROTOCOL_VERSION {
        return (
            StatusCode::BAD_REQUEST,
            Json(error(req.id, "unsupported", "protocol version mismatch")),
        );
    }
    // 21 November 2026: the window's first request is the signal that start-up
    // work it does not need (the rest of the model catalogues) may run.
    if matches!(req.method.as_str(), "app.snapshot" | "session.get" | "settings.get") {
        st.first_request.note();
    }
    let id = req.id.clone();
    // In a task of its own: the window stops waiting after a minute and drops the
    // request, which cut whatever it had asked for off in the middle (25 December 2026).
    let work = tokio::spawn(async move { dispatch(&st, req.method.as_str(), req.params).await });
    let answer = work.await.unwrap_or_else(|_| Err(derr("internal", "Retinue could not finish that. Try again.", StatusCode::INTERNAL_SERVER_ERROR)));
    match answer {
        Ok(v) => (
            StatusCode::OK,
            Json(RpcResponse {
                v: PROTOCOL_VERSION,
                id,
                ok: true,
                result: Some(v),
                error: None,
            }),
        ),
        Err(e) => (
            e.0,
            Json(RpcResponse {
                v: PROTOCOL_VERSION,
                id,
                ok: false,
                result: None,
                error: Some(e.1),
            }),
        ),
    }
}
fn error(id: String, code: &str, message: &str) -> RpcResponse {
    RpcResponse {
        v: PROTOCOL_VERSION,
        id,
        ok: false,
        result: None,
        error: Some(RpcError {
            code: code.into(),
            message: message.into(),
            refusal: None,
            data: None,
        }),
    }
}
type DispatchError = (StatusCode, RpcError);
fn agent_error(e: retinue_storage::StorageError) -> DispatchError {
    use retinue_storage::StorageError::*;
    match e { InvalidAgent=>derr("invalid_argument","agent fields or membership are invalid",StatusCode::BAD_REQUEST),AgentNotFound=>derr("not_found","agent or runtime not found",StatusCode::NOT_FOUND),AgentConflict=>derr("conflict","agent conflicts with current state",StatusCode::CONFLICT),_=>derr("internal","agent storage operation failed",StatusCode::INTERNAL_SERVER_ERROR) }
}
fn derr(code: &str, msg: &str, status: StatusCode) -> DispatchError {
    (
        status,
        RpcError {
            code: code.into(),
            message: msg.into(),
            refusal: None,
            data: None,
        },
    )
}

/// FIX39 item 13: is this bot locked by its owner?
fn bot_is_locked(agent: &Value) -> bool {
    agent["locked"].as_bool().unwrap_or(false)
}

/// The one refusal every settings write to a locked bot returns, so the UI and
/// the Manager quote the same sentence.
fn locked_bot_error() -> DispatchError {
    derr("conflict", "This bot is locked. Unlock it to change its settings.", StatusCode::CONFLICT)
}

/// How often every event socket says it is alive. A page cannot see a WebSocket ping,
/// so this is an event; a client that has seen one and then hears nothing for three
/// times as long opens a new socket (23 December 2026).
pub(crate) const HEARTBEAT: std::time::Duration = std::time::Duration::from_secs(15);

pub(crate) fn heartbeat_timer() -> tokio::time::Interval {
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + HEARTBEAT, HEARTBEAT);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    timer
}

/// Live only, and it repeats the last sequence, so it never moves a cursor.
pub(crate) fn heartbeat_event(after: u64) -> Value {
    json!({"v":1,"eventId":"heartbeat","sequence":after,"timestamp":Utc::now().to_rfc3339(),"type":"daemon.heartbeat","live":true,"payload":{}})
}

async fn ws_client(mut socket: WebSocket, st: AppState) {
    let mut live = st.events.subscribe();
    let Some(Ok(Message::Text(first))) = socket.next().await else {
        return;
    };
    let Ok(v) = serde_json::from_str::<Value>(&first) else {
        return;
    };
    let mut after = v["afterSequence"].as_u64().unwrap_or(0);
    loop {
        let replay = st.db.replay_events(after, 1000).unwrap_or_default();
        let count = replay.len();
        for mut ev in replay {
            if ev["replayAvailable"] == false {
                let _=socket.send(Message::Text(json!({"v":1,"eventId":"gap","sequence":after,"timestamp":Utc::now().to_rfc3339(),"type":"replay.gap","payload":ev}).to_string().into())).await;
                return;
            }
            let seq = ev["sequence"].as_u64().unwrap_or(0);
            if seq > after {
                filter_replayed_runtime_roster(&mut ev);
                if socket
                    .send(Message::Text(ev.to_string().into()))
                    .await
                    .is_err()
                {
                    return;
                }
                after = seq;
            }
        }
        if count < 1000 {
            break;
        }
    }
    let replay_complete = json!({
        "v": 1,
        "eventId": format!("replay-complete-{after}"),
        "sequence": after,
        "timestamp": Utc::now().to_rfc3339(),
        "type": "events.replay.complete",
        "payload": {"throughSequence": after}
    });
    if socket
        .send(Message::Text(replay_complete.to_string().into()))
        .await
        .is_err()
    {
        return;
    }
    // Lane B (28 November 2026): terminal frames ride the same socket on their own
    // channel. They are live only: sending one never moves `after`, and a lagged
    // receiver is asked to resync instead of having its socket closed.
    let mut frames = st.terminal.subscribe();
    let mut heartbeat = heartbeat_timer();
    loop {
        tokio::select! {
            _ = heartbeat.tick() => if socket.send(Message::Text(heartbeat_event(after).to_string().into())).await.is_err() { break },
            item=live.recv()=>match item{
                Ok(e)if e.sequence>after=>{if socket.send(Message::Text(serde_json::to_string(&e).unwrap_or_default().into())).await.is_err(){break}after=e.sequence},
                Ok(_)=>{},
                Err(broadcast::error::RecvError::Lagged(_))=>{let _=socket.send(Message::Text(json!({"v":1,"eventId":"gap","sequence":after,"timestamp":Utc::now().to_rfc3339(),"type":"replay.gap","payload":{"replayAvailable":false}}).to_string().into())).await;break},
                Err(_)=>break
            },
            frame=frames.recv()=>match frame{
                Ok(frame)=>{let frame=serde_json::to_string(&frame).unwrap_or_default();if socket.send(Message::Text(frame.into())).await.is_err(){break}},
                Err(broadcast::error::RecvError::Lagged(_))=>{for gap in st.terminal.gap_frames(){let gap=serde_json::to_string(&gap).unwrap_or_default();if socket.send(Message::Text(gap.into())).await.is_err(){return}}},
                Err(_)=>break
            },
            msg=socket.next()=>match msg{Some(Ok(Message::Close(_)))|None=>break,_=>{}}
        }
    }
}
async fn start_ws(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    if !is_loopback(peer) || !auth(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    ws.on_upgrade(move |s| ws_client(s, st)).into_response()
}
/// One line at startup about where stored values live (18 November 2026). The
/// store returns a backend name, a count and a reason word and logs nothing
/// itself, so no name and no value has a path into this line.
fn note_secret_store(started: secrets::Startup) {
    let (backend, moved, reason) = started;
    tracing::debug!("Retinue's stored values live in {}.", backend);
    match reason {
        "moved" => tracing::info!("Retinue moved {moved} stored values into the system keyring."),
        "keyring" => tracing::info!("Retinue keeps stored values in the system keyring."),
        "not-moved" => tracing::warn!("Retinue could not move every stored value into the keyring, so this run keeps using the owner-only files."),
        "locked" => tracing::info!("Retinue's keyring is locked, so stored values stay in the owner-only files."),
        _ => {}
    }
}

/// Where a start spends its time before the ready line, for the log. A step
/// name and milliseconds only: no paths, no count of anything the owner wrote.
/// The log file is opened part-way through the start, so the steps before that
/// are held and written once it exists.
struct StartupClock {
    last: Instant,
    logging: bool,
    held: Vec<(&'static str, u64)>,
}

impl StartupClock {
    fn new() -> Self {
        Self { last: Instant::now(), logging: false, held: Vec::new() }
    }
    /// Records one finished step.
    fn step(&mut self, name: &'static str) {
        let now = Instant::now();
        let elapsed_ms = now.duration_since(self.last).as_millis().min(u64::MAX as u128) as u64;
        self.last = now;
        if self.logging {
            log_startup_step(name, elapsed_ms);
        } else {
            self.held.push((name, elapsed_ms));
        }
    }
    /// The log file exists now: write what was held, then every later step.
    fn logging_started(&mut self) {
        self.logging = true;
        for (name, elapsed_ms) in std::mem::take(&mut self.held) {
            log_startup_step(name, elapsed_ms);
        }
    }
}

fn log_startup_step(name: &'static str, elapsed_ms: u64) {
    tracing::info!(step = name, elapsed_ms = elapsed_ms, "start-up step finished");
}

/// The first line a daemon writes, before it opens its database: the shell uses
/// it to tell a slow start from a dead one (see `DaemonStarting`).
fn print_starting_line() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    println!(
        "{}",
        serde_json::to_string(&DaemonStarting {
            message_type: DAEMON_STARTING_TYPE.to_string(),
            protocol_version: PROTOCOL_VERSION,
        })?
    );
    std::io::stdout().flush()?;
    Ok(())
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;
    // 20 November 2026: the shell killed every start that took more than ten
    // seconds, and the work done so far with it. This line, written before the
    // database is touched, proves the process is alive and working, so the
    // shell waits for the ready line instead.
    print_starting_line()?;
    let mut clock = StartupClock::new();
    // Only shell-launched daemons opt in. Hold the Windows process handle,
    // rather than polling a pid that can be reused after the shell crashes.
    let (parent_sender, mut parent_gone) = tokio::sync::oneshot::channel::<()>();
    let mut parent_sender = Some(parent_sender);
    if let Some(pid) = std::env::var_os("RETINUE_PARENT_PID") {
        let pid: u32 = pid.to_str().ok_or("Invalid parent pid")?.parse()?;
        if pid == 0 || pid == std::process::id() { return Err("Invalid parent pid".into()); }
        let sender = parent_sender.take().unwrap();
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
                fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
                fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
            }
            // SYNCHRONIZE only: no process memory access or termination rights.
            let handle = unsafe { OpenProcess(0x0010_0000, 0, pid) };
            if handle.is_null() { return Err("The desktop parent process is unavailable.".into()); }
            let handle = handle as usize;
            std::thread::spawn(move || {
                let handle = handle as *mut std::ffi::c_void;
                unsafe { WaitForSingleObject(handle, u32::MAX); CloseHandle(handle); }
                let _ = sender.send(());
                // Bound cleanup even if an adapter is stuck during shutdown.
                std::thread::sleep(Duration::from_secs(5));
                std::process::exit(0);
            });
        }
        #[cfg(unix)]
        std::thread::spawn(move || {
            extern "C" { fn getppid() -> u32; }
            while unsafe { getppid() } == pid { std::thread::sleep(Duration::from_millis(250)); }
            let _ = sender.send(());
            std::thread::sleep(Duration::from_secs(5));
            std::process::exit(0);
        });
    }
    // Keep the sender alive when launched without a shell; that path must not
    // interpret a dropped oneshot sender as a parent exit.
    let _standalone_parent_sender = parent_sender;
    clock.step("parent-watch");
    // 17 November 2026: the default now follows the host's own rule (XDG on
    // Unix), so a systemd-started daemon does not write to the temp folder.
    let db_path = paths::database();
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?
    }
    let data_dir = db_path.parent().map(PathBuf::from);
    clock.step("database-location");
    // `Storage::open` is the step that reads the whole file on a large
    // database: its version check and read-index setup read every page.
    let db = Arc::new(Storage::open(db_path)?);
    clock.step("storage-open");
    // FIX39 P12: the rolling log file. Level `info` unless the hidden
    // `diagnostics.logLevel` setting says `debug` (or `RUST_LOG` overrides).
    let log_level = db
        .settings()
        .ok()
        .and_then(|settings| settings.get(diagnostics::LOG_LEVEL_SETTING).and_then(Value::as_str).map(str::to_owned))
        .filter(|level| level == "debug")
        .unwrap_or_else(|| "info".to_string());
    clock.step("log-level");
    let _log_guard = data_dir.as_deref().and_then(|dir| diagnostics::init_logging(dir, &log_level));
    clock.logging_started();
    // Lane B4 (11 December 2026): end providers a previous daemon left behind,
    // before this one can start any of its own. Only a record Retinue wrote for
    // its own launch authorises a kill, matched by pid and start time; an agent
    // the owner started in a terminal has no record and is never touched. The
    // record directory and the sweep are T3 Code's `providerProcesses.ts`.
    if let Some(dir) = data_dir.as_deref() {
        retinue_process::ownership::set_directory(dir.join("provider-processes"));
        let swept = retinue_process::ownership::sweep_configured();
        if swept.records > 0 {
            tracing::info!(
                records = swept.records,
                killed = swept.killed,
                kept = swept.kept,
                unreadable = swept.unreadable,
                "provider process records swept at start-up"
            );
        }
    }
    let recovery = db.recover_restart_state()?;
    clock.step("restart-recovery");
    let recovered_sessions = recovery.sessions;
    let closed_cards = recovery.closed_cards;
    // A failure saved after its turn had already completed is a stale label,
    // not a failed turn: the latest genuine terminal outcome wins.
    let repaired_sessions = db.repair_stale_failed_sessions()?;
    clock.step("stale-failure-repair");
    let token = new_capability();
    let (events, _) = broadcast::channel(1024);
    let adapters = Arc::new(Adapters {
        acp: Arc::new(AcpAdapter::default()),
        codex: Arc::new(CodexAdapter::default()),
        claude: Arc::new(ClaudeAdapter::default()),
    });
    let (delete_armed, delete_waits) = tokio::sync::mpsc::unbounded_channel();
    let st = AppState {
        token: Arc::new(token.clone()),
        started: Instant::now(),
        db,
        events,
        runtimes: Arc::new(RwLock::new(Vec::new())),
        catalog: Arc::new(catalog::CatalogCache::default()),
        discovery: Arc::new(Mutex::new(None)),
        adapters,
        sessions: Arc::new(Mutex::new(Handles::default())),
        active_turns: Arc::new(Mutex::new(HashMap::new())),
        turn_admitted: Arc::new(tokio::sync::Notify::new()),
        session_cancelled: Arc::new(tokio::sync::Notify::new()),
        project_setup_limit_ms: Arc::new(std::sync::atomic::AtomicU64::new(0)),
        delete_armed: Arc::new(delete_armed),
        denied_turns: Arc::new(Mutex::new(HashSet::new())),
        accepted_turns: Arc::new(Mutex::new(HashSet::new())),
        delivery: Arc::new(delivery::Pending::default()),
        session_gates: Arc::new(Mutex::new(HashMap::new())),
        deleted_sessions: Arc::new(Mutex::new(HashSet::new())),
        quota_poll_gate: Arc::new(Mutex::new(QuotaPollGate::default())),
        spent: Arc::new(spent_accounts::SpentAccounts::default()),
        background: Arc::new(background_work::Live::default()),
        stopping: Arc::new(tokio::sync::Notify::new()),
        team: Arc::new(team::Team::default()),
        queue: Arc::new(queue::Queue::default()),
        groups: Arc::new(groups::Groups::default()),
        automations: Arc::new(automations::Automations::default()), outside: Arc::new(outside::Outside::default()),
        external: Arc::new(external::External::default()),
        memory: Arc::new(memory::Memory::default()),
        knowledge: Arc::new(knowledge::Knowledge::default()),
        skills: Arc::new(skills::Skills::default()),
        backup_previews: Arc::new(backup::BackupPreviews::default()),
        remote: Arc::new(remote::RemoteState::new()),
        web: Arc::new(web::WebState::default()),
        machines: Arc::new(machines::Machines::default()),
        activation_locks: Arc::new(Mutex::new(HashMap::new())),
        starting_cancels: Arc::new(Mutex::new(HashSet::new())),
        warm_lru: Arc::new(Mutex::new(Vec::new())),
        attention: Arc::new(attention::Attention::default()),
        preview: Arc::new(preview::Preview::default()),
        computer: Arc::new(computer::Computer::default()),
        browser: Arc::new(browser::Browser::default()),
        owner_computer: Arc::new(owner_computer::OwnerComputer::default()),
        channels: Arc::new(channels::Channels::default()),
        console: Arc::new(console::Console::default()),
        follow_up: Arc::new(follow_up::FollowUp::default()),
        // The file lives beside the database, in the owner's data folder. It
        // holds no secret: executable paths, sizes, versions and one boolean.
        probe_cache: Arc::new(Mutex::new(retinue_runtime::ProbeCache::at(data_dir.as_ref().map(|dir| dir.join("runtime-probes.json"))))),
        first_request: Arc::new(FirstRequest::default()),
        agent_install: Arc::new(agent_install::Installs::default()),
        terminal: Arc::new(terminal::Terminals::new()),
        telemetry: Arc::new(telemetry::Telemetry::default()),
    };
    // A send right after boot must not fail with "runtime is not installed":
    // show the saved roster until discovery replaces it. `validate_spawn_target`
    // still guards a missing executable.
    //
    // 11 November 2026: Claude Code, Codex and OpenCode are always on and every
    // other provider starts off, applied once and never over what the owner
    // already uses (see `provider_gate`).
    if provider_gate::apply_defaults(&st.db).is_err() { tracing::warn!("provider defaults could not be saved"); }
    // 3 December 2026: the owner kept five coding agents. Pi's keys never reach a
    // kept child again, so Retinue deletes its own `Retinue/pi/*` entries once.
    // 29 December 2026: this runs after the ready line, beside the
    // endpoint files, so cold start never waits on the credential store.
    // 30 December 2026: an existing CEO still on an earlier default instruction
    // text gets the corrected one; text the owner edited is never touched.
    if router::upgrade_ceo_instructions(&st) {
        tracing::info!("upgraded the CEO's stored default instructions");
    }
    load_saved_runtimes(&st).await?;
    clock.step("saved-runtimes");
    // 22 November 2026: only a queue that may safely go on is sent after a
    // restart; the rest stay paused (and the lists show them).
    match st.db.queue_startup_review() {
        Ok(rows) => { let (send, hold) = queue::startup_split(rows, chrono::Utc::now()); st.queue.mark_startup_paused(hold); st.queue.set_resume_after_start(send); }
        Err(_) => { if let Ok(paused) = st.db.queue_paused_sessions() { st.queue.mark_startup_paused(paused); } }
    }
    clock.step("queue-paused");
    // 20 November 2026: state left by the previous process is settled *before*
    // the ready line, because these steps reconcile whatever looks unfinished.
    // After the ready line the window can start turns, tasks and automations,
    // and a reconciliation running then would mark that fresh work as a
    // leftover of the restart. The measured cost of these steps is small; the
    // slow part of a start is `Storage::open`.
    settle_previous_process(&st).await;
    clock.step("restart-reconciliation");
    // Native approval and question cards left pending by the previous process
    // cannot be answered any more: the adapter that raised them is gone. Each is
    // announced as expired and its conversation gets one content-free note, so a
    // card that still looked answerable does not outlive the process that could
    // act on it. This stays before the ready line: the window's first snapshot
    // must not show a card it cannot answer.
    for card in &closed_cards {
        st.emit("permission.resolved", json!({"permissionId":card["id"],"sessionId":card["sessionId"],"choice":"expired","status":"expired","reason":"daemon_restarted"})).await;
    }
    let mut noted: HashSet<&str> = HashSet::new();
    for card in &closed_cards {
        let session_id = card["sessionId"].as_str().unwrap_or("");
        if session_id.is_empty() || !noted.insert(session_id) { continue; }
        team::note(&st, session_id, "Retinue restarted, so this request is no longer waiting. Ask again if it still matters.", json!({"kind":"permission_expired","reason":"daemon_restarted"})).await;
    }
    for id in recovered_sessions.into_iter().chain(repaired_sessions) {
        if let Ok(session) = st.db.session_event_summary(&id) {
            st.emit("session.changed", session).await;
        }
    }
    clock.step("restart-announcements");
    let app = Router::new()
        .route("/v1/rpc", post(main_rpc))
        .route("/v1/events", get(start_ws))
        // The computer's screen, framed by the app: its own route, proved by a
        // per-window ticket rather than the daemon capability.
        .merge(computer::view_routes())
        .with_state(st.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    *st.team.address.lock().unwrap() = Some(addr.to_string());
    if let Some(dir) = data_dir.as_deref() { secrets::sweep_leftovers(dir); if let Some(started) = secrets::set_data_folder(dir) { note_secret_store(started); } computer::sweep_endpoints(dir); browser::sweep_endpoints(dir); owner_computer::sweep_endpoints(dir); team::Team::sweep_endpoints(dir); }
    *st.team.data_dir.lock().unwrap() = data_dir;
    // The data folder is restricted to the owner, and stale bridge endpoints are
    // gone, before anything is served from them.
    sandbox::at_startup(&st);
    // 29 December 2026: this run's endpoint files and the one-time Pi
    // key cleanup moved to `resume_after_ready`; the window's first request
    // needs neither and the per-conversation writes cost cold start.
    console::startup(&st);
    // 21 November 2026: the version folders beyond the current one and the one
    // kept for going back, and any staging folder a crash left. An in-use file is
    // skipped and retried next start.
    agent_install::startup(&st);
    // The outside-session hook needs this run's address and token, and an MCP
    // client needs its endpoint, so both are written before the ready line.
    outside::startup(&st);
    // Wave 14: a fresh token and endpoint file for the Retinue MCP, when it is on.
    external::startup(&st);
    external::watch_endpoint(&st);
    // Issue #15: the outbound task-list webhook's delivery loop, idle until the
    // owner turns it on.
    external_webhook::start(&st);
    clock.step("endpoints");
    println!("{}", ready_line(paths::headless(), &addr.to_string(), &token));
    use std::io::Write;
    std::io::stdout().flush()?;
    clock.step("ready-line");
    // 12 December 2026: opt-in telemetry. Off unless the owner turned it on; the
    // sender starts after the ready line, so a due batch never delays start-up.
    telemetry::start(&st);
    // 20 November 2026: the cleanup of rows and events stored before this
    // version. Spawned only after the ready line, and its own first pass waits
    // longer still, so it never sits in the window's way at start-up.
    upkeep::start_at_boot(&st);
    // 21 November 2026: the whole-file check, which used to read every page
    // before the ready line. Same rule: after the ready line, at low priority,
    // and at most once a day (or once per change to the file).
    integrity::start_at_boot(&st);
    // 20 November 2026: everything below this line is work the window's first
    // requests do not need. It used to run before the ready line, so on a large
    // database the shell waited for all of it; now it runs at once, in the
    // background, in the same order, so each guarantee the comments describe
    // still holds.
    let after_ready = st.clone();
    tokio::spawn(async move { resume_after_ready(after_ready, delete_waits).await; });
    let shutdown = st.stopping.clone();
    tokio::select! {r=axum::serve(listener,app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(async move{shutdown.notified().await}).into_future()=>r?,_=stop_signal()=>{},_= &mut parent_gone=>{}}
    // Remove Retinue's own UPnP mapping before the process exits, so no router
    // is left forwarding the port after Remote has stopped.
    remote::shutdown(&st).await;
    console::shutdown(&st);
    // Lane B (28 November 2026): no shell outlives the daemon.
    terminal::shutdown(&st).await;
    let sessions = st.sessions.lock().await.take();
    for (_, s) in sessions {
        let _ = s.adapter.close_session(&s.handle).await;
    }
    st.adapters.acp.shutdown().await;
    st.adapters.codex.shutdown().await;
    st.adapters.claude.shutdown().await;
    Ok(())
}

/// Resolves when the system asks this process to stop: Ctrl+C, and on Unix also a
/// terminate (systemd, `docker stop`, a log-out) or a closed terminal. Each takes the
/// same way out as Quit, so agents, shells and the router mapping are not left behind.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let (Ok(mut terminate), Ok(mut hangup)) = (signal(SignalKind::terminate()), signal(SignalKind::hangup())) {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {}, _ = hangup.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// 20 November 2026: settle what the previous process left behind, before the
/// ready line lets a new request in. Every step here reads rows that look
/// unfinished, so none of it may run once the window can start a fresh turn,
/// task or automation: that new work would be read as a leftover of the restart
/// and marked ambiguous or interrupted.
async fn settle_previous_process(st: &AppState) {
    // A run interrupted by an unclean exit is not a failure; leave its session.
    let _ = st.db.automation_interrupt_running();
    // Durable tasks: ambiguous claims become needs_you (never a duplicate
    // spawn) and queued work is resumed once.
    tasks::startup(st).await;
    // Wave 12, part B: the team queue is durable, so boot offers every message
    // that was still waiting for a busy teammate. This runs before the drain
    // that starts after the ready line, which dedupes against what is waiting.
    st.team.restore_persisted_queue(st).await;
    // 14 December 2026: the same durable queue carries waiting group turns; their
    // per-group wave order is rebuilt beside it, so a restart keeps the order.
    groups::restore(st);
    // FIX47: a lane that was live when the daemon stopped gets its turn's own
    // outcome or an honest `interrupted`, and waiting briefs go back in the queue
    // (they are drained once below, after the team address exists).
    delegations::startup(st).await;
    // Drop automatic retries that missed their window while the daemon was down.
    retry::reconcile_restart(st).await;
    // Now that it is known what resumes by itself, the group threads say what does not.
    groups::reconcile_restart(st).await;
}

/// Finish a scheduled conversation deletion when its 8-second Undo deadline
/// passes. The loop sleeps until the earliest stored deadline (or a 60 s
/// fallback) and is woken at once when `session.delete.schedule` stores a new
/// one. `experiments::delete_due` reads the due rows itself, so a late wake only
/// means a late delete, never a lost one.
async fn delete_loop(st: AppState, mut armed: tokio::sync::mpsc::UnboundedReceiver<()>) {
    loop {
        let next = st.db.next_session_delete_deadline().unwrap_or(None);
        let now = Utc::now().timestamp_millis();
        let wait = next
            .map(|deadline| std::time::Duration::from_millis(deadline.saturating_sub(now).clamp(0, 60_000) as u64))
            .unwrap_or(std::time::Duration::from_secs(60));
        let notified = armed.recv();
        tokio::pin!(notified);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            // A new schedule: recompute, because it may be sooner than the sleep.
            _ = &mut notified => continue,
            _ = st.stopping.notified() => break,
        }
        experiments::delete_due(&st).await;
        // A delete that could not finish keeps its due row; do not spin on it.
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

/// 20 November 2026: the start-up work the window's first requests do not need.
/// It runs once the ready line is out, in the same order it ran in before, so
/// every guarantee the comments describe still holds. Everything that reconciles
/// state left by the previous process stays *before* the ready line instead (see
/// `run`): it would read fresh work as a leftover of the restart.
async fn resume_after_ready(st: AppState, delete_waits: tokio::sync::mpsc::UnboundedReceiver<()>) {
    // 29 December 2026: work the window's first request does not need.
    // One endpoint file per live conversation, and the one-time removal of
    // Retinue's old Pi keys, both run off the async threads after the ready
    // line: cold start no longer waits on a credential store or on one fs write
    // per conversation (201 files, about 400 ms, in `perf-gate`'s seed).
    {
        let mint = st.clone();
        tokio::task::spawn_blocking(move || team::Team::mint_endpoints(&mint));
        let db = st.db.clone();
        tokio::task::spawn_blocking(move || retired::startup(&db));
    }
    // Wave 2: the folders this wave keeps its disposables in are swept of old
    // files. Age-based, so nothing this process just wrote is touched.
    scratch::prune(&st);
    tool_output::prune(&st);
    stash::prune_restored(&st);
    git_ops::prune_reverted(&st);
    // FIX47: the deliveries a restart restored have a team address now, so one
    // drain can start them (the same fast path every turn ending uses).
    let restored_queue = st.clone();
    tokio::spawn(async move {
        team::drain_queued_deliveries(&restored_queue, None).await;
        groups::drain(&restored_queue).await;
    });
    let resumed = st.clone();
    let resume_queues = st.queue.take_resume_after_start();
    tokio::spawn(async move {
        for session_id in resume_queues {
            if !team::session_busy(&resumed, &session_id).await { queue::drain_next(&resumed, &session_id, true).await; }
        }
    });
    tokio::spawn(retry::sweep_loop(st.clone()));
    // 4 December 2026: the one automatic resend of a message the provider
    // proved absent runs here, outside the turn forwarder's own future.
    tokio::spawn(delivery::sweep_loop(st.clone()));
    // 4 December 2026: a wall-clock jump that the monotonic clock did not see
    // means the machine slept; idle provider processes are replaced on the next
    // prompt instead of being reused.
    tokio::spawn(sleep_watch::sleep_watch_loop(st.clone()));
    // 16 November 2026: a chat channel that still has its credential picks up
    // polling again, so a restart does not silently stop the owner's chat.
    channels::start_at_boot(&st).await;
    // The browser's contexts are closed when their turn ends or after ten idle
    // minutes, wherever the owner goes next.
    tokio::spawn(browser::sweep_loop(st.clone()));
    tokio::spawn(quota_poll_loop(st.clone(), st.events.subscribe()));
    tokio::spawn(queue::due_loop(st.clone()));
    // 14 December 2026: a queued message left waiting past the owner's limit is
    // discarded with one content-free notice, and a conversation settled longer
    // than the owner's limit is deleted (off by default). Both run their first
    // pass at start.
    tokio::spawn(queue::stale_loop(st.clone()));
    tokio::spawn(settled::auto_delete_loop(st.clone()));
    // 10 December 2026 (reliability items 4 and 7): an idle conversation's
    // provider process is probed for free once a minute and retired after half an
    // hour without a turn; the next prompt reopens it with resume.
    tokio::spawn(sessions::liveness_loop(st.clone()));
    tokio::spawn(sessions::idle_sweep_loop(st.clone()));
    tokio::spawn(automations::sweep_loop(st.clone()));
    // Phase 2: pending generated images are looked for every two seconds, so a
    // file that lands after its turn ended still reaches the transcript.
    let media_state = st.clone();
    tokio::spawn(async move { media::sweep_loop(media_state).await; });
    // Lane 7: the local dev servers a conversation started are re-read every two
    // seconds for as long as a client is watching that conversation.
    let preview_state = st.clone();
    tokio::spawn(async move { preview::sweep_loop(preview_state).await; });
    // 10 December 2026 (reliability item 7): the 8-second Undo delete waits on
    // its own deadline (and a wake from `session.delete.schedule`) instead of a
    // 250 ms sweep. A delete left by the previous process is due at boot, so the
    // first iteration runs at once; shutdown finishes the rest.
    tokio::spawn(delete_loop(st.clone(), delete_waits));
    let discovery_state = st.clone();
    tokio::spawn(async move {
        if refresh_runtime_discovery(&discovery_state, discover_enabled(&discovery_state)).await.is_err() {
            tracing::warn!("runtime discovery could not be persisted");
        } else {
            // 21 November 2026 (performance item 7): warm only the providers the
            // conversations at launch use. Every other catalog waits for the
            // window to open one of its conversations, or for the idle pass
            // below, so a start does not begin a CLI for a bot nobody opens.
            catalog::prewarm_wanted(&discovery_state).await;
            discovery_state.first_request.wait(std::time::Duration::from_secs(15)).await;
            // The rest, two at a time, once the window has asked for its first
            // conversation (or 15 s have passed when nothing did), so model and
            // effort switching stays instant in a long session.
            catalog::prewarm_all(&discovery_state).await;
        }
    });
    // Remote mode: start the gateway if it was on, and record the Tailscale
    // state either way. A problem becomes a status the page explains.
    let remote_state = st.clone();
    tokio::spawn(async move { remote::start_at_boot(&remote_state).await; });
    // Retinue Web: the listener comes back if the owner left it on.
    let web_state = st.clone();
    tokio::spawn(async move { web::start_at_boot(&web_state).await; });
    let machines_state = st.clone();
    tokio::spawn(async move { machines::start_at_boot(&machines_state).await; });
    // Phase 4: every project's repository identity is read once, off the runtime, so a project
    // registered before this version can be found on another machine. `project.list` never runs git.
    let identity_state = st.clone();
    tokio::spawn(async move { repo_identity::sweep(&identity_state).await; });
}

/// Worker threads get 8 MiB of stack. The prompt path is a deep async state
/// machine, and in a debug build (the dev app runs one) its frames outgrew the
/// 2 MiB default: the daemon overflowed on shutdown in Wave 14. Release frames
/// are far smaller; unused stack costs only address space.
const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

fn main() {
    // First, so the shell probe below and everything started later get the owner's
    // environment and not the AppImage's (23 December 2026).
    retinue_process::appimage::restore_process_environment();
    // 28 November 2026 (Linux port): a GUI- or systemd-started daemon inherits
    // its launcher's PATH, which usually lacks `~/.local/bin`, `~/.bun/bin` and
    // version-manager folders where npm and bun put the coding-agent CLIs. Read
    // the owner's login shell PATH once, here, before any thread exists. A
    // terminal sub-command (the console client, the stdio bridges, `--version`)
    // never pays for the probe.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !cli_only(&args) {
        retinue_runtime::hydrate_login_shell_path();
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().expect("the async runtime could not start");
    runtime.block_on(daemon_main());
}

/// Whether the first argument names a terminal sub-command rather than the
/// server: `daemon_main` runs these and exits, and none may wait on a shell.
fn cli_only(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some("--version")
            | Some("-V")
            | Some("pair")
            | Some("remote")
            | Some("status")
            | Some("settings")
            | Some("agents")
            | Some("bot")
            | Some("mcp-bridge")
            | Some("mcp-server")
            | Some("computer-server")
            | Some("owner-server")
            | Some("browser-server")
    )
}

#[cfg(test)]
mod cli_only_tests;

/// The one line a parent process reads from stdout. On a headless host that line goes wherever
/// systemd sends stdout, and the shipped unit appends it to `retinued.log`: the capability must
/// never reach a file or a log (`AGENTS.md`, `docs/remote/THREAT_MODEL.md` section 16), and nothing
/// on such a host needs it, because the console (`console.rs`) has a token of its own. A daemon the
/// desktop shell started still receives it, unchanged.
fn ready_line(headless: bool, address: &str, capability: &str) -> String {
    if headless {
        return json!({
            "type": "retinued.ready",
            "protocolVersion": PROTOCOL_VERSION,
            "address": address,
        })
        .to_string();
    }
    serde_json::to_string(&DaemonReady {
        message_type: DAEMON_READY_TYPE.into(),
        protocol_version: PROTOCOL_VERSION,
        address: address.to_string(),
        capability: capability.to_string(),
    })
    .expect("the ready line holds only strings and a number")
}

async fn daemon_main() {
    // `retinued --version`: what the install guide asks first.
    if matches!(std::env::args().nth(1).as_deref(), Some("--version") | Some("-V")) {
        println!("retinued {} (protocol {})", env!("CARGO_PKG_VERSION"), PROTOCOL_VERSION);
        return;
    }
    // 17 November 2026 (multi-device piece 8): the console of a headless host.
    // `retinued pair …`, `retinued remote on|off`, `retinued status` talk to the
    // daemon already running here, over its loopback API, with the console token
    // a headless start writes (`console.rs`). 19 November 2026: `settings`,
    // `agents` and `bot` are the same client, for the host a window used to set
    // up.
    if matches!(std::env::args().nth(1).as_deref(), Some("pair") | Some("remote") | Some("status") | Some("settings") | Some("agents") | Some("bot") | Some("web")) {
        let args: Vec<String> = std::env::args().skip(1).collect();
        std::process::exit(console::run_cli(&args).await);
    }
    if std::env::args().nth(1).as_deref() == Some("mcp-bridge") {
        mcp_bridge::run().await;
        return;
    }
    // Wave 14: `retinued mcp-server --endpoint <file>`, the stdio server an outside
    // Claude Code session runs (from the copy Retinue keeps in its data folder).
    if std::env::args().nth(1).as_deref() == Some("mcp-server") {
        let args = std::env::args().skip(2).collect::<Vec<_>>();
        let Some(endpoint) = args.iter().position(|arg| arg == "--endpoint").and_then(|at| args.get(at + 1)) else {
            eprintln!("usage: mcp-server --endpoint <file>");
            std::process::exit(2);
        };
        mcp_bridge::run_external(std::path::PathBuf::from(endpoint)).await;
        return;
    }
    // The linked computer's bridge: `retinued computer-server --endpoint <file>`.
    // The provider starts it with the conversation's own run; it reads the daemon
    // address and a per-conversation capability from that user-only file.
    if std::env::args().nth(1).as_deref() == Some("computer-server") {
        let args = std::env::args().skip(2).collect::<Vec<_>>();
        let Some(endpoint) = args.iter().position(|arg| arg == "--endpoint").and_then(|at| args.get(at + 1)) else {
            eprintln!("usage: computer-server --endpoint <file>");
            std::process::exit(2);
        };
        mcp_bridge::run_computer(std::path::PathBuf::from(endpoint)).await;
        return;
    }
    // Phase C: `retinued owner-server --endpoint <file>`, the owner's own
    // computer's tools for one conversation. Same shape, same capability.
    if std::env::args().nth(1).as_deref() == Some("owner-server") {
        let args = std::env::args().skip(2).collect::<Vec<_>>();
        let Some(endpoint) = args.iter().position(|arg| arg == "--endpoint").and_then(|at| args.get(at + 1)) else {
            eprintln!("usage: owner-server --endpoint <file>");
            std::process::exit(2);
        };
        mcp_bridge::run_owner(std::path::PathBuf::from(endpoint)).await;
        return;
    }
    // The browser's bridge: `retinued browser-server --endpoint <file>`, same
    // shape as the computer's, for the browser on that computer.
    if std::env::args().nth(1).as_deref() == Some("browser-server") {
        let args = std::env::args().skip(2).collect::<Vec<_>>();
        let Some(endpoint) = args.iter().position(|arg| arg == "--endpoint").and_then(|at| args.get(at + 1)) else {
            eprintln!("usage: browser-server --endpoint <file>");
            std::process::exit(2);
        };
        mcp_bridge::run_browser(std::path::PathBuf::from(endpoint)).await;
        return;
    }
    if let Err(error) = retinue_usage::shipped_official_price_rules() {
        eprintln!("official price table validation failed: {error}");
        std::process::exit(1);
    }
    if let Err(e) = run().await {
        eprintln!("retinued failed: {e}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod media_tests;
// Wave 2 (nod adoption, 17 November 2026), safety and providers: the data
// folder's permissions, a scratch folder per conversation, what a bot can reach,
// head-and-tail output caps, the per-model failure ledger and the catalogue cues.
mod sandbox;
mod scratch;
mod reach;
mod tool_output;
mod model_health;
mod model_cues;

#[cfg(test)]
mod import_tests;

#[cfg(test)]
mod phase2a_tests;

/// 20 November 2026: what the shell needs from a start before it can talk to the
/// daemon, and where the rest of the start runs. The rules live in
/// `apps/desktop/src-tauri/src/lib.rs` (`await_bootstrap`).
#[cfg(test)]
mod readiness_tests;

/// FIX39 P12: local diagnostics. The export test proves end to end that message
/// text, command text, tokens and credentials never reach the log file or the
/// zip; the static test proves no daemon log call site passes user text.
#[cfg(test)]
mod fix39_p12_tests;

/// FIX39 P5 (items 13, 16, 19): the bot lock, the composer's bot-level write and
/// a conversation's own permission pin. The auditor asked for one daemon test
/// per row of the writer table in `docs/history/fix-39/p5-report.md`; the test names here
/// match that table.
#[cfg(test)]
mod fix39_p5_tests;

/// FIX39 package P6 tests: parallel conversations (item 18), context recovery
/// (item 20), the delegated task's project (item 19.4) and tags (item 21).
#[cfg(test)]
mod fix39_p6_tests;

/// 24 December 2026: a listener serves one provider handle and leaves the next one alone.
#[cfg(test)]
mod turn_listener_tests;

/// 25 December 2026: stopping a turn and closing a conversation, whoever asks.
#[cfg(test)]
mod stop_and_close_tests;

/// 14 December 2026: the size gate on the MCP tool list (`t3code.md` item 10).
#[cfg(test)]
mod mcp_tool_budget_tests;
#[cfg(test)]
mod system_prompt_tests;

/// 14 December 2026: task custody (`employee-ades.md` idea 10), one test per
/// caller.
#[cfg(test)]
mod tasks_custody_tests;
