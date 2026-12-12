//! Provider usage polling: the Codex and local quota reads and the poll loop.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

pub(crate) fn quota_failure_code(failure: PollFailure) -> &'static str {
    match failure {
        PollFailure::Timeout => "timeout",
        PollFailure::Unavailable => "unavailable",
        PollFailure::Protocol => "protocol",
        PollFailure::NoCredentials => "no_credentials",
        PollFailure::Unauthorized => "unauthorized",
        PollFailure::NoSubscription => "no_subscription",
        PollFailure::ReadOff => "read_off",
    }
}

pub(crate) async fn poll_codex_quota(st: &AppState, runtime_value: Value, timeout: std::time::Duration) {
    let Some(runtime_id) = runtime_value["id"].as_str().map(str::to_owned) else { return; };
    let runtime = runtime_from(&runtime_value);
    let normalize_runtime_id = runtime_id.clone();
    let adapter = st.adapters.codex.clone();
    let outcome = quota::poll_with_timeout(
        &st.quota_poll_gate,
        "codex",
        timeout,
        || async move {
            let raw = adapter.read_account_quota(&runtime).await.map_err(|error| match error {
                retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_) => PollFailure::Timeout,
                retinue_agent_core::AdapterError::Process(message) if message.contains("timed out") => PollFailure::Timeout,
                retinue_agent_core::AdapterError::Protocol(_) => PollFailure::Protocol,
                _ => PollFailure::Unavailable,
            })?;
            let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let normalized = normalize_codex_quota(&normalize_runtime_id, &raw, &fetched_at).ok_or(PollFailure::Protocol)?;
            Ok((normalized, fetched_at))
        },
    ).await;

    match outcome {
        PollOutcome::Skipped => {}
        PollOutcome::Updated((snapshot, fetched_at)) => {
            let normalized = serde_json::to_value(snapshot).unwrap_or(Value::Null);
            if let Err(error) = st.db.save_quota_snapshot("codex", &runtime_id, &normalized, &fetched_at) {
                tracing::warn!("Codex quota snapshot could not be saved: {error}");
                return;
            }
            emit_quota_snapshot(st).await;
        }
        PollOutcome::Failed { failure, failure_count, backoff } => {
            let attempted = Utc::now();
            let retry_after = attempted + chrono::Duration::from_std(backoff).unwrap_or_default();
            let attempted = attempted.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let retry_after = retry_after.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            if let Err(error) = st.db.record_quota_failure("codex", &runtime_id, &attempted, failure_count, &retry_after, quota_failure_code(failure)) {
                tracing::warn!("Codex quota failure state could not be saved: {error}");
                return;
            }
            emit_quota_snapshot(st).await;
        }
    }
}

pub(crate) async fn emit_quota_snapshot(st: &AppState) {
    if let Ok(quotas) = st.db.quota_snapshots() {
        for quota in quotas {
            if let Some(provider) = quota["provider"].as_str().filter(|provider| ["codex", "claude", "opencode"].contains(provider)) {
                st.emit("quota.updated", json!({"provider":provider,"quota":quota})).await;
            }
        }
    }
}

pub(crate) async fn poll_provider_quotas(st: &AppState) {
    let runtimes = st.runtimes.read().await.clone();
    if let Some(runtime) = runtimes.into_iter().find(|runtime| runtime["provider"] == "codex" && runtime["status"] == "online") {
        poll_codex_quota(st, runtime, QUOTA_REQUEST_TIMEOUT).await;
    }
    poll_local_provider_quotas(st).await;
}

/// Claude's and OpenCode's bars: the two providers whose usage comes from the
/// coding agent's own stored sign-in. Codex is not one of them.
pub(crate) async fn poll_local_provider_quotas(st: &AppState) {
    let disabled = disabled_runtimes(&st.db);
    let runtimes = st.runtimes.read().await.iter().filter(|runtime| !runtime_is_disabled(runtime, &disabled)).cloned().collect::<Vec<_>>();
    if let Some(runtime) = runtimes.iter().find(|runtime| runtime["provider"] == "claude") {
        if let Some(runtime_id) = runtime["id"].as_str() {
            poll_local_quota(st, "claude", runtime_id, quota_sources::fetch_claude_quota, QUOTA_REQUEST_TIMEOUT).await;
        }
    }
    if let Some(runtime) = runtimes.iter().find(|runtime| runtime["provider"] == "opencode") {
        if let Some(runtime_id) = runtime["id"].as_str() {
            poll_local_quota(st, "opencode", runtime_id, quota_sources::fetch_opencode_go_quota, QUOTA_REQUEST_TIMEOUT).await;
        }
    }
}

/// The owner's switch for reading the coding agents' stored sign-ins
/// (`usage.readCliSignIns`, off unless it is an explicit `true`).
pub(crate) fn usage_read_cli_sign_ins(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings["usage.readCliSignIns"] == true)
}

/// The read is off (or was just turned off): report `read_off` where a missing
/// credential would be reported, and keep no snapshot, so no stale bar shows and
/// the retry policy sees an unknown reset instead of probing.
pub(crate) async fn persist_read_off(st: &AppState, provider: &str, runtime_id: &str) {
    let attempted = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Err(error) = st.db.clear_quota_snapshot(provider, runtime_id, &attempted, quota_failure_code(PollFailure::ReadOff)) {
        tracing::warn!("{provider} quota snapshot could not be cleared: {error}");
        return;
    }
    emit_quota_snapshot(st).await;
}

/// A runtime id for a local-sign-in provider, when one is installed.
pub(crate) async fn local_runtime_id(st: &AppState, provider: &str) -> Option<String> {
    let disabled = disabled_runtimes(&st.db);
    st.runtimes.read().await.iter().find(|runtime| runtime["provider"] == provider && !runtime_is_disabled(runtime, &disabled)).and_then(|runtime| runtime["id"].as_str().map(str::to_owned))
}

/// The switch moved: turning it on polls soon after (no restart), turning it off
/// drops the bars it produced at once.
pub(crate) async fn apply_usage_read_switch(st: &AppState, on: bool) {
    if on {
        let state = st.clone();
        tokio::spawn(async move { poll_local_provider_quotas(&state).await; });
        return;
    }
    for provider in ["claude", "opencode"] {
        if let Some(runtime_id) = local_runtime_id(st, provider).await {
            persist_read_off(st, provider, &runtime_id).await;
        }
    }
}

/// One bounded refresh of a provider's quota snapshot, used by the retry
/// policy when its cached reset time is missing or stale.
pub(crate) async fn refresh_provider_quota(st: &AppState, provider: &str, timeout: std::time::Duration) {
    let disabled = disabled_runtimes(&st.db);
    let runtimes = st.runtimes.read().await.iter().filter(|runtime| !runtime_is_disabled(runtime, &disabled)).cloned().collect::<Vec<_>>();
    match provider {
        "codex" => {
            if let Some(runtime) = runtimes.into_iter().find(|runtime| runtime["provider"] == "codex" && runtime["status"] == "online") {
                poll_codex_quota(st, runtime, timeout).await;
            }
        }
        "claude" => {
            if let Some(runtime_id) = runtimes.iter().find(|runtime| runtime["provider"] == "claude").and_then(|runtime| runtime["id"].as_str()) {
                poll_local_quota(st, "claude", runtime_id, quota_sources::fetch_claude_quota, timeout).await;
            }
        }
        "opencode" => {
            if let Some(runtime_id) = runtimes.iter().find(|runtime| runtime["provider"] == "opencode").and_then(|runtime| runtime["id"].as_str()) {
                poll_local_quota(st, "opencode", runtime_id, quota_sources::fetch_opencode_go_quota, timeout).await;
            }
        }
        _ => {}
    }
}

pub(crate) async fn poll_local_quota<F, Fut>(
    st: &AppState,
    provider: &str,
    runtime_id: &str,
    fetch: F,
    timeout: std::time::Duration,
)
where
    F: FnOnce(String, String) -> Fut,
    Fut: std::future::Future<Output = Result<quota::ProviderQuota, quota_sources::SourceFailure>>,
{
    // The one gate every local read passes through: `poll_provider_quotas`,
    // `quota.refresh`, the retry policy and the switch itself all arrive here, so
    // with the switch off no path can open a credential file or the credential
    // database. `fetch` is never called; nothing is read.
    if !usage_read_cli_sign_ins(st) {
        persist_read_off(st, provider, runtime_id).await;
        return;
    }
    let runtime_id = runtime_id.to_owned();
    let normalize_runtime_id = runtime_id.clone();
    let provider_name = provider.to_owned();
    let outcome = quota::poll_with_timeout(&st.quota_poll_gate, provider, timeout, || async move {
        let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let snapshot = fetch(normalize_runtime_id, fetched_at.clone()).await.map_err(|failure| match failure {
            quota_sources::SourceFailure::NoCredentials => PollFailure::NoCredentials,
            quota_sources::SourceFailure::Unauthorized => PollFailure::Unauthorized,
            quota_sources::SourceFailure::NoSubscription => PollFailure::NoSubscription,
            quota_sources::SourceFailure::Unavailable => PollFailure::Unavailable,
            quota_sources::SourceFailure::Protocol => PollFailure::Protocol,
        })?;
        Ok((snapshot, fetched_at))
    }).await;
    persist_quota_outcome(st, &provider_name, &runtime_id, outcome).await;
}

pub(crate) async fn persist_quota_outcome(
    st: &AppState,
    provider: &str,
    runtime_id: &str,
    outcome: PollOutcome<(quota::ProviderQuota, String)>,
) {
    match outcome {
        PollOutcome::Skipped => {}
        PollOutcome::Updated((snapshot, fetched_at)) => {
            let normalized = serde_json::to_value(snapshot).unwrap_or(Value::Null);
            if let Err(error) = st.db.save_quota_snapshot(provider, runtime_id, &normalized, &fetched_at) {
                tracing::warn!("{provider} quota snapshot could not be saved: {error}");
                return;
            }
            emit_quota_snapshot(st).await;
        }
        PollOutcome::Failed { failure, failure_count, backoff } => {
            let attempted = Utc::now();
            let retry_after = attempted + chrono::Duration::from_std(backoff).unwrap_or_default();
            let attempted = attempted.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let retry_after = retry_after.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            if let Err(error) = st.db.record_quota_failure(provider, runtime_id, &attempted, failure_count, &retry_after, quota_failure_code(failure)) {
                tracing::warn!("{provider} quota failure state could not be saved: {error}");
                return;
            }
            emit_quota_snapshot(st).await;
        }
    }
}

pub(crate) async fn quota_poll_loop(st: AppState, mut events: broadcast::Receiver<EventEnvelope>) {
    let mut interval = tokio::time::interval(QUOTA_POLL_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => poll_provider_quotas(&st).await,
            event = events.recv() => match event {
                Ok(event) if event.event_type == "runtime.changed" => poll_provider_quotas(&st).await,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {},
                Err(broadcast::error::RecvError::Closed) => break,
            },
            _ = st.stopping.notified() => break,
        }
    }
}
