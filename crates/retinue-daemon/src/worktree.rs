//! FIX39 P10: git worktrees for parallel code tasks.
//!
//! When a code-writing delegation targets a git project where another task is
//! already working, the daemon runs it in its own linked worktree (a sibling
//! folder, on a `retinue/<slug>` branch) so the two tasks cannot clash. Nothing
//! here touches the owner's uncommitted changes: a worktree is created from
//! `HEAD`, and a merge back is refused while the main checkout is dirty. Every
//! git call is a plain argument list — never a shell — and its output is read
//! only to branch on it, never logged.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

/// The longest a worktree branch slug may be; the folder name matches.
const MAX_SLUG: usize = 40;
/// The folder family holds every task copy of one repository: `<repo>-retinue`.
const FAMILY_SUFFIX: &str = "-retinue";
/// The names a task copy tries before one is free: the topic itself, then
/// `-2` … `-20`, then a short random suffix. The family can already hold every
/// numbered name when many conversations start with the same few words.
const NUMBERED_NAMES: usize = 20;
const RANDOM_NAMES: usize = 8;
/// How many characters a random name suffix takes.
const SUFFIX_CHARS: usize = 4;
/// Every name a task copy may try, numbered then random.
pub(crate) const NAME_ATTEMPTS: usize = NUMBERED_NAMES + RANDOM_NAMES;

/// A created task copy: the repository it belongs to, where it lives, the branch
/// checked out there, the branch it was taken from, and the commit it started at.
#[derive(Clone, Debug)]
pub(crate) struct Worktree {
    pub repo: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    pub base: String,
    pub base_commit: String,
    /// How many uncommitted changes the project had, which are therefore not in the copy.
    pub left_out: usize,
}

impl Worktree {
    /// The record stored on the side conversation's link. It carries no
    /// conversation text — only paths, a branch and a commit.
    pub(crate) fn to_json(&self) -> serde_json::Value {
        let mut record = serde_json::json!({
            "repo": native_string(&self.repo),
            "path": native_string(&self.path),
            "branch": self.branch,
            "base": self.base,
            "baseCommit": self.base_commit,
        });
        if self.left_out > 0 { record["leftOut"] = serde_json::json!(self.left_out); }
        record
    }
}

/// What a copy's record says it does not have, in one sentence for the owner and for the
/// employee working in it (25 December 2026, R3-03). `None` when nothing was left out.
pub(crate) fn left_out_text(record: &serde_json::Value) -> Option<String> {
    let count = record["leftOut"].as_u64()?;
    let changes = if count == 1 { "1 uncommitted change in the project is".to_owned() } else { format!("{count} uncommitted changes in the project are") };
    Some(format!("This copy was made from a commit of the project, so {changes} not in it."))
}

/// A path in one native form: backslashes on Windows, unchanged elsewhere.
///
/// Git prints `C:/…` and a joined child uses the platform separator, so a record
/// returned to a model would otherwise read `C:/a\b` (owner report, 21 November
/// 2026). This is the one place that form is made.
pub(crate) fn native_string(path: &Path) -> String {
    #[cfg(windows)]
    { path.to_string_lossy().replace('/', "\\") }
    #[cfg(not(windows))]
    { path.to_string_lossy().into_owned() }
}

/// What a task copy changed against its base commit, for the merge card.
#[derive(Clone, Debug, Default)]
pub(crate) struct Summary {
    pub files: Vec<String>,
    pub insertions: u64,
    pub deletions: u64,
    pub untracked: u64,
    /// Lines added and removed per file, for the merge card's file list. Untracked
    /// files are new; binary files have no line counts.
    pub stats: Vec<FileStat>,
}

/// One file's change in a task copy: added and removed lines (`None` for binary).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FileStat {
    pub path: String,
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub new: bool,
}

impl FileStat {
    pub(crate) fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"path": self.path, "added": self.added, "removed": self.removed, "new": self.new})
    }
}

impl Summary {
    /// A one-line diff summary, e.g. `3 files changed, +12 −4, 1 new`.
    pub(crate) fn line(&self) -> String {
        let count = self.files.len();
        let files = if count == 1 { "1 file changed".to_owned() } else { format!("{count} files changed") };
        let mut out = format!("{files}, +{} −{}", self.insertions, self.deletions);
        if self.untracked > 0 { out.push_str(&format!(", {} new", self.untracked)); }
        out
    }
}

/// Long enough for a commit hook or a very large checkout, short enough that a hung
/// git does not hold the repository's lock, and the merge card, for ever.
const GIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn output(command: &mut std::process::Command) -> Result<std::process::Output, String> {
    retinue_process::bounded::output_within(command, GIT_LIMIT)
        .map_err(|_| "Git could not be started.".to_owned())?
        .ok_or_else(|| "Git did not finish within ten minutes, so it was stopped.".to_owned())
}

/// One `git [-C dir] args...` run without a shell. Returns trimmed stdout on a
/// zero exit; an error string otherwise. Git's output is never logged.
fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = output(crate::experiments::git_command().arg("-C").arg(dir).args(args))?;
    if !output.status.success() {
        return Err("Git did not complete that command.".to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// One `git [-C dir] args...` run for its raw bytes, for a `-z` format where NUL
/// separates the records. Git's output is never logged.
fn run_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = output(crate::experiments::git_command().arg("-C").arg(dir).args(args))?;
    if !output.status.success() {
        return Err("Git did not complete that command.".to_owned());
    }
    Ok(output.stdout)
}

/// The NUL-separated paths of a `-z` git answer, in order, without the empty
/// field after the last separator.
fn nul_paths(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes).split('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect()
}

/// The repository root for a folder inside it, as git reports it, or `None` when
/// the folder is missing or is not in a git repository. The path is left as git
/// prints it (absolute, forward slashes) so sibling worktree paths git accepts
/// are built from it; comparisons normalise case and separators separately.
pub(crate) fn repo_root(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() { return None; }
    run(path, &["rev-parse", "--show-toplevel"]).ok().map(PathBuf::from)
}

/// The repository a folder belongs to, as `git rev-parse --git-common-dir`
/// reports it (`D:/repo/.git`, also for a linked worktree), resolved against
/// the folder and canonicalised. Two folders with the same answer are checkouts
/// of one repository: the main checkout and every worktree of it (14 December
/// 2026, owner request). A folder that is not in a repository, or where git
/// cannot answer, gives `None`.
pub(crate) fn common_dir(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() { return None; }
    let raw = PathBuf::from(run(path, &["rev-parse", "--git-common-dir"]).ok()?);
    let full = if raw.is_absolute() { raw } else { path.join(raw) };
    Some(std::fs::canonicalize(&full).unwrap_or(full))
}

/// A case- and separator-insensitive key for comparing two folders on Windows.
pub(crate) fn normalize(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// The current branch of a repository, or an error on a detached HEAD (a task
/// copy must branch from a branch so the merge back is unambiguous).
fn current_branch(repo: &Path) -> Result<String, String> {
    let branch = run(repo, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch == "HEAD" { return Err("The repository is on a detached HEAD.".to_owned()); }
    Ok(branch)
}

/// Whether the working tree has any uncommitted or untracked change. Untracked
/// files count: a merge could overwrite one that the task also creates. The flag
/// is spelled out because `status.showUntrackedFiles=no` would hide them.
pub(crate) fn is_dirty(repo: &Path) -> Result<bool, String> {
    Ok(!run(repo, &["status", "--porcelain", "--untracked-files=all"])?.trim().is_empty())
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    run(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok()
}

/// A branch- and folder-safe slug for a task topic: lowercase ASCII letters and
/// digits with single dashes, at most 40 characters, never empty.
pub(crate) fn slug(topic: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for character in topic.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() { out.push(character); dash = false; }
        else if !dash && !out.is_empty() { out.push('-'); dash = true; }
        if out.len() >= MAX_SLUG { break; }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() { "task".to_owned() } else { trimmed.to_owned() }
}

/// The slug for one attempt: the topic itself, then `-2` … `-20`, then a short
/// random suffix rather than a refusal. The stem is cut so the suffix still fits
/// inside `MAX_SLUG`; `task` is the fallback when nothing is left.
pub(crate) fn candidate_slug(base: &str, attempt: usize) -> String {
    if attempt == 0 { return base.to_owned(); }
    if attempt < NUMBERED_NAMES { return format!("{base}-{}", attempt + 1); }
    let random = uuid::Uuid::new_v4().simple().to_string();
    let suffix = random.chars().take(SUFFIX_CHARS).collect::<String>();
    let keep = MAX_SLUG.saturating_sub(SUFFIX_CHARS + 1);
    let stem = base.chars().take(keep).collect::<String>();
    let stem = stem.trim_matches('-');
    format!("{}-{suffix}", if stem.is_empty() { "task" } else { stem })
}

/// Create `<repo>-retinue/<slug>` on a new `retinue/<slug>` branch from `HEAD`.
/// Returns `Err` (never panics) so the caller can fall back to the shared folder.
///
/// Choosing a name and `git worktree add` are two steps, and fan-out runs a
/// copy per bot at once, so the two are held under one lock per repository
/// (keyed by its common git dir, which is the same for every copy). Without it
/// two bots read the same free name and one `worktree add` fails, which used to
/// fail the bot's whole conversation (T3 Code #25700). A name another process
/// took between the lock's release and the call is one retry with another name.
pub(crate) fn create(repo: &Path, topic: &str) -> Result<Worktree, String> {
    let repo = repo_root(repo).ok_or_else(|| "That folder is not a git repository.".to_owned())?;
    let _creating = lock_repository(&repo);
    let base = current_branch(&repo)?;
    let base_commit = run(&repo, &["rev-parse", "HEAD"])?;
    // Counted and never copied: in a shared folder they may be another conversation's work.
    let left_out = run_bytes(&repo, &["status", "--porcelain", "-z", "--no-renames"]).map(|changes| nul_paths(&changes).len()).unwrap_or(0);
    let parent = repo.parent().ok_or_else(|| "The repository has no parent folder.".to_owned())?;
    let name = repo.file_name().and_then(|name| name.to_str()).unwrap_or("repo");
    let family = parent.join(format!("{name}{FAMILY_SUFFIX}"));
    std::fs::create_dir_all(&family).map_err(|error| format!("The task copy folder could not be created: {error}"))?;
    let base_slug = slug(topic);
    let mut retried = false;
    for attempt in 0..NAME_ATTEMPTS {
        let slug = candidate_slug(&base_slug, attempt);
        let branch = format!("retinue/{slug}");
        let path = family.join(&slug);
        if path.exists() || branch_exists(&repo, &branch) { continue; }
        let path_arg = path.to_string_lossy().into_owned();
        match add_worktree(&repo, &branch, &path_arg, &base_commit) {
            Add::Created => return Ok(Worktree { repo, path, branch, base, base_commit, left_out }),
            // The name went between the check and the call: take another one,
            // once. A second clash is a refusal rather than a name hunt.
            Add::Exists if !retried => retried = true,
            Add::Exists | Add::Failed => return Err("The task copy could not be created.".to_owned()),
        }
    }
    Err("No free name was available for a task copy.".to_owned())
}

/// One creation per repository at a time. The map holds one small lock per
/// repository Retinue has made a copy in, leaked so a guard can borrow it for as
/// long as it lives; a guard is only ever held around name selection and
/// `git worktree add`.
pub(crate) fn lock_repository(repo: &Path) -> MutexGuard<'static, ()> {
    static LOCKS: OnceLock<Mutex<HashMap<String, &'static Mutex<()>>>> = OnceLock::new();
    let key = common_dir(repo).map(|dir| normalize(&dir)).unwrap_or_else(|| normalize(repo));
    let mut locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    locks.entry(key).or_insert_with(|| Box::leak(Box::new(Mutex::new(())))).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What `git worktree add` did: created it, found the name taken, or failed for
/// another reason.
enum Add {
    Created,
    Exists,
    Failed,
}

/// `git worktree add -b <branch> <path> <commit>`, with "the name is taken" told
/// apart from any other failure so `create` can retry with another name. Its
/// output is read to branch on it and never logged.
fn add_worktree(repo: &Path, branch: &str, path: &str, base_commit: &str) -> Add {
    let Ok(output) = output(crate::experiments::git_command().arg("-C").arg(repo).args(["worktree", "add", "-b", branch, path, base_commit])) else {
        return Add::Failed;
    };
    if output.status.success() { return Add::Created; }
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    // A branch or folder that already exists (`already exists`), a branch another
    // copy has checked out, and a worktree record left behind by a half-finished
    // add (`already registered`) are all "another name will do".
    if stderr.contains("already exists") || stderr.contains("already checked out") || stderr.contains("already registered") { Add::Exists } else { Add::Failed }
}

/// What the task copy changed against `base_commit`: tracked changes (committed
/// or not) plus untracked files, with an insertion/deletion count.
///
/// The lists and the counts both come from a `-z` format, so a path with a
/// space, a rename and a non-ASCII name each count as one exact path. Git's
/// human-readable output quotes a non-ASCII name (`core.quotepath`) and writes a
/// rename as `old => new`, and neither ever matched the file list this used to
/// compare against (Monocode #815 and #465, 14 December 2026).
pub(crate) fn inspect(worktree: &Path, base_commit: &str) -> Result<Summary, String> {
    let base = if base_commit.trim().is_empty() { "HEAD" } else { base_commit };
    let mut files = nul_paths(&run_bytes(worktree, &["diff", "-M", "--name-only", "-z", "--no-ext-diff", "--no-textconv", base])?);
    let untracked = nul_paths(&run_bytes(worktree, &["ls-files", "--others", "--exclude-standard", "-z"])?);
    // A rename's counts are keyed under both its names, so the new name that
    // `--name-only` reports finds them (repository::parse_numstat).
    let counts = crate::repository::parse_numstat(&run_bytes(worktree, &["diff", "-M", "--numstat", "-z", "--no-ext-diff", "--no-textconv", base])?);
    files.extend(untracked.iter().cloned());
    files.sort();
    files.dedup();
    let mut insertions = 0u64;
    let mut deletions = 0u64;
    for path in &files {
        if let Some(stat) = counts.get(path) {
            insertions += stat.added.unwrap_or(0);
            deletions += stat.removed.unwrap_or(0);
        }
    }
    let stats = files.iter().map(|path| {
        let new = untracked.contains(path);
        let stat = counts.get(path);
        FileStat { path: path.clone(), added: stat.and_then(|stat| stat.added), removed: stat.and_then(|stat| stat.removed), new }
    }).collect();
    Ok(Summary { files, insertions, deletions, untracked: untracked.len() as u64, stats })
}

/// How many commits the copy's branch has made since `base_commit` (wave 14,
/// `worktree_status`); `None` when the base is unknown or git cannot say.
pub(crate) fn commits_ahead(worktree: &Path, base_commit: &str) -> Option<u64> {
    if base_commit.trim().is_empty() { return None; }
    run(worktree, &["rev-list", "--count", &format!("{}..HEAD", base_commit.trim())]).ok()?.parse().ok()
}

/// Commit everything in the task copy under a fixed Retinue identity, so a merge
/// back has something to carry. A no-op when the copy is already clean. Refused when
/// the copy holds work that a commit would leave behind.
pub(crate) fn commit_all(worktree: &Path, message: &str) -> Result<(), String> {
    if let Some(problem) = work_git_cannot_carry(worktree) { return Err(problem); }
    commit_here(worktree, message)
}

/// The same commit in a folder that stays where it is (a pull request, which may be
/// made from the owner's own checkout): nothing is removed after it, so nothing can be lost.
pub(crate) fn commit_here(worktree: &Path, message: &str) -> Result<(), String> {
    run(worktree, &["add", "-A"])?;
    if run(worktree, &["status", "--porcelain"])?.trim().is_empty() { return Ok(()); }
    run(worktree, &["-c", "user.name=Retinue", "-c", "user.email=retinue@localhost", "commit", "-q", "-m", message])
        .map(|_| ())
}

/// The worktrees git has recorded for this repository, each with whether it is locked.
fn registered(dir: &Path) -> Result<Vec<(PathBuf, bool)>, String> {
    let mut found: Vec<(PathBuf, bool)> = Vec::new();
    for line in run(dir, &["worktree", "list", "--porcelain"])?.lines() {
        if let Some(path) = line.strip_prefix("worktree ") { found.push((PathBuf::from(path.trim()), false)); }
        else if line == "locked" || line.starts_with("locked ") { if let Some(last) = found.last_mut() { last.1 = true; } }
    }
    Ok(found)
}

/// Said when git fails or takes too long: not knowing is never "nothing to lose".
const CANNOT_TELL: &str = "Git could not say what this copy holds, so it was left alone. Try again.";

/// Another worktree made inside this copy, or this copy's own git lock. Both say that
/// someone else counts on the folder, which removing it would not show.
fn held_by_others(worktree: &Path) -> Option<String> {
    let own = normalize(worktree);
    let inside = format!("{}/", own);
    let Ok(registered) = registered(worktree) else { return Some(CANNOT_TELL.to_owned()) };
    registered.into_iter().find_map(|(path, locked)| {
        let other = normalize(&path);
        if other == own { return locked.then(|| "This copy is locked with git, so it was left alone. Unlock it with git worktree unlock, then try again.".to_owned()); }
        (other.starts_with(&inside) && path.is_dir())
            .then(|| format!("Another git worktree is inside this copy, at {}. Finish with it or remove it first, then try again.", within(worktree, &path)))
    })
}

fn within(worktree: &Path, path: &Path) -> String {
    let (root, full) = (worktree.canonicalize(), path.canonicalize());
    match (&root, &full) { (Ok(root), Ok(full)) => full.strip_prefix(root).unwrap_or(path).display().to_string(), _ => path.display().to_string() }
}

/// Work inside a task copy that a commit of the copy does not carry, so a merge and
/// clean-up would lose it: a repository made inside it (git records only a pointer
/// to it) and a submodule whose own work is saved nowhere else. `None` when there is none.
pub(crate) fn work_git_cannot_carry(worktree: &Path) -> Option<String> {
    if let Some(problem) = held_by_others(worktree) { return Some(problem); }
    // Git lists a repository inside this one as its folder, with the slash, even here.
    let Ok(untracked) = run_bytes(worktree, &["ls-files", "-z", "--others", "--exclude-standard"]) else { return Some(CANNOT_TELL.to_owned()) };
    if let Some(nested) = nul_paths(&untracked).into_iter().find(|path| path.ends_with('/')) {
        return Some(format!("This copy has another git repository inside it, at {}. Its files would not be merged. Move it out or remove it, then try again.", nested.trim_end_matches('/')));
    }
    let Ok(tracked) = run_bytes(worktree, &["ls-files", "-z", "--stage"]) else { return Some(CANNOT_TELL.to_owned()) };
    nul_paths(&tracked).into_iter()
        .filter_map(|line| line.strip_prefix("160000 ").and_then(|rest| rest.split_once('\t')).map(|(_, path)| path.to_owned()))
        .find_map(|path| {
            let folder = worktree.join(&path);
            if !folder.join(".git").exists() { return None; }
            let Ok(dirty) = is_dirty(&folder) else { return Some(CANNOT_TELL.to_owned()) };
            if dirty { return Some(format!("The submodule at {path} has uncommitted changes, which would not be merged. Commit and push them there first, then try again.")); }
            let Some(unsaved) = run(&folder, &["rev-list", "--count", "HEAD", "--branches", "--not", "--remotes"]).ok().and_then(|count| count.parse::<u64>().ok()) else { return Some(CANNOT_TELL.to_owned()) };
            (unsaved > 0).then(|| format!("The submodule at {path} has commits that were never pushed, so removing this copy would lose them. Push them first, then try again."))
        })
}

/// Only a copy inside this repository's own `<repo>-retinue` family is ever merged,
/// discarded or restored, so a forged record cannot name any other folder.
fn in_family(repo: &Path, worktree: &Path) -> bool {
    let family = repo.file_name().map(|name| format!("{}{FAMILY_SUFFIX}", name.to_string_lossy().to_lowercase()));
    let parent = worktree.parent().and_then(|parent| parent.file_name()).map(|name| name.to_string_lossy().to_lowercase());
    family.is_some() && parent == family
}

/// Whether this repository has a task-copy family folder beside it. Every copy
/// of its work is made inside `<repo>-retinue`, so its presence is what says
/// Retinue has run a task copy here at all; the folder outlives the copies.
pub(crate) fn has_family(repo: &Path) -> bool {
    match (repo.parent(), repo.file_name()) {
        (Some(parent), Some(name)) => parent.join(format!("{}{FAMILY_SUFFIX}", name.to_string_lossy())).is_dir(),
        _ => false,
    }
}

/// Whether git lists this folder as one of the repository's worktrees.
fn is_registered(repo: &Path, worktree: &Path) -> Result<bool, String> {
    let wanted = normalize(worktree);
    Ok(run(repo, &["worktree", "list", "--porcelain"])?.lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .any(|path| normalize(Path::new(path.trim())) == wanted))
}

/// True when the folder is gone or holds nothing. A folder that can't be read is neither.
pub(crate) fn is_empty_or_missing(path: &Path) -> bool {
    match std::fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_none(),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Whether the copy is a registered linked worktree of `repo` with `branch`
/// checked out. A merge refuses anything else, so a forged proposal payload
/// cannot point at an arbitrary branch or folder.
fn verify(repo: &Path, worktree: &Path, branch: &str) -> Result<(), String> {
    if !branch.starts_with("retinue/") { return Err("That is not a Retinue task branch.".to_owned()); }
    if !worktree.is_dir() { return Err("The task's separate copy is gone.".to_owned()); }
    if !in_family(repo, worktree) { return Err("That copy is not in this repository's task folder.".to_owned()); }
    if !is_registered(repo, worktree)? { return Err("That copy is not a worktree of this repository.".to_owned()); }
    let head = run(worktree, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if head != branch { return Err("The task branch is not checked out in that copy.".to_owned()); }
    Ok(())
}

/// Merge a task branch back into the main checkout: fast-forward when possible,
/// otherwise a merge commit. Never forced. A dirty or mis-branched main checkout
/// and any conflict are refused with nothing changed.
pub(crate) fn merge(repo: &Path, worktree: &Path, branch: &str, base: &str) -> Result<String, String> {
    let repo = repo_root(repo).ok_or_else(|| "The project folder is no longer a git repository.".to_owned())?;
    verify(&repo, worktree, branch)?;
    if is_dirty(&repo)? {
        // The copy exists because another task was working here, so a dirty
        // checkout is often that task's own work in progress — never tell the
        // owner to stash it. Untracked files count as dirty too.
        return Err("Another task may still be working in the project folder, or it has uncommitted changes (including new files). Merge once that work is saved and the folder is clean, then approve again.".to_owned());
    }
    let current = current_branch(&repo).map_err(|_| "The project folder is not on a branch, so it cannot merge.".to_owned())?;
    if current != base {
        return Err(format!("The project folder is on {current}, not {base}. Switch back to {base}, then approve again."));
    }
    if run(&repo, &["merge-base", "--is-ancestor", branch, "HEAD"]).is_ok() { return Ok("already merged".to_owned()); }
    if run(&repo, &["merge", "--ff-only", branch]).is_ok() { return Ok("fast-forward".to_owned()); }
    // A merge commit needs an author. Use the same fixed Retinue identity as the
    // task commit, so a machine without a global git identity can still merge.
    match run(&repo, &["-c", "user.name=Retinue", "-c", "user.email=retinue@localhost", "merge", "--no-ff", "--no-edit", branch]) {
        Ok(_) => Ok("merge commit".to_owned()),
        Err(_) => {
            let _ = run(&repo, &["merge", "--abort"]);
            Err("The changes could not be merged cleanly. The branch and its separate copy are untouched.".to_owned())
        }
    }
}

/// Take a task copy away. Returns whether it is gone.
///
/// Retinue deletes the copy itself, never following a link, and lets git drop
/// only its own record (T3 Code #21099). `git worktree remove` walking the tree
/// is the danger: before git 2.54 it follows an NTFS junction inside the copy —
/// a pnpm `node_modules` link to the main checkout's, for instance — and deletes
/// what it points at; from 2.54 it skips one, exits 0 and leaves it, so the copy
/// can never be removed. So every junction and symlink is unlinked as the link
/// it is, the remaining files go, and `git worktree remove --force --force` on
/// the now-missing path only drops metadata (a prune takes what it refuses).
///
/// On Windows git also deletes the files and then fails on the folder itself
/// while a process, such as the coding agent, has it as its working folder. The
/// copy is gone by then, and the empty folder only lasts as long as that
/// process. A folder with anything left in it is a leftover, and must never be
/// reported as a completed cleanup.
fn remove_copy(repo: &Path, worktree: &Path) -> bool {
    // The repository's own folder is never a copy to clear, however it was named.
    if same_folder(repo, worktree) { return false; }
    let cleared = clear_copy(worktree);
    // A removal that failed above keeps git's record: letting git finish a tree
    // walk here is exactly what deletes through a junction.
    if cleared {
        let path = worktree.to_string_lossy().into_owned();
        let _ = run(repo, &["worktree", "remove", "--force", "--force", &path]);
        let _ = run(repo, &["worktree", "prune"]);
    }
    cleared && !is_registered(repo, worktree).unwrap_or(true)
}

/// Delete everything a task copy holds without ever following a link: a junction
/// or a symlink goes as the link itself, never the folder it points at, and a
/// read-only file is cleared the way git clears one. Returns whether the folder
/// is gone or empty afterwards. Called with a folder git has already checked is
/// this repository's own copy.
pub(crate) fn clear_copy(path: &Path) -> bool {
    // The copy's own folder may itself be a link (a copy moved to another drive
    // and linked back): take the link away and never walk into what it points at.
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        if metadata_is_link(&metadata) {
            if std::fs::remove_dir(path).is_err() { let _ = std::fs::remove_file(path); }
            return is_empty_or_missing(path);
        }
    }
    remove_inside(&extended(path));
    is_empty_or_missing(path)
}

/// Whether two paths name the same folder, after resolving them.
fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// A symlink, or on Windows any reparse point (a junction included), read
/// without following it.
fn metadata_is_link(metadata: &std::fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() { return true; }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if metadata.file_attributes() & 0x400 != 0 { return true; }
    }
    false
}

fn remove_inside(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if is_link(&entry, &kind) {
            // `remove_file` takes a file symlink; a Windows junction, and a
            // directory symlink, need `remove_dir`. Either removes only the link.
            if std::fs::remove_file(&path).is_err() { let _ = std::fs::remove_dir(&path); }
            continue;
        }
        if kind.is_dir() {
            remove_inside(&path);
            let _ = std::fs::remove_dir(&path);
            continue;
        }
        if std::fs::remove_file(&path).is_err() { remove_read_only(&path); }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Whether an entry is a link: a symlink, or a Windows junction (a mount-point
/// reparse point), read without following it.
fn is_link(entry: &std::fs::DirEntry, kind: &std::fs::FileType) -> bool {
    if kind.is_symlink() { return true; }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        // FILE_ATTRIBUTE_REPARSE_POINT: any reparse point is removed as itself
        // rather than walked into, whatever tag it carries.
        if entry.metadata().map(|metadata| metadata.file_attributes() & 0x400 != 0).unwrap_or(false) { return true; }
    }
    let _ = entry;
    false
}

/// Windows refuses `remove_file` on a read-only file; git clears the attribute
/// before deleting one, and a copy being taken away has no use for it.
fn remove_read_only(path: &Path) {
    let Ok(metadata) = std::fs::symlink_metadata(path) else { return };
    let mut permissions = metadata.permissions();
    if !permissions.readonly() { return; }
    // The file is deleted on the next line; the warning is about a live file.
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    let _ = std::fs::set_permissions(path, permissions);
    let _ = std::fs::remove_file(path);
}

/// The path as one the long-path API accepts on Windows (`\\?\C:\…`, or
/// `\\?\UNC\server\share\…`), and unchanged elsewhere. A copy after a package
/// install can hold paths past 260 characters. Git prints `C:/…`, and a verbatim
/// path takes no forward slash, so the separators are made native here.
fn extended(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy().replace('/', "\\");
        if text.starts_with(r"\\?\") { return PathBuf::from(text); }
        if let Some(rest) = text.strip_prefix(r"\\") { return PathBuf::from(format!(r"\\?\UNC\{rest}")); }
        if text.len() > 2 && text.as_bytes()[1] == b':' { return PathBuf::from(format!(r"\\?\{text}")); }
    }
    path.to_path_buf()
}

/// Remove a task copy and its now-merged branch. Returns whether the copy is gone.
pub(crate) fn remove_after_merge(repo: &Path, worktree: &Path, branch: &str) -> bool {
    if work_git_cannot_carry(worktree).is_some() { return false; }
    if !remove_copy(repo, worktree) { return false; }
    let _ = run(repo, &["branch", "-d", branch]);
    true
}

/// Discard a task copy the owner rejected: remove the worktree and delete the
/// branch even though its work was never merged. Only reached on an explicit
/// owner choice, or for a copy no conversation ever opened. Returns whether the
/// copy is gone.
pub(crate) fn discard(repo: &Path, worktree: &Path, branch: &str) -> bool {
    // A rejected proposal can be edited before it is decided, so discard is
    // bounded by the same check as a merge: only this repo's own task copy and
    // branch are removed.
    if verify(repo, worktree, branch).is_err() { return false; }
    // The owner gave up this copy, not another worktree inside it or one they locked.
    if held_by_others(worktree).is_some() { return false; }
    if !remove_copy(repo, worktree) { return false; }
    let _ = run(repo, &["branch", "-D", branch]);
    true
}

/// What a conversation's copy needed before its next turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Repair {
    Intact,
    Restored,
    Lost,
}

/// Put a task copy back when its files were taken away while its conversation was
/// still open, which versions before 31 October 2026 did after a turn that changed
/// nothing. The branch survives that, so the copy comes back as it was. Anything in
/// the folder could be the only copy of a bot's work, and git won't check out over
/// it, so a folder with files in it is left alone.
pub(crate) fn restore(repo: &Path, worktree: &Path, branch: &str, base_commit: &str) -> Repair {
    // A linked worktree always has its `.git` file, so this runs no git in the usual case.
    if worktree.join(".git").exists() { return Repair::Intact; }
    if !branch.starts_with("retinue/") || !in_family(repo, worktree) || !is_empty_or_missing(worktree) { return Repair::Lost; }
    let _ = run(repo, &["worktree", "prune"]);
    let path = worktree.to_string_lossy().into_owned();
    let added = if branch_exists(repo, branch) {
        run(repo, &["worktree", "add", &path, branch])
    } else {
        run(repo, &["worktree", "add", "-b", branch, &path, base_commit])
    };
    if added.is_ok() { Repair::Restored } else { Repair::Lost }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn git_available() -> bool {
        Command::new("git").arg("--version").output().map(|output| output.status.success()).unwrap_or(false)
    }

    fn git(dir: &Path, args: &[&str]) -> bool {
        Command::new("git").current_dir(dir).args(args).output().map(|output| output.status.success()).unwrap_or(false)
    }

    /// A temp repo with one committed file, or `None` when git is not on PATH.
    fn repo() -> Option<PathBuf> {
        if !git_available() { return None; }
        let dir = std::env::temp_dir().join(format!("retinue-wt-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(git(&dir, &["init", "-q"]));
        assert!(git(&dir, &["config", "core.autocrlf", "false"]));
        std::fs::write(dir.join("readme.txt"), "hello\n").unwrap();
        assert!(git(&dir, &["add", "."]));
        assert!(git(&dir, &["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "commit", "-q", "-m", "init"]));
        Some(dir)
    }

    #[test]
    fn slug_is_branch_safe_and_never_empty() {
        assert_eq!(slug("Add login!"), "add-login");
        assert_eq!(slug("   "), "task");
        assert_eq!(slug("a/b\\c:d"), "a-b-c-d");
        assert!(slug(&"x".repeat(120)).len() <= MAX_SLUG);
    }

    #[test]
    fn a_taken_name_gets_a_number_and_then_a_short_suffix() {
        let base = slug("Add login");
        assert_eq!(candidate_slug(&base, 0), "add-login");
        assert_eq!(candidate_slug(&base, 1), "add-login-2");
        assert_eq!(candidate_slug(&base, 19), "add-login-20");
        // Past the numbered names a short random suffix keeps the copy inside the
        // slug limit and safe for a branch.
        let long = slug(&"the same first words every message ".repeat(4));
        assert_eq!(long.len(), MAX_SLUG);
        let suffixed = (NAME_ATTEMPTS..NAME_ATTEMPTS + 8).map(|attempt| candidate_slug(&long, attempt)).collect::<Vec<_>>();
        for name in &suffixed {
            assert!(name.len() <= MAX_SLUG, "{name}");
            assert_ne!(name, &long);
            assert!(name.chars().all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'), "{name}");
            assert!(!name.starts_with('-') && !name.ends_with('-'), "{name}");
        }
        assert!(suffixed.iter().collect::<std::collections::BTreeSet<_>>().len() > 1, "{suffixed:?}");
    }

    #[test]
    fn repo_root_is_none_for_a_plain_folder() {
        let dir = std::env::temp_dir().join(format!("retinue-plain-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(repo_root(&dir).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_family_folder_is_what_says_a_task_has_run_here() {
        let Some(repo) = repo() else { return };
        assert!(!has_family(&repo), "a fresh repository has had no task copy");
        let created = create(&repo, "Add login").unwrap();
        assert!(has_family(&created.repo));
        discard(&repo, &created.path, &created.branch);
        assert!(has_family(&created.repo), "the family folder outlives its copies");
        std::fs::remove_dir_all(&repo).ok();
        if let Some(family) = created.path.parent() { std::fs::remove_dir_all(family).ok(); }
    }

    #[test]
    fn a_family_full_of_one_name_still_gets_a_copy() {
        // Owner report (21 November 2026): two messages that start the same way
        // both want `add-login`. The numbered names can all already be taken by
        // copies kept from earlier conversations, so a later copy must still get a
        // short suffix instead of a refusal.
        let Some(repo) = repo() else { return };
        let mut made = Vec::new();
        for index in 0..NAME_ATTEMPTS {
            match create(&repo, "Add login") {
                Ok(copy) => made.push(copy),
                Err(error) => panic!("copy {} failed: {error}", index + 1),
            }
        }
        assert_eq!(made.iter().map(|copy| copy.branch.clone()).collect::<std::collections::BTreeSet<_>>().len(), NAME_ATTEMPTS, "every copy has its own name");
        let extra = create(&repo, "Add login").expect("a task copy still gets a name once every numbered one is taken");
        assert!(extra.branch.starts_with("retinue/add-login-"), "{}", extra.branch);
        assert_eq!(extra.branch.rsplit('-').next().unwrap().len(), SUFFIX_CHARS, "{}", extra.branch);
        for copy in made.iter().chain(std::iter::once(&extra)) {
            discard(&repo, &copy.path, &copy.branch);
        }
        if let Some(family) = made.first().and_then(|copy| copy.path.parent()) { let _ = std::fs::remove_dir_all(family); }
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn simultaneous_creates_all_get_their_own_copy() {
        // A fan-out starts a copy per bot at the same moment. Picking a name and
        // `git worktree add` used to be two unlocked steps, so two bots read the
        // same free name and one failed (T3 Code #25700).
        let Some(repo) = repo() else { return };
        let mut made = Vec::new();
        for _ in 0..3 {
            let start = std::sync::Arc::new(std::sync::Barrier::new(6));
            let mut threads = Vec::new();
            for _ in 0..6 {
                let repo = repo.clone();
                let start = start.clone();
                threads.push(std::thread::spawn(move || {
                    start.wait();
                    create(&repo, "Add login")
                }));
            }
            for thread in threads {
                match thread.join().expect("the creating thread finishes") {
                    Ok(copy) => made.push(copy),
                    Err(error) => panic!("a simultaneous create failed: {error}"),
                }
            }
        }
        let branches: std::collections::BTreeSet<String> = made.iter().map(|copy| copy.branch.clone()).collect();
        let paths: std::collections::BTreeSet<String> = made.iter().map(|copy| normalize(&copy.path)).collect();
        assert_eq!(branches.len(), made.len(), "every copy has its own branch: {branches:?}");
        assert_eq!(paths.len(), made.len(), "every copy has its own folder: {paths:?}");
        for copy in &made {
            assert!(copy.path.is_dir(), "{:?}", copy.path);
            assert!(git(&copy.path, &["rev-parse", "--abbrev-ref", "HEAD"]));
        }
        for copy in &made {
            discard(&repo, &copy.path, &copy.branch);
        }
        std::fs::remove_dir_all(&repo).ok();
    }

    /// The folder the copy's junction points at: outside the copy, with a file in
    /// it that must survive every removal path.
    fn outside_folder() -> PathBuf {
        let outside = std::env::temp_dir().join(format!("retinue-outside-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("precious.txt"), "keep me\n").unwrap();
        outside
    }

    /// A link named `name` inside `copy` that points at `outside`.
    #[cfg(windows)]
    fn link_to(copy: &Path, name: &str, outside: &Path) -> PathBuf {
        let link = copy.join(name);
        // A junction needs no elevation (a symlink does), and it is what pnpm and
        // a shared `node_modules` really use. mklink takes native separators only:
        // git prints `C:/…`, and mklink reads `/Users` as a switch.
        let native = |path: &Path| path.to_string_lossy().replace('/', "\\");
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(native(&link)).arg(native(outside)).output().unwrap();
        assert!(made.status.success(), "mklink /J: {}", String::from_utf8_lossy(&made.stderr));
        link
    }

    #[cfg(unix)]
    fn link_to(copy: &Path, name: &str, outside: &Path) -> PathBuf {
        let link = copy.join(name);
        std::os::unix::fs::symlink(outside, &link).unwrap();
        link
    }

    fn lists_copy(repo: &Path, copy: &Path) -> bool {
        run(repo, &["worktree", "list", "--porcelain"]).unwrap()
            .lines().filter_map(|line| line.strip_prefix("worktree "))
            .any(|path| normalize(Path::new(path.trim())) == normalize(copy))
    }

    #[test]
    fn removing_a_copy_with_a_junction_never_touches_the_folder_outside() {
        // `git worktree remove` used to walk the copy: before git 2.54 it deletes
        // through a junction, and from 2.54 it leaves the junction and fails the
        // removal, so the copy is stuck forever (T3 Code #21099).
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Junction").unwrap();
        let outside = outside_folder();
        let link = link_to(&created.path, "node_modules", &outside);
        assert!(link.join("precious.txt").is_file(), "the junction points at the outside folder");
        assert!(discard(&repo, &created.path, &created.branch), "the copy is gone");
        assert!(!created.path.exists(), "the copy folder is gone");
        assert!(outside.join("precious.txt").is_file(), "the folder outside the copy survives, with its file");
        assert!(!lists_copy(&repo, &created.path), "git no longer lists the copy");
        std::fs::remove_dir_all(&outside).ok();
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn a_copy_folder_that_is_itself_a_link_is_unlinked_never_walked() {
        // The top of the copy as a junction must go as the link: walking into it
        // would empty the folder it points at.
        let Some(repo) = repo() else { return };
        let outside = outside_folder();
        let parent = std::env::temp_dir().join(format!("retinue-link-parent-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&parent).unwrap();
        let link = link_to(&parent, "copy", &outside);
        assert!(link.join("precious.txt").is_file(), "the link points at the outside folder");
        assert!(clear_copy(&link), "the link is gone");
        assert!(!link.exists(), "the link itself is removed");
        assert!(outside.join("precious.txt").is_file(), "the folder the link pointed at keeps its file");
        assert!(!remove_copy(&repo, &repo), "the repository's own folder is never cleared");
        assert!(repo.join(".git").exists(), "the repository is untouched");
        std::fs::remove_dir_all(&outside).ok();
        std::fs::remove_dir_all(&parent).ok();
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn a_path_with_spaces_a_rename_and_a_non_ascii_name_counts_correctly() {
        // Git's human output quotes `ü` (`core.quotepath`) and writes a rename as
        // `old => new`, so neither matched the file list and the rename showed no
        // counts (Monocode #815, 14 December 2026).
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Stats").unwrap();
        std::fs::create_dir_all(created.path.join("docs")).unwrap();
        std::fs::write(created.path.join("docs/übung notes.md"), "eins\nzwei\n").unwrap();
        assert!(git(&created.path, &["add", "-A"]));
        assert!(git(&created.path, &["mv", "readme.txt", "readme renamed.txt"]));
        std::fs::write(created.path.join("new file with spaces.txt"), "x\n").unwrap();
        let summary = inspect(&created.path, &created.base_commit).unwrap();
        let stats = |name: &str| summary.stats.iter().find(|stat| stat.path == name).unwrap_or_else(|| panic!("{name} in {:?}", summary.stats)).clone();
        assert_eq!(summary.files, vec!["docs/übung notes.md".to_owned(), "new file with spaces.txt".to_owned(), "readme renamed.txt".to_owned()], "{:?}", summary.files);
        assert_eq!(stats("docs/übung notes.md"), FileStat { path: "docs/übung notes.md".into(), added: Some(2), removed: Some(0), new: false });
        assert_eq!(stats("readme renamed.txt"), FileStat { path: "readme renamed.txt".into(), added: Some(0), removed: Some(0), new: false }, "the rename's own counts, not none");
        assert_eq!(stats("new file with spaces.txt"), FileStat { path: "new file with spaces.txt".into(), added: None, removed: None, new: true });
        assert_eq!((summary.insertions, summary.deletions, summary.untracked), (2, 0, 1));
        discard(&repo, &created.path, &created.branch);
        std::fs::remove_dir_all(&repo).ok();
    }
    #[test]
    fn worktree_round_trip_merges_then_cleans_up() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        assert_eq!(created.branch, "retinue/add-login");
        // Compare against git's own toplevel (`created.repo`), because the test's
        // `temp_dir()` may be the 8.3 short form while git reports the long one.
        let family = created.repo.parent().unwrap().join(format!("{}-retinue", created.repo.file_name().unwrap().to_str().unwrap()));
        assert!(created.path.starts_with(&family));
        assert_eq!(run(&created.path, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap(), "retinue/add-login");

        std::fs::write(created.path.join("feature.txt"), "one\ntwo\n").unwrap();
        commit_all(&created.path, "Retinue task add-login").unwrap();
        let summary = inspect(&created.path, &created.base_commit).unwrap();
        assert_eq!(summary.files, vec!["feature.txt".to_owned()]);
        assert_eq!(summary.insertions, 2);
        // The merge card's per-file row: committed, so not new, with git's own counts.
        assert_eq!(summary.stats, vec![FileStat { path: "feature.txt".into(), added: Some(2), removed: Some(0), new: false }]);
        std::fs::write(created.path.join("draft.md"), "x\n").unwrap();
        let with_new = inspect(&created.path, &created.base_commit).unwrap();
        assert!(with_new.stats.iter().any(|stat| stat.path == "draft.md" && stat.new && stat.added.is_none()));
        std::fs::remove_file(created.path.join("draft.md")).unwrap();

        assert_eq!(merge(&repo, &created.path, &created.branch, &created.base).unwrap(), "fast-forward");
        assert_eq!(std::fs::read_to_string(repo.join("feature.txt")).unwrap(), "one\ntwo\n");
        remove_after_merge(&repo, &created.path, &created.branch);
        assert!(!created.path.exists());
        assert!(!branch_exists(&repo, &created.branch));
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn merge_refuses_a_dirty_main_checkout() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        std::fs::write(created.path.join("feature.txt"), "x\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        // The owner edits the main checkout without committing.
        std::fs::write(repo.join("readme.txt"), "changed\n").unwrap();
        let error = merge(&repo, &created.path, &created.branch, &created.base).unwrap_err();
        assert!(error.contains("uncommitted changes"), "{error}");
        assert!(!repo.join("feature.txt").exists(), "nothing merged while dirty");
        assert!(created.path.exists(), "the task copy survives a refusal");
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn a_merge_conflict_is_refused_and_leaves_main_clean() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        // Both sides change the same line of the same file.
        std::fs::write(created.path.join("readme.txt"), "task side\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        std::fs::write(repo.join("readme.txt"), "main side\n").unwrap();
        assert!(git(&repo, &["add", "."]));
        assert!(git(&repo, &["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "commit", "-q", "-m", "main edit"]));
        let error = merge(&repo, &created.path, &created.branch, &created.base).unwrap_err();
        assert!(error.contains("could not be merged"), "{error}");
        // Nothing is left half-merged: no merge in progress, the main edit is
        // untouched, and the task copy survives.
        assert!(!repo.join(".git").join("MERGE_HEAD").exists(), "no merge is left in progress");
        assert_eq!(std::fs::read_to_string(repo.join("readme.txt")).unwrap(), "main side\n");
        assert!(created.path.exists(), "the task copy survives a conflict");
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn a_diverged_history_merges_with_a_merge_commit() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        std::fs::write(created.path.join("feature.txt"), "task\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        // A non-conflicting commit on main, so a fast-forward is impossible.
        std::fs::write(repo.join("other.txt"), "main\n").unwrap();
        assert!(git(&repo, &["add", "."]));
        assert!(git(&repo, &["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "commit", "-q", "-m", "main edit"]));
        assert_eq!(merge(&repo, &created.path, &created.branch, &created.base).unwrap(), "merge commit");
        assert!(repo.join("feature.txt").exists() && repo.join("other.txt").exists());
        assert!(!repo.join(".git").join("MERGE_HEAD").exists());
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn an_already_merged_branch_is_reported_not_remerged() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        std::fs::write(created.path.join("feature.txt"), "x\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        assert_eq!(merge(&repo, &created.path, &created.branch, &created.base).unwrap(), "fast-forward");
        // The branch is now an ancestor of HEAD, so a second approval is a no-op.
        assert_eq!(merge(&repo, &created.path, &created.branch, &created.base).unwrap(), "already merged");
        assert!(remove_after_merge(&repo, &created.path, &created.branch), "the copy is gone");
        assert!(!branch_exists(&repo, &created.branch));
        std::fs::remove_dir_all(&repo).ok();
    }

    /// A pull request commits where the owner works. Nothing is removed after it, so
    /// another worktree inside the checkout (Claude Code keeps its own there) is no reason to refuse.
    #[test]
    fn a_commit_for_a_pull_request_works_beside_another_worktree() {
        let Some(repo) = repo() else { return };
        assert!(run(&repo, &["worktree", "add", "-q", "-b", "side", ".claude/worktrees/side"]).is_ok());
        std::fs::write(repo.join("feature.txt"), "x\n").unwrap();
        std::fs::write(repo.join(".git").join("info").join("exclude"), ".claude/\n").unwrap();
        assert!(commit_all(&repo, "As a copy").is_err());
        commit_here(&repo, "Add the feature").unwrap();
        assert_eq!(run(&repo, &["log", "-1", "--format=%s"]).unwrap(), "Add the feature");
        std::fs::remove_dir_all(&repo).ok();
    }

    /// 23 December 2026: `git add -A` records a repository inside the copy as a bare
    /// pointer, so a merge and clean-up threw its files away.
    #[test]
    fn a_copy_that_holds_other_repositories_or_a_lock_is_kept_and_says_why() {
        let Some(repo) = repo() else { return };
        let as_test = |dir: &Path, args: &[&str]| { let mut all = vec!["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "-c", "protocol.file.allow=always"]; all.extend(args); assert!(git(dir, &all), "{args:?}"); };
        // A repository of its own.
        let nested = create(&repo, "Nested").unwrap();
        let inner = nested.path.join("vendor").join("tool");
        std::fs::create_dir_all(&inner).unwrap();
        as_test(&inner, &["init", "-q"]);
        std::fs::write(inner.join("work.txt"), "only here\n").unwrap();
        let refused = commit_all(&nested.path, "Retinue task").unwrap_err();
        assert!(refused.contains("vendor/tool"), "{refused}");
        // A folder that git cannot read is never taken for one with nothing to lose.
        assert!(work_git_cannot_carry(&nested.path.join("no-such-folder")).is_some());
        assert!(!remove_after_merge(&repo, &nested.path, &nested.branch) && inner.join("work.txt").is_file());
        std::fs::remove_dir_all(&inner).unwrap();
        commit_all(&nested.path, "Retinue task").unwrap();
        // Another worktree, in a folder git ignores.
        std::fs::write(nested.path.join(".gitignore"), ".claude/\n").unwrap();
        as_test(&nested.path, &["worktree", "add", "-q", "-b", "side", ".claude/worktrees/side"]);
        let refused = commit_all(&nested.path, "Retinue task").unwrap_err();
        assert!(refused.contains("side"), "{refused}");
        assert!(!discard(&repo, &nested.path, &nested.branch), "a discard does not take another worktree with it");
        as_test(&repo, &["worktree", "remove", "--force", &nested.path.join(".claude/worktrees/side").to_string_lossy()]);
        // The owner's own lock.
        as_test(&repo, &["worktree", "lock", &nested.path.to_string_lossy()]);
        assert!(!discard(&repo, &nested.path, &nested.branch) && nested.path.is_dir());
        as_test(&repo, &["worktree", "unlock", &nested.path.to_string_lossy()]);
        assert!(discard(&repo, &nested.path, &nested.branch), "and nothing else stands in the way");
        // A submodule: clean and pushed is fine, a commit only it has is not.
        let library = std::env::temp_dir().join(format!("retinue-library-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&library).unwrap();
        as_test(&library, &["init", "-q"]);
        as_test(&library, &["commit", "-q", "--allow-empty", "-m", "start"]);
        let copy = create(&repo, "Submodule").unwrap();
        as_test(&copy.path, &["submodule", "add", "-q", &library.to_string_lossy(), "lib"]);
        commit_all(&copy.path, "Retinue task").unwrap();
        as_test(&copy.path.join("lib"), &["commit", "-q", "--allow-empty", "-m", "not pushed"]);
        let refused = commit_all(&copy.path, "Retinue task").unwrap_err();
        assert!(refused.contains("submodule at lib") && refused.contains("never pushed"), "{refused}");
        for folder in [&repo, &library] { std::fs::remove_dir_all(folder).ok(); }
    }

    #[test]
    fn discard_removes_the_copy_and_branch() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Throwaway").unwrap();
        std::fs::write(created.path.join("scratch.txt"), "x\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        discard(&repo, &created.path, &created.branch);
        assert!(!created.path.exists());
        assert!(!branch_exists(&repo, &created.branch));
        std::fs::remove_dir_all(&repo).ok();
    }

    /// The folder as a process's working folder, as a coding agent has it.
    #[cfg(windows)]
    fn holder(folder: &Path) -> std::process::Child {
        Command::new("ping").args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).current_dir(folder).spawn().unwrap()
    }

    // What Windows really does: git deletes everything, then fails on the folder itself.
    // The work is gone and git's record with it, so that is a removal, not a failure.
    #[cfg(windows)]
    #[test]
    fn a_folder_only_held_as_a_working_folder_is_emptied_and_counts_as_gone() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Held").unwrap();
        std::fs::write(created.path.join("scratch.txt"), "x\n").unwrap();
        commit_all(&created.path, "Retinue task").unwrap();
        let mut held = holder(&created.path);
        let gone = discard(&repo, &created.path, &created.branch);
        let contents = std::fs::read_dir(&created.path).map(|entries| entries.count());
        let listed = run(&repo, &["worktree", "list", "--porcelain"]).unwrap();
        let kept_branch = branch_exists(&repo, &created.branch);
        let _ = held.kill();
        let _ = held.wait();
        assert_eq!(contents.unwrap(), 0, "git deleted everything inside the folder");
        assert!(!listed.lines().filter_map(|line| line.strip_prefix("worktree ")).any(|path| normalize(Path::new(path)) == normalize(&created.path)), "and its record: {listed}");
        assert!(gone, "so the copy is gone");
        assert!(!kept_branch, "and its branch goes too");
        std::fs::remove_dir_all(&created.path).ok();
        std::fs::remove_dir_all(&repo).ok();
    }

    #[cfg(windows)]
    #[test]
    fn a_file_stuck_in_the_copy_is_not_a_removal() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Stuck").unwrap();
        // No sharing at all, so nothing can delete this file while it's open.
        let stuck = std::fs::OpenOptions::new().read(true).share_mode(0).open(created.path.join("readme.txt")).unwrap();
        assert!(!discard(&repo, &created.path, &created.branch), "something is left");
        assert!(branch_exists(&repo, &created.branch), "so the branch stays");
        drop(stuck);
        std::fs::remove_dir_all(&created.path).ok();
        std::fs::remove_dir_all(&repo).ok();
    }

    #[test]
    fn a_copy_outside_the_task_folder_is_refused() {
        let Some(repo) = repo() else { return };
        let outside = std::env::temp_dir().join(format!("retinue-outside-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&outside).unwrap();
        let branch = "retinue/outside";
        assert!(git(&repo, &["worktree", "add", "-b", branch, outside.to_str().unwrap(), "HEAD"]));
        assert!(merge(&repo, &outside, branch, &current_branch(&repo).unwrap()).is_err(), "a copy outside <repo>-retinue is never merged");
        discard(&repo, &outside, branch);
        assert!(outside.exists(), "discard refuses a copy outside the task folder");
        // Clean up the deliberately-created worktree.
        let _ = run(&repo, &["worktree", "remove", "--force", outside.to_str().unwrap()]);
        let _ = run(&repo, &["branch", "-D", branch]);
        std::fs::remove_dir_all(&repo).ok();
        std::fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn a_forged_branch_is_refused() {
        let Some(repo) = repo() else { return };
        let created = create(&repo, "Add login").unwrap();
        assert!(merge(&repo, &created.path, "main", &created.base).is_err());
        assert!(merge(&repo, &created.path, "retinue/other", &created.base).is_err());
        discard(&repo, &created.path, &created.branch);
        std::fs::remove_dir_all(&repo).ok();
    }
}
