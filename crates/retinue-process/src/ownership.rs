//! Which provider processes this daemon started (4 December 2026, lane B4).
//!
//! The idea and the safety rule are T3 Code's `apps/server/src/process/
//! providerProcesses.ts` (MIT, read-only copy under the lane's scratch folder):
//! each provider launch writes one immutable record
//! `<data>/provider-processes/<instance>.json` holding the owner's pid and
//! start time and the process's pid and start time, written to `.pending` and
//! renamed into place. At the next start, a record whose owner is no longer
//! running authorises stopping exactly the processes it names, matched by pid
//! **and** start time. Ownership is never inferred from an executable name,
//! command line or group membership, so an agent the owner started in their
//! own terminal is never touched. A record whose survivor cannot be stopped is
//! kept, so the next start retries.
//!
//! Windows compares file times; Unix compares the boot id and the process's
//! start time, so a pid reused after a reboot cannot match. T3 does the sweep
//! on Linux only; this implementation does it on Windows too, as the owner
//! asked on 11 December 2026.
//!
//! The record gates the child on Windows: `prepare_command` starts it
//! suspended, `ProcessTree::attach` assigns the job and writes the record, and
//! only then resumes it, so an abrupt daemon death cannot leave an unrecorded
//! provider behind.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// One process, named so that pid reuse cannot be mistaken for it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    #[serde(rename = "startTime")]
    pub start_time: String,
}

/// What one start-up sweep did. Counts only: no pid or path is logged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    pub records: usize,
    pub killed: usize,
    pub kept: usize,
    pub unreadable: usize,
}

#[derive(Debug, Deserialize, Serialize)]
struct OwnershipRecord {
    version: u32,
    #[serde(rename = "instanceId")]
    instance_id: String,
    owner: ProcessIdentity,
    processes: Vec<ProcessIdentity>,
}

static DIRECTORY: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn directory_slot() -> &'static Mutex<Option<PathBuf>> {
    DIRECTORY.get_or_init(|| Mutex::new(None))
}

/// Where this daemon writes its records. Called once at start-up, before any
/// provider can be spawned. Unset means "no records" (the in-process tests, the
/// console client and the sign-in checks do not need them).
pub fn set_directory(dir: PathBuf) {
    let _ = fs::create_dir_all(&dir);
    *directory_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(dir);
}

pub fn directory() -> Option<PathBuf> {
    directory_slot().lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// The identity of a running process, or `None` when it has already exited or
/// cannot be inspected. Public so a sweep test can name its own survivors.
pub fn identity(pid: u32) -> Option<ProcessIdentity> {
    platform::identity(pid)
}

/// Removes its record on a clean close. Left behind by a crash, which is the
/// case the next start's sweep is for.
pub(crate) struct RecordGuard {
    path: PathBuf,
}

impl Drop for RecordGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Writes the record for a provider just attached to a job. `None` when no
/// directory is configured, or when either process has already vanished, or
/// when the write fails; the job object still covers that launch.
pub(crate) fn record_child(pid: u32) -> Option<RecordGuard> {
    let dir = directory()?;
    record_in(&dir, pid)
}

fn record_in(dir: &Path, pid: u32) -> Option<RecordGuard> {
    let owner = identity(std::process::id())?;
    let child = identity(pid)?;
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos();
    let instance_id = format!("{}-{nanos}", std::process::id());
    let record = OwnershipRecord {
        version: 1,
        instance_id: instance_id.clone(),
        owner,
        processes: vec![child],
    };
    fs::create_dir_all(dir).ok()?;
    let path = dir.join(format!("{instance_id}.json"));
    let pending = dir.join(format!("{instance_id}.json.pending"));
    fs::write(&pending, serde_json::to_vec(&record).ok()?).ok()?;
    // A rename keeps a start-up sweep from reading a half-written record.
    fs::rename(&pending, &path).ok()?;
    Some(RecordGuard { path })
}

/// The configured sweep, for the daemon's start-up. No directory means nothing
/// to do.
pub fn sweep_configured() -> SweepReport {
    directory().map(|dir| sweep(&dir)).unwrap_or_default()
}

/// Stops the survivors of records whose owner is gone. Live owners are left
/// alone, so a second daemon sharing this data folder never kills the first
/// one's providers. Records whose survivors cannot all be stopped are kept.
pub fn sweep(dir: &Path) -> SweepReport {
    let mut report = SweepReport::default();
    let Ok(entries) = fs::read_dir(dir) else { return report };
    let this_process = identity(std::process::id());
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            report.unreadable += 1;
            continue;
        };
        let Ok(record) = serde_json::from_slice::<OwnershipRecord>(&bytes) else {
            // A `.pending` rename never lands here; anything else is not ours
            // to act on, and is never deleted.
            report.unreadable += 1;
            continue;
        };
        report.records += 1;
        if record.version != 1 {
            report.unreadable += 1;
            continue;
        }
        if this_process.as_ref().is_some_and(|own| same(own, &record.owner)) {
            // A record this very process wrote before a sweep (tests, or a
            // restart in the same pid): its children belong to us now.
            report.kept += 1;
            continue;
        }
        if identity(record.owner.pid).is_some_and(|owner| same(&owner, &record.owner)) {
            // Another live daemon owns these processes.
            report.kept += 1;
            continue;
        }
        let mut all_gone = true;
        // On Unix a dead root has no children left to find, so they are read first.
        #[cfg(unix)]
        let started = platform::descendants_of(&record.processes);
        for survivor in &record.processes {
            if !alive(survivor) {
                continue;
            }
            kill_tree_blocking(survivor.pid);
            if wait_until_gone(survivor, Duration::from_secs(2)) {
                report.killed += 1;
            } else {
                all_gone = false;
            }
        }
        // A provider can die before its helpers do, and taskkill /T then has no
        // root to walk. Their parent still points at the recorded pid, and their
        // own creation time is after the root's, which is the proof T3 uses.
        #[cfg(not(unix))]
        let started = platform::descendants_of(&record.processes);
        for orphan in started {
            if !alive(&orphan) {
                continue;
            }
            kill_tree_blocking(orphan.pid);
            if wait_until_gone(&orphan, Duration::from_secs(2)) {
                report.killed += 1;
            } else {
                all_gone = false;
            }
        }
        if all_gone {
            let _ = fs::remove_file(&path);
        } else {
            report.kept += 1;
        }
    }
    report
}

fn same(left: &ProcessIdentity, right: &ProcessIdentity) -> bool {
    left.pid == right.pid && left.start_time == right.start_time
}

fn alive(identity: &ProcessIdentity) -> bool {
    self::identity(identity.pid).is_some_and(|current| same(&current, identity))
}

fn wait_until_gone(identity: &ProcessIdentity, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if !alive(identity) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    !alive(identity)
}

/// Every live descendant of a process that is still the one named.
#[cfg(unix)]
pub(crate) fn descendants(root: &ProcessIdentity) -> Vec<ProcessIdentity> {
    // Ended already: nothing is left under its pid, and reading every process for
    // that answer would be paid on each ordinary close.
    if !alive(root) { return Vec::new(); }
    platform::descendants_of(std::slice::from_ref(root))
}

/// Ends each listed process that is still the one listed.
pub(crate) fn kill_listed(listed: &[ProcessIdentity]) {
    #[cfg(unix)]
    for process in listed.iter().filter(|process| alive(process)) {
        unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        unsafe { let _ = kill(process.pid as i32, 9); }
    }
    #[cfg(not(unix))]
    let _ = listed;
}

/// Stops one process and its descendants. Windows uses the System32 taskkill
/// (`/T /F`), the baseline T3 Code's `killTree` uses, and falls back to ending
/// the process itself; Unix kills its process group. A missing process is not
/// an error.
pub(crate) fn kill_tree_blocking(pid: u32) {
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new(taskkill_path());
        crate::hide_std_window(&mut command);
        let status = command
            .arg("/pid")
            .arg(pid.to_string())
            .arg("/T")
            .arg("/F")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let succeeded = status.map(|status| status.success()).unwrap_or(false);
        if !succeeded {
            platform::terminate(pid);
        }
    }
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // The child was started in its own process group (`prepare_command`),
        // so the group id is its pid. The direct kill covers a process that was
        // attached while already running and is not a group leader.
        unsafe {
            let _ = kill(-(pid as i32), 9);
            let _ = kill(pid as i32, 9);
        }
    }
    #[cfg(not(any(unix, windows)))]
    let _ = pid;
}

/// `<SystemRoot>\System32\taskkill.exe`, so a taskkill earlier on PATH cannot
/// be run in its place.
#[cfg(windows)]
pub(crate) fn taskkill_path() -> PathBuf {
    std::env::var_os("SystemRoot")
        .filter(|root| !root.is_empty())
        .map(|root| PathBuf::from(root).join("System32").join("taskkill.exe"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("taskkill.exe"))
}

#[cfg(windows)]
mod platform {
    use super::ProcessIdentity;
    use std::mem::size_of;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
            Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE},
        },
    };

    /// `STILL_ACTIVE` from `GetExitCodeProcess`; windows-sys does not export it.
    const STILL_ACTIVE: u32 = 259;

    /// The process's creation time as a decimal FILETIME count. Absolute on
    /// Windows, so it survives a reboot and a reused pid. A process that has
    /// exited is reported absent even while someone else still holds its
    /// handle, so a sweep never waits on a zombie kept alive by another client.
    pub(super) fn identity(pid: u32) -> Option<ProcessIdentity> {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let mut code: u32 = 0;
            if GetExitCodeProcess(process, &mut code) == 0 || code != STILL_ACTIVE {
                CloseHandle(process);
                return None;
            }
            let mut created = std::mem::zeroed::<FILETIME>();
            let mut exited = std::mem::zeroed::<FILETIME>();
            let mut kernel = std::mem::zeroed::<FILETIME>();
            let mut user = std::mem::zeroed::<FILETIME>();
            let ok = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
            CloseHandle(process);
            if ok == 0 {
                return None;
            }
            let value = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
            Some(ProcessIdentity { pid, start_time: value.to_string() })
        }
    }

    pub(super) fn terminate(pid: u32) {
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !process.is_null() {
                TerminateProcess(process, 1);
                CloseHandle(process);
            }
        }
    }

    fn snapshot() -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot.is_null() || snapshot == usize::MAX as *mut _ {
                return out;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut found = Process32FirstW(snapshot, &mut entry) != 0;
            while found {
                let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                out.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                found = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
        }
        out
    }

    /// A console host is not a provider or a helper and must not block a record:
    /// it can outlive the console's owner for minutes, and `taskkill` may refuse
    /// it. It is excluded from the kill set, never inferred as ownership.
    fn is_console_host(name: &str) -> bool {
        name.eq_ignore_ascii_case("conhost.exe") || name.eq_ignore_ascii_case("OpenConsole.exe")
    }

    /// Processes whose parent chain leads to a recorded process and which were
    /// created no earlier than it. A dead parent keeps its pid in the child's
    /// entry, which is how an orphaned helper is still proven to be ours.
    pub(super) fn descendants_of(roots: &[ProcessIdentity]) -> Vec<ProcessIdentity> {
        let parents = snapshot();
        let own = std::process::id();
        let mut found = Vec::new();
        for root in roots {
            let Some(root_start) = root.start_time.parse::<u64>().ok() else { continue };
            // The recorded pid may since belong to an unrelated process that
            // Windows reused it for. Its children name the same parent pid and
            // were created after the root, so they would pass the test below.
            // The root's own orphans were all created before that new process
            // started (the root had to die first), which bounds them.
            let reused_since = identity(root.pid)
                .filter(|now| now.start_time != root.start_time)
                .and_then(|now| now.start_time.parse::<u64>().ok());
            let mut held = std::collections::HashSet::from([root.pid]);
            let mut seen = std::collections::HashSet::from([root.pid]);
            let mut grew = true;
            while grew {
                grew = false;
                for &(pid, parent, ref name) in &parents {
                    if pid == own || seen.contains(&pid) || !held.contains(&parent) {
                        continue;
                    }
                    seen.insert(pid);
                    if is_console_host(name) {
                        // Seen, so the scan does not walk through it, but never killed.
                        held.insert(pid);
                        grew = true;
                        continue;
                    }
                    let Some(identity) = identity(pid) else { continue };
                    let created = identity.start_time.parse::<u64>().unwrap_or(0);
                    let direct_child_of_reused_root = parent == root.pid && reused_since.is_some_and(|since| created >= since);
                    if created >= root_start && !direct_child_of_reused_root {
                        found.push(identity);
                        held.insert(pid);
                        grew = true;
                    }
                }
            }
        }
        found
    }
}

#[cfg(unix)]
mod platform {
    use super::ProcessIdentity;
    use std::{
        collections::{HashMap, HashSet},
        sync::OnceLock,
    };

    fn boot_id() -> &'static str {
        static BOOT: OnceLock<String> = OnceLock::new();
        BOOT.get_or_init(|| {
            std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .map(|id| id.trim().to_owned())
                .unwrap_or_default()
        })
    }

    /// `/proc/<pid>/stat`, after the command name: state, ppid, ... The start
    /// time is field 22, so `starttime` is index 19 of what follows the `)`.
    /// A zombie has exited and is reported absent, even before it is reaped.
    fn stat(pid: u32) -> Option<(u32, String)> {
        let raw = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let close = raw.rfind(')')?;
        let rest = raw.get(close + 1..)?;
        let fields = rest.split_whitespace().collect::<Vec<_>>();
        if *fields.first()? == "Z" {
            return None;
        }
        let start = *fields.get(19)?;
        start.parse::<u64>().ok()?;
        Some((pid, format!("{}:{start}", boot_id())))
    }

    pub(super) fn identity(pid: u32) -> Option<ProcessIdentity> {
        let (pid, start_time) = stat(pid)?;
        Some(ProcessIdentity { pid, start_time })
    }

    fn parent_of(pid: u32) -> Option<u32> {
        let raw = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let close = raw.rfind(')')?;
        let rest = raw.get(close + 1..)?;
        rest.split_whitespace().nth(1)?.parse().ok()
    }

    pub(super) fn descendants_of(roots: &[ProcessIdentity]) -> Vec<ProcessIdentity> {
        let parent_by_pid = std::fs::read_dir("/proc")
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            .filter_map(|pid| parent_of(pid).map(|parent| (pid, parent)))
            .collect::<HashMap<_, _>>();
        let mut found = Vec::new();
        for root in roots {
            let Some(root_start) = root.start_time.rsplit(':').next().and_then(|start| start.parse::<u64>().ok()) else { continue };
            // Linux hands an orphan to init (or a subreaper), so a dead root has
            // no children left under its pid: any found there belong to an
            // unrelated process the pid was reused for. Walk only a root that is
            // still the recorded process.
            if identity(root.pid).is_none_or(|now| now.start_time != root.start_time) {
                continue;
            }
            let mut held = HashSet::from([root.pid]);
            let mut seen = HashSet::from([root.pid]);
            let mut grew = true;
            while grew {
                grew = false;
                for (&pid, &parent) in &parent_by_pid {
                    if seen.contains(&pid) || !held.contains(&parent) {
                        continue;
                    }
                    seen.insert(pid);
                    let Some(identity) = identity(pid) else { continue };
                    let Some(created) = identity.start_time.rsplit(':').next().and_then(|start| start.parse::<u64>().ok()) else { continue };
                    if created >= root_start {
                        found.push(identity);
                        held.insert(pid);
                        grew = true;
                    }
                }
            }
        }
        found
    }
}
