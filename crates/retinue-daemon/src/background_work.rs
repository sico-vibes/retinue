//! Work a provider left running when its turn ended (11 December 2026).
//!
//! A coding agent can end its turn while a step it started is still running —
//! Grey ended one with "Waiting on the Vitest run" and nothing carried the work
//! on. Retinue cannot keep the provider's turn open after the provider settled,
//! so it does the two honest things it can: it records the steps on the
//! conversation as a visible notice and an event, gives the agent the fact in
//! its next prompt, and offers `continue_when_done` so the owner or the MCP
//! caller can have one follow-up prompt sent when those steps finish.
//!
//! Only a step's id and its safe title are kept. Its output, command and path
//! never enter the note.
//!
//! Separately, `Live` keeps what each open conversation's process says it runs in the
//! background now, so the owner can see it and end one (25 December 2026, R3-05).

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use retinue_agent_core::{BackgroundTask, BackgroundTaskKind};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

/// How many steps one notice names. The rest are counted, never dropped silently.
const NOTICE_STEPS: usize = 4;

/// The steps still `running` for a turn. It must be called **before**
/// `update_turn_outcome`, which closes the turn's open tool rows; the daemon
/// keeps the fact that they were running when the provider settled, even
/// though the row itself is closed.
pub(crate) fn capture(st: &AppState, session_id: &str, turn_id: &str) -> Vec<Value> {
    if turn_id.is_empty() {
        return Vec::new();
    }
    st.db
        .session_detail(session_id)
        .ok()
        .and_then(|detail| {
            detail["tools"].as_array().map(|tools| {
                tools
                    .iter()
                    .filter(|tool| tool["state"] == "running" && tool["turnId"].as_str() == Some(turn_id))
                    .map(|tool| json!({"id": tool["id"], "title": crate::external::tool_row_title(tool)}))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Records the steps a finished turn left running, posts one notice and emits
/// `session.background`. Does nothing when every step finished normally.
/// Tests call it directly; production splits it around `update_turn_outcome`.
#[cfg(test)]
pub(crate) async fn after_turn(st: &AppState, session_id: &str, turn_id: &str) {
    let running = capture(st, session_id, turn_id);
    publish(st, session_id, turn_id, running).await;
}

/// The publish half, for a caller that captured the steps before the turn row
/// was finalised. `running` is empty for an ordinary turn.
pub(crate) async fn publish(st: &AppState, session_id: &str, turn_id: &str, running: Vec<Value>) {
    if turn_id.is_empty() || running.is_empty() {
        st.external.clear_background(session_id);
        return;
    }
    let steps = running.iter().take(NOTICE_STEPS).map(|step| step["title"].as_str().unwrap_or("A step")).collect::<Vec<_>>();
    let more = running.len().saturating_sub(steps.len());
    let listed = if more == 0 { steps.join(", ") } else { format!("{}, and {more} more", steps.join(", ")) };
    let note = json!({"turnId": turn_id, "steps": running, "since": crate::remote::now_rfc3339()});
    st.external.note_background(session_id, note.clone());
    let count = running.len();
    let noun = if count == 1 { "step was" } else { "steps were" };
    // The owner reads this, so it names no tool. An outside agent is told about
    // `continue_when_done` in its own answers (25 December 2026, R3-04).
    let notice = format!("This turn ended while {count} {noun} still running: {listed}. The results may arrive later.");
    crate::team::note(st, session_id, &notice, json!({"kind": "background_work", "turnId": turn_id, "steps": count})).await;
    st.emit("session.background", json!({"sessionId": session_id, "turnId": turn_id, "steps": running, "continueWhenDone": true})).await;
}

/// The per-turn prompt block for a conversation whose previous turn left work
/// running. It is taken once: a later turn without new background work does not
/// repeat it. The note was built from safe titles only.
pub(crate) fn for_prompt(st: &AppState, session_id: &str) -> String {
    let Some(note) = st.external.take_background(session_id) else { return String::new() };
    let steps = note["steps"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        return String::new();
    }
    let listed = steps.iter().take(8).map(|step| format!("- {}", step["title"].as_str().unwrap_or("A step"))).collect::<Vec<_>>().join("\n");
    format!(
        "\n\n<retinue_background>\nYour previous turn ended while these steps were still running:\n{listed}\nCheck their results before relying on the earlier turn, then continue the work. The owner can also send this follow-up for you.\n</retinue_background>"
    )
}

/// What each conversation's process runs in the background now, by conversation id. In
/// memory: the work belongs to the process, and the daemon owns the process.
#[derive(Default)]
pub struct Live(Mutex<HashMap<String, Vec<Value>>>);

impl Live {
    fn of(&self, session_id: &str) -> Vec<Value> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner()).get(session_id).cloned().unwrap_or_default()
    }

    fn holders(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner()).keys().cloned().collect()
    }

    /// Takes the provider's whole list. The rows, when they are not what was there.
    fn replace(&self, session_id: &str, tasks: Vec<BackgroundTask>) -> Option<Vec<Value>> {
        let mut live = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        let before = live.get(session_id).cloned().unwrap_or_default();
        let now = crate::remote::now_rfc3339();
        let rows = tasks.into_iter().map(|task| {
            // Neither provider says when one began, so this is when Retinue first saw it.
            let since = before.iter().find(|row| row["id"] == task.id.as_str()).map_or_else(|| json!(now), |row| row["startedAt"].clone());
            json!({"id": task.id, "kind": kind_name(task.kind), "title": title(task.kind, task.title.as_deref()), "startedAt": since})
        }).collect::<Vec<_>>();
        if rows == before { return None; }
        if rows.is_empty() { live.remove(session_id); } else { live.insert(session_id.to_owned(), rows.clone()); }
        Some(rows)
    }
}

fn kind_name(kind: BackgroundTaskKind) -> &'static str {
    match kind {
        BackgroundTaskKind::Command => "command",
        BackgroundTaskKind::Agent => "agent",
        BackgroundTaskKind::Workflow => "workflow",
        BackgroundTaskKind::Other => "other",
    }
}

fn title(kind: BackgroundTaskKind, said: Option<&str>) -> String {
    let plain = match kind {
        BackgroundTaskKind::Command => "A command",
        BackgroundTaskKind::Agent => "A sub-agent",
        BackgroundTaskKind::Workflow => "A workflow",
        BackgroundTaskKind::Other => "Background work",
    };
    said.map_or_else(|| plain.to_owned(), crate::remote::policy::safe_tool_title)
}

/// How long a provider may take to say what it runs.
const ASK_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Asks the provider what this conversation still runs, and says so when it changed. A
/// provider that cannot tell changes nothing; a conversation with no process runs nothing.
pub(crate) async fn refresh(st: &AppState, session_id: &str) {
    let active = st.sessions.lock().await.get(session_id).cloned();
    let tasks = match active {
        Some(active) => match tokio::time::timeout(ASK_LIMIT, active.adapter.background_tasks(&active.handle.session_id)).await {
            Ok(Some(tasks)) => tasks,
            _ => return,
        },
        None => Vec::new(),
    };
    if let Some(rows) = st.background.replace(session_id, tasks) {
        st.emit("session.background.changed", json!({"sessionId": session_id, "tasks": rows})).await;
    }
}

/// `refresh` off to the side, for the end of a turn: nothing waits for the answer.
pub(crate) fn refresh_soon(st: &AppState, session_id: &str) {
    let (st, session_id) = (st.clone(), session_id.to_owned());
    tokio::spawn(async move { refresh(&st, &session_id).await });
}

/// Not every provider says when a piece of work ends, so what is listed is asked again.
pub(crate) async fn refresh_listed(st: &AppState) {
    for session_id in st.background.holders() { refresh(st, &session_id).await; }
}

/// `session.background.list {sessionId?}`: one conversation is asked again first; without
/// an id, everything known.
pub(crate) async fn list(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let sessions = match p["sessionId"].as_str() {
        Some(id) => { refresh(st, id).await; vec![id.to_owned()] }
        None => st.background.holders(),
    };
    let mut tasks = sessions.iter().flat_map(|id| {
        let agent = st.db.session_event_summary(id).map(|session| session["agentId"].clone()).unwrap_or(Value::Null);
        st.background.of(id).into_iter().map(move |mut row| { row["sessionId"] = json!(id); row["agentId"] = agent.clone(); row })
    }).collect::<Vec<_>>();
    tasks.sort_by(|a, b| a["startedAt"].as_str().cmp(&b["startedAt"].as_str()));
    Ok(json!({"tasks": tasks}))
}

/// `session.background.stop {sessionId, id}`: ends one, and answers only when the provider
/// confirmed it.
pub(crate) async fn stop(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let (session_id, id) = (p["sessionId"].as_str().unwrap_or(""), p["id"].as_str().unwrap_or(""));
    let gone = || derr("not_found", "That background work has already ended.", StatusCode::NOT_FOUND);
    if !st.background.of(session_id).iter().any(|row| row["id"] == id) { return Err(gone()); }
    let active = st.sessions.lock().await.get(session_id).cloned().ok_or_else(gone)?;
    let stopped = active.adapter.stop_background_task(&active.handle.session_id, id).await;
    refresh(st, session_id).await;
    stopped.map_err(|_| derr("provider_error", "It could not be stopped, so it may still be running.", StatusCode::BAD_GATEWAY))?;
    Ok(json!({"stopped": true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase2a_tests::state;
    use retinue_agent_core::*;
    use std::sync::Arc;

    /// A process that runs what the test says and can end everything but `stuck`.
    #[derive(Default)]
    struct Working(Mutex<Vec<BackgroundTask>>);

    #[async_trait::async_trait]
    impl AgentAdapter for Working {
        async fn probe(&self, _: &RuntimeSpec) -> Result<ProbeResult, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
        async fn new_session(&self, _: &RuntimeSpec, _: NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
        async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
        async fn prompt(&self, _: &SessionHandle, _: PromptRequest) -> Result<(), AdapterError> { Ok(()) }
        async fn cancel(&self, _: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
        async fn reply_permission(&self, _: &str, _: &str) -> Result<(), AdapterError> { Ok(()) }
        async fn close_session(&self, _: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
        async fn background_tasks(&self, _: &str) -> Option<Vec<BackgroundTask>> { Some(self.0.lock().unwrap().clone()) }
        async fn stop_background_task(&self, _: &str, id: &str) -> Result<(), AdapterError> {
            if id == "stuck" { return Err(AdapterError::Process("SECRET-DETAIL".into())); }
            self.0.lock().unwrap().retain(|task| task.id != id);
            Ok(())
        }
    }

    fn task(id: &str, kind: BackgroundTaskKind, title: Option<&str>) -> BackgroundTask {
        BackgroundTask { id: id.into(), kind, title: title.map(str::to_owned) }
    }

    #[tokio::test]
    async fn the_owner_sees_what_still_runs_and_can_end_one() {
        let (st, mut events) = state();
        st.db.create_session("s-live", "rt-test", "claude", ".", "Live").unwrap();
        st.db.update_session_state("s-live", "idle").unwrap();
        let adapter = Arc::new(Working::default());
        *adapter.0.lock().unwrap() = vec![task("server", BackgroundTaskKind::Command, Some("npm run dev /home/someone/secret-project/app.ts")), task("stuck", BackgroundTaskKind::Agent, None)];
        st.sessions.lock().await.insert("s-live".into(), crate::ActiveSession {
            handle: SessionHandle { session_id: "s-live".into(), provider_session_id: "p".into(), capabilities: Default::default() },
            runtime: RuntimeSpec { runtime_id: "rt-test".into(), provider: "claude".into(), executable: "fake".into(), args: vec![], cwd: None },
            adapter: adapter.clone(),
            launch_approval_mode: retinue_agent_core::ApprovalMode::Ask,
        });
        let ask = |method: &'static str, p: Value| { let st = st.clone(); async move { crate::dispatch(&st, method, p).await } };

        let listed = ask("session.background.list", json!({"sessionId": "s-live"})).await.unwrap()["tasks"].clone();
        assert_eq!(listed.as_array().unwrap().len(), 2, "{listed}");
        assert_eq!((&listed[0]["id"], &listed[0]["kind"], &listed[0]["sessionId"], &listed[0]["agentId"]), (&json!("server"), &json!("command"), &json!("s-live"), &Value::Null));
        assert!(!listed[0]["title"].as_str().unwrap().contains("/home/someone"), "a title is made safe: {listed}");
        assert_eq!((&listed[1]["kind"], &listed[1]["title"]), (&json!("agent"), &json!("A sub-agent")));
        let since = listed[0]["startedAt"].clone();
        assert!(since.is_string());
        let told = events.try_recv().unwrap();
        assert_eq!((told.event_type.as_str(), told.payload["tasks"].as_array().unwrap().len()), ("session.background.changed", 2));

        // Asked again, nothing changed: no event, and it runs since the same moment.
        refresh_listed(&st).await;
        assert!(events.try_recv().is_err(), "the same list is not news");
        assert_eq!(ask("session.background.list", json!({})).await.unwrap()["tasks"][0]["startedAt"], since);

        let refused = ask("session.background.stop", json!({"sessionId": "s-live", "id": "stuck"})).await.unwrap_err();
        assert!(!format!("{refused:?}").contains("SECRET-DETAIL"), "{refused:?}");
        assert_eq!(ask("session.background.list", json!({})).await.unwrap()["tasks"].as_array().unwrap().len(), 2, "what was not stopped stays");
        assert_eq!(ask("session.background.stop", json!({"sessionId": "s-live", "id": "server"})).await.unwrap(), json!({"stopped": true}));
        assert_eq!(events.try_recv().unwrap().payload["tasks"].as_array().unwrap().len(), 1);
        assert!(ask("session.background.stop", json!({"sessionId": "s-live", "id": "server"})).await.is_err(), "it has ended already");

        // The process ends, and the rest with it.
        crate::close_session(&st, "s-live").await.unwrap();
        assert_eq!(ask("session.background.list", json!({})).await.unwrap(), json!({"tasks": []}));
    }
}
