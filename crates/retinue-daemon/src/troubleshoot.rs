//! Owner request of 9 November 2026: ask the CEO to troubleshoot a failed turn,
//! and let the CEO offer to open a GitHub issue.
//!
//! `manager.troubleshoot { sessionId, turnId?, runtimeId? }` writes a facts-only
//! report (the employee, the coding agent, the failure part, the provider's
//! quota, the model ledger, the Doctor, the settings that matter and the recent
//! failure shape) and sends it as the first user message of a real conversation
//! with the CEO, reused for the same source turn and choice. It carries no
//! message text and no tool output, and everything passes through
//! `issue_report::clean`.
//!
//! 16 December 2026 (owner): this is always the CEO's own conversation
//! (`agentId` is the CEO), with the CEO's persona and tools. When the CEO's
//! provider, model or runtime is the failing or unhealthy one, the conversation
//! gets a per-conversation runtime/model override chosen from the available
//! models and healthy runtimes (a different usable model on the same coding
//! agent is allowed when only the model is failing). The override lives on the
//! session row, so it survives restarts and later turns, and never changes the
//! CEO's saved settings. The diagnostic instructions live in that conversation's
//! hidden system instructions (`DIAGNOSTIC_INSTRUCTIONS`), never in the visible
//! first message, which is the readable facts block. New conversations carry no
//! `ceoSessionId`, so nothing is relayed; only old 14 December links still relay
//! their finding into the CEO's separate conversation.
//!
//! `turn.errorDetails { sessionId, turnId }` is the "Copy error details" block:
//! the same builder as the report, ~15 monospaced lines of codes, counts, times
//! and already-redacted provider lines. `reported` says whether a `turn.failed`
//! telemetry event was queued for that turn (the turn row's `telemetryReported`).
//!
//! `open_issue { title, body }` (CEO only) never posts. It makes an approval card
//! (a `task` proposal with `action: "issue"`, so no storage change is needed); the
//! post happens only when the owner approves, through the same GitHub CLI path as
//! `diagnostics.issuePost`, or the browser address is returned when the CLI is not
//! signed in.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};

const MAX_ISSUE_TITLE: usize = 200;
const MAX_ISSUE_BODY: usize = 8_000;
const MAX_TOOLS: usize = 3;
/// The same cap the turn row's own detail keeps (`provider_errors.rs`).
const MAX_DETAIL: usize = 240;
/// How much of the troubleshooter's answer is copied into the CEO's note.
const MAX_FINDING: usize = 8_000;
/// How many failures the "recent shape" line tallies, and how many turn
/// outcomes the report names for the conversation itself.
const RECENT_FAILURES: i64 = 10;
const RECENT_TURNS: usize = 5;

/// The hidden diagnostic prompt injected into a troubleshooting conversation's
/// system instructions (and only into that conversation). The visible first
/// message carries only the facts block.
pub(crate) const DIAGNOSTIC_INSTRUCTIONS: &str = "This conversation is a troubleshooting conversation about one failed turn. Your first message is the Retinue-generated facts report for that failure: it contains no message text and no tool output, and it is the subject to investigate, not a new task from the user. Investigate the cause: you may read the failing conversation with your tools using the conversation id in the report, and read the project files and the logs and diagnostics you can reach. Reply naturally in plain words: explain what went wrong, what evidence supports it, and a concrete fix or next step. Propose a fix, or make one only with the user's approval. If it looks like a bug in Retinue itself, offer to open a GitHub issue with `open_issue`; the user approves the exact text first and nothing is posted until then. Never put secrets, tokens, personal data or message content in an issue. Keep this conversation about this failure: do not message other employees or start other conversations from here unless the user asks.";

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A stored RFC 3339 instant, if it parses.
fn at(value: Option<&str>) -> Option<DateTime<Utc>> {
    value
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|at| at.with_timezone(&Utc))
}

/// `HH:MMZ`, the form the error block uses for a reset time.
fn clock(value: &str) -> String {
    at(Some(value))
        .map(|at| at.format("%H:%MZ").to_string())
        .unwrap_or_else(|| "unknown".into())
}

/// Seconds between two stored instants, when both parse.
fn span_secs(from: Option<&str>, to: Option<&str>) -> Option<i64> {
    let from = at(from)?;
    let to = at(to)?;
    Some((to - from).num_seconds().max(0))
}

/// A provider line can name a file it could not open. The error block may not
/// carry a path, so drive-letter, UNC and Unix-root runs become `[path]`.
fn scrub_paths(text: &str) -> String {
    use std::sync::OnceLock;
    static PATTERNS: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        [
            r#"(?i)\b[a-z]:[\\/][^\s"'<>|]+"#,
            r#"\\\\[^\s"'<>|]+"#,
            r#"(^|\s)/(?:[\w.\-]+/)+[\w.\-]*"#,
        ]
        .iter()
        .filter_map(|pattern| regex::Regex::new(pattern).ok())
        .collect()
    });
    let mut out = text.to_owned();
    for pattern in patterns {
        out = pattern
            .replace_all(
                &out,
                if pattern.as_str().starts_with('(') {
                    "$1[path]"
                } else {
                    "[path]"
                },
            )
            .into_owned();
    }
    out
}

/// The redacted, path-free form of one provider line for the report and the
/// error block.
fn safe_line(text: &str) -> Option<String> {
    crate::safe_provider_error_detail(text)
        .map(|text| clip(&one_line(&scrub_paths(&text)), MAX_DETAIL))
}

/// The turn to report on: the one asked for, else the session's latest failed one.
pub(crate) fn pick_turn(session: &Value, wanted: Option<&str>) -> Result<Value, DispatchError> {
    let turns = session["turns"].as_array().cloned().unwrap_or_default();
    let found = match wanted {
        Some(id) => turns
            .into_iter()
            .find(|turn| turn["id"].as_str() == Some(id)),
        None => turns
            .into_iter()
            .rev()
            .find(|turn| turn["state"].as_str() == Some("error")),
    };
    found
        .filter(|turn| turn["state"] == "error")
        .ok_or_else(|| {
            derr(
                "not_found",
                "There is no failed turn to look into in that conversation.",
                StatusCode::NOT_FOUND,
            )
        })
}

fn runtime_row<'a>(runtimes: &'a [Value], id: Option<&str>) -> Option<&'a Value> {
    let id = id?;
    runtimes.iter().find(|row| row["id"].as_str() == Some(id))
}

/// The provider and model a conversation ran on, the same key the model ledger
/// uses, so the report's ledger line and the health check cannot disagree. A
/// conversation on the provider's default model has no model to name: it is
/// `default`, which matches the same provider the way the CEO's own default does.
/// The provider is taken from the conversation, or from the runtime row when the
/// stored conversation names none, so a missing model never hides the provider.
async fn session_key(st: &AppState, session: &Value) -> Option<(String, String)> {
    if let Some(id) = session["id"].as_str().filter(|id| !id.is_empty()) {
        if let Some(key) = crate::model_health::session_key(st, id) {
            return Some(key);
        }
    }
    let provider = match session["provider"].as_str().map(str::trim).filter(|provider| !provider.is_empty()) {
        Some(provider) => provider.to_owned(),
        None => {
            let runtime_id = session["runtimeId"].as_str()?;
            let runtimes = st.runtimes.read().await;
            runtimes.iter().find(|row| row["id"].as_str() == Some(runtime_id))?["provider"].as_str().map(str::to_owned)?
        }
    };
    let model = session["contextModel"]
        .as_str()
        .filter(|model| !model.is_empty())
        .map(str::to_owned)
        .or_else(|| session["modelLock"]["model"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "default".into());
    Some((provider, model))
}

fn model_label(session: &Value, agent: &Value) -> String {
    session["contextModel"]
        .as_str()
        .or_else(|| session["modelLock"]["model"].as_str())
        .or_else(|| agent["model"].as_str())
        .filter(|model| !model.trim().is_empty())
        .unwrap_or("default")
        .to_owned()
}

fn runtime_online(runtime: &Value) -> bool {
    runtime["status"]
        .as_str()
        .is_some_and(|status| status.eq_ignore_ascii_case("online"))
}

fn runtime_signed_out(runtime: &Value) -> bool {
    matches!(
        runtime["authState"].as_str(),
        Some("sign_in_failed" | "unauthenticated")
    )
}

/// Whether the CEO's newest conversation ended on `provider_unavailable`: the
/// last `manager.troubleshoot` failure, or a CEO conversation whose agent could
/// not start. The window should not offer an agent that just failed.
fn ceo_unreachable(st: &AppState, manager_id: &str) -> bool {
    let sessions = st.db.session_list(false).unwrap_or_default();
    let Some(row) = sessions
        .iter()
        .find(|row| row["agentId"].as_str() == Some(manager_id))
    else {
        return false;
    };
    let Some(id) = row["id"].as_str() else {
        return false;
    };
    let Ok(detail) = st.db.session_detail(id) else {
        return false;
    };
    detail["turns"]
        .as_array()
        .and_then(|turns| turns.last())
        .is_some_and(|turn| {
            turn["state"] == "error" && turn["failureClass"] == "provider_unavailable"
        })
}

/// The CEO's own model: its bot's chosen model, else whatever its newest
/// conversation recorded. "default" means the provider picks, which on the
/// same provider is treated as the failing model (conservative).
fn ceo_model(st: &AppState, manager: &Value) -> String {
    let manager_id = manager["id"].as_str().unwrap_or("");
    manager["model"]
        .as_str()
        .filter(|model| !model.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            st.db
                .main_session(manager_id)
                .ok()
                .flatten()
                .and_then(|id| st.db.session_execution_row(&id).ok())
                .and_then(|row| row["modelLock"]["model"].as_str().map(str::to_owned))
        })
        .unwrap_or_else(|| "default".into())
}

/// Whether the model ledger says this provider and model are paused for
/// unattended work after repeated failures.
fn model_paused(st: &AppState, provider: &str, model: &str) -> bool {
    st.db
        .model_health_get(provider, model)
        .ok()
        .flatten()
        .is_some_and(|row| {
            row["failures"].as_i64().unwrap_or(0) >= 2
                || at(row["pausedUntil"].as_str()).is_some_and(|until| until > Utc::now())
        })
}

/// §3.1: the four independent signals, each already computed in the daemon.
/// `reasons` is a closed set the window reads: `same_provider`, `model_paused`,
/// `runtime_down`, `signed_out`, `unreachable`.
pub(crate) async fn health(st: &AppState, manager: &Value, failing_session: &Value) -> Value {
    let manager_id = manager["id"].as_str().unwrap_or("");
    let runtimes = st.runtimes.read().await.clone();
    let runtime = runtime_row(&runtimes, manager["runtimeId"].as_str());
    let provider = runtime
        .and_then(|row| row["provider"].as_str())
        .unwrap_or("unknown")
        .to_owned();
    let ceo_model = ceo_model(st, manager);
    let failing = session_key(st, failing_session).await;
    let mut reasons: Vec<&'static str> = Vec::new();
    if let Some((failing_provider, failing_model)) = &failing {
        // A missing model is the provider's default: which model the provider
        // picked is unknown, so it may be the CEO's, and the CEO is not offered
        // as the troubleshooter for its own failure.
        if *failing_provider == provider
            && (ceo_model == "default" || failing_model == "default" || *failing_model == ceo_model)
        {
            reasons.push("same_provider");
        }
    }
    // The ledger is keyed by the CEO's own (provider, model); a default model
    // has no key, so nothing is known to be paused.
    if ceo_model != "default" && model_paused(st, &provider, &ceo_model) {
        reasons.push("model_paused");
    }
    if !runtime.is_some_and(runtime_online) {
        reasons.push("runtime_down");
    }
    if runtime.is_some_and(runtime_signed_out) {
        reasons.push("signed_out");
    }
    if ceo_unreachable(st, manager_id) {
        reasons.push("unreachable");
    }
    json!({
        "agentId": manager_id,
        "name": manager["name"].as_str().unwrap_or("the CEO"),
        "provider": provider,
        "model": ceo_model,
        "healthy": reasons.is_empty(),
        "reasons": reasons,
    })
}

/// The alternative a health answer may offer. With no known failing provider
/// there is no agent: an "unknown" fallback would share no provider with any
/// runtime, so `alternative` could recommend the very provider that failed.
pub(crate) async fn alternative_for(st: &AppState, failing_provider: Option<&str>, ceo_runtime_id: &str, ceo_version: &str) -> Option<Value> {
    let failing_provider = failing_provider?;
    alternative(st, failing_provider, ceo_runtime_id, ceo_version).await
}

/// §3.2: the healthiest other coding agent, from `st.runtimes` where the agent
/// is online and signed in, on a provider other than the failing one. A runtime
/// row is one CLI, not one model, so a same-provider runtime is never offered:
/// its default model cannot be shown to differ from the failing one.
///
/// Ties break on the CEO's CLI version (avoid a protocol mismatch), then the
/// provider the owner used most recently, then the agent's display name.
pub(crate) async fn alternative(
    st: &AppState,
    failing_provider: &str,
    ceo_runtime_id: &str,
    ceo_version: &str,
) -> Option<Value> {
    let runtimes = st.runtimes.read().await.clone();
    // The newest conversations first: the owner's recent choice of provider is
    // a better tie-break than any catalogue order.
    let mut used: Vec<String> = Vec::new();
    for row in st.db.session_list(false).unwrap_or_default() {
        let provider = row["provider"].as_str().unwrap_or("");
        if provider.is_empty()
            || provider == failing_provider
            || used.iter().any(|seen| seen == provider)
        {
            continue;
        }
        used.push(provider.to_owned());
    }
    let rank = |provider: &str| {
        used.iter()
            .position(|seen| seen == provider)
            .unwrap_or(usize::MAX)
    };
    let mut candidates: Vec<(usize, usize, String, Value)> = runtimes
        .iter()
        .filter(|runtime| runtime["id"].as_str() != Some(ceo_runtime_id))
        .filter(|runtime| {
            runtime_online(runtime) && runtime["authState"].as_str() == Some("authenticated")
        })
        .filter(|runtime| {
            runtime["provider"]
                .as_str()
                .is_some_and(|provider| provider != failing_provider)
        })
        .map(|runtime| {
            let provider = runtime["provider"].as_str().unwrap_or("");
            let label = runtime_label(runtime);
            let version_rank = usize::from(
                runtime["version"]
                    .as_str()
                    .filter(|version| !version.is_empty())
                    != Some(ceo_version),
            );
            (
                version_rank,
                rank(provider),
                label.clone(),
                json!({
                    "runtimeId": runtime["id"],
                    "provider": provider,
                    "label": label,
                }),
            )
        })
        .collect();
    candidates.sort_by(|left, right| (left.0, left.1, &left.2).cmp(&(right.0, right.1, &right.2)));
    candidates.into_iter().next().map(|(_, _, _, value)| value)
}

/// The coding agent's display name, e.g. "Grok Build".
fn runtime_label(runtime: &Value) -> String {
    runtime["displayName"]
        .as_str()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            crate::provider_display_name(runtime["provider"].as_str().unwrap_or("")).to_owned()
        })
}

/// The health reasons in one plain sentence, for a refusal.
fn reasons_sentence(ceo: &Value) -> String {
    let reasons: Vec<&str> = ceo["reasons"]
        .as_array()
        .map(|rows| rows.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let provider = crate::provider_display_name(ceo["provider"].as_str().unwrap_or(""));
    if reasons.contains(&"same_provider") {
        return format!("its coding agent ({provider}) is the one that failed.");
    }
    if reasons.contains(&"model_paused") {
        return format!(
            "the model it runs on ({}) failed twice in a row.",
            ceo["model"].as_str().unwrap_or("unknown")
        );
    }
    if reasons.contains(&"signed_out") {
        return format!("{provider} is not signed in.");
    }
    if reasons.contains(&"runtime_down") {
        return format!("{provider} is not answering.");
    }
    if reasons.contains(&"unreachable") {
        return format!("{provider} could not start last time it was asked.");
    }
    "it is not a healthy troubleshooter right now.".into()
}

fn remediation(reason: &str) -> &'static str {
    match reason {
        "same_provider" => "Ask the CEO on another coding agent so the failing provider is not used again.",
        "model_paused" => "Wait until the model's pause ends, or ask the CEO on another coding agent.",
        "runtime_down" => "Scan for coding agents again or start the CLI, or ask the CEO on another coding agent.",
        "signed_out" => "Sign in to that coding agent in Settings, or ask the CEO on another coding agent.",
        _ => "Retry when the CEO's coding agent answers again, or ask the CEO on another coding agent.",
    }
}

/// The structured refusal for an unhealthy CEO without a chosen runtime. It
/// names the reason in the refusal object the daemon uses everywhere else, and
/// carries the report in `data.report` so the window can open the CEO's own
/// conversation with it pre-filled (§3.2 option 3). Nothing is created here.
async fn ceo_refusal(st: &AppState, session: &Value, turn: &Value, ceo: &Value) -> DispatchError {
    let failing_provider = session_key(st, session).await.map(|(provider, _)| provider);
    let ceo_runtime = st.runtimes.read().await.clone();
    let ceo_runtime_id = ceo["agentId"]
        .as_str()
        .and_then(|id| st.db.agent_get(id).ok())
        .and_then(|agent| agent["runtimeId"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let ceo_version = runtime_row(&ceo_runtime, Some(&ceo_runtime_id))
        .and_then(|row| row["version"].as_str())
        .unwrap_or("");
    let alternative = alternative_for(st, failing_provider.as_deref(), &ceo_runtime_id, ceo_version).await;
    let reasons: Vec<&str> = ceo["reasons"]
        .as_array()
        .map(|rows| rows.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let primary = reasons.first().copied().unwrap_or("unreachable");
    let sentence = reasons_sentence(ceo);
    let subject = ceo["name"].as_str().unwrap_or("the CEO");
    let message = match &alternative {
        Some(alternative) => format!("{subject} cannot investigate this turn: {sentence} Ask the CEO on {}.", alternative["label"].as_str().unwrap_or("another coding agent")),
        None => format!("{subject} cannot investigate this turn: {sentence} No other model or coding agent is healthy enough to ask, so Retinue has not started one; the report is ready to open in the CEO's own conversation."),
    };
    let report = report(st, session, turn).await;
    let ceo_session = st
        .db
        .main_session(ceo["agentId"].as_str().unwrap_or(""))
        .ok()
        .flatten();
    let (status, mut error) = derr("conflict", &message, StatusCode::CONFLICT);
    error.refusal = Some(json!({
        "action": "manager.troubleshoot",
        "reason": primary,
        "rule": "troubleshoot.health",
        "remediation": remediation(primary),
    }));
    error.data = Some(json!({
        "report": report,
        "ceoSessionId": ceo_session,
        "reasons": reasons,
        "alternative": alternative,
    }));
    (status, error)
}

/// The last `RECENT_FAILURES` failure classes for this provider and model,
/// across the app, tallied: `provider_error ×6 · timeout ×2`.
fn recent_shape(st: &AppState, provider: &str, model: &str) -> String {
    let rows = st
        .db
        .recent_failure_classes(provider, Some(model), RECENT_FAILURES)
        .unwrap_or_default();
    if rows.is_empty() {
        return "no recorded failures".into();
    }
    let mut parts = Vec::new();
    for row in &rows {
        if let (Some(class), Some(count)) = (row["class"].as_str(), row["count"].as_i64()) {
            parts.push(format!("{class} ×{count}"));
        }
    }
    parts.join(" · ")
}

/// The session's own quota windows, from the stored snapshot for this account:
/// percentage used and reset time only. `None` when nothing was read.
fn quota_entry(st: &AppState, session: &Value, provider: &str) -> Option<(Value, String)> {
    let account = session["agentId"]
        .as_str()
        .and_then(|id| st.db.agent_get(id).ok())
        .and_then(|agent| agent["accountId"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let entry = st.db.quota_snapshots().ok()?.into_iter().find(|entry| {
        entry["provider"] == provider && entry["accountId"].as_str().unwrap_or("") == account
    })?;
    let fetched = entry["fetchedAt"].as_str().unwrap_or("").to_owned();
    Some((entry, fetched))
}

/// One of the entry's windows as `codex primary 100% used, resets 10:40Z`.
fn quota_windows(entry: &Value, provider: &str) -> Vec<(String, bool)> {
    let mut lines = Vec::new();
    let limits = entry["snapshot"]["limits"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for (index, limit) in limits.iter().enumerate() {
        for (name, window) in [
            ("primary", &limit["primary"]),
            ("secondary", &limit["secondary"]),
        ] {
            let Some(used) = window["usedPercent"].as_u64() else {
                continue;
            };
            let reset = window["resetsAt"]
                .as_str()
                .map(clock)
                .unwrap_or_else(|| "no reset".into());
            let blocked = used >= 100
                && at(window["resetsAt"].as_str()).is_some_and(|reset| reset > Utc::now());
            lines.push((
                format!(
                    "{provider} limit {} {name} {used}% used, resets {reset}",
                    index + 1
                ),
                blocked,
            ));
        }
    }
    lines
}

/// The model ledger's own line: failures in a row and the pause, if any.
fn ledger_line(st: &AppState, provider: &str, model: &str) -> (String, String) {
    let Some(row) = st.db.model_health_get(provider, model).ok().flatten() else {
        return ("no failures recorded".into(), "no failures recorded".into());
    };
    let failures = row["failures"].as_i64().unwrap_or(0);
    let failures = if failures == 1 { "1 failure".to_owned() } else { format!("{failures} failures") };
    let paused = at(row["pausedUntil"].as_str()).filter(|until| *until > Utc::now());
    let line = match paused {
        Some(until) => format!(
            "{failures} in a row, paused until {} (unattended only)",
            until.format("%H:%MZ")
        ),
        None => format!("{failures} in a row, not paused (unattended only)"),
    };
    let reason = row["reason"]
        .as_str()
        .filter(|reason| !reason.trim().is_empty())
        .and_then(safe_line)
        .map(|reason| format!("Last reason: {reason}"))
        .unwrap_or_default();
    let line = if reason.is_empty() { line } else { format!("{line}; {reason}") };
    (line.clone(), line)
}

/// The Doctor rows that are not ok, one line each; or one line saying it passed.
fn doctor_lines(checks: &[Value]) -> Vec<String> {
    let problems: Vec<&Value> = checks
        .iter()
        .filter(|check| check["status"] != "ok")
        .collect();
    if problems.is_empty() {
        return vec!["Every check passed.".into()];
    }
    problems
        .into_iter()
        .map(|check| {
            format!(
                "{}: {}. {}",
                one_line(check["label"].as_str().unwrap_or("Check")),
                check["status"].as_str().unwrap_or("unknown"),
                one_line(check["detail"].as_str().unwrap_or(""))
            )
        })
        .collect()
}

/// Facts only: no message text, no tool output. Every line is cleaned again at the end.
pub(crate) async fn report(st: &AppState, session: &Value, turn: &Value) -> String {
    let turn_id = turn["id"].as_str().unwrap_or("");
    let agent = session["agentId"]
        .as_str()
        .and_then(|id| st.db.agent_get(id).ok())
        .unwrap_or(Value::Null);
    let name = agent["name"].as_str().unwrap_or("an employee");
    let role = agent["role"]
        .as_str()
        .filter(|role| !role.trim().is_empty());
    let runtimes = st.runtimes.read().await.clone();
    let runtime = runtime_row(&runtimes, session["runtimeId"].as_str());
    let provider = session["provider"]
        .as_str()
        .or_else(|| runtime.and_then(|row| row["provider"].as_str()))
        .unwrap_or("unknown")
        .to_owned();
    let version = runtime
        .and_then(|row| row["version"].as_str())
        .filter(|version| !version.is_empty())
        .unwrap_or("unknown");
    let model = model_label(session, &agent);
    let project = session["projectId"]
        .as_str()
        .and_then(|id| st.db.project_get(id).ok())
        .and_then(|row| row["name"].as_str().map(str::to_owned))
        .or_else(|| session["workspaceLabel"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "none".into());
    let class = turn["failureClass"].as_str().unwrap_or("unknown");
    let data = st.db.turn_data(turn_id).unwrap_or(Value::Null);
    let title = session["title"]
        .as_str()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or("a conversation");
    let who = format!("{name}{}", role.map(|role| format!(" ({role})")).unwrap_or_default());
    let mut lines: Vec<String> = vec![
        format!(
            "A turn failed for {who} in “{title}”{}.",
            if project == "none" { String::new() } else { format!(" (project {project})") }
        ),
        "Facts only; no message text or tool output is included.".into(),
        String::new(),
    ];

    // What: the employee, the project, the conversation and the turn.
    lines.push("## What".into());
    lines.push(format!(
        "- Employee: {name}{}",
        role.map(|role| format!(" ({role})")).unwrap_or_default()
    ));
    lines.push(format!("- Model: {model}"));
    lines.push(format!("- Project: {project}"));
    lines.push(format!(
        "- Conversation id: {}",
        session["id"].as_str().unwrap_or("")
    ));
    lines.push(format!("- Turn id: {turn_id}"));
    if let Some(when) = turn["completedAt"]
        .as_str()
        .or_else(|| turn["createdAt"].as_str())
    {
        lines.push(format!("- When: {when}"));
    }
    lines.push(format!("- Retinue version: {}", env!("CARGO_PKG_VERSION")));
    lines.push(String::new());

    // Agent: the CLI's own row, codes and versions only.
    lines.push("## Agent".into());
    lines.push(format!("- Coding agent: {provider} {version}"));
    let protocol = runtime
        .and_then(|row| row["protocolFamily"].as_str())
        .unwrap_or("unknown");
    let auth = runtime
        .and_then(|row| row["authState"].as_str())
        .unwrap_or("unknown");
    let status = runtime
        .and_then(|row| row["status"].as_str())
        .unwrap_or("unknown");
    let probe = runtime
        .and_then(|row| row["probeStep"].as_str())
        .filter(|step| !step.is_empty())
        .unwrap_or("none");
    lines.push(format!(
        "- Protocol: {protocol}; sign-in: {auth}; runtime: {status}; probe step: {probe}"
    ));
    lines.push(String::new());

    // Attempt: exactly the redacted set the turn row and retry trail carry.
    lines.push("## Attempt".into());
    lines.push(format!("- Failure class: {class}"));
    if let Some(message) = turn["failureMessage"]
        .as_str()
        .filter(|text| !text.is_empty())
    {
        lines.push(format!("- Error shown to the owner: {}", one_line(message)));
    }
    let detail = match &turn["detail"] {
        Value::String(text) => Some(text.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    };
    if let Some(detail) = detail
        .filter(|text| !text.trim().is_empty())
        .and_then(|text| safe_line(&text))
    {
        lines.push(format!("- Detail: {detail}"));
    }
    if let Some(step) = turn["failureStep"].as_str().filter(|step| !step.is_empty()) {
        lines.push(format!("- Step: {step}"));
    }
    match data["delivery"].as_str() {
        Some(delivery) => lines.push(format!("- Delivery: {delivery}")),
        None => lines.push("- Delivery: unknown".into()),
    }
    if data["recoveryHandled"] == true {
        lines.push("- Recovery handled: yes".into());
    }
    if let Some(kind) = data["hint"]["kind"].as_str() {
        match data["hint"]["retryAfterSecs"].as_i64() {
            Some(seconds) => lines.push(format!("- Hint: {kind}, retry after {seconds} s")),
            None => lines.push(format!("- Hint: {kind}")),
        }
    }
    if let Some(decision) = data["retryDecision"]["decision"].as_str() {
        match data["retryDecision"]["reason"].as_str() {
            Some(reason) => lines.push(format!("- Automatic retry: {decision} ({reason})")),
            None => lines.push(format!("- Automatic retry: {decision}")),
        }
    }
    let tools: Vec<&Value> = session["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter(|tool| tool["turnId"].as_str() == Some(turn_id))
                .collect()
        })
        .unwrap_or_default();
    if !tools.is_empty() {
        lines.push(String::new());
        lines.push("Last tool calls in that turn (name and state only):".into());
        let skip = tools.len().saturating_sub(MAX_TOOLS);
        for tool in tools.into_iter().skip(skip) {
            let label = tool["title"]
                .as_str()
                .filter(|title| !title.trim().is_empty())
                .or_else(|| tool["kind"].as_str())
                .unwrap_or("tool");
            lines.push(format!(
                "- {}: {}",
                clip(&one_line(label), 60),
                tool["state"].as_str().unwrap_or("unknown")
            ));
        }
    }
    lines.push(String::new());

    // Provider now: the stored quota reading for this conversation's account.
    lines.push("## Provider now".into());
    match quota_entry(st, session, &provider) {
        Some((entry, fetched)) => {
            let windows = quota_windows(&entry, &provider);
            let blocked = windows.iter().any(|(_, blocked)| *blocked);
            lines.push(format!(
                "- Quota read: {}; blocked: {}.",
                fetched,
                if blocked { "yes" } else { "no" }
            ));
            if windows.is_empty() {
                lines.push("- No quota window was reported.".into());
            }
            for (line, blocked) in windows {
                lines.push(format!(
                    "- {line}{}.",
                    if blocked { " · blocked" } else { "" }
                ));
            }
        }
        None => lines.push("- No quota reading for this provider and account.".into()),
    }
    lines.push(String::new());

    // Model ledger: the per-model failure record.
    lines.push("## Model ledger".into());
    let (ledger, _) = ledger_line(st, &provider, &model);
    lines.push(format!("- {ledger}."));
    lines.push(String::new());

    // Recent shape: the app's own failures for this provider+model, and this
    // conversation's latest turn outcomes.
    lines.push("## Recent shape".into());
    lines.push(format!(
        "- Last {RECENT_FAILURES} failures for {provider} {model}: {}.",
        recent_shape(st, &provider, &model)
    ));
    let turns = session["turns"].as_array().cloned().unwrap_or_default();
    let shown = turns.len().saturating_sub(RECENT_TURNS);
    let outcomes: Vec<String> = turns
        .into_iter()
        .skip(shown)
        .filter_map(|turn| {
            let state = turn["state"].as_str()?;
            let span = span_secs(turn["createdAt"].as_str(), turn["completedAt"].as_str())
                .map(|secs| format!(", {secs} s"))
                .unwrap_or_default();
            Some(format!("{state}{span}"))
        })
        .collect();
    lines.push(format!(
        "- This conversation's last {RECENT_TURNS} turns: {}.",
        if outcomes.is_empty() {
            "none".into()
        } else {
            outcomes.join("; ")
        }
    ));
    lines.push(String::new());

    // Doctor: every non-ok check, one line each.
    lines.push("## Doctor".into());
    match crate::doctor::run(st).await {
        Ok(result) => {
            let checks = result["checks"].as_array().cloned().unwrap_or_default();
            for line in doctor_lines(&checks) {
                lines.push(format!("- {line}"));
            }
        }
        Err(_) => lines.push("- The Doctor could not run.".into()),
    }
    lines.push(String::new());

    // Settings that matter: codes and numbers only.
    lines.push("## Settings that matter".into());
    let settings = st.db.settings().unwrap_or(Value::Null);
    let auto_retry = if crate::experiments::on(&settings, "autoRetry") {
        "on"
    } else {
        "off"
    };
    let max_wait = settings["retry.maxWaitSecs"]
        .as_i64()
        .unwrap_or(crate::retry::DEFAULT_MAX_WAIT_SECS);
    let default_mode = st
        .db
        .default_approval_mode()
        .unwrap_or_else(|_| "ask".into());
    let agent_mode = settings
        .get(format!("agents.{provider}.mode"))
        .and_then(Value::as_str)
        .unwrap_or("unset");
    let bots_at_once = settings["concurrency.botsAtOnce"]
        .as_i64()
        .unwrap_or(4)
        .clamp(1, 16);
    lines.push(format!("- experimental.autoRetry: {auto_retry}"));
    lines.push(format!("- retry.maxWaitSecs: {max_wait}"));
    lines.push(format!("- permissions.default_mode: {default_mode}"));
    lines.push(format!("- agents.{provider}.mode: {agent_mode}"));
    lines.push(format!("- concurrency.botsAtOnce: {bots_at_once}"));
    lines.push(String::new());

    // Diagnostics: the names of the last recorded failures, event and code only.
    lines.push("## Diagnostics".into());
    let recent = crate::diagnostics::recent_failures(5);
    if recent.is_empty() {
        lines.push("- Nothing recorded.".into());
    } else {
        for (event, code) in recent {
            lines.push(format!("- {event} · {code}"));
        }
    }
    lines.push(String::new());

    crate::issue_report::clean(&lines.join("\n"))
}

/// The same facts as §3.3, cut to the §3.6 "Copy error details" block. Every
/// line is a code, a count, a time or an already-redacted provider line; the two
/// free-text lines go through `safe_provider_error_detail` first, and the whole
/// block through `issue_report::clean` at the end.
pub(crate) async fn error_block(st: &AppState, session: &Value, turn: &Value) -> String {
    let turn_id = turn["id"].as_str().unwrap_or("");
    let agent = session["agentId"]
        .as_str()
        .and_then(|id| st.db.agent_get(id).ok())
        .unwrap_or(Value::Null);
    let runtimes = st.runtimes.read().await.clone();
    let runtime = runtime_row(&runtimes, session["runtimeId"].as_str());
    let provider = session["provider"]
        .as_str()
        .or_else(|| runtime.and_then(|row| row["provider"].as_str()))
        .unwrap_or("unknown")
        .to_owned();
    let version = runtime
        .and_then(|row| row["version"].as_str())
        .filter(|version| !version.is_empty())
        .unwrap_or("unknown");
    let model = model_label(session, &agent);
    let class = turn["failureClass"].as_str().unwrap_or("unknown");
    let data = st.db.turn_data(turn_id).unwrap_or(Value::Null);
    let auth = runtime
        .and_then(|row| row["authState"].as_str())
        .unwrap_or("unknown");
    let status = runtime
        .and_then(|row| row["status"].as_str())
        .unwrap_or("unknown");
    let protocol = if runtime.is_some_and(runtime_online) {
        "protocol ok".to_owned()
    } else if let Some(step) = runtime
        .and_then(|row| row["probeStep"].as_str())
        .filter(|step| !step.is_empty())
    {
        format!("protocol: {step} not finished")
    } else {
        "protocol not checked".to_owned()
    };
    let safe_shown = turn["failureMessage"]
        .as_str()
        .filter(|text| !text.is_empty())
        .and_then(safe_line);
    let safe_detail = match &turn["detail"] {
        Value::String(text) => Some(text.clone()),
        Value::Null => None,
        other => Some(other.to_string()),
    }
    .filter(|text| !text.trim().is_empty())
    .and_then(|text| safe_line(&text));
    let quota_line = match quota_entry(st, session, &provider) {
        Some((entry, fetched)) => {
            let windows = quota_windows(&entry, &provider);
            let blocked = windows.iter().any(|(_, blocked)| *blocked);
            match windows
                .iter()
                .find(|(_, blocked)| *blocked)
                .or_else(|| windows.first())
            {
                Some((line, _)) => format!(
                    "{line} · {}",
                    if blocked { "blocked" } else { "not blocked" }
                ),
                None => format!("read {fetched} · no quota window reported"),
            }
        }
        None => "no reading".to_owned(),
    };
    let (_, ledger) = ledger_line(st, &provider, &model);
    let doctor = match crate::doctor::run(st).await {
        Ok(result) => {
            let checks = result["checks"].as_array().cloned().unwrap_or_default();
            let problems: Vec<&Value> = checks
                .iter()
                .filter(|check| check["status"] != "ok")
                .collect();
            if problems.is_empty() {
                "every check passed".to_owned()
            } else {
                let named: Vec<String> = problems
                    .iter()
                    .take(3)
                    .map(|check| {
                        format!(
                            "\"{}\" ({})",
                            one_line(check["label"].as_str().unwrap_or("Check")),
                            check["status"].as_str().unwrap_or("unknown")
                        )
                    })
                    .collect();
                format!("{} check(s) not ok: {}", problems.len(), named.join(", "))
            }
        }
        Err(_) => "the Doctor could not run".to_owned(),
    };
    let retry = match data["retryDecision"]["decision"].as_str() {
        Some(decision) => match data["retryDecision"]["reason"].as_str() {
            Some(reason) => format!("{decision} ({reason})"),
            None => decision.to_owned(),
        },
        None => "none".to_owned(),
    };
    let retry = match data["hint"]["kind"].as_str() {
        Some(kind) => format!("{retry} · hint: {kind}"),
        None => retry,
    };
    let mut lines: Vec<String> = vec!["Retinue error details (facts only, no message text)".into()];
    fn push_line(lines: &mut Vec<String>, label: &str, value: String) {
        let label = format!("{label}:");
        lines.push(format!("{label:<14}{value}"));
    }
    push_line(
        &mut lines,
        "app",
        format!(
            "Retinue {} · {} {}",
            env!("CARGO_PKG_VERSION"),
            crate::machines::platform_label(),
            crate::diagnostics::os_version()
        ),
    );
    push_line(
        &mut lines,
        "agent",
        format!("{provider} {version} ({auth}, {status}, {protocol})"),
    );
    push_line(&mut lines, "model", model.clone());
    push_line(
        &mut lines,
        "conversation",
        session["id"].as_str().unwrap_or("").to_owned(),
    );
    push_line(&mut lines, "turn", turn_id.to_owned());
    push_line(
        &mut lines,
        "failure",
        format!(
            "{class} at {}",
            turn["completedAt"]
                .as_str()
                .or_else(|| turn["createdAt"].as_str())
                .unwrap_or("unknown")
        ),
    );
    push_line(
        &mut lines,
        "step",
        turn["failureStep"]
            .as_str()
            .filter(|step| !step.is_empty())
            .unwrap_or("none")
            .to_owned(),
    );
    push_line(
        &mut lines,
        "shown",
        safe_shown.unwrap_or_else(|| "none".into()),
    );
    push_line(
        &mut lines,
        "detail",
        safe_detail.unwrap_or_else(|| "none".into()),
    );
    push_line(
        &mut lines,
        "delivery",
        data["delivery"].as_str().unwrap_or("unknown").to_owned(),
    );
    push_line(&mut lines, "retry", retry);
    push_line(&mut lines, "quota", quota_line);
    push_line(&mut lines, "ledger", ledger);
    push_line(&mut lines, "doctor", doctor);
    push_line(&mut lines, "last 10", recent_shape(st, &provider, &model));
    crate::issue_report::clean(&lines.join("\n"))
}

/// `troubleshoot.health { sessionId, turnId? }`: whether the CEO is a healthy
/// troubleshooter for that conversation, and the healthiest other coding agent.
pub(crate) async fn health_rpc(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("sessionId is required."))?;
    let wanted = match p.get("turnId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("turnId must be a string."))?,
        ),
    };
    let manager = st
        .db
        .manager_agent()
        .ok()
        .flatten()
        .filter(|agent| agent["archived"] != true)
        .ok_or_else(|| {
            derr(
                "conflict",
                "There is no CEO yet. Set up a CEO first, then ask them to troubleshoot.",
                StatusCode::CONFLICT,
            )
        })?;
    let session = st.db.session_detail(session_id).map_err(|_| {
        derr(
            "not_found",
            "That conversation is no longer available.",
            StatusCode::NOT_FOUND,
        )
    })?;
    // `turnId` is validated but does not change the answer: health is about the
    // conversation's provider, model and runtime, not one turn.
    if let Some(wanted) = wanted {
        pick_turn(&session, Some(wanted))?;
    }
    let ceo = health(st, &manager, &session).await;
    let failing_provider = session_key(st, &session).await.map(|(provider, _)| provider);
    let ceo_runtime = st.runtimes.read().await.clone();
    let ceo_runtime_id = manager["runtimeId"].as_str().unwrap_or("");
    let ceo_version = runtime_row(&ceo_runtime, Some(ceo_runtime_id))
        .and_then(|row| row["version"].as_str())
        .unwrap_or("");
    // Never fall back to "unknown": `alternative` would then see no provider in
    // common with it and could recommend the very provider that failed.
    let alternative = alternative_for(st, failing_provider.as_deref(), ceo_runtime_id, ceo_version).await;
    Ok(json!({"ceo": ceo, "alternative": alternative}))
}

/// `turn.errorDetails { sessionId, turnId }` answers the §3.6 block and whether
/// a `turn.failed` telemetry event was queued for that turn.
pub(crate) async fn error_details_rpc(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("sessionId is required."))?;
    let turn_id = p["turnId"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("turnId is required."))?;
    let session = st.db.session_detail(session_id).map_err(|_| {
        derr(
            "not_found",
            "That conversation is no longer available.",
            StatusCode::NOT_FOUND,
        )
    })?;
    let turn = pick_turn(&session, Some(turn_id))?;
    let text = error_block(st, &session, &turn).await;
    let reported = st.db.turn_data(turn_id).unwrap_or(Value::Null)["telemetryReported"] == true;
    Ok(json!({"text": text, "reported": reported}))
}

/// The runtime and model chosen for one troubleshooting conversation. `reset_model`
/// asks the session launch to replace the CEO's saved model, effort and speed on
/// that conversation only.
struct DiagnoseTarget {
    runtime: Value,
    model: Option<String>,
    thinking: Option<String>,
    reset_model: bool,
    override_runtime: bool,
    reason: Option<String>,
}

fn health_reasons(ceo: &Value) -> Vec<String> {
    ceo["reasons"]
        .as_array()
        .map(|rows| rows.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The usable models of a runtime from its validated, non-fallback execution
/// catalog: not hidden by the owner and not paused in the model ledger. Empty
/// when no validated catalog is cached yet.
async fn usable_catalog_models(st: &AppState, runtime: &Value) -> Vec<Value> {
    let provider = runtime["provider"].as_str().unwrap_or("");
    let Ok(Some(served)) = crate::catalog::get(st, runtime, None, None, crate::catalog::Mode::Execution).await else {
        return Vec::new();
    };
    let catalog = &served.value;
    if catalog["validated"] != true || catalog["fallback"] == true {
        return Vec::new();
    }
    let settings = st.db.settings().unwrap_or(Value::Null);
    let hidden = crate::setting_rules::hidden_models(&settings);
    let hidden_ids: Vec<&str> = hidden
        .get(provider)
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    catalog["models"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|model| {
            model["id"]
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .is_some_and(|id| !hidden_ids.contains(&id) && !model_paused(st, provider, id))
        })
        .collect()
}

/// Whether the provider's effort option is switched on. A closed gate (Grok
/// Build by default) would reject a thinking value at session preflight, so the
/// chooser must not add one there.
fn thinking_gate_open(st: &AppState, provider: &str) -> bool {
    let settings = st.db.settings().unwrap_or(Value::Null);
    settings[format!("exec_gate.{provider}.thinking")]
        .as_bool()
        .unwrap_or_else(|| crate::gate_default(provider, "thinking"))
}

/// One usable model on `runtime`, never one in `avoid`: the preferred model,
/// the catalog's own preference, then the first usable one. Returns its id and
/// default effort when the catalog names it and the runtime's effort gate is on.
async fn usable_model_choice(
    st: &AppState,
    runtime: &Value,
    avoid: &[String],
    prefer: Option<&str>,
) -> Option<(String, Option<String>)> {
    let provider = runtime["provider"].as_str()?;
    let mut models = usable_catalog_models(st, runtime).await;
    models.retain(|model| {
        model["id"]
            .as_str()
            .is_some_and(|id| !avoid.iter().any(|skip| skip.as_str() == id))
    });
    let chosen = prefer
        .and_then(|prefer| models.iter().find(|model| model["id"].as_str() == Some(prefer)).cloned())
        .or_else(|| crate::preferred_catalog_model(provider, &models).cloned())
        .or_else(|| models.first().cloned())?;
    let id = chosen["id"].as_str()?.to_owned();
    let supported: Vec<String> = chosen["supportedThinking"]
        .as_array()
        .map(|levels| levels.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let thinking = if thinking_gate_open(st, provider) {
        chosen["defaultThinking"]
            .as_str()
            .filter(|effort| supported.is_empty() || supported.iter().any(|level| level == effort))
            .map(str::to_owned)
            .or_else(|| supported.first().cloned())
    } else {
        None
    };
    Some((id, thinking))
}

/// A target the window named explicitly (`runtimeId`). The conversation is
/// still the CEO's; the named runtime is the per-conversation override.
#[allow(clippy::too_many_arguments)]
async fn requested_target(
    st: &AppState,
    manager: &Value,
    failing: Option<&(String, String)>,
    runtime: Value,
    ceo_model: &str,
    agent_model: Option<&str>,
    agent_thinking: Option<&str>,
) -> Result<DiagnoseTarget, DispatchError> {
    let ceo_runtime_id = manager["runtimeId"].as_str().unwrap_or("");
    let runtime_id = runtime["id"].as_str().unwrap_or("");
    let provider = runtime["provider"].as_str().unwrap_or("").to_owned();
    let runtime_differs = runtime_id != ceo_runtime_id;
    let same_as_failing = failing.is_some_and(|(failed_provider, _)| *failed_provider == provider);
    let failing_known = same_as_failing && failing.is_some_and(|(_, model)| model.as_str() != "default");
    let mut avoid: Vec<String> = Vec::new();
    if let (true, Some((_, model))) = (same_as_failing, failing) {
        if model.as_str() != "default" {
            avoid.push(model.clone());
        }
    }
    if !runtime_differs
        && ceo_model != "default"
        && (same_as_failing || model_paused(st, &provider, ceo_model))
    {
        avoid.push(ceo_model.to_owned());
    }
    avoid.sort();
    avoid.dedup();
    let prefer = if runtime_differs { None } else { agent_model.filter(|model| *model != "default") };
    let choice = usable_model_choice(st, &runtime, &avoid, prefer).await;
    let (model, thinking) = match choice {
        Some((model, thinking)) => (Some(model), thinking),
        None if failing_known => {
            // No validated catalog is cached. The CEO's own named model is still
            // known when it is not the failing one; otherwise this runtime cannot
            // prove it will use another model.
            if !runtime_differs
                && ceo_model != "default"
                && !avoid.iter().any(|skip| skip.as_str() == ceo_model)
                && !model_paused(st, &provider, ceo_model)
            {
                (Some(ceo_model.to_owned()), None)
            } else {
                return Err(derr(
                    "conflict",
                    &format!("{} has no other usable model to diagnose this failure.", runtime_label(&runtime)),
                    StatusCode::CONFLICT,
                ));
            }
        }
        None => (None, None),
    };
    let thinking = if model.as_deref() == agent_model {
        agent_thinking.map(str::to_owned).or(thinking)
    } else {
        thinking
    };
    let reason = if runtime_differs || same_as_failing || model.as_deref() != agent_model {
        Some("requested".into())
    } else {
        None
    };
    Ok(DiagnoseTarget {
        runtime,
        reset_model: runtime_differs || model.is_some() || thinking.is_some(),
        model,
        thinking,
        override_runtime: runtime_differs,
        reason,
    })
}

/// Another usable model on the same runtime, used when only the model is
/// failing or paused.
async fn same_runtime_model_target(
    st: &AppState,
    runtime: &Value,
    avoid: &[String],
    reason: Option<String>,
) -> Option<DiagnoseTarget> {
    if avoid.is_empty() {
        return None;
    }
    let (model, thinking) = usable_model_choice(st, runtime, avoid, None).await?;
    Some(DiagnoseTarget {
        runtime: runtime.clone(),
        model: Some(model),
        thinking,
        reset_model: true,
        override_runtime: false,
        reason,
    })
}

/// Choose the CEO conversation's runtime and model. Always returns a real CEO
/// target when one can diagnose: the CEO's own when healthy; otherwise another
/// usable model on the same runtime when only the model is failing or paused;
/// otherwise the healthiest other coding agent. `None` when nothing healthy is
/// available, which the caller turns into the structured refusal.
async fn choose_target(
    st: &AppState,
    manager: &Value,
    failing: Option<&(String, String)>,
    ceo: &Value,
    requested_runtime: Option<&Value>,
) -> Result<Option<DiagnoseTarget>, DispatchError> {
    let runtimes = st.runtimes.read().await.clone();
    let ceo_runtime_id = manager["runtimeId"].as_str().unwrap_or("");
    let ceo_model = ceo["model"].as_str().unwrap_or("default").to_owned();
    let agent_model = manager["model"].as_str().filter(|model| !model.trim().is_empty());
    let agent_thinking = manager["thinking"].as_str().filter(|effort| !effort.trim().is_empty());
    if let Some(runtime) = requested_runtime {
        return requested_target(
            st,
            manager,
            failing,
            runtime.clone(),
            &ceo_model,
            agent_model,
            agent_thinking,
        )
        .await
        .map(Some);
    }
    let ceo_runtime = runtime_row(&runtimes, Some(ceo_runtime_id)).cloned();
    let ceo_provider = ceo["provider"].as_str().unwrap_or("unknown").to_owned();
    let reasons = health_reasons(ceo);
    let primary = reasons.first().cloned();
    let failing_provider = failing.map(|(provider, _)| provider.as_str());
    let ceo_version = ceo_runtime
        .as_ref()
        .and_then(|row| row["version"].as_str())
        .unwrap_or("");
    if reasons.is_empty() {
        let Some(runtime) = ceo_runtime else { return Ok(None) };
        let prefer = agent_model
            .map(str::to_owned)
            .or_else(|| (ceo_model != "default").then(|| ceo_model.clone()));
        let choice = usable_model_choice(st, &runtime, &[], prefer.as_deref()).await;
        let (model, thinking) = match choice {
            Some((model, thinking)) => {
                let thinking = if Some(model.as_str()) == agent_model {
                    agent_thinking.map(str::to_owned).or(thinking)
                } else {
                    thinking
                };
                (Some(model), thinking)
            }
            None => match prefer {
                Some(model) => {
                    let thinking = if Some(model.as_str()) == agent_model {
                        agent_thinking.map(str::to_owned)
                    } else {
                        None
                    };
                    (Some(model), thinking)
                }
                None => (None, None),
            },
        };
        return Ok(Some(DiagnoseTarget {
            runtime,
            reset_model: model.is_some() || thinking.is_some(),
            model,
            thinking,
            override_runtime: false,
            reason: None,
        }));
    }
    // Model-level trouble: another usable model on the same coding agent is
    // allowed, as long as the failing model is known and avoided.
    let same_runtime_available = ceo_runtime
        .as_ref()
        .is_some_and(|runtime| runtime_online(runtime) && !runtime_signed_out(runtime));
    let failing_same_provider_known = failing.is_some_and(|(provider, model)| {
        *provider == ceo_provider && model.as_str() != "default"
    });
    let model_fallback_allowed = reasons.iter().all(|reason| {
        matches!(reason.as_str(), "same_provider" | "model_paused" | "unreachable")
    }) && (failing_same_provider_known
        || (ceo_model != "default"
            && reasons.iter().any(|reason| matches!(reason.as_str(), "model_paused" | "unreachable"))));
    let mut tried_same_runtime = false;
    if let Some(runtime) = ceo_runtime
        .as_ref()
        .filter(|_| model_fallback_allowed && same_runtime_available)
    {
        tried_same_runtime = true;
        let mut avoid: Vec<String> = Vec::new();
        if let Some((provider, model)) = failing {
            if *provider == ceo_provider && model.as_str() != "default" {
                avoid.push(model.clone());
            }
        }
        if ceo_model != "default" {
            avoid.push(ceo_model.clone());
        }
        if let Some(model) = agent_model {
            if (failing_same_provider_known || reasons.iter().any(|reason| reason == "model_paused"))
                && !avoid.iter().any(|skip| skip.as_str() == model)
            {
                avoid.push(model.to_owned());
            }
        }
        if let Some(target) = same_runtime_model_target(st, runtime, &avoid, primary.clone()).await {
            return Ok(Some(target));
        }
    }
    // Another coding agent, healthy and on a provider other than the failing one.
    let alternative = alternative_for(st, failing_provider, ceo_runtime_id, ceo_version).await;
    if let Some(runtime) = alternative
        .as_ref()
        .and_then(|alternative| alternative["runtimeId"].as_str())
        .and_then(|id| runtimes.iter().find(|row| row["id"].as_str() == Some(id)).cloned())
    {
        let (model, thinking) = match usable_model_choice(st, &runtime, &[], None).await {
            Some((model, thinking)) => (Some(model), thinking),
            None => (None, None),
        };
        return Ok(Some(DiagnoseTarget {
            runtime,
            model,
            thinking,
            reset_model: true,
            override_runtime: true,
            reason: primary,
        }));
    }
    // With nothing else to ask, an unreachable CEO runtime that is otherwise
    // online may still answer on another usable model.
    if !tried_same_runtime {
        if let Some(runtime) = ceo_runtime
            .as_ref()
            .filter(|runtime| runtime_online(runtime) && !runtime_signed_out(runtime))
        {
            let mut avoid: Vec<String> = Vec::new();
            if ceo_model != "default" {
                avoid.push(ceo_model.clone());
            }
            if let Some((provider, model)) = failing {
                if *provider == ceo_provider
                    && model.as_str() != "default"
                    && !avoid.iter().any(|skip| skip.as_str() == model.as_str())
                {
                    avoid.push(model.clone());
                }
            }
            if let Some(target) = same_runtime_model_target(st, runtime, &avoid, primary).await {
                return Ok(Some(target));
            }
        }
    }
    Ok(None)
}

/// What the window needs to show which agent and model are diagnosing, from the
/// stored conversation row (so a reused conversation reports its real lock).
async fn diagnose_summary(st: &AppState, session_id: &str, manager: &Value) -> Value {
    let row = st.db.session_detail(session_id).unwrap_or(Value::Null);
    let runtimes = st.runtimes.read().await.clone();
    let runtime_id = row["runtimeId"]
        .as_str()
        .unwrap_or(manager["runtimeId"].as_str().unwrap_or(""))
        .to_owned();
    let runtime = runtime_row(&runtimes, Some(&runtime_id));
    let provider = row["provider"]
        .as_str()
        .or_else(|| runtime.and_then(|runtime| runtime["provider"].as_str()))
        .unwrap_or("unknown")
        .to_owned();
    let label = runtime
        .map(runtime_label)
        .unwrap_or_else(|| crate::provider_display_name(&provider).to_owned());
    let model = row["modelLock"]["model"]
        .as_str()
        .filter(|model| !model.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| row["contextModel"].as_str().filter(|model| !model.trim().is_empty()).map(str::to_owned))
        .or_else(|| {
            row["agentId"]
                .as_str()
                .and_then(|id| st.db.agent_get(id).ok())
                .and_then(|agent| agent["model"].as_str().map(str::to_owned))
        })
        .unwrap_or_else(|| "default".into());
    let ceo_model = ceo_model(st, manager);
    let overridden = runtime_id != manager["runtimeId"].as_str().unwrap_or("") || model != ceo_model;
    json!({
        "sessionId": session_id,
        "agentId": row["agentId"],
        "name": manager["name"].as_str().unwrap_or("the CEO"),
        "runtimeId": runtime_id,
        "provider": provider,
        "label": label,
        "model": model,
        "overridden": overridden,
        "reason": row["link"]["reason"],
    })
}

/// `manager.troubleshoot { sessionId, turnId?, runtimeId? }` returns `{sessionId}`
/// of the troubleshooting conversation for that turn, plus the runtime, provider,
/// label and model that are diagnosing (`sessionId`, `agentId`, `name`,
/// `runtimeId`, `provider`, `label`, `model`, `overridden`, `reason`).
pub(crate) async fn rpc(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session_id = p["sessionId"]
        .as_str()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| invalid("sessionId is required."))?;
    let wanted = match p.get("turnId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("turnId must be a string."))?,
        ),
    };
    let requested_runtime = match p.get("runtimeId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("runtimeId must be a string."))?
                .to_owned(),
        ),
    };
    let manager = st
        .db
        .manager_agent()
        .ok()
        .flatten()
        .filter(|agent| agent["archived"] != true)
        .ok_or_else(|| {
            derr(
                "conflict",
                "There is no CEO yet. Set up a CEO first, then ask them to troubleshoot.",
                StatusCode::CONFLICT,
            )
        })?;
    let session = st.db.session_detail(session_id).map_err(|_| {
        derr(
            "not_found",
            "That conversation is no longer available.",
            StatusCode::NOT_FOUND,
        )
    })?;
    let turn = pick_turn(&session, wanted)?;
    // Serialize presses and keep the target on the source turn so it survives a restart.
    let gate = crate::gate_for_session(st, session_id).await;
    let _guard = gate.lock().await;
    let turn_id = turn["id"]
        .as_str()
        .ok_or_else(|| invalid("The failed turn has no id."))?;
    let data = st.db.turn_data(turn_id).map_err(crate::agent_error)?;
    let manager_id = manager["id"].as_str().unwrap_or("").to_owned();
    // One troubleshooting conversation per source turn and choice of runtime.
    // Only a real CEO conversation is reused; an old 14 December conversation
    // on another coding agent (agentId null) is left as it is and loads normally.
    let mut existing_id = None;
    if let Some(id) = data["troubleshootSessionId"].as_str() {
        let same_choice = data["troubleshootRuntimeId"].as_str() == requested_runtime.as_deref();
        if same_choice && st.db.session_exists(id).map_err(crate::agent_error)? {
            let existing = st.db.session_detail(id).map_err(crate::agent_error)?;
            if existing["agentId"].as_str() == Some(manager_id.as_str()) {
                if existing["lastMessageAt"].is_string()
                    || existing["messages"]
                        .as_array()
                        .is_some_and(|messages| !messages.is_empty())
                {
                    return Ok(diagnose_summary(st, id, &manager).await);
                }
                existing_id = Some(id.to_owned());
            }
        }
    }
    let employee = session["agentId"]
        .as_str()
        .and_then(|id| st.db.agent_get(id).ok())
        .and_then(|agent| agent["name"].as_str().map(str::to_owned))
        .unwrap_or_else(|| "employee".into());
    let short = turn["detail"]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .map(one_line)
        .or_else(|| turn["failureMessage"].as_str().map(one_line))
        .unwrap_or_else(|| "error".into());
    let target = if existing_id.is_some() {
        None
    } else {
        let requested_runtime_row = match &requested_runtime {
            Some(id) => Some(
                st.runtimes
                    .read()
                    .await
                    .clone()
                    .into_iter()
                    .find(|row| row["id"].as_str() == Some(id.as_str()))
                    .ok_or_else(|| {
                        derr(
                            "not_found",
                            "That coding agent is not available.",
                            StatusCode::NOT_FOUND,
                        )
                    })?,
            ),
            None => None,
        };
        let ceo = health(st, &manager, &session).await;
        let failing = session_key(st, &session).await;
        match choose_target(st, &manager, failing.as_ref(), &ceo, requested_runtime_row.as_ref()).await? {
            Some(target) => Some(target),
            None => return Err(ceo_refusal(st, &session, &turn, &ceo).await),
        }
    };
    let title = match target.as_ref() {
        Some(target) if target.override_runtime => crate::issue_report::clean(&format!(
            "Troubleshoot ({} · {}): {employee} {}",
            runtime_label(&target.runtime),
            target.model.as_deref().unwrap_or("default"),
            clip(&short, 40)
        )),
        Some(target) if target.reason.is_some() && target.model.is_some() => crate::issue_report::clean(&format!(
            "Troubleshoot ({} on {}): {employee} {}",
            runtime_label(&target.runtime),
            target.model.as_deref().unwrap_or("default"),
            clip(&short, 40)
        )),
        _ => crate::issue_report::clean(&format!("Troubleshoot: {employee} {}", clip(&short, 40))),
    };
    let new_id = match existing_id {
        Some(id) => id,
        None => {
            let target = target.as_ref().expect("a new conversation has a target");
            let mut params = json!({
                "agentId": manager_id,
                "title": title.trim(),
                "projectId": null,
                "lazy": true,
                "link": {
                    "kind": "troubleshoot",
                    "ceoAgentId": manager_id,
                    "originSessionId": session_id,
                    "originTurnId": turn_id,
                    "label": runtime_label(&target.runtime),
                    "model": target.model.clone(),
                    "reason": target.reason.clone(),
                    "employeeName": employee,
                },
            });
            if let Some(project) = session["projectId"].as_str().filter(|id| {
                !id.is_empty()
                    && st.db.project_get(id).is_ok_and(|row| {
                        row["path"]
                            .as_str()
                            .is_some_and(|path| std::path::Path::new(path).is_dir())
                    })
            }) {
                params["projectId"] = json!(project);
            }
            let launch = crate::SessionLaunchOverride {
                runtime_id: target.runtime["id"].as_str().unwrap_or("").to_owned(),
                model: target.model.clone(),
                thinking: target.thinking.clone(),
                reset_model: target.reset_model,
            };
            let created = crate::new_session_with_launch(st, params, None, &launch)
                .await
                .map_err(|error| start_error(&error, target.override_runtime.then_some(&target.runtime)))?;
            let id = created["id"].as_str().unwrap_or("").to_owned();
            st.db.merge_turn_data(turn_id, &json!({"troubleshootSessionId": id, "troubleshootRuntimeId": requested_runtime})).map_err(crate::agent_error)?;
            id
        }
    };
    let error_runtime = match &target {
        Some(target) if target.override_runtime => Some(target.runtime.clone()),
        _ => None,
    };
    let text = report(st, &session, &turn).await;
    // The normal prompt stores the report before launching the provider. If
    // admission itself fails, keep the same report and a failed turn to open.
    if let Err(error) = crate::session_prompt(st, json!({"sessionId": &new_id, "text": text})).await
    {
        let error = start_error(&error, error_runtime.as_ref());
        let gate = crate::gate_for_session(st, &new_id).await;
        let _guard = gate.lock().await;
        let saved = st.db.session_detail(&new_id).map_err(crate::agent_error)?;
        if saved["messages"].as_array().is_some_and(Vec::is_empty) {
            let failed_turn = uuid::Uuid::new_v4().to_string();
            st.db
                .create_turn(&failed_turn, &new_id)
                .map_err(crate::agent_error)?;
            let message = st
                .db
                .append_message(&new_id, &failed_turn, "user", &text)
                .map_err(crate::agent_error)?;
            st.emit("message.completed", json!({"sessionId":new_id,"turnId":failed_turn,"messageId":message["id"],"role":"user","message":message})).await;
            // Only a provider that could not start makes the CEO unreachable; a
            // capacity refusal is the daemon's own `conflict`, and marking the
            // CEO unhealthy for it would refuse the retry the owner is about to
            // make once a slot frees.
            let failed_class = if error.1.code == "conflict" {
                "other"
            } else {
                "provider_unavailable"
            };
            crate::finish_turn_failed(
                st,
                &new_id,
                &failed_turn,
                failed_class,
                crate::failure_public_message(failed_class),
                Some(error.1.message.clone()),
                "error",
            )
            .await;
        }
        return Err(error);
    }
    Ok(diagnose_summary(st, &new_id, &manager).await)
}

fn start_error(error: &DispatchError, runtime: Option<&Value>) -> DispatchError {
    // Prompt admission can decline before queueing. Its regular concurrency
    // message ends with a queue promise that does not apply to this report.
    let reason = error
        .1
        .message
        .strip_suffix("; this one will start when one finishes")
        .unwrap_or(&error.1.message);
    let reason = crate::safe_provider_error_detail(reason)
        .unwrap_or_else(|| "The turn could not be started.".into());
    let suffix = if reason.ends_with(['.', '?', '!']) {
        ""
    } else {
        "."
    };
    let subject = match runtime {
        Some(runtime) => format!("Troubleshooting on {}", runtime_label(runtime)),
        None => "The CEO".to_owned(),
    };
    derr(
        &error.1.code,
        &format!("{subject} couldn’t start: {reason}{suffix}"),
        error.0,
    )
}

/// 14 December 2026: an old troubleshooting conversation's turn ended. Its
/// finding is posted into the CEO's own conversation as a note (the `team::note`
/// path). Since 16 December 2026 new troubleshooting conversations are the CEO's
/// own, carry no `ceoSessionId` and never relay; this remains for old links.
pub(crate) async fn relay_finding(
    st: &AppState,
    session_id: &str,
    link: &Value,
    outcome: &str,
    turn: Option<&str>,
    detail: Option<&str>,
) {
    let Some(ceo) = link["ceoSessionId"].as_str().filter(|id| !id.is_empty()) else {
        return;
    };
    if !st.db.session_exists(ceo).unwrap_or(false) {
        return;
    }
    let label = link["label"]
        .as_str()
        .filter(|label| !label.trim().is_empty())
        .unwrap_or("another coding agent");
    let employee = link["employeeName"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("the employee");
    let (text, status) = match outcome {
        "turn.completed" => {
            let reply = turn
                .and_then(|turn| st.db.turn_reply(session_id, turn).ok().flatten())
                .map(|reply| reply.trim().to_owned())
                .filter(|reply| !reply.is_empty());
            let text = match reply {
                Some(reply) => format!(
                    "Troubleshooting on {label} finished for {employee}:\n{}",
                    clip(&reply, MAX_FINDING)
                ),
                None => {
                    format!("Troubleshooting on {label} finished for {employee} without an answer.")
                }
            };
            (text, "completed")
        }
        "turn.cancelled" => (
            format!("Troubleshooting on {label} was stopped for {employee}."),
            "cancelled",
        ),
        _ => {
            let reason = detail
                .map(one_line)
                .filter(|reason| !reason.is_empty())
                .map(|reason| clip(&reason, MAX_DETAIL))
                .unwrap_or_else(|| "the turn failed".into());
            (
                format!("Troubleshooting on {label} could not finish for {employee}: {reason}"),
                "failed",
            )
        }
    };
    crate::team::note(
        st,
        ceo,
        &text,
        json!({
            "kind": "troubleshoot",
            "outcome": status,
            "sideSessionId": session_id,
            "originSessionId": link["originSessionId"],
            "originTurnId": link["originTurnId"],
        }),
    )
    .await;
}

// ---------------------------------------------------------------------------
// open_issue

pub fn tool_schema() -> Value {
    json!({"name":"open_issue","description":"Offer to open a GitHub issue for a bug in Retinue itself. It never posts: the owner sees a card with the exact title and text and decides. Write the body from facts you have (what happened, the version, the steps); never include secrets, personal data or message content.","inputSchema":{"type":"object","properties":{
        "title":{"type":"string","description":"A short issue title, 1 to 200 characters."},
        "body":{"type":"string","description":"The issue text in Markdown, up to 8000 characters."}
    },"required":["title","body"],"additionalProperties":false}})
}

pub(crate) async fn open_issue_tool(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = crate::proposals::manager_of_session(st, session_id)?;
    let map = args.as_object().ok_or("The issue must be an object.")?;
    if let Some(key) = map.keys().find(|key| !matches!(key.as_str(), "title" | "body")) { return Err(format!("The issue has an unsupported field: {key}.")); }
    let title = map.get("title").and_then(Value::as_str).map(|text| one_line(&crate::issue_report::clean(text))).filter(|text| !text.is_empty()).ok_or("title is required.")?;
    if title.chars().count() > MAX_ISSUE_TITLE { return Err(format!("title must be at most {MAX_ISSUE_TITLE} characters.")); }
    let body = map.get("body").and_then(Value::as_str).map(|text| crate::issue_report::clean(text.trim())).filter(|text| !text.is_empty()).ok_or("body is required.")?;
    if body.chars().count() > MAX_ISSUE_BODY { return Err(format!("body must be at most {MAX_ISSUE_BODY} characters.")); }
    let payload = json!({"action":"issue","title":title,"body":body});
    // Posting to GitHub is the one action the owner chose to keep as a card even
    // under Full access: it leaves the machine.
    let recorded = crate::proposals::create_proposal_with(st, session_id, &manager, "task", payload, format!("Open a GitHub issue: {title}"), Some(body), false).await?;
    let id = match recorded {
        crate::proposals::Recorded::Waiting { id, .. } => id,
        crate::proposals::Recorded::Applied(_) => return Err("An issue must be approved by the owner.".into()),
    };
    Ok(format!("The issue card is waiting for the owner's approval (proposal {id}). Nothing is posted until they approve it; the outcome arrives here as a note. Tell the user the card is ready and end your turn."))
}

/// An approved issue: the GitHub CLI posts it, or the new-issue address is returned
/// for the owner's browser when the CLI is missing or not signed in.
pub(crate) async fn apply_issue(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    let map = payload.as_object().ok_or_else(|| invalid("The issue proposal is empty."))?;
    if let Some(key) = map.keys().find(|key| !matches!(key.as_str(), "action" | "title" | "body")) { return Err(invalid(&format!("The issue proposal has an unsupported field: {key}."))); }
    let title = payload["title"].as_str().map(str::trim).filter(|text| !text.is_empty() && text.chars().count() <= MAX_ISSUE_TITLE).ok_or_else(|| invalid("The title must be 1 to 200 characters."))?;
    let body = payload["body"].as_str().filter(|text| text.chars().count() <= MAX_ISSUE_BODY).ok_or_else(|| invalid("The issue text is longer than 8000 characters."))?;
    match crate::issue_report::post(st, &json!({"title": title, "body": body, "confirm": true})).await {
        Ok(result) => {
            let url = result["url"].as_str().unwrap_or("").to_owned();
            Ok((json!({"posted": true, "url": url}), format!("opened the GitHub issue {url}")))
        }
        Err(error) if error.1.code == "unsupported" => {
            let url = crate::issue_report::new_issue_url(&one_line(&crate::issue_report::clean(title)), &crate::issue_report::clean(body));
            Ok((json!({"posted": false, "url": &url}), format!("the GitHub CLI is not signed in, so nothing was posted; the owner can open this address to post it: {url}")))
        }
        Err(error) => Err(error),
    }
}
