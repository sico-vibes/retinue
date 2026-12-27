//! The outside agents' tools of 22 December 2026: search and description of the
//! app's actions, the friendly tools and their levels, the pause, the change
//! events and what they may hold, errors with a next step, and the list's size.

use super::*;

/// Every call through here is boxed: the dispatch future is large in a debug
/// build, and a test makes many of them.
async fn ask(st: &AppState, name: &str, args: Value) -> (bool, Value) {
    let reply = raw_tool(st, name, args).await;
    (reply["isError"] == true, if reply["structuredContent"].is_null() { reply["content"][0]["text"].clone() } else { reply["structuredContent"].clone() })
}

async fn level(st: &AppState, tier: &str) {
    rpc(st, "external.setTier", &json!({"tier": tier, "confirm": true})).await.unwrap();
}

/// A quiet conversation of the employee's, made without any tool.
fn opened(c: &Ctx) -> String {
    let id = format!("tools-{}", uuid::Uuid::new_v4());
    c.st.db.create_session_for_agent(&id, "ext-rt", "codex", &c.dir.to_string_lossy(), "Morning notes", Some(&c.agent)).unwrap();
    id
}

/// The live events of one kind sent since the last look.
fn sent(c: &mut Ctx, kind: &str) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(event) = c.events.try_recv() { if event.event_type == kind { out.push(event.payload); } }
    out
}

fn stored(st: &AppState, kind: &str) -> Vec<Value> {
    st.db.events_of_kinds(Some(0), &[kind], 2_000).unwrap().into_iter().map(|row| row["payload"].clone()).collect()
}

/// Whether `value` fits the parts of JSON Schema the catalogue uses.
fn fits(schema: &Value, value: &Value, at: &str) -> Result<(), String> {
    let is = |kind: &str| match kind {
        "object" => value.is_object(), "array" => value.is_array(), "string" => value.is_string(), "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(), "number" => value.is_number(), "null" => value.is_null(), other => panic!("unknown type {other}"),
    };
    let right = match &schema["type"] {
        Value::String(kind) => is(kind),
        Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).any(is),
        _ => true,
    };
    if !right { return Err(format!("{at} is {value}, not {}", schema["type"])); }
    for key in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if value.get(key).is_none() { return Err(format!("{at}.{key} is missing")); }
    }
    if let (Some(properties), Some(object)) = (schema["properties"].as_object(), value.as_object()) {
        for (key, schema) in properties { if let Some(value) = object.get(key) { fits(schema, value, &format!("{at}.{key}"))?; } }
    }
    if let (Some(items), Some(rows)) = (schema.get("items"), value.as_array()) {
        for (index, row) in rows.iter().enumerate() { fits(items, row, &format!("{at}[{index}]"))?; }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The list

#[tokio::test]
async fn every_tool_has_a_title_marks_and_a_place_and_the_list_stays_small() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    // What a client pays for before it does anything: 18 KB to look, 28 KB for
    // everything, with no computer linked.
    let size = |tier: Tier| Value::Array(catalog::list(tier, false, false)).to_string().len();
    assert!(size(Tier::Viewer) <= 18 * 1024, "the Viewer list is {} bytes", size(Tier::Viewer));
    assert!(size(Tier::Owner) <= 28 * 1024, "the Owner list is {} bytes", size(Tier::Owner));
    for tool in catalog::list(Tier::Owner, true, true) {
        let name = tool["name"].as_str().unwrap();
        assert!(tool["title"].as_str().is_some_and(|title| !title.is_empty()), "{name} has no title");
        let marks = &tool["annotations"];
        assert!(marks["readOnlyHint"].is_boolean() && marks["openWorldHint"].is_boolean(), "{name}: {marks}");
        assert_eq!(marks["destructiveHint"].is_boolean(), marks["readOnlyHint"] == false, "{name}: a tool that writes says whether it can take something away");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false, "{name}");
    }
    for (name, read) in [("get_status", true), ("wait_for_turn", true), ("send_message", false), ("stop_turn", false), ("retinue_call", false), ("show_in_app", false)] {
        assert_eq!(catalog::find(name).unwrap().reads_only(), read, "{name}");
    }
    // Each level has everything the one below has.
    let names = |tier: Tier, linked: bool| catalog::list(tier, false, linked).iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    for (low, high) in [(Tier::Viewer, Tier::Chat), (Tier::Chat, Tier::Operator), (Tier::Operator, Tier::Owner)] {
        let high = names(high, true);
        for name in names(low, true) { assert!(high.contains(&name), "{name} is lost at a higher level"); }
    }
    // C-41: the worktree option had been lost at the highest level.
    for (tier, offered) in [(Tier::Chat, false), (Tier::Operator, true), (Tier::Owner, true)] {
        let list = catalog::list(tier, false, false);
        let send = list.iter().find(|tool| tool["name"] == "send_message").unwrap();
        assert_eq!(send["inputSchema"]["properties"].get("worktree").is_some(), offered, "{tier:?}");
    }
    // C-53: another computer's tools are listed only while one is linked, and
    // `machineId` with them. A name that is not listed still answers.
    assert!(!names(Tier::Owner, false).iter().any(|name| name.contains("machine")));
    assert!(names(Tier::Viewer, true).contains(&"list_machines".to_owned()));
    let linked = catalog::list(Tier::Chat, false, true);
    assert!(linked.iter().find(|tool| tool["name"] == "steer").unwrap()["inputSchema"]["properties"].get("machineId").is_some());
    for (old, listed) in catalog::ALIASES {
        assert_eq!(catalog::find(old).unwrap().name, listed);
        assert!(!names(Tier::Owner, true).contains(&old.to_owned()), "{old} is an older name");
        assert!(mcp_tool_names().contains(&old.to_owned()), "{old} stays on the telemetry list");
    }
    assert_eq!(ask(st, "list_machines", json!({})).await, (false, json!({"machines": []})));
    // The machine tool behind an ordinary one never needs less than it.
    for (near, fresh) in [("list_conversations", false), ("read_conversation", false), ("send_message", false), ("send_message", true), ("steer", false), ("stop_turn", false), ("wait_for_turn", false)] {
        let far = catalog::find(catalog::far_tool(near, fresh).unwrap()).unwrap();
        assert_eq!((far.needs, far.reads_only()), (catalog::find(near).unwrap().needs, catalog::find(near).unwrap().reads_only()), "{near}");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn an_older_name_and_the_older_id_words_still_work() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let old = raw_tool(st, "list_bots", json!({})).await;
    let new = raw_tool(st, "list_employees", json!({})).await;
    assert_eq!(old["content"], new["content"]);
    assert_eq!(new["structuredContent"]["total"], 1, "a list is an object with its rows in items");
    assert_eq!(new["structuredContent"]["items"][0]["name"], "Scout");
    for key in ["botId", "employeeId"] {
        let (error, sent) = ask(st, "send_message", json!({key: c.agent, "text": "hello", "newConversation": true})).await;
        assert!(!error, "{key}: {sent}");
        let (error, renamed) = ask(st, "update_employee", json!({key: c.agent, "role": key})).await;
        assert!(!error, "{key}: {renamed}");
        assert_eq!(renamed["role"], key);
        let (_, listed) = ask(st, "list_conversations", json!({key: c.agent})).await;
        assert!(listed["total"].as_u64().unwrap() >= 1);
        assert_eq!((&listed["items"][0]["botId"], &listed["items"][0]["employeeId"]), (&json!(c.agent), &json!(c.agent)));
        assert_eq!(ask(st, "list_conversations", json!({key: "nobody"})).await.1["total"], 0, "{key} narrows the list");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// Finding and describing actions

#[tokio::test]
async fn find_actions_shows_the_level_an_action_needs_and_never_an_excluded_one() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    let (error, found) = ask(st, "find_actions", json!({"query": "conversation rename"})).await;
    assert!(!error, "{found}");
    assert_eq!(found["actions"][0]["action"], "session.rename", "{found}");
    assert_eq!((&found["actions"][0]["level"], &found["actions"][0]["allowed"]), (&json!("operator"), &json!(false)));
    let (_, reads) = ask(st, "find_actions", json!({"query": "list conversations"})).await;
    assert!(reads["actions"].as_array().unwrap().iter().any(|row| row["action"] == "session.list" && row["allowed"] == true), "{reads}");
    let (_, few) = ask(st, "find_actions", json!({"limit": 3})).await;
    assert_eq!(few["actions"].as_array().unwrap().len(), 3);
    assert!(few["total"].as_u64().unwrap() > 200, "the total counts what the limit left out");
    let (_, deletes) = ask(st, "find_actions", json!({"query": "delete conversation"})).await;
    assert!(deletes["actions"].as_array().unwrap().iter().any(|row| row["action"] == "session.delete" && row["asksOwner"] == true), "{deletes}");
    for query in ["reveal vault", "external rotate", "attention focus", "pause agents"] {
        let (_, found) = ask(st, "find_actions", json!({"query": query, "limit": 50})).await;
        for row in found["actions"].as_array().unwrap() {
            assert!(crate::agent_actions::row(row["action"].as_str().unwrap()).unwrap().allowed(), "{query}: {row}");
        }
    }
    let (_, none) = ask(st, "find_actions", json!({"query": "zzqqxx"})).await;
    assert_eq!(none["total"], 0);
    assert!(none["hint"].is_string());
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn describe_action_gives_the_fields_or_says_they_are_not_described() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    let (error, rename) = ask(st, "describe_action", json!({"action": "session.rename"})).await;
    assert!(!error, "{rename}");
    assert_eq!((&rename["described"], &rename["allowed"], &rename["level"]), (&json!(true), &json!(false), &json!("operator")));
    assert!(rename["params"]["properties"]["title"].is_object(), "{rename}");
    let bare = crate::agent_actions::listed().iter().find(|row| !crate::agent_actions::described().contains_key(row.method)).unwrap();
    let (error, undescribed) = ask(st, "describe_action", json!({"action": bare.method})).await;
    assert!(!error);
    assert_eq!((&undescribed["described"], &undescribed["params"]), (&json!(false), &Value::Null));
    assert!(undescribed["note"].as_str().unwrap().contains("not described"));
    let (error, excluded) = ask(st, "describe_action", json!({"action": "attention.focus"})).await;
    assert!(error);
    assert_eq!(excluded["reason"], "excluded_action", "C-07: focusing silences the owner, so no agent may claim it");
    let (error, unknown) = ask(st, "describe_action", json!({"action": "sesion.renam"})).await;
    assert!(error);
    assert_eq!(unknown["reason"], "not_found");
    assert!(unknown["nearest"].as_array().unwrap().iter().any(|row| row["name"] == "session.rename"), "{unknown}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The described parameters are the handlers' own: every name is read in the
/// files the row names, and a required one that is missing is refused.
#[tokio::test]
async fn a_described_parameter_is_one_the_handler_reads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let listed: Vec<&str> = crate::agent_actions::listed().iter().map(|row| row.method).collect();
    for (action, known) in crate::agent_actions::described() {
        assert!(listed.contains(&action.as_str()), "{action} is described but is not an allowed action");
        assert_eq!(known.params["type"], "object", "{action}");
        assert!(!known.source.is_empty(), "{action} names no source");
        let source: String = known.source.iter().map(|file| std::fs::read_to_string(root.join(file)).unwrap_or_else(|error| panic!("{action}: {file}: {error}"))).collect();
        let properties = known.params["properties"].as_object().unwrap();
        for name in properties.keys() { assert!(source.contains(&format!("\"{name}\"")), "{action}: no handler reads {name}"); }
        for name in known.params["required"].as_array().into_iter().flatten().filter_map(Value::as_str) { assert!(properties.contains_key(name), "{action}: {name} is required and not described"); }
        for other in &known.see_also { assert!(listed.contains(&other.as_str()), "{action} points at {other}"); }
        for name in known.example.as_object().into_iter().flatten().map(|(name, _)| name) { assert!(properties.contains_key(name), "{action}: the example uses {name}"); }
    }
    let c = fixture("operator", false).await;
    level(&c.st, "owner").await;
    for (action, known) in crate::agent_actions::described() {
        if known.params["required"].as_array().is_none_or(Vec::is_empty) { continue; }
        // A deletion asks the owner before its handler reads anything.
        if crate::agent_actions::row(action).unwrap().asks_first() { continue; }
        let (error, answer) = call(&c.st, action, json!({})).await;
        assert!(error, "{action} accepts nothing at all, so nothing in it is required: {answer}");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// The friendly tools

#[tokio::test]
async fn each_friendly_tool_needs_its_level() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    for (name, tier) in [
        ("find_actions", Tier::Viewer), ("describe_action", Tier::Viewer), ("get_usage", Tier::Viewer), ("what_changed", Tier::Viewer), ("show_in_app", Tier::Chat),
        // C-40: starting work is more than looking.
        ("continue_when_done", Tier::Chat), ("hire_employee", Tier::Operator), ("add_task", Tier::Operator), ("add_schedule", Tier::Operator), ("settings_describe", Tier::Owner),
    ] {
        assert_eq!(catalog::find(name).unwrap().needs, tier, "{name}");
        if tier == Tier::Viewer { continue; }
        let below = match tier { Tier::Chat => "viewer", Tier::Operator => "chat", _ => "operator" };
        level(st, below).await;
        let reply = raw_tool(st, name, json!({})).await;
        assert_eq!(reply["isError"], true);
        assert_eq!(reply["structuredContent"]["reason"], "not_allowed_at_level", "{name}: {reply}");
        assert!(reply["structuredContent"]["remediation"].as_str().unwrap().contains("level"), "{name}: {reply}");
        assert_eq!(reply["content"][0]["text"], needs(tier));
    }
    // Under each friendly tool is an action with the same level, so the tool is
    // never a wider way in.
    for (tool, action) in [("hire_employee", "project.hire"), ("add_task", "task.create"), ("add_task", "task.dispatch"), ("add_schedule", "automation.create"), ("get_usage", "quota.list"), ("settings_describe", "settings.set")] {
        assert_eq!(Some(catalog::find(tool).unwrap().needs), crate::agent_actions::row(action).unwrap().level, "{tool} and {action}");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn hire_employee_takes_a_role_and_hires_as_the_window_does() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let preset = &crate::presets::presets()[0];
    let (error, hired) = ask(st, "hire_employee", json!({"presetId": preset.id})).await;
    assert!(!error, "{hired}");
    assert_eq!((&hired["created"], &hired["conversationId"]), (&json!(true), &Value::Null));
    assert_eq!(hired["employee"]["approvalMode"], "auto", "a ready-made employee starts on Auto-approve (owner, 26 December 2026)");
    let (_, again) = ask(st, "hire_employee", json!({"role": preset.role})).await;
    assert_eq!((&again["created"], &again["employee"]["id"]), (&json!(false), &hired["employee"]["id"]), "someone already hired is returned as they are");
    // Several people fit a word like this one: they are named and nobody is chosen.
    let before = st.db.agent_list(false, None).unwrap().len();
    let (error, unclear) = ask(st, "hire_employee", json!({"role": "engineer"})).await;
    assert!(error, "{unclear}");
    for bad in [json!({}), json!({"role": "x", "presetId": preset.id}), json!({"presetId": "nobody"}), json!({"role": "zzqqxx"}), json!({"presetId": crate::presets::presets()[1].id, "projectId": "nowhere"})] {
        assert!(ask(st, "hire_employee", bad.clone()).await.0, "{bad}");
    }
    assert_eq!(st.db.agent_list(false, None).unwrap().len(), before, "a refused hire makes nobody");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn add_task_puts_a_task_on_the_board_and_starts_it_only_when_asked() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, added) = ask(st, "add_task", json!({"title": "Fix login", "brief": "It fails.", "doneWhen": "Tests pass."})).await;
    assert!(!error, "{added}");
    assert_eq!(added["state"], "on the board");
    let task = st.db.task_get(added["task"]["id"].as_str().unwrap()).unwrap();
    assert_eq!((task["title"].as_str(), task["doneGoal"].as_str()), (Some("Fix login"), Some("Tests pass.")));
    assert!(task["assigneeAgentId"].as_str().is_none_or(str::is_empty));
    let (error, started) = ask(st, "add_task", json!({"title": "Now", "brief": "Do it.", "employeeId": c.agent, "startNow": true})).await;
    assert!(!error, "{started}");
    assert_eq!(started["task"]["employeeId"], json!(c.agent));
    assert!(matches!(started["state"].as_str(), Some("started" | "queued")), "{started}");
    let count = st.db.task_list(None, None, None, None).unwrap().len();
    for bad in [json!({"brief": "x"}), json!({"title": "x"}), json!({"title": "x", "brief": "y", "startNow": true}), json!({"title": "x", "brief": "y", "employeeId": c.agent}), json!({"title": "x", "brief": "y", "employeeId": "nobody", "startNow": true})] {
        assert!(ask(st, "add_task", bad.clone()).await.0, "{bad}");
    }
    assert_eq!(st.db.task_list(None, None, None, None).unwrap().len(), count, "a refused task is not left on the board");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn add_schedule_reads_plain_words_and_never_gives_full_access() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, added) = ask(st, "add_schedule", json!({"employeeId": c.agent, "prompt": "Read the news.", "when": "every weekday at 09:00", "timeZone": "Europe/London"})).await;
    assert!(!error, "{added}");
    assert_eq!(added["nextRuns"].as_array().unwrap().len(), 3);
    assert!(added["nextRuns"][0].as_str().unwrap().contains("T09:00:00"), "{added}");
    let stored = st.db.automation_get(added["schedule"]["id"].as_str().unwrap()).unwrap();
    assert_eq!((stored["approvalMode"].as_str(), stored["enabled"].as_bool()), (Some("plan"), Some(true)), "read only unless it says otherwise");
    let (_, safe) = ask(st, "add_schedule", json!({"employeeId": c.agent, "prompt": "Tidy.", "when": {"cron": "0 9 * * 1", "timeZone": "Europe/London"}, "mode": "safe"})).await;
    assert_eq!(st.db.automation_get(safe["schedule"]["id"].as_str().unwrap()).unwrap()["approvalMode"], "auto");
    let count = st.db.automation_list(None).unwrap().len();
    for bad in [json!({"when": "now and then"}), json!({"when": "every day at 9", "timeZone": "Mars/Base"}), json!({"when": "every day at 9", "mode": "bypass"}), json!({"when": "every day at 9", "employeeId": "nobody"}), json!({"when": "2020-01-01T00:00:00Z"})] {
        let mut args = json!({"employeeId": c.agent, "prompt": "x", "timeZone": "Europe/London"});
        for (key, value) in bad.as_object().unwrap() { args[key.as_str()] = value.clone(); }
        assert!(ask(st, "add_schedule", args.clone()).await.0, "{args}");
    }
    assert_eq!(st.db.automation_list(None).unwrap().len(), count);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn get_usage_says_what_was_read_and_null_for_what_was_not() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    st.db.save_quota_snapshot("claude", "", "rt", &json!({"provider": "claude", "windows": [{"id": "five", "label": "5-hour", "kind": "session", "usedPercent": 31.0, "remainingPercent": 69.0, "resetsAt": "2026-12-22T15:20:00Z"}]}), "2026-12-22T12:00:00Z").unwrap();
    st.db.record_quota_failure("codex", "", "rt2", "2026-12-22T12:00:00Z", 1, "2026-12-22T12:10:00Z", "signed_out").unwrap();
    let (error, usage) = ask(st, "get_usage", json!({})).await;
    assert!(!error, "{usage}");
    let rows = usage["items"].as_array().unwrap();
    let claude = rows.iter().find(|row| row["provider"] == "claude").unwrap();
    assert_eq!((claude["leftPercent"].as_f64(), claude["window"].as_str(), claude["resetsAt"].as_str()), (Some(69.0), Some("5-hour"), Some("2026-12-22T15:20:00Z")));
    let codex = rows.iter().find(|row| row["provider"] == "codex").unwrap();
    assert_eq!((&codex["leftPercent"], &codex["problem"]), (&Value::Null, &json!("signed_out")), "an unread limit is unknown, never zero");
    let (_, one) = ask(st, "get_usage", json!({"provider": "claude"})).await;
    assert!(one["items"].as_array().unwrap().iter().all(|row| row["provider"] == "claude"));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn show_in_app_points_without_opening_and_stops_after_five() {
    let mut c = fixture("chat", false).await;
    let st = c.st.clone();
    let session = opened(&c);
    sent(&mut c, "");
    let (error, answer) = ask(&st, "show_in_app", json!({"open": {"conversationId": session}, "why": "This one needs a decision."})).await;
    assert!(!error, "{answer}");
    let notices = sent(&mut c, "attention.show");
    assert_eq!(notices.len(), 1);
    assert_eq!((&notices[0]["open"], &notices[0]["why"]), (&json!({"conversationId": session}), &json!("This one needs a decision.")));
    // The words are for the owner's eyes now: neither log keeps them.
    let kept = format!("{:?}{:?}", stored(&st, "attention.show.sent"), st.db.mcp_usage_recent(50).unwrap());
    assert!(!kept.contains("needs a decision") && stored(&st, "attention.show").is_empty(), "{kept}");
    assert!(sent(&mut c, "external.activity.added").is_empty(), "a notice changes nothing");
    for bad in [
        json!({"open": {"page": "vault"}, "why": "x"}), json!({"open": {"conversationId": "nowhere"}, "why": "x"}), json!({"open": {"page": "tasks", "taskId": "t"}, "why": "x"}), json!({"open": {}, "why": "x"}),
        json!({"open": {"url": "https://example.com"}, "why": "x"}), json!({"open": {"page": "tasks"}}), json!({"open": {"page": "tasks"}, "why": "x".repeat(121)}),
    ] {
        assert!(ask(&st, "show_in_app", bad.clone()).await.0, "{bad}");
    }
    for _ in 0..4 { assert!(!ask(&st, "show_in_app", json!({"open": {"page": "tasks"}, "why": "Look."})).await.0, "a refused notice does not count"); }
    let (error, full) = tool(&st, "show_in_app", json!({"open": {"page": "tasks"}, "why": "Look."})).await;
    assert!(error && full.as_str().unwrap().contains("this hour"), "{full}");
    assert_eq!(sent(&mut c, "attention.show").len(), 4);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn what_changed_carries_on_from_its_cursor_without_any_words() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    let session = opened(&c);
    let (_, first) = ask(st, "what_changed", json!({})).await;
    let cursor = first["cursor"].as_str().unwrap().to_owned();
    st.emit("turn.error", json!({"sessionId": session, "message": "private words", "detail": "/home/someone/secret-plan"})).await;
    st.emit("permission.requested", json!({"id": "q1", "sessionId": session, "kind": "question", "title": "private question"})).await;
    st.emit("message.completed", json!({"sessionId": session, "text": "private reply"})).await;
    let (error, next) = ask(st, "what_changed", json!({"since": cursor})).await;
    assert!(!error, "{next}");
    let kinds: Vec<&str> = next["events"].as_array().unwrap().iter().filter_map(|row| row["kind"].as_str()).collect();
    assert_eq!(kinds, ["failed", "question"]);
    assert_eq!((next["events"][0]["employee"].as_str(), next["events"][0]["conversationId"].as_str()), (Some("Scout"), Some(session.as_str())));
    assert!(!next["events"].to_string().contains("private") && !next["events"].to_string().contains("secret-plan"), "{next}");
    let (_, quiet) = ask(st, "what_changed", json!({"since": next["cursor"]})).await;
    assert_eq!(quiet["events"], json!([]));
    // A limit leaves the rest for the next call and loses nothing.
    let (_, one) = ask(st, "what_changed", json!({"since": cursor, "limit": 1})).await;
    assert_eq!((one["events"].as_array().unwrap().len(), &one["more"]), (1, &json!(true)));
    assert_eq!(ask(st, "what_changed", json!({"since": one["cursor"]})).await.1["events"][0]["kind"], "question");
    assert!(ask(st, "what_changed", json!({"since": "yesterday"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// C-46: a question blocks work as surely as an approval, and an agent sees it.
#[tokio::test]
async fn status_names_what_waits_for_the_owner_and_who_may_answer() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let session = opened(&c);
    for (id, kind) in [("card-a", "shell"), ("card-q", "question")] {
        st.db.insert_permission(id, &session, "req", "Run the tests", Some("npm test"), &["allow".to_owned(), "deny".to_owned()], &json!({}), &json!({"kind": kind})).unwrap();
        st.emit("permission.requested", json!({"id": id, "sessionId": session, "kind": kind})).await;
    }
    let (_, status) = ask(st, "get_status", json!({})).await;
    let rows = status["needsOwner"].as_array().unwrap();
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
    assert_eq!((&row("card-a")["kind"], &row("card-q")["kind"]), (&json!("approval"), &json!("question")));
    assert!(row("card-q")["since"].is_string(), "{status}");
    assert_eq!(row("card-a")["canAnswer"], false, "answering needs the Operator level");
    assert_eq!(status["pendingApprovals"], 1, "the older count is unchanged");
    level(st, "operator").await;
    let (_, status) = ask(st, "get_status", json!({})).await;
    let can: Vec<(&str, bool)> = status["needsOwner"].as_array().unwrap().iter().map(|row| (row["id"].as_str().unwrap(), row["canAnswer"] == true)).collect();
    assert_eq!(can, [("card-a", true), ("card-q", false)], "a question is the owner's at every level");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn settings_are_found_by_words_in_any_order() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    level(st, "owner").await;
    for query in ["appearance motion", "motion appearance"] {
        let (error, found) = ask(st, "settings_describe", json!({"query": query})).await;
        assert!(!error, "{found}");
        assert_eq!(found["settings"][0]["key"], "appearance.motion", "{query}: {found}");
    }
    let (_, one) = ask(st, "settings_describe", json!({"key": "appearance.layout"})).await;
    assert_eq!((one["matched"].as_u64(), &one["settings"][0]["choices"]), (Some(1), &json!(["classic", "desk"])));
    assert!(ask(st, "settings_describe", json!({"key": "mcp.external.tier"})).await.0, "a guard on agents' own reach is not described");
    assert!(ask(st, "settings_describe", json!({"key": "nothing.here"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// Answers and errors

/// A client refuses an answer that does not match the schema the tool promised.
#[tokio::test]
async fn every_promised_output_is_the_one_given() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    opened(&c);
    let mut checked = Vec::new();
    for (name, args) in [
        ("find_actions", json!({"query": "task"})), ("get_status", json!({})), ("what_changed", json!({})), ("list_employees", json!({})), ("list_projects", json!({})), ("list_approvals", json!({})),
        ("get_usage", json!({})), ("hire_employee", json!({"presetId": crate::presets::presets()[0].id})), ("add_task", json!({"title": "a", "brief": "b"})),
        ("add_schedule", json!({"employeeId": c.agent, "prompt": "x", "when": "every hour", "timeZone": "Europe/London"})),
    ] {
        let reply = raw_tool(st, name, args).await;
        assert_eq!(reply["isError"], false, "{name}: {reply}");
        let schema = catalog::find(name).unwrap().output.clone().unwrap_or_else(|| panic!("{name} promises no output"));
        fits(&schema, &reply["structuredContent"], name).unwrap();
        // The text is what it always was, for a client that reads only that.
        assert!(serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).is_ok(), "{name}");
        checked.push(name);
    }
    for tool in catalog::tools().iter().filter(|tool| tool.output.is_some()) { assert!(checked.contains(&tool.name), "{} is not checked", tool.name); }
    // Anything else still answers with an object, whatever its own shape.
    for (name, args) in [("ui_guide", json!({})), ("list_runtimes", json!({})), ("list_groups", json!({}))] {
        assert!(raw_tool(st, name, args).await["structuredContent"].is_object(), "{name}");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn an_error_says_what_to_do_and_names_the_nearest() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let nobody = raw_tool(st, "send_message", json!({"employeeId": "Scoot", "text": "hi"})).await;
    assert_eq!(nobody["content"][0]["text"], "That bot was not found.", "the sentence is unchanged and first");
    let body = &nobody["structuredContent"];
    assert_eq!((&body["reason"], &body["nearest"][0]["id"]), (&json!("not_found"), &json!(c.agent)), "{body}");
    assert!(body["remediation"].as_str().unwrap().contains("list_employees"));
    assert!(nobody["content"][1]["text"].as_str().unwrap().contains("Scout"), "a client that shows only text sees it too");
    let (_, tool) = ask(st, "send_mesage", json!({})).await;
    assert_eq!(tool["nearest"][0]["name"], "send_message", "{tool}");
    let (_, action) = ask(st, "retinue_call", json!({"action": "sesion.renam", "params": {}})).await;
    assert!(action["nearest"].as_array().unwrap().iter().any(|row| row["name"] == "session.rename"), "{action}");
    // A refusal keeps its older object beside the new fields.
    level(st, "viewer").await;
    let (_, refused) = ask(st, "steer", json!({})).await;
    assert_eq!((&refused["reason"], &refused["refusal"]["reason"]), (&json!("not_allowed_at_level"), &json!("not_allowed_at_level")));
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_wait_on_several_does_not_hand_back_what_was_read() {
    let c = fixture("chat", false).await;
    let st = &c.st;
    let (_, sent) = ask(st, "send_message", json!({"employeeId": c.agent, "text": "hello", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    let (_, first) = ask(st, "wait_for_any", json!({"sessionIds": [session], "timeoutSecs": 20})).await;
    assert_eq!(first["done"], true, "{first}");
    let after = json!({session.as_str(): first["turnId"]});
    let started = Instant::now();
    let (_, again) = ask(st, "wait_for_any", json!({"sessionIds": [session], "after": after, "timeoutSecs": 20})).await;
    assert_eq!((&again["done"], &again["nothingNew"]), (&json!(false), &json!(true)), "{again}");
    assert!(started.elapsed() < Duration::from_secs(10), "nothing runs, so there is nothing to wait for");
    assert!(ask(st, "wait_for_any", json!({"sessionIds": [session], "after": "x"})).await.0);
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_raised_level_ends_the_watch_for_a_changed_tool_list() {
    let c = fixture("viewer", false).await;
    let st = c.st.clone();
    let first = route(&st, "ext.tools.watch", &json!({"version": ""})).await.unwrap()["version"].clone();
    assert_eq!(first, route(&st, "ext.tools.list", &json!({})).await.unwrap()["version"]);
    let watching = { let (st, first) = (st.clone(), first.clone()); tokio::spawn(async move { route(&st, "ext.tools.watch", &json!({"version": first})).await.unwrap() }) };
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!watching.is_finished(), "nothing changed yet");
    level(&st, "chat").await;
    let answer = tokio::time::timeout(Duration::from_secs(8), watching).await.expect("the change wakes it").unwrap();
    assert_ne!(answer["version"], first);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// A reply streaming in emits many events a second. None of them is a reason for
/// every connected agent's watch to read the settings again.
#[tokio::test]
async fn only_a_changed_tool_list_wakes_the_watch_not_every_event() {
    let c = fixture("viewer", false).await;
    let st = c.st.clone();
    let first = tools_version(&st);
    let watching = { let (st, first) = (st.clone(), first.clone()); tokio::spawn(async move { route(&st, "ext.tools.watch", &json!({"version": first})).await.unwrap() }) };
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Stored without the announcement, so only a woken watch could notice it.
    st.db.set_setting(TIER, &json!("chat")).unwrap();
    for _ in 0..5 { st.emit("message.delta", json!({"sessionId": "s", "delta": "word"})).await; }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!watching.is_finished(), "a message is not a change of the tool list");
    st.external.tools_changed();
    let answer = tokio::time::timeout(Duration::from_secs(2), watching).await.expect("the signal wakes it").unwrap();
    assert_ne!(answer["version"], json!(first));
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The service closes its connections before it exits, and the shell waits only
/// a few seconds for that. An agent's 50-second watch must not outlast it.
#[tokio::test]
async fn stopping_the_service_ends_every_wait_at_once() {
    let c = fixture("chat", false).await;
    let st = c.st.clone();
    let version = tools_version(&st);
    let watch = |st: AppState, version: String| tokio::spawn(async move { route(&st, "ext.tools.watch", &json!({"version": version})).await.unwrap() });
    let running = watch(st.clone(), version.clone());
    tokio::time::sleep(Duration::from_millis(200)).await;
    crate::dispatch(&st, "daemon.shutdown", json!({})).await.unwrap();
    assert_eq!(tokio::time::timeout(Duration::from_secs(2), running).await.expect("the running watch ends").unwrap()["version"], json!(version));
    tokio::time::timeout(Duration::from_secs(2), watch(st, version)).await.expect("a watch that starts while stopping ends too").unwrap();
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Connecting a client runs that client's own command, for many seconds at worst.
#[tokio::test]
async fn the_pause_does_not_wait_for_a_client_that_is_being_connected() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let _connecting = st.external.clients_lock.lock().await;
    let paused = tokio::time::timeout(Duration::from_secs(5), crate::dispatch(st, "external.setPaused", json!({"paused": true}))).await.expect("the pause is taken at once").unwrap();
    assert_eq!(paused["paused"], true);
    for method in ["external.status", "external.activity", "external.usage"] {
        tokio::time::timeout(Duration::from_secs(5), crate::dispatch(st, method, json!({}))).await.expect(method).unwrap();
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Old events are trimmed after three days, so an old cursor may have lost some.
#[tokio::test]
async fn what_changed_says_when_events_after_the_cursor_were_removed() {
    let c = fixture("viewer", false).await;
    let st = &c.st;
    for _ in 0..3 { st.emit("session.deleted", json!({"sessionId": "gone"})).await; }
    let head = st.db.latest_sequence().unwrap();
    st.db.set_setting("internal.maintenance.events.v1", &json!({"cursor": 0, "trimmedThrough": head - 1})).unwrap();
    let (_, old) = ask(st, "what_changed", json!({"since": (head - 2).to_string()})).await;
    assert!(old["missed"].as_str().is_some_and(|text| text.contains("not complete")), "{old}");
    for args in [json!({"since": (head - 1).to_string()}), json!({})] {
        assert!(ask(st, "what_changed", args).await.1.get("missed").is_none(), "nothing after this cursor was removed");
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// The owner's pause

#[tokio::test]
async fn the_pause_stops_changes_from_outside_and_leaves_reads_and_running_turns() {
    let c = fixture("operator", true).await;
    let st = &c.st;
    let (_, sent) = ask(st, "send_message", json!({"employeeId": c.agent, "text": "hello", "newConversation": true})).await;
    let session = sent["sessionId"].as_str().unwrap().to_owned();
    level(st, "owner").await;
    let running = st.active_turns.lock().await.clone();
    assert!(running.contains_key(&session), "a turn is running");
    let status = crate::dispatch(st, "external.setPaused", json!({"paused": true})).await.unwrap();
    assert_eq!(status["paused"], true);
    assert_eq!(*st.active_turns.lock().await, running, "a running turn goes on");
    let tasks = st.db.task_list(None, None, None, None).unwrap().len();
    for tool in catalog::tools().iter().filter(|tool| !tool.reads_only() && tool.name != "retinue_call") {
        let reply = raw_tool(st, tool.name, json!({"employeeId": c.agent, "sessionId": session, "text": "x", "title": "t", "brief": "b"})).await;
        assert_eq!(reply["structuredContent"]["reason"], "paused_by_owner", "{} while paused: {reply}", tool.name);
        assert!(reply["content"][0]["text"].as_str().unwrap().starts_with("Paused by the owner in Retinue"));
    }
    for (action, params) in [("session.rename", json!({"sessionId": session, "title": "x"})), ("settings.set", json!({"key": "appearance.motion", "value": "reduced"})), ("task.create", json!({"title": "x"})), ("session.delete", json!({"sessionId": session}))] {
        let (_, refused) = ask(st, "retinue_call", json!({"action": action, "params": params})).await;
        assert_eq!(refused["reason"], "paused_by_owner", "{action}: {refused}");
    }
    assert_eq!(st.db.task_list(None, None, None, None).unwrap().len(), tasks);
    // Reads go on, and say why nothing else does.
    let (error, status) = ask(st, "get_status", json!({})).await;
    assert!(!error && status["paused"] == true, "{status}");
    for (name, args) in [("list_employees", json!({})), ("read_conversation", json!({"sessionId": session})), ("find_actions", json!({})), ("retinue_call", json!({"action": "task.list", "params": {}}))] {
        assert!(!ask(st, name, args).await.0, "{name} reads");
    }
    crate::dispatch(st, "external.setPaused", json!({"paused": false})).await.unwrap();
    assert!(!ask(st, "add_task", json!({"title": "x", "brief": "y"})).await.0, "resumed");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The one thing the switch must never be: something an agent can reach.
#[tokio::test]
async fn only_the_owners_window_can_pause_or_resume_agents() {
    use crate::router::{dispatch_as, with_caller, DispatchCaller, DispatchOrigin};
    let c = fixture("operator", false).await;
    let st = &c.st;
    level(st, "owner").await;
    assert!(!crate::agent_actions::row("external.setPaused").unwrap().allowed(), "no level reaches it");
    for paused in [true, false] {
        crate::dispatch(st, "external.setPaused", json!({"paused": paused})).await.unwrap();
        let other = json!({"paused": !paused});
        // An outside client, by every door it has.
        for (name, args) in [
            ("retinue_call", json!({"action": "external.setPaused", "params": other})),
            ("retinue_call", json!({"action": "settings.set", "params": {"key": activity::PAUSED, "value": !paused}})),
            ("external.setPaused", other.clone()),
        ] {
            assert!(ask(st, name, args.clone()).await.0, "{name} {args}");
        }
        assert!(dispatch_as(DispatchOrigin::ExternalMcp, st, "external.setPaused", other.clone()).await.is_err());
        // Even the window's own settings writer does not take the key.
        assert!(crate::dispatch(st, "settings.set", json!({"key": activity::PAUSED, "value": !paused})).await.is_err());
        // An employee, the CEO included, whatever the origin says.
        for manager in [false, true] {
            let caller = DispatchCaller::Agent { agent_id: c.agent.clone(), manager };
            assert!(with_caller(caller, crate::dispatch(st, "external.setPaused", other.clone())).await.is_err());
        }
        let session = opened(&c);
        let called = crate::team::mcp_rpc(st, &session, "mcp.tools.call", &json!({"name": "external.setPaused", "arguments": other})).await;
        assert!(called.is_err() || called.is_ok_and(|answer| answer["isError"] == true));
        // A paired phone or a linked computer.
        assert!(dispatch_as(DispatchOrigin::Remote, st, "external.setPaused", other.clone()).await.is_err());
        assert_eq!(activity::paused(st), paused, "nothing but the window moved it");
    }
    assert!(dispatch_as(DispatchOrigin::Web, st, "external.setPaused", json!({"paused": true})).await.is_ok(), "Retinue Web is the owner's window in a browser");
    assert!(crate::dispatch(st, "external.setPaused", json!({"paused": "yes"})).await.is_err());
    let _ = std::fs::remove_dir_all(&c.dir);
}

// ---------------------------------------------------------------------------
// The activity list and the change events

#[tokio::test]
async fn the_activity_list_has_every_outside_call_and_nothing_it_said() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    route(st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let (_, made) = ask(st, "send_message", json!({"employeeId": c.agent, "text": "private words", "newConversation": true})).await;
    ask(st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": made["sessionId"], "title": "private title"}})).await;
    ask(st, "settings_describe", json!({"query": "private words"})).await;
    ask(st, "private_tool_name", json!({})).await;
    ask(st, "retinue_call", json!({"action": "private.action", "params": {}})).await;
    // Another client is named for its own call, not for the last hello.
    route(st, "ext.tools.call", &json!({"name": "get_status", "arguments": {}, "clientName": "codex"})).await.unwrap();
    let listed = crate::dispatch(st, "external.activity", json!({"limit": 10})).await.unwrap();
    let rows = listed["entries"].as_array().unwrap();
    let seen: Vec<(&str, &str, &str)> = rows.iter().map(|row| (row["client"].as_str().unwrap(), row["action"].as_str().unwrap(), row["outcome"].as_str().unwrap())).collect();
    assert_eq!(seen, [
        ("codex", "get_status", "ok"), ("claude-code", "unknown", "error"), ("claude-code", "unknown", "error"), ("claude-code", "settings_describe", "refused"),
        ("claude-code", "session.rename", "ok"), ("claude-code", "send_message", "ok"),
    ], "newest first, one row a call");
    for row in rows {
        let mut keys: Vec<&str> = row.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["action", "at", "client", "durationMs", "id", "outcome"]);
    }
    assert!(!listed.to_string().contains("private"), "{listed}");
    assert_eq!(crate::dispatch(st, "external.activity", json!({"limit": 2})).await.unwrap()["entries"].as_array().unwrap().len(), 2);
    for bad in [json!({"limit": 0}), json!({"limit": 201}), json!({"limit": "all"})] { assert!(crate::dispatch(st, "external.activity", bad).await.is_err()); }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn a_change_from_outside_is_announced_with_its_undo_and_a_read_is_not() {
    let mut c = fixture("operator", false).await;
    let st = c.st.clone();
    level(&st, "owner").await;
    route(&st, "ext.hello", &json!({"clientName": "claude-code"})).await.unwrap();
    let session = opened(&c);
    crate::dispatch(&st, "session.rename", json!({"sessionId": session, "title": "Before"})).await.unwrap();
    sent(&mut c, "");
    for (name, args) in [("get_status", json!({})), ("list_employees", json!({})), ("retinue_call", json!({"action": "session.list", "params": {}}))] {
        ask(&st, name, args).await;
    }
    ask(&st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": session}})).await;
    assert!(sent(&mut c, "external.activity.added").is_empty(), "a read and a failed change announce nothing");

    let (error, answer) = ask(&st, "retinue_call", json!({"action": "session.rename", "params": {"sessionId": session, "title": "private new title"}})).await;
    assert!(!error, "{answer}");
    let events = sent(&mut c, "external.activity.added");
    assert_eq!(events.len(), 1, "one change, one event: {events:?}");
    let event = &events[0];
    assert_eq!((&event["client"], &event["action"], &event["who"]), (&json!("claude-code"), &json!("session.rename"), &json!({"kind": "client", "name": "claude-code"})));
    assert_eq!((&event["summary"], &event["target"]["sessionId"]), (&json!("Renamed a conversation."), &json!(session)));
    assert!(!event.to_string().contains("private"), "{event}");
    assert_eq!(crate::dispatch(&st, "external.activity", json!({"limit": 1})).await.unwrap()["entries"][0]["id"], event["id"], "the event and the list name the same row");
    // The log keeps the id alone.
    assert_eq!(stored(&st, "external.activity.recorded").last().unwrap(), &json!({"id": event["id"]}));
    assert!(stored(&st, "external.activity.added").is_empty());
    // The undo is a call the window can make, and it takes the change back.
    assert_eq!(event["undo"], json!({"method": "session.rename", "params": {"sessionId": session, "title": "Before"}}));
    crate::dispatch(&st, event["undo"]["method"].as_str().unwrap(), event["undo"]["params"].clone()).await.unwrap();
    assert_eq!(st.db.session_brief(&session).unwrap()["title"], "Before");

    // Each pair goes there and back.
    let archived = |st: &AppState| st.db.session_brief(&session).unwrap()["archived"] == true;
    for (action, params, holds) in [
        ("session.archive", json!({"sessionId": session, "archived": true}), Box::new(archived) as Box<dyn Fn(&AppState) -> bool>),
        ("agent.lock.set", json!({"agentId": c.agent, "locked": true}), Box::new(|st: &AppState| crate::bot_is_locked(&st.db.agent_get(&c.agent).unwrap()))),
        ("settings.set", json!({"key": "appearance.motion", "value": "reduced"}), Box::new(|st: &AppState| st.db.settings().unwrap()["appearance.motion"] == "reduced")),
    ] {
        if action == "settings.set" { crate::dispatch(&st, "settings.set", json!({"key": "appearance.motion", "value": "fast"})).await.unwrap(); }
        while c.events.try_recv().is_ok() {}
        let (error, answer) = call(&st, action, params).await;
        assert!(!error, "{action}: {answer}");
        assert!(holds(&st), "{action}");
        let event = { let mut out = Vec::new(); while let Ok(event) = c.events.try_recv() { if event.event_type == "external.activity.added" { out.push(event.payload); } } out.pop().unwrap() };
        crate::dispatch(&st, event["undo"]["method"].as_str().unwrap_or_else(|| panic!("{action}: {event}")), event["undo"]["params"].clone()).await.unwrap();
        assert!(!holds(&st), "{action} is taken back by {}", event["undo"]);
    }
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[tokio::test]
async fn an_undo_is_left_out_when_there_is_no_safe_one() {
    let mut c = fixture("operator", false).await;
    let st = c.st.clone();
    level(&st, "owner").await;
    let session = opened(&c);
    let undo = |action: &str, params: Value| activity::undo_of(&st, action, &params);
    assert!(undo("session.prompt", json!({"sessionId": session, "text": "x"})).is_none(), "a message cannot be unsent");
    assert!(undo("session.archive", json!({"sessionId": session, "archived": false})).is_none(), "nothing changes");
    assert!(undo("agent.update", json!({"agentId": c.agent, "name": "Ada", "role": "x"})).is_none(), "several fields at once");
    assert_eq!(undo("agent.update", json!({"agentId": c.agent, "name": "Ada"})).unwrap()["params"]["name"], "Scout");
    assert!(undo("settings.set", json!({"key": "appearance.motion", "value": "reduced"})).is_none(), "a default is not a stored value");
    assert!(undo("settings.set", json!({"key": TIER, "value": "viewer"})).is_none(), "never a guard on agents' own reach");
    // A previous title that looks like a credential is not sent to anybody.
    st.db.session_rename(&session, "sk-live-0123456789abcdef0123456789abcdef").unwrap();
    let rename = undo("session.rename", json!({"sessionId": session, "title": "Fine"}));
    assert!(rename.is_none(), "a credential-shaped title: {rename:?}");
    // A deletion only asks the owner: its card is the news, not a change.
    while c.events.try_recv().is_ok() {}
    opened(&c);
    let (_, asked) = call(&st, "session.delete", json!({"sessionId": session})).await;
    assert_eq!(asked["status"], "pending_approval", "{asked}");
    let changes: Vec<Value> = sent(&mut c, "external.activity.added").into_iter().filter(|event| event["action"] == "session.delete").collect();
    assert!(changes.is_empty(), "{changes:?}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// An employee's own tool that changes something is announced the same way, by
/// the employee's name; its reads and its own notes are not.
#[tokio::test]
async fn an_employees_change_is_announced_by_name() {
    let mut c = fixture("viewer", false).await;
    let st = c.st.clone();
    let session = opened(&c);
    while c.events.try_recv().is_ok() {}
    let team = |name: &'static str, args: Value| { let (st, session) = (st.clone(), session.clone()); Box::pin(async move { crate::team::mcp_rpc(&st, &session, "mcp.tools.call", &json!({"name": name, "arguments": args})).await.unwrap() }) };
    team("list_blobs", json!({})).await;
    team("set_working_note", json!({"note": "thinking"})).await;
    assert!(sent(&mut c, "external.activity.added").is_empty(), "a read and its own note change nothing in Retinue");
    let made = team("schedule_task", json!({"name": "private name", "prompt": "private prompt", "when": {"kind": "cron", "cron": "0 9 * * *", "timezone": "Europe/London"}})).await;
    assert_ne!(made["isError"], true, "{made}");
    let events = sent(&mut c, "external.activity.added");
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["who"], json!({"kind": "employee", "name": "Scout", "agentId": c.agent}));
    assert_eq!((&events[0]["action"], &events[0]["fromSessionId"]), (&json!("schedule_task"), &json!(session)));
    assert!(!events[0].to_string().contains("private"), "{}", events[0]);
    assert!(events[0].get("undo").is_none());
    assert!(crate::dispatch(&st, "external.activity", json!({})).await.unwrap()["entries"].as_array().unwrap().is_empty(), "the list is of outside clients");
    // Every tool named as a change is one the employees really have.
    let source = include_str!("team.rs");
    for name in activity::team_changes() { assert!(source.contains(&format!("\"{name}\"")), "{name}"); }
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// `agent.create` with no mode used to make an employee with Full access for an
/// outside agent, with the owner's switch off.
#[tokio::test]
async fn an_employee_an_agent_creates_asks_unless_the_owner_allowed_more() {
    let c = fixture("operator", false).await;
    let st = &c.st;
    let (error, made) = call(st, "agent.create", json!({"name": "Quiet", "runtimeId": "ext-rt"})).await;
    assert!(!error, "{made}");
    assert_eq!(st.db.agent_get(made["agent"]["id"].as_str().unwrap()).unwrap()["approvalMode"], "ask", "{made}");
    let (error, refused) = call(st, "agent.create", json!({"name": "Loud", "runtimeId": "ext-rt", "approvalMode": "bypass"})).await;
    assert!(error && refused.as_str().unwrap().contains("Full access"), "{refused}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// What counts as a read passes the owner's pause and is not announced, so the
/// list holds real actions and nothing whose name says it changes something.
#[test]
fn an_action_counted_as_a_read_is_a_real_one_that_changes_nothing() {
    let reads = crate::agent_actions::read_list();
    // It looks at everything and writes nothing, whatever its name says.
    const NAMED_LIKE_A_CHANGE: &[&str] = &["doctor.run"];
    for method in reads {
        if NAMED_LIKE_A_CHANGE.contains(method) { continue; }
        assert!(crate::agent_actions::row(method).is_some(), "{method} has no row");
        let verb = method.rsplit('.').next().unwrap();
        for change in ["set", "create", "update", "delete", "remove", "start", "stop", "send", "write", "add", "clear", "archive", "rename", "respond", "decide", "run", "install", "dispatch", "enable", "disable"] {
            assert!(verb != change && !verb.starts_with(&format!("{change}A")), "{method} changes something");
        }
    }
    for change in ["session.prompt", "task.dispatch", "agent.create", "settings.set", "permission.respond", "a.method.added.later"] { assert!(!crate::agent_actions::reads_only(change), "{change}"); }
}
