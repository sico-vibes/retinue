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
    let name = match provider {
        "claude" => "Claude",
        _ => "Codex",
    };
    let detail = match credit_id {
        Some(credit_id) => format!("Spend one {name} reset credit ({credit_id}) on your account. This is a write on your provider account and cannot be undone."),
        None => format!("Spend one {name} reset credit on your account. This is a write on your provider account and cannot be undone."),
    };
    let approval = json!({
        "id": id, "kind": "quota_reset", "provider": provider, "accountId": account_id,
        "creditId": credit_id, "title": format!("Spend one {name} reset credit?"),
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
    let provider = waiting.provider.clone();
    tokio::spawn(async move {
        crate::quota_poll::refresh_provider_quota(&state, &provider, QUOTA_REQUEST_TIMEOUT).await;
    });
    Ok(json!({
        "status": if spent { "spent" } else { "notSpent" },
        "provider": waiting.provider,
        "accountId": waiting.account_id,
        "outcome": outcome.as_str(),
    }))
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

