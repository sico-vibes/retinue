//! What a provider failure says to the owner: failure classes, sign-in hints and redacted provider detail.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

pub(crate) fn adapter_failure_class(error: &retinue_agent_core::AdapterError, permission_denied: bool) -> &'static str {
    if matches!(error, retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_)) {
        return "timeout";
    }
    if permission_denied {
        return "permission_denied";
    }
    match error {
        retinue_agent_core::AdapterError::ContextExhausted => "context",
        retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_) => "timeout",
        retinue_agent_core::AdapterError::Rejected(_)
        | retinue_agent_core::AdapterError::Unsupported(_) => "config_unsupported",
        retinue_agent_core::AdapterError::Protocol(_)
        | retinue_agent_core::AdapterError::TurnErrorReported(_) => "provider_error",
        retinue_agent_core::AdapterError::ResumeRejected
        | retinue_agent_core::AdapterError::ResumeFailed(_) => "other",
        // T3 (10 December 2026): a process failure is evidence, not a message to
        // pattern-match. `retry::note_failure` treats this class as a crash, so
        // `finish_turn_failed` retires the dead handle instead of keeping it for
        // every later turn to fail against. `RequestGone` is an expired card, not
        // a dead process, so it stays `other`.
        retinue_agent_core::AdapterError::Process(_) => "process_error",
        retinue_agent_core::AdapterError::RequestGone(_) | retinue_agent_core::AdapterError::Other(_) => "other",
    }
}

/// The start-up step a step timeout named, from the error text
/// `the <step> step timed out` (12 December 2026). The step is a protocol
/// method such as `session/new` or `thread/resume`, never user content.
pub(crate) fn failure_step(detail: &str) -> Option<String> {
    let step = detail.trim().strip_prefix("the ")?.strip_suffix(" step timed out")?;
    (!step.is_empty() && step.len() <= 64 && step.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-')))
        .then(|| step.to_owned())
}

/// The user-facing message for a terminal failure class. Shared by the
/// prompt-error finaliser and the event-loop error arm so they cannot drift.
pub(crate) fn failure_public_message(failure_class: &str) -> &'static str {
    match failure_class {
        "context" => "Context window is full. Start a new conversation.",
        "config_unsupported" => "Requested execution settings were unsupported.",
        "provider_error" => "The provider reported a turn error.",
        // A provider limit reported as an error keeps the plain sentence the
        // window shows instead of a generic provider failure (30 December 2026).
        "usage_limit" => "Usage limit reached.",
        "unauthenticated" => "The coding agent's sign-in expired.",
        "history_refused" => "The provider refused this conversation's history.",
        "provider_unavailable" => "The coding agent could not start.",
        "process_error" => "The coding agent stopped unexpectedly.",
        "permission_denied" => "A required permission was denied.",
        // The class had no arm, so it fell to the generic sentence even though
        // the turn row already knew why (11 December 2026).
        "timeout" => "The provider stopped making progress before the turn completed.",
        "cancelled" => "The turn was cancelled.",
        "other" => "The turn could not be completed.",
        _ => "The turn could not be completed.",
    }
}

/// The transcript notice shown when the provider's conversation context
/// changes. Kept here so the event path and the resume fallback cannot drift.
pub(crate) fn context_change_notice(reason: ContextChangeReason) -> &'static str {
    match reason {
        ContextChangeReason::Compaction => "Conversation compacted. Earlier details may now be summarised.",
        ContextChangeReason::FreshSession => "Started a fresh session. The agent no longer has earlier context.",
    }
}

/// Sanitizes provider error text and folds in a sign-in hint. The boolean is
/// whether a sign-in hint replaced the ordinary message.
pub(crate) fn failure_detail_and_sign_in(provider: &str, failure_class: &str, raw: &str) -> (Option<String>, bool) {
    if failure_class == "permission_denied" {
        return (None, false);
    }
    let parsed = provider_rpc_text(raw, provider == "opencode");
    let raw = parsed.as_deref().unwrap_or(raw);
    let mut detail = safe_provider_error_detail(raw);
    // Judge the sign-in from what the provider said, never from the redacted
    // detail: a hidden billing link once made "Insufficient balance" read as an
    // expired sign-in (16 November 2026). The raw text is only matched, never kept.
    let sign_in = sign_in_hint(provider, raw);
    let is_sign_in = sign_in.is_some();
    if let Some(hint) = sign_in {
        detail = Some(format!("{hint} ({})", detail.unwrap_or_default()));
    }
    (detail, is_sign_in)
}

/// `failure_detail_and_sign_in` for a failure that has just happened. Claude Code can end
/// at its start saying that it could not verify its sign-in. That is an expired sign-in,
/// or another Claude Code process renewing it at that moment, which several employees
/// starting together can meet. So it is asked once, and only its own "not signed in" makes
/// this a sign-in failure. Otherwise the turn is tried again (25 December 2026, R1-03).
pub(crate) async fn checked_failure_detail(st: &AppState, sid: &str, provider: &str, failure_class: &str, raw: &str) -> (Option<String>, bool) {
    let (detail, sign_in) = failure_detail_and_sign_in(provider, failure_class, raw);
    if sign_in || failure_class == "permission_denied" || provider != "claude" || !retinue_agent_core::recovery::sign_in_unverified(raw) { return (detail, sign_in); }
    let Some(active) = st.sessions.lock().await.get(sid).cloned() else { return (detail, false) };
    // The conversation's own account, asked with the environment its process was given.
    let environment = st.db.session_detail(sid).ok()
        .and_then(|session| exec_options_for_session(st, &session).ok())
        .map(|options| options.env.into_iter().collect::<Vec<_>>())
        .unwrap_or_default();
    if retinue_runtime::claude_signed_in(&active.runtime.executable, &active.runtime.args, &environment).await != Some(false) { return (detail, false); }
    (Some(format!("{} ({})", sign_in_advice(provider), detail.unwrap_or_default())), true)
}

/// Provider CLIs keep their own login; when a turn fails because it expired,
/// tell the user which CLI to sign in to instead of a generic provider error.
pub(crate) fn sign_in_hint(provider: &str, detail: &str) -> Option<String> {
    if retinue_agent_core::recovery::blocked_at_the_edge(detail) { return None; }
    let lower = detail.to_ascii_lowercase();
    let auth = ["failed to authenticate", "authentication required", "oauth", "not logged in", "not signed in", "please log in", "login required", "unauthorized", "invalid api key"].iter().any(|needle| lower.contains(needle))
        // A bare 401 status, not "401" inside an id or a longer number.
        || lower.split(|ch: char| !ch.is_ascii_alphanumeric()).any(|word| word == "401");
    auth.then(|| sign_in_advice(provider))
}

/// Which CLI to sign in to, and how.
fn sign_in_advice(provider: &str) -> String {
    match provider {
        "claude" => "Claude Code needs you to sign in again: run claude in a terminal and use /login, then retry.".to_owned(),
        "codex" => "Codex needs you to sign in again: run codex login in a terminal, then retry.".to_owned(),
        "opencode" => "OpenCode needs you to sign in again: run opencode auth login in a terminal, then retry.".to_owned(),
        // A table provider names its own command, so the sentence never has to
        // guess what the CLI calls signing in.
        p if retinue_runtime::acp_provider(p).is_some() => {
            let row = retinue_runtime::acp_provider(p).expect("checked above");
            format!("{} needs you to sign in again: run {} in a terminal and sign in there, then retry.", row.display_name, row.sign_in_command)
        }
        _ => "The coding agent needs you to sign in again in its CLI, then retry.".to_owned(),
    }
}

pub(crate) fn provider_rpc_text(raw: &str, opencode: bool) -> Option<String> {
    // `AdapterError::Rejected` wraps the provider's JSON-RPC error body in its
    // Display text. Read the body for its message instead of showing raw JSON.
    let body = raw
        .strip_prefix("provider protocol error: ")
        .or_else(|| raw.strip_prefix("provider rejected execution settings: "))
        .or_else(|| raw.strip_prefix("unsupported capability: "))
        .or_else(|| raw.strip_prefix("provider process unavailable: "))
        .or_else(|| raw.strip_prefix("operation failed: "))
        .unwrap_or(raw);
    retinue_adapter_acp::rpc_error_text(body, opencode)
}

pub(crate) fn provider_start_error(provider: &str, error: &retinue_agent_core::AdapterError) -> String {
    let raw = error.to_string();
    if let Some(text) = provider_rpc_text(&raw, provider == "opencode") {
        return safe_provider_error_detail(&text).unwrap_or_else(|| failure_public_message("provider_error").to_owned());
    }
    // It can end with the last line the agent wrote before it stopped.
    safe_provider_error_detail(&raw).unwrap_or_else(|| failure_public_message("provider_error").to_owned())
}

pub(crate) fn safe_provider_error_detail(raw: &str) -> Option<String> {
    let parsed = provider_rpc_text(raw, false);
    let raw = parsed.as_deref().unwrap_or(raw);
    let first_line = raw.lines().next()?;
    let normalized = first_line
        .chars()
        .filter(|ch| !ch.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if normalized.is_empty() {
        return None;
    }

    // Provider diagnostics can contain API credentials. The marker list is
    // shared with the memory-write rails in `retinue-security`; if one is
    // present, hide each word that carries it (and the value after a "Bearer"
    // or "Authorization:" style label). Only when a marker survives that is the
    // entire line replaced, so a billing link's long id no longer hides the
    // reason itself.
    if retinue_security::contains_secret_marker(&normalized) {
        let redacted = redact_secret_words(&normalized);
        if retinue_security::contains_secret_marker(&redacted) {
            return Some("The provider reported an authentication or credential problem. Check the CLI sign-in and credential configuration.".into());
        }
        return Some(redacted.chars().take(240).collect());
    }

    Some(normalized.chars().take(240).collect())
}

/// Replaces every word that looks like a secret with `[hidden]`, and a
/// credential label such as `Bearer` or `api_key=` together with the word after it.
pub(crate) fn redact_secret_words(text: &str) -> String {
    let mut hide_next = false;
    text.split(' ').map(|word| {
        let lower = word.to_ascii_lowercase();
        let label = lower == "bearer"
            || ((lower.ends_with(':') || lower.ends_with('=')) && ["authorization", "api_key", "api-key", "x-api-key", "access_token", "refresh_token", "token", "password", "secret"].iter().any(|key| lower.contains(key)));
        let hide = hide_next || label || retinue_security::contains_secret_marker(word);
        hide_next = label;
        if hide { "[hidden]" } else { word }
    }).collect::<Vec<_>>().join(" ")
}

#[test]
pub(crate) fn a_step_timeout_names_a_protocol_step_and_never_a_path() {
    assert_eq!(failure_step("the session/new step timed out").as_deref(), Some("session/new"));
    assert_eq!(failure_step("the thread/resume step timed out").as_deref(), Some("thread/resume"));
    assert_eq!(failure_step("the session/set_config_option step timed out").as_deref(), Some("session/set_config_option"));
    assert_eq!(failure_step("operation timed out"), None, "the old unnamed timeout carries no step");
    assert_eq!(failure_step("the C:\\Users\\me\\private step timed out"), None, "a path is never a step");
}

/// 25 December 2026 (C4-09, C4-12): the last line an agent wrote is part of its start error.
#[test]
pub(crate) fn a_start_error_says_why_without_a_credential() {
    let shown = |provider: &str, line: &str| provider_start_error(provider, &retinue_agent_core::AdapterError::Process(format!("Codex app-server exited: {line}")));
    assert_eq!(shown("codex", "invalid value for `model`"), "provider process unavailable: Codex app-server exited: invalid value for `model`");
    assert_eq!(shown("grok", "rejected api_key= abc123 for this team"), "provider process unavailable: Codex app-server exited: rejected [hidden] [hidden] for this team");
    assert!(!shown("codex", "Authorization: Bearer abc123").contains("abc123"));
}

#[test]
pub(crate) fn a_rejected_json_rpc_body_is_read_for_its_message_not_shown() {
    let raw = r#"provider rejected execution settings: {"code":-32600,"message":"session 01a2 is archived. Run `codex unarchive 01a2` to unarchive it first."}"#;
    let (detail, sign_in) = failure_detail_and_sign_in("codex", "config_unsupported", raw);
    assert!(!sign_in);
    assert_eq!(detail.as_deref(), Some("session 01a2 is archived. Run `codex unarchive 01a2` to unarchive it first."));
    assert!(!detail.as_deref().unwrap().contains("\"code\""));
    let start = provider_start_error("codex", &retinue_agent_core::AdapterError::Rejected(r#"{"code":-32600,"message":"session 01a2 is archived."}"#.into()));
    assert_eq!(start, "session 01a2 is archived.");
}

#[test]
pub(crate) fn opencode_rpc_errors_show_parsed_and_redacted_details() {
    let detail = |error: Value| failure_detail_and_sign_in("opencode", "provider_unavailable", &format!("provider protocol error: {error}")).0.unwrap();
    assert_eq!(detail(json!({"message":"Internal service failure", "data":{"errorName":"UnknownError"}})), "OpenCode had an internal error (UnknownError). This is usually temporary: retry the turn.");
    assert_eq!(detail(json!({"message":"Internal service failure"})), "OpenCode had an internal error. This is usually temporary: retry the turn.");
    assert_eq!(detail(json!({"message":"Internal error","data":{"safeMessage":"Internal service failure","errorName":"UnknownError","service":"catalog"}})), "OpenCode had an internal error (UnknownError, catalog). This is usually temporary: retry the turn.");
    assert_eq!(detail(json!({"message":"OpenCode server is unavailable","data":{"service":"catalog"}})), "OpenCode’s server was unavailable (catalog). This is usually temporary: retry the turn.");
    assert_eq!(detail(json!({"message":"Catalogue error","data":{"errorName":"ACPCatalogNotReadyError"}})), "OpenCode’s model catalogue wasn’t ready (ACPCatalogNotReadyError). This is usually temporary: retry the turn.");
    assert_eq!(detail(json!({"message":"Provider rejected Bearer abc123","data":{"service":"catalog","private":"ignore this"}})), "Provider rejected [hidden] [hidden] (catalog)");
}

pub(crate) fn safe_timeout_diagnostic(provider: &str, diagnostic: Option<retinue_agent_core::AgentDiagnostic>) -> Option<String> {
    let diagnostic = diagnostic?;
    // T4 (10 December 2026): every adapter keeps the last line its reader could
    // not parse, so a CLI that prints its failure as plain text is reported
    // instead of reading as silence. The line is adapter-bounded and sanitized
    // here before it can reach a turn row, a log or a push.
    let unparsed = diagnostic.unparsed_tail.as_deref().and_then(safe_provider_error_detail);
    if provider != "claude" {
        return unparsed.map(|text| {
            let count = diagnostic.unparsed_lines.max(1);
            if count == 1 { format!("one line outside the provider protocol: {text}") }
            else { format!("{count} lines outside the provider protocol; last: {text}") }
        });
    }
    let process_state = match diagnostic.process_running {
        Some(true) => "process still running",
        Some(false) => "process exited",
        None => "process state unavailable",
    };
    let mut details = vec![format!("Claude {process_state}")];
    if let Some(retries) = diagnostic.api_retry_count.filter(|count| *count > 0) {
        details.push(format!("{retries} API retries"));
        details.push(if diagnostic.api_retry_http_status_seen { "HTTP status observed" } else { "no HTTP status observed" }.into());
        if diagnostic.api_retry_connection_failure {
            details.push("connection failure reported".into());
        }
    }
    let stderr = diagnostic.stderr_tail.as_deref().and_then(summarize_claude_stderr);
    if let Some(detail) = stderr {
        details.push(detail.into());
    } else if diagnostic.api_retry_count.is_none() && unparsed.is_none() {
        details.push("no stderr detail was captured".into());
    }
    if let Some(detail) = &unparsed {
        let count = diagnostic.unparsed_lines.max(1);
        if count == 1 { details.push(format!("one line outside the provider protocol: {detail}")); }
        else { details.push(format!("{count} lines outside the provider protocol; last: {detail}")); }
    }
    Some(details.join("; "))
}

pub(crate) fn summarize_claude_stderr(stderr_tail: &str) -> Option<&'static str> {
    if stderr_tail.trim().is_empty() { return None; }
    let lower = stderr_tail.to_ascii_lowercase();
    if ["sk-ant-", "bearer ", "api_key", "api-key", "api key", "authorization", "access_token", "oauth token"]
        .iter().any(|marker| lower.contains(marker))
    {
        Some("provider diagnostic indicates an authentication or credential problem")
    } else if lower.contains("429") || lower.contains("rate limit") {
        Some("provider reported a rate limit")
    } else if lower.contains("mcp") && (lower.contains("connect") || lower.contains("startup") || lower.contains("timeout")) {
        Some("provider could not connect an MCP server before the turn")
    } else if lower.contains("model") && (lower.contains("unrecognized") || lower.contains("unknown") || lower.contains("invalid")) {
        Some("provider rejected the requested model")
    } else if lower.contains("timeout") || lower.contains("timed out") {
        Some("provider reported a timeout")
    } else if lower.contains("connect") || lower.contains("network") || lower.contains("socket") {
        Some("provider reported a connection problem")
    } else {
        Some("provider emitted stderr before the timeout")
    }
}
