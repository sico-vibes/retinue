//! FIX31: back up and restore bots, memory, skills, automations and settings.
//!
//! A backup is one `.retinue-backup.json` document: an envelope
//! (`format`/`version`/`createdAt`/`app`) around a canonical `contents` object
//! and a SHA-256 checksum over `serde_json::to_vec(&contents)`. `serde_json`
//! maps are sorted in this build (no `preserve_order`), so that serialisation
//! is canonical and the checksum is stable across a save/load round trip.
//!
//! What is deliberately left out: projects (restored bots land Unassigned),
//! conversations, and every sign-in, token or cloud-dictation consent value.
//! The settings allowlist below is the only way a setting can travel.
//!
//! `backup.preview` validates the document, maps each bot's provider to a local
//! runtime and holds the parsed document for `backup.import`. Import applies
//! the user's rename/replace/skip choices, resolves memory scopes, stages any
//! skills on disk and restores everything else in one database transaction.

use crate::{agent_error, computer, derr, AppState, DispatchError};
use axum::http::StatusCode;
use base64::Engine as _;
use serde_json::{json, Map, Value};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Mutex as StdMutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// The document's `format` marker.
pub const FORMAT: &str = "retinue.backup";
/// The newest document version this build writes and reads.
pub const VERSION: u64 = 1;
/// How long a preview stays importable.
const PREVIEW_TTL: Duration = Duration::from_secs(600);
/// At most this many previews are held at once.
const PREVIEW_LIMIT: usize = 2;
/// Largest single skill file a backup may carry.
const MAX_SKILL_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// Largest total skill payload a backup may carry.
const MAX_SKILL_TOTAL_BYTES: u64 = 50 * 1024 * 1024;

/// The exact settings keys a backup may carry. `experimental.*` boolean flags
/// are allowed in addition to this list (see `exportable_setting`).
const SETTING_ALLOWLIST: [&str; 54] = [
    "appearance.style",
    "appearance.accent",
    "appearance.density",
    "appearance.corners",
    "appearance.layout",
    "appearance.themes",
    "appearance.themePack",
    "appearance.motion",
    // 15 December 2026: the thinking loader style and the loaders "Random each
    // prompt" draws from. A look preference like motion, so it travels; an
    // imported pool naming a retired loader is cleaned by `validate_setting`.
    "appearance.thinkingLoaders",
    "appearance.thinkingLoaderPool",
    "appearance.iconPack",
    "appearance.iconPackNav",
    "appearance.iconColor",
    "appearance.headingFont",
    "appearance.font",
    "appearance.monoFont",
    "appearance.theme",
    "appearance.textSize",
    "companion.focusMode",
    "companion.soundsEnabled",
    "companion.soundVolume",
    "companion.openAtStartup",
    "companion.hotkey",
    "companion.chatSize",
    "companion.startPosition",
    "companion.pinnedBlobs",
    "notifications.enabled",
    "permissions.default_mode",
    "profile.name",
    "profile.about",
    "speech.enabled",
    "speech.engine",
    "speech.model",
    "memory.sharedAgentWrites",
    "retry.maxWaitSecs",
    "questions.expirySecs",
    "automations.maxConcurrent",
    "delegation.paused",
    "task.concurrency.max",
    "task.globalPaused",
    "claude.enableWorkflows",
    "conversations.autoTitle",
    "skills.enabled",
    // Shortcuts are appearance preferences and travel like the rest.
    "composer.sendShortcut",
    "shortcuts.bindings",
    // 17 November 2026: how a turn's prompt is ordered. Desktop only, but it is an
    // owner preference and travels in a backup like the rest.
    "prompts.contextFirst",
    // 21 November 2026: whether the composer offers a follow-up suggestion. The
    // suggestions themselves are memory only and never travel.
    "chat.followUpSuggestions",
    // 28 November 2026: whether the window shows the model's thinking. It is a
    // reading preference and travels; the thinking itself stays in `messages`.
    "chat.showThinking",
    // 3 December 2026: the standing to-do instruction every bot is given. An
    // owner preference; the lists themselves are conversation data and never travel.
    "agents.todoInstruction",
    // 10 December 2026: which models the owner switched off, per provider. A
    // preference only: a hidden model still runs, so a restore changes no turn.
    "models.hidden",
    // 14 December 2026: the two housekeeping rules. A restore brings back the
    // owner's own window and age choices; the conversations themselves are
    // never in a backup.
    "queue.staleDiscard.enabled",
    "queue.staleDiscard.afterHours",
    "settled.autoDelete.enabled",
    "settled.autoDelete.afterHours",
];

/// Previews awaiting `backup.import`. At most `PREVIEW_LIMIT`, each ten
/// minutes; the oldest is dropped first.
#[derive(Default)]
pub struct BackupPreviews {
    entries: StdMutex<Vec<PreviewEntry>>,
}

struct PreviewEntry {
    id: String,
    expires: Instant,
    document: Value,
}

impl BackupPreviews {
    fn prune(entries: &mut Vec<PreviewEntry>) {
        entries.retain(|entry| Instant::now() < entry.expires);
    }
    /// Stores a parsed document and returns its one-use id.
    pub fn store(&self, document: Value) -> String {
        let id = Uuid::new_v4().to_string();
        if let Ok(mut entries) = self.entries.lock() {
            Self::prune(&mut entries);
            while entries.len() >= PREVIEW_LIMIT && !entries.is_empty() {
                let oldest = entries
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, entry)| entry.expires)
                    .map(|(index, _)| index)
                    .unwrap_or(0);
                entries.remove(oldest);
            }
            entries.push(PreviewEntry { id: id.clone(), expires: Instant::now() + PREVIEW_TTL, document });
        }
        id
    }
    /// Removes and returns the document for an id, honouring the TTL. `None`
    /// for an unknown or expired id: the caller returns `not_found`.
    pub fn take(&self, id: &str) -> Option<Value> {
        let mut entries = self.entries.lock().ok()?;
        Self::prune(&mut entries);
        let index = entries.iter().position(|entry| entry.id == id)?;
        Some(entries.remove(index).document)
    }
    /// Test-only: push every stored preview past its TTL.
    #[cfg(test)]
    pub fn expire_all(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            let now = Instant::now();
            for entry in entries.iter_mut() {
                entry.expires = now;
            }
        }
    }
}

fn internal(message: &str) -> DispatchError {
    derr("internal", message, StatusCode::INTERNAL_SERVER_ERROR)
}

/// Whether a settings key may be exported. A forbidden key is always refused;
/// `experimental.*` is allowed only as a boolean; everything else must be on
/// the explicit allowlist. The tests read the same rule through the hook below,
/// so a machine capability cannot be exported by accident.
#[cfg(test)]
pub(crate) fn exportable_setting_for_test(key: &str, value: &Value) -> bool {
    exportable_setting(key, value)
}

fn exportable_setting(key: &str, value: &Value) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("exec_gate.")
        || lower.starts_with("internal.")
        || lower.starts_with("migration.")
        || lower.starts_with("remote.")
        // A machine's id and name are its own, and a restore must not make two machines one.
        || lower.starts_with("machine.")
        // Consent to read the coding agents' sign-ins never travels: the owner
        // gives it again on the new machine.
        || lower.starts_with("usage.")
        // Telemetry is an egress, so a restored backup must not turn it on.
        // The install id is not a setting and never travels anyway.
        || lower.starts_with("telemetry.")
        // Which coding agents are switched off belongs to this machine's installs.
        || lower.starts_with("runtimes.")
        // Phase C: the owner's own computer is this machine's, switched on here and
        // approved here; a restored install turns it on again itself. The deny-list
        // names apps this machine has.
        || lower == "experimental.ownercomputer"
        || lower.starts_with("ownercomputer.")
        || lower.starts_with("speech.cloud.consent")
        || lower == "companion.positions"
        // 3 December 2026: auto-merge names this machine's repositories by path, so
        // the owner turns it on again on another machine.
        || lower == "proposal.automerge"
        // A machine's folder path is the owner's own machine, so it is set again on another one.
        || lower == "projects.folder"
        // 17 November 2026: the switch that lets this machine's owner accept projects from their own
        // paired devices, and the folder they may use, belong to this machine alone.
        || lower.starts_with("projects.devices.")
    {
        return false;
    }
    // `hotkey` is allowed by name even though it contains "key".
    if lower != "companion.hotkey" && ["token", "secret", "password", "auth", "cookie", "key"].iter().any(|needle| lower.contains(needle)) {
        return false;
    }
    if key.starts_with("experimental.") {
        return value.is_boolean();
    }
    SETTING_ALLOWLIST.contains(&key)
}

fn base64_encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

fn memory_has_secret(record: &Value) -> bool {
    retinue_security::contains_secret_marker(record["title"].as_str().unwrap_or(""))
        || retinue_security::contains_secret_marker(record["body"].as_str().unwrap_or(""))
}

/// The first usable installed runtime for a provider: one whose status is not
/// `error`. `None` means the provider cannot be restored on this machine.
pub(crate) fn first_runtime_for(runtimes: &[Value], provider: &str) -> Option<String> {
    runtimes
        .iter()
        .find(|runtime| runtime["provider"].as_str() == Some(provider) && runtime["status"].as_str() != Some("error"))
        .and_then(|runtime| runtime["id"].as_str())
        .map(str::to_owned)
}

/// The runtime a restored bot binds to. A live row comes first. For a provider
/// Retinue removed on 3 December 2026 the only row left is the retired one,
/// hidden from `st.runtimes`, so the restore binds the bot to it and the bot is
/// listed as unavailable with the plain reason instead of being skipped as if
/// the provider were merely not installed. An unknown provider keeps the old
/// behaviour: it is skipped.
pub(crate) fn restore_runtime_for(runtimes: &[Value], saved: &[Value], provider: &str) -> Option<String> {
    first_runtime_for(runtimes, provider).or_else(|| {
        if !crate::retired::is_removed(provider) {
            return None;
        }
        saved
            .iter()
            .find(|runtime| runtime["provider"].as_str() == Some(provider) && runtime["status"].as_str() != Some("error"))
            .and_then(|runtime| runtime["id"].as_str())
            .map(str::to_owned)
    })
}

// ---------------------------------------------------------------------------
// Export

/// One agent read, stripped to what a backup carries: no id, no runtime id, no
/// project, no custom arguments, and environment values dropped to their keys.
pub(crate) fn export_bot(agent: &Value, runtimes: &[Value]) -> Value {
    let runtime_id = agent["runtimeId"].as_str().unwrap_or("");
    let runtime = runtimes.iter().find(|runtime| runtime["id"].as_str() == Some(runtime_id));
    let env_keys = agent["customEnv"]
        .as_object()
        .map(|object| object.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    // Phase 5: the variable names a bot points at secrets with, never the secret names or values.
    let env_ref_keys = agent["envRefs"].as_object().map(|object| object.keys().cloned().collect::<Vec<_>>()).unwrap_or_default();
    json!({
        "exportId": agent["id"],
        "provider": runtime.and_then(|runtime| runtime["provider"].as_str()).unwrap_or(""),
        "runtimeHint": runtime.and_then(|runtime| runtime["version"].as_str()).map(|version| json!(version)).unwrap_or(Value::Null),
        "name": agent["name"],
        "description": agent["description"],
        "instructions": agent["instructions"],
        "personality": agent["personality"],
        "color": agent["color"],
        "outfit": agent["outfit"],
        "look": agent["look"],
        "role": agent["role"],
        "model": agent["model"],
        "thinking": agent["thinking"],
        "serviceTier": agent["serviceTier"],
        "approvalMode": agent["approvalMode"],
        "notificationLevel": agent["notificationLevel"],
        "computerWorkplace": agent["computerWorkplace"],
        "replyIcons": agent["replyIcons"],
        "leader": agent["leader"],
        "hidden": agent["hidden"],
        "maxConcurrency": agent["maxConcurrency"],
        "customEnvKeys": env_keys,
        "envRefKeys": env_ref_keys,
    })
}

/// One memory record. Bot-scope notes name the bot; project-scope notes carry
/// the project name so another machine can match it.
fn export_memory(record: &Value, projects: &[Value]) -> Value {
    let mut out = json!({
        "id": record["id"],
        "scope": record["scope"],
        "kind": record["kind"],
        "title": record["title"],
        "body": record["body"],
        "tags": record["tags"],
        "importance": record["importance"],
        "pinned": record["pinned"],
        "origin": record["origin"],
        "reviewed": record["reviewed"],
        "createdAt": record["createdAt"],
        "updatedAt": record["updatedAt"],
    });
    match record["scope"].as_str() {
        Some("blob") => out["scopeId"] = record["scopeId"].clone(),
        Some("project") => {
            let id = record["scopeId"].as_str().unwrap_or("");
            let name = projects.iter().find(|project| project["id"].as_str() == Some(id)).and_then(|project| project["name"].as_str());
            out["projectId"] = record["scopeId"].clone();
            out["projectName"] = name.map(|name| json!(name)).unwrap_or(Value::Null);
        }
        _ => {}
    }
    out
}

fn export_automations(db: &retinue_storage::Storage) -> Result<Vec<Value>, DispatchError> {
    let automations = db.automation_list(None).map_err(agent_error)?;
    Ok(automations
        .iter()
        .map(|automation| {
            // Deliberately no `webhook` block: a restored automation's webhook is
            // off, and the signing secret never leaves the credential store
            // (Phase 5, section 8).
            json!({
                "agentId": automation["agentId"],
                "name": automation["name"],
                "prompt": automation["prompt"],
                "schedule": automation["schedule"],
                "sessionMode": automation["sessionMode"],
                "approvalMode": automation["approvalMode"],
                "maxRuntimeSecs": automation["maxRuntimeSecs"],
                // Never `checkCommand`: a file must not bring a command that runs unattended.
                "endsAt": automation["endsAt"],
            })
        })
        .collect())
}

fn export_settings(db: &retinue_storage::Storage) -> Result<Value, DispatchError> {
    let settings = db.settings().map_err(internal_agent_error)?;
    let mut out = Map::new();
    if let Some(object) = settings.as_object() {
        let mut keys = object.keys().collect::<Vec<_>>();
        keys.sort();
        for key in keys {
            if exportable_setting(key, &object[key]) {
                out.insert(key.clone(), object[key].clone());
            }
        }
    }
    Ok(Value::Object(out))
}

fn export_skills(st: &AppState, db: &retinue_storage::Storage) -> Result<Vec<Value>, DispatchError> {
    let rows = db.skills_list().map_err(agent_error)?;
    let mut total = 0u64;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let name = row["name"].as_str().unwrap_or("").to_owned();
        let files = crate::skills::read_files(st, &name).map_err(|message| internal(&message))?;
        let mut items = Vec::with_capacity(files.len());
        for (path, bytes) in files {
            let size = bytes.len() as u64;
            if size > MAX_SKILL_FILE_BYTES {
                return Err(derr("invalid_argument", &format!("The skill \"{name}\" has a file larger than 5 MB, so it cannot be exported."), StatusCode::BAD_REQUEST));
            }
            total += size;
            if total > MAX_SKILL_TOTAL_BYTES {
                return Err(derr("invalid_argument", "The skills are larger than 50 MB in total, so they cannot be exported.", StatusCode::BAD_REQUEST));
            }
            items.push(json!({"path": path, "sha256": retinue_adapter_acp::sha256_hex(&bytes), "base64": base64_encode(&bytes)}));
        }
        out.push(json!({"name": name, "description": row["description"], "files": items}));
    }
    Ok(out)
}

fn build_document(contents: Value) -> Result<Value, DispatchError> {
    let canonical = serde_json::to_vec(&contents).map_err(|_| internal("The backup could not be serialised."))?;
    Ok(json!({
        "format": FORMAT,
        "version": VERSION,
        "createdAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "app": {"version": env!("CARGO_PKG_VERSION")},
        "contents": contents,
        "checksum": {"alg": "sha256", "value": retinue_adapter_acp::sha256_hex(&canonical)},
    }))
}

/// Wave 13 bot templates: `include.agentIds` limits an export to those bots.
/// A template carries the bots, their own approved (reviewed) notes, their
/// schedules (restored disabled, like any backup) and the shared skills they
/// may use; never project notes, unreviewed notes or settings. `None` exports
/// everything.
fn template_agents(include: Option<&Value>) -> Result<Option<Vec<String>>, DispatchError> {
    let Some(ids) = include.and_then(|include| include.get("agentIds")).filter(|ids| !ids.is_null()) else { return Ok(None) };
    let ids = ids.as_array().filter(|ids| !ids.is_empty() && ids.len() <= 50 && ids.iter().all(|id| id.as_str().is_some_and(|id| !id.is_empty())))
        .ok_or_else(|| derr("invalid_argument", "agentIds must list the bots to share.", StatusCode::BAD_REQUEST))?;
    Ok(Some(ids.iter().filter_map(Value::as_str).map(str::to_owned).collect()))
}

async fn export(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let include = p.get("include");
    let only = template_agents(include)?;
    let picked = |id: &Value| only.as_ref().is_none_or(|ids| id.as_str().is_some_and(|id| ids.iter().any(|wanted| wanted == id)));
    let wants = |name: &str| include.and_then(|include| include.get(name)).and_then(Value::as_bool).unwrap_or(true);
    let runtimes = st.runtimes.read().await.clone();
    // One moment (reliability audit, item 9). Every section is read through one
    // copy of the database, taken with SQLite's backup API, so a bot that a turn
    // deletes or renames during the export cannot leave its notes and schedules
    // in a document that still passes its own checksum, and no section can be
    // read half-written. An in-memory database has one connection and no file,
    // so it is read directly; it cannot be written by another process either.
    let snapshot = st.db.consistent_snapshot().map_err(agent_error)?;
    let db = snapshot.as_ref().map(|snapshot| snapshot.db()).unwrap_or(&st.db);
    let agents = db
        .agent_list(false, None)
        .map_err(agent_error)?
        .into_iter()
        .filter(|agent| agent["parentAgentId"].is_null())
        .filter(|agent| picked(&agent["id"]))
        .map(|mut agent| -> Result<Value, DispatchError> {
            // The variable names a bot points at secrets with, never a name or a
            // value. Read from the same copy as every other section, and a failed
            // read fails the export rather than dropping the names silently.
            if let Some(id) = agent["id"].as_str().map(str::to_owned) {
                agent["envRefs"] = json!(db.env_refs_get(&id).map_err(agent_error)?);
            }
            Ok(agent)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(ids) = &only {
        if agents.len() != ids.len() { return Err(derr("not_found", "One of those bots no longer exists.", StatusCode::NOT_FOUND)); }
    }
    let bots = agents.iter().map(|agent| export_bot(agent, &runtimes)).collect::<Vec<_>>();
    let projects = db.project_list().map_err(agent_error)?;
    let memory = if wants("memory") {
        db
            .memory_all_live()
            .map_err(agent_error)?
            .iter()
            .filter(|record| !memory_has_secret(record))
            .filter(|record| only.is_none() || (record["scope"] == "blob" && picked(&record["scopeId"]) && record["reviewed"] == true))
            .map(|record| export_memory(record, &projects))
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let skills = if !wants("skills") { Vec::new() } else if let Some(ids) = &only {
        // A shared skill travels when it is on and at least one shared bot may use it.
        let usable = db.skills_list().map_err(agent_error)?.into_iter()
            .filter(|row| row["enabled"] != false && ids.iter().any(|id| !row["disabledFor"].as_array().is_some_and(|off| off.iter().any(|agent| agent == id.as_str()))))
            .filter_map(|row| row["name"].as_str().map(str::to_owned)).collect::<HashSet<_>>();
        export_skills(st, db)?.into_iter().filter(|skill| skill["name"].as_str().is_some_and(|name| usable.contains(name))).collect()
    } else { export_skills(st, db)? };
    let automations = if wants("automations") { export_automations(db)?.into_iter().filter(|automation| picked(&automation["agentId"])).collect() } else { Vec::new() };
    let settings = if wants("settings") && only.is_none() { export_settings(db)? } else { json!({}) };
    let stats = json!({
        "bots": bots.len(),
        "memory": memory.len(),
        "skills": skills.len(),
        "automations": automations.len(),
        "settings": settings.as_object().map(|object| object.len()).unwrap_or(0),
    });
    let contents = json!({
        "bots": bots,
        "memory": memory,
        "skills": skills,
        "automations": automations,
        // Phase 5: custom model names hold no secret, so a backup carries them.
        // Reliability audit, item 9: a failed read fails the export. Writing an
        // empty section and reporting success is how a restore loses names.
        "customModels": db.custom_model_all().map_err(agent_error)?,
        "settings": settings,
    });
    let mut document = build_document(contents)?;
    // Outside the checksum: only a hint for the importer's wording.
    if only.is_some() { document["kind"] = json!("template"); }
    Ok(json!({"document": document, "stats": stats}))
}

// ---------------------------------------------------------------------------
// Document validation

/// Validates the envelope and checksum and returns the contents. A newer
/// version is `unsupported`; a damaged or edited file is `invalid_argument`.
fn check_document(document: &Value) -> Result<Value, DispatchError> {
    if document["format"].as_str() != Some(FORMAT) {
        return Err(derr("invalid_argument", "This is not a Retinue backup file.", StatusCode::BAD_REQUEST));
    }
    let Some(version) = document["version"].as_u64() else {
        return Err(derr("invalid_argument", "The backup file has no version.", StatusCode::BAD_REQUEST));
    };
    if version > VERSION {
        return Err(derr("unsupported", "This backup was made by a newer version of Retinue.", StatusCode::BAD_REQUEST));
    }
    let contents = document.get("contents").cloned().ok_or_else(|| derr("invalid_argument", "The backup file has no contents.", StatusCode::BAD_REQUEST))?;
    let expected = document["checksum"]["value"].as_str().unwrap_or("");
    let canonical = serde_json::to_vec(&contents).map_err(|_| internal("The backup could not be read."))?;
    if expected.is_empty() || retinue_adapter_acp::sha256_hex(&canonical) != expected {
        return Err(derr("invalid_argument", "The backup file is damaged or was edited.", StatusCode::BAD_REQUEST));
    }
    if !contents.is_object() {
        return Err(derr("invalid_argument", "The backup file has no contents.", StatusCode::BAD_REQUEST));
    }
    Ok(contents)
}

// ---------------------------------------------------------------------------
// Preview

/// The pool's `content_sha256` for an incoming skill, computed the same way as
/// `skills::files_sha256`, so a same-name skill can be compared to the pool.
fn document_skill_sha256(skill: &Value) -> String {
    let empty = Vec::new();
    let mut files = Vec::new();
    for item in skill["files"].as_array().unwrap_or(&empty) {
        let path = item["path"].as_str().unwrap_or("").to_owned();
        let bytes = item["base64"].as_str().and_then(base64_decode).unwrap_or_default();
        files.push((path, bytes));
    }
    crate::skills::files_sha256(&files)
}

fn memory_is_identical(existing: &Value, incoming: &Value, scope_id: Option<&str>) -> bool {
    existing["scope"].as_str() == incoming["scope"].as_str()
        && existing["scopeId"].as_str() == scope_id
        && existing["kind"].as_str() == incoming["kind"].as_str()
        && existing["title"].as_str() == incoming["title"].as_str()
        && existing["body"].as_str() == incoming["body"].as_str()
        && serde_json::to_string(&existing["tags"]).is_ok_and(|tags| serde_json::to_string(&incoming["tags"]).is_ok_and(|other| tags == other))
        && existing["importance"].as_i64() == incoming["importance"].as_i64()
        && existing["pinned"].as_bool() == incoming["pinned"].as_bool()
        && existing["origin"].as_str() == incoming["origin"].as_str()
        && existing["reviewed"].as_bool() == incoming["reviewed"].as_bool()
}

/// Resolve an incoming project-scope note to a local project: the same id
/// first, then the same name (case-insensitive).
fn resolve_project(projects: &[Value], incoming: &Value) -> Option<String> {
    if let Some(id) = incoming["projectId"].as_str() {
        if let Some(project) = projects.iter().find(|project| project["id"].as_str() == Some(id)) {
            return project["id"].as_str().map(str::to_owned);
        }
    }
    let name = incoming["projectName"].as_str()?.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    projects
        .iter()
        .find(|project| project["name"].as_str().map(str::to_lowercase) == Some(name.clone()))
        .and_then(|project| project["id"].as_str())
        .map(str::to_owned)
}

async fn preview(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let document = p.get("document").cloned().unwrap_or(Value::Null);
    let contents = check_document(&document)?;
    let runtimes = st.runtimes.read().await.clone();
    let agents = st.db.agent_list(false, None).map_err(agent_error)?.into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect::<Vec<_>>();
    let projects = st.db.project_list().map_err(agent_error)?;
    let settings = st.db.settings().map_err(internal_agent_error).unwrap_or(Value::Null);

    let empty = Vec::new();
    let bots = contents["bots"].as_array().unwrap_or(&empty);
    let memory = contents["memory"].as_array().unwrap_or(&empty);
    let skills = contents["skills"].as_array().unwrap_or(&empty);
    let automations = contents["automations"].as_array().unwrap_or(&empty);
    let incoming_settings = contents["settings"].as_object();

    // Bots: name conflicts and provider warnings.
    let mut bot_conflicts = Vec::new();
    for bot in bots {
        let name = bot["name"].as_str().unwrap_or("").trim();
        if let Some(existing) = agents.iter().find(|agent| agent["name"].as_str().map(str::to_lowercase) == Some(name.to_lowercase())) {
            bot_conflicts.push(json!({"exportId": bot["exportId"], "name": name, "existingAgentId": existing["id"]}));
        }
    }

    // Skills: same-name conflicts and whether the content already matches.
    let existing_skills = st.db.skills_list().map_err(agent_error)?;
    let registered = existing_skills.iter().map(|skill| (skill["name"].as_str().unwrap_or("").to_owned(), skill["contentSha256"].as_str().unwrap_or("").to_owned())).collect::<Vec<_>>();
    let mut skill_conflicts = Vec::new();
    for skill in skills {
        let name = skill["name"].as_str().unwrap_or("");
        if let Some((_, hash)) = registered.iter().find(|(existing, _)| existing == name) {
            let same = *hash == document_skill_sha256(skill);
            skill_conflicts.push(json!({"name": name, "same": same}));
        }
    }

    // Memory: ids that already exist locally, and whether they are identical.
    let mut memory_conflicts = Vec::new();
    for record in memory {
        let Some(id) = record["id"].as_str() else { continue };
        let Ok(existing) = st.db.memory_get(id) else { continue };
        let scope_id: Option<String> = match record["scope"].as_str() {
            Some("blob") => record["scopeId"].as_str().map(str::to_owned),
            Some("project") => resolve_project(&projects, record),
            _ => None,
        };
        memory_conflicts.push(json!({"id": id, "identical": memory_is_identical(&existing, record, scope_id.as_deref())}));
    }

    // Settings: allowlisted keys whose local value differs.
    let mut setting_conflicts = Vec::new();
    if let Some(incoming) = incoming_settings {
        for (key, value) in incoming {
            if !exportable_setting(key, value) {
                continue;
            }
            let current = settings.get(key).cloned().unwrap_or(Value::Null);
            if current != Value::Null && &current != value {
                setting_conflicts.push(json!({"key": key, "current": current, "incoming": value}));
            }
        }
    }

    // Warnings.
    let mut warnings = Vec::new();
    let mut skipped_bots = 0usize;
    let mut providers_without_runtime = Vec::new();
    let mut environment_keys = 0usize;
    for bot in bots {
        let provider = bot["provider"].as_str().unwrap_or("");
        if first_runtime_for(&runtimes, provider).is_none() {
            skipped_bots += 1;
            if !provider.is_empty() && !providers_without_runtime.contains(&provider.to_owned()) {
                providers_without_runtime.push(provider.to_owned());
            }
        }
        environment_keys += bot["customEnvKeys"].as_array().map(Vec::len).unwrap_or(0);
    }
    if skipped_bots > 0 {
        warnings.push(format!("{skipped_bots} bot(s) will be skipped: no installed runtime was found for {}", if providers_without_runtime.is_empty() { "their provider".to_owned() } else { providers_without_runtime.join(", ") }));
    }
    let incoming_leaders = bots.iter().filter(|bot| bot["leader"].as_bool() == Some(true)).count();
    let has_leader = st.db.leader_agent().map_err(agent_error)?.is_some();
    if incoming_leaders > 0 && (has_leader || incoming_leaders > 1) {
        warnings.push("This backup contains a leader, but a leader is already set; the restored bot will not lead.".into());
    }
    if bots.iter().any(|bot| bot["approvalMode"].as_str() == Some("bypass")) {
        warnings.push("A restored bot used bypass approvals; it will be restored as ask.".into());
    }
    if environment_keys > 0 {
        warnings.push(format!("{environment_keys} environment value(s) are dropped (only key names travel in a backup)."));
    }
    let mut project_notes = 0usize;
    for record in memory {
        if record["scope"].as_str() == Some("project") && resolve_project(&projects, record).is_none() {
            project_notes += 1;
        }
    }
    if project_notes > 0 {
        warnings.push(format!("{project_notes} project note(s) will be skipped: no matching local project."));
    }
    let ignored_settings = incoming_settings.map(|incoming| incoming.iter().filter(|(key, value)| !exportable_setting(key, value)).count()).unwrap_or(0);
    if ignored_settings > 0 {
        warnings.push(format!("{ignored_settings} setting(s) are outside the backup allowlist and will be ignored."));
    }

    let preview_id = st.backup_previews.store(document);
    Ok(json!({
        "previewId": preview_id,
        "counts": {"bots": bots.len(), "memory": memory.len(), "skills": skills.len(), "automations": automations.len(), "settings": incoming_settings.map(Map::len).unwrap_or(0)},
        "conflicts": {"bots": bot_conflicts, "skills": skill_conflicts, "memory": memory_conflicts, "settings": setting_conflicts},
        "warnings": warnings,
    }))
}

/// `agent_error` maps a storage error onto a dispatch error; settings failures
/// should read as internal rather than agent failures.
fn internal_agent_error(error: retinue_storage::StorageError) -> DispatchError {
    internal(&error.to_string())
}

// ---------------------------------------------------------------------------
// Import

struct StagedSkill {
    name: String,
    description: String,
    sha256: String,
    file_count: i64,
    total_bytes: i64,
    staging: PathBuf,
}

/// Decode the files of one incoming skill, enforcing the size caps and the path
/// guard. Returns `None` when the skill cannot be restored.
fn decode_skill_files(skill: &Value) -> Option<Vec<(String, Vec<u8>)>> {
    let empty = Vec::new();
    let items = skill["files"].as_array().unwrap_or(&empty);
    let mut files = Vec::with_capacity(items.len());
    let mut total = 0u64;
    for item in items {
        let path = item["path"].as_str()?.to_owned();
        if !crate::skills::safe_relative(&path) {
            return None;
        }
        let bytes = base64_decode(item["base64"].as_str()?)?;
        if item["sha256"].as_str().is_some_and(|expected| expected != retinue_adapter_acp::sha256_hex(&bytes)) {
            return None;
        }
        let size = bytes.len() as u64;
        if size > MAX_SKILL_FILE_BYTES {
            return None;
        }
        total += size;
        if total > MAX_SKILL_TOTAL_BYTES {
            return None;
        }
        files.push((path, bytes));
    }
    if files.is_empty() {
        return None;
    }
    Some(files)
}

async fn import(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let preview_id = p["previewId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "previewId is required", StatusCode::BAD_REQUEST))?;
    let document = st.backup_previews.take(preview_id).ok_or_else(|| derr("not_found", "That preview has expired. Choose the backup file again.", StatusCode::NOT_FOUND))?;
    let contents = check_document(&document)?;

    // Reliability audit, item 10. "Replace" rewrites a bot in place, and the
    // custom model names below are written before the big transaction, so the
    // copy is taken here, before anything changes: the owner's way back from the
    // wrong file or the wrong choice. Its path is answered to the window. A copy
    // that cannot be written stops the import; restoring without a way back is
    // worse than not restoring.
    let pre_import = st.db.pre_import_backup().map_err(agent_error)?;

    let resolutions = p.get("resolutions").cloned().unwrap_or(Value::Null);
    let bot_resolutions = resolutions["bots"].as_object();
    let skill_resolutions = resolutions["skills"].as_object();
    let default_resolution = match resolutions["default"].as_str() {
        Some("skip") => "skip",
        _ => "rename",
    };

    let runtimes = st.runtimes.read().await.clone();
    let saved_runtimes = st.db.runtimes().map_err(agent_error)?;
    let agents = st.db.agent_list(false, None).map_err(agent_error)?.into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect::<Vec<_>>();
    let projects = st.db.project_list().map_err(agent_error)?;
    let empty = Vec::new();
    let bots = contents["bots"].as_array().unwrap_or(&empty);

    // Phase 5: a custom model holds no secret and is just a name, so a restore
    // puts back any the host does not already have (same provider and id).
    for model in contents["customModels"].as_array().unwrap_or(&empty) {
        let (Some(provider), Some(model_id)) = (model["provider"].as_str(), model["modelId"].as_str()) else { continue };
        let already = st.db.custom_model_list(provider).map_err(agent_error)?.iter().any(|row| row["modelId"] == model_id);
        if already { continue; }
        let efforts = model["efforts"].as_array().map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>()).unwrap_or_default();
        let _ = st.db.custom_model_save(None, provider, model_id, model["label"].as_str(), &efforts);
    }

    // Bots.
    let mut plan_bots = Vec::new();
    let mut skipped_bots = 0u64;
    let mut skipped_bot_ids: HashSet<String> = HashSet::new();
    let mut leader_used = st.db.leader_agent().map_err(agent_error)?.is_some();
    for bot in bots {
        let export_id = bot["exportId"].as_str().unwrap_or("").to_owned();
        let provider = bot["provider"].as_str().unwrap_or("");
        let Some(runtime_id) = restore_runtime_for(&runtimes, &saved_runtimes, provider) else {
            skipped_bots += 1;
            skipped_bot_ids.insert(export_id);
            continue;
        };
        let name = bot["name"].as_str().unwrap_or("Bot").trim().to_owned();
        let existing = agents.iter().find(|agent| agent["name"].as_str().map(str::to_lowercase) == Some(name.to_lowercase()));
        let resolution = if existing.is_some() {
            bot_resolutions.and_then(|map| map.get(&export_id)).and_then(Value::as_str).unwrap_or(default_resolution)
        } else {
            "rename"
        };
        if resolution == "skip" {
            skipped_bots += 1;
            skipped_bot_ids.insert(export_id);
            continue;
        }
        let approval = match bot["approvalMode"].as_str() {
            Some("bypass") => json!("ask"),
            Some("auto") => json!("auto"),
            Some("accept_edits") => json!("accept_edits"),
            Some("ask") => json!("ask"),
            _ => Value::Null,
        };
        let leader = bot["leader"].as_bool().unwrap_or(false) && !leader_used;
        if leader {
            leader_used = true;
        }
        let fields = json!({
            "name": name,
            "runtimeId": runtime_id,
            "description": bot["description"].as_str().unwrap_or(""),
            "instructions": bot["instructions"].as_str().unwrap_or(""),
            // An older backup has none, and a malformed one is dropped rather than skipping the bot.
            "personality": crate::presets::personality_value(&bot["personality"]).unwrap_or(Value::Null),
            "color": bot["color"].as_str().unwrap_or("mint"),
            "outfit": bot["outfit"].as_str().unwrap_or("auto"),
            "look": bot["look"],
            "role": bot["role"].as_str().unwrap_or(""),
            "model": bot["model"],
            "thinking": bot["thinking"],
            "serviceTier": bot["serviceTier"],
            "approvalMode": approval,
            "notificationLevel": bot["notificationLevel"],
            // An older backup has none, and anything but true is off.
            "computerWorkplace": bot["computerWorkplace"].as_bool() == Some(true),
            "replyIcons": bot["replyIcons"].as_bool() == Some(true),
            "leader": leader,
            "hidden": bot["hidden"].as_bool().unwrap_or(false),
            "maxConcurrency": bot["maxConcurrency"].as_i64().filter(|count| (1..=50).contains(count)).unwrap_or(1),
            "customArgs": [],
            "customEnv": {},
        });
        let mut entry = json!({"exportId": export_id, "resolution": resolution, "leader": leader, "fields": fields});
        if resolution == "replace" {
            entry["replaceAgentId"] = existing.map(|agent| agent["id"].clone()).unwrap_or(Value::Null);
        }
        plan_bots.push(entry);
    }

    // Memory.
    let mut plan_memory = Vec::new();
    let mut skipped_memory = 0u64;
    for record in contents["memory"].as_array().unwrap_or(&empty) {
        if memory_has_secret(record) {
            skipped_memory += 1;
            continue;
        }
        let scope = record["scope"].as_str().unwrap_or("");
        let mut entry = json!({
            "sourceId": record["id"],
            "scope": scope,
            "kind": record["kind"],
            "title": record["title"],
            "body": record["body"],
            "tags": record["tags"],
            "importance": record["importance"],
            "pinned": record["pinned"],
            "origin": record["origin"],
            "reviewed": record["reviewed"],
            "createdAt": record["createdAt"],
        });
        match scope {
            "blob" => {
                let Some(export_id) = record["scopeId"].as_str() else { skipped_memory += 1; continue; };
                let known = bots.iter().any(|bot| bot["exportId"].as_str() == Some(export_id));
                if !known || skipped_bot_ids.contains(export_id) {
                    skipped_memory += 1;
                    continue;
                }
                entry["scopeExportId"] = json!(export_id);
            }
            "project" => match resolve_project(&projects, record) {
                Some(id) => entry["scopeId"] = json!(id),
                None => {
                    skipped_memory += 1;
                    continue;
                }
            },
            "shared" => {}
            _ => {
                skipped_memory += 1;
                continue;
            }
        }
        plan_memory.push(entry);
    }

    // Automations.
    let mut plan_automations = Vec::new();
    let mut skipped_automations = 0u64;
    for automation in contents["automations"].as_array().unwrap_or(&empty) {
        let Some(export_id) = automation["agentId"].as_str() else { skipped_automations += 1; continue; };
        let known = bots.iter().any(|bot| bot["exportId"].as_str() == Some(export_id));
        if !known || skipped_bot_ids.contains(export_id) {
            skipped_automations += 1;
            continue;
        }
        plan_automations.push(json!({
            "agentExportId": export_id,
            "name": automation["name"],
            "prompt": automation["prompt"],
            "schedule": automation["schedule"],
            "sessionMode": automation["sessionMode"],
            "approvalMode": automation["approvalMode"],
            "maxRuntimeSecs": automation["maxRuntimeSecs"],
            "endsAt": automation["endsAt"],
        }));
    }

    // Settings: allowlisted keys are validated; the rest are ignored.
    let mut plan_settings = Vec::new();
    let mut skipped_settings = 0u64;
    if let Some(incoming) = contents["settings"].as_object() {
        let mut keys = incoming.keys().collect::<Vec<_>>();
        keys.sort();
        for key in keys {
            // Older backups may hold a retired look; it becomes Haze.
            let value = match (key.as_str(), incoming[key].as_str()) {
                ("appearance.style", Some("legacy" | "pop" | "dot" | "frost")) => json!("haze"),
                _ => incoming[key].clone(),
            };
            // A backup never grants Full access: a default of bypass comes back as ask.
            let value = if key == "permissions.default_mode" && value == "bypass" { json!("ask") } else { value };
            if !exportable_setting(key, &value) {
                continue;
            }
            match crate::validate_setting(key, &value) {
                Ok(valid) => plan_settings.push(json!({"key": key, "value": valid})),
                Err(_) => skipped_settings += 1,
            }
        }
    }

    // Skills: stage the files first, so a failure leaves nothing behind and the
    // pool folders move into place only after the database transaction commits.
    let existing_skills = st.db.skills_list().map_err(agent_error)?;
    let registered = existing_skills.iter().map(|skill| skill["name"].as_str().unwrap_or("").to_owned()).collect::<Vec<_>>();
    let mut staged = Vec::new();
    let mut skipped_skills = 0u64;
    for skill in contents["skills"].as_array().unwrap_or(&empty) {
        let name = skill["name"].as_str().unwrap_or("").to_owned();
        if !crate::skills::valid_skill_name(&name) {
            skipped_skills += 1;
            continue;
        }
        if registered.iter().any(|existing| existing == &name) {
            let resolution = skill_resolutions.and_then(|map| map.get(&name)).and_then(Value::as_str).unwrap_or("skip");
            if resolution == "skip" {
                skipped_skills += 1;
                continue;
            }
        }
        let Some(files) = decode_skill_files(skill) else {
            skipped_skills += 1;
            continue;
        };
        match crate::skills::stage_files(st, &files) {
            Ok(staging) => {
                let total: i64 = files.iter().map(|(_, bytes)| bytes.len() as i64).sum();
                staged.push(StagedSkill {
                    name,
                    description: skill["description"].as_str().unwrap_or("").to_owned(),
                    sha256: crate::skills::files_sha256(&files),
                    file_count: files.len() as i64,
                    total_bytes: total,
                    staging,
                });
            }
            Err(_) => skipped_skills += 1,
        }
    }

    let plan = json!({
        "bots": plan_bots,
        "memory": plan_memory,
        "automations": plan_automations,
        "settings": plan_settings,
    });
    let outcome = match st.db.backup_import(&plan) {
        Ok(outcome) => outcome,
        Err(error) => {
            for skill in &staged {
                crate::skills::discard_staged(&skill.staging);
            }
            return Err(agent_error(error));
        }
    };

    // 12 December 2026: telemetry is an experimental development aid and never
    // travels. A document that names the switch restores it off, and clears the
    // local queue and backoff with it.
    if contents["settings"].as_object().is_some_and(|settings| settings.contains_key("telemetry.enabled")) {
        crate::telemetry::disable_for_restore(st);
    }

    // Place the staged skills now the transaction has committed.
    let mut skills_imported = 0u64;
    for skill in &staged {
        if crate::skills::commit_staged(st, &skill.staging, &skill.name).is_ok() {
            let upsert = json!({
                "name": skill.name,
                "description": skill.description,
                "source": "backup",
                "contentSha256": skill.sha256,
                "fileCount": skill.file_count,
                "totalBytes": skill.total_bytes,
            });
            if st.db.skills_upsert(&upsert).is_ok() {
                st.emit("skills.changed", json!({"action": "imported", "name": skill.name})).await;
                skills_imported += 1;
                continue;
            }
        }
        crate::skills::discard_staged(&skill.staging);
        skipped_skills += 1;
    }

    // Broadcast everything the transaction produced, then the new events.
    if let Some(events) = outcome["events"].as_array() {
        st.broadcast_persisted(events.clone());
    }
    if let Some(automations) = outcome["automations"].as_array() {
        for automation in automations {
            st.emit("automation.changed", json!({"automation": automation})).await;
        }
    }

    let imported = json!({
        "bots": outcome["bots"],
        "memory": outcome["memory"],
        "skills": skills_imported,
        "automations": outcome["automations"].as_array().map(Vec::len).unwrap_or(0),
        "settings": outcome["settings"],
    });
    let skipped = json!({
        "bots": skipped_bots + outcome["skipped"]["bots"].as_u64().unwrap_or(0),
        "memory": skipped_memory + outcome["skipped"]["memory"].as_u64().unwrap_or(0),
        "skills": skipped_skills,
        "automations": skipped_automations + outcome["skipped"]["automations"].as_u64().unwrap_or(0),
        "settings": skipped_settings + outcome["skipped"]["settings"].as_u64().unwrap_or(0),
    });
    // A linked computer never travels: the address and its token are this
    // machine's own, so an import leaves the computer unlinked (and deletes the
    // credential the old link named).
    computer::forget_link(st).await;
    st.emit("backup.imported", json!({"imported": imported, "skipped": skipped})).await;

    Ok(json!({
        "imported": imported,
        "skipped": skipped,
        "renamed": outcome["renamed"],
        // Where the copy of the database from before this import is, so the window
        // can say it. `null` for an in-memory database, which has none.
        "preImportCopy": pre_import.map(|path| path.to_string_lossy().into_owned()),
    }))
}

pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "backup.export" => export(st, p).await,
        "backup.preview" => preview(st, p).await,
        "backup.import" => import(st, p).await,
        _ => Err(derr("not_found", "unknown backup method", StatusCode::NOT_FOUND)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contents_serialisation_is_canonical() {
        // serde_json maps are sorted in this build, so the checksum over
        // `to_vec(&contents)` does not depend on insertion order.
        let first = json!({"b": 1, "a": {"y": 2, "x": 1}});
        let second = {
            let mut a = Map::new();
            a.insert("x".into(), json!(1));
            a.insert("y".into(), json!(2));
            let mut root = Map::new();
            root.insert("a".into(), Value::Object(a));
            root.insert("b".into(), json!(1));
            Value::Object(root)
        };
        assert_eq!(serde_json::to_vec(&first).unwrap(), serde_json::to_vec(&second).unwrap());
    }

    #[test]
    fn machine_settings_are_never_exportable() {
        for key in ["machine.id", "machine.name", "Machine.ID", "machine.anything"] {
            assert!(!exportable_setting(key, &json!("x")), "{key}");
        }
    }

    #[test]
    fn settings_allowlist_excludes_secrets_and_keeps_named_keys() {
        assert!(exportable_setting("appearance.style", &json!("frost")));
        assert!(exportable_setting("companion.hotkey", &json!("Ctrl+Space")));
        assert!(exportable_setting("experimental.memory", &json!(true)));
        assert!(exportable_setting("models.hidden", &json!("{\"codex\":[\"gpt-5.5\"]}")), "a model preference travels");
        assert!(exportable_setting("appearance.iconColor", &json!("ink")), "the icon colour travels");
        // 15 December 2026: the thinking loader style and its pool travel with the
        // look; an imported pool naming a retired loader is cleaned, not refused.
        assert!(exportable_setting("appearance.thinkingLoaders", &json!("random")));
        assert!(exportable_setting("appearance.thinkingLoaderPool", &json!(["pulse", "liquid"])));
        assert_eq!(crate::validate_setting("appearance.thinkingLoaderPool", &json!(["pulse", "liquid"])).unwrap(), json!(["liquid"]));
        assert!(!exportable_setting("exec_gate.codex.model", &json!(true)));
        assert!(!exportable_setting("internal.foo", &json!(1)));
        assert!(!exportable_setting("remote.token", &json!("x")));
        assert!(!exportable_setting("speech.cloud.consentAt", &json!("2026")));
        assert!(!exportable_setting("companion.positions", &json!({})));
        assert!(!exportable_setting("proposal.autoMerge", &json!({"c:/work/project": true})), "auto-merge names this machine's folders");
        assert!(!exportable_setting("experimental.notBoolean", &json!("yes")));
        assert!(!exportable_setting("model_catalog_cache", &json!([])));
        // 12 December 2026: telemetry is an egress, so a restored backup must
        // never turn it on, and its install id is not a setting at all.
        assert!(!exportable_setting("telemetry.enabled", &json!(true)));
    }

    #[test]
    fn haze_style_survives_a_document_round_trip() {
        let document = build_document(json!({"bots": [], "memory": [], "skills": [], "automations": [], "settings": {"appearance.style": "haze"}})).unwrap();
        assert!(check_document(&document).is_ok());
        let restored = &document["contents"]["settings"]["appearance.style"];
        assert_eq!(restored, &json!("haze"));
        // Import keeps an allowlisted key only when settings.set would accept it.
        assert!(exportable_setting("appearance.style", restored));
        let accepted = crate::validate_setting("appearance.style", restored).unwrap();
        assert_eq!(accepted, json!("haze"));
    }

    #[test]
    fn damaged_and_newer_documents_are_refused() {
        let contents = json!({"bots": [], "memory": [], "skills": [], "automations": [], "settings": {}});
        let document = build_document(contents).unwrap();
        assert!(check_document(&document).is_ok());

        let mut newer = document.clone();
        newer["version"] = json!(2);
        let error = check_document(&newer).unwrap_err();
        assert_eq!(error.1.code, "unsupported");

        let mut tampered = document.clone();
        tampered["contents"]["bots"] = json!([{"name": "sneaky"}]);
        let error = check_document(&tampered).unwrap_err();
        assert_eq!(error.1.code, "invalid_argument");
        assert_eq!(error.1.message, "The backup file is damaged or was edited.");

        let mut wrong_format = document;
        wrong_format["format"] = json!("something.else");
        assert_eq!(check_document(&wrong_format).unwrap_err().1.code, "invalid_argument");
    }

    #[test]
    fn a_removed_providers_bot_restores_onto_its_retired_row_instead_of_vanishing() {
        // 3 December 2026: Pi, Qwen Code, Gemini CLI and the old Cursor CLI are
        // gone. Their saved runtime row is retired and is not in the live roster,
        // so a restore has to read the table to bind the bot to it. The bot then
        // lists as unavailable with the plain reason; it is never skipped as if
        // the owner simply had not installed the CLI.
        let live = vec![json!({"id":"rt_codex_1","provider":"codex","status":"online"})];
        let saved = vec![
            json!({"id":"rt_codex_1","provider":"codex","status":"online"}),
            json!({"id":"rt_gemini_old","provider":"gemini","status":"online","retired":true}),
            json!({"id":"rt_pi_broken","provider":"pi","status":"error","retired":true}),
        ];
        assert_eq!(restore_runtime_for(&live, &saved, "gemini").as_deref(), Some("rt_gemini_old"));
        assert_eq!(restore_runtime_for(&live, &saved, "codex").as_deref(), Some("rt_codex_1"));
        // A removed provider this machine has no row for, and a kept provider with
        // no runtime, are skipped exactly as before.
        assert_eq!(restore_runtime_for(&live, &saved, "qwen"), None);
        assert_eq!(restore_runtime_for(&live, &saved, "antigravity"), None);
        // An error row is not a usable copy, the same rule `first_runtime_for` keeps.
        assert_eq!(restore_runtime_for(&live, &saved, "pi"), None);
    }

    #[test]
    fn previews_expire_and_keep_at_most_two() {
        let previews = BackupPreviews::default();
        let first = previews.store(json!({"n": 1}));
        assert_eq!(previews.take(&first).unwrap()["n"], json!(1));
        assert!(previews.take(&first).is_none(), "a preview is single-use");

        let kept = previews.store(json!({"n": 2}));
        previews.store(json!({"n": 3}));
        previews.store(json!({"n": 4}));
        assert!(previews.take(&kept).is_none(), "the oldest preview is evicted once two are held");
    }

    /// A daemon state over a real data folder: a snapshot copy and a pre-import
    /// copy are files, and the in-memory fixture has nowhere to put them.
    fn data_folder(label: &str) -> (PathBuf, AppState) {
        let dir = std::env::temp_dir().join(format!("retinue-{label}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (st, _events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(dir.join("retinue.db")).unwrap());
        (dir, st)
    }

    /// Reliability audit, item 9: the export reads one copy of the database, not
    /// the live one section by section. The copy is required (an export that
    /// cannot take it fails) and it is gone when the export ends.
    #[tokio::test]
    async fn an_export_reads_one_copy_and_clears_it_afterwards() {
        let (dir, st) = data_folder("backup-copy");
        st.db.agent_create(&json!({"name": "Copy", "runtimeId": "rt-test"})).unwrap();
        let exported = crate::dispatch(&st, "backup.export", json!({})).await.unwrap();
        assert!(check_document(&exported["document"]).is_ok());
        let backups = dir.join("backups");
        let left = std::fs::read_dir(&backups).unwrap().flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("snapshot-")).count();
        assert_eq!(left, 0, "the working copy is removed when the export ends");
        // No copy, no export: reading the live database section by section is what
        // let one section describe a moment the next had already passed.
        drop(st);
        std::fs::remove_dir_all(&backups).unwrap();
        std::fs::write(&backups, b"").unwrap();
        let (st, _events) = crate::phase2a_tests::state_with(retinue_storage::Storage::open(dir.join("retinue.db")).unwrap());
        assert!(crate::dispatch(&st, "backup.export", json!({})).await.is_err(), "an export that cannot take its copy fails");
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same item, under load: bots are created and archived while the export
    /// runs, and every document is still whole and passes its own checksum.
    #[tokio::test]
    async fn an_export_runs_while_bots_are_being_written() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (dir, st) = data_folder("backup-writes");
        let writer_db = st.db.clone();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let writer = std::thread::spawn(move || {
            let mut round = 0;
            while !flag.load(Ordering::Relaxed) {
                round += 1;
                if let Ok((agent, _)) = writer_db.agent_create(&json!({"name": format!("Churn {round}"), "runtimeId": "rt-test"})) {
                    let _ = writer_db.agent_archive(agent["id"].as_str().unwrap_or(""));
                }
            }
        });
        for _ in 0..5 {
            let exported = crate::dispatch(&st, "backup.export", json!({})).await.unwrap();
            assert!(check_document(&exported["document"]).is_ok(), "the document is whole and its checksum matches");
            let bots = exported["document"]["contents"]["bots"].as_array().map(Vec::len).unwrap_or(0);
            assert_eq!(exported["stats"]["bots"].as_u64(), Some(bots as u64), "the statistics describe the document that was written");
        }
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reliability audit, item 9: a read that fails fails the export. An empty
    /// section that reports success is how a restore comes back without names.
    #[tokio::test]
    async fn an_export_that_cannot_read_a_section_fails_instead_of_writing_an_empty_one() {
        let (dir, st) = data_folder("backup-partial");
        {
            let raw = rusqlite::Connection::open(dir.join("retinue.db")).unwrap();
            raw.execute("DROP TABLE custom_models", []).unwrap();
        }
        let error = crate::dispatch(&st, "backup.export", json!({})).await.unwrap_err();
        assert!(!error.1.message.is_empty(), "the failure is reported, not swallowed: {}", error.1.message);
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 12 December 2026: telemetry is an experimental development aid, off by
    /// default. A document that names it on must not turn it on.
    #[tokio::test]
    async fn an_import_never_turns_telemetry_on() {
        let (st, _events) = crate::phase2a_tests::state();
        let document = build_document(json!({
            "bots": [], "memory": [], "skills": [], "automations": [], "customModels": [],
            "settings": {"telemetry.enabled": true}
        })).unwrap();
        let preview = st.backup_previews.store(document);
        let reply = crate::dispatch(&st, "backup.import", json!({"previewId": preview})).await.unwrap();
        assert_ne!(st.db.settings().unwrap()["telemetry.enabled"], true, "an import cannot turn telemetry on: {reply}");
    }

    /// A restore from a backup that had the switch on leaves it off, and clears
    /// the local queue with it.
    #[tokio::test]
    async fn a_backup_restore_turns_telemetry_off() {
        let (st, _events) = crate::phase2a_tests::state();
        st.db.set_setting("telemetry.enabled", &json!(true)).unwrap();
        st.db.telemetry_enqueue("mcp.send_message", "ok", 1, None, None).unwrap();
        let document = build_document(json!({
            "bots": [], "memory": [], "skills": [], "automations": [], "customModels": [],
            "settings": {"telemetry.enabled": true}
        })).unwrap();
        let preview = st.backup_previews.store(document);
        let reply = crate::dispatch(&st, "backup.import", json!({"previewId": preview})).await.unwrap();
        assert_eq!(st.db.settings().unwrap()["telemetry.enabled"], false, "a restore with it on leaves it off: {reply}");
        assert_eq!(st.db.telemetry_count().unwrap(), 0, "the restored switch clears the queue");
    }

    /// Reliability audit, item 10: an import takes a verified copy of the database
    /// it is about to rewrite, keeps it under the data folder, and says where.
    #[tokio::test]
    async fn an_import_keeps_a_verified_copy_of_the_database_it_replaces() {
        let (dir, st) = data_folder("backup-import-copy");
        let bot = st.db.agent_create(&json!({"name": "Mochi", "runtimeId": "rt-test", "instructions": "Before the import."})).unwrap().0;
        let document = build_document(json!({
            "bots": [{
                "exportId": "saved-mochi", "provider": "codex", "name": "Mochi",
                "description": "", "instructions": "From the backup.", "color": "mint",
                "outfit": "auto", "look": null, "role": "", "model": null, "thinking": null,
                "serviceTier": null, "approvalMode": "ask", "personality": null,
                "notificationLevel": null, "computerWorkplace": false, "replyIcons": false,
                "leader": false, "hidden": false, "maxConcurrency": 1,
                "customEnvKeys": [], "envRefKeys": []
            }],
            "memory": [], "skills": [], "automations": [], "customModels": [], "settings": {}
        })).unwrap();
        let preview = st.backup_previews.store(document);
        let reply = crate::dispatch(&st, "backup.import", json!({"previewId": preview, "resolutions": {"bots": {"saved-mochi": "replace"}}})).await.unwrap();
        assert_eq!(reply["imported"]["bots"], 1, "the bot was replaced, not skipped: {reply}");
        let copy = PathBuf::from(reply["preImportCopy"].as_str().expect("the answer says where the copy is"));
        assert_eq!(copy.parent().unwrap(), dir.join("backups"), "the copy lives under the data folder");
        assert!(copy.exists(), "{copy:?}");
        // The copy is the moment before the import, and it is a real database.
        let raw = rusqlite::Connection::open_with_flags(&copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let integrity: String = raw.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(integrity, "ok", "the copy passes SQLite's own integrity check");
        let before: String = raw.query_row("SELECT instructions FROM agents WHERE id=?1", [bot["id"].as_str().unwrap_or("")], |r| r.get(0)).unwrap();
        assert_eq!(before, "Before the import.", "the copy holds the row as it was");
        drop(raw);
        let live = st.db.agent_list(false, None).unwrap().into_iter().find(|agent| agent["id"] == bot["id"]).unwrap();
        assert_eq!(live["instructions"], "From the backup.", "and the live row now holds the restored text");
        // A second import keeps the newest copies and never grows without bound.
        for _ in 0..3 {
            let preview = st.backup_previews.store(build_document(json!({"bots": [], "memory": [], "skills": [], "automations": [], "customModels": [], "settings": {}})).unwrap());
            crate::dispatch(&st, "backup.import", json!({"previewId": preview})).await.unwrap();
        }
        let kept = std::fs::read_dir(dir.join("backups")).unwrap().flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with("retinue-pre-import-") && entry.file_name().to_string_lossy().ends_with(".db")).count();
        assert_eq!(kept, 3, "the three newest copies are kept, no more");
        drop(st);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod webhook_backup_tests {
    use super::*;

    /// A backup carries no webhook state and no secret, and a restored
    /// automation's webhook is off: it must never come back on by itself.
    #[test]
    fn a_backup_carries_no_webhook_and_a_restored_one_is_off() {
        let (st, _events) = crate::phase2a_tests::state();
        let (agent, _) = st.db.agent_create(&json!({"name": "Hook backup", "runtimeId": "rt-test"})).unwrap();
        let created = st
            .db
            .automation_create(&json!({"agentId": agent["id"], "name": "Hook", "prompt": "p", "schedule": {"kind": "cron", "cron": "0 3 * * *", "timezone": "UTC"}, "enabled": true}))
            .unwrap();
        let id = created["id"].as_str().unwrap().to_owned();
        st.db.automation_webhook_set(&id, true, true).unwrap();
        crate::secrets::store::write(&crate::webhooks::secret_name(&id), "test-only-secret").unwrap();

        let exported = export_automations(&st.db).unwrap();
        let text = serde_json::to_string(&exported).unwrap();
        assert!(!text.contains("webhook"), "a backup carries no webhook fields: {text}");
        assert!(!text.contains("test-only-secret"));

        // Restore is create-from-export, exactly as the import path does it.
        let restored = st.db.automation_create(&exported[0]).unwrap();
        assert_eq!(restored["webhook"], json!({"enabled": false, "includeBody": false}));
    }
}
