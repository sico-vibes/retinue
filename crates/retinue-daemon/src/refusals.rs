//! Structured refusals (14 December 2026, `employee-ades.md` idea 3).
//!
//! Every refusal an agent meets keeps its sentence, for a person, and carries a
//! small machine-readable object beside it, so the model can correct itself and
//! the owner can group refusals by rule:
//!
//! ```json
//! {"refusal":{"action":"vault.reveal","reason":"excluded_action",
//!             "rule":"agent_actions.json","remediation":"..."}}
//! ```
//!
//! The reason is one of the seven fixed codes in [`CODES`]. The rule names the
//! file (and, when it helps, the check inside it) that refused. Nothing here
//! decides anything: a handler builds a [`Refusal`] only where it already
//! refuses a call.
//!
//! A daemon RPC carries the object in its error body (`RpcError.refusal`). The
//! tools that answer with plain text (`mcp.tools.call`, `ext.tools.call`) cannot
//! change their signature for one field, so they record the object in a
//! task-local slot: [`capturing`] wraps one tool call, and [`record`] fills the
//! slot. The MCP result builder reads it once and puts it in `structuredContent`
//! next to the unchanged text.

use crate::{derr, DispatchError};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::future::Future;

/// The fixed reason codes. A code explains what kind of refusal it was; the
/// rule names the check that refused.
pub(crate) const CODES: [&str; 7] = [
    "not_allowed_at_level",
    "excluded_action",
    "needs_owner_approval",
    "custody",
    "exec_rule",
    "full_access_refused",
    // 22 December 2026: the owner's pause for agents acting from outside.
    "paused_by_owner",
];

/// One refusal's machine-readable half.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Refusal {
    pub action: String,
    pub reason: &'static str,
    pub rule: String,
    pub remediation: String,
}

impl Refusal {
    pub(crate) fn new(action: impl Into<String>, reason: &'static str, rule: impl Into<String>, remediation: impl Into<String>) -> Self {
        let reason = CODES.iter().copied().find(|code| *code == reason).unwrap_or_else(|| panic!("unknown refusal reason {reason}"));
        Self { action: action.into(), reason, rule: rule.into(), remediation: remediation.into() }
    }

    /// The inner object: `{action, reason, rule, remediation}`.
    pub(crate) fn value(&self) -> Value {
        json!({
            "action": self.action,
            "reason": self.reason,
            "rule": self.rule,
            "remediation": self.remediation,
        })
    }

    /// The object the MCP result carries: `{"refusal":{...}}`.
    pub(crate) fn wrapped(&self) -> Value {
        json!({"refusal": self.value()})
    }
}

/// A refusal as a daemon error: `forbidden`, the same sentence, and the object
/// in the error body.
pub(crate) fn dispatch_refusal(refusal: Refusal, message: &str) -> DispatchError {
    record(&refusal);
    let (status, mut error) = derr("forbidden", message, StatusCode::FORBIDDEN);
    error.refusal = Some(refusal.value());
    (status, error)
}

tokio::task_local! {
    static SLOT: RefCell<Option<Value>>;
}

/// Runs one tool call with an empty refusal slot and returns whatever refusal
/// the call recorded, if any. Used by the two MCP result builders.
pub(crate) async fn capturing<T, F: Future<Output = T>>(future: F) -> (T, Option<Value>) {
    SLOT.scope(RefCell::new(None), async move {
        let value = future.await;
        let refusal = SLOT.with(|slot| slot.borrow_mut().take());
        (value, refusal)
    })
    .await
}

/// Records the refusal for the call being captured. Outside [`capturing`] this
/// is a no-op, so a daemon RPC that also reaches `record` keeps only its own
/// `RpcError.refusal`.
pub(crate) fn record(refusal: &Refusal) {
    let _ = SLOT.try_with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            *slot = Some(refusal.wrapped());
        }
    });
}

/// A refused text result: the sentence is returned unchanged and the object is
/// recorded for the result builder.
pub(crate) fn refuse<T: Into<String>>(refusal: Refusal, message: T) -> String {
    record(&refusal);
    message.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_object_carries_exactly_the_four_fields_and_a_fixed_reason() {
        let refusal = Refusal::new("task.cancel", "custody", "tasks.rs", "Report it blocked instead.");
        let value = refusal.wrapped();
        assert_eq!(value["refusal"]["action"], "task.cancel");
        assert_eq!(value["refusal"]["reason"], "custody");
        assert_eq!(value["refusal"]["rule"], "tasks.rs");
        assert_eq!(value["refusal"]["remediation"], "Report it blocked instead.");
        assert_eq!(value["refusal"].as_object().unwrap().len(), 4, "{value}");
        assert!(CODES.contains(&value["refusal"]["reason"].as_str().unwrap()));
    }

    #[test]
    fn a_refusal_keeps_its_sentence_and_puts_the_object_in_the_error_body() {
        let error = dispatch_refusal(Refusal::new("vault.reveal", "excluded_action", "agent_actions.json", "Use another action."), "vault.reveal is not available to agents.");
        assert_eq!(error.0, StatusCode::FORBIDDEN);
        assert_eq!(error.1.code, "forbidden");
        assert_eq!(error.1.message, "vault.reveal is not available to agents.", "the sentence is unchanged");
        assert_eq!(error.1.refusal.as_ref().unwrap()["reason"], "excluded_action");
    }

    #[tokio::test]
    async fn the_slot_carries_one_refusal_out_of_a_text_result() {
        let (result, refusal) = capturing(async {
            let value = refuse(Refusal::new("cancel_task", "custody", "tasks.rs", "Report it blocked."), "Only the CEO can cancel this task.");
            assert_eq!(value, "Only the CEO can cancel this task.", "the text is unchanged");
            value
        })
        .await;
        assert_eq!(result, "Only the CEO can cancel this task.");
        assert_eq!(refusal.unwrap()["refusal"]["action"], "cancel_task");
        // Outside a capture the slot is absent and recording is a quiet no-op.
        record(&Refusal::new("x", "custody", "tasks.rs", "none"));
    }

    #[test]
    #[should_panic(expected = "unknown refusal reason")]
    fn an_unknown_reason_is_a_programming_error_and_never_reaches_the_wire() {
        let _ = Refusal::new("x", "made_up", "x.rs", "x");
    }
}
