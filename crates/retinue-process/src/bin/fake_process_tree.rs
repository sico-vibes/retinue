use std::{
    fs,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::Duration,
};

fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    match args.get(1).map(String::as_str) {
        Some("worker") => loop {
            thread::sleep(Duration::from_secs(60));
        },
        // A provider that exits cleanly when its stdin closes, leaving a
        // grandchild that still holds the inherited stdout pipe. Closing the
        // session must end the grandchild too, not only the direct child.
        // The same, with the grandchild in a process group of its own, as Claude Code
        // starts each command. `stay` keeps the parent alive until it is killed.
        #[cfg(unix)]
        Some("own-group") => {
            use std::os::unix::process::CommandExt;
            let pid_path = args.get(2).expect("grandchild pid path");
            #[allow(clippy::zombie_processes)]
            let worker = Command::new(std::env::current_exe().unwrap()).arg("worker").process_group(0).spawn().expect("grandchild");
            fs::write(pid_path, worker.id().to_string()).unwrap();
            if args.get(3).is_some() { loop { thread::sleep(Duration::from_secs(60)); } }
            let mut sink = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut sink);
        }
        Some("parent-exits") => {
            let pid_path = args.get(2).expect("grandchild pid path");
            let mut sink = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut sink);
            // The worker is intentionally left running; the test ends the tree.
            #[allow(clippy::zombie_processes)]
            let worker = Command::new(std::env::current_exe().unwrap())
                .arg("worker")
                .stdout(Stdio::inherit())
                .spawn()
                .expect("grandchild");
            fs::write(pid_path, worker.id().to_string()).unwrap();
            // The process exits here, like a provider whose job is done.
        }
        _ => {
            let signal = args.get(1).expect("signal path");
            let pid_path = args.get(2).expect("pid path");
            while !std::path::Path::new(signal).exists() {
                thread::sleep(Duration::from_millis(10));
            }
            // The worker child is intentionally left running; the test kills the whole process tree.
            #[allow(clippy::zombie_processes)]
            let worker = Command::new(std::env::current_exe().unwrap()).arg("worker").spawn().unwrap();
            fs::write(pid_path, worker.id().to_string()).unwrap();
            loop {
                thread::sleep(Duration::from_secs(60));
            }
        }
    }
}
