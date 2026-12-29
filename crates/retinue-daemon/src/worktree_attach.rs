//! Phase 4: take a branch from another machine into a copy of this machine's repository.
//!
//! A handoff pushes a conversation's `retinue/…` branch, and the machine taking it runs
//! `attach_branch` to get a copy to continue in. **`branch` comes from another machine**, so it is
//! checked before any git command sees it: it must start `retinue/`, never start with `-`, and pass
//! `git check-ref-format --branch`. Every call is an argument list with no shell, sets
//! `GIT_TERMINAL_PROMPT=0` and uses git's own sign-in: nothing here reads, passes or prints a
//! credential, and no git output is logged.
//!
//! **Nothing here ever forces, deletes or resets what the owner has.** A copy with uncommitted files,
//! or a local branch holding commits the remote does not have, is refused with a plain sentence; a
//! folder this call made is removed again when its fast-forward fails, and nothing else is touched.
//! The folder family is `<repo>-retinue/<slug>`, with a number when the name is taken, as
//! `worktree::create` does. This is its own file so it never touches `worktree.rs`.

use crate::worktree::{self, Worktree};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// What an attach gives: exactly what `worktree::create` returns, so a conversation's `link.worktree`
/// looks the same whether its copy was made here or taken from another machine.
pub(crate) type Attached = Worktree;

/// The prefix every Retinue branch has, and the only one this accepts.
const PREFIX: &str = "retinue/";
/// The folder family holds every task copy of one repository.
const FAMILY_SUFFIX: &str = "-retinue";

/// Limits per command. Only the fetch talks to the network, so it gets the long one.
const FETCH_LIMIT: Duration = Duration::from_secs(300);
const WRITE_LIMIT: Duration = Duration::from_secs(60);
const READ_LIMIT: Duration = Duration::from_secs(15);

/// One `git [-C dir] args...` run without a shell and with a time limit that really stops the
/// process: past it the child is killed and reaped. Trimmed stdout on a zero exit, else an error.
/// Like `pull_request.rs`'s push, nothing can wait for input: no prompt (`GIT_TERMINAL_PROMPT=0`), no
/// console window or stdin, and `protocol.ext.allow=never`; ssh asks nothing without a console.
fn run_limited(dir: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut child = crate::experiments::git_command()
        .args(["-c", "protocol.ext.allow=never", "--no-optional-locks"]).arg("-C").arg(dir).args(args)
        .env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY").env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("NO_COLOR", "1")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Git could not be started.".to_owned())?;
    // Read stdout on its own thread so a full pipe never stalls the child while we watch the clock.
    // The thread hands its bytes back over a channel and is never joined: a grandchild that still holds
    // the pipe open (ssh, a remote helper) must not be able to keep this call waiting.
    let mut stdout = child.stdout.take();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(out) = stdout.as_mut() { let _ = out.take(1024 * 1024).read_to_end(&mut bytes); }
        let _ = sender.send(bytes);
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            other => {
                kill_tree(&mut child);
                return Err(if other.is_ok() { "Git took too long and was stopped." } else { "Git did not complete that command." }.to_owned());
            }
        }
    };
    let bytes = receiver.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    if !status.success() { return Err("Git did not complete that command.".to_owned()); }
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

/// Stops git and what it started. On Windows `Child::kill` ends only the process itself, and a fetch
/// runs through helpers (`git-remote-https`, ssh), so the whole tree goes with `taskkill /T`.
fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .creation_flags(0x0800_0000)
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn run(dir: &Path, args: &[&str]) -> Result<String, String> { run_limited(dir, args, READ_LIMIT) }

/// Why this branch may not be taken, or `None` when it may. It arrives from another machine, so it is
/// checked before git sees it: the `retinue/` family only, never an option, and a valid ref name.
fn refuse(branch: &str) -> Option<String> {
    if branch.chars().count() > 200 || branch.chars().any(char::is_control) { return Some("That branch name can't be used.".to_owned()); }
    if branch.starts_with('-') { return Some("That branch name can't be used.".to_owned()); }
    if !branch.starts_with(PREFIX) || branch.len() == PREFIX.len() { return Some(format!("Only a `{PREFIX}` branch can be taken from another machine.")); }
    None
}

/// The worktree that already has `branch` checked out, from `git worktree list --porcelain`.
fn copy_on(repo: &Path, branch: &str) -> Option<PathBuf> {
    let list = run(repo, &["worktree", "list", "--porcelain"]).ok()?;
    let mut path: Option<PathBuf> = None;
    for line in list.lines() {
        if let Some(rest) = line.strip_prefix("worktree ") { path = Some(PathBuf::from(rest.trim())); }
        if let Some(rest) = line.strip_prefix("branch ") {
            if rest.trim() == format!("refs/heads/{branch}") { return path; }
        }
        if line.trim().is_empty() { path = None; }
    }
    None
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    run(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok()
}

/// `git check-ref-format --branch <branch>`, so git itself refuses anything malformed.
fn ref_name_ok(repo: &Path, branch: &str) -> bool {
    run(repo, &["check-ref-format", "--branch", branch]).is_ok()
}

/// A free `<repo>-retinue/<slug>` folder, adding a number and then a short random suffix when the
/// name is taken. It never reuses or removes an existing folder.
fn free_path(repo: &Path, branch: &str) -> Result<PathBuf, String> {
    let parent = repo.parent().ok_or_else(|| "The repository has no parent folder.".to_owned())?;
    let name = repo.file_name().and_then(|name| name.to_str()).unwrap_or("repo");
    let family = parent.join(format!("{name}{FAMILY_SUFFIX}"));
    std::fs::create_dir_all(&family).map_err(|error| format!("The task copy folder could not be created: {error}"))?;
    let slug = worktree::slug(branch.strip_prefix(PREFIX).unwrap_or(branch));
    for attempt in 0..worktree::NAME_ATTEMPTS {
        let candidate = family.join(worktree::candidate_slug(&slug, attempt));
        if !candidate.exists() { return Ok(candidate); }
    }
    Err("No free name was available for a task copy.".to_owned())
}

/// Take `branch` from `origin` into a copy of `repo_root`, and answer with it. A copy already on that
/// branch is fast-forwarded when it has no uncommitted files; a local branch is fast-forwarded only
/// when it holds no commit the remote does not have; a new branch is created at the fetched commit.
pub(crate) fn attach_branch(repo_root: &Path, branch: &str) -> Result<Attached, String> {
    if let Some(reason) = refuse(branch) { return Err(reason); }
    let repo = worktree::repo_root(repo_root).ok_or_else(|| "That folder is not a git repository.".to_owned())?;
    if !ref_name_ok(&repo, branch) { return Err("That branch name can't be used.".to_owned()); }
    // The one fetch. `FETCH_HEAD` is then the remote's commit for this branch.
    run_limited(&repo, &["fetch", "origin", &format!("refs/heads/{branch}")], FETCH_LIMIT).map_err(|_| format!("`{branch}` could not be fetched from the remote."))?;
    let fetched = run(&repo, &["rev-parse", "FETCH_HEAD"]).map_err(|_| format!("`{branch}` could not be fetched from the remote."))?;
    let attached = |path: PathBuf| Attached { repo: repo.clone(), path, branch: branch.to_owned(), base: String::new(), base_commit: fetched.clone(), left_out: 0 };

    // 1. A copy is already on that branch: never overwrite what it has not committed.
    if let Some(path) = copy_on(&repo, branch) {
        if worktree::is_dirty(&path).unwrap_or(true) { return Err(format!("`{branch}` has uncommitted files here. Commit or discard them first.")); }
        run_limited(&path, &["merge", "--ff-only", &fetched], WRITE_LIMIT).map_err(|_| format!("`{branch}` could not be brought up to date here."))?;
        return Ok(attached(path));
    }

    // 2. A local branch with no copy: it must hold nothing the remote does not have.
    if branch_exists(&repo, branch) {
        let ancestor = run(&repo, &["merge-base", "--is-ancestor", &format!("refs/heads/{branch}"), "FETCH_HEAD"]).is_ok();
        if !ancestor { return Err(format!("`{branch}` has commits here that aren't on the remote.")); }
        // The name is chosen and the copy made under the repository's creation
        // lock, as `worktree::create` does: a fan-out to the same repository must
        // not take this folder between the two (T3 Code #25700).
        let path = {
            let _creating = worktree::lock_repository(&repo);
            let path = free_path(&repo, branch)?;
            run_limited(&repo, &["worktree", "add", &path.to_string_lossy(), branch], WRITE_LIMIT).map_err(|_| "The task copy could not be created.".to_owned())?;
            path
        };
        // Fast-forward only: the branch is an ancestor of what was fetched, so this can never lose work.
        if run_limited(&path, &["merge", "--ff-only", &fetched], WRITE_LIMIT).is_err() {
            let _ = run(&repo, &["worktree", "remove", &path.to_string_lossy()]);
            return Err(format!("`{branch}` could not be brought up to date here."));
        }
        return Ok(attached(path));
    }

    // 3. No local branch: a new one at the fetched commit.
    let path = {
        let _creating = worktree::lock_repository(&repo);
        let path = free_path(&repo, branch)?;
        run_limited(&repo, &["worktree", "add", "-b", branch, &path.to_string_lossy(), "FETCH_HEAD"], WRITE_LIMIT).map_err(|_| "The task copy could not be created.".to_owned())?;
        path
    };
    Ok(attached(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A git command that never ends is killed at its limit, not waited for. The alias is a test-only
    /// way to make git hang; production never runs a shell.
    #[test]
    fn a_hanging_command_is_killed_at_its_limit() {
        let started = Instant::now();
        let outcome = run_limited(Path::new("."), &["-c", "alias.hang=!sleep 30", "hang"], Duration::from_millis(400));
        assert_eq!(outcome, Err("Git took too long and was stopped.".to_owned()));
        assert!(started.elapsed() < Duration::from_secs(10), "returned after {:?}", started.elapsed());
    }

    #[test]
    fn every_numbered_name_taken_still_yields_a_short_suffix() {
        let root = std::env::temp_dir().join(format!("retinue-attach-names-{}", uuid::Uuid::new_v4()));
        let repo = root.join("shop");
        let family = root.join("shop-retinue");
        std::fs::create_dir_all(&family).unwrap();
        for attempt in 0..worktree::NAME_ATTEMPTS {
            std::fs::create_dir_all(family.join(worktree::candidate_slug("add-login", attempt))).unwrap();
        }
        let free = free_path(&repo, "retinue/add-login").expect("a free name is always found");
        assert!(free.starts_with(&family));
        assert!(!free.exists(), "{free:?}");
        let name = free.file_name().unwrap().to_string_lossy().into_owned();
        let prefix = worktree::candidate_slug("add-login", worktree::NAME_ATTEMPTS);
        assert!(name.starts_with("add-login-"), "{name}");
        assert_eq!(name.rsplit('-').next().unwrap().len(), prefix.rsplit('-').next().unwrap().len(), "{name}");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_command_that_finishes_returns_its_output() {
        assert_eq!(run_limited(Path::new("."), &["--version"], Duration::from_secs(20)).map(|text| text.starts_with("git version")), Ok(true));
        assert!(run_limited(Path::new("."), &["definitely-not-a-git-command"], Duration::from_secs(20)).is_err());
    }
}
