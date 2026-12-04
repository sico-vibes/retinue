//! Orchestration (28 November 2026): lane presets, the CEO's routing block and
//! the answer a conversation remembers.
//!
//! The design is Grey's `docs/research/orchestration/`, as the owner decided on
//! 28 November: **the CEO is the orchestrator** in both window modes, so there is
//! no pin and the daemon never learns the mode. Its conversations carry a routing
//! block; a lane names either an employee (an agent id) or a coding agent + model
//! (+ effort); and the answer to "who does this part" is remembered per
//! conversation under `link.orchestrator.assignments`.
//!
//! Resolution is per lane id, newest wins: **this conversation → this project →
//! everywhere**. Each layer is the same object (`{"version":1,"lanes":[...]}`),
//! validated once in `retinue_storage::validate_lanes`, so one merge serves the
//! prompt, the Lanes menu and the refusals:
//!
//! - **everywhere**: the `orchestrator.lanes` setting.
//! - **this project**: `projects.overrides_json.lanes`, written only by
//!   `orchestrator.lanes.set {projectId}`.
//! - **this conversation**: `link.orchestrator.assignments` on the CEO's
//!   conversation, written by `session.orchestrator.assignments.set`.
//!
//! Every method here is desktop-only (`never` remotely) and every event it emits
//! is `drop`: routing is a settings-shaped act, and a phone has no Lanes menu.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use serde_json::{json, Value};

/// The settings key that holds the global lane list.
pub(crate) const LANES_SETTING: &str = "orchestrator.lanes";

/// One lane after resolution: what it is called, who or what does the work, and
/// which layer it came from (`global`, `project` or `chat`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lane {
    pub id: String,
    pub label: String,
    pub agent_id: Option<String>,
    pub runtime_id: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub source: &'static str,
}

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

fn not_found(message: &str) -> DispatchError {
    derr("not_found", message, StatusCode::NOT_FOUND)
}

fn internal(error: retinue_storage::StorageError) -> DispatchError {
    derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
}

// ---------------------------------------------------------------------------
// Reading the three layers

/// One stored layer as lanes. A layer that is absent, null or damaged reads as
/// no lanes: the merge then falls back to the layer below it.
fn lanes_of(value: &Value, source: &'static str) -> Vec<Lane> {
    let text = |lane: &Value, key: &str| lane[key].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    value["lanes"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|lane| {
        let id = text(&lane, "id")?;
        Some(Lane {
            label: text(&lane, "label").unwrap_or_else(|| id.clone()),
            agent_id: text(&lane, "agentId"),
            runtime_id: text(&lane, "runtimeId"),
            provider: text(&lane, "provider"),
            model: text(&lane, "model"),
            thinking: text(&lane, "thinking"),
            source,
            id,
        })
    }).collect()
}

/// The global list, as stored.
fn setting_lanes(st: &AppState) -> Value {
    st.db.settings().ok().and_then(|settings| settings.get(LANES_SETTING).cloned()).unwrap_or(Value::Null)
}

/// This project's override, as stored.
fn project_lanes(st: &AppState, project_id: Option<&str>) -> Value {
    project_id
        .and_then(|id| st.db.project_get(id).ok())
        .map(|project| project["overrides"]["lanes"].clone())
        .unwrap_or(Value::Null)
}

/// What this conversation remembers.
fn chat_lanes(link: &Value) -> Value {
    link["orchestrator"]["assignments"].clone()
}

/// Merge the layers, newest wins per lane id. The order is the global list's, then
/// any lane only a later layer names, so a menu keeps its rows where they were.
fn merge(layers: Vec<Vec<Lane>>) -> Vec<Lane> {
    let mut merged: Vec<Lane> = Vec::new();
    for layer in layers {
        for lane in layer {
            match merged.iter_mut().find(|existing| existing.id == lane.id) {
                Some(existing) => *existing = lane,
                None => merged.push(lane),
            }
        }
    }
    merged
}

/// The lanes one conversation routes by: chat, then project, then global.
pub(crate) fn resolved_lanes(st: &AppState, link: &Value, project_id: Option<&str>) -> Vec<Lane> {
    merge(vec![
        lanes_of(&setting_lanes(st), "global"),
        lanes_of(&project_lanes(st, project_id), "project"),
        lanes_of(&chat_lanes(link), "chat"),
    ])
}

/// The lane ids a conversation has, for a refusal that tells the model what it
/// could have said.
pub(crate) fn lane_ids(st: &AppState, link: &Value, project_id: Option<&str>) -> Vec<String> {
    resolved_lanes(st, link, project_id).into_iter().map(|lane| lane.id).collect()
}

// ---------------------------------------------------------------------------
// Usability

/// A coding agent's name as a person writes it.
fn provider_name(provider: &str) -> String {
    match provider {
        "codex" => "Codex".to_owned(),
        "claude" => "Claude".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "antigravity" => "Antigravity".to_owned(),
        "grok" => "Grok Build".to_owned(),
        "" => "A coding agent".to_owned(),
        other => {
            let mut characters = other.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => "A coding agent".to_owned(),
            }
        }
    }
}

/// What a lane runs, or why it cannot: `Ok("Codex · gpt-6-luna · high")` or
/// `Err("Codex is signed out")` in a plain sentence. `runtimes` is whichever list
/// the caller has: the live one for the menu, the saved rows for the prompt.
fn describe(st: &AppState, lane: &Lane, runtimes: &[Value]) -> Result<String, String> {
    if let Some(id) = &lane.agent_id {
        let agent = st.db.agent_get(id).map_err(|_| "that employee is no longer on the team".to_owned())?;
        if agent["archived"] == true { return Err("that employee is no longer on the team".into()); }
        return Ok(format!("{} (employee)", agent["name"].as_str().unwrap_or(&lane.label)));
    }
    let runtime_id = lane.runtime_id.as_deref().unwrap_or("");
    let row = runtimes.iter().find(|runtime| runtime["id"].as_str() == Some(runtime_id))
        .ok_or_else(|| "that coding agent is not set up on this computer".to_owned())?;
    let provider = lane.provider.as_deref().unwrap_or("");
    if row["authState"].as_str().is_some_and(|state| state == "sign_in_failed" || state.eq_ignore_ascii_case("unauthenticated")) {
        return Err(format!("{} is signed out", provider_name(provider)));
    }
    let mut text = format!("{} · {}", provider_name(provider), lane.model.as_deref().unwrap_or("its default model"));
    if let Some(effort) = &lane.thinking { text.push_str(&format!(" · {effort}")); }
    Ok(text)
}

/// Whether the model a lane names takes the effort it names, when the catalog
/// already knows the model. A model with no listed efforts takes anything.
fn effort_refusal(st: &AppState, lane: &Lane, runtime: &Value) -> Option<String> {
    let effort = lane.thinking.as_deref()?;
    let model_id = lane.model.as_deref()?;
    let catalog = crate::catalog::cached(st, runtime).map(|served| served.value).unwrap_or_else(|| json!({"models": []}));
    let model = catalog["models"].as_array()?.iter().find(|model| model["id"].as_str() == Some(model_id))?;
    let efforts: Vec<String> = model["supportedThinking"].as_array().map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
    if efforts.is_empty() || efforts.iter().any(|known| known == effort) { return None; }
    Some(format!("{model_id} takes the efforts {}, not \"{effort}\"", efforts.join(", ")))
}

// ---------------------------------------------------------------------------
// The routing block

/// The CEO's routing block (design §2.5, adapted to the owner's decision: the CEO
/// *is* the orchestrator, in both modes, so the block is part of its instructions
/// and there is no pin). The lanes come from the conversation, its project and
/// everywhere, in that order of authority; a lane that cannot run today is named
/// with why, so the model asks instead of swapping it silently.
///
/// This text is part of the instructions, so every change to it changes
/// `instruction_sha256` and each provider is told again (Codex's thread baseline,
/// Claude's stored hash): that is how a prompt edit reaches an ongoing chat.
pub(crate) fn routing_instructions(st: &AppState, link: &Value, project: Option<&Value>) -> Vec<String> {
    let project_id = project.and_then(|project| project["id"].as_str());
    let lanes = resolved_lanes(st, link, project_id);
    let mut lines = vec![
        String::new(),
        "## Routing work".to_owned(),
        "You may route parts of a task to other agents instead of doing everything yourself.".to_owned(),
        "- Before the first assignment in this conversation, look at the lanes below. If a lane covers a part, assign it without asking.".to_owned(),
        "- If no lane covers a part, ask once with ask_user: one question per part, with the models and agents that fit as choices, and \"I'll do it myself\" always offered. Then assign.".to_owned(),
        "- If the user says to do the work yourself, or names who does what, do that. Never ask again about what they already decided.".to_owned(),
        "- One task per brief, each self-contained: what to do, what not to touch, the context it cannot see, the exact commands to run, and what to report back.".to_owned(),
        "- Start a child on an employee with message_blob when a lane names an agent, and on a model with spawn_subbots when a lane names a coding agent and model. Pass the lane's id as `role` on message_blob and assign_task, and as `lane` on spawn_subbots.".to_owned(),
        "- Tell the user in one short line which lane went where, then end your turn. Do not wait, poll or sleep: each reply arrives later as a message starting with \"[Reply from <name>]\".".to_owned(),
        "- As a child, do your own work. Start no children unless your brief says to.".to_owned(),
        "- If a lane's coding agent is not signed in, say so and ask, never silently swap it.".to_owned(),
        String::new(),
    ];
    if lanes.is_empty() {
        lines.push("Lanes in this conversation: none yet. Ask the user who does each part; they can save lanes in the Lanes menu so later work needs no asking.".to_owned());
    } else {
        // One small read, and only when a lane names a coding agent: the saved
        // rows say whether it is set up here and whether it is signed out.
        let runtimes = st.db.runtimes().unwrap_or_default();
        lines.push("Lanes in this conversation:".to_owned());
        for lane in &lanes {
            lines.push(match describe(st, lane, &runtimes) {
                Ok(text) => format!("- {} → {text}", lane.id),
                Err(reason) => format!("- {} → unavailable ({reason}); ask the user", lane.id),
            });
        }
        lines.push("- everything else → no lane; ask the user.".to_owned());
    }
    lines
}

// ---------------------------------------------------------------------------
// The role a tool call names

/// The lane id a tool call named, if any. Shape only: whether the owner configured
/// that lane is the CEO's business, and a well-formed id it made up is still worth
/// recording. The refusal lists this conversation's lanes so the model can correct
/// itself in the same turn.
pub(crate) fn role_arg(args: &Value, key: &str, lanes: &[String]) -> Result<Option<String>, String> {
    let Some(value) = args.get(key).filter(|value| !value.is_null()) else { return Ok(None) };
    let text = value.as_str().ok_or_else(|| format!("{key} must be a lane id, such as \"backend\"."))?.trim();
    if text.is_empty() { return Ok(None); }
    if !retinue_storage::valid_lane_id(text) {
        let known = if lanes.is_empty() { "none yet; the user sets them in the Lanes menu".to_owned() } else { lanes.join(", ") };
        return Err(format!("{key} must be a lane id: lower-case letters, digits and hyphens, up to 40 characters. Lanes in this conversation: {known}."));
    }
    Ok(Some(text.to_owned()))
}

// ---------------------------------------------------------------------------
// RPCs

fn lanes_body(p: &Value) -> Result<Value, DispatchError> {
    // `null` (or nothing) clears the layer; anything else must be a lane list.
    let lanes = match p.get("lanes") {
        None | Some(Value::Null) => json!({"version": 1, "lanes": []}),
        Some(value) => retinue_storage::validate_lanes(value).map_err(|_| invalid(
            "A lane list is {\"version\":1,\"lanes\":[{id, label, agentId | runtimeId, provider, model, thinking}]}: at most 20 lanes, ids of lower-case letters, digits and hyphens, a label of 1 to 60 characters, and each lane either an employee or a coding agent with a model.",
        ))?,
    };
    Ok(lanes)
}

/// Every lane in `lanes` must be runnable: a bot that exists, a coding agent that
/// is set up here, and an effort that model takes when the catalog knows it. A
/// refusal names the lane, so the menu shows the daemon's sentence on that row.
async fn check_lanes(st: &AppState, lanes: &Value) -> Result<(), DispatchError> {
    let runtimes = st.runtimes.read().await.clone();
    for lane in lanes["lanes"].as_array().cloned().unwrap_or_default() {
        let id = lane["id"].as_str().unwrap_or("");
        if let Some(agent) = lane["agentId"].as_str() {
            match st.db.agent_get(agent) {
                Ok(row) if row["archived"] != true => {}
                _ => return Err(invalid(&format!("\"{id}\" names a bot that is not on the team. Pick an employee from the list."))),
            }
            continue;
        }
        let runtime_id = lane["runtimeId"].as_str().unwrap_or("");
        let Some(runtime) = runtimes.iter().find(|runtime| runtime["id"].as_str() == Some(runtime_id)) else {
            return Err(invalid(&format!("\"{id}\" names a coding agent that is not set up on this computer. Connect it in Settings › Coding agents, or pick another.")));
        };
        let model = Lane {
            id: id.to_owned(),
            label: id.to_owned(),
            agent_id: None,
            runtime_id: Some(runtime_id.to_owned()),
            provider: lane["provider"].as_str().map(str::to_owned),
            model: lane["model"].as_str().map(str::to_owned),
            thinking: lane["thinking"].as_str().map(str::to_owned),
            source: "global",
        };
        if let Some(reason) = effort_refusal(st, &model, runtime) {
            return Err(invalid(&format!("\"{id}\": {reason}. Pick one of those.")));
        }
    }
    Ok(())
}

/// The resolved lanes as the Lanes menu reads them: what each runs, where it came
/// from, and why a row cannot be used today.
async fn lanes_view(st: &AppState, link: &Value, project_id: Option<&str>) -> Value {
    let runtimes = st.runtimes.read().await.clone();
    let rows: Vec<Value> = resolved_lanes(st, link, project_id).into_iter().map(|lane| {
        let described = describe(st, &lane, &runtimes);
        let (usable, text, reason) = match &described {
            Ok(text) => (true, Some(text.clone()), Value::Null),
            Err(reason) => (false, None, json!(reason)),
        };
        json!({
            "id": lane.id, "label": lane.label, "source": lane.source, "usable": usable,
            "described": text, "unusableReason": reason,
            "agentId": lane.agent_id, "runtimeId": lane.runtime_id, "provider": lane.provider,
            "model": lane.model, "thinking": lane.thinking,
        })
    }).collect();
    let source = rows.iter().find(|row| row["source"] == "chat").map(|_| "chat")
        .or_else(|| rows.iter().find(|row| row["source"] == "project").map(|_| "project"))
        .unwrap_or("global");
    json!({"lanes": rows, "source": source})
}

/// One scope from the request: a conversation (which also names its project) or a
/// project id. Neither means the global list only.
fn scope(st: &AppState, p: &Value) -> Result<(Value, Option<String>), DispatchError> {
    if let Some(session_id) = p["sessionId"].as_str().filter(|id| !id.is_empty()) {
        let session = st.db.session_detail(session_id).map_err(|_| not_found("Conversation not found."))?;
        let project = session["projectId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
        return Ok((session["link"].clone(), project));
    }
    if let Some(project_id) = p["projectId"].as_str().filter(|id| !id.is_empty()) {
        if st.db.project_get(project_id).is_err() { return Err(not_found("Project not found.")); }
        return Ok((Value::Null, Some(project_id.to_owned())));
    }
    Ok((Value::Null, None))
}

pub(crate) async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "orchestrator.lanes.get" => {
            let (link, project_id) = scope(st, p)?;
            Ok(lanes_view(st, &link, project_id.as_deref()).await)
        }
        "orchestrator.lanes.set" => {
            let lanes = lanes_body(p)?;
            check_lanes(st, &lanes).await?;
            match p["projectId"].as_str().filter(|id| !id.is_empty()) {
                Some(project_id) => {
                    let empty = lanes["lanes"].as_array().is_none_or(|rows| rows.is_empty());
                    let (_, events) = st.db.project_set_lanes(project_id, if empty { None } else { Some(&lanes) })
                        .map_err(|error| match error { retinue_storage::StorageError::AgentNotFound => not_found("Project not found."), other => internal(other) })?;
                    st.broadcast_persisted(events);
                    st.emit("orchestrator.lanes.changed", json!({"source": "project", "projectId": project_id})).await;
                }
                None => {
                    let events = st.db.set_setting(LANES_SETTING, &lanes).map_err(internal)?;
                    st.broadcast_persisted(events);
                    st.emit("orchestrator.lanes.changed", json!({"source": "global"})).await;
                }
            }
            let link = p["sessionId"].as_str().filter(|id| !id.is_empty())
                .and_then(|id| st.db.session_detail(id).ok())
                .map(|session| session["link"].clone())
                .unwrap_or(Value::Null);
            Ok(lanes_view(st, &link, p["projectId"].as_str()).await)
        }
        "session.orchestrator.assignments.set" => assignments_set(st, p).await,
        other => Err(derr("not_found", &format!("unknown orchestration method {other}"), StatusCode::NOT_FOUND)),
    }
}

/// `session.orchestrator.assignments.set {sessionId, lanes}`: the answer this
/// conversation remembers ("Ada does the backend"), held on its own `link` so it
/// dies with the conversation and never travels in a backup. Only the CEO routes,
/// in both window modes, so only its conversations carry it.
async fn assignments_set(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("sessionId is required"))?;
    let session = st.db.session_detail(session_id).map_err(|_| not_found("Conversation not found."))?;
    if session["link"]["kind"] == "side" {
        return Err(invalid("A side conversation does not route work: only the CEO's own conversation remembers who does what."));
    }
    if session["archived"] == true { return Err(invalid("This conversation is archived.")); }
    let agent_id = session["agentId"].as_str().unwrap_or("");
    let is_ceo = st.db.agent_get(agent_id).map(|agent| agent["systemRole"].as_str() == Some("manager")).unwrap_or(false);
    if !is_ceo {
        return Err(invalid(&format!("Only the CEO's conversations route work between lanes. Assign the work to {} directly instead.", crate::team::entity_noun(false))));
    }
    let lanes = lanes_body(p)?;
    check_lanes(st, &lanes).await?;
    let mut link = session["link"].clone();
    if lanes["lanes"].as_array().is_none_or(|rows| rows.is_empty()) {
        if let Some(object) = link["orchestrator"].as_object_mut() { object.remove("assignments"); }
    } else {
        // `link.orchestrator` also holds nothing else today; keeping it an object
        // means a later key (the design's `lanesSource`) can sit beside it.
        if !link["orchestrator"].is_object() { link["orchestrator"] = json!({}); }
        link["orchestrator"]["assignments"] = lanes;
    }
    st.db.set_session_link(session_id, &link).map_err(internal)?;
    if let Ok(summary) = st.db.session_event_summary(session_id) { st.emit("session.changed", summary).await; }
    st.emit("orchestrator.lanes.changed", json!({"source": "chat", "sessionId": session_id})).await;
    Ok(lanes_view(st, &link, session["projectId"].as_str()).await)
}
