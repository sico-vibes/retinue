//! Durable usage-limit recovery, bounded transient retries and restart continuation.
//!
//! Usage limits are a persisted state and resume once at a known future reset
//! by default. Unknown/expired windows wait for the owner. Transient retries
//! use the existing experimental switch and durable queue, with a single
//! decision owner per turn and at most three continuations. No original prompt
//! or recap is copied into recovery metadata or logs.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::HashSet;

/// How many automatic retries one overload chain may schedule.
const OVERLOADED_MAX_ATTEMPTS: u32 = 3;
/// How many automatic retries one rate-limited chain may schedule.
const RATE_LIMITED_MAX_ATTEMPTS: u32 = 2;
/// First overload backoff; each attempt doubles it.
const OVERLOADED_BASE_SECS: i64 = 5;
/// Padding added after the quota reset time.
const RATE_LIMIT_PAD_SECS: i64 = 15;
/// Extra random delay after the quota reset time.
const RATE_LIMIT_JITTER_SECS: i64 = 30;
/// Default and maximum `retry.maxWaitSecs`.
pub const DEFAULT_MAX_WAIT_SECS: i64 = 21_600;
pub const MAX_MAX_WAIT_SECS: i64 = 86_400;
/// A retry overdue by more than this after a restart is dropped.
const RESTART_GRACE_SECS: i64 = 600;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintKind {
    Overloaded,
    RateLimited,
    AuthRequired,
}

impl HintKind {
    fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "overloaded" => Some(Self::Overloaded),
            "rateLimited" => Some(Self::RateLimited),
            "authRequired" => Some(Self::AuthRequired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryKind {
    Overloaded,
    RateLimited,
}

impl RetryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Overloaded => "overloaded",
            Self::RateLimited => "rate_limited",
        }
    }
    fn max_attempts(self) -> u32 {
        match self {
            Self::Overloaded => OVERLOADED_MAX_ATTEMPTS,
            Self::RateLimited => RATE_LIMITED_MAX_ATTEMPTS,
        }
    }
}

/// Machine-readable decline reasons. `as_str` is the stable code stored in
/// `turns.data.retryDecision` and emitted on `turn.retry_declined`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclineReason {
    Disabled,
    NotAcknowledged,
    NoHint,
    AuthRequired,
    UnknownReset,
    TooLong,
    MaxAttempts,
    Superseded,
    PendingRetry,
    SessionUnavailable,
    Cancelled,
    /// The turn ended without evidence that the agent received its prompt. The
    /// original text is never replayed: only the owner can decide that.
    DeliveryUnknown,
}

impl DeclineReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::NotAcknowledged => "not_acknowledged",
            Self::NoHint => "no_hint",
            Self::AuthRequired => "auth_required",
            Self::UnknownReset => "unknown_reset",
            Self::TooLong => "too_long",
            Self::MaxAttempts => "max_attempts",
            Self::Superseded => "superseded",
            Self::PendingRetry => "pending_retry",
            Self::SessionUnavailable => "session_unavailable",
            Self::Cancelled => "cancelled",
            Self::DeliveryUnknown => "delivery_unknown",
        }
    }
    /// A short human phrase for the transcript notice.
    fn short(self) -> &'static str {
        match self {
            Self::Disabled => "automatic retry is off",
            Self::NotAcknowledged => "the prompt may not have reached the provider",
            Self::NoHint => "there was no recovery signal",
            Self::AuthRequired => "sign-in is required",
            Self::UnknownReset => "the rate-limit reset time is unknown",
            Self::TooLong => "the wait is longer than the configured limit",
            Self::MaxAttempts => "the retry limit was reached",
            Self::Superseded => "a newer message was sent",
            Self::PendingRetry => "a retry is already waiting",
            Self::SessionUnavailable => "the conversation is unavailable",
            Self::Cancelled => "it was cancelled",
            Self::DeliveryUnknown => "the message may have reached the agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Retry { at: DateTime<Utc>, kind: RetryKind, attempt: u32 },
    Decline { reason: DeclineReason },
}

/// Pure inputs for one retry decision point.
pub struct RetryInput {
    pub enabled: bool,
    pub hint: Option<HintKind>,
    pub retry_after_secs: Option<i64>,
    pub acknowledged: bool,
    /// The 1-based number of the retry being decided.
    pub attempt: u32,
    pub now: DateTime<Utc>,
    /// Latest known reset of the failing provider's blocked quota windows.
    pub quota_reset: Option<DateTime<Utc>>,
    pub max_wait_secs: i64,
}

/// The retry policy. Jitter is injected so tests are deterministic.
pub fn decide(input: &RetryInput, mut jitter: impl FnMut() -> f64) -> Decision {
    if !input.enabled {
        return Decision::Decline { reason: DeclineReason::Disabled };
    }
    // A prompt that was never acknowledged might still have been delivered and
    // charged, so retrying could send a paid prompt twice.
    if !input.acknowledged {
        return Decision::Decline { reason: DeclineReason::NotAcknowledged };
    }
    let Some(hint) = input.hint else {
        return Decision::Decline { reason: DeclineReason::NoHint };
    };
    // Providers never supply `retry_after_secs` today; the policy derives waits
    // from the hint kind, so this is recorded input only.
    let _ = input.retry_after_secs;
    match hint {
        HintKind::AuthRequired => Decision::Decline { reason: DeclineReason::AuthRequired },
        HintKind::Overloaded => {
            if input.attempt == 0 || input.attempt > OVERLOADED_MAX_ATTEMPTS {
                return Decision::Decline { reason: DeclineReason::MaxAttempts };
            }
            let base = OVERLOADED_BASE_SECS.saturating_mul(1i64 << (input.attempt - 1));
            let extra = (base as f64 * unit(jitter())).floor() as i64;
            let wait = base.saturating_add(extra);
            if wait > input.max_wait_secs {
                return Decision::Decline { reason: DeclineReason::TooLong };
            }
            Decision::Retry {
                at: input.now + Duration::seconds(wait),
                kind: RetryKind::Overloaded,
                attempt: input.attempt,
            }
        }
        HintKind::RateLimited => {
            if input.attempt == 0 || input.attempt > RATE_LIMITED_MAX_ATTEMPTS {
                return Decision::Decline { reason: DeclineReason::MaxAttempts };
            }
            let Some(reset) = input.quota_reset.filter(|reset| *reset > input.now) else {
                return Decision::Decline { reason: DeclineReason::UnknownReset };
            };
            let extra = (unit(jitter()) * RATE_LIMIT_JITTER_SECS as f64).floor() as i64;
            let at = reset + Duration::seconds(RATE_LIMIT_PAD_SECS.saturating_add(extra));
            let wait = (at - input.now).num_seconds();
            if wait > input.max_wait_secs {
                return Decision::Decline { reason: DeclineReason::TooLong };
            }
            Decision::Retry { at, kind: RetryKind::RateLimited, attempt: input.attempt }
        }
    }
}

fn unit(value: f64) -> f64 {
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
}

/// A jitter fraction in `[0,1)` from the wall clock; no new dependency.
fn jitter_unit() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let mut x = nanos ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    (x >> 11) as f64 / ((1u64 << 53) as f64)
}

fn now_millis() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}


/// The single turn-ending hook. Called for every terminal turn error after the
/// team/queue bookkeeping so a paused queue is already recorded.
pub async fn after_failed_turn(st: &AppState, session_id: &str, turn_id: Option<&str>) {
    after_failed_turn_at(st, session_id, turn_id, Utc::now()).await
}

/// `after_failed_turn` with the clock given, so tests are fixed.
pub(crate) async fn after_failed_turn_at(st: &AppState, session_id: &str, turn_id: Option<&str>, now: DateTime<Utc>) {
    let Some(turn_id) = turn_id else { return; };
    let settings = st.db.settings().unwrap_or(Value::Null);
    let max_wait_secs = settings["retry.maxWaitSecs"]
        .as_i64()
        .unwrap_or(DEFAULT_MAX_WAIT_SECS)
        .clamp(0, MAX_MAX_WAIT_SECS);
    let data = st.db.turn_data(turn_id).unwrap_or(Value::Null);
    if data["retryDecision"].is_object() {
        return; // Already decided for this turn.
    }
    let hint = HintKind::from_raw(data["hint"]["kind"].as_str().unwrap_or(""));
    if hint == Some(HintKind::RateLimited) {
        if !st.db.watchdog_claim_turn(turn_id).unwrap_or(false) { return; }
        let seconds = data["hint"]["retryAfterSecs"].as_i64();
        let text_reset = data["hint"]["textResetAt"]
            .as_str()
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|at| at.with_timezone(&Utc));
        let provider = st.db.session_brief(session_id).ok().and_then(|row| row["provider"].as_str().map(str::to_owned));
        let account = session_account(st, session_id);
        let model = session_effective_model(st, session_id);
        // A repeated failure in the same episode may not use a reading fetched
        // before that episode began to move its due time.
        let episode_since = st.db.session_limit_since(session_id).ok().flatten()
            .and_then(|text| DateTime::parse_from_rfc3339(&text).ok())
            .map(|at| at.with_timezone(&Utc));
        // The best source first: the provider's structured time, then its own
        // sentence, then this account's usage reading, then unknown.
        let (reset, guessed, source): (Option<DateTime<Utc>>, bool, &'static str) = if let Some(seconds) = seconds {
            // An explicit expired window must never fall back to a stale snapshot.
            ((seconds > 0 && seconds <= MAX_MAX_WAIT_SECS * 365).then(|| now + Duration::seconds(seconds)), false, "provider")
        } else if let Some(at) = text_reset {
            ((at > now && at <= now + Duration::days(8)).then_some(at), false, "text")
        } else {
            let (known, already_refreshed) = match provider.as_deref() {
                Some(provider) => latest_blocked_reset_at(st, provider, &account, model.as_deref(), now, episode_since).await,
                None => (None, false),
            };
            if let Some(at) = known {
                (Some(at), false, "usage")
            } else {
                // Nobody has named a reset yet: refresh this account's usage
                // reading once and use it when it names a blocked window. One
                // refresh per decision at most.
                if !already_refreshed {
                    if let Some(provider) = provider.as_deref() {
                        crate::refresh_provider_quota(st, provider, std::time::Duration::from_secs(5)).await;
                    }
                }
                let refreshed = if already_refreshed {
                    None
                } else {
                    match provider.as_deref() {
                        Some(provider) => blocked_for_account(st, provider, &account, model.as_deref(), now, episode_since),
                        None => None,
                    }
                };
                if let Some(at) = refreshed {
                    (Some(at), false, "usage")
                } else {
                    // Nobody knows when the window opens: look again after 1, 2 and 4 hours.
                    let count = st.db.session_recovery_count(session_id).unwrap_or(0).clamp(0, 2);
                    (Some(now + Duration::hours(1 << count)), true, "none")
                }
            }
        };
        let now_text = now.to_rfc3339_opts(SecondsFormat::Millis, true);
        let reset_text = reset.map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true));
        let _ = st.db.watchdog_limit_at_since(session_id, reset_text.as_deref(), guessed, Some(&now_text));
        let row = st.db.session_event_summary(session_id).unwrap_or(Value::Null);
        let stored_reset = row["limitedUntil"].as_str().map(str::to_owned);
        let stored_at = stored_reset
            .as_deref()
            .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
            .map(|at| at.with_timezone(&Utc));
        if let Some(until) = stored_at.filter(|_| !guessed) {
            crate::spent_accounts::note_limited(st, session_id, until);
        }
        if let (Some(provider), Some(at)) = (provider.as_deref(), reset.filter(|_| !guessed)) {
            let at_text = at.to_rfc3339_opts(SecondsFormat::Millis, true);
            let _ = st.db.watchdog_limit_account(provider, &account, &at_text);
        }
        crate::spent_accounts::limit_resume_failed(st, session_id);
        record_decision(st, turn_id, "limited", "usage_limit", &now_millis());
        // Whoever gave this work is told only when it will not go on by itself.
        let goes_on = stored_reset.is_some() && st.db.session_limit_flags(session_id).is_ok_and(|(resumes, _)| resumes);
        let assigned = st.db.session_detail(session_id).is_ok_and(|row| row["link"]["kind"] == "side");
        // A conversation that has used up its automatic continuations cannot be
        // picked up by the sweep, so it is settled once into a state the owner
        // can act on instead of being promised a resume that will never happen.
        let exhausted = settle_exhausted(st, session_id).await;
        if (goes_on && !exhausted) || !assigned { let _ = st.db.merge_turn_data(turn_id, &json!({"recoveryHandled":true})); }
        if exhausted { return; }
        if goes_on { crate::tasks::paused(st, session_id, "usage_limit").await; }
        else { work_stopped(st, session_id, "limit_stopped", "Its usage limit was reached. Open the conversation to resume it."); }
        // The notice is a plain fallback with no timestamp in it: the window
        // draws the time and countdown from `resetAt` in its meta, and the same
        // row is updated while the window lasts and after an automatic resume.
        let content = if stored_reset.is_some() {
            "Usage limit reached. It continues when the limit resets."
        } else {
            "Usage limit reached. Open the conversation to resume it."
        };
        let meta = json!({"kind":"usage_limit","resetAt":stored_reset,"guessed":guessed,"source":source});
        if let Ok(Some(message)) = st.db.limit_notice_upsert(session_id, content, &meta) {
            st.emit("message.completed", json!({"sessionId":session_id,"messageId":message["id"],"role":"notice","message":message})).await;
        }
        st.emit("session.changed", row).await;
        return;
    }
    if !crate::experiments::on(&settings, "autoRetry") { return; }
    if !st.db.watchdog_claim_turn(turn_id).unwrap_or(false) { return; }
    let acknowledged = data["delivery"].as_str() == Some("acknowledged");
    let attempt = data["attempt"].as_u64().unwrap_or(0).saturating_add(1) as u32;
    let retry_of = data["retryOf"].as_str().map(str::to_owned).unwrap_or_else(|| turn_id.to_owned());
    // A decline notice is only useful for a retryable-class failure.
    let retryable = matches!(hint, Some(HintKind::Overloaded) | Some(HintKind::RateLimited));
    // The daemon's own record of doubt: the turn ended without `PromptAccepted`.
    let delivery_unknown = data["delivery"].as_str() == Some("unknown");

    let session = st.db.session_brief(session_id).ok();
    let session_available = session.as_ref().is_some_and(|row| {
        row["archived"] != true && row["link"]["kind"] != "automation"
    });
    let provider = session.as_ref().and_then(|row| row["provider"].as_str().map(str::to_owned));

    let quota_reset = if hint == Some(HintKind::RateLimited) {
        let account = session_account(st, session_id);
        let model = session_effective_model(st, session_id);
        match provider.as_deref() {
            Some(provider) => latest_blocked_reset_at(st, provider, &account, model.as_deref(), now, None).await.0,
            None => None,
        }
    } else {
        None
    };

    let decision = if delivery_unknown && retryable {
        // A retryable-class failure whose delivery is unknown is the one case
        // that must never be continued automatically: `delivery:"unknown"` means
        // the turn ended without the adapter ever reporting `PromptAccepted`, so
        // the agent may already hold this prompt, and "Please continue." on top
        // of it could pay for the same turn twice. Every other class keeps its
        // own decline reason, because those are the ones the owner needs to see
        // (a sign-in that expired, for example).
        Decision::Decline { reason: DeclineReason::DeliveryUnknown }
    } else if !session_available {
        Decision::Decline { reason: DeclineReason::SessionUnavailable }
    } else if st.db.queue_pending_retry(session_id).ok().flatten().is_some() {
        Decision::Decline { reason: DeclineReason::PendingRetry }
    } else {
        decide(
            &RetryInput {
                enabled: true,
                hint,
                retry_after_secs: data["hint"]["retryAfterSecs"].as_i64(),
                acknowledged: acknowledged || hint == Some(HintKind::Overloaded),
                attempt,
                now,
                quota_reset,
                max_wait_secs,
            },
            jitter_unit,
        )
    };

    match decision {
        Decision::Decline { reason } => {
            if reason == DeclineReason::MaxAttempts { let _ = st.db.watchdog_clear_pending(session_id); }
            record_decision(st, turn_id, "decline", reason.as_str(), &now_millis());
            if retryable && reason != DeclineReason::MaxAttempts {
                emit_decline(st, session_id, turn_id, reason).await;
            }
        }
        Decision::Retry { at, kind, attempt } => {
            if !acknowledged { let _ = st.db.set_session_recap_pending(session_id, true); }
            if schedule(st, session_id, turn_id, &retry_of, kind, attempt, at).await.is_err() {
                let reason = DeclineReason::SessionUnavailable;
                record_decision(st, turn_id, "decline", reason.as_str(), &now_millis());
                if retryable {
                    emit_decline(st, session_id, turn_id, reason).await;
                }
            }
        }
    }
}

fn record_decision(st: &AppState, turn_id: &str, decision: &str, reason: &str, at: &str) {
    let _ = st.db.merge_turn_data(
        turn_id,
        &json!({"retryDecision":{"decision":decision,"reason":reason,"at":at}}),
    );
}

async fn emit_decline(st: &AppState, session_id: &str, turn_id: &str, reason: DeclineReason) {
    crate::team::note(
        st,
        session_id,
        &format!("Not retrying automatically: {}.", reason.short()),
        json!({"kind":"auto_retry","status":"declined","reason":reason.as_str()}),
    )
    .await;
    st.emit(
        "turn.retry_declined",
        json!({"sessionId":session_id,"turnId":turn_id,"reason":reason.as_str()}),
    )
    .await;
}

/// Add the queue retry item and announce it. The retry never resends the
/// original prompt; it sends a literal continuation into the same session.
async fn schedule(
    st: &AppState,
    session_id: &str,
    turn_id: &str,
    retry_of: &str,
    kind: RetryKind,
    attempt: u32,
    at: DateTime<Utc>,
) -> Result<String, ()> {
    let due_at = at.to_rfc3339_opts(SecondsFormat::Millis, true);
    let params = json!({
        "text":"Please continue.",
        "attachments":[],
        "meta":{"kind":"auto_retry","retryOf":retry_of,"attempt":attempt},
    });
    let item = st
        .db
        .queue_add(session_id, &params, "retry", Some(&due_at))
        .map_err(|_| ())?;
    let item_id = item["id"].as_str().unwrap_or("").to_owned();
    let _ = st.db.merge_turn_data(turn_id, &json!({"recoveryHandled":true}));
    let _ = st.db.watchdog_clear_pending(session_id);
    let _ = st.db.update_session_state(session_id, "retrying");
    let max_attempts = kind.max_attempts();
    let content = match kind {
        RetryKind::Overloaded => format!(
            "Retrying ({} of {})…",
            attempt,
            max_attempts
        ),
        RetryKind::RateLimited => format!(
            "Rate limit reached. Retrying automatically (attempt {} of {}).",
            attempt,
            max_attempts
        ),
    };
    crate::team::note(
        st,
        session_id,
        &content,
        json!({
            "kind":"auto_retry",
            "status":"scheduled",
            "retryKind":kind.as_str(),
            "attempt":attempt,
            "maxAttempts":max_attempts,
            "runAt":due_at,
            "itemId":item_id,
        }),
    )
    .await;
    st.emit(
        "turn.retry_scheduled",
        json!({
            "sessionId":session_id,
            "turnId":turn_id,
            "itemId":item_id,
            "retryKind":kind.as_str(),
            "attempt":attempt,
            "maxAttempts":max_attempts,
            "runAt":due_at,
        }),
    )
    .await;
    let _ = st.db.merge_turn_data(
        turn_id,
        &json!({"retryDecision":{"decision":"retry","reason":Value::Null,"at":due_at}}),
    );
    crate::queue::emit_changed(st, session_id).await;
    Ok(item_id)
}

/// Cancel every pending retry for a session. `notify` appends the user-facing
/// "Automatic retry cancelled." notice (only the explicit RPC does).
pub async fn cancel_pending(
    st: &AppState,
    session_id: &str,
    reason: DeclineReason,
    notify: bool,
) -> bool {
    let removed = st.db.queue_delete_retries(session_id).unwrap_or_default();
    if removed.is_empty() {
        return false;
    }
    if st.db.watchdog_retry_idle(session_id).unwrap_or(false) {
        if let Ok(row) = st.db.session_event_summary(session_id) { st.emit("session.changed",row).await; }
    }
    for item in &removed {
        if let Some(retry_of) = item["retryOf"].as_str() {
            record_decision(st, retry_of, "decline", reason.as_str(), &now_millis());
            // FIX47: a delegation whose only remaining retry was dropped is not
            // still running; nothing else will end it.
            crate::delegations::retry_dropped(st, session_id, retry_of).await;
        }
    }
    // A superseding message starts the turn that answers instead.
    if reason == DeclineReason::Cancelled { work_stopped(st, session_id, "retry_cancelled", "Its automatic retry was cancelled."); }
    if notify {
        crate::team::note(
            st,
            session_id,
            "Automatic retry cancelled.",
            json!({"kind":"auto_retry","status":"cancelled"}),
        )
        .await;
    }
    crate::queue::emit_changed(st, session_id).await;
    st.emit(
        "turn.retry_declined",
        json!({"sessionId":session_id,"reason":reason.as_str()}),
    )
    .await;
    true
}

pub async fn cancel_rpc(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    if st.db.session_detail(session_id).is_err() {
        return Err(derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND));
    }
    if !cancel_pending(st, session_id, DeclineReason::Cancelled, true).await {
        return Err(derr("not_found", "No automatic retry is pending.", StatusCode::NOT_FOUND));
    }
    Ok(json!({"cancelled":true}))
}

/// Drop retries that missed their window while the daemon was not running.
pub async fn reconcile_restart(st: &AppState) {
    let settings = st.db.settings().unwrap_or(Value::Null);
    if !crate::experiments::on(&settings, "autoRetry") {
        // A retry created while the feature was on must not fire after it has
        // been turned off: the off state promises no notices and no events, so
        // drop it silently rather than waking the conversation.
        for session_id in st.db.queue_retry_sessions().unwrap_or_default() {
            let _ = st.db.watchdog_retry_idle(&session_id);
            for item in st.db.queue_list(&session_id).unwrap_or_default() {
                if item["kind"] == "retry" && !item["meta"]["retryOf"].as_str().is_some_and(|id| id.starts_with("watchdog:")) {
                    if let Some(id) = item["id"].as_str() { let _ = st.db.queue_delete_by_id(id); }
                }
            }
        }
        return;
    }
    let cutoff = (Utc::now() - Duration::seconds(RESTART_GRACE_SECS))
        .to_rfc3339_opts(SecondsFormat::Millis, true);
    let stale = st.db.queue_stale_retries(&cutoff).unwrap_or_default();
    let mut touched: HashSet<String> = HashSet::new();
    for item in stale {
        if item["retryOf"].as_str().is_some_and(|id| id.starts_with("watchdog:")) { continue; }
        let Some(id) = item["id"].as_str() else { continue; };
        let _ = st.db.queue_delete_by_id(id);
        let Some(session_id) = item["sessionId"].as_str() else { continue; };
        touched.insert(session_id.to_owned());
        crate::team::note(
            st,
            session_id,
            "Automatic retry skipped because Retinue was not running.",
            json!({"kind":"auto_retry","status":"skipped","reason":"restart"}),
        )
        .await;
        if let Some(retry_of) = item["retryOf"].as_str() {
            record_decision(st, retry_of, "decline", DeclineReason::Cancelled.as_str(), &now_millis());
        }
    }
    for session_id in touched {
        if st.db.watchdog_retry_idle(&session_id).unwrap_or(false) {
            if let Ok(row) = st.db.session_event_summary(&session_id) { st.emit("session.changed",row).await; }
        }
        crate::queue::emit_changed(st, &session_id).await;
    }
}

/// The account a conversation's bot is on; empty for the default account.
pub(crate) fn session_account(st: &AppState, session_id: &str) -> String {
    st.db
        .session_brief(session_id)
        .ok()
        .and_then(|row| row["agentId"].as_str().map(str::to_owned))
        .and_then(|id| st.db.agent_get(&id).ok())
        .and_then(|agent| agent["accountId"].as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The effective model a conversation runs now, when known.
fn session_effective_model(st: &AppState, session_id: &str) -> Option<String> {
    let session = st.db.session_detail(session_id).ok()?;
    crate::exec_options_for_session(st, &session).ok()?.model
}

/// Whether a limit applies to this conversation: an account-wide limit always
/// (no `model` marker), a per-model limit only for its own effective model.
fn limit_applies(limit: &Value, model: Option<&str>) -> bool {
    let marker = limit["model"].as_str().map(str::trim).filter(|marker| !marker.is_empty());
    let Some(marker) = marker else { return true; };
    let Some(model) = model else { return false; };
    let marker = marker.to_ascii_lowercase();
    let model = model.to_ascii_lowercase();
    model == marker || model.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|part| part == marker)
}

/// The latest reset time among a provider's blocked quota windows that apply
/// to this conversation. A stale snapshot is refreshed once; absence never
/// launches a probe. The reading is the conversation's own account's, because
/// usage follows the account. A reading fetched before `not_before` (the start
/// of this limit episode) is never believed.
async fn latest_blocked_reset_at(st: &AppState, provider: &str, account: &str, model: Option<&str>, now: DateTime<Utc>, not_before: Option<DateTime<Utc>>) -> (Option<DateTime<Utc>>, bool) {
    let matches = |entry: &Value| {
        entry["provider"] == provider && entry["accountId"].as_str().unwrap_or("") == account
    };
    let mut entry = st
        .db
        .quota_snapshots()
        .ok()
        .unwrap_or_default()
        .into_iter()
        .find(matches);
    let stale = entry.as_ref().and_then(|v| v["fetchedAt"].as_str()).and_then(|s| DateTime::parse_from_rfc3339(s).ok()).is_some_and(|at| (now - at.with_timezone(&Utc)).num_seconds() > 600);
    // A fresher reading with a full window whose reset time has already passed
    // no longer names a future window: refresh once before guessing a look-again.
    let expired = blocked_entry(entry.clone(), now, model, not_before).is_none()
        && entry.as_ref().is_some_and(|row| expired_blocked_window(row, now, model));
    let mut refreshed = false;
    if entry.is_some() && (stale || expired) {
        crate::refresh_provider_quota(st, provider, std::time::Duration::from_secs(5)).await;
        refreshed = true;
        entry = st.db.quota_snapshots().unwrap_or_default().into_iter().find(matches);
    }
    (blocked_entry(entry, now, model, not_before), refreshed)
}

/// Whether the reading holds a full window that applies to this conversation
/// and whose reset time is already past.
fn expired_blocked_window(entry: &Value, now: DateTime<Utc>, model: Option<&str>) -> bool {
    let Some(limits) = entry["snapshot"]["limits"].as_array() else { return false; };
    limits.iter().filter(|limit| limit_applies(limit, model)).any(|limit| {
        [&limit["primary"], &limit["secondary"]].iter().any(|window| {
            let blocked = window["usedPercent"].as_u64().is_some_and(|used| used >= 100);
            let reset = window["resetsAt"]
                .as_str()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&Utc));
            blocked && reset.is_some_and(|at| at <= now)
        })
    })
}

/// The account's current reading alone, without refreshing it. A reading
/// fetched before `not_before` (the conversation's limit episode began) is
/// not believed: an older reading must not move the due time.
fn blocked_for_account(st: &AppState, provider: &str, account: &str, model: Option<&str>, now: DateTime<Utc>, not_before: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    let entry = st
        .db
        .quota_snapshots()
        .ok()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["provider"] == provider && entry["accountId"].as_str().unwrap_or("") == account);
    blocked_entry(entry, now, model, not_before)
}

fn blocked_entry(entry: Option<Value>, now: DateTime<Utc>, model: Option<&str>, not_before: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    if let Some(since) = not_before {
        let fetched = entry.as_ref()?
            ["fetchedAt"]
            .as_str()
            .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
            .map(|value| value.with_timezone(&Utc))?;
        if fetched < since { return None; }
    }
    blocked_reset(entry, now, model)
}

pub(crate) fn blocked_reset(entry: Option<Value>, now: DateTime<Utc>, model: Option<&str>) -> Option<DateTime<Utc>> {
    let snapshot = entry?;
    let snapshot = snapshot["snapshot"].clone();
    let mut best: Option<DateTime<Utc>> = None;
    for limit in snapshot["limits"].as_array()?.iter().filter(|limit| limit_applies(limit, model)) {
        for window in [&limit["primary"], &limit["secondary"]] {
            let blocked = window["usedPercent"].as_u64().is_some_and(|used| used >= 100);
            if !blocked {
                continue;
            }
            let reset = window["resetsAt"]
                .as_str()
                .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
                .map(|value| value.with_timezone(&Utc));
            if let Some(reset) = reset.filter(|reset| *reset > now) {
                if best.is_none_or(|current| reset > current) {
                    best = Some(reset);
                }
            }
        }
    }
    best
}

/// The failure class a provider error takes once its turn carries a usage-limit
/// hint: `usage_limit` instead of `provider_error`, so the window can leave out
/// a failure row beside the one limit notice.
pub(crate) fn failure_class_for(st: &AppState, turn: &str, class: &'static str) -> &'static str {
    if class == "provider_error" && st.db.turn_data(turn).ok().is_some_and(|data| data["hint"]["kind"] == "rateLimited") {
        "usage_limit"
    } else {
        class
    }
}

/// Record content-free recovery evidence before terminal handling. Structured
/// adapter hints win over this fallback for process/transport failures.
pub fn note_failure(st: &AppState, session_id: &str, turn: &str, class: &str, message: &str) {
    if matches!(class,"permission_denied" | "unauthenticated" | "context" | "config_unsupported") {
        record_decision(st,turn,"decline","permanent_failure",&now_millis());
        return;
    }
    let lower = message.to_ascii_lowercase();
    let crashed = class == "process_error"
        || message.starts_with("provider process unavailable:")
        || ["process exited", "app-server exited", "stream disconnected", "stream closed unexpectedly", "transport closed"].iter().any(|needle| lower.contains(needle));
    if crashed {
        let _ = st.db.watchdog_interrupted(session_id);
        let _ = st.db.merge_turn_data(turn,&json!({"watchdogCrashed":true,"watchdogInterrupted":true}));
    }
    let existing = st.db.turn_data(turn).unwrap_or(Value::Null);
    if existing["hint"].is_object() {
        // The adapter already sent a structured hint; a usage limit with no
        // structured reset may still carry the reset in its own sentence.
        if existing["hint"]["kind"] == "rateLimited"
            && existing["hint"]["retryAfterSecs"].is_null()
            && existing["hint"]["textResetAt"].is_null()
        {
            if let Some(at) = retinue_agent_core::recovery::provider_reset_from_text(message, chrono::Local::now()) {
                let _ = st.db.merge_turn_data(turn, &json!({"hint":{"textResetAt":at.to_rfc3339_opts(SecondsFormat::Millis, true)}}));
            }
        }
        return;
    }
    let value = serde_json::from_str::<Value>(message).unwrap_or_else(|_| json!({"message":message}));
    // T7 (10 December 2026): a silence timeout is not an overload signal. It was
    // mapped onto the overloaded retry, so one stuck turn was continued three
    // times at 5/10/20 s ("Please continue.") before the owner saw the failure —
    // about 17 minutes for a turn that had already hung. A structured provider
    // signal and a process failure keep their retries.
    let hint = retinue_agent_core::recovery::provider_recovery(&value).or_else(|| {
        (class == "process_error" || message.starts_with("provider process unavailable:")).then_some(retinue_agent_core::RecoveryHintKind::Overloaded)
    });
    if let Some(hint) = hint {
        let seconds = retinue_agent_core::recovery::provider_retry_after(&value, Utc::now().timestamp());
        // The sentence is read only when the class is already a usage limit and
        // no structured value exists.
        let text_reset = if hint == retinue_agent_core::RecoveryHintKind::RateLimited && seconds.is_none() {
            retinue_agent_core::recovery::provider_reset_from_text(message, chrono::Local::now())
                .map(|at| at.to_rfc3339_opts(SecondsFormat::Millis, true))
        } else {
            None
        };
        let mut data = json!({"kind":hint.as_str(),"retryAfterSecs":seconds});
        if let Some(at) = text_reset { data["textResetAt"] = json!(at); }
        let _ = st.db.merge_turn_data(turn, &json!({"hint":data}));
    }
}

/// Called under the activation gate. Persist the queue item with consumption of
/// the restart marker, so simultaneous warm-up/RPC calls cannot duplicate it.
pub async fn continue_on_activation(st: &AppState, sid: &str) -> bool {
    let reason = st.db.watchdog_continuation_reason(sid).unwrap_or("crash");
    if st.db.watchdog_enqueue(sid, false, &now_millis()).unwrap_or(false) {
        if !st.db.session_had_provider_turns(sid).unwrap_or(false) {
            let _ = st.db.set_session_recap_pending(sid,true);
        }
        crate::team::note(st, sid, "Picking up where it left off", json!({"kind":"watchdog_continuation","reason":reason,"state":"running"})).await;
        crate::queue::emit_changed(st, sid).await;
        true
    } else {
        // A session whose continuations are used up never enqueues; without
        // this it would keep a continuation flag that can never fire.
        settle_exhausted(st, sid).await;
        false
    }
}

/// Tells whoever waits for this conversation that its work will not go on by
/// itself: a group's thread and a board task. Its own task, because the caller
/// may already hold the group admission lock.
pub(crate) fn work_stopped(st: &AppState, session_id: &str, code: &'static str, why: &'static str) {
    let (state, session) = (st.clone(), session_id.to_owned());
    tokio::spawn(async move {
        crate::groups::interrupted(&state, &session, why).await;
        crate::tasks::paused(&state, &session, code).await;
    });
}

/// Settle a session whose automatic continuations are used up, exactly once.
///
/// Every caller goes through here. The storage update is the decision (it
/// repeats `watchdog_enqueue`'s refusal conditions and the idempotency flag);
/// this function only speaks for it: one content-free transcript notice and one
/// `session.changed`. Returns whether this call settled the session.
async fn settle_exhausted(st: &AppState, session_id: &str) -> bool {
    if !st.db.watchdog_settle_exhausted(session_id).unwrap_or(false) { return false; }
    work_stopped(st, session_id, "gave_up", "It could not continue after 3 tries.");
    crate::team::note(
        st,
        session_id,
        "Automatic continuation stopped after 3 tries. Send a message to continue.",
        json!({"kind":"auto_continue","status":"exhausted","tries":3}),
    )
    .await;
    if let Ok(summary) = st.db.session_event_summary(session_id) { st.emit("session.changed", summary).await; }
    true
}

pub async fn sweep(st: &AppState) {
    sweep_at(st, Utc::now()).await;
}

/// `sweep` with the clock given, so tests are fixed. The conversation's own
/// choice decides, and the claim in `watchdog_enqueue` checks it again in the
/// same transaction. At the reset the account's usage reading is re-checked
/// when there is one, only one conversation per account tries first, and the
/// others follow after it succeeds with a small stagger.
pub(crate) async fn sweep_at(st: &AppState, now: DateTime<Utc>) {
    let now_text = now.to_rfc3339_opts(SecondsFormat::Millis, true);
    let now_ms = now.timestamp_millis();
    for id in st.db.watchdog_due_sessions(&now_text).unwrap_or_default() {
        // The storage query already leaves out opted-out and snoozed
        // conversations. Check again here: resuming one by accident is worse than
        // one redundant read, and a change to the query must not change this.
        match st.db.session_limit_flags(&id) {
            Ok((true, false)) => {}
            _ => continue,
        }
        if crate::team::session_busy(st, &id).await { continue; }
        let gate = crate::gate_for_session(st, &id).await;
        let _guard = gate.lock().await;
        // Re-check that the window is open with the account's own usage
        // reading, when there is one: a reading that still names a blocked
        // window moves the due time instead of trying early.
        if let Ok(row) = st.db.session_brief(&id) {
            if let Some(provider) = row["provider"].as_str() {
                let account = session_account(st, &id);
                let model = session_effective_model(st, &id);
                let since = st.db.session_limit_since(&id).ok().flatten()
                    .and_then(|text| DateTime::parse_from_rfc3339(&text).ok())
                    .map(|at| at.with_timezone(&Utc));
                if let Some(at) = blocked_for_account(st, provider, &account, model.as_deref(), now, since) {
                    let at_text = at.to_rfc3339_opts(SecondsFormat::Millis, true);
                    let _ = st.db.watchdog_limit_at_since(&id, Some(&at_text), false, None);
                    if let Ok(summary) = st.db.session_event_summary(&id) { st.emit("session.changed", summary).await; }
                    continue;
                }
            }
        }
        if !crate::spent_accounts::limit_resume_may_start(st, &id, now_ms) { continue; }
        if st.db.watchdog_enqueue(&id, true, &now_text).unwrap_or(false) {
            if let Ok(Some(message)) = st.db.limit_notice_set_state(&id, "resumed") {
                st.emit("message.completed", json!({"sessionId":id,"messageId":message["id"],"role":"notice","message":message})).await;
            }
            crate::team::note(st, &id, "Picking up where it left off", json!({"kind":"watchdog_continuation","reason":"limit_reset","state":"running"})).await;
            if let Ok(summary) = st.db.session_event_summary(&id) { st.emit("session.changed", summary).await; }
            crate::queue::emit_changed(st, &id).await;
        } else {
            // The cap can be reached between the read and this claim; settling
            // is a no-op unless the session really is exhausted.
            crate::spent_accounts::limit_resume_failed(st, &id);
            settle_exhausted(st, &id).await;
        }
    }
}

pub async fn sweep_loop(st: AppState) {
    let mut timer = tokio::time::interval(std::time::Duration::from_secs(1));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = timer.tick() => sweep(&st).await,
            _ = st.stopping.notified() => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn fixed(value: f64) -> impl FnMut() -> f64 {
        move || value
    }

    fn at(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(1_800_000_000 + secs, 0).unwrap()
    }

    fn base(hint: Option<HintKind>) -> RetryInput {
        RetryInput {
            enabled: true,
            hint,
            retry_after_secs: None,
            acknowledged: true,
            attempt: 1,
            now: at(0),
            quota_reset: None,
            max_wait_secs: DEFAULT_MAX_WAIT_SECS,
        }
    }

    #[test]
    fn p8_expired_window_never_retries() {
        let input = RetryInput { quota_reset: Some(at(-1)), ..base(Some(HintKind::RateLimited)) };
        assert_eq!(decide(&input, fixed(0.0)), Decision::Decline { reason: DeclineReason::UnknownReset });
    }

    #[test]
    fn disabled_declines_first() {
        let input = RetryInput { enabled: false, ..base(Some(HintKind::Overloaded)) };
        assert_eq!(decide(&input, fixed(0.0)), Decision::Decline { reason: DeclineReason::Disabled });
    }

    #[test]
    fn unknown_delivery_always_declines_even_for_overload() {
        let input = RetryInput { acknowledged: false, ..base(Some(HintKind::Overloaded)) };
        assert_eq!(decide(&input, fixed(0.0)), Decision::Decline { reason: DeclineReason::NotAcknowledged });
    }

    #[test]
    fn missing_hint_and_auth_decline() {
        assert_eq!(decide(&base(None), fixed(0.0)), Decision::Decline { reason: DeclineReason::NoHint });
        assert_eq!(
            decide(&base(Some(HintKind::AuthRequired)), fixed(0.0)),
            Decision::Decline { reason: DeclineReason::AuthRequired }
        );
    }

    #[test]
    fn overloaded_backoff_doubles_and_respects_jitter_bounds() {
        for attempt in 1..=OVERLOADED_MAX_ATTEMPTS {
            let expected_base = OVERLOADED_BASE_SECS << (attempt - 1);
            let low = decide(&RetryInput { attempt, ..base(Some(HintKind::Overloaded)) }, fixed(0.0));
            let high = decide(&RetryInput { attempt, ..base(Some(HintKind::Overloaded)) }, fixed(1.0));
            match (low, high) {
                (Decision::Retry { at: low_at, .. }, Decision::Retry { at: high_at, .. }) => {
                    assert_eq!((low_at - at(0)).num_seconds(), expected_base);
                    assert_eq!((high_at - at(0)).num_seconds(), expected_base * 2);
                }
                other => panic!("expected retry at attempt {attempt}: {other:?}"),
            }
        }
        assert_eq!(
            decide(&RetryInput { attempt: OVERLOADED_MAX_ATTEMPTS + 1, ..base(Some(HintKind::Overloaded)) }, fixed(0.0)),
            Decision::Decline { reason: DeclineReason::MaxAttempts }
        );
    }

    #[test]
    fn rate_limited_requires_a_known_reset() {
        let mut input = base(Some(HintKind::RateLimited));
        assert_eq!(decide(&input, fixed(0.0)), Decision::Decline { reason: DeclineReason::UnknownReset });
        input.quota_reset = Some(at(3600));
        match decide(&input, fixed(0.0)) {
            Decision::Retry { at: run_at, kind, attempt } => {
                assert_eq!(kind, RetryKind::RateLimited);
                assert_eq!(attempt, 1);
                assert_eq!((run_at - at(3600)).num_seconds(), RATE_LIMIT_PAD_SECS);
            }
            other => panic!("expected rate-limited retry: {other:?}"),
        }
        let jittered = RetryInput { quota_reset: Some(at(3600)), ..base(Some(HintKind::RateLimited)) };
        match decide(&jittered, fixed(1.0)) {
            Decision::Retry { at: run_at, .. } => {
                assert_eq!((run_at - at(3600)).num_seconds(), RATE_LIMIT_PAD_SECS + RATE_LIMIT_JITTER_SECS);
            }
            other => panic!("expected jittered retry: {other:?}"),
        }
        assert_eq!(
            decide(&RetryInput { attempt: RATE_LIMITED_MAX_ATTEMPTS + 1, quota_reset: Some(at(3600)), ..base(Some(HintKind::RateLimited)) }, fixed(0.0)),
            Decision::Decline { reason: DeclineReason::MaxAttempts }
        );
    }

    #[test]
    fn max_wait_boundary_declines_too_long() {
        // A rate-limit reset just under the cap waits; just over it declines.
        let reset = at(1000);
        let ok = RetryInput { quota_reset: Some(reset), max_wait_secs: 1015 + 30, ..base(Some(HintKind::RateLimited)) };
        assert!(matches!(decide(&ok, fixed(1.0)), Decision::Retry { .. }));
        let too_long = RetryInput { quota_reset: Some(reset), max_wait_secs: 1014, ..base(Some(HintKind::RateLimited)) };
        assert_eq!(decide(&too_long, fixed(1.0)), Decision::Decline { reason: DeclineReason::TooLong });
        // Zero means never wait for a rate-limit window.
        let zero = RetryInput { quota_reset: Some(reset), max_wait_secs: 0, ..base(Some(HintKind::RateLimited)) };
        assert_eq!(decide(&zero, fixed(0.0)), Decision::Decline { reason: DeclineReason::TooLong });
    }

    #[test]
    fn blocked_reset_takes_the_latest_full_window_in_the_future() {
        let now = at(0);
        let snapshot = json!({
            "snapshot": {"limits":[
                {"primary":{"usedPercent":100,"resetsAt":at(100).to_rfc3339()},"secondary":null},
                {"primary":{"usedPercent":100,"resetsAt":at(500).to_rfc3339()},"secondary":{"usedPercent":100,"resetsAt":at(200).to_rfc3339()}},
                {"primary":{"usedPercent":99,"resetsAt":at(900).to_rfc3339()},"secondary":null},
                {"primary":{"usedPercent":100,"resetsAt":at(-50).to_rfc3339()},"secondary":null}
            ]}
        });
        assert_eq!(blocked_reset(Some(snapshot), now, None), Some(at(500)));
        assert_eq!(blocked_reset(None, now, None), None);
        // A per-model limit counts only for that model; an unknown model uses
        // the account-wide limits alone.
        let modeled = json!({
            "snapshot": {"limits":[
                {"model":"opus","primary":{"usedPercent":100,"resetsAt":at(900).to_rfc3339()},"secondary":null}
            ]}
        });
        assert_eq!(blocked_reset(Some(modeled.clone()), now, Some("claude-sonnet-4-6")), None, "another model's limit does not apply");
        assert_eq!(blocked_reset(Some(modeled.clone()), now, Some("claude-opus-4-6")), Some(at(900)));
        assert_eq!(blocked_reset(Some(modeled), now, None), None, "an unknown model uses account-wide limits only");
    }

    fn fixed_utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, 0).single().unwrap()
    }

    fn limit_notices(st: &AppState, sid: &str) -> Vec<Value> {
        st.db.session_detail(sid).unwrap()["messages"].as_array().cloned().unwrap_or_default()
            .into_iter().filter(|message| message["meta"]["kind"] == "usage_limit").collect()
    }

    async fn fail_with_hint(st: &AppState, sid: &str, turn: &str, hint: Value, now: DateTime<Utc>) {
        if !st.db.session_exists(sid).unwrap_or(false) {
            st.db.create_session(sid, "rt-test", "codex", ".", "Limited").unwrap();
        }
        st.db.create_turn(turn, sid).unwrap();
        st.db.merge_turn_data(turn, &json!({"hint": hint})).unwrap();
        after_failed_turn_at(st, sid, Some(turn), now).await;
    }

    async fn fail_with_model(st: &AppState, sid: &str, provider: &str, model: Option<&str>, hint: Value, now: DateTime<Utc>) {
        let mut fields = json!({"name": format!("Agent {sid}"), "runtimeId": "rt-test"});
        if let Some(model) = model { fields["model"] = json!(model); }
        let agent = st.db.agent_create(&fields).unwrap().0;
        let agent_id = agent["id"].as_str().unwrap();
        st.db.create_session_for_agent(sid, "rt-test", provider, ".", "Limited", Some(agent_id)).unwrap();
        let turn = format!("t-{sid}");
        st.db.create_turn(&turn, sid).unwrap();
        st.db.merge_turn_data(&turn, &json!({"hint": hint})).unwrap();
        after_failed_turn_at(st, sid, Some(&turn), now).await;
    }

    /// The best source wins in order: structured time, the provider's sentence,
    /// the account's usage reading, then the 1-hour guessed look-again.
    #[tokio::test]
    async fn the_reset_comes_from_the_best_source_in_order() {
        let now = fixed_utc(2026, 12, 28, 17, 27);
        // Structured time.
        let (st, _) = crate::phase2a_tests::state();
        fail_with_hint(&st, "src-provider", "t-provider", json!({"kind":"rateLimited","retryAfterSecs":7200}), now).await;
        let row = st.db.session_event_summary("src-provider").unwrap();
        let notice = limit_notices(&st, "src-provider").remove(0);
        assert_eq!(notice["meta"]["source"], "provider");
        assert_eq!(notice["meta"]["guessed"], false);
        assert_eq!(notice["meta"]["resetAt"], row["limitedUntil"]);
        assert_eq!(row["limitedUntil"], (now + Duration::seconds(7200)).to_rfc3339_opts(SecondsFormat::Millis, true));
        // The sentence's reset.
        let (st, _) = crate::phase2a_tests::state();
        let text_reset = fixed_utc(2026, 12, 28, 20, 47);
        fail_with_hint(&st, "src-text", "t-text", json!({"kind":"rateLimited","textResetAt":text_reset.to_rfc3339_opts(SecondsFormat::Millis, true)}), now).await;
        let row = st.db.session_event_summary("src-text").unwrap();
        assert_eq!(row["limitedUntil"], text_reset.to_rfc3339_opts(SecondsFormat::Millis, true));
        assert_eq!(limit_notices(&st, "src-text")[0]["meta"]["source"], "text");
        // The account's own usage reading.
        let (st, _) = crate::phase2a_tests::state();
        let read_reset = fixed_utc(2026, 12, 28, 21, 0);
        let snapshot = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":read_reset.to_rfc3339()},"secondary":null}]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &snapshot, &now.to_rfc3339()).unwrap();
        fail_with_hint(&st, "src-usage", "t-usage", json!({"kind":"rateLimited"}), now).await;
        let row = st.db.session_event_summary("src-usage").unwrap();
        assert_eq!(row["limitedUntil"], read_reset.to_rfc3339_opts(SecondsFormat::Millis, true));
        assert_eq!(limit_notices(&st, "src-usage")[0]["meta"]["source"], "usage");
        assert_eq!(limit_notices(&st, "src-usage")[0]["meta"]["guessed"], false);
        // Unknown: the 1/2/4-hour look-again, marked guessed.
        let (st, _) = crate::phase2a_tests::state();
        fail_with_hint(&st, "src-none", "t-none", json!({"kind":"rateLimited"}), now).await;
        let row = st.db.session_event_summary("src-none").unwrap();
        assert_eq!(row["limitedUntil"], (now + Duration::hours(1)).to_rfc3339_opts(SecondsFormat::Millis, true));
        assert_eq!(row["limitGuessed"], true);
        let notice = limit_notices(&st, "src-none").remove(0);
        assert_eq!((&notice["meta"]["source"], &notice["meta"]["guessed"], &notice["meta"]["resetAt"]), (&json!("none"), &json!(true), &row["limitedUntil"]));
        // An expired structured window never falls back to a stale snapshot.
        let (st, _) = crate::phase2a_tests::state();
        let snapshot = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":read_reset.to_rfc3339()},"secondary":null}]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &snapshot, &now.to_rfc3339()).unwrap();
        fail_with_hint(&st, "src-expired", "t-expired", json!({"kind":"rateLimited","retryAfterSecs":-5}), now).await;
        assert!(st.db.session_event_summary("src-expired").unwrap()["limitedUntil"].is_null());
        assert_eq!(limit_notices(&st, "src-expired")[0]["meta"]["source"], "provider");
    }

    /// Two limited turns in one window update the same notice row: one notice,
    /// its attempts counted, no second notice after the automatic resume fails
    /// straight into the same limit.
    #[tokio::test]
    async fn two_limited_turns_in_one_window_keep_one_notice() {
        let (st, _) = crate::phase2a_tests::state();
        let now = fixed_utc(2026, 12, 28, 17, 27);
        fail_with_hint(&st, "one-notice", "t-one", json!({"kind":"rateLimited","retryAfterSecs":3600}), now).await;
        let first = limit_notices(&st, "one-notice").remove(0);
        assert_eq!(first["content"], "Usage limit reached. It continues when the limit resets.");
        assert_eq!((&first["meta"]["attempts"], &first["meta"]["state"]), (&json!(1), &json!("waiting")));
        sweep_at(&st, now + Duration::seconds(3601)).await;
        assert_eq!(st.db.queue_list("one-notice").unwrap().len(), 1, "the automatic resume is queued");
        let resumed = limit_notices(&st, "one-notice").remove(0);
        assert_eq!((&resumed["id"], &resumed["meta"]["state"]), (&first["id"], &json!("resumed")));
        // The resumed turn runs straight into the same limit.
        fail_with_hint(&st, "one-notice", "t-two", json!({"kind":"rateLimited","retryAfterSecs":0}), now + Duration::seconds(3602)).await;
        let notices = limit_notices(&st, "one-notice");
        assert_eq!(notices.len(), 1, "still one notice: {notices:?}");
        assert_eq!(notices[0]["id"], first["id"]);
        assert_eq!((&notices[0]["meta"]["attempts"], &notices[0]["meta"]["state"]), (&json!(2), &json!("waiting")));
        assert!(notices[0]["content"].as_str().unwrap().chars().all(|ch| !ch.is_ascii_digit()), "no timestamp in the notice text");
    }

    #[tokio::test]
    async fn one_reset_resumes_once_even_after_sleeping_through_it() {
        let (st, _) = crate::phase2a_tests::state();
        let now = fixed_utc(2026, 12, 28, 17, 27);
        fail_with_hint(&st, "slept", "t-slept", json!({"kind":"rateLimited","retryAfterSecs":60}), now).await;
        let woke = now + Duration::hours(6);
        sweep_at(&st, woke).await;
        assert_eq!(st.db.queue_list("slept").unwrap().len(), 1, "once on wake");
        sweep_at(&st, woke + Duration::seconds(1)).await;
        sweep_at(&st, woke + Duration::seconds(2)).await;
        assert_eq!(st.db.queue_list("slept").unwrap().len(), 1, "one reset gives one resume");
        assert_eq!(limit_notices(&st, "slept")[0]["meta"]["state"], "resumed");
    }

    #[tokio::test]
    async fn the_reset_rechecks_the_accounts_usage_reading_first() {
        let (st, _) = crate::phase2a_tests::state();
        let now = fixed_utc(2026, 12, 28, 17, 27);
        fail_with_hint(&st, "reread", "t-reread", json!({"kind":"rateLimited","retryAfterSecs":60}), now).await;
        let later = now + Duration::hours(2);
        let reading = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":later.to_rfc3339()},"secondary":null}]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &reading, &now.to_rfc3339()).unwrap();
        sweep_at(&st, now + Duration::seconds(61)).await;
        assert!(st.db.queue_list("reread").unwrap().is_empty(), "the reading says the window is still blocked");
        assert_eq!(st.db.session_event_summary("reread").unwrap()["limitedUntil"], later.to_rfc3339_opts(SecondsFormat::Millis, true));
        let open = json!({"provider":"codex","limits":[{"primary":{"usedPercent":5,"resetsAt":later.to_rfc3339()},"secondary":null}]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &open, &later.to_rfc3339()).unwrap();
        sweep_at(&st, later + Duration::seconds(1)).await;
        assert_eq!(st.db.queue_list("reread").unwrap().len(), 1, "once the reading says the window opened");
    }

    #[tokio::test]
    async fn a_per_model_limit_never_moves_another_models_conversation() {
        let now = fixed_utc(2026, 12, 29, 10, 0);
        let session_reset = now + Duration::hours(2);
        let opus_reset = now + Duration::days(4);
        let reading = json!({"provider":"claude","limits":[
            {"label":"Claude Code","primary":{"usedPercent":100,"resetsAt":session_reset.to_rfc3339()},"secondary":{"usedPercent":10,"resetsAt":opus_reset.to_rfc3339()}},
            {"label":"Claude Opus","model":"opus","primary":{"usedPercent":100,"resetsAt":opus_reset.to_rfc3339()},"secondary":null}
        ]});
        let (st, _) = crate::phase2a_tests::state();
        for (sid, model) in [
            ("sonnet-conv", Some("claude-sonnet-4-6")),
            ("opus-conv", Some("claude-opus-4-6")),
        ] {
            fail_with_model(&st, sid, "claude", model, json!({"kind":"rateLimited","retryAfterSecs":7200}), now).await;
        }
        st.db.save_quota_snapshot("claude", "", "rt-test", &reading, &now.to_rfc3339()).unwrap();
        sweep_at(&st, session_reset + Duration::seconds(1)).await;
        assert_eq!(st.db.queue_list("sonnet-conv").unwrap().len(), 1, "the Sonnet conversation resumes at the session reset");
        assert!(st.db.queue_list("opus-conv").unwrap().is_empty(), "the Opus conversation waits for its own weekly reset");
        assert_eq!(
            st.db.session_event_summary("opus-conv").unwrap()["limitedUntil"],
            opus_reset.to_rfc3339_opts(SecondsFormat::Millis, true)
        );
        // The Opus weekly window opens: the Opus conversation resumes at its own reset.
        let opened = json!({"provider":"claude","limits":[
            {"label":"Claude Code","primary":{"usedPercent":100,"resetsAt":session_reset.to_rfc3339()},"secondary":{"usedPercent":10,"resetsAt":opus_reset.to_rfc3339()}},
            {"label":"Claude Opus","model":"opus","primary":{"usedPercent":5,"resetsAt":opus_reset.to_rfc3339()},"secondary":null}
        ]});
        st.db.save_quota_snapshot("claude", "", "rt-test", &opened, &opus_reset.to_rfc3339()).unwrap();
        sweep_at(&st, opus_reset + Duration::seconds(1)).await;
        assert_eq!(st.db.queue_list("opus-conv").unwrap().len(), 1, "the Opus conversation resumes once its weekly window opens");
        // An unknown model uses the account-wide limit alone.
        let (st, _) = crate::phase2a_tests::state();
        fail_with_model(&st, "unknown-model", "claude", None, json!({"kind":"rateLimited","retryAfterSecs":7200}), now).await;
        st.db.save_quota_snapshot("claude", "", "rt-test", &reading, &now.to_rfc3339()).unwrap();
        sweep_at(&st, session_reset + Duration::seconds(1)).await;
        assert_eq!(st.db.queue_list("unknown-model").unwrap().len(), 1, "an unknown model uses the account-wide limit only");
    }

    #[tokio::test]
    async fn an_account_weekly_limit_makes_every_model_wait() {
        let now = fixed_utc(2026, 12, 29, 10, 0);
        let session_reset = now + Duration::hours(2);
        let weekly_reset = now + Duration::days(5);
        let (st, _) = crate::phase2a_tests::state();
        for (sid, model) in [
            ("sonnet-weekly", Some("claude-sonnet-4-6")),
            ("opus-weekly", Some("claude-opus-4-6")),
        ] {
            fail_with_model(&st, sid, "claude", model, json!({"kind":"rateLimited","retryAfterSecs":7200}), now).await;
        }
        let reading = json!({"provider":"claude","limits":[
            {"label":"Claude Code","primary":{"usedPercent":100,"resetsAt":session_reset.to_rfc3339()},"secondary":{"usedPercent":100,"resetsAt":weekly_reset.to_rfc3339()}}
        ]});
        st.db.save_quota_snapshot("claude", "", "rt-test", &reading, &now.to_rfc3339()).unwrap();
        sweep_at(&st, session_reset + Duration::seconds(1)).await;
        for sid in ["sonnet-weekly", "opus-weekly"] {
            assert!(st.db.queue_list(sid).unwrap().is_empty(), "{sid} waits for the account-wide weekly reset");
            assert_eq!(
                st.db.session_event_summary(sid).unwrap()["limitedUntil"],
                weekly_reset.to_rfc3339_opts(SecondsFormat::Millis, true),
                "{sid}"
            );
        }
    }

    #[tokio::test]
    async fn a_reading_fetched_before_the_limit_began_never_moves_the_due_time() {
        let now = fixed_utc(2026, 12, 29, 10, 0);
        let due = now + Duration::hours(2);
        let (st, _) = crate::phase2a_tests::state();
        fail_with_hint(&st, "old-reading", "t-old-reading", json!({"kind":"rateLimited","retryAfterSecs":7200}), now).await;
        let old_reading = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":(now + Duration::hours(5)).to_rfc3339()},"secondary":null}]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &old_reading, &(now - Duration::minutes(5)).to_rfc3339()).unwrap();
        sweep_at(&st, due + Duration::seconds(1)).await;
        assert_eq!(st.db.queue_list("old-reading").unwrap().len(), 1, "a reading fetched before the limit began does not hold it back");
    }

    #[tokio::test]
    async fn one_conversation_of_an_account_resumes_first_and_the_rest_after_it_succeeds() {
        let (st, _) = crate::phase2a_tests::state();
        let now = fixed_utc(2026, 12, 28, 17, 27);
        for sid in ["acct-a", "acct-b", "acct-c"] {
            fail_with_hint(&st, sid, &format!("t-{sid}"), json!({"kind":"rateLimited","retryAfterSecs":60}), now).await;
        }
        let due = now + Duration::seconds(61);
        sweep_at(&st, due).await;
        let queued = |sid: &str| st.db.queue_list(sid).unwrap().len();
        let leaders: Vec<&str> = ["acct-a", "acct-b", "acct-c"].into_iter().filter(|sid| queued(sid) == 1).collect();
        assert_eq!(leaders.len(), 1, "one first: {leaders:?}");
        let leader = leaders[0].to_owned();
        sweep_at(&st, due + Duration::seconds(30)).await;
        let queued_count: usize = ["acct-a", "acct-b", "acct-c"].iter().map(|sid| queued(sid)).sum();
        assert_eq!(queued_count, 1, "the rest wait while the first tries");
        // It succeeds; the others follow with a small stagger, not all at once.
        crate::spent_accounts::note_working(&st, &leader);
        sweep_at(&st, Utc::now() + Duration::seconds(10)).await;
        for sid in ["acct-a", "acct-b", "acct-c"] { assert_eq!(queued(sid), 1, "{sid} resumes after the first succeeded"); }
    }

    #[tokio::test]
    async fn the_owners_choice_survives_a_new_episode_and_a_restart_and_beats_the_reset() {
        let dir = std::env::temp_dir().join(format!("retinue-limit-choice-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("retinue.db");
        let sid = "sticky-limit";
        let future = fixed_utc(2030, 1, 1, 0, 0);
        {
            let (st, _) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
            st.db.create_session(sid, "rt-test", "codex", ".", "Sticky").unwrap();
            st.db.watchdog_limit_at(sid, Some(&future.to_rfc3339_opts(SecondsFormat::Millis, true)), false).unwrap();
            assert!(st.db.session_limit_flags(sid).unwrap().0, "the global switch seeds the first episode");
            let off = crate::dispatch(&st, "session.limit.resume", json!({"sessionId":sid,"autoResume":false})).await.unwrap();
            assert_eq!((&off["limitAutoResume"], &off["limitAutoResumeChoice"]), (&json!(false), &json!(false)));
            // A new episode keeps the owner's choice instead of re-seeding it.
            let next = fixed_utc(2030, 2, 1, 0, 0).to_rfc3339_opts(SecondsFormat::Millis, true);
            st.db.watchdog_limit_at(sid, Some(&next), false).unwrap();
            assert!(!st.db.session_limit_flags(sid).unwrap().0, "kept across a new episode");
        }
        // A restart reads the same sticky choice back.
        let (st, _) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
        let row = st.db.session_event_summary(sid).unwrap();
        assert_eq!((&row["limitAutoResume"], &row["limitAutoResumeChoice"]), (&json!(false), &json!(false)));
        // Switching off one second before the reset wins over the due sweep.
        let past = fixed_utc(2020, 1, 1, 0, 0);
        st.db.watchdog_limit_at(sid, Some(&past.to_rfc3339_opts(SecondsFormat::Millis, true)), false).unwrap();
        sweep_at(&st, fixed_utc(2026, 12, 28, 17, 27)).await;
        assert!(st.db.queue_list(sid).unwrap().is_empty(), "the owner's off beats the due sweep");
        // The owner turns it on for this conversation only, while the global switch is off; null follows the global again.
        st.db.set_setting("experimental.resumeAfterUsageLimits", &json!(false)).unwrap();
        let on = crate::dispatch(&st, "session.limit.resume", json!({"sessionId":sid,"autoResume":true})).await.unwrap();
        assert_eq!((&on["limitAutoResume"], &on["limitAutoResumeChoice"]), (&json!(true), &json!(true)));
        sweep_at(&st, fixed_utc(2026, 12, 28, 17, 27)).await;
        assert_eq!(st.db.queue_list(sid).unwrap().len(), 1, "turning it on applies to this conversation alone");
        let following = crate::dispatch(&st, "session.limit.resume", json!({"sessionId":sid,"autoResume":null})).await.unwrap();
        assert_eq!((&following["limitAutoResume"], &following["limitAutoResumeChoice"]), (&json!(false), &Value::Null));
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct QuotaReply {
        calls: std::sync::atomic::AtomicUsize,
        reply: Value,
    }

    #[async_trait::async_trait]
    impl retinue_agent_core::AgentAdapter for QuotaReply {
        async fn probe(&self, _: &retinue_agent_core::RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn new_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::NewSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn resume_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::ResumeSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn prompt(&self, _: &retinue_agent_core::SessionHandle, _: retinue_agent_core::PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn cancel(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn close_session(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn read_account_quota(&self, _: &retinue_agent_core::RuntimeSpec, _: &[(String, String)]) -> Result<Value, retinue_agent_core::AdapterError> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(self.reply.clone())
        }
    }

    /// A fresh reading whose blocked window already passed is refreshed once,
    /// before the guessed look-again; one refresh per decision at most.
    #[tokio::test]
    async fn an_expired_blocked_reading_is_refreshed_once_before_guessing() {
        let now = fixed_utc(2026, 12, 28, 17, 27);
        let expired = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":(now - Duration::seconds(60)).to_rfc3339()},"secondary":null}]});
        let open_reply = json!({"rateLimits":{"primary":{"usedPercent":5,"windowDurationMins":300}}});
        for (reply, expected_source, expected_reset) in [
            (open_reply.clone(), "none", now + Duration::hours(1)),
            (json!({"rateLimits":{"primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":(now + Duration::hours(2)).timestamp()}}}), "usage", now + Duration::hours(2)),
        ] {
            let (mut st, _) = crate::phase2a_tests::state();
            crate::phase2a_tests::online_rt_test(&mut st).await;
            let adapter = std::sync::Arc::new(QuotaReply { calls: Default::default(), reply });
            st.adapters = std::sync::Arc::new(crate::Adapters { acp: st.adapters.acp.clone(), codex: adapter.clone(), claude: st.adapters.claude.clone() });
            st.db.create_session("expired-read", "rt-test", "codex", ".", "Limited").unwrap();
            st.db.save_quota_snapshot("codex", "", "rt-test", &expired, &now.to_rfc3339()).unwrap();
            st.db.create_turn("t-expired", "expired-read").unwrap();
            st.db.merge_turn_data("t-expired", &json!({"hint":{"kind":"rateLimited"}})).unwrap();
            after_failed_turn_at(&st, "expired-read", Some("t-expired"), now).await;
            let notice = limit_notices(&st, "expired-read").remove(0);
            assert_eq!(adapter.calls.load(std::sync::atomic::Ordering::SeqCst), 1, "one refresh per decision");
            assert_eq!(notice["meta"]["source"], expected_source);
            assert_eq!(st.db.session_event_summary("expired-read").unwrap()["limitedUntil"], expected_reset.to_rfc3339_opts(SecondsFormat::Millis, true));
        }
        // A fresh reading with a future blocked window is used without any refresh.
        let (mut st, _) = crate::phase2a_tests::state();
        crate::phase2a_tests::online_rt_test(&mut st).await;
        let adapter = std::sync::Arc::new(QuotaReply { calls: Default::default(), reply: open_reply });
        st.adapters = std::sync::Arc::new(crate::Adapters { acp: st.adapters.acp.clone(), codex: adapter.clone(), claude: st.adapters.claude.clone() });
        let future = json!({"provider":"codex","limits":[{"primary":{"usedPercent":100,"resetsAt":(now + Duration::hours(3)).to_rfc3339()},"secondary":null}]});
        st.db.create_session("future-read", "rt-test", "codex", ".", "Limited").unwrap();
        st.db.save_quota_snapshot("codex", "", "rt-test", &future, &now.to_rfc3339()).unwrap();
        st.db.create_turn("t-future", "future-read").unwrap();
        st.db.merge_turn_data("t-future", &json!({"hint":{"kind":"rateLimited"}})).unwrap();
        after_failed_turn_at(&st, "future-read", Some("t-future"), now).await;
        assert_eq!(adapter.calls.load(std::sync::atomic::Ordering::SeqCst), 0, "a known future reset needs no refresh");
        assert_eq!(limit_notices(&st, "future-read")[0]["meta"]["source"], "usage");
    }

    #[tokio::test]
    async fn a_usage_limit_failed_turn_has_its_own_failure_class() {
        let (st, _) = crate::phase2a_tests::state();
        st.db.create_session("class-session", "rt-test", "codex", ".", "Class").unwrap();
        st.db.create_turn("class-turn", "class-session").unwrap();
        st.db.merge_turn_data("class-turn", &json!({"hint":{"kind":"rateLimited"}})).unwrap();
        assert_eq!(failure_class_for(&st, "class-turn", "provider_error"), "usage_limit");
        assert_eq!(failure_class_for(&st, "class-turn", "unauthenticated"), "unauthenticated", "other classes are kept");
        st.db.create_turn("class-turn-2", "class-session").unwrap();
        st.db.merge_turn_data("class-turn-2", &json!({"hint":{"kind":"overloaded"}})).unwrap();
        assert_eq!(failure_class_for(&st, "class-turn-2", "provider_error"), "provider_error");
    }

    #[tokio::test]
    async fn the_first_snapshot_carries_the_stored_usage_readings() {
        let (st, _) = crate::phase2a_tests::state();
        let reading = json!({"provider":"codex","windows":[]});
        st.db.save_quota_snapshot("codex", "", "rt-test", &reading, "2026-12-28T17:27:00.000Z").unwrap();
        let snapshot = crate::dispatch(&st, "app.snapshot", json!({})).await.unwrap();
        assert_eq!(snapshot["quotas"][0]["provider"], "codex");
        assert_eq!(snapshot["quotas"][0]["fetchedAt"], "2026-12-28T17:27:00.000Z");
    }

    /// No notice text in the daemon holds an ISO timestamp: the scan reads
    /// every production `team::note(` call and refuses timestamp formatting
    /// inside it (the window draws times from structured meta instead).
    #[test]
    fn no_notice_text_holds_an_iso_timestamp() {
        fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return; };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect(&path, out);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
                    if !name.contains("test") { out.push(path); }
                }
            }
        }
        fn has_iso(text: &str) -> bool {
            let bytes = text.as_bytes();
            bytes.windows(11).any(|window| {
                window[0..4].iter().all(u8::is_ascii_digit)
                    && window[4] == b'-'
                    && window[5..7].iter().all(u8::is_ascii_digit)
                    && window[7] == b'-'
                    && window[8..10].iter().all(u8::is_ascii_digit)
                    && window[10] == b'T'
            })
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        collect(&root, &mut files);
        let mut offenders = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let production = text.split("#[cfg(test)]").next().unwrap_or("");
            for anchor in ["team::note(", "limit_notice_upsert("] {
                let mut rest = production;
                while let Some(at) = rest.find(anchor) {
                    let after = &rest[at + anchor.len()..];
                    let snippet = after.split(").await").next().unwrap_or(after);
                    let bounded: String = snippet.chars().take(700).collect();
                    if bounded.contains("to_rfc3339") || bounded.contains("now_rfc3339") || bounded.contains("%Y-") || bounded.contains("%H:%M") || has_iso(&bounded) {
                        offenders.push(format!("{}: {}", file.display(), bounded.chars().take(160).collect::<String>()));
                    }
                    rest = after;
                }
            }
        }
        assert!(offenders.is_empty(), "notice text carries a timestamp: {offenders:?}");
    }
}
