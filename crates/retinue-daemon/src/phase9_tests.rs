// Phase 9, Gogo's lane: employees, hiring and the CEO.
// Included into `phase2a_tests` so it shares that module's fixtures: `state`,
// `dispatch`, `call_tool`, `tool_names`, `json!` and `Uuid`.

fn a_project(st: &AppState, name: &str) -> String {
    st.db.project_create(name, Some(".")).unwrap().0["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn hiring_a_preset_makes_one_employee_and_reuses_it_everywhere() {
    let (st, _events) = state();
    let one = a_project(&st, "One");
    let two = a_project(&st, "Two");
    let hired = dispatch(&st, "project.hire", json!({"projectId":one,"presetId":"ada"})).await.unwrap();
    assert_eq!(hired["created"], true);
    let agent_id = hired["agentId"].as_str().unwrap().to_owned();
    let agent = st.db.agent_get(&agent_id).unwrap();
    assert_eq!(agent["name"], "Ada");
    assert_eq!(agent["role"], "Backend engineer");
    assert_eq!(agent["description"], "Builds and changes server code, APIs and business logic, with tests.");
    assert_eq!(agent["look"], json!({"shape":"circle","icon":"char-ada-lovelace","photo":"photo-17"}));
    assert_eq!(agent["tags"], json!(["backend","api","server","database"]));
    assert_eq!(agent["color"], "violet");
    // Owner, 26 December 2026: a ready-made employee starts on Auto-approve.
    assert_eq!(agent["approvalMode"], "auto");
    assert!(agent["instructions"].as_str().unwrap().contains('\n'), "the instruction lines are joined");
    assert_eq!(agent["runtimeId"], "rt-test", "with no CEO, the first available coding agent");
    assert_eq!(st.db.project_members(&one).unwrap(), vec![hired["member"].clone()]);
    // The same preset in a second project is the same employee: two memberships, one bot.
    let again = dispatch(&st, "project.hire", json!({"projectId":two,"presetId":"ada"})).await.unwrap();
    assert_eq!(again["created"], false);
    assert_eq!(again["agentId"], hired["agentId"]);
    assert_eq!(st.db.agent_list(false, None).unwrap().len(), 1);
    assert_eq!(st.db.project_members(&one).unwrap().len(), 1);
    assert_eq!(st.db.project_members(&two).unwrap().len(), 1);
    // Hiring into the same project again changes nothing.
    let same = dispatch(&st, "project.hire", json!({"projectId":one,"presetId":"ada"})).await.unwrap();
    assert_eq!(same["created"], false);
    assert_eq!(same["member"], hired["member"]);
    assert_eq!(st.db.project_members(&one).unwrap().len(), 1);
}

#[tokio::test]
async fn a_taken_name_gets_a_number() {
    let (st, _events) = state();
    let project = a_project(&st, "Taken");
    st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test"})).unwrap();
    let hired = dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"ada"})).await.unwrap();
    assert_eq!(st.db.agent_get(hired["agentId"].as_str().unwrap()).unwrap()["name"], "Ada 2");
}

#[tokio::test]
async fn hiring_refuses_the_ceo_unknown_bots_and_bad_arguments() {
    let (st, _events) = state();
    let project = a_project(&st, "Guarded");
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project,"agentId":boss_id})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project,"agentId":Uuid::new_v4().to_string()})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project,"agentId":boss_id,"presetId":"ada"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":"missing","presetId":"ada"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"nobody"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "project.members", json!({"projectId":"missing"})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(&st, "project.release", json!({"projectId":project})).await.unwrap_err().1.code, "invalid_argument");
    // An archived employee cannot be hired.
    let old = st.db.agent_create(&json!({"name":"Old","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    st.db.agent_archive(&old).unwrap();
    assert_eq!(dispatch(&st, "project.hire", json!({"projectId":project,"agentId":old})).await.unwrap_err().1.code, "not_found");
    assert!(st.db.project_members(&project).unwrap().is_empty());
}

#[tokio::test]
async fn releasing_keeps_conversations_and_clears_a_matching_default_project() {
    let (st, _events) = state();
    let project = a_project(&st, "Release");
    let agent = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    // A default project is a team placement: it hires the bot.
    dispatch(&st, "agent.team.update", json!({"agentId":agent,"projectId":project})).await.unwrap();
    assert_eq!(st.db.project_members(&project).unwrap().len(), 1, "a default project hires its bot");
    assert_eq!(st.db.agent_get(&agent).unwrap()["projectId"], project.as_str());
    let created = dispatch(&st, "agent.conversation.create", json!({"agentId":agent,"projectId":project})).await.unwrap();
    let session = created["session"]["id"].as_str().unwrap().to_owned();
    let released = dispatch(&st, "project.release", json!({"projectId":project,"agentId":agent})).await.unwrap();
    assert_eq!(released["released"], true);
    assert!(st.db.project_members(&project).unwrap().is_empty());
    let after = st.db.agent_get(&agent).unwrap();
    assert_eq!(after["projectId"], Value::Null, "a default pointing at the project is cleared");
    assert!(st.db.session_exists(&session).unwrap(), "the conversation stays");
    assert_eq!(dispatch(&st, "agent.conversations", json!({"agentId":agent})).await.unwrap()["conversations"].as_array().unwrap().len(), 1);
    assert_eq!(dispatch(&st, "project.release", json!({"projectId":project,"agentId":agent})).await.unwrap()["released"], false);
}

#[tokio::test]
async fn a_new_conversation_in_a_project_hires_its_bot() {
    let (st, _events) = state();
    let project = a_project(&st, "Fresh");
    let agent = st.db.agent_create(&json!({"name":"Ada","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    assert!(st.db.project_members(&project).unwrap().is_empty());
    let created = dispatch(&st, "agent.conversation.create", json!({"agentId":agent,"projectId":project})).await.unwrap();
    let _session = created["session"]["id"].as_str().unwrap().to_owned();
    let members = st.db.project_members(&project).unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["agentId"], agent.as_str());
    let listed = dispatch(&st, "agent.projects", json!({"agentId":agent})).await.unwrap()["projects"].clone();
    let row = listed.as_array().unwrap().iter().find(|row| row["id"] == project.as_str()).cloned().unwrap();
    assert_eq!(row["conversationCount"], 1);
    // A conversation in a project hires a bot that had no default project too.
    let other = a_project(&st, "Second");
    dispatch(&st, "agent.conversation.create", json!({"agentId":agent,"projectId":other})).await.unwrap();
    assert_eq!(st.db.project_members(&other).unwrap().len(), 1);
    // The CEO belongs to every project implicitly: a conversation never hires it.
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    dispatch(&st, "agent.conversation.create", json!({"agentId":boss_id,"projectId":project})).await.unwrap();
    assert_eq!(st.db.project_members(&project).unwrap().len(), 1, "the CEO gets no row");
}

#[tokio::test]
async fn preset_list_reports_the_employee_each_preset_made() {
    let (st, _events) = state();
    let project = a_project(&st, "Catalogue");
    let listed = dispatch(&st, "preset.list", json!({})).await.unwrap();
    assert_eq!(listed["departments"].as_array().unwrap().len(), 7);
    let presets = listed["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 28);
    assert!(presets.iter().all(|preset| preset["hiredAgentId"].is_null()), "nothing is hired on a fresh install");
    let hired = dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"ada"})).await.unwrap();
    let after = dispatch(&st, "preset.list", json!({})).await.unwrap();
    let presets = after["presets"].as_array().unwrap();
    let ada = presets.iter().find(|preset| preset["id"] == "ada").cloned().unwrap();
    assert_eq!(ada["hiredAgentId"], hired["agentId"]);
    assert_eq!(ada["nickname"], "Ada");
    assert_eq!(ada["portrait"], "char-ada-lovelace");
    assert_eq!(ada["photo"], "photo-17");
    assert_eq!(ada["department"], "engineering");
    assert_eq!(ada["role"], "Backend engineer");
    assert_eq!(ada["color"], "violet");
    assert!(ada["tags"].as_array().unwrap().contains(&json!("backend")));
    assert!(presets.iter().filter(|preset| preset["hiredAgentId"].is_null()).count() == 27);
}

#[tokio::test]
async fn the_ceo_proposes_hires_as_one_group_and_approval_hires() {
    let (st, _events) = state();
    let project = a_project(&st, "Team");
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-main", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    st.db.update_session_state("ceo-main", "idle").unwrap();
    // The two new tools sit next to propose_bot for the CEO only.
    let tools = tool_names(&team::mcp_rpc(&st, "ceo-main", "mcp.tools.list", &json!({})).await.unwrap());
    for tool in ["list_presets", "propose_hires"] { assert!(tools.contains(&tool.to_owned()), "{tool} is offered to the CEO"); }
    // One candidate is already in the project: it is named and skipped.
    let ada = dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"ada"})).await.unwrap();
    let solo = st.db.agent_create(&json!({"name":"Solo","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    let text = call_tool(&st, "ceo-main", "propose_hires", json!({"project":project,"candidates":[
        {"preset":"ada","reason":"Already working here"},
        {"preset":"wolfie","reason":"The interface needs building","firstTask":"Build the settings page"},
        {"bot":"Solo","reason":"Already on the payroll"}
    ]})).await;
    assert_ne!(text["isError"], true, "{text}");
    let body = text["content"][0]["text"].as_str().unwrap();
    assert!(body.contains("Skipped") && body.contains("Ada is already in Team"), "{body}");
    assert!(body.contains("Hire Wolfie into Team"), "{body}");
    let pending = st.db.proposals_pending().unwrap();
    assert_eq!(pending.len(), 2, "one proposal per candidate that was not skipped");
    assert!(pending.iter().all(|row| row["kind"] == "hire"));
    let group = pending[0]["payload"]["groupId"].as_str().unwrap().to_owned();
    assert_eq!(pending[1]["payload"]["groupId"], group.as_str(), "one card group per call");
    let wolfie = pending.iter().find(|row| row["payload"]["presetId"] == "wolfie").cloned().expect("the preset candidate");
    let named = pending.iter().find(|row| row["payload"]["agentId"].as_str() == Some(solo.as_str())).cloned().expect("the existing employee");
    assert_eq!(wolfie["payload"]["projectId"], project.as_str());
    assert_eq!(wolfie["payload"]["projectName"], "Team");
    assert_eq!(wolfie["payload"]["nickname"], "Wolfie");
    // 14 December 2026: the first task rides on the card, and the approval still applies with it.
    assert_eq!(wolfie["payload"]["firstTask"], "Build the settings page");
    assert!(named["payload"].get("firstTask").is_none(), "no first task, no field");
    assert_eq!(wolfie["payload"]["role"], "Frontend engineer");
    assert_eq!(wolfie["payload"]["portrait"], "char-wolfgang-amadeus-mozart");
    assert_eq!(wolfie["payload"]["photo"], "photo-31");
    assert_eq!(wolfie["payload"]["reason"], "The interface needs building");
    assert_eq!(named["payload"]["nickname"], "Solo");
    // The card's own title and detail.
    let card = st.db.permission_get(wolfie["id"].as_str().unwrap()).unwrap();
    assert_eq!(card["title"], "Hire Wolfie into Team");
    assert_eq!(card["detail"], "Frontend engineer · The interface needs building");
    // Approval hires, with the owner's edits for a runtime.
    let decided = dispatch(&st, "proposal.decide", json!({"id":wolfie["id"],"decision":"approve","edits":{"runtimeId":"rt-test"}})).await.unwrap();
    assert_eq!(decided["result"]["created"], true);
    assert_eq!(st.db.project_members(&project).unwrap().len(), 2, "Ada plus the hired Wolfie");
    // Rejecting changes nothing.
    let before = st.db.project_members(&project).unwrap();
    dispatch(&st, "proposal.decide", json!({"id":named["id"],"decision":"reject"})).await.unwrap();
    assert_eq!(st.db.project_members(&project).unwrap(), before);
    let _ = ada;
    // A candidate needs a preset or a bot, not both.
    let refused = call_tool(&st, "ceo-main", "propose_hires", json!({"project":project,"candidates":[{"preset":"ada","bot":"Solo","reason":"Both"}]})).await;
    assert_eq!(refused["isError"], true);
}

/// A CEO conversation and one pending hire group of three cards in a new project.
async fn a_pending_hire_group() -> (AppState, Vec<Value>) {
    let (st, _events) = state();
    let project = a_project(&st, "Waveora");
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-main", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    st.db.update_session_state("ceo-main", "idle").unwrap();
    let text = call_tool(&st, "ceo-main", "propose_hires", json!({"project":project,"candidates":[
        {"preset":"wu","reason":"Full-stack"},
        {"preset":"ada","reason":"Backend"},
        {"preset":"wolfie","reason":"Frontend"}
    ]})).await;
    assert_ne!(text["isError"], true, "{text}");
    let pending = st.db.proposals_pending().unwrap();
    assert_eq!(pending.len(), 3, "one card per candidate");
    (st, pending)
}

/// The hire notices in the CEO's conversation: one per hire group, never per card.
fn hire_notices(st: &AppState) -> Vec<Value> {
    st.db.session_detail("ceo-main").unwrap()["messages"].as_array().cloned().unwrap_or_default()
        .into_iter()
        .filter(|message| message["role"] == "notice" && message["meta"]["kind"] == "proposal" && message["meta"]["proposalKind"] == "hire")
        .collect()
}

#[tokio::test]
async fn hire_group_proposals_post_one_notice_naming_every_hire() {
    let (st, pending) = a_pending_hire_group().await;
    let mut hired_ids = Vec::new();
    for row in &pending {
        let decided = dispatch(&st, "proposal.decide", json!({"id":row["id"],"decision":"approve"})).await.unwrap();
        hired_ids.push(decided["result"]["agentId"].as_str().unwrap().to_owned());
        if hired_ids.len() < pending.len() {
            assert!(hire_notices(&st).is_empty(), "no per-card notice while the group still has a waiting card");
        }
    }
    // The whole group was approved: exactly one notice, naming all three hires.
    let notices = hire_notices(&st);
    assert_eq!(notices.len(), 1, "{notices:?}");
    let message = &notices[0];
    let meta = &message["meta"];
    assert_eq!(meta["decision"], "approved");
    assert_eq!(meta["proposalKind"], "hire");
    assert!(meta["proposalId"].is_string(), "an approved hire's card is named");
    assert!(pending.iter().any(|row| row["id"] == meta["proposalId"]), "the proposal id belongs to this group");
    assert_eq!(meta["projectName"], "Waveora");
    let names = meta["names"].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names.len(), 3);
    let mut sorted_names = names.clone();
    sorted_names.sort();
    assert_eq!(sorted_names, vec!["Ada".to_owned(), "Wolfie".to_owned(), "Wu".to_owned()]);
    let ids = meta["agentIds"].as_array().unwrap().iter().map(|id| id.as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let mut sorted_ids = ids.clone();
    sorted_ids.sort();
    hired_ids.sort();
    assert_eq!(sorted_ids, hired_ids, "each agent id comes from that hire's own result");
    let content = message["content"].as_str().unwrap();
    assert_eq!(content, format!("Approved: hired {}, {} and {} into Waveora", names[0], names[1], names[2]), "one sentence names every hire");
    // Exactly one notice in the whole conversation: no per-card hire notices.
    assert_eq!(st.db.session_detail("ceo-main").unwrap()["messages"].as_array().unwrap().iter().filter(|message| message["role"] == "notice").count(), 1, "one notice, not one per card");
}

#[tokio::test]
async fn hire_group_proposals_wait_for_the_last_card_before_the_notice() {
    let (st, pending) = a_pending_hire_group().await;
    for row in &pending[..2] {
        dispatch(&st, "proposal.decide", json!({"id":row["id"],"decision":"approve"})).await.unwrap();
    }
    assert_eq!(st.db.proposals_pending().unwrap().len(), 1, "one card is still waiting");
    assert!(hire_notices(&st).is_empty(), "two of three approvals post no notice yet");
    // The third decision closes the group and posts the one notice.
    let decided = dispatch(&st, "proposal.decide", json!({"id":pending[2]["id"],"decision":"approve"})).await.unwrap();
    assert_eq!(decided["decision"], "approved");
    let notices = hire_notices(&st);
    assert_eq!(notices.len(), 1, "{notices:?}");
    let names = notices[0]["meta"]["names"].as_array().unwrap();
    assert_eq!(names.len(), 3, "every hire of the group is named");
    for name in ["Wu", "Ada", "Wolfie"] { assert!(names.iter().any(|listed| listed == name), "{names:?}"); }
}

#[tokio::test]
async fn list_presets_filters_and_is_read_only() {
    let (st, _events) = state();
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-list", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    st.db.update_session_state("ceo-list", "idle").unwrap();
    let all = call_tool(&st, "ceo-list", "list_presets", json!({})).await;
    let body = all["content"][0]["text"].as_str().unwrap();
    assert!(body.contains("Departments:") && body.contains("Engineering (engineering)"), "{body}");
    assert_eq!(body.lines().filter(|line| line.starts_with("- ")).count(), 28);
    let data = call_tool(&st, "ceo-list", "list_presets", json!({"department":"data"})).await;
    let data = data["content"][0]["text"].as_str().unwrap();
    assert_eq!(data.lines().filter(|line| line.starts_with("- ")).count(), 3, "{data}");
    assert!(!data.contains("char-ada-lovelace"));
    let tagged = call_tool(&st, "ceo-list", "list_presets", json!({"tag":"security"})).await;
    let tagged = tagged["content"][0]["text"].as_str().unwrap();
    assert!(tagged.contains("Jo") && !tagged.contains("Ada"), "{tagged}");
    let none = call_tool(&st, "ceo-list", "list_presets", json!({"department":"nope"})).await;
    assert!(none["content"][0]["text"].as_str().unwrap().contains("No preset employee matches"));
    assert!(st.db.proposals_pending().unwrap().is_empty(), "the read tools create nothing");
}

// A stock profile photo belongs to one employee (9 November 2026).
#[tokio::test]
async fn a_stock_photo_is_worn_by_one_employee_and_a_preset_falls_back_to_the_silhouette() {
    let (st, _events) = state();
    let look = |photo: &str| json!({"shape":"circle","photo":photo});
    let first = dispatch(&st, "agent.create", json!({"name":"One","runtimeId":"rt-test","look":look("photo-05")})).await.unwrap()["agent"].clone();
    let first_id = first["id"].as_str().unwrap().to_owned();
    let taken = dispatch(&st, "agent.create", json!({"name":"Two","runtimeId":"rt-test","look":look("photo-05")})).await.unwrap_err();
    assert_eq!(taken.1.code, "conflict");
    assert_eq!(taken.1.message, "Another employee already wears this photo. Change theirs first.");
    // Another photo and an own upload are free; uploads are not checked.
    let second = dispatch(&st, "agent.create", json!({"name":"Two","runtimeId":"rt-test","look":look("photo-06")})).await.unwrap()["agent"].clone();
    let second_id = second["id"].as_str().unwrap().to_owned();
    let upload = "data:image/webp;base64,UklGRg==";
    for name in ["Three", "Four"] { dispatch(&st, "agent.create", json!({"name":name,"runtimeId":"rt-test","look":look(upload)})).await.unwrap(); }
    // An employee may save its own photo again, but not take another's.
    dispatch(&st, "agent.update", json!({"agentId":first_id,"look":look("photo-05")})).await.unwrap();
    let steal = dispatch(&st, "agent.update", json!({"agentId":second_id,"look":look("photo-05")})).await.unwrap_err();
    assert_eq!(steal.1.code, "conflict");
    // An archived employee still wears its photo.
    dispatch(&st, "agent.delete", json!({"agentId":first_id})).await.unwrap();
    assert_eq!(dispatch(&st, "agent.update", json!({"agentId":second_id,"look":look("photo-05")})).await.unwrap_err().1.code, "conflict");
    // Hiring a preset whose photo is taken succeeds with no photo.
    dispatch(&st, "agent.create", json!({"name":"Holder","runtimeId":"rt-test","look":look("photo-17")})).await.unwrap();
    let project = a_project(&st, "P");
    let hired = dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"ada"})).await.unwrap();
    let ada = st.db.agent_get(hired["agentId"].as_str().unwrap()).unwrap();
    assert_eq!(ada["name"], "Ada");
    assert!(ada["look"]["photo"].is_null(), "{}", ada["look"]);
}

// A project's team is its `project_members` rows, and `project_status` must read
// the same table the project panel does (30 November 2026): before this it only
// looked at a bot's default project, so a project staffed through `project.hire`
// answered "has no bots yet" while its employees were listed in the panel.
#[tokio::test]
async fn project_status_lists_hired_members_and_says_empty_only_when_nobody_works_there() {
    let (st, _events) = state();
    let project = a_project(&st, "Waveora");
    let boss = dispatch(&st, "manager.ensure", json!({"runtimeId":"rt-test"})).await.unwrap()["manager"].clone();
    let boss_id = boss["id"].as_str().unwrap().to_owned();
    st.db.create_session_for_agent("ceo-main", "rt-test", "codex", ".", "CEO", Some(&boss_id)).unwrap();
    st.db.update_session_state("ceo-main", "idle").unwrap();
    // A helper: the sentence the tool answers with.
    async fn status_text(st: &AppState, project: &str) -> String {
        let reply = call_tool(st, "ceo-main", "project_status", json!({"project":project})).await;
        assert_ne!(reply["isError"], true, "{reply}");
        reply["content"][0]["text"].as_str().unwrap_or("").to_owned()
    }
    // Nobody works there yet: the sentence stays.
    let empty = status_text(&st, "Waveora").await;
    assert_eq!(empty, "Project \"Waveora\" has no bots yet.");
    // A preset hire gives a membership and no default project, so only
    // `project_members` knows this bot works in the project.
    let hired = dispatch(&st, "project.hire", json!({"projectId":project,"presetId":"ada"})).await.unwrap();
    let ada = hired["agentId"].as_str().unwrap().to_owned();
    assert!(st.db.agent_get(&ada).unwrap()["projectId"].is_null(), "the hire sets no default project");
    let status = status_text(&st, "Waveora").await;
    assert_eq!(status, "Project \"Waveora\":\n- Ada — unknown · \"(no conversation)\" · last active  UTC", "{status}");
    // A bot whose default project is this one is listed once, not twice, when it
    // is also hired (a default project hires its bot).
    let solo = st.db.agent_create(&json!({"name":"Solo","runtimeId":"rt-test"})).unwrap().0["id"].as_str().unwrap().to_owned();
    dispatch(&st, "agent.team.update", json!({"agentId":solo,"projectId":project})).await.unwrap();
    let both = status_text(&st, "Waveora").await;
    assert_eq!(both.matches("- Solo — ").count(), 1, "{both}");
    assert_eq!(both.matches("- Ada — ").count(), 1, "{both}");
    assert_eq!(both.lines().count(), 3, "the sentence line plus one row per bot: {both}");
}

// Coding agents the owner turned off (9 November 2026). Since 11 November 2026 a
// main provider cannot be turned off by its provider id; one installed copy is
// still switched off by its runtime id.
#[tokio::test]
async fn a_turned_off_coding_agent_is_marked_kept_and_refused() {
    let (st, _events) = state();
    for bad in [json!("codex"), json!([1]), json!([""]), json!(vec!["x"; 33]), json!(["bad id"])] {
        assert_eq!(dispatch(&st, "settings.set", json!({"key":"runtimes.disabled","value":bad})).await.unwrap_err().1.code, "invalid_argument", "{bad}");
    }
    assert!(disabled_runtimes(&st.db).is_empty());
    // Codex is a main provider: its own id is refused, with the sentence the UI
    // shows, and nothing is switched off.
    let main = dispatch(&st, "settings.set", json!({"key":"runtimes.disabled","value":["codex"]})).await.unwrap_err();
    assert_eq!(main.1.code, "invalid_argument");
    assert_eq!(main.1.message, "Codex is always on and cannot be turned off. Turn off one installed copy instead.");
    assert!(disabled_runtimes(&st.db).is_empty());
    // The owner's own switch is the list; the scan's one row for that copy is
    // then published off. The test supplies that row rather than probing this
    // machine's CLIs (owner, 21 November 2026: one runtime per provider, so a
    // scan no longer keeps a second row for the same provider).
    st.db.set_setting("runtimes.disabled", &json!(["rt-test"])).unwrap();
    assert_eq!(disabled_runtimes(&st.db), vec!["rt-test".to_owned()]);
    publish_runtime_discovery(&st, vec![discovered_runtime("rt-test", "codex", "unknown")]).await.unwrap();
    // The row is kept, published, and marked off.
    let roster = st.runtimes.read().await.clone();
    let row = roster.iter().find(|row| row["id"] == "rt-test").expect("the saved row is still published");
    assert_eq!(row["disabled"], true, "{roster:?}");
    assert_eq!(row["status"], "disabled");
    assert_eq!(row["main"], true, "Codex is a main provider");
    assert_eq!(row["enabled"], false, "this installed copy is off");
    assert!(!catalog::runtime_usable(row));
    assert!(st.db.runtimes().unwrap().iter().any(|row| row["id"] == "rt-test" && row["disabled"] == true));
    // A conversation on it is refused with the plain sentence.
    let refused = dispatch(&st, "session.new", json!({"projectPath":".","runtimeId":"rt-test"})).await.unwrap_err();
    assert_eq!(refused.1.message, "This coding agent is turned off in Settings \u{203a} Coding agents.");
    // Turned back on: the mark clears.
    dispatch(&st, "settings.set", json!({"key":"runtimes.disabled","value":[]})).await.unwrap();
    let mut row = st.db.runtimes().unwrap().into_iter().find(|row| row["id"] == "rt-test").unwrap();
    stamp_runtime_state(&mut row, &[]);
    assert!(row.get("disabled").is_none());
    assert_eq!(row["enabled"], true);
    // A single installed copy can be turned off by its runtime id.
    assert!(runtime_is_disabled(&json!({"id":"rt-test","provider":"codex"}), &["rt-test".to_owned()]));
    assert!(!runtime_is_disabled(&json!({"id":"rt-other","provider":"codex"}), &["rt-test".to_owned()]));
}
