//! Offline detection for provider failures.
//!
//! DNS and unreachable errors mean the computer has no network, not that the
//! provider refused the request. A refused certificate is different: retrying
//! cannot fix it. The retry policy itself still lives in `retry.rs`; this module
//! only recognises the evidence, records the existing transient hint, and calls
//! the existing scheduling hook.

use crate::AppState;
use serde_json::{json, Value};

const OFFLINE_EVIDENCE: [&str; 20] = [
    "enotfound",
    "eai_again",
    "enetunreach",
    "ehostunreach",
    "enetdown",
    "getaddrinfo",
    "could not resolve",
    "failed to resolve",
    "name or service not known",
    "temporary failure in name resolution",
    "no such host",
    "dns error",
    "dns lookup",
    "network is unreachable",
    "network unreachable",
    "host is unreachable",
    "no route to host",
    "you are offline",
    "computer is offline",
    "internet connection appears to be offline",
];

const CERTIFICATE_EVIDENCE: [&str; 10] = [
    "certificate",
    "cert_",
    "x509",
    "self signed",
    "self-signed",
    "tls handshake",
    "ssl handshake",
    "unable to verify the first certificate",
    "cert verify failed",
    "unknown issuer",
];

/// Whether a provider failure says the computer is offline (DNS or
/// unreachable), never a refused certificate.
pub(crate) fn is_network_down(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    !certificate_refused(&lower) && OFFLINE_EVIDENCE.iter().any(|evidence| lower.contains(evidence))
}

/// Whether a provider failure names a refused certificate. Such a failure is
/// never `network_down`: another attempt will be refused the same way.
pub(crate) fn certificate_refused(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    CERTIFICATE_EVIDENCE.iter().any(|evidence| lower.contains(evidence))
}

/// For an offline failure, record the existing transient retry hint and call
/// the existing scheduler. Returns true when this was an offline failure.
///
/// The existing queue and its three-attempt cap decide the rest. `retry.rs`
/// still gates transient retries on `experimental.autoRetry`; whether an offline
/// turn should retry with that switch off is the retry owner's decision.
pub(crate) async fn note_offline_failure(
    st: &AppState,
    session_id: &str,
    turn_id: &str,
    failure_class: &str,
    detail: Option<&str>,
) -> bool {
    if matches!(failure_class, "permission_denied" | "unauthenticated" | "context" | "history_refused") {
        return false;
    }
    let Some(detail) = detail.filter(|detail| !detail.trim().is_empty()) else { return false };
    if !is_network_down(detail) {
        return false;
    }
    let data = st.db.turn_data(turn_id).unwrap_or(Value::Null);
    if !data["hint"].is_object() {
        // The retry policy knows the short transient schedule as `overloaded`;
        // the turn's own problem code still comes from the offline evidence.
        let _ = st.db.merge_turn_data(turn_id, &json!({"hint":{"kind":"overloaded","retryAfterSecs":null}}));
    }
    crate::retry::after_failed_turn(st, session_id, Some(turn_id)).await;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_evidence_is_dns_or_unreachable_and_never_a_refused_certificate() {
        for text in [
            "error sending request: dns error: failed to lookup address information: getaddrinfo failed",
            "request failed: error trying to connect: dns error: failed to lookup address information",
            "getaddrinfo ENOTFOUND api.openai.com",
            "connect error: Network is unreachable (os error 101)",
            "dial tcp: lookup api.anthropic.com: no such host",
            "EHOSTUNREACH",
        ] {
            assert!(is_network_down(text), "{text}");
        }
        for text in [
            "tls handshake failure: certificate verify failed",
            "invalid peer certificate: UnknownIssuer",
            "SSL certificate problem: self signed certificate",
            "error:0A000086:SSL routines::certificate verify failed",
        ] {
            assert!(certificate_refused(text), "{text}");
            assert!(!is_network_down(text), "a refused certificate is not offline: {text}");
        }
        assert!(!is_network_down("rate limit exceeded"));
        assert!(!is_network_down("connection refused"));
        assert!(!is_network_down("the model is offline"), "a provider saying its model is offline is not this computer");
        assert!(is_network_down("You are offline. Check your internet connection."));
        assert!(is_network_down("Your internet connection appears to be offline."));
    }
}
