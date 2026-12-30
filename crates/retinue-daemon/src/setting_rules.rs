//! Which values `settings.set` accepts.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

/// Validates one setting value and returns the value to store. Shared by
/// `settings.set` and by backup import, so a restored value is held to exactly
/// the same rules as one the user typed. Some keys are normalised here
/// (`appearance.accent` lower-cased, `profile.about` trimmed).
pub(crate) fn validate_setting(k: &str, value: &Value) -> Result<Value, DispatchError> {
    if k.is_empty() { return Err(derr("invalid_argument", "key is required", StatusCode::BAD_REQUEST)); }
    if k.starts_with("exec_gate.") && !value.is_boolean() { return Err(derr("invalid_argument", "execution gates require a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "notifications.enabled" && !value.is_boolean() { return Err(derr("invalid_argument", "notifications.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "experimental.autoRetry" && !value.is_boolean() { return Err(derr("invalid_argument", "experimental.autoRetry requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "experimental.memory" && !value.is_boolean() { return Err(derr("invalid_argument", "experimental.memory requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "experimental.sessionAwareness" && !value.is_boolean() { return Err(derr("invalid_argument", "experimental.sessionAwareness requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "memory.sharedAgentWrites" && !value.is_boolean() { return Err(derr("invalid_argument", "memory.sharedAgentWrites requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "skills.enabled" && !value.is_boolean() { return Err(derr("invalid_argument", "skills.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "conversations.autoTitle" && !value.is_boolean() { return Err(derr("invalid_argument", "conversations.autoTitle requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 28 November 2026 (orchestration): whether the window shows the model's thinking.
    if k == "chat.showThinking" && !value.is_boolean() { return Err(derr("invalid_argument", "chat.showThinking requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 12 December 2026: the opt-in telemetry switch. Off unless the owner turns
    // it on; never from a remote device, chat or Full access.
    // 14 December 2026: per-project notification mute, {projectId: ISO time | "always"}.
    if k == "notifications.mutedProjects" {
        let ok = value.as_object().is_some_and(|map| map.len() <= 500 && map.iter().all(|(id, until)| !id.is_empty() && id.len() <= 128 && until.as_str().is_some_and(|until| until == "always" || chrono::DateTime::parse_from_rfc3339(until).is_ok())));
        if !ok { return Err(derr("invalid_argument", "notifications.mutedProjects requires {projectId: an RFC 3339 time or \"always\"}", StatusCode::BAD_REQUEST)); }
    }
    if k == "telemetry.enabled" && !value.is_boolean() { return Err(derr("invalid_argument", "telemetry.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 14 December 2026: stale queued messages, and deleting settled
    // conversations. Both are desktop preferences, validated in storage too so
    // a backup import agrees.
    if matches!(k, "queue.staleDiscard.enabled" | "settled.autoDelete.enabled") && !value.is_boolean() {
        return Err(derr("invalid_argument", &format!("{k} requires a JSON boolean"), StatusCode::BAD_REQUEST));
    }
    if k == "queue.staleDiscard.afterHours" && !value.as_u64().is_some_and(|hours| (1..=720).contains(&hours)) {
        return Err(derr("invalid_argument", "queue.staleDiscard.afterHours requires an integer between 1 and 720", StatusCode::BAD_REQUEST));
    }
    if k == "settled.autoDelete.afterHours" && !value.as_u64().is_some_and(|hours| (1..=8_760).contains(&hours)) {
        return Err(derr("invalid_argument", "settled.autoDelete.afterHours requires an integer between 1 and 8760", StatusCode::BAD_REQUEST));
    }
    // 29 December 2026: clearing old tool output is the owner's choice; 0 keeps
    // it for ever (the default, so nothing is removed unless asked).
    if k == "storage.toolOutputDays" && !matches!(value.as_u64(), Some(0 | 7 | 30 | 90)) {
        return Err(derr("invalid_argument", "storage.toolOutputDays must be 0 (keep for ever), 7, 30 or 90", StatusCode::BAD_REQUEST));
    }
    // The lane list's shape lives in storage, so a backup restore and this path agree.
    if k == "orchestrator.lanes" {
        return retinue_storage::validate_lanes(value).map_err(|_| derr("invalid_argument", "orchestrator.lanes must be {\"version\":1,\"lanes\":[...]}: at most 20 lanes, each an employee or a coding agent with a model", StatusCode::BAD_REQUEST));
    }
    // 10 December 2026: the models the owner switched off, per provider. The
    // value is a JSON string of `{ "<provider>": ["<modelId>", ...] }`; the
    // catalogue is never filtered, `runtime.models` only marks the rows.
    if k == "models.hidden" && !valid_hidden_models(value) {
        return Err(derr("invalid_argument", "models.hidden must be a JSON string of {\"<provider>\": [\"<modelId>\", ...]}: provider ids are 1 to 40 lowercase letters, digits or hyphens, model ids are 1 to 200 characters, and at most 500 model ids in all", StatusCode::BAD_REQUEST));
    }
    if k == "appearance.style" && !value.as_str().is_some_and(|v| ["haze", "stone"].contains(&v)) { return Err(derr("invalid_argument", "appearance.style must be haze or stone", StatusCode::BAD_REQUEST)); }
    if k == "appearance.wallpaper" && !value.as_str().is_some_and(|v| ["lake", "dusk", "bloom", "sand", "custom"].contains(&v)) { return Err(derr("invalid_argument", "appearance.wallpaper must be lake, dusk, bloom, sand or custom", StatusCode::BAD_REQUEST)); }
    if k == "appearance.glass" && !value.as_str().is_some_and(|v| ["solid", "balanced", "clear"].contains(&v)) { return Err(derr("invalid_argument", "appearance.glass must be solid, balanced or clear", StatusCode::BAD_REQUEST)); }
    // 10 December 2026: an installed font is stored as its family name, so a bundled id and a family both pass.
    if matches!(k, "appearance.font" | "appearance.monoFont" | "appearance.headingFont") && !value.as_str().is_some_and(retinue_storage::valid_font_setting) { return Err(derr("invalid_argument", "appearance.font, appearance.monoFont and appearance.headingFont must be empty, a bundled font id, or an installed font family name (maximum 80 characters)", StatusCode::BAD_REQUEST)); }
    if k == "appearance.accent" && !value.as_str().is_some_and(|v| v.is_empty() || is_accent_hex(v)) { return Err(derr("invalid_argument", "appearance.accent must be empty or a #rrggbb hex colour", StatusCode::BAD_REQUEST)); }
    // 15 December 2026: the pool of loaders "Random each prompt" draws from. The
    // ten loaders before 14 December are retired, and a pool that still names one
    // drops it rather than refusing the owner's whole choice; a pool with nothing
    // known left means every loader, as the window reads it. The window's
    // `ids.ts` and storage's `THINKING_LOADER_IDS` hold the same fourteen ids.
    if k == "appearance.thinkingLoaderPool" {
        return retinue_storage::clean_thinking_loader_pool(value).ok_or_else(|| derr("invalid_argument", "appearance.thinkingLoaderPool must be a list of thinking loader ids", StatusCode::BAD_REQUEST));
    }
    if k == "diagnostics.logLevel" && !value.as_str().is_some_and(|v| ["info", "debug"].contains(&v)) { return Err(derr("invalid_argument", "diagnostics.logLevel must be info or debug", StatusCode::BAD_REQUEST)); }
    let mut stored = value.clone();
    if k == "appearance.accent" { stored = json!(value.as_str().unwrap_or("").to_ascii_lowercase()); }
    if k == "profile.about" {
        if !value.is_string() { return Err(derr("invalid_argument", "profile.about requires a string of at most 1500 characters", StatusCode::BAD_REQUEST)); }
        match memory::validate_about(value) {
            Ok(trimmed) => stored = json!(trimmed),
            Err(message) => return Err(derr("invalid_argument", &message, StatusCode::BAD_REQUEST)),
        }
    }
    // A hidden list is stored in canonical form, so two writes of the same set
    // compare equal and do not announce a change.
    if k == "models.hidden" {
        if let Some(parsed) = value.as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok()) { stored = json!(parsed.to_string()); }
    }
    if k == "retry.maxWaitSecs" && value.as_u64().is_none_or(|secs| secs > 86_400) { return Err(derr("invalid_argument", "retry.maxWaitSecs requires an integer between 0 and 86400", StatusCode::BAD_REQUEST)); }
    // Phase 3: the folder the clone dialog last used. Machine-specific, so it never travels.
    if k == "projects.folder" && !value.as_str().is_some_and(|path| path.is_empty() || (path.len() <= 1_024 && std::path::Path::new(path).is_absolute() && !path.contains('\0'))) {
        return Err(derr("invalid_argument", "projects.folder must be empty or an absolute folder path", StatusCode::BAD_REQUEST));
    }
    // 17 November 2026: projects on this machine, started from one of the owner's paired devices. The
    // switch is off unless the owner turned it on, and the base folder is a folder on this machine,
    // so neither travels in a backup.
    if k == project_share::SETTING_ENABLED && !value.is_boolean() { return Err(derr("invalid_argument", "projects.devices.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == project_share::SETTING_FOLDER && !value.as_str().is_some_and(|path| path.is_empty() || (path.len() <= 1_024 && std::path::Path::new(path).is_absolute() && !path.contains('\0'))) {
        return Err(derr("invalid_argument", "projects.devices.folder must be empty or an absolute folder path", StatusCode::BAD_REQUEST));
    }
    if k == "claude.enableWorkflows" && !value.is_boolean() { return Err(derr("invalid_argument", "claude.enableWorkflows requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "permissions.default_mode" && !value.as_str().is_some_and(|v| ["ask", "auto", "accept_edits", "bypass"].contains(&v)) { return Err(derr("invalid_argument", "permissions.default_mode must be ask, auto, accept_edits or bypass", StatusCode::BAD_REQUEST)); }
    if k == "automations.paused" && !value.is_boolean() { return Err(derr("invalid_argument", "automations.paused requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 17 November 2026 (report 09, idea 6): context blocks before the owner's
    // words. Desktop only (not in `tiers.json`'s `settingsAllowlist`), off by
    // default, and travelling in a backup like any other preference.
    if k == "prompts.contextFirst" && !value.is_boolean() { return Err(derr("invalid_argument", "prompts.contextFirst requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 21 November 2026: the composer's greyed follow-up suggestion. Desktop only
    // (not in `tiers.json`'s `settingsAllowlist`), on by default, and travelling
    // in a backup like any other preference.
    if k == "chat.followUpSuggestions" && !value.is_boolean() { return Err(derr("invalid_argument", "chat.followUpSuggestions requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 14 December 2026: the one bounded continuation after an empty turn. On by
    // default; a desktop preference that travels in a backup like the others.
    if k == "turns.continueEmpty" && !value.is_boolean() { return Err(derr("invalid_argument", "turns.continueEmpty requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 3 December 2026: the standing to-do instruction every bot is given. Desktop
    // only (not in `tiers.json`'s `settingsAllowlist`), on by default, and
    // travelling in a backup like any other preference.
    if k == "agents.todoInstruction" && !value.is_boolean() { return Err(derr("invalid_argument", "agents.todoInstruction requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 21 November 2026: the install choice per provider, and its "keep this one up
    // to date" switch. The consent record is the installer's alone.
    // `agents.todoInstruction` is an owner preference, not an install key, so it
    // never reaches the installer's validator.
    if k.starts_with("agents.") && k != "agents.todoInstruction" { agent_install::validate_setting(k, value)?; }
    if k == "delegation.paused" && !value.is_boolean() { return Err(derr("invalid_argument", "delegation.paused requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "companion.focusMode" && !value.is_boolean() { return Err(derr("invalid_argument", "companion.focusMode requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "companion.positions" && !valid_companion_positions(value) { return Err(derr("invalid_argument", "companion.positions must map at most 8 display names to {x,y} numbers", StatusCode::BAD_REQUEST)); }
    if k == "questions.expirySecs" && !value.as_i64().is_some_and(|secs| (1_800..=604_800).contains(&secs)) { return Err(derr("invalid_argument", "questions.expirySecs requires an integer between 1800 and 604800", StatusCode::BAD_REQUEST)); }
    if k == "runtimes.disabled" && !valid_disabled_runtimes(value) { return Err(derr("invalid_argument", "runtimes.disabled must be an array of up to 32 provider or runtime ids", StatusCode::BAD_REQUEST)); }
    // Claude Code, Codex and OpenCode are always on (11 November 2026): the
    // provider-level switch cannot turn them off, so a write that names one is
    // refused rather than silently ignored. One installed copy is still its own
    // runtime id, which the per-install switch uses.
    if k == "runtimes.disabled" {
        if let Some(main) = provider_gate::main_provider_named(value) {
            return Err(derr("invalid_argument", &format!("{} is always on and cannot be turned off. Turn off one installed copy instead.", retinue_runtime::provider_display_name(main)), StatusCode::BAD_REQUEST));
        }
    }
    if k == "usage.readCliSignIns" && !value.is_boolean() { return Err(derr("invalid_argument", "usage.readCliSignIns requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // Phase C: the owner's own computer. Off by default; on only with the owner's
    // deliberate choice, and the deny-list beside it.
    if k == "experimental.ownerComputer" && !value.is_boolean() { return Err(derr("invalid_argument", "experimental.ownerComputer requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "ownerComputer.denyList" && !owner_computer::valid_deny_list(value) { return Err(derr("invalid_argument", "ownerComputer.denyList must hold at most 40 entries of 1 to 64 characters each", StatusCode::BAD_REQUEST)); }
    if k == "composer.sendShortcut" && !valid_send_shortcut(value) { return Err(derr("invalid_argument", "composer.sendShortcut must be enter, ctrl+enter or shift+enter", StatusCode::BAD_REQUEST)); }
    if k == "shortcuts.bindings" && !valid_shortcut_bindings(value) { return Err(derr("invalid_argument", "shortcuts.bindings must map at most 40 action ids to a printable ASCII shortcut of up to 40 characters, or null", StatusCode::BAD_REQUEST)); }
    if k == "automations.maxConcurrent" && !value.as_u64().is_some_and(|count| (1..=3).contains(&count)) { return Err(derr("invalid_argument", "automations.maxConcurrent requires an integer between 1 and 3", StatusCode::BAD_REQUEST)); }
    if k == "task.concurrency.max" && !value.as_u64().is_some_and(|count| (1..=3).contains(&count)) { return Err(derr("invalid_argument", "task.concurrency.max requires an integer between 1 and 3", StatusCode::BAD_REQUEST)); }
    if k == "task.globalPaused" && !value.is_boolean() { return Err(derr("invalid_argument", "task.globalPaused requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // FIX39 item 18: "Bots working at once" — the only concurrency limit, since
    // the per-bot cap was removed. Default 4, range 1–16.
    if k == "concurrency.botsAtOnce" && !value.as_u64().is_some_and(|count| (1..=16).contains(&count)) { return Err(derr("invalid_argument", "concurrency.botsAtOnce requires an integer between 1 and 16", StatusCode::BAD_REQUEST)); }
    if k.to_ascii_lowercase().contains("token") || k.to_ascii_lowercase().contains("secret") || k.to_ascii_lowercase().contains("password") {
        return Err(derr("invalid_argument", "credential material cannot be stored as a setting", StatusCode::BAD_REQUEST));
    }
    Ok(stored)
}

/// A `#rrggbb` colour, as accepted for `appearance.accent`.
pub(crate) fn is_accent_hex(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// `models.hidden`: a JSON string of `{ "<provider>": ["<modelId>", ...] }`.
/// A provider id is 1 to 40 lowercase letters, digits or hyphens (the runtime's
/// provider ids); a model id is 1 to 200 characters without control characters;
/// 500 model ids are accepted across every provider. `{}` hides nothing. The
/// storage crate holds the same rule in `validate_setting_value`.
pub(crate) fn valid_hidden_models(value: &Value) -> bool {
    let Some(parsed) = value.as_str().and_then(|raw| serde_json::from_str::<Value>(raw).ok()) else { return false; };
    let Some(providers) = parsed.as_object() else { return false; };
    let mut total = 0usize;
    for (provider, ids) in providers {
        if provider.is_empty() || provider.len() > 40 || !provider.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-') { return false; }
        let Some(ids) = ids.as_array() else { return false; };
        for id in ids {
            let Some(id) = id.as_str() else { return false; };
            if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) { return false; }
        }
        total += ids.len();
    }
    total <= 500
}

/// The parsed `models.hidden` object, or `{}` when the setting is absent or
/// unreadable. Unreadable can only come from a database written outside
/// `settings.set`; hiding nothing is the safe default because the list only
/// ever leaves more models visible.
pub(crate) fn hidden_models(settings: &Value) -> Value {
    settings["models.hidden"].as_str()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// `composer.sendShortcut`: the three accepted choices for what sends a prompt.
pub(crate) fn valid_send_shortcut(value: &Value) -> bool {
    value.as_str().is_some_and(|choice| ["enter", "ctrl+enter", "shift+enter"].contains(&choice))
}

/// `shortcuts.bindings`: at most 40 action ids (1 to 60 of `[a-zA-Z0-9.-]`), each
/// mapped to a shortcut of up to 40 printable ASCII characters or `null` for
/// "no shortcut". Anything else is refused rather than guessed at.
pub(crate) fn valid_shortcut_bindings(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false; };
    if object.len() > 40 { return false; }
    object.iter().all(|(action, shortcut)| {
        (1..=60).contains(&action.len())
            && action.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
            && (shortcut.is_null() || shortcut.as_str().is_some_and(|text| text.len() <= 40 && text.bytes().all(|byte| (0x20..=0x7e).contains(&byte))))
    })
}

/// `companion.positions`: at most 8 display-name keys, each `{ x: number, y: number }`.
pub(crate) fn valid_companion_positions(value: &Value) -> bool {
    let Some(object) = value.as_object() else { return false; };
    if object.len() > 8 { return false; }
    object.iter().all(|(name, point)| {
        !name.is_empty()
            && name.len() <= 200
            && point.get("x").and_then(Value::as_f64).is_some()
            && point.get("y").and_then(Value::as_f64).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_projects_takes_a_time_or_always_per_project() {
        validate_setting("notifications.mutedProjects", &json!({"project-a": "always", "project-b": "2026-12-15T08:00:00.000Z"})).unwrap();
        validate_setting("notifications.mutedProjects", &json!({})).unwrap();
        for bad in [json!(["project-a"]), json!({"project-a": "soon"}), json!({"project-a": 3}), json!({"": "always"}), json!(true)] {
            assert!(validate_setting("notifications.mutedProjects", &bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn the_thinking_loader_pool_drops_retired_ids_rather_than_refusing_the_choice() {
        // The fourteen current ids pass through unchanged, in the window's order.
        assert_eq!(
            validate_setting("appearance.thinkingLoaderPool", &json!(["shape-shift", "grid", "liquid"])).unwrap(),
            json!(["liquid", "grid", "shape-shift"]),
        );
        // A pool saved before 14 December keeps what this build draws; `breathe`
        // and `pulse` are two of the ten retired loaders.
        assert_eq!(
            validate_setting("appearance.thinkingLoaderPool", &json!(["pulse", "morph-ring", "breathe"])).unwrap(),
            json!(["morph-ring"]),
            "a retired id is dropped, not refused whole",
        );
        // A pool with nothing known left means every loader, as the window reads it.
        assert_eq!(
            validate_setting("appearance.thinkingLoaderPool", &json!(["pulse", "engine-room"])).unwrap(),
            json!(retinue_storage::THINKING_LOADER_IDS),
        );
        // A value that is not a list at all is refused, because it cannot be cleaned.
        for bad in [json!("liquid"), json!(7), json!(null)] {
            let refused = validate_setting("appearance.thinkingLoaderPool", &bad).unwrap_err();
            assert_eq!(refused.1.code, "invalid_argument", "{bad}");
        }
    }

    #[test]
    fn models_hidden_accepts_the_contract_shape_and_refuses_the_rest() {
        let good = json!({"claude":["claude-fable-5"],"codex":["gpt-5.5","gpt-6-sol"]});
        let stored = validate_setting("models.hidden", &json!(good.to_string())).unwrap();
        assert_eq!(stored, json!(good.to_string()), "stored as the canonical string");
        // Whitespace and key order are normalised, so the same set compares equal.
        let pretty = " { \"codex\" : [ \"gpt-5.5\", \"gpt-6-sol\" ] , \"claude\" : [ \"claude-fable-5\" ] } ";
        assert_eq!(validate_setting("models.hidden", &json!(pretty)).unwrap(), json!(good.to_string()));
        // Empty means every model is shown; an OpenCode gateway id is a provider id.
        assert_eq!(validate_setting("models.hidden", &json!("{}")).unwrap(), json!("{}"));
        assert!(validate_setting("models.hidden", &json!("{\"opencode-go\":[]}")).is_ok());
        // 500 model ids in all is the ceiling; 501 is refused.
        let at_limit = json!({"codex": (0..500).map(|index| format!("m{index}")).collect::<Vec<_>>()}).to_string();
        assert!(validate_setting("models.hidden", &json!(at_limit)).is_ok());
        let over = json!({"codex": (0..250).map(|index| format!("m{index}")).collect::<Vec<_>>(), "claude": (0..251).map(|index| format!("c{index}")).collect::<Vec<_>>()}).to_string();
        assert_eq!(validate_setting("models.hidden", &json!(over)).unwrap_err().1.code, "invalid_argument");
        // A 200-character model id is the ceiling.
        let long_ok = json!({"codex": ["x".repeat(200)]}).to_string();
        assert!(validate_setting("models.hidden", &json!(long_ok)).is_ok());
        let long_provider = json!(format!("{{\"{}\":[\"gpt-5.5\"]}}", "a".repeat(41)));
        for bad in [
            json!({}),                                              // the value must be a JSON string
            json!("not json"),
            json!("[]"),
            json!("{\"Codex\":[\"gpt-5.5\"]}"),                    // provider ids are lowercase
            json!("{\"bad provider\":[\"gpt-5.5\"]}"),             // and contain no spaces
            json!("{\"codex\":\"gpt-5.5\"}"),                      // each provider maps to an array
            json!("{\"codex\":[1]}"),
            json!("{\"codex\":[\"\"]}"),
            json!("{\"codex\":[\"x\".repeat(201)]}"),
            json!("{\"codex\":[\"a\\u0000b\"]}"),                  // no control characters
            long_provider,                                         // provider id at most 40
        ] {
            let refused = validate_setting("models.hidden", &bad).unwrap_err();
            assert_eq!(refused.1.code, "invalid_argument", "{bad}");
        }
        // An absent or unreadable stored value hides nothing.
        assert_eq!(hidden_models(&json!({})), json!({}));
        assert_eq!(hidden_models(&json!({"models.hidden": "{not json"})), json!({}));
        assert_eq!(hidden_models(&json!({"models.hidden": good.to_string()})), good);
    }
}
