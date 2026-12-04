//! The marker a silent Windows update leaves behind, and what the next start
//! says about it. Quiet mode removes every visible failure surface, so without
//! a marker "the app is gone and did not come back" is the only symptom
//! (`docs/research/updater-installer-2026-12/retinue-silent-update.md` §6).
//!
//! It holds three strings and nothing else: no paths, no message text, no
//! installer output. A start that finds it compares its own version with the
//! two it names, deletes it, and tells the window whether the install got there.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

/// Beside the daemon's database, in `%LOCALAPPDATA%\Retinue`.
pub(crate) const MARKER_FILE: &str = "update-in-progress.json";

/// What a start found in the marker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    /// The running version is the one the install was aiming for.
    Updated { from: String, to: String },
    /// The install did not reach its target: the update did not finish.
    Incomplete { from: String, to: String },
    /// No marker, or one that cannot be read: nothing to say.
    Absent,
}

/// The file's whole content, in this order and nothing else.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Marker {
    from: String,
    to: String,
    started_at: String,
}

/// Writes the marker before the installer runs. Called from the install path,
/// so a crash after the process exits still leaves it behind.
pub(crate) fn mark(_app: &AppHandle, from: &str, to: &str) -> Result<(), String> {
    let dir = crate::retinue_data_dir().ok_or_else(|| "The Retinue data folder is unavailable.".to_string())?;
    mark_in(&dir, from, to)
}

pub(crate) fn mark_in(dir: &Path, from: &str, to: &str) -> Result<(), String> {
    if from.trim().is_empty() || to.trim().is_empty() {
        return Err("The update marker needs both versions.".to_string());
    }
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let marker = Marker {
        from: from.to_owned(),
        to: to.to_owned(),
        started_at: chrono::Utc::now().to_rfc3339(),
    };
    let bytes = serde_json::to_vec(&marker).map_err(|error| error.to_string())?;
    // Written beside the target and renamed, so a crash mid-write cannot leave
    // half a marker that reads as "no marker at all".
    let temp = dir.join(format!("{MARKER_FILE}.tmp"));
    std::fs::write(&temp, bytes).map_err(|error| error.to_string())?;
    std::fs::rename(&temp, dir.join(MARKER_FILE)).map_err(|error| error.to_string())
}

/// Reads the marker the last install left and clears it. Called once from
/// `setup`, before the window can ask anything: a marker never outlives one
/// start, even when it cannot be believed.
pub(crate) fn settle(app: &AppHandle) -> Settle {
    let Some(dir) = crate::retinue_data_dir() else {
        return Settle::Absent;
    };
    settle_in(&dir, &app.package_info().version.to_string())
}

fn settle_in(dir: &Path, current: &str) -> Settle {
    let path = dir.join(MARKER_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return Settle::Absent;
    };
    // One read, then gone: a marker that survives its own start is stale.
    let _ = std::fs::remove_file(&path);
    let Ok(marker) = serde_json::from_slice::<Marker>(&bytes) else {
        return Settle::Absent;
    };
    if marker.to == current {
        Settle::Updated {
            from: marker.from,
            to: marker.to,
        }
    } else {
        Settle::Incomplete {
            from: marker.from,
            to: marker.to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    /// A folder of its own under the system temp directory; the marker module
    /// never touches the real data folder in a test.
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "retinue-update-marker-{name}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_marker_holds_only_the_three_versions_and_a_time() {
        let marker = Marker {
            from: "0.2.0-beta.20".to_owned(),
            to: "0.2.0-beta.21".to_owned(),
            started_at: "2026-12-03T20:00:00+00:00".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&marker).unwrap(),
            json!({
                "from": "0.2.0-beta.20",
                "to": "0.2.0-beta.21",
                "startedAt": "2026-12-03T20:00:00+00:00",
            })
        );
    }

    #[test]
    fn an_install_that_reached_its_version_settles_as_updated() {
        let dir = temp_dir("updated");
        mark_in(&dir, "0.2.0-beta.20", "0.2.0-beta.21").unwrap();

        let settle = settle_in(&dir, "0.2.0-beta.21");
        assert_eq!(
            settle,
            Settle::Updated {
                from: "0.2.0-beta.20".to_owned(),
                to: "0.2.0-beta.21".to_owned(),
            }
        );
        assert!(!dir.join(MARKER_FILE).exists(), "settling clears the marker");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_install_that_left_the_old_version_settles_as_incomplete() {
        let dir = temp_dir("incomplete");
        mark_in(&dir, "0.2.0-beta.20", "0.2.0-beta.21").unwrap();

        let settle = settle_in(&dir, "0.2.0-beta.20");
        assert_eq!(
            settle,
            Settle::Incomplete {
                from: "0.2.0-beta.20".to_owned(),
                to: "0.2.0-beta.21".to_owned(),
            }
        );
        assert!(!dir.join(MARKER_FILE).exists(), "settling clears the marker");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn no_marker_settles_as_absent_and_creates_nothing() {
        let dir = temp_dir("absent");

        assert_eq!(settle_in(&dir, "0.2.0-beta.20"), Settle::Absent);
        assert!(!dir.join(MARKER_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_marker_that_cannot_be_read_is_dropped_and_settles_as_absent() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join(MARKER_FILE), b"{").unwrap();

        assert_eq!(settle_in(&dir, "0.2.0-beta.20"), Settle::Absent);
        assert!(!dir.join(MARKER_FILE).exists(), "a broken marker is removed");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_marker_without_a_target_version_is_refused() {
        let dir = temp_dir("refused");
        assert!(mark_in(&dir, "0.2.0-beta.20", "").is_err());
        assert!(!dir.join(MARKER_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
