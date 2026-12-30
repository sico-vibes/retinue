//! Provider usage polling: the five coding agents and the poll loop.
//! Moved out of `main.rs` on 29 November 2026; extended to Grok Build and
//! Antigravity, and to per-account readings, on 11 December 2026.

use super::*;

pub(crate) fn quota_failure_code(failure: PollFailure) -> &'static str {
    match failure {
        PollFailure::Timeout => "timeout",
        PollFailure::Unavailable => "unavailable",
        PollFailure::Protocol => "protocol",
        PollFailure::NoCredentials => "no_credentials",
        PollFailure::SignedOut => "signed_out",
        PollFailure::Unauthorized => "unauthorized",
        PollFailure::NoSubscription => "no_subscription",
        PollFailure::ReadOff => "read_off",
    }
}

fn source_failure(failure: quota_sources::SourceFailure) -> PollFailure {
    match failure {
        quota_sources::SourceFailure::NoCredentials => PollFailure::NoCredentials,
        quota_sources::SourceFailure::SignedOut => PollFailure::SignedOut,
        quota_sources::SourceFailure::Unauthorized => PollFailure::Unauthorized,
        quota_sources::SourceFailure::NoSubscription => PollFailure::NoSubscription,
        quota_sources::SourceFailure::Unavailable => PollFailure::Unavailable,
        quota_sources::SourceFailure::Protocol => PollFailure::Protocol,
    }
}

/// One scope per account: the process environment (the default account's own
/// folders), then each named account's folder laid over it. The default is
/// always read first, so the owner's own bar never disappears.
pub(crate) fn account_scopes(st: &AppState, provider: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut base = quota_sources::process_environment();
    // A process-level OpenCode key belongs to the default OpenCode account and
    // never rides into another provider's child environment.
    if provider != "opencode" {
        base.retain(|(name, _)| name != "OPENCODE_API_KEY");
    }
    let mut scopes = vec![(String::new(), base.clone())];
    if !matches!(provider, "claude" | "codex" | "opencode") {
        return scopes;
    }
    let Some(data_dir) = st.team.data_dir.lock().ok().and_then(|dir| dir.clone()) else { return scopes };
    let accounts = st.db.account_list().unwrap_or_default();
    for account in accounts.iter().filter(|account| account["provider"] == provider) {
        let Some(id) = account["id"].as_str().filter(|id| !id.is_empty()) else { continue };
        let Some(folder) = accounts::account_folder(&data_dir, id) else { continue };
        let mut environment = quota_sources::environment_with_overrides(
            base.clone(),
            accounts::account_environment(provider, &folder),
        );
        // A process-level OpenCode key or database belongs to the default
        // account; a named account reads only its own folder.
        if provider == "opencode" {
            environment.retain(|(name, _)| name != "OPENCODE_API_KEY" && name != "OPENCODE_DB");
        }
        scopes.push((id.to_owned(), environment));
    }
    scopes
}

fn runtime_for_provider(runtimes: &[Value], provider: &str, online_only: bool) -> Option<Value> {
    runtimes
        .iter()
        .find(|runtime| {
            runtime["provider"] == provider && (!online_only || runtime["status"] == "online")
        })
        .cloned()
}

fn runtime_executable(runtime: &Value) -> (PathBuf, Vec<String>) {
    (
        PathBuf::from(runtime["executablePath"].as_str().unwrap_or("")),
        runtime["launchArgs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

pub(crate) async fn poll_codex_quota(
    st: &AppState,
    runtime_value: Value,
    account_id: String,
    environment: Vec<(String, String)>,
    timeout: std::time::Duration,
) {
    let Some(runtime_id) = runtime_value["id"].as_str().map(str::to_owned) else { return };
    let runtime = runtime_from(&runtime_value);
    let normalize_runtime_id = runtime_id.clone();
    let normalize_account_id = account_id.clone();
    let adapter = st.adapters.codex.clone();
    let gate_key = format!("codex:{account_id}");
    let outcome = quota::poll_with_timeout(
        &st.quota_poll_gate,
        &gate_key,
        timeout,
        || {
            let adapter = adapter.clone();
            let runtime = runtime.clone();
            let environment = environment.clone();
            let normalize_runtime_id = normalize_runtime_id.clone();
            let normalize_account_id = normalize_account_id.clone();
            async move {
                let raw = adapter.read_account_quota(&runtime, &environment).await.map_err(|error| match error {
                    retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_) => PollFailure::Timeout,
                    retinue_agent_core::AdapterError::Process(message) if message.contains("timed out") => PollFailure::Timeout,
                    retinue_agent_core::AdapterError::Protocol(_) => PollFailure::Protocol,
                    _ => PollFailure::Unavailable,
                })?;
                let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                let normalized = normalize_codex_quota(&normalize_runtime_id, &normalize_account_id, &raw, &fetched_at).ok_or(PollFailure::Protocol)?;
                Ok((normalized, fetched_at))
            }
        },
    ).await;

    persist_quota_outcome(st, "codex", &account_id, &runtime_id, outcome).await;
}

pub(crate) async fn emit_quota_snapshot(st: &AppState) {
    if let Ok(quotas) = st.db.quota_snapshots() {
        for quota in quotas {
            if let Some(provider) = quota["provider"].as_str().filter(|provider| ["codex", "claude", "opencode", "grok", "antigravity"].contains(provider)) {
                st.emit("quota.updated", json!({"provider":provider,"accountId":quota["accountId"],"quota":quota})).await;
            }
        }
    }
}

pub(crate) async fn poll_provider_quotas(st: &AppState) {
    let runtimes = st.runtimes.read().await.clone();
    // Codex's numbers come from its own app server, never from a stored
    // sign-in, so its bars need no switch (as before 11 December 2026).
    if let Some(runtime) = runtime_for_provider(&runtimes, "codex", true) {
        for (account_id, environment) in account_scopes(st, "codex") {
            poll_codex_quota(st, runtime.clone(), account_id, environment, QUOTA_REQUEST_TIMEOUT).await;
        }
    }
    poll_local_provider_quotas(st).await;
}

/// Claude, OpenCode, Grok Build and Antigravity: the providers whose usage
/// comes from the coding agent's own sign-in or its own `usage --json`.
pub(crate) async fn poll_local_provider_quotas(st: &AppState) {
    let disabled = disabled_runtimes(&st.db);
    let runtimes = st.runtimes.read().await.iter().filter(|runtime| !runtime_is_disabled(runtime, &disabled)).cloned().collect::<Vec<_>>();
    let read_on = usage_read_cli_sign_ins(st);

    for provider in ["claude", "opencode"] {
        let Some(runtime) = runtime_for_provider(&runtimes, provider, false) else { continue };
        let Some(runtime_id) = runtime["id"].as_str().map(str::to_owned) else { continue };
        for (account_id, environment) in account_scopes(st, provider) {
            if !read_on {
                persist_read_off(st, provider, &runtime_id, &account_id).await;
                continue;
            }
            let env = environment.clone();
            let account = account_id.clone();
            poll_local_quota(st, provider, &account_id, &runtime_id, move |runtime_id: String, fetched_at: String| {
                let env = env.clone();
                let account = account.clone();
                async move {
                    match provider {
                        "claude" => quota_sources::fetch_claude_quota(runtime_id, account, env, fetched_at).await,
                        _ => quota_sources::fetch_opencode_go_quota(runtime_id, account, env, fetched_at).await,
                    }
                }
            }, QUOTA_REQUEST_TIMEOUT).await;
        }
    }

    for provider in ["grok", "antigravity"] {
        let Some(runtime) = runtime_for_provider(&runtimes, provider, false) else { continue };
        let Some(runtime_id) = runtime["id"].as_str().map(str::to_owned) else { continue };
        if !read_on {
            persist_read_off(st, provider, &runtime_id, "").await;
            continue;
        }
        let (executable, launch_args) = runtime_executable(&runtime);
        poll_local_quota(st, provider, "", &runtime_id, move |runtime_id: String, fetched_at: String| {
            let executable = executable.clone();
            let launch_args = launch_args.clone();
            async move {
                if provider == "grok" {
                    quota_sources::fetch_grok_quota(runtime_id, String::new(), executable, launch_args, fetched_at).await
                } else {
                    quota_sources::fetch_antigravity_quota(runtime_id, String::new(), executable, launch_args, fetched_at).await
                }
            }
        }, QUOTA_REQUEST_TIMEOUT).await;
    }
}

/// The owner's switch for reading the coding agents' stored sign-ins
/// (`usage.readCliSignIns`, off unless it is an explicit `true`). It gates the
/// four whose bars read a sign-in or run the agent's own `usage --json`
/// (Claude, OpenCode, Grok Build, Antigravity). Codex asks its own app server
/// and needs no switch.
pub(crate) fn usage_read_cli_sign_ins(st: &AppState) -> bool {
    st.db.settings().ok().is_some_and(|settings| settings["usage.readCliSignIns"] == true)
}

/// The read is off (or was just turned off): report `read_off` where a missing
/// credential would be reported, and keep no snapshot, so no stale bar shows and
/// the retry policy sees an unknown reset instead of probing.
pub(crate) async fn persist_read_off(st: &AppState, provider: &str, runtime_id: &str, account_id: &str) {
    let attempted = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Err(error) = st.db.clear_quota_snapshot(provider, account_id, runtime_id, &attempted, quota_failure_code(PollFailure::ReadOff)) {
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
/// drops the bars it produced at once, for every provider and every account.
pub(crate) async fn apply_usage_read_switch(st: &AppState, on: bool) {
    if on {
        let state = st.clone();
        tokio::spawn(async move { poll_provider_quotas(&state).await; });
        return;
    }
    let runtimes = st.runtimes.read().await.clone();
    for provider in ["claude", "opencode", "grok", "antigravity"] {
        let Some(runtime_id) = runtime_for_provider(&runtimes, provider, false)
            .and_then(|runtime| runtime["id"].as_str().map(str::to_owned))
            .or(local_runtime_id(st, provider).await)
        else {
            continue;
        };
        for (account_id, _) in account_scopes(st, provider) {
            persist_read_off(st, provider, &runtime_id, &account_id).await;
        }
    }
}

/// One bounded refresh of a provider's quota snapshot, used by the retry
/// policy when its cached reset time is missing or stale.
pub(crate) async fn refresh_provider_quota(st: &AppState, provider: &str, timeout: std::time::Duration) {
    let disabled = disabled_runtimes(&st.db);
    let runtimes = st.runtimes.read().await.iter().filter(|runtime| !runtime_is_disabled(runtime, &disabled)).cloned().collect::<Vec<_>>();
    let read_on = usage_read_cli_sign_ins(st);

    if provider == "codex" {
        let Some(runtime) = runtime_for_provider(&runtimes, "codex", true) else { return };
        for (account_id, environment) in account_scopes(st, "codex") {
            poll_codex_quota(st, runtime.clone(), account_id, environment, timeout).await;
        }
        return;
    }

    if matches!(provider, "claude" | "opencode") {
        let Some(runtime) = runtime_for_provider(&runtimes, provider, false) else { return };
        let Some(runtime_id) = runtime["id"].as_str().map(str::to_owned) else { return };
        let scopes = account_scopes(st, provider);
        if !read_on {
            for (account_id, _) in scopes {
                persist_read_off(st, provider, &runtime_id, &account_id).await;
            }
            return;
        }
        for (account_id, environment) in scopes {
            let env = environment.clone();
            let account = account_id.clone();
            poll_local_quota(st, provider, &account_id, &runtime_id, move |runtime_id: String, fetched_at: String| {
                let env = env.clone();
                let account = account.clone();
                async move {
                    match provider {
                        "claude" => quota_sources::fetch_claude_quota(runtime_id, account, env, fetched_at).await,
                        _ => quota_sources::fetch_opencode_go_quota(runtime_id, account, env, fetched_at).await,
                    }
                }
            }, timeout).await;
        }
        return;
    }

    if matches!(provider, "grok" | "antigravity") {
        let Some(runtime) = runtime_for_provider(&runtimes, provider, false) else { return };
        let Some(runtime_id) = runtime["id"].as_str().map(str::to_owned) else { return };
        if !read_on {
            persist_read_off(st, provider, &runtime_id, "").await;
            return;
        }
        let (executable, launch_args) = runtime_executable(&runtime);
        poll_local_quota(st, provider, "", &runtime_id, move |runtime_id: String, fetched_at: String| {
            let executable = executable.clone();
            let launch_args = launch_args.clone();
            async move {
                if provider == "grok" {
                    quota_sources::fetch_grok_quota(runtime_id, String::new(), executable, launch_args, fetched_at).await
                } else {
                    quota_sources::fetch_antigravity_quota(runtime_id, String::new(), executable, launch_args, fetched_at).await
                }
            }
        }, timeout).await;
    }
}

pub(crate) async fn poll_local_quota<F, Fut>(
    st: &AppState,
    provider: &str,
    account_id: &str,
    runtime_id: &str,
    fetch: F,
    timeout: std::time::Duration,
)
where
    F: Fn(String, String) -> Fut,
    Fut: std::future::Future<Output = Result<quota::ProviderQuota, quota_sources::SourceFailure>>,
{
    // The one gate every local read passes through: `poll_provider_quotas`,
    // `quota.refresh`, the retry policy and the switch itself all arrive here, so
    // with the switch off no path can open a credential file or the credential
    // database. `fetch` is never called; nothing is read.
    if !usage_read_cli_sign_ins(st) {
        persist_read_off(st, provider, runtime_id, account_id).await;
        return;
    }
    let runtime_id = runtime_id.to_owned();
    let provider_name = provider.to_owned();
    let gate_key = format!("{provider}:{account_id}");
    let outcome = quota::poll_with_timeout(&st.quota_poll_gate, &gate_key, timeout, || {
        let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let snapshot = fetch(runtime_id.clone(), fetched_at.clone());
        async move { Ok((snapshot.await.map_err(source_failure)?, fetched_at)) }
    }).await;
    persist_quota_outcome(st, &provider_name, account_id, &runtime_id, outcome).await;
}

/// A successful sign-in clears that account's poll backoff and reads its usage
/// at once. Bounded by the same poll gate and timeout as any other read.
pub(crate) async fn poll_after_sign_in(st: &AppState, provider: &str, account_id: &str) {
    {
        let mut gate = st.quota_poll_gate.lock().await;
        gate.clear_retry(&format!("{provider}:{account_id}"));
    }
    refresh_provider_quota(st, provider, QUOTA_REQUEST_TIMEOUT).await;
}

/// Whether a reading says the account is blocked: ordinary use refused or an
/// account-wide window is full. A per-model limit describes one model only and
/// never blocks the whole account.
fn snapshot_blocked(snapshot: &Value) -> bool {
    if snapshot["ordinaryUsageAllowed"] == false { return true; }
    let limits = snapshot["limits"].as_array();
    if let Some(limits) = limits.filter(|limits| !limits.is_empty()) {
        return limits.iter().filter(|limit| limit["model"].as_str().is_none_or(|model| model.trim().is_empty())).any(|limit| {
            [&limit["primary"], &limit["secondary"]].iter().any(|window| window["usedPercent"].as_u64().is_some_and(|used| used >= 100))
        });
    }
    snapshot["windows"].as_array().into_iter().flatten().any(|window| window["usedPercent"].as_u64().is_some_and(|used| used >= 100))
}

/// Release waiting conversations only when the previous reading showed the
/// account blocked and the newer reading has at least one window and shows
/// room again. A still-blocked reading, or one with no windows, releases
/// nothing (each release costs a recovery attempt).
fn early_release(previous: Option<&Value>, next: &Value) -> bool {
    let Some(previous) = previous else { return false; };
    if !snapshot_blocked(previous) { return false; }
    next["windows"].as_array().is_some_and(|windows| !windows.is_empty()) && !snapshot_blocked(next)
}

/// Releases the conversations of an account that was blocked and is open now:
/// its held tasks are forgotten, conversations that auto-resume become due at
/// once, and one whose own auto-resume is off is taken out of `limited`
/// without sending anything.
pub(crate) async fn release_account_waiters(st: &AppState, provider: &str, account_id: &str) {
    crate::spent_accounts::forget(st, provider, account_id);
    let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    match st.db.watchdog_window_opened(provider, account_id, &now) {
        Ok(changed) => {
            for entry in changed {
                let Some(sid) = entry["sessionId"].as_str() else { continue; };
                if entry["released"] == true {
                    if let Ok(Some(message)) = st.db.limit_notice_set_state(sid, "ended") {
                        st.emit("message.completed", json!({"sessionId":sid,"messageId":message["id"],"role":"notice","message":message})).await;
                    }
                }
                if let Ok(summary) = st.db.session_event_summary(sid) { st.emit("session.changed", summary).await; }
            }
        }
        Err(error) => tracing::warn!("The conversations waiting for {provider} usage could not be released: {error}"),
    }
}

pub(crate) async fn persist_quota_outcome(
    st: &AppState,
    provider: &str,
    account_id: &str,
    runtime_id: &str,
    outcome: PollOutcome<(quota::ProviderQuota, String)>,
) {
    match outcome {
        PollOutcome::Skipped => {}
        PollOutcome::Updated((snapshot, fetched_at)) => {
            let normalized = serde_json::to_value(snapshot).unwrap_or(Value::Null);
            let previous = st.db.quota_snapshots().ok().unwrap_or_default().into_iter()
                .find(|row| row["provider"] == provider && row["accountId"].as_str().unwrap_or("") == account_id);
            if let Err(error) = st.db.save_quota_snapshot(provider, account_id, runtime_id, &normalized, &fetched_at) {
                tracing::warn!("{provider} quota snapshot could not be saved: {error}");
                return;
            }
            emit_quota_snapshot(st).await;
            if early_release(previous.as_ref().map(|row| &row["snapshot"]), &normalized) {
                release_account_waiters(st, provider, account_id).await;
            }
        }
        PollOutcome::Failed { failure, failure_count, backoff } => {
            let attempted = Utc::now();
            let retry_after = attempted + chrono::Duration::from_std(backoff).unwrap_or_default();
            let attempted = attempted.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let retry_after = retry_after.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            if let Err(error) = st.db.record_quota_failure(provider, account_id, runtime_id, &attempted, failure_count, &retry_after, quota_failure_code(failure)) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_command_drops_the_acp_arguments_and_reads_the_bare_cli() {
        let args = |command: &tokio::process::Command| {
            command
                .as_std()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let antigravity = crate::quota_sources::usage_command(
            "antigravity",
            Path::new("node"),
            &["C:/npm/agy.js".into(), "acp".into()],
        );
        assert_eq!(args(&antigravity), ["C:/npm/agy.js", "usage", "--json"]);
        let grok = crate::quota_sources::usage_command(
            "grok",
            Path::new("grok"),
            &["agent".into(), "stdio".into()],
        );
        assert_eq!(args(&grok), ["usage", "--json"]);
        let native = crate::quota_sources::usage_command(
            "antigravity",
            Path::new("agy"),
            &["acp".into()],
        );
        assert_eq!(args(&native), ["usage", "--json"]);
    }

    fn reading(provider: &str, used: u8, fetched_at: &str) -> quota::ProviderQuota {
        let window = quota::QuotaWindow {
            id: "primary".into(),
            kind: "session".into(),
            label: "Session".into(),
            used_percent: used,
            remaining_percent: 100 - used,
            resets_at: None,
            window_duration_mins: Some(300),
        };
        quota::ProviderQuota {
            provider: provider.into(),
            runtime_id: "rt-test".into(),
            account_id: String::new(),
            fetched_at: fetched_at.into(),
            ordinary_usage_allowed: Some(true),
            windows: vec![window.clone()],
            limits: vec![quota::QuotaLimit { label: "Codex".into(), model: None, primary: Some(window), secondary: None }],
            reset_credits: None,
        }
    }

    async fn limited_session(st: &AppState, sid: &str, account: &str, choice: Option<bool>) {
        let mut fields = json!({"name": format!("Agent {sid}"), "runtimeId": "rt-test"});
        if !account.is_empty() { fields["accountId"] = json!(account); }
        let agent = st.db.agent_create(&fields).unwrap().0["id"].as_str().unwrap().to_owned();
        st.db.create_session_for_agent(sid, "rt-test", "codex", ".", "Limited", Some(&agent)).unwrap();
        st.db.watchdog_limit_at(sid, Some("2030-01-01T00:00:00.000Z"), false).unwrap();
        if let Some(choice) = choice { st.db.session_limit_auto_resume(sid, choice).unwrap(); }
    }

    async fn read(st: &AppState, account: &str, snapshot: quota::ProviderQuota, at: &str) {
        persist_quota_outcome(st, "codex", account, "rt-test", PollOutcome::Updated((snapshot, at.to_owned()))).await;
    }

    #[tokio::test]
    async fn a_newer_reading_that_shows_room_releases_waiting_conversations_early() {
        let (st, _) = crate::phase2a_tests::state();
        limited_session(&st, "early-on", "", None).await;
        limited_session(&st, "early-off", "", Some(false)).await;
        limited_session(&st, "early-other", "acct-other", None).await;
        let notice_meta = json!({"kind": "usage_limit", "resetAt": "2030-01-01T00:00:00.000Z", "guessed": false, "source": "provider"});
        st.db.limit_notice_upsert("early-off", "Usage limit reached. It continues when the limit resets.", &notice_meta).unwrap();
        // A blocked reading on its own releases nothing.
        read(&st, "", reading("codex", 100, "2026-12-29T10:00:00.000Z"), "2026-12-29T10:00:00.000Z").await;
        assert_eq!(st.db.session_event_summary("early-on").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z", "a first blocked reading releases nothing");
        // Still blocked and unchanged: still waiting, reset untouched.
        read(&st, "", reading("codex", 100, "2026-12-29T10:05:00.000Z"), "2026-12-29T10:05:00.000Z").await;
        assert_eq!(st.db.session_event_summary("early-on").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z", "a blocked reading releases nothing");
        assert_eq!(st.db.session_event_summary("early-other").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z");
        // A newer reading that shows room.
        read(&st, "", reading("codex", 5, "2026-12-29T10:10:00.000Z"), "2026-12-29T10:10:00.000Z").await;
        let now_text = (Utc::now() + chrono::Duration::seconds(2)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let due = st.db.watchdog_due_sessions(&now_text).unwrap();
        assert!(due.contains(&"early-on".to_owned()), "auto-resume on becomes due: {due:?}");
        assert!(!due.contains(&"early-off".to_owned()), "auto-resume off never becomes due: {due:?}");
        assert!(!due.contains(&"early-other".to_owned()), "another account of the same provider is untouched: {due:?}");
        assert!(st.db.queue_list("early-on").unwrap().is_empty(), "nothing sends before the sweep");
        let off = st.db.session_event_summary("early-off").unwrap();
        assert_ne!(off["state"], "limited", "auto-resume off is marked no longer limited");
        assert!(off["limitedUntil"].is_null(), "{off}");
        let off_notice = st.db.session_detail("early-off").unwrap()["messages"].as_array().unwrap()[0].clone();
        assert_eq!(off_notice["meta"]["state"], "ended");
        // Another account of the same provider is untouched.
        let other = st.db.session_event_summary("early-other").unwrap();
        assert_eq!((&other["state"], &other["limitedUntil"]), (&json!("limited"), &json!("2030-01-01T00:00:00.000Z")));
    }

    #[tokio::test]
    async fn a_still_blocked_or_windowless_reading_never_releases() {
        let (st, _) = crate::phase2a_tests::state();
        limited_session(&st, "plan-on", "", Some(true)).await;
        read(&st, "", reading("codex", 100, "2026-12-29T10:00:00.000Z"), "2026-12-29T10:00:00.000Z").await;
        // A changed window shape or plan that is still blocked is not room.
        let mut blocked = reading("codex", 100, "2026-12-29T10:10:00.000Z");
        blocked.windows[0].window_duration_mins = Some(10_080);
        blocked.limits[0].secondary = blocked.limits[0].primary.clone();
        blocked.limits[0].primary.as_mut().unwrap().window_duration_mins = Some(10_080);
        read(&st, "", blocked, "2026-12-29T10:10:00.000Z").await;
        assert_eq!(st.db.session_event_summary("plan-on").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z", "a still-blocked reading never releases");
        // A reading with no windows at all does not count as room either.
        let mut windowless = reading("codex", 5, "2026-12-29T10:20:00.000Z");
        windowless.windows.clear();
        read(&st, "", windowless, "2026-12-29T10:20:00.000Z").await;
        assert_eq!(st.db.session_event_summary("plan-on").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z", "a windowless reading never releases");
    }

    #[tokio::test]
    async fn a_full_per_model_window_does_not_count_the_account_as_blocked() {
        let (st, _) = crate::phase2a_tests::state();
        limited_session(&st, "per-model", "", Some(true)).await;
        let mut account = reading("codex", 5, "2026-12-29T10:00:00.000Z");
        let mut opus = account.windows[0].clone();
        opus.id = "seven_day_opus".into();
        opus.used_percent = 100;
        opus.remaining_percent = 0;
        account.windows.push(opus.clone());
        account.limits.push(quota::QuotaLimit { label: "Claude Opus".into(), model: Some("opus".into()), primary: Some(opus), secondary: None });
        read(&st, "", account, "2026-12-29T10:00:00.000Z").await;
        read(&st, "", reading("codex", 5, "2026-12-29T10:10:00.000Z"), "2026-12-29T10:10:00.000Z").await;
        assert_eq!(st.db.session_event_summary("per-model").unwrap()["limitedUntil"], "2030-01-01T00:00:00.000Z", "a per-model full window never made the account blocked");
    }

    #[tokio::test]
    async fn a_named_account_scope_owns_its_folder_and_the_default_stays() {
        let (st, _) = crate::phase2a_tests::state();
        let dir = std::env::temp_dir().join(format!("retinue-scope-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        *st.team.data_dir.lock().unwrap() = Some(dir.clone());
        let account = st.db.account_create("claude", "Work").unwrap();
        let id = account["id"].as_str().unwrap().to_owned();
        let scopes = account_scopes(&st, "claude");
        assert_eq!(scopes.len(), 2, "the default plus the named account");
        assert_eq!(scopes[0].0, "");
        assert_eq!(scopes[1].0, id);
        let folder = dir.join("accounts").join(&id);
        assert_eq!(
            scopes[1].1.iter().find(|(name, _)| name == "CLAUDE_CONFIG_DIR").map(|(_, value)| value.as_str()),
            Some(folder.to_string_lossy().as_ref())
        );
        // Another provider's accounts never leak into this provider's scopes.
        assert_eq!(account_scopes(&st, "codex").len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    struct CountReads { reads: std::sync::atomic::AtomicUsize }

    #[async_trait::async_trait]
    impl retinue_agent_core::AgentAdapter for CountReads {
        async fn probe(&self, _: &retinue_agent_core::RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn new_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::NewSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn resume_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::ResumeSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn prompt(&self, _: &retinue_agent_core::SessionHandle, _: retinue_agent_core::PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn cancel(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn close_session(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn read_account_quota(&self, _: &retinue_agent_core::RuntimeSpec, _: &[(String, String)]) -> Result<Value, retinue_agent_core::AdapterError> {
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(json!({"rateLimits":{"primary":{"usedPercent":7,"windowDurationMins":300}}}))
        }
    }

    #[tokio::test]
    async fn a_successful_sign_in_reads_that_account_at_once_past_its_backoff() {
        let (mut st, _) = crate::phase2a_tests::state();
        crate::phase2a_tests::online_rt_test(&mut st).await;
        let adapter = std::sync::Arc::new(CountReads { reads: Default::default() });
        st.adapters = std::sync::Arc::new(crate::Adapters { acp: st.adapters.acp.clone(), codex: adapter.clone(), claude: st.adapters.claude.clone() });
        {
            let mut gate = st.quota_poll_gate.lock().await;
            assert!(gate.begin("codex:", std::time::Instant::now()));
            gate.fail("codex:", std::time::Instant::now());
        }
        poll_after_sign_in(&st, "codex", "").await;
        assert_eq!(adapter.reads.load(std::sync::atomic::Ordering::SeqCst), 1, "the sign-in read ran at once");
        let row = st.db.quota_snapshots().unwrap().into_iter().find(|row| row["provider"] == "codex").unwrap();
        assert_eq!(row["snapshot"]["windows"][0]["usedPercent"], 7);
        assert_eq!(row["lastError"], Value::Null);
        assert!(st.quota_poll_gate.lock().await.begin("codex:", std::time::Instant::now()), "the backoff was cleared");
    }
}
