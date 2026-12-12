//! Phase 5, section 9: the seeded database behind `scripts/perf-gate.mjs`.
//!
//! It writes a database shaped like a busy owner's: one bot, 200 conversations
//! and 2,000 messages by default, every conversation at rest so a lazy snapshot
//! really skips the older ones. One more conversation is long (1,000 messages
//! by default) and carries a tool with a realistic `detail` and a file change
//! on every turn: `scripts/perf-gate.mjs` measures `session.get` on it before
//! and after the bounded conversation read (T3 Code, December 2026). It goes
//! through `Storage`'s own API rather than raw SQL, so the schema rules
//! (checks, indexes, migrations) apply as they do in the app and a schema
//! change breaks this seeder instead of silently producing a database the
//! daemon refuses.
//!
//! Usage: `perf-seed --db <path> [--conversations 200] [--messages 2000]
//!        [--long-messages 1000]`
//! The file is replaced, never appended. It prints one JSON line.

use retinue_storage::Storage;
use serde_json::{json, Value};
use std::path::Path;

const RUNTIME_ID: &str = "perf-runtime";
/// The one long conversation, created first so a lazy snapshot treats it as an
/// old conversation and sends only its last three messages.
const LONG_ID: &str = "perf-session-long";
/// Realistic message text: long enough that snapshot bytes mean something, and
/// inert, so nothing here is mistaken for a command.
const MESSAGE_TEXT: &str = "The migration adds the accounts table, then rewrites the two queries that join on the provider column. I checked the index plan before and after, and both keep the covering index. Tests for the new path are next; the existing suite still passes.";

/// A command's output as the adapters keep it: a bounded block, not a file.
fn long_tool_output(index: usize) -> String {
    let mut text = String::new();
    for line in 0..18 {
        text.push_str(&format!("test storage::conversation::page_{index}::{line} ... ok\n"));
    }
    text.push_str("test result: ok. 180 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.31s");
    text
}

/// A small unified diff, the kind a one-file edit leaves in `file_changes`.
fn long_file_diff(index: usize) -> String {
    format!(
        "@@ -{index},7 +{index},10 @@\n fn session_detail_parts(c: &Connection, id: &str, full: bool) -> Result<Value, StorageError> {{\n     let mut v = session_row_locked(c, id)?;\n+    // The newest page keeps the rows the window covers.\n+    let page = session_page_limit(limit);\n+    v[\"messagesTruncated\"] = json!(true);\n     let msgs = query_jsons(c, SESSION_MESSAGES_SQL, id)?;\n     v[\"messages\"] = json!(msgs);\n     Ok(v)\n }}"
    )
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|value| value == name).and_then(|at| args.get(at + 1)).cloned()
}

fn positive(args: &[String], name: &str, fallback: usize) -> Result<usize, String> {
    match arg(args, name) {
        None => Ok(fallback),
        Some(value) => match value.parse::<usize>() {
            Ok(parsed) if parsed > 0 => Ok(parsed),
            _ => Err(format!("{name} must be a positive number of items")),
        },
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = arg(&args, "--db").ok_or("usage: perf-seed --db <path> [--conversations 200] [--messages 2000] [--long-messages 1000]")?;
    let conversations = positive(&args, "--conversations", 200)?;
    let messages = positive(&args, "--messages", 2000)?;
    let long_messages = positive(&args, "--long-messages", 1000)?;
    let path = Path::new(&path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    for suffix in ["", "-wal", "-shm"] {
        let sidecar = format!("{}{suffix}", path.display());
        if Path::new(&sidecar).exists() {
            std::fs::remove_file(sidecar)?;
        }
    }
    let store = Storage::open(path)?;
    let runtime: Value = json!({
        "id": RUNTIME_ID,
        "hostId": "host_windows_local",
        "provider": "codex",
        "protocolFamily": "local",
        "displayName": "Codex",
        "executablePath": "C:/perf/codex.exe",
        "version": "0.165.0",
        "authState": "authenticated",
        "status": "online",
        "account": null
    });
    store.upsert_runtime(&runtime)?;
    let (agent, _) = store.agent_create(&json!({
        "name": "Perf",
        "runtimeId": RUNTIME_ID,
        "description": "Seeded for the performance gate.",
        "color": "mint"
    }))?;
    let agent_id = agent["id"].as_str().unwrap_or_default().to_owned();
    // The long conversation goes first: sessions order by `updated_at DESC`, so
    // a lazy snapshot reads it as an older conversation (last three messages,
    // no tools) and the full snapshot still counts its whole transcript.
    let long_turns = long_messages / 2;
    store.create_session_for_agent(LONG_ID, RUNTIME_ID, "codex", "C:/perf/project-long", "Perf long conversation", Some(&agent_id))?;
    store.update_session_state(LONG_ID, "idle")?;
    for turn in 0..long_turns {
        let turn_id = format!("perf-long-turn-{turn:04}");
        store.create_turn(&turn_id, LONG_ID)?;
        store.append_message(LONG_ID, &turn_id, "user", &format!("{MESSAGE_TEXT} Question {turn}."))?;
        store.append_message(LONG_ID, &turn_id, "agent", &format!("{MESSAGE_TEXT} Answer {turn}."))?;
        store.upsert_tool_in_turn(
            LONG_ID,
            Some(&turn_id),
            &format!("perf-long-tool-{turn:04}"),
            "commandExecution",
            "Ran cargo test -p retinue-storage --lib",
            "completed",
            &json!({"command":"cargo test -p retinue-storage --lib","aggregatedOutput":long_tool_output(turn)}),
            None,
        )?;
        store.insert_file_in_turn(LONG_ID, Some(&turn_id), "crates/retinue-storage/src/lib.rs", &json!({"kind":"update","diff":long_file_diff(turn)}))?;
        store.update_turn_outcome(&turn_id, "completed", None)?;
    }
    let per_conversation = messages / conversations;
    let remainder = messages % conversations;
    let mut written = 0usize;
    for index in 0..conversations {
        let id = format!("perf-session-{index:04}");
        store.create_session_for_agent(
            &id,
            RUNTIME_ID,
            "codex",
            &format!("C:/perf/project-{}", index % 8),
            &format!("Perf conversation {index}"),
            Some(&agent_id),
        )?;
        // `create_session_for_agent` writes `starting`, which a snapshot counts
        // as not at rest; at rest is what makes an older conversation lazy.
        store.update_session_state(&id, "idle")?;
        let count = per_conversation + usize::from(index < remainder);
        for message in 0..count {
            let role = if message % 2 == 0 { "user" } else { "agent" };
            store.append_message(&id, "", role, &format!("{MESSAGE_TEXT} ({index}.{message})"))?;
            written += 1;
        }
    }
    println!(
        "{}",
        json!({"db": path.display().to_string(), "conversations": conversations + 1, "messages": written + long_turns * 2, "longSessionId": LONG_ID, "longMessages": long_turns * 2, "agentId": agent_id})
    );
    Ok(())
}
