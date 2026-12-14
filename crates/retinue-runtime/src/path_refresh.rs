//! The user's `PATH`, read again while Retinue runs (14 December 2026).
//!
//! A process keeps the `PATH` it started with. A coding agent installed, moved
//! or updated while the daemon runs — by `runtime.install`, "Update all", or the
//! owner's own installer — therefore stays invisible until a relaunch, which is
//! exactly T3 Code's issue #28714: the first launch after an update reported
//! every provider CLI "not found on PATH" until the app was restarted.
//!
//! After an install or an update, and on `runtime.refresh`, the daemon calls
//! [`refresh_user_path`]: it reads the `PATH` the owner's environment now holds
//! and appends the entries this process does not have. Nothing is removed, so
//! every tool that resolved before resolves exactly as it did; a directory the
//! owner took out of `PATH` is not silently put back in front of one that stayed.
//!
//! On Windows the answer is the registry, which is where an installer writes:
//! the machine's `Path` first and then the user's, the order Windows builds.
//! The read is one windowless `reg query` per key, its output is parsed and
//! never logged, and `%NAME%` is expanded as `REG_EXPAND_SZ` means. On Unix the
//! login shell is the place `PATH` changes, so the probe `shell.rs` already owns
//! runs again. Nothing here runs on a timer, and the merged value is the only
//! thing kept.

/// The machine-wide environment key. `HKLM\Environment` does not exist: Windows
/// stores the machine's variables under the Session Manager's `Environment`.
#[cfg(windows)]
const MACHINE_ENVIRONMENT: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
/// The user's own environment key, where an installer adds its folder.
#[cfg(windows)]
const USER_ENVIRONMENT: &str = r"HKCU\Environment";

/// Read the `PATH` the owner's environment now holds and append the entries this
/// process does not have. Returns whether the process `PATH` changed; the caller
/// may log that in one fixed sentence, never the value.
pub fn refresh_user_path() -> bool {
    #[cfg(windows)]
    {
        let current = std::env::var("PATH").ok();
        let Some(merged) = merged_path(current.as_deref(), registered_path().as_deref()) else { return false };
        if current.as_deref() == Some(merged.as_str()) { return false; }
        // The process PATH is what resolve_command and every child reads; a key
        // that already gained all of this changes nothing, so no write happens.
        std::env::set_var("PATH", &merged);
        true
    }
    #[cfg(not(windows))]
    {
        crate::shell::hydrate_login_shell_path()
    }
}

/// The one merge: everything this process already has, in its order, then any
/// entry the environment gained. `None` when nothing readable was added.
#[cfg(windows)]
fn merged_path(current: Option<&str>, registered: Option<&str>) -> Option<String> {
    let registered = registered.filter(|path| !path.trim().is_empty())?;
    crate::shell::merge_path(current, Some(registered), true)
}

/// The machine's and the user's `Path` values, expanded, in Windows' own order.
#[cfg(windows)]
fn registered_path() -> Option<String> {
    let joined = [reg_value(MACHINE_ENVIRONMENT, "Path"), reg_value(USER_ENVIRONMENT, "Path")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(";");
    let expanded = expand_percent(&joined);
    let expanded = expanded.trim().trim_matches(';');
    (!expanded.is_empty()).then(|| expanded.to_owned())
}

/// One value from one registry key, or `None` when the key, the value or the
/// read is missing. The answer is read for the value alone and never logged.
#[cfg(windows)]
fn reg_value(key: &str, name: &str) -> Option<String> {
    let mut command = std::process::Command::new("reg");
    retinue_process::hide_std_window(&mut command);
    let output = command.args(["query", key, "/v", name]).output().ok()?;
    if !output.status.success() { return None; }
    parse_reg_value(&String::from_utf8_lossy(&output.stdout), name)
}

/// The data column of one `reg query` answer:
///
/// ```text
/// HKEY_CURRENT_USER\Environment
///     Path    REG_EXPAND_SZ    C:\Tools;%USERPROFILE%\bin
/// ```
///
/// The name has to be the whole value name: `PATHEXT` also starts with `Path`.
/// A type the answer does not carry (or a line shaped otherwise) gives `None`
/// rather than a guess.
#[cfg(windows)]
fn parse_reg_value(text: &str, name: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        let lower = line.to_ascii_lowercase();
        let wanted = name.to_ascii_lowercase();
        if !lower.starts_with(&wanted) { continue; }
        let rest = line[name.len()..].trim_start();
        if rest.len() == line.len() - name.len() { continue; }
        let value = ["REG_EXPAND_SZ", "REG_SZ"].iter().find_map(|kind| rest.strip_prefix(kind))?;
        return Some(value.trim_start().to_owned());
    }
    None
}

/// `%NAME%` expanded from this process's environment, as `REG_EXPAND_SZ` means.
/// A name that is not set stays as it was written, so nothing is lost.
#[cfg(windows)]
fn expand_percent(text: &str) -> String {
    expand_percent_with(text, |name| std::env::var(name).ok())
}

#[cfg(windows)]
fn expand_percent_with(text: &str, lookup: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            out.push('%');
            rest = after;
            break;
        };
        let name = &after[..end];
        let value = if name.is_empty() { None } else { lookup(name) };
        match value {
            Some(value) => out.push_str(&value),
            None => {
                out.push('%');
                out.push_str(name);
                out.push('%');
            }
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    // Only the Windows tests reach this module's private helpers.
    #[cfg(windows)]
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_registry_answer_is_read_for_the_one_value_it_names() {
        let answer = "\r\nHKEY_CURRENT_USER\\Environment\r\n    Path    REG_EXPAND_SZ    C:\\Tools;%USERPROFILE%\\bin\r\n    PATHEXT    REG_SZ    .COM;.EXE\r\n\r\n";
        assert_eq!(parse_reg_value(answer, "Path").as_deref(), Some(r"C:\Tools;%USERPROFILE%\bin"), "not PATHEXT, which starts with the same letters");
        assert_eq!(parse_reg_value("    Path    REG_SZ    D:\\bin\r\n", "Path").as_deref(), Some("D:\\bin"));
        assert_eq!(parse_reg_value("HKEY_CURRENT_USER\\Environment\r\n", "Path"), None);
        assert_eq!(parse_reg_value("    Path    REG_DWORD    0x1\r\n", "Path"), None, "a type a PATH is not");
    }

    #[cfg(windows)]
    #[test]
    fn percent_names_expand_and_unknown_ones_stay_as_written() {
        let expanded = expand_percent_with(r"C:\a;%HOME%\bin;%NOT_SET_ANYWHERE%\x", |name| (name == "HOME").then(|| r"D:\home".to_owned()));
        assert_eq!(expanded, r"C:\a;D:\home\bin;%NOT_SET_ANYWHERE%\x");
        assert_eq!(expand_percent_with("no names here", |_| None), "no names here");
        assert_eq!(expand_percent_with("100% done", |_| None), "100% done");
    }

    #[cfg(windows)]
    #[test]
    fn the_new_entries_go_after_the_ones_this_process_already_has() {
        assert_eq!(
            merged_path(Some(r"C:\a;C:\b"), Some(r"C:\b;C:\new")).as_deref(),
            Some(r"C:\a;C:\b;C:\new"),
            "a tool that resolved before resolves the same way"
        );
        assert_eq!(merged_path(Some(r"C:\a"), None), None, "nothing readable was added");
        assert_eq!(merged_path(Some(r"C:\a"), Some("")).as_deref(), None, "an empty registry value adds nothing");
    }

    /// The bug's shape, without the registry: a CLI that appears in a folder the
    /// user's `PATH` gained is found only once the `PATH` is read again. The
    /// process `PATH` is the one piece of shared state here, so this test holds
    /// it, puts it back, and does not read the registry.
    #[test]
    fn a_cli_in_a_new_path_entry_resolves_once_the_path_is_merged() {
        static PATH_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _held = PATH_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let unique = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|since| since.as_nanos()).unwrap_or(0));
        let dir = std::env::temp_dir().join(format!("retinue-path-{unique}"));
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("retinue-fresh-{unique}");
        let file = dir.join(if cfg!(windows) { format!("{name}.cmd") } else { name.clone() });
        std::fs::write(&file, "echo hi\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let was = std::env::var_os("PATH");
        assert!(crate::resolve_command(&name).is_none(), "a CLI installed after start is invisible at first: this is the bug");
        let merged = crate::shell::merge_path(std::env::var("PATH").ok().as_deref(), Some(dir.to_string_lossy().as_ref()), cfg!(windows)).unwrap();
        std::env::set_var("PATH", &merged);
        let found = crate::resolve_command(&name);
        match was {
            Some(value) => std::env::set_var("PATH", value),
            None => std::env::remove_var("PATH"),
        }
        assert_eq!(found.map(|command| command.executable), Some(file), "the same name now resolves in the folder the PATH gained");
        std::fs::remove_dir_all(&dir).ok();
    }
}
