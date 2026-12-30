//! Opt-in telemetry: a local queue and one HTTPS batch (12 December 2026).
//!
//! The owner's amendment: off until they turn it on, only counts and codes, a
//! random reset-able install id, one endpoint on their own Supabase, and a
//! Settings view that shows exactly what would be sent and can clear it.
//!
//! Nothing here reads message text. `record_*` takes a tool or method name, an
//! outcome code, a duration, a provider family and an error class; the storage
//! table has no column for anything else. `event_name_allowed` is the fixed
//! allowlist (MCP tool names from the catalog, RPC methods the daemon really
//! dispatches, the Settings screen ids, and the one `turn.failed` event), and
//! `ERROR_CLASSES` is the fixed error-code list. An unknown name or class is
//! dropped, never stored.
//!
//! The real endpoint and the public anon key are the only egress. A release
//! build supplies the key with `RETINUE_TELEMETRY_ANON_KEY`; without it the
//! switch is disabled and says so, rather than sending with a wrong key.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde_json::{json, Value};
use std::time::Duration;
#[cfg(test)]
use std::sync::{Mutex as StdMutex, OnceLock};
use tokio::sync::Notify;

/// The switch. A JSON boolean; off unless the owner turns it on.
pub const SETTING: &str = "telemetry.enabled";
/// The one endpoint. It is a Supabase edge function on the owner's own VPS.
pub const ENDPOINT: &str = "https://dashboard.synthet.me/database/functions/v1/retinue-telemetry";
/// The public anon key, supplied by the release build. It must be the
/// project's `sb_publishable_…` key; the live receiver at
/// `dashboard.synthet.me` accepts that key. The function does its own checks;
/// this key is not a secret.
const ANON_KEY: &str = match option_env!("RETINUE_TELEMETRY_ANON_KEY") {
    Some(key) => key,
    None => "",
};
/// One batch, from the wire contract shared with the dashboard lane.
const BATCH_MAX_EVENTS: usize = 200;
const BATCH_MAX_BYTES: usize = 64 * 1024;
/// At most one send an hour, and the first retry waits this long.
const SEND_EVERY: ChronoDuration = ChronoDuration::hours(1);
const RETRY_CAP: ChronoDuration = ChronoDuration::hours(24);
/// The background loop wakes this often; a real send still obeys the hour.
const LOOP_EVERY: Duration = Duration::from_secs(60);
const SEND_TIMEOUT: Duration = Duration::from_secs(20);

/// In-memory sender state. The queue and install id are in storage.
#[derive(Default)]
pub struct Telemetry {
    wake: Notify,
    sending: tokio::sync::Mutex<()>,
}

#[cfg(test)]
static TEST_ENDPOINT: OnceLock<StdMutex<Option<String>>> = OnceLock::new();

#[cfg(test)]
fn test_endpoint_slot() -> &'static StdMutex<Option<String>> {
    TEST_ENDPOINT.get_or_init(|| StdMutex::new(None))
}

/// What one send attempt did. Tests assert on this; Settings shows the result
/// through the stored status, not this enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SendOutcome {
    Disabled,
    Unconfigured,
    TooSoon,
    Empty,
    Accepted(usize),
    Backoff,
    Rejected,
    Failed,
}

impl Telemetry {
    pub(crate) fn wake(&self) {
        self.wake.notify_waiters();
    }

    fn notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.wake.notified()
    }
}

#[cfg(test)]
pub(crate) fn set_test_endpoint(url: &str) {
    *test_endpoint_slot().lock().unwrap() = Some(url.to_owned());
}

#[cfg(test)]
pub(crate) fn clear_test_endpoint() {
    if let Ok(mut slot) = test_endpoint_slot().lock() {
        *slot = None;
    }
}

fn endpoint() -> String {
    #[cfg(test)]
    if let Some(url) = test_endpoint_slot().lock().ok().and_then(|slot| slot.clone()) {
        return url;
    }
    ENDPOINT.to_owned()
}

fn anon_key() -> String {
    #[cfg(test)]
    if let Ok(key) = std::env::var("RETINUE_TELEMETRY_TEST_KEY") {
        if !key.trim().is_empty() {
            return key;
        }
    }
    ANON_KEY.to_owned()
}

fn configured() -> bool {
    !anon_key().trim().is_empty()
}

pub(crate) fn enabled(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings[SETTING] == Value::Bool(true))
}

fn os_family() -> Option<&'static str> {
    match std::env::consts::OS {
        "windows" => Some("windows"),
        "macos" => Some("macos"),
        "linux" => Some("linux"),
        _ => None,
    }
}

/// The fixed error codes a row may carry. A daemon error code not here is
/// dropped rather than sent, so a new code must be added deliberately.
const ERROR_CLASSES: &[&str] = &[
    "auth",
    "cancelled",
    "config_unsupported",
    "conflict",
    "context",
    "delivery_unknown",
    "forbidden",
    "forbidden_remote",
    "forbidden_web",
    "internal",
    "invalid_argument",
    "not_found",
    "other",
    "permission_denied",
    "process_error",
    "provider_error",
    "provider_unavailable",
    "read_only",
    "timeout",
    "tool_error",
    "unauthenticated",
    "unsupported",
    "usage_limit",
];

/// The Settings screens a `screen.*` event may name. The list is fixed so a
/// client cannot put a file name or a sentence in an event.
const SCREENS: &[&str] = &[
    "about", "accounts", "agents", "appearance", "approvals", "backup", "channels", "chat",
    "companion", "computer", "connections", "connectors", "general", "health", "keyboard",
    "machines", "main", "manager", "memory", "providers", "remote", "secrets", "settings",
    "skills", "speech", "tasks", "telemetry", "terminal", "updates", "vault", "web",
];

/// RPC methods too frequent to be useful product events. Everything else the
/// daemon dispatches is its own allowlist, because only real methods reach here.
const QUIET_RPC: &[&str] = &[
    "app.snapshot",
    "attention.focus",
    "daemon.health",
    "events.replay",
    "ext.hello",
    "ext.tools.call",
    "ext.tools.list",
    "mcp.hello",
    "mcp.tools.call",
    "mcp.tools.list",
    "runtime.list",
    "session.get",
    "settings.get",
];

fn mcp_tool_allowed(tool: &str) -> bool {
    crate::external::mcp_tool_names().iter().any(|name| name == tool)
        || crate::team::team_tool_names().iter().any(|name| name == tool)
}

fn rpc_allowed(method: &str) -> bool {
    // The wire name is lower-case (`^[a-z][a-z0-9_.]{1,63}$`), so an RPC such as
    // `account.signIn.start` is recorded as `account.signin.start`. The name is
    // still the daemon's own method, never a caller's arbitrary string.
    let method = method.to_ascii_lowercase();
    !method.starts_with("telemetry.")
        && !QUIET_RPC.contains(&method.as_str())
        && method.len() <= 58
        && method.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.'))
}

fn screen_allowed(screen: &str) -> bool {
    SCREENS.contains(&screen)
}

#[cfg(test)]
fn event_name_allowed(name: &str) -> bool {
    // 14 December 2026: one content-free event for a failed turn, and nothing
    // else outside the three families below.
    if name == "turn.failed" {
        return true;
    }
    if let Some(tool) = name.strip_prefix("mcp.") {
        return !tool.is_empty() && mcp_tool_allowed(tool);
    }
    if let Some(method) = name.strip_prefix("rpc.") {
        return !method.is_empty() && rpc_allowed(method);
    }
    if let Some(screen) = name.strip_prefix("screen.") {
        return screen_allowed(screen);
    }
    false
}

fn provider_allowed(provider: &str) -> bool {
    matches!(provider, "claude" | "codex" | "opencode" | "antigravity" | "grok")
}

fn error_class_allowed(error_class: &str) -> bool {
    ERROR_CLASSES.contains(&error_class)
}

/// Queues one event. Every field is a code, an outcome or a number; unknown
/// names, providers and error classes are dropped. The caller may pass a wider
/// object (a test does) and nothing outside these fields is kept.
#[cfg(test)]
pub(crate) fn record_raw(st: &AppState, event: &Value) {
    if !enabled(st) {
        return;
    }
    let Some(name) = event["name"].as_str().filter(|name| event_name_allowed(name)) else { return };
    let outcome = match event["outcome"].as_str() {
        Some(outcome @ ("ok" | "error" | "refused" | "timeout")) => outcome,
        _ => return,
    };
    let provider = event["provider"].as_str().filter(|provider| provider_allowed(provider));
    let error_class = event["errorClass"].as_str().filter(|class| error_class_allowed(class));
    let duration = event["durationMs"].as_i64().unwrap_or(0).clamp(0, 86_400_000);
    let _ = st.db.telemetry_enqueue(name, outcome, duration, provider, error_class);
}

fn session_provider(st: &AppState, session_id: Option<&str>) -> Option<String> {
    let id = session_id?;
    st.db.session_brief(id).ok().and_then(|row| row["provider"].as_str().map(str::to_owned)).filter(|provider| provider_allowed(provider))
}

/// One MCP tool call. `tool` is a catalog name; anything else is dropped.
pub(crate) fn record_mcp(st: &AppState, tool: &str, ok: bool, error_class: Option<&str>, duration: std::time::Duration, session_id: Option<&str>) {
    if !enabled(st) || !mcp_tool_allowed(tool) {
        return;
    }
    let outcome = if ok { "ok" } else if error_class == Some("forbidden") { "refused" } else { "error" };
    let provider = session_provider(st, session_id);
    let _ = st.db.telemetry_enqueue(&format!("mcp.{tool}"), outcome, duration.as_millis() as i64, provider.as_deref(), error_class.filter(|class| error_class_allowed(class)));
}

/// One daemon RPC. `result` is the dispatch result; only its code is read.
pub(crate) fn record_rpc(st: &AppState, method: &str, result: &Result<Value, DispatchError>, duration: std::time::Duration, session_id: Option<&str>) {
    // The name check is free; it keeps the frequent quiet reads (`session.get`,
    // `app.snapshot`) from reading the settings table on every call.
    if !rpc_allowed(method) || !enabled(st) {
        return;
    }
    // The dispatcher's catch-all is not a product event, and its method name is
    // whatever the caller sent.
    if result.as_ref().err().is_some_and(|error| error.1.message == "method is not supported") {
        return;
    }
    let (outcome, class) = match result {
        Ok(_) => ("ok", None),
        Err(error) => {
            let code = error.1.code.as_str();
            if code.starts_with("forbidden") || code == "read_only" {
                ("refused", Some(code))
            } else if code == "timeout" {
                ("timeout", Some(code))
            } else {
                ("error", Some(code))
            }
        }
    };
    let provider = session_provider(st, session_id);
    let _ = st.db.telemetry_enqueue(&format!("rpc.{}", method.to_ascii_lowercase()), outcome, duration.as_millis() as i64, provider.as_deref(), class.filter(|class| error_class_allowed(class)));
}

/// One Settings screen a window showed. The UI names a page; the fixed list is
/// enforced here, so a modified client cannot send an arbitrary string.
pub(crate) fn record_screen(st: &AppState, screen: &str) {
    if !enabled(st) || !screen_allowed(screen) {
        return;
    }
    let _ = st.db.telemetry_enqueue(&format!("screen.{screen}"), "ok", 0, None, None);
}

/// 14 December 2026, self-healing row 9: one failed turn, content-free. The
/// event is `turn.failed` with `error`, the conversation's provider, the turn's
/// failure class (only when it is one of the fixed codes) and how long the turn
/// ran. Nothing else: no detail, no step, no ids. Returns whether the event was
/// queued, so the turn row can record it (`telemetryReported`) and the window
/// shows "Issue reported" only when something really is waiting to send.
pub(crate) fn record_turn_failure(st: &AppState, session_id: &str, turn_id: &str, failure_class: &str) -> bool {
    if !enabled(st) || !configured() {
        return false;
    }
    // A single failure-finalisation path can pass the same turn twice (a late
    // terminal event after the channel ended); the marker is the guard.
    if st.db.turn_data(turn_id).ok().is_some_and(|data| data["telemetryReported"] == true) {
        return false;
    }
    let provider = session_provider(st, Some(session_id));
    let error_class = error_class_allowed(failure_class).then_some(failure_class);
    let duration = st.db.turn_started_at(turn_id).ok().flatten()
        .and_then(|at| DateTime::parse_from_rfc3339(&at).ok())
        .map(|at| (Utc::now() - at.with_timezone(&Utc)).num_milliseconds().clamp(0, 86_400_000))
        .unwrap_or(0);
    if st.db.telemetry_enqueue("turn.failed", "error", duration, provider.as_deref(), error_class).is_err() {
        return false;
    }
    let _ = st.db.merge_turn_data(turn_id, &json!({"telemetryReported": true}));
    true
}

struct Batch {
    ids: Vec<i64>,
    events: Vec<Value>,
    install_id: String,
    bytes: usize,
}

fn build_batch(st: &AppState) -> Result<Option<Batch>, DispatchError> {
    let rows = st.db.telemetry_queue(BATCH_MAX_EVENTS as i64).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    if rows.is_empty() {
        return Ok(None);
    }
    let Some(os) = os_family() else {
        return Err(derr("unsupported", "This operating system is not one telemetry names.", StatusCode::BAD_REQUEST));
    };
    let install_id = st.db.telemetry_install_id().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut events: Vec<Value> = rows.iter().map(|row| json!({
        "name": row["name"],
        "outcome": row["outcome"],
        "durationMs": row["durationMs"],
        "provider": row["provider"],
        "errorClass": row["errorClass"],
        "at": row["at"],
    })).collect();
    let mut ids: Vec<i64> = rows.iter().filter_map(|row| row["id"].as_i64()).collect();
    // The size cap is per batch, so the oldest events win and the rest wait.
    loop {
        let body = json!({"schema": 1, "installId": install_id.clone(), "appVersion": env!("CARGO_PKG_VERSION"), "os": os, "events": events});
        let bytes = serde_json::to_vec(&body).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?.len();
        if bytes <= BATCH_MAX_BYTES || events.len() <= 1 {
            return Ok(Some(Batch { ids, events, install_id, bytes }));
        }
        events.pop();
        ids.pop();
    }
}

fn parse_at(value: Option<String>) -> Option<DateTime<Utc>> {
    value.and_then(|text| DateTime::parse_from_rfc3339(&text).ok()).map(|at| at.with_timezone(&Utc))
}

fn state(st: &AppState) -> Value {
    let last_attempt = st.db.telemetry_meta(retinue_storage::telemetry::META_LAST_ATTEMPT).ok().flatten();
    let backoff = st.db.telemetry_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL).ok().flatten();
    let last_error = st.db.telemetry_meta(retinue_storage::telemetry::META_LAST_ERROR).ok().flatten();
    let install_id = st.db.telemetry_install_id().ok();
    let queued = st.db.telemetry_count().unwrap_or(0);
    let oldest = st.db.telemetry_oldest_at().ok().flatten();
    json!({
        "enabled": enabled(st),
        "configured": configured(),
        "endpoint": endpoint(),
        "installId": install_id,
        "queued": queued,
        "oldestAt": oldest,
        "lastAttemptAt": last_attempt,
        "backoffUntil": backoff,
        "lastError": last_error,
        "batch": {"maxEvents": BATCH_MAX_EVENTS, "maxBytes": BATCH_MAX_BYTES},
        "queueLimit": retinue_storage::telemetry::TELEMETRY_QUEUE_LIMIT,
    })
}

fn next_allowed(st: &AppState, now: DateTime<Utc>) -> DateTime<Utc> {
    let last = parse_at(st.db.telemetry_meta(retinue_storage::telemetry::META_LAST_ATTEMPT).ok().flatten()).map(|at| at + SEND_EVERY);
    let backoff = parse_at(st.db.telemetry_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL).ok().flatten());
    last.into_iter().chain(backoff).max().unwrap_or(now)
}

fn set_backoff(st: &AppState, now: DateTime<Utc>, error: &str) -> ChronoDuration {
    let failures = st.db.telemetry_meta(retinue_storage::telemetry::META_FAILURES).ok().flatten().and_then(|value| value.parse::<u32>().ok()).unwrap_or(0) + 1;
    let delay = ChronoDuration::hours(1i64 << failures.saturating_sub(1).min(5)).min(RETRY_CAP);
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_FAILURES, Some(&failures.to_string()));
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL, Some(&(now + delay).to_rfc3339()));
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ERROR, Some(error));
    delay
}

fn clear_backoff(st: &AppState) {
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_FAILURES, None);
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL, None);
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ERROR, None);
}

/// A backup restore turns the experimental switch off and clears its local
/// queue and backoff. `backup::import` calls this only when the document names
/// the key, so a restored backup can never bring telemetry on.
pub(crate) fn disable_for_restore(st: &AppState) {
    let _ = st.db.set_setting(SETTING, &json!(false));
    let _ = st.db.telemetry_clear();
    clear_backoff(st);
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ATTEMPT, None);
}

/// One send, at `now`. Tests call this with a local mock endpoint and a fixed
/// clock; production calls it from the background loop. It never logs a body.
pub(crate) async fn send_once_at(st: &AppState, now: DateTime<Utc>) -> SendOutcome {
    if !enabled(st) {
        return SendOutcome::Disabled;
    }
    if !configured() {
        let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ERROR, Some("this build has no telemetry key"));
        return SendOutcome::Unconfigured;
    }
    // One send at a time; a second caller waits for the next hour rather than
    // building a second request.
    let Ok(_guard) = st.telemetry.sending.try_lock() else { return SendOutcome::TooSoon };
    if now < next_allowed(st, now) {
        return SendOutcome::TooSoon;
    }
    let Some(batch) = (match build_batch(st) {
        Ok(batch) => batch,
        Err(_) => return SendOutcome::Failed,
    }) else {
        return SendOutcome::Empty;
    };
    let body = json!({"schema": 1, "installId": batch.install_id, "appVersion": env!("CARGO_PKG_VERSION"), "os": os_family().unwrap_or("linux"), "events": batch.events});
    let bytes = match serde_json::to_vec(&body) {
        Ok(bytes) => bytes,
        Err(_) => return SendOutcome::Failed,
    };
    let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ATTEMPT, Some(&now.to_rfc3339()));
    let key = anon_key();
    let client = match reqwest::Client::builder().timeout(SEND_TIMEOUT).redirect(reqwest::redirect::Policy::none()).no_proxy().build() {
        Ok(client) => client,
        Err(_) => return SendOutcome::Failed,
    };
    let response = client
        .post(endpoint())
        .header("apikey", &key)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {key}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(bytes)
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => {
            let _ = st.db.telemetry_delete(&batch.ids);
            clear_backoff(st);
            SendOutcome::Accepted(batch.ids.len())
        }
        Ok(response) => {
            let status = response.status().as_u16();
            if status == 429 || (500..=599).contains(&status) {
                set_backoff(st, now, &format!("HTTP {status}"));
                SendOutcome::Backoff
            } else {
                set_backoff(st, now, &format!("HTTP {status}"));
                SendOutcome::Rejected
            }
        }
        Err(_) => {
            set_backoff(st, now, "network error");
            SendOutcome::Failed
        }
    }
}

pub(crate) async fn send_once(st: &AppState) -> SendOutcome {
    send_once_at(st, Utc::now()).await
}

/// The background loop. It wakes at most once a minute, and a send still waits
/// for the hour and any backoff stored in the database.
pub(crate) fn start(st: &AppState) {
    let state = st.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(LOOP_EVERY);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = state.stopping.notified() => break,
                _ = ticker.tick() => {}
                _ = state.telemetry.notified() => {}
            }
            // A build with no key is never woken into a failing request; the
            // Settings page already says it cannot send.
            if enabled(&state) && configured() {
                let _ = send_once(&state).await;
            }
        }
    });
}

fn set_enabled(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let enabled = p["enabled"].as_bool().ok_or_else(|| derr("invalid_argument", "enabled must be true or false", StatusCode::BAD_REQUEST))?;
    if enabled && p["confirm"] != true {
        return Err(derr("invalid_argument", "Confirm turning telemetry on first.", StatusCode::BAD_REQUEST));
    }
    if enabled && !configured() {
        return Err(derr("conflict", "This build has no telemetry key, so it cannot send. Install a build made with the key first.", StatusCode::CONFLICT));
    }
    st.db.set_setting(SETTING, &json!(enabled)).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    if !enabled {
        let _ = st.db.telemetry_clear();
        clear_backoff(st);
        let _ = st.db.telemetry_set_meta(retinue_storage::telemetry::META_LAST_ATTEMPT, None);
    }
    st.telemetry.wake();
    Ok(state(st))
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "telemetry.status" => Ok(state(st)),
        "telemetry.events" => {
            if !enabled(st) {
                return Ok(json!({"events": [], "count": 0, "bytes": 0, "total": 0, "maxEvents": BATCH_MAX_EVENTS, "maxBytes": BATCH_MAX_BYTES}));
            }
            let batch = build_batch(st)?.unwrap_or(Batch { ids: Vec::new(), events: Vec::new(), install_id: String::new(), bytes: 0 });
            let total = st.db.telemetry_count().unwrap_or(0);
            Ok(json!({"events": batch.events, "count": batch.events.len(), "bytes": batch.bytes, "total": total, "maxEvents": BATCH_MAX_EVENTS, "maxBytes": BATCH_MAX_BYTES}))
        }
        "telemetry.setEnabled" => set_enabled(st, p),
        "telemetry.clear" => {
            st.db.telemetry_clear().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"cleared": true}))
        }
        "telemetry.resetInstallId" => {
            let id = st.db.telemetry_reset_install_id().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"installId": id}))
        }
        "telemetry.screen" => {
            let screen = p["screen"].as_str().map(str::trim).filter(|screen| screen_allowed(screen)).ok_or_else(|| derr("invalid_argument", "screen is not one Retinue knows", StatusCode::BAD_REQUEST))?;
            record_screen(st, screen);
            Ok(json!({"recorded": enabled(st)}))
        }
        _ => Err(derr("not_found", "unknown telemetry method", StatusCode::NOT_FOUND)),
    }
}

/// The wire payload shape, for the contract test. It is not used to send.
#[cfg(test)]
pub(crate) fn test_payload(st: &AppState) -> Option<Value> {
    let batch = build_batch(st).ok().flatten()?;
    Some(json!({"schema": 1, "installId": st.db.telemetry_install_id().ok()?, "appVersion": env!("CARGO_PKG_VERSION"), "os": os_family()?, "events": batch.events}))
}

#[cfg(test)]
#[path = "telemetry_tests.rs"]
mod tests;
