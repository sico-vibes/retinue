//! Phase 4: machine identity, links and reading the other machine.
//!
//! A machine link is this daemon acting as a paired device of another
//! machine's Remote gateway ([`crate::machine_client`]). The window never talks
//! to the other machine, there is no new listener and no relay. Everything the
//! owner sees of the other machine is read through the gateway, so its
//! redaction and tier rules apply, and none of it is stored here: the bots and
//! conversations of the other machine live in memory only.
//!
//! The device token is never in the database. It sits in a user-only file in
//! the data folder (`machine_client::token_path`) and is read for one request.

use crate::machine_client::{self as client, ClientError, Trust};
use crate::remote::pairing::{DEVICE_COOKIE, PAIR_COOKIE};
use crate::remote::policy;
use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use reqwest::Method;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use zeroize::Zeroizing;

/// The handoff format this build speaks. `machine.info` reports it.
pub const HANDOFF_VERSION: u64 = 1;
/// `machine.name` is this long.
const NAME_MAX: usize = 60;
/// Most pairing jobs kept in memory.
const MAX_JOBS: usize = 20;
/// How many times in a row a poll may fail before the pairing is given up.
const MAX_POLL_FAILURES: u32 = 8;

pub const SETTING_ID: &str = "machine.id";
pub const SETTING_NAME: &str = "machine.name";

/// The clocks. Tests shorten them; production uses the defaults.
#[derive(Clone, Copy)]
pub struct Timing {
    /// How often the loop reads each machine.
    pub interval: Duration,
    /// Limit for one machine's whole read, and for each of its calls.
    pub call_timeout: Duration,
    /// How often a pairing asks whether the other owner has approved.
    pub poll_every: Duration,
    /// How long a pairing waits for that approval.
    pub pair_window: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(20),
            call_timeout: Duration::from_secs(10),
            poll_every: Duration::from_secs(2),
            pair_window: Duration::from_secs(5 * 60),
        }
    }
}

/// What the last read of one machine showed. Memory only.
#[derive(Clone, Default, PartialEq)]
struct Snapshot {
    version: Option<String>,
    /// The far machine's OS family, from its `machine.info`.
    kind: Option<String>,
    bots: Vec<Value>,
    /// The far machine's conversations, as `machine.sessions` lists them.
    sessions: Vec<Value>,
    detail: Option<String>,
}

#[derive(Clone)]
struct Job {
    id: String,
    url: String,
    state: &'static str,
    detail: Option<String>,
    machine: Value,
}

impl Job {
    fn to_value(&self) -> Value {
        json!({"id": self.id, "url": self.url, "state": self.state, "detail": self.detail, "machine": self.machine})
    }
}

/// Everything this module keeps in memory, held in `AppState`.
pub struct Machines {
    identity: Mutex<()>,
    jobs: Mutex<Vec<Job>>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    snapshots: Mutex<HashMap<String, Snapshot>>,
    /// One read of one machine at a time. Two readers that both saw the old row
    /// would announce the same change twice, and a slower read could put its
    /// older snapshot over a newer one.
    refreshes: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    looping: AtomicBool,
    wake: Notify,
    timing: Mutex<Timing>,
    /// Handoff leases and take-over jobs (Phase 4, Round 2). Memory only.
    pub(crate) handoff: crate::handoff::Handoffs,
    /// Step 1: the live socket to each online link.
    pub(crate) streams: crate::machine_stream::Streams,
}

impl Default for Machines {
    fn default() -> Self {
        Self {
            identity: Mutex::new(()),
            jobs: Mutex::new(Vec::new()),
            cancels: Mutex::new(HashMap::new()),
            snapshots: Mutex::new(HashMap::new()),
            refreshes: Mutex::new(HashMap::new()),
            looping: AtomicBool::new(false),
            wake: Notify::new(),
            timing: Mutex::new(Timing::default()),
            handoff: crate::handoff::Handoffs::default(),
            streams: crate::machine_stream::Streams::default(),
        }
    }
}

impl Machines {
    pub(crate) fn timing(&self) -> Timing {
        *self.timing.lock().unwrap()
    }

    /// How long to wait between two asks of another machine.
    pub(crate) fn poll_every(&self) -> Duration {
        self.timing().poll_every
    }

    #[cfg(test)]
    pub fn set_timing(&self, timing: Timing) {
        *self.timing.lock().unwrap() = timing;
    }

    /// Whether the background loop is running.
    #[cfg(test)]
    pub fn loop_active(&self) -> bool {
        self.looping.load(Ordering::SeqCst)
    }
}

// ---------------------------------------------------------------------------
// Identity

fn internal(error: impl ToString) -> DispatchError {
    derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
}

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

/// This machine's id: made once, at first need, and kept.
pub fn machine_id(st: &AppState) -> String {
    let _guard = st.machines.identity.lock().unwrap();
    let settings = st.db.settings().unwrap_or(Value::Null);
    if let Some(id) = settings.get(SETTING_ID).and_then(Value::as_str).filter(|id| client::safe_id(id)) {
        return id.to_string();
    }
    let id = uuid::Uuid::new_v4().to_string();
    let _ = st.db.set_setting(SETTING_ID, &json!(id));
    id
}

/// The name the other machines see: the owner's choice, else the host name.
pub fn machine_name(st: &AppState) -> String {
    let settings = st.db.settings().unwrap_or(Value::Null);
    settings
        .get(SETTING_NAME)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(crate::remote::host_name)
}

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// The word the other machine's approval dialog shows for this one. The pairing
/// request used to say `windows` whatever the build was for.
pub(crate) fn platform_label() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "linux" => "Linux",
        "macos" => "macOS",
        other => other,
    }
}

fn self_value(st: &AppState) -> Value {
    json!({"id": machine_id(st), "name": machine_name(st), "version": version()})
}

fn info_value(st: &AppState) -> Value {
    // `platform` is the OS family, the same word `std::env::consts::OS` gives,
    // so a link can show a laptop or server icon without guessing. A build for
    // another target reports that target's own word.
    json!({"machineId": machine_id(st), "name": machine_name(st), "version": version(), "handoffVersion": HANDOFF_VERSION, "platform": std::env::consts::OS})
}

fn self_rename(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let name = p["name"].as_str().ok_or_else(|| invalid("name is required"))?.trim();
    if !(1..=NAME_MAX).contains(&name.chars().count()) {
        return Err(invalid("The name must be 1 to 60 characters."));
    }
    st.db.set_setting(SETTING_NAME, &json!(name)).map_err(internal)?;
    Ok(self_value(st))
}

// ---------------------------------------------------------------------------
// A conversation another machine runs

/// A conversation that moved to another machine, or is being moved right now, can't start a turn
/// here. `session` is a row with `link` (a brief is enough) and `id`. A link with no `kind` at all
/// is a bot's own conversation, so only `movedTo` and the lease decide.
pub(crate) fn refuse_if_moved(st: &AppState, session: &Value) -> Result<(), DispatchError> {
    let moved = &session["link"]["movedTo"];
    if moved.is_object() {
        let name = moved["name"].as_str().map(str::trim).filter(|name| !name.is_empty()).unwrap_or("another machine");
        return Err(derr("conflict", &format!("This conversation moved to {name}. Take it over to continue."), StatusCode::CONFLICT));
    }
    if let Some(lease) = session["id"].as_str().and_then(|id| st.machines.handoff.live(id)) {
        return Err(derr("conflict", &format!("This conversation is moving to {}.", lease.to_name), StatusCode::CONFLICT));
    }
    Ok(())
}

/// [`refuse_if_moved`] for a caller that only has the id. An unknown conversation is the caller's
/// own error to give.
pub(crate) fn refuse_if_moved_id(st: &AppState, session_id: &str) -> Result<(), DispatchError> {
    match st.db.session_brief(session_id) {
        Ok(row) => refuse_if_moved(st, &row),
        Err(_) => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Rows

/// The row the window sees. The device id on the other machine stays here.
fn row_of(st: &AppState, link: &Value) -> Value {
    let id = link["id"].as_str().unwrap_or("");
    let snapshot = st.machines.snapshots.lock().unwrap().get(id).cloned().unwrap_or_default();
    json!({
        "id": link["id"],
        "name": link["name"],
        "url": link["url"],
        "auth": link["auth"],
        "fingerprint": link["fingerprint"],
        "tier": link["tier"],
        "pairedAt": link["pairedAt"],
        "lastSeenAt": link["lastSeenAt"],
        "state": link["state"],
        "detail": snapshot.detail,
        "version": snapshot.version,
        "kind": snapshot.kind,
        "live": crate::machine_stream::live(st, id),
        "bots": snapshot.bots,
    })
}

fn row_by_id(st: &AppState, id: &str) -> Option<Value> {
    let link = st.db.machine_link_get(id).ok().flatten()?;
    Some(row_of(st, &link))
}

/// The row a paired device may see: the same link without the far machine's own
/// address, its certificate fingerprint or how this computer signed in to it. A
/// phone has no use for any of them, and its screen only needs to pick a machine.
fn row_for_device(row: Value) -> Value {
    match row {
        Value::Object(mut fields) => {
            for key in ["url", "fingerprint", "auth", "pairedAt"] {
                fields.remove(key);
            }
            Value::Object(fields)
        }
        other => other,
    }
}

fn list_value(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let device = p[policy::CALLER_TIER].as_str().is_some();
    let links = st.db.machine_links().map_err(internal)?;
    let rows: Vec<Value> = links.iter().map(|link| row_of(st, link)).map(|row| if device { row_for_device(row) } else { row }).collect();
    Ok(json!({"machines": rows}))
}

fn link_or_missing(st: &AppState, id: &str) -> Result<Value, DispatchError> {
    st.db
        .machine_link_get(id)
        .map_err(internal)?
        .ok_or_else(|| derr("not_found", "That machine isn't linked.", StatusCode::NOT_FOUND))
}

fn id_param<'a>(p: &'a Value, key: &str) -> Result<&'a str, DispatchError> {
    p[key].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid(&format!("{key} is required")))
}

// ---------------------------------------------------------------------------
// The other machine's lists

fn is_busy_state(state: &str) -> bool {
    matches!(state, "starting" | "working" | "waiting_permission" | "cancelling")
}

/// A conversation counts for its bot unless it is an automation's or a handoff's.
fn counts_as_conversation(session: &Value) -> bool {
    !session["archived"].as_bool().unwrap_or(false)
        && !matches!(session["link"]["kind"].as_str(), Some("automation" | "handoff"))
}

/// The bots of the other machine, from its `agent.list` and `session.list`.
/// Hidden bots are left out.
pub(crate) fn bots_from(agents: &Value, sessions: &Value) -> Vec<Value> {
    let sessions = sessions["sessions"].as_array().cloned().unwrap_or_default();
    agents["agents"]
        .as_array()
        .map(|agents| {
            agents
                .iter()
                .filter(|agent| !agent["hidden"].as_bool().unwrap_or(false))
                .filter_map(|agent| {
                    let id = agent["id"].as_str()?;
                    let own: Vec<&Value> = sessions.iter().filter(|session| session["agentId"].as_str() == Some(id)).collect();
                    let conversations = own.iter().filter(|session| counts_as_conversation(session)).count();
                    let live = own
                        .iter()
                        .filter(|session| !session["archived"].as_bool().unwrap_or(false))
                        .filter(|session| session["state"].as_str().is_some_and(is_busy_state))
                        .max_by_key(|session| session["updatedAt"].as_str().unwrap_or("").to_string());
                    let provider = own
                        .iter()
                        .max_by_key(|session| session["updatedAt"].as_str().unwrap_or("").to_string())
                        .and_then(|session| session["provider"].as_str());
                    Some(json!({
                        "id": id,
                        "name": agent["name"],
                        "color": agent["color"],
                        "outfit": agent["outfit"],
                        "look": agent["look"],
                        "role": agent["role"],
                        "provider": provider,
                        "model": agent["model"],
                        "busy": live.is_some(),
                        "activeSessionId": live.and_then(|session| session["id"].as_str()),
                        "conversations": conversations,
                    }))
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Reading one machine

/// The other machine's conversations, one row each. Only ids, titles and words:
/// the transcript is read through the gateway, which redacts it, when the window
/// opens the conversation. A hidden bot's name is left out, as its bot row is.
pub(crate) fn sessions_from(agents: &Value, sessions: &Value) -> Vec<Value> {
    let names: HashMap<&str, Value> = agents["agents"]
        .as_array()
        .map(|agents| {
            agents
                .iter()
                .filter(|agent| !agent["hidden"].as_bool().unwrap_or(false))
                .filter_map(|agent| Some((agent["id"].as_str()?, agent["name"].clone())))
                .collect()
        })
        .unwrap_or_default();
    sessions["sessions"]
        .as_array()
        .map(|sessions| {
            sessions
                .iter()
                .filter_map(|session| {
                    let agent_id = session["agentId"].as_str();
                    let mut row = json!({
                        "id": session["id"].as_str()?,
                        "title": session["title"],
                        "agentId": agent_id,
                        "agentName": agent_id.and_then(|id| names.get(id).cloned()),
                        "projectId": session["projectId"],
                        "projectName": session["projectName"],
                        "repoIdentity": Value::Null,
                        "state": session["state"],
                        "updatedAt": session["updatedAt"],
                        "archived": session["archived"].as_bool().unwrap_or(false),
                    });
                    // 18 November 2026: where a conversation was started from, when
                    // a paired device started it (the live lane's `link.startedFrom`).
                    // Copied as it is, three keys: a device id, a kind and a name.
                    if let Some(mark) = session["link"]["startedFrom"].as_object() {
                        row["startedFrom"] = Value::Object(mark.clone());
                    }
                    Some(row)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Fills each far conversation row's `repoIdentity` from the far project list,
/// so an employee's same-repository scope can be checked without a network
/// call. A project with no folder or no `origin` has none.
fn attach_repo_identities(rows: &mut [Value], projects: &Value) {
    let mut by_id: HashMap<String, String> = HashMap::new();
    let mut by_name: HashMap<String, String> = HashMap::new();
    for project in projects["projects"].as_array().into_iter().flatten() {
        let Some(identity) = project["repoIdentity"].as_str().filter(|identity| !identity.trim().is_empty()) else { continue };
        if let Some(id) = project["id"].as_str() { by_id.insert(id.to_owned(), identity.to_owned()); }
        if let Some(name) = project["name"].as_str() { by_name.insert(name.to_owned(), identity.to_owned()); }
    }
    for row in rows {
        let identity = row["projectId"].as_str().and_then(|id| by_id.get(id)).or_else(|| row["projectName"].as_str().and_then(|name| by_name.get(name)));
        if let Some(identity) = identity { row["repoIdentity"] = json!(identity); }
    }
}

/// The macOS/Windows/Linux word for a far machine's OS family.
pub(crate) fn system_label(kind: Option<&str>) -> Option<String> {
    kind.map(|kind| match kind {
        "windows" => "Windows".to_owned(),
        "linux" => "Linux".to_owned(),
        "macos" => "macOS".to_owned(),
        other => other.to_owned(),
    })
}

/// The last known conversation rows of one linked computer, from memory only.
pub(crate) fn snapshot_sessions(st: &AppState, machine_id: &str) -> Vec<Value> {
    st.machines.snapshots.lock().unwrap().get(machine_id).map(|snapshot| snapshot.sessions.clone()).unwrap_or_default()
}

/// One last known conversation row on a linked computer, if the snapshot holds it.
pub(crate) fn snapshot_session(st: &AppState, machine_id: &str, session_id: &str) -> Option<Value> {
    snapshot_sessions(st, machine_id).into_iter().find(|row| row["id"].as_str() == Some(session_id))
}

/// Test only: put a last-known snapshot in memory without a network read.
#[cfg(test)]
pub(crate) fn seed_snapshot_for_test(st: &AppState, id: &str, kind: Option<&str>, sessions: Vec<Value>) {
    st.machines.snapshots.lock().unwrap().insert(
        id.to_owned(),
        Snapshot { version: Some("0.1.0".to_owned()), kind: kind.map(str::to_owned), bots: Vec::new(), sessions, detail: None },
    );
}

/// A linked computer's OS family and last known conversation rows.
pub(crate) fn snapshot_system_and_sessions(st: &AppState, machine_id: &str) -> (Option<String>, Vec<Value>) {
    match st.machines.snapshots.lock().unwrap().get(machine_id) {
        Some(snapshot) => (system_label(snapshot.kind.as_deref()), snapshot.sessions.clone()),
        None => (None, Vec::new()),
    }
}

/// `machine.sessions`: the rows the 20-second read already holds, for one link
/// or for every link. No outbound call: a machine that is away shows what its
/// last read gave, and `machine.list` says whether that is current.
fn sessions_value(st: &AppState, only: Option<&str>) -> Result<Value, DispatchError> {
    let links = match only {
        Some(id) => vec![link_or_missing(st, id)?],
        None => st.db.machine_links().map_err(internal)?,
    };
    let snapshots = st.machines.snapshots.lock().unwrap();
    let mut rows = Vec::new();
    for link in &links {
        let Some(id) = link["id"].as_str() else { continue };
        let Some(snapshot) = snapshots.get(id) else { continue };
        for session in &snapshot.sessions {
            let mut row = session.clone();
            row["machineId"] = json!(id);
            row["machineName"] = link["name"].clone();
            row["kind"] = json!(snapshot.kind);
            rows.push(row);
        }
    }
    Ok(json!({"sessions": rows}))
}

fn unreachable_detail(name: &str) -> String {
    format!("{name} can't be reached right now.")
}

/// One read of one machine: `machine.info`, `agent.list` and `session.list`
/// under one limit. Updates the link's state and the in-memory snapshot, and
/// emits `machine.changed` when something the window shows changed. Returns the
/// row, or `None` when the link is gone.
pub async fn refresh_one(st: &AppState, id: &str) -> Option<Value> {
    // The loop, a window and a socket's gap can all ask at once: the same read
    // runs once at a time, so the second sees what the first wrote.
    let gate = st.machines.refreshes.lock().unwrap().entry(id.to_string()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone();
    let _held = gate.lock().await;
    refresh_one_locked(st, id).await
}

async fn refresh_one_locked(st: &AppState, id: &str) -> Option<Value> {
    let link = st.db.machine_link_get(id).ok().flatten()?;
    let name = link["name"].as_str().unwrap_or("That machine").to_string();
    let before = row_of(st, &link);
    // A revoked link stays revoked until it is paired again; asking would only
    // fail the same way.
    if link["state"] == "revoked" {
        return Some(before);
    }
    let timeout = st.machines.timing().call_timeout;
    let read = tokio::time::timeout(timeout, async {
        tokio::join!(
            client::rpc_with_timeout(st, id, "machine.info", json!({}), timeout),
            client::rpc_with_timeout(st, id, "agent.list", json!({}), timeout),
            client::rpc_with_timeout(st, id, "session.list", json!({}), timeout),
            client::rpc_with_timeout(st, id, "project.list", json!({}), timeout),
            client::device_tier(st, id, timeout),
        )
    })
    .await;
    // The device's own tier is read with the rest; a failed read keeps the stored one.
    let (read, tier) = match read {
        Ok((info, agents, sessions, projects, tier)) => (Ok((info, agents, sessions, projects)), tier.ok()),
        Err(elapsed) => (Err(elapsed), None),
    };
    // The link may have been removed while the calls were in flight.
    st.db.machine_link_get(id).ok().flatten()?;
    let mut previous = st.machines.snapshots.lock().unwrap().get(id).cloned().unwrap_or_default();
    let (state, snapshot) = match read {
        Ok((Ok(info), Ok(agents), Ok(sessions), projects)) if info["machineId"].as_str() == Some(id) => {
            let mut rows = sessions_from(&agents, &sessions);
            // An older machine with no `project.list` still lists its conversations; only the same-repository scope is empty.
            if let Ok(projects) = projects { attach_repo_identities(&mut rows, &projects); }
            let seen = Snapshot {
                version: info["version"].as_str().map(str::to_string),
                kind: info["platform"].as_str().map(str::to_string),
                bots: bots_from(&agents, &sessions),
                sessions: rows,
                detail: None,
            };
            ("online", seen)
        }
        Ok((Ok(info), Ok(_), Ok(_), _)) if info["machineId"].as_str() != Some(id) => {
            previous.detail = Some(format!("The address for {name} now belongs to a different machine."));
            ("offline", previous)
        }
        Ok((a, b, c, _)) if [&a, &b, &c].iter().any(|result| matches!(result, Err(ClientError::Revoked))) => {
            previous.detail = Some(format!("{name} removed this computer's pairing. Pair it again."));
            ("revoked", previous)
        }
        _ => {
            previous.detail = Some(unreachable_detail(&name));
            ("offline", previous)
        }
    };
    let _ = st.db.machine_link_set_state(id, state, state == "online");
    if let Some(tier) = tier.filter(|tier| state == "online" && link["tier"].as_str() != Some(tier.as_str())) {
        let _ = st.db.machine_link_set_tier(id, &tier);
    }
    st.machines.snapshots.lock().unwrap().insert(id.to_string(), snapshot);
    let after = row_by_id(st, id)?;
    // `live` is not compared here: the socket announces its own flips, so a read
    // never fires because a connection opened or closed between two polls.
    let shown = |row: &Value| json!([row["state"], row["detail"], row["version"], row["kind"], row["bots"], row["tier"]]);
    if shown(&before) != shown(&after) {
        // Nothing about the other machine's bots goes into an event, because
        // events are stored: the window reloads `machine.list` when it sees this.
        st.emit("machine.changed", json!({"machineId": id, "state": after["state"], "live": after["live"]})).await;
    }
    // A link that just came online is followed now rather than at the next sweep.
    if after["state"] == "online" && before["state"] != "online" {
        crate::machine_stream::wake(st);
    }
    Some(after)
}

pub(crate) async fn refresh_all(st: &AppState) {
    let ids: Vec<String> = st
        .db
        .machine_links()
        .unwrap_or_default()
        .iter()
        .filter_map(|link| link["id"].as_str().map(str::to_string))
        .collect();
    // Each machine is read on its own, so one that never answers holds up
    // nobody but itself.
    let reads = ids.iter().map(|id| refresh_one(st, id));
    futures_util::future::join_all(reads).await;
}

/// Asks the link-reading loop to read every link now (the machine woke, or
/// its addresses changed).
pub(crate) fn wake_loop(st: &AppState) {
    st.machines.wake.notify_one();
}

/// Starts the background loop when there is a link and none is running. The
/// loop ends by itself once the last link is gone.
pub fn ensure_loop(st: &AppState) {
    // The live sockets have their own supervisor; it starts and stops with the
    // links the same way, and is asked for here so one call covers both.
    crate::machine_stream::ensure(st);
    if st.db.machine_link_count().unwrap_or(0) == 0 || st.machines.looping.swap(true, Ordering::SeqCst) {
        return;
    }
    let st = st.clone();
    tokio::spawn(async move { run_loop(st).await });
}

async fn run_loop(st: AppState) {
    loop {
        if st.db.machine_link_count().unwrap_or(0) == 0 {
            st.machines.looping.store(false, Ordering::SeqCst);
            // A link added between the check and the store must not be missed.
            if st.db.machine_link_count().unwrap_or(0) == 0 || st.machines.looping.swap(true, Ordering::SeqCst) {
                return;
            }
        }
        refresh_all(&st).await;
        let interval = st.machines.timing().interval;
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = st.machines.wake.notified() => {}
            _ = st.stopping.notified() => {
                st.machines.looping.store(false, Ordering::SeqCst);
                return;
            }
        }
    }
}

/// At boot: make the identity and start the loop when there are links.
pub async fn start_at_boot(st: &AppState) {
    machine_id(st);
    ensure_loop(st);
}
// ---------------------------------------------------------------------------
// Reads that go straight through

pub(crate) fn failure(st: &AppState, machine_id: &str, error: ClientError) -> DispatchError {
    let name = st
        .db
        .machine_link_get(machine_id)
        .ok()
        .flatten()
        .and_then(|link| link["name"].as_str().map(str::to_string))
        .unwrap_or_else(|| "That machine".to_string());
    match error {
        ClientError::Remote { code, message } => {
            let status = match code.as_str() {
                "not_found" => StatusCode::NOT_FOUND,
                "invalid_argument" | "invalid_params" => StatusCode::BAD_REQUEST,
                "forbidden_remote" | "forbidden" | "tier_required" | "approvals_disabled" | "quiet_hours" => StatusCode::FORBIDDEN,
                _ => StatusCode::BAD_GATEWAY,
            };
            derr(&code, &message, status)
        }
        ClientError::Revoked => derr(
            "provider_unavailable",
            &format!("{name} removed this computer's pairing. Pair it again."),
            StatusCode::SERVICE_UNAVAILABLE,
        ),
        ClientError::Invalid(message) => derr("invalid_argument", &message, StatusCode::BAD_REQUEST),
        ClientError::Unreachable | ClientError::TooLarge => {
            derr("provider_unavailable", &unreachable_detail(&name), StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

async fn read_through(st: &AppState, machine_id: &str, method: &str, params: Value) -> Result<Value, DispatchError> {
    link_or_missing(st, machine_id)?;
    client::rpc(st, machine_id, method, params).await.map_err(|error| failure(st, machine_id, error))
}

// ---------------------------------------------------------------------------
// Working on the other machine

/// The name the window shows for a link, and the one the refusal sentences use.
fn link_name(link: &Value) -> String {
    link["name"].as_str().map(str::to_string).unwrap_or_else(|| "That machine".to_string())
}

/// A link's tier, as a number. The three names are the gateway's own
/// (`apps/desktop/src/remote/tiers.json`); anything else ranks below all of them.
fn tier_rank(tier: &str) -> i8 {
    match tier {
        "viewer" => 0,
        "chat" => 1,
        "operator" => 2,
        _ => -1,
    }
}

fn tier_label(tier: &str) -> String {
    match tier {
        "viewer" => "Viewer".to_string(),
        "chat" => "Chat".to_string(),
        "operator" => "Operator".to_string(),
        other => other.to_string(),
    }
}

/// An away machine gives the same sentence a read gives. A revoked one says how
/// to fix it, and is not asked again.
fn require_online(link: &Value) -> Result<(), DispatchError> {
    let name = link_name(link);
    match link["state"].as_str() {
        Some("online") => Ok(()),
        Some("revoked") => Err(derr(
            "provider_unavailable",
            &format!("{name} removed this computer's pairing. Pair it again."),
            StatusCode::SERVICE_UNAVAILABLE,
        )),
        _ => Err(derr("provider_unavailable", &unreachable_detail(&name), StatusCode::SERVICE_UNAVAILABLE)),
    }
}

/// The one tier check: `needed` is the far side's own class for the method, so a
/// refusal here is the one its gateway would give, only sooner and without a
/// request. The gateway stays the authority.
///
/// A call that came through the gateway carries the caller's own tier
/// ([`policy::CALLER_TIER`]), and then the call works at the lower of that and the
/// link's tier: a paired phone never gets more on another machine than it has here.
fn require_tier(p: &Value, link: &Value, needed: &str, action: &str) -> Result<(), DispatchError> {
    let tier = link["tier"].as_str().unwrap_or("viewer");
    let caller = p[policy::CALLER_TIER].as_str();
    let effective = match caller {
        Some(caller) if tier_rank(caller) < tier_rank(tier) => caller,
        _ => tier,
    };
    if tier_rank(effective) >= tier_rank(needed) {
        return Ok(());
    }
    let name = link_name(link);
    let message = match caller {
        Some(caller) => format!(
            "{action} on {name} needs {} there. This device is {} and this computer is linked as {}, so it works as {}. Change the tier in {name}'s Remote settings.",
            tier_label(needed),
            tier_label(caller),
            tier_label(tier),
            tier_label(effective)
        ),
        None => format!(
            "{action} on {name} needs {} there, and this computer is linked as {}. Change this computer's tier in {name}'s Remote settings.",
            tier_label(needed),
            tier_label(tier)
        ),
    };
    Err(derr("tier_required", &message, StatusCode::FORBIDDEN))
}

/// The far side's own parameters: everything the caller sent except the machine
/// it is meant for, and the gateway's own tier stamp. The gateway validates them
/// exactly as it does a phone's.
fn far_params(p: &Value) -> Value {
    match p.as_object() {
        Some(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| key.as_str() != "machineId" && key.as_str() != policy::CALLER_TIER)
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        None => Value::Object(Default::default()),
    }
}

/// One call to another machine's gateway, after the checks that give a plain
/// message before a request is made.
async fn call_through(st: &AppState, p: &Value, method: &str, needed: &str, action: &str) -> Result<Value, DispatchError> {
    let machine = id_param(p, "machineId")?;
    call_checked(st, p, machine, method, far_params(p), needed, action).await
}

/// The same, with the far parameters this machine builds itself (a pass-through whose names differ).
/// `p` is the caller's own request, read only for the tier a phone was stamped with.
async fn call_checked(st: &AppState, p: &Value, machine: &str, method: &str, params: Value, needed: &str, action: &str) -> Result<Value, DispatchError> {
    let link = link_or_missing(st, machine)?;
    require_online(&link)?;
    require_tier(p, &link, needed, action)?;
    client::rpc(st, machine, method, params).await.map_err(|error| failure(st, machine, error))
}

/// A call that changes the other machine. The next read here shows it: the 20 s
/// loop would otherwise hide a just-started or just-busy conversation for that
/// long.
async fn write_through(st: &AppState, p: &Value, method: &str, needed: &str, action: &str) -> Result<Value, DispatchError> {
    let answer = call_through(st, p, method, needed, action).await?;
    if let Ok(machine) = id_param(p, "machineId") {
        refresh_one(st, machine).await;
    }
    Ok(answer)
}

/// [`refuse_if_moved`] for a call that goes to `machine_id`: a conversation this
/// machine recorded as moved to the very machine being asked is that machine's
/// to run, so only a move elsewhere, or a live lease, refuses.
// Raised from `private` to `pub(crate)` for the live stream: it decides
// whether a far machine's event concerns a conversation this machine gave away.
pub(crate) fn refuse_if_moved_elsewhere(st: &AppState, session_id: &str, machine_id: &str) -> Result<(), DispatchError> {
    let Ok(mut row) = st.db.session_brief(session_id) else { return Ok(()) };
    if row["link"]["movedTo"]["machineId"].as_str() == Some(machine_id) {
        row["link"]["movedTo"] = Value::Null;
    }
    refuse_if_moved(st, &row)
}

// ---------------------------------------------------------------------------
// Probe

/// What `/api/ping` showed at an address.
struct Probed {
    reachable: bool,
    is_retinue: bool,
    trusted: bool,
    fingerprint: Option<[u8; 32]>,
}

fn pings_as_retinue(body: &Value) -> bool {
    body["app"] == "retinue" && body["role"] == "remote-gateway"
}

/// `GET /api/ping` with no credential and no `Origin`. Web PKI first; when that
/// refuses the certificate, once more with a verifier that only records it.
async fn probe_origin(origin: &str, timeout: Duration) -> Probed {
    if let Ok(reply) = client::send(&Trust::WebPki, Method::GET, origin, "/api/ping", false, None, None, timeout).await {
        return Probed { reachable: true, is_retinue: pings_as_retinue(&reply.json()), trusted: true, fingerprint: None };
    }
    let seen = Arc::new(Mutex::new(None));
    match client::send(&Trust::Record(seen.clone()), Method::GET, origin, "/api/ping", false, None, None, timeout).await {
        Ok(reply) => {
            let fingerprint = *seen.lock().unwrap();
            Probed { reachable: true, is_retinue: pings_as_retinue(&reply.json()), trusted: false, fingerprint }
        }
        Err(_) => Probed { reachable: false, is_retinue: false, trusted: false, fingerprint: None },
    }
}

async fn probe(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let origin = client::clean_origin(p["url"].as_str().unwrap_or("")).map_err(|error| invalid(&error.message()))?;
    let probed = probe_origin(&origin, st.machines.timing().call_timeout).await;
    Ok(json!({
        "origin": origin,
        "reachable": probed.reachable,
        "isRetinue": probed.is_retinue,
        "auth": if probed.trusted || !probed.reachable { "code" } else { "password" },
        "fingerprint": if probed.trusted { None } else { probed.fingerprint.map(|digest| client::format_fingerprint(&digest)) },
        "trusted": probed.trusted,
    }))
}

// ---------------------------------------------------------------------------
// Pairing

/// How the owner proved themselves to the other machine.
enum Proof {
    /// A pairing code, over a certificate web PKI trusts.
    Code(Zeroizing<String>),
    /// The other machine's password sign-in, over the certificate the owner
    /// compared and accepted.
    Password { username: String, password: Zeroizing<String>, fingerprint: [u8; 32] },
}

fn set_job(st: &AppState, id: &str, state: &'static str, detail: Option<String>, machine: Option<Value>) -> Option<Value> {
    let mut jobs = st.machines.jobs.lock().unwrap();
    let job = jobs.iter_mut().find(|job| job.id == id)?;
    job.state = state;
    job.detail = detail;
    if let Some(mut machine) = machine {
        // The job is stored with its event, so its machine never carries bots.
        machine["bots"] = json!([]);
        job.machine = machine;
    }
    Some(job.to_value())
}

async fn announce_job(st: &AppState, id: &str, state: &'static str, detail: Option<String>, machine: Option<Value>) {
    if let Some(job) = set_job(st, id, state, detail, machine) {
        st.emit("machine.pair.changed", json!({"job": job})).await;
    }
}

async fn pair_begin(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    if p["confirm"] != true {
        return Err(invalid("Confirm linking this machine first."));
    }
    let origin = client::clean_origin(p["url"].as_str().unwrap_or("")).map_err(|error| invalid(&error.message()))?;
    let text = |key: &str| p[key].as_str().map(str::trim).filter(|value| !value.is_empty());
    let proof = if let Some(fingerprint) = text("fingerprint") {
        let username = text("username").ok_or_else(|| invalid("The other machine's user name is required."))?;
        let password = p["password"].as_str().filter(|value| !value.is_empty()).ok_or_else(|| invalid("The other machine's password is required."))?;
        let fingerprint = client::parse_fingerprint(fingerprint).ok_or_else(|| invalid("The certificate fingerprint can't be read."))?;
        Proof::Password { username: username.to_string(), password: Zeroizing::new(password.to_string()), fingerprint }
    } else {
        let code = text("code").ok_or_else(|| invalid("The pairing code is required."))?;
        Proof::Code(Zeroizing::new(code.to_string()))
    };
    let id = format!("job_{}", uuid::Uuid::new_v4().simple());
    let job = Job { id: id.clone(), url: origin.clone(), state: "pending", detail: None, machine: Value::Null };
    let value = job.to_value();
    {
        let mut jobs = st.machines.jobs.lock().unwrap();
        jobs.push(job);
        let extra = jobs.len().saturating_sub(MAX_JOBS);
        let dropped: Vec<String> = jobs.drain(..extra).map(|job| job.id).collect();
        let mut cancels = st.machines.cancels.lock().unwrap();
        for old in dropped {
            cancels.remove(&old);
        }
    }
    let cancel = Arc::new(AtomicBool::new(false));
    st.machines.cancels.lock().unwrap().insert(id.clone(), cancel.clone());
    st.emit("machine.pair.changed", json!({"job": value})).await;
    let state = st.clone();
    tokio::spawn(async move { run_pair(state, id, origin, proof, cancel).await });
    Ok(json!({"job": value}))
}

async fn run_pair(st: AppState, id: String, origin: String, proof: Proof, cancel: Arc<AtomicBool>) {
    match pair_flow(&st, &origin, proof, &cancel).await {
        Ok(machine) => announce_job(&st, &id, "approved", None, Some(machine)).await,
        Err((state, detail)) => announce_job(&st, &id, state, Some(detail), None).await,
    }
    st.machines.cancels.lock().unwrap().remove(&id);
}

type PairFailure = (&'static str, String);

fn failed(detail: &str) -> PairFailure {
    ("failed", detail.to_string())
}

/// Best effort: the other machine forgets this device. Never an error.
async fn sign_out(trust: &Trust, origin: &str, token: &str) -> bool {
    client::send(trust, Method::POST, origin, "/api/logout", true, Some(&client::device_cookie(token)), None, Duration::from_secs(5))
        .await
        .is_ok_and(|reply| reply.status.is_success())
}

async fn pair_flow(st: &AppState, origin: &str, proof: Proof, cancel: &AtomicBool) -> Result<Value, PairFailure> {
    let timing = st.machines.timing();
    // 1. Look again: the address, and the certificate the owner accepted.
    let probed = probe_origin(origin, timing.call_timeout).await;
    if !probed.reachable {
        return Err(failed("That address can't be reached right now."));
    }
    if !probed.is_retinue {
        return Err(failed("That address isn't a Retinue Remote address."));
    }
    let (trust, auth, pin, submit_path, submit_body) = match &proof {
        Proof::Code(code) => {
            if !probed.trusted {
                return Err(failed("That machine now asks for its password. Start again."));
            }
            (Trust::WebPki, "code", None, "/api/pair", json!({"code": code.as_str(), "name": machine_name(st), "kind": "machine", "platform": platform_label()}))
        }
        Proof::Password { username, password, fingerprint } => {
            let same = probed.fingerprint.is_some_and(|seen| subtle::ConstantTimeEq::ct_eq(seen.as_slice(), fingerprint.as_slice()).into());
            if !same {
                return Err(failed("The other machine's certificate changed."));
            }
            (
                Trust::Pin(*fingerprint),
                "password",
                Some(client::format_fingerprint(fingerprint)),
                "/api/login",
                json!({"username": username, "password": password.as_str(), "name": machine_name(st), "kind": "machine", "platform": platform_label()}),
            )
        }
    };
    // 2. Ask. The password and the code are used for this one request.
    let reply = client::send(&trust, Method::POST, origin, submit_path, true, None, Some(&submit_body), timing.call_timeout)
        .await
        .map_err(|error| failed(&error.message()))?;
    drop(submit_body);
    drop(proof);
    let pair_cookie = reply.cookie(PAIR_COOKIE);
    if reply.status.as_u16() != 202 || pair_cookie.is_none() {
        let message = reply.json()["error"]["message"].as_str().unwrap_or("The other machine refused the request.").to_string();
        return Err(("failed", message));
    }
    let pair_cookie = format!("{PAIR_COOKIE}={}", pair_cookie.unwrap_or_default());
    // 3. Wait for the other owner, up to the window.
    let deadline = tokio::time::Instant::now() + timing.pair_window;
    let mut failures = 0u32;
    let approved = loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(("cancelled", "Linking was cancelled.".to_string()));
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(("expired", "Nobody approved this on the other machine in time.".to_string()));
        }
        tokio::time::sleep(timing.poll_every).await;
        match client::send(&trust, Method::GET, origin, "/api/pair", true, Some(&pair_cookie), None, timing.call_timeout).await {
            Ok(reply) => {
                failures = 0;
                let body = reply.json();
                match body["state"].as_str() {
                    Some("approved") => break (reply, body),
                    Some("rejected") => return Err(("rejected", "The other machine's owner said no.".to_string())),
                    Some("expired") => return Err(("expired", "That request ran out of time. Start again.".to_string())),
                    _ => {}
                }
            }
            Err(_) => {
                failures += 1;
                if failures >= MAX_POLL_FAILURES {
                    return Err(failed("The other machine stopped answering."));
                }
            }
        }
    };
    // 4. Take the device sign-in, then learn who this is.
    let (reply, body) = approved;
    let token = Zeroizing::new(reply.cookie(DEVICE_COOKIE).ok_or_else(|| failed("The other machine didn't give this computer a sign-in."))?);
    let tier = body["device"]["tier"].as_str().filter(|tier| matches!(*tier, "viewer" | "chat" | "operator")).unwrap_or("viewer").to_string();
    let device_id = body["device"]["id"].as_str().map(str::to_string);
    let info = match client::rpc_direct(&trust, origin, &token, "machine.info", json!({}), timing.call_timeout).await {
        Ok(info) => info,
        Err(ClientError::Unreachable) => {
            sign_out(&trust, origin, &token).await;
            return Err(failed("The other machine stopped answering."));
        }
        Err(_) => {
            sign_out(&trust, origin, &token).await;
            return Err(failed("That machine needs a newer version of Retinue."));
        }
    };
    let Some(other_id) = info["machineId"].as_str().filter(|id| client::safe_id(id)).map(str::to_string) else {
        sign_out(&trust, origin, &token).await;
        return Err(failed("That machine needs a newer version of Retinue."));
    };
    if other_id == machine_id(st) {
        sign_out(&trust, origin, &token).await;
        client::delete_token(st, &other_id).await;
        return Err(failed("That's this machine."));
    }
    // 5. Keep the link. A second pairing replaces the old token.
    if client::write_token(st, &other_id, &token).await.is_err() {
        sign_out(&trust, origin, &token).await;
        return Err(failed("The sign-in for that machine could not be saved."));
    }
    let name: String = info["name"].as_str().map(str::trim).filter(|name| !name.is_empty()).unwrap_or("Another machine").chars().take(NAME_MAX).collect();
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let saved = st.db.machine_link_upsert(&json!({
        "id": other_id,
        "name": name,
        "url": origin,
        "auth": auth,
        "fingerprint": pin,
        "tier": tier,
        "pairedAt": now,
        "lastSeenAt": now,
        "state": "online",
        "deviceId": device_id,
    }));
    let Ok(link) = saved else {
        client::delete_token(st, &other_id).await;
        sign_out(&trust, origin, &token).await;
        return Err(failed("The link could not be saved."));
    };
    st.external.tools_changed();
    st.machines.snapshots.lock().unwrap().remove(&other_id);
    ensure_loop(st);
    st.machines.wake.notify_one();
    // The socket to the new link opens now, not at the next sweep.
    crate::machine_stream::ensure(st);
    crate::machine_stream::wake(st);
    Ok(row_of(st, &link))
}

fn pair_cancel(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = id_param(p, "id")?;
    let job = st
        .machines
        .jobs
        .lock()
        .unwrap()
        .iter()
        .find(|job| job.id == id)
        .map(Job::to_value)
        .ok_or_else(|| derr("not_found", "That pairing isn't running.", StatusCode::NOT_FOUND))?;
    if let Some(flag) = st.machines.cancels.lock().unwrap().get(id) {
        flag.store(true, Ordering::SeqCst);
    }
    Ok(json!({"job": job}))
}

fn pair_list(st: &AppState) -> Value {
    json!({"jobs": st.machines.jobs.lock().unwrap().iter().map(Job::to_value).collect::<Vec<_>>()})
}

// ---------------------------------------------------------------------------
// Rename and remove

fn rename(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = id_param(p, "id")?;
    let name = p["name"].as_str().ok_or_else(|| invalid("name is required"))?.trim();
    if !(1..=NAME_MAX).contains(&name.chars().count()) {
        return Err(invalid("The name must be 1 to 60 characters."));
    }
    link_or_missing(st, id)?;
    st.db.machine_link_rename(id, name).map_err(internal)?;
    row_by_id(st, id).ok_or_else(|| derr("not_found", "That machine isn't linked.", StatusCode::NOT_FOUND))
}

async fn remove(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = id_param(p, "id")?;
    if p["confirm"] != true {
        return Err(invalid("Confirm removing this machine first."));
    }
    let link = link_or_missing(st, id)?;
    // Best effort: when the other machine is away, removal still succeeds.
    let signed_out = match (client::trust_of(&link), client::read_token(st, id).await) {
        (Ok(trust), Some(token)) => sign_out(&trust, link["url"].as_str().unwrap_or(""), &token).await,
        _ => false,
    };
    client::delete_token(st, id).await;
    let removed = st.db.machine_link_delete(id).map_err(internal)?;
    st.external.tools_changed();
    st.machines.snapshots.lock().unwrap().remove(id);
    st.machines.refreshes.lock().unwrap().remove(id);
    crate::machine_stream::forget(st, id);
    st.machines.wake.notify_one();
    Ok(json!({"removed": removed, "signedOut": signed_out}))
}

// ---------------------------------------------------------------------------
// The RPC table

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "machine.self" => Ok(self_value(st)),
        "machine.self.rename" => self_rename(st, p),
        "machine.info" => Ok(info_value(st)),
        "machine.probe" => probe(st, p).await,
        "machine.pair.begin" => pair_begin(st, p).await,
        "machine.pair.cancel" => pair_cancel(st, p),
        "machine.pair.list" => Ok(pair_list(st)),
        "machine.list" => list_value(st, p),
        "machine.rename" => rename(st, p),
        "machine.remove" => remove(st, p).await,
        "machine.refresh" => {
            let id = id_param(p, "id")?;
            link_or_missing(st, id)?;
            // The owner asked: try the live socket again now, if it is waiting.
            crate::machine_stream::wake(st);
            refresh_one(st, id).await.ok_or_else(|| derr("not_found", "That machine isn't linked.", StatusCode::NOT_FOUND))
        }
        // Step 1, piece 2: the other machines' conversations, from memory.
        "machine.sessions" => sessions_value(st, p["machineId"].as_str().filter(|id| !id.is_empty())),
        // Step 1, piece B: the other machine's pending approval cards. A thin
        // pass-through of its own `permission.pending` at viewer; the far gateway
        // redacts the answer exactly as it does for `app.snapshot`.
        "machine.permissions" => call_through(st, p, "permission.pending", "viewer", "Reading the pending approvals").await,
        // Step 1, piece 1: is this link live, and how far has its socket got?
        "machine.stream.status" => {
            let id = id_param(p, "machineId")?;
            link_or_missing(st, id)?;
            Ok(crate::machine_stream::status(st, id))
        }
        "machine.conversations" => {
            let machine = id_param(p, "machineId")?;
            let agent = id_param(p, "agentId")?;
            read_through(st, machine, "agent.conversations", json!({"agentId": agent})).await
        }
        "machine.conversation" => {
            let machine = id_param(p, "machineId")?;
            let session = id_param(p, "sessionId")?;
            read_through(st, machine, "session.get", json!({"sessionId": session})).await.map(|session| json!({"session": session}))
        }
        // 29 December 2026 (lane C): the compact reader on the other machine.
        // An older Retinue there answers that it does not know the method; the
        // sentence says only that computer needs an update.
        "machine.read" => {
            let machine = id_param(p, "machineId")?;
            let link = link_or_missing(st, machine)?;
            require_online(&link)?;
            require_tier(p, &link, "viewer", "Reading a conversation")?;
            client::rpc(st, machine, "session.read", far_params(p)).await.map_err(|error| match error {
                ClientError::Remote { code, message } if code == "not_found" && message.to_ascii_lowercase().contains("unknown") => derr(
                    "provider_unavailable",
                    &format!("{} needs a Retinue update before its conversations can be read this way.", link_name(&link)),
                    StatusCode::BAD_GATEWAY,
                ),
                other => failure(st, machine, other),
            })
        }
        // Starting and steering work on the other machine: thin pass-throughs to its gateway.
        "machine.start" => {
            let machine = id_param(p, "machineId")?;
            let answer = write_through(st, p, "agent.conversation.create", "chat", "Starting a conversation").await?;
            let session = answer["session"]["id"].as_str().filter(|id| !id.is_empty()).map(str::to_string).ok_or_else(|| {
                derr("provider_unavailable", "That machine didn't say which conversation it started. Update Retinue there.", StatusCode::BAD_GATEWAY)
            })?;
            Ok(json!({"sessionId": session, "machineId": machine}))
        }
        "machine.prompt" => {
            let machine = id_param(p, "machineId")?;
            let session = id_param(p, "sessionId")?;
            refuse_if_moved_elsewhere(st, session, machine)?;
            write_through(st, p, "session.prompt", "chat", "Sending a message").await
        }
        "machine.steer" => {
            let machine = id_param(p, "machineId")?;
            let session = id_param(p, "sessionId")?;
            refuse_if_moved_elsewhere(st, session, machine)?;
            write_through(st, p, "session.steer", "chat", "Steering a turn").await
        }
        "machine.cancel" => {
            let machine = id_param(p, "machineId")?;
            let session = id_param(p, "sessionId")?;
            refuse_if_moved_elsewhere(st, session, machine)?;
            write_through(st, p, "session.cancel", "chat", "Stopping a turn").await
        }
        "machine.permission.reply" => write_through(st, p, "permission.reply", "operator", "Answering an approval").await,
        "machine.projects" => call_through(st, p, "project.list", "viewer", "Listing the projects").await,
        // Managing the other machine's Remote settings and devices (17 November
        // amendment): device kind `machine` at operator, which its gateway checks
        // again. Nothing here can start work, and none of it is remote from here.
        "machine.remote.status" => call_through(st, p, "remote.status", "operator", "Reading Remote").await,
        "machine.devices.list" => call_through(st, p, "remote.devices.list", "operator", "Listing the paired devices").await,
        "machine.devices.update" => {
            write_through(st, p, "remote.devices.update", "operator", "Changing a device").await
        }
        "machine.devices.revoke" => {
            write_through(st, p, "remote.devices.revoke", "operator", "Removing a device").await
        }
        "machine.pair.pending" => call_through(st, p, "remote.pair.pending", "operator", "Reading the waiting request").await,
        "machine.pair.confirm" => write_through(st, p, "remote.pair.confirm", "operator", "Approving a device").await,
        "machine.activity" => call_through(st, p, "remote.activity.list", "operator", "Reading the activity list").await,
        // 17 November 2026: a project started on the other machine, inside the folder its owner set
        // for other machines. Each is a thin pass-through; the far side confines and refuses, and its
        // own sentence is what the window shows.
        "machine.project.browse" => call_through(st, p, "project.browse", "operator", "Browsing its folders").await,
        "machine.project.create" => write_through(st, p, "project.createFromFolder", "operator", "Adding a project").await,
        "machine.project.clone" => write_through(st, p, "project.clone", "operator", "Cloning a repository").await,
        "machine.clone.status" => {
            let machine = id_param(p, "machineId")?;
            let job = id_param(p, "jobId")?;
            // 10 December 2026 (reliability item 15): a read, and it goes
            // straight through like `machine.conversation`. The cached link state
            // can be a moment stale after a write's background refresh; refusing
            // on that made a running clone's progress read as "cannot be
            // reached". The far gateway still checks the operator tier.
            read_through(st, machine, "project.clone.status", json!({"id": job})).await
        }
        _ => Err(derr("not_found", "unknown machine method", StatusCode::NOT_FOUND)),
    }
}
