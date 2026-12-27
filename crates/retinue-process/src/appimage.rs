//! The environment an AppImage gives its own app, taken back out before the app
//! starts anybody else's program (23 December 2026; Orca does the same for its
//! terminals).
//!
//! The launcher inside an AppImage points Python, Perl, Qt, GTK and the dynamic
//! linker at the folder it is mounted from. The window needs that. A coding
//! agent, `git` or a terminal does not: with `PYTHONHOME` in the image every
//! `python3` ends at start-up, and with its `LD_LIBRARY_PATH` the system's
//! `curl` loads the image's older OpenSSL and will not run.

/// Set by the launcher whatever the owner had, so nothing of theirs is lost.
const LAUNCHER_ONLY: [&str; 6] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_THEME", "PYTHONDONTWRITEBYTECODE"];

/// What to change in `vars` so a child sees the environment the owner started
/// the app with: `None` removes the variable, `Some` gives its remaining value.
/// Empty when this is not an AppImage. A `RETINUE_` variable is Retinue's own
/// and may name a file inside the image, so it is left alone.
pub fn restored_environment(vars: impl IntoIterator<Item = (String, String)>) -> Vec<(String, Option<String>)> {
    let vars: Vec<(String, String)> = vars.into_iter().collect();
    let Some(root) = vars.iter().find(|(name, _)| name == "APPDIR").map(|(_, value)| value.trim_end_matches('/').to_owned()).filter(|root| root.starts_with('/')) else {
        return Vec::new();
    };
    let inside = |part: &str| part.strip_prefix(root.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    vars.into_iter()
        .filter(|(name, _)| !name.starts_with("RETINUE_"))
        .filter_map(|(name, value)| {
            if LAUNCHER_ONLY.contains(&name.as_str()) {
                return Some((name, None));
            }
            if !value.split(':').any(inside) {
                return None;
            }
            // The launcher joins its entries to an unset variable with a bare
            // `:`; an empty entry means the current folder, so it goes too.
            let kept = value.split(':').filter(|part| !part.is_empty() && !inside(part)).collect::<Vec<_>>().join(":");
            // `/usr/share` alone is the launcher's own addition. Left in place it
            // would hide the default that also has `/usr/local/share`.
            let kept = if name == "XDG_DATA_DIRS" && kept == "/usr/share" { String::new() } else { kept };
            Some((name, (!kept.is_empty()).then_some(kept)))
        })
        .collect()
}

/// The same for this whole process. The daemon calls it first thing, while it
/// has one thread, so every program it starts later is covered. Its own
/// libraries are already loaded by then.
pub fn restore_process_environment() {
    #[cfg(target_os = "linux")]
    for (name, value) in restored_environment(utf8_vars()) {
        match value {
            Some(value) => std::env::set_var(name, value),
            None => std::env::remove_var(name),
        }
    }
}

/// The same for one command, for the window's process, which keeps the
/// launcher's environment for its own web view.
pub fn restore_command_environment(command: &mut std::process::Command) {
    #[cfg(target_os = "linux")]
    for (name, value) in restored_environment(utf8_vars()) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

#[cfg(target_os = "linux")]
fn utf8_vars() -> impl Iterator<Item = (String, String)> {
    std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
}

#[cfg(test)]
mod tests {
    use super::restored_environment;
    use std::collections::HashMap;

    fn changes(vars: &[(&str, &str)]) -> HashMap<String, Option<String>> {
        restored_environment(vars.iter().map(|(name, value)| (name.to_string(), value.to_string()))).into_iter().collect()
    }

    #[test]
    fn outside_an_appimage_nothing_changes() {
        assert!(changes(&[("PATH", "/usr/bin"), ("PYTHONHOME", "/opt/python"), ("GTK_THEME", "Mine")]).is_empty());
    }

    #[test]
    fn the_images_own_values_go_and_the_owners_stay() {
        let changed = changes(&[
            ("APPDIR", "/tmp/.mount_Retinu"),
            ("APPIMAGE", "/home/me/Retinue.AppImage"),
            ("PYTHONHOME", "/tmp/.mount_Retinu/usr/"),
            ("PYTHONPATH", "/tmp/.mount_Retinu/usr/share/pyshared/:/home/me/lib"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_Retinu/usr/lib/:/tmp/.mount_Retinu/lib64/:"),
            ("PATH", "/tmp/.mount_Retinu/usr/bin/:/home/me/.local/bin:/usr/bin"),
            ("GSETTINGS_SCHEMA_DIR", "/tmp/.mount_Retinu//usr/share/glib-2.0/schemas"),
            ("GTK_THEME", "Adwaita:dark"),
            ("HOME", "/home/me"),
            ("LANG", "en_GB.UTF-8"),
        ]);
        for gone in ["APPDIR", "APPIMAGE", "PYTHONHOME", "LD_LIBRARY_PATH", "GSETTINGS_SCHEMA_DIR", "GTK_THEME"] {
            assert_eq!(changed.get(gone), Some(&None), "{gone}");
        }
        assert_eq!(changed["PYTHONPATH"].as_deref(), Some("/home/me/lib"));
        assert_eq!(changed["PATH"].as_deref(), Some("/home/me/.local/bin:/usr/bin"));
        assert!(!changed.contains_key("HOME") && !changed.contains_key("LANG"));
    }

    #[test]
    fn data_folders_return_to_the_default_or_to_the_owners_list() {
        let launcher = |rest: &str| format!("/app/usr/share/:/app/usr/share:/usr/share:{rest}");
        assert_eq!(changes(&[("APPDIR", "/app"), ("XDG_DATA_DIRS", &launcher(""))])["XDG_DATA_DIRS"], None);
        assert_eq!(changes(&[("APPDIR", "/app"), ("XDG_DATA_DIRS", &launcher("/opt/share"))])["XDG_DATA_DIRS"].as_deref(), Some("/usr/share:/opt/share"));
    }

    #[test]
    fn retinues_own_paths_and_look_alike_folders_are_left_alone() {
        let changed = changes(&[("APPDIR", "/app"), ("RETINUE_WEB_DIR", "/app/usr/lib/web"), ("PATH", "/application/bin:/usr/bin")]);
        assert!(!changed.contains_key("RETINUE_WEB_DIR") && !changed.contains_key("PATH"), "{changed:?}");
    }
}
