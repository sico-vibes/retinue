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
    if k == "memory.sharedAgentWrites" && !value.is_boolean() { return Err(derr("invalid_argument", "memory.sharedAgentWrites requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "skills.enabled" && !value.is_boolean() { return Err(derr("invalid_argument", "skills.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    if k == "conversations.autoTitle" && !value.is_boolean() { return Err(derr("invalid_argument", "conversations.autoTitle requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 28 November 2026 (orchestration): whether the window shows the model's thinking.
    if k == "chat.showThinking" && !value.is_boolean() { return Err(derr("invalid_argument", "chat.showThinking requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // 12 December 2026: the opt-in telemetry switch. Off unless the owner turns
    // it on; never from a remote device, chat or Full access.
    if k == "telemetry.enabled" && !value.is_boolean() { return Err(derr("invalid_argument", "telemetry.enabled requires a JSON boolean", StatusCode::BAD_REQUEST)); }
    // The lane list's shape lives in storage, so a backup restore and this path agree.
    if k == "orchestrator.lanes" {
        return retinue_storage::validate_lanes(value).map_err(|_| derr("invalid_argument", "orchestrator.lanes must be {\"version\":1,\"lanes\":[...]}: at most 20 lanes, each an employee or a coding agent with a model", StatusCode::BAD_REQUEST));
    }
    if k == "appearance.style" && !value.as_str().is_some_and(|v| ["haze", "stone"].contains(&v)) { return Err(derr("invalid_argument", "appearance.style must be haze or stone", StatusCode::BAD_REQUEST)); }
    if k == "appearance.wallpaper" && !value.as_str().is_some_and(|v| ["lake", "dusk", "bloom", "sand", "custom"].contains(&v)) { return Err(derr("invalid_argument", "appearance.wallpaper must be lake, dusk, bloom, sand or custom", StatusCode::BAD_REQUEST)); }
    if k == "appearance.glass" && !value.as_str().is_some_and(|v| ["solid", "balanced", "clear"].contains(&v)) { return Err(derr("invalid_argument", "appearance.glass must be solid, balanced or clear", StatusCode::BAD_REQUEST)); }
    if matches!(k, "appearance.font" | "appearance.monoFont") && !value.as_str().is_some_and(|v| v.is_empty() || (v.len() <= 40 && v.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))) { return Err(derr("invalid_argument", "appearance.font and appearance.monoFont must be empty or lowercase letters, digits and hyphens (maximum 40 characters)", StatusCode::BAD_REQUEST)); }
    if k == "appearance.accent" && !value.as_str().is_some_and(|v| v.is_empty() || is_accent_hex(v)) { return Err(derr("invalid_argument", "appearance.accent must be empty or a #rrggbb hex colour", StatusCode::BAD_REQUEST)); }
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
