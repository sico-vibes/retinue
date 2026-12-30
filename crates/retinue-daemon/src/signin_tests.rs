//! 3 December 2026: the in-app sign-in's own gate.
//!
//! Every flow is driven by a script fixture that stands in for `agy`/`grok`: it
//! prints a link (and sometimes a device code), answers the ACP probe, and exits
//! on demand. The tests prove the things the owner's amendment names: only an
//! allowed HTTPS link is surfaced, no other output reaches an answer or an
//! event, the pasted code goes to the child's stdin and nowhere else, success
//! waits for the ACP probe, the deadlines kill the child, and a second start
//! joins the running flow.

use crate::{
    phase2a_tests::state,
    signin::{allowed_url, allowed_url_in_line, cancel, opencode_list_has, start_with, status, submit, user_code_in, StartRequest, Timeouts},
};
use retinue_agent_core::{AdapterError, AgentAdapter, AgentCapabilities, AgentEvent, RuntimeSpec, SessionHandle};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

/// The flow table is process-wide, so its tests take turns.
fn serial() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

enum Login {
    /// An allowed link among a look-alike, an insecure link and a secret.
    UrlWithNoise,
    /// Only a look-alike: the flow must fail `no_link` and surface nothing.
    OnlyDisallowed,
    /// An allowed link, then one line from stdin written to `code.txt`.
    ReadCode,
    /// The device-code screen: a link and the short code beside it.
    GrokDevice,
    /// A link, then exit 0, so the probe alone decides the outcome.
    GrokExit,
    /// Claude Code's `auth login`: its browser line and link, then exit 0.
    ClaudeExit,
    /// A link, then a sleep, then a marker file; a killed child never writes it.
    SleepThenMark { seconds: u32, file: &'static str },
}

enum Probe {
    SignedIn,
    SignedOut,
    /// `claude auth status` answering signed in.
    ClaudeSignedIn,
    /// Codex's app-server answering `account/read`.
    CodexSignedIn,
}

fn fixture(login: Login, probe: Probe) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("retinue-signin-test-{}-{}", std::process::id(), uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let (name, login_win, login_unix) = login_body(&login);
    let (probe_win, probe_unix) = probe_body(&probe);
    let (name, content) = if cfg!(windows) {
        (name, format!(
            // The interactive probes print their replies and then stay alive
            // for a moment: the parent reads the first reply before writing the
            // next request, and a child that already exited breaks that pipe
            // when the machine is busy. The parent kills the child when done.
            "@echo off\r\nif \"%1\"==\"acp\" if not \"%2\"==\"--login\" goto probe\r\nif \"%1\"==\"agent\" goto probe\r\nif \"%1\"==\"app-server\" goto probe\r\nif \"%1\"==\"auth\" if \"%2\"==\"status\" goto probe_once\r\nif \"%1\"==\"auth\" if \"%2\"==\"list\" goto probe_once\r\ngoto login\r\n:login\r\n{login_win}\r\nexit /b 0\r\n:probe\r\n{probe_win}\r\nping -n 20 127.0.0.1 >nul\r\nexit /b 0\r\n:probe_once\r\n{probe_win}\r\nexit /b 0\r\n"
        ))
    } else {
        (name, format!(
            "#!/bin/sh\r\nlogin() {{\r\n{login_unix}\r\n  exit 0\r\n}}\r\nprobe() {{\r\n{probe_unix}\r\n  exit 0\r\n}}\r\ncase \"$1\" in\r\n  acp) if [ \"$2\" = \"--login\" ]; then login; else probe; fi ;;\r\n  agent|app-server) probe ;;\r\n  auth) if [ \"$2\" = \"status\" ] || [ \"$2\" = \"list\" ]; then probe; else login; fi ;;\r\n  *) login ;;\r\nesac\r\n"
        ))
    };
    // A shell script with CR line endings fails on Linux (`sleep 5\r` is an
    // invalid interval, so the fake login exits at once): `sh` gets LF only.
    let content = if cfg!(windows) { content } else { content.replace("\r\n", "\n") };
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    (path, dir)
}

fn login_body(login: &Login) -> (&'static str, String, String) {
    let (name, win, unix): (&'static str, String, String) = match login {
        Login::UrlWithNoise => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            [
                "echo https://evil.example/not-allowed",
                "echo account-token-SECRET-abc123",
                "echo http://accounts.google.com/insecure",
                "echo https://accounts.google.com/o/oauth2/auth?client_id=abc",
                "ping -n 6 127.0.0.1 >nul",
            ]
            .join("\r\n"),
            [
                "  echo 'https://evil.example/not-allowed'",
                "  echo 'account-token-SECRET-abc123'",
                "  echo 'http://accounts.google.com/insecure'",
                "  echo 'https://accounts.google.com/o/oauth2/auth?client_id=abc'",
                "  sleep 5",
            ]
            .join("\r\n"),
        ),
        Login::OnlyDisallowed => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            ["echo https://evil.example/not-allowed", "ping -n 5 127.0.0.1 >nul"].join("\r\n"),
            ["  echo 'https://evil.example/not-allowed'", "  sleep 4"].join("\r\n"),
        ),
        Login::ReadCode => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            [
                "echo https://accounts.google.com/o/oauth2/auth?client_id=abc",
                "set /p CODE=",
                "echo %CODE% > \"%~dp0code.txt\"",
            ]
            .join("\r\n"),
            [
                "  echo 'https://accounts.google.com/o/oauth2/auth?client_id=abc'",
                "  IFS= read -r CODE",
                "  printf '%s' \"$CODE\" > \"$(dirname \"$0\")/code.txt\"",
            ]
            .join("\r\n"),
        ),
        Login::GrokDevice => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            [
                "echo Open https://auth.x.ai/device and enter code ABCD-EFGH",
                "ping -n 6 127.0.0.1 >nul",
            ]
            .join("\r\n"),
            [
                "  echo 'Open https://auth.x.ai/device and enter code ABCD-EFGH'",
                "  sleep 5",
            ]
            .join("\r\n"),
        ),
        Login::GrokExit => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            "echo Open https://auth.x.ai/device and enter code ABCD-EFGH".to_owned(),
            "  echo 'Open https://auth.x.ai/device and enter code ABCD-EFGH'".to_owned(),
        ),
        Login::ClaudeExit => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            ["echo Opening browser to sign in...", "echo https://claude.ai/oauth/authorize?code=true^&client_id=abc"].join("\r\n"),
            ["  echo 'Opening browser to sign in...'", "  echo 'https://claude.ai/oauth/authorize?code=true&client_id=abc'"].join("\r\n"),
        ),
        Login::SleepThenMark { seconds, file } => (
            if cfg!(windows) { "login.cmd" } else { "login.sh" },
            format!(
                "echo https://accounts.google.com/o/oauth2/auth?client_id=abc\r\nping -n {} 127.0.0.1 >nul\r\necho alive > \"%~dp0{file}\"",
                seconds + 1
            ),
            format!(
                "  echo 'https://accounts.google.com/o/oauth2/auth?client_id=abc'\r\n  sleep {seconds}\r\n  printf alive > \"$(dirname \"$0\")/{file}\""
            ),
        ),
    };
    (name, win, unix)
}

fn probe_body(probe: &Probe) -> (String, String) {
    match probe {
        Probe::SignedIn => (
            [
                "echo {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
                "echo {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"s1\"}}",
            ]
            .join("\r\n"),
            // Like a real agent, read each request before answering: a fixture
            // that exits first breaks the pipe the next request goes to (Linux CI).
            [
                "  IFS= read -r _",
                "  printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'",
                "  IFS= read -r _",
                "  IFS= read -r _",
                "  printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"s1\"}}'",
            ]
            .join("\r\n"),
        ),
        Probe::ClaudeSignedIn => (
            "echo {\"loggedIn\": true, \"authMethod\": \"claude.ai\"}".to_owned(),
            "  printf '%s\\n' '{\"loggedIn\": true, \"authMethod\": \"claude.ai\"}'".to_owned(),
        ),
        Probe::CodexSignedIn => (
            [
                r#"echo {"id":1,"result":{}}"#,
                r#"echo {"id":2,"result":{"account":{"type":"chatgpt","email":"new@example.com","planType":"plus"}}}"#,
            ]
            .join("\r\n"),
            [
                "  IFS= read -r _",
                r#"  printf '%s\n' '{"id":1,"result":{}}'"#,
                "  IFS= read -r _",
                "  IFS= read -r _",
                r#"  printf '%s\n' '{"id":2,"result":{"account":{"type":"chatgpt","email":"new@example.com","planType":"plus"}}}'"#,
            ]
            .join("\r\n"),
        ),
        Probe::SignedOut => (
            [
                "echo {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}",
                "echo {\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}",
            ]
            .join("\r\n"),
            [
                "  IFS= read -r _",
                "  printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}'",
                "  IFS= read -r _",
                "  IFS= read -r _",
                "  printf '%s\\n' '{\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}'",
            ]
            .join("\r\n"),
        ),
    }
}

fn command(script: &Path) -> (PathBuf, Vec<String>) {
    #[cfg(windows)]
    {
        let shell = std::env::var_os("ComSpec").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("cmd.exe"));
        (shell, vec!["/C".into(), "call".into(), script.display().to_string()])
    }
    #[cfg(not(windows))]
    {
        (PathBuf::from("/bin/sh"), vec![script.display().to_string()])
    }
}

/// Grok Build's device-code sign-in ("Use a code instead"); its default is
/// the browser login.
fn grok_code() -> StartRequest {
    StartRequest { provider: "grok".into(), method: "code".into(), account_id: None }
}

fn timeouts(no_link: Duration, total: Duration) -> Timeouts {
    Timeouts { no_link, total }
}

/// Generous deadlines for a test that expects the flow to finish: a full run
/// saturates the machine and `cmd` can take seconds just to start the script.
fn generous() -> Timeouts {
    timeouts(Duration::from_secs(30), Duration::from_secs(60))
}

async fn wait_for(flow_id: &str, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let value = status(flow_id).await.unwrap();
        if done(&value) {
            return value;
        }
        assert!(Instant::now() < deadline, "the flow never reached the expected state: {value}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn event_payloads(rx: &mut tokio::sync::broadcast::Receiver<retinue_protocol::EventEnvelope>, kind: &str) -> Vec<Value> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if event.event_type == kind {
            out.push(event.payload);
        }
    }
    out
}

#[tokio::test]
async fn only_an_allowed_https_url_is_surfaced_and_nothing_else_is_read() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, mut rx) = state();
    let (script, _dir) = fixture(Login::UrlWithNoise, Probe::SignedIn);
    let started = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    assert_eq!(started["provider"], "antigravity");
    assert_eq!(started["needsCode"], true);
    let _ = wait_for(&flow_id, |value| value["url"].is_string()).await;
    let value = status(&flow_id).await.unwrap();
    assert_eq!(value["url"], json!("https://accounts.google.com/o/oauth2/auth?client_id=abc"));
    assert_eq!(value["userCode"], Value::Null, "Antigravity pastes a code; it prints none");
    let text = value.to_string();
    for forbidden in ["SECRET", "evil", "insecure", "not-allowed"] {
        assert!(!text.contains(forbidden), "{forbidden} must never be surfaced: {text}");
    }
    let events = event_payloads(&mut rx, "account.signIn.changed");
    assert!(!events.is_empty(), "the panel is told when the link arrives");
    for event in events {
        assert_eq!(event.as_object().unwrap().keys().count(), 3, "the event is content-free: {event}");
        assert!(event.get("url").is_none() && event.get("userCode").is_none(), "{event}");
    }
    cancel(&flow_id).await.unwrap();
}

#[tokio::test]
async fn a_look_alike_or_insecure_link_is_never_surfaced_and_fails_no_link() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, _dir) = fixture(Login::OnlyDisallowed, Probe::SignedIn);
    let started = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), timeouts(Duration::from_millis(400), Duration::from_secs(2)))
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let value = wait_for(&flow_id, |value| value["phase"] == "failed").await;
    assert_eq!(value["phase"], "failed");
    assert_eq!(value["reason"], "no_link");
    assert_eq!(value["url"], Value::Null);
    assert!(!value.to_string().contains("evil"));
}

#[tokio::test]
async fn the_code_goes_to_stdin_and_success_waits_for_the_probe() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, dir) = fixture(Login::ReadCode, Probe::SignedIn);
    let started = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let _ = wait_for(&flow_id, |value| value["url"].is_string()).await;

    // A bad code is refused with fixed text that never repeats it.
    let empty = submit(&flow_id, "   ").await.unwrap_err();
    assert_eq!(empty.1.code, "invalid_argument");
    let long = "x".repeat(513);
    let too_long = submit(&flow_id, &long).await.unwrap_err();
    assert_eq!(too_long.1.code, "invalid_argument");
    assert!(!too_long.1.message.contains(&long));

    let code = "abcd-1234";
    let verifying = submit(&flow_id, code).await.unwrap();
    assert_eq!(verifying["phase"], "verifying");
    assert!(!verifying.to_string().contains(code), "the code is never echoed: {verifying}");

    let done = wait_for(&flow_id, |value| value["phase"] == "succeeded").await;
    assert_eq!(done["phase"], "succeeded");
    let written = std::fs::read_to_string(dir.join("code.txt")).unwrap();
    assert_eq!(written.trim(), code, "the child read the one line Retinue wrote");
}

#[tokio::test]
async fn a_login_that_exits_zero_is_still_not_success_until_the_probe_agrees() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, _dir) = fixture(Login::GrokExit, Probe::SignedOut);
    let started = start_with(&st, grok_code(), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    assert_eq!(started["needsCode"], false);
    let value = wait_for(&flow_id, |value| value["phase"] == "failed").await;
    assert_eq!(value["phase"], "failed");
    assert_eq!(value["reason"], "not_signed_in");
    assert_eq!(value["url"], json!("https://auth.x.ai/device"));
    assert_eq!(value["userCode"], json!("ABCD-EFGH"), "the device code beside the link is shown");
}

#[tokio::test]
async fn a_grok_device_code_is_shown_while_the_cli_waits() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, _dir) = fixture(Login::GrokDevice, Probe::SignedIn);
    let started = start_with(&st, grok_code(), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let value = wait_for(&flow_id, |value| value["userCode"].is_string()).await;
    assert_eq!(value["phase"], "waiting");
    assert_eq!(value["url"], json!("https://auth.x.ai/device"));
    assert_eq!(value["userCode"], json!("ABCD-EFGH"));
    cancel(&flow_id).await.unwrap();
}

#[tokio::test]
async fn the_total_timeout_expires_the_flow_and_kills_the_child() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, dir) = fixture(Login::SleepThenMark { seconds: 3, file: "alive.txt" }, Probe::SignedIn);
    let started = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), timeouts(Duration::from_secs(2), Duration::from_millis(400)))
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let value = wait_for(&flow_id, |value| value["phase"] == "expired").await;
    assert_eq!(value["phase"], "expired");
    // The child's whole tree is killed, so its late marker never appears.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!dir.join("alive.txt").exists(), "a killed login must not keep running");
}

#[tokio::test]
async fn cancel_kills_the_child_and_answers_cancelled() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, dir) = fixture(Login::SleepThenMark { seconds: 3, file: "alive.txt" }, Probe::SignedIn);
    let started = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let _ = wait_for(&flow_id, |value| value["phase"] == "waiting").await;
    let cancelled = cancel(&flow_id).await.unwrap();
    assert_eq!(cancelled["phase"], "cancelled");
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!dir.join("alive.txt").exists(), "a cancelled login must not keep running");
}

#[tokio::test]
async fn a_second_start_joins_the_flow_already_running() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, _dir) = fixture(Login::UrlWithNoise, Probe::SignedIn);
    let first = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), generous())
        .await
        .unwrap();
    let second = start_with(&st, StartRequest::provider("antigravity"), Some(command(&script)), generous())
        .await
        .unwrap();
    assert_eq!(first["flowId"], second["flowId"], "one flow per provider answers the running one");
    cancel(first["flowId"].as_str().unwrap()).await.unwrap();
}

#[tokio::test]
async fn an_unsupported_provider_is_refused() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    for provider in ["cursor", "pi", ""] {
        let refused = start_with(&st, StartRequest::provider(provider), None, Timeouts::default()).await.unwrap_err();
        assert_eq!(refused.1.code, "invalid_argument", "{provider}");
    }
    // A method the provider does not have is refused, not guessed.
    let refused = start_with(&st, StartRequest { provider: "claude".into(), method: "copilot".into(), account_id: None }, None, Timeouts::default()).await.unwrap_err();
    assert_eq!(refused.1.code, "invalid_argument");
    // A named account must exist; its folder is never taken from the window.
    let refused = start_with(&st, StartRequest { provider: "claude".into(), method: String::new(), account_id: Some("nope".into()) }, None, Timeouts::default()).await.unwrap_err();
    assert_eq!(refused.1.code, "not_found");
}

/// 4 December 2026: Claude Code signs in through its own `claude auth login`,
/// with no terminal window; success is `claude auth status`, not the exit code.
#[tokio::test]
async fn claude_signs_in_with_its_own_login_and_its_own_status() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let (script, _dir) = fixture(Login::ClaudeExit, Probe::ClaudeSignedIn);
    let started = start_with(&st, StartRequest::provider("claude"), Some(command(&script)), generous())
        .await
        .unwrap();
    assert_eq!(started["method"], "browser");
    assert_eq!(started["opensBrowser"], true, "the CLI opens the browser; the link is the fallback");
    assert_eq!(started["acceptsCode"], true, "Claude's page may show a code to paste");
    assert_eq!(started["needsCode"], false);
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let done = wait_for(&flow_id, |value| value["phase"] == "succeeded" || value["phase"] == "failed").await;
    assert_eq!(done["phase"], "succeeded", "{done}");
    assert_eq!(done["url"], json!("https://claude.ai/oauth/authorize?code=true&client_id=abc"));
}

/// 25 December 2026 (R1-02): a running Codex keeps the account it started with, so after
/// a sign-in to another one the old account went on being used, and billed.
#[tokio::test]
async fn a_codex_sign_in_replaces_the_running_codex_of_that_account_only() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    let dir = std::env::temp_dir().join(format!("retinue-codex-switch-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    *st.team.data_dir.lock().unwrap() = Some(dir.clone());
    let work = st.db.account_create("codex", "Work").unwrap()["id"].as_str().unwrap().to_owned();
    let mut bots = Vec::new();
    for (name, account) in [("Default", None), ("Worker", Some(work.as_str()))] {
        let mut fields = json!({"name": name, "runtimeId": "rt-test"});
        if let Some(account) = account { fields["accountId"] = json!(account); }
        bots.push(st.db.agent_create(&fields).unwrap().0["id"].as_str().unwrap().to_owned());
    }
    let adapter = Arc::new(RecordsStale::default());
    for (sid, provider, bot) in [("plain", "codex", None), ("bot-default", "codex", Some(&bots[0])), ("bot-work", "codex", Some(&bots[1])), ("other", "claude", None)] {
        st.db.create_session_for_agent(sid, "rt-test", provider, ".", sid, bot.map(String::as_str)).unwrap();
        st.sessions.lock().await.insert(sid.into(), crate::ActiveSession {
            handle: SessionHandle { session_id: sid.into(), provider_session_id: sid.into(), capabilities: AgentCapabilities::default() },
            runtime: RuntimeSpec { runtime_id: "rt-test".into(), provider: provider.into(), executable: "fake".into(), args: vec![], cwd: None },
            adapter: adapter.clone(), launch_approval_mode: retinue_agent_core::ApprovalMode::Ask,
        });
    }
    for (account, expected) in [(None, vec!["bot-default", "plain"]), (Some(work), vec!["bot-work"])] {
        let (script, _dir) = fixture(Login::ClaudeExit, Probe::CodexSignedIn);
        let request = StartRequest { provider: "codex".into(), method: String::new(), account_id: account };
        let started = start_with(&st, request, Some(command(&script)), generous()).await.unwrap();
        let done = wait_for(started["flowId"].as_str().unwrap(), |value| value["phase"] == "succeeded" || value["phase"] == "failed").await;
        assert_eq!(done["phase"], "succeeded", "{done}");
        let mut stale = std::mem::take(&mut *adapter.0.lock().unwrap());
        stale.sort();
        assert_eq!(stale, expected);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Records which conversations were told to leave their process.
#[derive(Default)]
struct RecordsStale(std::sync::Mutex<Vec<String>>);

#[async_trait::async_trait]
impl AgentAdapter for RecordsStale {
    async fn mark_stale(&self, session_id: &str) { self.0.lock().unwrap().push(session_id.into()); }
    async fn probe(&self, _: &RuntimeSpec) -> Result<retinue_agent_core::ProbeResult, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
    async fn new_session(&self, _: &RuntimeSpec, _: retinue_agent_core::NewSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
    async fn resume_session(&self, _: &RuntimeSpec, _: retinue_agent_core::ResumeSessionRequest, _: tokio::sync::mpsc::Sender<AgentEvent>) -> Result<SessionHandle, AdapterError> { Err(AdapterError::Unsupported("test".into())) }
    async fn prompt(&self, _: &SessionHandle, _: retinue_agent_core::PromptRequest) -> Result<(), AdapterError> { Ok(()) }
    async fn cancel(&self, _: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
    async fn reply_permission(&self, _: &str, _: &str) -> Result<(), AdapterError> { Ok(()) }
    async fn close_session(&self, _: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
}

#[tokio::test]
async fn a_claude_status_that_says_signed_out_is_not_success() {
    let _guard = serial().lock().await;
    crate::signin::clear_for_test();
    let (st, _rx) = state();
    // The ACP-shaped probe prints no `loggedIn: true`, so the account read is empty.
    let (script, _dir) = fixture(Login::ClaudeExit, Probe::SignedOut);
    let started = start_with(&st, StartRequest::provider("claude"), Some(command(&script)), generous())
        .await
        .unwrap();
    let flow_id = started["flowId"].as_str().unwrap().to_owned();
    let done = wait_for(&flow_id, |value| value["phase"] == "failed" || value["phase"] == "succeeded").await;
    assert_eq!(done["reason"], "not_signed_in", "{done}");
}

#[test]
fn opencode_counts_only_the_named_integration_with_a_connection() {
    let list = r#"[{"id":"opencode-go","name":"OpenCode Go","connections":[{"id":"a","label":"x","method":"key","type":"api"}]},{"id":"openai","name":"OpenAI","connections":[]}]"#;
    assert!(opencode_list_has(list, "opencode-go"));
    assert!(!opencode_list_has(list, "openai"), "listed without a connection is not signed in");
    assert!(!opencode_list_has(list, "github-copilot"));
    assert!(!opencode_list_has("not json", "openai"));
}

#[test]
fn each_vendors_own_sign_in_hosts_are_accepted_and_no_other() {
    for (family, url) in [
        ("claude", "https://claude.ai/oauth/authorize?code=true"),
        ("claude", "https://console.anthropic.com/oauth/code/callback"),
        ("openai", "https://auth.openai.com/oauth/authorize?response_type=code"),
        ("github", "https://github.com/login/device"),
    ] {
        assert!(allowed_url(family, url), "{family} {url}");
    }
    for (family, url) in [
        ("claude", "https://claude.ai.evil.example/x"),
        ("claude", "https://auth.openai.com/x"),
        ("openai", "https://openai.com.evil.example/x"),
        ("openai", "http://127.0.0.1:1455/auth/callback"),
        ("github", "https://gist.github.io/x"),
    ] {
        assert!(!allowed_url(family, url), "{family} {url}");
    }
}

#[test]
fn only_the_vendors_https_hosts_are_accepted() {
    for url in [
        "https://accounts.google.com/o/oauth2/auth?client_id=abc",
        "https://accounts.google.com:443/x",
        "https://antigravity.google/sign-in",
    ] {
        assert!(allowed_url("antigravity", url), "{url}");
    }
    for url in [
        "http://accounts.google.com/x",
        "https://accounts.google.com@evil.example/x",
        "https://accounts.google.com.evil.example/x",
        "https://antigravity.google.evil.example/x",
        "https://evil-accounts.google.com/x",
        "https://evil.example/accounts.google.com",
        "https://[::1]/x",
        "https:///x",
    ] {
        assert!(!allowed_url("antigravity", url), "{url}");
    }
    let long = format!("https://accounts.google.com/{}", "a".repeat(2100));
    assert!(!allowed_url("antigravity", &long));
    for url in [
        "https://auth.x.ai/device",
        "https://x.ai/device",
        "https://grok.com/device",
        "https://docs.grok.com/build/cli/reference",
        "https://cursor.com/docs/cli/reference/authentication",
    ] {
        assert!(allowed_url("grok", url), "{url}");
    }
    for url in ["https://evilx.ai/x", "https://x.ai.evil.example/x", "https://notgrok.com/x"] {
        assert!(!allowed_url("grok", url), "{url}");
    }
    assert_eq!(
        allowed_url_in_line("antigravity", "open https://evil.example/x then https://accounts.google.com/y"),
        Some("https://accounts.google.com/y".to_owned())
    );
}

#[test]
fn the_device_code_pattern_is_strict() {
    assert!(user_code_in("Enter code: ABCD-EFGH").as_deref() == Some("ABCD-EFGH"));
    assert!(user_code_in("ABCDEFGH").as_deref() == Some("ABCDEFGH"));
    for line in ["enter code: abcd-efgh", "ABCD-EFG", "ABCDE-FGH", "ABCD--FGH", "ABCD_EFGH"] {
        assert!(user_code_in(line).is_none(), "{line}");
    }
}

#[test]
fn the_four_methods_are_never_and_the_event_is_dropped() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/src/remote/tiers.json");
    let text = std::fs::read_to_string(path).expect("the remote policy table is readable");
    let policy: Value = serde_json::from_str(&text).expect("the remote policy table parses");
    let methods = policy["methods"].as_array().expect("methods");
    for method in ["account.signIn.start", "account.signIn.submit", "account.signIn.cancel", "account.signIn.status"] {
        let row = methods.iter().find(|row| row["method"] == method).unwrap_or_else(|| panic!("no rule for {method}"));
        assert_eq!(row["class"], "never", "{method}");
    }
    assert_eq!(policy["events"]["account.signIn.changed"], "drop");
}
