//! Default bots (28 November 2026): one bot per coding agent, so Professional
//! mode has something to open a chat with.
//!
//! The window asks for them with `agent.ensureDefaults`. The daemon never learns
//! which mode the window is in, so the call is harmless in Employees mode: it
//! creates nothing when every coding agent already has a bot.
//!
//! The rules, in this order, for each installed coding agent that can run work:
//!
//! 1. **The owner deleted its default.** A tombstone in `agent_default_tombstones`
//!    (keyed by provider, so an updated CLI stays deleted) means no default is
//!    ever made again for that coding agent.
//! 2. **It already has a default.** The marker `agents.default_for` says so, and
//!    nothing is made or adopted.
//! 3. **The owner already has a bot on it.** That bot becomes the default
//!    (`agent_claim_default`), so a team made before Professional mode is adopted
//!    rather than duplicated.
//! 4. **Otherwise a bot is made**, named after the coding agent, with no model
//!    and no approval mode of its own: it starts as an ordinary bot (Ask), not
//!    with the Full access a bot the owner creates gets. It wears one of the
//!    shipped AI-made portraits (`photo-NN`, the 80 files in
//!    `apps/desktop/src/blob/photos/`) that no other bot wears, picked in order
//!    and tracked within the call, so two defaults made together never share
//!    one. A bot that was adopted keeps its own look; if every portrait is
//!    already worn, the new bot goes without one (the blank silhouette).
//!
//! One default per coding agent, not per installed copy: two copies of the same
//! CLI answer as one. A switched-off provider or runtime is skipped and gets its
//! default when the owner turns it on. A name already taken by a bot on another
//! runtime skips that coding agent rather than inventing "Claude Code 2".

use crate::{agent_error, catalog, provider_gate, secrets, AppState, DispatchError};
use retinue_storage::StorageError;
use serde_json::{json, Value};

/// The shipped portraits: `photo-01` to `photo-80`. Keep this beside the files
/// in `apps/desktop/src/blob/photos/`; a portrait the window cannot resolve
/// shows the blank silhouette, so the count must not run past them.
const PORTRAITS: u8 = 80;

/// Every portrait a bot already wears, archived bots included, so a portrait is
/// never taken from a bot the owner can bring back.
fn worn_portraits(agents: &[Value]) -> Vec<String> {
    agents
        .iter()
        .filter_map(|agent| agent["look"]["photo"].as_str())
        .filter(|photo| photo.starts_with("photo-"))
        .map(str::to_owned)
        .collect()
}

/// The first portrait nobody wears, or `None` when all of them are taken.
fn free_portrait(worn: &[String]) -> Option<String> {
    (1..=PORTRAITS)
        .map(|number| format!("photo-{number:02}"))
        .find(|photo| !worn.iter().any(|taken| taken == photo))
}

pub(crate) async fn ensure(st: &AppState) -> Result<Value, DispatchError> {
    let tombstones = st.db.agent_default_tombstones().map_err(agent_error)?;
    let agents = st.db.agent_list(true, None).map_err(agent_error)?;
    // Saved rows too: a default's runtime may have been retired, and the bot is
    // still that coding agent's default until it is deleted.
    let saved = st.db.runtimes().unwrap_or_default();
    let runtimes = st.runtimes.read().await.clone();
    let disabled = provider_gate::disabled_ids(&st.db);
    let provider_of = |runtime_id: &str| {
        runtimes
            .iter()
            .chain(saved.iter())
            .find(|runtime| runtime["id"].as_str() == Some(runtime_id))
            .and_then(|runtime| runtime["provider"].as_str())
            .map(str::to_owned)
    };
    let mut claimed = agents
        .iter()
        .filter_map(|agent| agent["defaultFor"].as_str())
        .filter_map(&provider_of)
        .collect::<Vec<_>>();
    let mut worn = worn_portraits(&agents);
    let mut made = Vec::new();
    for runtime in &runtimes {
        if !catalog::runtime_usable(runtime) || crate::runtime_is_disabled(runtime, &disabled) {
            continue;
        }
        let (Some(runtime_id), Some(provider)) = (runtime["id"].as_str(), runtime["provider"].as_str()) else { continue };
        if tombstones.iter().any(|gone| gone == provider) || claimed.iter().any(|taken| taken == provider) {
            continue;
        }
        let existing = agents.iter().find(|agent| {
            agent["runtimeId"].as_str() == Some(runtime_id)
                && agent["archived"] != true
                && agent["parentAgentId"].is_null()
                && agent["systemRole"].as_str() != Some("manager")
        });
        let result = match existing.and_then(|agent| agent["id"].as_str()) {
            Some(agent_id) => st.db.agent_claim_default(agent_id, runtime_id),
            None => {
                // A portrait no bot wears, tracked as we go so two defaults made in
                // one call never share one. The look needs a shape (`valid_look`);
                // the blob falls back to the bot's id for its seed.
                let mut fields = json!({
                    "name": retinue_runtime::provider_display_name(provider),
                    "runtimeId": runtime_id,
                    "defaultFor": runtime_id,
                });
                if let Some(photo) = free_portrait(&worn) {
                    fields["look"] = json!({"shape": "circle", "photo": photo});
                }
                st.db
                    .agent_create(&fields)
                    // The name is held by a bot on another runtime: leave this coding
                    // agent without a default rather than renaming someone's bot.
                    .or_else(|error| match error { StorageError::AgentConflict => Ok((Value::Null, Vec::new())), other => Err(other) })
            }
        };
        let (agent, events) = result.map_err(agent_error)?;
        if agent.is_null() {
            claimed.push(provider.to_owned());
            continue;
        }
        if let Some(photo) = agent["look"]["photo"].as_str() {
            worn.push(photo.to_owned());
        }
        st.broadcast_persisted(events);
        claimed.push(provider.to_owned());
        made.push(secrets::with_refs(st, agent));
    }
    Ok(json!({ "agents": made }))
}
