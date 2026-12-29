use retinue_process::{prepare_command, ProcessTree, StdinWriter};
use std::{fs, time::{Duration, SystemTime, UNIX_EPOCH}};

const NONREADING_CHILD_IO_TIMEOUT: Duration = Duration::from_secs(15);
use tokio::{io::AsyncReadExt, process::Command};

fn temp_root(label: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "retinue-process-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
    ));
    fs::create_dir_all(&root).unwrap();
    root
}

fn child_is_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output();
        output.ok().is_some_and(|out| String::from_utf8_lossy(&out.stdout).contains(&pid.to_string()))
    }
    #[cfg(unix)]
    {
        std::path::Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(not(any(windows, unix)))]
    { let _ = pid; false }
}

#[allow(dead_code)]
fn kill_direct(pid: u32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).output();
    }
    #[cfg(unix)]
    {
        unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        unsafe { let _ = kill(pid as i32, 9); }
    }
}

fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
    }
    #[cfg(unix)]
    {
        unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        unsafe {
            let _ = kill(-(pid as i32), 9);
            let _ = kill(pid as i32, 9);
        }
    }
}

/// Ends a fake tree even when an assertion panics, so a failed test leaves no
/// process holding the test binary or its output. The pid and start time are
/// matched again at drop, so a reused pid is never killed.
struct EndTreeOnDrop(Option<retinue_process::ownership::ProcessIdentity>);

impl EndTreeOnDrop {
    fn new(pid: u32) -> Self {
        Self(retinue_process::ownership::identity(pid))
    }
}

impl Drop for EndTreeOnDrop {
    fn drop(&mut self) {
        let Some(recorded) = &self.0 else { return };
        let still_same = retinue_process::ownership::identity(recorded.pid)
            .is_some_and(|now| now.start_time == recorded.start_time);
        if still_same {
            kill_tree(recorded.pid);
        }
    }
}

/// A fake provider started *outside* any job, so it stands in for a process an
/// older daemon (or an abandoned job) left behind.
fn spawn_fake_tree(root: &std::path::Path, label: &str) -> (std::process::Child, std::path::PathBuf) {
    let signal = root.join(format!("{label}.signal"));
    let pid_path = root.join(format!("{label}.pid"));
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
    command.arg(&signal).arg(&pid_path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        // Mirrors `prepare_command`: the fake tree leads its own group, so the
        // sweep's group kill can reach a helper whose leader died.
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    retinue_process::hide_std_window(&mut command);
    let child = command.spawn().unwrap();
    fs::write(&signal, "go").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !pid_path.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    (child, pid_path)
}

fn wait_for_pid(pid_path: &std::path::Path) -> u32 {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    // The file exists for a moment before its number is in it.
    while fs::read_to_string(pid_path).map_or(true, |text| text.trim().is_empty()) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::read_to_string(pid_path).unwrap().trim().parse().unwrap()
}

fn wait_until_dead(pid: u32, limit: Duration) -> bool {
    let deadline = std::time::Instant::now() + limit;
    while child_is_alive(pid) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    !child_is_alive(pid)
}

/// 11 December 2026: a provider can exit cleanly on stdin close while a
/// grandchild it started keeps the inherited pipe open. `StdinWriter::close`
/// used to return after the direct child was reaped, leaving that grandchild
/// (an `opencode serve --stdio` child of `opencode acp`) behind. This is the
/// session-close path the adapters use.
#[tokio::test]
async fn closing_a_session_ends_a_grandchild_after_the_provider_exits_cleanly() {
    let root = temp_root("graceful");
    let pid_path = root.join("grandchild.pid");
    let mut command = Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
    command
        .arg("parent-exits")
        .arg(&pid_path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    prepare_command(&mut command);
    let mut child = command.spawn().unwrap();
    let tree = ProcessTree::attach(&mut child).unwrap();
    let stdin = child.stdin.take().unwrap();
    let mut writer = StdinWriter::new(stdin);
    // Closing the session closes stdin; the provider then starts its grandchild
    // and exits, and the grandchild holds the stdout pipe.
    tokio::time::timeout(Duration::from_secs(10), writer.close(&mut child, &tree)).await.expect("close finishes");
    let grandchild = wait_for_pid(&pid_path);
    assert!(wait_until_dead(grandchild, Duration::from_secs(5)), "grandchild process {grandchild} outlived the session close");
    drop(tree);
    drop(child);
    let _ = fs::remove_dir_all(root);
}

/// 11 December 2026: records written at launch name the provider's pid and
/// start time. A start-up sweep ends a survivor whose owner is dead and whose
/// pid + start time still match, and never touches a process the record does
/// not name. On Windows a helper whose provider died first keeps its parent's
/// pid in its entry, so the descendant pass still proves it; Unix reparents a
/// helper and group membership is not proof, so the Unix shape keeps the root
/// alive and the sweep's group kill ends the tree.
#[tokio::test]
async fn a_start_up_sweep_ends_recorded_leftovers_and_leaves_foreign_processes_alone() {
    let root = temp_root("sweep");
    let records = root.join("provider-processes");
    fs::create_dir_all(&records).unwrap();
    let (mut recorded, recorded_pid_path) = spawn_fake_tree(&root, "recorded");
    let recorded_worker = wait_for_pid(&recorded_pid_path);
    let recorded_pid = recorded.id();
    let (mut foreign, foreign_pid_path) = spawn_fake_tree(&root, "foreign");
    let foreign_worker = wait_for_pid(&foreign_pid_path);
    let foreign_pid = foreign.id();
    let _foreign_tree = EndTreeOnDrop::new(foreign_pid);
    let _foreign_helper = EndTreeOnDrop::new(foreign_worker);
    let _recorded_helper = EndTreeOnDrop::new(recorded_worker);
    let parent = retinue_process::ownership::identity(recorded_pid).expect("recorded parent identity");
    // Windows: simulate the provider dying before its helper. Only the root is
    // left in the record, and the helper's parent pid still points at it.
    #[cfg(windows)]
    {
        kill_direct(recorded_pid);
        let _ = recorded.wait();
        assert!(wait_until_dead(recorded_pid, Duration::from_secs(5)));
        assert!(child_is_alive(recorded_worker), "the helper outlives its parent, as an orphaned serve does");
    }
    let record = serde_json::json!({
        "version": 1,
        "instanceId": "dead-owner",
        "owner": {"pid": 4_000_000_000u32, "startTime": "1"},
        "processes": [{"pid": parent.pid, "startTime": parent.start_time}],
    });
    let record_path = records.join("dead-owner.json");
    fs::write(&record_path, record.to_string()).unwrap();
    let report = retinue_process::ownership::sweep(&records);
    assert!(report.killed >= 1, "the recorded tree was ended: {report:?}");
    assert!(wait_until_dead(recorded_worker, Duration::from_secs(5)), "the helper is ended with its recorded tree");
    assert!(!record_path.exists(), "a fully stopped record is removed: {report:?}");
    assert!(child_is_alive(foreign_pid) && child_is_alive(foreign_worker), "a process no record names is never touched");
    #[cfg(unix)]
    let _ = recorded.wait();
    kill_tree(foreign_pid);
    let _ = foreign.wait();
    let _ = wait_until_dead(foreign_worker, Duration::from_secs(5));
    let _ = fs::remove_dir_all(root);
}

/// A launch writes the record while the child is still suspended, so an abrupt
/// daemon death between spawn and record cannot leave an unrecorded provider;
/// a clean close removes it. T3 Code's `providerProcesses.ts` rename.
#[tokio::test]
async fn a_provider_launch_writes_an_ownership_record_and_a_clean_close_removes_it() {
    let root = temp_root("record");
    let records = root.join("provider-processes");
    retinue_process::ownership::set_directory(records.clone());
    let signal = root.join("signal");
    let pid_path = root.join("worker.pid");
    let mut command = Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
    command.arg(&signal).arg(&pid_path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    prepare_command(&mut command);
    let mut child = command.spawn().unwrap();
    let tree = ProcessTree::attach(&mut child).unwrap();
    let child_pid = child.id().unwrap();
    let mine = fs::read_dir(&records)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| fs::read_to_string(path).unwrap_or_default().contains(&format!("\"pid\":{child_pid}")))
        .expect("the launch record names the direct child");
    assert!(mine.extension().and_then(|extension| extension.to_str()) == Some("json"));
    let _ = tree.kill_tree().await;
    let _ = child.wait().await;
    drop(tree);
    assert!(!mine.exists(), "a clean close removes its record");
    let _ = fs::remove_dir_all(root);
}

/// A record whose owner is still running belongs to that daemon. A second
/// daemon sharing the data folder must leave its providers alone.
#[tokio::test]
async fn a_live_owners_record_is_left_alone() {
    let root = temp_root("live-owner");
    let records = root.join("provider-processes");
    fs::create_dir_all(&records).unwrap();
    let (mut foreign, pid_path) = spawn_fake_tree(&root, "live");
    let worker = wait_for_pid(&pid_path);
    let pid = foreign.id();
    let _foreign_tree = EndTreeOnDrop::new(pid);
    let _foreign_helper = EndTreeOnDrop::new(worker);
    let own = retinue_process::ownership::identity(std::process::id()).expect("this process");
    let record = serde_json::json!({
        "version": 1,
        "instanceId": "live-owner",
        "owner": {"pid": own.pid, "startTime": own.start_time},
        "processes": [{"pid": pid, "startTime": retinue_process::ownership::identity(pid).unwrap().start_time}],
    });
    let record_path = records.join("live-owner.json");
    fs::write(&record_path, record.to_string()).unwrap();
    let report = retinue_process::ownership::sweep(&records);
    assert_eq!(report.kept, 1);
    assert_eq!(report.killed, 0);
    assert!(child_is_alive(pid) && child_is_alive(worker), "a live owner's process is not touched");
    assert!(record_path.exists(), "the live owner's record stays");
    kill_tree(pid);
    let _ = foreign.wait();
    let _ = wait_until_dead(worker, Duration::from_secs(5));
    let _ = fs::remove_dir_all(root);
}


#[tokio::test]
async fn cancellation_terminates_the_parent_and_long_lived_grandchild() {
    let root = std::env::temp_dir().join(format!(
        "retinue-process-tree-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
    ));
    fs::create_dir_all(&root).unwrap();
    let signal = root.join("spawn-grandchild");
    let pid_path = root.join("grandchild.pid");
    let mut command = Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
    command.arg(&signal).arg(&pid_path);
    prepare_command(&mut command);
    let mut child = command.spawn().unwrap();
    let owner = ProcessTree::attach(&mut child).unwrap();
    fs::write(&signal, "go").unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while !pid_path.exists() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let grandchild_pid: u32 = fs::read_to_string(&pid_path).unwrap().parse().unwrap();
    owner.terminate().unwrap();
    tokio::time::timeout(Duration::from_secs(3), child.wait()).await.unwrap().unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while child_is_alive(grandchild_pid) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!child_is_alive(grandchild_pid), "grandchild process {grandchild_pid} remained alive");
    drop(owner);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn stdin_writer_and_stderr_drain_bound_a_nonreading_child() {
    let marker = std::env::temp_dir().join(format!(
        "retinue-process-stderr-drained-{}-{}.done",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
    ));
    let mut command = Command::new(env!("CARGO_BIN_EXE_fake_pipe_child"));
    command.arg(&marker);
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    prepare_command(&mut command);
    let mut child = command.spawn().unwrap();
    let tree = ProcessTree::attach(&mut child).unwrap();
    let stderr = child.stderr.take().unwrap();
    let drain = tokio::spawn(async move {
        let mut stderr = stderr;
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).await.unwrap();
        bytes
    });
    let stdin = child.stdin.take().unwrap();
    let mut writer = StdinWriter::new(stdin);
    let payload = vec![b'p'; 1024 * 1024];
    writer.write(&payload).await.unwrap();
    let deadline = tokio::time::Instant::now() + NONREADING_CHILD_IO_TIMEOUT;
    while !marker.exists() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(marker.exists(), "fake child must finish its stderr burst before bounded shutdown");
    tokio::time::timeout(NONREADING_CHILD_IO_TIMEOUT, writer.close(&mut child, &tree))
        .await
        .expect("close must finish within the bounded grace and kill window");
    tokio::time::timeout(NONREADING_CHILD_IO_TIMEOUT, child.wait())
        .await
        .unwrap()
        .unwrap();
    let drained = tokio::time::timeout(NONREADING_CHILD_IO_TIMEOUT, drain)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(drained.len(), 8 * 1024 * 1024);
    let _ = fs::remove_file(marker);
}

/// 23 December 2026: a command in a process group of its own used to outlive both
/// a Stop and a close on Unix.
#[cfg(unix)]
#[tokio::test]
async fn a_grandchild_in_its_own_group_ends_with_a_stop_and_with_a_close() {
    for stop in [true, false] {
        let root = temp_root("own-group");
        let pid_path = root.join("grandchild.pid");
        let mut command = Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
        command.arg("own-group").arg(&pid_path).stdin(std::process::Stdio::piped());
        if stop { command.arg("stay"); }
        prepare_command(&mut command);
        let mut child = command.spawn().unwrap();
        let owner = ProcessTree::attach(&mut child).unwrap();
        let mut stdin = StdinWriter::new(child.stdin.take().unwrap());
        let grandchild = wait_for_pid(&pid_path);
        if stop {
            owner.kill_tree().await.unwrap();
        } else {
            stdin.close(&mut child, &owner).await;
        }
        let ended = wait_until_dead(grandchild, Duration::from_secs(5));
        if !ended { kill_direct(grandchild); }
        assert!(ended, "stop={stop}: the grandchild {grandchild} remained alive");
        let _ = child.wait().await;
        let _ = fs::remove_dir_all(root);
    }
}

/// 23 December 2026: what an agent runs stands behind the owner's own programs,
/// and so does everything it starts later.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn an_agent_and_what_it_starts_run_at_a_lower_priority() {
    let nice = |pid: u32| -> i32 {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        // Field 19; the name in field 2 may hold spaces, so count from its closing bracket.
        stat.rsplit_once(')').unwrap().1.split_whitespace().nth(16).unwrap().parse().unwrap()
    };
    let root = temp_root("priority");
    let (signal, pid_path) = (root.join("signal"), root.join("pid"));
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_fake-process-tree"));
    command.arg(&signal).arg(&pid_path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).kill_on_drop(true);
    retinue_process::prepare_command(&mut command);
    let mut child = command.spawn().unwrap();
    let tree = retinue_process::ProcessTree::attach(&mut child).unwrap();
    tree.lower_priority();
    fs::write(&signal, "go").unwrap();
    let grandchild = wait_for_pid(&pid_path);
    let expected = (nice(std::process::id()) + 5).min(19);
    assert_eq!((nice(child.id().unwrap()), nice(grandchild)), (expected, expected));
    tree.terminate().unwrap();
    let _ = child.wait().await;
    let _ = fs::remove_dir_all(root);
}
