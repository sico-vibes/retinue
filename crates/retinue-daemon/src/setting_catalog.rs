//! The catalogue of settings an agent may read and change (14 December 2026).
//!
//! `settings.set` accepts any key the window writes, through the daemon's own
//! `validate_setting`. This module adds the part an agent needs to *find* a
//! setting: its page, one plain sentence, its type, and the choices or range.
//! `list_settings` (owner level, `external.rs`) reports these; `retinue_call
//! settings.set` still goes through the router's validation.
//!
//! Three groups are not settable by an agent, and [guard] says which: the
//! Retinue MCP's own switches (`mcp.*`), the default permission mode, and the
//! owner's computer. Settings that move through their own RPC family
//! (`remote.*`, `web.*`, `machine.*`, `channel.*`, `telemetry.*`,
//! `external.webhook.*`, `proposal.autoMerge.*`, `orchestrator.lanes.*`) are not
//! in this catalogue: their rows are in `agent_actions.json` and they are called
//! by method, not by a settings key.

use serde_json::{json, Value};

/// One setting the window writes through `settings.set`.
pub(crate) struct Spec {
    pub key: &'static str,
    pub page: &'static str,
    pub description: &'static str,
    pub kind: Kind,
}

/// The value shape, which is also what `list_settings` reports.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Bool,
    Int { min: i64, max: i64 },
    Number,
    Choice(&'static [&'static str]),
    Text { max: usize, allow_empty: bool },
    /// A JSON value whose shape is described in one sentence.
    Json(&'static str),
    List,
    Map,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::Bool => "boolean",
            Kind::Int { .. } => "integer",
            Kind::Number => "number",
            Kind::Choice(_) => "choice",
            Kind::Text { .. } => "text",
            Kind::Json(_) => "json",
            Kind::List => "array",
            Kind::Map => "object",
        }
    }

    /// The extra fields for one `list_settings` row: choices, range, or shape.
    pub(crate) fn describe(self, row: &mut Value) {
        match self {
            Kind::Int { min, max } => { row["min"] = json!(min); row["max"] = json!(max); }
            Kind::Choice(choices) => row["choices"] = json!(choices),
            Kind::Text { max, allow_empty } => { row["maxLength"] = json!(max); row["allowEmpty"] = json!(allow_empty); }
            Kind::Json(shape) => row["shape"] = json!(shape),
            _ => {}
        }
    }
}

/// Why an agent may not write one setting. The window keeps writing all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guard {
    /// The Retinue MCP's own switches: tier, Full access, deletion policy.
    Mcp,
    /// Every bot's default approval mode.
    DefaultMode,
    /// The owner's own computer, its switch and its deny list.
    OwnerComputer,
    /// Whether anything leaves this computer for telemetry (owner, 26 December 2026).
    Telemetry,
}

pub(crate) fn guard(key: &str) -> Option<Guard> {
    if key.starts_with("mcp.") { return Some(Guard::Mcp); }
    if key == "permissions.default_mode" { return Some(Guard::DefaultMode); }
    if key == "experimental.ownerComputer" || key.starts_with("ownerComputer.") { return Some(Guard::OwnerComputer); }
    if key.starts_with("telemetry.") { return Some(Guard::Telemetry); }
    None
}

const TRANSCRIPTION_ENGINES: &[&str] = &["local", "automatic", "cloud"];
const ICON_PACKS: &[&str] = &["lucide", "kubai-color", "kubai-line", "phosphor", "tabler", "iconoir", "hugeicons"];
/// The navigation pack may be empty, which follows the window's pack.
const ICON_PACKS_NAV: &[&str] = &["", "lucide", "kubai-color", "kubai-line", "phosphor", "tabler", "iconoir", "hugeicons"];
const ICON_COLORS: &[&str] = &["accent", "ink", "multi"];
const MOTION: &[&str] = &["reduced", "slow", "default", "fast"];
const THEMES: &[&str] = &["system", "light", "dark"];
const LOOKS: &[&str] = &["haze", "stone"];
const TEXT_SIZES: &[&str] = &["small", "default", "large", "larger"];
const DENSITIES: &[&str] = &["compact", "default", "roomy"];
/// The main window's layouts (22 December 2026): the classic window or the desk.
const LAYOUTS: &[&str] = &["classic", "desk"];
const SEND_SHORTCUTS: &[&str] = &["enter", "ctrl+enter", "shift+enter"];
const BUSY_SEND: &[&str] = &["steer", "queue"];
/// The thinking loader modes (owner, 11 December 2026): follow, random or off.
const THINKING_LOADER_MODES: &[&str] = &["follow", "random", "off"];
const START_POSITIONS: &[&str] = &["launch", "last"];
const WALLPAPERS: &[&str] = &["lake", "dusk", "bloom", "sand", "custom"];
const GLASS: &[&str] = &["solid", "balanced", "clear"];
const LOG_LEVELS: &[&str] = &["info", "debug"];
const INSTALL_MODES: &[&str] = &["adopt", "manage"];

/// Every setting the window writes through `settings.set`, by page. The list is
/// sorted by key, so `list_settings` and its tests read the same order.
static SPECS: &[Spec] = &[
    // Appearance
    Spec { key: "appearance.accent", page: "Appearance", description: "The accent colour: a #rrggbb value, or empty for the look's own.", kind: Kind::Text { max: 7, allow_empty: true } },
    Spec { key: "appearance.corners", page: "Appearance", description: "The corner size: a preset (round, soft, sharp, flat) or a pixel radius from 0 to 24.", kind: Kind::Json("a preset name or an integer 0-24") },
    Spec { key: "appearance.density", page: "Appearance", description: "How tightly rows sit: compact, default or roomy.", kind: Kind::Choice(DENSITIES) },
    Spec { key: "appearance.font", page: "Appearance", description: "The interface font: a bundled font id, an installed family name, or empty.", kind: Kind::Text { max: 80, allow_empty: true } },
    Spec { key: "appearance.glass", page: "Appearance", description: "The retired glass level: solid, balanced or clear.", kind: Kind::Choice(GLASS) },
    Spec { key: "appearance.headingFont", page: "Appearance", description: "The heading font paired with the interface font.", kind: Kind::Text { max: 80, allow_empty: true } },
    Spec { key: "appearance.iconColor", page: "Appearance", description: "How coloured icons are inked: accent (the accent colour), ink (the text colour) or multi (each icon its own colour by meaning).", kind: Kind::Choice(ICON_COLORS) },
    Spec { key: "appearance.iconPack", page: "Appearance", description: "The icon pack for the window: lucide, kubai-color, kubai-line, phosphor, tabler, iconoir or hugeicons.", kind: Kind::Choice(ICON_PACKS) },
    Spec { key: "appearance.iconPackNav", page: "Appearance", description: "The icon pack for the sidebar and navigation, or empty to follow the window's pack.", kind: Kind::Choice(ICON_PACKS_NAV) },
    Spec { key: "appearance.layout", page: "Appearance", description: "The main window's layout: classic (the default) or desk.", kind: Kind::Choice(LAYOUTS) },
    Spec { key: "appearance.monoFont", page: "Appearance", description: "The code font: a bundled font id, an installed family name, or empty.", kind: Kind::Text { max: 80, allow_empty: true } },
    Spec { key: "appearance.motion", page: "Appearance", description: "The window's motion speed: reduced, slow, default or fast. Reduced also follows the system's setting.", kind: Kind::Choice(MOTION) },
    Spec { key: "appearance.style", page: "Appearance", description: "The look: haze or stone.", kind: Kind::Choice(LOOKS) },
    Spec { key: "appearance.textSize", page: "Appearance", description: "The text size: small, default, large or larger.", kind: Kind::Choice(TEXT_SIZES) },
    Spec { key: "appearance.theme", page: "Appearance", description: "Light, dark, or follow the system.", kind: Kind::Choice(THEMES) },
    Spec { key: "appearance.themePack", page: "Appearance", description: "The id of the installed theme that is applied, or empty for the look alone.", kind: Kind::Text { max: 40, allow_empty: true } },
    Spec { key: "appearance.themes", page: "Appearance", description: "The installed `retinue-theme` packages, as data (12 at most, 512 KB in all).", kind: Kind::List },
    Spec { key: "appearance.thinkingLoaderPool", page: "Appearance", description: "Which of the fourteen thinking loaders \"Random each prompt\" draws from, in the window's order; a retired id is dropped.", kind: Kind::List },
    Spec { key: "appearance.thinkingLoaders", page: "Appearance", description: "The thinking loader style: follow the agent, a random one each prompt, or off.", kind: Kind::Choice(THINKING_LOADER_MODES) },
    Spec { key: "appearance.wallpaper", page: "Appearance", description: "The retired Haze wallpaper: lake, dusk, bloom, sand or custom.", kind: Kind::Choice(WALLPAPERS) },
    // General
    Spec { key: "concurrency.botsAtOnce", page: "General", description: "How many employee conversations run at once.", kind: Kind::Int { min: 1, max: 16 } },
    Spec { key: "editorArgs", page: "General", description: "The editor's arguments as a JSON array of strings; {file} and {project} are replaced.", kind: Kind::List },
    Spec { key: "editorExecutable", page: "General", description: "The program that opens a file from the window; empty uses Notepad.", kind: Kind::Text { max: 1024, allow_empty: true } },
    Spec { key: "experimental.approvalBadge", page: "General", description: "Show waiting approvals on the taskbar and tray.", kind: Kind::Bool },
    Spec { key: "experimental.autoRetry", page: "General", description: "Retry a temporary failure up to three times with 'Please continue.'", kind: Kind::Bool },
    Spec { key: "experimental.retinue", page: "General", description: "The Retinue experiment switch the window reads.", kind: Kind::Bool },
    Spec { key: "experimental.usageBar", page: "General", description: "Show the coding agents' plan limits at the foot of the sidebar.", kind: Kind::Bool },
    Spec { key: "experimental.usageTipDismissals", page: "General", description: "The usage tips the owner dismissed.", kind: Kind::List },
    Spec { key: "experimental.usageTips", page: "General", description: "Show a notice when a coding agent reports 75%, 90% or 100% of a limit.", kind: Kind::Bool },
    Spec { key: "hints.seen", page: "General", description: "The one-time hints that have been seen.", kind: Kind::List },
    Spec { key: "notifications.enabled", page: "General", description: "Desktop notifications.", kind: Kind::Bool },
    Spec { key: "notifications.mutedProjects", page: "General", description: "Projects whose desktop notifications are muted: project id to the time the mute ends, or \"always\".", kind: Kind::Map },
    Spec { key: "onboarding.tour", page: "General", description: "The onboarding tour's progress: {version, done, step}.", kind: Kind::Map },
    Spec { key: "power.keepAwake", page: "General", description: "Keep this computer awake while employees work.", kind: Kind::Bool },
    Spec { key: "profile.about", page: "General", description: "The about-you note every employee reads.", kind: Kind::Text { max: 1500, allow_empty: true } },
    Spec { key: "profile.name", page: "General", description: "The owner's display name.", kind: Kind::Text { max: 40, allow_empty: true } },
    Spec { key: "projects.devices.enabled", page: "Machines", description: "Let paired devices start projects in a folder on this computer.", kind: Kind::Bool },
    Spec { key: "projects.devices.folder", page: "Machines", description: "The one folder paired devices may use for new projects.", kind: Kind::Text { max: 1024, allow_empty: true } },
    Spec { key: "projects.folder", page: "General", description: "The folder the clone dialog last used.", kind: Kind::Text { max: 1024, allow_empty: true } },
    Spec { key: "retry.maxWaitSecs", page: "General", description: "Stop retrying a temporary failure when the next delay would be longer than this, in seconds (0 to 86400).", kind: Kind::Int { min: 0, max: 86_400 } },
    Spec { key: "usage.readCliSignIns", page: "General", description: "Lets Retinue read the coding agents' own sign-ins for the usage bars.", kind: Kind::Bool },
    // Chat
    Spec { key: "chat.followUpSuggestions", page: "Chat", description: "Show the greyed follow-up suggestion in the composer.", kind: Kind::Bool },
    Spec { key: "chat.showThinking", page: "Chat", description: "Show the model's thinking.", kind: Kind::Bool },
    Spec { key: "composer.busySendMode", page: "Chat", description: "What sending while an employee works does: steer or queue.", kind: Kind::Choice(BUSY_SEND) },
    Spec { key: "composer.sendShortcut", page: "Chat", description: "What sends a message: enter, ctrl+enter or shift+enter.", kind: Kind::Choice(SEND_SHORTCUTS) },
    Spec { key: "experimental.activityDetails", page: "Chat", description: "Show what the coding agent did during a reply.", kind: Kind::Bool },
    Spec { key: "experimental.botLock", page: "Approvals", description: "Add Lock to an employee's right-click menu.", kind: Kind::Bool },
    Spec { key: "experimental.autoTitles", page: "Chat", description: "Name a conversation from its first prompt.", kind: Kind::Bool },
    Spec { key: "experimental.changeReview", page: "Chat", description: "Keep or revert a turn's changed files below its reply.", kind: Kind::Bool },
    Spec { key: "experimental.memory", page: "Memory", description: "Employees save and recall short notes across conversations.", kind: Kind::Bool },
    Spec { key: "experimental.messageActions", page: "Chat", description: "Reaction, Reply, Copy, Retry and Edit on a message.", kind: Kind::Bool },
    Spec { key: "experimental.resumeAfterUsageLimits", page: "General", description: "Resume a limited conversation when the provider's next window opens.", kind: Kind::Bool },
    Spec { key: "experimental.search", page: "Chat", description: "Search messages from the quick switcher.", kind: Kind::Bool },
    Spec { key: "experimental.sessionAwareness", page: "Chat", description: "Tell an employee, in a short note, who else is working in its project and which computers are online.", kind: Kind::Bool },
    Spec { key: "experimental.runtimeLogos", page: "Appearance", description: "The coding agent's logo beside each employee's name.", kind: Kind::Bool },
    Spec { key: "experimental.sidebarModel", page: "Appearance", description: "Model and effort under an employee's name while nothing is running.", kind: Kind::Bool },
    Spec { key: "queue.staleDiscard.enabled", page: "Chat", description: "Discard queued messages that wait too long.", kind: Kind::Bool },
    Spec { key: "queue.staleDiscard.afterHours", page: "Chat", description: "How many hours a queued message may wait before it is discarded.", kind: Kind::Int { min: 1, max: 720 } },
    Spec { key: "experimental.shortcuts", page: "Keyboard", description: "The shortcut list on Ctrl+/.", kind: Kind::Bool },
    Spec { key: "experimental.undo", page: "Chat", description: "Eight seconds to undo archiving an employee or deleting a conversation.", kind: Kind::Bool },
    Spec { key: "memory.sharedAgentWrites", page: "Memory", description: "Let employees write memory notes other employees can read.", kind: Kind::Bool },
    Spec { key: "prompts.contextFirst", page: "Chat", description: "Send the conversation's context before the owner's message.", kind: Kind::Bool },
    Spec { key: "turns.continueEmpty", page: "Chat", description: "Continue a turn that ended with no reply and no tool call once, asking the employee to continue or say what is blocking it.", kind: Kind::Bool },
    Spec { key: "skills.enabled", page: "Skills", description: "Turn the shared skill pool on for every employee.", kind: Kind::Bool },
    // Speech
    Spec { key: "speech.cloud.consent", page: "Speech", description: "The owner's consent to cloud dictation, when automatic falls back to it.", kind: Kind::Bool },
    Spec { key: "speech.cloud.consentAt", page: "Speech", description: "When the cloud-dictation consent was given, or null.", kind: Kind::Text { max: 80, allow_empty: true } },
    Spec { key: "speech.enabled", page: "Speech", description: "Dictation.", kind: Kind::Bool },
    Spec { key: "speech.engine", page: "Speech", description: "The dictation transcription engine: local, automatic (local, then cloud) or cloud.", kind: Kind::Choice(TRANSCRIPTION_ENGINES) },
    Spec { key: "speech.model", page: "Speech", description: "The on-device dictation model id.", kind: Kind::Text { max: 200, allow_empty: true } },
    // Keyboard
    Spec { key: "shortcuts.bindings", page: "Keyboard", description: "The owner's shortcut bindings: action ids mapped to a key string or null.", kind: Kind::Map },
    // Companion
    Spec { key: "companion.focusMode", page: "Companion", description: "Quiet the companion until an approval or question needs the owner.", kind: Kind::Bool },
    Spec { key: "companion.hotkey", page: "Companion", description: "The show/hide shortcut for the companion.", kind: Kind::Bool },
    Spec { key: "companion.openAtStartup", page: "Companion", description: "Open the companion when Retinue starts.", kind: Kind::Bool },
    Spec { key: "companion.pinnedBlobs", page: "Companion", description: "The employees pinned in the companion.", kind: Kind::List },
    Spec { key: "companion.positions", page: "Companion", description: "The companion's last position per display: {display: {x, y}}.", kind: Kind::Map },
    Spec { key: "companion.soundVolume", page: "Companion", description: "The companion's sound volume, 0 to 1.", kind: Kind::Number },
    Spec { key: "companion.soundsEnabled", page: "Companion", description: "The companion's sound cues.", kind: Kind::Bool },
    Spec { key: "companion.startPosition", page: "Companion", description: "Where the companion starts: centre near the bottom (launch) or where it was left (last).", kind: Kind::Choice(START_POSITIONS) },
    // Agents
    Spec { key: "agents.todoInstruction", page: "Agents", description: "Give every employee the standing to-do instruction.", kind: Kind::Bool },
    Spec { key: "claude.enableWorkflows", page: "Agents", description: "Claude Code's dynamic workflows and Ultracode.", kind: Kind::Bool },
    Spec { key: "runtimes.disabled", page: "Providers", description: "The providers or installed copies that are switched off.", kind: Kind::List },
    Spec { key: "agents.claude.mode", page: "Agents", description: "Claude Code's install choice: adopt the CLI found here, or manage Retinue's own copy.", kind: Kind::Choice(INSTALL_MODES) },
    Spec { key: "agents.claude.autoUpdate", page: "Agents", description: "Keep Claude Code's managed copy up to date.", kind: Kind::Bool },
    Spec { key: "agents.codex.mode", page: "Agents", description: "Codex's install choice: adopt or manage.", kind: Kind::Choice(INSTALL_MODES) },
    Spec { key: "agents.codex.autoUpdate", page: "Agents", description: "Keep Codex's managed copy up to date.", kind: Kind::Bool },
    Spec { key: "agents.opencode.mode", page: "Agents", description: "OpenCode's install choice: adopt or manage.", kind: Kind::Choice(INSTALL_MODES) },
    Spec { key: "agents.opencode.autoUpdate", page: "Agents", description: "Keep OpenCode's managed copy up to date.", kind: Kind::Bool },
    Spec { key: "agents.grok.mode", page: "Agents", description: "Grok Build's install choice: adopt or manage.", kind: Kind::Choice(INSTALL_MODES) },
    Spec { key: "agents.grok.autoUpdate", page: "Agents", description: "Keep Grok Build's managed copy up to date.", kind: Kind::Bool },
    Spec { key: "agents.antigravity.mode", page: "Agents", description: "Antigravity's install choice: adopt or manage.", kind: Kind::Choice(INSTALL_MODES) },
    Spec { key: "agents.antigravity.autoUpdate", page: "Agents", description: "Keep Antigravity's managed copy up to date.", kind: Kind::Bool },
    Spec { key: "exec_gate.claude.steer", page: "Chat", description: "Allow steering a running Claude Code turn.", kind: Kind::Bool },
    Spec { key: "exec_gate.codex.steer", page: "Chat", description: "Allow steering a running Codex turn.", kind: Kind::Bool },
    Spec { key: "exec_gate.opencode.steer", page: "Chat", description: "Allow steering a running OpenCode turn.", kind: Kind::Bool },
    Spec { key: "models.hidden", page: "Agents", description: "The models the owner hid, as a JSON string of {provider: [modelId]}.", kind: Kind::Json("a JSON string of {\"<provider>\": [\"<modelId>\"]}") },
    // Automations
    Spec { key: "automations.maxConcurrent", page: "Automations", description: "How many scheduled runs may run at once.", kind: Kind::Int { min: 1, max: 3 } },
    Spec { key: "automations.paused", page: "Automations", description: "Pause every scheduled run.", kind: Kind::Bool },
    Spec { key: "task.concurrency.max", page: "Tasks", description: "How many task runs may run at once.", kind: Kind::Int { min: 1, max: 3 } },
    Spec { key: "task.globalPaused", page: "Tasks", description: "Pause every task run.", kind: Kind::Bool },
    // Manager, diagnostics and questions
    Spec { key: "delegation.paused", page: "Manager", description: "Pause new hand-offs from the CEO.", kind: Kind::Bool },
    Spec { key: "diagnostics.logLevel", page: "Health", description: "The log level: info or debug.", kind: Kind::Choice(LOG_LEVELS) },
    Spec { key: "questions.expirySecs", page: "General", description: "How long a question waits for an answer, in seconds (1800 to 604800).", kind: Kind::Int { min: 1_800, max: 604_800 } },
];

pub(crate) fn specs() -> &'static [Spec] {
    SPECS
}

/// Whether any string anywhere in `value` looks like a credential: a known token
/// prefix, or a long unbroken base64/hex-like run. `list_settings` and an agent's
/// `settings.get` hide the whole value when one does.
pub(crate) fn looks_like_credential(value: &Value) -> bool {
    const PREFIXES: [&str; 11] = ["sk-", "sk_", "ghp_", "github_pat_", "xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", "AKIA", "gho_"];
    fn text_like(text: &str) -> bool {
        if text.len() < 20 { return false; }
        if PREFIXES.iter().any(|prefix| text.contains(prefix)) { return true; }
        // A JWT or a long opaque run: at least 40 characters, no spaces, only
        // base64/hex-ish characters. A sentence or a path has spaces or slashes.
        text.len() >= 40 && !text.contains(' ') && text.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-' | '.'))
    }
    match value {
        Value::String(text) => text_like(text),
        Value::Array(items) => items.iter().any(looks_like_credential),
        Value::Object(map) => map.values().any(looks_like_credential),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_catalogue_has_unique_keys_pages_and_descriptions() {
        let mut seen = std::collections::HashSet::new();
        for spec in specs() {
            assert!(seen.insert(spec.key), "duplicate setting {}", spec.key);
            assert!(!spec.description.trim().is_empty(), "{} has no description", spec.key);
            assert!(!spec.page.trim().is_empty(), "{} has no page", spec.key);
        }
        assert!(specs().len() > 80, "only {} settings in the catalogue", specs().len());
    }

    #[test]
    fn settings_guards_cover_reach_and_the_owner_computer() {
        assert_eq!(guard("mcp.allowDeletionWithoutAsking"), Some(Guard::Mcp));
        assert_eq!(guard("mcp.external.tier"), Some(Guard::Mcp));
        assert_eq!(guard("permissions.default_mode"), Some(Guard::DefaultMode));
        assert_eq!(guard("experimental.ownerComputer"), Some(Guard::OwnerComputer));
        assert_eq!(guard("ownerComputer.denyList"), Some(Guard::OwnerComputer));
        assert_eq!(guard("appearance.motion"), None);
    }

    #[test]
    fn appearance_icon_settings_offer_the_new_packs_and_colours() {
        let icon_color = specs().iter().find(|spec| spec.key == "appearance.iconColor").expect("appearance.iconColor is in the catalogue");
        assert_eq!(icon_color.page, "Appearance");
        match icon_color.kind {
            Kind::Choice(choices) => assert_eq!(choices, &["accent", "ink", "multi"]),
            _ => panic!("appearance.iconColor must be a choice"),
        }
        for key in ["appearance.iconPack", "appearance.iconPackNav"] {
            let spec = specs().iter().find(|spec| spec.key == key).unwrap();
            match spec.kind {
                Kind::Choice(choices) => {
                    assert!(choices.contains(&"iconoir"), "{key} offers iconoir");
                    assert!(choices.contains(&"hugeicons"), "{key} offers hugeicons");
                }
                _ => panic!("{key} must be a choice"),
            }
        }
    }

    #[test]
    fn the_thinking_loader_settings_name_their_choices() {
        // 15 December 2026: an agent can find the mode and the pool, and the mode
        // is one of the three the window offers rather than free text.
        let loaders = specs().iter().find(|spec| spec.key == "appearance.thinkingLoaders").expect("appearance.thinkingLoaders is in the catalogue");
        match loaders.kind {
            Kind::Choice(choices) => assert_eq!(choices, &["follow", "random", "off"]),
            _ => panic!("appearance.thinkingLoaders must be a choice"),
        }
        let pool = specs().iter().find(|spec| spec.key == "appearance.thinkingLoaderPool").expect("appearance.thinkingLoaderPool is in the catalogue");
        assert_eq!(pool.kind.label(), "array");
    }

    #[test]
    fn settings_credential_shaped_values_are_spotted() {
        for bad in [
            json!("sk-abcdefghijklmnopqrstuvwx"),
            json!("ghp_0123456789abcdefghijklmnop"),
            json!(["fine", "xoxb-0123456789abcdef"]),
            json!({"nested": {"value": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}),
        ] {
            assert!(looks_like_credential(&bad), "{bad}");
        }
        for good in [json!(""), json!("British English"), json!("C:\\Users\\me\\projects"), json!({"x": 1, "y": 2}), json!(["short", "hint"])] {
            assert!(!looks_like_credential(&good), "{good}");
        }
    }
}

