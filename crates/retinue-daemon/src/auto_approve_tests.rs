use super::*;
use AutoStop::*;

fn folder() -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("retinue-auto-request-{}", Uuid::new_v4()));
    let project = root.join("shop");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::create_dir_all(project.join(".git")).unwrap();
    (root, project.canonicalize().unwrap())
}

#[test]
fn every_coding_agents_request_is_read() {
    let (root, project) = folder();
    let claude = |tool: &str, input: Value| json!({"type": "control_request", "request": {"subtype": "can_use_tool", "tool_name": tool, "input": input}});
    let acp = |kind: &str, title: &str, input: Value| json!({"sessionId": "s", "toolCall": {"toolCallId": "t", "kind": kind, "title": title, "rawInput": input}, "options": []});
    let codex = |what: &str, params: Value| json!({"id": 1, "method": format!("item/{what}/requestApproval"), "params": params});
    let here = project.to_string_lossy().into_owned();
    for (raw, expected) in [
        (claude("Bash", json!({"command": "npm install && npm test", "description": "rm is only mentioned"})), None),
        (claude("Bash", json!({"command": "rm -rf out"})), Some(Deletes)),
        (claude("PowerShell", json!({"command": "Remove-Item out"})), Some(Deletes)),
        (claude("Bash", json!({})), Some(Unreadable)),
        (claude("Read", json!({"file_path": format!("{here}/src/a.rs")})), None),
        (claude("Read", json!({"file_path": "/etc/hosts"})), Some(Outside)),
        (claude("Read", json!({"file_path": ".env"})), Some(Secret)),
        (claude("Read", json!({})), Some(Unreadable)),
        (claude("Grep", json!({"pattern": "/etc/hosts"})), None),
        (claude("Grep", json!({"pattern": "KEY", "glob": ".env*"})), Some(Secret)),
        (claude("Glob", json!({"pattern": "/etc/**"})), Some(Outside)),
        (claude("Write", json!({"file_path": format!("{here}/src/new.rs"), "content": "rm -rf /etc"})), None),
        (claude("Edit", json!({"file_path": "../x", "old_string": "a", "new_string": "b"})), Some(Outside)),
        (claude("NotebookEdit", json!({"notebook_path": "a.ipynb", "new_source": "x"})), None),
        (claude("NotebookEdit", json!({"new_source": "x"})), Some(Unreadable)),
        (claude("WebFetch", json!({"url": "https://example.test", "prompt": "x"})), None),
        (claude("WebFetch", json!({"url": "file:///etc/hosts"})), Some(Outside)),
        (claude("WebSearch", json!({"query": "rm -rf"})), None),
        (claude("Task", json!({"prompt": "x"})), None),
        (claude("mcp__tracker__get_issue", json!({"id": 1})), None),
        (claude("mcp__tracker__create_issue", json!({"title": "x"})), Some(Service)),
        (claude("mcp__vps-computer__computer_click", json!({})), Some(OwnRule)),
        (claude("mcp__vps-browser__browser_open", json!({})), Some(OwnRule)),
        (claude("mcp__owner-computer__owner_key", json!({})), Some(OwnRule)),
        (claude("SomethingNew", json!({"command": "ls"})), Some(OwnRule)),
        (json!({"request": {"tool_name": "Bash", "blocked_path": "/etc/hosts", "input": {"command": "ls"}}}), Some(Outside)),
        // OpenCode, Antigravity and Grok Build.
        (acp("execute", "bash", json!({"command": "npm test"})), None),
        (acp("execute", "bash", json!({"command": "git push"})), Some(Publishes)),
        (acp("execute", "bash", json!({"command": ["bash", "-c", "rm x"]})), Some(Deletes)),
        (acp("execute", "bash", json!({"command": "ls", "workdir": "/etc"})), Some(Outside)),
        (acp("execute", "bash", json!("{\"command\":\"rm x\"}")), Some(Deletes)),
        (acp("execute", "bash", json!({})), Some(Unreadable)),
        (acp("edit", "edit", json!({"filepath": format!("{here}/src/a.rs"), "diff": "x"})), None),
        (acp("edit", "edit", json!({"filepath": "/etc/hosts"})), Some(Outside)),
        (acp("edit", "edit", json!({})), Some(Unreadable)),
        (acp("delete", "Delete a.rs", json!({"path": "a.rs"})), Some(Deletes)),
        (acp("fetch", "webfetch", json!({"url": "https://example.test"})), None),
        (acp("search", "grep", json!({"pattern": "x"})), None),
        (acp("other", "external_directory", json!({})), Some(Outside)),
        (acp("other", "doom_loop", json!({})), Some(OwnRule)),
        (acp("other", "tracker_create_issue", json!({})), Some(Service)),
        (acp("other", "tracker_get_issue", json!({})), None),
        (acp("other", "Run a terminal command", json!({"command": "rm x"})), Some(Deletes)),
        (acp("switch_mode", "Leave plan mode", json!({})), Some(OwnRule)),
        // Codex.
        (codex("commandExecution", json!({"command": "/bin/bash -lc 'npm install'", "cwd": here})), None),
        (codex("commandExecution", json!({"command": "/bin/bash -lc 'rm -rf out'", "cwd": here})), Some(Deletes)),
        (codex("commandExecution", json!({"command": ["git", "push"], "cwd": here})), Some(Publishes)),
        (codex("commandExecution", json!({"command": "ls", "cwd": "/etc"})), Some(Outside)),
        (codex("commandExecution", json!({"networkApprovalContext": {"host": "example.test"}})), None),
        (codex("commandExecution", json!({"command": "ls", "additionalPermissions": {"fileSystem": {"write": ["/etc"]}}})), Some(Outside)),
        (codex("commandExecution", json!({"kind": "writeStdin", "command": "ls"})), Some(Unreadable)),
        (codex("fileChange", json!({"itemId": "i"})), Some(Unreadable)),
        (codex("permissions", json!({"permissions": {"network": {"enabled": true}}})), None),
        (codex("permissions", json!({"permissions": {"fileSystem": {"entries": [{"path": {"value": {"kind": "root"}}, "access": "write"}]}}})), Some(Outside)),
        (codex("permissions", json!({"permissions": {}})), Some(Unreadable)),
        (json!({"id": 1, "method": "mcpServer/elicitation/request", "params": {"serverName": "tracker"}}), Some(Service)),
        (json!({"anything": 1}), Some(Unreadable)),
        (Value::Null, Some(Unreadable)),
    ] { assert_eq!(stop(&raw, None, &project), expected, "{raw}"); }
    let change = codex("fileChange", json!({"itemId": "i"}));
    for (item, expected) in [
        (json!({"changes": [{"path": format!("{here}/src/a.rs"), "kind": {"type": "update"}}, {"path": "src/b.rs", "kind": {"type": "add"}}]}), None),
        (json!({"changes": [{"path": "src/a.rs", "kind": "update"}, {"path": "src/b.rs", "kind": {"type": "delete"}}]}), Some(Deletes)),
        (json!({"changes": [{"path": "src/a.rs", "kind": {"type": "update", "move_path": "../a.rs"}}]}), Some(Outside)),
        (json!({"changes": [{"path": ".env", "kind": {"type": "update"}}]}), Some(Secret)),
        (json!({"changes": []}), Some(Unreadable)),
    ] { assert_eq!(stop(&change, changes(&item).as_deref(), &project), expected, "{item}"); }
    let _ = std::fs::remove_dir_all(root);
}

/// Auto is wide only where the owner chose it: a group and an unattended run hold everybody at
/// Auto, and that must not turn Ask first into something else.
#[tokio::test]
async fn an_employee_on_ask_first_never_gets_the_wide_meaning() {
    let (st, _) = crate::phase2a_tests::state();
    let hire = |name: &str, mode: Value| st.db.agent_create(&json!({"name": name, "runtimeId": "rt-test", "approvalMode": mode})).unwrap().0["id"].as_str().unwrap().to_owned();
    let (asks, edits, auto, full, follows) = (hire("Asks", json!("ask")), hire("Edits", json!("accept_edits")), hire("Auto", json!("auto")), hire("Full", json!("bypass")), hire("Follows", Value::Null));
    let wide = |agent: &str, link: Value| {
        let id = Uuid::new_v4().to_string();
        st.db.create_session_for_agent(&id, "rt-test", "claude", ".", "x", Some(agent)).unwrap();
        st.db.set_session_model_lock(&id, &json!({"model": null, "thinking": null, "approvalMode": "auto"})).unwrap();
        st.db.set_session_link(&id, &link).unwrap();
        is_wide(&st, &st.db.session_detail(&id).unwrap())
    };
    let schedule = json!({"kind": "automation", "automationId": "a", "runId": "r", "approvalMode": "auto"});
    for link in [json!({"kind": "group", "groupId": "g"}), schedule.clone(), json!({"kind": "task", "taskId": "t", "unattended": true})] {
        for (agent, expected) in [(&asks, false), (&edits, false), (&follows, false), (&auto, true), (&full, true)] { assert_eq!(wide(agent, link.clone()), expected, "{link}"); }
    }
    // A conversation the owner put on Auto-approve themself is theirs to widen.
    assert!(wide(&asks, json!({"kind": "task", "taskId": "t"})));
    // Somebody else's words in the prompt: narrow, whoever runs it.
    let mut outside = schedule;
    outside["outsideText"] = json!(true);
    assert!(!wide(&auto, outside.clone()) && !wide(&full, outside));
    st.db.set_setting("permissions.default_mode", &json!("auto")).unwrap();
    assert!(wide(&follows, json!({"kind": "group", "groupId": "g"})), "an employee that follows the default follows it here too");
}

/// The time a schedule waits for the owner is not its own.
#[test]
fn waiting_for_the_owner_does_not_count() {
    let waits = crate::automations::Automations::default();
    let start = chrono::Utc::now();
    let at = |seconds| start + chrono::Duration::seconds(seconds);
    assert_eq!(waits.waited("r", false, at(0)), 0);
    assert_eq!(waits.waited("r", true, at(10)), 0);
    assert_eq!(waits.waited("r", true, at(100)), 90);
    assert_eq!(waits.waited("r", false, at(110)), 100);
    assert_eq!(waits.waited("r", false, at(500)), 100);
    assert_eq!(waits.waited("r", true, at(600)), 100);
    assert_eq!(waits.waited("r", true, at(650)), 150);
    assert_eq!(waits.waited("other", false, at(650)), 0);
}

/// Through the whole path: what runs, what asks and why, and what a schedule does.
#[tokio::test]
async fn the_decision_reaches_the_coding_agent() {
    let (mut st, mut events) = crate::phase2a_tests::state();
    let (root, project) = folder();
    let agent = st.db.agent_create(&json!({"name": "Auto", "runtimeId": "rt-test", "approvalMode": "auto"})).unwrap().0["id"].as_str().unwrap().to_owned();
    let tx = crate::phase2a_tests::permission_fixture(&mut st, "wide", &agent, &project).await;
    let ask = |command: &str| crate::phase2a_tests::shell_request(command);
    tx.send(ask("npm install && npm test")).await.unwrap();
    let ran = crate::phase2a_tests::next_rule_event(&mut events, "permission.auto_resolved").await;
    assert_eq!((ran["mode"].as_str(), ran["category"].as_str()), (Some("auto"), Some("AUTO")));
    assert_eq!(st.db.permission_resolved_by(ran["permissionId"].as_str().unwrap()).unwrap().as_deref(), Some("policy:auto"));
    tx.send(ask("git push")).await.unwrap();
    let asked = crate::phase2a_tests::next_rule_event(&mut events, "permission.requested").await;
    assert!(asked["detail"].as_str().unwrap().starts_with("Asks because this pushes, publishes or sends"), "{asked}");
    assert_eq!(asked["rememberable"], false);
    // Plan mode looks and changes nothing, so it keeps the narrow rule.
    st.db.update_session_state("wide", "working").unwrap();
    st.db.set_session_model_lock("wide", &json!({"model": null, "thinking": null, "approvalMode": "auto", "planMode": true})).unwrap();
    tx.send(ask("npm install")).await.unwrap();
    crate::phase2a_tests::next_rule_event(&mut events, "permission.requested").await;
    let _ = std::fs::remove_dir_all(root);
}
