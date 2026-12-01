//! Follow-up prompt suggestions (21 November 2026).
//!
//! After a turn completes in an attended conversation, the daemon may ask the
//! conversation's own provider CLI, in a separate one-shot process, for the next
//! prompt the owner would plausibly type. The answer becomes greyed ghost text in
//! the composer. It is held in memory only: never in the database, a log, a
//! backup or a push. The contract is in `docs/ipc-contract.md` ("Follow-up
//! suggestions") and the rule is in `docs/reference/invariants.md`.
//!
//! # How each runtime answers
//!
//! The command is [`one_shot`], shared with the model-written conversation
//! title (`model_title.rs`) so the two paths cannot drift. Claude runs
//! `claude -p` with no tools; Codex `exec --ephemeral` in the temp folder with a
//! read-only sandbox; OpenCode `run --format json --archived --standalone` with
//! the prompt on stdin; Antigravity `-p=` over its stream-json input. Pi, Qwen,
//! Grok and Gemini have commands too, but stay off in [`SUGGESTION_PROVIDERS`]
//! until their one-shot is proven on the owner's machine; Cursor has no clean
//! non-interactive form.
//!
//! Nothing here logs the owner's message, the reply or the suggestion.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// The suggestion is one line of at most this many characters.
pub const MAX_CHARS: usize = 200;
/// How long the one-shot side request may take before it is stopped and dropped.
pub const TIMEOUT: Duration = Duration::from_secs(20);
/// How much of the owner's last message and of the last reply are sent. Only
/// those two, trimmed, ever leave the machine for this call.
const USER_CAP: usize = 2_000;
const REPLY_CAP: usize = 4_000;
/// A quota window at or above this percentage counts as near the limit.
const NEAR_LIMIT_PERCENT: u64 = 90;
/// What a command may print into memory.
const MAX_OUTPUT_BYTES: usize = 64 * 1024;

/// The setting. Absent means on; only an explicit `false` turns it off.
pub const SETTING: &str = "chat.followUpSuggestions";

/// What the provider is asked. It names the two parts and the reply's shape,
/// and nothing else: no project, no instructions, no transcript.
const INSTRUCTIONS: &str = "\
You write one follow-up message for the person using a desktop coding app.
Below are the last message they sent and the assistant's last reply.
Write the single next message the person would plausibly type, in their voice:
- plain text on one line, at most 200 characters;
- the same language they used;
- no quotes, no label, no explanation, no markdown;
- a bare acknowledgement such as \"thanks\" is not useful.
If nothing sensible comes next, answer with the single word NONE.";

/// The suggestion held for one conversation.
struct Held {
    turn_id: String,
    text: String,
}

/// One generation in flight, and the token that cancels it.
struct Running {
    epoch: u64,
    cancel: Arc<tokio::sync::Notify>,
}

#[derive(Default)]
struct Inner {
    /// The suggestion the composer may show, one per conversation.
    held: HashMap<String, Held>,
    /// The conversation with a generation running: one at most.
    running: HashMap<String, Running>,
    /// Bumped whenever the owner sends, dismisses or a new turn starts, so an
    /// answer that arrives afterwards is dropped rather than shown.
    epoch: HashMap<String, u64>,
}

/// The follow-up suggestions this daemon holds. Memory only: a restart forgets
/// every one, which is the point.
#[derive(Default)]
pub struct FollowUp {
    inner: Mutex<Inner>,
}

impl FollowUp {
    /// Takes the one in-flight slot for a conversation and returns its epoch and
    /// cancel token, or `None` when one is already running there.
    fn begin(&self, session: &str) -> Option<(u64, Arc<tokio::sync::Notify>)> {
        let mut inner = self.inner.lock().ok()?;
        if inner.running.contains_key(session) { return None; }
        let epoch = inner.epoch.get(session).copied().unwrap_or(0) + 1;
        inner.epoch.insert(session.to_owned(), epoch);
        let cancel = Arc::new(tokio::sync::Notify::new());
        inner.running.insert(session.to_owned(), Running { epoch, cancel: cancel.clone() });
        Some((epoch, cancel))
    }

    /// Whether the answer for `epoch` still belongs to the conversation: the
    /// owner has not sent, dismissed or started a turn since it was asked.
    fn is_current(&self, session: &str, epoch: u64) -> bool {
        let Ok(inner) = self.inner.lock() else { return false };
        inner.epoch.get(session).copied() == Some(epoch)
            && inner.running.get(session).map(|running| running.epoch) == Some(epoch)
    }

    /// Frees the in-flight slot when the generation that took it finishes.
    fn finish(&self, session: &str, epoch: u64) -> bool {
        let Ok(mut inner) = self.inner.lock() else { return false };
        let mine = inner.running.get(session).map(|running| running.epoch) == Some(epoch);
        if mine { inner.running.remove(session); }
        mine && inner.epoch.get(session).copied() == Some(epoch)
    }

    /// Holds an answer, replacing any older one for the conversation.
    fn hold(&self, session: &str, turn: &str, text: String) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.held.insert(session.to_owned(), Held { turn_id: turn.to_owned(), text });
        }
    }

    /// Bumps the epoch, cancels a running generation and returns whether a
    /// suggestion was held. The caller announces the clear.
    fn clear(&self, session: &str) -> bool {
        let (held, cancel) = {
            let Ok(mut inner) = self.inner.lock() else { return false };
            *inner.epoch.entry(session.to_owned()).or_insert(0) += 1;
            let held = inner.held.remove(session).is_some();
            let cancel = inner.running.remove(session).map(|running| running.cancel);
            (held, cancel)
        };
        if let Some(cancel) = cancel { cancel.notify_waiters(); }
        held
    }

    fn get(&self, session: &str) -> Option<(String, String)> {
        let inner = self.inner.lock().ok()?;
        inner.held.get(session).map(|held| (held.turn_id.clone(), held.text.clone()))
    }
}

/// The two RPCs (`session.suggestion.get`, `session.suggestion.dismiss`). Both
/// are desktop only and answer from memory; neither writes anything.
pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    let session = p["sessionId"].as_str().filter(|id| !id.trim().is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    match method {
        "session.suggestion.get" => Ok(match st.follow_up.get(session).filter(|_| enabled(st)) {
            Some((turn_id, text)) => json!({"turnId":turn_id,"text":text}),
            None => Value::Null,
        }),
        "session.suggestion.dismiss" => Ok(json!({"sessionId":session,"cleared":clear(st, session).await})),
        _ => Err(derr("unsupported", "method is not supported", StatusCode::NOT_FOUND)),
    }
}

/// The setting's value: on unless the owner stored `false`.
pub fn enabled(st: &AppState) -> bool {
    st.db.settings().map(|settings| settings[SETTING] != false).unwrap_or(true)
}

/// The owner sent a message (or steered one) or a new turn started: the ghost
/// text goes, a running answer is cancelled, and the window is told if it was
/// showing one.
pub async fn clear(st: &AppState, session: &str) -> bool {
    let held = st.follow_up.clear(session);
    if held { st.emit("session.suggestion.cleared", json!({"sessionId":session})).await; }
    held
}

/// Why no suggestion is produced for this conversation, or `None` when one may
/// be. The words are for tests and for a person reading the code; nothing here
/// is logged and none of them is shown to the owner.
pub fn skip_reason(st: &AppState, session: &str, summary: &Value, user_meta: &Value, now: Instant) -> Option<&'static str> {
    if !enabled(st) { return Some("off"); }
    let link = &summary["link"];
    // An automation, and a task a schedule started, are the same rule.
    if crate::is_unattended(link) { return Some("unattended"); }
    // A side conversation is a teammate's; the owner has no composer to fill.
    if link["kind"] == "side" { return Some("side"); }
    // A conversation a paired device started is answered on that device.
    if link["startedFrom"].is_object() { return Some("remote"); }
    // A message a chat channel delivered is not the owner typing here.
    if user_meta["kind"] == "channel" { return Some("channel"); }
    if summary["modelLock"]["planMode"] == true || link["approvalMode"] == "plan" { return Some("plan"); }
    if summary["state"].as_str() == Some("limited") || limit_still_ahead(summary) { return Some("limited"); }
    if st.db.pending_question_exists(session).unwrap_or(false) { return Some("question"); }
    if near_limit(st, summary) { return Some("near_limit"); }
    // Only the conversation the owner is looking at, as Claude Code does: a
    // conversation nobody has on screen gets no suggestion and costs nothing.
    if !st.attention.focused(session, now) { return Some("unfocused"); }
    None
}

/// A usage limit whose reset is still ahead.
fn limit_still_ahead(summary: &Value) -> bool {
    summary["limitedUntil"].as_str()
        .and_then(|until| chrono::DateTime::parse_from_rfc3339(until).ok())
        .is_some_and(|until| until.to_utc() > chrono::Utc::now())
}

/// Whether the last reading of this provider's quota is at or near a limit. An
/// unread or stale quota never blocks a suggestion.
fn near_limit(st: &AppState, summary: &Value) -> bool {
    let provider = summary["provider"].as_str().unwrap_or("");
    let Ok(snapshots) = st.db.quota_snapshots() else { return false };
    let Some(row) = snapshots.iter().find(|row| row["provider"].as_str() == Some(provider)) else { return false };
    let snapshot = &row["snapshot"];
    if snapshot["ordinaryUsageAllowed"] == false { return true; }
    snapshot["limits"].as_array().is_some_and(|limits| limits.iter().any(|limit| {
        ["primary", "secondary"].iter().any(|window| {
            limit[*window]["usedPercent"].as_u64().is_some_and(|used| used >= NEAR_LIMIT_PERCENT)
        })
    }))
}

/// Called after a completed turn. It decides quickly from the database and, when
/// a suggestion is due, answers it off the turn's own event loop.
pub async fn after_turn(st: &AppState, session: &str, turn: &str) {
    if !enabled(st) { return; }
    let Ok(summary) = st.db.session_event_summary(session) else { return };
    let Some((user, user_meta)) = st.db.session_latest_user_message(session).ok().flatten() else { return };
    if skip_reason(st, session, &summary, &user_meta, Instant::now()).is_some() { return; }
    let Some(reply) = st.db.turn_reply(session, turn).ok().flatten() else { return };
    let Some(runtime) = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == summary["runtimeId"]).cloned() else { return };
    let Some(ask) = ask_for(st, &summary, &runtime, prompt_for(&user, &reply)) else { return };
    let user_message = st.db.session_latest_user_message_id(session).ok().flatten();
    let Some((epoch, cancel)) = st.follow_up.begin(session) else { return };
    let st = st.clone();
    let session = session.to_owned();
    let turn = turn.to_owned();
    tokio::spawn(async move {
        let answer = tokio::select! {
            _ = cancel.notified() => None,
            answer = answer_with(&st, &ask, TIMEOUT) => answer,
        };
        let Some((text, usage)) = answer else {
            st.follow_up.finish(&session, epoch);
            return;
        };
        // The answer is dropped unless nothing has moved since it was asked: a
        // new message, a dismissal or a new turn all bump the epoch.
        if !st.follow_up.is_current(&session, epoch) { return; }
        if !st.follow_up.finish(&session, epoch) { return; }
        if st.db.session_latest_user_message_id(&session).ok().flatten() != user_message { return; }
        if !enabled(&st) { return; }
        if let Some(usage) = usage { record_usage(&st, &session, &turn, &ask, usage); }
        st.follow_up.hold(&session, &turn, text.clone());
        // The text is never persisted: a content-free marker takes the sequence
        // number the event stream needs, and the suggestion itself is broadcast
        // live only. `docs/reference/invariants.md` says why.
        st.emit_live("session.suggestion.ready", json!({"sessionId":session}), "session.suggestion", json!({"sessionId":session,"turnId":turn,"text":text})).await;
    });
}

/// One one-shot side request, prepared from the runtime the conversation runs on.
/// The fields are crate-visible so the model-written conversation title
/// (28 November 2026) can build its own request and run it through
/// [`answer_with`]: the suggestion and the title share one exec path, one time
/// limit and one process-tree stop.
pub(crate) struct Ask {
    pub(crate) provider: String,
    pub(crate) runtime_id: String,
    /// The bot, so the call runs with the same account environment a turn would.
    pub(crate) agent_id: String,
    pub(crate) model: Option<String>,
    pub(crate) program: OsString,
    pub(crate) args: Vec<String>,
    pub(crate) cwd: PathBuf,
    /// Where a CLI reads its prompt when it has no stdin form (Grok's
    /// `--prompt-file`). Removed after the call.
    pub(crate) input: Option<PathBuf>,
    /// Where Codex writes its final message.
    pub(crate) output: Option<PathBuf>,
    pub(crate) prompt: String,
}

/// Providers whose one-shot has been run against the real CLI on this machine.
/// The rest have a command in [`one_shot`] but stay off until the owner proves
/// them; Cursor has no clean non-interactive form at all.
const SUGGESTION_PROVIDERS: &[(&str, bool)] = &[
    ("claude", true),
    ("codex", true),
    ("opencode", true),
    ("antigravity", true),
    ("pi", false),
    ("qwen", false),
    ("grok", false),
    ("gemini", false),
];

/// Whether this provider's one-shot is proven for suggestions.
pub(crate) fn suggestion_enabled(provider: &str) -> bool {
    SUGGESTION_PROVIDERS.iter().any(|(id, on)| *id == provider && *on)
}

/// Builds the command for one runtime, or `None` when it has no clean way to
/// answer a one-off question (see the module note). Only an allowlisted
/// provider gets a suggestion; the title path calls [`one_shot`] directly.
pub(crate) fn ask_for(st: &AppState, summary: &Value, runtime: &Value, prompt: String) -> Option<Ask> {
    let provider = summary["provider"].as_str()?;
    if !suggestion_enabled(provider) { return None; }
    // A suggestion is never worth guessing a model id: no cheap model the
    // runtime reports means no call at all.
    cheap_model(st, runtime, provider)?;
    one_shot(st, provider, runtime, summary["agentId"].as_str().unwrap_or(""), prompt)
}

/// The one one-shot command each provider has, shared with the model-written
/// conversation title (`model_title.rs`) so the two paths cannot drift.
pub(crate) fn one_shot(st: &AppState, provider: &str, runtime: &Value, agent_id: &str, prompt: String) -> Option<Ask> {
    let spec = crate::runtime_from(runtime);
    if spec.executable.as_os_str().is_empty() { return None; }
    let agent_id = agent_id.to_owned();
    let dir = std::env::temp_dir();
    let (args, model, input, output, prompt) = match provider {
        "claude" => {
            let mut args = spec.args.clone();
            args.extend([
                "-p".to_owned(), "--output-format".to_owned(), "json".to_owned(),
                "--permission-mode".to_owned(), "default".to_owned(), "--no-session-persistence".to_owned(),
                // No tools at all: a title or a suggestion needs no file and runs nothing.
                "--tools".to_owned(), String::new(),
            ]);
            let model = cheap_model(st, runtime, "claude");
            if let Some(model) = model.as_ref() { args.push("--model".to_owned()); args.push(model.clone()); }
            args.extend(["--effort".to_owned(), "low".to_owned()]);
            (args, model, None, None, prompt)
        }
        "codex" => {
            let out = dir.join(format!("retinue-one-shot-{}.txt", Uuid::new_v4()));
            let mut args = spec.args.clone();
            args.extend([
                "exec".to_owned(), "--ephemeral".to_owned(), "--sandbox".to_owned(), "read-only".to_owned(),
                "--skip-git-repo-check".to_owned(), "-C".to_owned(), dir.to_string_lossy().into_owned(),
            ]);
            let model = cheap_model(st, runtime, "codex");
            if let Some(model) = model.as_ref() { args.push("--model".to_owned()); args.push(model.clone()); }
            args.extend(["--config".to_owned(), "model_reasoning_effort=\"low\"".to_owned()]);
            args.extend([
                "--output-last-message".to_owned(), out.to_string_lossy().into_owned(), "-".to_owned(),
            ]);
            (args, model, None, Some(out), prompt)
        }
        // OpenCode 2.4: `run` reads the prompt from stdin when no message is
        // given (checked here), `--archived` keeps the throwaway session out of
        // the owner's list, and `--standalone` gives it a server of its own.
        "opencode" => {
            let model = cheap_model(st, runtime, provider)?;
            let mut args = spec.args.clone();
            args.extend(["run".to_owned(), "--format".to_owned(), "json".to_owned(), "--archived".to_owned(), "--standalone".to_owned()]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), None, None, prompt)
        }
        // Antigravity 1.5: `--print` takes no prompt from the command line, but
        // its stream-json input does. Plan mode keeps the throwaway turn
        // read-only. The model id itself names its level (`...-low`), so no
        // separate effort flag is passed.
        "antigravity" => {
            let model = cheap_model(st, runtime, provider)?;
            let mut args = spec.args.clone();
            args.extend([
                "-p=".to_owned(), "--input-format".to_owned(), "stream-json".to_owned(),
                "--output-format".to_owned(), "stream-json".to_owned(),
                "--mode".to_owned(), "plan".to_owned(), "--disable-slash-commands".to_owned(),
            ]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), None, None, framed(provider, &prompt))
        }
        // Qwen Code: `-p` is the headless switch, and structured input is its
        // documented stdin form. `--no-session-persistence` keeps no history,
        // and its reasoning ladder starts at low.
        "qwen" => {
            let model = cheap_model(st, runtime, provider)?;
            let mut args = spec.args.clone();
            args.extend([
                "-p".to_owned(), "--input-format".to_owned(), "stream-json".to_owned(),
                "--output-format".to_owned(), "stream-json".to_owned(),
                "--no-session-persistence".to_owned(),
                "--reasoning-effort".to_owned(), "low".to_owned(),
            ]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), None, None, framed(provider, &prompt))
        }
        // Pi: print mode with an in-memory session and no tools at all.
        "pi" => {
            let model = cheap_model(st, runtime, provider)?;
            let mut args = spec.args.clone();
            args.extend([
                "--print".to_owned(), "--no-session".to_owned(), "--no-tools".to_owned(),
                "--no-extensions".to_owned(), "--thinking".to_owned(), "off".to_owned(),
            ]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), None, None, prompt)
        }
        // Gemini CLI's headless mode: `-p` enters it, and stdin is appended to
        // the (empty) prompt. Its runtime is disabled today; the row is here so
        // an old conversation still gets a suggestion if it is ever turned back on.
        "gemini" => {
            let model = cheap_model(st, runtime, provider)?;
            let mut args = spec.args.clone();
            args.extend(["-p".to_owned(), String::new(), "-o".to_owned(), "json".to_owned(), "--skip-trust".to_owned()]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), None, None, prompt)
        }
        // Grok documents `--prompt-file` as its stdin-free one-shot form, so the
        // prompt goes to a file only this call reads and the answer comes back
        // as one JSON object in `text`.
        "grok" => {
            let model = cheap_model(st, runtime, provider)?;
            let input = dir.join(format!("retinue-one-shot-{}.txt", Uuid::new_v4()));
            std::fs::write(&input, &prompt).ok()?;
            let mut args = spec.args.clone();
            args.extend([
                "--prompt-file".to_owned(), input.to_string_lossy().into_owned(),
                "--output-format".to_owned(), "json".to_owned(),
                "--effort".to_owned(), "low".to_owned(), "--no-auto-update".to_owned(),
            ]);
            args.push("--model".to_owned()); args.push(model.clone());
            (args, Some(model), Some(input), None, prompt)
        }
        // Cursor's print mode takes the prompt as a command-line argument only
        // (its stdin support is undocumented and contradictory), so it keeps
        // the rule title and gets no suggestion.
        _ => return None,
    };
    Some(Ask {
        provider: provider.to_owned(), runtime_id: spec.runtime_id, agent_id, model,
        program: spec.executable.into_os_string(), args, cwd: dir, input, output, prompt,
    })
}

/// The one stdin frame a provider's structured input wants. A plain prompt
/// passes through for every CLI that reads text.
fn framed(provider: &str, prompt: &str) -> String {
    match provider {
        "antigravity" => format!("{}\n", serde_json::json!({"event":"user","message":{"role":"user","content":prompt}})),
        "qwen" => format!("{}\n", serde_json::json!({"type":"user","message":{"content":prompt}})),
        _ => prompt.to_owned(),
    }
}

/// The cheapest model the runtime itself reports. Claude's cheap family is
/// Haiku; Codex's small families are Mini, Luna, Spark and Flash. The other
/// providers get a model only when the catalog names one: a request that
/// guesses a model id would spend the owner's money on an unknown account.
/// OpenCode's effort is a `#variant` on `--model`; the runtime lists the levels
/// lowest first.
fn cheap_model(st: &AppState, runtime: &Value, provider: &str) -> Option<String> {
    let models = crate::catalog::cached(st, runtime)?;
    let list = models.value["models"].as_array()?;
    let families: &[&str] = match provider {
        "claude" => &["haiku"],
        "codex" => &["mini", "luna", "spark", "flash"],
        "opencode" => &["free", "flash", "mini", "haiku", "lite", "nano"],
        "antigravity" | "gemini" => &["flash-lite", "flash", "lite", "mini", "nano"],
        "qwen" => &["flash", "lite", "mini", "nano"],
        "pi" => &["haiku", "flash-lite", "flash", "mini", "lite", "nano"],
        "grok" => &["fast", "mini", "flash", "lite", "nano"],
        _ => return None,
    };
    // Claude and Codex keep the choice they have always made: the first model
    // whose id names a small family, or none at all (the CLI's own default).
    if provider == "claude" || provider == "codex" {
        return families.iter().find_map(|family| list.iter().find_map(|model| {
            let id = model["id"].as_str()?;
            id.to_ascii_lowercase().contains(family).then(|| id.to_owned())
        }));
    }
    for family in families {
        let matching = list.iter()
            .filter(|model| model["id"].as_str().is_some_and(|id| id.to_ascii_lowercase().contains(family)))
            .collect::<Vec<_>>();
        if matching.is_empty() { continue; }
        let model = matching.iter().find(|model| is_low_effort(model)).copied().unwrap_or(matching[0]);
        let id = model["id"].as_str()?.to_owned();
        return Some(lowest_variant(provider, model, id));
    }
    // Antigravity's catalog names its families without a cheapness word (Neon,
    // Carbon, Hydrogen, in 1.5.20), so the only signal the runtime gives is the
    // lowest level already in the id: take the first Gemini one, else the first.
    if provider == "antigravity" {
        let gemini_low = list.iter().find(|model| {
            is_low_effort(model) && model["id"].as_str().is_some_and(|id| id.to_ascii_lowercase().contains("gemini"))
        });
        if let Some(model) = gemini_low.or_else(|| list.iter().find(|model| is_low_effort(model))) {
            return model["id"].as_str().map(str::to_owned);
        }
    }
    // One model reported is the cheapest by definition; several with no cheap
    // family is a catalog we will not guess from.
    if list.len() == 1 { return list[0]["id"].as_str().map(str::to_owned); }
    None
}

/// Whether a reported model id already names the lowest reasoning level.
fn is_low_effort(model: &Value) -> bool {
    model["id"].as_str().is_some_and(|id| {
        let id = id.to_ascii_lowercase();
        id.ends_with("-low") || id.ends_with("-minimal") || id.ends_with("-none")
    })
}

/// OpenCode's lowest effort is the first real level the runtime reports;
/// `default` is the model's own choice, not a level.
fn lowest_variant(provider: &str, model: &Value, id: String) -> String {
    if provider != "opencode" { return id; }
    let Some(level) = model["supportedThinking"].as_array()
        .and_then(|levels| levels.iter().filter_map(Value::as_str).find(|level| *level != "default"))
    else { return id; };
    format!("{id}#{level}")
}

/// The side question: the two parts, trimmed and bounded, and nothing else.
fn prompt_for(user: &str, reply: &str) -> String {
    format!("{INSTRUCTIONS}\n\n<owner>\n{}\n</owner>\n\n<reply>\n{}\n</reply>\n", clip(user, USER_CAP), clip(reply, REPLY_CAP))
}

/// At most `limit` characters, cut on a character boundary.
fn clip(text: &str, limit: usize) -> &str {
    match text.char_indices().nth(limit) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

/// Runs one command with a time limit, its prompt on stdin, and its whole tree
/// stopped afterwards. No shell, no credential of its own: the CLI uses its own
/// stored sign-in, exactly as it does for a turn.
pub(crate) async fn answer_with(st: &AppState, ask: &Ask, limit: Duration) -> Option<(String, Option<Value>)> {
    let answer = answer_once(st, ask, limit).await;
    // A prompt file and a final-message file both live in the temporary folder
    // and are gone whatever happened, including a failed start.
    if let Some(path) = ask.input.as_ref() { let _ = std::fs::remove_file(path); }
    if let Some(path) = ask.output.as_ref() { let _ = std::fs::remove_file(path); }
    answer
}

/// The one run, before its temporary files are removed.
async fn answer_once(st: &AppState, ask: &Ask, limit: Duration) -> Option<(String, Option<Value>)> {
    let mut command = tokio::process::Command::new(&ask.program);
    retinue_process::prepare_command(&mut command);
    command
        .args(&ask.args)
        .current_dir(&ask.cwd)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    if let Ok(options) = crate::exec_options_for_session(st, &json!({"agentId": ask.agent_id})) { command.envs(options.env); }
    let mut child = command.spawn().ok()?;
    let tree = retinue_process::ProcessTree::attach(&mut child).ok()?;
    let prompt = ask.prompt.clone();
    let work = async move {
        use tokio::io::AsyncWriteExt;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt.as_bytes()).await;
            drop(stdin);
        }
        child.wait_with_output().await.ok()
    };
    let output = tokio::time::timeout(limit, work).await.ok().flatten();
    let _ = tree.terminate();
    output.filter(|output| output.status.success()).and_then(|output| interpret(ask, &output))
}

/// Reads the answer out of what the CLI printed, in its own shape. Every
/// provider the daemon can title a conversation for is here; a shape that does
/// not parse is silence, never the rule title read as text.
fn interpret(ask: &Ask, output: &std::process::Output) -> Option<(String, Option<Value>)> {
    if ask.provider == "codex" {
        let text = std::fs::read_to_string(ask.output.as_ref()?).ok()?;
        return normalize_answer(&text).map(|text| (text, None));
    }
    let raw = String::from_utf8_lossy(&output.stdout[..output.stdout.len().min(MAX_OUTPUT_BYTES)]).into_owned();
    let text = match ask.provider.as_str() {
        // OpenCode `run --format json`: one JSON event per line, its text parts
        // in `part.text` (`retinue` already reads the same shape in `evals/`).
        "opencode" => {
            let mut text = String::new();
            for event in ndjson(&raw) {
                let part = &event["part"];
                if part["type"] == "text" {
                    if let Some(chunk) = part["text"].as_str() { text.push_str(chunk); }
                }
            }
            text
        }
        // Antigravity `--output-format stream-json`: the final `result` event
        // carries the answer in `result.response`, and only `SUCCESS` is one.
        "antigravity" => {
            let mut text = None;
            for event in ndjson(&raw) {
                if event["event"] != "result" { continue; }
                if event["result"]["status"] != "SUCCESS" { return None; }
                text = event["result"]["response"].as_str().map(str::to_owned);
            }
            text?
        }
        // Qwen Code's stream-json ends with a Gemini-shaped `result` event.
        "qwen" => {
            let mut text = None;
            for event in ndjson(&raw) {
                if event["type"] != "result" { continue; }
                if event["is_error"] == true || event["subtype"] == "error" { return None; }
                text = event["result"].as_str().map(str::to_owned);
            }
            text?
        }
        // Grok's `--output-format json` is one object with the answer in `text`.
        "grok" => {
            let body = serde_json::from_str::<Value>(raw.trim()).ok()?;
            if body["type"] == "error" { return None; }
            body["text"].as_str()?.to_owned()
        }
        // Gemini CLI's headless JSON object carries the answer in `response`.
        "gemini" => {
            let body = serde_json::from_str::<Value>(raw.trim()).ok()?;
            if body["error"].is_object() || body["error"].is_string() { return None; }
            body["response"].as_str().or_else(|| body["result"].as_str())?.to_owned()
        }
        // Claude's JSON envelope, and the plain text of Pi's `--print`.
        _ => {
            let body = serde_json::from_str::<Value>(raw.trim()).ok();
            if body.as_ref().is_some_and(|body| body["is_error"] == true) { return None; }
            let usage = body.as_ref().and_then(|body| usage_of(body, ask.model.as_deref()));
            let text = body.as_ref().and_then(|body| body["result"].as_str()).map(str::to_owned).unwrap_or(raw);
            return normalize_answer(&text).map(|text| (text, usage));
        }
    };
    normalize_answer(&text).map(|text| (text, None))
}

/// The JSON objects in a newline-delimited stream, skipping any line that is
/// not one (a CLI's own warning on stdout never becomes the answer).
fn ndjson(raw: &str) -> impl Iterator<Item = Value> + '_ {
    raw.lines().filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
}

/// What the CLI reported for this call, in the shape the usage table keeps. A
/// CLI that reports no numbers gets no row: usage is never invented.
fn usage_of(body: &Value, model: Option<&str>) -> Option<Value> {
    let usage = &body["usage"];
    let number = |key: &str| usage[key].as_i64();
    let (input, output, read, written) = (number("input_tokens"), number("output_tokens"), number("cache_read_input_tokens"), number("cache_creation_input_tokens"));
    if [input, output, read, written].iter().all(Option::is_none) { return None; }
    let model = model.map(str::to_owned).or_else(|| body["modelUsage"].as_object().and_then(|models| models.keys().next().cloned()));
    Some(json!({"model":model,"inputTokens":input,"outputTokens":output,"cacheReadTokens":read,"cacheWriteTokens":written}))
}

/// One line, at most [`MAX_CHARS`], or nothing when the answer is empty or says
/// `NONE`. Quotes and a leading label are trimmed, because a model sometimes
/// wraps the message despite being asked not to.
fn normalize_answer(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut text = line.trim_start_matches(['"', '\'', '\u{201c}', '\u{2018}']).trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}']);
    for label in ["next:", "suggestion:", "prompt:"] {
        if text.to_ascii_lowercase().starts_with(label) { text = text[label.len()..].trim(); }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.eq_ignore_ascii_case("none") || text.eq_ignore_ascii_case("no suggestion") { return None; }
    Some(clip(&text, MAX_CHARS).to_owned())
}

/// Counts the call's usage where the runtime reported it, against the turn it
/// followed: the spend is real, so it belongs to that conversation.
fn record_usage(st: &AppState, session: &str, turn: &str, ask: &Ask, usage: Value) {
    let row = json!({
        "id": uuid::Uuid::new_v4().to_string(),
        "runtimeId": ask.runtime_id,
        "sessionId": session,
        "turnId": turn,
        "provider": ask.provider,
        "model": usage["model"],
        "timestamp": chrono::Utc::now().to_rfc3339(),
        "inputTokens": usage["inputTokens"],
        "outputTokens": usage["outputTokens"],
        "cacheReadTokens": usage["cacheReadTokens"],
        "cacheWriteTokens": usage["cacheWriteTokens"],
        "reasoningTokens": Value::Null,
        "source": "suggestion",
        "usageStatus": "partial",
    });
    let _ = st.db.insert_usage(&row);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_one_plain_line_and_none_means_nothing() {
        assert_eq!(normalize_answer("\"Run the tests\"").as_deref(), Some("Run the tests"));
        assert_eq!(normalize_answer("NEXT: Add the missing import").as_deref(), Some("Add the missing import"));
        assert_eq!(normalize_answer("\n\n  COULD   you explain why?  \nmore text").as_deref(), Some("COULD you explain why?"), "the first line only, one spacing");
        assert_eq!(normalize_answer("none"), None);
        assert_eq!(normalize_answer("NONE"), None);
        assert_eq!(normalize_answer("No suggestion"), None);
        assert_eq!(normalize_answer("   \n "), None);
        assert_eq!(normalize_answer(&"x".repeat(400)).unwrap().chars().count(), MAX_CHARS, "bounded");
    }

    #[test]
    fn the_prompt_carries_only_the_two_trimmed_parts() {
        let prompt = prompt_for(&"u".repeat(USER_CAP + 10), &"r".repeat(REPLY_CAP + 10));
        assert!(prompt.contains(&"u".repeat(USER_CAP)), "the last message, capped");
        assert!(!prompt.contains(&"u".repeat(USER_CAP + 1)), "and not one character more");
        assert!(prompt.contains(&"r".repeat(REPLY_CAP)));
        assert!(!prompt.contains(&"r".repeat(REPLY_CAP + 1)));
        assert!(prompt.contains("<owner>") && prompt.contains("<reply>"));
    }

    #[test]
    fn clipping_never_splits_a_character() {
        assert_eq!(clip("abcd", 2), "ab");
        assert_eq!(clip("abcd", 9), "abcd");
        assert_eq!(clip("éé", 1), "é", "a two-byte character is cut whole");
    }

    #[test]
    fn usage_is_taken_only_from_what_the_cli_reported() {
        let body = json!({"result":"x","usage":{"input_tokens":12,"output_tokens":3,"cache_read_input_tokens":4,"cache_creation_input_tokens":5}});
        let usage = usage_of(&body, Some("claude-haiku-5-5")).expect("reported numbers are counted");
        assert_eq!(usage["inputTokens"], json!(12));
        assert_eq!(usage["outputTokens"], json!(3));
        assert_eq!(usage["cacheReadTokens"], json!(4));
        assert_eq!(usage["cacheWriteTokens"], json!(5));
        assert_eq!(usage["model"], json!("claude-haiku-5-5"));
        assert!(usage_of(&json!({"result":"x"}), None).is_none(), "no numbers means no row, never a guess");
    }

    #[test]
    fn a_limit_counts_only_while_its_reset_is_ahead() {
        let ahead = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
        let past = (chrono::Utc::now() - chrono::Duration::minutes(10)).to_rfc3339();
        assert!(limit_still_ahead(&json!({"limitedUntil":ahead})));
        assert!(!limit_still_ahead(&json!({"limitedUntil":past})));
        assert!(!limit_still_ahead(&json!({})));
    }
}
