//! Test helper: a signed commit with no GPG.
//!
//! `log.showSignature = true` makes `git log` print its signature verification
//! lines after each commit, and a line reader takes them for subjects. A test
//! needs a real signed commit to see that, and GPG is not installed everywhere.
//! Modern git signs and verifies with `ssh-keygen` instead (`gpg.format=ssh`), so
//! this makes a throwaway key per repository and signs one commit with it.
//!
//! Never the network: `ssh-keygen` writes a local key, and the commit is local.
//! `None` means `ssh-keygen` is not installed here; the test then proves nothing
//! and returns, as the worktree tests do when git is missing.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git").current_dir(dir).args(args).output().map(|output| output.status.success()).unwrap_or(false)
}

/// Sign this repository's commits with a key made on the spot. `None` when
/// `ssh-keygen` is not installed, cannot sign, or git refuses the configuration:
/// the test then proves nothing and returns, as the worktree tests do when git
/// is missing. The key lives beside the repository, never inside it, so no
/// commit can pick it up.
pub(crate) fn configure(repo: &Path) -> Option<PathBuf> {
    let dir = repo.parent()?.join(format!("retinue-signing-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).ok()?;
    let key = dir.join("id_ed25519");
    let made = Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-f"])
        .arg(&key)
        .args(["-C", "retinue-test@localhost"])
        .output()
        .ok()?;
    let public = key.with_extension("pub");
    if !made.status.success() || !public.is_file() { return None; }
    // Prove the signer git will use actually signs here: an ssh-keygen that
    // makes a key but refuses `-Y sign` would fail every commit the test makes.
    let signing = Command::new("ssh-keygen")
        .args(["-Y", "sign", "-f"])
        .arg(&key)
        .args(["-n", "git"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut signing) = signing else { return None };
    if let Some(mut input) = signing.stdin.take() { let _ = input.write_all(b"retinue test\n"); }
    if !signing.wait().ok()?.success() { return None; }
    let public = public.to_string_lossy().into_owned();
    if !git(repo, &["config", "gpg.format", "ssh"]) || !git(repo, &["config", "user.signingkey", &public]) { return None; }
    Some(key)
}

/// Write `name` as `content`, stage everything and commit it, signed with the
/// key `configure` made. `false` when git refused.
pub(crate) fn commit(repo: &Path, name: &str, content: &str, message: &str) -> bool {
    let path = repo.join(name);
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent).ok(); }
    std::fs::write(&path, content).is_ok() && git(repo, &["add", "-A"]) && git(repo, &["commit", "-q", "-S", "-m", message])
}
