//! Accounts known to have used up their allowance (25 December 2026, R1-05).
//!
//! Once a provider has refused a turn and said when it opens again, a queued task on the
//! same provider, account and model would only start, be refused and wait there. The board
//! holds it instead, and says why and until when.
//!
//! Only what the provider itself said holds a task. A limit with no reset time, another
//! model, another account and a reading Retinue took a while ago say nothing for certain,
//! so those tasks start as before. Kept in memory: after a restart the first one finds out.

use crate::AppState;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Mutex};

/// How old a usage reading may be and still be believed: three polls.
const READING_AGE_SECS: i64 = 15 * 60;

#[derive(Default)]
pub struct SpentAccounts {
    until: Mutex<HashMap<Allowance, DateTime<Utc>>>,
    /// The hold each queued task was last announced with, by task id.
    announced: Mutex<HashMap<String, String>>,
}

/// What one limit covers. Some limits are for one model only, so the model is part of it;
/// `None` is the provider's own default.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Allowance { provider: String, account: String, model: Option<String> }

/// The allowance a conversation spends from.
fn of_session(st: &AppState, session_id: &str) -> Option<Allowance> {
    let session = st.db.session_detail(session_id).ok()?;
    let model = crate::exec_options_for_session(st, &session).ok()?.model;
    Some(Allowance { provider: session["provider"].as_str()?.to_owned(), account: crate::retry::session_account(st, session_id), model })
}

/// A provider refused this conversation's turn and said when it opens again.
pub(crate) fn note_limited(st: &AppState, session_id: &str, until: DateTime<Utc>) {
    let Some(allowance) = of_session(st, session_id) else { return };
    let Ok(mut known) = st.spent.until.lock() else { return };
    known.retain(|_, until| *until > Utc::now());
    known.insert(allowance, until);
}

/// A turn of this conversation finished, so its allowance is not used up (any more).
pub(crate) fn note_working(st: &AppState, session_id: &str) {
    if st.spent.until.lock().is_ok_and(|known| known.is_empty()) { return; }
    let Some(allowance) = of_session(st, session_id) else { return };
    if let Ok(mut known) = st.spent.until.lock() { known.remove(&allowance); }
}

/// The owner spent a reset credit or signed in again, so nothing is known about this account now.
pub(crate) fn forget(st: &AppState, provider: &str, account: &str) {
    if let Ok(mut known) = st.spent.until.lock() { known.retain(|allowance, _| allowance.provider != provider || allowance.account != account); }
}

/// Until when a task for this employee has to wait, when that is known.
pub(crate) fn held_until(st: &AppState, agent_id: &str) -> Option<DateTime<Utc>> {
    let agent = st.db.agent_get(agent_id).ok()?;
    let allowance = Allowance {
        provider: crate::team::agent_provider(st, &agent, None),
        account: agent["accountId"].as_str().unwrap_or("").to_owned(),
        model: agent["model"].as_str().map(str::to_owned),
    };
    let now = Utc::now();
    let refused = st.spent.until.lock().ok().and_then(|known| known.get(&allowance).copied()).filter(|until| *until > now);
    refused.or_else(|| read_as_spent(st, &allowance, now))
}

/// A recent reading in which the provider says that ordinary use has ended (Codex does).
/// A full window alone is not enough: some accounts go on with paid extra usage.
fn read_as_spent(st: &AppState, allowance: &Allowance, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let reading = st.db.quota_snapshots().ok()?.into_iter()
        .find(|row| row["provider"] == allowance.provider && row["accountId"].as_str().unwrap_or("") == allowance.account)?;
    let read_at = DateTime::parse_from_rfc3339(reading["fetchedAt"].as_str()?).ok()?.to_utc();
    if reading["snapshot"]["ordinaryUsageAllowed"] != false || now - read_at > Duration::seconds(READING_AGE_SECS) { return None; }
    crate::retry::blocked_reset(Some(reading), now)
}

/// A task as the window sees it: one that waits for a usage limit says so. Both fields are
/// absent from every other task.
pub(crate) fn with_hold(st: &AppState, mut task: Value) -> Value {
    if task["state"] != "queued" { return task; }
    if let Some(until) = task["assigneeAgentId"].as_str().and_then(|agent| held_until(st, agent)) {
        task["heldReason"] = json!("usage_limit");
        task["heldUntil"] = json!(until.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    }
    task
}

/// Whether this queued task's hold began, moved or ended since it was last announced.
pub(crate) fn hold_changed(st: &AppState, task: &Value) -> bool {
    let (Some(id), Ok(mut announced)) = (task["id"].as_str(), st.spent.announced.lock()) else { return false };
    let now = task["heldUntil"].as_str().map(str::to_owned);
    let before = match &now { Some(until) => announced.insert(id.to_owned(), until.clone()), None => announced.remove(id) };
    before != now
}

/// Forgets the holds of tasks that left the queue.
pub(crate) fn keep_queued(st: &AppState, queued: &[Value]) {
    if let Ok(mut announced) = st.spent.announced.lock() { announced.retain(|id, _| queued.iter().any(|task| task["id"] == id.as_str())); }
}
