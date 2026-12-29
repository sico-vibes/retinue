use std::{io, sync::{Arc, Mutex}};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStderr, ChildStdin, Command},
    sync::mpsc,
    task::JoinHandle,
    time::{timeout, Duration},
};
use std::process::Command as StdCommand;

pub mod appimage;
pub mod bounded;
pub mod ownership;

#[cfg(windows)]
const CREATE_SUSPENDED: u32 = 0x0000_0004;
/// A console program started by a process with no console of its own gets a
/// console window; this is the flag that stops it (`apps/desktop` is built as a
/// GUI application, so every child it starts would otherwise show one).
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Starts each child in an isolated process group where the platform supports it,
/// with no console window and, until `ProcessTree::attach`, paused so nothing it
/// starts escapes its tree. Windows has no getter for creation flags, so a test
/// that reads source cannot substitute for this pair: the spawn-scan gate in the
/// daemon (`spawn_window_tests`) names this function and `hide_window` as the two
/// ways a spawn is made windowless.
pub fn prepare_command(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.as_std_mut().process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.as_std_mut().creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }
    #[cfg(not(any(unix, windows)))]
    let _ = command;
}

/// Configures a standard-library child with the same process-tree guarantees.
pub fn prepare_std_command(command: &mut StdCommand) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    }
}

/// Hides a child that is not job-owned and must run to completion: no console
/// window, and no suspension, so it needs no `ProcessTree::attach`. Off Windows
/// this does nothing.
pub fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.as_std_mut().creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// `hide_window` for a standard-library child.
pub fn hide_std_window(command: &mut StdCommand) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Owns the provider process tree. Windows descendants are killed when the job
/// handle closes; Unix descendants share the child process group. The record
/// names the child for the next start's sweep if this process dies abruptly.
pub struct ProcessTree {
    #[cfg(unix)]
    process_group: i32,
    /// The child as it was when attached, so a reused pid is never walked.
    #[cfg(unix)]
    root: Option<ownership::ProcessIdentity>,
    #[cfg(windows)]
    job: isize,
    process_id: u32,
    _record: Option<ownership::RecordGuard>,
}

/// Serializes child stdin through an independent writer task so adapter event
/// readers continue draining stdout and stderr while a child is not reading.
pub struct StdinWriter {
    sender: Option<mpsc::Sender<Vec<u8>>>,
    task: JoinHandle<()>,
}

impl StdinWriter {
    pub fn new(mut stdin: ChildStdin) -> Self {
        let (sender, mut receiver) = mpsc::channel::<Vec<u8>>(32);
        let task = tokio::spawn(async move {
            while let Some(bytes) = receiver.recv().await {
                if stdin.write_all(&bytes).await.is_err() {
                    break;
                }
                if stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        Self {
            sender: Some(sender),
            task,
        }
    }

    /// Queue a write without waiting on a potentially blocked OS pipe.
    pub async fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let sender = self.sender.as_ref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "child stdin is closed")
        })?;
        sender.try_send(bytes.to_vec()).map_err(|error| {
            io::Error::new(io::ErrorKind::WouldBlock, error.to_string())
        })
    }

    /// Close stdin, allow the child a short graceful exit, then kill its whole
    /// owned tree and wait for the direct child if it does not exit in time.
    /// A second close does nothing: two owners can race to release an idle child
    /// (an idle release and `close_session`), and polling an already-finished
    /// writer task panics (14 December 2026).
    pub async fn close(&mut self, child: &mut Child, tree: &ProcessTree) {
        if self.sender.is_none() { return; }
        // Read while the child is alive: once it exits, what it started belongs to init.
        let started = tree.outside_group();
        self.close_child(child, tree).await;
        ownership::kill_listed(&started);
    }

    async fn close_child(&mut self, child: &mut Child, tree: &ProcessTree) {
        self.sender = None;
        if timeout(Duration::from_millis(500), &mut self.task)
            .await
            .is_err()
        {
            let _ = tree.kill_tree().await;
            let _ = child.kill().await;
            let _ = timeout(Duration::from_secs(2), child.wait()).await;
            return;
        }
        if timeout(Duration::from_millis(500), child.wait())
            .await
            .is_err()
        {
            let _ = tree.kill_tree().await;
            let _ = child.kill().await;
            let _ = timeout(Duration::from_secs(2), child.wait()).await;
            return;
        }
        // The direct child can exit on its own while a grandchild keeps the
        // pipe (and so this process) alive, which is how one `opencode acp`
        // left its `opencode serve --stdio` behind. Close always ends the whole
        // owned tree, even after a clean exit: T3 Code's `killTree` is the
        // baseline for every provider close (11 December 2026).
        let _ = tree.kill_tree().await;
    }
}

/// How a child that closed its output ended, in words: its exit code, or the signal
/// that stopped it. None when it has not ended a second later.
pub async fn how_it_ended(child: &mut Child) -> Option<String> {
    let status = timeout(Duration::from_secs(1), child.wait()).await.ok()?.ok()?;
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return Some(format!("stopped by signal {signal}"));
    }
    status.code().map(|code| format!("exit code {code}"))
}

/// The end of what a child writes to its error output. It is read for as long as the child
/// runs: once the pipe closes, the child's next write fails, and some agents die of that
/// (25 December 2026).
pub struct ErrorOutput {
    kept: Arc<Mutex<Vec<u8>>>,
    reading: JoinHandle<()>,
}

impl ErrorOutput {
    const KEPT: usize = 8 * 1024;
    const LINE: usize = 240;

    pub fn read(mut from: ChildStderr) -> Self {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let tail = Arc::clone(&kept);
        let reading = tokio::spawn(async move {
            let mut chunk = [0u8; 4096];
            while let Ok(read @ 1..) = from.read(&mut chunk).await {
                let mut tail = tail.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                tail.extend_from_slice(&chunk[..read]);
                let excess = tail.len().saturating_sub(Self::KEPT);
                tail.drain(..excess);
            }
        });
        Self { kept, reading }
    }

    /// The last line the child wrote, as `": the line"` for the end of a sentence, or nothing.
    /// Asked once the child has ended; a grandchild may still hold the pipe open, so this
    /// waits half a second at most. A JSON log record is no sentence and is passed over. The
    /// line is the provider's own text: the daemon hides credentials in it before anyone
    /// reads it.
    pub async fn last_words(mut self) -> String {
        let _ = timeout(Duration::from_millis(500), &mut self.reading).await;
        let kept = self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        String::from_utf8_lossy(&kept).lines().rev().map(str::trim).find(|line| !line.is_empty() && !line.starts_with('{'))
            .map(|line| format!(": {}", line.chars().take(Self::LINE).collect::<String>())).unwrap_or_default()
    }
}

impl ProcessTree {
    /// Puts an agent, and everything it starts from now on, a little behind the
    /// owner's own programs, so a build an agent runs does not make the window
    /// stutter. A computer with nothing else to do runs it as fast as before.
    pub fn lower_priority(&self) {
        #[cfg(unix)]
        {
            const PRIO_PROCESS: i32 = 0;
            const PRIO_PGRP: i32 = 1;
            const BEHIND: i32 = 5;
            unsafe extern "C" {
                fn getpriority(which: i32, who: u32) -> i32;
                fn setpriority(which: i32, who: u32, priority: i32) -> i32;
            }
            unsafe { setpriority(PRIO_PGRP, self.process_group as u32, getpriority(PRIO_PROCESS, 0) + BEHIND) };
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{OpenProcess, SetPriorityClass, BELOW_NORMAL_PRIORITY_CLASS, PROCESS_SET_INFORMATION}};
            unsafe {
                let process = OpenProcess(PROCESS_SET_INFORMATION, 0, self.process_id);
                if !process.is_null() { SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS); CloseHandle(process); }
            }
        }
    }

    pub fn attach(child: &mut Child) -> io::Result<Self> {
        let process_id = child.id().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "child process has exited"))?;
        match Self::attach_process_id(process_id) {
            Ok(tree) => Ok(tree),
            Err(error) => {
                let _ = child.start_kill();
                Err(error)
            }
        }
    }

    /// Attaches a process created outside Tokio to the same platform tree owner.
    /// On Unix, callers must have placed the process in its own group first.
    pub fn attach_process_id(process_id: u32) -> io::Result<Self> {
        Self::attach_process_id_inner(process_id, true)
    }

    /// Attaches a process that is already running and was **not** started
    /// suspended, such as a terminal's shell (28 November 2026). It is otherwise
    /// the same job object, and is the reason `attach_process_id` cannot be used
    /// for a PTY child: that one resumes a suspended primary thread, which a
    /// running child does not have.
    pub fn attach_running_process_id(process_id: u32) -> io::Result<Self> {
        Self::attach_process_id_inner(process_id, false)
    }

    fn attach_process_id_inner(process_id: u32, resume: bool) -> io::Result<Self> {
        // Only Windows resumes a suspended primary thread; elsewhere the flag is unused.
        #[cfg(not(windows))]
        let _ = resume;
        #[cfg(unix)]
        {
            Ok(Self { process_group: process_id as i32, root: ownership::identity(process_id), process_id, _record: ownership::record_child(process_id) })
        }
        #[cfg(windows)]
        {
            use std::{mem::size_of, ptr};
            use windows_sys::Win32::{
                Foundation::CloseHandle,
                System::{
                    JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation, SetInformationJobObject},
                    Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE},
                },
            };
            unsafe {
                let job = CreateJobObjectW(ptr::null(), ptr::null());
                if job.is_null() { return Err(io::Error::last_os_error()); }
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let configured = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &limits as *const _ as *const _,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if configured == 0 {
                    let error = io::Error::last_os_error();
                    CloseHandle(job);
                    return Err(error);
                }
                let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, process_id);
                if process.is_null() {
                    let error = io::Error::last_os_error();
                    CloseHandle(job);
                    return Err(error);
                }
                let assigned = AssignProcessToJobObject(job, process);
                CloseHandle(process);
                if assigned == 0 {
                    let error = io::Error::last_os_error();
                    CloseHandle(job);
                    return Err(error);
                }
                // The record is on disk before the suspended child runs, so an
                // abrupt death between spawn and record cannot leak it.
                let record = ownership::record_child(process_id);
                if resume {
                    if let Err(error) = resume_primary_thread(process_id) {
                        let _ = windows_sys::Win32::System::JobObjects::TerminateJobObject(job, 1);
                        CloseHandle(job);
                        return Err(error);
                    }
                }
                Ok(Self { job: job as isize, process_id, _record: record })
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (process_id, resume);
            Ok(Self { process_id, _record: ownership::record_child(process_id) })
        }
    }

    /// The direct child's pid, for a caller that reports it.
    pub fn process_id(&self) -> u32 {
        self.process_id
    }

    /// What the child started that is not in its process group. Claude Code runs each
    /// command in a group of its own, so on Linux the group kill alone left dev
    /// servers running after a Stop (macOS has no `/proc` to read, so it still does there). A program that detached itself on purpose (its
    /// parent has exited) is not listed and is left alone. Windows needs no list: the
    /// job object holds every descendant.
    fn outside_group(&self) -> Vec<ownership::ProcessIdentity> {
        #[cfg(unix)]
        { self.root.as_ref().map(ownership::descendants).unwrap_or_default() }
        #[cfg(not(unix))]
        { Vec::new() }
    }

    /// Force-terminates the entire owned tree.
    pub fn terminate(&self) -> io::Result<()> {
        #[cfg(unix)]
        {
            // `prepare_command` places the child in a process group named for its pid.
            unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
            let started = self.outside_group();
            let result = unsafe { kill(-self.process_group, 9) };
            ownership::kill_listed(&started);
            if result == 0 { return Ok(()); }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(3) { return Ok(()); }
            Err(error)
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            let result = unsafe { TerminateJobObject(self.job as _, 1) };
            if result != 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
        }
        #[cfg(not(any(unix, windows)))]
        { Ok(()) }
    }

    /// Ends the whole tree the way T3 Code's `killTree` does: on Windows a
    /// `taskkill /pid <pid> /T /F` from System32, with the job object as the
    /// extra guarantee (and the fallback when taskkill cannot help, as when the
    /// direct child has already exited and only a detached grandchild remains).
    /// On Unix the child's process group is killed. Every provider close and
    /// the daemon's shutdown go through here (11 December 2026).
    pub async fn kill_tree(&self) -> io::Result<()> {
        #[cfg(windows)]
        {
            let mut command = Command::new(ownership::taskkill_path());
            hide_window(&mut command);
            command
                .arg("/pid")
                .arg(self.process_id.to_string())
                .arg("/T")
                .arg("/F")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .kill_on_drop(true);
            let _ = timeout(Duration::from_secs(5), command.status()).await;
            // taskkill cannot walk a tree whose root is already gone; the job
            // still holds every descendant started under it.
            let _ = self.terminate();
            Ok(())
        }
        #[cfg(unix)]
        {
            let result = self.terminate();
            // An attached running process may not lead its own group; end the
            // direct child too, as T3's killTree does on every platform.
            unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
            unsafe { let _ = kill(self.process_id as i32, 9); }
            result
        }
        #[cfg(not(any(unix, windows)))]
        {
            self.terminate()
        }
    }
}

#[cfg(windows)]
fn resume_primary_thread(process_id: u32) -> io::Result<()> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Thread32First, Thread32Next, THREADENTRY32,
            TH32CS_SNAPTHREAD,
        },
        System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
    };
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut found = Thread32First(snapshot, &mut entry) != 0;
        while found && entry.th32OwnerProcessID != process_id {
            found = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        if !found {
            return Err(io::Error::new(io::ErrorKind::NotFound, "suspended process thread was not found"));
        }
        let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
        if thread.is_null() {
            return Err(io::Error::last_os_error());
        }
        let resumed = ResumeThread(thread);
        CloseHandle(thread);
        if resumed == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::CloseHandle;
            if self.job != 0 { CloseHandle(self.job as _); }
        }
        #[cfg(unix)]
        { let _ = self.terminate(); }
    }
}
