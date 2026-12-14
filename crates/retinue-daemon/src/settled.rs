//! Settled conversations (owner, 14 December 2026, after T3 Code).
//!
//! Before this, the window kept a conversation's Settled choice in its own
//! localStorage: `settled` or `active`, never while a conversation was
//! working, waiting for the owner or failed, and automatic after seven days
//! without activity. The choice now lives in the daemon (the `settle_choice`
//! and `settled_at` session columns), one function here is the rule the window
//! can rely on, and a sweep may delete a conversation that has been settled
//! for long enough — off unless the owner turns it on.
//!
//! A deletion goes through `session.delete` itself, so the worktree and files
//! follow exactly the rules that action already has; this module never removes
//! a conversation on its own.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};

/// T3 Code settles a thread after seven days without activity; so does
/// Retinue. The same number the window's `settledStore.ts` used.
pub(crate) const AUTO_SETTLE_AFTER_SECS: i64 = 7 * 24 * 60 * 60;
/// States in which a conversation must stay in sight, whatever was chosen.
const BUSY: [&str; 4] = ["starting", "working", "cancelling", "waiting_permission"];
/// A stop with an error is never settled: the owner has to see it.
const NEVER_SETTLED: [&str; 2] = ["error", "failed"];

fn parse_time(value: &Value) -> Option<DateTime<Utc>> {
    value.as_str().and_then(|raw| DateTime::parse_from_rfc3339(raw).ok()).map(|at| at.with_timezone(&Utc))
}

/// A conversation's last real activity: the newest user or assistant message,
/// else when it was made, else when it last changed. The same order the
/// window's `activityAt` uses.
fn activity_at(session: &Value) -> Option<DateTime<Utc>> {
    parse_time(&session["lastMessageAt"]).or_else(|| parse_time(&session["createdAt"])).or_else(|| parse_time(&session["updatedAt"]))
}

fn blocked(session: &Value) -> bool {
    let state = session["state"].as_str().unwrap_or("").to_ascii_lowercase();
    BUSY.contains(&state.as_str()) || NEVER_SETTLED.contains(&state.as_str())
}

/// The window's whole rule, in one place: a conversation is never settled while
/// it is working, waiting for the owner or failed; a stored `settled` choice
/// settles it as soon as it is quiet; a stored `active` choice keeps it out;
/// with no choice it settles itself after seven days without activity.
pub(crate) fn is_settled(session: &Value, now: DateTime<Utc>) -> bool {
    if blocked(session) { return false; }
    match session["settleChoice"].as_str() {
        Some("settled") => true,
        Some("active") => false,
        _ => activity_at(session).is_some_and(|at| now - at > Duration::seconds(AUTO_SETTLE_AFTER_SECS)),
    }
}

/// Adds the computed `settled` boolean to a list row, brief or snapshot row.
/// The stored `settleChoice`/`settledAt` travel beside it; only this value
/// moves with the clock, which is why every read computes it anew.
pub(crate) fn apply(session: &mut Value, now: DateTime<Utc>) {
    let settled = is_settled(session, now);
    session["settled"] = json!(settled);
}

/// Since when the conversation has been settled, or `None` when it is not
/// settled now. A stored `settled` choice uses `settledAt` (and falls back to
/// its last change rather than guessing a date); the automatic rule uses
/// activity plus seven days. The auto-delete sweep measures from here, and it
/// never deletes without a time it can prove.
pub(crate) fn settled_since(session: &Value, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if !is_settled(session, now) { return None; }
    match session["settleChoice"].as_str() {
        Some("settled") => parse_time(&session["settledAt"]).or_else(|| parse_time(&session["updatedAt"])),
        _ => activity_at(session).map(|at| at + Duration::seconds(AUTO_SETTLE_AFTER_SECS)),
    }
}

fn now_stamp(now: DateTime<Utc>) -> String {
    now.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

/// `session.settle {ids, choice}` and `session.settle.import {choices}`.
pub(crate) async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "session.settle" => settle(st, p).await,
        "session.settle.import" => import(st, p).await,
        _ => Err(derr("not_found", "unknown settle method", StatusCode::NOT_FOUND)),
    }
}

/// One choice for one or many conversations, at most 500 at a time. The reply
/// carries each updated brief; a brief the row no longer holds is skipped, so
/// a bulk selection that lost a conversation does not fail as a whole.
async fn settle(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let raw_ids = p["ids"].as_array().filter(|ids| ids.iter().all(Value::is_string)).ok_or_else(|| invalid("ids must be an array of conversation ids"))?;
    let mut ids: Vec<String> = Vec::new();
    for id in raw_ids.iter().filter_map(Value::as_str).filter(|id| !id.is_empty()) {
        if !ids.iter().any(|seen| seen == id) { ids.push(id.to_owned()); }
    }
    if ids.is_empty() || ids.len() > 500 { return Err(invalid("ids must hold between 1 and 500 conversation ids")); }
    let choice = match p.get("choice") {
        Some(Value::Null) => None,
        Some(Value::String(choice)) if matches!(choice.as_str(), "settled" | "active") => Some(choice.as_str()),
        _ => return Err(invalid("choice must be settled, active or null")),
    };
    let now = Utc::now();
    let changed = st.db.session_settle(&ids, choice, &now_stamp(now)).map_err(internal)?;
    let mut sessions = Vec::with_capacity(changed.len());
    for id in &changed {
        let Ok(mut brief) = st.db.session_brief(id) else { continue };
        apply(&mut brief, now);
        announce(st, id, now).await;
        sessions.push(brief);
    }
    Ok(json!({"sessions": sessions, "skipped": ids.len().saturating_sub(changed.len())}))
}

/// The window's one-time move of its localStorage choices. Only a conversation
/// with no daemon choice takes one, so a later choice is never overwritten and
/// running the import twice changes nothing. Unknown conversations are skipped.
async fn import(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let choices = p["choices"].as_object().ok_or_else(|| invalid("choices must map conversation ids to settled or active"))?;
    if choices.len() > 5_000 { return Err(invalid("choices holds at most 5000 conversations")); }
    for (id, choice) in choices {
        if id.is_empty() || !choice.as_str().is_some_and(|choice| matches!(choice, "settled" | "active")) {
            return Err(invalid("choices must map conversation ids to settled or active"));
        }
    }
    let now = Utc::now();
    let changed = st.db.session_settle_import(&Value::Object(choices.clone()), &now_stamp(now)).map_err(internal)?;
    for id in &changed {
        announce(st, id, now).await;
    }
    Ok(json!({"imported": changed.len(), "skipped": choices.len().saturating_sub(changed.len()), "sessionIds": changed}))
}

/// One `session.changed` event with the fresh summary and the computed value.
async fn announce(st: &AppState, id: &str, now: DateTime<Utc>) {
    if let Ok(mut summary) = st.db.session_event_summary(id) {
        apply(&mut summary, now);
        st.emit("session.changed", summary).await;
    }
}

fn internal(error: retinue_storage::StorageError) -> DispatchError {
    derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
}

/// `settled.autoDelete.enabled` (off by default) and `afterHours` (168 hours,
/// 1 to 8760). The defaults are read on every sweep, so turning the switch on
/// takes effect without a restart.
fn auto_delete_settings(st: &AppState) -> (bool, i64) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    let enabled = settings["settled.autoDelete.enabled"].as_bool().unwrap_or(false);
    let hours = settings["settled.autoDelete.afterHours"].as_u64().map(|hours| hours as i64).unwrap_or(168).clamp(1, 8_760);
    (enabled, hours)
}

/// One sweep of the automatic deletion. A settled conversation older than the
/// configured age goes through `session.delete` itself (its worktree and files
/// follow the existing rules), never one that is busy, waiting, failed, or the
/// CEO's own channel conversation, and one content-free activity line records
/// the count. The cutoff is `>` the configured hours, as the setting says.
pub(crate) async fn auto_delete_tick(st: &AppState, now: DateTime<Utc>) {
    let (enabled, hours) = auto_delete_settings(st);
    if !enabled { return; }
    let Ok(sessions) = st.db.session_list(false) else { return };
    let channels = st.db.channel_session_ids().unwrap_or_default();
    let mut deleted = 0u32;
    for session in sessions {
        let Some(id) = session["id"].as_str().filter(|id| !id.is_empty()) else { continue };
        if channels.iter().any(|channel| channel == id) { continue; }
        let Some(since) = settled_since(&session, now) else { continue };
        if (now - since).num_seconds() <= hours * 3_600 { continue; }
        // The same path the window's delete uses, including the provider
        // shutdown, the copied images and the `session.deleted` event.
        if crate::dispatch(st, "session.delete", json!({"sessionId": id})).await.is_ok() { deleted += 1; }
    }
    if deleted > 0 {
        let noun = if deleted == 1 { "conversation" } else { "conversations" };
        crate::remote::audit(st, None, "cleanup", &format!("Deleted {deleted} settled {noun} after {hours} hours.")).await;
    }
}

/// Hourly, with the first pass at start (the daemon spawns it after the ready
/// line). A busy daemon that misses a tick runs the next one late, never twice.
pub async fn auto_delete_loop(st: AppState) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(3_600));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => auto_delete_tick(&st, Utc::now()).await,
            _ = st.stopping.notified() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch;

    fn row(state: &str, choice: Option<&str>, settled_at: Option<&str>, last_message_at: Option<&str>, now: DateTime<Utc>) -> Value {
        let mut row = json!({"id":"s","state":state,"settleChoice":choice,"settledAt":settled_at,"lastMessageAt":last_message_at,"createdAt":(now - Duration::days(30)).to_rfc3339(),"updatedAt":(now - Duration::days(30)).to_rfc3339()});
        if last_message_at.is_none() { row.as_object_mut().unwrap().remove("lastMessageAt"); }
        row
    }

    #[test]
    fn the_rule_never_settles_work_a_wait_or_a_failure() {
        let now = Utc::now();
        let old = now - Duration::days(8);
        for state in ["starting", "working", "cancelling", "waiting_permission", "error", "failed"] {
            let session = row(state, Some("settled"), Some(&old.to_rfc3339()), Some(&old.to_rfc3339()), now);
            assert!(!is_settled(&session, now), "{state} must stay in sight");
        }
        assert!(is_settled(&row("idle", Some("settled"), Some(&now.to_rfc3339()), None, now), now), "a settled choice shows as soon as the conversation is quiet");
        assert!(!is_settled(&row("idle", Some("active"), None, Some(&old.to_rfc3339()), now), now), "Keep active stops the automatic rule");
        assert!(is_settled(&row("idle", None, None, Some(&old.to_rfc3339()), now), now), "seven days without activity settles on its own");
        assert!(!is_settled(&row("idle", None, None, Some(&now.to_rfc3339()), now), now), "a recent conversation stays active");
        let no_time = json!({"id":"s","state":"idle","settleChoice":null,"settledAt":null});
        assert!(!is_settled(&no_time, now), "no timestamp is no proof of idleness");
    }

    #[test]
    fn the_delete_clock_starts_at_the_choice_or_the_seventh_day() {
        let now = Utc::now();
        let settled_at = now - Duration::days(9);
        let session = row("idle", Some("settled"), Some(&settled_at.to_rfc3339()), Some(&(now - Duration::days(20)).to_rfc3339()), now);
        assert_eq!(settled_since(&session, now).unwrap(), settled_at);
        let auto = row("idle", None, None, Some(&(now - Duration::days(9)).to_rfc3339()), now);
        assert_eq!((now - settled_since(&auto, now).unwrap()).num_days(), 2, "settled seven days after the last activity");
        assert!(settled_since(&row("working", Some("settled"), Some(&settled_at.to_rfc3339()), None, now), now).is_none(), "a running conversation has no delete clock");
    }

    #[tokio::test]
    async fn settle_choices_are_stored_emitted_and_read_by_the_window() {
        let (st, mut events) = crate::phase2a_tests::state();
        st.db.create_session("settle-a", "rt-test", "codex", ".", "A").unwrap();
        st.db.create_session("settle-b", "rt-test", "codex", ".", "B").unwrap();
        st.db.update_session_state("settle-a", "idle").unwrap();
        st.db.update_session_state("settle-b", "idle").unwrap();
        let result = dispatch(&st, "session.settle", json!({"ids":["settle-a","settle-b","missing"],"choice":"settled"})).await.unwrap();
        assert_eq!(result["sessions"].as_array().unwrap().len(), 2);
        assert_eq!(result["skipped"], 1);
        assert!(result["sessions"][0]["settledAt"].as_str().is_some());
        assert_eq!(result["sessions"][0]["settleChoice"], "settled");
        assert_eq!(result["sessions"][0]["settled"], true);
        let event = loop {
            let event = events.recv().await.unwrap();
            if event.event_type == "session.changed" { break event; }
        };
        assert!(event.payload["settledAt"].as_str().is_some(), "the event carries the stored fields: {}", event.payload);
        assert_eq!(event.payload["settled"], true);
        // Keep active clears the moment but keeps the choice.
        let active = dispatch(&st, "session.settle", json!({"ids":["settle-a"],"choice":"active"})).await.unwrap();
        assert_eq!(active["sessions"][0]["settleChoice"], "active");
        assert!(active["sessions"][0]["settledAt"].is_null());
        assert_eq!(active["sessions"][0]["settled"], false);
        // Null clears the choice.
        let cleared = dispatch(&st, "session.settle", json!({"ids":["settle-a"],"choice":null})).await.unwrap();
        assert!(cleared["sessions"][0]["settleChoice"].is_null());
        // A bad shape is refused before anything changes.
        assert_eq!(dispatch(&st, "session.settle", json!({"ids":[],"choice":"settled"})).await.unwrap_err().1.code, "invalid_argument");
        assert_eq!(dispatch(&st, "session.settle", json!({"ids":["settle-a"],"choice":"maybe"})).await.unwrap_err().1.code, "invalid_argument");
        assert_eq!(dispatch(&st, "session.settle", json!({"ids":["settle-a"]})).await.unwrap_err().1.code, "invalid_argument");
        let many = (0..501).map(|index| format!("s{index}")).collect::<Vec<_>>();
        assert_eq!(dispatch(&st, "session.settle", json!({"ids":many,"choice":"settled"})).await.unwrap_err().1.code, "invalid_argument");
    }

    #[tokio::test]
    async fn the_import_fills_only_blank_choices_and_is_safe_to_repeat() {
        let (st, _) = crate::phase2a_tests::state();
        for id in ["import-a", "import-b"] { st.db.create_session(id, "rt-test", "codex", ".", "I").unwrap(); st.db.update_session_state(id, "idle").unwrap(); }
        st.db.session_settle(&["import-b".to_owned()], Some("active"), "2026-01-01T00:00:00.000Z").unwrap();
        let first = dispatch(&st, "session.settle.import", json!({"choices":{"import-a":"settled","import-b":"settled","gone":"settled"}})).await.unwrap();
        assert_eq!(first["imported"], 1);
        assert_eq!(first["skipped"], 2);
        assert_eq!(st.db.session_brief("import-b").unwrap()["settleChoice"], "active", "a newer daemon choice wins");
        let again = dispatch(&st, "session.settle.import", json!({"choices":{"import-a":"settled"}})).await.unwrap();
        assert_eq!(again["imported"], 0);
        assert_eq!(dispatch(&st, "session.settle.import", json!({"choices":{"import-a":"maybe"}})).await.unwrap_err().1.code, "invalid_argument");
    }

    #[tokio::test]
    async fn auto_delete_removes_only_old_settled_conversations_and_never_a_channel() {
        let (st, _) = crate::phase2a_tests::state();
        let old = "2020-01-01T00:00:00.000Z";
        for id in ["settle-old", "settle-keep", "settle-busy", "settle-channel"] {
            st.db.create_session(id, "rt-test", "codex", ".", "S").unwrap();
        }
        for id in ["settle-old", "settle-keep", "settle-busy", "settle-channel"] { st.db.update_session_state(id, "idle").unwrap(); }
        st.db.session_settle(&["settle-old".to_owned(), "settle-busy".to_owned(), "settle-channel".to_owned()], Some("settled"), old).unwrap();
        st.db.update_session_state("settle-busy", "working").unwrap();
        st.db.channel_put("telegram", &json!({"status":"connected","sessionId":"settle-channel","updatedAt":"2020-01-01T00:00:00.000Z"})).unwrap();
        st.db.set_setting("settled.autoDelete.enabled", &json!(true)).unwrap();
        st.db.set_setting("settled.autoDelete.afterHours", &json!(168)).unwrap();
        // `settle-keep` is settled only now, so it is inside the window.
        st.db.session_settle(&["settle-keep".to_owned()], Some("settled"), &Utc::now().to_rfc3339()).unwrap();
        auto_delete_tick(&st, Utc::now()).await;
        assert!(!st.db.session_exists("settle-old").unwrap(), "an old settled conversation is deleted");
        assert!(st.db.session_exists("settle-keep").unwrap(), "a newly settled one stays");
        assert!(st.db.session_exists("settle-busy").unwrap(), "a working conversation is never deleted");
        assert!(st.db.session_exists("settle-channel").unwrap(), "the CEO's channel conversation is never deleted");
        let activity = st.db.remote_activity_list(10).unwrap();
        assert!(activity.iter().any(|entry| entry["summary"].as_str().is_some_and(|line| line.contains("Deleted 1 settled conversation after 168 hours"))), "one content-free line with the count: {activity:?}");
        // Off by default: a tick with the switch off deletes nothing.
        st.db.set_setting("settled.autoDelete.enabled", &json!(false)).unwrap();
        auto_delete_tick(&st, Utc::now()).await;
        assert!(st.db.session_exists("settle-keep").unwrap());
    }

    #[test]
    fn the_settle_methods_have_their_remote_tiers_rows() {
        let settle = crate::remote::policy::rule_for("session.settle").expect("session.settle has a tiers.json row");
        assert_eq!(settle.class, crate::remote::policy::MethodClass::Chat);
        assert_eq!(settle.min_tier, Some(crate::remote::policy::Tier::Chat));
        let import = crate::remote::policy::rule_for("session.settle.import").expect("session.settle.import has a tiers.json row");
        assert_eq!(import.class, crate::remote::policy::MethodClass::Never);
        assert_eq!(import.min_tier, None);
    }
}
