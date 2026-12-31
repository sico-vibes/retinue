//! The version and protocol probes, remembered per binary build (21 November
//! 2026, performance item 7).
//!
//! Discovery asks each installed CLI two cheap questions by starting it: what
//! version it is (`--version`) and whether it speaks the protocol Retinue needs
//! (`--help`, or `app-server --help`). Those answers only change when the CLI
//! changes, so they are kept here between launches — Pandacode's approach
//! (`docs/research/performance-2026-11.md` §3.6, §6.7).
//!
//! An npm shim is `node.exe <package>/bin/cli.js`: `node.exe` does not change
//! when the package updates, so the key includes the resolved arguments and the
//! stamps cover the script and the script's `package.json` too (owner report,
//! 31 December 2026: Codex 0.169.0 stayed in the cache after the CLI updated to
//! 0.180.0 because only `node.exe` was fingerprinted).
//!
//! * A **hit** needs every stamp to match. A replaced or rebuilt CLI, or an
//!   updated npm package, is a miss and is probed again, and an explicit scan
//!   (`runtime.refresh {force:true}`) ignores the cache entirely.
//! * **Failures are never cached.** A protocol check that failed is retried on
//!   the next scan, exactly as before.
//! * The answer's **age** is carried to the runtime row (`probeCachedAgeMs`), so
//!   Settings can say how old the check is.
//! * **Nothing here is a secret.** The file holds executable paths, sizes,
//!   modification times, version labels and one boolean per binary.
//!
//! The sign-in state is *not* cached: it changes without the binary changing,
//! and a stale "signed in" would be a lie. Only the two probes above are.

use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// Bumped when the file's meaning changes; an older file is ignored, not read.
const CACHE_VERSION: u32 = 2;

/// One file's identity: its path, size and modification time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub path: String,
    pub size: u64,
    /// Modification time in Unix milliseconds. `-1` means it could not be read,
    /// and such an entry never matches.
    pub modified_ms: i64,
}

/// One CLI's answer, with the identity it was read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeEntry {
    /// The resolved executable, as the runtime row names it.
    pub path: String,
    /// The resolved arguments (an npm shim's script path); also part of the key.
    pub args: Vec<String>,
    /// The executable, any script argument, and that package's `package.json`:
    /// every file that changes when the CLI or its npm package updates.
    pub stamps: Vec<FileStamp>,
    pub version: Option<String>,
    /// The protocol check passed when this entry was written. Entries that did
    /// not pass are never stored.
    pub protocol_ok: bool,
    /// When the version and protocol probes actually ran (Unix milliseconds).
    /// Filling in a version that failed then does not move it.
    pub checked_at_ms: i64,
}

impl ProbeEntry {
    /// How old this answer was when it was served, in milliseconds.
    pub fn age_ms(&self, now_ms: i64) -> u64 {
        now_ms.saturating_sub(self.checked_at_ms).max(0) as u64
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProbeFile {
    version: u32,
    entries: BTreeMap<String, ProbeEntry>,
}

/// The cache in memory, with the file it was loaded from (if any).
#[derive(Debug, Default)]
pub struct ProbeCache {
    path: Option<PathBuf>,
    entries: BTreeMap<String, ProbeEntry>,
}

/// The key a resolved command is cached under: the executable and its
/// arguments. Windows paths are case-insensitive, so the key is lowercased; the
/// entry keeps the paths as they were resolved.
pub fn cache_key(executable: &Path, args: &[String]) -> String {
    let executable = executable.to_string_lossy().to_lowercase();
    if args.is_empty() {
        return executable;
    }
    let args = args.iter().map(|arg| arg.to_lowercase()).collect::<Vec<_>>().join("\u{1f}");
    format!("{executable}\u{1f}{args}")
}

/// Size and modification time, both read from the file the CLI actually runs.
/// `None` when the file cannot be read (then nothing is cached for it).
pub fn file_identity(executable: &Path) -> Option<(u64, i64)> {
    let metadata = std::fs::metadata(executable).ok()?;
    let modified = metadata.modified().ok()?;
    let modified_ms = modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64;
    Some((metadata.len(), modified_ms))
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let (size, modified_ms) = file_identity(path)?;
    Some(FileStamp { path: path.to_string_lossy().into_owned(), size, modified_ms })
}

/// Every file whose change means a resolved command is a different build: the
/// executable, any argument that is a file (an npm shim's script), and the
/// `package.json` of the package that owns that script. Updating the npm
/// package rewrites those even when `node.exe` stays the same.
pub fn command_stamps(executable: &Path, args: &[String]) -> Option<Vec<FileStamp>> {
    let mut stamps = vec![file_stamp(executable)?];
    for arg in args {
        let path = PathBuf::from(arg);
        if !path.is_file() {
            continue;
        }
        stamps.push(file_stamp(&path)?);
        if let Some(dir) = path.parent() {
            for ancestor in dir.ancestors().take(4) {
                let manifest = ancestor.join("package.json");
                if manifest.is_file() {
                    stamps.push(file_stamp(&manifest)?);
                    break;
                }
            }
        }
    }
    Some(stamps)
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as i64).unwrap_or(0)
}

impl ProbeCache {
    /// Loads the cache at `path`; a missing or unreadable file is an empty cache,
    /// never an error, so a broken cache cannot stop a start.
    pub fn at(path: Option<PathBuf>) -> Self {
        let entries = path.as_deref().and_then(read_entries).unwrap_or_default();
        Self { path, entries }
    }

    /// A cache that is never written: used where a scan needs no memory (tests,
    /// and `discover()` keeping its old signature).
    pub fn empty() -> Self {
        Self::default()
    }

    fn file(&self) -> ProbeFile {
        ProbeFile { version: CACHE_VERSION, entries: self.entries.clone() }
    }

    /// The entry for this command, only when it describes every file as it is
    /// now and its protocol check passed. `force` is the caller's business: an
    /// explicit scan simply does not call this.
    pub fn lookup(&self, executable: &Path, args: &[String]) -> Option<&ProbeEntry> {
        let entry = self.entries.get(&cache_key(executable, args))?;
        if !entry.protocol_ok || entry.args != args {
            return None;
        }
        let live = command_stamps(executable, args)?;
        let saved = &entry.stamps;
        (live.len() == saved.len()
            && live.iter().zip(saved).all(|(live, saved)| {
                live.path.eq_ignore_ascii_case(&saved.path)
                    && live.size == saved.size
                    && live.modified_ms == saved.modified_ms
            }))
        .then_some(entry)
    }

    /// Keeps an answer that was actually probed now. Entries whose protocol check
    /// failed are dropped rather than stored.
    pub fn record(&mut self, entry: ProbeEntry) {
        let key = cache_key(Path::new(&entry.path), &entry.args);
        if !entry.protocol_ok {
            self.entries.remove(&key);
        } else {
            self.entries.insert(key, entry);
        }
    }

    /// Forgets binaries this scan did not see, so the file stays bounded to what
    /// is installed. A provider that is switched off is not resolved at all, so
    /// turning it back on probes it once.
    pub fn retain_seen(&mut self, seen: &BTreeSet<String>) {
        self.entries.retain(|key, _| seen.contains(key));
    }

    /// How many binaries this scan saw, for the log line and the example.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Writes the cache where it was loaded from, replacing the file in one
    /// rename so a crash mid-write cannot leave half a file. A cache with no
    /// path is memory-only.
    pub fn save(&self) -> Result<(), std::io::Error> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(&self.file()).map_err(std::io::Error::other)?;
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, path)
    }
}

fn read_entries(path: &Path) -> Option<BTreeMap<String, ProbeEntry>> {
    let text = std::fs::read_to_string(path).ok()?;
    let file: ProbeFile = serde_json::from_str(&text).ok()?;
    (file.version == CACHE_VERSION).then_some(file.entries)
}

/// Counts the CLI processes one scan started, so the daemon's log and the
/// timing example can say what a launch cost. One atomic add per spawn.
#[derive(Debug, Clone, Default)]
pub struct SpawnCounter(Arc<AtomicU64>);

impl SpawnCounter {
    pub fn new() -> Self {
        Self::default()
    }

    /// A counter nobody reads, for a probe outside a scan.
    pub fn detached() -> Self {
        Self::default()
    }

    pub fn count(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    pub fn total(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(executable: &Path, args: &[String]) -> ProbeEntry {
        ProbeEntry {
            path: executable.to_string_lossy().into_owned(),
            args: args.to_vec(),
            stamps: command_stamps(executable, args).unwrap(),
            version: Some("1.2.3".into()),
            protocol_ok: true,
            checked_at_ms: now_ms(),
        }
    }

    fn fixture(name: &str, bytes: &[u8]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("retinue-probe-cache-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cli.exe");
        std::fs::write(&file, bytes).unwrap();
        (dir, file)
    }

    #[test]
    fn a_hit_needs_the_same_path_size_and_modification_time() {
        let (dir, file) = fixture("identity", b"first build");
        let no_args: &[String] = &[];
        let mut cache = ProbeCache::empty();
        cache.record(entry(&file, no_args));
        assert!(cache.lookup(&file, no_args).is_some(), "an unchanged binary is served from the cache");

        // A rebuilt binary of the same size has a new modification time.
        let mut modified = entry(&file, no_args);
        modified.stamps[0].modified_ms += 1;
        cache.record(modified);
        assert!(cache.lookup(&file, no_args).is_none(), "a changed modification time is a miss");

        // A different size is a miss even under the same path.
        let mut resized = entry(&file, no_args);
        resized.stamps[0].size += 1;
        cache.record(resized);
        assert!(cache.lookup(&file, no_args).is_none(), "a changed size is a miss");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_npm_package_update_is_a_miss_because_its_script_and_manifest_are_stamped() {
        let dir = std::env::temp_dir().join(format!("retinue-probe-cache-npm-{}", std::process::id()));
        let package = dir.join("node_modules").join("pkg");
        std::fs::create_dir_all(package.join("bin")).unwrap();
        let node = dir.join("node.exe");
        let script = package.join("bin").join("cli.js");
        let manifest = package.join("package.json");
        std::fs::write(&node, b"node").unwrap();
        std::fs::write(&script, b"launcher").unwrap();
        std::fs::write(&manifest, r#"{"version":"0.169.0"}"#).unwrap();
        let args = vec![script.to_string_lossy().into_owned()];
        let mut cache = ProbeCache::empty();
        cache.record(entry(&node, &args));
        assert!(cache.lookup(&node, &args).is_some(), "the same node and package are served from the cache");

        // The same node.exe running another script is another command.
        let other = package.join("bin").join("other.js");
        std::fs::write(&other, b"launcher").unwrap();
        assert!(cache.lookup(&node, &[other.to_string_lossy().into_owned()]).is_none());

        // Updating the npm package rewrites package.json while node.exe stays the same.
        std::fs::write(&manifest, r#"{"version":"0.180.0-updated"}"#).unwrap();
        assert!(cache.lookup(&node, &args).is_none(), "an updated npm package is re-probed");

        // A changed script is a miss too.
        cache.record(entry(&node, &args));
        assert!(cache.lookup(&node, &args).is_some());
        std::fs::write(&script, b"launcher changed").unwrap();
        assert!(cache.lookup(&node, &args).is_none(), "an updated launcher script is re-probed");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_protocol_check_is_never_cached_and_the_age_is_reported() {
        let (dir, file) = fixture("failures", b"binary");
        let no_args: &[String] = &[];
        let mut cache = ProbeCache::empty();
        let mut failed = entry(&file, no_args);
        failed.protocol_ok = false;
        cache.record(failed);
        assert!(cache.is_empty(), "a failure is retried next scan");
        assert!(cache.lookup(&file, no_args).is_none());

        let stale = entry(&file, no_args);
        let age = stale.age_ms(stale.checked_at_ms + 5_000);
        assert_eq!(age, 5_000);
        assert_eq!(stale.age_ms(stale.checked_at_ms - 5_000), 0, "a clock that went backwards is not negative");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_cache_round_trips_through_its_file_and_drops_what_a_scan_did_not_see() {
        let (dir, file) = fixture("round-trip", b"binary bytes");
        let path = dir.join("runtime-probes.json");
        let no_args: &[String] = &[];
        let first = {
            let mut cache = ProbeCache::at(Some(path.clone()));
            cache.record(entry(&file, no_args));
            cache.save().unwrap();
            cache.lookup(&file, no_args).cloned()
        };
        // A second launch reads the same answer without a CLI being started.
        let mut second = ProbeCache::at(Some(path.clone()));
        assert_eq!(second.lookup(&file, no_args).cloned(), first);
        assert_eq!(second.len(), 1);
        // A scan that did not see this binary forgets it.
        second.retain_seen(&BTreeSet::new());
        assert!(second.is_empty());
        second.save().unwrap();
        assert!(ProbeCache::at(Some(path)).is_empty(), "the emptied cache is what the next launch reads");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_corrupt_or_future_file_is_an_empty_cache_not_an_error() {
        let (dir, _file) = fixture("corrupt", b"binary");
        let path = dir.join("runtime-probes.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(ProbeCache::at(Some(path.clone())).is_empty());
        std::fs::write(&path, r#"{"version":99,"entries":{}}"#).unwrap();
        assert!(ProbeCache::at(Some(path)).is_empty(), "a file from a newer shape is ignored");
        let _ = std::fs::remove_dir_all(dir);
    }
}
