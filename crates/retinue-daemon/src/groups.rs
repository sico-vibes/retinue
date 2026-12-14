//! Groups (14 December 2026): owner-owned channels of AI employees.
//!
//! A group is its own record with one fixed project, a roster and a thread
//! (`group_messages`). Each member's work runs in its own ordinary conversation,
//! linked with `link.kind = "group"` and stamped with the group's project, so it
//! keeps the existing queue, limits, approvals, usage, Stop and task copies; only
//! the member's final reply is posted back to the thread.
//!
//! Routing: `@Name` wakes only the members named, `@everyone` wakes every member
//! once (at most four at a time; the rest queue in roster order), and a message
//! with no mention goes to the lead. An unknown name is answered with a system
//! message and never guessed at. A member's reply is written to the thread only:
//! it never wakes another member.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use retinue_storage::StorageError;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex as StdMutex;
use tokio::sync::Mutex;
use uuid::Uuid;

/// The most member turns one group runs at a time; the rest wait in order.
pub(crate) const GROUP_WAVE_LIMIT: usize = 4;
/// The most messages one member turn is sent from the thread.
pub(crate) const GROUP_WINDOW_MESSAGES: usize = 12;
/// The most characters kept from each message in that window.
pub(crate) const GROUP_WINDOW_MESSAGE_CHARS: usize = 4_000;
/// Longest message an owner may send into a group.
const MAX_TEXT_CHARS: usize = 100_000;
/// Longest reply copied from a member conversation into the thread; the full
/// reply stays in the member's own conversation.
const MAX_REPLY_CHARS: usize = 64_000;
const MAX_GROUP_NAME_CHARS: usize = 80;
const MAX_MEMBERS: usize = 50;

/// Per-daemon group scheduler state. The queued prompts themselves live in the
/// durable team queue (`team_queue`); this only remembers each `@everyone`
/// wave's order, one queue per group.
#[derive(Default)]
pub struct Groups {
    waves: StdMutex<HashMap<String, VecDeque<WaveItem>>>,
    drain: Mutex<()>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WaveItem {
    session_id: String,
    trigger_id: String,
}

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

fn storage_error(error: StorageError) -> DispatchError {
    use StorageError::*;
    match error {
        AgentNotFound => derr("not_found", "That group no longer exists.", StatusCode::NOT_FOUND),
        AgentConflict => derr("conflict", "That change conflicts with an existing group.", StatusCode::CONFLICT),
        MessageCursorNotFound => invalid("That message is not in this group."),
        InvalidAgent => invalid("The group request is invalid."),
        other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
    }
}

fn required_id<'a>(p: &'a Value, key: &str) -> Result<&'a str, DispatchError> {
    p[key]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 128)
        .ok_or_else(|| invalid(&format!("{key} is required.")))
}

fn valid_group_name(value: Option<&Value>) -> Result<String, DispatchError> {
    let raw = value.and_then(Value::as_str).ok_or_else(|| invalid("The group name must be 1 to 80 characters."))?;
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > MAX_GROUP_NAME_CHARS || name.contains('\0') {
        return Err(invalid("The group name must be 1 to 80 characters."));
    }
    Ok(name.to_owned())
}

fn optional_preset(value: Option<&Value>) -> Result<Option<String>, DispatchError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let preset = raw.trim();
            if preset.is_empty() {
                return Ok(None);
            }
            if preset.len() > 40 || !preset.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
                return Err(invalid("preset must be a short lowercase id."));
            }
            Ok(Some(preset.to_owned()))
        }
        Some(_) => Err(invalid("preset must be a short lowercase id.")),
    }
}

fn member_ids(value: &Value) -> Result<Vec<String>, DispatchError> {
    let items = value.as_array().ok_or_else(|| invalid("memberIds must be a list of employee ids."))?;
    if items.len() > MAX_MEMBERS {
        return Err(invalid("A group can have at most 50 members."));
    }
    let mut ids: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let id = item.as_str().filter(|id| !id.is_empty() && id.len() <= 128).ok_or_else(|| invalid("memberIds must be a list of employee ids."))?;
        if !ids.iter().any(|known| known == id) {
            ids.push(id.to_owned());
        }
    }
    Ok(ids)
}

async fn emit_changed(st: &AppState, group_id: &str, action: &str) {
    st.emit("group.changed", json!({"groupId": group_id, "action": action})).await;
}

async fn emit_message(st: &AppState, message: &Value) {
    // Content-free: the text stays in the thread and is read through group.messages.
    st.emit(
        "group.message",
        json!({
            "groupId": message["groupId"],
            "messageId": message["id"],
            "authorKind": message["authorKind"],
            "agentId": message["agentId"],
            "createdAt": message["createdAt"],
        }),
    )
    .await;
}

async fn add_system_message(st: &AppState, group_id: &str, text: &str) -> Option<Value> {
    match st.db.group_message_add(group_id, "system", None, text, &json!([]), None, None) {
        Ok(message) => {
            emit_message(st, &message).await;
            Some(message)
        }
        Err(_) => None,
    }
}

fn agent_label(agent: &Value) -> String {
    agent["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("A member").to_owned()
}

fn base_group_view(group: &Value) -> Value {
    let mut members = Vec::new();
    for member in group["members"].as_array().cloned().unwrap_or_default() {
        members.push(json!({
            "agentId": member["agentId"],
            "name": member["name"],
            "role": member["role"],
            "archived": member["archived"],
            "lead": member["lead"],
            "addedAt": member["addedAt"],
        }));
    }
    json!({
        "id": group["id"], "name": group["name"], "projectId": group["projectId"], "projectName": group["projectName"],
        "leadAgentId": group["leadAgentId"], "preset": group["preset"], "archived": group["archived"],
        "createdAt": group["createdAt"], "members": members,
    })
}

/// `group.get`'s view: the group plus each member's own group conversation and
/// its live state (or `idle` before they were first woken, `queued` while a turn waits).
async fn group_detail_view(st: &AppState, group: &Value) -> Result<Value, DispatchError> {
    let mut view = base_group_view(group);
    let group_id = group["id"].as_str().unwrap_or("");
    let mut members = Vec::new();
    for member in view["members"].as_array().cloned().unwrap_or_default() {
        let agent_id = member["agentId"].as_str().unwrap_or("");
        let (conversation_id, state) = match st.db.group_member_session(group_id, agent_id).map_err(storage_error)? {
            Some(session) => {
                let id = session["id"].as_str().unwrap_or("").to_owned();
                let queued = st.team.has_queued_group_turn(&id).await;
                let state = if queued && !crate::team::session_busy(st, &id).await {
                    "queued".to_owned()
                } else {
                    session["state"].as_str().unwrap_or("idle").to_owned()
                };
                (Some(id), state)
            }
            None => (None, "idle".to_owned()),
        };
        let mut entry = member;
        entry["conversationId"] = json!(conversation_id);
        entry["state"] = json!(state);
        members.push(entry);
    }
    view["members"] = json!(members);
    Ok(view)
}

async fn load_group(st: &AppState, group_id: &str) -> Result<Value, DispatchError> {
    st.db.group_get(group_id).map_err(storage_error)
}

fn ensure_open(group: &Value) -> Result<(), DispatchError> {
    if group["archived"] == true {
        return Err(derr("conflict", "This group is archived.", StatusCode::CONFLICT));
    }
    Ok(())
}

fn group_project_folder(st: &AppState, group: &Value) -> Result<(Value, PathBuf), DispatchError> {
    let project_id = group["projectId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("conflict", "This group's project no longer exists.", StatusCode::CONFLICT))?;
    let project = st.db.project_get(project_id).map_err(|_| derr("conflict", "This group's project no longer exists.", StatusCode::CONFLICT))?;
    let folder = project["path"].as_str().map(PathBuf::from).filter(|path| path.is_dir()).ok_or_else(|| derr("conflict", "This group's project folder is missing on this computer.", StatusCode::CONFLICT))?;
    Ok((project, folder))
}

#[derive(Clone, Debug)]
pub(crate) struct MemberInfo {
    pub(crate) agent_id: String,
    pub(crate) name: String,
    pub(crate) archived: bool,
}

fn members_of(group: &Value) -> Vec<MemberInfo> {
    group["members"]
        .as_array()
        .map(|members| {
            members
                .iter()
                .map(|member| MemberInfo {
                    agent_id: member["agentId"].as_str().unwrap_or("").to_owned(),
                    name: member["name"].as_str().unwrap_or("").to_owned(),
                    archived: member["archived"] == true,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Default, Debug)]
pub(crate) struct ParsedMentions {
    pub(crate) everyone: bool,
    /// Member ids named, in mention order, deduplicated.
    pub(crate) agents: Vec<String>,
    /// Tokens that match no employee.
    pub(crate) unknown: Vec<String>,
    /// Employees who exist but are not in this group: `(agentId, name)`.
    pub(crate) strangers: Vec<(String, String)>,
}

fn starts_with_ignore_case(rest: &[char], word: &str) -> bool {
    let word_chars: Vec<char> = word.chars().collect();
    if rest.len() < word_chars.len() {
        return false;
    }
    rest.iter().zip(&word_chars).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
}

/// Parse `@Name` and `@everyone` from one message. Names match case-insensitively
/// at a word boundary, longest name first; `@everyone` is reserved; an `@` inside
/// an email-like token is ignored. Member names win; any other `@token` is looked
/// up against every employee so the caller can say "not in this group" or "no
/// employee is named that" instead of guessing.
pub(crate) fn parse_mentions(text: &str, members: &[MemberInfo], all_agents: &[Value]) -> ParsedMentions {
    let chars: Vec<char> = text.chars().collect();
    let mut named: Vec<(&str, Vec<char>)> = members
        .iter()
        .filter(|member| !member.name.trim().is_empty())
        .map(|member| (member.agent_id.as_str(), member.name.trim().chars().collect()))
        .collect();
    named.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    let mut parsed = ParsedMentions::default();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '@' {
            i += 1;
            continue;
        }
        if i > 0 && (chars[i - 1].is_alphanumeric() || matches!(chars[i - 1], '.' | '_' | '%' | '+' | '-')) {
            i += 1;
            continue;
        }
        let rest = &chars[i + 1..];
        if starts_with_ignore_case(rest, "everyone") && rest.get("everyone".len()).is_none_or(|c| !(c.is_alphanumeric() || *c == '_')) {
            parsed.everyone = true;
            i += 1 + "everyone".len();
            continue;
        }
        let mut matched = false;
        for (agent_id, name_chars) in &named {
            if rest.len() < name_chars.len() {
                continue;
            }
            if !rest.iter().zip(name_chars).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) {
                continue;
            }
            if rest.get(name_chars.len()).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                continue;
            }
            if !parsed.agents.iter().any(|id| id == agent_id) {
                parsed.agents.push((*agent_id).to_owned());
            }
            i += 1 + name_chars.len();
            matched = true;
            break;
        }
        if matched {
            continue;
        }
        let mut end = 0usize;
        while end < rest.len() && (rest[end].is_alphanumeric() || rest[end] == '_' || rest[end] == '-') {
            end += 1;
        }
        if end == 0 {
            i += 1;
            continue;
        }
        let token: String = rest[..end].iter().collect();
        let token_lower = token.to_lowercase();
        let agent = all_agents
            .iter()
            .find(|agent| agent["name"].as_str().map(str::to_lowercase).as_deref() == Some(token_lower.as_str()));
        match agent {
            Some(agent) => {
                let id = agent["id"].as_str().unwrap_or("").to_owned();
                if let Some(member) = members.iter().find(|member| member.agent_id == id) {
                    if !parsed.agents.iter().any(|known| known == &member.agent_id) {
                        parsed.agents.push(member.agent_id.clone());
                    }
                } else if !parsed.strangers.iter().any(|(known, _)| known == &id) {
                    parsed.strangers.push((id, agent_label(agent)));
                }
            }
            None => {
                if !parsed.unknown.iter().any(|name| name.to_lowercase() == token_lower) {
                    parsed.unknown.push(token);
                }
            }
        }
        i += 1 + end;
    }
    parsed
}

fn mentions_value(parsed: &ParsedMentions, members: &[MemberInfo]) -> Value {
    let mut mentions = Vec::new();
    if parsed.everyone {
        mentions.push(json!({"kind": "everyone"}));
    }
    for agent_id in &parsed.agents {
        let name = members.iter().find(|member| &member.agent_id == agent_id).map(|member| member.name.as_str()).unwrap_or("");
        mentions.push(json!({"kind": "agent", "agentId": agent_id, "name": name}));
    }
    Value::Array(mentions)
}

fn capitalize(token: &str) -> String {
    let mut chars = token.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The prompt one woken member receives: only the triggering message and that
/// member's unseen group messages, capped at 12 messages of 4,000 characters.
pub(crate) fn compose_group_prompt(group_name: &str, messages: &[Value], trigger_id: &str) -> String {
    let mut lines = vec![format!(
        "Group \"{group_name}\". These are the recent messages you have not seen (oldest first; the message to answer is marked):"
    )];
    for message in messages {
        let author = match message["authorKind"].as_str() {
            Some("owner") => "Owner".to_owned(),
            Some("agent") => message["agentName"].as_str().filter(|name| !name.is_empty()).map(str::to_owned).unwrap_or_else(|| "Former member".to_owned()),
            _ => "System".to_owned(),
        };
        let text: String = message["text"].as_str().unwrap_or("").chars().take(GROUP_WINDOW_MESSAGE_CHARS).collect();
        let marker = if message["id"].as_str() == Some(trigger_id) { " (answer this)" } else { "" };
        lines.push(format!("[{}] {}{}: {}", message["createdAt"].as_str().unwrap_or(""), author, marker, text));
    }
    lines.push("Your final reply is posted to the group thread; your steps and thinking stay in this conversation. If you have nothing to add, reply exactly (pass).".to_owned());
    lines.join("\n")
}

async fn ensure_member_conversation(st: &AppState, group: &Value, project_folder: &Path, agent: &Value) -> Result<String, String> {
    let group_id = group["id"].as_str().unwrap_or("");
    let agent_id = agent["id"].as_str().unwrap_or("");
    if let Ok(Some(session)) = st.db.group_member_session(group_id, agent_id) {
        if let Some(id) = session["id"].as_str().filter(|id| !id.is_empty()) {
            return Ok(id.to_owned());
        }
    }
    let group_name = group["name"].as_str().unwrap_or("Group");
    let title: String = format!("{group_name} · {}", agent_label(agent)).chars().take(120).collect();
    let mut link = json!({"kind": "group", "groupId": group_id});
    // The same rule a delegation follows: when another task is already working
    // in this git repository, this conversation gets its own task copy.
    let attempt = crate::team::prepare_worktree_attempt(st, "", project_folder, &title, agent).await;
    let mut path = project_folder.to_path_buf();
    if let Some(worktree) = attempt.worktree {
        if let Some(copy_path) = worktree["path"].as_str() {
            path = PathBuf::from(copy_path);
        }
        link["worktree"] = worktree;
    }
    let params = json!({
        "agentId": agent_id,
        "projectId": group["projectId"],
        "projectPath": path.to_string_lossy(),
        "title": title,
        "link": link,
        "lazy": true,
    });
    match crate::new_session(st, params).await {
        Ok(session) => session["id"].as_str().map(str::to_owned).ok_or_else(|| "The conversation could not be opened.".to_owned()),
        Err(error) => Err(error.1.message),
    }
}

async fn queue_wave_turn(st: &AppState, group_id: &str, session_id: &str, trigger_id: &str, text: String, meta: Value) -> bool {
    let queued = st.team.queue_group_turn(st, session_id, text, meta, 1).await;
    let mut waves = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner());
    let queue = waves.entry(group_id.to_owned()).or_default();
    if !queue.iter().any(|item| item.session_id == session_id && item.trigger_id == trigger_id) {
        queue.push_back(WaveItem { session_id: session_id.to_owned(), trigger_id: trigger_id.to_owned() });
    }
    queued
}

/// The number of member turns currently working in one group, against the wave cap.
async fn active_group_turns(st: &AppState, group_id: &str) -> usize {
    let sessions = st.db.group_sessions(group_id).unwrap_or_default();
    let active = st.active_turns.lock().await;
    sessions
        .iter()
        .filter(|session| {
            let id = session["id"].as_str().unwrap_or("");
            active.contains_key(id)
                || matches!(session["state"].as_str(), Some("starting" | "working" | "waiting_permission" | "cancelling"))
        })
        .count()
}

/// Restores the ordered wave waits from the durable team queue (called at boot).
pub(crate) fn restore(st: &AppState) {
    let rows = st.db.group_turn_queue_rows().unwrap_or_default();
    let mut waves = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner());
    for row in rows {
        let Some(group_id) = row["meta"]["groupId"].as_str() else { continue };
        let Some(session_id) = row["sessionId"].as_str() else { continue };
        let Some(trigger_id) = row["meta"]["triggerMessageId"].as_str() else { continue };
        let queue = waves.entry(group_id.to_owned()).or_default();
        if !queue.iter().any(|item| item.session_id == session_id && item.trigger_id == trigger_id) {
            queue.push_back(WaveItem { session_id: session_id.to_owned(), trigger_id: trigger_id.to_owned() });
        }
    }
}

/// Starts waiting group turns in order while each group has fewer than
/// `GROUP_WAVE_LIMIT` turns working and the global limit has room. Called after
/// every turn ends and once a second.
pub(crate) async fn drain(st: &AppState) {
    let _guard = st.groups.drain.lock().await;
    loop {
        let global_limit = crate::global_concurrency_limit(st).max(1) as usize;
        if st.active_turns.lock().await.len() >= global_limit {
            return;
        }
        let group_ids: Vec<String> = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).keys().cloned().collect();
        let mut progressed = false;
        for group_id in group_ids {
            loop {
                let front = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).get(&group_id).and_then(|queue| queue.front().cloned());
                let Some(item) = front else { break };
                if !st.team.has_group_turn(&item.session_id, &item.trigger_id).await {
                    if let Some(queue) = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).get_mut(&group_id) {
                        queue.pop_front();
                    }
                    continue;
                }
                break;
            }
            let front = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).get(&group_id).and_then(|queue| queue.front().cloned());
            let Some(item) = front else { continue };
            if active_group_turns(st, &group_id).await >= GROUP_WAVE_LIMIT {
                continue;
            }
            if st.active_turns.lock().await.len() >= global_limit || crate::team::session_busy(st, &item.session_id).await {
                continue;
            }
            let taken = st.team.take_group_turn(st, &item.session_id, &item.trigger_id).await;
            if let Some(queue) = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).get_mut(&group_id) {
                queue.pop_front();
            }
            let Some((text, meta, depth)) = taken else { continue };
            match crate::team::start_group_prompt(st, &item.session_id, text.clone(), meta.clone(), depth).await {
                crate::team::GroupPrompt::Started => {
                    progressed = true;
                }
                crate::team::GroupPrompt::Retry => {
                    st.team.requeue_group_turn_front(st, &item.session_id, text, meta, depth).await;
                    st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).entry(group_id.clone()).or_default().push_front(item);
                    break;
                }
                crate::team::GroupPrompt::Failed(message) => {
                    let name = st
                        .db
                        .session_brief(&item.session_id)
                        .ok()
                        .and_then(|row| row["agentId"].as_str().and_then(|id| st.db.agent_get(id).ok()))
                        .map(|agent| agent_label(&agent))
                        .unwrap_or_else(|| "A member".to_owned());
                    if let Ok(group) = st.db.group_get(&group_id) {
                        if group["archived"] != true {
                            let _ = add_system_message(st, &group_id, &format!("{name} could not start: {message}")).await;
                        }
                    }
                    progressed = true;
                }
            }
        }
        if !progressed {
            return;
        }
    }
}

/// Called from `team::after_turn` for every finished turn in the daemon. A group
/// member's completed turn posts its final reply to the group thread (unless it
/// replied exactly `(pass)`) and stops there: writing to the thread never starts
/// another member's turn.
pub(crate) async fn after_turn(st: &AppState, session_id: &str, turn: Option<&str>, outcome: &str) {
    if outcome != "turn.completed" {
        return;
    }
    let Some(turn_id) = turn.filter(|id| !id.is_empty()) else { return };
    let Ok(row) = st.db.session_brief(session_id) else { return };
    let link = &row["link"];
    if link["kind"] != "group" {
        return;
    }
    let Some(group_id) = link["groupId"].as_str().filter(|id| !id.is_empty()) else { return };
    let Ok(Some(reply)) = st.db.turn_reply(session_id, turn_id) else { return };
    let trimmed = reply.trim();
    if trimmed.is_empty() || trimmed == "(pass)" {
        return;
    }
    if st.db.group_reply_exists(group_id, session_id, turn_id).unwrap_or(false) {
        return;
    }
    let text: String = reply.chars().take(MAX_REPLY_CHARS).collect();
    let agent_id = row["agentId"].as_str();
    let Ok(message) = st.db.group_message_add(group_id, "agent", agent_id, &text, &json!([]), Some(session_id), Some(turn_id)) else { return };
    emit_message(st, &message).await;
}

pub(crate) async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "group.create" => create(st, p).await,
        "group.list" => list(st, p).await,
        "group.get" => get(st, p).await,
        "group.messages" => messages(st, p).await,
        "group.send" => send(st, p).await,
        "group.members.add" => members_add(st, p).await,
        "group.members.remove" => members_remove(st, p).await,
        "group.setLead" => set_lead(st, p).await,
        "group.rename" => rename(st, p).await,
        "group.archive" => archive(st, p).await,
        _ => Err(derr("not_found", "unknown group method", StatusCode::NOT_FOUND)),
    }
}

async fn create(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let name = valid_group_name(p.get("name"))?;
    let project_id = p["projectId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("projectId is required."))?;
    let project = st.db.project_get(project_id).map_err(|_| derr("not_found", "That project no longer exists.", StatusCode::NOT_FOUND))?;
    if project["path"].as_str().map(PathBuf::from).filter(|path| path.is_dir()).is_none() {
        return Err(invalid("That project has no folder on this computer."));
    }
    let ids = member_ids(&p["memberIds"])?;
    for id in &ids {
        let agent = st.db.agent_get(id).map_err(|_| derr("not_found", "One of the members no longer exists.", StatusCode::NOT_FOUND))?;
        if agent["archived"] == true {
            return Err(derr("conflict", &format!("{} is archived.", agent_label(&agent)), StatusCode::CONFLICT));
        }
    }
    let lead_id = match p.get("leadId") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) if raw.is_empty() => None,
        Some(Value::String(raw)) => {
            if !ids.iter().any(|id| id == raw) {
                return Err(invalid("The lead must be a member of the group."));
            }
            Some(raw.clone())
        }
        Some(_) => return Err(invalid("leadId must be an employee id or null.")),
    };
    let preset = optional_preset(p.get("preset"))?;
    let id = Uuid::new_v4().to_string();
    let group = match st.db.group_create(&id, &name, project_id, preset.as_deref(), lead_id.as_deref(), &ids) {
        Ok(group) => group,
        Err(StorageError::AgentConflict) => {
            return Err(derr("conflict", &format!("A group named {name} already exists in this project."), StatusCode::CONFLICT));
        }
        Err(error) => return Err(storage_error(error)),
    };
    emit_changed(st, &id, "created").await;
    let project_name = group["projectName"].as_str().unwrap_or("the project");
    let text = match &preset {
        Some(preset) => format!("Created {name} from the {preset} preset. It works in {project_name}."),
        None => format!("Created {name}. It works in {project_name}."),
    };
    let _ = add_system_message(st, &id, &text).await;
    Ok(json!({"group": group_detail_view(st, &group).await?}))
}

async fn list(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let include_archived = match p.get("includeArchived") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool().ok_or_else(|| invalid("includeArchived must be true or false."))?,
    };
    let groups = st.db.group_list(include_archived).map_err(storage_error)?;
    Ok(json!({"groups": groups.iter().map(base_group_view).collect::<Vec<_>>()}))
}

async fn get(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let group = load_group(st, group_id).await?;
    Ok(json!({"group": group_detail_view(st, &group).await?}))
}

async fn messages(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let before = match p.get("before") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() && id.len() <= 128 => Some(id.as_str()),
        Some(Value::String(_)) => None,
        Some(_) => return Err(invalid("before must be a message id or null.")),
    };
    let limit = match p.get("limit") {
        None | Some(Value::Null) => 50usize,
        Some(value) => value.as_u64().filter(|limit| *limit >= 1).ok_or_else(|| invalid("limit must be a positive number."))?.min(200) as usize,
    };
    let (page, has_more) = st.db.group_messages_page(group_id, before, limit).map_err(|error| match error {
        StorageError::AgentNotFound => derr("not_found", "That group no longer exists.", StatusCode::NOT_FOUND),
        StorageError::MessageCursorNotFound => invalid("That message is not in this group."),
        StorageError::InvalidAgent => invalid("limit must be a positive number."),
        other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
    })?;
    Ok(json!({"messages": page, "hasMore": has_more}))
}

async fn members_add(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let agent_id = required_id(p, "agentId")?;
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let agent = st.db.agent_get(agent_id).map_err(|_| derr("not_found", "That employee no longer exists.", StatusCode::NOT_FOUND))?;
    if agent["archived"] == true {
        return Err(derr("conflict", &format!("{} is archived.", agent_label(&agent)), StatusCode::CONFLICT));
    }
    let (updated, added) = st.db.group_member_add(group_id, agent_id).map_err(storage_error)?;
    if added {
        emit_changed(st, group_id, "memberAdded").await;
        let _ = add_system_message(st, group_id, &format!("{} joined the group.", agent_label(&agent))).await;
    }
    Ok(json!({"group": group_detail_view(st, &updated).await?}))
}

async fn members_remove(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let agent_id = required_id(p, "agentId")?;
    let mode = match p.get("mode") {
        None | Some(Value::Null) => "finish",
        Some(Value::String(mode)) if mode == "stop" || mode == "finish" => mode.as_str(),
        Some(_) => return Err(invalid("mode must be \"stop\" or \"finish\".")),
    };
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let name = members_of(&group)
        .into_iter()
        .find(|member| member.agent_id == agent_id)
        .map(|member| member.name)
        .filter(|name| !name.trim().is_empty())
        .or_else(|| st.db.agent_get(agent_id).ok().map(|agent| agent_label(&agent)))
        .unwrap_or_else(|| "The member".to_owned());
    let session_id = st.db.group_member_session(group_id, agent_id).ok().flatten().and_then(|session| session["id"].as_str().map(str::to_owned));
    let (updated, removed) = st.db.group_member_remove(group_id, agent_id).map_err(storage_error)?;
    if removed {
        if let Some(session_id) = session_id.as_deref() {
            // Queued, not-yet-started turns for a removed member never start.
            let _ = st.team.cancel_queued_group_turns(st, session_id).await;
            if mode == "stop" && crate::team::session_busy(st, session_id).await {
                let _ = crate::cancel_session_turn(st, session_id).await;
            }
        }
        emit_changed(st, group_id, "memberRemoved").await;
        let _ = add_system_message(st, group_id, &format!("{name} was removed from the group.")).await;
    }
    Ok(json!({"group": group_detail_view(st, &updated).await?}))
}

async fn set_lead(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let agent_id = required_id(p, "agentId")?;
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let member = members_of(&group).into_iter().find(|member| member.agent_id == agent_id);
    let Some(member) = member else {
        return Err(invalid("The lead must be a member of the group."));
    };
    if member.archived {
        return Err(derr("conflict", &format!("{} is archived.", member.name), StatusCode::CONFLICT));
    }
    let unchanged = group["leadAgentId"].as_str() == Some(agent_id);
    let updated = st.db.group_set_lead(group_id, Some(agent_id)).map_err(storage_error)?;
    if !unchanged {
        emit_changed(st, group_id, "leadChanged").await;
        let _ = add_system_message(st, group_id, &format!("{} is now the lead.", member.name)).await;
    }
    Ok(json!({"group": group_detail_view(st, &updated).await?}))
}

async fn rename(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let name = valid_group_name(p.get("name"))?;
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let old_name = group["name"].as_str().unwrap_or("").to_owned();
    let updated = match st.db.group_rename(group_id, &name) {
        Ok(group) => group,
        Err(StorageError::AgentConflict) => {
            return Err(derr("conflict", &format!("A group named {name} already exists in this project."), StatusCode::CONFLICT));
        }
        Err(error) => return Err(storage_error(error)),
    };
    if old_name != name {
        emit_changed(st, group_id, "renamed").await;
        let _ = add_system_message(st, group_id, &format!("Renamed from {old_name} to {name}.")).await;
    }
    Ok(json!({"group": group_detail_view(st, &updated).await?}))
}

async fn archive(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let group = load_group(st, group_id).await?;
    if group["archived"] == true {
        return Ok(json!({"group": group_detail_view(st, &group).await?}));
    }
    let updated = st.db.group_archive(group_id).map_err(storage_error)?;
    emit_changed(st, group_id, "archived").await;
    Ok(json!({"group": group_detail_view(st, &updated).await?}))
}

enum Route {
    Everyone,
    Mentions(Vec<String>),
    Lead(String),
    None,
}

#[derive(Clone, Debug)]
enum WokenState {
    Started,
    Queued,
    Unavailable(String),
}

async fn send(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = required_id(p, "groupId")?;
    let raw = p["text"].as_str().ok_or_else(|| invalid("Write a message first."))?;
    let text = raw.trim();
    if text.is_empty() {
        return Err(invalid("Write a message first."));
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(invalid("The message is longer than 100000 characters."));
    }
    if text.contains('\0') {
        return Err(invalid("The message contains an invalid character."));
    }
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let (_, project_folder) = group_project_folder(st, &group)?;
    let members = members_of(&group);
    let all_agents = st.db.agent_list(true, None).map_err(storage_error)?;
    let parsed = parse_mentions(text, &members, &all_agents);
    if parsed.everyone && crate::router::current_dispatch_origin() == crate::router::DispatchOrigin::Remote {
        return Err(derr(
            "forbidden_remote",
            "Mentioning @everyone can only be done from the desktop app.",
            StatusCode::FORBIDDEN,
        ));
    }

    // Decide who is woken before storing anything, so a group without a lead
    // refuses an unaddressed message cleanly.
    let mut archived_mentions: Vec<String> = Vec::new();
    let route = if parsed.everyone {
        for member in members.iter().filter(|member| member.archived) {
            archived_mentions.push(member.name.clone());
        }
        Route::Everyone
    } else if !parsed.agents.is_empty() {
        let mut targets = Vec::new();
        for agent_id in &parsed.agents {
            let Some(member) = members.iter().find(|member| &member.agent_id == agent_id) else { continue };
            if member.archived {
                archived_mentions.push(member.name.clone());
            } else {
                targets.push(agent_id.clone());
            }
        }
        if targets.is_empty() {
            Route::None
        } else {
            Route::Mentions(targets)
        }
    } else if !parsed.unknown.is_empty() || !parsed.strangers.is_empty() {
        Route::None
    } else {
        let lead_id = group["leadAgentId"].as_str().filter(|id| !id.is_empty());
        let lead = lead_id.and_then(|id| members.iter().find(|member| member.agent_id == id));
        match lead {
            Some(member) if !member.archived => Route::Lead(member.agent_id.clone()),
            Some(_) => {
                return Err(derr(
                    "conflict",
                    "This group's lead is archived. Choose a new lead, or @mention someone.",
                    StatusCode::CONFLICT,
                ));
            }
            None => {
                return Err(derr(
                    "conflict",
                    "This group has no lead. Choose a lead, or @mention someone.",
                    StatusCode::CONFLICT,
                ));
            }
        }
    };

    let mentions = mentions_value(&parsed, &members);
    let owner_message = st.db.group_message_add(group_id, "owner", None, text, &mentions, None, None).map_err(storage_error)?;
    emit_message(st, &owner_message).await;
    let trigger_id = owner_message["id"].as_str().unwrap_or("").to_owned();
    let trigger_seq = owner_message["seq"].as_i64().unwrap_or(0);

    let mut notices: Vec<String> = Vec::new();
    for token in &parsed.unknown {
        notices.push(format!("No employee is named {}.", capitalize(token)));
    }
    for (_, name) in &parsed.strangers {
        notices.push(format!("{name} is not in this group."));
    }
    for name in &archived_mentions {
        notices.push(format!("{name} is archived and can't reply."));
    }
    let mut system_messages = Vec::new();
    for notice in notices {
        if let Some(message) = add_system_message(st, group_id, &notice).await {
            system_messages.push(message);
        }
    }

    let (everyone, targets): (bool, Vec<String>) = match route {
        Route::Everyone => (true, members.iter().filter(|member| !member.archived).map(|member| member.agent_id.clone()).collect()),
        Route::Mentions(ids) => (false, ids),
        Route::Lead(id) => (false, vec![id]),
        Route::None => (false, Vec::new()),
    };

    let mut woken = Vec::new();
    let mut started_count = 0usize;
    for agent_id in targets {
        let Some(member) = members.iter().find(|member| member.agent_id == agent_id) else { continue };
        let agent = match st.db.agent_get(&agent_id) {
            Ok(agent) => agent,
            Err(_) => {
                let reason = "This employee no longer exists.".to_owned();
                if let Some(message) = add_system_message(st, group_id, &format!("{} could not start: {reason}", member.name)).await {
                    system_messages.push(message);
                }
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": Value::Null, "state": "unavailable", "error": reason}));
                continue;
            }
        };
        let mut unavailable: Option<String> = None;
        if crate::bot_is_locked(&agent) {
            unavailable = Some(format!("{} is locked, so it cannot start new work.", agent_label(&agent)));
        }
        if unavailable.is_none() {
            unavailable = crate::team::unavailable_runtime(st, &agent).await;
        }
        if let Some(reason) = unavailable {
            if let Some(message) = add_system_message(st, group_id, &reason).await {
                system_messages.push(message);
            }
            woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": Value::Null, "state": "unavailable", "error": reason}));
            continue;
        }
        let session_id = match ensure_member_conversation(st, &group, &project_folder, &agent).await {
            Ok(session_id) => session_id,
            Err(reason) => {
                let notice = format!("{} could not start: {reason}", agent_label(&agent));
                if let Some(message) = add_system_message(st, group_id, &notice).await {
                    system_messages.push(message);
                }
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": Value::Null, "state": "unavailable", "error": reason}));
                continue;
            }
        };
        let last_seen = st.db.group_member_seen(group_id, &agent_id).unwrap_or(0);
        let mut window = st.db.group_messages_since(group_id, last_seen, trigger_seq, GROUP_WINDOW_MESSAGES).unwrap_or_default();
        if !window.iter().any(|message| message["id"].as_str() == Some(trigger_id.as_str())) {
            window.push(owner_message.clone());
            if window.len() > GROUP_WINDOW_MESSAGES {
                window.remove(0);
            }
        }
        let prompt = compose_group_prompt(group["name"].as_str().unwrap_or("the group"), &window, &trigger_id);
        let meta = json!({"kind": "group_turn", "groupId": group_id, "triggerMessageId": trigger_id});
        let outcome = if everyone && started_count >= GROUP_WAVE_LIMIT {
            queue_wave_turn(st, group_id, &session_id, &trigger_id, prompt, meta).await;
            WokenState::Queued
        } else {
            match crate::team::start_group_prompt(st, &session_id, prompt.clone(), meta.clone(), 1).await {
                crate::team::GroupPrompt::Started => {
                    started_count += 1;
                    WokenState::Started
                }
                crate::team::GroupPrompt::Retry => {
                    queue_wave_turn(st, group_id, &session_id, &trigger_id, prompt, meta).await;
                    WokenState::Queued
                }
                crate::team::GroupPrompt::Failed(reason) => WokenState::Unavailable(reason),
            }
        };
        match outcome {
            WokenState::Started => {
                let _ = st.db.group_member_mark_seen(group_id, &agent_id, trigger_seq);
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": session_id, "state": "started", "error": Value::Null}));
            }
            WokenState::Queued => {
                let _ = st.db.group_member_mark_seen(group_id, &agent_id, trigger_seq);
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": session_id, "state": "queued", "error": Value::Null}));
            }
            WokenState::Unavailable(reason) => {
                let notice = format!("{} could not start: {reason}", agent_label(&agent));
                if let Some(message) = add_system_message(st, group_id, &notice).await {
                    system_messages.push(message);
                }
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": session_id, "state": "unavailable", "error": reason}));
            }
        }
    }
    Ok(json!({"message": owner_message, "systemMessages": system_messages, "woken": woken}))
}
