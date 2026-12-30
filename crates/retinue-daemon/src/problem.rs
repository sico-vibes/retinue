//! One problem object per failed turn.
//!
//! The same pure function builds the object for the `turn.error` event and for
//! the turn rows `session.get` returns, so a row stored before this change gets
//! the same answer on read. `line` is a fixed plain sentence that names the
//! coding agent; provider text, ids, paths, URLs and commands never reach it.
//! Classification reuses `provider_errors.rs` and the shared recovery evidence,
//! never a second provider classifier.

use crate::{
    provider_errors::{failure_detail_and_sign_in, failure_public_message, provider_rpc_text},
    AppState,
};
use chrono::{SecondsFormat, Utc};
use retinue_agent_core::{recovery, RecoveryHintKind};
use serde_json::{json, Value};

/// How many configuration notices one runtime row keeps.
const RUNTIME_NOTICES_LIMIT: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Problem {
    pub code: &'static str,
    pub line: String,
    pub actions: Vec<&'static str>,
    pub retryable: bool,
    pub healing: Option<Healing>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Healing {
    pub state: &'static str,
    pub what: String,
}

impl Problem {
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "line": self.line,
            "actions": self.actions,
            "retryable": self.retryable,
            "healing": self.healing.as_ref().map(|healing| json!({"state": healing.state, "what": healing.what})),
        })
    }
}

fn healing_from(retry_decision: Option<&Value>, delivery: Option<&str>) -> Option<Healing> {
    let decision = retry_decision.and_then(|value| value["decision"].as_str());
    let reason = retry_decision.and_then(|value| value["reason"].as_str());
    if decision == Some("healed") {
        return Some(Healing { state: "healed", what: reason.unwrap_or("Recovered automatically").to_owned() });
    }
    match decision {
        Some("retry") => return Some(Healing { state: "trying", what: "Automatic retry scheduled".into() }),
        Some("limited") => return Some(Healing { state: "trying", what: "Waiting for the usage limit to reset".into() }),
        Some("decline") => {
            let what = match reason {
                Some("permanent_failure") => return None,
                Some("delivery_resent") => "Sending the message again",
                Some("disabled") => "Automatic retry is off",
                Some("not_acknowledged") => "The message may not have reached the agent",
                Some("no_hint") => "No automatic recovery applied",
                Some("auth_required") => "Sign-in is required",
                Some("unknown_reset") => "The limit reset time is unknown",
                Some("too_long") => "The wait is longer than allowed",
                Some("max_attempts") => "The retry limit was reached",
                Some("superseded") => "A newer message replaced it",
                Some("pending_retry") => "A retry was already waiting",
                Some("session_unavailable") => "The conversation was unavailable",
                Some("cancelled") => "The retry was cancelled",
                Some("delivery_unknown") => "The message may have reached the agent",
                Some("usage_limit") => "The usage limit was reached",
                _ => "Automatic retry stopped",
            };
            return Some(Healing { state: "gave_up", what: what.to_owned() });
        }
        _ => {}
    }
    if delivery == Some("absent") {
        return Some(Healing { state: "trying", what: "Sending the message again".into() });
    }
    None
}

fn archived_message(lower: &str) -> bool {
    (lower.contains("thread") || lower.contains("session"))
        && !lower.contains("unarchived")
        && [
            "is archived", "has been archived", "was archived", "archived.",
        ]
        .iter()
        .any(|evidence| lower.contains(evidence))
}

fn missing_session_message(lower: &str) -> bool {
    lower.contains("stored session")
        || lower.contains("provider resume did not initialize")
        || ((lower.contains("thread") || lower.contains("session"))
            && ["not found", "expired", "does not exist", "unknown id", "unknown session", "not loaded"]
                .iter()
                .any(|evidence| lower.contains(evidence)))
}

fn session_expired_sign_in(lower: &str) -> bool {
    (lower.contains("session has expired") || lower.contains("session expired"))
        && ["log in", "login", "sign in", "sign-in", "signed in", "signin"]
            .iter()
            .any(|evidence| lower.contains(evidence))
}

fn context_message(lower: &str) -> bool {
    [
        "context window is full",
        "prompt is too long",
        "maximum context length",
        "context length exceeded",
        "context_exhausted",
        "autocompact is thrashing",
        "resume overflow",
        "thread context overflow",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

fn model_message(lower: &str) -> bool {
    lower.contains("model")
        && [
            "unavailable", "not found", "not available", "no such model", "not recognized",
            "not recognised", "needs update", "unknown model", "invalid model", "unsupported model",
            "model is invalid", "model is unknown", "model is unsupported", "does not support this model",
        ]
        .iter()
        .any(|evidence| lower.contains(evidence))
}

fn missing_agent_message(lower: &str) -> bool {
    [
        "not installed",
        "no longer supported",
        "no such file",
        "cannot find the file",
        "executable not found",
        "could not find the executable",
        "executable is missing",
        "binary is missing",
        "agent is missing",
        "needs an update",
        "version is too old",
        "unsupported version",
        "minimum version",
        "removed provider",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

fn silent_message(lower: &str) -> bool {
    [
        "stopped sending updates",
        "stopped making progress",
        "step timed out",
        "timed out",
        "did not initialize",
        "did not respond",
        "silent",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

fn stopped_message(lower: &str) -> bool {
    [
        "process exited",
        "app-server exited",
        "stream disconnected",
        "connection closed",
        "connection was closed",
        "closed unexpectedly",
        "crashed",
        "stopped unexpectedly",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

fn usage_message(lower: &str) -> bool {
    [
        "usage limit",
        "hit your limit",
        "quota",
        "out of extra usage",
        "session limit",
        "weekly limit",
        "5-hour limit",
        "spend limit",
        "insufficient_quota",
        "insufficient quota",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

fn rate_message(lower: &str) -> bool {
    [
        "rate limit",
        "ratelimited",
        "rate_limit",
        "too many requests",
    ]
    .iter()
    .any(|evidence| lower.contains(evidence))
}

/// The pure mapping from the daemon's failure facts to one owner-facing problem.
pub(crate) fn compute(
    failure_class: &str,
    detail: Option<&str>,
    provider: &str,
    retry_decision: Option<&Value>,
    delivery: Option<&str>,
) -> Problem {
    let agent = retinue_runtime::provider_display_name(provider);
    let (clean_detail, sign_in_from_detail) = match detail.filter(|detail| !detail.trim().is_empty()) {
        Some(raw) => failure_detail_and_sign_in(provider, failure_class, raw),
        None => (None, false),
    };
    let message = clean_detail
        .clone()
        .or_else(|| provider_rpc_text(detail.unwrap_or(""), provider == "opencode"))
        .unwrap_or_default();
    let lower = message.to_ascii_lowercase();
    let evidence = recovery::provider_recovery(&json!({"message": message}));
    let decision = retry_decision.and_then(|value| value["decision"].as_str());
    let reason = retry_decision.and_then(|value| value["reason"].as_str());
    let sign_in = sign_in_from_detail
        || failure_class == "unauthenticated"
        || evidence == Some(RecoveryHintKind::AuthRequired)
        || crate::provider_errors::sign_in_hint(provider, &message).is_some()
        || session_expired_sign_in(&lower);
    let acknowledged = delivery == Some("acknowledged");
    let network = crate::network::is_network_down(&message);
    let certificate = crate::network::certificate_refused(&message);

    let (code, line, actions): (&'static str, String, Vec<&'static str>) = if failure_class == "permission_denied" {
        (
            "permission_denied",
            format!("{agent}: {}", failure_public_message("permission_denied")),
            vec!["open_settings", "retry"],
        )
    } else if archived_message(&lower) {
        (
            "session_archived",
            format!("{agent} could not resume the chat because its saved thread was archived."),
            vec!["retry", "new_conversation"],
        )
    } else if sign_in {
        (
            "signed_out",
            format!("{agent} is signed out and needs you to sign in again."),
            vec!["sign_in", "retry"],
        )
    } else if missing_session_message(&lower) {
        (
            "session_missing",
            format!("{agent} could not find its saved session for this chat."),
            vec!["retry", "new_conversation"],
        )
    } else if failure_class == "context" || context_message(&lower) {
        (
            "context_full",
            format!("{agent}: {}", failure_public_message("context")),
            vec!["new_conversation", "hand_over"],
        )
    } else if failure_class == "history_refused" || recovery::history_refused(&message) {
        (
            "history_refused",
            format!("{agent}: {}", failure_public_message("history_refused")),
            vec!["new_conversation", "retry"],
        )
    } else if network {
        (
            "network_down",
            format!("This computer appears to be offline, so {agent} could not connect."),
            vec!["retry", "open_logs"],
        )
    } else if model_message(&lower) {
        (
            "model_unavailable",
            format!("{agent} does not have the selected model available."),
            vec!["open_settings", "retry"],
        )
    } else if !acknowledged && missing_agent_message(&lower) {
        (
            "agent_missing",
            format!("{agent} is not installed or needs an update."),
            vec!["update_agent", "rescan", "open_settings"],
        )
    } else if failure_class == "usage_limit" || decision == Some("limited") || reason == Some("usage_limit") || usage_message(&lower) {
        (
            "usage_limit",
            format!("{agent} has reached its usage limit."),
            vec!["retry", "open_settings"],
        )
    } else if evidence == Some(RecoveryHintKind::RateLimited) || rate_message(&lower) {
        (
            "rate_limited",
            format!("{agent} is rate limited and could not run this turn."),
            vec!["retry", "open_logs"],
        )
    } else if failure_class == "config_unsupported"
        || lower.contains("requested startup option rejected")
        || lower.contains("requested turn option rejected")
        || lower.contains("execution settings")
        || lower.contains("unsupported capability")
    {
        (
            "settings_refused",
            format!("{agent}: {}", failure_public_message("config_unsupported")),
            vec!["open_settings", "new_conversation", "retry"],
        )
    } else if failure_class == "timeout" || (matches!(failure_class, "other" | "provider_error") && silent_message(&lower)) {
        (
            "agent_silent",
            format!("{agent} stopped responding before finishing."),
            vec!["retry", "open_logs"],
        )
    } else if failure_class == "process_error" || failure_class == "provider_unavailable" || stopped_message(&lower) {
        let line = if failure_class == "provider_unavailable" {
            format!("{agent} could not start for this turn.")
        } else {
            format!("{agent} stopped unexpectedly before finishing.")
        };
        (
            "agent_stopped",
            line,
            if failure_class == "provider_unavailable" {
                vec!["retry", "rescan", "open_settings"]
            } else {
                vec!["retry", "open_logs"]
            },
        )
    } else if delivery == Some("unknown") || reason == Some("delivery_unknown") {
        (
            "delivery_unknown",
            format!("Retinue could not confirm whether {agent} received the message."),
            vec!["retry", "open_logs"],
        )
    } else if failure_class == "provider_error" || evidence == Some(RecoveryHintKind::Overloaded) {
        (
            "provider_error",
            format!("{agent}: {}", failure_public_message("provider_error")),
            vec!["retry", "open_logs"],
        )
    } else {
        (
            "unknown",
            format!("{agent}: {}", failure_public_message("other")),
            vec!["retry", "open_logs"],
        )
    };

    // `update_agent` is only ever offered when the agent is proven missing or
    // too old; a provider that answered a request is never "not available".
    let actions: Vec<&'static str> = actions
        .into_iter()
        .filter(|action| code == "agent_missing" || *action != "update_agent")
        .take(3)
        .collect();
    let retryable = match code {
        "session_archived" | "session_missing" | "rate_limited" | "usage_limit" | "agent_stopped" | "agent_silent" | "network_down" => true,
        "provider_error" => !certificate,
        _ => false,
    } || decision == Some("retry") || decision == Some("limited");
    let healing = healing_from(retry_decision, delivery);
    Problem { code, line: line.chars().take(140).collect(), actions, retryable, healing }
}

/// The `problem` object for a `turn.error` event or a turn row.
pub(crate) fn problem_json(
    failure_class: &str,
    detail: Option<&str>,
    provider: &str,
    retry_decision: Option<&Value>,
    delivery: Option<&str>,
) -> Value {
    compute(failure_class, detail, provider, retry_decision, delivery).to_json()
}

fn detail_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        Value::String(_) | Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// Adds `problem` to each turn row `session.get` returns, computing it from the
/// stored fields so rows written before this change get the same answer. It
/// also marks old provider-notice rows with `meta.noticeKind` without deleting
/// them.
pub(crate) fn decorate_session_row(row: &mut Value, provider: &str) {
    if let Some(messages) = row["messages"].as_array_mut() {
        for message in messages {
            if message["role"].as_str() != Some("notice") {
                continue;
            }
            let content = message["content"].as_str().unwrap_or("").to_owned();
            let kind = retinue_agent_core::notice_kind(&content);
            let Some(meta) = message["meta"].as_object_mut() else { continue };
            if meta.get("kind").and_then(Value::as_str) != Some("provider_notice") {
                continue;
            }
            if meta.get("noticeKind").is_none_or(Value::is_null) {
                meta.insert("noticeKind".into(), json!(kind.as_str()));
            }
        }
    }
    if let Some(turns) = row["turns"].as_array_mut() {
        for turn in turns {
            let state = turn["state"].as_str().unwrap_or("");
            let class = turn["failureClass"].as_str().unwrap_or("");
            let failed = matches!(state, "error" | "failed") || (!class.is_empty() && class != "cancelled");
            if !failed {
                turn["problem"] = Value::Null;
                continue;
            }
            let detail = detail_text(&turn["detail"]);
            let retry = turn.get("retryDecision").filter(|value| !value.is_null());
            let delivery = turn["delivery"].as_str();
            turn["problem"] = problem_json(class, detail.as_deref(), provider, retry, delivery);
        }
    }
}

/// Shortens path tokens in a configuration warning to the file name, so no
/// owner folder path is kept on a runtime row.
pub(crate) fn shorten_home_paths(text: &str) -> String {
    use std::sync::OnceLock;
    static PATHS: OnceLock<regex::Regex> = OnceLock::new();
    let patterns = PATHS.get_or_init(|| {
        regex::Regex::new(r#"(?i)(?:[a-z]:[\\/][^\s"'<>|,;)]*|~[\\/][^\s"'<>|,;)]*|/(?:home|users)/[^\s"'<>|,;)]*)"#).expect("path pattern")
    });
    patterns
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let token = caps[0].trim_end_matches(['.', ',', ';', ':', ')', '"', '\'']);
            let name = token.rsplit(['/', '\\']).next().unwrap_or(token);
            if name.is_empty() { "[path]".to_owned() } else { name.to_owned() }
        })
        .into_owned()
}

/// Keeps one configuration warning per runtime and text, bounded to twenty,
/// persisted on the runtime row and published as `runtime.changed`.
pub(crate) async fn record_runtime_notice(st: &AppState, runtime_id: &str, raw_text: &str) {
    let text: String = shorten_home_paths(raw_text.trim()).chars().take(240).collect();
    if text.is_empty() || runtime_id.is_empty() {
        return;
    }
    let saving = st.db.runtimes().unwrap_or_default();
    let fallback = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == runtime_id).cloned();
    let Some(mut runtime) = saving.into_iter().find(|runtime| runtime["id"] == runtime_id).or(fallback) else { return };
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let mut notices = runtime["notices"].as_array().cloned().unwrap_or_default();
    if let Some(existing) = notices.iter_mut().find(|notice| notice["text"].as_str() == Some(text.as_str())) {
        existing["lastSeenAt"] = json!(now);
    } else {
        notices.push(json!({
            "code": retinue_agent_core::notice_code(&text),
            "text": text,
            "firstSeenAt": now,
            "lastSeenAt": now,
        }));
        if notices.len() > RUNTIME_NOTICES_LIMIT {
            let overflow = notices.len() - RUNTIME_NOTICES_LIMIT;
            notices.drain(0..overflow);
        }
    }
    runtime["notices"] = json!(notices);
    if st.db.upsert_runtime(&runtime).is_err() {
        return;
    }
    crate::runtimes::publish_runtime_value(st, runtime).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use retinue_agent_core::AdapterError;
    use std::sync::Arc;

    type ProblemCase = (&'static str, &'static str, Option<String>, &'static str, Option<&'static str>);

    fn classes() -> Vec<ProblemCase> {
        vec![
            ("session_archived", "config_unsupported", Some(r#"provider rejected execution settings: {"code":-32600,"message":"session 01a2 is archived. Run `codex unarchive 01a2` to unarchive it first."}"#.into()), "codex", Some("acknowledged")),
            ("session_missing", "other", Some("provider rejected the stored session id".into()), "codex", Some("acknowledged")),
            ("session_missing", "other", Some("thread not found".into()), "codex", Some("acknowledged")),
            ("signed_out", "unauthenticated", Some(r#"{"code":-32000,"message":"unauthorized: not signed in"}"#.into()), "claude", Some("acknowledged")),
            ("signed_out", "provider_error", Some("Your session has expired. Please log in again.".into()), "codex", Some("acknowledged")),
            ("signed_out", "unauthenticated", Some("session expired".into()), "claude", Some("acknowledged")),
            ("signed_out", "provider_error", Some("Your session has expired. Please sign in again.".into()), "claude", Some("acknowledged")),
            ("rate_limited", "provider_error", Some("rate limit exceeded: 429 Too Many Requests".into()), "codex", Some("acknowledged")),
            ("usage_limit", "provider_error", Some("You've hit your weekly limit · resets 3pm".into()), "claude", Some("acknowledged")),
            ("usage_limit", "usage_limit", None, "claude", Some("acknowledged")),
            ("usage_limit", "usage_limit", Some("usage limit exceeded".into()), "codex", Some("acknowledged")),
            ("context_full", "context", Some("maximum context length exceeded".into()), "opencode", Some("acknowledged")),
            ("history_refused", "history_refused", Some("No tool call found for function call output with call_id call_1".into()), "codex", Some("acknowledged")),
            ("model_unavailable", "config_unsupported", Some("requested model gpt-old not found".into()), "codex", Some("acknowledged")),
            ("settings_refused", "config_unsupported", Some("requested startup option rejected".into()), "codex", Some("acknowledged")),
            ("agent_missing", "provider_unavailable", Some("runtime is not installed: C:\\Users\\someone\\.codex\\codex.exe".into()), "codex", None),
            ("agent_stopped", "process_error", Some("Codex app-server exited (exit code 23)".into()), "codex", Some("acknowledged")),
            ("agent_silent", "timeout", Some("The agent stopped sending updates, so Retinue closed this turn.".into()), "claude", Some("acknowledged")),
            ("network_down", "provider_error", Some("error sending request: dns error: failed to lookup address information: getaddrinfo failed".into()), "codex", Some("acknowledged")),
            ("permission_denied", "permission_denied", None, "codex", Some("acknowledged")),
            ("delivery_unknown", "provider_error", None, "codex", Some("unknown")),
            ("provider_error", "provider_error", Some("fake failure at https://example.test/a and C:\\secret\\file.txt session-123".into()), "codex", Some("acknowledged")),
            ("unknown", "other", None, "codex", Some("acknowledged")),
            ("unknown", "cancelled", None, "codex", Some("acknowledged")),
            ("unknown", "budget_stop", None, "codex", Some("acknowledged")),
        ]
    }

    #[test]
    fn every_failure_class_has_one_safe_plain_problem_line() {
        for (expected, failure_class, detail, provider, delivery) in classes() {
            let problem = compute(failure_class, detail.as_deref(), provider, None, delivery);
            assert_eq!(problem.code, expected, "{failure_class} {detail:?}");
            assert!(!problem.line.is_empty(), "{expected}");
            assert!(problem.line.chars().count() <= 140, "{expected}: {}", problem.line);
            assert!(problem.line.contains(retinue_runtime::provider_display_name(provider)), "{expected}: names the agent: {}", problem.line);
            assert!(!problem.line.contains('{') && !problem.line.contains('}'), "{expected}: {}", problem.line);
            assert!(!problem.line.contains("C:\\") && !problem.line.contains('/') && !problem.line.contains("http"), "{expected}: {}", problem.line);
            assert!(!problem.line.contains("01a2") && !problem.line.contains("session-123") && !problem.line.contains("codex.exe"), "{expected}: {}", problem.line);
            assert!(!problem.line.contains("unarchive") && !problem.line.contains("`"), "{expected}: {}", problem.line);
            assert!(problem.actions.len() <= 3 && !problem.actions.is_empty(), "{expected}");
            for action in &problem.actions {
                assert!(
                    ["retry", "sign_in", "update_agent", "new_conversation", "hand_over", "open_settings", "open_logs", "rescan"].contains(action),
                    "{expected}: {action}"
                );
            }
            if problem.code != "agent_missing" {
                assert!(!problem.actions.contains(&"update_agent"), "{expected} must not ask to update the agent");
            }
            let json = problem.to_json();
            assert_eq!(json["code"], expected, "{expected}");
            assert!(json["healing"].is_null() || json["healing"]["state"].is_string(), "{expected}");
        }
    }

    #[test]
    fn a_usage_limit_says_the_agent_reached_its_limit() {
        for (failure_class, detail, provider) in [
            ("usage_limit", None, "claude"),
            ("provider_error", Some("You've hit your weekly limit · resets 3pm"), "claude"),
            ("usage_limit", Some("usage limit exceeded"), "codex"),
        ] {
            let problem = compute(failure_class, detail, provider, None, Some("acknowledged"));
            assert_eq!(problem.code, "usage_limit");
            assert_eq!(problem.line, format!("{} has reached its usage limit.", retinue_runtime::provider_display_name(provider)));
            assert_eq!(problem.actions, vec!["retry", "open_settings"]);
        }
    }

    #[test]
    fn an_answered_agent_is_never_reported_as_not_available_or_missing() {
        let archived = compute(
            "config_unsupported",
            Some(r#"provider rejected execution settings: {"code":-32600,"message":"session 01a2 is archived."}"#),
            "codex",
            None,
            Some("acknowledged"),
        );
        assert_eq!(archived.code, "session_archived");
        assert!(!archived.line.contains("not available"), "{}", archived.line);
        assert!(!archived.actions.contains(&"update_agent"), "an answered provider is not old: {:?}", archived.actions);
        let settings = compute(
            crate::provider_errors::adapter_failure_class(&AdapterError::Rejected(r#"{"code":-32600,"message":"requested startup option rejected"}"#.into()), false),
            Some(r#"provider rejected execution settings: {"code":-32600,"message":"requested startup option rejected"}"#),
            "codex",
            None,
            Some("acknowledged"),
        );
        assert_eq!(settings.code, "settings_refused");
        assert!(!settings.line.contains("not available"));
        assert!(!settings.actions.contains(&"update_agent"));
        // Even with missing-looking text, an acknowledged turn is not "agent missing".
        let answered = compute("provider_error", Some("the executable is missing"), "codex", None, Some("acknowledged"));
        assert_ne!(answered.code, "agent_missing");
        assert!(!answered.actions.contains(&"update_agent"));
    }

    #[test]
    fn healing_comes_from_the_retry_decision_that_really_happened() {
        let scheduled = compute("provider_error", Some("rate limit exceeded"), "codex", Some(&json!({"decision":"retry","reason":null})), Some("acknowledged"));
        assert_eq!(scheduled.healing.unwrap().state, "trying");
        let declined = compute("provider_error", Some("rate limit exceeded"), "codex", Some(&json!({"decision":"decline","reason":"disabled"})), Some("acknowledged"));
        let healing = declined.healing.unwrap();
        assert_eq!((healing.state, healing.what.as_str()), ("gave_up", "Automatic retry is off"));
        let permanent = compute("unauthenticated", Some("unauthorized"), "codex", Some(&json!({"decision":"decline","reason":"permanent_failure"})), Some("acknowledged"));
        assert!(permanent.healing.is_none());
        let unknown_delivery = compute("provider_error", None, "codex", None, Some("unknown"));
        assert_eq!(unknown_delivery.code, "delivery_unknown");
    }

    #[test]
    fn home_paths_in_config_notices_are_shortened_to_the_file_name() {
        let shortened = shorten_home_paths("C:\\Users\\someone\\.codex\\config.toml has an ignored setting");
        assert_eq!(shortened, "config.toml has an ignored setting");
        assert_eq!(shorten_home_paths("read ~/.codex/config.toml, then restart."), "read config.toml, then restart.");
        assert_eq!(shorten_home_paths("no path here"), "no path here");
    }

    #[tokio::test]
    async fn runtime_notices_are_bounded_to_twenty_and_keep_the_newest() {
        let env = crate::test_env::TestEnv::new("runtime-notice-cap");
        let (st, _events) = env.state();
        for index in 0..25 {
            record_runtime_notice(&st, "rt-test", &format!("Unrecognised setting number {index} in C:\\Users\\someone\\.codex\\config.toml")).await;
        }
        let listed = crate::dispatch(&st, "runtime.list", json!({})).await.unwrap();
        let runtime = listed["runtimes"].as_array().unwrap().iter().find(|row| row["id"] == "rt-test").unwrap();
        let notices = runtime["notices"].as_array().unwrap();
        assert_eq!(notices.len(), 20);
        assert_eq!(notices.first().unwrap()["text"], "Unrecognised setting number 5 in config.toml");
        assert_eq!(notices.last().unwrap()["text"], "Unrecognised setting number 24 in config.toml");
        assert!(notices.iter().all(|notice| !notice["text"].as_str().unwrap().contains("C:\\Users")));
    }

    #[tokio::test]
    async fn runtime_notices_survive_a_discovery_scan() {
        let (st, _events) = crate::phase2a_tests::state();
        record_runtime_notice(&st, "rt-test", "features.rmcp_client is ignored").await;
        let discovered: retinue_runtime::DiscoveredRuntime = serde_json::from_value(json!({
            "id": "rt-test",
            "hostId": "host_windows_local",
            "provider": "codex",
            "displayName": "Codex",
            "protocolFamily": "codex_app_server",
            "executablePath": "C:/fake/cli.exe",
            "launchArgs": [],
            "version": null,
            "authState": "authenticated",
            "gatewayAuthStates": {},
            "status": "online",
            "capabilities": {}
        })).unwrap();
        let values = crate::runtimes::persist_runtime_discovery(&st.db, vec![discovered]).unwrap();
        let row = values.iter().find(|row| row["id"] == "rt-test").expect("the runtime row survives the scan");
        assert_eq!(row["notices"][0]["text"], "features.rmcp_client is ignored", "a rescan keeps the runtime's notices");
        let saved = st.db.runtimes().unwrap();
        let stored = saved.iter().find(|row| row["id"] == "rt-test").expect("the stored runtime row");
        assert_eq!(stored["notices"][0]["text"], "features.rmcp_client is ignored");
    }

    #[test]
    fn a_refused_certificate_is_not_network_down_and_is_not_retried() {
        let problem = compute("provider_error", Some("tls handshake failure: certificate verify failed"), "codex", None, Some("acknowledged"));
        assert_eq!(problem.code, "provider_error");
        assert!(!problem.retryable);
    }

    async fn next_event(
        events: &mut tokio::sync::broadcast::Receiver<crate::EventEnvelope>,
        predicate: impl Fn(&crate::EventEnvelope) -> bool,
    ) -> crate::EventEnvelope {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let event = events.recv().await.expect("the event bus is open");
                if predicate(&event) { return event; }
            }
        }).await.expect("the expected event arrives")
    }

    async fn open_listener(st: &AppState, sid: &str) -> (tokio::sync::mpsc::Sender<crate::AgentEvent>, tokio::task::JoinHandle<()>) {
        let runtime = retinue_agent_core::RuntimeSpec {
            runtime_id: "rt-test".into(), provider: "codex".into(), executable: std::path::PathBuf::from("fake"), args: vec![], cwd: None,
        };
        let handle = retinue_agent_core::SessionHandle {
            session_id: sid.into(), provider_session_id: "fake-provider".into(), capabilities: retinue_agent_core::AgentCapabilities::default(),
        };
        st.sessions.lock().await.insert(sid.into(), crate::ActiveSession {
            handle, runtime, adapter: Arc::new(ResumeRejectedAdapter { resumes: Default::default(), new_sessions: Default::default() }),
            launch_approval_mode: retinue_agent_core::ApprovalMode::Ask,
        });
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let task = tokio::spawn(crate::turn_events::forward_events(st.clone(), sid.into(), "codex".into(), "rt-test".into(), rx));
        (tx, task)
    }

    #[tokio::test]
    async fn configuration_warnings_leave_the_chat_and_stay_once_on_the_runtime_row() {
        let env = crate::test_env::TestEnv::new("provider-notices");
        let (st, mut events) = env.state();
        st.db.create_session("s-notices", "rt-test", "codex", ".", "Notices").unwrap();
        st.db.update_session_state("s-notices", "idle").unwrap();
        let (tx, task) = open_listener(&st, "s-notices").await;
        let warnings = [
            "`[features].multi_agent` is deprecated. Update C:\\Users\\someone\\.codex\\config.toml",
            "features.rmcp_client is ignored",
            "Under-development features enabled: multi_agent",
        ];
        for text in warnings {
            tx.send(crate::AgentEvent::Notice { text: text.into(), kind: retinue_agent_core::NoticeKind::Config }).await.unwrap();
        }
        // The same warning again updates its entry instead of adding a second.
        tx.send(crate::AgentEvent::Notice { text: warnings[1].into(), kind: retinue_agent_core::NoticeKind::Config }).await.unwrap();
        for _ in 0..4 {
            next_event(&mut events, |event| event.event_type == "runtime.changed").await;
        }
        let listed = crate::dispatch(&st, "runtime.list", json!({})).await.unwrap();
        let runtime = listed["runtimes"].as_array().unwrap().iter().find(|row| row["id"] == "rt-test").unwrap();
        let notices = runtime["notices"].as_array().cloned().unwrap_or_default();
        assert_eq!(notices.len(), 3, "one entry per warning text: {notices:?}");
        assert_eq!(notices.iter().filter(|notice| notice["text"] == warnings[1]).count(), 1);
        assert!(notices.iter().all(|notice| notice["firstSeenAt"].is_string() && notice["lastSeenAt"].is_string()));
        let deprecated = notices.iter().find(|notice| notice["text"].as_str().unwrap_or("").contains("multi_agent")).unwrap();
        assert!(!deprecated["text"].as_str().unwrap().contains("C:\\Users"), "the home path is shortened: {deprecated}");
        assert!(deprecated["text"].as_str().unwrap().contains("config.toml"));
        assert_eq!(deprecated["code"], "deprecated_feature");
        assert!(notices.iter().any(|notice| notice["code"] == "ignored_setting"));
        assert!(notices.iter().any(|notice| notice["code"] == "under_development_features"));

        // A guardian safety warning is always a conversation notice and stays visible.
        tx.send(crate::AgentEvent::Notice { text: "Guardian stopped a risky command.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        next_event(&mut events, |event| event.event_type == "message.completed" && event.payload["sessionId"] == "s-notices").await;
        let row = crate::dispatch(&st, "session.get", json!({"sessionId":"s-notices"})).await.unwrap();
        let messages = row["messages"].as_array().unwrap();
        let notices_in_chat: Vec<&Value> = messages.iter().filter(|message| message["role"] == "notice").collect();
        assert_eq!(notices_in_chat.len(), 1, "only the guardian warning reaches the transcript: {notices_in_chat:?}");
        assert_eq!(notices_in_chat[0]["content"], "Guardian stopped a risky command.");
        assert_eq!(notices_in_chat[0]["meta"]["noticeKind"], "conversation");
        assert!(!messages.iter().any(|message| message["content"].as_str().is_some_and(|text| text.contains("deprecated") || text.contains("Under-development") || text.contains("rmcp_client"))));

        // Rows already stored in a transcript are marked on read, never deleted.
        st.db.append_message_with_data("s-notices", "", "notice", "Under-development features enabled: old", &json!({"meta":{"kind":"provider_notice"}})).unwrap();
        st.db.append_message_with_data("s-notices", "", "notice", "Long threads can be less accurate.", &json!({"meta":{"kind":"provider_notice"}})).unwrap();
        let row = crate::dispatch(&st, "session.get", json!({"sessionId":"s-notices"})).await.unwrap();
        let messages = row["messages"].as_array().unwrap();
        let old_config = messages.iter().find(|message| message["content"] == "Under-development features enabled: old").expect("old row stays");
        assert_eq!(old_config["meta"]["noticeKind"], "config");
        let old_conversation = messages.iter().find(|message| message["content"] == "Long threads can be less accurate.").expect("old row stays");
        assert_eq!(old_conversation["meta"]["noticeKind"], "conversation");
        drop(tx);
        task.abort();
        let _ = task.await;
    }

    #[tokio::test]
    async fn a_conversation_notice_is_posted_once_across_restarts() {
        let env = crate::test_env::TestEnv::new("conversation-notice");
        let path = env.data_root().join("retinue.db");
        let (st, mut events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
        st.db.create_session("s-one", "rt-test", "codex", ".", "One").unwrap();
        st.db.update_session_state("s-one", "idle").unwrap();
        let (tx, task) = open_listener(&st, "s-one").await;
        tx.send(crate::AgentEvent::Notice { text: "Long threads can be less accurate.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        next_event(&mut events, |event| event.event_type == "message.completed" && event.payload["sessionId"] == "s-one").await;
        drop(tx);
        task.abort();
        let _ = task.await;
        drop(st);

        let (restarted, mut events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
        let (tx, task) = open_listener(&restarted, "s-one").await;
        tx.send(crate::AgentEvent::Notice { text: "Long threads can be less accurate.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        tx.send(crate::AgentEvent::Notice { text: "Another thread notice.".into(), kind: retinue_agent_core::NoticeKind::Conversation }).await.unwrap();
        next_event(&mut events, |event| event.event_type == "message.completed" && event.payload["sessionId"] == "s-one" && event.payload["message"]["content"] == "Another thread notice.").await;
        let row = crate::dispatch(&restarted, "session.get", json!({"sessionId":"s-one"})).await.unwrap();
        let notices: Vec<&Value> = row["messages"].as_array().unwrap().iter().filter(|message| message["role"] == "notice").collect();
        assert_eq!(notices.len(), 2, "the repeated notice was not posted again: {notices:?}");
        assert_eq!(notices.iter().filter(|message| message["content"] == "Long threads can be less accurate.").count(), 1);
        drop(tx);
        task.abort();
        let _ = task.await;
    }

    #[tokio::test]
    async fn dismiss_survives_a_restart_and_only_affects_failed_or_cancelled_turns() {
        let env = crate::test_env::TestEnv::new("turn-dismiss");
        let path = env.data_root().join("retinue.db");
        let (st, mut events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
        st.db.create_session("s-dismiss", "rt-test", "codex", ".", "Dismiss").unwrap();
        st.db.update_session_state("s-dismiss", "idle").unwrap();
        st.db.create_turn("t-error", "s-dismiss").unwrap();
        st.db.update_turn_outcome("t-error", "error", Some("provider_error")).unwrap();
        st.db.push_event("turn.error", &json!({"sessionId":"s-dismiss","turnId":"t-error","detail":r#"provider rejected execution settings: {"code":-32600,"message":"session 01a2 is archived."}"#})).unwrap();
        st.db.create_turn("t-cancelled", "s-dismiss").unwrap();
        st.db.update_turn_outcome("t-cancelled", "cancelled", Some("cancelled")).unwrap();
        st.db.create_turn("t-done", "s-dismiss").unwrap();
        st.db.update_turn_outcome("t-done", "completed", None).unwrap();
        assert_eq!(crate::dispatch(&st, "turn.dismiss", json!({"sessionId":"s-dismiss","turnId":"t-error","dismissed":"yes"})).await.unwrap_err().1.code, "invalid_argument");
        assert_eq!(crate::dispatch(&st, "turn.dismiss", json!({"sessionId":"s-dismiss","turnId":"t-done","dismissed":true})).await.unwrap_err().1.code, "conflict");
        assert_eq!(crate::dispatch(&st, "turn.dismiss", json!({"sessionId":"other","turnId":"t-error","dismissed":true})).await.unwrap_err().1.code, "not_found");
        let result = crate::dispatch(&st, "turn.dismiss", json!({"sessionId":"s-dismiss","turnId":"t-error","dismissed":true})).await.unwrap();
        assert_eq!(result["ok"], true);
        let dismissed_at = result["dismissedAt"].as_str().expect("dismissedAt timestamp").to_owned();
        next_event(&mut events, |event| event.event_type == "session.changed").await;
        assert_eq!(crate::dispatch(&st, "turn.dismiss", json!({"sessionId":"s-dismiss","turnId":"t-cancelled","dismissed":true})).await.unwrap()["ok"], true);
        assert_eq!(st.db.session_state("s-dismiss").unwrap().as_deref(), Some("idle"), "dismiss changes no state");
        let row = crate::dispatch(&st, "session.get", json!({"sessionId":"s-dismiss"})).await.unwrap();
        let turns = row["turns"].as_array().unwrap();
        assert_eq!(turns.len(), 3, "the turn row stays");
        let failed = turns.iter().find(|turn| turn["id"] == "t-error").unwrap();
        assert_eq!(failed["state"], "error");
        assert_eq!(failed["dismissedAt"], dismissed_at);
        assert_eq!(failed["problem"]["code"], "session_archived", "a row stored before the change gets its problem on read");
        assert!(!failed["problem"]["actions"].as_array().unwrap().iter().any(|action| action == "update_agent"));
        drop(st);

        let (restarted, _events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(&path).unwrap());
        let row = crate::dispatch(&restarted, "session.get", json!({"sessionId":"s-dismiss"})).await.unwrap();
        let failed = row["turns"].as_array().unwrap().iter().find(|turn| turn["id"] == "t-error").unwrap();
        assert_eq!(failed["dismissedAt"], dismissed_at, "dismiss survives a restart");
        let cleared = crate::dispatch(&restarted, "turn.dismiss", json!({"sessionId":"s-dismiss","turnId":"t-error","dismissed":false})).await.unwrap();
        assert_eq!(cleared, json!({"ok":true,"dismissedAt":Value::Null}));
        let row = crate::dispatch(&restarted, "session.get", json!({"sessionId":"s-dismiss"})).await.unwrap();
        assert!(row["turns"].as_array().unwrap().iter().find(|turn| turn["id"] == "t-error").unwrap()["dismissedAt"].is_null());
    }

    #[tokio::test]
    async fn an_offline_failure_is_network_down_and_uses_the_existing_retry_queue() {
        let (st, mut events) = crate::phase2a_tests::state();
        st.db.create_session("s-net", "rt-test", "codex", ".", "Net").unwrap();
        st.db.update_session_state("s-net", "idle").unwrap();
        st.db.create_turn("t-net", "s-net").unwrap();
        st.db.merge_turn_data("t-net", &json!({"delivery":"acknowledged"})).unwrap();
        st.db.set_setting("experimental.autoRetry", &json!(true)).unwrap();
        crate::turn_events::finish_turn_failed(
            &st, "s-net", "t-net", "provider_error", "The provider reported a turn error.",
            Some("error sending request: dns error: failed to lookup address information: getaddrinfo failed".into()), "error",
        ).await;
        let event = next_event(&mut events, |event| event.event_type == "turn.error" && event.payload["turnId"] == "t-net").await;
        assert_eq!(event.payload["problem"]["code"], "network_down");
        assert_eq!(event.payload["problem"]["retryable"], true);
        assert_eq!(event.payload["problem"]["healing"]["state"], "trying");
        let data = st.db.turn_data("t-net").unwrap();
        assert_eq!(data["retryDecision"]["decision"], "retry");
        assert!(st.db.queue_pending_retry("s-net").unwrap().is_some(), "the existing queue holds the retry");
        let row = crate::dispatch(&st, "session.get", json!({"sessionId":"s-net"})).await.unwrap();
        let turn = row["turns"].as_array().unwrap().iter().find(|turn| turn["id"] == "t-net").unwrap();
        assert_eq!(turn["retryDecision"]["decision"], "retry", "the stored retry decision reaches the turn row");
        assert_eq!(turn["problem"]["code"], "network_down");
        assert_eq!(turn["problem"]["healing"]["state"], "trying");
    }

    struct ResumeRejectedAdapter {
        resumes: std::sync::atomic::AtomicUsize,
        new_sessions: std::sync::atomic::AtomicUsize,
    }

    #[async_trait::async_trait]
    impl retinue_agent_core::AgentAdapter for ResumeRejectedAdapter {
        async fn probe(&self, _runtime: &retinue_agent_core::RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
        async fn new_session(&self, _runtime: &retinue_agent_core::RuntimeSpec, req: retinue_agent_core::NewSessionRequest, _events: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, AdapterError> {
            self.new_sessions.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(retinue_agent_core::SessionHandle { session_id: req.session_id, provider_session_id: "fresh-provider-session".into(), capabilities: retinue_agent_core::AgentCapabilities::default() })
        }
        async fn resume_session(&self, _runtime: &retinue_agent_core::RuntimeSpec, _req: retinue_agent_core::ResumeSessionRequest, _events: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, AdapterError> {
            self.resumes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(AdapterError::ResumeRejected)
        }
        async fn prompt(&self, _handle: &retinue_agent_core::SessionHandle, _req: retinue_agent_core::PromptRequest) -> Result<(), AdapterError> { Ok(()) }
        async fn cancel(&self, _handle: &retinue_agent_core::SessionHandle) -> Result<(), AdapterError> { Ok(()) }
        async fn reply_permission(&self, _id: &str, _choice: &str) -> Result<(), AdapterError> { Ok(()) }
        async fn close_session(&self, _handle: &retinue_agent_core::SessionHandle) -> Result<(), AdapterError> { Ok(()) }
    }

    #[tokio::test]
    async fn refused_unarchive_starts_a_fresh_session_and_says_so() {
        let (st, mut events) = crate::phase2a_tests::state();
        st.db.create_session("s-unarchive", "rt-test", "codex", ".", "Unarchive").unwrap();
        st.db.set_session_provider_id("s-unarchive", "archived-thread", true).unwrap();
        st.db.merge_session_data("s-unarchive", &json!({"providerTurns":1})).unwrap();
        let adapter = std::sync::Arc::new(ResumeRejectedAdapter { resumes: Default::default(), new_sessions: Default::default() });
        let runtime = retinue_agent_core::RuntimeSpec {
            runtime_id: "rt-test".into(), provider: "codex".into(), executable: std::path::PathBuf::from("fake"), args: vec![], cwd: None,
        };
        let (handle, _rx, fallback) = crate::sessions::resume_or_start_fresh(
            &st, adapter.clone(), &runtime, "s-unarchive", "archived-thread".into(), std::path::PathBuf::from("."), retinue_agent_core::ExecOptions::default(), true,
        ).await.unwrap();
        assert!(fallback);
        assert_eq!(handle.provider_session_id, "fresh-provider-session");
        assert_eq!(adapter.resumes.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(adapter.new_sessions.load(std::sync::atomic::Ordering::SeqCst), 1);
        let reset = next_event(&mut events, |event| event.event_type == "session.context.reset").await;
        assert_eq!(reset.payload["sessionId"], "s-unarchive");
        let said = next_event(&mut events, |event| event.event_type == "session.resume_rejected").await;
        assert!(said.payload["outcomeNote"].as_str().unwrap_or("").contains("new provider session was started"), "{said:?}");
    }
}
