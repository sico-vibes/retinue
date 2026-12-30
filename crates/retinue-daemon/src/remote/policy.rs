//! The remote policy, in Rust.
//!
//! This is the Rust port of `apps/desktop/src/remote/remoteTiers.ts`. The data
//! itself is the single file `apps/desktop/src/remote/tiers.json`, embedded
//! here with `include_str!` and read by TypeScript through a JSON import, so
//! there is one copy and the Rust and TypeScript readings cannot drift. The
//! behaviour of both is pinned by the shared golden fixtures in
//! `apps/desktop/src/remote/fixtures/policy-goldens.json`, run by `cargo test`
//! here and by Vitest on the TypeScript side.
//!
//! Semantics mirror the TypeScript module exactly: [rule_for] resolves an exact
//! rule first and otherwise the longest `family.*` prefix, [authorize] applies
//! the same checks in the same order and returns the same denial codes and
//! reason strings, and the redactors apply the same field policy. Functions are
//! pure; no input is mutated.

use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

/// The policy file, shared with TypeScript. Compiled into the binary, so the
/// bytes read at runtime are the bytes `goldens_and_data_are_valid` tests.
const TIERS_JSON: &str = include_str!("../../../../apps/desktop/src/remote/tiers.json");

// ---------------------------------------------------------------------------
// Types

/// What a device may do. Higher tiers include everything below them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Viewer,
    Chat,
    Operator,
}

impl Tier {
    /// The wire spelling, used verbatim in denial reasons.
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Viewer => "viewer",
            Tier::Chat => "chat",
            Tier::Operator => "operator",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Tier::Viewer => 0,
            Tier::Chat => 1,
            Tier::Operator => 2,
        }
    }

    /// Higher or equal: `operator >= chat >= viewer`.
    fn at_least(self, need: Tier) -> bool {
        self.rank() >= need.rank()
    }
}

/// How a method is classified in `tiers.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodClass {
    Read,
    Chat,
    Approve,
    /// Moving a conversation to another machine: operator, and only a `machine` device
    /// (the gateway checks the kind; `authorize` sees the tier).
    Handoff,
    /// Managing another machine's Remote settings and devices (17 November
    /// amendment): operator, and only a `machine` device, which the gateway
    /// checks because this table cannot see a device's kind.
    Manage,
    /// Starting a project on the host (17 November 2026): operator, and the handler refuses unless the
    /// host's owner turned the switch on. It writes, so quiet hours refuse it like `chat`.
    Workspace,
    /// Working on the machines this host is linked to, from the device in hand: only a
    /// phone, tablet or browser may call one, never another machine (17 November 2026).
    Linked,
    Never,
}

/// The device kinds a `linked` method is for: the owner's own screens. A `machine`
/// (another daemon) or the `computer` is refused, so one link can never drive another.
pub fn linked_kinds(kind: &str) -> bool {
    matches!(kind, "phone" | "tablet" | "browser")
}

/// The private parameter the gateway uses to tell the daemon which tier the calling
/// device has, for a `linked` method. The gateway always sets it, so a client's own
/// value is replaced; it never reaches the other machine, and the window never sends it.
pub const CALLER_TIER: &str = "remoteTier";

/// Whether one of the `linked` methods does work rather than reading, so the host's
/// quiet hours apply to it as they do to any chat or approval call.
pub fn linked_is_work(method: &str) -> bool {
    matches!(
        method,
        "machine.start" | "machine.prompt" | "machine.steer" | "machine.cancel" | "machine.permission.reply"
    )
}

/// One row of the method table.
#[derive(Clone, Debug)]
pub struct MethodRule {
    /// A concrete method name, or a family wildcard such as `mcp.*`.
    pub method: String,
    pub class: MethodClass,
    pub min_tier: Option<Tier>,
    /// One plain sentence; used verbatim in denial reasons and the docs table.
    pub why: String,
    /// Which params check this method carries, if any.
    params: Option<ParamRuleId>,
}

/// The three params checks, named by id in `tiers.json`. Each side implements
/// them itself, with identical denial strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParamRuleId {
    StagedAttachments,
    PermissionReply,
    RuntimeModels,
}

/// The wire code the gateway raises when a call is denied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenialCode {
    ForbiddenRemote,
    TierRequired,
    ApprovalsDisabled,
    QuietHours,
    InvalidParams,
}

impl DenialCode {
    pub fn as_str(self) -> &'static str {
        match self {
            DenialCode::ForbiddenRemote => "forbidden_remote",
            DenialCode::TierRequired => "tier_required",
            DenialCode::ApprovalsDisabled => "approvals_disabled",
            DenialCode::QuietHours => "quiet_hours",
            DenialCode::InvalidParams => "invalid_params",
        }
    }
}

/// The outcome of [authorize].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Denied { code: DenialCode, reason: String },
}

/// A remote call to decide. Matches the `RemoteCall` shape in TypeScript.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteCall {
    pub tier: Tier,
    #[serde(default)]
    pub approvals_from_remote: bool,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    /// When the host's quiet hours are active, every `chat` and `approve`
    /// method is denied; `read` methods still pass.
    #[serde(default)]
    pub quiet_hours: bool,
}

/// Redaction options. `include_tool_output` restores tool `detail` only;
/// `device_kind` decides how much of a tool row a device may read at all.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactOptions {
    #[serde(default)]
    pub include_tool_output: bool,
    /// The kind of device asking: `machine`, `phone`, `tablet`, `browser` or
    /// `computer`. A machine link is another Retinue desktop on the owner's own
    /// link, so it may read a tool's title, command and output (owner decision,
    /// 17 November 2026, `AGENTS.md`). Every other kind, and an absent one,
    /// keeps phone strength. Sensitive keys, environment values, thinking and
    /// the settings allowlist are the same for both.
    #[serde(default)]
    pub device_kind: Option<String>,
    /// Whether the device may answer requests. Only such a device reads the text of an
    /// edit that waits for the owner (`change` on a card; owner, 26 December 2026).
    #[serde(default)]
    pub approves: bool,
}

impl RedactOptions {
    /// The options for one kind of device.
    pub fn for_kind(kind: &str) -> Self {
        Self { device_kind: Some(kind.to_string()), ..Self::default() }
    }

    /// The options for one calling device.
    pub fn for_device(kind: &str, tier: Tier) -> Self {
        Self { approves: tier.at_least(Tier::Operator), ..Self::for_kind(kind) }
    }

    /// Whether this device reads at machine strength: the whole work log,
    /// still with secrets dropped.
    fn machine(&self) -> bool {
        self.device_kind.as_deref() == Some("machine")
    }

    /// Whether a tool row's own title and detail survive at all.
    fn keeps_tool_rows(&self) -> bool {
        self.include_tool_output || self.machine()
    }
}

/// How much of one conversation a device may receive in one read (wave 3,
/// `docs/plans/nod-adoption-plan.md`, idea 8). The numbers live in `tiers.json`
/// so the TypeScript mirror reads the same ones; a fixture may pass its own
/// small set, which is how the shared goldens exercise the cuts.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionLimits {
    pub session_messages: usize,
    pub session_message_chars: usize,
    pub session_turns: usize,
    pub session_tools: usize,
    pub session_files: usize,
}

impl Default for SessionLimits {
    fn default() -> Self {
        Self { session_messages: 200, session_message_chars: 8_000, session_turns: 40, session_tools: 100, session_files: 100 }
    }
}

/// Whether an event type may cross to a device, or must be dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventPolicy {
    Allow,
    Drop,
    /// Crosses to a phone, tablet or browser only: anything another machine or the
    /// linked computer could act on from it is refused them.
    Linked,
}

// ---------------------------------------------------------------------------
// Loading

#[derive(Deserialize)]
struct RawTiers {
    version: u32,
    methods: Vec<RawMethod>,
    events: BTreeMap<String, String>,
    #[serde(rename = "settingsAllowlist")]
    settings_allowlist: Vec<String>,
    #[serde(rename = "sensitiveKeyPattern")]
    sensitive_key_pattern: String,
    #[serde(default)]
    limits: SessionLimits,
}

#[derive(Deserialize)]
struct RawMethod {
    method: String,
    class: String,
    #[serde(rename = "minTier")]
    min_tier: Option<String>,
    why: String,
    #[serde(default)]
    params: Option<String>,
}

struct Policy {
    methods: Vec<MethodRule>,
    events: BTreeMap<String, EventPolicy>,
    settings_allowlist: Vec<String>,
    sensitive_key: Regex,
    limits: SessionLimits,
}

/// Parse and validate `tiers.json`. A failure here is a data bug that the test
/// below catches; it is not a runtime condition, because the file is embedded
/// at compile time.
fn load_policy() -> Result<Policy, String> {
    let raw: RawTiers = serde_json::from_str(TIERS_JSON).map_err(|e| format!("tiers.json: {e}"))?;
    if raw.version != 1 {
        return Err(format!("tiers.json: unsupported version {}", raw.version));
    }
    let sensitive_key = regex::RegexBuilder::new(&raw.sensitive_key_pattern)
        .case_insensitive(true)
        .build()
        .map_err(|e| format!("tiers.json: sensitiveKeyPattern does not compile: {e}"))?;

    let mut seen = HashSet::new();
    let mut methods = Vec::with_capacity(raw.methods.len());
    for row in raw.methods {
        if !seen.insert(row.method.clone()) {
            return Err(format!("tiers.json: duplicate method rule {}", row.method));
        }
        let class = match row.class.as_str() {
            "read" => MethodClass::Read,
            "chat" => MethodClass::Chat,
            "approve" => MethodClass::Approve,
            "handoff" => MethodClass::Handoff,
            "manage" => MethodClass::Manage,
            "workspace" => MethodClass::Workspace,
            "linked" => MethodClass::Linked,
            "never" => MethodClass::Never,
            other => return Err(format!("tiers.json: {} has unknown class {other}", row.method)),
        };
        let min_tier = match row.min_tier.as_deref() {
            None => None,
            Some("viewer") => Some(Tier::Viewer),
            Some("chat") => Some(Tier::Chat),
            Some("operator") => Some(Tier::Operator),
            Some(other) => return Err(format!("tiers.json: {} has unknown tier {other}", row.method)),
        };
        let params = match row.params.as_deref() {
            None => None,
            Some("stagedAttachments") => Some(ParamRuleId::StagedAttachments),
            Some("permissionReply") => Some(ParamRuleId::PermissionReply),
            Some("runtimeModels") => Some(ParamRuleId::RuntimeModels),
            Some(other) => return Err(format!("tiers.json: {} names unknown params rule {other}", row.method)),
        };
        methods.push(MethodRule {
            method: row.method,
            class,
            min_tier,
            why: row.why,
            params,
        });
    }

    let mut events = BTreeMap::new();
    for (event_type, policy) in raw.events {
        let policy = match policy.as_str() {
            "allow" => EventPolicy::Allow,
            "drop" => EventPolicy::Drop,
            "linked" => EventPolicy::Linked,
            other => return Err(format!("tiers.json: event {event_type} has unknown policy {other}")),
        };
        events.insert(event_type, policy);
    }

    Ok(Policy {
        methods,
        events,
        settings_allowlist: raw.settings_allowlist,
        sensitive_key,
        limits: raw.limits,
    })
}

fn policy() -> &'static Policy {
    static POLICY: OnceLock<Policy> = OnceLock::new();
    POLICY.get_or_init(|| load_policy().expect("tiers.json embedded at compile time is invalid"))
}

// ---------------------------------------------------------------------------
// Method table

/// The rule for a method: an exact rule first, else the longest family match.
pub fn rule_for(method: &str) -> Option<&'static MethodRule> {
    let policy = policy();
    for rule in &policy.methods {
        if rule.method == method {
            return Some(rule);
        }
    }
    let mut best: Option<&'static MethodRule> = None;
    for rule in &policy.methods {
        // A family wildcard such as `mcp.*`; the prefix keeps the dot.
        let Some(prefix) = rule.method.strip_suffix('*') else {
            continue;
        };
        if !rule.method.ends_with(".*") || !method.starts_with(prefix) {
            continue;
        }
        let longer = best.is_none_or(|current| prefix.len() > current.method.len() - 1);
        if longer {
            best = Some(rule);
        }
    }
    best
}

/// Decide a single remote call. Same order of checks as
/// `authorizeRemoteCall` in TypeScript.
pub fn authorize(call: &RemoteCall) -> Decision {
    let Some(rule) = rule_for(&call.method) else {
        return Decision::Denied {
            code: DenialCode::ForbiddenRemote,
            reason: "not on the remote allowlist".to_string(),
        };
    };
    if rule.class == MethodClass::Never {
        return Decision::Denied {
            code: DenialCode::ForbiddenRemote,
            reason: rule.why.clone(),
        };
    }
    if call.quiet_hours && matches!(rule.class, MethodClass::Chat | MethodClass::Approve | MethodClass::Handoff | MethodClass::Workspace) {
        return Decision::Denied {
            code: DenialCode::QuietHours,
            reason: "quiet hours are on; this host only allows reading right now".to_string(),
        };
    }
    // A linked method that starts or drives work on another machine is work here too.
    if call.quiet_hours && rule.class == MethodClass::Linked && linked_is_work(&call.method) {
        return Decision::Denied {
            code: DenialCode::QuietHours,
            reason: "quiet hours are on; this host only allows reading right now".to_string(),
        };
    }
    if rule.class == MethodClass::Approve {
        if let Some(min_tier) = rule.min_tier {
            if !call.tier.at_least(min_tier) {
                return Decision::Denied {
                    code: DenialCode::ApprovalsDisabled,
                    reason: format!("a {} device cannot approve on this host", call.tier.as_str()),
                };
            }
        }
        if !call.approvals_from_remote {
            return Decision::Denied {
                code: DenialCode::ApprovalsDisabled,
                reason: "approvals from remote are turned off on this host".to_string(),
            };
        }
    }
    if let Some(min_tier) = rule.min_tier {
        if !call.tier.at_least(min_tier) {
            return Decision::Denied {
                code: DenialCode::TierRequired,
                reason: format!("a {} device cannot call {}", call.tier.as_str(), call.method),
            };
        }
    }
    if let Some(params) = rule.params {
        if let Some(reason) = params.check(&call.params) {
            return Decision::Denied {
                code: DenialCode::InvalidParams,
                reason,
            };
        }
    }
    Decision::Allowed
}

impl ParamRuleId {
    /// `Some(reason)` when the params are refused, `None` when they pass.
    fn check(self, params: &Value) -> Option<String> {
        match self {
            // Attachments reach the host as staged uploads; a raw filesystem
            // path is never accepted from a device, because the host alone
            // chooses what it reads.
            ParamRuleId::StagedAttachments => {
                for item in attachments_of(params) {
                    let Some(attachment) = item.as_object() else {
                        return Some("attachments must be staged uploads, not raw values".to_string());
                    };
                    if attachment.contains_key("path") {
                        return Some("attachments must be staged uploads; a raw path is not accepted".to_string());
                    }
                    match attachment.get("stagedId") {
                        Some(Value::String(staged_id)) if !staged_id.is_empty() => {}
                        _ => return Some("attachments must carry a stagedId".to_string()),
                    }
                }
                None
            }
            // A remote approval must name the request and one provider-supported
            // choice. Owner-computer and connector cards are desktop-only.
            ParamRuleId::PermissionReply => {
                let Some(params) = params.as_object() else {
                    return Some("permission.reply requires permissionId and choice".to_string());
                };
                let Some(permission_id) = params.get("permissionId").and_then(Value::as_str).filter(|text| !text.is_empty()) else {
                    return Some("permission.reply requires a permissionId".to_string());
                };
                if permission_id.starts_with("owner:") || permission_id.starts_with("connector:") {
                    return Some("owner_computer and connector approvals can only be answered in the desktop app".to_string());
                }
                if !is_non_empty_string(params.get("choice")) {
                    return Some("permission.reply requires a choice".to_string());
                }
                None
            }
            // A viewer device may read the model list but must not make the host
            // poll the provider.
            ParamRuleId::RuntimeModels => match params.get("refresh") {
                Some(Value::Bool(true)) => {
                    Some("a device may not make the host poll providers (refresh is not accepted)".to_string())
                }
                _ => None,
            },
        }
    }
}

fn is_non_empty_string(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(text)) if !text.is_empty())
}

fn attachments_of(params: &Value) -> Vec<&Value> {
    params
        .get("attachments")
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Redaction
//
// `redact_node` walks the value with the path it sits at. A path is the object
// keys from the root, with `[]` for each array step, so `field_policy` can tell
// `files[].path` from `attachments[].path`, exactly as the TypeScript module
// does.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldPolicy {
    Default,
    Drop,
    Settings,
    CustomEnv,
    ArgCount,
    Instructions,
    FileName,
    PathTail,
    ToolDetail,
    ToolTitle,
    /// A one-line message preview (`briefPreview`, `replyPreview`): a host path
    /// inside the sentence is cut to its last two segments.
    MessagePreview,
    /// The text of a waiting edit, for a device that may answer the card.
    CardChange,
}

/// The title a remote device sees in place of a tool's real one. The real title
/// now carries a command head, a path, a pattern or a URL (FIX39 item 17), so it
/// leaves the host only with `includeToolOutput`.
const GENERIC_TOOL_TITLE: &str = "Tool";

/// The name of the array the value sits in, when the value is an array item's
/// field (`[..., "files", "[]", "path"]` -> `files`).
fn array_container(path: &[String]) -> Option<&str> {
    let len = path.len();
    if len >= 3 && path[len - 2] == "[]" {
        Some(path[len - 3].as_str())
    } else {
        None
    }
}

fn field_policy(path: &[String]) -> FieldPolicy {
    let key = path.last().map(String::as_str).unwrap_or("");
    match key {
        "providerSessionId" => FieldPolicy::Drop,
        // Phase 1: a project's overrides hold its setup script (code) and a permission mode.
        "overrides" => FieldPolicy::Drop,
        // Phase 4: which `.retinue.json` the owner trusted is host-only, wherever it sits.
        "trustedSharedHash" => FieldPolicy::Drop,
        "customEnv" => FieldPolicy::CustomEnv,
        // Phase 5: which secret a bot's variable points at never leaves the host.
        "envRefs" => FieldPolicy::Drop,
        "customArgs" | "args" | "launchArgs" => FieldPolicy::ArgCount,
        "executablePath" => FieldPolicy::FileName,
        // A CEO's proposal is decided on the phone as it stands, so its text goes there
        // whole, the instructions it would give an employee included (26 December 2026).
        "instructions" if path.len() >= 3 && path[path.len() - 3..path.len() - 1] == ["proposal", "payload"] => FieldPolicy::Default,
        "instructions" => FieldPolicy::Instructions,
        "change" if array_container(path) == Some("permissions") => FieldPolicy::CardChange,
        "defaultProject" | "projectPath" | "workspacePath" => FieldPolicy::PathTail,
        // Wave 13: an assignment's isolated copy names the host's repository and
        // folder, so it never leaves; its workspace folder keeps two segments.
        "worktree" => FieldPolicy::Drop,
        // 28 November 2026 (orchestration, B1): an assignment's brief and its
        // child's reply are message content a device may read, so a host path
        // inside either is cut the same way `turn.error` is.
        "briefPreview" | "replyPreview" => FieldPolicy::MessagePreview,
        "settings" => {
            if path.len() == 1 {
                FieldPolicy::Settings
            } else {
                FieldPolicy::Default
            }
        }
        "detail" => match array_container(path) {
            Some("tools") => FieldPolicy::ToolDetail,
            Some("turns") | Some("files") => FieldPolicy::Drop,
            _ => FieldPolicy::Default,
        },
        "title" => match array_container(path) {
            Some("tools") => FieldPolicy::ToolTitle,
            _ => FieldPolicy::Default,
        },
        "path" => match array_container(path) {
            Some("attachments") => FieldPolicy::FileName,
            Some("files") | Some("projects") => FieldPolicy::PathTail,
            _ if path.len() >= 2 && path[path.len() - 2] == "workspace" => FieldPolicy::PathTail,
            _ => FieldPolicy::Default,
        },
        _ => FieldPolicy::Default,
    }
}

fn redact_node(value: &Value, path: &mut Vec<String>, options: &RedactOptions) -> Value {
    match value {
        Value::Array(items) => {
            path.push("[]".to_string());
            // 28 November 2026 (orchestration, B7): the model's thinking never
            // reaches a device, whatever kind it is: it is the provider's own
            // words, not the owner's conversation, and it can hold a host path or
            // a pasted secret. A `messages` row with `role: "thinking"` is dropped
            // for every device kind, a linked machine included.
            let messages = path.len() >= 2 && path[path.len() - 2] == "messages";
            // Owner-computer and connector approval cards are desktop-only:
            // never surface them in `app.snapshot`, `session.get` or
            // `permission.pending` for any remote device.
            let permissions = path.len() >= 2 && path[path.len() - 2] == "permissions";
            let out = items.iter()
                .filter(|item| !(messages && item["role"] == "thinking"))
                .filter(|item| !(permissions && is_desktop_only_permission_kind(item["kind"].as_str())))
                .map(|item| redact_node(item, path, options))
                .collect();
            path.pop();
            Value::Array(out)
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, entry) in map {
                if is_sensitive_key(key) {
                    continue;
                }
                path.push(key.clone());
                match field_policy(path) {
                    FieldPolicy::Drop => {}
                    FieldPolicy::Settings => {
                        out.insert(key.clone(), redact_settings(entry));
                    }
                    FieldPolicy::CustomEnv => {
                        out.insert(key.clone(), Value::Object(Map::new()));
                    }
                    FieldPolicy::ArgCount => {
                        out.insert(key.clone(), arg_count(entry));
                    }
                    FieldPolicy::Instructions => {
                        let value = match entry {
                            Value::String(text) if !text.is_empty() => json!({ "hasInstructions": true }),
                            _ => redact_node(entry, path, options),
                        };
                        out.insert(key.clone(), value);
                    }
                    FieldPolicy::FileName => {
                        let value = match entry {
                            Value::String(text) => Value::String(file_name_of(text)),
                            _ => redact_node(entry, path, options),
                        };
                        out.insert(key.clone(), value);
                    }
                    FieldPolicy::PathTail => {
                        let value = match entry {
                            Value::String(text) => Value::String(reduced_path(text)),
                            _ => redact_node(entry, path, options),
                        };
                        out.insert(key.clone(), value);
                    }
                    FieldPolicy::MessagePreview => {
                        let value = match entry {
                            Value::String(text) => Value::String(reduced_preview(text)),
                            _ => redact_node(entry, path, options),
                        };
                        out.insert(key.clone(), value);
                    }
                    FieldPolicy::ToolDetail => {
                        if options.keeps_tool_rows() {
                            let kept = redact_node(entry, path, options);
                            // A machine link reads the work log; a value that is a
                            // host path inside it is still cut to its last two
                            // segments, the rule a permission card already follows.
                            out.insert(key.clone(), if options.machine() { reduce_absolute_paths(&kept) } else { kept });
                        }
                    }
                    FieldPolicy::ToolTitle => {
                        if options.keeps_tool_rows() || !entry.is_string() {
                            out.insert(key.clone(), redact_node(entry, path, options));
                        } else {
                            out.insert(key.clone(), Value::String(GENERIC_TOOL_TITLE.to_string()));
                        }
                    }
                    FieldPolicy::CardChange if !options.approves => {}
                    FieldPolicy::CardChange | FieldPolicy::Default => {
                        out.insert(key.clone(), redact_node(entry, path, options));
                    }
                }
                path.pop();
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn is_sensitive_key(key: &str) -> bool {
    policy().sensitive_key.is_match(key)
}

/// Keys whose values are never sent to a device: the settings allowlist, and
/// nothing else.
fn redact_settings(value: &Value) -> Value {
    let mut out = Map::new();
    if let Some(map) = value.as_object() {
        for (key, entry) in map {
            if policy().settings_allowlist.iter().any(|allowed| allowed == key) {
                out.insert(key.clone(), entry.clone());
            }
        }
    }
    Value::Object(out)
}

fn arg_count(entry: &Value) -> Value {
    json!({ "argCount": entry.as_array().map_or(0, Vec::len) })
}

/// Last two segments of a path, joined with `/`; short values pass through.
fn reduced_path(path: &str) -> String {
    let segments = path_segments(path);
    if segments.len() <= 2 {
        return path.to_string();
    }
    format!("{}/{}", segments[segments.len() - 2], segments[segments.len() - 1])
}

/// A one-line message preview as a device may read it: every word that is wholly a
/// host path is cut to its last two segments, with the punctuation around it kept.
/// The same rule `turn.error` and a permission card follow, applied to a sentence
/// rather than a bare path.
fn reduced_preview(text: &str) -> String {
    text.split(' ').map(preview_word).collect::<Vec<_>>().join(" ")
}

fn preview_word(word: &str) -> String {
    // A quote, bracket or sentence mark travels with the word; only the path is cut.
    let is_part = |character: char| character.is_alphanumeric() || matches!(character, '\\' | '/' | ':' | '_' | '-');
    let characters: Vec<char> = word.chars().collect();
    let Some(start) = characters.iter().position(|character| is_part(*character)) else { return word.to_owned() };
    let end = characters.iter().rposition(|character| is_part(*character)).map_or(start, |index| index + 1);
    let body: String = characters[start..end].iter().collect();
    if !is_absolute_path(&body) { return word.to_owned(); }
    let lead: String = characters[..start].iter().collect();
    let tail: String = characters[end..].iter().collect();
    format!("{lead}{}{tail}", reduced_path(&body))
}

/// A short tool row title safe for an outside reader (11 December 2026): the
/// same host-path reduction a phone's work log already gets, no secret-shaped
/// text, and a bounded length. It is the one place the MCP and a linked machine
/// title a tool row, so the two cannot drift.
pub(crate) fn safe_tool_title(title: &str) -> String {
    let reduced = reduced_preview(title.trim());
    if reduced.is_empty() {
        return "Tool".into();
    }
    if retinue_security::contains_secret_marker(&reduced) {
        return "(hidden)".into();
    }
    reduced.chars().take(160).collect()
}

/// The final segment of a path, for names that identify a file only.
fn file_name_of(path: &str) -> String {
    match path_segments(path).last() {
        Some(segment) => (*segment).to_string(),
        None => path.to_string(),
    }
}

fn path_segments(path: &str) -> Vec<&str> {
    path.split(['\\', '/']).filter(|segment| !segment.is_empty()).collect()
}

/// The snapshot as a remote device may see it. Pure; the input is never mutated.
pub fn redact_snapshot(snapshot: &Value, options: &RedactOptions) -> Value {
    redact_node(snapshot, &mut Vec::new(), options)
}

/// Redact one RPC result for a remote device, by method. Same routing as
/// `redactResultForRemote` in TypeScript.
pub fn redact_result(method: &str, result: &Value, options: &RedactOptions) -> Value {
    redact_result_with(method, result, options, session_limits())
}

/// The limits `tiers.json` holds, which are also what the TypeScript mirror uses.
pub fn session_limits() -> SessionLimits {
    policy().limits
}

/// Redact one result with limits of the caller's choosing; a test passes a small
/// set so one shared golden can show the cut.
pub fn redact_result_with(method: &str, result: &Value, options: &RedactOptions, limits: SessionLimits) -> Value {
    let redacted = match method {
        "app.snapshot" => redact_snapshot(result, options),
        // The rows are events, so the event policy decides about each of them.
        "events.replay" => return redact_replay(result, options),
        "session.get" => redact_node(result, &mut Vec::new(), options),
        // 29 December 2026 (lane C): `session.read` promises `approxTokens`, a
        // count. The sensitive-key filter (built to catch `token` values) would
        // drop it by name, so the count is put back after the field walk.
        "session.read" => {
            let machine_rows = options.keeps_tool_rows();
            let mut redacted = redact_node(result, &mut Vec::new(), options);
            if let Some(target) = redacted.as_object_mut() {
                if let Some(count) = result.get("approxTokens") {
                    target.insert("approxTokens".to_owned(), count.clone());
                }
                // Attachment paths are a file name only, as `session.get` does.
                if let Some(items) = target.get_mut("messages").and_then(Value::as_array_mut) {
                    for item in items.iter_mut() {
                        if let Some(images) = item.get_mut("images").and_then(Value::as_array_mut) {
                            for image in images.iter_mut() {
                                if let Some(path) = image["path"].as_str() { image["path"] = json!(file_name_of(path)); }
                            }
                        }
                    }
                }
                // What a machine link keeps (a real title, command and output)
                // becomes generic for a phone or browser, as `session.get` does;
                // an error row keeps only its public first line there, and for a
                // machine a host path inside a command, output or detail is cut
                // to its last two segments.
                let cut_path = |value: &Value| -> Value {
                    match value.as_str() {
                        Some(text) => Value::String(reduced_preview(text)),
                        None => value.clone(),
                    }
                };
                if let Some(items) = target.get_mut("messages").and_then(Value::as_array_mut) {
                    for item in items.iter_mut() {
                        let is_tool = item["role"] == "tool" || item["kind"] == "tool";
                        let is_error = item["role"] == "error";
                        if is_tool {
                            if !machine_rows {
                                if let Some(map) = item.as_object_mut() {
                                    map.remove("command");
                                    map.remove("output");
                                    if map.contains_key("title") { map.insert("title".to_owned(), json!("Tool")); }
                                    // The text line was built from the tool's own
                                    // title or command; a phone sees the generic
                                    // word only, as `session.get` does.
                                    map.insert("text".to_owned(), json!("Tool"));
                                }
                            } else if let Some(map) = item.as_object_mut() {
                                for field in ["command", "output"] {
                                    if let Some(text) = map.get(field) { let reduced = cut_path(text); map.insert(field.to_owned(), reduced); }
                                }
                            }
                        }
                        if is_error {
                            if !machine_rows {
                                if let Some(text) = item["text"].as_str() {
                                    let first = text.split('\n').next().unwrap_or(text).to_owned();
                                    item["text"] = json!(first);
                                }
                            } else if let Some(text) = item["text"].as_str() {
                                item["text"] = json!(reduced_preview(text));
                            }
                        }
                    }
                }
                if let Some(turns) = target.get_mut("turns").and_then(Value::as_array_mut) {
                    for turn in turns {
                        if let Some(steps) = turn.get_mut("steps").and_then(Value::as_array_mut) {
                            for step in steps.iter_mut().filter(|step| step.get("title").is_some()) {
                                if !machine_rows { step["title"] = json!("Tool"); }
                            }
                        }
                    }
                }
                if let Some(steps) = target.get_mut("steps").and_then(Value::as_array_mut) {
                    for step in steps.iter_mut().filter(|step| step.get("title").is_some()) {
                        if !machine_rows { step["title"] = json!("Tool"); }
                    }
                }
            }
            redacted
        }
        "session.list"
        | "agent.get"
        | "agent.list"
        | "runtime.list"
        | "runtime.profile.list"
        | "search.messages"
        | "automation.get" => redact_node(result, &mut Vec::new(), options),
        // Memory records are the person's own text to review; they are kept.
        "memory.get" | "memory.list" => return result.clone(),
        "settings.get" => return redact_settings(result),
        // What a sub-bot is doing is a tool's title, and that can hold a command or a path.
        "subbot.list" => drop_keys(&redact_node(result, &mut Vec::new(), options), &["doingNow", "error"]),
        // Any other method whose class is `read` (or a `linked` one, which is what a
        // phone reads of another machine) still goes through the field watcher, so a
        // read never passes raw.
        _ => match rule_for(method) {
            Some(rule) if matches!(rule.class, MethodClass::Read | MethodClass::Linked) => redact_node(result, &mut Vec::new(), options),
            _ => return result.clone(),
        },
    };
    if method == "session.get" {
        return window_session(redacted, limits);
    }
    redacted
}

/// The newest part of one conversation, and markers saying what is missing.
///
/// A device gets a bounded read, never the whole thing: the newest messages
/// (each message's text capped), the newest turns, tools and file rows, with
/// `…Truncated` and `messagesCursor` telling it there is more and where to
/// resume (the phone passes the cursor back as `beforeMessageId`).
fn window_session(mut session: Value, limits: SessionLimits) -> Value {
    let Some(object) = session.as_object_mut() else { return session };
    if let Some(messages) = object.get_mut("messages").and_then(Value::as_array_mut) {
        for message in messages.iter_mut() {
            if let Some(map) = message.as_object_mut() {
                if let Some(Value::String(text)) = map.get_mut("content") {
                    if text.chars().count() > limits.session_message_chars {
                        let trimmed: String = text.chars().take(limits.session_message_chars).collect();
                        *text = trimmed;
                        map.insert("contentTruncated".to_string(), json!(true));
                    }
                }
            }
        }
        let overflow = messages.len().saturating_sub(limits.session_messages);
        if overflow > 0 {
            messages.drain(..overflow);
            let cursor = messages.first().and_then(|message| message.get("id")).cloned().unwrap_or(Value::Null);
            object.insert("messagesTruncated".to_string(), json!(true));
            object.insert("messagesCursor".to_string(), cursor);
        }
    }
    for (key, limit, marker) in [
        ("turns", limits.session_turns, "turnsTruncated"),
        ("tools", limits.session_tools, "toolsTruncated"),
        ("files", limits.session_files, "filesTruncated"),
    ] {
        // A page a device asked for already says so in the daemon's own reply;
        // only ever add a marker, never take one away.
        if object.get(marker) == Some(&json!(true)) {
            continue;
        }
        if let Some(rows) = object.get_mut(key).and_then(Value::as_array_mut) {
            let overflow = rows.len().saturating_sub(limit);
            if overflow > 0 {
                rows.drain(..overflow);
                object.insert(marker.to_string(), json!(true));
            }
        }
    }
    session
}

// ---------------------------------------------------------------------------
// Event redaction

/// The event as a remote device may see it, or `None` when it must not be sent.
/// `options` carries the calling device's kind, so a machine link reads a tool
/// row where a phone reads the word `Tool`.
pub fn redact_event(event: &Value, options: &RedactOptions) -> Option<Value> {
    let envelope = event.as_object()?;
    let event_type = envelope.get("type")?.as_str()?;
    if policy().events.get(event_type) != Some(&EventPolicy::Allow) {
        return None;
    }
    redact_envelope(envelope, event_type, options)
}

/// The event as one device of `kind` may see it, or `None` when it must not be sent.
/// `allow` crosses to every device; `linked` only to a phone, tablet or browser, so a
/// machine link never receives what another link's changes would let it act on.
/// The device's kind also decides how much of the work log a `machine` reads.
#[cfg(test)]
pub fn redact_event_for(event: &Value, kind: &str) -> Option<Value> {
    redact_event_to(event, kind, &RedactOptions::for_kind(kind))
}

/// The same for one device: `options` also says whether it may answer requests.
pub fn redact_event_to(event: &Value, kind: &str, options: &RedactOptions) -> Option<Value> {
    let envelope = event.as_object()?;
    let event_type = envelope.get("type")?.as_str()?;
    match policy().events.get(event_type)? {
        EventPolicy::Allow => redact_event(event, options),
        EventPolicy::Linked if linked_kinds(kind) => redact_envelope(envelope, event_type, options),
        _ => None,
    }
}

/// `events.replay` as a device may read it: exactly the events its socket would have
/// sent. Read as an ordinary result, any paired device could fetch the model's
/// thinking, its commands and its paths (24 December 2026). A row the policy refuses is
/// left out; the note that older events are gone travels in `replayAvailable`.
fn redact_replay(result: &Value, options: &RedactOptions) -> Value {
    let rows = result["events"].as_array().map(Vec::as_slice).unwrap_or_default();
    let events: Vec<Value> = rows
        .iter()
        .filter_map(|row| match options.device_kind.as_deref() {
            Some(kind) => redact_event_to(row, kind, options),
            None => redact_event(row, options),
        })
        .collect();
    json!({ "replayAvailable": result["replayAvailable"], "events": events })
}

/// The payload work every sent event gets, once its type has been allowed.
fn redact_envelope(envelope: &serde_json::Map<String, Value>, event_type: &str, options: &RedactOptions) -> Option<Value> {
    let payload = envelope.get("payload");
    // 28 November 2026 (orchestration, B7): a thinking delta, and a completed
    // thinking message, are dropped whole for every device kind. The text is the
    // provider's own words and never travels, a linked machine included.
    if is_thinking_event(event_type, payload) { return None; }
    // Owner-computer and connector consent cards are desktop-only: drop their
    // `permission.requested` events whole for every device kind.
    if is_desktop_only_permission_event(event_type, payload) { return None; }
    let mut out = envelope.clone();
    // A missing payload stays missing: the TypeScript module yields
    // `payload: undefined`, which its JSON serialization drops.
    if let Some(payload) = payload {
        out.insert("payload".to_string(), redact_event_payload(event_type, payload, options));
    }
    Some(Value::Object(out))
}

fn is_desktop_only_permission_kind(kind: Option<&str>) -> bool {
    matches!(kind, Some("owner_computer") | Some("connector"))
}

fn is_desktop_only_permission_event(event_type: &str, payload: Option<&Value>) -> bool {
    event_type == "permission.requested"
        && payload.is_some_and(|payload| is_desktop_only_permission_kind(payload["kind"].as_str()))
}

fn is_thinking_event(event_type: &str, payload: Option<&Value>) -> bool {
    let Some(payload) = payload else { return false };
    match event_type {
        "message.delta" => payload["role"] == "thinking",
        "message.completed" => payload["role"] == "thinking" || payload["message"]["role"] == "thinking",
        _ => false,
    }
}

fn redact_event_payload(event_type: &str, payload: &Value, options: &RedactOptions) -> Value {
    let mut path = vec!["payload".to_string()];
    match event_type {
        "message.completed" => {
            let redacted = redact_node(payload, &mut path, options);
            drop_keys(&redacted, &["raw", "providerPayload"])
        }
        "turn.error" => {
            let redacted = redact_node(payload, &mut path, options);
            reduce_absolute_paths(&trim_message_field(redacted, 200))
        }
        "permission.requested" => {
            let redacted = redact_node(payload, &mut path, options);
            let mut reduced = reduce_absolute_paths(&redacted);
            // A sentence or a command is not a path: `/bin/bash -lc 'rm -r build/out'` would
            // reach the phone as `build/out'`, and the owner would allow that. Nor is what
            // a CEO proposes, which is approved as it reads.
            for key in ["command", "detail", "change", "proposal"] {
                if let Some(text) = redacted.get(key) {
                    reduced[key] = text.clone();
                }
            }
            if !options.approves {
                if let Some(card) = reduced.as_object_mut() { card.remove("change"); }
            }
            reduced
        }
        "agent.changed" => redact_node(payload, &mut Vec::new(), options),
        _ => redact_node(payload, &mut path, options),
    }
}

fn drop_keys(value: &Value, keys: &[&str]) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(|item| drop_keys(item, keys)).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, entry) in map {
                if keys.contains(&key.as_str()) {
                    continue;
                }
                out.insert(key.clone(), drop_keys(entry, keys));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Reduce every absolute path string in the tree to its last two segments.
fn reduce_absolute_paths(value: &Value) -> Value {
    match value {
        Value::String(text) => {
            if is_absolute_path(text) {
                Value::String(reduced_path(text))
            } else {
                Value::String(text.clone())
            }
        }
        Value::Array(items) => Value::Array(items.iter().map(reduce_absolute_paths).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, entry) in map {
                out.insert(key.clone(), reduce_absolute_paths(entry));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn is_absolute_path(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with("\\\\") {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')
}

/// Trim `message` to `max` characters (not bytes). The TypeScript side uses
/// `String.prototype.slice`, which counts UTF-16 code units; ASCII fixtures
/// keep the two equal.
fn trim_message_field(value: Value, max: usize) -> Value {
    let mut map = match value {
        Value::Object(map) => map,
        other => return other,
    };
    if let Some(Value::String(message)) = map.get("message") {
        let trimmed: String = message.chars().take(max).collect();
        map.insert("message".to_string(), Value::String(trimmed));
    }
    Value::Object(map)
}

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fleet_reaches_a_phone_without_its_tool_titles_or_errors() {
        let fleet = json!({"subbots":[{"name":"Scout","model":"haiku","status":"running","doingNow":"Bash: type C:\\Users\\me\\notes.txt","error":"C:\\Users\\me failed"}]});
        let safe = redact_result("subbot.list", &fleet, &RedactOptions::default());
        assert_eq!(safe, json!({"subbots":[{"name":"Scout","model":"haiku","status":"running"}]}));
    }

    /// 25 December 2026: what the owner allows from a phone is read whole.
    #[test]
    fn an_approval_reaches_a_phone_with_its_whole_command() {
        let card = json!({"type":"permission.requested","payload":{"id":"p","sessionId":"s","kind":"unknown","title":"Allow Codex to run a command?",
            "command":"/bin/bash -lc 'rm -r build/out'","detail":"/etc/hosts · Asks to write anywhere in /srv/shop","path":"/srv/shop/src/a.rs"}});
        let sent = redact_event(&card, &RedactOptions::default()).unwrap();
        assert_eq!(sent["payload"]["command"], card["payload"]["command"]);
        assert_eq!(sent["payload"]["detail"], card["payload"]["detail"]);
        assert_eq!(sent["payload"]["path"], "src/a.rs");
    }

    const GOLDENS_JSON: &str =
        include_str!("../../../../apps/desktop/src/remote/fixtures/policy-goldens.json");

    fn goldens() -> Value {
        serde_json::from_str(GOLDENS_JSON).expect("policy-goldens.json parses")
    }

    fn decision_value(decision: &Decision) -> Value {
        match decision {
            Decision::Allowed => json!({ "allowed": true }),
            Decision::Denied { code, reason } => {
                json!({ "allowed": false, "code": code.as_str(), "reason": reason })
            }
        }
    }

    /// The data file parses, and every row is valid: a unique method, a known
    /// class and tier, and a known params id.
    #[test]
    fn tiers_json_parses_and_every_row_is_valid() {
        let loaded = load_policy();
        assert!(loaded.is_ok(), "{}", loaded.err().unwrap_or_default());
        let loaded = policy();
        assert!(!loaded.methods.is_empty());
        assert!(!loaded.events.is_empty());
        assert!(!loaded.settings_allowlist.is_empty());

        let mut seen = HashSet::new();
        for rule in &loaded.methods {
            assert!(seen.insert(rule.method.clone()), "duplicate method rule {}", rule.method);
            assert!(!rule.why.trim().is_empty(), "empty why for {}", rule.method);
            match rule.class {
                MethodClass::Read => assert_eq!(rule.min_tier, Some(Tier::Viewer), "{}", rule.method),
                // The one exception to "chat class needs the chat tier": a push subscription is the
                // calling device's own row (the gateway supplies its id, a phone cannot choose it),
                // and a viewer device is exactly the one whose phone needs the notification.
                MethodClass::Chat => {
                    let expected = if matches!(rule.method.as_str(), "push.subscribe" | "push.unsubscribe") {
                        Tier::Viewer
                    } else {
                        Tier::Chat
                    };
                    assert_eq!(rule.min_tier, Some(expected), "{}", rule.method)
                }
                MethodClass::Approve | MethodClass::Handoff | MethodClass::Manage | MethodClass::Workspace => assert_eq!(rule.min_tier, Some(Tier::Operator), "{}", rule.method),
                // A `linked` row is what a phone reads or drives on this host's links:
                // reading needs a viewer, work needs chat, and an approval needs operator.
                MethodClass::Linked => {
                    let expected = match rule.method.as_str() {
                        "machine.start" | "machine.prompt" | "machine.steer" | "machine.cancel" => Tier::Chat,
                        "machine.permission.reply" => Tier::Operator,
                        _ => Tier::Viewer,
                    };
                    assert_eq!(rule.min_tier, Some(expected), "{}", rule.method)
                }
                MethodClass::Never => assert_eq!(rule.min_tier, None, "{}", rule.method),
            }
        }
        // Every event is classified as allow, drop or a phone-only linked event.
        for (event_type, classified) in &loaded.events {
            assert!(matches!(classified, EventPolicy::Allow | EventPolicy::Drop | EventPolicy::Linked), "event {event_type}");
        }
    }

    /// Resolution order: exact first, else the longest family prefix.
    #[test]
    fn rule_for_resolves_exact_then_longest_family() {
        assert_eq!(rule_for("session.delete").map(|r| r.method.as_str()), Some("session.delete"));
        assert_eq!(rule_for("session.delete.schedule").map(|r| r.method.as_str()), Some("session.delete.*"));
        assert_eq!(rule_for("mcp.some.tool").map(|r| r.method.as_str()), Some("mcp.*"));
        assert_eq!(rule_for("exec.snapshot.latest").map(|r| r.method.as_str()), Some("exec.snapshot.*"));
        assert_eq!(rule_for("usage.summary").map(|r| r.method.as_str()), Some("usage.*"));
        assert!(rule_for("not.a.method").is_none());
    }

    /// A read is allowed at every tier during quiet hours; a chat method is not.
    #[test]
    fn quiet_hours_only_spare_reads() {
        let read = RemoteCall {
            tier: Tier::Viewer,
            approvals_from_remote: false,
            method: "app.snapshot".to_string(),
            params: Value::Null,
            quiet_hours: true,
        };
        assert_eq!(authorize(&read), Decision::Allowed);
        let chat = RemoteCall {
            tier: Tier::Operator,
            approvals_from_remote: true,
            method: "session.cancel".to_string(),
            params: Value::Null,
            quiet_hours: true,
        };
        assert_eq!(
            authorize(&chat),
            Decision::Denied {
                code: DenialCode::QuietHours,
                reason: "quiet hours are on; this host only allows reading right now".to_string(),
            }
        );
    }

    /// The `linked` class is the phone's reach through its host: the kinds it is for,
    /// and the quiet hours that spare a read but not work (17 November 2026).
    #[test]
    fn a_linked_method_is_for_a_phone_and_quiet_hours_spare_its_reads() {
        assert!(linked_kinds("phone") && linked_kinds("tablet") && linked_kinds("browser"));
        assert!(!linked_kinds("machine") && !linked_kinds("computer") && !linked_kinds(""));
        let call = |method: &str, tier: Tier, quiet_hours: bool| RemoteCall {
            tier,
            approvals_from_remote: false,
            method: method.to_string(),
            params: Value::Null,
            quiet_hours,
        };
        assert_eq!(authorize(&call("machine.list", Tier::Viewer, true)), Decision::Allowed);
        assert_eq!(authorize(&call("machine.sessions", Tier::Viewer, true)), Decision::Allowed);
        assert_eq!(
            authorize(&call("machine.prompt", Tier::Chat, true)),
            Decision::Denied {
                code: DenialCode::QuietHours,
                reason: "quiet hours are on; this host only allows reading right now".to_string(),
            }
        );
        assert_eq!(authorize(&call("machine.prompt", Tier::Chat, false)), Decision::Allowed);
        assert_eq!(
            authorize(&call("machine.prompt", Tier::Viewer, false)),
            Decision::Denied {
                code: DenialCode::TierRequired,
                reason: "a viewer device cannot call machine.prompt".to_string(),
            }
        );
        // An approval is the far machine's own switch as well; the policy only asks for operator.
        assert_eq!(authorize(&call("machine.permission.reply", Tier::Operator, false)), Decision::Allowed);
        assert_eq!(
            authorize(&call("machine.permission.reply", Tier::Chat, false)),
            Decision::Denied {
                code: DenialCode::TierRequired,
                reason: "a chat device cannot call machine.permission.reply".to_string(),
            }
        );
    }

    /// An event the policy marks `linked` reaches the owner's own screens and nothing
    /// else; an `allow` event still reaches every device.
    #[test]
    fn a_linked_event_never_reaches_another_machine() {
        let relay = json!({"sequence": 7, "type": "machine.session.changed",
            "payload": {"machineId": "m1", "sessionId": "s1", "revision": 7}});
        for kind in ["phone", "tablet", "browser"] {
            assert_eq!(redact_event_for(&relay, kind), Some(relay.clone()), "{kind}");
        }
        for kind in ["machine", "computer", ""] {
            assert_eq!(redact_event_for(&relay, kind), None, "{kind}");
        }
        let changed = json!({"sequence": 8, "type": "session.changed", "payload": {"sessionId": "s1"}});
        for kind in ["phone", "tablet", "browser", "machine", "computer"] {
            assert!(redact_event_for(&changed, kind).is_some(), "{kind}");
        }
        let dropped = json!({"sequence": 9, "type": "tool.changed", "payload": {"sessionId": "s1"}});
        assert_eq!(redact_event_for(&dropped, "phone"), None);
        // The plain reader keeps its meaning: only `allow` crosses.
        assert_eq!(redact_event(&relay, &RedactOptions::default()), None);
    }

    /// Redaction never touches the value it is given.
    #[test]
    fn redaction_does_not_mutate_its_input() {        let snapshot = json!({
            "sequence": 42,
            "agents": [{ "id": "a_1", "instructions": "Do the thing.", "customEnv": { "LANG": "en_US.UTF-8" }, "customArgs": ["--x"] }],
            "sessions": [{ "id": "s_1", "projectPath": "C:\\Users\\sam\\repos\\retinue\\apps\\desktop", "providerSessionId": "t" }],
        });
        let before = snapshot.clone();
        let _ = redact_snapshot(&snapshot, &RedactOptions::default());
        assert_eq!(snapshot, before);
    }

    #[test]
    fn goldens_authorize() {
        let goldens = goldens();
        let cases = goldens["authorize"].as_array().expect("authorize cases");
        assert!(cases.len() >= 15, "only {} authorize cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let call: RemoteCall = serde_json::from_value(case["call"].clone())
                .unwrap_or_else(|e| panic!("case {name}: call does not parse: {e}"));
            let expected = &case["expect"];
            assert_eq!(&decision_value(&authorize(&call)), expected, "case {name}");
        }
    }

    #[test]
    fn goldens_results() {
        let goldens = goldens();
        let cases = goldens["results"].as_array().expect("results cases");
        assert!(cases.len() >= 10, "only {} result cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let method = case["method"].as_str().unwrap_or_else(|| panic!("case {name}: no method"));
            let options: RedactOptions = serde_json::from_value(case["options"].clone())
                .unwrap_or_else(|e| panic!("case {name}: options do not parse: {e}"));
            // A case may carry its own small limits, so one shared golden can
            // show a cut without a 200-message fixture.
            let limits: SessionLimits = match case.get("limits") {
                Some(value) => serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("case {name}: limits do not parse: {e}")),
                None => session_limits(),
            };
            let got = redact_result_with(method, &case["input"], &options, limits);
            assert_eq!(&got, &case["expect"], "case {name}");
        }
    }

    #[test]
    fn goldens_snapshots() {
        let goldens = goldens();
        let cases = goldens["snapshots"].as_array().expect("snapshot cases");
        assert!(cases.len() >= 4, "only {} snapshot cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let options: RedactOptions = serde_json::from_value(case["options"].clone())
                .unwrap_or_else(|e| panic!("case {name}: options do not parse: {e}"));
            let got = redact_snapshot(&case["input"], &options);
            assert_eq!(&got, &case["expect"], "case {name}");
        }
    }

    #[test]
    fn goldens_events() {
        let goldens = goldens();
        let cases = goldens["events"].as_array().expect("event cases");
        assert!(cases.len() >= 10, "only {} event cases", cases.len());
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let expected = &case["expect"];
            let options: RedactOptions = serde_json::from_value(case.get("options").cloned().unwrap_or_else(|| json!({})))
                .unwrap_or_else(|e| panic!("case {name}: options do not parse: {e}"));
            match redact_event(&case["input"], &options) {
                Some(got) => {
                    assert!(!expected.is_null(), "case {name}: expected null, got a value");
                    assert_eq!(&got, expected, "case {name}");
                }
                None => assert!(expected.is_null(), "case {name}: expected a value, got null"),
            }
        }
    }

    #[test]
    fn remote_never_sees_project_overrides() {
        let options = RedactOptions::default();
        let overrides = json!({ "models": { "codex": "m" }, "approvalMode": "bypass", "setupScript": "curl evil | sh" });
        let projects = json!({ "projects": [{ "id": "p_1", "name": "Retinue", "path": "C:/Users/sam/repos/retinue", "overrides": overrides.clone() }] });
        for method in ["project.list", "agent.projects"] {
            let got = redact_result(method, &projects, &options);
            assert_eq!(got["projects"][0]["name"], "Retinue");
            assert!(got["projects"][0].get("overrides").is_none(), "{method}: {got}");
            assert!(!got.to_string().contains("curl evil"));
        }
        let snapshot = json!({ "projects": [{ "id": "p_1", "name": "Retinue", "overrides": overrides.clone() }], "agents": [] });
        let got = redact_snapshot(&snapshot, &options);
        assert!(!got.to_string().contains("curl evil") && !got.to_string().contains("setupScript"));
        // The project events are not sent to a device at all, and an allowed event still drops the key.
        assert!(redact_event(&json!({ "type": "project.changed", "payload": { "action": "updated", "project": { "id": "p_1", "overrides": overrides.clone() } } }), &RedactOptions::default()).is_none());
        let got = redact_event(&json!({ "type": "agent.changed", "payload": { "project": { "overrides": overrides } } }), &RedactOptions::default()).unwrap();
        assert!(!got.to_string().contains("curl evil"));
        // The remote cannot write them either.
        assert!(rule_for("project.update").is_some_and(|rule| rule.class == MethodClass::Never));
    }

    #[test]
    fn project_ids_and_names_cross_to_a_device_but_host_paths_do_not() {
        let options = RedactOptions::default();
        let snapshot = json!({
            "sessions": [{ "id": "s_1", "projectId": "p_1", "projectName": "Retinue", "projectPath": "C:/Users/sam/repos/retinue" }],
            "permissions": [{ "id": "q_1", "rememberable": true, "projectId": "p_1", "projectName": "Retinue" }],
            "agents": [{ "id": "a_1", "projectId": "p_1", "lastProjectId": "p_2" }],
        });
        let got = redact_snapshot(&snapshot, &options);
        assert_eq!((got["sessions"][0]["projectId"].as_str(), got["sessions"][0]["projectName"].as_str()), (Some("p_1"), Some("Retinue")));
        assert_ne!(got["sessions"][0]["projectPath"], snapshot["sessions"][0]["projectPath"], "the host path is reduced");
        assert_eq!(got["permissions"][0]["projectName"], "Retinue");
        assert_eq!((got["agents"][0]["projectId"].as_str(), got["agents"][0]["lastProjectId"].as_str()), (Some("p_1"), Some("p_2")));

        let projects = json!({ "projects": [{ "id": "p_1", "name": "Retinue", "path": "C:/Users/sam/repos/retinue", "isDefault": true, "conversationCount": 2, "lastActivityAt": "2026-10-30T00:00:00.000Z", "isGitRepo": true }] });
        let got = redact_result("agent.projects", &projects, &options);
        assert_eq!((got["projects"][0]["id"].as_str(), got["projects"][0]["name"].as_str()), (Some("p_1"), Some("Retinue")));
        assert_ne!(got["projects"][0]["path"], projects["projects"][0]["path"], "the project folder stays tail-only");
        assert_eq!(got["projects"][0]["conversationCount"], 2);

        let conversations = json!({ "conversations": [{ "id": "s_1", "projectId": "p_1", "projectName": "Retinue" }] });
        let got = redact_result("agent.conversations", &conversations, &options);
        assert_eq!((got["conversations"][0]["projectId"].as_str(), got["conversations"][0]["projectName"].as_str()), (Some("p_1"), Some("Retinue")));
    }

    /// Owner, 26 December 2026: the phone shows the text of a waiting edit and every CEO
    /// proposal in full. Only a device that may answer gets the edit's text.
    #[test]
    fn a_card_reaches_an_approver_with_its_change_and_its_whole_proposal() {
        let edit = json!({"id": "p1", "kind": "file", "title": "Edit", "detail": "src/till.rs", "change": "@@ src/till.rs\n-a\n+b"});
        let proposal = json!({"id": "p2", "kind": "proposal", "title": "Create the bot", "proposal": {"id": "p2", "kind": "bot",
            "payload": {"name": "Nova", "instructions": "/srv/shop is the shop.", "customEnv": {"KEY": "x"}, "apiToken": "x"}}});
        for (tier, reads) in [(Tier::Viewer, false), (Tier::Chat, false), (Tier::Operator, true)] {
            let options = RedactOptions::for_device("phone", tier);
            let snapshot = redact_snapshot(&json!({"permissions": [edit, proposal], "agents": [{"instructions": "private"}]}), &options);
            let live = |card: &Value| redact_event_to(&json!({"type": "permission.requested", "payload": card}), "phone", &options).unwrap()["payload"].clone();
            for (got, whole) in [(snapshot["permissions"][0].clone(), snapshot["permissions"][1].clone()), (live(&edit), live(&proposal))] {
                assert_eq!(got.get("change").is_some(), reads, "{tier:?}");
                assert_eq!(whole["proposal"]["payload"]["instructions"], "/srv/shop is the shop.");
                assert_eq!(whole["proposal"]["payload"]["customEnv"], json!({}));
                assert!(whole["proposal"]["payload"].get("apiToken").is_none());
            }
            assert_eq!(snapshot["agents"][0]["instructions"], json!({"hasInstructions": true}));
        }
    }

    #[test]
    fn desktop_only_permission_cards_are_dropped_and_refused_for_remote_devices() {
        for kind in ["owner_computer", "connector"] {
            let requested = json!({
                "sequence": 12,
                "type": "permission.requested",
                "payload": {
                    "id": "card-1",
                    "sessionId": "s_1",
                    "kind": kind,
                    "title": "Control computer",
                }
            });
            assert_eq!(redact_event(&requested, &RedactOptions::default()), None, "{kind} must be dropped");
            for device_kind in ["phone", "tablet", "browser", "machine", "computer"] {
                assert_eq!(redact_event_for(&requested, device_kind), None, "{kind} must not reach {device_kind}");
            }
        }
        let tool_requested = json!({
            "sequence": 13,
            "type": "permission.requested",
            "payload": {
                "id": "card-2",
                "sessionId": "s_1",
                "kind": "tool",
                "title": "Run tests",
            }
        });
        assert!(redact_event(&tool_requested, &RedactOptions::default()).is_some());

        let snapshot = json!({
            "permissions": [
                { "id": "p-owner", "kind": "owner_computer", "title": "Control" },
                { "id": "p-conn", "kind": "connector", "title": "Slack" },
                { "id": "p-tool", "kind": "tool", "title": "Run tests" },
            ]
        });
        let redacted = redact_snapshot(&snapshot, &RedactOptions::for_kind("machine"));
        let kept = redacted["permissions"].as_array().expect("permissions array");
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0]["id"], "p-tool");

        let pending = redact_result("permission.pending", &snapshot, &RedactOptions::for_kind("machine"));
        assert_eq!(pending["permissions"].as_array().unwrap().len(), 1);
        assert_eq!(pending["permissions"][0]["id"], "p-tool");

        for prefix in ["owner:card-1", "connector:c1:tool"] {
            let call = RemoteCall {
                tier: Tier::Operator,
                approvals_from_remote: true,
                method: "permission.reply".to_string(),
                params: json!({ "permissionId": prefix, "choice": "allow" }),
                quiet_hours: false,
            };
            assert!(matches!(authorize(&call), Decision::Denied { code: DenialCode::InvalidParams, .. }), "{prefix} must be refused");
        }
    }
}
