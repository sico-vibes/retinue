//! Durable task board (expansion-v2 slice 1A).
//!
//! A task is a board record, not a conversation. Only the desktop owner may
//! assign work: `task.dispatch` atomically commits the claim, the attempt run
//! and the queue position before any provider session exists, then either
//! starts the run or leaves it queued with a reason. A Manager-created task is
//! an unassigned draft and can never schedule or dispatch itself.
//!
//! This slice runs `report_only` work. A provider `turn.completed` is evidence
//! that the turn ended, never that the done goal was met, so it moves the task
//! to `awaiting_review`; only an owner review closes it.

use crate::{derr, new_session, session_prompt_for_task, AppState, DispatchError};
use crate::refusals::{dispatch_refusal, refuse, Refusal};
use crate::router::{current_caller, DispatchCaller};
use axum::http::StatusCode;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The only supervision policy this slice enforces.
const REPORT_ONLY: &str = "report_only";

fn storage_error(error: retinue_storage::StorageError) -> DispatchError {
    use retinue_storage::StorageError::*;
    match error {
        InvalidAgent => derr("invalid_argument", "The task request is invalid.", StatusCode::BAD_REQUEST),
        AgentNotFound => derr("not_found", "Task, bot, project or conversation not found.", StatusCode::NOT_FOUND),
        AgentConflict => derr("conflict", "The task changed, or its current state does not allow this action.", StatusCode::CONFLICT),
        other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
    }
}

fn required_str<'a>(p: &'a Value, key: &str) -> Result<&'a str, DispatchError> {
    p[key].as_str().filter(|value| !value.is_empty()).ok_or_else(|| derr("invalid_argument", &format!("{key} is required"), StatusCode::BAD_REQUEST))
}

fn required_version(p: &Value) -> Result<i64, DispatchError> {
    p["expectedVersion"].as_i64().filter(|version| *version > 0).ok_or_else(|| derr("invalid_argument", "expectedVersion is required", StatusCode::BAD_REQUEST))
}

/// One observed timestamp, in the wire format the ledger stores.
fn stamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn optional_id<'a>(p: &'a Value, key: &str) -> Result<Option<&'a str>, DispatchError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_str().filter(|id| !id.is_empty()).map(Some).ok_or_else(|| derr("invalid_argument", &format!("{key} must be a task id or null"), StatusCode::BAD_REQUEST)),
    }
}

/// The folder the daemon keeps task images in, inside its own data folder.
const IMAGE_DIR: &str = "task-images";
const MAX_TASK_IMAGES: usize = 8;
/// A scheduled occurrence that is more than this many seconds late (the computer was asleep or Retinue
/// was closed) is skipped, never run late.
const SCHEDULE_GRACE_SECS: i64 = 300;

fn images_dir(st: &AppState) -> Result<PathBuf, DispatchError> {
    let base = st.team.data_dir.lock().ok().and_then(|dir| dir.clone());
    base.map(|dir| dir.join(IMAGE_DIR)).ok_or_else(|| derr("unavailable", "The task image folder is unavailable.", StatusCode::SERVICE_UNAVAILABLE))
}

fn image_extension(media_type: &str) -> &'static str {
    match media_type { "image/png" => "png", "image/jpeg" => "jpg", "image/gif" => "gif", _ => "webp" }
}

/// Turns the `attachments` of a create or update (new staged files as `{path,name}`, kept images as `{id}`)
/// into stored `images`: each new file is checked like a chat attachment (signature, 10 MB) and copied into
/// the daemon's own folder, so a task outlives the staging folder's clean-up. A client can never write the
/// `images` list itself. Returns the files this call created, so a failed save can remove them.
pub(crate) fn adopt_images(st: &AppState, input: &mut Value, existing: Option<&Value>) -> Result<Vec<PathBuf>, DispatchError> {
    let invalid = |message: &str| derr("invalid_argument", message, StatusCode::BAD_REQUEST);
    let Some(object) = input.as_object_mut() else { return Ok(Vec::new()) };
    object.remove("images");
    let items = match object.remove("attachments") {
        None => return Ok(Vec::new()),
        Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(invalid("attachments must be a list")),
    };
    if items.len() > MAX_TASK_IMAGES { return Err(invalid("A task can include up to 8 images.")); }
    let mut stored = Vec::new();
    let mut created: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<(), DispatchError> {
        for item in &items {
            if let Some(id) = item["id"].as_str() {
                let kept = existing.and_then(|task| task["images"].as_array()).and_then(|list| list.iter().find(|image| image["id"].as_str() == Some(id)));
                stored.push(kept.ok_or_else(|| invalid("An attached image is no longer part of this task."))?.clone());
                continue;
            }
            let staged = crate::prompt_attachments(&json!([{"path": item["path"], "name": item["name"]}]))?.remove(0);
            let dir = images_dir(st)?;
            std::fs::create_dir_all(&dir).map_err(|_| derr("internal", "The task image folder could not be created.", StatusCode::INTERNAL_SERVER_ERROR))?;
            let id = uuid::Uuid::new_v4().to_string();
            let file = format!("{id}.{}", image_extension(&staged.media_type));
            let target = dir.join(&file);
            std::fs::copy(&staged.path, &target).map_err(|_| derr("internal", "An image could not be saved with the task.", StatusCode::INTERNAL_SERVER_ERROR))?;
            created.push(target.clone());
            let bytes = std::fs::metadata(&target).map(|metadata| metadata.len()).unwrap_or(0);
            stored.push(json!({"id": id, "file": file, "mediaType": staged.media_type, "name": staged.name, "bytes": bytes}));
        }
        Ok(())
    })();
    if let Err(error) = result {
        for path in created { let _ = std::fs::remove_file(path); }
        return Err(error);
    }
    object.insert("images".into(), Value::Array(stored));
    Ok(created)
}

/// Delete image files a task no longer lists, unless another task (a repeat's copies) still does.
fn drop_unused_images(st: &AppState, before: &Value, after: &Value) {
    let Ok(dir) = images_dir(st) else { return };
    let kept: Vec<&str> = after["images"].as_array().map(|list| list.iter().filter_map(|image| image["id"].as_str()).collect()).unwrap_or_default();
    for image in before["images"].as_array().into_iter().flatten() {
        let (Some(id), Some(file)) = (image["id"].as_str(), image["file"].as_str()) else { continue };
        if kept.contains(&id) || st.db.task_image_in_use(file).unwrap_or(true) { continue; }
        let _ = std::fs::remove_file(dir.join(file));
    }
}

/// `task.image`: one stored image of a task as a data URL, for the thumbnail. Nothing else reads these files.
fn image_data(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let task = st.db.task_get(required_str(p, "taskId")?).map_err(storage_error)?;
    let image_id = required_str(p, "imageId")?;
    let image = task["images"].as_array().and_then(|list| list.iter().find(|image| image["id"].as_str() == Some(image_id))).ok_or_else(|| derr("not_found", "That image is not part of this task.", StatusCode::NOT_FOUND))?;
    let path = images_dir(st)?.join(image["file"].as_str().unwrap_or(""));
    let bytes = std::fs::read(&path).map_err(|_| derr("not_found", "The image file is no longer available.", StatusCode::NOT_FOUND))?;
    let media_type = image["mediaType"].as_str().unwrap_or("image/png");
    Ok(json!({"id": image_id, "name": image["name"], "mediaType": media_type, "dataUrl": format!("data:{media_type};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))}))
}

/// The task's images as the `{path,name}` list a prompt takes (checked again when the prompt is sent).
#[cfg(test)]
pub(crate) fn prompt_images_for_test(st: &AppState, task: &Value) -> Vec<Value> { prompt_images(st, task) }

fn prompt_images(st: &AppState, task: &Value) -> Vec<Value> {
    let Ok(dir) = images_dir(st) else { return Vec::new() };
    task["images"].as_array().into_iter().flatten().filter_map(|image| Some(json!({"path": dir.join(image["file"].as_str()?).to_string_lossy(), "name": image["name"]}))).collect()
}

fn parse_time(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value).ok().map(|parsed| parsed.with_timezone(&Utc))
}

fn format_time(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The event projection: normalized identifiers and lifecycle only. A task's
/// title, brief, done goal and report-back text never leave the daemon in an
/// activity event.
fn safe_task_event(task: &Value) -> Value {
    json!({
        "id": task["id"], "projectId": task["projectId"], "parentTaskId": task["parentTaskId"], "rootTaskId": task["rootTaskId"],
        "assigneeAgentId": task["assigneeAgentId"], "state": task["state"], "queuePosition": task["queuePosition"], "version": task["version"],
        "updatedAt": task["updatedAt"], "assignedAt": task["assignedAt"], "startedAt": task["startedAt"], "completedAt": task["completedAt"],
        "nextCheckAt": task["nextCheckAt"], "latestRun": task["latestRun"],
        "scheduleState": task["scheduleState"], "scheduleNextAt": task["scheduleNextAt"], "scheduleLastAt": task["scheduleLastAt"], "scheduleLastOutcome": task["scheduleLastOutcome"],
    })
}

fn run_event(run: &Value) -> Value {
    json!({
        "id": run["id"], "taskId": run["taskId"], "attempt": run["attempt"], "sessionId": run["sessionId"],
        "state": run["state"], "startedAt": run["startedAt"], "endedAt": run["endedAt"],
        "cancelRequestedAt": run["cancelRequestedAt"], "errorCode": run["errorCode"], "decision": run["decision"],
    })
}

async fn emit_task(st: &AppState, task: &Value) {
    let task = crate::spent_accounts::with_hold(st, task.clone());
    let mut event = safe_task_event(&task);
    // Absent unless the task waits for a usage limit.
    for field in ["heldReason", "heldUntil"] { if let Some(value) = task.get(field) { event[field] = value.clone(); } }
    st.emit("task.changed", json!({"task": event})).await;
}

async fn emit_run(st: &AppState, run: &Value) {
    st.emit("task.run.changed", json!({"taskId": run["taskId"], "run": run_event(run)})).await;
}

/// The places in one bot's line, after one of its tasks left it or moved.
async fn emit_line(st: &AppState, agent_id: Option<&str>) {
    let Some(agent_id) = agent_id.filter(|id| !id.is_empty()) else { return };
    for task in st.db.task_queued(Some(agent_id)).unwrap_or_default() { emit_task(st, &task).await; }
}

async fn emit_run_finished(st: &AppState, run: &Value) {
    st.emit("task.run.finished", json!({"taskId": run["taskId"], "run": run_event(run)})).await;
}

async fn emit_outcome(st: &AppState, task: &Value, run: &Value) {
    emit_task(st, task).await;
    emit_run(st, run).await;
    if matches!(run["state"].as_str(), Some("awaiting_review" | "done" | "failed" | "cancelled")) {
        emit_run_finished(st, run).await;
    }
}

/// Refuse a policy this slice does not implement, before anything is stored.
fn check_policy(policy: &Value) -> Result<(), DispatchError> {
    match policy.as_str() {
        None | Some(REPORT_ONLY) => Ok(()),
        Some("bounded" | "manager_completes") => Err(derr("unsupported", "Only report-only task supervision is available yet.", StatusCode::BAD_REQUEST)),
        _ => Err(derr("invalid_argument", "supervisionPolicy must be report_only.", StatusCode::BAD_REQUEST)),
    }
}

/// The fixed nudge a check-back run carries, so the bot knows why it has woken
/// without a new schedule or a clone of the whole task.
const CHECK_BACK_NUDGE: &str = "This task's planned check is due. Look at what changed since the last run, then update the task or finish it.";

/// The task prompt handed to the bot: the same three user-authored parts every
/// time, so a run is reproducible from the ledger alone.
fn task_prompt(task: &Value) -> String {
    let title = task["title"].as_str().unwrap_or("Task");
    let mut text = format!("Task: {title}");
    for (heading, key) in [("Brief", "brief"), ("Done goal", "doneGoal"), ("Report back", "reportBack")] {
        let value = task[key].as_str().unwrap_or("").trim();
        if !value.is_empty() {
            text.push_str(&format!("\n\n{heading}:\n{value}"));
        }
    }
    text
}

/// Professional mode (owner, 29 November 2026): a task the owner gives to a coding agent goes to the orchestrator, which
/// runs it as a subagent on that provider inside its own conversation. The chosen provider is kept beside the task until
/// the run starts, so a queued run still carries it.
fn via_key(task_id: &str) -> String { format!("internal.taskVia.{task_id}") }

fn via_provider_name(provider: &str) -> String {
    match provider {
        "claude" => "Claude Code".to_owned(),
        "codex" => "Codex".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "antigravity" => "Antigravity".to_owned(),
        "grok" => "Grok Build".to_owned(),
        other => { let mut chars = other.chars(); chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default() }
    }
}

#[cfg(test)]
pub(crate) fn via_instruction_for_test(provider: &str) -> String { via_instruction(provider) }

fn via_instruction(provider: &str) -> String {
    let name = via_provider_name(provider);
    format!("Routing: the owner gave this task to {name}. Do not do the work yourself. Run it as a subagent on {name} in this conversation (spawn_subbots, or your {name} lane), steer it, check its result against the Done goal, then report here.")
}

/// Whether this bot already has a live turn (its own chat, a delegation or an
/// automation), and how many turns the daemon holds in total.
async fn live_turns(st: &AppState, agent_id: &str) -> (bool, usize) {
    let active = st.active_turns.lock().await.keys().cloned().collect::<Vec<_>>();
    let total = active.len();
    for session_id in active {
        if let Ok(row) = st.db.session_detail(&session_id) {
            if row["agentId"].as_str() == Some(agent_id) && matches!(row["state"].as_str(), Some("starting" | "working" | "waiting_permission" | "cancelling")) {
                return (true, total);
            }
        }
    }
    (false, total)
}

fn task_cap(settings: &Value) -> i64 {
    settings["task.concurrency.max"].as_u64().unwrap_or(1).clamp(1, 3) as i64
}

/// Task custody (14 December 2026, `employee-ades.md` idea 10): the owner, the
/// CEO, or the actor that created or assigned the task may change it. A bot
/// that received a task from someone else may report it blocked or done
/// (its turn ending does that), but may not cancel it.
fn custody_allows(task: &Value, caller: &DispatchCaller) -> bool {
    let assigned_by = task["assignedBy"].as_str();
    match caller {
        DispatchCaller::Owner => true,
        DispatchCaller::Agent { agent_id, manager } => *manager || assigned_by == Some(format!("agent:{agent_id}").as_str()),
        DispatchCaller::OutsideAgent { client } => !client.is_empty() && assigned_by == Some(format!("external:{client}").as_str()),
    }
}

/// The one sentence a refused bot reads, per action.
fn custody_sentence(action: &str) -> &'static str {
    match action {
        "cancel" => "Only the CEO or the bot that assigned it can cancel this task; report it blocked instead.",
        "unassign" => "Only the CEO or the bot that assigned it can move this task; report it blocked instead.",
        "stop" => "Only the CEO or the bot that assigned it can stop this task; report it blocked instead.",
        "update" => "Only the CEO or the bot that assigned it can change this task; report it blocked instead.",
        _ => "Only the CEO or the bot that assigned it can reassign this task; report it blocked instead.",
    }
}

/// Refuse a change to someone else's task. `method` is the daemon method (for
/// the refusal object) and `action` picks the sentence.
fn check_custody(task: &Value, method: &str, action: &str) -> Result<(), DispatchError> {
    let caller = current_caller();
    if custody_allows(task, &caller) {
        return Ok(());
    }
    Err(dispatch_refusal(
        Refusal::new(method, "custody", "tasks.rs (task custody)", "Report it blocked instead, or ask the CEO or the bot that assigned it to change it."),
        custody_sentence(action),
    ))
}

/// Decide whether a drop can start now or has to wait, and why. `None` means
/// the run may start.
async fn queue_reason(st: &AppState, agent_id: &str, settings: &Value) -> Option<&'static str> {
    if settings["task.globalPaused"] == true {
        return Some("global_pause");
    }
    if crate::spent_accounts::held_until(st, agent_id).is_some() {
        return Some("usage_limit");
    }
    let (bot_busy, live) = live_turns(st, agent_id).await;
    if bot_busy {
        return Some("bot_busy");
    }
    let running = st.db.task_running_count().unwrap_or(0);
    if running >= task_cap(settings) || live as i64 >= crate::global_concurrency_limit(st) {
        return Some("global_limit");
    }
    None
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "task.create" => {
            check_policy(&p["supervisionPolicy"])?;
            let mut input = p.clone();
            // The caller's identity is the daemon's to stamp, never a client's
            // parameter (task custody, 14 December 2026).
            if let Some(object) = input.as_object_mut() { object.remove("assignedBy"); }
            input["assignedBy"] = json!(current_caller().key());
            let created = adopt_images(st, &mut input, None)?;
            let task = match st.db.task_create(&input) {
                Ok(task) => task,
                Err(error) => { for path in created { let _ = std::fs::remove_file(path); } return Err(storage_error(error)); }
            };
            emit_task(st, &task).await;
            Ok(json!({"task": task}))
        }
        "task.list" => {
            let task_list = st.db
                .task_list(p["state"].as_str(), p["projectId"].as_str(), p["assigneeAgentId"].as_str(), p["parentTaskId"].as_str())
                .map_err(storage_error)?;
            Ok(json!({"tasks": task_list.into_iter().map(|task| crate::spent_accounts::with_hold(st, task)).collect::<Vec<_>>()}))
        }
        "task.get" => Ok(json!({"task": crate::spent_accounts::with_hold(st, st.db.task_get(required_str(p, "taskId")?).map_err(storage_error)?)})),
        "task.update" => {
            check_policy(&p["supervisionPolicy"])?;
            let id = required_str(p, "taskId")?;
            let before = st.db.task_get(id).map_err(storage_error)?;
            check_custody(&before, "task.update", "update")?;
            let mut input = p.clone();
            if let Some(object) = input.as_object_mut() { object.remove("assignedBy"); }
            let created = adopt_images(st, &mut input, Some(&before))?;
            let task = match st.db.task_update(id, required_version(p)?, &input) {
                Ok(task) => task,
                Err(error) => { for path in created { let _ = std::fs::remove_file(path); } return Err(storage_error(error)); }
            };
            drop_unused_images(st, &before, &task);
            emit_task(st, &task).await;
            Ok(json!({"task": task}))
        }
        "task.dispatch" => dispatch(st, p, false).await,
        "task.image" => image_data(st, p),
        "task.unassign" => {
            let id = required_str(p, "taskId")?;
            let before = st.db.task_get(id).map_err(storage_error)?;
            check_custody(&before, "task.unassign", "unassign")?;
            let task = st.db.task_unassign(id, required_version(p)?).map_err(storage_error)?;
            emit_task(st, &task).await;
            emit_line(st, before["assigneeAgentId"].as_str()).await;
            advance_queue(st).await;
            Ok(json!({"task": task}))
        }
        "task.reorder" => {
            let before = optional_id(p, "beforeTaskId")?;
            let task = st.db.task_reorder(required_str(p, "taskId")?, before, required_version(p)?).map_err(storage_error)?;
            emit_task(st, &task).await;
            emit_line(st, task["assigneeAgentId"].as_str()).await;
            Ok(json!({"task": task}))
        }
        "task.cancel" => {
            let id = required_str(p, "taskId")?;
            let before = st.db.task_get(id).map_err(storage_error)?;
            check_custody(&before, "task.cancel", "cancel")?;
            let task = st.db.task_cancel_pending(id, required_version(p)?).map_err(storage_error)?;
            emit_task(st, &task).await;
            emit_line(st, task["assigneeAgentId"].as_str()).await;
            advance_queue(st).await;
            Ok(json!({"task": task}))
        }
        "task.stop" => {
            let id = required_str(p, "taskId")?;
            let before = st.db.task_get(id).map_err(storage_error)?;
            check_custody(&before, "task.stop", "stop")?;
            let mut task = st.db.task_request_stop(id, required_version(p)?).map_err(storage_error)?;
            emit_task(st, &task).await;
            // The cancellation is durable even if the turn is already gone.
            if let Ok(Some(run)) = st.db.task_run_latest(task["id"].as_str().unwrap_or("")) {
                emit_run(st, &run).await;
                let turn_live = match run["sessionId"].as_str() { Some(session_id) => stand_down(st, session_id).await, None => false };
                // Nothing is running (a usage limit, an answered-later question, a
                // restart), so no turn end will close the run: it is closed here.
                if !turn_live {
                    if let Ok((closed, run)) = st.db.task_run_finish(run["id"].as_str().unwrap_or(""), "cancelled", Some("cancelled"), None) {
                        emit_outcome(st, &closed, &run).await;
                        task = closed;
                        advance_queue(st).await;
                    }
                }
            }
            Ok(json!({"task": task, "stopRequested": true}))
        }
        "task.review" => {
            let id = required_str(p, "taskId")?;
            let run_id = required_str(p, "runId")?;
            let decision = required_str(p, "decision")?;
            let evidence = required_str(p, "evidence")?;
            let (task, run) = st.db.task_review(id, run_id, decision, evidence, "owner", required_version(p)?).map_err(storage_error)?;
            emit_outcome(st, &task, &run).await;
            Ok(json!({"task": task, "run": run}))
        }
        "task.runs" => {
            let task_id = required_str(p, "taskId")?;
            st.db.task_get(task_id).map_err(storage_error)?;
            Ok(json!({"runs": st.db.task_runs_list(task_id).map_err(storage_error)?}))
        }
        "task.checkBack" => {
            let id = required_str(p, "taskId")?;
            let at = match p.get("at") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let text = value.as_str().filter(|text| !text.is_empty()).ok_or_else(|| derr("invalid_argument", "at must be an RFC3339 instant or null", StatusCode::BAD_REQUEST))?;
                    Some(check_back_instant(text, MAX_OWNER_CHECK_DAYS)?)
                }
            };
            let task = st.db.task_set_next_check(id, required_version(p)?, at.as_deref()).map_err(storage_error)?;
            emit_task(st, &task).await;
            Ok(json!({"task": task}))
        }
        _ => Err(derr("not_found", "unknown task method", StatusCode::NOT_FOUND)),
    }
}

/// How far ahead an owner may plan a check, and how far ahead a bot may.
const MAX_OWNER_CHECK_DAYS: i64 = 90;
const MAX_BOT_CHECK_DAYS: i64 = 30;

/// Validate a planned check instant: at least a minute ahead (so it cannot fire
/// in the same tick it was stored) and at most `days` ahead.
fn check_back_instant(text: &str, days: i64) -> Result<String, DispatchError> {
    let at = parse_time(text).ok_or_else(|| derr("invalid_argument", "at must be an RFC3339 instant", StatusCode::BAD_REQUEST))?;
    let ahead = (at - Utc::now()).num_seconds();
    if !(60..=days * 24 * 60 * 60).contains(&ahead) {
        return Err(derr("invalid_argument", &format!("at must be between one minute and {days} days ahead"), StatusCode::BAD_REQUEST));
    }
    Ok(format_time(at))
}

/// The owner's drop action. One call assigns, claims and either starts or
/// queues; replaying an idempotency key returns the same run and never starts
/// a second provider session.
async fn dispatch(st: &AppState, p: &Value, scheduled: bool) -> Result<Value, DispatchError> {
    let task_id = required_str(p, "taskId")?;
    let agent_id = required_str(p, "assigneeAgentId")?;
    let key = required_str(p, "idempotencyKey")?;
    let expected = required_version(p)?;
    let task = st.db.task_get(task_id).map_err(storage_error)?;
    // Reassigning work someone else put on a bot follows the same custody rule
    // as cancelling it (14 December 2026). Dropping an unassigned draft is how a
    // bot or an outside agent takes custody in the first place.
    if task["assigneeAgentId"].as_str().is_some_and(|id| !id.is_empty()) {
        check_custody(&task, "task.dispatch", "reassign")?;
    }
    if !scheduled && task["scheduleState"] == "active" {
        return Err(derr("conflict", "This task is scheduled. Set When to Now to start it yourself.", StatusCode::CONFLICT));
    }
    if task["supervisionPolicy"].as_str() != Some(REPORT_ONLY) {
        return Err(derr("unsupported", "Only report-only task supervision is available yet.", StatusCode::BAD_REQUEST));
    }
    let agent = st.db.agent_get(agent_id).map_err(storage_error)?;
    if agent["archived"] == true {
        return Err(derr("conflict", "That bot is archived, so it cannot take a task.", StatusCode::CONFLICT));
    }
    // A coding agent chosen in Professional mode: only the orchestrator takes such a task.
    let via = match p.get("viaProvider") {
        None | Some(Value::Null) => None,
        Some(Value::String(provider)) if !provider.is_empty() && provider.len() <= 32 && provider.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') => Some(provider.clone()),
        Some(_) => return Err(derr("invalid_argument", "viaProvider must be a provider id.", StatusCode::BAD_REQUEST)),
    };
    if via.is_some() && agent["systemRole"].as_str() != Some("manager") {
        return Err(derr("invalid_argument", "Only the orchestrator takes a task meant for a coding agent.", StatusCode::BAD_REQUEST));
    }
    // The choice belongs to this start: an earlier one never routes a later attempt. A schedule or a
    // planned check carries none of its own and keeps what the owner chose.
    let routed = st.db.settings().is_ok_and(|settings| settings[via_key(task_id)].is_string());
    if via.is_some() || (routed && !scheduled) {
        st.db.set_setting(&via_key(task_id), &json!(via)).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    }
    let settings = st.db.settings().unwrap_or(Value::Null);
    let reason = queue_reason(st, agent_id, &settings).await;
    let queued = reason.is_some();
    let assigned_by = current_caller().key();
    let earlier = if task["state"] == "needs_you" { st.db.task_run_latest(task_id).ok().flatten() } else { None };
    let (task, run, replayed) = st.db.task_dispatch_claim(task_id, agent_id, expected, key, queued, reason, Some(&assigned_by)).map_err(storage_error)?;
    if !replayed {
        emit_task(st, &task).await;
        emit_run(st, &run).await;
        // The attempt this one replaces must not go on beside it once its limit
        // ends or its question is answered.
        if let Some(session_id) = earlier.as_ref().and_then(|run| run["sessionId"].as_str()) { stand_down(st, session_id).await; }
    }
    let (task, run) = if queued || replayed { (task, run) } else { start_claimed(st, &task, &run).await? };
    // A replay reports the reason the claim recorded, not a fresh guess.
    let claimed_reason = run["events"].as_array().and_then(|events| events.iter().find(|event| event["type"] == "dispatch_claimed")).and_then(|event| event["details"]["reason"].as_str()).map(str::to_owned);
    Ok(json!({
        "task": crate::spent_accounts::with_hold(st, task.clone()),
        "run": run,
        "disposition": if run["state"] == "queued" { "queued" } else { "started" },
        "queuePosition": task["queuePosition"],
        "reason": if replayed { claimed_reason } else { reason.map(str::to_owned) },
        "replayed": replayed,
    }))
}

/// Create the provider session for a claimed run, bind it (the observed start)
/// and deliver the task prompt. A failure is stored on the run before it is
/// returned, so the board never shows work that was never handed over.
async fn start_claimed(st: &AppState, task: &Value, run: &Value) -> Result<(Value, Value), DispatchError> {
    let task_id = task["id"].as_str().unwrap_or("").to_owned();
    let run_id = run["id"].as_str().unwrap_or("").to_owned();
    let agent_id = task["assigneeAgentId"].as_str().unwrap_or("").to_owned();
    let agent = st.db.agent_get(&agent_id).map_err(storage_error)?;
    if agent["archived"] == true {
        let (task, run) = st.db.task_run_finish(&run_id, "failed", Some("bot_archived"), None).map_err(storage_error)?;
        emit_outcome(st, &task, &run).await;
        return Err(derr("conflict", "That bot is archived, so it cannot take a task.", StatusCode::CONFLICT));
    }
    // A run that starts from a planned check is unattended like a scheduled one,
    // but only this run: the task's own flag is left alone, so a later manual
    // drop keeps asking.
    let from_check = st.db.task_take_check_pending(&task_id).unwrap_or(false);
    // The task's own project comes first: its folder, or a plain refusal when that folder is gone.
    // A project without a folder has nothing to open, so the bot's own folder is used as before.
    let project = task["projectId"].as_str().and_then(|id| st.db.project_get(id).ok()).filter(|project| project["path"].as_str().is_some_and(|path| !path.is_empty()));
    let workspace = crate::team::workspace_for(st, &agent);
    let mut link = json!({"kind":"task","taskId":task_id,"runId":run_id,"rootTaskId":task["rootTaskId"],"parentTaskId":task["parentTaskId"]});
    // A run a schedule started has nobody at the keyboard: it keeps the unattended rails (never bypass).
    if task["unattended"] == true || from_check { link["unattended"] = json!(true); link["approvalMode"] = json!("auto"); }
    let folder = project.as_ref().and_then(|project| project["path"].as_str()).map_or(workspace, PathBuf::from);
    let title = format!("Task: {}", task["title"].as_str().unwrap_or("Task"));
    let placing = st.team.placing.lock().await;
    // The attempt before this one may have left its work in a copy of its own: go on there.
    let copy = crate::proposals::take_over_copy(st, &earlier_sessions(st, &task_id, &run_id)).await;
    let kept = copy.is_some();
    let path = match copy {
        Some(worktree) => { let path = PathBuf::from(worktree["path"].as_str().unwrap_or("")); link["worktree"] = worktree; path }
        None => crate::team::place(st, "", &folder, &title, &agent, &mut link).await,
    };
    let mut params = json!({
        "agentId": agent_id,
        "projectPath": path.to_string_lossy(),
        "title": title,
        "lazy": true,
        "link": link.clone(),
    });
    if let Some(project) = &project { params["projectId"] = project["id"].clone(); }
    let created = Box::pin(new_session(st, params)).await;
    let session_id = match created {
        Ok(session) => session["id"].as_str().unwrap_or("").to_owned(),
        Err(error) => {
            let (task, run) = st.db.task_run_finish(&run_id, "failed", Some("session_error"), None).map_err(storage_error)?;
            emit_outcome(st, &task, &run).await;
            return Err(error);
        }
    };
    let _placed = st.team.placed(&session_id);
    drop(placing);
    let (task, run) = st.db.task_run_bind_session(&run_id, &session_id).map_err(storage_error)?;
    emit_task(st, &task).await;
    emit_run(st, &run).await;
    if kept {
        crate::team::note(st, &session_id, "Going on in the separate copy the last attempt worked in, with what it left there.", json!({"kind":"worktree","direction":"isolated","branch":link["worktree"]["branch"]})).await;
    } else {
        crate::team::note_place(st, &session_id, &link).await;
    }
    let mut text = task_prompt(&task);
    if let Some(before) = last_attempt(st, &task_id, run["attempt"].as_i64().unwrap_or(1)) {
        text.push_str("\n\n");
        text.push_str(&before);
    }
    let via = st.db.settings().ok().and_then(|settings| settings[via_key(&task_id)].as_str().map(str::to_owned));
    if let Some(provider) = via {
        text.push_str("\n\n");
        text.push_str(&via_instruction(&provider));
    }
    // A run that starts from a planned check carries the fixed nudge, whichever
    // path started it (a free slot now or a queued start later).
    if from_check {
        text.push_str("\n\n");
        text.push_str(CHECK_BACK_NUDGE);
    }
    let prompt = json!({"sessionId": session_id, "text": text, "attachments": prompt_images(st, &task), "meta": {"kind":"task","taskId":task_id,"runId":run_id}});
    if let Err(error) = Box::pin(session_prompt_for_task(st, prompt)).await {
        let (task, run) = st.db.task_run_finish(&run_id, "failed", Some(&error.1.code), None).map_err(storage_error)?;
        emit_outcome(st, &task, &run).await;
        return Err(error);
    }
    Ok((task, run))
}

/// Start queued work whose bot and slot are free. The queue claim is atomic, so
/// after-turn, the periodic tick and a restart can all call this safely.
///
/// The future is boxed because a turn's own end path calls this: starting the
/// next task sends a prompt, whose type would otherwise contain itself.
pub fn advance_queue(st: &AppState) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
    Box::pin(advance_queue_now(st))
}

async fn advance_queue_now(st: &AppState) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    if settings["task.globalPaused"] == true {
        return;
    }
    let queued = st.db.task_queued(None).unwrap_or_default();
    crate::spent_accounts::keep_queued(st, &queued);
    for task in queued {
        let task = crate::spent_accounts::with_hold(st, task);
        if crate::spent_accounts::hold_changed(st, &task) { emit_task(st, &task).await; }
        if task["heldUntil"].is_string() { continue; }
        let task_id = task["id"].as_str().unwrap_or("");
        let agent_id = task["assigneeAgentId"].as_str().unwrap_or("");
        let Some(run) = st.db.task_run_latest(task_id).ok().flatten().filter(|run| run["state"] == "queued") else { continue };
        let (bot_busy, live) = live_turns(st, agent_id).await;
        let running = st.db.task_running_count().unwrap_or(0);
        if bot_busy || running >= task_cap(&settings) || live as i64 >= crate::global_concurrency_limit(st) {
            continue;
        }
        let Some((task, run)) = st.db.task_run_claim_queued(run["id"].as_str().unwrap_or("")).ok().flatten() else { continue };
        emit_line(st, Some(agent_id)).await;
        match start_claimed(st, &task, &run).await {
            Ok((task, run)) => emit_outcome(st, &task, &run).await,
            // A failed start already stored and announced its own outcome.
            Err(_) => continue,
        }
    }
}

/// Called once from the shared scheduler tick so queued work also moves when a
/// turn ended through a path that is not a task turn.
pub async fn sweep(st: &AppState) {
    watchdog(st).await;
    schedules(st).await;
    check_backs(st).await;
    advance_queue(st).await;
}

/// Fire the planned checks that are due (idea 4.3). A check never becomes a
/// schedule: it starts one new run of the same task through the same queue, and
/// it is consumed exactly once. A task that is busy keeps its check for a later tick.
async fn check_backs(st: &AppState) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    if settings["task.globalPaused"] == true { return }
    let due = st.db.task_checks_due(&stamp()).unwrap_or_default();
    for task in due {
        let id = task["id"].as_str().unwrap_or("").to_owned();
        let Some(agent_id) = task["assigneeAgentId"].as_str().filter(|id| !id.is_empty()) else { continue };
        if queue_reason(st, agent_id, &settings).await.is_some() { continue }
        let Some(due_at) = task["nextCheckAt"].as_str().map(str::to_owned) else { continue };
        let Some(task) = st.db.task_take_due_check(&id, &due_at).ok().flatten() else { continue };
        emit_task(st, &task).await;
        let _ = st.db.task_mark_check_pending(&id);
        let key = format!("check:{id}:{due_at}");
        let _ = dispatch(st, &json!({"taskId": id, "assigneeAgentId": agent_id, "idempotencyKey": key, "expectedVersion": task["version"]}), true).await;
    }
}

/// MCP `check_back`: inside a task run, plan one check of this task instead of
/// asking for a whole schedule. Returns a plain sentence.
pub async fn check_back_tool(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let session = st.db.session_detail(session_id).map_err(|_| "This conversation is no longer available.".to_string())?;
    if session["link"]["kind"] != "task" {
        return Err(refuse(Refusal::new("check_back", "excluded_action", "tasks.rs (check-back needs a task run)", "Use check_back only inside a task run."), "A check-back belongs to a task run; this conversation is not one."));
    }
    let task_id = session["link"]["taskId"].as_str().ok_or("This task conversation has no task id.")?.to_owned();
    let at = args["at"].as_str().map(str::trim).filter(|at| !at.is_empty()).ok_or("at is required: an RFC3339 instant.")?;
    let at = check_back_instant(at, MAX_BOT_CHECK_DAYS).map_err(|error| error.1.message)?;
    let task = st.db.task_get(&task_id).map_err(|error| error.to_string())?;
    let version = task["version"].as_i64().unwrap_or(0);
    let updated = st.db.task_set_next_check(&task_id, version, Some(&at)).map_err(|error| error.to_string())?;
    emit_task(st, &updated).await;
    Ok(format!("I will check back on this task at {}.", updated["nextCheckAt"].as_str().unwrap_or(&at)))
}

/// The task's time limit: a run the provider has been working on for longer than its `maxRuntimeSecs` is
/// closed as failed with `timeout` and its turn is cancelled, like an automation run.
async fn watchdog(st: &AppState) {
    watchdog_at(st, Utc::now()).await;
}

pub(crate) async fn watchdog_at(st: &AppState, now: DateTime<Utc>) {
    for (run, cap) in st.db.task_runs_running().unwrap_or_default() {
        let Some(started) = run["startedAt"].as_str().and_then(parse_time) else { continue };
        if (now - started).num_seconds() <= cap { continue }
        let Ok((task, finished)) = st.db.task_run_finish(run["id"].as_str().unwrap_or(""), "failed", Some("timeout"), None) else { continue };
        emit_outcome(st, &task, &finished).await;
        if let Some(session_id) = run["sessionId"].as_str() {
            let _ = Box::pin(crate::dispatch(st, "session.cancel", json!({"sessionId": session_id}))).await;
        }
    }
}

/// Fire the scheduled tasks that are due. A repeat starts a fresh copy under the template for each
/// occurrence; a one-time task starts itself. An occurrence more than five minutes overdue, or due while
/// the board is paused, is skipped and never run late; one due while the previous occurrence is still
/// going is skipped too.
async fn schedules(st: &AppState) {
    let now = Utc::now();
    let due = st.db.task_schedules_due(&format_time(now)).unwrap_or_default();
    if due.is_empty() { return }
    let paused = st.db.settings().unwrap_or(Value::Null)["task.globalPaused"] == true;
    for task in due { fire_schedule(st, &task, now, paused).await; }
}

async fn record_schedule(st: &AppState, id: &str, outcome: &str, next_at: Option<&str>, state: &str) {
    if let Ok(task) = st.db.task_schedule_record(id, outcome, next_at, state) { emit_task(st, &task).await; }
}

pub(crate) async fn fire_schedule(st: &AppState, task: &Value, now: DateTime<Utc>, paused: bool) {
    let id = task["id"].as_str().unwrap_or("");
    let scheduled_for = task["scheduleNextAt"].as_str().unwrap_or("");
    let Ok(schedule) = retinue_storage::cron::parse_schedule(&task["schedule"], None) else {
        record_schedule(st, id, "invalid_schedule", None, "missed").await;
        return;
    };
    let once = schedule.kind == "once";
    let next = if once { None } else { retinue_storage::cron::next_run_at(&schedule, now).ok().flatten() };
    let repeat_state = if next.is_some() { "active" } else { "completed" };
    let late = parse_time(scheduled_for).map(|at| (now - at).num_seconds()).unwrap_or(0);
    let skipped = if paused { Some("skipped_paused") } else if late > SCHEDULE_GRACE_SECS { Some("skipped_late") } else { None };
    if let Some(outcome) = skipped {
        record_schedule(st, id, outcome, next.as_deref(), if once { "missed" } else { repeat_state }).await;
        return;
    }
    let agent_id = task["scheduleAgentId"].as_str().unwrap_or("").to_owned();
    let key = format!("schedule:{id}:{scheduled_for}");
    let disposition = |result: &Result<Value, DispatchError>| match result { Ok(done) if done["disposition"] == "queued" => "queued", Ok(_) => "started", Err(_) => "failed_to_start" };
    if once {
        let _ = st.db.task_mark_unattended(id);
        let result = dispatch(st, &json!({"taskId": id, "assigneeAgentId": agent_id, "idempotencyKey": key, "expectedVersion": task["version"]}), true).await;
        record_schedule(st, id, disposition(&result), None, if result.is_ok() { "completed" } else { "missed" }).await;
        return;
    }
    if st.db.task_active_children(id).unwrap_or(0) > 0 {
        record_schedule(st, id, "skipped_overlap", next.as_deref(), repeat_state).await;
        return;
    }
    let Ok(clone) = st.db.task_clone_scheduled(id) else {
        record_schedule(st, id, "failed_to_start", next.as_deref(), repeat_state).await;
        return;
    };
    emit_task(st, &clone).await;
    let result = dispatch(st, &json!({"taskId": clone["id"], "assigneeAgentId": agent_id, "idempotencyKey": key, "expectedVersion": clone["version"]}), true).await;
    record_schedule(st, id, disposition(&result), next.as_deref(), repeat_state).await;
}

/// Startup reconciliation: ambiguous claims become `needs_you` (never a
/// duplicate spawn), then queued work is resumed once.
pub async fn startup(st: &AppState) {
    if let Ok(tasks) = st.db.task_recover_after_restart() {
        for task in tasks {
            emit_task(st, &task).await;
        }
    }
    advance_queue(st).await;
}

/// The record a finished turn leaves for the owner's review.
fn turn_ended(run_id: &str) -> Value {
    let at = stamp();
    json!({
        "status": "awaiting_review",
        "summary": "The provider turn ended; the done goal still needs the owner's review.",
        "evidence": [{"source":"turn","id":run_id,"at":at,"summary":"The provider reported the turn ended."}],
        "at": at, "reviewer": "pending", "round": 0,
    })
}

/// Turn-end hook, called once per turn from `team::after_turn`.
pub async fn after_turn(st: &AppState, session_id: &str, turn: Option<&str>, outcome: &str) {
    let Ok(session) = st.db.session_detail(session_id) else { return };
    if session["link"]["kind"] != "task" {
        return;
    }
    let Some(run_id) = session["link"]["runId"].as_str() else { return };
    // A run already closed by a stop or a restart must not be rewritten.
    let Ok(Some(run)) = st.db.task_run_for_session(session_id) else { return };
    if run["id"].as_str() != Some(run_id) {
        return;
    }
    match outcome {
        // The turn ended on a question for the owner: that is not a result to review.
        "turn.completed" if waits_for_answer(st, session_id) => {
            hold(st, run_id, "question_pending").await;
            return;
        }
        // Teammates are still working on what it handed out, or its next message
        // is already in line: the turn that follows ends the run. The time limit bounds the wait.
        "turn.completed" if work_still_out(st, session_id) => return,
        // A retry or the end of a usage limit continues it; `paused` hears when nothing will.
        "turn.error" if crate::delegations::retry_scheduled(st, turn).await || st.db.session_state(session_id).ok().flatten().as_deref() == Some("limited") => return,
        _ => {}
    }
    let (state, code) = match outcome {
        "turn.completed" => ("awaiting_review", None),
        "turn.cancelled" => ("cancelled", Some("cancelled")),
        _ => ("failed", Some("provider_error")),
    };
    let decision = (state == "awaiting_review").then(|| turn_ended(run_id));
    if let Ok((task, run)) = st.db.task_run_finish(run_id, state, code, decision.as_ref()) {
        emit_outcome(st, &task, &run).await;
    }
    // This turn freed a slot: move the next queued task on.
    advance_queue(st).await;
}

/// An approval or question is waiting on a task run: the board says `needs_you`
/// rather than looking busy forever.
pub async fn permission_pending(st: &AppState, session_id: &str) {
    let Ok(session) = st.db.session_detail(session_id) else { return };
    if session["link"]["kind"] != "task" {
        return;
    }
    let Ok(Some(run)) = st.db.task_run_for_session(session_id) else { return };
    if run["state"] != "running" {
        return;
    }
    if let Ok((task, run)) = st.db.task_run_finish(run["id"].as_str().unwrap_or(""), "needs_you", Some("permission_pending"), None) {
        emit_task(st, &task).await;
        emit_run(st, &run).await;
    }
}

/// Marks a run as waiting, with the reason the board shows, and frees its slot.
async fn hold(st: &AppState, run_id: &str, code: &str) {
    if let Ok((task, run)) = st.db.task_run_finish(run_id, "needs_you", Some(code), None) {
        emit_task(st, &task).await;
        emit_run(st, &run).await;
        advance_queue(st).await;
    }
}

/// Whether something already under way will start this conversation's next turn.
fn work_still_out(st: &AppState, session_id: &str) -> bool {
    st.db.queue_has_queued(session_id).unwrap_or(false)
        || st.db.delegation_list_for_origin(session_id).unwrap_or_default().iter().any(|row| matches!(row["status"].as_str(), Some("queued" | "running")))
}

/// A turn is starting in this conversation. When it belongs to a task that was
/// waiting, ready for review or cut off by a restart, the task is working again,
/// so its result is not lost and the board does not call it finished.
pub async fn turn_started(st: &AppState, session_id: &str) {
    let Ok(Some(run_id)) = st.db.task_run_waiting_for_session(session_id) else { return };
    if let Ok(Some((task, run))) = st.db.task_run_resume(&run_id) {
        emit_task(st, &task).await;
        emit_run(st, &run).await;
    }
}

/// A usage limit or a dropped retry ended this conversation's turn outside the
/// ordinary turn-end path. `usage_limit` goes on by itself; `limit_stopped` and
/// `gave_up` wait for the owner; `retry_cancelled` is a failed attempt.
pub async fn paused(st: &AppState, session_id: &str, code: &str) {
    let Ok(Some(run)) = st.db.task_run_for_session(session_id) else { return };
    let run_id = run["id"].as_str().unwrap_or("");
    let stopped = run["cancelRequestedAt"].is_string();
    if !stopped && code != "retry_cancelled" { return hold(st, run_id, code).await; }
    let (state, code) = if stopped { ("cancelled", "cancelled") } else { ("failed", "provider_error") };
    if let Ok((task, run)) = st.db.task_run_finish(run_id, state, Some(code), None) {
        emit_outcome(st, &task, &run).await;
        advance_queue(st).await;
    }
}

/// Stops a task's conversation for good: its turn, a retry in line and the
/// automatic start after a usage limit. Says whether a turn was live, because
/// only then a turn end follows.
async fn stand_down(st: &AppState, session_id: &str) -> bool {
    let turn_live = st.active_turns.lock().await.contains_key(session_id);
    let _ = Box::pin(crate::dispatch(st, "session.cancel", json!({"sessionId": session_id}))).await;
    if !turn_live {
        let _ = st.db.watchdog_clear_pending(session_id);
        if st.db.session_state(session_id).ok().flatten().as_deref() == Some("limited") {
            let _ = st.db.session_limit_auto_resume(session_id, false);
            if let Ok(summary) = st.db.session_event_summary(session_id) { st.emit("session.changed", summary).await; }
        }
    }
    turn_live
}

/// Whether the conversation has a card the work itself waits for. An offer to merge what it
/// did is not one: that comes with the result.
fn waits_for_answer(st: &AppState, session_id: &str) -> bool {
    let cards = st.db.permissions_pending(session_id).unwrap_or_default();
    if cards.is_empty() { return false; }
    let offers: Vec<Value> = st.db.proposals_pending().unwrap_or_default().into_iter().filter(|row| row["kind"] == "merge").map(|row| row["id"].clone()).collect();
    cards.iter().any(|card| !offers.contains(&card["id"]))
}

/// The conversations of a task's earlier attempts, newest first.
fn earlier_sessions(st: &AppState, task_id: &str, run_id: &str) -> Vec<String> {
    st.db.task_runs_list(task_id).unwrap_or_default().iter().rev()
        .filter(|run| run["id"] != run_id)
        .filter_map(|run| run["sessionId"].as_str().map(str::to_owned)).collect()
}

/// What the attempt before this one left behind, for the next one to build on:
/// how it ended, the owner's own note and its last reply.
fn last_attempt(st: &AppState, task_id: &str, attempt: i64) -> Option<String> {
    const REPLY_CHARS: usize = 4_000;
    let runs = st.db.task_runs_list(task_id).ok()?;
    let before = runs.iter().rev().find(|run| run["attempt"].as_i64().is_some_and(|number| number < attempt) && run["sessionId"].is_string())?;
    let who = before["assigneeAgentName"].as_str().filter(|name| !name.is_empty()).unwrap_or("Another employee");
    let how = match (before["state"].as_str(), before["errorCode"].as_str()) {
        (_, Some("timeout")) => "ran out of time",
        (Some("cancelled"), Some("superseded")) => "was still waiting when this one was started",
        (Some("cancelled"), _) => "was stopped",
        (Some("failed"), Some(_)) => "failed",
        (Some("ambiguous"), _) => "was cut off when Retinue closed",
        _ if before["decision"]["reviewer"] == "owner" => "was not accepted",
        _ => "has ended",
    };
    let mut text = format!("This is attempt {attempt}. The attempt before it, by {who}, {how}. Check what it left behind before you start again.");
    if before["decision"]["reviewer"] == "owner" {
        if let Some(note) = before["decision"]["summary"].as_str().filter(|note| !note.is_empty()) { text.push_str(&format!("\n\nThe owner's note on it:\n{note}")); }
    }
    if let Some(reply) = st.db.last_reply(before["sessionId"].as_str()?).ok().flatten().filter(|reply| !reply.trim().is_empty()) {
        let cut: String = reply.trim().chars().take(REPLY_CHARS).collect();
        let more = if reply.trim().chars().count() > REPLY_CHARS { "\n[cut here]" } else { "" };
        text.push_str(&format!("\n\nIts last reply:\n{cut}{more}"));
    }
    Some(text)
}

/// The approval was answered: the run continues until its turn ends.
pub async fn permission_resolved(st: &AppState, session_id: &str) {
    let Ok(session) = st.db.session_detail(session_id) else { return };
    if session["link"]["kind"] != "task" {
        return;
    }
    let Ok(Some(run)) = st.db.task_run_for_session(session_id) else { return };
    if run["state"] != "needs_you" || waits_for_answer(st, session_id) {
        return;
    }
    if !st.active_turns.lock().await.contains_key(session_id) {
        // No turn to carry on. An answer in line starts one, which resumes the
        // run; a question that ran out leaves what the turn wrote, to review.
        if run["errorCode"] == "question_pending" && !st.db.queue_has_queued(session_id).unwrap_or(false) {
            if let Ok((task, run)) = st.db.task_run_finish(run["id"].as_str().unwrap_or(""), "awaiting_review", None, Some(&turn_ended(run["id"].as_str().unwrap_or("")))) {
                emit_outcome(st, &task, &run).await;
            }
        }
        return;
    }
    if let Ok(Some((task, run))) = st.db.task_run_resume(run["id"].as_str().unwrap_or("")) {
        emit_task(st, &task).await;
        emit_run(st, &run).await;
    }
}

/// The images the owner sent in a conversation, in the order sent, as `{path,name}`.
fn conversation_images(st: &AppState, session_id: &str) -> Vec<Value> {
    let Ok(detail) = st.db.session_detail(session_id) else { return Vec::new() };
    detail["messages"].as_array().into_iter().flatten().filter(|message| message["role"] == "user")
        .flat_map(|message| message["attachments"].as_array().cloned().unwrap_or_default())
        .filter(|image| image["path"].as_str().is_some_and(|path| !path.is_empty()))
        .map(|image| json!({"path": image["path"], "name": image["name"]}))
        .collect()
}

/// Which of the conversation's images the Manager asked to attach: a list of 1-based numbers or `all`.
fn pick_images(st: &AppState, session_id: &str, wanted: &Value) -> Result<Vec<Value>, String> {
    let all = conversation_images(st, session_id);
    match wanted {
        Value::Null => Ok(Vec::new()),
        Value::String(word) if word == "all" => Ok(all.into_iter().take(MAX_TASK_IMAGES).collect()),
        Value::Array(numbers) => numbers.iter().map(|number| {
            let index = number.as_u64().filter(|index| *index >= 1).ok_or("images must be image numbers (1 is the first image the user sent) or all.")? as usize;
            all.get(index - 1).cloned().ok_or_else(|| format!("Image {index} is not in this conversation; the user sent {} image(s).", all.len()))
        }).collect(),
        _ => Err("images must be image numbers (1 is the first image the user sent) or all.".into()),
    }
}

/// MCP `create_task`: the Manager may only file an unassigned draft. It cannot
/// assign, dispatch, schedule or widen the scope it was given. It may attach images the owner
/// sent in the same conversation, by their number.
pub async fn manager_create(st: &AppState, origin_session: &str, args: &Value) -> Result<String, String> {
    if !args.is_object() {
        return Err("Task details must be an object.".into());
    }
    let mut input = args.clone();
    let wanted = input["images"].clone();
    if input["supervisionPolicy"].as_str().is_some_and(|policy| policy != REPORT_ONLY) {
        return Err("Only report-only task supervision is available yet.".into());
    }
    input["originSessionId"] = json!(origin_session);
    // Draft fields only: anything about assignees or scheduling is ignored.
    if let Some(object) = input.as_object_mut() {
        object.remove("assigneeAgentId");
        object.remove("agentId");
        object.remove("queuePosition");
        object.remove("schedule");
        object.remove("scheduleId");
        object.remove("scheduleAgentId");
        object.remove("attachments");
        object.remove("images");
        object.remove("unattended");
        object.remove("assignedBy");
    }
    // The CEO creates the draft; the caller's own identity is what custody
    // records (14 December 2026).
    input["assignedBy"] = json!(current_caller().key());
    let picked = pick_images(st, origin_session, &wanted)?;
    let mut created = Vec::new();
    if !picked.is_empty() {
        input["attachments"] = Value::Array(picked);
        created = adopt_images(st, &mut input, None).map_err(|error| error.1.message)?;
    }
    let task = match st.db.task_create(&input) {
        Ok(task) => task,
        Err(error) => { for path in created { let _ = std::fs::remove_file(path); } return Err(error.to_string()); }
    };
    emit_task(st, &task).await;
    Ok(format!(
        "Created unassigned task \"{}\" ({}){}. It will not run until the owner drops it on a bot in the task board.",
        task["title"].as_str().unwrap_or("Task"),
        task["id"].as_str().unwrap_or("unknown"),
        match task["images"].as_array().map(Vec::len).unwrap_or(0) { 0 => String::new(), count => format!(" with {count} image(s)") }
    ))
}
