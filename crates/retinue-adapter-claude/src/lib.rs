//! Claude Code's documented print/stream-json mode, never interactive TUI scraping.
use async_trait::async_trait;
use retinue_agent_core::*;
use retinue_process::{prepare_command, ProcessTree, StdinWriter};
#[cfg(windows)]
use retinue_process::prepare_std_command;
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    process::Stdio,
    time::{Duration as StdDuration, SystemTime},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Child,
    process::Command,
    sync::Mutex,
};
use uuid::Uuid;

const STDERR_TAIL_LIMIT: usize = 8 * 1024;
/// How long an idle conversation's Claude Code process is kept before it is
/// released. A CLI nobody is talking to holds about 140 MB; native resume
/// (`--resume`) costs about a second on the next message, which is what T3 Code
/// chose on 23 November 2026 (its #41174).
const CLAUDE_IDLE_RELEASE: StdDuration = StdDuration::from_secs(2 * 60);
/// 12 December 2026: a cold Claude on a loaded machine may take far longer
/// than 8 s to answer its resume probe. T3 Code gives Claude's boot five
/// minutes; two minutes keeps the conversation's context instead of falling
/// back to a fresh session on a busy host.
const STARTUP_RESUME_TIMEOUT: StdDuration = StdDuration::from_secs(120);
/// How long an idle Claude Code process has to answer the free context request
/// used as its liveness probe (10 December 2026, reliability item 4). The probe
/// sends no prompt and costs no provider tokens.
const LIVENESS_PROBE_LIMIT: StdDuration = StdDuration::from_secs(5);
/// How much of a line that is not JSON is kept for the timeout diagnostic
/// (10 December 2026, reliability T4).
const UNPARSED_LINE_LIMIT: usize = 240;

async fn capture_stderr_tail(
    mut stderr: tokio::process::ChildStderr,
    captured: Arc<Mutex<String>>,
) {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = match stderr.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => read,
        };
        tail.extend_from_slice(&chunk[..read]);
        if tail.len() > STDERR_TAIL_LIMIT {
            let excess = tail.len() - STDERR_TAIL_LIMIT;
            tail.drain(..excess);
        }
        *captured.lock().await = String::from_utf8_lossy(&tail).into_owned();
    }
}

#[derive(Debug,Clone)]
struct PrivateInstructionFile { path:PathBuf, lock_path:PathBuf }
fn private_tmp_dir(override_dir:Option<&std::path::Path>)->PathBuf {
    override_dir.map(PathBuf::from).or_else(||std::env::var_os("RETINUE_PRIVATE_TMP").map(PathBuf::from)).or_else(||std::env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|p|p.join("Retinue").join("private-tmp"))).unwrap_or_else(||std::env::temp_dir().join("Retinue").join("private-tmp"))
}
fn icacls(path:&std::path::Path,directory:bool,system_root_override:Option<&std::path::Path>)->std::io::Result<()> {
    #[cfg(windows)] {
        let root=system_root_override.map(PathBuf::from).or_else(||std::env::var_os("SystemRoot").map(PathBuf::from)).ok_or_else(||std::io::Error::new(std::io::ErrorKind::PermissionDenied,"SystemRoot is unavailable"))?;
        let user=match(std::env::var("USERDOMAIN"),std::env::var("USERNAME")){(Ok(d),Ok(u))if !d.is_empty()&&!u.is_empty()=>format!("{d}\\{u}"),_=>return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"current Windows account is unavailable"))};
        let grant=if directory{format!("{user}:(OI)(CI)F")}else{format!("{user}:F")};
        let mut command=std::process::Command::new(root.join("System32").join("icacls.exe"));prepare_std_command(&mut command);command.arg(path).arg("/inheritance:r").arg("/grant:r").arg(grant).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = command.spawn()?;
        let tree = match ProcessTree::attach_process_id(child.id()) {
            Ok(tree) => tree,
            Err(error) => { let _ = child.kill(); return Err(error); }
        };
        let status=child.wait()?;drop(tree);if !status.success(){return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied,"icacls rejected the private path"))}
    }
    #[cfg(not(windows))] { let _=(path,directory,system_root_override); }
    Ok(())
}
fn remove_private_pair(pair:&PrivateInstructionFile){let _=std::fs::remove_file(&pair.path);let _=std::fs::remove_file(&pair.lock_path);}
fn process_is_live(pid:u32)->bool {
    #[cfg(windows)] unsafe {
        #[link(name="kernel32")] extern "system" { fn OpenProcess(access:u32,inherit:i32,pid:u32)->*mut std::ffi::c_void; fn CloseHandle(handle:*mut std::ffi::c_void)->i32; }
        let handle=OpenProcess(0x1000,0,pid);if handle.is_null(){false}else{let _=CloseHandle(handle);true}
    }
    #[cfg(not(windows))] { std::path::Path::new("/proc").join(pid.to_string()).exists() }
}
fn cleanup_private_instruction_files_at(base:&std::path::Path,now:SystemTime)->std::io::Result<()> {
    let entries=match std::fs::read_dir(base){Ok(v)=>v,Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(()),Err(e)=>return Err(e)};
    for entry in entries.flatten(){let path=entry.path();if path.extension().and_then(|x|x.to_str())!=Some("txt")||!entry.file_name().to_string_lossy().starts_with("instruction-"){continue}
        let Some(stem)=path.file_stem()else{continue};let lock_path=path.with_file_name(format!("{}.lock",stem.to_string_lossy()));let pair=PrivateInstructionFile{path:path.clone(),lock_path:lock_path.clone()};
        let Ok(metadata)=std::fs::metadata(&path)else{continue};let old=metadata.modified().ok().and_then(|m|now.duration_since(m).ok()).is_some_and(|age|age>=StdDuration::from_secs(24*60*60));if !old{continue}
        let Ok(pid_text)=std::fs::read_to_string(&lock_path)else{continue};let Ok(pid)=pid_text.trim().parse::<u32>()else{continue};if !process_is_live(pid){remove_private_pair(&pair)}
    }
    Ok(())
}
fn write_private_instruction_file_at(base:&std::path::Path,text:&str,system_root_override:Option<&std::path::Path>)->std::io::Result<PrivateInstructionFile>{
    std::fs::create_dir_all(base)?;
    #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(base,std::fs::Permissions::from_mode(0o700))?;}
    icacls(base,true,system_root_override)?;cleanup_private_instruction_files_at(base,SystemTime::now())?;
    for _ in 0..8 {let path=base.join(format!("instruction-{}.txt",Uuid::new_v4()));let lock_path=path.with_extension("lock");let mut opts=std::fs::OpenOptions::new();opts.write(true).create_new(true);
        #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
        match opts.open(&path){Ok(mut file)=>{let pair=PrivateInstructionFile{path,lock_path};let result=(||{icacls(&pair.path,false,system_root_override)?;let mut lock=std::fs::OpenOptions::new().write(true).create_new(true).open(&pair.lock_path)?;icacls(&pair.lock_path,false,system_root_override)?;use std::io::Write;write!(lock,"{}",std::process::id())?;lock.flush()?;drop(lock);file.write_all(text.as_bytes())?;file.flush()?;drop(file);Ok(pair.clone())})();if result.is_err(){remove_private_pair(&pair)}return result},Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(e)}
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists,"could not allocate a unique instruction file"))
}
fn write_private_instruction_file_at_dir(override_dir:Option<&std::path::Path>,text:&str,system_root_override:Option<&std::path::Path>)->std::io::Result<PrivateInstructionFile>{let base=private_tmp_dir(override_dir);write_private_instruction_file_at(&base,text,system_root_override)}

/// The models Claude Code lists as disabled because this version of it is too old
/// (2.1.348 answered `Opus 5.6`, `disabled: true`, "Not supported in this version of
/// Claude Code"). A model disabled for any other reason is not something an update
/// fixes, so it is left out.
fn models_needing_update(value: &Value) -> Vec<String> {
    let Some(models) = value["models"].as_array() else { return vec![] };
    let mut names = Vec::<String>::new();
    for model in models {
        let too_old = model["disabled"].as_bool() == Some(true)
            && model["description"].as_str().is_some_and(|text| text.to_ascii_lowercase().contains("not supported in this version"));
        if !too_old { continue; }
        if let Some(name) = model["displayName"].as_str().or_else(|| model["name"].as_str()).or_else(|| model["value"].as_str()) {
            if !names.iter().any(|known| known == name) { names.push(name.to_owned()); }
        }
    }
    names
}

fn parse_model_catalog(value: &Value) -> Result<Vec<ModelInfo>, AdapterError> {
    let models = value["models"].as_array().ok_or_else(|| AdapterError::Protocol("Claude catalog has no models array".into()))?;
    let mut normalized = Vec::new();
    for model in models {
        if model["disabled"].as_bool() == Some(true) {
            continue;
        }
        let id = model["resolvedModel"]
            .as_str()
            .or_else(|| model["value"].as_str())
            .or_else(|| model["id"].as_str())
            .ok_or_else(|| AdapterError::Protocol("Claude catalog model id is missing".into()))?;
        let levels = model["supportedEffortLevels"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
        normalized.push(ModelInfo {
            id: id.into(), display_name: model["displayName"].as_str().or_else(|| model["name"].as_str()).unwrap_or(id).into(),
            provider_id: model["providerId"].as_str().map(str::to_owned), supported_thinking: levels,
            default_thinking: model["defaultEffort"].as_str().map(str::to_owned),
            // Claude reports fast-mode support per model; it is applied through
            // the documented `fastMode` setting rather than a service tier id.
            service_tiers: if model["supportsFastMode"].as_bool() == Some(true) { vec![ServiceTier { id: FAST_MODE_TIER.into(), name: "Fast".into() }] } else { vec![] },
            default_service_tier: None, variants: None, host_dependent: true,
            is_default: model["isDefault"].as_bool().or_else(|| {
                value["default"].as_str().map(|default_id| {
                    id == default_id || model["value"].as_str() == Some(default_id)
                })
            }),
            group: None, availability: None,
            release_date: model["releaseDate"].as_str().filter(|date| claude_iso_date(date)).map(str::to_owned),
            context_window: model["contextWindow"].as_u64(),
        });
    }
    let mut unique = Vec::<ModelInfo>::new();
    for candidate in normalized {
        if let Some(index) = unique.iter().position(|model| model.id == candidate.id) {
            let previous_default = unique[index].is_default == Some(true);
            let candidate_default = candidate.is_default == Some(true);
            let previous_score = model_entry_score(&unique[index]);
            let candidate_score = model_entry_score(&candidate);
            if candidate_score > previous_score {
                let mut selected = candidate;
                merge_model_metadata(&mut selected, &unique[index]);
                unique[index] = selected;
            } else { merge_model_metadata(&mut unique[index], &candidate); }
            if previous_default || candidate_default { unique[index].is_default = Some(true); }
        } else {
            unique.push(candidate);
        }
    }
    if unique.is_empty() { return Err(AdapterError::Protocol("Claude catalog is empty".into())); }
    Ok(unique)
}

fn merge_model_metadata(target: &mut ModelInfo, source: &ModelInfo) {
    for effort in &source.supported_thinking { if !target.supported_thinking.contains(effort) { target.supported_thinking.push(effort.clone()); } }
    for tier in &source.service_tiers { if !target.service_tiers.iter().any(|known| known.id == tier.id) { target.service_tiers.push(tier.clone()); } }
    if target.default_thinking.is_none() { target.default_thinking = source.default_thinking.clone(); }
    if target.default_service_tier.is_none() { target.default_service_tier = source.default_service_tier.clone(); }
    if target.context_window.is_none() { target.context_window = source.context_window; }
    if target.release_date.is_none() { target.release_date = source.release_date.clone(); }
    if target.provider_id.is_none() { target.provider_id = source.provider_id.clone(); }
    if let Some(variants) = &source.variants {
        let target_variants = target.variants.get_or_insert_with(Vec::new);
        for variant in variants { if !target_variants.contains(variant) { target_variants.push(variant.clone()); } }
    }
    target.supported_thinking.sort_by_key(|level| match level.as_str() {
        "low" => 0, "medium" => 1, "high" => 2, "xhigh" => 3, "max" => 4, "ultracode" => 5, _ => 6,
    });
}

fn model_entry_score(model: &ModelInfo) -> (bool, usize, usize, bool) {
    let name = model.display_name.to_ascii_lowercase();
    let concrete = !name.contains("default") && !name.contains("recommended");
    (concrete, model.supported_thinking.len(), model.service_tiers.len(), model.context_window.is_some())
}

fn claude_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10 && bytes[4] == b'-' && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn fallback_catalog() -> Vec<ModelInfo> {
    ["sonnet", "opus", "fable", "haiku"].into_iter().map(|id| ModelInfo {
        id: id.into(), display_name: id.into(), provider_id: None, supported_thinking: vec![],
        default_thinking: None, service_tiers: vec![], default_service_tier: None, variants: None, host_dependent: true,
        is_default: None, group: None, availability: None,
        release_date: None, context_window: None,
    }).collect()
}
const FAST_MODE_TIER: &str = "fast";
/// Synthetic effort id for Claude's Ultracode session setting.
const ULTRACODE: &str = "ultracode";

/// A successful `ultracodeAvailable` probe with workflows enabled confirms the
/// session setting is permitted. Per-model eligibility still comes from each
/// catalog row's actual `xhigh` capability; never infer it from `max`.
fn offer_ultracode(models: &mut [ModelInfo], available_model: Option<&str>) {
    let Some(model_id) = available_model else { return; };
    let probe_confirmed_workflows = models.iter().any(|model| model.id == model_id && model.supported_thinking.iter().any(|level| level == "xhigh"));
    if !probe_confirmed_workflows { return; }
    for model in models {
        if model.supported_thinking.iter().any(|level| level == "xhigh") && !model.supported_thinking.iter().any(|level| level == ULTRACODE) {
            model.supported_thinking.push(ULTRACODE.into());
        }
    }
}
fn typed_args(options: &ExecOptions, instruction_file: Option<&std::path::Path>, instruction_changed: bool) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(model) = options.model.as_deref() { args.extend(["--model".into(), model.into()]); }
    // Ultracode is the independent workflow setting, on top of xhigh effort.
    let ultracode = options.thinking.as_deref() == Some(ULTRACODE);
    if let Some(effort) = options.thinking.as_deref() { args.extend(["--effort".into(), if ultracode { "xhigh".into() } else { effort.into() }]); }
    let fast = options.service_tier.as_deref() == Some(FAST_MODE_TIER);
    match (fast, ultracode, options.enable_workflows) {
        (true, true, true) => args.extend(["--settings".into(), r#"{"fastMode":true,"ultracode":true,"enableWorkflows":true}"#.into()]),
        (true, true, false) => args.extend(["--settings".into(), r#"{"fastMode":true,"ultracode":true}"#.into()]),
        (true, false, true) => args.extend(["--settings".into(), r#"{"fastMode":true,"enableWorkflows":true}"#.into()]),
        (true, false, false) => args.extend(["--settings".into(), r#"{"fastMode":true}"#.into()]),
        (false, true, true) => args.extend(["--settings".into(), r#"{"ultracode":true,"enableWorkflows":true}"#.into()]),
        (false, true, false) => args.extend(["--settings".into(), r#"{"ultracode":true}"#.into()]),
        (false, false, true) => args.extend(["--settings".into(), r#"{"enableWorkflows":true}"#.into()]),
        (false, false, false) => {}
    }
    if let Some(path) = instruction_file { args.extend(["--append-system-prompt-file".into(), path.to_string_lossy().into_owned()]); }
    if instruction_changed { args.extend(["--system-prompt-snapshot".into(), "off".into()]); }
    args
}
/// Plain prompts keep the string form Claude has always received; prompts
/// with images use content blocks, with the text block last as Claude expects.
fn prompt_content(text: &str, attachments: &[retinue_agent_core::PromptAttachment]) -> Result<Value, AdapterError> {
    if attachments.is_empty() { return Ok(json!(text)); }
    let mut blocks = Vec::with_capacity(attachments.len() + 1);
    for attachment in attachments {
        let bytes = std::fs::read(&attachment.path).map_err(|_| AdapterError::Unsupported(format!("Attached image {} could not be read.", attachment.name)))?;
        blocks.push(json!({"type":"image","source":{"type":"base64","media_type":attachment.media_type,"data":base64_encode(&bytes)}}));
    }
    if !text.is_empty() { blocks.push(json!({"type":"text","text":text})); }
    Ok(Value::Array(blocks))
}
fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}
fn permission_args(mode: retinue_agent_core::ApprovalMode) -> Vec<&'static str>{if mode==retinue_agent_core::ApprovalMode::Bypass{vec!["--permission-mode","bypassPermissions","--allow-dangerously-skip-permissions"]}else{vec!["--permission-mode","default"]}}
fn exact_usd_minor(decimal: &str) -> Option<i64> {
    let value = decimal.strip_prefix('+').unwrap_or(decimal);
    if value.starts_with('-') { return None; }
    let mut parts=value.split('.'); let whole=parts.next()?.parse::<i64>().ok()?; let fraction=parts.next().unwrap_or("");
    if parts.next().is_some() || !fraction.bytes().all(|b|b.is_ascii_digit()) || fraction.len()>2 && fraction[2..].bytes().any(|b|b!=b'0') { return None; }
    let first=if !fraction.is_empty() { (fraction.as_bytes()[0]-b'0') as i64 } else { 0 };
    let second=if fraction.len()>1 { (fraction.as_bytes()[1]-b'0') as i64 } else { 0 };
    whole.checked_mul(100)?.checked_add(first*10+second)
}

struct Conn {
    stdin: Mutex<StdinWriter>,
    child: Mutex<Child>,
    process_tree: ProcessTree,
    events: EventSender,
    provider_id: Mutex<Option<String>>,
    active_turn: AtomicBool,
    closed: AtomicBool,
    context_revision: AtomicU64,
    has_delivered_prompt: AtomicBool,
    prompt_awaiting_ack: AtomicBool,
    cancellation_requested: AtomicBool,
    permission_requests: Mutex<HashMap<String, (Value, Value)>>,
    context_requests: Mutex<HashMap<String, tokio::sync::oneshot::Sender<Value>>>,
    local_session_id: String,
    instruction_file: Option<PrivateInstructionFile>,
    mcp_config_file: Option<PrivateInstructionFile>,
    runtime: RuntimeSpec,
    cwd: PathBuf,
    launch_options: ExecOptions,
    desired_instruction_sha256: Option<String>,
    event_sender: EventSender,
    active_turn_id: Mutex<Option<String>>,
    /// The turn Claude began by itself, while it runs.
    own_turn: std::sync::Mutex<Option<String>>,
    /// Stream lines so far, answers to Retinue's own questions left out.
    lines: AtomicU64,
    /// Lines that belong to a turn: its start, words, tools or result. The rest
    /// (a task that changed, a status) says nothing about whether one is running.
    turn_lines: AtomicU64,
    context_window: Mutex<ClaudeContextWindow>,
    stderr_tail: Arc<Mutex<String>>,
    // 10 December 2026 (reliability T4): how many stdout lines were not JSON,
    // and the last of them, bounded. Only `diagnostic()` reads these.
    unparsed_lines: std::sync::atomic::AtomicU32,
    unparsed_tail: Mutex<String>,
    api_retry_count: std::sync::atomic::AtomicU32,
    api_retry_http_status_seen: AtomicBool,
    api_retry_connection_failure: AtomicBool,
    /// When the CLI's first retry was seen with nothing from the provider since.
    retrying_since: std::sync::Mutex<Option<std::time::Instant>>,
    /// When the window a `rate_limit_event` called rejected opens again, in epoch
    /// seconds. For the running turn only; zero is none.
    limit_resets_at: std::sync::atomic::AtomicI64,
    /// Set by `mark_stale`: the next prompt restarts the process and resumes.
    stale: AtomicBool,
    /// Serialises the prompt's process check and write against the idle
    /// release, so a released process is never written into mid-prompt.
    process_gate: Mutex<()>,
    /// One idle release is scheduled at a time.
    idle_release_pending: AtomicBool,
    /// Bumped at every prompt start, so an idle release scheduled for an
    /// earlier turn returns without touching a later turn's process.
    prompt_epoch: AtomicU64,
    /// Work the process still owes after its turn. A fresh Conn after a restart
    /// starts clear (14 December 2026).
    background: std::sync::Mutex<BackgroundWork>,
    /// Which of the messages written to this process it has read. `None` for a CLI that
    /// does not repeat them, where a written message counts as sent, as before.
    receipts: Option<std::sync::Mutex<Receipts>>,
}

/// The messages Retinue wrote to one CLI process, each under an id of its own. With
/// `--replay-user-messages` the CLI repeats a message when it reads it, so one sent into
/// a running turn that never came back was not read (25 December 2026).
#[derive(Default)]
struct Receipts {
    written: std::collections::HashSet<String>,
    /// Whether this CLI has repeated any message yet. One that never does proves nothing.
    repeats: bool,
    /// Steers still to come back: id, turn, text.
    steers: Vec<(String, String, String)>,
}

impl Receipts {
    fn write(&mut self, steer: Option<(&str, &str)>) -> String {
        let id = Uuid::new_v4().to_string();
        self.written.insert(id.clone());
        if let Some((turn, text)) = steer { self.steers.push((id.clone(), turn.to_owned(), text.to_owned())); }
        id
    }

    /// True for one of Retinue's own messages coming back. Its id alone says so: nobody
    /// else has it.
    fn read(&mut self, v: &Value) -> bool {
        let Some(id) = v["uuid"].as_str().filter(|id| v["type"] == "user" && self.written.contains(*id)) else { return false };
        self.repeats = true;
        self.steers.retain(|(steer, _, _)| steer != id);
        true
    }

    /// What the running turn never took. After a turn's own end the CLI opens the next
    /// one with a waiting message, so only the turn that was cut off can leave some.
    fn unread(&mut self, turn: &str) -> Vec<String> {
        if !self.repeats { return Vec::new(); }
        std::mem::take(&mut self.steers).into_iter().filter(|(_, of, _)| of == turn).map(|(_, _, text)| text).collect()
    }
}

/// Whether this CLI can repeat the messages it reads, from its own help. Asked once for
/// each executable; one that does not answer in time is asked again next time.
async fn repeats_messages(r: &RuntimeSpec) -> bool {
    type Asked = (PathBuf, Vec<String>, Option<SystemTime>);
    static KNOWN: std::sync::Mutex<Option<HashMap<Asked, bool>>> = std::sync::Mutex::new(None);
    let modified = std::fs::metadata(&r.executable).and_then(|file| file.modified()).ok();
    let asked = (r.executable.clone(), r.args.clone(), modified);
    if let Some(known) = KNOWN.lock().unwrap_or_else(|poison| poison.into_inner()).as_ref().and_then(|known| known.get(&asked).copied()) { return known; }
    let mut command = Command::new(&r.executable);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.args(&r.args).arg("--help").env("RETINUE_MANAGED", "1").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let Ok(Ok(help)) = tokio::time::timeout(HELP_LIMIT, command.output()).await else { return false };
    let repeats = String::from_utf8_lossy(&help.stdout).contains("--replay-user-messages");
    KNOWN.lock().unwrap_or_else(|poison| poison.into_inner()).get_or_insert_with(HashMap::new).insert(asked, repeats);
    repeats
}

/// How long the CLI may take to print its help.
const HELP_LIMIT: StdDuration = StdDuration::from_secs(5);

#[derive(Debug, Clone, Default)]
struct ClaudeContextWindow {
    used: Option<u64>,
    size: Option<u64>,
    model: Option<String>,
}

fn claude_context_used(per_call_usage: &Value) -> Option<u64> {
    let input = per_call_usage["input_tokens"].as_u64()?;
    // Anthropic's Messages usage fields count cache reads/writes as input
    // tokens; omitted cache buckets mean that no tokens used that bucket.
    input
        .checked_add(per_call_usage["cache_read_input_tokens"].as_u64().unwrap_or(0))?
        .checked_add(per_call_usage["cache_creation_input_tokens"].as_u64().unwrap_or(0))
}

fn claude_context_size(model_usage: &Value, model: Option<&str>) -> Option<u64> {
    let models = model_usage.as_object()?;
    let model = model.or_else(|| (models.len() == 1).then(|| models.keys().next().map(String::as_str)).flatten())?;
    models.get(model)?["contextWindow"].as_u64()
}
/// Claude's `--mcp-config` document for app-owned stdio servers.
fn mcp_config_json(servers: &[McpServerSpec]) -> String {
    let mut map = serde_json::Map::new();
    for server in servers {
        map.insert(server.name.clone(), json!({"type":"stdio","command":server.command,"args":server.args,"env":server.env}));
    }
    json!({"mcpServers":map}).to_string()
}

/// Servers whose every tool is pre-approved (rule `mcp__<server>`). Only
/// Retinue's own team bridge is here: it lists teammates and messages them.
/// An app-owned server that can run commands on another machine — the linked
/// computer's `vps-computer` tools — is deliberately absent, so in a mode that
/// asks, the provider asks about every one of its calls.
const PRE_APPROVED_SERVERS: [&str; 1] = ["retinue"];

/// Pre-approves the tools of the app-owned servers that may run without asking.
fn mcp_allowed_tools(servers: &[McpServerSpec]) -> Vec<String> {
    let pre_approved = servers.iter().map(|server| server.name.as_str()).filter(|name| PRE_APPROVED_SERVERS.contains(name)).map(|name| format!("mcp__{name}")).collect::<Vec<_>>();
    if pre_approved.is_empty() { return Vec::new(); }
    vec!["--allowedTools".into(), pre_approved.join(",")]
}

/// Normalizes `AskUserQuestion` input. Claude keys answers by question text.
fn claude_questions(input: &Value) -> Vec<UserQuestion> {
    input["questions"].as_array().map(|questions| questions.iter().enumerate().filter_map(|(index, item)| {
        let question = item["question"].as_str()?.trim();
        if question.is_empty() { return None; }
        let options = item["options"].as_array().map(|options| options.iter().filter_map(|option| {
            let label = option["label"].as_str()?.trim();
            (!label.is_empty()).then(|| UserQuestionOption { label: label.into(), description: option["description"].as_str().unwrap_or("").trim().into() })
        }).collect()).unwrap_or_default();
        Some(UserQuestion {
            id: question.into(),
            header: item["header"].as_str().map(str::trim).filter(|h| !h.is_empty()).map(str::to_owned).unwrap_or_else(|| format!("Question {}", index + 1)),
            question: question.into(),
            options,
            multi_select: item["multiSelect"].as_bool().unwrap_or(false),
            allow_other: true,
        })
    }).collect()).unwrap_or_default()
}

fn claude_answers(answers: &std::collections::BTreeMap<String, Vec<String>>) -> Value {
    Value::Object(answers.iter().map(|(question, values)| (question.clone(), json!(values.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(", ")))).collect())
}

async fn write_control(c: &Conn, wire: Value) -> Result<(), AdapterError> {
    let mut bytes = serde_json::to_vec(&wire).map_err(|e| AdapterError::Protocol(e.to_string()))?;
    bytes.push(b'\n');
    c.stdin.lock().await.write(&bytes).await.map_err(|e| AdapterError::Process(format!("writing Claude control reply: {e}")))
}

/// The tool call a frame belongs to when the provider ran it inside a
/// sub-agent. Claude puts `parent_tool_use_id` at the top of the frame; older
/// builds nested it under `message`. An empty string means "no parent".
fn parent_tool_call_id(value: &Value) -> Option<String> {
    [&value["parent_tool_use_id"], &value["message"]["parent_tool_use_id"]]
        .into_iter()
        .find_map(|id| id.as_str().map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned))
}

fn unique_model_usage(model_usage: &Value) -> Option<String> {
    let models = model_usage.as_object()?;
    (models.len() == 1).then(|| models.keys().next().cloned()).flatten()
}

async fn schedule_context_usage(conn: Arc<Conn>) {
    if conn.closed.load(Ordering::Acquire) { return; }
    let turn = conn.active_turn_id.lock().await.clone();
    let revision = conn.context_revision.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    let request_id = format!("retinue-context-{}", Uuid::new_v4());
    let (tx, rx) = tokio::sync::oneshot::channel();
    conn.context_requests.lock().await.insert(request_id.clone(), tx);
    if conn.closed.load(Ordering::Acquire) || conn.context_revision.load(Ordering::Acquire) != revision {
        conn.context_requests.lock().await.remove(&request_id);
        return;
    }
    let request_conn = conn.clone();
    if send_context_usage_request(&request_id, move |request| async move { write_control(&request_conn, request).await }).await.is_err() {
        conn.context_requests.lock().await.remove(&request_id);
        return;
    }
    tokio::spawn(async move {
        let Ok(Ok(response)) = tokio::time::timeout(StdDuration::from_secs(5), rx).await else {
            conn.context_requests.lock().await.remove(&request_id);
            return;
        };
        let current_turn = conn.active_turn_id.lock().await.clone();
        // The connection's launch model is immutable; revision, turn, and close
        // checks reject reports from replaced or stale connections. The
        // provider-reported model below remains authoritative for attribution.
        if !context_response_is_current(revision, conn.context_revision.load(Ordering::Acquire), turn.as_deref(), current_turn.as_deref(), conn.closed.load(Ordering::Acquire)) { return; }
        let (used, size, model) = normalize_context_usage(&response);
        if used.is_some() || size.is_some() {
            let _ = conn.events.send(AgentEvent::ContextUpdated { used, size, model, estimated: true, categories: context_categories(&response) }).await;
        }
    });
}

async fn send_context_usage_request<F, Fut>(request_id: &str, write: F) -> Result<(), AdapterError>
where F: FnOnce(Value) -> Fut, Fut: std::future::Future<Output = Result<(), AdapterError>> {
    write(json!({"type":"control_request","request_id":request_id,"request":{"subtype":"get_context_usage"}})).await
}

fn context_response_is_current(expected_revision: u64, current_revision: u64, expected_turn: Option<&str>, current_turn: Option<&str>, closed: bool) -> bool {
    !closed && expected_revision == current_revision && expected_turn == current_turn
}

async fn cancel_context_usage(conn: &Conn) {
    conn.context_revision.fetch_add(1, Ordering::AcqRel);
    let pending = std::mem::take(&mut *conn.context_requests.lock().await);
    drop(pending);
}

fn normalize_context_usage(response: &Value) -> (Option<u64>, Option<u64>, Option<String>) {
    if response["response"]["subtype"].as_str().is_some_and(|subtype| subtype != "success") { return (None, None, None); }
    let report = response["response"]["response"].as_object().map(|_| &response["response"]["response"]).unwrap_or(&response["response"]);
    (report["totalTokens"].as_u64(), report["rawMaxTokens"].as_u64().filter(|capacity| *capacity > 0), report["model"].as_str().map(str::to_owned))
}

/// What fills the window, by the CLI's own names. A `deferred` part is not in the window
/// and an unknown kind says nothing, so both stay out; paths and colours never leave here.
fn context_categories(response: &Value) -> Vec<ContextCategory> {
    let report = response["response"]["response"].as_object().map(|_| &response["response"]["response"]).unwrap_or(&response["response"]);
    report["categories"].as_array().into_iter().flatten().filter_map(|part| {
        let kind = match part["kind"].as_str()? {
            "used" => ContextCategoryKind::Used,
            "buffer" => ContextCategoryKind::Buffer,
            "free" => ContextCategoryKind::Free,
            _ => return None,
        };
        let name = part["name"].as_str()?.trim().chars().take(60).collect::<String>();
        (!name.is_empty()).then_some(ContextCategory { name, kind, tokens: part["tokens"].as_u64()? })
    }).collect()
}

/// Handles control requests Retinue answers itself: app-owned tools run
/// without a prompt, plans become a plan card, and `AskUserQuestion` becomes
/// a question card. Everything else falls through to the permission flow.
async fn intercept_control_request(c: &Conn, v: &Value) -> bool {
    if v["type"].as_str() != Some("control_request") || v["request"]["subtype"].as_str() != Some("can_use_tool") { return false; }
    let original_id = v["request_id"].clone();
    let tool = v["request"]["tool_name"].as_str().unwrap_or("");
    let input = v["request"]["input"].clone();
    if tool.starts_with("mcp__retinue__") {
        let _ = write_control(c, json!({"type":"control_response","response":{"subtype":"success","request_id":original_id,"response":{"behavior":"allow","updatedInput":input}}})).await;
        return true;
    }
    if tool == "ExitPlanMode" {
        if let Some(markdown) = input["plan"].as_str().map(str::trim).filter(|plan| !plan.is_empty()) {
            let _ = c.events.send(AgentEvent::PlanProposed { markdown: markdown.to_owned() }).await;
        }
        let _ = write_control(c, json!({"type":"control_response","response":{"subtype":"success","request_id":original_id,"response":{"behavior":"deny","message":"Retinue showed your plan to the user. Stop here and wait for their approval or feedback in a later message."}}})).await;
        return true;
    }
    if tool == "AskUserQuestion" {
        let questions = claude_questions(&input);
        if questions.is_empty() { return false; }
        let provider_request_id = original_id.as_str().map(str::to_owned).unwrap_or_else(|| original_id.to_string());
        let id = format!("{}:{provider_request_id}", c.local_session_id);
        c.permission_requests.lock().await.insert(id.clone(), (original_id, input));
        let _ = c.events.send(AgentEvent::QuestionRequested { provider_request_id: id, title: "Claude has a question".into(), questions }).await;
        return true;
    }
    false
}

fn control_response(original_id: Value, input: Value, choice: &str) -> Result<Value, AdapterError> {
    let response = match choice {
        "allow" => json!({"behavior":"allow","updatedInput":input}),
        "deny" => json!({"behavior":"deny","message":"Denied in Retinue"}),
        _ => {
            return Err(AdapterError::Unsupported(
                "Claude permission choice must be allow or deny".into(),
            ))
        }
    };
    Ok(
        json!({"type":"control_response","response":{"subtype":"success","request_id":original_id,"response":response}}),
    )
}

fn retry_event_has_http_status(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, child)| {
            let key = key.to_ascii_lowercase();
            let status_field = matches!(key.as_str(), "status" | "http_status" | "httpstatus" | "status_code" | "statuscode");
            (status_field && child.as_u64().is_some_and(|status| (100..=599).contains(&status)))
                || retry_event_has_http_status(child)
        }),
        Value::Array(values) => values.iter().any(retry_event_has_http_status),
        _ => false,
    }
}

fn retry_event_has_connection_failure(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            let text = text.to_ascii_lowercase();
            ["connection error", "connection failed", "connectionerror", "econn", "socket error", "network error"]
                .iter().any(|marker| text.contains(marker))
        }
        Value::Object(fields) => fields.values().any(retry_event_has_connection_failure),
        Value::Array(values) => values.iter().any(retry_event_has_connection_failure),
        _ => false,
    }
}

fn record_api_retry(conn: &Conn, event: &Value) {
    conn.api_retry_count.fetch_add(1, Ordering::Relaxed);
    if retry_event_has_http_status(event) {
        conn.api_retry_http_status_seen.store(true, Ordering::Relaxed);
    }
    if retry_event_has_connection_failure(event) {
        conn.api_retry_connection_failure.store(true, Ordering::Relaxed);
    }
}

/// How long the CLI's retries alone keep a turn alive. It waits longer between two of
/// them than a turn has to start, so without them a healthy turn on an overloaded
/// provider was stopped; past this the ordinary silence limit ends a dead one.
const RETRIES_COUNT_AS_WORK: StdDuration = StdDuration::from_secs(10 * 60);

/// Whether a retry at `now` still counts as work, given when the first one was.
fn retry_counts_as_work(first: &mut Option<std::time::Instant>, now: std::time::Instant) -> bool {
    now.saturating_duration_since(*first.get_or_insert(now)) < RETRIES_COUNT_AS_WORK
}

/// Whether this line shows the model at work with nothing to show for it yet: it is
/// thinking, or the CLI says what it is doing (24 December 2026). Only the fact is
/// used, never the text. A sub-agent's frames say nothing about this turn, and the
/// status `requesting` opens every turn, answered or not.
fn shows_silent_work(v: &Value) -> bool {
    if parent_tool_call_id(v).is_some() { return false; }
    let thinks = |kind: &Value| matches!(kind.as_str(), Some("thinking" | "redacted_thinking" | "thinking_delta" | "signature_delta"));
    match v["type"].as_str() {
        Some("stream_event") => thinks(&v["event"]["content_block"]["type"]) || thinks(&v["event"]["delta"]["type"]),
        Some("assistant") => v["message"]["content"].as_array().is_some_and(|blocks| blocks.iter().any(|block| thinks(&block["type"]))),
        Some("system") => v["subtype"] == "status" && v["status"].as_str().is_some_and(|status| status != "requesting"),
        _ => false,
    }
}

/// Releases one idle conversation's Claude process after `after` with no turn
/// running: a CLI nobody is talking to holds about 140 MB, and native resume
/// costs about a second on the next message (T3 Code #41174, 23 November 2026).
/// The connection stays installed with its provider id, so the next prompt takes
/// the existing `process_exited` path and starts the CLI again with `--resume`.
/// The turn epoch (`prompt_epoch`, bumped at every prompt start) makes a
/// release scheduled before a later turn return without touching its process.
/// A process that started background work is never released while it may still
/// be running that work (a dev server or watcher would die with the CLI).
fn schedule_idle_release(
    sessions: Arc<Mutex<HashMap<String, Arc<Conn>>>>,
    conn: Arc<Conn>,
    after: StdDuration,
) {
    if conn.holds_background_work() { return; }
    if conn.idle_release_pending.swap(true, Ordering::AcqRel) { return; }
    let epoch = conn.prompt_epoch.load(Ordering::Acquire);
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        let _gate = conn.process_gate.lock().await;
        if !conn.idle_release_pending.swap(false, Ordering::AcqRel)
            || conn.closed.load(Ordering::Acquire)
            || conn.active_turn.load(Ordering::Acquire)
            || conn.prompt_epoch.load(Ordering::Acquire) != epoch
            || conn.holds_background_work()
        {
            return;
        }
        // A replacement connection owns the conversation now; this one is not ours to close.
        if !sessions.lock().await.get(&conn.local_session_id).is_some_and(|installed| Arc::ptr_eq(installed, &conn)) {
            return;
        }
        conn.closed.store(true, Ordering::Release);
        cancel_context_usage(&conn).await;
        conn.stdin.lock().await.close(&mut *conn.child.lock().await, &conn.process_tree).await;
    });
}

#[derive(Default)]
pub struct ClaudeAdapter {
    sessions: Arc<Mutex<HashMap<String, Arc<Conn>>>>,
    // (claude, codex) instruction-hash pair tracked per session; naming the tuple would not add meaning.
    #[allow(clippy::type_complexity)]
    instruction_hash_context: Mutex<HashMap<String,(Option<String>,Option<String>)>>,
    private_tmp_override: Option<PathBuf>,
    system_root_override: Option<PathBuf>,
    /// 0 means [`CLAUDE_IDLE_RELEASE`]; tests set a short one.
    idle_release_ms: AtomicU64,
}
/// What a Claude Code process still owes once its turn is over. It owns this work, so
/// closing the process ends it: a dev server or watcher, a sub-agent in the
/// background, a wake-up up to an hour away, a session cron.
#[derive(Default)]
struct BackgroundWork {
    /// A call that starts background work was seen. Only used until the CLI reports
    /// its own list, which older versions never do.
    started: bool,
    /// How many background tasks the CLI last said are alive.
    alive: Option<usize>,
    /// The same tasks, without the CLI's own housekeeping.
    tasks: Vec<BackgroundTask>,
    wakeup: Option<std::time::Instant>,
    crons: usize,
}

/// How long the CLI may take to answer that it stopped a background task.
const STOP_TASK_LIMIT: StdDuration = StdDuration::from_secs(10);

/// The CLI clamps a wake-up to an hour; the margin is for it to start its turn.
const WAKEUP_LONGEST_SECS: u64 = 3600;
const WAKEUP_MARGIN: StdDuration = StdDuration::from_secs(120);

impl BackgroundWork {
    fn owed(&self) -> bool {
        self.crons > 0
            || self.wakeup.is_some_and(|due| std::time::Instant::now() < due)
            || self.alive.map_or(self.started, |alive| alive > 0)
    }

    fn note(&mut self, v: &Value) {
        if v["type"] == "system" && v["subtype"] == "background_tasks_changed" {
            // The whole list each time, never a difference.
            if let Some(tasks) = v["tasks"].as_array() {
                self.alive = Some(tasks.len());
                self.tasks = tasks.iter().filter(|task| task["ambient"] != true).filter_map(background_task).collect();
            }
            return;
        }
        if v["type"] != "assistant" { return; }
        for call in v["message"]["content"].as_array().into_iter().flatten().filter(|block| block["type"] == "tool_use") {
            let input = &call["input"];
            match call["name"].as_str().unwrap_or("") {
                "ScheduleWakeup" => {
                    let delay = input["delaySeconds"].as_f64().map_or(WAKEUP_LONGEST_SECS, |secs| secs.clamp(0.0, WAKEUP_LONGEST_SECS as f64) as u64);
                    self.wakeup = Some(std::time::Instant::now() + StdDuration::from_secs(delay) + WAKEUP_MARGIN);
                }
                "CronCreate" => self.crons += 1,
                "CronDelete" => self.crons = self.crons.saturating_sub(1),
                "Monitor" => self.started = true,
                _ if input["run_in_background"] == true => self.started = true,
                _ => {}
            }
        }
    }
}

fn background_task(task: &Value) -> Option<BackgroundTask> {
    let id = task["task_id"].as_str().filter(|id| !id.is_empty())?;
    let kind = match task["task_type"].as_str().unwrap_or("") {
        "local_bash" => BackgroundTaskKind::Command,
        "local_agent" | "remote_agent" => BackgroundTaskKind::Agent,
        "local_workflow" => BackgroundTaskKind::Workflow,
        _ => BackgroundTaskKind::Other,
    };
    let title = task["description"].as_str().map(str::trim).filter(|title| !title.is_empty()).map(str::to_owned);
    Some(BackgroundTask { id: id.to_owned(), kind, title })
}

/// The bot's own words or tools, never a sub-agent's: one that works in the
/// background reports between turns without starting one.
fn begins_a_reply(v: &Value) -> bool {
    matches!(v["type"].as_str(), Some("assistant" | "stream_event")) && parent_tool_call_id(v).is_none()
}

fn belongs_to_a_turn(v: &Value) -> bool {
    matches!(v["type"].as_str(), Some("user" | "result")) || begins_a_reply(v) || (v["type"] == "system" && v["subtype"] == "init")
}

/// How long a prompt waits for its own answer after the result of a turn that
/// Claude began by itself. The next turn starts at once, so silence means that
/// one reply answered both.
const HELD_RESULT_WAIT: StdDuration = StdDuration::from_secs(10);

/// The running turn stays open after another turn's result, unless nothing follows.
async fn hold_the_turn_open(sessions: Arc<Mutex<HashMap<String, Arc<Conn>>>>, conn: Arc<Conn>, idle_release: StdDuration) {
    let (begun, turn) = (conn.turn_lines.load(Ordering::SeqCst), conn.active_turn_id.lock().await.clone());
    tokio::spawn(async move {
        tokio::time::sleep(HELD_RESULT_WAIT).await;
        if conn.closed.load(Ordering::Acquire) || conn.turn_lines.load(Ordering::SeqCst) != begun || *conn.active_turn_id.lock().await != turn { return; }
        if !conn.active_turn.swap(false, Ordering::SeqCst) { return; }
        schedule_idle_release(sessions, conn.clone(), idle_release);
        let _ = conn.events.send(AgentEvent::TurnCompleted).await;
    });
}

impl Conn {
    /// Whether this result belongs to a turn Claude began by itself while the
    /// running turn is the owner's.
    async fn ends_another_turn(&self, v: &Value) -> bool {
        let own = self.own_turn.lock().unwrap_or_else(|poison| poison.into_inner()).take();
        if !self.active_turn.load(Ordering::SeqCst) { return false; }
        match own {
            Some(own) => self.active_turn_id.lock().await.as_deref() != Some(own.as_str()),
            None => v["origin"]["kind"].as_str() == Some("task-notification"),
        }
    }

    /// A turn is over, or another begins: what it learned about retries and limits
    /// goes with it.
    fn forget_retries_and_limits(&self) {
        *self.retrying_since.lock().unwrap_or_else(|poison| poison.into_inner()) = None;
        self.limit_resets_at.store(0, Ordering::SeqCst);
    }

    /// Whether this line says the turn is still being worked on.
    fn shows_work(&self, v: &Value) -> bool {
        let mut retrying = self.retrying_since.lock().unwrap_or_else(|poison| poison.into_inner());
        if v["type"] == "system" && v["subtype"] == "api_retry" { return retry_counts_as_work(&mut retrying, std::time::Instant::now()); }
        if begins_a_reply(v) { *retrying = None; }
        shows_silent_work(v)
    }

    /// Keeps the reset time of a window the provider refused, until the turn ends. The
    /// event alone never pauses anything: a warning is not a limit, and a refused
    /// window can still be answered from another one (24 December 2026).
    fn note_limit(&self, v: &Value) {
        if v["type"] != "rate_limit_event" || v["rate_limit_info"]["status"] != "rejected" { return; }
        let now = chrono::Utc::now().timestamp();
        if let Some(wait) = retinue_agent_core::recovery::provider_retry_after(&v["rate_limit_info"], now) {
            self.limit_resets_at.fetch_max(now.saturating_add(wait), Ordering::SeqCst);
        }
    }

    /// The reset time for a turn that ended on a limit without naming one.
    fn limit_reset_for(&self, v: &Value) -> Option<i64> {
        let now = chrono::Utc::now().timestamp();
        let reset = self.limit_resets_at.load(Ordering::SeqCst);
        (reset > now
            && v["type"] == "result" && v["is_error"] == true
            && recovery_hint_for_claude_result(v) == Some(RecoveryHintKind::RateLimited)
            && retinue_agent_core::recovery::provider_retry_after(v, now).is_none())
            .then_some(reset)
    }

    /// Gives a message to this process the id it comes back under, when it does come back.
    fn under_an_id(&self, mut message: Value, steer: Option<(&str, &str)>) -> Value {
        if let Some(receipts) = &self.receipts {
            message["uuid"] = json!(receipts.lock().unwrap_or_else(|poison| poison.into_inner()).write(steer));
        }
        message
    }

    fn holds_background_work(&self) -> bool {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).owed()
    }

    fn background_tasks(&self) -> Vec<BackgroundTask> {
        self.background.lock().unwrap_or_else(|poison| poison.into_inner()).tasks.clone()
    }

    /// Records one stream line. True when it says the last of the work is over.
    fn note_background_work(&self, v: &Value) -> bool {
        let mut background = self.background.lock().unwrap_or_else(|poison| poison.into_inner());
        let before = background.owed();
        background.note(v);
        before && !background.owed()
    }
}

async fn parse_line(
    tx: &EventSender,
    v: &Value,
    provider_id: &Mutex<Option<String>>,
    permission_requests: &Mutex<HashMap<String, (Value, Value)>>,
    local_session_id: &str,
    active_turn_id: &Mutex<Option<String>>,
    context_window: &Mutex<ClaudeContextWindow>,
) {
    let typ = v["type"].as_str().unwrap_or("");
    match typ {
        "system" => {
            if v["subtype"].as_str() == Some("init") {
                if let Some(id) = v["session_id"].as_str() {
                    *provider_id.lock().await = Some(id.into());
                    let _ = tx
                        .send(AgentEvent::SessionStarted {
                            provider_session_id: id.into(),
                        })
                        .await;
                }
            }
        }
        "stream_event" => {
            // Claude 2.1.314 sends no partial deltas for a sub-agent, but a
            // frame that names its parent must never stream into the reply.
            if parent_tool_call_id(v).is_some() {
                return;
            }
            let e = &v["event"];
            if e["type"].as_str() == Some("content_block_delta") {
                if let Some(t) = e["delta"]["text"].as_str() {
                    let _ = tx.send(AgentEvent::AssistantDelta { text: t.into() }).await;
                }
            }
        }
        "assistant" => {
            let parent = parent_tool_call_id(v);
            let model = parent.is_none().then(|| v["message"]["model"].as_str().map(str::to_owned)).flatten();
            let used = parent.is_none().then(|| claude_context_used(&v["message"]["usage"])).flatten();
            if model.is_some() || used.is_some() {
                let (used, size, context_model) = {
                    let mut context = context_window.lock().await;
                    let changed_model = model.as_ref().is_some_and(|value| context.model.as_ref().is_some_and(|previous| previous != value));
                    if changed_model { context.size = None; context.used = None; }
                    if let Some(model) = model { context.model = Some(model); }
                    if let Some(used) = used { context.used = Some(used); }
                    (context.used, context.size, context.model.clone())
                };
                let _ = tx.send(AgentEvent::ContextUpdated { used, size, model: context_model, estimated: false, categories: Vec::new() }).await;
            }
            if let Some(content) = v["message"]["content"].as_array() {
                for c in content {
                    match c["type"].as_str().unwrap_or("") {
                        "text" => {
                            if let Some(s) = c["text"].as_str() {
                                // A sub-agent's words are its own work, shown as
                                // the output of the row that started it.
                                let event = match &parent {
                                    Some(parent_tool_call_id) => AgentEvent::SubagentText { parent_tool_call_id: parent_tool_call_id.clone(), text: s.into() },
                                    None => AgentEvent::AssistantMessage { text: s.into() },
                                };
                                let _ = tx.send(event).await;
                            }
                        }
                        "tool_use" => {
                            let name = c["name"].as_str().unwrap_or("tool");
                            let plan_tool = is_plan_tool(name);
                            // The provider's own task list is a step list, not a
                            // tool row: send it first, then mark its row `plan`
                            // so the window can show the list instead.
                            if plan_tool {
                                if let Some(todos) = c["input"].get("todos").filter(|todos| todos.is_array()) {
                                    let _ = tx.send(AgentEvent::PlanUpdated { items: plan_items_from_todos(Some(todos)) }).await;
                                }
                            }
                            let _ = tx
                                .send(AgentEvent::ToolStarted {
                                    tool_call_id: c["id"].as_str().unwrap_or("claude-tool").into(),
                                    kind: if plan_tool { "plan".into() } else { name.into() },
                                    title: if plan_tool { "Updated the task list".into() } else { tool_activity(name, c, "Claude tool").label },
                                    raw: c.clone(),
                                    parent_tool_call_id: parent.clone(),
                                })
                                .await;
                        }
                        _ => {}
                    }
                }
            }
        }
        "user" => {
            let parent = parent_tool_call_id(v);
            if let Some(content) = v["message"]["content"].as_array() {
                for c in content {
                    if c["type"].as_str() == Some("tool_result") {
                        let _ = tx
                            .send(AgentEvent::ToolCompleted {
                                tool_call_id: c["tool_use_id"]
                                    .as_str()
                                    .unwrap_or("claude-tool")
                                    .into(),
                                raw: c.clone(),
                                parent_tool_call_id: parent.clone(),
                            })
                            .await;
                    }
                }
            }
        }
        "result" if resume_rejected_result(v) => {
        }
        "result" if replayed_task_notification_result(v) => {
        }
        "result" if v["is_error"].as_bool().unwrap_or(false) => {
            let terminal_reason = v["terminal_reason"].as_str().unwrap_or("");
            let error_text = v["result"].as_str().unwrap_or("").to_ascii_lowercase();
            if terminal_reason == "prompt_too_long"
                || error_text.contains("prompt_too_long")
                || error_text.contains("prompt is too long")
                || error_text.contains("context window is full")
                // The context refills right after each compaction (CLI 2.1.309 on).
                || error_text.contains("autocompact is thrashing")
            {
                let _ = tx.send(AgentEvent::ContextExhausted).await;
                return;
            }
            let turn_id = active_turn_id.lock().await.clone().unwrap_or_default();
            let _ = tx.send(AgentEvent::UsageReport { turn_id, report: UsageReport {
                input_tokens: None, output_tokens: None, cache_read_tokens: None, cache_write_tokens: None, reasoning_tokens: None,
                usage_status: "unreported".into(), evidence_note: None, provider_update_id: None, context_used: None, context_size: None,
                model: None, cost_minor: None, cost_currency: None, reported_cost_decimal: None,
                cost_is_cumulative: false,
            }}).await;
            if let Some(kind) = recovery_hint_for_claude_result(v) {
                let _ = tx.send(AgentEvent::RecoveryHint { kind, retry_after_secs: retinue_agent_core::recovery::provider_retry_after(v, chrono::Utc::now().timestamp()).map(|secs| secs.max(0) as u64) }).await;
            }
            let _ = tx
                .send(AgentEvent::Error {
                    message: v["result"]
                        .as_str()
                        .filter(|message| !message.trim().is_empty())
                        .or_else(|| v["errors"].as_array().and_then(|errors| errors.iter().find_map(Value::as_str)))
                        .unwrap_or("Claude reported a turn error")
                        .to_owned(),
                })
                .await;
        }
        "result" | "held_result" => {
            let u = &v["usage"];
            if !v["is_error"].as_bool().unwrap_or(false) {
                let context = {
                    let mut context = context_window.lock().await;
                    if context.model.is_none() { context.model = unique_model_usage(&v["modelUsage"]); }
                    let model_key = context.model.as_deref();
                    if context.size.is_none() { context.size = claude_context_size(&v["modelUsage"], model_key); }
                    (context.used, context.size, context.model.clone())
                };
                if context.0.is_some() || context.1.is_some() || context.2.is_some() {
                    let _ = tx.send(AgentEvent::ContextUpdated { used: context.0, size: context.1, model: context.2.clone(), estimated: false, categories: Vec::new() }).await;
                }
                let usage_model = unique_model_usage(&v["modelUsage"]).filter(|usage_model| context.2.as_ref().is_none_or(|context_model| context_model == usage_model));
                let total_cost = v["total_cost_usd"].as_number().map(ToString::to_string);
                let cost_minor = total_cost.as_deref().and_then(exact_usd_minor);
            let turn_id = active_turn_id.lock().await.clone().unwrap_or_default();
            let _ = tx.send(AgentEvent::UsageReport { turn_id, report: UsageReport {
                    input_tokens: u["input_tokens"].as_u64(), output_tokens: u["output_tokens"].as_u64(),
                    cache_read_tokens: u["cache_read_input_tokens"].as_u64(), cache_write_tokens: u["cache_creation_input_tokens"].as_u64(),
                    reasoning_tokens: u["output_tokens_details"]["thinking_tokens"].as_u64(), usage_status: if u.is_object() { "reported" } else { "unreported" }.into(), evidence_note: None,
                    provider_update_id: None, context_used: context.0, context_size: context.1,
                    model: usage_model, cost_minor, cost_currency: cost_minor.map(|_| "USD".into()),
                    reported_cost_decimal: total_cost, cost_is_cumulative: false,
                }}).await;
            } else {
                let _ = tx.send(AgentEvent::UsageReport { turn_id: String::new(), report: UsageReport {
                    input_tokens: None, output_tokens: None, cache_read_tokens: None, cache_write_tokens: None, reasoning_tokens: None,
                    usage_status: "unreported".into(), evidence_note: None, provider_update_id: None, context_used: None, context_size: None,
                    model: None, cost_minor: None, cost_currency: None, reported_cost_decimal: None,
                    cost_is_cumulative: false,
                }}).await;
            }
            if v["type"] == "result" { let _ = tx.send(AgentEvent::TurnCompleted).await; }
        }
        "control_request" => {
            // Claude's stream-json request identifiers are JSON values, not
            // necessarily strings. Keep the original value for the response.
            if v["request"]["subtype"].as_str() != Some("can_use_tool") {
                return;
            }
            let original_id = v["request_id"].clone();
            let provider_request_id = original_id
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| original_id.to_string());
            let id = format!("{local_session_id}:{provider_request_id}");
            let tool_name = v["request"]["tool_name"]
                .as_str()
                .unwrap_or("tool")
                .to_owned();
            let input = v["request"]["input"].clone();
            permission_requests
                .lock()
                .await
                .insert(id.clone(), (original_id, input.clone()));
            let _ = tx
                .send(AgentEvent::PermissionRequested {
                    provider_request_id: id,
                    title: format!("Allow Claude to use {tool_name}?"),
                    detail: Some(input.to_string()),
                    choices: vec!["allow".into(), "deny".into()],
                    raw: v.clone(),
                })
                .await;
        }
        "control_cancel_request" => {
            let original_id = v["request_id"].clone();
            let provider_request_id = original_id
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| original_id.to_string());
            permission_requests
                .lock()
                .await
                .remove(&format!("{local_session_id}:{provider_request_id}"));
        }
        _ => {}
    }
}

/// Maps structured provider evidence to a recovery hint. Only an explicit HTTP
/// status the CLI reports for the failed turn is used; free-text `errors[]`,
/// `result` and stderr never produce a hint (see the Phase 1B evidence table).
fn recovery_hint_for_claude_result(value: &Value) -> Option<RecoveryHintKind> {
    retinue_agent_core::recovery::provider_recovery(value)
}

fn resume_rejected_result(value: &Value) -> bool {
    value["type"].as_str() == Some("result")
        && value["subtype"].as_str() == Some("error_during_execution")
        && value["num_turns"].as_u64() == Some(0)
        && value["errors"].as_array().is_some_and(|errors| {
            errors.iter().any(|error| {
                error.as_str().is_some_and(|message| {
                    message.starts_with("No conversation found with session ID")
                })
            })
        })
}

/// A resumed session replays a background task from the previous one: Claude
/// prints `task_notification`, then `init`, then an empty `result` with
/// `num_turns: 0` and `origin.kind: "task-notification"`, and only then the real
/// turn. That result ends no turn; a task that really finishes starts a turn
/// with `num_turns` of at least 1 (Monocode #532, #1301).
fn replayed_task_notification_result(value: &Value) -> bool {
    value["type"].as_str() == Some("result")
        && value["num_turns"].as_u64() == Some(0)
        && value["origin"]["kind"].as_str() == Some("task-notification")
}
impl ClaudeAdapter {
    pub fn with_private_tmp_dir(path:PathBuf)->Self{Self{sessions:Arc::new(Mutex::new(HashMap::new())),instruction_hash_context:Mutex::new(HashMap::new()),private_tmp_override:Some(path),system_root_override:None,idle_release_ms:AtomicU64::new(0)}}
    /// Test seam: use a fake `System32/icacls.exe` while keeping the same ACL arguments.
    pub fn with_test_acl_executable(path:PathBuf,system_root:PathBuf)->Self{Self{sessions:Arc::new(Mutex::new(HashMap::new())),instruction_hash_context:Mutex::new(HashMap::new()),private_tmp_override:Some(path),system_root_override:Some(system_root),idle_release_ms:AtomicU64::new(0)}}
    /// Test seam: release an idle process after `timeout` instead of [`CLAUDE_IDLE_RELEASE`].
    pub fn with_idle_release(self, timeout: StdDuration) -> Self {
        self.idle_release_ms.store(timeout.as_millis().max(1) as u64, Ordering::Relaxed);
        self
    }
    fn idle_release(&self) -> StdDuration {
        let millis = self.idle_release_ms.load(Ordering::Relaxed);
        if millis == 0 { CLAUDE_IDLE_RELEASE } else { StdDuration::from_millis(millis) }
    }
    fn create_instruction_file(&self,text:&str)->std::io::Result<PrivateInstructionFile>{write_private_instruction_file_at_dir(self.private_tmp_override.as_deref(),text,self.system_root_override.as_deref())}
    // Launch inputs for the persistent claude child; a parameter struct would only relocate them.
    #[allow(clippy::too_many_arguments)]
    // The paired single-line `if let ... {}` temp-file cleanups are not a missing `else`.
    #[allow(clippy::possible_missing_else)]
    async fn start(
        &self,
        r: &RuntimeSpec,
        cwd: &PathBuf,
        provider_session_id: Option<&str>,
        events: EventSender,
        local_session_id: &str,
        options: &ExecOptions,
        instruction_changed: bool,
        desired_instruction_sha256: Option<String>,
    ) -> Result<Arc<Conn>, AdapterError> {
        let assigned_id = provider_session_id
            .map(str::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let mut c = Command::new(&r.executable);
        prepare_command(&mut c);
        c.args(&r.args).args([
            "-p",
            "--output-format",
            "stream-json",
            "--input-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--include-hook-events",
        ]);
        if options.plan_mode { c.args(["--permission-mode", "plan"]); } else { c.args(permission_args(options.approval_mode)); }
        for (key, value) in options.spawn_env()? {
            match value { Some(value) => c.env(key, value), None => c.env_remove(key) };
        }
        // Newer models get no to-do list unless it is asked for, and then in a
        // shape that arrives in pieces; the window shows the whole-list one.
        for (key, value) in [("CLAUDE_CODE_ENABLE_TODO_TOOLS", "1"), ("CLAUDE_CODE_ENABLE_TASKS", "0")] {
            if std::env::var_os(key).is_none() { c.env(key, value); }
        }
        // Wave 13: marks this Claude Code as Retinue's own, so the outside-session
        // hook bridge ignores it and the conversation is not shown twice.
        c.env("RETINUE_MANAGED", "1");
        let instruction_file = if let Some(instructions) = options.instructions.as_deref().filter(|s| !s.is_empty()) {
            Some(self.create_instruction_file(instructions).map_err(|e| AdapterError::Process(format!("private instruction file unavailable: {e}")))?)
        } else { None };
        c.args(typed_args(options, instruction_file.as_ref().map(|f|f.path.as_path()), instruction_changed));
        let receipts = repeats_messages(r).await.then(std::sync::Mutex::<Receipts>::default);
        if receipts.is_some() { c.arg("--replay-user-messages"); }
        // The MCP config carries a per-session capability, so it goes in a
        // private file rather than the command line.
        let mcp_config_file = if options.mcp_servers.is_empty() { None } else {
            match self.create_instruction_file(&mcp_config_json(&options.mcp_servers)) {
                Ok(file) => Some(file),
                Err(error) => { if let Some(pair) = instruction_file.as_ref() { remove_private_pair(pair); } return Err(AdapterError::Process(format!("private MCP config unavailable: {error}"))); }
            }
        };
        if let Some(file) = mcp_config_file.as_ref() {
            c.args(["--mcp-config".into(), file.path.to_string_lossy().into_owned()]);
            c.args(mcp_allowed_tools(&options.mcp_servers));
        }
        if let Some(id) = provider_session_id {
            c.args(["--resume", id]);
        } else {
            c.args(["--session-id", assigned_id.as_str()]);
        }
        c.current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = match c.spawn() { Ok(child) => child, Err(e) => { if let Some(pair)=instruction_file.as_ref(){remove_private_pair(pair);}if let Some(pair)=mcp_config_file.as_ref(){remove_private_pair(pair);} return Err(AdapterError::Process(e.to_string())); } };
        let process_tree = ProcessTree::attach(&mut child).map_err(|e| AdapterError::Process(e.to_string()))?;
        process_tree.lower_priority();
        let Some(stdin)=child.stdin.take()else{let _=child.start_kill();if let Some(pair)=instruction_file.as_ref(){remove_private_pair(pair);}if let Some(pair)=mcp_config_file.as_ref(){remove_private_pair(pair);}return Err(AdapterError::Process("Claude stdin unavailable".into()))};
        let Some(stdout)=child.stdout.take()else{let _=child.start_kill();if let Some(pair)=instruction_file.as_ref(){remove_private_pair(pair);}if let Some(pair)=mcp_config_file.as_ref(){remove_private_pair(pair);}return Err(AdapterError::Process("Claude stdout unavailable".into()))};
        let Some(stderr)=child.stderr.take()else{let _=child.start_kill();if let Some(pair)=instruction_file.as_ref(){remove_private_pair(pair);}if let Some(pair)=mcp_config_file.as_ref(){remove_private_pair(pair);}return Err(AdapterError::Process("Claude stderr unavailable".into()))};
        let stderr_tail = Arc::new(Mutex::new(String::new()));
        let stderr_capture = tokio::spawn(capture_stderr_tail(stderr, stderr_tail.clone()));
        let conn = Arc::new(Conn {
            stdin: Mutex::new(StdinWriter::new(stdin)),
            child: Mutex::new(child),
            process_tree,
            events: events.clone(),
            provider_id: Mutex::new(Some(assigned_id)),
            active_turn: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            context_revision: AtomicU64::new(0),
            has_delivered_prompt: AtomicBool::new(provider_session_id.is_some()),
            prompt_awaiting_ack: AtomicBool::new(false),
            cancellation_requested: AtomicBool::new(false),
            permission_requests: Mutex::new(HashMap::new()),
            context_requests: Mutex::new(HashMap::new()),
            local_session_id: local_session_id.into(),
            instruction_file: instruction_file.clone(),
            mcp_config_file: mcp_config_file.clone(),
            runtime: r.clone(), cwd: cwd.clone(), launch_options: options.clone(),
            desired_instruction_sha256,
            event_sender: events.clone(),
            active_turn_id: Mutex::new(None),
            own_turn: std::sync::Mutex::new(None),
            lines: AtomicU64::new(0),
            turn_lines: AtomicU64::new(0),
            context_window: Mutex::new(ClaudeContextWindow::default()),
            stderr_tail: stderr_tail.clone(),
            unparsed_lines: std::sync::atomic::AtomicU32::new(0),
            unparsed_tail: Mutex::new(String::new()),
            api_retry_count: std::sync::atomic::AtomicU32::new(0),
            api_retry_http_status_seen: AtomicBool::new(false),
            api_retry_connection_failure: AtomicBool::new(false),
            retrying_since: std::sync::Mutex::new(None),
            limit_resets_at: std::sync::atomic::AtomicI64::new(0),
            stale: AtomicBool::new(false),
            process_gate: Mutex::new(()),
            idle_release_pending: AtomicBool::new(false),
            prompt_epoch: AtomicU64::new(0),
            background: Default::default(),
            receipts,
        });
        let reader = conn.clone();
        let idle_sessions = Arc::clone(&self.sessions);
        let idle_release = self.idle_release();
        let (resume_ready_tx, resume_ready_rx) = tokio::sync::oneshot::channel();
        let check_resume = provider_session_id.is_some();
        // Claude emits `system/init` only once a turn's input arrives, so a
        // resumed process is silent until then. A lightweight control request
        // wakes it: a live session answers within a couple of seconds, and a
        // session the provider no longer has answers with the resume-rejected
        // result instead. This keeps resume detection before the prompt
        // without ever blocking on a turn that must not be delivered yet.
        let resume_probe = format!("retinue-resume-{}", Uuid::new_v4());
        let resume_probe_read = resume_probe.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let mut resume_ready_tx = Some(resume_ready_tx);
            while let Ok(Some(line)) = lines.next_line().await {
                if let Ok(mut v) = serde_json::from_str::<Value>(&line) {
                    // Retinue's own message coming back says it was read, and nothing else.
                    if reader.receipts.as_ref().is_some_and(|receipts| receipts.lock().unwrap_or_else(|poison| poison.into_inner()).read(&v)) { continue; }
                    // A background Bash or Agent/Task call is work the process
                    // owns after the turn: never release it while idle.
                    if reader.note_background_work(&v) && !reader.active_turn.load(Ordering::SeqCst) {
                        // The last of it ended with nobody talking: this is idle now.
                        schedule_idle_release(Arc::clone(&idle_sessions), reader.clone(), idle_release);
                    }
                    if v["type"] == "system" && v["subtype"] == "background_tasks_changed" {
                        let _ = reader.events.send(AgentEvent::BackgroundTasksChanged).await;
                    }
                    // Positive evidence the provider took the prompt: the first
                    // turn-bearing stream event after the stdin write, never the
                    // long-lived process's `system/init`.
                    if matches!(v["type"].as_str(), Some("assistant" | "stream_event" | "user" | "result"))
                        && reader.prompt_awaiting_ack.swap(false, Ordering::SeqCst)
                    {
                        let _ = reader.events.send(AgentEvent::PromptAccepted).await;
                    }
                    if v["type"].as_str() == Some("control_response") {
                        if let Some(request_id) = v["response"]["request_id"].as_str().filter(|id| {
                            // The heartbeat probe (reliability item 4) rides the
                            // same free `get_context_usage` round trip as the
                            // context report; only its id differs.
                            id.starts_with("retinue-context-") || id.starts_with("retinue-heartbeat-") || id.starts_with("retinue-stop-")
                        }) {
                            if let Some(tx) = reader.context_requests.lock().await.remove(request_id) { let _ = tx.send(v.clone()); }
                            continue;
                        }
                    }
                    if v["type"].as_str() == Some("system") && v["subtype"].as_str() == Some("api_retry") {
                        record_api_retry(&reader, &v);
                    }
                    reader.lines.fetch_add(1, Ordering::SeqCst);
                    if belongs_to_a_turn(&v) { reader.turn_lines.fetch_add(1, Ordering::SeqCst); }
                    // A background task that finished, or a wake-up that is due,
                    // makes Claude answer with nobody asking. That is a turn
                    // too: it shows as working and can be stopped.
                    if begins_a_reply(&v) && !reader.active_turn.swap(true, Ordering::SeqCst) {
                        let turn_id = Uuid::new_v4().to_string();
                        *reader.own_turn.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(turn_id.clone());
                        *reader.active_turn_id.lock().await = Some(turn_id.clone());
                        reader.cancellation_requested.store(false, Ordering::SeqCst);
                        let _ = reader.events.send(AgentEvent::OwnTurnStarted { turn_id }).await;
                    }
                    if v["type"].as_str() == Some("result") && !replayed_task_notification_result(&v) && reader.ends_another_turn(&v).await {
                        hold_the_turn_open(Arc::clone(&idle_sessions), reader.clone(), idle_release).await;
                        v["type"] = json!("held_result");
                    }
                    if check_resume {
                        if resume_rejected_result(&v) {
                            if let Some(tx) = resume_ready_tx.take() {
                                let _ = tx.send(Err(AdapterError::ResumeRejected));
                            }
                        } else if v["type"].as_str() == Some("system")
                            && v["subtype"].as_str() == Some("init")
                        {
                            if let Some(tx) = resume_ready_tx.take() {
                                let _ = tx.send(Ok(()));
                            }
                        } else if v["type"].as_str() == Some("control_response")
                            && v["response"]["request_id"].as_str() == Some(resume_probe_read.as_str())
                        {
                            // A live session answers the probe at once; init is
                            // only emitted once a turn begins, so the probe is
                            // what proves a resumed process is still usable
                            // before the prompt is written.
                            if let Some(tx) = resume_ready_tx.take() {
                                let _ = tx.send(Ok(()));
                            }
                        }
                    }
                        if v["type"].as_str() == Some("result") && !replayed_task_notification_result(&v) {
                            reader.active_turn.store(false, Ordering::SeqCst);
                            // A conversation nobody is talking to releases its
                            // CLI after two minutes; the next prompt resumes it.
                            schedule_idle_release(Arc::clone(&idle_sessions), reader.clone(), idle_release);
                            if !v["is_error"].as_bool().unwrap_or(false) {
                                let mut outcomes = std::collections::BTreeMap::new();
                                let usage = &v["usage"];
                                if let Some(requested) = reader.launch_options.model.as_deref() {
                                    let echoed = v["modelUsage"].as_object().is_some_and(|m| m.contains_key(requested));
                                    outcomes.insert("model".into(), SettingOutcome { requested: Some(json!(requested)), applied: Some(echoed), evidence_kind: EvidenceKind::ProviderEcho, evidence_value: echoed.then(|| json!(requested)), reason: None });
                                }
                                if let Some(requested) = reader.launch_options.thinking.as_deref() {
                                    let thinking = usage["output_tokens_details"]["thinking_tokens"].as_u64();
                                    outcomes.insert("thinking".into(), SettingOutcome { requested: Some(json!(requested)), applied: thinking.map(|_| true), evidence_kind: EvidenceKind::UsageEffect, evidence_value: thinking.map(|n| json!(n)), reason: None });
                                }
                                outcomes.insert("instructions".into(), SettingOutcome { requested: Some(json!(reader.desired_instruction_sha256)), applied: Some(true), evidence_kind: EvidenceKind::SuccessfulTurn, evidence_value: Some(json!(reader.desired_instruction_sha256)), reason: None });
                                if !outcomes.is_empty() { let turn_id=reader.active_turn_id.lock().await.clone().unwrap_or_default();let _=reader.events.send(AgentEvent::ExecApplied{turn_id,outcomes}).await; }
                            } else {
                                let mut outcomes = std::collections::BTreeMap::new();
                                for (key,requested) in [("model",reader.launch_options.model.as_ref().map(|v|json!(v))), ("thinking",reader.launch_options.thinking.as_ref().map(|v|json!(v))), ("serviceTier",reader.launch_options.service_tier.as_ref().map(|v|json!(v))), ("instructions",Some(json!(reader.desired_instruction_sha256)))] {
                                    if let Some(requested)=requested { outcomes.insert(key.into(),SettingOutcome{requested:Some(requested),applied:None,evidence_kind:EvidenceKind::None,evidence_value:None,reason:Some("failed_turn".into())}); }
                                }
                                if !outcomes.is_empty(){let turn_id=reader.active_turn_id.lock().await.clone().unwrap_or_default();let _=reader.events.send(AgentEvent::ExecApplied{turn_id,outcomes}).await;}
                            }
                        }
                    reader.note_limit(&v);
                    if let Some(reset) = reader.limit_reset_for(&v) { v["resetsAt"] = json!(reset); }
                    if v["type"] == "result" && !replayed_task_notification_result(&v) { reader.forget_retries_and_limits(); }
                    if reader.shows_work(&v) { let _ = reader.events.send(AgentEvent::Working).await; }
                    if intercept_control_request(&reader, &v).await { continue; }
                    parse_line(
                        &reader.events,
                        &v,
                        &reader.provider_id,
                        &reader.permission_requests,
                        &reader.local_session_id,
                        &reader.active_turn_id,
                        &reader.context_window,
                    )
                    .await;
                    if v["type"].as_str() == Some("system") && v["subtype"].as_str() == Some("compact_boundary") {
                        let _ = reader.events.send(AgentEvent::ContextReset).await;
                        let _ = reader.events.send(AgentEvent::ContextChanged { reason: ContextChangeReason::Compaction, context_lost: false }).await;
                        schedule_context_usage(reader.clone()).await;
                    } else if v["type"].as_str() == Some("result") && !replayed_task_notification_result(&v) { schedule_context_usage(reader.clone()).await; }
                } else {
                    // T4 (10 December 2026): a line that is not JSON is kept,
                    // bounded, as the only evidence a CLI printed its failure
                    // as text. `diagnostic()` hands it to the timeout detail.
                    reader.unparsed_lines.fetch_add(1, Ordering::Relaxed);
                    let mut tail = reader.unparsed_tail.lock().await;
                    *tail = line.chars().take(UNPARSED_LINE_LIMIT).collect();
                }
            }
            let _ = stderr_capture.await;
            // Retinue marks a process closed before it ends it, so one that was not is a crash.
            let crashed = !reader.closed.swap(true, Ordering::AcqRel);
            cancel_context_usage(&reader).await;
            // It owned its background work, so that ended with it.
            if !reader.background_tasks().is_empty() { let _ = reader.events.send(AgentEvent::BackgroundTasksChanged).await; }
            if let Some(pair) = reader.instruction_file.as_ref() { remove_private_pair(pair); }
            if let Some(pair) = reader.mcp_config_file.as_ref() { remove_private_pair(pair); }
            if reader.active_turn.swap(false, Ordering::SeqCst) {
                let turn_id = reader.active_turn_id.lock().await.clone().unwrap_or_default();
                let texts = reader.receipts.as_ref().map(|receipts| receipts.lock().unwrap_or_else(|poison| poison.into_inner()).unread(&turn_id)).unwrap_or_default();
                if !texts.is_empty() { let _ = reader.events.send(AgentEvent::SteersUnread { turn_id, texts }).await; }
                let stderr = reader.stderr_tail.lock().await.trim().to_owned();
                let event = if reader.cancellation_requested.swap(false, Ordering::SeqCst) {
                    AgentEvent::TurnCancelled
                } else if crashed {
                    let ending = retinue_process::how_it_ended(&mut *reader.child.lock().await).await;
                    let crash = retinue_agent_core::recovery::crash_message("Claude Code", ending.as_deref());
                    AgentEvent::Error { message: if stderr.is_empty() { crash } else { format!("{crash}: {stderr}") } }
                } else {
                    AgentEvent::Error {
                        message: if stderr.is_empty() { "Claude process exited before completing the turn".into() } else { stderr },
                    }
                };
                let _ = reader.events.send(event).await;
            }
        });
        if check_resume {
            if let Err(error) = write_control(
                &conn,
                json!({"type":"control_request","request_id":resume_probe,"request":{"subtype":"get_context_usage"}}),
            )
            .await
            {
                let _ = conn.process_tree.terminate();
                let _ = conn.child.lock().await.kill().await;
                return Err(AdapterError::ResumeFailed(format!(
                    "Claude resume probe could not be sent: {error}"
                )));
            }
            match tokio::time::timeout(STARTUP_RESUME_TIMEOUT, resume_ready_rx).await {
                Ok(Ok(Ok(()))) => {}
                Ok(Ok(Err(error))) => {
                    let _ = conn.process_tree.terminate();
                    let _ = conn.child.lock().await.kill().await;
                    return Err(error);
                }
                _ => {
                    let _ = conn.process_tree.terminate();
                    let _ = conn.child.lock().await.kill().await;
                    return Err(AdapterError::ResumeFailed(
                        "Claude resume did not initialize".into(),
                    ));
                }
            }
        }
        // Claude does not always emit `system/init`. Query the initialized
        // connection directly so a new or resumed chat has context before its
        // first human prompt.
        schedule_context_usage(conn.clone()).await;
        Ok(conn)
    }
}
#[async_trait]
impl AgentAdapter for ClaudeAdapter {
    // `prompt` compares `launch_options.model` with the request (1152-1190) and
    // restarts with `--resume <provider id>` plus `--model` when it differs.
    fn model_switch(&self) -> ModelSwitch { ModelSwitch::KeepsSession }
    async fn model_catalog(&self, r: &RuntimeSpec) -> Result<ModelCatalog, AdapterError> {
        let now = Utc::now();
        let mut command = Command::new(&r.executable);
        prepare_command(&mut command);
        command.args(&r.args).args(["-p", "--output-format", "stream-json", "--input-format", "stream-json", "--verbose", "--permission-mode", "default", "--no-session-persistence"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        if let Some(cwd) = r.cwd.as_ref() { command.current_dir(cwd); }
        let result = async {
            let mut child = command.spawn().map_err(|e| AdapterError::Process(e.to_string()))?;
            let process_tree = ProcessTree::attach(&mut child).map_err(|e| AdapterError::Process(e.to_string()))?;
            let stdin = child.stdin.take().ok_or_else(|| AdapterError::Process("Claude catalog stdin unavailable".into()))?;
            let stdout = child.stdout.take().ok_or_else(|| AdapterError::Process("Claude catalog stdout unavailable".into()))?;
            let request = json!({"type":"control_request","request_id":"retinue-list-models","request":{"subtype":"list_models"}});
            let mut bytes = serde_json::to_vec(&request).map_err(|e| AdapterError::Protocol(e.to_string()))?; bytes.push(b'\n');
            let stdin = StdinWriter::new(stdin);
            stdin.write(&bytes).await.map_err(|e| AdapterError::Process(e.to_string()))?;
            let settings_request = json!({"type":"control_request","request_id":"retinue-get-settings","request":{"subtype":"get_settings"}});
            let mut settings_bytes = serde_json::to_vec(&settings_request).map_err(|e| AdapterError::Protocol(e.to_string()))?; settings_bytes.push(b'\n');
            stdin.write(&settings_bytes).await.map_err(|e| AdapterError::Process(e.to_string()))?;
            let mut lines = BufReader::new(stdout).lines();
            let mut found = None;
            let mut ultracode_model = None;
            let mut deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
            loop {
                let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
                let next = tokio::time::timeout(remaining, lines.next_line()).await;
                let line = match next {
                    Ok(Ok(Some(line))) => line,
                    // The settings reply is optional; a catalog without it still stands.
                    Ok(Ok(None)) | Err(_) if found.is_some() => break,
                    Err(_) => return Err(AdapterError::Process("Claude catalog timed out".into())),
                    Ok(Ok(None)) => break,
                    Ok(Err(e)) => return Err(AdapterError::Process(e.to_string())),
                };
                let parsed: Value = serde_json::from_str(&line).map_err(|_| AdapterError::Protocol("Claude catalog response was malformed".into()))?;
                if parsed["type"] != "control_response" { continue; }
                match parsed["response"]["request_id"].as_str() {
                    Some("retinue-get-settings") => {
                        let applied = &parsed["response"]["response"]["applied"];
                        if applied["ultracodeAvailable"] == true {
                            ultracode_model = applied["model"].as_str().or_else(|| applied["modelId"].as_str()).map(str::to_owned);
                        } else {
                            ultracode_model = Some(String::new());
                        }
                    }
                    _ if parsed["response"]["subtype"] == "success" && found.is_none() => {
                        found = Some(parsed["response"].clone());
                        // Older CLIs may not answer get_settings; do not hold the catalog for it.
                        deadline = deadline.min(tokio::time::Instant::now() + std::time::Duration::from_secs(2));
                    }
                    _ => {}
                }
                if found.is_some() && ultracode_model.is_some() { break; }
            }
            let _ = process_tree.terminate();
            let _ = child.kill().await;
            let body = found.ok_or_else(|| AdapterError::Protocol("Claude catalog response was missing".into()))?;
            let mut models = parse_model_catalog(&body["response"])?;
            offer_ultracode(&mut models, ultracode_model.as_deref().filter(|model| !model.is_empty()));
            Ok((models, models_needing_update(&body["response"])))
        }.await;
        let (models, needs_update, fallback, source, validated) = match result {
            Ok((models, needs_update)) => (models, needs_update, false, "live_query", true),
            Err(_) => (fallback_catalog(), vec![], true, "fallback", false),
        };
        Ok(ModelCatalog { needs_update, models, fetched_at: now.to_rfc3339(), expires_at: (now + Duration::seconds(60)).to_rfc3339(), fallback, source: source.into(), validated })
    }
    async fn probe(&self, r: &RuntimeSpec) -> Result<ProbeResult, AdapterError> {
        let mut c = Command::new(&r.executable);
        prepare_command(&mut c);
        c.args(&r.args)
            .arg("--help")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = c.spawn().map_err(|e| AdapterError::Process(e.to_string()))?;
        let process_tree = ProcessTree::attach(&mut child).map_err(|e| AdapterError::Process(e.to_string()))?;
        let out = tokio::time::timeout(std::time::Duration::from_secs(6), child.wait_with_output())
            .await
            .map_err(|_| { let _ = process_tree.terminate(); AdapterError::Process("Claude probe timed out".into()) })?
            .map_err(|e| AdapterError::Process(e.to_string()))?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        if text.len() < 32 * 1024 {
            text.push_str(&String::from_utf8_lossy(&out.stderr));
        }
        if !text.contains("--output-format") || !text.contains("stream-json") {
            return Err(AdapterError::Unsupported(
                "Claude Code streaming mode is unavailable".into(),
            ));
        }
        Ok(ProbeResult {
            provider: "claude".into(),
            version: None,
            protocol: "claude_stream".into(),
            authenticated: None,
            capabilities: AgentCapabilities {
                resume: true,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }
    async fn new_session(
        &self,
        r: &RuntimeSpec,
        q: NewSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError> {
        let mut launch_options=q.exec_options.clone();launch_options.instructions=None;
        let c = self
            .start(r, &q.project_path, None, events, &q.session_id, &launch_options, false, None)
            .await?;
        let id = c
            .provider_id
            .lock()
            .await
            .clone()
            .ok_or_else(|| AdapterError::Protocol("Claude session id missing".into()))?;
        self.sessions.lock().await.insert(q.session_id.clone(), c);
        Ok(SessionHandle {
            session_id: q.session_id,
            provider_session_id: id,
            capabilities: AgentCapabilities {
                resume: true,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }
    async fn resume_session(
        &self,
        r: &RuntimeSpec,
        q: ResumeSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError> {
        let mut launch_options=q.exec_options.clone();launch_options.instructions=None;
        let c = self
            .start(
                r,
                &q.project_path,
                Some(&q.provider_session_id),
                events,
                &q.session_id,
                &launch_options,
                false,
                None,
            )
            .await?;
        self.sessions.lock().await.insert(q.session_id.clone(), c);
        Ok(SessionHandle {
            session_id: q.session_id,
            provider_session_id: q.provider_session_id,
            capabilities: AgentCapabilities {
                resume: true,
                cancel: true,
                permissions: true,
                usage: true,
                files: false,
            },
        })
    }
    async fn prompt(&self, h: &SessionHandle, q: PromptRequest) -> Result<(), AdapterError> {
        let mut c = self
            .sessions
            .lock()
            .await
            .get(&h.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("Claude session not active".into()))?;
        let (desired_hash,baseline)=self.instruction_hash_context.lock().await.remove(&h.session_id).unwrap_or((None,None));
        let instruction_changed=baseline.as_ref().is_some_and(|old|Some(old)!=desired_hash.as_ref());
        let has_delivered_prompt = c.has_delivered_prompt.load(Ordering::SeqCst);
        let mut changed_fields = Vec::new();
        if c.launch_options.approval_mode != q.exec_options.approval_mode { changed_fields.push("approvalMode"); }
        if c.launch_options.model != q.exec_options.model { changed_fields.push("model"); }
        if c.launch_options.thinking != q.exec_options.thinking { changed_fields.push("thinking"); }
        if c.launch_options.service_tier != q.exec_options.service_tier { changed_fields.push("serviceTier"); }
        if c.launch_options.plan_mode != q.exec_options.plan_mode { changed_fields.push("planMode"); }
        if c.launch_options.mcp_servers != q.exec_options.mcp_servers { changed_fields.push("mcpServers"); }
        if c.launch_options.instructions != q.exec_options.instructions { changed_fields.push("instructions"); }
        if c.launch_options.env != q.exec_options.env { changed_fields.push("customEnv"); }
        if instruction_changed { changed_fields.push("instruction hash"); }
        // A connection marked stale (a wedged process, or the machine slept)
        // restarts here even when no option changed, resuming the conversation.
        if c.stale.swap(false, Ordering::SeqCst) && changed_fields.is_empty() { changed_fields.push("provider process"); }
        let options_changed = !changed_fields.is_empty();
        // Hold the process gate from the liveness check through the write: an
        // idle release waking at this moment must not close the CLI under the
        // prompt. The guard belongs to this connection (a restart installs a new
        // one, whose own first result schedules its release later).
        let gate_owner = c.clone();
        let _process_gate = gate_owner.process_gate.lock().await;
        // T3 (10 December 2026): a Claude process that died between turns (a
        // crash, an OOM kill, a dead pipe) is replaced before the prompt, in the
        // shape Codex and the ACP adapters already use inside `prompt`. Writing
        // into the dead pipe failed every later turn and kept the dead handle
        // installed until the app restarted.
        let process_exited = c.closed.load(Ordering::SeqCst) || {
            let mut child = c.child.lock().await;
            matches!(child.try_wait(), Ok(Some(_)))
        };
        if options_changed || process_exited {
            let runtime = c.runtime.clone(); let cwd = c.cwd.clone(); let events = c.event_sender.clone();
            let provider_id = if has_delivered_prompt {
                Some(c.provider_id.lock().await.clone().ok_or_else(|| AdapterError::Unsupported("Claude resume identity is unavailable for changed execution options".into()))?)
            } else {
                None
            };
            c.closed.store(true, Ordering::Release);
            cancel_context_usage(&c).await;
            let _ = c.process_tree.terminate();
            let _ = c.child.lock().await.kill().await;
            let snapshot_changed = has_delivered_prompt && instruction_changed;
            let started = self.start(&runtime, &cwd, provider_id.as_deref(), events.clone(), &h.session_id, &q.exec_options, snapshot_changed, desired_hash.clone()).await;
            // A process that died keeps its provider session; when the provider no
            // longer has it, the prompt continues on a fresh session exactly as
            // Codex's `resume_after_crash` does. A changed option keeps its old
            // refusal, so that outcome stays what the window was told to expect.
            let restarted = match started {
                Err(AdapterError::ResumeRejected | AdapterError::ResumeFailed(_)) if process_exited && !options_changed => {
                    self.start(&runtime, &cwd, None, events, &h.session_id, &q.exec_options, true, desired_hash.clone()).await
                }
                other => other,
            };
            c = restarted.map_err(|error| {
                if process_exited && !options_changed {
                    AdapterError::Process(format!("Claude process had stopped and could not be restarted: {error}"))
                } else {
                    let action = if has_delivered_prompt { "resume" } else { "start a fresh session" };
                    AdapterError::Unsupported(format!("Claude could not {action} after changing {}: {error}", changed_fields.join(", ")))
                }
            })?;
            self.sessions.lock().await.insert(h.session_id.clone(), c.clone());
        }
        let content = prompt_content(&q.text, &q.attachments)?;
        let mut bytes =
            serde_json::to_vec(&c.under_an_id(json!({"type":"user","message":{"role":"user","content":content}}), None))
                .map_err(|e| AdapterError::Protocol(e.to_string()))?;
        bytes.push(b'\n');
        c.cancellation_requested.store(false, Ordering::SeqCst);
        c.context_window.lock().await.used = None;
        *c.active_turn_id.lock().await = Some(q.turn_id.clone());
        c.context_revision.fetch_add(1, Ordering::AcqRel);
        c.prompt_epoch.fetch_add(1, Ordering::AcqRel);
        c.forget_retries_and_limits();
        c.active_turn.store(true, Ordering::SeqCst);
        if let Err(error) = c.stdin.lock().await.write(&bytes).await {
            c.active_turn.store(false, Ordering::SeqCst);
            let stderr = c.stderr_tail.lock().await.trim().to_owned();
            return Err(AdapterError::Process(if stderr.is_empty() {
                error.to_string()
            } else {
                stderr
            }));
        }
        c.has_delivered_prompt.store(true, Ordering::SeqCst);
        c.prompt_awaiting_ack.store(true, Ordering::SeqCst);
        Ok(())
    }
    /// Steering is one more documented stream-json user message on the live
    /// process. `priority: "next"` (the default when the field is omitted) means
    /// Claude reads the message in the same turn as soon as the tool calls it is
    /// running finish, and the turn is never stopped; `"now"` would interrupt
    /// the turn and `"later"` would wait for a new one. If the turn ends first
    /// the message would start a turn nobody asked for, so a turn that is over,
    /// or a turn id that is not the running one, is answered `Stale` and nothing
    /// is written (Agent SDK reference, `SDKUserMessage.priority`,
    /// https://docs.claude.com/en/api/agent-sdk/typescript).
    async fn steer(&self, h: &SessionHandle, q: SteerRequest) -> Result<SteerOutcome, AdapterError> {
        if q.text.trim().is_empty() {
            return Err(AdapterError::Unsupported("Steering text is empty".into()));
        }
        let c = self
            .sessions
            .lock()
            .await
            .get(&h.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("Claude session is not active".into()))?;
        let running = c.active_turn.load(Ordering::SeqCst);
        let current_turn = c.active_turn_id.lock().await.clone();
        if !running || current_turn.as_deref() != Some(q.turn_id.as_str()) {
            return Ok(SteerOutcome::Stale);
        }
        let mut bytes = serde_json::to_vec(&c.under_an_id(json!({
            "type": "user",
            "message": {"role": "user", "content": q.text},
            "parent_tool_use_id": null,
            "priority": "next",
        }), Some((&q.turn_id, &q.text))))
        .map_err(|e| AdapterError::Protocol(e.to_string()))?;
        bytes.push(b'\n');
        c.stdin
            .lock()
            .await
            .write(&bytes)
            .await
            .map_err(|e| AdapterError::Process(format!("writing Claude steering message: {e}")))?;
        Ok(SteerOutcome::Accepted)
    }
    async fn set_instruction_hash_context(&self,session_id:&str,desired:Option<String>,baseline:Option<String>){self.instruction_hash_context.lock().await.insert(session_id.into(),(desired,baseline));}
    async fn preflight_exec_options(&self,options:&ExecOptions)->Result<(),AdapterError>{
        if let Some(text)=options.instructions.as_deref().filter(|s|!s.is_empty()) { let pair=self.create_instruction_file(text).map_err(|_|AdapterError::Unsupported("The requested instructions are unavailable because secure private storage could not be established.".into()))?;remove_private_pair(&pair); }
        Ok(())
    }
    async fn diagnostic(&self, session_id: &str) -> Option<AgentDiagnostic> {
        let conn = self.sessions.lock().await.get(session_id).cloned()?;
        let process_running = {
            let mut child = conn.child.lock().await;
            match child.try_wait() {
                Ok(Some(_)) => Some(false),
                Ok(None) => Some(true),
                Err(_) => None,
            }
        };
        let stderr_tail = conn.stderr_tail.lock().await.clone();
        let unparsed_lines = conn.unparsed_lines.load(Ordering::Relaxed);
        let unparsed_tail = conn.unparsed_tail.lock().await.clone();
        Some(AgentDiagnostic {
            process_running,
            stderr_tail: (!stderr_tail.trim().is_empty()).then_some(stderr_tail),
            unparsed_lines,
            unparsed_tail: (!unparsed_tail.trim().is_empty()).then_some(unparsed_tail),
            api_retry_count: match conn.api_retry_count.load(Ordering::Relaxed) {
                0 => None,
                retries => Some(retries),
            },
            api_retry_http_status_seen: conn.api_retry_http_status_seen.load(Ordering::Relaxed),
            api_retry_connection_failure: conn.api_retry_connection_failure.load(Ordering::Relaxed),
        })
    }
    async fn liveness(&self, session_id: &str) -> Liveness {
        let Some(conn) = self.sessions.lock().await.get(session_id).cloned() else { return Liveness::Unknown };
        if conn.closed.load(Ordering::Acquire) { return Liveness::Dead; }
        if matches!(conn.child.lock().await.try_wait(), Ok(Some(_))) { return Liveness::Dead; }
        let request_id = format!("retinue-heartbeat-{}", Uuid::new_v4());
        let (tx, rx) = tokio::sync::oneshot::channel();
        conn.context_requests.lock().await.insert(request_id.clone(), tx);
        // `get_context_usage` is answered from the CLI's own session state; it
        // never reaches the model, so a probe costs no provider tokens.
        if write_control(&conn, json!({"type":"control_request","request_id":request_id,"request":{"subtype":"get_context_usage"}})).await.is_err() {
            conn.context_requests.lock().await.remove(&request_id);
            return Liveness::Dead;
        }
        match tokio::time::timeout(LIVENESS_PROBE_LIMIT, rx).await {
            Ok(Ok(_)) => Liveness::Alive,
            Ok(Err(_)) => {
                conn.context_requests.lock().await.remove(&request_id);
                Liveness::Dead
            }
            Err(_) => {
                conn.context_requests.lock().await.remove(&request_id);
                Liveness::Unresponsive
            }
        }
    }
    async fn holds_background_work(&self, session_id: &str) -> bool {
        let conn = self.sessions.lock().await.get(session_id).cloned();
        conn.is_some_and(|conn| !conn.closed.load(Ordering::Acquire) && conn.holds_background_work())
    }
    async fn background_tasks(&self, session_id: &str) -> Option<Vec<BackgroundTask>> {
        let conn = self.sessions.lock().await.get(session_id).cloned();
        Some(conn.filter(|conn| !conn.closed.load(Ordering::Acquire)).map(|conn| conn.background_tasks()).unwrap_or_default())
    }
    /// `stop_task` of the Agent SDK (`Query.stopTask`). The list itself changes only when
    /// the CLI reports it, so a stop it accepted and did not carry out stays visible.
    async fn stop_background_task(&self, session_id: &str, task_id: &str) -> Result<(), AdapterError> {
        let conn = self.sessions.lock().await.get(session_id).cloned().ok_or_else(|| AdapterError::Process("Claude session is not active".into()))?;
        let request_id = format!("retinue-stop-{}", Uuid::new_v4());
        let (tx, rx) = tokio::sync::oneshot::channel();
        conn.context_requests.lock().await.insert(request_id.clone(), tx);
        let sent = write_control(&conn, json!({"type":"control_request","request_id":request_id,"request":{"subtype":"stop_task","task_id":task_id}})).await;
        let answer = match sent {
            Ok(()) => tokio::time::timeout(STOP_TASK_LIMIT, rx).await.ok().and_then(Result::ok),
            Err(error) => { conn.context_requests.lock().await.remove(&request_id); return Err(error); }
        };
        conn.context_requests.lock().await.remove(&request_id);
        match answer {
            Some(answer) if answer["response"]["subtype"] == "success" => Ok(()),
            Some(_) => Err(AdapterError::Process("Claude Code did not stop it".into())),
            None => Err(AdapterError::Process("Claude Code did not say whether it stopped".into())),
        }
    }
    async fn process_id(&self, session_id: &str) -> Option<u32> {
        // Lane 7 (preview): the child this conversation's Claude Code runs in.
        let conn = self.sessions.lock().await.get(session_id).cloned()?;
        let mut child = conn.child.lock().await;
        match child.try_wait() {
            Ok(Some(_)) => None,
            _ => child.id(),
        }
    }
    /// Claude runs one process per conversation, so a stale mark only makes the
    /// next prompt restart it with `--resume`; nothing else is shared.
    async fn mark_stale(&self, session_id: &str) {
        if let Some(c) = self.sessions.lock().await.get(session_id) { c.stale.store(true, Ordering::Release); }
    }
    async fn cancel(&self, h: &SessionHandle) -> Result<(), AdapterError> {
        let c = self
            .sessions
            .lock()
            .await
            .get(&h.session_id)
            .cloned()
            .ok_or_else(|| AdapterError::Process("Claude session not active".into()))?;
        c.cancellation_requested.store(true, Ordering::SeqCst);
        let _ = c.process_tree.kill_tree().await;
        let result = c.child.lock().await.kill().await;
        result.map_err(|e| AdapterError::Process(e.to_string()))
    }
    async fn reply_permission(&self, id: &str, choice: &str) -> Result<(), AdapterError> {
        let all = self
            .sessions
            .lock()
            .await
            .values()
            .cloned()
            .collect::<Vec<_>>();
        for c in all {
            let request = c.permission_requests.lock().await.get(id).cloned();
            if let Some((original_id, input)) = request {
                let wire = control_response(original_id, input, choice)?;
                let mut bytes =
                    serde_json::to_vec(&wire).map_err(|e| AdapterError::Protocol(e.to_string()))?;
                bytes.push(b'\n');
                c.stdin.lock().await.write(&bytes).await.map_err(|e| {
                    AdapterError::Process(format!("writing Claude permission reply: {e}"))
                })?;
                c.permission_requests.lock().await.remove(id);
                return Ok(());
            }
        }
        Err(AdapterError::RequestGone(
            "Claude permission request is unknown or already answered".into(),
        ))
    }
    async fn answer_question(&self, id: &str, answers: Option<std::collections::BTreeMap<String, Vec<String>>>) -> Result<(), AdapterError> {
        let all = self.sessions.lock().await.values().cloned().collect::<Vec<_>>();
        for c in all {
            let request = c.permission_requests.lock().await.get(id).cloned();
            if let Some((original_id, input)) = request {
                let response = match answers {
                    Some(answers) => json!({"behavior":"allow","updatedInput":{"questions":input["questions"],"answers":claude_answers(&answers)}}),
                    None => json!({"behavior":"deny","message":"The user dismissed the question. Continue with your best judgement or ask in plain text."}),
                };
                write_control(&c, json!({"type":"control_response","response":{"subtype":"success","request_id":original_id,"response":response}})).await?;
                c.permission_requests.lock().await.remove(id);
                return Ok(());
            }
        }
        Err(AdapterError::RequestGone("Claude question is unknown or already answered".into()))
    }
    async fn close_session(&self, h: &SessionHandle) -> Result<(), AdapterError> {
        if let Some(c) = self.sessions.lock().await.remove(&h.session_id) {
            c.closed.store(true, Ordering::Release);
            cancel_context_usage(&c).await;
            c.stdin.lock().await.close(&mut *c.child.lock().await, &c.process_tree).await;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// 13 December 2026 (ADE watch item 3, Monocode #532 and #1301).
    #[test]
    fn background_work_is_counted_until_the_cli_says_it_is_over() {
        let call = |name: &str, input: Value| json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":name,"input":input}]}});
        let roster = |tasks: Value| json!({"type":"system","subtype":"background_tasks_changed","tasks":tasks});
        let after = |lines: &[Value]| { let mut work = BackgroundWork::default(); for line in lines { work.note(line); } work.owed() };
        assert!(!after(&[call("Bash", json!({"command":"ls"}))]));
        for (name, input) in [("Bash", json!({"run_in_background":true})), ("Monitor", json!({})), ("ScheduleWakeup", json!({"delaySeconds":1200})), ("CronCreate", json!({"cron":"*/5 * * * *"}))] {
            assert!(after(&[call(name, input)]), "{name}");
        }
        assert!(!after(&[call("CronCreate", json!({})), call("CronDelete", json!({}))]));
        let server = call("Bash", json!({"run_in_background":true}));
        assert!(after(&[server.clone(), roster(json!([{"task_id":"b1"}]))]));
        assert!(!after(&[server, roster(json!([{"task_id":"b1"}])), roster(json!([]))]), "the CLI's own list ends it");
        assert!(after(&[call("ScheduleWakeup", json!({"delaySeconds":60})), roster(json!([]))]), "a wake-up is not in that list");
    }

    #[test]
    fn a_replayed_task_notification_result_ends_no_turn() {
        let replayed = json!({"type":"result","subtype":"success","is_error":false,"num_turns":0,"origin":{"kind":"task-notification"},"result":"","usage":{"input_tokens":999,"output_tokens":999}});
        assert!(replayed_task_notification_result(&replayed), "the replayed notification's empty result");
        assert!(!replayed_task_notification_result(&json!({"type":"result","num_turns":1,"origin":{"kind":"task-notification"}})),
            "a background task that really finishes starts a turn of its own");
        assert!(!replayed_task_notification_result(&json!({"type":"result","num_turns":0,"origin":{"kind":"user"}})),
            "an ordinary empty result still ends the turn");
        assert!(!replayed_task_notification_result(&json!({"type":"result","num_turns":0})));
    }

    #[tokio::test]
    async fn activity_titles_include_the_tool_target() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let id = Mutex::new(None);
        let permissions = Mutex::new(HashMap::new());
        let active = Mutex::new(Some("turn".to_owned()));
        let context = Mutex::new(ClaudeContextWindow::default());
        for (name, input, expected) in [
            ("Bash", json!({"command":"cargo test\necho complete"}), "Ran cargo test"),
            ("Glob", json!({"pattern":"*.ts"}), "Searched *.ts"),
            ("Grep", json!({"pattern":"TODO","path":"src"}), "Searched TODO in src"),
            ("Read", json!({"file_path":"README.md"}), "Read README.md"),
            ("Edit", json!({"file_path":"README.md"}), "Edited README.md"),
        ] {
            parse_line(&tx, &json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":name,"id":"tool","input":input}]}}), &id, &permissions, "session", &active, &context).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { title, raw, .. }) if title == expected && raw["input"] == input), "{name}");
        }
    }
    #[tokio::test]
    async fn the_todo_tool_emits_the_task_list_and_marks_its_row() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let id = Mutex::new(None);
        let permissions = Mutex::new(HashMap::new());
        let active = Mutex::new(Some("turn".to_owned()));
        let context = Mutex::new(ClaudeContextWindow::default());
        let line = json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"TodoWrite","id":"todo-1","input":{"todos":[
            {"content":"Read the failing test","status":"completed","activeForm":"Reading the failing test"},
            {"content":"Fix the parser","status":"in_progress","activeForm":"Fixing the parser"},
            {"content":"Run the suite","status":"pending","activeForm":"Running the suite"}
        ]}}]}});
        parse_line(&tx, &line, &id, &permissions, "session", &active, &context).await;
        match rx.recv().await {
            Some(AgentEvent::PlanUpdated { items }) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[1].text, "Fix the parser");
                assert_eq!(items[1].status, PlanItemStatus::InProgress);
                assert_eq!(items[2].status, PlanItemStatus::Pending);
            }
            _ => panic!("the task list comes before the tool row"),
        }
        assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, title, .. }) if kind == "plan" && title == "Updated the task list"));
        // A tool that is not the to-do tool stays an ordinary row with its own kind.
        let read = json!({"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","id":"read-1","input":{"file_path":"a.txt"}}]}});
        parse_line(&tx, &read, &id, &permissions, "session", &active, &context).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::ToolStarted { kind, title, .. }) if kind == "Read" && title == "Read a.txt"));
    }

    #[test]
    fn only_the_team_server_is_pre_approved_so_a_computer_tool_asks() {
        let spec = |name: &str| retinue_agent_core::McpServerSpec { name: name.into(), command: std::path::PathBuf::from("retinued.exe"), args: Vec::new(), env: Default::default() };
        assert_eq!(mcp_allowed_tools(&[]), Vec::<String>::new(), "no server, no flag");
        assert_eq!(mcp_allowed_tools(&[spec("retinue")]), vec!["--allowedTools".to_owned(), "mcp__retinue".to_owned()]);
        // The linked computer can run commands: it is never on the allow list, so
        // Claude's own permission request reaches the conversation's approval card.
        assert_eq!(mcp_allowed_tools(&[spec("vps-computer")]), Vec::<String>::new());
        assert_eq!(mcp_allowed_tools(&[spec("vps-computer"), spec("retinue")]), vec!["--allowedTools".to_owned(), "mcp__retinue".to_owned()]);
    }
    #[test] fn accept_edits_launches_like_ask(){let ask=permission_args(retinue_agent_core::ApprovalMode::Ask);let accept=permission_args(retinue_agent_core::ApprovalMode::AcceptEdits);assert_eq!(accept,ask);assert!(!accept.contains(&"bypassPermissions"));assert!(!accept.contains(&"--allow-dangerously-skip-permissions"));assert_eq!(retinue_agent_core::ApprovalMode::AcceptEdits.as_str(),"accept_edits");}
    #[test] fn permission_modes_have_typed_launch_flags_only_for_bypass(){let bypass=permission_args(retinue_agent_core::ApprovalMode::Bypass);assert!(bypass.contains(&"bypassPermissions"));assert!(bypass.contains(&"--allow-dangerously-skip-permissions"));assert!(!bypass.contains(&"--permission-prompt-tool"));for mode in [retinue_agent_core::ApprovalMode::Ask,retinue_agent_core::ApprovalMode::Auto]{let args=permission_args(mode);assert!(args.contains(&"--permission-mode"));assert!(args.contains(&"default"));assert!(!args.contains(&"bypassPermissions"));assert!(!args.contains(&"--permission-prompt-tool"));}}
    #[test]
    fn control_request_parser_preserves_wire_id_and_input() {
        let v = json!({"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo test"}}});
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let requests = Mutex::new(HashMap::new());
        let provider_id = Mutex::new(None);
        let active_turn = Mutex::new(None);
        let context_window = Mutex::new(ClaudeContextWindow::default());
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            parse_line(&tx, &v, &provider_id, &requests, "local-session", &active_turn, &context_window).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::PermissionRequested { provider_request_id, choices, .. }) if provider_request_id == "local-session:r-1" && choices == vec!["allow", "deny"]));
            let stored = requests.lock().await.get("local-session:r-1").cloned().unwrap();
            assert_eq!(stored.0, json!("r-1"));
            assert_eq!(stored.1, json!({"command":"echo test"}));
            let allow = control_response(stored.0, stored.1, "allow").unwrap();
            assert_eq!(allow["response"]["request_id"], "r-1");
            assert_eq!(allow["response"]["response"]["behavior"], "allow");
            assert_eq!(allow["response"]["response"]["updatedInput"]["command"], "echo test");
        });
    }

    #[test]
    fn claude_catalog_fixture_and_typed_argument_order_are_normalized() {
        let rows=parse_model_catalog(&json!({"models":[{"value":"claude-sonnet-5-5","displayName":"Sonnet","providerId":"anthropic","supportedEffortLevels":["low","high"],"defaultEffort":"high"}]})).unwrap();
        assert_eq!(rows[0].id,"claude-sonnet-5-5");assert_eq!(rows[0].supported_thinking,vec!["low","high"]);assert!(rows[0].host_dependent);
        let options=ExecOptions{model:Some("claude-sonnet-5-5".into()),thinking:Some("low".into()),instructions:Some("sentinel only".into()),..ExecOptions::default()};
        assert_eq!(typed_args(&options,Some(std::path::Path::new("C:\\private\\instruction.txt")),true),vec!["--model","claude-sonnet-5-5","--effort","low","--append-system-prompt-file","C:\\private\\instruction.txt","--system-prompt-snapshot","off"]);
        assert!(!typed_args(&options,None,false).iter().any(|v|v=="--system-prompt"));
    }

    #[test]
    fn fast_mode_comes_from_the_catalog_and_is_applied_through_settings() {
        let rows=parse_model_catalog(&json!({"models":[{"value":"opus","displayName":"Opus","supportsFastMode":true},{"value":"haiku","displayName":"Haiku"}]})).unwrap();
        assert_eq!(rows[0].service_tiers,vec![ServiceTier{id:"fast".into(),name:"Fast".into()}]);
        assert!(rows[1].service_tiers.is_empty());
        let fast=ExecOptions{model:Some("opus".into()),service_tier:Some("fast".into()),..ExecOptions::default()};
        assert_eq!(typed_args(&fast,None,false),vec!["--model","opus","--settings",r#"{"fastMode":true}"#]);
        assert!(!typed_args(&ExecOptions::default(),None,false).iter().any(|v|v=="--settings"));
    }

    #[test]
    fn ultracode_uses_workflow_probe_plus_each_models_reported_xhigh_capability() {
        let mut rows=parse_model_catalog(&json!({"models":[{"value":"opus","displayName":"Opus","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"sonnet","displayName":"Sonnet","supportedEffortLevels":["low","medium","high","xhigh","max"]},{"value":"haiku","displayName":"Haiku","supportedEffortLevels":["low","high","max"]}]})).unwrap();
        offer_ultracode(&mut rows,None);
        assert!(!rows[0].supported_thinking.iter().any(|l|l=="ultracode"));
        offer_ultracode(&mut rows,Some("sonnet"));
        offer_ultracode(&mut rows,Some("opus"));
        assert_eq!(rows[0].supported_thinking,vec!["low","medium","high","xhigh","max","ultracode"]);
        assert_eq!(rows[1].supported_thinking,vec!["low","medium","high","xhigh","max","ultracode"]);
        assert_eq!(rows[2].supported_thinking,vec!["low","high","max"]);
        let ultra=ExecOptions{model:Some("opus".into()),thinking:Some("ultracode".into()),enable_workflows:true,..ExecOptions::default()};
        assert_eq!(typed_args(&ultra,None,false),vec!["--model","opus","--effort","xhigh","--settings",r#"{"ultracode":true,"enableWorkflows":true}"#]);
        let both=ExecOptions{thinking:Some("ultracode".into()),service_tier:Some("fast".into()),enable_workflows:true,..ExecOptions::default()};
        assert_eq!(typed_args(&both,None,false),vec!["--effort","xhigh","--settings",r#"{"fastMode":true,"ultracode":true,"enableWorkflows":true}"#]);
        let standard_max=ExecOptions{thinking:Some("max".into()),..ExecOptions::default()};
        assert_eq!(typed_args(&standard_max,None,false),vec!["--effort","max"]);
        let sonnet_ultra=ExecOptions{model:Some("claude-sonnet-5-5".into()),thinking:Some("ultracode".into()),enable_workflows:true,..ExecOptions::default()};
        assert_eq!(typed_args(&sonnet_ultra,None,false),vec!["--model","claude-sonnet-5-5","--effort","xhigh","--settings",r#"{"ultracode":true,"enableWorkflows":true}"#]);
    }

    #[test]
    fn dynamic_workflows_is_explicit_and_session_local() {
        let off=typed_args(&ExecOptions::default(),None,false);
        assert!(off.is_empty());
        let on=ExecOptions{enable_workflows:true,..ExecOptions::default()};
        assert_eq!(typed_args(&on,None,false),vec!["--settings",r#"{"enableWorkflows":true}"#]);
    }

    #[test]
    fn claude_default_alias_deduplicates_to_concrete_full_capability_entry() {
        let rows = parse_model_catalog(&json!({"default":"claude-opus-5-5","models":[
            {"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","isDefault":true,"supportedEffortLevels":["low","high","xhigh"]},
            {"value":"claude-opus-5-5","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","medium","high","max"],"contextWindow":1000000},
            {"value":"claude-sonnet-5-5","resolvedModel":"claude-sonnet-5-5","displayName":"Sonnet 5.5","supportedEffortLevels":["low","medium","high","xhigh","max"]}
        ]})).unwrap();
        assert_eq!(rows.len(), 2);
        let opus = rows.iter().find(|model| model.id == "claude-opus-5-5").unwrap();
        assert_eq!(opus.display_name, "Opus 5.5");
        assert_eq!(opus.supported_thinking, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(opus.is_default, Some(true));
        assert_eq!(opus.context_window, Some(1_000_000));
        let reversed = parse_model_catalog(&json!({"models":[
            {"value":"claude-opus-5-5","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","supportedEffortLevels":["low","medium","high","max"],"contextWindow":1000000},
            {"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)","isDefault":true,"supportedEffortLevels":["low","high","xhigh"]}
        ]})).unwrap();
        let reversed_opus = reversed.iter().find(|model| model.id == "claude-opus-5-5").unwrap();
        assert_eq!(reversed_opus.supported_thinking, opus.supported_thinking);
        assert_eq!(reversed_opus.display_name, "Opus 5.5");
    }

    #[test]
    fn image_prompts_use_base64_content_blocks_and_plain_prompts_stay_strings() {
        assert_eq!(prompt_content("hello",&[]).unwrap(),json!("hello"));
        let path=std::env::temp_dir().join(format!("retinue-claude-image-{}.png",Uuid::new_v4()));
        std::fs::write(&path,b"Man").unwrap();
        let attachment=retinue_agent_core::PromptAttachment{path:path.clone(),name:"shot.png".into(),media_type:"image/png".into()};
        assert_eq!(prompt_content("look",std::slice::from_ref(&attachment)).unwrap(),json!([{"type":"image","source":{"type":"base64","media_type":"image/png","data":"TWFu"}},{"type":"text","text":"look"}]));
        assert_eq!(prompt_content("",std::slice::from_ref(&attachment)).unwrap().as_array().unwrap().len(),1);
        assert_eq!(base64_encode(b"Ma"),"TWE=");
        assert_eq!(base64_encode(b"M"),"TQ==");
        let _=std::fs::remove_file(&path);
        assert!(matches!(prompt_content("x",&[attachment]),Err(AdapterError::Unsupported(_))));
    }

    /// The reply Claude Code 2.1.348 gave on 22 December 2026, the day after 5.6.
    #[test]
    fn models_this_claude_code_is_too_old_for_are_named_and_never_offered() {
        let reply = json!({"models":[
            {"value":"opus","resolvedModel":"claude-opus-5-5","displayName":"Opus 5.5","description":"For complex work and everyday tasks"},
            {"value":"claude-opus-5-6","resolvedModel":"claude-opus-5-6","displayName":"Opus 5.6","disabled":true,"description":"Not supported in this version of Claude Code"},
            {"value":"claude-sonnet-5-6","resolvedModel":"claude-sonnet-5-6","displayName":"Sonnet 5.6","disabled":true,"description":"Not supported in this version of Claude Code"},
            {"value":"claude-fable-5","displayName":"Fable 5","disabled":true,"description":"Turned off by your organization"}
        ]});
        assert_eq!(models_needing_update(&reply), ["Opus 5.6", "Sonnet 5.6"]);
        let offered = parse_model_catalog(&reply).unwrap();
        assert_eq!(offered.iter().map(|model| model.id.as_str()).collect::<Vec<_>>(), ["claude-opus-5-5"]);
        assert!(models_needing_update(&json!({"models":[{"value":"opus"}]})).is_empty());
    }

    #[test]
    fn catalog_skips_disabled_models_and_marks_default_without_rewriting_names() {
        let rows = parse_model_catalog(&json!({
            "resolvedModel": "model-current",
            "default": "model-default",
            "models": [
                {"value":"model-disabled","disabled":true},
                {"value":"model-current","displayName":"Current"},
                {"value":"model-default","displayName":"Sonnet"}
            ]
        })).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].display_name, "Current");
        assert_eq!(rows[0].is_default, Some(false));
        assert_eq!(rows[1].display_name, "Sonnet");
        assert_eq!(rows[1].is_default, Some(true));
        assert!(!rows.iter().any(|model| model.id == "model-disabled"));
    }

    #[test]
    fn prompt_too_long_is_a_typed_context_event() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let provider_id = Mutex::new(None);
        let requests = Mutex::new(HashMap::new());
        let active_turn = Mutex::new(Some("turn-context".to_owned()));
        let context_window = Mutex::new(ClaudeContextWindow::default());
        let message = json!({
            "type": "result",
            "is_error": true,
            "terminal_reason": "prompt_too_long",
            "result": "Prompt rejected"
        });
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            parse_line(&tx, &message, &provider_id, &requests, "session", &active_turn, &context_window).await;
            assert!(matches!(rx.recv().await, Some(AgentEvent::ContextExhausted)));
            for text in ["Prompt is too long", "API Error: Autocompact is thrashing: the context refilled to the limit"] {
                let message = json!({"type":"result","is_error":true,"result":text});
                parse_line(&tx, &message, &provider_id, &requests, "session", &active_turn, &context_window).await;
                assert!(matches!(rx.recv().await, Some(AgentEvent::ContextExhausted)), "{text}");
            }
            assert!(rx.try_recv().is_err());
        });
    }

    #[test]
    fn claude_result_http_status_maps_to_a_recovery_hint_and_free_text_does_not() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            for (status, expected) in [
                (401u64, Some(RecoveryHintKind::AuthRequired)),
                (403, None),
                (429, Some(RecoveryHintKind::RateLimited)),
                (500, Some(RecoveryHintKind::Overloaded)),
            ] {
                let (tx, mut rx) = tokio::sync::mpsc::channel(8);
                let provider_id = Mutex::new(None);
                let requests = Mutex::new(HashMap::new());
                let active = Mutex::new(Some("turn-hint".to_owned()));
                let context_window = Mutex::new(ClaudeContextWindow::default());
                parse_line(&tx, &json!({"type":"result","is_error":true,"api_error_status":status,"result":"provider error"}), &provider_id, &requests, "s", &active, &context_window).await;
                let mut saw = None;
                loop {
                    match rx.recv().await {
                        Some(AgentEvent::RecoveryHint { kind, retry_after_secs }) => { assert_eq!(retry_after_secs, None); saw = Some(kind); }
                        Some(AgentEvent::Error { .. }) => break,
                        Some(_) => {}
                        None => panic!("event channel closed before the terminal error"),
                    }
                }
                assert_eq!(saw, expected, "api_error_status {status}");
            }
            // A specific terminal usage-limit phrase is also recovery evidence.
            let (tx, mut rx) = tokio::sync::mpsc::channel(8);
            let provider_id = Mutex::new(None);
            let requests = Mutex::new(HashMap::new());
            let active = Mutex::new(Some("turn-hint".to_owned()));
            let context_window = Mutex::new(ClaudeContextWindow::default());
            parse_line(&tx, &json!({"type":"result","is_error":true,"errors":["429 rate limit exceeded"]}), &provider_id, &requests, "s", &active, &context_window).await;
            let mut saw = None;
            loop {
                match rx.recv().await {
                    Some(AgentEvent::RecoveryHint { kind, .. }) => saw = Some(kind),
                    Some(AgentEvent::Error { .. }) => break,
                    Some(_) => {}
                    None => panic!("event channel closed before the terminal error"),
                }
            }
            assert_eq!(saw, Some(RecoveryHintKind::RateLimited));
        });
    }

    #[test]
    fn instruction_file_is_create_new_private_and_removable() {
        let dir=std::env::temp_dir().join(format!("retinue-fake-private-{}",Uuid::new_v4()));
        let file=match write_private_instruction_file_at(&dir,"private sentinel",None) { Ok(file)=>file, Err(error)=>{assert_eq!(error.kind(),std::io::ErrorKind::PermissionDenied);assert_eq!(std::fs::read_dir(&dir).unwrap().count(),0);std::fs::remove_dir_all(&dir).unwrap();return;} };
        assert_eq!(std::fs::read_to_string(&file.path).unwrap(),"private sentinel");assert!(file.lock_path.exists());
        let replacement=write_private_instruction_file_at(&dir,"replacement",None).unwrap();assert_ne!(replacement.path,file.path);
        remove_private_pair(&file);remove_private_pair(&replacement);std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cleanup_removes_only_old_owned_pairs_with_dead_pid(){
        let dir=std::env::temp_dir().join(format!("retinue-cleanup-{}",Uuid::new_v4()));std::fs::create_dir_all(&dir).unwrap();let stale=PrivateInstructionFile{path:dir.join("instruction-stale.txt"),lock_path:dir.join("instruction-stale.lock")};let live=PrivateInstructionFile{path:dir.join("instruction-live.txt"),lock_path:dir.join("instruction-live.lock")};let other=dir.join("other.txt");std::fs::write(&stale.path,"stale").unwrap();std::fs::write(&live.path,"live").unwrap();std::fs::write(&other,"untouched").unwrap();
        let dead=[u32::MAX,u32::MAX-1,4,3,2,1].into_iter().find(|pid|!process_is_live(*pid)).unwrap_or(u32::MAX);std::fs::write(&stale.lock_path,dead.to_string()).unwrap();std::fs::write(&live.lock_path,std::process::id().to_string()).unwrap();
        let future=SystemTime::now()+StdDuration::from_secs(25*60*60);cleanup_private_instruction_files_at(&dir,future).unwrap();
        assert!(!stale.path.exists());assert!(!stale.lock_path.exists());assert!(live.path.exists());assert!(live.lock_path.exists());assert!(other.exists());remove_private_pair(&live);std::fs::remove_file(other).unwrap();std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn spawn_failure_removes_secure_instruction_pair(){
        let root=std::env::temp_dir().join(format!("retinue-spawn-fail-{}",Uuid::new_v4()));let dir=root.join("private");let system=root.join("fake-system");let system32=system.join("System32");std::fs::create_dir_all(&system32).unwrap();
        let fake_icacls=std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join(format!("fake-icacls{}", std::env::consts::EXE_SUFFIX));std::fs::copy(fake_icacls,system32.join("icacls.exe")).unwrap();let adapter=ClaudeAdapter::with_test_acl_executable(dir.clone(),system);let(events,_)=tokio::sync::mpsc::channel(4);
        let runtime=RuntimeSpec{runtime_id:"fake".into(),provider:"claude".into(),executable:root.join("does-not-exist.exe"),args:vec![],cwd:Some(root.clone())};let options=ExecOptions{instructions:Some("private test sentinel".into()),..ExecOptions::default()};
        assert!(adapter.start(&runtime,&root,None,events,"session",&options,false,Some("hash".into())).await.is_err());assert_eq!(std::fs::read_dir(&dir).unwrap().count(),0);std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn successful_claude_usage_is_normalized_and_error_zeros_stay_null() {
        let (tx,mut rx)=tokio::sync::mpsc::channel(8);let id=Mutex::new(None);let permissions=Mutex::new(HashMap::new());let active=Mutex::new(Some("turn-1".to_owned()));
        let context_window=Mutex::new(ClaudeContextWindow::default());
        let rt=tokio::runtime::Runtime::new().unwrap();rt.block_on(async {
            parse_line(&tx,&json!({"type":"assistant","session_id":"provider-update","message":{"model":"claude-sonnet-5-5","usage":{"input_tokens":8,"cache_read_input_tokens":2,"cache_creation_input_tokens":1},"content":[]}}),&id,&permissions,"s",&active,&context_window).await;
            assert!(matches!(rx.recv().await,Some(AgentEvent::ContextUpdated{used:Some(11),size:None,..})));
            parse_line(&tx,&json!({"type":"result","is_error":false,"session_id":"provider-update","usage":{"input_tokens":8,"output_tokens":3,"cache_read_input_tokens":2,"cache_creation_input_tokens":1,"output_tokens_details":{"thinking_tokens":0}},"modelUsage":{"claude-sonnet-5-5":{"inputTokens":8,"contextWindow":200000}},"total_cost_usd":0.01}),&id,&permissions,"s",&active,&context_window).await;
            assert!(matches!(rx.recv().await,Some(AgentEvent::ContextUpdated{used:Some(11),size:Some(200000),..})));
            match rx.recv().await.unwrap(){AgentEvent::UsageReport{turn_id,report}=>{assert_eq!(turn_id,"turn-1");assert_eq!(report.input_tokens,Some(8));assert_eq!(report.reasoning_tokens,Some(0));assert_eq!(report.model.as_deref(),Some("claude-sonnet-5-5"));assert_eq!(report.context_used,Some(11));assert_eq!(report.context_size,Some(200000));assert_eq!(report.cost_minor,Some(1));assert_eq!(report.reported_cost_decimal.as_deref(),Some("0.01"));},_=>panic!("normalized usage expected")}
            assert!(matches!(rx.recv().await,Some(AgentEvent::TurnCompleted)));
            parse_line(&tx,&json!({"type":"result","is_error":true,"usage":{"input_tokens":0,"output_tokens":0},"modelUsage":{}}),&id,&permissions,"s",&active,&context_window).await;
            match rx.recv().await.unwrap(){AgentEvent::UsageReport{report,..}=>{assert_eq!(report.usage_status,"unreported");assert_eq!(report.input_tokens,None);assert_eq!(report.output_tokens,None);assert_eq!(report.model,None);},_=>panic!("unreported usage expected")}
            match rx.recv().await.unwrap(){AgentEvent::Error{message}=>assert_eq!(message,"Claude reported a turn error"),_=>panic!("generic provider error expected")}
            parse_line(&tx,&json!({"type":"result","is_error":true,"errors":["429 rate limit exceeded"]}),&id,&permissions,"s",&active,&context_window).await;
            match rx.recv().await.unwrap(){AgentEvent::UsageReport{report,..}=>assert_eq!(report.usage_status,"unreported"),_=>panic!("unreported usage expected")}
            assert!(matches!(rx.recv().await,Some(AgentEvent::RecoveryHint {kind:RecoveryHintKind::RateLimited,retry_after_secs:None})));
            match rx.recv().await.unwrap(){AgentEvent::Error{message}=>assert_eq!(message,"429 rate limit exceeded"),_=>panic!("provider error detail expected")}
        });
    }

    #[test]
    fn context_report_normalizes_only_estimated_totals_capacity_and_model() {
        let response = json!({"type":"control_response","response":{"subtype":"success","request_id":"ctx","response":{"totalTokens":17340,"rawMaxTokens":1000000,"model":"claude-opus-5-5","categories":{"file":99},"files":["private/path"]}}});
        let normalized = normalize_context_usage(&response);
        assert_eq!(normalized, (Some(17340), Some(1_000_000), Some("claude-opus-5-5".into())));
        assert_eq!(serde_json::to_string(&normalized).unwrap(), r#"[17340,1000000,"claude-opus-5-5"]"#);
        assert_eq!(normalize_context_usage(&json!({"response":{"totalTokens":"unknown","rawMaxTokens":0}})), (None, None, None));
        assert_eq!(normalize_context_usage(&json!({"response":{"totalTokens":0,"rawMaxTokens":0}})), (Some(0), None, None));
        assert!(context_categories(&response).is_empty(), "a shape this version does not know gives no breakdown");
    }

    /// 25 December 2026 (R3-12): the reply names what fills the window. The lines are the
    /// recorded ones; `deferred` is not in the window, so counting it would add up wrong.
    #[test]
    fn a_context_report_says_what_fills_the_window() {
        let recorded = include_str!("../tests/live/fixtures/claude-two-turn.ndjson");
        let reports = recorded.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).map(|line| line["msg"].clone())
            .filter(|message| message["response"]["response"]["categories"].is_array()).collect::<Vec<_>>();
        assert_eq!(reports.len(), 3);
        let parts = context_categories(&reports[0]);
        assert_eq!(parts.iter().map(|part| (part.name.as_str(), part.kind, part.tokens)).collect::<Vec<_>>(), vec![
            ("System prompt", ContextCategoryKind::Used, 3626),
            ("System tools", ContextCategoryKind::Used, 20427),
            ("Skills", ContextCategoryKind::Used, 4763),
            ("Messages", ContextCategoryKind::Used, 10),
            ("Autocompact buffer", ContextCategoryKind::Buffer, 33000),
            ("Free space", ContextCategoryKind::Free, 938174),
        ]);
        assert_eq!(parts.iter().map(|part| part.tokens).sum::<u64>(), 1_000_000, "without the deferred part they fill the window exactly");
    }

    #[tokio::test]
    async fn fake_stream_protocol_queries_context_before_prompt_and_rejects_late_revisions() {
        let (to_provider, mut from_client) = tokio::sync::mpsc::channel(1);
        let (to_client, from_provider) = tokio::sync::oneshot::channel();
        let prompt_sent = Arc::new(AtomicBool::new(false));
        send_context_usage_request("context-before-prompt", move |request| async move {
            to_provider.send(request).await.map_err(|_| AdapterError::Process("fake provider closed".into()))
        }).await.unwrap();
        let request = from_client.recv().await.unwrap();
        assert_eq!(request["type"], "control_request");
        assert_eq!(request["request"]["subtype"], "get_context_usage");
        assert!(!prompt_sent.load(Ordering::Acquire), "capture is requested before any user prompt");
        to_client.send(json!({"response":{"subtype":"success","response":{"totalTokens":0,"rawMaxTokens":1000000,"model":"claude-sonnet-5-5"}}})).unwrap();
        let response = from_provider.await.unwrap();
        assert_eq!(normalize_context_usage(&response), (Some(0), Some(1_000_000), Some("claude-sonnet-5-5".into())));

        assert!(context_response_is_current(3, 3, Some("same-turn"), Some("same-turn"), false));
        assert!(!context_response_is_current(3, 4, Some("same-turn"), Some("same-turn"), false), "compaction revision discards a delayed reply within the same turn");
        assert!(!context_response_is_current(4, 5, Some("old-turn"), Some("new-turn"), false), "new turn replaces the previous capture");
        assert!(!context_response_is_current(5, 6, Some("turn"), Some("turn"), true), "closed or model-replaced connections cannot publish a late reply");
    }

    #[tokio::test]
    async fn multi_model_turn_keeps_parent_context_model_and_leaves_aggregate_usage_unattributed() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let provider_id = Mutex::new(None);
        let requests = Mutex::new(HashMap::new());
        let active_turn = Mutex::new(Some("turn-multi-model".to_owned()));
        let context = Mutex::new(ClaudeContextWindow::default());
        parse_line(&tx, &json!({"type":"assistant","message":{"model":"claude-sonnet-5-5","usage":{"input_tokens":200,"cache_read_input_tokens":20,"cache_creation_input_tokens":10},"content":[]}}), &provider_id, &requests, "session", &active_turn, &context).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::ContextUpdated { used:Some(230), model:Some(ref model), estimated:false, .. }) if model == "claude-sonnet-5-5"));
        parse_line(&tx, &json!({"type":"assistant","parent_tool_use_id":"subagent","message":{"model":"claude-haiku-5-5","usage":{"input_tokens":9000},"content":[]}}), &provider_id, &requests, "session", &active_turn, &context).await;
        assert!(rx.try_recv().is_err(), "subagent context must not overwrite the parent context");
        parse_line(&tx, &json!({"type":"result","is_error":false,"usage":{"input_tokens":9200,"output_tokens":40},"modelUsage":{"claude-sonnet-5-5":{"contextWindow":200000},"claude-haiku-5-5":{"contextWindow":100000}}}), &provider_id, &requests, "session", &active_turn, &context).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::ContextUpdated { size:Some(200000), model:Some(ref model), estimated:false, .. }) if model == "claude-sonnet-5-5"));
        assert!(matches!(rx.recv().await, Some(AgentEvent::UsageReport { report, .. }) if report.model.is_none() && report.context_used == Some(230)));
    }

    /// The frames of one real Claude Code turn in which the bot called its own
    /// sub-agent (see the fixture header). Wire order, header line dropped.
    fn real_subagent_frames() -> Vec<Value> {
        include_str!("../tests/fixtures/subagent-agent-turn.ndjson")
            .lines()
            .filter(|line| line.starts_with('{'))
            .map(|line| serde_json::from_str::<Value>(line).expect("every fixture line after the header is a JSON frame"))
            .collect()
    }

    async fn replay_frames(frames: &[Value]) -> Vec<AgentEvent> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        let provider = Mutex::new(None);
        let requests = Mutex::new(HashMap::new());
        let active = Mutex::new(Some("turn-subagent".to_owned()));
        let context = Mutex::new(ClaudeContextWindow::default());
        for frame in frames {
            parse_line(&tx, frame, &provider, &requests, "session", &active, &context).await;
        }
        drop(tx);
        let mut seen = Vec::new();
        while let Some(event) = rx.recv().await { seen.push(event); }
        seen
    }

    async fn replay_the_real_subagent_turn() -> Vec<AgentEvent> {
        replay_frames(&real_subagent_frames()).await
    }

    /// What a reply and a sub-agent's own words look like, in the order the
    /// window would see them. A sub-agent's text is never a `reply`.
    fn replies_and_subagent_text(events: &[AgentEvent]) -> Vec<String> {
        events.iter().filter_map(|event| match event {
            AgentEvent::AssistantMessage { text } => Some(format!("reply: {text}")),
            AgentEvent::SubagentText { text, .. } => Some(format!("sub-agent: {text}")),
            _ => None,
        }).collect()
    }

    #[tokio::test]
    async fn a_subagents_tools_carry_their_parent() {
        let events = replay_the_real_subagent_turn().await;
        // Read in the sub-agent: both its start and its completion name the
        // parent tool call, so the window can nest them under that row.
        let started = events.iter().find_map(|event| match event {
            AgentEvent::ToolStarted { tool_call_id, parent_tool_call_id, .. } if tool_call_id == "toolu_child_read" => Some(parent_tool_call_id.clone()),
            _ => None,
        }).expect("the sub-agent's Read is a tool row");
        assert_eq!(started.as_deref(), Some("toolu_parent_task"), "{events:?}");
        let completed = events.iter().find_map(|event| match event {
            AgentEvent::ToolCompleted { tool_call_id, parent_tool_call_id, .. } if tool_call_id == "toolu_child_read" => Some(parent_tool_call_id.clone()),
            _ => None,
        }).expect("the sub-agent's Read completes");
        assert_eq!(completed.as_deref(), Some("toolu_parent_task"));
    }

    #[tokio::test]
    async fn the_parents_own_tools_have_no_parent() {
        let events = replay_the_real_subagent_turn().await;
        assert!(matches!(
            events.iter().find(|event| matches!(event, AgentEvent::ToolStarted { .. })),
            Some(AgentEvent::ToolStarted { tool_call_id, parent_tool_call_id: None, .. }) if tool_call_id == "toolu_parent_task"
        ), "the row that starts the sub-agent is the parent's own work: {events:?}");
    }

    #[tokio::test]
    async fn a_subagents_text_stays_out_of_the_reply() {
        let events = replay_the_real_subagent_turn().await;
        let replies: Vec<&str> = events.iter().filter_map(|event| match event {
            AgentEvent::AssistantMessage { text } => Some(text.as_str()),
            _ => None,
        }).collect();
        // The real turn: the parent's first reply, then the sub-agent's answer,
        // then the parent's final reply. Only the parent's own words are replies.
        assert_eq!(replies, vec![
            "The sub-agent is still running, so I don't have the line count yet. I'll reply with the number once it reports back.",
            "4",
        ], "{events:?}");
        let subagent: Vec<(&str, &str)> = events.iter().filter_map(|event| match event {
            AgentEvent::SubagentText { parent_tool_call_id, text } => Some((parent_tool_call_id.as_str(), text.as_str())),
            _ => None,
        }).collect();
        assert_eq!(subagent, vec![("toolu_parent_task", "4")]);
        assert_eq!(replies_and_subagent_text(&events).len(), 3, "two replies and one sub-agent text, never three replies");
    }

    #[tokio::test]
    async fn a_subagents_streamed_delta_never_reaches_the_reply() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let (provider, requests, active, context) = (Mutex::new(None), Mutex::new(HashMap::new()), Mutex::new(Some("turn".to_owned())), Mutex::new(ClaudeContextWindow::default()));
        parse_line(&tx, &json!({"type":"stream_event","parent_tool_use_id":"toolu_parent_task","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"sub-agent words"}}}), &provider, &requests, "session", &active, &context).await;
        assert!(rx.try_recv().is_err(), "a frame that names its parent cannot stream into the reply");
        parse_line(&tx, &json!({"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"the bot's own words"}}}), &provider, &requests, "session", &active, &context).await;
        assert!(matches!(rx.recv().await, Some(AgentEvent::AssistantDelta { text }) if text == "the bot's own words"));
    }

    #[tokio::test]
    async fn a_subagents_text_reaches_its_task_row() {
        let events = replay_the_real_subagent_turn().await;
        // The row the text is attached to exists in the same turn, and it is the
        // row the parent's Agent call created.
        assert!(events.iter().any(|event| matches!(event, AgentEvent::ToolStarted { tool_call_id, .. } if tool_call_id == "toolu_parent_task")));
        let (parent, text) = events.iter().find_map(|event| match event {
            AgentEvent::SubagentText { parent_tool_call_id, text } => Some((parent_tool_call_id.as_str(), text.as_str())),
            _ => None,
        }).expect("the sub-agent's words are reported");
        assert_eq!((parent, text), ("toolu_parent_task", "4"));
        assert!(!text.is_empty());
    }

    #[tokio::test]
    async fn a_subagents_permission_still_reaches_the_owner() {
        // A sub-agent's permission request arrives on the same control channel.
        // It must still become a card the owner answers, with no filtering.
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let (provider, requests, active, context) = (Mutex::new(None), Mutex::new(HashMap::new()), Mutex::new(Some("turn".to_owned())), Mutex::new(ClaudeContextWindow::default()));
        parse_line(&tx, &json!({"type":"control_request","parent_tool_use_id":"toolu_parent_task","request_id":"r-sub","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"rm -rf build"}}}), &provider, &requests, "session", &active, &context).await;
        let event = rx.recv().await.expect("the request reaches the owner");
        match &event {
            AgentEvent::PermissionRequested { provider_request_id, title, choices, .. } => {
                assert_eq!(provider_request_id, "session:r-sub");
                assert!(title.contains("Bash"), "{title}");
                assert_eq!(choices, &vec!["allow".to_owned(), "deny".to_owned()]);
            }
            other => panic!("expected a permission card, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_real_claude_subagent_turn_parses_into_the_expected_events() {
        let events = replay_the_real_subagent_turn().await;
        let wire: Vec<String> = events.iter().filter_map(|event| match event {
            AgentEvent::SessionStarted { provider_session_id } => Some(format!("session {provider_session_id}")),
            AgentEvent::AssistantMessage { text } => Some(format!("reply {text:?}")),
            AgentEvent::SubagentText { parent_tool_call_id, text } => Some(format!("sub-agent {parent_tool_call_id} {text:?}")),
            AgentEvent::ToolStarted { tool_call_id, kind, parent_tool_call_id, .. } => Some(format!("start {tool_call_id} {kind} {parent_tool_call_id:?}")),
            AgentEvent::ToolCompleted { tool_call_id, parent_tool_call_id, .. } => Some(format!("finish {tool_call_id} {parent_tool_call_id:?}")),
            _ => None,
        }).collect();
        assert_eq!(wire, vec![
            "session 11111111-2222-3333-4444-555555555555",
            "start toolu_parent_task Agent None",
            "finish toolu_parent_task None",
            "reply \"The sub-agent is still running, so I don't have the line count yet. I'll reply with the number once it reports back.\"",
            "start toolu_child_read Read Some(\"toolu_parent_task\")",
            "finish toolu_child_read Some(\"toolu_parent_task\")",
            "sub-agent toolu_parent_task \"4\"",
            "reply \"4\"",
        ], "{events:?}");
        assert!(events.iter().any(|event| matches!(event, AgentEvent::TurnCompleted)));
    }
}

#[cfg(test)]
mod silent_work_tests {
    use super::*;

    /// The CLI retries a dead provider for as long as it likes; the turn does not wait
    /// for that. What comes back from the provider starts the count again.
    #[test]
    fn retries_alone_stop_counting_as_work_after_a_while() {
        let start = std::time::Instant::now();
        let after = |minutes: u64| start + StdDuration::from_secs(minutes * 60);
        let mut first = None;
        assert!([0, 3, 9].iter().all(|minutes| retry_counts_as_work(&mut first, after(*minutes))));
        assert!(!retry_counts_as_work(&mut first, after(10)));
        assert!(!retry_counts_as_work(&mut first, after(30)));
        first = None;
        assert!(retry_counts_as_work(&mut first, after(31)));
    }
}
#[cfg(test)]
mod p8_recovery_tests {
    use super::*;
    #[tokio::test]
    async fn p8_claude_terminal_error_keeps_the_provider_wait() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        parse_line(&tx, &json!({"type":"result","is_error":true,"api_error_status":429,"retry_after":120,"result":"usage limit reached"}),
            &Mutex::new(None), &Mutex::new(HashMap::new()), "fixture", &Mutex::new(Some("turn".to_owned())), &Mutex::new(ClaudeContextWindow::default())).await;
        while let Some(event) = rx.recv().await {
            if let AgentEvent::RecoveryHint { kind, retry_after_secs } = event {
                assert_eq!(kind,RecoveryHintKind::RateLimited);
                assert_eq!(retry_after_secs,Some(120));
                return;
            }
            if matches!(event,AgentEvent::Error { .. }) { panic!("terminal error arrived without recovery evidence"); }
        }
        panic!("missing recovery evidence");
    }
}
