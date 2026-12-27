//! Retinue Web (28 November 2026, owner decision): the main window, served from
//! this computer to the owner's own browser.
//!
//! T3 Code serves its app from its own server; this is the daemon's half of the
//! same idea (`docs/research/web-version/03-design.md` §3). A listener on
//! `127.0.0.1` only, off by default, serves the built main-window bundle and
//! proxies the daemon API to the page: `POST /v1/rpc` and the `GET /v1/events`
//! socket, calling `dispatch()` in process exactly as the Remote gateway does
//! (`remote/web.rs`). The page never receives the daemon capability and never
//! presents it: it proves itself with a session cookie that only a one-time
//! link can set.
//!
//! **Signing in.** `web.signinLink` mints 256 random bits, valid once for five
//! minutes, and returns `http://127.0.0.1:<port>/#token=<credential>`. The token
//! is in the URL fragment, so it never reaches the server in a request line and
//! never appears in a `Referer`; the page POSTs it once to `/web/signin` and
//! strips it. The daemon stores only the token's SHA-256, in a `web_sessions`
//! row (never `remote_devices`: a web session is not a paired device).
//!
//! **What the page may call.** The owner's own browser on the owner's own
//! machine is the owner's own window, so its reach is the whole `dispatch()`,
//! with two exceptions that are about the container rather than the device: a
//! vault value may not be rendered into a page, and a grant of the owner's own
//! computer cannot start in a tab, where the floating stop pill cannot exist.
//! [`session_refusal`] is the one place those rules live.

use crate::{derr, AppState, DispatchError};
use axum::http::{HeaderMap, StatusCode};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

pub mod server;
#[cfg(test)]
mod tests;

/// The loopback port Retinue Web listens on unless the owner chose another.
pub const DEFAULT_PORT: u16 = 48622;
/// A sign-in link is good for five minutes and for one redemption.
pub const SIGNIN_TTL: Duration = Duration::from_secs(5 * 60);
/// A browser is signed out after this much silence, as a Remote device is.
pub const SESSION_IDLE: Duration = Duration::from_secs(30 * 86_400);
/// The prefix of the cookie name; the port follows it, so a development daemon
/// and the installed app cannot overwrite each other's session (T3 learned it).
pub const COOKIE_PREFIX: &str = "retinue_web_";
/// The request body cap, matching the daemon's own API.
pub const MAX_BODY_BYTES: usize = 256 * 1024;
/// The setting keys this module owns. `settings.set` refuses the prefix, so a
/// stale client cannot write them behind the listener's back.
pub const SETTING_ENABLED: &str = "web.enabled";
pub const SETTING_PORT: &str = "web.port";
/// Unauthenticated-route limits, the same shape as the gateway's (`remote/mod.rs`).
const UNAUTH_RATE_PER_SECOND: f64 = 3.0;
const UNAUTH_RATE_BURST: f64 = 60.0;

struct Running {
    notify: Arc<Notify>,
    handle: tokio::task::JoinHandle<()>,
}

struct SocketEntry {
    id: u64,
    _kick: tokio::sync::mpsc::Sender<()>,
}

#[derive(Default)]
struct Inner {
    enabled: bool,
    /// The port the owner configured (what a restart tries again).
    configured_port: Option<u16>,
    bound: Option<SocketAddr>,
    folder: Option<std::path::PathBuf>,
    error: Option<String>,
    running: Option<Running>,
    next_socket_id: u64,
    /// Live `/v1/events` WebSockets keyed by web session id. Multiple tabs
    /// share one session cookie, so each session holds a list of entries.
    sockets: HashMap<String, Vec<SocketEntry>>,
}

struct SignIn {
    expires: Instant,
}

struct Bucket {
    tokens: f64,
    at: Instant,
}

/// Everything the web listener owns, held in `AppState`.
pub struct WebState {
    inner: StdMutex<Inner>,
    /// Unredeemed sign-in links, by the hash of their credential. Memory only:
    /// a credential never reaches a file, a log, an event or the database.
    signins: StdMutex<HashMap<String, SignIn>>,
    /// The per-route token buckets (`signin`, `static`).
    buckets: StdMutex<HashMap<&'static str, Bucket>>,
}

impl Default for WebState {
    fn default() -> Self {
        Self {
            inner: StdMutex::new(Inner::default()),
            signins: StdMutex::new(HashMap::new()),
            buckets: StdMutex::new(HashMap::new()),
        }
    }
}

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The cookie name for this listener's port.
pub fn cookie_name(port: u16) -> String {
    format!("{COOKIE_PREFIX}{port}")
}

/// One failed bucket draw is a short wait, not an error the page retries in a
/// loop: the middleware answers `rate_limited` once.
impl WebState {
    pub fn is_enabled(&self) -> bool {
        self.inner.lock().unwrap().enabled
    }

    pub fn bound_port(&self) -> Option<u16> {
        self.inner.lock().unwrap().bound.map(|addr| addr.port())
    }

    /// What the desktop's Settings page and `retinued web status` show. Never
    /// reachable from the page itself (`web.*` is refused there).
    pub fn status_value(&self) -> Value {
        let inner = self.inner.lock().unwrap();
        let configured = inner.configured_port.unwrap_or(DEFAULT_PORT);
        let port = inner.bound.map(|addr| addr.port()).unwrap_or(configured);
        json!({
            "enabled": inner.enabled,
            "port": port,
            "configuredPort": configured,
            "url": inner.bound.map(|addr| format!("http://127.0.0.1:{}/", addr.port())),
            "folder": inner.folder.as_ref().map(|path| path.display().to_string()),
            "error": inner.error,
        })
    }

    /// Mint one credential. The caller puts it in the link and nowhere else;
    /// nothing here is logged or emitted.
    fn create_signin(&self, ttl: Duration) -> String {
        let mut links = self.signins.lock().unwrap();
        let now = Instant::now();
        links.retain(|_, link| link.expires > now);
        let credential = crate::remote::pairing::generate_token();
        links.insert(crate::remote::pairing::hash_token(&credential), SignIn { expires: now + ttl });
        credential
    }

    /// Take a credential at most once. `true` only for an unused, unexpired one.
    fn take_signin(&self, credential: &str) -> bool {
        if credential.len() < 32 || credential.len() > 128 || !credential.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            return false;
        }
        let hash = crate::remote::pairing::hash_token(credential);
        let link = self.signins.lock().unwrap().remove(&hash);
        link.is_some_and(|link| link.expires > Instant::now())
    }

    /// The per-source token bucket the gateway uses, keyed by route group here:
    /// the listener is loopback, so every peer is this computer.
    pub fn allow(&self, key: &'static str) -> bool {
        let now = Instant::now();
        let mut buckets = self.buckets.lock().unwrap();
        let bucket = buckets.entry(key).or_insert(Bucket { tokens: UNAUTH_RATE_BURST, at: now });
        let elapsed = now.saturating_duration_since(bucket.at).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * UNAUTH_RATE_PER_SECOND).min(UNAUTH_RATE_BURST);
        bucket.at = now;
        if bucket.tokens < 1.0 {
            return false;
        }
        bucket.tokens -= 1.0;
        true
    }

    /// Registers a live `/v1/events` socket for a web session and returns its
    /// unique socket id so disconnect removes only its own entry.
    pub fn register_socket(&self, session_id: &str, kick: tokio::sync::mpsc::Sender<()>) -> u64 {
        let mut inner = self.inner.lock().unwrap();
        let id = inner.next_socket_id;
        inner.next_socket_id += 1;
        inner.sockets.entry(session_id.to_string()).or_default().push(SocketEntry { id, _kick: kick });
        id
    }

    /// Removes one socket's entry on exit without disturbing other tabs.
    pub fn forget_socket(&self, session_id: &str, id: u64) {
        let mut inner = self.inner.lock().unwrap();
        if let Some(entries) = inner.sockets.get_mut(session_id) {
            entries.retain(|entry| entry.id != id);
            if entries.is_empty() {
                inner.sockets.remove(session_id);
            }
        }
    }

    /// Closes every live `/v1/events` socket belonging to one web session at
    /// once (revoke, sign-out).
    pub fn close_session_sockets(&self, session_id: &str) {
        self.inner.lock().unwrap().sockets.remove(session_id);
    }

    /// Closes every live `/v1/events` socket across all sessions (`web.disable`).
    pub fn close_all_sockets(&self) {
        self.inner.lock().unwrap().sockets.clear();
    }
}

// ---------------------------------------------------------------------------
// Sessions

/// The browser's name for the session list. The User-Agent's product token,
/// trimmed and reduced to printable ASCII; never a header's full contents in
/// the database, and never anything a page supplies.
pub fn browser_name(headers: &HeaderMap) -> String {
    let ua = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let product = ua.split(['(', ';']).next().unwrap_or("").trim();
    let cleaned = product.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(40).collect::<String>();
    if cleaned.is_empty() { "A browser".to_string() } else { cleaned }
}

fn idle_expired(row: &Value) -> bool {
    let Some(last) = row["lastSeenAt"].as_str() else { return true };
    let Ok(last) = chrono::DateTime::parse_from_rfc3339(last) else { return true };
    Utc::now().signed_duration_since(last).to_std().unwrap_or_default() > SESSION_IDLE
}

fn revoked(row: &Value) -> bool {
    row["revokedAt"].is_string()
}

/// Sign a browser in: check the one-time credential, create the row, and hand
/// back the row plus the cookie token (which only the response carries).
pub async fn sign_in(st: &AppState, credential: &str, name: &str) -> Result<(Value, String), DispatchError> {
    if !st.web.take_signin(credential) {
        return Err(derr("unauthorized", "This sign-in link has expired or was already used. Ask Retinue for a new one.", StatusCode::UNAUTHORIZED));
    }
    let token = crate::remote::pairing::generate_token();
    let hash = crate::remote::pairing::hash_token(&token);
    let id = format!("wss_{}", uuid::Uuid::new_v4().simple());
    let now = now_rfc3339();
    let row = st
        .db
        .web_session_create(&id, &hash, name, &now)
        .map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    let _ = st.db.web_session_prune(&idle_cutoff(), &revoked_cutoff());
    crate::remote::audit(st, None, "web", &format!("{name} signed in to Retinue Web.")).await;
    Ok((row, token))
}

/// What a request's cookie proves.
pub enum Auth {
    Live(Value),
    /// Known, but revoked or idle: the page shows the sign-in-again screen and
    /// the answer uses the gateway's own word (`device_revoked`).
    Revoked,
    /// No cookie, or one no row holds.
    Missing,
}

/// The session behind a request's cookie. The row is looked up by the digest and
/// the token is then confirmed in constant time, as the gateway does.
pub fn authenticate(st: &AppState, headers: &HeaderMap, port: u16) -> Auth {
    let name = cookie_name(port);
    let Some(token) = cookie_value(headers, &name) else {
        return Auth::Missing;
    };
    let hash = crate::remote::pairing::hash_token(&token);
    let Some(row) = st.db.web_session_by_hash(&hash).ok().flatten() else {
        return Auth::Missing;
    };
    let stored = row["tokenSha256"].as_str().unwrap_or("");
    if !crate::remote::pairing::token_matches(stored, &token) {
        return Auth::Missing;
    }
    if revoked(&row) || idle_expired(&row) {
        return Auth::Revoked;
    }
    let _ = st.db.web_session_touch(row["id"].as_str().unwrap_or(""), &now_rfc3339());
    Auth::Live(row)
}

/// The fields of a session a page or the desktop list may see: no token, no
/// digest.
pub fn public_session(row: &Value) -> Value {
    json!({
        "id": row["id"],
        "name": row["name"],
        "createdAt": row["createdAt"],
        "lastSeenAt": row["lastSeenAt"],
    })
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        if let Some((key, value)) = part.trim().split_once('=') {
            if key.trim() == name {
                return Some(value.trim().to_string());
            }
        }
    }
    None
}

fn idle_cutoff() -> String {
    (Utc::now() - chrono::Duration::from_std(SESSION_IDLE).unwrap_or_default()).to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn revoked_cutoff() -> String {
    (Utc::now() - chrono::Duration::days(7)).to_rfc3339_opts(SecondsFormat::Millis, true)
}

// ---------------------------------------------------------------------------
// The listener

/// Binds `127.0.0.1` and nothing else. There is deliberately no parameter for
/// the address: a wide Retinue Web is not this feature, and a test proves the
/// bound address is loopback.
async fn bind_loopback(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    tokio::net::TcpListener::bind(("127.0.0.1", port)).await
}

/// The built main-window bundle: `RETINUE_WEB_DIR` when the shell sets it, else
/// a `web` folder beside `retinued.exe`. No build script embeds it (Smart App
/// Control refuses a fresh one), and a missing folder answers 404 cleanly.
fn bundle_folder() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("RETINUE_WEB_DIR").filter(|value| !value.is_empty()) {
        return Some(std::path::PathBuf::from(dir));
    }
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|parent| parent.join("web")))
}

/// Turns Retinue Web on. An occupied port is refused in plain words rather than
/// silently moved, because the sign-in link names the port.
pub async fn enable(st: &AppState, port: Option<u16>) -> Result<Value, DispatchError> {
    if st.web.is_enabled() {
        return Ok(st.web.status_value());
    }
    let port = port.unwrap_or_else(|| configured_port(st));
    let listener = bind_loopback(port).await.map_err(|error| {
        let message = if error.kind() == std::io::ErrorKind::AddrInUse {
            format!("Port {port} is already in use. Choose another port for Retinue Web, then try again.")
        } else {
            format!("Retinue Web could not listen on port {port}. {error}")
        };
        st.web.inner.lock().unwrap().error = Some(message.clone());
        derr("conflict", &message, StatusCode::CONFLICT)
    })?;
    let addr = listener
        .local_addr()
        .map_err(|_| derr("internal", "The Retinue Web listener could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    // Belt and braces: the bind is loopback by construction.
    if !addr.ip().is_loopback() {
        return Err(derr("internal", "The Retinue Web listener refused a non-loopback address.", StatusCode::INTERNAL_SERVER_ERROR));
    }
    let folder = bundle_folder();
    let page = Arc::new(crate::remote::web::StaticFiles::load(folder.clone().unwrap_or_default()));
    let bound = addr.port();
    let ctx = server::WebCtx {
        daemon: st.clone(),
        web: st.web.clone(),
        port: bound,
        hosts: [format!("127.0.0.1:{bound}"), format!("localhost:{bound}")],
        origins: [format!("http://127.0.0.1:{bound}"), format!("http://localhost:{bound}")],
        page,
    };
    let running = spawn_server(listener, ctx);
    {
        let mut inner = st.web.inner.lock().unwrap();
        inner.enabled = true;
        inner.configured_port = Some(port);
        inner.bound = Some(addr);
        inner.folder = folder;
        inner.error = None;
        inner.running = Some(running);
    }
    persist_setting(st, SETTING_ENABLED, json!(true));
    persist_setting(st, SETTING_PORT, json!(port));
    let _ = st.db.web_session_prune(&idle_cutoff(), &revoked_cutoff());
    crate::remote::audit(st, None, "web", "Retinue Web was turned on.").await;
    Ok(st.web.status_value())
}

/// Turns Retinue Web off and ends every sign-in. Paired Remote devices are not
/// touched: this is a different listener.
pub async fn disable(st: &AppState) -> Result<Value, DispatchError> {
    let running = {
        let mut inner = st.web.inner.lock().unwrap();
        inner.enabled = false;
        inner.bound = None;
        inner.error = None;
        inner.running.take()
    };
    st.web.close_all_sockets();
    if let Some(running) = running {
        stop_server(running).await;
    }
    st.web.signins.lock().unwrap().clear();
    if st.db.web_session_revoke_all(&now_rfc3339()).is_ok() {
        crate::remote::audit(st, None, "web", "Retinue Web was turned off and every browser signed out.").await;
    }
    persist_setting(st, SETTING_ENABLED, json!(false));
    Ok(st.web.status_value())
}

fn persist_setting(st: &AppState, key: &str, value: Value) {
    if let Ok(events) = st.db.set_setting(key, &value) {
        st.broadcast_persisted(events);
    }
}

fn configured_port(st: &AppState) -> u16 {
    st.db
        .settings()
        .ok()
        .and_then(|settings| settings.get(SETTING_PORT).and_then(Value::as_u64))
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or(DEFAULT_PORT)
}

fn spawn_server(listener: tokio::net::TcpListener, ctx: server::WebCtx) -> Running {
    let notify = Arc::new(Notify::new());
    let shutdown = notify.clone();
    let app = server::router(ctx);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move { shutdown.notified().await })
            .await;
    });
    Running { notify, handle }
}

async fn stop_server(running: Running) {
    running.notify.notify_one();
    let _ = running.handle.await;
}

/// Called once at startup: a listener the owner left on comes back, and a
/// failure (a port taken by something else) is a status the page explains, not
/// a crash.
pub async fn start_at_boot(st: &AppState) {
    let enabled = st.db.settings().ok().and_then(|settings| settings.get(SETTING_ENABLED).and_then(Value::as_bool)).unwrap_or(false);
    if !enabled {
        return;
    }
    if let Err(error) = enable(st, None).await {
        tracing::warn!(code = %error.1.code, "Retinue Web did not start");
    }
}

// ---------------------------------------------------------------------------
// The web.* RPCs

pub fn status(st: &AppState) -> Value {
    st.web.status_value()
}

/// `retinued web open`: the console of a headless host turns the listener on
/// when it is off, then mints one link.
pub async fn open_for_console(st: &AppState, port: Option<u16>) -> Result<Value, DispatchError> {
    if !st.web.is_enabled() {
        enable(st, port).await?;
    }
    rpc(st, "web.signinLink", &json!({})).await
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "web.status" => Ok(status(st)),
        "web.enable" => {
            let port = match p.get("port").and_then(Value::as_u64) {
                Some(port) => Some(valid_port(port)?),
                None => None,
            };
            enable(st, port).await
        }
        "web.disable" => disable(st).await,
        "web.setPort" => {
            if st.web.is_enabled() {
                return Err(derr("conflict", "Turn Retinue Web off before changing its port.", StatusCode::CONFLICT));
            }
            let port = valid_port(p["port"].as_u64().unwrap_or(0))?;
            persist_setting(st, SETTING_PORT, json!(port));
            st.web.inner.lock().unwrap().configured_port = Some(port);
            Ok(status(st))
        }
        // The one-time link. Nothing about it is logged, emitted or stored: the
        // credential lives in memory for five minutes and in the URL fragment.
        "web.signinLink" => {
            if !st.web.is_enabled() {
                return Err(derr("conflict", "Turn Retinue Web on first.", StatusCode::CONFLICT));
            }
            let Some(port) = st.web.bound_port() else {
                return Err(derr("conflict", "Retinue Web is not listening.", StatusCode::CONFLICT));
            };
            let credential = st.web.create_signin(SIGNIN_TTL);
            Ok(json!({
                "url": format!("http://127.0.0.1:{port}/#token={credential}"),
                "port": port,
                "expiresAt": (Utc::now() + chrono::Duration::from_std(SIGNIN_TTL).unwrap_or_default()).to_rfc3339_opts(SecondsFormat::Millis, true),
                "expiresInSecs": SIGNIN_TTL.as_secs(),
            }))
        }
        "web.sessions.list" => {
            let rows = st.db.web_session_list().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"sessions": rows}))
        }
        "web.sessions.revoke" => {
            let id = p["sessionId"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| {
                derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST)
            })?;
            let revoked = st
                .db
                .web_session_revoke(id, &now_rfc3339())
                .map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            if !revoked {
                return Err(derr("not_found", "That Retinue Web session has already ended.", StatusCode::NOT_FOUND));
            }
            st.web.close_session_sockets(id);
            crate::remote::audit(st, None, "web", "A Retinue Web session was signed out.").await;
            Ok(json!({"revoked": true}))
        }
        _ => Err(derr("unsupported", "method is not supported", StatusCode::NOT_FOUND)),
    }
}

fn valid_port(port: u64) -> Result<u16, DispatchError> {
    u16::try_from(port)
        .ok()
        .filter(|port| *port >= 1024)
        .ok_or_else(|| derr("invalid_argument", "The port must be a number between 1024 and 65535.", StatusCode::BAD_REQUEST))
}

/// The methods a **web session** may not call, and why. Everything else the
/// daemon answers is the owner's own reach at this machine, which is what a
/// browser on this machine signed in by its owner is. Two rules:
///
/// * a vault value is never rendered into a page (the daemon types values into
///   the browser or the linked computer instead), so `vault.reveal` and the
///   one-time code are refused; the rest of `vault.*` is titles and decisions;
/// * a grant of the owner's own computer cannot start in a tab, because its
///   floating stop pill cannot exist there. `owner_computer.*` is the family;
///   no other daemon method starts such a grant (`mcp.owner.*` is a bot tool,
///   not a daemon method, and `dispatch` does not answer it).
///
/// `web.*` and `console.*` are rebased on the same rule for a different reason:
/// a tab must not mint another link, list or revoke other sessions, or act as a
/// host's console.
pub fn session_refusal(method: &str) -> Option<&'static str> {
    if method == "vault.reveal" || method == "vault.totp" {
        return Some("A vault value is never shown in a browser tab. Use the desktop app for that.");
    }
    if method.starts_with("owner_computer.") {
        return Some("Control of your computer starts in the desktop app, where its stop pill exists.");
    }
    if method.starts_with("web.") {
        return Some("Retinue Web's sign-in links and sessions are managed in the desktop app.");
    }
    // Turning the Retinue MCP off stays possible from a tab; what outside sessions may do, and their
    // key, is chosen at the desktop (22 December 2026).
    if matches!(method, "external.enable" | "external.setFullAccess" | "external.setTier" | "external.rotate") {
        return Some("What outside sessions may do is chosen in the desktop app.");
    }
    if method.starts_with("console.") {
        return Some("The console belongs to a host's own terminal, not to Retinue Web.");
    }
    None
}
