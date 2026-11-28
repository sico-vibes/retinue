// 28 November 2026 (orchestration lane O): lane presets, the CEO's routing block,
// the answer a conversation remembers, and the lane on an assignment.

/// The global list, a project's override and the conversation's answer, in the
/// order they win. Every write goes through `orchestrator.lanes.set`, which is why
/// `settings.set` refuses the key.
#[tokio::test]
async fn lane_presets_are_written_through_their_own_method_and_resolve_in_order() {
    let (st, _) = state();
    let boss = dispatch(&st, "manager.ensure", json!({"name":"Boss","runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let worker = st.db.agent_create(&json!({"name":"Grey","runtimeId":"rt-test"})).unwrap().0;
    let worker_id = worker["id"].as_str().unwrap().to_owned();

    // `settings.set` cannot write the list: the checks need the live runtime list.
    let refused = dispatch(&st, "settings.set", json!({"key":"orchestrator.lanes","value":{"version":1,"lanes":[]}})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");
    assert!(refused.1.message.contains("orchestrator.lanes.set"), "{}", refused.1.message);

    let global = json!({"version":1,"lanes":[
        {"id":"implementation","label":"Implementation","runtimeId":"rt-test","provider":"codex","model":"gpt-6-luna","thinking":"high"},
        {"id":"research","label":"Research","agentId":worker_id},
    ]});
    let written = dispatch(&st, "orchestrator.lanes.set", json!({"lanes":global})).await.unwrap();
    assert_eq!(written["lanes"].as_array().unwrap().len(), 2);
    assert_eq!(written["lanes"][0]["described"], "Codex · gpt-6-luna · high");
    assert_eq!(written["lanes"][1]["described"], "Grey (employee)");
    assert_eq!(written["source"], "global");
    assert!(written["lanes"].as_array().unwrap().iter().all(|lane| lane["usable"] == true && lane["source"] == "global"));
    // The global list reads back from settings too, for a window that wants it raw.
    assert_eq!(dispatch(&st, "settings.get", json!({})).await.unwrap()["orchestrator.lanes"]["lanes"].as_array().unwrap().len(), 2);

    // A project's override wins for the lane it names, and leaves the others alone.
    let folder = std::env::temp_dir().join(format!("retinue-lanes-project-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let project = st.db.project_create("Billing", Some(&folder.to_string_lossy())).unwrap().0;
    let project_id = project["id"].as_str().unwrap().to_owned();
    let conversation = dispatch(&st, "agent.conversation.create", json!({"agentId":boss["id"],"projectId":project_id})).await.unwrap()["session"]["id"].as_str().unwrap().to_owned();
    dispatch(&st, "orchestrator.lanes.set", json!({"projectId":project_id,"lanes":{"version":1,"lanes":[
        {"id":"research","label":"Research","agentId":boss["id"]},
    ]}})).await.unwrap();
    let in_project = dispatch(&st, "orchestrator.lanes.get", json!({"sessionId":conversation})).await.unwrap();
    let row = |id: &str| in_project["lanes"].as_array().unwrap().iter().find(|lane| lane["id"] == id).cloned().unwrap();
    assert_eq!(row("research")["source"], "project", "{in_project}");
    assert_eq!(row("implementation")["source"], "global", "{in_project}");
    assert_eq!(in_project["source"], "project");

    // The answer this conversation remembers is newer than both.
    dispatch(&st, "session.orchestrator.assignments.set", json!({"sessionId":conversation,"lanes":{"version":1,"lanes":[
        {"id":"research","label":"Research","runtimeId":"rt-test","provider":"codex","model":"gpt-6-luna"},
    ]}})).await.unwrap();
    let in_chat = dispatch(&st, "orchestrator.lanes.get", json!({"sessionId":conversation})).await.unwrap();
    assert_eq!(in_chat["source"], "chat");
    let research = in_chat["lanes"].as_array().unwrap().iter().find(|lane| lane["id"] == "research").cloned().unwrap();
    assert_eq!(research["source"], "chat", "{in_chat}");
    assert_eq!(research["described"], "Codex · gpt-6-luna", "the chat's answer replaces the whole lane");
    // Clearing the answer goes back to the project's lane, and clears the link key.
    let cleared = dispatch(&st, "session.orchestrator.assignments.set", json!({"sessionId":conversation,"lanes":Value::Null})).await.unwrap();
    assert_eq!(cleared["source"], "project");
    assert!(st.db.session_detail(&conversation).unwrap()["link"]["orchestrator"].get("assignments").is_none());
    let _ = std::fs::remove_dir_all(folder);
}

/// A lane is refused with a sentence naming it, and the AppState is untouched.
#[tokio::test]
async fn a_lane_that_cannot_run_here_is_refused_with_its_own_sentence() {
    let (st, _) = state();
    let cases = [
        (json!({"id":"backend","label":"Backend","agentId":"ag_missing"}), "not on the team"),
        (json!({"id":"frontend","label":"Frontend","runtimeId":"rt_missing","provider":"codex","model":"gpt-6-luna"}), "not set up on this computer"),
        (json!({"id":"Backend","label":"Backend","agentId":"ag_any"}), "lower-case"),
    ];
    for (lane, expected) in cases {
        let refused = dispatch(&st, "orchestrator.lanes.set", json!({"lanes":{"version":1,"lanes":[lane]}})).await.unwrap_err();
        assert_eq!(refused.1.code, "invalid_argument", "{refused:?}");
        assert!(refused.1.message.contains(expected), "{}", refused.1.message);
    }
    // Two lanes with one id are one shape error, whatever they name.
    let duplicate = dispatch(&st, "orchestrator.lanes.set", json!({"lanes":{"version":1,"lanes":[
        {"id":"docs","label":"Docs","agentId":"a"},{"id":"docs","label":"Docs again","agentId":"b"},
    ]}})).await.unwrap_err();
    assert_eq!(duplicate.1.code, "invalid_argument");
    // Nothing was written.
    assert!(dispatch(&st, "settings.get", json!({})).await.unwrap().get("orchestrator.lanes").is_none());
}

/// The block is the CEO's alone, names the resolved lanes, tells an unrunnable lane
/// apart, and changes the instruction hash (so a running conversation is told).
#[tokio::test]
async fn the_routing_block_is_the_ceos_and_carries_the_resolved_lanes() {
    let (st, _) = state();
    let boss = dispatch(&st, "manager.ensure", json!({"name":"Boss","runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let worker = st.db.agent_create(&json!({"name":"Grey","runtimeId":"rt-test"})).unwrap().0;
    let path = std::path::Path::new(".");
    let main = json!({"kind":"main"});
    let before = team::runtime_instructions(&st, &boss, &main, path);
    assert!(before.contains("## Routing work"), "{before}");
    assert!(before.contains("Lanes in this conversation: none yet"), "{before}");

    // The worker is not an orchestrator: the block never reaches it.
    let worker_instructions = team::runtime_instructions(&st, &worker, &main, path);
    assert!(!worker_instructions.contains("## Routing work"), "{worker_instructions}");

    st.db.set_setting("orchestrator.lanes", &json!({"version":1,"lanes":[
        {"id":"implementation","label":"Implementation","runtimeId":"rt-test","provider":"codex","model":"gpt-6-luna","thinking":"high"},
        {"id":"research","label":"Research","agentId":worker["id"]},
        {"id":"legacy","label":"Legacy","runtimeId":"rt_retired","provider":"claude","model":"claude-sonnet-5-5"},
    ]})).unwrap();
    let after = team::runtime_instructions(&st, &boss, &main, path);
    assert!(after.contains("- implementation → Codex · gpt-6-luna · high"), "{after}");
    assert!(after.contains("- research → Grey (employee)"), "{after}");
    assert!(after.contains("- legacy → unavailable (that coding agent is not set up on this computer); ask the user"), "{after}");
    assert!(after.contains("- everything else → no lane; ask the user."), "{after}");
    assert!(after.contains("never silently swap it"), "the no-silent-swap rule is stated once");
    assert_ne!(
        retinue_agent_core::instruction_sha256(&before),
        retinue_agent_core::instruction_sha256(&after),
        "a lane list changes the instruction hash, so every provider is told again",
    );
}

/// The remembered answer belongs to the CEO's own conversation: not a side one,
/// not an ordinary bot's.
#[tokio::test]
async fn only_the_ceos_conversation_remembers_who_does_what() {
    let (st, _) = state();
    let boss = dispatch(&st, "manager.ensure", json!({"name":"Boss","runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let worker = st.db.agent_create(&json!({"name":"Grey","runtimeId":"rt-test"})).unwrap().0;
    let ceo_conversation = dispatch(&st, "agent.conversation.create", json!({"agentId":boss["id"]})).await.unwrap()["session"]["id"].as_str().unwrap().to_owned();
    let worker_conversation = dispatch(&st, "agent.conversation.create", json!({"agentId":worker["id"]})).await.unwrap()["session"]["id"].as_str().unwrap().to_owned();

    let answer = json!({"version":1,"lanes":[{"id":"backend","label":"Backend","agentId":worker["id"]}]});
    let refused = dispatch(&st, "session.orchestrator.assignments.set", json!({"sessionId":worker_conversation,"lanes":answer})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");
    assert!(refused.1.message.contains("Only the CEO's conversations"), "{}", refused.1.message);

    // A side conversation routes nothing either.
    st.db.create_session_for_agent("side-conversation","rt-test","codex",".","Side",Some(worker["id"].as_str().unwrap())).unwrap();
    st.db.set_session_link("side-conversation", &json!({"kind":"side","peerAgentId":boss["id"]})).unwrap();
    let refused = dispatch(&st, "session.orchestrator.assignments.set", json!({"sessionId":"side-conversation","lanes":answer})).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");

    dispatch(&st, "session.orchestrator.assignments.set", json!({"sessionId":ceo_conversation,"lanes":answer})).await.unwrap();
    let link = st.db.session_detail(&ceo_conversation).unwrap()["link"].clone();
    assert_eq!(link["orchestrator"]["assignments"]["lanes"][0]["id"], "backend");
    // And the block the CEO is told carries it, without the owner asking again.
    let instructions = team::runtime_instructions_in(&st, &boss, &link, std::path::Path::new("."), None, Some(ceo_conversation.as_str()));
    assert!(instructions.contains("- backend → Grey (employee)"), "{instructions}");
}

/// The lane travels from the tool call to the ledger row, and a bad one is refused
/// with the lanes this conversation has.
#[tokio::test]
async fn a_role_reaches_the_ledger_and_a_bad_one_is_refused() {
    let (st, _) = online_team_state().await;
    let data_dir = std::env::temp_dir().join(format!("retinue-lanes-{}", Uuid::new_v4()));
    *st.team.data_dir.lock().unwrap() = Some(data_dir.clone());
    let boss = dispatch(&st, "manager.ensure", json!({"name":"Boss","runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let worker = st.db.agent_create(&json!({"name":"Grey","runtimeId":"rt-test"})).unwrap().0;
    let conversation = dispatch(&st, "agent.conversation.create", json!({"agentId":boss["id"]})).await.unwrap()["session"]["id"].as_str().unwrap().to_owned();

    let sent = call_tool(&st, &conversation, "message_blob", json!({"blob":"Grey","message":"Check the parser.","role":"backend"})).await;
    assert_ne!(sent["isError"], true, "{sent}");
    let rows = dispatch(&st, "delegation.list", json!({"originSessionId":conversation})).await.unwrap();
    let row = rows["delegations"].as_array().unwrap().first().cloned().unwrap();
    assert_eq!(row["role"], "backend");
    assert_eq!(row["provider"], "codex");
    assert!(row["model"].is_null(), "the worker runs on the runtime default: nothing is invented");
    assert!(row["replyPreview"].is_null(), "a live assignment has no reply to show");

    // A lane id is not prose, and the refusal names the lanes the conversation has.
    st.db.set_setting("orchestrator.lanes", &json!({"version":1,"lanes":[
        {"id":"backend","label":"Backend","agentId":worker["id"]},
        {"id":"docs","label":"Docs","agentId":worker["id"]},
    ]})).unwrap();
    let refused = call_tool(&st, &conversation, "message_blob", json!({"blob":"Grey","message":"Again.","role":"Backend Work"})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    let text = refused.to_string();
    assert!(text.contains("Lanes in this conversation: backend, docs"), "{text}");

    // `assign_task` takes the same lane id, and refuses the same prose.
    let task = call_tool(&st, &conversation, "assign_task", json!({"bot":"Grey","brief":"Check it.","doneGoal":"Tests pass.","reportBack":"The command output.","role":"backend"})).await;
    assert_ne!(task["isError"], true, "{task}");
    let refused = call_tool(&st, &conversation, "assign_task", json!({"bot":"Grey","brief":"Check it.","doneGoal":"Tests pass.","reportBack":"Output.","role":"Backend Work"})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    let _ = std::fs::remove_dir_all(data_dir);
}

/// `spawn_subbots` names the lane as `lane` (its `role` is already the helper's own
/// one-sentence purpose), so the schema offers it and a bad id is refused.
#[test]
fn spawn_subbots_takes_the_lane_beside_its_own_role() {
    let schema = crate::subbots::tool_schemas("bot").into_iter().find(|tool| tool["name"] == "spawn_subbots").unwrap();
    let properties = &schema["inputSchema"]["properties"]["bots"]["items"]["properties"];
    assert!(properties["lane"]["type"] == "string", "{schema}");
    assert!(properties["role"]["description"].as_str().unwrap().contains("One sentence"), "the old meaning of `role` is unchanged");
    assert_eq!(crate::orchestrator::role_arg(&json!({"lane":"implementation"}), "lane", &[]).unwrap().as_deref(), Some("implementation"));
    let refused = crate::orchestrator::role_arg(&json!({"lane":"Implementation"}), "lane", &["implementation".into()]).unwrap_err();
    assert!(refused.contains("implementation"), "{refused}");
}
