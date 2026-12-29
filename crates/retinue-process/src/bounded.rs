//! One blocking command with a time limit that really ends it (23 December 2026).
//! `git` can wait for ever: on a hook, on a signing prompt nobody can see, on a
//! network drive that went away.

use std::{
    io::{self, Read},
    process::{Command, Output, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

/// How long a stopped command has to clean up after itself (git removes its lock
/// files) before it is ended outright.
#[cfg(unix)]
const STOP_GRACE: Duration = Duration::from_secs(2);

/// Runs `command` with no standard input and returns its output, or `None` when it
/// was still going at `limit` and was stopped with everything it started.
pub fn output_within(command: &mut Command, limit: Duration) -> io::Result<Option<Output>> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn()?;
    let (stdout, stderr) = (read_aside(child.stdout.take()), read_aside(child.stderr.take()));
    let started = Instant::now();
    let mut pause = Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child.try_wait()? { break status; }
        if started.elapsed() >= limit {
            stop(&mut child);
            return Ok(None);
        }
        // Most calls take a few milliseconds, so the first looks are close together.
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    // A helper it left behind can hold the pipes open; it must not hold this call. What
    // the command itself wrote has been read by then, and an empty answer would be a wrong one.
    let bytes = |(read, done): (Arc<Mutex<Vec<u8>>>, mpsc::Receiver<()>)| {
        let _ = done.recv_timeout(Duration::from_secs(5));
        std::mem::take(&mut *read.lock().unwrap_or_else(|poison| poison.into_inner()))
    };
    Ok(Some(Output { status, stdout: bytes(stdout), stderr: bytes(stderr) }))
}

fn read_aside(pipe: Option<impl Read + Send + 'static>) -> (Arc<Mutex<Vec<u8>>>, mpsc::Receiver<()>) {
    let (sender, receiver) = mpsc::channel();
    let read = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&read);
    std::thread::spawn(move || {
        let mut chunk = [0; 16 * 1024];
        if let Some(mut pipe) = pipe {
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => into.lock().unwrap_or_else(|poison| poison.into_inner()).extend_from_slice(&chunk[..count]),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        }
        let _ = sender.send(());
    });
    (read, receiver)
}

fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        unsafe extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        unsafe { let _ = kill(-(child.id() as i32), 15); }
        let asked = Instant::now();
        while asked.elapsed() < STOP_GRACE && matches!(child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    crate::ownership::kill_tree_blocking(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn output_is_returned_whole_and_a_stuck_command_is_stopped() {
        let done = output_within(Command::new("sh").args(["-c", "head -c 300000 /dev/zero; echo no >&2; exit 3"]), Duration::from_secs(20)).unwrap().unwrap();
        assert_eq!((done.status.code(), done.stdout.len(), done.stderr.as_slice()), (Some(3), 300_000, b"no\n".as_slice()));
        let started = Instant::now();
        // The shell's own child holds the pipes: it has to go too.
        let stuck = output_within(Command::new("sh").args(["-c", "sleep 60 & wait"]), Duration::from_millis(200)).unwrap();
        assert!(stuck.is_none());
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        // A helper left behind holds the pipe: the command's own words still count.
        let left = output_within(Command::new("sh").args(["-c", "echo changed; sleep 30 & exit 0"]), Duration::from_secs(20)).unwrap().unwrap();
        assert_eq!(left.stdout, b"changed\n");
    }
}
