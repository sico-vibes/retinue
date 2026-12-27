//! The outbound task-list webhook (issue #15, owner comment of 7 December 2026).
//!
//! A dashboard that runs on a server cannot reach a daemon that listens only on
//! loopback, so Retinue POSTs the changes instead: `plan.updated`,
//! `turn.started` and `turn.finished`, content-free, to an https address the
//! owner sets. Off until the owner turns it on and gives it a bearer token.
//!
//! What it deliberately does not do:
//!
//! - It never sends message text, tool output, a path or thinking. The body is
//!   built from a fixed field list (`plan_body`/`turn_body`), so a provider's raw
//!   payload cannot leak through it.
//! - The token lives in the credential store (`external-webhook`), never in the
//!   database, a settings value, an event payload, a log line or a backup. It is
//!   only ever read to write one `Authorization` header.
//! - A delivery fails quietly and briefly: three attempts, a bounded queue of
//!   [`QUEUE_CAP`], and a content-free reason in `external.webhook.status`. No
//!   body, address or token is logged.
//! - Redirects are not followed, so the token cannot be carried to another host.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex as StdMutex;
use std::time::Duration;
use tokio::sync::Notify;

/// The owner's switch. Not settable through `settings.set`.
pub const ENABLED: &str = "external.webhook.enabled";
/// The address the events are POSTed to. Not a secret, not settable through `settings.set`.
pub const URL: &str = "external.webhook.url";
/// The credential-store name of the bearer token.
pub const SECRET: &str = "external-webhook";
/// How many events wait while the receiver is slow or away. Past this the oldest
/// are dropped: a dashboard that missed a list update reads it again with
/// `get_plan`.
pub const QUEUE_CAP: usize = 64;
/// Attempts per event, including the first.
pub const ATTEMPTS: usize = 3;
/// Waits between attempts.
const RETRY_DELAYS: [Duration; ATTEMPTS - 1] = [Duration::from_millis(200), Duration::from_millis(800)];
/// One POST may take this long before it counts as a failed attempt.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The longest address accepted, and the longest token.
const MAX_URL: usize = 2048;
const MAX_TOKEN: usize = 512;

// ---------------------------------------------------------------------------
// The queue and what the status RPC reports

/// Content-free receipts: when something last arrived, the plain reason the
/// last delivery failed, and how many events the queue gave up on.
#[derive(Default, Clone)]
struct Receipts {
    last_delivery_at: Option<String>,
    last_error: Option<String>,
    dropped: u64,
}

/// The sender half of the delivery queue plus the receipts. Lives on
/// `external::External`, so it is created with every `AppState` and needs no
/// extra field on it.
pub struct Webhook {
    /// Events waiting for the delivery loop, oldest first.
    queue: StdMutex<VecDeque<Value>>,
    /// How many events may wait. Past this the oldest makes room for the
    /// newest: a dashboard wants the latest list, and `get_plan` has the rest.
    capacity: usize,
    /// Wakes the delivery loop. A permit is kept while no one waits, so an
    /// event queued between two deliveries is never lost.
    wake: Notify,
    /// One delivery loop per daemon: `start` claims the queue once.
    started: AtomicBool,
    receipts: StdMutex<Receipts>,
}

impl Default for Webhook {
    fn default() -> Self { Self::with_capacity(QUEUE_CAP) }
}

impl Webhook {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            queue: StdMutex::new(VecDeque::with_capacity(capacity.max(1))),
            capacity: capacity.max(1),
            wake: Notify::new(),
            started: AtomicBool::new(false),
            receipts: StdMutex::new(Receipts::default()),
        }
    }

    /// Queues one body without waiting. A full queue gives up its oldest event
    /// and counts the loss; the status RPC says so, and no event content is
    /// written anywhere.
    pub fn notify(&self, body: Value) {
        let mut dropped = 0u64;
        {
            let mut queue = self.queue.lock().unwrap_or_else(|poison| poison.into_inner());
            while queue.len() >= self.capacity {
                queue.pop_front();
                dropped += 1;
            }
            queue.push_back(body);
        }
        if dropped > 0 {
            self.receipts.lock().unwrap_or_else(|poison| poison.into_inner()).dropped += dropped;
        }
        self.wake.notify_one();
    }

    /// The next event to deliver, or `None` while the queue is empty.
    fn next(&self) -> Option<Value> {
        self.queue.lock().unwrap_or_else(|poison| poison.into_inner()).pop_front()
    }

    fn receipts(&self) -> Receipts {
        self.receipts.lock().unwrap_or_else(|poison| poison.into_inner()).clone()
    }

    fn delivered(&self) {
        let mut receipts = self.receipts.lock().unwrap_or_else(|poison| poison.into_inner());
        receipts.last_delivery_at = Some(now());
        receipts.last_error = None;
    }

    /// A plain sentence, never a body, an address or a token.
    fn failed(&self, reason: &str) {
        self.receipts.lock().unwrap_or_else(|poison| poison.into_inner()).last_error = Some(reason.to_owned());
    }
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

// ---------------------------------------------------------------------------
// The worker

/// Starts the delivery loop. Called once at daemon start, after the state is
/// built; a second call finds the queue already claimed and returns.
pub fn start(st: &AppState) {
    if st.external.webhook.started.swap(true, Ordering::SeqCst) { return; }
    let state = st.clone();
    tokio::spawn(async move {
        let Ok(http) = client() else { return };
        loop {
            while let Some(body) = state.external.webhook.next() {
                deliver(&state, &http, body).await;
            }
            tokio::select! {
                _ = state.stopping.notified() => break,
                _ = state.external.webhook.wake.notified() => {}
            }
        }
    });
}

fn client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        // A redirect could carry the token to another host; the address is the owner's own.
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Retinue")
        .timeout(TIMEOUT)
        .build()
}

fn config(st: &AppState) -> (bool, String) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    (settings[ENABLED] == true, settings[URL].as_str().unwrap_or("").to_owned())
}

fn token() -> Option<zeroize::Zeroizing<String>> {
    crate::secrets::store::read(SECRET).ok().flatten()
}

async fn deliver(st: &AppState, http: &reqwest::Client, body: Value) {
    let (enabled, url) = config(st);
    if !enabled || url.is_empty() { return; }
    let Some(token) = token() else {
        st.external.webhook.failed("The webhook has no token.");
        return;
    };
    match deliver_with(http, &url, token.as_str(), &body, &RETRY_DELAYS).await {
        Delivery::Sent => st.external.webhook.delivered(),
        Delivery::Refused => st.external.webhook.failed("The receiver refused the event."),
        Delivery::Unreachable => st.external.webhook.failed("The receiver could not be reached."),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delivery {
    Sent,
    Refused,
    Unreachable,
}

/// POSTs once per attempt, waiting between attempts. `Accepted` is any 2xx; a
/// 4xx other than 429 is final, because the address or token is wrong and
/// repeating it would only hammer the receiver.
async fn deliver_with(http: &reqwest::Client, url: &str, token: &str, body: &Value, delays: &[Duration]) -> Delivery {
    let attempts = delays.len() + 1;
    for attempt in 0..attempts {
        match post_once(http, url, token, body).await {
            Delivery::Sent => return Delivery::Sent,
            Delivery::Refused => return Delivery::Refused,
            Delivery::Unreachable => {}
        }
        if let Some(delay) = delays.get(attempt) { tokio::time::sleep(*delay).await; }
    }
    Delivery::Unreachable
}

async fn post_once(http: &reqwest::Client, url: &str, token: &str, body: &Value) -> Delivery {
    let request = http
        .post(url)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string());
    match request.send().await {
        Ok(response) if response.status().is_success() => Delivery::Sent,
        Ok(response) if response.status() == reqwest::StatusCode::TOO_MANY_REQUESTS || response.status().is_server_error() => Delivery::Unreachable,
        Ok(_) => Delivery::Refused,
        Err(_) => Delivery::Unreachable,
    }
}

// ---------------------------------------------------------------------------
// Bodies: a fixed field list, nothing from the provider's own payload

/// `plan.updated`. Built from the normalised `session.plan` event, so the item
/// list is already the window's list: `[{text, status}]` and nothing else.
pub fn plan_body(st: &AppState, event: &Value) -> Option<Value> {
    let session_id = event["sessionId"].as_str()?;
    let turn_id = event["turnId"].as_str().filter(|turn| !turn.is_empty())?;
    let items = event["items"].as_array()?.iter().filter_map(|item| {
        Some(json!({"text": item["text"].as_str()?, "status": item["status"].as_str()?}))
    }).collect::<Vec<_>>();
    let (bot_id, bot_name, provider, model) = who(st, session_id);
    Some(json!({
        "event": "plan.updated",
        "sessionId": session_id,
        "botId": bot_id,
        "botName": bot_name,
        "turnId": turn_id,
        "provider": provider,
        "model": model,
        "items": items,
        "updatedAt": event["updatedAt"].as_str().map(str::to_owned).unwrap_or_else(now),
    }))
}

/// `turn.started` and `turn.finished`. The state is the outcome's own word, and
/// a turn that failed carries `error` rather than the provider's message.
pub fn turn_body(st: &AppState, event: &Value, kind: &str) -> Option<Value> {
    let session_id = event["sessionId"].as_str()?;
    let turn_id = event["turnId"].as_str().filter(|turn| !turn.is_empty())?;
    let (event_name, state) = match kind {
        "turn.started" => ("turn.started", "working"),
        "turn.completed" => ("turn.finished", "completed"),
        "turn.cancelled" => ("turn.finished", "cancelled"),
        _ => ("turn.finished", "error"),
    };
    let (bot_id, bot_name, provider, model) = who(st, session_id);
    Some(json!({
        "event": event_name,
        "sessionId": session_id,
        "botId": bot_id,
        "botName": bot_name,
        "turnId": turn_id,
        "provider": provider,
        "model": model,
        "state": state,
        "updatedAt": now(),
    }))
}

/// The bot and runtime a conversation runs on. A stub session with no bot row
/// gives `null`, which is honest: the event still says which conversation moved.
fn who(st: &AppState, session_id: &str) -> (Value, Value, Value, Value) {
    let session = st.db.session_detail(session_id).unwrap_or(Value::Null);
    let bot_id = session["agentId"].clone();
    let agent = bot_id.as_str().and_then(|id| st.db.agent_get(id).ok()).unwrap_or(Value::Null);
    (bot_id, agent["name"].clone(), session["provider"].clone(), agent["model"].clone())
}

/// Every daemon event the webhook follows. Called from `AppState::emit`, which
/// is the one funnel every event passes through.
pub fn on_event(st: &AppState, kind: &str, payload: &Value) {
    if !matches!(kind, "session.plan" | "turn.completed" | "turn.cancelled" | "turn.error") || !config(st).0 { return; }
    let body = match kind {
        "session.plan" => plan_body(st, payload),
        "turn.completed" | "turn.cancelled" | "turn.error" => turn_body(st, payload, kind),
        _ => None,
    };
    if let Some(body) = body { st.external.webhook.notify(body); }
}

/// `turn.started` has no daemon event of its own: the turn is working from the
/// moment the prompt is handed to the provider, so the delivery path calls this.
pub fn note_turn_started(st: &AppState, session_id: &str, turn_id: &str) {
    if !config(st).0 { return; }
    if let Some(body) = turn_body(st, &json!({"sessionId": session_id, "turnId": turn_id}), "turn.started") {
        st.external.webhook.notify(body);
    }
}

// ---------------------------------------------------------------------------
// The owner's Settings and its RPCs (never remote)

fn valid_url(url: &str) -> bool {
    url.len() <= MAX_URL
        && url.starts_with("https://")
        && url.len() > "https://".len()
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
        // A userinfo part would put a second credential in a plain setting.
        && !url.contains('@')
}

fn valid_token(token: &str) -> bool {
    (8..=MAX_TOKEN).contains(&token.len()) && !token.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The status object: what is set, never the token.
pub fn status(st: &AppState) -> Value {
    let (enabled, url) = config(st);
    let receipts = st.external.webhook.receipts();
    json!({
        "enabled": enabled,
        "url": if url.is_empty() { Value::Null } else { json!(url) },
        "hasToken": token().is_some(),
        "lastDeliveryAt": receipts.last_delivery_at,
        "lastError": receipts.last_error,
        "dropped": receipts.dropped,
    })
}

fn store(st: &AppState, key: &str, value: Value) -> Result<(), DispatchError> {
    st.db.set_setting(key, &value).map(|_| ()).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))
}

fn invalid(message: &str) -> DispatchError { derr("invalid_argument", message, StatusCode::BAD_REQUEST) }
fn conflict(message: &str) -> DispatchError { derr("conflict", message, StatusCode::CONFLICT) }

/// `external.webhook.status`, `external.webhook.set` and
/// `external.webhook.clear`. Every one is `never` for a paired device: the
/// address is a new way off this computer, so only the owner sets it.
pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "external.webhook.status" => Ok(status(st)),
        "external.webhook.set" => {
            let (current_enabled, current_url) = config(st);
            let url = p.get("url").and_then(Value::as_str).map(str::trim).filter(|url| !url.is_empty());
            let token_text = p.get("token").and_then(Value::as_str).map(str::trim).filter(|token| !token.is_empty());
            let enabled = p.get("enabled").and_then(Value::as_bool);
            if let Some(url) = url { if !valid_url(url) { return Err(invalid("The webhook needs an https address, with no user name or password in it.")); } }
            if let Some(token) = token_text { if !valid_token(token) { return Err(invalid(&format!("The token must be 8 to {MAX_TOKEN} characters with no spaces."))); } }
            let next_url = url.unwrap_or(&current_url).to_owned();
            let next_token = token_text.is_some() || token().is_some();
            let next_enabled = enabled.unwrap_or(current_enabled);
            if next_enabled && !current_enabled && p["confirm"] != true {
                return Err(invalid("Confirm turning the webhook on first."));
            }
            if next_enabled {
                if next_url.is_empty() { return Err(conflict("Add the https address first.")); }
                if !next_token { return Err(conflict("Add the bearer token first.")); }
            }
            let write_secret = match token_text {
                Some(token) => crate::secrets::store::write(SECRET, token).map_err(|error| derr("unavailable", &error, StatusCode::SERVICE_UNAVAILABLE)),
                None => Ok(()),
            };
            write_secret?;
            if let Some(url) = url { store(st, URL, json!(url))?; }
            store(st, ENABLED, json!(next_enabled))?;
            Ok(status(st))
        }
        "external.webhook.clear" => {
            let _ = crate::secrets::store::delete(SECRET);
            store(st, ENABLED, json!(false))?;
            store(st, URL, Value::Null)?;
            Ok(status(st))
        }
        _ => Err(derr("not_found", "unknown webhook method", StatusCode::NOT_FOUND)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{extract::State, http::HeaderMap, routing::post, Router};
    use serde_json::Map;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn body(body: &Value) -> Map<String, Value> {
        body.as_object().expect("the webhook body is an object").clone()
    }

    /// Every key a receiver may see, at both levels.
    const BODY_KEYS: [&str; 11] = ["event", "sessionId", "botId", "botName", "turnId", "provider", "model", "items", "updatedAt", "state", "text"];
    const ITEM_KEYS: [&str; 2] = ["text", "status"];

    #[test]
    fn a_plan_body_carries_only_the_allowed_fields_even_when_the_event_carries_more() {
        let (st, _) = crate::phase2a_tests::state();
        let agent = st.db.agent_create(&json!({"name": "Scout", "runtimeId": "rt-test", "model": "some-model"})).unwrap().0;
        let id = agent["id"].as_str().unwrap();
        st.db.create_session_for_agent("w-s1", "rt-test", "codex", ".", "Work", Some(id)).unwrap();
        let event = json!({
            "sessionId": "w-s1",
            "turnId": "t-1",
            "updatedAt": "2026-12-08T00:00:00.000Z",
            "items": [{"text": "Read the parser", "status": "in_progress", "output": "LEAK", "path": "C:\\secret"}],
            "text": "message text must not travel",
            "thinking": "must not travel",
        });
        let built = plan_body(&st, &event).expect("a plan body");
        let keys = body(&built);
        for key in keys.keys() {
            assert!(BODY_KEYS.contains(&key.as_str()), "unexpected top-level key {key}");
        }
        assert!(keys.get("text").is_none() && keys.get("thinking").is_none() && keys.get("output").is_none());
        assert_eq!(built["event"], "plan.updated");
        assert_eq!(built["botName"], "Scout");
        assert_eq!(built["provider"], "codex");
        assert_eq!(built["model"], "some-model");
        let item = &built["items"][0];
        for key in item.as_object().unwrap().keys() {
            assert!(ITEM_KEYS.contains(&key.as_str()), "unexpected item key {key}");
        }
        assert!(!built.to_string().contains("LEAK") && !built.to_string().contains("C:\\\\secret"));
    }

    #[test]
    fn a_turn_body_names_the_outcome_and_never_the_provider_message() {
        let (st, _) = crate::phase2a_tests::state();
        let event = json!({"sessionId": "w-s2", "turnId": "t-2", "message": "the provider said something secret"});
        let finished = turn_body(&st, &event, "turn.error").unwrap();
        assert_eq!(finished["event"], "turn.finished");
        assert_eq!(finished["state"], "error");
        assert!(!finished.to_string().contains("secret"));
        assert_eq!(turn_body(&st, &event, "turn.started").unwrap()["event"], "turn.started");
        // An event without a turn is not a turn.
        assert!(turn_body(&st, &json!({"sessionId": "w-s2"}), "turn.completed").is_none());
        assert!(plan_body(&st, &json!({"sessionId": "w-s2", "items": []})).is_none(), "no turn, no plan event");
    }

    #[test]
    fn only_an_https_address_and_a_plain_token_are_accepted() {
        for good in ["https://dash.example.com/hook", "https://127.0.0.1:8443/x", "https://dash.example.com/hook?tenant=1"] {
            assert!(valid_url(good), "{good}");
        }
        for bad in ["http://dash.example.com/hook", "https://", "https://user:pw@dash.example.com", "https://dash.example.com/a b", "ftp://x", ""] {
            assert!(!valid_url(bad), "{bad}");
        }
        assert!(valid_token("0123456789abcdef"));
        for bad in ["short", "has a space", "line\nbreak"] {
            assert!(!valid_token(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_queue_is_bounded_and_drops_the_oldest_first() {
        let webhook = Webhook::with_capacity(2);
        for index in 0..4 { webhook.notify(json!({"event": "turn.started", "turnId": format!("t{index}")})); }
        assert_eq!(webhook.receipts().dropped, 2, "two events past the cap are counted");
        // The newest are kept: a dashboard wants the latest list, and `get_plan`
        // has whatever it missed.
        let kept: Vec<String> = std::iter::from_fn(|| webhook.next()).map(|body| body["turnId"].as_str().unwrap_or("").to_owned()).collect();
        assert_eq!(kept, vec!["t2".to_owned(), "t3".to_owned()]);
        assert!(webhook.next().is_none(), "the queue is empty after draining");
    }

    type Recorded = Arc<StdMutex<Vec<String>>>;
    type Hits = Arc<AtomicUsize>;

    async fn fake_server(fail_first: usize, failure: StatusCode) -> (String, Hits, Recorded) {
        let seen: Recorded = Arc::new(StdMutex::new(Vec::<String>::new()));
        let hits: Hits = Arc::new(AtomicUsize::new(0));
        let state = (seen.clone(), hits.clone());
        let app = Router::new().route("/hook", post(move |State((seen, hits)): State<(Recorded, Hits)>, headers: HeaderMap, body: String| async move {
            seen.lock().unwrap().push(format!("{}\n{}", headers.get("authorization").and_then(|value| value.to_str().ok()).unwrap_or(""), body));
            let hit = hits.fetch_add(1, Ordering::SeqCst) + 1;
            if hit <= fail_first { failure } else { StatusCode::NO_CONTENT }
        })).with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { let _ = axum::serve(listener, app).await; });
        (format!("http://127.0.0.1:{port}/hook"), hits, seen)
    }

    #[tokio::test]
    async fn a_server_that_fails_twice_is_tried_three_times_and_never_sees_the_token_in_the_body() {
        let (url, hits, seen) = fake_server(2, StatusCode::BAD_GATEWAY).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let built = json!({"event": "turn.finished", "sessionId": "s", "botId": "b", "botName": "Scout", "turnId": "t", "provider": "codex", "model": "m", "state": "completed", "updatedAt": "2026-12-08T00:00:00.000Z"});
        let secret = "test-only-webhook-token-123";
        let outcome = deliver_with(&http, &url, secret, &built, &[Duration::from_millis(10), Duration::from_millis(20)]).await;
        assert_eq!(outcome, Delivery::Sent);
        assert_eq!(hits.load(Ordering::SeqCst), 3, "two failures and the success");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3);
        for request in &seen {
            let (header, payload) = request.split_once('\n').unwrap();
            assert_eq!(header, format!("Bearer {secret}"), "the token is the Authorization header only");
            assert!(!payload.contains(secret), "the body never carries the token");
            let parsed: Value = serde_json::from_str(payload).unwrap();
            for key in parsed.as_object().unwrap().keys() {
                assert!(BODY_KEYS.contains(&key.as_str()), "unexpected key {key}");
            }
        }
    }

    #[tokio::test]
    async fn a_receiver_that_refuses_at_once_is_not_hammered() {
        let (url, hits, _) = fake_server(usize::MAX, StatusCode::UNAUTHORIZED).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let outcome = deliver_with(&http, &url, "test-only-webhook-token-123", &json!({"event": "turn.finished"}), &[Duration::from_millis(10), Duration::from_millis(20)]).await;
        assert_eq!(outcome, Delivery::Refused);
        assert_eq!(hits.load(Ordering::SeqCst), 1, "a wrong token or address is not retried");
    }

    #[tokio::test]
    async fn a_silent_receiver_is_retried_three_times() {
        let (url, hits, _) = fake_server(usize::MAX, StatusCode::BAD_GATEWAY).await;
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let outcome = deliver_with(&http, &url, "test-only-webhook-token-123", &json!({"event": "turn.finished"}), &[Duration::from_millis(10), Duration::from_millis(20)]).await;
        assert_eq!(outcome, Delivery::Unreachable);
        assert_eq!(hits.load(Ordering::SeqCst), ATTEMPTS, "the transport failure is retried, bounded");
    }

    #[tokio::test]
    async fn the_webhook_settings_need_confirm_and_https_and_never_return_the_token() {
        // The test binary shares one in-memory credential store; this test owns
        // the fixed webhook name while it runs.
        let _store = crate::secrets::test_store_lock().lock().await;
        let (st, _) = crate::phase2a_tests::state();
        // A plain http address, a user name in the address, and a token with a space are all refused.
        for bad in [
            json!({"url": "http://dash.example.com/hook"}),
            json!({"url": "https://user:pw@dash.example.com/hook"}),
            json!({"token": "has a space"}),
        ] {
            assert_eq!(rpc(&st, "external.webhook.set", &bad).await.unwrap_err().1.code, "invalid_argument", "{bad}");
        }
        // Turning it on needs the owner's confirm, an address and a token.
        assert_eq!(rpc(&st, "external.webhook.set", &json!({"enabled": true, "url": "https://dash.example.com/hook", "token": "test-token"})).await.unwrap_err().1.code, "invalid_argument");
        assert_eq!(rpc(&st, "external.webhook.set", &json!({"enabled": true, "url": "https://dash.example.com/hook", "confirm": true})).await.unwrap_err().1.code, "conflict");
        let set = rpc(&st, "external.webhook.set", &json!({"enabled": true, "url": "https://dash.example.com/hook", "token": "test-token", "confirm": true})).await.unwrap();
        assert_eq!(set["enabled"], true);
        assert_eq!(set["hasToken"], true);
        assert_eq!(set["url"], "https://dash.example.com/hook");
        assert!(!set.to_string().contains("test-token"), "the answer never carries the token");
        assert_eq!(status(&st)["enabled"], true);
        assert!(!status(&st).to_string().contains("test-token"));
        // An address may change while the token stays; it is never returned.
        let moved = rpc(&st, "external.webhook.set", &json!({"url": "https://dash.example.com/other"})).await.unwrap();
        assert_eq!(moved["url"], "https://dash.example.com/other");
        assert_eq!(moved["hasToken"], true);
        let cleared = rpc(&st, "external.webhook.clear", &json!({})).await.unwrap();
        assert_eq!(cleared["enabled"], false);
        assert_eq!(cleared["hasToken"], false);
        assert_eq!(cleared["url"], Value::Null);
    }
}
