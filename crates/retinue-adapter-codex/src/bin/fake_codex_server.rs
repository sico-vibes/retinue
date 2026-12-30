use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::OpenOptions,
    io::{self, BufRead, Write},
};

#[path = "wire_support/wire_replay.rs"]
mod wire_replay;

macro_rules! out_line {
    ($value:expr) => {{
        let value = $value;
        wire_replay::out(&value);
        println!("{}", value);
        let _ = io::stdout().flush();
    }};
}

fn main() {
    wire_replay::init("codex", "0.159.3");
    if let Some(path) = wire_replay::replay_path_from_args() {
        std::process::exit(wire_replay::run_replay(&path));
    }
    let mut iter = std::env::args().skip(1);
    let mut record = None;
    let mut pidfile = None;
    let mut wait_for = None;
    let mut mode = String::new();
    while let Some(a) = iter.next() {
        match a.as_str() {
            "--record" => record = iter.next(),
            "--pidfile" => pidfile = iter.next(),
            "--wait-for" => wait_for = iter.next(),
            "--mode" => mode = iter.next().unwrap_or_default(),
            _ => {}
        }
    }
    if mode == "cannot-start" {
        eprintln!("reading config.toml\ninvalid value for `model`\n{{\"level\":\"info\"}}");
        std::process::exit(1);
    }
    let crash_enabled = matches!(mode.as_str(), "crash" | "crash-reject" | "crash-mixed" | "archived")
        && pidfile.as_ref().is_some_and(|path| !std::path::Path::new(path).exists());
    let archived_mode = matches!(mode.as_str(), "archived" | "archived-still" | "unarchive-refused");
    let mut archived = archived_mode;
    if let Some(path) = pidfile.as_ref() {
        std::fs::write(path, std::process::id().to_string()).unwrap();
    }
    let mut log = record.map(|p| {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .unwrap()
    });
    let mut turn = 0;
    let mut thread = 0;
    let mut active_turns = HashMap::<String, String>::new();
    for line in io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        wire_replay::input(&v);
        if let Some(f) = log.as_mut() {
            let mut recorded = v.clone();
            if recorded["params"]["developerInstructions"].is_string() {
                let actual = v["params"]["developerInstructions"].as_str().unwrap();
                recorded["params"]["developerInstructionsSha256"] = json!(retinue_agent_core::instruction_sha256(actual));
                recorded["params"]["developerInstructionsPresent"] = json!(true);
                recorded["params"]["developerInstructionsExact"] = json!(actual == "sentinel instruction");
                recorded["params"]["developerInstructions"] = json!("[redacted]");
            }
            if recorded["params"]["collaborationMode"].is_object() {
                let settings = &mut recorded["params"]["collaborationMode"]["settings"];
                if settings["developer_instructions"].is_string() {
                    let actual = v["params"]["collaborationMode"]["settings"]["developer_instructions"].as_str().unwrap();
                    settings["developerInstructionsSha256"] = json!(retinue_agent_core::instruction_sha256(actual));
                    settings["developerInstructionsPresent"] = json!(true);
                    settings["developer_instructions"] = json!("[redacted]");
                } else {
                    settings["developerInstructionsPresent"] = json!(false);
                }
            }
            if recorded["params"]["input"][0]["text"].is_string() {
                let actual = v["params"]["input"][0]["text"].as_str().unwrap();
                recorded["params"]["input"][0]["textSha256"] = json!(retinue_agent_core::instruction_sha256(actual));
                recorded["params"]["input"][0]["textPresent"] = json!(true);
                recorded["params"]["input"][0]["textExact"] = json!(actual == "hello");
                recorded["params"]["input"][0]["text"] = json!("[redacted]");
            }
            writeln!(f, "{recorded}").unwrap();
            let _ = f.flush();
        }
        let method = v["method"].as_str().unwrap_or("");
        if method == "initialized" {
            continue;
        }
        let id = v["id"].clone();
        if (method == "turn/start" && mode == "reject")
            || (method == "thread/start" && mode == "reject-start")
        {
            if method == "thread/start" {
                if let Some(path) = wait_for.as_ref() {
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
                    while !std::path::Path::new(path).exists() && std::time::Instant::now() < deadline {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
            out_line!(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"requested turn option rejected"}})
            );
            continue;
        }
        if method == "thread/resume" && archived {
            let thread_id = v["params"]["threadId"].as_str().unwrap_or("thread-1");
            out_line!(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32600,"message":format!("session {thread_id} is archived. Run `codex unarchive {thread_id}` to unarchive it first.")}}));
            continue;
        }
        if method == "thread/unarchive" && archived_mode {
            let thread_id = v["params"]["threadId"].as_str().unwrap_or("").to_owned();
            if mode == "unarchive-refused" {
                out_line!(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"unarchive refused"}}));
            } else {
                if mode == "archived" { archived = false; }
                out_line!(json!({"jsonrpc":"2.0","id":id,"result":{"threadId":thread_id}}));
            }
            continue;
        }
        if method == "thread/resume" && (mode.starts_with("resume-") || (mode == "crash-reject" && !crash_enabled)) {
            let message = if mode == "resume-reject" || mode == "crash-reject" {
                "thread not found"
            } else {
                "requested startup option rejected"
            };
            out_line!(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":message}}));
            continue;
        }
        let params = &v["params"];
        if method == "turn/steer" {
            let thread_id = params["threadId"].as_str().unwrap_or("");
            let expected = params["expectedTurnId"].as_str().unwrap_or("");
            let active = active_turns.get(thread_id).cloned();
            let error = if mode == "steer-reject" {
                Some(json!({"code":-32000,"message":"steer rejected"}))
            } else if mode == "steer-stale" || active.as_deref() != Some(expected) {
                Some(json!({"code":-32000,"message":"expected turn is not active"}))
            } else {
                None
            };
            match error {
                Some(error) => out_line!(json!({"jsonrpc":"2.0","id":id,"error":error})),
                None => out_line!(json!({"jsonrpc":"2.0","id":id,"result":{"turnId":expected}})),
            }
            continue;
        }
        if method == "thread/list" && mode == "liveness-ignore" {
            // A wedged app-server: the process stays alive but never answers.
            continue;
        }
        let (result, notes) = match method {
            "initialize" => (
                json!({"serverInfo":{"name":"fake","version":"1"}}),
                if mode == "startup-warnings" {
                    vec![
                        json!({"jsonrpc":"2.0","method":"configWarning","params":{"summary":"features.rmcp_client is ignored","path":"C:\\Users\\someone\\.codex\\config.toml"}}),
                        json!({"jsonrpc":"2.0","method":"warning","params":{"message":"`[features].multi_agent` is deprecated"}}),
                        json!({"jsonrpc":"2.0","method":"deprecationNotice","params":{"summary":"Under-development features enabled"}}),
                    ]
                } else {
                    vec![]
                },
            ),
            "thread/list" => (json!({"data":[],"nextCursor":null}), vec![]),
            // The provider's own record of a conversation. A delivery that was
            // never acknowledged is resolved by reading it, not by guessing:
            // `--mode history-present` and `--mode history-absent` give a thread
            // that does or does not carry the message, and any other mode gives
            // a thread with no turns at all ("cannot tell").
            "thread/read" => {
                let thread_id = params["threadId"].as_str().unwrap_or("thread-1");
                let user_text = match mode.as_str() {
                    "history-present" => Some("Please fix the failing test"),
                    "history-absent" => Some("An earlier message"),
                    _ => None,
                };
                let turns = match user_text {
                    Some(text) => json!([{"id":"turn-1","items":[{"type":"userMessage","id":"msg-1","content":[{"type":"text","text":text}]}]}]),
                    None => json!([]),
                };
                (json!({"thread":{"id":thread_id,"turns":turns}}), vec![])
            }
            "thread/start" => {
                thread += 1;
                let thread_id = format!("thread-{thread}");
                let tier = match params["serviceTier"].as_str() {
                    Some("fast") => Some("priority"),
                    Some(v) => Some(v),
                    None => None,
                };
                let model = if mode == "no-model" {
                    Value::Null
                } else {
                    json!(params["model"].as_str().unwrap_or("model-default"))
                };
                (
                    json!({"thread":{"id":thread_id},"model":model,"reasoningEffort":"low","serviceTier":tier}),
                    vec![],
                )
            }
            "thread/resume" => {
                let thread_id = params["threadId"].as_str().unwrap_or("thread-1");
                let mut notes = vec![
                    json!({"jsonrpc":"2.0","method":"thread/tokenUsage/updated","params":{"threadId":thread_id,"turnId":"stale-turn","tokenUsage":{"last":{"inputTokens":900,"outputTokens":99}}}}),
                ];
                if mode == "replay" {
                    notes.push(json!({"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"threadId":thread_id,"turnId":"old-turn","delta":"stale answer"}}));
                }
                let model = if mode == "no-model" {
                    Value::Null
                } else {
                    json!(params["model"].as_str().unwrap_or("model-default"))
                };
                (
                    json!({"thread":{"id":thread_id},"model":model,"reasoningEffort":"low","serviceTier":params["serviceTier"]}),
                    notes,
                )
            }
            "turn/start" => {
                turn += 1;
                let tid = format!("turn-{turn}");
                if mode == "noise" {
                    // T4 (10 December 2026) test seam: a CLI that reports its
                    // failure as plain text instead of its protocol.
                    println!("this is not json: the provider printed a failure");
                    let _ = io::stdout().flush();
                }
                let thread_id = params["threadId"].as_str().unwrap_or("thread-1");
                active_turns.insert(thread_id.to_owned(), tid.clone());
                let input_text = params["input"][0]["text"].as_str().unwrap_or("");
                if crash_enabled && input_text == "crash" {
                    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(100)); std::process::exit(23); });
                }
                let result = json!({"turn":{"id":tid}});
                let notes = if mode == "stall" {
                    Vec::new()
                } else if mode == "cancel-timeout" && input_text == "hold-a" {
                    vec![json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}})]
                } else if mode == "unanswerable" {
                    // Before the answer to turn/start, with that call's own id.
                    out_line!(json!({"jsonrpc":"2.0","id":id,"method":"currentTime/read","params":{"threadId":thread_id}}));
                    let secret = json!([{"id":"q","header":"Key","question":"Which key?","isSecret":true}]);
                    vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        json!({"jsonrpc":"2.0","id":911,"method":"item/tool/call","params":{"threadId":thread_id,"turnId":tid,"callId":"c","tool":"t","arguments":{}}}),
                        json!({"jsonrpc":"2.0","id":912,"method":"item/tool/requestUserInput","params":{"threadId":thread_id,"turnId":tid,"itemId":"i","questions":secret}}),
                        json!({"jsonrpc":"2.0","id":913,"method":"item/commandExecution/requestApproval","params":{"threadId":"another-thread","turnId":"t","itemId":"i","command":"make"}}),
                        json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":thread_id,"turn":{"id":tid,"status":"completed"}}}),
                    ]
                } else if mode == "approvals" {
                    let ask = |id: u32, method: &str, extra: Value| {
                        let mut params = json!({"threadId":thread_id,"turnId":tid,"itemId":"item-1","startedAtMs":0});
                        for (key, value) in extra.as_object().unwrap() { params[key] = value.clone(); }
                        json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
                    };
                    let access = json!({"cwd":"/work","permissions":{"network":{"enabled":true},"fileSystem":{"write":["/opt/cache"]}}});
                    vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        ask(901, "item/permissions/requestApproval", access.clone()),
                        ask(902, "item/permissions/requestApproval", access),
                        ask(903, "item/commandExecution/requestApproval", json!({"command":"make"})),
                    ]
                } else if mode == "background-command" {
                    let command = |id: &str, process: &str, status: &str| json!({"threadId":thread_id,"turnId":tid,"item":{"type":"commandExecution","id":id,"processId":process,"command":"npm run dev","commandActions":[],"cwd":".","status":status}});
                    vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        json!({"jsonrpc":"2.0","method":"item/started","params":command("cmd-done","p-done","inProgress")}),
                        json!({"jsonrpc":"2.0","method":"item/completed","params":command("cmd-done","p-done","completed")}),
                        json!({"jsonrpc":"2.0","method":"item/commandExecution/terminalInteraction","params":{"threadId":thread_id,"turnId":tid,"itemId":"cmd-earlier","processId":"p-earlier-turn","stdin":""}}),
                        json!({"jsonrpc":"2.0","method":"item/started","params":command("cmd-live","p-live","inProgress")}),
                    ]
                } else if mode == "replay" {
                    vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        json!({"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"threadId":thread_id,"turnId":tid,"delta":"new answer"}}),
                        json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":thread_id,"turn":{"id":tid,"status":"completed"}}}),
                    ]
                } else if mode == "activity" {
                    vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        json!({"jsonrpc":"2.0","method":"item/started","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"commandExecution","id":"cmd-modern","command":"cargo test -p retinue-storage","commandActions":[],"cwd":"D:/project","status":"inProgress"}}}),
                        json!({"jsonrpc":"2.0","method":"item/commandExecution/outputDelta","params":{"threadId":thread_id,"turnId":tid,"itemId":"cmd-modern","delta":"first "}}),
                        json!({"jsonrpc":"2.0","method":"item/commandExecution/outputDelta","params":{"threadId":thread_id,"turnId":tid,"itemId":"cmd-modern","delta":"chunk"}}),
                        json!({"jsonrpc":"2.0","method":"item/completed","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"commandExecution","id":"cmd-modern","command":"cargo test -p retinue-storage","commandActions":[],"cwd":"D:/project","aggregatedOutput":"first chunk","exitCode":0,"status":"completed"}}}),
                        json!({"jsonrpc":"2.0","method":"item/started","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"mcpToolCall","id":"mcp-modern","server":"retinue","tool":"message_blob","arguments":{"blob":"Gogo"},"status":"inProgress"}}}),
                        json!({"jsonrpc":"2.0","method":"item/mcpToolCall/progress","params":{"threadId":thread_id,"turnId":tid,"itemId":"mcp-modern","message":"Waiting for teammate"}}),
                        json!({"jsonrpc":"2.0","method":"item/completed","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"mcpToolCall","id":"mcp-modern","server":"retinue","tool":"message_blob","arguments":{"blob":"Gogo"},"result":{"content":[{"type":"text","text":"Sent to Gogo."}]},"error":null,"status":"completed"}}}),
                        json!({"jsonrpc":"2.0","method":"item/started","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"dynamicToolCall","id":"dynamic-modern","namespace":"search","tool":"find_page","arguments":{"query":"quota docs"},"status":"inProgress","contentItems":null}}}),
                        json!({"jsonrpc":"2.0","method":"item/completed","params":{"threadId":thread_id,"turnId":tid,"item":{"type":"dynamicToolCall","id":"dynamic-modern","namespace":"search","tool":"find_page","arguments":{"query":"quota docs"},"contentItems":[{"type":"inputText","text":"Found usage documentation."}],"success":true,"status":"completed"}}}),
                        json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":thread_id,"turn":{"id":tid,"status":"completed"}}}),
                    ]
                } else {
                    let (status, error) = match mode.as_str() {
                        "context" => ("failed", json!({"message":"maximum context length exceeded"})),
                        "fail" => ("failed", json!({"message":"fake failure"})),
                        "fail-auth" => ("failed", json!({"message":"unauthorized","codexErrorInfo":"unauthorized"})),
                        "fail-rate" => ("failed", json!({"message":"rate limit exceeded","codexErrorInfo":"rateLimitExceeded"})),
                        "fail-overload" => ("failed", json!({"message":"server overloaded","codexErrorInfo":"serverOverloaded"})),
                        _ => ("completed", Value::Null),
                    };
                    let mut notes = vec![
                        json!({"jsonrpc":"2.0","method":"turn/started","params":{"threadId":thread_id,"turn":{"id":tid}}}),
                        json!({"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"threadId":thread_id,"turnId":tid,"delta":format!("answer:{thread_id}")}}),
                        json!({"jsonrpc":"2.0","method":"thread/tokenUsage/updated","params":{"threadId":thread_id,"turnId":tid,"tokenUsage":{"last":{"inputTokens":10,"cachedInputTokens":2,"cacheWriteInputTokens":1,"outputTokens":4,"reasoningOutputTokens":3,"totalTokens":17}}}}),
                    ];
                    if mode == "echo-instructions" || mode == "echo-other" {
                        let developer = if mode == "echo-other" {
                            json!("other instructions")
                        } else {
                            params["collaborationMode"]["settings"]["developer_instructions"].clone()
                        };
                        let model = params["model"].as_str().unwrap_or("model-default");
                        notes.push(json!({"jsonrpc":"2.0","method":"thread/settings/updated","params":{"threadId":thread_id,"threadSettings":{"collaborationMode":{"mode":"default","settings":{"model":model,"developer_instructions":developer}}}}}));
                    }
                    notes.push(json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":thread_id,"turn":{"id":tid,"status":status,"error":error}}}));
                    notes
                };
                (result, notes)
            }
            "thread/backgroundTerminals/list" if mode == "background-command" => {
                // Two pages: the reader has to follow the cursor to find its own.
                let page = if params["cursor"].is_null() { json!({"data":[{"processId":"p-earlier-turn"}],"nextCursor":"2"}) } else { json!({"data":[{"processId":"p-live","command":"npm run dev"}],"nextCursor":null}) };
                (page, vec![])
            }
            "thread/backgroundTerminals/terminate" => (json!({"terminated":params["processId"] != "p-gone"}), vec![]),
            "turn/interrupt" => {
                let thread_id = params["threadId"].as_str().unwrap_or("thread-1");
                if mode == "cancel-timeout" && thread_id == "thread-1" { continue; }
                let notes = active_turns.remove(thread_id).map(|tid| vec![
                    json!({"jsonrpc":"2.0","method":"turn/completed","params":{"threadId":thread_id,"turn":{"id":tid,"status":"interrupted"}}}),
                ]).unwrap_or_default();
                (json!({}), notes)
            }
            "model/list" => {
                if mode == "stall" {
                    continue;
                }
                let page = if params["cursor"].is_null() {
                    json!({"data":[{"id":"m1","displayName":"Model One","supportedReasoningEfforts":[{"reasoningEffort":"low"}],"defaultReasoningEffort":"low","serviceTiers":[{"id":"priority","name":"Fast"}],"defaultServiceTier":null}],"nextCursor":"page-2"})
                } else {
                    json!({"data":[{"id":"m2","displayName":"Model Two","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"defaultReasoningEffort":"high","serviceTiers":[],"defaultServiceTier":null}],"nextCursor":null})
                };
                (page, vec![])
            }
            "account/rateLimits/read" => {
                if mode == "stall" { continue; }
                (json!({
                    "ordinaryUsageAllowed": true,
                    "rateLimitsByLimitId": {
                        "codex": {
                            "limitName": "Codex",
                            "primary": {"usedPercent": 42, "resetsAt": 1790000000, "windowDurationMins": 300},
                            "secondary": {"usedPercent": 12, "resetsAt": 1790300000, "windowDurationMins": 10080}
                        }
                    },
                    "rateLimits": {"primary":{"usedPercent":42},"secondary":{"usedPercent":12}},
                    "rateLimitResetCredits": {
                        "availableCount": 1,
                        "credits": [{"status": "available", "expiresAt": 1790000000}]
                    }
                }), vec![])
            }
            "account/rateLimitResetCredit/consume" => {
                // The idempotency key is the daemon's; the fake records it in the log.
                (json!({"outcome": "reset"}), vec![])
            }
            _ => (json!({}), vec![]),
        };
        if !id.is_null() {
            out_line!(json!({"jsonrpc":"2.0","id":id,"result":result}));
        }
        if method == "thread/start" && mode == "exit-after-thread-start" {
            // A process that dies between turns, for the liveness probe.
            return;
        }
        if method == "turn/start"
            && ((mode == "interleave" && v["params"]["input"][0]["text"] == "slow")
                || (mode == "cancel-timeout" && v["params"]["input"][0]["text"] == "stream-b"))
        {
            let (immediate, delayed): (Vec<_>, Vec<_>) = notes.into_iter().partition(|note| {
                note["method"] == "turn/started"
                    || (mode == "cancel-timeout" && note["method"] == "item/agentMessage/delta")
            });
            for note in immediate { out_line!(note); }
            let delay = if mode == "cancel-timeout" { 2500 } else { 5000 };
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                for note in delayed { out_line!(note); }
            });
        } else if method == "turn/start" && matches!(mode.as_str(), "crash" | "crash-reject" | "crash-mixed" | "archived") && crash_enabled
            && (mode != "crash-mixed" && mode != "archived" || v["params"]["input"][0]["text"] == "crash")
        {
            for note in notes.into_iter().filter(|note| note["method"] == "turn/started") { out_line!(note); }
        } else {
            for note in notes {
                out_line!(note);
            }
        }
    }
}
