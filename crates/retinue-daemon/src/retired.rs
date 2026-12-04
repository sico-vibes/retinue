//! Coding agents Retinue no longer supports (owner decision, 3 December 2026).
//!
//! The owner kept five provider ids: `claude`, `codex`, `opencode`,
//! `antigravity` (`agy`) and `grok` (Grok Build), and removed every other. This
//! module is the one place that remembers the removed ids, so the rest of the
//! daemon can answer three questions without repeating a list:
//!
//! - **A stored bot on one is never deleted or moved.** Its saved runtime row is
//!   retired by `runtimes::persist_runtime_discovery`, and [`annotate_agents`]
//!   adds `runtimeAvailable: false` and the plain [`REMOVED_AGENT_REASON`] to the
//!   rows the window reads. Conversations stay readable as before.
//! - **It cannot be chosen again.** [`refuse_removed_runtime`] answers
//!   `invalid_argument` when a create, a settings save or a hire names a runtime
//!   whose saved provider is removed.
//! - **The Pi keys Retinue used to hold are gone.** [`cleanup_pi_keys`] runs once
//!   per install at startup and deletes only its own `Retinue/pi/<provider>`
//!   entries in the secret store. It never reads or touches Pi's own
//!   `auth.json`, which belongs to Pi.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use retinue_storage::Storage;
use serde_json::{json, Value};

/// The provider ids Retinue used to offer and no longer does. `cursor` is the old
/// Cursor CLI (`agent acp`), replaced by Grok Build (`grok`) on 3 December 2026.
pub(crate) const REMOVED_PROVIDERS: &[&str] = &["pi", "qwen", "gemini", "cursor"];

/// The one sentence a bot on a removed provider shows in place of its runtime.
pub(crate) const REMOVED_AGENT_REASON: &str = "This agent is no longer supported. Choose Claude, Codex, OpenCode, Antigravity or Grok Build in the bot's settings.";

/// Whether a provider id is one Retinue no longer supports.
pub(crate) fn is_removed(provider: &str) -> bool {
    REMOVED_PROVIDERS.contains(&provider)
}

/// The refusal for a create, a save or a hire that names a removed provider.
pub(crate) fn removed_provider_error() -> DispatchError {
    derr("invalid_argument", REMOVED_AGENT_REASON, StatusCode::BAD_REQUEST)
}

/// The provider a saved runtime row names, including a retired row (the only row
/// a bot on a removed provider still has).
fn saved_provider(db: &Storage, runtime_id: &str) -> Option<String> {
    db.runtimes()
        .ok()?
        .into_iter()
        .find(|runtime| runtime["id"].as_str() == Some(runtime_id))
        .and_then(|runtime| runtime["provider"].as_str().map(str::to_owned))
}

/// Refuses a runtime id whose saved provider was removed. A runtime id nothing
/// knows is left to the caller's own "runtime not found" check.
pub(crate) fn refuse_removed_runtime(st: &AppState, runtime_id: &str) -> Result<(), DispatchError> {
    if saved_provider(&st.db, runtime_id).as_deref().is_some_and(is_removed) {
        return Err(removed_provider_error());
    }
    Ok(())
}

/// Marks every bot whose runtime names a removed provider, so a client can say
/// why it cannot run instead of showing a missing runtime. Bots on a kept
/// provider are left exactly as they were.
pub(crate) fn annotate_agents(db: &Storage, agents: &mut [Value]) {
    let Ok(runtimes) = db.runtimes() else { return };
    for agent in agents.iter_mut() {
        let Some(runtime_id) = agent["runtimeId"].as_str() else { continue };
        let provider = runtimes
            .iter()
            .find(|runtime| runtime["id"].as_str() == Some(runtime_id))
            .and_then(|runtime| runtime["provider"].as_str());
        if let Some(provider) = provider.filter(|provider| is_removed(provider)) {
            if let Some(fields) = agent.as_object_mut() {
                fields.insert("runtimeAvailable".into(), json!(false));
                fields.insert("runtimeReason".into(), json!(REMOVED_AGENT_REASON));
                fields.insert("removedProvider".into(), json!(provider));
            }
        }
    }
}

/// The provider ids `pi.key.set` accepted, and therefore every `Retinue/pi/…`
/// entry Retinue could have written (16 November 2026 to 3 December 2026).
const PI_KEY_PROVIDERS: &[&str] = &[
    "anthropic", "openai", "deepseek", "google", "openrouter", "groq", "cerebras", "xai", "mistral",
    "moonshotai", "moonshotai-cn", "minimax", "minimax-cn", "nvidia", "together", "fireworks",
    "baseten", "huggingface", "kimi-coding", "meta", "ant-ling", "github-copilot",
    "vercel-ai-gateway", "zai", "zai-coding-cn", "opencode", "opencode-go", "qwen-token-plan",
    "qwen-token-plan-cn", "qwen-token-plan-individual", "qwen-token-plan-individual-cn", "xiaomi",
    "xiaomi-token-plan-cn", "xiaomi-token-plan-ams", "xiaomi-token-plan-sgp",
];

/// The one-time marker, a `migration.*` key so a backup never carries it.
pub(crate) const PI_CLEANUP_MARKER: &str = "migration.piKeysRemoved";

/// Deletes Retinue's own `Retinue/pi/<provider>` entries, once. It names each
/// entry it may have written rather than enumerating the store, because the
/// store's listing hides the internal names a slash produces. Only names are
/// handled: no value is read, returned, logged or backed up. Pi's own sign-in
/// file is not touched.
pub(crate) fn cleanup_pi_keys(db: &Storage) -> Result<usize, String> {
    let settings = db.settings().map_err(|_| "the settings could not be read".to_owned())?;
    if settings.get(PI_CLEANUP_MARKER).is_some() {
        return Ok(0);
    }
    let mut removed = 0;
    for provider in PI_KEY_PROVIDERS {
        let name = format!("pi/{provider}");
        match crate::secrets::store::delete(&name) {
            Ok(true) => removed += 1,
            Ok(false) => {}
            // A store that cannot be reached leaves the marker unwritten, so the
            // next start tries again rather than leaving a key behind for good.
            Err(_) => return Err("the secret store could not be reached".to_owned()),
        }
    }
    db.set_setting(PI_CLEANUP_MARKER, &json!(true)).map_err(|_| "the cleanup marker could not be saved".to_owned())?;
    Ok(removed)
}

/// Runs the Pi key cleanup at startup and writes one content-free line: how
/// many of Retinue's own entries were deleted, never which ones or their values.
pub(crate) fn startup(db: &Storage) {
    match cleanup_pi_keys(db) {
        Ok(0) => {}
        Ok(removed) => tracing::info!(keys = removed, "removed the model-provider keys Retinue used to hold for Pi"),
        Err(error) => tracing::warn!(%error, "the retired Pi keys could not be cleaned up; the next start will try again"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removed_providers_are_the_ones_the_owner_named() {
        for provider in ["pi", "qwen", "gemini", "cursor"] {
            assert!(is_removed(provider), "{provider}");
        }
        for provider in retinue_runtime::discovery_ids() {
            assert!(!is_removed(provider), "{provider} is kept");
        }
        assert_eq!(removed_provider_error().1.code, "invalid_argument");
        assert!(removed_provider_error().1.message.contains("Choose Claude, Codex, OpenCode, Antigravity or Grok Build"));
    }

    #[test]
    fn every_key_pi_could_write_is_named_once() {
        let mut sorted = PI_KEY_PROVIDERS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), PI_KEY_PROVIDERS.len(), "no provider is listed twice");
        assert!(PI_KEY_PROVIDERS.contains(&"anthropic") && PI_KEY_PROVIDERS.contains(&"opencode-go"));
        // The stored name has a slash, so `secret.list` never showed it.
        assert!(!crate::secrets::valid_name("pi/anthropic"));
    }
}
