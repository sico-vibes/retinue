// Retired providers (owner brief, 3 December 2026). Included into
// `phase2a_tests`, so it shares that module's fixtures: `state`, `dispatch`,
// `json!`.

use crate::retired::{annotate_agents, cleanup_pi_keys, REMOVED_AGENT_REASON, PI_CLEANUP_MARKER};

#[tokio::test]
async fn the_cleanup_deletes_its_own_entries_once_and_never_a_kept_one() {
    let (st, _events) = state();
    crate::secrets::store::write("pi/anthropic", "sk-fixture-retired").unwrap();
    crate::secrets::store::write("pi/opencode-go", "sk-fixture-retired-go").unwrap();
    crate::secrets::store::write("KEPT", "sk-fixture-kept").unwrap();
    assert_eq!(cleanup_pi_keys(&st.db).unwrap(), 2);
    assert!(crate::secrets::store::read("pi/anthropic").unwrap().is_none());
    assert!(crate::secrets::store::read("pi/opencode-go").unwrap().is_none());
    assert!(crate::secrets::store::read("KEPT").unwrap().is_some(), "a bot secret is not touched");
    assert!(st.db.settings().unwrap().get(PI_CLEANUP_MARKER).is_some());
    // The marker makes it a one-time step.
    crate::secrets::store::write("pi/anthropic", "sk-fixture-again").unwrap();
    assert_eq!(cleanup_pi_keys(&st.db).unwrap(), 0);
    assert!(crate::secrets::store::read("pi/anthropic").unwrap().is_some(), "a key written after the cleanup is left alone");
    crate::secrets::store::delete("pi/anthropic").unwrap();
    crate::secrets::store::delete("KEPT").unwrap();
}

#[tokio::test]
async fn a_stored_bot_on_a_removed_provider_is_marked_not_deleted() {
    let (st, _events) = state();
    st.db.upsert_runtime(&json!({"id":"rt_gemini_old","provider":"gemini","status":"online","executablePath":"x","launchArgs":[]})).unwrap();
    let (bot, _) = st.db.agent_create(&json!({"name":"Legacy","runtimeId":"rt_gemini_old"})).unwrap();
    let id = bot["id"].as_str().unwrap();
    let mut agents = vec![st.db.agent_get(id).unwrap()];
    annotate_agents(&st.db, &mut agents);
    assert_eq!(agents[0]["runtimeAvailable"], false);
    assert_eq!(agents[0]["runtimeReason"], REMOVED_AGENT_REASON);
    assert_eq!(agents[0]["removedProvider"], "gemini");
    assert_eq!(st.db.agent_get(id).unwrap()["name"], "Legacy", "the bot is kept");
    // A kept provider's bot is left untouched.
    st.db.upsert_runtime(&json!({"id":"rt_codex_kept","provider":"codex","status":"online","executablePath":"x","launchArgs":[]})).unwrap();
    let (kept, _) = st.db.agent_create(&json!({"name":"Kept","runtimeId":"rt_codex_kept"})).unwrap();
    let mut agents = vec![st.db.agent_get(kept["id"].as_str().unwrap()).unwrap()];
    annotate_agents(&st.db, &mut agents);
    assert_eq!(agents[0].get("runtimeAvailable"), None);
}

#[tokio::test]
async fn the_daemon_lists_a_removed_providers_bot_as_unavailable_and_refuses_a_new_one() {
    let (st, _events) = state();
    st.db.upsert_runtime(&json!({"id":"rt_pi_old","provider":"pi","status":"online","executablePath":"x","launchArgs":[]})).unwrap();
    st.db.upsert_runtime(&json!({"id":"rt_codex_live","provider":"codex","status":"online","executablePath":"x","launchArgs":[]})).unwrap();
    let (legacy, _) = st.db.agent_create(&json!({"name":"Pi bot","runtimeId":"rt_pi_old"})).unwrap();
    let legacy_id = legacy["id"].as_str().unwrap().to_owned();

    // `agent.list` and `app.snapshot` both carry the plain reason.
    let listed = dispatch(&st, "agent.list", json!({"includeArchived": true})).await.unwrap();
    let row = listed["agents"].as_array().unwrap().iter().find(|agent| agent["id"] == json!(legacy_id)).unwrap();
    assert_eq!(row["runtimeAvailable"], false);
    assert_eq!(row["runtimeReason"], REMOVED_AGENT_REASON);
    let snapshot = dispatch(&st, "app.snapshot", json!({})).await.unwrap();
    let row = snapshot["agents"].as_array().unwrap().iter().find(|agent| agent["id"] == json!(legacy_id)).unwrap();
    assert_eq!(row["removedProvider"], "pi");

    // Creating a bot on one, or switching an existing bot to one, is invalid_argument.
    let created = dispatch(&st, "agent.create", json!({"name": "New Pi", "runtimeId": "rt_pi_old"})).await.unwrap_err();
    assert_eq!(created.1.code, "invalid_argument");
    assert_eq!(created.1.message, REMOVED_AGENT_REASON);
    let (kept, _) = st.db.agent_create(&json!({"name":"Codex bot","runtimeId":"rt_codex_live"})).unwrap();
    let switched = dispatch(&st, "agent.update", json!({"agentId": kept["id"], "runtimeId": "rt_pi_old"})).await.unwrap_err();
    assert_eq!(switched.1.code, "invalid_argument");
    assert_eq!(switched.1.message, REMOVED_AGENT_REASON);
    // Renaming the legacy bot on its own runtime is still allowed: it already has it.
    let renamed = dispatch(&st, "agent.update", json!({"agentId": legacy_id, "description": "Still here"})).await.unwrap();
    assert_eq!(renamed["agent"]["description"], "Still here");
}
