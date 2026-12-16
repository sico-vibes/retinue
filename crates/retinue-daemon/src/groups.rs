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
/// The most characters kept from the message being answered.
pub(crate) const GROUP_WINDOW_MESSAGE_CHARS: usize = 4_000;
/// The most characters kept from every other message in the window; the rest is
/// clipped with a marker pointing at `read_group_messages`.
pub(crate) const GROUP_WINDOW_CLIP_CHARS: usize = 800;
/// The most characters the window spends on messages other than the trigger,
/// counting the rendered lines. Oldest messages are dropped first.
pub(crate) const GROUP_WINDOW_TOTAL_CHARS: usize = 6_000;
/// How many recent unseen messages are fetched before the member's own replies
/// are filtered out and the window is cut to its limits.
const GROUP_WINDOW_FETCH: usize = 64;
/// Longest message an owner may send into a group.
const MAX_TEXT_CHARS: usize = 100_000;
/// Longest reply copied from a member conversation into the thread; the full
/// reply stays in the member's own conversation.
const MAX_REPLY_CHARS: usize = 64_000;
pub(crate) const MAX_GROUP_NAME_CHARS: usize = 80;
const MAX_MEMBERS: usize = 50;

/// Per-daemon group scheduler state. The queued prompts themselves live in the
/// durable team queue (`team_queue`); this only remembers each `@everyone`
/// wave's order, one queue per group.
#[derive(Default)]
pub struct Groups {
    waves: StdMutex<HashMap<String, VecDeque<WaveItem>>>,
    /// The members each send woke, by its trigger message id, so `wait_for_group`
    /// waits for the right turns. Memory only: after a restart a wait falls back
    /// to the group's current members.
    wakes: StdMutex<HashMap<String, Vec<Value>>>,
    /// One admission lock per daemon: `send`, `send_as_bot` and `drain` count a
    /// group's active turns and start its new ones under it, so two admissions
    /// can never both see the same free wave slot. (15 December 2026.)
    pub(crate) drain: Mutex<()>,
}

impl Groups {
    /// Records the members one trigger woke, so `wait_for_group` and
    /// `settle_check` read that send's own rows rather than the roster.
    pub(crate) fn remember_wake(&self, message_id: &str, woken: &[Value]) {
        let mut wakes = self.wakes.lock().unwrap_or_else(|poison| poison.into_inner());
        if wakes.len() >= 512 {
            wakes.clear();
        }
        wakes.insert(message_id.to_owned(), woken.to_vec());
    }

    pub(crate) fn wake_record(&self, message_id: &str) -> Option<Vec<Value>> {
        self.wakes.lock().unwrap_or_else(|poison| poison.into_inner()).get(message_id).cloned()
    }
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

/// Longest reason a failure notice carries.
const MAX_FAILURE_REASON_CHARS: usize = 240;

/// The sentence a failed member turn posts: `<Name>'s turn failed: <reason>.`,
/// one line, with the reason capped and one closing full stop.
pub(crate) fn failure_notice_text(name: &str, reason: &str) -> String {
    let name = name.trim();
    let name = if name.is_empty() { "A member" } else { name };
    let mut reason: String = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.chars().count() > MAX_FAILURE_REASON_CHARS {
        reason = format!("{}…", reason.chars().take(MAX_FAILURE_REASON_CHARS - 1).collect::<String>().trim_end());
    }
    let reason = reason.trim_end();
    if reason.is_empty() {
        return format!("{name}'s turn failed: The turn could not be completed.");
    }
    if reason.ends_with(['.', '!', '?', '…']) {
        format!("{name}'s turn failed: {reason}")
    } else {
        format!("{name}'s turn failed: {reason}.")
    }
}

/// Posts one failure notice as a system message. `session_id` links it to the
/// member's conversation when one exists; `turn_id` names the failed turn (null
/// for a start failure that never produced a turn). Both are what tells the
/// window this system line is a turn failure it can open and mark as failed.
async fn add_failure_notice(
    st: &AppState,
    group_id: &str,
    name: &str,
    reason: &str,
    session_id: Option<&str>,
    turn_id: Option<&str>,
) -> Option<Value> {
    let text = failure_notice_text(name, reason);
    match st.db.group_message_add(group_id, "system", None, &text, &json!([]), session_id, turn_id) {
        Ok(message) => {
            emit_message(st, &message).await;
            Some(message)
        }
        Err(_) => None,
    }
}

/// The display name of the member behind one conversation, falling back to the
/// roster and then `A member` (for a purged employee).
fn member_name(st: &AppState, group_id: &str, agent_id: Option<&str>) -> String {
    agent_id
        .and_then(|id| st.db.agent_get(id).ok())
        .map(|agent| agent_label(&agent))
        .filter(|name| !name.trim().is_empty())
        .or_else(|| {
            let id = agent_id?;
            let group = st.db.group_get(group_id).ok()?;
            members_of(&group).into_iter().find(|member| member.agent_id == id).map(|member| member.name)
        })
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "A member".to_owned())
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

/// Parse `@Name` and `@everyone` from one message. The exact rule (mirrored by
/// the window's `audienceFor`):
///
/// - Every `@` is examined left to right. An `@` is ignored (not a mention) when
///   it is preceded by a Unicode alphanumeric character or one of `. _ % + -`
///   (so `me@ada.dev`, `user.name@x`, `me+@Ada`, `me%@Ada`, `me-@Ada` and
///   `é@Grey` are not mentions).
/// - `@everyone` is reserved, matched case-insensitively, and only when the next
///   character is absent, not Unicode alphanumeric and not `_` (`@everyone` and
///   `@everyone.` match; `@everyoneish`, `@everyoneé`, `@everyone_` do not).
/// - Every hired employee's trimmed name is a candidate, current members and
///   non-members alike, sorted longest first by character count (an equal-length
///   tie goes to a member). A name matches char by char case-insensitively with
///   Unicode `to_lowercase()`, and only at a boundary: the character after the
///   name is absent, not Unicode alphanumeric and not `_`. Names may contain
///   spaces, so `@Ada Bee` matches a hired "Ada Bee" before a member "Ada".
///   A matched current member goes into `agents` by employee id; a matched hired
///   non-member goes into `strangers` by id with its display name. Repeated
///   mentions of the same employee deduplicate by id, keeping first position.
/// - When no known name matches at an `@`, the unknown token is the run after
///   `@` while characters are Unicode alphanumeric, `_` or `-`. An empty run
///   (such as `@,`) is ignored; otherwise the first spelling is kept in
///   `unknown`, deduplicated case-insensitively through `to_lowercase()`.
/// - `@everyone` and named mentions in one message are all collected; a match
///   advances past the consumed name or token.
pub(crate) fn parse_mentions(text: &str, members: &[MemberInfo], all_agents: &[Value]) -> ParsedMentions {
    struct MentionName {
        agent_id: String,
        display: String,
        chars: Vec<char>,
        member: bool,
    }
    let chars: Vec<char> = text.chars().collect();
    let mut named: Vec<MentionName> = Vec::new();
    let add_candidate = |id: &str, name: &str, member: bool, named: &mut Vec<MentionName>| {
        let trimmed = name.trim();
        if id.is_empty() || trimmed.is_empty() { return; }
        if let Some(existing) = named.iter_mut().find(|entry| entry.agent_id == id) {
            if member { existing.member = true; }
            return;
        }
        named.push(MentionName { agent_id: id.to_owned(), display: trimmed.to_owned(), chars: trimmed.chars().collect(), member });
    };
    for member in members {
        add_candidate(&member.agent_id, &member.name, true, &mut named);
    }
    for agent in all_agents {
        let Some(id) = agent["id"].as_str() else { continue };
        let member = members.iter().any(|member| member.agent_id == id);
        add_candidate(id, agent["name"].as_str().unwrap_or(""), member, &mut named);
    }
    named.sort_by(|a, b| b.chars.len().cmp(&a.chars.len()).then_with(|| b.member.cmp(&a.member)));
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
        for entry in &named {
            if rest.len() < entry.chars.len() {
                continue;
            }
            if !rest.iter().zip(&entry.chars).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) {
                continue;
            }
            if rest.get(entry.chars.len()).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
                continue;
            }
            if entry.member {
                if !parsed.agents.iter().any(|id| id == &entry.agent_id) {
                    parsed.agents.push(entry.agent_id.clone());
                }
            } else if !parsed.strangers.iter().any(|(known, _)| known == &entry.agent_id) {
                parsed.strangers.push((entry.agent_id.clone(), entry.display.clone()));
            }
            i += 1 + entry.chars.len();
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
        if !parsed.unknown.iter().any(|name| name.to_lowercase() == token_lower) {
            parsed.unknown.push(token);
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

fn message_author(message: &Value) -> String {
    match message["authorKind"].as_str() {
        Some("owner") => "Owner".to_owned(),
        Some("agent") => message["agentName"].as_str().filter(|name| !name.is_empty()).map(str::to_owned).unwrap_or_else(|| "Former member".to_owned()),
        _ => "System".to_owned(),
    }
}

/// A message's time as HH:MM in the machine's local time, instead of a full ISO
/// stamp; an unparseable stamp is kept as-is.
fn short_time(stamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp)
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_else(|_| stamp.to_owned())
}

/// Whether this message is one of the waking member's own earlier replies; its
/// own conversation already holds those, so the window leaves them out.
fn is_own_reply(message: &Value, member_agent_id: &str, member_session_id: &str) -> bool {
    if message["authorKind"] != "agent" {
        return false;
    }
    (!member_agent_id.is_empty() && message["agentId"].as_str() == Some(member_agent_id))
        || (!member_session_id.is_empty() && message["memberSessionId"].as_str() == Some(member_session_id))
}

fn clip_window_message(text: &str) -> String {
    if text.chars().count() <= GROUP_WINDOW_CLIP_CHARS {
        return text.to_owned();
    }
    let kept: String = text.chars().take(GROUP_WINDOW_CLIP_CHARS).collect();
    format!("{kept} … [clipped; call read_group_messages for the full text]")
}

/// The prompt one woken member receives: the triggering message kept up to
/// 4,000 characters and that member's unseen messages from others, each clipped
/// to about 800 characters, with the rest of the window held to 6,000
/// characters (oldest dropped first and counted). The member's own earlier
/// replies are left out because its conversation already holds them.
pub(crate) fn compose_group_prompt(group_name: &str, messages: &[Value], trigger_id: &str, member_agent_id: &str, member_session_id: &str) -> String {
    struct Rendered {
        trigger: bool,
        line: String,
    }
    let mut rendered: Vec<Rendered> = Vec::new();
    for message in messages {
        let is_trigger = message["id"].as_str() == Some(trigger_id);
        if !is_trigger && is_own_reply(message, member_agent_id, member_session_id) {
            continue;
        }
        let author = message_author(message);
        let raw = message["text"].as_str().unwrap_or("");
        let text = if is_trigger {
            raw.chars().take(GROUP_WINDOW_MESSAGE_CHARS).collect::<String>()
        } else {
            clip_window_message(raw)
        };
        let marker = if is_trigger { " (answer this)" } else { "" };
        rendered.push(Rendered {
            trigger: is_trigger,
            line: format!("[{}] {}{}: {}", short_time(message["createdAt"].as_str().unwrap_or("")), author, marker, text),
        });
    }
    let mut total: usize = rendered.iter().filter(|entry| !entry.trigger).map(|entry| entry.line.chars().count()).sum();
    let mut kept = vec![true; rendered.len()];
    let mut dropped = 0usize;
    for (index, entry) in rendered.iter().enumerate() {
        if total <= GROUP_WINDOW_TOTAL_CHARS {
            break;
        }
        if entry.trigger {
            continue;
        }
        total -= entry.line.chars().count();
        kept[index] = false;
        dropped += 1;
    }
    let mut lines = vec![format!(
        "Group \"{group_name}\". These are the recent messages you have not seen (oldest first; the message to answer is marked):"
    )];
    if dropped > 0 {
        lines.push(format!(
            "({dropped} older message{} left out; call read_group_messages to read {}.)",
            if dropped == 1 { "" } else { "s" },
            if dropped == 1 { "it" } else { "them" },
        ));
    }
    lines.extend(rendered.into_iter().zip(kept).filter(|(_, keep)| *keep).map(|(entry, _)| entry.line));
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

async fn queue_wave_turn(st: &AppState, group_id: &str, session_id: &str, trigger_id: &str, text: String, meta: Value, depth: u32) -> bool {
    let queued = st.team.queue_group_turn(st, session_id, text, meta, depth).await;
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
/// every turn ends and once a second. It holds the group admission lock for the
/// whole pass, the same lock `send` and `send_as_bot` take, so a start here and a
/// start there can never both see the same free wave slot.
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
            // Deleting a project archives its groups: drop every queued turn of
            // an archived (or vanished) group so none can start, now or after a
            // restart.
            let group_archived = st.db.group_get(&group_id).map(|group| group["archived"] == true).unwrap_or(true);
            if group_archived {
                let dropped = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).remove(&group_id).unwrap_or_default();
                for item in dropped {
                    let _ = st.team.take_group_turn(st, &item.session_id, &item.trigger_id).await;
                }
                continue;
            }
            // Every start makes the active count grow, so the global limit is
            // re-read before each group, exactly as the outer loop reads it.
            if st.active_turns.lock().await.len() >= global_limit {
                return;
            }
            // The group's own wave decides who may start; the queue is cleaned
            // either way, so an archived member's waiting turn never lingers.
            let can_start = active_group_turns(st, &group_id).await < GROUP_WAVE_LIMIT;
            // The first waiting member whose conversation is free starts: a busy
            // member at the front of the queue waits where it is and no longer
            // holds the group, while everyone else keeps their order behind it.
            let mut index = 0usize;
            let mut chosen: Option<(usize, WaveItem)> = None;
            loop {
                let item = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner()).get(&group_id).and_then(|queue| queue.get(index).cloned());
                let Some(item) = item else { break };
                if !st.team.has_group_turn(&item.session_id, &item.trigger_id).await {
                    remove_wave_item(st, &group_id, index);
                    continue;
                }
                // Archiving an employee (or purging one) skips and drops their
                // queued wave turn so the next active member can start.
                let still_active = st.db.session_brief(&item.session_id).ok().is_some_and(|row| {
                    row["agentId"].as_str().and_then(|id| st.db.agent_get(id).ok()).is_some_and(|agent| agent["archived"] != true)
                });
                if !still_active {
                    let _ = st.team.take_group_turn(st, &item.session_id, &item.trigger_id).await;
                    remove_wave_item(st, &group_id, index);
                    continue;
                }
                if can_start && chosen.is_none() && !crate::team::session_busy(st, &item.session_id).await {
                    chosen = Some((index, item.clone()));
                }
                index += 1;
            }
            let Some((index, item)) = chosen else { continue };
            let taken = st.team.take_group_turn(st, &item.session_id, &item.trigger_id).await;
            remove_wave_item(st, &group_id, index);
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
                    let agent_id = st.db.session_brief(&item.session_id).ok().and_then(|row| row["agentId"].as_str().map(str::to_owned));
                    let name = member_name(st, &group_id, agent_id.as_deref());
                    if let Ok(group) = st.db.group_get(&group_id) {
                        if group["archived"] != true {
                            let _ = add_failure_notice(st, &group_id, &name, &message, Some(&item.session_id), None).await;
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

/// Takes one waiting wave item out by position, dropping the group's queue once
/// it is empty.
fn remove_wave_item(st: &AppState, group_id: &str, index: usize) {
    let mut waves = st.groups.waves.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(queue) = waves.get_mut(group_id) {
        if index < queue.len() {
            queue.remove(index);
        }
        if queue.is_empty() {
            waves.remove(group_id);
        }
    }
}

/// Called from `team::after_turn` for every finished turn in the daemon. A group
/// member's completed turn posts its final reply to the group thread (unless it
/// replied exactly `(pass)`) and stops there: writing to the thread never starts
/// another member's turn. A failed turn (`turn.error`) posts one system failure
/// notice instead (no reply text; the public failure sentence only), linked to
/// the member's conversation and the failed turn; a stopped turn
/// (`turn.cancelled`) posts nothing, and a turn whose automatic retry is
/// scheduled waits for the retry's own end instead of reporting failure early.
pub(crate) async fn after_turn(st: &AppState, session_id: &str, turn: Option<&str>, outcome: &str) {
    if outcome == "turn.cancelled" {
        return;
    }
    let Some(turn_id) = turn.filter(|id| !id.is_empty()) else { return };
    let Ok(row) = st.db.session_brief(session_id) else { return };
    let link = &row["link"];
    if link["kind"] != "group" {
        return;
    }
    let Some(group_id) = link["groupId"].as_str().filter(|id| !id.is_empty()) else { return };
    if outcome == "turn.completed" {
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
        return;
    }
    if outcome != "turn.error" {
        return;
    }
    if st.db.group_reply_exists(group_id, session_id, turn_id).unwrap_or(false) {
        return;
    }
    // The retry decision is recorded by the same terminal path, and its order
    // differs between call sites: wait (bounded) for it before deciding.
    if crate::delegations::retry_scheduled(st, Some(turn_id)).await {
        return;
    }
    if st.db.group_reply_exists(group_id, session_id, turn_id).unwrap_or(false) {
        return;
    }
    let name = member_name(st, group_id, row["agentId"].as_str());
    let reason = st
        .db
        .turn_failure_class(turn_id)
        .ok()
        .flatten()
        .map(|class| crate::failure_public_message(&class).to_owned())
        .unwrap_or_else(|| crate::failure_public_message("other").to_owned());
    let _ = add_failure_notice(st, group_id, &name, &reason, Some(session_id), Some(turn_id)).await;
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
    let current = members_of(&group);
    if !current.iter().any(|member| member.agent_id == agent_id) && current.len() >= MAX_MEMBERS {
        return Err(invalid("A group can have at most 50 members."));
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

fn message_text(p: &Value) -> Result<&str, DispatchError> {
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
    Ok(text)
}

/// Starts or queues the turns of the chosen targets and returns their `woken`
/// rows. `depth` is the hop depth each started turn runs at (owner sends start
/// at 1; a bot's post is one deeper). `wave_cap` queues a target once the wave
/// cap (4 turns working at once in this group) is reached.
#[allow(clippy::too_many_arguments)]
async fn wake_members(
    st: &AppState,
    group: &Value,
    project_folder: &Path,
    members: &[MemberInfo],
    trigger_message: &Value,
    trigger_id: &str,
    trigger_seq: i64,
    targets: Vec<String>,
    depth: u32,
    wave_cap: bool,
    wave_base: usize,
    system_messages: &mut Vec<Value>,
) -> Vec<Value> {
    let group_id = group["id"].as_str().unwrap_or("");
    let mut woken = Vec::new();
    let mut started_count = 0usize;
    for agent_id in targets {
        let Some(member) = members.iter().find(|member| member.agent_id == agent_id) else { continue };
        let agent = match st.db.agent_get(&agent_id) {
            Ok(agent) => agent,
            Err(_) => {
                let reason = "This employee no longer exists.".to_owned();
                if let Some(message) = add_failure_notice(st, group_id, &member.name, &reason, None, None).await {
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
            if let Some(message) = add_failure_notice(st, group_id, &agent_label(&agent), &reason, None, None).await {
                system_messages.push(message);
            }
            woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": Value::Null, "state": "unavailable", "error": reason}));
            continue;
        }
        let session_id = match ensure_member_conversation(st, group, project_folder, &agent).await {
            Ok(session_id) => session_id,
            Err(reason) => {
                if let Some(message) = add_failure_notice(st, group_id, &agent_label(&agent), &reason, None, None).await {
                    system_messages.push(message);
                }
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": Value::Null, "state": "unavailable", "error": reason}));
                continue;
            }
        };
        let last_seen = st.db.group_member_seen(group_id, &agent_id).unwrap_or(0);
        let mut window = st.db.group_messages_since(group_id, last_seen, trigger_seq, GROUP_WINDOW_FETCH).unwrap_or_default();
        window.retain(|message| !is_own_reply(message, &agent_id, &session_id));
        if !window.iter().any(|message| message["id"].as_str() == Some(trigger_id)) {
            window.push(trigger_message.clone());
        }
        if window.len() > GROUP_WINDOW_MESSAGES {
            let excess = window.len() - GROUP_WINDOW_MESSAGES;
            window.drain(..excess);
        }
        let group_name = group["name"].as_str().unwrap_or("the group");
        let prompt = compose_group_prompt(group_name, &window, trigger_id, &agent_id, &session_id);
        let trigger_text: String = trigger_message["text"].as_str().unwrap_or("").chars().take(GROUP_WINDOW_MESSAGE_CHARS).collect();
        let meta = json!({
            "kind": "group_turn",
            "groupId": group_id,
            "groupName": group_name,
            "triggerMessageId": trigger_id,
            "authorName": message_author(trigger_message),
            "triggerText": trigger_text,
        });
        let outcome = if wave_cap && wave_base + started_count >= GROUP_WAVE_LIMIT {
            queue_wave_turn(st, group_id, &session_id, trigger_id, prompt, meta, depth).await;
            WokenState::Queued
        } else {
            match crate::team::start_group_prompt(st, &session_id, prompt.clone(), meta.clone(), depth).await {
                crate::team::GroupPrompt::Started => {
                    started_count += 1;
                    WokenState::Started
                }
                crate::team::GroupPrompt::Retry => {
                    queue_wave_turn(st, group_id, &session_id, trigger_id, prompt, meta, depth).await;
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
                if let Some(message) = add_failure_notice(st, group_id, &agent_label(&agent), &reason, Some(&session_id), None).await {
                    system_messages.push(message);
                }
                woken.push(json!({"agentId": agent_id, "name": member.name, "conversationId": session_id, "state": "unavailable", "error": reason}));
            }
        }
    }
    woken
}

async fn send(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    if matches!(crate::router::current_caller(), crate::router::DispatchCaller::Agent { .. }) {
        return Err(derr("forbidden", "Bots post to a group with the send_to_group tool.", StatusCode::FORBIDDEN));
    }
    let group_id = required_id(p, "groupId")?;
    let text = message_text(p)?;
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

    let targets: Vec<String> = match route {
        Route::Everyone => members.iter().filter(|member| !member.archived).map(|member| member.agent_id.clone()).collect(),
        Route::Mentions(ids) => ids,
        Route::Lead(id) => vec![id],
        Route::None => Vec::new(),
    };

    // The wave cap holds across sends: turns already working in this group count
    // toward the 4-at-once limit whether the send names @everyone or a list of
    // members, so an explicit "@A @B @C @D @E" queues the fifth and a second send
    // queues instead of starting four more. The count and the starts run under the
    // same per-group admission lock `drain` holds, so two concurrent sends can
    // never both see a free wave.
    let _admission = st.groups.drain.lock().await;
    let wave_base = active_group_turns(st, group_id).await;
    let woken = wake_members(
        st, &group, &project_folder, &members, &owner_message, &trigger_id, trigger_seq,
        targets, 1, true, wave_base, &mut system_messages,
    ).await;
    st.groups.remember_wake(&trigger_id, &woken);
    Ok(json!({"message": owner_message, "systemMessages": system_messages, "woken": woken}))
}

/// A bot's own post to a group (`send_to_group`): `authorKind: "agent"` with
/// the bot's id. Safer routing chosen 15 December 2026 so a post can never loop
/// or fan out: only a current, non-archived member may post; `@everyone` is
/// refused; only members named explicitly are woken (never the lead fallback
/// and never the author); each wake runs one hop deeper, capped by the
/// delegation hop limit; the 4-at-a-time wave cap counts the group's working
/// turns. A member's final reply still wakes nobody.
pub(crate) async fn send_as_bot(st: &AppState, session_id: &str, p: &Value) -> Result<Value, DispatchError> {
    let agent_id = st
        .db
        .session_detail(session_id)
        .ok()
        .and_then(|row| row["agentId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned))
        .ok_or_else(|| derr("forbidden", "Only a bot can post to a group.", StatusCode::FORBIDDEN))?;
    let group_id = required_id(p, "groupId")?;
    let text = message_text(p)?;
    let group = load_group(st, group_id).await?;
    ensure_open(&group)?;
    let (_, project_folder) = group_project_folder(st, &group)?;
    let members = members_of(&group);
    let Some(author) = members.iter().find(|member| member.agent_id == agent_id) else {
        return Err(derr("forbidden", "Only a member of this group can post in it.", StatusCode::FORBIDDEN));
    };
    if author.archived {
        return Err(derr("forbidden", "This member is archived and cannot post.", StatusCode::FORBIDDEN));
    }
    let all_agents = st.db.agent_list(true, None).map_err(storage_error)?;
    let parsed = parse_mentions(text, &members, &all_agents);
    if parsed.everyone {
        return Err(derr(
            "forbidden",
            "A bot's post cannot mention @everyone; mention the members by name. The owner can use @everyone.",
            StatusCode::FORBIDDEN,
        ));
    }
    let mut archived_mentions: Vec<String> = Vec::new();
    let mut targets: Vec<String> = Vec::new();
    for named in &parsed.agents {
        if named == &agent_id {
            continue;
        }
        let Some(member) = members.iter().find(|member| &member.agent_id == named) else { continue };
        if member.archived {
            archived_mentions.push(member.name.clone());
        } else if !targets.contains(&member.agent_id) {
            targets.push(member.agent_id.clone());
        }
    }
    let depth = st.team.depth_of(session_id) + 1;
    if !targets.is_empty() && depth > crate::team::MAX_DEPTH {
        return Err(derr("conflict", &crate::team::depth_error(), StatusCode::CONFLICT));
    }
    let mentions = mentions_value(&parsed, &members);
    let message = st.db.group_message_add(group_id, "agent", Some(&agent_id), text, &mentions, None, None).map_err(storage_error)?;
    emit_message(st, &message).await;
    let trigger_id = message["id"].as_str().unwrap_or("").to_owned();
    let trigger_seq = message["seq"].as_i64().unwrap_or(0);

    let mut system_messages = Vec::new();
    for token in &parsed.unknown {
        if let Some(notice) = add_system_message(st, group_id, &format!("No employee is named {}.", capitalize(token))).await {
            system_messages.push(notice);
        }
    }
    for (_, name) in &parsed.strangers {
        if let Some(notice) = add_system_message(st, group_id, &format!("{name} is not in this group.")).await {
            system_messages.push(notice);
        }
    }
    for name in &archived_mentions {
        if let Some(notice) = add_system_message(st, group_id, &format!("{name} is archived and can't reply.")).await {
            system_messages.push(notice);
        }
    }
    // A bot's post admits its turns under the same per-group lock `send` and
    // `drain` use, so the 4-at-once cap holds however many posts arrive at once.
    let _admission = st.groups.drain.lock().await;
    let wave_base = active_group_turns(st, group_id).await;
    let woken = wake_members(
        st, &group, &project_folder, &members, &message, &trigger_id, trigger_seq,
        targets, depth, true, wave_base, &mut system_messages,
    ).await;
    st.groups.remember_wake(&trigger_id, &woken);
    Ok(json!({"message": message, "systemMessages": system_messages, "woken": woken}))
}

// ---------------------------------------------------------------------------
// MCP helpers: group lookup, waiting, the bots' tools and the CEO's cards

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_owned() } else { format!("{} … [cut]", text.chars().take(max).collect::<String>()) }
}

fn bot_name(st: &AppState, agent_id: &str) -> Option<String> {
    st.db.agent_get(agent_id).ok().and_then(|agent| agent["name"].as_str().filter(|name| !name.trim().is_empty()).map(str::to_owned))
}

/// A group by id or exact name (case-insensitive); an ambiguous name lists ids.
pub(crate) fn resolve_group_id(st: &AppState, wanted: &str) -> Result<String, String> {
    let wanted = wanted.trim();
    if wanted.is_empty() { return Err("Which group? Pass its id or exact name.".to_owned()); }
    let groups = st.db.group_list(true).map_err(|error| error.to_string())?;
    if groups.iter().any(|group| group["id"].as_str() == Some(wanted)) { return Ok(wanted.to_owned()); }
    let lower = wanted.to_lowercase();
    let matches: Vec<&Value> = groups.iter().filter(|group| group["name"].as_str().map(str::trim).map(str::to_lowercase).as_deref() == Some(lower.as_str())).collect();
    match matches.as_slice() {
        [only] => Ok(only["id"].as_str().unwrap_or("").to_owned()),
        [] => Err(format!("No group is called {wanted}. Use list_groups to see the groups.")),
        many => {
            let rows: Vec<String> = many.iter().map(|group| format!(
                "{} (id {}, project {})",
                group["name"].as_str().unwrap_or("Group"),
                group["id"].as_str().unwrap_or(""),
                group["projectName"].as_str().unwrap_or("none"),
            )).collect();
            Err(format!("More than one group is called {wanted}: {}. Use its id.", rows.join(", ")))
        }
    }
}

/// An employee by id or name (case-insensitive, a leading `@` allowed); archived
/// employees are refused with their own sentence.
fn resolve_agent_id(st: &AppState, wanted: &str) -> Result<String, String> {
    let wanted = wanted.trim().trim_start_matches('@').trim();
    if wanted.is_empty() { return Err("Which employee? Pass their name or id.".to_owned()); }
    let agents = st.db.agent_list(true, None).map_err(|error| error.to_string())?;
    let lower = wanted.to_lowercase();
    let found = agents.iter().find(|agent| {
        agent["id"].as_str() == Some(wanted)
            || agent["name"].as_str().map(str::trim).map(str::to_lowercase).as_deref() == Some(lower.as_str())
    });
    let Some(agent) = found else { return Err(format!("No employee is called {wanted}.")); };
    if agent["archived"] == true { return Err(format!("{} is archived.", agent_label(agent))); }
    Ok(agent["id"].as_str().unwrap_or("").to_owned())
}

fn group_arg(args: &Value) -> Result<String, String> {
    args.get("group")
        .or_else(|| args.get("groupId"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "group is required (its id or exact name).".to_owned())
}

/// The first of `keys` present as a non-empty trimmed string. Present but not a
/// string (or null) is refused when a non-string is given; null and blank are
/// absent.
fn optional_arg(args: &Value, keys: &[&str], what: &str) -> Result<Option<String>, String> {
    for key in keys {
        match args.get(*key) {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) => {
                let text = text.trim();
                if !text.is_empty() { return Ok(Some(text.to_owned())); }
            }
            Some(_) => return Err(format!("{what} must be a string.")),
        }
    }
    Ok(None)
}

fn required_arg(args: &Value, keys: &[&str], what: &str) -> Result<String, String> {
    optional_arg(args, keys, what)?.ok_or_else(|| format!("{what} is required."))
}

fn reject_unknown_args(args: &Value, allowed: &[&str], context: &str) -> Result<(), String> {
    let Some(map) = args.as_object() else { return Err(format!("{context} must be an object.")); };
    if let Some(key) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{context} has an unsupported field: {key}."));
    }
    Ok(())
}

/// The outcome of one woken member for `wait_for_group`: a reply after the
/// trigger (the member's own message from its group conversation), or `passed`,
/// `stopped` or `failed` from its newest turn.
fn member_outcome(st: &AppState, group_id: &str, session_id: &str, after_seq: Option<i64>) -> (&'static str, Option<String>) {
    if let Some(after_seq) = after_seq {
        let mut best: Option<(i64, String)> = None;
        let mut before: Option<String> = None;
        for _ in 0..50 {
            let Ok((page, has_more)) = st.db.group_messages_page(group_id, before.as_deref(), 200) else { break };
            let Some(oldest) = page.first().and_then(|message| message["seq"].as_i64()) else { break };
            for message in &page {
                let seq = message["seq"].as_i64().unwrap_or(0);
                if seq <= after_seq { continue; }
                if message["authorKind"] == "agent" && message["memberSessionId"].as_str() == Some(session_id) {
                    let text = message["text"].as_str().unwrap_or("").to_owned();
                    if best.as_ref().is_none_or(|(best_seq, _)| seq < *best_seq) { best = Some((seq, text)); }
                }
            }
            if !has_more || oldest <= after_seq { break; }
            before = page.first().and_then(|message| message["id"].as_str()).map(str::to_owned);
        }
        if let Some((_, reply)) = best { return ("replied", Some(reply)); }
        let turn = st.db.session_detail(session_id).ok().and_then(|detail| detail["turns"].as_array().and_then(|turns| turns.last().cloned()));
        return match turn.as_ref().and_then(|turn| turn["state"].as_str()) {
            Some("completed") => ("passed", None),
            Some("error") => ("failed", None),
            _ => ("stopped", None),
        };
    }
    ("idle", None)
}

/// One read of a wait: whether every member woken by `message_id` (or every
/// current member when it is None) has settled, with each member's state.
pub(crate) async fn settle_check(st: &AppState, group_id: &str, message_id: Option<&str>) -> Result<Value, DispatchError> {
    let group = load_group(st, group_id).await?;
    let trigger_seq = match message_id {
        Some(id) => {
            let message = st.db.group_message_get(group_id, id).map_err(storage_error)?
                .ok_or_else(|| invalid("That message is not in this group."))?;
            message["seq"].as_i64()
        }
        None => None,
    };
    let members = members_of(&group);
    let wake_rows = message_id.and_then(|id| st.groups.wake_record(id));
    let sources: Vec<(String, String, Option<String>, Option<String>)> = match wake_rows {
        Some(rows) => rows.iter().map(|row| (
            row["agentId"].as_str().unwrap_or("").to_owned(),
            row["name"].as_str().unwrap_or("").to_owned(),
            row["conversationId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
            row["error"].as_str().filter(|error| !error.is_empty()).map(str::to_owned),
        )).collect(),
        None => members.iter().map(|member| (
            member.agent_id.clone(),
            member.name.clone(),
            st.db.group_member_session(group_id, &member.agent_id).ok().flatten().and_then(|session| session["id"].as_str().map(str::to_owned)),
            None,
        )).collect(),
    };
    let mut rows = Vec::new();
    let mut all_settled = true;
    for (agent_id, name, conversation, error) in sources {
        let session = conversation.or_else(|| {
            st.db.group_member_session(group_id, &agent_id).ok().flatten().and_then(|session| session["id"].as_str().map(str::to_owned))
        });
        let mut row = json!({"agentId": agent_id, "name": name, "conversationId": session});
        // A wake that failed after its conversation was made never ran: the
        // sentence that says why is the row's answer, not the session's own state.
        if let Some(error) = error {
            row["state"] = json!("unavailable");
            row["status"] = json!("unavailable");
            row["error"] = json!(error);
            rows.push(row);
            continue;
        }
        match session {
            None => {
                row["state"] = json!("unavailable");
                row["status"] = json!("idle");
            }
            Some(sid) => {
                let busy = crate::team::session_busy(st, &sid).await;
                let queued = match message_id {
                    Some(mid) => st.team.has_group_turn(&sid, mid).await,
                    None => st.team.has_queued_group_turn(&sid).await,
                };
                let state = st.db.session_state(&sid).ok().flatten().unwrap_or_else(|| "idle".to_owned());
                if busy || queued { all_settled = false; }
                row["state"] = json!(if queued && !busy { "queued".to_owned() } else { state });
                row["busy"] = json!(busy);
                row["queued"] = json!(queued);
                if !busy && !queued {
                    let (status, reply) = member_outcome(st, group_id, &sid, trigger_seq);
                    row["status"] = json!(status);
                    if let Some(reply) = reply { row["reply"] = json!(crate::external::cap(&reply, 60_000)); }
                } else {
                    row["status"] = json!(if busy { "working" } else { "queued" });
                }
            }
        }
        rows.push(row);
    }
    Ok(json!({"done": all_settled, "groupId": group_id, "messageId": message_id, "members": rows}))
}

pub(crate) fn read_tool_schemas() -> Vec<Value> {
    vec![
        json!({"name":"list_groups","description":"List your groups (the CEO: all): name, id, project, lead, members, archived.","inputSchema":{"type":"object","properties":{"includeArchived":{"type":"boolean","description":"Include archived groups."}},"additionalProperties":false}}),
        json!({"name":"read_group","description":"Read one of your groups (the CEO: any): project, lead, members and each member's state.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."}},"required":["group"],"additionalProperties":false}}),
        json!({"name":"read_group_messages","description":"Read one page of a group's thread, oldest first: id, author, time, text and mentions.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"before":{"type":"string","description":"Return the page before this message id."},"limit":{"type":"integer","minimum":1,"maximum":200,"description":"How many messages (default 50)."}},"required":["group"],"additionalProperties":false}}),
        json!({"name":"send_to_group","description":"Post in a group you belong to, as yourself. Only members you name explicitly are woken; @everyone is refused.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"text":{"type":"string","description":"The message, up to 100,000 characters. Name members like @Ada to wake them."}},"required":["group","text"],"additionalProperties":false}}),
    ]
}

pub(crate) fn manager_tool_schemas() -> Vec<Value> {
    vec![
        json!({"name":"create_group","description":"Propose creating a group. Without Full access it waits for the owner; a group with no project folder chosen always stays a card.","inputSchema":{"type":"object","properties":{"name":{"type":"string","description":"The group name, 1 to 80 characters."},"project":{"type":"string","description":"Project id, exact name or unique tag (optional; the owner chooses if left out)."},"members":{"type":"array","items":{"type":"string"},"description":"Employee names or ids."},"lead":{"type":"string","description":"One member's name or id (optional)."},"preset":{"type":"string","description":"A short preset id (optional)."}},"required":["name"],"additionalProperties":false}}),
        json!({"name":"add_group_member","description":"Propose adding an employee to a group; the owner approves.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"agent":{"type":"string","description":"The employee's name or id."}},"required":["group","agent"],"additionalProperties":false}}),
        json!({"name":"remove_group_member","description":"Propose removing an employee from a group; the owner approves.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"agent":{"type":"string","description":"The employee's name or id."},"mode":{"type":"string","enum":["stop","finish"],"description":"stop cancels their turn; finish (default) lets it end."}},"required":["group","agent"],"additionalProperties":false}}),
        json!({"name":"set_group_lead","description":"Propose making one member the group's lead; the owner approves.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"agent":{"type":"string","description":"A member's name or id."}},"required":["group","agent"],"additionalProperties":false}}),
        json!({"name":"rename_group","description":"Propose renaming a group; the owner approves.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."},"name":{"type":"string","description":"The new name, 1 to 80 characters."}},"required":["group","name"],"additionalProperties":false}}),
        json!({"name":"archive_group","description":"Propose archiving a group; the owner approves. History stays readable.","inputSchema":{"type":"object","properties":{"group":{"type":"string","description":"The group's id or exact name."}},"required":["group"],"additionalProperties":false}}),
    ]
}

/// The employee a conversation belongs to, when it has one. A CEO side
/// conversation carries the Manager's id; a conversation that belongs to no
/// employee (an automation, a troubleshooting run) is nobody's membership.
fn session_agent_id(st: &AppState, session_id: &str) -> Option<String> {
    st.db
        .session_brief(session_id)
        .ok()
        .and_then(|row| row["agentId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned))
}

/// Whether this conversation's own employee is on the group's roster.
fn session_is_member(st: &AppState, session_id: &str, group: &Value) -> bool {
    let Some(agent_id) = session_agent_id(st, session_id) else { return false };
    members_of(group).iter().any(|member| member.agent_id == agent_id)
}

/// The refusal a non-CEO bot gets for a group it does not belong to. It names no
/// member and no message: the thread stays private to its members and the CEO.
const READ_REFUSAL: &str = "Only a member of this group can read it.";

pub(crate) async fn team_list_groups(st: &AppState, session_id: &str, is_manager: bool, args: &Value) -> Result<String, String> {
    let include_archived = match args.get("includeArchived") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool().ok_or("includeArchived must be true or false.")?,
    };
    let listed = rpc(st, "group.list", &json!({"includeArchived": include_archived})).await.map_err(|error| error.1.message)?;
    let mut groups = listed["groups"].as_array().cloned().unwrap_or_default();
    // An ordinary bot sees the groups it is a member of; the CEO sees every one.
    if !is_manager {
        let agent_id = session_agent_id(st, session_id);
        groups.retain(|group| agent_id.as_deref().is_some_and(|id| group["members"].as_array().is_some_and(|members| members.iter().any(|member| member["agentId"] == id))));
    }
    if groups.is_empty() {
        return Ok(if include_archived { "No groups yet.".to_owned() } else { "No open groups. Pass includeArchived: true to see archived ones.".to_owned() });
    }
    let mut lines = vec![format!("{} group{}:", groups.len(), if groups.len() == 1 { "" } else { "s" })];
    for group in &groups {
        let name = group["name"].as_str().unwrap_or("Group");
        let id = group["id"].as_str().unwrap_or("");
        let project = group["projectName"].as_str().filter(|project| !project.is_empty()).unwrap_or("none");
        let lead_id = group["leadAgentId"].as_str().unwrap_or("");
        let members = group["members"].as_array().cloned().unwrap_or_default();
        let lead = members.iter().find(|member| member["agentId"] == lead_id).and_then(|member| member["name"].as_str())
            .or_else(|| (!lead_id.is_empty()).then_some(lead_id))
            .unwrap_or("none");
        let names: Vec<String> = members.iter().map(|member| {
            let name = member["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("(unnamed)");
            if member["archived"] == true { format!("{name} (archived)") } else { name.to_owned() }
        }).collect();
        lines.push(format!(
            "- {name} (id {id}) · project: {project} · lead: {lead} · {} · members: {}",
            if group["archived"] == true { "archived" } else { "open" },
            if names.is_empty() { "none".to_owned() } else { names.join(", ") },
        ));
    }
    Ok(lines.join("\n"))
}

pub(crate) async fn team_read_group(st: &AppState, session_id: &str, is_manager: bool, args: &Value) -> Result<String, String> {
    let wanted = group_arg(args)?;
    let group_id = resolve_group_id(st, &wanted)?;
    let detail = rpc(st, "group.get", &json!({"groupId": group_id})).await.map_err(|error| error.1.message)?;
    let group = &detail["group"];
    // A bot that is not on the roster learns nothing of the group; the CEO reads
    // any group, as the owner's own window does.
    if !is_manager && !session_is_member(st, session_id, group) {
        return Err(READ_REFUSAL.to_owned());
    }
    let name = group["name"].as_str().unwrap_or("Group");
    let id = group["id"].as_str().unwrap_or("");
    let project = group["projectName"].as_str().filter(|project| !project.is_empty()).unwrap_or("none");
    let project_id = group["projectId"].as_str().unwrap_or("");
    let members = group["members"].as_array().cloned().unwrap_or_default();
    let lead_id = group["leadAgentId"].as_str().unwrap_or("");
    let lead = members.iter().find(|member| member["agentId"] == lead_id).and_then(|member| member["name"].as_str())
        .or_else(|| (!lead_id.is_empty()).then_some(lead_id))
        .unwrap_or("none");
    let mut lines = vec![format!(
        "Group \"{name}\" (id {id}) · project: {project} ({project_id}) · lead: {lead}{}",
        if group["archived"] == true { " · archived" } else { "" },
    )];
    if members.is_empty() {
        lines.push("No members.".to_owned());
    } else {
        lines.push("Members:".to_owned());
        for member in &members {
            let member_name = member["name"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("(unnamed)");
            let member_id = member["agentId"].as_str().unwrap_or("");
            let mut line = format!("- {member_name} (id {member_id})");
            if let Some(role) = member["role"].as_str().filter(|role| !role.trim().is_empty()) { line.push_str(&format!(" · {role}")); }
            if member["lead"] == true { line.push_str(" · lead"); }
            if member["archived"] == true { line.push_str(" · archived"); }
            line.push_str(&format!(" · state: {}", member["state"].as_str().unwrap_or("idle")));
            if let Some(conversation) = member["conversationId"].as_str().filter(|id| !id.is_empty()) {
                line.push_str(&format!(" · conversation: {conversation}"));
            }
            lines.push(line);
        }
    }
    Ok(lines.join("\n"))
}

pub(crate) async fn team_read_group_messages(st: &AppState, session_id: &str, is_manager: bool, args: &Value) -> Result<String, String> {
    let wanted = group_arg(args)?;
    let group_id = resolve_group_id(st, &wanted)?;
    if !is_manager {
        let group = st.db.group_get(&group_id).map_err(|error| error.to_string())?;
        if !session_is_member(st, session_id, &group) {
            return Err(READ_REFUSAL.to_owned());
        }
    }
    let mut params = json!({"groupId": group_id});
    if let Some(before) = args.get("before").and_then(Value::as_str).filter(|before| !before.is_empty()) {
        params["before"] = json!(before);
    }
    if let Some(limit) = args.get("limit").filter(|limit| !limit.is_null()) {
        params["limit"] = limit.clone();
    }
    let page = rpc(st, "group.messages", &params).await.map_err(|error| error.1.message)?;
    let group = st.db.group_get(&group_id).map_err(|error| error.to_string())?;
    let group_name = group["name"].as_str().unwrap_or("Group");
    let messages = page["messages"].as_array().cloned().unwrap_or_default();
    let has_more = page["hasMore"] == true;
    let mut lines = vec![format!("Group \"{group_name}\" messages (oldest first; hasMore: {has_more}):")];
    if messages.is_empty() { lines.push("No messages.".to_owned()); }
    for message in &messages {
        let author = match message["authorKind"].as_str() {
            Some("owner") => "Owner".to_owned(),
            Some("agent") => message["agentName"].as_str().filter(|name| !name.trim().is_empty()).map(str::to_owned)
                .unwrap_or_else(|| format!("Agent {}", message["agentId"].as_str().unwrap_or(""))),
            _ => "System".to_owned(),
        };
        let text = clip(message["text"].as_str().unwrap_or(""), 20_000);
        let mentions: Vec<String> = message["mentions"].as_array().cloned().unwrap_or_default().iter().filter_map(|mention| match mention["kind"].as_str() {
            Some("everyone") => Some("@everyone".to_owned()),
            Some("agent") => mention["name"].as_str().filter(|name| !name.is_empty()).map(|name| format!("@{name}")),
            _ => None,
        }).collect();
        let mut line = format!(
            "[seq {} · id {} · {}] {author}: {text}",
            message["seq"], message["id"].as_str().unwrap_or(""), message["createdAt"].as_str().unwrap_or(""),
        );
        if !mentions.is_empty() { line.push_str(&format!(" (mentions: {})", mentions.join(", "))); }
        lines.push(line);
    }
    Ok(lines.join("\n"))
}

pub(crate) async fn team_send_to_group(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let wanted = group_arg(args)?;
    let group_id = resolve_group_id(st, &wanted)?;
    let text = args.get("text").and_then(Value::as_str).ok_or("text is required.")?;
    let result = send_as_bot(st, session_id, &json!({"groupId": group_id, "text": text})).await.map_err(|error| error.1.message)?;
    let group = st.db.group_get(&group_id).ok();
    let group_name = group.as_ref().and_then(|group| group["name"].as_str()).unwrap_or("the group").to_owned();
    let author_id = st.db.session_detail(session_id).ok().and_then(|row| row["agentId"].as_str().map(str::to_owned));
    let author = author_id.as_deref().and_then(|id| bot_name(st, id)).unwrap_or_else(|| "you".to_owned());
    let message_id = result["message"]["id"].as_str().unwrap_or("");
    let woken = result["woken"].as_array().cloned().unwrap_or_default();
    let mut lines = vec![format!("Posted in group \"{group_name}\" as {author} (message {message_id}).")];
    if woken.is_empty() {
        lines.push("No member was named, so no one was woken. Mention a member by name to wake them.".to_owned());
    } else {
        lines.push("Woken:".to_owned());
        for row in &woken {
            let name = row["name"].as_str().unwrap_or("A member");
            let state = row["state"].as_str().unwrap_or("queued");
            let mut line = format!("- {name}: {state}");
            if let Some(error) = row["error"].as_str().filter(|error| !error.is_empty()) { line.push_str(&format!(" ({error})")); }
            lines.push(line);
        }
    }
    for notice in result["systemMessages"].as_array().cloned().unwrap_or_default() {
        if let Some(text) = notice["text"].as_str().filter(|text| !text.is_empty()) { lines.push(format!("Note: {text}")); }
    }
    Ok(lines.join("\n"))
}

async fn propose_group_action(st: &AppState, session_id: &str, action: &str, args: &Value) -> Result<String, String> {
    let manager = crate::proposals::manager_of_session(st, session_id)?;
    let (payload, title, detail, allow_full_access) = match action {
        "create" => {
            reject_unknown_args(args, &["name", "project", "projectId", "members", "memberIds", "lead", "leadId", "preset"], "create_group")?;
            let name = valid_group_name(args.get("name")).map_err(|error| error.1.message)?;
            let (project_id, project_name, folder_ready) = match optional_arg(args, &["project", "projectId"], "project")? {
                Some(wanted) => {
                    let project = crate::team::project_named(st, &wanted)?;
                    let id = project["id"].as_str().unwrap_or("").to_owned();
                    let folder_ready = project["path"].as_str().filter(|path| !path.is_empty()).is_some_and(|path| Path::new(path).is_dir());
                    (Some(id), project["name"].as_str().filter(|name| !name.is_empty()).map(str::to_owned), folder_ready)
                }
                None => (None, None, false),
            };
            let member_values = match args.get("members").or_else(|| args.get("memberIds")) {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) => items.clone(),
                Some(_) => return Err("members must be a list of employee names or ids.".to_owned()),
            };
            let mut member_ids: Vec<String> = Vec::new();
            for value in member_values {
                let wanted = value.as_str().map(str::trim).filter(|value| !value.is_empty()).ok_or("Each member must be an employee name or id.")?;
                let id = resolve_agent_id(st, wanted)?;
                if !member_ids.contains(&id) { member_ids.push(id); }
            }
            // The card is refused here rather than raised to fail after approval.
            if member_ids.len() > MAX_MEMBERS {
                return Err(format!("A group can have at most {MAX_MEMBERS} members."));
            }
            let lead_id = match optional_arg(args, &["lead", "leadId"], "lead")? {
                Some(wanted) => {
                    let id = resolve_agent_id(st, &wanted)?;
                    if !member_ids.contains(&id) { return Err("The lead must be a member of the group.".to_owned()); }
                    Some(id)
                }
                None => None,
            };
            let preset = optional_preset(args.get("preset")).map_err(|error| error.1.message)?;
            let member_names: Vec<String> = member_ids.iter().filter_map(|id| bot_name(st, id)).collect();
            let mut payload = json!({"action":"create","name":name,"memberIds":member_ids,"preset":preset});
            if let Some(project_id) = &project_id { payload["projectId"] = json!(project_id); }
            if let Some(project_name) = &project_name { payload["projectName"] = json!(project_name); }
            if let Some(lead_id) = &lead_id { payload["leadId"] = json!(lead_id); }
            let detail = match (&project_name, member_names.is_empty()) {
                (Some(project), false) => Some(format!("In {project} · {}", member_names.join(", "))),
                (Some(project), true) => Some(format!("In {project}")),
                (None, false) => Some(member_names.join(", ")),
                (None, true) => None,
            };
            (payload, format!("Create the group \"{name}\""), detail, folder_ready)
        }
        "add_member" => {
            reject_unknown_args(args, &["group", "groupId", "agent", "agentId"], "add_group_member")?;
            let group_wanted = required_arg(args, &["group", "groupId"], "group")?;
            let group_id = resolve_group_id(st, &group_wanted)?;
            let group = load_group(st, &group_id).await.map_err(|error| error.1.message)?;
            ensure_open(&group).map_err(|error| error.1.message)?;
            let agent_wanted = required_arg(args, &["agent", "agentId"], "agent")?;
            let agent_id = resolve_agent_id(st, &agent_wanted)?;
            let group_name = group["name"].as_str().unwrap_or("the group").to_owned();
            let agent_name = bot_name(st, &agent_id).unwrap_or_else(|| agent_wanted.to_owned());
            if group["members"].as_array().is_some_and(|members| members.iter().any(|member| member["agentId"] == agent_id.as_str())) {
                return Ok(format!("{agent_name} is already in the group \"{group_name}\"."));
            }
            // A full group is refused before a card exists, so no card can only fail.
            if group["members"].as_array().is_some_and(|members| members.len() >= MAX_MEMBERS) {
                return Err(format!("A group can have at most {MAX_MEMBERS} members."));
            }
            let payload = json!({"action":"add_member","groupId":group_id,"groupName":group_name,"agentId":agent_id,"agentName":agent_name});
            (payload, format!("Add {agent_name} to the group \"{group_name}\""), None, true)
        }
        "remove_member" => {
            reject_unknown_args(args, &["group", "groupId", "agent", "agentId", "mode"], "remove_group_member")?;
            let group_wanted = required_arg(args, &["group", "groupId"], "group")?;
            let group_id = resolve_group_id(st, &group_wanted)?;
            let group = load_group(st, &group_id).await.map_err(|error| error.1.message)?;
            ensure_open(&group).map_err(|error| error.1.message)?;
            let agent_wanted = required_arg(args, &["agent", "agentId"], "agent")?;
            let mode = match args.get("mode") {
                None | Some(Value::Null) => "finish",
                Some(Value::String(mode)) if mode == "stop" || mode == "finish" => mode.as_str(),
                Some(_) => return Err("mode must be \"stop\" or \"finish\".".to_owned()),
            };
            let group_name = group["name"].as_str().unwrap_or("the group").to_owned();
            // Resolved against the group's own roster, which keeps its archived
            // members: an employee archived since joining can still be removed.
            let wanted = agent_wanted.trim().trim_start_matches('@').trim();
            let lower = wanted.to_lowercase();
            let Some(member) = members_of(&group).into_iter().find(|member| {
                member.agent_id == wanted || member.name.trim().to_lowercase() == lower
            }) else {
                return Err(format!("{wanted} is not in the group \"{group_name}\"."));
            };
            let agent_id = member.agent_id;
            let agent_name = if member.name.trim().is_empty() { bot_name(st, &agent_id).unwrap_or_else(|| wanted.to_owned()) } else { member.name };
            let payload = json!({"action":"remove_member","groupId":group_id,"groupName":group_name,"agentId":agent_id,"agentName":agent_name,"mode":mode});
            let detail = Some(if mode == "stop" { "Stops their running turn.".to_owned() } else { "Lets their current turn finish.".to_owned() });
            (payload, format!("Remove {agent_name} from the group \"{group_name}\""), detail, true)
        }
        "set_lead" => {
            reject_unknown_args(args, &["group", "groupId", "agent", "agentId"], "set_group_lead")?;
            let group_wanted = required_arg(args, &["group", "groupId"], "group")?;
            let group_id = resolve_group_id(st, &group_wanted)?;
            let group = load_group(st, &group_id).await.map_err(|error| error.1.message)?;
            ensure_open(&group).map_err(|error| error.1.message)?;
            let agent_wanted = required_arg(args, &["agent", "agentId"], "agent")?;
            let agent_id = resolve_agent_id(st, &agent_wanted)?;
            let group_name = group["name"].as_str().unwrap_or("the group").to_owned();
            let agent_name = bot_name(st, &agent_id).unwrap_or_else(|| agent_wanted.to_owned());
            let Some(member) = members_of(&group).into_iter().find(|member| member.agent_id == agent_id) else {
                return Err("The lead must be a member of the group.".to_owned());
            };
            if member.archived { return Err(format!("{agent_name} is archived.")); }
            if group["leadAgentId"].as_str() == Some(agent_id.as_str()) {
                return Ok(format!("{agent_name} is already the lead of the group \"{group_name}\"."));
            }
            let payload = json!({"action":"set_lead","groupId":group_id,"groupName":group_name,"agentId":agent_id,"agentName":agent_name});
            (payload, format!("Make {agent_name} the lead of the group \"{group_name}\""), None, true)
        }
        "rename" => {
            reject_unknown_args(args, &["group", "groupId", "name"], "rename_group")?;
            let group_wanted = required_arg(args, &["group", "groupId"], "group")?;
            let group_id = resolve_group_id(st, &group_wanted)?;
            let group = load_group(st, &group_id).await.map_err(|error| error.1.message)?;
            ensure_open(&group).map_err(|error| error.1.message)?;
            let name = valid_group_name(args.get("name")).map_err(|error| error.1.message)?;
            let old_name = group["name"].as_str().unwrap_or("the group").to_owned();
            if old_name == name { return Ok(format!("The group is already called \"{name}\".")); }
            let payload = json!({"action":"rename","groupId":group_id,"groupName":old_name,"name":name});
            (payload, format!("Rename the group \"{old_name}\" to \"{name}\""), None, true)
        }
        "archive" => {
            reject_unknown_args(args, &["group", "groupId"], "archive_group")?;
            let group_wanted = required_arg(args, &["group", "groupId"], "group")?;
            let group_id = resolve_group_id(st, &group_wanted)?;
            let group = load_group(st, &group_id).await.map_err(|error| error.1.message)?;
            let group_name = group["name"].as_str().unwrap_or("the group").to_owned();
            if group["archived"] == true { return Ok(format!("The group \"{group_name}\" is already archived.")); }
            let payload = json!({"action":"archive","groupId":group_id,"groupName":group_name});
            (payload, format!("Archive the group \"{group_name}\""), None, true)
        }
        _ => return Err("Unknown group action.".to_owned()),
    };
    let recorded = crate::proposals::create_proposal_with(st, session_id, &manager, "group", payload, title, detail, allow_full_access).await?;
    Ok(recorded.text())
}

pub(crate) async fn team_create_group(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "create", args).await
}
pub(crate) async fn team_add_group_member(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "add_member", args).await
}
pub(crate) async fn team_remove_group_member(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "remove_member", args).await
}
pub(crate) async fn team_set_group_lead(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "set_lead", args).await
}
pub(crate) async fn team_rename_group(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "rename", args).await
}
pub(crate) async fn team_archive_group(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    propose_group_action(st, session_id, "archive", args).await
}

pub(crate) fn describe_proposal(payload: &Value) -> String {
    let name = payload["name"].as_str().unwrap_or("a group");
    let group = payload["groupName"].as_str().unwrap_or("a group");
    let agent = payload["agentName"].as_str().unwrap_or("an employee");
    match payload["action"].as_str().unwrap_or("") {
        "create" => format!("create group \"{name}\""),
        "add_member" => format!("add {agent} to the group \"{group}\""),
        "remove_member" => format!("remove {agent} from the group \"{group}\""),
        "set_lead" => format!("make {agent} the lead of the group \"{group}\""),
        "rename" => format!("rename the group \"{group}\" to \"{name}\""),
        "archive" => format!("archive the group \"{group}\""),
        _ => "change a group".to_owned(),
    }
}

/// Applies an approved CEO group proposal through the same handlers the window
/// uses. A create with no chosen project folder refuses and leaves the card
/// pending, like a new project without a folder.
pub(crate) async fn apply_proposal(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    match payload["action"].as_str().unwrap_or("") {
        "create" => {
            let name = valid_group_name(payload.get("name"))?;
            let project_ref = payload["projectId"].as_str().filter(|value| !value.is_empty())
                .or_else(|| payload["project"].as_str().filter(|value| !value.is_empty()))
                .ok_or_else(|| invalid("Choose a project with a folder for the new group."))?;
            let project = crate::team::project_named(st, project_ref).map_err(|message| invalid(&message))?;
            let project_id = project["id"].as_str().unwrap_or("").to_owned();
            if project["path"].as_str().map(PathBuf::from).filter(|path| path.is_dir()).is_none() {
                return Err(invalid("Choose a project with a folder for the new group."));
            }
            let member_ids = match payload.get("memberIds") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) => items.iter()
                    .map(|item| item.as_str().filter(|id| !id.is_empty()).map(str::to_owned).ok_or_else(|| invalid("memberIds must be a list of employee ids.")))
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(invalid("memberIds must be a list of employee ids.")),
            };
            let mut params = json!({"name": name, "projectId": project_id, "memberIds": member_ids, "leadId": Value::Null});
            if let Some(lead) = payload["leadId"].as_str().filter(|id| !id.is_empty()) { params["leadId"] = json!(lead); }
            if let Some(preset) = payload.get("preset").filter(|preset| preset.is_string()) { params["preset"] = preset.clone(); }
            let result = rpc(st, "group.create", &params).await?;
            let group_name = result["group"]["name"].as_str().unwrap_or(&name).to_owned();
            Ok((result, format!("created group {group_name}")))
        }
        "add_member" => {
            let group_id = payload["groupId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no group."))?;
            let agent_id = payload["agentId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no employee."))?;
            let result = rpc(st, "group.members.add", &json!({"groupId": group_id, "agentId": agent_id})).await?;
            let group = payload["groupName"].as_str().unwrap_or("the group");
            let agent = payload["agentName"].as_str().unwrap_or("the employee");
            Ok((result, format!("added {agent} to the group {group}")))
        }
        "remove_member" => {
            let group_id = payload["groupId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no group."))?;
            let agent_id = payload["agentId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no employee."))?;
            let mode = payload["mode"].as_str().unwrap_or("finish");
            if !matches!(mode, "stop" | "finish") { return Err(invalid("mode must be \"stop\" or \"finish\".")); }
            let result = rpc(st, "group.members.remove", &json!({"groupId": group_id, "agentId": agent_id, "mode": mode})).await?;
            let group = payload["groupName"].as_str().unwrap_or("the group");
            let agent = payload["agentName"].as_str().unwrap_or("the employee");
            Ok((result, format!("removed {agent} from the group {group}")))
        }
        "set_lead" => {
            let group_id = payload["groupId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no group."))?;
            let agent_id = payload["agentId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no employee."))?;
            let result = rpc(st, "group.setLead", &json!({"groupId": group_id, "agentId": agent_id})).await?;
            let group = payload["groupName"].as_str().unwrap_or("the group");
            let agent = payload["agentName"].as_str().unwrap_or("the employee");
            Ok((result, format!("made {agent} the lead of the group {group}")))
        }
        "rename" => {
            let group_id = payload["groupId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no group."))?;
            let name = valid_group_name(payload.get("name"))?;
            let result = rpc(st, "group.rename", &json!({"groupId": group_id, "name": name})).await?;
            let old = payload["groupName"].as_str().unwrap_or("the group");
            Ok((result, format!("renamed the group {old} to {name}")))
        }
        "archive" => {
            let group_id = payload["groupId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("The proposal names no group."))?;
            let result = rpc(st, "group.archive", &json!({"groupId": group_id})).await?;
            let group = payload["groupName"].as_str().unwrap_or("the group");
            Ok((result, format!("archived the group {group}")))
        }
        _ => Err(invalid("That group proposal action is not supported.")),
    }
}
