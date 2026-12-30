//! Runtime discovery, switched-off providers, retired runtimes and the sign-in state published to the window.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

/// `runtimes.disabled`: up to 32 provider ids or runtime ids (plain id text).
pub(crate) fn valid_disabled_runtimes(value: &Value) -> bool {
    value.as_array().is_some_and(|ids| ids.len() <= 32 && ids.iter().all(|id| id.as_str().is_some_and(|id| !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))))
}

/// The owner's switched-off coding agents and providers (`runtimes.disabled`),
/// empty by default. A main provider is never in it: `provider_gate` drops one
/// an older install or a restored backup saved.
pub(crate) fn disabled_runtimes(db: &Storage) -> Vec<String> {
    provider_gate::disabled_ids(db)
}

pub(crate) fn runtime_is_disabled(runtime: &Value, disabled: &[String]) -> bool {
    disabled.iter().any(|off| runtime["id"].as_str() == Some(off.as_str()) || runtime["provider"].as_str() == Some(off.as_str()))
}

/// Stamps a runtime row with its provider's state: `main` (always on), `enabled`
/// (this copy is offered), and the mark Settings reads for one that is off.
pub(crate) fn stamp_runtime_state(runtime: &mut Value, disabled: &[String]) {
    // A main provider cannot be switched off by its provider id; one installed
    // copy can still be switched off by its own runtime id.
    let main = runtime["provider"].as_str().is_some_and(provider_gate::is_main_provider);
    let provider_off = !main && runtime["provider"].as_str().is_some_and(|provider| disabled.iter().any(|off| off == provider));
    let copy_off = runtime["id"].as_str().is_some_and(|id| disabled.iter().any(|off| off == id));
    let off = provider_off || copy_off;
    let Some(fields) = runtime.as_object_mut() else { return; };
    fields.insert("main".into(), json!(main));
    fields.insert("enabled".into(), json!(!off));
    if off {
        fields.insert("disabled".into(), json!(true));
        fields.insert("status".into(), json!("disabled"));
        // A coding agent the owner turned off is not failing, so a probe's
        // failure does not stay on its row (owner report, 15 November 2026: an
        // off Cursor CLI and Grok CLI still showed "Protocol check: The CLI does
        // not advertise the required protocol."). The one-time probe of a
        // provider with no saved row may still record what it found (installed,
        // version, executablePath); when the owner turns it back on, the next
        // scan probes it for real.
        fields.remove("probeError");
        fields.remove("probeStep");
    } else {
        fields.remove("disabled");
        // A row an older switch left at `disabled` is not claimed to be offered;
        // the next scan reads the CLI again. A main provider reaches here without
        // the owner turning anything back on.
        if fields.get("status").and_then(Value::as_str) == Some("disabled") { fields.insert("status".into(), json!("offline")); }
    }
}

/// Re-read the PATH the owner's environment now holds, so a coding agent
/// installed or updated while Retinue runs is found without a relaunch (T3 Code
/// #28714, 14 December 2026). Called on `runtime.refresh`, after an install and
/// after an update; the discovery scan that follows resolves the executable
/// again. One fixed sentence, never the PATH itself.
pub(crate) fn refresh_user_path() {
    if retinue_runtime::refresh_user_path() {
        tracing::info!("the coding-agent search list changed since start and was read again");
    }
}

/// The refusal for a conversation or send that needs a switched-off coding agent.
pub(crate) fn runtime_off_error() -> DispatchError {
    derr("provider_unavailable", "This coding agent is turned off in Settings › Coding agents.", StatusCode::CONFLICT)
}

/// The refusal for a coding agent whose provider is switched off (Settings ›
/// Providers, 11 November 2026).
pub(crate) fn provider_off_error() -> DispatchError {
    derr("provider_unavailable", "This coding agent is turned off in Settings › Providers.", StatusCode::CONFLICT)
}

/// The refusal for one runtime row: the provider-level switch and the
/// per-install switch live on two pages, so the sentence names the right one.
pub(crate) fn runtime_off_for(db: &Storage, runtime: &Value) -> DispatchError {
    if provider_gate::provider_is_off(db, runtime["provider"].as_str().unwrap_or("")) { provider_off_error() } else { runtime_off_error() }
}

/// `retinue_runtime::discover()` without the providers the owner turned off.
///
/// A turned-off provider is never probed, directly or as a one-time check
/// (owner, 21 November 2026: Cursor CLI and Grok CLI were still checked and
/// still warned although they are off). A provider that is off keeps its saved
/// row, stamped off below, so Settings can show the switch; a provider with no
/// saved row simply has no runtime until it is turned on, and then the next scan
/// probes it.
pub(crate) async fn discover_enabled(st: &AppState) -> Vec<retinue_runtime::DiscoveredRuntime> {
    discover_enabled_with(st, false).await
}

/// The same scan, keeping each binary's version and protocol answer between
/// launches (21 November 2026, performance item 7). `force` is an explicit
/// "Scan again": it ignores the cache and probes every installed CLI again.
/// The sign-in checks always run; only the two answers a rebuilt binary would
/// change are reused. The cache file is written after every scan, best effort.
pub(crate) async fn discover_enabled_with(st: &AppState, force: bool) -> Vec<retinue_runtime::DiscoveredRuntime> {
    let mut cache = st.probe_cache.lock().await;
    let report = retinue_runtime::discover_except_managed(&providers_to_skip(&st.db), &managed_sources(st), &mut cache, force).await;
    if let Err(error) = cache.save() {
        tracing::warn!(error = %error, "the runtime probe cache could not be saved");
    }
    if report.cached > 0 || report.probed > 0 {
        // Content-free, and the number the start-up budget is judged by.
        tracing::info!(cached = report.cached, probed = report.probed, spawns = report.spawns, "runtime discovery finished its probes");
    }
    report.runtimes
}

/// Retinue's own copies of the CLIs (21 November 2026): where they live, and the
/// providers the owner chose to run from one. PATH still wins for every other
/// provider, so the owner's own install is never displaced by accident.
pub(crate) fn managed_sources(st: &AppState) -> retinue_runtime::ManagedSources {
    let settings = st.db.settings().unwrap_or(Value::Null);
    retinue_runtime::ManagedSources {
        root: sandbox::data_folder(st).map(|data| data.join(retinue_runtime::MANAGED_FOLDER)),
        prefer: retinue_runtime::discovery_ids()
            .into_iter()
            .filter(|provider| settings[agent_install::mode_key(provider)].as_str() == Some(agent_install::MODE_MANAGE))
            .map(str::to_owned)
            .collect(),
    }
}

/// The provider ids discovery must leave alone: exactly the ones the owner
/// turned off. A runtime id is not here (one installed copy can be off without
/// the provider being off), and a main provider can never be off.
pub(crate) fn providers_to_skip(db: &Storage) -> Vec<String> {
    let disabled = disabled_runtimes(db);
    retinue_runtime::discovery_ids().into_iter().filter(|provider| disabled.iter().any(|off| off == provider)).map(str::to_owned).collect()
}

pub(crate) fn persist_runtime_discovery(
    db: &Storage,
    discovered: Vec<retinue_runtime::DiscoveredRuntime>,
) -> Result<Vec<Value>, retinue_storage::StorageError> {
    // A probe can only see what the CLI claims, and an expired refresh token
    // still answers `loggedIn: true`. A sign-in failure observed during a turn
    // therefore survives discovery until a successful turn or
    // `runtime.auth.clear` clears it.
    let saved = db.runtimes().unwrap_or_default();
    let disabled = disabled_runtimes(db);
    let mut values = Vec::with_capacity(discovered.len());
    for runtime in discovered {
        if !retinue_runtime::discovery_ids().contains(&runtime.provider.as_str()) {
            continue;
        }
        let mut value = serde_json::to_value(runtime).unwrap_or(Value::Null);
        // Phase 5, section 4: Codex's protocol pin beside its version. A newer
        // CLI is a warning in the Doctor, never a refusal, so the row carries
        // what was checked against and what is installed.
        if value["provider"] == "codex" {
            let installed = value["version"].as_str().map(str::to_owned);
            if let Some(fields) = value.as_object_mut() {
                fields.insert("protocol".into(), retinue_adapter_codex::protocol::protocol_compatibility(installed.as_deref()));
            }
        }
        if let Some(previous) = saved.iter().find(|previous| previous["id"] == value["id"]) {
            if previous["authState"] == SIGN_IN_FAILED {
                inherit_sign_in_failure(&mut value, previous);
            }
            // Configuration warnings belong to the runtime, not the last scan.
            if let Some(notices) = previous.get("notices").filter(|notices| notices.is_array()) {
                if let Some(fields) = value.as_object_mut() {
                    fields.insert("notices".into(), notices.clone());
                }
            }
        }
        // A retired row that answers again (the CLI reinstalled at the same path)
        // is live once more.
        if let Some(fields) = value.as_object_mut() { fields.remove(RETIRED); }
        stamp_runtime_state(&mut value, &disabled);
        db.upsert_runtime(&value)?;
        values.push(value);
    }
    // Exactly one runtime per provider, on screen and in the store. A saved row
    // discovery superseded (the executable moved, so its id changed) is retired,
    // as is one whose executable is gone; nothing is deleted, so an old
    // conversation can still name its provider.
    let discovered_providers = values.iter().filter_map(|value| value["provider"].as_str().map(str::to_owned)).collect::<HashSet<_>>();
    // A provider this scan asked about and did not find has no current runtime
    // here. One that is switched off was not asked at all, so its saved row is
    // the only way Settings can show the switch.
    let probed = retinue_runtime::discovery_ids().into_iter()
        .filter(|provider| !disabled.iter().any(|off| off == provider))
        .collect::<HashSet<_>>();
    let mut kept = Vec::new();
    for previous in saved {
        if values.iter().any(|value| value["id"] == previous["id"]) || previous[RETIRED] == true { continue; }
        let provider = previous["provider"].as_str().unwrap_or("").to_owned();
        if !runtime_provider_supported(&previous) || discovered_providers.contains(&provider) || probed.contains(provider.as_str()) || executable_is_gone(&previous) {
            db.upsert_runtime(&retired_row(&previous))?;
            continue;
        }
        kept.push(previous);
    }
    // A provider that is off and has several saved copies (an older build wrote
    // one per install) keeps one row, so it cannot show twice while off. The one
    // the path resolves when it is turned back on replaces it.
    let mut seen = HashSet::new();
    for mut previous in kept {
        let provider = previous["provider"].as_str().unwrap_or("").to_owned();
        if !seen.insert(provider) {
            db.upsert_runtime(&retired_row(&previous))?;
            continue;
        }
        stamp_runtime_state(&mut previous, &disabled);
        db.upsert_runtime(&previous)?;
        values.push(previous);
    }
    Ok(values)
}

/// The data flag on a saved runtime discovery replaced or found gone. The row
/// stays in the table (old conversations and sessions name it) but every list
/// the window reads drops it; it revives when discovery finds that path again.
pub(crate) const RETIRED: &str = "retired";

pub(crate) fn runtime_provider_supported(runtime: &Value) -> bool {
    runtime["provider"].as_str().is_some_and(|provider| retinue_runtime::discovery_ids().contains(&provider))
}

pub(crate) fn filter_replayed_runtime_roster(event: &mut Value) {
    if event["type"] != "runtime.changed" { return; }
    if let Some(rows) = event.get_mut("payload").and_then(|payload| payload.get_mut("runtimes")).and_then(Value::as_array_mut) {
        rows.retain(|row| row[RETIRED] != true && runtime_provider_supported(row));
    }
}

/// Whether the executable a saved row names is no longer on disk. An empty path
/// (a row written before the field existed) is not evidence either way.
pub(crate) fn executable_is_gone(runtime: &Value) -> bool {
    runtime["executablePath"].as_str().filter(|path| !path.is_empty()).is_some_and(|path| !Path::new(path).is_file())
}

/// A saved row kept for an old conversation, hidden from every list.
pub(crate) fn retired_row(previous: &Value) -> Value {
    let mut retired = previous.clone();
    if let Some(fields) = retired.as_object_mut() {
        fields.insert(RETIRED.into(), json!(true));
        // An off or gone row is not a failure, so a probe's error does not ride
        // along (the reason a turned-off provider stopped warning, 15 November
        // 2026, applies here too).
        fields.remove("probeError");
        fields.remove("probeStep");
    }
    retired
}


/// The stored runtime `authState` for a sign-in that failed during a turn. It
/// is a data field on the runtime row, so no schema migration is needed.
pub(crate) const SIGN_IN_FAILED: &str = "sign_in_failed";
/// The stored runtime `authState` for a clear whose discovery found no answer.
pub(crate) const AUTH_UNKNOWN: &str = "unknown";
/// A turn completed, which proves the CLI sign-in works again.
pub(crate) const AUTH_AUTHENTICATED: &str = "authenticated";

pub(crate) fn inherit_sign_in_failure(value: &mut Value, previous: &Value) {
    let Some(fields) = value.as_object_mut() else { return; };
    fields.insert("authState".into(), json!(SIGN_IN_FAILED));
    if let Some(failed_at) = previous.get("authFailedAt") {
        fields.insert("authFailedAt".into(), failed_at.clone());
    }
}

/// Replaces one runtime in the published roster and emits `runtime.changed`.
pub(crate) async fn publish_runtime_value(st: &AppState, runtime: Value) {
    publish_runtime_values(st, vec![runtime]).await;
}

pub(crate) async fn publish_runtime_values(st: &AppState, values: Vec<Value>) {
    if values.is_empty() {
        return;
    }
    let roster = {
        let mut runtimes = st.runtimes.write().await;
        for value in values {
            // A retired row is kept for old conversations but never reaches a
            // list, even when a turn on an old session reports a sign-in for it.
            if value[RETIRED] == true || !runtime_provider_supported(&value) {
                runtimes.retain(|runtime| runtime["id"] != value["id"]);
                continue;
            }
            match runtimes.iter_mut().find(|runtime| runtime["id"] == value["id"]) {
                Some(slot) => *slot = value,
                None => runtimes.push(value),
            }
        }
        runtimes.clone()
    };
    st.emit("runtime.changed", json!({"runtimes": roster})).await;
}

/// Marks a runtime whose CLI sign-in failed during a turn. The marker is
/// idempotent: it is written once and then survives until a successful turn or
/// `runtime.auth.clear`.
pub(crate) async fn mark_runtime_sign_in_failed(st: &AppState, runtime_id: &str) {
    if runtime_id.is_empty() {
        return;
    }
    let Ok(saved) = st.db.runtimes() else { return; };
    let Some(mut runtime) = saved.into_iter().find(|runtime| runtime["id"] == runtime_id) else { return; };
    if runtime["authState"] == SIGN_IN_FAILED {
        return;
    }
    let failed_at = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
    let Some(fields) = runtime.as_object_mut() else { return; };
    fields.insert("authState".into(), json!(SIGN_IN_FAILED));
    fields.insert("authFailedAt".into(), json!(failed_at));
    if st.db.upsert_runtime(&runtime).is_err() {
        return;
    }
    publish_runtime_value(st, runtime).await;
}

/// Clears the marker after a turn on that runtime completed successfully.
pub(crate) async fn clear_runtime_sign_in_failed_after_success(st: &AppState, runtime_id: &str) {
    let Ok(saved) = st.db.runtimes() else { return; };
    let Some(mut runtime) = saved.into_iter().find(|runtime| runtime["id"] == runtime_id) else { return; };
    if runtime["authState"] != SIGN_IN_FAILED {
        return;
    }
    let Some(fields) = runtime.as_object_mut() else { return; };
    fields.insert("authState".into(), json!(AUTH_AUTHENTICATED));
    fields.remove("authFailedAt");
    if st.db.upsert_runtime(&runtime).is_err() {
        return;
    }
    publish_runtime_value(st, runtime).await;
}

/// A sign-in failure means the CLI could not reach the provider. If the current
/// provider context never completed a turn, the provider never saved it either,
/// so it must not stay offered for `--resume`: dropping the pointer also resets
/// `providerTurns`, so the next activation starts a fresh provider session
/// silently instead of announcing a lost context.
///
/// `delivered` says whether the failing turn's prompt already reached the
/// adapter. When it did, the count includes that prompt, so a context with one
/// prompt never completed a turn; when it did not, only a context with no
/// delivered prompt qualifies. A legacy row (no `providerTurns` key) reads as 0
/// and keeps its pointer.
pub(crate) fn demote_provider_context_after_sign_in_failure(st: &AppState, sid: &str, delivered: bool) {
    let turns = st.db.session_provider_turns(sid).unwrap_or(0);
    let never_completed_a_turn = if delivered { turns <= 1 } else { turns == 0 };
    if never_completed_a_turn {
        let _ = st.db.clear_session_provider_id(sid);
    }
}

/// `runtime.auth.clear`: forget a sign-in failure and ask the CLI again. The
/// marker is removed first so discovery's answer (not the stale marker) is what
/// gets stored.
pub(crate) async fn runtime_auth_clear(
    st: &AppState,
    runtime_id: &str,
    discovery: impl std::future::Future<Output = Vec<retinue_runtime::DiscoveredRuntime>>,
) -> Result<Vec<Value>, DispatchError> {
    let Ok(saved) = st.db.runtimes() else {
        return Err(derr("internal", "Could not read the coding agents.", StatusCode::INTERNAL_SERVER_ERROR));
    };
    let Some(mut runtime) = saved.into_iter().find(|runtime| runtime["id"] == runtime_id) else {
        return Err(derr("not_found", "Coding agent not found.", StatusCode::NOT_FOUND));
    };
    if runtime["authState"] == SIGN_IN_FAILED {
        let Some(fields) = runtime.as_object_mut() else {
            return Err(derr("internal", "Could not clear the sign-in flag.", StatusCode::INTERNAL_SERVER_ERROR));
        };
        fields.insert("authState".into(), json!(AUTH_UNKNOWN));
        fields.remove("authFailedAt");
        st.db.upsert_runtime(&runtime).map_err(|_| derr("internal", "Could not clear the sign-in flag.", StatusCode::INTERNAL_SERVER_ERROR))?;
        publish_runtime_value(st, runtime).await;
        // The scan is the whole roster, not just this runtime: one runtime per
        // provider means the other providers' saved rows must be judged by the
        // same answer (21 November 2026).
        let found = discovery.await;
        if !found.is_empty() {
            publish_runtime_discovery(st, found).await
                .map_err(|_| derr("internal", "Could not save the coding agent scan.", StatusCode::INTERNAL_SERVER_ERROR))?;
        }
    }
    Ok(st.runtimes.read().await.clone())
}

pub(crate) async fn publish_runtime_discovery(
    st: &AppState,
    discovered: Vec<retinue_runtime::DiscoveredRuntime>,
) -> Result<Vec<Value>, retinue_storage::StorageError> {
    let values = persist_runtime_discovery(&st.db, discovered)?;
    *st.runtimes.write().await = values.clone();
    // A runtime id that changed with its executable must never orphan a bot:
    // every bot on a row discovery replaced is moved to its provider's one
    // current runtime before the window hears about the new list.
    move_bots_off_retired_runtimes(st, &values).await;
    st.emit("runtime.changed", json!({"runtimes":values})).await;
    Ok(values)
}

/// The model and effort a moved bot ends up with.
pub(crate) struct MovedBotOptions {
    pub(crate) model: Option<String>,
    pub(crate) thinking: Option<String>,
    /// The new runtime's catalog was known, so the answer was checked against it.
    pub(crate) checked: bool,
    pub(crate) model_kept: bool,
    pub(crate) effort_kept: bool,
}

/// What a moved bot keeps: its model and effort when the new runtime's catalog
/// offers them, the catalog's default where it does not, and both unchanged when
/// nothing is cached to check against.
pub(crate) fn moved_bot_options(provider: &str, agent: &Value, catalog: Option<&Value>) -> MovedBotOptions {
    let model = agent["model"].as_str().map(str::to_owned);
    let thinking = agent["thinking"].as_str().map(str::to_owned);
    let kept = |checked: bool| MovedBotOptions { model: model.clone(), thinking: thinking.clone(), checked, model_kept: true, effort_kept: true };
    let Some(catalog) = catalog.filter(|catalog| catalog["validated"] == true && catalog["fallback"] != true) else { return kept(false); };
    let Some(models) = catalog["models"].as_array() else { return kept(false); };
    let target = model.as_deref()
        .and_then(|id| models.iter().find(|row| row["id"].as_str() == Some(id)).or_else(|| legacy_model_alias_target(provider, id, models)))
        .or_else(|| preferred_catalog_model(provider, models));
    let Some(target) = target else { return kept(false); };
    let next_model = target["id"].as_str().map(str::to_owned).or_else(|| model.clone());
    let supported = target["supportedThinking"].as_array().map(|levels| levels.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default();
    let next_thinking = if supported.is_empty() { None }
        else if thinking.as_deref().is_some_and(|effort| supported.contains(&effort)) { thinking.clone() }
        else { target["defaultThinking"].as_str().filter(|effort| supported.contains(effort)).map(str::to_owned) };
    MovedBotOptions {
        model_kept: next_model == model,
        effort_kept: next_thinking == thinking,
        model: next_model,
        thinking: next_thinking,
        checked: true,
    }
}

/// Moves every bot whose runtime left the roster onto its provider's current
/// runtime and announces it, so the Agents page updates with no restart.
pub(crate) async fn move_bots_off_retired_runtimes(st: &AppState, live: &[Value]) {
    let Ok(saved) = st.db.runtimes() else { return; };
    let Ok(agents) = st.db.agent_list(true, None) else { return; };
    for agent in agents {
        let Some(from) = agent["runtimeId"].as_str().filter(|id| !id.is_empty()) else { continue };
        if live.iter().any(|runtime| runtime["id"].as_str() == Some(from)) { continue; }
        let Some(previous) = saved.iter().find(|runtime| runtime["id"].as_str() == Some(from)) else { continue };
        let provider = previous["provider"].as_str().unwrap_or("");
        let Some(target) = live.iter().find(|runtime| runtime["provider"].as_str() == Some(provider) && runtime[RETIRED] != true) else { continue };
        let (Some(to), Some(agent_id)) = (target["id"].as_str().filter(|id| !id.is_empty()), agent["id"].as_str()) else { continue };
        // A locked bot's own model stays its own; only the runtime is repaired.
        let locked = agent["locked"].as_bool().unwrap_or(false);
        let catalog = if locked { None } else { catalog::cached(st, target).map(|served| served.value) };
        let options = moved_bot_options(provider, &agent, catalog.as_ref());
        let (model, thinking) = if locked { (None, None) } else { (options.model.as_deref(), options.thinking.as_deref()) };
        let Ok((moved, events)) = st.db.agent_repoint_runtime(agent_id, to, model, thinking) else { continue; };
        st.broadcast_persisted(events);
        st.emit("agent.changed", json!({
            "action": "moved", "agentId": agent_id, "runtimeId": to, "fromRuntimeId": from,
            "reason": "runtime retired", "checked": options.checked,
            "modelKept": options.model_kept, "effortKept": options.effort_kept,
            "archived": moved["archived"], "sortOrder": moved["sortOrder"],
            "updatedAt": moved["updatedAt"], "notificationLevel": moved["notificationLevel"],
        })).await;
    }
}

/// Seed `st.runtimes` from the saved rows before discovery finishes, so a send
/// immediately after boot can still resolve its runtime. A row whose `main` and
/// `enabled` stamp changed is written back, so `app.snapshot` (which reads the
/// table) agrees with the roster from the first paint.
pub(crate) async fn load_saved_runtimes(st: &AppState) -> Result<(), retinue_storage::StorageError> {
    let disabled = disabled_runtimes(&st.db);
    let mut live = Vec::new();
    for mut runtime in st.db.runtimes()? {
        if runtime[RETIRED] == true { continue; }
        // Retire before serving snapshots, which also read the saved table.
        if !runtime_provider_supported(&runtime) {
            st.db.upsert_runtime(&retired_row(&runtime))?;
            continue;
        }
        let before = runtime.clone();
        stamp_runtime_state(&mut runtime, &disabled);
        if runtime != before { let _ = st.db.upsert_runtime(&runtime); }
        live.push(runtime);
    }
    *st.runtimes.write().await = live;
    Ok(())
}

// A launch refresh joins startup discovery instead of spawning duplicate CLI probes.
pub(crate) async fn refresh_runtime_discovery(st: &AppState, work: impl std::future::Future<Output = Vec<retinue_runtime::DiscoveredRuntime>>) -> Result<Vec<Value>, retinue_storage::StorageError> {
    let requested = Instant::now();
    let mut discovery = st.discovery.lock().await;
    if let Some((completed, values)) = discovery.as_ref() {
        if *completed >= requested { return Ok(values.clone()); }
    }
    let values = publish_runtime_discovery(st, work.await).await?;
    *discovery = Some((Instant::now(), values.clone()));
    Ok(values)
}

/// A scan that cannot join an earlier one: the setting just changed, so the
/// cached answer is stale.
pub(crate) async fn refresh_runtime_discovery_now(st: &AppState) {
    *st.discovery.lock().await = None;
    if refresh_runtime_discovery(st, discover_enabled(st)).await.is_err() { tracing::warn!("runtime discovery could not be persisted"); }
}
