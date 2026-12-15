//! Wave 14: the Retinue MCP. An MCP server that lets a Claude Code session the
//! owner started outside Retinue see and drive the running app: list bots,
//! projects and conversations, start or continue a conversation (optionally in
//! its own git worktree), steer or stop it, wait for the reply, answer
//! approvals and read turn metrics.
//!
//! It is opt-in and off by default. `external.enable` (with `confirm: true`)
//! makes a token that can do nothing else (never the daemon capability), writes
//! the endpoint file `{address, token}` in the data folder and copies the daemon
//! executable to `retinue-mcp.exe` beside it, so the long-lived stdio process
//! never locks the installed `retinued.exe`. The client runs
//! `retinue-mcp.exe mcp-server --endpoint <file>`; that forwards to the `ext.*`
//! route in `main_rpc`, which accepts only this token and only while the switch
//! is on. What a client may do depends on the level the owner chose: `viewer`
//! (read), `chat` (send, steer, stop) or `operator` (worktrees, bots, approvals).
//!
//! Nothing that carries message text is logged or put in an activity line. Tool
//! results are allowlisted fields: never environment values, profiles, tokens or
//! the capability.

use crate::{agent_error, derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};

#[path = "external_clients.rs"]
mod clients;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Mutex as StdMutex,
    time::{Duration, Instant},
};

/// The stored switch. Not settable through `settings.set`.
pub const ENABLED: &str = "mcp.external.enabled";
/// The stored level. Not settable through `settings.set`.
pub const TIER: &str = "mcp.external.tier";
/// The owner's switch for Full access (`bypass`) through the MCP. Not settable through `settings.set`.
pub const ALLOW_FULL_ACCESS: &str = "mcp.external.allowFullAccess";
/// The owner's opt-out from the deletion card (13 December 2026): off unless
/// set, it only applies to a conversation that already has Full access.
pub const ALLOW_DELETION_WITHOUT_ASKING: &str = "mcp.allowDeletionWithoutAsking";
/// The most actions `retinue_actions` lists in one answer, and the most
/// characters of purposes it carries. The answer names how many matched.
const ACTION_LIST_MAX: usize = 120;
const ACTION_LIST_CHARS: usize = 24_000;
/// The longest `action` parameter `retinue_call` accepts.
const ACTION_NAME_MAX: usize = 80;
/// The most settings `list_settings` lists in one answer, the most characters it
/// carries, and the longest value it shows. A longer value is not shown.
const SETTINGS_LIST_MAX: usize = 100;
const SETTINGS_LIST_CHARS: usize = 24_000;
const SETTING_VALUE_CHARS: usize = 2_000;
/// How deep a `params` value is walked for a credential field or Full access.
/// The handlers read a fixed set of keys, never more than a few levels; the cap
/// keeps a deliberately deep shape from making the guard expensive.
const PARAM_DEPTH: usize = 8;
/// The endpoint file's name inside the data folder.
const ENDPOINT_FILE: &str = "mcp-external.json";
/// The bridge copy's name inside the data folder.
const BRIDGE_FILE: &str = if cfg!(windows) { "retinue-mcp.exe" } else { "retinue-mcp" };
/// `external.changed` for ordinary calls goes out at most this often.
const BROADCAST_EVERY: Duration = Duration::from_secs(5);
/// The longest `wait_for_turn` or `wait_for_any` may wait. It was 600 s, so a
/// caller watching several lanes spent hours in blind ten-minute stretches.
const MAX_WAIT_SECS: u64 = 3_600;
/// A safety net for a state change that did not wake a waiter. The normal path
/// is [`External::changed`]; this is deliberately slow and is not a poll.
const WAIT_STEP: Duration = Duration::from_secs(5);
/// The default `wait_for_any` wait: one hour is the cap, but a caller usually
/// wants an answer within a turn's ordinary length.
const DEFAULT_ANY_WAIT_SECS: u64 = 900;
/// The longest message text one `send_message` or `steer` may carry.
const MAX_TEXT_CHARS: usize = 100_000;
/// The most text one message returned by `read_conversation` carries.
const MAX_MESSAGE_CHARS: usize = 30_000;
/// The most text one `command` or `output` of a far tool step carries.
const TOOL_DETAIL_CHARS: usize = 4_000;

// ---------------------------------------------------------------------------
// State and levels

/// In-memory state: the token for this daemon run (none while off), the last
/// client that said hello and the last call.
#[derive(Default)]
pub struct External {
    clients_lock: tokio::sync::Mutex<()>,
    client_errors: StdMutex<std::collections::HashMap<&'static str, String>>,
    #[cfg(test)]
    client_fixture: StdMutex<Option<clients::Environment>>,
    token: StdMutex<Option<String>>,
    last_call_at: StdMutex<Option<String>>,
    last_client: StdMutex<Option<String>>,
    last_broadcast: StdMutex<Option<Instant>>,
    /// Wakes `wait_for_turn`, `wait_for_any` and `continue_when_done`. The
    /// daemon's `emit` notifies it; a waiter reads the stored state once and
    /// then sleeps on this, not on a timer.
    changed: tokio::sync::Notify,
    /// The turn a conversation just ended with steps still running, by session.
    /// Metadata only: a turn id and the steps' own titles, never their output.
    background: StdMutex<std::collections::HashMap<String, Value>>,
    /// Issue #15: the outbound task-list webhook's queue and receipts.
    pub(crate) webhook: crate::external_webhook::Webhook,
}

impl External {
    /// Whether a bearer value is this run's MCP token.
    pub fn accepts(&self, supplied: &str) -> bool {
        self.token.lock().unwrap_or_else(|poison| poison.into_inner()).as_deref().is_some_and(|token| retinue_security::capability_matches(token, supplied))
    }

    fn set_token(&self, token: Option<String>) {
        *self.token.lock().unwrap_or_else(|poison| poison.into_inner()) = token;
    }

    fn current_token(&self) -> Option<String> {
        self.token.lock().unwrap_or_else(|poison| poison.into_inner()).clone()
    }

    fn client(&self) -> Option<String> {
        self.last_client.lock().unwrap_or_else(|poison| poison.into_inner()).clone()
    }

    fn reset_seen(&self) {
        *self.last_call_at.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
        *self.last_client.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
        *self.last_broadcast.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
    }

    /// Wakes every waiter. Called from `AppState::emit`, so a turn ending, a
    /// permission appearing or a tool completing is seen at once.
    pub(crate) fn changed(&self) {
        self.changed.notify_waiters();
    }

    /// The notification a waiter registers before it reads the state, so a
    /// change between the read and the wait is not lost.
    pub(crate) fn changed_notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.changed.notified()
    }

    pub(crate) fn note_background(&self, session_id: &str, note: Value) {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).insert(session_id.to_owned(), note);
    }

    pub(crate) fn background(&self, session_id: &str) -> Option<Value> {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).get(session_id).cloned()
    }

    /// Takes the note once, for the next prompt's own context block.
    pub(crate) fn take_background(&self, session_id: &str) -> Option<Value> {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).remove(session_id)
    }

    pub(crate) fn clear_background(&self, session_id: &str) {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).remove(session_id);
    }

    pub(crate) fn background_sessions(&self) -> Vec<Value> {
        let mut rows = self.background.lock().unwrap_or_else(|poison| poison.into_inner()).iter()
            .map(|(session_id, note)| json!({"sessionId": session_id, "turnId": note["turnId"], "steps": note["steps"]}))
            .collect::<Vec<_>>();
        rows.sort_by(|a, b| a["sessionId"].as_str().cmp(&b["sessionId"].as_str()));
        rows
    }

}

/// What an agent attached to the Retinue MCP may do. Higher levels include
/// everything below them. `Owner` (13 December 2026) adds app settings, runtime
/// installs, chat channels, Remote, backups and accounts; it is off until the
/// owner chooses it, and it is stored per client like the other levels.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Tier {
    Viewer,
    Chat,
    Operator,
    Owner,
}

impl Tier {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "viewer" => Some(Self::Viewer),
            "chat" => Some(Self::Chat),
            "operator" => Some(Self::Operator),
            "owner" => Some(Self::Owner),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Chat => "chat",
            Self::Operator => "operator",
            Self::Owner => "owner",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Viewer",
            Self::Chat => "Chat",
            Self::Operator => "Operator",
            Self::Owner => "Owner",
        }
    }
}

/// Whether the owner has switched the Retinue MCP on.
pub fn enabled(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings[ENABLED] == true)
}

/// Whether outside sessions may give bots Full access: the owner's switch, and only while the MCP is on.
fn full_access_allowed(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings[ENABLED] == true && settings[ALLOW_FULL_ACCESS] == true)
}

fn tier_of(st: &AppState) -> Tier {
    st.db.settings().ok().and_then(|settings| settings[TIER].as_str().and_then(Tier::parse)).unwrap_or(Tier::Chat)
}

/// A client name made safe to store and show: no control characters, 60 at most.
fn clean(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_control()).take(60).collect::<String>().trim().to_owned()
}

/// The origin mark a message sent through the MCP carries:
/// `{kind:"mcp", client}`, with "MCP" when the client never said its name.
pub fn origin(client: Option<&str>) -> Value {
    let client = client.map(clean).filter(|name| !name.is_empty()).unwrap_or_else(|| "MCP".to_owned());
    json!({"kind": "mcp", "client": client})
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

// ---------------------------------------------------------------------------
// Endpoint file and bridge copy

fn data_dir(st: &AppState) -> Option<PathBuf> {
    st.team.data_dir.lock().unwrap().clone()
}

fn endpoint_path(st: &AppState) -> Option<PathBuf> {
    data_dir(st).map(|dir| dir.join(ENDPOINT_FILE))
}

fn bridge_path(st: &AppState) -> Option<PathBuf> {
    data_dir(st).map(|dir| dir.join(BRIDGE_FILE)).filter(|path| path.is_file())
}

/// Writes the endpoint file the stdio server reads: this run's address and token.
/// Created empty with owner-only permissions before the token bytes are written,
/// matching `computer.rs` and `owner_computer.rs`.
fn write_endpoint(st: &AppState, token: &str) -> Result<(), DispatchError> {
    use std::io::Write;
    let (Some(path), Some(address)) = (endpoint_path(st), st.team.address.lock().unwrap().clone()) else {
        return Err(derr("conflict", "Retinue's data folder is not ready yet.", StatusCode::CONFLICT));
    };
    let body = json!({"address": address, "token": token}).to_string();
    let dir = path.parent().ok_or_else(|| derr("internal", "The Retinue MCP's endpoint file has no folder.", StatusCode::INTERNAL_SERVER_ERROR))?;
    std::fs::create_dir_all(dir)
        .map_err(|_| derr("internal", "The Retinue MCP's endpoint file could not be written.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|_| derr("internal", "The Retinue MCP's endpoint file could not be written.", StatusCode::INTERNAL_SERVER_ERROR))?;
    crate::remote::native::apply_key_permissions(&path);
    file.write_all(body.as_bytes())
        .and_then(|_| file.flush())
        .map_err(|_| derr("internal", "The Retinue MCP's endpoint file could not be written.", StatusCode::INTERNAL_SERVER_ERROR))
}

fn remove_endpoint(st: &AppState) {
    if let Some(path) = endpoint_path(st) { let _ = std::fs::remove_file(path); }
}

/// The executable that is copied. Tests copy a small file instead of the test binary.
#[cfg(not(test))]
fn bridge_source() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

#[cfg(test)]
fn bridge_source() -> Option<PathBuf> {
    Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
}

/// Copies the daemon's own executable to `retinue-mcp.exe` in the data folder.
/// The copy goes to a temporary name first; when the target is locked (a client is
/// running it) the rename fails and the old copy stays, which keeps working because
/// the tools come from the daemon, not from the bridge.
fn copy_bridge(dir: &Path) {
    let Some(source) = bridge_source() else { return };
    let target = dir.join(BRIDGE_FILE);
    let temp = dir.join(format!("{BRIDGE_FILE}.new"));
    if std::fs::copy(&source, &temp).is_err() || std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}

async fn refresh_bridge(st: &AppState) {
    if let Some(dir) = data_dir(st) {
        let _ = tokio::task::spawn_blocking(move || copy_bridge(&dir)).await;
    }
}

/// How often the running service checks that the endpoint file names it.
const ENDPOINT_CHECK: std::time::Duration = std::time::Duration::from_secs(5);

/// Rewrites the endpoint file when it does not name this run's address and
/// token (22 November 2026). The owner's file once pointed at a port nothing
/// listened on, written by another service process that then went away, and
/// every MCP call said "Retinue is not reachable" until a restart. Answers
/// whether it rewrote the file.
pub(crate) fn heal_endpoint(st: &AppState) -> bool {
    if !enabled(st) { return false; }
    let (Some(token), Some(path), Some(address)) = (st.external.current_token(), endpoint_path(st), st.team.address.lock().unwrap().clone()) else { return false };
    let current = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let ours = current.as_ref().is_some_and(|value| value["address"].as_str() == Some(address.as_str()) && value["token"].as_str() == Some(token.as_str()));
    if ours { return false; }
    write_endpoint(st, &token).is_ok()
}

/// Keeps the endpoint file pointing at this run while the MCP is on.
pub fn watch_endpoint(st: &AppState) {
    let state = st.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(ENDPOINT_CHECK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = interval.tick() => { if heal_endpoint(&state) { tracing::info!("the Retinue MCP endpoint file named another address; rewrote it"); } }
                _ = state.stopping.notified() => break,
            }
        }
    });
}

/// Startup: a fresh token, endpoint file and bridge copy when the owner had the
/// MCP on, so a client that reconnects after a restart reaches this run.
pub fn startup(st: &AppState) {
    if !enabled(st) { return; }
    let token = retinue_security::new_capability();
    if write_endpoint(st, &token).is_err() { return; }
    st.external.set_token(Some(token));
    if let Some(dir) = data_dir(st) {
        tokio::task::spawn_blocking(move || copy_bridge(&dir));
    }
}

// ---------------------------------------------------------------------------
// Capability RPCs (the app's Settings page; never remote)

/// The status object: also the `external.changed` payload. It never holds the token.
fn status(st: &AppState) -> Value {
    let on = enabled(st);
    let bridge = if on { bridge_path(st) } else { None };
    let endpoint = if on { endpoint_path(st) } else { None };
    let command = match (&bridge, &endpoint) {
        (Some(bridge), Some(endpoint)) => Some(format!("claude mcp add retinue -- \"{}\" mcp-server --endpoint \"{}\"", bridge.display(), endpoint.display())),
        _ => None,
    };
    let tier = tier_of(st);
    json!({
        "enabled": on,
        "tier": tier.as_str(),
        // 13 December 2026: the Settings switch reads `ownerLevel`; `tier` stays
        // the one stored level, so an older window still shows viewer/chat/operator.
        "ownerLevel": tier == Tier::Owner,
        "levels": ["viewer", "chat", "operator", "owner"],
        "allowFullAccess": full_access_allowed(st),
        "endpointPath": endpoint.map(|path| path.display().to_string()),
        "bridgePath": bridge.map(|path| path.display().to_string()),
        "command": command,
        "lastCallAt": st.external.last_call_at.lock().unwrap_or_else(|poison| poison.into_inner()).clone(),
        "lastClient": st.external.client(),
    })
}

async fn announce(st: &AppState) {
    st.emit("external.changed", status(st)).await;
}

fn store(st: &AppState, key: &str, value: Value) -> Result<(), DispatchError> {
    st.db.set_setting(key, &value).map(|_| ()).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))
}

fn requested_tier(p: &Value, default: Option<Tier>) -> Result<Tier, DispatchError> {
    match p.get("tier") {
        None | Some(Value::Null) => default.ok_or_else(|| derr("invalid_argument", "tier is required", StatusCode::BAD_REQUEST)),
        Some(value) => value.as_str().and_then(Tier::parse).ok_or_else(|| derr("invalid_argument", "tier must be viewer, chat, operator or owner", StatusCode::BAD_REQUEST)),
    }
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    let _clients = st.external.clients_lock.lock().await;
    match method {
        "external.clients.list" | "external.clients.connect" | "external.clients.disconnect" => clients::rpc(st, method, p).await,
        "external.webhook.status" | "external.webhook.set" | "external.webhook.clear" => crate::external_webhook::rpc(st, method, p).await,
        "external.status" => Ok(status(st)),
        // 11 December 2026: the local usage summary. It is read here, on this
        // computer, and never sent anywhere.
        "external.usage" => {
            let days = p["days"].as_i64().unwrap_or(30).clamp(1, 365);
            st.db.mcp_usage_summary(days).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))
        }
        "external.enable" => {
            if p["confirm"] != true { return Err(derr("invalid_argument", "Confirm turning on the Retinue MCP first.", StatusCode::BAD_REQUEST)); }
            let tier = requested_tier(p, Some(Tier::Chat))?;
            // 13 December 2026: the owner level has its own switch and its own
            // confirmation, so turning the MCP on never grants it in passing.
            if tier == Tier::Owner {
                return Err(derr("invalid_argument", "Choose the owner level after the Retinue MCP is on, from its own switch.", StatusCode::BAD_REQUEST));
            }
            let token = retinue_security::new_capability();
            write_endpoint(st, &token)?;
            if let Err(error) = store(st, TIER, json!(tier.as_str())).and_then(|()| store(st, ENABLED, json!(true))) {
                remove_endpoint(st);
                return Err(error);
            }
            st.external.set_token(Some(token));
            st.external.reset_seen();
            refresh_bridge(st).await;
            announce(st).await;
            Ok(status(st))
        }
        "external.disable" => {
            if p["removeClients"] == true { clients::disconnect_all(st).await?; }
            st.external.set_token(None);
            remove_endpoint(st);
            st.external.reset_seen();
            store(st, ALLOW_FULL_ACCESS, json!(false))?;
            store(st, ENABLED, json!(false))?;
            announce(st).await;
            Ok(status(st))
        }
        "external.setFullAccess" => {
            let allow = p["allow"].as_bool().ok_or_else(|| derr("invalid_argument", "allow is required", StatusCode::BAD_REQUEST))?;
            if allow && p["confirm"] != true { return Err(derr("invalid_argument", "Confirm letting outside sessions give bots Full access first.", StatusCode::BAD_REQUEST)); }
            if !enabled(st) { return Err(derr("conflict", "Turn the Retinue MCP on first.", StatusCode::CONFLICT)); }
            store(st, ALLOW_FULL_ACCESS, json!(allow))?;
            announce(st).await;
            Ok(status(st))
        }
        "external.setTier" => {
            if !enabled(st) { return Err(derr("conflict", "Turn the Retinue MCP on first.", StatusCode::CONFLICT)); }
            let tier = requested_tier(p, None)?;
            // 13 December 2026: the owner level is granted only at this computer,
            // after the confirmation that says what it means. Lowering a level is
            // unchanged, so an older window keeps working.
            if tier == Tier::Owner {
                if crate::router::current_dispatch_origin() != crate::router::DispatchOrigin::Desktop {
                    return Err(derr("forbidden", "The owner level can only be chosen in the desktop app.", StatusCode::FORBIDDEN));
                }
                if p["confirm"] != true {
                    return Err(derr("invalid_argument", "Confirm giving outside sessions the owner level first.", StatusCode::BAD_REQUEST));
                }
            }
            store(st, TIER, json!(tier.as_str()))?;
            announce(st).await;
            Ok(status(st))
        }
        "external.rotate" => {
            if !enabled(st) { return Err(derr("conflict", "Turn the Retinue MCP on first.", StatusCode::CONFLICT)); }
            let token = retinue_security::new_capability();
            write_endpoint(st, &token)?;
            st.external.set_token(Some(token));
            announce(st).await;
            Ok(status(st))
        }
        _ => Err(derr("not_found", "unknown external method", StatusCode::NOT_FOUND)),
    }
}

// ---------------------------------------------------------------------------
// The tool route

/// Records a call: `lastCallAt` now, and an `external.changed` broadcast at most
/// every five seconds (at once when `force`).
async fn touch(st: &AppState, force: bool) {
    *st.external.last_call_at.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(now());
    let due = {
        let mut last = st.external.last_broadcast.lock().unwrap_or_else(|poison| poison.into_inner());
        let due = force || last.is_none_or(|at| at.elapsed() >= BROADCAST_EVERY);
        if due { *last = Some(Instant::now()); }
        due
    };
    if due { announce(st).await; }
}

/// `ext.hello`, `ext.tools.list` and `ext.tools.call`. The caller has already
/// checked the bearer token and the switch.
pub async fn route(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "ext.hello" => {
            let name = clean(p["clientName"].as_str().unwrap_or(""));
            let changed = {
                let mut last = st.external.last_client.lock().unwrap_or_else(|poison| poison.into_inner());
                let changed = !name.is_empty() && last.as_deref() != Some(name.as_str());
                if changed { *last = Some(name); }
                changed
            };
            touch(st, changed).await;
            Ok(json!({"ok": true}))
        }
        "ext.tools.list" => {
            touch(st, false).await;
            Ok(json!({"tools": tool_list(tier_of(st), full_access_allowed(st))}))
        }
        "ext.tools.call" => {
            touch(st, false).await;
            let name = p["name"].as_str().unwrap_or("").to_owned();
            let args = if p["arguments"].is_object() { p["arguments"].clone() } else { json!({}) };
            let tier = tier_of(st);
            let started = Instant::now();
            let caller = crate::router::DispatchCaller::OutsideAgent { client: client_key(st) };
            let (outcome, refusal) = crate::refusals::capturing(crate::router::with_caller(caller, call_tool(st, tier, &name, &args))).await;
            record_usage(st, "external", &name, &outcome, started.elapsed(), usage_session(&args, &outcome));
            Ok(match outcome {
                Ok(value) => json!({"content":[{"type":"text","text":value.to_string()}],"isError":false}),
                Err(message) => {
                    let mut answer = json!({"content":[{"type":"text","text":message}],"isError":true});
                    // The model reads the object; a person reads the sentence.
                    if let Some(refusal) = refusal { answer["structuredContent"] = refusal; }
                    answer
                }
            })
        }
        _ => Err(derr("not_found", "unknown ext method", StatusCode::NOT_FOUND)),
    }
}

/// A coarse, stable class for a refused or failed tool call. The tool's own
/// sentences are fixed daemon copy, so this reads them without ever storing
/// one. Anything unrecognised is `tool_error`.
fn tool_error_class(message: &str) -> &'static str {
    let text = message.to_ascii_lowercase();
    if text.contains("needs the ") && text.contains(" level") { return "forbidden"; }
    if text.contains("was not found") || text.contains("not found") || text.contains("no tool called") { return "not_found"; }
    if text.contains("is required") || text.contains("must ") || text.contains("can't be") || text.contains("at most") || text.contains("give a botid or a sessionid") || text.contains("is longer than") { return "invalid_argument"; }
    if text.contains("already has an active turn") || text.contains("nothing is running") || text.contains("queue is full") || text.contains("no longer waiting") || text.contains("read-only") || text.contains("archived") || text.contains("full access") || text.contains("conflict") { return "conflict"; }
    if text.contains("git could not") || text.contains("could not be") { return "internal"; }
    "tool_error"
}

/// A tool name the usage log may keep. A real tool name is a short identifier;
/// an unknown name supplied by a caller could be anything (a sentence, a path),
/// so it is recorded as `unknown` instead.
fn safe_usage_tool(name: &str) -> &str {
    if !name.is_empty() && name.len() <= 64 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')) {
        name
    } else {
        "unknown"
    }
}

/// Records one MCP call in the local usage log. Metadata only: the tool name,
/// the outcome code, the class, the duration, the conversation id. The argument
/// text, the prompt, a path and the tool's output are never passed here.
fn record_usage(st: &AppState, source: &str, tool: &str, outcome: &Result<Value, String>, duration: Duration, session: Option<String>) {
    let (code, class) = match outcome {
        Ok(_) => ("ok", None),
        Err(message) => ("error", Some(tool_error_class(message))),
    };
    let _ = st.db.mcp_usage_record(source, safe_usage_tool(tool), code, class, duration.as_millis() as u64, session.as_deref());
    // 12 December 2026: the same call, as a content-free telemetry event.
    crate::telemetry::record_mcp(st, safe_usage_tool(tool), code == "ok", class, duration, session.as_deref());
}

/// The team bridge's one call site. It never carries the reply text into the log.
pub(crate) fn log_team_usage(st: &AppState, tool: &str, error: Option<&str>, duration: Duration, session_id: &str) {
    let (code, class) = match error {
        Some(message) => ("error", Some(tool_error_class(message))),
        None => ("ok", None),
    };
    let name = safe_usage_tool(tool);
    let _ = st.db.mcp_usage_record("team", name, code, class, duration.as_millis() as u64, Some(session_id));
    crate::telemetry::record_mcp(st, name, code == "ok", class, duration, Some(session_id));
}

fn usage_session(args: &Value, outcome: &Result<Value, String>) -> Option<String> {
    text_arg(args, "sessionId").map(str::to_owned).or_else(|| outcome.as_ref().ok().and_then(|value| value["sessionId"].as_str().map(str::to_owned)))
}

/// One content-free activity line: who used which tool, on which bot. Never message text.
async fn record(st: &AppState, tool: &str, bot: Option<String>) {
    let client = st.external.client().map(|name| clean(&name)).filter(|name| !name.is_empty()).unwrap_or_else(|| "MCP".to_owned());
    let line = match bot.filter(|name| !name.is_empty()) {
        Some(bot) => format!("{client} used {tool} on {bot}."),
        None => format!("{client} used {tool}."),
    };
    crate::remote::audit(st, None, "mcp", &line).await;
}

// ---------------------------------------------------------------------------
// Tools

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn entry(tier: Tier, name: &str, description: &str, input: Value) -> (Tier, Value) {
    (tier, json!({"name": name, "description": description, "inputSchema": input}))
}

/// Every tool with the level it needs.
fn catalog() -> Vec<(Tier, Value)> {
    use Tier::{Chat, Operator, Owner, Viewer};
    let id = |what: &str| json!({"type": "string", "description": what});
    vec![
        // 13 December 2026: the two generic tools. The 39 friendly tools below
        // stay as they are; these reach every method `agent_actions.json` allows.
        entry(Viewer, "retinue_actions", "The app's actions you may take here, at your level: method, one-line purpose, level and whether the owner is asked first. Search by words or narrow by area (session, agent, project, settings, ...). Call retinue_call with one of them.", schema(json!({"query": id("Words to match against the method and its purpose; case does not matter."), "area": id("Only one area, such as session, agent, project, settings or runtime.")}), &[])),
        entry(Viewer, "retinue_call", "Runs one action from retinue_actions through the same path the window uses, so it validates, locks and updates the window exactly as a click would. An excluded action is refused with its reason, and an action above your level is refused. A permanent deletion posts the owner's approval card instead of running, unless the owner allowed it.", schema(json!({"action": id("A method from retinue_actions."), "params": {"type": "object", "description": "The action's parameters, as retinue_actions describes them."}}), &["action"])),
        entry(Viewer, "get_status", "The Retinue version, how many bots there are, the turns running now (bot, start time, what it is doing, and its task list), the global turn limit and which conversations have messages queued, and how many approvals are waiting.", schema(json!({}), &[])),
        entry(Viewer, "get_plan", "One conversation's task list, item for item: the whole list on every update, from the bot's own to-do tool or Retinue's. plan.current is true only while the turn that wrote it is running; otherwise it is the latest list from an earlier turn and runningTurnId names the turn running now. plan is null when the conversation has no list.", schema(json!({"sessionId": id("The conversation.")}), &["sessionId"])),
        entry(Viewer, "list_bots", "The owner's bots: id, name, role, coding agent, model, effort, permission mode, project folder, whether it is busy, and whether it is the CEO.", schema(json!({}), &[])),
        entry(Viewer, "list_runtimes", "The coding agents installed on this computer, with the models and efforts each offers: enough to call create_bot.", schema(json!({}), &[])),
        entry(Viewer, "list_projects", "The distinct project folders bots work in, which bots have conversations in each (or default to it), and whether each is a git repository.", schema(json!({}), &[])),
        entry(Viewer, "ui_guide", "The guide to answering with an interactive view in an ```openui block: the components, their syntax and examples.", schema(json!({}), &[])),
        entry(Viewer, "list_presets", "The preset employees the owner can hire into a project: department, id, nickname, portrait, role, tags, description and whether each is already hired.", schema(json!({}), &[])),
        // 15 December 2026: groups, through the same levels as the other tools.
        entry(Viewer, "list_groups", "The groups on this computer: id, name, project, lead, members and whether archived.", schema(json!({"includeArchived": {"type": "boolean", "description": "Include archived groups."}}), &[])),
        entry(Viewer, "read_group", "One group with its project, lead and members, and each member's conversation id and live state.", schema(json!({"groupId": id("From list_groups.")}), &["groupId"])),
        entry(Viewer, "read_group_messages", "One page of a group's thread, oldest first: id, author, text, time and mentions; hasMore says whether older messages exist.", schema(json!({"groupId": id("From list_groups."), "before": id("Return the page before this message id."), "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "How many messages (default 50)."}}), &["groupId"])),
        entry(Viewer, "wait_for_group", "Waits until every member woken by a group message has replied, passed or stopped (up to timeoutSecs, 3600 at most), and returns each member's status and reply. Pass messageId from send_to_group; without it, waits until no member turn is working or queued.", schema(json!({"groupId": id("From list_groups."), "messageId": id("The message from send_to_group (optional)."), "timeoutSecs": {"type": "integer", "minimum": 1, "maximum": 3600, "description": "How long to wait (default 120)."}}), &["groupId"])),
        entry(Chat, "send_to_group", "Sends a message into a group thread as the owner, through the same routing as the window; returns the stored message and the members woken, queued or unavailable, plus any system messages. Use wait_for_group for their replies.", schema(json!({"groupId": id("From list_groups."), "text": id("The message, up to 100,000 characters. Name members like @Ada, or @everyone to wake every member.")}), &["groupId", "text"])),
        entry(Operator, "create_group", "Creates a group in a project with its initial members and lead, returning the group. The project must have a folder on this computer.", schema(json!({"name": id("The group name, 1 to 80 characters, unique in the project."), "projectId": id("From list_projects."), "memberIds": {"type": "array", "items": {"type": "string"}, "description": "Employee ids from list_bots (optional)."}, "leadId": id("One member's id to lead the group (optional)."), "preset": id("A short preset id (optional).")}), &["name", "projectId"])),
        entry(Operator, "add_group_member", "Adds an employee to a group; adding a current member changes nothing. Returns the group.", schema(json!({"groupId": id("From list_groups."), "agentId": id("From list_bots.")}), &["groupId", "agentId"])),
        entry(Operator, "remove_group_member", "Removes an employee from a group. Removing the lead clears the lead; mode stop also cancels their running group turn. Returns the group.", schema(json!({"groupId": id("From list_groups."), "agentId": id("From list_bots."), "mode": {"type": "string", "enum": ["stop", "finish"], "description": "stop cancels their turn; finish (default) lets it end."}}), &["groupId", "agentId"])),
        entry(Operator, "set_group_lead", "Makes one current, non-archived member the group's lead. Returns the group.", schema(json!({"groupId": id("From list_groups."), "agentId": id("A current member, from read_group.")}), &["groupId", "agentId"])),
        entry(Operator, "rename_group", "Renames a group; names are unique per project. Returns the group.", schema(json!({"groupId": id("From list_groups."), "name": id("The new name, 1 to 80 characters.")}), &["groupId", "name"])),
        entry(Operator, "archive_group", "Archives a group; history and member conversations stay, and further sends and changes are refused. Idempotent; returns the group.", schema(json!({"groupId": id("From list_groups.")}), &["groupId"])),
        entry(Viewer, "list_conversations", "Conversations, newest first: id, bot, title, project, state, last update and its separate git copy when it has one.", schema(json!({"botId": id("Only this bot's conversations."), "projectId": id("Only conversations in this project (from list_projects)."), "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "How many to return (default 20)."}}), &[])),
        entry(Viewer, "read_conversation", "One page of a conversation's messages: id, role, text, time and kind. Tool steps are one line each and images are paths only; a generated image names its mediaId and status instead. Without a cursor you get the newest messages; afterMessageId gives the messages after that one and beforeMessageId the ones before it. The reply says whether it was truncated and which id to pass next, firstId going back and lastId going forward.", schema(json!({"sessionId": id("The conversation."), "afterMessageId": id("Only messages after this one."), "beforeMessageId": id("Only messages before this one. Use firstId from a truncated reply to read the page before it."), "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "How many to return (default 50)."}}), &["sessionId"])),
        entry(Viewer, "wait_for_turn", "Waits for the conversation's running turn to finish (up to timeoutSecs, 3600 at most), then returns the reply and the turn's metrics, or the error when the turn failed, with its failureClass and, when a start-up step timed out, that step. It returns early when an approval or a question is waiting, and it names any steps the turn left running as backgroundWork.", schema(json!({"sessionId": id("The conversation."), "timeoutSecs": {"type": "integer", "minimum": 1, "maximum": 3600, "description": "How long to wait (default 120)."}}), &["sessionId"])),
        entry(Viewer, "wait_for_any", "Waits on several conversations at once and returns as soon as the first finishes or needs an approval or answer, with that conversation's reply, metrics and error (including a timed-out start-up step), and every watched conversation's state. Use it instead of a string of blind waits while several lanes run.", schema(json!({"sessionIds": {"type": "array", "minItems": 1, "maxItems": 20, "items": {"type": "string"}, "description": "The conversations to watch."}, "timeoutSecs": {"type": "integer", "minimum": 1, "maximum": 3600, "description": "How long to wait (default 900)."}}), &["sessionIds"])),
        entry(Viewer, "continue_when_done", "After a turn ended with steps still running, sends one follow-up prompt so the agent checks them and carries the work on. It waits while those steps are still recorded running, and returns timedOut with the steps if the deadline passes first.", schema(json!({"sessionId": id("The conversation."), "text": id("The follow-up message. A sensible one is sent without it."), "timeoutSecs": {"type": "integer", "minimum": 1, "maximum": 3600, "description": "How long to wait (default 120)."}}), &["sessionId"])),
        entry(Viewer, "turn_metrics", "Per turn: start and end time, duration, tool calls, tokens when the coding agent reported them, the outcome, and the error (message, detail and a timed-out start-up step) of a failed turn. Unknown values are left out, never zero.", schema(json!({"sessionId": id("The conversation."), "last": {"type": "integer", "minimum": 1, "maximum": 50, "description": "How many turns (default 5)."}}), &["sessionId"])),
        entry(Viewer, "worktree_status", "For a conversation working in its own git copy: branch, base, files changed and commits ahead. Null when it has none.", schema(json!({"sessionId": id("The conversation.")}), &["sessionId"])),
        entry(Viewer, "list_approvals", "Approvals waiting for the owner: id, conversation, bot, tool and a summary.", schema(json!({}), &[])),
        entry(Chat, "send_message", "Sends a message to a bot. With sessionId it continues that conversation; with botId it continues the bot's latest conversation, or starts a new one when newConversation is true or there is none. Returns at once with outcome started, queued (and its queuePosition, how many messages are ahead, and how many turns run of the global limit) or waiting_for_limit; use wait_for_turn or wait_for_any for the reply.", schema(json!({"botId": id("The bot."), "sessionId": id("An existing conversation."), "text": id("The message, up to 100,000 characters."), "newConversation": {"type": "boolean", "description": "Start a new conversation with botId."}, "projectId": id("The project for a new conversation, from list_projects. Without it (and without projectPath) the conversation opens in the project of the bot's latest conversation, then its default project, then its own folder."), "projectPath": id("The folder for a new conversation; a registered project's folder opens in that project."), "whenLimitResets": {"type": "boolean", "description": "With sessionId, for a conversation waiting for a usage limit: send the message when the limit resets."}}), &["text"])),
        entry(Chat, "fan_out", "Sends one message to several bots at once, each in its own new conversation, so the answers can be compared. Returns at once with a conversation per bot; use wait_for_turn on each for its reply.", schema(json!({"botIds": {"type": "array", "minItems": 2, "maxItems": 6, "items": {"type": "string"}, "description": "2 to 6 different bots."}, "text": id("The message, up to 100,000 characters."), "projectId": id("The project for every conversation, from list_projects. Without it each bot opens in its usual project."), "worktrees": {"type": "boolean", "description": "Give each conversation its own git worktree (the Operator level only; the default below it is false)."}}), &["botIds", "text"])),
        entry(Chat, "steer", "Sends extra guidance to the turn that is running now, without stopping it. If the turn is still starting, or it just ended, the guidance is queued for the conversation instead of refused.", schema(json!({"sessionId": id("The conversation."), "text": id("The guidance.")}), &["sessionId", "text"])),
        entry(Chat, "stop_turn", "Stops the turn that is running in a conversation.", schema(json!({"sessionId": id("The conversation.")}), &["sessionId"])),
        // 18 November 2026: the linked machines, so an outside session can diagnose
        // and test the laptop, the home PC, the VPS and the phone without the window.
        entry(Viewer, "list_machines", "The machines linked to this computer: name, state, OS, the live socket, the link's tier, its version and its bots, so you know what can be reached before asking.", schema(json!({}), &[])),
        entry(Viewer, "machine_conversations", "One linked machine's conversations as this computer last read them, so you can pick one to read or message; stale is true when the machine is away and the rows are the last known.", schema(json!({"machineId": id("From list_machines.")}), &["machineId"])),
        entry(Viewer, "read_machine_conversation", "One page of a conversation on a linked machine, with its messages and one line per tool step, as read_conversation reads one here.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("From machine_conversations."), "beforeMessageId": id("Only messages before this one. Use firstId from a truncated reply to read the page before it."), "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "How many to return (default 50)."}}), &["machineId", "sessionId"])),
        entry(Chat, "start_on_machine", "Starts a conversation with a bot on a linked machine and sends the first message, returning the conversation at once; use wait_on_machine for the reply.", schema(json!({"machineId": id("From list_machines."), "botId": id("A bot of that machine, from list_machines."), "text": id("The message, up to 100,000 characters."), "projectId": id("A project of that machine, from machine_conversations or its folders.")}), &["machineId", "botId", "text"])),
        entry(Chat, "message_on_machine", "Sends a message to a conversation that runs on a linked machine, returning at once; use wait_on_machine for the reply.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("From machine_conversations."), "text": id("The message, up to 100,000 characters.")}), &["machineId", "sessionId", "text"])),
        entry(Chat, "steer_on_machine", "Sends extra guidance to the turn running now in a conversation on a linked machine, without stopping it.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("From machine_conversations."), "text": id("The guidance.")}), &["machineId", "sessionId", "text"])),
        entry(Chat, "stop_on_machine", "Stops the turn running in a conversation on a linked machine.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("From machine_conversations.")}), &["machineId", "sessionId"])),
        entry(Viewer, "wait_on_machine", "Waits for the far conversation's running turn to end (up to timeoutSecs, 600 at most) and returns the final reply and the state; it returns early when an approval is waiting there.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("From machine_conversations."), "timeoutSecs": {"type": "integer", "minimum": 1, "maximum": 600, "description": "How long to wait (default 120)."}}), &["machineId", "sessionId"])),
        entry(Viewer, "machine_approvals", "The approvals waiting on a linked machine, so you can see what it is blocked on; answer one with answer_machine_approval.", schema(json!({"machineId": id("From list_machines."), "sessionId": id("Only this conversation's cards.")}), &["machineId"])),
        entry(Viewer, "machine_folders", "The folders and files a linked machine shares for new projects, one level at a time; browse it before naming a folder for machine_add_project or machine_clone.", schema(json!({"machineId": id("From list_machines."), "path": id("A folder from the last listing; without it the shared folder itself is listed.")}), &["machineId"])),
        entry(Viewer, "machine_clone_status", "One clone's progress on a linked machine, by the jobId machine_clone returned.", schema(json!({"machineId": id("From list_machines."), "jobId": id("From machine_clone.")}), &["machineId", "jobId"])),
        entry(Operator, "answer_machine_approval", "Allows once or denies one approval waiting on a linked machine.", schema(json!({"machineId": id("From list_machines."), "permissionId": id("From machine_approvals."), "choice": {"type": "string", "enum": ["allow_once", "deny"], "description": "allow_once allows this one request; deny refuses it."}}), &["machineId", "permissionId", "choice"])),
        entry(Operator, "machine_add_project", "Registers a folder inside a linked machine's shared folder as a project there.", schema(json!({"machineId": id("From list_machines."), "path": id("A folder from machine_folders."), "name": id("The project's name; the folder's own name without it.")}), &["machineId", "path"])),
        entry(Operator, "machine_clone", "Clones a repository into a linked machine's shared folder and returns the clone's job, which machine_clone_status follows.", schema(json!({"machineId": id("From list_machines."), "url": id("The repository's address."), "folder": id("The folder on that machine to clone into; its shared folder without it."), "name": id("The folder to make; the repository's name without it.")}), &["machineId", "url"])),
        entry(Operator, "machine_devices", "The devices paired to a linked machine and the one waiting for approval, so you can report who can reach it.", schema(json!({"machineId": id("From list_machines.")}), &["machineId"])),
        entry(Operator, "machine_remote_status", "A linked machine's Remote settings: whether Remote is on, the method, the port and how many devices are paired.", schema(json!({"machineId": id("From list_machines.")}), &["machineId"])),
        entry(Viewer, "diagnose_machines", "One report per linked machine - reachability, the live socket, tier, version and OS, and what it refuses with the plain sentence - for diagnosing a link without the window.", schema(json!({}), &[])),
        entry(Operator, "create_bot", "Creates a bot. Use list_runtimes for the runtime and model; the bot works in projectPath. Its permission mode is ask unless you pass auto.", schema(json!({"name": id("The bot's name, up to 60 characters."), "runtimeId": id("From list_runtimes."), "model": id("A model id from list_runtimes."), "effort": id("An effort the model offers."), "projectPath": id("The folder the bot works in."), "role": id("A short role, up to 40 characters."), "approvalMode": {"type": "string", "enum": ["ask", "auto", "accept_edits"], "description": "How the bot asks before acting (default ask). accept_edits allows file edits and reads in the project and asks for everything else."}, "replyIcons": {"type": "boolean", "description": "Let the bot mark table cells, list items and status words with an emoji or a Lucide icon (default false)."}}), &["name", "runtimeId", "model", "projectPath"])),
        entry(Operator, "update_bot", "Changes a bot's settings. Pass only what changes. Use list_runtimes for runtimes, models and efforts, and list_bots plus agent.get for its look, account and secret references. A locked bot can't be changed; unlock it with retinue_call agent.lock.set first. The editor's own spellings (thinking, defaultProject) are accepted too.", schema(json!({
            "botId": id("The bot, from list_bots."),
            "name": {"type": "string", "maxLength": 60, "description": "The bot's name."},
            "role": {"type": "string", "maxLength": 40, "description": "A short role; an empty text clears it."},
            "description": id("What the bot is for."),
            "instructions": {"type": "string", "maxLength": 20000, "description": "The bot's standing instructions."},
            "color": id("The bot's colour, a named swatch or #RRGGBB."),
            "look": {"type": "object", "description": "The bot's picture and shape, as agent.get returns it: {shape, seed, photo?, art?}. A stock photo is unique to one bot."},
            "runtimeId": id("From list_runtimes."),
            "model": id("A model id from list_runtimes."),
            "effort": id("An effort the model offers."),
            "thinking": id("The editor's name for effort; pass one of the two."),
            "serviceTier": {"type": ["string", "null"], "description": "A speed tier the model offers, or null for the default."},
            "approvalMode": {"type": "string", "enum": ["ask", "auto", "accept_edits"], "description": "How the bot asks before acting. accept_edits allows file edits and reads in the project and asks for everything else."},
            "projectPath": {"type": ["string", "null"], "description": "The folder the bot works in, or null for no default project."},
            "defaultProject": {"type": ["string", "null"], "description": "The editor's name for projectPath; pass one of the two."},
            "projectId": {"type": ["string", "null"], "description": "The team project, from project.list, or null for Unassigned. Pass it instead of a folder."},
            "leader": {"type": "boolean", "description": "Make this bot its team's leader."},
            "tags": {"type": "array", "maxItems": 8, "items": {"type": "string", "minLength": 1, "maxLength": 24}, "description": "Routing tags; they replace the current set."},
            "hidden": {"type": "boolean", "description": "Hide the bot from the sidebar."},
            "notificationLevel": {"type": ["string", "null"], "enum": ["all", "input", "muted", null], "description": "The bot's notification level, or null for the default."},
            "replyIcons": {"type": "boolean", "description": "Let the bot mark table cells, list items and status words with an emoji or a Lucide icon."},
            "computerWorkplace": {"type": "boolean", "description": "Have new conversations work on the linked computer."},
            "accountId": {"type": ["string", "null"], "description": "A signed-in account folder from account.list for this bot's provider, or null for the default."},
            "envRefs": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Environment names mapped to existing secret names (never values), replacing the current set."},
        }), &["botId"])),
        entry(Owner, "list_settings", "Every setting the window writes, with its current value, type, choices or range and the Settings page it lives on. Search by words (for example \"dictation\" or \"motion\"). Change one with retinue_call settings.set. The owner's own reach switches (mcp.*, the default permission mode, the owner's computer and its deny list) are not listed; the window keeps them. Values are capped and a credential-shaped value is hidden.", schema(json!({"query": id("Words to match against the key, page and description; case does not matter.")}), &[])),
        entry(Operator, "answer_approval", "Allows or denies one waiting approval from list_approvals.", schema(json!({"approvalId": id("From list_approvals."), "decision": {"type": "string", "enum": ["allow", "deny"]}}), &["approvalId", "decision"])),
    ]
}

/// The MCP tool names, for the telemetry allowlist. They are fixed catalog
/// entries, never a caller's string.
pub(crate) fn mcp_tool_names() -> Vec<String> {
    catalog().into_iter().filter_map(|(_, tool)| tool["name"].as_str().map(str::to_owned)).collect()
}

/// The tools a level may see. `worktree` on `send_message` needs the Operator level, so it is not offered below it.
/// `bypass` (Full access) is offered on `approvalMode` only while the owner's switch is on.
fn tool_list(tier: Tier, full_access: bool) -> Vec<Value> {
    catalog().into_iter().filter(|(needs, _)| *needs <= tier).map(|(_, mut tool)| {
        if full_access && matches!(tool["name"].as_str(), Some("create_bot" | "update_bot")) {
            let mode = &mut tool["inputSchema"]["properties"]["approvalMode"];
            mode["enum"] = json!(["ask", "auto", "accept_edits", "bypass"]);
            mode["description"] = json!(format!("{} bypass is Full access: the bot acts without asking.", mode["description"].as_str().unwrap_or("")));
        }
        if tool["name"] == "send_message" && tier == Tier::Operator {
            tool["inputSchema"]["properties"]["worktree"] = json!({"type": "boolean", "description": "For a new conversation in a git project: work in a new linked git worktree and branch, so it cannot clash with the owner's working folder."});
            tool["description"] = json!(format!("{} With worktree: true the new conversation starts in its own git worktree.", tool["description"].as_str().unwrap_or("")));
        }
        tool
    }).collect()
}

fn needs(tier: Tier) -> String {
    format!("This tool needs the {} level in Retinue › Settings › Connections.", tier.label())
}

type ToolResult = Result<Value, String>;

fn fail(error: DispatchError) -> String {
    error.1.message
}

fn text_arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty())
}

/// A folder argument with either separator accepted, returned in one native form
/// (owner report, 21 November 2026: a `projectPath` written `C:\Users\…` was
/// refused where `C:/Users/…` worked). A model writes paths by hand, so both
/// spellings mean the same folder; nothing downstream sees a mix.
fn folder_arg(args: &Value, key: &str) -> Option<String> {
    text_arg(args, key).map(|path| crate::worktree::native_string(Path::new(path)))
}

fn count_arg(args: &Value, key: &str, default: usize, max: usize) -> usize {
    args.get(key).and_then(Value::as_u64).map_or(default, |value| value as usize).clamp(1, max)
}

/// The text cut to `max` characters, with a marker when it was. Shared with the
/// linked machines' tools, so a reply is bounded the same way on both sides.
pub(crate) fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_owned() } else { format!("{} … [cut]", text.chars().take(max).collect::<String>()) }
}

/// Runs one tool the level allows. A refusal or a failure is `Err(message)`.
/// Boxed: the dispatch future is large in a debug build (the phase-4 lesson of
/// 14 December 2026), and every MCP tool call and every test that awaits it
/// several times would otherwise risk the thread's stack.
fn call_tool<'a>(st: &'a AppState, tier: Tier, name: &'a str, args: &'a Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = ToolResult> + Send + 'a>> {
    Box::pin(call_tool_inner(st, tier, name, args))
}

async fn call_tool_inner(st: &AppState, tier: Tier, name: &str, args: &Value) -> ToolResult {
    let Some((needed, _)) = catalog().into_iter().find(|(_, tool)| tool["name"] == name) else {
        return Err(format!("There is no tool called {name}."));
    };
    if needed > tier {
        crate::refusals::record(&crate::refusals::Refusal::new(name, "not_allowed_at_level", "external.rs (tool catalog)", format!("Ask the owner for the {} level in Retinue › Settings › Connections.", needed.label())));
        return Err(needs(needed));
    }
    let bot = bot_for(st, args);
    let outcome = match name {
        "retinue_actions" => retinue_actions(tier, args),
        "retinue_call" => retinue_call(st, tier, args).await,
        "get_status" => get_status(st).await,
        "get_plan" => get_plan(st, args).await,
        "list_bots" => list_bots(st).await,
        "list_runtimes" => list_runtimes(st).await,
        "list_projects" => list_projects(st).await,
        "ui_guide" => Ok(json!(crate::team::OPENUI_GUIDE)),
        "list_presets" => crate::presets::list(st),
        "list_groups" => group_rpc(st, "group.list", args).await,
        "read_group" => group_rpc(st, "group.get", args).await,
        "read_group_messages" => group_rpc(st, "group.messages", args).await,
        "wait_for_group" => wait_for_group(st, args).await,
        "send_to_group" => group_rpc(st, "group.send", args).await,
        "create_group" => {
            let mut params = args.clone();
            if params.get("memberIds").is_none_or(Value::is_null) { params["memberIds"] = json!([]); }
            group_rpc(st, "group.create", &params).await
        }
        "add_group_member" => group_rpc(st, "group.members.add", args).await,
        "remove_group_member" => group_rpc(st, "group.members.remove", args).await,
        "set_group_lead" => group_rpc(st, "group.setLead", args).await,
        "rename_group" => group_rpc(st, "group.rename", args).await,
        "archive_group" => group_rpc(st, "group.archive", args).await,
        "list_conversations" => list_conversations(st, args),
        "read_conversation" => read_conversation(st, args),
        "wait_for_turn" => wait_for_turn(st, args).await,
        "wait_for_any" => wait_for_any(st, args).await,
        "continue_when_done" => continue_when_done(st, args).await,
        "turn_metrics" => turn_metrics(st, args),
        "worktree_status" => worktree_status(st, args).await,
        "list_approvals" => list_approvals(st),
        "send_message" => send_message(st, tier, args).await,
        "fan_out" => fan_out(st, tier, args).await,
        "steer" => steer(st, args).await,
        "stop_turn" => stop_turn(st, args).await,
        "create_bot" => create_bot(st, args).await,
        "update_bot" => update_bot(st, args).await,
        "list_settings" => list_settings(st, args),
        "answer_approval" => answer_approval(st, args).await,
        // The linked machines (18 November 2026): thin wrappers in `machine_mcp.rs`.
        "list_machines" => crate::machine_mcp::list_machines(st, args).await,
        "machine_conversations" => crate::machine_mcp::machine_conversations(st, args).await,
        "read_machine_conversation" => crate::machine_mcp::read_machine_conversation(st, args).await,
        "start_on_machine" => crate::machine_mcp::start_on_machine(st, args).await,
        "message_on_machine" => crate::machine_mcp::message_on_machine(st, args).await,
        "steer_on_machine" => crate::machine_mcp::steer_on_machine(st, args).await,
        "stop_on_machine" => crate::machine_mcp::stop_on_machine(st, args).await,
        "wait_on_machine" => crate::machine_mcp::wait_on_machine(st, args).await,
        "machine_approvals" => crate::machine_mcp::machine_approvals(st, args).await,
        "answer_machine_approval" => crate::machine_mcp::answer_machine_approval(st, args).await,
        "machine_folders" => crate::machine_mcp::machine_folders(st, args).await,
        "machine_add_project" => crate::machine_mcp::machine_add_project(st, args).await,
        "machine_clone" => crate::machine_mcp::machine_clone(st, args).await,
        "machine_clone_status" => crate::machine_mcp::machine_clone_status(st, args).await,
        "machine_devices" => crate::machine_mcp::machine_devices(st, args).await,
        "machine_remote_status" => crate::machine_mcp::machine_remote_status(st, args).await,
        "diagnose_machines" => crate::machine_mcp::diagnose_machines(st, args).await,
        _ => Err(format!("There is no tool called {name}.")),
    };
    // `retinue_call` writes its own line naming the action it ran; a second
    // `used retinue_call` line would say less.
    if name != "retinue_call" { record(st, name, bot).await; }
    outcome
}

// ---------------------------------------------------------------------------
// The generic action tools (13 December 2026)

/// The parameter hint `retinue_actions` gives for the actions whose shape is
/// stable and known here. A hint, not validation: the handler still checks.
fn action_params(method: &str) -> Option<Value> {
    let text = |what: &str| json!({"type": "string", "description": what});
    let schema = |properties: Value, required: &[&str]| json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false});
    match method {
        "agent.purge" => Some(schema(json!({"agentId": text("The bot, from agent.list."), "confirm": {"type": "boolean", "description": "The card supplies this when it is approved."}}), &["agentId"])),
        "project.delete" => Some(schema(json!({"projectId": text("The project, from project.list.")}), &["projectId"])),
        "session.delete" => Some(schema(json!({"sessionId": text("The conversation.")}), &["sessionId"])),
        "session.prompt" => Some(schema(json!({"sessionId": text("The conversation."), "text": text("The message.")}), &["sessionId", "text"])),
        "session.rename" => Some(schema(json!({"sessionId": text("The conversation."), "title": text("The new title, 1 to 120 characters.")}), &["sessionId", "title"])),
        "session.steer" => Some(schema(json!({"sessionId": text("The conversation."), "text": text("The guidance.")}), &["sessionId", "text"])),
        "settings.get" => Some(schema(json!({}), &[])),
        "settings.set" => Some(schema(json!({"key": text("The setting's name."), "value": {"description": "The setting's new value."}}), &["key", "value"])),
        _ => None,
    }
}

/// `retinue_actions {query?, area?}`: the allowed rows at the caller's level.
fn retinue_actions(tier: Tier, args: &Value) -> ToolResult {
    if let Some(problem) = crate::agent_actions::problem() {
        return Err(format!("The action catalog is unavailable: {problem}"));
    }
    let (rows, matched, truncated) = crate::agent_actions::list(
        tier,
        text_arg(args, "area"),
        text_arg(args, "query"),
        ACTION_LIST_MAX,
        ACTION_LIST_CHARS,
    );
    let actions: Vec<Value> = rows.into_iter().map(|row| {
        let mut value = json!({
            "method": row.method,
            "purpose": row.why,
            "level": row.level.map(Tier::as_str),
        });
        if row.asks_first() { value["confirm"] = json!("deletion"); }
        if let Some(params) = action_params(&row.method) { value["params"] = params; }
        value
    }).collect();
    let shown = actions.len();
    Ok(json!({
        "actions": actions,
        "matched": matched,
        "truncated": truncated,
        "hint": if truncated { format!("Showing {shown} of {matched} actions; narrow the query or area to see the rest.") } else { String::new() },
    }))
}

/// One action's outcome, recorded as `ok`, `refused` or `error`.
async fn retinue_call(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let started = Instant::now();
    let action = text_arg(args, "action").unwrap_or("").chars().take(ACTION_NAME_MAX).collect::<String>();
    let session = args.get("params").and_then(|params| params["sessionId"].as_str()).map(str::to_owned);
    // `ext.tools.call` already runs this whole call under the outside client's
    // caller (see `route`), so task custody sees it without a second scope here.
    let outcome = retinue_call_inner(st, tier, args).await;
    let code = match &outcome {
        Ok(_) => "ok",
        Err(error) if error.1.code.starts_with("forbidden") => "refused",
        Err(_) => "error",
    };
    let class = outcome.as_ref().err().map(|error| tool_error_class(&error.1.message));
    record_action(st, &action, code, class, started.elapsed(), session).await;
    outcome.map_err(|error| error.1.message)
}

/// The refusal for a call an agent may not make. The sentence is unchanged and
/// the machine-readable object travels beside it (14 December 2026).
fn agent_refusal(refusal: crate::refusals::Refusal, message: &str) -> DispatchError {
    crate::refusals::dispatch_refusal(refusal, message)
}

/// The identity an outside agent's task custody is keyed to: the client name it
/// gave at `ext.hello`, or "MCP" when it gave none (the same fallback the
/// activity line uses).
fn client_key(st: &AppState) -> String {
    st.external.client().map(|name| clean(&name)).filter(|name| !name.is_empty()).unwrap_or_else(|| "MCP".to_owned())
}

/// The settings an agent must not write: the switches that guard an agent's own
/// reach. The window writes them through `settings.set` as it always has. The
/// list itself is [crate::setting_catalog::guard].
fn agent_may_write_setting(key: &str) -> Result<(), String> {
    use crate::setting_catalog::Guard;
    match crate::setting_catalog::guard(key) {
        None => Ok(()),
        Some(Guard::Mcp) => Err("That switch guards agents' own reach, so only the owner changes it at the desktop.".to_owned()),
        Some(Guard::DefaultMode) => Err("The default permission mode is reach; only the owner changes it at the desktop.".to_owned()),
        Some(Guard::OwnerComputer) => Err("Control of the owner's computer is the owner's switch at the desktop, never an agent's.".to_owned()),
    }
}

/// Whether any string anywhere in `params` is `bypass` (Full access). A nested
/// shape such as a project override or an automation action can carry it as
/// surely as a top-level `approvalMode`, so the whole value is walked rather
/// than one key. `depth` is capped by [PARAM_DEPTH].
fn carries_bypass(value: &Value, depth: usize) -> bool {
    if depth > PARAM_DEPTH { return false; }
    match value {
        Value::String(text) => text == "bypass",
        Value::Array(items) => items.iter().any(|item| carries_bypass(item, depth + 1)),
        Value::Object(map) => map.values().any(|entry| carries_bypass(entry, depth + 1)),
        _ => false,
    }
}

/// Whether this object key names a credential value. Case and separators do not
/// matter, and any name ending in `token`, `password` or `secret` counts, so
/// `botToken`, `api_key`, `appSecret` and `dbPassword` all match while a
/// reference such as `secretName` does not.
fn credential_key(key: &str) -> bool {
    let normalized: String = key.chars().filter(|ch| !matches!(ch, '_' | '-' | ' ')).flat_map(char::to_lowercase).collect();
    matches!(normalized.as_str(), "apikey" | "credential" | "credentials")
        || ["token", "password", "secret"].iter().any(|suffix| normalized.ends_with(suffix))
}

/// The first credential field anywhere in `params`, by name only (never its
/// value), or None. Depth-capped like [carries_bypass].
fn credential_field(value: &Value, depth: usize) -> Option<String> {
    if depth > PARAM_DEPTH { return None; }
    match value {
        Value::Object(map) => {
            for (key, entry) in map {
                // `envRefs` maps an environment name to an existing secret's
                // *name*, so `DB_PASSWORD: "prod-db"` is a reference, not a value.
                if key.eq_ignore_ascii_case("envRefs") { continue; }
                if credential_key(key) { return Some(key.clone()); }
                if let Some(found) = credential_field(entry, depth + 1) { return Some(found); }
            }
            None
        }
        Value::Array(items) => items.iter().find_map(|item| credential_field(item, depth + 1)),
        _ => None,
    }
}

/// The newest conversation an approval card can appear in: the CEO's, so the
/// owner reviews app-wide deletions where the CEO's work is, otherwise the newest
/// ordinary conversation. A conversation the action is about to delete, or one of
/// the bot it is about to purge, is skipped so the card does not vanish with it.
fn card_home(st: &AppState, avoid_session: Option<&str>, avoid_agent: Option<&str>) -> Option<(String, Option<String>)> {
    let usable = |session: &str, agent: Option<&str>| {
        Some(session) != avoid_session && agent.zip(avoid_agent).is_none_or(|(agent, avoid)| agent != avoid)
    };
    let agents = st.db.agent_list(false, None).ok()?;
    if let Some(manager) = agents.iter().find(|agent| agent["systemRole"] == "manager" && agent["archived"] != true) {
        if let Some(id) = manager["id"].as_str() {
            if let Some(session) = latest_conversation(st, id, None).filter(|session| usable(session, Some(id))) {
                return Some((session, Some(id.to_owned())));
            }
        }
    }
    st.db.session_list(false).ok()?.into_iter().find(|row| {
        row["agentId"].is_string()
            && !matches!(row["link"]["kind"].as_str(), Some("side") | Some("automation") | Some("task"))
            && row["id"].as_str().is_some_and(|id| usable(id, row["agentId"].as_str()))
    }).and_then(|row| row["id"].as_str().map(|id| (id.to_owned(), row["agentId"].as_str().map(str::to_owned))))
}

/// Whether the owner turned the deletion card off and this conversation already
/// runs in Full access. Both are required; the setting alone changes nothing.
fn deletion_without_asking(st: &AppState, session_id: &str) -> bool {
    let opted_out = st.db.settings().ok().is_some_and(|settings| settings[ALLOW_DELETION_WITHOUT_ASKING] == true);
    if !opted_out { return false; }
    st.db.session_detail(session_id).ok()
        .is_some_and(|session| crate::approval_mode_for_session(st, &session) == retinue_agent_core::ApprovalMode::Bypass)
}

/// The card's title: what will go, named from the app's own rows, never guessed
/// from a parameter alone.
fn deletion_title(st: &AppState, action: &str, params: &Value) -> String {
    let quoted = |name: &str| format!("\"{name}\"");
    match action {
        "session.delete" => {
            let id = params["sessionId"].as_str().unwrap_or("");
            let title = st.db.session_detail(id).ok().and_then(|row| row["title"].as_str().map(str::to_owned));
            match title.filter(|title| !title.is_empty()) {
                Some(title) => format!("Delete the conversation {} for good", quoted(&title)),
                None => format!("Delete the conversation {id} for good"),
            }
        }
        "agent.purge" => {
            let id = params["agentId"].as_str().unwrap_or("");
            let name = st.db.agent_get(id).ok().and_then(|row| row["name"].as_str().map(str::to_owned));
            match name {
                Some(name) => format!("Permanently delete the employee {}", quoted(&name)),
                None => format!("Permanently delete the employee {id}"),
            }
        }
        "project.delete" => {
            let id = params["projectId"].as_str().unwrap_or("");
            let name = st.db.project_list().ok().and_then(|rows| rows.into_iter().find(|row| row["id"].as_str() == Some(id)).and_then(|row| row["name"].as_str().map(str::to_owned)));
            match name {
                Some(name) => format!("Delete the project {} for good", quoted(&name)),
                None => format!("Delete the project {id} for good"),
            }
        }
        "skills.delete" => format!("Delete the skill {} for good", quoted(params["name"].as_str().unwrap_or(""))),
        "skills.learned.forget" => format!("Forget the learned skill {} for good", quoted(params["name"].as_str().unwrap_or(""))),
        "worktree.removeAbandoned" => format!("Remove the abandoned worktree {}", quoted(params["id"].as_str().unwrap_or(""))),
        _ => format!("Run {action}, which deletes for good"),
    }
}

async fn retinue_call_inner(st: &AppState, tier: Tier, args: &Value) -> Result<Value, DispatchError> {
    let action = text_arg(args, "action").ok_or_else(|| derr("invalid_argument", "action is required", StatusCode::BAD_REQUEST))?;
    if let Some(problem) = crate::agent_actions::problem() {
        return Err(derr("unavailable", &format!("The action catalog is unavailable: {problem}"), StatusCode::SERVICE_UNAVAILABLE));
    }
    let mut params = match args.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Err(derr("invalid_argument", "params must be an object", StatusCode::BAD_REQUEST)),
    };
    let Some(row) = crate::agent_actions::row(action) else {
        return Err(derr("not_found", &format!("There is no action called {action}."), StatusCode::NOT_FOUND));
    };
    if !row.allowed() {
        return Err(agent_refusal(
            crate::refusals::Refusal::new(action, "excluded_action", "agent_actions.json", "Use retinue_actions to find an action your level allows."),
            &format!("{action} is not available to agents: {}", row.why),
        ));
    }
    let needed = row.level.unwrap_or(Tier::Owner);
    if needed > tier {
        return Err(agent_refusal(
            crate::refusals::Refusal::new(action, "not_allowed_at_level", "agent_actions.json (level)", format!("Ask the owner for the {} level in Retinue › Settings › Connections, or use an action within your level.", needed.label())),
            &format!("{action} needs the {} level in Retinue › Settings › Connections.", needed.label()),
        ));
    }
    if action == "settings.set" {
        if let Some(key) = params["key"].as_str() {
            agent_may_write_setting(key).map_err(|message| agent_refusal(
                crate::refusals::Refusal::new(action, "not_allowed_at_level", "setting_catalog.rs (guard)", "Ask the owner to change this switch at the desktop."),
                &message,
            ))?;
        }
    }
    // A standing approval is a permission rule, and those rows are the owner's;
    // the existing `answer_approval` tool answers one card at a time for the same
    // reason. `permission.reply` also fences desktop-only cards by origin below.
    if action == "permission.reply" && (params["remember"] == true || params.get("rememberScope").is_some()) {
        return Err(agent_refusal(
            crate::refusals::Refusal::new(action, "needs_owner_approval", "permission.reply (standing approvals)", "Answer this card once; ask the owner to save a standing approval in Retinue."),
            "Standing approvals are the owner's permission rules; answer this card once.",
        ));
    }
    // The same rule `update_bot` follows: Full access is the owner's switch, not
    // a parameter an agent can choose. `bypass` is refused wherever it appears,
    // because `session.permissions.set`, `session.model.update`, settings, project
    // overrides and automation or task payloads can all carry it below the top level.
    if carries_bypass(&params, 0) && !full_access_allowed(st) {
        return Err(agent_refusal(
            crate::refusals::Refusal::new(action, "full_access_refused", "agent_actions.json (Full access)", "Ask the owner for Full access in Retinue › Settings › Connections if you need it."),
            "Full access needs the owner's switch in Retinue › Settings › Connections.",
        ));
    }
    // A credential value never passes through an agent. The owner adds one at the
    // desktop, or attaches an existing secret by name; the refusal names the field.
    if let Some(field) = credential_field(&params, 0) {
        return Err(agent_refusal(
            crate::refusals::Refusal::new(action, "excluded_action", "external.rs (credential values)", "Ask the owner to add the value at the desktop, or attach an existing secret by name."),
            &format!("The \"{field}\" field is a credential value, and a value never passes through an agent. The owner adds it at the desktop, or attaches an existing secret by name."),
        ));
    }
    // The employee editor's fields are the employee's own; these belong to the
    // app's structure, and `update_bot` refuses them for the same reason.
    if matches!(action, "agent.create" | "agent.update") {
        for key in ["systemRole", "customArgs", "customEnv", "locked", "archived", "sortOrder", "parentAgentId", "presetId", "defaultFor"] {
            if params.get(key).is_some() {
                return Err(agent_refusal(
                    crate::refusals::Refusal::new(action, "excluded_action", "external.rs (employee structure)", "Ask the owner to change this in the employee editor."),
                    &format!("The \"{key}\" field stays with the owner; the employee editor and update_bot do not change it."),
                ));
            }
        }
    }
    // A locked employee refuses a purge before the owner is even asked: the card
    // would only fail on approval.
    if action == "agent.purge" {
        if let Some(id) = params["agentId"].as_str() {
            if st.db.agent_get(id).is_ok_and(|agent| crate::bot_is_locked(&agent)) {
                return Err(crate::locked_bot_error());
            }
        }
    }
    if row.asks_first() {
        let avoid_agent = (action == "agent.purge").then(|| params["agentId"].as_str()).flatten();
        let home = card_home(st, params["sessionId"].as_str(), avoid_agent);
        if !home.as_ref().is_some_and(|(session, _)| deletion_without_asking(st, session)) {
            let Some((session_id, agent_id)) = home else {
                return Err(derr("conflict", "There is no conversation to post the owner's approval card in. Open one first.", StatusCode::CONFLICT));
            };
            // The owner's card is the confirmation the handlers ask for.
            params["confirm"] = json!(true);
            let title = deletion_title(st, action, &params);
            let payload = json!({"action": action, "params": params, "client": st.external.client()});
            let id = crate::proposals::create_call_card(st, &session_id, agent_id.as_deref(), title.clone(), payload).await
                .map_err(|message| derr("conflict", &message, StatusCode::CONFLICT))?;
            return Ok(json!({
                "status": "pending_approval",
                "proposalId": id,
                "title": title,
                "message": format!("{title}. The owner was asked; nothing has been deleted yet."),
            }));
        }
        params["confirm"] = json!(true);
    }
    // The window's own dispatch, with the origin the existing MCP tools use so
    // the router's desktop-only fences (an `owner_computer` or connector card)
    // still refuse: an agent must not answer a card the owner keeps at the desktop.
    let result = crate::router::dispatch_as(crate::router::DispatchOrigin::ExternalMcp, st, action, params).await;
    match result {
        Ok(mut value) => {
            // The window reads every stored value; an agent's read hides one that
            // looks like a credential, the same rule `list_settings` follows.
            if action == "settings.get" { hide_credential_settings(&mut value); }
            Ok(value)
        }
        Err(error) => Err(error),
    }
}

/// One content-free line for a `retinue_call`: the client, the action, the
/// outcome and the duration. The parameters and the result's text are never
/// passed here.
async fn record_action(st: &AppState, action: &str, code: &str, class: Option<&'static str>, duration: Duration, session: Option<String>) {
    if !action.is_empty() {
        let _ = st.db.mcp_usage_record("external", safe_usage_tool(action), code, class, duration.as_millis() as u64, session.as_deref());
    }
    // Telemetry keeps the fixed tool name, never the action, which is a parameter.
    crate::telemetry::record_mcp(st, "retinue_call", code == "ok", class, duration, session.as_deref());
    let client = st.external.client().map(|name| clean(&name)).filter(|name| !name.is_empty()).unwrap_or_else(|| "MCP".to_owned());
    let action = if action.is_empty() { "retinue_call" } else { action };
    let line = format!("{client} called {action} through the Retinue MCP: {code}, {} ms.", duration.as_millis());
    crate::remote::audit(st, None, "mcp", &line).await;
}

// ---------------------------------------------------------------------------
// Reading helpers

fn bot_name(st: &AppState, agent_id: &str) -> Option<String> {
    st.db.agent_get(agent_id).ok().and_then(|agent| agent["name"].as_str().map(str::to_owned))
}

fn session_bot(st: &AppState, session_id: &str) -> Option<String> {
    st.db.session_brief(session_id).ok().and_then(|row| row["agentId"].as_str().and_then(|id| bot_name(st, id)))
}

/// The bot's id for a conversation: the dashboard needs both the id and the
/// name, and `session_bot` only ever returned the name.
fn bot_id_of(st: &AppState, session_id: &str) -> Option<String> {
    st.db.session_brief(session_id).ok().and_then(|row| row["agentId"].as_str().map(str::to_owned))
}

/// The running turn's own list. A plan the conversation kept from an earlier
/// turn is never relabelled as this turn's: the running turn shows only what it
/// wrote (the conversation copy when its `turnId` matches, else the turn row).
fn running_plan(st: &AppState, session_id: &str, turn: &str) -> Value {
    let kept = st.db.session_plan(session_id).ok().flatten().filter(|plan| plan["turnId"].as_str() == Some(turn));
    let (items, updated_at) = match kept {
        Some(plan) => (plan["items"].clone(), plan["updatedAt"].clone()),
        None => {
            let data = st.db.turn_data(turn).unwrap_or(Value::Null);
            (data["plan"]["items"].clone(), data["plan"]["updatedAt"].clone())
        }
    };
    if !items.is_array() { return Value::Null; }
    json!({
        "sessionId": session_id,
        "botId": bot_id_of(st, session_id),
        "botName": session_bot(st, session_id),
        "turnId": turn,
        "items": items,
        "updatedAt": updated_at,
    })
}

/// The bot a call is about, for its activity line: a bot id, a conversation's bot, or a new bot's name.
fn bot_for(st: &AppState, args: &Value) -> Option<String> {
    if let Some(id) = text_arg(args, "botId") { return bot_name(st, id); }
    if let Some(id) = text_arg(args, "sessionId") { return session_bot(st, id); }
    text_arg(args, "name").map(|name| cap(name, 60))
}

pub(crate) fn is_busy_state(state: &str) -> bool {
    matches!(state, "starting" | "working" | "waiting_permission" | "cancelling")
}

async fn busy_agents(st: &AppState) -> HashSet<String> {
    let active: HashSet<String> = st.active_turns.lock().await.keys().cloned().collect();
    st.db.session_list(false).unwrap_or_default().iter()
        .filter(|row| row["id"].as_str().is_some_and(|id| active.contains(id)) || row["state"].as_str().is_some_and(is_busy_state))
        .filter_map(|row| row["agentId"].as_str().map(str::to_owned))
        .collect()
}

fn project_path_of(st: &AppState, agent: &Value) -> Option<String> {
    // A bot's folder comes from the project it works in. The legacy
    // `defaultProject` path is deliberately not read any more (2026-11-01): bots
    // work across projects, so no single stored path describes where they work.
    agent["projectId"].as_str().and_then(|id| st.db.project_get(id).ok()).and_then(|project| project["path"].as_str().filter(|path| !path.is_empty()).map(|path| crate::worktree::native_string(Path::new(path))))
}

/// A bot as the MCP shows it: allowlisted fields only (never instructions, environment or profile values).
fn bot_view(st: &AppState, agent: &Value, runtimes: &[Value], busy: &HashSet<String>) -> Value {
    let provider = runtimes.iter().find(|runtime| runtime["id"] == agent["runtimeId"]).and_then(|runtime| runtime["provider"].as_str()).unwrap_or("");
    let id = agent["id"].as_str().unwrap_or("");
    json!({
        "id": id,
        "name": agent["name"],
        "role": agent["role"].as_str().filter(|role| !role.is_empty()),
        "provider": provider,
        "model": agent["model"],
        "effort": agent["thinking"],
        "approvalMode": agent["effectiveApprovalMode"],
        "projectPath": project_path_of(st, agent),
        "status": if busy.contains(id) { "busy" } else { "idle" },
        "isManager": agent["systemRole"] == "manager",
    })
}

/// The tool step a running turn is on, when its title is safe to show.
fn doing_now(st: &AppState, session_id: &str) -> Option<String> {
    let detail = st.db.session_detail(session_id).ok()?;
    let tools = detail["tools"].as_array()?;
    let title = tools.iter().rev().find(|tool| tool["state"] == "running")?["title"].as_str()?;
    (!retinue_security::contains_secret_marker(title)).then(|| cap(title, 120))
}

/// Cards that wait for the owner. Questions and proposals have their own answers,
/// and owner-computer/connector consent cards are desktop-only, so none of them
/// are exposed or answerable as MCP approvals.
fn is_approval(card: &Value) -> bool {
    !matches!(
        card["kind"].as_str(),
        Some("question") | Some("proposal") | Some("owner_computer") | Some("connector")
    )
}

fn card_view(st: &AppState, card: &Value) -> Value {
    let session = card["sessionId"].as_str().unwrap_or("");
    json!({
        "id": card["id"],
        "sessionId": session,
        "bot": session_bot(st, session),
        "tool": card["title"].as_str().map(|title| cap(title, 120)),
        "summary": card["detail"].as_str().map(|detail| cap(detail, 300)),
    })
}

fn approvals(st: &AppState, session_id: &str) -> Vec<Value> {
    st.db.permissions_pending(session_id).unwrap_or_default().iter().filter(|card| is_approval(card)).map(|card| card_view(st, card)).collect()
}

fn require_session(st: &AppState, args: &Value) -> Result<(String, Value), String> {
    let id = text_arg(args, "sessionId").ok_or("sessionId is required.")?.to_owned();
    let row = st.db.session_brief(&id).map_err(|_| "That conversation was not found.".to_owned())?;
    Ok((id, row))
}

// ---------------------------------------------------------------------------
// Viewer tools

async fn get_status(st: &AppState) -> ToolResult {
    let bots = st.db.agent_list(false, None).map_err(|error| fail(agent_error(error)))?.into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect::<Vec<_>>().len();
    let turns: Vec<(String, String)> = st.active_turns.lock().await.iter().map(|(session, turn)| (session.clone(), turn.clone())).collect();
    let running: Vec<Value> = turns.iter().map(|(session, turn)| json!({
        "sessionId": session,
        "bot": session_bot(st, session),
        "botId": bot_id_of(st, session),
        "botName": session_bot(st, session),
        "startedAt": st.db.turn_started_at(turn).ok().flatten(),
        "doingNow": doing_now(st, session),
        "plan": running_plan(st, session, turn),
    })).collect();
    // The global "Bots working at once" limit and every conversation with a
    // message waiting. A fifth lane used to queue with no visible reason; the
    // answer now says how many run of how many, and who waits.
    let limit = crate::global_concurrency_limit(st);
    let queued: Vec<Value> = st.db.queue_overview().unwrap_or_default().into_iter().map(|(session, count)| json!({
        "sessionId": session,
        "bot": session_bot(st, &session),
        "messages": count,
        "paused": st.queue.is_paused(&session),
    })).collect();
    Ok(json!({
        "appVersion": env!("CARGO_PKG_VERSION"),
        "botCount": bots,
        "runningTurns": running,
        "concurrency": {"running": turns.len(), "limit": limit, "queued": queued},
        "backgroundWork": st.external.background_sessions(),
        "pendingApprovals": approvals(st, "").len(),
    }))
}

/// `get_plan`: the conversation's own task list, never one it no longer owns.
/// `plan.current` is true only while the turn that wrote the list is still
/// running; otherwise the list is the latest from an earlier turn, and
/// `runningTurnId` says which turn is running now (or null).
async fn get_plan(st: &AppState, args: &Value) -> ToolResult {
    let (session_id, row) = require_session(st, args)?;
    let running = st.active_turns.lock().await.get(&session_id).cloned();
    let kept = st.db.session_plan(&session_id).map_err(|error| fail(agent_error(error)))?;
    let plan = match kept {
        Some(plan) => {
            let from = plan["turnId"].as_str().unwrap_or("");
            json!({
                "turnId": plan["turnId"].clone(),
                "items": plan["items"].clone(),
                "updatedAt": plan["updatedAt"].clone(),
                "current": running.as_deref() == Some(from),
            })
        }
        None => Value::Null,
    };
    Ok(json!({
        "sessionId": session_id,
        "botId": row["agentId"].clone(),
        "botName": session_bot(st, &session_id),
        "runningTurnId": running,
        "plan": plan,
    }))
}

async fn list_bots(st: &AppState) -> ToolResult {
    let agents = st.db.agent_list(false, None).map_err(|error| fail(agent_error(error)))?.into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect::<Vec<_>>();
    let runtimes = st.runtimes.read().await.clone();
    let busy = busy_agents(st).await;
    Ok(json!(agents.iter().map(|agent| bot_view(st, agent, &runtimes, &busy)).collect::<Vec<_>>()))
}

async fn list_runtimes(st: &AppState) -> ToolResult {
    let runtimes = st.runtimes.read().await.clone();
    let mut rows = Vec::new();
    for runtime in runtimes {
        let provider = runtime["provider"].as_str().unwrap_or("");
        let models = match tokio::time::timeout(Duration::from_secs(8), crate::catalog::get(st, &runtime, None, None, crate::catalog::Mode::Fresh)).await {
            Ok(Ok(Some(served))) => served.value["models"].as_array().map(|models| models.iter().map(|model| json!({
                "id": model["id"],
                "efforts": model["supportedThinking"].as_array().cloned().unwrap_or_default(),
            })).collect::<Vec<_>>()).unwrap_or_default(),
            _ => Vec::new(),
        };
        rows.push(json!({"id": runtime["id"], "provider": provider, "label": crate::provider_display_name(provider), "models": models}));
    }
    Ok(json!(rows))
}

async fn list_projects(st: &AppState) -> ToolResult {
    let projects = st.db.project_list().map_err(|error| fail(agent_error(error)))?;
    let agents = st.db.agent_list(false, None).map_err(|error| fail(agent_error(error)))?.into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect::<Vec<_>>();
    let sessions = st.db.session_list(false).map_err(|error| fail(agent_error(error)))?;
    let mut rows: Vec<(String, Value)> = Vec::new();
    for project in &projects {
        let Some(path) = project["path"].as_str().filter(|path| !path.is_empty()) else { continue };
        let key = crate::worktree::normalize(Path::new(path));
        if rows.iter().any(|(seen, _)| *seen == key) { continue; }
        // The bots that have a conversation in the project, plus those that default to it.
        let ids: Vec<&str> = agents.iter().filter(|agent| agent["projectId"] == project["id"] || sessions.iter().any(|row| row["projectId"] == project["id"] && (row["agentId"] == agent["id"] || row["link"]["peerAgentId"] == agent["id"]))).filter_map(|agent| agent["id"].as_str()).collect();
        rows.push((key, json!({"path": path, "projectId": project["id"], "name": project["name"], "botIds": ids})));
    }
    let paths: Vec<String> = rows.iter().filter_map(|(_, row)| row["path"].as_str().map(str::to_owned)).collect();
    let git = tokio::task::spawn_blocking(move || paths.iter().map(|path| crate::worktree::repo_root(Path::new(path)).is_some()).collect::<Vec<_>>()).await.unwrap_or_default();
    Ok(json!(rows.into_iter().zip(git.into_iter().chain(std::iter::repeat(false))).map(|((_, mut row), is_git)| { row["isGitRepo"] = json!(is_git); row }).collect::<Vec<_>>()))
}

fn list_conversations(st: &AppState, args: &Value) -> ToolResult {
    let limit = count_arg(args, "limit", 20, 100);
    let bot = text_arg(args, "botId");
    let project = text_arg(args, "projectId");
    let rows = st.db.session_list(false).map_err(|error| fail(agent_error(error)))?;
    let items: Vec<Value> = rows.iter()
        .filter(|row| bot.is_none_or(|bot| row["agentId"].as_str() == Some(bot)))
        .filter(|row| project.is_none_or(|project| row["projectId"].as_str() == Some(project)))
        .take(limit)
        .map(|row| {
            let mut item = json!({"sessionId": row["id"], "botId": row["agentId"], "title": row["title"], "projectId": row["projectId"], "projectName": row["projectName"], "state": row["state"], "updatedAt": row["updatedAt"]});
            if let Some(worktree) = row["link"]["worktree"].as_object() {
                item["worktree"] = json!({"path": worktree.get("path"), "branch": worktree.get("branch")});
            }
            item
        }).collect();
    Ok(json!(items))
}

/// The time a stored record carries, for ordering a tool step among messages.
fn stamp(value: &Value) -> Option<DateTime<Utc>> {
    value.as_str().and_then(|text| DateTime::parse_from_rfc3339(text).ok()).map(|at| at.with_timezone(&Utc))
}

/// The error of a failed turn, as the app shows it: the plain message and the Details line.
pub(crate) fn turn_error(turn: &Value) -> Option<Value> {
    if turn["state"].as_str() != Some("error") { return None; }
    let class = turn["failureClass"].as_str();
    let message = match class {
        Some(class) => crate::failure_public_message(class).to_owned(),
        None => turn["failureMessage"].as_str().unwrap_or("The turn could not be completed.").to_owned(),
    };
    // The classified reason travels beside the sentence, so a caller can tell a
    // timeout from a process that stopped (11 December 2026).
    let mut error = json!({"message": message});
    if let Some(class) = class { error["class"] = json!(class); }
    // The start-up step a timeout named, when there was one (12 December 2026).
    if let Some(step) = turn["failureStep"].as_str() { error["step"] = json!(step); }
    if let Some(detail) = turn["detail"].as_str().filter(|detail| !detail.is_empty()) {
        error["detail"] = json!(if retinue_security::contains_secret_marker(detail) { "(hidden)".to_owned() } else { cap(detail, 1000) });
    }
    Some(error)
}

/// A conversation as one list: its messages, with each tool step reduced to a line.
///
/// `keep_tool_detail` keeps a tool row's own title and its `detail.command` and
/// `detail.output` beside the line. It is set for a conversation read from a
/// linked machine: the far gateway keeps those for a `machine` device, and the
/// work log is the point of reading there. A conversation on this computer keeps
/// the line only, as before.
/// A short, safe title for one tool row: the provider's own words when it had
/// any, else the first words of the command, the file name or the search
/// pattern. The stored row often says only "Ran a command"; the detail carries
/// what the work actually was. `safe_tool_title` cuts host paths and secrets.
pub(crate) fn tool_row_title(tool: &Value) -> String {
    let stored = tool["title"].as_str().unwrap_or("Tool").trim();
    let detail = &tool["detail"];
    let generic = matches!(stored, "" | "Tool" | "Activity" | "Ran a command" | "Ran a shell command");
    let derived = if generic {
        let first_line = |text: &str, limit: usize| text.lines().next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect::<String>();
        detail["label"].as_str().map(str::to_owned)
            .or_else(|| detail["command"].as_str().map(|command| format!("Ran {}", first_line(command, 80))))
            .or_else(|| detail["path"].as_str().map(|path| format!("Worked on {}", path.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or(path))))
            .or_else(|| detail["pattern"].as_str().map(|pattern| format!("Searched {}", first_line(pattern, 60))))
            .or_else(|| detail["query"].as_str().map(|query| format!("Searched {}", first_line(query, 60))))
            .or_else(|| detail["tool"].as_str().map(str::to_owned))
            .unwrap_or_else(|| stored.to_owned())
    } else {
        stored.to_owned()
    };
    crate::remote::policy::safe_tool_title(&derived)
}

pub(crate) fn conversation_items(detail: &Value, keep_tool_detail: bool) -> Vec<Value> {
    let mut tools: Vec<(Option<DateTime<Utc>>, Value)> = detail["tools"].as_array().cloned().unwrap_or_default().iter().map(|tool| {
        let title = tool_row_title(tool);
        let mut item = json!({
            "id": tool["id"], "role": "tool", "text": format!("{title} ({})", tool["state"].as_str().unwrap_or("done")),
            "createdAt": tool["startedAt"], "kind": "tool",
        });
        if keep_tool_detail {
            item["title"] = json!(title);
            if let Some(field) = tool["detail"].as_object() {
                for key in ["command", "output"] {
                    if let Some(text) = field.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                        item[key] = json!(cap(text, TOOL_DETAIL_CHARS));
                    }
                }
            }
        }
        (stamp(&tool["startedAt"]), item)
    }).collect();
    for turn in detail["turns"].as_array().cloned().unwrap_or_default() {
        let Some(error) = turn_error(&turn) else { continue };
        let text = match error["detail"].as_str() { Some(detail) => format!("{}
{detail}", error["message"].as_str().unwrap_or("")), None => error["message"].as_str().unwrap_or("").to_owned() };
        let at = turn["completedAt"].clone();
        let mut item = json!({"id": format!("{}-error", turn["id"].as_str().unwrap_or("turn")), "role": "error", "text": text, "createdAt": at, "kind": "error"});
        if let Some(class) = error["class"].as_str() { item["failureClass"] = json!(class); }
        tools.push((stamp(&at), item));
    }
    tools.sort_by_key(|(at, _)| (at.is_none(), *at));
    let mut tools = tools.into_iter().peekable();
    let mut items = Vec::new();
    for message in detail["messages"].as_array().cloned().unwrap_or_default() {
        // 28 November 2026 (orchestration, B7): thinking never leaves the machine
        // that produced it, so a conversation read for another machine or for a
        // tool never carries a thinking row. The gateway drops it as well.
        if message["role"] == "thinking" { continue; }
        let at = stamp(&message["createdAt"]);
        while tools.peek().is_some_and(|(tool_at, _)| tool_at.is_some() && at.is_some() && *tool_at <= at) {
            items.push(tools.next().map(|(_, tool)| tool).unwrap_or(Value::Null));
        }
        let mut item = json!({
            "id": message["id"], "role": message["role"], "text": cap(message["content"].as_str().unwrap_or(""), MAX_MESSAGE_CHARS),
            "createdAt": message["createdAt"], "kind": message["meta"]["kind"].as_str().unwrap_or("message"),
        });
        if message["meta"]["origin"].is_object() { item["origin"] = message["meta"]["origin"].clone(); }
        // A generated image names its record and where it stands; its path and its
        // bytes stay on the host.
        if message["meta"]["kind"] == "generated_image" {
            item["mediaId"] = message["meta"]["mediaId"].clone();
            item["status"] = message["meta"]["status"].clone();
        }
        if let Some(images) = message["attachments"].as_array().filter(|images| !images.is_empty()) {
            item["images"] = json!(images.iter().map(|image| json!({"path": image["path"]})).collect::<Vec<_>>());
        }
        items.push(item);
    }
    items.extend(tools.map(|(_, tool)| tool));
    items
}

/// The most messages one `read_conversation` reply may hold.
const READ_CONVERSATION_MAX_BYTES: usize = 128 * 1024;

/// One page of a conversation's items, oldest first, with what the caller needs
/// to read the rest (wave 3, `docs/plans/nod-adoption-plan.md`, idea 8).
///
/// `after` and `before` are message ids, never both. Without either, the page is
/// the newest `limit` items; with `after`, the items after that message; with
/// `before`, the newest `limit` items before it. The page is then cut to
/// `max_bytes` of JSON, always keeping at least one item, so one huge message
/// cannot make the reply unbounded.
pub(crate) fn conversation_page(items: Vec<Value>, after: Option<&str>, before: Option<&str>, limit: usize, max_bytes: usize) -> Result<Value, String> {
    let total = items.len();
    let position = |id: &str| items.iter().position(|item| item["id"].as_str() == Some(id));
    let (mut window, range): (Vec<Value>, usize) = match (after, before) {
        (Some(_), Some(_)) => return Err("Give afterMessageId or beforeMessageId, not both.".to_owned()),
        (Some(after), None) => {
            let at = position(after).ok_or("afterMessageId is not in this conversation.")?;
            (items.into_iter().skip(at + 1).take(limit).collect(), total - (at + 1))
        }
        (None, Some(before)) => {
            let at = position(before).ok_or("beforeMessageId is not in this conversation.")?;
            let mut page: Vec<Value> = items.into_iter().take(at).collect();
            let keep = page.len().saturating_sub(limit);
            (page.split_off(keep), at)
        }
        (None, None) => {
            let keep = total.saturating_sub(limit);
            (items.into_iter().skip(keep).collect(), total)
        }
    };
    // The newest items that fit, never none: one huge message must still come
    // back, or a caller could never read past it.
    let mut bytes = 0usize;
    let mut first_kept = window.len().saturating_sub(1);
    for (index, item) in window.iter().enumerate().rev() {
        let size = item.to_string().len();
        if bytes + size > max_bytes && index + 1 < window.len() {
            break;
        }
        bytes += size;
        first_kept = index;
    }
    window.drain(..first_kept);
    let first = window.first().and_then(|item| item["id"].as_str()).map(str::to_owned);
    let last = window.last().and_then(|item| item["id"].as_str()).map(str::to_owned);
    Ok(json!({
        "messages": window,
        "count": window.len(),
        "totalCount": total,
        "truncated": window.len() < range,
        "firstId": first,
        "lastId": last,
        "bytes": bytes,
        "capBytes": max_bytes,
    }))
}

fn read_conversation(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    let limit = count_arg(args, "limit", 50, 200);
    let detail = st.db.session_detail(&id).map_err(|_| "That conversation was not found.".to_owned())?;
    let items = conversation_items(&detail, false);
    conversation_page(items, text_arg(args, "afterMessageId"), text_arg(args, "beforeMessageId"), limit, READ_CONVERSATION_MAX_BYTES)
}

/// The metrics of a conversation's last `last` turns, oldest first. Unknown values are left out.
fn metrics_of(st: &AppState, session_id: &str, last: usize) -> Vec<Value> {
    let Ok(detail) = st.db.session_detail(session_id) else { return Vec::new() };
    let tools = detail["tools"].as_array().cloned().unwrap_or_default();
    let turns = detail["turns"].as_array().cloned().unwrap_or_default();
    let skip = turns.len().saturating_sub(last);
    turns.iter().skip(skip).map(|turn| {
        let id = turn["id"].as_str().unwrap_or("");
        let mut row = json!({
            "turnId": id,
            "startedAt": turn["createdAt"],
            "toolCalls": tools.iter().filter(|tool| tool["turnId"].as_str() == Some(id)).count(),
            "outcome": turn["state"],
        });
        if let (Some(start), Some(end)) = (stamp(&turn["createdAt"]), stamp(&turn["completedAt"])) {
            row["endedAt"] = turn["completedAt"].clone();
            row["durationMs"] = json!((end - start).num_milliseconds().max(0));
        }
        if let Some(class) = turn["failureClass"].as_str() { row["failureClass"] = json!(class); }
        if let Some(error) = turn_error(turn) { row["error"] = error; }
        if let Ok((input, output)) = st.db.turn_usage_tokens(id) {
            if let Some(input) = input { row["inputTokens"] = json!(input); }
            if let Some(output) = output { row["outputTokens"] = json!(output); }
        }
        row
    }).collect()
}

fn turn_metrics(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    Ok(json!(metrics_of(st, &id, count_arg(args, "last", 5, 50))))
}

/// What one conversation says about waiting right now: finished (with its reply
/// and error), waiting on a card, or still busy.
fn wait_state(st: &AppState, id: &str) -> Value {
    let state = st.db.session_state(id).ok().flatten().unwrap_or_default();
    json!({"state": state})
}

/// A plain message waiting behind a turn. A scheduled send-later item is not
/// work the wait is about, so it never keeps a waiter open.
fn queued_plain(st: &AppState, id: &str) -> i64 {
    st.db.queue_list(id).unwrap_or_default().iter().filter(|item| item["status"] == "queued" && item["kind"] == "user").count() as i64
}

/// One check of a conversation for `wait_for_turn`. `Some(payload)` is the
/// answer (finished, or a card is waiting); `None` means keep waiting.
async fn wait_check(st: &AppState, id: &str, watched: Option<&str>) -> Option<Value> {
    let state = wait_state(st, id);
    let busy = crate::team::session_busy(st, id).await;
    // A queued message with no turn yet is still work ahead of the answer.
    let queued = queued_plain(st, id);
    if busy || queued > 0 {
        let waiting: Vec<Value> = st.db.permissions_pending(id).unwrap_or_default().iter().map(|card| {
            let mut view = card_view(st, card);
            view["kind"] = json!(if is_approval(card) { "approval" } else { card["kind"].as_str().unwrap_or("question") });
            view
        }).collect();
        if !waiting.is_empty() {
            let mut answer = json!({"done": false, "state": state["state"], "approvalPending": true, "approvals": waiting});
            if let Some(note) = st.external.background(id) { answer["backgroundWork"] = note["steps"].clone(); }
            return Some(answer);
        }
        return None;
    }
    if queued > 0 { return None; }
    // The reply and the metrics come from one turn: the newest, since nothing is busy or queued
    // now. Before, the reply came from the turn watched when the wait began, which was the
    // previous turn when the message was still queued, while the metrics came from the newest;
    // a turn with no reply also borrowed an older turn's text (function tests, 13 December 2026).
    let newest = metrics_of(st, id, 1).pop();
    let turn = newest.as_ref().and_then(|metrics| metrics["turnId"].as_str().map(str::to_owned)).or_else(|| watched.map(str::to_owned));
    let reply = turn.as_deref().and_then(|turn| st.db.turn_reply(id, turn).ok().flatten());
    let mut done = json!({"done": true, "state": state["state"]});
    if let Some(turn) = &turn { done["turnId"] = json!(turn); }
    if let Some(reply) = reply { done["reply"] = json!(cap(&reply, 60_000)); }
    if let Some(metrics) = newest {
        if let Some(error) = metrics.get("error") {
            done["error"] = error.clone();
            if let Some(class) = error.get("class") { done["failureClass"] = class.clone(); }
        }
        if let Some(class) = metrics.get("failureClass") { done["failureClass"] = class.clone(); }
        done["metrics"] = metrics;
    }
    if let Some(note) = st.external.background(id) {
        done["backgroundWork"] = note["steps"].clone();
        done["continueWhenDone"] = json!(true);
    }
    Some(done)
}

/// The turn a wait should report: the running one, or the newest finished one.
fn watched_turn(st: &AppState, id: &str, running: Option<String>) -> Option<String> {
    running.or_else(|| st.db.session_detail(id).ok().and_then(|detail| detail["turns"].as_array().and_then(|turns| turns.last().and_then(|turn| turn["id"].as_str().map(str::to_owned)))))
}

async fn wait_for_turn(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    let secs = args.get("timeoutSecs").and_then(Value::as_u64).unwrap_or(120).clamp(1, MAX_WAIT_SECS);
    let deadline = Instant::now() + Duration::from_secs(secs);
    let running_turn = st.active_turns.lock().await.get(&id).cloned();
    let watched = watched_turn(st, &id, running_turn);
    loop {
        // Register first, then read: a change between the two still wakes this
        // wait instead of being missed.
        let notified = st.external.changed_notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if let Some(answer) = wait_check(st, &id, watched.as_deref()).await { return Ok(answer); }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            let state = wait_state(st, &id);
            let mut answer = json!({"done": false, "state": state["state"], "timedOut": true});
            if let Some(note) = st.external.background(&id) { answer["backgroundWork"] = note["steps"].clone(); }
            return Ok(answer);
        }
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(WAIT_STEP.min(left)) => {}
        }
    }
}

/// `wait_for_any {sessionIds, timeoutSecs}`: watches several conversations and
/// returns when the first finishes or needs an answer. One notification wakes
/// it; the per-session safety net is only there so a missed event still ends.
async fn wait_for_any(st: &AppState, args: &Value) -> ToolResult {
    let ids = args.get("sessionIds").and_then(Value::as_array).ok_or("sessionIds must be an array of conversation ids.")?;
    if ids.is_empty() || ids.len() > 20 { return Err("sessionIds must name 1 to 20 conversations.".to_owned()); }
    let mut sessions: Vec<String> = Vec::new();
    for value in ids {
        let id = value.as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or("Each sessionIds entry must be a conversation id.")?.to_owned();
        if sessions.contains(&id) { continue; }
        st.db.session_brief(&id).map_err(|_| format!("The conversation {id} was not found."))?;
        sessions.push(id);
    }
    let secs = args.get("timeoutSecs").and_then(Value::as_u64).unwrap_or(DEFAULT_ANY_WAIT_SECS).clamp(1, MAX_WAIT_SECS);
    let deadline = Instant::now() + Duration::from_secs(secs);
    let watched: std::collections::HashMap<String, Option<String>> = {
        let active = st.active_turns.lock().await;
        sessions.iter().map(|id| (id.clone(), watched_turn(st, id, active.get(id).cloned()))).collect()
    };
    loop {
        let notified = st.external.changed_notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let mut rows = Vec::new();
        let mut winner: Option<(String, Value)> = None;
        for id in &sessions {
            let state = wait_state(st, id);
            let busy = crate::team::session_busy(st, id).await;
            let queued = queued_plain(st, id);
            let waiting: Vec<Value> = if busy {
                st.db.permissions_pending(id).unwrap_or_default().iter().map(|card| {
                    let mut view = card_view(st, card);
                    view["kind"] = json!(if is_approval(card) { "approval" } else { card["kind"].as_str().unwrap_or("question") });
                    view
                }).collect()
            } else { Vec::new() };
            let mut row = json!({"sessionId": id, "state": state["state"], "busy": busy, "queued": queued, "approvalPending": !waiting.is_empty()});
            if let Some(note) = st.external.background(id) { row["backgroundWork"] = note["steps"].clone(); }
            rows.push(row);
            // The first conversation that is not busy, has nothing queued, or
            // holds a card, is the answer. Later rows are still listed.
            if winner.is_none() && ((!busy && queued == 0) || !waiting.is_empty()) {
                let mut answer = if busy {
                    json!({"done": false, "sessionId": id, "state": state["state"], "approvalPending": true, "approvals": waiting})
                } else {
                    wait_check(st, id, watched.get(id).and_then(|turn| turn.as_deref())).await.unwrap_or_else(|| json!({"done": true, "sessionId": id, "state": state["state"]}))
                };
                answer["sessionId"] = json!(id);
                winner = Some((id.clone(), answer));
            }
        }
        if let Some((_, mut answer)) = winner {
            answer["sessions"] = json!(rows);
            return Ok(answer);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() { return Ok(json!({"done": false, "timedOut": true, "sessions": rows})); }
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(WAIT_STEP.min(left)) => {}
        }
    }
}

/// `continue_when_done {sessionId, text?, timeoutSecs?}`: waits until the steps
/// a finished turn left running have all completed, then sends one follow-up
/// prompt so the agent carries the work on. It never polls: the daemon wakes it
/// on every tool change.
async fn continue_when_done(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    let secs = args.get("timeoutSecs").and_then(Value::as_u64).unwrap_or(120).clamp(1, MAX_WAIT_SECS);
    let text = text_arg(args, "text").unwrap_or("The background work from your last turn has finished. Continue from where you stopped and report what you find.");
    if text.chars().count() > MAX_TEXT_CHARS { return Err(format!("text is longer than {MAX_TEXT_CHARS} characters.")); }
    let started = Instant::now();
    let deadline = started + Duration::from_secs(secs);
    let Some(note) = st.external.background(&id) else {
        return Ok(json!({"done": true, "sessionId": id, "started": false, "note": "No background work was recorded for this conversation."}));
    };
    let turn = note["turnId"].as_str().unwrap_or("").to_owned();
    loop {
        let notified = st.external.changed_notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let running = st.db.session_detail(&id).ok().and_then(|detail| {
            detail["tools"].as_array().map(|tools| tools.iter().filter(|tool| tool["state"] == "running" && tool["turnId"].as_str() == Some(turn.as_str())).cloned().collect::<Vec<_>>())
        }).unwrap_or_default();
        if running.is_empty() {
            // A turn already running is the continuation: the note's own block
            // is in that prompt, so no second one is sent.
            if crate::team::session_busy(st, &id).await {
                return Ok(json!({"done": true, "sessionId": id, "started": false, "alreadyRunning": true}));
            }
            let client = st.external.client();
            let client = client.as_deref().unwrap_or("MCP");
            match crate::session_prompt_for_mcp(st, json!({"sessionId": id, "text": text, "meta": {"kind": "mcp", "client": client}})).await {
                Ok(sent) => return Ok(json!({"done": true, "sessionId": id, "started": true, "turnId": sent["turnId"], "waitedMs": started.elapsed().as_millis() as u64})),
                Err(error) if error.1.code == "conflict" => {
                    let mut queued = queue_message(st, &id, text, client).await?;
                    queued["done"] = json!(true);
                    queued["started"] = json!(false);
                    queued["waitedMs"] = json!(started.elapsed().as_millis() as u64);
                    return Ok(queued);
                }
                Err(error) => return Err(fail(error)),
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(json!({"done": false, "timedOut": true, "sessionId": id, "steps": note["steps"].clone(), "running": running.iter().map(|tool| json!({"id": tool["id"], "title": tool["title"]})).collect::<Vec<_>>()}));
        }
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(WAIT_STEP.min(left)) => {}
        }
    }
}

async fn worktree_status(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    let detail = st.db.session_detail(&id).map_err(|_| "That conversation was not found.".to_owned())?;
    let worktree = detail["link"]["worktree"].clone();
    let (Some(path), true) = (worktree["path"].as_str().map(PathBuf::from), worktree.is_object()) else { return Ok(Value::Null) };
    if !path.is_dir() { return Ok(Value::Null); }
    let base_commit = worktree["baseCommit"].as_str().unwrap_or("").to_owned();
    let inspected = {
        let (path, base_commit) = (path.clone(), base_commit.clone());
        tokio::task::spawn_blocking(move || crate::worktree::inspect(&path, &base_commit).map(|summary| (summary, crate::worktree::commits_ahead(&path, &base_commit)))).await
    };
    let Ok(Ok((summary, ahead))) = inspected else { return Err("Git could not read that conversation's copy.".to_owned()) };
    Ok(json!({
        "path": worktree["path"], "branch": worktree["branch"], "base": worktree["base"],
        "filesChanged": summary.files.len(), "files": summary.files.iter().take(50).collect::<Vec<_>>(),
        "insertions": summary.insertions, "deletions": summary.deletions, "untracked": summary.untracked,
        "commitsAhead": ahead,
    }))
}

fn list_approvals(st: &AppState) -> ToolResult {
    Ok(json!(approvals(st, "")))
}

// ---------------------------------------------------------------------------
// Chat tools

pub(crate) fn valid_text(args: &Value) -> Result<String, String> {
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    if text.trim().is_empty() { return Err("text is required.".to_owned()); }
    if text.chars().count() > MAX_TEXT_CHARS { return Err(format!("text is longer than {MAX_TEXT_CHARS} characters.")); }
    Ok(text.to_owned())
}

/// The bot's newest conversation that is its own (not a side, scheduled or task run).
/// With `project`, only a conversation in that project counts.
fn latest_conversation(st: &AppState, agent_id: &str, project: Option<&str>) -> Option<String> {
    st.db.session_list(false).ok()?.iter().find(|row| {
        row["agentId"].as_str() == Some(agent_id) && !matches!(row["link"]["kind"].as_str(), Some("side") | Some("automation") | Some("task"))
            && project.is_none_or(|project| row["projectId"].as_str() == Some(project))
    }).and_then(|row| row["id"].as_str().map(str::to_owned))
}

/// Below the Operator level a new conversation may only use the bot's own folder or a project the owner registered.
fn allowed_folder(st: &AppState, tier: Tier, agent: &Value, requested: &str) -> Result<(), String> {
    if tier >= Tier::Operator { return Ok(()); }
    let wanted = crate::worktree::normalize(Path::new(requested));
    let own = crate::worktree::normalize(&crate::team::workspace_for(st, agent));
    let known = st.db.project_list().unwrap_or_default().iter().filter_map(|project| project["path"].as_str().map(|path| crate::worktree::normalize(Path::new(path)))).any(|path| path == wanted);
    if wanted == own || known { Ok(()) } else { Err(format!("That folder is neither this bot's own nor a registered project. {}", needs(Tier::Operator))) }
}

/// Phase 1B: one message to 2 to 6 bots, each in a new conversation of its own.
async fn fan_out(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let text = valid_text(args)?;
    let worktrees = match args.get("worktrees") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_bool().ok_or("worktrees must be true or false.")?),
    };
    // Below the Operator level the default is no worktree, and asking for one is refused.
    if tier < Tier::Operator && worktrees == Some(true) { return Err(needs(Tier::Operator)); }
    let mut params = json!({"agentIds": args.get("botIds").cloned().unwrap_or(Value::Null), "text": text});
    if tier < Tier::Operator { params["worktrees"] = json!(false); } else if let Some(flag) = worktrees { params["worktrees"] = json!(flag); }
    if let Some(project) = text_arg(args, "projectId") { params["projectId"] = json!(project); }
    let client = st.external.client();
    let (fanout, rows) = crate::fanout::start(st, &params, Some(client.as_deref().unwrap_or("MCP"))).await.map_err(fail)?;
    Ok(json!({"fanoutId": fanout["id"], "rows": rows.iter().map(|row| json!({"botId": row["agentId"], "sessionId": row["sessionId"], "error": row["error"]})).collect::<Vec<_>>()}))
}

async fn send_message(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let text = valid_text(args)?;
    let want_worktree = args.get("worktree").and_then(Value::as_bool).unwrap_or(false);
    if want_worktree && tier < Tier::Operator { return Err(needs(Tier::Operator)); }
    if args.get("whenLimitResets").and_then(Value::as_bool) == Some(true) {
        let id = text_arg(args, "sessionId").ok_or("whenLimitResets needs a sessionId.")?;
        let client = st.external.client();
        let row = st.db.session_brief(id).map_err(|_| "That conversation was not found.".to_owned())?;
        if row["link"]["kind"] == "side" { return Err("That is a side conversation and is read-only.".to_owned()); }
        let added = crate::queue::add_marked(st, json!({"sessionId": id, "text": text, "whenLimitResets": true}), Some(client.as_deref().unwrap_or("MCP"))).await.map_err(fail)?;
        let mut answer = queued_outcome(st, id.to_owned(), &added["item"], "waiting_for_limit").await;
        answer["whenLimitResets"] = json!(true);
        answer["dueAt"] = added["item"]["dueAt"].clone();
        if let Some(failure) = st.db.latest_turn_failure(id).ok().flatten() { answer["lastFailure"] = failure; }
        return Ok(answer);
    }
    let new_conversation = args.get("newConversation").and_then(Value::as_bool).unwrap_or(false);
    let client = st.external.client();
    let client_name = client.as_deref().unwrap_or("MCP");
    let mut created: Option<Value> = None;
    let mut worktree: Option<Value> = None;
    let session_id = match (text_arg(args, "sessionId"), text_arg(args, "botId")) {
        (Some(_), _) if new_conversation || want_worktree => return Err("sessionId continues an existing conversation; use botId for a new one.".to_owned()),
        (Some(id), _) => {
            let row = st.db.session_brief(id).map_err(|_| "That conversation was not found.".to_owned())?;
            if row["link"]["kind"] == "side" { return Err("That is a side conversation and is read-only.".to_owned()); }
            id.to_owned()
        }
        (None, Some(bot)) => {
            let agent = st.db.agent_get(bot).map_err(|_| "That bot was not found.".to_owned())?;
            if agent["archived"] == true { return Err("That bot is archived.".to_owned()); }
            // The project the caller named: by id, or by the folder of a registered project.
            let mut project_id: Option<String> = None;
            let mut named_folder: Option<PathBuf> = None;
            if let Some(wanted) = text_arg(args, "projectId") {
                let project = st.db.project_get(wanted).map_err(|_| "That project was not found.".to_owned())?;
                let folder = project["path"].as_str().map(PathBuf::from).filter(|path| path.is_dir()).ok_or_else(|| "That project has no folder on this computer.".to_owned())?;
                project_id = Some(wanted.to_owned());
                named_folder = Some(folder);
            } else if let Some(path) = folder_arg(args, "projectPath") {
                allowed_folder(st, tier, &agent, &path)?;
                let wanted = crate::worktree::normalize(Path::new(&path));
                project_id = st.db.project_list().unwrap_or_default().iter()
                    .find(|row| row["path"].as_str().is_some_and(|known| crate::worktree::normalize(Path::new(known)) == wanted))
                    .and_then(|row| row["id"].as_str().map(str::to_owned));
                named_folder = Some(PathBuf::from(path));
            }
            let existing = if new_conversation || want_worktree { None } else { latest_conversation(st, bot, project_id.as_deref().filter(|_| named_folder.is_some())) };
            match existing {
                Some(id) => id,
                None => {
                    let mut folder = match named_folder {
                        Some(folder) => folder,
                        None => {
                            let (folder, default_project) = crate::team::default_conversation_project(st, &agent);
                            project_id = default_project;
                            folder
                        }
                    };
                    let mut link = Value::Null;
                    if want_worktree {
                        if !folder.is_dir() { return Err("projectPath must be an existing folder.".to_owned()); }
                        let topic = text.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
                        let source = folder.clone();
                        let made = tokio::task::spawn_blocking(move || {
                            let repo = crate::worktree::repo_root(&source).ok_or_else(|| "That project is not a git repository, so it cannot work in a worktree.".to_owned())?;
                            crate::worktree::create(&repo, &topic)
                        }).await.map_err(|_| "The worktree could not be made.".to_owned())??;
                        folder = made.path.clone();
                        link = json!({"kind": "main", "worktree": made.to_json()});
                        worktree = Some(made.to_json());
                    }
                    let mut params = json!({"agentId": bot, "projectPath": crate::worktree::native_string(&folder), "lazy": true, "link": link});
                    if let Some(project_id) = &project_id { params["projectId"] = json!(project_id); }
                    // B2: the conversation says it was started through the MCP.
                    let origin = origin(Some(client_name));
                    let opened = crate::new_session_from_mcp(st, params, origin).await;
                    match opened {
                        Ok(session) => { created = Some(session.clone()); session["id"].as_str().unwrap_or("").to_owned() }
                        Err(error) => {
                            if let Some(made) = &worktree {
                                let (repo, path, branch) = (PathBuf::from(made["repo"].as_str().unwrap_or("")), PathBuf::from(made["path"].as_str().unwrap_or("")), made["branch"].as_str().unwrap_or("").to_owned());
                                let _ = tokio::task::spawn_blocking(move || crate::worktree::discard(&repo, &path, &branch)).await;
                            }
                            return Err(fail(error));
                        }
                    }
                }
            }
        }
        (None, None) => return Err("Give a botId or a sessionId.".to_owned()),
    };
    let mut result = deliver(st, &session_id, &text, client_name).await?;
    if created.is_some() { result["newConversation"] = json!(true); }
    if let Some(worktree) = worktree { result["worktree"] = json!({"path": worktree["path"], "branch": worktree["branch"]}); }
    Ok(result)
}

/// How many turns run of how many the owner allows.
async fn concurrency(st: &AppState) -> Value {
    let running = st.active_turns.lock().await.len();
    json!({"running": running, "limit": crate::global_concurrency_limit(st).max(0)})
}

/// A queued send's exact answer: which conversation, where in its own queue it
/// sits, how many messages are ahead, and how many turns run of the limit.
async fn queued_outcome(st: &AppState, session_id: String, item: &Value, outcome: &str) -> Value {
    let behind = item["position"].as_i64().unwrap_or(0);
    let mut answer = json!({
        "sessionId": session_id,
        "turnStarted": false,
        "queued": true,
        "outcome": outcome,
        "queuePosition": behind + 1,
        "queuedBehind": behind,
        "concurrency": concurrency(st).await,
    });
    if let Ok(Some(state)) = st.db.session_state(&session_id) { answer["state"] = json!(state); }
    answer
}

/// Queues a message after the running turn, marked as sent by the MCP.
async fn queue_message(st: &AppState, session_id: &str, text: &str, client: &str) -> ToolResult {
    let added = crate::queue::add_marked(st, json!({"sessionId": session_id, "text": text}), Some(client)).await.map_err(fail)?;
    Ok(queued_outcome(st, session_id.to_owned(), &added["item"], "queued").await)
}

/// Starts a turn with the message, or queues it after the running one, and says
/// exactly which happened. A failed turn's codes are carried back too: the send
/// itself returns before a start-up timeout can happen, so the previous turn's
/// failure class and timed-out step are the only way `send_message` can name
/// it (12 December 2026).
async fn deliver(st: &AppState, session_id: &str, text: &str, client: &str) -> ToolResult {
    // Read before this send starts its own turn: the newest turn is still the
    // failed one, and the caller is asking why it failed.
    let previous = st.db.latest_turn_failure(session_id).ok().flatten();
    let mut result = deliver_now(st, session_id, text, client).await?;
    if let Some(failure) = previous { result["lastFailure"] = failure; }
    Ok(result)
}

async fn deliver_now(st: &AppState, session_id: &str, text: &str, client: &str) -> ToolResult {
    if crate::team::session_busy(st, session_id).await { return queue_message(st, session_id, text, client).await; }
    // A message from the owner's tool supersedes an automatic retry, as a typed one does.
    crate::retry::cancel_pending(st, session_id, crate::retry::DeclineReason::Superseded, false).await;
    match crate::session_prompt_for_mcp(st, json!({"sessionId": session_id, "text": text, "meta": {"kind": "mcp", "client": client}})).await {
        Ok(accepted) => Ok(json!({
            "sessionId": session_id,
            "turnStarted": true,
            "outcome": "started",
            "turnId": accepted["turnId"],
            "state": accepted["state"],
            "concurrency": concurrency(st).await,
        })),
        // At the global limit a send does not fail: it waits its place in this
        // conversation's queue, and the answer says so.
        Err(error) if error.1.code == "conflict" && {
            let c = concurrency(st).await;
            crate::team::session_busy(st, session_id).await || c["running"].as_u64().unwrap_or(0) >= c["limit"].as_u64().unwrap_or(0)
        } => queue_message(st, session_id, text, client).await,
        Err(error) => Err(fail(error)),
    }
}

async fn steer(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    let text = valid_text(args)?;
    let client = st.external.client();
    let outcome = crate::session_steer_marked(st, json!({"sessionId": id, "text": text}), Some(client.as_deref().unwrap_or("MCP"))).await.map_err(fail)?;
    let mut answer = outcome;
    if answer["queued"] == true {
        let behind = answer["item"]["position"].as_i64().unwrap_or(0);
        answer["outcome"] = json!("queued");
        answer["queuePosition"] = json!(behind + 1);
        answer["queuedBehind"] = json!(behind);
        let state = st.db.session_state(&id).ok().flatten();
        if let Some(state) = state { answer["state"] = json!(state); }
    } else {
        answer["outcome"] = json!("steered");
    }
    answer["concurrency"] = concurrency(st).await;
    Ok(answer)
}

async fn stop_turn(st: &AppState, args: &Value) -> ToolResult {
    let (id, _) = require_session(st, args)?;
    crate::cancel_session_turn(st, &id).await.map_err(fail)
}

// ---------------------------------------------------------------------------
// Operator tools

/// An approval mode the MCP may set: `bypass` (Full access) only while the owner's switch is on.
fn check_mode(st: &AppState, tool: &str, mode: &str) -> Result<(), String> {
    match mode {
        "ask" | "auto" | "accept_edits" => Ok(()),
        "bypass" if full_access_allowed(st) => Ok(()),
        "bypass" => Err(crate::refusals::refuse(
            crate::refusals::Refusal::new(tool, "full_access_refused", "external.rs (Full access)", "Ask the owner for Full access in Retinue › Settings › Connections if you need it."),
            "Full access needs the owner's switch in Retinue › Settings › Connections.",
        )),
        _ => Err("approvalMode must be ask, auto or accept_edits.".to_owned()),
    }
}

/// The project at a folder: the registered one, or a new one named after the folder.
async fn project_for_folder(st: &AppState, project: &str) -> Result<String, String> {
    let wanted = crate::worktree::normalize(Path::new(project));
    let known = st.db.project_list().unwrap_or_default().into_iter().find(|row| row["path"].as_str().is_some_and(|path| crate::worktree::normalize(Path::new(path)) == wanted));
    Ok(match known {
        Some(row) => row["id"].as_str().unwrap_or("").to_owned(),
        None => {
            let label = Path::new(project).file_name().and_then(|folder| folder.to_str()).filter(|folder| !folder.is_empty()).unwrap_or("Project").to_owned();
            let made = crate::team::team_rpc(st, "project.create", &json!({"name": label, "path": project})).await.map_err(fail)?;
            made["project"]["id"].as_str().unwrap_or("").to_owned()
        }
    })
}

async fn create_bot(st: &AppState, args: &Value) -> ToolResult {
    let name = text_arg(args, "name").ok_or("name is required.")?;
    let runtime_id = text_arg(args, "runtimeId").ok_or("runtimeId is required.")?;
    let model = text_arg(args, "model").ok_or("model is required.")?;
    let project = folder_arg(args, "projectPath").ok_or("projectPath is required.")?;
    let mode = text_arg(args, "approvalMode").unwrap_or("ask");
    check_mode(st, "create_bot", mode)?;
    if !Path::new(&project).is_dir() { return Err("projectPath must be an existing folder.".to_owned()); }
    let mut fields = json!({"name": name, "runtimeId": runtime_id, "model": model, "approvalMode": mode});
    if let Some(effort) = text_arg(args, "effort") { fields["thinking"] = json!(effort); }
    check_requested_options(st, runtime_id, None, Some(model), text_arg(args, "effort")).await?;
    if let Some(role) = text_arg(args, "role") { fields["role"] = json!(role); }
    if let Some(icons) = args.get("replyIcons") { fields["replyIcons"] = json!(icons.as_bool().ok_or("replyIcons must be true or false.")?); }
    let project_id = project_for_folder(st, &project).await?;
    let created = crate::agent_create_from_rpc(st, fields).await.map_err(fail)?;
    let agent_id = created["id"].as_str().unwrap_or("").to_owned();
    if !project_id.is_empty() {
        crate::team::team_rpc(st, "agent.team.update", &json!({"agentId": agent_id, "projectId": project_id})).await.map_err(fail)?;
    }
    let agent = st.db.agent_get(&agent_id).map_err(|error| fail(agent_error(error)))?;
    let runtimes = st.runtimes.read().await.clone();
    Ok(bot_view(st, &agent, &runtimes, &HashSet::new()))
}

/// An explicit model or effort from a client must be one the coding agent lists. The save path
/// normalises quietly for the window (a model change drops an effort the new model lacks), so
/// without this an MCP caller's "claude-nonexistent" or "ultra" was stored or silently cleared
/// and reported as a success (function test cases 31 and 32, 13 December 2026). With no
/// verified catalog the values pass, as the save path does.
async fn check_requested_options(st: &AppState, runtime_id: &str, current_model: Option<&str>, model: Option<&str>, effort: Option<&str>) -> Result<(), String> {
    if model.is_none() && effort.is_none() { return Ok(()); }
    let Some(runtime) = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == runtime_id).cloned() else { return Ok(()) };
    let wanted = model.or(current_model);
    let catalog = match tokio::time::timeout(Duration::from_secs(8), crate::catalog::get(st, &runtime, None, None, crate::catalog::Mode::CachedOnly)).await {
        Ok(Ok(Some(served))) => served.value,
        _ => return Ok(()),
    };
    if catalog["validated"] != true || catalog["fallback"] == true { return Ok(()); }
    let Some(models) = catalog["models"].as_array() else { return Ok(()) };
    if let Some(id) = model {
        if !models.iter().any(|item| item["id"] == id) { return Err(format!("{id} is not a model this coding agent lists. Use list_runtimes for its models.")); }
    }
    let (Some(effort), Some(id)) = (effort, wanted) else { return Ok(()) };
    let Some(selected) = models.iter().find(|item| item["id"] == id) else { return Ok(()) };
    let levels: Vec<&str> = selected["supportedThinking"].as_array().map(|items| items.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if levels.contains(&effort) || (levels.is_empty() && effort == "default") { return Ok(()); }
    Err(if levels.is_empty() { format!("{id} has no effort levels; leave effort out.") } else { format!("{id} takes effort {}; {effort} is not one of them.", levels.join(", ")) })
}

/// The settings `update_bot` may change (`botId` names the bot). It is the whole
/// employee editor: profile, look, model and effort, permissions, reply style,
/// notifications, the working folder, the computer switch, the team placement,
/// the signed-in account and secret references (names only). `thinking` and
/// `defaultProject` are the editor's own spellings of `effort` and `projectPath`.
const UPDATE_KEYS: [&str; 24] = [
    "botId", "name", "role", "description", "instructions", "color", "look", "runtimeId", "model", "effort", "thinking",
    "serviceTier", "approvalMode", "projectPath", "defaultProject", "projectId", "leader", "tags", "hidden", "notificationLevel",
    "replyIcons", "computerWorkplace", "accountId", "envRefs",
];

/// A text setting that is absent, or a string of at most `max` characters.
fn text_field<'a>(args: &'a Value, key: &str, max: usize, allow_empty: bool) -> Result<Option<&'a str>, String> {
    let Some(value) = args.get(key) else { return Ok(None) };
    let text = value.as_str().map(str::trim).ok_or_else(|| format!("{key} must be text."))?;
    if text.is_empty() && !allow_empty { return Err(format!("{key} can't be empty.")); }
    if text.chars().count() > max { return Err(format!("{key} can be {max} characters at most.")); }
    Ok(Some(text))
}

/// A text setting that may also be null (which clears it).
fn text_or_null(args: &Value, key: &str) -> Result<Option<Value>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(Value::Null)),
        Some(_) => Ok(text_field(args, key, 200, false)?.map(|text| json!(text))),
    }
}

async fn update_bot(st: &AppState, args: &Value) -> ToolResult {
    let unknown: Vec<&str> = args.as_object().map(|object| object.keys().map(String::as_str).filter(|key| !UPDATE_KEYS.contains(key)).collect()).unwrap_or_default();
    if !unknown.is_empty() { return Err(format!("update_bot can't change {}; that stays with the owner in Retinue.", unknown.join(", "))); }
    let id = text_arg(args, "botId").ok_or("botId is required.")?;
    let agent = st.db.agent_get(id).map_err(|_| "That bot was not found.".to_owned())?;
    if args.as_object().is_none_or(|object| object.len() < 2) { return Err("Pass at least one setting to change.".to_owned()); }
    if crate::bot_is_locked(&agent) { return Err(fail(crate::locked_bot_error())); }
    // Validate every field before anything is written.
    let mut fields = json!({"agentId": id});
    let mut team = json!({"agentId": id});
    if let Some(name) = text_field(args, "name", 60, false)? { fields["name"] = json!(name); }
    if let Some(role) = text_field(args, "role", 40, true)? { team["role"] = json!(role); }
    if let Some(description) = args.get("description") { fields["description"] = json!(description.as_str().ok_or("description must be text.")?); }
    if let Some(instructions) = text_field(args, "instructions", 20_000, true)? { fields["instructions"] = json!(instructions); }
    for key in ["color", "runtimeId", "model"] {
        if let Some(text) = text_field(args, key, 200, false)? { fields[key] = json!(text); }
    }
    // `thinking` is the editor's spelling; `effort` the tool's. One of them.
    if args.get("effort").is_some() && args.get("thinking").is_some() { return Err("Pass effort or thinking, not both.".to_owned()); }
    let effort = match text_field(args, "effort", 200, false)? {
        Some(effort) => Some(effort),
        None => text_field(args, "thinking", 200, false)?,
    };
    if let Some(effort) = effort { fields["thinking"] = json!(effort); }
    for key in ["serviceTier", "notificationLevel"] {
        if let Some(value) = text_or_null(args, key)? { fields[key] = value; }
    }
    if let Some(account) = text_or_null(args, "accountId")? { fields["accountId"] = account; }
    if let Some(computer) = args.get("computerWorkplace") {
        fields["computerWorkplace"] = json!(computer.as_bool().ok_or("computerWorkplace must be true or false.")?);
    }
    // The look is the editor's picture and shape (`{photo, shape, seed, ...}`);
    // the daemon validates its fields and a stock portrait is unique.
    if let Some(look) = args.get("look") {
        if !look.is_object() && !look.is_null() { return Err("look must be an object (the employee's picture and shape).".to_owned()); }
        if look.to_string().len() > 200_000 { return Err("look is too large.".to_owned()); }
        fields["look"] = look.clone();
    }
    // Environment references are names only: `{ENV_NAME: "secret name"}`. The
    // daemon resolves each name and refuses one that does not exist.
    if let Some(refs) = args.get("envRefs") {
        if !refs.is_object() && !refs.is_null() { return Err("envRefs must be an object of environment names and secret names.".to_owned()); }
        if refs.as_object().is_some_and(|object| object.values().any(|value| value.as_str().is_none_or(str::is_empty))) {
            return Err("Each envRefs value must be an existing secret's name.".to_owned());
        }
        fields["envRefs"] = refs.clone();
    }
    if let Some(leader) = args.get("leader") { team["leader"] = json!(leader.as_bool().ok_or("leader must be true or false.")?); }
    if let Some(mode) = text_field(args, "approvalMode", 20, false)? { check_mode(st, "update_bot", mode)?; fields["approvalMode"] = json!(mode); }
    if let Some(tags) = args.get("tags") {
        let items = tags.as_array().filter(|items| items.len() <= 8).ok_or("tags must be a list of up to 8 words.")?;
        if !items.iter().all(|tag| tag.as_str().map(str::trim).is_some_and(|tag| !tag.is_empty() && tag.chars().count() <= 24)) { return Err("Each tag must be 1 to 24 characters.".to_owned()); }
        team["tags"] = tags.clone();
    }
    if let Some(hidden) = args.get("hidden") { team["hidden"] = json!(hidden.as_bool().ok_or("hidden must be true or false.")?); }
    if let Some(icons) = args.get("replyIcons") { fields["replyIcons"] = json!(icons.as_bool().ok_or("replyIcons must be true or false.")?); }
    // The working folder, in the editor's spelling: a column on the bot, and the
    // window saves whatever folder text the owner typed.
    if args.get("projectPath").is_some() && args.get("defaultProject").is_some() { return Err("Pass projectPath or defaultProject, not both.".to_owned()); }
    if let Some(project) = args.get("defaultProject") {
        if project.is_null() {
            fields["defaultProject"] = Value::Null;
        } else {
            text_field(args, "defaultProject", 1000, false)?;
            fields["defaultProject"] = project.clone();
        }
    }
    // `projectPath` is the tool's older spelling: an existing folder that also
    // places the bot in the project at that folder. `projectId` places it directly.
    if args.get("projectPath").is_some() && args.get("projectId").is_some() { return Err("Pass projectPath or projectId, not both.".to_owned()); }
    let folder = match args.get("projectPath") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(_) => {
            text_field(args, "projectPath", 1000, false)?;
            let folder = folder_arg(args, "projectPath").unwrap_or_default();
            if !Path::new(&folder).is_dir() { return Err("projectPath must be an existing folder.".to_owned()); }
            Some(Some(folder))
        }
    };
    if agent["systemRole"] == "manager" && (matches!(folder, Some(Some(_))) || args.get("projectId").is_some_and(|project| !project.is_null())) {
        return Err("The CEO works across every project".to_owned());
    }
    // The team project by id (the editor's control); the daemon checks it exists.
    if let Some(project) = args.get("projectId") {
        match project {
            Value::Null => team["projectId"] = Value::Null,
            Value::String(id) if !id.trim().is_empty() => team["projectId"] = json!(id.trim()),
            _ => return Err("projectId must be a project id or null.".to_owned()),
        }
    }
    // A model kept across a runtime change is not this runtime's to judge, so only the same runtime lends its model.
    let runtime_id = fields["runtimeId"].as_str().or(agent["runtimeId"].as_str()).unwrap_or("").to_owned();
    let same_runtime = agent["runtimeId"].as_str() == Some(runtime_id.as_str());
    check_requested_options(st, &runtime_id, agent["model"].as_str().filter(|_| same_runtime), fields["model"].as_str(), fields["thinking"].as_str()).await?;
    // The coding-agent settings first (model and effort checks, the lock check and the change event apply); if that fails, nothing else is written.
    if fields.as_object().is_some_and(|object| object.len() > 1) {
        crate::dispatch(st, "agent.update", fields).await.map_err(fail)?;
    }
    match folder {
        Some(Some(folder)) => { team["projectId"] = json!(project_for_folder(st, &folder).await?); }
        Some(None) => { team["projectId"] = Value::Null; }
        None => {}
    }
    if team.as_object().is_some_and(|object| object.len() > 1) {
        crate::dispatch(st, "agent.team.update", team).await.map_err(fail)?;
    }
    let agent = st.db.agent_get(id).map_err(|error| fail(agent_error(error)))?;
    let runtimes = st.runtimes.read().await.clone();
    Ok(bot_view(st, &agent, &runtimes, &HashSet::new()))
}

/// `list_settings {query?}`: every setting the window writes through
/// `settings.set`, at the owner level, with its value, type, choices or range
/// and the Settings page it lives on. Guarded reach switches are not listed;
/// those are the window's. `query` matches the key, page and description.
fn list_settings(st: &AppState, args: &Value) -> ToolResult {
    let query = text_arg(args, "query").map(str::to_ascii_lowercase).filter(|query| !query.is_empty());
    let stored = st.db.settings().map_err(|error| fail(agent_error(error)))?;
    let mut rows = Vec::new();
    let mut matched = 0usize;
    let mut chars = 0usize;
    for spec in crate::setting_catalog::specs() {
        if crate::setting_catalog::guard(spec.key).is_some() { continue; }
        if let Some(query) = query.as_deref() {
            let haystack = format!("{} {} {}", spec.key, spec.page, spec.description).to_ascii_lowercase();
            if !haystack.contains(query) { continue; }
        }
        matched += 1;
        let mut row = json!({
            "key": spec.key,
            "page": spec.page,
            "description": spec.description,
            "value": shown_setting_value(stored.get(spec.key)),
            "type": spec.kind.label(),
        });
        spec.kind.describe(&mut row);
        let cost = row.to_string().len();
        if rows.len() >= SETTINGS_LIST_MAX || chars + cost > SETTINGS_LIST_CHARS { continue; }
        chars += cost;
        rows.push(row);
    }
    let shown = rows.len();
    Ok(json!({
        "settings": rows,
        "matched": matched,
        "truncated": shown < matched,
        "guarded": ["mcp.*", "permissions.default_mode", "experimental.ownerComputer", "ownerComputer.*"],
        "hint": if shown < matched { format!("Showing {shown} of {matched} settings; narrow the query.") } else { String::new() },
    }))
}

/// A setting's value as `list_settings` may show it: null when unset, `[hidden]`
/// when it looks like a credential, and not shown at all when it is very long.
fn shown_setting_value(value: Option<&Value>) -> Value {
    let Some(value) = value else { return Value::Null };
    if crate::setting_catalog::looks_like_credential(value) { return json!("[hidden]"); }
    let text = value.to_string();
    let length = text.chars().count();
    if length > SETTING_VALUE_CHARS { return json!(format!("[not shown: {length} characters]")); }
    value.clone()
}

/// An agent's `settings.get` hides any value that looks like a credential; the
/// window's own read keeps the stored value.
fn hide_credential_settings(settings: &mut Value) {
    if let Some(object) = settings.as_object_mut() {
        for value in object.values_mut() {
            if crate::setting_catalog::looks_like_credential(value) { *value = json!("[hidden]"); }
        }
    }
}

/// Group tools go through the window's own handlers under the external MCP
/// origin. `send_to_group` is called as the owner: the caller is the outside
/// client, not an in-app bot, so the stored author is `owner`.
async fn group_rpc(st: &AppState, method: &str, args: &Value) -> ToolResult {
    let params = if args.is_object() { args.clone() } else { json!({}) };
    crate::router::dispatch_as(crate::router::DispatchOrigin::ExternalMcp, st, method, params).await.map_err(fail)
}

/// Waits until every member woken by one group message has replied, passed or
/// stopped (or every member is quiet when no message is named). It is woken by
/// `AppState::emit`; the 5-second step is only a safety net.
async fn wait_for_group(st: &AppState, args: &Value) -> ToolResult {
    let group_id = text_arg(args, "groupId").ok_or("groupId is required.")?;
    st.db.group_get(group_id).map_err(|_| "That group was not found.".to_owned())?;
    let message_id = text_arg(args, "messageId");
    if let Some(id) = message_id {
        if st.db.group_message_get(group_id, id).map_err(|error| error.to_string())?.is_none() {
            return Err("That message is not in this group.".to_owned());
        }
    }
    let secs = args.get("timeoutSecs").and_then(Value::as_u64).unwrap_or(120).clamp(1, MAX_WAIT_SECS);
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        let notified = st.external.changed_notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let mut check = crate::groups::settle_check(st, group_id, message_id).await.map_err(fail)?;
        if check["done"] == true {
            check["timedOut"] = json!(false);
            return Ok(check);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            check["done"] = json!(false);
            check["timedOut"] = json!(true);
            return Ok(check);
        }
        tokio::select! {
            _ = notified => {}
            _ = tokio::time::sleep(WAIT_STEP.min(left)) => {}
        }
    }
}

async fn answer_approval(st: &AppState, args: &Value) -> ToolResult {
    let id = text_arg(args, "approvalId").ok_or("approvalId is required.")?;
    let decision = text_arg(args, "decision").ok_or("decision is required.")?;
    if !matches!(decision, "allow" | "deny") { return Err("decision must be allow or deny.".to_owned()); }
    let card = st.db.permission_get(id).map_err(|_| "That approval was not found.".to_owned())?;
    if st.db.permission_status(id).ok().flatten().as_deref() != Some("pending") { return Err("That approval is no longer waiting.".to_owned()); }
    if !is_approval(&card) {
        if matches!(card["kind"].as_str(), Some("owner_computer") | Some("connector")) {
            return Err("That approval can only be answered in the desktop app.".to_owned());
        }
        return Err("That is a question for the owner, not an approval.".to_owned());
    }
    let choices: Vec<&str> = card["choices"].as_array().map(|choices| choices.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let wanted: &[&str] = if decision == "allow" { &["allow_once", "allow", "accept", "yes"] } else { &["deny", "reject", "decline", "no", "cancel"] };
    let choice = wanted.iter().find(|choice| choices.contains(choice)).ok_or("That approval has no matching choice.")?;
    crate::router::dispatch_as(
        crate::router::DispatchOrigin::ExternalMcp,
        st,
        "permission.reply",
        json!({"permissionId": id, "choice": choice}),
    )
    .await
    .map_err(fail)?;
    Ok(json!({"approvalId": id, "decision": decision}))
}

#[cfg(test)]
#[path = "external_tests.rs"]
mod tests;
