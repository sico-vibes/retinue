use crate::quota::{
    normalize_antigravity_quota, normalize_claude_quota, normalize_grok_quota,
    normalize_opencode_go_quota, ProviderQuota,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use zeroize::Zeroize;

const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const CLAUDE_USAGE_QUERY: &str = "cedar_ember=1&skip_spend=1";
const CLAUDE_RESET_CREDITS_URL: &str = "https://api.anthropic.com/api/organizations";
const CLAUDE_PROGRAM: &str = "cedar_ember";
const OPENCODE_GO_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";
const MAX_CREDENTIAL_FILE_BYTES: u64 = 1024 * 1024;
const MAX_COMMAND_STDERR_BYTES: usize = 4096;
const USAGE_COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// Integration ids that carry the Zen/Go API key, most specific first.
const OPENCODE_KEY_INTEGRATION_IDS: [&str; 2] = ["opencode-go", "opencode"];
/// The environment a named account relies on. Only these names are read from
/// the process environment; nothing else is copied.
const ACCOUNT_ENVIRONMENT_KEYS: [&str; 8] = [
    "USERPROFILE",
    "HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "OPENCODE_DB",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "OPENCODE_API_KEY",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceFailure {
    NoCredentials,
    /// The CLI's own answer said nobody is signed in.
    SignedOut,
    Unauthorized,
    NoSubscription,
    Unavailable,
    Protocol,
}

/// The environment lookup for one read: the process environment's account
/// paths, with a named account's folder laid over them.
pub fn process_environment() -> Vec<(String, String)> {
    ACCOUNT_ENVIRONMENT_KEYS
        .into_iter()
        .filter_map(|name| {
            env::var_os(name).map(|value| (name.to_owned(), value.to_string_lossy().into_owned()))
        })
        .collect()
}

fn environment_value<'a>(environment: &'a [(String, String)], key: &str) -> Option<&'a str> {
    environment
        .iter()
        .rev()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

/// Lays a named account's folder over the process environment; a later value
/// wins, and the account's own folder always wins.
pub fn environment_with_overrides(
    base: Vec<(String, String)>,
    overrides: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let mut merged = base;
    for (name, value) in overrides {
        merged.retain(|(existing, _)| existing != &name);
        merged.push((name, value));
    }
    merged
}

#[derive(Deserialize)]
struct ClaudeCredentialsFile {
    #[serde(rename = "claudeAiOauth")]
    oauth: Option<ClaudeOAuthCredentials>,
}

#[derive(Deserialize)]
struct ClaudeOAuthCredentials {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct ClaudeConfigFile {
    #[serde(rename = "oauthAccount")]
    oauth_account: Option<ClaudeOAuthAccount>,
}

#[derive(Deserialize)]
struct ClaudeOAuthAccount {
    #[serde(rename = "organizationUuid")]
    organization_uuid: Option<String>,
}

fn parse_claude_access_token(raw: &str) -> Option<String> {
    let value: ClaudeCredentialsFile = serde_json::from_slice(retinue_runtime::strip_utf8_bom(raw.as_bytes())).ok()?;
    let mut token = value.oauth?.access_token?;
    if token.trim().is_empty() {
        token.zeroize();
        return None;
    }
    let trimmed = token.trim().to_owned();
    token.zeroize();
    Some(trimmed)
}

fn claude_home(home: &Path, config_dir: Option<&Path>) -> PathBuf {
    config_dir.map(Path::to_path_buf).unwrap_or_else(|| home.join(".claude"))
}

fn claude_credentials_path(home: &Path, config_dir: Option<&Path>) -> PathBuf {
    claude_home(home, config_dir).join(".credentials.json")
}

fn claude_account_config_path(home: &Path, config_dir: Option<&Path>) -> PathBuf {
    match config_dir {
        Some(dir) => dir.join(".claude.json"),
        None => home.join(".claude.json"),
    }
}

fn read_claude_access_token_at(path: &Path) -> Result<String, SourceFailure> {
    let metadata = fs::metadata(path).map_err(|_| SourceFailure::NoCredentials)?;
    if metadata.len() > MAX_CREDENTIAL_FILE_BYTES {
        return Err(SourceFailure::Protocol);
    }
    let mut raw = fs::read_to_string(path).map_err(|_| SourceFailure::NoCredentials)?;
    let token = parse_claude_access_token(&raw);
    raw.zeroize();
    token.ok_or(SourceFailure::NoCredentials)
}

/// Reads the token from the account's own folder (`CLAUDE_CONFIG_DIR`), or the
/// CLI's default folder when the environment names none.
fn claude_access_token(environment: &[(String, String)]) -> Result<String, SourceFailure> {
    let home = environment_value(environment, "USERPROFILE")
        .or_else(|| environment_value(environment, "HOME"))
        .map(PathBuf::from)
        .ok_or(SourceFailure::NoCredentials)?;
    let config_dir = environment_value(environment, "CLAUDE_CONFIG_DIR").map(PathBuf::from);
    read_claude_access_token_at(&claude_credentials_path(&home, config_dir.as_deref()))
}

/// The organization id lives in `.claude.json`; only that one field is read.
fn claude_organization_id(environment: &[(String, String)]) -> Result<String, SourceFailure> {
    let home = environment_value(environment, "USERPROFILE")
        .or_else(|| environment_value(environment, "HOME"))
        .map(PathBuf::from)
        .ok_or(SourceFailure::NoCredentials)?;
    let config_dir = environment_value(environment, "CLAUDE_CONFIG_DIR").map(PathBuf::from);
    let path = claude_account_config_path(&home, config_dir.as_deref());
    let metadata = fs::metadata(&path).map_err(|_| SourceFailure::NoCredentials)?;
    if metadata.len() > MAX_CREDENTIAL_FILE_BYTES {
        return Err(SourceFailure::Protocol);
    }
    let raw = fs::read_to_string(path).map_err(|_| SourceFailure::NoCredentials)?;
    let config: ClaudeConfigFile = serde_json::from_slice(retinue_runtime::strip_utf8_bom(raw.as_bytes())).map_err(|_| SourceFailure::Protocol)?;
    config
        .oauth_account
        .and_then(|account| account.organization_uuid)
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or(SourceFailure::NoCredentials)
}

fn opencode_data_dir(environment: &[(String, String)]) -> Option<PathBuf> {
    let value = |key: &str| environment_value(environment, key);
    if let Some(path) = value("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path).join("opencode"));
    }
    value("USERPROFILE")
        .or_else(|| value("HOME"))
        .filter(|value| !value.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("opencode")
        })
}

#[derive(Deserialize)]
struct OpenCodeKeyValue {
    #[serde(rename = "type")]
    kind: Option<String>,
    key: Option<String>,
    /// OpenCode 2 Console sign-in (`type: "oauth"`): the short-lived bearer token. The
    /// `refresh` token is deliberately not deserialized, so it is never held here.
    access: Option<String>,
    /// Milliseconds since the epoch at which `access` stops working.
    expires: Option<f64>,
}

/// The OAuth access token of an OpenCode 2 Console credential, when it has not
/// expired. Retinue never refreshes a token: an expired one is treated as no
/// credential, and the CLI refreshes its own sign-in the next time it runs.
fn oauth_access_token(value: &mut OpenCodeKeyValue, now_ms: f64) -> Option<String> {
    value.key.zeroize();
    let mut access = value.access.take()?;
    if access.trim().is_empty() || value.expires.is_some_and(|expires| expires <= now_ms) {
        access.zeroize();
        return None;
    }
    let trimmed = access.trim().to_owned();
    access.zeroize();
    Some(trimmed)
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as f64)
        .unwrap_or(0.0)
}

#[derive(Deserialize)]
struct OpenCodeAuthFile {
    #[serde(rename = "opencode-go")]
    go: Option<OpenCodeKeyValue>,
}

fn parsed_opencode_key(mut value: OpenCodeKeyValue, expected: &[&str]) -> Option<String> {
    if value
        .kind
        .as_deref()
        .is_some_and(|kind| !expected.contains(&kind))
    {
        value.kind.zeroize();
        value.key.zeroize();
        return None;
    }
    value.kind.zeroize();
    let mut key = value.key?;
    if key.trim().is_empty() {
        key.zeroize();
        return None;
    }
    let trimmed = key.trim().to_owned();
    key.zeroize();
    Some(trimmed)
}

fn key_from_auth_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if metadata.len() > MAX_CREDENTIAL_FILE_BYTES {
        return None;
    }
    let mut raw = fs::read(path).ok()?;
    let file = serde_json::from_slice::<OpenCodeAuthFile>(retinue_runtime::strip_utf8_bom(&raw));
    raw.zeroize();
    let file = file.ok()?;
    parsed_opencode_key(file.go?, &["api"])
}

fn opencode_db_paths(environment: &[(String, String)]) -> Vec<PathBuf> {
    let value = |key: &str| environment_value(environment, key);
    if let Some(path) = value("OPENCODE_DB").filter(|value| !value.is_empty()) {
        return vec![PathBuf::from(path)];
    }
    let Some(dir) = opencode_data_dir(environment) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("opencode") && name.ends_with(".db"))
        })
        .collect::<Vec<_>>();
    paths.sort();
    paths.reverse();
    paths
}

/// Every usable key in one OpenCode credential database, most specific first.
/// OpenCode 1 stores the Go key under `opencode-go`; OpenCode 2 stores a
/// Console credential under `opencode` that is the Zen/Go key. Rows saved
/// before the selection flag (NULL `active`) count as active, as in T3 Code's
/// reader. An OAuth access token is used only while it has not expired.
fn keys_from_credential_db(path: &Path) -> Vec<String> {
    let Ok(conn) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    if conn.pragma_update(None, "query_only", "ON").is_err() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    for integration_id in OPENCODE_KEY_INTEGRATION_IDS {
        let mut raw: Option<String> = conn
            .query_row(
                "SELECT value FROM credential WHERE integration_id=?1 AND (active=1 OR active IS NULL) ORDER BY active DESC, time_created DESC LIMIT 1",
                [integration_id],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        let parsed = raw
            .as_deref()
            .and_then(|value| serde_json::from_str::<OpenCodeKeyValue>(value).ok());
        if let Some(raw) = &mut raw {
            raw.zeroize();
        }
        let key = parsed.and_then(|mut value| {
            if value.kind.as_deref() == Some("oauth") {
                return oauth_access_token(&mut value, now_ms());
            }
            parsed_opencode_key(value, &["key", "api"])
        });
        if let Some(key) = key {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// The OpenCode Go API keys to try, in T3 Code's order: an explicit
/// `OPENCODE_API_KEY`, then the credential database (OpenCode 2 imports
/// `auth.json` once and keeps its newer sign-ins there), then `auth.json`
/// (OpenCode 1). A stale `auth.json` key must not shadow a working database
/// key, which is what left the owner signed in yet told "Sign in to see
/// usage" (T3 Code `packages/provider-opencode/src/server/usageLimits.ts`).
fn opencode_go_keys(environment: &[(String, String)]) -> Vec<String> {
    let mut keys = Vec::new();
    let mut push = |key: String| {
        if !keys.contains(&key) {
            keys.push(key);
        }
    };
    if let Some(key) = environment_value(environment, "OPENCODE_API_KEY")
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
    {
        push(key);
    }
    for path in opencode_db_paths(environment) {
        for key in keys_from_credential_db(&path) {
            push(key);
        }
    }
    if let Some(data_dir) = opencode_data_dir(environment) {
        if let Some(key) = key_from_auth_file(&data_dir.join("auth.json")) {
            push(key);
        }
    }
    keys
}

fn client() -> Result<reqwest::Client, SourceFailure> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        // The credential goes to its provider's own host and nowhere else; a
        // process proxy must not become a second destination.
        .no_proxy()
        .build()
        .map_err(|_| SourceFailure::Unavailable)
}

fn usage_request(
    client: &reqwest::Client,
    url: &str,
    bearer: &str,
    claude: bool,
) -> Result<reqwest::Request, SourceFailure> {
    let mut request = client
        .get(url)
        .bearer_auth(bearer)
        .header(reqwest::header::ACCEPT, "application/json");
    if claude {
        request = request
            .header("anthropic-beta", "oauth-2025-04-20")
            .header(reqwest::header::USER_AGENT, "claude-code/2.1.0");
    }

    request.build().map_err(|_| SourceFailure::Unavailable)
}

fn claude_usage_request(
    client: &reqwest::Client,
    base: &str,
    bearer: &str,
) -> Result<reqwest::Request, SourceFailure> {
    let url = format!("{base}?{CLAUDE_USAGE_QUERY}");
    usage_request(client, &url, bearer, true)
}

fn decode_usage_response(
    status: reqwest::StatusCode,
    body: &[u8],
    claude: bool,
) -> Result<Value, SourceFailure> {
    match status.as_u16() {
        401 => return Err(SourceFailure::Unauthorized),
        403 if !claude => return Err(SourceFailure::NoSubscription),
        403 => return Err(SourceFailure::Unauthorized),
        status if !(200..300).contains(&status) => return Err(SourceFailure::Unavailable),
        _ => {}
    }
    serde_json::from_slice(body).map_err(|_| SourceFailure::Protocol)
}

async fn get_json(
    client: &reqwest::Client,
    request: Result<reqwest::Request, SourceFailure>,
    bearer: &mut String,
) -> Result<Value, SourceFailure> {
    let request = match request {
        Ok(request) => request,
        Err(failure) => {
            bearer.zeroize();
            return Err(failure);
        }
    };
    let response = client.execute(request).await;
    bearer.zeroize();
    let response = response.map_err(|_| SourceFailure::Unavailable)?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|_| SourceFailure::Unavailable)?;
    decode_usage_response(status, &body, true)
}

async fn fetch_claude_from(
    runtime_id: &str,
    account_id: &str,
    fetched_at: &str,
    token: String,
    url: &str,
) -> Result<ProviderQuota, SourceFailure> {
    let client = client()?;
    let mut token = token;
    let response = get_json(&client, claude_usage_request(&client, url, &token), &mut token).await;
    let response = response?;
    normalize_claude_quota(runtime_id, account_id, &response, fetched_at)
        .ok_or(SourceFailure::Protocol)
}

pub async fn fetch_claude_quota(
    runtime_id: String,
    account_id: String,
    environment: Vec<(String, String)>,
    fetched_at: String,
) -> Result<ProviderQuota, SourceFailure> {
    fetch_claude_from(
        &runtime_id,
        &account_id,
        &fetched_at,
        claude_access_token(&environment)?,
        CLAUDE_USAGE_URL,
    )
    .await
}

pub async fn fetch_opencode_go_quota(
    runtime_id: String,
    account_id: String,
    environment: Vec<(String, String)>,
    fetched_at: String,
) -> Result<ProviderQuota, SourceFailure> {
    let keys = opencode_go_keys(&environment);
    if keys.is_empty() {
        return Err(SourceFailure::NoCredentials);
    }
    fetch_opencode_from(
        &runtime_id,
        &account_id,
        &fetched_at,
        keys,
        OPENCODE_GO_USAGE_URL,
    )
    .await
}

/// Tries each stored key in order, moving on only when the service refuses a
/// key (401 or 403), as T3 Code does: an old stored key may be stale while a
/// newer sign-in works. The last refusal is reported when every key is refused.
async fn fetch_opencode_from(
    runtime_id: &str,
    account_id: &str,
    fetched_at: &str,
    keys: Vec<String>,
    url: &str,
) -> Result<ProviderQuota, SourceFailure> {
    let client = client()?;
    let mut keys = keys;
    while !keys.is_empty() {
        let mut key = keys.remove(0);
        let result = match usage_request(&client, url, &key, false) {
            Ok(request) => match client.execute(request).await {
                Ok(response) => {
                    key.zeroize();
                    let status = response.status();
                    match response.bytes().await {
                        Ok(body) => decode_usage_response(status, &body, false),
                        Err(_) => Err(SourceFailure::Unavailable),
                    }
                }
                Err(_) => {
                    key.zeroize();
                    Err(SourceFailure::Unavailable)
                }
            },
            Err(failure) => {
                key.zeroize();
                Err(failure)
            }
        };
        match result {
            Ok(decoded) => {
                for mut rest in keys {
                    rest.zeroize();
                }
                return normalize_opencode_go_quota(runtime_id, account_id, &decoded, fetched_at)
                    .ok_or(SourceFailure::Protocol);
            }
            Err(SourceFailure::Unauthorized | SourceFailure::NoSubscription)
                if !keys.is_empty() =>
            {
                continue;
            }
            Err(failure) => {
                for mut rest in keys {
                    rest.zeroize();
                }
                return Err(failure);
            }
        }
    }
    Err(SourceFailure::NoCredentials)
}

/// The bare CLI's `usage --json`. The runtime row may carry an npm shim's
/// script before the provider's ACP arguments; those arguments are dropped and
/// `usage --json` is appended, so `node .../agy.js usage --json` runs, not
/// `agy acp usage --json`.
pub(crate) fn usage_command(provider: &str, executable: &Path, launch_args: &[String]) -> tokio::process::Command {
    let mut args = retinue_runtime::without_acp_launch_args(provider, launch_args);
    args.push("usage".into());
    args.push("--json".into());
    let mut command = tokio::process::Command::new(executable);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: the usage read never flashes a console window.
        command.creation_flags(0x0800_0000);
    }
    if provider == "antigravity" {
        // The sign-in probe's own quieting: no updater, no browser.
        command
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .env("NO_BROWSER", "true");
    }
    command
}

/// Runs the CLI's own `usage --json` and reads only its JSON. A non-zero exit
/// or a "not signed in" answer is `signed_out`; nothing else in stderr is
/// parsed, and no stderr text is stored or logged.
async fn run_usage_json(provider: &str, executable: &Path, launch_args: &[String]) -> Result<Value, SourceFailure> {
    run_usage_json_within(provider, executable, launch_args, USAGE_COMMAND_TIMEOUT).await
}

async fn run_usage_json_within(provider: &str, executable: &Path, launch_args: &[String], limit: std::time::Duration) -> Result<Value, SourceFailure> {
    let mut command = usage_command(provider, executable, launch_args);
    // The whole tree is ended with the read, so a CLI that hangs, or the real
    // binary behind an npm shim, is never left running.
    retinue_process::prepare_command(&mut command);
    command.kill_on_drop(true);
    let mut child = command.spawn().map_err(|_| SourceFailure::Unavailable)?;
    let tree = retinue_process::ProcessTree::attach(&mut child).map_err(|_| SourceFailure::Unavailable)?;
    let output = tokio::time::timeout(limit, child.wait_with_output()).await;
    let _ = tree.terminate();
    let output = output.map_err(|_| SourceFailure::Unavailable)?.map_err(|_| SourceFailure::Unavailable)?;
    if !output.status.success() {
        let mut stderr = String::from_utf8_lossy(&output.stderr)
            .chars()
            .take(MAX_COMMAND_STDERR_BYTES)
            .collect::<String>()
            .to_ascii_lowercase();
        let signed_out = stderr.contains("not signed in") || stderr.contains("please sign in");
        stderr.zeroize();
        return Err(if signed_out {
            SourceFailure::SignedOut
        } else {
            SourceFailure::Unavailable
        });
    }
    serde_json::from_slice(&output.stdout).map_err(|_| SourceFailure::Protocol)
}

pub async fn fetch_grok_quota(
    runtime_id: String,
    account_id: String,
    executable: PathBuf,
    launch_args: Vec<String>,
    fetched_at: String,
) -> Result<ProviderQuota, SourceFailure> {
    let response = run_usage_json("grok", &executable, &launch_args).await?;
    normalize_grok_quota(&runtime_id, &account_id, &response, &fetched_at)
        .ok_or(SourceFailure::Protocol)
}

pub async fn fetch_antigravity_quota(
    runtime_id: String,
    account_id: String,
    executable: PathBuf,
    launch_args: Vec<String>,
    fetched_at: String,
) -> Result<ProviderQuota, SourceFailure> {
    let response = run_usage_json("antigravity", &executable, &launch_args).await?;
    normalize_antigravity_quota(&runtime_id, &account_id, &response, &fetched_at)
        .ok_or(SourceFailure::Protocol)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetSpendOutcome {
    Reset,
    NothingToReset,
    NoCredit,
    AlreadyRedeemed,
    RateLimited,
    CoolingDown,
    Unconfirmed,
}

impl ResetSpendOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reset => "reset",
            Self::NothingToReset => "nothingToReset",
            Self::NoCredit => "noCredit",
            Self::AlreadyRedeemed => "alreadyRedeemed",
            Self::RateLimited => "rateLimited",
            Self::CoolingDown => "coolingDown",
            Self::Unconfirmed => "unconfirmed",
        }
    }
}

fn valid_claude_credit_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 40
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// T3 Code `consumeClaudeResetCredit`
/// (`apps/server/src/provider/claudeResetCredits.ts:260-320`): one POST to
/// Anthropic's own reset endpoint, with the same bearer the usage bar reads.
/// The organization id is the only field taken from `.claude.json`.
pub async fn consume_claude_reset_credit(
    environment: &[(String, String)],
    credit_id: &str,
    request_id: &str,
) -> Result<ResetSpendOutcome, SourceFailure> {
    if !valid_claude_credit_id(credit_id) || !valid_request_id(request_id) {
        return Err(SourceFailure::Protocol);
    }
    let mut token = claude_access_token(environment)?;
    let organization = claude_organization_id(environment);
    let organization = match organization {
        Ok(organization) => organization,
        Err(failure) => {
            token.zeroize();
            return Err(failure);
        }
    };
    let url = format!(
        "{CLAUDE_RESET_CREDITS_URL}/{organization}/reset_rate_limits"
    );
    let body = json!({
        "program": CLAUDE_PROGRAM,
        "grant_id": credit_id,
        "request_id": request_id,
    });
    let client = client()?;
    let request = client
        .post(&url)
        .bearer_auth(&token)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("anthropic-beta", "oauth-2025-04-20")
        .header(reqwest::header::USER_AGENT, "claude-code/2.1.0")
        .body(body.to_string())
        .build()
        .map_err(|_| SourceFailure::Unavailable);
    let request = match request {
        Ok(request) => request,
        Err(failure) => {
            token.zeroize();
            return Err(failure);
        }
    };
    let response = tokio::time::timeout(Duration::from_secs(25), client.execute(request)).await;
    token.zeroize();
    let response = response
        .map_err(|_| SourceFailure::Unavailable)?
        .map_err(|_| SourceFailure::Unavailable)?;
    match response.status().as_u16() {
        429 => return Ok(ResetSpendOutcome::RateLimited),
        401 | 403 => return Err(SourceFailure::SignedOut),
        status if !(200..300).contains(&status) => return Err(SourceFailure::Unavailable),
        _ => {}
    }
    let body = response
        .bytes()
        .await
        .map_err(|_| SourceFailure::Unavailable)?;
    let decoded: Value = serde_json::from_slice(&body).map_err(|_| SourceFailure::Protocol)?;
    match decoded["result"].as_str() {
        Some("reset") => Ok(ResetSpendOutcome::Reset),
        Some("not_limited") => Ok(ResetSpendOutcome::NothingToReset),
        Some("already_used") => Ok(ResetSpendOutcome::AlreadyRedeemed),
        Some("ineligible") => Ok(ResetSpendOutcome::NoCredit),
        Some("cooldown") => Ok(ResetSpendOutcome::CoolingDown),
        Some("unavailable") => Ok(ResetSpendOutcome::Unconfirmed),
        _ => Err(SourceFailure::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!("retinue-{label}-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn claude_file_reader_accepts_only_access_token_and_never_returns_other_fields() {
        let dir = temp_dir("claude-credentials");
        let path = dir.join(".credentials.json");
        fs::write(&path, r#"{"claudeAiOauth":{"accessToken":"oauth-secret","refreshToken":"must-not-return","expiresAt":999}}"#).unwrap();
        assert_eq!(read_claude_access_token_at(&path).unwrap(), "oauth-secret");
        assert_eq!(
            claude_credentials_path(Path::new("C:/Users/u"), None),
            Path::new("C:/Users/u/.claude/.credentials.json")
        );
        assert_eq!(
            claude_credentials_path(Path::new("C:/Users/u"), Some(Path::new("D:/claude-config"))),
            Path::new("D:/claude-config/.credentials.json")
        );
        fs::write(&path, "not-json").unwrap();
        assert_eq!(
            read_claude_access_token_at(&path),
            Err(SourceFailure::NoCredentials)
        );
        fs::remove_file(&path).unwrap();
        assert_eq!(
            read_claude_access_token_at(&path),
            Err(SourceFailure::NoCredentials)
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_named_account_claude_folder_wins_over_the_process_environment() {
        let dir = temp_dir("claude-account");
        let default_home = dir.join("home");
        let account = dir.join("accounts").join("acct");
        fs::create_dir_all(&account).unwrap();
        fs::write(
            account.join(".credentials.json"),
            r#"{"claudeAiOauth":{"accessToken":"account-token"}}"#,
        )
        .unwrap();
        fs::write(
            account.join(".claude.json"),
            r#"{"oauthAccount":{"organizationUuid":"org-123"}}"#,
        )
        .unwrap();
        let mut environment = vec![("USERPROFILE".into(), default_home.to_string_lossy().into_owned())];
        environment.push(("CLAUDE_CONFIG_DIR".into(), account.to_string_lossy().into_owned()));
        assert_eq!(claude_access_token(&environment).unwrap(), "account-token");
        assert_eq!(claude_organization_id(&environment).unwrap(), "org-123");
        assert_eq!(
            claude_account_config_path(Path::new("C:/Users/u"), Some(Path::new("D:/claude-config"))),
            Path::new("D:/claude-config/.claude.json")
        );
        let _ = fs::remove_dir_all(dir);
    }

    /// 13 December 2026 (ADE watch item 7, Orca #60372): the usage bar's three
    /// credential readers accept a file PowerShell saved with a UTF-8 BOM.
    #[test]
    fn credentials_and_auth_files_are_read_through_a_byte_order_mark() {
        let dir = temp_dir("bom-credentials");
        let credentials = dir.join(".credentials.json");
        fs::write(&credentials, b"\xef\xbb\xbf{\"claudeAiOauth\":{\"accessToken\":\"bom-token\"}}").unwrap();
        assert_eq!(read_claude_access_token_at(&credentials).unwrap(), "bom-token");
        let account = dir.join("account");
        fs::create_dir_all(&account).unwrap();
        fs::write(account.join(".claude.json"), b"\xef\xbb\xbf{\"oauthAccount\":{\"organizationUuid\":\"org-bom\"}}").unwrap();
        let environment = vec![
            ("USERPROFILE".into(), dir.to_string_lossy().into_owned()),
            ("CLAUDE_CONFIG_DIR".into(), account.to_string_lossy().into_owned()),
        ];
        assert_eq!(claude_organization_id(&environment).unwrap(), "org-bom");
        let auth = dir.join("auth.json");
        fs::write(&auth, b"\xef\xbb\xbf{\"opencode-go\":{\"type\":\"api\",\"key\":\"bom-key\"}}").unwrap();
        assert_eq!(key_from_auth_file(&auth).as_deref(), Some("bom-key"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn opencode_resolves_go_keys_from_auth_json_and_read_only_credential_db() {
        let dir = temp_dir("opencode-auth");
        let data_dir = dir.join(".local").join("share").join("opencode");
        fs::create_dir_all(&data_dir).unwrap();
        let auth = data_dir.join("auth.json");
        fs::write(&auth, r#"{"opencode":{"type":"api","key":"zen-key"},"opencode-go":{"type":"api","key":"go-key"}}"#).unwrap();
        assert_eq!(key_from_auth_file(&auth).as_deref(), Some("go-key"));
        let malformed_auth = data_dir.join("malformed-auth.json");
        fs::write(
            &malformed_auth,
            r#"{"opencode-go":{"type":"oauth","key":"wrong"}}"#,
        )
        .unwrap();
        assert_eq!(key_from_auth_file(&malformed_auth), None);
        let auth_env = vec![("USERPROFILE".into(), dir.to_string_lossy().to_string())];
        assert_eq!(opencode_go_keys(&auth_env), vec!["go-key"]);
        let env_preferred = vec![
            ("USERPROFILE".into(), dir.to_string_lossy().to_string()),
            ("OPENCODE_API_KEY".into(), "environment-key".into()),
        ];
        assert_eq!(
            opencode_go_keys(&env_preferred),
            vec!["environment-key", "go-key"]
        );
        assert_eq!(
            opencode_data_dir(&[("USERPROFILE".into(), "C:/Users/u".into())]),
            Some(PathBuf::from("C:/Users/u/.local/share/opencode"))
        );
        assert_eq!(
            opencode_data_dir(&[("XDG_DATA_HOME".into(), "D:/data".into())]),
            Some(PathBuf::from("D:/data/opencode"))
        );

        let db = dir.join("opencode.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("CREATE TABLE credential(integration_id TEXT,value TEXT,active INTEGER,time_created INTEGER);") .unwrap();
            conn.execute(
                "INSERT INTO credential VALUES('opencode-go',?1,1,1)",
                params![r#"{"type":"key","key":"db-go-key"}"#],
            )
            .unwrap();
        }
        assert_eq!(keys_from_credential_db(&db), vec!["db-go-key"]);
        let db_env = vec![("OPENCODE_DB".into(), db.to_string_lossy().to_string())];
        assert_eq!(opencode_go_keys(&db_env), vec!["db-go-key"]);
        let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        assert_eq!(
            conn.query_row("SELECT count(*) FROM credential", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(conn.execute("UPDATE credential SET active=0", []).is_err());
        let env_fallback = vec![("OPENCODE_API_KEY".into(), "env-key".into())];
        assert_eq!(opencode_go_keys(&env_fallback), vec!["env-key"]);
        assert!(opencode_go_keys(&[]).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn opencode_console_oauth_credential_uses_its_unexpired_access_token_only() {
        let dir = temp_dir("opencode-console-oauth");
        let db = dir.join("opencode.db");
        let schema = "CREATE TABLE credential(id TEXT,integration_id TEXT,label TEXT,value TEXT,connector_id TEXT,method_id TEXT,active INTEGER,time_created INTEGER,time_updated INTEGER)";
        let write = |value: &str| {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("DROP TABLE IF EXISTS credential").unwrap();
            conn.execute_batch(schema).unwrap();
            conn.execute("INSERT INTO credential(integration_id,value,active,time_created) VALUES('opencode',?1,1,1)", params![value]).unwrap();
        };
        let future = now_ms() + 3_600_000.0;
        let past = now_ms() - 3_600_000.0;
        // The OpenCode 2 Console sign-in is OAuth: the access token is used, the refresh token never read.
        write(&format!(r#"{{"type":"oauth","methodID":"console","refresh":"refresh-token","access":"access-token","expires":{future},"metadata":{{"server":"https://example.test"}}}}"#));
        assert_eq!(keys_from_credential_db(&db), vec!["access-token"]);
        // An expired token is not a credential; Retinue does not refresh it.
        write(&format!(r#"{{"type":"oauth","methodID":"console","refresh":"refresh-token","access":"access-token","expires":{past}}}"#));
        assert!(keys_from_credential_db(&db).is_empty());
        // An OAuth row with no access token is nothing.
        write(r#"{"type":"oauth","refresh":"refresh-token"}"#);
        assert!(keys_from_credential_db(&db).is_empty());
    }

    #[test]
    fn opencode_console_credential_resolves_and_the_go_credential_wins() {
        let dir = temp_dir("opencode-console-key");
        let db = dir.join("opencode.db");
        let schema = "CREATE TABLE credential(id TEXT,integration_id TEXT,label TEXT,value TEXT,connector_id TEXT,method_id TEXT,active INTEGER,time_created INTEGER,time_updated INTEGER);";
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(schema).unwrap();
            conn.execute(
                "INSERT INTO credential(integration_id,value,active,time_created) VALUES('opencode',?1,1,1)",
                params![r#"{"type":"api","key":"console-key"}"#],
            )
            .unwrap();
        }
        // OpenCode 2 stores no `opencode-go` row: the Console key is the Go key.
        assert_eq!(keys_from_credential_db(&db), vec!["console-key"]);
        let environment = vec![("OPENCODE_DB".into(), db.to_string_lossy().to_string())];
        assert_eq!(opencode_go_keys(&environment), vec!["console-key"]);

        // An inactive Console credential is not a credential.
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute("UPDATE credential SET active=0 WHERE integration_id='opencode'", []).unwrap();
        }
        assert!(keys_from_credential_db(&db).is_empty());
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute("UPDATE credential SET active=1 WHERE integration_id='opencode'", []).unwrap();
            conn.execute(
                "INSERT INTO credential(integration_id,value,active,time_created) VALUES('opencode-go',?1,1,2)",
                params![r#"{"type":"api","key":"go-key"}"#],
            )
            .unwrap();
        }
        // With both rows, the Go credential is preferred.
        assert_eq!(keys_from_credential_db(&db), vec!["go-key", "console-key"]);

        // OpenCode 2 imports auth.json once and keeps newer sign-ins in the
        // database, so database keys are tried before auth.json; the auth.json
        // key stays as a fallback for OpenCode 1 and for a stale first key.
        let data_dir = dir.join(".local").join("share").join("opencode");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(
            data_dir.join("auth.json"),
            r#"{"opencode-go":{"type":"api","key":"auth-file-key"}}"#,
        )
        .unwrap();
        let both_sources = vec![
            ("USERPROFILE".into(), dir.to_string_lossy().to_string()),
            ("OPENCODE_DB".into(), db.to_string_lossy().to_string()),
        ];
        assert_eq!(
            opencode_go_keys(&both_sources),
            vec!["go-key", "console-key", "auth-file-key"]
        );

        // A Console row of a non-API type is not a usable key.
        let oauth_db = dir.join("opencode-oauth.db");
        {
            let conn = Connection::open(&oauth_db).unwrap();
            conn.execute_batch(schema).unwrap();
            conn.execute(
                "INSERT INTO credential(integration_id,value,active,time_created) VALUES('opencode',?1,1,1)",
                params![r#"{"type":"oauth","key":"oauth-key"}"#],
            )
            .unwrap();
        }
        assert!(keys_from_credential_db(&oauth_db).is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn provider_http_requests_point_only_at_the_provider_and_keep_the_token_in_its_header() {
        let secret = "test-go-secret-never-emit";
        let client = reqwest::Client::new();
        let go_request = usage_request(&client, OPENCODE_GO_USAGE_URL, secret, false).unwrap();
        assert_eq!(go_request.url().scheme(), "https");
        assert_eq!(go_request.url().host_str(), Some("opencode.ai"));
        assert_eq!(
            go_request.headers()[reqwest::header::AUTHORIZATION],
            format!("Bearer {secret}")
        );
        assert_eq!(
            go_request.headers()[reqwest::header::ACCEPT],
            "application/json"
        );
        let claude_request = claude_usage_request(&client, CLAUDE_USAGE_URL, secret).unwrap();
        assert_eq!(claude_request.url().scheme(), "https");
        assert_eq!(claude_request.url().host_str(), Some("api.anthropic.com"));
        assert_eq!(claude_request.url().path(), "/api/oauth/usage");
        assert_eq!(claude_request.url().query(), Some("cedar_ember=1&skip_spend=1"));
        assert_eq!(
            claude_request.headers()[reqwest::header::AUTHORIZATION],
            format!("Bearer {secret}")
        );
        assert_eq!(
            claude_request.headers()["anthropic-beta"],
            "oauth-2025-04-20"
        );

        let go_body = br#"{"usage":{"rolling":{"status":"ok","percent":34,"resetsAt":"2026-10-06T14:00:00Z"}}}"#;
        let go = decode_usage_response(reqwest::StatusCode::OK, go_body, false).unwrap();
        assert_eq!(
            normalize_opencode_go_quota("rt", "", &go, "now")
                .unwrap()
                .limits[0]
                .primary
                .as_ref()
                .unwrap()
                .used_percent,
            34
        );
        let claude_body =
            br#"{"five_hour":{"utilization":34.0,"resets_at":"2026-10-06T14:00:00Z"}}"#;
        let claude = decode_usage_response(reqwest::StatusCode::OK, claude_body, true).unwrap();
        assert_eq!(
            normalize_claude_quota("rt", "", &claude, "now").unwrap().limits[0]
                .primary
                .as_ref()
                .unwrap()
                .used_percent,
            34
        );

        assert_eq!(
            decode_usage_response(
                reqwest::StatusCode::UNAUTHORIZED,
                br#"{"error":"credential-body-secret"}"#,
                false
            ),
            Err(SourceFailure::Unauthorized)
        );
        assert_eq!(
            decode_usage_response(
                reqwest::StatusCode::FORBIDDEN,
                br#"{"error":"body-secret"}"#,
                false
            ),
            Err(SourceFailure::NoSubscription)
        );
        assert_eq!(
            decode_usage_response(
                reqwest::StatusCode::FORBIDDEN,
                br#"{"error":"body-secret"}"#,
                true
            ),
            Err(SourceFailure::Unauthorized)
        );
        assert_eq!(
            decode_usage_response(
                reqwest::StatusCode::OK,
                b"malformed body credential-like",
                false
            ),
            Err(SourceFailure::Protocol)
        );
        assert!(!format!("{:?}", SourceFailure::Unauthorized).contains(secret));
        assert!(!format!("{:?}", SourceFailure::NoSubscription).contains("body-secret"));
    }

    /// An npm shim starts the real program and waits for it, so ending the shim
    /// alone would leave the real one running.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_usage_read_that_hangs_leaves_nothing_running() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("retinue-usage-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (script, pid_file) = (dir.join("shim.sh"), dir.join("pid"));
        std::fs::write(&script, format!("#!/bin/sh\nsleep 60 &\necho $! > '{}'\nwait\n", pid_file.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(run_usage_json_within("grok", &script, &[], std::time::Duration::from_secs(2)).await.is_err());
        let pid = std::fs::read_to_string(&pid_file).expect("the shim started its program").trim().to_owned();
        // A process that has ended may stay listed as a zombie until it is reaped.
        let running = || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| !stat.contains(") Z "));
        for _ in 0..40 { if !running() { break; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
        assert!(!running(), "the program behind the shim ended with the read");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn both_usage_reads_reach_only_the_local_mock_and_never_emit_the_token() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let secret = "local-mock-token-never-emit";
        let body = r#"{"five_hour":{"utilization":34.0,"resets_at":"2026-10-06T14:00:00Z"},"cedar_ember":{"eligible":true,"next_grant_id":"g1","grants":[{"id":"g1","resets_left":1,"usable_now":true,"type":"session"}]}}"#;
        let respond = move |body: &'static str| async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0u8; 8192];
            let read = socket.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            assert!(request.starts_with("GET /api/oauth/usage?cedar_ember=1&skip_spend=1 "), "{request}");
            assert!(request.to_ascii_lowercase().contains(&format!("authorization: bearer {secret}")));
            let response = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            socket.write_all(response.as_bytes()).await.unwrap();
        };
        let server = tokio::spawn(respond(body));
        let url = format!("http://{address}/api/oauth/usage");
        let quota = fetch_claude_from("rt", "acct", "now", secret.into(), &url).await.unwrap();
        server.await.unwrap();
        assert_eq!(quota.account_id, "acct");
        assert_eq!(quota.reset_credits.as_ref().unwrap().available_count, 1);
        let serialized = format!("{quota:?}");
        assert!(!serialized.contains(secret));

        let go_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let go_address = go_listener.local_addr().unwrap();
        let go_secret = "local-mock-go-key-never-emit";
        let go_server = tokio::spawn(async move {
            let (mut socket, _) = go_listener.accept().await.unwrap();
            let mut buffer = vec![0u8; 8192];
            let read = socket.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            assert!(request.starts_with("GET /zen/go/v1/usage "), "{request}");
            assert!(request.to_ascii_lowercase().contains(&format!("authorization: bearer {go_secret}")));
            let payload = br#"{"usage":{"rolling":{"status":"ok","percent":21}}}"#;
            let response = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", payload.len(), String::from_utf8_lossy(payload));
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let go_url = format!("http://{go_address}/zen/go/v1/usage");
        let go = fetch_opencode_from("rt", "acct", "now", vec![go_secret.into()], &go_url).await.unwrap();
        go_server.await.unwrap();
        assert_eq!(go.windows[0].used_percent, 21);
        assert!(!format!("{go:?}").contains(go_secret));
    }

    #[tokio::test]
    async fn opencode_tries_each_stored_key_when_the_first_is_refused() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let mut seen = Vec::new();
            for (index, status) in ["401 Unauthorized", "200 OK"].into_iter().enumerate() {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 8192];
                let read = socket.read(&mut buffer).await.unwrap();
                seen.push(String::from_utf8_lossy(&buffer[..read]).to_lowercase());
                let body = if index == 0 {
                    r#"{"error":"refused"}"#
                } else {
                    r#"{"usage":{"rolling":{"status":"ok","percent":21}}}"#
                };
                let response = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                socket.write_all(response.as_bytes()).await.unwrap();
            }
            seen
        });
        let url = format!("http://{address}/zen/go/v1/usage");
        let quota = fetch_opencode_from(
            "rt",
            "acct",
            "now",
            vec!["stale-auth-key".into(), "working-db-key".into()],
            &url,
        )
        .await
        .unwrap();
        let seen = server.await.unwrap();
        assert_eq!(quota.windows[0].used_percent, 21);
        assert!(seen[0].contains("bearer stale-auth-key"));
        assert!(seen[1].contains("bearer working-db-key"));
        assert!(!format!("{quota:?}").contains("working-db-key"));
    }

    #[tokio::test]
    async fn opencode_reports_the_last_refusal_when_every_key_is_refused() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for status in ["401 Unauthorized", "403 Forbidden"] {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0u8; 8192];
                let _ = socket.read(&mut buffer).await.unwrap();
                let body = r#"{"error":"refused"}"#;
                let response = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                socket.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let url = format!("http://{address}/zen/go/v1/usage");
        let result = fetch_opencode_from(
            "rt",
            "acct",
            "now",
            vec!["first-key".into(), "second-key".into()],
            &url,
        )
        .await;
        server.await.unwrap();
        assert_eq!(result, Err(SourceFailure::NoSubscription));
    }
}
