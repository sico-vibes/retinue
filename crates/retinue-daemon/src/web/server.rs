//! Retinue Web's HTTP surface: the built main window, the sign-in route, the
//! daemon's RPC and its event socket, all on the listener's own loopback origin.
//!
//! Every request, static files included, carries the listener's own `Host`
//! (`127.0.0.1:<port>` or `localhost:<port>`). Where a browser sends `Origin` it
//! must be one of the same two origins, and on a state-changing method or the
//! socket upgrade it must be there. There are no CORS headers: another origin
//! gets nothing to read.

use super::{Auth, WebState, COOKIE_PREFIX, MAX_BODY_BYTES};
use crate::remote::web::StaticFiles;
use crate::AppState;
use axum::{
    body::Bytes,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Request, State,
    },
    http::{header, HeaderMap, HeaderValue, Method, StatusCode, Uri},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use chrono::Utc;
use futures_util::StreamExt;
use retinue_protocol::{RpcRequest, RpcResponse, PROTOCOL_VERSION};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// How long a socket may wait for its first cursor message, as on the daemon's
/// own socket.
const FIRST_MESSAGE_TIMEOUT: Duration = Duration::from_secs(30);
const REPLAY_BATCH: usize = 1000;
/// A body larger than this is refused before it is read into memory.
const HARD_BODY_LIMIT: usize = 1024 * 1024;
/// `/web/signin` carries one short credential and nothing else.
const SIGNIN_BODY_LIMIT: usize = 4096;

/// What the router needs: the daemon, the web state, the listener's own port and
/// origins, and the static bundle.
#[derive(Clone)]
pub struct WebCtx {
    pub daemon: AppState,
    pub web: Arc<WebState>,
    pub port: u16,
    pub hosts: [String; 2],
    pub origins: [String; 2],
    pub page: Arc<StaticFiles>,
}

pub fn router(ctx: WebCtx) -> Router {
    Router::new()
        .route("/web/signin", post(signin_post))
        .route("/web/me", get(me_get))
        .route("/web/signout", post(signout_post))
        .route("/v1/rpc", post(rpc_post))
        .route("/v1/events", get(events_get))
        .fallback(static_file)
        .layer(axum::extract::DefaultBodyLimit::max(HARD_BODY_LIMIT))
        .layer(middleware::from_fn_with_state(ctx.clone(), security_headers))
        .layer(middleware::from_fn_with_state(ctx.clone(), same_origin))
        .with_state(ctx)
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    headers
        .get(header::UPGRADE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

fn header_text(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

/// The loopback-origin rule, on every request, before anything is served.
async fn same_origin(State(ctx): State<WebCtx>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    // DNS rebinding: a page on `attacker.example` that resolves to 127.0.0.1
    // still sends its own `Host`. Only this listener's own two names are taken.
    let host_ok = header_text(headers, header::HOST).is_some_and(|host| ctx.hosts.iter().any(|accepted| host.eq_ignore_ascii_case(accepted)));
    if !host_ok {
        return refused();
    }
    let websocket = is_websocket_upgrade(headers);
    let safe = matches!(*request.method(), Method::GET | Method::HEAD) && !websocket;
    let origin = header_text(headers, header::ORIGIN);
    let origin_ok = origin.is_some_and(|origin| ctx.origins.iter().any(|accepted| origin.eq_ignore_ascii_case(accepted)));
    let cross_site = header_text(headers, header::HeaderName::from_static("sec-fetch-site"))
        .is_some_and(|site| site.eq_ignore_ascii_case("cross-site") || site.eq_ignore_ascii_case("same-site"));
    // A same-origin GET is allowed to omit `Origin` (browsers do). A present
    // one must match, and a state-changing method or the socket upgrade always
    // carries one.
    let refuse_request = if safe { (origin.is_some() && !origin_ok) || cross_site } else { !origin_ok || cross_site };
    if refuse_request {
        return refused();
    }
    next.run(request).await
}

fn refused() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "This request did not come from Retinue Web on this computer.",
    )
        .into_response()
}

fn rate_limited() -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        axum::Json(json!({"v": PROTOCOL_VERSION, "ok": false, "error": {"code": "rate_limited", "message": "Too many requests; try again in a moment."}})),
    )
        .into_response()
}

/// CSP, `nosniff`, no referrer. `connect-src` names the listener's own
/// WebSocket explicitly, because a browser reads `'self'` conservatively for
/// `ws:`.
async fn security_headers(State(ctx): State<WebCtx>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    let mut response = next.run(request).await;
    let websocket = format!("ws://127.0.0.1:{} ws://localhost:{}", ctx.port, ctx.port);
    let csp = format!(
        "default-src 'self'; img-src 'self' data: blob:; connect-src 'self' {websocket}; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'self'"
    );
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if path.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "no-cache" }),
    );
    response
}

// ---------------------------------------------------------------------------
// Signing in

/// The cookie is named for the port so a development daemon and the installed
/// app cannot overwrite each other's session. `Secure` is added only when the
/// request arrived over HTTPS; this listener is plain loopback, so that is the
/// one line that changes if TLS is ever added (design §3.3).
fn cookie_for(port: u16, token: &str) -> String {
    format!("{}{}={token}; HttpOnly; SameSite=Strict; Path=/", COOKIE_PREFIX, port)
}

fn cleared_cookie(port: u16) -> String {
    format!("{}{}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0", COOKIE_PREFIX, port)
}

fn with_cookie(mut response: Response, cookie: String) -> Response {
    if let Ok(value) = HeaderValue::from_str(&cookie) {
        response.headers_mut().append(header::SET_COOKIE, value);
    }
    response
}

/// `POST /web/signin` with `{token}`: the page posts the fragment it read once,
/// and gets the session cookie. Single use, five minutes, rate limited.
async fn signin_post(State(ctx): State<WebCtx>, headers: HeaderMap, body: Bytes) -> Response {
    if !ctx.web.allow("signin") {
        return rate_limited();
    }
    if body.len() > SIGNIN_BODY_LIMIT {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            axum::Json(json!({"v": PROTOCOL_VERSION, "ok": false, "error": {"code": "payload_too_large", "message": "That request was too large."}})),
        )
            .into_response();
    }
    let Ok(input) = serde_json::from_slice::<Value>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({"v": PROTOCOL_VERSION, "ok": false, "error": {"code": "invalid_argument", "message": "The sign-in request could not be read."}})),
        )
            .into_response();
    };
    let Some(credential) = input["token"].as_str().map(str::trim).filter(|token| !token.is_empty()) else {
        return unauthorized("missing_token", "The sign-in link is not complete.");
    };
    let name = super::browser_name(&headers);
    match super::sign_in(&ctx.daemon, credential, &name).await {
        Ok((row, token)) => {
            let response = (
                StatusCode::OK,
                axum::Json(json!({"v": PROTOCOL_VERSION, "ok": true, "session": super::public_session(&row)})),
            )
                .into_response();
            with_cookie(response, cookie_for(ctx.port, &token))
        }
        Err(error) => (
            error.0,
            axum::Json(json!({"v": PROTOCOL_VERSION, "ok": false, "error": error.1})),
        )
            .into_response(),
    }
}

fn unauthorized(code: &str, message: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({"v": PROTOCOL_VERSION, "ok": false, "error": {"code": code, "message": message}})),
    )
        .into_response()
}

/// A non-live cookie, in the gateway's words: a revoked session says
/// `device_revoked` so the page shows the sign-in-again screen.
fn not_signed_in(auth: Auth) -> Response {
    match auth {
        Auth::Revoked => unauthorized("device_revoked", "This browsing session was signed out. Ask Retinue for a new sign-in link."),
        _ => unauthorized("unauthorized", "Sign in to Retinue Web first."),
    }
}

/// `GET /web/me`: what the page asks on load. Always tells it whether the
/// cookie is live, so it can show its own sign-in screen.
async fn me_get(State(ctx): State<WebCtx>, headers: HeaderMap) -> Response {
    match super::authenticate(&ctx.daemon, &headers, ctx.port) {
        Auth::Live(row) => (
            StatusCode::OK,
            [(header::CACHE_CONTROL, "no-store")],
            axum::Json(json!({"v": PROTOCOL_VERSION, "signedIn": true, "session": super::public_session(&row)})),
        )
            .into_response(),
        auth => not_signed_in(auth),
    }
}

/// `POST /web/signout`: end this browser's session and clear its cookie.
async fn signout_post(State(ctx): State<WebCtx>, headers: HeaderMap) -> Response {
    if let Auth::Live(row) = super::authenticate(&ctx.daemon, &headers, ctx.port) {
        let id = row["id"].as_str().unwrap_or("");
        if ctx.daemon.db.web_session_revoke(id, &super::now_rfc3339()).unwrap_or(false) {
            ctx.web.close_session_sockets(id);
            crate::remote::audit(&ctx.daemon, None, "web", "A browser signed out of Retinue Web.").await;
        }
    }
    let response = (StatusCode::OK, axum::Json(json!({"v": PROTOCOL_VERSION, "signedOut": true}))).into_response();
    with_cookie(response, cleared_cookie(ctx.port))
}

// ---------------------------------------------------------------------------
// The daemon API

fn envelope(status: StatusCode, id: String, reply: Result<Value, crate::DispatchError>) -> Response {
    match reply {
        Ok(result) => (
            status,
            axum::Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: true, result: Some(result), error: None }),
        )
            .into_response(),
        Err((status, error)) => (
            status,
            axum::Json(RpcResponse { v: PROTOCOL_VERSION, id, ok: false, result: None, error: Some(error) }),
        )
            .into_response(),
    }
}

/// `POST /v1/rpc`: the daemon's own envelope, the page's cookie instead of the
/// capability. `dispatch()` is called in process, like the Remote gateway.
async fn rpc_post(State(ctx): State<WebCtx>, headers: HeaderMap, body: Bytes) -> Response {
    let auth = super::authenticate(&ctx.daemon, &headers, ctx.port);
    if !matches!(&auth, Auth::Live(_)) {
        return not_signed_in(auth);
    }
    if body.len() > MAX_BODY_BYTES {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            axum::Json(json!({"v": PROTOCOL_VERSION, "id": "", "ok": false, "error": {"code": "payload_too_large", "message": "That request was too large."}})),
        )
            .into_response();
    }
    let Ok(request) = serde_json::from_slice::<RpcRequest>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({"v": PROTOCOL_VERSION, "id": "", "ok": false, "error": {"code": "invalid_argument", "message": "The request could not be read."}})),
        )
            .into_response();
    };
    if request.v != PROTOCOL_VERSION {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({"v": PROTOCOL_VERSION, "id": request.id, "ok": false, "error": {"code": "unsupported", "message": "protocol version mismatch"}})),
        )
            .into_response();
    }
    if let Some(message) = super::session_refusal(&request.method) {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(json!({"v": PROTOCOL_VERSION, "id": request.id, "ok": false, "error": {"code": "forbidden_web", "message": message}})),
        )
            .into_response();
    }
    // The window's first request is the signal that start-up work it does not
    // need may run (21 November 2026), and this is the same window.
    if matches!(request.method.as_str(), "app.snapshot" | "session.get" | "settings.get") {
        ctx.daemon.first_request.note();
    }
    let id = request.id.clone();
    let reply = crate::router::dispatch_as(
        crate::router::DispatchOrigin::Web,
        &ctx.daemon,
        &request.method,
        request.params,
    )
    .await;
    envelope(StatusCode::OK, id, reply)
}

struct SocketGuard {
    web: Arc<WebState>,
    session_id: String,
    socket_id: u64,
}

impl Drop for SocketGuard {
    fn drop(&mut self) {
        self.web.forget_socket(&self.session_id, self.socket_id);
    }
}

fn kicked(kick: &mut tokio::sync::mpsc::Receiver<()>) -> bool {
    matches!(
        kick.try_recv(),
        Ok(()) | Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
    )
}

/// `GET /v1/events`: the full event stream, as the window gets it. No redaction:
/// this is the owner's own browser on the owner's own computer.
async fn events_get(State(ctx): State<WebCtx>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let session_id = match super::authenticate(&ctx.daemon, &headers, ctx.port) {
        Auth::Live(row) => row["id"].as_str().unwrap_or("").to_owned(),
        auth => return not_signed_in(auth),
    };
    let (kick_tx, kick_rx) = tokio::sync::mpsc::channel::<()>(1);
    let socket_id = ctx.web.register_socket(&session_id, kick_tx);
    let web = ctx.web.clone();
    let daemon = ctx.daemon.clone();
    upgrade
        .on_upgrade(move |socket| events_loop(socket, daemon, web, session_id, socket_id, kick_rx))
        .into_response()
}

async fn events_loop(
    mut socket: WebSocket,
    daemon: AppState,
    web: Arc<WebState>,
    session_id: String,
    socket_id: u64,
    mut kick: tokio::sync::mpsc::Receiver<()>,
) {
    let _guard = SocketGuard { web, session_id, socket_id };
    let mut live = daemon.events.subscribe();
    let first = tokio::select! {
        _ = kick.recv() => {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
        res = tokio::time::timeout(FIRST_MESSAGE_TIMEOUT, socket.next()) => {
            let Ok(Some(Ok(Message::Text(first)))) = res else {
                return;
            };
            first
        }
    };
    let Ok(cursor) = serde_json::from_str::<Value>(&first) else {
        return;
    };
    let mut after = cursor["afterSequence"].as_u64().unwrap_or(0);
    loop {
        if kicked(&mut kick) {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
        let batch = daemon.db.replay_events(after, REPLAY_BATCH).unwrap_or_default();
        let count = batch.len();
        for mut event in batch {
            if kicked(&mut kick) {
                let _ = socket.send(Message::Close(None)).await;
                return;
            }
            if event["replayAvailable"] == false {
                let _ = send_json(&mut socket, replay_gap(&event)).await;
                return;
            }
            let sequence = event["sequence"].as_u64().unwrap_or(0);
            if sequence > after {
                crate::filter_replayed_runtime_roster(&mut event);
                if !send_json(&mut socket, event).await {
                    return;
                }
                after = sequence;
            }
        }
        if count < REPLAY_BATCH {
            break;
        }
    }
    if kicked(&mut kick) {
        let _ = socket.send(Message::Close(None)).await;
        return;
    }
    let complete = json!({
        "v": 1,
        "eventId": format!("replay-complete-{after}"),
        "sequence": after,
        "timestamp": Utc::now().to_rfc3339(),
        "type": "events.replay.complete",
        "payload": {"throughSequence": after},
    });
    if !send_json(&mut socket, complete).await {
        return;
    }
    // 28 November 2026 (Lane W): terminal frames ride the same socket on their
    // own channel, exactly as on the daemon's own listener. They are live only:
    // sending one never moves `after`, and a lagged tab is sent one gap per
    // terminal so it can ask for `terminal.state` instead of losing its socket.
    let mut frames = daemon.terminal.subscribe();
    let mut heartbeat = crate::heartbeat_timer();
    loop {
        tokio::select! {
            _ = heartbeat.tick() => if !send_json(&mut socket, crate::heartbeat_event(after)).await { break },
            _ = kick.recv() => {
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
            item = live.recv() => match item {
                Ok(event) if event.sequence > after => {
                    let value = serde_json::to_value(&event).unwrap_or(Value::Null);
                    if !send_json(&mut socket, value).await {
                        break;
                    }
                    after = event.sequence;
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let _ = send_json(&mut socket, replay_gap(&json!({"replayAvailable": false}))).await;
                    break;
                }
                Err(_) => break,
            },
            frame = frames.recv() => match frame {
                Ok(frame) => {
                    let value = serde_json::to_value(&frame).unwrap_or(Value::Null);
                    if !send_json(&mut socket, value).await {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    for gap in daemon.terminal.gap_frames() {
                        let value = serde_json::to_value(&gap).unwrap_or(Value::Null);
                        if !send_json(&mut socket, value).await {
                            return;
                        }
                    }
                }
                Err(_) => break,
            },
            message = socket.next() => match message {
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(_)) => break,
                _ => {}
            },
        }
    }
}

fn replay_gap(payload: &Value) -> Value {
    json!({
        "v": 1,
        "eventId": "gap",
        "sequence": 0,
        "timestamp": Utc::now().to_rfc3339(),
        "type": "replay.gap",
        "payload": payload,
    })
}

async fn send_json(socket: &mut WebSocket, value: Value) -> bool {
    socket.send(Message::Text(value.to_string().into())).await.is_ok()
}

// ---------------------------------------------------------------------------
// The built page

async fn static_file(State(ctx): State<WebCtx>, uri: Uri) -> Response {
    if !ctx.web.allow("static") {
        return rate_limited();
    }
    let path = uri.path();
    if ctx.page.is_empty() {
        if path == "/" || path == "/index.html" {
            return (
                StatusCode::NOT_FOUND,
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Retinue Web</title></head><body style=\"font-family:system-ui,sans-serif;margin:2rem;line-height:1.5\"><h1>Retinue Web is not installed</h1><p>This computer is serving Retinue Web, but its web app files are not on disk. Install the packaged build, then reload this page.</p></body></html>",
            )
                .into_response();
        }
        return not_found();
    }
    let Some(file) = ctx.page.get(path) else {
        // A folder with files but no entry page has no `/` key.
        if path == "/" {
            return (StatusCode::NOT_FOUND, "Retinue Web has no entry page.").into_response();
        }
        return not_found();
    };
    match std::fs::read(file) {
        Ok(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, crate::remote::web::content_type_of(&file.to_string_lossy()))],
            bytes,
        )
            .into_response(),
        Err(_) => not_found(),
    }
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/plain; charset=utf-8")], "Not found").into_response()
}
