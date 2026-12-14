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
        rows.push(ActionRow { method: row.method, status, level, confirm, why });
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

/// The allowed rows at or below `level`, optionally narrowed by `area` and by a
/// case-insensitive `query` that matches the method or its purpose.
///
/// The answer is bounded twice: at most `MAX_LISTED` rows and at most
/// `MAX_LIST_CHARS` characters of purposes, so a catalog read can never fill a
/// model's context. The caller is told how many matched and whether it was cut.
pub(crate) fn list(level: Tier, area: Option<&str>, query: Option<&str>, max_listed: usize, max_chars: usize) -> (Vec<&'static ActionRow>, usize, bool) {
    let query = query.map(str::to_ascii_lowercase).filter(|query| !query.is_empty());
    let area = area.map(str::to_ascii_lowercase).filter(|area| !area.is_empty());
    let mut matched = 0usize;
    let mut chars = 0usize;
    let mut shown = Vec::new();
    for row in rows() {
        if !row.allowed() || row.level.is_none_or(|needs| needs > level) {
            continue;
        }
        if area.as_deref().is_some_and(|area| area_of(&row.method) != area) {
            continue;
        }
        if let Some(query) = query.as_deref() {
            if !row.method.to_ascii_lowercase().contains(query) && !row.why.to_ascii_lowercase().contains(query) {
                continue;
            }
        }
        matched += 1;
        let cost = row.why.chars().count() + row.method.len() + 40;
        if shown.len() >= max_listed || (!shown.is_empty() && chars + cost > max_chars) {
            continue;
        }
        chars += cost;
        shown.push(row);
    }
    let truncated = shown.len() < matched;
    (shown, matched, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_table_parses() {
        assert_eq!(problem(), None);
        assert!(rows().len() > 300, "only {} rows", rows().len());
        assert!(row("session.rename").is_some(), "a known row");
    }
}
