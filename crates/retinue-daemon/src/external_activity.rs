//! What agents changed, and the owner's pause (22 December 2026).
//!
//! Three things, all for the window's "Agents you can see":
//!
//! - `external.activity {limit}`: the newest outside calls from the usage log:
//!   time, client, action, outcome and duration. That is all that is stored.
//! - The live event `external.activity.added`, one for each change an outside
//!   client or an employee's own tool made: the same row, plus who, the thing
//!   changed, a fixed sentence and, where a safe reverse exists, `undo`. The
//!   extras are only in the live event. The stored marker
//!   (`external.activity.recorded`) carries the row's id and nothing else, so an
//!   old name inside an `undo` is never written to the log.
//! - `external.setPaused`: while it is on, a call from outside that would change
//!   something is refused and a read still works. Nothing already running stops.
//!
//! No sentence holds a message, a parameter, a path or a title. The one value an
//! event may carry is the previous name or setting inside `undo`, because the
//! reverse needs it; one that looks like a credential is left out, and then so
//! is the undo.

use super::*;
use crate::router::{DispatchCaller, DispatchOrigin};

/// The stored pause. Under `mcp.external.`, so `settings.set` refuses it for
/// everyone and the agents' setting guard refuses it again; a backup never
/// carries it.
pub const PAUSED: &str = "mcp.external.paused";
/// How many rows `external.activity` returns without a limit, and at most.
const ACTIVITY_DEFAULT: u64 = 50;
const ACTIVITY_MAX: u64 = 200;
/// The longest previous value an `undo` carries.
const UNDO_VALUE_CHARS: usize = 200;

pub(crate) const PAUSED_SENTENCE: &str = "Paused by the owner in Retinue. Reading still works; nothing can be started or changed until the owner resumes agents.";

/// Whether the owner paused the agents that act from outside.
pub(crate) fn paused(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings[PAUSED] == true)
}

/// The refusal a paused change meets. The sentence is the same everywhere.
pub(crate) fn pause_refusal(action: &str) -> crate::refusals::Refusal {
    crate::refusals::Refusal::new(action, "paused_by_owner", "external_activity.rs (pause)", "Tell the owner what you were about to do and why, and wait: only they can resume agents, in the Retinue window.")
}

/// `external.setPaused {paused}`: the window's own switch. It is refused for
/// every caller that is not the owner at this computer's window (the desktop
/// app, or Retinue Web, which is the same window in a browser): an outside
/// client, an employee's tool and a paired device never reach the write, even if
/// a register row were wrong.
pub(crate) async fn set_paused(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let at_the_window = matches!(crate::router::current_dispatch_origin(), DispatchOrigin::Desktop | DispatchOrigin::Web);
    if !at_the_window || crate::router::current_caller() != DispatchCaller::Owner {
        return Err(derr("forbidden", "Only the owner can pause or resume agents, in the Retinue window.", StatusCode::FORBIDDEN));
    }
    let on = p["paused"].as_bool().ok_or_else(|| derr("invalid_argument", "paused must be true or false", StatusCode::BAD_REQUEST))?;
    store(st, PAUSED, json!(on))?;
    announce(st).await;
    Ok(status(st))
}

/// `external.activity {limit}`: newest first.
pub(crate) fn list(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let limit = match p.get("limit") {
        None | Some(Value::Null) => ACTIVITY_DEFAULT,
        Some(value) => value.as_u64().filter(|limit| (1..=ACTIVITY_MAX).contains(limit)).ok_or_else(|| derr("invalid_argument", "limit must be between 1 and 200", StatusCode::BAD_REQUEST))?,
    };
    let entries = st.db.mcp_activity(limit as usize).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    Ok(json!({"entries": entries}))
}

/// Who made a change.
pub(crate) enum Who<'a> {
    /// An outside client, by the name it gave.
    Client(String),
    /// An employee's own tool, from one conversation.
    Employee { session_id: &'a str },
}

/// The stored row a live event repeats.
pub(crate) struct Row {
    pub id: i64,
    pub at: String,
    pub duration: Duration,
}

/// The ids of the thing a call changed, from its parameters and its answer.
/// Only ids, and only under the names the app's own methods use.
fn target(action: &str, params: &Value, answer: &Value) -> Value {
    // These answer with the new row itself, so its `id` is the thing made.
    let made = |wanted: &str| (action == wanted).then(|| answer["id"].as_str().map(str::to_owned)).flatten();
    let pick = |from: &[(&Value, &str)]| from.iter().find_map(|(value, key)| value.get(*key).and_then(Value::as_str).filter(|id| !id.is_empty() && id.len() <= 80).map(str::to_owned));
    let only = params["ids"].as_array().filter(|ids| ids.len() == 1).map(|ids| ids[0].clone()).unwrap_or(Value::Null);
    let mut out = json!({});
    for (name, id) in [
        ("sessionId", pick(&[(params, "sessionId"), (answer, "sessionId"), (answer, "conversationId"), (&answer["session"], "id"), (&answer["run"], "sessionId")]).or_else(|| only.as_str().map(str::to_owned)).or_else(|| made("session.new"))),
        ("taskId", pick(&[(params, "taskId"), (&answer["task"], "id")])),
        ("agentId", pick(&[(params, "agentId"), (params, "botId"), (params, "employeeId"), (answer, "agentId"), (answer, "employeeId"), (&answer["agent"], "id"), (&answer["employee"], "id")]).or_else(|| made("create_employee"))),
        ("projectId", pick(&[(params, "projectId"), (&answer["project"], "id")])),
        ("groupId", pick(&[(params, "groupId"), (&answer["group"], "id")])),
        ("scheduleId", pick(&[(&answer["automation"], "id"), (&answer["schedule"], "id")])),
    ] {
        if let Some(id) = id { out[name] = json!(id); }
    }
    out
}

/// Announces a successful call of an outside client that changed something. A
/// call that only asked the owner, or that found nothing to do, is not a change.
pub(crate) async fn note(st: &AppState, client: String, action: &str, params: &Value, answer: &Value, undo: Option<Value>, row: Option<Row>) {
    let Some(row) = row else { return };
    if answer["status"].as_str().is_some_and(|status| status.starts_with("pending")) { return; }
    if action == "continue_when_done" && answer["started"] != true && answer["queued"] != true { return; }
    let ids = target(action, params, answer);
    let summary = sentence(st, action, params, &ids);
    announce_change(st, Who::Client(client), action, summary, false, ids, undo, row).await;
}

/// Announces one change. A read never comes here, and neither does a call that
/// was refused, failed, or only asked the owner (its card says so already).
#[allow(clippy::too_many_arguments)]
async fn announce_change(st: &AppState, who: Who<'_>, action: &str, summary: String, proposal: bool, ids: Value, undo: Option<Value>, row: Row) {
    let (name, who, home) = match who {
        Who::Client(client) => (client.clone(), json!({"kind": "client", "name": client}), None),
        Who::Employee { session_id } => {
            let agent = bot_id_of(st, session_id);
            let name = agent.as_deref().and_then(|id| bot_name(st, id)).unwrap_or_else(|| "An employee".to_owned());
            (name.clone(), json!({"kind": "employee", "name": name, "agentId": agent}), Some(session_id.to_owned()))
        }
    };
    let mut payload = json!({
        "id": row.id, "at": row.at, "client": name, "action": action, "outcome": "ok", "durationMs": row.duration.as_millis() as u64,
        "who": who, "summary": summary, "target": ids,
    });
    // Where the employee was working when it made the change.
    if let Some(home) = home { payload["fromSessionId"] = json!(home); }
    if proposal { payload["proposal"] = json!(true); }
    if let Some(undo) = undo { payload["undo"] = undo; }
    st.emit_live("external.activity.recorded", json!({"id": row.id}), "external.activity.added", payload).await;
}

// ---------------------------------------------------------------------------
// Undo

/// A short previous value an undo may carry: never one that looks like a
/// credential, and never a long one.
fn safe_text(value: &Value) -> Option<Value> {
    let text = value.as_str().filter(|text| !text.is_empty() && text.chars().count() <= UNDO_VALUE_CHARS)?;
    (!retinue_security::contains_secret_marker(text) && !crate::setting_catalog::looks_like_credential(value)).then(|| value.clone())
}

/// The call that takes `action` back, worked out before it runs, or None when
/// Retinue has no safe one. Each is an ordinary method the window already uses.
/// A call that would change nothing has nothing to undo.
///
/// Left out on purpose: a permanent deletion, a message or a started turn, a
/// change of several fields at once (its reverse could overwrite a later edit
/// elsewhere), and a setting that had no stored value (a default cannot be
/// stored back as "unset").
pub(crate) fn undo_of(st: &AppState, action: &str, params: &Value) -> Option<Value> {
    let call = |method: &str, params: Value| Some(json!({"method": method, "params": params}));
    let only_name = |id: &str| params.as_object().is_some_and(|object| object.len() == 2 && object.contains_key(id) && object.contains_key("name"));
    match action {
        "session.rename" => {
            let id = params["sessionId"].as_str()?;
            let title = safe_text(&st.db.session_brief(id).ok()?["title"])?;
            if title.as_str().map(str::trim) == params["title"].as_str().map(str::trim) { return None; }
            call(action, json!({"sessionId": id, "title": title}))
        }
        "session.archive" => {
            let (id, archived) = (params["sessionId"].as_str()?, params["archived"].as_bool()?);
            if (st.db.session_brief(id).ok()?["archived"] == true) == archived { return None; }
            call(action, json!({"sessionId": id, "archived": !archived}))
        }
        "session.settle" => {
            let choice = params["choice"].as_str()?;
            let back = if choice == "settled" { "active" } else { "settled" };
            let now = Utc::now();
            // Only the conversations this call really moves go back.
            let ids: Vec<&str> = params["ids"].as_array()?.iter().filter_map(Value::as_str).filter(|id| {
                st.db.session_brief(id).is_ok_and(|mut brief| { crate::settled::apply(&mut brief, now); (brief["settled"] == true) != (choice == "settled") })
            }).collect();
            if ids.is_empty() { return None; }
            call(action, json!({"ids": ids, "choice": back}))
        }
        "session.snooze" => {
            let (id, snoozed) = (params["sessionId"].as_str()?, params["snoozed"].as_bool()?);
            call(action, json!({"sessionId": id, "snoozed": !snoozed}))
        }
        "agent.delete" | "agent.restore" => {
            let id = params["agentId"].as_str()?;
            let archived = st.db.agent_get(id).ok()?["archived"] == true;
            if archived == (action == "agent.delete") { return None; }
            call(if action == "agent.delete" { "agent.restore" } else { "agent.delete" }, json!({"agentId": id}))
        }
        "agent.lock.set" => {
            let (id, locked) = (params["agentId"].as_str()?, params["locked"].as_bool()?);
            if crate::bot_is_locked(&st.db.agent_get(id).ok()?) == locked { return None; }
            call(action, json!({"agentId": id, "locked": !locked}))
        }
        // The friendly tool names its employee `botId`; the reverse is the method's.
        "agent.update" | "update_employee" => {
            let key = if action == "agent.update" { "agentId" } else { "botId" };
            if !only_name(key) { return None; }
            let id = params[key].as_str()?;
            call("agent.update", json!({"agentId": id, "name": safe_text(&st.db.agent_get(id).ok()?["name"])?}))
        }
        "project.update" => {
            if !only_name("projectId") { return None; }
            let id = params["projectId"].as_str()?;
            call(action, json!({"projectId": id, "name": safe_text(&st.db.project_get(id).ok()?["name"])?}))
        }
        "project.release" => {
            let (project, agent) = (params["projectId"].as_str()?, params["agentId"].as_str()?);
            call("project.hire", json!({"projectId": project, "agentId": agent}))
        }
        "group.rename" | "rename_group" => {
            let id = params["groupId"].as_str()?;
            call("group.rename", json!({"groupId": id, "name": safe_text(&st.db.group_get(id).ok()?["name"])?}))
        }
        "automation.pause" => {
            let id = params["id"].as_str()?;
            if st.db.automation_get(id).ok()?["enabled"] != true { return None; }
            call("automation.resume", json!({"id": id}))
        }
        "automation.resume" => {
            let id = params["id"].as_str()?;
            if st.db.automation_get(id).ok()?["enabled"] == true { return None; }
            call("automation.pause", json!({"id": id}))
        }
        "memory.delete" => call("memory.restore", json!({"id": params["id"].as_str()?})),
        "settings.set" => {
            let key = params["key"].as_str()?;
            if crate::setting_catalog::guard(key).is_some() || crate::setting_catalog::specs().iter().all(|spec| spec.key != key) { return None; }
            let previous = st.db.settings().ok()?.get(key).cloned()?;
            let previous = match previous { Value::Bool(_) | Value::Number(_) => previous, other => safe_text(&other)? };
            if previous == params["value"] { return None; }
            call(action, json!({"key": key, "value": previous}))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Sentences

/// The employee a change is about, for its sentence.
fn employee(st: &AppState, ids: &Value) -> String {
    ids["agentId"].as_str().and_then(|id| bot_name(st, id)).or_else(|| ids["sessionId"].as_str().and_then(|id| session_bot(st, id))).unwrap_or_else(|| "an employee".to_owned())
}

/// What one outside change did, in a fixed sentence with at most an employee's
/// name in it. An action with no sentence of its own uses its register purpose.
pub(crate) fn sentence(st: &AppState, action: &str, params: &Value, ids: &Value) -> String {
    let who = || employee(st, ids);
    let flag = |key: &str| params[key] == true;
    match action {
        "send_message" | "session.prompt" | "session.queue.add" => format!("Sent a message to {}.", who()),
        "fan_out" | "fanout.start" => "Sent one message to several employees.".into(),
        "steer" | "session.steer" => format!("Gave {} new guidance.", who()),
        "stop_turn" | "session.cancel" => format!("Stopped {}.", who()),
        "continue_when_done" => format!("Asked {} to carry on.", who()),
        "session.rename" => "Renamed a conversation.".into(),
        "session.archive" if flag("archived") => "Archived a conversation.".into(),
        "session.archive" => "Brought back a conversation.".into(),
        "session.settle" if params["choice"] == "settled" => "Settled a conversation.".into(),
        "session.settle" => "Moved a conversation back to active.".into(),
        "session.snooze" if flag("snoozed") => "Snoozed a conversation.".into(),
        "session.snooze" => "Woke a conversation.".into(),
        "session.model.update" => format!("Changed the model settings of a conversation with {}.", who()),
        "session.permissions.set" => format!("Changed what {} may do without asking in a conversation.", who()),
        "session.new" | "agent.conversation.create" => format!("Started a conversation with {}.", who()),
        "create_employee" | "agent.create" => format!("Created {}.", who()),
        "hire_employee" | "project.hire" => format!("Hired {}.", who()),
        "project.release" => format!("Took {} off a project.", who()),
        "update_employee" | "agent.update" | "agent.team.update" => format!("Changed {}'s settings.", who()),
        "agent.delete" => format!("Archived {}.", who()),
        "agent.restore" => format!("Brought back {}.", who()),
        "agent.lock.set" if flag("locked") => format!("Locked {}'s settings.", who()),
        "agent.lock.set" => format!("Unlocked {}'s settings.", who()),
        "add_task" | "task.create" => "Added a task.".into(),
        "task.dispatch" => "Gave a task to an employee.".into(),
        "task.update" => "Edited a task.".into(),
        "task.cancel" => "Cancelled a task.".into(),
        "task.stop" => "Stopped a task.".into(),
        "task.review" => "Reviewed a task.".into(),
        "add_schedule" | "automation.create" => "Added a schedule.".into(),
        "automation.update" => "Edited a schedule.".into(),
        "automation.pause" => "Paused a schedule.".into(),
        "automation.resume" => "Resumed a schedule.".into(),
        "automation.delete" => "Deleted a schedule.".into(),
        "automation.run_now" => "Ran a schedule now.".into(),
        "project.create" => "Added a project.".into(),
        "project.update" => "Changed a project's settings.".into(),
        "send_to_group" | "group.send" => "Posted in a group.".into(),
        "group.reaction.set" => "Reacted to a group message.".into(),
        "create_group" | "group.create" => "Created a group.".into(),
        "add_group_member" | "group.members.add" => format!("Added {} to a group.", who()),
        "remove_group_member" | "group.members.remove" => format!("Took {} out of a group.", who()),
        "set_group_lead" | "group.setLead" => format!("Made {} lead a group.", who()),
        "rename_group" | "group.rename" => "Renamed a group.".into(),
        "archive_group" | "group.archive" => "Archived a group.".into(),
        "answer_approval" | "permission.reply" => "Answered an approval.".into(),
        "memory.create" => "Added a memory.".into(),
        "memory.update" => "Edited a memory.".into(),
        "memory.delete" => "Deleted a memory.".into(),
        "memory.restore" => "Restored a memory.".into(),
        "settings.set" => match params["key"].as_str().and_then(|key| crate::setting_catalog::specs().iter().find(|spec| spec.key == key)) {
            Some(spec) => format!("Changed a setting on the {} page.", spec.page),
            None => "Changed a setting.".into(),
        },
        "start_on_machine" | "message_on_machine" | "steer_on_machine" | "stop_on_machine" | "answer_machine_approval" | "machine_add_project" | "machine_clone" => "Did something on a linked computer.".into(),
        other => crate::agent_actions::listed().iter().find(|row| row.method == other).map_or_else(|| "Changed something in Retinue.".to_owned(), |row| row.why.to_owned()),
    }
}

/// The employees' own tools that change something, what each did, and whether
/// it may post a card for the owner instead of doing it (the CEO's changes, which
/// apply at once under Full access, and a locked preference). A tool not named here is a read, or the employee's
/// own status (its to-do list, its working note), which is not a change to
/// Retinue.
const TEAM_CHANGES: &[(&str, &str, bool)] = &[
    ("message_blob", "Sent a message to a colleague.", false),
    ("spawn_subbots", "Started helpers for this work.", false),
    ("send_to_group", "Posted in a group.", false),
    ("schedule_task", "Proposed a schedule.", false),
    ("check_back", "Planned to check back later.", false),
    ("memory_write", "Added a memory.", false),
    ("memory_update", "Edited a memory.", false),
    ("memory_forget", "Deleted a memory.", false),
    ("save_skill", "Wrote a skill for your review.", false),
    ("patch_skill", "Edited a skill for your review.", false),
    ("create_task", "Added a task.", false),
    ("update_blob", "Changed an employee's settings.", true),
    ("update_project", "Changed a project's settings.", true),
    ("open_conversation", "Opened a conversation.", true),
    ("start_conversation", "Started a conversation.", true),
    ("propose_project", "Added a project.", true),
    ("propose_bot", "Added an employee.", true),
    ("propose_hires", "Hired for a project.", true),
    ("assign_task", "Gave a task to an employee.", true),
    ("set_conversation_permission", "Changed what an employee may do without asking.", true),
    ("remember_about_user", "Noted something about how you work.", true),
    ("forget_about_user", "Forgot something about how you work.", true),
    ("update_playbook", "Edited the CEO's playbook.", true),
    ("create_group", "Created a group.", true),
    ("add_group_member", "Added someone to a group.", true),
    ("remove_group_member", "Took someone out of a group.", true),
    ("set_group_lead", "Changed who leads a group.", true),
    ("rename_group", "Renamed a group.", true),
    ("archive_group", "Archived a group.", true),
];

#[cfg(test)]
pub(crate) fn team_changes() -> Vec<&'static str> {
    TEAM_CHANGES.iter().map(|(name, _, _)| *name).collect()
}

/// The live event for one successful call of an employee's own tool, when that
/// tool changes something. No undo: these tools answer in prose, so the daemon
/// does not know for certain which row to take back.
pub(crate) async fn note_team_change(st: &AppState, tool: &str, session_id: &str, reply: &str, row: Option<Row>) {
    let Some(row) = row else { return };
    let Some((name, summary, asks)) = TEAM_CHANGES.iter().find(|(name, _, _)| *name == tool) else { return };
    // The tool's own answer names the card it posted; under Full access it did
    // the thing and names none.
    let proposal = *asks && (reply.contains("(proposal ") || reply.contains("Waiting for the user's approval"));
    let summary = if proposal { format!("Asked you first: {}{}", summary[..1].to_lowercase(), &summary[1..]) } else { (*summary).to_owned() };
    announce_change(st, Who::Employee { session_id }, name, summary, proposal, json!({}), None, row).await;
}
