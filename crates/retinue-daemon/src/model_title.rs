//! A conversation title written by a model from its first exchange
//! (28 November 2026, owner request: "they don't retitle the conversation based
//! on the context of the first message sent").
//!
//! `experiments::automatic_title` still names a conversation from the first
//! prompt's words the moment it is sent, so the list never shows an unnamed row.
//! This module replaces that name once, after the conversation's first reply, with
//! a short title a model writes from the first message and the start of the reply,
//! as T3 Code does (`apps/server/src/orchestration-v2/ThreadTitleRegenerationService.ts`).
//!
//! The rules, all from the owner's brief:
//!
//! - The conversation's own coding agent answers, in a separate one-shot process:
//!   its cheapest model where the runtime reports one, and lowest effort. Claude
//!   gets `claude -p` with no tools; Codex gets `codex exec --ephemeral` in the
//!   temp folder with a read-only sandbox. The other providers have no clean
//!   one-shot request, so they keep the rule title (never an error).
//! - The call runs after the reply, off the turn's own loop, with a hard time
//!   limit. A failure, a timeout or an answer that says NONE keeps the rule
//!   title silently.
//! - Only a row the rule titled is replaced: an owner rename (`title_override`)
//!   and a provider title (`data.titleSource = 'provider'`) win, and a side
//!   conversation is never retitled. `conversations.autoTitle` off means no
//!   call at all.
//! - Only the first reply of a conversation can do this, once.
//! - Nothing here logs the prompt, the reply or the title. The generated title is
//!   plain text, at most 48 characters, like the rule title.

use super::*;
use std::time::Duration;

/// How long the one-shot request may take before it is stopped and the rule
/// title stays. The turn never waits for it.
pub const TIMEOUT: Duration = follow_up::TIMEOUT;
/// How much of the first message and of the reply are sent.
const USER_CAP: usize = 2_000;
const REPLY_CAP: usize = 2_000;

/// What the provider is asked. It names the two parts and the answer's shape,
/// and nothing else: no project, no instructions, no transcript.
const INSTRUCTIONS: &str = "\
You name a conversation in a desktop coding app after its first exchange.
Below are the person's first message and the start of the assistant's reply.
Write a title of 2 to 6 words that says what the conversation is about.
- plain text on one line, at most 48 characters;
- a compact noun phrase or a clear action phrase, in the language they used;
- no quotes, no label, no explanation, no markdown, no trailing punctuation;
- do not copy the message, and do not name tools, files or models unless they are the subject;
- name the work itself, not whether it is done.
If the exchange does not say what it is about, answer with the single word NONE.";

/// Everything one title generation needs, resolved before the process starts.
/// Tests use [`prepare`] and [`apply`] directly, so the answer can be supplied
/// without a provider.
pub(crate) struct Plan {
    session: String,
    ask: follow_up::Ask,
}

#[cfg(test)]
impl Plan {
    pub(crate) fn ask(&self) -> &follow_up::Ask { &self.ask }
    pub(crate) fn session(&self) -> &str { &self.session }
}

/// Called after a turn completed. It decides quickly from the database and, when
/// a model title is due, asks for it off the turn's own loop.
pub async fn after_turn(st: &AppState, session: &str, turn: &str) {
    let Some(plan) = prepare(st, session, turn).await else { return; };
    let st = st.clone();
    tokio::spawn(async move {
        let Some((answer, _usage)) = follow_up::answer_with(&st, &plan.ask, TIMEOUT).await else { return; };
        apply(&st, &plan, &answer).await;
    });
}

/// Whether a model title may replace the stored one now, and the request to ask.
/// `None` means the rule title stays: another provider, a rename, a provider
/// title, a side conversation, the setting off, or any turn but the first reply.
pub(crate) async fn prepare(st: &AppState, session: &str, turn: &str) -> Option<Plan> {
    if !crate::auto_titles_enabled(&st.db.settings().unwrap_or(Value::Null)) { return None; }
    let brief = st.db.session_brief(session).ok()?;
    // A side conversation belongs to a teammate's brief and has no owner title.
    if brief["archived"] == true || brief["link"]["kind"] == "side" { return None; }
    // Only a title the automatic rule wrote may be replaced. An owner rename is
    // `titleOverride`, and the storage write refuses it as well.
    if brief["titleOverride"].is_string() { return None; }
    if brief["titleSource"].as_str() != Some("rule") { return None; }
    if st.db.session_replied_before(session, turn).ok()? { return None; }
    let user = st.db.turn_user_text(session, turn).ok().flatten()?;
    // An image-only first message says nothing a title could be written from;
    // the rule's "Shared 1 image" stays.
    if user.trim().is_empty() { return None; }
    let reply = st.db.turn_reply(session, turn).ok().flatten()?;
    let runtime = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == brief["runtimeId"]).cloned()?;
    let ask = ask_for(st, &brief, &runtime, prompt_for(&user, &reply))?;
    Some(Plan { session: session.to_owned(), ask })
}

/// Writes the answer as the conversation's title, if the row is still the one
/// [`prepare`] described. A rename or a provider title that arrived while the
/// request ran wins, because the storage write refuses anything but `rule`.
pub(crate) async fn apply(st: &AppState, plan: &Plan, answer: &str) {
    let Some(title) = normalize_title(answer) else { return; };
    if !crate::auto_titles_enabled(&st.db.settings().unwrap_or(Value::Null)) { return; }
    // The same title is no change; writing it would only emit an event.
    if st.db.session_brief(&plan.session).map(|brief| brief["title"].as_str() == Some(title.as_str())).unwrap_or(false) { return; }
    if let Ok(Some(summary)) = st.db.session_model_title(&plan.session, &title) {
        st.emit("session.changed", summary).await;
    }
}

/// Builds the one-shot command for this runtime, or `None` when the provider has
/// no clean way to answer a one-off question (see the module note).
fn ask_for(st: &AppState, brief: &Value, runtime: &Value, prompt: String) -> Option<follow_up::Ask> {
    let provider = brief["provider"].as_str()?;
    let spec = crate::runtime_from(runtime);
    if spec.executable.as_os_str().is_empty() { return None; }
    let agent_id = brief["agentId"].as_str().unwrap_or("").to_owned();
    let dir = std::env::temp_dir();
    match provider {
        "claude" => {
            let mut args = spec.args.clone();
            args.extend([
                "-p".to_owned(), "--output-format".to_owned(), "json".to_owned(),
                "--permission-mode".to_owned(), "default".to_owned(), "--no-session-persistence".to_owned(),
                // No tools at all: a title needs no file and runs nothing.
                "--tools".to_owned(), String::new(),
            ]);
            let model = cheap_model(st, runtime, "claude");
            if let Some(model) = model.as_ref() { args.push("--model".to_owned()); args.push(model.clone()); }
            // Lowest effort, like the follow-up suggestion's one-shot calls.
            args.extend(["--effort".to_owned(), "low".to_owned()]);
            Some(follow_up::Ask { provider: provider.to_owned(), runtime_id: spec.runtime_id, agent_id, model, program: spec.executable.into_os_string(), args, cwd: dir, output: None, prompt })
        }
        "codex" => {
            let out = dir.join(format!("retinue-title-{}.txt", Uuid::new_v4()));
            let mut args = spec.args.clone();
            args.extend([
                "exec".to_owned(), "--ephemeral".to_owned(), "--sandbox".to_owned(), "read-only".to_owned(),
                "--skip-git-repo-check".to_owned(), "-C".to_owned(), dir.to_string_lossy().into_owned(),
            ]);
            let model = cheap_model(st, runtime, "codex");
            if let Some(model) = model.as_ref() { args.push("--model".to_owned()); args.push(model.clone()); }
            // Lowest effort for the smallest useful answer.
            args.extend(["--config".to_owned(), "model_reasoning_effort=\"low\"".to_owned()]);
            args.extend([
                "--output-last-message".to_owned(), out.to_string_lossy().into_owned(), "-".to_owned(),
            ]);
            Some(follow_up::Ask { provider: provider.to_owned(), runtime_id: spec.runtime_id, agent_id, model, program: spec.executable.into_os_string(), args, cwd: dir, output: Some(out), prompt })
        }
        _ => None,
    }
}

/// The cheapest model the runtime itself reports, or `None` to leave the CLI its
/// own default. Claude's cheap family is Haiku; for Codex the small families are
/// named Mini, Luna, Spark and Flash. Only a model id the catalog carries is
/// ever sent, so an unknown or edited catalog never guesses.
fn cheap_model(st: &AppState, runtime: &Value, provider: &str) -> Option<String> {
    let models = crate::catalog::cached(st, runtime)?;
    let list = models.value["models"].as_array()?;
    let families: &[&str] = match provider {
        "claude" => &["haiku"],
        _ => &["mini", "luna", "spark", "flash"],
    };
    families.iter().find_map(|family| list.iter().find_map(|model| {
        let id = model["id"].as_str()?;
        id.to_ascii_lowercase().contains(family).then(|| id.to_owned())
    }))
}

/// The side question: the two parts, trimmed and bounded, and nothing else.
fn prompt_for(user: &str, reply: &str) -> String {
    format!("{INSTRUCTIONS}\n\n<first_message>\n{}\n</first_message>\n\n<reply>\n{}\n</reply>\n", clip(user, USER_CAP), clip(reply, REPLY_CAP))
}

/// At most `limit` characters, cut on a character boundary.
fn clip(text: &str, limit: usize) -> &str {
    match text.char_indices().nth(limit) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

/// One plain-text title: the first non-empty line, quotes and any label trimmed,
/// no trailing punctuation, whitespace collapsed, at most 48 characters like the
/// rule title (`experiments::truncate_title`). A model that says NONE, echoes a
/// placeholder or returns nothing means the rule title stays.
pub(crate) fn normalize_title(raw: &str) -> Option<String> {
    let line = raw.lines().map(str::trim).find(|line| !line.is_empty())?;
    let mut text = line.trim_start_matches(['"', '\'', '\u{201c}', '\u{2018}']).trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}']);
    for label in ["conversation title:", "title:", "name:"] {
        if text.to_ascii_lowercase().starts_with(label) { text = text[label.len()..].trim(); }
    }
    let text = text.trim_end_matches(['.', '!', '?', ':', ';', ',']).trim();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.trim_matches(['"', '\'', '\u{201c}', '\u{201d}']);
    if text.is_empty() || text.eq_ignore_ascii_case("none") || text.eq_ignore_ascii_case("no title") || text.eq_ignore_ascii_case("title") {
        return None;
    }
    Some(experiments::truncate_title(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_one_plain_line_without_quotes_or_trailing_punctuation() {
        assert_eq!(normalize_title("\"Fix the login redirect.\"").as_deref(), Some("Fix the login redirect"));
        assert_eq!(normalize_title("Title: Make the export button work!").as_deref(), Some("Make the export button work"));
        assert_eq!(normalize_title("\n\n  Add   a test for the empty case\nmore text").as_deref(), Some("Add a test for the empty case"));
        assert_eq!(normalize_title("NONE"), None);
        assert_eq!(normalize_title("none."), None);
        assert_eq!(normalize_title("title"), None);
        assert_eq!(normalize_title("   \n "), None);
    }

    #[test]
    fn a_long_title_is_cut_on_a_word_boundary_at_the_rule_limit() {
        let title = normalize_title("Please summarise the whole of this long document about release notes and gates").unwrap();
        assert!(title.chars().count() <= 48 && title.ends_with('…'), "{title}");
        assert!(!title.contains("  "));
    }

    #[test]
    fn the_prompt_carries_only_the_two_trimmed_parts() {
        let prompt = prompt_for(&"u".repeat(USER_CAP + 10), &"r".repeat(REPLY_CAP + 10));
        assert!(prompt.contains(&"u".repeat(USER_CAP)));
        assert!(!prompt.contains(&"u".repeat(USER_CAP + 1)), "not one character more");
        assert!(prompt.contains(&"r".repeat(REPLY_CAP)));
        assert!(!prompt.contains(&"r".repeat(REPLY_CAP + 1)));
        assert!(prompt.contains("<first_message>") && prompt.contains("<reply>"));
        assert!(prompt.contains("NONE"));
        assert!(!prompt.contains("project"), "no project, no paths, no transcript");
    }

    #[test]
    fn clipping_never_splits_a_character() {
        assert_eq!(clip("abcd", 2), "ab");
        assert_eq!(clip("éé", 1), "é");
    }
}
