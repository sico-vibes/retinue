//! Retinue Web tests (28 November 2026).
//!
//! These drive the real listener on an ephemeral loopback port, so the router,
//! the middleware and the checks are exercised the way a browser exercises them.
//! No test writes into the owner's data folder (`TestEnv`), and none reads the
//! owner's environment.

use super::*;
use crate::remote::web::StaticFiles;
use axum::http::StatusCode;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

struct Harness {
    /// Keeps the test's own data folder and a quiet environment for its life.
    _env: crate::test_env::TestEnv,
    st: AppState,
    port: u16,
    client: reqwest::Client,
}

async fn harness(bundle: Option<PathBuf>) -> Harness {
    let env = crate::test_env::TestEnv::new("web");
    let (st, _rx) = env.state();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("an ephemeral loopback port");
    let port = listener.local_addr().expect("a bound address").port();
    let ctx = server::WebCtx {
        daemon: st.clone(),
        web: st.web.clone(),
        port,
        hosts: [format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        origins: [format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")],
        page: Arc::new(StaticFiles::load(bundle.unwrap_or_default())),
    };
    let app = server::router(ctx);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Harness { _env: env, st, port, client: reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap() }
}

impl Harness {
    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn credential(&self) -> String {
        self.st.web.create_signin(SIGNIN_TTL)
    }

    /// Sign a browser in the way the page does, and return the `Cookie` header.
    async fn sign_in(&self) -> String {
        let response = self
            .client
            .post(self.url("/web/signin"))
            .header("Origin", self.origin())
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0) Chrome/142.0 Safari/537.36")
            .json(&json!({"token": self.credential()}))
            .send()
            .await
            .expect("the sign-in request");
        assert_eq!(response.status(), StatusCode::OK);
        let cookies = response.headers().get_all("set-cookie");
        let cookie = cookies.iter().next().expect("a session cookie").to_str().unwrap().to_string();
        assert!(cookie.starts_with(&format!("{COOKIE_PREFIX}{}=", self.port)), "{cookie}");
        assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"), "{cookie}");
        cookie.split(';').next().unwrap().to_string()
    }

    async fn rpc(&self, cookie: Option<&str>, method: &str, params: Value) -> (StatusCode, Value) {
        let mut request = self
            .client
            .post(self.url("/v1/rpc"))
            .header("Origin", self.origin())
            .header("Content-Type", "application/json");
        if let Some(cookie) = cookie {
            request = request.header("Cookie", cookie);
        }
        let response = request
            .json(&json!({"v": 1, "id": "req_web", "method": method, "params": params}))
            .send()
            .await
            .expect("the RPC request");
        let status = response.status();
        let body: Value = response.json().await.expect("an RPC reply");
        (status, body)
    }
}

/// One raw HTTP request with a `Host` header we choose, then the whole reply as
/// text. Used where a browser-like client would overwrite the header.
async fn raw(port: u16, request: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.expect("a loopback connection");
    stream.write_all(request.as_bytes()).await.expect("the request");
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).await.expect("the reply");
    String::from_utf8_lossy(&reply).to_string()
}

// ---------------------------------------------------------------------------
// Sign-in

#[test]
fn a_sign_in_credential_works_once_and_expires() {
    let state = WebState::default();
    let credential = state.create_signin(SIGNIN_TTL);
    assert!(state.take_signin(&credential), "an unused, unexpired credential works");
    assert!(!state.take_signin(&credential), "the same credential never works twice");
    let expired = state.create_signin(Duration::ZERO);
    assert!(!state.take_signin(&expired), "an expired credential is refused");
    assert!(!state.take_signin(&"x".repeat(20)), "a short guess is refused before any lookup");
}

#[tokio::test]
async fn the_link_carries_its_credential_in_the_fragment_and_signs_a_browser_in() {
    let env = crate::test_env::TestEnv::new("web-link");
    let (st, _rx) = env.state();
    let status = super::enable(&st, Some(0)).await.expect("the listener starts");
    let port = st.web.bound_port().expect("a bound port");
    assert!(status["url"].as_str().unwrap().starts_with("http://127.0.0.1:"));
    let link = super::rpc(&st, "web.signinLink", &json!({})).await.expect("a link");
    let url = link["url"].as_str().unwrap();
    assert!(url.contains("/#token="), "the credential is in the fragment, never a query: {url}");
    assert!(!url.contains("?token="), "{url}");
    let credential = url.split("#token=").nth(1).unwrap();

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let origin = format!("http://127.0.0.1:{port}");
    let response = client
        .post(format!("{origin}/web/signin"))
        .header("Origin", &origin)
        .json(&json!({"token": credential}))
        .send()
        .await
        .expect("the sign-in request");
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .next()
        .expect("a session cookie")
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let me = client
        .get(format!("{origin}/web/me"))
        .header("Cookie", &cookie)
        .send()
        .await
        .expect("the session read");
    assert_eq!(me.status(), StatusCode::OK);
    let body: Value = me.json().await.unwrap();
    assert_eq!(body["signedIn"], json!(true));
    assert_eq!(body["session"]["name"], "A browser", "a client with no User-Agent gets the plain name");
    // The same credential is gone.
    let again = client
        .post(format!("{origin}/web/signin"))
        .header("Origin", &origin)
        .json(&json!({"token": credential}))
        .send()
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::UNAUTHORIZED, "single use");
    super::disable(&st).await.unwrap();
}

// ---------------------------------------------------------------------------
// The checks on every request

#[tokio::test]
async fn a_cookie_is_required_for_the_daemon_api() {
    let harness = harness(None).await;
    let (status, body) = harness.rpc(None, "settings.get", json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
    let me = harness.client.get(harness.url("/web/me")).header("Origin", harness.origin()).send().await.unwrap();
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);

    let cookie = harness.sign_in().await;
    let (status, body) = harness.rpc(Some(&cookie), "settings.get", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["ok"].as_bool().unwrap(), "{body}");
    assert_ne!(body["result"]["web.enabled"], true, "Retinue Web is off by default");
}

#[tokio::test]
async fn a_foreign_host_or_origin_is_refused() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;

    // Another site's POST: the Origin names somewhere else.
    let response = harness
        .client
        .post(harness.url("/web/signin"))
        .header("Origin", "https://attacker.example")
        .json(&json!({"token": harness.credential()}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = harness
        .client
        .post(harness.url("/v1/rpc"))
        .header("Origin", "https://attacker.example")
        .header("Cookie", &cookie)
        .json(&json!({"v": 1, "id": "x", "method": "settings.get", "params": {}}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // DNS rebinding: a name of the attacker's resolving to 127.0.0.1 still sends
    // its own Host, and every route checks it, the page included.
    let reply = raw(
        harness.port,
        &format!("GET / HTTP/1.1\r\nHost: attacker.example:{}\r\nConnection: close\r\n\r\n", harness.port),
    )
    .await;
    assert!(reply.starts_with("HTTP/1.1 403"), "{reply}");
    // The listener's own two names are accepted.
    let reply = raw(
        harness.port,
        &format!("GET / HTTP/1.1\r\nHost: localhost:{}\r\nConnection: close\r\n\r\n", harness.port),
    )
    .await;
    assert!(!reply.starts_with("HTTP/1.1 403"), "localhost is the same listener: {reply}");
}

#[tokio::test]
async fn a_revoked_session_is_refused_with_device_revoked() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;
    let (status, list) = harness.rpc(Some(&cookie), "web.sessions.list", json!({})).await;
    // `web.*` is refused to a page, so the desktop's own call lists it.
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(list["error"]["code"], "forbidden_web");
    let sessions = crate::dispatch(&harness.st, "web.sessions.list", json!({})).await.unwrap();
    let id = sessions["sessions"][0]["id"].as_str().unwrap().to_string();
    crate::dispatch(&harness.st, "web.sessions.revoke", json!({"sessionId": id})).await.unwrap();

    let me = harness
        .client
        .get(harness.url("/web/me"))
        .header("Origin", harness.origin())
        .header("Cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    let body: Value = me.json().await.unwrap();
    assert_eq!(body["error"]["code"], "device_revoked");
    let (status, body) = harness.rpc(Some(&cookie), "settings.get", json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "device_revoked");
}

#[tokio::test]
async fn the_capability_never_appears_in_a_reply() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;
    let response = harness
        .client
        .post(harness.url("/v1/rpc"))
        .header("Origin", harness.origin())
        .header("Cookie", &cookie)
        .json(&json!({"v": 1, "id": "cap", "method": "settings.get", "params": {}}))
        .send()
        .await
        .unwrap();
    let text = response.text().await.unwrap();
    let capability = harness.st.token.as_str();
    assert!(!text.contains(capability), "the page is never handed the capability");
    assert!(!text.contains("test-only"), "{text}");
}

// ---------------------------------------------------------------------------
// What a web session may call

#[test]
fn a_vault_value_and_an_owner_computer_grant_are_out_of_a_tabs_reach() {
    for refused in ["vault.reveal", "vault.totp", "owner_computer.stop", "web.signinLink", "console.status", "external.enable", "external.setFullAccess", "external.setTier", "external.rotate"] {
        assert!(session_refusal(refused).is_some(), "{refused} must be refused to a web session");
    }
    for allowed in ["vault.list", "vault.use.answer", "settings.get", "session.prompt", "computer.status", "app.snapshot", "external.status", "external.disable"] {
        assert!(session_refusal(allowed).is_none(), "{allowed} is the owner's own reach");
    }
}

#[tokio::test]
async fn a_web_session_calls_the_desktop_reach_but_not_the_refused_families() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;
    let (status, body) = harness.rpc(Some(&cookie), "vault.reveal", json!({"itemId": "x", "field": "password"})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "forbidden_web");
    let (status, _) = harness.rpc(Some(&cookie), "owner_computer.stop", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = harness.rpc(Some(&cookie), "web.signinLink", json!({})).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = harness.rpc(Some(&cookie), "settings.get", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

// ---------------------------------------------------------------------------
// The terminal in a tab (Lane W, 28 November 2026)

#[tokio::test]
async fn a_terminal_frame_reaches_a_signed_in_tab_and_never_a_device() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;

    // The six methods pass through the tab's own `/v1/rpc`: `session_refusal`
    // does not block them, because a shell on this machine is the owner's reach.
    for method in ["terminal.list", "terminal.open", "terminal.state", "terminal.write", "terminal.resize", "terminal.close"] {
        assert!(session_refusal(method).is_none(), "{method} is a signed-in tab's own reach at this machine");
    }
    let (status, body) = harness.rpc(Some(&cookie), "terminal.list", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["ok"].as_bool().unwrap(), "{body}");

    // The tab's event socket carries the four live frame types.
    let mut request = format!("ws://127.0.0.1:{}/v1/events", harness.port).into_client_request().expect("a websocket request");
    request.headers_mut().insert("cookie", cookie.parse().unwrap());
    request.headers_mut().insert("origin", harness.origin().parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.expect("the tab's socket upgrade");
    socket.send(Message::Text(json!({"v":1,"afterSequence":0}).to_string().into())).await.unwrap();
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .expect("a replay frame arrives")
            .expect("the socket stays open")
            .expect("a readable frame");
        if let Message::Text(text) = message {
            let frame: Value = serde_json::from_str(&text).expect("a JSON frame");
            if frame["type"] == "events.replay.complete" {
                break;
            }
        }
    }

    harness.st.terminal.send_test_frame("terminal.output", json!({"id": "term-9", "seq": 1, "data": "hi"}));
    let frame = loop {
        let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .expect("the terminal frame arrives")
            .expect("the socket stays open")
            .expect("a readable frame");
        if let Message::Text(text) = message {
            let frame: Value = serde_json::from_str(&text).expect("a JSON frame");
            if frame["type"] == "terminal.output" {
                break frame;
            }
        }
    };
    assert_eq!(frame["live"], true, "a terminal frame is live only: {frame}");
    assert_eq!(frame["payload"]["id"], "term-9");
    assert_eq!(frame["payload"]["data"], "hi");
    assert!(frame["sequence"].as_u64().is_some(), "the envelope keeps a sequence field: {frame}");

    // The Remote device socket subscribes only to `daemon.events`, and the policy
    // drops every terminal type whatever the device's kind. Neither is bypassed
    // by the web listener that relays the same daemon.
    for kind in ["phone", "tablet", "browser", "machine"] {
        assert_eq!(crate::remote::policy::redact_event_for(&frame, kind), None, "{kind} must never be sent a terminal frame");
    }

    let _ = socket.close(None).await;
}

// ---------------------------------------------------------------------------
// The listener

#[tokio::test]
async fn the_listener_binds_loopback_only_and_refuses_a_taken_port() {
    let addr = super::bind_loopback(0).await.expect("an ephemeral port").local_addr().unwrap();
    assert!(addr.ip().is_loopback(), "Retinue Web never binds wide: {addr}");

    let env = crate::test_env::TestEnv::new("web-bind");
    let (st, _rx) = env.state();
    let status = super::enable(&st, Some(0)).await.expect("the listener starts");
    assert!(status["enabled"].as_bool().unwrap());
    assert!(status["url"].as_str().unwrap().starts_with("http://127.0.0.1:"), "{}", status["url"]);
    super::disable(&st).await.unwrap();
    assert!(!st.web.is_enabled());

    // A port something else holds is a clear refusal, not a silent move: the
    // sign-in link names the port.
    let holder = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let taken = holder.local_addr().unwrap().port();
    let env2 = crate::test_env::TestEnv::new("web-taken");
    let (st2, _rx2) = env2.state();
    let (status, error) = super::enable(&st2, Some(taken)).await.expect_err("a taken port");
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(error.message.contains("already in use"), "{}", error.message);
}

// ---------------------------------------------------------------------------
// The bundle

#[tokio::test]
async fn a_missing_bundle_answers_404_cleanly() {
    let harness = harness(None).await;
    let response = harness.client.get(harness.url("/")).header("Origin", harness.origin()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let response = harness.client.get(harness.url("/assets/app.js")).header("Origin", harness.origin()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_bundle_is_served_with_the_stated_cache_rules() {
    let root = std::env::temp_dir().join(format!("retinue-web-bundle-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("index.html"), "<!doctype html><title>Retinue</title>").unwrap();
    std::fs::write(root.join("assets/app-AbC123.js"), "console.log('retinue')").unwrap();
    let harness = harness(Some(root.clone())).await;

    let response = harness.client.get(harness.url("/")).header("Origin", harness.origin()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-cache");
    assert!(response.text().await.unwrap().contains("Retinue"));

    let response = harness.client.get(harness.url("/assets/app-AbC123.js")).header("Origin", harness.origin()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["content-type"], "text/javascript; charset=utf-8");
    assert_eq!(response.headers()["cache-control"], "public, max-age=31536000, immutable");
    // Traversal is not a key.
    let response = harness.client.get(harness.url("/../Cargo.toml")).header("Origin", harness.origin()).send().await.unwrap();
    assert_ne!(response.status(), StatusCode::OK);
    let _ = std::fs::remove_dir_all(root);
}

// ---------------------------------------------------------------------------
// B-03: Revoked, signed-out and disabled sessions close live sockets at once

async fn open_events_socket(
    port: u16,
    origin: &str,
    cookie: &str,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let mut request = format!("ws://127.0.0.1:{port}/v1/events")
        .into_client_request()
        .expect("a websocket request");
    request.headers_mut().insert("cookie", cookie.parse().unwrap());
    request.headers_mut().insert("origin", origin.parse().unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(request).await.expect("socket upgrade");
    socket
        .send(Message::Text(json!({"v": 1, "afterSequence": 0}).to_string().into()))
        .await
        .unwrap();
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
            .await
            .expect("replay frame")
            .expect("socket open")
            .expect("readable frame");
        if let Message::Text(text) = message {
            let frame: Value = serde_json::from_str(&text).expect("json frame");
            if frame["type"] == "events.replay.complete" {
                break;
            }
        }
    }
    socket
}

async fn assert_socket_closes(
    socket: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let next = tokio::time::timeout(remaining, socket.next())
            .await
            .expect("revoked socket should close promptly");
        match next {
            None | Some(Ok(Message::Close(_))) | Some(Err(_)) => return,
            Some(Ok(_)) => continue,
        }
    }
}

#[tokio::test]
async fn revoking_or_signing_out_a_web_session_closes_its_live_event_sockets_immediately() {
    let harness = harness(None).await;
    let cookie_a = harness.sign_in().await;
    let cookie_b = harness.sign_in().await;

    // Two tabs on session A, one tab on session B.
    let mut tab_a1 = open_events_socket(harness.port, &harness.origin(), &cookie_a).await;
    let mut tab_a2 = open_events_socket(harness.port, &harness.origin(), &cookie_a).await;
    let mut tab_b = open_events_socket(harness.port, &harness.origin(), &cookie_b).await;

    let me_a: Value = harness
        .client
        .get(harness.url("/web/me"))
        .header("Cookie", &cookie_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id_a = me_a["session"]["id"].as_str().unwrap().to_owned();

    // Revoking session A closes both of its tabs immediately.
    crate::dispatch(&harness.st, "web.sessions.revoke", json!({"sessionId": id_a}))
        .await
        .unwrap();
    assert_socket_closes(&mut tab_a1).await;
    assert_socket_closes(&mut tab_a2).await;

    // Session B stays live and receives new events.
    harness.st.terminal.send_test_frame("terminal.output", json!({"id": "term-b", "seq": 1, "data": "ok"}));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let frame = tokio::time::timeout(remaining, tab_b.next())
            .await
            .expect("session B stays open and receives terminal frame")
            .expect("frame")
            .expect("ok");
        if let Message::Text(text) = frame {
            if text.contains("term-b") {
                break;
            }
        }
    }

    // POST /web/signout closes session B's socket immediately.
    let signout = harness
        .client
        .post(harness.url("/web/signout"))
        .header("Origin", harness.origin())
        .header("Cookie", &cookie_b)
        .send()
        .await
        .unwrap();
    assert_eq!(signout.status(), StatusCode::OK);
    assert_socket_closes(&mut tab_b).await;
}

#[tokio::test]
async fn disabling_retinue_web_closes_live_event_sockets_without_stalling() {
    let env = crate::test_env::TestEnv::new("web-disable-ws");
    let (st, _rx) = env.state();
    super::enable(&st, Some(0)).await.expect("enable");
    let port = st.web.bound_port().expect("port");
    let origin = format!("http://127.0.0.1:{port}");
    let cred = st.web.create_signin(SIGNIN_TTL);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let signin = client
        .post(format!("{origin}/web/signin"))
        .header("Origin", &origin)
        .json(&json!({"token": cred}))
        .send()
        .await
        .unwrap();
    let cookie = signin
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    let mut socket = open_events_socket(port, &origin, &cookie).await;
    tokio::time::timeout(Duration::from_secs(5), super::disable(&st))
        .await
        .expect("disable must not stall on open websockets")
        .expect("disable ok");
    assert_socket_closes(&mut socket).await;
}

// ---------------------------------------------------------------------------
// B-02: Retinue Web cannot approve owner_computer or connector cards

#[tokio::test]
async fn a_web_session_cannot_reply_to_owner_computer_or_connector_cards() {
    let harness = harness(None).await;
    let cookie = harness.sign_in().await;
    harness.st.db.create_session("web-fence", "rt-test", "codex", ".", "Chat").unwrap();
    harness
        .st
        .db
        .insert_permission(
            "owner-card",
            "web-fence",
            "owner:owner-card",
            "Control computer",
            Some("Read Notepad."),
            &["allow".into(), "deny".into()],
            &json!({}),
            &json!({"kind": "owner_computer", "rememberable": false}),
        )
        .unwrap();
    harness
        .st
        .db
        .insert_permission(
            "conn-card",
            "web-fence",
            "connector:c1:post",
            "Slack: post",
            Some("Post message"),
            &["allow_once".into(), "deny".into()],
            &json!({}),
            &json!({"kind": "connector", "rememberable": true}),
        )
        .unwrap();

    for (id, choice) in [("owner-card", "allow"), ("conn-card", "allow_once")] {
        let (status, body) = harness
            .rpc(Some(&cookie), "permission.reply", json!({"permissionId": id, "choice": choice}))
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{id}: {body}");
        assert_eq!(body["error"]["code"], "forbidden_web", "{id}: {body}");
        assert_eq!(
            harness.st.db.permission_status(id).unwrap().as_deref(),
            Some("pending"),
            "{id} must stay pending for the desktop app"
        );
    }
}
