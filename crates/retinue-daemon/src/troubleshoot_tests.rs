// OpenUI guide tool, `manager.troubleshoot` and the CEO's `open_issue` card.
// Included into `phase2a_tests` so it shares that module's fixtures.

async fn ceo_session(st: &AppState) -> String {
    let boss = dispatch(st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-ts", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    st.db.update_session_state("ceo-ts", "idle").unwrap();
    "ceo-ts".into()
}

#[tokio::test]
async fn ui_guide_is_offered_to_every_bot_and_returns_the_guide() {
    let (st, _events) = state();
    let ceo = ceo_session(&st).await;
    let bot = st.db.agent_create(&json!({"name":"Plain","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("plain-ts", "rt-test", "codex", ".", "Chat", Some(&bot)).unwrap();
    st.db.update_session_state("plain-ts", "idle").unwrap();
    for session in [ceo.as_str(), "plain-ts"] {
        let tools = tool_names(&team::mcp_rpc(&st, session, "mcp.tools.list", &json!({})).await.unwrap());
        assert!(tools.contains(&"ui_guide".to_owned()), "{session} is offered ui_guide");
        let result = call_tool(&st, session, "ui_guide", json!({})).await;
        assert_ne!(result["isError"], true, "{result}");
        assert_eq!(result["content"][0]["text"], team::OPENUI_GUIDE);
    }
    let plain = tool_names(&team::mcp_rpc(&st, "plain-ts", "mcp.tools.list", &json!({})).await.unwrap());
    assert!(!plain.contains(&"open_issue".to_owned()), "open_issue is the CEO's only");
    assert_eq!(call_tool(&st, "plain-ts", "open_issue", json!({"title":"t","body":"b"})).await["isError"], true);
}

#[tokio::test]
async fn the_ceo_issue_card_posts_nothing_until_approved_and_decline_posts_nothing() {
    let (st, _events) = state();
    let ceo = ceo_session(&st).await;
    let tools = tool_names(&team::mcp_rpc(&st, &ceo, "mcp.tools.list", &json!({})).await.unwrap());
    assert!(tools.contains(&"open_issue".to_owned()));
    let made = call_tool(&st, &ceo, "open_issue", json!({"title":"Crash on start","body":"Steps:\nopen C:\\Users\\Someone\\x\npassword: hunter2"})).await;
    assert_ne!(made["isError"], true, "{made}");
    let pending = st.db.proposals_pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["kind"], "task");
    assert_eq!(pending[0]["payload"]["action"], "issue");
    let body = pending[0]["payload"]["body"].as_str().unwrap();
    assert!(!body.contains("hunter2"), "secrets are cleaned before the card shows them");
    let card = st.db.permission_get(pending[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(card["title"], "Open a GitHub issue: Crash on start");
    assert_eq!(card["detail"], body);
    // Empty, too long and unknown fields are refused before any card exists.
    assert_eq!(call_tool(&st, &ceo, "open_issue", json!({"title":"","body":"b"})).await["isError"], true);
    assert_eq!(call_tool(&st, &ceo, "open_issue", json!({"title":"t","body":"x".repeat(8001)})).await["isError"], true);
    assert_eq!(call_tool(&st, &ceo, "open_issue", json!({"title":"t","body":"b","repo":"other/repo"})).await["isError"], true);
    assert_eq!(st.db.proposals_pending().unwrap().len(), 1);
    // Declining leaves nothing posted and the proposal rejected.
    let id = pending[0]["id"].as_str().unwrap().to_owned();
    let rejected = dispatch(&st, "proposal.decide", json!({"id":id,"decision":"reject"})).await.unwrap();
    assert_eq!(rejected["decision"], "rejected");
    assert!(st.db.proposals_pending().unwrap().is_empty());
}

#[tokio::test]
async fn troubleshoot_refuses_without_a_ceo_or_a_failed_turn_and_reports_facts_only() {
    let (st, _events) = state();
    let bot = st.db.agent_create(&json!({"name":"Ada","role":"Backend engineer","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("failed-ts", "rt-test", "codex", ".", "Fix it", Some(&bot)).unwrap();
    st.db.create_turn("turn-ok", "failed-ts").unwrap();
    st.db.update_turn_outcome("turn-ok", "completed", None).unwrap();
    st.db.create_turn("turn-bad", "failed-ts").unwrap();
    st.db.update_turn_outcome("turn-bad", "error", Some("provider_error")).unwrap();
    st.db.merge_turn_data("turn-bad", &json!({"hint":{"kind":"overloaded","retryAfterSecs":30}})).unwrap();
    for (id, title, tool_state) in [("t1", "read_file", "completed"), ("t2", "run_tests", "failed"), ("t3", "edit_file", "completed"), ("t4", "grep", "failed")] {
        st.db.upsert_tool_in_turn("failed-ts", Some("turn-bad"), id, "execute", title, tool_state, &json!({"output":"SECRET OUTPUT"}), None).unwrap();
    }
    let no_ceo = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"failed-ts"})).await.unwrap_err();
    assert_eq!(no_ceo.1.code, "conflict");
    assert!(no_ceo.1.message.contains("no CEO"));
    dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap();
    assert_eq!(dispatch(&st, "manager.troubleshoot", json!({})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(&st, "manager.troubleshoot", json!({"sessionId":"missing"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "manager.troubleshoot", json!({"sessionId":"failed-ts","turnId":"nope"})).await.unwrap_err().1.code, "not_found");
    let session = st.db.session_detail("failed-ts").unwrap();
    let turn = troubleshoot::pick_turn(&session, None).unwrap();
    assert_eq!(turn["id"], "turn-bad", "the latest failed turn is the default");
    // The nine sections carry real readings, not empty headings.
    st.db.model_health_record("codex", "gpt-6-luna", Some("The provider reported a turn error."), Some("2099-01-01T00:00:00Z")).unwrap();
    crate::diagnostics::record_failure("troubleshoot_test", "provider_error");
    let text = troubleshoot::report(&st, &session, &turn).await;
    for needle in ["Employee: Ada (Backend engineer)", "Coding agent: codex", "Conversation id: failed-ts", "Turn id: turn-bad", "Failure class: provider_error", "Hint: overloaded, retry after 30 s", "Retinue version:"] {
        assert!(text.contains(needle), "{needle} in {text}");
    }
    for heading in ["## What", "## Agent", "## Attempt", "## Provider now", "## Model ledger", "## Recent shape", "## Doctor", "## Settings that matter", "## Diagnostics"] {
        assert!(text.contains(heading), "{heading} in {text}");
    }
    assert!(text.contains("failure in a row"), "the model ledger's own reading: {text}");
    assert!(text.contains("troubleshoot_test · provider_error"), "the failure sink's names only: {text}");
    assert!(text.contains("provider_error ×1"), "the app's recent failure shape: {text}");
    assert!(!text.contains("SECRET OUTPUT") && !text.contains("read_file"), "tool output is never included, only the last three calls: {text}");
    assert!(text.contains("run_tests: failed") && text.contains("grep: failed"));
    assert!(!text.contains("C:\\Users"), "no path reaches the report: {text}");
}

#[tokio::test]
async fn troubleshoot_keeps_the_report_when_send_is_refused_and_reuses_the_conversation() {
    let (st, _events) = state();
    ceo_session(&st).await;
    // 14 December 2026: the CEO must be a healthy troubleshooter, or the new
    // health check refuses before any conversation exists.
    *st.runtimes.write().await = vec![json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.1.0"})];
    let folder = std::env::current_dir().unwrap();
    let (project, _) = st.db.project_create("Troubleshoot fixture", Some(&folder.to_string_lossy())).unwrap();
    // 15 December 2026: a conversation on the CEO's own provider with no model
    // named is now `same_provider` (its model is the provider's default), so this
    // test's source conversation sits on another provider to keep the CEO healthy
    // and exercise the capacity refusal it is about.
    st.db.create_session_for_agent("source-failed", "rt-test", "claude", &folder.to_string_lossy(), "Source", None).unwrap();
    st.db.merge_session_data("source-failed", &json!({"projectId": project["id"]})).unwrap();
    st.db.create_turn("source-turn", "source-failed").unwrap();
    st.db.update_turn_outcome("source-turn", "error", Some("provider_error")).unwrap();
    for n in 0..global_concurrency_limit(&st) {
        st.active_turns.lock().await.insert(format!("busy-{n}"), format!("busy-turn-{n}"));
    }
    let params = json!({"sessionId":"source-failed"});
    let failed = dispatch(&st, "manager.troubleshoot", params.clone()).await.unwrap_err();
    assert!(failed.1.message.starts_with("The CEO couldn’t start:"));
    let found = dispatch(&st, "manager.troubleshoot", params).await.unwrap();
    let id = found["sessionId"].as_str().unwrap();
    let saved = st.db.session_detail(id).unwrap();
    assert_eq!(saved["state"], "error");
    assert_eq!(saved["messages"].as_array().unwrap().len(), 1);
    assert!(saved["messages"][0]["content"].as_str().unwrap_or_default().contains("source-turn"), "{saved}");
    assert_eq!(saved["turns"][0]["detail"], failed.1.message);
    assert_eq!(st.db.sessions().unwrap().iter().filter(|row| row["title"].as_str().is_some_and(|title| title.starts_with("Troubleshoot:"))).count(), 1);
}

// 14 December 2026 (self-healing rows 8, 9, 11, 16): the CEO health check, the
// structured refusal, the second agent's conversation and the error-details block.

async fn runtimes(st: &AppState, rows: Vec<Value>) {
    for row in &rows {
        st.db.upsert_runtime(row).unwrap();
    }
    *st.runtimes.write().await = rows;
}

#[tokio::test]
async fn health_flags_the_ceo_on_the_failing_provider_and_names_the_healthiest_alternative() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("h-turn", "h-src").unwrap();
    st.db.update_turn_outcome("h-turn", "error", Some("provider_error")).unwrap();
    dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap();
    let boss = st.db.manager_agent().unwrap().unwrap();
    let session = st.db.session_detail("h-src").unwrap();
    let ceo = troubleshoot::health(&st, &boss, &session).await;
    assert_eq!(ceo["agentId"], boss["id"]);
    assert_eq!(ceo["provider"], "codex");
    assert_eq!(ceo["model"], "default");
    assert_eq!(ceo["healthy"], false);
    assert_eq!(ceo["reasons"], json!(["same_provider"]), "the CEO is on the failing provider: {ceo}");
    let alternative = troubleshoot::alternative(&st, "codex", "rt-test", "0.178.2").await.expect("a healthy alternative");
    assert_eq!(alternative["runtimeId"], "rt-grok");
    assert_eq!(alternative["provider"], "grok");
    assert_eq!(alternative["label"], "Grok Build");
    // With no healthy runtime left, nothing is offered.
    runtimes(&st, vec![json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"})]).await;
    assert!(troubleshoot::alternative(&st, "codex", "rt-other", "0.178.2").await.is_none());
}

#[tokio::test]
async fn health_flags_the_same_provider_when_the_failing_model_is_the_providers_default() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    // Ada chose no model and the conversation locked none: the provider picks,
    // and nothing records which model it picked.
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("d-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("d-turn", "d-src").unwrap();
    st.db.update_turn_outcome("d-turn", "error", Some("provider_error")).unwrap();
    dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap();
    let boss = st.db.manager_agent().unwrap().unwrap();
    let session = st.db.session_detail("d-src").unwrap();
    let ceo = troubleshoot::health(&st, &boss, &session).await;
    assert_eq!(ceo["model"], "default");
    assert_eq!(ceo["reasons"], json!(["same_provider"]), "a missing model is the provider's default, so the provider still matches: {ceo}");
    // The window's own health call keeps the same answer and still offers only
    // another provider's agent.
    let answer = dispatch(&st, "troubleshoot.health", json!({"sessionId":"d-src"})).await.unwrap();
    assert_eq!(answer["ceo"]["reasons"], json!(["same_provider"]), "{answer}");
    assert_eq!(answer["alternative"]["runtimeId"], "rt-grok", "{answer}");
}

#[tokio::test]
async fn health_never_falls_back_to_an_unknown_provider_for_the_alternative() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    // An unknown failing provider offers nobody, even with a healthy agent on
    // another provider available: a fallback word would pair with every runtime
    // and could hand back the failing provider's own agent.
    assert_eq!(troubleshoot::alternative_for(&st, None, "rt-test", "0.178.2").await, None);
    // A known one still offers the healthiest different provider.
    let offered = troubleshoot::alternative_for(&st, Some("codex"), "rt-test", "0.178.2").await.expect("grok is offered");
    assert_eq!(offered["runtimeId"], "rt-grok");
    assert_eq!(offered["provider"], "grok");
}

#[tokio::test]
async fn health_flags_a_paused_model_a_signed_out_runtime_and_an_unreachable_ceo() {
    let (st, _events) = state();
    runtimes(&st, vec![json!({"id":"rt-claude","provider":"claude","status":"online","authState":"authenticated","version":"2.0.1","displayName":"Claude Code"})]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    // The CEO on Claude, on a different provider and model from the failure.
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-claude"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap();
    st.db.agent_update(boss_id, &json!({"model":"claude-sonnet-5-5"})).unwrap();
    let lock = json!({"model":"claude-sonnet-5-5","thinking":null,"approvalMode":"ask","planMode":false});
    st.db.create_session_for_agent_with_model_lock("ceo-home", "rt-claude", "claude", ".", "CEO", Some(boss_id), Some(&lock)).unwrap();
    let session = st.db.session_detail("h-src").unwrap();
    let boss = st.db.agent_get(boss_id).unwrap();
    let ceo = troubleshoot::health(&st, &boss, &session).await;
    assert_eq!(ceo["model"], "claude-sonnet-5-5");
    assert_eq!(ceo["healthy"], true, "{ceo}");
    // The model ledger: two failures in a row pause unattended work.
    for _ in 0..2 { st.db.model_health_record("claude", "claude-sonnet-5-5", Some("The provider reported a turn error."), None).unwrap(); }
    let reasons = troubleshoot::health(&st, &boss, &session).await["reasons"].clone();
    assert!(reasons.as_array().unwrap().contains(&json!("model_paused")), "{reasons}");
    // Sign-in and runtime status come from the runtime row.
    runtimes(&st, vec![json!({"id":"rt-claude","provider":"claude","status":"online","authState":"unauthenticated","version":"2.0.1","displayName":"Claude Code"})]).await;
    let reasons = troubleshoot::health(&st, &boss, &session).await["reasons"].clone();
    assert!(reasons.as_array().unwrap().contains(&json!("signed_out")), "{reasons}");
    runtimes(&st, vec![json!({"id":"rt-claude","provider":"claude","status":"offline","authState":"authenticated","version":"2.0.1","displayName":"Claude Code"})]).await;
    let reasons = troubleshoot::health(&st, &boss, &session).await["reasons"].clone();
    assert!(reasons.as_array().unwrap().contains(&json!("runtime_down")), "{reasons}");
    // Its newest conversation ended on provider_unavailable: the CEO just failed.
    runtimes(&st, vec![json!({"id":"rt-claude","provider":"claude","status":"online","authState":"authenticated","version":"2.0.1","displayName":"Claude Code"})]).await;
    st.db.create_session_for_agent("ceo-failed", "rt-claude", "claude", ".", "Troubleshoot", Some(boss_id)).unwrap();
    st.db.create_turn("ceo-failed-turn", "ceo-failed").unwrap();
    st.db.update_turn_outcome("ceo-failed-turn", "error", Some("provider_unavailable")).unwrap();
    let reasons = troubleshoot::health(&st, &boss, &session).await["reasons"].clone();
    assert!(reasons.as_array().unwrap().contains(&json!("unreachable")), "{reasons}");
}

#[tokio::test]
async fn troubleshoot_health_answers_the_window_shape_and_only_reads() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-claude","provider":"claude","status":"online","authState":"authenticated","version":"2.0.1","displayName":"Claude Code"}),
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("h-turn", "h-src").unwrap();
    st.db.update_turn_outcome("h-turn", "error", Some("process_error")).unwrap();
    let sessions_before = st.db.session_list(true).unwrap().len();
    let no_ceo = dispatch(&st, "troubleshoot.health", json!({"sessionId":"h-src"})).await.unwrap_err();
    assert_eq!(no_ceo.1.code, "conflict", "no CEO answers like manager.troubleshoot");
    dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-claude"})).await.unwrap();
    let answer = dispatch(&st, "troubleshoot.health", json!({"sessionId":"h-src","turnId":"h-turn"})).await.unwrap();
    let ceo = &answer["ceo"];
    for key in ["agentId", "name", "provider", "model", "healthy", "reasons"] {
        assert!(ceo.get(key).is_some(), "{key} in {answer}");
    }
    assert_eq!(ceo["healthy"], true, "{answer}");
    assert_eq!(ceo["reasons"], json!([]));
    let alternative = &answer["alternative"];
    assert!(alternative.is_object(), "{answer}");
    for key in ["runtimeId", "provider", "label"] {
        assert!(alternative.get(key).is_some(), "{key} in {answer}");
    }
    assert_eq!(alternative["runtimeId"], "rt-grok", "the failing provider is never offered: {answer}");
    assert_eq!(dispatch(&st, "troubleshoot.health", json!({"sessionId":"h-src","turnId":"nope"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "troubleshoot.health", json!({"sessionId":"missing"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(st.db.session_list(true).unwrap().len(), sessions_before, "the reads create nothing and manager.ensure creates no conversation");
}

#[tokio::test]
async fn an_unhealthy_ceo_runs_on_a_healthy_agent_for_that_conversation_only() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("h-turn", "h-src").unwrap();
    st.db.update_turn_outcome("h-turn", "error", Some("provider_error")).unwrap();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    // 16 December 2026: the conversation is always the CEO's own; when the
    // CEO's provider is the failure, only this conversation moves to the
    // healthiest other coding agent.
    let created = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"h-src"})).await.unwrap();
    let id = created["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["agentId"], boss_id);
    assert_eq!(created["runtimeId"], "rt-grok");
    assert_eq!(created["provider"], "grok");
    assert_eq!(created["label"], "Grok Build");
    assert_eq!(created["model"], "default");
    assert_eq!(created["overridden"], true);
    assert_eq!(created["reason"], "same_provider");
    let row = st.db.session_detail(&id).unwrap();
    assert_eq!(row["agentId"], boss_id, "a real CEO conversation");
    assert_eq!(row["runtimeId"], "rt-grok");
    assert_eq!(row["link"]["kind"], "troubleshoot");
    assert_eq!(row["link"]["ceoAgentId"], boss_id);
    assert!(row["link"]["ceoSessionId"].is_null(), "new links do not relay");
    assert_eq!(st.db.agent_get(&boss_id).unwrap()["runtimeId"], "rt-test", "the CEO's own settings did not change");
    // With no other model or coding agent on a healthy runtime, the refusal keeps
    // its structured reason and the report, and creates nothing.
    let (st, _events) = state();
    runtimes(&st, vec![json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"})]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("h-turn", "h-src").unwrap();
    st.db.update_turn_outcome("h-turn", "error", Some("provider_error")).unwrap();
    dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap();
    let before = st.db.session_list(true).unwrap().len();
    let refused = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"h-src"})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert!(refused.1.message.contains("cannot investigate"), "{}", refused.1.message);
    let refusal = refused.1.refusal.as_ref().expect("the refusal object");
    assert_eq!(refusal["action"], "manager.troubleshoot");
    assert_eq!(refusal["reason"], "same_provider");
    assert_eq!(refusal["rule"], "troubleshoot.health");
    assert!(!refusal["remediation"].as_str().unwrap_or("").is_empty());
    let data = refused.1.data.as_ref().expect("the report in the error data");
    let report = data["report"].as_str().unwrap_or("");
    assert!(report.contains("## Attempt") && report.contains("Failure class: provider_error"), "{data}");
    assert_eq!(data["reasons"], json!(["same_provider"]));
    assert!(data["alternative"].is_null(), "{data}");
    assert_eq!(st.db.session_list(true).unwrap().len(), before, "a refusal creates nothing");
}

#[tokio::test]
async fn troubleshooting_on_another_agent_is_still_the_ceos_own_conversation() {
    let (st, _events) = state();
    runtimes(&st, vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-grok","provider":"grok","status":"online","authState":"authenticated","version":"0.4.2","displayName":"Grok Build"}),
    ]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("h-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("h-turn", "h-src").unwrap();
    st.db.update_turn_outcome("h-turn", "error", Some("provider_error")).unwrap();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-home", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    let created = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"h-src","runtimeId":"rt-grok"})).await.unwrap();
    let side = created["sessionId"].as_str().unwrap().to_owned();
    let row = st.db.session_detail(&side).unwrap();
    assert_eq!(row["runtimeId"], "rt-grok");
    assert!(row["title"].as_str().unwrap().starts_with("Troubleshoot (Grok Build"), "{}", row["title"]);
    assert_eq!(row["link"]["kind"], "troubleshoot");
    assert_eq!(row["link"]["ceoAgentId"], boss_id);
    assert!(row["link"]["ceoSessionId"].is_null(), "new links do not relay");
    assert_eq!(row["agentId"], boss_id, "the conversation is the CEO's own");
    let data = st.db.turn_data("h-turn").unwrap();
    assert_eq!(data["troubleshootSessionId"], side);
    assert_eq!(data["troubleshootRuntimeId"], "rt-grok");
    assert_eq!(created["agentId"], boss_id);
    assert_eq!(created["runtimeId"], "rt-grok");
    assert_eq!(created["provider"], "grok");
    assert_eq!(created["label"], "Grok Build");
    assert_eq!(created["overridden"], true);
    // The same turn and choice reuse their conversation.
    let again = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"h-src","runtimeId":"rt-grok"})).await.unwrap();
    assert_eq!(again["sessionId"], side);
    // An unknown runtime is refused before anything is created.
    assert_eq!(dispatch(&st, "manager.troubleshoot", json!({"sessionId":"h-src","runtimeId":"rt-nope"})).await.unwrap_err().1.code, "not_found");
}

#[tokio::test]
async fn an_old_troubleshooting_link_still_loads_and_relays_its_finding() {
    let (st, _events) = state();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-home", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    // A 14 December link: a separate conversation with no bot, answering for the CEO.
    st.db.create_session("old-side", "rt-test", "codex", ".", "Old troubleshoot").unwrap();
    let link = json!({
        "kind":"troubleshoot", "ceoAgentId": boss_id, "ceoSessionId": "ceo-home",
        "originSessionId":"h-src", "originTurnId":"h-turn",
        "label":"Grok Build", "employeeName":"Ada",
    });
    st.db.set_session_link("old-side", &link).unwrap();
    let loaded = st.db.session_detail("old-side").unwrap();
    assert_eq!(loaded["link"]["ceoSessionId"], "ceo-home");
    st.db.create_turn("old-turn", "old-side").unwrap();
    st.db.append_message("old-side", "old-turn", "assistant", "The Codex quota was exhausted; the next reset fixes it.").unwrap();
    troubleshoot::relay_finding(&st, "old-side", &link, "turn.completed", Some("old-turn"), None).await;
    let ceo = st.db.session_detail("ceo-home").unwrap();
    let note = ceo["messages"].as_array().unwrap().iter()
        .find(|message| message["role"] == "notice" && message["meta"]["outcome"] == "completed")
        .expect("the completed finding is a note in the CEO conversation");
    assert_eq!(note["meta"]["kind"], "troubleshoot");
    assert!(note["content"].as_str().unwrap().contains("Troubleshooting on Grok Build finished for Ada"));
    assert!(note["content"].as_str().unwrap().contains("quota was exhausted"));
}

#[tokio::test]
async fn the_error_details_block_is_facts_only_capped_and_cleaned() {
    let (st, _events) = state();
    runtimes(&st, vec![json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"})]).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"gpt-6-luna"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("e-src", "rt-test", "codex", ".", "Fix", Some(&ada)).unwrap();
    st.db.create_turn("e-turn", "e-src").unwrap();
    st.db.merge_turn_data("e-turn", &json!({"delivery":"acknowledged","hint":{"kind":"overloaded"},"retryDecision":{"decision":"decline","reason":"max_attempts","at":"2026-12-14T09:13:00Z"}})).unwrap();
    let hostile = format!("provider process exited with code 1 at C:\\Users\\me\\secret\\notes.txt token sk-live-ABC1234567890 Cookie: retinue_remote=abc123def456 {}", "x".repeat(400));
    crate::finish_turn_failed(&st, "e-src", "e-turn", "provider_error", crate::failure_public_message("provider_error"), Some(hostile.clone()), "error").await;
    let answer = dispatch(&st, "turn.errorDetails", json!({"sessionId":"e-src","turnId":"e-turn"})).await.unwrap();
    assert_eq!(answer["reported"], false, "telemetry is off, so nothing was reported");
    let text = answer["text"].as_str().unwrap();
    assert!(text.starts_with("Retinue error details (facts only, no message text)"), "{text}");
    for line in ["app:", "agent:", "model:", "conversation:", "turn:", "failure:", "step:", "shown:", "detail:", "delivery:", "retry:", "quota:", "ledger:", "doctor:", "last 10:"] {
        assert!(text.lines().any(|row| row.starts_with(line)), "{line} in {text}");
    }
    assert!(text.lines().any(|row| row.starts_with("failure:") && row.contains("provider_error at")), "{text}");
    // 15 December 2026: the app line names this build's own OS, not "Windows" on
    // every build. `machines::platform_label` is the same word the machine link
    // and the issue report use.
    let app = text.lines().find(|row| row.starts_with("app:")).expect("the app line");
    assert_eq!(app, format!("app:          Retinue {} · {} {}", env!("CARGO_PKG_VERSION"), crate::machines::platform_label(), crate::diagnostics::os_version()));
    assert!(text.lines().any(|row| row.starts_with("delivery:") && row.contains("acknowledged")), "{text}");
    assert!(text.lines().any(|row| row.starts_with("retry:") && row.contains("decline (max_attempts) · hint: overloaded")), "{text}");
    assert!(!text.contains("C:\\Users\\me") && !text.contains("notes.txt"), "a path never survives: {text}");
    assert!(!text.contains("sk-live-ABC1234567890"), "a credential never survives: {text}");
    assert!(!text.contains("retinue_remote=abc123def456"), "a cookie never survives: {text}");
    let detail = text.lines().find(|row| row.starts_with("detail:")).expect("the detail line");
    let value = detail.trim_start_matches("detail:").trim();
    assert!(value.chars().count() <= 240, "the detail line is capped: {} chars", value.chars().count());
    assert!(!text.contains(&hostile), "the hostile text is never copied whole");
    // Every line is already clean, so a second pass changes nothing.
    assert_eq!(crate::issue_report::clean(text), text);
    // The reported flag follows the marker the telemetry write leaves behind.
    st.db.merge_turn_data("e-turn", &json!({"telemetryReported":true})).unwrap();
    let answer = dispatch(&st, "turn.errorDetails", json!({"sessionId":"e-src","turnId":"e-turn"})).await.unwrap();
    assert_eq!(answer["reported"], true);
    // The RPC only answers for a failed turn, and needs both ids.
    st.db.create_turn("e-ok", "e-src").unwrap();
    st.db.update_turn_outcome("e-ok", "completed", None).unwrap();
    assert_eq!(dispatch(&st, "turn.errorDetails", json!({"sessionId":"e-src","turnId":"e-ok"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "turn.errorDetails", json!({"sessionId":"e-src"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(&st, "turn.errorDetails", json!({"sessionId":"missing","turnId":"e-turn"})).await.unwrap_err().1.code, "not_found");
}

fn seed_catalog(st: &AppState, runtime: &Value, models: &[(&str, &str)]) {
    let provider = runtime["provider"].as_str().unwrap_or("");
    let make = |id: &str, effort: &str| retinue_agent_core::ModelInfo {
        id: id.into(),
        display_name: id.into(),
        provider_id: None,
        supported_thinking: vec![effort.into()],
        default_thinking: Some(effort.into()),
        service_tiers: Vec::new(),
        default_service_tier: None,
        variants: None,
        host_dependent: false,
        is_default: Some(false),
        group: None,
        availability: None,
        release_date: None,
        context_window: None,
    };
    let catalog = retinue_agent_core::ModelCatalog {
        needs_update: vec![],
        models: models.iter().map(|(id, effort)| make(id, effort)).collect(),
        fetched_at: "2026-12-16T00:00:00Z".into(),
        expires_at: "2026-12-16T00:01:00Z".into(),
        fallback: false,
        source: "fake_test_catalog".into(),
        validated: true,
    };
    let mut value = serde_json::to_value(&catalog).unwrap();
    value["runtimeId"] = json!(runtime["id"]);
    value["provider"] = json!(provider);
    value["displayName"] = json!(crate::provider_display_name(provider));
    crate::catalog::seed(st, runtime, value);
}

#[tokio::test]
async fn troubleshoot_model_only_failure_uses_another_model_and_keeps_diagnostics_hidden() {
    let (st, _events) = state();
    let rows = vec![json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"})];
    runtimes(&st, rows.clone()).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","role":"Backend engineer","runtimeId":"rt-test","model":"alpha"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("m-src", "rt-test", "codex", ".", "Fix it", Some(&ada)).unwrap();
    st.db.create_turn("m-turn", "m-src").unwrap();
    st.db.update_turn_outcome("m-turn", "error", Some("provider_error")).unwrap();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.agent_update(&boss_id, &json!({"model":"alpha","thinking":"low"})).unwrap();
    st.db.create_session_for_agent("ceo-home", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    seed_catalog(&st, &rows[0], &[("alpha", "low"), ("beta", "high")]);
    let created = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"m-src"})).await.unwrap();
    let id = created["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["agentId"], boss_id);
    assert_eq!(created["runtimeId"], "rt-test");
    assert_eq!(created["provider"], "codex");
    assert_eq!(created["label"], "Codex");
    assert_eq!(created["model"], "beta");
    assert_eq!(created["overridden"], true);
    assert_eq!(created["reason"], "same_provider");
    let row = st.db.session_detail(&id).unwrap();
    assert_eq!(row["agentId"], boss_id, "the conversation is a real CEO conversation");
    assert_eq!(row["runtimeId"], "rt-test");
    assert_eq!(row["modelLock"]["model"], "beta");
    assert_eq!(row["modelLock"]["thinking"], "high");
    assert_eq!(row["link"]["kind"], "troubleshoot");
    assert_eq!(row["link"]["reason"], "same_provider");
    assert!(row["link"]["ceoSessionId"].is_null());
    let boss_now = st.db.agent_get(&boss_id).unwrap();
    assert_eq!(boss_now["model"], "alpha", "the CEO's saved model is not changed");
    assert_eq!(boss_now["runtimeId"], "rt-test");
    // The visible first message is the readable facts block only; the diagnostic
    // instructions are in the hidden system prompt of this conversation alone.
    let message = row["messages"][0]["content"].as_str().unwrap_or("");
    assert!(message.starts_with("A turn failed for Ada (Backend engineer) in “Fix it”"), "{message}");
    assert!(message.contains("Facts only; no message text or tool output is included."), "{message}");
    assert!(message.contains("Conversation id: m-src") && message.contains("Turn id: m-turn"), "{message}");
    assert!(!message.contains(troubleshoot::DIAGNOSTIC_INSTRUCTIONS), "instructions are not in the visible message");
    assert!(!message.contains("Please investigate the cause"), "the old prompt paragraph is gone from the message: {message}");
    let opts = exec_options_for_session(&st, &row).unwrap();
    assert_eq!(opts.model.as_deref(), Some("beta"));
    assert_eq!(opts.thinking.as_deref(), Some("high"));
    assert!(opts.instructions.as_deref().unwrap_or("").contains(troubleshoot::DIAGNOSTIC_INSTRUCTIONS), "hidden diagnostic instructions in this conversation");
    let ceo_home = st.db.session_detail("ceo-home").unwrap();
    let ceo_opts = exec_options_for_session(&st, &ceo_home).unwrap();
    assert!(!ceo_opts.instructions.as_deref().unwrap_or("").contains(troubleshoot::DIAGNOSTIC_INSTRUCTIONS), "a normal CEO conversation does not get them");
}

#[tokio::test]
async fn troubleshoot_runtime_override_survives_restart_and_does_not_widen_approval() {
    let dir = std::env::temp_dir().join(format!("retinue-troubleshoot-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("state.sqlite");
    let rows = vec![
        json!({"id":"rt-test","provider":"codex","status":"online","authState":"authenticated","version":"0.178.2","displayName":"Codex"}),
        json!({"id":"rt-agy","provider":"antigravity","status":"online","authState":"authenticated","version":"1.5.14","displayName":"Antigravity"}),
    ];
    let (st, _events) = state_with(Storage::open(&path).unwrap());
    runtimes(&st, rows.clone()).await;
    let ada = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test","model":"alpha"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent_with_model_lock("o-src", "rt-test", "codex", ".", "Fix it", Some(&ada), Some(&json!({"model":"alpha","thinking":"low","approvalMode":"bypass"}))).unwrap();
    st.db.create_turn("o-turn", "o-src").unwrap();
    st.db.update_turn_outcome("o-turn", "error", Some("provider_error")).unwrap();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.agent_update(&boss_id, &json!({"model":"alpha","thinking":"low","serviceTier":"priority","approvalMode":"ask"})).unwrap();
    st.db.create_session_for_agent("ceo-home", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    seed_catalog(&st, &rows[0], &[("alpha", "low")]);
    seed_catalog(&st, &rows[1], &[("gamma", "medium")]);
    let created = dispatch(&st, "manager.troubleshoot", json!({"sessionId":"o-src"})).await.unwrap();
    let id = created["sessionId"].as_str().unwrap().to_owned();
    assert_eq!(created["agentId"], boss_id);
    assert_eq!(created["runtimeId"], "rt-agy");
    assert_eq!(created["provider"], "antigravity");
    assert_eq!(created["label"], "Antigravity");
    assert_eq!(created["model"], "gamma");
    assert_eq!(created["overridden"], true);
    assert_eq!(created["reason"], "same_provider");
    let row = st.db.session_detail(&id).unwrap();
    assert_eq!(row["agentId"], boss_id);
    assert_eq!(row["runtimeId"], "rt-agy");
    assert_eq!(row["provider"], "antigravity");
    assert_eq!(row["modelLock"]["model"], "gamma");
    assert_eq!(row["modelLock"]["thinking"], "medium");
    assert!(row["modelLock"].get("approvalMode").is_none(), "no approval pin is copied from the failed conversation: {}", row["modelLock"]);
    assert_eq!(row["link"]["kind"], "troubleshoot");
    assert!(row["link"]["ceoSessionId"].is_null());
    let boss_now = st.db.agent_get(&boss_id).unwrap();
    assert_eq!(boss_now["runtimeId"], "rt-test");
    assert_eq!(boss_now["model"], "alpha");
    assert_eq!(boss_now["serviceTier"], "priority");
    let opts = exec_options_for_session(&st, &row).unwrap();
    assert_eq!(opts.model.as_deref(), Some("gamma"));
    assert_eq!(opts.service_tier, None, "the CEO's Codex speed does not leak into the other agent");
    assert_eq!(opts.approval_mode, ApprovalMode::Ask, "the failed conversation's bypass is not inherited");
    assert!(opts.instructions.as_deref().unwrap_or("").contains(troubleshoot::DIAGNOSTIC_INSTRUCTIONS));
    drop(st);
    // A restarted daemon reads the same row and keeps the runtime and model.
    let (restarted, _events) = state_with(Storage::open(&path).unwrap());
    runtimes(&restarted, rows).await;
    let reopened = restarted.db.session_detail(&id).unwrap();
    assert_eq!(reopened["agentId"], boss_id);
    assert_eq!(reopened["runtimeId"], "rt-agy");
    assert_eq!(reopened["modelLock"]["model"], "gamma");
    assert!(reopened["link"]["ceoSessionId"].is_null());
    let later = exec_options_for_session(&restarted, &reopened).unwrap();
    assert_eq!(later.model.as_deref(), Some("gamma"));
    assert_eq!(later.service_tier, None);
    assert_eq!(later.approval_mode, ApprovalMode::Ask);
    assert!(later.instructions.as_deref().unwrap_or("").contains(troubleshoot::DIAGNOSTIC_INSTRUCTIONS), "later turns keep the diagnostic prompt");
    let boss_restarted = restarted.db.agent_get(&boss_id).unwrap();
    assert_eq!(boss_restarted["runtimeId"], "rt-test");
    assert_eq!(boss_restarted["model"], "alpha");
    let _ = std::fs::remove_dir_all(dir);
}
