//! 12 December 2026: opt-in telemetry. Every test uses a local mock endpoint;
//! the real Supabase URL is never contacted here.
use super::*;
use crate::phase2a_tests::state;
use axum::{extract::State as AxumState, http::StatusCode as AxumStatus, routing::post, Json, Router};
use serde_json::{json, Value};
use std::{net::SocketAddr, sync::{Arc, Mutex}};

#[derive(Clone)]
struct Mock {
    status: u16,
    bodies: Arc<Mutex<Vec<Value>>>,
}

async fn capture(AxumState(mock): AxumState<Mock>, Json(body): Json<Value>) -> (AxumStatus, Json<Value>) {
    let accepted = body["events"].as_array().map(Vec::len).unwrap_or(0);
    mock.bodies.lock().unwrap().push(body);
    let status = AxumStatus::from_u16(mock.status).unwrap_or(AxumStatus::INTERNAL_SERVER_ERROR);
    (status, Json(json!({"accepted": accepted})))
}

async fn mock(status: u16) -> (String, Arc<Mutex<Vec<Value>>>) {
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new().route("/", post(capture)).with_state(Mock { status, bodies: Arc::clone(&bodies) });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { let _ = axum::serve(listener, app).await; });
    (format!("http://{addr}/"), bodies)
}

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn enable(st: &AppState) {
    std::env::set_var("RETINUE_TELEMETRY_TEST_KEY", "test-anon-key");
    st.db.set_setting(SETTING, &json!(true)).unwrap();
}

fn queue(st: &AppState, event: Value) {
    record_raw(st, &event);
}

#[tokio::test]
async fn nothing_is_sent_or_queued_while_telemetry_is_off() {
    let _guard = LOCK.lock().await;
    let (url, bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    queue(&st, json!({"name": "mcp.send_message", "outcome": "ok"}));
    assert_eq!(st.db.telemetry_count().unwrap(), 0, "off means nothing is queued");
    assert_eq!(send_once_at(&st, Utc::now()).await, SendOutcome::Disabled);
    assert!(bodies.lock().unwrap().is_empty(), "off means nothing is sent");
    clear_test_endpoint();
}

#[tokio::test]
async fn the_payload_carries_only_allowlisted_fields() {
    let _guard = LOCK.lock().await;
    let (url, bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    enable(&st);
    let secret = "PRIVATE-PROMPT-TEXT";
    let path = "C:\\Users\\me\\secret\\notes.txt";
    queue(&st, json!({
        "name": "mcp.send_message", "outcome": "ok", "durationMs": 12, "provider": "claude",
        "errorClass": null, "prompt": secret, "path": path, "token": "sk-live-secret",
    }));
    queue(&st, json!({"name": "screen.connections", "outcome": "ok", "path": path}));
    // Names and classes outside the allowlist are dropped, not stored.
    queue(&st, json!({"name": "mcp.evil.path", "outcome": "ok"}));
    queue(&st, json!({"name": "screen.evil", "outcome": "ok"}));
    queue(&st, json!({"name": "mcp.send_message", "outcome": "ok", "errorClass": "secret_class"}));
    assert_eq!(st.db.telemetry_count().unwrap(), 3, "three allowlisted events");
    let outcome = send_once_at(&st, Utc::now()).await;
    assert_eq!(outcome, SendOutcome::Accepted(3));
    let body = bodies.lock().unwrap().pop().expect("one request");
    let mut top = body.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>();
    top.sort();
    assert_eq!(top, ["appVersion", "events", "installId", "os", "schema"], "{body}");
    assert_eq!(body["schema"], 1);
    assert_eq!(body["os"], std::env::consts::OS);
    assert_eq!(body["events"].as_array().unwrap().len(), 3);
    for event in body["events"].as_array().unwrap() {
        let mut keys = event.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>();
        keys.sort();
        assert_eq!(keys, ["at", "durationMs", "errorClass", "name", "outcome", "provider"], "{event}");
    }
    let serialized = body.to_string();
    for forbidden in [secret, "PRIVATE-PROMPT", "C:\\Users", "notes.txt", "sk-live-secret"] {
        assert!(!serialized.contains(forbidden), "the payload carries {forbidden}: {serialized}");
    }
    assert_eq!(st.db.telemetry_count().unwrap(), 0, "accepted events leave the queue");
    clear_test_endpoint();
}

#[tokio::test]
async fn a_retryable_failure_backs_off_for_an_hour_then_doubles() {
    let _guard = LOCK.lock().await;
    let (url, _bodies) = mock(500).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    enable(&st);
    queue(&st, json!({"name": "mcp.send_message", "outcome": "ok"}));
    let now = Utc::now();
    assert_eq!(send_once_at(&st, now).await, SendOutcome::Backoff);
    let first = parse_at(st.db.telemetry_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL).unwrap()).unwrap();
    assert!(first >= now + ChronoDuration::minutes(59) && first <= now + ChronoDuration::minutes(61), "{first}");
    assert_eq!(send_once_at(&st, now + ChronoDuration::seconds(60)).await, SendOutcome::TooSoon, "the hour is not up");
    assert_eq!(send_once_at(&st, now + ChronoDuration::minutes(61)).await, SendOutcome::Backoff);
    let second = parse_at(st.db.telemetry_meta(retinue_storage::telemetry::META_BACKOFF_UNTIL).unwrap()).unwrap();
    assert!(second >= now + ChronoDuration::hours(3), "the second failure waits two more hours: {second}");
    assert_eq!(st.db.telemetry_meta(retinue_storage::telemetry::META_FAILURES).unwrap().as_deref(), Some("2"));
    assert_eq!(st.db.telemetry_count().unwrap(), 1, "a failed batch stays queued");
    clear_test_endpoint();
}

#[tokio::test]
async fn a_batch_is_at_most_two_hundred_events_and_sixty_four_kilobytes() {
    let _guard = LOCK.lock().await;
    let (url, _bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    enable(&st);
    for _ in 0..250 {
        queue(&st, json!({"name": "mcp.send_message", "outcome": "ok", "durationMs": 1, "provider": "codex", "errorClass": "timeout"}));
    }
    assert_eq!(st.db.telemetry_count().unwrap(), 250);
    let payload = test_payload(&st).expect("a batch");
    let events = payload["events"].as_array().unwrap();
    assert!(events.len() <= 200, "{}", events.len());
    assert!(serde_json::to_vec(&payload).unwrap().len() <= 64 * 1024);
    let listed = rpc(&st, "telemetry.events", &json!({})).await.unwrap();
    assert!(listed["count"].as_u64().unwrap() <= 200);
    assert_eq!(listed["total"], 250);
    clear_test_endpoint();
}

#[tokio::test]
async fn reset_install_id_makes_a_new_uuid() {
    let _guard = LOCK.lock().await;
    let (url, _bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    let first = rpc(&st, "telemetry.status", &json!({})).await.unwrap()["installId"].as_str().unwrap().to_owned();
    let second = rpc(&st, "telemetry.resetInstallId", &json!({})).await.unwrap()["installId"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert_eq!(second.len(), 36);
    assert_eq!(rpc(&st, "telemetry.status", &json!({})).await.unwrap()["installId"], second);
    clear_test_endpoint();
}

#[tokio::test]
async fn turning_telemetry_off_stops_sending_and_clears_the_queue() {
    let _guard = LOCK.lock().await;
    let (url, bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    enable(&st);
    queue(&st, json!({"name": "mcp.send_message", "outcome": "ok"}));
    assert_eq!(st.db.telemetry_count().unwrap(), 1);
    let off = rpc(&st, "telemetry.setEnabled", &json!({"enabled": false})).await.unwrap();
    assert_eq!(off["enabled"], false);
    assert_eq!(st.db.telemetry_count().unwrap(), 0);
    assert_eq!(send_once_at(&st, Utc::now()).await, SendOutcome::Disabled);
    assert!(bodies.lock().unwrap().is_empty());
    clear_test_endpoint();
}

#[tokio::test]
async fn rpc_events_are_the_daemons_own_methods_only() {
    let _guard = LOCK.lock().await;
    let (st, _) = state();
    enable(&st);
    let ok = Ok(json!({}));
    record_rpc(&st, "telemetry.status", &ok, Duration::ZERO, None);
    record_rpc(&st, "app.snapshot", &ok, Duration::ZERO, None);
    record_rpc(&st, "session.prompt", &ok, Duration::ZERO, None);
    record_rpc(&st, "ext.tools.call", &ok, Duration::ZERO, None);
    record_rpc(&st, "unknown.thing", &Err(derr("unsupported", "method is not supported", StatusCode::NOT_FOUND)), Duration::ZERO, None);
    assert_eq!(st.db.telemetry_count().unwrap(), 1, "only session.prompt is recorded");
    assert_eq!(st.db.telemetry_queue(10).unwrap()[0]["name"], "rpc.session.prompt");
}

#[tokio::test]
async fn a_failed_turn_queues_one_allowlisted_event_and_a_hostile_class_is_dropped() {
    let _guard = LOCK.lock().await;
    let (url, _bodies) = mock(202).await;
    set_test_endpoint(&url);
    let (st, _) = state();
    // Off first: nothing queued, no marker on the turn.
    st.db.create_session_for_agent("tf-off", "rt-test", "codex", ".", "T", None).unwrap();
    st.db.create_turn("tf-off-turn", "tf-off").unwrap();
    assert!(!record_turn_failure(&st, "tf-off", "tf-off-turn", "provider_error"));
    assert_eq!(st.db.turn_data("tf-off-turn").unwrap()["telemetryReported"], Value::Null);
    enable(&st);
    st.db.create_session_for_agent("tf-on", "rt-test", "codex", ".", "T", None).unwrap();
    st.db.create_turn("tf-on-turn", "tf-on").unwrap();
    assert!(record_turn_failure(&st, "tf-on", "tf-on-turn", "provider_error"), "the event is queued");
    assert_eq!(st.db.turn_data("tf-on-turn").unwrap()["telemetryReported"], true, "the turn carries the marker");
    // The same turn again (a late terminal event) is never queued twice.
    assert!(!record_turn_failure(&st, "tf-on", "tf-on-turn", "provider_error"));
    // A class outside the fixed list is dropped; the event itself still goes.
    st.db.create_turn("tf-hostile", "tf-on").unwrap();
    assert!(record_turn_failure(&st, "tf-on", "tf-hostile", "hostile class with a path"));
    let rows = st.db.telemetry_queue(10).unwrap();
    let events: Vec<&Value> = rows.iter().filter(|row| row["name"] == "turn.failed").collect();
    assert_eq!(events.len(), 2, "{rows:?}");
    let real = events.iter().find(|row| row["errorClass"] == "provider_error").expect("the allowlisted class");
    assert_eq!(real["outcome"], "error");
    assert_eq!(real["provider"], "codex");
    assert!(real["durationMs"].as_i64().unwrap() >= 0);
    assert!(events.iter().any(|row| row["errorClass"].is_null()), "the hostile class is stored as null, never as text: {rows:?}");
    assert!(event_name_allowed("turn.failed"));
    assert!(!event_name_allowed("turn.failed.extra"));
    assert!(!event_name_allowed("turn.errored"));
    clear_test_endpoint();
}
