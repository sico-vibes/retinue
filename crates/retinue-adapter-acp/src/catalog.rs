use crate::exec::{ERR_CATALOG, ERR_CATALOG_TIMEOUT};
use retinue_agent_core::{AdapterError, ModelCatalog, ModelInfo, RuntimeSpec};
use retinue_process::{prepare_command, ProcessTree};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
};
use uuid::Uuid;

pub(crate) async fn fetch_model_catalog(
    runtime: &RuntimeSpec,
    timeout: Duration,
    skip_verbose: bool,
) -> Result<ModelCatalog, AdapterError> {
    if !skip_verbose {
        match fetch_cli_catalog(runtime, timeout, true).await {
            Ok(models) => {
                let fetched = unix_now();
                return Ok(ModelCatalog {
                    needs_update: vec![],
                    models,
                    fetched_at: rfc3339_from_unix(fetched),
                    expires_at: rfc3339_from_unix(fetched.saturating_add(60)),
                    fallback: false,
                    source: "cli_list".into(),
                    validated: true,
                });
            }
            Err(AdapterError::Process(message)) if message == ERR_CATALOG_TIMEOUT => return Err(AdapterError::Process(message)),
            Err(_) => {}
        }
    }
    // Modern OpenCode dropped --verbose. Prefer ACP when it can supply effort
    // metadata, then fall back to the plain CLI list if ACP is unavailable.
    let (models, validated, source) = match fetch_config_options(runtime, timeout).await {
        Some(catalog) if !catalog.models.is_empty() => (catalog.models, catalog.validated, "config_options"),
        _ => (fetch_cli_catalog(runtime, timeout, false).await?, false, "cli_list"),
    };
    let fetched = unix_now();
    Ok(ModelCatalog {
        needs_update: vec![],
        models,
        fetched_at: rfc3339_from_unix(fetched),
        expires_at: rfc3339_from_unix(fetched.saturating_add(60)),
        fallback: false,
        source: source.into(),
        validated,
    })
}

async fn fetch_cli_catalog(
    runtime: &RuntimeSpec,
    timeout: Duration,
    verbose: bool,
) -> Result<Vec<ModelInfo>, AdapterError> {
    let mut command = Command::new(&runtime.executable);
    prepare_command(&mut command);
    command
        .args(&runtime.args)
        .arg("models")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if verbose { command.arg("--verbose"); }
    prepare_listing_environment(&mut command);
    let mut child = command
        .spawn()
        .map_err(|_| AdapterError::Process(ERR_CATALOG.into()))?;
    let process_tree = ProcessTree::attach(&mut child).map_err(|_| AdapterError::Process(ERR_CATALOG.into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AdapterError::Process(ERR_CATALOG.into()))?;
    let read = tokio::time::timeout(timeout, read_limited(stdout, 4_000_000)).await;
    let text = match read {
        Err(_) => {
            kill_child(&mut child, &process_tree).await;
            return Err(AdapterError::Process(ERR_CATALOG_TIMEOUT.into()));
        }
        Ok(Err(error)) => {
            kill_child(&mut child, &process_tree).await;
            return Err(error);
        }
        Ok(Ok(text)) => text,
    };
    let status = match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
        Ok(Ok(status)) => status,
        _ => {
            kill_child(&mut child, &process_tree).await;
            return Err(AdapterError::Process(ERR_CATALOG.into()));
        }
    };
    kill_child(&mut child, &process_tree).await;
    if !status.success() {
        return Err(AdapterError::Process(ERR_CATALOG.into()));
    }
    let models = if verbose { parse_verbose_catalog(&text) } else { parse_plain_catalog(&text) };
    models.map_err(|_| AdapterError::Process(ERR_CATALOG.into()))
}

/// A config-options catalog plus whether the provider answered the effort
/// question for every model it listed.
struct ConfigCatalog {
    models: Vec<ModelInfo>,
    validated: bool,
}

/// How long one `session/set_config_option` may take before the walk abandons
/// the probe. The whole walk is additionally bounded by the caller's catalog
/// timeout, so a hung provider cannot exceed the existing catalog budget.
const CONFIG_OPTION_CALL_TIMEOUT: Duration = Duration::from_secs(2);

/// What the provider said for one `session/set_config_option` request.
enum Reply {
    /// A result was returned; it may or may not contain an `effort` option.
    Result(Value),
    /// The provider returned a JSON-RPC error for this request.
    Rejected,
    /// No matching reply arrived before the per-call budget ran out.
    Missing,
}

async fn fetch_config_options(runtime: &RuntimeSpec, timeout: Duration) -> Option<ConfigCatalog> {
    let cwd = CatalogWorkingDirectory::new().ok()?;
    let cwd_arg = cwd.path().to_string_lossy().into_owned();
    let mut command = Command::new(&runtime.executable);
    prepare_command(&mut command);
    command
        .args(&runtime.args)
        .arg("acp")
        .current_dir(cwd.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    prepare_listing_environment(&mut command);
    let mut child = command.spawn().ok()?;
    let process_tree = ProcessTree::attach(&mut child).ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    // The walk enforces its own deadline and returns whatever it learned; the
    // throwaway probe session is always reaped afterwards.
    let result = walk_config_options(stdin, stdout, &cwd_arg, timeout).await;
    let _ = process_tree.terminate();
    let _ = child.kill().await;
    let _ = child.wait().await;
    result
}

/// OpenCode 2 answers `session/new` with the whole model list but a single
/// `effort` option for the current model. It rebuilds that option for the newly
/// selected model on every `session/set_config_option {configId:"model"}`, so
/// the only way to learn every model's levels is to select each one in turn and
/// read the `effort` select back. The walk is sequential and bounded: a model
/// that errors keeps no levels, and the first model that does not answer ends
/// the walk with the partial result.
async fn walk_config_options(
    mut stdin: ChildStdin,
    stdout: ChildStdout,
    cwd_arg: &str,
    budget: Duration,
) -> Option<ConfigCatalog> {
    let deadline = tokio::time::Instant::now() + budget;
    let mut lines = BufReader::new(stdout).lines();
    for request in [
        serde_json::json!({"jsonrpc":"2.0","id":"1","method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{},"clientInfo":{"name":"Retinue","version":"0.1.0"}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"initialized","params":{}}),
        serde_json::json!({"jsonrpc":"2.0","id":"2","method":"session/new","params":{"cwd":cwd_arg,"mcpServers":[]}}),
    ] {
        write_message(&mut stdin, &request).await?;
    }

    let session = match read_reply(&mut lines, "2", remaining_budget(&deadline)?).await {
        Reply::Result(result) => result,
        _ => return None,
    };
    let session_id = session["sessionId"].as_str()?.to_owned();
    let options = crate::exec::options_from_result(&session);
    let model_values = crate::exec::config_option(&options, "model")?["options"].as_array()?.clone();

    let mut per_model: BTreeMap<String, crate::exec::ModelThinking> = BTreeMap::new();
    // `validated` is what the daemon uses to check turn options against the
    // provider. The model list is the provider's own complete list for the
    // account, and each level set is the provider's own answer for that model,
    // so a walk that reached every model without a rejection or budget cut is
    // the authoritative source `validated` is meant to describe. Any skipped
    // model keeps the whole catalog unvalidated even though the rest is real.
    let mut validated = true;
    let mut next_id = 3u64;
    for model in &model_values {
        let Some(model_id) = model["value"].as_str().or_else(|| model["id"].as_str()) else { continue; };
        let Some(limit) = call_budget(&deadline) else { validated = false; break; };
        let request_id = next_id.to_string();
        next_id += 1;
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "session/set_config_option",
            "params": {"sessionId": session_id, "configId": "model", "value": model_id}
        });
        if write_message(&mut stdin, &request).await.is_none() {
            validated = false;
            break;
        }
        match read_reply(&mut lines, &request_id, limit).await {
            Reply::Result(result) => {
                per_model.insert(model_id.to_owned(), thinking_from_options(&crate::exec::options_from_result(&result)));
            }
            // One rejected model keeps an empty list and does not fail the catalog.
            Reply::Rejected => validated = false,
            // A model that never answers is a budget cut: stop and keep what we have.
            Reply::Missing => {
                validated = false;
                break;
            }
        }
    }

    let models = crate::exec::config_option_catalog(&options, &per_model)?;
    Some(ConfigCatalog { models, validated })
}

/// Time left before the overall catalog budget is exhausted.
fn remaining_budget(deadline: &tokio::time::Instant) -> Option<Duration> {
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    (!remaining.is_zero()).then_some(remaining)
}

/// Time left for one walked `session/set_config_option`, capped at one call's
/// budget. `None` means the overall catalog budget is exhausted.
fn call_budget(deadline: &tokio::time::Instant) -> Option<Duration> {
    remaining_budget(deadline).map(|remaining| remaining.min(CONFIG_OPTION_CALL_TIMEOUT))
}

async fn write_message(stdin: &mut ChildStdin, message: &Value) -> Option<()> {
    let mut bytes = serde_json::to_vec(message).ok()?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.ok()
}

async fn read_reply(
    lines: &mut tokio::io::Lines<BufReader<ChildStdout>>,
    id: &str,
    limit: Duration,
) -> Reply {
    tokio::time::timeout(limit, async {
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue; };
            if message["id"].as_str() != Some(id) {
                continue;
            }
            if message.get("error").is_some() {
                return Reply::Rejected;
            }
            return Reply::Result(message["result"].clone());
        }
        Reply::Missing
    })
    .await
    .unwrap_or(Reply::Missing)
}

/// The provider's `effort` option for one model, matched by its `thought_level`
/// category first and the conventional `effort` id second. `default` is the
/// provider's synthetic "use the model default" choice, not a level; it is kept
/// only as the concrete default when the provider's current value names one.
fn thinking_from_options(options: &[Value]) -> crate::exec::ModelThinking {
    let Some(option) = options
        .iter()
        .find(|option| option["category"].as_str() == Some("thought_level"))
        .or_else(|| crate::exec::config_option(options, "effort"))
    else {
        return crate::exec::ModelThinking::default();
    };
    let mut levels = crate::exec::option_values(option)
        .into_iter()
        .filter(|level| level != "default")
        .collect::<Vec<_>>();
    levels.sort_by_key(|level| effort_rank(level));
    levels.dedup();
    let default = crate::exec::current_value(option)
        .filter(|level| level != "default")
        .filter(|level| levels.contains(level));
    crate::exec::ModelThinking { levels, default }
}

async fn kill_child(child: &mut Child, process_tree: &ProcessTree) {
    let _ = process_tree.terminate();
    let _ = child.kill().await;
    let _ = child.wait().await;
}

async fn read_limited(stdout: impl AsyncRead + Unpin, limit: usize) -> Result<String, AdapterError> {
    let mut reader = tokio::io::BufReader::new(stdout);
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let read = reader
            .read(&mut buf)
            .await
            .map_err(|_| AdapterError::Process(ERR_CATALOG.into()))?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read) > limit {
            return Err(AdapterError::Process(ERR_CATALOG.into()));
        }
        out.extend_from_slice(&buf[..read]);
    }
    String::from_utf8(out).map_err(|_| AdapterError::Process(ERR_CATALOG.into()))
}

pub(crate) fn parse_verbose_catalog(text: &str) -> Result<Vec<ModelInfo>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    let mut models = Vec::new();
    while index < lines.len() {
        let line = lines[index].trim();
        if line.is_empty() {
            index += 1;
            continue;
        }
        if !is_header(line) {
            return Err("verbose catalog line is not a model header".into());
        }
        let header = line.to_owned();
        index += 1;
        let (value, next) = take_object(&lines, index)?;
        index = next;
        models.push(model_from(&header, &value)?);
    }
    if models.is_empty() {
        return Err("verbose catalog contained no models".into());
    }
    Ok(models)
}

fn parse_plain_catalog(text: &str) -> Result<Vec<ModelInfo>, String> {
    let mut models = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (provider, id) = line.split_once('/').filter(|_| is_header(line)).ok_or("invalid plain model row")?;
        let model = model_from(line, &serde_json::json!({"id": id, "providerID": provider}))?;
        models.insert(line, model);
    }
    if models.is_empty() { return Err("plain catalog contained no models".into()); }
    Ok(models.into_values().collect())
}

fn is_header(line: &str) -> bool {
    let mut parts = line.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(provider), Some(model), None) => token(provider) && token(model),
        _ => false,
    }
}

fn token(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn take_object(lines: &[&str], start: usize) -> Result<(Value, usize), String> {
    let mut buf = String::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escape = false;
    let mut started = false;
    for (offset, line) in lines.iter().enumerate().skip(start) {
        if !started && line.trim().is_empty() {
            continue;
        }
        for ch in line.chars() {
            if in_string {
                if escape {
                    escape = false;
                } else if ch == '\\' {
                    escape = true;
                } else if ch == '"' {
                    in_string = false;
                }
            } else if ch == '"' {
                in_string = true;
            } else if ch == '{' {
                depth += 1;
                started = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        buf.push_str(line);
        buf.push('\n');
        if started && depth == 0 {
            let value: Value = serde_json::from_str(&buf).map_err(|_| "verbose model JSON is invalid".to_owned())?;
            return Ok((value, offset + 1));
        }
        if started && depth < 0 {
            break;
        }
    }
    Err("verbose model JSON is incomplete".into())
}

fn model_from(header: &str, value: &Value) -> Result<ModelInfo, String> {
    let id = value["id"].as_str().ok_or("verbose model id is missing")?;
    let provider = value["providerID"].as_str().ok_or("verbose model providerID is missing")?;
    let composed = format!("{provider}/{id}");
    if header != composed {
        return Err("verbose model header does not match providerID/id".into());
    }
    if let Some(limit) = value.get("limit") {
        if !limit.is_object() {
            return Err("verbose model limit is invalid".into());
        }
    }
    if let Some(reasoning) = value.pointer("/capabilities/reasoning") {
        if !reasoning.is_boolean() {
            return Err("verbose model reasoning capability is invalid".into());
        }
    }
    let variant_keys = match value.get("variants") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(map)) => map.keys().cloned().collect::<Vec<_>>(),
        Some(_) => return Err("verbose model variants are invalid".into()),
    };
    let display = value["name"].as_str().unwrap_or(header).to_owned();
    // `default` is a synthetic "use the model's own default" choice, not a
    // selectable level; the UI offers that as the null selection. Every other
    // variant key is a real level, kept in OpenCode's spelling but ordered low
    // to high so the picker is deterministic across catalog snapshots.
    let mut supported = variant_keys
        .iter()
        .filter(|level| level.as_str() != "default")
        .cloned()
        .collect::<Vec<_>>();
    supported.sort_by_key(|level| effort_rank(level));
    supported.dedup();
    Ok(ModelInfo {
        id: composed,
        display_name: display,
        provider_id: Some(provider.to_owned()),
        supported_thinking: supported,
        default_thinking: None,
        service_tiers: Vec::new(),
        default_service_tier: None,
        variants: if variant_keys.is_empty() { None } else { Some(variant_keys) },
        host_dependent: true,
        is_default: None,
        group: None,
        availability: None,
        release_date: value.get("release_date").and_then(Value::as_str).filter(|date| is_iso_date(date)).map(str::to_owned),
        context_window: value.pointer("/limit/context").and_then(Value::as_u64),
    })
}

/// Deterministic low-to-high ordering for reasoning-effort levels. Known
/// OpenCode levels get a fixed rank; anything else sorts after them
/// lexicographically so the output never depends on catalog key order.
pub(crate) fn effort_rank(level: &str) -> (u8, String) {
    let rank = match level {
        "none" => 0,
        "minimal" => 1,
        "low" => 2,
        "medium" => 3,
        "high" => 4,
        "xhigh" => 5,
        "max" => 6,
        "ultra" => 7,
        _ => 100,
    };
    (rank, level.to_owned())
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

struct CatalogWorkingDirectory(PathBuf);
impl CatalogWorkingDirectory {
    fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("retinue-opencode-catalog-cwd-{}", Uuid::new_v4()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn path(&self) -> &Path { &self.0 }
}
impl Drop for CatalogWorkingDirectory { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn prepare_listing_environment(command: &mut Command) {
    // Listing must use the user's provider/login configuration, never a Retinue session profile.
    command.env_remove("OPENCODE_CONFIG_CONTENT");
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn rfc3339_from_unix(secs: u64) -> String {
    let days = secs / 86_400;
    let tod = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
    let second = tod % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn civil_from_days(days: u64) -> (i32, u32, u32) {
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (y + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_2_3_plain_catalog_without_claiming_effort() {
        let models = parse_plain_catalog("opencode-go/deepseek-v4.1-flash\r\nopencode/big-pickle\r\n").unwrap();
        assert_eq!(models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["opencode-go/deepseek-v4.1-flash", "opencode/big-pickle"]);
        assert!(models.iter().all(|model| model.supported_thinking.is_empty()));
        assert!(parse_plain_catalog("Help requested").is_err());
        assert!(parse_plain_catalog("").is_err());
    }

    #[test]
    fn unix_epoch_formats_as_rfc3339() {
        assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn verbose_fixture_parses_without_inventing_default_effort() {
        let text = include_str!("../tests/fixtures/models-verbose.txt");
        let models = parse_verbose_catalog(text).unwrap();
        assert_eq!(models.len(), 3);
        assert!(models.iter().all(|model| model.host_dependent));
        assert_eq!(models[0].id, "opencode/big-pickle");
        assert_eq!(models[0].display_name, "Big Pickle");
        assert_eq!(models[0].provider_id.as_deref(), Some("opencode"));
        assert!(models[0].supported_thinking.is_empty());
        assert!(models[0].variants.is_none());
        assert_eq!(models[1].id, "opencode-go/deepseek-v4.1-flash");
        let serialized = serde_json::to_value(&models[0]).unwrap();
        assert!(serialized.get("reportedPrice").is_none());
        let thinking: std::collections::BTreeSet<_> = models[1].supported_thinking.iter().cloned().collect();
        assert_eq!(thinking, ["high", "low", "max"].into_iter().map(str::to_owned).collect());
        assert!(!models[1].supported_thinking.iter().any(|level| level == "default"));
        assert_eq!(models[2].display_name, "Reasoning Only");
        assert!(models[2].supported_thinking.is_empty());
    }

    #[test]
    fn model_price_metadata_is_ignored_and_braces_in_a_string_are_handled() {
        let with_ignored_cost = "opencode/big-pickle\n{\"id\":\"big-pickle\",\"providerID\":\"opencode\",\"name\":\"Big Pickle\",\"cost\":\"free\"}\n";
        let ignored = parse_verbose_catalog(with_ignored_cost).unwrap();
        assert!(serde_json::to_value(&ignored[0]).unwrap().get("reportedPrice").is_none());
        let braces = "opencode/brace-name\n{\"id\":\"brace-name\",\"providerID\":\"opencode\",\"name\":\"Big {Pickle}\",\"cost\":{\"input\":0},\"limit\":{\"context\":1},\"capabilities\":{\"reasoning\":false},\"variants\":{}}\n";
        let models = parse_verbose_catalog(braces).unwrap();
        assert_eq!(models[0].display_name, "Big {Pickle}");
    }

    #[test]
    fn listing_removes_only_inline_retinue_config_and_keeps_user_home_dirs_inherited() {
        let mut command = Command::new("fake-opencode");
        prepare_listing_environment(&mut command);
        let env = command.as_std().get_envs().collect::<std::collections::HashMap<_, _>>();
        assert_eq!(env.get(std::ffi::OsStr::new("OPENCODE_CONFIG_CONTENT")), Some(&None));
        assert!(env.keys().all(|key| !matches!(key.to_str(), Some("HOME" | "XDG_CONFIG_HOME" | "XDG_DATA_HOME" | "XDG_CACHE_HOME" | "XDG_STATE_HOME" | "OPENCODE_CONFIG_DIR" | "OPENCODE_DATA_DIR" | "OPENCODE_CACHE_DIR" | "OPENCODE_STATE_DIR"))));
    }
}
