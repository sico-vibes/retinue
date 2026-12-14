//! The size gate on the MCP tool list (14 December 2026, `t3code.md` item 10).
//!
//! Every turn a bot runs carries the whole tool surface, so its size is a
//! product decision, not an accident. The test builds the fullest list the CEO
//! and an ordinary employee can receive and fails when:
//!
//! - the serialized list outgrows its budget (measured on 14 December 2026 and
//!   set about 10% above that measurement; both numbers are in the message);
//! - one description is longer than 600 characters;
//! - a schema carries a model catalog inline (an enum or list of model ids),
//!   which would grow with every provider Retinue adds.
//!
//! Every problem is collected before the panic, so one run names them all.

use serde_json::Value;

const MAX_DESCRIPTION_CHARS: usize = 600;
/// Measured on 14 December 2026 before the trim (see the lane's report for the
/// before/after numbers). Raise a budget only with a reason, never to make a
/// bigger list pass. The budget is about 10% above the baseline.
const CEO_BASELINE_BYTES: usize = 40_039;
const CEO_BUDGET_BYTES: usize = 44_000;
const EMPLOYEE_BASELINE_BYTES: usize = 21_342;
const EMPLOYEE_BUDGET_BYTES: usize = 23_400;

fn size(tools: &[Value]) -> usize {
    serde_json::to_vec(tools).map(|bytes| bytes.len()).unwrap_or(0)
}

/// An inline model catalog: a `models`/`catalog` entry with rows, or a
/// model-named key whose enum lists more than a handful of ids. A free-text
/// `model` field ("an id from list_models") is fine and is what the tools use.
fn inline_model_catalog(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let lower = key.to_ascii_lowercase();
                if lower == "catalog" || lower == "modelcatalog" { return true; }
                if matches!(lower.as_str(), "models" | "modelids") && (child.is_object() || child.as_array().is_some_and(|rows| !rows.is_empty())) {
                    return true;
                }
                if lower.contains("model") {
                    if let Some(ids) = child.get("enum").and_then(Value::as_array) {
                        if ids.len() > 4 { return true; }
                    }
                    if let Some(ids) = child.get("items").and_then(|items| items.get("enum")).and_then(Value::as_array) {
                        if ids.len() > 4 { return true; }
                    }
                }
                if inline_model_catalog(child) { return true; }
            }
            false
        }
        Value::Array(items) => items.iter().any(inline_model_catalog),
        _ => false,
    }
}

#[test]
fn the_full_tool_lists_stay_within_budget_and_carry_no_model_catalog() {
    let lists = [
        ("CEO", crate::team::tool_list_for_test(true), CEO_BUDGET_BYTES, CEO_BASELINE_BYTES),
        ("employee", crate::team::tool_list_for_test(false), EMPLOYEE_BUDGET_BYTES, EMPLOYEE_BASELINE_BYTES),
    ];
    assert!(lists.iter().all(|(_, tools, _, _)| !tools.is_empty()), "both lists are built");
    // Printed on every run so a later change's cost is visible in CI output:
    // `cargo test ... -- --nocapture`.
    let mut problems = Vec::new();
    for (label, tools, budget, baseline) in &lists {
        let measured = size(tools);
        println!("{label} tool list: {measured} bytes, {} tools", tools.len());
        if measured > *budget {
            problems.push(format!("the {label} tool list is {measured} bytes, over its {budget}-byte budget (the 14 December baseline was {baseline} bytes; {} tools)", tools.len()));
        }
    }
    for (label, tools, _, _) in &lists {
        for tool in tools {
            let name = tool["name"].as_str().unwrap_or("?");
            let description = tool["description"].as_str().unwrap_or("");
            let length = description.chars().count();
            if length > MAX_DESCRIPTION_CHARS {
                problems.push(format!("the {label} tool \"{name}\" has a {length}-character description (limit {MAX_DESCRIPTION_CHARS}): {description}"));
            }
            if inline_model_catalog(&tool["inputSchema"]) {
                problems.push(format!("the {label} tool \"{name}\" lists models or a model catalog inline: {}", tool["inputSchema"]));
            }
        }
    }
    assert!(problems.is_empty(), "the tool lists break the size gate:\n{}", problems.join("\n"));
}
