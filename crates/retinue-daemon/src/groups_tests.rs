//! Groups (14 December 2026): routing, member turns, the loop breaker, the
//! never-Full-access rule and the storage-backed RPC shapes.

use super::*;
use crate::phase2a_tests::state;
use retinue_agent_core::{AgentEvent, NewSessionRequest, PromptRequest, ResumeSessionRequest, RuntimeSpec, SessionHandle, SteerOutcome, SteerRequest};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// A scripted coding agent for group tests: it records every prompt, can hold
/// turns open (for the wave cap), lets a test finish a held turn with any reply
/// text, and records every preflight `ExecOptions` (for the Auto clamp).
#[derive(Default)]
struct GroupAdapter {
    events: StdMutex<HashMap<String, tokio::sync::mpsc::Sender<AgentEvent>>>,
    prompts: StdMutex<Vec<(String, String)>>,
    replies: StdMutex<HashMap<String, String>>,
    preflight: StdMutex<Vec<ExecOptions>>,
    hold: AtomicBool,
    cancels: StdMutex<Vec<String>>,
}

impl GroupAdapter {
    fn prompts(&self) -> Vec<(String, String)> {
        self.prompts.lock().unwrap().clone()
    }
    fn prompts_for(&self, session_id: &str) -> Vec<String> {
        self.prompts.lock().unwrap().iter().filter(|(id, _)| id == session_id).map(|(_, text)| text.clone()).collect()
    }
    fn set_reply(&self, session_id: &str, reply: &str) {
        self.replies.lock().unwrap().insert(session_id.to_owned(), reply.to_owned());
    }
    fn hold(&self, hold: bool) {
        self.hold.store(hold, Ordering::SeqCst);
    }
    async fn finish(&self, session_id: &str, text: &str) {
        let sender = self.events.lock().unwrap().get(session_id).cloned().expect("a provider session for the conversation");
        let _ = sender.send(AgentEvent::AssistantMessage { text: text.to_owned() }).await;
        let _ = sender.send(AgentEvent::TurnCompleted).await;
    }
}

#[async_trait::async_trait]
impl retinue_agent_core::AgentAdapter for GroupAdapter {
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, retinue_agent_core::AdapterError> {
        Err(retinue_agent_core::AdapterError::Unsupported("test".into()))
    }
    async fn new_session(&self, _: &RuntimeSpec, request: NewSessionRequest, events: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        self.events.lock().unwrap().insert(request.session_id.clone(), events);
        Ok(SessionHandle { session_id: request.session_id, provider_session_id: "group-fake".into(), capabilities: retinue_agent_core::AgentCapabilities::default() })
    }
    async fn resume_session(&self, _: &RuntimeSpec, _: ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, retinue_agent_core::AdapterError> {
        Err(retinue_agent_core::AdapterError::Unsupported("test".into()))
    }
    async fn preflight_exec_options(&self, options: &ExecOptions) -> Result<(), retinue_agent_core::AdapterError> {
        self.preflight.lock().unwrap().push(options.clone());
        Ok(())
    }
    async fn prompt(&self, handle: &SessionHandle, request: PromptRequest) -> Result<(), retinue_agent_core::AdapterError> {
        self.prompts.lock().unwrap().push((handle.session_id.clone(), request.text.clone()));
        let reply = self
            .replies
            .lock()
            .unwrap()
            .get(&handle.session_id)
            .cloned()
            .unwrap_or_else(|| format!("handled: {}", request.text.lines().last().unwrap_or("")));
        if !self.hold.load(Ordering::SeqCst) {
            let sender = self.events.lock().unwrap().get(&handle.session_id).cloned();
            if let Some(events) = sender {
                let _ = events.send(AgentEvent::AssistantMessage { text: reply }).await;
                let _ = events.send(AgentEvent::TurnCompleted).await;
            }
        }
        Ok(())
    }
    async fn steer(&self, _: &SessionHandle, _: SteerRequest) -> Result<SteerOutcome, retinue_agent_core::AdapterError> {
        Ok(SteerOutcome::Accepted)
    }
    async fn cancel(&self, handle: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> {
        self.cancels.lock().unwrap().push(handle.session_id.clone());
        let sender = self.events.lock().unwrap().get(&handle.session_id).cloned();
        if let Some(events) = sender {
            let _ = events.send(AgentEvent::TurnCancelled).await;
        }
        Ok(())
    }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), retinue_agent_core::AdapterError> { Ok(()) }
}

struct Fixture {
    st: AppState,
    adapter: Arc<GroupAdapter>,
    events: broadcast::Receiver<EventEnvelope>,
    dirs: StdMutex<Vec<PathBuf>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for dir in self.dirs.lock().unwrap().iter() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

async fn fixture() -> Fixture {
    let (mut st, events) = state();
    let runtime = json!({"id": "rt-test", "provider": "codex", "status": "online", "executablePath": "unused-test-runtime", "launchArgs": []});
    st.db.upsert_runtime(&runtime).unwrap();
    *st.runtimes.write().await = vec![runtime];
    let adapter = Arc::new(GroupAdapter::default());
    st.adapters = Arc::new(Adapters { acp: st.adapters.acp.clone(), codex: adapter.clone(), claude: st.adapters.claude.clone() });
    st.db.set_setting("exec_gate.codex.instructions", &json!(true)).unwrap();
    let data = temp_dir("group-data");
    *st.team.data_dir.lock().unwrap() = Some(data.clone());
    Fixture { st, adapter, events, dirs: StdMutex::new(vec![data]) }
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("retinue-{label}-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn project(st: &AppState, name: &str, fixture: &Fixture) -> String {
    let dir = temp_dir(&format!("group-project-{name}"));
    std::fs::write(dir.join("README.md"), "safe").unwrap();
    let dir = dir.canonicalize().unwrap();
    fixture.dirs.lock().unwrap().push(dir.clone());
    let created = st.db.project_create(name, Some(&dir.to_string_lossy())).unwrap().0;
    created["id"].as_str().unwrap().to_owned()
}

fn agent(st: &AppState, name: &str, approval: &str) -> String {
    let created = st.db.agent_create(&json!({"name": name, "runtimeId": "rt-test", "approvalMode": approval})).unwrap().0;
    created["id"].as_str().unwrap().to_owned()
}

async fn create_group(st: &AppState, project_id: &str, name: &str, members: &[String], lead: Option<&str>) -> Value {
    let mut params = json!({"name": name, "projectId": project_id, "memberIds": members, "leadId": lead, "preset": "design"});
    if lead.is_none() {
        params["leadId"] = Value::Null;
    }
    dispatch(st, "group.create", params).await.unwrap()["group"].clone()
}

async fn wait_until(mut check: impl FnMut() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("condition never became true");
}

async fn wait_idle(st: &AppState, session_id: &str) {
    for _ in 0..400 {
        if !crate::team::session_busy(st, session_id).await && st.db.session_state(session_id).ok().flatten().as_deref() != Some("cancelling") {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("session never settled: {}", st.db.session_state(session_id).unwrap_or(None).unwrap_or_default());
}

async fn messages(st: &AppState, group_id: &str) -> Vec<Value> {
    dispatch(st, "group.messages", json!({"groupId": group_id, "limit": 200})).await.unwrap()["messages"].as_array().cloned().unwrap_or_default()
}

fn conversation_of(group: &Value, agent_id: &str) -> Option<String> {
    group["group"]["members"]
        .as_array()?
        .iter()
        .find(|member| member["agentId"] == agent_id)
        .and_then(|member| member["conversationId"].as_str().map(str::to_owned))
}

#[test]
fn mention_parser_is_case_insensitive_longest_first_and_never_guesses() {
    let members = vec![
        groups::MemberInfo { agent_id: "ada".into(), name: "Ada".into(), archived: false },
        groups::MemberInfo { agent_id: "ada-l".into(), name: "Ada Lovelace".into(), archived: false },
        groups::MemberInfo { agent_id: "grey".into(), name: "Grey".into(), archived: false },
    ];
    let all = vec![
        json!({"id": "ada", "name": "Ada"}),
        json!({"id": "ada-l", "name": "Ada Lovelace"}),
        json!({"id": "grey", "name": "Grey"}),
        json!({"id": "nova", "name": "Nova"}),
    ];
    let parsed = groups::parse_mentions("@ADA LOVELACE please look, @nova and @nobody", &members, &all);
    assert_eq!(parsed.agents, vec!["ada-l".to_owned()], "longest name first, case-insensitive, deduped");
    assert_eq!(parsed.strangers, vec![("nova".to_owned(), "Nova".to_owned())]);
    assert_eq!(parsed.unknown, vec!["nobody".to_owned()]);
    let parsed = groups::parse_mentions("@Ada and @Grey: hi", &members, &all);
    assert_eq!(parsed.agents, vec!["ada".to_owned(), "grey".to_owned()]);
    let parsed = groups::parse_mentions("mail me at someone@Ada.com", &members, &all);
    assert!(parsed.agents.is_empty() && parsed.unknown.is_empty() && parsed.strangers.is_empty(), "an email is not a mention");
    let parsed = groups::parse_mentions("@everyone @Grey check", &members, &all);
    assert!(parsed.everyone);
    assert_eq!(parsed.agents, vec!["grey".to_owned()]);
    let parsed = groups::parse_mentions("@everyoneish", &members, &all);
    assert!(!parsed.everyone);
}

#[tokio::test]
async fn group_rpcs_create_list_get_rename_lead_members_and_archive() {
    let mut f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let grey = agent(st, "Grey", "ask");
    let mira = agent(st, "Mira", "ask");

    let created = dispatch(st, "group.create", json!({"name": "  Design  ", "projectId": project_id, "memberIds": [ada, grey], "leadId": ada, "preset": "design"})).await.unwrap()["group"].clone();
    let group_id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["name"], "Design");
    assert_eq!(created["projectId"], project_id.as_str());
    assert_eq!(created["projectName"], "Retinue");
    assert_eq!(created["preset"], "design");
    assert_eq!(created["leadAgentId"], ada.as_str());
    assert_eq!(created["archived"], false);
    let members = created["members"].as_array().unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(members[0]["agentId"], ada.as_str());
    assert_eq!(members[0]["lead"], true);
    assert_eq!(members[0]["conversationId"], Value::Null);
    assert_eq!(members[0]["state"], "idle");
    assert_eq!(members[1]["agentId"], grey.as_str());
    assert_eq!(members[1]["name"], "Grey");

    // The thread starts with one system line; events are content-free.
    let first = messages(st, &group_id).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["authorKind"], "system");
    assert!(first[0]["text"].as_str().unwrap().contains("Created Design"));
    let changed = f.events.try_recv().unwrap();
    assert_eq!(changed.event_type, "group.changed");
    let posted = f.events.try_recv().unwrap();
    assert_eq!(posted.event_type, "group.message");
    assert!(posted.payload.get("text").is_none(), "group.message is content-free: {}", posted.payload);

    // Duplicate names and bad input.
    let duplicate = dispatch(st, "group.create", json!({"name": "design", "projectId": project_id, "memberIds": [ada], "leadId": ada})).await.unwrap_err();
    assert_eq!(duplicate.1.code, "conflict");
    let bad_lead = dispatch(st, "group.create", json!({"name": "Other", "projectId": project_id, "memberIds": [ada], "leadId": grey})).await.unwrap_err();
    assert_eq!(bad_lead.1.code, "invalid_argument");
    let folderless = st.db.project_create("No folder", None).unwrap().0["id"].as_str().unwrap().to_owned();
    assert_eq!(dispatch(st, "group.create", json!({"name": "Nowhere", "projectId": folderless, "memberIds": [], "leadId": null})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(st, "group.create", json!({"name": "Missing", "projectId": "nope", "memberIds": []})).await.unwrap_err().1.code, "not_found");
    assert_eq!(dispatch(st, "group.create", json!({"name": "", "projectId": project_id, "memberIds": []})).await.unwrap_err().1.code, "invalid_argument");

    // List, get, rename.
    let listed = dispatch(st, "group.list", json!({})).await.unwrap();
    assert_eq!(listed["groups"].as_array().unwrap().len(), 1);
    assert_eq!(listed["groups"][0]["members"].as_array().unwrap().len(), 2);
    assert_eq!(dispatch(st, "group.get", json!({"groupId": "missing"})).await.unwrap_err().1.code, "not_found");
    let renamed = dispatch(st, "group.rename", json!({"groupId": group_id, "name": "Design council"})).await.unwrap()["group"].clone();
    assert_eq!(renamed["name"], "Design council");
    assert!(messages(st, &group_id).await.iter().any(|message| message["text"] == "Renamed from Design to Design council."));

    // Membership, lead and archive.
    let added = dispatch(st, "group.members.add", json!({"groupId": group_id, "agentId": mira})).await.unwrap()["group"].clone();
    assert_eq!(added["members"].as_array().unwrap().len(), 3);
    let added_again = dispatch(st, "group.members.add", json!({"groupId": group_id, "agentId": mira})).await.unwrap()["group"].clone();
    assert_eq!(added_again["members"].as_array().unwrap().len(), 3, "adding a member is idempotent");
    let led = dispatch(st, "group.setLead", json!({"groupId": group_id, "agentId": grey})).await.unwrap()["group"].clone();
    assert_eq!(led["leadAgentId"], grey.as_str());
    assert_eq!(dispatch(st, "group.setLead", json!({"groupId": group_id, "agentId": "not-a-member"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(st, "group.members.remove", json!({"groupId": group_id, "agentId": grey, "mode": "later"})).await.unwrap_err().1.code, "invalid_argument");
    let removed = dispatch(st, "group.members.remove", json!({"groupId": group_id, "agentId": grey})).await.unwrap()["group"].clone();
    assert_eq!(removed["members"].as_array().unwrap().len(), 2);
    assert!(removed["leadAgentId"].is_null(), "removing the lead leaves the group with no lead");
    let archived = dispatch(st, "group.archive", json!({"groupId": group_id})).await.unwrap()["group"].clone();
    assert_eq!(archived["archived"], true);
    assert!(dispatch(st, "group.list", json!({})).await.unwrap()["groups"].as_array().unwrap().is_empty());
    assert_eq!(dispatch(st, "group.list", json!({"includeArchived": true})).await.unwrap()["groups"].as_array().unwrap().len(), 1);
    assert_eq!(dispatch(st, "group.send", json!({"groupId": group_id, "text": "hi"})).await.unwrap_err().1.code, "conflict");
    assert_eq!(dispatch(st, "group.rename", json!({"groupId": group_id, "name": "Again"})).await.unwrap_err().1.code, "conflict");

    // Messages paginate with `before`.
    let group2 = create_group(st, &project_id, "Second", std::slice::from_ref(&ada), Some(&ada)).await;
    let group2_id = group2["id"].as_str().unwrap();
    for text in ["one", "two", "three"] {
        st.db.group_message_add(group2_id, "owner", None, text, &json!([]), None, None).unwrap();
    }
    let page = dispatch(st, "group.messages", json!({"groupId": group2_id, "limit": 2})).await.unwrap();
    assert_eq!(page["messages"].as_array().unwrap().len(), 2);
    assert_eq!(page["hasMore"], true);
    let older = dispatch(st, "group.messages", json!({"groupId": group2_id, "before": page["messages"][0]["id"], "limit": 5})).await.unwrap();
    assert_eq!(older["messages"].as_array().unwrap().len(), 2);
    assert_eq!(older["messages"][0]["text"], "Created Second from the design preset. It works in Retinue.");
    assert_eq!(dispatch(st, "group.messages", json!({"groupId": group2_id, "before": "bogus"})).await.unwrap_err().1.code, "invalid_argument");
    assert_eq!(dispatch(st, "group.messages", json!({"groupId": "missing"})).await.unwrap_err().1.code, "not_found");

    // Deleting the project archives its groups.
    let project_events = st.db.project_delete(&project_id).unwrap();
    assert!(project_events.iter().any(|event| event["type"] == "group.changed" && event["payload"]["action"] == "projectArchived"));
    let archived_groups = dispatch(st, "group.list", json!({"includeArchived": true})).await.unwrap();
    assert!(archived_groups["groups"].as_array().unwrap().iter().all(|group| group["archived"] == true));
}

#[tokio::test]
async fn named_mention_wakes_only_the_named_member_and_a_reply_never_wakes_another() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let grey = agent(st, "Grey", "ask");
    let mira = agent(st, "Mira", "ask");
    let group = create_group(st, &project_id, "Design", &[ada.clone(), grey.clone(), mira.clone()], Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();

    // Only Grey is named (case-insensitively); the lead is not woken.
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@gReY check the spacing"})).await.unwrap();
    assert_eq!(sent["woken"].as_array().unwrap().len(), 1);
    assert_eq!(sent["woken"][0]["agentId"], grey.as_str());
    assert_eq!(sent["woken"][0]["state"], "started");
    let after = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let grey_session = conversation_of(&after, &grey).expect("Grey's conversation");
    assert!(conversation_of(&after, &ada).is_none(), "the lead was not woken");
    assert!(conversation_of(&after, &mira).is_none());
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;
    let thread = messages(st, &group_id).await;
    let reply = thread.iter().find(|message| message["authorKind"] == "agent").unwrap();
    assert_eq!(reply["agentId"], grey.as_str());
    assert_eq!(reply["agentName"], "Grey");
    assert_eq!(reply["memberSessionId"], grey_session.as_str());
    assert!(reply["turnId"].as_str().is_some());
    assert!(reply["text"].as_str().unwrap().starts_with("handled:"));
    let detail = st.db.session_detail(&grey_session).unwrap();
    assert_eq!(detail["link"], json!({"kind": "group", "groupId": group_id}));
    assert_eq!(detail["projectId"], project_id.as_str());
    assert_eq!(detail["title"], "Design · Grey");
    assert!(Path::new(detail["projectPath"].as_str().unwrap()).is_dir());
    // Owner cannot type into the member's private work conversation.
    let refused = dispatch(st, "session.prompt", json!({"sessionId": grey_session, "text": "hi"})).await.unwrap_err();
    assert_eq!(refused.1.code, "read_only");
    // The reply is in Grey's conversation, but steps and thinking never enter the thread.
    assert_eq!(thread.iter().filter(|message| message["authorKind"] == "agent").count(), 1);

    // Loop breaker: Grey's next reply mentions @Ada and @Mira, and neither is woken.
    f.adapter.set_reply(&grey_session, "@Ada @Mira please take over");
    let before = f.adapter.prompts().len();
    dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Grey one more thing"})).await.unwrap();
    wait_until(|| messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count() >= 2).await;
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let after = f.adapter.prompts();
    assert_eq!(after.len(), before + 1, "only Grey's turn started; the reply woke nobody: {after:?}");
    assert!(after.iter().all(|(session, _)| session == &grey_session));
    assert!(conversation_of(&dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap(), &ada).is_none());
    assert!(conversation_of(&dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap(), &mira).is_none());

    // No mention goes to the lead only.
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "What do you think?"})).await.unwrap();
    assert_eq!(sent["woken"].as_array().unwrap().len(), 1);
    assert_eq!(sent["woken"][0]["agentId"], ada.as_str());
    wait_until(|| messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count() >= 3).await;
    let lead_reply = messages(st, &group_id).await.into_iter().rfind(|message| message["authorKind"] == "agent").unwrap();
    assert_eq!(lead_reply["agentId"], ada.as_str());
    // Both owner messages carry their parsed mentions.
    let thread = messages(st, &group_id).await;
    let owner = thread.iter().find(|message| message["authorKind"] == "owner" && message["text"] == "@gReY check the spacing").unwrap();
    assert_eq!(owner["mentions"], json!([{"kind": "agent", "agentId": grey, "name": "Grey"}]));
}

fn messages_sync(st: &AppState, group_id: &str) -> Vec<Value> {
    st.db.group_messages_page(group_id, None, 200).unwrap().0
}

#[tokio::test]
async fn unknown_and_outsider_mentions_answer_with_system_messages_and_never_guess() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let nova = agent(st, "Nova", "ask");
    let group = create_group(st, &project_id, "Design", std::slice::from_ref(&ada), Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();

    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Nobody please look"})).await.unwrap();
    assert!(sent["woken"].as_array().unwrap().is_empty(), "an unknown name wakes nobody: {sent}");
    assert!(sent["systemMessages"].as_array().unwrap().iter().any(|message| message["text"] == "No employee is named Nobody."));
    assert!(f.adapter.prompts().is_empty(), "nothing started");
    assert!(conversation_of(&dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap(), &ada).is_none());

    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Nova what do you think?"})).await.unwrap();
    assert!(sent["woken"].as_array().unwrap().is_empty(), "a hired employee outside the group is not added or woken");
    assert!(sent["systemMessages"].as_array().unwrap().iter().any(|message| message["text"] == "Nova is not in this group."));
    assert!(f.adapter.prompts().is_empty());
    assert!(st.db.group_get(&group_id).unwrap()["members"].as_array().unwrap().iter().all(|member| member["agentId"] != nova.as_str()));

    // A valid mention in the same message still wakes its member; @everyone is recognized.
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@everyone hi"})).await.unwrap();
    assert_eq!(sent["woken"].as_array().unwrap().len(), 1);
    assert_eq!(sent["woken"][0]["agentId"], ada.as_str());
    assert_eq!(sent["message"]["mentions"], json!([{"kind": "everyone"}]));
}

#[tokio::test]
async fn a_group_without_a_lead_refuses_an_unaddressed_send_but_mentions_work() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let group = create_group(st, &project_id, "Design", std::slice::from_ref(&ada), None).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    assert!(group["leadAgentId"].is_null());

    let refused = dispatch(st, "group.send", json!({"groupId": group_id, "text": "Anyone there?"})).await.unwrap_err();
    assert_eq!(refused.1.code, "conflict");
    assert!(refused.1.message.to_lowercase().contains("no lead"), "{}", refused.1.message);
    assert_eq!(messages(st, &group_id).await.len(), 1, "the refused message was not stored");
    assert!(f.adapter.prompts().is_empty());

    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Ada take this"})).await.unwrap();
    assert_eq!(sent["woken"][0]["agentId"], ada.as_str());
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;

    // Once a lead is chosen, unaddressed messages go to it.
    dispatch(st, "group.setLead", json!({"groupId": group_id, "agentId": ada})).await.unwrap();
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "Now answer this"})).await.unwrap();
    assert_eq!(sent["woken"][0]["agentId"], ada.as_str());
    wait_until(|| messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count() >= 2).await;
}

#[tokio::test]
async fn pass_reply_posts_nothing_and_member_conversations_are_reused() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let group = create_group(st, &project_id, "Design", std::slice::from_ref(&ada), Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Ada first"})).await.unwrap();
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let ada_session = conversation_of(&detail, &ada).unwrap();
    assert_eq!(messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count(), 1);

    // (pass) posts nothing, and the member's conversation is the same one.
    f.adapter.set_reply(&ada_session, "(pass)");
    let before_agents = messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count();
    dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Ada anything to add?"})).await.unwrap();
    wait_until(|| f.adapter.prompts_for(&ada_session).len() == 2).await;
    wait_idle(st, &ada_session).await;
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let agents_after = messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count();
    assert_eq!(agents_after, before_agents, "(pass) must post nothing");
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    assert_eq!(conversation_of(&detail, &ada), Some(ada_session.clone()), "the same group conversation is reused");
    assert_eq!(detail["group"]["members"][0]["conversationId"], ada_session.as_str());
    let prompts = f.adapter.prompts_for(&ada_session);
    assert_eq!(prompts.len(), 2);
    assert!(prompts[1].contains("anything to add?"));
}

#[tokio::test]
async fn everyone_wakes_every_member_once_at_most_four_at_a_time_and_queues_the_rest_in_order() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let names = ["Ada", "Grey", "Mira", "Wu", "Fifi", "Rio"];
    let mut ids = Vec::new();
    for name in names {
        ids.push(agent(st, name, "ask"));
    }
    let group = create_group(st, &project_id, "Design", &ids, Some(&ids[0])).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    f.adapter.hold(true);
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@everyone is the pricing page clear?"})).await.unwrap();
    let woken = sent["woken"].as_array().unwrap();
    assert_eq!(woken.len(), 6, "@everyone wakes every member once");
    let states: Vec<&str> = woken.iter().map(|row| row["state"].as_str().unwrap()).collect();
    assert_eq!(states, vec!["started", "started", "started", "started", "queued", "queued"]);
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let sessions: Vec<String> = ids.iter().map(|id| conversation_of(&detail, id).unwrap()).collect();
    wait_until(|| f.adapter.prompts().len() == 4).await;
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    let prompts = f.adapter.prompts();
    assert_eq!(prompts.len(), 4, "at most four turns started: {prompts:?}");
    assert_eq!(prompts.iter().map(|(session, _)| session.clone()).collect::<Vec<_>>(), sessions[..4].to_vec(), "the roster order starts first");
    // The two waiting members show `queued` in group.get.
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let state_of = |agent_id: &str| detail["group"]["members"].as_array().unwrap().iter().find(|member| member["agentId"] == agent_id).unwrap()["state"].as_str().unwrap().to_owned();
    assert_eq!(state_of(&ids[4]), "queued");
    assert_eq!(state_of(&ids[5]), "queued");
    assert_ne!(state_of(&ids[0]), "queued");

    // Finish the first member's turn: the fifth member starts next, in roster order.
    f.adapter.finish(&sessions[0], "Clear to me.").await;
    wait_until(|| f.adapter.prompts().len() == 5).await;
    let prompts = f.adapter.prompts();
    assert_eq!(prompts[4].0, sessions[4], "the fifth member (roster order) starts after the first finishes");
    assert!(prompts[4].1.contains("pricing page clear?"), "the queued member got the trigger: {}", prompts[4].1);

    // Finish the second member's turn: the sixth member starts.
    f.adapter.finish(&sessions[1], "Looks fine.").await;
    wait_until(|| f.adapter.prompts().len() == 6).await;
    let prompts = f.adapter.prompts();
    assert_eq!(prompts[5].0, sessions[5]);
    for session in &sessions[2..] {
        f.adapter.finish(session, "Done.").await;
    }
    wait_until(|| messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count() == 6).await;
    assert_eq!(messages_sync(st, &group_id).iter().filter(|message| message["authorKind"] == "agent").count(), 6, "each member posted once");
}

#[tokio::test]
async fn a_member_sees_only_the_trigger_and_unseen_messages_capped_at_twelve_and_four_thousand_chars() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let other_project = project(st, "Website", &f);
    let ada = agent(st, "Ada", "ask");
    let grey = agent(st, "Grey", "ask");
    let group = create_group(st, &project_id, "Design", &[ada.clone(), grey.clone()], Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    let other = create_group(st, &other_project, "Launch", std::slice::from_ref(&grey), Some(&grey)).await;
    let other_id = other["id"].as_str().unwrap().to_owned();
    st.db.group_message_add(&other_id, "owner", None, "other-group-secret", &json!([]), None, None).unwrap();

    // Seed fifteen earlier messages straight into the thread, one of them long;
    // the window may only carry the last twelve, each clipped to 4,000 characters.
    let long_text = "x".repeat(5_000);
    for index in 1..=15 {
        let text = if index == 14 { long_text.clone() } else { format!("old-{index}") };
        st.db.group_message_add(&group_id, "owner", None, &text, &json!([]), None, None).unwrap();
    }
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Ada the trigger"})).await.unwrap();
    let trigger_seq = sent["message"]["seq"].as_i64().unwrap();
    let _ = trigger_seq;
    wait_until(|| f.adapter.prompts().len() == 1).await;
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let ada_session = conversation_of(&detail, &ada).unwrap();
    let prompt = f.adapter.prompts_for(&ada_session)[0].clone();
    assert!(prompt.contains("the trigger"), "the triggering message is always present");
    assert!(prompt.contains("(answer this)"));
    assert!(prompt.contains("old-15") && prompt.contains("old-5"), "the newest messages are included: {prompt}");
    assert!(!prompt.contains("old-4") && !prompt.contains("old-1\n"), "only the last twelve messages are sent: {prompt}");
    assert!(!prompt.contains("other-group-secret"), "another group's text never enters the prompt");
    assert!(prompt.contains(&"x".repeat(4_000)), "a long message keeps its first 4000 characters");
    assert!(!prompt.contains(&"x".repeat(4_001)), "each message is clipped to 4000 characters");
    let message_lines = prompt.lines().filter(|line| line.starts_with('[')).count();
    assert_eq!(message_lines, 12, "the window holds the triggering message plus the unseen messages, capped at 12: {prompt}");
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;

    // Next turn: only messages after the previous trigger are unseen.
    dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Ada second trigger"})).await.unwrap();
    wait_until(|| f.adapter.prompts_for(&ada_session).len() == 2).await;
    let second = f.adapter.prompts_for(&ada_session)[1].clone();
    assert!(second.contains("second trigger"));
    assert!(second.contains("handled:"), "the member's own earlier reply is unseen history for the next turn: {second}");
    assert!(!second.contains("old-15"), "messages the member already saw are not resent: {second}");
    assert!(!second.contains("first trigger"), "the previous trigger was already seen");
    let message_lines = second.lines().filter(|line| line.starts_with('[')).count();
    assert_eq!(message_lines, 2, "one earlier reply plus the new trigger: {second}");
}

#[tokio::test]
async fn a_group_turn_runs_at_auto_even_when_the_bot_is_bypass_and_offers_stay_cards() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ceo = agent(st, "Rio", "bypass");
    assert_eq!(st.db.agent_get(&ceo).unwrap()["approvalMode"], "bypass");
    let group = create_group(st, &project_id, "Design", std::slice::from_ref(&ceo), Some(&ceo)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    dispatch(st, "group.send", json!({"groupId": group_id, "text": "@Rio ship it"})).await.unwrap();
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let session_id = conversation_of(&detail, &ceo).unwrap();
    let session = st.db.session_detail(&session_id).unwrap();
    assert_eq!(session["link"]["kind"], "group");
    assert_eq!(session["modelLock"]["approvalMode"], "auto", "the group session is pinned at Auto even for a bypass bot");
    assert_eq!(crate::approval_mode_for_session(st, &session), retinue_agent_core::ApprovalMode::Auto);
    let preflight = f.adapter.preflight.lock().unwrap().clone();
    assert!(!preflight.is_empty(), "the turn ran a preflight");
    assert!(preflight.iter().all(|options| options.approval_mode == retinue_agent_core::ApprovalMode::Auto), "every turn preflight in a group is Auto");

    // Even a lock forced to bypass cannot widen a group conversation, and its
    // proposals (a hire, a merge) always wait as cards.
    st.db.set_session_model_lock(&session_id, &json!({"model": null, "thinking": null, "approvalMode": "bypass"})).unwrap();
    let session = st.db.session_detail(&session_id).unwrap();
    assert_eq!(session["modelLock"]["approvalMode"], "bypass");
    assert_eq!(crate::exec_options_for_session(st, &session).unwrap().approval_mode, retinue_agent_core::ApprovalMode::Auto);
    assert!(!crate::proposals::full_access_applies(st, &session, "hire"));
    assert!(!crate::proposals::full_access_applies(st, &session, "merge"));
    let agent_value = st.db.agent_get(&ceo).unwrap();
    let recorded = crate::proposals::create_proposal(st, &session_id, &agent_value, "hire", json!({"agentId": "candidate"}), "Hire Nova".into(), None).await.unwrap();
    assert!(matches!(recorded, crate::proposals::Recorded::Waiting { .. }), "a hire offer stays a card");
    let merge = crate::proposals::create_proposal(st, &session_id, &agent_value, "merge", json!({"action": "merge"}), "Merge the change".into(), None).await.unwrap();
    assert!(matches!(merge, crate::proposals::Recorded::Waiting { .. }), "a merge offer stays a card");
    let pending = st.db.proposals_pending().unwrap();
    assert!(pending.iter().any(|proposal| proposal["kind"] == "hire"));
    assert!(pending.iter().any(|proposal| proposal["kind"] == "merge"));
}

#[tokio::test]
async fn a_remote_device_may_send_plainly_but_everyone_is_refused() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let group = create_group(st, &project_id, "Design", std::slice::from_ref(&ada), Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    let refused = crate::router::dispatch_as(crate::router::DispatchOrigin::Remote, st, "group.send", json!({"groupId": group_id, "text": "@everyone status?"})).await.unwrap_err();
    assert_eq!(refused.1.code, "forbidden_remote");
    assert!(!messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "owner"), "nothing was stored for the refused send");
    let allowed = crate::router::dispatch_as(crate::router::DispatchOrigin::Remote, st, "group.send", json!({"groupId": group_id, "text": "@Ada status?"})).await;
    assert!(allowed.is_ok(), "a plain mention send from a device is allowed: {allowed:?}");
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;
    // The same tier rows the gateway reads.
    assert_eq!(crate::remote::policy::rule_for("group.list").map(|rule| rule.min_tier), Some(Some(crate::remote::policy::Tier::Viewer)));
    assert_eq!(crate::remote::policy::rule_for("group.send").map(|rule| rule.min_tier), Some(Some(crate::remote::policy::Tier::Chat)));
    assert_eq!(crate::remote::policy::rule_for("group.create").map(|rule| rule.min_tier), Some(None));
}

#[tokio::test]
async fn removing_a_member_stops_or_lets_finish_and_clears_a_lead() {
    let f = fixture().await;
    let st = &f.st;
    let project_id = project(st, "Retinue", &f);
    let ada = agent(st, "Ada", "ask");
    let grey = agent(st, "Grey", "ask");
    let group = create_group(st, &project_id, "Design", &[ada.clone(), grey.clone()], Some(&ada)).await;
    let group_id = group["id"].as_str().unwrap().to_owned();
    f.adapter.hold(true);
    let sent = dispatch(st, "group.send", json!({"groupId": group_id, "text": "@everyone hold on"})).await.unwrap();
    assert_eq!(sent["woken"].as_array().unwrap().len(), 2);
    wait_until(|| f.adapter.prompts().len() == 2).await;
    let detail = dispatch(st, "group.get", json!({"groupId": group_id})).await.unwrap();
    let ada_session = conversation_of(&detail, &ada).unwrap();
    let grey_session = conversation_of(&detail, &grey).unwrap();

    let removed = dispatch(st, "group.members.remove", json!({"groupId": group_id, "agentId": ada, "mode": "stop"})).await.unwrap()["group"].clone();
    assert_eq!(removed["members"].as_array().unwrap().len(), 1);
    assert!(removed["leadAgentId"].is_null(), "removing the lead clears the lead");
    wait_until(|| f.adapter.cancels.lock().unwrap().iter().any(|session| session == &ada_session)).await;
    wait_idle(st, &ada_session).await;
    assert!(messages_sync(st, &group_id).iter().all(|message| message["authorKind"] != "agent" || message["agentId"] != ada.as_str()), "a stopped member posts no reply");

    let removed = dispatch(st, "group.members.remove", json!({"groupId": group_id, "agentId": grey, "mode": "finish"})).await.unwrap()["group"].clone();
    assert!(removed["members"].as_array().unwrap().is_empty());
    f.adapter.finish(&grey_session, "Finished anyway.").await;
    wait_until(|| messages_sync(st, &group_id).iter().any(|message| message["authorKind"] == "agent")).await;
    let reply = messages_sync(st, &group_id).into_iter().find(|message| message["authorKind"] == "agent").unwrap();
    assert_eq!(reply["agentId"], grey.as_str(), "an in-flight reply from a removed member still lands");
    assert_eq!(reply["memberSessionId"], grey_session.as_str());
    // Removing somebody no longer in the group changes nothing.
    let again = dispatch(st, "group.members.remove", json!({"groupId": group_id, "agentId": grey})).await.unwrap()["group"].clone();
    assert!(again["members"].as_array().unwrap().is_empty());
}
