//! A worktree folder belongs to its project (owner, 14 December 2026).
//!
//! A conversation started in a folder that is a git worktree of a registered
//! project's repository used to show "No project" until the owner registered
//! that exact folder, because the session list matches a project by folder
//! path. The repository a folder belongs to is what `git rev-parse
//! --git-common-dir` answers, and the main checkout and every linked worktree
//! of one repository share it. This module compares that answer: a new
//! conversation in such a folder opens in the project, and an existing
//! conversation is stamped the same way when the list is read, without moving
//! its folder.
//!
//! The git answer is memoised for five minutes per folder (it changes only when
//! a folder stops being a checkout), and at most twelve unknown folders are
//! resolved per list read, so a long list never waits on dozens of git
//! processes. A resolved conversation is stamped in `data.projectId` once, so
//! the answer is durable for the next read; a folder that is not in any
//! registered repository is remembered as a miss for the same five minutes.

use crate::AppState;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long one folder's common-dir answer is trusted.
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);
/// How many unknown folders one list read may resolve. The rest wait for the
/// next read, so opening a database from a much older version stays quick.
const MAX_RESOLVE_PER_READ: usize = 12;

#[derive(Default)]
struct Cache {
    /// The folder key to the project id that owns its repository, or `None`
    /// when it is in none, recorded at the instant it was read.
    seen: HashMap<String, (Option<String>, Instant)>,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Cache::default()))
}

fn folder_key(folder: &str) -> String {
    crate::worktree::normalize(Path::new(folder))
}

/// The first registered project whose folder shares this folder's repository.
/// An exact folder match wins first, so the project's own path is never guessed.
/// `project_dirs` memoises each project's common dir for the whole batch; a
/// project whose folder cannot be read is simply not a match.
fn project_for(projects: &[Value], folder: &Path, project_dirs: &mut Vec<(String, PathBuf)>) -> Option<String> {
    let folder_key = crate::worktree::normalize(folder);
    for project in projects {
        let (Some(id), Some(path)) = (project["id"].as_str(), project["path"].as_str().filter(|path| !path.trim().is_empty())) else { continue };
        if crate::worktree::normalize(Path::new(path)) == folder_key { return Some(id.to_owned()); }
    }
    let common = crate::worktree::common_dir(folder)?;
    let common = crate::worktree::normalize(&common);
    for project in projects {
        let (Some(id), Some(path)) = (project["id"].as_str(), project["path"].as_str().filter(|path| !path.trim().is_empty())) else { continue };
        let key = crate::worktree::normalize(Path::new(path));
        let dir = match project_dirs.iter().find(|(known, _)| known == &key) {
            Some((_, dir)) => dir.clone(),
            None => {
                let Some(dir) = crate::worktree::common_dir(Path::new(path)) else { continue };
                project_dirs.push((key, dir.clone()));
                dir
            }
        };
        if crate::worktree::normalize(&dir) == common { return Some(id.to_owned()); }
    }
    None
}

/// The project a new conversation's folder belongs to, by its repository when
/// the exact path is not a registered project. `None` for a folder outside every
/// registered repository, or when git cannot answer.
pub(crate) async fn resolve(st: &AppState, folder: PathBuf) -> Option<String> {
    let projects = st.db.project_list().ok()?;
    if projects.is_empty() { return None; }
    tokio::task::spawn_blocking(move || project_for(&projects, &folder, &mut Vec::new())).await.ok().flatten()
}

/// The `projectId`, `projectName` and `workspaceLabel` a row takes when its
/// folder belongs to a project.
fn stamp(session: &mut Value, project_id: &str, projects: &[Value]) {
    let name = projects.iter().find(|project| project["id"] == project_id).and_then(|project| project["name"].as_str());
    session["projectId"] = json!(project_id);
    if let Some(name) = name {
        session["projectName"] = json!(name);
        session["workspaceLabel"] = json!(name);
    }
}

/// Applies the worktree rule to a freshly read conversation list. A row that
/// already names a project is left exactly as it is; a row with none gets the
/// inferred project and is stamped in its `data.projectId`, never moved.
pub(crate) async fn apply_to_list(st: &AppState, sessions: &mut [Value]) {
    let projects = st.db.project_list().unwrap_or_default();
    if projects.is_empty() { return; }
    let now = Instant::now();
    let mut resolved: Vec<(usize, String)> = Vec::new();
    let mut fresh: Vec<(usize, String, String)> = Vec::new();
    {
        let Ok(cache) = cache().lock() else { return };
        for (index, session) in sessions.iter().enumerate() {
            if session["projectId"].is_string() { continue; }
            let Some(folder) = session["projectPath"].as_str().filter(|folder| !folder.trim().is_empty()) else { continue };
            let Some(id) = session["id"].as_str() else { continue };
            match cache.seen.get(&folder_key(folder)) {
                Some((project, at)) if now.duration_since(*at) < CACHE_TTL => {
                    if let Some(project) = project { resolved.push((index, project.clone())); }
                }
                _ => fresh.push((index, folder.to_owned(), id.to_owned())),
            }
        }
    }
    if !fresh.is_empty() {
        fresh.truncate(MAX_RESOLVE_PER_READ);
        let projects_for_read = projects.clone();
        let batch = fresh.clone();
        let computed = tokio::task::spawn_blocking(move || {
            let mut project_dirs = Vec::new();
            batch.into_iter().map(|(index, folder, id)| {
                let found = project_for(&projects_for_read, Path::new(&folder), &mut project_dirs);
                (index, folder, id, found)
            }).collect::<Vec<_>>()
        }).await.unwrap_or_default();
        if let Ok(mut cache) = cache().lock() {
            let at = Instant::now();
            // A daemon that sees many short-lived worktree folders keeps the
            // map from growing without bound; expired entries cost one entry.
            if cache.seen.len() > 500 { cache.seen.retain(|_, (_, seen)| at.duration_since(*seen) < CACHE_TTL); }
            for (index, folder, id, found) in computed {
                cache.seen.insert(folder_key(&folder), (found.clone(), at));
                if let Some(project) = found {
                    // One small write, only the first time a conversation is
                    // inferred: every later list read finds the stamp.
                    let _ = st.db.merge_session_data(&id, &json!({"projectId": project}));
                    resolved.push((index, project));
                }
            }
        }
    }
    for (index, project) in resolved {
        if let Some(session) = sessions.get_mut(index) { stamp(session, &project, &projects); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// `git` with no console window, as every spawn in the daemon must be (spawn_window_tests).
    fn git() -> Command {
        let mut command = Command::new("git");
        retinue_process::hide_std_window(&mut command);
        command
    }

    fn git_available() -> bool {
        git().arg("--version").output().map(|output| output.status.success()).unwrap_or(false)
    }

    fn git_ok(dir: &Path, args: &[&str]) -> bool {
        git().current_dir(dir).args(args).output().map(|output| output.status.success()).unwrap_or(false)
    }

    /// A repository with one commit and one linked worktree beside it.
    fn repo_and_worktree(label: &str) -> Option<(PathBuf, PathBuf)> {
        if !git_available() { return None; }
        let dir = std::env::temp_dir().join(format!("retinue-wt-project-{label}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).ok()?;
        git_ok(&dir, &["init", "-q"]).then_some(())?;
        git_ok(&dir, &["config", "core.autocrlf", "false"]).then_some(())?;
        std::fs::write(dir.join("readme.txt"), "hello\n").ok()?;
        git_ok(&dir, &["add", "."]).then_some(())?;
        git_ok(&dir, &["-c", "user.name=Test", "-c", "user.email=test@retinue.local", "commit", "-q", "-m", "init"]).then_some(())?;
        let copy = dir.parent()?.join(format!("{}-copy", dir.file_name()?.to_string_lossy()));
        git_ok(&dir, &["worktree", "add", "-q", "-b", "retinue/copy", copy.to_str()?, "HEAD"]).then_some(())?;
        Some((dir, copy))
    }

    #[test]
    fn a_worktree_and_its_main_checkout_share_a_common_dir() {
        let Some((repo, copy)) = repo_and_worktree("common") else { return };
        let main = crate::worktree::common_dir(&repo).expect("the main checkout has a common dir");
        let linked = crate::worktree::common_dir(&copy).expect("the worktree has a common dir");
        assert_eq!(crate::worktree::normalize(&main), crate::worktree::normalize(&linked));
        assert_eq!(crate::worktree::common_dir(&repo.join("readme.txt")), None, "a file is not a folder");
        let _ = git().current_dir(&repo).args(["worktree", "remove", "--force", copy.to_str().unwrap()]).output();
        let _ = std::fs::remove_dir_all(&repo);
        let _ = std::fs::remove_dir_all(&copy);
    }

    #[tokio::test]
    async fn a_list_read_opens_a_worktree_conversation_in_its_project_without_moving_it() {
        let Some((repo, copy)) = repo_and_worktree("list") else { return };
        let (st, _) = crate::phase2a_tests::state();
        let project = st.db.project_create("Repo", Some(&repo.to_string_lossy())).unwrap().0["id"].as_str().unwrap().to_owned();
        st.db.create_session("wt-session", "rt-test", "codex", &copy.to_string_lossy(), "In a worktree").unwrap();
        st.db.update_session_state("wt-session", "idle").unwrap();
        let mut rows = st.db.session_list(false).unwrap();
        assert!(rows[0]["projectId"].is_null(), "the exact path is not a project");
        apply_to_list(&st, &mut rows).await;
        assert_eq!(rows[0]["projectId"], project.as_str());
        assert_eq!(rows[0]["projectName"], "Repo");
        assert_eq!(rows[0]["projectPath"], copy.to_string_lossy().as_ref(), "the folder is never moved");
        // The resolution is stamped, so the next read already carries it.
        let again = st.db.session_list(false).unwrap();
        assert_eq!(again[0]["projectId"], project.as_str());
        let _ = git().current_dir(&repo).args(["worktree", "remove", "--force", copy.to_str().unwrap()]).output();
        let _ = std::fs::remove_dir_all(&repo);
        let _ = std::fs::remove_dir_all(&copy);
    }
}
