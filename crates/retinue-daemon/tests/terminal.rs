//! Lane B, end to end: a real `retinued`, a real shell, and the live frame
//! stream on `/v1/events` (28 November 2026).
//!
//! What this proves that a unit test cannot: `terminal.open` starts a shell in a
//! seeded conversation's project folder, `terminal.write` reaches it,
//! `terminal.output` arrives as a live-only frame (`live: true`, not a persisted
//! event), `terminal.state` replays the ring, `terminal.resize` takes the grid,
//! `terminal.close` takes the whole process tree down, and a daemon exit takes a
//! shell with it.
//!
//! The daemon is the built binary, so this test is the gate the Director runs:
//! `cargo test -p retinue-daemon --test terminal`.

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
    process::Command,
    time::timeout,
};
use tokio_tungstenite::{
    tungstenite::{client::IntoClientRequest, Message},
    WebSocketStream,
};

type Socket = WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

const MARKER: &str = "RETINUE_TERMINAL_OK";

async fn rpc(address: &str, token: &str, method: &str, params: Value) -> Value {
    let body = json!({"v":1,"id":"terminal-lane","method":method,"params":params}).to_string();
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("POST /v1/rpc HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let (_, body) = text.split_once("\r\n\r\n").expect("an HTTP body");
    serde_json::from_str(body).expect("a JSON reply")
}

async fn next_frame(socket: &mut Socket) -> Value {
    loop {
        let message = timeout(Duration::from_secs(30), socket.next())
            .await
            .expect("a frame arrives within 30 seconds")
            .expect("the socket stays open")
            .expect("a readable frame");
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).expect("a JSON frame");
        }
    }
}

/// Windows answers with a task row carrying the pid; a dead pid has no row.
#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    match std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).contains(&pid.to_string()),
        Err(_) => false,
    }
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// A killed tree should be gone at once; give the OS a moment before failing.
async fn wait_until_gone(pid: u32) -> bool {
    for _ in 0..100 {
        if !process_alive(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

/// The shell id this platform's test uses. Omitted means the daemon's default.
fn test_shell() -> Value {
    if cfg!(windows) { json!("cmd") } else { Value::Null }
}

#[tokio::test]
async fn a_shell_opens_echoes_replays_resizes_and_dies_with_its_owner() {
    let folder = std::env::temp_dir().join(format!("retinue-terminal-lane-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let project = folder.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project: PathBuf = project.canonicalize().unwrap();
    let db_path = folder.join("retinue.db");
    // A conversation row is all `terminal.open` needs from the database; creating
    // one through the RPC would need a discovered coding agent, which CI has not.
    {
        let db = retinue_storage::Storage::open(&db_path).unwrap();
        db.create_session("terminal-session", "rt-test", "test", &project.to_string_lossy(), "Terminal lane").unwrap();
        db.update_session_state("terminal-session", "idle").unwrap();
    }

    let mut daemon = Command::new(env!("CARGO_BIN_EXE_retinued"))
        .env("RETINUE_DB_PATH", &db_path)
        // A desktop shell passes its own pid; without it the daemon is headless
        // and deliberately omits the capability from its ready line.
        .env("RETINUE_PARENT_PID", std::process::id().to_string())
        .env_remove("RETINUE_HEADLESS")
        .env_remove("RETINUE_REMOTE_WEB_DIR")
        .env_remove("RETINUE_HOOK_BRIDGE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("the retinued binary starts");

    let stdout = daemon.stdout.take().unwrap();
    let mut lines = BufReader::new(stdout).lines();
    let first = timeout(Duration::from_secs(45), lines.next_line()).await.unwrap().unwrap().unwrap();
    let starting: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(starting["type"], "retinued.starting", "{first}");
    let line = timeout(Duration::from_secs(120), lines.next_line()).await.unwrap().unwrap().unwrap();
    let ready: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ready["type"], "retinued.ready");
    let address = ready["address"].as_str().unwrap().to_owned();
    let token = ready["capability"].as_str().unwrap().to_owned();

    // The event socket, with the capability the shell bridge also sends.
    let mut request = format!("ws://{address}/v1/events").into_client_request().unwrap();
    request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (mut socket, _) = timeout(Duration::from_secs(20), tokio_tungstenite::connect_async(request)).await.unwrap().unwrap();
    socket.send(Message::Text(json!({"v":1,"afterSequence":0}).to_string().into())).await.unwrap();
    loop {
        let frame = next_frame(&mut socket).await;
        if frame["type"] == "events.replay.complete" {
            break;
        }
    }

    let opened = rpc(&address, &token, "terminal.open", json!({"sessionId":"terminal-session","cols":100,"rows":30,"shell":test_shell()})).await;
    assert_eq!(opened["ok"], true, "open failed: {opened}");
    let terminal = &opened["result"]["terminal"];
    let id = terminal["id"].as_str().expect("an id").to_owned();
    assert!(id.starts_with("term-"), "the daemon assigns the id: {id}");
    let pid = terminal["pid"].as_u64().expect("the shell has a pid") as u32;
    assert_eq!(terminal["status"], "running");
    assert_eq!(terminal["sessionId"], "terminal-session");
    assert_eq!(terminal["cols"], 100);
    assert_eq!(terminal["rows"], 30);

    let written = rpc(&address, &token, "terminal.write", json!({"id": id, "data": format!("echo {MARKER}\r")})).await;
    assert_eq!(written["ok"], true, "write failed: {written}");

    // The marker must arrive on the live channel, not on the persisted one.
    // Windows ConPTY asks the terminal for its cursor (`ESC[6n`) at start and
    // waits for the report, which xterm.js answers and a test must answer too.
    let mut seen = String::new();
    let mut answered_cursor = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while tokio::time::Instant::now() < deadline && !seen.contains(MARKER) {
        let frame = next_frame(&mut socket).await;
        assert_eq!(frame["v"], 1);
        if frame["type"] == "terminal.output" && frame["payload"]["id"] == json!(id) {
            assert_eq!(frame["live"], true, "an output frame is live-only: {frame}");
            assert!(frame["sequence"].as_u64().is_some(), "the envelope keeps a sequence field: {frame}");
            assert!(frame["payload"]["seq"].as_u64().unwrap_or(0) >= 1, "seq starts at 1: {frame}");
            let data = frame["payload"]["data"].as_str().unwrap_or("");
            seen.push_str(data);
            // Count in everything seen so far, so a query split across two frames still gets one answer.
            let asked = seen.matches("\u{1b}[6n").count();
            if asked > answered_cursor {
                answered_cursor = asked;
                rpc(&address, &token, "terminal.write", json!({"id": id, "data": "\u{1b}[1;1R"})).await;
            }
        }
    }
    assert!(seen.contains(MARKER), "the shell never echoed the marker; saw {seen:?}");

    let state = rpc(&address, &token, "terminal.state", json!({"id": id})).await;
    assert_eq!(state["ok"], true, "state failed: {state}");
    let history = state["result"]["history"].as_str().unwrap_or("");
    assert!(history.contains(MARKER), "the ring replays the screen; saw {history:?}");
    assert!(state["result"]["seq"].as_u64().unwrap_or(0) >= 1, "state reports the last seq: {state}");

    let resized = rpc(&address, &token, "terminal.resize", json!({"id": id, "cols": 120, "rows": 40})).await;
    assert_eq!(resized["ok"], true, "resize failed: {resized}");
    let listed = rpc(&address, &token, "terminal.list", json!({"sessionId":"terminal-session"})).await;
    let rows = listed["result"]["terminals"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{listed}");
    assert_eq!(rows[0]["cols"], 120);
    assert_eq!(rows[0]["rows"], 40);

    // 25 December 2026 (R1-14): the window asks before it closes a shell with a program in it.
    async fn becomes(address: &str, token: &str, id: &str, wanted: bool) -> Value {
        let mut last = Value::Null;
        for _ in 0..100 {
            last = rpc(address, token, "terminal.busy", json!({"id": id})).await;
            if last["result"]["running"] == wanted { break; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        last["result"]["running"].clone()
    }
    assert_eq!(becomes(&address, &token, &id, false).await, false, "a shell at its prompt runs nothing");
    let program = if cfg!(windows) { "ping -n 60 127.0.0.1\r" } else { "sleep 60\r" };
    rpc(&address, &token, "terminal.write", json!({"id": id, "data": program})).await;
    assert_eq!(becomes(&address, &token, &id, true).await, true, "a program runs in the shell");
    let unknown = rpc(&address, &token, "terminal.busy", json!({"id": "term-none"})).await;
    assert_eq!((&unknown["ok"], &unknown["result"]), (&json!(true), &json!({"running": null})), "it cannot be told, which is no error: {unknown}");

    let closed = rpc(&address, &token, "terminal.close", json!({"id": id})).await;
    assert_eq!(closed["ok"], true, "close failed: {closed}");
    let listed = rpc(&address, &token, "terminal.list", json!({})).await;
    assert_eq!(listed["result"]["terminals"].as_array().unwrap().len(), 0, "a closed terminal leaves the list: {listed}");
    assert!(wait_until_gone(pid).await, "the shell {pid} outlived terminal.close");

    // A shell must not outlive the daemon either.
    let opened = rpc(&address, &token, "terminal.open", json!({"sessionId":"terminal-session","cols":80,"rows":24,"shell":test_shell()})).await;
    assert_eq!(opened["ok"], true, "the second open failed: {opened}");
    let second_pid = opened["result"]["terminal"]["pid"].as_u64().expect("the second shell has a pid") as u32;
    assert!(process_alive(second_pid), "the second shell is running");

    // Close the socket first: the daemon's graceful shutdown waits for it.
    let _ = socket.close(None).await;
    drop(socket);
    let stop = rpc(&address, &token, "daemon.shutdown", json!({})).await;
    assert_eq!(stop["result"]["stopping"], true, "shutdown failed: {stop}");
    timeout(Duration::from_secs(30), daemon.wait()).await.expect("the daemon exits").expect("wait succeeds");
    assert!(wait_until_gone(second_pid).await, "the shell {second_pid} outlived the daemon");

    let _ = std::fs::remove_dir_all(&folder);
}
