//! A plan that outlives one turn (wave 2, nod idea 4).
//!
//! The bot's own to-do list already arrives as `AgentEvent::PlanUpdated` and is
//! stored on the turn (`turns.data.plan`), so it is visible while that turn is
//! open and gone once another turn is. Multi-turn work — plan, ask, continue —
//! is exactly when the list matters most, so this module keeps a copy on the
//! conversation (`sessions.data.plan`) and hands it back to the next turn.
//!
//! What it deliberately does not do:
//!
//! - It never invents progress. The list is always the bot's own, item for item.
//! - It never outlives a replacement: a new plan replaces it whole, an empty list
//!   clears it.
//! - It is never a claim about the machine. The window labels a list from an
//!   earlier turn with the turn it came from, and the transcript's own rows stay
//!   the evidence of what ran.

use crate::AppState;
use serde_json::{json, Value};

/// Most items carried into a prompt. The stored list keeps the adapter's own cap.
pub const CARRIED_ITEMS: usize = 20;
/// Character cap on the carried block.
pub const CARRIED_CHAR_CAP: usize = 800;

/// Writes the plan on the conversation as well as on the turn. Called from the
/// `PlanUpdated` arm with the already-normalized items.
pub fn record(st: &AppState, session_id: &str, turn: Option<&str>, items: &[Value]) {
    let Some(turn) = turn.filter(|turn| !turn.is_empty()) else { return };
    let plan = if items.is_empty() {
        Value::Null
    } else {
        json!({
            "items": items,
            "updatedAt": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "turnId": turn,
        })
    };
    let _ = st.db.merge_session_data(session_id, &json!({"plan": plan}));
}

/// The block that carries an earlier turn's plan into this one. `None` when the
/// conversation has no plan, the plan came from this very turn, or nothing is
/// left to do.
pub fn carried_plan_for_prompt(st: &AppState, session_id: &str, current_turn: &str) -> Option<String> {
    let plan = st.db.session_plan(session_id).ok()??;
    let from = plan["turnId"].as_str().unwrap_or("");
    if from.is_empty() || from == current_turn { return None; }
    let items = plan["items"].as_array()?;
    let unfinished = items.iter().any(|item| item["status"].as_str() != Some("completed"));
    if !unfinished { return None; }
    let header = "Your plan from an earlier turn in this conversation. Continue it or replace it with a new one:\n\n<retinue_plan>";
    let close = "\n</retinue_plan>";
    let mut total = header.chars().count() + close.chars().count() + 1;
    let mut lines = Vec::new();
    for item in items.iter().take(CARRIED_ITEMS) {
        let mark = match item["status"].as_str() {
            Some("completed") => "[x]",
            Some("in_progress") => "[~]",
            _ => "[ ]",
        };
        let line = format!("{mark} {}", item["text"].as_str().unwrap_or(""));
        let length = line.chars().count() + 1;
        if total + length > CARRIED_CHAR_CAP { break; }
        total += length;
        lines.push(line);
    }
    if lines.is_empty() { return None; }
    Some(format!("{header}\n{}{close}", lines.join("\n")))
}

/// Most steps `update_todos` accepts, and the longest text in each. A list longer
/// than this is not a plan anyone can read, and a bot that got the shape wrong is
/// told rather than quietly trimmed.
pub const TOOL_ITEMS_LIMIT: usize = 30;
pub const TOOL_TEXT_LIMIT: usize = 200;

/// The MCP tool schema, offered with the other team tools. The description says
/// what the list is for and that the whole list is sent every time, because that
/// is how the providers' own to-do tools behave.
pub fn tool_schema() -> Value {
    json!({
        "name": "update_todos",
        "description": "Replace this turn's to-do list: the one the user sees under the conversation. Send the whole list every time, first the plan, then the same list with each step marked as it starts and finishes. Use your coding agent's own to-do tool when it has one; this is the one that is always there. It replaces the previous list, so an empty list clears it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "items": {
                    "type": "array",
                    "description": "The whole list, in order: at most 30 steps.",
                    "maxItems": TOOL_ITEMS_LIMIT,
                    "items": {
                        "type": "object",
                        "properties": {
                            "text": {"type": "string", "description": "One step, up to 200 characters."},
                            "status": {"type": "string", "enum": ["pending", "in_progress", "completed"], "description": "Where the step stands."}
                        },
                        "required": ["text", "status"],
                        "additionalProperties": false
                    }
                },
                "sessionId": {"type": "string", "description": "Only your own conversation: naming another conversation is refused."}
            },
            "required": ["items"],
            "additionalProperties": false
        }
    })
}

/// The steps in an `update_todos` call, held to the tool's own limits. Statuses
/// are normalized here the way the providers spell them (`inProgress`); an
/// unknown one is refused rather than guessed at.
fn tool_items(args: &Value) -> Result<Vec<Value>, String> {
    let object = args.as_object().ok_or("update_todos takes an object with items.")?;
    for key in object.keys() {
        if !matches!(key.as_str(), "items" | "sessionId") { return Err(format!("update_todos has no field `{key}`.")); }
    }
    let items = object.get("items").and_then(Value::as_array).ok_or("items must be a list of {text, status} steps.")?;
    if items.len() > TOOL_ITEMS_LIMIT { return Err(format!("A to-do list holds at most {TOOL_ITEMS_LIMIT} steps; shorten the list or split the work.")); }
    let mut steps = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let number = index + 1;
        let step = item.as_object().ok_or_else(|| format!("Step {number} must be an object with text and status."))?;
        for key in step.keys() {
            if !matches!(key.as_str(), "text" | "status") { return Err(format!("Step {number} has no field `{key}`.")); }
        }
        let text = step.get("text").and_then(Value::as_str).map(str::trim).unwrap_or("");
        if text.is_empty() { return Err(format!("Step {number} needs some text.")); }
        if text.chars().count() > TOOL_TEXT_LIMIT { return Err(format!("Step {number} is longer than {TOOL_TEXT_LIMIT} characters; keep each step short.")); }
        let status = match step.get("status").and_then(Value::as_str).unwrap_or("") {
            "pending" => "pending",
            "in_progress" | "inProgress" => "in_progress",
            "completed" | "complete" => "completed",
            other => return Err(format!("Step {number} has status \"{other}\"; use pending, in_progress or completed.")),
        };
        steps.push(json!({"text": text, "status": status}));
    }
    Ok(steps)
}

/// `update_todos`: replaces the plan on the turn running in this conversation,
/// with the same stored plan and the same `session.plan` event a provider's own
/// to-do tool produces, so the window's task list needs no change.
///
/// Only a bot's own running turn: the list is about what is happening now, and a
/// plan written outside a turn would have no turn row to sit on. A `sessionId`
/// naming another conversation is refused, so one bot's token can never rewrite
/// another's list.
pub async fn update_todos_tool(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    if let Some(named) = args["sessionId"].as_str() {
        if named != session_id { return Err("update_todos changes only the list of the conversation that calls it.".into()); }
    }
    let items = tool_items(args)?;
    let Some(turn) = st.active_turns.lock().await.get(session_id).cloned() else {
        return Err("There is no turn running in this conversation to keep a to-do list for.".into());
    };
    let updated_at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Err(error) = st.db.merge_turn_data(&turn, &json!({"plan": {"items": items, "updatedAt": updated_at}})) {
        return Err(format!("The to-do list could not be saved: {error}"));
    }
    record(st, session_id, Some(&turn), &items);
    st.emit("session.plan", json!({"sessionId": session_id, "turnId": turn, "items": items, "updatedAt": updated_at})).await;
    Ok(if items.is_empty() { "Cleared the to-do list.".to_owned() } else { format!("Saved {} steps.", items.len()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_takes_its_own_shape_and_nothing_else() {
        let ok = tool_items(&json!({"items": [
            {"text": " Read the parser ", "status": "completed"},
            {"text": "Fix the floats", "status": "inProgress"},
            {"text": "Run the suite", "status": "pending"}
        ]})).unwrap();
        assert_eq!(ok[0], json!({"text": "Read the parser", "status": "completed"}));
        assert_eq!(ok[1]["status"], "in_progress", "a provider's spelling normalizes");
        assert!(tool_items(&json!({"items": []})).unwrap().is_empty(), "an empty list clears");
        for bad in [
            json!({}),
            json!({"items": "two steps"}),
            json!({"items": [{"text": "x"}]}),
            json!({"items": [{"text": "", "status": "pending"}]}),
            json!({"items": [{"text": "x", "status": "blocked"}]}),
            json!({"items": [{"text": &"x".repeat(TOOL_TEXT_LIMIT + 1), "status": "pending"}]}),
            json!({"items": [{"text": "x", "status": "pending", "who": "me"}]}),
            json!({"items": (0..=TOOL_ITEMS_LIMIT).map(|i| json!({"text": format!("step {i}"), "status": "pending"})).collect::<Vec<_>>()}),
        ] {
            assert!(tool_items(&bad).is_err(), "{bad}");
        }
        assert_eq!(tool_items(&json!({"items": [{"text": &"x".repeat(TOOL_TEXT_LIMIT), "status": "pending"}]})).unwrap().len(), 1, "the limit itself is allowed");
    }
}
