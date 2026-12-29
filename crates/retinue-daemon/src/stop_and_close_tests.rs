//! 25 December 2026: every way to stop a turn or close a conversation ends the work it
//! names, says so, and never ends anything else.
use super::*;
use crate::phase2a_tests::{online_rt_test, state};
use retinue_agent_core::{AdapterError, ProbeResult};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tokio::sync::{mpsc::Sender, Notify};

/// An agent whose start, message and stop a test can hold or refuse.
#[derive(Default)]
struct Agent {
    /// A start that never answers.
    never_starts: AtomicBool,
    /// Holds each message until `take` is notified, as Codex does until its server answers.
    slow_to_take: AtomicBool,
    take: Notify,
    /// Whether the message was taken; a stop before that is refused.
    needs_a_message: AtomicBool,
    taken: AtomicBool,
    /// Every stop is refused.
    refuses_to_stop: AtomicBool,
    /// Holds each stop until `stopped` is notified.
    slow_to_stop: AtomicBool,
    stopped: Notify,
    /// A stop is taken and nothing more is heard.
    silent_stop: AtomicBool,
    /// Holds the question the idle sweep asks.
    slow_background: AtomicBool,
    background: Notify,
    messages: StdMutex<Vec<String>>,
    stops: AtomicUsize,
    events: StdMutex<HashMap<String, Sender<AgentEvent>>>,
}
impl Agent {
    fn set(&self, what: &AtomicBool) { what.store(true, Ordering::SeqCst); }
    fn messages(&self) -> Vec<String> { self.messages.lock().unwrap().clone() }
    fn stops(&self) -> usize { self.stops.load(Ordering::SeqCst) }
}
#[async_trait::async_trait]
impl AgentAdapter for Agent {
    async fn probe(&self, _: &RuntimeSpec) -> Result<ProbeResult, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, events: Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> {
        if self.never_starts.load(Ordering::SeqCst) { std::future::pending::<()>().await; }
        self.events.lock().unwrap().insert(request.session_id.clone(), events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: Uuid::new_v4().to_string(), capabilities: Default::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
    async fn prompt(&self, handle: &SessionHandle, request: PromptRequest) -> Result<(), AdapterError> {
        self.messages.lock().unwrap().push(request.text);
        if self.slow_to_take.load(Ordering::SeqCst) { self.take.notified().await; }
        self.taken.store(true, Ordering::SeqCst);
        let events = self.events.lock().unwrap().get(&handle.session_id).cloned();
        if let Some(events) = events { let _ = events.send(AgentEvent::PromptAccepted).await; }
        Ok(())
    }
    async fn cancel(&self, handle: &SessionHandle) -> Result<(), AdapterError> {
        self.stops.fetch_add(1, Ordering::SeqCst);
        if self.slow_to_stop.load(Ordering::SeqCst) { self.stopped.notified().await; }
        if self.refuses_to_stop.load(Ordering::SeqCst) || (self.needs_a_message.load(Ordering::SeqCst) && !self.taken.load(Ordering::SeqCst)) {
            return Err(AdapterError::Unsupported("there is no active turn".into()));
        }
        if self.silent_stop.load(Ordering::SeqCst) { return Ok(()); }
        let events = self.events.lock().unwrap().get(&handle.session_id).cloned();
        if let Some(events) = events { let _ = events.send(AgentEvent::TurnCancelled).await; }
        Ok(())
    }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), AdapterError> { Ok(()) }
    async fn close_session(&self, handle: &SessionHandle) -> Result<(), AdapterError> {
        self.events.lock().unwrap().remove(&handle.session_id);
        Ok(())
    }
    async fn holds_background_work(&self, _: &str) -> bool {
        if self.slow_background.load(Ordering::SeqCst) { self.background.notified().await; }
        false
    }
}

async fn setup() -> (AppState, Arc<Agent>) {
    let (mut st, _) = state();
    let agent = Arc::new(Agent::default());
    online_rt_test(&mut st).await;
    st.adapters = Arc::new(Adapters { acp: Arc::new(AcpAdapter::default()), codex: agent.clone(), claude: Arc::new(ClaudeAdapter::default()) });
    (st, agent)
}
fn conversation(st: &AppState, sid: &str) {
    st.db.create_session(sid, "rt-test", "codex", ".", sid).unwrap();
    st.db.update_session_state(sid, "idle").unwrap();
}
fn state_of(st: &AppState, sid: &str) -> String { st.db.session_state(sid).unwrap().unwrap_or_default() }
async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..300 { if done() { return; } tokio::time::sleep(std::time::Duration::from_millis(10)).await; }
    panic!("never happened: {what}");
}
async fn within<T>(what: &str, work: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(5), work).await.unwrap_or_else(|_| panic!("did not finish: {what}"))
}
/// Sends a message and waits until the agent has it in hand.
async fn send(st: &AppState, agent: &Agent, sid: &str, text: &str) -> String {
    let before = agent.messages().len();
    let sent = dispatch(st, "session.prompt", json!({"sessionId": sid, "text": text})).await.unwrap();
    eventually("the message reaches the agent", || agent.messages().len() > before).await;
    sent["turnId"].as_str().unwrap().to_owned()
}
/// The same, and the daemon has heard that the agent took it.
async fn send_taken(st: &AppState, agent: &Agent, sid: &str, text: &str) -> String {
    let turn = send(st, agent, sid, text).await;
    for _ in 0..300 { if st.accepted_turns.lock().await.contains(&turn) { return turn; } tokio::time::sleep(std::time::Duration::from_millis(10)).await; }
    panic!("the message was never taken");
}
fn cancelled_events(st: &AppState, sid: &str) -> usize {
    st.db.replay_events(0, 5000).unwrap().iter().filter(|event| event["type"] == "turn.cancelled" && event["payload"]["sessionId"] == sid).count()
}
fn long_ago() -> String { (Utc::now() - chrono::Duration::hours(2)).to_rfc3339_opts(SecondsFormat::Millis, true) }
fn schedule(st: &AppState, name: &str) -> String {
    let bot = st.db.agent_create(&json!({"name": name, "runtimeId": "rt-test"})).unwrap().0;
    st.db.automation_create(&json!({"agentId": bot["id"], "name": name, "prompt": "do the thing", "schedule": {"kind": "cron", "cron": "*/5 * * * *", "timezone": "UTC"}, "enabled": true}))
        .unwrap()["id"].as_str().unwrap().to_owned()
}

/// C1-12: opening the run's conversation waited for its agent, inside the one loop that
/// also ends runs past their limit and starts waiting tasks.
#[tokio::test]
async fn a_schedule_whose_agent_never_starts_holds_up_nothing_else() {
    let (st, agent) = setup().await;
    agent.set(&agent.never_starts);
    let stuck = schedule(&st, "Stuck");
    st.db.automation_set_next(&stuck, Some(&long_ago())).unwrap();
    within("the scheduler's pass", automations::sweep(&st)).await;
    assert_eq!(st.db.automation_runs_list(&stuck, 5, None).unwrap()[0]["status"], "running");
    let late = schedule(&st, "Late");
    st.db.automation_run_insert("late-run", &late, None, "running", None, None, &long_ago()).unwrap();
    within("the next pass", automations::sweep(&st)).await;
    assert_eq!(st.db.automation_run_get("late-run").unwrap()["status"], "timeout");
}

/// C1-03: a run past its limit, with the conversation it works in.
async fn overdue_run(st: &AppState, sid: &str) {
    let id = schedule(st, sid);
    st.db.automation_run_insert(&format!("run-{sid}"), &id, Some(sid), "running", None, None, &long_ago()).unwrap();
    within("the scheduler's pass", automations::sweep(st)).await;
    assert_eq!(st.db.automation_run_get(&format!("run-{sid}")).unwrap()["status"], "timeout");
}

#[tokio::test]
async fn a_run_past_its_limit_never_leaves_its_conversation_stopping_for_good() {
    let (st, agent) = setup().await;
    // Nothing is running in it any more: there is nothing to stop.
    conversation(&st, "quiet");
    overdue_run(&st, "quiet").await;
    assert_eq!(state_of(&st, "quiet"), "idle");
    // The agent refuses the stop: the work goes on, and the conversation says so.
    agent.set(&agent.refuses_to_stop);
    conversation(&st, "refused");
    send_taken(&st, &agent, "refused", "work").await;
    overdue_run(&st, "refused").await;
    assert_eq!(state_of(&st, "refused"), "working");
    agent.refuses_to_stop.store(false, Ordering::SeqCst);
    // The agent takes the stop and is not heard from again.
    agent.set(&agent.silent_stop);
    conversation(&st, "silent");
    send_taken(&st, &agent, "silent", "work").await;
    overdue_run(&st, "silent").await;
    assert_eq!(state_of(&st, "silent"), "cancelling");
    tokio::time::sleep(CANCEL_CONFIRM_LIMIT).await;
    eventually("the stop is settled", || state_of(&st, "silent") == "cancelled").await;
    assert!(!st.active_turns.lock().await.contains_key("silent"));
}

/// C1-05: Codex has no turn to stop until its server answers `turn/start`.
#[tokio::test]
async fn a_stop_before_the_agent_has_the_message_still_stops_the_turn() {
    for checked in [false, true] {
        let (st, agent) = setup().await;
        agent.set(&agent.slow_to_take);
        agent.set(&agent.needs_a_message);
        conversation(&st, "early");
        let turn = send(&st, &agent, "early", "work").await;
        let answer = if checked { cancel_session_turn_if(&st, "early", &turn).await } else { cancel_session_turn(&st, "early").await };
        assert_eq!(answer.expect("the stop is taken")["cancellationRequested"], true, "checked={checked}");
        assert_eq!(state_of(&st, "early"), "cancelling", "checked={checked}: it does not look like it goes on");
        agent.take.notify_one();
        eventually("the turn ends as stopped", || cancelled_events(&st, "early") == 1).await;
        assert_eq!(agent.stops(), 2, "checked={checked}: asked again once the agent had the message");
        assert!(!st.active_turns.lock().await.contains_key("early"));
        assert!(st.starting_cancels.lock().await.is_empty(), "nothing is left for a later turn");
    }
}

#[tokio::test]
async fn a_refused_stop_of_a_turn_the_agent_has_is_still_reported() {
    let (st, agent) = setup().await;
    agent.set(&agent.refuses_to_stop);
    conversation(&st, "s");
    send_taken(&st, &agent, "s", "work").await;
    assert_eq!(cancel_session_turn(&st, "s").await.unwrap_err().1.code, "unsupported");
    assert_eq!(state_of(&st, "s"), "working");
}

/// "Walked past" item 4 of the second check: a turn whose stop was settled while its
/// driver waited on a step (waking a computer) was sent into the next message's turn.
#[tokio::test]
async fn a_turn_settled_while_it_waited_never_joins_the_next_one() {
    let (st, agent) = setup().await;
    conversation(&st, "s");
    let live = send_taken(&st, &agent, "s", "the next message").await;
    st.db.create_turn("stopped-turn", "s").unwrap();
    st.db.update_turn_outcome("stopped-turn", "cancelled", Some("cancelled")).unwrap();
    run_turn(st.clone(), TurnDriver {
        sid: "s".into(), turn: "stopped-turn".into(), text: "the stopped message".into(), attachments: vec![], reply_snapshot: None, references: None,
        command_directive: None, annotation_block: String::new(), exec_options: ExecOptions::default(), provider: "codex".into(), desired_instruction_hash: None, owner_started: true,
    }).await;
    assert_eq!(agent.messages().len(), 1, "only the next message was sent: {:?}", agent.messages());
    assert_eq!(st.active_turns.lock().await.get("s"), Some(&live));
    assert_eq!(cancelled_events(&st, "s"), 0, "it had ended already");
}

/// C1-09: the sweep left archived conversations out, so their processes ran until Retinue quit.
#[tokio::test]
async fn the_idle_sweep_closes_an_archived_conversation_too() {
    let (st, _agent) = setup().await;
    conversation(&st, "s");
    activate_session(&st, "s", Owner::Rpc).await.unwrap();
    dispatch(&st, "session.archive", json!({"sessionId": "s", "archived": true})).await.unwrap();
    assert!(st.sessions.lock().await.contains_key("s"));
    let later = (Utc::now() + chrono::Duration::days(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
    retire_idle_sessions_before(&st, &later).await;
    assert!(!st.sessions.lock().await.contains_key("s"));
    assert_eq!(st.db.session_detail("s").unwrap()["archived"], true);
}

/// An assignment of `boss`, running in `side` as `turn`.
fn assignment(st: &AppState, boss: &str, boss_turn: &str, side: &str, turn: &str) -> String {
    let bot = st.db.agent_create(&json!({"name": format!("Scout {side}"), "runtimeId": "rt-test"})).unwrap().0;
    st.db.set_session_link(side, &json!({"kind": "side", "originSessionId": boss, "peerName": "Boss"})).unwrap();
    let row = st.db.delegation_create(&json!({"originSessionId": boss, "originTurnId": boss_turn, "sideSessionId": side, "fromAgentId": "boss", "targetAgentId": bot["id"],
        "topic": "Check", "briefPreview": "Check it", "workspacePath": ".", "deliveryDepth": 1})).unwrap().0;
    let id = row["id"].as_str().unwrap().to_owned();
    st.db.delegation_mark_running(&id, turn).unwrap();
    id
}
fn assignment_status(st: &AppState, id: &str) -> Value { st.db.delegation_get(id).unwrap()["status"].clone() }

/// C1-10: whatever waited for the turn (an assignment, a task, a group) stayed "running".
#[tokio::test]
async fn closing_a_conversation_at_work_says_that_its_turn_ended() {
    let (st, agent) = setup().await;
    conversation(&st, "boss");
    conversation(&st, "side");
    let turn = send_taken(&st, &agent, "side", "work").await;
    let id = assignment(&st, "boss", "boss-turn", "side", &turn);
    dispatch(&st, "session.close", json!({"sessionId": "side"})).await.unwrap();
    assert_eq!(cancelled_events(&st, "side"), 1);
    eventually("the assignment ends", || assignment_status(&st, &id) == "cancelled").await;
    assert!(!st.accepted_turns.lock().await.contains(&turn));
}

/// The sweep looked, asked the agent about its background work, and closed: a message sent
/// while it asked was cancelled without a word.
#[tokio::test]
async fn the_idle_sweep_never_ends_a_message_sent_while_it_looks() {
    let (st, agent) = setup().await;
    conversation(&st, "s");
    activate_session(&st, "s", Owner::Rpc).await.unwrap();
    agent.set(&agent.slow_background);
    let sweep = tokio::spawn({ let st = st.clone(); async move {
        let later = (Utc::now() + chrono::Duration::days(1)).to_rfc3339_opts(SecondsFormat::Millis, true);
        retire_idle_sessions_before(&st, &later).await;
    } });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let turn = send_taken(&st, &agent, "s", "just in time").await;
    agent.background.notify_one();
    within("the sweep", sweep).await.unwrap();
    assert_eq!(st.active_turns.lock().await.get("s"), Some(&turn));
    assert!(st.sessions.lock().await.contains_key("s"));
    assert_eq!(state_of(&st, "s"), "working");
}

/// C1-08: the refusal was recorded as a delivery, and nothing pointed to the result.
#[tokio::test]
async fn a_result_for_an_archived_conversation_is_delivered_when_it_comes_back() {
    let (st, agent) = setup().await;
    conversation(&st, "boss");
    conversation(&st, "side");
    let turn = send_taken(&st, &agent, "side", "work").await;
    let id = assignment(&st, "boss", "boss-turn", "side", &turn);
    st.db.append_message_with_data("side", &turn, "assistant", "It is 42.", &json!({})).unwrap();
    dispatch(&st, "session.archive", json!({"sessionId": "boss", "archived": true})).await.unwrap();
    let events = agent.events.lock().unwrap().get("side").cloned().unwrap();
    events.send(AgentEvent::TurnCompleted).await.unwrap();
    let held = || st.db.session_detail("side").unwrap()["messages"].as_array().unwrap().iter().filter(|m| m["meta"]["kind"] == "reply_held").count();
    eventually("the result is said to wait", || held() == 1).await;
    assert_eq!(assignment_status(&st, &id), "completed");
    let owed = || st.db.delegation_pending_replies().unwrap().iter().any(|row| row["id"] == id.as_str());
    assert!(owed(), "it is still owed");
    // A restart does not try an archived conversation, so it says nothing twice.
    delegations::startup(&st).await;
    team::drain_queued_deliveries(&st, None).await;
    assert_eq!((held(), agent.messages().len()), (1, 1));
    dispatch(&st, "session.archive", json!({"sessionId": "boss", "archived": false})).await.unwrap();
    eventually("the result arrives", || agent.messages().len() == 2).await;
    assert!(agent.messages()[1].contains("It is 42."), "{:?}", agent.messages());
    eventually("it is settled", || !owed()).await;
}

/// "Stop all" asked one employee after another, and each may take seconds to answer.
#[tokio::test]
async fn stop_all_asks_every_employee_at_once() {
    let (st, agent) = setup().await;
    agent.set(&agent.slow_to_stop);
    conversation(&st, "boss");
    let mut ids = Vec::new();
    for side in ["one", "two", "three"] {
        conversation(&st, side);
        let turn = send_taken(&st, &agent, side, "work").await;
        ids.push(assignment(&st, "boss", "boss-turn", side, &turn));
    }
    let all = tokio::spawn({ let st = st.clone(); async move { dispatch(&st, "delegation.cancelGroup", json!({"originSessionId": "boss", "originTurnId": "boss-turn"})).await } });
    eventually("all three are asked", || agent.stops() == 3).await;
    agent.stopped.notify_waiters();
    let answer = within("stop all", all).await.unwrap().unwrap();
    assert_eq!(answer["delegations"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), ids, "in the order they were made");
    eventually("all three end", || ids.iter().all(|id| assignment_status(&st, id) == "cancelled")).await;
}

/// C1-14: the window stops waiting after a minute and drops the request.
#[tokio::test]
async fn work_asked_for_is_finished_after_the_window_stops_waiting() {
    use tokio::io::AsyncWriteExt;
    let (st, agent) = setup().await;
    agent.set(&agent.slow_to_stop);
    conversation(&st, "boss");
    conversation(&st, "side");
    let boss_turn = send_taken(&st, &agent, "boss", "plan").await;
    let turn = send_taken(&st, &agent, "side", "work").await;
    let id = assignment(&st, "boss", &boss_turn, "side", &turn);
    let app = Router::new().route("/v1/rpc", post(main_rpc)).with_state(st.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    let body = json!({"v": PROTOCOL_VERSION, "id": "1", "method": "session.cancel", "params": {"sessionId": "boss"}}).to_string();
    let mut window = tokio::net::TcpStream::connect(address).await.unwrap();
    window.write_all(format!("POST /v1/rpc HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer test-only\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
    eventually("the stop is asked for", || agent.stops() == 1).await;
    drop(window);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    agent.slow_to_stop.store(false, Ordering::SeqCst);
    agent.stopped.notify_waiters();
    eventually("the work it had handed out is stopped too", || assignment_status(&st, &id) == "cancelled").await;
    server.abort();
}
