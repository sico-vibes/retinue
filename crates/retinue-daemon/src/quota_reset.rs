//! Spending a reset credit is a write on the owner's account. The daemon never
//! spends on a call's own authority: `quota.consumeResetCredit` first returns a
//! card, and the spend runs only when the owner answers that card with
//! `approvalId` and `decision: "approve"` from the desktop window. Full access
//! is not consulted, a chat channel cannot answer it, and the card's event is
//! `drop` in `tiers.json` so it never reaches a remote device.

use super::*;
use std::sync::{Mutex as SyncMutex, OnceLock};

const APPROVAL_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

struct PendingReset {
    /// One daemon state per process in production; a test state gets its own
    /// cards so parallel tests cannot answer each other's.
    state: usize,
    provider: String,
    account_id: String,
    runtime_id: String,
    credit_id: Option<String>,
    request_id: String,
    environment: Vec<(String, String)>,
    expires_at: std::time::Instant,
}

fn state_key(st: &AppState) -> usize {
    Arc::as_ptr(&st.token) as usize
}

fn pending() -> &'static SyncMutex<HashMap<String, PendingReset>> {
    static PENDING: OnceLock<SyncMutex<HashMap<String, PendingReset>>> = OnceLock::new();
    PENDING.get_or_init(|| SyncMutex::new(HashMap::new()))
}

fn desktop_only(origin: DispatchOrigin) -> DispatchError {
    let (code, message) = match origin {
        DispatchOrigin::Web => (
            "forbidden_web",
            "Spending a reset credit happens only from the desktop app, where the owner card exists.",
        ),
        DispatchOrigin::Remote => (
            "forbidden_remote",
            "Spending a reset credit happens only from the desktop app, never from a paired device.",
        ),
        _ => (
            "forbidden",
            "Spending a reset credit happens only from the desktop app.",
        ),
    };
    derr(code, message, StatusCode::FORBIDDEN)
}

fn valid_credit_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// The credit the window is asking to spend must be one the last read offered.
fn offered_credit(st: &AppState, provider: &str, account_id: &str, credit_id: Option<&str>) -> Result<(), DispatchError> {
    let rows = st.db.quota_snapshots().map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    let row = rows.iter().find(|row| row["provider"] == provider && row["accountId"].as_str().unwrap_or("") == account_id);
    let Some(snapshot) = row.and_then(|row| row["snapshot"].as_object()) else {
        return Err(derr("invalid_argument", "Read this provider's usage before spending a reset credit.", StatusCode::BAD_REQUEST));
    };
    let credits = &snapshot["resetCredits"];
    if credits["availableCount"].as_u64().unwrap_or(0) == 0 {
        return Err(derr("invalid_argument", "No reset credit is available to spend.", StatusCode::BAD_REQUEST));
    }
    if provider == "claude" {
        let offered = credit_id.is_some_and(|credit_id| {
            credits["options"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|option| option["creditId"].as_str() == Some(credit_id))
        });
        if !offered {
            return Err(derr("invalid_argument", "That reset credit is no longer offered. Read the usage again.", StatusCode::BAD_REQUEST));
        }
    }
    Ok(())
}

/// The card's question and its consequences in plain words (C-23, 22 December
/// 2026), from the last read alone: what goes back to full, how many credits are
/// left and when this one ends. A fact that was not read is left out. The
/// credit's id is an internal word and stays in the payload's own field.
fn card_words(st: &AppState, provider: &str, account_id: &str, credit_id: Option<&str>) -> (String, String) {
    let name = crate::provider_display_name(provider);
    let credits = st.db.quota_snapshots().unwrap_or_default().into_iter()
        .find(|row| row["provider"] == provider && row["accountId"].as_str().unwrap_or("") == account_id)
        .map(|row| row["snapshot"]["resetCredits"].clone())
        .unwrap_or_default();
    let option = credits["options"].as_array().into_iter().flatten().find(|option| credit_id.is_some() && option["creditId"].as_str() == credit_id).cloned();
    let mut sentences = Vec::new();
    if let Some(description) = option.as_ref().and_then(|option| option["description"].as_str()) { sentences.push(description.replacen("Refills", "Using it now refills", 1)); }
    let from = option.as_ref().unwrap_or(&credits);
    let count = from["availableCount"].as_u64().filter(|count| *count > 0);
    let expires = from["expiresAt"].as_str().or_else(|| option.is_none().then(|| credits["nextExpiresAt"].as_str()).flatten())
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()).map(|at| at.format("%-d %B").to_string());
    let have = count.map(|count| if count == 1 { "This is the only one you have".to_owned() } else { format!("You have {count} of these") });
    match (have, expires) {
        (Some(have), Some(day)) => sentences.push(format!("{have}; {} expires on {day}.", if count == Some(1) { "it" } else { "the next one" })),
        (Some(have), None) => sentences.push(format!("{have}.")),
        (None, Some(day)) => sentences.push(format!("It expires on {day}.")),
        (None, None) => {}
    }
    sentences.push("This cannot be undone.".to_owned());
    (format!("Use one {name} reset credit?"), sentences.join(" "))
}

fn scope_for(st: &AppState, provider: &str, account_id: &str) -> Result<(String, Vec<(String, String)>), DispatchError> {
    let scope = crate::quota_poll::account_scopes(st, provider)
        .into_iter()
        .find(|(id, _)| id == account_id)
        .ok_or_else(|| derr("invalid_argument", "That account is not known for this provider.", StatusCode::BAD_REQUEST))?;
    Ok((String::new(), scope.1))
}

/// `quota.consumeResetCredit`:
///
/// * request: `{provider, accountId?, creditId?}` returns `{status:"pending", approval:{...}}`
///   and changes nothing on the account;
/// * answer: `{approvalId, decision}` where `decision` is `approve` or `deny`.
///   Only `approve` performs the spend.
pub(crate) async fn dispatch(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    if current_dispatch_origin() != DispatchOrigin::Desktop {
        return Err(desktop_only(current_dispatch_origin()));
    }
    if !crate::quota_poll::usage_read_cli_sign_ins(st) {
        return Err(derr("read_off", "Turn on usage reading before spending a reset credit.", StatusCode::BAD_REQUEST));
    }
    if let Some(approval_id) = p["approvalId"].as_str().filter(|id| !id.is_empty()) {
        return answer(st, approval_id, p["decision"].as_str().unwrap_or("")).await;
    }

    let provider = p["provider"].as_str().unwrap_or("");
    if !matches!(provider, "claude" | "codex") {
        return Err(derr("invalid_argument", "Only Claude and Codex reset credits can be spent.", StatusCode::BAD_REQUEST));
    }
    let account_id = p["accountId"].as_str().unwrap_or("").trim();
    if account_id.len() > 80 || account_id.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '-')) {
        return Err(derr("invalid_argument", "accountId is invalid.", StatusCode::BAD_REQUEST));
    }
    let credit_id = p["creditId"].as_str().map(str::trim).filter(|id| !id.is_empty());
    if let Some(credit_id) = credit_id {
        if !valid_credit_id(credit_id) {
            return Err(derr("invalid_argument", "creditId is invalid.", StatusCode::BAD_REQUEST));
        }
    }
    if provider == "claude" && credit_id.is_none() {
        return Err(derr("invalid_argument", "creditId is required for a Claude reset credit.", StatusCode::BAD_REQUEST));
    }
    offered_credit(st, provider, account_id, credit_id)?;
    let (runtime_id, environment) = {
        let (_, environment) = scope_for(st, provider, account_id)?;
        let runtime_id = crate::quota_poll::local_runtime_id(st, provider).await
            .ok_or_else(|| derr("not_found", "That coding agent is not installed.", StatusCode::NOT_FOUND))?;
        (runtime_id, environment)
    };

    let id = Uuid::new_v4().to_string();
    let request_id = Uuid::new_v4().to_string();
    let expires_at = std::time::Instant::now() + APPROVAL_TTL;
    {
        let mut pending = pending().lock().map_err(|_| derr("internal", "The reset-credit card is unavailable.", StatusCode::INTERNAL_SERVER_ERROR))?;
        // Expired cards are dropped here; one live card per account keeps the
        // owner's answer unambiguous.
        pending.retain(|_, waiting| waiting.expires_at > std::time::Instant::now());
        let state = state_key(st);
        if pending.values().any(|waiting| waiting.state == state && waiting.provider == provider && waiting.account_id == account_id) {
            return Err(derr("conflict", "A reset-credit card is already waiting for that account.", StatusCode::CONFLICT));
        }
        pending.insert(
            id.clone(),
            PendingReset {
                state,
                provider: provider.to_owned(),
                account_id: account_id.to_owned(),
                runtime_id,
                credit_id: credit_id.map(str::to_owned),
                request_id,
                environment,
                expires_at,
            },
        );
    }
    let (title, detail) = card_words(st, provider, account_id, credit_id);
    let approval = json!({
        "id": id, "kind": "quota_reset", "provider": provider, "accountId": account_id,
        "creditId": credit_id, "title": title,
        "detail": detail, "choices": ["approve", "deny"], "risk": "write",
        "status": "pending", "rememberable": false,
        "expiresAt": (Utc::now() + chrono::Duration::minutes(5)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    });
    st.emit("quota.resetApproval", approval.clone()).await;
    Ok(json!({"status": "pending", "approval": approval}))
}

async fn answer(st: &AppState, approval_id: &str, decision: &str) -> Result<Value, DispatchError> {
    if !matches!(decision, "approve" | "deny") {
        return Err(derr("invalid_argument", "decision must be \"approve\" or \"deny\".", StatusCode::BAD_REQUEST));
    }
    let waiting = {
        let mut pending = pending().lock().map_err(|_| derr("internal", "The reset-credit card is unavailable.", StatusCode::INTERNAL_SERVER_ERROR))?;
        let state = state_key(st);
        if pending.get(approval_id).is_some_and(|waiting| waiting.state != state) {
            return Err(derr("conflict", "That reset-credit card is not waiting. A spend needs an approved card.", StatusCode::CONFLICT));
        }
        let Some(waiting) = pending.remove(approval_id) else {
            return Err(derr("conflict", "That reset-credit card is not waiting. A spend needs an approved card.", StatusCode::CONFLICT));
        };
        waiting
    };
    if waiting.expires_at <= std::time::Instant::now() {
        return Err(derr("conflict", "That reset-credit card expired. Ask again to show a new one.", StatusCode::CONFLICT));
    }
    if decision == "deny" {
        st.emit("quota.resetApprovalResolved", json!({"approvalId": approval_id, "status": "denied"})).await;
        return Ok(json!({"status": "denied"}));
    }

    let outcome = match waiting.provider.as_str() {
        "claude" => {
            let credit_id = waiting.credit_id.as_deref().ok_or_else(|| derr("invalid_argument", "creditId is required for a Claude reset credit.", StatusCode::BAD_REQUEST))?;
            quota_sources::consume_claude_reset_credit(&waiting.environment, credit_id, &waiting.request_id).await
                .map_err(spend_error)?
        }
        "codex" => {
            let runtimes = st.runtimes.read().await.clone();
            let runtime = runtimes.iter().find(|runtime| runtime["provider"] == "codex" && runtime["id"] == waiting.runtime_id)
                .map(runtime_from)
                .ok_or_else(|| derr("not_found", "Codex is not installed.", StatusCode::NOT_FOUND))?;
            let outcome = st.adapters.codex.consume_reset_credit(&runtime, &waiting.environment, &waiting.request_id, waiting.credit_id.as_deref()).await
                .map_err(|error| derr("unavailable", &error.to_string(), StatusCode::BAD_GATEWAY))?;
            match outcome.as_str() {
                "reset" => quota_sources::ResetSpendOutcome::Reset,
                "nothingToReset" => quota_sources::ResetSpendOutcome::NothingToReset,
                "noCredit" => quota_sources::ResetSpendOutcome::NoCredit,
                "alreadyRedeemed" => quota_sources::ResetSpendOutcome::AlreadyRedeemed,
                _ => return Err(derr("protocol", "Codex returned an unknown reset outcome.", StatusCode::BAD_GATEWAY)),
            }
        }
        _ => unreachable!("only claude and codex cards are created"),
    };
    let spent = matches!(
        outcome,
        quota_sources::ResetSpendOutcome::Reset | quota_sources::ResetSpendOutcome::AlreadyRedeemed
    );
    st.emit("quota.resetApprovalResolved", json!({
        "approvalId": approval_id,
        "status": if spent { "spent" } else { "notSpent" },
        "provider": waiting.provider,
        "accountId": waiting.account_id,
        "outcome": outcome.as_str(),
    })).await;
    let state = st.clone();
    let (provider, account_id) = (waiting.provider.clone(), waiting.account_id.clone());
    let asked_at = Utc::now();
    tokio::spawn(async move {
        crate::quota_poll::refresh_provider_quota(&state, &provider, QUOTA_REQUEST_TIMEOUT).await;
        if spent && window_open_since(&state, &provider, &account_id, asked_at) {
            crate::spent_accounts::forget(&state, &provider, &account_id);
            let now = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            if let Err(error) = state.db.watchdog_window_opened(&provider, &account_id, &now) {
                tracing::warn!("The conversations waiting for {provider} usage could not be released: {error}");
            }
        }
    });
    Ok(json!({
        "status": if spent { "spent" } else { "notSpent" },
        "provider": waiting.provider,
        "accountId": waiting.account_id,
        "outcome": outcome.as_str(),
    }))
}

/// Whether a reading taken after the spend shows room in every window of that
/// account. An old reading, a failed one or one full window says no, and the
/// conversations wait for the reset time they were given (24 December 2026).
fn window_open_since(st: &AppState, provider: &str, account_id: &str, since: chrono::DateTime<Utc>) -> bool {
    let rows = st.db.quota_snapshots().unwrap_or_default();
    let Some(row) = rows.iter().find(|row| row["provider"] == provider && row["accountId"].as_str().unwrap_or("") == account_id) else { return false };
    let read_since = row["fetchedAt"].as_str()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .is_some_and(|at| at.timestamp_millis() >= since.timestamp_millis());
    let used = row["snapshot"]["windows"].as_array().into_iter().flatten().filter_map(|window| window["usedPercent"].as_u64()).collect::<Vec<_>>();
    read_since && row["snapshot"]["ordinaryUsageAllowed"] != false && !used.is_empty() && used.iter().all(|used| *used < 100)
}

fn spend_error(failure: quota_sources::SourceFailure) -> DispatchError {
    match failure {
        quota_sources::SourceFailure::NoCredentials | quota_sources::SourceFailure::SignedOut => {
            derr("signed_out", "Sign in to that coding agent again to spend a reset credit.", StatusCode::BAD_REQUEST)
        }
        quota_sources::SourceFailure::Unauthorized => {
            derr("unauthorized", "The provider refused that sign-in. Sign in again and retry.", StatusCode::UNAUTHORIZED)
        }
        quota_sources::SourceFailure::NoSubscription => {
            derr("no_subscription", "That account has no reset credits.", StatusCode::BAD_REQUEST)
        }
        quota_sources::SourceFailure::Unavailable => {
            derr("unavailable", "The provider could not be reached. Try again.", StatusCode::BAD_GATEWAY)
        }
        quota_sources::SourceFailure::Protocol => {
            derr("protocol", "The provider returned an answer Retinue could not read.", StatusCode::BAD_GATEWAY)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ready_state() -> AppState {
        let (st, _events) = crate::phase2a_tests::state();
        crate::dispatch(&st, "settings.set", json!({"key":"usage.readCliSignIns","value":true})).await.unwrap();
        *st.runtimes.write().await = vec![json!({"id":"rt-claude","provider":"claude","status":"online"})];
        st.db.save_quota_snapshot(
            "claude",
            "",
            "rt-claude",
            &json!({
                "provider":"claude",
                "resetCredits":{
                    "availableCount":1,
                    "nextCreditId":"g1",
                    "options":[{"creditId":"g1","kind":"session","label":"5-hour reset","description":"Refills your 5-hour limit.","availableCount":1}]
                }
            }),
            "2026-12-11T00:00:00Z",
        ).unwrap();
        st
    }

    #[tokio::test]
    async fn a_spend_needs_an_approved_card_and_never_happens_directly() {
        let st = ready_state().await;
        // A direct spend is not a thing: the first call only makes a card.
        let pending = dispatch(&st, &json!({"provider":"claude","creditId":"g1"})).await.unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["approval"]["kind"], "quota_reset");
        assert_eq!(pending["approval"]["choices"], json!(["approve", "deny"]));
        // Plain words, and the internal id only in its own field (C-23).
        assert_eq!(pending["approval"]["title"], "Use one Claude Code reset credit?");
        assert_eq!(pending["approval"]["detail"], "Using it now refills your 5-hour limit. This is the only one you have. This cannot be undone.");
        assert_eq!(pending["approval"]["creditId"], "g1");
        let approval_id = pending["approval"]["id"].as_str().unwrap().to_owned();

        // An approval id that was never issued is refused: no card, no spend.
        let refused = dispatch(&st, &json!({"approvalId":"not-a-card","decision":"approve"})).await.unwrap_err();
        assert_eq!(refused.1.code, "conflict");
        assert!(refused.1.message.contains("approved card"), "{}", refused.1.message);

        // The owner says no: nothing is spent and the card is gone.
        assert_eq!(dispatch(&st, &json!({"approvalId":approval_id,"decision":"deny"})).await.unwrap()["status"], "denied");
        let again = dispatch(&st, &json!({"approvalId":approval_id,"decision":"approve"})).await.unwrap_err();
        assert_eq!(again.1.code, "conflict");
    }

    #[tokio::test]
    async fn the_card_says_only_what_the_last_read_knew() {
        let (st, _events) = crate::phase2a_tests::state();
        let save = |credits: Value| st.db.save_quota_snapshot("claude", "", "rt-claude", &json!({"provider":"claude","resetCredits":credits}), "2026-12-11T00:00:00Z").unwrap();
        save(json!({"availableCount":2,"options":[{"creditId":"g1","description":"Refills your weekly limit.","availableCount":2,"expiresAt":"2026-12-27T10:00:00Z"}]}));
        assert_eq!(card_words(&st, "claude", "", Some("g1")).1, "Using it now refills your weekly limit. You have 2 of these; the next one expires on 27 December. This cannot be undone.");
        // Codex says how many and nothing about which limit, so the card does not either.
        st.db.save_quota_snapshot("codex", "", "rt-codex", &json!({"provider":"codex","resetCredits":{"availableCount":1}}), "2026-12-11T00:00:00Z").unwrap();
        assert_eq!(card_words(&st, "codex", "", None).1, "This is the only one you have. This cannot be undone.");
        assert_eq!(card_words(&st, "claude", "nobody", None).1, "This cannot be undone.");
    }

    #[tokio::test]
    async fn a_web_or_remote_window_can_never_spend_and_the_switch_gates_the_read() {
        let (st, _events) = crate::phase2a_tests::state();
        let request = json!({"provider":"claude","creditId":"g1"});
        let web = crate::dispatch_as(DispatchOrigin::Web, &st, "quota.consumeResetCredit", request.clone()).await.unwrap_err();
        assert_eq!(web.1.code, "forbidden_web");
        let remote = crate::dispatch_as(DispatchOrigin::Remote, &st, "quota.consumeResetCredit", request.clone()).await.unwrap_err();
        assert_eq!(remote.1.code, "forbidden_remote");
        // The desktop, with the sign-in read off, is refused too.
        let off = dispatch(&st, &request).await.unwrap_err();
        assert_eq!(off.1.code, "read_off");
    }

    /// A Codex account that takes the credit and then reads as `used` per cent used.
    struct ResetAdapter { used: u64 }

    #[async_trait::async_trait]
    impl retinue_agent_core::AgentAdapter for ResetAdapter {
        async fn probe(&self, _: &retinue_agent_core::RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn new_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::NewSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn resume_session(&self, _: &retinue_agent_core::RuntimeSpec, _: retinue_agent_core::ResumeSessionRequest, _: retinue_agent_core::EventSender) -> Result<retinue_agent_core::SessionHandle, retinue_agent_core::AdapterError> { Err(retinue_agent_core::AdapterError::Unsupported("test".into())) }
        async fn prompt(&self, _: &retinue_agent_core::SessionHandle, _: retinue_agent_core::PromptRequest) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn cancel(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn close_session(&self, _: &retinue_agent_core::SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
        async fn read_account_quota(&self, _: &retinue_agent_core::RuntimeSpec, _: &[(String, String)]) -> Result<Value, retinue_agent_core::AdapterError> {
            Ok(json!({"rateLimits":{"primary":{"usedPercent":self.used,"windowDurationMins":300},"secondary":{"usedPercent":5,"windowDurationMins":10080}}}))
        }
        async fn consume_reset_credit(&self, _: &retinue_agent_core::RuntimeSpec, _: &[(String, String)], _: &str, _: Option<&str>) -> Result<String, retinue_agent_core::AdapterError> { Ok("reset".into()) }
    }

    /// 24 December 2026: spending a credit refilled the account and left every
    /// conversation that was waiting for it waiting until the old reset time.
    #[tokio::test]
    async fn a_spent_credit_lets_that_accounts_limited_conversations_go_on() {
        for (used, resumed) in [(5, vec!["mine-one", "mine-two"]), (100, vec![])] {
            let (mut st, _) = crate::phase2a_tests::state();
            let mut events = st.events.subscribe();
            crate::phase2a_tests::online_rt_test(&mut st).await;
            st.adapters = std::sync::Arc::new(crate::Adapters { acp: st.adapters.acp.clone(), codex: std::sync::Arc::new(ResetAdapter { used }), claude: st.adapters.claude.clone() });
            crate::dispatch(&st, "settings.set", json!({"key":"usage.readCliSignIns","value":true})).await.unwrap();
            let account = st.db.account_create("codex", "Other").unwrap()["id"].as_str().unwrap().to_owned();
            let mine = st.db.agent_create(&json!({"name":"Mine","runtimeId":"rt-test"})).unwrap().0;
            let theirs = st.db.agent_create(&json!({"name":"Theirs","runtimeId":"rt-test","accountId":account})).unwrap().0;
            let reset = (Utc::now() + chrono::Duration::days(3)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            for (sid, agent) in [("mine-one", &mine), ("mine-two", &mine), ("mine-snoozed", &mine), ("another-account", &theirs)] {
                st.db.create_session_for_agent(sid, "rt-test", "codex", ".", "Limited", agent["id"].as_str()).unwrap();
                st.db.watchdog_limit(sid, Some(&reset)).unwrap();
                crate::spent_accounts::note_limited(&st, sid, Utc::now() + chrono::Duration::days(3));
            }
            // The owner put this one away, so it stays away.
            crate::dispatch(&st, "session.limit.snooze", json!({"sessionId":"mine-snoozed","snoozed":true})).await.unwrap();
            st.db.save_quota_snapshot("codex", "", "rt-test", &json!({"provider":"codex","resetCredits":{"availableCount":1}}), "2026-12-11T00:00:00Z").unwrap();
            let card = dispatch(&st, &json!({"provider":"codex"})).await.unwrap()["approval"]["id"].clone();
            assert_eq!(dispatch(&st, &json!({"approvalId":card,"decision":"approve"})).await.unwrap()["status"], "spent");
            // The reading after the spend, then the moment its effect is written.
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while events.recv().await.unwrap().event_type != "quota.updated" {}
            }).await.expect("the usage is read again");
            let now = || Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            for _ in 0..40 {
                if !resumed.is_empty() && st.db.watchdog_due_sessions(&now()).unwrap().len() == resumed.len() { break; }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            let mut due = st.db.watchdog_due_sessions(&now()).unwrap();
            due.sort();
            assert_eq!(due, resumed, "after a reading of {used} per cent");
            // The same for the tasks that wait for it, and only for that account (R1-05).
            let held = |agent: &Value| crate::spent_accounts::held_until(&st, agent["id"].as_str().unwrap()).is_some();
            assert_eq!((held(&mine), held(&theirs)), (resumed.is_empty(), true), "after a reading of {used} per cent");
        }
    }

    #[tokio::test]
    async fn an_unknown_or_missing_credit_is_refused_before_a_card_exists() {
        let st = ready_state().await;
        let unknown = dispatch(&st, &json!({"provider":"claude","creditId":"not-offered"})).await.unwrap_err();
        assert_eq!(unknown.1.code, "invalid_argument");
        let missing = dispatch(&st, &json!({"provider":"claude"})).await.unwrap_err();
        assert_eq!(missing.1.code, "invalid_argument");
        // Codex's credits have no per-kind options; its availability is the count.
        st.db.save_quota_snapshot("codex", "", "rt-codex", &json!({"provider":"codex","resetCredits":{"availableCount":1}}), "2026-12-11T00:00:00Z").unwrap();
        let codex_on_claude = dispatch(&st, &json!({"provider":"codex"})).await.unwrap_err();
        assert_eq!(codex_on_claude.1.code, "not_found", "no Codex runtime here");
    }
}

