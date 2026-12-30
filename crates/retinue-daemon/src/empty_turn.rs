//! A turn that produced nothing gets one bounded continuation (14 December 2026).
//!
//! The worst failure in a team of bots is silence that looks like success: a
//! provider can end a turn with no reply, no tool call and no error — a plan it
//! never carried out, an empty stream — and the conversation then shows a
//! finished turn with nothing in it. This module catches exactly that case and
//! sends one short follow-up, once per owner message, so the agent either
//! continues the work or says what is blocking it. Paperclip's run liveness is
//! the peer (`plan_only` / `empty_response` with a bounded continuation; see
//! `docs/research/deep-dive-2026-12-14/employee-ades.md` idea 2).
//!
//! What it deliberately does not do:
//!
//! - It never continues a turn started by an automation, an unattended run, a
//!   teammate (a side conversation or a relayed message), or a task run. Those
//!   are not the owner waiting for an answer.
//! - It never continues twice: the follow-up's own message carries
//!   `meta.kind == "empty_turn_continuation"`, so a continuation that also ends
//!   empty only posts a visible note.
//! - It never claims work happened. The notice says the agent finished without
//!   a reply, and the follow-up itself is the only prompt sent.

use crate::AppState;
use serde_json::{json, Value};

/// The one follow-up sent after an empty owner turn. Short, and it asks for no
/// new plan: the failure being caught is a plan that was never carried out.
pub(crate) const CONTINUE_TEXT: &str =
    "Your last turn ended without a reply: no answer and no tool call. Continue the work now and report what you did, or say plainly what is blocking you. Do not re-plan.";

/// What the owner reads when even the continuation produced nothing.
const UNANSWERED: &str =
    "The agent finished without a reply again. Send a message to try another approach.";

/// The setting. Absent means on; only an explicit `false` turns it off
/// (14 December 2026).
pub(crate) const SETTING: &str = "turns.continueEmpty";

fn enabled(st: &AppState) -> bool {
    st.db.settings().map(|settings| settings[SETTING] != false).unwrap_or(true)
}

/// A boxed task for the turn event loop to spawn. The event loop's own future is
/// reached by [`after_turn`] through `session_prompt_impl` -> `run_turn` ->
/// `serve_handle`, so the concrete boxed `Send` future breaks that cycle.
pub(crate) fn after_turn_task(
    st: AppState,
    session: String,
    turn: String,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move { after_turn(&st, &session, &turn).await })
}

/// Called after a turn completes. It decides from the database, and it is a
/// no-op for every turn that produced assistant text, a tool row, or was not an
/// owner message.
pub(crate) async fn after_turn(st: &AppState, session: &str, turn: &str) {
    if turn.is_empty() { return; }
    if !enabled(st) { return; }
    let Some((_, meta)) = st.db.session_latest_user_message(session).ok().flatten() else { return };
    // A continuation that also ended empty stops here: one owner message gets
    // one automatic follow-up, ever.
    if meta["kind"] == "empty_turn_continuation" {
        if st.db.turn_reply(session, turn).ok().flatten().is_none() && !st.db.turn_has_tools(turn).unwrap_or(true) {
            crate::team::note(st, session, UNANSWERED, json!({"kind":"empty_turn","status":"unanswered","turnId":turn})).await;
        }
        return;
    }
    if !owner_turn(st, session, &meta) { return; }
    if st.db.turn_reply(session, turn).ok().flatten().is_some() { return; }
    if st.db.turn_has_tools(turn).unwrap_or(true) { return; }
    // Exactly one completion may claim the follow-up, even if two arrive.
    if !st.db.claim_empty_turn_continuation(turn).unwrap_or(false) { return; }
    let request = json!({
        "sessionId": session,
        "text": CONTINUE_TEXT,
        "meta": {"kind":"empty_turn_continuation","continuationOf":turn},
    });
    // Boxed so the daemon's Send checks see one concrete future: this call
    // reaches `session_prompt_impl`, whose own future reaches the turn event
    // loop that calls back here (the continuation runs off that loop).
    let admitted = Box::pin(crate::prompting::session_prompt_for_continuation(st, request)).await;
    match admitted {
        Ok(_) => crate::team::note(
            st,
            session,
            "The agent finished without a reply. Asking it to continue once.",
            json!({"kind":"empty_turn","status":"continuing","turnId":turn}),
        ).await,
        Err(_) => {
            // The conversation moved on (a queued message took the slot, the
            // session was cancelled) or the follow-up could not be admitted.
            crate::team::note(st, session, UNANSWERED, json!({"kind":"empty_turn","status":"unanswered","turnId":turn})).await;
        }
    }
}

/// Whether this is an owner message in a conversation the owner is running:
/// never an automation, an unattended run, a task run, or a turn woken by a
/// teammate's message.
fn owner_turn(st: &AppState, session: &str, meta: &Value) -> bool {
    if matches!(
        meta["kind"].as_str(),
        Some("automation" | "task" | "auto_retry" | "auto_resend" | "watchdog_continuation" | "blob_message" | "blob_reply" | "blob_update")
    ) {
        return false;
    }
    let Ok(summary) = st.db.session_event_summary(session) else { return false };
    let link = &summary["link"];
    !crate::is_unattended(link) && link["kind"] != "side"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phase2a_tests::{state, TeamAdapter};
    use crate::Adapters;
    use std::sync::Arc;

    /// A conversation whose provider is a fake that answers at once, so the
    /// continuation really starts a turn.
    async fn state_with_team_adapter() -> (AppState, Arc<TeamAdapter>) {
        let (mut st, _) = state();
        // Every other daemon test runs with the continuation off (the shared
        // helper stores it false); these three exercise it, so turn it on.
        st.db.set_setting(super::SETTING, &json!(true)).unwrap();
        st.db.upsert_runtime(&json!({"id":"rt-test","provider":"codex","status":"online"})).unwrap();
        *st.runtimes.write().await = vec![json!({"id":"rt-test","provider":"codex","status":"online","executablePath":"unused-test-runtime","launchArgs":[]})];
        let adapter = Arc::new(TeamAdapter::default());
        st.adapters = Arc::new(Adapters {
            acp: st.adapters.acp.clone(),
            codex: adapter.clone(),
            claude: st.adapters.claude.clone(),
        });
        (st, adapter)
    }

    fn empty_turn(st: &AppState, session: &str, turn: &str, role: &str, text: &str, meta: Value) {
        st.db.create_session(session, "rt-test", "codex", ".", "Chat").unwrap();
        st.db.create_turn(turn, session).unwrap();
        st.db.append_message_with_data(session, turn, role, text, &json!({"meta": meta})).unwrap();
        st.db.update_turn_state(turn, "completed").unwrap();
        st.db.update_session_state(session, "completed").unwrap();
    }

    async fn wait_for_user_messages(st: &AppState, session: &str, count: usize) -> Vec<Value> {
        for _ in 0..250 {
            let messages = st.db.session_detail(session).unwrap()["messages"].as_array().cloned().unwrap_or_default();
            if messages.iter().filter(|message| message["role"] == "user").count() >= count { return messages; }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("timed out waiting for {count} user messages in {session}: {}", st.db.session_detail(session).unwrap()["messages"]);
    }

    async fn wait_for_prompt(adapter: &TeamAdapter, wanted: &str) -> Vec<String> {
        for _ in 0..250 {
            let prompts = adapter.prompts();
            if prompts.iter().any(|text| text.starts_with(wanted)) { return prompts; }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the follow-up prompt never reached the provider: {:?}", adapter.prompts());
    }

    #[tokio::test]
    async fn an_empty_owner_turn_gets_one_continuation() {
        let (st, adapter) = state_with_team_adapter().await;
        let session = "empty-owner";
        empty_turn(&st, session, "empty-turn-1", "user", "Fix the parser", Value::Null);
        after_turn(&st, session, "empty-turn-1").await;
        let messages = wait_for_user_messages(&st, session, 2).await;
        let prompts = wait_for_prompt(&adapter, CONTINUE_TEXT).await;
        assert_eq!(prompts.iter().filter(|text| text.starts_with(CONTINUE_TEXT)).count(), 1, "one follow-up is sent: {prompts:?}");
        let note = messages.iter().find(|message| message["role"] == "notice" && message["meta"]["kind"] == "empty_turn").expect("a visible note says what happened");
        assert_eq!(note["meta"]["status"], "continuing");
        let continuation = messages.iter().find(|message| message["role"] == "user" && message["meta"]["kind"] == "empty_turn_continuation").expect("the follow-up is marked");
        assert_eq!(continuation["meta"]["continuationOf"], "empty-turn-1");
        // A duplicate completion claims nothing: the turn is marked as continued.
        after_turn(&st, session, "empty-turn-1").await;
        assert_eq!(adapter.prompts().iter().filter(|text| text.starts_with(CONTINUE_TEXT)).count(), 1, "one owner message gets one continuation, never two");
    }

    #[tokio::test]
    async fn a_continuation_that_also_ends_empty_only_posts_a_note() {
        let (st, adapter) = state_with_team_adapter().await;
        let session = "empty-again";
        st.db.create_session(session, "rt-test", "codex", ".", "Chat").unwrap();
        st.db.create_turn("empty-turn-2", session).unwrap();
        st.db.append_message_with_data(session, "empty-turn-2", "user", CONTINUE_TEXT, &json!({"meta":{"kind":"empty_turn_continuation","continuationOf":"empty-turn-1"}})).unwrap();
        st.db.update_turn_state("empty-turn-2", "completed").unwrap();
        after_turn(&st, session, "empty-turn-2").await;
        assert!(adapter.prompts().is_empty(), "a continuation is never continued again");
        let messages = st.db.session_detail(session).unwrap()["messages"].as_array().cloned().unwrap_or_default();
        assert!(messages.iter().any(|message| message["role"] == "notice" && message["meta"]["kind"] == "empty_turn" && message["meta"]["status"] == "unanswered"), "the second empty turn is shown: {messages:?}");
    }

    #[tokio::test]
    async fn automation_task_and_teammate_turns_are_never_continued() {
        let (st, adapter) = state_with_team_adapter().await;
        // An automation run.
        st.db.create_session("auto", "rt-test", "codex", ".", "Run").unwrap();
        st.db.set_session_link("auto", &json!({"kind":"automation","automationId":"a","runId":"r"})).unwrap();
        st.db.create_turn("auto-turn", "auto").unwrap();
        st.db.append_message("auto", "auto-turn", "user", "Scheduled work").unwrap();
        st.db.update_turn_state("auto-turn", "completed").unwrap();
        after_turn(&st, "auto", "auto-turn").await;
        // A side conversation woken by a teammate.
        st.db.create_session("side", "rt-test", "codex", ".", "Side").unwrap();
        st.db.set_session_link("side", &json!({"kind":"side","peerAgentId":"peer","originSessionId":"boss"})).unwrap();
        st.db.create_turn("side-turn", "side").unwrap();
        st.db.append_message("side", "side-turn", "user", "Check the tests").unwrap();
        st.db.update_turn_state("side-turn", "completed").unwrap();
        after_turn(&st, "side", "side-turn").await;
        // The main conversation, but the newest message came from a teammate.
        st.db.create_session("main", "rt-test", "codex", ".", "Chat").unwrap();
        st.db.create_turn("main-turn", "main").unwrap();
        st.db.append_message_with_data("main", "main-turn", "user", "Review this diff", &json!({"meta":{"kind":"blob_message"}})).unwrap();
        st.db.update_turn_state("main-turn", "completed").unwrap();
        after_turn(&st, "main", "main-turn").await;
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let prompts = adapter.prompts();
        assert!(prompts.is_empty(), "none of these turns is continued: {prompts:?}");
        for session in ["auto", "side", "main"] {
            let messages = st.db.session_detail(session).unwrap()["messages"].as_array().cloned().unwrap_or_default();
            assert!(!messages.iter().any(|message| message["meta"]["kind"] == "empty_turn"), "{session} got no continuation note");
        }
    }
}
