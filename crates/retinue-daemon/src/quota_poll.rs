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
        || async move {
            let raw = adapter.read_account_quota(&runtime, &environment).await.map_err(|error| match error {
                retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_) => PollFailure::Timeout,
                retinue_agent_core::AdapterError::Process(message) if message.contains("timed out") => PollFailure::Timeout,
                retinue_agent_core::AdapterError::Protocol(_) => PollFailure::Protocol,
                _ => PollFailure::Unavailable,
            })?;
            let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let normalized = normalize_codex_quota(&normalize_runtime_id, &normalize_account_id, &raw, &fetched_at).ok_or(PollFailure::Protocol)?;
            Ok((normalized, fetched_at))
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
    F: FnOnce(String, String) -> Fut,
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
    let normalize_runtime_id = runtime_id.clone();
    let provider_name = provider.to_owned();
    let gate_key = format!("{provider}:{account_id}");
    let outcome = quota::poll_with_timeout(&st.quota_poll_gate, &gate_key, timeout, || async move {
        let fetched_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let snapshot = fetch(normalize_runtime_id, fetched_at.clone()).await.map_err(source_failure)?;
        Ok((snapshot, fetched_at))
    }).await;
    persist_quota_outcome(st, &provider_name, account_id, &runtime_id, outcome).await;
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
            if let Err(error) = st.db.save_quota_snapshot(provider, account_id, runtime_id, &normalized, &fetched_at) {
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
}
