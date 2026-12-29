//! What an outside agent should do about an error (C-45, 22 December 2026).
//!
//! Every tool error keeps its sentence. Beside it goes `{reason, remediation,
//! nearest?}`: a stable word for the kind of problem, the next step, and the
//! closest real names when the call named something that does not exist. A
//! refusal also keeps its older `refusal` object.

use super::*;

/// The next step for a sentence the tools use, or None when there is nothing
/// better to say than the sentence.
fn next_step(tool: &str, message: &str) -> Option<&'static str> {
    let text = message.to_ascii_lowercase();
    let missing = text.contains("not found") || text.contains("no such") || text.contains("no longer exists") || text.contains("isn't linked");
    let says = |word: &str| text.contains(word);
    if says("no tool called") { return Some("List the tools again; for anything without a tool of its own use find_actions, then retinue_call."); }
    if says("no action called") { return Some("Use find_actions with a few plain words, then describe_action."); }
    if missing {
        if says("conversation") { return Some("Call list_conversations for the ids."); }
        if says("project") { return Some("Call list_projects for the ids."); }
        if says("group") { return Some("Call list_groups for the ids."); }
        if says("task") { return Some("Call retinue_call task.list for the ids."); }
        if says("approval") { return Some("Call list_approvals for what is waiting now."); }
        if says("machine") { return Some("Call list_machines for the linked computers."); }
        if says("preset") { return Some("Call list_presets for the ids."); }
        if says("bot") || says("agent") || says("employee") { return Some("Call list_employees for the ids."); }
    }
    if says("locked") { return Some("Ask the owner before unlocking: a lock is there on purpose. At the Operator level retinue_call agent.lock.set unlocks it."); }
    if says("no longer waiting") { return Some("Someone answered it. Call list_approvals for what is waiting now."); }
    if says("desktop app") || says("question for the owner") { return Some("Tell the owner it is waiting; only they can answer it."); }
    if says("nothing is running") { return Some("Use send_message to start a turn."); }
    if says("queue is full") || says("active turn") { return Some("Use wait_for_turn, then try again."); }
    if tool == "retinue_call" && (says("is required") || says("must ") || says("invalid")) { return Some("Call describe_action for this action's parameters."); }
    None
}

/// The employees or projects whose names come closest to what the call named.
fn nearest(st: &AppState, tier: Tier, name: &str, args: &Value, message: &str) -> Vec<Value> {
    let text = message.to_ascii_lowercase();
    let params = if name == "retinue_call" { &args["params"] } else { args };
    let named = |keys: &[&str]| keys.iter().find_map(|key| text_arg(params, key)).map(str::to_owned);
    let close = |wanted: Option<String>, rows: Vec<Value>| -> Vec<Value> {
        let Some(wanted) = wanted.filter(|wanted| wanted.chars().count() <= 80) else { return Vec::new() };
        let names: Vec<&str> = rows.iter().map(|row| row["name"].as_str().unwrap_or("")).collect();
        crate::word_search::nearest(&wanted, &names).into_iter().map(|index| json!({"id": rows[index]["id"], "name": rows[index]["name"]})).collect()
    };
    if text.contains("no tool called") { return catalog::nearest(name, tier).into_iter().map(|name| json!({"name": name})).collect(); }
    if text.contains("no action called") {
        let action = text_arg(args, "action").unwrap_or("");
        return crate::agent_actions::nearest(&cap(action, ACTION_NAME_MAX)).into_iter().map(|name| json!({"name": name})).collect();
    }
    if !text.contains("not found") && !text.contains("no such") && !text.contains("no longer exists") { return Vec::new(); }
    if text.contains("project") { return close(named(&["projectId"]), st.db.project_list().unwrap_or_default()); }
    if text.contains("bot") || text.contains("agent") || text.contains("employee") {
        let rows = st.db.agent_list(false, None).unwrap_or_default().into_iter().filter(|agent| agent["parentAgentId"].is_null()).collect();
        return close(named(&["employeeId", "botId", "agentId", "assigneeAgentId"]), rows);
    }
    Vec::new()
}

/// The whole error answer: the sentence first and unchanged, the next step as a
/// second line for a client that shows only text, and both as fields.
pub(super) fn answer(st: &AppState, tier: Tier, name: &str, args: &Value, message: &str, refusal: Option<Value>) -> Value {
    let refused = refusal.as_ref().map(|refusal| &refusal["refusal"]);
    let reason = refused.and_then(|refusal| refusal["reason"].as_str()).unwrap_or_else(|| tool_error_class(message)).to_owned();
    let step = refused.and_then(|refusal| refusal["remediation"].as_str()).or_else(|| next_step(name, message)).map(str::to_owned);
    let nearest = nearest(st, tier, name, args, message);
    let mut structured = refusal.unwrap_or_else(|| json!({}));
    structured["reason"] = json!(reason);
    structured["remediation"] = json!(step.as_deref().unwrap_or("Read the sentence; if it does not say what to change, tell the owner what you tried."));
    let mut content = vec![json!({"type": "text", "text": message})];
    let mut hint = step.map(|step| format!("Next: {step}")).unwrap_or_default();
    if !nearest.is_empty() {
        let names: Vec<String> = nearest.iter().map(|row| match row["id"].as_str() { Some(id) => format!("{} ({id})", row["name"].as_str().unwrap_or("")), None => row["name"].as_str().unwrap_or("").to_owned() }).collect();
        hint = format!("{hint}{}Closest: {}.", if hint.is_empty() { "" } else { " " }, names.join(", "));
        structured["nearest"] = json!(nearest);
    }
    if !hint.is_empty() { content.push(json!({"type": "text", "text": hint})); }
    json!({"content": content, "isError": true, "structuredContent": structured})
}
