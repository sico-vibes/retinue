//! Work a provider left running when its turn ended (11 December 2026).
//!
//! A coding agent can end its turn while a step it started is still running —
//! Grey ended one with "Waiting on the Vitest run" and nothing carried the work
//! on. Retinue cannot keep the provider's turn open after the provider settled,
//! so it does the two honest things it can: it records the steps on the
//! conversation as a visible notice and an event, gives the agent the fact in
//! its next prompt, and offers `continue_when_done` so the owner or the MCP
//! caller can have one follow-up prompt sent when those steps finish.
//!
//! Only a step's id and its safe title are kept. Its output, command and path
//! never enter the note.

use crate::AppState;
use serde_json::{json, Value};

/// How many steps one notice names. The rest are counted, never dropped silently.
const NOTICE_STEPS: usize = 4;

/// The steps still `running` for a turn. It must be called **before**
/// `update_turn_outcome`, which closes the turn's open tool rows; the daemon
/// keeps the fact that they were running when the provider settled, even
/// though the row itself is closed.
pub(crate) fn capture(st: &AppState, session_id: &str, turn_id: &str) -> Vec<Value> {
    if turn_id.is_empty() {
        return Vec::new();
    }
    st.db
        .session_detail(session_id)
        .ok()
        .and_then(|detail| {
            detail["tools"].as_array().map(|tools| {
                tools
                    .iter()
                    .filter(|tool| tool["state"] == "running" && tool["turnId"].as_str() == Some(turn_id))
                    .map(|tool| json!({"id": tool["id"], "title": crate::external::tool_row_title(tool)}))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Records the steps a finished turn left running, posts one notice and emits
/// `session.background`. Does nothing when every step finished normally.
/// Tests call it directly; production splits it around `update_turn_outcome`.
#[cfg(test)]
pub(crate) async fn after_turn(st: &AppState, session_id: &str, turn_id: &str) {
    let running = capture(st, session_id, turn_id);
    publish(st, session_id, turn_id, running).await;
}

/// The publish half, for a caller that captured the steps before the turn row
/// was finalised. `running` is empty for an ordinary turn.
pub(crate) async fn publish(st: &AppState, session_id: &str, turn_id: &str, running: Vec<Value>) {
    if turn_id.is_empty() || running.is_empty() {
        st.external.clear_background(session_id);
        return;
    }
    let steps = running.iter().take(NOTICE_STEPS).map(|step| step["title"].as_str().unwrap_or("A step")).collect::<Vec<_>>();
    let more = running.len().saturating_sub(steps.len());
    let listed = if more == 0 { steps.join(", ") } else { format!("{}, and {more} more", steps.join(", ")) };
    let note = json!({"turnId": turn_id, "steps": running, "since": crate::remote::now_rfc3339()});
    st.external.note_background(session_id, note.clone());
    let count = running.len();
    let noun = if count == 1 { "step was" } else { "steps were" };
    let notice = format!(
        "This turn ended while {count} {noun} still running: {listed}. The results may arrive later. Call `continue_when_done` with this conversation's id to have Retinue send one follow-up message when they finish."
    );
    crate::team::note(st, session_id, &notice, json!({"kind": "background_work", "turnId": turn_id, "steps": count})).await;
    st.emit("session.background", json!({"sessionId": session_id, "turnId": turn_id, "steps": running, "continueWhenDone": true})).await;
}

/// The per-turn prompt block for a conversation whose previous turn left work
/// running. It is taken once: a later turn without new background work does not
/// repeat it. The note was built from safe titles only.
pub(crate) fn for_prompt(st: &AppState, session_id: &str) -> String {
    let Some(note) = st.external.take_background(session_id) else { return String::new() };
    let steps = note["steps"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        return String::new();
    }
    let listed = steps.iter().take(8).map(|step| format!("- {}", step["title"].as_str().unwrap_or("A step"))).collect::<Vec<_>>().join("\n");
    format!(
        "\n\n<retinue_background>\nYour previous turn ended while these steps were still running:\n{listed}\nCheck their results before relying on the earlier turn, then continue the work. The owner can also send this follow-up for you.\n</retinue_background>"
    )
}
