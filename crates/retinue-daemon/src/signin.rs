//! The in-app sign-in: Antigravity (`agy`) and Grok Build (`grok`) since 3
//! December 2026; Claude Code, Codex and OpenCode since 4 December 2026, when
//! the owner retired their terminal-window sign-in ("Yes swtich them and the
//! same for grok bot and antigravity as well", AGENTS.md amendment of that day).
//!
//! Owner decision of 3 December 2026 ("Yes, approve it"): Settings may start the
//! vendor's own login command as a child of the daemon and read its standard
//! output for **one thing only**: a line that is the sign-in URL, validated
//! against the vendor's host, and, for a device code, the short code printed
//! beside it. The owner's pasted code is written to that child's stdin. Retinue
//! never reads a token, never parses an escape sequence, never retries, and
//! never stores or logs the URL, the output or the code. The credential is
//! written by the CLI in its own place; success is confirmed by the ACP
//! `initialize` + `session/new` probe, not by the login command's word alone.
//!
//! Each provider's own login opens the browser to the vendor's page and catches
//! the answer on its own loopback port (Claude, Codex, Grok, OpenCode's ChatGPT
//! sign-in); Antigravity's page shows a code the owner pastes (as in T3 Code),
//! and a device code (Grok's "use a code", GitHub Copilot) is shown beside its
//! link. Unlike OpenBot, which runs the vendor's OAuth itself and keeps the
//! token, Retinue never holds the credential. A named account (`accountId`)
//! runs the same command with that account's folder in the environment.
//! OpenCode providers that take only an API key keep `account.signIn`'s
//! terminal command: a key passed on a command line would be visible there.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use retinue_process::{prepare_command, ProcessTree, StdinWriter};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex as StdMutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command},
    sync::{Mutex, Notify},
    time::timeout,
};

/// A sign-in that prints no link within this window is failed with `no_link`.
const NO_LINK_TIMEOUT: Duration = Duration::from_secs(30);
/// The whole flow, from start to the CLI's exit, is bounded at five minutes.
const FLOW_TIMEOUT: Duration = Duration::from_secs(300);
/// A URL longer than this is not a sign-in link.
const MAX_URL_CHARS: usize = 2048;
/// One pasted code, trimmed, is at most this long.
const MAX_CODE_CHARS: usize = 512;
/// A single output line is kept only up to this many bytes; the rest of that
/// line is discarded as it streams, so a chatty CLI cannot grow memory.
const MAX_LINE_BYTES: usize = 64 * 1024;
/// The ACP probe's budget, matching `retinue-runtime`'s own sign-in probe.
const ACP_PROBE_TIMEOUT: Duration = Duration::from_secs(25);
/// A finished flow stays answerable for this long, so a window that reconnects
/// can read its last phase.
const RETAIN_FINISHED: Duration = Duration::from_secs(600);

/// How a finished login is proved: never by the login command's word alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verify {
    /// ACP `initialize` + `session/new` opens a session.
    Acp,
    /// The CLI's own account read (`claude auth status`, Codex's
    /// `account/read`), with the same account folder the login used.
    Account,
    /// `opencode auth list --format json` names this integration with a
    /// connection.
    OpenCode(&'static str),
}

/// One way to sign in: the provider's own login command and what its output
/// may carry.
struct SignInMethod {
    provider: &'static str,
    /// `browser` (the CLI opens the vendor's page and catches the answer
    /// itself), `code` (a device code, or a code the page shows), or an
    /// OpenCode integration (`chatgpt`, `copilot`).
    method: &'static str,
    command: &'static str,
    sign_in_args: &'static [&'static str],
    /// The page shows a code the owner must paste back (Antigravity).
    needs_code: bool,
    /// The page may show a code to paste, but the CLI usually finishes alone
    /// (Claude Code's "Paste code here if prompted").
    accepts_code: bool,
    /// A device code is printed beside the link and shown to the owner.
    device_code: bool,
    /// The CLI opens the browser itself; the link is the fallback.
    opens_browser: bool,
    /// Which vendor hosts the link may be on (see `host_allowed`).
    hosts: &'static str,
    verify: Verify,
}

/// The first row of a provider is its default method.
const METHODS: [SignInMethod; 7] = [
    SignInMethod { provider: "claude", method: "browser", command: "claude", sign_in_args: &["auth", "login"], needs_code: false, accepts_code: true, device_code: false, opens_browser: true, hosts: "claude", verify: Verify::Account },
    SignInMethod { provider: "codex", method: "browser", command: "codex", sign_in_args: &["login"], needs_code: false, accepts_code: false, device_code: false, opens_browser: true, hosts: "openai", verify: Verify::Account },
    SignInMethod { provider: "opencode", method: "chatgpt", command: "opencode", sign_in_args: &["auth", "login", "openai", "--method", "chatgpt-browser"], needs_code: false, accepts_code: false, device_code: false, opens_browser: true, hosts: "openai", verify: Verify::OpenCode("openai") },
    SignInMethod { provider: "opencode", method: "copilot", command: "opencode", sign_in_args: &["auth", "login", "github-copilot", "--method", "device", "--answer", "deploymentType=github.com"], needs_code: false, accepts_code: false, device_code: true, opens_browser: false, hosts: "github", verify: Verify::OpenCode("github-copilot") },
    SignInMethod { provider: "antigravity", method: "code", command: "agy", sign_in_args: &["acp", "--login"], needs_code: true, accepts_code: true, device_code: false, opens_browser: false, hosts: "antigravity", verify: Verify::Acp },
    SignInMethod { provider: "grok", method: "browser", command: "grok", sign_in_args: &["login", "--oauth"], needs_code: false, accepts_code: false, device_code: false, opens_browser: true, hosts: "grok", verify: Verify::Acp },
    SignInMethod { provider: "grok", method: "code", command: "grok", sign_in_args: &["login", "--device-auth"], needs_code: false, accepts_code: false, device_code: true, opens_browser: false, hosts: "grok", verify: Verify::Acp },
];

/// The named method, or the provider's default when `method` is empty.
fn method_row(provider: &str, method: &str) -> Option<&'static SignInMethod> {
    METHODS.iter().find(|row| row.provider == provider && (method.is_empty() || row.method == method))
}

fn provider_known(provider: &str) -> bool {
    METHODS.iter().any(|row| row.provider == provider)
}

/// Whether `host` is one the vendor's own sign-in page is served from. `family`
/// is a method's `hosts`: `claude` (claude.ai, claude.com, anthropic.com, the
/// hosts `claude auth login` prints), `openai` (auth.openai.com and chatgpt.com,
/// for Codex and OpenCode's ChatGPT sign-in), `github` (GitHub's device page),
/// `antigravity` and `grok`.
///
/// Antigravity's link is Google's account page (`accounts.google.com`, the host
/// T3 Code checks with `startsWith("https://accounts.google.com/")`), plus the
/// product's own `antigravity.google` page should the CLI print that instead.
/// Grok Build's is xAI's OAuth host `auth.x.ai` plus the product's own `x.ai`,
/// `grok.com` and `cursor.com` pages (`docs.grok.com/build/cli/reference`,
/// `cursor.com/docs/cli/reference/authentication`). A look-alike is refused.
fn host_allowed(family: &str, host: &str) -> bool {
    let within = |domain: &str| host == domain || host.ends_with(&format!(".{domain}"));
    match family {
        "claude" => within("claude.ai") || within("claude.com") || within("anthropic.com"),
        "openai" => within("openai.com") || within("chatgpt.com"),
        "github" => within("github.com"),
        "antigravity" => host == "accounts.google.com" || host == "antigravity.google" || host.ends_with(".antigravity.google"),
        "grok" => {
            host == "x.ai"
                || host.ends_with(".x.ai")
                || host == "grok.com"
                || host.ends_with(".grok.com")
                || host == "cursor.com"
                || host.ends_with(".cursor.com")
        }
        _ => false,
    }
}

/// A sign-in URL: HTTPS only, no userinfo, a real host, at most 2,048 characters,
/// and the vendor's own host.
pub(crate) fn allowed_url(provider: &str, url: &str) -> bool {
    if url.len() > MAX_URL_CHARS || url.chars().any(char::is_control) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Userinfo (`https://accounts.google.com@evil.example/`) is refused outright.
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    // An IPv6 literal is not a sign-in page.
    if authority.starts_with('[') {
        return false;
    }
    let host = authority.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return false;
    }
    if host.split('.').any(|label| label.is_empty() || label.len() > 63) {
        return false;
    }
    host_allowed(provider, &host)
}

/// The first allowed sign-in URL on one line, or `None`. Every other URL on the
/// line (an `http://` link, a look-alike host) is ignored, never surfaced.
pub(crate) fn allowed_url_in_line(provider: &str, line: &str) -> Option<String> {
    let mut from = 0;
    while let Some(found) = line[from..].find("https://") {
        let at = from + found;
        let rest = &line[at..];
        let end = rest
            .find(|c: char| c.is_whitespace() || "\"'<>`".contains(c))
            .unwrap_or(rest.len());
        let candidate = rest[..end].trim_end_matches(['.', ',', ';', ')', ']', '}', ':']);
        if allowed_url(provider, candidate) {
            return Some(candidate.to_owned());
        }
        from = at + "https://".len();
    }
    None
}

/// A device code as a person reads it: four upper-case letters or digits, an
/// optional hyphen, four more (`ABCD-EFGH` or `ABCDEFGH`). Nothing else from a
/// line is kept.
pub(crate) fn valid_user_code(token: &str) -> bool {
    let bytes = token.as_bytes();
    let alnum = |b: &u8| b.is_ascii_digit() || b.is_ascii_uppercase();
    match bytes.len() {
        8 => bytes.iter().all(alnum),
        9 => bytes[4] == b'-' && bytes[..4].iter().all(alnum) && bytes[5..].iter().all(alnum),
        _ => false,
    }
}

pub(crate) fn user_code_in(line: &str) -> Option<String> {
    line.split(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'))
        .find(|token| valid_user_code(token))
        .map(str::to_owned)
}

fn now_plus(span: Duration) -> String {
    let at = SystemTime::now() + span;
    DateTime::<Utc>::from(at).to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// The three timeouts a flow runs under; tests shrink them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timeouts {
    pub(crate) no_link: Duration,
    pub(crate) total: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { no_link: NO_LINK_TIMEOUT, total: FLOW_TIMEOUT }
    }
}

struct FlowState {
    phase: &'static str,
    url: Option<String>,
    user_code: Option<String>,
    needs_code: bool,
    expires_at: String,
    reason: Option<&'static str>,
}

/// One running (or recently finished) sign-in. It holds only the flow id, the
/// provider, the phase, the URL and the vendor's short code; never a token and
/// never any other output.
struct Flow {
    id: String,
    provider: &'static str,
    row: &'static SignInMethod,
    /// The named account this sign-in is for; `None` is the CLI's own folder.
    account: Option<String>,
    executable: PathBuf,
    /// The runtime's own launch arguments (an npm shim's script), before the
    /// login or probe arguments.
    base_args: Vec<String>,
    probe_args: Vec<String>,
    /// The account folder's variables, for the login and for its check.
    environment: Vec<(String, String)>,
    needs_code: bool,
    created: Instant,
    state: StdMutex<FlowState>,
    stdin: Mutex<Option<StdinWriter>>,
    cancel: Notify,
    st: AppState,
}

impl Flow {
    fn phase(&self) -> &'static str {
        self.state.lock().map(|state| state.phase).unwrap_or("failed")
    }

    fn is_terminal(&self) -> bool {
        !matches!(self.phase(), "starting" | "waiting" | "verifying")
    }

    fn snapshot(&self) -> Value {
        let Ok(state) = self.state.lock() else {
            return json!({
                "flowId": self.id, "provider": self.provider, "method": self.row.method, "phase": "failed",
                "needsCode": self.needs_code, "acceptsCode": self.row.accepts_code, "opensBrowser": self.row.opens_browser,
                "accountId": self.account, "url": null, "userCode": null,
                "expiresAt": "", "reason": "internal"
            });
        };
        let mut value = json!({
            "flowId": self.id,
            "provider": self.provider,
            "method": self.row.method,
            "accountId": self.account,
            "phase": state.phase,
            "needsCode": state.needs_code,
            "acceptsCode": self.row.accepts_code,
            "opensBrowser": self.row.opens_browser,
            "url": state.url,
            "userCode": state.user_code,
            "expiresAt": state.expires_at,
        });
        if let Some(reason) = state.reason {
            value["reason"] = json!(reason);
        }
        value
    }

    /// Emits the existing content-free event so the Providers page updates.
    async fn emit_changed(&self) {
        let Ok(phase) = self.state.lock().map(|state| state.phase) else { return };
        self.st
            .emit("account.signIn.changed", json!({"provider": self.provider, "flowId": self.id, "phase": phase}))
            .await;
    }

    async fn set_phase(&self, phase: &'static str, reason: Option<&'static str>) {
        let changed = {
            let Ok(mut state) = self.state.lock() else { return };
            if state.phase == phase && state.reason == reason {
                false
            } else {
                state.phase = phase;
                state.reason = reason;
                true
            }
        };
        if changed {
            self.emit_changed().await;
        }
    }

    /// Reads one line and keeps only an allowed URL and, for a device-code
    /// method, the short code beside it. The line itself is dropped by the caller.
    async fn observe_line(&self, line: &str) {
        let line = line.trim_matches(|c: char| c == '\r' || c.is_whitespace());
        if line.is_empty() {
            return;
        }
        let url = allowed_url_in_line(self.row.hosts, line);
        let code = if self.row.device_code { user_code_in(line) } else { None };
        let changed = {
            let Ok(mut state) = self.state.lock() else { return };
            if !matches!(state.phase, "starting" | "waiting") {
                return;
            }
            let mut changed = false;
            if let Some(url) = url {
                if state.url.is_none() {
                    state.url = Some(url);
                    changed = true;
                }
            }
            if let Some(code) = code {
                if state.url.is_some() && state.user_code.is_none() {
                    state.user_code = Some(code);
                    changed = true;
                }
            }
            if changed && state.phase == "starting" {
                state.phase = "waiting";
            }
            changed
        };
        if changed {
            self.emit_changed().await;
        }
    }
}

fn flows() -> &'static StdMutex<HashMap<String, Arc<Flow>>> {
    static FLOWS: OnceLock<StdMutex<HashMap<String, Arc<Flow>>>> = OnceLock::new();
    FLOWS.get_or_init(|| StdMutex::new(HashMap::new()))
}

/// Test only: start a serialized sign-in test with an empty flow table. A
/// still-running flow from an earlier test would otherwise be joined by the
/// next `start` (same provider and account), so a slow test under a loaded
/// suite leaked its flow into the one after it (11 December 2026).
#[cfg(test)]
#[doc(hidden)]
pub fn clear_for_test() {
    if let Ok(mut table) = flows().lock() {
        table.clear();
    }
}

fn find(flow_id: &str) -> Result<Arc<Flow>, DispatchError> {
    flows()
        .lock()
        .ok()
        .and_then(|table| table.get(flow_id).cloned())
        .ok_or_else(|| derr("not_found", "That sign-in is not running.", StatusCode::NOT_FOUND))
}

/// Where the CLI writes nothing Retinue reads; a per-flow working folder that is
/// removed when the flow ends.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(provider: &str, flow_id: &str) -> std::io::Result<Self> {
        let name = provider.chars().filter(char::is_ascii_alphanumeric).collect::<String>();
        let path = std::env::temp_dir().join(format!("retinue-signin-{name}-{flow_id}"));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The command the runtime already resolved for this provider, so Retinue's
/// managed copy (or the npm shim's real script) is the one that signs in.
async fn resolved_command(st: &AppState, provider: &str) -> Option<(PathBuf, Vec<String>)> {
    let live = { st.runtimes.read().await.iter().find(|row| row["provider"] == provider).cloned() };
    let saved = live.or_else(|| {
        st.db
            .runtimes()
            .ok()
            .and_then(|rows| rows.into_iter().find(|row| row["provider"] == provider))
    });
    if let Some(row) = saved {
        let path = row["executablePath"].as_str().unwrap_or("");
        if !path.is_empty() {
            let args = row["launchArgs"]
                .as_array()
                .map(|args| args.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default();
            return Some((PathBuf::from(path), args));
        }
    }
    let name = method_row(provider, "")?.command;
    Some(match retinue_runtime::resolve_command(name) {
        Some(resolved) => (resolved.executable, resolved.args),
        None => (PathBuf::from(name), Vec::new()),
    })
}

/// The quiet variables the ACP probe already sets for Antigravity: no detached
/// auto-updater, and no browser the daemon would open for the owner.
fn quiet_environment(command: &mut Command, executable: &Path) {
    let stem = executable.file_stem().and_then(|stem| stem.to_str()).unwrap_or("").to_ascii_lowercase();
    if stem == "agy" {
        command.env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
        command.env("NO_BROWSER", "true");
    }
}

/// Reads one stream line by line without keeping any of it. The line is handed
/// to `Flow::observe_line` and dropped; only the URL and the short code are
/// copied into the flow's own state.
async fn read_stream(flow: Arc<Flow>, mut stream: impl AsyncRead + Unpin) {
    let mut buffer = [0u8; 4096];
    let mut line: Vec<u8> = Vec::with_capacity(256);
    let mut discarding = false;
    loop {
        let read = match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        for &byte in &buffer[..read] {
            if byte == b'\n' {
                if !line.is_empty() {
                    if let Ok(text) = std::str::from_utf8(&line) {
                        flow.observe_line(text).await;
                    }
                    line.clear();
                }
                discarding = false;
            } else if discarding {
                // A line past the cap is dropped as it streams.
            } else if line.len() < MAX_LINE_BYTES {
                line.push(byte);
            } else {
                discarding = true;
                line.clear();
            }
        }
    }
    if !line.is_empty() {
        if let Ok(text) = std::str::from_utf8(&line) {
            flow.observe_line(text).await;
        }
    }
}

/// One ACP `initialize` + `session/new` exchange. `true` only when a session
/// opens: a timeout, a refused initialize or an unreadable answer is not proof
/// of a sign-in, so it never becomes `succeeded`.
async fn probe_authenticated(executable: &Path, args: &[String]) -> bool {
    let Ok(scratch) = ScratchDir::new("probe", &uuid::Uuid::new_v4().to_string()) else { return false };
    let mut command = Command::new(executable);
    prepare_command(&mut command);
    quiet_environment(&mut command, executable);
    command
        .args(args)
        .current_dir(scratch.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = command.spawn() else { return false };
    let Ok(tree) = ProcessTree::attach(&mut child) else { return false };
    let outcome = timeout(ACP_PROBE_TIMEOUT, acp_exchange(&mut child, &scratch.path().to_string_lossy()))
        .await
        .ok()
        .flatten()
        .unwrap_or(false);
    let _ = tree.terminate();
    let _ = child.kill().await;
    let _ = child.wait().await;
    outcome
}

async fn acp_exchange(child: &mut Child, cwd: &str) -> Option<bool> {
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let mut lines = BufReader::new(stdout).lines();
    write_rpc(
        &mut stdin,
        &json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "Retinue", "version": env!("CARGO_PKG_VERSION")}}
        }),
    )
    .await?;
    let ready = read_rpc(&mut lines, 1).await?;
    if ready.get("error").is_some_and(|error| !error.is_null()) {
        return Some(false);
    }
    write_rpc(&mut stdin, &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})).await?;
    write_rpc(&mut stdin, &json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": cwd, "mcpServers": []}})).await?;
    let reply = read_rpc(&mut lines, 2).await?;
    if reply.get("error").is_some_and(|error| !error.is_null()) {
        return Some(false);
    }
    Some(reply["result"]["sessionId"].as_str().is_some_and(|id| !id.is_empty()))
}

async fn write_rpc(stdin: &mut ChildStdin, message: &Value) -> Option<()> {
    let mut bytes = serde_json::to_vec(message).ok()?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.ok()
}

async fn read_rpc(lines: &mut tokio::io::Lines<BufReader<ChildStdout>>, id: u64) -> Option<Value> {
    loop {
        let line = lines.next_line().await.ok()??;
        let Ok(value) = serde_json::from_str::<Value>(&line) else { continue };
        if value.get("id").and_then(Value::as_u64) == Some(id) {
            return Some(value);
        }
    }
}

/// Keeps the window's runtime row in step after a confirmed sign-in, and asks
/// the window to read it again through the existing `runtime.changed` event.
async fn remember_signed_in(st: &AppState, provider: &str) {
    if let Ok(rows) = st.db.runtimes() {
        if let Some(mut row) = rows.into_iter().find(|row| row["provider"] == provider) {
            if let Some(fields) = row.as_object_mut() {
                fields.insert("authState".into(), json!("authenticated"));
                fields.remove("authFailedAt");
            }
            if st.db.upsert_runtime(&row).is_ok() {
                crate::runtimes::publish_runtime_value(st, row).await;
            }
        }
    }
    // The models a signed-in CLI offers were never fetched while it was signed
    // out; the next read asks it again.
    st.catalog.invalidate_all();
}

/// Codex reads its sign-in when it starts, and refuses to read it again once another
/// account is in the folder ("Skipping auth reload due to account id mismatch"). So after
/// a sign-in, a running one would go on using, and spending, the account before it
/// (25 December 2026, R1-02). Every conversation on this folder gets a fresh Codex with
/// its next message; a turn that is running now finishes first.
async fn leave_the_old_codex(st: &AppState, account: Option<&str>) {
    let open = st.sessions.lock().await.iter()
        .filter(|(_, active)| active.runtime.provider == "codex")
        .map(|(id, active)| (id.clone(), active.adapter.clone()))
        .collect::<Vec<_>>();
    for (session_id, adapter) in open {
        if crate::retry::session_account(st, &session_id) == account.unwrap_or_default() { adapter.mark_stale(&session_id).await; }
    }
    st.adapters.codex.close_idle_processes().await;
}

struct Running {
    child: Child,
    tree: ProcessTree,
    stdin: ChildStdin,
    stdout: ChildStdout,
    stderr: ChildStderr,
    no_link: Duration,
    total: Duration,
    scratch: ScratchDir,
}

enum Outcome {
    Exited(std::io::Result<std::process::ExitStatus>),
    Cancelled,
    NoLink,
    Expired,
}

async fn run(flow: Arc<Flow>, running: Running) {
    let Running { mut child, tree, stdin, stdout, stderr, no_link, total, scratch: _scratch } = running;
    // The writer task is the only holder of the child's stdin, so `submit` can
    // queue one line from outside the task.
    *flow.stdin.lock().await = Some(StdinWriter::new(stdin));
    let mut out_task = tokio::spawn(read_stream(flow.clone(), stdout));
    let mut err_task = tokio::spawn(read_stream(flow.clone(), stderr));
    let outcome = {
        let wait = child.wait();
        tokio::pin!(wait);
        let no_link_at = tokio::time::sleep(no_link);
        tokio::pin!(no_link_at);
        let total_at = tokio::time::sleep(total);
        tokio::pin!(total_at);
        // The "no link" deadline is checked when it fires: a URL that surfaced
        // in the meantime disarms it and the flow waits for the CLI instead.
        let mut link_deadline_armed = true;
        loop {
            tokio::select! {
                status = &mut wait => break Outcome::Exited(status),
                _ = flow.cancel.notified() => break Outcome::Cancelled,
                _ = &mut no_link_at, if link_deadline_armed => {
                    if flow.has_url() {
                        link_deadline_armed = false;
                        continue;
                    }
                    break Outcome::NoLink;
                }
                _ = &mut total_at => break Outcome::Expired,
            }
        }
    };
    // Whatever the outcome, no descendant of a login command outlives its flow.
    let _ = tree.terminate();
    // Closing stdin lets a CLI that waits for input stop cleanly.
    flow.stdin.lock().await.take();
    match &outcome {
        Outcome::Exited(_) => {
            // Let the readers surface the link before the probe runs; a CLI
            // that leaves a child holding the pipe cannot hold the flow.
            if timeout(Duration::from_millis(500), async {
                let _ = (&mut out_task).await;
                let _ = (&mut err_task).await;
            })
            .await
            .is_err()
            {
                out_task.abort();
                err_task.abort();
            }
        }
        _ => {
            let _ = child.kill().await;
            let _ = timeout(Duration::from_secs(2), child.wait()).await;
            out_task.abort();
            err_task.abort();
        }
    }

    match outcome {
        Outcome::Cancelled => flow.set_phase("cancelled", None).await,
        Outcome::NoLink => flow.set_phase("failed", Some("no_link")).await,
        Outcome::Expired => flow.set_phase("expired", None).await,
        Outcome::Exited(status) => {
            // A cancel that raced the exit wins; never overwrite it.
            if flow.is_terminal() {
                return;
            }
            let Ok(status) = status else {
                flow.set_phase("failed", Some("exited")).await;
                return;
            };
            if !status.success() {
                flow.set_phase("failed", Some("exited")).await;
                return;
            }
            if verified(&flow).await {
                crate::spent_accounts::forget(&flow.st, flow.provider, flow.account.as_deref().unwrap_or_default());
                if flow.provider == "codex" { leave_the_old_codex(&flow.st, flow.account.as_deref()).await; }
                flow.set_phase("succeeded", None).await;
                match flow.account.as_deref() {
                    Some(account) => crate::accounts::refresh_after_sign_in(&flow.st, account).await,
                    None => {
                        remember_signed_in(&flow.st, flow.provider).await;
                        crate::quota_poll::poll_after_sign_in(&flow.st, flow.provider, "").await;
                    }
                }
            } else {
                flow.set_phase("failed", Some("not_signed_in")).await;
            }
        }
    }
}

/// The CLI's own word that the sign-in took, by the method's rule.
async fn verified(flow: &Flow) -> bool {
    match flow.row.verify {
        Verify::Acp => probe_authenticated(&flow.executable, &flow.probe_args).await,
        Verify::Account => retinue_runtime::read_account(flow.provider, &flow.executable, &flow.base_args, &flow.environment).await.is_some(),
        Verify::OpenCode(integration) => opencode_connected(&flow.executable, &flow.base_args, &flow.environment, integration).await,
    }
}

/// Whether `opencode auth list --format json` names `integration` with at least
/// one connection. Only ids and the count are read; the list holds no secret.
async fn opencode_connected(executable: &Path, base_args: &[String], environment: &[(String, String)], integration: &str) -> bool {
    let mut command = Command::new(executable);
    prepare_command(&mut command);
    command
        .args(base_args)
        .args(["auth", "list", "--format", "json"])
        .envs(environment.iter().map(|(name, value)| (name.as_str(), value.as_str())))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let Ok(Ok(output)) = timeout(ACP_PROBE_TIMEOUT, command.output()).await else { return false };
    if !output.status.success() || output.stdout.len() > 1024 * 1024 {
        return false;
    }
    opencode_list_has(&String::from_utf8_lossy(&output.stdout), integration)
}

pub(crate) fn opencode_list_has(text: &str, integration: &str) -> bool {
    serde_json::from_str::<Value>(text.trim())
        .ok()
        .and_then(|value| value.as_array().cloned())
        .is_some_and(|rows| {
            rows.iter().any(|row| row["id"] == integration && row["connections"].as_array().is_some_and(|connections| !connections.is_empty()))
        })
}

impl Flow {
    fn has_url(&self) -> bool {
        self.state.lock().map(|state| state.url.is_some()).unwrap_or(false)
    }
}

/// What a start names: the provider, an optional method (its default when
/// empty) and an optional named account.
#[derive(Default, Clone)]
pub(crate) struct StartRequest {
    pub(crate) provider: String,
    pub(crate) method: String,
    pub(crate) account_id: Option<String>,
}

#[cfg(test)]
impl StartRequest {
    pub(crate) fn provider(provider: &str) -> Self {
        Self { provider: provider.to_owned(), ..Self::default() }
    }
}

/// Starts a flow, joining the one already running for that provider and account.
pub(crate) async fn start(st: &AppState, request: StartRequest) -> Result<Value, DispatchError> {
    start_with(st, request, None, Timeouts::default()).await
}

/// `command` is for tests only: the production path resolves the runtime's own
/// executable for the provider.
pub(crate) async fn start_with(
    st: &AppState,
    request: StartRequest,
    command: Option<(PathBuf, Vec<String>)>,
    timeouts: Timeouts,
) -> Result<Value, DispatchError> {
    let provider = request.provider.as_str();
    if !provider_known(provider) {
        return Err(derr("invalid_argument", "Retinue cannot sign in to that coding agent.", StatusCode::BAD_REQUEST));
    }
    let row = method_row(provider, &request.method)
        .ok_or_else(|| derr("invalid_argument", "That coding agent has no such sign-in.", StatusCode::BAD_REQUEST))?;
    // A named account runs the same login with its own folder; the folder is
    // resolved from the id here, never taken from the window.
    let environment = match request.account_id.as_deref() {
        Some(id) => crate::accounts::sign_in_environment(st, id, provider)?,
        None => Vec::new(),
    };
    let (executable, base_args) = match command {
        Some(command) => command,
        None => resolved_command(st, provider).await.ok_or_else(|| {
            derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR)
        })?,
    };
    let flow_id = uuid::Uuid::new_v4().to_string();

    let mut table = flows().lock().map_err(|_| derr("internal", "The sign-in table is unavailable.", StatusCode::INTERNAL_SERVER_ERROR))?;
    // Finished flows stay answerable for a while; older ones are dropped.
    table.retain(|_, flow| !flow.is_terminal() || flow.created.elapsed() < RETAIN_FINISHED);
    if let Some(running) = table.values().find(|flow| flow.provider == provider && flow.account == request.account_id && !flow.is_terminal()) {
        return Ok(running.snapshot());
    }

    let mut args = base_args.clone();
    args.extend(row.sign_in_args.iter().map(|arg| (*arg).to_owned()));
    let mut probe_args = base_args.clone();
    probe_args.extend(retinue_runtime::acp_launch_args(provider).iter().map(|arg| (*arg).to_owned()));

    let scratch = ScratchDir::new(provider, &flow_id)
        .map_err(|_| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut command = Command::new(&executable);
    prepare_command(&mut command);
    quiet_environment(&mut command, &executable);
    command
        .args(&args)
        .envs(environment.iter().map(|(name, value)| (name.as_str(), value.as_str())))
        .current_dir(scratch.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|_| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let tree = ProcessTree::attach(&mut child)
        .map_err(|_| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let stdin = child.stdin.take().ok_or_else(|| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let stdout = child.stdout.take().ok_or_else(|| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let stderr = child.stderr.take().ok_or_else(|| derr("internal", "The coding agent's sign-in could not start.", StatusCode::INTERNAL_SERVER_ERROR))?;

    let flow = Arc::new(Flow {
        id: flow_id,
        provider: row.provider,
        row,
        account: request.account_id.clone(),
        executable,
        base_args,
        probe_args,
        environment,
        needs_code: row.needs_code,
        created: Instant::now(),
        state: StdMutex::new(FlowState {
            phase: "starting",
            url: None,
            user_code: None,
            needs_code: row.needs_code,
            expires_at: now_plus(timeouts.total),
            reason: None,
        }),
        stdin: Mutex::new(None),
        cancel: Notify::new(),
        st: st.clone(),
    });
    table.insert(flow.id.clone(), flow.clone());
    drop(table);

    let reply = flow.snapshot();
    tokio::spawn(run(
        flow,
        Running {
            child,
            tree,
            stdin,
            stdout,
            stderr,
            no_link: timeouts.no_link,
            total: timeouts.total,
            scratch,
        },
    ));
    Ok(reply)
}

/// `account.signIn.submit`: the owner's pasted code, trimmed and written once to
/// the child's stdin. It is never stored and never appears in an answer.
pub(crate) async fn submit(flow_id: &str, code: &str) -> Result<Value, DispatchError> {
    let flow = find(flow_id)?;
    if !flow.row.needs_code && !flow.row.accepts_code {
        return Err(derr("invalid_argument", "That sign-in finishes in your browser.", StatusCode::BAD_REQUEST));
    }
    let code = checked_code(code)?;
    if flow.phase() != "waiting" {
        return Err(derr("conflict", "That sign-in is not waiting for a code.", StatusCode::CONFLICT));
    }
    let mut bytes = code.into_bytes();
    bytes.push(b'\n');
    {
        let guard = flow.stdin.lock().await;
        let Some(writer) = guard.as_ref() else {
            return Err(derr("conflict", "The coding agent's sign-in has ended.", StatusCode::CONFLICT));
        };
        writer
            .write(&bytes)
            .await
            .map_err(|_| derr("conflict", "The coding agent's sign-in has ended.", StatusCode::CONFLICT))?;
    }
    flow.set_phase("verifying", None).await;
    Ok(flow.snapshot())
}

fn checked_code(code: &str) -> Result<String, DispatchError> {
    let trimmed = code.trim();
    let count = trimmed.chars().count();
    if count == 0 || count > MAX_CODE_CHARS || trimmed.chars().any(char::is_control) {
        return Err(derr("invalid_argument", "Paste the code the sign-in page shows.", StatusCode::BAD_REQUEST));
    }
    Ok(trimmed.to_owned())
}

/// `account.signIn.cancel`: ends the child's whole tree and answers `cancelled`.
pub(crate) async fn cancel(flow_id: &str) -> Result<Value, DispatchError> {
    let flow = find(flow_id)?;
    if !flow.is_terminal() {
        flow.set_phase("cancelled", None).await;
        flow.cancel.notify_one();
    }
    Ok(flow.snapshot())
}

/// `account.signIn.status`: the current shape, for a window that reconnected.
pub(crate) async fn status(flow_id: &str) -> Result<Value, DispatchError> {
    Ok(find(flow_id)?.snapshot())
}

pub(crate) async fn dispatch(_st: &AppState, method: &str, params: &Value) -> Result<Value, DispatchError> {
    match method {
        "account.signIn.start" => {
            let request = StartRequest {
                provider: params["provider"].as_str().unwrap_or("").to_owned(),
                method: params["method"].as_str().unwrap_or("").to_owned(),
                account_id: params["accountId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
            };
            start(_st, request).await
        }
        "account.signIn.submit" => submit(params["flowId"].as_str().unwrap_or(""), params["code"].as_str().unwrap_or("")).await,
        "account.signIn.cancel" => cancel(params["flowId"].as_str().unwrap_or("")).await,
        "account.signIn.status" => status(params["flowId"].as_str().unwrap_or("")).await,
        _ => Err(derr("unsupported", "unknown sign-in method", StatusCode::NOT_FOUND)),
    }
}
