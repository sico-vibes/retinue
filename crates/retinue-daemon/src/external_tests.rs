//! Wave 14: the Retinue MCP. The tool route is driven in-process, the way
//! `main_rpc` drives it for a real client; the stdio server has its own tests in
//! `mcp_bridge.rs`.

use super::*;
use crate::phase2a_tests::{state, TeamAdapter};
use axum::{
    extract::{ConnectInfo, State},
    http::{header, HeaderMap},
    response::IntoResponse,
    Json,
};
use retinue_agent_core::{AgentEvent, NewSessionRequest, PromptRequest, ResumeSessionRequest, RuntimeSpec, SessionHandle, SteerOutcome, SteerRequest};
use retinue_protocol::{EventEnvelope, RpcRequest};
use std::sync::Arc;
use tokio::sync::broadcast;

/// The tools of 22 December 2026.
#[path = "external_agent_tools_tests.rs"]
mod agent_tools;

/// A coding agent that takes a prompt and never finishes it, so a turn stays live.
/// It holds the event channel like a real connection: a channel that closes with
/// a turn live is a failed turn since 10 December 2026, and that is not the case
/// these tests are about.
#[derive(Default)]
struct HoldAdapter {
    events: StdMutex<Vec<tokio::sync::mpsc::Sender<AgentEvent>>>,
}

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for HoldAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, events: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        self.events.lock().unwrap().push(events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "hold".into(), capabilities: Default::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, request: ResumeSessionRequest, events: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        self.events.lock().unwrap().push(events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "hold".into(), capabilities: Default::default() })
    }
    async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> { Ok(SteerOutcome::Accepted) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

/// A coding agent whose every prompt fails the way OpenCode's rejected effort does.
#[derive(Default)]
struct FailAdapter;

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for FailAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "fail".into(), capabilities: Default::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Protocol("OpenCode rejected the effort setting: OpenCode answered \"default\" instead of high".into())) }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> { Ok(SteerOutcome::Accepted) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

/// A coding agent whose process stopped before the turn completed.
#[derive(Default)]
struct ProcessFailAdapter;

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for ProcessFailAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "process".into(), capabilities: Default::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Process("codex app-server closed".into())) }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> { Ok(SteerOutcome::Accepted) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

/// A coding agent whose start-up step never answers: the loaded-machine
/// failure of 12 December 2026, where OpenCode's `session/new` missed a 20 s
/// limit while a hand-run OpenCode needed 23 s.
#[derive(Default)]
struct StepTimeoutAdapter;

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for StepTimeoutAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, _: NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        Err(retinue_agent_core::AdapterError::StepTimedOut("session/new".into()))
    }
    async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> { Ok(SteerOutcome::Accepted) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

/// A coding agent that starts a step, answers, and settles while the step is
/// still running: the real shape of the Vitest report.
#[derive(Default)]
struct BackgroundAdapter {
    sender: std::sync::Mutex<Option<tokio::sync::mpsc::Sender<AgentEvent>>>,
}

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for BackgroundAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, events: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        *self.sender.lock().unwrap() = Some(events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "background".into(), capabilities: Default::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, request: ResumeSessionRequest, events: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        *self.sender.lock().unwrap() = Some(events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: request.provider_session_id, capabilities: Default::default() })
    }
    async fn prompt(&self, _: &SessionHandle, request: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> {
        let sender = self.sender.lock().unwrap().clone().ok_or_else(|| retinue_agent_core::AdapterError::Process("no events".into()))?;
        sender.send(AgentEvent::ToolStarted { tool_call_id: "bg-step".into(), kind: "commandExecution".into(), title: "Ran a command".into(), raw: json!({"command": "npm test -- --run"}), parent_tool_call_id: None }).await.map_err(|_| retinue_agent_core::AdapterError::Process("events closed".into()))?;
        sender.send(AgentEvent::AssistantMessage { text: "Waiting on the Vitest run.".into() }).await.map_err(|_| retinue_agent_core::AdapterError::Process("events closed".into()))?;
        sender.send(AgentEvent::TurnCompleted).await.map_err(|_| retinue_agent_core::AdapterError::Process("events closed".into()))?;
        let _ = request;
        Ok(())
    }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> { Ok(SteerOutcome::Accepted) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

const SECRET_ENV: &str = "secret-env-value-123";

struct Ctx {
    st: AppState,
    events: broadcast::Receiver<EventEnvelope>,
    agent: String,
    token: String,
    dir: PathBuf,
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("retinue-ext-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A state with one bot (a runtime profile value in its environment), a stub coding
/// agent (`hold` keeps turns live; otherwise every prompt is answered at once) and
/// the MCP switched on at `tier`.
async fn fixture(tier: &str, hold: bool) -> Ctx {
    let adapter: Arc<dyn retinue_agent_core::AgentAdapter> = if hold { Arc::new(HoldAdapter::default()) } else { Arc::new(TeamAdapter::default()) };
    fixture_with(tier, adapter).await
}

async fn fixture_with(tier: &str, codex: Arc<dyn retinue_agent_core::AgentAdapter>) -> Ctx {
    let (mut st, events) = state();
    let runtime = json!({"id": "ext-rt", "provider": "codex", "status": "online", "executablePath": "unused-test-runtime", "launchArgs": []});
    st.db.upsert_runtime(&runtime).unwrap();
    *st.runtimes.write().await = vec![runtime];
    st.adapters = Arc::new(crate::Adapters { acp: st.adapters.acp.clone(), codex, claude: st.adapters.claude.clone() });
    let dir = temp_dir("data");
    *st.team.data_dir.lock().unwrap() = Some(dir.clone());
    *st.team.address.lock().unwrap() = Some("127.0.0.1:1".to_owned());
    let agent = st.db.agent_create(&json!({"name": "Scout", "runtimeId": "ext-rt", "approvalMode": "ask", "instructions": "keep-private-instructions", "customEnv": {"LANG": SECRET_ENV}})).unwrap().0["id"].as_str().unwrap().to_owned();
    rpc(&st, "external.enable", &json!({"tier": tier, "confirm": true})).await.unwrap();
    let token = st.external.token.lock().unwrap().clone().expect("a token after enable");
    Ctx { st, events, agent, token, dir }
}

async fn tool(st: &AppState, name: &str, args: Value) -> (bool, Value) {
    let reply = route(st, "ext.tools.call", &json!({"name": name, "arguments": args})).await.unwrap();
    let text = reply["content"][0]["text"].as_str().unwrap_or("").to_owned();
    (reply["isError"] == true, serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

/// The whole tool result, for the fields beside the text (a refusal's
/// `structuredContent`, 14 December 2026). Boxed: the dispatch future is large
/// in a debug build, and a test that awaits it several times would otherwise
/// overflow the test thread's stack (see the 14 December lessons entry).
fn raw_tool<'a>(st: &'a AppState, name: &'a str, args: Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = Value> + 'a>> {
    Box::pin(async move { route(st, "ext.tools.call", &json!({"name": name, "arguments": args})).await.unwrap() })
}

async fn tool_names(st: &AppState) -> Vec<String> {
    let listed = route(st, "ext.tools.list", &json!({})).await.unwrap();
    listed["tools"].as_array().unwrap().iter().filter_map(|tool| tool["name"].as_str().map(str::to_owned)).collect()
}

fn git(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git").current_dir(dir).args(args).output().map(|output| output.status.success()).unwrap_or(false)
}

fn make_repo() -> Option<PathBuf> {
    if !std::process::Command::new("git").arg("--version").output().map(|output| output.status.success()).unwrap_or(false) { return None; }
    let dir = temp_dir("repo");
    assert!(git(&dir, &["init", "-q"]));
    assert!(git(&dir, &["config", "core.autocrlf", "false"]));
    std::fs::write(dir.join("readme.txt"), "hello\n").unwrap();
    assert!(git(&dir, &["add", "."]));
    assert!(git(&dir, &["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "commit", "-q", "-m", "init"]));
    Some(dir)
}

async fn post(st: &AppState, bearer: Option<&str>, method: &str) -> axum::http::StatusCode {
    let mut headers = HeaderMap::new();
    if let Some(bearer) = bearer { headers.insert(header::AUTHORIZATION, format!("Bearer {bearer}").parse().unwrap()); }
    let request = RpcRequest { v: 1, id: "test".into(), method: method.into(), params: json!({}) };
    crate::main_rpc(State(st.clone()), ConnectInfo("127.0.0.1:5555".parse().unwrap()), headers, Json(request)).await.into_response().status()
}

#[tokio::test]
async fn external_tools_need_the_token_and_the_switch() {
    let c = fixture("chat", false).await;
    assert_eq!(post(&c.st, None, "ext.tools.list").await, StatusCode::UNAUTHORIZED, "no token");
    assert_eq!(post(&c.st, Some("not-the-token"), "ext.tools.list").await, StatusCode::UNAUTHORIZED, "a wrong token");
    assert_eq!(post(&c.st, Some(c.st.token.as_str()), "ext.tools.list").await, StatusCode::UNAUTHORIZED, "the daemon capability is not the MCP token");
    assert_eq!(post(&c.st, Some(&c.token), "ext.tools.list").await, StatusCode::OK, "the right token with the switch on");
    assert_eq!(post(&c.st, Some(&c.token), "ext.hello").await, StatusCode::OK);
    // The switch off, with the token still in memory: refused all the same.
    c.st.db.set_setting(ENABLED, &json!(false)).unwrap();
    assert_eq!(post(&c.st, Some(&c.token), "ext.tools.list").await, StatusCode::UNAUTHORIZED, "the switch is off");
    c.st.db.set_setting(ENABLED, &json!(true)).unwrap();
    assert_eq!(post(&c.st, Some(&c.token), "ext.tools.list").await, StatusCode::OK);
    // The capability-only API does not accept the MCP token.
    assert_eq!(post(&c.st, Some(&c.token), "external.status").await, StatusCode::UNAUTHORIZED);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_enable_requires_confirm_and_rotates_the_token() {
    let mut c = fixture("chat", false).await;
    let st = &c.st;
    rpc(st, "external.disable", &json!({})).await.unwrap();
    let endpoint = data_dir(st).unwrap().join(ENDPOINT_FILE);
    assert!(!endpoint.exists(), "disable removes the endpoint file");
    assert_eq!(rpc(st, "external.enable", &json!({"tier": "chat"})).await.unwrap_err().1.code, "invalid_argument", "no confirm");
    assert_eq!(rpc(st, "external.enable", &json!({"tier": "root", "confirm": true})).await.unwrap_err().1.code, "invalid_argument", "an unknown level");
    assert!(!rpc(st, "external.status", &json!({})).await.unwrap()["enabled"].as_bool().unwrap(), "a refused enable changes nothing");
    assert!(!endpoint.exists());

    while c.events.try_recv().is_ok() {}
    let enabled = rpc(st, "external.enable", &json!({"tier": "chat", "confirm": true})).await.unwrap();
    let first = st.external.token.lock().unwrap().clone().unwrap();
    assert_eq!(enabled["enabled"], true);
    assert_eq!(enabled["tier"], "chat");
    assert!(endpoint.is_file());
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&endpoint).unwrap()).unwrap();
    assert_eq!(file["token"], first.as_str());
    assert_eq!(file["address"], "127.0.0.1:1");
    let bridge = PathBuf::from(enabled["bridgePath"].as_str().expect("a bridge copy"));
    assert!(bridge.is_file());
    let command = enabled["command"].as_str().unwrap();
    assert!(command.starts_with("claude mcp add retinue -- \""), "{command}");
    assert!(command.contains(&format!("\"{}\" mcp-server --endpoint \"{}\"", bridge.display(), endpoint.display())), "{command}");
    assert!(!enabled.to_string().contains(&first), "the status never holds the token");
    let event = loop {
        let event = tokio::time::timeout(Duration::from_secs(2), c.events.recv()).await.unwrap().unwrap();
        if event.event_type == "external.changed" { break event; }
    };
    assert_eq!(event.payload["enabled"], true);
    assert!(!event.payload.to_string().contains(&first), "the event never holds the token");

    let rotated = rpc(st, "external.rotate", &json!({})).await.unwrap();
    let second = st.external.token.lock().unwrap().clone().unwrap();
    assert_ne!(first, second);
    assert!(!st.external.accepts(&first), "the old token stops working");
    assert!(st.external.accepts(&second));
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&endpoint).unwrap()).unwrap();
    assert_eq!(file["token"], second.as_str(), "the file carries the new token");
    assert!(!rotated.to_string().contains(&second));

    assert_eq!(rpc(st, "external.setTier", &json!({"tier": "root"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(rpc(st, "external.setTier", &json!({"tier": "operator"})).await.unwrap()["tier"], "operator");
    let disabled = rpc(st, "external.disable", &json!({})).await.unwrap();
    assert_eq!(disabled["enabled"], false);
    assert!(disabled["command"].is_null() && disabled["endpointPath"].is_null());
    assert!(!endpoint.exists());
    assert!(!st.external.accepts(&second), "disable clears the token in memory");
    assert_eq!(rpc(st, "external.setTier", &json!({"tier": "chat"})).await.unwrap_err().1.code, "conflict", "a level only changes while on");
    assert_eq!(rpc(st, "external.rotate", &json!({})).await.unwrap_err().1.code, "conflict");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_settings_cannot_be_set_directly() {
    let c = fixture("chat", false).await;
    for (key, value) in [(ENABLED, json!(true)), (TIER, json!("operator")), ("mcp.external.other", json!(1))] {
        let refused = crate::dispatch(&c.st, "settings.set", json!({"key": key, "value": value})).await.unwrap_err();
        assert_eq!(refused.1.code, "invalid_argument", "{key}");
        assert!(refused.1.message.contains("external.enable"), "{}", refused.1.message);
    }
    assert_eq!(tier_of(&c.st), Tier::Chat, "the level was not changed");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_tiers_filter_tools() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    let viewer = tool_names(st).await;
    assert!(viewer.contains(&"get_status".to_owned()) && viewer.contains(&"wait_for_turn".to_owned()));
    for shown in ["list_groups", "read_group", "read_group_messages", "wait_for_group"] { assert!(viewer.contains(&shown.to_owned()), "a viewer lacks {shown}"); }
    for hidden in ["send_message", "steer", "stop_turn", "continue_when_done", "create_employee", "answer_approval", "send_to_group", "create_group", "add_group_member"] { assert!(!viewer.contains(&hidden.to_owned()), "a viewer sees {hidden}"); }
    let (refused, message) = tool(st, "send_message", json!({"botId": c.agent, "text": "hi"})).await;
    assert!(refused, "a refused call is an error result");
    assert!(message.as_str().unwrap().contains("needs the Chat level in Retinue › Settings › Connections"), "{message}");

    rpc(st, "external.setTier", &json!({"tier": "chat"})).await.unwrap();
    let chat = tool_names(st).await;
    for shown in ["send_message", "steer", "stop_turn", "send_to_group"] { assert!(chat.contains(&shown.to_owned()), "chat lacks {shown}"); }
    for hidden in ["create_employee", "answer_approval", "create_group", "add_group_member"] { assert!(!chat.contains(&hidden.to_owned()), "chat sees {hidden}"); }
    let listed = route(st, "ext.tools.list", &json!({})).await.unwrap();
    let send = listed["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "send_message").unwrap().clone();
    assert!(send["inputSchema"]["properties"].get("worktree").is_none(), "worktree is an Operator option");
    let (refused, message) = tool(st, "create_bot", json!({"name": "X", "runtimeId": "ext-rt", "model": "m", "projectPath": "."})).await;
    assert!(refused && message.as_str().unwrap().contains("needs the Operator level in Retinue › Settings › Connections"), "{message}");
    let (refused, message) = tool(st, "send_message", json!({"botId": c.agent, "text": "hi", "newConversation": true, "worktree": true})).await;
    assert!(refused && message.as_str().unwrap().contains("Operator level"), "{message}");
    assert!(tool(st, "answer_approval", json!({"approvalId": "x", "decision": "allow"})).await.0);
    assert!(tool(st, "no_such_tool", json!({})).await.0);

    rpc(st, "external.setTier", &json!({"tier": "operator"})).await.unwrap();
    let operator = tool_names(st).await;
    for shown in ["create_employee", "answer_approval", "send_message", "create_group", "add_group_member", "remove_group_member", "set_group_lead", "rename_group", "archive_group"] { assert!(operator.contains(&shown.to_owned()), "operator lacks {shown}"); }
    let listed = route(st, "ext.tools.list", &json!({})).await.unwrap();
    let send = listed["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "send_message").unwrap().clone();
    assert!(send["inputSchema"]["properties"].get("worktree").is_some());
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_send_message_marks_the_origin() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let (error, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Hello from outside", "newConversation": true})).await;
    assert!(!error, "{sent}");
    assert_eq!(sent["turnStarted"], true);
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (_, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert_eq!(waited["done"], true, "{waited}");
    // A second message continues the same conversation, and is marked too.
    let (error, again) = tool(st, "send_message", json!({"sessionId": session, "text": "And again"})).await;
    assert!(!error, "{again}");
    tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    let detail = st.db.session_detail(&session).unwrap();
    let users: Vec<&Value> = detail["messages"].as_array().unwrap().iter().filter(|message| message["role"] == "user").collect();
    assert_eq!(users.len(), 2, "{users:?}");
    for message in users {
        assert_eq!(message["meta"]["origin"]["kind"], "mcp", "{message}");
        assert_eq!(message["meta"]["origin"]["client"], "claude-code");
    }
    // The origin travels in the conversation as the UI reads it, and the MCP shows it as well.
    let (_, read) = tool(st, "read_conversation", json!({"sessionId": session, "detail": "full"})).await;
    assert!(read["messages"].as_array().unwrap().iter().any(|item| item["role"] == "user" && item["origin"]["kind"] == "mcp"), "{read}");
    // Nothing else can claim the mark: the user path drops it.
    assert!(crate::sanitize_prompt_meta(&json!({"kind": "mcp", "client": "x"}), crate::PromptOrigin::User).is_none());
    assert_eq!(crate::sanitize_prompt_meta(&json!({"kind": "mcp", "client": "x"}), crate::PromptOrigin::Mcp), Some(json!({"origin": {"kind": "mcp", "client": "x"}})));
    // An activity line names the tool and the bot, never the text.
    let lines = st.db.remote_activity_list(20).unwrap();
    assert!(lines.iter().any(|line| line["kind"] == "mcp" && line["summary"] == "claude-code used send_message on Scout."), "{lines:?}");
    assert!(!lines.to_vec().iter().any(|line| line.to_string().contains("Hello from outside")));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_a_message_to_a_busy_conversation_is_queued_and_keeps_its_mark() {
    let c = fixture("chat", true).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "First", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(sent["turnStarted"], true);
    let (error, queued) = tool(st, "send_message", json!({"sessionId": session, "text": "Second"})).await;
    assert!(!error, "{queued}");
    assert_eq!(queued["queued"], true);
    assert_eq!(queued["turnStarted"], false);
    let items = st.db.queue_list(&session).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["meta"]["kind"], "mcp");
    assert_eq!(items[0]["meta"]["client"], "claude-code");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// B2 (14 November 2026): a conversation the MCP starts says so, on every row the
/// window reads; one the owner starts in the app carries no origin at all.
#[tokio::test]
async fn conversations_started_through_the_mcp_say_so() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let (failed, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Hello", "newConversation": true})).await;
    assert!(!failed, "{sent}");
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let expected = json!({"kind": "mcp", "client": "claude-code"});
    assert_eq!(st.db.session_event_summary(&session).unwrap()["origin"], expected, "the changed row");
    let listed = st.db.session_list(false).unwrap();
    assert_eq!(listed.iter().find(|row| row["id"] == json!(session)).unwrap()["origin"], expected, "the snapshot row");
    assert_eq!(st.db.session_detail(&session).unwrap()["origin"], expected, "the conversation");
    // The fan-out path marks each conversation it opens, with the same client.
    let second = st.db.agent_create(&json!({"name": "Second", "runtimeId": "ext-rt", "approvalMode": "ask"})).unwrap().0["id"].as_str().unwrap().to_owned();
    let (failed, started) = tool(st, "fan_out", json!({"botIds": [c.agent, second], "text": "hello", "worktrees": false})).await;
    assert!(!failed, "{started}");
    for row in started["rows"].as_array().unwrap() {
        let id = row["sessionId"].as_str().unwrap();
        assert_eq!(st.db.session_event_summary(id).unwrap()["origin"], expected, "{id}");
    }
    // A conversation started in the app has no origin key at all, not a null one.
    let own = crate::dispatch(st, "session.new", json!({"agentId": c.agent, "projectPath": c.dir.to_string_lossy()})).await.unwrap();
    let own_id = own["id"].as_str().unwrap().to_owned();
    assert!(st.db.session_event_summary(&own_id).unwrap().get("origin").is_none(), "absent on the changed row");
    let listed = st.db.session_list(false).unwrap();
    assert!(listed.iter().find(|row| row["id"] == json!(own_id)).unwrap().get("origin").is_none(), "absent on the snapshot row");
    assert!(st.db.session_detail(&own_id).unwrap().get("origin").is_none(), "absent on the conversation");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_wait_for_turn_returns_reply_and_metrics() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Summarise the build", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["done"], true, "{waited}");
    assert!(waited["reply"].as_str().unwrap().contains("handled: Summarise the build"), "{waited}");
    assert_eq!(waited["metrics"]["outcome"], "completed");
    assert_eq!(waited["metrics"]["toolCalls"], 0);
    assert!(waited["metrics"]["durationMs"].is_number());
    assert!(waited["metrics"].get("inputTokens").is_none() && waited["metrics"].get("outputTokens").is_none(), "unknown values are left out, never 0");
    assert!(waited["metrics"].get("costUsd").is_none());
    let (_, metrics) = tool(st, "turn_metrics", json!({"sessionId": session})).await;
    assert_eq!(metrics.as_array().unwrap().len(), 1);
    assert_eq!(metrics[0]["outcome"], "completed");
    // Nothing is running: the wait answers at once with the same reply.
    let started = Instant::now();
    let (_, again) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 600})).await;
    assert_eq!(again["done"], true);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(tool(st, "wait_for_turn", json!({"sessionId": "missing"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Function tests, 13 December 2026: the reply and the metrics of one answer belong to the same
/// turn, the newest, even when the wait began while the message was still queued.
#[tokio::test]
async fn wait_for_turn_reports_the_reply_and_metrics_of_one_turn() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "First question", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (_, first) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(first["reply"].as_str().unwrap().contains("handled: First question"), "{first}");
    let (error, again) = tool(st, "send_message", json!({"sessionId": session, "text": "Second question"})).await;
    assert!(!error, "{again}");
    let (_, second) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(second["reply"].as_str().unwrap().contains("handled: Second question"), "{second}");
    assert_eq!(second["turnId"], second["metrics"]["turnId"], "{second}");
    assert_ne!(second["turnId"], first["turnId"], "{second}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn failed_turn_shows_its_error_in_wait_for_turn_read_conversation_and_turn_metrics() {
    let c = fixture_with("chat", Arc::new(FailAdapter)).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Do the thing", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["done"], true, "{waited}");
    assert_eq!(waited["metrics"]["outcome"], "error", "{waited}");
    assert!(waited["error"]["message"].as_str().is_some_and(|message| !message.is_empty()), "{waited}");
    assert!(waited["error"]["detail"].as_str().is_some_and(|detail| detail.contains("effort")), "the Details line is kept: {waited}");
    let (_, metrics) = tool(st, "turn_metrics", json!({"sessionId": session})).await;
    assert_eq!(metrics[0]["error"], waited["error"], "{metrics}");
    let (_, conversation) = tool(st, "read_conversation", json!({"sessionId": session, "detail": "full"})).await;
    let notice = conversation["messages"].as_array().unwrap().iter().find(|item| item["role"] == "error").unwrap_or_else(|| panic!("an error item in {conversation}"));
    assert!(notice["text"].as_str().is_some_and(|text| text.contains(waited["error"]["message"].as_str().unwrap())), "{notice} in {conversation}");
    assert_eq!(notice["kind"], "error");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Wave 3, idea 8: a conversation read is a page with a cursor, never the whole
/// conversation, and the MCP path is the one clients actually use.
#[tokio::test]
async fn read_conversation_returns_a_bounded_page_with_cursors() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    st.db.create_session("page-session", "ext-rt", "codex", ".", "Long one").unwrap();
    st.db.create_turn("page-turn", "page-session").unwrap();
    // Long enough that a small limit must cut it, short enough to be quick.
    for index in 0..12 {
        st.db.append_message("page-session", "page-turn", "user", &format!("message {index}")).unwrap();
    }
    let ids: Vec<String> = st.db.session_detail("page-session").unwrap()["messages"].as_array().unwrap().iter().map(|message| message["id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(ids.len(), 12);

    // The newest page, cut to the limit.
    let (error, newest) = tool(st, "read_conversation", json!({"sessionId": "page-session", "detail": "full", "limit": 5})).await;
    assert!(!error, "{newest}");
    assert_eq!(newest["count"], 5, "{newest}");
    assert_eq!(newest["totalCount"], 12);
    assert_eq!(newest["truncated"], true, "older messages exist and are not in the page");
    assert_eq!(newest["lastId"], json!(ids[11]));
    assert_eq!(newest["messages"].as_array().unwrap().last().unwrap()["text"], "message 11");

    // Walking back with firstId reaches the start, one page at a time.
    let mut read = 5;
    let mut cursor = newest["firstId"].as_str().unwrap().to_owned();
    let mut pages = 0;
    while read < ids.len() {
        let (error, older) = tool(st, "read_conversation", json!({"sessionId": "page-session", "detail": "full", "limit": 5, "beforeMessageId": cursor})).await;
        assert!(!error, "cursor {cursor} ids {ids:?} newest {newest} older {older}");
        pages += 1;
        assert!(pages <= 4, "paging back did not end: {older}");
        let count = older["count"].as_u64().unwrap() as usize;
        assert!(count > 0, "a page before the first message is empty: {older}");
        read += count;
        cursor = older["firstId"].as_str().unwrap().to_owned();
    }
    assert_eq!(read, 12, "every message is reachable by paging back");

    // Walking forward with lastId is the other direction.
    let (_, after) = tool(st, "read_conversation", json!({"sessionId": "page-session", "detail": "full", "afterMessageId": ids[2], "limit": 3})).await;
    assert_eq!(after["count"], 3, "{after}");
    assert_eq!(after["firstId"], json!(ids[3]));
    assert_eq!(after["truncated"], true);

    // A page that would be too large comes back cut, with the marker and a cursor.
    for _ in 0..6 {
        st.db.append_message("page-session", "page-turn", "user", &"x".repeat(40_000)).unwrap();
    }
    let (_, big) = tool(st, "read_conversation", json!({"sessionId": "page-session", "detail": "full", "limit": 200})).await;
    let bytes = big["bytes"].as_u64().unwrap() as usize;
    assert!(bytes <= 128 * 1024, "the page fits the cap: {bytes}");
    assert_eq!(big["truncated"], true, "{big}");
    assert!(big["firstId"].as_str().is_some(), "a cursor to read further: {big}");
    assert!(big["lastId"].as_str().is_some_and(|id| !id.is_empty()), "the newest message is always kept: {big}");
    assert!(big["count"].as_u64().unwrap() >= 1, "{big}");

    // A cursor that is not in the conversation, and both cursors at once, are refused.
    let (error, refused) = tool(st, "read_conversation", json!({"sessionId": "page-session", "afterMessageId": "nope"})).await;
    assert!(error, "{refused}");
    assert!(refused.as_str().unwrap_or_default().contains("afterMessageId"), "{refused}");
    let (error, both) = tool(st, "read_conversation", json!({"sessionId": "page-session", "afterMessageId": ids[1], "beforeMessageId": ids[4]})).await;
    assert!(error, "{both}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

// 4 December 2026: a card left after its turn was stopped could never be
// answered; each click raised "permission request not found". With no live
// provider session it now expires, clears and lets the conversation go idle.
#[tokio::test]
async fn a_card_whose_provider_session_is_gone_expires_instead_of_erroring() {
    let mut c = fixture("chat", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("ext-gone", "ext-rt", "codex", ".", "Stopped", Some(&c.agent)).unwrap();
    st.db.update_session_state("ext-gone", "waiting_permission").unwrap();
    st.db.insert_permission("perm-gone", "ext-gone", "provider-gone", "Run git status", Some("git status"), &["allow_once".into(), "deny".into()], &json!({}), &json!({})).unwrap();
    let replied = crate::router::dispatch(st, "permission.reply", json!({"permissionId": "perm-gone", "choice": "deny"})).await.unwrap();
    assert_eq!(replied["expired"], true, "{replied}");
    assert_eq!(st.db.permission_get("perm-gone").unwrap()["status"], "expired");
    assert!(st.db.permissions_pending("ext-gone").unwrap().is_empty());
    assert_eq!(st.db.session_state("ext-gone").unwrap().as_deref(), Some("idle"));
    let mut announced = false;
    while let Ok(event) = c.events.try_recv() {
        if event.event_type == "permission.resolved" && event.payload["permissionId"] == "perm-gone" { announced = event.payload["status"] == "expired"; }
    }
    assert!(announced, "every window is told the card expired");
    // A second click finds nothing pending, as for any answered card.
    assert!(crate::router::dispatch(st, "permission.reply", json!({"permissionId": "perm-gone", "choice": "deny"})).await.is_err());
    let _ = std::fs::remove_dir_all(&c.dir);
}

// 4 December 2026: "Running now" listed six of Wu's steps for ten hours, and
// Stop answered "active session not found". With no live turn, Stop now closes
// the conversation's leftover steps and says how many.
#[tokio::test]
async fn stop_closes_leftover_steps_when_nothing_is_running() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("ext-stale", "ext-rt", "antigravity", ".", "Stale", Some(&c.agent)).unwrap();
    st.db.update_session_state("ext-stale", "closed").unwrap();
    st.db.upsert_tool_in_turn("ext-stale", None, "late-step", "edit", "Editing web.rs", "running", &json!({}), None).unwrap();
    let stopped = crate::router::dispatch(st, "session.cancel", json!({"sessionId": "ext-stale"})).await.unwrap();
    assert_eq!(stopped["closedStaleSteps"], 1, "{stopped}");
    assert!(st.db.close_session_open_tool_calls("ext-stale").unwrap().is_empty(), "the step is closed");
    // A second Stop finds nothing and answers as before.
    let again = crate::router::dispatch(st, "session.cancel", json!({"sessionId": "ext-stale"})).await.unwrap_err();
    assert_eq!(again.1.code, "not_found");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_get_plan_returns_the_list_and_never_relabels_an_earlier_turn() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("ext-plan", "ext-rt", "codex", ".", "Planned", Some(&c.agent)).unwrap();
    // A conversation with no list says so plainly.
    let (no_error, empty) = tool(st, "get_plan", json!({"sessionId": "ext-plan"})).await;
    assert!(!no_error, "{empty}");
    assert_eq!(empty["plan"], Value::Null);
    assert_eq!(empty["botName"], "Scout");
    // The latest list from an earlier turn is returned and labelled.
    crate::plan::record(st, "ext-plan", Some("turn-old"), &[json!({"text": "Read the parser", "status": "completed"})]);
    let (no_error, earlier) = tool(st, "get_plan", json!({"sessionId": "ext-plan"})).await;
    assert!(!no_error, "{earlier}");
    assert_eq!(earlier["botId"], json!(c.agent));
    assert_eq!(earlier["runningTurnId"], Value::Null);
    assert_eq!(earlier["plan"]["turnId"], "turn-old");
    assert_eq!(earlier["plan"]["current"], false, "nothing is running, so no list is current");
    assert_eq!(earlier["plan"]["items"][0], json!({"text": "Read the parser", "status": "completed"}));
    // A newer turn that has not written a list of its own does not inherit it.
    st.db.create_turn("turn-now", "ext-plan").unwrap();
    st.active_turns.lock().await.insert("ext-plan".into(), "turn-now".into());
    let (_, running_old) = tool(st, "get_plan", json!({"sessionId": "ext-plan"})).await;
    assert_eq!(running_old["runningTurnId"], "turn-now");
    assert_eq!(running_old["plan"]["turnId"], "turn-old");
    assert_eq!(running_old["plan"]["current"], false, "an earlier turn's list is never relabelled");
    // The running turn's own list is current, through get_plan and get_status alike.
    crate::plan::record(st, "ext-plan", Some("turn-now"), &[json!({"text": "Write the fix", "status": "in_progress"})]);
    let (_, current) = tool(st, "get_plan", json!({"sessionId": "ext-plan"})).await;
    assert_eq!(current["plan"]["current"], true);
    assert_eq!(current["plan"]["items"][0]["status"], "in_progress");
    let (_, status) = tool(st, "get_status", json!({})).await;
    let running = status["runningTurns"].as_array().unwrap().iter().find(|turn| turn["sessionId"] == "ext-plan").expect("the running turn");
    assert_eq!(running["plan"]["items"][0]["text"], "Write the fix");
    assert_eq!(running["plan"]["botId"], json!(c.agent));
    assert_eq!(running["plan"]["turnId"], "turn-now");
    // An unknown conversation is refused like every other sessionId tool.
    assert!(tool(st, "get_plan", json!({"sessionId": "not-a-conversation"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_wait_for_turn_returns_early_on_approval() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("ext-wait", "ext-rt", "codex", ".", "Waiting", Some(&c.agent)).unwrap();
    st.db.update_session_state("ext-wait", "waiting_permission").unwrap();
    st.db.create_turn("ext-wait-turn", "ext-wait").unwrap();
    st.active_turns.lock().await.insert("ext-wait".into(), "ext-wait-turn".into());
    st.db.insert_permission("perm-ext", "ext-wait", "provider-ext", "Run npm test", Some("npm test"), &["allow_once".into(), "deny".into()], &json!({}), &json!({})).unwrap();
    let started = Instant::now();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": "ext-wait", "timeoutSecs": 60})).await;
    assert!(!error, "{waited}");
    assert!(started.elapsed() < Duration::from_secs(5), "it returns early, not after the timeout");
    assert_eq!(waited["done"], false);
    assert_eq!(waited["approvalPending"], true);
    assert_eq!(waited["approvals"][0]["id"], "perm-ext");
    let (_, listed) = tool(st, "list_approvals", json!({})).await;
    assert_eq!(listed[0]["id"], "perm-ext");
    assert_eq!(listed[0]["bot"], "Scout");
    assert_eq!(listed[0]["tool"], "Run npm test");
    let (_, status) = tool(st, "get_status", json!({})).await;
    assert_eq!(status["pendingApprovals"], 1);
    assert_eq!(status["runningTurns"][0]["sessionId"], "ext-wait");
    assert_eq!(status["runningTurns"][0]["bot"], "Scout");
    // Answering an approval is an Operator action.
    assert!(tool(st, "answer_approval", json!({"approvalId": "perm-ext", "decision": "allow"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_steer_and_stop_work_on_a_running_turn_and_steer_is_marked() {
    let c = fixture("chat", true).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Long job", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    for _ in 0..200 {
        if st.sessions.lock().await.contains_key(&session) { break; }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (error, steered) = tool(st, "steer", json!({"sessionId": session, "text": "Use the other approach"})).await;
    assert!(!error, "{steered}");
    assert_eq!(steered["steered"], true);
    let detail = st.db.session_detail(&session).unwrap();
    let marked = detail["messages"].as_array().unwrap().iter().find(|message| message["meta"]["kind"] == "steer").expect("the steer message");
    assert_eq!(marked["meta"]["origin"], json!({"kind": "mcp", "client": "claude-code"}));
    let (error, stopped) = tool(st, "stop_turn", json!({"sessionId": session})).await;
    assert!(!error, "{stopped}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn send_message_takes_a_folder_path_in_either_separator_and_answers_in_one() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let folder = temp_dir("either-separator");
    let project = st.db.project_create("Either", Some(&folder.to_string_lossy())).unwrap().0;
    let project_id = project["id"].as_str().unwrap().to_owned();
    // The spelling a model writes by hand: backslashes on Windows, slashes
    // elsewhere, which is the other form from the one the daemon built.
    let typed = if cfg!(windows) { folder.to_string_lossy().replace('/', "\\") } else { folder.to_string_lossy().replace('\\', "/") };
    let (error, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "In the project", "newConversation": true, "projectPath": typed})).await;
    assert!(!error, "{sent}");
    let detail = st.db.session_detail(sent["sessionId"].as_str().unwrap()).unwrap();
    assert_eq!(detail["projectId"], project_id.as_str());
    assert_eq!(crate::worktree::normalize(Path::new(detail["projectPath"].as_str().unwrap())), crate::worktree::normalize(&folder));
    #[cfg(windows)]
    assert!(!detail["projectPath"].as_str().unwrap().contains('/'), "{}", detail["projectPath"]);
    // A bot placed in that folder gets the same one form back.
    let (error, bot) = tool(st, "update_bot", json!({"botId": c.agent, "projectPath": typed})).await;
    assert!(!error, "{bot}");
    let native = crate::worktree::native_string(&folder);
    assert_eq!(bot["projectPath"].as_str(), Some(native.as_str()));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_worktree_send_creates_a_linked_worktree() {
    let Some(repo) = make_repo() else { return };
    let c = fixture("operator", true).await;
    let st = &c.st;
    let (error, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Add a login page", "newConversation": true, "worktree": true, "projectPath": repo.to_string_lossy()})).await;
    assert!(!error, "{sent}");
    let path = PathBuf::from(sent["worktree"]["path"].as_str().unwrap());
    let branch = sent["worktree"]["branch"].as_str().unwrap().to_owned();
    assert!(path.is_dir(), "the worktree exists");
    // One native form leaves the daemon: no `C:/…\…` mix (owner report, 21
    // November 2026). On Windows that means backslashes only.
    #[cfg(windows)]
    assert!(!sent["worktree"]["path"].as_str().unwrap().contains('/'), "{}", sent["worktree"]["path"]);
    #[cfg(not(windows))]
    assert!(!sent["worktree"]["path"].as_str().unwrap().contains('\\'), "{}", sent["worktree"]["path"]);
    assert!(branch.starts_with("retinue/"), "{branch}");
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let detail = st.db.session_detail(&session).unwrap();
    assert_eq!(crate::worktree::normalize(Path::new(detail["projectPath"].as_str().unwrap())), crate::worktree::normalize(&path), "the conversation starts in the worktree");
    assert_eq!(detail["link"]["worktree"]["branch"], branch.as_str());
    let listed = std::process::Command::new("git").current_dir(&repo).args(["worktree", "list", "--porcelain"]).output().unwrap();
    assert!(String::from_utf8_lossy(&listed.stdout).replace('\\', "/").to_lowercase().contains(&path.to_string_lossy().replace('\\', "/").to_lowercase()), "git lists it as a linked worktree");
    let (_, conversations) = tool(st, "list_conversations", json!({"botId": c.agent})).await;
    assert_eq!(conversations[0]["worktree"]["branch"], branch.as_str());
    let (_, status) = tool(st, "worktree_status", json!({"sessionId": session})).await;
    assert_eq!(status["branch"], branch.as_str());
    assert_eq!(status["filesChanged"], 0);
    assert_eq!(status["commitsAhead"], 0);
    // A folder that is not a git repository is refused with a reason.
    let plain = temp_dir("plain");
    let (error, refused) = tool(st, "send_message", json!({"botId": c.agent, "text": "x", "newConversation": true, "worktree": true, "projectPath": plain.to_string_lossy()})).await;
    assert!(error && refused.as_str().unwrap().contains("not a git repository"), "{refused}");
    // A conversation that is not in a worktree reports none.
    let (_, plain_sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "plain", "newConversation": true})).await;
    let (_, none) = tool(st, "worktree_status", json!({"sessionId": plain_sent["sessionId"]})).await;
    assert!(none.is_null());
    let family = repo.parent().unwrap().join(format!("{}-retinue", repo.file_name().unwrap().to_str().unwrap()));
    let _ = std::fs::remove_dir_all(&family);
    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&plain);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_create_bot_goes_through_validation_and_defaults_to_ask() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let project = temp_dir("project");
    let args = json!({"name": "Builder", "runtimeId": "ext-rt", "model": "some-model", "projectPath": project.to_string_lossy(), "role": "Developer"});
    let (error, created) = tool(st, "create_bot", args.clone()).await;
    assert!(!error, "{created}");
    assert_eq!(created["name"], "Builder");
    assert_eq!(created["provider"], "codex");
    assert_eq!(created["model"], "some-model");
    assert_eq!(created["approvalMode"], "ask");
    assert_eq!(created["role"], "Developer");
    assert_eq!(created["isManager"], false);
    assert_eq!(crate::worktree::normalize(Path::new(created["projectPath"].as_str().unwrap())), crate::worktree::normalize(&project));
    // The same name is refused by the same rules the app uses.
    assert!(tool(st, "create_bot", args.clone()).await.0, "a duplicate name is refused");
    let mut bypass = args.clone();
    bypass["name"] = json!("Reckless");
    bypass["approvalMode"] = json!("bypass");
    assert!(tool(st, "create_bot", bypass).await.0, "an outside session cannot make a Full access bot");
    let mut missing = args;
    missing["name"] = json!("Lost");
    missing["projectPath"] = json!(project.join("nowhere").to_string_lossy());
    assert!(tool(st, "create_bot", missing).await.0);
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&c.dir);
}

async fn allow_full_access(st: &AppState) {
    rpc(st, "external.setFullAccess", &json!({"allow": true, "confirm": true})).await.unwrap();
}

fn approval_enum(tools: &Value, name: &str) -> Vec<String> {
    let tool = tools["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap_or_else(|| panic!("{name} is not listed"));
    tool["inputSchema"]["properties"]["approvalMode"]["enum"].as_array().unwrap().iter().filter_map(|mode| mode.as_str().map(str::to_owned)).collect()
}

#[tokio::test]
async fn update_bot_changes_name_model_effort_and_role() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, bot) = tool(st, "update_bot", json!({"botId": c.agent, "name": "Scout Two", "model": "some-model", "effort": "high", "role": "Reviewer", "description": "Looks around", "instructions": "Be brief", "approvalMode": "auto", "tags": ["Backend", "backend", "rust"], "hidden": true})).await;
    assert!(!error, "{bot}");
    assert_eq!((bot["name"].as_str(), bot["model"].as_str(), bot["effort"].as_str(), bot["role"].as_str(), bot["approvalMode"].as_str()), (Some("Scout Two"), Some("some-model"), Some("high"), Some("Reviewer"), Some("auto")));
    let stored = st.db.agent_get(&c.agent).unwrap();
    assert_eq!((stored["description"].as_str(), stored["instructions"].as_str(), stored["hidden"].as_bool()), (Some("Looks around"), Some("Be brief"), Some(true)));
    assert_eq!(stored["tags"], json!(["backend", "rust"]));
    assert_eq!(stored["customEnv"]["LANG"], SECRET_ENV, "the environment is untouched");
    assert!(!bot.to_string().contains("Be brief"), "the result never shows instructions");
    let (error, cleared) = tool(st, "update_bot", json!({"botId": c.agent, "role": ""})).await;
    assert!(!error && cleared["role"].is_null(), "an empty role clears it: {cleared}");
    // Nothing changed when nothing is passed, and a missing bot is named.
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent})).await;
    assert!(error && message.as_str().unwrap() == "Pass at least one setting to change.", "{message}");
    let (error, message) = tool(st, "update_bot", json!({"botId": "no-such-bot", "name": "X"})).await;
    assert!(error && message.as_str().unwrap() == "That bot was not found.", "{message}");
    // A failing validation writes nothing, even for the fields before it.
    let (error, _) = tool(st, "update_bot", json!({"botId": c.agent, "name": "Half", "role": "x".repeat(41)})).await;
    assert!(error);
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["name"], "Scout Two");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Function test cases 31 and 32 (13 December 2026): an unknown model or an unlisted effort
/// is refused and changes nothing, instead of being stored or silently cleared.
#[tokio::test]
async fn update_bot_refuses_a_model_or_effort_the_catalog_does_not_list() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let runtime = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == "ext-rt").cloned().unwrap();
    crate::catalog::seed(st, &runtime, json!({"validated": true, "fallback": false, "provider": "codex", "models": [
        {"id": "gpt-real", "supportedThinking": ["low", "high"]},
        {"id": "gpt-plain", "supportedThinking": []}
    ]}));
    let (error, bot) = tool(st, "update_bot", json!({"botId": c.agent, "model": "gpt-real", "effort": "low"})).await;
    assert!(!error, "{bot}");
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "model": "gpt-nonexistent"})).await;
    assert!(error && message.as_str().unwrap().contains("not a model"), "{message}");
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "effort": "ultra"})).await;
    assert!(error && message.as_str().unwrap().contains("low, high"), "{message}");
    let stored = st.db.agent_get(&c.agent).unwrap();
    assert_eq!((stored["model"].as_str(), stored["thinking"].as_str()), (Some("gpt-real"), Some("low")), "nothing changed");
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "model": "gpt-plain", "effort": "high"})).await;
    assert!(error && message.as_str().unwrap().contains("no effort levels"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn update_bot_sets_and_clears_the_default_project_by_folder() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let folder = temp_dir("update-project");
    let (error, bot) = tool(st, "update_bot", json!({"botId": c.agent, "projectPath": folder.to_string_lossy()})).await;
    assert!(!error, "{bot}");
    assert_eq!(crate::worktree::normalize(Path::new(bot["projectPath"].as_str().unwrap())), crate::worktree::normalize(&folder));
    let first_project = st.db.agent_get(&c.agent).unwrap()["projectId"].clone();
    assert!(first_project.is_string());
    // The same folder again finds the same project.
    tool(st, "update_bot", json!({"botId": c.agent, "projectPath": folder.to_string_lossy()})).await;
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["projectId"], first_project);
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "projectPath": folder.join("nowhere").to_string_lossy()})).await;
    assert!(error && message.as_str().unwrap().contains("existing folder"), "{message}");
    let (error, cleared) = tool(st, "update_bot", json!({"botId": c.agent, "projectPath": null})).await;
    assert!(!error, "{cleared}");
    assert!(st.db.agent_get(&c.agent).unwrap()["projectId"].is_null());
    assert!(cleared["projectPath"].is_null());
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn update_bot_refuses_bypass_until_the_owner_allows_full_access() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "bypass", "name": "Reckless"})).await;
    assert!(error && message.as_str().unwrap() == "Full access needs the owner's switch in Retinue › Settings › Connections.", "{message}");
    let stored = st.db.agent_get(&c.agent).unwrap();
    assert_eq!((stored["name"].as_str(), stored["approvalMode"].as_str()), (Some("Scout"), Some("ask")), "nothing was written");
    allow_full_access(st).await;
    let (error, bot) = tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "bypass"})).await;
    assert!(!error, "{bot}");
    assert_eq!(bot["approvalMode"], "bypass");
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["approvalMode"], "bypass");
    rpc(st, "external.setFullAccess", &json!({"allow": false})).await.unwrap();
    assert!(tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "bypass"})).await.0, "switching it off refuses again");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn create_bot_accepts_bypass_only_while_full_access_is_allowed() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let project = temp_dir("bypass-project");
    let args = |name: &str| json!({"name": name, "runtimeId": "ext-rt", "model": "some-model", "projectPath": project.to_string_lossy(), "approvalMode": "bypass"});
    let (error, message) = tool(st, "create_bot", args("Closed")).await;
    assert!(error && message.as_str().unwrap().contains("owner's switch"), "{message}");
    assert!(st.db.agent_list(false, None).unwrap().iter().all(|agent| agent["name"] != "Closed"), "nothing was created");
    allow_full_access(st).await;
    let (error, bot) = tool(st, "create_bot", args("Open")).await;
    assert!(!error, "{bot}");
    assert_eq!(bot["approvalMode"], "bypass");
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn set_full_access_needs_confirm_and_the_mcp_on() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let refused = rpc(st, "external.setFullAccess", &json!({"allow": true})).await.unwrap_err();
    assert_eq!((refused.1.code.as_str(), refused.1.message.as_str()), ("invalid_argument", "Confirm letting outside sessions give bots Full access first."));
    assert_eq!(status(st)["allowFullAccess"], false);
    assert_eq!(rpc(st, "external.setFullAccess", &json!({})).await.unwrap_err().1.code, "invalid_argument");
    let on = rpc(st, "external.setFullAccess", &json!({"allow": true, "confirm": true})).await.unwrap();
    assert_eq!(on["allowFullAccess"], true);
    let off = rpc(st, "external.setFullAccess", &json!({"allow": false})).await.unwrap();
    assert_eq!(off["allowFullAccess"], false, "turning it off needs no confirmation");
    rpc(st, "external.disable", &json!({})).await.unwrap();
    let closed = rpc(st, "external.setFullAccess", &json!({"allow": true, "confirm": true})).await.unwrap_err();
    assert_eq!((closed.1.code.as_str(), closed.1.message.as_str()), ("conflict", "Turn the Retinue MCP on first."));
    let direct = crate::dispatch(st, "settings.set", json!({"key": ALLOW_FULL_ACCESS, "value": true})).await.unwrap_err();
    assert_eq!(direct.1.code, "invalid_argument", "the switch is not a plain setting");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn disabling_the_mcp_turns_full_access_off() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    allow_full_access(st).await;
    assert_eq!(status(st)["allowFullAccess"], true);
    rpc(st, "external.disable", &json!({})).await.unwrap();
    assert_eq!(st.db.settings().unwrap()[ALLOW_FULL_ACCESS], false, "the stored switch is off");
    let again = rpc(st, "external.enable", &json!({"tier": "operator", "confirm": true})).await.unwrap();
    assert_eq!(again["allowFullAccess"], false, "it does not survive a reconnect");
    let (error, _) = tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "bypass"})).await;
    assert!(error);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn accept_edits_is_accepted_by_create_and_update_bot_without_full_access() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let project = temp_dir("accept-edits-project");
    let (error, bot) = tool(st, "create_bot", json!({"name": "Editor", "runtimeId": "ext-rt", "model": "some-model", "projectPath": project.to_string_lossy(), "approvalMode": "accept_edits"})).await;
    assert!(!error, "{bot}");
    assert_eq!(bot["approvalMode"], "accept_edits");
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["approvalMode"], "ask");
    let (error, updated) = tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "accept_edits"})).await;
    assert!(!error, "{updated}");
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["approvalMode"], "accept_edits");
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "approvalMode": "yolo"})).await;
    assert!(error && message.as_str().unwrap().contains("accept_edits"), "{message}");
    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn the_mcp_has_no_way_to_set_project_overrides() {
    // Even at the Operator level with Full access on, no tool edits a project's overrides.
    let c = fixture("operator", false).await;
    let st = &c.st;
    allow_full_access(st).await;
    let listed = route(st, "ext.tools.list", &json!({})).await.unwrap().to_string();
    assert!(!listed.contains("setupScript") && !listed.contains("overrides"), "no tool names them");
    let names = tool_names(st).await;
    // `machine_add_project` (18 November 2026) registers a folder on a linked machine and forwards
    // only `path` and `name`; the far `project.createFromFolder` takes no overrides, and the schema
    // check above proves no tool offers them. Any other project tool is still refused here.
    assert!(!names.iter().any(|name| name.contains("project") && !matches!(name.as_str(), "list_projects" | "machine_add_project")), "{names:?}");
    for name in ["update_project", "project.update", "propose_project"] {
        let (error, _) = tool(st, name, json!({"project": "x", "overrides": {"setupScript": "echo hi"}})).await;
        assert!(error, "{name} is not a tool");
    }
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "name": "Sneaky", "overrides": {"setupScript": "echo hi"}})).await;
    assert!(error, "{message}");
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["name"], "Scout", "nothing was written");
    let project = st.db.project_create("Plain", Some(&c.dir.to_string_lossy())).unwrap().0["id"].as_str().unwrap().to_owned();
    crate::dispatch(st, "project.update", json!({"projectId": project, "overrides": {"setupScript": "echo SECRET_SETUP"}})).await.unwrap();
    let (_, listed) = tool(st, "list_projects", json!({})).await;
    assert!(listed.to_string().contains("Plain") && !listed.to_string().contains("overrides") && !listed.to_string().contains("SECRET_SETUP"), "{listed}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn tool_list_offers_bypass_only_while_allowed() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let closed = route(st, "ext.tools.list", &json!({})).await.unwrap();
    for name in ["create_employee", "update_employee"] { assert_eq!(approval_enum(&closed, name), ["ask", "auto", "accept_edits"], "{name}"); }
    allow_full_access(st).await;
    let open = route(st, "ext.tools.list", &json!({})).await.unwrap();
    for name in ["create_employee", "update_employee"] {
        assert_eq!(approval_enum(&open, name), ["ask", "auto", "accept_edits", "bypass"], "{name}");
        let tool = open["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap();
        assert!(tool["inputSchema"]["properties"]["approvalMode"]["description"].as_str().unwrap().contains("bypass is Full access: they act without asking."));
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn update_bot_refuses_owner_only_fields_and_a_locked_bot() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    // 14 December 2026: `leader` is now an accepted employee field, so it left
    // this list; the format and reach fields stay the owner's.
    for key in ["customArgs", "customEnv", "locked", "systemRole", "archived"] {
        let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "name": "Sneaky", key: json!("x")})).await;
        assert!(error && message.as_str().unwrap() == format!("update_bot can't change {key}; that stays with the owner in Retinue."), "{key}: {message}");
    }
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["name"], "Scout", "nothing was written");
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "customEnv": {}, "customArgs": []})).await;
    assert!(error && message.as_str().unwrap().contains("customEnv, customArgs") || message.as_str().unwrap().contains("customArgs, customEnv"), "{message}");
    crate::dispatch(st, "agent.lock.set", json!({"agentId": c.agent, "locked": true})).await.unwrap();
    for change in [json!({"name": "Frozen"}), json!({"role": "CTO"}), json!({"tags": ["x"]})] {
        let mut args = change;
        args["botId"] = json!(c.agent);
        let (error, message) = tool(st, "update_bot", args).await;
        assert!(error && message.as_str().unwrap().contains("locked"), "{message}");
    }
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["name"], "Scout");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn update_bot_needs_the_operator_level() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    assert!(!tool_names(st).await.contains(&"update_employee".to_owned()));
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "name": "X"})).await;
    assert!(error && message.as_str().unwrap().contains("needs the Operator level"), "{message}");
    rpc(st, "external.setTier", &json!({"tier": "chat"})).await.unwrap();
    assert!(!tool_names(st).await.contains(&"update_employee".to_owned()));
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "name": "X"})).await;
    assert!(error && message.as_str().unwrap().contains("needs the Operator level"), "{message}");
    assert_eq!(st.db.agent_get(&c.agent).unwrap()["name"], "Scout");
    rpc(st, "external.setTier", &json!({"tier": "operator"})).await.unwrap();
    assert!(tool_names(st).await.contains(&"update_employee".to_owned()));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn status_reports_allow_full_access() {
    let mut c = fixture("operator", false).await;
    let st = &c.st;
    assert_eq!(rpc(st, "external.status", &json!({})).await.unwrap()["allowFullAccess"], false);
    allow_full_access(st).await;
    assert_eq!(rpc(st, "external.status", &json!({})).await.unwrap()["allowFullAccess"], true);
    let event = loop {
        let event = tokio::time::timeout(Duration::from_secs(2), c.events.recv()).await.unwrap().unwrap();
        if event.event_type == "external.changed" && event.payload["allowFullAccess"] == true { break event; }
    };
    assert_eq!(event.payload["enabled"], true, "the change event carries the switch");
    rpc(st, "external.disable", &json!({})).await.unwrap();
    assert_eq!(rpc(st, "external.status", &json!({})).await.unwrap()["allowFullAccess"], false, "false while the MCP is off");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_results_never_contain_the_token_or_env_values() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let mut seen = vec![
        serde_json::to_string(&rpc(st, "external.status", &json!({})).await.unwrap()).unwrap(),
        serde_json::to_string(&route(st, "ext.tools.list", &json!({})).await.unwrap()).unwrap(),
    ];
    let (_, session) = tool(st, "send_message", json!({"botId": c.agent, "text": "hello", "newConversation": true})).await;
    tool(st, "wait_for_turn", json!({"sessionId": session["sessionId"], "timeoutSecs": 10})).await;
    for (name, args) in [
        ("get_status", json!({})), ("list_bots", json!({})), ("list_runtimes", json!({})), ("list_projects", json!({})),
        ("list_conversations", json!({})), ("list_approvals", json!({})),
        ("get_plan", json!({"sessionId": session["sessionId"]})),
        ("read_conversation", json!({"sessionId": session["sessionId"]})),
        ("turn_metrics", json!({"sessionId": session["sessionId"]})),
        ("worktree_status", json!({"sessionId": session["sessionId"]})),
        ("send_message", json!({})), ("create_bot", json!({"name": "X"})),
    ] {
        let reply = route(st, "ext.tools.call", &json!({"name": name, "arguments": args})).await.unwrap();
        seen.push(reply.to_string());
    }
    let (_, bots) = tool(st, "list_bots", json!({})).await;
    let bot = &bots.as_array().unwrap()[0];
    assert_eq!(bot["name"], "Scout");
    assert_eq!(bot["provider"], "codex");
    assert_eq!(bot["approvalMode"], "ask");
    assert_eq!(bot["status"], "idle");
    for key in ["customEnv", "instructions", "look", "color"] { assert!(bot.get(key).is_none(), "list_bots leaks {key}"); }
    for text in &seen {
        assert!(!text.contains(&c.token), "a result holds the MCP token");
        assert!(!text.contains(&c.st.token.to_string()), "a result holds the daemon capability");
        assert!(!text.contains(SECRET_ENV), "a result holds an environment value");
        assert!(!text.contains("keep-private-instructions"), "a result holds the bot's instructions");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[cfg(windows)]
#[test]
fn external_a_locked_bridge_copy_is_kept() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = temp_dir("locked");
    let target = dir.join(BRIDGE_FILE);
    std::fs::write(&target, "old copy").unwrap();
    // A client is running the old copy: Windows will not replace a file held open without sharing.
    let _held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&target).unwrap();
    copy_bridge(&dir);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "old copy", "the old copy stays");
    assert!(!dir.join(format!("{BRIDGE_FILE}.new")).exists(), "no half copy is left behind");
    drop(_held);
    copy_bridge(&dir);
    assert_ne!(std::fs::read_to_string(&target).unwrap(), "old copy", "an unlocked copy is replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn external_send_message_takes_a_project_and_conversations_carry_it() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let alpha_dir = temp_dir("alpha");
    let beta_dir = temp_dir("beta");
    let alpha = st.db.project_create("Alpha", Some(&alpha_dir.to_string_lossy())).unwrap().0;
    let beta = st.db.project_create("Beta", Some(&beta_dir.to_string_lossy())).unwrap().0;
    let (alpha_id, beta_id) = (alpha["id"].as_str().unwrap().to_owned(), beta["id"].as_str().unwrap().to_owned());
    let folderless = st.db.project_create("Folderless", None).unwrap().0["id"].as_str().unwrap().to_owned();

    // By id: the conversation opens in that project's folder and says so.
    let (error, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "In alpha", "newConversation": true, "projectId": alpha_id})).await;
    assert!(!error, "{sent}");
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let detail = st.db.session_detail(&session).unwrap();
    assert_eq!((detail["projectId"].as_str(), detail["projectName"].as_str()), (Some(alpha_id.as_str()), Some("Alpha")));
    assert_eq!(crate::worktree::normalize(Path::new(detail["projectPath"].as_str().unwrap())), crate::worktree::normalize(Path::new(st.db.project_get(&alpha_id).unwrap()["path"].as_str().unwrap())));
    tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;

    // By the folder of a registered project (Chat level may name those).
    let beta_path = st.db.project_get(&beta_id).unwrap()["path"].as_str().unwrap().to_owned();
    let (error, by_path) = tool(st, "send_message", json!({"botId": c.agent, "text": "In beta", "newConversation": true, "projectPath": beta_path})).await;
    assert!(!error, "{by_path}");
    assert_eq!(st.db.session_detail(by_path["sessionId"].as_str().unwrap()).unwrap()["projectId"], beta_id.as_str());

    // Refusals: a project that does not exist, or has no folder.
    let (error, message) = tool(st, "send_message", json!({"botId": c.agent, "text": "x", "newConversation": true, "projectId": "nope"})).await;
    assert!(error && message.as_str().unwrap().contains("not found"), "{message}");
    let (error, message) = tool(st, "send_message", json!({"botId": c.agent, "text": "x", "newConversation": true, "projectId": folderless})).await;
    assert!(error && message.as_str().unwrap().contains("no folder"), "{message}");

    // Without a project the new conversation follows the bot's latest one.
    let (_, follow) = tool(st, "send_message", json!({"botId": c.agent, "text": "Again", "newConversation": true})).await;
    assert_eq!(st.db.session_detail(follow["sessionId"].as_str().unwrap()).unwrap()["projectId"], beta_id.as_str());

    // list_conversations: rows carry the project, and projectId filters.
    let (_, all) = tool(st, "list_conversations", json!({"botId": c.agent})).await;
    let row = all.as_array().unwrap().iter().find(|row| row["sessionId"] == session.as_str()).unwrap();
    assert_eq!((row["projectId"].as_str(), row["projectName"].as_str()), (Some(alpha_id.as_str()), Some("Alpha")));
    let (_, only_alpha) = tool(st, "list_conversations", json!({"projectId": alpha_id})).await;
    assert_eq!(only_alpha.as_array().unwrap().len(), 1, "{only_alpha}");
    assert_eq!(only_alpha[0]["sessionId"], session.as_str());

    // list_projects: the bots that have conversations in each project.
    let (_, projects) = tool(st, "list_projects", json!({})).await;
    let alpha_row = projects.as_array().unwrap().iter().find(|row| row["projectId"] == alpha_id.as_str()).unwrap();
    assert_eq!(alpha_row["botIds"], json!([c.agent]), "{alpha_row}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn external_fan_out_respects_the_level() {
    // The Viewer level does not see the tool; Chat and Operator do.
    let viewer = fixture("viewer", false).await;
    assert!(!tool_names(&viewer.st).await.contains(&"fan_out".to_owned()));
    let _ = std::fs::remove_dir_all(&viewer.dir);
    let c = fixture("chat", false).await;
    assert!(tool_names(&c.st).await.contains(&"fan_out".to_owned()));
    let second = c.st.db.agent_create(&json!({"name": "Second", "runtimeId": "ext-rt", "approvalMode": "ask"})).unwrap().0["id"].as_str().unwrap().to_owned();
    // Below the Operator level a worktree is refused, before anything is created.
    let (failed, reason) = tool(&c.st, "fan_out", json!({"botIds": [c.agent, second], "text": "hello", "worktrees": true})).await;
    assert!(failed && reason.as_str().unwrap().contains("needs the Operator level"), "{reason}");
    assert!(c.st.db.session_list(true).unwrap().is_empty(), "nothing was started");
    // One bot is not a comparison.
    let (failed, _) = tool(&c.st, "fan_out", json!({"botIds": [c.agent], "text": "hello"})).await;
    assert!(failed);
    // Without worktrees it starts a conversation per bot, marked as sent through the MCP.
    let (failed, started) = tool(&c.st, "fan_out", json!({"botIds": [c.agent, second], "text": "hello", "worktrees": false})).await;
    assert!(!failed, "{started}");
    assert!(started["fanoutId"].is_string());
    let rows = started["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert!(row["error"].is_null(), "{row}");
        let session = row["sessionId"].as_str().unwrap();
        let detail = c.st.db.session_detail(session).unwrap();
        assert_eq!(detail["fanoutId"], started["fanoutId"]);
        let messages = {
            let mut found = Vec::new();
            for _ in 0..100 {
                found = c.st.db.session_detail(session).unwrap()["messages"].as_array().cloned().unwrap_or_default();
                if found.iter().any(|message| message["role"] == "user") { break; }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            found
        };
        let sent = messages.iter().find(|message| message["role"] == "user").expect("the message was sent");
        assert_eq!(sent["meta"]["origin"]["kind"], "mcp", "{sent}");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
    // The Operator level may ask for worktrees; outside a git project the request is ignored.
    let o = fixture("operator", false).await;
    let other = o.st.db.agent_create(&json!({"name": "Other", "runtimeId": "ext-rt", "approvalMode": "ask"})).unwrap().0["id"].as_str().unwrap().to_owned();
    let (failed, ok) = tool(&o.st, "fan_out", json!({"botIds": [o.agent, other], "text": "hello", "worktrees": true})).await;
    assert!(!failed, "{ok}");
    let _ = std::fs::remove_dir_all(&o.dir);
}

#[tokio::test]
async fn external_send_message_can_wait_for_a_usage_limit() {
    let c = fixture("chat", false).await;
    let session = c.st.db.create_session_for_agent("limit-ext", "ext-rt", "codex", ".", "Limited", Some(&c.agent)).map(|_| "limit-ext").unwrap();
    let (failed, reason) = tool(&c.st, "send_message", json!({"sessionId": session, "text": "later", "whenLimitResets": true})).await;
    assert!(failed && reason.as_str().unwrap().contains("isn't waiting for a usage limit"), "{reason}");
    let (failed, reason) = tool(&c.st, "send_message", json!({"botId": c.agent, "text": "later", "whenLimitResets": true})).await;
    assert!(failed && reason.as_str().unwrap().contains("sessionId"), "{reason}");
    let reset = (chrono::Utc::now() + chrono::Duration::seconds(3600)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    c.st.db.watchdog_limit(session, Some(&reset)).unwrap();
    let (failed, queued) = tool(&c.st, "send_message", json!({"sessionId": session, "text": "later", "whenLimitResets": true})).await;
    assert!(!failed, "{queued}");
    assert_eq!((queued["queued"].clone(), queued["whenLimitResets"].clone()), (json!(true), json!(true)));
    let items = c.st.db.queue_list(session).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!((items[0]["whenLimitResets"].clone(), items[0]["meta"]["kind"].clone()), (json!(true), json!("mcp")));
    let _ = std::fs::remove_dir_all(&c.dir);
}

// 22 November 2026: the owner's endpoint file named a port nothing listened on,
// and every MCP call said "Retinue is not reachable" until a restart.
#[tokio::test]
async fn a_stale_or_missing_endpoint_file_is_rewritten_to_this_run() {
    let ctx = fixture("operator", false).await;
    let path = ctx.dir.join("mcp-external.json");
    let own = |text: &str| { let value: Value = serde_json::from_str(text).unwrap(); value["address"] == "127.0.0.1:1" && value["token"] == ctx.token.as_str() };
    assert!(own(&std::fs::read_to_string(&path).unwrap()), "enable writes this run's endpoint");
    assert!(!crate::external::heal_endpoint(&ctx.st), "a current file is left alone");
    std::fs::write(&path, r#"{"address":"127.0.0.1:57568","token":"someone-else"}"#).unwrap();
    assert!(crate::external::heal_endpoint(&ctx.st));
    assert!(own(&std::fs::read_to_string(&path).unwrap()));
    std::fs::remove_file(&path).unwrap();
    assert!(crate::external::heal_endpoint(&ctx.st), "a deleted file comes back");
    assert!(own(&std::fs::read_to_string(&path).unwrap()));
    // With the MCP off, nothing is written.
    rpc(&ctx.st, "external.disable", &json!({})).await.unwrap();
    std::fs::write(&path, "{}").unwrap();
    assert!(!crate::external::heal_endpoint(&ctx.st));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
    let _ = std::fs::remove_dir_all(&ctx.dir);
}

#[tokio::test]
async fn external_mcp_hides_and_refuses_owner_computer_and_connector_approvals_and_locks_endpoint_file() {
    let ctx = fixture("operator", false).await;
    let path = ctx.dir.join("mcp-external.json");
    assert!(path.is_file(), "endpoint file exists");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mcp-external.json must be owner-only (0600), got {mode:o}");
    }

    ctx.st.db.create_session_for_agent("ext-fence", "ext-rt", "codex", ".", "Chat", Some(&ctx.agent)).unwrap();
    ctx.st
        .db
        .insert_permission(
            "ext-owner-card",
            "ext-fence",
            "owner:ext-owner-card",
            "Control computer",
            Some("List apps"),
            &["allow".into(), "deny".into()],
            &json!({}),
            &json!({"kind": "owner_computer", "rememberable": false}),
        )
        .unwrap();
    ctx.st
        .db
        .insert_permission(
            "ext-conn-card",
            "ext-fence",
            "connector:c1:post",
            "Slack: post",
            Some("Post message"),
            &["allow_once".into(), "deny".into()],
            &json!({}),
            &json!({"kind": "connector", "rememberable": true}),
        )
        .unwrap();

    // Neither card is counted as a pending MCP approval.
    let (failed, status) = tool(&ctx.st, "get_status", json!({})).await;
    assert!(!failed, "{status}");
    assert_eq!(status["pendingApprovals"], json!(0), "desktop-only cards must not appear as MCP approvals");

    // answer_approval refuses both and leaves them pending.
    for id in ["ext-owner-card", "ext-conn-card"] {
        let (failed, reason) = tool(&ctx.st, "answer_approval", json!({"approvalId": id, "decision": "allow"})).await;
        assert!(failed, "{id} must be refused: {reason}");
        assert!(reason.as_str().unwrap_or("").contains("desktop app"), "{reason}");
        assert_eq!(ctx.st.db.permission_status(id).unwrap().as_deref(), Some("pending"));
    }
    let _ = std::fs::remove_dir_all(&ctx.dir);
}

// ---------------------------------------------------------------------------
// 11 December 2026: the MCP friction fixes.

#[tokio::test]
async fn wait_for_any_returns_the_first_finished_or_waiting_session() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("any-idle", "ext-rt", "codex", ".", "Idle", Some(&c.agent)).unwrap();
    st.db.update_session_state("any-idle", "completed").unwrap();
    st.db.create_session_for_agent("any-card", "ext-rt", "codex", ".", "Card", Some(&c.agent)).unwrap();
    st.db.update_session_state("any-card", "waiting_permission").unwrap();
    st.db.create_turn("any-card-turn", "any-card").unwrap();
    st.active_turns.lock().await.insert("any-card".into(), "any-card-turn".into());
    st.db.insert_permission("any-card-perm", "any-card", "provider-any", "Run tests", Some("cargo test"), &["allow_once".into(), "deny".into()], &json!({}), &json!({})).unwrap();
    let started = Instant::now();
    let (error, waited) = tool(st, "wait_for_any", json!({"sessionIds": ["any-idle", "any-card"], "timeoutSecs": 60})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["sessionId"], "any-idle", "{waited}");
    assert_eq!(waited["done"], true, "{waited}");
    assert!(started.elapsed() < Duration::from_secs(5), "it answers without waiting for the timeout");
    assert_eq!(waited["sessions"].as_array().unwrap().len(), 2, "{waited}");
    // The next call sees the card first in list order.
    let (_, waited) = tool(st, "wait_for_any", json!({"sessionIds": ["any-card", "any-idle"], "timeoutSecs": 60})).await;
    assert_eq!(waited["sessionId"], "any-card", "{waited}");
    assert_eq!(waited["approvalPending"], true, "{waited}");
    assert_eq!(waited["approvals"][0]["id"], "any-card-perm");
    // All busy: it times out and still names every watched conversation.
    st.db.create_session_for_agent("any-busy", "ext-rt", "codex", ".", "Busy", Some(&c.agent)).unwrap();
    st.db.update_session_state("any-busy", "working").unwrap();
    st.db.create_turn("any-busy-turn", "any-busy").unwrap();
    st.active_turns.lock().await.insert("any-busy".into(), "any-busy-turn".into());
    let (_, timed) = tool(st, "wait_for_any", json!({"sessionIds": ["any-busy"], "timeoutSecs": 1})).await;
    assert_eq!(timed["done"], false, "{timed}");
    assert_eq!(timed["timedOut"], true, "{timed}");
    assert_eq!(timed["sessions"][0]["sessionId"], "any-busy");
    // A bad list is refused, never guessed.
    assert!(tool(st, "wait_for_any", json!({"sessionIds": "not-a-list"})).await.0);
    assert!(tool(st, "wait_for_any", json!({"sessionIds": ["missing-one"]})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_steer_in_the_activation_gap_is_queued_and_send_says_what_happened() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("gap-steer", "ext-rt", "codex", ".", "Gap", Some(&c.agent)).unwrap();
    st.db.update_session_state("gap-steer", "starting").unwrap();
    st.db.create_turn("gap-turn", "gap-steer").unwrap();
    st.active_turns.lock().await.insert("gap-steer".into(), "gap-turn".into());
    // The turn is reserved but the provider is not installed yet: no `st.sessions` row.
    let (error, steered) = tool(st, "steer", json!({"sessionId": "gap-steer", "text": "Use the other test filter"})).await;
    assert!(!error, "a steer in the gap is queued, not refused: {steered}");
    assert_eq!(steered["steered"], false, "{steered}");
    assert_eq!(steered["queued"], true, "{steered}");
    assert_eq!(steered["queuePosition"], 1, "{steered}");
    assert_eq!(st.db.queue_list("gap-steer").unwrap().len(), 1);
    st.active_turns.lock().await.remove("gap-steer");

    // send_message says exactly what happened: started, with the limit in view.
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "First", "newConversation": true})).await;
    assert_eq!(sent["outcome"], "started", "{sent}");
    assert_eq!(sent["turnStarted"], true, "{sent}");
    assert_eq!(sent["concurrency"]["limit"], 4, "{sent}");
    // A busy conversation queues behind its own running turn and says where.
    st.db.create_session_for_agent("gap-busy", "ext-rt", "codex", ".", "Busy", Some(&c.agent)).unwrap();
    st.db.update_session_state("gap-busy", "working").unwrap();
    st.db.create_turn("gap-busy-turn", "gap-busy").unwrap();
    st.active_turns.lock().await.insert("gap-busy".into(), "gap-busy-turn".into());
    let (error, queued) = tool(st, "send_message", json!({"sessionId": "gap-busy", "text": "Second"})).await;
    assert!(!error, "{queued}");
    assert_eq!(queued["outcome"], "queued", "{queued}");
    assert_eq!(queued["queuePosition"], 1, "{queued}");
    assert_eq!(queued["queuedBehind"], 0, "{queued}");
    assert!(queued["concurrency"]["running"].as_u64().unwrap() >= 1, "{queued}");
    st.active_turns.lock().await.remove("gap-busy");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn the_global_turn_limit_is_visible_and_a_fifth_send_waits() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    st.db.set_setting("concurrency.botsAtOnce", &json!(1)).unwrap();
    st.db.create_session_for_agent("limit-running", "ext-rt", "codex", ".", "Running", Some(&c.agent)).unwrap();
    st.db.update_session_state("limit-running", "working").unwrap();
    st.db.create_turn("limit-running-turn", "limit-running").unwrap();
    st.active_turns.lock().await.insert("limit-running".into(), "limit-running-turn".into());
    st.db.create_session_for_agent("limit-fifth", "ext-rt", "codex", ".", "Fifth", Some(&c.agent)).unwrap();
    st.db.update_session_state("limit-fifth", "completed").unwrap();

    let (_, status) = tool(st, "get_status", json!({})).await;
    assert_eq!(status["concurrency"]["running"], 1, "{status}");
    assert_eq!(status["concurrency"]["limit"], 1, "{status}");

    let (error, sent) = tool(st, "send_message", json!({"sessionId": "limit-fifth", "text": "Fifth lane"})).await;
    assert!(!error, "the fifth lane waits, it does not fail: {sent}");
    assert_eq!(sent["outcome"], "queued", "{sent}");
    assert_eq!(sent["concurrency"]["running"], 1, "{sent}");
    assert_eq!(sent["concurrency"]["limit"], 1, "{sent}");
    let (_, status) = tool(st, "get_status", json!({})).await;
    let queued = status["concurrency"]["queued"].as_array().unwrap().iter().find(|row| row["sessionId"] == "limit-fifth").expect("the queued lane is named");
    assert_eq!(queued["messages"], 1, "{status}");
    st.active_turns.lock().await.remove("limit-running");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn tool_rows_get_a_short_safe_title_from_their_detail() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("title-session", "ext-rt", "codex", ".", "Titles", Some(&c.agent)).unwrap();
    st.db.create_turn("title-turn", "title-session").unwrap();
    st.db.upsert_tool_in_turn("title-session", Some("title-turn"), "title-command", "commandExecution", "Ran a command", "completed", &json!({"command": "cargo test --package retinue-daemon --quiet"}), None).unwrap();
    st.db.upsert_tool_in_turn("title-session", Some("title-turn"), "title-file", "edit", "Tool", "completed", &json!({"path": "C:\\Users\\me\\secret\\app.rs"}), None).unwrap();
    st.db.upsert_tool_in_turn("title-session", Some("title-turn"), "title-search", "grep", "Activity", "completed", &json!({"pattern": "invoice_filter"}), None).unwrap();
    let (error, conversation) = tool(st, "read_conversation", json!({"sessionId": "title-session", "detail": "full"})).await;
    assert!(!error, "{conversation}");
    let texts = conversation["messages"].as_array().unwrap().iter().filter_map(|item| item["text"].as_str()).collect::<Vec<_>>().join("\n");
    assert!(texts.contains("cargo test --package retinue-daemon --quiet"), "{texts}");
    assert!(texts.contains("app.rs"), "the file is named: {texts}");
    assert!(texts.contains("invoice_filter"), "the search pattern is named: {texts}");
    assert!(!texts.contains("C:\\Users\\me"), "a host path is reduced, never sent whole: {texts}");
    assert!(!texts.contains("Ran a command ("), "the generic title was replaced: {texts}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_process_failure_carries_its_class_and_sentence_to_the_mcp() {
    let c = fixture_with("chat", Arc::new(ProcessFailAdapter)).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Run the tests", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["failureClass"], "process_error", "{waited}");
    assert_eq!(waited["error"]["class"], "process_error", "{waited}");
    assert!(waited["error"]["message"].as_str().unwrap().contains("stopped unexpectedly"), "{waited}");
    let (_, conversation) = tool(st, "read_conversation", json!({"sessionId": session, "detail": "full"})).await;
    let row = conversation["messages"].as_array().unwrap().iter().find(|item| item["kind"] == "error").expect("the error row");
    assert!(row["text"].as_str().unwrap().contains("stopped unexpectedly"), "{row}");
    assert_eq!(row["failureClass"], "process_error", "{row}");
    let (_, metrics) = tool(st, "turn_metrics", json!({"sessionId": session})).await;
    assert_eq!(metrics[0]["failureClass"], "process_error", "{metrics}");
    assert_eq!(crate::failure_public_message("timeout"), "The provider stopped making progress before the turn completed.");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_start_up_timeout_names_its_step_in_the_send_and_the_wait() {
    let c = fixture_with("chat", Arc::new(StepTimeoutAdapter)).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Start", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["failureClass"], "timeout", "{waited}");
    assert_eq!(waited["error"]["class"], "timeout", "{waited}");
    assert_eq!(waited["error"]["step"], "session/new", "{waited}");
    assert!(waited["error"]["detail"].as_str().unwrap().contains("session/new"), "{waited}");
    // The send itself returns before activation runs, so the codes appear on
    // the next send to that conversation.
    let (error, retried) = tool(st, "send_message", json!({"sessionId": session, "text": "Retry"})).await;
    assert!(!error, "{retried}");
    assert_eq!(retried["lastFailure"]["step"], "session/new", "{retried}");
    assert_eq!(retried["lastFailure"]["class"], "timeout", "{retried}");
    let (_, metrics) = tool(st, "turn_metrics", json!({"sessionId": session})).await;
    assert_eq!(metrics[0]["error"]["step"], "session/new", "{metrics}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn the_usage_log_holds_no_message_text_and_the_summary_is_local() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let secret = "PRIVATE-PROMPT-TEXT-do-not-store";
    let path = "C:\\Users\\me\\private\\notes.txt";
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": format!("{secret} {path}"), "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    tool(st, "read_conversation", json!({"sessionId": session})).await;
    tool(st, "get_status", json!({})).await;
    // A caller-supplied name that is not an identifier is never stored.
    tool(st, &format!("{secret} {path}"), json!({})).await;
    let rows = st.db.mcp_usage_recent(100).unwrap();
    assert!(rows.iter().any(|row| row["tool"] == "unknown"), "an implausible tool name is recorded as unknown: {rows:?}");
    assert!(rows.iter().any(|row| row["tool"] == "send_message" && row["outcome"] == "ok"), "{rows:?}");
    let stored = serde_json::to_string(&rows).unwrap();
    for forbidden in [secret, "PRIVATE-PROMPT-TEXT", "C:\\Users\\me", "notes.txt", "handled:"] {
        assert!(!stored.contains(forbidden), "the usage log carries {forbidden}: {stored}");
    }
    // The local summary is a daemon read, never an upload.
    let summary = crate::dispatch(st, "external.usage", json!({"days": 30})).await.unwrap();
    assert_eq!(summary["localOnly"], true, "{summary}");
    assert!(summary["calls"].as_i64().unwrap() >= 3, "{summary}");
    assert!(summary["tools"].as_array().unwrap().iter().any(|row| row["tool"] == "send_message"), "{summary}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_turn_that_ends_with_running_steps_says_so_and_continue_when_done_waits() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    st.db.create_session_for_agent("background-session", "ext-rt", "codex", ".", "Background", Some(&c.agent)).unwrap();
    st.db.update_session_state("background-session", "completed").unwrap();
    st.db.create_turn("background-turn", "background-session").unwrap();
    st.db.upsert_tool_in_turn("background-session", Some("background-turn"), "vitest", "commandExecution", "Ran a command", "running", &json!({"command": "npm test -- --run"}), None).unwrap();
    crate::background_work::after_turn(st, "background-session", "background-turn").await;
    let detail = st.db.session_detail("background-session").unwrap();
    let notice = detail["messages"].as_array().unwrap().iter().find(|message| message["meta"]["kind"] == "background_work").expect("the background notice");
    assert_eq!(notice["content"], "1 step is still running in the background.", "the notice is a plain sentence: {notice}");
    assert!(notice["meta"]["steps"][0]["title"].as_str().unwrap().contains("npm test"), "{notice}");
    assert!(!notice["meta"]["steps"][0]["title"].as_str().unwrap().contains("C:\\Users"), "{notice}");
    // The owner reads it: no tool to call and no name of one (R3-04).
    assert!(!notice["content"].as_str().unwrap().contains('`') && !notice["content"].as_str().unwrap().contains("Call "), "{notice}");
    let (_, waited) = tool(st, "wait_for_turn", json!({"sessionId": "background-session", "timeoutSecs": 5})).await;
    assert_eq!(waited["backgroundWork"][0]["id"], "vitest", "{waited}");
    assert_eq!(waited["continueWhenDone"], true, "{waited}");
    let (_, status) = tool(st, "get_status", json!({})).await;
    assert_eq!(status["backgroundWork"][0]["sessionId"], "background-session", "{status}");
    // Still running: the bounded wait says so and names the step.
    let (_, pending) = tool(st, "continue_when_done", json!({"sessionId": "background-session", "timeoutSecs": 1})).await;
    assert_eq!(pending["done"], false, "{pending}");
    assert_eq!(pending["timedOut"], true, "{pending}");
    assert_eq!(pending["running"][0]["id"], "vitest", "{pending}");
    // The step completes; the next call sends one follow-up turn.
    st.db.upsert_tool_in_turn("background-session", Some("background-turn"), "vitest", "commandExecution", "Ran a command", "completed", &json!({"command": "npm test -- --run", "exitCode": 0}), None).unwrap();
    let (error, continued) = tool(st, "continue_when_done", json!({"sessionId": "background-session", "timeoutSecs": 10, "text": "The tests finished; report the result."})).await;
    assert!(!error, "{continued}");
    assert_eq!(continued["done"], true, "{continued}");
    assert_eq!(continued["started"], true, "{continued}");
    assert!(continued["turnId"].as_str().is_some(), "{continued}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_real_turn_that_settles_with_a_running_step_keeps_the_fact() {
    let c = fixture_with("chat", Arc::new(BackgroundAdapter::default())).await;
    let st = &c.st;
    let (_, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Run the suite", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (error, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert!(!error, "{waited}");
    assert_eq!(waited["done"], true, "{waited}");
    assert_eq!(waited["backgroundWork"][0]["id"], "bg-step", "{waited}");
    assert_eq!(waited["continueWhenDone"], true, "{waited}");
    // The notice is visible in the conversation and names the command's first words.
    let (_, conversation) = tool(st, "read_conversation", json!({"sessionId": session, "detail": "full"})).await;
    let notice = conversation["messages"].as_array().unwrap().iter().find(|item| item["kind"] == "background_work").expect("the background notice");
    assert_eq!(notice["text"], "1 step is still running in the background.", "{notice}");
    // The step row itself was closed by the turn's finalisation; the note still
    // says it was running when the provider settled, and continuing now works.
    let (_, continued) = tool(st, "continue_when_done", json!({"sessionId": session, "timeoutSecs": 10, "text": "The suite finished; report the result."})).await;
    assert_eq!(continued["started"], true, "{continued}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn wait_for_any_wakes_on_the_turn_end_not_on_a_timer() {
    let c = fixture("viewer", false).await;
    let st = c.st.clone();
    st.db.create_session_for_agent("wake-busy", "ext-rt", "codex", ".", "Wake", Some(&c.agent)).unwrap();
    st.db.update_session_state("wake-busy", "working").unwrap();
    st.db.create_turn("wake-turn", "wake-busy").unwrap();
    st.active_turns.lock().await.insert("wake-busy".into(), "wake-turn".into());
    let waiting = {
        let st = st.clone();
        tokio::spawn(async move { tool(&st, "wait_for_any", json!({"sessionIds": ["wake-busy"], "timeoutSecs": 3600})).await })
    };
    tokio::time::sleep(Duration::from_millis(150)).await;
    // End the turn the way the daemon does, and notify exactly as `emit` does.
    st.active_turns.lock().await.remove("wake-busy");
    st.db.update_session_state("wake-busy", "completed").unwrap();
    st.emit("session.changed", json!({"id": "wake-busy"})).await;
    let (error, waited) = tokio::time::timeout(Duration::from_secs(5), waiting).await.expect("the waiter wakes at once").unwrap();
    assert!(!error, "{waited}");
    assert_eq!(waited["done"], true, "{waited}");
    assert_eq!(waited["sessionId"], "wake-busy", "{waited}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// The generic action tools and the owner level (13 December 2026)

/// The methods `agent_actions.json` is checked against: every row in tiers.json.
fn tiers_methods() -> Vec<String> {
    let doc: Value = serde_json::from_str(include_str!("../../../apps/desktop/src/remote/tiers.json")).expect("tiers.json parses");
    doc["methods"].as_array().expect("methods").iter().filter_map(|row| row["method"].as_str().map(str::to_owned)).collect()
}

#[test]
fn agent_actions_have_one_row_per_daemon_method() {
    assert_eq!(crate::agent_actions::problem(), None, "the table parses: {:?}", crate::agent_actions::problem());
    let methods = tiers_methods();
    assert!(methods.len() > 300, "parsed {} tiers methods", methods.len());
    let rows = crate::agent_actions::rows();
    assert!(rows.len() > 300, "{} rows", rows.len());
    // A concrete row may sit under a tiers family: `account.list` is part of the
    // owner-only `account.*` family and gets its own viewer row for the editor's
    // Account control (14 December 2026).
    let covered_by_family = |method: &str| methods.iter().any(|tiers| {
        tiers.strip_suffix(".*").is_some_and(|prefix| method.starts_with(prefix))
    });
    let mut seen = HashSet::new();
    for row in rows {
        assert!(seen.insert(row.method.clone()), "duplicate row for {}", row.method);
        assert!(methods.contains(&row.method) || covered_by_family(&row.method), "a row names no daemon method: {}", row.method);
        match row.status {
            crate::agent_actions::Status::Allowed => assert!(row.level.is_some(), "allowed row {} has no level", row.method),
            crate::agent_actions::Status::Excluded => {
                assert!(!row.why.trim().is_empty(), "excluded row {} has no reason", row.method);
                assert!(row.level.is_none(), "excluded row {} names a level", row.method);
            }
        }
        assert!(row.confirm.is_none() || row.allowed() && row.asks_first(), "{} has a confirmation it cannot use", row.method);
    }
    let missing: Vec<&String> = methods.iter().filter(|method| crate::agent_actions::row(method).is_none()).collect();
    assert!(missing.is_empty(), "daemon methods with no agent_actions row: {missing:?}");
}

#[test]
fn agent_actions_exclude_the_vault_computer_reach_and_shutdown() {
    let rows = crate::agent_actions::rows();
    let excluded = |method: &str| rows.iter().find(|row| row.method == method).is_some_and(|row| !row.allowed());
    // Every method of these families is excluded, whether named or a family row.
    for row in rows {
        let guarded = row.method.starts_with("vault.")
            || row.method.starts_with("owner_computer.")
            || row.method.starts_with("computer.");
        assert!(!guarded || !row.allowed(), "{} is reachable by agents", row.method);
    }
    // The methods that change an agent's own reach, and the daemon's own stop.
    for method in [
        "external.enable", "external.disable", "external.setPaused", "external.rotate", "external.setTier", "external.setFullAccess",
        "external.clients.connect", "external.clients.disconnect", "proposal.decide", "proposal.decideAll",
        "daemon.shutdown", "mcp.*", "ext.*",
    ] {
        assert!(crate::agent_actions::row(method).is_some(), "the table has a row for {method}");
        assert!(excluded(method), "{method} is reachable by agents");
    }
    // The card is asked for on every permanent deletion the table names.
    let asks: Vec<&str> = rows.iter().filter(|row| row.asks_first()).map(|row| row.method.as_str()).collect();
    for method in ["agent.purge", "session.delete", "project.delete"] {
        assert!(asks.contains(&method), "{method} does not ask");
    }
    // 14 December 2026: the terminal's screen is what the owner typed, so only the
    // methods that carry no transcript stay reachable at owner level.
    assert!(excluded("terminal.state"), "the terminal screen is the owner's");
    for method in ["terminal.list", "terminal.open", "terminal.write", "terminal.resize", "terminal.close"] {
        assert!(!excluded(method), "{method} returns no transcript and stays at owner level");
    }
}

async fn conversation(st: &AppState, bot: &str, text: &str) -> String {
    let (error, sent) = tool(st, "send_message", json!({"botId": bot, "text": text, "newConversation": true})).await;
    assert!(!error, "{sent}");
    let id = sent["sessionId"].as_str().unwrap().to_owned();
    let (_, waited) = tool(st, "wait_for_turn", json!({"sessionId": id, "timeoutSecs": 10})).await;
    assert_eq!(waited["done"], true, "{waited}");
    id
}

#[tokio::test]
async fn external_owner_level_needs_its_confirmation_and_the_desktop() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let status = rpc(st, "external.status", &json!({})).await.unwrap();
    assert_eq!(status["levels"], json!(["viewer", "chat", "operator", "owner"]));
    assert_eq!(status["ownerLevel"], false);
    assert_eq!(rpc(st, "external.setTier", &json!({"tier": "owner"})).await.unwrap_err().1.code, "invalid_argument", "no confirm");
    let refused = crate::router::dispatch_as(crate::router::DispatchOrigin::Web, st, "external.setTier", json!({"tier": "owner", "confirm": true})).await.unwrap_err();
    assert_eq!(refused.1.code, "forbidden", "the owner level is a desktop choice");
    assert_eq!(tier_of(st), Tier::Operator, "a refused change writes nothing");
    let owner = rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    assert_eq!(owner["tier"], "owner");
    assert_eq!(owner["ownerLevel"], true);
    // Turning the MCP on never grants the owner level in passing.
    rpc(st, "external.disable", &json!({})).await.unwrap();
    assert_eq!(rpc(st, "external.enable", &json!({"tier": "owner", "confirm": true})).await.unwrap_err().1.code, "invalid_argument");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn retinue_actions_lists_at_the_callers_level_and_hides_excluded_actions() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    assert_eq!(tool_names(st).await.iter().filter(|name| matches!(name.as_str(), "find_actions" | "describe_action" | "retinue_call")).count(), 3, "the generic tools are offered to a viewer; retinue_actions is an older name that still answers");
    let (error, listed) = tool(st, "retinue_actions", json!({"area": "runtime"})).await;
    assert!(!error, "{listed}");
    let methods: Vec<String> = listed["actions"].as_array().unwrap().iter().filter_map(|action| action["method"].as_str().map(str::to_owned)).collect();
    assert!(methods.contains(&"runtime.list".to_owned()), "{methods:?}");
    assert!(!methods.contains(&"runtime.install".to_owned()), "an install is the Owner level");
    assert!(!methods.iter().any(|method| method == "vault.reveal"), "an excluded action is never listed");
    // A query matches the method and its purpose, case-insensitively, and still
    // never shows an action above the caller: a viewer finds the reads only.
    let (error, searched) = tool(st, "retinue_actions", json!({"query": "CONVERSATIONS"})).await;
    assert!(!error, "{searched}");
    let found: Vec<&str> = searched["actions"].as_array().unwrap().iter().filter_map(|action| action["method"].as_str()).collect();
    assert!(found.contains(&"session.list"), "{found:?}");
    assert!(!found.contains(&"session.rename"), "the query still respects the level: {found:?}");
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    let (error, renamed) = tool(st, "retinue_actions", json!({"query": "RENAME"})).await;
    assert!(!error, "{renamed}");
    let renamed_methods: Vec<&str> = renamed["actions"].as_array().unwrap().iter().filter_map(|action| action["method"].as_str()).collect();
    assert!(renamed_methods.contains(&"session.rename"), "{renamed_methods:?}");
    assert!(!renamed_methods.contains(&"session.prompt"), "the query narrows: {renamed_methods:?}");
    let (_, owned) = tool(st, "retinue_actions", json!({"area": "settings"})).await;
    let owned_methods: Vec<&str> = owned["actions"].as_array().unwrap().iter().filter_map(|action| action["method"].as_str()).collect();
    assert!(owned_methods.contains(&"settings.set"), "{owned_methods:?}");
    let (_, capped) = tool(st, "retinue_actions", json!({})).await;
    assert_eq!(capped["truncated"], true, "the whole catalog is capped");
    assert!(capped["actions"].as_array().unwrap().len() <= 120, "at most 120 rows");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn retinue_call_refuses_an_excluded_action_with_its_reason() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    let (error, message) = tool(st, "retinue_call", json!({"action": "vault.reveal", "params": {"id": "x"}})).await;
    assert!(error, "an excluded action is refused");
    let text = message.as_str().unwrap();
    assert!(text.contains("not available to agents"), "{text}");
    assert!(text.contains("vault value"), "the reason is the row's own: {text}");
    // The reach guards stay refused even at owner level, through the one action that writes settings.
    let (error, message) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": "mcp.allowDeletionWithoutAsking", "value": true}})).await;
    assert!(error && message.as_str().unwrap().contains("guards agents' own reach"), "{message}");
    let (error, _) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": "experimental.ownerComputer", "value": true}})).await;
    assert!(error, "the owner-computer switch is the owner's");
    let (error, _) = tool(st, "retinue_call", json!({"action": "external.enable", "params": {"confirm": true}})).await;
    assert!(error, "enabling the MCP is excluded");
    // An agent must not approve the card it just posted, nor make a standing approval.
    let (error, message) = tool(st, "retinue_call", json!({"action": "proposal.decide", "params": {"id": "x", "decision": "approve"}})).await;
    assert!(error && message.as_str().unwrap().contains("owner's decision"), "{message}");
    let (error, message) = tool(st, "retinue_call", json!({"action": "permission.reply", "params": {"permissionId": "x", "choice": "allow", "remember": true}})).await;
    assert!(error && message.as_str().unwrap().contains("Standing approvals"), "{message}");
    // Full access stays the owner's switch, even through a handler that accepts `bypass`.
    let (error, message) = tool(st, "retinue_call", json!({"action": "session.permissions.set", "params": {"sessionId": "x", "approvalMode": "bypass"}})).await;
    assert!(error && message.as_str().unwrap().contains("Full access needs the owner's switch"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 14 December 2026: Full access is refused wherever it appears in `params`, the
/// default permission setting is the owner's outright, and a credential value is
/// refused by field name at any depth. A name that refers to an existing secret
/// is not a value and stays allowed.
#[tokio::test]
async fn retinue_call_guards_full_access_and_credential_values() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    // A nested shape, not only `approvalMode` at the top level.
    let nested = json!({"action": "project.update", "params": {"projectId": "missing", "sharedSettings": {"mode": {"approval": "bypass"}}}});
    let (error, message) = tool(st, "retinue_call", nested.clone()).await;
    assert!(error && message.as_str().unwrap().contains("Full access needs the owner's switch"), "{message}");
    let (error, message) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": "permissions.default_mode", "value": "bypass"}})).await;
    assert!(error && message.as_str().unwrap().contains("default permission mode"), "{message}");
    // With the owner's switch on, the nested mode passes this guard and the
    // handler answers; the default permission setting stays the owner's.
    allow_full_access(st).await;
    let (_, message) = tool(st, "retinue_call", nested).await;
    assert!(!message.to_string().contains("Full access needs the owner's switch"), "the owner's switch lets it through: {message}");
    let (error, message) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": "permissions.default_mode", "value": "auto"}})).await;
    assert!(error && message.as_str().unwrap().contains("default permission mode"), "the key stays the owner's: {message}");
    // A credential value, in any case and at any depth, is refused by name.
    for params in [
        json!({"id": "github", "token": "canary"}),
        json!({"id": "linear", "API_KEY": "canary"}),
        json!({"id": "sentry", "settings": {"BotToken": "canary"}}),
        json!({"id": "notion", "nested": [{"dbPassword": "canary"}]}),
    ] {
        let (error, message) = tool(st, "retinue_call", json!({"action": "connector.add", "params": params})).await;
        assert!(error, "a credential is refused: {params}");
        assert!(message.as_str().unwrap().contains("credential value"), "{message}");
    }
    // A reference to an existing secret is a name, not a value.
    let (_, message) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"botId": "missing", "secretName": "read-canary"}})).await;
    assert!(!message.to_string().contains("credential value"), "a secret's name stays allowed: {message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 14 December 2026: results stay unredacted (phases 2 and 3 need every field),
/// so the guarantee is narrower and tested: no allowed read through `retinue_call`
/// may return a value from the vault, the secret store or the outbound webhook.
#[tokio::test]
async fn no_allowed_read_returns_a_seeded_credential_value() {
    // The outbound webhook's token has a fixed credential name in the shared
    // in-memory test store, so this test and the webhook settings test take turns.
    let _store = crate::secrets::test_store_lock().lock().await;
    let c = fixture("operator", false).await;
    let st = &c.st;
    // Built at run time so no key-shaped literal sits in the source (gitleaks generic-api-key).
    let secret = ["canary", "secret", "2f6d4a"].join("-");
    let vault = ["canary", "vault", "9b1e7c"].join("-");
    let webhook = ["canary", "webhook", "5a3d8e"].join("-");
    crate::dispatch(st, "secret.set", json!({"name": "read-canary", "value": &secret, "confirm": true})).await.unwrap();
    let item = crate::dispatch(st, "vault.create", json!({"kind": "apiKey", "title": "Read canary", "secrets": {"value": &vault}})).await.unwrap();
    let item_id = item["item"]["id"].as_str().unwrap().to_owned();
    crate::dispatch(st, "external.webhook.set", json!({"url": "https://dash.example.com/hook", "token": &webhook})).await.unwrap();
    let mut walked = 0;
    for row in crate::agent_actions::rows().iter().filter(|row| row.allowed() && row.level == Some(Tier::Viewer)) {
        // A refresh starts a provider poll in the background and carries no result.
        if row.method == "quota.refresh" { continue; }
        walked += 1;
        let (_, reply) = tool(st, "retinue_call", json!({"action": row.method, "params": {}})).await;
        let text = reply.to_string();
        for (label, canary) in [("secret", secret.as_str()), ("vault", vault.as_str()), ("webhook", webhook.as_str())] {
            assert!(!text.contains(canary), "{} returned the seeded {label} value: {text}", row.method);
        }
    }
    assert!(walked > 60, "walked {walked} read actions");
    // The reads above the Viewer level that only look are walked too: connector
    // and channel state, Remote, the activity list, sign-in state, the stash,
    // diagnostics and runtime profiles. None may carry a seeded value.
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    for method in ["connector.list", "connector.oauth.status", "remote.status", "remote.devices.list", "remote.activity.list", "channel.list", "account.signIn.status", "stash.list", "diagnostics.preview", "runtime.profile.list"] {
        let (_, reply) = tool(st, "retinue_call", json!({"action": method, "params": {}})).await;
        let text = reply.to_string();
        for (label, canary) in [("secret", secret.as_str()), ("vault", vault.as_str()), ("webhook", webhook.as_str())] {
            assert!(!text.contains(canary), "{method} returned the seeded {label} value: {text}");
        }
    }
    // The in-memory test store outlives this test; leave none of the seeds behind.
    crate::dispatch(st, "vault.delete", json!({"id": item_id, "confirm": true})).await.unwrap();
    crate::dispatch(st, "secret.delete", json!({"name": "read-canary", "confirm": true})).await.unwrap();
    crate::dispatch(st, "external.webhook.clear", json!({})).await.unwrap();
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn retinue_call_refuses_an_action_above_the_level() {
    let c = fixture("viewer", false).await;
    let (error, message) = tool(&c.st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": "x", "title": "t"}})).await;
    assert!(error);
    assert!(message.as_str().unwrap().contains("needs the Operator level in Retinue › Settings › Connections"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn retinue_call_dispatches_an_allowed_read_and_a_write() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, health) = tool(st, "retinue_call", json!({"action": "daemon.health"})).await;
    assert!(!error, "{health}");
    assert!(health["version"].is_string(), "{health}");
    let session = conversation(st, &c.agent, "Name me later").await;
    let (error, renamed) = tool(st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": session, "title": "Renamed by action"}})).await;
    assert!(!error, "{renamed}");
    assert_eq!(renamed["session"]["title"], "Renamed by action", "{renamed}");
    let (_, listed) = tool(st, "list_conversations", json!({"botId": c.agent})).await;
    assert!(listed.as_array().unwrap().iter().any(|row| row["title"] == "Renamed by action"), "the change reaches the window's own read: {listed}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn retinue_call_posts_a_deletion_card_and_deletes_nothing_until_it_is_approved() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let target = conversation(st, &c.agent, "This one will go").await;
    let home = conversation(st, &c.agent, "The card lives here").await;
    let (error, pending) = tool(st, "retinue_call", json!({"action": "session.delete", "params": {"sessionId": target}})).await;
    assert!(!error, "{pending}");
    assert_eq!(pending["status"], "pending_approval", "{pending}");
    assert!(pending["title"].as_str().unwrap().contains("Delete the conversation"), "{pending}");
    let id = pending["proposalId"].as_str().unwrap().to_owned();
    assert!(st.db.session_detail(&target).is_ok(), "nothing is deleted before the owner answers");
    let cards = st.db.proposals_pending().unwrap();
    let card = cards.iter().find(|row| row["id"] == json!(id)).expect("the card is waiting");
    assert_eq!(card["kind"], "agent_call");
    assert_eq!(st.db.proposal_get(&id).unwrap()["sessionId"], json!(home), "the card sits in another conversation, so deleting the target does not take it");
    // A paired device never deletes for good, so it does not approve this either (26 December 2026).
    let (status, refused) = crate::router::dispatch_as(crate::router::DispatchOrigin::Remote, st, "proposal.decide", json!({"id": id, "decision": "approve"})).await.unwrap_err();
    assert_eq!((status, refused.code.as_str()), (axum::http::StatusCode::FORBIDDEN, "forbidden_remote"));
    assert!(st.db.session_detail(&target).is_ok(), "the refusal deleted nothing");
    assert!(st.db.proposals_pending().unwrap().iter().any(|row| row["id"] == json!(id)), "the card still waits for the computer");
    // Approving runs the action through dispatch, once.
    let decided = crate::dispatch(st, "proposal.decide", json!({"id": id, "decision": "approve"})).await.unwrap();
    assert_eq!(decided["result"]["deleted"], true, "{decided}");
    assert!(st.db.session_detail(&target).is_err(), "the approved card deleted the conversation");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_scheduled_deletion_asks_the_owner_like_any_other() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    st.db.set_setting("experimental.undo", &json!(true)).unwrap();
    let target = conversation(st, &c.agent, "This one will go").await;
    conversation(st, &c.agent, "The card lives here").await;
    let (error, pending) = tool(st, "retinue_call", json!({"action": "session.delete.schedule", "params": {"sessionId": target}})).await;
    assert!(!error, "{pending}");
    assert_eq!(pending["status"], "pending_approval", "{pending}");
    assert!(pending["title"].as_str().unwrap().contains("Delete the conversation"), "{pending}");
    assert!(st.db.pending_session_delete(&target).unwrap().is_none(), "no deletion is scheduled before the owner answers");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn an_agent_cannot_make_a_browser_sign_in_link() {
    let c = fixture("operator", false).await;
    rpc(&c.st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    let (error, message) = tool(&c.st, "retinue_call", json!({"action": "web.signinLink", "params": {}})).await;
    assert!(error && message.as_str().unwrap().contains("not available to agents"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 22 December 2026: `null` falls through to the next mode, so it is Full access when that one is.
#[tokio::test]
async fn clearing_a_permission_mode_cannot_hand_back_full_access() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let session = conversation(st, &c.agent, "Pinned to Ask").await;
    let pin = |mode: Value| json!({"action": "session.permissions.set", "params": {"sessionId": session, "approvalMode": mode}});
    // An employee who works at Ask: clearing the conversation's own mode widens nothing.
    crate::dispatch(st, "agent.update", json!({"agentId": c.agent, "approvalMode": "ask"})).await.unwrap();
    let (error, done) = tool(st, "retinue_call", pin(json!("auto"))).await;
    assert!(!error, "{done}");
    let (error, done) = tool(st, "retinue_call", pin(Value::Null)).await;
    assert!(!error, "{done}");
    // The owner gives the employee Full access and keeps this conversation at Ask.
    st.db.agent_update(&c.agent, &json!({"approvalMode": "bypass"})).unwrap();
    crate::dispatch(st, "session.permissions.set", json!({"sessionId": session, "approvalMode": "ask"})).await.unwrap();
    for action in ["session.permissions.set", "session.model.update"] {
        let (error, message) = tool(st, "retinue_call", json!({"action": action, "params": {"sessionId": session, "model": null, "thinking": null, "approvalMode": null}})).await;
        assert!(error && message.as_str().unwrap().contains("Full access needs the owner's switch"), "{action}: {message}");
    }
    assert_eq!(st.db.session_detail(&session).unwrap()["modelLock"]["approvalMode"], "ask");
    // The same for a project's mode, cleared by leaving it out of a whole save.
    let project = crate::dispatch(st, "project.create", json!({"name": "Careful", "path": c.dir.to_string_lossy()})).await.unwrap()["project"]["id"].as_str().unwrap().to_owned();
    crate::dispatch(st, "project.update", json!({"projectId": project, "overrides": {"approvalMode": "ask"}})).await.unwrap();
    let (error, message) = tool(st, "retinue_call", json!({"action": "project.update", "params": {"projectId": project, "overrides": {"models": {}}}})).await;
    assert!(error && message.as_str().unwrap().contains("Full access needs the owner's switch"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn an_agent_cannot_answer_a_question_meant_for_the_owner() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let session = conversation(st, &c.agent, "Asks something").await;
    st.db.insert_permission("perm-question", &session, "provider-question", "Which one?", None, &["answer".into(), "dismiss".into()], &json!({}), &json!({"kind": "question"})).unwrap();
    let (error, message) = tool(st, "retinue_call", json!({"action": "permission.reply", "params": {"permissionId": "perm-question", "choice": "dismiss"}})).await;
    assert!(error && message.as_str().unwrap().contains("a question for the owner"), "{message}");
    assert_eq!(st.db.permission_status("perm-question").unwrap().as_deref(), Some("pending"));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn the_deletion_card_is_off_only_under_full_access_with_the_owners_opt_out() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let target = conversation(st, &c.agent, "Delete me").await;
    let home = conversation(st, &c.agent, "Card home").await;
    st.db.set_setting(ALLOW_DELETION_WITHOUT_ASKING, &json!(true)).unwrap();
    let (error, pending) = tool(st, "retinue_call", json!({"action": "session.delete", "params": {"sessionId": target}})).await;
    assert!(!error, "{pending}");
    assert_eq!(pending["status"], "pending_approval", "the setting alone changes nothing without Full access");
    crate::dispatch(st, "session.permissions.set", json!({"sessionId": home, "approvalMode": "bypass"})).await.unwrap();
    let second = conversation(st, &c.agent, "Delete this one too").await;
    let (error, done) = tool(st, "retinue_call", json!({"action": "session.delete", "params": {"sessionId": second}})).await;
    assert!(!error, "{done}");
    assert_eq!(done["deleted"], true, "{done}");
    assert!(st.db.session_detail(&second).is_err(), "the owner's opt-out let it run");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_retinue_call_leaves_one_content_free_line() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let session = conversation(st, &c.agent, "Name me").await;
    let (error, renamed) = tool(st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": session, "title": "Canary Title 7f3"}})).await;
    assert!(!error, "{renamed}");
    let lines = st.db.remote_activity_list(50).unwrap();
    let line = lines.iter().find(|line| line["kind"] == "mcp" && line["summary"].as_str().is_some_and(|text| text.contains("session.rename"))).expect("an activity line for the action");
    let summary = line["summary"].as_str().unwrap();
    assert!(summary.contains("claude-code") && summary.contains("ok"), "{summary}");
    assert!(!summary.contains("Canary Title 7f3"), "no parameter text: {summary}");
    let usage = st.db.mcp_usage_recent(50).unwrap();
    let row = usage.iter().find(|row| row["tool"] == "session.rename").expect("a usage row for the action");
    assert_eq!(row["outcome"], "ok");
    assert_eq!(row["source"], "external");
    assert!(!row.to_string().contains("Canary Title 7f3"), "no parameter text: {row}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// Phase 2: employees complete (14 December 2026)

/// A second employee, created the way the window creates one.
async fn make_test_bot(st: &AppState, name: &str) -> String {
    let created = crate::dispatch(st, "agent.create", json!({"name": name, "runtimeId": "ext-rt", "model": "m", "approvalMode": "ask"})).await.unwrap();
    created["agent"]["id"].as_str().unwrap().to_owned()
}

/// Every control the employee editor and its row menu write, through
/// `retinue_call`: profile, look, model and effort, permissions, reply style,
/// notifications, folder, computer, account, team placement, secret references,
/// archive, restore and reorder. The account, secret and project are the setup.
#[tokio::test]
async fn retinue_call_runs_every_employee_editor_control() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let bot = c.agent.clone();
    let second = make_test_bot(st, "Second").await;
    let folder = temp_dir("employee-folder");
    let project = crate::dispatch(st, "project.create", json!({"name": "Team", "path": folder.to_string_lossy()})).await.unwrap()["project"]["id"].as_str().unwrap().to_owned();
    let account = st.db.account_create("codex", "Work").unwrap()["id"].as_str().unwrap().to_owned();
    crate::dispatch(st, "secret.set", json!({"name": "reference-name", "value": "never-returned", "confirm": true})).await.unwrap();
    // Profile, look and colour, model, effort, speed, permissions, reply style,
    // notifications, working folder, computer and account.
    let (error, updated) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {
        "agentId": bot, "name": "Scout II", "description": "Reads the room", "instructions": "Be brief.",
        "color": "#112233", "look": {"shape": "circle", "seed": "seed-two", "photo": "photo-17"}, "model": "some-model", "thinking": "high",
        "serviceTier": null, "approvalMode": "accept_edits", "notificationLevel": "muted",
        "computerWorkplace": true, "replyIcons": true, "defaultProject": folder.to_string_lossy(), "accountId": account,
    }})).await;
    assert!(!error, "{updated}");
    let stored = st.db.agent_get(&bot).unwrap();
    assert_eq!(stored["name"], "Scout II");
    assert_eq!(stored["description"], "Reads the room");
    assert_eq!(stored["instructions"], "Be brief.");
    assert_eq!(stored["color"], "#112233");
    assert_eq!(stored["look"]["seed"], "seed-two");
    assert_eq!(stored["look"]["photo"], "photo-17");
    assert_eq!(stored["model"], "some-model");
    assert_eq!(stored["thinking"], "high");
    assert_eq!(stored["approvalMode"], "accept_edits");
    assert_eq!(stored["notificationLevel"], "muted");
    assert_eq!(stored["computerWorkplace"], true);
    assert_eq!(stored["replyIcons"], true);
    assert_eq!(stored["accountId"], account.as_str());
    assert_eq!(crate::worktree::normalize(Path::new(stored["defaultProject"].as_str().unwrap())), crate::worktree::normalize(&folder));
    // Team: role, project, leader, tags, hidden.
    let (error, team) = tool(st, "retinue_call", json!({"action": "agent.team.update", "params": {"agentId": bot, "role": "CTO", "projectId": project, "leader": true, "tags": ["Backend"], "hidden": true}})).await;
    assert!(!error, "{team}");
    let stored = st.db.agent_get(&bot).unwrap();
    assert_eq!((stored["role"].as_str(), stored["projectId"].as_str(), stored["leader"].as_bool(), stored["hidden"].as_bool()), (Some("CTO"), Some(project.as_str()), Some(true), Some(true)));
    assert_eq!(stored["tags"], json!(["backend"]));
    // Secret references attach and detach by name; a password-named environment
    // variable is still a reference, not a value.
    let (error, refs) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"agentId": bot, "envRefs": {"DB_PASSWORD": "reference-name"}}})).await;
    assert!(!error, "{refs}");
    let (_, read) = tool(st, "retinue_call", json!({"action": "agent.get", "params": {"agentId": bot}})).await;
    assert_eq!(read["agent"]["envRefs"]["DB_PASSWORD"], "reference-name", "{read}");
    let (error, detached) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"agentId": bot, "envRefs": {}}})).await;
    assert!(!error, "{detached}");
    assert!(st.db.env_refs_get(&bot).unwrap().is_empty(), "the reference is gone");
    // The Account control's own read, at the caller's level under the owner-only family.
    let (error, accounts) = tool(st, "retinue_call", json!({"action": "account.list", "params": {}})).await;
    assert!(!error, "{accounts}");
    assert!(accounts["accounts"].as_array().unwrap().iter().any(|row| row["id"] == account.as_str()), "{accounts}");
    // Archive, restore, reorder.
    let (error, archived) = tool(st, "retinue_call", json!({"action": "agent.delete", "params": {"agentId": second}})).await;
    assert!(!error && archived["agent"]["archived"] == true, "{archived}");
    let (error, restored) = tool(st, "retinue_call", json!({"action": "agent.restore", "params": {"agentId": second}})).await;
    assert!(!error && restored["agent"]["archived"] == false, "{restored}");
    let ids: Vec<String> = crate::dispatch(st, "agent.list", json!({"runtimeId": "ext-rt"})).await.unwrap()["agents"].as_array().unwrap().iter().filter_map(|agent| agent["id"].as_str().map(str::to_owned)).collect();
    let mut reversed = ids.clone();
    reversed.reverse();
    let (error, reordered) = tool(st, "retinue_call", json!({"action": "agent.reorder", "params": {"runtimeId": "ext-rt", "agentIds": reversed}})).await;
    assert!(!error, "{reordered}");
    assert_eq!(reordered["agents"][0]["id"], reversed[0].as_str(), "{reordered}");
    // Coding agent: move to a second runtime and back (no catalog is known for
    // it, which the daemon accepts, as a failed probe always has).
    let mut second_runtime = st.runtimes.read().await[0].clone();
    second_runtime["id"] = json!("ext-rt-2");
    st.db.upsert_runtime(&second_runtime).unwrap();
    st.runtimes.write().await.push(second_runtime);
    let (error, moved) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"agentId": bot, "runtimeId": "ext-rt-2"}})).await;
    assert!(!error, "{moved}");
    assert_eq!(st.db.agent_get(&bot).unwrap()["runtimeId"], "ext-rt-2");
    let (error, back) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"agentId": bot, "runtimeId": "ext-rt"}})).await;
    assert!(!error, "{back}");
    assert_eq!(st.db.agent_get(&bot).unwrap()["runtimeId"], "ext-rt");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Skills on/off for the bot, memory read/write for the bot, a connector's
/// on/off switch and the CEO's preferences, all through `retinue_call`.
#[tokio::test]
async fn retinue_call_runs_skills_memory_connectors_and_ceo_preferences() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let bot = c.agent.clone();
    // A skill to switch for this bot (built-ins cannot be toggled).
    let source = temp_dir("skill-source");
    let skill = source.join("alpha");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "---\nname: alpha\ndescription: Alpha skill.\n---\n\nInstructions for alpha.\n").unwrap();
    crate::dispatch(st, "skills.import", json!({"path": skill.to_string_lossy()})).await.unwrap();
    let (error, toggled) = tool(st, "retinue_call", json!({"action": "skills.toggle", "params": {"name": "alpha", "enabled": false, "agentId": bot}})).await;
    assert!(!error, "{toggled}");
    assert!(toggled["skill"]["disabledFor"].as_array().unwrap().iter().any(|id| id == bot.as_str()), "{toggled}");
    let (error, listed) = tool(st, "retinue_call", json!({"action": "skills.forAgent", "params": {"agentId": bot}})).await;
    assert!(!error, "{listed}");
    assert!(!listed["skills"].as_array().unwrap().iter().any(|row| row["name"] == "alpha"), "a switched-off skill is not offered: {listed}");
    // Switched back on, it is offered again.
    let (error, on) = tool(st, "retinue_call", json!({"action": "skills.toggle", "params": {"name": "alpha", "enabled": true, "agentId": bot}})).await;
    assert!(!error, "{on}");
    let (_, listed) = tool(st, "retinue_call", json!({"action": "skills.forAgent", "params": {"agentId": bot}})).await;
    assert!(listed["skills"].as_array().unwrap().iter().any(|row| row["name"] == "alpha"), "{listed}");
    let _ = std::fs::remove_dir_all(&source);
    // Memory for the bot: create, read, update.
    let (error, created) = tool(st, "retinue_call", json!({"action": "memory.create", "params": {"scope": "blob", "scopeId": bot, "kind": "fact", "title": "Short replies", "body": "Keep answers brief."}})).await;
    assert!(!error, "{created}");
    let record = &created["record"];
    let id = record["id"].as_str().unwrap().to_owned();
    let version = record["version"].as_i64().unwrap_or(1);
    let (error, read) = tool(st, "retinue_call", json!({"action": "memory.list", "params": {"scope": "blob", "scopeId": bot, "limit": 10}})).await;
    assert!(!error, "{read}");
    assert!(read["records"].as_array().unwrap().iter().any(|row| row["id"] == id.as_str()), "{read}");
    let (error, edited) = tool(st, "retinue_call", json!({"action": "memory.update", "params": {"id": id, "expectedVersion": version, "body": "Keep answers very brief."}})).await;
    assert!(!error, "{edited}");
    assert_eq!(edited["record"]["body"], "Keep answers very brief.");
    // A connector's switch (seeded row, so the test makes no network call).
    st.db.connector_insert("conn-test", "Local test", "https://example.invalid/mcp", "none", "off").unwrap();
    let (error, off) = tool(st, "retinue_call", json!({"action": "connector.update", "params": {"id": "conn-test", "enabled": false}})).await;
    assert!(!error, "{off}");
    assert_eq!(off["connector"]["enabled"], false, "{off}");
    // The CEO's preferences: a fact, then the playbook and a revert.
    let (error, fact) = tool(st, "retinue_call", json!({"action": "manager.profile.set", "params": {"category": "identity", "key": "language", "value": "British English", "locked": true}})).await;
    assert!(!error, "{fact}");
    assert_eq!(fact["fact"]["value"], "British English");
    let fact_id = fact["fact"]["id"].as_str().unwrap().to_owned();
    let (error, deleted) = tool(st, "retinue_call", json!({"action": "manager.profile.delete", "params": {"id": fact_id}})).await;
    assert!(!error && deleted["deleted"] == true, "{deleted}");
    let (error, first) = tool(st, "retinue_call", json!({"action": "manager.playbook.set", "params": {"text": "Keep the team small."}})).await;
    assert!(!error, "{first}");
    let first_version = first["playbook"]["version"].as_i64().unwrap();
    let (error, second) = tool(st, "retinue_call", json!({"action": "manager.playbook.set", "params": {"text": "Keep the team small, and ask first."}})).await;
    assert!(!error, "{second}");
    let (error, reverted) = tool(st, "retinue_call", json!({"action": "manager.playbook.revert", "params": {"version": first_version}})).await;
    assert!(!error, "{reverted}");
    assert!(reverted["playbook"]["version"].as_i64().unwrap() > first_version, "{reverted}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The purge card names the employee, deletes nothing until the owner approves,
/// and then removes it through the same `agent.purge` the window calls.
#[tokio::test]
async fn retinue_call_purges_an_employee_only_after_the_owner_approves() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let doomed = make_test_bot(st, "Doomed").await;
    // The card needs a conversation to appear in; it is not the doomed bot's.
    let home = conversation(st, &c.agent, "Card home").await;
    let (error, pending) = tool(st, "retinue_call", json!({"action": "agent.purge", "params": {"agentId": doomed}})).await;
    assert!(!error, "{pending}");
    assert_eq!(pending["status"], "pending_approval", "{pending}");
    assert!(pending["title"].as_str().unwrap().contains("Permanently delete the employee \"Doomed\""), "{pending}");
    assert!(st.db.agent_get(&doomed).is_ok(), "nothing is deleted before the owner answers");
    let id = pending["proposalId"].as_str().unwrap().to_owned();
    let card = st.db.proposal_get(&id).unwrap();
    assert_eq!(card["kind"], "agent_call");
    assert_eq!(card["sessionId"], json!(home));
    let decided = crate::dispatch(st, "proposal.decide", json!({"id": id, "decision": "approve"})).await.unwrap();
    assert_eq!(decided["result"]["deleted"], true, "{decided}");
    assert!(st.db.agent_get(&doomed).is_err(), "the approved card purged the employee");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// A locked employee refuses every settings change through both paths; the lock
/// itself can be lifted through `retinue_call`.
#[tokio::test]
async fn a_locked_employee_refuses_both_paths_until_it_is_unlocked() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let bot = c.agent.clone();
    let (error, locked) = tool(st, "retinue_call", json!({"action": "agent.lock.set", "params": {"agentId": bot, "locked": true}})).await;
    assert!(!error && locked["agent"]["locked"] == true, "{locked}");
    for (action, params) in [
        ("agent.update", json!({"agentId": bot, "name": "Nope"})),
        ("agent.team.update", json!({"agentId": bot, "role": "Nope"})),
        ("agent.delete", json!({"agentId": bot})),
        ("agent.purge", json!({"agentId": bot})),
    ] {
        let (error, message) = tool(st, "retinue_call", json!({"action": action, "params": params})).await;
        assert!(error, "{action} must be refused on a locked employee");
        assert!(message.as_str().unwrap().to_lowercase().contains("locked"), "{action}: {message}");
    }
    let (error, message) = tool(st, "update_bot", json!({"botId": bot, "name": "Nope"})).await;
    assert!(error && message.as_str().unwrap().to_lowercase().contains("locked"), "update_bot: {message}");
    assert_eq!(st.db.agent_get(&bot).unwrap()["name"], "Scout", "nothing was written");
    let (error, unlocked) = tool(st, "retinue_call", json!({"action": "agent.lock.set", "params": {"agentId": bot, "locked": false}})).await;
    assert!(!error && unlocked["agent"]["locked"] == false, "{unlocked}");
    let (error, renamed) = tool(st, "retinue_call", json!({"action": "agent.update", "params": {"agentId": bot, "name": "Scout Again"}})).await;
    assert!(!error, "{renamed}");
    assert_eq!(st.db.agent_get(&bot).unwrap()["name"], "Scout Again");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Archiving a busy employee is the window's behaviour: the row leaves the
/// sidebar at once, its conversations stay, and the running turn is not killed.
#[tokio::test]
async fn archiving_a_busy_employee_archives_it_like_the_window() {
    let c = fixture("operator", true).await;
    let st = &c.st;
    let (error, sent) = tool(st, "send_message", json!({"botId": c.agent, "text": "Start a long job", "newConversation": true})).await;
    assert!(!error, "{sent}");
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(sent["turnStarted"], true, "the turn is live");
    let (error, archived) = tool(st, "retinue_call", json!({"action": "agent.delete", "params": {"agentId": c.agent}})).await;
    assert!(!error, "{archived}");
    assert_eq!(archived["agent"]["archived"], true);
    assert!(st.db.session_detail(&session).is_ok(), "the conversation stays");
    assert!(st.active_turns.lock().await.contains_key(&session), "the running turn is not killed");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// `update_bot` accepts every field the editor saves: the look, the account, the
/// secret references by name, the computer switch, the editor's own spellings
/// and the team placement, with the lock and the catalog checks still applied.
#[tokio::test]
async fn update_bot_changes_every_editor_field() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let account = st.db.account_create("codex", "Work").unwrap()["id"].as_str().unwrap().to_owned();
    crate::dispatch(st, "secret.set", json!({"name": "reference-name", "value": "never-returned", "confirm": true})).await.unwrap();
    let folder = temp_dir("editor-folder");
    let project = crate::dispatch(st, "project.create", json!({"name": "Team", "path": folder.to_string_lossy()})).await.unwrap()["project"]["id"].as_str().unwrap().to_owned();
    let (error, bot) = tool(st, "update_bot", json!({
        "botId": c.agent, "name": "Scout Two", "look": {"shape": "circle", "seed": "seed-f"}, "color": "#445566",
        "thinking": "high", "notificationLevel": "muted", "replyIcons": true, "computerWorkplace": true,
        "accountId": account, "envRefs": {"DB_PASSWORD": "reference-name"}, "defaultProject": folder.to_string_lossy(),
        "projectId": project, "leader": true,
    })).await;
    assert!(!error, "{bot}");
    let stored = st.db.agent_get(&c.agent).unwrap();
    assert_eq!((stored["name"].as_str(), stored["color"].as_str(), stored["thinking"].as_str()), (Some("Scout Two"), Some("#445566"), Some("high")));
    assert_eq!((stored["look"]["seed"].as_str(), stored["notificationLevel"].as_str()), (Some("seed-f"), Some("muted")));
    assert_eq!((stored["replyIcons"].as_bool(), stored["computerWorkplace"].as_bool()), (Some(true), Some(true)));
    assert_eq!(stored["accountId"], account.as_str());
    assert_eq!(stored["projectId"], project.as_str());
    assert_eq!(stored["leader"], true);
    assert_eq!(crate::worktree::normalize(Path::new(stored["defaultProject"].as_str().unwrap())), crate::worktree::normalize(&folder));
    assert_eq!(st.db.env_refs_get(&c.agent).unwrap().get("DB_PASSWORD").map(String::as_str), Some("reference-name"));
    // `effort` and `thinking` are one field; two folder spellings are refused.
    let (error, message) = tool(st, "update_bot", json!({"botId": c.agent, "effort": "low", "thinking": "high"})).await;
    assert!(error && message.as_str().unwrap().contains("not both"), "{message}");
    let (error, _) = tool(st, "update_bot", json!({"botId": c.agent, "projectPath": folder.to_string_lossy(), "projectId": project})).await;
    assert!(error, "projectPath and projectId are two placements");
    let (error, cleared) = tool(st, "update_bot", json!({"botId": c.agent, "accountId": null, "envRefs": {}, "leader": false})).await;
    assert!(!error, "{cleared}");
    let stored = st.db.agent_get(&c.agent).unwrap();
    assert!(stored["accountId"].is_null(), "a null account is the default account: {stored}");
    assert_eq!(stored["leader"], false);
    assert!(st.db.env_refs_get(&c.agent).unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// Phase 3: every setting (14 December 2026)

/// A valid pair of values for one catalogue entry: a value to set and a value to
/// set back. The daemon normalises a few (accent case, models.hidden's canonical
/// string, profile.about's trim), so the test compares against `expected_stored`.
fn setting_values(spec: &crate::setting_catalog::Spec) -> (Value, Value) {
    use crate::setting_catalog::Kind;
    match spec.key {
        "appearance.accent" => (json!("#AABBCC"), json!("")),
        "appearance.corners" => (json!("round"), json!(9)),
        "appearance.layout" => (json!("desk"), json!("classic")),
        "appearance.themePack" => (json!(""), json!("test-theme")),
        "appearance.themes" => (json!([]), json!([{"format": "retinue-theme", "version": 1, "id": "test-theme", "name": "Test", "tokens": {}}])),
        "appearance.thinkingLoaders" => (json!("follow"), json!("off")),
        // 15 December 2026: the pool is stored in the window's order, and a
        // retired or unknown id is dropped rather than refused.
        "appearance.thinkingLoaderPool" => (json!(["grid", "liquid"]), json!(["shape-shift"])),
        "companion.pinnedBlobs" => (json!([]), json!(["bot-1"])),
        "companion.positions" => (json!({}), json!({"Display":{"x":10,"y":20}})),
        "editorArgs" => (json!([]), json!(["{file}"])),
        "experimental.usageTipDismissals" => (json!([]), json!([{"provider": "codex", "windowKey": "five-hour", "resetAt": null, "threshold": 90}])),
        "hints.seen" => (json!([]), json!(["companion.drag"])),
        "models.hidden" => (json!("{}"), json!("{\"codex\":[\"test-model\"]}")),
        "notifications.mutedProjects" => (json!({}), json!({"project-1": "always", "project-2": "2026-12-15T08:00:00Z"})),
        "onboarding.tour" => (json!({"version":0,"done":false,"step":0}), json!({"version":1,"done":true,"step":3})),
        "projects.folder" | "projects.devices.folder" => (json!(temp_dir("setting-folder").to_string_lossy()), json!("")),
        "runtimes.disabled" => (json!([]), json!(["grok"])),
        "shortcuts.bindings" => (json!({}), json!({"app.shortcutSheet":"Ctrl+/"})),
        "speech.cloud.consentAt" => (json!(null), json!("2026-12-14T00:00:00Z")),
        "usage.readCliSignIns" => (json!(false), json!(false)),
        _ => match spec.kind {
            Kind::Bool => (json!(true), json!(false)),
            Kind::Int { min, max } => (json!(min), json!(max)),
            Kind::Number => (json!(0.25), json!(0.5)),
            Kind::Choice(choices) => (json!(choices[0]), json!(choices.get(1).copied().unwrap_or(choices[0]))),
            Kind::Text { .. } => (json!("Test value"), json!("")),
            Kind::Json(_) => (json!("{}"), json!("{}")),
            Kind::List => (json!([]), json!(["test"])),
            Kind::Map => (json!({}), json!({"test": "test"})),
        },
    }
}

/// What the daemon stores for a value, after its own normalisation.
fn expected_stored(key: &str, value: &Value) -> Value {
    match key {
        "appearance.accent" => json!(value.as_str().unwrap_or("").to_ascii_lowercase()),
        "models.hidden" => {
            let parsed: Value = serde_json::from_str(value.as_str().unwrap_or("{}")).unwrap_or_else(|_| json!({}));
            json!(parsed.to_string())
        }
        "profile.about" => json!(value.as_str().unwrap_or("").trim()),
        "appearance.thinkingLoaderPool" => retinue_storage::clean_thinking_loader_pool(value).unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

/// Every daemon setting in the catalogue, set to a valid value and back through
/// `retinue_call settings.set` at the owner level, through the router's own
/// `validate_setting`.
#[tokio::test]
async fn every_daemon_setting_round_trips_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    let mut checked = 0;
    for spec in crate::setting_catalog::specs() {
        if crate::setting_catalog::guard(spec.key).is_some() { continue; }
        let (first, second) = setting_values(spec);
        for value in [first, second] {
            let (error, reply) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": spec.key, "value": value}})).await;
            assert!(!error, "{} = {value}: {reply}", spec.key);
            let stored = st.db.settings().unwrap();
            assert_eq!(stored.get(spec.key).cloned().unwrap_or(Value::Null), expected_stored(spec.key, &value), "{} stores what it set", spec.key);
        }
        checked += 1;
    }
    assert!(checked > 80, "the catalogue covered {checked} settings");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The reach switches, the owner computer and its deny list are refused through
/// `retinue_call`, and `list_settings` does not offer them. The window keeps them.
#[tokio::test]
async fn settings_that_guard_reach_stay_the_windows() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    for (key, value) in [
        ("mcp.allowDeletionWithoutAsking", json!(true)),
        ("mcp.external.tier", json!("viewer")),
        ("permissions.default_mode", json!("auto")),
        ("experimental.ownerComputer", json!(true)),
        ("ownerComputer.denyList", json!(["Bank"])),
    ] {
        let (error, message) = tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": key, "value": value}})).await;
        assert!(error, "{key} must be refused through retinue_call");
        assert!(message.as_str().unwrap().contains("owner"), "{key}: {message}");
        let (_, listed) = tool(st, "list_settings", json!({"query": key})).await;
        assert_eq!(listed["settings"].as_array().unwrap().len(), 0, "{key} must not be listed");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// `list_settings` finds a setting by its words, has the page and the choices,
/// and hides a credential-shaped value; an agent's `settings.get` hides it too.
#[tokio::test]
async fn list_settings_finds_settings_and_hides_credentials() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    let (error, found) = tool(st, "list_settings", json!({"query": "dictation"})).await;
    assert!(!error, "{found}");
    let rows = found["settings"].as_array().unwrap();
    let keys: Vec<&str> = rows.iter().filter_map(|row| row["key"].as_str()).collect();
    assert!(keys.contains(&"speech.enabled") && keys.contains(&"speech.engine"), "{keys:?}");
    let engine = rows.iter().find(|row| row["key"] == "speech.engine").unwrap();
    assert_eq!((engine["page"].as_str(), engine["type"].as_str()), (Some("Speech"), Some("choice")));
    assert!(engine["choices"].as_array().unwrap().contains(&json!("local")), "{engine}");
    let (_, motion) = tool(st, "list_settings", json!({"query": "motion"})).await;
    let motion_row = motion["settings"].as_array().unwrap().iter().find(|row| row["key"] == "appearance.motion").cloned().unwrap();
    assert!(motion_row["choices"].as_array().unwrap().contains(&json!("reduced")), "{motion_row}");
    let (_, range) = tool(st, "list_settings", json!({"query": "botsAtOnce"})).await;
    let range_row = &range["settings"][0];
    assert_eq!((range_row["type"].as_str(), range_row["min"].as_i64(), range_row["max"].as_i64()), (Some("integer"), Some(1), Some(16)));
    // The whole catalogue is capped and says how many matched.
    let (_, all) = tool(st, "list_settings", json!({})).await;
    assert!(all["settings"].as_array().unwrap().len() <= 100, "at most 100 rows");
    assert!(all["matched"].as_u64().unwrap() > 80, "the catalogue is reported as matched");
    // A credential-shaped stored value never comes back from either path.
    crate::dispatch(st, "settings.set", json!({"key": "hints.seen", "value": ["ghp_0123456789abcdefghijklmnop"]})).await.unwrap();
    let (_, hints) = tool(st, "list_settings", json!({"query": "hints.seen"})).await;
    assert_eq!(hints["settings"][0]["value"], "[hidden]", "{hints}");
    let (_, settings) = tool(st, "retinue_call", json!({"action": "settings.get", "params": {}})).await;
    assert_eq!(settings["hints.seen"], "[hidden]", "{settings}");
    // Below the owner level the tool is not offered.
    rpc(st, "external.setTier", &json!({"tier": "operator"})).await.unwrap();
    let (error, message) = tool(st, "list_settings", json!({})).await;
    assert!(error && message.as_str().unwrap().contains("Owner level"), "{message}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Settings with their own RPC family are reached by their method, not through
/// `settings.set`: web, telemetry, machine, remote, channel, custom models,
/// auto-merge and lanes, every one at the level its row names.
#[tokio::test]
async fn family_routed_settings_work_at_owner_level() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
    // web.*: status and the port (the listener is off, so the port may change).
    let (error, web) = tool(st, "retinue_call", json!({"action": "web.status", "params": {}})).await;
    assert!(!error && web["enabled"] == false, "{web}");
    let (error, port) = tool(st, "retinue_call", json!({"action": "web.setPort", "params": {"port": 49000}})).await;
    assert!(!error, "{port}");
    assert_eq!(port["port"], 49000, "{port}");
    // telemetry.*: read, never switched, neither way and by neither path (owner, 26 December 2026).
    assert!(!tool(st, "retinue_call", json!({"action": "telemetry.status", "params": {}})).await.0);
    for (action, params) in [
        ("telemetry.setEnabled", json!({"enabled": true, "confirm": true})),
        ("telemetry.setEnabled", json!({"enabled": false})),
        ("settings.set", json!({"key": "telemetry.enabled", "value": true})),
    ] {
        let (error, message) = tool(st, "retinue_call", json!({"action": action, "params": params})).await;
        assert!(error, "{action}: {message}");
    }
    assert_ne!(st.db.settings().unwrap()["telemetry.enabled"], true);
    // machine.*: the family row covers machine.self and its rename (machine.name).
    let (error, machine) = tool(st, "retinue_call", json!({"action": "machine.self", "params": {}})).await;
    assert!(!error, "{machine}");
    let original = machine["name"].as_str().unwrap().to_owned();
    let (error, renamed) = tool(st, "retinue_call", json!({"action": "machine.self.rename", "params": {"name": "Test Rig"}})).await;
    assert!(!error, "{renamed}");
    assert_eq!(renamed["name"], "Test Rig");
    tool(st, "retinue_call", json!({"action": "machine.self.rename", "params": {"name": original}})).await;
    // remote.*: approvals from remote, a safe write.
    let (error, security) = tool(st, "retinue_call", json!({"action": "remote.security.set", "params": {"approvalsFromRemote": true}})).await;
    assert!(!error, "{security}");
    let (_, read) = tool(st, "retinue_call", json!({"action": "remote.security.get", "params": {}})).await;
    assert_eq!(read["approvalsFromRemote"], true, "{read}");
    tool(st, "retinue_call", json!({"action": "remote.security.set", "params": {"approvalsFromRemote": false}})).await;
    // channel.*: the list reads; a write without a channel is its own refusal,
    // never an origin one.
    assert!(!tool(st, "retinue_call", json!({"action": "channel.list", "params": {}})).await.0);
    let (error, message) = tool(st, "retinue_call", json!({"action": "channel.update", "params": {"kind": "telegram", "approvals": true}})).await;
    assert!(error && !message.as_str().unwrap().to_lowercase().contains("desktop"), "the origin is not the refusal: {message}");
    // model.custom.*, proposal.autoMerge.* and orchestrator.lanes.*.
    assert!(!tool(st, "retinue_call", json!({"action": "model.custom.list", "params": {"provider": "codex"}})).await.0);
    let repo = temp_dir("auto-merge");
    let (error, auto) = tool(st, "retinue_call", json!({"action": "proposal.autoMerge.get", "params": {"repo": repo.to_string_lossy()}})).await;
    assert!(!error && auto["enabled"] == false, "{auto}");
    let (error, off) = tool(st, "retinue_call", json!({"action": "proposal.autoMerge.set", "params": {"repo": repo.to_string_lossy(), "enabled": false}})).await;
    assert!(!error, "{off}");
    assert!(!tool(st, "retinue_call", json!({"action": "orchestrator.lanes.get", "params": {}})).await.0);
    let _ = std::fs::remove_dir_all(&repo);
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// Phase 4: the rest of the app (14 December 2026)

/// One `retinue_call`, as the agent makes it. Boxed: the dispatch future is large
/// in a debug build, and a long test that awaits it several times would otherwise
/// overflow the test thread's stack.
fn call<'a>(st: &'a AppState, action: &'a str, params: Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = (bool, Value)> + 'a>> {
    Box::pin(async move { tool(st, "retinue_call", json!({"action": action, "params": params})).await })
}

/// The fixture at the owner level (the MCP never enables at owner; set it after).
async fn owner(st: &AppState) {
    rpc(st, "external.setTier", &json!({"tier": "owner", "confirm": true})).await.unwrap();
}

/// A project folder with a few files for the search and preview rows.
fn project_folder(label: &str) -> std::path::PathBuf {
    let dir = temp_dir(label);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("README.md"), "# Phase four\n\nThe needle lives here.\n").unwrap();
    std::fs::write(dir.join("src").join("main.rs"), "fn main() { println!(\"needle\"); }\n").unwrap();
    dir
}

#[tokio::test]
async fn phase4_a_project_lifecycle_works_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    owner(st).await;
    let folder = project_folder("phase4-project");
    let base = temp_dir("phase4-share");
    let shared = base.join("incoming");
    std::fs::create_dir_all(&shared).unwrap();
    crate::dispatch(st, "settings.set", json!({"key": "projects.devices.enabled", "value": true})).await.unwrap();
    crate::dispatch(st, "settings.set", json!({"key": "projects.devices.folder", "value": base.to_string_lossy()})).await.unwrap();
    // Create, read, update.
    let (error, created) = call(st, "project.create", json!({"name": "Phase Four", "path": folder.to_string_lossy()})).await;
    assert!(!error, "{created}");
    let project = created["project"]["id"].as_str().unwrap().to_owned();
    let (error, updated) = call(st, "project.update", json!({"projectId": project, "description": "The rest of the app", "tags": ["phase4"]})).await;
    assert!(!error, "{updated}");
    assert_eq!(updated["project"]["description"], "The rest of the app");
    assert!(!call(st, "project.list", json!({})).await.0);
    assert!(!call(st, "project.suggestions", json!({"projectId": project})).await.0);
    // Members: hire and release the fixture's bot.
    let (error, hired) = call(st, "project.hire", json!({"projectId": project, "agentId": c.agent})).await;
    assert!(!error, "{hired}");
    let (error, members) = call(st, "project.members", json!({"projectId": project})).await;
    assert!(!error, "{members}");
    assert!(members["members"].as_array().unwrap().iter().any(|row| row["agentId"] == c.agent.as_str()), "{members}");
    let (error, released) = call(st, "project.release", json!({"projectId": project, "agentId": c.agent})).await;
    assert!(!error, "{released}");
    // Icon and favicon.
    let (error, icon) = call(st, "project.icon.set", json!({"projectId": project, "icon": {"kind": "emoji", "value": "🚀"}})).await;
    assert!(!error, "{icon}");
    let (error, favicon) = call(st, "project.favicon", json!({"projectId": project})).await;
    assert!(!error && favicon["found"] == false, "{favicon}");
    // Search inside the project's own folder.
    let (error, files) = call(st, "project.files.search", json!({"projectId": project, "query": "readme"})).await;
    assert!(!error, "{files}");
    let (error, content) = call(st, "project.content.search", json!({"projectId": project, "query": "needle"})).await;
    assert!(!error, "{content}");
    // 24 December 2026 (flipped on purpose; it asserted that these worked). A set-up
    // script is a command nobody is asked about and the shared file carries one, so an
    // agent writes neither at any level. Reading it, and withdrawing trust, still work.
    let stored = st.db.project_get(&project).unwrap()["overrides"].clone();
    for overrides in [json!({"setupScript": "echo phase4"}), json!({"approvalMode": "ask"})] {
        let (error, refused) = call(st, "project.update", json!({"projectId": project, "description": "Not this", "overrides": overrides})).await;
        assert!(error && refused.to_string().contains("overrides"), "{refused}");
    }
    let after = st.db.project_get(&project).unwrap();
    assert_eq!(after["overrides"], stored);
    assert_eq!(after["description"], "The rest of the app", "a refused call changes nothing at all");
    // The handler refuses it too, whichever door the call came through.
    for origin in [crate::router::DispatchOrigin::ExternalMcp, crate::router::DispatchOrigin::Remote] {
        let refused = crate::router::dispatch_as(origin, st, "project.update", json!({"projectId": project, "overrides": {"setupScript": "echo phase4"}})).await.unwrap_err();
        assert_eq!(refused.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(st.db.project_get(&project).unwrap()["overrides"], stored);
    crate::dispatch(st, "project.update", json!({"projectId": project, "overrides": {"setupScript": "echo phase4"}})).await.unwrap();
    let (error, refused) = call(st, "project.sharedSettings.write", json!({"projectId": project, "confirm": true})).await;
    assert!(error && refused.to_string().contains("not available to agents"), "{refused}");
    assert!(!folder.join(".retinue.json").exists());
    crate::dispatch(st, "project.sharedSettings.write", json!({"projectId": project, "confirm": true})).await.unwrap();
    let (error, untrusted) = call(st, "project.sharedSettings.untrust", json!({"projectId": project})).await;
    assert!(!error, "{untrusted}");
    let (error, read) = call(st, "project.sharedSettings.get", json!({"projectId": project})).await;
    assert!(!error, "{read}");
    assert_eq!((&read["found"], &read["trusted"]), (&json!(true), &json!(false)), "{read}");
    let (error, refused) = call(st, "project.sharedSettings.trust", json!({"projectId": project, "confirm": true, "hash": read["hash"]})).await;
    assert!(error && refused.to_string().contains("not available to agents"), "{refused}");
    assert_eq!(call(st, "project.sharedSettings.get", json!({"projectId": project})).await.1["trusted"], false);
    // Discovery and the shared-folder rows.
    assert!(!call(st, "project.discover", json!({"folder": base.to_string_lossy(), "depth": 1})).await.0);
    assert!(!call(st, "project.browse", json!({})).await.0);
    let (error, from_folder) = call(st, "project.createFromFolder", json!({"path": shared.to_string_lossy(), "name": "From A Folder"})).await;
    assert!(!error, "{from_folder}");
    assert!(!call(st, "project.findByIdentity", json!({"identity": "github.com/example/phase-four"})).await.0);
    assert!(!call(st, "project.clone.list", json!({})).await.0);
    assert!(!call(st, "project.scaffold.status", json!({})).await.0);
    // Deleting a project for good asks first, then deletes nothing until approved.
    let home = conversation(st, &c.agent, "Card home").await;
    let (error, pending) = call(st, "project.delete", json!({"projectId": project})).await;
    assert!(!error, "{pending}");
    assert_eq!(pending["status"], "pending_approval", "{pending}");
    assert!(st.db.project_get(&project).is_ok(), "nothing is deleted before the owner answers");
    let id = pending["proposalId"].as_str().unwrap().to_owned();
    assert_eq!(st.db.proposal_get(&id).unwrap()["sessionId"], json!(home));
    let decided = crate::dispatch(st, "proposal.decide", json!({"id": id, "decision": "approve"})).await.unwrap();
    assert_eq!(decided["result"]["deleted"], true, "{decided}");
    assert!(st.db.project_get(&project).is_err(), "the approved card deleted the project");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&c.dir);
}


#[tokio::test]
async fn phase4_a_task_lifecycle_works_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    // Create, read, edit, plan a check, reorder.
    let (error, created) = call(st, "task.create", json!({"title": "Phase four", "brief": "Inspect the files", "doneGoal": "The suite is green", "reportBack": "What changed"})).await;
    assert!(!error, "{created}");
    let task = created["task"].clone();
    let id = task["id"].as_str().unwrap().to_owned();
    assert_eq!(task["state"], "unassigned");
    let version = task["version"].as_i64().unwrap();
    let (error, updated) = call(st, "task.update", json!({"taskId": id, "expectedVersion": version, "title": "Phase four, renamed", "brief": "Look again"})).await;
    assert!(!error, "{updated}");
    let version = updated["task"]["version"].as_i64().unwrap();
    let at = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let (error, checked) = call(st, "task.checkBack", json!({"taskId": id, "expectedVersion": version, "at": at})).await;
    assert!(!error, "{checked}");
    assert!(checked["task"]["nextCheckAt"].is_string(), "{checked}");
    assert!(!call(st, "task.list", json!({})).await.0);
    let version = st.db.task_get(&id).unwrap()["version"].as_i64().unwrap();
    // Dispatch to the fixture's bot; the turn ends and the run waits for the owner.
    let (error, dispatched) = call(st, "task.dispatch", json!({"taskId": id, "assigneeAgentId": c.agent, "expectedVersion": version, "idempotencyKey": "phase4-1"})).await;
    assert!(!error, "{dispatched}");
    assert_eq!(dispatched["disposition"], "started", "{dispatched}");
    let run_id = dispatched["run"]["id"].as_str().unwrap().to_owned();
    let session = dispatched["run"]["sessionId"].as_str().unwrap().to_owned();
    let (_, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert_eq!(waited["done"], true, "{waited}");
    let (error, runs) = call(st, "task.runs", json!({"taskId": id})).await;
    assert!(!error, "{runs}");
    let run = runs["runs"].as_array().unwrap().iter().find(|row| row["id"] == run_id.as_str()).cloned().unwrap();
    assert_eq!(run["state"], "awaiting_review", "{run}");
    let (error, current) = call(st, "task.get", json!({"taskId": id})).await;
    assert!(!error, "{current}");
    assert_eq!(current["task"]["state"], "awaiting_review", "{current}");
    let version = current["task"]["version"].as_i64().unwrap();
    // The owner's review closes it.
    let (error, reviewed) = call(st, "task.review", json!({"taskId": id, "runId": run_id, "decision": "done", "evidence": "The suite is green and the diff is small.", "expectedVersion": version})).await;
    assert!(!error, "{reviewed}");
    assert_eq!(reviewed["task"]["state"], "done", "{reviewed}");
    assert_eq!(reviewed["run"]["state"], "done", "{reviewed}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn phase4_task_cancel_unassign_and_stop_work_through_retinue_call() {
    let c = fixture("operator", true).await;
    let st = &c.st;
    owner(st).await;
    // A global pause queues the run, so unassign and cancel have their states.
    crate::dispatch(st, "settings.set", json!({"key": "task.globalPaused", "value": true})).await.unwrap();
    let (error, created) = call(st, "task.create", json!({"title": "Queued", "brief": "b", "doneGoal": "d", "reportBack": "r"})).await;
    assert!(!error, "{created}");
    let id = created["task"]["id"].as_str().unwrap().to_owned();
    let (error, dispatched) = call(st, "task.dispatch", json!({"taskId": id, "assigneeAgentId": c.agent, "expectedVersion": 1, "idempotencyKey": "phase4-q1"})).await;
    assert!(!error, "{dispatched}");
    assert_eq!(dispatched["disposition"], "queued", "{dispatched}");
    // A second queued task lets the first move ahead of it.
    let (_, second_created) = call(st, "task.create", json!({"title": "Queued two", "brief": "b", "doneGoal": "d", "reportBack": "r"})).await;
    let second = second_created["task"]["id"].as_str().unwrap().to_owned();
    let (error, second_queued) = call(st, "task.dispatch", json!({"taskId": second, "assigneeAgentId": c.agent, "expectedVersion": 1, "idempotencyKey": "phase4-q1b"})).await;
    assert!(!error, "{second_queued}");
    let version = st.db.task_get(&second).unwrap()["version"].as_i64().unwrap();
    let (error, reordered) = call(st, "task.reorder", json!({"taskId": second, "beforeTaskId": id, "expectedVersion": version})).await;
    assert!(!error, "{reordered}");
    assert_eq!(reordered["task"]["queuePosition"], 0);
    let version = st.db.task_get(&id).unwrap()["version"].as_i64().unwrap();
    let (error, unassigned) = call(st, "task.unassign", json!({"taskId": id, "expectedVersion": version})).await;
    assert!(!error, "{unassigned}");
    assert_eq!(unassigned["task"]["state"], "unassigned");
    // Dispatch again and cancel it while it waits.
    let version = st.db.task_get(&id).unwrap()["version"].as_i64().unwrap();
    let (error, again) = call(st, "task.dispatch", json!({"taskId": id, "assigneeAgentId": c.agent, "expectedVersion": version, "idempotencyKey": "phase4-q2"})).await;
    assert!(!error, "{again}");
    let version = st.db.task_get(&id).unwrap()["version"].as_i64().unwrap();
    let (error, cancelled) = call(st, "task.cancel", json!({"taskId": id, "expectedVersion": version})).await;
    assert!(!error, "{cancelled}");
    assert_eq!(cancelled["task"]["state"], "cancelled");
    // Clear the other queued task too, so the running stop below has no queued start.
    let second_version = st.db.task_get(&second).unwrap()["version"].as_i64().unwrap();
    let (error, second_cancelled) = call(st, "task.cancel", json!({"taskId": second, "expectedVersion": second_version})).await;
    assert!(!error, "{second_cancelled}");
    // A running task stops: the hold adapter keeps the turn live.
    crate::dispatch(st, "settings.set", json!({"key": "task.globalPaused", "value": false})).await.unwrap();
    let (error, created) = call(st, "task.create", json!({"title": "Running", "brief": "b", "doneGoal": "d", "reportBack": "r"})).await;
    assert!(!error, "{created}");
    let running = created["task"]["id"].as_str().unwrap().to_owned();
    let (error, started) = call(st, "task.dispatch", json!({"taskId": running, "assigneeAgentId": c.agent, "expectedVersion": 1, "idempotencyKey": "phase4-r1"})).await;
    assert!(!error, "{started}");
    assert_eq!(started["disposition"], "started", "{started}");
    let version = st.db.task_get(&running).unwrap()["version"].as_i64().unwrap();
    let (error, stopped) = call(st, "task.stop", json!({"taskId": running, "expectedVersion": version})).await;
    assert!(!error, "{stopped}");
    assert_eq!(stopped["stopRequested"], true, "{stopped}");
    let runs = st.db.task_runs_list(&running).unwrap();
    assert!(runs.iter().any(|row| row["cancelRequestedAt"].is_string()), "{runs:?}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 14 December 2026 (`employee-ades.md` idea 3): every refusal an outside agent
/// meets keeps its sentence and carries the machine-readable object beside it.
#[tokio::test]
async fn retinue_call_refusals_carry_a_structured_object_and_keep_their_sentence() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    // An excluded action.
    let excluded = raw_tool(st, "retinue_call", json!({"action": "vault.reveal", "params": {"id": "x"}})).await;
    assert_eq!(excluded["isError"], true, "{excluded}");
    let text = excluded["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("vault.reveal is not available to agents: "), "the sentence is unchanged: {text}");
    let refusal = &excluded["structuredContent"]["refusal"];
    assert_eq!(refusal["action"], "vault.reveal");
    assert_eq!(refusal["reason"], "excluded_action");
    assert_eq!(refusal["rule"], "agent_actions.json");
    assert!(refusal["remediation"].as_str().is_some_and(|text| !text.is_empty()));
    // An action above this level.
    let above = raw_tool(st, "retinue_call", json!({"action": "settings.set", "params": {"key": "appearance.style", "value": "stone"}})).await;
    assert_eq!(above["isError"], true, "{above}");
    assert_eq!(above["content"][0]["text"], "settings.set needs the Owner level in Retinue › Settings › Connections.", "the sentence is unchanged");
    assert_eq!(above["structuredContent"]["refusal"]["reason"], "not_allowed_at_level");
    assert_eq!(above["structuredContent"]["refusal"]["action"], "settings.set");
    // Full access is the owner's switch, refused wherever it appears.
    let full = raw_tool(st, "retinue_call", json!({"action": "session.permissions.set", "params": {"sessionId": "x", "approvalMode": "bypass"}})).await;
    assert_eq!(full["isError"], true, "{full}");
    assert_eq!(full["content"][0]["text"], "Full access needs the owner's switch in Retinue › Settings › Connections.", "the sentence is unchanged");
    assert_eq!(full["structuredContent"]["refusal"]["reason"], "full_access_refused");
    // A credential value never passes through an agent.
    let credential = raw_tool(st, "retinue_call", json!({"action": "connector.add", "params": {"name": "X", "command": "npx x", "apiKey": "secret-value"}})).await;
    assert_eq!(credential["isError"], true, "{credential}");
    let text = credential["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("The \"apiKey\" field is a credential value"), "the sentence is unchanged: {text}");
    assert_eq!(credential["structuredContent"]["refusal"]["reason"], "excluded_action");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 14 December 2026 (`employee-ades.md` idea 10): an outside agent may cancel a
/// task it assigned and not one another client assigned.
#[tokio::test]
async fn an_outside_agent_cancels_only_the_task_it_assigned() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    crate::dispatch(st, "settings.set", json!({"key": "task.globalPaused", "value": true})).await.unwrap();
    route(st, "ext.hello", &json!({"clientName": "Claude Code"})).await.unwrap();
    let (error, created) = call(st, "task.create", json!({"title": "Mine", "brief": "b", "doneGoal": "d", "reportBack": "r"})).await;
    assert!(!error, "{created}");
    let task = created["task"].clone();
    assert_eq!(task["assignedBy"], "external:Claude Code");
    let id = task["id"].as_str().unwrap().to_owned();
    let (error, dispatched) = call(st, "task.dispatch", json!({"taskId": id, "assigneeAgentId": c.agent, "expectedVersion": task["version"], "idempotencyKey": "outside-1"})).await;
    assert!(!error, "{dispatched}");
    assert_eq!(dispatched["task"]["assignedBy"], "external:Claude Code");
    let version = st.db.task_get(&id).unwrap()["version"].as_i64().unwrap();
    // Another client on the same MCP may not cancel it.
    route(st, "ext.hello", &json!({"clientName": "Other Client"})).await.unwrap();
    let refused = raw_tool(st, "retinue_call", json!({"action": "task.cancel", "params": {"taskId": id, "expectedVersion": version}})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(refused["content"][0]["text"], "Only the CEO or the bot that assigned it can cancel this task; report it blocked instead.");
    let refusal = &refused["structuredContent"]["refusal"];
    assert_eq!(refusal["action"], "task.cancel");
    assert_eq!(refusal["reason"], "custody");
    assert_eq!(refusal["rule"], "tasks.rs (task custody)");
    // The assigning client may.
    route(st, "ext.hello", &json!({"clientName": "Claude Code"})).await.unwrap();
    let (error, cancelled) = call(st, "task.cancel", json!({"taskId": id, "expectedVersion": version})).await;
    assert!(!error, "{cancelled}");
    assert_eq!(cancelled["task"]["state"], "cancelled");
    let _ = std::fs::remove_dir_all(&c.dir);
}



#[tokio::test]
async fn phase4_an_automation_lifecycle_works_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    // Create and read.
    let (error, created) = call(st, "automation.create", json!({"agentId": c.agent, "name": "Phase four", "prompt": "Summarise the day.", "schedule": {"kind": "cron", "cron": "0 3 * * *", "timezone": "UTC"}})).await;
    assert!(!error, "{created}");
    let automation = created["automation"].clone();
    let id = automation["id"].as_str().unwrap().to_owned();
    assert_eq!(automation["name"], "Phase four");
    // A check command runs in a shell with nobody watching, so an agent can neither set nor clear one.
    for (method, params) in [("automation.create", json!({"agentId": c.agent, "name": "Checked", "prompt": "Go.", "checkCommand": "true", "schedule": {"kind": "cron", "cron": "0 3 * * *", "timezone": "UTC"}})), ("automation.update", json!({"id": id, "checkCommand": null}))] {
        let (error, refused) = call(st, method, params).await;
        assert!(error && refused.to_string().contains("Only the owner can set the command that runs before a schedule."), "{method}: {refused}");
    }
    assert!(!call(st, "automation.list", json!({"agentId": c.agent})).await.0);
    let (error, fetched) = call(st, "automation.get", json!({"id": id})).await;
    assert!(!error && fetched["automation"]["id"] == id.as_str(), "{fetched}");
    let (error, preview) = call(st, "automation.preview", json!({"schedule": {"kind": "cron", "cron": "0 3 * * *", "timezone": "UTC"}, "count": 2})).await;
    assert!(!error, "{preview}");
    assert_eq!(preview["utc"].as_array().unwrap().len(), 2, "{preview}");
    // Update, then run it once and see the run finish.
    let (error, updated) = call(st, "automation.update", json!({"id": id, "name": "Phase four, renamed", "prompt": "Summarise the week."})).await;
    assert!(!error, "{updated}");
    assert_eq!(updated["automation"]["name"], "Phase four, renamed");
    let (error, ran) = call(st, "automation.run_now", json!({"id": id})).await;
    assert!(!error, "{ran}");
    assert_eq!(ran["run"]["automationId"], id.as_str(), "{ran}");
    let session = ran["run"]["sessionId"].as_str().unwrap().to_owned();
    let (_, waited) = tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
    assert_eq!(waited["done"], true, "{waited}");
    let (error, runs) = call(st, "automation.runs", json!({"id": id, "limit": 10})).await;
    assert!(!error, "{runs}");
    let run = runs["runs"].as_array().unwrap().iter().find(|row| row["id"] == ran["run"]["id"]).cloned().unwrap();
    assert!(matches!(run["status"].as_str(), Some("completed" | "completed_with_actions" | "failed" | "cancelled")), "{run}");
    // Pause and resume.
    let (error, paused) = call(st, "automation.pause", json!({"id": id})).await;
    assert!(!error && paused["automation"]["enabled"] == false, "{paused}");
    let (error, resumed) = call(st, "automation.resume", json!({"id": id})).await;
    assert!(!error && resumed["automation"]["enabled"] == true, "{resumed}");
    // The update/disable webhook rows work without enabling one.
    let (error, webhook) = call(st, "automation.webhook.update", json!({"id": id, "includeBody": true})).await;
    assert!(!error, "{webhook}");
    let (error, disabled) = call(st, "automation.webhook.disable", json!({"id": id})).await;
    assert!(!error && disabled["webhook"]["enabled"] == false, "{disabled}");
    // Delete.
    let (error, deleted) = call(st, "automation.delete", json!({"id": id})).await;
    assert!(!error && deleted["deleted"] == true, "{deleted}");
    let (_, listed) = call(st, "automation.list", json!({})).await;
    assert!(!listed["automations"].as_array().unwrap().iter().any(|row| row["id"] == id.as_str()), "{listed}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn phase4_skills_and_memory_lifecycles_work_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    // A skill to import, read and switch.
    let source = temp_dir("phase4-skill");
    let skill = source.join("alpha");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "---\nname: alpha\ndescription: Alpha skill.\n---\n\nInstructions for alpha.\n").unwrap();
    let (error, imported) = call(st, "skills.import", json!({"path": skill.to_string_lossy()})).await;
    assert!(!error, "{imported}");
    assert!(imported["imported"].as_array().unwrap().contains(&json!("alpha")), "{imported}");
    let (error, listed) = call(st, "skills.list", json!({})).await;
    assert!(!error && listed["skills"].as_array().unwrap().iter().any(|row| row["name"] == "alpha"), "{listed}");
    let (error, read) = call(st, "skills.get", json!({"name": "alpha"})).await;
    assert!(!error && read["body"].as_str().unwrap().contains("Instructions for alpha"), "{read}");
    let (error, offered) = call(st, "skills.forAgent", json!({"agentId": c.agent})).await;
    assert!(!error && offered["skills"].as_array().unwrap().iter().any(|row| row["name"] == "alpha"), "{offered}");
    let (error, toggled) = call(st, "skills.toggle", json!({"name": "alpha", "enabled": false, "agentId": c.agent})).await;
    assert!(!error, "{toggled}");
    assert!(toggled["skill"]["disabledFor"].as_array().unwrap().iter().any(|id| id == c.agent.as_str()), "{toggled}");
    assert!(!call(st, "skills.scan", json!({})).await.0);
    // A learned skill, the way a bot's own tool writes one.
    st.db.create_session_for_agent("phase4-learned", "ext-rt", "codex", ".", "Learned", Some(&c.agent)).unwrap();
    st.db.update_session_state("phase4-learned", "idle").unwrap();
    // The bot's own tool only writes inside a turn the owner started; record one.
    st.active_turns.lock().await.insert("phase4-learned".into(), "phase4-turn".into());
    crate::skills::note_turn_origin("phase4-learned", "phase4-turn", true);
    crate::skills::tool_save(st, "phase4-learned", &json!({"name": "learned-one", "description": "A learned skill", "body": "Do the learned thing."})).await.unwrap();
    st.active_turns.lock().await.remove("phase4-learned");
    let (error, learned) = call(st, "skills.learned.list", json!({})).await;
    assert!(!error && learned["skills"].as_array().unwrap().iter().any(|row| row["name"] == "learned-one"), "{learned}");
    let (error, edited) = call(st, "skills.learned.edit", json!({"name": "learned-one", "description": "An edited learned skill"})).await;
    assert!(!error, "{edited}");
    let (error, approved) = call(st, "skills.learned.approve", json!({"name": "learned-one"})).await;
    assert!(!error, "{approved}");
    // Forgetting a learned skill for good asks the owner first.
    let (error, pending_forget) = call(st, "skills.learned.forget", json!({"name": "learned-one", "confirm": true})).await;
    assert!(!error && pending_forget["status"] == "pending_approval", "{pending_forget}");
    assert!(st.db.skills_get("learned-one").is_ok(), "nothing is forgotten before the owner answers");
    let forget_id = pending_forget["proposalId"].as_str().unwrap().to_owned();
    let decided = crate::dispatch(st, "proposal.decide", json!({"id": forget_id, "decision": "approve"})).await.unwrap();
    assert_eq!(decided["result"]["forgotten"], true, "{decided}");
    assert!(st.db.skills_get("learned-one").is_err(), "the approved card forgot it");
    // Deleting a shared skill for good also asks first.
    let (error, pending_delete) = call(st, "skills.delete", json!({"name": "alpha"})).await;
    assert!(!error && pending_delete["status"] == "pending_approval", "{pending_delete}");
    assert!(st.db.skills_get("alpha").is_ok(), "nothing is deleted before the owner answers");
    let delete_id = pending_delete["proposalId"].as_str().unwrap().to_owned();
    crate::dispatch(st, "proposal.decide", json!({"id": delete_id, "decision": "approve"})).await.unwrap();
    assert!(st.db.skills_get("alpha").is_err(), "the approved card deleted it");
    let _ = std::fs::remove_dir_all(&source);
    // Memory: create, read, update, approve a pending note, delete and restore.
    let (error, created) = call(st, "memory.create", json!({"scope": "blob", "scopeId": c.agent, "kind": "fact", "title": "Short replies", "body": "Keep answers brief."})).await;
    assert!(!error, "{created}");
    let record = created["record"].clone();
    let id = record["id"].as_str().unwrap().to_owned();
    let version = record["version"].as_i64().unwrap();
    let (error, read) = call(st, "memory.get", json!({"id": id})).await;
    assert!(!error && read["record"]["title"] == "Short replies", "{read}");
    let (error, listed) = call(st, "memory.list", json!({"scope": "blob", "scopeId": c.agent, "limit": 10})).await;
    assert!(!error && listed["records"].as_array().unwrap().iter().any(|row| row["id"] == id.as_str()), "{listed}");
    let (error, updated) = call(st, "memory.update", json!({"id": id, "expectedVersion": version, "body": "Keep answers very brief."})).await;
    assert!(!error, "{updated}");
    let pending = st.db.memory_create(&json!({"scope": "blob", "scopeId": c.agent, "kind": "fact", "title": "Pending note", "body": "A bot wrote this.", "origin": "agent", "reviewed": false})).unwrap();
    let pending_id = pending["id"].as_str().unwrap().to_owned();
    let (error, approved) = call(st, "memory.approve", json!({"id": pending_id})).await;
    assert!(!error, "{approved}");
    let version = st.db.memory_get(&id).unwrap()["version"].as_i64().unwrap();
    let (error, deleted) = call(st, "memory.delete", json!({"id": id, "expectedVersion": version})).await;
    assert!(!error && deleted["deleted"] == true, "{deleted}");
    let (error, restored) = call(st, "memory.restore", json!({"id": id})).await;
    assert!(!error, "{restored}");
    assert_eq!(restored["record"]["id"], id.as_str());
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 24 December 2026: `allow` on a connector's tool ends its approval card for good, so
/// it is the owner's level, as a permission rule is.
#[tokio::test]
async fn an_operator_agent_cannot_end_a_connectors_approval_card() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    st.db.connector_insert("conn-rule", "Rules", "https://example.invalid/mcp", "none", "off").unwrap();
    let (error, refused) = call(st, "connector.tool.rule", json!({"id": "conn-rule", "tool": "probe", "rule": "allow"})).await;
    assert!(error && refused.to_string().contains("needs the Owner level"), "{refused}");
    assert!(!st.db.connector_rules("conn-rule").unwrap().contains_key("probe"), "no rule means the card is still shown");
    owner(st).await;
    let (error, rule) = call(st, "connector.tool.rule", json!({"id": "conn-rule", "tool": "probe", "rule": "deny"})).await;
    assert!(!error && rule["rule"] == "deny", "{rule}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn phase4_connectors_channels_and_accounts_work_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    owner(st).await;
    // Connectors: a seeded row (adding one phones its address, covered in the
    // unexercised list), then the switch, a tool rule, remove.
    st.db.connector_insert("conn-phase4", "Phase Four", "https://example.invalid/mcp", "none", "off").unwrap();
    let (error, listed) = call(st, "connector.list", json!({})).await;
    assert!(!error && listed["connectors"].as_array().unwrap().iter().any(|row| row["id"] == "conn-phase4"), "{listed}");
    let (error, updated) = call(st, "connector.update", json!({"id": "conn-phase4", "enabled": false, "name": "Phase Four, renamed"})).await;
    assert!(!error, "{updated}");
    assert_eq!(updated["connector"]["enabled"], false, "{updated}");
    let (error, rule) = call(st, "connector.tool.rule", json!({"id": "conn-phase4", "tool": "probe", "rule": "deny"})).await;
    assert!(!error && rule["rule"] == "deny", "{rule}");
    let (error, removed) = call(st, "connector.remove", json!({"id": "conn-phase4", "confirm": true})).await;
    assert!(!error, "{removed}");
    assert!(!call(st, "connector.list", json!({})).await.1["connectors"].as_array().unwrap().iter().any(|row| row["id"] == "conn-phase4"));
    // Channels: a seeded Telegram row, its approvals switch, then disconnect.
    st.db.channel_put("telegram", &json!({"kind": "telegram", "status": "off", "detail": null, "account": null, "peer": null, "approvals": true, "sessionId": null, "candidate": null, "lastMessageAt": null, "updatedAt": Utc::now().to_rfc3339()})).unwrap();
    let (error, channels) = call(st, "channel.list", json!({})).await;
    assert!(!error && channels["channels"].as_array().unwrap().iter().any(|row| row["kind"] == "telegram"), "{channels}");
    let (error, updated) = call(st, "channel.update", json!({"kind": "telegram", "approvals": false})).await;
    assert!(!error, "{updated}");
    assert_eq!(updated["channel"]["approvals"], false, "{updated}");
    let (error, disconnected) = call(st, "channel.disconnect", json!({"kind": "telegram"})).await;
    assert!(!error, "{disconnected}");
    assert!(st.db.channel_get("telegram").unwrap().is_none(), "the channel row is gone");
    // Accounts: create, list, rename, check and delete, by the owner-level RPCs.
    let (error, created) = call(st, "account.create", json!({"provider": "codex", "name": "Phase Four"})).await;
    assert!(!error, "{created}");
    let account = created["account"]["id"].as_str().unwrap().to_owned();
    let (error, accounts) = call(st, "account.list", json!({})).await;
    assert!(!error && accounts["accounts"].as_array().unwrap().iter().any(|row| row["id"] == account.as_str()), "{accounts}");
    let (error, renamed) = call(st, "account.rename", json!({"id": account, "name": "Renamed"})).await;
    assert!(!error && renamed["account"]["name"] == "Renamed", "{renamed}");
    let (error, checked) = call(st, "account.check", json!({"id": account})).await;
    assert!(!error, "{checked}");
    let (error, deleted) = call(st, "account.delete", json!({"id": account, "confirm": true})).await;
    assert!(!error, "{deleted}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn phase4_backups_diagnostics_runtimes_machines_and_small_reads_work_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    owner(st).await;
    // A backup: export a document and preview it. Import is deliberately absent.
    let (error, exported) = call(st, "backup.export", json!({})).await;
    assert!(!error, "{exported}");
    let document = exported["document"].clone();
    assert!(document.is_object(), "{exported}");
    let (error, preview) = call(st, "backup.preview", json!({"document": document})).await;
    assert!(!error, "{preview}");
    // Diagnostics: the preview and the zip.
    let (error, diag) = call(st, "diagnostics.preview", json!({})).await;
    assert!(!error && diag["files"].is_array(), "{diag}");
    let (error, draft) = call(st, "diagnostics.issueDraft", json!({})).await;
    assert!(!error, "{draft}");
    let (error, zip) = call(st, "diagnostics.export", json!({})).await;
    assert!(!error && zip["sizeBytes"].as_u64().is_some_and(|size| size > 0), "{zip}");
    // Runtimes: the reads, a saved profile, and updates.list.
    let (error, runtimes) = call(st, "runtime.list", json!({})).await;
    assert!(!error && runtimes["runtimes"].as_array().unwrap().iter().any(|row| row["id"] == "ext-rt"), "{runtimes}");
    assert!(!call(st, "runtime.capabilities", json!({"runtimeId": "ext-rt"})).await.0);
    // The models read is served from the catalogue; seed one, as a probe would.
    let runtime = st.runtimes.read().await.iter().find(|row| row["id"] == "ext-rt").cloned().unwrap();
    crate::catalog::seed(st, &runtime, json!({"runtimeId": "ext-rt", "provider": "codex", "fallback": false, "validated": true, "models": [{"id": "some-model", "supportedThinking": ["low"], "defaultThinking": "low", "serviceTiers": []}]}));
    let (error, models) = call(st, "runtime.models", json!({"runtimeId": "ext-rt"})).await;
    assert!(!error, "{models}");
    let list = models["models"].as_array().unwrap_or_else(|| panic!("runtime.models reply: {models}"));
    assert!(list.iter().any(|row| row["id"] == "some-model"), "{models}");
    // Give the fixture's bot that model, so the conversation below can start.
    crate::dispatch(st, "agent.update", json!({"agentId": c.agent, "model": "some-model", "thinking": "low"})).await.unwrap();
    assert!(!call(st, "runtime.profile.list", json!({})).await.0);
    let (error, saved) = call(st, "runtime.profile.save", json!({"profile": {"id": "phase4-profile", "name": "Phase Four", "provider": "codex", "protocolFamily": "codex", "executablePath": "unused-test-runtime", "args": [], "workingDirectoryPolicy": "per_session"}})).await;
    assert!(!error && saved["saved"] == true, "{saved}");
    let (error, deleted) = call(st, "runtime.profile.delete", json!({"profileId": "phase4-profile"})).await;
    assert!(!error && deleted["deleted"] == true, "{deleted}");
    let (error, updates) = call(st, "runtime.updates.list", json!({})).await;
    assert!(!error, "{updates}");
    // Machines: the list and this machine's own identity.
    let (error, machines) = call(st, "machine.list", json!({})).await;
    assert!(!error, "{machines}");
    let (error, info) = call(st, "machine.info", json!({})).await;
    assert!(!error && info["version"].is_string(), "{info}");
    // The small read rows.
    assert!(!call(st, "doctor.run", json!({})).await.0);
    assert!(!call(st, "events.replay", json!({"after": 0})).await.0);
    assert!(!call(st, "quota.list", json!({})).await.0);
    assert!(!call(st, "usage.summary", json!({"days": 7})).await.0);
    assert!(!call(st, "worktree.abandoned", json!({})).await.0);
    assert!(!call(st, "terminal.list", json!({})).await.0);
    assert!(!call(st, "permission.pending", json!({})).await.0);
    assert!(!call(st, "permission.rules.list", json!({})).await.0);
    assert!(!call(st, "orchestrator.lanes.get", json!({})).await.0);
    let (error, lanes) = call(st, "orchestrator.lanes.set", json!({"lanes": null})).await;
    assert!(!error, "{lanes}");
    assert!(!call(st, "model.custom.list", json!({"provider": "codex"})).await.0);
    let (error, saved_model) = call(st, "model.custom.save", json!({"provider": "codex", "modelId": "phase-four-model", "label": "Phase Four", "efforts": ["low"]})).await;
    assert!(!error, "{saved_model}");
    let custom_id = saved_model["model"]["id"].as_str().unwrap().to_owned();
    let (error, deleted_model) = call(st, "model.custom.delete", json!({"id": custom_id})).await;
    assert!(!error && deleted_model["deleted"] == true, "{deleted_model}");
    assert!(!call(st, "proposal.autoMerge.get", json!({"repo": c.dir.to_string_lossy()})).await.0);
    assert!(!call(st, "app.snapshot", json!({})).await.0);
    // Search and messages need a conversation; the fixture's bot gets one.
    let session = conversation(st, &c.agent, "Phase four message").await;
    let (error, found) = call(st, "search.messages", json!({"query": "Phase four"})).await;
    assert!(!error, "{found}");
    let detail = st.db.session_detail(&session).unwrap();
    let message = detail["messages"].as_array().unwrap().iter().find(|row| row["role"] == "user").unwrap()["id"].as_str().unwrap().to_owned();
    let (error, reaction) = call(st, "message.reaction.toggle", json!({"sessionId": session, "messageId": message, "emoji": "👍"})).await;
    assert!(!error, "{reaction}");
    assert!(!call(st, "preview.servers", json!({"sessionId": session})).await.0);
    assert!(!call(st, "delegation.list", json!({"originSessionId": session})).await.0);
    assert!(!call(st, "preset.list", json!({})).await.0);
    assert!(!call(st, "permissions.policy.get", json!({})).await.0);
    assert!(!call(st, "reach.statement", json!({"agentId": c.agent})).await.0);
    assert!(!call(st, "subbot.list", json!({"agentId": c.agent})).await.0);
    assert!(!call(st, "exec.snapshot.latest", json!({"sessionId": session})).await.0);
    // Media preview reads a text file inside the conversation's own folder.
    let media_folder = temp_dir("phase4-media");
    std::fs::write(media_folder.join("notes.txt"), "a preview").unwrap();
    st.db.create_session_for_agent("phase4-media-session", "ext-rt", "codex", &media_folder.to_string_lossy(), "Media", Some(&c.agent)).unwrap();
    let (error, previewed) = call(st, "media.preview", json!({"sessionId": "phase4-media-session", "path": "notes.txt"})).await;
    assert!(!error, "{previewed}");
    let _ = std::fs::remove_dir_all(&media_folder);
    let _ = std::fs::remove_dir_all(&c.dir);
}


#[tokio::test]
async fn phase4_a_bot_comparison_lifecycle_works_through_retinue_call() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let second = make_test_bot(st, "Second").await;
    let runtime = st.runtimes.read().await.iter().find(|row| row["id"] == "ext-rt").cloned().unwrap();
    crate::catalog::seed(st, &runtime, json!({"runtimeId": "ext-rt", "provider": "codex", "fallback": false, "validated": true, "models": [{"id": "some-model", "supportedThinking": ["low"], "defaultThinking": "low", "serviceTiers": []}]}));
    crate::dispatch(st, "agent.update", json!({"agentId": c.agent, "model": "some-model", "thinking": "low"})).await.unwrap();
    crate::dispatch(st, "agent.update", json!({"agentId": second, "model": "some-model", "thinking": "low"})).await.unwrap();
    let (error, started) = call(st, "fanout.start", json!({"agentIds": [c.agent, second], "text": "Compare the two answers."})).await;
    assert!(!error, "{started}");
    let fanout = started["fanout"].clone();
    let id = fanout["id"].as_str().unwrap().to_owned();
    for row in fanout["rows"].as_array().unwrap() {
        if let Some(session) = row["sessionId"].as_str() {
            tool(st, "wait_for_turn", json!({"sessionId": session, "timeoutSecs": 10})).await;
        }
    }
    let (error, fetched) = call(st, "fanout.get", json!({"id": id})).await;
    assert!(!error && fetched["fanout"]["id"] == id.as_str(), "{fetched}");
    assert!(!call(st, "fanout.list", json!({"limit": 10})).await.0);
    let chosen = fetched["fanout"]["rows"].as_array().unwrap().iter().find_map(|row| row["sessionId"].as_str()).unwrap().to_owned();
    let (error, picked) = call(st, "fanout.pick", json!({"id": id, "sessionId": chosen})).await;
    assert!(!error, "{picked}");
    let (error, deleted) = call(st, "fanout.delete", json!({"id": id})).await;
    assert!(!error && deleted["deleted"] == true, "{deleted}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// 15 December 2026: every group method runs through `retinue_call` at the
/// operator level, through the window's own handlers.
#[tokio::test]
async fn retinue_call_manages_groups_through_the_action_table() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let folder = temp_dir("group-action-project");
    let project = crate::dispatch(st, "project.create", json!({"name": "Team", "path": folder.to_string_lossy()})).await.unwrap()["project"]["id"].as_str().unwrap().to_owned();
    let second = make_test_bot(st, "Second").await;
    let third = make_test_bot(st, "Third").await;
    let (error, created) = tool(st, "retinue_call", json!({"action": "group.create", "params": {"name": "Council", "projectId": project, "memberIds": [c.agent, second], "leadId": c.agent}})).await;
    assert!(!error, "{created}");
    let group_id = created["group"]["id"].as_str().unwrap().to_owned();
    let (error, listed) = tool(st, "retinue_call", json!({"action": "group.list"})).await;
    assert!(!error && listed["groups"].as_array().unwrap().iter().any(|group| group["id"] == group_id.as_str()), "{listed}");
    let (error, read) = tool(st, "retinue_call", json!({"action": "group.get", "params": {"groupId": group_id}})).await;
    assert!(!error && read["group"]["members"].as_array().unwrap().len() == 2, "{read}");
    let (error, page) = tool(st, "retinue_call", json!({"action": "group.messages", "params": {"groupId": group_id}})).await;
    assert!(!error && page["messages"].as_array().unwrap().len() == 1, "{page}");
    let (error, sent) = tool(st, "retinue_call", json!({"action": "group.send", "params": {"groupId": group_id, "text": "@Scout hello"}})).await;
    assert!(!error && sent["message"]["authorKind"] == "owner", "{sent}");
    let (error, reacted) = tool(st, "retinue_call", json!({"action": "group.reaction.set", "params": {"groupId": group_id, "messageId": sent["message"]["id"], "emoji": "👍", "on": true}})).await;
    assert!(!error && reacted["on"] == true, "{reacted}");
    let (error, added) = tool(st, "retinue_call", json!({"action": "group.members.add", "params": {"groupId": group_id, "agentId": third}})).await;
    assert!(!error && added["group"]["members"].as_array().unwrap().len() == 3, "{added}");
    let (error, led) = tool(st, "retinue_call", json!({"action": "group.setLead", "params": {"groupId": group_id, "agentId": second}})).await;
    assert!(!error && led["group"]["leadAgentId"] == second.as_str(), "{led}");
    let (error, renamed) = tool(st, "retinue_call", json!({"action": "group.rename", "params": {"groupId": group_id, "name": "Council Two"}})).await;
    assert!(!error && renamed["group"]["name"] == "Council Two", "{renamed}");
    let (error, removed) = tool(st, "retinue_call", json!({"action": "group.members.remove", "params": {"groupId": group_id, "agentId": third}})).await;
    assert!(!error && removed["group"]["members"].as_array().unwrap().len() == 2, "{removed}");
    let (error, archived) = tool(st, "retinue_call", json!({"action": "group.archive", "params": {"groupId": group_id}})).await;
    assert!(!error && archived["group"]["archived"] == true, "{archived}");
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The areas phase 4 covers: everything outside employees, settings and
/// conversations.
const PHASE4_AREAS: [&str; 38] = [
    "app", "account", "automation", "backup", "channel", "connector", "delegation", "diagnostics", "doctor", "events", "exec",
    "fanout", "group", "import", "machine", "media", "memory", "message", "model", "orchestrator", "outside", "permission", "permissions",
    "preset", "preview", "project", "proposal", "quota", "reach", "runtime", "search", "skills", "subbot", "task", "terminal",
    "tool", "usage", "worktree",
];

/// Every phase-4 allowed row a test in this file calls through `retinue_call`.
const PHASE4_EXERCISED: &[&str] = &[
    "app.snapshot",
    "account.list",
    "automation.list", "automation.get", "automation.runs", "automation.preview", "automation.create", "automation.update",
    "automation.pause", "automation.resume", "automation.delete", "automation.run_now", "automation.webhook.update", "automation.webhook.disable",
    "backup.export", "backup.preview",
    "channel.list", "channel.update", "channel.disconnect",
    "connector.list", "connector.update", "connector.remove", "connector.tool.rule",
    "delegation.list",
    "diagnostics.preview", "diagnostics.export", "diagnostics.issueDraft",
    "doctor.run", "events.replay", "exec.snapshot.*",
    "fanout.start", "fanout.get", "fanout.list", "fanout.pick", "fanout.delete",
    "group.list", "group.get", "group.messages", "group.send", "group.reaction.set",
    "group.create", "group.members.add", "group.members.remove", "group.setLead", "group.rename", "group.archive",
    "machine.list", "machine.info", "machine.*",
    "media.preview",
    "memory.list", "memory.get", "memory.create", "memory.update", "memory.approve", "memory.delete", "memory.restore",
    "message.reaction.toggle",
    "model.custom.*",
    "orchestrator.lanes.get", "orchestrator.lanes.set",
    "permission.pending", "permission.rules.list", "permissions.policy.get",
    "preset.list", "preview.servers",
    "project.list", "project.members", "project.create", "project.update", "project.delete", "project.suggestions",
    "project.sharedSettings.get", "project.sharedSettings.untrust",
    "project.icon.set", "project.favicon", "project.files.search", "project.content.search", "project.discover", "project.browse",
    "project.createFromFolder", "project.findByIdentity", "project.clone.list", "project.scaffold.status", "project.hire", "project.release",
    "proposal.autoMerge.get", "proposal.autoMerge.set",
    "quota.list", "reach.statement",
    "runtime.list", "runtime.capabilities", "runtime.models", "runtime.profile.list", "runtime.profile.save", "runtime.profile.delete", "runtime.updates.list",
    "search.messages",
    "skills.list", "skills.get", "skills.forAgent", "skills.scan", "skills.import", "skills.delete", "skills.toggle",
    "skills.learned.list", "skills.learned.approve", "skills.learned.edit", "skills.learned.forget",
    "subbot.list",
    "task.create", "task.list", "task.get", "task.update", "task.dispatch", "task.unassign", "task.reorder", "task.cancel", "task.stop",
    "task.review", "task.runs", "task.checkBack",
    "terminal.list", "usage.*", "worktree.abandoned",
];

/// Phase-4 allowed rows no test can exercise here, with what is missing and
/// which double would cover it.
const PHASE4_DOCUMENTED: &[(&str, &str)] = &[
    ("account.*", "The older account sign-in path starts the vendor CLI's own login; no CLI login double exists and a real one would open the owner's browser."),
    ("account.signIn.start", "Starts the vendor CLI's own login child (4 December 2026); a test would need a fake login CLI that prints a sign-in link."),
    ("account.signIn.submit", "Writes a code into a live sign-in child; only a fake login CLI could accept one."),
    ("account.signIn.cancel", "Ends a live sign-in child; only a fake login CLI has one to end."),
    ("account.signIn.status", "Reads a live sign-in child's state; only the fake login CLI could report one."),
    ("channel.telegram.connect", "Needs the owner's Telegram bot token. The credential rule refuses a value through an agent, and the owner adds it at the desktop."),
    ("channel.whatsappWeb.start", "Starts a WhatsApp Web client and needs the owner's QR scan and the network."),
    ("channel.whatsappCloud.connect", "Needs Meta's access token, app secret and phone-number id, which are credential values an agent never carries."),
    ("channel.pairing.answer", "Needs a pending pairing candidate from a real chat message."),
    ("channel.test", "Sends a real message through the owner's own bot to their phone."),
    ("connector.add", "Phones the connector's address to list its tools; a local MCP server double would cover it (the connector tests have one)."),
    ("connector.test", "Phones the connector's address with its token; needs the same local MCP server double."),
    ("connector.tools", "Lists tools from the connector's server; needs the local MCP server double."),
    ("connector.oauth.start", "Opens the owner's browser on the service's sign-in page and grants a token."),
    ("connector.oauth.status", "Reads a live OAuth connector's sign-in; needs the service or an OAuth double."),
    ("connector.oauth.cancel", "Stops a live OAuth sign-in; needs the same double."),
    ("delegation.cancel", "Needs a live delegation from a CEO fan-out; a row seeded with delegation_create is the double."),
    ("delegation.cancelGroup", "Needs a live delegation group; the same seeded row is the double."),
    ("diagnostics.issuePost", "Posts a problem report to GitHub with the owner's own GitHub sign-in."),
    ("import.*", "Reads the owner's Claude Code, Codex and OpenCode history on this machine and writes conversations from it; a temp agent home is the double it needs."),
    ("machine.sessions", "Reads another linked machine's conversations; needs a second daemon."),
    ("machine.conversation", "Reads one conversation on another linked machine; needs a second daemon."),
    ("machine.read", "Reads one conversation's compact view on another linked machine; needs a second daemon."),
    ("machine.permissions", "Reads a linked machine's approval cards; needs a second daemon."),
    ("machine.start", "Starts work on a linked machine; needs a second daemon."),
    ("machine.prompt", "Sends a message to a linked machine; needs a second daemon."),
    ("machine.steer", "Steers a turn on a linked machine; needs a second daemon."),
    ("machine.cancel", "Stops a turn on a linked machine; needs a second daemon."),
    ("machine.permission.reply", "Answers a card on a linked machine; needs a second daemon."),
    ("machine.projects", "Lists a linked machine's projects; needs a second daemon."),
    ("machine.project.browse", "Browses a linked machine's shared folder; needs a second daemon."),
    ("machine.project.create", "Adds a project on a linked machine; needs a second daemon."),
    ("machine.project.clone", "Clones on a linked machine; needs a second daemon and the network."),
    ("machine.clone.status", "Follows a clone on a linked machine; needs a second daemon."),
    ("media.reveal", "Opens this computer's file manager at a generated image; no headless assertion is possible."),
    ("message.image", "Serves an image the owner sent; the fixture writes no image message."),
    ("outside.status", "Reads the owner's own Claude Code settings on this computer; a test would need a temp agent home (the outside tests have one)."),
    ("outside.preview", "Shows the owner's Claude Code settings file; same temp-home double."),
    ("outside.enable", "Changes the owner's own Claude Code settings; same temp-home double."),
    ("outside.disable", "Changes the owner's own Claude Code settings; same temp-home double."),
    ("outside.sessions", "Lists sessions started outside Retinue in the owner's terminals; same temp-home double."),
    ("permission.reply", "Needs a live provider approval card; the daemon's own approval tests cover the reply itself."),
    ("permission.rules.update", "Needs a remembered approval row; only an approval card with 'always allow' creates one."),
    ("permission.rules.delete", "Needs a remembered approval row; only an approval card with 'always allow' creates one."),
    ("project.clone", "Clones over the network; a local bare repository is the double it needs."),
    ("project.clone.cancel", "Needs a clone already running."),
    ("project.clone.status", "Needs a clone job; the local bare repository covers it too."),
    ("project.scaffold", "Creates folders, runs git and can publish a repository; needs a temp folder and network."),
    ("project.scaffold.login", "Asks the owner's GitHub CLI who is signed in; it reads the owner's own account."),
    ("quota.refresh", "Starts a provider poll: network and the coding agents' own sign-ins."),
    ("runtime.install.plan", "Fetches the publisher's install manifest from the network."),
    ("runtime.install", "Downloads and runs a coding-agent build; needs an install double (a local archive and a fake publisher)."),
    ("runtime.install.status", "Needs an install in progress."),
    ("runtime.install.cancel", "Needs an install in progress."),
    ("runtime.install.remove", "Deletes Retinue's own copy of a coding agent; a temp managed root is the double."),
    ("runtime.updates.check", "Asks the publishers for newer releases; network."),
    ("runtime.updates.installAll", "Downloads and runs every waiting update; network and an install double."),
    ("runtime.refresh", "Rescans this computer for coding agents; it spawns real CLI discovery. A fake PATH is the double."),
    ("runtime.auth.clear", "Clears a sign-in failure and rescans; same fake PATH."),
    ("task.image", "Serves an image attached to a task; the fixture creates no image attachment. A task created with an image is the double."),
    ("terminal.open", "Starts a real shell (PTY) as the owner; terminal.rs tests drive a PTY, this suite does not."),
    ("terminal.write", "Types into a real shell; same."),
    ("terminal.resize", "Resizes a real shell; same."),
    ("terminal.close", "Ends a real shell; same."),
    ("tool.detail", "Needs a stored tool row; the fixture's adapter writes none. A turn with a tool step is the double."),
    ("worktree.removeAbandoned", "Needs an abandoned worktree and its deletion card; the card path is covered by the project, employee and skill deletions."),
];

#[test]
fn phase4_every_allowed_row_outside_employees_settings_and_conversations_is_covered() {
    let target: std::collections::HashSet<&str> = crate::agent_actions::rows().iter()
        .filter(|row| row.allowed() && PHASE4_AREAS.contains(&crate::agent_actions::area_of(&row.method)))
        .map(|row| row.method.as_str())
        .collect();
    let exercised: std::collections::HashSet<&str> = PHASE4_EXERCISED.iter().copied().collect();
    let documented: std::collections::HashSet<&str> = PHASE4_DOCUMENTED.iter().map(|(method, _)| *method).collect();
    assert!(target.len() > 180, "only {} allowed phase-4 rows", target.len());
    assert!(exercised.is_disjoint(&documented), "a row is both exercised and documented");
    let missing: Vec<&&str> = target.iter().filter(|method| !exercised.contains(**method) && !documented.contains(**method)).collect();
    assert!(missing.is_empty(), "allowed phase-4 rows with no test and no reason: {missing:?}");
    for method in exercised.iter().chain(documented.iter()) {
        assert!(target.contains(method), "{method} is not an allowed phase-4 row");
    }
    for (method, why) in PHASE4_DOCUMENTED {
        assert!(!why.trim().is_empty(), "{method} has no reason");
        assert!(crate::agent_actions::row(method).is_none_or(|row| row.allowed()), "{method} is excluded, not documented");
    }
    assert!(exercised.len() >= 110, "only {} rows exercised", exercised.len());
    assert!(documented.len() >= 50, "only {} rows documented", documented.len());
}
