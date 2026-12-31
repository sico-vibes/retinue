use retinue_protocol::{AuthState, ProtocolFamily};
use retinue_process::{prepare_command, ProcessTree};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
pub mod providers;
pub use providers::{acp_launch_args, acp_provider, discovery_ids, install_hint, is_acp_provider, is_main_provider, optional_providers, sign_in_command, without_acp_launch_args, AcpProvider, ACP_PROVIDERS, MAIN_PROVIDERS};
// 21 November 2026: the version and protocol answers, remembered per binary.
mod probe_cache;
pub use probe_cache::{FileStamp, ProbeCache, ProbeEntry, SpawnCounter};
// 28 November 2026 (Linux port): the login shell's PATH, merged once at start.
pub mod shell;
pub use shell::hydrate_login_shell_path;
// 14 December 2026: the user's PATH, read again after an install or a refresh,
// so a CLI that appeared while Retinue runs is found without a relaunch.
mod path_refresh;
pub use path_refresh::refresh_user_path;
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::{timeout, Duration},
};

/// Strips a leading UTF-8 byte-order mark from a file's bytes. PowerShell 5's
/// `-Encoding UTF8` and some Windows editors write one; `serde_json` rejects
/// it, so every reader of a CLI's JSON file goes through this first
/// (external_clients.rs, outside.rs and quota_sources.rs in the daemon too).
pub fn strip_utf8_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

// Phase 5: who is signed in, read from the CLIs' own account output.
mod account;
pub use account::{claude_signed_in, from_claude_status, from_codex_account_read, from_opencode_auth_list, read as read_account, AccountInfo};

/// Sign-in probe budget for Claude and Codex.
const SIGN_IN_TIMEOUT_SECS: u64 = 5;
/// The ACP sign-in probe is a full `initialize` + `session/new` exchange, so it
/// gets more room than a status subcommand (the ACP adapter itself bounds
/// `session/new` at 20 s). 22 November 2026: 10 s was too short inside a full
/// scan. Every provider's probes start at once, and on the owner's machine
/// `agy`'s exchange (about 3 s alone) ran past 10 s, so a signed-in Antigravity
/// read as "unknown" on every scan.
const ACP_SIGN_IN_TIMEOUT_SECS: u64 = 25;
/// The version and protocol probes' budget. 22 November 2026: 6 s timed out for
/// Claude Code, Codex and OpenCode in a cold full scan on the owner's machine.
const PROBE_TIMEOUT_SECS: u64 = 15;
/// OpenCode 2 answers commands through a background service, so a cold
/// `auth list` can take several seconds. The whole OpenCode sign-in phase gets
/// 15 s, and each probe in it may use the full budget: the first probe can
/// answer with 15 s while the phase as a whole still fits the 31 s discovery
/// budget alongside the version and protocol probes.
const OPENCODE_SIGN_IN_TIMEOUT_SECS: u64 = 15;
/// Upper bound for a credential file read, matching the daemon's quota reader.
const MAX_CREDENTIAL_FILE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredRuntime {
    pub id: String,
    pub host_id: String,
    pub provider: String,
    pub display_name: String,
    pub protocol_family: ProtocolFamily,
    pub executable_path: String,
    pub launch_args: Vec<String>,
    pub version: Option<String>,
    pub auth_state: AuthState,
    pub gateway_auth_states: BTreeMap<String, AuthState>,
    /// Phase 5: `{label, plan, source}`, or `null` when the CLI does not say.
    /// A row saved before this field existed reads as `null`.
    #[serde(default)]
    pub account: Option<AccountInfo>,
    pub status: String,
    pub capabilities: BTreeMap<String, bool>,
    #[serde(default)]
    pub probe_error: Option<String>,
    #[serde(default)]
    pub probe_step: Option<String>,
    /// 21 November 2026: how old the cached version and protocol answer was when
    /// this row was served, in milliseconds (`None` when the binary was probed
    /// now). Settings can show it as "checked N minutes ago".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_cached_age_ms: Option<u64>,
}

/// What one scan did, for the daemon's log line and the timing example.
#[derive(Debug)]
pub struct DiscoveryReport {
    /// One row per provider, as before.
    pub runtimes: Vec<DiscoveredRuntime>,
    /// Providers whose version and protocol answers came from the cache.
    pub cached: usize,
    /// Providers whose version or protocol answer was probed now.
    pub probed: usize,
    /// CLI processes the whole scan started, sign-in checks included.
    pub spawns: u64,
}

#[derive(Debug, Clone)]
pub struct ResolvedCommand {
    pub executable: PathBuf,
    pub args: Vec<String>,
}

/// Where Retinue's own copies of the CLIs live (21 November 2026): one folder per
/// provider under `<data>/agents`, each with version folders and a `current.json`
/// receipt written last by the daemon's installer (`agent_install.rs`).
pub const MANAGED_FOLDER: &str = "agents";
/// The receipt discovery reads. A version folder without one is damaged and is
/// never launched.
pub const MANAGED_RECEIPT: &str = "current.json";

/// What discovery should do with the managed copies: where they are, and which
/// providers the owner chose to run from one (`agents.<provider>.mode` = manage).
/// The empty value is the behaviour before this existed: PATH only.
#[derive(Debug, Clone, Default)]
pub struct ManagedSources {
    pub root: Option<PathBuf>,
    /// Providers whose stored choice is Manage: the managed copy wins over PATH.
    pub prefer: Vec<String>,
}

/// One managed copy discovery found: the executable, and the provider's managed
/// root, which is what the runtime id hashes so an update never changes it.
#[derive(Debug, Clone)]
pub struct ManagedEntry {
    pub command: ResolvedCommand,
    pub root: PathBuf,
    pub version: String,
    pub digest: String,
}

/// The folder one provider's managed copies live in.
pub fn managed_folder(root: &Path, provider: &str) -> PathBuf {
    root.join(provider)
}

/// The managed copy a provider's receipt names, or `None` when there is none,
/// when the receipt is damaged, or when its entry escapes the version folder.
/// Nothing here executes or trusts the file beyond its path.
pub fn managed_entry(root: &Path, provider: &str) -> Option<ManagedEntry> {
    let folder = managed_folder(root, provider);
    let metadata = std::fs::metadata(folder.join(MANAGED_RECEIPT)).ok()?;
    if metadata.len() > 64 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(folder.join(MANAGED_RECEIPT)).ok()?;
    let receipt: serde_json::Value = serde_json::from_str(&text).ok()?;
    let version = receipt["version"].as_str()?;
    if !safe_version_folder(version) {
        return None;
    }
    let entry = receipt["entry"].as_str()?;
    if !safe_relative_entry(entry) {
        return None;
    }
    let version_folder = folder.join(version);
    // The check is on the canonical paths; the path handed out stays plain, so a
    // `\\?\` prefix never reaches an adapter's command line.
    let canonical_root = std::fs::canonicalize(&version_folder).ok()?;
    let canonical_executable = std::fs::canonicalize(version_folder.join(entry)).ok()?;
    if !canonical_executable.starts_with(&canonical_root) || !canonical_executable.is_file() {
        return None;
    }
    Some(ManagedEntry {
        command: ResolvedCommand { executable: version_folder.join(entry), args: vec![] },
        root: folder,
        version: version.to_owned(),
        digest: receipt["digest"].as_str().unwrap_or("").to_owned(),
    })
}

/// A version used as a folder name: a label the installer wrote, never a path.
pub fn safe_version_folder(version: &str) -> bool {
    !version.is_empty() && version.len() <= 64 && version != "." && version != ".." && version.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

/// A receipt's entry: a relative path inside its version folder.
pub fn safe_relative_entry(entry: &str) -> bool {
    // Both separators on every platform: a receipt written on Windows is read on
    // Linux too, where `..\x` or `C:\x` would otherwise be one plain file name.
    !entry.is_empty()
        && entry.len() <= 200
        && !entry.contains(':')
        && !Path::new(entry).is_absolute()
        && entry.split(['/', '\\']).all(|part| !part.is_empty() && part != "." && part != "..")
}

fn executable_extensions() -> Vec<&'static str> {
    #[cfg(windows)]
    {
        vec![".exe", ".com", ".cmd", ".bat", ""]
    }
    #[cfg(not(windows))]
    {
        vec![""]
    }
}

/// The file PATH finds for `name`, before any shim is followed: `npm\codex.cmd`,
/// not the `node.exe` that shim launches. What installed a coding agent is read
/// from this path (T3 Code reads the same one), because the program a shim runs
/// lives wherever Node does.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        for ext in executable_extensions() {
            let candidate = dir.join(format!("{name}{ext}"));
            if !candidate.is_file() {
                continue;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let executable = std::fs::metadata(&candidate).map(|metadata| metadata.permissions().mode() & 0o111 != 0).unwrap_or(false);
                if !executable {
                    continue;
                }
            }
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_command(name: &str) -> Option<ResolvedCommand> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        for ext in executable_extensions() {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                // On Unix a file with a CLI's name but no execute bit is a data
                // file (a manpage, a README), not a program: skip it rather than
                // hand discovery something that cannot start.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let executable = std::fs::metadata(&candidate).map(|metadata| metadata.permissions().mode() & 0o111 != 0).unwrap_or(false);
                    if !executable {
                        continue;
                    }
                }
                if candidate
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
                {
                    if let Some(r) = resolve_npm_cmd(&candidate) {
                        return Some(r);
                    }
                }
                return Some(ResolvedCommand {
                    executable: candidate,
                    args: vec![],
                });
            }
        }
    }
    None
}

fn resolve_npm_cmd(path: &Path) -> Option<ResolvedCommand> {
    let text = std::fs::read_to_string(path).ok()?;
    let base = path.parent()?;
    resolve_npm_shim_content(&text, base)
}
fn resolve_npm_shim_content(text: &str, base: &Path) -> Option<ResolvedCommand> {
    for line in text.lines() {
        let expanded = expand_shim_vars(line, base);
        let tokens = quoted_tokens(&expanded);
        let exe = tokens
            .iter()
            .find(|a| a.to_ascii_lowercase().ends_with(".exe"))
            .map(PathBuf::from);
        if let Some(exe) = exe.as_ref().filter(|p| p.is_file()) {
            if !exe
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("node.exe"))
            {
                return Some(ResolvedCommand {
                    executable: exe.clone(),
                    args: vec![],
                });
            }
        }
        let script = tokens
            .iter()
            .find(|a| {
                let l = a.to_ascii_lowercase();
                l.ends_with(".js") || l.ends_with(".cjs")
            })
            .map(PathBuf::from);
        if let Some(script) = script.as_ref().filter(|p| p.is_file()) {
            let node = exe
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("node.exe"))
                })
                .or_else(|| {
                    let sibling = base.join("node.exe");
                    sibling.is_file().then_some(sibling)
                })
                .or_else(|| resolve_command("node").map(|n| n.executable));
            if let Some(node) = node {
                return Some(ResolvedCommand {
                    executable: node,
                    args: vec![script.to_string_lossy().into_owned()],
                });
            }
        }
    }
    None
}
fn expand_shim_vars(input: &str, base: &Path) -> String {
    input
        .replace("%~dp0%", &base.display().to_string())
        .replace("%~dp0", &base.display().to_string())
        .replace("%dp0%", &base.display().to_string())
}
fn quoted_tokens(input: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut in_quote = false;
    for ch in input.chars() {
        if ch == '"' {
            in_quote = !in_quote;
            if !in_quote && !current.is_empty() {
                result.push(std::mem::take(&mut current));
            }
        } else if ch.is_whitespace() && !in_quote {
            if !current.is_empty() {
                result.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch)
        }
    }
    if !current.is_empty() {
        result.push(current)
    }
    result
}

/// Variables a read-only probe sets for a CLI that would otherwise do work of its
/// own. Antigravity's `agy` starts a detached auto-updater on every run and may
/// open a browser for sign-in; Synara sets these two on every `agy` health probe
/// for the same reason (its issue #1029), and a probe whose child updater kept
/// the output pipe open timed out here while `agy` moved from 1.5.13 to 1.5.14.
/// Only probes are quieted: a conversation's own `agy acp` updates as usual.
pub(crate) fn quiet_probe_variables(exe: &Path) -> &'static [(&'static str, &'static str)] {
    let stem = exe.file_stem().and_then(|stem| stem.to_str()).unwrap_or("").to_ascii_lowercase();
    if stem == "agy" { &[("AGY_CLI_DISABLE_AUTO_UPDATE", "true"), ("NO_BROWSER", "true")] } else { &[] }
}

fn quiet_probe_environment(command: &mut Command, exe: &Path) {
    for (key, value) in quiet_probe_variables(exe) { command.env(key, value); }
}

// All diagnostics are fixed text; provider stdout/stderr never becomes an error.
async fn bounded_output(exe: &Path, args: &[&str], spawns: &SpawnCounter) -> Result<String, &'static str> {
    let mut cmd = Command::new(exe);
    prepare_command(&mut cmd);
    quiet_probe_environment(&mut cmd, exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| "Could not start the coding agent.")?;
    spawns.count();
    let process_tree = ProcessTree::attach(&mut child).map_err(|_| "Could not supervise the coding agent.")?;
    let stdout = child.stdout.take().ok_or("Could not read the probe result.")?;
    let stderr = child.stderr.take().ok_or("Could not read the probe result.")?;
    let result = timeout(Duration::from_secs(PROBE_TIMEOUT_SECS), async {
        tokio::try_join!(child.wait(), read_probe_stream(stdout), read_probe_stream(stderr))
    }).await;
    let _ = process_tree.kill_tree().await;
    let (status, stdout, stderr) = result.map_err(|_| "Probe timed out.")?.map_err(|_| "Could not read the probe result.")?;
    if !status.success() { return Err("Probe exited unsuccessfully."); }
    // Successful help may be printed to stderr by a Windows npm shim. Inspect
    // both bounded streams, but only after validating the exit status. Callers
    // use fixed protocol tokens or a sanitized version and never persist this.
    let mut text = String::from_utf8_lossy(&stdout).into_owned();
    if text.len() < 32 * 1024 {
        text.push_str(&String::from_utf8_lossy(&stderr));
    }
    Ok(text.chars().take(32 * 1024).collect())
}

/// Retain only the first 32 KiB while draining the rest to keep child pipes
/// flowing without allowing arbitrary CLI output to grow memory without bound.
async fn read_probe_stream(mut stream: impl tokio::io::AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
    let mut retained = Vec::with_capacity(4 * 1024);
    let mut chunk = [0u8; 4 * 1024];
    loop {
        let read = stream.read(&mut chunk).await?;
        if read == 0 { break; }
        let keep = (32 * 1024usize).saturating_sub(retained.len()).min(read);
        retained.extend_from_slice(&chunk[..keep]);
    }
    Ok(retained)
}

pub async fn discover() -> Vec<DiscoveredRuntime> { discover_except(&[]).await }

/// Discovery that never probes a provider the owner turned off: no PATH lookup
/// and no process for an id in `disabled`. Entries that are not provider ids
/// (a runtime id, say) are ignored here; the daemon marks those rows itself.
pub async fn discover_except(disabled: &[String]) -> Vec<DiscoveredRuntime> {
    // No memory and no forgiveness: the old behaviour, for a caller that does
    // not hold a cache (the account tests, and the daemon's own tests).
    discover_except_managed(disabled, &ManagedSources::default(), &mut ProbeCache::empty(), false).await.runtimes
}

/// Discovery with Retinue's own copies in the answer (21 November 2026): after
/// PATH, `<root>/<provider>/current.json`. PATH wins unless the provider's stored
/// choice is Manage, so the owner's own install keeps working as it always did.
pub async fn discover_except_with(disabled: &[String], sources: &ManagedSources) -> Vec<DiscoveredRuntime> {
    discover_except_managed(disabled, sources, &mut ProbeCache::empty(), false).await.runtimes
}

/// The scan with the version and protocol answers kept per binary (21 November
/// 2026) and no managed copies. `force` is an explicit "Scan again": it bypasses
/// the cache and probes every installed CLI, and the fresh answers replace the
/// cached ones. A turned-off provider is still never resolved or probed.
pub async fn discover_except_cached(disabled: &[String], cache: &mut ProbeCache, force: bool) -> DiscoveryReport {
    discover_except_managed(disabled, &ManagedSources::default(), cache, force).await
}

/// The scan the daemon runs: Retinue's own copies of the CLIs and the probe
/// cache together (22 November 2026, when the installer and the start-up speed
/// work met). A managed copy is cached by its own executable, like any other.
pub async fn discover_except_managed(disabled: &[String], sources: &ManagedSources, cache: &mut ProbeCache, force: bool) -> DiscoveryReport {
    let skip: Vec<bool> = discovery_ids().iter().map(|id| disabled.iter().any(|off| off == id)).collect();
    // Resolve away from the async executor; PATH may include slow network drives.
    // A table provider's executable is its row's `command` (Grok Build's CLI is `grok`).
    let specs = tokio::task::spawn_blocking({
        let skip = skip.clone();
        let root = sources.root.clone();
        move || discovery_ids().into_iter().zip(skip).map(|(id, off)| if off { (id, None, None, off) } else {
            (id, resolve_command(acp_provider(id).map_or(id, |row| row.command)), root.as_deref().and_then(|root| managed_entry(root, id)), off)
        }).collect::<Vec<_>>()
    }).await;
    let Ok(specs) = specs else { return DiscoveryReport { runtimes: Vec::new(), cached: 0, probed: 0, spawns: 0 } };
    // The OpenCode stored-credential check is CLI-free and only ever reads these
    // variables; tests pass a synthetic set instead.
    let environment = discovery_environment();
    let prefer = &sources.prefer;
    let mut prepared = Vec::with_capacity(specs.len());
    let mut candidate = std::collections::BTreeSet::new();
    let mut cached = 0usize;
    let mut probed = 0usize;
    for (id, resolved, managed, off) in specs {
        let (resolved, identity) = match managed {
            Some(entry) if resolved.is_none() || prefer.iter().any(|chosen| chosen == id) => (Some(entry.command), Some(entry.root)),
            _ => (resolved, None),
        };
        if let Some(resolved) = resolved.as_ref() { candidate.insert(probe_cache::cache_key(&resolved.executable, &resolved.args)); }
        // A turned-off provider is never asked, so it is never a cache hit either.
        let hit = if off || force { None } else { resolved.as_ref().and_then(|resolved| cache.lookup(&resolved.executable, &resolved.args)).cloned() };
        if !off {
            if hit.is_some() { cached += 1 } else { probed += 1 }
        }
        prepared.push((id, resolved, identity, off, hit));
    }
    let spawns = SpawnCounter::new();
    let probes = prepared.into_iter().map(|(id, resolved, identity, off, hit)| {
        let environment = &environment;
        let spawns = spawns.clone();
        async move {
            if off { (None, None) } else { discover_one_with(id, resolved, identity.as_deref(), environment, hit, &spawns).await }
        }
    });
    let answered = futures_util::future::join_all(probes).await;
    let mut runtimes = Vec::with_capacity(answered.len());
    for (runtime, fresh) in answered {
        if let Some(fresh) = fresh { cache.record(fresh); }
        if let Some(runtime) = runtime { runtimes.push(runtime); }
    }
    // Only what this scan saw stays in the file, so it cannot grow stale forever.
    cache.retain_seen(&candidate);
    let runtimes = one_per_provider(runtimes);
    DiscoveryReport { runtimes, cached, probed, spawns: spawns.total() }
}

/// One runtime per provider, always. Two answers for one provider (two copies of
/// a CLI, a table row beside a legacy one) would give the Agents page two rows
/// for one coding agent, and one of them a runtime id no bot is on. The first
/// answer wins; discovery asks each provider once, so this is a guard, not a
/// choice.
pub fn one_per_provider(runtimes: Vec<DiscoveredRuntime>) -> Vec<DiscoveredRuntime> {
    let mut seen = std::collections::HashSet::new();
    runtimes.into_iter().filter(|runtime| seen.insert(runtime.provider.clone())).collect()
}

#[cfg(test)]
async fn collect_discovery(a: impl std::future::Future<Output = Option<DiscoveredRuntime>>, b: impl std::future::Future<Output = Option<DiscoveredRuntime>>, c: impl std::future::Future<Output = Option<DiscoveredRuntime>>) -> Vec<DiscoveredRuntime> {
    let (a, b, c) = tokio::join!(a, b, c);
    [a, b, c].into_iter().flatten().collect()
}

fn safe_version(output: &str) -> Option<String> {
    // CLI version labels only; an unexpected response is never forwarded.
    // Grok Build prints `grok 2.0.31 (6601fc1d2a9d, public 1.0.122) [unified]`.
    let line = output.lines().next()?.trim();
    if line.len() > 100 || !line.chars().all(|c| c.is_ascii_alphanumeric() || " .(),-_+[]".contains(c)) { return None; }
    // OpenCode 2 prints `opencode v2.0.28`; the `v` is a label, not part of the number.
    let version = line.split_whitespace().map(|part| part.strip_prefix('v').unwrap_or(part)).find(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()) && part.contains('.'))?;
    if !version.chars().all(|c| c.is_ascii_digit() || c == '.') { return None; }
    Some(version.to_owned())
}

/// The version a CLI prints for `--version`, reduced to a numeric label.
pub async fn version_of(executable: &Path, args: &[String]) -> Option<String> {
    let mut argv = args.iter().map(String::as_str).collect::<Vec<_>>();
    argv.push("--version");
    safe_version(&bounded_output(executable, &argv, &SpawnCounter::detached()).await.ok()?)
}

/// Whether an executable starts here and ends well when asked for its version.
pub async fn answers_version(executable: &Path) -> bool {
    bounded_output(executable, &["--version"], &SpawnCounter::detached()).await.is_ok()
}

/// One provider's probes, public so the account tests can drive a fake CLI
/// through the exact discovery path. It never reads or writes a cache.
pub async fn discover_one(id: &str, resolved: Option<ResolvedCommand>, environment: &[(String, String)]) -> Option<DiscoveredRuntime> {
    discover_one_with(id, resolved, None, environment, None, &SpawnCounter::detached()).await.0
}

/// One provider's probes, with the binary's version and protocol answer served
/// from `cached` when it describes this exact file (21 November 2026). The
/// second value is an entry to store: written only when a protocol check passed,
/// so a failure is retried on the next scan. `identity` is the path the runtime
/// id hashes: for a managed copy that is the provider's managed root, not the
/// version folder, so an update never orphans a bot (lesson of 21 November 2026).
async fn discover_one_with(
    id: &str,
    resolved: Option<ResolvedCommand>,
    identity: Option<&Path>,
    environment: &[(String, String)],
    cached: Option<ProbeEntry>,
    spawns: &SpawnCounter,
) -> (Option<DiscoveredRuntime>, Option<ProbeEntry>) {
    let Some(resolved) = resolved else { return (None, None) };
    let mut runtime = DiscoveredRuntime {
        id: format!("rt_{id}_{}", short_hash(&identity.unwrap_or(resolved.executable.as_path()).to_string_lossy())),
        host_id: "host_windows_local".into(), provider: id.into(), display_name: provider_display_name(id).into(),
        protocol_family: match id { "codex" => ProtocolFamily::CodexAppServer, p if is_acp_provider(p) => ProtocolFamily::Acp, _ => ProtocolFamily::ClaudeStream },
        executable_path: resolved.executable.to_string_lossy().into_owned(), launch_args: resolved.args.clone(),
        version: None, auth_state: AuthState::Unknown, gateway_auth_states: BTreeMap::new(), account: None,
        status: "error".into(), capabilities: BTreeMap::new(), probe_error: None, probe_step: None, probe_cached_age_ms: None,
    };
    let stamps = probe_cache::command_stamps(&resolved.executable, &resolved.args);
    // A cached entry is only used when its command (executable, args, script
    // and package manifest) is unchanged and its protocol check passed. `force`
    // never reaches here: the scan simply passes no entry.
    let hit = cached.filter(|entry| stamps.as_ref().is_some_and(|stamps| &entry.stamps == stamps) && entry.protocol_ok);
    let mut fresh: Option<ProbeEntry> = None;
    // Table providers carry their ACP launch flags (`grok agent stdio`) in
    // `resolved.args`; `--version` belongs to the bare CLI (`grok --version`),
    // because `grok agent stdio --version` is refused (owner report, 31 December 2026).
    let mut bare_args = without_acp_launch_args(id, &resolved.args);
    bare_args.push("--version".into());
    let version_args = bare_args.iter().map(String::as_str).collect::<Vec<_>>();
    if let Some(entry) = hit {
        runtime.probe_cached_age_ms = Some(entry.age_ms(probe_cache::now_ms()));
        // The protocol is proven; the version answer is the only one that may be
        // missing (its probe failed when the entry was written).
        runtime.version = match entry.version.clone() {
            Some(version) => Some(version),
            None => {
                match bounded_output(&resolved.executable, &version_args, spawns).await {
                    Ok(output) => safe_version(&output),
                    Err(error) => { runtime.probe_step = Some("Version check".into()); runtime.probe_error = Some(error.into()); None }
                }
            }
        };
        runtime.status = "online".into();
        // Filling in a version that failed then must not move the protocol
        // check's own age, so the entry keeps its `checked_at`.
        if let Some(stamps) = stamps.clone() {
            let filled = runtime.version.is_some();
            if filled {
                fresh = Some(ProbeEntry { path: resolved.executable.to_string_lossy().into_owned(), args: resolved.args.clone(), stamps, version: runtime.version.clone(), protocol_ok: true, checked_at_ms: entry.checked_at_ms });
            }
        }
    } else {
        match bounded_output(&resolved.executable, &version_args, spawns).await {
            Ok(output) => runtime.version = safe_version(&output),
            Err(error) => { runtime.probe_step = Some("Version check".into()); runtime.probe_error = Some(error.into()); }
        }
        let mut probe_args = resolved.args.iter().map(String::as_str).collect::<Vec<_>>();
        match id { "opencode" => probe_args.extend(["acp", "--help"]), "codex" => probe_args.extend(["app-server", "--help"]), _ => probe_args.push("--help") }
        let help = bounded_output(&resolved.executable, &probe_args, spawns).await;
        let supported = help.as_ref().is_ok_and(|help| match id {
            "opencode" => help.contains("ACP") || help.contains("acp"),
            "codex" => help.contains("app-server"),
            // A table provider proves itself by advertising the flag it is launched
            // with (`--acp`); that is the check the installed CLI can answer.
            p if is_acp_provider(p) => acp_provider(p).is_some_and(|row| help.to_lowercase().contains(row.probe_token)),
            _ => help.contains("--input-format") && help.contains("stream-json"),
        });
        if !supported {
            runtime.probe_step = Some("Protocol check".into());
            runtime.probe_error = Some(help.err().unwrap_or("The CLI does not advertise the required protocol.").into());
            // Failed probes are retained and retried, never negatively cached.
            return (Some(runtime), None);
        }
        runtime.status = "online".into();
        // A passed protocol check is the answer worth keeping. The `--version`
        // probe is bounded by the same 6 s budget and its answer is a label, so
        // it shares the entry and its time.
        if let Some(stamps) = stamps {
            fresh = Some(ProbeEntry {
                path: resolved.executable.to_string_lossy().into_owned(), args: resolved.args.clone(), stamps,
                version: runtime.version.clone(), protocol_ok: true, checked_at_ms: probe_cache::now_ms(),
            });
        }
    }
    let sign_in = auth_status(id, &resolved.executable, &resolved.args, runtime.version.as_deref(), environment, spawns).await;
    runtime.auth_state = sign_in.state;
    runtime.gateway_auth_states = sign_in.gateways;
    if let Some(error) = sign_in.error {
        runtime.probe_step = Some("Sign-in check".into());
        runtime.probe_error = Some(error.into());
    }
    // Phase 5: who is signed in. Claude and OpenCode have already printed
    // their answer above, so it is parsed from that text rather than asking a
    // second time; Codex's app server is the only extra process, inside its own
    // 10 s budget. A failure leaves `null`.
    runtime.account = match id {
        "claude" => sign_in.output.as_deref().and_then(account::from_claude_status),
        "opencode" => sign_in.output.as_deref().and_then(account::from_opencode_auth_list),
        "codex" => account::read_counted("codex", &resolved.executable, &resolved.args, &[], spawns).await,
        _ => None,
    };
    for key in ["newSession", "resume", "cancel", "permissions", "usage", "files", "planTool"] {
        // A table provider runs the same ACP adapter as OpenCode, so it has the
        // same honest capabilities: sessions, turns, tools, approvals and the
        // models `session/new` reports. No resume, no usage.
        let supported = match key {
            "newSession" | "cancel" => true,
            "resume" => matches!(id, "claude" | "codex"),
            "usage" => matches!(id, "claude" | "codex"),
            "permissions" => id == "codex" || is_acp_provider(id),
            // 11 December 2026: the to-do paragraph may name a provider's own
            // plan tool only when the runtime says the session really offers
            // one. Claude has `TodoWrite`; Codex gets `update_plan` because its
            // thread config enables it; OpenCode has `todowrite` because the
            // config turns it on. Antigravity and Grok have none, so they use
            // Retinue's `update_todos`.
            "planTool" => matches!(id, "claude" | "codex" | "opencode"),
            _ => false,
        };
        runtime.capabilities.insert(key.into(), supported);
    }
    (Some(runtime), fresh)
}

pub fn provider_display_name(provider: &str) -> &'static str {
    if let Some(row) = acp_provider(provider) { return row.display_name; }
    match provider { "claude" => "Claude Code", "codex" => "Codex", "opencode" => "OpenCode", _ => "Coding agent" }
}
/// What one provider's sign-in probe learned: its state, its gateway rows, a
/// fixed failure text, and the raw output the account read reuses.
pub(crate) struct SignIn {
    state: AuthState,
    gateways: BTreeMap<String, AuthState>,
    error: Option<&'static str>,
    output: Option<String>,
}

impl SignIn {
    fn new(state: AuthState, gateways: BTreeMap<String, AuthState>, error: Option<&'static str>) -> Self {
        Self { state, gateways, error, output: None }
    }
}

async fn auth_status(provider: &str, exe: &Path, args: &[String], version: Option<&str>, environment: &[(String, String)], spawns: &SpawnCounter) -> SignIn {
    if provider == "opencode" {
        return opencode_auth_status(exe, args, version, environment, spawns).await;
    }
    // Every other ACP provider is asked over its own protocol: `initialize`,
    // then `session/new`. No credential file or keyring is opened; the CLI
    // answers from the sign-in it already holds (Google's keyring for `agy`).
    if is_acp_provider(provider) {
        return acp_auth_status(provider, exe, &acp_server_args(provider, args), spawns).await;
    }
    let mut av = args.iter().map(String::as_str).collect::<Vec<_>>();
    match provider {
        "claude" => av.extend(["auth", "status"]),
        "codex" => av.extend(["login", "status"]),
        _ => return SignIn::new(AuthState::Unknown, BTreeMap::new(), None),
    };
    let answer = if provider == "claude" {
        let (exe, av, spawns) = (exe.to_owned(), av.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>(), spawns.clone());
        finish_claude_check(Duration::from_secs(SIGN_IN_TIMEOUT_SECS), async move {
            let av = av.iter().map(String::as_str).collect::<Vec<_>>();
            safe_status_output_within(&exe, &av, CLAUDE_CHECK_LIMIT, &spawns).await
        }).await.unwrap_or(Err("Sign-in check timed out."))
    } else { safe_status_output(exe, &av, spawns).await };
    let out = match answer {
        Ok((_, text)) => text,
        Err(error) => return SignIn::new(AuthState::Unknown, BTreeMap::new(), Some(error)),
    };
    let parsed = if provider == "claude" { serde_json::from_str::<serde_json::Value>(&out).ok() } else { None };
    let state = match parsed {
        Some(value) => match value["loggedIn"].as_bool() {
            Some(true) => AuthState::Authenticated,
            Some(false) => AuthState::Unauthenticated,
            None => AuthState::Unknown,
        },
        None => {
            let l = out.to_ascii_lowercase();
            if l.contains("not logged in") || l.contains("not authenticated") {
                AuthState::Unauthenticated
            } else if l.contains("logged in using") || l.contains("logged in") {
                AuthState::Authenticated
            } else {
                AuthState::Unknown
            }
        }
    };
    SignIn { state, gateways: BTreeMap::new(), error: None, output: Some(out) }
}

/// The command line that starts a table provider's ACP server: the resolved
/// command's own arguments (an npm shim's script, say) followed by the row's
/// launch arguments (`acp` for `agy`, `agent stdio` for Grok Build). 22 November 2026: the
/// sign-in check was given the resolved arguments alone, so it started the
/// interactive `agy` instead of `agy acp`, waited out its budget on a terminal
/// UI that never answers JSON-RPC, and every table provider read "unknown".
pub(crate) fn acp_server_args(provider: &str, resolved: &[String]) -> Vec<String> {
    resolved.iter().cloned().chain(acp_launch_args(provider).iter().map(|arg| (*arg).to_owned())).collect()
}

/// An ACP provider's sign-in, asked over its own protocol. `initialize` is
/// followed by a throwaway `session/new`: a session that opens proves the server
/// accepted the CLI's stored sign-in, and the auth error an ACP server returns
/// when nothing is signed in (`-32000` "Authentication required" for `agy`)
/// proves the opposite. Anything else is unknown.
///
/// No credential file, keyring entry or token is read: the CLI answers from the
/// sign-in it already holds, which for Antigravity is Google's own keyring
/// profile. The probe is bounded and its process tree is killed afterwards.
async fn acp_auth_status(provider: &str, exe: &Path, args: &[String], spawns: &SpawnCounter) -> SignIn {
    let state = timeout(Duration::from_secs(ACP_SIGN_IN_TIMEOUT_SECS), acp_sign_in_probe(provider, exe, args, spawns))
        .await
        .ok()
        .flatten()
        .unwrap_or(AuthState::Unknown);
    // Quietly unknown, with no probe failure: the protocol check above already
    // proved the CLI runs, and an answer the server did not give must never be
    // read as signed out (or fail the whole scan and set off its retry backoff).
    SignIn::new(state, BTreeMap::new(), None)
}

async fn acp_sign_in_probe(provider: &str, exe: &Path, args: &[String], spawns: &SpawnCounter) -> Option<AuthState> {
    let cwd = AcpProbeDirectory::new(provider)?;
    let cwd_arg = cwd.path().to_string_lossy().into_owned();
    let mut command = Command::new(exe);
    prepare_command(&mut command);
    quiet_probe_environment(&mut command, exe);
    command
        .args(args)
        .current_dir(cwd.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // The unit tests drive this probe with the test binary standing in for the
    // CLI; the marker tells the fixture it is the child of a probe, so the
    // ordinary suite run only prints nothing.
    #[cfg(test)]
    command.env("RETINUE_ACP_PROBE_FIXTURE", "1");
    let mut child = command.spawn().ok()?;
    spawns.count();
    let process_tree = ProcessTree::attach(&mut child).ok()?;
    let outcome = acp_sign_in_exchange(&mut child, &cwd_arg).await;
    let _ = process_tree.kill_tree().await;
    let _ = child.kill().await;
    let _ = child.wait().await;
    outcome
}

async fn acp_sign_in_exchange(child: &mut tokio::process::Child, cwd: &str) -> Option<AuthState> {
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let mut lines = BufReader::new(stdout).lines();
    write_rpc(&mut stdin, &serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": 1, "clientCapabilities": {}, "clientInfo": {"name": "Retinue", "version": env!("CARGO_PKG_VERSION")}}
    })).await?;
    let ready = read_rpc(&mut lines, 1).await?;
    // Only `session/new` answers the sign-in question. A server that cannot
    // initialize says nothing about who is signed in.
    if !ready.get("error").is_none_or(serde_json::Value::is_null) {
        return None;
    }
    write_rpc(&mut stdin, &serde_json::json!({"jsonrpc": "2.0", "method": "initialized", "params": {}})).await?;
    write_rpc(&mut stdin, &serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "session/new",
        "params": {"cwd": cwd, "mcpServers": []}
    })).await?;
    let reply = read_rpc(&mut lines, 2).await?;
    if let Some(error) = reply.get("error").filter(|error| !error.is_null()) {
        return Some(if acp_auth_failure(error) { AuthState::Unauthenticated } else { AuthState::Unknown });
    }
    let session = reply["result"]["sessionId"].as_str().filter(|id| !id.is_empty())?.to_owned();
    // Best effort: close the throwaway session before the process is reaped.
    let _ = write_rpc(&mut stdin, &serde_json::json!({"jsonrpc": "2.0", "id": 3, "method": "session/close", "params": {"sessionId": session}})).await;
    Some(AuthState::Authenticated)
}

/// The one place an ACP auth failure is recognised: the server's own words,
/// never an error code on its own (`-32000` also means "provider failed").
fn acp_auth_failure(error: &serde_json::Value) -> bool {
    let message = error["message"].as_str().unwrap_or("").to_ascii_lowercase();
    ["authentication required", "auth required", "not signed in", "not logged in", "please log in", "login required", "sign in to", "unauthorized", "invalid api key", "no credentials"]
        .iter()
        .any(|needle| message.contains(needle))
}

async fn write_rpc(stdin: &mut tokio::process::ChildStdin, message: &serde_json::Value) -> Option<()> {
    let mut bytes = serde_json::to_vec(message).ok()?;
    bytes.push(b'\n');
    stdin.write_all(&bytes).await.ok()
}

async fn read_rpc(lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>, id: u64) -> Option<serde_json::Value> {
    loop {
        let line = lines.next_line().await.ok()??;
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else { continue; };
        if value.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
            return Some(value);
        }
    }
}

/// A throwaway working folder for the probe session, removed when it is done.
struct AcpProbeDirectory(PathBuf);

impl AcpProbeDirectory {
    fn new(provider: &str) -> Option<Self> {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
        let name = provider.chars().filter(char::is_ascii_alphanumeric).collect::<String>();
        let path = std::env::temp_dir().join(format!("retinue-acp-signin-{name}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).ok()?;
        Some(Self(path))
    }
    fn path(&self) -> &Path { &self.0 }
}

impl Drop for AcpProbeDirectory {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// OpenCode sign-in. A CLI-free stored-credential check runs first and is the
/// source of truth for "a credential is stored"; only when it finds nothing
/// does the CLI get asked. OpenCode 2 answers through a background service, so
/// the whole phase is capped at 15 s.
async fn opencode_auth_status(exe: &Path, args: &[String], version: Option<&str>, environment: &[(String, String)], spawns: &SpawnCounter) -> SignIn {
    // A stored credential proves a credential is stored, never that it is
    // valid; the label stays "signed in" as it does today for `stored`.
    if let Some(states) = opencode_stored_gateways(environment) {
        return SignIn::new(aggregate_auth_states(&states), states, None);
    }
    let limit = Duration::from_secs(OPENCODE_SIGN_IN_TIMEOUT_SECS);
    match timeout(limit, opencode_auth_status_from_cli(exe, args, version, spawns)).await {
        Ok(result) => result,
        Err(_) => SignIn::new(AuthState::Unknown, BTreeMap::new(), Some("Sign-in status could not be checked.")),
    }
}
async fn opencode_auth_status_from_cli(exe: &Path, args: &[String], version: Option<&str>, spawns: &SpawnCounter) -> SignIn {
    let limit = Duration::from_secs(OPENCODE_SIGN_IN_TIMEOUT_SECS);
    let mut av = args.iter().map(String::as_str).collect::<Vec<_>>();
    av.extend(["auth", "list"]);
    if let Ok((true, output)) = safe_status_output_within(exe, &av, limit, spawns).await {
        if let Some(states) = parse_opencode_auth_list(&output) {
            return SignIn { state: aggregate_auth_states(&states), gateways: states, error: None, output: Some(output) };
        }
        // A successful `auth list` that printed integration rows we could
        // not classify is still evidence that the command ran; report the
        // unknown state quietly instead of a checked-and-failed probe. The
        // row text itself never leaves this function.
        if opencode_auth_list_has_recognized_rows(&output) {
            return SignIn { state: AuthState::Unknown, gateways: BTreeMap::new(), error: None, output: Some(output) };
        }
    }
    // v1 `models --verbose` still exposes gateway JSON. A non-zero exit
    // falls through to the plain v2 listing rather than ending the check.
    if opencode_supports_verbose_models(version) {
        let mut verbose_args = args.iter().map(String::as_str).collect::<Vec<_>>();
        verbose_args.extend(["models", "--verbose"]);
        if let Ok((true, output)) = safe_status_output_within(exe, &verbose_args, limit, spawns).await {
            let states = opencode_model_gateways(&output);
            if !states.is_empty() {
                return SignIn::new(aggregate_auth_states(&states), states, None);
            }
        }
    }
    // v2 `models` (no flags) prints one `provider/model` per line. A
    // listing proves the CLI runs, not that anyone is signed in (the
    // catalog lists gateway models whether or not a credential exists), so
    // it reports a quiet unknown rather than a checked-and-failed probe.
    let mut model_args = args.iter().map(String::as_str).collect::<Vec<_>>();
    model_args.push("models");
    if let Ok((true, output)) = safe_status_output_within(exe, &model_args, limit, spawns).await {
        if opencode_plain_model_listing_names_a_gateway(&output) {
            return SignIn::new(AuthState::Unknown, BTreeMap::new(), None);
        }
    }
    SignIn::new(AuthState::Unknown, BTreeMap::new(), Some("Sign-in status could not be checked."))
}

/// OpenCode 2 removed `models --verbose`. Keep trying it when the version is unknown.
pub fn opencode_supports_verbose_models(version: Option<&str>) -> bool {
    version.and_then(|version| version.trim().trim_start_matches('v').split('.').next()?.parse::<u64>().ok())
        .is_none_or(|major| major < 2)
}
/// The environment variables discovery's CLI-free checks honour: OpenCode's
/// data-dir rules. In the same shape the daemon's quota reader uses. Nothing
/// else is read.
fn discovery_environment() -> Vec<(String, String)> {
    ["USERPROFILE", "HOME", "XDG_DATA_HOME", "OPENCODE_DB"]
        .into_iter()
        .filter_map(|name| env::var_os(name).map(|value| (name.to_owned(), value.to_string_lossy().into_owned())))
        .collect()
}
fn opencode_data_dir(environment: &[(String, String)]) -> Option<PathBuf> {
    let value = |key: &str| {
        environment
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    if let Some(path) = value("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path).join("opencode"));
    }
    value("USERPROFILE")
        .or_else(|| value("HOME"))
        .filter(|value| !value.is_empty())
        .map(|home| PathBuf::from(home).join(".local").join("share").join("opencode"))
}
fn opencode_db_paths(environment: &[(String, String)]) -> Vec<PathBuf> {
    let value = |key: &str| {
        environment
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    if let Some(path) = value("OPENCODE_DB").filter(|value| !value.is_empty()) {
        return vec![PathBuf::from(path)];
    }
    let Some(dir) = opencode_data_dir(environment) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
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
/// OpenCode 1 stores credentials in `auth.json`. Only the presence of a
/// gateway entry is taken: the credential value is parsed as an ignored token
/// and never materialised, stored, returned or logged.
#[derive(Deserialize)]
struct OpenCodeAuthPresence {
    #[serde(rename = "opencode")]
    zen: Option<serde::de::IgnoredAny>,
    #[serde(rename = "opencode-go")]
    go: Option<serde::de::IgnoredAny>,
}
fn auth_file_gateways(path: &Path) -> Option<BTreeMap<String, AuthState>> {
    let metadata = std::fs::metadata(path).ok()?;
    if metadata.len() > MAX_CREDENTIAL_FILE_BYTES {
        return None;
    }
    let raw = std::fs::read(path).ok()?;
    let presence = serde_json::from_slice::<OpenCodeAuthPresence>(strip_utf8_bom(&raw)).ok()?;
    let mut states = BTreeMap::new();
    if presence.zen.is_some() {
        states.insert("opencode".into(), AuthState::Authenticated);
    }
    if presence.go.is_some() {
        states.insert("opencode-go".into(), AuthState::Authenticated);
    }
    (!states.is_empty()).then_some(states)
}
/// OpenCode 2 stores credentials in `opencode*.db`. Opened read-only with
/// `query_only`, and only the `integration_id` column is selected: the `value`
/// column (the secret) is never touched.
fn credential_db_gateways(path: &Path) -> Option<BTreeMap<String, AuthState>> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.pragma_update(None, "query_only", "ON").ok()?;
    let mut statement = conn.prepare("SELECT integration_id FROM credential WHERE active=1").ok()?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0)).ok()?;
    let mut states = BTreeMap::new();
    for integration in rows.flatten() {
        // `safe_gateway_name` is the allow-list: only `opencode` and
        // `opencode-go` can be produced.
        if let Some(name) = safe_gateway_name(&integration) {
            states.insert(name, AuthState::Authenticated);
        }
    }
    (!states.is_empty()).then_some(states)
}
/// Fast, CLI-free "is a credential stored" check. Returns `None` when the
/// files or tables are missing or hold no matching row, so the caller falls
/// through to the CLI instead of claiming `Unauthenticated`.
fn opencode_stored_gateways(environment: &[(String, String)]) -> Option<BTreeMap<String, AuthState>> {
    let mut states = BTreeMap::new();
    if let Some(dir) = opencode_data_dir(environment) {
        if let Some(found) = auth_file_gateways(&dir.join("auth.json")) {
            states.extend(found);
        }
    }
    for path in opencode_db_paths(environment) {
        if let Some(found) = credential_db_gateways(&path) {
            states.extend(found);
        }
    }
    (!states.is_empty()).then_some(states)
}
fn safe_gateway_name(input: &str) -> Option<String> {
    match input.trim().trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').to_ascii_lowercase().as_str() {
        "opencode" => Some("opencode".into()),
        "opencode-go" => Some("opencode-go".into()),
        _ => None,
    }
}
/// Map an OpenCode integration/display name onto an allow-listed gateway key.
/// v2 `auth list` prints human display names (`OpenCode Console`, `OpenCode Go`,
/// `OpenCode Zen`); v1 prints the gateway keys directly. `safe_gateway_name`
/// stays the allow-list, so no key outside it can be produced.
fn opencode_integration_key(raw_name: &str) -> Option<String> {
    match raw_name.trim().to_ascii_lowercase().as_str() {
        "opencode console" | "opencode zen" => return Some("opencode".into()),
        "opencode go" => return Some("opencode-go".into()),
        _ => {}
    }
    safe_gateway_name(raw_name)
}
/// Split an `auth list` row on `| : ,`, tab, and runs of two or more spaces.
/// v2 uses whitespace-aligned columns; a v1 single-space or separator row is
/// still handled by the word-based fallback in `parse_opencode_auth_list`.
fn split_opencode_auth_fields(line: &str) -> Vec<String> {
    let chars = line.chars().collect::<Vec<_>>();
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '|' || ch == ':' || ch == ',' || ch == '\t' {
            fields.push(std::mem::take(&mut current));
            index += 1;
        } else if ch == ' ' {
            let mut end = index;
            while end < chars.len() && chars[end] == ' ' { end += 1; }
            if end - index >= 2 { fields.push(std::mem::take(&mut current)); } else { current.push(' '); }
            index = end;
        } else {
            current.push(ch);
            index += 1;
        }
    }
    fields.push(current);
    fields.into_iter().map(|field| field.trim().to_owned()).filter(|field| !field.is_empty()).collect()
}
/// True when an `auth list` run printed at least one integration row we
/// recognise, even if its status cell was not classifiable. Used to report a
/// quiet unknown instead of a probe failure. Never returns row text.
fn opencode_auth_list_has_recognized_rows(output: &str) -> bool {
    output.lines().any(|line| {
        let fields = split_opencode_auth_fields(line);
        let name = if fields.len() >= 2 {
            Some(fields[0].as_str())
        } else {
            fields.first().and_then(|field| field.split_whitespace().next())
        };
        name.and_then(opencode_integration_key).is_some()
    })
}
fn parse_opencode_auth_list(output: &str) -> Option<BTreeMap<String, AuthState>> {
    let mut states = BTreeMap::new();
    for line in output.lines() {
        let fields = split_opencode_auth_fields(line);
        let (raw_name, status_fields): (String, Vec<String>) = if fields.len() >= 2 {
            (fields[0].clone(), fields[1..].to_vec())
        } else if let Some(single) = fields.first() {
            let words = single.split_whitespace().collect::<Vec<_>>();
            if words.len() < 2 { continue; }
            let tail = if words.len() >= 3 && matches!((words[1].to_ascii_lowercase().as_str(), words[2].to_ascii_lowercase().as_str()), ("logged", "in") | ("logged", "out") | ("signed", "in") | ("signed", "out") | ("not", "configured") | ("not", "authenticated") | ("not", "logged") | ("no", "credentials")) {
                if words[1].eq_ignore_ascii_case("not") && words[2].eq_ignore_ascii_case("logged") && words.get(3).is_some_and(|word| word.eq_ignore_ascii_case("in")) { words[1..4].join(" ") } else { words[1..3].join(" ") }
            } else { words[1].to_owned() };
            (words[0].to_owned(), vec![tail])
        } else {
            continue;
        };
        let Some(name) = opencode_integration_key(&raw_name) else { continue; };
        // Inspect only one status cell. A credential or other free-form value
        // after it is discarded, never copied into normalized runtime state.
        let state = status_fields.iter().find_map(|field| explicit_auth_state(field.as_str()));
        let Some(state) = state else { continue; };
        states.insert(name, state);
    }
    (!states.is_empty()).then_some(states)
}
fn explicit_auth_state(input: &str) -> Option<AuthState> {
    match input.trim().to_ascii_lowercase().as_str() {
        "configured" | "authenticated" | "connected" | "signed in" | "logged in" | "stored" | "true" | "yes" => Some(AuthState::Authenticated),
        "not configured" | "no credentials" | "unauthenticated" | "not authenticated" | "not logged in" | "signed out" | "logged out" | "missing" | "false" | "no" => Some(AuthState::Unauthenticated),
        _ => None,
    }
}
fn aggregate_auth_states(states: &BTreeMap<String, AuthState>) -> AuthState {
    if states.is_empty() { return AuthState::Unknown; }
    if states.values().any(|state| matches!(state, AuthState::Authenticated)) { AuthState::Authenticated }
    else if states.values().all(|state| matches!(state, AuthState::Unauthenticated)) { AuthState::Unauthenticated }
    else { AuthState::Unknown }
}
fn add_model_gateway(header: &str, body: &str, states: &mut BTreeMap<String, AuthState>) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else { return; };
    let Some((provider, model_id)) = header.split_once('/') else { return; };
    if model_id.is_empty() { return; }
    let Some(name) = safe_gateway_name(provider) else { return; };
    if value.get("id").and_then(serde_json::Value::as_str) != Some(model_id) { return; }
    if value.get("providerID").and_then(serde_json::Value::as_str).and_then(safe_gateway_name).as_deref() != Some(name.as_str()) { return; }
    if value.is_object() { states.insert(name, AuthState::Authenticated); }
}
fn opencode_model_gateways(output: &str) -> BTreeMap<String, AuthState> {
    let mut states = BTreeMap::new();
    let lines = output.lines().collect::<Vec<_>>();
    let mut index = 0;
    while index < lines.len() {
        let header = lines[index].trim();
        if let Some((provider, model)) = header.split_once('/') {
            if !model.is_empty() && safe_gateway_name(provider).is_some() {
                let mut body = String::new();
                let mut depth = 0i32;
                let mut started = false;
                let mut in_string = false;
                let mut escape = false;
                let mut end = index + 1;
                for (offset, line) in lines.iter().enumerate().skip(index + 1) {
                    body.push_str(line);
                    body.push('\n');
                    for ch in line.chars() {
                        if in_string {
                            if escape { escape = false; }
                            else if ch == '\\' { escape = true; }
                            else if ch == '"' { in_string = false; }
                        } else if ch == '"' { in_string = true; }
                        else if ch == '{' { depth += 1; started = true; }
                        else if ch == '}' { depth -= 1; }
                    }
                    if started && depth == 0 { end = offset + 1; break; }
                }
                if started && depth == 0 {
                    add_model_gateway(header, &body, &mut states);
                    index = end;
                    continue;
                }
            }
        }
        index += 1;
    }
    if states.is_empty() {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(output) {
            if let Some(models) = value.get("models").and_then(serde_json::Value::as_array) {
                for model in models {
                    let provider = model.get("providerID").and_then(serde_json::Value::as_str);
                    let id = model.get("id").and_then(serde_json::Value::as_str).unwrap_or("");
                    if !id.is_empty() { if let Some(name) = provider.and_then(safe_gateway_name) { states.insert(name, AuthState::Authenticated); } }
                }
            }
        }
    }
    states
}
/// v2 `opencode models` prints one `provider/model` per line. True when at least
/// one line names an allow-listed gateway. That shows the CLI answered, never
/// that anyone is signed in.
fn opencode_plain_model_listing_names_a_gateway(output: &str) -> bool {
    output.lines().any(|line| {
        line.trim().split_once('/').is_some_and(|(provider, model)| !model.is_empty() && safe_gateway_name(provider).is_some())
    })
}
/// The keys to take away when a named Claude account is asked about, as for a
/// conversation on that account (`ExecOptions::spawn_env` in the agent core):
/// Claude Code prefers a key from this computer's environment over the account.
pub(crate) fn inherited_credentials(environment: &[(String, String)]) -> &'static [&'static str] {
    if environment.iter().any(|(name, _)| name == "CLAUDE_CONFIG_DIR") { &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"] } else { &[] }
}

/// `claude auth status` can renew the sign-in, and the token it renews with works
/// once: stopping it halfway can sign the owner out. So it always runs to its
/// end, one at a time; only the waiting has a limit.
const CLAUDE_CHECK_LIMIT: Duration = Duration::from_secs(60);
pub(crate) async fn finish_claude_check<T: Send + 'static>(wait: Duration, check: impl std::future::Future<Output = T> + Send + 'static) -> Option<T> {
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let (done, answer) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _turn = ONE_AT_A_TIME.lock().await;
        // Whoever asked has stopped waiting: there is no reason to start.
        if done.is_closed() { return; }
        let _ = done.send(check.await);
    });
    timeout(wait, answer).await.ok()?.ok()
}

async fn safe_status_output(exe: &Path, args: &[&str], spawns: &SpawnCounter) -> Result<(bool, String), &'static str> {
    safe_status_output_within(exe, args, Duration::from_secs(SIGN_IN_TIMEOUT_SECS), spawns).await
}
async fn safe_status_output_within(exe: &Path, args: &[&str], limit: Duration, spawns: &SpawnCounter) -> Result<(bool, String), &'static str> {
    let mut cmd = Command::new(exe);
    prepare_command(&mut cmd);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| "Could not start the sign-in check.")?;
    spawns.count();
    let process_tree = ProcessTree::attach(&mut child).map_err(|_| "Could not supervise the sign-in check.")?;
    let result = timeout(limit, child.wait_with_output()).await;
    let _ = process_tree.kill_tree().await;
    let out = result.map_err(|_| "Sign-in check timed out.")?.map_err(|_| "Could not read the sign-in result.")?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    if text.len() < 32 * 1024 && (args.ends_with(&["auth", "status"]) || args.ends_with(&["login", "status"])) {
        text.push_str(&String::from_utf8_lossy(&out.stderr));
    }
    text = text.chars().take(32 * 1024).collect();
    Ok((out.status.success(), text))
}
fn short_hash(s: &str) -> String {
    let mut h = 2166136261u32;
    for b in s.to_lowercase().bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619)
    }
    format!("{h:08x}")
}

#[cfg(test)]
mod tests {
    // 22 November 2026: an `agy` probe never starts its updater or a browser, and
    // no other CLI's probe gets those variables.
    #[test]
    fn the_sign_in_check_starts_the_acp_server_not_the_interactive_cli() {
        assert_eq!(acp_server_args("antigravity", &[]), ["acp"]);
        assert_eq!(acp_server_args("antigravity", &["C:/npm/agy.js".to_owned()]), ["C:/npm/agy.js", "acp"]);
        for row in ACP_PROVIDERS {
            let args = acp_server_args(row.provider, &[]);
            assert!(!args.is_empty() && args.iter().map(String::as_str).eq(row.args.iter().copied()), "{}", row.provider);
        }
    }

    #[tokio::test]
    async fn a_slow_claude_sign_in_check_is_left_to_finish() {
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let seen = finished.clone();
        let answer = finish_claude_check(Duration::from_millis(20), async move { tokio::time::sleep(Duration::from_millis(120)).await; seen.store(true, std::sync::atomic::Ordering::SeqCst); }).await;
        assert!(answer.is_none(), "nobody waits longer than the limit");
        assert_eq!(finish_claude_check(Duration::from_secs(5), async { 7 }).await, Some(7), "the next one waits its turn");
        assert!(finished.load(std::sync::atomic::Ordering::SeqCst), "and the first one ran to its end");
    }

    #[test]
    fn only_agy_probes_are_quieted() {
        let agy = quiet_probe_variables(Path::new("C:/Users/you/AppData/Local/agy/bin/agy.exe"));
        assert!(agy.contains(&("AGY_CLI_DISABLE_AUTO_UPDATE", "true")));
        assert!(agy.contains(&("NO_BROWSER", "true")));
        assert_eq!(quiet_probe_variables(Path::new("/usr/local/bin/agy")), agy);
        for other in ["claude.exe", "codex", "opencode.cmd", "agent.exe", "agyx"] {
            assert!(quiet_probe_variables(Path::new(other)).is_empty(), "{other}");
        }
    }

    use super::*;
    use tokio::io::AsyncWriteExt;
    #[test]
    fn version_output_is_reduced_to_a_numeric_version() {
        assert_eq!(safe_version("codex-cli 0.161.0"), Some("0.161.0".into()));
        assert_eq!(safe_version("2.1.296 (Claude Code)"), Some("2.1.296".into()));
        assert_eq!(safe_version("opencode v2.0.28"), Some("2.0.28".into()));
        // Grok Build 2.0.31's own line, which the old allowlist rejected.
        assert_eq!(safe_version("grok 2.0.31 (6601fc1d2a9d, public 1.0.122) [unified]"), Some("2.0.31".into()));
        assert_eq!(safe_version("unexpected private diagnostic"), None);
        assert_eq!(safe_version("0.161.0\nprivate diagnostic"), Some("0.161.0".into()));
    }
    #[tokio::test]
    async fn a_turned_off_provider_is_never_probed() {
        let all = discovery_ids().map(String::from).to_vec();
        assert!(discover_except(&all).await.is_empty(), "every provider is off, so nothing is probed or listed");
        // A runtime id is not a provider id: it skips nothing here.
        assert!(discover_except(&["rt_opencode_80ecc406".to_owned()]).await.len() <= discovery_ids().len());
    }
    #[test]
    fn two_candidates_for_one_provider_publish_one_runtime() {
        let row = |id: &str, provider: &str| serde_json::from_value::<DiscoveredRuntime>(serde_json::json!({
            "id": id, "hostId": "host_windows_local", "provider": provider, "displayName": provider,
            "protocolFamily": "claude_stream", "executablePath": format!("C:/tools/{id}.exe"),
            "launchArgs": [], "version": null, "authState": "authenticated",
            "gatewayAuthStates": {}, "account": null, "status": "online",
            "capabilities": {}, "probeError": null, "probeStep": null
        })).unwrap();
        // The stale OpenCode Desktop shim beside the real CLI (owner report, 21
        // November 2026): one provider, two candidates, one runtime published.
        let picked = one_per_provider(vec![row("rt_opencode_new", "opencode"), row("rt_opencode_old", "opencode"), row("rt_codex", "codex")]);
        assert_eq!(picked.len(), 2, "{picked:?}");
        assert_eq!(picked.iter().filter(|runtime| runtime.provider == "opencode").count(), 1);
        assert_eq!(picked[0].id, "rt_opencode_new", "the first answer is the current one");
        assert!(picked.iter().any(|runtime| runtime.provider == "codex"));
    }
    // ACP sign-in probes (21 November 2026): every other provider is asked over
    // its own protocol. These fixtures speak the request/response pair the probe
    // sends, one reply per request, so the exchange is deterministic.
    fn acp_probe_fixture(name: &str) -> (PathBuf, Vec<String>) {
        // The trailing `--skip` swallows the first launch argument the sign-in check
        // appends (`acp`, `--acp`, `agent`), so libtest still runs only this fixture;
        // the fixture itself checks the argument arrived (22 November 2026).
        (std::env::current_exe().unwrap(), vec!["--exact".to_owned(), format!("tests::{name}"), "--nocapture".to_owned(), "--skip".to_owned()])
    }

    fn acp_fixture_answer(init: &str, session: &str) {
        use std::io::{BufRead, Write};
        // Only a probe's child speaks: the ordinary suite run prints nothing and
        // never waits on the terminal's input.
        if std::env::var_os("RETINUE_ACP_PROBE_FIXTURE").is_none() {
            return;
        }
        // A real CLI speaks ACP only when started with its launch argument; without
        // it, `agy` is an interactive terminal app that never answers JSON-RPC.
        if !std::env::args().any(|arg| ["acp", "--acp", "agent"].contains(&arg.as_str())) {
            return;
        }
        let mut request = String::new();
        std::io::stdin().lock().read_line(&mut request).unwrap();
        let mut out = std::io::stdout();
        writeln!(out, "{init}").unwrap();
        out.flush().unwrap();
        request.clear();
        std::io::stdin().lock().read_line(&mut request).unwrap();
        request.clear();
        std::io::stdin().lock().read_line(&mut request).unwrap();
        writeln!(out, "{session}").unwrap();
        out.flush().unwrap();
    }

    #[test]
    fn acp_fixture_signed_in() {
        acp_fixture_answer(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"authMethods":[{"id":"oauth-personal"}]}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fixture-session"}}"#,
        );
    }

    #[test]
    fn acp_fixture_signed_out() {
        acp_fixture_answer(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"Authentication required"}}"#,
        );
    }

    #[test]
    fn acp_fixture_refused() {
        acp_fixture_answer(
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#,
            r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32000,"message":"provider failed"}}"#,
        );
    }

    #[test]
    fn an_acp_auth_failure_is_read_from_the_servers_words_not_the_error_code() {
        assert!(acp_auth_failure(&serde_json::json!({"code": -32000, "message": "Authentication required"})));
        assert!(acp_auth_failure(&serde_json::json!({"code": -32000, "message": "You are not signed in"})));
        // `-32000` is a server error code; it also carries ordinary failures.
        assert!(!acp_auth_failure(&serde_json::json!({"code": -32000, "message": "provider failed"})));
        assert!(!acp_auth_failure(&serde_json::json!({"code": -32000, "message": "Session is busy"})));
    }

    #[tokio::test]
    async fn an_acp_session_that_opens_is_signed_in_and_a_refusal_is_signed_out() {
        let (exe, args) = acp_probe_fixture("acp_fixture_signed_in");
        let args = acp_server_args("antigravity", &args);
        assert!(matches!(acp_sign_in_probe("antigravity", &exe, &args, &SpawnCounter::detached()).await, Some(AuthState::Authenticated)));
        let (exe, args) = acp_probe_fixture("acp_fixture_signed_out");
        let args = acp_server_args("antigravity", &args);
        assert!(matches!(acp_sign_in_probe("antigravity", &exe, &args, &SpawnCounter::detached()).await, Some(AuthState::Unauthenticated)));
        // Any other refusal says nothing about the sign-in.
        let (exe, args) = acp_probe_fixture("acp_fixture_refused");
        let args = acp_server_args("antigravity", &args);
        assert!(matches!(acp_sign_in_probe("antigravity", &exe, &args, &SpawnCounter::detached()).await, Some(AuthState::Unknown)));
    }

    #[tokio::test]
    async fn the_acp_sign_in_answer_is_quiet_and_routed_for_every_table_provider() {
        let (exe, args) = acp_probe_fixture("acp_fixture_signed_in");
        let SignIn { state, gateways, error, .. } = auth_status("antigravity", &exe, &args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Authenticated));
        assert!(gateways.is_empty());
        assert!(error.is_none(), "a sign-in answer the server gave is not a probe failure");
        // The other table providers take the same path.
        let (exe, args) = acp_probe_fixture("acp_fixture_signed_out");
        for provider in ["grok"] {
            let SignIn { state, error, .. } = auth_status(provider, &exe, &args, None, &[], &SpawnCounter::detached()).await;
            assert!(matches!(state, AuthState::Unauthenticated), "{provider}");
            assert!(error.is_none(), "{provider}");
        }
    }

    #[tokio::test]
    async fn discovery_polls_all_providers_concurrently() {        let barrier = tokio::sync::Barrier::new(3);
        let probe = || async { barrier.wait().await; None };
        let result = tokio::time::timeout(Duration::from_secs(1), collect_discovery(probe(), probe(), probe())).await;
        assert!(result.is_ok(), "sequential probes cannot pass the three-provider barrier");
    }
    #[tokio::test]
    async fn probe_stream_retains_a_bounded_prefix_while_draining_the_child_pipe() {
        let (mut writer, reader) = tokio::io::duplex(64 * 1024);
        let writer_task = tokio::spawn(async move { writer.write_all(&vec![b'x'; 48 * 1024]).await.unwrap(); });
        let retained = read_probe_stream(reader).await.unwrap();
        writer_task.await.unwrap();
        assert_eq!(retained.len(), 32 * 1024);
    }
    fn fixture_command(success: bool) -> ResolvedCommand {
        #[cfg(windows)]
        { ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec!["/d".into(), "/c".into(), if success { "echo 1.2.3 & echo app-server --input-format stream-json & echo logged in using fixture" } else { "echo PRIVATE_DIAGNOSTIC & exit /b 1" }.into()] } }
        #[cfg(not(windows))]
        { ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec!["-c".into(), if success { "printf '1.2.3\napp-server --input-format stream-json\nlogged in using fixture\n'" } else { "printf 'PRIVATE_DIAGNOSTIC\n'; exit 1" }.into()] } }
    }
    #[tokio::test]
    async fn failed_probe_is_safe_visible_and_can_heal_on_the_same_executable() {
        let failed = discover_one("codex", Some(fixture_command(false)), &[]).await.unwrap();
        assert_eq!(failed.status, "error");
        assert_eq!(failed.probe_step.as_deref(), Some("Protocol check"));
        assert_eq!(failed.probe_error.as_deref(), Some("Probe exited unsuccessfully."));
        assert!(!failed.probe_error.as_deref().unwrap().contains("PRIVATE_DIAGNOSTIC"));
        assert!(failed.capabilities.is_empty());
        let healed = discover_one("codex", Some(fixture_command(true)), &[]).await.unwrap();
        assert_eq!(healed.id, failed.id);
        assert_eq!(healed.status, "online");
        assert!(healed.probe_error.is_none());
        assert_eq!(healed.version.as_deref(), Some("1.2.3"));
    }
    #[tokio::test]
    async fn opencode_successful_stderr_only_acp_help_passes_protocol_check() {
        #[cfg(windows)]
        let command = ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec![
            "/d".into(), "/c".into(), "echo ACP stdio protocol 1>&2".into(),
        ] };
        #[cfg(not(windows))]
        let command = ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec![
            "-c".into(), "printf 'Usage: opencode acp --help\\nACP stdio protocol\\n' >&2".into(),
        ] };
        let runtime = discover_one("opencode", Some(command), &[]).await.unwrap();
        assert_eq!(runtime.status, "online");
        assert!(runtime.probe_step.as_deref() != Some("Protocol check"), "stderr-only successful ACP help must pass protocol validation");
        assert_eq!(runtime.probe_step.as_deref(), Some("Sign-in check"));
        assert_eq!(runtime.probe_error.as_deref(), Some("Sign-in status could not be checked."));
    }
    #[tokio::test]
    async fn failed_protocol_probe_remains_sanitized() {
        #[cfg(windows)]
        let command = ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec![
            "/d".into(), "/c".into(), "echo PRIVATE ACP diagnostic 1>&2 & exit /b 1".into(),
        ] };
        #[cfg(not(windows))]
        let command = ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec![
            "-c".into(), "printf 'PRIVATE ACP diagnostic\\n' >&2; exit 1".into(),
        ] };
        let failed = discover_one("opencode", Some(command), &[]).await.unwrap();
        assert_eq!(failed.status, "error");
        assert_eq!(failed.probe_step.as_deref(), Some("Protocol check"));
        assert_eq!(failed.probe_error.as_deref(), Some("Probe exited unsuccessfully."));
        assert!(!failed.probe_error.as_deref().unwrap().contains("PRIVATE"));
    }
    #[tokio::test]
    async fn successful_but_unrelated_opencode_help_remains_unsupported() {
        #[cfg(windows)]
        let command = ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec![
            "/d".into(), "/c".into(), "ver".into(),
        ] };
        #[cfg(not(windows))]
        let command = ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec![
            "-c".into(), "printf 'generic command help\\n'".into(),
        ] };
        let unsupported = discover_one("opencode", Some(command), &[]).await.unwrap();
        assert_eq!(unsupported.status, "error");
        assert_eq!(unsupported.probe_step.as_deref(), Some("Protocol check"));
        assert_eq!(unsupported.probe_error.as_deref(), Some("The CLI does not advertise the required protocol."));
    }
    #[tokio::test]
    async fn missing_executable_reports_a_fixed_error() {
        let runtime = discover_one("codex", Some(ResolvedCommand { executable: PathBuf::from("retinue-missing-probe-executable"), args: vec![] }), &[]).await.unwrap();
        assert_eq!(runtime.probe_error.as_deref(), Some("Could not start the coding agent."));
        assert!(matches!(runtime.auth_state, AuthState::Unknown));
    }
    #[test]
    fn npm_path_expansion_is_rooted_at_shim() {
        let base = PathBuf::from("C:/Users/me/AppData/Roaming/npm");
        let expanded = expand_shim_vars("%dp0%/node_modules/opencode.exe", &base);
        assert!(expanded.contains("C:/Users/me/AppData/Roaming/npm/node_modules/opencode.exe"));
        assert!(!expanded.contains("%dp0%"));
    }
    #[test]
    fn tokenizes_wrapper_args() {
        assert_eq!(
            quoted_tokens("\"C:/npm/node.exe\" \"C:/npm/tool.js\" %*"),
            vec!["C:/npm/node.exe", "C:/npm/tool.js", "%*"]
        );
    }
    #[test]
    fn hash_is_stable() {
        assert_eq!(short_hash("abc"), short_hash("abc"));
    }
    // npm's `.cmd` shims exist only on Windows.
    #[cfg(windows)]
    #[test]
    fn npm_wrapper_fixtures_resolve_native_exes_and_node_scripts() {
        let root = std::env::temp_dir().join(format!("retinue-fixture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for dir in [
            "node_modules/@anthropic-ai/claude-code/bin",
            "node_modules/opencode-ai/bin",
            "node_modules/@openai/codex/bin",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for p in [
            root.join("node_modules/@anthropic-ai/claude-code/bin/claude.exe"),
            root.join("node_modules/opencode-ai/bin/opencode.exe"),
            root.join("node.exe"),
            root.join("node_modules/@openai/codex/bin/codex.js"),
        ] {
            std::fs::write(p, b"fixture").unwrap();
        }
        for name in ["npm-claude.cmd", "npm-opencode.cmd", "npm-codex.cmd"] {
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/fixtures")
                .join(name);
            let resolved =
                resolve_npm_shim_content(&std::fs::read_to_string(fixture).unwrap(), &root)
                    .unwrap();
            assert!(resolved.executable.is_file());
            assert!(!resolved.executable.to_string_lossy().ends_with(".cmd"));
            if name.contains("codex") {
                assert!(resolved.executable.ends_with("node.exe"));
                assert!(resolved.args[0].ends_with("codex.js"));
            } else {
                assert!(resolved.args.is_empty());
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }
    #[tokio::test]
    async fn resolver_never_returns_a_powershell_script() {
        assert!(!executable_extensions().contains(&".ps1"));
    }
    #[test]
    fn opencode_auth_list_keeps_only_allowlisted_gateways_and_exact_state_bits() {
        let fake_cli_output = "opencode-go configured sk-fixture-NEVER-FORWARD-0123456789\nopencode signed in\nopencode-go unauthenticated\nopencode-go logged out\nsk-fixture-NEVER-FORWARD-0123456789 configured";
        let states = parse_opencode_auth_list(fake_cli_output).unwrap();
        assert!(matches!(states.get("opencode"), Some(AuthState::Authenticated)));
        assert!(matches!(states.get("opencode-go"), Some(AuthState::Unauthenticated)));
        assert_eq!(states.len(), 2);
        let forwarded = serde_json::to_string(&states).unwrap();
        assert!(!forwarded.contains("sk-fixture"));
        assert!(!forwarded.contains("NEVER-FORWARD"));
    }
    #[test]
    fn fake_cli_process_auth_output_is_reduced_before_runtime_state() {
        let executable = std::env::current_exe().unwrap();
        let args = ["--exact", "tests::fake_opencode_auth_cli_process_fixture", "--nocapture"];
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (success, output) = runtime.block_on(safe_status_output(&executable, &args, &SpawnCounter::detached())).unwrap();
        assert!(success);
        let states = parse_opencode_auth_list(&output).unwrap();
        assert!(matches!(states.get("opencode-go"), Some(AuthState::Unauthenticated)));
        assert!(!states.keys().any(|key| key.contains("sk-fixture")));
        let dto = serde_json::to_string(&states).unwrap();
        assert!(!dto.contains("sk-fixture"));
    }
    #[test]
    fn fake_opencode_auth_cli_process_fixture() {
        println!("opencode-go unauthenticated sk-fixture-NEVER-FORWARD-0123456789");
        println!("sk-fixture-NEVER-FORWARD-0123456789 configured");
    }
    #[test]
    fn opencode_model_listing_fallback_is_gateway_scoped_and_discards_other_values() {
        let fixture = include_str!("../../retinue-adapter-acp/tests/fixtures/models-verbose.txt");
        let states = opencode_model_gateways(fixture);
        assert_eq!(states.len(), 2);
        assert!(states.values().all(|state| matches!(state, AuthState::Authenticated)));
        assert!(states.contains_key("opencode"));
        assert!(states.contains_key("opencode-go"));
        let forwarded = serde_json::to_string(&states).unwrap();
        assert!(!forwarded.contains("Big Pickle"));
        assert!(!forwarded.contains("deepseek"));
        assert!(opencode_model_gateways("opencode-go/model-a\n{broken").is_empty());
        assert!(parse_opencode_auth_list("Provider | Auth\nopencode-go | OAuth").is_none());
    }
    /// Fixture command that prints exactly one `row` line; the runtime appends
    /// the subcommand args, so on Windows `& rem` absorbs them.
    fn auth_fixture(row: &str) -> ResolvedCommand {
        #[cfg(windows)]
        {
            ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec!["/d".into(), "/c".into(), format!("echo {row}& rem")] }
        }
        #[cfg(not(windows))]
        {
            ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec!["-c".into(), format!("printf '%s\\n' '{row}'")] }
        }
    }
    #[test]
    fn opencode_v2_auth_list_maps_display_names_to_allowlisted_gateways() {
        let console = parse_opencode_auth_list("OpenCode Console  Default                     stored").unwrap();
        assert_eq!(console.len(), 1);
        assert!(matches!(console.get("opencode"), Some(AuthState::Authenticated)));
        assert!(matches!(aggregate_auth_states(&console), AuthState::Authenticated));

        let both = parse_opencode_auth_list("OpenCode Go  Default  stored\nOpenCode Console  Default  stored").unwrap();
        assert_eq!(both.len(), 2);
        assert!(matches!(both.get("opencode-go"), Some(AuthState::Authenticated)));
        assert!(matches!(both.get("opencode"), Some(AuthState::Authenticated)));

        let zen = parse_opencode_auth_list("OpenCode Zen  Default  stored").unwrap();
        assert_eq!(zen.len(), 1);
        assert!(matches!(zen.get("opencode"), Some(AuthState::Authenticated)));
    }
    #[tokio::test]
    async fn opencode_v2_auth_list_row_signs_in_on_the_calling_path() {
        let command = auth_fixture("OpenCode Console  Default                     stored");
        let SignIn { state, gateways, error, .. } = auth_status("opencode", &command.executable, &command.args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Authenticated));
        assert_eq!(gateways.len(), 1);
        assert!(matches!(gateways.get("opencode"), Some(AuthState::Authenticated)));
        assert!(error.is_none());
    }
    #[tokio::test]
    async fn opencode_v2_auth_list_unknown_status_is_a_quiet_unknown() {
        let command = auth_fixture("OpenCode Console  Default  mystery-state");
        let SignIn { state, gateways, error, .. } = auth_status("opencode", &command.executable, &command.args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Unknown));
        assert!(gateways.is_empty());
        assert!(error.is_none());
    }

    #[tokio::test]
    async fn opencode_v2_sign_in_skips_verbose_models_fallback() {
        let command = auth_fixture("opencode-go/glm-5.2");
        let spawns = SpawnCounter::new();
        let sign_in = auth_status("opencode", &command.executable, &command.args, Some("2.3.2"), &[], &spawns).await;
        assert!(matches!(sign_in.state, AuthState::Unknown));
        assert!(sign_in.error.is_none());
        assert_eq!(spawns.total(), 2, "only auth list and plain models run");
    }
    #[test]
    fn plain_models_listing_only_says_that_a_gateway_answered() {
        assert!(opencode_plain_model_listing_names_a_gateway("opencode-go/glm-5.2\nopencode/big-pickle"));
        assert!(opencode_plain_model_listing_names_a_gateway("opencode/big-pickle"));
        assert!(!opencode_plain_model_listing_names_a_gateway("anthropic/claude"));
        assert!(!opencode_plain_model_listing_names_a_gateway("opencode-go/"));
        assert!(!opencode_plain_model_listing_names_a_gateway(""));
    }
    #[tokio::test]
    async fn opencode_go_plain_models_is_a_quiet_unknown_not_a_sign_in() {
        let command = auth_fixture("opencode-go/glm-5.2");
        let SignIn { state, gateways, error, .. } = auth_status("opencode", &command.executable, &command.args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Unknown), "a model listing is not proof of sign-in");
        assert!(gateways.is_empty());
        assert!(error.is_none());
    }
    #[tokio::test]
    async fn opencode_zen_only_plain_models_is_a_quiet_unknown() {
        let command = auth_fixture("opencode/big-pickle");
        let SignIn { state, gateways, error, .. } = auth_status("opencode", &command.executable, &command.args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Unknown));
        assert!(gateways.is_empty());
        assert!(error.is_none());
    }
    fn opencode_temp_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("retinue-runtime-{label}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }
    #[test]
    fn opencode_v1_auth_file_presence_is_a_stored_credential() {
        let dir = opencode_temp_dir("opencode-v1-presence");
        let data_dir = dir.join(".local").join("share").join("opencode");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(
            data_dir.join("auth.json"),
            r#"{"opencode-go":{"type":"api","key":"fixture-secret"}}"#,
        )
        .unwrap();
        let environment = vec![("USERPROFILE".to_string(), dir.to_string_lossy().into_owned())];
        let states = opencode_stored_gateways(&environment).unwrap();
        assert_eq!(states.len(), 1);
        assert!(matches!(states.get("opencode-go"), Some(AuthState::Authenticated)));
        // The stored credential value never reaches runtime state.
        assert!(!serde_json::to_string(&states).unwrap().contains("fixture-secret"));
        // No data dir, no auth.json and no db: the check claims nothing.
        assert!(opencode_stored_gateways(&[]).is_none());
        assert_eq!(opencode_data_dir(&environment), Some(data_dir));
        assert_eq!(
            opencode_data_dir(&[("XDG_DATA_HOME".to_string(), "D:/data".to_string())]),
            Some(PathBuf::from("D:/data/opencode"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }
    /// 13 December 2026 (ADE watch item 7, Orca #60372): PowerShell 5's
    /// `-Encoding UTF8` writes a BOM, and `serde_json` rejects it.
    #[test]
    fn a_byte_order_mark_is_stripped_before_json_is_parsed() {
        assert_eq!(strip_utf8_bom(b"\xef\xbb\xbf{}"), b"{}");
        assert_eq!(strip_utf8_bom(b"{}"), b"{}", "a file without one is unchanged");
        assert_eq!(strip_utf8_bom(b""), b"");
        assert!(serde_json::from_slice::<serde_json::Value>(b"\xef\xbb\xbf{}").is_err(),
            "serde_json rejects exactly the mark the helper strips");
        let dir = opencode_temp_dir("opencode-v1-bom");
        let data_dir = dir.join(".local").join("share").join("opencode");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(
            data_dir.join("auth.json"),
            b"\xef\xbb\xbf{\"opencode-go\":{\"type\":\"api\",\"key\":\"fixture-secret\"}}",
        )
        .unwrap();
        let environment = vec![("USERPROFILE".to_string(), dir.to_string_lossy().into_owned())];
        let states = opencode_stored_gateways(&environment).expect("a BOM-prefixed auth.json is readable");
        assert!(matches!(states.get("opencode-go"), Some(AuthState::Authenticated)));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn opencode_v2_credential_db_presence_selects_only_the_integration_id() {
        let dir = opencode_temp_dir("opencode-v2-presence");
        let db = dir.join("opencode.db");
        {
            // The table deliberately has no `value` column: a query that
            // selected the secret column would fail here, so passing proves
            // only `integration_id` (and `active`) is read.
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("CREATE TABLE credential(integration_id TEXT, active INTEGER);").unwrap();
            conn.execute("INSERT INTO credential VALUES('opencode',1)", []).unwrap();
            conn.execute("INSERT INTO credential VALUES('anthropic',1)", []).unwrap();
        }
        let environment = vec![("OPENCODE_DB".to_string(), db.to_string_lossy().into_owned())];
        let states = opencode_stored_gateways(&environment).unwrap();
        assert_eq!(states.len(), 1);
        assert!(matches!(states.get("opencode"), Some(AuthState::Authenticated)));

        // An inactive credential is not a stored credential.
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute("UPDATE credential SET active=0", []).unwrap();
        }
        assert!(opencode_stored_gateways(&environment).is_none());

        // A database without the table, and a missing file, claim nothing.
        let empty = dir.join("empty.db");
        Connection::open(&empty).unwrap();
        assert!(credential_db_gateways(&empty).is_none());
        assert!(credential_db_gateways(&dir.join("absent.db")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
    #[tokio::test]
    async fn opencode_stored_credential_short_circuits_a_slow_auth_list() {
        let dir = opencode_temp_dir("opencode-presence-shortcut");
        let db = dir.join("opencode.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch("CREATE TABLE credential(integration_id TEXT, active INTEGER);").unwrap();
            conn.execute("INSERT INTO credential VALUES('opencode',1)", []).unwrap();
        }
        let environment = vec![("OPENCODE_DB".to_string(), db.to_string_lossy().into_owned())];
        #[cfg(windows)]
        let command = ResolvedCommand {
            executable: PathBuf::from("cmd.exe"),
            args: vec!["/d".into(), "/c".into(), "ping -n 30 127.0.0.1 > nul".into()],
        };
        #[cfg(not(windows))]
        let command = ResolvedCommand {
            executable: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "sleep 30".into()],
        };
        let result = timeout(Duration::from_secs(2), auth_status("opencode", &command.executable, &command.args, None, &environment, &SpawnCounter::detached())).await;
        let SignIn { state, gateways, error, .. } = result.expect("a stored credential must not wait on a slow CLI");
        assert!(matches!(state, AuthState::Authenticated));
        assert!(matches!(gateways.get("opencode"), Some(AuthState::Authenticated)));
        assert!(error.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
    #[tokio::test]
    async fn opencode_presence_check_without_a_credential_falls_through_to_the_cli() {
        let command = auth_fixture("OpenCode Console  Default  stored");
        let SignIn { state, gateways, error, .. } = auth_status("opencode", &command.executable, &command.args, None, &[], &SpawnCounter::detached()).await;
        assert!(matches!(state, AuthState::Authenticated));
        assert!(matches!(gateways.get("opencode"), Some(AuthState::Authenticated)));
        assert!(error.is_none());
        // A data dir with neither auth.json nor a database also claims nothing.
        let dir = opencode_temp_dir("opencode-presence-empty");
        let data_dir = dir.join(".local").join("share").join("opencode");
        std::fs::create_dir_all(&data_dir).unwrap();
        assert!(opencode_stored_gateways(&[("USERPROFILE".to_string(), dir.to_string_lossy().into_owned())]).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A CLI that answers the two probes a table provider gets: `--version`,
    /// then `--help` naming the ACP flag it is launched with.
    fn acp_fixture() -> ResolvedCommand {
        #[cfg(windows)]
        { ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec!["/d".into(), "/c".into(), "echo 4.5.6 & echo --acp".into()] } }
        #[cfg(not(windows))]
        { ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec!["-c".into(), "printf '4.5.6\\n--acp\\n'".into()] } }
    }

    #[tokio::test]
    async fn a_table_provider_is_discovered() {
        for (id, display, command) in [("antigravity", "Antigravity", "agy")] {
            let row = discover_one(id, Some(acp_fixture()), &[]).await.expect("the fixture answers both probes");
            assert_eq!(row.provider, id);
            assert_eq!(row.display_name, display);
            assert!(matches!(row.protocol_family, ProtocolFamily::Acp));
            assert_eq!(row.status, "online", "{:?}", row.probe_error);
            assert_eq!(row.version.as_deref(), Some("4.5.6"));
            // The ACP adapter's honest capabilities: sessions, turns, tools and
            // approvals; no resume, no usage, and nothing about files.
            assert_eq!(row.capabilities.get("permissions"), Some(&true), "{id}");
            assert_eq!(row.capabilities.get("newSession"), Some(&true));
            assert_eq!(row.capabilities.get("cancel"), Some(&true));
            assert_eq!(row.capabilities.get("resume"), Some(&false), "{id}");
            assert_eq!(row.capabilities.get("usage"), Some(&false), "{id}");
            // The table names the command discovery looked for.
            assert_eq!(acp_provider(id).map(|row| row.command), Some(command));
        }
    }

    #[tokio::test]
    async fn a_missing_provider_is_not_listed() {
        // Nothing on PATH: no row at all, exactly as for the three before it.
        assert!(discover_one("grok", None, &[]).await.is_none());
        // A CLI that does not advertise ACP is kept as an error row, never as
        // an online one, and is retried rather than negatively cached.
        #[cfg(windows)]
        let useless = ResolvedCommand { executable: PathBuf::from("cmd.exe"), args: vec!["/d".into(), "/c".into(), "echo 4.5.6".into()] };
        #[cfg(not(windows))]
        let useless = ResolvedCommand { executable: PathBuf::from("/bin/sh"), args: vec!["-c".into(), "printf '4.5.6\\n'".into()] };
        let row = discover_one("grok", Some(useless), &[]).await.expect("a failed probe keeps its row");
        assert_eq!(row.status, "error");
        assert_eq!(row.probe_step.as_deref(), Some("Protocol check"));
    }

    // 21 November 2026: Retinue's own copy, and the receipt that names it.
    #[test]
    fn a_managed_receipt_names_the_executable_and_the_root_it_hashes() {
        use serde_json::json;
        let data = std::env::temp_dir().join(format!("retinue-managed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let folder = managed_folder(&data, "claude");
        std::fs::create_dir_all(folder.join("2.1.330").join("bin")).unwrap();
        std::fs::write(folder.join("2.1.330").join("bin").join("claude.exe"), b"MZ").unwrap();
        let receipt = serde_json::json!({"version": "2.1.330", "entry": "bin/claude.exe", "digest": "abc", "bytes": 2});
        std::fs::write(folder.join(MANAGED_RECEIPT), receipt.to_string()).unwrap();
        let entry = managed_entry(&data, "claude").expect("the receipt names a real file");
        assert_eq!(entry.version, "2.1.330");
        assert_eq!(entry.digest, "abc");
        assert_eq!(entry.root, folder);
        assert_eq!(entry.command.executable, folder.join("2.1.330").join("bin").join("claude.exe"));
        assert_eq!(entry.command.args, Vec::<String>::new());
        // The runtime id hashes the provider's managed root, so a new version
        // folder is the same runtime (21 November 2026: a moved executable
        // orphaned every bot on it).
        assert_eq!(short_hash(&entry.root.to_string_lossy()), short_hash(&managed_folder(&data, "claude").to_string_lossy()));
        // The receipt is what discovery reads, and every damage shape is
        // refused rather than launched.
        for damaged in [
            json!({"version": "2.1.330", "entry": "../outside.exe"}),
            json!({"version": "..", "entry": "claude.exe"}),
            json!({"version": "2.1.330", "entry": "C:/Windows/System32/cmd.exe"}),
            json!({"version": "2.1.330", "entry": "bin/missing.exe"}),
            json!({"entry": "bin/claude.exe"}),
        ] {
            std::fs::write(folder.join(MANAGED_RECEIPT), damaged.to_string()).unwrap();
            assert!(managed_entry(&data, "claude").is_none(), "{damaged}");
        }
        std::fs::write(folder.join(MANAGED_RECEIPT), b"{not json").unwrap();
        assert!(managed_entry(&data, "claude").is_none());
        std::fs::remove_file(folder.join(MANAGED_RECEIPT)).unwrap();
        assert!(managed_entry(&data, "claude").is_none(), "no receipt is no managed copy");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_receipt_entry_cannot_be_a_path_that_escapes() {
        for good in ["claude.exe", "bin/claude.exe", "package\\bin\\opencode.exe"] {
            assert!(safe_relative_entry(good), "{good}");
        }
        for bad in ["", "../claude.exe", "/etc/passwd", "C:\\Windows\\cmd.exe", "bin/../../x.exe", "..", "..\\..\\x.exe", "bin//x", "./x"] {
            assert!(!safe_relative_entry(bad), "{bad}");
        }
        assert!(safe_version_folder("2.1.330") && safe_version_folder("1.6.0-beta.2"));
        for bad in ["", ".", "..", "a/b", "a\\b", "a b"] {
            assert!(!safe_version_folder(bad), "{bad}");
        }
    }
}
