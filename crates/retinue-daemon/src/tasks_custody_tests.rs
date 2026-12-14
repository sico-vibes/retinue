//! Task custody (14 December 2026, `employee-ades.md` idea 10): the owner, the
//! CEO, or the actor that assigned a task may cancel or move it; a bot that
//! received it may report it blocked or done, never cancel it. One test per
//! caller: the owner's window, the CEO, the assigning bot, another bot, and (in
//! `external_tests.rs`) an outside agent through `retinue_call`.

use crate::router::{with_caller, DispatchCaller};
use crate::phase2a_tests::state;
use crate::AppState;
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;

type Called = Result<Value, crate::DispatchError>;

fn call<'a>(st: &'a AppState, method: &'a str, params: Value) -> Pin<Box<dyn Future<Output = Called> + 'a>> {
    Box::pin(crate::dispatch(st, method, params))
}

fn call_as<'a>(st: &'a AppState, caller: DispatchCaller, method: &'a str, params: Value) -> Pin<Box<dyn Future<Output = Called> + 'a>> {
    Box::pin(with_caller(caller, crate::dispatch(st, method, params)))
}

fn bot(id: &str) -> DispatchCaller {
    DispatchCaller::Agent { agent_id: id.to_owned(), manager: false }
}

fn ceo(id: &str) -> DispatchCaller {
    DispatchCaller::Agent { agent_id: id.to_owned(), manager: true }
}

async fn two_bots_and_a_ceo() -> (AppState, String, String, String) {
    let (st, _) = state();
    let (a, _) = st.db.agent_create(&json!({"name":"Assigner","runtimeId":"rt-test"})).unwrap();
    let (b, _) = st.db.agent_create(&json!({"name":"Receiver","runtimeId":"rt-test"})).unwrap();
    let (m, _) = st.db.agent_create(&json!({"name":"Lead","runtimeId":"rt-test","systemRole":"manager"})).unwrap();
    // A pause queues every drop, so a task is queued without a provider session.
    call(&st, "settings.set", json!({"key": "task.globalPaused", "value": true})).await.unwrap();
    (st, a["id"].as_str().unwrap().to_owned(), b["id"].as_str().unwrap().to_owned(), m["id"].as_str().unwrap().to_owned())
}

fn task_fields(title: &str) -> Value {
    json!({"title": title, "brief": "Do the thing", "doneGoal": "It is done", "reportBack": "What changed"})
}

/// Create a task under `caller` and drop it on `assignee` under the same caller.
/// Returns the task after the drop (queued under the queue pause).
async fn assigned_by(st: &AppState, caller: DispatchCaller, assignee: &str, key: &str, title: &str) -> Value {
    let created = call_as(st, caller.clone(), "task.create", task_fields(title)).await.unwrap()["task"].clone();
    let task = call_as(st, caller, "task.dispatch", json!({
        "taskId": created["id"], "assigneeAgentId": assignee, "expectedVersion": created["version"], "idempotencyKey": key,
    })).await.unwrap()["task"].clone();
    task
}

#[tokio::test]
async fn the_owner_can_cancel_a_task_an_agent_assigned() {
    let (st, a, b, _) = two_bots_and_a_ceo().await;
    let task = assigned_by(&st, bot(&a), &b, "owner-cancel", "Owner cancels").await;
    assert_eq!(task["assignedBy"], format!("agent:{a}"), "the assigning bot is recorded");
    let cancelled = call(&st, "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap();
    assert_eq!(cancelled["task"]["state"], "cancelled");
}

#[tokio::test]
async fn the_ceo_can_cancel_a_task_a_teammate_assigned() {
    let (st, a, b, m) = two_bots_and_a_ceo().await;
    let task = assigned_by(&st, bot(&a), &b, "ceo-cancel", "CEO cancels").await;
    let cancelled = call_as(&st, ceo(&m), "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap();
    assert_eq!(cancelled["task"]["state"], "cancelled");
}

#[tokio::test]
async fn the_assigning_bot_can_cancel_its_own_task() {
    let (st, a, b, _) = two_bots_and_a_ceo().await;
    let task = assigned_by(&st, bot(&a), &b, "assigner-cancel", "Assigner cancels").await;
    let cancelled = call_as(&st, bot(&a), "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap();
    assert_eq!(cancelled["task"]["state"], "cancelled");
}

#[tokio::test]
async fn a_bot_that_received_a_task_from_another_bot_cannot_cancel_or_move_it() {
    let (st, a, b, _) = two_bots_and_a_ceo().await;
    // `b` receives the task from `a`: it can report it blocked or done through
    // its turn, but not cancel it.
    let task = assigned_by(&st, bot(&a), &b, "custody-cancel", "Not yours").await;
    let refused = call_as(&st, bot(&b), "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap_err();
    assert_eq!(refused.1.code, "forbidden");
    assert_eq!(refused.1.message, "Only the CEO or the bot that assigned it can cancel this task; report it blocked instead.");
    let refusal = refused.1.refusal.expect("a custody refusal carries its object");
    assert_eq!(refusal["action"], "task.cancel");
    assert_eq!(refusal["reason"], "custody");
    assert_eq!(refusal["rule"], "tasks.rs (task custody)");
    // Unassigning is moving the task, and follows the same rule.
    let moved = call_as(&st, bot(&b), "task.unassign", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap_err();
    assert_eq!(moved.1.message, "Only the CEO or the bot that assigned it can move this task; report it blocked instead.");
    assert_eq!(moved.1.refusal.unwrap()["reason"], "custody");
    // The assigning bot may still move it.
    let unassigned = call_as(&st, bot(&a), "task.unassign", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap();
    assert_eq!(unassigned["task"]["state"], "unassigned");
}

#[tokio::test]
async fn a_bot_cannot_edit_a_draft_it_did_not_create_but_the_owner_and_the_ceo_can() {
    let (st, a, _b, m) = two_bots_and_a_ceo().await;
    // Created by the owner's window: no bot may rewrite its scope.
    let owned = call(&st, "task.create", task_fields("Owner draft")).await.unwrap()["task"].clone();
    assert_eq!(owned["assignedBy"], "owner");
    let refused = call_as(&st, bot(&a), "task.update", json!({"taskId": owned["id"], "expectedVersion": owned["version"], "title": "Hijacked"})).await.unwrap_err();
    assert_eq!(refused.1.message, "Only the CEO or the bot that assigned it can change this task; report it blocked instead.");
    let edited = call_as(&st, ceo(&m), "task.update", json!({"taskId": owned["id"], "expectedVersion": owned["version"], "title": "Owner draft, renamed"})).await.unwrap();
    assert_eq!(edited["task"]["title"], "Owner draft, renamed");
    // Created by the bot itself: it may edit it; another bot may not.
    let mine = call_as(&st, bot(&a), "task.create", task_fields("My draft")).await.unwrap()["task"].clone();
    assert_eq!(mine["assignedBy"], format!("agent:{a}"));
    let edited = call_as(&st, bot(&a), "task.update", json!({"taskId": mine["id"], "expectedVersion": mine["version"], "title": "My draft, renamed"})).await.unwrap();
    assert_eq!(edited["task"]["title"], "My draft, renamed");
    let (other, _) = st.db.agent_create(&json!({"name":"Other","runtimeId":"rt-test"})).unwrap();
    let refused = call_as(&st, bot(other["id"].as_str().unwrap()), "task.update", json!({"taskId": mine["id"], "expectedVersion": edited["task"]["version"], "title": "Not mine"})).await.unwrap_err();
    assert_eq!(refused.1.refusal.unwrap()["reason"], "custody");
}

#[tokio::test]
async fn reassigning_someone_elses_waiting_task_is_refused() {
    let (st, a, b, m) = two_bots_and_a_ceo().await;
    let task = assigned_by(&st, bot(&a), &b, "reassign-claim", "Reassign me").await;
    let task_id = task["id"].as_str().unwrap().to_owned();
    // Put the queued run in review directly, so a fresh drop is allowed by the
    // state rules and only custody decides.
    let run = st.db.task_run_latest(&task_id).unwrap().unwrap();
    let decision = json!({"status":"awaiting_review","summary":"done?","evidence":[],"at":"2026-12-14T00:00:00Z","reviewer":"pending","round":0});
    let (task, _) = st.db.task_run_finish(run["id"].as_str().unwrap(), "awaiting_review", None, Some(&decision)).unwrap();
    // A third bot cannot take it; the assigner and the CEO can.
    let (c, _) = st.db.agent_create(&json!({"name":"Outsider","runtimeId":"rt-test"})).unwrap();
    let refused = call_as(&st, bot(c["id"].as_str().unwrap()), "task.dispatch", json!({
        "taskId": task_id, "assigneeAgentId": b, "expectedVersion": task["version"], "idempotencyKey": "reassign-other",
    })).await.unwrap_err();
    assert_eq!(refused.1.message, "Only the CEO or the bot that assigned it can reassign this task; report it blocked instead.");
    assert_eq!(refused.1.refusal.unwrap()["action"], "task.dispatch");
    let by_ceo = call_as(&st, ceo(&m), "task.dispatch", json!({
        "taskId": task_id, "assigneeAgentId": b, "expectedVersion": task["version"], "idempotencyKey": "reassign-ceo",
    })).await.unwrap();
    assert_eq!(by_ceo["disposition"], "queued");
}

#[tokio::test]
async fn a_legacy_task_with_no_assigner_belongs_to_the_owner_and_the_ceo() {
    let (st, a, b, m) = two_bots_and_a_ceo().await;
    let created = call(&st, "task.create", task_fields("Legacy")).await.unwrap()["task"].clone();
    let task = call(&st, "task.dispatch", json!({
        "taskId": created["id"], "assigneeAgentId": b, "expectedVersion": created["version"], "idempotencyKey": "legacy",
    })).await.unwrap()["task"].clone();
    // An older row (or one the daemon created without a caller) reads as the
    // owner's: neither bot may cancel it, the CEO may.
    let refused = call_as(&st, bot(&a), "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await;
    assert_eq!(refused.unwrap_err().1.refusal.unwrap()["reason"], "custody");
    let cancelled = call_as(&st, ceo(&m), "task.cancel", json!({"taskId": task["id"], "expectedVersion": task["version"]})).await.unwrap();
    assert_eq!(cancelled["task"]["state"], "cancelled");
}
