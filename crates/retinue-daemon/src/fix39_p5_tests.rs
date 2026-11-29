use super::*;
use super::phase2a_tests::state;

const LOCK_MSG: &str = "This bot is locked. Unlock it to change its settings.";

async fn frozen_bot() -> (AppState, String) {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Frozen","runtimeId":"rt-test","model":"alpha","thinking":"low"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":true})).await.unwrap();
    (st, id)
}

async fn session_for(st: &AppState, agent_id: &str, kind: &str, peer: Option<&str>) -> String {
    let sid = format!("sid-{}", Uuid::new_v4());
    st.db.create_session_for_agent(&sid, "rt-test", "codex", ".", "Chat", Some(agent_id)).unwrap();
    st.db.update_session_state(&sid, "idle").unwrap();
    match kind {
        "side" => { st.db.set_session_link(&sid, &json!({"kind":"side","peerAgentId":peer.unwrap(),"originSessionId":"manager-main"})).unwrap(); }
        "automation" => { st.db.set_session_link(&sid, &json!({"kind":"automation","approvalMode":"auto"})).unwrap(); }
        _ => {}
    }
    sid
}

async fn manager_and_session(st: &AppState) -> (String, String) {
    *st.runtimes.write().await = vec![json!({"id":"rt-test","provider":"codex","status":"online","executablePath":"unused-test-runtime","launchArgs":[]})];
    let manager = dispatch(st, "manager.ensure", json!({"name":"Lead","runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let id = manager["id"].as_str().unwrap().to_owned();
    // Created directly: launching a real provider is not what these tests check.
    let main = format!("manager-main-{}", Uuid::new_v4());
    st.db.create_session_for_agent(&main, "rt-test", "codex", ".", "Manager chat", Some(&id)).unwrap();
    st.db.update_session_state(&main, "idle").unwrap();
    (id, main)
}

#[tokio::test]
async fn row_agent_update_and_agent_delete_refuse_a_locked_bot() {
    let (st, id) = frozen_bot().await;
    let update = dispatch(&st, "agent.update", json!({"agentId":id,"name":"Thawed","model":"beta"})).await.unwrap_err();
    assert_eq!(update.1.code, "conflict");
    assert_eq!(update.1.message, LOCK_MSG);
    assert_eq!(st.db.agent_get(&id).unwrap()["name"], "Frozen");
    assert_eq!(dispatch(&st, "agent.delete", json!({"agentId":id})).await.unwrap_err().1.message, LOCK_MSG);
    assert_eq!(st.db.agent_get(&id).unwrap()["archived"], false);
}

#[tokio::test]
async fn row_agent_restore_refuses_a_locked_bot() {
    let (st, id) = frozen_bot().await;
    // Storage archives without a lock check (the only archive path the UI
    // uses is `agent.delete`, which is refused above).
    st.db.agent_archive(&id).unwrap();
    assert_eq!(dispatch(&st, "agent.restore", json!({"agentId":id})).await.unwrap_err().1.message, LOCK_MSG);
    assert_eq!(st.db.agent_get(&id).unwrap()["archived"], true);
}

#[tokio::test]
async fn row_agent_team_update_keeps_layout_writes_but_refuses_settings() {
    let (st, _) = state();
    let (project, _) = st.db.project_create("Home", None).unwrap();
    let project_id = project["id"].as_str().unwrap().to_owned();
    let (agent, _) = st.db.agent_create(&json!({"name":"Frozen","runtimeId":"rt-test","model":"alpha","thinking":"low"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    st.db.agent_set_team(&id, &json!({"projectId": project_id})).unwrap();
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":true})).await.unwrap();
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"role":"CTO"})).await.unwrap_err().1.message, LOCK_MSG);
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"projectId":"some-project"})).await.unwrap_err().1.message, LOCK_MSG);
    // P5 audit F2: "Unassigned" (a null project) and the leader flag are
    // settings changes too, and drag-and-drop can reach both.
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"projectId":null})).await.unwrap_err().1.message, LOCK_MSG);
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"leader":true})).await.unwrap_err().1.message, LOCK_MSG);
    let unchanged = st.db.agent_get(&id).unwrap();
    assert_eq!(unchanged["projectId"], project_id);
    assert_eq!(unchanged["role"], "");
    assert_eq!(unchanged["leader"], false);
    // Repeating the stored project or role is a layout write, so a drop
    // inside the same project still works.
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"projectId":project_id})).await.unwrap()["agent"]["projectId"], project_id);
    assert_eq!(dispatch(&st, "agent.team.update", json!({"agentId":id,"role":""})).await.unwrap()["agent"]["role"], "");
    // Layout the owner expects to keep working: visibility and sort order.
    let hidden = dispatch(&st, "agent.team.update", json!({"agentId":id,"hidden":true})).await.unwrap();
    assert_eq!(hidden["agent"]["hidden"], true);
    dispatch(&st, "agent.team.update", json!({"agentId":id,"sortOrder":7})).await.unwrap();
    assert_eq!(st.db.agent_get(&id).unwrap()["locked"], true);
}

#[tokio::test]
async fn row_project_delete_refuses_a_project_with_a_locked_bot() {
    let (st, _) = state();
    let (project, _) = st.db.project_create("Locked home", None).unwrap();
    let project_id = project["id"].as_str().unwrap().to_owned();
    let (agent, _) = st.db.agent_create(&json!({"name":"Homed","runtimeId":"rt-test"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    st.db.agent_set_team(&id, &json!({"projectId": project_id})).unwrap();
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":true})).await.unwrap();
    // P5 audit F2: deleting the project would move a locked bot to Unassigned.
    let refused = dispatch(&st, "project.delete", json!({"projectId":project_id})).await.unwrap_err();
    assert_eq!(refused.1.message, LOCK_MSG);
    assert_eq!(st.db.agent_get(&id).unwrap()["projectId"], project_id);
    assert_eq!(st.db.project_list().unwrap().len(), 1);
    // Unlock: the project deletes and the bot is unassigned again.
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":false})).await.unwrap();
    dispatch(&st, "project.delete", json!({"projectId":project_id})).await.unwrap();
    assert_eq!(st.db.agent_get(&id).unwrap()["projectId"], Value::Null);
}

#[tokio::test]
async fn row_session_model_update_refuses_a_locked_bot() {
    let (st, id) = frozen_bot().await;
    let sid = session_for(&st, &id, "main", None).await;
    let refused = dispatch(&st, "session.model.update", json!({"sessionId":sid,"model":"beta","confirmModelChange":true})).await.unwrap_err();
    assert_eq!(refused.1.message, LOCK_MSG);
}

#[tokio::test]
async fn row_locked_bot_keeps_plan_mode_but_refuses_a_settings_write() {
    let (st, id) = frozen_bot().await;
    // The execution check the runtime's own gates hold open in production.
    for setting in ["model", "thinking"] { let _ = st.db.set_setting(&format!("exec_gate.codex.{setting}"), &json!(true)).unwrap(); }
    // The Plan pill and "Approve plan" only send `planMode`. P5 audit F1:
    // that must pass on a locked bot, or the conversation can never leave
    // plan mode.
    let sid = session_for(&st, &id, "main", None).await;
    let planned = dispatch(&st, "session.model.update", json!({"sessionId":sid,"planMode":true})).await.unwrap();
    assert_eq!(planned["session"]["modelLock"]["planMode"], true);
    assert_eq!(planned["modelChanged"], false);
    dispatch(&st, "session.model.update", json!({"sessionId":sid,"planMode":false})).await.unwrap();
    assert!(st.db.session_detail(&sid).unwrap()["modelLock"].get("planMode").is_none());
    // A settings write is still refused on the same locked bot.
    let refused = dispatch(&st, "session.model.update", json!({"sessionId":sid,"serviceTier":"fast"})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert_eq!(refused.1.message, LOCK_MSG);
    assert!(st.db.session_detail(&sid).unwrap()["modelLock"].get("serviceTier").is_none());
}

#[tokio::test]
async fn row_session_permissions_set_refuses_a_locked_bot_but_works_mid_turn() {
    let (st, id) = frozen_bot().await;
    let sid = session_for(&st, &id, "side", Some("someone")).await;
    assert_eq!(dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":"auto"})).await.unwrap_err().1.message, LOCK_MSG);
    // Unlock: the owner's own unlock path always works, and a mid-turn change
    // is stored for the next turn.
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":false})).await.unwrap();
    st.active_turns.lock().await.insert(sid.clone(), "turn-1".into());
    let updated = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":"auto"})).await.unwrap();
    assert_eq!(updated["session"]["modelLock"]["approvalMode"], "auto");
    assert_eq!(st.db.session_detail(&sid).unwrap()["modelLock"]["approvalMode"], "auto");
    // Clearing it returns the conversation to the bot's mode.
    dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":null})).await.unwrap();
    assert!(st.db.session_detail(&sid).unwrap()["modelLock"].get("approvalMode").is_none());
}

#[tokio::test]
async fn row_session_permissions_set_refuses_an_automation_session() {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Scheduler","runtimeId":"rt-test"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    let sid = session_for(&st, &id, "automation", None).await;
    let refused = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":"ask"})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert_eq!(refused.1.message, "A scheduled run's permission mode is fixed by the schedule.");
}

#[tokio::test]
async fn row_agent_lock_set_unlocks_and_refuses_the_manager() {
    let (st, id) = frozen_bot().await;
    let unlocked = dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":false})).await.unwrap();
    assert_eq!(unlocked["agent"]["locked"], false);
    // With the lock cleared, ordinary settings writes work again.
    dispatch(&st, "agent.update", json!({"agentId":id,"name":"Thawed"})).await.unwrap();
    // The Manager is never lockable.
    let (_, main) = manager_and_session(&st).await;
    let manager_id = st.db.session_detail(&main).unwrap()["agentId"].as_str().unwrap().to_owned();
    let refused = dispatch(&st, "agent.lock.set", json!({"agentId":manager_id,"locked":true})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert_eq!(st.db.agent_get(&manager_id).unwrap()["locked"], false);
}

#[tokio::test]
async fn row_manager_update_blob_refuses_a_locked_bot() {
    let (st, id) = frozen_bot().await;
    let (_, main) = manager_and_session(&st).await;
    let result = team::mcp_rpc(&st, &main, "mcp.tools.call", &json!({"name":"update_blob","arguments":{"blob":"Frozen","role":"CTO"}})).await.unwrap();
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"].as_str().unwrap_or("").contains("locked"), "{result}");
    assert_eq!(st.db.agent_get(&id).unwrap()["role"], "", "the role is unchanged");
    // The Manager cannot lock or unlock either.
    assert!(team::mcp_rpc(&st, &main, "mcp.tools.call", &json!({"name":"agent.lock.set","arguments":{}})).await.unwrap()["isError"].as_bool().unwrap_or(false));
}

#[tokio::test]
async fn row_clearing_a_pin_on_an_unpinned_conversation_writes_nothing() {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Unpinned","runtimeId":"rt-test","model":"alpha","thinking":"low"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    let sid = session_for(&st, &id, "side", Some("someone")).await;
    assert!(st.db.session_detail(&sid).unwrap()["modelLock"].is_null(), "a fresh conversation has no lock");
    // P5 audit F3: the composer's "clear the pin" call must not create a
    // lock, which would freeze today's model and effort and drop Claude's
    // dynamic-workflow record.
    let cleared = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":null})).await.unwrap();
    assert!(cleared["session"]["modelLock"].is_null(), "no lock was created");
    assert!(st.db.session_detail(&sid).unwrap()["modelLock"].is_null(), "nothing was written");
}

#[tokio::test]
async fn row_first_pin_on_a_claude_conversation_keeps_workflows() {
    let (st, _) = state();
    let runtime = json!({"id":"rt-claude","provider":"claude","status":"online","executablePath":"unused-test-runtime","launchArgs":[]});
    st.db.upsert_runtime(&runtime).unwrap();
    *st.runtimes.write().await = vec![runtime];
    let (agent, _) = st.db.agent_create(&json!({"name":"Ultra","runtimeId":"rt-claude","model":"alpha","thinking":"low"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    let sid = format!("sid-{}", Uuid::new_v4());
    st.db.create_session_for_agent(&sid, "rt-claude", "claude", ".", "Chat", Some(&id)).unwrap();
    st.db.update_session_state(&sid, "idle").unwrap();
    let updated = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":"auto"})).await.unwrap();
    let lock = updated["session"]["modelLock"].clone();
    assert_eq!(lock["approvalMode"], json!("auto"));
    assert_eq!(lock["model"], json!("alpha"));
    assert_eq!(lock["thinking"], json!("low"));
    // Dynamic workflows default on for a new Claude conversation; the pin
    // must capture that, not drop it (which would turn Ultracode off).
    assert_eq!(lock["enableWorkflows"], json!(true), "Claude workflows survive the pin");
    // Clearing the mode keeps the model and effort the daemon requires and
    // removes the Manager mark.
    let cleared = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":null})).await.unwrap();
    assert_eq!(cleared["session"]["modelLock"]["model"], json!("alpha"));
    assert!(cleared["session"]["modelLock"].get("approvalMode").is_none());
    assert!(cleared["session"]["modelLock"].get("approvalModeSource").is_none());
}

#[tokio::test]
async fn row_setting_a_pin_keeps_the_rest_of_an_existing_lock() {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Planner","runtimeId":"rt-test","model":"alpha","thinking":"low"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    let sid = session_for(&st, &id, "main", None).await;
    st.db.set_session_model_lock(&sid, &json!({"model":"alpha","thinking":"low","planMode":true,"enableWorkflows":true,"serviceTier":"priority"})).unwrap();
    let updated = dispatch(&st, "session.permissions.set", json!({"sessionId":sid,"approvalMode":"auto"})).await.unwrap();
    let lock = updated["session"]["modelLock"].clone();
    assert_eq!(lock["planMode"], json!(true), "plan mode is not dropped by a permission change");
    assert_eq!(lock["enableWorkflows"], json!(true));
    assert_eq!(lock["serviceTier"], json!("priority"));
    assert_eq!(lock["approvalMode"], json!("auto"));
    assert!(lock.get("approvalModeSource").is_none(), "the owner's own choice is not marked as the Manager's");
}

#[tokio::test]
async fn row_manager_permission_proposal_needs_approval_and_rejects_full_access() {
    let (st, target_id) = frozen_bot().await;
    dispatch(&st, "agent.lock.set", json!({"agentId":target_id,"locked":false})).await.unwrap();
    let (manager_id, main) = manager_and_session(&st).await;
    let side = session_for(&st, &target_id, "side", Some(&manager_id)).await;
    let call = |args: Value| { let st = st.clone(); let main = main.clone(); async move { team::mcp_rpc(&st, &main, "mcp.tools.call", &json!({"name":"set_conversation_permission","arguments":args})).await.unwrap() } };
    // A side conversation the Manager did not start is refused.
    let other = session_for(&st, &target_id, "side", Some("someone-else")).await;
    let refused = call(json!({"conversation":other,"mode":"auto"})).await;
    assert_eq!(refused["isError"], true);
    // Full access is never offered.
    let full = call(json!({"conversation":side,"mode":"bypass"})).await;
    assert_eq!(full["isError"], true);
    assert!(full["content"][0]["text"].as_str().unwrap_or("").contains("ask"), "{full}");
    // A valid proposal waits for approval and changes nothing yet.
    let pending = call(json!({"conversation":side,"mode":"auto"})).await;
    let text = pending["content"][0]["text"].as_str().unwrap_or("");
    assert!(text.contains("Waiting for the user's approval"), "{pending}");
    assert!(st.db.session_detail(&side).unwrap()["modelLock"].get("approvalMode").is_none());
    let proposal = st.db.proposals_pending().unwrap().into_iter().find(|p| p["kind"] == "permission").expect("a pending proposal");
    let pid = proposal["id"].as_str().unwrap().to_owned();
    dispatch(&st, "proposal.decide", json!({"id":pid,"decision":"approve"})).await.unwrap();
    // FIX39 item 16 / P7 audit B1: the approved change is the bot's, not a
    // pin on this conversation, so the conversation keeps following the bot.
    assert_eq!(st.db.agent_get(&target_id).unwrap()["approvalMode"], "auto");
    assert!(st.db.session_detail(&side).unwrap()["modelLock"].is_null(), "no conversation pin is created");
    assert_eq!(crate::exec_options_for_session(&st, &st.db.session_detail(&side).unwrap()).unwrap().approval_mode.as_str(), "auto");
}

#[tokio::test]
async fn row_permission_proposal_edits_cannot_retarget_the_card() {
    let (st, target_id) = frozen_bot().await;
    dispatch(&st, "agent.lock.set", json!({"agentId":target_id,"locked":false})).await.unwrap();
    let (manager_id, main) = manager_and_session(&st).await;
    let side = session_for(&st, &target_id, "side", Some(&manager_id)).await;
    let pending = team::mcp_rpc(&st, &main, "mcp.tools.call", &json!({"name":"set_conversation_permission","arguments":{"conversation":side,"mode":"auto"}})).await.unwrap();
    assert!(pending["content"][0]["text"].as_str().unwrap_or("").contains("Waiting"));
    let pid = st.db.proposals_pending().unwrap().into_iter().find(|p| p["kind"] == "permission").unwrap()["id"].as_str().unwrap().to_owned();
    // P5 audit S5: `proposal.decide` accepts edits, so an edited
    // `conversation` must still be one this Manager started.
    let foreign = session_for(&st, &target_id, "side", Some("someone-else")).await;
    let refused = dispatch(&st, "proposal.decide", json!({"id":pid,"decision":"approve","edits":{"conversation":foreign}})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");
    assert!(st.db.session_detail(&foreign).unwrap()["modelLock"].get("approvalMode").is_none());
    assert!(st.db.session_detail(&side).unwrap()["modelLock"].get("approvalMode").is_none(), "the edited card changed nothing");
    // The untouched card still applies — to the bot, not as a conversation pin.
    dispatch(&st, "proposal.decide", json!({"id":pid,"decision":"approve"})).await.unwrap();
    assert_eq!(st.db.agent_get(&target_id).unwrap()["approvalMode"], "auto");
    assert!(st.db.session_detail(&side).unwrap()["modelLock"].is_null());
}

#[tokio::test]
async fn row_proposal_apply_permission_refuses_a_bot_locked_after_the_card() {
    let (st, target_id) = frozen_bot().await;
    dispatch(&st, "agent.lock.set", json!({"agentId":target_id,"locked":false})).await.unwrap();
    let (manager_id, main) = manager_and_session(&st).await;
    let side = session_for(&st, &target_id, "side", Some(&manager_id)).await;
    let pending = team::mcp_rpc(&st, &main, "mcp.tools.call", &json!({"name":"set_conversation_permission","arguments":{"conversation":side,"mode":"auto"}})).await.unwrap();
    assert!(pending["content"][0]["text"].as_str().unwrap_or("").contains("Waiting"));
    let pid = st.db.proposals_pending().unwrap().into_iter().find(|p| p["kind"] == "permission").unwrap()["id"].as_str().unwrap().to_owned();
    // The owner locks the bot before approving the card.
    dispatch(&st, "agent.lock.set", json!({"agentId":target_id,"locked":true})).await.unwrap();
    let refused = dispatch(&st, "proposal.decide", json!({"id":pid,"decision":"approve"})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert!(st.db.session_detail(&side).unwrap()["modelLock"].get("approvalMode").is_none());
}

#[tokio::test]
async fn row_composer_writes_the_bot_so_a_new_conversation_inherits_it() {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Inheritor","runtimeId":"rt-test","approvalMode":"ask"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    // The composer's bot write (item 16): the daemon accepts it.
    dispatch(&st, "agent.update", json!({"agentId":id,"approvalMode":"auto"})).await.unwrap();
    let sid = session_for(&st, &id, "main", None).await;
    let row = st.db.session_detail(&sid).unwrap();
    assert_eq!(exec_options_for_session(&st, &row).unwrap().approval_mode, ApprovalMode::Auto, "a new conversation follows the bot");
    // A draft id is still not a session the daemon knows.
    assert_eq!(dispatch(&st, "session.model.update", json!({"sessionId":format!("draft:{id}"),"approvalMode":"auto"})).await.unwrap_err().1.code, "not_found");
}

#[tokio::test]
async fn row_legacy_model_migration_skips_a_locked_bot() {
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Legacy","runtimeId":"rt-test"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":true})).await.unwrap();
    let catalog = json!({"validated":true,"fallback":false,"provider":"codex","models":[{"id":"gpt-6-luna","displayName":"Luna 6","supportedThinking":["low"],"defaultThinking":"low","serviceTiers":[],"defaultServiceTier":null,"hostDependent":false,"isDefault":true}]});
    migrate_legacy_agent_models(&st, "rt-test", &catalog).await.unwrap();
    assert_eq!(st.db.agent_get(&id).unwrap()["model"], Value::Null, "a locked bot keeps its own setting");
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":false})).await.unwrap();
    migrate_legacy_agent_models(&st, "rt-test", &catalog).await.unwrap();
    assert_eq!(st.db.agent_get(&id).unwrap()["model"], "gpt-6-luna", "an unlocked bot is migrated");
}

#[tokio::test]
async fn exempt_writes_do_not_consult_the_lock() {
    // Reads and creation are deliberately exempt; this test pins that so the
    // report's table has a row for them.
    let (st, _) = state();
    let (agent, _) = st.db.agent_create(&json!({"name":"Fresh","runtimeId":"rt-test"})).unwrap();
    let id = agent["id"].as_str().unwrap().to_owned();
    dispatch(&st, "agent.lock.set", json!({"agentId":id,"locked":true})).await.unwrap();
    assert_eq!(dispatch(&st, "agent.get", json!({"agentId":id})).await.unwrap()["agent"]["locked"], true);
    let created = dispatch(&st, "agent.create", json!({"name":"Another","runtimeId":"rt-test"})).await.unwrap();
    assert_eq!(created["agent"]["locked"], false, "creation is exempt and starts unlocked");
    // Reordering (layout) still works on a locked bot when every runtime id
    // is sent, as the sidebar does.
    let listed = st.db.agent_list(false, None).unwrap();
    let mut ids: Vec<String> = listed.iter().filter(|agent| agent["runtimeId"] == "rt-test" && agent["archived"] != true).map(|agent| agent["id"].as_str().unwrap().to_owned()).collect();
    ids.retain(|other| other != &id);
    ids.insert(0, id.clone());
    let reorder = dispatch(&st, "agent.reorder", json!({"runtimeId":"rt-test","agentIds":ids})).await.unwrap();
    assert_eq!(reorder["agents"][0]["id"], id, "a locked bot can still be reordered");
}
