//! Antigravity's own sub-agents, followed from Antigravity's session records.
//!
//! The idea is T3 Code's `AntigravityChildWork.ts` (MIT, read in
//! `docs/research/antigravity-subagents-2026-12/`), rewritten here in Retinue's
//! own shape. Since `agy` 1.5 a sub-agent outlives the `invoke_subagent` call
//! that started it, and the ACP prompt returns while the child still works, so
//! the protocol alone cannot say a turn is finished.
//!
//! The 3 December 2026 `AGENTS.md` amendment is the contract, and it is narrow
//! on purpose:
//!
//! - Read-only, and only inside the profile folder: the session's inbox
//!   (`brain/<session>/.system_generated/messages`), the children's own inboxes
//!   and transcripts, and `subagents/<child>.json`. No credential or token file
//!   is ever opened, and nothing is written there.
//! - Every read has a size cap, and a path is resolved through `canonicalize`
//!   under the profile root, so no symlink leads out of it.
//! - A child is shown only when the parent's own record proves the parent
//!   launched it: the child's inbox carries the launch message with the tool
//!   call id the conversation already knows.
//! - When the records prove nothing (missing, linked, oversized, malformed)
//!   the answer is "none running", never a guess.
//! - Nothing here logs or stores a transcript: the steps become the ordinary
//!   normalized tool events, attached to the launch row, and nothing else.
//!
//! `agy` 1.5 on this machine writes, per session, `brain/<session>/` with
//! `.system_generated/logs/transcript.jsonl`, `.system_generated/messages/*.json`
//! (plus `read.json` receipts), `.system_generated/subagents/*.json` and
//! `.system_generated/steps/`; a child is another such session folder, and its
//! inbox holds the parent's launch message. The session database
//! (`conversations/<session>.db`) exists too, but the inbox route proves the
//! launch without opening it, so this module never touches SQLite.

use retinue_agent_core::{tool_activity, AgentEvent};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};

/// A turn held for Antigravity's children still ends after this long.
pub(crate) const HOLD_LIMIT: Duration = Duration::from_secs(30 * 60);
/// How often the records are re-read while a turn is held open.
pub(crate) const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// One message, a sub-agent record or a run of steps is read up to this size.
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// A child's transcript is read from its tail, up to this much ...
const TRANSCRIPT_BYTE_CAP: u64 = 256 * 1024;
/// ... and one batch of children shares this budget, however many ran.
const BATCH_TRANSCRIPT_BYTES: u64 = 512 * 1024;
/// Children shown for one launch call, and records examined to find them.
const MAX_CHILDREN: usize = 16;
const MAX_CHILD_RECORDS: usize = 1024;
/// Messages in one inbox, launch calls remembered in one session. agy never prunes
/// an inbox, and a long thread passes 500 (T3 Code saw it in real use, #51320, 8
/// December 2026); the old cap of 256 made a long thread prove nothing, so a turn
/// ended while its sub-agents still worked. Every file keeps `MAX_FILE_BYTES`, and
/// one inbox read keeps `MAX_INBOX_BYTES` in all.
const MAX_MESSAGE_FILES: usize = 8192;
const MAX_INBOX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_LAUNCHES: usize = 64;
/// Bounds on what becomes a row, so a chatty child cannot grow a row without end.
const TOOL_TEXT_CAP: usize = 8 * 1024;
const SUBAGENT_TEXT_CAP: usize = 16 * 1024;

const PRIORITY_HIGH: &str = "MESSAGE_PRIORITY_HIGH";
const PRIORITY_LOW: &str = "MESSAGE_PRIORITY_LOW";
const STATE_KILLED: &str = "SUBAGENT_STATE_KILLED";

/// A session or child id is a UUID-shaped name and nothing else, so it can never
/// carry a separator or climb out of the profile folder.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{kept}…")
}

/// The first line of a prompt, flattened, for a row title or description.
fn first_line(text: &str, limit: usize) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty()).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    clip(&line, limit)
}

/// Where `agy` keeps its profile. `GEMINI_HOME` is the CLI's own override; the
/// CLI's folder is `antigravity-cli`, and the desktop app's is `antigravity`.
pub(crate) fn profile_root() -> Option<PathBuf> {
    fn has_brain(path: &Path) -> bool {
        path.join("brain").is_dir()
    }
    let with_children = |base: &Path| {
        ["antigravity-cli", "antigravity"].into_iter().map(|name| base.join(name)).find(|path| has_brain(path))
    };
    if let Some(home) = std::env::var_os("GEMINI_HOME").filter(|value| !value.is_empty()) {
        let path = PathBuf::from(home);
        if has_brain(&path) {
            return Some(path);
        }
        if let Some(found) = with_children(&path) {
            return Some(found);
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let base = PathBuf::from(home).join(".gemini");
    with_children(&base).or_else(|| has_brain(&base).then_some(base))
}

/// Resolves `parts` under `root`, refusing anything that leaves it through a
/// symlink, junction or `..`. The path must exist.
fn managed(root: &Path, parts: &[&str]) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let mut path = root.clone();
    for part in parts {
        if part.is_empty() || *part == "." || *part == ".." || part.contains(['/', '\\']) {
            return None;
        }
        path.push(part);
    }
    let real = path.canonicalize().ok()?;
    real.starts_with(&root).then_some(real)
}

fn read_text(path: &Path, cap: u64) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > cap {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path).ok()?.take(cap).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&read_text(path, MAX_FILE_BYTES)?).ok()
}

/// The tail of a transcript, up to `cap` bytes, starting on a line boundary. An
/// empty tail is `Some("")`; a tail with no complete line is unreadable.
fn transcript_tail(path: &Path, cap: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let length = metadata.len();
    if length == 0 {
        return Some(String::new());
    }
    let start = length.saturating_sub(cap);
    let read_from = start.saturating_sub(1);
    file.seek(SeekFrom::Start(read_from)).ok()?;
    let mut bytes = Vec::with_capacity((length - read_from) as usize);
    file.take(length - read_from).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if start == 0 {
        return Some(text);
    }
    // The retained tail begins mid-line; drop that partial line.
    text.find('\n').map(|newline| text[newline + 1..].to_owned())
}

// ---------------------------------------------------------------------------
// The rows Antigravity's own coordination tools make
// ---------------------------------------------------------------------------

/// One worker a launch call started, as the call's own input describes it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Launch {
    pub tool_call_id: String,
    pub role: String,
    pub prompt: String,
    /// `swarm` names the child in its finished output; `invoke_subagent` does not.
    pub child: Option<String>,
}

/// The sub-agent launches seen in one conversation, newest last. It outlives a
/// turn: a child started two turns ago may still be the one working now.
#[derive(Clone, Default)]
pub(crate) struct Launches {
    items: Vec<Launch>,
    /// Children whose final steps have already been shown and which had
    /// reported, so a later turn does not wait on them again.
    settled: BTreeSet<String>,
}

impl Launches {
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|launch| launch.tool_call_id.as_str())
    }

    pub(crate) fn get(&self, tool_call_id: &str) -> Option<&Launch> {
        self.items.iter().find(|launch| launch.tool_call_id == tool_call_id)
    }

    pub(crate) fn settled(&self, child_id: &str) -> bool {
        self.settled.contains(child_id)
    }

    pub(crate) fn mark_settled(&mut self, child_id: &str) {
        self.settled.insert(child_id.to_owned());
    }

    /// Notes a `tool_call` that launches sub-agents, and the `tool_call_update`
    /// that reports a `swarm` child's id.
    pub(crate) fn note(&mut self, update: &Value) {
        let Some(id) = update["toolCallId"].as_str().map(str::trim).filter(|id| !id.is_empty() && id.len() <= 128) else { return };
        match update["sessionUpdate"].as_str().unwrap_or("") {
            "tool_call" => {
                if self.get(id).is_some() || self.items.len() >= MAX_LAUNCHES {
                    return;
                }
                let tool = tool_of(update).unwrap_or("");
                if tool.eq_ignore_ascii_case("invoke_subagent") || (tool.eq_ignore_ascii_case("swarm") && swarm_action(update).as_deref() == Some("add")) {
                    let launches = call_launches(tool, update.get("rawInput").unwrap_or(&Value::Null));
                    if launches.is_empty() {
                        // The call is still proof the parent launched something,
                        // even when its arguments cannot be read.
                        self.items.push(Launch { tool_call_id: id.to_owned(), role: String::new(), prompt: String::new(), child: None });
                    } else {
                        for (role, prompt) in launches {
                            if self.items.len() >= MAX_LAUNCHES {
                                break;
                            }
                            self.items.push(Launch { tool_call_id: id.to_owned(), role, prompt, child: None });
                        }
                    }
                }
            }
            "tool_call_update" => {
                let child = update["rawOutput"]["conversation_id"].as_str().map(str::trim).filter(|child| id_ok(child)).map(str::to_owned);
                if let Some(child) = child {
                    for launch in self.items.iter_mut().filter(|launch| launch.tool_call_id == id) {
                        launch.child = Some(child.clone());
                    }
                }
            }
            _ => {}
        }
    }
}

fn tool_name(update: &Value) -> Option<&str> {
    ["tool", "name"]
        .into_iter()
        .find_map(|key| update[key].as_str().map(str::trim).filter(|name| !name.is_empty()))
}

/// Antigravity names the tool in its own `tool` field in 1.5; older builds and
/// permission prompts only carry a title such as "Run invoke_subagent".
const KNOWN_TOOLS: &[&str] = &["invoke_subagent", "manage_subagents", "manage_task", "swarm", "post_message", "read_board", "swarm_wait"];

fn titled_tool(update: &Value) -> Option<&'static str> {
    let last = update["title"].as_str()?.split_whitespace().last()?.trim_end_matches('?');
    KNOWN_TOOLS.iter().copied().find(|tool| last.eq_ignore_ascii_case(tool))
}

fn tool_of(update: &Value) -> Option<&str> {
    tool_name(update).or_else(|| titled_tool(update))
}

fn action_of(input: &Value) -> Option<String> {
    ["Action", "action"]
        .into_iter()
        .find_map(|key| input[key].as_str().map(|action| action.trim().to_ascii_lowercase()))
        .filter(|action| !action.is_empty())
}

fn swarm_action(update: &Value) -> Option<String> {
    let input = update.get("rawInput").unwrap_or(&Value::Null);
    action_of(input)
}

/// The workers a launch call's input names: agy 1.5 sends one flat
/// `{Role, Prompt}`; earlier releases send `{Subagents: [{Role, Prompt}]}`;
/// `swarm add` sends a name, a brief and either tasks or a count.
fn call_launches(tool: &str, input: &Value) -> Vec<(String, String)> {
    if let Some(entries) = input["Subagents"].as_array() {
        return entries
            .iter()
            .map(|entry| (text_field(entry, &["Role", "role"]), text_field(entry, &["Prompt", "prompt"])))
            .collect();
    }
    if input["Role"].is_string() || input["role"].is_string() || input["Prompt"].is_string() || input["prompt"].is_string() {
        return vec![(text_field(input, &["Role", "role"]), text_field(input, &["Prompt", "prompt"]))];
    }
    if tool.eq_ignore_ascii_case("swarm") && action_of(input).as_deref() == Some("add") {
        return swarm_launches(input);
    }
    Vec::new()
}

fn text_field(value: &Value, keys: &[&str]) -> String {
    keys.iter().find_map(|key| value[*key].as_str()).map(str::trim).filter(|text| !text.is_empty()).map(|text| text.chars().take(4000).collect()).unwrap_or_default()
}

fn swarm_launches(input: &Value) -> Vec<(String, String)> {
    let name = text_field(input, &["name"]).trim_start_matches('@').to_owned();
    let brief = text_field(input, &["brief"]);
    let tasks: Vec<String> = input["tasks"].as_array().map(|tasks| tasks.iter().filter_map(Value::as_str).map(str::trim).filter(|task| !task.is_empty()).map(str::to_owned).collect()).unwrap_or_default();
    let requested = input["n"].as_f64().map(|n| n.trunc().max(0.0) as usize).unwrap_or(0);
    // The input is untrusted; a huge count must not become a launch per worker.
    let count = tasks.len().max(requested).clamp(1, 64);
    let role_suffix = {
        let role = text_field(input, &["role"]);
        if role.is_empty() || role == "worker" { String::new() } else { format!(" ({role})") }
    };
    let prompt_for = |task: &str| match (brief.is_empty(), task.is_empty()) {
        (false, false) => format!("{brief}\n\n{task}"),
        (false, true) => brief.clone(),
        _ => task.to_owned(),
    };
    if count == 1 {
        let task = tasks.first().cloned().unwrap_or_default();
        let role = if name.is_empty() { format!("Swarm worker{role_suffix}") } else { format!("@{name}{role_suffix}") };
        return vec![(role, prompt_for(&task))];
    }
    (0..count)
        .map(|index| {
            let task = tasks.get(index).cloned().unwrap_or_default();
            let role = if name.is_empty() { format!("Swarm worker {}{role_suffix}", index + 1) } else { format!("@{name}-{}{role_suffix}", index + 1) };
            (role, prompt_for(&task))
        })
        .collect()
}

/// A launch row's title and the `subagent` detail the window groups on, or
/// `None` when the call starts no child.
fn launch_row(tool: &str, input: &Value) -> Option<(String, Value)> {
    let launches = call_launches(tool, input);
    if launches.is_empty() {
        return None;
    }
    if launches.len() == 1 {
        let (role, prompt) = &launches[0];
        let description = first_line(prompt, 160);
        let title = match (role.is_empty(), description.is_empty()) {
            (false, false) => format!("{role}: {description}"),
            (false, true) => role.clone(),
            (true, false) => description.clone(),
            (true, true) => "Launched a sub-agent".to_owned(),
        };
        let subagent = json!({
            "type": clip(if role.is_empty() { "sub-agent" } else { role }, 120),
            "model": Value::Null,
            "description": if description.is_empty() { Value::Null } else { json!(description) },
        });
        return Some((clip(&title, 160), subagent));
    }
    let roles = launches.iter().map(|(role, _)| if role.is_empty() { "sub-agent" } else { role.as_str() }).collect::<Vec<_>>().join(", ");
    let title = format!("Launched {} sub-agents: {roles}", launches.len());
    Some((clip(&title, 160), json!({"type": format!("{} sub-agents", launches.len()), "model": Value::Null, "description": clip(&roles, 160)})))
}

/// The quiet row for a sub-agent management call: what it did, in three or four
/// words, with no "Run " prefix and no group of its own.
fn management_row(tool: &str, input: &Value) -> Option<String> {
    let action = action_of(input).unwrap_or_default();
    let title = match tool.to_ascii_lowercase().as_str() {
        "invoke_subagent" => return None,
        "manage_subagents" => match action.as_str() {
            "list" => "Listed sub-agents",
            "status" | "get" | "info" => "Checked sub-agents",
            "kill" | "stop" | "cancel" => "Stopped a sub-agent",
            "send" | "send_message" | "message" | "tell" => "Messaged a sub-agent",
            "wait" => "Waited for sub-agents",
            _ => "Managed sub-agents",
        }
        .to_owned(),
        "manage_task" => match action.as_str() {
            "list" => "Listed background tasks",
            "status" | "get" | "info" => "Checked a background task",
            "kill" | "stop" | "cancel" => "Stopped a background task",
            _ => "Managed a background task",
        }
        .to_owned(),
        "swarm" => match action.as_str() {
            "add" => return None,
            "kill" | "stop" => "Stopped a swarm worker".to_owned(),
            "status" => "Checked swarm status".to_owned(),
            "models" => "Listed swarm models".to_owned(),
            "model" => "Switched a swarm model".to_owned(),
            "title" => "Set the swarm title".to_owned(),
            "channel" => "Managed swarm channels".to_owned(),
            "join" => "Joined a swarm".to_owned(),
            _ => "Ran swarm".to_owned(),
        },
        "post_message" => {
            let channel = text_field(input, &["channel"]);
            if channel.is_empty() { "Posted to the swarm board".to_owned() } else { format!("Posted to #{}", channel.trim_start_matches('#')) }
        }
        "read_board" => if input["status"] == true { "Read swarm status".to_owned() } else { "Read the swarm board".to_owned() },
        "swarm_wait" => "Waited for the swarm board".to_owned(),
        _ => return None,
    };
    Some(clip(&title, 160))
}

/// Antigravity writes `(hidden)` in a tool row's title when it hides the call,
/// and its arguments use the tool's own PascalCase names, so the ordinary label
/// builder sees neither a title nor a target. This gives the arguments their
/// lowercase aliases, and the row a title from the tool itself.
fn hidden_title(tool: &str, kind: &str, raw_input: &Value) -> Option<String> {
    if tool.is_empty() {
        return None;
    }
    let input = normalize_input(raw_input);
    let raw = json!({"tool": tool, "name": tool, "input": input});
    let activity = tool_activity(kind, &raw, tool);
    let label = activity.label.trim();
    // The label is the tool's own name when the arguments carry no target, and
    // Agy's `(hidden)` is passed through as a title; neither says what happened.
    if label.is_empty() || label == "(hidden)" || label.eq_ignore_ascii_case("Tool call") || label.eq_ignore_ascii_case(tool) || label.eq_ignore_ascii_case(&tool.replace('_', " ")) {
        return Some(match activity.category {
            "read" => "Read a file".to_owned(),
            "file" => "Edited a file".to_owned(),
            "search" => "Searched files".to_owned(),
            "command" => "Ran a command".to_owned(),
            _ => clip(&format!("Used {}", tool.replace('_', " ")), 160),
        });
    }
    Some(clip(label, 160))
}

/// Lowercase aliases for Antigravity's argument names, and JSON text decoded, so
/// the existing label builder can read a target out of them.
fn normalize_input(value: &Value) -> Value {
    let decoded = match value {
        Value::String(text) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| value.clone()),
        other => other.clone(),
    };
    let Value::Object(object) = decoded else { return decoded };
    // The runtime records each argument as JSON text, so `"npm test"` arrives
    // quoted. Decoding one level is what makes the label readable.
    let object = object
        .iter()
        .map(|(key, value)| {
            let value = match value {
                Value::String(text) => serde_json::from_str::<Value>(text).unwrap_or_else(|_| value.clone()),
                _ => value.clone(),
            };
            (key.clone(), value)
        })
        .collect::<serde_json::Map<_, _>>();
    let mut input = object.clone();
    for (from, to) in [
        ("Path", "path"),
        ("AbsolutePath", "path"),
        ("File", "path"),
        ("TargetFile", "path"),
        ("DirectoryPath", "path"),
        ("SearchPath", "path"),
        ("CommandLine", "command"),
        ("command_line", "command"),
        ("Cwd", "cwd"),
        ("WorkingDirectory", "cwd"),
        ("Query", "query"),
        ("Pattern", "pattern"),
        ("Url", "url"),
        ("toolSummary", "label"),
    ] {
        if !input.contains_key(to) {
            if let Some(value) = object.get(from) {
                input.insert(to.to_owned(), value.clone());
            }
        }
    }
    Value::Object(input)
}

// ---------------------------------------------------------------------------
// The records: children at work, the parent's pending reply, their steps
// ---------------------------------------------------------------------------

struct Message {
    id: String,
    sender: String,
    priority: String,
    conversation_id: Option<String>,
    tool_call_id: Option<String>,
    tool_name: String,
}

fn message_of(value: Value) -> Option<Message> {
    if !value.is_object() {
        return None;
    }
    let source = &value["sourceMetadata"];
    let call = &source["tool"]["toolCall"];
    Some(Message {
        id: value["id"].as_str().unwrap_or("").to_owned(),
        sender: value["sender"].as_str().unwrap_or("").to_owned(),
        priority: value["priority"].as_str().unwrap_or("").to_owned(),
        conversation_id: source["conversationId"].as_str().or_else(|| source["tool"]["conversationId"].as_str()).map(str::to_owned),
        tool_call_id: call["id"].as_str().map(str::to_owned),
        tool_name: call["name"].as_str().unwrap_or("").to_owned(),
    })
}

/// A conversation's inbox, or `None` when it cannot be read whole: an oversized
/// or malformed message, a path that leaves the profile, more files than the cap
/// or more bytes than the inbox budget. A folder that does not exist is an empty
/// inbox. The caller fails closed on `None`.
fn read_inbox(root: &Path, session: &str) -> Option<Vec<Message>> {
    read_inbox_where(root, session, |_| true)
}

/// The inbox's messages that `agy` has not marked read. Read messages are skipped
/// before the cap and before they are opened, so a long thread's history costs
/// nothing here.
fn read_unread_inbox(root: &Path, session: &str, receipts: &BTreeMap<String, bool>) -> Option<Vec<Message>> {
    let unread = read_inbox_where(root, session, |stem| !receipts.get(stem).copied().unwrap_or(false))?;
    Some(unread.into_iter().filter(|message| message.id.is_empty() || !receipts.get(&message.id).copied().unwrap_or(false)).collect())
}

fn read_inbox_where(root: &Path, session: &str, keep: impl Fn(&str) -> bool) -> Option<Vec<Message>> {
    if !id_ok(session) {
        return None;
    }
    let mut raw = root.to_path_buf();
    for part in ["brain", session, ".system_generated", "messages"] {
        raw.push(part);
    }
    if !raw.exists() {
        return Some(Vec::new());
    }
    let directory = managed(root, &["brain", session, ".system_generated", "messages"])?;
    let mut names = std::fs::read_dir(&directory)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.ends_with(".json") && name != "read.json")
        .filter(|name| keep(name.trim_end_matches(".json")))
        .collect::<Vec<_>>();
    if names.len() > MAX_MESSAGE_FILES {
        return None;
    }
    names.sort();
    let mut spent = 0u64;
    names
        .into_iter()
        .map(|name| {
            let path = managed(root, &["brain", session, ".system_generated", "messages", &name])?;
            spent += std::fs::metadata(&path).ok()?.len();
            if spent > MAX_INBOX_BYTES {
                return None;
            }
            message_of(read_json(&path)?)
        })
        .collect()
}

fn read_receipts(root: &Path, session: &str) -> Option<BTreeMap<String, bool>> {
    let Some(path) = managed(root, &["brain", session, ".system_generated", "messages", "read.json"]) else {
        // Missing receipts mean nothing has been read yet, which is a fact.
        return Some(BTreeMap::new());
    };
    let value = read_json(&path)?;
    let object = value.as_object()?;
    Some(object.iter().filter_map(|(key, value)| value.as_bool().map(|read| (key.clone(), read))).collect())
}

/// The newest messages in a conversation's inbox, newest first, up to the file
/// and byte caps. A scan that runs out of budget keeps what it read: a recent
/// report proves a child finished, and an older message could only add to that
/// set. Failing the whole inbox closed on a long thread is what made a working
/// child read as "none running" (T3 Code #51320, 8 December 2026).
fn read_recent_inbox_with(root: &Path, session: &str, byte_cap: u64) -> Option<Vec<Message>> {
    if !id_ok(session) {
        return None;
    }
    let mut raw = root.to_path_buf();
    for part in ["brain", session, ".system_generated", "messages"] {
        raw.push(part);
    }
    if !raw.exists() {
        return Some(Vec::new());
    }
    let directory = managed(root, &["brain", session, ".system_generated", "messages"])?;
    let mut names = std::fs::read_dir(&directory)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.ends_with(".json") && name != "read.json")
        .collect::<Vec<_>>();
    if names.len() > MAX_MESSAGE_FILES {
        return None;
    }
    // agy names a message after its own id, so the name order is the newest
    // first without reading every file's metadata.
    names.sort_by(|left, right| right.cmp(left));
    let mut messages = Vec::new();
    let mut spent = 0u64;
    for name in names {
        let path = managed(root, &["brain", session, ".system_generated", "messages", &name])?;
        let size = std::fs::metadata(&path).ok()?.len();
        if spent + size > byte_cap {
            break;
        }
        spent += size;
        messages.push(message_of(read_json(&path)?)?);
    }
    Some(messages)
}

/// The children the parent's own record proves it launched. A child is at work
/// unless its message or idle notice is in the parent's inbox, or its record
/// says it was killed. Empty when the records prove nothing.
pub(crate) fn children(root: &Path, session: &str, launches: &Launches) -> Vec<Child> {
    children_with_budget(root, session, launches, MAX_INBOX_BYTES)
}

fn children_with_budget(root: &Path, session: &str, launches: &Launches, inbox_bytes: u64) -> Vec<Child> {
    if !id_ok(session) || launches.is_empty() {
        return Vec::new();
    }
    let Some(directory) = managed(root, &["brain", session, ".system_generated", "subagents"]) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&directory) else { return Vec::new() };
    let mut records = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .filter(|name| name.ends_with(".json"))
        .filter_map(|name| id_ok(name.trim_end_matches(".json")).then(|| name.trim_end_matches(".json").to_owned()))
        .collect::<Vec<_>>();
    if records.is_empty() {
        return Vec::new();
    }
    // Sorted before the cap, so which records are examined does not depend on
    // the order the folder lists them in.
    records.sort();
    records.truncate(MAX_CHILD_RECORDS);
    // A parent inbox that cannot be read at all proves nothing, so every child
    // reads as settled and the turn is not held; the steps can still be shown.
    // A scan that stops at the budget keeps the newest messages, so a recent
    // report still settles the child (the safe direction is waiting longer).
    let reported = read_recent_inbox_with(root, session, inbox_bytes).map(|messages| {
        messages
            .iter()
            .filter_map(|message| if message.sender == "system" { message.conversation_id.clone() } else if message.sender.is_empty() { None } else { Some(message.sender.clone()) })
            .collect::<BTreeSet<_>>()
    });
    let known = launches.ids().collect::<BTreeSet<_>>();
    let mut found = Vec::new();
    for child_id in records {
        let Some(record) = managed(root, &["brain", session, ".system_generated", "subagents", &format!("{child_id}.json")]).and_then(|path| read_json(&path)) else { continue };
        if record["conversationId"].as_str().is_some_and(|id| id != child_id) {
            continue;
        }
        // A `swarm` launch names its child in the parent's own finished output;
        // anything else is proven by the launch message in the child's inbox.
        let swarm = launches.items.iter().find(|launch| launch.child.as_deref() == Some(child_id.as_str()));
        let tool_call_id = match swarm {
            Some(launch) => launch.tool_call_id.clone(),
            None => {
                let Some(inbox) = read_inbox(root, &child_id) else { continue };
                let launch = inbox.iter().find(|message| {
                    message.sender == session
                        && matches!(message.tool_name.as_str(), "invoke_subagent" | "swarm")
                        && message.tool_call_id.as_deref().is_some_and(|id| known.contains(id))
                });
                let Some(launch) = launch else { continue };
                launch.tool_call_id.clone().unwrap_or_default()
            }
        };
        let killed = record["state"].as_str() == Some(STATE_KILLED);
        let at_work = !killed
            && reported.as_ref().is_some_and(|reported| !reported.contains(&child_id))
            && known.contains(tool_call_id.as_str());
        found.push(Child { child_id, tool_call_id, at_work });
        if found.len() >= MAX_CHILDREN {
            break;
        }
    }
    found
}

/// A child whose launch the parent's record proves, and whether it still works.
#[derive(Clone, Debug)]
pub(crate) struct Child {
    pub child_id: String,
    pub tool_call_id: String,
    pub at_work: bool,
}

/// True while `agy` has a wake queued for the session, or has dequeued it as the
/// trailing system step and not answered yet. The parent's follow-up reply is
/// still coming, so the turn is not finished. Fails closed to `false`.
pub(crate) fn pending_reply(root: &Path, session: &str) -> bool {
    if !id_ok(session) {
        return false;
    }
    let Some(receipts) = read_receipts(root, session) else { return false };
    let Some(unread) = read_unread_inbox(root, session, &receipts) else { return false };
    let unread_wake = unread.iter().any(|message| !message.id.is_empty() && message.priority == PRIORITY_HIGH);
    if unread_wake {
        return true;
    }
    let Some(transcript) = managed(root, &["brain", session, ".system_generated", "logs", "transcript.jsonl"]) else { return false };
    let Some(tail) = transcript_tail(&transcript, 64 * 1024) else { return false };
    let Some(step) = tail.lines().rev().find_map(|line| serde_json::from_str::<Value>(line).ok()) else { return false };
    step["type"].as_str() == Some("SYSTEM_MESSAGE")
        && step["content"].as_str().is_none_or(|content| content.contains(&format!("priority={PRIORITY_HIGH}")) || !content.contains(&format!("priority={PRIORITY_LOW}")))
}

/// One child's transcript steps that have not been turned into events yet.
/// The ids are stable (`child:<child>:<step>:...`), so a poll only adds what is
/// new; `settled` finishes a tool call whose result never arrived.
pub(crate) fn child_events(root: &Path, child: &Child, byte_cap: u64, settled: bool, emitted: &mut BTreeSet<String>) -> Vec<AgentEvent> {
    if !id_ok(&child.child_id) {
        return Vec::new();
    }
    let Some(transcript) = managed(root, &["brain", &child.child_id, ".system_generated", "logs", "transcript.jsonl"]) else { return Vec::new() };
    let Some(tail) = transcript_tail(&transcript, byte_cap) else { return Vec::new() };
    let steps = tail.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()).filter(|step| step.is_object()).collect::<Vec<_>>();
    let mut events = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let step_index = step["step_index"].as_u64().unwrap_or(index as u64);
        if step["type"].as_str() != Some("PLANNER_RESPONSE") {
            continue;
        }
        if let Some(text) = step["content"].as_str().map(str::trim).filter(|text| !text.is_empty()) {
            let id = format!("child:{}:{step_index}:text", child.child_id);
            if emitted.insert(id) {
                events.push(AgentEvent::SubagentText { parent_tool_call_id: child.tool_call_id.clone(), text: clip(text, SUBAGENT_TEXT_CAP) });
            }
        }
        let Some(calls) = step["tool_calls"].as_array().filter(|calls| !calls.is_empty()) else { continue };
        // Each call is answered by the steps that follow it, until the next turn.
        let results = steps[index + 1..].iter().take_while(|next| !matches!(next["type"].as_str(), Some("PLANNER_RESPONSE" | "USER_INPUT" | "SYSTEM_MESSAGE" | "CHECKPOINT"))).collect::<Vec<_>>();
        for (call_index, call) in calls.iter().enumerate() {
            let result = results.get(call_index).copied();
            let name = call["name"].as_str().unwrap_or("").trim();
            if name.is_empty() {
                continue;
            }
            let id = format!("child:{}:{step_index}:tool:{call_index}", child.child_id);
            let call_id = format!("{id}:call");
            let input = normalize_input(call.get("args").unwrap_or(&Value::Null));
            let kind = tool_kind(name);
            let raw = json!({"tool": name, "name": name, "input": input});
            let title = tool_activity(kind, &raw, name).label;
            if emitted.insert(call_id) {
                events.push(AgentEvent::ToolStarted { tool_call_id: id.clone(), kind: kind.into(), title: clip(&title, 160), raw: json!({"tool": name, "name": name, "rawInput": input}), parent_tool_call_id: Some(child.tool_call_id.clone()) });
            }
            let done = format!("{id}:done");
            let Some(result) = result else {
                if settled && emitted.insert(done) {
                    events.push(AgentEvent::ToolCompleted { tool_call_id: id, raw: json!({"status": "failed", "error": "The sub-agent ended before this step finished."}), parent_tool_call_id: Some(child.tool_call_id.clone()) });
                }
                continue;
            };
            if emitted.contains(&done) {
                continue;
            }
            let status = result["status"].as_str().unwrap_or("").trim().to_ascii_uppercase();
            let failed = matches!(status.as_str(), "ERROR" | "FAILED" | "CANCELED" | "CANCELLED");
            let running = matches!(status.as_str(), "RUNNING" | "PENDING" | "IN_PROGRESS");
            if running && !settled {
                continue;
            }
            let mut raw = json!({"status": if failed || running { "failed" } else { "completed" }});
            if let Some(output) = clean_output(result["content"].as_str()) {
                raw["output"] = json!(clip(&output, TOOL_TEXT_CAP));
            }
            if let Some(error) = result["error"].as_str().map(str::trim).filter(|error| !error.is_empty()) {
                raw["error"] = json!(clip(error, TOOL_TEXT_CAP));
            }
            emitted.insert(done);
            events.push(AgentEvent::ToolCompleted { tool_call_id: id, raw, parent_tool_call_id: Some(child.tool_call_id.clone()) });
        }
    }
    events
}

/// The size one child's transcript may read from, sharing a batch budget.
pub(crate) fn child_byte_cap(count: usize) -> u64 {
    TRANSCRIPT_BYTE_CAP.min(BATCH_TRANSCRIPT_BYTES / count.max(1) as u64)
}

/// Antigravity's repeated `Created At:` / `Completed At:` header lines are not
/// the tool's output.
fn clean_output(content: Option<&str>) -> Option<String> {
    let content = content?;
    let mut lines = content.lines();
    let mut body = String::new();
    while let Some(line) = lines.next() {
        if line.starts_with("Created At:") || line.starts_with("Completed At:") {
            continue;
        }
        body.push_str(line);
        body.push('\n');
        body.push_str(&lines.collect::<Vec<_>>().join("\n"));
        break;
    }
    let body = body.trim();
    (!body.is_empty()).then(|| body.to_owned())
}

/// The kind the window already draws for a tool's own name.
fn tool_kind(name: &str) -> &'static str {
    match name.to_ascii_lowercase().as_str() {
        "read_file" | "view_file" | "view_file_outline" | "view_code_item" | "list_dir" => "read",
        "edit_file" | "write_file" | "write_to_file" | "replace_file_content" | "multi_replace_file_content" => "edit",
        "run_command" | "bash" | "shell" => "execute",
        "grep_search" | "find_by_name" | "glob" | "ripgrep" => "search",
        "search_web" | "web_search" => "search",
        "read_url_content" | "fetch_url" => "fetch",
        _ => "other",
    }
}

/// One `tool_call` update rewritten for the conversation, or `None` when the
/// row needs no special treatment. `raw` replaces the update's own payload, so
/// the daemon sees the name, title and `subagent` detail this module chose.
pub(crate) fn tool_row(update: &Value) -> Option<(String, String, Value)> {
    if update["sessionUpdate"].as_str() != Some("tool_call") {
        return None;
    }
    let tool = tool_of(update)?;
    let input = update.get("rawInput").unwrap_or(&Value::Null);
    let kind = update["kind"].as_str().unwrap_or("other");
    if let Some((title, subagent)) = launch_row(tool, input) {
        let mut raw = update.clone();
        raw["subagent"] = subagent;
        return Some(("other".to_owned(), title, raw));
    }
    if let Some(title) = management_row(tool, input) {
        return Some((kind.to_owned(), title, update.clone()));
    }
    let title = update["title"].as_str().unwrap_or("").trim();
    if title.is_empty() || title == "(hidden)" {
        return hidden_title(tool, kind, input).map(|title| (kind.to_owned(), title, update.clone()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);

    fn temp_root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("retinue-agy-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(root: &Path, parts: &[&str], body: &str) {
        let mut path = root.to_path_buf();
        for part in parts {
            path.push(part);
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    fn launch(id: &str, role: &str, prompt: &str) -> Launches {
        let mut launches = Launches::default();
        launches.note(&json!({"sessionUpdate": "tool_call", "toolCallId": id, "tool": "invoke_subagent", "rawInput": {"Role": role, "Prompt": prompt}}));
        launches
    }

    fn child_record(root: &Path, parent: &str, child: &str, state: &str) {
        write(root, &["brain", parent, ".system_generated", "subagents", &format!("{child}.json")], &json!({"conversationId": child, "state": state, "subagentDescriptor": {"role": "researcher"}}).to_string());
    }

    fn child_inbox(root: &Path, parent: &str, child: &str, call: &str, message: Option<&str>) {
        write(root, &["brain", child, ".system_generated", "messages", "launch.json"], &json!({"id": "launch", "sender": parent, "recipient": child, "priority": PRIORITY_HIGH, "sourceMetadata": {"tool": {"conversationId": parent, "toolCall": {"id": call, "name": "invoke_subagent", "argumentsJson": "{\"Role\":\"researcher\",\"Prompt\":\"Audit the tests\"}"}}}}).to_string());
        if let Some(body) = message {
            write(root, &["brain", parent, ".system_generated", "messages", "report.json"], &json!({"id": "report", "sender": child, "recipient": parent, "priority": PRIORITY_HIGH, "content": body}).to_string());
        }
    }

    #[test]
    fn a_child_that_has_not_reported_is_at_work() {
        let root = temp_root();
        // The parent's inbox exists and holds nothing from the child yet.
        std::fs::create_dir_all(root.join("brain/parent/.system_generated/messages")).unwrap();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", None);
        let found = children(&root, "parent", &launch("call-1", "researcher", "Audit the tests"));
        assert_eq!(found.len(), 1);
        assert!(found[0].at_work, "nothing has reported it");
        assert_eq!(found[0].tool_call_id, "call-1");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_child_that_reported_or_was_killed_is_settled() {
        let root = temp_root();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", Some("done"));
        let found = children(&root, "parent", &launch("call-1", "researcher", "Audit the tests"));
        assert_eq!(found.len(), 1);
        assert!(!found[0].at_work, "its message is in the parent's inbox");

        let root = temp_root();
        std::fs::create_dir_all(root.join("brain/parent/.system_generated/messages")).unwrap();
        child_record(&root, "parent", "child-1", STATE_KILLED);
        child_inbox(&root, "parent", "child-1", "call-1", None);
        let found = children(&root, "parent", &launch("call-1", "researcher", "Audit the tests"));
        assert_eq!(found.len(), 1);
        assert!(!found[0].at_work, "a killed child never reports");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_child_the_launch_does_not_name_is_not_shown() {
        let root = temp_root();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", None);
        assert!(children(&root, "parent", &launch("other-call", "researcher", "Audit the tests")).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_swarm_child_is_proven_by_its_launch_output() {
        let root = temp_root();
        std::fs::create_dir_all(root.join("brain/parent/.system_generated/messages")).unwrap();
        child_record(&root, "parent", "child-2", "SUBAGENT_STATE_ALIVE");
        // No child inbox: a `swarm add` names the child in the parent's own output.
        let mut launches = Launches::default();
        launches.note(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-swarm", "tool": "swarm", "rawInput": {"action": "add", "name": "audit"}}));
        launches.note(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "call-swarm", "rawOutput": {"conversation_id": "child-2"}}));
        let found = children(&root, "parent", &launches);
        assert_eq!(found.len(), 1);
        assert!(found[0].at_work);
        assert_eq!(found[0].tool_call_id, "call-swarm");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn records_that_prove_nothing_read_as_none_running() {
        let root = temp_root();
        // No subagents folder at all.
        assert!(children(&root, "parent", &launch("call-1", "researcher", "x")).is_empty());
        // A record whose inbox is missing.
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        assert!(children(&root, "parent", &launch("call-1", "researcher", "x")).is_empty());
        // An id that could climb out of the folder is refused.
        assert!(children(&root, "..\\..", &launch("call-1", "researcher", "x")).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_oversized_or_overshared_inbox_proves_nothing() {
        let root = temp_root();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", None);
        let mut big = String::from("{");
        big.push_str(&"x".repeat(MAX_FILE_BYTES as usize));
        write(&root, &["brain", "parent", ".system_generated", "messages", "huge.json"], &big);
        let found = children(&root, "parent", &launch("call-1", "researcher", "x"));
        assert_eq!(found.len(), 1);
        assert!(!found[0].at_work, "an unreadable parent inbox fails closed");
        let mut receipt = BTreeSet::new();
        assert!(child_events(&root, &found[0], TRANSCRIPT_BYTE_CAP, true, &mut receipt).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// T3 Code #51320 (8 December 2026): agy never prunes an inbox, and a long
    /// thread passes 256 messages. That used to prove nothing, so a working child
    /// read as settled and the turn ended early.
    #[test]
    fn a_long_threads_inbox_still_proves_which_children_work() {
        let root = temp_root();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", None);
        let mut receipts = serde_json::Map::new();
        for index in 0..600 {
            let id = format!("old-{index:04}");
            write(&root, &["brain", "parent", ".system_generated", "messages", &format!("{id}.json")], &json!({"id": id, "sender": "system", "priority": "MESSAGE_PRIORITY_NORMAL"}).to_string());
            receipts.insert(id, json!(true));
        }
        write(&root, &["brain", "parent", ".system_generated", "messages", "read.json"], &Value::Object(receipts.clone()).to_string());
        let found = children(&root, "parent", &launch("call-1", "researcher", "x"));
        assert_eq!(found.len(), 1);
        assert!(found[0].at_work, "600 old messages still prove the child has not reported");
        assert!(!pending_reply(&root, "parent"), "every old message is read");
        write(&root, &["brain", "parent", ".system_generated", "messages", "wake.json"], &json!({"id": "wake", "sender": "system", "priority": PRIORITY_HIGH}).to_string());
        assert!(pending_reply(&root, "parent"), "an unread wake after 600 read messages is pending");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// 14 December 2026 (T3 Code #51320's other half): the inbox is read newest
    /// first, so an older history larger than the read budget cannot hide the
    /// report that says a child finished. The caps stay at T3's.
    #[test]
    fn the_newest_messages_are_read_first_and_a_budget_overrun_stays_safe() {
        const { assert!(MAX_MESSAGE_FILES >= 8192, "T3's inbox cap") };
        const { assert!(MAX_CHILD_RECORDS >= 1024, "T3's child-record cap") };
        let root = temp_root();
        child_record(&root, "parent", "child-1", "SUBAGENT_STATE_ALIVE");
        child_inbox(&root, "parent", "child-1", "call-1", None);
        // Three old messages, each larger than the tiny test budget, then the
        // newest: the child's report.
        for index in 0..3 {
            let body = json!({"id": format!("old-{index}"), "sender": "someone-else", "priority": "MESSAGE_PRIORITY_NORMAL", "content": "x".repeat(64)}).to_string();
            write(&root, &["brain", "parent", ".system_generated", "messages", &format!("00000{index}.json")], &body);
        }
        write(&root, &["brain", "parent", ".system_generated", "messages", "zzzz-report.json"], &json!({"id": "report", "sender": "child-1", "priority": PRIORITY_HIGH}).to_string());
        let found = children_with_budget(&root, "parent", &launch("call-1", "researcher", "x"), 120);
        assert_eq!(found.len(), 1);
        assert!(!found[0].at_work, "the newest report settles the child even though the old history is over budget");
        // A budget that cannot hold even the newest message keeps the child at
        // work: waiting longer is the safe direction, never ending the turn early.
        let found = children_with_budget(&root, "parent", &launch("call-1", "researcher", "x"), 1);
        assert_eq!(found.len(), 1);
        assert!(found[0].at_work, "an unreadable newest message cannot prove the child finished");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_pending_reply_is_read_from_the_inbox_and_the_transcript_tail() {
        let root = temp_root();
        write(&root, &["brain", "s", ".system_generated", "messages", "wake.json"], &json!({"id": "wake", "sender": "system", "priority": PRIORITY_HIGH}).to_string());
        assert!(pending_reply(&root, "s"), "an unread wake is pending");
        write(&root, &["brain", "s", ".system_generated", "messages", "read.json"], "{\"wake\":true}");
        assert!(!pending_reply(&root, "s"), "a read wake is not");
        write(&root, &["brain", "s", ".system_generated", "logs", "transcript.jsonl"], &format!("{}\n", json!({"step_index": 4, "type": "SYSTEM_MESSAGE", "content": "priority=MESSAGE_PRIORITY_HIGH"})));
        assert!(pending_reply(&root, "s"), "a dequeued wake with no answer yet is pending");
        write(&root, &["brain", "s", ".system_generated", "logs", "transcript.jsonl"], &format!("{}\n", json!({"step_index": 5, "type": "PLANNER_RESPONSE", "status": "DONE"})));
        assert!(!pending_reply(&root, "s"), "an answered wake is not pending");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_transcript_over_the_cap_is_read_from_its_tail() {
        let root = temp_root();
        let filler = (0..40_000).map(|index| json!({"step_index": index, "type": "GENERIC", "content": "x".repeat(16)})).collect::<Vec<_>>().into_iter().map(|step| step.to_string()).collect::<Vec<_>>().join("\n");
        let last = json!({"step_index": 40_001, "type": "PLANNER_RESPONSE", "content": "the last word"}).to_string();
        write(&root, &["brain", "child", ".system_generated", "logs", "transcript.jsonl"], &format!("{filler}\n{last}\n"));
        assert!(std::fs::metadata(root.join("brain/child/.system_generated/logs/transcript.jsonl")).unwrap().len() > TRANSCRIPT_BYTE_CAP);
        let child = Child { child_id: "child".into(), tool_call_id: "call-1".into(), at_work: true };
        let events = child_events(&root, &child, TRANSCRIPT_BYTE_CAP, false, &mut BTreeSet::new());
        assert!(matches!(events.first(), Some(AgentEvent::SubagentText { text, .. }) if text == "the last word"), "{events:?}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_childs_steps_become_events_under_the_launch_row() {
        let root = temp_root();
        let steps = [
            json!({"step_index": 0, "type": "SYSTEM_MESSAGE", "content": "launch prompt"}),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE", "content": "Checking the tests", "tool_calls": [{"name": "run_command", "args": {"CommandLine": "\"npm test\"", "Cwd": "\"C:\\\\work\""}}]}),
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": "Created At: now\nCompleted At: now\nok"}),
        ]
        .iter()
        .map(|step| step.to_string())
        .collect::<Vec<_>>()
        .join("\n");
        write(&root, &["brain", "child", ".system_generated", "logs", "transcript.jsonl"], &steps);
        let child = Child { child_id: "child".into(), tool_call_id: "call-1".into(), at_work: true };
        let mut emitted = BTreeSet::new();
        let events = child_events(&root, &child, TRANSCRIPT_BYTE_CAP, false, &mut emitted);
        assert!(matches!(&events[0], AgentEvent::SubagentText { parent_tool_call_id, text } if parent_tool_call_id == "call-1" && text == "Checking the tests"), "{events:?}");
        assert!(matches!(&events[1], AgentEvent::ToolStarted { tool_call_id, kind, title, parent_tool_call_id: Some(parent), .. } if tool_call_id == "child:child:1:tool:0" && kind == "execute" && title == "Ran npm test" && parent == "call-1"), "{events:?}");
        assert!(matches!(&events[2], AgentEvent::ToolCompleted { raw, parent_tool_call_id: Some(parent), .. } if raw["status"] == "completed" && raw["output"] == "ok" && parent == "call-1"), "{events:?}");
        // A second poll adds nothing.
        assert!(child_events(&root, &child, TRANSCRIPT_BYTE_CAP, false, &mut emitted).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn launch_rows_are_titled_from_the_role_and_prompt() {
        let row = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-1", "tool": "invoke_subagent", "title": "Run invoke_subagent", "rawInput": {"Role": "researcher", "Prompt": "Audit the tests\nand report"}})).expect("a launch row");
        assert_eq!(row.1, "researcher: Audit the tests");
        assert_eq!(row.2["subagent"]["type"], "researcher");
        assert_eq!(row.2["subagent"]["description"], "Audit the tests");
        let batch = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-2", "tool": "swarm", "title": "Run swarm", "rawInput": {"action": "add", "name": "audit", "n": 2}})).expect("a swarm launch row");
        assert_eq!(batch.1, "Launched 2 sub-agents: @audit-1, @audit-2");
        let management = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-3", "tool": "manage_subagents", "title": "Run manage_subagents", "rawInput": {"Action": "list"}})).expect("a management row");
        assert_eq!(management.1, "Listed sub-agents");
        assert_eq!(management.0, "other");
        // A swarm kill is a quiet row, not a group.
        assert!(management.2.get("subagent").is_none());
        assert_eq!(tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-4", "tool": "swarm", "title": "Run swarm", "rawInput": {"action": "kill", "name": "audit"}})).unwrap().1, "Stopped a swarm worker");
    }

    #[test]
    fn a_title_only_launch_call_is_still_a_launch_row() {
        let update = json!({"sessionUpdate": "tool_call", "toolCallId": "call-9", "title": "Run invoke_subagent", "rawInput": {"Role": "reviewer", "Prompt": "Review it"}});
        assert_eq!(tool_row(&update).unwrap().1, "reviewer: Review it");
        let mut launches = Launches::default();
        launches.note(&update);
        assert_eq!(launches.get("call-9").map(|launch| launch.role.as_str()), Some("reviewer"));
    }

    #[test]
    fn a_hidden_title_is_rebuilt_from_the_tools_own_arguments() {
        let row = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-1", "tool": "read_file", "kind": "read", "title": "(hidden)", "rawInput": {"Path": "C:\\\\work\\\\README.md", "StartLine": 1}})).expect("a rebuilt title");
        assert_eq!(row.1, "Read C:\\\\work\\\\README.md");
        let command = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-2", "tool": "run_command", "kind": "execute", "title": "(hidden)", "rawInput": {"CommandLine": "npm test"}})).expect("a rebuilt title");
        assert_eq!(command.1, "Ran npm test");
        // A hidden title with no target in its arguments still says what happened.
        let blind = tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-5", "tool": "write_file", "kind": "edit", "title": "(hidden)", "rawInput": {}})).expect("a rebuilt title");
        assert_eq!(blind.1, "Edited files");
        // An ordinary title is left alone.
        assert!(tool_row(&json!({"sessionUpdate": "tool_call", "toolCallId": "call-3", "tool": "read_file", "kind": "read", "title": "Read a.txt"})).is_none());
    }
}
