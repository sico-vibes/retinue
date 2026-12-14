//! Durable prompt queue and "send later".
//!
//! A session can hold a bounded list of stored prompts. While a turn is live
//! the UI may enqueue instead of steering; the daemon drains the queue once per
//! finished turn, when the user resumes, when an item is due, or when the user
//! asks to send one now. Failures and cancelled/errored turns pause the queue so
//! nothing fires unexpectedly. Scheduled items carry a `due_at` and are exempt
//! from pause.

use crate::{derr, session_prompt, AppState, DispatchError};
use retinue_storage::StorageError;
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex as StdMutex},
};
use tokio::sync::Mutex;

/// Most prompts a single session may hold at once.
const QUEUE_MAX: i64 = 20;
/// Scheduled items must be at least this far out.
const DUE_MIN_SECS: i64 = 5;
/// Scheduled items must be at most this far out.
const DUE_MAX_SECS: i64 = 366 * 24 * 60 * 60;
/// A send this many seconds late appends a transcript notice.
const LATE_NOTICE_SECS: i64 = 60;

/// How recent the oldest waiting message must be for a queue to be sent on its
/// own after a restart. Older ones wait, paused and visible, for the owner.
pub(crate) const RESUME_AFTER_RESTART_SECS: i64 = 60 * 60;

/// The startup decision for every conversation holding queued messages (22
/// November 2026). Before, every one was paused after any restart, an app update
/// included, so a healthy queue behind a finished turn never sent and nothing
/// said so. Now a queue is sent on its own only when its conversation's last turn
/// finished normally, the conversation is idle, and the oldest message is recent;
/// every other queue stays paused, and the lists show it.
pub(crate) fn startup_split(rows: Vec<retinue_storage::QueueStartupRow>, now: chrono::DateTime<chrono::Utc>) -> (Vec<String>, Vec<String>) {
    let mut send = Vec::new();
    let mut hold = Vec::new();
    for row in rows {
        let finished_well = row.last_turn_state.as_deref().is_none_or(|state| state == "completed");
        let idle = row.session_state.as_deref().is_some_and(|state| matches!(state, "idle" | "completed"));
        let recent = chrono::DateTime::parse_from_rfc3339(&row.oldest_at)
            .map(|at| (now - at.with_timezone(&chrono::Utc)).num_seconds() < RESUME_AFTER_RESTART_SECS)
            .unwrap_or(false);
        if finished_well && idle && recent { send.push(row.session_id) } else { hold.push(row.session_id) }
    }
    (send, hold)
}

/// `session.queue.overview`: how many messages wait in each conversation, and
/// whether that queue is paused, so a waiting queue shows outside its
/// conversation too.
pub async fn overview(st: &AppState) -> Result<Value, DispatchError> {
    let rows = st.db.queue_overview().map_err(queue_error)?;
    Ok(json!({"sessions": rows.into_iter().map(|(session_id, count)| json!({"sessionId": session_id, "count": count, "paused": st.queue.is_paused(&session_id)})).collect::<Vec<_>>()}))
}

/// In-memory per-session queue control: pause flags and one drain lock each.
pub struct Queue {
    paused: StdMutex<HashSet<String>>,
    locks: StdMutex<HashMap<String, Arc<Mutex<()>>>>,
    /// The queues the startup review chose to send once the service is ready.
    resume_after_start: StdMutex<Vec<String>>,
}

impl Default for Queue {
    fn default() -> Self {
        Self { paused: StdMutex::new(HashSet::new()), locks: StdMutex::new(HashMap::new()), resume_after_start: StdMutex::new(Vec::new()) }
    }
}

impl Queue {
    fn lock_for(&self, session_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|poison| poison.into_inner());
        locks.entry(session_id.to_owned()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }
    pub fn is_paused(&self, session_id: &str) -> bool {
        self.paused.lock().map(|set| set.contains(session_id)).unwrap_or(false)
    }
    fn mark_paused(&self, session_id: &str) {
        if let Ok(mut set) = self.paused.lock() { set.insert(session_id.to_owned()); }
    }
    fn clear_paused(&self, session_id: &str) {
        if let Ok(mut set) = self.paused.lock() { set.remove(session_id); }
    }
    /// Every session with a queued plain prompt starts paused after a restart.
    pub fn mark_startup_paused(&self, sessions: Vec<String>) {
        if let Ok(mut set) = self.paused.lock() { for session in sessions { set.insert(session); } }
    }
    pub fn set_resume_after_start(&self, sessions: Vec<String>) {
        if let Ok(mut list) = self.resume_after_start.lock() { *list = sessions; }
    }
    pub fn take_resume_after_start(&self) -> Vec<String> {
        self.resume_after_start.lock().map(|mut list| std::mem::take(&mut *list)).unwrap_or_default()
    }
    pub fn forget(&self, session_id: &str) {
        if let Ok(mut set) = self.paused.lock() { set.remove(session_id); }
        if let Ok(mut locks) = self.locks.lock() { locks.remove(session_id); }
    }
}

fn queue_error(error: StorageError) -> DispatchError {
    match error {
        StorageError::AgentNotFound => derr("not_found", "Queue item not found.", StatusCode::NOT_FOUND),
        StorageError::AgentConflict => derr("conflict", "That item can no longer be changed.", StatusCode::CONFLICT),
        StorageError::InvalidAgent => derr("invalid_argument", "The queue request is invalid.", StatusCode::BAD_REQUEST),
        other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
    }
}

/// Resolve a writable session for a queue mutation or read. A queue call only
/// decides with the provider, the archive flag and the link, so the conversation
/// itself is never loaded for one.
fn queue_session(st: &AppState, session_id: &str) -> Result<Value, DispatchError> {
    let row = st.db.session_brief(session_id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    if row["archived"] == true { return Err(derr("not_found", "Conversation is archived.", StatusCode::NOT_FOUND)); }
    Ok(row)
}

fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Validate a scheduled time and normalize it to fixed-width UTC so string
/// ordering in SQLite matches chronological ordering.
fn validate_due_at(raw: &str) -> Result<String, DispatchError> {
    let invalid = || derr("invalid_argument", "Pick a time between a few seconds and one year from now.", StatusCode::BAD_REQUEST);
    let parsed = chrono::DateTime::parse_from_rfc3339(raw).map_err(|_| invalid())?;
    let due = parsed.with_timezone(&Utc);
    let delta = due.signed_duration_since(Utc::now()).num_seconds();
    if !(DUE_MIN_SECS..=DUE_MAX_SECS).contains(&delta) { return Err(invalid()); }
    Ok(due.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// Keep only the allowlisted prompt keys the daemon stores for later delivery.
/// `client_message_id` is an id the UI generated, never message content, and it
/// is kept so a replayed add finds the first item instead of duplicating it.
fn allowlisted_params(p: &Value, text: &str, attachments: &[retinue_agent_core::PromptAttachment], client_message_id: Option<&str>, annotations: &Value) -> Value {
    let attachments = attachments.iter().map(|attachment| json!({"path":attachment.path.to_string_lossy(),"name":attachment.name})).collect::<Vec<_>>();
    let mut params = json!({"text":text,"attachments":attachments});
    if let Some(client_id) = client_message_id { params["clientMessageId"] = json!(client_id); }
    if let Some(refs) = p["conversationRefs"].as_array() {
        let refs = refs.iter().filter_map(Value::as_str).take(5).collect::<Vec<_>>();
        if !refs.is_empty() { params["conversationRefs"] = json!(refs); }
    }
    if p["replyTo"].is_object() { params["replyTo"] = p["replyTo"].clone(); }
    if p["command"].is_object() { params["command"] = p["command"].clone(); }
    if annotations.as_array().is_some_and(|notes| !notes.is_empty()) { params["annotations"] = annotations.clone(); }
    params
}

/// The stable id a stored item is sent under, as [`retinue_storage`] assigned it
/// (the UI's `clientMessageId` or `q-` plus the item id). It is checked here only
/// so a hand-written row can never inject a malformed key into the prompt path.
fn send_id(item: &Value) -> Option<&str> {
    item["sendId"].as_str().filter(|id| (8..=80).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
}

/// Rebuild the `session.prompt` request for a stored item.
///
/// The item's `sendId` travels as `clientMessageId`, so a queue send gets exactly
/// the prompt path's replay rule: a message row already stored under that id
/// answers with its first outcome instead of starting a second turn, and a row
/// whose delivery was never confirmed stops the send with `delivery_unknown`.
/// `confirm_resend` is the owner's own confirmation, forwarded only for an
/// explicit resend of a failed item; the drain never sets it, which is what makes
/// an ambiguous send impossible to replay automatically.
fn prompt_params(session_id: &str, item: &Value, confirm_resend: bool) -> Value {
    let mut params = json!({"sessionId":session_id,"text":item["text"].clone()});
    if item["attachments"].as_array().is_some_and(|items| !items.is_empty()) { params["attachments"] = item["attachments"].clone(); }
    if item["conversationRefs"].as_array().is_some_and(|items| !items.is_empty()) { params["conversationRefs"] = item["conversationRefs"].clone(); }
    if item["replyTo"].is_object() { params["replyTo"] = item["replyTo"].clone(); }
    if item["command"].is_object() { params["command"] = item["command"].clone(); }
    if item["annotations"].as_array().is_some_and(|notes| !notes.is_empty()) { params["annotations"] = item["annotations"].clone(); }
    // Internal auto-retry items carry the daemon-generated meta the prompt path
    // validates against its allowlist. Plain/scheduled items have none.
    if item["meta"].is_object() { params["meta"] = item["meta"].clone(); }
    if let Some(id) = send_id(item) { params["clientMessageId"] = json!(id); }
    if confirm_resend { params["confirmResend"] = json!(true); }
    params
}

pub(crate) async fn emit_changed(st: &AppState, session_id: &str) {
    let items = st.db.queue_list(session_id).unwrap_or_default();
    let paused = st.queue.is_paused(session_id);
    st.emit("queue.changed", json!({"sessionId":session_id,"items":items,"paused":paused})).await;
}

/// Validate the prompt body and attachments exactly like `session.prompt`.
fn validate_body(session: &Value, p: &Value) -> Result<Vec<retinue_agent_core::PromptAttachment>, DispatchError> {
    let text = p["text"].as_str().unwrap_or("");
    let attachments = crate::prompt_attachments(&p["attachments"])?;
    let has_notes = p["annotations"].as_array().is_some_and(|notes| !notes.is_empty());
    if (text.is_empty() && attachments.is_empty() && !has_notes) || text.len() > 1_000_000 {
        return Err(derr("invalid_argument", "text must contain 1 to 1000000 UTF-8 bytes", StatusCode::BAD_REQUEST));
    }
    if !attachments.is_empty() && !matches!(session["provider"].as_str().unwrap_or(""), "claude" | "codex") {
        return Err(derr("unsupported", "This coding agent does not accept image attachments.", StatusCode::BAD_REQUEST));
    }
    Ok(attachments)
}

pub async fn add(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    add_marked(st, p, None).await
}

/// `session.queue.add`, optionally carrying `{kind:"mcp", client}` so the message
/// is marked as sent by the Retinue MCP when the queue delivers it (wave 14).
pub(crate) async fn add_marked(st: &AppState, p: Value, mcp_client: Option<&str>) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let session = queue_session(st, session_id)?;
    if crate::is_read_only_side(&session["link"]) {
        return Err(derr("read_only", "Side conversations are read-only. Send a new message in the main conversation.", StatusCode::FORBIDDEN));
    }
    // An imported conversation is history unless its own agent still owns it, and
    // that is refused here too so a queued send cannot sit there failing.
    crate::import::refuse_read_only(st, &session).await?;
    crate::machines::refuse_if_moved(st, &session)?;
    let attachments = validate_body(&session, &p)?;
    // A command is validated before it is queued, so a bad one fails here
    // rather than when the queue later tries to send it.
    crate::commands::directive(st, session_id, &p["command"])?;
    let annotations = json!(crate::prepare_annotations(st, session_id, &p["annotations"])?);
    let mut due_at = match p.get("dueAt") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(raw.as_str()),
        _ => return Err(derr("invalid_argument", "dueAt must be an RFC3339 timestamp", StatusCode::BAD_REQUEST)),
    };
    let when_limit_resets = match p.get("whenLimitResets") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        _ => return Err(derr("invalid_argument", "whenLimitResets must be true or false", StatusCode::BAD_REQUEST)),
    };
    let reset_at: Option<String>;
    if when_limit_resets {
        if due_at.is_some() { return Err(derr("invalid_argument", "Choose either a time or when the usage limit resets.", StatusCode::BAD_REQUEST)); }
        reset_at = limit_reset(st, session_id);
        if reset_at.is_none() { return Err(derr("conflict", "This conversation isn't waiting for a usage limit.", StatusCode::CONFLICT)); }
        due_at = reset_at.as_deref();
    }
    // A time the owner picked is bounded; the reset the daemon read is not.
    let due_at = match due_at { Some(raw) if !when_limit_resets => Some(validate_due_at(raw)?), Some(raw) => Some(raw.to_owned()), None => None };
    let text = p["text"].as_str().unwrap_or("");
    let client_message_id = crate::client_message_id(&p["clientMessageId"])?;
    let kind = if due_at.is_some() { "send_later" } else { "user" };
    // The replay lookup and the insert share the per-session prompt gate, so
    // two identical adds cannot both pass the check and store a duplicate.
    let gate = crate::gate_for_session(st, session_id).await;
    let item = {
        let _guard = gate.lock().await;
        // A replayed add returns the item the first add created, before the full
        // queue can refuse it, and never adds a second copy. A different text
        // under the same key is a caller bug, not a new message.
        if let Some(client_id) = &client_message_id {
            if let Some(existing) = st.db.queue_item_by_client_id(session_id, client_id).map_err(queue_error)? {
                if existing["text"].as_str().unwrap_or("") != text {
                    return Err(derr("conflict", "This message id was already used for a different message.", StatusCode::CONFLICT));
                }
                return Ok(json!({"item":existing,"deduplicated":true}));
            }
        }
        if st.db.queue_count_queued(session_id).map_err(queue_error)? >= QUEUE_MAX {
            return Err(derr("conflict", "The queue is full.", StatusCode::CONFLICT));
        }
        let mut params = allowlisted_params(&p, text, &attachments, client_message_id.as_deref(), &annotations);
        if when_limit_resets { params["whenLimitResets"] = json!(true); }
        if let Some(client) = mcp_client { params["meta"] = json!({"kind":"mcp","client":client.chars().take(60).collect::<String>()}); }
        st.db.queue_add(session_id, &params, kind, due_at.as_deref()).map_err(queue_error)?
    };
    emit_changed(st, session_id).await;
    Ok(json!({"item":item}))
}

pub async fn list(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    queue_session(st, session_id)?;
    let items = st.db.queue_list(session_id).map_err(queue_error)?;
    Ok(json!({"items":items,"paused":st.queue.is_paused(session_id)}))
}

pub async fn update(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let id = p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))?;
    let session = queue_session(st, session_id)?;
    let existing = st.db.queue_get(session_id, id).map_err(queue_error)?;
    // Editing a send whose outcome is ambiguous is only allowed once the owner
    // has checked the conversation: the confirmation is what clears the marker.
    // The edit never sends the item; it stays failed until it is sent explicitly.
    let ambiguous = existing["ambiguous"] == true;
    if ambiguous && !confirmed_resend(&p) {
        return Err(derr("confirmation_required", retinue_storage::QUEUE_AMBIGUOUS_ERROR, StatusCode::CONFLICT));
    }
    let text = match p.get("text") {
        None => None,
        Some(Value::String(value)) => Some(value.as_str()),
        _ => return Err(derr("invalid_argument", "text must be a string", StatusCode::BAD_REQUEST)),
    };
    if let Some(text) = text {
        let attachments = existing["attachments"].as_array().map(Vec::len).unwrap_or(0);
        if (text.is_empty() && attachments == 0) || text.len() > 1_000_000 {
            return Err(derr("invalid_argument", "text must contain 1 to 1000000 UTF-8 bytes", StatusCode::BAD_REQUEST));
        }
    }
    // Re-validate any stored attachments against the current provider.
    if existing["attachments"].as_array().is_some_and(|items| !items.is_empty()) && !matches!(session["provider"].as_str().unwrap_or(""), "claude" | "codex") {
        return Err(derr("unsupported", "This coding agent does not accept image attachments.", StatusCode::BAD_REQUEST));
    }
    let due_at = match p.get("dueAt") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(raw)) => Some(Some(validate_due_at(raw)?)),
        _ => return Err(derr("invalid_argument", "dueAt must be an RFC3339 timestamp", StatusCode::BAD_REQUEST)),
    };
    let item = if ambiguous {
        st.db.queue_revise_failed(session_id, id, text, due_at.as_ref().map(|value| value.as_deref())).map_err(queue_error)?
    } else {
        st.db.queue_update(session_id, id, text, due_at.as_ref().map(|value| value.as_deref())).map_err(queue_error)?
    };
    emit_changed(st, session_id).await;
    Ok(json!({"item":item}))
}

pub async fn reorder(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    queue_session(st, session_id)?;
    let ids = p["ids"].as_array().filter(|items| items.iter().all(Value::is_string)).map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>()).ok_or_else(|| derr("invalid_argument", "ids must be an array of strings", StatusCode::BAD_REQUEST))?;
    st.db.queue_reorder(session_id, &ids).map_err(queue_error)?;
    emit_changed(st, session_id).await;
    Ok(json!({"items":st.db.queue_list(session_id).map_err(queue_error)?}))
}

pub async fn delete(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let id = p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))?;
    queue_session(st, session_id)?;
    st.db.queue_delete(session_id, id).map_err(queue_error)?;
    emit_changed(st, session_id).await;
    Ok(json!({"deleted":true}))
}

/// Whether the caller explicitly confirmed resending a send whose outcome is
/// ambiguous (it may already have reached the agent before a restart).
fn confirmed_resend(p: &Value) -> bool {
    p["confirmResend"].as_bool() == Some(true)
}

pub async fn send_now(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let id = p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))?;
    let session = queue_session(st, session_id)?;
    let existing = st.db.queue_get(session_id, id).map_err(queue_error)?;
    // A send that was being delivered when Retinue stopped may already have
    // reached the agent: it is never sent again without the owner confirming,
    // and never moved to the front of the queue to fire by itself.
    if existing["ambiguous"] == true && !confirmed_resend(&p) {
        return Err(derr("confirmation_required", retinue_storage::QUEUE_AMBIGUOUS_ERROR, StatusCode::CONFLICT));
    }
    if crate::team::session_busy(st, session_id).await {
        // Only an item that is still queued can wait its turn. A failed one has
        // no place in the drain order, so promising a send it cannot make would
        // be a lie: the owner is told to wait for the turn to end instead.
        if existing["status"] != "queued" {
            return Err(derr("conflict", "Wait for the current turn to finish, then send this again.", StatusCode::CONFLICT));
        }
        // Without `steer` this is the old behaviour: move the item to the front
        // of the queue and let the running turn finish first.
        if p["steer"].as_bool() != Some(true) {
            st.db.queue_move_to_front(session_id, id).map_err(queue_error)?;
            emit_changed(st, session_id).await;
            return Ok(json!({"queued":true}));
        }
        let provider = session["provider"].as_str().unwrap_or("");
        if !plain_text_item(&existing) {
            st.db.queue_move_to_front(session_id, id).map_err(queue_error)?;
            emit_changed(st, session_id).await;
            return Ok(json!({"steered":false,"queued":true,"reason":"Only a plain text message can go into the running turn."}));
        }
        if !steer_enabled(st, provider) {
            st.db.queue_move_to_front(session_id, id).map_err(queue_error)?;
            emit_changed(st, session_id).await;
            return Ok(json!({"steered":false,"queued":true,"reason":"This coding agent cannot take a message into a running turn."}));
        }
        let Some(send_id) = send_id(&existing).map(str::to_owned) else {
            st.db.queue_move_to_front(session_id, id).map_err(queue_error)?;
            emit_changed(st, session_id).await;
            return Ok(json!({"steered":false,"queued":true,"reason":"This message has no send id, so it cannot be steered."}));
        };
        // Claim first: the drain must not send this item as a new turn while the
        // text is also going into the live one.
        let claimed = match st.db.queue_claim(session_id, id, &now_utc()).map_err(queue_error)? {
            Some(item) => item,
            None => return Err(derr("conflict", "That item is no longer queued.", StatusCode::CONFLICT)),
        };
        let text = claimed["text"].as_str().unwrap_or("").to_owned();
        // A message an MCP client queued keeps its "via" label when it is steered.
        match crate::steer_live(st, session_id, &text, Some(&send_id), mcp_client_of(&claimed)).await {
            Ok(crate::SteerAttempt::Accepted { .. }) => {
                if st.db.queue_mark_sent(id).is_err() {
                    // The text is in the turn; keep the item off the queue and say
                    // so rather than risk sending it again.
                    st.queue.mark_paused(session_id);
                    emit_changed(st, session_id).await;
                    return Err(derr("internal", "The message was steered, but its queue entry could not be cleared. Check the conversation before retrying.", StatusCode::INTERNAL_SERVER_ERROR));
                }
                emit_changed(st, session_id).await;
                Ok(json!({"steered":true}))
            }
            Ok(crate::SteerAttempt::Stale) => {
                requeue_to_front(st, session_id, id).await?;
                Ok(json!({"steered":false,"queued":true,"reason":"The turn ended before the message could go into it."}))
            }
            Ok(crate::SteerAttempt::Failed(error)) => {
                // A timeout or a vanished process may already have delivered the
                // text: follow the existing ambiguous-send rule and never requeue
                // it silently.
                if matches!(error, retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_) | retinue_agent_core::AdapterError::Process(_)) {
                    let _ = st.db.queue_mark_failed_ambiguous(id, retinue_storage::QUEUE_AMBIGUOUS_ERROR);
                    st.queue.mark_paused(session_id);
                    emit_changed(st, session_id).await;
                    Err(crate::delivery_unknown())
                } else {
                    let reason = crate::steer_dispatch_error(error).1.message;
                    requeue_to_front(st, session_id, id).await?;
                    Ok(json!({"steered":false,"queued":true,"reason":reason}))
                }
            }
            Err(error) => {
                // A precondition lost a race (nothing running any more, or the
                // steer gate closed): keep the item instead of failing it.
                requeue_to_front(st, session_id, id).await?;
                let reason = if error.1.code == "conflict" { "The turn ended before the message could go into it.".to_owned() } else { error.1.message };
                Ok(json!({"steered":false,"queued":true,"reason":reason}))
            }
        }
    } else {
        send_specific(st, session_id, id, confirmed_resend(&p)).await?;
        Ok(json!({"queued":false,"sent":true}))
    }
}

/// Whether a stored item can go into a live turn as ordinary text: no
/// attachments, command, references, reply, annotations or internal meta, and
/// not a scheduled or limit-waiting item.
/// The sending client's name when the item's only meta is the MCP sender label
/// (`{kind: "mcp", client}`, written by `queue.add` above). That label is not
/// content, so it does not stop a steer (22 November 2026: a message queued
/// through the Retinue MCP could not be sent into the running turn).
fn mcp_client_of(item: &Value) -> Option<&str> {
    let meta = item.get("meta")?.as_object()?;
    if meta.get("kind").and_then(Value::as_str) != Some("mcp") || meta.keys().any(|key| key != "kind" && key != "client") { return None; }
    meta.get("client").and_then(Value::as_str).filter(|client| !client.trim().is_empty())
}

fn plain_text_item(item: &Value) -> bool {
    item["kind"] == "user"
        && item["attachments"].as_array().is_none_or(|items| items.is_empty())
        && item["conversationRefs"].as_array().is_none_or(|items| items.is_empty())
        && item.get("replyTo").is_none_or(Value::is_null)
        && item.get("command").is_none_or(Value::is_null)
        && item.get("annotations").and_then(Value::as_array).is_none_or(|notes| notes.is_empty())
        && (item.get("meta").is_none_or(|meta| !meta.is_object()) || mcp_client_of(item).is_some())
        && item["whenLimitResets"] != true
}

/// Whether this runtime can take a message into a running turn right now: the
/// adapter supports steering and the owner has not closed its gate.
fn steer_enabled(st: &AppState, provider: &str) -> bool {
    crate::provider_can_steer(provider)
        && st.db.settings().map(|settings| settings[format!("exec_gate.{provider}.steer")].as_bool().unwrap_or(crate::gate_default(provider, "steer"))).unwrap_or(false)
}

/// Return a claimed item to the queue at the front, after a steer it could not
/// deliver.
async fn requeue_to_front(st: &AppState, session_id: &str, id: &str) -> Result<(), DispatchError> {
    st.db.queue_requeue(id).map_err(queue_error)?;
    st.db.queue_move_to_front(session_id, id).map_err(queue_error)?;
    emit_changed(st, session_id).await;
    Ok(())
}

pub async fn resume(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    queue_session(st, session_id)?;
    st.queue.clear_paused(session_id);
    emit_changed(st, session_id).await;
    if !crate::team::session_busy(st, session_id).await {
        drain_next(st, session_id, true).await;
    }
    Ok(json!({"paused":false}))
}

/// Send one specific queued item immediately (idle session only). `confirm`
/// carries the owner's explicit `confirmResend`, and only a claimed item is sent,
/// so a second claim of the same item cannot happen twice.
async fn send_specific(st: &AppState, session_id: &str, id: &str, confirm: bool) -> Result<(), DispatchError> {
    let lock = st.queue.lock_for(session_id);
    let _guard = lock.lock().await;
    let item = st.db.queue_claim(session_id, id, &now_utc()).map_err(queue_error)?;
    match item {
        Some(item) => send_claimed(st, session_id, &item, confirm).await,
        None => Err(derr("conflict", "That item is no longer queued.", StatusCode::CONFLICT)),
    }
}

/// The end of the session's usage-limit window when it is still ahead, as stored UTC.
fn limit_reset(st: &AppState, session_id: &str) -> Option<String> {
    let (_, until) = st.db.session_limit_info(session_id).ok()?;
    let at = chrono::DateTime::parse_from_rfc3339(&until?).ok()?.with_timezone(&Utc);
    (at > Utc::now()).then(|| at.to_rfc3339_opts(SecondsFormat::Millis, true))
}

/// Whether the items waiting for a usage limit to reset may be sent now.
///
/// Not while the window is still ahead: a window that was extended moves every waiting
/// item to the new reset instead (and tells the window). Not in the second the reset
/// arrives either, while the watchdog's own "continue" has yet to be queued: that
/// continuation goes first, and the waiting item follows it once the turn ends. With
/// "resume after usage limits" off there is no continuation, so the item just goes.
async fn limit_waiters_may_send(st: &AppState, session_id: &str) -> bool {
    if !st.db.queue_has_limit_waiters(session_id).unwrap_or(false) { return true; }
    if let Some(reset) = limit_reset(st, session_id) {
        if st.db.queue_move_limit_waiters(session_id, &reset).unwrap_or(false) { emit_changed(st, session_id).await; }
        return false;
    }
    // A snoozed conversation sends nothing at the reset either, and it is absent
    // from the due list, so it must hold its waiting item here.
    let (auto_resume, snoozed) = st.db.session_limit_flags(session_id).unwrap_or((true, false));
    if snoozed { return false; }
    // The conversation's own choice decides, not the global experiment (which
    // only seeds it when it becomes limited). While the sweep has yet to queue
    // its continuation the item holds; once that continuation is queued the
    // session leaves the due list and the item may go after its turn.
    !(auto_resume && st.db.watchdog_due_sessions(&now_utc()).unwrap_or_default().iter().any(|id| id == session_id))
}

/// Claim and send the next eligible item. `allow_plain` is the caller's wish to
/// send plain prompts; a paused session forces scheduled-only selection.
pub(crate) async fn drain_next(st: &AppState, session_id: &str, allow_plain: bool) {
    let lock = st.queue.lock_for(session_id);
    let _guard = lock.lock().await;
    let allow_plain = allow_plain && !st.queue.is_paused(session_id);
    let include_waiters = limit_waiters_may_send(st, session_id).await;
    let item = match st.db.queue_claim_next(session_id, &now_utc(), allow_plain, include_waiters) {
        Ok(Some(item)) => item,
        Ok(None) => return,
        Err(_) => return,
    };
    let _ = send_claimed(st, session_id, &item, false).await;
}

/// Send one claimed item. `confirm` is false for every automatic send (the drain,
/// a due tick): an ambiguous outcome must then stop and ask, never replay.
async fn send_claimed(st: &AppState, session_id: &str, item: &Value, confirm: bool) -> Result<(), DispatchError> {
    let id = item["id"].as_str().unwrap_or("").to_owned();
    let request = prompt_params(session_id, item, confirm);
    // Boxed: each branch is the whole prompt path, and four of them inline make
    // every caller's frame large enough to overflow a debug build's worker stack.
    let result = if item["kind"] == "retry" {
        Box::pin(crate::session_prompt_queued(st, request)).await
    } else if item["meta"]["kind"] == "question_answer" {
        Box::pin(crate::session_prompt_for_question_answer(st, request)).await
    } else if item["meta"]["kind"] == "mcp" {
        Box::pin(crate::session_prompt_for_mcp(st, request)).await
    } else {
        Box::pin(session_prompt(st, request)).await
    };
    match result {
        Ok(_) => {
            // Accepted: either a new turn was reserved, or the prompt path
            // answered with the turn an earlier send under this same id started
            // (`deduplicated`). Both mean the message is in the conversation, so
            // the item has been sent and is removed.
            if st.db.queue_mark_sent(&id).is_err() {
                st.queue.mark_paused(session_id);
                emit_changed(st, session_id).await;
                return Err(derr("internal", "The message was accepted, but its queue entry could not be cleared. Check the conversation before retrying.", StatusCode::INTERNAL_SERVER_ERROR));
            }
            if item["kind"] == "send_later" {
                if let Some(late) = item["lateBySecs"].as_i64().filter(|late| *late > LATE_NOTICE_SECS) {
                    let minutes = ((late + 30) / 60).max(1);
                    crate::team::note(st, session_id, &format!("Scheduled message sent {minutes} min late."), json!({"kind":"queue_late","lateBySecs":minutes * 60})).await;
                }
            }
            emit_changed(st, session_id).await;
            Ok(())
        }
        Err(error) => {
            // A send the daemon could not confirm is never replayed and never
            // auto-sent: it becomes a failed item carrying the same marker the
            // boot rewrite writes, so the drain skips it and only an explicit
            // `send_now`/`update` with `confirmResend` can send it again.
            if error.1.code == crate::DELIVERY_UNKNOWN_CODE {
                let _ = st.db.queue_mark_failed_ambiguous(&id, retinue_storage::QUEUE_AMBIGUOUS_ERROR);
                st.queue.mark_paused(session_id);
            } else if error.1.code == "conflict" {
                // A turn that started between the idle check and this send is a
                // transient conflict: keep the item queued and let it fire after
                // that turn instead of failing it or pausing the queue.
                let _ = st.db.queue_requeue(&id);
            } else {
                let _ = st.db.queue_mark_failed(&id, &error.1.message);
                st.queue.mark_paused(session_id);
            }
            emit_changed(st, session_id).await;
            Err(error)
        }
    }
}

/// Queue a message a provider reported stale at the head of the plain queue,
/// so it is retried before anything already waiting. The caller has already
/// validated the session and text.
pub async fn enqueue_steer(st: &AppState, session_id: &str, text: &str) -> Result<Value, DispatchError> {
    queue_session(st, session_id)?;
    if st.db.queue_count_queued(session_id).map_err(queue_error)? >= QUEUE_MAX {
        return Err(derr("conflict", "The queue is full.", StatusCode::CONFLICT));
    }
    let item = st.db.queue_add_front(session_id, &json!({"text":text,"attachments":[]})).map_err(queue_error)?;
    emit_changed(st, session_id).await;
    Ok(item)
}

/// Runs after every finished turn. A completed turn drains the next item; an
/// error or cancellation pauses the queue so nothing fires unexpectedly.
pub async fn after_turn(st: &AppState, session_id: &str, outcome: &str) {
    match outcome {
        "turn.completed" => {
            if !crate::team::session_busy(st, session_id).await {
                drain_next(st, session_id, true).await;
            }
        }
        "turn.error" | "turn.cancelled" if st.db.queue_has_queued(session_id).unwrap_or(false) => {
            st.queue.mark_paused(session_id);
            emit_changed(st, session_id).await;
        }
        _ => {}
    }
}

/// A slot may have opened: start the oldest waiting message of each idle, unpaused
/// conversation while the global limit has room. A message sent at the limit
/// waits in its own conversation's queue, and that conversation may have no turn
/// of its own whose end would drain it (edge-case runs of 13 December 2026: six
/// sends stayed queued for 16 to 30 minutes with slots free). Runs when any turn
/// ends and once a second, so a slot freed by Stop or a timeout is used too.
pub async fn drain_slot_waiters(st: &AppState) {
    let limit = crate::global_concurrency_limit(st).max(0) as usize;
    if st.active_turns.lock().await.len() >= limit { return; }
    let sessions = match st.db.queue_slot_waiters() { Ok(sessions) => sessions, Err(_) => return };
    for session_id in sessions {
        if st.active_turns.lock().await.len() >= limit { break; }
        if st.queue.is_paused(&session_id) || crate::team::session_busy(st, &session_id).await { continue; }
        drain_next(st, &session_id, true).await;
    }
}
/// Send one due scheduled item per idle session. Plain prompts are not touched.
pub async fn due_tick(st: &AppState) {
    let sessions = match st.db.queue_due_sessions(&now_utc()) { Ok(sessions) => sessions, Err(_) => return };
    for session_id in sessions {
        if crate::team::session_busy(st, &session_id).await { continue; }
        drain_next(st, &session_id, false).await;
    }
    drain_slot_waiters(st).await;
    // 14 December 2026: a freed slot or a stopped turn also lets a group's
    // waiting wave turn start, in its roster order.
    crate::groups::drain(st).await;
}

pub async fn due_loop(st: AppState) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => due_tick(&st).await,
            _ = st.stopping.notified() => break,
        }
    }
}

/// `queue.staleDiscard.enabled` (on by default) and `afterHours` (24, 1 to
/// 720). Read on every sweep, so a change needs no restart.
fn stale_discard_settings(st: &AppState) -> (bool, i64) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    let enabled = settings["queue.staleDiscard.enabled"].as_bool().unwrap_or(true);
    let hours = settings["queue.staleDiscard.afterHours"].as_u64().map(|hours| hours as i64).unwrap_or(24).clamp(1, 720);
    (enabled, hours)
}

/// 14 December 2026: one conversation's queue can hold a message for days when
/// its turn failed or its queue was paused. One sweep removes each plain
/// `user` message and internal `retry` row still *waiting* past `afterHours`;
/// a `send_later` row (a time the owner picked, or a wait for a usage-limit
/// reset) is never discarded, however old, and neither is a message whose send
/// already started (`sending`) or a failed one the owner has not cleared. It
/// writes one content-free notice per conversation and emits the usual
/// `queue.changed`.
pub(crate) async fn stale_tick(st: &AppState, now: DateTime<Utc>) {
    let (enabled, hours) = stale_discard_settings(st);
    if !enabled { return; }
    let cutoff = (now - chrono::Duration::hours(hours)).to_rfc3339_opts(SecondsFormat::Millis, true);
    let removed = match st.db.queue_discard_stale(&cutoff) { Ok(rows) => rows, Err(_) => return };
    for (session_id, count) in removed {
        let noun = if count == 1 { "message" } else { "messages" };
        crate::team::note(st, &session_id, &format!("Discarded {count} queued {noun} after {hours} hours"), json!({"kind":"queue_stale_discarded","count":count,"afterHours":hours})).await;
        emit_changed(st, &session_id).await;
    }
}

/// Every ten minutes, with the first pass at start (the daemon spawns it after
/// the ready line too, so a restart is covered without waiting).
pub async fn stale_loop(st: AppState) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(600));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => stale_tick(&st, Utc::now()).await,
            _ = st.stopping.notified() => break,
        }
    }
}

pub async fn queue_rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "session.queue.add" => add(st, p.clone()).await,
        "session.queue.list" => list(st, p.clone()).await,
        "session.queue.update" => update(st, p.clone()).await,
        "session.queue.reorder" => reorder(st, p.clone()).await,
        "session.queue.delete" => delete(st, p.clone()).await,
        "session.queue.send_now" => send_now(st, p.clone()).await,
        "session.queue.resume" => resume(st, p.clone()).await,
        "session.queue.overview" => overview(st).await,
        _ => Err(derr("not_found", "unknown queue method", StatusCode::NOT_FOUND)),
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;
    use retinue_storage::QueueStartupRow;

    fn row(id: &str, minutes_ago: i64, last_turn: Option<&str>, state: &str, now: chrono::DateTime<chrono::Utc>) -> QueueStartupRow {
        QueueStartupRow { session_id: id.into(), oldest_at: (now - chrono::Duration::minutes(minutes_ago)).to_rfc3339(), last_turn_state: last_turn.map(str::to_owned), session_state: Some(state.into()) }
    }

    // 22 November 2026: every queue used to pause after any restart, an app
    // update included, and a paused queue in an old conversation said nothing.
    #[test]
    fn a_restart_sends_only_recent_queues_behind_a_finished_turn() {
        let now = chrono::Utc::now();
        let (send, hold) = startup_split(vec![
            row("recent-done", 5, Some("completed"), "idle", now),
            row("recent-new", 5, None, "idle", now),
            row("after-error", 5, Some("error"), "idle", now),
            row("after-cancel", 5, Some("cancelled"), "completed", now),
            row("cut-off", 5, Some("working"), "working", now),
            row("days-old", 60 * 24 * 5, Some("completed"), "completed", now),
            QueueStartupRow { session_id: "bad-time".into(), oldest_at: "not a time".into(), last_turn_state: None, session_state: Some("idle".into()) },
        ], now);
        assert_eq!(send, ["recent-done", "recent-new"]);
        assert_eq!(hold, ["after-error", "after-cancel", "cut-off", "days-old", "bad-time"]);
    }
}

#[cfg(test)]
mod steer_meta_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_mcp_sender_label_is_still_plain_text_but_other_meta_is_not() {
        let mcp = json!({"kind":"user","text":"hi","meta":{"kind":"mcp","client":"claude-code"}});
        assert!(plain_text_item(&mcp));
        assert_eq!(mcp_client_of(&mcp), Some("claude-code"));
        assert!(plain_text_item(&json!({"kind":"user","text":"hi"})));
        let extra = json!({"kind":"user","text":"hi","meta":{"kind":"mcp","client":"cc","retryOf":"x"}});
        assert!(!plain_text_item(&extra));
        assert!(!plain_text_item(&json!({"kind":"user","text":"hi","meta":{"kind":"question_answer"}})));
        assert!(!plain_text_item(&json!({"kind":"user","text":"hi","meta":{"kind":"mcp","client":" "}})));
    }
}

#[cfg(test)]
mod stale_tests {
    use super::*;
    use crate::dispatch;

    /// 14 December 2026: a message left in a paused, held or waiting queue past
    /// the owner's limit is discarded, with one content-free notice and the
    /// usual queue change. A send that already started is never touched.
    #[tokio::test]
    async fn a_stale_queue_is_discarded_with_one_notice_and_a_change() {
        let (st, mut events) = crate::phase2a_tests::state();
        st.db.create_session("stale-session", "rt-test", "codex", ".", "Queue").unwrap();
        st.db.update_session_state("stale-session", "idle").unwrap();
        dispatch(&st, "session.queue.add", json!({"sessionId":"stale-session","text":"old one"})).await.unwrap();
        dispatch(&st, "session.queue.add", json!({"sessionId":"stale-session","text":"old two"})).await.unwrap();
        // The two adds emitted their own queue.changed events; the one after the
        // sweep is the one this test is about.
        while events.try_recv().is_ok() {}
        assert_eq!(stale_discard_settings(&st), (true, 24), "on by default, after 24 hours");
        stale_tick(&st, Utc::now() + chrono::Duration::hours(25)).await;
        assert!(st.db.queue_list("stale-session").unwrap().is_empty(), "both waiting messages went");
        let detail = st.db.session_detail("stale-session").unwrap();
        let notices = detail["messages"].as_array().unwrap().iter().filter(|message| message["role"] == "notice").collect::<Vec<_>>();
        assert_eq!(notices.len(), 1, "one notice for the whole conversation");
        assert_eq!(notices[0]["content"], "Discarded 2 queued messages after 24 hours");
        assert_eq!(notices[0]["meta"]["kind"], "queue_stale_discarded");
        assert_eq!(notices[0]["meta"]["count"], 2);
        assert!(!notices[0]["content"].as_str().unwrap().contains("old"), "the notice carries no message text");
        let changed = loop {
            let event = events.recv().await.unwrap();
            if event.event_type == "queue.changed" { break event; }
        };
        assert_eq!(changed.payload["sessionId"], "stale-session");
        assert!(changed.payload["items"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_started_send_and_a_fresh_message_are_never_discarded() {
        let (st, _) = crate::phase2a_tests::state();
        st.db.create_session("stale-keep", "rt-test", "codex", ".", "Queue").unwrap();
        st.db.update_session_state("stale-keep", "idle").unwrap();
        let started = dispatch(&st, "session.queue.add", json!({"sessionId":"stale-keep","text":"started"})).await.unwrap()["item"].clone();
        st.db.queue_claim("stale-keep", started["id"].as_str().unwrap(), &now_utc()).unwrap();
        dispatch(&st, "session.queue.add", json!({"sessionId":"stale-keep","text":"fresh"})).await.unwrap();
        stale_tick(&st, Utc::now() + chrono::Duration::hours(1)).await;
        let left = st.db.queue_list("stale-keep").unwrap();
        assert_eq!(left.len(), 2, "one hour is inside the 24-hour window");
        assert!(left.iter().any(|item| item["status"] == "sending"), "the started send is still there");
        // Twenty-five hours later the fresh message is gone but the started one stays.
        stale_tick(&st, Utc::now() + chrono::Duration::hours(25)).await;
        let left = st.db.queue_list("stale-keep").unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0]["status"], "sending");
    }

    /// Owner, 14 December 2026: a message the owner scheduled with "send later"
    /// is never discarded by the stale sweep, however old it is. Only the plain
    /// messages that would be sent at the first chance (and internal retries)
    /// go.
    #[tokio::test]
    async fn a_send_later_message_is_never_discarded_by_the_stale_sweep() {
        let (st, _) = crate::phase2a_tests::state();
        st.db.create_session("stale-scheduled", "rt-test", "codex", ".", "Queue").unwrap();
        st.db.update_session_state("stale-scheduled", "idle").unwrap();
        let plain = dispatch(&st, "session.queue.add", json!({"sessionId":"stale-scheduled","text":"plain"})).await.unwrap()["item"].clone();
        let due = (Utc::now() + chrono::Duration::days(3)).to_rfc3339();
        let scheduled = dispatch(&st, "session.queue.add", json!({"sessionId":"stale-scheduled","text":"later","dueAt":due})).await.unwrap()["item"].clone();
        assert_eq!(scheduled["kind"], "send_later");
        // Both rows are older than 24 hours when the sweep runs; only the plain
        // one is stale.
        stale_tick(&st, Utc::now() + chrono::Duration::hours(25)).await;
        let left = st.db.queue_list("stale-scheduled").unwrap();
        assert_eq!(left.len(), 1, "the scheduled send stays: {left:?}");
        assert_eq!(left[0]["id"], scheduled["id"]);
        assert_eq!(left[0]["kind"], "send_later");
        assert!(left.iter().all(|item| item["id"] != plain["id"]), "the plain message went");
    }

    #[tokio::test]
    async fn the_switch_keeps_every_message_and_the_hours_are_bounded() {
        let (st, _) = crate::phase2a_tests::state();
        st.db.create_session("stale-off", "rt-test", "codex", ".", "Queue").unwrap();
        st.db.update_session_state("stale-off", "idle").unwrap();
        dispatch(&st, "session.queue.add", json!({"sessionId":"stale-off","text":"keep me"})).await.unwrap();
        dispatch(&st, "settings.set", json!({"key":"queue.staleDiscard.enabled","value":false})).await.unwrap();
        stale_tick(&st, Utc::now() + chrono::Duration::days(30)).await;
        assert_eq!(st.db.queue_list("stale-off").unwrap().len(), 1, "turned off, nothing is discarded");
        assert_eq!(stale_discard_settings(&st), (false, 24));
        // The key accepts only 1 to 720 hours.
        for refused in [json!(0), json!(721), json!("24")] {
            assert_eq!(dispatch(&st, "settings.set", json!({"key":"queue.staleDiscard.afterHours","value":refused.clone()})).await.unwrap_err().1.code, "invalid_argument", "{refused}");
        }
        dispatch(&st, "settings.set", json!({"key":"queue.staleDiscard.afterHours","value":1})).await.unwrap();
        dispatch(&st, "settings.set", json!({"key":"queue.staleDiscard.enabled","value":true})).await.unwrap();
        assert_eq!(stale_discard_settings(&st), (true, 1));
    }
}
