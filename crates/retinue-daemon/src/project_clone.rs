//! Phase 3: clone a repository, and find the repositories under a folder.
//!
//! `project.clone` starts a clone and answers at once with a job, so the window can close and reopen
//! without losing it; `project.clone.list` reads the jobs in memory and `project.clone.cancel` stops
//! one. **The URL is untrusted input**: only `https://`, `ssh://` and the `git@host:path` form are
//! accepted, a leading `-`, an `ext::` transport, `file:`, `http://` and any URL holding a password
//! are refused before git is started, and git itself is told `protocol.ext.allow=never`. Every call is
//! an argument list with no shell, with a time limit, `GIT_TERMINAL_PROMPT=0`, and git's own sign-in:
//! this code never reads, passes or prints a credential.
//!
//! `project.discover` walks a folder the owner picked, never follows a symlink, and stops at the first
//! repository on each branch, so a project's own submodules are never offered as separate projects.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The longest a clone may run before it is stopped.
const CLONE_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The time `project.discover` may spend walking.
const WALK_BUDGET: Duration = Duration::from_secs(10);
/// How much of a clone's output is read to build one line.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;
/// The most jobs kept in memory for a window that reopens.
const MAX_JOBS: usize = 20;
/// The most folders and repositories a walk may look at.
const MAX_FOLDERS: usize = 5_000;
const MAX_REPOS: usize = 200;
/// The default and deepest walk depth.
const DEFAULT_DEPTH: u64 = 3;
const MAX_DEPTH: u64 = 5;
/// Folders a walk never goes into, besides hidden ones and `*-retinue`.
const SKIP_FOLDERS: [&str; 4] = ["node_modules", "target", "dist", "vendor"];

#[cfg(test)]
pub(crate) static CLONE_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Test only: a local repository this machine may clone from. Real calls accept only network URLs.
#[cfg(test)]
pub(crate) static LOCAL_REPO: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Test only: a delay that stands in for a slow transport, so a cancel can be observed.
#[cfg(test)]
pub(crate) static CLONE_DELAY_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Quiet time after which a running clone is reported stalled (no output and no
/// growth of the folder being written for 45 s).
const STALL_AFTER: Duration = Duration::from_secs(45);
/// The last this many cleaned git progress lines a job keeps.
const LOG_LINES: usize = 20;
/// At most one progress event per this interval (four a second).
const EVENT_INTERVAL: Duration = Duration::from_millis(250);
/// How often a running clone is sampled for folder growth and stall.
const WATCH_TICK: Duration = Duration::from_millis(100);
/// How often the folder git writes into is measured.
const FOLDER_SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// How far back the folder-growth rate averages.
const RATE_WINDOW: Duration = Duration::from_secs(5);

/// One clone, held in memory only. Nothing about it is written to the database.
#[derive(Clone)]
struct Job {
    id: String,
    url: String,
    target: PathBuf,
    state: &'static str,
    detail: Option<String>,
    project: Value,
    /// Set by `project.clone.cancel`; the running task finishes and cleans up.
    cancelled: bool,
    /// The `git` process, so a cancel can stop its whole tree.
    pid: Option<u32>,
    /// Live progress fields, the same shape the install jobs carry.
    started_at: DateTime<Utc>,
    phase_started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    last_activity: Instant,
    percent: Option<f64>,
    bytes_per_second: Option<f64>,
    log: VecDeque<String>,
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Job {
    fn stalled(&self, now: Instant) -> bool {
        self.state == "running" && now.saturating_duration_since(self.last_activity) >= STALL_AFTER
    }
    /// The seven live-progress fields, shared by every shape a clone answers in.
    fn progress_json(&self) -> serde_json::Map<String, Value> {
        let now = Instant::now();
        json!({
            "startedAt": rfc3339(self.started_at),
            "phaseStartedAt": rfc3339(self.phase_started_at),
            "lastActivityAt": rfc3339(self.last_activity_at),
            "percent": self.percent,
            "bytesPerSecond": self.bytes_per_second,
            "stalled": self.stalled(now),
            "log": self.log.iter().cloned().collect::<Vec<_>>(),
        })
        .as_object().cloned().unwrap_or_default()
    }
    fn to_json(&self) -> Value {
        let mut job = json!({
            "id": self.id,
            "url": self.url,
            "target": self.target.to_string_lossy(),
            "state": self.state,
            "detail": self.detail,
            "project": self.project,
        });
        if let Some(object) = job.as_object_mut() {
            object.extend(self.progress_json());
        }
        job
    }
}

fn jobs() -> &'static Mutex<Vec<Job>> {
    static JOBS: OnceLock<Mutex<Vec<Job>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Add a job, keeping only the newest few: a reopened window needs the recent ones, not history.
fn remember(job: Job) {
    let Ok(mut list) = jobs().lock() else { return };
    list.retain(|other| other.id != job.id);
    list.insert(0, job);
    list.truncate(MAX_JOBS);
}

fn job(id: &str) -> Option<Job> {
    jobs().lock().ok()?.iter().find(|job| job.id == id).cloned()
}

/// Change one job in place; `false` when it is no longer remembered.
fn update(id: &str, change: impl FnOnce(&mut Job)) -> bool {
    let Ok(mut list) = jobs().lock() else { return false };
    match list.iter_mut().find(|job| job.id == id) {
        Some(job) => { change(job); true }
        None => false,
    }
}

/// Change one job in place and answer its new value, or `None` when it is gone.
fn update_job(id: &str, change: impl FnOnce(&mut Job)) -> Option<Job> {
    let mut list = jobs().lock().ok()?;
    let job = list.iter_mut().find(|job| job.id == id)?;
    change(job);
    Some(job.clone())
}

fn cancelled(id: &str) -> bool { job(id).is_some_and(|job| job.cancelled) }

/// 10 December 2026 (reliability item 7): stops wake the clone's own wait
/// instead of it reading the job list every 100 ms. Globals are the process's,
/// exactly like `jobs()` above.
fn cancel_wake() -> &'static tokio::sync::Notify {
    static WAKE: OnceLock<tokio::sync::Notify> = OnceLock::new();
    WAKE.get_or_init(tokio::sync::Notify::new)
}

/// Waits until this clone is cancelled, and returns at once when it already is.
async fn wait_cancelled(id: &str) {
    loop {
        if cancelled(id) { return; }
        let notified = cancel_wake().notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if cancelled(id) { return; }
        notified.await;
    }
}

fn invalid(message: &str) -> DispatchError {
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "project.clone" => start(st, p).await,
        "project.clone.cancel" => cancel(p),
        "project.clone.list" => {
            let list: Vec<Value> = jobs().lock().map(|jobs| jobs.iter().map(Job::to_json).collect()).unwrap_or_default();
            Ok(json!({"jobs": list}))
        }
        "project.clone.status" => status(st, p),
        "project.discover" => discover(st, p).await,
        _ => Err(derr("not_found", "unknown project method", StatusCode::NOT_FOUND)),
    }
}

/// Why this URL may not be cloned, or `None` when it may. The URL is untrusted input: everything git
/// could read as an option or as another transport is refused here, before a process is started.
fn refuse_url(url: &str, allow_local: bool) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if url.is_empty() || url.trim() != url || url.chars().any(|c| c.is_control() || c.is_whitespace()) { return Some("That doesn't look like a repository address.".to_owned()); }
    if url.starts_with('-') { return Some("A repository address cannot start with a dash.".to_owned()); }
    if lower.contains("ext::") { return Some("That kind of repository address is not supported.".to_owned()); }
    if lower.starts_with("file:") { return Some("Retinue clones from a server, not from a folder on this machine.".to_owned()); }
    if lower.starts_with("http://") { return Some("Use https:// rather than http:// to clone.".to_owned()); }
    // The URL is only passed as an argument, but a password in it would end up in git's own history.
    if let Some(authority) = url.split_once("://").and_then(|(_, rest)| rest.split(['/', '?', '#']).next()) {
        if let Some((userinfo, _)) = authority.rsplit_once('@') {
            if userinfo.contains(':') { return Some("Put no password in the URL. Sign in with git or the GitHub CLI instead.".to_owned()); }
        }
    }
    let network = lower.starts_with("https://") || lower.starts_with("ssh://");
    let host = |start: usize| url[start..].split(['/', '?', '#']).next().unwrap_or("").trim();
    if network {
        let start = if lower.starts_with("https://") { 8 } else { 6 };
        let host = host(start);
        let host = host.rsplit_once('@').map(|(_, host)| host).unwrap_or(host);
        // A host starting with a dash would read as an option to ssh.
        if host.is_empty() || host.starts_with(':') || host.starts_with('-') { return Some("That doesn't look like a repository address.".to_owned()); }
        return None;
    }
    // The `git@host:path` form: a user, an `@`, a host, a colon and a path.
    if let Some((user, rest)) = url.split_once('@') {
        if let Some((host, path)) = rest.split_once(':') {
            let user_ok = !user.is_empty() && user.len() <= 64 && user.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
            if user_ok && !host.is_empty() && !host.starts_with('-') && !host.contains(['/', '\\', ' ']) && !path.is_empty() && !path.starts_with(':') { return None; }
        }
    }
    // A local folder is only ever a test's own repository; the rule for real calls stands.
    if allow_local && Path::new(url).is_absolute() { return None; }
    Some("That doesn't look like a repository address.".to_owned())
}

/// The folder name a URL suggests: its last segment, without `.git`.
fn suggested_name(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let last = trimmed.rsplit(['/', ':']).next().unwrap_or("");
    last.trim_end_matches(".git").to_owned()
}

async fn start(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    if p["confirm"] != true { return Err(invalid("Confirm cloning the repository first.")); }
    // The address is checked exactly as it arrives: a stray space or newline from a paste is refused.
    let url = p["url"].as_str().filter(|url| !url.is_empty()).ok_or_else(|| invalid("Enter the repository's address."))?;
    #[cfg(test)]
    let allow_local = LOCAL_REPO.lock().ok().and_then(|repo| repo.clone()).is_some_and(|repo| repo == Path::new(url));
    #[cfg(not(test))]
    let allow_local = false;
    if let Some(reason) = refuse_url(url, allow_local) { return Err(invalid(&reason)); }
    let parent = p["parent"].as_str().map(PathBuf::from).filter(|parent| parent.is_absolute() && parent.is_dir())
        .ok_or_else(|| invalid("Choose an existing folder to clone into."))?;
    // A paired device may only clone into the folder this machine's owner set for other machines
    // (`project_share.rs`). The gateway stamps `deviceCall` on a device's call and a device cannot clear
    // it, so the desktop's own clone keeps reaching any folder it is given.
    let parent = if crate::project_share::is_device_call(p) { crate::project_share::confine_parent(st, &parent)? } else { parent };
    let name = match p["name"].as_str().map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => name.to_owned(),
        None => suggested_name(url),
    };
    if !crate::scaffold::valid_folder_name(&name) { return Err(invalid("The repository's name doesn't work as a folder name. Choose another.")); }
    let target = parent.join(&name);
    if target.exists() { return Err(derr("conflict", "That folder already exists.", StatusCode::CONFLICT)); }

    let now_at = Utc::now();
    let job = Job {
        id: uuid::Uuid::new_v4().to_string(),
        url: url.to_owned(),
        target: target.clone(),
        state: "running",
        detail: None,
        project: Value::Null,
        cancelled: false,
        pid: None,
        started_at: now_at,
        phase_started_at: now_at,
        last_activity_at: now_at,
        last_activity: Instant::now(),
        percent: None,
        bytes_per_second: None,
        log: VecDeque::new(),
    };
    let answer = job.to_json();
    remember(job.clone());
    let st = st.clone();
    tokio::spawn(async move { run(st, job, name).await; });
    Ok(json!({"job": answer}))
}

/// Stops one clone: the task sees the flag, kills git's tree and removes the folder it made.
fn cancel(p: &Value) -> Result<Value, DispatchError> {
    let id = p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("Choose a clone to cancel."))?;
    let Some(found) = job(id) else { return Err(derr("not_found", "That clone is not running.", StatusCode::NOT_FOUND)) };
    if found.state != "running" { return Ok(json!({"job": found.to_json()})); }
    update(id, |job| job.cancelled = true);
    cancel_wake().notify_waiters();
    if let Some(pid) = found.pid { kill_tree(Some(pid)); }
    Ok(json!({"job": job(id).map(|job| job.to_json()).unwrap_or_else(|| found.to_json())}))
}

/// One clone's progress, for a paired device that may not list this machine's jobs. The reply holds the
/// folder the device itself asked for, the state and the one-line detail; the project is reduced to an
/// id and a name, because a project row carries a setup script and the shared settings' state and
/// neither may cross to a device.
fn status(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    crate::project_share::base_folder(st)?;
    let id = p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| invalid("Choose a clone to read."))?;
    let Some(found) = job(id) else { return Err(derr("not_found", "That clone is not running.", StatusCode::NOT_FOUND)) };
    let project = if found.project.is_null() { Value::Null } else { json!({"id": found.project["id"].clone(), "name": found.project["name"].clone()}) };
    let mut job = json!({
        "id": found.id,
        "url": found.url,
        "target": found.target.to_string_lossy(),
        "state": found.state,
        "detail": found.detail,
        "project": project,
    });
    if let Some(object) = job.as_object_mut() {
        object.extend(found.progress_json());
    }
    Ok(json!({"job": job}))
}

/// One clone: git, then either a registered project or a removed folder.
async fn run(st: AppState, job: Job, name: String) {
    #[cfg(test)]
    {
        let ms = CLONE_DELAY_MS.load(std::sync::atomic::Ordering::SeqCst);
        if ms > 0 {
            let until = Instant::now() + Duration::from_millis(ms);
            let wait = async {
                loop {
                    if cancelled(&job.id) { return; }
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() { return; }
                    let notified = cancel_wake().notified();
                    tokio::pin!(notified);
                    notified.as_mut().enable();
                    if cancelled(&job.id) { return; }
                    tokio::select! {
                        _ = &mut notified => {}
                        _ = tokio::time::sleep(left) => return,
                    }
                }
            };
            wait.await;
            if cancelled(&job.id) { finish(&st, &job, "cancelled", None, Value::Null, true).await; return; }
        }
    }
    if cancelled(&job.id) { finish(&st, &job, "cancelled", None, Value::Null, true).await; return; }
    let started = clone(&st, &job).await;
    match started {
        CloneOutcome::Done => {
            // Registering reuses `project.create`, so a clone looks like any other new project.
            let made = crate::team::team_rpc(&st, "project.create", &json!({"name": name, "path": job.target.to_string_lossy()})).await;
            match made {
                Ok(reply) => finish(&st, &job, "done", None, reply["project"].clone(), false).await,
                Err(error) => finish(&st, &job, "failed", Some(crate::scaffold::one_line(&error.1.message)), Value::Null, true).await,
            }
        }
        CloneOutcome::Failed(detail) => finish(&st, &job, "failed", Some(detail), Value::Null, true).await,
        CloneOutcome::Cancelled => finish(&st, &job, "cancelled", None, Value::Null, true).await,
        CloneOutcome::TimedOut => finish(&st, &job, "failed", Some("The clone took too long and was stopped.".to_owned()), Value::Null, true).await,
    }
}

enum CloneOutcome { Done, Failed(String), Cancelled, TimedOut }

/// What git's stderr reader collects for live progress: the last cleaned lines,
/// the last percentage and rate it printed, and the bytes read + tail for the
/// failure sentence.
#[derive(Default)]
struct CloneOutput {
    lines: VecDeque<String>,
    percent: Option<f64>,
    rate: Option<f64>,
    bytes_read: u64,
    tail: Vec<u8>,
}

/// A rate git prints, such as `5.67 MiB/s`, in bytes per second.
fn parse_rate(line: &str) -> Option<f64> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    for pair in tokens.windows(2) {
        let unit_token = pair[1].trim_matches(|c: char| matches!(c, ',' | ';' | ')' | ']'));
        let Some(unit) = unit_token.strip_suffix("/s") else { continue };
        let multiplier = match unit.to_ascii_lowercase().as_str() {
            "b" => 1.0,
            "kb" | "kib" => 1024.0,
            "mb" | "mib" => 1024.0 * 1024.0,
            "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
            _ => continue,
        };
        if let Ok(number) = pair[0].parse::<f64>() {
            if number >= 0.0 { return Some(((number * multiplier) * 100.0).round() / 100.0); }
        }
    }
    None
}

/// `git -c protocol.ext.allow=never clone --progress --no-recurse-submodules -- <url> <target>`, off the runtime.
/// While it runs, git's stderr progress lines (`--progress`, with `\r` redraws)
/// and the growth of the folder it writes into feed the job's live fields, and
/// `project.clone.changed` goes out at most four times a second.
async fn clone(st: &AppState, job: &Job) -> CloneOutcome {
    let mut command = tokio::process::Command::new("git");
    command.args(["-c", "protocol.ext.allow=never", "clone", "--progress", "--no-recurse-submodules", "--"])
        .arg(&job.url).arg(&job.target)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY").env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_TERMINAL_PROMPT", "0").env("NO_COLOR", "1");
    for (key, _) in std::env::vars_os() {
        let upper = key.to_string_lossy().to_ascii_uppercase();
        if upper.starts_with("RETINUE_") || upper.starts_with("RETINUE_") { command.env_remove(&key); }
    }
    #[cfg(windows)]
    { command.creation_flags(0x0800_0000); }
    let Ok(mut child) = command.spawn() else { return CloneOutcome::Failed("git could not be started.".to_owned()) };
    let pid = child.id();
    update(&job.id, |job| job.pid = pid);
    async fn read_all(pipe: Option<impl tokio::io::AsyncRead + Unpin>) -> Vec<u8> {
        use tokio::io::AsyncReadExt;
        let mut out = Vec::new();
        if let Some(pipe) = pipe { let _ = pipe.take(MAX_OUTPUT_BYTES as u64).read_to_end(&mut out).await; }
        out
    }
    let stdout = tokio::spawn(read_all(child.stdout.take()));
    let output: Arc<Mutex<CloneOutput>> = Arc::default();
    let mut stderr_task = Some({
        let output = output.clone();
        let pipe = child.stderr.take();
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt as _;
            let Some(mut pipe) = pipe else { return };
            let mut partial = String::new();
            let mut buffer = [0u8; 4096];
            loop {
                match pipe.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(read) => {
                        let Ok(mut state) = output.lock() else { break };
                        state.bytes_read += read as u64;
                        push_tail(&mut state.tail, &buffer[..read]);
                        let text = String::from_utf8_lossy(&buffer[..read]);
                        let (lines, rest) = crate::agent_install::split_output_lines(&partial, &text);
                        partial = rest;
                        for line in &lines {
                            if let Some(clean) = crate::agent_install::progress_line(line) {
                                if state.lines.len() == LOG_LINES { state.lines.pop_front(); }
                                if let Some(percent) = crate::agent_install::parse_percent(&clean) { state.percent = Some(percent); }
                                if let Some(rate) = parse_rate(&clean) { state.rate = Some(rate); }
                                state.lines.push_back(clean);
                            }
                        }
                        if let Some(clean) = crate::agent_install::progress_line(&partial) {
                            if let Some(percent) = crate::agent_install::parse_percent(&clean) { state.percent = Some(percent); }
                            if let Some(rate) = parse_rate(&clean) { state.rate = Some(rate); }
                        }
                    }
                }
            }
        })
    });
    let id = job.id.clone();
    let mut tick = tokio::time::interval(WATCH_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut seen_bytes = 0u64;
    let mut last_evidence = Instant::now();
    let mut stalled_sent = false;
    let mut last_emit: Option<Instant> = None;
    let mut folder_baseline: Option<u64> = None;
    let mut folder_walk: Option<(tokio::task::JoinHandle<Option<u64>>, Instant)> = None;
    let mut next_folder_sample = Instant::now();
    let mut folder_samples: VecDeque<(Instant, u64)> = VecDeque::new();
    let limit = tokio::time::sleep(CLONE_LIMIT);
    tokio::pin!(limit);
    let outcome = loop {
        tokio::select! {
            status = child.wait() => break match status {
                Ok(status) if status.success() => CloneOutcome::Done,
                Ok(status) => {
                    let out = stdout.await.unwrap_or_default();
                    if let Some(task) = stderr_task.take() {
                        let _ = tokio::time::timeout(Duration::from_millis(500), task).await;
                    }
                    let err = output.lock().map(|state| state.tail.clone()).unwrap_or_default();
                    CloneOutcome::Failed(clone_reason(&err, &out, status.code()))
                }
                Err(_) => CloneOutcome::Failed("git could not be run.".to_owned()),
            },
            () = wait_cancelled(&id) => { kill_tree(pid); let _ = child.kill().await; break CloneOutcome::Cancelled }
            () = &mut limit => { kill_tree(pid); let _ = child.kill().await; break CloneOutcome::TimedOut }
            _ = tick.tick() => {
                let now = Instant::now();
                let (bytes_read, lines, percent, git_rate) = match output.lock() {
                    Ok(state) => (state.bytes_read, state.lines.iter().cloned().collect::<Vec<_>>(), state.percent, state.rate),
                    Err(_) => continue,
                };
                // One folder walk at a time, off the async threads; a slow walk
                // waits at least ten times its own length before the next.
                let mut changed_folder = false;
                if let Some((handle, started)) = folder_walk.take() {
                    if handle.is_finished() {
                        let walked = started.elapsed();
                        if let Ok(sample) = handle.await {
                            changed_folder = crate::agent_install::folder_changed(&mut folder_baseline, sample);
                            let size = sample.unwrap_or(0);
                            folder_samples.push_back((now, size));
                            while folder_samples.len() > 2 && now.saturating_duration_since(folder_samples[1].0) > RATE_WINDOW { folder_samples.pop_front(); }
                        }
                        next_folder_sample = Instant::now() + FOLDER_SAMPLE_EVERY.max(walked.saturating_mul(10));
                    } else {
                        folder_walk = Some((handle, started));
                    }
                }
                if folder_walk.is_none() && now >= next_folder_sample {
                    let target = job.target.clone();
                    let handle = tokio::spawn(crate::agent_install::measure_folder(vec![target]));
                    folder_walk = Some((handle, Instant::now()));
                }
                let new_bytes = bytes_read > seen_bytes;
                if new_bytes { seen_bytes = bytes_read; }
                let evidence = new_bytes || changed_folder;
                if evidence {
                    last_evidence = now;
                    let folder_rate = folder_samples.front().zip(folder_samples.back()).and_then(|(first, last)| {
                        let seconds = last.0.saturating_duration_since(first.0).as_secs_f64();
                        (seconds >= 0.2).then(|| (((last.1.saturating_sub(first.1)) as f64 / seconds) * 100.0).round() / 100.0)
                    });
                    let lines: VecDeque<String> = lines.into_iter().collect();
                    if let Some(updated) = update_job(&job.id, |job| {
                        job.last_activity = now;
                        job.last_activity_at = Utc::now();
                        if percent.is_some() { job.percent = percent; }
                        if let Some(rate) = git_rate.or(folder_rate) { job.bytes_per_second = Some(rate); }
                        if !lines.is_empty() { job.log = lines; }
                    }) {
                        if last_emit.is_none_or(|at| now.saturating_duration_since(at) >= EVENT_INTERVAL) {
                            last_emit = Some(now);
                            st.emit("project.clone.changed", json!({"job": updated.to_json()})).await;
                        }
                    }
                }
                let stalled = now.saturating_duration_since(last_evidence) >= STALL_AFTER;
                if stalled != stalled_sent {
                    stalled_sent = stalled;
                    if let Some(updated) = update_job(&job.id, |_| {}) {
                        st.emit("project.clone.changed", json!({"job": updated.to_json()})).await;
                    }
                }
            }
        }
    };
    update(&job.id, |job| job.pid = None);
    outcome
}

/// Keeps only the last `MAX_OUTPUT_BYTES` of what git wrote: the real error of
/// a large clone is at the end, not the first progress lines.
fn push_tail(tail: &mut Vec<u8>, chunk: &[u8]) {
    tail.extend_from_slice(chunk);
    if tail.len() > MAX_OUTPUT_BYTES {
        let excess = tail.len() - MAX_OUTPUT_BYTES;
        tail.drain(..excess);
    }
}

/// One redacted line from git, or a plain sentence. Progress lines (`\r`
/// redraws) are not sentences, so the last `fatal:` or `error:` line wins, else
/// the last non-empty line, never the first "Cloning into ..." line.
fn clone_reason(stderr: &[u8], stdout: &[u8], code: Option<i32>) -> String {
    let (err, out) = (String::from_utf8_lossy(stderr), String::from_utf8_lossy(stdout));
    let lines: Vec<&str> = err.split(['\r', '\n']).chain(out.split(['\r', '\n'])).map(str::trim).filter(|line| !line.is_empty()).collect();
    let named = lines.iter().rev().find(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("fatal:") || lower.contains("error:")
    });
    match named.or_else(|| lines.last()) {
        Some(line) => crate::scaffold::one_line(line),
        None => format!("git exited with code {}.", code.map_or_else(|| "unknown".to_owned(), |code| code.to_string())),
    }
}

/// End a job, remove the folder this job made when it failed or was stopped, and tell the window.
async fn finish(st: &AppState, entry: &Job, state: &'static str, detail: Option<String>, project: Value, clean: bool) {
    if clean { remove_created_folder(&entry.target); }
    update(&entry.id, |job| { job.state = state; job.detail = detail.clone(); job.project = project.clone(); job.pid = None; });
    let changed = job(&entry.id).map(|job| job.to_json()).unwrap_or_else(|| entry.to_json());
    st.emit("project.clone.changed", json!({"job": changed})).await;
}

/// Remove a folder a failed clone made. Only a folder that is empty or holds the clone's own `.git` is
/// removed, so a race with the owner's work never deletes anything that is not ours.
fn remove_created_folder(target: &Path) {
    if !target.exists() { return; }
    let empty = std::fs::read_dir(target).map(|mut entries| entries.next().is_none()).unwrap_or(false);
    if !empty && !target.join(".git").exists() { return; }
    let _ = std::fs::remove_dir_all(target);
}

/// Stops `pid` and everything it started (git spawns its transport as a child).
fn kill_tree(pid: Option<u32>) {
    let Some(pid) = pid else { return };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
    #[cfg(not(windows))]
    { let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status(); }
}

/// One repository a walk found.
struct Found {
    path: PathBuf,
    branch: Option<String>,
}

/// `project.discover`: the repositories under a folder the owner picked, never following a symlink.
async fn discover(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let folder = p["folder"].as_str().map(PathBuf::from).filter(|folder| folder.is_absolute() && folder.is_dir())
        .ok_or_else(|| invalid("Choose an existing folder to look in."))?;
    let depth = p["depth"].as_u64().unwrap_or(DEFAULT_DEPTH).min(MAX_DEPTH);
    let root = folder.clone();
    let (found, truncated) = tokio::task::spawn_blocking(move || walk(&root, depth)).await.unwrap_or_default();
    let projects: Vec<String> = st.db.project_list().unwrap_or_default().iter()
        .filter_map(|project| project["path"].as_str().map(|path| crate::worktree::normalize(Path::new(path))))
        .collect();
    let repos: Vec<Value> = found.into_iter().map(|repo| {
        let name = repo.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        json!({
            "path": repo.path.to_string_lossy(),
            "name": name,
            "branch": repo.branch,
            "alreadyAdded": projects.iter().any(|project| project == &crate::worktree::normalize(&repo.path)),
        })
    }).collect();
    Ok(json!({"folder": folder.to_string_lossy(), "repos": repos, "truncated": truncated}))
}

/// Walk breadth-first with a time, folder and repository budget. A repository is never descended into,
/// so a project's own submodules are not offered as projects of their own.
fn walk(folder: &Path, depth: u64) -> (Vec<Found>, bool) {
    let deadline = Instant::now() + WALK_BUDGET;
    let mut queue: std::collections::VecDeque<(PathBuf, u64)> = std::collections::VecDeque::new();
    queue.push_back((folder.to_path_buf(), 0));
    let mut found: Vec<Found> = Vec::new();
    let mut truncated = false;
    let mut folders = 0usize;
    while let Some((dir, level)) = queue.pop_front() {
        if Instant::now() > deadline || folders >= MAX_FOLDERS || found.len() >= MAX_REPOS { truncated = true; break; }
        folders += 1;
        if is_repository(&dir) {
            found.push(Found { path: dir.clone(), branch: current_branch(&dir) });
            continue;
        }
        if level >= depth { continue; }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else { continue };
            if !file_type.is_dir() { continue; }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.') || SKIP_FOLDERS.contains(&name.as_str()) || name.ends_with("-retinue") { continue; }
            queue.push_back((entry.path(), level + 1));
        }
    }
    found.sort_by(|a, b| a.path.to_string_lossy().to_lowercase().cmp(&b.path.to_string_lossy().to_lowercase()));
    (found, truncated)
}

/// A folder with a `.git` of its own: a working repository or a worktree.
fn is_repository(dir: &Path) -> bool { dir.join(".git").exists() }

/// The branch a repository is on, read from its `HEAD` without starting git, or `None` on a detached
/// commit. A worktree's `.git` is a file naming the real git folder.
fn current_branch(dir: &Path) -> Option<String> {
    let dot = dir.join(".git");
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let pointer = std::fs::read_to_string(&dot).ok()?;
        let target = PathBuf::from(pointer.trim().strip_prefix("gitdir:")?.trim());
        if target.is_absolute() { target } else { dir.join(target) }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head.trim().strip_prefix("ref: refs/heads/").map(str::to_owned).filter(|branch| !branch.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_checked_before_git_runs() {
        // A local folder, written in this platform's own shape.
        let local = if cfg!(windows) { "C:/local/repo" } else { "/tmp/local/repo" };
        // The forms a person actually copies.
        for good in ["https://github.com/sico-vibes/retinue.git", "https://github.com/sico-vibes/retinue", "ssh://git@github.com/sico-vibes/retinue.git", "ssh://git@example.com:2222/a/b.git", "git@github.com:sico-vibes/retinue.git", "git@example.com:team/repo"] {
            assert_eq!(refuse_url(good, false), None, "{good}");
        }
        for bad in [
            "-u", "-c core.pager=calc", "ext::sh -c echo", "ext::git-remote-ext", "file:///C:/repo", "FILE:///C:/repo",
            "http://example.com/x.git", "HTTP://example.com/x.git", "ftp://example.com/x.git", "not a url", " https://x/y",
            "https://", "https:///path", "ssh://-oProxyCommand=calc/x", "git@-oProxyCommand=calc:x", "git@:path", "git@host:", "git@host", "user with space@host:path", "C:/local/repo", "\\\\server\\share",
        ] {
            assert!(refuse_url(bad, false).is_some(), "{bad} is refused");
        }
        // A password is refused with the one sentence the owner sees.
        for password in ["https://user:secret@example.com/x.git", "ssh://user:pw@example.com/x.git"] {
            assert_eq!(refuse_url(password, false).as_deref(), Some("Put no password in the URL. Sign in with git or the GitHub CLI instead."), "{password}");
        }
        // A local path is only ever allowed through the test-only allowance.
        assert!(refuse_url(local, false).is_some());
        assert_eq!(refuse_url(local, true), None);
        assert_eq!(suggested_name("https://github.com/sico-vibes/retinue.git"), "retinue");
        assert_eq!(suggested_name("git@github.com:team/repo.git"), "repo");
        assert_eq!(suggested_name("https://github.com/team/repo/"), "repo");
    }

    #[test]
    fn git_progress_lines_feed_percent_and_bytes_per_second() {
        let line = crate::agent_install::progress_line("Receiving objects:  43% (123/456), 12.34 MiB | 5.67 MiB/s").unwrap();
        assert_eq!(crate::agent_install::parse_percent(&line), Some(43.0));
        assert_eq!(parse_rate(&line), Some(5.67 * 1024.0 * 1024.0));
        assert_eq!(parse_rate("Cloning into 'x'..."), None);
        assert_eq!(crate::agent_install::parse_percent("Resolving deltas: 100% (12/12)"), Some(100.0));
    }

    #[test]
    fn a_large_clone_keeps_the_last_64_kib_and_reports_the_fatal_line() {
        let mut tail = Vec::new();
        let progress = "Receiving objects:  42% (100/200)\r".repeat(3000);
        assert!(progress.len() > MAX_OUTPUT_BYTES);
        push_tail(&mut tail, progress.as_bytes());
        push_tail(&mut tail, b"fatal: early EOF\n");
        assert!(tail.len() <= MAX_OUTPUT_BYTES);
        assert_eq!(clone_reason(&tail, b"", Some(128)), "fatal: early EOF");
        assert_eq!(clone_reason(b"Cloning into 'x'...\nerror: an older one\nfatal: early EOF\n", b"", Some(128)), "fatal: early EOF");
        assert_eq!(clone_reason(b"Cloning into 'x'...\n", b"", Some(1)), "Cloning into 'x'...");
    }

    #[test]
    fn a_failed_clone_never_deletes_work_that_is_not_its_own() {
        let root = std::env::temp_dir().join(format!("retinue-p3-clean-{}", uuid::Uuid::new_v4()));
        // A half-made clone: its own `.git` is there, so it is ours to remove.
        let half = root.join("half");
        std::fs::create_dir_all(half.join(".git")).unwrap();
        std::fs::write(half.join("partial.txt"), "x").unwrap();
        remove_created_folder(&half);
        assert!(!half.exists(), "a partial clone is removed");
        // An empty target the clone made itself.
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        remove_created_folder(&empty);
        assert!(!empty.exists(), "an empty folder is removed");
        // A folder with the owner's work and no `.git` is not ours, so it stays.
        let mine = root.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("notes.txt"), "keep me").unwrap();
        remove_created_folder(&mine);
        assert!(mine.join("notes.txt").exists(), "the owner's own work is never deleted");
        remove_created_folder(&root.join("never-made"));
        let _ = std::fs::remove_dir_all(root);
    }
}
