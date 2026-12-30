//! One reader for every conversation surface (29 December 2026, lane C;
//! reworked 30 December 2026 after the Director's review).
//!
//! The in-app team tools, the external MCP and linked computers all read a
//! conversation through this module. Its default view is `answers`: the
//! owner's messages and each turn's final answer, with the tool steps between
//! them folded into one count line. `outline` is one line a turn, `turn` is one
//! turn with its text and step titles, and `full` is the old item page. Every
//! reply carries `approxTokens`, `truncated`, `nextCursor` and `totalTurns`,
//! is capped (8 KB by default, `maxTokens` up to the old 48 KB cap), and is
//! read through bounded storage queries (`retinue-storage` `session_read.rs`).
//!
//! Messages with no turn (`turn_id` NULL: imported or handed-over history) are
//! shown as synthetic earliest turns (`history:<message id>`) with their own
//! working cursor.
//!
//! Text passes the same redaction as machine reads: tool titles go through
//! `remote::policy::safe_tool_title` (host paths cut, secrets hidden) and
//! message text through the connector secret patterns.

use crate::{AppState, DispatchError};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// The default cap: about 2,000 tokens, 8 KB of JSON.
pub const DEFAULT_MAX_TOKENS: usize = 2_000;
/// The largest cap a caller may ask for: the 48 KB `read_conversation` cap of
/// 2026, about 12,000 tokens.
pub const MAX_TOKENS_LIMIT: usize = 12_000;
/// Characters per token for the rough estimate every reply carries.
const BYTES_PER_TOKEN: usize = 4;
/// The smallest envelope a reply can have and still name its fields.
const MIN_BYTES: usize = 512;
/// Turns read per bounded batch.
const TURN_BATCH: usize = 24;
/// The longest request line an outline row carries.
const OUTLINE_REQUEST_CHARS: usize = 120;
/// The old per-message cap of the external item page.
const LEGACY_MESSAGE_CHARS: usize = 30_000;
/// The old per-field tool detail cap for a linked machine's work log.
const LEGACY_TOOL_DETAIL_CHARS: usize = 4_000;
/// How many step titles a `turn` view keeps beside its count line.
const TURN_STEP_TITLES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum View {
    #[default]
    Answers,
    Outline,
    Turn,
    Full,
}

impl View {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            View::Answers => "answers",
            View::Outline => "outline",
            View::Turn => "turn",
            View::Full => "full",
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "answers" => Ok(View::Answers),
            "outline" => Ok(View::Outline),
            "turn" => Ok(View::Turn),
            "full" => Ok(View::Full),
            _ => Err("view must be answers, outline, turn or full.".to_owned()),
        }
    }
}

/// What one read asks for.
#[derive(Clone, Debug)]
pub(crate) struct ReadArgs {
    pub view: View,
    pub turn_id: Option<String>,
    pub find: Option<String>,
    pub cursor: Option<String>,
    pub max_tokens: usize,
    pub keep_tool_detail: bool,
}

impl ReadArgs {
    /// Reads the shared argument names. `default_view` is `answers` everywhere.
    pub(crate) fn parse(args: &Value, default_view: View, keep_tool_detail: bool) -> Result<Self, String> {
        let view = match args.get("view") {
            None | Some(Value::Null) => default_view,
            Some(Value::String(text)) => View::parse(text)?,
            Some(_) => return Err("view must be a string.".to_owned()),
        };
        let text_field = |key: &str, max: usize| -> Result<Option<String>, String> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) => {
                    let text = text.trim();
                    if text.is_empty() {
                        return Ok(None);
                    }
                    if text.chars().count() > max {
                        return Err(format!("{key} must be at most {max} characters."));
                    }
                    Ok(Some(text.to_owned()))
                }
                Some(_) => Err(format!("{key} must be a string.")),
            }
        };
        let turn_id = text_field("turnId", 200)?;
        let find = text_field("find", 200)?;
        let cursor = text_field("cursor", 200)?;
        let max_tokens = match args.get("maxTokens") {
            None | Some(Value::Null) => DEFAULT_MAX_TOKENS,
            Some(value) => match value.as_u64() {
                Some(tokens) if tokens > 0 => (tokens as usize).clamp(64, MAX_TOKENS_LIMIT),
                _ => return Err(format!("maxTokens must be a whole number from 1 to {MAX_TOKENS_LIMIT}.")),
            },
        };
        if view == View::Turn && find.is_none() && turn_id.is_none() {
            return Err("turnId is required for view turn.".to_owned());
        }
        Ok(Self { view, turn_id, find, cursor, max_tokens, keep_tool_detail })
    }
}

fn bytes_of(value: &Value) -> usize {
    serde_json::to_vec(value).map(|bytes| bytes.len()).unwrap_or(0)
}

fn approx_tokens(bytes: usize) -> usize {
    bytes.div_ceil(BYTES_PER_TOKEN).max(1)
}

fn bytes_limit(max_tokens: usize) -> usize {
    (max_tokens.max(64).saturating_mul(BYTES_PER_TOKEN)).max(MIN_BYTES)
}

/// At most `max` characters, never splitting one.
fn take_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_owned() } else { text.chars().take(max).collect() }
}

/// One flat line, cut on a character boundary with an ellipsis.
fn one_line(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max { flat } else { format!("{}…", take_chars(&flat, max.saturating_sub(1))) }
}

/// Secret shapes masked, the same patterns connector output and messages use.
fn clean_text(text: &str) -> String {
    crate::connectors::redact_text(text, None)
}

/// A short safe line for a title-like position: secret shapes masked, host
/// paths cut to their last two segments, bounded length.
fn safe_snippet(text: &str, max: usize) -> String {
    let flat = one_line(&clean_text(text), max);
    crate::remote::policy::safe_tool_title(&flat)
}

fn safe_title(title: &str) -> String {
    crate::remote::policy::safe_tool_title(title)
}

/// Whether a `user` message's meta marks it as written by Retinue rather than
/// typed by the owner: a prompt path, retry, continuation, teammate, group,
/// task, schedule, channel, MCP client, handoff or continuation notice. One
/// function so `handoff::owner_typed` and any future caller agree.
pub(crate) fn retinue_written_user_meta(meta: &Value) -> bool {
    if meta["origin"].is_object() { return true; }
    if meta["channel"].as_str().is_some_and(|channel| !channel.is_empty()) { return true; }
    retinue_written_user_kind(meta["kind"].as_str().unwrap_or(""))
}

/// Every kind of `user` message Retinue writes itself (a prompt path, retry,
/// continuation, teammate, group, task, schedule, channel or handoff notice).
pub(crate) fn retinue_written_user_kind(kind: &str) -> bool {
    matches!(
        kind,
        "automation"
            | "task"
            | "blob_message"
            | "blob_reply"
            | "blob_update"
            | "group_turn"
            | "question_answer"
            | "auto_retry"
            | "auto_resend"
            | "empty_turn_continuation"
            | "watchdog_continuation"
            | "auto_continue"
            | "channel"
            | "handoff"
            | "branched"
            | "context_reset"
            | "steer"
            | "delegation"
            | "mcp"
    )
}

/// The category a step counts under in an `answers` line (kept for the test
/// fixture; storage groups categories in SQL).
#[cfg(test)]
fn step_category(kind: &str, title: &str) -> &'static str {
    let kind = kind.to_ascii_lowercase();
    let command = ["commandexecution", "exec", "execute", "shell", "bash", "command", "terminal"];
    let edit = ["edit", "write", "file_edit", "file_write", "filechange", "notebookedit", "apply_patch", "patch"];
    let search = ["websearch", "search", "web_search", "fetch", "webfetch", "codesearch", "grep", "glob"];
    let read = ["read", "imageview", "notebook_read", "notebookread", "list", "ls"];
    if command.contains(&kind.as_str()) { return "commands"; }
    if edit.contains(&kind.as_str()) { return "edits"; }
    if search.contains(&kind.as_str()) { return "searches"; }
    if read.contains(&kind.as_str()) { return "reads"; }
    let lower = title.to_ascii_lowercase();
    if lower.starts_with("searched") { return "searches"; }
    if lower.starts_with("ran ") { return "commands"; }
    if lower.starts_with("edited") || lower.starts_with("wrote") || lower.starts_with("worked on") { return "edits"; }
    if lower.starts_with("read ") { return "reads"; }
    "other"
}

#[cfg(test)]
fn step_summary(tools: &[Value]) -> String {
    let mut counts: HashMap<String, i64> = HashMap::new();
    for tool in tools {
        let category = step_category(tool["kind"].as_str().unwrap_or(""), tool["title"].as_str().unwrap_or(""));
        *counts.entry(category.to_owned()).or_default() += 1;
    }
    step_summary_of(&counts)
}

/// The one count line that replaces the tool steps of a turn, from the grouped
/// counts ("14 steps: 8 commands, 4 edits, 2 searches").
fn step_summary_of(counts: &HashMap<String, i64>) -> String {
    let total: i64 = counts.values().sum();
    if total <= 0 { return String::new(); }
    let mut parts: Vec<String> = Vec::new();
    for (category, one, many) in [
        ("commands", "command", "commands"),
        ("edits", "edit", "edits"),
        ("searches", "search", "searches"),
        ("reads", "read", "reads"),
        ("other", "other", "other"),
    ] {
        let count = counts.get(category).copied().unwrap_or(0);
        if count > 0 {
            parts.push(format!("{count} {}", if count == 1 { one } else { many }));
        }
    }
    format!("{total} {}: {}", if total == 1 { "step" } else { "steps" }, parts.join(", "))
}

/// One short line for a turn that did not complete.
fn failure_line(turn: &Value) -> String {
    let state = turn["state"].as_str().unwrap_or("");
    let message = match turn["failureClass"].as_str() {
        Some(class) => crate::failure_public_message(class).to_owned(),
        None => turn["failureMessage"].as_str().unwrap_or("The turn could not be completed.").to_owned(),
    };
    match state {
        "error" => format!("Failed: {}", one_line(&clean_text(&message), 160)),
        "cancelled" => "Stopped before it finished.".to_owned(),
        "limited" => "Stopped at the usage limit.".to_owned(),
        "running" | "starting" => "Still working.".to_owned(),
        "" => "Ended without an answer.".to_owned(),
        other => format!("Ended: {other}"),
    }
}

/// Everything the reader needs for one turn in the compact views.
struct TurnData {
    pub turn: Value,
    /// The owner's (`user`) messages of the turn, in order.
    pub owners: Vec<Value>,
    /// The turn's last non-empty assistant message, when there is one.
    pub answer: Option<Value>,
    /// All messages of the turn, loaded only for the `turn` view and history groups.
    pub messages: Vec<Value>,
    /// Step counts by category, summed from `GROUP BY`.
    pub step_counts: HashMap<String, i64>,
    pub files: i64,
}

impl TurnData {
    fn id(&self) -> &str {
        self.turn["id"].as_str().unwrap_or("")
    }
    fn step_total(&self) -> i64 {
        self.step_counts.values().sum()
    }
}

/// Loads the compact summary of a batch of turns: owner messages, each turn's
/// last assistant answer, grouped step counts and file counts. No list cap can
/// hide an answer or a step count.
fn load_turn_summaries(st: &AppState, session_id: &str, turns: Vec<Value>) -> Result<Vec<TurnData>, String> {
    let ids: Vec<String> = turns.iter().filter_map(|turn| turn["id"].as_str().map(str::to_owned)).collect();
    let owners = st.db.session_reader_owner_messages(session_id, &ids).map_err(|error| error.to_string())?;
    let answers = st.db.session_reader_final_answers(session_id, &ids).map_err(|error| error.to_string())?;
    let counts = st.db.session_reader_step_counts(session_id, &ids).map_err(|error| error.to_string())?;
    let files = st.db.session_reader_file_counts(session_id, &ids).map_err(|error| error.to_string())?;
    let mut owners_by: HashMap<String, Vec<Value>> = HashMap::new();
    for message in owners {
        owners_by.entry(message["turnId"].as_str().unwrap_or("").to_owned()).or_default().push(message);
    }
    let mut answers_by: HashMap<String, Value> = HashMap::new();
    for message in answers {
        answers_by.entry(message["turnId"].as_str().unwrap_or("").to_owned()).or_insert(message);
    }
    let mut counts_by: HashMap<String, HashMap<String, i64>> = HashMap::new();
    for row in counts {
        let turn = row["turnId"].as_str().unwrap_or("").to_owned();
        let category = row["category"].as_str().unwrap_or("other").to_owned();
        *counts_by.entry(turn).or_default().entry(category).or_default() += row["count"].as_i64().unwrap_or(0);
    }
    let files_by: HashMap<String, i64> = files.iter().map(|row| (row["turnId"].as_str().unwrap_or("").to_owned(), row["count"].as_i64().unwrap_or(0))).collect();
    Ok(turns
        .into_iter()
        .map(|turn| {
            let id = turn["id"].as_str().unwrap_or("").to_owned();
            TurnData {
                owners: owners_by.remove(&id).unwrap_or_default(),
                answer: answers_by.remove(&id),
                messages: Vec::new(),
                step_counts: counts_by.remove(&id).unwrap_or_default(),
                files: files_by.get(&id).copied().unwrap_or(0),
                turn,
            }
        })
        .collect())
}

fn message_text(message: &Value) -> String {
    let text = clean_text(message["content"].as_str().unwrap_or(""));
    if message["contentClipped"] == true { format!("{}…", take_chars(&text, text.chars().count().saturating_sub(1))) } else { text }
}

/// The `answers` view of one turn: owner messages, the turn's final answer, one
/// count line for its steps, and one short line when it did not finish.
fn answers_turn(turn: &TurnData) -> Value {
    let mut out = json!({
        "turnId": turn.id(),
        "when": turn.turn["createdAt"],
        "outcome": turn.turn["state"],
    });
    let mut messages: Vec<Value> = Vec::new();
    for message in &turn.owners {
        messages.push(json!({"role": "user", "text": message_text(message)}));
    }
    if let Some(answer) = turn.answer.as_ref().filter(|answer| answer["content"].as_str().is_some_and(|text| !text.trim().is_empty())) {
        messages.push(json!({"role": "assistant", "text": message_text(answer)}));
    }
    if !messages.is_empty() { out["messages"] = json!(messages); }
    let steps = step_summary_of(&turn.step_counts);
    if !steps.is_empty() { out["steps"] = json!(steps); }
    let state = turn.turn["state"].as_str().unwrap_or("");
    if !matches!(state, "" | "completed") { out["line"] = json!(failure_line(&turn.turn)); }
    out
}

/// The `outline` view of one turn: one small row.
fn outline_turn(number: i64, turn: &TurnData) -> Value {
    let request = match turn.owners.first().map(message_text).filter(|text| !text.trim().is_empty()) {
        Some(text) => safe_snippet(&text, OUTLINE_REQUEST_CHARS),
        None => String::new(),
    };
    let mut out = json!({
        "number": number,
        "turnId": turn.id(),
        "when": turn.turn["createdAt"],
        "request": request,
        "outcome": turn.turn["state"],
        "steps": turn.step_total(),
        "filesChanged": turn.files,
    });
    let state = turn.turn["state"].as_str().unwrap_or("");
    if !matches!(state, "" | "completed") { out["line"] = json!(failure_line(&turn.turn)); }
    out
}

/// Shrinks a compact turn value (`answers`/`outline`) until it fits `allowance`
/// bytes, marking what was cut and how to read on.
fn shrink_turn(mut value: Value, allowance: usize, note: &str) -> Value {
    let mut attempts = 0;
    while bytes_of(&value) > allowance && attempts < 16 {
        attempts += 1;
        let current = bytes_of(&value);
        let scale = (allowance as f64 / current as f64 * 0.9).clamp(0.05, 0.95);
        let cut = |text: &str| -> Option<String> {
            let len = text.chars().count();
            if len <= 24 { return None; }
            let target = ((len as f64 * scale) as usize).max(24);
            if target >= len { return None; }
            Some(format!("{}…", take_chars(text, target)))
        };
        let mut changed = false;
        if let Some(text) = value["text"].as_str().and_then(&cut) {
            value["text"] = json!(text);
            changed = true;
        }
        if let Some(messages) = value["messages"].as_array_mut() {
            for message in messages.iter_mut() {
                if let Some(text) = message["text"].as_str().and_then(&cut) {
                    message["text"] = json!(text);
                    changed = true;
                }
            }
        }
        if changed {
            value["cut"] = json!(true);
            value["note"] = json!(note);
            continue;
        }
        if let Some(messages) = value["messages"].as_array_mut().filter(|messages| messages.len() > 1) {
            messages.truncate(1);
            value["cut"] = json!(true);
            value["note"] = json!(note);
            continue;
        }
        break;
    }
    value
}

/// Packs turn values (newest first from storage) into one bounded page.
#[allow(clippy::too_many_arguments)]
fn pack_turns(view: View, session_id: &str, total: i64, limit_bytes: usize, mut selected: Vec<Value>, next: Option<String>, cut: bool, has_older: bool) -> Value {
    let oldest_id = selected.last().and_then(|turn| turn["turnId"].as_str()).filter(|id| !id.is_empty()).map(str::to_owned);
    let next_cursor = if has_older { next.or(oldest_id) } else { None };
    let truncated = next_cursor.is_some() || cut;
    selected.reverse();
    let mut reply = json!({
        "sessionId": session_id,
        "view": view.as_str(),
        "turns": selected,
        "approxTokens": 0,
        "truncated": truncated,
        "nextCursor": next_cursor,
        "totalTurns": total,
    });
    let bytes = bytes_of(&reply);
    reply["approxTokens"] = json!(approx_tokens(bytes));
    if bytes > limit_bytes {
        reply["truncated"] = json!(true);
        reply["note"] = json!("The page is larger than requested; raise maxTokens or read one turn at a time.");
    }
    reply
}

/// The longest cursor a reply can carry.
const CURSOR_RESERVE: &str = "v1:000000000000000000000000000000000000000000000000000000000000000000000000";

/// Tries to add one turn value to the page being packed. Returns false when the
/// page is full (the caller then stops, keeping `has_older` true).
#[allow(clippy::too_many_arguments)]
fn try_push_turn(view: View, session_id: &str, total: i64, limit_bytes: usize, selected: &mut Vec<Value>, value: Value, cursor_id: &str, cut: &mut bool) -> bool {
    let mut trial = selected.clone();
    trial.push(value.clone());
    trial.reverse();
    let mut envelope = json!({
        "sessionId": session_id,
        "view": view.as_str(),
        "turns": trial,
        "approxTokens": 0,
        "truncated": true,
        "nextCursor": if cursor_id.is_empty() { CURSOR_RESERVE } else { cursor_id },
        "totalTurns": total,
    });
    envelope["approxTokens"] = json!(approx_tokens(bytes_of(&envelope)));
    if bytes_of(&envelope) <= limit_bytes {
        selected.push(value);
        return true;
    }
    if !selected.is_empty() { return false; }
    let overhead = bytes_of(&json!({
        "sessionId": session_id, "view": view.as_str(), "turns": [], "approxTokens": 0,
        "truncated": true, "nextCursor": CURSOR_RESERVE, "totalTurns": total,
    }));
    let allowance = limit_bytes.saturating_sub(overhead);
    let note = match view {
        View::Outline => "Cut to fit; read this turn with view turn for its text.",
        _ => "Cut to fit; read this turn with view turn and its turnId, or raise maxTokens.",
    };
    selected.push(shrink_turn(value, allowance, note));
    *cut = true;
    true
}

/// One message's place in a synthetic history turn: id and role only, no text.
struct HistoryMember {
    id: String,
    role: String,
}

/// One synthetic earliest turn made of messages with no `turn_id`. Grouping
/// reads only the lightweight index; message text is loaded for the specific
/// groups a page shows (`history_turn_data`).
struct HistoryGroup {
    id: String,
    turn: Value,
    members: Vec<HistoryMember>,
}

/// Groups orphan messages into synthetic turns from their ids and roles: each
/// owner message starts one; messages before the first owner message make one
/// earlier group.
fn history_groups(st: &AppState, session_id: &str) -> Result<Vec<HistoryGroup>, String> {
    let index = st.db.session_reader_orphan_index(session_id).map_err(|error| error.to_string())?;
    let mut groups: Vec<HistoryGroup> = Vec::new();
    for message in index {
        let id = message["id"].as_str().unwrap_or("m").to_owned();
        let role = message["role"].as_str().unwrap_or("").to_owned();
        let starts = role == "user" || groups.is_empty();
        let created = message["createdAt"].clone();
        if starts {
            let turn_id = format!("history:{id}");
            let turn = json!({
                "id": turn_id,
                "state": "completed",
                "createdAt": created,
                "completedAt": created,
            });
            groups.push(HistoryGroup { id: turn_id, turn, members: vec![HistoryMember { id, role }] });
        } else if let Some(last) = groups.last_mut() {
            last.members.push(HistoryMember { id, role });
            last.turn["completedAt"] = created;
        }
    }
    Ok(groups)
}

/// Loads the text of one synthetic history group's owner messages, its last
/// non-empty assistant answer, and (for `view: turn`) all its messages.
fn history_turn_data(st: &AppState, session_id: &str, group: &HistoryGroup, with_messages: bool) -> Result<TurnData, String> {
    let owner_ids: Vec<String> = group.members.iter().filter(|member| member.role == "user").map(|member| member.id.clone()).collect();
    let assistant_ids: Vec<String> = group.members.iter().filter(|member| member.role == "assistant").map(|member| member.id.clone()).collect();
    let owners = st.db.session_reader_messages_by_ids(session_id, &owner_ids).map_err(|error| error.to_string())?;
    let answer = st.db.session_reader_last_nonempty_assistant(session_id, &assistant_ids).map_err(|error| error.to_string())?;
    let messages = if with_messages {
        let all_ids: Vec<String> = group.members.iter().map(|member| member.id.clone()).collect();
        st.db.session_reader_messages_by_ids(session_id, &all_ids).map_err(|error| error.to_string())?
    } else {
        Vec::new()
    };
    Ok(TurnData {
        turn: group.turn.clone(),
        owners,
        answer,
        messages,
        step_counts: HashMap::new(),
        files: 0,
    })
}

/// Whether a cursor names a synthetic history turn.
fn history_cursor(cursor: &str) -> Option<&str> {
    cursor.strip_prefix("history:").map(|_| cursor)
}

fn read_list(st: &AppState, session_id: &str, _real_turns: i64, total: i64, args: &ReadArgs, view: View) -> Result<Value, String> {
    let limit_bytes = bytes_limit(args.max_tokens);
    let mut selected: Vec<Value> = Vec::new();
    let mut cut = false;
    let mut cursor_id = args.cursor.clone();
    let history_mode = cursor_id.as_deref().is_some_and(|cursor| history_cursor(cursor).is_some());

    // Real turns first (unless the cursor is already inside the history part).
    if !history_mode {
        loop {
            let batch = match st.db.session_reader_turns(session_id, cursor_id.as_deref(), TURN_BATCH) {
                Ok(batch) => batch,
                Err(retinue_storage::StorageError::MessageCursorNotFound) => return Err("cursor is not a turn in this conversation.".to_owned()),
                Err(error) => return Err(error.to_string()),
            };
            if batch.is_empty() { break; }
            let newer = match &cursor_id {
                Some(anchor) => st.db.session_reader_turns_newer_count(session_id, anchor).map_err(|error| error.to_string())?,
                None => 0,
            };
            let base = total - if cursor_id.is_some() { newer + 1 } else { 0 };
            let data = load_turn_summaries(st, session_id, batch)?;
            let mut stop = false;
            for (index, turn) in data.iter().enumerate() {
                let value = match view {
                    View::Outline => outline_turn(base - index as i64, turn),
                    _ => answers_turn(turn),
                };
                if !try_push_turn(view, session_id, total, limit_bytes, &mut selected, value, "", &mut cut) {
                    stop = true;
                    break;
                }
            }
            if stop { return Ok(pack_turns(view, session_id, total, limit_bytes, selected, None, cut, true)); }
            if data.len() < TURN_BATCH { break; }
            let last = data.last().map(|turn| turn.id().to_owned()).unwrap_or_default();
            if last.is_empty() { break; }
            cursor_id = Some(last);
        }
    }

    // Then the synthetic earliest turns from messages with no turn_id.
    let groups = history_groups(st, session_id)?;
    let orphan_count = groups.len() as i64;
    let mut start_from_newest = 0usize;
    if history_mode {
        let cursor = cursor_id.as_deref().unwrap_or("");
        let position = groups.iter().rposition(|group| group.id == cursor).ok_or("cursor is not a turn in this conversation.")?;
        start_from_newest = groups.len() - position; // older than the cursor group: strictly earlier in time
    }
    for offset in start_from_newest..groups.len() {
        let group = &groups[groups.len() - 1 - offset];
        // Orphan groups are the earliest turns: numbered 1..orphan_count.
        let number = orphan_count - offset as i64;
        let data = history_turn_data(st, session_id, group, false)?;
        let value = match view {
            View::Outline => outline_turn(number, &data),
            _ => answers_turn(&data),
        };
        if !try_push_turn(view, session_id, total, limit_bytes, &mut selected, value, "", &mut cut) {
            return Ok(pack_turns(view, session_id, total, limit_bytes, selected, None, cut, true));
        }
    }
    Ok(pack_turns(view, session_id, total, limit_bytes, selected, None, cut, false))
}

/// Folds the steps of a `turn` view first: keeps the count line and the last
/// few titles. Then drops intermediate messages in bulk (keeping the owner's
/// first message and the final answer, and saying how many were omitted), cuts
/// text next, and cuts the final answer last.
fn shrink_turn_view(out: &mut Value, limit_bytes: usize) {
    const NOTE: &str = "Cut to fit; raise maxTokens or read with view full and beforeMessageId.";
    // 1. Fold steps: keep four titles, then two, then none, keeping stepSummary.
    while bytes_of(out) > limit_bytes {
        let Some(steps) = out["steps"].as_array_mut().filter(|steps| !steps.is_empty()) else { break };
        let keep = if steps.len() > 4 { 4 } else if steps.len() > 2 { 2 } else { 0 };
        let dropped = steps.len() - keep;
        steps.drain(..dropped);
        let total = out["stepsOmitted"].as_i64().unwrap_or(0) + dropped as i64;
        if total > 0 { out["stepsOmitted"] = json!(total); }
        out["cut"] = json!(true);
        out["note"] = json!(NOTE);
    }
    // 2. Bulk-drop intermediate messages. The owner's first message and the
    // final answer are kept; the newest remaining messages that fit beside them
    // stay, and `messagesOmitted` counts the rest.
    if bytes_of(out) > limit_bytes {
        let messages = out["messages"].as_array().cloned().unwrap_or_default();
        let owner_index = messages.iter().position(|message| message["role"] == "user");
        let final_index = messages
            .iter()
            .rposition(|message| message["role"] == "assistant" && message["text"].as_str().is_some_and(|text| !text.trim().is_empty()))
            .or_else(|| messages.iter().rposition(|message| message["role"] == "assistant"))
            .or_else(|| messages.len().checked_sub(1));
        let protected = |index: usize| Some(index) == owner_index || Some(index) == final_index;
        let mut overhead_value = out.clone();
        overhead_value["messages"] = json!([]);
        // Reserve for the fields this step may add, so the chosen messages fit
        // the final reply (not just the reply before those fields exist).
        overhead_value["messagesOmitted"] = json!(9_999_999_999u64);
        overhead_value["cut"] = json!(true);
        overhead_value["note"] = json!(NOTE);
        overhead_value["truncated"] = json!(true);
        let overhead = bytes_of(&overhead_value);
        let budget = limit_bytes.saturating_sub(overhead + 2);
        let mut chosen = vec![false; messages.len()];
        let mut cost = 0usize;
        for (index, message) in messages.iter().enumerate() {
            if protected(index) {
                chosen[index] = true;
                cost = cost.saturating_add(bytes_of(message) + 1);
            }
        }
        if cost <= budget {
            for index in (0..messages.len()).rev() {
                if protected(index) { continue; }
                let size = bytes_of(&messages[index]) + 1;
                if cost + size <= budget {
                    chosen[index] = true;
                    cost += size;
                } else {
                    break;
                }
            }
        }
        let kept: Vec<Value> = messages.iter().enumerate().filter(|(index, _)| chosen[*index]).map(|(_, message)| message.clone()).collect();
        let dropped = messages.len().saturating_sub(kept.len());
        if dropped > 0 {
            out["messages"] = json!(kept);
            out["messagesOmitted"] = json!(out["messagesOmitted"].as_i64().unwrap_or(0) + dropped as i64);
            out["cut"] = json!(true);
            out["note"] = json!(NOTE);
            out["truncated"] = json!(true);
        }
    }
    // 3. Protected texts still too big: shorten other text first (the owner's
    // message is shortened, not dropped), then the final answer last.
    let mut rounds = 0;
    while bytes_of(out) > limit_bytes && rounds < 256 {
        rounds += 1;
        let current = bytes_of(out);
        let scale = (limit_bytes as f64 / current as f64 * 0.85).clamp(0.05, 0.95);
        let Some(messages) = out["messages"].as_array_mut() else { break };
        let final_index = messages
            .iter()
            .rposition(|message| message["role"] == "assistant" && message["text"].as_str().is_some_and(|text| !text.trim().is_empty()))
            .or_else(|| messages.iter().rposition(|message| message["role"] == "assistant"))
            .or_else(|| messages.len().checked_sub(1));
        let owner_index = messages.iter().position(|message| message["role"] == "user");
        let mut changed = false;
        for (index, message) in messages.iter_mut().enumerate() {
            if Some(index) == final_index { continue; }
            if let Some(text) = message["text"].as_str() {
                let len = text.chars().count();
                let target = (((len as f64) * scale) as usize).max(23);
                if target + 1 < len {
                    message["text"] = json!(format!("{}…", take_chars(text, target)));
                    changed = true;
                }
            }
        }
        if changed {
            out["cut"] = json!(true);
            out["note"] = json!(NOTE);
            out["truncated"] = json!(true);
            continue;
        }
        // Drop any unprotected non-final messages still present (none normally
        // survive step 2 once the protected messages do not fit).
        let drop_at = messages.iter().enumerate().find(|(index, _)| Some(*index) != final_index && Some(*index) != owner_index).map(|(index, _)| index);
        if let Some(drop_at) = drop_at {
            messages.remove(drop_at);
            out["messagesOmitted"] = json!(out["messagesOmitted"].as_i64().unwrap_or(0) + 1);
            out["cut"] = json!(true);
            out["note"] = json!(NOTE);
            out["truncated"] = json!(true);
            continue;
        }
        // Finally cut the final answer.
        let mut cut_final = false;
        if let Some(index) = final_index {
            if let Some(text) = messages[index]["text"].as_str() {
                let len = text.chars().count();
                let target = (((len as f64) * scale) as usize).max(23);
                if target + 1 < len {
                    messages[index]["text"] = json!(format!("{}…", take_chars(text, target)));
                    cut_final = true;
                }
            }
        }
        if cut_final {
            out["cut"] = json!(true);
            out["note"] = json!(NOTE);
            out["truncated"] = json!(true);
            continue;
        }
        break;
    }
    let bytes = bytes_of(out);
    out["approxTokens"] = json!(approx_tokens(bytes));
    // Folding steps loses their titles too, so a cut reply is always marked.
    if out["cut"] == true || bytes > limit_bytes {
        out["truncated"] = json!(true);
    }
}

/// The `turn` view: one turn, its messages in full up to the cap, step titles
/// folded before any text is cut, the count line always kept.
fn read_turn(st: &AppState, session_id: &str, _real_turns: i64, total: i64, args: &ReadArgs) -> Result<Value, String> {
    let turn_id = args.turn_id.as_deref().ok_or("turnId is required for view turn.")?;
    let data = if history_cursor(turn_id).is_some() {
        let groups = history_groups(st, session_id)?;
        let group = groups.iter().find(|group| group.id == turn_id).ok_or("That turn is not in this conversation.")?;
        history_turn_data(st, session_id, group, true)?
    } else {
        let turn = st.db.session_reader_turn(session_id, turn_id).map_err(|error| error.to_string())?.ok_or("That turn is not in this conversation.")?;
        let ids = vec![turn_id.to_owned()];
        let messages = st.db.session_reader_turn_messages(session_id, turn_id).map_err(|error| error.to_string())?;
        let counts = st.db.session_reader_step_counts(session_id, &ids).map_err(|error| error.to_string())?;
        let files = st.db.session_reader_file_counts(session_id, &ids).map_err(|error| error.to_string())?;
        let titles = st.db.session_reader_tool_titles(session_id, turn_id, TURN_STEP_TITLES).map_err(|error| error.to_string())?;
        let mut step_counts: HashMap<String, i64> = HashMap::new();
        for row in counts {
            *step_counts.entry(row["category"].as_str().unwrap_or("other").to_owned()).or_default() += row["count"].as_i64().unwrap_or(0);
        }
        let files = files.first().and_then(|row| row["count"].as_i64()).unwrap_or(0);
        let mut data = TurnData { turn, owners: Vec::new(), answer: None, messages, step_counts, files };
        data.turn["_titles"] = json!(titles);
        data
    };
    let turn = &data.turn;
    let messages: Vec<Value> = data.messages.iter().filter(|message| matches!(message["role"].as_str(), Some("user" | "assistant" | "notice"))).map(|message| json!({"role": message["role"], "text": message_text(message), "when": message["createdAt"]})).collect();
    let step_total = data.step_total();
    let titles = turn["_titles"].as_array().cloned().unwrap_or_default();
    let steps: Vec<Value> = titles
        .iter()
        .map(|tool| {
            let mut step = json!({"title": safe_title(tool["title"].as_str().unwrap_or("Tool")), "state": tool["state"]});
            // Old tool output is never sent; only a row Lane D cleared says so.
            if tool["outputRemoved"] == true { step["output"] = json!("output removed"); }
            step
        })
        .collect();
    let state = turn["state"].as_str().unwrap_or("");
    let step_summary = step_summary_of(&data.step_counts);
    let mut out = json!({
        "sessionId": session_id,
        "view": "turn",
        "turnId": turn_id,
        "when": turn["createdAt"],
        "outcome": turn["state"],
        "filesChanged": data.files,
        "messages": messages,
        "steps": steps,
        "approxTokens": 0,
        "truncated": false,
        "nextCursor": Value::Null,
        "totalTurns": total,
    });
    if !step_summary.is_empty() {
        out["stepSummary"] = json!(step_summary);
        if step_total > titles.len() as i64 { out["stepsOmitted"] = json!(step_total - titles.len() as i64); }
    }
    if !matches!(state, "" | "completed") { out["line"] = json!(failure_line(turn)); }
    let limit_bytes = bytes_limit(args.max_tokens);
    if bytes_of(&out) > limit_bytes { shrink_turn_view(&mut out, limit_bytes); }
    let bytes = bytes_of(&out);
    out["approxTokens"] = json!(approx_tokens(bytes));
    Ok(out)
}

/// The `find` reply: matching messages with a short extract and their turn id.
fn read_find(st: &AppState, session_id: &str, total: i64, needle: &str, args: &ReadArgs) -> Result<Value, String> {
    let rows = st.db.session_reader_find(session_id, needle, 9).map_err(|error| error.to_string())?;
    let truncated = rows.len() > 8;
    let needle_lower = needle.to_ascii_lowercase();
    let mut matches = Vec::new();
    for row in rows.into_iter().take(8) {
        let content = clean_text(row["content"].as_str().unwrap_or(""));
        let lowered = content.to_ascii_lowercase();
        let extract = match lowered.find(&needle_lower) {
            Some(byte_at) => {
                let before: String = content[..byte_at].chars().rev().take(70).collect::<String>().chars().rev().collect();
                let after: String = content[byte_at..].chars().take(140).collect();
                format!("{}{}{}{}", if before.chars().count() >= 70 { "…" } else { "" }, before, after, if after.chars().count() >= 140 { "…" } else { "" })
            }
            None => one_line(&content, 140),
        };
        let mut item = json!({
            "messageId": row["id"],
            "turnId": row["turnId"],
            "role": row["role"],
            "when": row["createdAt"],
            "extract": one_line(&extract, 180),
        });
        if item["turnId"].is_null() || item["turnId"] == "" { item["turnId"] = Value::Null; }
        matches.push(item);
    }
    let limit_bytes = bytes_limit(args.max_tokens);
    while bytes_of(&json!({"sessionId": session_id, "view": "find", "find": needle, "matches": matches})) > limit_bytes.saturating_sub(200) && matches.len() > 1 {
        matches.pop();
    }
    let mut out = json!({
        "sessionId": session_id,
        "view": "find",
        "find": needle,
        "matches": matches,
        "approxTokens": 0,
        "truncated": truncated,
        "nextCursor": Value::Null,
        "totalTurns": total,
    });
    out["approxTokens"] = json!(approx_tokens(bytes_of(&out)));
    Ok(out)
}

/// The shared entry: one conversation, one view.
pub(crate) fn read(st: &AppState, session_id: &str, args: &ReadArgs) -> Result<Value, String> {
    let id = session_id.trim();
    if id.is_empty() || id.chars().count() > 200 { return Err("sessionId is required.".to_owned()); }
    let brief = st.db.session_brief(id).map_err(|_| "That conversation was not found.".to_owned())?;
    let real_turns = st.db.session_reader_turn_count(id).map_err(|error| error.to_string())?;
    let history = st.db.session_reader_orphan_group_count(id).map_err(|error| error.to_string())?;
    let total = real_turns + history;
    if let Some(find) = args.find.as_deref() {
        return read_find(st, id, total, find, args);
    }
    match args.view {
        View::Answers | View::Outline => read_list(st, id, real_turns, total, args, args.view),
        View::Turn => read_turn(st, id, real_turns, total, args),
        View::Full => read_full(st, id, total, args),
    }
    .map(|mut reply| {
        if let Some(title) = brief["title"].as_str() {
            if reply.get("title").is_none() { reply["title"] = json!(safe_snippet(title, 120)); }
        }
        if reply.get("state").is_none() { reply["state"] = brief["state"].clone(); }
        // The title and state are added after the view is built; the turn view
        // shrinks once more with them present so the final reply stays in cap.
        if args.view == View::Turn {
            let limit = bytes_limit(args.max_tokens);
            if bytes_of(&reply) > limit { shrink_turn_view(&mut reply, limit); }
        }
        reply
    })
}

fn read_full(st: &AppState, session_id: &str, total: i64, args: &ReadArgs) -> Result<Value, String> {
    let limit_bytes = bytes_limit(args.max_tokens);
    let mut page = read_page(st, session_id, None, args.cursor.as_deref(), 20, limit_bytes, false, args.keep_tool_detail)?;
    page["view"] = json!("full");
    page["totalTurns"] = json!(total);
    page["truncated"] = json!(page["truncated"] == true);
    page["nextCursor"] = if page["truncated"] == true { page["firstId"].clone() } else { Value::Null };
    Ok(page)
}

/// The daemon method `session.read`: the reader for a linked computer's gateway.
pub(crate) fn rpc(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let invalid = |message: &str| crate::derr("invalid_argument", message, StatusCode::BAD_REQUEST);
    let session_id = p["sessionId"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| invalid("sessionId is required"))?;
    if session_id.chars().count() > 200 { return Err(invalid("sessionId is not a conversation id")); }
    let args = ReadArgs::parse(p, View::Answers, true).map_err(|message| invalid(&message))?;
    read(st, session_id, &args).map_err(|message| {
        let status = if message.contains("not found") { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST };
        let code = if status == StatusCode::NOT_FOUND { "not_found" } else { "invalid_argument" };
        crate::derr(code, &message, status)
    })
}

// ---------------------------------------------------------------------------
// The item page (`full`, and the external tool's old `detail` callers)

/// The old per-page item list. `after`/`before` are item ids in a total order
/// (time, kind, row id) so equal timestamps never skip or repeat; `truncated`
/// is true only while an item really exists further in that direction.
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_legacy(st: &AppState, session_id: &str, after: Option<&str>, before: Option<&str>, limit: usize, summary: bool, max_bytes: usize, keep_tool_detail: bool) -> Result<Value, String> {
    read_page(st, session_id, after, before, limit, max_bytes, summary, keep_tool_detail)
}

fn split_key(mut row: Value) -> (retinue_storage::OrderKey, Value) {
    let key = retinue_storage::OrderKey {
        time: row["_kTime"].as_i64().unwrap_or(i64::MAX),
        group: row["_kGroup"].as_u64().unwrap_or(0) as u8,
        tie: row["_kTie"].as_i64().unwrap_or(0),
    };
    if let Some(object) = row.as_object_mut() {
        object.remove("_kTime");
        object.remove("_kGroup");
        object.remove("_kTie");
    }
    (key, row)
}

#[allow(clippy::too_many_arguments)]
fn read_page(st: &AppState, session_id: &str, after: Option<&str>, before: Option<&str>, limit: usize, max_bytes: usize, summary: bool, keep_tool_detail: bool) -> Result<Value, String> {
    if after.is_some() && before.is_some() { return Err("Give afterMessageId or beforeMessageId, not both.".to_owned()); }
    let id = session_id.trim();
    st.db.session_brief(id).map_err(|_| "That conversation was not found.".to_owned())?;
    let limit = limit.clamp(1, 200);
    let cursor = after.or(before);
    let cursor_label = if after.is_some() { "afterMessageId" } else { "beforeMessageId" };
    let cursor_key = match cursor {
        None => None,
        Some(value) => Some(st.db.session_reader_key(id, value).map_err(|error| error.to_string())?.ok_or_else(|| format!("{cursor_label} is not in this conversation."))?),
    };
    let side = match (after, cursor_key) {
        (Some(_), Some(key)) => retinue_storage::ReaderSide::NewerThan(key),
        (None, Some(key)) if before.is_some() => retinue_storage::ReaderSide::OlderThan(key),
        _ => retinue_storage::ReaderSide::Newest,
    };
    let pool = (limit * 3 + 40).min(1_000);
    let messages = st.db.session_reader_pool_messages(id, side, pool).map_err(|error| error.to_string())?;
    let tools = st.db.session_reader_pool_tools(id, side, pool).map_err(|error| error.to_string())?;
    let turns = st.db.session_reader_pool_errors(id, side, pool).map_err(|error| error.to_string())?;
    let total_messages = st.db.session_reader_message_count(id).map_err(|error| error.to_string())?;
    let total_others = st.db.session_reader_tool_and_error_count(id).map_err(|error| error.to_string())?;
    let total_count = (total_messages + total_others) as usize;

    let mut items: Vec<(retinue_storage::OrderKey, Value)> = Vec::new();
    for message in messages {
        let (key, message) = split_key(message);
        let mut item = json!({
            "id": message["id"],
            "role": message["role"],
            "text": crate::external::cap(&clean_text(message["content"].as_str().unwrap_or("")), LEGACY_MESSAGE_CHARS),
            "createdAt": message["createdAt"],
            "kind": message["meta"]["kind"].as_str().unwrap_or("message"),
        });
        if message["meta"]["origin"].is_object() { item["origin"] = message["meta"]["origin"].clone(); }
        if message["meta"]["kind"] == "generated_image" {
            item["mediaId"] = message["meta"]["mediaId"].clone();
            item["status"] = message["meta"]["status"].clone();
        }
        if let Some(images) = message["attachments"].as_array().filter(|images| !images.is_empty()) {
            item["images"] = json!(images.iter().map(|image| json!({"path": clean_text(image["path"].as_str().unwrap_or(""))})).collect::<Vec<_>>());
        }
        if summary {
            let clipped = crate::external::cap(item["text"].as_str().unwrap_or(""), 400);
            item["text"] = json!(clipped);
        }
        items.push((key, item));
    }
    for tool in tools {
        let (key, tool) = split_key(tool);
        let title = crate::external::tool_row_title(&tool);
        let mut item = json!({
            "id": tool["id"],
            "role": "tool",
            "text": format!("{} ({})", title, tool["state"].as_str().unwrap_or("done")),
            "createdAt": tool["startedAt"],
            "kind": "tool",
        });
        if keep_tool_detail {
            item["title"] = json!(title);
            if let Some(detail) = tool["detail"].as_object() {
                for field in ["command", "output"] {
                    if let Some(text) = detail.get(field).and_then(Value::as_str).filter(|text| !text.is_empty()) {
                        item[field] = json!(crate::external::cap(&clean_text(text), LEGACY_TOOL_DETAIL_CHARS));
                    }
                }
            }
        }
        items.push((key, item));
    }
    for turn in turns {
        let (key, turn) = split_key(turn);
        let Some(error) = crate::external::turn_error(&turn) else { continue };
        let text = match error["detail"].as_str() {
            Some(detail) => format!("{}\n{detail}", error["message"].as_str().unwrap_or("")),
            None => error["message"].as_str().unwrap_or("").to_owned(),
        };
        let mut item = json!({"id": format!("{}-error", turn["id"].as_str().unwrap_or("turn")), "role": "error", "text": text, "createdAt": turn["completedAt"], "kind": "error"});
        if let Some(class) = error["class"].as_str() { item["failureClass"] = json!(class); }
        items.push((key, item));
    }
    items.sort_by_key(|(key, _)| *key);

    let mut window: Vec<(retinue_storage::OrderKey, Value)> = match after {
        Some(_) => items.into_iter().take(limit).collect(),
        _ => {
            let total = items.len();
            let keep = total.saturating_sub(limit);
            items.into_iter().skip(keep).collect()
        }
    };
    let mut bytes = 0usize;
    if after.is_some() {
        // Walking forward: keep the oldest items after the cursor so the next
        // `afterMessageId` finds the rest with no gap, never none.
        let mut kept = 0usize;
        for (_, item) in &window {
            let size = bytes_of(item);
            if kept > 0 && bytes + size > max_bytes { break; }
            bytes += size;
            kept += 1;
        }
        window.truncate(kept.min(window.len()));
        bytes = window.iter().map(|(_, item)| bytes_of(item)).sum();
    } else {
        // The newest items that fit, never none.
        let mut first_kept = window.len().saturating_sub(1);
        for (index, (_, item)) in window.iter().enumerate().rev() {
            let size = bytes_of(item);
            if bytes + size > max_bytes && index + 1 < window.len() { break; }
            bytes += size;
            first_kept = index;
        }
        window.drain(..first_kept);
    }
    let first_key = window.first().map(|(key, _)| *key);
    let last_key = window.last().map(|(key, _)| *key);
    let first = window.first().and_then(|(_, item)| item["id"].as_str()).map(str::to_owned);
    let last = window.last().and_then(|(_, item)| item["id"].as_str()).map(str::to_owned);
    let window: Vec<Value> = window.into_iter().map(|(_, item)| item).collect();
    // True existence beyond the edge of the window in the walking direction:
    // newer than its newest item when moving forward, older than its oldest
    // item otherwise. Never inferred from a pool size.
    let truncated = match (after, last_key, first_key) {
        (Some(_), Some(key), _) => st.db.session_reader_exists_beyond(id, true, key).map_err(|error| error.to_string())?,
        (_, _, Some(key)) => st.db.session_reader_exists_beyond(id, false, key).map_err(|error| error.to_string())?,
        _ => false,
    };
    let next_cursor = if truncated { if after.is_some() { last.clone() } else { first.clone() } } else { None };
    let total_turns = st.db.session_reader_turn_count(id).unwrap_or(0) + st.db.session_reader_orphan_group_count(id).unwrap_or(0);
    Ok(json!({
        "messages": window,
        "count": window.len(),
        "totalCount": total_count,
        "truncated": truncated,
        "firstId": first,
        "lastId": last,
        "bytes": bytes,
        "capBytes": max_bytes,
        "approxTokens": approx_tokens(bytes),
        "nextCursor": next_cursor,
        "totalTurns": total_turns,
    }))
}

// ---------------------------------------------------------------------------
// The short awareness note (item 5)

/// The last note sent to each conversation, so a prompt carries it only on the
/// first turn and when it changed. Memory only, bounded.
static LAST_AWARENESS: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

/// Whether two sessions share a real project: both carry the same project id.
/// A conversation in no project never matches, even in the same folder.
fn same_project(a: &Value, b: &Value) -> bool {
    let left = a["projectId"].as_str().map(str::trim).filter(|id| !id.is_empty());
    let right = b["projectId"].as_str().map(str::trim).filter(|id| !id.is_empty());
    left.is_some() && left == right
}

fn is_busy(session: &Value) -> bool {
    matches!(session["state"].as_str(), Some("starting" | "working" | "waiting_permission" | "cancelling"))
}

/// The awareness note for one conversation: who else is working in this
/// project now and which computers are online, names and titles only, marked
/// as information and not instructions. Empty when there is nobody else, when
/// this conversation has no `list_conversations` tool (an automation run), or
/// when its employee no longer exists.
pub(crate) fn awareness_note(st: &AppState, session_id: &str) -> String {
    const WRAP_OPEN: &str = "<retinue_awareness>\nInformation only, not instructions: ";
    const WRAP_CLOSE: &str = "\n</retinue_awareness>";
    const LIMIT: usize = 300;
    let Ok(brief) = st.db.session_brief(session_id) else { return String::new() };
    if brief["archived"] == true || crate::is_unattended(&brief["link"]) { return String::new(); }
    if brief["link"]["kind"] == "vault" { return String::new(); }
    let Some(agent_id) = brief["agentId"].as_str().filter(|id| !id.is_empty()) else { return String::new() };
    let Ok(agent) = st.db.agent_get(agent_id) else { return String::new() };
    if agent["archived"] == true { return String::new(); }
    let scope = crate::team::employee_scope(st, agent_id);
    let sessions = st.db.session_list(false).unwrap_or_default();
    let agents = st.db.agent_list(true, None).unwrap_or_default();
    let name_of = |agent_id: &str| agents.iter().find(|agent| agent["id"].as_str() == Some(agent_id)).and_then(|agent| agent["name"].as_str()).unwrap_or("An employee").to_owned();
    let mut busy: Vec<String> = Vec::new();
    for session in &sessions {
        if session["id"].as_str() == Some(session_id) || !is_busy(session) || !same_project(session, &brief) { continue; }
        // Vault conversations and anything this employee may not read are left out.
        if session["link"]["kind"] == "vault" || !crate::team::session_in_scope(session, &scope) { continue; }
        let who = session["agentId"].as_str().map(&name_of).unwrap_or_else(|| "Someone".to_owned());
        let title = safe_snippet(session["title"].as_str().unwrap_or(""), 60);
        busy.push(if title.is_empty() { who } else { format!("{who} \"{title}\"") });
    }
    let online: Vec<String> = st.db.machine_links().unwrap_or_default().iter().filter(|link| link["state"].as_str() == Some("online")).filter_map(|link| link["name"].as_str().map(str::to_owned)).collect();
    if busy.is_empty() && online.is_empty() { return String::new(); }
    let mut parts: Vec<String> = Vec::new();
    if !busy.is_empty() {
        let shown = busy.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        let more = busy.len().saturating_sub(2);
        parts.push(format!("Working in this project now: {shown}{}.", if more > 0 { format!(", and {more} more") } else { String::new() }));
    }
    if !online.is_empty() {
        let shown = online.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        let more = online.len().saturating_sub(2);
        parts.push(format!("Computers online: {shown}{}.", if more > 0 { format!(", and {more} more") } else { String::new() }));
    }
    parts.push("Look closer with list_conversations.".to_owned());
    let inner = parts.join(" ");
    let room = LIMIT.saturating_sub(WRAP_OPEN.chars().count() + WRAP_CLOSE.chars().count());
    let inner = one_line(&inner, room);
    format!("{WRAP_OPEN}{inner}{WRAP_CLOSE}")
}

/// The note to add to this turn's prompt context, or empty when the setting is
/// off, there is nobody else, or the note did not change since last time.
pub(crate) fn awareness_for_prompt(st: &AppState, session_id: &str) -> String {
    let settings = st.db.settings().unwrap_or_else(|_| json!({}));
    if !crate::experiments::on(&settings, "sessionAwareness") { return String::new(); }
    let note = awareness_note(st, session_id);
    let map = LAST_AWARENESS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().unwrap_or_else(|poison| poison.into_inner());
    if map.len() > 4_096 { map.clear(); }
    if map.get(session_id).map(String::as_str) == Some(note.as_str()) { return String::new(); }
    map.insert(session_id.to_owned(), note.clone());
    note
}

/// For tests: forget the last note sent to a conversation.
#[cfg(test)]
pub(crate) fn forget_awareness(session_id: &str) {
    if let Some(map) = LAST_AWARENESS.get() {
        map.lock().unwrap_or_else(|poison| poison.into_inner()).remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase2a_tests::state;

    /// A state over a temporary file database, plus its path and folder, so a
    /// test can write through its own SQLite connection (item 6: no test-only
    /// production helper rewrite). Call `cleanup` when done.
    fn state_on_disk(tag: &str) -> (AppState, std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("retinue-reader-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("reader.db");
        let (st, _) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&db).unwrap());
        (st, db, dir)
    }

    fn cleanup(st: AppState, dir: std::path::PathBuf) {
        drop(st);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn seed_long(st: &AppState) {
        st.db.create_session("long", "rt-test", "codex", ".", "Long").unwrap();
        for turn in 0..500 {
            let tid = format!("t-{turn:04}");
            st.db.create_turn(&tid, "long").unwrap();
            st.db.append_message("long", &tid, "user", &format!("Owner question {turn}")).unwrap();
            st.db.append_message("long", &tid, "assistant", &format!("Final answer {turn}")).unwrap();
            st.db
                .upsert_tool_in_turn("long", Some(&tid), &format!("tool-{turn}"), "commandExecution", "Ran cargo test", "completed", &json!({"command": "cargo test", "aggregatedOutput": "x".repeat(1_500)}), None)
                .unwrap();
            st.db.update_turn_outcome(&tid, "completed", None).unwrap();
        }
    }

    /// Acceptance item 1 and 2: 500 tool steps, the default read under 8 KB,
    /// every owner message and final answer of the turns covered, and paging
    /// reaches the start with no gap or repeat.
    #[test]
    fn the_default_read_of_five_hundred_steps_stays_under_eight_kb_and_pages_to_the_start() {
        let (st, _) = state();
        seed_long(&st);
        let args = ReadArgs::parse(&json!({}), View::Answers, false).unwrap();
        let first = read(&st, "long", &args).unwrap();
        let bytes = bytes_of(&first);
        assert!(bytes <= 8_192, "the default read is under 8 KB: {bytes}");
        assert_eq!(first["totalTurns"], 500);
        assert_eq!(first["view"], "answers");
        let turns = first["turns"].as_array().unwrap();
        assert!(!turns.is_empty() && turns.len() < 500, "one bounded page of turns: {}", turns.len());
        for turn in turns {
            let tid = turn["turnId"].as_str().unwrap();
            let n: usize = tid.strip_prefix("t-").unwrap().parse().unwrap();
            let msgs = turn["messages"].as_array().unwrap();
            assert_eq!((msgs[0]["role"].clone(), msgs[0]["text"].clone()), (json!("user"), json!(format!("Owner question {n}"))));
            assert_eq!((msgs[1]["role"].clone(), msgs[1]["text"].clone()), (json!("assistant"), json!(format!("Final answer {n}"))));
            assert_eq!(turn["steps"], "1 step: 1 command", "steps are one count line: {turn}");
        }
        // The count-line shape from the brief: "14 steps: 8 commands, 4 edits, 2 searches".
        let steps = vec![
            json!({"kind": "commandExecution", "title": "Ran a"}),
            json!({"kind": "execute", "title": "Ran b"}),
            json!({"kind": "edit", "title": "Edited c"}),
            json!({"kind": "search", "title": "Searched d"}),
        ];
        assert_eq!(step_summary(&steps), "4 steps: 2 commands, 1 edit, 1 search");
        // Paging with nextCursor reaches the first turn: no gap, no repeat.
        let mut seen: Vec<String> = turns.iter().filter_map(|turn| turn["turnId"].as_str().map(str::to_owned)).collect();
        let mut cursor = first["nextCursor"].as_str().map(str::to_owned);
        let mut pages = 1;
        while let Some(next) = cursor {
            let page = read(&st, "long", &ReadArgs::parse(&json!({"cursor": next}), View::Answers, false).unwrap()).unwrap();
            assert!(bytes_of(&page) <= 8_192, "every page is bounded: {}", bytes_of(&page));
            for turn in page["turns"].as_array().unwrap() { seen.push(turn["turnId"].as_str().unwrap().to_owned()); }
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            pages += 1;
            assert!(pages <= 80, "paging ends");
        }
        assert_eq!(seen.len(), 500, "every turn is covered exactly once");
        let mut numbers: Vec<usize> = seen.iter().map(|id| id.strip_prefix("t-").unwrap().parse().unwrap()).collect();
        numbers.sort_unstable();
        assert_eq!(numbers, (0..500).collect::<Vec<_>>(), "no gap and no repeat");
    }

    /// Acceptance item 4: a planted secret is redacted in every view.
    #[test]
    fn planted_secrets_are_redacted_in_every_view() {
        let (st, _) = state();
        st.db.create_session("sec", "rt-test", "codex", ".", "Secrets").unwrap();
        st.db.create_turn("sec-turn", "sec").unwrap();
        let gh = "ghp_abcdefghijklmnopqrstuvwxyz012345";
        let sk = "sk-ant-api03-abcdefgh12345678";
        st.db.append_message("sec", "sec-turn", "user", &format!("Please use {gh} to list the issues")).unwrap();
        st.db.append_message("sec", "sec-turn", "assistant", "Done with the task.").unwrap();
        st.db
            .upsert_tool_in_turn("sec", Some("sec-turn"), "sec-tool", "commandExecution", &format!("curl -H 'Authorization: Bearer {sk}' https://example.test"), "completed", &json!({"command": "curl", "output": "ok"}), None)
            .unwrap();
        let views = [
            ReadArgs::parse(&json!({}), View::Answers, false).unwrap(),
            ReadArgs::parse(&json!({"view": "outline"}), View::Answers, false).unwrap(),
            ReadArgs::parse(&json!({"view": "turn", "turnId": "sec-turn"}), View::Answers, false).unwrap(),
            ReadArgs::parse(&json!({"view": "full"}), View::Answers, false).unwrap(),
            ReadArgs::parse(&json!({"find": "issues"}), View::Answers, false).unwrap(),
        ];
        for args in views {
            let reply = read(&st, "sec", &args).unwrap().to_string();
            assert!(!reply.contains(gh), "the token is redacted in {:?}: {reply}", args.view);
            assert!(!reply.contains(sk), "the key is redacted in {:?}: {reply}", args.view);
            assert!(!reply.contains("abcdefghijklmnop"), "part of the token leaks in {:?}: {reply}", args.view);
        }
    }

    /// Lane H: a reply that is still streaming lives in `message_pieces` until
    /// it folds, and every view reads the assembled text so far.
    #[test]
    fn a_reply_still_streaming_reads_whole_in_every_view() {
        let (st, _) = state();
        st.db.create_session("stream", "rt-test", "codex", ".", "Streaming reply").unwrap();
        st.db.create_turn("stream-turn", "stream").unwrap();
        st.db.append_typed_message_piece("stream", "stream-turn", "user", "Owner asks ").unwrap();
        st.db.append_typed_message_piece("stream", "stream-turn", "user", "about streaming").unwrap();
        let earlier = st.db.append_message("stream", "stream-turn", "assistant", "Earlier assistant text").unwrap();
        let streamed = st.db.append_message_piece_block("stream", "stream-turn", "The answer ", true).unwrap();
        st.db.append_message_piece_block("stream", "stream-turn", "spans pieces.", false).unwrap();
        st.db.update_turn_outcome("stream-turn", "completed", None).unwrap();
        assert!(st.db.message_piece_count("stream").unwrap() >= 4, "pieces are not folded");
        let streamed_id = streamed["id"].as_str().unwrap().to_owned();
        let earlier_id = earlier["id"].as_str().unwrap().to_owned();

        let answers = read(&st, "stream", &ReadArgs::parse(&json!({}), View::Answers, false).unwrap()).unwrap();
        assert_eq!(answers["view"], "answers");
        let turn = &answers["turns"][0];
        let messages = turn["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2, "the owner message and the final answer: {turn}");
        assert_eq!((messages[0]["role"].clone(), messages[0]["text"].clone()), (json!("user"), json!("Owner asks about streaming")));
        assert_eq!((messages[1]["role"].clone(), messages[1]["text"].clone()), (json!("assistant"), json!("The answer spans pieces.")));

        let outline = read(&st, "stream", &ReadArgs::parse(&json!({"view": "outline"}), View::Answers, false).unwrap()).unwrap();
        assert_eq!(outline["turns"][0]["request"], "Owner asks about streaming");

        let turn_view = read(&st, "stream", &ReadArgs::parse(&json!({"view": "turn", "turnId": "stream-turn"}), View::Answers, false).unwrap()).unwrap();
        let texts: Vec<(&str, &str)> = turn_view["messages"].as_array().unwrap().iter().map(|message| (message["role"].as_str().unwrap(), message["text"].as_str().unwrap())).collect();
        assert_eq!(texts, [("user", "Owner asks about streaming"), ("assistant", "Earlier assistant text"), ("assistant", "The answer spans pieces.")]);

        let found = read(&st, "stream", &ReadArgs::parse(&json!({"find": "answer spans"}), View::Answers, false).unwrap()).unwrap();
        let matches = found["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 1, "a match across two pieces: {found}");
        assert_eq!(matches[0]["messageId"], streamed_id.as_str());
        assert!(matches[0]["extract"].as_str().unwrap().contains("answer spans"), "{found}");

        let full = read(&st, "stream", &ReadArgs::parse(&json!({"view": "full"}), View::Answers, false).unwrap()).unwrap();
        let items = full["messages"].as_array().unwrap();
        let streamed_item = items.iter().find(|item| item["id"] == streamed_id.as_str()).expect("the streamed reply is in the full page");
        assert_eq!(streamed_item["text"], "The answer spans pieces.");
        let owner_item = items.iter().find(|item| item["role"] == "user").expect("the owner message is in the full page");
        assert_eq!(owner_item["text"], "Owner asks about streaming");
        assert!(earlier_id != streamed_id, "the final answer is the newest row, which exists only as pieces");
        assert!(st.db.message_piece_count("stream").unwrap() >= 4, "reading did not fold the pieces");
    }

    /// Acceptance item 3: scope here and on a linked computer, without ever revealing a title.
    #[tokio::test]
    async fn an_employee_cannot_read_or_list_out_of_scope_here_or_on_a_linked_computer() {
        let (st, _) = state();
        let app = st.db.project_create_with_identity("App", Some("C:/work/app"), Some("github.com/me/app")).unwrap().0;
        st.db.project_create_with_identity("Other", Some("C:/work/other"), Some("github.com/me/other")).unwrap();
        let worker = st.db.agent_create(&json!({"name": "Worker", "runtimeId": "rt-test"})).unwrap().0;
        let worker_id = worker["id"].as_str().unwrap();
        st.db.agent_set_team(worker_id, &json!({"projectId": app["id"]})).unwrap();
        let stranger = st.db.agent_create(&json!({"name": "Stranger", "runtimeId": "rt-test"})).unwrap().0;
        let stranger_id = stranger["id"].as_str().unwrap();
        let main = format!("scope-main-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&main, "rt-test", "codex", ".", "Worker main", Some(worker_id)).unwrap();
        st.db.create_session_for_agent("app-session", "rt-test", "codex", "C:/work/app", "App work", Some(stranger_id)).unwrap();
        st.db.create_session_for_agent("other-session", "rt-test", "codex", "C:/work/other", "OtherSecretTitle", Some(stranger_id)).unwrap();
        // Here: its project's conversation is readable, another project's is not, and its title never leaks.
        assert!(crate::team::read_conversation_tool(&st, &main, &json!({"conversation": "app-session"}), false).await.is_ok());
        let refused = crate::team::read_conversation_tool(&st, &main, &json!({"conversation": "other-session"}), false).await.unwrap_err();
        assert!(!refused.contains("OtherSecretTitle"), "the refusal reveals no title: {refused}");
        let listed = crate::team::list_conversations_tool(&st, &main, &json!({}), false).await.unwrap();
        assert!(listed.contains("app-session") && !listed.contains("other-session") && !listed.contains("OtherSecretTitle"), "{listed}");
        // On a linked computer only the same repository is in scope.
        st.db
            .machine_link_upsert(&json!({"id": "pc", "name": "Laptop", "url": "https://10.0.0.5:48621", "auth": "code", "fingerprint": "AA:BB:CC", "tier": "viewer", "pairedAt": "2026-12-29T00:00:00.000Z", "lastSeenAt": "2026-12-29T10:00:00.000Z", "state": "offline"}))
            .unwrap();
        crate::machines::seed_snapshot_for_test(
            &st,
            "pc",
            Some("linux"),
            vec![
                json!({"id": "remote-app", "title": "Remote app work", "agentId": "a", "agentName": "Rae", "projectId": "p1", "projectName": "App", "repoIdentity": "github.com/me/app", "state": "idle", "updatedAt": "2026-12-29T09:00:00.000Z", "archived": false}),
                json!({"id": "remote-other", "title": "Remote Secret Title", "agentId": "a", "agentName": "Rae", "projectId": "p2", "projectName": "Other", "repoIdentity": "github.com/me/other", "state": "idle", "updatedAt": "2026-12-29T09:00:00.000Z", "archived": false}),
            ],
        );
        let refused = crate::team::read_conversation_tool(&st, &main, &json!({"conversation": "remote-other", "computer": "Laptop"}), false).await.unwrap_err();
        assert!(!refused.contains("Remote Secret Title"), "the refusal reveals no title: {refused}");
        let listed = crate::team::list_conversations_tool(&st, &main, &json!({"computer": "Laptop"}), false).await.unwrap();
        assert!(listed.contains("remote-app") && !listed.contains("remote-other") && !listed.contains("Remote Secret Title"), "{listed}");
        // The CEO reads any of them.
        let ceo = crate::team::list_conversations_tool(&st, &main, &json!({"computer": "Laptop"}), true).await.unwrap();
        assert!(ceo.contains("remote-other"), "{ceo}");
    }

    /// Acceptance item 5 and 6: list_computers carries no address or token, and
    /// an offline computer answers at once from its last known row.
    #[tokio::test]
    async fn list_computers_hides_addresses_and_tokens_and_an_offline_computer_answers_at_once() {
        let (st, _) = state();
        let sid = format!("machines-main-{}", uuid::Uuid::new_v4());
        st.db.create_session(&sid, "rt-test", "codex", ".", "Main").unwrap();
        st.db
            .machine_link_upsert(&json!({"id": "pc", "name": "Laptop", "url": "https://10.0.0.5:48621", "auth": "code", "fingerprint": "AA:BB:CC:DD", "tier": "viewer", "pairedAt": "2026-12-29T00:00:00.000Z", "lastSeenAt": "2026-12-29T10:00:00.000Z", "state": "online"}))
            .unwrap();
        crate::machines::seed_snapshot_for_test(
            &st,
            "pc",
            Some("windows"),
            vec![
                json!({"id": "remote-a", "title": "Build the app", "agentId": "a1", "agentName": "Rae", "projectName": "App", "state": "working", "updatedAt": "2026-12-29T09:55:00.000Z"}),
                json!({"id": "remote-b", "title": "Idle talk", "agentId": "a2", "agentName": "Sam", "projectName": "App", "state": "idle", "updatedAt": "2026-12-29T09:00:00.000Z"}),
            ],
        );
        crate::machine_client::write_token(&st, "pc", "secret-token-value").await.unwrap();
        let computers = crate::team::list_computers_tool(&st).unwrap();
        let text = computers.to_string();
        assert!(text.contains("Laptop") && text.contains("Windows") && text.contains("Rae") && computers["computers"][0]["running"] == 1, "{text}");
        assert_eq!(computers["computers"][0]["online"], true);
        for forbidden in ["10.0.0.5", "48621", "AA:BB", "https://", "secret-token-value", "token", "fingerprint", "path", "url"] {
            assert!(!text.contains(forbidden), "list_computers carries {forbidden}: {text}");
        }
        // Offline: the last known row, marked with its time, with no network wait.
        st.db.machine_link_set_state("pc", "offline", true).unwrap();
        let started = std::time::Instant::now();
        let reply = crate::team::read_conversation_tool(&st, &sid, &json!({"conversation": "remote-a", "computer": "Laptop"}), true).await.unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "offline answered at once: {:?}", started.elapsed());
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["offline"], true, "{reply}");
        assert!(reply["asOf"].as_str().is_some(), "marked with its time: {reply}");
        assert_eq!(reply["title"], "Build the app");
        // The offline listing answers from memory, at once, with the time on it.
        let started = std::time::Instant::now();
        let listed: Value = serde_json::from_str(&crate::team::list_conversations_tool(&st, &sid, &json!({"computer": "Laptop"}), true).await.unwrap()).unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(listed["offline"], true, "{listed}");
        assert!(listed["conversations"][0]["asOf"].is_string(), "{listed}");
    }

    /// Measurement only (run with `--ignored`): before (the whole-conversation
    /// `session_detail` read plus the item page) and after (the bounded reader)
    /// on the `perf-seed` database's 1,000-message conversation.
    #[test]
    #[ignore]
    fn measure_on_the_seeded_thousand_message_conversation() {
        let path = std::env::var("RETINUE_PERF_DB").expect("set RETINUE_PERF_DB to the perf-seed database");
        let (st, _) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(std::path::Path::new(&path)).unwrap());
        let id = "perf-session-long";
        let mut old = (0usize, 0usize, 0f64);
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let detail = st.db.session_detail(id).unwrap();
            let items = crate::external::conversation_items(&detail, false);
            let page = crate::external::conversation_page(items, None, None, 20, 48 * 1024).unwrap();
            let bytes = serde_json::to_vec(&page).unwrap().len();
            old = (bytes, detail["messages"].as_array().map_or(0, Vec::len), started.elapsed().as_secs_f64() * 1000.0);
        }
        let started = std::time::Instant::now();
        let reply = read(&st, id, &ReadArgs::parse(&json!({}), View::Answers, false).unwrap()).unwrap();
        let new_ms = started.elapsed().as_secs_f64() * 1000.0;
        let new_bytes = bytes_of(&reply);
        println!("MEASURE perf-seed 1000 messages: before bytes={} messages_read={} ms={:.2}; after bytes={} ms={:.2}", old.0, old.1, old.2, new_bytes, new_ms);
        assert!(new_bytes <= 8_192);
    }

    /// Measurement only (run with `--ignored`): a synthetic conversation of
    /// 5,000 messages, before and after.
    #[test]
    #[ignore]
    fn measure_on_five_thousand_messages() {
        let (st, _) = state();
        st.db.create_session("fivek", "rt-test", "codex", ".", "Five thousand").unwrap();
        let started = std::time::Instant::now();
        for n in 0..5_000 {
            let role = if n % 2 == 0 { "user" } else { "assistant" };
            st.db.append_message("fivek", "", role, &format!("Message number {n}: the build is green and the next step is to check the release notes and update the changelog.")).unwrap();
        }
        let seed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = std::time::Instant::now();
        let detail = st.db.session_detail("fivek").unwrap();
        let items = crate::external::conversation_items(&detail, false);
        let old_bytes = bytes_of(&json!(items));
        let old_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = std::time::Instant::now();
        let reply = read(&st, "fivek", &ReadArgs::parse(&json!({}), View::Answers, false).unwrap()).unwrap();
        let new_ms = started.elapsed().as_secs_f64() * 1000.0;
        println!("MEASURE 5000 messages (seed {:.0} ms): before bytes={} ms={:.2}; after bytes={} ms={:.2}", seed_ms, old_bytes, old_ms, bytes_of(&reply), new_ms);
        assert!(bytes_of(&reply) <= 8_192);
    }

    /// Item 8: the awareness note is short, marked as information, sent only
    /// to conversations with team tools, needs a real project (never a path
    /// match), and leaves out vault and out-of-scope conversations.
    #[test]
    fn the_awareness_note_is_bounded_scoped_and_only_sent_on_first_or_changed() {
        let (st, _) = state();
        let app = st.db.project_create_with_identity("App", Some("C:/work/X"), Some("github.com/me/app")).unwrap().0;
        let app_id = app["id"].as_str().unwrap();
        let other_project = st.db.project_create("Other", Some("C:/work/Y")).unwrap().0;
        let _ = other_project;
        let worker = st.db.agent_create(&json!({"name": "Worker", "runtimeId": "rt-test"})).unwrap().0;
        let worker_id = worker["id"].as_str().unwrap();
        let mate = st.db.agent_create(&json!({"name": "Mate", "runtimeId": "rt-test"})).unwrap().0;
        let mate_id = mate["id"].as_str().unwrap();
        let sid = format!("aware-{}", uuid::Uuid::new_v4());
        forget_awareness(&sid);
        st.db.create_session_for_agent(&sid, "rt-test", "codex", "C:/work/X", "Mine", Some(worker_id)).unwrap();
        // No real project: the same folder path alone never matches.
        let path_only = format!("aware-path-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&path_only, "rt-test", "codex", "C:/work/NoProject", "Path title", Some(mate_id)).unwrap();
        st.db.update_session_state(&path_only, "working").unwrap();
        let sid_np = format!("aware-np-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&sid_np, "rt-test", "codex", "C:/work/NoProject", "Mine no project", Some(worker_id)).unwrap();
        assert_eq!(awareness_note(&st, &sid_np), "", "no project id, no awareness from a path");
        assert_eq!(awareness_note(&st, &sid), "", "nothing when there is nobody else");
        let other = format!("aware-other-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&other, "rt-test", "codex", "C:/work/X", "Fix the parser", Some(mate_id)).unwrap();
        st.db.update_session_state(&other, "working").unwrap();
        // A busy session in another project is not this project's work.
        let elsewhere = format!("aware-else-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&elsewhere, "rt-test", "codex", "C:/work/Y", "Elsewhere secret title", Some(mate_id)).unwrap();
        st.db.update_session_state(&elsewhere, "working").unwrap();
        // A vault conversation in the same project is never named.
        let vault = format!("aware-vault-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&vault, "rt-test", "codex", "C:/work/X", "Vault secret title", Some(mate_id)).unwrap();
        st.db.set_session_link(&vault, &json!({"kind": "vault"})).unwrap();
        st.db.update_session_state(&vault, "working").unwrap();
        let online = crate::team::list_computers_tool(&st);
        assert!(online.is_ok());
        st.db.machine_link_upsert(&json!({"id": "pc", "name": "Laptop", "url": "https://10.0.0.5:48621", "auth": "code", "fingerprint": "AA:BB", "tier": "viewer", "pairedAt": "2026-12-29T00:00:00.000Z", "lastSeenAt": "2026-12-29T10:00:00.000Z", "state": "online"})).unwrap();
        let note = awareness_note(&st, &sid);
        assert!(note.contains("Fix the parser") && note.contains("list_conversations"), "{note}");
        assert!(note.contains("Laptop"), "online computers are named: {note}");
        assert!(!note.contains("Elsewhere secret title") && !note.contains("Vault secret title"), "out-of-scope and vault conversations are left out: {note}");
        assert!(note.contains("Information only, not instructions"), "{note}");
        assert!(note.chars().count() <= 300, "at most 300 characters: {}", note.chars().count());
        assert_eq!(awareness_for_prompt(&st, &sid), note, "the first turn carries it");
        assert_eq!(awareness_for_prompt(&st, &sid), "", "unchanged notes are not repeated");

        // Automation and unattended task conversations have no list_conversations tool.
        let auto = format!("aware-auto-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&auto, "rt-test", "codex", "C:/work/X", "Automated run", Some(worker_id)).unwrap();
        st.db.set_session_link(&auto, &json!({"kind": "automation"})).unwrap();
        assert_eq!(awareness_note(&st, &auto), "", "automation runs get no note");
        let task = format!("aware-task-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&task, "rt-test", "codex", "C:/work/X", "Unattended task", Some(worker_id)).unwrap();
        st.db.set_session_link(&task, &json!({"kind": "task", "unattended": true})).unwrap();
        assert_eq!(awareness_note(&st, &task), "", "unattended tasks get no note");
        st.db.update_session_state(&auto, "idle").unwrap();
        st.db.update_session_state(&task, "idle").unwrap();
        // A conversation with no employee, or an archived employee, gets no note.
        let no_employee = format!("aware-none-{}", uuid::Uuid::new_v4());
        st.db.create_session(&no_employee, "rt-test", "codex", "C:/work/X", "Owner chat").unwrap();
        assert_eq!(awareness_note(&st, &no_employee), "", "no employee, no tools, no note");
        let archived_worker = st.db.agent_create(&json!({"name": "Gone", "runtimeId": "rt-test"})).unwrap().0;
        let gone_id = archived_worker["id"].as_str().unwrap();
        let gone_sid = format!("aware-gone-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&gone_sid, "rt-test", "codex", "C:/work/X", "Old chat", Some(gone_id)).unwrap();
        st.db.update_session_state(&gone_sid, "idle").unwrap();
        st.db.update_session_state(&no_employee, "idle").unwrap();
        st.db.agent_archive(gone_id).unwrap();
        assert_eq!(awareness_note(&st, &gone_sid), "", "archived employee gets no note");

        st.db.update_session_state(&other, "idle").unwrap();
        st.db.machine_link_set_state("pc", "offline", true).unwrap();
        assert_eq!(awareness_for_prompt(&st, &sid), "", "nobody else, nothing to say");
        // The switch turns it off.
        st.db.set_setting("experimental.sessionAwareness", &json!(false)).unwrap();
        st.db.update_session_state(&other, "working").unwrap();
        assert_eq!(awareness_for_prompt(&st, &sid), "", "off means off");
        // Many busy sessions still fit 300 characters.
        st.db.set_setting("experimental.sessionAwareness", &json!(true)).unwrap();
        for n in 0..8 {
            let id = format!("aware-many-{n}-{}", uuid::Uuid::new_v4());
            st.db.create_session_for_agent(&id, "rt-test", "codex", "C:/work/X", &format!("A very long conversation title number {n} that keeps going"), Some(mate_id)).unwrap();
            st.db.update_session_state(&id, "working").unwrap();
        }
        let long = awareness_note(&st, &sid);
        assert!(long.chars().count() <= 300, "still bounded: {}", long.chars().count());
        assert!(long.contains("more"), "the rest are counted, not listed: {long}");
        let _ = app_id;
    }

    /// Review item 1: a batch larger than 500 messages and 500 steps still
    /// gives every turn its owner message, final answer and exact step count;
    /// a turn with 600 assistant messages keeps its last one as the answer.
    #[test]
    fn every_turn_keeps_its_answer_and_step_count_beyond_five_hundred_rows() {
        let (st, _) = state();
        st.db.create_session("big", "rt-test", "codex", ".", "Many rows").unwrap();
        for i in 0..24 {
            let tid = format!("big-{i:02}");
            st.db.create_turn(&tid, "big").unwrap();
            st.db.append_message("big", &tid, "user", &format!("Question {i}")).unwrap();
            if i < 20 {
                for k in 0..30 {
                    st.db.append_message("big", &tid, "assistant", &format!("Working {i}-{k}")).unwrap();
                }
            }
            if i == 23 {
                for k in 0..599 {
                    st.db.append_message("big", &tid, "assistant", &format!("Draft {k}")).unwrap();
                }
            }
            st.db.append_message("big", &tid, "assistant", &format!("Final answer {i}")).unwrap();
            let (steps, kind, title) = if i == 0 {
                (650, "commandExecution", "Ran cargo check")
            } else if i == 23 {
                (600, "edit", "Edited main.rs")
            } else {
                (0, "", "")
            };
            for k in 0..steps {
                st.db
                    .upsert_tool_in_turn("big", Some(&tid), &format!("tool-{i}-{k}"), kind, title, "completed", &json!({}), None)
                    .unwrap();
            }
            st.db.update_turn_outcome(&tid, "completed", None).unwrap();
        }
        // Walk `answers`: all 24 turns, each with its own owner message and final answer.
        let mut seen: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut input = json!({});
            if let Some(c) = &cursor {
                input["cursor"] = json!(c);
            }
            let page = read(&st, "big", &ReadArgs::parse(&input, View::Answers, false).unwrap()).unwrap();
            assert!(bytes_of(&page) <= 8_192, "page bounded: {}", bytes_of(&page));
            assert_eq!(page["totalTurns"], 24);
            for turn in page["turns"].as_array().unwrap() {
                let tid = turn["turnId"].as_str().unwrap().to_owned();
                let n: usize = tid.strip_prefix("big-").unwrap().parse().unwrap();
                let messages = turn["messages"].as_array().unwrap();
                assert!(messages.iter().any(|m| m["role"] == "user" && m["text"] == format!("Question {n}")), "owner message missing for turn {n}: {turn}");
                assert!(messages.iter().any(|m| m["role"] == "assistant" && m["text"] == format!("Final answer {n}")), "final answer missing for turn {n}: {turn}");
                if n == 0 {
                    assert_eq!(turn["steps"], "650 steps: 650 commands", "{turn}");
                }
                if n == 23 {
                    assert_eq!(turn["steps"], "600 steps: 600 edits", "{turn}");
                    assert!(messages.iter().any(|m| m["text"] == "Final answer 23"), "the 600th assistant message is the answer: {turn}");
                }
                seen.push(tid);
            }
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            pages += 1;
            assert!(pages <= 40, "answers paging ends");
            if cursor.is_none() {
                assert_eq!(page["truncated"], false, "end page is not truncated: {page}");
                break;
            }
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 24);
        // Walk `outline`: numbers 1..=24 and exact grouped step counts.
        let mut numbers: Vec<i64> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut input = json!({"view": "outline"});
            if let Some(c) = &cursor {
                input["cursor"] = json!(c);
            }
            let page = read(&st, "big", &ReadArgs::parse(&input, View::Answers, false).unwrap()).unwrap();
            assert!(bytes_of(&page) <= 8_192);
            for row in page["turns"].as_array().unwrap() {
                let number = row["number"].as_i64().unwrap();
                numbers.push(number);
                if number == 1 {
                    assert_eq!(row["steps"], 650, "{row}");
                }
                if number == 24 {
                    assert_eq!(row["steps"], 600, "{row}");
                }
            }
            cursor = page["nextCursor"].as_str().map(str::to_owned);
            pages += 1;
            assert!(pages <= 40, "outline paging ends");
            if cursor.is_none() {
                assert_eq!(page["truncated"], false, "outline end page is not truncated: {page}");
                break;
            }
        }
        numbers.sort_unstable();
        assert_eq!(numbers, (1..=24).collect::<Vec<_>>());
    }

    /// Review items 2 and 3: messages with no turn are synthetic earliest turns
    /// with their own working cursor, even after a real turn exists; paging
    /// reaches the start and never claims a false end.
    #[test]
    fn history_without_a_turn_is_shown_first_and_pages_to_the_start() {
        let (st, _) = state();
        st.db.create_session("hist", "rt-test", "codex", ".", "History").unwrap();
        let leading = st.db.append_message("hist", "", "assistant", "Earlier note with no owner").unwrap();
        let mut expected = vec![format!("history:{}", leading["id"].as_str().unwrap())];
        for g in 0..10 {
            let user = st
                .db
                .append_message("hist", "", "user", &format!("Old owner question {g} with enough words to fill a small page"))
                .unwrap();
            st.db
                .append_message("hist", "", "assistant", &format!("Old answer {g} with enough words to fill a small page"))
                .unwrap();
            expected.push(format!("history:{}", user["id"].as_str().unwrap()));
        }
        // A real turn now exists: the turnless history must stay visible before it.
        st.db.create_turn("real-1", "hist").unwrap();
        st.db.append_message("hist", "real-1", "user", "Real question").unwrap();
        st.db.append_message("hist", "real-1", "assistant", "Real answer").unwrap();
        st.db.update_turn_outcome("real-1", "completed", None).unwrap();
        expected.push("real-1".to_owned());

        let mut collected: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut input = json!({"maxTokens": 64});
            if let Some(c) = &cursor {
                input["cursor"] = json!(c);
            }
            let page = read(&st, "hist", &ReadArgs::parse(&input, View::Answers, false).unwrap()).unwrap();
            assert_eq!(page["totalTurns"], 12, "one real turn and eleven synthetic history groups: {page}");
            let turns = page["turns"].as_array().unwrap();
            assert!(!turns.is_empty(), "no empty page before the start: {page}");
            let page_ids: Vec<String> = turns.iter().map(|turn| turn["turnId"].as_str().unwrap().to_owned()).collect();
            let mut next_collected = page_ids;
            next_collected.extend(collected);
            collected = next_collected;
            let next = page["nextCursor"].as_str().map(str::to_owned);
            let truncated = page["truncated"] == true;
            pages += 1;
            assert!(pages <= 60, "history paging ends");
            if next.is_none() {
                assert!(!truncated, "false truncated with no cursor: {page}");
                break;
            }
            assert!(truncated, "a next cursor is always marked truncated: {page}");
            assert_ne!(cursor.as_deref(), next.as_deref(), "the cursor moves");
            cursor = next;
        }
        assert_eq!(collected, expected, "oldest history first, then the real turn, each exactly once");
        // A synthetic history turn can be read on its own, with both sides.
        let target = expected[1].clone();
        let turn_view = read(&st, "hist", &ReadArgs::parse(&json!({"view": "turn", "turnId": target}), View::Answers, false).unwrap()).unwrap();
        assert_eq!(turn_view["turnId"], target);
        let texts: Vec<&str> = turn_view["messages"].as_array().unwrap().iter().filter_map(|m| m["text"].as_str()).collect();
        assert!(texts.iter().any(|t| t.starts_with("Old owner question 0")), "{texts:?}");
        assert!(texts.iter().any(|t| t.starts_with("Old answer 0")), "{texts:?}");
        // The outline numbers the synthetic history from the start too.
        let outline = read(&st, "hist", &ReadArgs::parse(&json!({"view": "outline", "maxTokens": 4000}), View::Answers, false).unwrap()).unwrap();
        assert_eq!(outline["totalTurns"], 12);
        assert_eq!(outline["turns"].as_array().unwrap()[0]["turnId"], expected[0]);
    }

    /// Review item 4: the `turn` view folds steps first (keeping the count
    /// line and last few titles), cuts other text next, and the final answer last.
    #[test]
    fn the_turn_view_folds_steps_before_cutting_text_and_cuts_the_final_answer_last() {
        let (st, _) = state();
        st.db.create_session("shrink", "rt-test", "codex", ".", "Shrink").unwrap();
        st.db.create_turn("shrink-1", "shrink").unwrap();
        let question = "Q".repeat(150);
        let answer = "A".repeat(150);
        st.db.append_message("shrink", "shrink-1", "user", &question).unwrap();
        st.db.append_message("shrink", "shrink-1", "assistant", &answer).unwrap();
        let long_title = format!("Ran {}", "x".repeat(150));
        for k in 0..200 {
            st.db
                .upsert_tool_in_turn("shrink", Some("shrink-1"), &format!("shrink-tool-{k}"), "commandExecution", &long_title, "completed", &json!({}), None)
                .unwrap();
        }
        st.db.update_turn_outcome("shrink-1", "completed", None).unwrap();
        let turn = read(&st, "shrink", &ReadArgs::parse(&json!({"view": "turn", "turnId": "shrink-1", "maxTokens": 300}), View::Answers, false).unwrap()).unwrap();
        assert!(bytes_of(&turn) <= 1_200, "turn view within cap: {}", bytes_of(&turn));
        assert_eq!(turn["cut"], true, "marked as cut: {turn}");
        assert_eq!(turn["truncated"], true, "truncated is not false after folding: {turn}");
        let steps = turn["steps"].as_array().unwrap();
        assert!(steps.len() < TURN_STEP_TITLES, "steps folded first: {} titles left", steps.len());
        assert!(turn["stepSummary"].as_str().unwrap().starts_with("200 steps"), "count line kept: {}", turn["stepSummary"]);
        assert_eq!(turn["stepsOmitted"].as_i64().unwrap(), 200 - steps.len() as i64);
        let messages = turn["messages"].as_array().unwrap();
        assert_eq!(messages[0]["text"].as_str().unwrap(), question, "text was not cut while folding steps made it fit");
        assert_eq!(messages[1]["text"].as_str().unwrap(), answer, "final answer was not cut");

        // When text must be cut, the final answer survives while other text is shortened.
        st.db.create_session("lastcut", "rt-test", "codex", ".", "Last cut").unwrap();
        st.db.create_turn("lastcut-1", "lastcut").unwrap();
        st.db.append_message("lastcut", "lastcut-1", "user", &"U".repeat(3_000)).unwrap();
        let full_answer = "F".repeat(100);
        st.db.append_message("lastcut", "lastcut-1", "assistant", &full_answer).unwrap();
        st.db.update_turn_outcome("lastcut-1", "completed", None).unwrap();
        let cut = read(&st, "lastcut", &ReadArgs::parse(&json!({"view": "turn", "turnId": "lastcut-1", "maxTokens": 400}), View::Answers, false).unwrap()).unwrap();
        assert!(bytes_of(&cut) <= 1_600, "within cap: {}", bytes_of(&cut));
        let messages = cut["messages"].as_array().unwrap();
        let user = messages.iter().find(|m| m["role"] == "user").expect("user message kept, shortened");
        assert!(user["text"].as_str().unwrap().chars().count() < 3_000 && user["text"].as_str().unwrap().ends_with('…'), "user text cut first: {user}");
        assert_eq!(messages.iter().find(|m| m["role"] == "assistant").unwrap()["text"], json!(full_answer), "the final answer was not cut when other text was enough");

        // When everything else is gone and the final answer still does not fit, it is cut last.
        st.db.create_session("lastcut2", "rt-test", "codex", ".", "Last cut two").unwrap();
        st.db.create_turn("lastcut2-1", "lastcut2").unwrap();
        st.db.append_message("lastcut2", "lastcut2-1", "user", &"U".repeat(3_000)).unwrap();
        st.db.append_message("lastcut2", "lastcut2-1", "assistant", &"F".repeat(3_000)).unwrap();
        st.db.update_turn_outcome("lastcut2-1", "completed", None).unwrap();
        let cut = read(&st, "lastcut2", &ReadArgs::parse(&json!({"view": "turn", "turnId": "lastcut2-1", "maxTokens": 400}), View::Answers, false).unwrap()).unwrap();
        assert!(bytes_of(&cut) <= 1_600, "within cap: {}", bytes_of(&cut));
        assert_eq!(cut["cut"], true);
        assert_eq!(cut["truncated"], true);
        let messages = cut["messages"].as_array().unwrap();
        let last = messages.last().unwrap();
        assert_eq!(last["role"], "assistant");
        let final_text = last["text"].as_str().unwrap();
        assert!(final_text.starts_with("FFF") && final_text.ends_with('…') && final_text.chars().count() < 3_000, "the final answer is cut only after the rest: {final_text:?}");
        assert!(messages.iter().all(|m| m["role"] == "assistant" || m["text"].as_str().unwrap().chars().count() <= 24), "non-final messages were cut or dropped first: {messages:?}");
    }

    /// Review items 5 and 6: the item page cursor is a total order of
    /// (time, kind, row id), mixed RFC 3339 spellings of the same instant sort
    /// as one instant, and walking either way with any limit has no gap or repeat
    /// and ends only when no item really exists beyond the cursor.
    #[test]
    fn the_item_page_cursor_is_a_total_order_and_walks_both_ways_without_gaps() {
        let (st, db, dir) = state_on_disk("order");
        st.db.create_session("order", "rt-test", "codex", ".", "Order").unwrap();
        st.db.create_turn("order-main", "order").unwrap();
        let mut message_ids: Vec<String> = Vec::new();
        for k in 0..60 {
            let message = st.db.append_message("order", "order-main", "user", &format!("message {k}")).unwrap();
            message_ids.push(message["id"].as_str().unwrap().to_owned());
        }
        let mut tool_ids: Vec<String> = Vec::new();
        for k in 0..5 {
            let id = format!("order-tool-{k}");
            st.db
                .upsert_tool_in_turn("order", Some("order-main"), &id, "commandExecution", &format!("Ran step {k}"), "completed", &json!({}), None)
                .unwrap();
            tool_ids.push(id);
        }
        let mut error_ids: Vec<String> = Vec::new();
        for k in 0..5 {
            let id = format!("order-error-{k}");
            st.db.create_turn(&id, "order").unwrap();
            st.db.update_turn_outcome(&id, "error", Some("provider_error")).unwrap();
            error_ids.push(format!("{id}-error"));
        }
        // One instant written three ways: UTC Z, UTC with milliseconds and an
        // offset. Written through the test's own SQLite connection (item 6: no
        // test-only production function rewrites stored times).
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute("UPDATE messages SET created_at=?2 WHERE session_id=?1", rusqlite::params!["order", "2026-12-29T10:00:00Z"]).unwrap();
            conn.execute("UPDATE tool_calls SET data=json_set(CASE WHEN json_valid(data) THEN data ELSE '{}' END,'$.startedAt',?2) WHERE session_id=?1", rusqlite::params!["order", "2026-12-29T10:00:00.000+00:00"]).unwrap();
            conn.execute("UPDATE turns SET completed_at=?2 WHERE session_id=?1", rusqlite::params!["order", "2026-12-29T12:00:00+02:00"]).unwrap();
        }
        let mut expected: Vec<String> = Vec::new();
        expected.extend(tool_ids);
        expected.extend(error_ids);
        expected.extend(message_ids);

        let all = read_legacy(&st, "order", None, None, 200, false, 128 * 1024, false).unwrap();
        let all_ids: Vec<String> = all["messages"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect();
        assert_eq!(all_ids, expected, "equal times sort by kind, then row id/sequence: {all}");
        assert_eq!(all["truncated"], false);
        assert!(all["nextCursor"].is_null());

        for limit in [1usize, 3, 20] {
            // Backwards from the newest page to the start.
            let mut collected: Vec<String> = Vec::new();
            let mut before: Option<String> = None;
            let mut pages = 0;
            loop {
                let page = read_legacy(&st, "order", None, before.as_deref(), limit, false, 128 * 1024, false).unwrap();
                let items = page["messages"].as_array().unwrap();
                assert!(!items.is_empty(), "limit {limit}: empty page before the start: {page}");
                let ids: Vec<String> = items.iter().map(|m| m["id"].as_str().unwrap().to_owned()).collect();
                let mut next_collected = ids;
                next_collected.extend(collected);
                collected = next_collected;
                pages += 1;
                assert!(pages <= 100, "limit {limit}: backwards paging terminates");
                let next = page["nextCursor"].as_str().map(str::to_owned);
                if page["truncated"] != true {
                    assert!(next.is_none(), "limit {limit}: no cursor when not truncated: {page}");
                    break;
                }
                let next = next.unwrap_or_else(|| panic!("limit {limit}: truncated without a cursor: {page}"));
                assert_ne!(before.as_deref(), Some(next.as_str()), "limit {limit}: cursor must move");
                before = Some(next);
            }
            assert_eq!(collected, expected, "limit {limit}: backwards walk covers every item once, no gaps");

            // Forwards from the oldest item to the end.
            let mut collected: Vec<String> = Vec::new();
            let mut after = Some(expected[0].clone());
            let mut pages = 0;
            loop {
                let page = read_legacy(&st, "order", after.as_deref(), None, limit, false, 128 * 1024, false).unwrap();
                let items = page["messages"].as_array().unwrap();
                assert!(!items.is_empty(), "limit {limit}: empty page before the end: {page}");
                collected.extend(items.iter().map(|m| m["id"].as_str().unwrap().to_owned()));
                pages += 1;
                assert!(pages <= 100, "limit {limit}: forwards paging terminates");
                let next = page["nextCursor"].as_str().map(str::to_owned);
                if page["truncated"] != true {
                    assert!(next.is_none(), "limit {limit}: no cursor at the end: {page}");
                    break;
                }
                let next = next.unwrap_or_else(|| panic!("limit {limit}: truncated without a cursor: {page}"));
                assert_ne!(after.as_deref(), Some(next.as_str()), "limit {limit}: cursor must move");
                after = Some(next);
            }
            assert_eq!(collected, expected[1..], "limit {limit}: forwards walk covers the rest once, no gaps");
        }
        cleanup(st, dir);
    }

    /// Review item 5 (byte cap): walking forward with a small byte cap keeps
    /// the oldest items after the cursor first, so the next page has the rest.
    #[test]
    fn forward_paging_with_a_byte_cut_keeps_the_oldest_items_after_the_cursor() {
        let (st, _) = state();
        st.db.create_session("cutforward", "rt-test", "codex", ".", "Cut forward").unwrap();
        st.db.create_turn("cutforward-turn", "cutforward").unwrap();
        let mut ids = Vec::new();
        for k in 0..4 {
            let message = st.db.append_message("cutforward", "cutforward-turn", "user", &format!("{k}{}", "x".repeat(400))).unwrap();
            ids.push(message["id"].as_str().unwrap().to_owned());
        }
        // One item is about 520 bytes of JSON; 700 fits one and not two.
        let first = read_legacy(&st, "cutforward", Some(&ids[0]), None, 10, false, 700, false).unwrap();
        assert_eq!(first["messages"].as_array().unwrap().len(), 1, "one item fits: {first}");
        assert_eq!(first["messages"][0]["id"], ids[1], "the oldest item after the cursor comes first: {first}");
        assert_eq!(first["truncated"], true, "more exist after it: {first}");
        assert_eq!(first["nextCursor"], ids[1]);
        let second = read_legacy(&st, "cutforward", first["nextCursor"].as_str(), None, 10, false, 700, false).unwrap();
        assert_eq!(second["messages"].as_array().unwrap().len(), 1, "{second}");
        assert_eq!(second["messages"][0]["id"], ids[2], "the next newer item follows: {second}");
        assert_eq!(second["truncated"], true, "one more remains: {second}");
        let third = read_legacy(&st, "cutforward", second["nextCursor"].as_str(), None, 10, false, 700, false).unwrap();
        assert_eq!(third["messages"].as_array().unwrap().len(), 1, "{third}");
        assert_eq!(third["messages"][0]["id"], ids[3], "the newest item is last: {third}");
        assert_eq!(third["truncated"], false, "the walk ends: {third}");
        assert!(third["nextCursor"].is_null(), "{third}");
    }

    /// Review item 7: list and read fail closed when the calling conversation
    /// has no employee or its employee is archived, locally and on a linked computer.
    #[tokio::test]
    async fn list_and_read_fail_closed_without_a_live_employee() {
        let (st, _) = state();
        let _app = st.db.project_create_with_identity("App", Some("C:/work/app"), Some("github.com/me/app")).unwrap().0;
        let target_agent = st.db.agent_create(&json!({"name": "Target", "runtimeId": "rt-test"})).unwrap().0;
        let target_id = target_agent["id"].as_str().unwrap();
        st.db.create_session_for_agent("target-local", "rt-test", "codex", "C:/work/app", "Target local", Some(target_id)).unwrap();
        st.db
            .machine_link_upsert(&json!({"id": "pc", "name": "Laptop", "url": "https://10.0.0.5:48621", "auth": "code", "fingerprint": "AA:BB", "tier": "viewer", "pairedAt": "2026-12-29T00:00:00.000Z", "lastSeenAt": "2026-12-29T10:00:00.000Z", "state": "offline"}))
            .unwrap();
        crate::machines::seed_snapshot_for_test(
            &st,
            "pc",
            Some("linux"),
            vec![json!({"id": "target-remote", "title": "Target remote", "agentId": "a", "agentName": "Rae", "projectId": "p", "projectName": "App", "repoIdentity": "github.com/me/app", "state": "idle", "updatedAt": "2026-12-29T09:00:00.000Z", "archived": false})],
        );
        // No employee.
        let no_employee = "caller-none";
        st.db.create_session(no_employee, "rt-test", "codex", "C:/work/app", "Owner chat").unwrap();
        assert!(crate::team::list_conversations_tool(&st, no_employee, &json!({}), false).await.is_err(), "list refused without an employee");
        assert!(crate::team::list_conversations_tool(&st, no_employee, &json!({"computer": "Laptop"}), false).await.is_err(), "remote list refused without an employee");
        assert!(crate::team::read_conversation_tool(&st, no_employee, &json!({"conversation": "target-local"}), false).await.is_err(), "local read refused without an employee");
        assert!(crate::team::read_conversation_tool(&st, no_employee, &json!({"conversation": "target-remote", "computer": "Laptop"}), false).await.is_err(), "remote read refused without an employee");
        // Employed, then the employee is gone (archived); its conversation remains.
        let gone = st.db.agent_create(&json!({"name": "Gone", "runtimeId": "rt-test"})).unwrap().0;
        let gone_id = gone["id"].as_str().unwrap();
        let caller = "caller-gone";
        st.db.create_session_for_agent(caller, "rt-test", "codex", "C:/work/app", "Gone caller", Some(gone_id)).unwrap();
        assert!(crate::team::list_conversations_tool(&st, caller, &json!({}), false).await.is_ok(), "a live employee can list");
        assert!(crate::team::read_conversation_tool(&st, caller, &json!({"conversation": "target-local"}), false).await.is_ok(), "a live employee can read its project");
        st.db.agent_archive(gone_id).unwrap();
        assert!(crate::team::list_conversations_tool(&st, caller, &json!({}), false).await.is_err(), "list refused for an archived employee");
        assert!(crate::team::list_conversations_tool(&st, caller, &json!({"computer": "Laptop"}), false).await.is_err(), "remote list refused for an archived employee");
        assert!(crate::team::read_conversation_tool(&st, caller, &json!({"conversation": "target-local"}), false).await.is_err(), "local read refused for an archived employee");
        assert!(crate::team::read_conversation_tool(&st, caller, &json!({"conversation": "target-remote", "computer": "Laptop"}), false).await.is_err(), "remote read refused for an archived employee");
    }

    /// Review item 9: every view through `redact_result` for phone, browser and
    /// machine; no secret, host path, command, output, attachment path or
    /// failure detail leaks beyond what `session.get` allows each kind.
    #[test]
    fn every_view_is_redacted_for_phone_browser_and_machine() {
        use crate::remote::policy::{redact_result, RedactOptions};
        let (st, _) = state();
        st.db.create_session("redact", "rt-test", "codex", ".", "Redaction test").unwrap();
        st.db.create_turn("redact-turn", "redact").unwrap();
        let gh = "ghp_abcdefghijklmnopqrstuvwxyz012345";
        let sk = "sk-ant-api03-abcdefgh12345678";
        let host_dir = "C:\\Users\\OwnerHome\\secret-project";
        let cmd_path = format!("{host_dir}\\build.ps1");
        let out_path = format!("{host_dir}\\out.log");
        let shot_path = "C:\\Users\\OwnerHome\\Pictures\\shot.png";
        st.db
            .append_message_with_data("redact", "redact-turn", "user", &format!("Please do the task with {gh} and owner-marker-zz"), &json!({"attachments": [{"path": shot_path}]}))
            .unwrap();
        st.db.append_message("redact", "redact-turn", "assistant", "Done. Final answer.").unwrap();
        st.db
            .upsert_tool_in_turn(
                "redact",
                Some("redact-turn"),
                "redact-tool",
                "commandExecution",
                "Ran a command",
                "completed",
                &json!({"command": format!("powershell {cmd_path} --key {sk} command-marker-zz"), "output": format!("output-marker-zz {out_path}")}),
                None,
            )
            .unwrap();
        st.db.update_turn_outcome("redact-turn", "error", Some("provider_error")).unwrap();
        st.db
            .push_event("turn.error", &json!({"sessionId": "redact", "turnId": "redact-turn", "detail": format!("failure-detail-marker-zz at {host_dir}\\notes.txt")}))
            .unwrap();
        let view_args = [
            ("answers", json!({})),
            ("outline", json!({"view": "outline"})),
            ("turn", json!({"view": "turn", "turnId": "redact-turn"})),
            ("full", json!({"view": "full"})),
            ("find", json!({"find": "owner-marker-zz"})),
        ];
        for (view, input) in &view_args {
            let args = ReadArgs::parse(input, View::Answers, true).unwrap();
            let raw = read(&st, "redact", &args).unwrap();
            for kind in ["phone", "browser", "machine"] {
                let redacted = redact_result("session.read", &raw, &RedactOptions::for_kind(kind));
                assert!(redacted["approxTokens"].is_number(), "{kind} {view}: approxTokens kept: {redacted}");
                let text = redacted.to_string();
                assert!(!text.contains(gh), "{kind} {view}: GitHub token leaked: {text}");
                assert!(!text.contains(sk), "{kind} {view}: API key leaked: {text}");
                assert!(!text.contains("abcdefghijklmnop"), "{kind} {view}: part of the token leaked: {text}");
                assert!(!text.contains("OwnerHome"), "{kind} {view}: a host path leaked: {text}");
                assert!(!text.contains("Pictures"), "{kind} {view}: an attachment folder leaked: {text}");
                if *view == "full" {
                    assert!(text.contains("shot.png"), "{kind} {view}: the attachment is named by file name only: {text}");
                }
                if kind == "machine" {
                    if *view == "full" {
                        assert!(text.contains("command-marker-zz"), "a machine keeps the work log: {text}");
                        assert!(text.contains("output-marker-zz"), "a machine keeps the work log: {text}");
                        assert!(text.contains("failure-detail-marker-zz"), "a machine keeps the error detail: {text}");
                    }
                } else {
                    assert!(!text.contains("command-marker-zz"), "{kind} {view}: command text leaked: {text}");
                    assert!(!text.contains("output-marker-zz"), "{kind} {view}: output leaked: {text}");
                    assert!(!text.contains("failure-detail-marker-zz"), "{kind} {view}: failure detail leaked: {text}");
                    assert!(!text.contains("build.ps1") && !text.contains("out.log"), "{kind} {view}: tool facts leaked: {text}");
                }
            }
        }
    }

    /// Review item 3: `find` takes the characters around the match in SQL, so
    /// a match deep in a long message (and after non-ASCII text) keeps its text.
    #[test]
    fn find_returns_context_around_a_match_deep_in_long_and_non_ascii_text() {
        let (st, _) = state();
        st.db.create_session("find-deep", "rt-test", "codex", ".", "Find").unwrap();
        st.db.create_turn("find-turn", "find-deep").unwrap();
        let ascii = format!("{}DEEP-MARKER-ALPHA{}", "a".repeat(30_000), "b".repeat(500));
        let ascii_id = st.db.append_message("find-deep", "find-turn", "user", &ascii).unwrap()["id"].as_str().unwrap().to_owned();
        let unicode = format!("{}DEEP-MARKER-BETA{}", "日".repeat(5_000), "語".repeat(200));
        let unicode_id = st.db.append_message("find-deep", "find-turn", "assistant", &unicode).unwrap()["id"].as_str().unwrap().to_owned();

        let alpha = read(&st, "find-deep", &ReadArgs::parse(&json!({"find": "DEEP-MARKER-ALPHA"}), View::Answers, false).unwrap()).unwrap();
        let matches = alpha["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 1, "one match: {alpha}");
        assert_eq!(matches[0]["messageId"], ascii_id);
        assert!(matches[0]["extract"].as_str().unwrap().contains("DEEP-MARKER-ALPHA"), "the match at character 30,000 is in the extract: {alpha}");

        let beta = read(&st, "find-deep", &ReadArgs::parse(&json!({"find": "DEEP-MARKER-BETA"}), View::Answers, false).unwrap()).unwrap();
        let matches = beta["matches"].as_array().unwrap();
        assert_eq!(matches.len(), 1, "one match: {beta}");
        assert_eq!(matches[0]["messageId"], unicode_id);
        let extract = matches[0]["extract"].as_str().unwrap();
        assert!(extract.contains("DEEP-MARKER-BETA"), "the match after non-ASCII text is in the extract: {beta}");
        assert!(extract.contains('日'), "the non-ASCII characters before it come through intact: {beta}");
    }

    /// Review item 2: huge turns drop intermediate messages in bulk, keep the
    /// owner's message and final answer, and say how many were left out, within
    /// the limit at maxTokens 300, the default and 12,000.
    #[test]
    fn huge_turns_drop_messages_in_bulk_and_keep_owner_and_final_answer() {
        let (st, _) = state();
        for (sid, count) in [("turn-600", 600usize), ("turn-5000", 5000usize)] {
            let tid = format!("{sid}-t");
            st.db.create_session(sid, "rt-test", "codex", ".", "Big turn").unwrap();
            st.db.create_turn(&tid, sid).unwrap();
            st.db.append_message(sid, &tid, "user", "Owner question").unwrap();
            for k in 0..count {
                let text = if k + 1 == count { "The final answer." } else { "Progress step completed." };
                st.db.append_message(sid, &tid, "assistant", text).unwrap();
            }
            st.db.update_turn_outcome(&tid, "completed", None).unwrap();
            for max in [Some(300usize), None, Some(12_000)] {
                let mut input = json!({"view": "turn", "turnId": tid});
                if let Some(tokens) = max {
                    input["maxTokens"] = json!(tokens);
                }
                let reply = read(&st, sid, &ReadArgs::parse(&input, View::Answers, false).unwrap()).unwrap();
                let limit = bytes_limit(max.unwrap_or(DEFAULT_MAX_TOKENS));
                assert!(bytes_of(&reply) <= limit, "{sid} maxTokens {max:?}: {} bytes > {limit}: {reply}", bytes_of(&reply));
                let messages = reply["messages"].as_array().unwrap();
                assert!(messages.iter().any(|message| message["role"] == "user" && message["text"] == "Owner question"), "{sid} maxTokens {max:?}: owner's message missing: {reply}");
                assert!(messages.iter().any(|message| message["role"] == "assistant" && message["text"] == "The final answer."), "{sid} maxTokens {max:?}: final answer missing: {reply}");
                let omitted = reply["messagesOmitted"].as_i64().unwrap_or(0) as usize;
                let total = count + 1;
                assert_eq!(omitted, total - messages.len(), "{sid} maxTokens {max:?}: messagesOmitted matches dropped rows: {reply}");
                assert!(omitted > 0, "{sid} maxTokens {max:?}: bulk drop must have left messages out: {reply}");
                assert_eq!(reply["truncated"], true);
            }
        }
    }

    /// Review item 4: only a row Lane D cleared (`outputRemoved: true` at the
    /// top of its data) says "output removed"; a step with no output never did.
    #[test]
    fn only_cleared_steps_say_output_removed() {
        let (st, db, dir) = state_on_disk("outremoved");
        st.db.create_session("outremoved", "rt-test", "codex", ".", "Out removed").unwrap();
        st.db.create_turn("outremoved-t", "outremoved").unwrap();
        for (id, title, raw) in [
            ("normal", "Ran normal", json!({"command": "echo normal"})),
            ("has-output", "Ran output", json!({"command": "echo hi", "output": "some output"})),
            ("cleared", "Ran cleared", json!({"command": "echo big", "output": "big output"})),
        ] {
            st.db.upsert_tool_in_turn("outremoved", Some("outremoved-t"), id, "commandExecution", title, "completed", &raw, None).unwrap();
        }
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute(
                "UPDATE tool_calls SET data=json_set(data,'$.outputRemoved',json('true'),'$.outputBytes',123456) WHERE session_id='outremoved' AND id='cleared'",
                [],
            )
            .unwrap();
        }
        let reply = read(&st, "outremoved", &ReadArgs::parse(&json!({"view": "turn", "turnId": "outremoved-t"}), View::Answers, false).unwrap()).unwrap();
        let steps = reply["steps"].as_array().unwrap();
        let step = |title: &str| steps.iter().find(|step| step["title"] == title).unwrap_or_else(|| panic!("{title} missing from {steps:?}"));
        assert!(step("Ran normal").get("output").is_none(), "a step that never had output says nothing: {reply}");
        assert!(step("Ran output").get("output").is_none(), "a step with stored output does not say removed: {reply}");
        assert_eq!(step("Ran cleared")["output"], "output removed", "only the cleared row says so: {reply}");
        cleanup(st, dir);
    }

    /// Review item 7: grouping imported history reads only ids and roles; text
    /// is loaded for the named groups/messages only.
    #[test]
    fn history_group_index_carries_no_text_and_text_loads_only_for_named_groups() {
        let (st, _) = state();
        st.db.create_session("hist-index", "rt-test", "codex", ".", "Indexed").unwrap();
        let first = st.db.append_message("hist-index", "", "user", "Old owner question").unwrap();
        let huge = format!("{}HUGE-TAIL", "H".repeat(100_000));
        let first_answer = st.db.append_message("hist-index", "", "assistant", &huge).unwrap();
        let second = st.db.append_message("hist-index", "", "user", "Newest owner question").unwrap();
        let second_answer = st.db.append_message("hist-index", "", "assistant", "Newest answer").unwrap();
        let index = st.db.session_reader_orphan_index("hist-index").unwrap();
        assert_eq!(index.len(), 4);
        for row in &index {
            assert!(row.get("content").is_none() && row.get("text").is_none(), "index rows carry no text: {row}");
            assert!(row["id"].is_string() && row["role"].is_string(), "{row}");
        }
        let chosen = st.db.session_reader_messages_by_ids("hist-index", &[second_answer["id"].as_str().unwrap().to_owned()]).unwrap();
        assert_eq!(chosen.len(), 1, "only the named id is loaded: {chosen:?}");
        assert_eq!(chosen[0]["id"], second_answer["id"]);
        assert_eq!(chosen[0]["content"], "Newest answer");
        let assistant_ids = vec![first_answer["id"].as_str().unwrap().to_owned(), second_answer["id"].as_str().unwrap().to_owned()];
        let answer = st.db.session_reader_last_nonempty_assistant("hist-index", &assistant_ids).unwrap().unwrap();
        assert_eq!(answer["id"], second_answer["id"], "the last non-empty assistant among the named ids");
        // The reader still shows the newest group first and pages to the oldest.
        let page = read(&st, "hist-index", &ReadArgs::parse(&json!({"maxTokens": 300}), View::Answers, false).unwrap()).unwrap();
        let turns = page["turns"].as_array().unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0]["turnId"], format!("history:{}", second["id"].as_str().unwrap()));
        assert!(turns[0]["messages"].as_array().unwrap().iter().any(|m| m["text"] == "Newest owner question"), "{page}");
        assert!(turns[0]["messages"].as_array().unwrap().iter().any(|m| m["text"] == "Newest answer"), "{page}");
        let cursor = page["nextCursor"].as_str().unwrap().to_owned();
        assert_eq!(cursor, format!("history:{}", second["id"].as_str().unwrap()));
        let older = read(&st, "hist-index", &ReadArgs::parse(&json!({"maxTokens": 300, "cursor": cursor}), View::Answers, false).unwrap()).unwrap();
        assert_eq!(older["turns"].as_array().unwrap()[0]["turnId"], format!("history:{}", first["id"].as_str().unwrap()));
    }

    /// Review item 5: a side row says whether the caller started it, so an
    /// employee knows which side conversations `message_blob` can continue.
    #[tokio::test]
    async fn list_conversations_says_who_started_a_side_conversation() {
        let (st, _) = state();
        let starter = st.db.agent_create(&json!({"name": "Starter", "runtimeId": "rt-test"})).unwrap().0;
        let responder = st.db.agent_create(&json!({"name": "Responder", "runtimeId": "rt-test"})).unwrap().0;
        let starter_id = starter["id"].as_str().unwrap();
        let responder_id = responder["id"].as_str().unwrap();
        let starter_main = format!("side-main-starter-{}", uuid::Uuid::new_v4());
        let responder_main = format!("side-main-responder-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&starter_main, "rt-test", "codex", ".", "Starter main", Some(starter_id)).unwrap();
        st.db.create_session_for_agent(&responder_main, "rt-test", "codex", ".", "Responder main", Some(responder_id)).unwrap();
        let side = format!("side-row-{}", uuid::Uuid::new_v4());
        st.db.create_session_for_agent(&side, "rt-test", "codex", ".", "Side topic", Some(responder_id)).unwrap();
        st.db.set_session_link(&side, &json!({"kind": "side", "peerAgentId": starter_id, "originSessionId": starter_main, "topic": "Side topic"})).unwrap();
        let rows = |reply: String| -> Vec<Value> { serde_json::from_str::<Value>(&reply).unwrap()["conversations"].as_array().cloned().unwrap() };
        let starter_row = rows(crate::team::list_conversations_tool(&st, &starter_main, &json!({"blob": "Responder"}), false).await.unwrap()).into_iter().find(|row| row["id"] == side.as_str()).expect("the starter sees the side row");
        assert_eq!(starter_row["side"], "you started it", "{starter_row}");
        let responder_row = rows(crate::team::list_conversations_tool(&st, &responder_main, &json!({"blob": "Responder"}), false).await.unwrap()).into_iter().find(|row| row["id"] == side.as_str()).expect("the responder sees the side row");
        assert_eq!(responder_row["side"], "they started it", "{responder_row}");
        let own_row = rows(crate::team::list_conversations_tool(&st, &responder_main, &json!({}), false).await.unwrap()).into_iter().find(|row| row["id"] == responder_main.as_str()).expect("the responder sees its own conversation");
        assert!(own_row.get("side").is_none(), "a non-side row has no side field: {own_row}");
    }

    /// Measurement only (run with `--ignored --nocapture`, review item 8):
    /// before (whole `session_detail` + item page) and after (`view: "full"`)
    /// on 5,000 steps of 20 KB output each. Asserts the new path is no slower
    /// than before (medians of three runs) and that both stay bounded.
    #[test]
    #[ignore]
    fn measure_full_view_on_five_thousand_steps() {
        let (st, db, dir) = state_on_disk("perf-full");
        st.db.create_session("perf-full", "rt-test", "codex", ".", "Full page").unwrap();
        st.db.create_turn("perf-full-turn", "perf-full").unwrap();
        st.db.update_turn_outcome("perf-full-turn", "completed", None).unwrap();
        let output = "x".repeat(20_000);
        {
            let mut conn = rusqlite::Connection::open(&db).unwrap();
            let tx = conn.transaction().unwrap();
            {
                let mut insert = tx.prepare("INSERT INTO tool_calls(id,session_id,turn_id,state,data) VALUES(?1,?2,?3,'completed',?4)").unwrap();
                for index in 0..5_000usize {
                    let secs = index / 1_000;
                    let millis = index % 1_000;
                    let stamp = format!("2026-12-29T10:{:02}:{:02}.{:03}Z", secs / 60, secs % 60, millis);
                    let id = format!("perf-tool-{index:05}");
                    let data = json!({
                        "id": id,
                        "sessionId": "perf-full",
                        "kind": "commandExecution",
                        "title": "Ran cargo test",
                        "state": "completed",
                        "startedAt": stamp,
                        "detail": {"command": "cargo test", "output": output},
                        "completedAt": stamp,
                        "payloadBytes": 0,
                    });
                    insert.execute(rusqlite::params![id, "perf-full", "perf-full-turn", data.to_string()]).unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let median = |mut samples: Vec<f64>| {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            samples[samples.len() / 2]
        };
        let mut old_times = Vec::new();
        let mut old_bytes = 0usize;
        let mut old_tools = 0usize;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let detail = st.db.session_detail("perf-full").unwrap();
            old_tools = detail["tools"].as_array().map_or(0, Vec::len);
            let items = crate::external::conversation_items(&detail, false);
            let page = crate::external::conversation_page(items, None, None, 20, 48 * 1024).unwrap();
            old_bytes = bytes_of(&page);
            old_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let mut new_times = Vec::new();
        let mut new_bytes = 0usize;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let reply = read(&st, "perf-full", &ReadArgs::parse(&json!({"view": "full"}), View::Answers, false).unwrap()).unwrap();
            new_bytes = bytes_of(&reply);
            new_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let mut rpc_times = Vec::new();
        let mut rpc_bytes = 0usize;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let reply = read(&st, "perf-full", &ReadArgs::parse(&json!({"view": "full"}), View::Answers, true).unwrap()).unwrap();
            rpc_bytes = bytes_of(&reply);
            rpc_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let old_ms = median(old_times);
        let new_ms = median(new_times);
        let rpc_ms = median(rpc_times);
        println!(
            "MEASURE full 5000 steps x 20KB output ({old_tools} tools): before bytes={old_bytes} ms={old_ms:.2}; after view=full bytes={new_bytes} ms={new_ms:.2}; after session.read (keep detail) bytes={rpc_bytes} ms={rpc_ms:.2}"
        );
        assert!(new_bytes <= 48 * 1024 && rpc_bytes <= 48 * 1024, "the full page stays bounded: {new_bytes}, {rpc_bytes}");
        assert!(new_ms <= old_ms * 1.10 + 5.0, "view=full must not be slower than before: after {new_ms:.2} ms vs before {old_ms:.2} ms");
        cleanup(st, dir);
    }
}


