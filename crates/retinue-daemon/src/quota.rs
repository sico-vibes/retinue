use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    future::Future,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

pub const QUOTA_POLL_INTERVAL: Duration = Duration::from_secs(5 * 60);
pub const QUOTA_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub const KIND_SESSION: &str = "session";
pub const KIND_WEEKLY: &str = "weekly";
pub const KIND_MONTHLY: &str = "monthly";
pub const KIND_OTHER: &str = "other";

/// One named usage window, modelled on T3 Code's `ServerProviderUsageWindow`
/// (`packages/contracts/src/providerUsageLimits.ts:13-24`): a stable id, the
/// kind, the label, the used percentage, an optional reset time and the
/// window's own length. The window derives a refill (the hatched part) from
/// `remainingPercent`, `resetsAt` and `windowDurationMins`; it is not a
/// forecast and the daemon never sends one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub used_percent: u8,
    pub remaining_percent: u8,
    pub resets_at: Option<String>,
    pub window_duration_mins: Option<u64>,
}

/// The two-position view the current window reads. It is built from the named
/// windows and kept until the window moves to `windows`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuotaLimit {
    pub label: String,
    /// The model family this limit applies to (for example `opus`); absent for
    /// an account-wide limit. A per-model limit never counts for another model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub primary: Option<QuotaWindow>,
    pub secondary: Option<QuotaWindow>,
}

/// One kind of banked reset a provider offers (T3 Code
/// `ServerProviderResetCreditOption`, same file lines 26-34).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResetCreditOption {
    pub credit_id: String,
    pub kind: String,
    pub label: String,
    pub description: String,
    pub available_count: u32,
    pub expires_at: Option<String>,
}

/// T3 Code `ServerProviderResetCredits`, same file lines 36-44.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResetCredits {
    pub available_count: u32,
    pub next_credit_id: Option<String>,
    pub next_expires_at: Option<String>,
    pub options: Vec<ResetCreditOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuota {
    pub provider: String,
    pub runtime_id: String,
    /// The named account the reading followed; empty is the CLI's own default.
    pub account_id: String,
    pub fetched_at: String,
    pub ordinary_usage_allowed: Option<bool>,
    pub windows: Vec<QuotaWindow>,
    pub limits: Vec<QuotaLimit>,
    pub reset_credits: Option<ResetCredits>,
}

fn clamp_percent(value: f64) -> u8 {
    value.clamp(0.0, 100.0).round() as u8
}

fn kind_for_duration(mins: u64) -> &'static str {
    const WEEK: u64 = 7 * 24 * 60;
    const MONTH: u64 = 30 * 24 * 60;
    if mins >= MONTH {
        KIND_MONTHLY
    } else if mins >= WEEK {
        KIND_WEEKLY
    } else {
        KIND_SESSION
    }
}

fn label_for_kind(kind: &str) -> &'static str {
    match kind {
        KIND_SESSION => "Session",
        KIND_WEEKLY => "Weekly",
        KIND_MONTHLY => "Monthly",
        _ => "Quota",
    }
}

fn window(
    id: impl Into<String>,
    kind: impl Into<String>,
    label: impl Into<String>,
    used_percent: u8,
    resets_at: Option<String>,
    window_duration_mins: Option<u64>,
) -> QuotaWindow {
    let used_percent = used_percent.min(100);
    QuotaWindow {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        used_percent,
        remaining_percent: 100 - used_percent,
        resets_at,
        window_duration_mins,
    }
}

fn positioned_limit(label: &str, windows: &[QuotaWindow]) -> QuotaLimit {
    let find = |id: &str| windows.iter().find(|window| window.id == id).cloned();
    QuotaLimit {
        label: label.to_owned(),
        model: None,
        primary: find("primary")
            .or_else(|| find("five_hour"))
            .or_else(|| find("rolling"))
            .or_else(|| find("subscription")),
        secondary: find("secondary").or_else(|| find("seven_day")).or_else(|| find("weekly")),
    }
}

fn rfc3339(value: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|value| value.with_timezone(&Utc).to_rfc3339())
}

fn epoch_seconds(value: &Value) -> Option<String> {
    value
        .as_i64()
        .filter(|seconds| *seconds > 0)
        .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0))
        .map(|time| time.to_rfc3339())
}

fn reset_at(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(value) => rfc3339(value),
        number @ Value::Number(_) => epoch_seconds(number),
        _ => None,
    }
}

fn codex_window(
    id: &str,
    value: &Value,
    fallback_mins: u64,
) -> Option<QuotaWindow> {
    let used = value["usedPercent"].as_f64()?;
    if !used.is_finite() {
        return None;
    }
    let duration = value["windowDurationMins"].as_u64().unwrap_or(fallback_mins);
    let kind = kind_for_duration(duration);
    Some(window(
        id,
        kind,
        label_for_kind(kind),
        clamp_percent(used),
        reset_at(value.get("resetsAt")),
        Some(duration),
    ))
}

pub fn normalize_codex_reset_credits(summary: &Value) -> Option<ResetCredits> {
    if !summary.is_object() {
        return None;
    }
    let available_count = summary["availableCount"]
        .as_u64()
        .unwrap_or(0)
        .min(u32::MAX as u64) as u32;
    let next_expires_at = summary["credits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|credit| credit["status"].as_str() == Some("available"))
        .filter_map(|credit| credit["expiresAt"].as_i64())
        .filter(|seconds| *seconds > 0)
        .min()
        .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0))
        .map(|time| time.to_rfc3339());
    Some(ResetCredits {
        available_count,
        next_credit_id: None,
        next_expires_at,
        options: Vec::new(),
    })
}

/// T3 Code `codexRateLimitsToWindows` (`apps/server/src/provider/codexUsageLimits.ts:59-98`):
/// `primary`/`secondary` are positions; a Free/Go plan reads monthly for the
/// first and weekly for the second when the payload gives no duration.
pub fn normalize_codex_quota(
    runtime_id: &str,
    account_id: &str,
    response: &Value,
    fetched_at: &str,
) -> Option<ProviderQuota> {
    let snapshot = response["rateLimitsByLimitId"]["codex"]
        .as_object()
        .map(|_| &response["rateLimitsByLimitId"]["codex"])
        .or_else(|| response["rateLimits"].as_object().map(|_| &response["rateLimits"]))?;
    let monthly_plan = matches!(snapshot["planType"].as_str(), Some("free") | Some("go"));
    let mut windows = Vec::new();
    if let Some(primary) = codex_window("primary", &snapshot["primary"], if monthly_plan { 30 * 24 * 60 } else { 300 }) {
        windows.push(primary);
    }
    if let Some(secondary) = codex_window("secondary", &snapshot["secondary"], 10_080) {
        windows.push(secondary);
    }
    if let Some(individual) = snapshot["individualLimit"].as_object() {
        if let Some(remaining) = individual["remainingPercent"].as_f64().filter(|value| value.is_finite()) {
            windows.push(window(
                "individual",
                KIND_MONTHLY,
                "Monthly credit limit",
                clamp_percent(100.0 - remaining),
                reset_at(individual.get("resetsAt")),
                None,
            ));
        }
    }
    if windows.is_empty() {
        return None;
    }
    Some(ProviderQuota {
        provider: "codex".into(),
        runtime_id: runtime_id.into(),
        account_id: account_id.into(),
        fetched_at: fetched_at.into(),
        ordinary_usage_allowed: response["ordinaryUsageAllowed"].as_bool(),
        limits: vec![positioned_limit("Codex", &windows)],
        windows,
        reset_credits: response
            .get("rateLimitResetCredits")
            .and_then(normalize_codex_reset_credits)
            .filter(|credits| credits.available_count > 0 || credits.next_expires_at.is_some()),
    })
}

/// T3 Code `claudeResetCreditsToContract`
/// (`apps/server/src/provider/claudeResetCredits.ts:130-178`): only a live,
/// usable, unpaused grant with resets left; the next grant decides whether any
/// count is shown at all, so a payload whose next id is not live reads null.
pub fn normalize_claude_reset_credits(block: &Value, now_ms: i64) -> Option<ResetCredits> {
    if block["eligible"].as_bool() != Some(true) {
        return None;
    }
    let live = block["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|grant| grant["paused"].as_bool() != Some(true))
        .filter(|grant| grant["usable_now"].as_bool() == Some(true))
        .filter(|grant| {
            grant["ends_at"].as_str().is_none_or(|end| {
                DateTime::parse_from_rfc3339(end)
                    .map(|end| end.timestamp_millis() > now_ms)
                    .unwrap_or(false)
            })
        })
        .filter(|grant| grant["id"].as_str().is_some_and(|id| !id.is_empty() && id.len() <= 40))
        .collect::<Vec<_>>();
    let next_id = block["next_grant_id"].as_str();
    let next = next_id.and_then(|id| live.iter().find(|grant| grant["id"].as_str() == Some(id)).copied());
    let next_expires_at = next.and_then(|grant| grant["ends_at"].as_str()).and_then(rfc3339);
    let mut by_kind: HashMap<&'static str, Vec<&Value>> = HashMap::new();
    for grant in &live {
        if grant["resets_left"].as_u64() == Some(0) {
            continue;
        }
        let kind = if grant["gives_back_weekly"].as_bool() == Some(true) {
            "fable"
        } else {
            match grant["type"].as_str() {
                Some("session") => "session",
                Some("weekly") => "weekly",
                Some("full") => "full",
                _ => {
                    let clears = grant["clears"].as_array().cloned().unwrap_or_default();
                    let session = clears.iter().any(|value| value.as_str() == Some("five_hour"));
                    let other = clears.iter().any(|value| value.as_str().is_some_and(|value| value != "five_hour"));
                    if session && !other {
                        "session"
                    } else if other && !session {
                        "weekly"
                    } else {
                        "full"
                    }
                }
            }
        };
        by_kind.entry(kind).or_default().push(grant);
    }
    let mut options = Vec::new();
    for (kind, label, description) in [
        ("session", "5-hour reset", "Refills your 5-hour limit."),
        ("weekly", "Weekly reset", "Refills your weekly limit."),
        (
            "fable",
            "Fable reset",
            "Refills your Fable allowance and gives back what Fable used on your weekly limit. It doesn't reset your whole week.",
        ),
        ("full", "Full reset", "Refills your 5-hour and weekly limits."),
    ] {
        let Some(grants) = by_kind.get(kind) else { continue };
        let Some(target) = grants.first() else { continue };
        let available_count = grants
            .iter()
            .filter_map(|grant| grant["resets_left"].as_u64())
            .sum::<u64>()
            .min(u32::MAX as u64) as u32;
        options.push(ResetCreditOption {
            credit_id: target["id"].as_str().unwrap_or_default().to_owned(),
            kind: kind.to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            available_count,
            expires_at: target["ends_at"].as_str().and_then(rfc3339),
        });
    }
    let available_count = if next.is_some() {
        live.iter()
            .filter_map(|grant| grant["resets_left"].as_u64())
            .sum::<u64>()
            .min(u32::MAX as u64) as u32
    } else {
        0
    };
    Some(ResetCredits {
        available_count,
        next_credit_id: next.and_then(|grant| grant["id"].as_str()).map(str::to_owned),
        next_expires_at,
        options: if next.is_some() { options } else { Vec::new() },
    })
}

/// T3 Code `ServerProviderUsageWindow` kinds for Claude's windows: the
/// five-hour window is a session and every `seven_day` window is weekly.
pub fn normalize_claude_quota(
    runtime_id: &str,
    account_id: &str,
    response: &Value,
    fetched_at: &str,
) -> Option<ProviderQuota> {
    let usage = response;
    let mut windows = Vec::new();
    for (key, id, kind, label, duration) in [
        ("five_hour", "five_hour", KIND_SESSION, "Session", 300),
        ("seven_day", "seven_day", KIND_WEEKLY, "Weekly", 10_080),
        ("seven_day_opus", "seven_day_opus", KIND_WEEKLY, "Weekly", 10_080),
        ("seven_day_sonnet", "seven_day_sonnet", KIND_WEEKLY, "Weekly", 10_080),
        ("seven_day_fable", "seven_day_fable", KIND_WEEKLY, "Weekly", 10_080),
    ] {
        let Some(value) = usage.get(key).and_then(Value::as_object) else { continue };
        let Some(used) = value
            .get("utilization")
            .or_else(|| value.get("percent"))
            .and_then(Value::as_f64)
            .filter(|used| used.is_finite() && (0.0..=100.0).contains(used))
        else {
            continue;
        };
        windows.push(window(
            id,
            kind,
            label,
            clamp_percent(used),
            reset_at(value.get("resets_at").or_else(|| value.get("resetsAt"))),
            Some(duration),
        ));
    }
    if windows.is_empty() {
        return None;
    }
    let mut limits = vec![positioned_limit("Claude Code", &windows)];
    for (id, label, model) in [
        ("seven_day_opus", "Claude Opus", "opus"),
        ("seven_day_sonnet", "Claude Sonnet", "sonnet"),
        ("seven_day_fable", "Claude Fable", "fable"),
    ] {
        if let Some(window) = windows.iter().find(|window| window.id == id) {
            limits.push(QuotaLimit {
                label: label.into(),
                model: Some(model.into()),
                primary: Some(window.clone()),
                secondary: None,
            });
        }
    }
    Some(ProviderQuota {
        provider: "claude".into(),
        runtime_id: runtime_id.into(),
        account_id: account_id.into(),
        fetched_at: fetched_at.into(),
        ordinary_usage_allowed: None,
        windows,
        limits,
        reset_credits: response
            .get("cedar_ember")
            .and_then(|block| normalize_claude_reset_credits(block, Utc::now().timestamp_millis())),
    })
}

pub fn normalize_opencode_go_quota(
    runtime_id: &str,
    account_id: &str,
    response: &Value,
    fetched_at: &str,
) -> Option<ProviderQuota> {
    let usage = response.get("usage")?;
    let mut windows = Vec::new();
    for (key, id, label, duration) in [
        ("rolling", "rolling", "5-hour", 300u64),
        ("weekly", "weekly", "Weekly", 10_080),
        ("monthly", "monthly", "Monthly", 30 * 24 * 60),
    ] {
        let Some(value) = usage.get(key).and_then(Value::as_object) else { continue };
        let Some(mut used) = value
            .get("utilization")
            .or_else(|| value.get("percent"))
            .and_then(Value::as_f64)
            .filter(|used| used.is_finite() && (0.0..=100.0).contains(used))
        else {
            continue;
        };
        if value.get("status").and_then(Value::as_str) == Some("rate-limited") {
            used = 100.0;
        }
        let kind = kind_for_duration(duration);
        windows.push(window(
            id,
            kind,
            label,
            clamp_percent(used),
            reset_at(value.get("resetsAt").or_else(|| value.get("resets_at"))),
            Some(duration),
        ));
    }
    if windows.is_empty() {
        return None;
    }
    let limits = windows
        .iter()
        .map(|window| QuotaLimit {
            label: window.label.clone(),
            model: None,
            primary: Some(window.clone()),
            secondary: None,
        })
        .collect();
    Some(ProviderQuota {
        provider: "opencode".into(),
        runtime_id: runtime_id.into(),
        account_id: account_id.into(),
        fetched_at: fetched_at.into(),
        ordinary_usage_allowed: None,
        windows,
        limits,
        reset_credits: None,
    })
}

fn parse_period_boundary(value: Option<&Value>) -> Option<i64> {
    let value = value?.as_str()?;
    if value != value.trim() || !value.contains('T') {
        return None;
    }
    DateTime::parse_from_rfc3339(value).ok().map(|value| value.timestamp_millis())
}

/// T3 Code `grokUsageResponseToLimits` (`apps/server/src/usage/cliproxyApi.ts:164-189`).
/// The field shape follows T3's billing response; the live `grok usage --json`
/// shape is unverified on this machine, so an unknown shape reads null, never
/// a zero.
pub fn normalize_grok_quota(
    runtime_id: &str,
    account_id: &str,
    response: &Value,
    fetched_at: &str,
) -> Option<ProviderQuota> {
    let config = response.get("config")?;
    let period = config.get("currentPeriod");
    let period_type = period
        .and_then(|period| period["type"].as_str())
        .map(|value| value.trim_start_matches("USAGE_PERIOD_TYPE_"));
    let kind = match period_type {
        Some("WEEKLY") => KIND_WEEKLY,
        Some("MONTHLY") => KIND_MONTHLY,
        _ => KIND_OTHER,
    };
    let start = parse_period_boundary(period.and_then(|period| period.get("start")));
    let end = parse_period_boundary(period.and_then(|period| period.get("end")));
    let duration = match (start, end) {
        (Some(start), Some(end)) if end > start => Some(((end - start) / 60_000) as u64),
        _ => None,
    };
    let mut used = config["creditUsagePercent"].as_f64().filter(|value| value.is_finite());
    if used.is_none() && matches!(kind, KIND_WEEKLY | KIND_MONTHLY) && start.zip(end).is_some_and(|(start, end)| start < end) {
        // Grok omits a zero percentage while keeping the complete period.
        used = Some(0.0);
    }
    let used = used?;
    let resets_at = period
        .and_then(|period| period["end"].as_str())
        .and_then(rfc3339);
    let label = match kind {
        KIND_WEEKLY => "Weekly",
        KIND_MONTHLY => "Monthly",
        _ => "Subscription",
    };
    let window = window(
        "subscription",
        kind,
        label,
        clamp_percent(used),
        resets_at,
        duration,
    );
    Some(ProviderQuota {
        provider: "grok".into(),
        runtime_id: runtime_id.into(),
        account_id: account_id.into(),
        fetched_at: fetched_at.into(),
        ordinary_usage_allowed: None,
        limits: vec![positioned_limit("Grok Build", std::slice::from_ref(&window))],
        windows: vec![window],
        reset_credits: None,
    })
}

/// T3 Code `antigravityUsageOutputToLimits`
/// (`apps/server/src/provider/antigravityUsageLimits.ts:76-117`): `agy usage
/// --json` reports each group's buckets as a remaining fraction; an untouched
/// bucket reports the Unix epoch, which means its reset time is unknown.
pub fn normalize_antigravity_quota(
    runtime_id: &str,
    account_id: &str,
    response: &Value,
    fetched_at: &str,
) -> Option<ProviderQuota> {
    if response["status"].as_str() != Some("SUCCESS") {
        return None;
    }
    let mut windows = Vec::new();
    let mut limits = Vec::new();
    for group in response["command"]["data"]["groups"].as_array().into_iter().flatten() {
        let group_name = group["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
        let mut group_windows = Vec::new();
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(id) = bucket["id"].as_str().filter(|id| !id.is_empty()) else { continue };
            let Some(fraction) = bucket["remaining_fraction"].as_f64().filter(|value| value.is_finite()) else { continue };
            let (kind, window_label, duration) = match bucket["window"].as_str() {
                Some("5h") => (KIND_SESSION, "5-hour", Some(300)),
                Some("weekly") => (KIND_WEEKLY, "Weekly", Some(10_080)),
                _ => (KIND_OTHER, bucket["name"].as_str().unwrap_or("Quota"), None),
            };
            let group_label = group_name.unwrap_or("Antigravity");
            let resets_at = bucket["reset_time"]
                .as_str()
                .and_then(rfc3339)
                .filter(|value| value.get(..10).is_some_and(|date| date != "1970-01-01"));
            group_windows.push(window(
                id,
                kind,
                format!("{group_label} · {window_label}"),
                clamp_percent((1.0 - fraction) * 100.0),
                resets_at,
                duration,
            ));
        }
        if group_windows.is_empty() {
            continue;
        }
        limits.push(QuotaLimit {
            label: group_name.unwrap_or("Antigravity").to_owned(),
            model: None,
            primary: group_windows.first().cloned(),
            secondary: group_windows.get(1).cloned(),
        });
        windows.extend(group_windows);
    }
    if windows.is_empty() {
        return None;
    }
    Some(ProviderQuota {
        provider: "antigravity".into(),
        runtime_id: runtime_id.into(),
        account_id: account_id.into(),
        fetched_at: fetched_at.into(),
        ordinary_usage_allowed: None,
        windows,
        limits,
        reset_credits: None,
    })
}

#[derive(Default)]
struct ProviderPollState {
    in_flight: bool,
    failures: u32,
    retry_at: Option<Instant>,
}

#[derive(Default)]
pub struct QuotaPollGate {
    providers: HashMap<String, ProviderPollState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollFailure {
    Timeout,
    Unavailable,
    Protocol,
    NoCredentials,
    /// The CLI's own answer said nobody is signed in.
    SignedOut,
    Unauthorized,
    NoSubscription,
    /// The owner has not allowed Retinue to read the coding agents' stored
    /// sign-ins, so no credential file was opened at all.
    ReadOff,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PollOutcome<T> {
    Skipped,
    Updated(T),
    Failed {
        failure: PollFailure,
        failure_count: u32,
        backoff: Duration,
    },
}

/// One quick retry after a short failure, before the long backoff starts.
const QUICK_RETRY_DELAY: Duration = Duration::from_millis(300);

pub async fn poll_with_timeout<T, F, Fut>(
    gate: &Mutex<QuotaPollGate>,
    provider: &str,
    timeout: Duration,
    mut fetch: F,
) -> PollOutcome<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, PollFailure>>,
{
    if !gate.lock().await.begin(provider, Instant::now()) {
        return PollOutcome::Skipped;
    }
    let mut result = match tokio::time::timeout(timeout, fetch()).await {
        Ok(Ok(value)) => {
            gate.lock().await.succeed(provider);
            return PollOutcome::Updated(value);
        }
        Ok(Err(failure)) => failure,
        Err(_) => PollFailure::Timeout,
    };
    // Timeout and unavailable are short failures: try once more at once, then
    // fall into the long backoff. Bounded to one retry.
    if matches!(result, PollFailure::Timeout | PollFailure::Unavailable) {
        tokio::time::sleep(QUICK_RETRY_DELAY).await;
        result = match tokio::time::timeout(timeout, fetch()).await {
            Ok(Ok(value)) => {
                gate.lock().await.succeed(provider);
                return PollOutcome::Updated(value);
            }
            Ok(Err(failure)) => failure,
            Err(_) => PollFailure::Timeout,
        };
    }
    let (failure_count, backoff) = gate.lock().await.fail(provider, Instant::now());
    PollOutcome::Failed {
        failure: result,
        failure_count,
        backoff,
    }
}

impl QuotaPollGate {
    pub fn begin(&mut self, provider: &str, now: Instant) -> bool {
        let state = self.providers.entry(provider.to_owned()).or_default();
        if state.in_flight || state.retry_at.is_some_and(|retry_at| now < retry_at) {
            return false;
        }
        state.in_flight = true;
        true
    }

    pub fn succeed(&mut self, provider: &str) {
        let state = self.providers.entry(provider.to_owned()).or_default();
        state.in_flight = false;
        state.failures = 0;
        state.retry_at = None;
    }

    /// A fresh sign-in clears the backoff of its account so the next read runs
    /// at once; an in-flight read is left to finish.
    pub fn clear_retry(&mut self, key: &str) {
        if let Some(state) = self.providers.get_mut(key) {
            state.failures = 0;
            state.retry_at = None;
        }
    }

    pub fn fail(&mut self, provider: &str, now: Instant) -> (u32, Duration) {
        let state = self.providers.entry(provider.to_owned()).or_default();
        state.in_flight = false;
        state.failures = state.failures.saturating_add(1);
        let shift = state.failures.saturating_sub(1).min(5);
        let delay = Duration::from_secs((10u64.saturating_mul(1u64 << shift)).min(300));
        state.retry_at = Some(now + delay);
        (state.failures, delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_quota_normalization_uses_named_windows_and_keeps_unknowns_null() {
        let quota = normalize_codex_quota("rt-codex", "", &json!({
            "ordinaryUsageAllowed": true,
            "accountId": "must-not-be-copied",
            "rateLimitsByLimitId": {
                "codex": {
                    "primary": {"usedPercent": 76, "resetsAt": 1790000000, "windowDurationMins": 300},
                    "secondary": {"usedPercent": 18, "resetsAt": null, "windowDurationMins": null},
                    "credits": {"balance": "private-credit-value"}
                }
            },
            "rateLimitUpsell": {"accountId": "private"},
            "rateLimitResetCredits": {
                "availableCount": 2,
                "credits": [
                    {"status": "available", "expiresAt": 1790000000},
                    {"status": "used", "expiresAt": 1780000000}
                ]
            }
        }), "2026-10-05T00:00:00Z").unwrap();
        assert_eq!(quota.provider, "codex");
        assert_eq!(quota.runtime_id, "rt-codex");
        assert_eq!(quota.account_id, "");
        assert_eq!(quota.ordinary_usage_allowed, Some(true));
        assert_eq!(quota.windows[0].id, "primary");
        assert_eq!(quota.windows[0].kind, "session");
        assert_eq!(quota.windows[0].used_percent, 76);
        assert_eq!(quota.windows[0].remaining_percent, 24);
        assert_eq!(quota.windows[0].window_duration_mins, Some(300));
        assert!(quota.windows[0].resets_at.is_some());
        assert_eq!(quota.windows[1].resets_at, None);
        let credits = quota.reset_credits.as_ref().unwrap();
        assert_eq!(credits.available_count, 2);
        assert!(credits.next_expires_at.is_some());
        let normalized = serde_json::to_string(&quota).unwrap();
        assert!(!normalized.contains("must-not-be-copied"));
        assert!(!normalized.contains("private-credit-value"));
    }

    #[test]
    fn codex_free_plan_reads_a_monthly_first_window() {
        let quota = normalize_codex_quota("rt", "", &json!({
            "rateLimits": {
                "planType": "free",
                "primary": {"usedPercent": 12},
                "secondary": {"usedPercent": 30}
            }
        }), "now").unwrap();
        assert_eq!(quota.windows[0].kind, "monthly");
        assert_eq!(quota.windows[0].window_duration_mins, Some(30 * 24 * 60));
        assert_eq!(quota.windows[1].kind, "weekly");
    }

    #[test]
    fn claude_oauth_usage_normalizes_only_quota_fields() {
        let quota = normalize_claude_quota(
            "rt-claude",
            "acct-1",
            &json!({
                "five_hour": {"utilization": 35.4, "resets_at": "2026-10-06T14:00:00Z"},
                "seven_day": {"utilization": 61.0, "resets_at": "2026-10-12T12:00:00Z"},
                "seven_day_opus": {"utilization": 20.0, "resets_at": "2026-10-12T12:00:00Z"},
                "extra_usage": {"used_credits": 900, "secret": "must-not-copy"},
                "accountId": "must-not-copy"
            }),
            "2026-10-06T10:00:00Z",
        )
        .unwrap();
        assert_eq!(quota.account_id, "acct-1");
        assert_eq!(quota.limits[0].primary.as_ref().unwrap().used_percent, 35);
        assert_eq!(quota.limits[0].secondary.as_ref().unwrap().used_percent, 61);
        assert_eq!(quota.limits[1].label, "Claude Opus");
        let serialized = serde_json::to_string(&quota).unwrap();
        assert!(!serialized.contains("must-not-copy"));
        assert!(!serialized.contains("used_credits"));
        assert!(normalize_claude_quota(
            "rt",
            "",
            &json!({"five_hour":{"utilization":101,"resets_at":"2026-10-06T14:00:00Z"}}),
            "now"
        )
        .is_none());
    }

    #[test]
    fn claude_reset_credits_follow_t3_grouping_and_live_grants() {
        let now = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        let credits = normalize_claude_reset_credits(&json!({
            "eligible": true,
            "next_grant_id": "grant-session",
            "grants": [
                {"id": "grant-session", "resets_left": 2, "usable_now": true, "type": "session"},
                {"id": "grant-weekly", "resets_left": 1, "usable_now": true, "clears": ["seven_day"]},
                {"id": "grant-fable", "resets_left": 1, "usable_now": true, "gives_back_weekly": true},
                {"id": "grant-paused", "resets_left": 5, "usable_now": true, "paused": true, "type": "full"},
                {"id": "grant-spent", "resets_left": 0, "usable_now": true, "type": "full"}
            ]
        }), now)
        .unwrap();
        assert_eq!(credits.available_count, 4);
        assert_eq!(credits.next_credit_id.as_deref(), Some("grant-session"));
        assert_eq!(credits.options.len(), 3);
        assert_eq!(credits.options[0].kind, "session");
        assert_eq!(credits.options[1].kind, "weekly");
        assert_eq!(credits.options[2].kind, "fable");
        assert_eq!(
            serde_json::to_value(&credits).unwrap()["options"][0]["creditId"],
            "grant-session"
        );
        // No live next grant: no count and no options, never a guess.
        let none = normalize_claude_reset_credits(&json!({
            "eligible": true,
            "next_grant_id": "gone",
            "grants": [{"id": "other", "resets_left": 3, "usable_now": true}]
        }), now)
        .unwrap();
        assert_eq!(none.available_count, 0);
        assert!(none.options.is_empty());
        assert!(normalize_claude_reset_credits(&json!({"eligible": false}), now).is_none());
    }

    #[test]
    fn opencode_go_maps_server_windows_and_rate_limited_status_to_full() {
        let quota = normalize_opencode_go_quota(
            "rt-opencode",
            "",
            &json!({"usage":{
                "rolling":{"status":"rate-limited","percent":99,"resetsAt":"2026-10-06T14:00:00Z"},
                "weekly":{"status":"ok","percent":31,"resetsAt":"2026-10-12T00:00:00Z"},
                "monthly":{"status":"ok","percent":44,"resetsAt":"2026-11-01T00:00:00Z"},
                "private":{"key":"must-not-copy"}
            }}),
            "2026-10-06T10:00:00Z",
        )
        .unwrap();
        assert_eq!(quota.windows.len(), 3);
        assert_eq!(quota.windows[0].used_percent, 100);
        assert_eq!(quota.windows[1].kind, "weekly");
        assert_eq!(quota.windows[1].window_duration_mins, Some(10_080));
        assert_eq!(quota.windows[2].kind, "monthly");
        assert!(!serde_json::to_string(&quota)
            .unwrap()
            .contains("must-not-copy"));
        let partial =
            normalize_opencode_go_quota("rt", "", &json!({"usage":{"weekly":{"percent":10}}}), "now")
                .unwrap();
        assert_eq!(partial.windows[0].used_percent, 10);
        assert_eq!(partial.windows[0].resets_at, None);
    }

    #[test]
    fn grok_billing_shape_maps_period_kind_and_omitted_zero() {
        let quota = normalize_grok_quota("rt-grok", "", &json!({
            "config": {
                "creditUsagePercent": 42.5,
                "currentPeriod": {
                    "type": "USAGE_PERIOD_TYPE_WEEKLY",
                    "start": "2026-12-07T00:00:00Z",
                    "end": "2026-12-14T00:00:00Z"
                }
            }
        }), "2026-12-11T00:00:00Z").unwrap();
        assert_eq!(quota.windows[0].kind, "weekly");
        assert_eq!(quota.windows[0].used_percent, 43);
        assert_eq!(quota.windows[0].window_duration_mins, Some(10_080));
        assert!(quota.windows[0].resets_at.is_some());
        let omitted = normalize_grok_quota("rt", "", &json!({
            "config": {"currentPeriod": {
                "type": "USAGE_PERIOD_TYPE_MONTHLY",
                "start": "2026-12-01T00:00:00Z",
                "end": "2027-01-01T00:00:00Z"
            }}
        }), "now").unwrap();
        assert_eq!(omitted.windows[0].used_percent, 0);
        assert!(normalize_grok_quota("rt", "", &json!({"config": {}}), "now").is_none());
    }

    #[test]
    fn antigravity_usage_shape_maps_groups_buckets_and_epoch_resets() {
        let quota = normalize_antigravity_quota("rt-agy", "", &json!({
            "status": "SUCCESS",
            "command": {"name": "usage", "data": {"groups": [
                {"name": "Gemini", "buckets": [
                    {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.8, "reset_time": "2026-12-11T15:00:00Z"},
                    {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.25, "reset_time": "1970-01-01T00:00:00Z"}
                ]},
                {"name": "Claude/GPT", "buckets": [
                    {"id": "other-5h", "window": "5h", "remaining_fraction": 0.5}
                ]}
            ]}}
        }), "2026-12-11T00:00:00Z").unwrap();
        assert_eq!(quota.windows.len(), 3);
        assert_eq!(quota.windows[0].used_percent, 20);
        assert_eq!(quota.windows[0].label, "Gemini · 5-hour");
        assert!(quota.windows[0].resets_at.is_some());
        assert_eq!(quota.windows[1].used_percent, 75);
        assert_eq!(quota.windows[1].resets_at, None);
        assert_eq!(quota.limits.len(), 2);
        assert_eq!(quota.limits[0].primary.as_ref().unwrap().id, "gemini-5h");
        assert_eq!(quota.limits[0].secondary.as_ref().unwrap().id, "gemini-weekly");
        assert!(normalize_antigravity_quota("rt", "", &json!({"status": "FAILED"}), "now").is_none());
    }

    #[test]
    fn a_failed_or_unknown_reading_is_null_not_zero() {
        assert!(normalize_codex_quota("rt", "", &json!({"rateLimits": {}}), "now").is_none());
        assert!(normalize_opencode_go_quota("rt", "", &json!({"usage": {}}), "now").is_none());
        assert!(normalize_grok_quota("rt", "", &json!({"config": {"creditUsagePercent": null}}), "now").is_none());
        assert!(normalize_antigravity_quota("rt", "", &json!({"status": "SUCCESS"}), "now").is_none());
    }

    #[test]
    fn quota_poll_gate_is_single_flight_and_backoffs_failures() {
        let mut gate = QuotaPollGate::default();
        let now = Instant::now();
        assert!(gate.begin("codex", now));
        assert!(!gate.begin("codex", now));
        assert!(gate.begin("claude", now), "provider gates are independent");
        let (failures, delay) = gate.fail("codex", now);
        assert_eq!(failures, 1);
        assert_eq!(delay, Duration::from_secs(10));
        assert!(!gate.begin("codex", now + Duration::from_secs(9)));
        assert!(gate.begin("codex", now + Duration::from_secs(10)));
        gate.succeed("codex");
        assert!(gate.begin("codex", now + Duration::from_secs(11)));
        let (failures, delay) = gate.fail("codex", now + Duration::from_secs(11));
        assert_eq!(failures, 1, "a success resets the failure backoff");
        assert_eq!(delay, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn quota_poll_wrapper_times_out_and_skips_concurrent_fetches() {
        let gate = std::sync::Arc::new(Mutex::new(QuotaPollGate::default()));
        let first_gate = gate.clone();
        let first = tokio::spawn(async move {
            poll_with_timeout(&first_gate, "codex", Duration::from_millis(60), || async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok::<_, PollFailure>("snapshot")
            })
            .await
        });
        tokio::time::sleep(Duration::from_millis(2)).await;
        let skipped = poll_with_timeout(&gate, "codex", Duration::from_millis(5), || async {
            Ok::<_, PollFailure>("duplicate")
        })
        .await;
        assert_eq!(skipped, PollOutcome::Skipped);
        assert_eq!(first.await.unwrap(), PollOutcome::Updated("snapshot"));

        let timed_out = poll_with_timeout(&gate, "codex", Duration::from_millis(5), || async {
            std::future::pending::<Result<(), PollFailure>>().await
        })
        .await;
        assert!(matches!(
            timed_out,
            PollOutcome::Failed {
                failure: PollFailure::Timeout,
                failure_count: 1,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn a_short_failure_gets_one_quick_retry_before_the_long_backoff() {
        let gate = std::sync::Arc::new(Mutex::new(QuotaPollGate::default()));
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = calls.clone();
        let recovered = poll_with_timeout(&gate, "codex:acct", Duration::from_secs(1), || {
            let attempt = seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move {
                if attempt == 0 { Err(PollFailure::Unavailable) } else { Ok::<_, PollFailure>("snapshot") }
            }
        })
        .await;
        assert_eq!(recovered, PollOutcome::Updated("snapshot"));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2, "one quick retry");
        assert!(gate.lock().await.begin("codex:acct", Instant::now()), "a recovered read leaves no backoff");

        // Bounded: a second short failure falls into the long backoff, with two attempts at most.
        calls.store(0, std::sync::atomic::Ordering::SeqCst);
        let failed = poll_with_timeout(&gate, "claude:acct", Duration::from_millis(5), || {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { std::future::pending::<Result<(), PollFailure>>().await }
        })
        .await;
        assert!(matches!(failed, PollOutcome::Failed { failure: PollFailure::Timeout, failure_count: 1, backoff } if backoff == Duration::from_secs(10)), "{failed:?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2, "exactly one quick retry");
        assert!(!gate.lock().await.begin("claude:acct", Instant::now()), "then the long backoff holds");

        // A failure that is not short is not retried.
        calls.store(0, std::sync::atomic::Ordering::SeqCst);
        let refused = poll_with_timeout(&gate, "opencode:acct", Duration::from_secs(1), || {
            seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { Err::<(), _>(PollFailure::Unauthorized) }
        })
        .await;
        assert!(matches!(refused, PollOutcome::Failed { failure: PollFailure::Unauthorized, .. }), "{refused:?}");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        // A fresh sign-in clears that account's backoff and lets the next read start at once.
        gate.lock().await.clear_retry("claude:acct");
        assert!(gate.lock().await.begin("claude:acct", Instant::now()), "the sign-in clears the backoff");
    }
}
