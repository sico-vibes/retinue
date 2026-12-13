//! Wave 12, part F: the Doctor.
//!
//! One read-only pass over the things that most often stop Retinue working: the
//! coding agents it discovered, the database file, the hook bridge beside the
//! daemon, the Remote gateway when it is on, and the on-device speech model when
//! one is installed. Every check says what it looked at in a sentence the owner
//! can act on.
//!
//! Two rules keep it safe:
//!
//! 1. **A fix is an existing safe RPC.** A check never invents a destructive
//!    action; a rescan (`runtime.refresh`) and a sign-in reset
//!    (`runtime.auth.clear`) are the whole vocabulary, and a check with nothing
//!    safe to offer reports `fix: null`.
//! 2. **No secrets in `detail`.** No tokens, credential contents or environment
//!    values: only executable paths, versions, counts, status words and SQLite's
//!    own answer.

use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::{derr, AppState, DispatchError};

/// The app's own local data folder name on Windows (`tauri.conf.json`'s
/// identifier, which is what the shell's `app_local_data_dir` resolves to).
const APP_LOCAL_FOLDER: &str = "com.retinue.desktop";

/// A short, single-line detail: provider text can wrap, a Doctor row cannot.
fn one_line(text: &str, limit: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(limit).collect()
}

fn check(id: &str, area: &str, label: &str, status: &str, detail: String, fix: Option<Value>) -> Value {
    json!({"id":id,"area":area,"label":label,"status":status,"detail":detail,"fix":fix})
}

/// The one fix a missing runtime or a failed protocol probe offers: scan again.
fn rescan_fix() -> Value {
    json!({"label":"Scan for coding agents again","method":"runtime.refresh","params":{}})
}

/// Is this coding agent switched off in Settings? A published row carries
/// `enabled: false` (and `status: "disabled"`); a row saved before those stamps
/// existed reads as on.
fn runtime_is_off(runtime: &Value) -> bool {
    runtime["enabled"].as_bool() == Some(false)
        || runtime["disabled"].as_bool() == Some(true)
        || runtime["status"].as_str().is_some_and(|status| status.eq_ignore_ascii_case("disabled"))
}

/// Every coding agent the daemon keeps a record for: installed, version, sign-in
/// and protocol, all read from the stored records rather than run again here.
fn runtime_checks(runtimes: &[Value]) -> Vec<Value> {
    let mut checks = Vec::new();
    for runtime in runtimes {
        let id = runtime["id"].as_str().unwrap_or("");
        let provider = runtime["provider"].as_str().unwrap_or("");
        let name = runtime["displayName"].as_str().map(str::trim).filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| crate::provider_display_name(provider).to_owned());
        // An agent the owner turned off is not failing: one quiet row says so
        // and nothing else is checked (owner report, 15 November 2026: an off
        // optional CLI still reported a protocol failure).
        if runtime_is_off(runtime) {
            checks.push(check(&format!("runtime.{id}.enabled"), "runtime", &format!("{name} is turned off"), "ok",
                format!("{name} is turned off in Settings. Turn it back on to use it."), None));
            continue;
        }
        let executable = runtime["executablePath"].as_str().unwrap_or("");
        let installed = !executable.is_empty() && Path::new(executable).is_file();
        checks.push(if installed {
            check(&format!("runtime.{id}.installed"), "runtime", &format!("{name} is installed"), "ok", format!("Found at {executable}."), None)
        } else {
            check(&format!("runtime.{id}.installed"), "runtime", &format!("{name} is installed"), "fail",
                if executable.is_empty() { format!("{name} was not found on this computer.") } else { format!("{name} is not at {executable} any more.") },
                Some(rescan_fix()))
        });
        let version = runtime["version"].as_str().map(str::trim).filter(|version| !version.is_empty());
        checks.push(match version {
            Some(version) => check(&format!("runtime.{id}.version"), "runtime", &format!("{name} reports its version"), "ok", format!("Version {version}."), None),
            None => check(&format!("runtime.{id}.version"), "runtime", &format!("{name} reports its version"), "warn", format!("{name} did not report a version."), Some(rescan_fix())),
        });
        // The protocol pin (Phase 5, section 4): a Codex that is not the version
        // Retinue's adapter was checked against runs anyway. This row is the
        // honest note that the protocol may have moved under us.
        if let Some(schema) = protocol_note(&name, runtime["protocol"].as_object()) {
            checks.push(check(&format!("runtime.{id}.protocolSchema"), "runtime", &format!("{name} matches the protocol Retinue was checked against"), "warn", schema, None));
        }
        let auth = runtime["authState"].as_str().unwrap_or("unknown");        let (status, detail, fix) = match auth {
            "authenticated" => ("ok", format!("{name} is signed in."), None),
            "sign_in_failed" => ("fail", format!("{name} could not sign in last time it ran. Sign in again in the coding agent itself."), None),
            "unauthenticated" => ("warn", format!("{name} is not signed in."), None),
            _ => ("warn", format!("Retinue could not tell whether {name} is signed in."), Some(rescan_fix())),
        };
        checks.push(check(&format!("runtime.{id}.auth"), "runtime", &format!("{name} is signed in"), status, detail, fix));
        // Issue #15 (8 December 2026, revised 13 December): one line per provider
        // saying whether the conversation's task list reaches the window, and
        // through what. Claude Code, Codex and OpenCode report their own;
        // Antigravity reports its own checklist as a tool call; Grok Build has no
        // documented one, so its list is Retinue's `update_todos`.
        let plan = match provider {
            "claude" => "Claude Code's `TodoWrite` list appears under the conversation.",
            "codex" => "Codex's plan updates appear under the conversation.",
            "opencode" => "OpenCode's plan update or `todowrite` list appears under the conversation.",
            "antigravity" => "Antigravity's own `update_steps` checklist becomes the list when it sends one; Retinue's `update_todos` is always there.",
            "grok" => "Retinue's `update_todos` tool keeps the list; no list of its own is confirmed.",
            _ => "Retinue's `update_todos` tool keeps the list.",
        };
        checks.push(check(&format!("runtime.{id}.plan"), "runtime", &format!("{name} keeps a task list"), "ok", plan.to_owned(), None));
        let online = runtime["status"].as_str().unwrap_or("").eq_ignore_ascii_case("online");
        let step = runtime["probeStep"].as_str().unwrap_or("");
        checks.push(if online {
            check(&format!("runtime.{id}.protocol"), "runtime", &format!("{name} speaks the protocol Retinue needs"), "ok", format!("The {} protocol check passed.", runtime["protocolFamily"].as_str().unwrap_or("expected")), None)
        } else if step == "Protocol check" {
            check(&format!("runtime.{id}.protocol"), "runtime", &format!("{name} speaks the protocol Retinue needs"), "fail",
                format!("{name} did not answer with the expected protocol. Update it and scan again."), Some(rescan_fix()))
        } else {
            check(&format!("runtime.{id}.protocol"), "runtime", &format!("{name} speaks the protocol Retinue needs"), "warn",
                if step.is_empty() { format!("{name}'s protocol was not checked yet.") } else { format!("The {step} step of the check did not finish.") }, Some(rescan_fix()))
        });
    }
    checks
}

/// The protocol pin a runtime row carries (`protocol: {pinned, installed, match}`,
/// only Codex has one). `None` when the row is not pinned or already matches, so
/// the Doctor only speaks up when there is something to say.
fn protocol_note(name: &str, protocol: Option<&serde_json::Map<String, Value>>) -> Option<String> {
    let protocol = protocol?;
    if protocol.get("match").and_then(Value::as_bool) == Some(true) { return None; }
    let pinned = protocol.get("pinned").and_then(Value::as_str)?.trim();
    let installed = protocol.get("installed").and_then(Value::as_str)?.trim();
    if pinned.is_empty() || installed.is_empty() { return None; }
    Some(if version_is_newer(installed, pinned) {
        format!("{name} {installed} is newer than the version Retinue was checked against ({pinned}).")
    } else {
        format!("{name} {installed} is not the version Retinue was checked against ({pinned}).")
    })
}

/// A dotted version comparison, numeric per part, so `0.170.2` is newer than
/// `0.165.0` and `0.9.9` is older than `0.165.0`.
fn version_is_newer(left: &str, right: &str) -> bool {
    fn parts(version: &str) -> Vec<u64> {
        version.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty()).map(|part| part.parse().unwrap_or(0)).collect()
    }
    let (left, right) = (parts(left), parts(right));
    for index in 0..left.len().max(right.len()) {
        match left.get(index).copied().unwrap_or(0).cmp(&right.get(index).copied().unwrap_or(0)) {
            std::cmp::Ordering::Greater => return true,
            std::cmp::Ordering::Less => return false,
            std::cmp::Ordering::Equal => {}
        }
    }
    false
}

/// The database: SQLite's quick check, the schema version, and the file's size.
fn database_checks(st: &AppState) -> Vec<Value> {
    let Ok(diagnosis) = st.db.diagnosis() else {
        return vec![check("database.read", "database", "Retinue can read its database", "fail",
            "The database could not be read.".to_owned(), None)];
    };
    let quick = diagnosis["quickCheck"].as_str().unwrap_or("unknown");
    let version = diagnosis["schemaVersion"].as_i64().unwrap_or(0);
    let migrations = diagnosis["schemaMigrations"].as_i64().unwrap_or(0);
    let size = diagnosis["sizeBytes"].as_u64().unwrap_or(0);
    let marker = st.db.integrity_marker().ok().flatten();
    vec![
        check("database.quickCheck", "database", "The database is intact", if quick == "ok" { "ok" } else { "fail" },
            if quick == "ok" { "SQLite's quick check passed.".to_owned() } else { format!("SQLite's quick check reported: {}.", one_line(quick, 160)) }, None),
        check("database.schema", "database", "The database schema is current", if version == migrations { "ok" } else { "fail" },
            format!("Schema version {version} of {migrations}, using {}.", human_size(size)), None),
        integrity_row(marker.as_ref()),
    ]
}

/// 21 November 2026: the whole-file check runs after the ready line now, once a
/// day or when the file changed, so its last result is reported here rather
/// than by a start that reads every page. A failed check leaves no fix: nothing
/// is repaired or deleted, and the next start checks again before serving.
fn integrity_row(marker: Option<&Value>) -> Value {
    let Some(marker) = marker else {
        return check("database.integrity", "database", "The whole database was checked", "warn",
            "The full check has not run yet. Retinue runs it in the background a minute after start-up.".to_owned(), None);
    };
    let when = marker["checkedAt"].as_str().and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
        .map(|stamp| stamp.with_timezone(&chrono::Utc).format("%-d %B at %H:%M UTC").to_string())
        .unwrap_or_else(|| "an unknown time".to_owned());
    let size = human_size(marker["sizeBytes"].as_u64().unwrap_or(0));
    if marker["result"].as_str() == Some("ok") {
        return check("database.integrity", "database", "The whole database was checked", "ok",
            format!("The full check passed on {when}, over {size}."), None);
    }
    let detail = marker["detail"].as_str().unwrap_or("the check gave no reason");
    check("database.integrity", "database", "The whole database was checked", "fail",
        format!("The full check failed on {when}: {}. Nothing was changed; the next start checks again before Retinue serves the database.", one_line(detail, 160)), None)
}

/// 20 November 2026: the pages the cleanup freed stay inside the file until one
/// full `VACUUM` gives them back. That rewrites the whole file and needs about
/// its own size in free space, so it is offered here as the owner's action and
/// never run automatically (the background task only steps an already
/// incremental file).
fn storage_checks(st: &AppState) -> Vec<Value> {
    const GIVE_BACK: u64 = 8 * 1024 * 1024;
    let Ok(shape) = st.db.database_shape() else { return Vec::new() };
    let size = shape["sizeBytes"].as_u64().unwrap_or(0);
    let reclaimable = shape["reclaimableBytes"].as_u64().unwrap_or(0);
    let mode = shape["autoVacuum"].as_u64().unwrap_or(0);
    if reclaimable < GIVE_BACK { return Vec::new(); }
    if mode == 2 {
        return vec![check("database.compaction", "database", "Cleared space is being returned to the disk", "ok",
            format!("{} in use; {} of deleted pages is being given back in the background.", human_size(size), human_size(reclaimable)), None)];
    }
    let free = crate::upkeep::free_bytes(&crate::paths::database());
    let short = free.is_some_and(|free| free < size + 64 * 1024 * 1024);
    // `warn` in both cases: either the file can be compacted (and the owner may
    // do it) or the disk cannot hold the copy yet. `ok` means nothing to do.
    vec![check("database.compaction", "database", "Cleared space can be given back to the disk", "warn",
        if short {
            format!("{} in use and {} of deleted pages is still inside the file, but there is not enough free disk space to compact it. Free some space first.", human_size(size), human_size(reclaimable))
        } else {
            format!("{} in use and {} of deleted pages is still inside the file. Compacting rewrites the file once (about {} at a time) and needs {} free.", human_size(size), human_size(reclaimable), human_duration(crate::upkeep::compaction_seconds(size)), human_size(size + 64 * 1024 * 1024))
        },
        (!short).then(|| json!({"label":"Compact the database","method":"storage.vacuum","params":{"confirm":true}})))]
}

fn human_duration(seconds: u64) -> String {
    if seconds < 90 { format!("{seconds} s") } else { format!("{} min", seconds.div_ceil(60)) }
}

fn human_size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} bytes"),
        _ if bytes < 1024 * 1024 => format!("{} KB", bytes / 1024),
        _ => format!("{} MB", bytes / (1024 * 1024)),
    }
}

/// The hook bridge the shell stages beside the daemon. It carries a coding
/// agent's own hooks to Retinue; nothing here reads its contents.
fn hook_checks() -> Vec<Value> {
    // The installed daemon runs from a private copy, so the shell names the bridge
    // (owner report, 28 October 2026: the old check looked beside that copy).
    let found = crate::outside::hook_bridge_path().is_some();
    vec![check("hooks.bridge", "hooks", "Hook bridge", if found { "ok" } else { "warn" },
        if found { "Installed. Coding agents can report hook events to Retinue.".to_owned() }
        else { format!("Missing: {} is not in Retinue's install folder, so coding agents cannot report hook events. To fix it, install the latest Retinue release again; your bots and conversations are kept.", crate::outside::hook_bridge_name()) }, None)]
}

/// Where the stored values live, for the owner's own eye: the same name
/// `console.status` reports (18 November 2026).
fn secret_store_check() -> Value {
    let (status, detail) = match crate::secrets::store::backend_name() {
        "windows-credential-manager" => ("ok", "Values are in Windows Credential Manager, which only you can open."),
        "secret-service" => ("ok", "Values are in this computer's system keyring, which unlocks with your sign-in."),
        _ => ("ok", "Values are in owner-only files in Retinue's data folder, because no system keyring is running here."),
    };
    check("secrets.store", "safety", "Saved values are kept where only you can read them", status, detail.to_owned(), None)
}

/// The Remote gateway, only when the owner has it on.
fn remote_checks(st: &AppState) -> Vec<Value> {
    let status = st.remote.status_value(st);
    if status["enabled"] != true { return Vec::new(); }
    let method = status["method"].as_str().unwrap_or("tailscale");
    let port = status["port"].as_u64().unwrap_or(0);
    let devices = status["deviceCount"].as_u64().unwrap_or(0);
    let error = status["error"].as_str().map(str::trim).filter(|error| !error.is_empty());
    let (state, detail) = match error {
        Some(error) => ("fail", format!("Remote is on over {method}, port {port}, for {devices} paired device(s), but it reported: {}.", one_line(error, 160))),
        None => ("ok", format!("Remote is on over {method}, port {port}, for {devices} paired device(s).")),
    };
    vec![check("remote.gateway", "remote", "The Remote gateway is running", state, detail, None)]
}

/// The on-device speech model, only when one is installed. The shell keeps it in
/// the app's local folder, or in the shared location it falls back to when that
/// path is not ASCII. On Unix the app-local folder is under `XDG_DATA_HOME`
/// (Tauri's own rule), with `~/.local/share` as the fallback.
fn speech_checks() -> Vec<Value> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join(APP_LOCAL_FOLDER).join("speech-models"));
    }
    if let Ok(program_data) = std::env::var("PROGRAMDATA") {
        roots.push(PathBuf::from(program_data).join("Retinue").join("speech-models"));
    }
    if !cfg!(windows) {
        if let Some(data) = std::env::var("XDG_DATA_HOME").ok().map(PathBuf::from).filter(|path| !path.as_os_str().is_empty()) {
            roots.push(data.join(APP_LOCAL_FOLDER).join("speech-models"));
        } else if let Some(home) = std::env::var("HOME").ok().map(PathBuf::from).filter(|path| !path.as_os_str().is_empty()) {
            roots.push(home.join(".local").join("share").join(APP_LOCAL_FOLDER).join("speech-models"));
        }
        // The speech crate's own default for a caller with no desktop shell:
        // `<XDG_DATA_HOME>/retinue/speech-models` or `~/.local/share/retinue/…`.
        if let Some(data) = std::env::var("XDG_DATA_HOME").ok().map(PathBuf::from).filter(|path| !path.as_os_str().is_empty()) {
            roots.push(data.join("retinue").join("speech-models"));
        } else if let Some(home) = std::env::var("HOME").ok().map(PathBuf::from).filter(|path| !path.as_os_str().is_empty()) {
            roots.push(home.join(".local").join("share").join("retinue").join("speech-models"));
        }
    }
    for root in roots {
        if !root.is_dir() { continue; }
        let folders = std::fs::read_dir(&root).map(|entries| entries.flatten().filter(|entry| entry.path().is_dir()).count()).unwrap_or(0);
        if folders == 0 { continue; }
        return vec![check("speech.model", "speech", "The on-device speech model is installed", "ok",
            format!("{folders} on-device speech model folder(s) are installed for dictation."), None)];
    }
    Vec::new()
}

/// `doctor.run`: every check, newest reading first, and a timestamp the UI shows.
pub async fn run(st: &AppState) -> Result<Value, DispatchError> {
    let mut checks = Vec::new();
    {
        let runtimes = st.runtimes.read().await.clone();
        checks.extend(runtime_checks(&runtimes));
    }
    checks.extend(database_checks(st));
    checks.extend(storage_checks(st));
    checks.extend(hook_checks());
    checks.extend(remote_checks(st));
    checks.extend(speech_checks());
    checks.push(secret_store_check());
    // Wave 2: who can read Retinue's own data folder.
    checks.extend(crate::sandbox::doctor_checks(st));
    if checks.is_empty() {
        return Err(derr("conflict", "There is nothing to check yet.", StatusCode::CONFLICT));
    }
    Ok(json!({"checkedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),"checks":checks}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_executable_fails_with_a_rescan_fix() {
        let runtimes = vec![json!({
            "id": "rt_missing", "provider": "claude", "displayName": "Claude Code",
            "protocolFamily": "claude_stream", "executablePath": "C:/definitely/not/here/claude.exe",
            "version": "1.2.3", "authState": "authenticated", "status": "offline"
        })];
        let checks = runtime_checks(&runtimes);
        let installed = checks.iter().find(|row| row["id"] == "runtime.rt_missing.installed").expect("an installed check");
        assert_eq!(installed["status"], "fail");
        assert_eq!(installed["area"], "runtime");
        assert_eq!(installed["fix"]["method"], "runtime.refresh");
        assert_eq!(installed["fix"]["params"], json!({}));
        // A runtime that is installed here keeps the rescan out of its row.
        let here = json!({"id":"rt_here","provider":"codex","displayName":"Codex","protocolFamily":"codex_app_server","executablePath":std::env::current_exe().unwrap().to_string_lossy(),"version":"0.1","authState":"authenticated","status":"online"});
        let checks = runtime_checks(&[here]);
        assert_eq!(checks.iter().find(|row| row["id"] == "runtime.rt_here.installed").unwrap()["status"], "ok");
        assert!(checks.iter().find(|row| row["id"] == "runtime.rt_here.installed").unwrap()["fix"].is_null());
    }

    #[tokio::test]
    async fn doctor_run_returns_the_documented_shape_and_names_no_secret() {
        let (st, _) = crate::phase2a_tests::state();
        let result = run(&st).await.unwrap();
        assert!(result["checkedAt"].as_str().is_some_and(|stamp| stamp.contains('T')));
        let checks = result["checks"].as_array().expect("checks");
        assert!(!checks.is_empty());
        for row in checks {
            let area = row["area"].as_str().unwrap();
            assert!(["runtime", "database", "hooks", "remote", "speech", "safety"].contains(&area), "{area}");
            assert!(["ok", "warn", "fail"].contains(&row["status"].as_str().unwrap()), "{row}");
            assert!(row["id"].as_str().is_some_and(|id| !id.is_empty()));
            assert!(row["label"].as_str().is_some_and(|label| !label.is_empty()));
            assert!(row["detail"].as_str().is_some());
            let fix = &row["fix"];
            if !fix.is_null() {
                // Every fix points at an RPC that already exists. The database row
                // adds the one owner-started compaction (20 November 2026).
                assert!(["runtime.refresh", "runtime.auth.clear", "storage.vacuum"].contains(&fix["method"].as_str().unwrap()), "{fix}");
                assert!(fix["label"].as_str().is_some_and(|label| !label.is_empty()));
            }
            let detail = row["detail"].as_str().unwrap();
            for secret in ["token", "Bearer ", "password", "api_key"] {
                assert!(!detail.to_lowercase().contains(&secret.to_lowercase()), "{detail}");
            }
        }
        assert!(checks.iter().any(|row| row["area"] == "database"));
    }

    #[test]
    fn a_newer_codex_is_a_warning_not_a_refusal() {
        // A CLI ahead of the pin (Phase 5, section 4) still runs: the Doctor
        // says so in one warning sentence and nothing refuses the agent.
        let exe = std::env::current_exe().unwrap().to_string_lossy().to_string();
        let row = json!({
            "id": "rt_codex", "provider": "codex", "displayName": "Codex",
            "protocolFamily": "codex_app_server", "executablePath": exe,
            "version": "0.170.2", "authState": "authenticated", "status": "online",
            "protocol": {"pinned": "0.165.0", "installed": "0.170.2", "match": false}
        });
        let checks = runtime_checks(&[row]);
        let schema = checks.iter().find(|row| row["id"] == "runtime.rt_codex.protocolSchema").expect("a schema row");
        assert_eq!(schema["status"], "warn");
        assert_eq!(schema["detail"], "Codex 0.170.2 is newer than the version Retinue was checked against (0.165.0).");
        // Not a refusal: no row fails, and the protocol check itself still passes.
        assert!(checks.iter().all(|row| row["status"] != "fail"), "{checks:?}");
        assert_eq!(checks.iter().find(|row| row["id"] == "runtime.rt_codex.protocol").unwrap()["status"], "ok");
        assert!(schema["fix"].is_null(), "nothing needs fixing; the agent runs");

        // A matching pin adds no row at all.
        let matching = json!({
            "id": "rt_codex", "provider": "codex", "displayName": "Codex",
            "protocolFamily": "codex_app_server", "executablePath": std::env::current_exe().unwrap().to_string_lossy(),
            "version": "0.165.0", "authState": "authenticated", "status": "online",
            "protocol": {"pinned": "0.165.0", "installed": "0.165.0", "match": true}
        });
        assert!(runtime_checks(&[matching]).iter().all(|row| row["id"] != "runtime.rt_codex.protocolSchema"));
        // An older CLI says so without the "newer" wording, and a row with no
        // version to compare stays quiet.
        let older = json!({"id":"x","provider":"codex","displayName":"Codex","protocolFamily":"codex_app_server","executablePath":"","version":"0.9.9","authState":"unknown","status":"offline","protocol":{"pinned":"0.165.0","installed":"0.9.9","match":false}});
        let older_checks = runtime_checks(&[older]);
        assert_eq!(older_checks.iter().find(|row| row["id"] == "runtime.x.protocolSchema").unwrap()["detail"], "Codex 0.9.9 is not the version Retinue was checked against (0.165.0).");
        assert!(version_is_newer("0.170.2", "0.165.0"));
        assert!(!version_is_newer("0.9.9", "0.165.0"));
        assert!(!version_is_newer("0.165.0", "0.165.0"));
    }

    #[test]
    fn an_unknown_sign_in_is_reported_as_unknown_not_as_signed_out() {
        // 21 November 2026: an ACP provider whose sign-in was not answered must
        // say exactly that. Only a real signed-out answer may say "not signed in".
        let row = |state: &str| json!({
            "id": "rt_agy", "provider": "antigravity", "displayName": "Antigravity",
            "protocolFamily": "acp", "executablePath": std::env::current_exe().unwrap().to_string_lossy(),
            "version": "1.5.13", "authState": state, "status": "online"
        });
        let unknown = runtime_checks(&[row("unknown")]);
        let auth = unknown.iter().find(|row| row["id"] == "runtime.rt_agy.auth").expect("a sign-in row");
        assert_eq!(auth["status"], "warn");
        assert_eq!(auth["detail"], "Retinue could not tell whether Antigravity is signed in.");
        assert!(!auth["detail"].as_str().unwrap().to_lowercase().contains("not signed in"), "{}", auth["detail"]);
        let out = runtime_checks(&[row("unauthenticated")]);
        let auth = out.iter().find(|row| row["id"] == "runtime.rt_agy.auth").expect("a sign-in row");
        assert_eq!(auth["detail"], "Antigravity is not signed in.");
    }

    #[test]
    fn every_provider_says_how_its_task_list_is_kept() {
        // Issue #15 (8 December 2026, revised 13 December): one line per provider,
        // in the Doctor, naming the real source of the list rather than a tool it
        // may not have.
        let row = |provider: &str, display: &str| json!({
            "id": "rt_plan", "provider": provider, "displayName": display,
            "protocolFamily": "acp", "executablePath": std::env::current_exe().unwrap().to_string_lossy(),
            "version": "1.0.0", "authState": "authenticated", "status": "online"
        });
        for (provider, display, detail) in [
            ("claude", "Claude Code", "Claude Code's `TodoWrite` list appears under the conversation."),
            ("codex", "Codex", "Codex's plan updates appear under the conversation."),
            ("opencode", "OpenCode", "OpenCode's plan update or `todowrite` list appears under the conversation."),
            ("antigravity", "Antigravity", "Antigravity's own `update_steps` checklist becomes the list when it sends one; Retinue's `update_todos` is always there."),
            ("grok", "Grok Build", "Retinue's `update_todos` tool keeps the list; no list of its own is confirmed."),
        ] {
            let checks = runtime_checks(&[row(provider, display)]);
            let plan = checks.iter().find(|row| row["id"] == "runtime.rt_plan.plan").unwrap_or_else(|| panic!("{provider} has a task-list row"));
            assert_eq!(plan["status"], "ok", "{provider}");
            assert_eq!(plan["label"], format!("{display} keeps a task list"));
            assert_eq!(plan["detail"], detail, "{provider}");
            assert!(plan["fix"].is_null(), "nothing to fix: the list is available");
        }
    }

    #[test]
    fn a_turned_off_coding_agent_is_not_a_failure() {
        // Owner report, 15 November 2026: an off optional CLI still reported a
        // protocol failure. An off row is one quiet line and nothing else,
        // whatever probe failure an older build left on it.
        let row = json!({
            "id": "rt_agy", "provider": "antigravity", "displayName": "Antigravity",
            "protocolFamily": "acp", "executablePath": "C:/tools/agy.exe",
            "version": "1.2.3", "authState": "unknown", "status": "disabled",
            "enabled": false, "disabled": true,
            "probeStep": "Protocol check", "probeError": "The CLI does not advertise the required protocol."
        });
        let checks = runtime_checks(&[row]);
        assert_eq!(checks.len(), 1, "{checks:?}");
        assert_eq!(checks[0]["id"], "runtime.rt_agy.enabled");
        assert_eq!(checks[0]["status"], "ok");
        assert_eq!(checks[0]["detail"], "Antigravity is turned off in Settings. Turn it back on to use it.");
        assert!(checks[0]["fix"].is_null());
        // A stale failure on a row stamped only by its status is skipped too.
        let stale = json!({"id":"rt_grok","provider":"grok","displayName":"Grok Build","executablePath":"C:/tools/grok.exe","status":"disabled","probeStep":"Protocol check","probeError":"The CLI does not advertise the required protocol."});
        assert!(runtime_checks(&[stale]).iter().all(|row| row["status"] == "ok"));
        // A row that is on keeps its real checks.
        let on = json!({"id":"rt_agy","provider":"antigravity","displayName":"Antigravity","executablePath":"C:/tools/agy.exe","version":"1.2.3","authState":"authenticated","status":"online","enabled":true});
        assert!(runtime_checks(&[on]).iter().any(|row| row["id"] == "runtime.rt_agy.protocol"));
    }

    #[test]
    fn the_full_check_row_reports_its_marker_and_never_offers_a_repair() {
        // 21 November 2026: the whole-file check runs after the ready line, so
        // its marker is what the Doctor reports. No marker yet is a warning, a
        // pass carries the time and size, and a failure is a fail with no fix:
        // nothing is repaired or deleted from here.
        let none = integrity_row(None);
        assert_eq!(none["status"], "warn");
        assert!(none["fix"].is_null());
        let passed = integrity_row(Some(&json!({"checkedAt":"2026-11-21T09:05:00.000Z","result":"ok","detail":null,"sizeBytes":1080549376,"pageCount":263806})));
        assert_eq!(passed["status"], "ok");
        assert_eq!(passed["detail"], "The full check passed on 21 November at 09:05 UTC, over 1030 MB.");
        assert!(passed["fix"].is_null());
        let failed = integrity_row(Some(&json!({"checkedAt":"2026-11-21T09:05:00.000Z","result":"failed","detail":"*** in database main ***\nPage 1234: 2nd reference to page 99","sizeBytes":1080549376,"pageCount":263806})));
        assert_eq!(failed["status"], "fail");
        assert!(failed["detail"].as_str().unwrap().contains("Page 1234: 2nd reference to page 99"));
        assert!(!failed["detail"].as_str().unwrap().contains('\n'), "one line");
        assert!(failed["fix"].is_null(), "nothing is repaired from the Doctor");
        assert!(failed["detail"].as_str().unwrap().contains("next start checks again"));
    }

    #[test]
    fn database_and_hook_rows_are_one_line_and_actionable() {
        // The installed app sets RETINUE_HOOK_BRIDGE to its own bridge, which this
        // test then found where a test binary has none (lessons.md, 2026-11-13).
        let _env = crate::test_env::TestEnv::new("doctor");
        assert_eq!(human_size(900), "900 bytes");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5 MB");
        assert_eq!(one_line("a\n b  c", 20), "a b c");
        let hooks = hook_checks();
        assert_eq!(hooks.len(), 1);
        assert_eq!(hooks[0]["status"], "warn", "a test binary has no hook bridge beside it");
    }
}
