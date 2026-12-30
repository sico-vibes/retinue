//! Running a turn: session gates, failure and cancel bookkeeping, and the provider event stream with its timeouts.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

pub(crate) async fn gate_for_session(st: &AppState, id: &str) -> Arc<Mutex<()>> {
    let mut gates = st.session_gates.lock().await;
    gates.entry(id.to_owned()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

pub(crate) async fn remove_session_gate(st: &AppState, id: &str, gate: &Arc<Mutex<()>>) {
    let mut gates = st.session_gates.lock().await;
    if gates.get(id).is_some_and(|current| Arc::ptr_eq(current, gate)) { gates.remove(id); }
}

pub(crate) async fn session_gate_is_current(st: &AppState, id: &str, gate: &Arc<Mutex<()>>) -> bool {
    st.session_gates.lock().await.get(id).is_some_and(|current| Arc::ptr_eq(current, gate))
}

pub(crate) async fn session_is_deleted(st: &AppState, id: &str) -> bool {
    st.deleted_sessions.lock().await.contains(id)
}

/// Records a running turn for its conversation and wakes that conversation's
/// event forwarder (P-03, 10 December 2026). `turns` is the caller's held map
/// guard, so the admission stays inside the gate that checked the concurrency
/// limit. A forwarder with no turn running sleeps on this notification; one
/// that has not registered yet re-reads the map before it sleeps, so the wake
/// cannot be lost either way.
pub(crate) fn admit_turn(st: &AppState, turns: &mut HashMap<String, String>, sid: &str, turn: &str) {
    turns.insert(sid.to_owned(), turn.to_owned());
    st.turn_admitted.notify_waiters();
}

pub(crate) async fn restore_cancel_state(st: &AppState, id: &str, gate: &Arc<Mutex<()>>) {
    let _guard = gate.lock().await;
    if session_is_deleted(st, id).await || st.db.session_state(id).ok().flatten().as_deref() != Some("cancelling") { return; }
    let _ = st.db.update_session_state(id, "working");
    if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
}

/// A delayed cancel result must never change the state of a later turn.
pub(crate) async fn restore_cancel_state_for_turn(st: &AppState, id: &str, gate: &Arc<Mutex<()>>, expected_turn: &str) {
    let _guard = gate.lock().await;
    if session_is_deleted(st, id).await
        || st.active_turns.lock().await.get(id).map(String::as_str) != Some(expected_turn)
        || st.db.session_state(id).ok().flatten().as_deref() != Some("cancelling") { return; }
    let _ = st.db.update_session_state(id, "working");
    if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
}

/// Whether a turn other than `turn_id` is running in this conversation.
pub(crate) async fn another_turn_runs(st: &AppState, sid: &str, turn_id: &str) -> bool {
    st.active_turns.lock().await.get(sid).is_some_and(|running| running != turn_id)
}

/// Whether this turn still holds the conversation: a stop that was never confirmed ends a
/// turn while its driver waits on a step, and the next message may be at work already.
pub(crate) async fn holds_turn(st: &AppState, sid: &str, turn_id: &str) -> bool {
    st.active_turns.lock().await.get(sid).is_some_and(|running| running == turn_id)
}

/// Releases a turn's reservation, and only its own: a turn that ends late must not
/// release the one that came after it (24 December 2026).
pub(crate) async fn release_turn(st: &AppState, sid: &str, turn_id: &str) {
    let mut turns = st.active_turns.lock().await;
    if turns.get(sid).is_some_and(|running| running == turn_id) { turns.remove(sid); }
}

/// The single failure-finalisation path: turn outcome, session state, active
/// turn release, the `session.changed` summary and the `turn.error` event.
/// `team::after_turn` stays with the caller so it runs exactly once per turn.
pub(crate) async fn finish_turn_failed(
    st: &AppState,
    sid: &str,
    turn_id: &str,
    failure_class: &str,
    public_message: &str,
    detail: Option<String>,
    session_state: &str,
) {
    // Another turn is running already: this one ended late, so only its own
    // records are written. The conversation's state, its cards and steps, its
    // process and the running turn belong to the turn that came after it
    // (24 December 2026).
    let superseded = another_turn_runs(st, sid, turn_id).await;
    if !superseded && st.db.turn_data(turn_id).unwrap_or(Value::Null)["watchdogCrashed"] == true {
        let active = st.sessions.lock().await.remove(sid);
        if let Some(active) = active { let _ = active.adapter.close_session(&active.handle).await; }
    }
    // Before `update_turn_outcome` closes the turn's open rows: the steps that
    // were still running are the background work this failure left behind.
    let background = crate::background_work::capture(st, sid, turn_id);
    // The failed turn is over: fold what it streamed into the message rows once
    // (readers already assemble the pieces, so this is the cleanup, not a fix).
    let _ = st.db.fold_message_pieces(sid);
    // 12 December 2026: a start-up step that timed out is named in the turn
    // error, the daemon log and the MCP answer. `step` is a protocol method,
    // never provider text or user content.
    let step = detail.as_deref().and_then(crate::provider_errors::failure_step);
    tracing::warn!(session_id = sid, turn_id, failure_class, step = ?step, "turn failed");
    // Store the step on the turn row itself, not only in the event: a waiter
    // woken by `session.changed` can then see it before `turn.error` is
    // persisted, and it survives event pruning (12 December 2026).
    if let Some(step) = &step { let _ = st.db.merge_turn_data(turn_id, &json!({"failureStep": step})); }
    let _ = st.db.update_turn_outcome(turn_id, "error", Some(failure_class));
    // 14 December 2026: one content-free `turn.failed` telemetry event, queued
    // only while telemetry is on and configured. The turn row keeps the marker,
    // so `turn.errorDetails` answers `reported: true` only when it really was.
    crate::telemetry::record_turn_failure(st, sid, turn_id, failure_class);
    // A provider error or a usage limit ends every step this conversation is
    // showing, not just the rows that carry this turn's id: a late sub-agent
    // row with no turn id used to sit in "Running now" for days (owner,
    // 11 December 2026).
    if !superseded {
        expire_native_cards(st, sid).await;
        close_stale_steps(st, sid).await;
    }
    // Wave 2: remember the model's own trouble across restarts, so unattended
    // work stops paying for the same failure. An owner's turn never reads this.
    model_health::note_failure(st, sid, failure_class, detail.as_deref());
    if !superseded {
        let _ = st.db.update_session_state(sid, session_state);
        release_turn(st, sid, turn_id).await;
    }
    finish_turn_delivery(st, turn_id, true).await;
    // A failed turn can leave a step running too; it is still real work.
    crate::background_work::publish(st, sid, turn_id, background).await;
    crate::background_work::refresh_soon(st, sid);
    // Recovery pauses the conversation or continues it, and the turn that came
    // after this one is already doing the second.
    if !superseded {
        if failure_class == "timeout" {
            let _ = st.db.watchdog_interrupted(sid);
            retry::note_failure(st, sid, turn_id, failure_class, "");
        }
        // An offline failure gets the existing transient retry queue; its
        // problem code still comes from the offline evidence itself.
        crate::network::note_offline_failure(st, sid, turn_id, failure_class, detail.as_deref()).await;
        retry::after_failed_turn(st, sid, Some(turn_id)).await;
    }
    let data = st.db.turn_data(turn_id).unwrap_or(Value::Null);
    let recovering = data["recoveryHandled"] == true;
    let delivery = data["delivery"].clone();
    let state = st.db.session_state(sid).ok().flatten().unwrap_or_else(|| session_state.to_owned());
    let provider = st.db.session_brief(sid).ok().and_then(|row| row["provider"].as_str().map(str::to_owned)).unwrap_or_default();
    let problem = crate::problem::problem_json(failure_class, detail.as_deref(), &provider, data.get("retryDecision").filter(|value| !value.is_null()), delivery.as_str());
    if let Ok(summary) = st.db.session_event_summary(sid) { st.emit("session.changed", summary).await; }
    st.emit("turn.error", json!({"sessionId":sid,"turnId":turn_id,"message":public_message,"failureClass":failure_class,"step":step,"detail":detail,"state":state,"recoveryHandled":recovering,"delivery":delivery,"problem":problem})).await;
}

/// The files of the step a Codex file-change request belongs to: the request itself names
/// only the step.
fn step_files(st: &AppState, sid: &str, raw: &Value, project: &Path) -> Option<String> {
    let step = st.db.tool_detail(sid, raw["params"]["itemId"].as_str()?).ok()?;
    let first = crate::approval_card::near(step["path"].as_str()?, project);
    let more = step["fileCount"].as_u64().unwrap_or(1).saturating_sub(1) as usize;
    Some(if more == 0 { first } else { format!("{first} and {}", crate::approval_card::count(more, "more file")) })
}

/// Takes away the approval and question cards of a turn that ended without them: the
/// request died with the turn, so answering one would do nothing.
pub(crate) async fn expire_native_cards(st: &AppState, sid: &str) {
    for id in st.db.expire_session_native_permissions(sid).unwrap_or_default() {
        st.emit("permission.resolved", json!({"permissionId":id,"sessionId":sid,"choice":"expired","status":"expired","reason":"turn_ended"})).await;
    }
}

/// Closes every step still marked running in one conversation, and tells the
/// window each one's new state. Turn-end finalisers close the rows that carry
/// the turn's id; this also catches rows with no turn id or a turn id that
/// ended earlier, which is the shape Antigravity's late sub-agent updates left
/// behind. Called on every turn end, on usage-limit failures, on retirement and
/// on Stop, and the same sweep runs at open (`Storage::open`).
pub(crate) async fn close_stale_steps(st: &AppState, sid: &str) -> usize {
    let closed = st.db.close_session_open_tool_calls(sid).unwrap_or_default();
    for id in &closed {
        st.emit("tool.changed", json!({"sessionId": sid, "id": id, "state": "cancelled"})).await;
    }
    if !closed.is_empty() {
        if let Ok(summary) = st.db.session_event_summary(sid) {
            st.emit("session.changed", summary).await;
        }
    }
    closed.len()
}

/// Intermediate recovery releases capacity and pauses the prompt queue, but
/// does not tell a delegating bot that the task failed. Only the final outcome
/// is relayed; the side conversation keeps its visible recovery notice.
pub(crate) fn after_provider_failure(st: &AppState, sid: &str, turn: &str, detail: Option<String>) {
    let recovering = st.db.turn_data(turn).unwrap_or(Value::Null)["recoveryHandled"] == true;
    let automation = st.db.session_detail(sid).ok().is_some_and(|row| is_unattended(&row["link"]));
    if recovering && !automation {
        let state = st.clone();
        let sid = sid.to_owned();
        tokio::spawn(async move {
            crate::queue::after_turn(&state,&sid,"turn.error").await;
            crate::queue::drain_slot_waiters(&state).await;
            team::drain_queued_deliveries(&state,Some(&sid)).await;
        });
    } else {
        team::after_turn(st,sid,Some(turn.to_owned()),"turn.error",detail);
    }
}

/// Records the provider-delivery fact for an ending turn. A turn that never
/// saw `PromptAccepted` is recorded as `unknown` for error/completed endings;
/// a cancelled turn just forgets its pending state.
pub(crate) async fn finish_turn_delivery(st: &AppState, turn_id: &str, infer_unknown: bool) {
    let accepted = st.accepted_turns.lock().await.remove(turn_id);
    st.starting_cancels.lock().await.remove(turn_id);
    if infer_unknown && !accepted {
        // A delivery resolved from the provider's own record is never turned
        // back into a guess: `absent` means the message was not there and was
        // (or is about to be) sent again, `acknowledged` means it was.
        let resolved = st.db.turn_data(turn_id).unwrap_or(Value::Null)["delivery"]
            .as_str()
            .is_some_and(|delivery| matches!(delivery, "absent" | "acknowledged"));
        if !resolved { let _ = st.db.merge_turn_data(turn_id, &json!({"delivery":"unknown"})); }
    }
}

/// How long a conversation's first turn may take to produce its first output.
pub(crate) const TURN_START_LIMIT: std::time::Duration = std::time::Duration::from_secs(45);
/// The same window for a turn that resumes an existing provider session: a long
/// conversation takes longer to answer its first prompt after a resume
/// (11 November 2026: a message into a long OpenCode conversation was stopped
/// with no tool calls started, because the resume produced nothing for 45 s).
pub(crate) const RESUMED_TURN_START_LIMIT: std::time::Duration = std::time::Duration::from_secs(180);
/// The window once output has started. It is the same for every turn.
pub(crate) const TURN_SILENCE_LIMIT: std::time::Duration = std::time::Duration::from_secs(300);

/// The silence window that remains, measured in awake time. `tokio`'s timer
/// counts sleep on Windows (`Instant` is `QueryPerformanceCounter`), so a wait
/// can end having spent most of the window asleep; [`sleep_watch::awake_now`]
/// leaves that out, and the leftover awake time is what must still elapse
/// before a turn is called silent.
pub(crate) fn silence_remaining(
    limit: std::time::Duration,
    last_progress: std::time::Duration,
    awake_now: std::time::Duration,
) -> std::time::Duration {
    limit.saturating_sub(awake_now.saturating_sub(last_progress))
}

/// The start window for one forwarder. `first_turn` and `resumed_turn` are
/// parameters so a test can stand in short durations for the real limits.
pub(crate) fn start_limit(resumes_provider_session: bool, first_turn: std::time::Duration, resumed_turn: std::time::Duration) -> std::time::Duration {
    if resumes_provider_session { resumed_turn } else { first_turn }
}

/// Whether the forwarder serves a turn that continues an existing provider
/// session: the conversation has a provider session id and at least one prompt
/// has already been delivered to that context. A fresh context (a new
/// conversation, or a resume that fell back to a new session) reads as a first
/// turn, because starting a provider session is not the slow part.
pub(crate) fn resumes_provider_session(st: &AppState, sid: &str) -> bool {
    st.db.session_had_provider_turns(sid).unwrap_or(false)
        && st.db.session_brief(sid).ok().is_some_and(|row| row["providerSessionId"].as_str().is_some_and(|id| !id.is_empty()))
}

/// Serves one opened provider handle until its channel ends or another handle takes
/// its place. `handle` is the number [`Handles::insert`] gave it.
pub(crate) async fn serve_handle(
    st: AppState,
    sid: String,
    handle: u64,
    provider: String,
    runtime_id: String,
    rx: tokio::sync::mpsc::Receiver<AgentEvent>,
) {
    let start = start_limit(resumes_provider_session(&st, &sid), TURN_START_LIMIT, RESUMED_TURN_START_LIMIT);
    listen(st, sid, Some(handle), provider, runtime_id, rx, start, TURN_SILENCE_LIMIT, sleep_watch::awake_now).await;
}

/// [`serve_handle`] for a test that opened its handle by hand: it serves the one
/// open now, or none.
#[cfg(test)]
pub(crate) async fn forward_events(
    st: AppState,
    sid: String,
    provider: String,
    runtime_id: String,
    rx: tokio::sync::mpsc::Receiver<AgentEvent>,
) {
    let start = start_limit(resumes_provider_session(&st, &sid), TURN_START_LIMIT, RESUMED_TURN_START_LIMIT);
    forward_events_with_timeouts(st, sid, provider, runtime_id, rx, start, TURN_SILENCE_LIMIT).await;
}

/// Writes the buffered assistant text as one small append-only piece and one
/// `message.delta` (21 November 2026; append-only pieces since 30 December 2026).
/// The payload is the same shape a per-token delta had, so the window's append
/// applies it unchanged and a replay rebuilds the same transcript. One
/// `push_event` is one commit, which is the point: a flush is one commit pair
/// instead of one per token, and it no longer rewrites the whole message row.
pub(crate) async fn flush_delta_buffer(st: &AppState, sid: &str, buffer: &mut Option<coalesce::DeltaBuffer>) {
    let Some(pending) = buffer.as_mut() else { return };
    let text = pending.take();
    let turn = pending.turn().to_owned();
    let new_block = pending.new_block();
    let role = pending.role();
    *buffer = None;
    if text.is_empty() { return; }
    let turn_id = if turn.is_empty() { Value::Null } else { Value::String(turn.clone()) };
    let payload = match role {
        coalesce::DeltaRole::Assistant => {
            let m = st.db.append_message_piece_block(sid, &turn, &text, new_block).unwrap_or(Value::Null);
            json!({"sessionId":sid,"turnId":turn_id,"id":m["id"],"messageId":m["id"],"sequence":m["sequence"],"createdAt":m["createdAt"],"role":"assistant","delta":text})
        }
        // The same payload a per-chunk reasoning delta had (10 December 2026).
        coalesce::DeltaRole::Thinking => {
            let m = st.db.append_typed_message_piece(sid, &turn, "thinking", &text).unwrap_or(Value::Null);
            json!({"sessionId":sid,"turnId":turn_id,"id":m["id"],"messageId":m["id"],"sequence":m["sequence"],"role":"thinking","delta":text})
        }
    };
    st.emit("message.delta", payload).await;
}

pub(crate) fn completed_tool_state(raw: &Value) -> &'static str {
    let error_reported = !raw["error"].is_null() && raw["error"] != false && raw["error"].as_str() != Some("");
    if matches!(raw["status"].as_str(), Some("failed" | "declined")) || raw["success"] == false || error_reported {
        "failed"
    } else {
        "completed"
    }
}

// One parameter per measurement field keeps the previous/next pairing explicit.
#[allow(clippy::too_many_arguments)]
pub(crate) fn merge_context_measurement(
    previous_used: Option<u64>,
    previous_size: Option<u64>,
    previous_model: Option<String>,
    previous_estimated: bool,
    used: Option<u64>,
    size: Option<u64>,
    model: Option<String>,
    estimated: bool,
) -> (Option<u64>, Option<u64>, Option<String>, bool) {
    let changed_model = model.as_ref().is_some_and(|current| previous_model.as_ref().is_some_and(|previous| previous != current));
    let context_used = if changed_model { used } else { used.or(previous_used) };
    let context_size = if changed_model { size } else { size.or(previous_size) };
    let context_estimated = if changed_model || used.is_some() { estimated }
        else if previous_used.is_some() { previous_estimated }
        else if size.is_some() { estimated }
        else { previous_estimated };
    (context_used, context_size, model.or(previous_model), context_estimated)
}

/// How many of the most recent conversations a lazy snapshot still sends in
/// full. Zero since 2026-11-01: a detailed conversation still costs tens of
/// milliseconds on the owner's data (the tool payloads dominate what is left),
/// so keeping fifteen of them made startup seconds long. Every at-rest
/// conversation now arrives as a summary carrying its last three messages, and
/// the window loads the one on screen with `session.get`, which is under a
/// millisecond once the transcript's own lookups are indexed. A conversation
/// that is not at rest (a turn is running) is still sent in full, because the
/// window has nothing else to show.
pub(crate) const LAZY_SNAPSHOT_KEEP: usize = 0;

/// How much longer a turn may stay quiet while one of its tools is still running.
pub(crate) const RUNNING_TOOL_FACTOR: u32 = 6;

/// Wave 13: the reason a silent turn was stopped, naming the coding agent and the
/// window that ran out, so the owner knows it was a timeout and not an error.
pub(crate) fn silence_message(provider: &str, started: bool, limit: std::time::Duration) -> String {
    let name = provider_display_name(provider);
    let secs = limit.as_secs();
    let span = if secs >= 120 { format!("{} minutes", secs / 60) } else if secs == 60 { "a minute".to_owned() } else { format!("{secs} seconds") };
    if started { format!("{name} sent nothing for {span}, so Retinue stopped this turn. Send a message to try again.") }
    else { format!("{name} did not start answering within {span}, so Retinue stopped this turn. Send a message to try again.") }
}

#[cfg(test)]
pub(crate) async fn forward_events_with_timeouts(
    st: AppState,
    sid: String,
    provider: String,
    runtime_id: String,
    rx: tokio::sync::mpsc::Receiver<AgentEvent>,
    startup_no_progress_timeout: std::time::Duration,
    semantic_inactivity_timeout: std::time::Duration,
) {
    forward_events_with_clock(
        st, sid, provider, runtime_id, rx, startup_no_progress_timeout, semantic_inactivity_timeout,
        sleep_watch::awake_now,
    ).await;
}

/// The same with the awake clock supplied too, so a test can stand in for a sleep.
// One argument more than the wrapper, only for the test clock.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn forward_events_with_clock<F>(
    st: AppState,
    sid: String,
    provider: String,
    runtime_id: String,
    rx: tokio::sync::mpsc::Receiver<AgentEvent>,
    startup_no_progress_timeout: std::time::Duration,
    semantic_inactivity_timeout: std::time::Duration,
    clock: F,
) where
    F: Fn() -> std::time::Duration + Send,
{
    let handle = st.sessions.lock().await.number(&sid);
    listen(st, sid, handle, provider, runtime_id, rx, startup_no_progress_timeout, semantic_inactivity_timeout, clock).await;
}

/// The listener itself. [`sleep_watch::awake_now`] leaves sleep out, and the two
/// timeout branches below only end a turn when that clock says the window really
/// ran. `own` is the number of the handle it serves; only a test has none.
#[allow(clippy::too_many_arguments)]
async fn listen<F>(
    st: AppState,
    sid: String,
    mut own: Option<u64>,
    provider: String,
    runtime_id: String,
    mut rx: tokio::sync::mpsc::Receiver<AgentEvent>,
    startup_no_progress_timeout: std::time::Duration,
    semantic_inactivity_timeout: std::time::Duration,
    clock: F,
) where
    F: Fn() -> std::time::Duration + Send,
{
    let gate = gate_for_session(&st, &sid).await;
    let mut watched_turn: Option<String> = None;
    let mut last_semantic_progress = clock();
    let mut saw_semantic_progress = false;
    let mut was_waiting = false;
    // Wave 13: tools that started and have not finished. A long command (a build,
    // an install, a test run) is quiet while it works, so the window widens to
    // RUNNING_TOOL_FACTOR times the inactivity window until it completes.
    let mut open_tools: HashSet<String> = HashSet::new();
    // What each Codex step says it will change: its approval request names only the step.
    let mut step_changes: HashMap<String, Vec<crate::auto_approve::Change>> = HashMap::new();
    // The same steps' own words, for the change a paired phone shows.
    let mut step_raw: HashMap<String, Value> = HashMap::new();
    let mut notices: HashSet<String> = HashSet::new();
    // The agent began a turn of its own when a prompt had been reserved but not yet
    // delivered. Until the prompt is accepted, an end belongs to that other turn.
    let mut other_turn_first = false;
    // Phase 8: text a provider's own sub-agent produced for a parent row that
    // the adapter has not reported yet, kept until that row appears.
    let mut pending_subagent_text: HashMap<String, String> = HashMap::new();
    // 21 November 2026: this turn's assistant text between flushes. One buffer
    // per session loop; a delta from another turn, any other event, a terminal
    // event or the end of the loop flushes it first.
    let mut delta_buffer: Option<coalesce::DeltaBuffer> = None;
    // A tool call ends the text block before it: the next text starts a new
    // assistant row, so the two blocks never share a paragraph.
    let mut new_block = false;
    // T1 (10 December 2026): only the channel ending, and only for a turn this
    // forwarder was already watching before the iteration that saw the end, may
    // be finalised below. A turn first seen in the closing iteration was
    // admitted to a connection whose stream had already gone (a replaced
    // forwarder, a session reopened on a fresh process); its prompt delivery
    // owns that failure, and an older forwarder must not fail it.
    let mut channel_ended = false;
    let mut watched_into_iteration = false;
    loop {
        let watching_before = watched_turn.is_some();
        // A window that closed while nothing else arrived is written and sent
        // here, before the loop decides what to wait for next.
        if delta_buffer.as_ref().is_some_and(|buffer| buffer.is_due(Instant::now())) {
            flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
        }
        // While the user is being asked, the provider is legitimately idle:
        // neither window applies, and leaving that state restarts the window.
        let session_waiting = st.db.session_state(&sid).ok().flatten().as_deref() == Some("waiting_permission");
        if session_waiting || was_waiting { last_semantic_progress = clock(); }
        was_waiting = session_waiting;
        let active_turn = st.active_turns.lock().await.get(&sid).cloned();
        let received = if let Some(turn_id) = active_turn.as_ref() {
            if watched_turn.as_deref() != Some(turn_id.as_str()) {
                watched_turn = Some(turn_id.clone());
                last_semantic_progress = clock();
                saw_semantic_progress = false;
                open_tools.clear();
                new_block = false;
            }
            let limit = if !open_tools.is_empty() {
                semantic_inactivity_timeout.saturating_mul(RUNNING_TOOL_FACTOR)
            } else if saw_semantic_progress {
                semantic_inactivity_timeout
            } else {
                startup_no_progress_timeout
            };
            let remaining = silence_remaining(limit, last_semantic_progress, clock());
            // While text waits to be flushed, wake at its window, whichever is
            // sooner, so a stream that pauses still reaches the window.
            let flush_in = match &delta_buffer {
                Some(buffer) => buffer.time_to_due(Instant::now()),
                None => remaining,
            };
            let flush_wait = flush_in < remaining;
            match tokio::time::timeout(remaining.min(flush_in), rx.recv()).await {
                Ok(event) => event,
                Err(_) => {
                    // The buffer's own window closed, not the silence limit: the
                    // provider is streaming, only the text was waiting.
                    if flush_wait {
                        flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
                        continue;
                    }
                    // The turn may be about to fail or close: its terminal event
                    // must not overtake text the provider already sent.
                    flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
                    let session_waiting = st.db.session_state(&sid).ok().flatten().as_deref() == Some("waiting_permission");
                    if session_waiting || was_waiting {
                        last_semantic_progress = clock();
                        was_waiting = session_waiting;
                        continue;
                    }
                    // The wait can also end because the machine slept: tokio's
                    // timer counts sleep on Windows while the awake clock does
                    // not. Re-arm with the awake time still owed instead of
                    // calling a suspended turn silent (OpenBot #30432).
                    if !silence_remaining(limit, last_semantic_progress, clock()).is_zero() {
                        continue;
                    }
                    let active = {
                        let _guard = gate.lock().await;
                        if !session_gate_is_current(&st, &sid, &gate).await
                            || session_is_deleted(&st, &sid).await
                            || !st.db.session_exists(&sid).unwrap_or(false)
                        { break; }
                        // 24 December 2026: this window ran out on a channel that
                        // says nothing any more. If another handle was opened since,
                        // the turn and the process are that one's, and a turn it
                        // finished long ago was failed here at 45 seconds.
                        if st.sessions.lock().await.number(&sid) != own { break; }
                        // The turn ended without this channel saying so (a stop, or
                        // another path). It is over; the handle is still served.
                        if st.active_turns.lock().await.get(&sid) != Some(turn_id) { continue; }
                        st.sessions.lock().await.remove(&sid)
                    };
                    let mut resumed = None;
                    let mut provider_diagnostic = None;
                    // No output and no `PromptAccepted`: the provider may never
                    // have taken the prompt, and the process may be wedged.
                    let start_timeout = !saw_semantic_progress && !st.accepted_turns.lock().await.contains(turn_id);
                    if let Some(active) = active {
                        // A new prompt or retry must not reuse this process.
                        if start_timeout { active.adapter.mark_stale(&sid).await; }
                        provider_diagnostic = active.adapter.diagnostic(&active.handle.session_id).await;
                        let _ = active.adapter.close_session(&active.handle).await;
                        if let Ok(row) = st.db.session_detail(&sid) {
                            let mut options = exec_options_for_session(&st, &row).unwrap_or_default();
                            if secrets::add_to_options(&st, row["agentId"].as_str(), &mut options).is_ok() {
                                let launch_approval_mode = options.approval_mode;
                                let (fresh_tx, fresh_rx) = tokio::sync::mpsc::channel(256);
                                if let Ok(handle) = active.adapter.resume_session(
                                    &active.runtime,
                                    ResumeSessionRequest {
                                        session_id: sid.clone(),
                                        provider_session_id: active.handle.provider_session_id.clone(),
                                        project_path: PathBuf::from(row["projectPath"].as_str().unwrap_or("")),
                                        exec_options: options,
                                    },
                                    fresh_tx,
                                ).await {
                                    resumed = Some((ActiveSession {
                                        handle,
                                        runtime: active.runtime.clone(),
                                        adapter: active.adapter.clone(),
                                        launch_approval_mode,
                                    }, fresh_rx));
                                }
                            }
                        }
                    }
                    let guard = gate.lock().await;
                    if !session_gate_is_current(&st, &sid, &gate).await
                        || session_is_deleted(&st, &sid).await
                        || !st.db.session_exists(&sid).unwrap_or(false)
                    {
                        drop(guard);
                        if let Some((active, _)) = resumed { let _ = active.adapter.close_session(&active.handle).await; }
                        break;
                    }
                    // Another handle was opened while this one was being replaced:
                    // the conversation is that one's now.
                    if st.sessions.lock().await.contains_key(&sid) {
                        drop(guard);
                        if let Some((active, _)) = resumed { let _ = active.adapter.close_session(&active.handle).await; }
                        break;
                    }
                    let resumed_session = resumed.is_some();
                    if let Some((active, fresh_rx)) = resumed {
                        own = Some(st.sessions.lock().await.insert(sid.clone(), active));
                        rx = fresh_rx;
                    }
                    // The turn was stopped in the meantime, so nothing is left to fail.
                    if st.active_turns.lock().await.get(&sid) != Some(turn_id) { continue; }
                    // The fresh process has resumed the provider session, so its
                    // own record can say whether this turn's message arrived.
                    let resend = if start_timeout { crate::delivery::resolve_start_timeout(&st, &sid, turn_id).await } else { None };
                    let detail = safe_timeout_diagnostic(&provider, provider_diagnostic);
                    let public_message = silence_message(&provider, saw_semantic_progress, limit);
                    let after_detail = detail.clone().or(Some(public_message.clone()));
                    // The adapter went quiet: the turn fails here, and the failure
                    // is recorded so the owner's diagnostics bundle carries it.
                    crate::diagnostics::record_failure("stalled_turn", if saw_semantic_progress { "silent" } else { "no_start" });
                    finish_turn_failed(&st, &sid, turn_id, "timeout", &public_message, detail, if resumed_session { "idle" } else { "error" }).await;
                    after_provider_failure(&st, &sid, turn_id, after_detail);
                    // The turn is finalized above; a resend the provider proved
                    // absent waits for the delivery loop, so the prompt path is
                    // never part of this forwarder's own future.
                    drop(guard);
                    if resend.is_some() { st.delivery.queue(&sid, turn_id); }
                    watched_turn = None;
                    continue;
                }
            }
        } else {
            watched_turn = None;
            // No turn is running, so nothing else will carry the text: write it
            // before waiting for the next event.
            flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
            // P-03 (10 December 2026): sleep until there is work, instead of
            // waking every 100 ms to re-read `active_turns` and the session's
            // SQLite state. Work is either an event from the provider's channel
            // or a turn admitted to this conversation. The notification is
            // armed before the map is read again, so a turn admitted between
            // the read above and this wait still wakes the loop.
            let admitted = st.turn_admitted.notified();
            tokio::pin!(admitted);
            admitted.as_mut().enable();
            if st.active_turns.lock().await.contains_key(&sid) { continue; }
            // Biased, notify first: an admission that lands in the same tick as
            // the channel's end must be re-read through the loop's own map read
            // rather than consumed as an event-end, so the timeout machinery
            // sees the new turn.
            tokio::select! {
                biased;
                _ = &mut admitted => continue,
                event = rx.recv() => event,
            }
        };
        let Some(ev) = received else {
            channel_ended = true;
            watched_into_iteration = watching_before;
            break;
        };
        let mut event_guard = Some(gate.lock().await);
        if !session_gate_is_current(&st, &sid, &gate).await
            || session_is_deleted(&st, &sid).await
            || !st.db.session_exists(&sid).unwrap_or(false)
            // A handle that was replaced has nothing more to say here: a late end
            // on its channel is not the end of the turn the new handle runs.
            || !st.sessions.lock().await.is_open(&sid, own)
        { break; }
        // Replay order holds because nothing overtakes buffered text: any other
        // event for this session flushes it before it is handled, and a delta
        // that belongs to a different turn closes the previous turn's buffer.
        match &ev {
            AgentEvent::AssistantDelta { .. } | AgentEvent::ThinkingDelta { .. } => {
                let role = if matches!(&ev, AgentEvent::ThinkingDelta { .. }) { coalesce::DeltaRole::Thinking } else { coalesce::DeltaRole::Assistant };
                let delta_turn = st.active_turns.lock().await.get(&sid).cloned();
                if delta_buffer.as_ref().is_some_and(|buffer| !buffer.accepts(delta_turn.as_deref().unwrap_or(""), role)) {
                    flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
                }
            }
            AgentEvent::Working => {}
            _ => flush_delta_buffer(&st, &sid, &mut delta_buffer).await,
        }
        match &ev {
            AgentEvent::ToolStarted { tool_call_id, raw, .. } => {
                open_tools.insert(tool_call_id.clone());
                if let Some(changes) = crate::auto_approve::changes(raw) { step_changes.insert(tool_call_id.clone(), changes); step_raw.insert(tool_call_id.clone(), json!({"changes": raw["changes"]})); }
                new_block = true;
            }
            AgentEvent::ToolUpdated { tool_call_id, raw } => if let Some(changes) = crate::auto_approve::changes(raw) { step_changes.insert(tool_call_id.clone(), changes); step_raw.insert(tool_call_id.clone(), json!({"changes": raw["changes"]})); },
            AgentEvent::ToolCompleted { tool_call_id, .. } => { open_tools.remove(tool_call_id); step_changes.remove(tool_call_id); step_raw.remove(tool_call_id); new_block = true; }
            AgentEvent::TurnCompleted | AgentEvent::TurnCancelled => { step_changes.clear(); step_raw.clear(); }
            _ => {}
        }
        if matches!(
            &ev,
            AgentEvent::AssistantDelta { .. }
                | AgentEvent::Working
                | AgentEvent::AssistantMessage { .. }
                | AgentEvent::ThinkingDelta { .. }
                | AgentEvent::ToolStarted { .. }
                | AgentEvent::ToolUpdated { .. }
                | AgentEvent::ToolCompleted { .. }
                | AgentEvent::SubagentText { .. }
                | AgentEvent::PlanUpdated { .. }
                | AgentEvent::FileChanged { .. }
                | AgentEvent::PermissionRequested { .. }
        ) {
            saw_semantic_progress = true;
            last_semantic_progress = clock();
        }
        let turn = st.active_turns.lock().await.get(&sid).cloned();
        let (ty, payload) = match ev {
            // A real failure of the prompt itself comes back from its delivery.
            AgentEvent::TurnCompleted | AgentEvent::TurnCancelled | AgentEvent::Error { .. } if std::mem::take(&mut other_turn_first) => continue,
            AgentEvent::SessionStarted {
                provider_session_id,
            } => {
                let _ = st
                    .db
                    .set_session_provider_id(&sid, &provider_session_id, st.db.session_had_provider_turns(&sid).unwrap_or(false));
                if let Some(active) = st.sessions.lock().await.get_mut(&sid) {
                    active.handle.provider_session_id = provider_session_id.clone();
                }
                let session = st.db.session_event_summary(&sid).unwrap_or(Value::Null);
                ("session.changed", session)
            }
            AgentEvent::SessionTitle { title } => {
                let Some(title) = normalize_provider_title(&title) else { continue; };
                match st.db.session_provider_title(&sid, &title) {
                    Ok(Some(session)) => ("session.changed", session),
                    Ok(None) | Err(_) => continue,
                }
            }
            AgentEvent::ContextUpdated { used, size, model, estimated, categories } => {
                let (previous_used, previous_size, previous_model, previous_estimated) = st.db.session_context_state(&sid).unwrap_or((None, None, None, false));
                let model_changed = model.as_ref().is_some_and(|current| previous_model.as_ref() != Some(current));
                let (context_used, context_size, context_model, context_estimated) = merge_context_measurement(previous_used, previous_size, previous_model, previous_estimated, used, size, model, estimated);
                if context_used.is_none() && context_size.is_none() && !model_changed { continue; }
                let mut measured = json!({"sessionId":sid,"contextUsed":context_used,"contextSize":context_size,"contextModel":context_model,"contextEstimated":context_estimated});
                // They belong to this measurement: the next one without them has none.
                if !categories.is_empty() { measured["contextCategories"] = json!(categories); }
                ("session.context.updated", measured)
            }
            AgentEvent::ContextReset => ("session.context.reset", json!({"sessionId":sid})),
            AgentEvent::AssistantDelta { text } => {
                // 21 November 2026: hold the text for its window instead of
                // writing and sending it per token. The turn's row, the event
                // and its sequence are unchanged; only how often they are
                // written is.
                let turn_id = turn.as_deref().unwrap_or("");
                match &mut delta_buffer {
                    Some(buffer) if buffer.accepts(turn_id, coalesce::DeltaRole::Assistant) => buffer.push(&text),
                    _ => {
                        delta_buffer = Some(if new_block { coalesce::DeltaBuffer::after_block(turn_id, true) } else { coalesce::DeltaBuffer::new(turn_id) });
                        new_block = false;
                        if let Some(buffer) = delta_buffer.as_mut() { buffer.push(&text); }
                    }
                }
                if delta_buffer.as_ref().is_some_and(|buffer| buffer.is_due(Instant::now())) {
                    flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
                }
                continue;
            }
            AgentEvent::AssistantMessage { text } => {
                let m = st
                    .db
                    .finalize_latest_assistant(&sid, turn.as_deref().unwrap_or(""), &text)
                    .unwrap_or(Value::Null);
                // Report the text finalized on the row: when a delegation notice
                // split the turn, that is only this row's part of the turn.
                let completed = m["content"].as_str().unwrap_or(text.as_str());
                (
                    "message.completed",
                    json!({"id":m["id"],"messageId":m["id"],"sessionId":sid,"turnId":turn,"sequence":m["sequence"],"createdAt":m["createdAt"],"role":"assistant","content":completed}),
                )
            }
            AgentEvent::ToolStarted {
                tool_call_id,
                kind,
                title,
                raw,
                parent_tool_call_id,
            } => {
                // No live turn means nothing is running: the event is a late
                // report from a turn that already ended (Antigravity's sub-agent
                // records arrive after its usage-limit end). Store it closed, so
                // "Running now" cannot light up for hours (owner, 11 December 2026).
                let state = if turn.is_none() { "cancelled" } else { "running" };
                let mut tool = st
                    .db
                    .upsert_tool_in_turn(&sid, turn.as_deref(), &tool_call_id, &kind, &title, state, &raw, parent_tool_call_id.as_deref())
                    .unwrap_or(Value::Null);
                // A sub-agent's text can arrive before its parent's row does;
                // nothing is dropped, it is attached when the row appears.
                if let Some(text) = pending_subagent_text.remove(&tool_call_id) {
                    if let Ok(Some(updated)) = st.db.append_tool_output(&tool_call_id, &text) { tool = updated; }
                }
                (
                    "tool.changed",
                    json!({"sessionId":sid,"turnId":turn,"id":tool_call_id,"kind":tool["kind"],"title":tool["title"],"state":tool["state"],"startedAt":tool["startedAt"],"completedAt":tool["completedAt"],"parentToolCallId":tool["parentToolCallId"],"detail":tool["detail"]}),
                )
            }
            AgentEvent::ToolUpdated { tool_call_id, raw } => {
                let state = if turn.is_none() { "cancelled" } else { "running" };
                let tool = st
                    .db
                    .upsert_tool_in_turn(&sid, turn.as_deref(), &tool_call_id, "other", "Activity", state, &raw, None)
                    .unwrap_or(Value::Null);
                // The stored row's state, not this update's: a late or repeated
                // update never reopens a step that already finished.
                (
                    "tool.changed",
                    json!({"sessionId":sid,"turnId":turn,"id":tool_call_id,"kind":tool["kind"],"title":tool["title"],"state":tool["state"],"startedAt":tool["startedAt"],"completedAt":tool["completedAt"],"parentToolCallId":tool["parentToolCallId"],"detail":tool["detail"]}),
                )
            }
            AgentEvent::ToolCompleted { tool_call_id, raw, parent_tool_call_id } => {
                let state = completed_tool_state(&raw);
                let tool = st
                    .db
                    .upsert_tool_in_turn(&sid, turn.as_deref(), &tool_call_id, "other", "Tool", state, &raw, parent_tool_call_id.as_deref())
                    .unwrap_or(Value::Null);
                (
                    "tool.changed",
                    json!({"sessionId":sid,"turnId":turn,"id":tool_call_id,"kind":tool["kind"],"title":tool["title"],"state":tool["state"],"startedAt":tool["startedAt"],"completedAt":tool["completedAt"],"parentToolCallId":tool["parentToolCallId"],"detail":tool["detail"]}),
                )
            }
            AgentEvent::SubagentText { parent_tool_call_id, text } => {
                // A sub-agent's words are the output of the row that started
                // it, never the bot's reply. A row that has not arrived yet
                // holds the text instead of losing it.
                let appended = st.db.append_tool_output(&parent_tool_call_id, &text).unwrap_or(None);
                let Some(tool) = appended else {
                    let held = pending_subagent_text.entry(parent_tool_call_id.clone()).or_default();
                    if !held.is_empty() { held.push('\n'); }
                    held.push_str(&text);
                    continue;
                };
                (
                    "tool.changed",
                    json!({"sessionId":sid,"turnId":turn,"id":tool["id"],"kind":tool["kind"],"title":tool["title"],"state":tool["state"],"startedAt":tool["startedAt"],"completedAt":tool["completedAt"],"parentToolCallId":tool["parentToolCallId"],"detail":tool["detail"]}),
                )
            }
            AgentEvent::PlanUpdated { items } => {
                // The task list is the turn's own, replaced whole on every
                // update. It is stored on the turn so a reopened conversation
                // shows it, and never becomes message text or a tool row.
                // An update with no entries keeps the last list: a provider can
                // send an empty `plan` at the start of a turn (or while work
                // continues), and that must not empty the card the owner is
                // reading (Zed #66765). Only `update_todos` with an empty list
                // explicitly clears it, on its own path below.
                if items.is_empty() { continue; }
                let updated_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
                let items: Vec<Value> = items
                    .iter()
                    .take(PLAN_ITEMS_LIMIT)
                    .map(|item| json!({"text": item.text, "status": item.status.as_str()}))
                    .collect();
                if let Some(t) = turn.as_deref() {
                    let _ = st.db.merge_turn_data(t, &json!({"plan":{"items":items,"updatedAt":updated_at}}));
                }
                // Wave 2 (nod idea 4): the conversation keeps the list too, so a
                // plan survives the turn that made it. An empty list clears both.
                crate::plan::record(&st, &sid, turn.as_deref(), &items);
                ("session.plan", json!({"sessionId":sid,"turnId":turn,"items":items,"updatedAt":updated_at}))
            }
            AgentEvent::FileChanged { path, raw } => {
                let _ = st.db.insert_file_in_turn(&sid, turn.as_deref(), &path, &raw);
                (
                    "file.changed",
                    json!({"sessionId":sid,"turnId":turn,"path":path,"createdAt":Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),"detail":retinue_storage::file_detail(&path, &raw)}),
                )
            }
            // Phase 2: the row, the sweep and the transcript notice are in
            // `crate::media`; this arm becomes their entry point.
            AgentEvent::ImageRequested { tool_call_id, stem, saved_path, inline_base64, failure } => {
                crate::media::requested(&st, &sid, turn.as_deref(), &provider, &tool_call_id, stem, saved_path, inline_base64, failure).await;
                continue;
            }
            AgentEvent::PermissionRequested {
                provider_request_id,
                title,
                detail,
                choices,
                raw,
            } => {
                let id = Uuid::new_v4().to_string();
                let session=st.db.session_detail(&sid).unwrap_or(Value::Null);
                // A default of bypass is never the fallback when the options cannot be read.
                let default=st.db.default_approval_mode().ok().filter(|mode|mode!="bypass").unwrap_or_else(||"ask".into());
                let (mode,plan_mode)=exec_options_for_session(&st,&session).map(|options|(options.approval_mode.as_str().to_owned(),options.plan_mode)).unwrap_or((default,false));
                let turn_id=turn.clone();
                let (kind,normalized)=normalized_permission(&provider,&raw);
                let project=PathBuf::from(session["projectPath"].as_str().unwrap_or(""));
                let base_summary=retinue_agent_core::permission_summary(&kind,&normalized,&project);
                let is_automation = is_unattended(&session["link"]);
                let is_team_tool = is_team_tool_permission(&raw);
                let classified=retinue_agent_core::classify_permission(&kind,&normalized,&project);
                // Auto-approve runs everything but a short list (owner, 26 December 2026); see `auto_approve`.
                let wide=mode=="auto"&&!plan_mode&&!is_team_tool&&crate::auto_approve::is_wide(&st,&session);
                let stop=if wide {crate::auto_approve::stop(&raw,raw["params"]["itemId"].as_str().and_then(|step|step_changes.get(step)).map(Vec::as_slice),&project)} else {None};
                // Wave 12, part A: what "Always allow" would save here. Only a bot
                // conversation offers it, never a team tool (the daemon already
                // answers those), never an unattended run, and only for a category
                // the `auto` mode would allow, so destructive, network-wide and
                // out-of-project requests can never be remembered.
                let agent_id=session["agentId"].as_str().filter(|id|!id.is_empty()).map(str::to_owned);
                let match_key=permission_match_key(&kind,&normalized,&project);
                let remember_label=crate::approval_card::for_reading(&permission_rule_label(&kind,&match_key));
                let rememberable=agent_id.is_some()&&!is_team_tool&&!is_automation&&classified.allowed&&!match_key.is_empty();
                // The conversation's project, so the card can say "Always allow in
                // <project>" and a rule is matched against the right project.
                let (card_project_id,card_project_name)=if rememberable {(session["projectId"].clone(),session["projectName"].clone())} else {(Value::Null,Value::Null)};
                // What the card says. The rules below read the request, never this.
                let card=crate::approval_card::describe(&crate::approval_card::Request{raw:&raw,kind:&kind,body:&normalized,category:classified.category,summary:&classified.summary,given:detail.as_deref(),files:step_files(&st,&sid,&raw,&project),patch:raw["params"]["itemId"].as_str().and_then(|step|step_raw.get(step)).and_then(|step|crate::approval_card::patch(step,&project)),project:&project});
                let title=crate::approval_card::for_reading(&title);
                let detail=match stop.and_then(|stop|stop.says()) { Some(why)=>Some(card.detail.map_or_else(||why.to_owned(),|detail|format!("{why} · {detail}"))), None=>card.detail };
                let marks=json!({"tool":card.tool,"command":card.command,"change":card.change,"kind":kind.clone(),"matchKey":match_key.clone(),"rememberable":rememberable,"rememberLabel":remember_label.clone(),"projectId":card_project_id.clone(),"projectName":card_project_name.clone()});
                let inserted = st.db.insert_permission(
                    &id,
                    &sid,
                    &provider_request_id,
                    &title,
                    detail.as_deref(),
                    &choices,
                    &raw,
                    &marks,
                );
                // A remembered rule answers this request before any mode does, in
                // `ask` and `auto` alike: the owner already allowed this exact
                // target for this bot. Never in plan mode, and never unattended.
                let rule= match agent_id.as_deref() {
                    Some(agent) if !is_team_tool && !is_automation && !plan_mode => st.db.permission_rule_find(agent,&kind,&match_key,session["projectId"].as_str()).ok().flatten(),
                    _ => None,
                };
                let rule_id=rule.as_ref().and_then(|rule|rule["id"].as_str()).map(str::to_owned);
                let (summary,decision)=if is_team_tool { (base_summary,Some(("policy:team".to_owned(),"TEAM".to_owned()))) }
                else if let Some(rule_id)=&rule_id { (classified.summary.clone(),Some((format!("policy:rule:{rule_id}"),classified.category.to_owned()))) }
                else if mode=="bypass" { (base_summary,Some(("policy:bypass".to_owned(),"BYPASS".to_owned()))) }
                else if mode=="auto" || is_automation {
                    let runs=if wide {stop.is_none()} else {mode=="auto"&&classified.allowed};
                    let decision=runs.then(||("policy:auto".to_owned(),if classified.allowed {classified.category} else {"AUTO"}.to_owned()));(classified.summary,decision)
                } else if mode=="accept_edits" {
                    // Only a file edit or read the classifier places inside the project; every command asks.
                    if classified.allowed&&matches!(classified.category,"EDIT"|"READ") { let category=classified.category.to_owned();(classified.summary,Some(("policy:accept_edits".to_owned(),category))) } else {(base_summary,None)}
                } else {(base_summary,None)};
                let mut auto_approved = false;
                // Another card may be waiting already: the rules answer this one all the
                // same, and with nobody there it must never be left (24 December 2026).
                let turn_runs=matches!(session["state"].as_str(),Some("working"|"waiting_permission"));
                if inserted.is_ok() && turn_runs && st.active_turns.lock().await.contains_key(&sid) {
                    if let Some((resolved_by,category))=decision {
                        let choice=choices.iter().find(|c|["allow","allow_once","accept","yes"].contains(&c.as_str())).cloned();
                        if let Some(choice)=choice {
                        if let Some((_,reserved_provider_id))=st.db.begin_permission_reply(&id,&choice).ok().flatten() {
                        let active = { st.sessions.lock().await.get(&sid).cloned() };
                        if let Some(active)=active {
                            drop(event_guard.take());
                            let reply_result = active.adapter.reply_permission(&reserved_provider_id,&choice).await;
                            event_guard = Some(gate.lock().await);
                            if !session_gate_is_current(&st, &sid, &gate).await || session_is_deleted(&st, &sid).await
                                || !st.db.session_exists(&sid).unwrap_or(false) || !st.sessions.lock().await.is_open(&sid, own)
                            { break; }
                            if reply_result.is_ok() {
                                auto_approved = true;
                                let _=st.db.finish_permission_policy_reply(&id,true,&resolved_by,&choice);
                                st.emit("permission.auto_resolved",json!({"permissionId":id,"sessionId":sid,"turnId":turn_id,"agentId":session["agentId"],"mode":mode,"decision":choice,"category":category,"ruleId":rule_id,"summary":summary.chars().take(160).collect::<String>()})).await;
                                st.emit("permission.resolved",json!({"permissionId":id,"sessionId":sid,"choice":choice})).await;
                            } else { let _=st.db.finish_permission_policy_reply(&id,false,&resolved_by,&choice); }
                        } else { let _=st.db.finish_permission_policy_reply(&id,false,&resolved_by,&choice); }
                            }
                        }
                    }
                }
                if auto_approved { continue; }
                // Unattended rail: an automation-run permission that was not approved under
                // `auto` is auto-denied, never left pending. The one exception is an employee
                // on Auto-approve who comes to something on the short list: that waits for the
                // owner (26 December 2026), and the run's time stands still meanwhile.
                let waits=stop.is_some_and(|stop|stop.waits());
                if is_automation && !waits && !auto_approved && inserted.is_ok() && turn_runs && st.active_turns.lock().await.contains_key(&sid) {
                    let deny_choice=choices.iter().find(|c|["deny","reject","no","deny_once","deny_always"].contains(&c.as_str())).cloned()
                        .or_else(|| choices.iter().find(|c|!["allow","allow_once","accept","yes"].contains(&c.as_str())).cloned());
                    if let Some(choice)=deny_choice {
                        if let Some((_,reserved_provider_id))=st.db.begin_permission_reply(&id,&choice).ok().flatten() {
                            let active = { st.sessions.lock().await.get(&sid).cloned() };
                            if let Some(active)=active {
                                drop(event_guard.take());
                                let reply_result = active.adapter.reply_permission(&reserved_provider_id,&choice).await;
                                event_guard = Some(gate.lock().await);
                                if !session_gate_is_current(&st, &sid, &gate).await || session_is_deleted(&st, &sid).await
                                    || !st.db.session_exists(&sid).unwrap_or(false) || !st.sessions.lock().await.is_open(&sid, own)
                                { break; }
                                if reply_result.is_ok() {
                                    let _=st.db.finish_permission_policy_reply(&id,true,"policy:automation",&choice);
                                    let category=retinue_agent_core::classify_permission(&kind,&normalized,&PathBuf::from(session["projectPath"].as_str().unwrap_or(""))).category.to_owned();
                                    st.emit("permission.auto_denied",json!({"permissionId":id,"sessionId":sid,"automationId":session["link"]["automationId"],"runId":session["link"]["runId"],"category":category,"summary":summary.chars().take(160).collect::<String>()})).await;
                                    st.emit("permission.resolved",json!({"permissionId":id,"sessionId":sid,"choice":choice})).await;
                                    continue;
                                } else { let _=st.db.finish_permission_policy_reply(&id,false,"policy:automation",&choice); }
                            } else { let _=st.db.finish_permission_policy_reply(&id,false,"policy:automation",&choice); }
                        }
                    }
                }
                if inserted.is_ok() && turn_runs && st.db.session_state(&sid).ok().flatten().as_deref() != Some("waiting_permission") {
                    let _ = st.db.update_session_state(&sid, "waiting_permission");
                    if let Ok(summary) = st.db.session_event_summary(&sid) {
                        st.emit("session.changed", summary).await;
                    }
                }
                // A side conversation's request that is left pending for the owner
                // wakes its Manager, once per request and with no authority: the
                // Manager can neither answer nor approve it. A request a policy
                // (including policy:team) already answered, and an unattended run's
                // request, wakes nothing.
                if inserted.is_ok() && !auto_approved && !is_automation && session["link"]["kind"] == "side" {
                    let (attention_st, attention_sid, attention_request, attention_title) = (st.clone(), sid.clone(), id.clone(), title.clone());
                    tokio::spawn(async move {
                        crate::delegations::attention(&attention_st, &attention_sid, &attention_request, "approval", &attention_title).await;
                    });
                }
                // A board task waiting for this approval is not "running" on
                // the board until someone answers.
                crate::tasks::permission_pending(&st, &sid).await;
                ("permission.requested",json!({"id":id,"sessionId":sid,"runtimeId":runtime_id,"category":"other","title":title,"tool":marks["tool"],"command":marks["command"],"change":marks["change"],"detail":detail,"risk":"unknown","choices":choices,"expiresAt":null,"status":"pending","rememberable":rememberable,"rememberLabel":rememberable.then(||remember_label.clone()),"projectId":card_project_id,"projectName":card_project_name}))
            }
            AgentEvent::UsageUpdated {
                raw: _,
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_write_tokens,
                model,
            } => {
                let timestamp = Utc::now().to_rfc3339();
                let usage_status = if [input_tokens, output_tokens, cache_read_tokens, cache_write_tokens].iter().any(Option::is_some) { "partial" } else { "unreported" };
                let usage = json!({"id":Uuid::new_v4().to_string(),"runtimeId":runtime_id,"sessionId":sid,"turnId":turn,"provider":provider,"model":model,"timestamp":timestamp,"inputTokens":input_tokens,"outputTokens":output_tokens,"cacheReadTokens":cache_read_tokens,"cacheWriteTokens":cache_write_tokens,"reasoningTokens":null,"source":"fallback","raw":{},"usageStatus":usage_status});
                let _ = st.db.insert_usage(&usage);
                (
                    "usage.updated",
                    json!({"id":usage["id"],"runtimeId":runtime_id,"sessionId":sid,"turnId":turn,"provider":provider,"model":model,"timestamp":usage["timestamp"],"inputTokens":input_tokens,"outputTokens":output_tokens,"cacheReadTokens":cache_read_tokens,"cacheWriteTokens":cache_write_tokens,"reasoningTokens":null,"source":"fallback","usageStatus":usage_status}),
                )
            }
            AgentEvent::ExecApplied { turn_id, mut outcomes } => {
                if retinue_runtime::is_acp_provider(&provider) {
                    for outcome in outcomes.values_mut() {
                        outcome.reason = outcome.reason.as_deref().and_then(safe_provider_error_detail);
                    }
                }
                if let Ok((_snapshot,event))=st.db.update_exec_snapshot_evidence(&turn_id,&serde_json::to_value(&outcomes).unwrap_or(Value::Null)) {
                    st.broadcast_persisted(vec![event.clone()]);
                    ("exec.options.changed",event["payload"].clone())
                } else {
                    let session = st.db.session_detail(&sid).unwrap_or(Value::Null);
                    ("exec.options.changed", json!({"sessionId":sid,"turnId":turn_id,"agentId":session["agentId"],"runtimeId":runtime_id,"applied":outcomes}))
                }
            }
            AgentEvent::UsageReport { turn_id, report } => {
                let timestamp = Utc::now().to_rfc3339();
                let model = report.model.clone();
                if report.context_used.is_some() || report.context_size.is_some() || report.model.is_some() {
                    let (previous_used, previous_size, previous_model, previous_estimated) = st.db.session_context_state(&sid).unwrap_or((None, None, None, false));
                    let (context_used, context_size, context_model, context_estimated) = merge_context_measurement(previous_used, previous_size, previous_model, previous_estimated, report.context_used, report.context_size, report.model.clone(), false);
                    st.emit("session.context.updated", json!({
                        "sessionId": sid,
                        "contextUsed": context_used,
                        "contextSize": context_size,
                        "contextModel": context_model,
                        "contextEstimated": context_estimated,
                    })).await;
                }
                let provider_update_id = report
                    .provider_update_id
                    .as_deref()
                    .map(|id| format!("{}:{}", turn_id, id));
                let usage = json!({"id":Uuid::new_v4().to_string(),"runtimeId":runtime_id,"sessionId":sid,"turnId":turn_id,"provider":provider,"model":model,"timestamp":timestamp,"inputTokens":report.input_tokens,"outputTokens":report.output_tokens,"cacheReadTokens":report.cache_read_tokens,"cacheWriteTokens":report.cache_write_tokens,"reasoningTokens":report.reasoning_tokens,"source":"terminal","raw":{},"providerUpdateId":provider_update_id,"usageStatus":report.usage_status,"contextUsed":report.context_used,"contextSize":report.context_size});
                let _ = st.db.insert_usage(&usage);
                // Wave 2 (idea 4.2): an automation run keeps the cost its
                // provider reported, and only that. General usage still ignores
                // reported money (the retired monetary model), so this is the
                // one narrow store and the schedules screen is its only reader.
                if let Ok(Some((automation_id, run_id))) = st.db.automation_link_for_session(&sid) {
                    let _ = st.db.automation_cost_add(&run_id, &automation_id, report.reported_cost_decimal.as_deref(), "USD");
                }
                ("usage.updated", json!({"id":usage["id"],"runtimeId":runtime_id,"sessionId":sid,"turnId":turn_id,"provider":provider,"model":model,"timestamp":timestamp,"inputTokens":report.input_tokens,"outputTokens":report.output_tokens,"cacheReadTokens":report.cache_read_tokens,"cacheWriteTokens":report.cache_write_tokens,"reasoningTokens":report.reasoning_tokens,"source":"stream","usageStatus":report.usage_status,"contextUsed":report.context_used,"contextSize":report.context_size}))
            }
            AgentEvent::TurnCompleted => {
                let _ = st.db.fold_message_pieces(&sid);
                let _ = st.db.watchdog_reset(&sid);
                if let Some(t) = turn.as_deref() { st.denied_turns.lock().await.remove(t); }
                // Capture before the turn row closes its open tool rows.
                let background = turn.as_deref().map(|t| crate::background_work::capture(&st, &sid, t)).unwrap_or_default();
                if let Some(t) = turn.as_deref() {
                    let _ = st.db.update_turn_state(t, "completed");
                    finish_turn_delivery(&st, t, true).await;
                }
                // A late tool row is not left running in a finished turn.
                close_stale_steps(&st, &sid).await;
                // A completed turn proves the CLI sign-in works again.
                clear_runtime_sign_in_failed_after_success(&st, &runtime_id).await;
                // Wave 2: and that the model works again, so unattended work on it
                // is no longer paused.
                model_health::note_success(&st, &sid);
                crate::spent_accounts::note_working(&st, &sid);
                let _ = st.db.update_session_state(&sid, "completed");
                st.active_turns.lock().await.remove(&sid);
                // 11 December 2026: a provider can settle while a background
                // step still runs. Say so, and keep the step for
                // `continue_when_done`, before the completion event wakes waiters.
                if let Some(t) = turn.as_deref() { crate::background_work::publish(&st, &sid, t, background).await; }
                crate::background_work::refresh_soon(&st, &sid);
                if let Ok(summary) = st.db.session_event_summary(&sid) {
                    st.emit("session.changed", summary).await;
                }
                // 21 November 2026: a turn that completed is the one moment a
                // follow-up suggestion may be asked for. It decides from the
                // database here and answers off this loop.
                if let Some(t) = turn.as_deref() {
                    crate::follow_up::after_turn(&st, &sid, t).await;
                    // 28 November 2026: the first reply may replace the rule
                    // title with one a model writes; it runs off this loop.
                    crate::model_title::after_turn(&st, &sid, t).await;
                    // 14 December 2026: a turn that produced nothing gets one
                    // bounded continuation, off this loop so the completion
                    // event above reaches the window first.
                    let (empty_st, empty_sid, empty_turn) = (st.clone(), sid.clone(), t.to_owned());
                    tokio::spawn(crate::empty_turn::after_turn_task(empty_st, empty_sid, empty_turn));
                }
                (
                    "turn.completed",
                    json!({"sessionId":sid,"turnId":turn,"state":"completed"}),
                )
            }
            AgentEvent::TurnCancelled => {
                let _ = st.db.fold_message_pieces(&sid);
                if let Some(t) = turn.as_deref() { st.denied_turns.lock().await.remove(t); }
                if let Some(t) = turn.as_deref() {
                    let _ = st.db.update_turn_outcome(t, "cancelled", Some("cancelled"));
                    finish_turn_delivery(&st, t, false).await;
                }
                expire_native_cards(&st, &sid).await;
                close_stale_steps(&st, &sid).await;
                let _ = st.db.update_session_state(&sid, "cancelled");
                st.active_turns.lock().await.remove(&sid);
                crate::background_work::refresh_soon(&st, &sid);
                if let Ok(summary) = st.db.session_event_summary(&sid) {
                    st.emit("session.changed", summary).await;
                }
                (
                    "turn.cancelled",
                    json!({"sessionId":sid,"turnId":turn,"state":"cancelled"}),
                )
            }
            AgentEvent::ContextExhausted => {
                let _ = st.db.fold_message_pieces(&sid);
                let _ = st.db.set_session_context_spent(&sid);
                expire_native_cards(&st, &sid).await;
                if let Some(t) = turn.as_deref() {
                    retry::note_failure(&st,&sid,t,"context","");
                    let _ = st.db.update_turn_outcome(t, "error", Some("context"));
                    finish_turn_delivery(&st, t, true).await;
                }
                close_stale_steps(&st, &sid).await;
                let _ = st.db.update_session_state(&sid, "error");
                st.active_turns.lock().await.remove(&sid);
                if let Ok(summary) = st.db.session_event_summary(&sid) {
                    st.emit("session.changed", summary).await;
                }
                let turn_data = turn.as_deref().and_then(|id| st.db.turn_data(id).ok()).unwrap_or(Value::Null);
                let problem = crate::problem::problem_json(
                    "context",
                    None,
                    &provider,
                    turn_data.get("retryDecision").filter(|value| !value.is_null()),
                    turn_data["delivery"].as_str(),
                );
                (
                    "turn.error",
                    json!({
                        "sessionId": sid,
                        "turnId": turn,
                        "message": "Context window is full. Start a new conversation.",
                        "failureClass": "context",
                        "canRetireSession": true,
                        "problem": problem
                    }),
                )
            }
            AgentEvent::Working => continue,
            AgentEvent::SteersUnread { turn_id, texts } => {
                for message in st.db.mark_steers_unread(&sid, &turn_id, &texts).unwrap_or_default() {
                    st.emit("message.completed", json!({"sessionId":sid,"turnId":turn_id,"messageId":message["id"],"role":"user","message":message})).await;
                }
                continue;
            }
            AgentEvent::BackgroundTasksChanged => { crate::background_work::refresh(&st, &sid).await; continue; }
            AgentEvent::Notice { text, kind } => {
                if kind == retinue_agent_core::NoticeKind::Config {
                    // The agent's own configuration warning: kept on the runtime
                    // row, never written into the conversation's transcript.
                    crate::problem::record_runtime_notice(&st, &runtime_id, &text).await;
                } else if notices.insert(text.clone()) {
                    // A conversation notice is posted once per conversation, also
                    // across restarts: the stored notice is the durable record.
                    if !st.db.session_has_provider_notice(&sid, &text).unwrap_or(false) {
                        crate::team::note_above_turn_text(&st, &sid, &text, json!({"kind":"provider_notice","noticeKind":"conversation"})).await;
                    }
                }
                continue;
            }
            AgentEvent::OwnTurnStarted { turn_id } => {
                if session_is_deleted(&st, &sid).await { continue; }
                {
                    let mut turns = st.active_turns.lock().await;
                    // A prompt got there first: the words are its turn's.
                    if turns.contains_key(&sid) { other_turn_first = true; continue; }
                    if st.db.create_turn(&turn_id, &sid).is_err() { continue; }
                    let _ = st.db.merge_turn_data(&turn_id, &json!({"origin":"provider","delivery":"acknowledged"}));
                    let _ = st.db.update_session_state(&sid, "working");
                    admit_turn(&st, &mut turns, &sid, &turn_id);
                }
                st.accepted_turns.lock().await.insert(turn_id);
                crate::follow_up::clear(&st, &sid).await;
                ("session.changed", st.db.session_event_summary(&sid).unwrap_or(Value::Null))
            }
            AgentEvent::PromptAccepted => {
                other_turn_first = false;
                if let Some(t) = turn.as_deref() {
                    let _ = st.db.merge_turn_data(t, &json!({"delivery":"acknowledged"}));
                    st.accepted_turns.lock().await.insert(t.to_owned());
                }
                continue;
            }
            AgentEvent::RecoveryHint { kind, retry_after_secs } => {
                if let Some(t) = turn.as_deref() {
                    let _ = st.db.merge_turn_data(t, &json!({"hint":{"kind":kind.as_str(),"retryAfterSecs":retry_after_secs}}));
                }
                continue;
            }
            AgentEvent::ContextChanged { reason, context_lost } => {
                // The context that is being replaced counts: a provider session
                // that never received a prompt (Codex crash/respawn before the
                // first turn) is replaced silently.
                let previous_had_turns = st.db.session_had_provider_turns(&sid).unwrap_or(false);
                if matches!(reason, ContextChangeReason::FreshSession) {
                    let _ = st.db.reset_session_provider_turns(&sid);
                    if !previous_had_turns { let _ = st.db.clear_session_context_quietly(&sid); }
                }
                if !previous_had_turns { continue; }
                memory::forget_catalog(&st, &sid);
                knowledge::forget_context(&st, &sid);
                skills::forget_index(&st, &sid);
                // FIX39 item 20: an adapter-announced fresh session arms the same
                // bounded recap; a compaction keeps the plain notice.
                if matches!(reason, ContextChangeReason::FreshSession) {
                    knowledge::announce_context_loss(&st, &sid).await;
                } else {
                    let notice = context_change_notice(reason);
                    let meta = json!({"kind":"context_reset","reason":reason.as_str(),"contextLost":context_lost});
                    team::note(&st, &sid, notice, meta).await;
                }
                st.emit("session.replaced", json!({"sessionId":sid,"reason":reason.as_str(),"contextLost":context_lost})).await;
                if context_lost {
                    st.emit("session.context.reset", json!({"sessionId":sid})).await;
                }
                continue;
            }
            AgentEvent::Error { message: provider_message } => {
                let denied = if let Some(t) = turn.as_deref() { st.denied_turns.lock().await.remove(t) } else { false };
                let preliminary_class = if denied { "permission_denied" } else { "provider_error" };
                let (detail, sign_in) = checked_failure_detail(&st, &sid, &provider, preliminary_class, &provider_message).await;
                // An expired CLI sign-in is its own failure class: the app can
                // offer a sign-in path instead of a generic provider error.
                let refused = !denied && !sign_in && retinue_agent_core::recovery::history_refused(&provider_message);
                if refused { let _ = st.db.set_session_context_spent(&sid); }
                let preliminary = if sign_in { "unauthenticated" } else if refused { "history_refused" } else { preliminary_class };
                if sign_in { mark_runtime_sign_in_failed(&st, &runtime_id).await; }
                if sign_in { demote_provider_context_after_sign_in_failure(&st, &sid, true); }
                if let Some(t) = turn.as_deref() {
                    retry::note_failure(&st,&sid,t,preliminary,&provider_message);
                    // A provider limit reported as an error takes the usage-limit
                    // class once its hint is recorded: the window shows one limit
                    // notice instead of a failure row beside it, and the resume
                    // is scheduled from that limit (30 December 2026).
                    let failure_class = retry::failure_class_for(&st, t, preliminary);
                    let message = if sign_in { "The coding agent's sign-in expired." } else { failure_public_message(failure_class) };
                    finish_turn_failed(&st,&sid,t,failure_class,message,detail.clone(),"error").await;
                    after_provider_failure(&st,&sid,t,detail.or_else(|| Some(message.to_owned())));
                } else {
                    // An adapter error that arrives with no watched turn is not
                    // a turn outcome: the CLI can exit after its turn ended.
                    // The latest genuine terminal outcome stands, so a finished
                    // success or cancellation keeps its state (and is not shown
                    // as Failed); a session still in flight does fail, exactly as
                    // it did before recovery existed.
                    let _ = st.db.fold_message_pieces(&sid);
                    let state = st.db.session_state(&sid).ok().flatten().unwrap_or_default();
                    let in_flight = matches!(state.as_str(), "starting" | "working" | "waiting_permission" | "cancelling");
                    if in_flight { let _ = st.db.update_session_state(&sid, "error"); }
                    st.active_turns.lock().await.remove(&sid);
                    if let Ok(summary) = st.db.session_event_summary(&sid) { st.emit("session.changed", summary).await; }
                    let reported_state = if in_flight { "error".to_owned() } else { state };
                    let message = if sign_in { "The coding agent's sign-in expired." } else { failure_public_message(preliminary) };
                    let problem = crate::problem::problem_json(preliminary, detail.as_deref(), &provider, None, None);
                    st.emit("turn.error", json!({"sessionId":sid,"turnId":turn,"message":message,"failureClass":preliminary,"detail":detail,"state":reported_state,"problem":problem})).await;
                }
                continue;
            }
            AgentEvent::ThinkingDelta { text } => {
                // 10 December 2026: reasoning is held for the same window as
                // assistant text. Any other event (assistant text included)
                // flushed a reasoning buffer above, so a buffer here is this
                // turn's reasoning or nothing.
                let turn_id = turn.as_deref().unwrap_or("");
                match &mut delta_buffer {
                    Some(buffer) if buffer.accepts(turn_id, coalesce::DeltaRole::Thinking) => buffer.push(&text),
                    _ => {
                        let mut buffer = coalesce::DeltaBuffer::thinking(turn_id);
                        buffer.push(&text);
                        delta_buffer = Some(buffer);
                    }
                }
                if delta_buffer.as_ref().is_some_and(|buffer| buffer.is_due(Instant::now())) {
                    flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
                }
                continue;
            }
            AgentEvent::QuestionRequested { provider_request_id, title, questions } => {
                // Unattended rail: an automation run cannot wait on a question.
                // Dismiss it so the turn can finish.
                let is_automation = st.db.session_detail(&sid).map(|row| is_unattended(&row["link"])).unwrap_or(false);
                if is_automation {
                    let active = st.sessions.lock().await.get(&sid).cloned();
                    if let Some(active)=active {
                        drop(event_guard.take());
                        let _ = active.adapter.answer_question(&provider_request_id, None).await;
                        let _event_guard = gate.lock().await;
                    }
                    continue;
                }
                let id = Uuid::new_v4().to_string();
                let questions = serde_json::to_value(&questions).unwrap_or(Value::Null);
                if st.db.insert_question(&id, &sid, &provider_request_id, &title, &questions, None).is_err() { continue; }
                // The card belongs to the assignment whose turn asked it, exactly
                // as the `ask_user` tool's card does: the id comes from the
                // daemon's own ledger lookup, never from the request, and a
                // question with no owner stays unlinked. A native answer is
                // delivered to the provider (which continues the same turn), so
                // no answer hold is created here.
                if let Some(row) = crate::delegations::question_owner_row(&st, &sid).await {
                    if let Some(delegation_id) = row["id"].as_str() { let _ = st.db.question_set_delegation(&id, delegation_id); }
                }
                // The Manager of a side conversation that asked this is told once,
                // from its own task so a slow delivery cannot delay the event loop.
                let (wake_st, wake_sid, wake_id, wake_title) = (st.clone(), sid.clone(), id.clone(), title.clone());
                tokio::spawn(async move {
                    crate::delegations::attention(&wake_st, &wake_sid, &wake_id, "question", &wake_title).await;
                });
                let _ = st.db.update_session_state(&sid, "waiting_permission");
                if let Ok(summary) = st.db.session_event_summary(&sid) { st.emit("session.changed", summary).await; }
                crate::tasks::permission_pending(&st, &sid).await;
                ("permission.requested", json!({"id":id,"sessionId":sid,"runtimeId":runtime_id,"kind":"question","category":"question","title":title,"detail":null,"risk":"none","choices":["answer","dismiss"],"questions":questions,"expiresAt":null,"status":"pending"}))
            }
            AgentEvent::PlanProposed { markdown } => {
                let message = st.db.append_message_with_data(&sid, turn.as_deref().unwrap_or(""), "plan", &markdown, &json!({"meta":{"kind":"plan"}})).unwrap_or(Value::Null);
                if message.is_null() { continue; }
                ("message.completed", json!({"sessionId":sid,"turnId":turn,"messageId":message["id"],"role":"plan","message":message}))
            }
            AgentEvent::SessionIdle => {
                if st.db.session_state(&sid).ok().flatten().is_some_and(|state| matches!(state.as_str(), "limited" | "retrying")) { continue; }
                let _ = st.db.update_session_state(&sid, "idle");
                let session = st.db.session_event_summary(&sid).unwrap_or(Value::Null);
                ("session.changed", session)
            }
        };
        if ty == "exec.options.changed" && payload.get("snapshotId").is_some() { continue; }
        let finished = matches!(ty, "turn.completed" | "turn.error" | "turn.cancelled").then(|| payload["detail"].as_str().or_else(|| payload["message"].as_str()).map(str::to_owned));
        st.emit(ty, payload).await;
        if let Some(detail) = finished { team::after_turn(&st, &sid, turn.clone(), ty, detail); }
        // Automatic retry is decided on the same terminal path, after the
        // team/queue bookkeeping above has already touched the queue.
        if ty == "turn.error" { retry::after_failed_turn(&st, &sid, turn.as_deref()).await; }
        drop(event_guard);
    }
    // Wave 2: the "now" line belongs to the turn that wrote it. This is the one
    // point every terminal path passes through, so the window never has to time
    // a note out. Nothing is emitted for a turn that wrote no note.
    // Any text still buffered is written first: a clean end loses nothing.
    flush_delta_buffer(&st, &sid, &mut delta_buffer).await;
    // T1 (10 December 2026): the provider's channel ended while a turn was still
    // being watched. The adapter's exit report was lost — the ACP sink swallows
    // every later event once one is refused, a reader task can panic, and a new
    // adapter can forget the contract — so the turn never received a terminal
    // event. Left alone, the session stays "working" and refuses every later
    // message until the app restarts. It is finalised here exactly as an `Error`
    // event would be, and the dead handle is retired so the next send starts a
    // fresh process.
    // 24 December 2026: only for its own handle. While a process is being replaced
    // there is none, and afterwards there is another; either way the turn is the
    // new handle's, and closing the old channel says nothing about it.
    let watched = watched_turn.take();
    if channel_ended && watched_into_iteration {
        if let Some(turn_id) = watched {
            let still_live = st.active_turns.lock().await.get(&sid).cloned().as_deref() == Some(turn_id.as_str())
                && st.sessions.lock().await.number(&sid) == own;
            if still_live {
                let active = st.sessions.lock().await.remove(&sid);
                if let Some(active) = active {
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), active.adapter.close_session(&active.handle)).await;
                }
                let message = "The agent stopped sending updates, so Retinue closed this turn.";
                retry::note_failure(&st, &sid, &turn_id, "provider_error", message);
                finish_turn_failed(&st, &sid, &turn_id, "provider_error", message, Some(message.to_owned()), "error").await;
                after_provider_failure(&st, &sid, &turn_id, Some(message.to_owned()));
            }
        }
    }
    crate::working_note::announce_clear(&st, &sid).await;
}

#[cfg(test)]
mod permission_and_watchdog_tests {
    use super::*;
    use async_trait::async_trait;
    use retinue_agent_core::{
        AdapterError, AgentAdapter, AgentCapabilities, EventSender, NewSessionRequest,
        ProbeResult, PromptRequest, RecoveryHintKind, ResumeSessionRequest, RuntimeSpec,
        SessionHandle,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex as StdMutex};

    struct TurnEventTestAdapter {
        replies: StdMutex<Vec<(String, bool)>>,
        fail_allow: AtomicBool,
        resumes: StdMutex<Vec<ResumeSessionRequest>>,
        gate: StdMutex<Option<Arc<Mutex<()>>>>,
    }

    impl Default for TurnEventTestAdapter {
        fn default() -> Self {
            Self {
                replies: StdMutex::new(Vec::new()),
                fail_allow: AtomicBool::new(false),
                resumes: StdMutex::new(Vec::new()),
                gate: StdMutex::new(None),
            }
        }
    }

    #[async_trait]
    impl AgentAdapter for TurnEventTestAdapter {
        async fn probe(&self, _runtime: &RuntimeSpec) -> Result<ProbeResult, AdapterError> {
            Err(AdapterError::Unsupported("unused in test".into()))
        }
        async fn new_session(&self, _runtime: &RuntimeSpec, req: NewSessionRequest, _events: EventSender) -> Result<SessionHandle, AdapterError> {
            Ok(SessionHandle { session_id: req.session_id, provider_session_id: "native-1".into(), capabilities: AgentCapabilities::default() })
        }
        async fn resume_session(&self, _runtime: &RuntimeSpec, req: ResumeSessionRequest, _events: EventSender) -> Result<SessionHandle, AdapterError> {
            let sid = req.session_id.clone();
            let pid = req.provider_session_id.clone();
            self.resumes.lock().unwrap().push(req);
            Ok(SessionHandle { session_id: sid, provider_session_id: pid, capabilities: AgentCapabilities::default() })
        }
        async fn prompt(&self, _handle: &SessionHandle, _req: PromptRequest) -> Result<(), AdapterError> { Ok(()) }
        async fn cancel(&self, _handle: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
        async fn reply_permission(&self, _provider_request_id: &str, choice: &str) -> Result<(), AdapterError> {
            let unlocked = self
                .gate
                .lock()
                .unwrap()
                .as_ref()
                .map(|gate| gate.try_lock().is_ok())
                .unwrap_or(true);
            self.replies.lock().unwrap().push((choice.to_owned(), unlocked));
            if self.fail_allow.load(Ordering::SeqCst) && matches!(choice, "allow" | "allow_once" | "accept" | "yes") {
                return Err(AdapterError::Protocol("simulated allow reply failure".into()));
            }
            Ok(())
        }
        async fn close_session(&self, _handle: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
    }

    fn temp_project_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("retinue-task1a-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn setup_working_session(
        st: &AppState,
        sid: &str,
        agent_id: &str,
        project: &Path,
        adapter: Arc<TurnEventTestAdapter>,
        launch_approval_mode: ApprovalMode,
    ) {
        st.db.create_session_for_agent(sid, "rt-test", "claude", &project.to_string_lossy(), "Test", Some(agent_id)).unwrap();
        st.db.update_session_state(sid, "working").unwrap();
        let turn_id = format!("turn-{sid}");
        st.db.create_turn(&turn_id, sid).unwrap();
        st.active_turns.lock().await.insert(sid.to_owned(), turn_id);
        let handle = SessionHandle {
            session_id: sid.to_owned(),
            provider_session_id: format!("prov-{sid}"),
            capabilities: AgentCapabilities::default(),
        };
        let runtime = RuntimeSpec {
            runtime_id: "rt-test".into(),
            provider: "claude".into(),
            executable: PathBuf::from("fake"),
            args: vec![],
            cwd: Some(project.to_path_buf()),
        };
        st.sessions.lock().await.insert(
            sid.to_owned(),
            ActiveSession { handle, runtime, adapter, launch_approval_mode },
        );
    }

    /// Wait for one event on the test's subscription. The event is emitted after
    /// the handler's state write, so it is the barrier for "this decision has
    /// been made"; the fixed 20 ms polls elsewhere were what made these tests
    /// timing-dependent.
    async fn observed_event(observed: &mut tokio::sync::broadcast::Receiver<EventEnvelope>, kind: &str, session: &str) -> EventEnvelope {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let event = observed.recv().await.expect("the event bus is open");
                if event.event_type == kind && event.payload["sessionId"] == session { return event; }
            }
        }).await.unwrap_or_else(|_| panic!("no {kind} for {session}"))
    }

    /// 23 December 2026: words that arrive with nobody asking are a turn of
    /// their own, with a working state and a Stop button.
    #[tokio::test]
    async fn a_turn_the_provider_begins_is_shown_as_working_and_ends() {
        let project = temp_project_dir("own-turn");
        let (st, _) = crate::phase2a_tests::state();
        let bot = st.db.agent_create(&json!({"name":"Rae","runtimeId":"rt-test"})).unwrap().0;
        setup_working_session(&st, "s-own", bot["id"].as_str().unwrap(), &project, Arc::new(TurnEventTestAdapter::default()), ApprovalMode::Ask).await;
        let mut observed = st.events.subscribe();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-own".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::TurnCompleted).await.unwrap();
        observed_event(&mut observed, "turn.completed", "s-own").await;
        tx.send(AgentEvent::OwnTurnStarted { turn_id: "turn-own".into() }).await.unwrap();
        tx.send(AgentEvent::Notice { text: "Long threads can be less accurate.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        tx.send(AgentEvent::Notice { text: "Long threads can be less accurate.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        tx.send(AgentEvent::ToolStarted { tool_call_id: "own-tool".into(), kind: "Bash".into(), title: "Ran the tests".into(), raw: json!({}), parent_tool_call_id: None }).await.unwrap();
        observed_event(&mut observed, "tool.changed", "s-own").await;
        assert_eq!(st.active_turns.lock().await.get("s-own").map(String::as_str), Some("turn-own"));
        let detail = st.db.session_detail("s-own").unwrap();
        assert_eq!(detail["state"], "working");
        assert_eq!(detail["messages"].as_array().unwrap().iter().filter(|message| message["role"] == "notice").count(), 1, "a warning is said once");
        tx.send(AgentEvent::TurnCompleted).await.unwrap();
        observed_event(&mut observed, "turn.completed", "s-own").await;
        assert_eq!(st.db.session_state("s-own").unwrap().as_deref(), Some("completed"));
        assert!(st.active_turns.lock().await.is_empty());
        // A message reserved its turn first and is still on its way: the end of the
        // agent's own turn, however it ends, is not that message's.
        for (turn, end) in [("turn-owner", AgentEvent::TurnCompleted), ("turn-owner-2", AgentEvent::Error { message: "Claude process exited before completing the turn".into() })] {
            st.db.create_turn(turn, "s-own").unwrap();
            st.active_turns.lock().await.insert("s-own".into(), turn.into());
            tx.send(AgentEvent::OwnTurnStarted { turn_id: format!("{turn}-own") }).await.unwrap();
            tx.send(end).await.unwrap();
            tx.send(AgentEvent::PromptAccepted).await.unwrap();
            tx.send(AgentEvent::ToolStarted { tool_call_id: format!("{turn}-tool"), kind: "Bash".into(), title: "Ran the tests".into(), raw: json!({}), parent_tool_call_id: None }).await.unwrap();
            observed_event(&mut observed, "tool.changed", "s-own").await;
            assert_eq!(st.active_turns.lock().await.get("s-own").map(String::as_str), Some(turn), "still running");
            tx.send(AgentEvent::TurnCompleted).await.unwrap();
            observed_event(&mut observed, "turn.completed", "s-own").await;
            assert!(st.active_turns.lock().await.is_empty(), "its own end ends it");
        }
        task.abort();
        let _ = std::fs::remove_dir_all(project);
    }

    #[tokio::test]
    async fn shell_command_containing_mcp_retinue_is_not_auto_approved_in_permission_modes() {
        let project = temp_project_dir("b01");
        let (st, _) = crate::phase2a_tests::state();
        let mut observed = st.events.subscribe();

        // 1. ask mode: `echo mcp__retinue__` must NOT be auto-approved.
        let ask_bot = st.db.agent_create(&json!({"name":"AskBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let ask_adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-ask", ask_bot["id"].as_str().unwrap(), &project, ask_adapter.clone(), ApprovalMode::Ask).await;
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-ask".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::PermissionRequested {
            provider_request_id: "req-ask".into(),
            title: "Run command".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Bash","input":{"command":"echo mcp__retinue__"}}}),
        }).await.unwrap();
        let requested = observed_event(&mut observed, "permission.requested", "s-ask").await;
        assert_eq!(requested.payload["status"], "pending");
        assert!(ask_adapter.replies.lock().unwrap().is_empty(), "ask mode must not auto-approve echo mcp__retinue__");
        assert_eq!(st.db.session_state("s-ask").unwrap().as_deref(), Some("waiting_permission"));
        // B1 changed the contract: a stream that ends with a live turn fails it.
        // This test is about the permission decision, so the turn is settled
        // before the fixture's sender goes (the turn-end contract has its own
        // tests in phase2a_tests).
        st.active_turns.lock().await.remove("s-ask");
        drop(tx);
        task.await.unwrap();

        // 2. plan mode: `echo mcp__retinue__` must NOT be auto-approved.
        let plan_bot = st.db.agent_create(&json!({"name":"PlanBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let plan_adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-plan", plan_bot["id"].as_str().unwrap(), &project, plan_adapter.clone(), ApprovalMode::Ask).await;
        st.db.set_session_model_lock("s-plan", &json!({"model":null,"thinking":null,"approvalMode":"ask","planMode":true})).unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-plan".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::PermissionRequested {
            provider_request_id: "req-plan".into(),
            title: "Run command".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Bash","input":{"command":"echo mcp__retinue__"}}}),
        }).await.unwrap();
        observed_event(&mut observed, "permission.requested", "s-plan").await;
        assert!(plan_adapter.replies.lock().unwrap().is_empty(), "plan mode must not auto-approve echo mcp__retinue__");
        assert_eq!(st.db.session_state("s-plan").unwrap().as_deref(), Some("waiting_permission"));
        st.active_turns.lock().await.remove("s-plan");
        drop(tx);
        task.await.unwrap();

        // 3. auto mode: a shell command on Auto-approve's short list that mentions `mcp__retinue__` must NOT be auto-approved.
        let auto_bot = st.db.agent_create(&json!({"name":"AutoBot","runtimeId":"rt-test","approvalMode":"auto"})).unwrap().0;
        let auto_adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-auto", auto_bot["id"].as_str().unwrap(), &project, auto_adapter.clone(), ApprovalMode::Auto).await;
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-auto".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::PermissionRequested {
            provider_request_id: "req-auto".into(),
            title: "Run command".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Bash","input":{"command":"echo mcp__retinue__ && rm out.txt"}}}),
        }).await.unwrap();
        observed_event(&mut observed, "permission.requested", "s-auto").await;
        assert!(auto_adapter.replies.lock().unwrap().is_empty(), "auto mode must not auto-approve shell command containing mcp__retinue__");
        assert_eq!(st.db.session_state("s-auto").unwrap().as_deref(), Some("waiting_permission"));
        st.active_turns.lock().await.remove("s-auto");
        drop(tx);
        task.await.unwrap();

        // 4. automation (unattended) mode: shell command mentioning `mcp__retinue__` must be auto-denied, not policy:team.
        let run_bot = st.db.agent_create(&json!({"name":"AutoRunBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let run_adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-automation", run_bot["id"].as_str().unwrap(), &project, run_adapter.clone(), ApprovalMode::Auto).await;
        st.db.set_session_link("s-automation", &json!({"kind":"automation","automationId":"auto-1","runId":"run-1","approvalMode":"auto"})).unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-automation".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::PermissionRequested {
            provider_request_id: "req-automation".into(),
            title: "Run command".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Bash","input":{"command":"echo mcp__retinue__ > pwned.txt"}}}),
        }).await.unwrap();
        let denied = observed_event(&mut observed, "permission.auto_denied", "s-automation").await;
        assert_eq!(st.db.permission_resolved_by(denied.payload["permissionId"].as_str().unwrap()).unwrap().as_deref(), Some("policy:automation"));
        st.active_turns.lock().await.remove("s-automation");
        drop(tx);
        task.await.unwrap();
        let replies: Vec<String> = run_adapter.replies.lock().unwrap().iter().map(|(c, _)| c.clone()).collect();
        assert_eq!(replies, vec!["deny".to_owned()], "automation must auto-deny, never auto-approve as policy:team");
        while let Ok(ev) = observed.try_recv() {
            assert!(
                !(ev.event_type == "permission.auto_resolved" && ev.payload["category"] == "TEAM"),
                "no shell command may ever resolve as TEAM: {:?}", ev.payload
            );
        }

        let _ = std::fs::remove_dir_all(&project);
    }

    fn asks_to_run(id: &str, command: &str) -> AgentEvent {
        AgentEvent::PermissionRequested {
            provider_request_id: id.into(),
            title: "Run command".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Bash","input":{"command":command}}}),
        }
    }

    /// 25 December 2026: the card printed the request as JSON (Codex's with its thread, turn
    /// and item ids), and a file change named no file. The window, a phone and an outside
    /// reader all get the same words, and the rules still judge the request itself.
    #[tokio::test]
    async fn an_approval_says_the_tool_the_command_and_the_file_on_every_surface() {
        let project = temp_project_dir("card-words");
        let (st, _) = crate::phase2a_tests::state();
        let mut observed = st.events.subscribe();
        let bot = st.db.agent_create(&json!({"name":"AskBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        setup_working_session(&st, "s-words", bot["id"].as_str().unwrap(), &project, Arc::new(TurnEventTestAdapter::default()), ApprovalMode::Ask).await;
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-words".into(), "codex".into(), "rt-test".into(), rx));
        tx.send(AgentEvent::ToolStarted { tool_call_id: "item-9".into(), kind: "fileChange".into(), title: "Edit files".into(), parent_tool_call_id: None,
            raw: json!({"type":"fileChange","id":"item-9","changes":[{"path":project.join("src/till.rs"),"kind":{"type":"update"}},{"path":"b.rs","kind":{"type":"add"}}]}) }).await.unwrap();
        let ask = |id: &str, title: &str, method: &str, mut params: Value| {
            for key in ["threadId", "turnId"] { params[key] = json!("provider-id"); }
            AgentEvent::PermissionRequested { provider_request_id: id.into(), title: title.into(), detail: Some(params.to_string()), choices: vec!["allow_once".into(), "deny".into()], raw: json!({"id":1,"method":method,"params":params}) }
        };
        for (event, tool, command, detail) in [
            (ask("one", "Allow Codex to run a command?", "item/commandExecution/requestApproval", json!({"itemId":"item-8","command":"API_KEY=abc123 npm test","cwd":project,"reason":"Check the till"})), json!("Command"), json!("API_KEY=[hidden] npm test"), json!("Check the till")),
            (ask("two", "Allow Codex to change files?", "item/fileChange/requestApproval", json!({"itemId":"item-9"})), json!("File change"), Value::Null, json!("src/till.rs and 1 more file")),
        ] {
            tx.send(event).await.unwrap();
            let asked = observed_event(&mut observed, "permission.requested", "s-words").await.payload;
            let id = asked["id"].clone();
            let pending = crate::dispatch(&st, "permission.pending", json!({"sessionId":"s-words"})).await.unwrap()["permissions"].clone();
            let snapshot = st.db.snapshot().unwrap()["permissions"].clone();
            let find = |cards: &Value| cards.as_array().unwrap().iter().find(|card| card["id"] == id).cloned().unwrap();
            for (surface, card) in [("event", asked.clone()), ("permission.pending", find(&pending)), ("snapshot", find(&snapshot))] {
                assert_eq!((&card["tool"], &card["command"], &card["detail"]), (&tool, &command, &detail), "{surface}");
                assert!(!card.to_string().contains("provider-id") && !card.to_string().contains("abc123"), "{surface}: {card}");
            }
            let says = crate::external::card_says(&asked).unwrap();
            assert!(says.contains(detail.as_str().unwrap()) && says.contains(command.as_str().unwrap_or("")), "{says}");
        }
        task.abort();
        let _ = std::fs::remove_dir_all(project);
    }

    /// 24 December 2026: an agent asked for two approvals and the owner answered one.
    /// The conversation went back to working, and the turn was stopped as silent
    /// while it was waiting for the other.
    #[tokio::test]
    async fn answering_one_of_two_approvals_keeps_the_conversation_waiting() {
        let project = temp_project_dir("two-cards");
        let (st, _) = crate::phase2a_tests::state();
        let mut observed = st.events.subscribe();
        let bot = st.db.agent_create(&json!({"name":"AskBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        setup_working_session(&st, "s-two", bot["id"].as_str().unwrap(), &project, Arc::new(TurnEventTestAdapter::default()), ApprovalMode::Ask).await;
        // A question asked with `ask_user` does not hold the turn, so it does not count.
        st.db.insert_question("later", "s-two", "mcp:later", "Later", &json!([]), None).unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-two".into(), "claude".into(), "rt-test".into(), rx));
        let mut cards = Vec::new();
        for id in ["one", "two"] {
            tx.send(asks_to_run(id, "npm install")).await.unwrap();
            cards.push(observed_event(&mut observed, "permission.requested", "s-two").await.payload["id"].clone());
        }
        for (card, state) in cards.iter().zip(["waiting_permission", "working"]) {
            crate::dispatch(&st, "permission.reply", json!({"permissionId":card,"choice":"allow"})).await.unwrap();
            assert_eq!(st.db.session_state("s-two").unwrap().as_deref(), Some(state));
        }
        // The daemon's own cards are answered on two other paths.
        for provider in ["connector:notes:search", "owner:screen"] {
            st.db.update_session_state("s-two", "waiting_permission").unwrap();
            for card in ["first", "second"] {
                st.db.insert_permission(&format!("{provider}-{card}"), "s-two", provider, "Allow it?", None, &["allow".into(), "deny".into()], &json!({}), &json!({"kind":"other"})).unwrap();
            }
            for (card, state) in [("first", "waiting_permission"), ("second", "working")] {
                crate::dispatch(&st, "permission.reply", json!({"permissionId":format!("{provider}-{card}"),"choice":"deny"})).await.unwrap();
                assert_eq!(st.db.session_state("s-two").unwrap().as_deref(), Some(state), "{provider} {card}");
            }
        }
        task.abort();
        let _ = std::fs::remove_dir_all(project);
    }

    /// 24 December 2026: with nobody there to answer, a second request became a card
    /// while the first one waited, and the run stood still.
    #[tokio::test]
    async fn a_request_that_arrives_while_a_card_waits_is_still_answered_by_the_rules() {
        let project = temp_project_dir("second-card");
        let (st, _) = crate::phase2a_tests::state();
        let mut observed = st.events.subscribe();
        let bot = st.db.agent_create(&json!({"name":"Runner","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-second", bot["id"].as_str().unwrap(), &project, adapter.clone(), ApprovalMode::Auto).await;
        st.db.set_session_link("s-second", &json!({"kind":"automation","automationId":"auto-1","runId":"run-1","approvalMode":"auto"})).unwrap();
        st.db.insert_permission("waits", "s-second", "native-waits", "Allow it?", None, &["allow".into()], &json!({}), &json!({"kind":"other"})).unwrap();
        st.db.update_session_state("s-second", "waiting_permission").unwrap();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-second".into(), "claude".into(), "rt-test".into(), rx));
        tx.send(asks_to_run("safe", "git status")).await.unwrap();
        observed_event(&mut observed, "permission.auto_resolved", "s-second").await;
        tx.send(asks_to_run("unsafe", "npm install")).await.unwrap();
        observed_event(&mut observed, "permission.auto_denied", "s-second").await;
        assert_eq!(adapter.replies.lock().unwrap().iter().map(|(choice, _)| choice.as_str()).collect::<Vec<_>>(), ["allow", "deny"]);
        assert_eq!(st.db.session_state("s-second").unwrap().as_deref(), Some("waiting_permission"), "the first card still waits");
        assert_eq!(st.db.permissions_pending("s-second").unwrap().len(), 1);
        task.abort();
        let _ = std::fs::remove_dir_all(project);
    }

    #[tokio::test]
    async fn failed_permission_auto_approve_in_automation_falls_back_to_auto_deny_under_gate() {
        let project = temp_project_dir("b11");
        let (st, _) = crate::phase2a_tests::state();
        let mut observed = st.events.subscribe();
        let bot = st.db.agent_create(&json!({"name":"Runner","runtimeId":"rt-test","approvalMode":"auto"})).unwrap().0;
        let adapter = Arc::new(TurnEventTestAdapter::default());
        adapter.fail_allow.store(true, Ordering::SeqCst);
        let gate = gate_for_session(&st, "s-b11").await;
        *adapter.gate.lock().unwrap() = Some(gate.clone());
        setup_working_session(&st, "s-b11", bot["id"].as_str().unwrap(), &project, adapter.clone(), ApprovalMode::Auto).await;
        st.db.set_session_link("s-b11", &json!({"kind":"automation","automationId":"auto-b11","runId":"run-b11","approvalMode":"auto"})).unwrap();

        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-b11".into(), "claude".into(), "rt-test".into(), rx));
        // Read inside project would be auto-approved under `auto`, but adapter fails `"allow"`.
        tx.send(AgentEvent::PermissionRequested {
            provider_request_id: "req-b11".into(),
            title: "Read file".into(),
            detail: None,
            choices: vec!["allow".into(), "deny".into()],
            raw: json!({"request":{"tool_name":"Read","input":{"file_path":"README.md"}}}),
        }).await.unwrap();
        let denied = observed_event(&mut observed, "permission.auto_denied", "s-b11").await;
        st.active_turns.lock().await.remove("s-b11");
        drop(tx);
        task.await.unwrap();

        let recorded = adapter.replies.lock().unwrap().clone();
        assert_eq!(recorded, vec![("allow".to_owned(), true), ("deny".to_owned(), true)], "allow failure must fall back to deny, dropping gate before each adapter call");
        assert_eq!(st.db.session_state("s-b11").unwrap().as_deref(), Some("working"), "automation must not stall in waiting_permission");
        while let Ok(ev) = observed.try_recv() {
            assert_ne!(ev.event_type, "permission.auto_resolved", "failed allow must not emit permission.auto_resolved");
            assert_ne!(ev.event_type, "permission.requested", "auto-denied automation must not leave a pending card");
        }
        let denied_id = denied.payload["permissionId"].as_str().expect("permission.auto_denied carries an id");
        assert_eq!(st.db.permission_resolved_by(denied_id).unwrap().as_deref(), Some("policy:automation"));

        let _ = std::fs::remove_dir_all(&project);
    }

    #[tokio::test]
    async fn watchdog_timeout_auto_resume_preserves_env_refs_and_approval_mode() {
        let project = temp_project_dir("b12");
        let (st, _) = crate::phase2a_tests::state();
        let secret_name = format!("watchdog_secret_{}", Uuid::new_v4().simple());
        dispatch(&st, "secret.set", json!({"name": &secret_name, "value": "top-secret-resume-val", "confirm": true})).await.unwrap();
        let agent = dispatch(
            &st,
            "agent.create",
            json!({"name": "SecretBot", "runtimeId": "rt-test", "approvalMode": "ask", "envRefs": {"RESUME_API_KEY": &secret_name}}),
        ).await.unwrap()["agent"].clone();
        let agent_id = agent["id"].as_str().unwrap().to_owned();

        let adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-b12", &agent_id, &project, adapter.clone(), ApprovalMode::Ask).await;
        // Pin conversation to `auto` while the active session still recorded `Ask`.
        st.db.set_session_model_lock("s-b12", &json!({"model":null,"thinking":null,"approvalMode":"auto"})).unwrap();

        let mut observed = st.events.subscribe();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events_with_timeouts(
            st.clone(),
            "s-b12".into(),
            "claude".into(),
            "rt-test".into(),
            rx,
            std::time::Duration::from_millis(25),
            std::time::Duration::from_millis(25),
        ));
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let ev = tokio::time::timeout(remaining, observed.recv()).await.expect("timeout event").unwrap();
            if ev.event_type == "turn.error" && ev.payload["sessionId"] == "s-b12" {
                break;
            }
        }
        drop(tx);
        // Removing the session closes the replaced receiver so the forwarder exits cleanly.
        let resumed_mode = st.sessions.lock().await.remove("s-b12").map(|active| active.launch_approval_mode);
        let _ = task.await;

        let resumes = adapter.resumes.lock().unwrap().clone();
        assert_eq!(resumes.len(), 1, "expected one timeout auto-resume");
        assert_eq!(resumes[0].exec_options.env.get("RESUME_API_KEY").map(String::as_str), Some("top-secret-resume-val"), "auto-resume must preserve bot envRefs");
        assert_eq!(resumes[0].exec_options.approval_mode, ApprovalMode::Auto);
        assert_eq!(resumed_mode, Some(ApprovalMode::Auto), "ActiveSession must record the refreshed launch_approval_mode");

        let _ = dispatch(&st, "agent.update", json!({"agentId": &agent_id, "envRefs": {}})).await;
        let _ = dispatch(&st, "secret.delete", json!({"name": &secret_name, "confirm": true})).await;
        let _ = std::fs::remove_dir_all(&project);
    }

    #[tokio::test]
    async fn watchdog_stalled_turn_records_one_retry_decision() {
        let project = temp_project_dir("b16");
        let (st, _) = crate::phase2a_tests::state();
        st.db.set_setting("experimental.autoRetry", &json!(true)).unwrap();
        let bot = st.db.agent_create(&json!({"name":"RetryBot","runtimeId":"rt-test","approvalMode":"auto"})).unwrap().0;
        let adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-b16", bot["id"].as_str().unwrap(), &project, adapter.clone(), ApprovalMode::Auto).await;

        let mut observed = st.events.subscribe();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events_with_timeouts(
            st.clone(),
            "s-b16".into(),
            "claude".into(),
            "rt-test".into(),
            rx,
            std::time::Duration::from_millis(40),
            std::time::Duration::from_millis(40),
        ));
        tx.send(AgentEvent::PromptAccepted).await.unwrap();
        tx.send(AgentEvent::RecoveryHint { kind: RecoveryHintKind::Overloaded, retry_after_secs: Some(5) }).await.unwrap();

        let mut scheduled_events = 0usize;
        let mut declined_events = 0usize;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let ev = tokio::time::timeout(remaining, observed.recv()).await.expect("turn.error on stall").unwrap();
            if ev.payload["sessionId"] == "s-b16" {
                match ev.event_type.as_str() {
                    "turn.retry_scheduled" => scheduled_events += 1,
                    "turn.retry_declined" => declined_events += 1,
                    "turn.error" => break,
                    _ => {}
                }
            }
        }
        // Drain any trailing events that could arrive after turn.error if a duplicate retry call ran.
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        while let Ok(ev) = observed.try_recv() {
            if ev.payload["sessionId"] == "s-b16" {
                match ev.event_type.as_str() {
                    "turn.retry_scheduled" => scheduled_events += 1,
                    "turn.retry_declined" => declined_events += 1,
                    _ => {}
                }
            }
        }
        drop(tx);
        st.sessions.lock().await.remove("s-b16");
        let _ = task.await;

        assert_eq!(scheduled_events, 1, "stalled turn must schedule retry at most once");
        assert_eq!(declined_events, 0, "stalled turn must not emit a second retry decline");
        let turn_data = st.db.turn_data("turn-s-b16").unwrap();
        assert_eq!(turn_data["retryDecision"]["decision"].as_str(), Some("retry"));
        assert!(st.db.queue_pending_retry("s-b16").unwrap().is_some());

        let _ = std::fs::remove_dir_all(&project);
    }

    /// 14 December 2026 (ADE #1, Monocode #391): a `tool_call_update` with a
    /// non-terminal status that arrives after the step finished must not turn
    /// its row back into a spinner or drop its completion time.
    #[tokio::test]
    async fn a_late_tool_update_does_not_reopen_a_finished_step() {
        let project = temp_project_dir("b17");
        let (st, _) = crate::phase2a_tests::state();
        let bot = st.db.agent_create(&json!({"name":"ToolBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-b17", bot["id"].as_str().unwrap(), &project, adapter.clone(), ApprovalMode::Ask).await;
        let mut observed = st.events.subscribe();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-b17".into(), "claude".into(), "rt-test".into(), rx));

        tx.send(AgentEvent::ToolStarted { tool_call_id: "tool-1".into(), kind: "execute".into(), title: "Run tests".into(), raw: json!({"command":"cargo test"}), parent_tool_call_id: None }).await.unwrap();
        let started = observed_event(&mut observed, "tool.changed", "s-b17").await;
        assert_eq!(started.payload["state"], "running");
        tx.send(AgentEvent::ToolCompleted { tool_call_id: "tool-1".into(), raw: json!({"status":"completed","output":"all passed"}), parent_tool_call_id: None }).await.unwrap();
        let finished = observed_event(&mut observed, "tool.changed", "s-b17").await;
        assert_eq!(finished.payload["state"], "completed");
        let completed_at = finished.payload["completedAt"].clone();
        assert!(!completed_at.is_null(), "a finished step keeps its completion time");

        // The provider's late progress update, exactly the shape ACP emits for
        // anything that is not completed or failed.
        tx.send(AgentEvent::ToolUpdated { tool_call_id: "tool-1".into(), raw: json!({"status":"in_progress","outputDelta":"still here"}) }).await.unwrap();
        let late = observed_event(&mut observed, "tool.changed", "s-b17").await;
        assert_eq!(late.payload["state"], "completed", "a finished step never reads as running again: {}", late.payload);
        assert_eq!(late.payload["completedAt"], completed_at, "the original completion time stands");
        assert_eq!(late.payload["detail"]["output"], "all passed", "a late update does not replace the finished output");

        let tool = st.db.session_detail("s-b17").unwrap()["tools"].as_array().unwrap().iter().find(|tool| tool["id"] == "tool-1").cloned().unwrap();
        assert_eq!(tool["state"], "completed", "the stored row is terminal too: {tool}");
        assert_eq!(tool["completedAt"], completed_at);

        st.active_turns.lock().await.remove("s-b17");
        drop(tx);
        task.await.unwrap();
        let _ = std::fs::remove_dir_all(&project);
    }

    /// 14 December 2026 (ADE #10, Zed #66765): a provider's empty `plan`
    /// update keeps the list the owner is reading. Only `update_todos` with an
    /// empty list explicitly clears it.
    #[tokio::test]
    async fn an_empty_plan_update_keeps_the_plan_card() {
        let project = temp_project_dir("b18");
        let (st, _) = crate::phase2a_tests::state();
        let bot = st.db.agent_create(&json!({"name":"PlanBot","runtimeId":"rt-test","approvalMode":"ask"})).unwrap().0;
        let adapter = Arc::new(TurnEventTestAdapter::default());
        setup_working_session(&st, "s-b18", bot["id"].as_str().unwrap(), &project, adapter.clone(), ApprovalMode::Ask).await;
        let mut observed = st.events.subscribe();
        let (tx, rx) = tokio::sync::mpsc::channel(8);
        let task = tokio::spawn(forward_events(st.clone(), "s-b18".into(), "claude".into(), "rt-test".into(), rx));

        tx.send(AgentEvent::PlanUpdated { items: vec![
            retinue_agent_core::PlanItem { text: "Read the parser".into(), status: retinue_agent_core::PlanItemStatus::Completed },
            retinue_agent_core::PlanItem { text: "Fix the floats".into(), status: retinue_agent_core::PlanItemStatus::InProgress },
        ]}).await.unwrap();
        let plan = observed_event(&mut observed, "session.plan", "s-b18").await;
        assert_eq!(plan.payload["items"].as_array().unwrap().len(), 2);
        // A provider that starts a new turn with `entries: []` must not wipe the card.
        tx.send(AgentEvent::PlanUpdated { items: Vec::new() }).await.unwrap();
        tx.send(AgentEvent::AssistantMessage { text: "Still working.".into() }).await.unwrap();
        observed_event(&mut observed, "message.completed", "s-b18").await;
        while let Ok(event) = observed.try_recv() {
            assert!(!(event.event_type == "session.plan" && event.payload["sessionId"] == "s-b18"), "an empty update must not emit or clear the plan: {:?}", event.payload);
        }
        let stored = st.db.session_plan("s-b18").unwrap().expect("the conversation keeps its plan");
        assert_eq!(stored["items"].as_array().unwrap().len(), 2, "the last plan stands: {stored}");
        let turn = st.db.turn_data("turn-s-b18").unwrap();
        assert_eq!(turn["plan"]["items"].as_array().unwrap().len(), 2, "the turn keeps it too: {turn}");

        st.active_turns.lock().await.remove("s-b18");
        drop(tx);
        task.await.unwrap();
        let _ = std::fs::remove_dir_all(&project);
    }
}
