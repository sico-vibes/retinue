//! Provider failure evidence shared by adapters and the daemon. Never logs input.
use crate::RecoveryHintKind;
use serde_json::Value;

/// What a crash is called, whichever agent it was: `provider_recovery` below and the
/// daemon's `retry::note_failure` know one by these words.
const CRASHED: &str = "process exited unexpectedly";

/// What an adapter reports when its process ended during a turn: who it was and, when
/// it is known, how it ended (25 December 2026, R1-10).
pub fn crash_message(agent: &str, ending: Option<&str>) -> String {
    format!("{agent} {CRASHED}{}", ending.map(|ending| format!(" ({ending})")).unwrap_or_default())
}

/// Match documented error codes and specific failure phrases, never a generic
/// mention of quota. Call only on an error payload, not model output.
pub fn provider_recovery(value: &Value) -> Option<RecoveryHintKind> {
    let raw = value.to_string().to_ascii_lowercase();
    if blocked_at_the_edge(&raw) {
        return Some(RecoveryHintKind::Overloaded);
    }
    if says_busy(&raw) && (status(value, 0) == Some(429) || has_word(&raw, "429") || raw.contains("too many requests")) {
        return Some(RecoveryHintKind::Overloaded);
    }
    if status(value, 0) == Some(401)
        || ["unauthorized", "authentication_error", "sign-in expired"]
            .iter()
            .any(|s| raw.contains(s))
    {
        return Some(RecoveryHintKind::AuthRequired);
    }
    if status(value, 0) == Some(429)
        || [
            "ratelimitexceeded",
            "usagelimitexceeded",
            "usage_limit_reached",
            "rate_limit_error",
            "rate limit exceeded",
            "rate limited",
            "too many requests",
            "you've hit your limit",
            "usage limit reached",
            "usage limit exceeded",
            "rate_limit_exceeded",
            "usage_limit_exceeded",
            "rate limit reached",
            "quota exceeded",
            "quota_exceeded",
            "insufficient_quota",
            "you’re out of extra usage",
            "you're out of extra usage",
            "hit your usage limit",
        ]
        .iter()
        .any(|s| raw.contains(s))
        || names_a_spent_limit(&raw)
    {
        return Some(RecoveryHintKind::RateLimited);
    }
    if status(value, 0).is_some_and(|n| (500..=599).contains(&n))
        || [
            "serveroverloaded",
            "overloaded_error",
            "stream disconnected",
            "stream closed unexpectedly",
            CRASHED,
            "connection reset",
            "connection closed",
            "connection was closed",
            "tls handshake",
            "http 500",
            "internal_server_error",
            "internal server error",
            "service unavailable",
            "http 502",
            "http 503",
            "http 504",
        ]
        .iter()
        .any(|s| raw.contains(s))
        || sign_in_unverified(&raw)
    {
        return Some(RecoveryHintKind::Overloaded);
    }
    None
}

/// A network guard (Cloudflare) refused the request before the provider saw it. Claude
/// Code calls every 403 a failed sign-in, but the sign-in is fine and a later try works.
pub fn blocked_at_the_edge(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    has_word(&text, "403")
        && ["cloudflare", "attention required", "just a moment"].iter().any(|mark| text.contains(mark))
}

fn has_word(text: &str, wanted: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|word| word == wanted)
}

/// Whether a 429 is about the service and not this account: some gateways answer it when
/// they are overloaded, and only the body tells the two apart (T3 Code bb572855,
/// 24 December 2026). Anything that names a limit or a quota stays a usage limit.
fn says_busy(raw: &str) -> bool {
    raw.contains("not your usage limit")
        || (["overloaded", "server_error", "capacity"].iter().any(|word| raw.contains(word))
            && !["limit", "quota"].iter().any(|word| raw.contains(word)))
}

/// The subscription limits, which arrive as a sentence with no status: "You've hit your
/// session limit", "hit your 5-hour limit", "Weekly limit reached", "The usage limit
/// has been reached".
fn names_a_spent_limit(raw: &str) -> bool {
    // The sentence is read inside its JSON, where the next field can follow it with no
    // space, so the word ends at the first mark after it (24 December 2026).
    let is_limit = |word: &str| word.split(|ch: char| !ch.is_ascii_alphanumeric()).find(|part| !part.is_empty()) == Some("limit");
    raw.split("hit your ").skip(1).any(|rest| rest.split_whitespace().take(3).any(is_limit))
        || ["session", "weekly", "5-hour", "usage"].iter().any(|window| {
            raw.contains(&format!("{window} limit reached")) || raw.contains(&format!("{window} limit has been reached"))
        })
}

/// Claude Code ended at its start because it could not use its sign-in. It may be over, or
/// another Claude Code process may be renewing it: only `claude auth status` can say.
pub fn sign_in_unverified(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    ["verify your sign-in with anthropic", "your claude session has expired"].iter().any(|evidence| text.contains(evidence))
}

/// The provider refuses the conversation's own history, so every later message in the
/// same provider session fails the same way. Exact sentences only.
pub fn history_refused(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "no tool call found for",
        "no tool output found for",
        "duplicate item found with id",
        "tool_use ids were found without tool_result",
        "unexpected `tool_use_id` found in `tool_result`",
        "could not process image",
        "image dimensions exceed",
        "image exceeds 5 mb",
        "too many images",
        "text content blocks must be non-empty",
        "appears to violate our usage policy",
    ]
    .iter()
    .any(|evidence| text.contains(evidence))
}

fn status(value: &Value, depth: usize) -> Option<i64> {
    if depth > 6 {
        return None;
    }
    let object = value.as_object()?;
    [
        "status",
        "statusCode",
        "httpStatusCode",
        "api_error_status",
        "code",
    ]
    .iter()
    .filter_map(|key| object.get(*key))
    .filter_map(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
    .find(|n| (100..=599).contains(n))
    .or_else(|| object.values().find_map(|child| status(child, depth + 1)))
}

fn field<'a>(value: &'a Value, names: &[&str], depth: usize) -> Option<&'a Value> {
    if depth > 6 {
        return None;
    }
    if let Some(array) = value.as_array() {
        return array.iter().find_map(|v| field(v, names, depth + 1));
    }
    let object = value.as_object()?;
    object
        .iter()
        .find_map(|(key, value)| {
            names
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
                .then_some(value)
        })
        .or_else(|| {
            object
                .values()
                .find_map(|child| field(child, names, depth + 1))
        })
}

fn number(value: &Value, names: &[&str]) -> Option<i64> {
    let v = field(value, names, 0)?;
    v.as_i64().or_else(|| v.as_str()?.parse().ok())
}

/// Keep expired windows negative: callers must never turn them into an
/// immediate retry. Provider absolute reset times take precedence over waits.
pub fn provider_retry_after(value: &Value, now_epoch: i64) -> Option<i64> {
    if let Some(reset) = field(
        value,
        &["resetsAt", "resetAt", "resets_at", "reset_at", "reset_time"],
        0,
    ) {
        let epoch = reset.as_i64().or_else(|| {
            let raw = reset.as_str()?;
            raw.parse().ok().or_else(|| {
                chrono::DateTime::parse_from_rfc3339(raw)
                    .ok()
                    .map(|t| t.timestamp())
            })
        })?;
        let epoch = if epoch > 10_000_000_000 {
            epoch / 1000
        } else {
            epoch
        };
        return Some(epoch.saturating_sub(now_epoch));
    }
    number(
        value,
        &[
            "retry_after",
            "retryAfter",
            "retry_after_secs",
            "retryAfterSecs",
            "retryAfterSeconds",
            "retry-after",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn p8_provider_usage_limits_preserve_reset_windows() {
        for value in [
            json!({"api_error_status":429,"retry_after":120}),
            json!({"codexErrorInfo":"usageLimitExceeded","resetsAt":1800000120}),
            json!({"code":429,"data":{"retryAfter":120}}),
        ] {
            assert_eq!(
                provider_recovery(&value),
                Some(crate::RecoveryHintKind::RateLimited)
            );
            assert_eq!(provider_retry_after(&value, 1800000000), Some(120));
        }
    }

    #[test]
    fn subscription_limits_without_a_status_are_limits() {
        for message in [
            "You've hit your session limit · resets 3pm",
            "You’ve hit your weekly limit",
            "You've hit your 5-hour limit.",
            "Weekly limit reached",
            "The usage limit has been reached",
        ] {
            assert_eq!(provider_recovery(&json!({"result":message})), Some(RecoveryHintKind::RateLimited), "{message}");
        }
        // A whole result: the sentence ends and the next field follows with no space.
        assert_eq!(provider_recovery(&json!({"result":"You've hit your weekly limit","session_id":"s","usage":{"input_tokens":0}})), Some(RecoveryHintKind::RateLimited));
        assert_eq!(provider_recovery(&json!({"result":"hit your brakes before the speed limit"})), None);
    }

    /// 25 December 2026 (R1-13): any 429 was a usage limit, so a service that was busy for
    /// a moment made the conversation wait for hours.
    #[test]
    fn a_429_that_says_overloaded_is_a_short_retry_and_not_a_limit() {
        for busy in [
            json!({"api_error_status":429,"result":"API Error: 429 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}"}),
            json!({"message":"429 Too Many Requests","error":{"code":"server_is_overloaded"}}),
            json!({"code":429,"error":{"type":"server_error","message":"Please try again"}}),
            json!({"statusCode":429,"message":"The selected model is at capacity."}),
            json!({"api_error_status":429,"result":"API Error: Server is temporarily limiting requests (not your usage limit) · Rate limited"}),
        ] {
            assert_eq!(provider_recovery(&busy), Some(RecoveryHintKind::Overloaded), "{busy}");
        }
        for limited in [
            json!({"api_error_status":429,"result":"fake provider error"}),
            json!({"status":429,"message":"Overloaded","error":{"type":"rate_limit_error"}}),
            json!({"status":429,"message":"Your quota is used up while the service is overloaded"}),
            json!({"api_error_status":429,"result":"You've hit your weekly limit"}),
        ] {
            assert_eq!(provider_recovery(&limited), Some(RecoveryHintKind::RateLimited), "{limited}");
        }
        // The words alone, with no 429, change nothing.
        assert_eq!(provider_recovery(&json!({"message":"The server room has capacity for ten"})), None);
    }

    #[test]
    fn a_network_block_is_not_a_sign_in_and_a_refused_history_is_named() {
        let blocked = "Failed to authenticate. API Error: 403 Attention Required! | Cloudflare";
        assert_eq!(provider_recovery(&json!({"result":blocked,"error":"authentication_error"})), Some(RecoveryHintKind::Overloaded));
        assert!(!blocked_at_the_edge("API Error: 403 Your account does not have access"));
        assert_eq!(provider_recovery(&json!({"message":"The socket connection was closed unexpectedly"})), Some(RecoveryHintKind::Overloaded));
        assert!(history_refused("API Error: 400 Could not process image"));
        assert!(history_refused("No tool call found for function call output with call_id call_1"));
        assert!(!history_refused("The image was processed"));
    }

    #[test]
    fn p8_nested_status_and_absolute_resets_are_preserved() {
        let error =
            json!({"code":-32000,"data":{"statusCode":429,"resetAt":"2027-01-15T08:02:00Z"}});
        assert_eq!(
            provider_recovery(&error),
            Some(RecoveryHintKind::RateLimited)
        );
        assert_eq!(provider_retry_after(&error, 1800000000), Some(120));
        assert_eq!(
            provider_retry_after(&json!({"headers":{"Retry-After":"120"}}), 1800000000),
            Some(120)
        );
        assert_eq!(
            provider_retry_after(&json!({"errors":[{"retryAfterSecs":120}]}), 1800000000),
            Some(120)
        );
    }

    #[test]
    fn p8_transient_and_permanent_evidence_are_distinct() {
        assert_eq!(
            provider_recovery(&json!({"status":503})),
            Some(crate::RecoveryHintKind::Overloaded)
        );
        assert_eq!(
            provider_recovery(&json!({"message":"stream disconnected before completion"})),
            Some(crate::RecoveryHintKind::Overloaded)
        );
        for message in [
            "invalid API key",
            "insufficient credits",
            "permission denied",
            "please review this quota document",
        ] {
            assert_eq!(provider_recovery(&json!({"message":message})), None);
        }
        assert_eq!(
            provider_retry_after(&json!({"resetsAt":1799999999}), 1800000000),
            Some(-1)
        );
    }
}
