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
                    .map(|tool| json!({"id": tool["id"], "title": clean_step_title(&crate::external::tool_row_title(tool))}))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// One step title for the quiet background notice: a single line, at most 80
/// characters, with a shell wrapper (`pwsh`, `powershell`, `cmd /c`, `bash -c`
/// and its flags) dropped so the command itself is never the notice text.
pub(crate) fn clean_step_title(raw: &str) -> String {
    let one_line = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let (prefix, body) = match one_line.strip_prefix("Ran ") {
        Some(rest) => ("Ran ", rest),
        None => ("", one_line.as_str()),
    };
    let unwrapped = strip_shell_wrapper(body).unwrap_or_else(|| body.to_owned());
    let text = unwrapped.trim().trim_matches(|ch| ch == '"' || ch == '\'').trim();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let full = if text.is_empty() {
        if one_line.is_empty() { "Background step".to_owned() } else { one_line }
    } else {
        format!("{prefix}{text}")
    };
    if full.chars().count() <= 80 {
        full
    } else {
        let mut cut: String = full.chars().take(79).collect();
        cut.push('…');
        cut
    }
}

fn command_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in text.chars() {
        match quote {
            Some(open) => {
                if ch == open { quote = None; } else { current.push(ch); }
            }
            None => match ch {
                '"' | '\'' if current.is_empty() => quote = Some(ch),
                c if c.is_whitespace() => {
                    if !current.is_empty() { tokens.push(std::mem::take(&mut current)); }
                }
                c => current.push(c),
            },
        }
    }
    if !current.is_empty() { tokens.push(current); }
    tokens
}

/// Drops a leading shell invocation and its flags up to `-Command`/`-c`/`/C`.
fn strip_shell_wrapper(text: &str) -> Option<String> {
    let tokens = command_tokens(text);
    let first = tokens.first()?;
    let name = first.rsplit(['\\', '/']).next().unwrap_or(first).to_ascii_lowercase();
    let name = name.trim_end_matches(".exe").to_owned();
    let shell = match name.as_str() {
        "pwsh" | "powershell" | "cmd" | "bash" | "sh" | "zsh" => name.as_str(),
        _ => return None,
    };
    let end = tokens.iter().enumerate().skip(1).find_map(|(index, token)| {
        let lower = token.to_ascii_lowercase();
        let marker = match shell {
            "pwsh" | "powershell" => matches!(lower.as_str(), "-command" | "-c" | "-commandwithargs"),
            "cmd" => matches!(lower.as_str(), "/c" | "/k"),
            _ => lower.starts_with('-') && !lower.starts_with("--") && lower.contains('c'),
        };
        marker.then_some(index)
    })?;
    let rest = tokens[end + 1..].join(" ");
    (!rest.trim().is_empty()).then_some(rest)
}

/// Records the steps a finished turn left running, posts one notice and emits
/// `session.background`. Does nothing when every step finished normally.
/// Tests call it directly; production splits it around `update_turn_outcome`.
#[cfg(test)]
pub(crate) async fn after_turn(st: &AppState, session_id: &str, turn_id: &str) {
    let running = capture(st, session_id, turn_id);
    publish(st, session_id, turn_id, running).await;
}

/// Marks the conversation's latest background-work notice done. The same row
/// is updated, never a second notice added.
async fn mark_background_done(st: &AppState, session_id: &str) {
    if let Ok(Some(message)) = st.db.notice_set_state(session_id, "background_work", "done") {
        st.emit("message.completed", json!({"sessionId":session_id,"messageId":message["id"],"role":"notice","message":message})).await;
    }
}

/// The publish half, for a caller that captured the steps before the turn row
/// was finalised. `running` is empty for an ordinary turn.
pub(crate) async fn publish(st: &AppState, session_id: &str, turn_id: &str, running: Vec<Value>) {
    if turn_id.is_empty() || running.is_empty() {
        st.external.clear_background(session_id);
        mark_background_done(st, session_id).await;
        return;
    }
    let steps: Vec<Value> = running
        .iter()
        .map(|step| json!({"id": step["id"], "title": clean_step_title(step["title"].as_str().unwrap_or(""))}))
        .collect();
    let note = json!({"turnId": turn_id, "steps": running, "since": crate::remote::now_rfc3339()});
    st.external.note_background(session_id, note.clone());
    let count = running.len();
    // The owner reads a plain sentence; the steps stay in meta, never a command
    // line in the chat. An outside agent is told about `continue_when_done` in
    // its own answers (25 December 2026, R3-04).
    let notice = if count == 1 { "1 step is still running in the background.".to_owned() } else { format!("{count} steps are still running in the background.") };
    crate::team::note(st, session_id, &notice, json!({"kind": "background_work", "turnId": turn_id, "steps": steps, "state": "running"})).await;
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
        if rows.is_empty() { mark_background_done(st, session_id).await; }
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

    #[test]
    fn a_step_title_drops_the_shell_wrapper_and_stays_one_short_line() {
        let owner = "Ran \"C:\\Program Files\\PowerShell\\7\\pwsh.exe\" -NoProfile -Command \"@'\nWrite-Host 'hi'\n'@ | Out-File out.txt\"";
        let cleaned = clean_step_title(owner);
        assert!(!cleaned.contains("pwsh") && !cleaned.contains("NoProfile") && !cleaned.contains("-Command"), "{cleaned}");
        assert!(!cleaned.contains('\n') && cleaned.chars().count() <= 80, "{cleaned}");
        for (raw, wanted, forbidden) in [
            ("Ran pwsh -NoProfile -Command \"npm test -- --run\"", "npm test -- --run", "pwsh"),
            ("Ran powershell.exe -ExecutionPolicy Bypass -Command \"Get-ChildItem\"", "Get-ChildItem", "powershell"),
            ("Ran cmd /d /s /c \"npm ci\"", "npm ci", "cmd"),
            ("Ran bash -lc 'cargo test'", "cargo test", "bash"),
            ("Ran npm test -- --run", "npm test -- --run", ""),
        ] {
            let title = clean_step_title(raw);
            assert!(title.contains(wanted), "{raw} -> {title}");
            if !forbidden.is_empty() { assert!(!title.to_ascii_lowercase().contains(&forbidden.to_ascii_lowercase()), "{raw} -> {title}"); }
            assert!(!title.contains('\n') && title.chars().count() <= 80, "{title}");
        }
        let long = clean_step_title(&format!("Ran {}", "x".repeat(200)));
        assert!(long.chars().count() <= 80, "{}", long.chars().count());
    }

    #[tokio::test]
    async fn a_background_notice_is_plain_one_row_and_ends_as_done() {
        let (st, _) = state();
        st.db.create_session("bg-quiet", "rt-test", "codex", ".", "Quiet").unwrap();
        st.db.update_session_state("bg-quiet", "completed").unwrap();
        st.db.create_turn("bg-turn-1", "bg-quiet").unwrap();
        st.db.upsert_tool_in_turn("bg-quiet", Some("bg-turn-1"), "bg-step", "commandExecution", "Ran a command", "running", &json!({"command": "pwsh -NoProfile -Command \"npm test -- --run\""}), None).unwrap();
        after_turn(&st, "bg-quiet", "bg-turn-1").await;
        let detail = st.db.session_detail("bg-quiet").unwrap();
        let notices: Vec<&Value> = detail["messages"].as_array().unwrap().iter().filter(|message| message["meta"]["kind"] == "background_work").collect();
        assert_eq!(notices.len(), 1, "{notices:?}");
        let first = notices[0].clone();
        assert_eq!(first["content"], "1 step is still running in the background.");
        assert_eq!(first["meta"]["state"], "running");
        assert_eq!(first["meta"]["steps"][0]["id"], "bg-step");
        let title = first["meta"]["steps"][0]["title"].as_str().unwrap();
        assert!(title.contains("npm test") && !title.to_ascii_lowercase().contains("pwsh"), "{title}");
        assert!(title.chars().count() <= 80 && !title.contains('\n'));
        // The step is over: the same row says done, and there is no second notice.
        st.db.create_turn("bg-turn-2", "bg-quiet").unwrap();
        after_turn(&st, "bg-quiet", "bg-turn-2").await;
        let detail = st.db.session_detail("bg-quiet").unwrap();
        let notices: Vec<&Value> = detail["messages"].as_array().unwrap().iter().filter(|message| message["meta"]["kind"] == "background_work").collect();
        assert_eq!(notices.len(), 1, "never a second notice: {notices:?}");
        assert_eq!((&notices[0]["id"], &notices[0]["meta"]["state"]), (&first["id"], &json!("done")));
    }
}
