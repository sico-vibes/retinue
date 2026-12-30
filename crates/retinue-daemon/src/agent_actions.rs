//! The action table for local agents (13 December 2026).
//!
//! `agent_actions.json`, checked into this crate, has one row per daemon method
//! in `apps/desktop/src/remote/tiers.json`: `allowed` at a level, or `excluded`
//! with the reason the agent is told. It is the local-agent counterpart of the
//! remote tier table, and the parity test in `external_tests.rs` fails the build
//! when a method has no row, a row names no method, an allowed row has no level,
//! or an excluded row has no reason.
//!
//! The table is data, read by the two generic MCP tools in `external.rs`:
//! `retinue_actions` lists the rows at or below the caller's level, and
//! `retinue_call` runs one through the same `dispatch()` the window uses, after
//! refusing an excluded row with its own `why`.
//!
//! Nothing here decides what a handler does: a row only says whether an agent
//! may ask and at which level. The handler's own validation, locks and cards
//! still apply.

use crate::external::Tier;
use serde::Deserialize;
use std::collections::HashSet;
use std::sync::OnceLock;

/// The table, shared with the tests. Compiled into the binary, so the bytes read
/// at runtime are the bytes the parity test checks.
const AGENT_ACTIONS_JSON: &str = include_str!("agent_actions.json");

/// The parameters of the actions agents use most (22 December 2026, C-08).
/// Written from the handlers and checked against them by `external_tools_tests.rs`.
const AGENT_ACTION_PARAMS_JSON: &str = include_str!("agent_action_params.json");

/// The allowed actions that change nothing, so a pause leaves them working and
/// the window's change list leaves them out (22 December 2026). Everything not
/// named here counts as a change: a new method is paused until somebody has
/// looked at it, never the other way round.
const READS: &[&str] = &[
    "app.snapshot", "events.replay", "daemon.health", "session.list", "session.get", "session.read", "tool.detail", "session.environment", "session.repository",
    "runtime.list", "runtime.capabilities", "runtime.models", "exec.snapshot.get", "exec.snapshot.list", "exec.snapshot.latest", "usage.summary", "usage.analytics",
    "quota.list", "quota.refresh", "search.messages", "memory.list", "memory.get", "skills.list", "skills.get", "skills.forAgent", "skills.scan", "skills.learned.list",
    "automation.list", "automation.get", "automation.runs", "automation.preview", "agent.list", "agent.get", "manager.get", "manager.profile.list", "manager.playbook.get",
    "manager.playbook.history", "project.list", "preset.list", "project.members", "permissions.policy.get", "account.list", "account.signIn.status", "provider.list",
    "runtime.install.plan", "runtime.install.status", "runtime.updates.list", "model.custom.list", "settings.get", "secret.list", "secret.request.list", "connector.list",
    "connector.tools", "connector.oauth.status", "web.status", "web.sessions.list", "runtime.profile.list", "agent.conversation", "agent.conversations", "agent.projects",
    "session.suggestion.get", "session.background.list", "session.queue.list", "session.queue.overview", "message.image", "permission.pending", "proposal.autoMerge.get", "troubleshoot.health",
    "turn.errorDetails", "project.suggestions", "outside.status", "outside.preview", "outside.sessions", "external.status", "external.clients.list", "external.usage",
    "external.activity", "external.webhook.status", "telemetry.status", "telemetry.events", "session.model.plan", "backup.preview", "diagnostics.preview", "fanout.get",
    "fanout.list", "group.list", "group.get", "group.messages", "stash.list", "stash.image", "project.scaffold.status", "project.findByIdentity", "project.sharedSettings.get",
    "worktree.abandoned", "project.clone.status", "project.browse", "project.clone.list", "project.discover", "project.files.search", "project.content.search", "project.favicon",
    "remote.status", "remote.pair.pending", "remote.devices.list", "remote.security.get", "remote.push.get", "remote.activity.list", "push.key", "task.list", "task.get",
    "task.runs", "task.image", "delegation.list", "subbot.list", "orchestrator.lanes.get", "session.workspace", "reach.statement", "media.preview", "import.scan",
    "import.preview", "import.projects", "session.checkpoints", "machine.info", "machine.list", "machine.sessions", "machine.permissions", "machine.conversation", "machine.read",
    "machine.conversations", "machine.self", "machine.pair.list", "machine.pair.pending", "machine.stream.status", "machine.remote.status", "machine.devices.list",
    "machine.activity", "machine.takeOver.preview", "machine.takeOver.list", "machine.projects", "machine.project.browse", "machine.clone.status", "handoff.preview",
    "session.git.diff", "session.git.scopes", "permission.rules.list", "doctor.run", "storage.toolOutput.preview", "preview.servers", "channel.list", "terminal.list",
];

/// Whether an action changes nothing.
pub(crate) fn reads_only(method: &str) -> bool {
    READS.contains(&method)
}

#[cfg(test)]
pub(crate) fn read_list() -> &'static [&'static str] {
    READS
}

/// How long one listed purpose or one refusal reason may be. A row is written by
/// hand; this only keeps a malformed row from filling an agent's context.
const MAX_WHY_CHARS: usize = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Allowed,
    Excluded,
}

/// One method's row.
#[derive(Clone, Debug)]
pub(crate) struct ActionRow {
    pub method: String,
    pub status: Status,
    /// Present exactly when the row is allowed.
    pub level: Option<Tier>,
    /// `deletion` when running the action asks the owner first.
    pub confirm: Option<String>,
    /// A one-line purpose for an allowed row, or the refusal reason for an excluded one.
    pub why: String,
    /// The concrete methods of a `family.*` row with a purpose each, so a list
    /// names what can be called instead of a pattern (C-42).
    pub members: Vec<(String, String)>,
}

impl ActionRow {
    pub(crate) fn allowed(&self) -> bool {
        self.status == Status::Allowed
    }

    /// Whether the owner's approval card comes before this action runs.
    pub(crate) fn asks_first(&self) -> bool {
        self.confirm.as_deref() == Some("deletion")
    }
}

#[derive(Deserialize)]
struct RawDoc {
    version: u32,
    methods: Vec<RawRow>,
}

#[derive(Deserialize)]
struct RawRow {
    method: String,
    status: String,
    #[serde(default)]
    level: Option<String>,
    #[serde(default)]
    confirm: Option<String>,
    why: String,
    #[serde(default)]
    members: std::collections::BTreeMap<String, String>,
}

struct Catalog {
    rows: Vec<ActionRow>,
    /// Why the file could not be read, if it could not. The parity test fails on
    /// this; at runtime the tools refuse rather than guess a level.
    problem: Option<String>,
}

fn parse(raw: &str) -> Result<Vec<ActionRow>, String> {
    let doc: RawDoc = serde_json::from_str(raw).map_err(|error| format!("agent_actions.json: {error}"))?;
    if doc.version != 1 {
        return Err(format!("agent_actions.json: unsupported version {}", doc.version));
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(doc.methods.len());
    for row in doc.methods {
        if row.method.trim().is_empty() {
            return Err("agent_actions.json: a row names no method".to_owned());
        }
        if !seen.insert(row.method.clone()) {
            return Err(format!("agent_actions.json: duplicate row for {}", row.method));
        }
        let why = row.why.trim().to_owned();
        if why.is_empty() {
            return Err(format!("agent_actions.json: {} has no reason", row.method));
        }
        if why.chars().count() > MAX_WHY_CHARS {
            return Err(format!("agent_actions.json: {} has a reason longer than {MAX_WHY_CHARS} characters", row.method));
        }
        let confirm = row.confirm.as_deref().map(str::trim).filter(|value| !value.is_empty()).map(str::to_owned);
        if let Some(confirm) = &confirm {
            if confirm != "deletion" {
                return Err(format!("agent_actions.json: {} has unknown confirmation {confirm}", row.method));
            }
        }
        let (status, level) = match row.status.as_str() {
            "allowed" => {
                let level = row.level.as_deref().and_then(Tier::parse)
                    .ok_or_else(|| format!("agent_actions.json: allowed row {} has no valid level", row.method))?;
                (Status::Allowed, Some(level))
            }
            "excluded" => {
                if row.level.is_some() {
                    return Err(format!("agent_actions.json: excluded row {} must not name a level", row.method));
                }
                if confirm.is_some() {
                    return Err(format!("agent_actions.json: excluded row {} must not ask for a confirmation", row.method));
                }
                (Status::Excluded, None)
            }
            other => return Err(format!("agent_actions.json: {} has unknown status {other}", row.method)),
        };
        if row.members.keys().any(|member| !row.method.strip_suffix('*').is_some_and(|prefix| member.starts_with(prefix) && member.len() > prefix.len())) {
            return Err(format!("agent_actions.json: {} names a member outside its family", row.method));
        }
        if row.members.values().any(|purpose| purpose.trim().is_empty() || purpose.chars().count() > MAX_WHY_CHARS) {
            return Err(format!("agent_actions.json: {} has a member with no usable purpose", row.method));
        }
        rows.push(ActionRow { method: row.method, status, level, confirm, why, members: row.members.into_iter().collect() });
    }
    if rows.is_empty() {
        return Err("agent_actions.json: no rows".to_owned());
    }
    Ok(rows)
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| match parse(AGENT_ACTIONS_JSON) {
        Ok(rows) => Catalog { rows, problem: None },
        Err(problem) => Catalog { rows: Vec::new(), problem: Some(problem) },
    })
}

/// Why the embedded table is unusable, if it is. The parity test reads this.
pub(crate) fn problem() -> Option<&'static str> {
    catalog().problem.as_deref()
}

/// Every row, in the file's order.
pub(crate) fn rows() -> &'static [ActionRow] {
    &catalog().rows
}

/// One row by method name: an exact row first, otherwise the longest `family.*`
/// row the method belongs to (the same rule the remote policy uses). So
/// `web.enable` resolves to the `web.*` row, and `account.list` keeps its own
/// concrete row because it is exact.
pub(crate) fn row(method: &str) -> Option<&'static ActionRow> {
    if let Some(row) = rows().iter().find(|row| row.method == method) { return Some(row); }
    let mut best: Option<&'static ActionRow> = None;
    for row in rows() {
        let Some(prefix) = row.method.strip_suffix('*') else { continue };
        if !row.method.ends_with(".*") || !method.starts_with(prefix) { continue; }
        let longer = best.is_none_or(|current| prefix.len() > current.method.len() - 1);
        if longer { best = Some(row); }
    }
    best
}

/// The area a method belongs to: the part before its first dot (`session`,
/// `agent_actions`, ...). Used by `retinue_actions`'s `area` filter.
pub(crate) fn area_of(method: &str) -> &str {
    method.split('.').next().unwrap_or(method)
}

/// One action as a list names it: always a method that can be called.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Listed {
    pub method: &'static str,
    pub why: &'static str,
    pub level: Tier,
    pub asks_first: bool,
}

/// Every allowed action by its own name: a `family.*` row stands as its members
/// (a member with a row of its own keeps that row's level).
pub(crate) fn listed() -> &'static [Listed] {
    static LISTED: OnceLock<Vec<Listed>> = OnceLock::new();
    LISTED.get_or_init(|| {
        let mut out = Vec::new();
        for row in rows() {
            let (true, Some(level)) = (row.allowed(), row.level) else { continue };
            let asks_first = row.asks_first();
            if !row.method.ends_with(".*") {
                out.push(Listed { method: &row.method, why: &row.why, level, asks_first });
                continue;
            }
            for (member, why) in &row.members {
                if rows().iter().any(|other| other.method == *member) { continue; }
                out.push(Listed { method: member, why, level, asks_first });
            }
        }
        out
    })
}

/// The area words `find_actions` takes, and the method areas each covers. A
/// method's own area (`session`, `runtime`, ...) is accepted too.
const AREAS: &[(&str, &[&str])] = &[
    ("employee", &["agent", "subbot", "manager", "preset", "skills", "memory", "delegation", "fanout"]),
    ("conversation", &["session", "turn", "message", "search", "file", "tool", "permission"]),
    ("project", &["project", "worktree", "handoff"]),
    ("task", &["task", "delegation", "proposal"]),
    ("schedule", &["automation"]),
    ("usage", &["usage", "quota"]),
    ("settings", &["settings", "permissions", "runtime", "provider", "account", "model", "connector", "channel", "telemetry", "backup", "web", "remote"]),
    ("group", &["group"]),
    ("machine", &["machine", "handoff"]),
];

/// The names `find_actions` offers for `area`.
pub(crate) fn area_names() -> Vec<&'static str> {
    AREAS.iter().map(|(name, _)| *name).collect()
}

fn in_area(method: &str, area: &str) -> bool {
    let own = area_of(method);
    own.eq_ignore_ascii_case(area) || AREAS.iter().any(|(name, areas)| *name == area && areas.contains(&own))
}

/// What a search of the actions found, best first. `every_word` is false when
/// the rows match only some of the query's words; `nearest` names the closest
/// methods when nothing matched at all.
pub(crate) struct Search {
    pub rows: Vec<Listed>,
    pub every_word: bool,
    pub nearest: Vec<&'static str>,
}

/// Searches the allowed actions by words in any order. `level` keeps only what
/// that level may run; `None` searches every allowed action, so an agent can be
/// told which level an action needs. An excluded action is never found.
pub(crate) fn find(level: Option<Tier>, area: Option<&str>, query: Option<&str>) -> Search {
    let area = area.map(str::to_ascii_lowercase).filter(|area| !area.is_empty());
    let rows: Vec<Listed> = listed().iter().copied()
        .filter(|row| level.is_none_or(|level| row.level <= level))
        .filter(|row| area.as_deref().is_none_or(|area| in_area(row.method, area)))
        .collect();
    let texts: Vec<(&str, &str)> = rows.iter().map(|row| (row.method, row.why)).collect();
    let found = crate::word_search::search(query.unwrap_or(""), &texts);
    Search {
        rows: found.rows.iter().map(|index| rows[*index]).collect(),
        every_word: found.every_word,
        nearest: found.nearest.iter().map(|index| rows[*index].method).collect(),
    }
}

/// The closest allowed actions to a name that is not one.
pub(crate) fn nearest(method: &str) -> Vec<&'static str> {
    let names: Vec<&str> = listed().iter().map(|row| row.method).collect();
    crate::word_search::nearest(method, &names).into_iter().map(|index| listed()[index].method).collect()
}

/// The allowed actions at or below `level`, optionally narrowed by `area` and
/// by the words of `query`, best match first.
///
/// The answer is bounded twice: at most `max_listed` rows and at most
/// `max_chars` characters of purposes, so a catalog read can never fill a
/// model's context. The caller is told how many matched and whether it was cut.
pub(crate) fn list(level: Tier, area: Option<&str>, query: Option<&str>, max_listed: usize, max_chars: usize) -> (Vec<Listed>, usize, bool) {
    let found = find(Some(level), area, query);
    let matched = found.rows.len();
    let mut chars = 0usize;
    let mut shown = Vec::new();
    for row in found.rows {
        let cost = row.why.chars().count() + row.method.len() + 40;
        if shown.len() >= max_listed || (!shown.is_empty() && chars + cost > max_chars) { break; }
        chars += cost;
        shown.push(row);
    }
    let truncated = shown.len() < matched;
    (shown, matched, truncated)
}

/// What `describe_action` knows about one action's parameters.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActionParams {
    /// The files that read these parameters; the test checks every name there.
    #[cfg_attr(not(test), allow(dead_code))]
    pub source: Vec<String>,
    pub params: serde_json::Value,
    #[serde(default)]
    pub example: serde_json::Value,
    #[serde(default)]
    pub returns: String,
    #[serde(default)]
    pub see_also: Vec<String>,
}

#[derive(Deserialize)]
struct RawParams {
    actions: std::collections::BTreeMap<String, ActionParams>,
}

/// Every described action. An unreadable file describes nothing (the tool then
/// says each action is undescribed); the test fails on it.
pub(crate) fn described() -> &'static std::collections::BTreeMap<String, ActionParams> {
    static PARAMS: OnceLock<std::collections::BTreeMap<String, ActionParams>> = OnceLock::new();
    PARAMS.get_or_init(|| serde_json::from_str::<RawParams>(AGENT_ACTION_PARAMS_JSON).map(|doc| doc.actions).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_table_parses() {
        assert_eq!(problem(), None);
        assert!(rows().len() > 300, "only {} rows", rows().len());
        assert!(row("session.rename").is_some(), "a known row");
        assert!(!described().is_empty(), "the parameter file parses");
    }

    #[test]
    fn a_list_names_methods_that_can_be_called_never_a_pattern() {
        assert!(listed().iter().all(|row| !row.method.contains('*')), "a family row stands as its members");
        assert!(listed().iter().any(|row| row.method == "usage.summary"));
        // A member keeps the level of its own row.
        assert_eq!(listed().iter().find(|row| row.method == "account.list").map(|row| row.level), Some(Tier::Viewer));
        assert_eq!(listed().iter().filter(|row| row.method == "account.list").count(), 1);
    }

    #[test]
    fn a_search_takes_words_in_any_order_and_never_finds_an_excluded_action() {
        let first = |query: &str| find(None, None, Some(query)).rows.first().map(|row| row.method);
        assert_eq!(first("rename conversation"), Some("session.rename"));
        assert_eq!(first("conversation rename"), Some("session.rename"));
        assert_eq!(first("hire employee"), Some("project.hire"));
        assert_eq!(first("create schedule"), Some("automation.create"));
        for query in ["reveal vault", "focus attention window", "pause outside agents"] {
            assert!(find(None, None, Some(query)).rows.iter().all(|row| super::row(row.method).is_some_and(ActionRow::allowed)), "{query}");
        }
        assert!(nearest("sesion.renmae").contains(&"session.rename"));
        assert!(find(None, Some("schedule"), None).rows.iter().all(|row| row.method.starts_with("automation.")));
    }

    #[test]
    fn a_read_is_an_allowed_action_and_nothing_that_plainly_writes_is_one() {
        for method in READS {
            assert!(row(method).is_some_and(ActionRow::allowed), "{method} is listed as a read but is not an allowed action");
            let last = method.rsplit('.').next().unwrap_or("");
            assert!(!["set", "create", "update", "delete", "remove", "add", "send", "start", "enable", "disable", "install", "revoke", "purge", "rename"].contains(&last), "{method} is not a read");
        }
        for method in ["session.prompt", "agent.create", "settings.set", "terminal.write", "project.hire", "something.new"] {
            assert!(!reads_only(method), "{method}");
        }
    }
}
