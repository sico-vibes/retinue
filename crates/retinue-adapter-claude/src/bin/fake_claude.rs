use serde_json::{json, Value};
use std::{io::{self, BufRead, Write}, path::PathBuf};

#[path = "wire_support/wire_replay.rs"]
mod wire_replay;

fn emit(value: Value) {
    wire_replay::out(&value);
    println!("{}", value);
    let _ = io::stdout().flush();
}

fn main() {
    if std::env::args().any(|arg| arg == "--help") {
        // Only a CLI that can repeat the messages it reads says so.
        println!("Usage: claude [options]");
        if std::env::args().any(|arg| arg == "--fake-repeats-messages") { println!("  --replay-user-messages  Re-emit user messages from stdin back on stdout for acknowledgment"); }
        return;
    }
    wire_replay::init("claude", "2.1.286");
    if let Some(path) = wire_replay::replay_path_from_args() {
        std::process::exit(wire_replay::run_replay(&path));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let audit = args.iter().find_map(|arg| arg.strip_prefix("--fake-audit=")).map(PathBuf::from);
    let model = args.windows(2).find(|pair| pair[0] == "--model").map(|pair| pair[1].clone());
    // Test seams for steering: `--fake-hold-turn` keeps a turn open after its
    // first user message so a later one can join it, and `--fake-steer-audit`
    // records every inbound user message so a test can check its wire shape.
    let hold_turn = args.iter().any(|arg| arg == "--fake-hold-turn");
    // Test seam for a Claude process that dies while idle (reliability T3):
    // after a completed turn's result, the process exits.
    let exit_after_turn = args.iter().any(|arg| arg == "--fake-exit-after-turn");
    // A resumed session's replay of a background task (Monocode #532, #1301):
    // `task_notification`, then `init`, then an empty `result`, then the turn.
    let task_notification_replay = args.iter().any(|arg| arg == "--fake-task-notification-replay");
    // A process that stays alive but never answers the free liveness probe
    // (reliability item 4): it still reads stdin, so the pipe is healthy.
    let heartbeat_silent = args.iter().any(|arg| arg == "--fake-heartbeat-silent");
    let steer_audit = args.iter().find_map(|arg| arg.strip_prefix("--fake-steer-audit=")).map(PathBuf::from);
    let instruction = args.windows(2).find(|pair| pair[0] == "--append-system-prompt-file").map(|pair| PathBuf::from(&pair[1]));
    let instruction_exists = instruction.as_ref().is_some_and(|path| path.is_file());
    let acl_restricted = instruction.as_ref().is_some_and(|path| {
        #[cfg(windows)]
        {
            let audit = args.iter().find_map(|arg| arg.strip_prefix("--fake-acl-audit=")).map(PathBuf::from);
            audit.and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|content| content.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).any(|row| {
                row["accepted"] == true && row["args"][0].as_str() == path.to_str() && row["args"][1] == "/inheritance:r" && row["args"][2] == "/grant:r" && row["args"][3].as_str().is_some_and(|grant| grant.ends_with(":F"))
            }))
        }
        #[cfg(not(windows))]
        {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(path).map(|m| m.permissions().mode() & 0o077 == 0).unwrap_or(false)
        }
        #[cfg(not(any(windows, unix)))]
        { false }
        }
    });
    if let Some(path) = audit {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{}", json!({"args":args,"instructionPath":instruction,"instructionExists":instruction_exists,"aclRestricted":acl_restricted}));
            let _ = file.flush();
        }
    }
    let session_id = args.windows(2).find(|pair| pair[0] == "--session-id").map(|pair| pair[1].clone())
        .or_else(|| args.windows(2).find(|pair| pair[0] == "--resume").map(|pair| pair[1].clone())).unwrap_or_else(|| "fake-session".into());
    if args.iter().any(|arg| arg == "--fake-resume-reject")
        && args.iter().any(|arg| arg == "--resume")
    {
        emit(json!({"type":"result","subtype":"error_during_execution","duration_ms":0,"duration_api_ms":0,"is_error":true,"num_turns":0,"stop_reason":null,"session_id":session_id,"total_cost_usd":0,"usage":{"input_tokens":0,"output_tokens":0},"modelUsage":{},"permission_denials":[],"errors":["No conversation found with session ID: 00000000-0000-4000-8000-000000000000"],"result_index":0}));
        return;
    }
    if args.iter().any(|arg| arg == "--fake-resume-no-init")
        && args.iter().any(|arg| arg == "--resume")
    {
        // A stored session that never comes up: the process exits without ever
        // emitting `system/init`, which the adapter reports as a failed resume.
        return;
    }
    // Claude Code emits `system/init` on a resumed process only once a turn
    // begins. This mode mimics that: a resume stays silent until it is woken,
    // but answers a `get_context_usage` control request at once, which is what
    // FIX39 P13's resume probe relies on.
    let lazy_resume_init = args.iter().any(|arg| arg == "--fake-lazy-resume-init")
        && args.iter().any(|arg| arg == "--resume");
    if !lazy_resume_init {
        emit(json!({"type":"system","subtype":"init","session_id":session_id,"model":model.clone().unwrap_or_else(||"init-only-echo".into())}));
    }
    if args.iter().any(|arg| arg == "--fake-startup-generic-error") {
        emit(json!({"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0},"errors":["Provider request failed"]}));
    }
    if args.iter().any(|arg| arg == "--fake-startup-phrase-error") {
        emit(json!({"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0},"errors":["prefix: No conversation found with session ID: elsewhere"]}));
    }
    let stdin = io::stdin();
    let mut holding = false;
    // Fake provider reads UTF-8 JSON lines from the adapter; the read-error path is unreachable.
    let mut own_turn_done = false;
    // One item per turn, in order: how that turn meets a usage limit.
    let mut limit_turns = args.iter().find_map(|arg| arg.strip_prefix("--fake-limit-turns="))
        .map(|turns| turns.split(',').map(str::to_owned).collect::<std::collections::VecDeque<_>>()).unwrap_or_default();
    #[allow(clippy::lines_filter_map_ok)]
    for line in stdin.lock().lines().flatten() {
        let Ok(input) = serde_json::from_str::<Value>(&line) else { continue };
        wire_replay::input(&input);
        if input["type"] == "control_request" && input["request"]["subtype"] == "get_context_usage" {
            // A live resumed session answers the P13 probe at once.
            if heartbeat_silent { continue; }
            emit(json!({"type":"control_response","response":{"subtype":"success","request_id":input["request_id"],"response":{"context":{"used":0,"size":1000}}}}));
        } else if input["type"] == "control_request" && input["request"]["subtype"] == "list_models" {
            emit(json!({"type":"control_response","response":{"subtype":"success","request_id":input["request_id"],"response":{"models":[{"value":"claude-sonnet-test","displayName":"Test Sonnet","providerId":"anthropic","supportedEffortLevels":["low","high"],"defaultEffort":"low","supportsFastMode":true}],"resolvedModel":"claude-sonnet-test"}}}));
        } else if input["type"] == "control_request" && input["request"]["subtype"] == "get_settings" {
            emit(json!({"type":"control_response","response":{"subtype":"success","request_id":input["request_id"],"response":{"effective":{},"sources":[],"applied":{"model":"claude-sonnet-test","effort":"low","ultracodeAvailable":false}}}}));
        } else if input["type"] == "control_request" && input["request"]["subtype"] == "stop_task" {
            // Only the shell command can be stopped; the CLI refuses the rest.
            if input["request"]["task_id"] == "b1" {
                emit(json!({"type":"control_response","response":{"subtype":"success","request_id":input["request_id"],"response":{}}}));
                emit(json!({"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":""}]}));
            } else {
                emit(json!({"type":"control_response","response":{"subtype":"error","request_id":input["request_id"],"error":"No task found"}}));
            }
        } else if input["type"] == "user" {
            if let Some(path) = steer_audit.as_ref() {
                if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    let _ = writeln!(file, "{}", input);
                    let _ = file.flush();
                }
            }
            if own_turn_done && args.iter().any(|arg| arg == "--fake-one-reply-for-both") {
                // That reply answered this message too. Only an unrelated line follows.
                emit(json!({"type":"system","subtype":"background_tasks_changed","tasks":[]}));
                let _ = io::stdout().flush();
                continue;
            }
            // A steer waits while a long step runs: "later" is never read before the turn ends.
            let read = !(holding && input["message"]["content"].as_str().is_some_and(|text| text.starts_with("later")));
            if read && args.iter().any(|arg| arg == "--replay-user-messages") {
                emit(json!({"type":"user","message":input["message"],"parent_tool_use_id":null,"session_id":session_id,"uuid":input["uuid"],"isReplay":true}));
            }
            if holding && args.iter().any(|arg| arg == "--fake-long-step") { continue; }
            if hold_turn && !holding {
                // The first message starts a turn that stays open.
                holding = true;
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"fake turn in progress"}]}}));
                continue;
            }
            if hold_turn {
                // A later message joins the held turn, as a mid-turn steer does.
                holding = false;
                let text = input["message"]["content"].as_str().unwrap_or("");
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":format!("steered {text}")}]}}));
            }
            if args.iter().any(|arg| arg == "--fake-compact-boundary") {
                emit(json!({"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"auto","pre_tokens":120000}}));
            }
            if let Some(count) = args.iter().find_map(|arg| arg.strip_prefix("--fake-api-retry-count=")).and_then(|count| count.parse::<u32>().ok()) {
                for attempt in 1..=count {
                    emit(json!({"type":"system","subtype":"api_retry","attempt":attempt,"max_attempts":count,
                        "error":format!("API error (attempt {attempt}/{count}): undefined Connection error.")}));
                }
                continue;
            }
            if let Some(turn) = limit_turns.pop_front() {
                let reset = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 432_000;
                for status in ["rejected", "allowed_warning"].iter().filter(|status| turn.contains(status.trim_start_matches("allowed_"))) {
                    emit(json!({"type":"rate_limit_event","session_id":session_id,"rate_limit_info":{"status":status,"rateLimitType":"seven_day","resetsAt":reset,"isUsingOverage":false}}));
                }
                if turn.ends_with("limit") {
                    emit(json!({"type":"result","subtype":"success","is_error":true,"num_turns":1,"session_id":session_id,"result":"You've hit your weekly limit","usage":{"input_tokens":0,"output_tokens":0},"modelUsage":{}}));
                } else {
                    emit(json!({"type":"result","subtype":"success","is_error":false,"num_turns":1,"session_id":session_id,"result":"done","usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{}}));
                }
                continue;
            }
            if args.iter().any(|arg| arg == "--fake-thinking") {
                let frame = |parent: Value, event: Value| json!({"type":"stream_event","parent_tool_use_id":parent,"session_id":session_id,"event":event});
                let start = json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}});
                let thought = json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"PRIVATE REASONING"}});
                emit(json!({"type":"system","subtype":"status","status":"requesting","session_id":session_id}));
                emit(frame(json!("agent-1"), start.clone()));
                emit(frame(json!("agent-1"), thought.clone()));
                emit(frame(Value::Null, start));
                emit(frame(Value::Null, thought));
                emit(frame(Value::Null, json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"PRIVATE SIGNATURE"}})));
                emit(json!({"type":"system","subtype":"status","status":"compacting","session_id":session_id}));
                emit(json!({"type":"system","subtype":"status","status":null,"session_id":session_id}));
                emit(json!({"type":"assistant","parent_tool_use_id":null,"message":{"model":"claude-sonnet-test","content":[{"type":"thinking","thinking":"PRIVATE REASONING","signature":"PRIVATE SIGNATURE"}]}}));
                emit(json!({"type":"assistant","parent_tool_use_id":null,"message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"the answer"}]}}));
            }
            if let Some(status) = args.iter().find_map(|arg| arg.strip_prefix("--fake-api-error-status=")).and_then(|value| value.parse::<u64>().ok()) {
                emit(json!({"type":"result","is_error":true,"api_error_status":status,"session_id":session_id,"result":"fake provider error","usage":{"input_tokens":0,"output_tokens":0},"modelUsage":{},"total_cost_usd":0.0}));
                continue;
            }
            if args.iter().any(|arg| arg == "--fake-tool-permission") {
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"tool_use","id":"tool-1","name":"Bash","input":{"command":"echo safe"}}]}}));
                emit(json!({"type":"control_request","request_id":21,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo safe"}}}));
                continue;
            }
            if args.iter().any(|arg| arg == "--fake-permission-roundtrip") {
                emit(json!({"type":"control_request","request_id":17,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo safe"}}}));
                continue;
            }
            if let Some(words) = args.iter().find_map(|arg| arg.strip_prefix("--fake-crash=")) {
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"half an answer"}]}}));
                if !words.is_empty() { eprintln!("{words}"); }
                std::process::exit(3);
            }
            if args.iter().any(|arg| arg == "--fake-stderr-error") {
                eprintln!("HTTP 429 rate limit exceeded; retry after 30 seconds");
                return;
            }
            if args.iter().any(|arg| arg == "--fake-background-bash") {
                // A turn that starts work outliving it: the adapter must keep
                // this process alive while idle so the work is not killed.
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"tool_use","id":"bg-1","name":"Bash","input":{"command":"start the dev server","run_in_background":true}}]}}));
            }
            if args.iter().any(|arg| arg == "--fake-background-tasks") {
                emit(json!({"type":"system","subtype":"background_tasks_changed","tasks":[
                    {"task_id":"b1","task_type":"local_bash","description":"Run the dev server"},
                    {"task_id":"a1","task_type":"local_agent","description":""},
                    {"task_id":"h1","task_type":"local_bash","description":"Housekeeping","ambient":true}]}));
            }
            let fail = args.iter().any(|arg| arg == "--fake-error");
            if args.iter().any(|arg| arg == "--fake-reply") {
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"fake reply"}]}}));
            }
            if task_notification_replay {
                emit(json!({"type":"system","subtype":"task_notification","task_id":"task-1","status":"completed","summary":"Background shell command didn't finish before the previous session ended"}));
                emit(json!({"type":"system","subtype":"init","session_id":session_id.clone(),"model":model.clone().unwrap_or_else(||"init-only-echo".into())}));
                emit(json!({"type":"result","subtype":"success","is_error":false,"num_turns":0,"origin":{"kind":"task-notification"},"result":"","session_id":session_id.clone(),"total_cost_usd":9.99,"usage":{"input_tokens":999,"output_tokens":999},"modelUsage":{}}));
                emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"fake reply after the replay"}]}}));
            }
            let model_usage = if args.iter().any(|arg| arg == "--fake-no-model-usage") { json!({}) } else { model.as_ref().map(|model| json!({model:{"inputTokens":7}})).unwrap_or_else(|| json!({})) };
            emit(json!({"type":"result","is_error":fail,"session_id":session_id,
                "result":if fail {"fake provider error"} else {"fake response"},
                "usage":if fail {json!({"input_tokens":0,"output_tokens":0,"output_tokens_details":{"thinking_tokens":0}})} else {json!({"input_tokens":7,"output_tokens":4,"cache_read_input_tokens":2,"cache_creation_input_tokens":1,"output_tokens_details":{"thinking_tokens":3}})},
                "modelUsage":if fail {json!({})} else {model_usage},"total_cost_usd":if fail {0.0} else {0.012}}));
            if args.iter().any(|arg| arg == "--fake-own-turn") {
                // A background task reports with nobody asking: words first, its result a moment later.
                let first = !std::mem::replace(&mut own_turn_done, true);
                if first {
                    let _ = io::stdout().flush();
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    emit(json!({"type":"assistant","message":{"model":"claude-sonnet-test","content":[{"type":"text","text":"The build finished."}]}}));
                    let _ = io::stdout().flush();
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    emit(json!({"type":"result","is_error":false,"num_turns":1,"origin":{"kind":"task-notification"},"session_id":session_id,"result":"The build finished.","usage":{"input_tokens":3,"output_tokens":2},"modelUsage":{}}));
                }
            }
            if exit_after_turn {
                let _ = io::stdout().flush();
                std::process::exit(0);
            }
        } else if input["type"] == "control_response"
            && args.iter().any(|arg| arg == "--fake-tool-permission")
        {
            if input["response"]["request_id"] == 21 {
                let allowed = input["response"]["response"]["behavior"] == "allow";
                let (result, is_error) = if allowed { ("fake response", false) } else { ("fake permission denied", false) };
                emit(json!({"type":"result","is_error":is_error,"session_id":session_id,
                    "result":result,"usage":{"input_tokens":3,"output_tokens":2},
                    "modelUsage":{},"total_cost_usd":0.0}));
            }
        } else if input["type"] == "control_response"
            && args.iter().any(|arg| arg == "--fake-permission-roundtrip")
            && input["response"]["subtype"] == "success"
                && input["response"]["request_id"] == 17
                && input["response"]["response"]["behavior"] == "allow"
            {
                emit(json!({"type":"result","is_error":false,"session_id":session_id,
                    "result":"fake response","usage":{"input_tokens":3,"output_tokens":2},
                    "modelUsage":{},"total_cost_usd":0.0}));
            }
    }
}
