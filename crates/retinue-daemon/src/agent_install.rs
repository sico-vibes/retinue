//! Installing and updating the coding-agent CLIs from inside Retinue
//! (21 November 2026; design `docs/research/cli-install-and-update.md`, section 8).
//!
//! The owner's rule is that an install never shows a terminal window. So the
//! daemon does it, in two modes per provider:
//!
//! * **Adopt**: the owner already has the CLI. Retinue works out what owns it
//!   from the executable's real path and runs *that* owner's update, windowless
//!   (a global npm package under the user's profile, a WinGet link under the
//!   user's profile, or the CLI's own `update`/`upgrade`). A system-wide install
//!   is refused with one sentence: Retinue never raises an admin prompt.
//! * **Manage**: Retinue downloads a pinned, digest-checked build into
//!   `<data>/agents/<provider>/<version>/` and launches it by path. No admin, no
//!   PATH edit, and a version Retinue can state exactly.
//!
//! Which one a row uses is `agents.<provider>.mode`, defaulting to Adopt when a
//! CLI was found and Manage otherwise.
//!
//! **The rules this module enforces** (`provider_install_tests.rs` proves them
//! against a local stub origin, never the network): HTTPS only, from the fixed
//! host list in [`ALLOWED_HOSTS`]; redirects only to those hosts; the publisher's
//! digest compared while the bytes stream and **before** anything is unpacked or
//! run; archive entries canonicalised and refused if they leave the staging
//! folder (no `..`, no absolute names, no symlinks or hard links); a total
//! unpacked-size cap; a 30-minute limit; one install per provider; the receipt
//! (`current.json`) written last through a temp file and a rename; a new version
//! started once before it takes the old one's place, and no earlier version kept
//! (owner, 26 December 2026); a running bot's binary never overwritten, and
//! an Adopt update refused while that provider has a running turn.
//!
//! **Never remote.** `runtime.install.*` are `never` in
//! `apps/desktop/src/remote/tiers.json` and the event is `drop`; the Retinue MCP
//! has no install tool; no `machine.*` pass-through exists. A headless host
//! reaches them from its own terminal through `console.agent.install`
//! (`retinued agents install <provider>`), which needs the console token file.
//! `runtime.updates.list` (3 December 2026) is the one read a paired device may
//! make at `viewer`: it names providers and versions and nothing else. The check
//! that fills it reaches the publishers, and installing every waiting update
//! changes this host, so those two stay `never`.
//!
//! **Nothing here logs a URL, a path outside `<data>`, or a file's contents.**
//! The activity line is provider, version, host, phase and outcome, and the
//! event carries `{provider, phase, version, bytesDone, bytesTotal}` only.

use crate::{derr, diagnostics, sandbox, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256, Sha512};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

/// The one event an install announces.
pub(crate) const EVENT: &str = "runtime.install.changed";
/// The one event a version check announces (3 December 2026): how many updates
/// the list holds now, and nothing else.
pub(crate) const UPDATES_EVENT: &str = "runtime.updates.changed";
/// How many providers one check reads at once. A check reads every installed
/// provider's release data, so three at a time keeps the burst small on a
/// publisher's API while still finishing in a few seconds.
const CHECK_CONCURRENCY: usize = 3;
/// One provider's whole check: its release data and the version it has now.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// How long an install-all waits for one install before moving on. The install
/// itself has a 30-minute limit; this is only the wait's own guard.
const INSTALL_ALL_WAIT: Duration = Duration::from_secs(32 * 60);
/// The whole operation's budget. T3 Code's reason, which applies here: native
/// updaters download hundreds of megabytes without printing progress, and killing
/// one midway leaves a truncated file the next run would trust.
const INSTALL_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The whole of one small request: a release document or a checksum file.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a download may take to connect, and how long it may then go without a
/// single byte. It has no limit of its own as a whole: 120 seconds for all of it asked
/// for 3 MB a second, which an ordinary connection does not have (24 December 2026).
/// The job's own limit above still ends it.
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_STALL_TIMEOUT: Duration = Duration::from_secs(60);
/// No provider's download is bigger than this (the largest measured is Codex at
/// 407 MB, and Claude at 368 MB).
const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
/// What one archive may unpack to (a zip-bomb guard; Codex's 215 MB tarball
/// unpacks to a 407 MB executable).
const MAX_UNPACKED_BYTES: u64 = 1024 * 1024 * 1024;
/// The most of an installer's own output ever kept as its "last line".
const MAX_LINE_CHARS: usize = 200;
/// Quiet time after which a job reports `stalled`: no evidence for 45 s.
/// Evidence is bytes received, a new output line, or growth of a watched folder.
const STALL_AFTER: Duration = Duration::from_secs(45);
/// Quiet time after which a job fails: five minutes with no evidence.
const SILENCE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// The last this many cleaned output lines a job keeps in `log`.
const LOG_LINES: usize = 20;
/// How far back `bytesPerSecond` averages.
const RATE_WINDOW: Duration = Duration::from_secs(5);
/// At most one progress event per this interval (four a second); a phase change
/// is announced at once.
const EVENT_INTERVAL: Duration = Duration::from_millis(250);
/// How often a running updater is checked for evidence, stall and cancel.
const WATCH_TICK: Duration = Duration::from_millis(100);
/// How often the folders an updater writes to are measured for growth.
const FOLDER_SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// A publisher answer (a JSON document or a checksum file) is a few KiB.
const MAX_META_BYTES: u64 = 4 * 1024 * 1024;

/// Every host a download may come from. `github.com` covers a release asset;
/// GitHub answers the redirect to one of its asset hosts, which are named here so
/// a redirect can only go to them.
const ALLOWED_HOSTS: [&str; 6] = [
    "downloads.claude.ai",
    "registry.npmjs.org",
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// The test's own origin, the `GH_STUB`/`TEST_ROOTS` pattern this repository
/// already uses: when it is set, every publisher address is that origin and an
/// `http://127.0.0.1` URL is allowed. Empty in production, where nothing reads it.
pub(crate) static TEST_ORIGIN: StdMutex<Option<String>> = StdMutex::new(None);

/// A test's own limit, in place of the time limits on a request.
#[cfg(test)]
pub(crate) static TEST_LIMIT: StdMutex<Option<Duration>> = StdMutex::new(None);

/// A test's own stall threshold, in place of the 45 seconds.
#[cfg(test)]
pub(crate) static TEST_STALL_AFTER: StdMutex<Option<Duration>> = StdMutex::new(None);

/// A test's own silence limit, in place of five minutes.
#[cfg(test)]
pub(crate) static TEST_SILENCE_LIMIT: StdMutex<Option<Duration>> = StdMutex::new(None);

fn stall_after() -> Duration {
    #[cfg(test)]
    if let Some(value) = *TEST_STALL_AFTER.lock().unwrap() { return value; }
    STALL_AFTER
}

fn silence_limit() -> Duration {
    #[cfg(test)]
    if let Some(value) = *TEST_SILENCE_LIMIT.lock().unwrap() { return value; }
    SILENCE_LIMIT
}

// ---------------------------------------------------------------------------
// The per-provider table

/// How a managed copy is obtained.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Source {
    /// Claude's own release manifest: a bare executable per platform, with a
    /// sha256 and a size beside it.
    ClaudeManifest,
    /// A GitHub release asset, with the publisher's `SHA256SUMS` beside it (or
    /// the API's own `digest` field when the release carries one).
    GitHubAsset { repo: &'static str, asset: &'static str, sums: &'static str, tag_prefix: &'static str },
    /// npm's platform package: the real binary, with its own sha512 `integrity`.
    NpmPlatform { launcher: &'static str, platform: &'static str },
}

/// One provider's row: what it is called, what owns it, and how it is obtained.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    pub provider: &'static str,
    pub display_name: &'static str,
    /// The executable name discovery looks for on PATH.
    pub command: &'static str,
    /// The page a provider with no digest story sends the owner to.
    pub page: &'static str,
    /// The npm package that owns a global install of it, when one does.
    pub npm: Option<&'static str>,
    /// The WinGet package id, when one has been checked. None means the plan says
    /// "managed by WinGet" and refuses, rather than guessing an id.
    pub winget: Option<&'static str>,
    /// How a managed copy is obtained; `None` means the plan answers a link only.
    pub source: Option<Source>,
    /// The executable names an extracted archive may hold, in order.
    pub entries: &'static [&'static str],
}

/// The one table. A provider Retinue discovers but cannot obtain here answers a
/// link, which is the "settle the digest story first" half of the design.
///
/// The publisher's asset name for this platform is a constant rather than a
/// field, so one table serves Windows and Linux: every managed provider publishes
/// both (measured 28 November 2026 against the release APIs and the npm
/// registry).
///
/// The publisher's names for one platform: Codex's asset and OpenCode's npm
/// platform package. Both answers are tested on every platform.
pub(crate) const fn platform_assets(windows: bool) -> (&'static str, &'static str) {
    if windows {
        ("codex-x86_64-pc-windows-msvc.exe", "opencode-windows-x64")
    } else {
        ("codex-x86_64-unknown-linux-musl.tar.gz", "opencode-linux-x64")
    }
}
// Test builds use the Windows names on every platform: the stub host in
// `provider_install_tests.rs` serves those files (a tarball and a bare .exe), and
// the tests exercise the download, check and publish pipeline, not the name.
const ASSETS: (&str, &str) = platform_assets(cfg!(any(windows, test)));
const CODEX_ASSET: &str = ASSETS.0;
const OPENCODE_PLATFORM: &str = ASSETS.1;

pub(crate) const ROWS: &[Row] = &[
    Row {
        provider: "claude",
        display_name: "Claude Code",
        command: "claude",
        page: "https://docs.claude.com/en/docs/claude-code/setup",
        npm: Some("@anthropic-ai/claude-code"),
        winget: None,
        source: Some(Source::ClaudeManifest),
        entries: &["claude.exe", "claude"],
    },
    Row {
        provider: "codex",
        display_name: "Codex",
        command: "codex",
        page: "https://github.com/openai/codex",
        npm: Some("@openai/codex"),
        winget: None,
        source: Some(Source::GitHubAsset { repo: "openai/codex", asset: CODEX_ASSET, sums: "codex-package_SHA256SUMS", tag_prefix: "rust-v" }),
        entries: &["codex.exe", "codex", "codex-x86_64-unknown-linux-musl"],
    },
    Row {
        provider: "opencode",
        display_name: "OpenCode",
        command: "opencode",
        page: "https://github.com/sst/opencode",
        npm: Some("opencode-ai"),
        winget: None,
        source: Some(Source::NpmPlatform { launcher: "opencode-ai", platform: OPENCODE_PLATFORM }),
        entries: &["opencode.exe", "opencode"],
    },
    Row { provider: "grok", display_name: "Grok Build", command: "grok", page: "https://x.ai/cli", npm: Some("@xai-official/grok"), winget: None, source: None, entries: &[] },
    Row { provider: "antigravity", display_name: "Antigravity", command: "agy", page: "https://antigravity.google/docs/getting-started", npm: None, winget: None, source: None, entries: &[] },
];

fn row_for(provider: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.provider == provider)
}

/// The archive format of one download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The download is the executable itself.
    File,
    Zip,
    TarGz,
}

/// One publisher digest: the algorithm, and the value as lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pin {
    pub algorithm: &'static str,
    pub hex: String,
}

impl Pin {
    /// The first 12 hex characters, which is all the consent card and the event
    /// ever name.
    pub(crate) fn prefix(&self) -> String {
        self.hex.chars().take(12).collect()
    }
}

// ---------------------------------------------------------------------------
// The settings that hold the owner's choice

pub(crate) fn mode_key(provider: &str) -> String {
    format!("agents.{provider}.mode")
}
pub(crate) fn consent_key(provider: &str) -> String {
    format!("agents.{provider}.consent")
}
pub(crate) fn auto_update_key(provider: &str) -> String {
    format!("agents.{provider}.autoUpdate")
}

/// The three modes, as stored.
pub(crate) const MODE_ADOPT: &str = "adopt";
pub(crate) const MODE_MANAGE: &str = "manage";
/// Not stored: a provider whose digest story is not settled answers a link.
pub(crate) const MODE_LINK: &str = "link";

/// Why a listed update cannot be installed right now. An install-all names the
/// same value for a provider it skips.
pub(crate) const BLOCKED_RUNNING_TURN: &str = "running_turn";
pub(crate) const BLOCKED_CONSENT: &str = "needs_consent";
pub(crate) const BLOCKED_NO_SOURCE: &str = "no_source";
pub(crate) const BLOCKED_UNSUPPORTED: &str = "unsupported";

/// `agents.<provider>.mode` and `agents.<provider>.autoUpdate` are the two keys a
/// client may write; the consent record is written by the installer alone.
pub(crate) fn validate_setting(key: &str, value: &Value) -> Result<(), DispatchError> {
    let Some(rest) = key.strip_prefix("agents.") else { return Ok(()) };
    let Some((provider, field)) = rest.split_once('.') else {
        return Err(derr("invalid_argument", "an agent install setting is agents.<provider>.mode or agents.<provider>.autoUpdate", StatusCode::BAD_REQUEST));
    };
    if row_for(provider).is_none() {
        return Err(derr("invalid_argument", "that coding agent is not one Retinue can install", StatusCode::BAD_REQUEST));
    }
    match field {
        "mode" => {
            if !value.as_str().is_some_and(|mode| matches!(mode, MODE_ADOPT | MODE_MANAGE)) {
                return Err(derr("invalid_argument", "agents.<provider>.mode must be adopt or manage", StatusCode::BAD_REQUEST));
            }
            Ok(())
        }
        "autoUpdate" => {
            if !value.is_boolean() {
                return Err(derr("invalid_argument", "agents.<provider>.autoUpdate requires a JSON boolean", StatusCode::BAD_REQUEST));
            }
            Ok(())
        }
        // The consent record names the version and the digest an install was
        // confirmed for. Only `runtime.install` writes it; a client that could set
        // it would be approving its own download.
        "consent" => Err(derr("invalid_argument", "the install consent record is written by runtime.install", StatusCode::BAD_REQUEST)),
        _ => Err(derr("invalid_argument", "an agent install setting is agents.<provider>.mode or agents.<provider>.autoUpdate", StatusCode::BAD_REQUEST)),
    }
}

/// The stored choice, or the default: Adopt when a CLI was found, Manage when not.
fn chosen_mode(st: &AppState, row: &Row) -> &'static str {
    let stored = st.db.settings().ok().and_then(|settings| settings[mode_key(row.provider)].as_str().map(str::to_owned));
    match stored.as_deref() {
        Some(MODE_MANAGE) => MODE_MANAGE,
        Some(MODE_ADOPT) => MODE_ADOPT,
        _ if retinue_runtime::resolve_command(row.command).is_some() => MODE_ADOPT,
        _ => MODE_MANAGE,
    }
}

fn auto_update_on(st: &AppState, provider: &str) -> bool {
    st.db.settings().ok().and_then(|settings| settings[auto_update_key(provider)].as_bool()).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Jobs

/// One install in flight, or the last one for a provider this boot.
pub(crate) struct Job {
    pub id: String,
    pub provider: String,
    pub mode: &'static str,
    pub phase: &'static str,
    pub version: Option<String>,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// The installer's own latest line, redacted and bounded (`progress_line`).
    pub line: Option<String>,
    /// One fixed failure sentence.
    pub error: Option<String>,
    /// When the job started, the current phase started, and the last real
    /// evidence arrived (bytes, a new output line, folder growth). Never moved
    /// on a timer.
    started_at: DateTime<Utc>,
    phase_started_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    last_activity: Instant,
    /// A percentage the updater itself printed (when no byte total is known).
    percent_from_line: Option<f64>,
    /// Recent (instant, bytes) samples for the five-second average.
    rate: VecDeque<(Instant, u64)>,
    /// The last 20 cleaned output lines.
    log: VecDeque<String>,
    /// When the last event was allowed out, for the four-a-second cap.
    last_emit: Option<Instant>,
    cancel: Arc<AtomicBool>,
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

impl Job {
    fn finished(&self) -> bool {
        matches!(self.phase, "done" | "failed" | "cancelled")
    }
    /// No evidence for the stall threshold (a finished job is never stalled).
    fn stalled(&self, now: Instant) -> bool {
        !self.finished() && now.saturating_duration_since(self.last_activity) >= stall_after()
    }
    /// Moves `lastActivityAt` for real evidence only.
    fn record_activity(&mut self) {
        self.last_activity = Instant::now();
        self.last_activity_at = Utc::now();
    }
    /// New bytes arrived: evidence, a rate sample, and the byte counters.
    fn bytes_received(&mut self, done: u64, total: u64) {
        let now = Instant::now();
        if self.rate.is_empty() { self.rate.push_back((now, self.bytes_done)); }
        self.bytes_done = done;
        if total > 0 { self.bytes_total = total.max(self.bytes_total); }
        self.rate.push_back((now, done));
        while self.rate.len() > 2 && now.saturating_duration_since(self.rate[1].0) > RATE_WINDOW {
            self.rate.pop_front();
        }
        self.last_activity = now;
        self.last_activity_at = Utc::now();
    }
    /// Percentage: from bytes when the total is known, else what the updater's
    /// own line printed. Never estimated.
    fn percent(&self) -> Option<f64> {
        if self.bytes_total > 0 {
            Some(round2((self.bytes_done.min(self.bytes_total) as f64 / self.bytes_total as f64) * 100.0))
        } else {
            self.percent_from_line
        }
    }
    /// A five-second average of bytes received, or null when no bytes have been
    /// measured (an adopted updater, or before the first chunk).
    fn bytes_per_second(&self, now: Instant) -> Option<f64> {
        let mut samples = self.rate.iter().copied().filter(|(at, _)| now.saturating_duration_since(*at) <= RATE_WINDOW);
        let Some(first) = samples.next() else {
            return (self.bytes_done > 0).then_some(0.0);
        };
        let rest: Vec<(Instant, u64)> = samples.collect();
        let last = rest.last().copied().unwrap_or(first);
        if last.0.saturating_duration_since(first.0).as_secs_f64() < 0.05 {
            return None;
        }
        let seconds = last.0.saturating_duration_since(first.0).as_secs_f64();
        Some(round2(last.1.saturating_sub(first.1) as f64 / seconds))
    }
    pub(crate) fn value(&self) -> Value {
        let now = Instant::now();
        json!({
            "jobId": self.id,
            "provider": self.provider,
            "mode": self.mode,
            "phase": self.phase,
            "version": self.version,
            "bytesDone": self.bytes_done,
            "bytesTotal": self.bytes_total,
            "line": self.line,
            "error": self.error,
            "startedAt": rfc3339(self.started_at),
            "phaseStartedAt": rfc3339(self.phase_started_at),
            "lastActivityAt": rfc3339(self.last_activity_at),
            "percent": self.percent(),
            "bytesPerSecond": self.bytes_per_second(now),
            "stalled": self.stalled(now),
            "log": self.log.iter().cloned().collect::<Vec<_>>(),
        })
    }
}

/// Every job, and which provider each one holds. One install per provider at a
/// time; a second request answers the first one's job id rather than starting.
///
/// Since 3 December 2026 it also holds the cached answer of the last version
/// check and the one install-all in flight. Memory only: a check is cheap to
/// repeat and nothing about it survives a restart.
#[derive(Default)]
pub(crate) struct Installs {
    jobs: StdMutex<HashMap<String, Job>>,
    active: StdMutex<HashMap<String, String>>,
    updates: StdMutex<CachedUpdates>,
    installing_all: AtomicBool,
    /// 10 December 2026 (reliability item 7): an install's state changed (a job
    /// finished, or its provider slot was released). The two waits below sleep on
    /// this instead of reading the maps every 100 ms.
    wake: tokio::sync::Notify,
}

/// The last version check's answer, exactly as `runtime.updates.list` gives it.
#[derive(Default)]
struct CachedUpdates {
    checked_at: Option<String>,
    rows: Vec<UpdateRow>,
}

/// One waiting update. Internal fields the public list does not carry (`host`,
/// `digest_prefix`) are what an install-all needs to call the install path with
/// the same pair a consent card would have sent.
#[derive(Clone)]
struct UpdateRow {
    provider: String,
    display_name: &'static str,
    installed: String,
    latest: String,
    mode: &'static str,
    can_update: bool,
    blocked: Option<&'static str>,
    /// The one fixed sentence saying why an `unsupported` row cannot update here
    /// (a system-wide install, a WinGet copy, an installer Retinue cannot name).
    reason: Option<&'static str>,
    host: Option<String>,
    digest_prefix: Option<String>,
}

impl UpdateRow {
    fn value(&self, job: Option<Value>) -> Value {
        // The host a consent card would name, and only when one is what is missing.
        let consent_host = if self.blocked == Some(BLOCKED_CONSENT) { self.host.clone() } else { None };
        json!({
            "provider": self.provider,
            "displayName": self.display_name,
            "installedVersion": self.installed,
            "latestVersion": self.latest,
            "mode": self.mode,
            "canUpdate": self.can_update,
            "blocked": self.blocked,
            "reason": self.reason,
            "consentHost": consent_host,
            // The latest install job for this provider this boot, with the same
            // fields as `runtime.install.status`, or null when none ran. Only
            // the owner's own window sees it: a paired device reads `null`, so
            // the list keeps naming providers and versions only.
            "job": job,
        })
    }
}


impl Installs {
    fn start(&self, provider: &str, mode: &'static str, version: Option<String>, total: u64) -> Result<String, String> {
        let mut active = self.active.lock().unwrap();
        if let Some(running) = active.get(provider) {
            return Err(running.clone());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let now_at = Utc::now();
        let now = Instant::now();
        let job = Job {
            id: id.clone(),
            provider: provider.to_owned(),
            mode,
            phase: "downloading",
            version,
            bytes_done: 0,
            bytes_total: total,
            line: None,
            error: None,
            started_at: now_at,
            phase_started_at: now_at,
            last_activity_at: now_at,
            last_activity: now,
            percent_from_line: None,
            rate: VecDeque::new(),
            log: VecDeque::new(),
            last_emit: None,
            cancel: Arc::new(AtomicBool::new(false)),
        };
        self.jobs.lock().unwrap().insert(id.clone(), job);
        active.insert(provider.to_owned(), id.clone());
        Ok(id)
    }

    pub(crate) fn with<R>(&self, id: &str, read: impl FnOnce(&Job) -> R) -> Option<R> {
        self.jobs.lock().unwrap().get(id).map(read)
    }

    /// Applies a change that is always announced (a phase change or the end).
    fn update(&self, id: &str, change: impl FnOnce(&mut Job)) -> Option<Value> {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs.get_mut(id)?;
        change(job);
        job.last_emit = Some(Instant::now());
        let provider = job.provider.clone();
        let finished = job.finished();
        let value = job.value();
        drop(jobs);
        if finished {
            self.release(&provider, id);
        }
        Some(value)
    }

    /// Applies a progress change and answers the job value only when it may go
    /// out now: at most four events a second, unless `force` (a stall flip) or
    /// the job ends. The change is kept either way, for `runtime.install.status`.
    fn update_progress(&self, id: &str, force: bool, change: impl FnOnce(&mut Job)) -> Option<Value> {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs.get_mut(id)?;
        change(job);
        let now = Instant::now();
        let due = force || job.last_emit.is_none_or(|at| now.saturating_duration_since(at) >= EVENT_INTERVAL);
        if !due {
            return None;
        }
        job.last_emit = Some(now);
        let provider = job.provider.clone();
        let finished = job.finished();
        let value = job.value();
        drop(jobs);
        if finished {
            self.release(&provider, id);
        }
        Some(value)
    }

    fn release(&self, provider: &str, id: &str) {
        {
            let mut active = self.active.lock().unwrap();
            if active.get(provider).map(String::as_str) == Some(id) {
                active.remove(provider);
            }
        }
        self.wake.notify_waiters();
    }

    fn cancel_signal(&self, id: &str) -> Option<Arc<AtomicBool>> {
        self.jobs.lock().unwrap().get(id).map(|job| job.cancel.clone())
    }

    /// Records a version the CLI really reports after a failed update, without
    /// sending a progress event (the failure event follows at once).
    fn set_version(&self, id: &str, version: Option<String>) -> Option<()> {
        let mut jobs = self.jobs.lock().unwrap();
        let job = jobs.get_mut(id)?;
        job.version = version;
        Some(())
    }

    /// The newest job for one provider this boot, as a job value.
    fn latest_job(&self, provider: &str) -> Option<Value> {
        let active_id = self.active.lock().unwrap().get(provider).cloned();
        if let Some(value) = active_id.and_then(|id| self.jobs.lock().unwrap().get(&id).map(Job::value)) {
            return Some(value);
        }
        let jobs = self.jobs.lock().unwrap();
        jobs.values().filter(|job| job.provider == provider).max_by_key(|job| job.started_at).map(Job::value)
    }

    fn rows_value(&self, checked_at: &Option<String>, rows: &[UpdateRow]) -> Value {
        // The progress fields carry the installer's output lines, so only the
        // owner's own window sees them; a paired device gets `null`.
        let at_the_window = matches!(
            crate::router::current_dispatch_origin(),
            crate::router::DispatchOrigin::Desktop | crate::router::DispatchOrigin::Web
        );
        let updates: Vec<Value> = rows
            .iter()
            .map(|row| row.value(if at_the_window { self.latest_job(&row.provider) } else { None }))
            .collect();
        json!({"checkedAt": checked_at, "updates": updates})
    }

    /// The cached list, as `runtime.updates.list` answers it. Before a check the
    /// list is empty and `checkedAt` is null: an unchecked list never claims a
    /// provider is up to date.
    fn updates_value(&self) -> Value {
        let (checked_at, rows) = {
            let cache = self.updates.lock().unwrap();
            (cache.checked_at.clone(), cache.rows.clone())
        };
        self.rows_value(&checked_at, &rows)
    }

    fn update_rows(&self) -> Vec<UpdateRow> {
        self.updates.lock().unwrap().rows.clone()
    }

    /// Replaces the cache and answers the same shape a list reads.
    fn store_updates(&self, checked_at: String, rows: Vec<UpdateRow>) -> Value {
        {
            let mut cache = self.updates.lock().unwrap();
            cache.checked_at = Some(checked_at);
            cache.rows = rows;
        }
        self.updates_value()
    }

    /// Takes the one install-all slot, or answers false when one is already
    /// running (a second click joins it rather than starting a second queue).
    fn begin_install_all(&self) -> bool {
        !self.installing_all.swap(true, Ordering::SeqCst)
    }

    fn end_install_all(&self) {
        self.installing_all.store(false, Ordering::SeqCst);
    }

    /// Waits for one job to reach an end, at most `cap`, so installs can run one
    /// after another. A job this boot does not know is already over.
    async fn wait(&self, id: &str, cap: Duration) {
        let deadline = tokio::time::Instant::now() + cap;
        loop {
            if self.with(id, Job::finished).unwrap_or(true) {
                return;
            }
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.with(id, Job::finished).unwrap_or(true) {
                return;
            }
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep_until(deadline) => return,
            }
        }
    }

    /// Waits until no install holds this provider, at most `cap`.
    async fn wait_for_provider(&self, provider: &str, cap: Duration) {
        let deadline = tokio::time::Instant::now() + cap;
        loop {
            if !self.active.lock().unwrap().contains_key(provider) {
                return;
            }
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.active.lock().unwrap().contains_key(provider) {
                return;
            }
            tokio::select! {
                _ = &mut notified => {}
                _ = tokio::time::sleep_until(deadline) => return,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Routing

pub(crate) async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "runtime.install.plan" => plan_reply(st, provider_param(p)?).await,
        "runtime.install" => install(st, p).await,
        "runtime.install.status" => status(st, p),
        "runtime.install.cancel" => cancel(st, p),
        "runtime.install.remove" => remove(st, p).await,
        // 3 December 2026: which CLIs have a newer release, and one button that
        // installs every waiting update through the path above.
        "runtime.updates.list" => Ok(st.agent_install.updates_value()),
        "runtime.updates.check" => Ok(check_all(st).await),
        "runtime.updates.installAll" => install_all(st, p).await,
        _ => Err(derr("unsupported", "method is not supported", StatusCode::NOT_FOUND)),
    }
}

fn provider_param(p: &Value) -> Result<&str, DispatchError> {
    p["provider"].as_str().map(str::trim).filter(|provider| !provider.is_empty()).ok_or_else(|| derr("invalid_argument", "provider is required", StatusCode::BAD_REQUEST))
}

/// `runtime.install.plan`: what installing would do, and everything the consent
/// card names. It reads the publisher's own release data, so it needs the
/// network; nothing is written.
pub(crate) async fn plan_reply(st: &AppState, provider: &str) -> Result<Value, DispatchError> {
    Ok(json!({"plan": build_plan(st, provider).await?.value()}))
}

// ---------------------------------------------------------------------------
// The plan

/// What the owner is being asked to allow, and everything the install needs.
pub(crate) struct Plan {
    provider: &'static str,
    display_name: &'static str,
    mode: &'static str,
    version: Option<String>,
    pin: Option<Pin>,
    bytes: Option<u64>,
    source_host: Option<&'static str>,
    url: Option<String>,
    kind: Option<Kind>,
    /// The executable inside a [`Kind::File`] download.
    file_name: Option<String>,
    entries: &'static [&'static str],
    target: PathBuf,
    free_bytes: Option<u64>,
    runs_turn: bool,
    supported: bool,
    reason: Option<&'static str>,
    page: &'static str,
    installed_version: Option<String>,
    installed_digest: Option<String>,
    damaged: bool,
    owner: Option<&'static str>,
    adopt: Option<Adopt>,
    auto_update: bool,
}

/// The command that updates the owner's own copy.
#[derive(Clone, Debug)]
pub(crate) struct Adopt {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// Variables the updater needs (`CODEX_HOME`, `GROK_HOME`…); `None` removes one.
    pub env: Vec<(&'static str, Option<String>)>,
    /// What to call the owner in one sentence, when it cannot be run at all.
    pub refusal: Option<&'static str>,
    /// Folders the updater writes into. When it prints nothing to its pipe, a
    /// growth in their files (names and sizes only) is evidence it is working.
    pub watch: Vec<PathBuf>,
}

impl Plan {
    fn value(&self) -> Value {
        json!({
            "provider": self.provider,
            "displayName": self.display_name,
            "mode": self.mode,
            "version": self.version,
            "sourceHost": self.source_host,
            "bytes": self.bytes,
            "digestPrefix": self.pin.as_ref().map(Pin::prefix),
            "digestAlgorithm": self.pin.as_ref().map(|pin| pin.algorithm),
            "target": self.target.display().to_string(),
            "freeBytes": self.free_bytes,
            "runsTurn": self.runs_turn,
            "supported": self.supported,
            "reason": self.reason,
            "page": self.page,
            "owner": self.owner,
            "installed": {
                "version": self.installed_version,
                "digestPrefix": self.installed_digest.as_ref().map(|digest| digest.chars().take(12).collect::<String>()),
                "damaged": self.damaged,
            },
            "autoUpdate": self.auto_update,
        })
    }
}

/// Where Retinue's own copies live, or `None` from a daemon that has no data
/// folder yet (a unit test's bare state).
pub(crate) fn managed_root(st: &AppState) -> Option<PathBuf> {
    sandbox::data_folder(st).map(|data| data.join(retinue_runtime::MANAGED_FOLDER))
}

/// Whether this build can obtain a managed copy. Windows and Linux ship assets;
/// the stub origin stands in for a host during tests on any platform, and a host
/// other than those two still answers a link.
fn platform_supported() -> bool {
    cfg!(windows) || cfg!(target_os = "linux") || test_origin().is_some()
}

/// Whether the named provider has a turn running, from the daemon's own two maps
/// (a session's runtime, and the turns that are live).
pub(crate) async fn provider_has_running_turn(st: &AppState, provider: &str) -> bool {
    let active = st.active_turns.lock().await;
    if active.is_empty() {
        return false;
    }
    let sessions = st.sessions.lock().await;
    sessions.iter().any(|(id, session)| active.contains_key(id) && session.runtime.provider == provider)
}

pub(crate) async fn build_plan(st: &AppState, provider: &str) -> Result<Plan, DispatchError> {
    let row = row_for(provider).ok_or_else(|| derr("invalid_argument", "that coding agent is not one Retinue can install", StatusCode::BAD_REQUEST))?;
    let root = managed_root(st);
    let folder = root.as_ref().map(|root| retinue_runtime::managed_folder(root, provider)).unwrap_or_else(|| PathBuf::from(retinue_runtime::MANAGED_FOLDER).join(provider));
    let managed = root.as_ref().and_then(|root| retinue_runtime::managed_entry(root, provider));
    let receipt_exists = folder.join(retinue_runtime::MANAGED_RECEIPT).is_file();
    let damaged = receipt_exists && managed.is_none();
    let mut plan = Plan {
        provider: row.provider,
        display_name: row.display_name,
        mode: chosen_mode(st, row),
        version: None,
        pin: None,
        bytes: None,
        source_host: None,
        url: None,
        kind: None,
        file_name: None,
        entries: row.entries,
        target: folder.clone(),
        free_bytes: sandbox::data_folder(st).and_then(|data| crate::upkeep::free_bytes(&data)),
        runs_turn: provider_has_running_turn(st, provider).await,
        supported: true,
        reason: None,
        page: row.page,
        installed_version: managed.as_ref().map(|entry| entry.version.clone()),
        installed_digest: managed.as_ref().map(|entry| entry.digest.clone()),
        damaged,
        owner: None,
        adopt: None,
        auto_update: auto_update_on(st, row.provider),
    };
    // No download of Retinue's own: the owner's copy can still be updated by
    // the installer that owns it (Grok Build's `grok update`, as in T3 Code).
    // Otherwise the window shows the page.
    let Some(source) = row.source else {
        if let Some(found) = retinue_runtime::find_on_path(row.command) {
            let adopt = adopt_command(row, &found);
            if adopt.refusal.is_none() {
                plan.mode = MODE_ADOPT;
                return adopt_plan(plan, row, &found, adopt).await;
            }
        }
        plan.mode = MODE_LINK;
        plan.supported = false;
        plan.reason = Some("Retinue does not download this coding agent yet. Open its install page instead.");
        return Ok(plan);
    };
    if plan.mode == MODE_ADOPT {
        // The path PATH found, never the program its shim launches: an npm shim
        // runs `node.exe` from wherever Node lives, which says nothing about
        // who installed the CLI.
        let Some(found) = retinue_runtime::find_on_path(row.command) else {
            // Nothing to adopt: the sensible default is Manage, and the row says so.
            plan.mode = MODE_MANAGE;
            plan.owner = Some("none");
            return self::managed_plan(plan, source).await;
        };
        let adopt = adopt_command(row, &found);
        return adopt_plan(plan, row, &found, adopt).await;
    }
    self::managed_plan(plan, source).await
}

/// The plan for updating the owner's own copy with `adopt`. An owner-owned update
/// writes into the owner's only copy, so it never runs beside a turn (design 8.6).
async fn adopt_plan(mut plan: Plan, row: &'static Row, found: &Path, adopt: Adopt) -> Result<Plan, DispatchError> {
    let owner = classify(found);
    plan.owner = Some(owner);
    plan.version = Some(latest_version(row).await?);
    plan.source_host = Some(adopt_host(row, owner));
    plan.supported = adopt.refusal.is_none();
    plan.reason = adopt.refusal;
    plan.adopt = Some(adopt);
    Ok(plan)
}

async fn managed_plan(mut plan: Plan, source: Source) -> Result<Plan, DispatchError> {
    plan.mode = MODE_MANAGE;
    if !platform_supported() {
        plan.supported = false;
        plan.reason = Some("One-click installs are for Windows and Linux in this version.");
        return Ok(plan);
    }
    let resolved = match source {
        Source::ClaudeManifest => claude_release().await?,
        Source::GitHubAsset { repo, asset, sums, tag_prefix } => github_release(repo, asset, sums, tag_prefix).await?,
        Source::NpmPlatform { launcher, platform } => npm_release(launcher, platform).await?,
    };
    plan.version = Some(resolved.version);
    plan.pin = Some(resolved.pin);
    plan.bytes = resolved.bytes;
    plan.source_host = Some(resolved.host);
    plan.url = Some(resolved.url);
    plan.kind = Some(resolved.kind);
    plan.file_name = resolved.file_name;
    let needed = plan.bytes.unwrap_or(0) * 2;
    if let (Some(free), true) = (plan.free_bytes, plan.bytes.is_some()) {
        if free < needed {
            plan.supported = false;
            plan.reason = Some("There is not enough free disk space for this download and its unpacked copy.");
        }
    }
    Ok(plan)
}

/// The version of a managed release from the publisher's own channel.
struct Release {
    version: String,
    pin: Pin,
    bytes: Option<u64>,
    host: &'static str,
    url: String,
    kind: Kind,
    file_name: Option<String>,
}

// ---------------------------------------------------------------------------
// The publishers

fn platform_key() -> &'static str {
    if cfg!(windows) {
        "win32-x64"
    } else {
        "linux-x64"
    }
}

async fn claude_release() -> Result<Release, DispatchError> {
    let client = client()?;
    let base = origin("downloads.claude.ai");
    let version = get_text(&client, &format!("{base}/claude-code-releases/stable"), MAX_META_BYTES).await?.trim().to_owned();
    if !retinue_runtime::safe_version_folder(&version) {
        return Err(publisher_error("The publisher's version could not be read."));
    }
    let manifest = get_json(&client, &format!("{base}/claude-code-releases/{version}/manifest.json")).await?;
    let entry = &manifest["platforms"][platform_key()];
    let binary = entry["binary"].as_str().filter(|name| retinue_runtime::safe_relative_entry(name)).ok_or_else(|| publisher_error("The publisher lists no build for this computer."))?;
    let checksum = entry["checksum"].as_str().filter(|hex| is_hex(hex)).ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
    let size = entry["size"].as_u64();
    if size.is_some_and(|bytes| bytes > MAX_DOWNLOAD_BYTES) {
        return Err(publisher_error("The publisher's download is larger than Retinue will fetch."));
    }
    let file_name = binary.rsplit(['/', '\\']).next().unwrap_or(binary).to_owned();
    Ok(Release {
        url: format!("{base}/claude-code-releases/{version}/{}/{binary}", platform_key()),
        version,
        pin: Pin { algorithm: "sha256", hex: checksum.to_ascii_lowercase() },
        bytes: size,
        host: "downloads.claude.ai",
        kind: Kind::File,
        file_name: Some(file_name),
    })
}

async fn github_release(repo: &'static str, asset_name: &'static str, sums_name: &'static str, tag_prefix: &'static str) -> Result<Release, DispatchError> {
    let client = client()?;
    let api = origin("api.github.com");
    let release = get_json(&client, &format!("{api}/repos/{repo}/releases/latest")).await?;
    let tag = release["tag_name"].as_str().ok_or_else(|| publisher_error("The publisher's release could not be read."))?;
    let version = tag.strip_prefix(tag_prefix).unwrap_or(tag).to_owned();
    if !retinue_runtime::safe_version_folder(&version) {
        return Err(publisher_error("The publisher's version could not be read."));
    }
    let assets = release["assets"].as_array().ok_or_else(|| publisher_error("The publisher's release could not be read."))?;
    let asset = assets.iter().find(|asset| asset["name"].as_str() == Some(asset_name)).ok_or_else(|| publisher_error("The publisher's release has no build for this computer."))?;
    let url = asset["browser_download_url"].as_str().ok_or_else(|| publisher_error("The publisher's release could not be read."))?.to_owned();
    let size = asset["size"].as_u64();
    if size.is_some_and(|bytes| bytes > MAX_DOWNLOAD_BYTES) {
        return Err(publisher_error("The publisher's download is larger than Retinue will fetch."));
    }
    // GitHub's own `digest` field is the publisher's checksum; else the release's
    // SHA256SUMS beside it.
    let pin = match asset["digest"].as_str().and_then(|digest| digest.strip_prefix("sha256:")) {
        Some(hex) if is_hex(hex) => Pin { algorithm: "sha256", hex: hex.to_ascii_lowercase() },
        _ => {
            let sums = assets.iter().find(|asset| asset["name"].as_str() == Some(sums_name)).ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
            let sums_url = sums["browser_download_url"].as_str().ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
            let text = get_text(&client, sums_url, MAX_META_BYTES).await?;
            let hex = sums_lookup(&text, asset_name).ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
            Pin { algorithm: "sha256", hex }
        }
    };
    let kind = if asset_name.ends_with(".zip") { Kind::Zip } else if asset_name.ends_with(".tar.gz") { Kind::TarGz } else { Kind::File };
    Ok(Release { url, version, pin, bytes: size, host: "api.github.com", kind, file_name: (kind == Kind::File).then(|| asset_name.to_owned()) })
}

async fn npm_release(launcher: &'static str, platform: &'static str) -> Result<Release, DispatchError> {
    let client = client()?;
    let registry = origin("registry.npmjs.org");
    let latest = get_json(&client, &format!("{registry}/{launcher}/latest")).await?;
    let version = latest["version"].as_str().ok_or_else(|| publisher_error("The publisher's version could not be read."))?.to_owned();
    if !retinue_runtime::safe_version_folder(&version) {
        return Err(publisher_error("The publisher's version could not be read."));
    }
    // The real binary is a platform package, pinned by the launcher's own
    // optionalDependencies (design 8.2, finding 1).
    let platform_version = latest["optionalDependencies"][platform].as_str().filter(|value| retinue_runtime::safe_version_folder(value)).unwrap_or(&version);
    let package = get_json(&client, &format!("{registry}/{platform}/{platform_version}")).await?;
    let integrity = package["dist"]["integrity"].as_str().ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
    let pin = integrity_pin(integrity).ok_or_else(|| publisher_error("The publisher publishes no checksum for this download."))?;
    let url = package["dist"]["tarball"].as_str().ok_or_else(|| publisher_error("The publisher's release could not be read."))?.to_owned();
    check_url(&url)?;
    // npm states an unpacked size, not the tarball's own, so the plan says the size is not stated rather than showing the wrong one.
    Ok(Release { url, version, pin, bytes: None, host: "registry.npmjs.org", kind: Kind::TarGz, file_name: None })
}

/// The version an owner-owned install should move to. npm publishes it for every
/// CLI Retinue can adopt; a failure is one fixed sentence.
async fn latest_version(row: &'static Row) -> Result<String, DispatchError> {
    let Some(package) = row.npm else {
        return Err(publisher_error("Retinue cannot check this coding agent's latest version."));
    };
    let client = client()?;
    let latest = get_json(&client, &format!("{}/{package}/latest", origin("registry.npmjs.org"))).await?;
    latest["version"].as_str().map(str::to_owned).ok_or_else(|| publisher_error("The publisher's version could not be read."))
}

// ---------------------------------------------------------------------------
// The network, under the allowlist

fn test_origin() -> Option<String> {
    TEST_ORIGIN.lock().ok().and_then(|origin| origin.clone())
}

/// The base for a publisher's host: the real one in production, the stub origin
/// in a test.
fn origin(host: &str) -> String {
    test_origin().unwrap_or_else(|| format!("https://{host}"))
}

/// One of the limits above, or a test's.
fn limit(production: Duration) -> Duration {
    #[cfg(test)]
    if let Some(limit) = *TEST_LIMIT.lock().unwrap() {
        return limit;
    }
    production
}

fn client() -> Result<reqwest::Client, DispatchError> {
    built(client_rules().timeout(limit(REQUEST_TIMEOUT)))
}

/// The client that fetches a coding agent itself, which is hundreds of megabytes.
fn download_client() -> Result<reqwest::Client, DispatchError> {
    built(client_rules().connect_timeout(DOWNLOAD_CONNECT_TIMEOUT).read_timeout(limit(DOWNLOAD_STALL_TIMEOUT)))
}

fn built(client: reqwest::ClientBuilder) -> Result<reqwest::Client, DispatchError> {
    client.build().map_err(|_| derr("internal", "The download client could not start.", StatusCode::INTERNAL_SERVER_ERROR))
}

fn client_rules() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if allowed_url(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("a redirect left the allowlisted hosts")
            }
        }))
        // No proxy: a publisher is reached directly, so no third party sees the
        // request and no environment value points somewhere else.
        .no_proxy()
}

/// HTTPS from a named host, and in a test the stub origin (never HTTPS). No
/// proxy: the builder above sets none, and reqwest reads no proxy here because
/// the environment's proxy variables are not consulted for these URLs.
pub(crate) fn allowed_url(url: &reqwest::Url) -> bool {
    if let Some(test) = test_origin() {
        if url.as_str().starts_with(&test) {
            return true;
        }
    }
    url.scheme() == "https" && url.host_str().is_some_and(|host| ALLOWED_HOSTS.contains(&host))
}

fn check_url(url: &str) -> Result<(), DispatchError> {
    let parsed = reqwest::Url::parse(url).map_err(|_| publisher_error("The publisher's address could not be read."))?;
    if allowed_url(&parsed) {
        Ok(())
    } else {
        Err(publisher_error("The publisher's download is not from an address Retinue accepts."))
    }
}

fn publisher_error(message: &'static str) -> DispatchError {
    derr("provider_error", message, StatusCode::BAD_GATEWAY)
}

/// One publisher answer as text, capped.
async fn get_text(client: &reqwest::Client, url: &str, cap: u64) -> Result<String, DispatchError> {
    check_url(url)?;
    let mut response = client.get(url).send().await.map_err(|_| derr("provider_unavailable", "Could not reach the publisher.", StatusCode::BAD_GATEWAY))?;
    if !response.status().is_success() {
        return Err(derr("provider_unavailable", "The publisher answered with an error.", StatusCode::BAD_GATEWAY));
    }
    let mut text = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| derr("provider_unavailable", "The publisher's answer stopped partway through.", StatusCode::BAD_GATEWAY))? {
        if text.len() as u64 + chunk.len() as u64 > cap {
            return Err(publisher_error("The publisher's answer was larger than Retinue reads."));
        }
        text.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

async fn get_json(client: &reqwest::Client, url: &str) -> Result<Value, DispatchError> {
    let text = get_text(client, url, MAX_META_BYTES).await?;
    serde_json::from_str(&text).map_err(|_| publisher_error("The publisher's answer could not be read."))
}

/// The hex digest a `SHA256SUMS` line gives for one file, either `<hex>  <name>`
/// or `<hex> *<name>`.
pub(crate) fn sums_lookup(text: &str, name: &str) -> Option<String> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hex), Some(file)) = (parts.next(), parts.next()) else { continue };
        if file.trim_start_matches('*') == name && is_hex(hex) && hex.len() == 64 {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

/// npm's `integrity` (`sha512-<base64>`, and sha256) as a [`Pin`]. The first
/// entry wins; npm lists the strongest first.
pub(crate) fn integrity_pin(integrity: &str) -> Option<Pin> {
    use base64::Engine as _;
    for entry in integrity.split_whitespace() {
        let Some((algorithm, value)) = entry.split_once('-') else { continue };
        let algorithm = match algorithm {
            "sha512" => "sha512",
            "sha256" => "sha256",
            _ => continue,
        };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(value) else { continue };
        let expected = if algorithm == "sha512" { 64 } else { 32 };
        if bytes.len() != expected {
            continue;
        }
        return Some(Pin { algorithm, hex: hex_encode(&bytes) });
    }
    None
}

fn is_hex(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && text.chars().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from_digit((byte >> 4) as u32, 16).unwrap_or('0'));
        out.push(char::from_digit((byte & 0xf) as u32, 16).unwrap_or('0'));
    }
    out
}

// ---------------------------------------------------------------------------
// Adopting the owner's own copy

// What installed the owner's copy, and the command that updates it. The rules
// follow T3 Code's maintenance resolver (`packages/provider-core/src/server/
// maintenanceResolver.ts` and each driver's own rule, read 4 December 2026):
// read the path PATH found, never the program a shim launches, and run the
// installer that owns it — npm, pnpm, bun, yarn, Volta, WinGet, or the CLI's
// own updater — or say in one sentence why Retinue will not.

const REFUSE_SYSTEM: &str = "This install belongs to a system-wide package manager; Retinue will not raise an admin prompt.";
const REFUSE_UNKNOWN: &str = "Retinue cannot tell what installed this coding agent. Update it the way you installed it, or choose Manage.";
const REFUSE_NPM_PREFIX: &str = "Retinue could not find npm's global folder for this install. Update it the way you installed it, or choose Manage.";

/// A path with forward slashes and in lower case, for matching. The original
/// stays untouched wherever a folder is handed to an installer.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_ascii_lowercase()
}

/// The file a Unix link points at (`~/.local/bin/claude` into
/// `~/.local/share/claude/versions/…`). Windows answers the path itself: its
/// verbatim `\\?\` form would match nothing, and these installers copy there.
fn real_path(found: &Path) -> PathBuf {
    #[cfg(unix)]
    if let Ok(real) = std::fs::canonicalize(found) {
        return real;
    }
    found.to_path_buf()
}

/// Who owns a copy found on PATH: `npm`, `pnpm`, `bun`, `yarn`, `volta`,
/// `winget`, `system`, or `own` (the CLI's own installer, or nothing Retinue
/// can name). Windows paths and Unix paths are read by the same rule.
pub(crate) fn classify(found: &Path) -> &'static str {
    let paths = [slashed(found), slashed(&real_path(found))];
    let any = |needles: &[&str]| paths.iter().any(|path| needles.iter().any(|needle| path.contains(needle)));
    if any(&["/.bun/bin/", "/.bun/install/global/"]) {
        "bun"
    } else if any(&["/appdata/local/pnpm/", "/.local/share/pnpm/", "/library/pnpm/", "/pnpm/global/"]) {
        "pnpm"
    } else if any(&["/.volta/bin/", "/appdata/local/volta/"]) {
        "volta"
    } else if any(&["/.config/yarn/global/", "/yarn/global/node_modules/", "/yarn/data/global/node_modules/", "/.yarn/bin/"]) {
        "yarn"
    } else if any(&["/appdata/roaming/npm/", "/.npm-global/", "/.nvm/", "/.fnm/", "/.local/share/fnm/"]) {
        "npm"
    } else if any(&["/microsoft/winget/"]) {
        "winget"
    } else if paths.iter().any(|path| {
        path.contains("/program files")
            || path.contains("/programdata/chocolatey/")
            || path.contains("/windows/system32")
            // On Linux a copy under /usr, /opt, /nix or /snap belongs to the
            // system package manager (or root); /var/lib covers a distro's own.
            || path.starts_with("/usr/")
            || path.starts_with("/opt/")
            || path.starts_with("/nix/store/")
            || path.starts_with("/snap/")
            || path.starts_with("/var/lib/")
    }) {
        "system"
    } else {
        "own"
    }
}

/// npm's global folder for an npm-owned copy: on Unix the `<prefix>` of
/// `<prefix>/lib/node_modules/<package>/` the link points into (else the folder
/// above `bin`), and on Windows the folder that holds the shim, which is the
/// prefix itself. `--prefix` sends the update to that copy, not to whichever
/// global folder the daemon's own npm would pick.
fn npm_prefix(found: &Path, package: &str) -> Option<PathBuf> {
    let real = real_path(found);
    let text = real.to_string_lossy().replace('\\', "/");
    let needle = format!("/lib/node_modules/{}/", package.to_ascii_lowercase());
    if let Some(index) = text.to_ascii_lowercase().rfind(&needle) {
        let prefix = &text[..index];
        if !prefix.to_ascii_lowercase().contains("/node_modules/") {
            return Some(PathBuf::from(if prefix.is_empty() { "/" } else { prefix }));
        }
    }
    let dir = found.parent()?;
    if cfg!(windows) {
        return Some(dir.to_path_buf());
    }
    if dir.file_name().is_some_and(|name| name == "bin") {
        return dir.parent().map(Path::to_path_buf);
    }
    None
}

/// The folder before `marker` in a path, keeping its own separators and case
/// (`C:` alone is drive-relative, so a root keeps its slash).
fn home_before(path: &Path, marker: &str) -> Option<String> {
    let text = path.to_string_lossy().into_owned();
    let index = text.replace('\\', "/").to_ascii_lowercase().find(marker)?;
    let home = &text[..index];
    let root = home.is_empty() || (home.len() == 2 && home.ends_with(':'));
    Some(text[..index + usize::from(root)].to_owned())
}

/// The CLI's own updater, only for the install its own installer made (T3 Code's
/// `requiresCommandPath`): a copy somewhere else is one that updater cannot see.
fn native_update(row: &Row, found: &Path) -> Option<Adopt> {
    let real = real_path(found);
    let candidates = [found, real.as_path()];
    let mut program_parent = found.parent().map(Path::to_path_buf);
    if program_parent.is_none() { program_parent = real.parent().map(Path::to_path_buf); }
    let run = |args: &[&str], env: Vec<(&'static str, Option<String>)>, extra: Vec<PathBuf>| {
        let mut watch = extra;
        if let Some(parent) = program_parent.clone() { watch.push(parent); }
        Adopt {
            program: found.to_path_buf(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env,
            refusal: None,
            watch,
        }
    };
    match row.provider {
        "claude" => {
            let is_native = candidates
                .iter()
                .map(|path| slashed(path))
                .any(|path| path.ends_with("/.local/bin/claude") || path.ends_with("/.local/bin/claude.exe") || path.contains("/.local/share/claude/") || path.contains("/claude/versions/"));
            if !is_native { return None; }
            // The native installer keeps its versions under `~/.local/share/claude`.
            let watch = candidates
                .iter()
                .filter_map(|path| home_before(path, "/.local/bin/").or_else(|| home_before(path, "/.local/share/claude/")))
                .map(|home| PathBuf::from(home).join(".local").join("share").join("claude"))
                .collect::<Vec<_>>();
            Some(run(&["update"], vec![], watch))
        }
        // `codex update` finds its install through CODEX_HOME. Watch only the
        // standalone package folder the updater writes, never all of CODEX_HOME
        // (a running Codex conversation writes its session files there).
        "codex" => candidates
            .iter()
            .find_map(|path| home_before(path, "/packages/standalone/"))
            .map(|home| {
                let watch = vec![PathBuf::from(&home).join("packages").join("standalone")];
                run(&["update"], vec![("CODEX_HOME", Some(home))], watch)
            }),
        // The curl installer's binary, named so OpenCode does not infer it; it
        // writes under $HOME/.opencode/bin, so HOME points at the copy it replaces.
        // Watch only that folder, not the rest of `.opencode` (sessions/cache).
        "opencode" => candidates.iter().find_map(|path| {
            let text = slashed(path);
            (text.ends_with("/.opencode/bin/opencode") || text.ends_with("/.opencode/bin/opencode.exe"))
                .then(|| home_before(path, "/.opencode/bin/"))
                .flatten()
                .map(|home| {
                    let watch = vec![PathBuf::from(&home).join(".opencode").join("bin")];
                    run(&["upgrade", "--method", "curl"], vec![("HOME", Some(home))], watch)
                })
        }),
        // `grok update` updates every install it made, npm's included. A script
        // install keeps its own home (`<home>/bin/grok` beside `<home>/downloads`).
        // npm 12 blocks the postinstall that moves the binary in unless allowed,
        // and a caller's npm user agent would steer a script install to npm.
        "grok" => {
            let name = real.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let dir = real.parent();
            let dir_name = dir.and_then(Path::file_name).map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let home = dir.and_then(Path::parent);
            let script = (dir_name == "downloads" && name.starts_with("grok-"))
                || (dir_name == "bin"
                    && ((name.starts_with("grok-") && name[5..].starts_with(|c: char| c.is_ascii_digit()))
                        || ((name == "grok" || name == "grok.exe") && home.is_some_and(|home| home.join("downloads").is_dir()))));
            let mut env = vec![("npm_config_allow_scripts", Some("@xai-official/grok".to_owned())), ("npm_config_user_agent", None)];
            let mut watch = Vec::new();
            if let (true, Some(home)) = (script, home) {
                env.push(("GROK_HOME", Some(home.to_string_lossy().into_owned())));
                watch.push(home.join("downloads"));
            }
            Some(run(&["update"], env, watch))
        }
        _ => None,
    }
}

/// A package manager's global install, through that manager found on PATH.
fn package_manager(tool: &'static str, args: Vec<String>, missing: &'static str, found: &Path) -> Adopt {
    // npm names its global folder with `--prefix`; that folder is what grows.
    // Other managers write around the global shim `found`, never the Node
    // install folder the manager program itself runs from.
    let prefix = args.windows(2).find(|pair| pair[0] == "--prefix").map(|pair| PathBuf::from(&pair[1]));
    match retinue_runtime::resolve_command(tool) {
        // A shim resolved to `node <script>` keeps its script first.
        Some(manager) => {
            let watch = prefix.or_else(|| found.parent().map(Path::to_path_buf)).into_iter().collect();
            Adopt { program: manager.executable, args: manager.args.into_iter().chain(args).collect(), env: vec![], refusal: None, watch }
        }
        None => Adopt { program: found.to_path_buf(), args: vec![], env: vec![], refusal: Some(missing), watch: vec![] },
    }
}

/// The command that updates the owner's own copy, or the one sentence saying why
/// Retinue will not run one. Never elevated, never machine-wide.
pub(crate) fn adopt_command(row: &Row, found: &Path) -> Adopt {
    let refuse = |sentence: &'static str| Adopt { program: found.to_path_buf(), args: vec![], env: vec![], refusal: Some(sentence), watch: vec![] };
    let latest = |package: &str| format!("{package}@latest");
    match classify(found) {
        "system" => refuse(REFUSE_SYSTEM),
        // A WinGet-owned link is updated by WinGet itself. Without a checked
        // package id Retinue will not guess one, so it says so.
        "winget" => match row.winget {
            Some(id) => match retinue_runtime::resolve_command("winget") {
                Some(winget) => Adopt { program: winget.executable, args: vec!["upgrade".into(), "--id".into(), id.into(), "--scope".into(), "user".into(), "--silent".into(), "--accept-package-agreements".into(), "--accept-source-agreements".into()], env: vec![], refusal: None, watch: vec![] },
                None => refuse("WinGet could not be found, so Retinue cannot update this install. Choose Manage instead."),
            },
            None => refuse("This install is managed by WinGet. Update it from WinGet; Retinue will not run another installer on it."),
        },
        _ if row.provider == "grok" => native_update(row, found).unwrap_or_else(|| refuse(REFUSE_UNKNOWN)),
        owner @ ("npm" | "pnpm" | "bun" | "yarn" | "volta") => {
            let Some(package) = row.npm else { return refuse(REFUSE_UNKNOWN) };
            match owner {
                "npm" => match npm_prefix(found, package) {
                    Some(prefix) => package_manager(
                        "npm",
                        vec!["install".into(), "-g".into(), "--prefix".into(), prefix.to_string_lossy().into_owned(), format!("--allow-scripts={package}"), latest(package)],
                        "npm could not be found, so Retinue cannot update this install. Choose Manage instead.",
                        found,
                    ),
                    None => refuse(REFUSE_NPM_PREFIX),
                },
                "pnpm" => package_manager("pnpm", vec!["add".into(), "-g".into(), latest(package)], "pnpm could not be found, so Retinue cannot update this install. Choose Manage instead.", found),
                "bun" => package_manager("bun", vec!["add".into(), "-g".into(), latest(package)], "bun could not be found, so Retinue cannot update this install. Choose Manage instead.", found),
                "yarn" => package_manager("yarn", vec!["global".into(), "add".into(), latest(package)], "yarn could not be found, so Retinue cannot update this install. Choose Manage instead.", found),
                _ => package_manager("volta", vec!["install".into(), latest(package)], "Volta could not be found, so Retinue cannot update this install. Choose Manage instead.", found),
            }
        }
        _ => native_update(row, found).unwrap_or_else(|| refuse(REFUSE_UNKNOWN)),
    }
}

/// Where an owner-owned update fetches from, in the words the card shows: the
/// registry when a package manager owns the copy, WinGet's own source when
/// WinGet does, and otherwise the provider's own release host. A card always
/// names a host, never "the publisher".
fn adopt_host(row: &Row, owner: &str) -> &'static str {
    match owner {
        "npm" | "pnpm" | "bun" | "yarn" | "volta" if row.provider != "grok" => "registry.npmjs.org",
        "winget" => "WinGet",
        _ => match (row.source, row.provider) {
            (Some(Source::ClaudeManifest), _) => "downloads.claude.ai",
            (Some(Source::GitHubAsset { .. }), _) => "api.github.com",
            (Some(Source::NpmPlatform { .. }), _) => "registry.npmjs.org",
            (None, "grok") => "x.ai",
            (None, _) => "the publisher",
        },
    }
}

// ---------------------------------------------------------------------------
// Starting an install

async fn install(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let provider = provider_param(p)?;
    if p["confirm"] != true {
        return Err(derr("invalid_argument", "Confirm the install first: runtime.install needs confirm: true.", StatusCode::BAD_REQUEST));
    }
    let plan = build_plan(st, provider).await?;
    if !plan.supported {
        return Err(derr("provider_unavailable", plan.reason.unwrap_or("This coding agent cannot be installed here."), StatusCode::CONFLICT));
    }
    let Some(version) = plan.version.clone() else {
        return Err(derr("provider_unavailable", "The publisher's version could not be read.", StatusCode::BAD_GATEWAY));
    };
    // Consent is bound to what the owner was shown: the version, and the first 12
    // hex characters of the digest. A publisher that moves the release between the
    // card and the click is a plan change, not an install.
    //
    // The one exception is `agents.<provider>.autoUpdate` with a consent already
    // stored for this same source host: then a caller may omit both, and the
    // daemon still installs only the version and digest its own plan just read.
    // The switch changes who sees a card, never what is checked.
    let shown = p["version"].as_str().is_some() || p["digestPrefix"].as_str().is_some();
    if !shown && !auto_update_allowed(st, &plan) {
        return Err(derr("invalid_argument", "runtime.install needs the version and digestPrefix the plan showed, or auto-update on for this source.", StatusCode::BAD_REQUEST));
    }
    if shown {
        if p["version"].as_str() != Some(version.as_str()) {
            return Err(derr("conflict", "The plan changed since it was shown. Review it again.", StatusCode::CONFLICT));
        }
        if let Some(pin) = plan.pin.as_ref() {
            let digest = p["digestPrefix"].as_str().unwrap_or("");
            if !digest.eq_ignore_ascii_case(&pin.prefix()) {
                return Err(derr("conflict", "The plan changed since it was shown. Review it again.", StatusCode::CONFLICT));
            }
        }
    }
    if plan.mode == MODE_ADOPT && plan.runs_turn {
        return Err(derr("conflict", "A bot is using this coding agent. Try again when its turn has finished.", StatusCode::CONFLICT));
    }
    if plan.mode == MODE_MANAGE {
        if let (Some(free), Some(bytes)) = (plan.free_bytes, plan.bytes) {
            if free < bytes.saturating_mul(2) {
                return Err(derr("conflict", "There is not enough free disk space for this download and its unpacked copy.", StatusCode::CONFLICT));
            }
        }
    }
    let job_id = match st.agent_install.start(provider, plan.mode, Some(version.clone()), plan.bytes.unwrap_or(0)) {
        Ok(id) => id,
        // One install per provider: a second click joins the first.
        Err(running) => return Ok(json!({"jobId": running, "provider": provider, "joined": true})),
    };
    record_consent(st, &plan)?;
    let state = st.clone();
    let job = job_id.clone();
    let mode = plan.mode;
    tokio::spawn(async move { run_job(state, job, plan).await });
    Ok(json!({"jobId": job_id, "provider": provider, "mode": mode, "version": version}))
}

/// `agents.<provider>.consent`: the version and digest the owner confirmed. With
/// `agents.<provider>.autoUpdate` off (the default) a later version needs its own
/// card; the installer writes this, never a client.
fn record_consent(st: &AppState, plan: &Plan) -> Result<(), DispatchError> {
    let consent = json!({
        "version": plan.version,
        "digest": plan.pin.as_ref().map(|pin| pin.hex.clone()),
        "sourceHost": plan.source_host,
        "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "autoUpdate": auto_update_on(st, plan.provider),
    });
    st.db.set_setting(&consent_key(plan.provider), &consent).map_err(|_| derr("internal", "The install could not be recorded.", StatusCode::INTERNAL_SERVER_ERROR))?;
    Ok(())
}

/// Whether a plan may be installed without the caller repeating the version and
/// digest: only when the owner turned `autoUpdate` on for this provider, and a
/// consent is already stored for the same source host. A different host always
/// needs its own card, whatever the switch says.
fn auto_update_allowed(st: &AppState, plan: &Plan) -> bool {
    if !plan.auto_update {
        return false;
    }
    let Some(host) = plan.source_host else { return false };
    let settings = st.db.settings().unwrap_or(Value::Null);
    settings[consent_key(plan.provider)]["sourceHost"].as_str() == Some(host)
}

fn status(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = p["jobId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "jobId is required", StatusCode::BAD_REQUEST))?;
    st.agent_install.with(id, Job::value).map(|job| json!({"job": job})).ok_or_else(|| derr("not_found", "That install is not known here.", StatusCode::NOT_FOUND))
}

fn cancel(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = p["jobId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "jobId is required", StatusCode::BAD_REQUEST))?;
    let signal = st.agent_install.cancel_signal(id).ok_or_else(|| derr("not_found", "That install is not known here.", StatusCode::NOT_FOUND))?;
    signal.store(true, Ordering::SeqCst);
    Ok(json!({"cancellationRequested": true}))
}

async fn remove(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let provider = provider_param(p)?.to_owned();
    if p["confirm"] != true {
        return Err(derr("invalid_argument", "Confirm removing the copy first: runtime.install.remove needs confirm: true.", StatusCode::BAD_REQUEST));
    }
    let _row = row_for(&provider).ok_or_else(|| derr("invalid_argument", "that coding agent is not one Retinue can install", StatusCode::BAD_REQUEST))?;
    if provider_has_running_turn(st, &provider).await {
        return Err(derr("conflict", "A bot is using this coding agent. Stop it before removing Retinue's copy.", StatusCode::CONFLICT));
    }
    let root = managed_root(st).ok_or_else(|| derr("unsupported", "Retinue has no data folder here.", StatusCode::CONFLICT))?;
    let folder = retinue_runtime::managed_folder(&root, &provider);
    if !folder.is_dir() {
        return Err(derr("not_found", "Retinue did not install this coding agent.", StatusCode::NOT_FOUND));
    }
    // The receipt first: discovery stops using the copy before anything is deleted.
    let _ = std::fs::remove_file(folder.join(retinue_runtime::MANAGED_RECEIPT));
    let mut kept = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if std::fs::remove_dir_all(&path).is_err() {
                kept.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    // The provider folder itself goes once nothing is left in it; a folder that is
    // still in use stays, and the next remove or sweep finishes the job.
    if kept.is_empty() {
        let _ = std::fs::remove_dir_all(&folder);
    }
    rescan(st).await;
    Ok(json!({"removed": true, "provider": provider, "kept": kept}))
}

// ---------------------------------------------------------------------------
// The version check (3 December 2026)
//
// The owner's request: a line above the section says which CLIs have a newer
// release, and one button updates them all. This is the read behind that line.
// It only ever *reports*; `runtime.install` still does every install, with the
// same consent, receipt and events.

/// `runtime.updates.check`: reads every installed provider's release data now.
/// A provider that cannot be asked is left out of the answer, never reported as
/// up to date, and a provider with nothing installed is never listed.
pub(crate) async fn check_all(st: &AppState) -> Value {
    let mut set = tokio::task::JoinSet::new();
    let limit = Arc::new(tokio::sync::Semaphore::new(CHECK_CONCURRENCY));
    for row in ROWS.iter() {
        let state = st.clone();
        let limit = limit.clone();
        let provider = row.provider;
        set.spawn(async move {
            let Ok(_permit) = limit.acquire_owned().await else { return None };
            tokio::time::timeout(CHECK_TIMEOUT, check_one(&state, provider)).await.ok().flatten()
        });
    }
    let mut rows = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok(Some(row)) = joined {
            rows.push(row);
        }
    }
    // A stable order, so the line above the section does not reshuffle itself.
    rows.sort_by_key(|row| row.provider.clone());
    let checked_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let value = st.agent_install.store_updates(checked_at, rows.clone());
    st.emit(UPDATES_EVENT, json!({"count": rows.len()})).await;
    value
}

/// One provider, or `None` when it is not installed, is already current, or
/// cannot be asked. A failure is never "up to date".
async fn check_one(st: &AppState, provider: &str) -> Option<UpdateRow> {
    let row = row_for(provider)?;
    let plan = build_plan(st, provider).await.ok()?;
    if plan.mode == MODE_LINK {
        // No download and no installer Retinue can run: npm may still say a
        // newer release exists. The row says `no_source` and the window offers
        // the provider's page.
        let installed = installed_version_of(provider).await?;
        let latest = latest_version(row).await.ok()?;
        if !is_newer(&latest, Some(&installed)) {
            return None;
        }
        return Some(UpdateRow {
            provider: row.provider.to_owned(),
            display_name: row.display_name,
            installed,
            latest,
            mode: MODE_LINK,
            can_update: false,
            blocked: Some(BLOCKED_NO_SOURCE),
            reason: None,
            host: row.npm.map(|_| "registry.npmjs.org".to_owned()),
            digest_prefix: None,
        });
    }
    let latest = plan.version.clone()?;
    let installed = if plan.mode == MODE_MANAGE { plan.installed_version.clone() } else { installed_version_of(provider).await }?;
    if !is_newer(&latest, Some(&installed)) {
        return None;
    }
    let host = plan.source_host.map(str::to_owned);
    let blocked = if !plan.supported {
        Some(BLOCKED_UNSUPPORTED)
    } else if plan.runs_turn {
        // An install waits for an idle provider (design 8.6); the same rule the
        // one-button update follows below.
        Some(BLOCKED_RUNNING_TURN)
    } else if host.is_none() || host.as_deref() != consented_host(st, provider).as_deref() {
        // Nothing has been confirmed for this source host yet, so this one still
        // needs its own card. A host the owner already updated from passes.
        Some(BLOCKED_CONSENT)
    } else {
        None
    };
    Some(UpdateRow {
        provider: row.provider.to_owned(),
        display_name: row.display_name,
        installed,
        latest,
        mode: plan.mode,
        can_update: plan.supported,
        blocked,
        reason: plan.reason,
        host,
        digest_prefix: plan.pin.as_ref().map(Pin::prefix),
    })
}

/// The source host the owner has already consented to for this provider, from
/// the record `runtime.install` writes. Never the auto-update switch: that
/// decides who sees a card, not whether one was seen.
fn consented_host(st: &AppState, provider: &str) -> Option<String> {
    st.db.settings().ok()?.get(consent_key(provider))?["sourceHost"].as_str().map(str::to_owned)
}

/// `runtime.updates.installAll`: every listed update that can be installed, one
/// after another through the existing install path. A provider with a running
/// turn, or with no consent for the host it would download from, is skipped and
/// named; the window shows that provider's own consent card. A second call while
/// one runs answers `{joined: true}`.
async fn install_all(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    if p["confirm"] != true {
        return Err(derr("invalid_argument", "Confirm the updates first: runtime.updates.installAll needs confirm: true.", StatusCode::BAD_REQUEST));
    }
    if !st.agent_install.begin_install_all() {
        return Ok(json!({"joined": true}));
    }
    let mut started = Vec::new();
    let mut skipped = Vec::new();
    let mut queue = Vec::new();
    for row in st.agent_install.update_rows().into_iter().filter(|row| row.can_update) {
        let reason = if provider_has_running_turn(st, &row.provider).await {
            Some(BLOCKED_RUNNING_TURN)
        } else if row.host.is_none() || row.host.as_deref() != consented_host(st, &row.provider).as_deref() {
            Some(BLOCKED_CONSENT)
        } else {
            None
        };
        if let Some(reason) = reason {
            skipped.push(json!({"provider": row.provider, "reason": reason}));
            continue;
        }
        started.push(row.provider.clone());
        queue.push(row);
    }
    if queue.is_empty() {
        st.agent_install.end_install_all();
        return Ok(json!({"started": started, "skipped": skipped}));
    }
    let state = st.clone();
    // The reply names the whole run; the installs themselves continue after it,
    // because a download can take minutes. Each one is the same `runtime.install`
    // call a consent card makes, with the version and digest this check read.
    tokio::spawn(async move {
        for row in queue {
            let mut params = json!({"provider": row.provider, "confirm": true, "version": row.latest});
            if let Some(digest) = row.digest_prefix.clone() {
                params["digestPrefix"] = json!(digest);
            }
            match install(&state, &params).await {
                Ok(reply) => {
                    if let Some(job) = reply["jobId"].as_str() {
                        state.agent_install.wait(job, INSTALL_ALL_WAIT).await;
                    }
                }
                // The publisher moved the release between the check and the click,
                // or a provider stopped being installable. It stays listed; the
                // re-check at the end of the run shows the truth.
                Err(_) => diagnostics::record_failure("agent_install", "install_all_refused"),
            }
        }
        let _ = check_all(&state).await;
        state.agent_install.end_install_all();
    });
    Ok(json!({"started": started, "skipped": skipped}))
}

// ---------------------------------------------------------------------------
// Running the job

async fn run_job(st: AppState, id: String, plan: Plan) {
    let outcome = tokio::time::timeout(INSTALL_LIMIT, async {
        match plan.mode {
            MODE_ADOPT => adopt(&st, &id, &plan).await,
            _ => managed(&st, &id, &plan).await,
        }
    })
    .await;
    match outcome {
        Ok(Ok(())) => {
            // The owner's own package manager may have added or moved the CLI in
            // the user's PATH, so read it again before the next turn resolves
            // one (T3 Code #28714, 14 December 2026). A managed install has
            // already rescanned the roster through `rescan`.
            refresh_path_after_install();
            if let Some(value) = st.agent_install.update(&id, |job| enter_phase(job, "done")) {
                announce(&st, value).await;
            }
        }
        Ok(Err(Failure::Cancelled)) => {
            if let Some(value) = st.agent_install.update(&id, |job| { enter_phase(job, "cancelled"); job.error = Some("The install was cancelled. Nothing was changed.".into()); }) {
                announce(&st, value).await;
            }
        }
        Ok(Err(Failure::Message(message))) => {
            diagnostics::record_failure("agent_install", "failed");
            if let Some(value) = st.agent_install.update(&id, |job| { enter_phase(job, "failed"); job.error = Some(message.into()); }) {
                announce(&st, value).await;
            }
        }
        Ok(Err(Failure::NoProgress)) => {
            diagnostics::record_failure("agent_install", "failed");
            if let Some(value) = st.agent_install.update(&id, |job| { enter_phase(job, "failed"); job.error = Some("The update made no progress for 5 minutes and was stopped.".into()); }) {
                announce(&st, value).await;
            }
        }
        Err(_) => {
            diagnostics::record_failure("agent_install", "timeout");
            if let Some(value) = st.agent_install.update(&id, |job| { enter_phase(job, "failed"); job.error = Some("The install took longer than 30 minutes and was stopped.".into()); }) {
                announce(&st, value).await;
            }
        }
    }
    // A conversation still on the old version keeps its folder: Linux would let it go from
    // under a running program. The next install or start removes it.
    if let Some(root) = managed_root(&st) {
        if !st.sessions.lock().await.values().any(|session| session.runtime.provider == plan.provider) {
            sweep_provider(&root, plan.provider);
        }
    }
}

/// A job's one event: provider, phase, version, bytes, the installer's latest
/// line, and the same live-progress fields as the job value (timestamps, percent,
/// rate, stall flag and the cleaned tail of its log). No URL, no path outside
/// `<data>`. The event is `drop` in `tiers.json`: it never leaves this machine.
async fn announce(st: &AppState, job: Value) {
    st.emit(EVENT, json!({
        "provider": job["provider"],
        "phase": job["phase"],
        "version": job["version"],
        "bytesDone": job["bytesDone"],
        "bytesTotal": job["bytesTotal"],
        "line": job["line"],
        "startedAt": job["startedAt"],
        "phaseStartedAt": job["phaseStartedAt"],
        "lastActivityAt": job["lastActivityAt"],
        "percent": job["percent"],
        "bytesPerSecond": job["bytesPerSecond"],
        "stalled": job["stalled"],
        "log": job["log"],
    }))
    .await;
}

enum Failure {
    Cancelled,
    Message(&'static str),
    /// The updater made no progress for five minutes and its tree was stopped.
    /// `adopt` checks the installed version before choosing the sentence.
    NoProgress,
}

impl Failure {
    fn from_dispatch(error: DispatchError) -> Self {
        // Only this module's own fixed sentences leave the job; a publisher's
        // text never does.
        let _ = error;
        Failure::Message("The publisher's address could not be read. Nothing was installed.")
    }
}

/// Moves to a phase and dates that move; a repeated call for the same phase
/// leaves `phaseStartedAt` alone.
fn enter_phase(job: &mut Job, phase: &'static str) {
    if job.phase != phase {
        job.phase = phase;
        job.phase_started_at = Utc::now();
    }
}

fn set_phase(st: &AppState, id: &str, phase: &'static str, line: Option<String>) -> Option<Value> {
    st.agent_install.update(id, |job| {
        enter_phase(job, phase);
        if line.is_some() {
            job.line = line;
        }
    })
}

/// A progress update that is sent at most four times a second; the state is
/// always kept for `runtime.install.status`.
async fn progress(st: &AppState, id: &str, done: u64, total: u64) {
    if let Some(value) = st.agent_install.update_progress(id, false, |job| job.bytes_received(done, total)) {
        announce(st, value).await;
    }
}

// ---------------------------------------------------------------------------
// Manage: download, check, unpack, publish

async fn managed(st: &AppState, id: &str, plan: &Plan) -> Result<(), Failure> {
    let Some(folder) = managed_root(st).map(|root| retinue_runtime::managed_folder(&root, plan.provider)) else {
        return Err(Failure::Message("Retinue has no data folder here."));
    };
    let staging = folder.join("staging").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&staging).map_err(|_| Failure::Message("The install folder could not be created."))?;
    let _ = sandbox::restrict(&staging, true);
    let outcome = stage(st, id, plan, &folder, &staging).await;
    // Any failure, a cancel and any timeout leave the staging folder behind, and a
    // success leaves nothing in it once the version folder is renamed into place.
    // Either way it goes now; an in-use file is left for the sweep.
    let _ = std::fs::remove_dir_all(&staging);
    outcome
}

async fn stage(st: &AppState, id: &str, plan: &Plan, folder: &Path, staging: &Path) -> Result<(), Failure> {
    let (Some(url), Some(pin), Some(kind), Some(version)) = (plan.url.as_deref(), plan.pin.as_ref(), plan.kind, plan.version.as_deref()) else {
        return Err(Failure::Message("The publisher's answer could not be read."));
    };
    let download = staging.join("file.part");
    if let Some(value) = set_phase(st, id, "downloading", None) {
        announce(st, value).await;
    }
    download_to(st, id, url, pin, plan.bytes, &download).await?;
    if let Some(value) = set_phase(st, id, "checking", None) {
        announce(st, value).await;
    }
    if let Some(value) = set_phase(st, id, "installing", None) {
        announce(st, value).await;
    }
    let unpacked = staging.join("unpacked");
    std::fs::create_dir_all(&unpacked).map_err(|_| Failure::Message("The install folder could not be created."))?;
    let entry_name = extract(&download, kind, &unpacked, plan.entries, plan.file_name.as_deref()).map_err(Failure::Message)?;
    let relative = entry_name.clone();
    publish(st, id, plan, folder, staging, &unpacked, &relative, version, pin).await
}

/// Streams the download, hashing as it goes, and compares the digest before
/// anything is unpacked.
async fn download_to(st: &AppState, id: &str, url: &str, pin: &Pin, expected: Option<u64>, path: &Path) -> Result<(), Failure> {
    check_url(url).map_err(Failure::from_dispatch)?;
    let client = download_client().map_err(Failure::from_dispatch)?;
    let mut response = client.get(url).send().await.map_err(|_| Failure::Message("Could not reach the publisher. Nothing was installed."))?;
    if !response.status().is_success() {
        return Err(Failure::Message("The publisher answered with an error. Nothing was installed."));
    }
    let total = response.content_length().or(expected).unwrap_or(0);
    if total > MAX_DOWNLOAD_BYTES {
        return Err(Failure::Message("The publisher's download is larger than Retinue will fetch. Nothing was installed."));
    }
    let Some(mut hasher) = Hasher::new(pin.algorithm) else {
        return Err(Failure::Message("The publisher's checksum type is not one Retinue checks."));
    };
    let file = std::fs::File::create(path).map_err(|_| Failure::Message("The download could not be written."))?;
    let mut file = std::io::BufWriter::new(file);
    use std::io::Write as _;
    let mut done: u64 = 0;
    let mut tick = tokio::time::interval(WATCH_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stalled_sent = false;
    loop {
        if cancel_requested(st, id) {
            return Err(Failure::Cancelled);
        }
        tokio::select! {
            chunk = response.chunk() => {
                let chunk = match chunk {
                    Ok(Some(chunk)) => chunk,
                    Ok(None) => break,
                    Err(_) => return Err(Failure::Message("The download stopped before it finished. Nothing was installed.")),
                };
                done += chunk.len() as u64;
                if done > MAX_DOWNLOAD_BYTES {
                    return Err(Failure::Message("The publisher's download is larger than Retinue will fetch. Nothing was installed."));
                }
                hasher.update(&chunk);
                if file.write_all(&chunk).is_err() {
                    return Err(Failure::Message("The download could not be written."));
                }
                progress(st, id, done, total).await;
            }
            _ = tick.tick() => {
                if cancel_requested(st, id) {
                    return Err(Failure::Cancelled);
                }
                let stalled = st.agent_install.with(id, |job| job.stalled(Instant::now())).unwrap_or(false);
                if stalled != stalled_sent {
                    stalled_sent = stalled;
                    if let Some(value) = st.agent_install.update_progress(id, true, |_| {}) {
                        announce(st, value).await;
                    }
                }
            }
        }
    }
    if let Err(error) = file.flush() {
        let _ = error;
        return Err(Failure::Message("The download could not be written."));
    }
    if let (Some(expected), Some(actual)) = (expected, Some(done)) {
        if expected != actual {
            return Err(Failure::Message("The download is a different size than the publisher listed. Nothing was installed."));
        }
    }
    progress(st, id, done, total.max(done)).await;
    if hasher.finish_hex() != pin.hex.to_ascii_lowercase() {
        return Err(Failure::Message("The download did not match the publisher's checksum. Nothing was installed."));
    }
    Ok(())
}

fn cancel_requested(st: &AppState, id: &str) -> bool {
    st.agent_install.cancel_signal(id).is_some_and(|signal| signal.load(Ordering::SeqCst))
}

/// The digest computed while the bytes stream.
enum Hasher {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hasher {
    fn new(algorithm: &str) -> Option<Self> {
        match algorithm {
            "sha256" => Some(Hasher::Sha256(Sha256::new())),
            "sha512" => Some(Hasher::Sha512(Sha512::new())),
            _ => None,
        }
    }
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Hasher::Sha256(hasher) => hasher.update(bytes),
            Hasher::Sha512(hasher) => hasher.update(bytes),
        }
    }
    fn finish_hex(self) -> String {
        match self {
            Hasher::Sha256(hasher) => hex_encode(&hasher.finalize()),
            Hasher::Sha512(hasher) => hex_encode(&hasher.finalize()),
        }
    }
}

/// Unpacks an archive into `into` and answers the extracted executable's relative
/// path. Every entry is joined, canonicalised and refused if it leaves `into`; a
/// symlink, a hard link and an absolute or `..` name are refused; a total size cap
/// applies. No script from an archive is ever run.
pub(crate) fn extract(archive: &Path, kind: Kind, into: &Path, entries: &[&str], file_name: Option<&str>) -> Result<String, &'static str> {
    match kind {
        Kind::File => {
            let name = file_name.ok_or("The publisher's answer could not be read.")?;
            let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
            if !retinue_runtime::safe_relative_entry(name) {
                return Err("The publisher's answer could not be read.");
            }
            let target = into.join(name);
            std::fs::rename(archive, &target).or_else(|_| std::fs::copy(archive, &target).map(|_| ())).map_err(|_| "The install folder could not be written.")?;
            Ok(name.to_owned())
        }
        Kind::Zip => extract_zip(archive, into, entries),
        Kind::TarGz => extract_tar_gz(archive, into, entries),
    }
}

fn extract_zip(archive: &Path, into: &Path, entries: &[&str]) -> Result<String, &'static str> {
    let file = std::fs::File::open(archive).map_err(|_| "The download could not be read.")?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| "The download is not an archive Retinue can unpack.")?;
    let mut total: u64 = 0;
    let mut found: Option<String> = None;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|_| "The download is not an archive Retinue can unpack.")?;
        let raw = entry.name().to_owned();
        let relative = safe_entry_name(&raw).ok_or("The archive holds a folder that leaves the install folder. Nothing was installed.")?;
        if entry.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            return Err("The archive holds a link, which Retinue does not unpack. Nothing was installed.");
        }
        if relative.is_empty() || raw.ends_with('/') {
            std::fs::create_dir_all(into.join(&relative)).map_err(|_| "The install folder could not be written.")?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED_BYTES {
            return Err("The archive is larger than Retinue unpacks. Nothing was installed.");
        }
        let target = into.join(&relative);
        let parent = target.parent().ok_or("The archive holds a folder that leaves the install folder. Nothing was installed.")?;
        std::fs::create_dir_all(parent).map_err(|_| "The install folder could not be written.")?;
        let canonical_parent = std::fs::canonicalize(parent).map_err(|_| "The install folder could not be written.")?;
        let canonical_into = std::fs::canonicalize(into).map_err(|_| "The install folder could not be written.")?;
        if !canonical_parent.starts_with(&canonical_into) {
            return Err("The archive holds a folder that leaves the install folder. Nothing was installed.");
        }
        let mut out = std::fs::File::create(&target).map_err(|_| "The install folder could not be written.")?;
        std::io::copy(&mut entry, &mut out).map_err(|_| "The archive could not be unpacked.")?;
        if found.is_none() && matches_entry(&target, entries) {
            found = Some(relative);
        }
    }
    found.ok_or("The download did not contain the coding agent. Nothing was installed.")
}

fn extract_tar_gz(archive: &Path, into: &Path, entries: &[&str]) -> Result<String, &'static str> {
    let file = std::fs::File::open(archive).map_err(|_| "The download could not be read.")?;
    let mut tar = flate2::read::GzDecoder::new(file);
    let mut total: u64 = 0;
    let mut found: Option<String> = None;
    let canonical_into = std::fs::canonicalize(into).map_err(|_| "The install folder could not be written.")?;
    loop {
        let mut header = [0u8; 512];
        match tar.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err("The archive could not be unpacked."),
        }
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        let name = tar_name(&header);
        let size = tar_size(&header).ok_or("The archive could not be unpacked.")?;
        let typeflag = header[156];
        let padded = size.div_ceil(512) * 512;
        match typeflag {
            b'0' | 0 | b'5' => {}
            // A directory is a file kind to us; everything else (a symbolic link,
            // a hard link, a device) is refused outright.
            b'1' | b'2' => return Err("The archive holds a link, which Retinue does not unpack. Nothing was installed."),
            _ => {
                skip_bytes(&mut tar, padded).map_err(|_| "The archive could not be unpacked.")?;
                continue;
            }
        }
        let relative = safe_entry_name(&name).ok_or("The archive holds a folder that leaves the install folder. Nothing was installed.")?;
        if relative.is_empty() || typeflag == b'5' {
            skip_bytes(&mut tar, padded).map_err(|_| "The archive could not be unpacked.")?;
            std::fs::create_dir_all(into.join(&relative)).map_err(|_| "The install folder could not be written.")?;
            continue;
        }
        total = total.saturating_add(size);
        if total > MAX_UNPACKED_BYTES {
            return Err("The archive is larger than Retinue unpacks. Nothing was installed.");
        }
        let target = into.join(&relative);
        let parent = target.parent().ok_or("The archive holds a folder that leaves the install folder. Nothing was installed.")?;
        std::fs::create_dir_all(parent).map_err(|_| "The install folder could not be written.")?;
        let canonical_parent = std::fs::canonicalize(parent).map_err(|_| "The install folder could not be written.")?;
        if !canonical_parent.starts_with(&canonical_into) {
            return Err("The archive holds a folder that leaves the install folder. Nothing was installed.");
        }
        let mut out = std::fs::File::create(&target).map_err(|_| "The install folder could not be written.")?;
        let mut remaining = size;
        let mut buffer = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let want = remaining.min(buffer.len() as u64) as usize;
            tar.read_exact(&mut buffer[..want]).map_err(|_| "The archive could not be unpacked.")?;
            std::io::Write::write_all(&mut out, &buffer[..want]).map_err(|_| "The install folder could not be written.")?;
            remaining -= want as u64;
        }
        skip_bytes(&mut tar, padded - size).map_err(|_| "The archive could not be unpacked.")?;
        if found.is_none() && matches_entry(&target, entries) {
            found = Some(relative);
        }
    }
    found.ok_or("The download did not contain the coding agent. Nothing was installed.")
}

fn skip_bytes(reader: &mut impl Read, count: u64) -> std::io::Result<()> {
    let mut remaining = count;
    let mut buffer = [0u8; 1024];
    while remaining > 0 {
        let want = remaining.min(buffer.len() as u64) as usize;
        reader.read_exact(&mut buffer[..want])?;
        remaining -= want as u64;
    }
    Ok(())
}

/// A tar entry's name: the ustar `prefix` plus `name`, when it is a ustar header.
fn tar_name(header: &[u8; 512]) -> String {
    let field = |start: usize, end: usize| -> String {
        let bytes = &header[start..end];
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    };
    let name = field(0, 100);
    if header[257..262] == *b"ustar" {
        let prefix = field(345, 500);
        if !prefix.is_empty() {
            return format!("{prefix}/{name}");
        }
    }
    name
}

fn tar_size(header: &[u8; 512]) -> Option<u64> {
    let bytes = &header[124..136];
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
    let text = std::str::from_utf8(&bytes[..end]).ok()?.trim();
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

/// An entry name as a relative path inside the staging folder. Empty for `.`, and
/// `None` for anything absolute, with a drive or with `..`.
pub(crate) fn safe_entry_name(raw: &str) -> Option<String> {
    let normalised = raw.replace('\\', "/");
    let trimmed = normalised.trim_start_matches("./");
    if trimmed.is_empty() || trimmed == "." {
        return Some(String::new());
    }
    if trimmed.len() > 400 || trimmed.starts_with('/') || trimmed.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for part in trimmed.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\0') {
            return None;
        }
        parts.push(part);
    }
    let joined = parts.join("/");
    if joined.is_empty() || Path::new(&joined).is_absolute() || Path::new(&joined).components().any(|component| !matches!(component, Component::Normal(_))) {
        return None;
    }
    Some(joined)
}

fn matches_entry(target: &Path, entries: &[&str]) -> bool {
    let Some(name) = target.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()) else { return false };
    entries.iter().any(|candidate| candidate.eq_ignore_ascii_case(&name))
}

// ---------------------------------------------------------------------------
// Publishing a version folder, and the receipt

#[allow(clippy::too_many_arguments)]
async fn publish(st: &AppState, id: &str, plan: &Plan, folder: &Path, staging: &Path, unpacked: &Path, relative: &str, version: &str, pin: &Pin) -> Result<(), Failure> {
    let target = folder.join(version);
    let provider_root = folder.parent().unwrap_or(folder);
    if target.exists() {
        // Repair only: a folder the receipt does not name is an interrupted
        // install, and is replaced. One the receipt names is already installed.
        if retinue_runtime::managed_entry(provider_root, plan.provider).is_some_and(|entry| entry.version == version) {
            return Err(Failure::Message("That version is already installed."));
        }
        std::fs::remove_dir_all(&target).map_err(|_| Failure::Message("The previous folder could not be replaced. Nothing was installed."))?;
    }
    let executable = unpacked.join(relative);
    if !executable.is_file() {
        return Err(Failure::Message("The download did not contain the coding agent. Nothing was installed."));
    }
    let had_one = retinue_runtime::managed_entry(provider_root, plan.provider).is_some();
    let bytes = std::fs::metadata(&executable).map(|metadata| metadata.len()).unwrap_or(0);
    // A version folder is never launched until the receipt names it, and the
    // receipt is written after the rename, through a temp file.
    std::fs::rename(unpacked, &target).map_err(|_| Failure::Message("The install folder could not be written."))?;
    make_executable(&target.join(relative));
    let _ = std::fs::remove_dir_all(staging.join("file.part"));
    // It answers `--version` from where it will live before the receipt names it: until
    // then the version the owner has is the current one, and stays.
    if !starts(&target.join(relative)).await {
        let _ = std::fs::remove_dir_all(&target);
        return Err(Failure::Message(if had_one { "The new version did not start on this computer, so it was removed. The version you have is unchanged." } else { "The download did not start on this computer, so it was removed. Nothing was installed." }));
    }
    let receipt = json!({
        "version": version,
        "entry": relative,
        "digest": pin.hex,
        "bytes": bytes,
        "installedAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "sourceHost": plan.source_host,
    });
    write_receipt(folder, &receipt)?;
    if let Some(value) = st.agent_install.update(id, |job| { job.bytes_done = job.bytes_total; }) {
        announce(st, value).await;
    }
    // The new copy is current: rescan, then let any idle session of this
    // provider go so its next process is the new version. A running turn is left
    // alone and keeps the old one until it ends (design 8.6).
    rescan(st).await;
    close_idle_sessions(st, plan.provider).await;
    Ok(())
}

/// The publisher's binary is not run until it is executable, and an archive
/// does not carry the owner's execute bit through this crate's own unpacker. On
/// Unix the installed file is made `0755`; Windows has no such bit, and a test
/// proves the decision rather than the mode.
pub(crate) fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            let mut permissions = metadata.permissions();
            permissions.set_mode(metadata.permissions().mode() | 0o755);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// `current.json`, temp-and-rename. The receipt is the only thing discovery reads,
/// so a half-written one is never visible.
fn write_receipt(folder: &Path, receipt: &Value) -> Result<(), Failure> {
    std::fs::create_dir_all(folder).map_err(|_| Failure::Message("The install folder could not be written."))?;
    let temp = folder.join(format!("{}.tmp", retinue_runtime::MANAGED_RECEIPT));
    let path = folder.join(retinue_runtime::MANAGED_RECEIPT);
    std::fs::write(&temp, receipt.to_string()).map_err(|_| Failure::Message("The install could not be recorded."))?;
    let _ = sandbox::restrict(&temp, false);
    std::fs::rename(&temp, &path).map_err(|_| Failure::Message("The install could not be recorded."))?;
    Ok(())
}

/// Whether a freshly unpacked coding agent runs here at all. Twice, because the first
/// start of a new file can be slow while the system scans it.
async fn starts(executable: &Path) -> bool {
    // The tests' downloads are stubs no system can start, except where one is about this.
    #[cfg(test)]
    if std::fs::read(executable).is_ok_and(|bytes| !bytes.starts_with(b"#!")) { return true; }
    retinue_runtime::answers_version(executable).await || retinue_runtime::answers_version(executable).await
}

/// The rescan after a copy is published or removed: discovery, the catalog and one
/// `runtime.changed`.
///
/// A test's stub origin means "no real network and no real CLIs", so the rescan is
/// skipped there: it would probe this machine's own installs, and no test may.
async fn rescan(st: &AppState) {
    if test_origin().is_none() {
        refresh_path_after_install();
        crate::refresh_runtime_discovery_now(st).await;
    }
}

/// The PATH read that precedes a rescan or follows an adopted update. Skipped
/// under a test's stub origin for the same reason the scan is: it is this
/// machine's own environment, and no test may read it.
fn refresh_path_after_install() {
    if test_origin().is_none() {
        // A CLI that the install added to the user's PATH is invisible to this
        // process until the path is read again (T3 Code #28714, 14 December 2026).
        crate::runtimes::refresh_user_path();
    }
}

/// Closes this provider's idle sessions, so their shared adapter process exits and
/// the next one starts the new version. A session with a running turn, or with work
/// it left in the background, is left.
pub(crate) async fn close_idle_sessions(st: &AppState, provider: &str) {
    let idle: Vec<String> = {
        let active = st.active_turns.lock().await;
        let sessions = st.sessions.lock().await;
        sessions.iter().filter(|(id, session)| session.runtime.provider == provider && !active.contains_key(*id)).map(|(id, _)| id.clone()).collect()
    };
    for id in idle {
        // It moves to the new version when its background work is over.
        if crate::sessions::holds_background_work(st, &id).await { continue; }
        let _ = crate::close_if_idle(st, &id).await;
    }
}

/// At daemon start and after each install: remove every version folder but the
/// current one, and any staging folder left by a crash. An in-use file is left
/// alone and reported, never forced.
pub(crate) fn sweep_at_startup(st: &AppState) {
    let Some(root) = managed_root(st) else { return };
    let Ok(providers) = std::fs::read_dir(&root) else { return };
    for entry in providers.flatten() {
        if entry.path().is_dir() {
            sweep_provider(&root, &entry.file_name().to_string_lossy());
        }
    }
}

/// The same sweep for one provider, which is what a finished install does: another
/// provider's install may be in flight beside it.
pub(crate) fn sweep_provider(root: &Path, provider: &str) {
    let folder = retinue_runtime::managed_folder(root, provider);
    let keep: Vec<String> = retinue_runtime::managed_entry(root, provider).map(|entry| entry.version).into_iter().collect();
    let _ = sweep_versions(&folder, &keep);
    let _ = std::fs::remove_dir_all(folder.join("staging"));
}

/// Removes every version folder whose name is not kept, and any stray file. The
/// names that could not be removed come back, so a caller can say so.
pub(crate) fn sweep_versions(folder: &Path, keep: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let Ok(entries) = std::fs::read_dir(folder) else { return kept };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.path().is_dir() || name == "staging" || keep.iter().any(|kept| kept == &name) {
            continue;
        }
        // A folder whose files are in use cannot go yet; the next start retries.
        if std::fs::remove_dir_all(entry.path()).is_err() {
            kept.push(name);
        }
    }
    kept
}

// ---------------------------------------------------------------------------
// Adopt: run the installer that owns the owner's own copy

async fn adopt(st: &AppState, id: &str, plan: &Plan) -> Result<(), Failure> {
    let Some(command) = plan.adopt.as_ref() else {
        return Err(Failure::Message("Retinue cannot tell what installed this coding agent. Choose Manage instead."));
    };
    if let Some(refusal) = command.refusal {
        return Err(Failure::Message(refusal));
    }
    if let Some(value) = set_phase(st, id, "installing", None) {
        announce(st, value).await;
    }
    // The CLI's own word, which is the only honest answer: a package manager
    // behind the release exits cleanly on the old version.
    let target = plan.version.clone().unwrap_or_default();
    let stopped_silent = match run_update(st, id, command).await {
        Ok(_) => false,
        Err(Failure::NoProgress) => true,
        Err(other) => return Err(other),
    };
    if stopped_silent {
        // The updater may have been halfway through replacing files when it was
        // stopped, so say only what is known: no progress for five minutes and
        // it was stopped. The same version check as the success path decides
        // what is really there, and the job row shows that version.
        match installed_version_of(plan.provider).await {
            Some(version) if version_matches(&version, &target) => {
                let _ = st.agent_install.set_version(id, Some(version));
                close_idle_sessions(st, plan.provider).await;
                Ok(())
            }
            installed => {
                let _ = st.agent_install.set_version(id, installed);
                Err(Failure::Message("The update made no progress for 5 minutes and was stopped."))
            }
        }
    } else {
        match installed_version_of(plan.provider).await {
            Some(version) if version_matches(&version, &target) => {
                // As after a managed install: an idle process still runs the old files.
                close_idle_sessions(st, plan.provider).await;
                Ok(())
            }
            _ => Err(Failure::Message("The CLI still reports the old version. Nothing was changed.")),
        }
    }
}

fn version_matches(installed: &str, target: &str) -> bool {
    installed == target || installed.starts_with(&format!("{target}.")) || target.starts_with(&format!("{installed}."))
}

/// An installer may write for minutes without a line ending; only its tail matters.
const PARTIAL_LINE_MAX: usize = 4096;
/// The walk of a watched folder stops after this many entries.
const FOLDER_SAMPLE_LIMIT: usize = 20_000;

/// What the two output readers collect while an updater runs: the latest cleaned
/// line, the last 20 lines for `log`, the last percentage the updater printed,
/// and the raw bytes read (evidence that it is still writing).
#[derive(Default)]
struct OutputState {
    latest: Option<String>,
    percent: Option<f64>,
    lines: VecDeque<String>,
    bytes_read: u64,
}

/// Runs the owner's updater windowless, with stdin closed (nothing answers it, so
/// a prompt sees EOF rather than waiting). Its output is read as it is written
/// (`\r` redraws count as lines) into the job's line, percent and log; folder
/// growth is evidence when it prints nothing. Evidence is checked every 100 ms
/// but sent at most four times a second; a phase change goes at once.
/// Forty-five seconds without evidence marks the job `stalled`; five minutes
/// without it stops the updater's whole process tree. Stop (`cancel`) also ends
/// the whole tree.
async fn run_update(st: &AppState, id: &str, command: &Adopt) -> Result<String, Failure> {
    let mut cmd = tokio::process::Command::new(&command.program);
    retinue_process::prepare_command(&mut cmd);
    for (key, value) in &command.env {
        match value {
            Some(value) => cmd.env(key, value),
            None => cmd.env_remove(key),
        };
    }
    cmd.args(&command.args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| Failure::Message("The update could not be started."))?;
    let tree = retinue_process::ProcessTree::attach(&mut child).map_err(|_| Failure::Message("The update could not be started."))?;
    let output: Arc<StdMutex<OutputState>> = Arc::default();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let (for_out, for_errors) = (output.clone(), output.clone());
    // Both pipes are drained at once: an installer that writes more than a pipe
    // buffer to stdout while its stderr is read first would block for ever.
    let readers = async move { tokio::join!(drain_tail(stdout, for_out), drain_tail(stderr, for_errors)) };
    tokio::pin!(readers);
    let mut tick = tokio::time::interval(WATCH_TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut seen_bytes = 0u64;
    let mut folder_baseline: Option<u64> = None;
    let mut folder_walk: Option<(tokio::task::JoinHandle<Option<u64>>, Instant)> = None;
    let mut next_folder_sample = Instant::now();
    let mut stalled_sent = false;
    let (out, errors) = loop {
        tokio::select! {
            outputs = &mut readers => break outputs,
            _ = tick.tick() => {
                if cancel_requested(st, id) {
                    stop_update(&tree, &mut child).await;
                    return Err(Failure::Cancelled);
                }
                let now = Instant::now();
                let timeline = {
                    let Ok(state) = output.lock() else { continue };
                    (state.bytes_read, state.latest.clone(), state.percent, state.lines.iter().cloned().collect::<Vec<_>>())
                };
                // One folder walk at a time, off the async threads; a slow walk
                // waits at least ten times its own length before the next.
                let mut changed_folder = false;
                if let Some((handle, started)) = folder_walk.take() {
                    if handle.is_finished() {
                        let walked = started.elapsed();
                        if let Ok(sample) = handle.await {
                            changed_folder = folder_changed(&mut folder_baseline, sample);
                        }
                        next_folder_sample = Instant::now() + FOLDER_SAMPLE_EVERY.max(walked.saturating_mul(10));
                    } else {
                        folder_walk = Some((handle, started));
                    }
                }
                if folder_walk.is_none() && !command.watch.is_empty() && now >= next_folder_sample {
                    let roots = command.watch.clone();
                    let handle = tokio::spawn(measure_folder(roots));
                    folder_walk = Some((handle, Instant::now()));
                }
                let new_bytes = timeline.0 > seen_bytes;
                if new_bytes { seen_bytes = timeline.0; }
                let evidence = new_bytes || changed_folder;
                let (silent_for, stalled) = st.agent_install.with(id, |job| (job.last_activity.elapsed() >= silence_limit(), job.stalled(now))).unwrap_or((false, false));
                if silent_for {
                    stop_update(&tree, &mut child).await;
                    return Err(Failure::NoProgress);
                }
                if evidence {
                    if let Some(value) = st.agent_install.update_progress(id, false, |job| {
                        job.record_activity();
                        job.line = timeline.1.clone();
                        if timeline.2.is_some() { job.percent_from_line = timeline.2; }
                        job.log = timeline.3.iter().cloned().collect();
                    }) {
                        announce(st, value).await;
                    }
                }
                if stalled != stalled_sent {
                    stalled_sent = stalled;
                    if let Some(value) = st.agent_install.update_progress(id, true, |_| {}) {
                        announce(st, value).await;
                    }
                }
            }
        }
    };
    let status = child.wait().await.map_err(|_| Failure::Message("The update could not be completed."))?;
    let _ = tree.terminate();
    if let Ok(state) = output.lock() {
        let latest = state.latest.clone();
        let percent = state.percent;
        let lines: VecDeque<String> = state.lines.iter().cloned().collect();
        drop(state);
        let _ = st.agent_install.update_progress(id, false, |job| {
            if latest.is_some() { job.line = latest; }
            if percent.is_some() { job.percent_from_line = percent; }
            job.log = lines;
        });
    }
    let line = if status.success() { last_line(if errors.trim().is_empty() { &out } else { &errors }) } else { failure_line(&errors, &out) };
    if let Some(value) = set_phase(st, id, "installing", Some(line.clone()).filter(|line| !line.is_empty())) {
        announce(st, value).await;
    }
    if !status.success() {
        return Err(Failure::Message("The update program reported a failure. Nothing was changed."));
    }
    Ok(line)
}

/// Ends an updater's whole process tree (Stop, or five minutes of silence).
async fn stop_update(tree: &retinue_process::ProcessTree, child: &mut tokio::process::Child) {
    let _ = tree.terminate();
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(2), child.wait()).await;
}

/// Reads one child stream to the end, keeping its last 8 KiB for the failure
/// line, and feeding every finished line (on `\r` or `\n`) and every partial
/// redraw into `state` as it arrives. A progress bar redraws one line with `\r`,
/// so a carriage return ends a line here as a newline does.
async fn drain_tail<R: tokio::io::AsyncRead + Unpin>(stream: Option<R>, state: Arc<StdMutex<OutputState>>) -> String {
    use tokio::io::AsyncReadExt as _;
    let Some(mut stream) = stream else { return String::new() };
    let mut tail: Vec<u8> = Vec::new();
    let mut partial = String::new();
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                tail.extend_from_slice(&buffer[..read]);
                if tail.len() > 16 * 1024 {
                    tail.drain(..tail.len() - 8 * 1024);
                }
                let text = String::from_utf8_lossy(&buffer[..read]);
                let (lines, rest) = split_output_lines(&partial, &text);
                partial = rest;
                let Ok(mut state) = state.lock() else { continue };
                state.bytes_read += read as u64;
                for line in &lines {
                    if let Some(clean) = progress_line(line) {
                        if state.lines.len() == LOG_LINES { state.lines.pop_front(); }
                        if let Some(percent) = parse_percent(&clean) { state.percent = Some(percent); }
                        state.latest = Some(clean.clone());
                        state.lines.push_back(clean);
                    }
                }
                if let Some(clean) = progress_line(&partial) {
                    if let Some(percent) = parse_percent(&clean) { state.percent = Some(percent); }
                    state.latest = Some(clean);
                }
            }
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

/// A percentage printed by an updater: `43%`, `43.5%` or a ratio of sizes with
/// a unit such as `12.1/40.0 MB`. `None` when the line prints neither; never
/// estimated.
pub(crate) fn parse_percent(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut from = 0usize;
    while let Some(at) = line[from..].find('%').map(|pos| from + pos) {
        let mut start = at;
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') { start -= 1; }
        if start < at {
            if let Ok(value) = line[start..at].parse::<f64>() {
                if (0.0..=100.0).contains(&value) { return Some(round2(value)); }
            }
        }
        from = at + 1;
        if from >= line.len() { break; }
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    for (index, token) in tokens.iter().enumerate() {
        let cleaned = token.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '[' | ']'));
        let Some((left, right)) = cleaned.split_once('/') else { continue };
        let left = left.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        if left.is_empty() || right.is_empty() { continue; }
        let right_has_unit = right.chars().last().is_some_and(|c| c.is_ascii_alphabetic());
        let (right_number, unit) = if right_has_unit {
            (right.trim_end_matches(|c: char| c.is_ascii_alphabetic()), right.trim_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ','))
        } else {
            (right, tokens.get(index + 1).copied().unwrap_or("").trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';')))
        };
        let unit_ok = ["b", "kb", "mb", "gb", "kib", "mib", "gib"].iter().any(|known| unit.eq_ignore_ascii_case(known));
        if !unit_ok { continue; }
        if let (Ok(part), Ok(whole)) = (left.parse::<f64>(), right_number.parse::<f64>()) {
            if part >= 0.0 && whole > 0.0 && part <= whole * 1.001 {
                return Some(round2((part / whole * 100.0).min(100.0)));
            }
        }
    }
    None
}

/// Removes home-folder paths (`C:\Users\<name>`, `C:/Users/<name>`, `/home/<name>`,
/// `/Users/<name>`, `/root/`) from one line, replacing the user part with `~`.
pub(crate) fn strip_home_paths(text: &str) -> String {
    const MARKERS: [&str; 5] = ["c:\\users\\", "c:/users/", "/home/", "/users/", "/root/"];
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    'outer: while at < text.len() {
        for marker in MARKERS {
            if lower[at..].starts_with(marker) {
                out.push('~');
                let mut end = at + marker.len();
                while end < text.len() {
                    let Some(ch) = text[end..].chars().next() else { break };
                    if ch == '/' || ch == '\\' || ch.is_whitespace() || matches!(ch, '"' | '\'' | ')' | ',' | ';') { break; }
                    end += ch.len_utf8();
                }
                at = end;
                continue 'outer;
            }
        }
        let Some(ch) = text[at..].chars().next() else { break };
        out.push(ch);
        at += ch.len_utf8();
    }
    out
}

/// Records one sampled folder size and answers whether it is evidence. The
/// first sample is only the baseline (existing files are not progress); after
/// that any change counts, a shrinking folder too.
pub(crate) fn folder_changed(baseline: &mut Option<u64>, sample: Option<u64>) -> bool {
    let size = sample.unwrap_or(0);
    match *baseline {
        None => {
            *baseline = Some(size);
            false
        }
        Some(old) => {
            *baseline = Some(size);
            size != old
        }
    }
}

/// One watched-folder walk at a time, whichever job asked: the walk runs in
/// `spawn_blocking` so it never holds an async worker, and two walks at once
/// would only compete for the same disks.
pub(crate) async fn measure_folder(roots: Vec<PathBuf>) -> Option<u64> {
    static WALK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = WALK.lock().await;
    tokio::task::spawn_blocking(move || folder_size(&roots)).await.ok().flatten()
}

/// Total bytes of the files under `roots`: names and sizes only, no file is
/// opened, symlinks are not followed and the walk is capped.
pub(crate) fn folder_size(roots: &[PathBuf]) -> Option<u64> {
    let mut total = 0u64;
    let mut exists = false;
    let mut seen = 0usize;
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(path) = stack.pop() {
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() { continue; }
        if meta.is_file() {
            exists = true;
            total = total.saturating_add(meta.len());
            continue;
        }
        if !meta.is_dir() { continue; }
        exists = true;
        let Ok(entries) = std::fs::read_dir(&path) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > FOLDER_SAMPLE_LIMIT { return Some(total); }
            stack.push(entry.path());
        }
    }
    exists.then_some(total)
}

/// The finished lines of `partial` + `text`, and what is left after the last
/// line ending. A "go to column 1" escape counts as a carriage return.
pub(crate) fn split_output_lines(partial: &str, text: &str) -> (Vec<String>, String) {
    let joined = format!("{partial}{text}").replace("\u{1b}[1G", "\r").replace("\u{1b}[G", "\r").replace("\u{1b}[999D", "\r");
    let mut parts: Vec<String> = joined.split(['\r', '\n']).map(str::to_owned).collect();
    let mut rest = parts.pop().unwrap_or_default();
    if rest.len() > PARTIAL_LINE_MAX {
        let mut cut = rest.len() - PARTIAL_LINE_MAX;
        while !rest.is_char_boundary(cut) {
            cut += 1;
        }
        rest.drain(..cut);
    }
    (parts, rest)
}

/// One output line as the window shows it: escape codes and control characters
/// removed, spaces collapsed, home paths replaced with `~`, secrets redacted, at
/// most 200 characters. `None` for an empty line or one cut off inside an escape
/// code.
pub(crate) fn progress_line(line: &str) -> Option<String> {
    let mut text = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                // CSI: parameters, then one final byte in @..~.
                Some('[') => loop {
                    match chars.next() {
                        Some(end) if ('@'..='~').contains(&end) => break,
                        Some(_) => continue,
                        None => return None,
                    }
                },
                // OSC: up to BEL or ESC \.
                Some(']') => loop {
                    match chars.next() {
                        Some('\u{7}') => break,
                        Some('\u{1b}') => {
                            chars.next();
                            break;
                        }
                        Some(_) => continue,
                        None => return None,
                    }
                },
                Some(_) => {}
                None => return None,
            }
        } else if c.is_control() {
            text.push(' ');
        } else {
            text.push(c);
        }
    }
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let redacted = crate::diagnostics::redact(&strip_home_paths(&collapsed));
    Some(if redacted.chars().count() <= MAX_LINE_CHARS {
        redacted
    } else {
        let mut cut: String = redacted.chars().take(MAX_LINE_CHARS - 1).collect();
        cut.push('…');
        cut
    })
}

/// The line that says why an update failed: the last one naming an error or a
/// failure (an updater may follow its error with a hint, such as "Try running
/// claude doctor"), stderr first, else the last line at all.
pub(crate) fn failure_line(errors: &str, out: &str) -> String {
    let streams: Vec<Vec<String>> = [errors, out].iter().map(|text| text.split(['\r', '\n']).filter_map(progress_line).collect()).collect();
    let named = streams.iter().find_map(|lines| {
        lines.iter().rev().find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error") || lower.contains("fail")
        })
    });
    named.or_else(|| streams.iter().find_map(|lines| lines.last())).cloned().unwrap_or_default()
}

/// The last non-empty line of an installer's output, redacted and bounded.
pub(crate) fn last_line(text: &str) -> String {
    text.split(['\r', '\n']).filter_map(progress_line).next_back().unwrap_or_default()
}

async fn installed_version_of(provider: &str) -> Option<String> {
    let row = row_for(provider)?;
    let found = retinue_runtime::resolve_command(row.command)?;
    let args = retinue_runtime::without_acp_launch_args(provider, &found.args);
    retinue_runtime::version_of(&found.executable, &args).await
}

// ---------------------------------------------------------------------------
// The startup sweep, once

pub(crate) fn startup(st: &AppState) {
    sweep_at_startup(st);
    // 3 December 2026: the version check runs on this schedule whether or not
    // keep-up-to-date is on, because the window shows what it found. The check
    // only reads; keep-up-to-date then installs what its own switch allows, and
    // the list is read once more when it did, so the line above the section
    // never says "update available" about a copy that was just replaced.
    if tokio::runtime::Handle::try_current().is_ok() {
        let state = st.clone();
        tokio::spawn(async move {
            tokio::time::sleep(AUTO_FIRST_CHECK).await;
            loop {
                let _ = check_all(&state).await;
                for provider in auto_update_once(&state).await {
                    state.agent_install.wait_for_provider(&provider, INSTALL_ALL_WAIT).await;
                }
                tokio::time::sleep(AUTO_CHECK_EVERY).await;
            }
        });
    }
}

/// How long after start the first keep-up-to-date check waits, so it never
/// competes with the app's own start.
const AUTO_FIRST_CHECK: Duration = Duration::from_secs(5 * 60);
/// How often a keep-up-to-date provider is checked afterwards.
const AUTO_CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// One keep-up-to-date pass. A provider is updated only when its switch is on,
/// the owner already consented to a download from the plan's source host (so a
/// new host still needs its card), something is installed to update, the
/// publisher's version is newer, and (for the owner's own copy) no bot is using
/// it. Answers the providers whose install it started.
pub(crate) async fn auto_update_once(st: &AppState) -> Vec<String> {
    let mut started = Vec::new();
    for row in ROWS.iter() {
        // A link-only provider's plan is never `supported`, so it stops below.
        if !auto_update_on(st, row.provider) {
            continue;
        }
        let Ok(plan) = build_plan(st, row.provider).await else { continue };
        if !plan.supported || (plan.mode == MODE_ADOPT && plan.runs_turn) || !auto_update_allowed(st, &plan) {
            continue;
        }
        let Some(latest) = plan.version.clone() else { continue };
        let current = if plan.mode == MODE_MANAGE { plan.installed_version.clone() } else { installed_version_of(row.provider).await };
        if !is_newer(&latest, current.as_deref()) {
            continue;
        }
        if let Ok(reply) = install(st, &json!({"provider": row.provider, "confirm": true})).await {
            if reply["joined"] != true {
                started.push(row.provider.to_owned());
            }
        }
    }
    started
}

/// Whether the publisher's version is newer than what is installed, comparing the
/// first dotted number in each (`2.1.322 (Claude Code)` reads as 2.1.322). Nothing
/// installed, or a version that cannot be read, is never "newer": keep-up-to-date
/// updates a copy, it never installs one.
pub(crate) fn is_newer(latest: &str, installed: Option<&str>) -> bool {
    fn parts(text: &str) -> Option<Vec<u64>> {
        let start = text.find(|c: char| c.is_ascii_digit())?;
        let run: String = text[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let numbers = run.split('.').filter(|part| !part.is_empty()).map(|part| part.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
        (!numbers.is_empty()).then_some(numbers)
    }
    let (Some(next), Some(current)) = (parts(latest), installed.and_then(parts)) else { return false };
    let width = next.len().max(current.len());
    let padded = |numbers: &[u64]| numbers.iter().copied().chain(std::iter::repeat(0)).take(width).collect::<Vec<_>>();
    padded(&next) > padded(&current)
}

// ---------------------------------------------------------------------------
// Live progress: fake-updater tests (29 December 2026)

#[cfg(test)]
mod progress_tests {
    use super::*;

    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct Limits;
    impl Limits {
        fn set(stall: Duration, silence: Duration) -> Limits {
            *TEST_STALL_AFTER.lock().unwrap() = Some(stall);
            *TEST_SILENCE_LIMIT.lock().unwrap() = Some(silence);
            Limits
        }
    }
    impl Drop for Limits {
        fn drop(&mut self) {
            *TEST_STALL_AFTER.lock().unwrap() = None;
            *TEST_SILENCE_LIMIT.lock().unwrap() = None;
        }
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("retinue-updater-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A fake updater that prints `body` as PowerShell on Windows and a shell
    /// script elsewhere; answers its own folder so the test can clean up.
    fn fake_updater(tag: &str, windows_body: &str, unix_body: &str) -> (Adopt, PathBuf) {
        // Each platform uses only its own script.
        let _ = (windows_body, unix_body);
        let dir = temp_dir(tag);
        #[cfg(windows)]
        {
            let script = dir.join("updater.ps1");
            std::fs::write(&script, windows_body).unwrap();
            let command = Adopt {
                program: PathBuf::from("powershell.exe"),
                args: vec!["-NoProfile".into(), "-NonInteractive".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), script.to_string_lossy().into_owned()],
                env: vec![],
                refusal: None,
                watch: vec![],
            };
            (command, dir)
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let script = dir.join("updater.sh");
            std::fs::write(&script, format!("#!/bin/sh\n{unix_body}\n")).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let command = Adopt { program: script, args: vec![], env: vec![], refusal: None, watch: vec![] };
            (command, dir)
        }
    }

    #[cfg(windows)]
    fn pid_alive(pid: u32) -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
            fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
            fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: the handle is only used for the wait and closed before return.
        unsafe {
            let handle = OpenProcess(0x0010_0000, 0, pid);
            if handle.is_null() { return false; }
            let alive = WaitForSingleObject(handle, 0) != 0;
            CloseHandle(handle);
            alive
        }
    }

    #[cfg(unix)]
    fn pid_alive(pid: u32) -> bool {
        unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { kill(pid as i32, 0) == 0 }
    }

    async fn wait_pid_gone(pid: u32, within: Duration) -> bool {
        let until = Instant::now() + within;
        while Instant::now() < until {
            if !pid_alive(pid) { return true; }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        !pid_alive(pid)
    }

    fn result_text(result: Result<String, Failure>) -> Result<String, String> {
        result.map_err(|failure| match failure {
            Failure::Message(message) => message.to_owned(),
            Failure::Cancelled => "cancelled".to_owned(),
            Failure::NoProgress => "The update made no progress for 5 minutes and was stopped.".to_owned(),
        })
    }

    #[tokio::test]
    async fn a_failed_update_records_the_version_that_is_really_there() {
        let (st, _rx) = crate::phase2a_tests::state();
        let id = st.agent_install.start("claude", MODE_ADOPT, Some("2.1.0".into()), 0).unwrap();
        assert_eq!(st.agent_install.with(&id, |job| job.value()).unwrap()["version"], "2.1.0");
        st.agent_install.set_version(&id, Some("2.0.5".into()));
        assert_eq!(st.agent_install.with(&id, |job| job.value()).unwrap()["version"], "2.0.5", "the row shows what the CLI really reports");
        st.agent_install.set_version(&id, None);
        assert!(st.agent_install.with(&id, |job| job.value()).unwrap()["version"].is_null(), "unknown stays null");
    }

    #[test]
    fn percent_is_read_only_from_bytes_or_the_updaters_own_words() {
        assert_eq!(parse_percent("43%"), Some(43.0));
        assert_eq!(parse_percent("Downloading 43.5%"), Some(43.5));
        assert_eq!(parse_percent("12.1/40.0 MB"), Some(30.25));
        assert_eq!(parse_percent("3.0/4.0MB"), Some(75.0));
        assert_eq!(parse_percent("100% done"), Some(100.0));
        assert_eq!(parse_percent("added 1 package"), None);
        assert_eq!(parse_percent("2/3 files"), None, "a bare ratio is not a size");
        assert_eq!(parse_percent("150%"), None, "over 100 is not a percentage");
    }

    #[test]
    fn folder_samples_ignore_the_baseline_and_count_growth_and_shrink() {
        let mut baseline = None;
        assert!(!folder_changed(&mut baseline, Some(100)), "the first sample is only the baseline");
        assert!(!folder_changed(&mut baseline, Some(100)));
        assert!(folder_changed(&mut baseline, Some(140)), "growth is evidence");
        assert!(folder_changed(&mut baseline, Some(90)), "a shrinking folder is evidence too");
        assert!(!folder_changed(&mut baseline, Some(90)));
        let mut missing = None;
        assert!(!folder_changed(&mut missing, None), "no folder yet is a baseline of zero");
        assert!(folder_changed(&mut missing, Some(10)), "a folder that appears is a change");
        assert!(folder_changed(&mut missing, None), "a folder that disappears is a change too");
        assert!(!folder_changed(&mut missing, None));
    }

    #[test]
    fn watched_folders_are_the_installers_own_not_the_sessions_folders() {
        let row = |provider: &str| ROWS.iter().find(|row| row.provider == provider).unwrap();
        let home = if cfg!(windows) {
            PathBuf::from("C:\\Users\\someone")
        } else {
            PathBuf::from("/home/someone")
        };
        let codex = adopt_command(row("codex"), &home.join(".codex").join("packages").join("standalone").join("0.174.0").join("codex.exe"));
        assert!(codex.watch.iter().any(|path| path.ends_with(Path::new("packages").join("standalone"))), "{:?}", codex.watch);
        assert!(codex.watch.iter().all(|path| path != &home.join(".codex")), "never all of CODEX_HOME: {:?}", codex.watch);
        let opencode = adopt_command(row("opencode"), &home.join(".opencode").join("bin").join("opencode"));
        assert!(opencode.watch.iter().any(|path| path.ends_with(Path::new(".opencode").join("bin"))), "{:?}", opencode.watch);
        assert!(opencode.watch.iter().all(|path| path != &home.join(".opencode")), "never all of .opencode: {:?}", opencode.watch);
        let claude = adopt_command(row("claude"), &home.join(".local").join("bin").join("claude"));
        assert!(claude.watch.iter().any(|path| path.ends_with(Path::new(".local").join("share").join("claude"))), "{:?}", claude.watch);
        assert!(claude.watch.iter().all(|path| path != &home.join(".claude")), "never the session folder: {:?}", claude.watch);
    }

    #[test]
    fn a_logged_line_keeps_no_terminal_codes_home_paths_or_tokens() {
        let line = progress_line("saved /home/alice/.cache/x token=deadbeefcafe \u{1b}[32mok\u{1b}[0m").unwrap();
        assert!(!line.contains("alice"), "{line}");
        assert!(line.contains("~/.cache/x"), "{line}");
        assert!(!line.contains("deadbeefcafe"), "{line}");
        assert!(line.contains("ok"), "{line}");
        let win = progress_line(r"check C:\Users\bob\AppData\Roaming\npm\claude.cmd").unwrap();
        assert!(!win.contains("bob"), "{win}");
        assert!(win.starts_with("check ~"), "{win}");
        assert!(progress_line(&"x".repeat(500)).unwrap().chars().count() <= 200);
    }

    #[tokio::test]
    async fn progress_events_are_capped_at_four_a_second_and_phase_changes_go_at_once() {
        let (st, _rx) = crate::phase2a_tests::state();
        let id = st.agent_install.start("codex", MODE_MANAGE, Some("1.6.0".into()), 1000).unwrap();
        let mut emitted = 0;
        for step in 1..=10 {
            if st.agent_install.update_progress(&id, false, |job| job.bytes_received(step * 10, 1000)).is_some() {
                emitted += 1;
            }
        }
        assert_eq!(emitted, 1, "ten updates inside 250 ms are one event");
        let phase = set_phase(&st, &id, "checking", None).expect("a phase change goes at once");
        assert_eq!(phase["phase"], "checking");
        let phase_at = phase["phaseStartedAt"].as_str().unwrap().to_owned();
        assert!(phase_at.contains('T'), "{phase}");
        tokio::time::sleep(Duration::from_millis(280)).await;
        assert!(
            st.agent_install.update_progress(&id, false, |job| job.bytes_received(500, 1000)).is_some(),
            "after the interval the next update is sent"
        );
        let value = st.agent_install.with(&id, |job| job.value()).unwrap();
        assert_eq!(value["percent"], 50.0);
        assert_eq!(value["phase"], "checking");
    }

    #[tokio::test]
    async fn a_fake_updater_that_redraws_with_carriage_returns_moves_percent_live() {
        let _guard = LOCK.lock().await;
        let _limits = Limits::set(Duration::from_secs(10), Duration::from_secs(30));
        let (st, _rx) = crate::phase2a_tests::state();
        let (command, dir) = fake_updater(
            "percent",
            "Start-Sleep -Milliseconds 500; [Console]::Out.Write('10%' + [char]13); Start-Sleep -Milliseconds 1600; [Console]::Out.Write('20%' + [char]13); Start-Sleep -Milliseconds 600",
            "sleep 0.3; printf '10%%\\r'; sleep 1.6; printf '20%%\\r'; sleep 0.6",
        );
        let id = st.agent_install.start("claude", MODE_ADOPT, Some("2.0.0".into()), 0).unwrap();
        let state = st.clone();
        let job = id.clone();
        let task = tokio::spawn(async move { result_text(run_update(&state, &job, &command).await) });
        let deadline = Instant::now() + Duration::from_secs(25);
        let mut seen: Vec<f64> = Vec::new();
        while Instant::now() < deadline && !task.is_finished() {
            if let Some(percent) = st.agent_install.with(&id, |job| job.value()["percent"].as_f64()).flatten() {
                if seen.last() != Some(&percent) { seen.push(percent); }
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let result = task.await.unwrap();
        assert!(result.is_ok(), "the fake updater exits cleanly: {result:?}");
        assert!(seen.contains(&10.0) && seen.contains(&20.0), "percent moved live: {seen:?}");
        assert!(
            seen.iter().position(|value| *value == 10.0) < seen.iter().position(|value| *value == 20.0),
            "10% came before 20%: {seen:?}"
        );
        let value = st.agent_install.with(&id, |job| job.value()).unwrap();
        let log: Vec<&str> = value["log"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        assert!(log.contains(&"10%") && log.contains(&"20%"), "the redraws are in the log: {log:?}");
        for key in ["startedAt", "phaseStartedAt", "lastActivityAt"] {
            assert!(value[key].as_str().is_some_and(|at| at.contains('T')), "{key}: {value}");
        }
        assert_ne!(value["startedAt"], value["lastActivityAt"], "output moved lastActivityAt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_silent_updater_becomes_stalled_then_fails_and_ends_its_tree() {
        let _guard = LOCK.lock().await;
        let _limits = Limits::set(Duration::from_millis(800), Duration::from_secs(15));
        let (st, _rx) = crate::phase2a_tests::state();
        let (command, dir) = fake_updater(
            "silent",
            "$p = [System.Diagnostics.Process]::Start('ping.exe', '-n 30 127.0.0.1'); $p.Id | Set-Content -Path '__PID__'; Start-Sleep -Seconds 30",
            "sleep 30 >/dev/null 2>&1 & echo $! > '__PID__'; sleep 30",
        );
        let pidfile = dir.join("child.pid");
        let script_text = std::fs::read_to_string(if cfg!(windows) { dir.join("updater.ps1") } else { dir.join("updater.sh") }).unwrap();
        std::fs::write(if cfg!(windows) { dir.join("updater.ps1") } else { dir.join("updater.sh") }, script_text.replace("__PID__", &pidfile.display().to_string().replace('\\', "/"))).unwrap();
        let old = dir.join("old-version.txt");
        std::fs::write(&old, "2.0.0 working").unwrap();
        let id = st.agent_install.start("claude", MODE_ADOPT, Some("2.1.0".into()), 0).unwrap();
        let state = st.clone();
        let job = id.clone();
        let task = tokio::spawn(async move { result_text(run_update(&state, &job, &command).await) });
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut saw_stalled = false;
        while Instant::now() < deadline && !task.is_finished() {
            if st.agent_install.with(&id, |job| job.value()["stalled"] == true).unwrap_or(false) {
                saw_stalled = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        assert!(saw_stalled, "the job reported stalled before it failed");
        let result = task.await.unwrap();
        assert_eq!(result, Err("The update made no progress for 5 minutes and was stopped.".to_owned()));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "2.0.0 working", "the old copy is untouched");
        let pid: u32 = std::fs::read_to_string(&pidfile).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0);
        assert!(pid > 0, "the fake updater started its child before going silent");
        assert!(wait_pid_gone(pid, Duration::from_secs(6)).await, "the updater's child process was ended with the tree (pid {pid})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stop_ends_the_whole_process_tree_of_an_updater() {
        let _guard = LOCK.lock().await;
        let _limits = Limits::set(Duration::from_secs(20), Duration::from_secs(60));
        let (st, _rx) = crate::phase2a_tests::state();
        let (mut command, dir) = fake_updater(
            "stop",
            "[Console]::Out.Write('10%' + [char]13); $p = [System.Diagnostics.Process]::Start('ping.exe', '-n 30 127.0.0.1'); $p.Id | Set-Content -Path '__PID__'; Start-Sleep -Seconds 30",
            "printf '10%%\\r'; sleep 30 >/dev/null 2>&1 & echo $! > '__PID__'; sleep 30",
        );
        let pidfile = dir.join("child.pid");
        let path = if cfg!(windows) { dir.join("updater.ps1") } else { dir.join("updater.sh") };
        let script_text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, script_text.replace("__PID__", &pidfile.display().to_string().replace('\\', "/"))).unwrap();
        let watch = dir.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        command.watch = vec![watch];
        let id = st.agent_install.start("claude", MODE_ADOPT, Some("2.1.0".into()), 0).unwrap();
        let state = st.clone();
        let job = id.clone();
        let task = tokio::spawn(async move { result_text(run_update(&state, &job, &command).await) });
        let deadline = Instant::now() + Duration::from_secs(20);
        let pid: u32 = loop {
            if let Some(pid) = std::fs::read_to_string(&pidfile).ok().and_then(|text| text.trim().parse().ok()) {
                break pid;
            }
            assert!(Instant::now() < deadline, "the fake updater never started its child");
            tokio::time::sleep(Duration::from_millis(50)).await;
        };
        st.agent_install.cancel_signal(&id).unwrap().store(true, Ordering::SeqCst);
        let result = tokio::time::timeout(Duration::from_secs(8), task).await.expect("Stop ends the updater promptly").unwrap();
        assert_eq!(result, Err("cancelled".to_owned()));
        assert!(wait_pid_gone(pid, Duration::from_secs(6)).await, "Stop ended the updater's child process too (pid {pid})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn growth_of_the_watched_folder_is_evidence_when_the_updater_prints_nothing() {
        let _guard = LOCK.lock().await;
        // No silence or stall can fire in this test: the point is that the
        // updater prints nothing, so only watched-folder growth can move
        // `lastActivityAt`.
        let _limits = Limits::set(Duration::from_secs(60), Duration::from_secs(120));
        let (st, _rx) = crate::phase2a_tests::state();
        let dir = temp_dir("growth");
        let watch = dir.join("watch");
        std::fs::create_dir_all(&watch).unwrap();
        let growing = watch.join("download.part");
        #[cfg(windows)]
        let command = {
            let script = dir.join("updater.cmd");
            let mut body = String::from("@echo off\r\n");
            for _ in 0..4 {
                body.push_str(&format!("echo x>>\"{}\"\r\n", growing.display()));
                body.push_str("ping -n 2 127.0.0.1 >nul\r\n");
            }
            std::fs::write(&script, body).unwrap();
            Adopt { program: PathBuf::from("cmd.exe"), args: vec!["/d".into(), "/c".into(), script.to_string_lossy().into_owned()], env: vec![], refusal: None, watch: vec![watch.clone()] }
        };
        #[cfg(unix)]
        let command = {
            let script = dir.join("updater.sh");
            std::fs::write(&script, format!("#!/bin/sh\nfor i in 1 2 3 4; do printf x >> '{}'; sleep 0.7; done\n", growing.display())).unwrap();
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            Adopt { program: script, args: vec![], env: vec![], refusal: None, watch: vec![watch.clone()] }
        };
        let id = st.agent_install.start("claude", MODE_ADOPT, Some("2.1.0".into()), 0).unwrap();
        let state = st.clone();
        let job = id.clone();
        let result = tokio::time::timeout(Duration::from_secs(30), run_update(&state, &job, &command)).await.expect("the updater ends");
        let result = result_text(result);
        assert_eq!(result, Ok(String::new()), "the silent updater exits cleanly: {result:?}");
        let value = st.agent_install.with(&id, |job| job.value()).unwrap();
        assert_ne!(value["startedAt"], value["lastActivityAt"], "folder growth moved lastActivityAt");
        assert_eq!(value["log"], json!([]), "the updater printed nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
