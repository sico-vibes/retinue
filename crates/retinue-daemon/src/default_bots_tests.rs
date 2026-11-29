//! Default bots (28 November 2026). Included into `phase2a_tests`, so it shares
//! that module's fixtures: `state`, `dispatch`, `json!`.

use super::*;
use crate::phase2a_tests::state;

/// Puts one installed coding agent on the roster as a usable runtime, in both the
/// live snapshot and the saved rows (`agent.create` checks the saved row).
async fn online(st: &AppState, rows: Vec<Value>) {
    for runtime in &rows {
        st.db.upsert_runtime(runtime).unwrap();
    }
    *st.runtimes.write().await = rows;
}

fn codex_online() -> Value {
    json!({"id":"rt-codex","provider":"codex","status":"online","executablePath":"unused-test-runtime","launchArgs":[]})
}

#[tokio::test]
async fn one_default_bot_per_coding_agent_and_a_delete_is_final() {
    let (st, _events) = state();
    online(&st, vec![codex_online()]).await;

    let first = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap();
    let made = first["agents"].as_array().unwrap().clone();
    assert_eq!(made.len(), 1, "one bot for Codex");
    let agent = st.db.agent_get(made[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(agent["name"], "Codex", "named after the coding agent");
    assert_eq!(agent["runtimeId"], "rt-codex");
    assert_eq!(agent["defaultFor"], "rt-codex");
    assert_eq!(agent["effectiveApprovalMode"], "ask", "a default bot is an ordinary bot, not Full access");

    // Asking again makes nothing: the marker answers.
    let again = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap();
    assert!(again["agents"].as_array().unwrap().is_empty());
    assert_eq!(st.db.agent_list(false, None).unwrap().len(), 1);

    // Deleting it is final: the tombstone is keyed by the coding agent, so an
    // updated CLI with a new runtime id does not bring it back.
    dispatch(&st, "agent.delete", json!({"agentId": made[0]["id"]})).await.unwrap();
    dispatch(&st, "agent.purge", json!({"agentId": made[0]["id"], "confirm": true})).await.unwrap();
    assert_eq!(st.db.agent_default_tombstones().unwrap(), vec!["codex".to_owned()]);
    let moved = json!({"id":"rt-codex.new","provider":"codex","status":"online"});
    online(&st, vec![moved]).await;
    let after = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap();
    assert!(after["agents"].as_array().unwrap().is_empty(), "a deleted default is never made again");
    assert!(st.db.agent_list(false, None).unwrap().is_empty());
}

#[tokio::test]
async fn an_existing_bot_is_adopted_not_duplicated() {
    let (st, _events) = state();
    online(&st, vec![codex_online()]).await;
    let (existing, _) = st.db.agent_create(&json!({"name":"Reviewer","runtimeId":"rt-codex"})).unwrap();
    assert!(existing["defaultFor"].is_null());

    let result = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap();
    assert_eq!(result["agents"][0]["id"], existing["id"], "the owner's bot is the default");
    assert_eq!(st.db.agent_list(false, None).unwrap().len(), 1, "nothing is created beside it");
    assert_eq!(st.db.agent_default_for("rt-codex").unwrap().unwrap()["id"], existing["id"]);
    // The window is told, so a team already on screen sees the change.
    let events = st.db.replay_events(0, 100).unwrap();
    assert!(events.iter().any(|event| event["type"] == "agent.changed" && event["payload"]["agentId"] == existing["id"]));
}

#[tokio::test]
async fn each_default_wears_a_portrait_no_other_bot_wears() {
    let (st, _events) = state();
    let cursor = json!({"id":"rt-cursor","provider":"cursor","status":"online"});
    online(&st, vec![codex_online(), cursor]).await;
    // Bots on a coding agent that is not on the roster wear the first two
    // portraits, one of them archived: a portrait is never taken from a bot the
    // owner can bring back.
    st.db.upsert_runtime(&json!({"id":"rt-old","provider":"grok","status":"error"})).unwrap();
    for (name, photo, archived) in [("Ada", "photo-01", false), ("Old", "photo-02", true)] {
        let (agent, _) = st.db.agent_create(&json!({"name":name,"runtimeId":"rt-old","look":{"shape":"circle","photo":photo}})).unwrap();
        if archived { st.db.agent_archive(agent["id"].as_str().unwrap()).unwrap(); }
    }

    let made = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap()["agents"].as_array().unwrap().clone();
    assert_eq!(made.len(), 2, "one bot for each coding agent");
    let photos = made.iter().map(|agent| agent["look"]["photo"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(photos, ["photo-03", "photo-04"], "the next free portraits, in order");
    assert_ne!(photos[0], photos[1], "two defaults made together never share one");
    for photo in &photos {
        assert!(!["photo-01", "photo-02"].contains(&photo.as_str()), "a worn portrait is never reused");
        assert!(photo.starts_with("photo-"), "a shipped portrait, not an upload");
    }
    // Every bot in the store now wears a different portrait.
    let all = st.db.agent_list(true, None).unwrap();
    let worn = all.iter().filter_map(|agent| agent["look"]["photo"].as_str()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(worn.len(), all.len(), "no two bots share a portrait");
}

#[tokio::test]
async fn two_copies_of_one_coding_agent_share_one_default_and_an_off_one_is_skipped() {
    let (st, _events) = state();
    let second_copy = json!({"id":"rt-codex-2","provider":"codex","status":"online"});
    let cursor = json!({"id":"rt-cursor","provider":"cursor","status":"online"});
    online(&st, vec![codex_online(), second_copy, cursor]).await;
    st.db.set_setting("runtimes.disabled", &json!(["cursor"])).unwrap();

    let made = dispatch(&st, "agent.ensureDefaults", json!({})).await.unwrap()["agents"].as_array().unwrap().clone();
    assert_eq!(made.len(), 1, "one default per coding agent, not per installed copy");
    assert_eq!(made[0]["runtimeId"], "rt-codex");
    assert!(st.db.agent_default_for("rt-cursor").unwrap().is_none(), "a switched-off coding agent gets none");
}
