// 28 November 2026: the conversation title a model writes from the first
// exchange.
//
// What these tests prove: the rule title is replaced once, after the first reply,
// by what the conversation's own agent answers, and announced as `session.changed`;
// a second reply can never do it again; an owner rename, a provider title, a side
// conversation and `conversations.autoTitle` off all leave the rule title (and
// start no call); a provider with no clean one-shot request keeps the rule title;
// an answer that says nothing keeps it too; and the one prompt carries only the
// first message and the reply.
//
// Included into the daemon's own test module, so `state`, `dispatch`, `json!`,
// `Value`, `Instant`, `Duration`, `PathBuf`, `broadcast`, `EventEnvelope` and
// `p1b_dir` are in scope from `phase2a_tests`.

/// A Claude CLI replaced by a script the test controls. It records its arguments
/// and the prompt it was given, and prints `answer.txt` when it exists.
struct TitleStub {
    dir: PathBuf,
}

impl TitleStub {
    fn install(label: &str) -> Self {
        let dir = p1b_dir(&format!("model-title-{label}"));
        #[cfg(windows)]
        let (file, script) = ("claude.cmd", [
            "@echo off",
            "echo %* >> \"%~dp0calls.txt\"",
            "findstr \"^\" > \"%~dp0stdin.txt\"",
            "if exist \"%~dp0answer.txt\" type \"%~dp0answer.txt\"",
            "exit /b 0",
        ].join("\r\n"));
        #[cfg(unix)]
        let (file, script) = ("claude", [
            "#!/bin/sh",
            "d=$(dirname \"$0\")",
            "echo \"$@\" >> \"$d/calls.txt\"",
            "cat > \"$d/stdin.txt\"",
            "[ -e \"$d/answer.txt\" ] && cat \"$d/answer.txt\"",
            "exit 0",
        ].join("\n"));
        std::fs::write(dir.join(file), script).unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(dir.join(file), std::fs::Permissions::from_mode(0o755)).unwrap(); }
        Self { dir }
    }

    fn program(&self) -> PathBuf {
        if cfg!(windows) { self.dir.join("claude.cmd") } else { self.dir.join("claude") }
    }

    fn answer(&self, text: &str) { std::fs::write(self.dir.join("answer.txt"), text).unwrap(); }
    fn calls(&self) -> String { std::fs::read_to_string(self.dir.join("calls.txt")).unwrap_or_default() }
    fn stdin(&self) -> String { std::fs::read_to_string(self.dir.join("stdin.txt")).unwrap_or_default() }
}

impl Drop for TitleStub {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); }
}

const TITLE_SESSION: &str = "model-title-session";
const TITLE_TURN: &str = "model-title-turn";
const RULE_TITLE: &str = "Fix the login";
const FIRST_MESSAGE: &str = "Can you fix the login redirect?";
const FIRST_REPLY: &str = "Yes. The redirect keeps the query string now.";

/// A conversation whose automatic rule already wrote `RULE_TITLE`, with one
/// completed turn in it. The stub runtime is already the one `prepare` reads.
async fn title_fixture(label: &str) -> (AppState, broadcast::Receiver<EventEnvelope>, TitleStub, Value) {
    let (st, events) = state();
    let stub = TitleStub::install(label);
    let runtime = json!({"id":"rt-title","provider":"claude","status":"online","executablePath": stub.program().to_string_lossy()});
    *st.runtimes.write().await = vec![runtime.clone()];
    crate::catalog::seed(&st, &runtime, json!({"models":[{"id":"claude-haiku-5-5","displayName":"Haiku"},{"id":"claude-sonnet-5-5","displayName":"Sonnet"}]}));
    st.db.create_session(TITLE_SESSION, "rt-title", "claude", ".", "New chat").unwrap();
    st.db.update_session_state(TITLE_SESSION, "idle").unwrap();
    // What the first prompt does today: the rule title, and its provenance.
    let titled = st.db.session_auto_title(TITLE_SESSION, RULE_TITLE).unwrap();
    assert!(titled.is_some(), "the rule title is written while the row is still a default");
    assert_eq!(st.db.session_brief(TITLE_SESSION).unwrap()["titleSource"], "rule");
    st.db.create_turn(TITLE_TURN, TITLE_SESSION).unwrap();
    st.db.append_message_with_data(TITLE_SESSION, TITLE_TURN, "user", FIRST_MESSAGE, &json!({"meta":{"kind":"text"}})).unwrap();
    st.db.append_message(TITLE_SESSION, TITLE_TURN, "assistant", FIRST_REPLY).unwrap();
    (st, events, stub, runtime)
}

/// One more completed turn in the same conversation.
fn second_turn(st: &AppState) {
    st.db.create_turn("model-title-second", TITLE_SESSION).unwrap();
    st.db.append_message(TITLE_SESSION, "model-title-second", "user", "And the header?").unwrap();
    st.db.append_message(TITLE_SESSION, "model-title-second", "assistant", "Header fixed.").unwrap();
}

fn title_of(st: &AppState) -> String {
    st.db.session_brief(TITLE_SESSION).unwrap()["title"].as_str().unwrap_or("").to_owned()
}

/// The next event of one type, waiting up to ten seconds for it.
async fn title_event(events: &mut broadcast::Receiver<EventEnvelope>, kind: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "no {kind} event arrived");
        match tokio::time::timeout(remaining, events.recv()).await {
            Ok(Ok(event)) if event.event_type == kind => return event.payload,
            Ok(Ok(_)) => continue,
            _ => panic!("no {kind} event arrived"),
        }
    }
}

/// Waits for `done`, polling for up to ten seconds.
async fn title_until(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if done() { return; }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the condition never became true");
}

#[tokio::test]
async fn the_first_reply_replaces_the_rule_title_once_and_announces_it() {
    let (st, mut events, stub, _runtime) = title_fixture("once").await;
    stub.answer("{\"result\":\"\\\"Fix the login redirect.\\\"\"}");
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.is_some(), "the first reply is eligible");
    crate::model_title::after_turn(&st, TITLE_SESSION, TITLE_TURN).await;

    title_until(|| title_of(&st) == "Fix the login redirect").await;
    assert_eq!(st.db.session_brief(TITLE_SESSION).unwrap()["titleSource"], "model", "the model wrote it");
    // Announced exactly as a renamed conversation is, so the list updates live.
    let changed = title_event(&mut events, "session.changed").await;
    assert_eq!(changed["id"], json!(TITLE_SESSION));
    assert_eq!(changed["title"], json!("Fix the login redirect"));

    // The one call: cheapest reported model, no session, no tools, and only the
    // first message and reply in the prompt.
    let calls = stub.calls();
    assert!(calls.contains("--model claude-haiku-5-5"), "the cheapest model the runtime reports: {calls}");
    assert!(calls.contains("--no-session-persistence"), "{calls}");
    assert!(calls.contains("--effort low"), "lowest effort: {calls}");
    assert!(calls.contains("--tools"), "tools are switched off: {calls}");
    let sent = stub.stdin();
    assert!(sent.contains(FIRST_MESSAGE), "the first message is included");
    assert!(sent.contains(FIRST_REPLY), "the start of the reply is included");
    assert!(!sent.contains(TITLE_SESSION), "no ids leave for this call");

    // A second reply is not the first: no second call and no second write.
    second_turn(&st);
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, "model-title-second").await.is_none());
    crate::model_title::after_turn(&st, TITLE_SESSION, "model-title-second").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(stub.calls().lines().count(), 1, "exactly one title call, ever");
    assert_eq!(title_of(&st), "Fix the login redirect");
}

#[tokio::test]
async fn a_rename_never_overwrites_the_title_even_from_a_request_already_asked() {
    let (st, _events, stub, _runtime) = title_fixture("rename").await;
    stub.answer("Fix the login redirect");
    let plan = crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.expect("eligible before the rename");
    dispatch(&st, "session.rename", json!({"sessionId":TITLE_SESSION,"title":"My own title"})).await.unwrap();
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.is_none(), "a rename ends eligibility");
    crate::model_title::apply(&st, &plan, "Fix the login redirect").await;
    assert_eq!(title_of(&st), "My own title", "the answer that was already asked for does not win");
}

#[tokio::test]
async fn a_provider_title_is_never_overwritten_even_by_a_request_already_asked() {
    let (st, _events, stub, _runtime) = title_fixture("provider").await;
    stub.answer("Fix the login redirect");
    let plan = crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.expect("eligible before the provider title");
    assert!(st.db.session_provider_title(TITLE_SESSION, "Provider's title").unwrap().is_some());
    assert_eq!(st.db.session_brief(TITLE_SESSION).unwrap()["titleSource"], "provider");
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.is_none(), "a provider title ends eligibility");
    crate::model_title::apply(&st, &plan, "Fix the login redirect").await;
    assert_eq!(title_of(&st), "Provider's title");
}

#[tokio::test]
async fn a_side_conversation_title_is_never_rewritten() {
    let (st, _events, stub, _runtime) = title_fixture("side").await;
    stub.answer("Fix the login redirect");
    st.db.set_session_link(TITLE_SESSION, &json!({"kind":"side","peerAgentId":"peer","originSessionId":"origin"})).unwrap();
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.is_none());
    crate::model_title::after_turn(&st, TITLE_SESSION, TITLE_TURN).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(stub.calls().is_empty(), "a side conversation costs no call");
    assert_eq!(title_of(&st), RULE_TITLE);
}

#[tokio::test]
async fn the_setting_off_makes_no_title_call_at_all() {
    let (st, _events, stub, _runtime) = title_fixture("off").await;
    stub.answer("Fix the login redirect");
    dispatch(&st, "settings.set", json!({"key":"conversations.autoTitle","value":false})).await.unwrap();
    assert!(crate::model_title::prepare(&st, TITLE_SESSION, TITLE_TURN).await.is_none());
    crate::model_title::after_turn(&st, TITLE_SESSION, TITLE_TURN).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(stub.calls().is_empty(), "off means no model call either");
    assert_eq!(title_of(&st), RULE_TITLE);
}

#[tokio::test]
async fn a_silent_answer_or_a_missing_runtime_keeps_the_rule_title() {
    // The stub runs but says nothing: the model failed to produce a title.
    let (st, _events, stub, _runtime) = title_fixture("silent").await;
    crate::model_title::after_turn(&st, TITLE_SESSION, TITLE_TURN).await;
    title_until(|| !stub.calls().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(title_of(&st), RULE_TITLE);
    assert_eq!(st.db.session_brief(TITLE_SESSION).unwrap()["titleSource"], "rule", "still the rule's title");

    // A runtime whose executable is gone fails to start, and that is silent too.
    let (st, _events, _stub, _runtime) = title_fixture("missing").await;
    let missing = json!({"id":"rt-title","provider":"claude","status":"online","executablePath": p1b_dir("title-missing").join("nope.cmd").to_string_lossy()});
    *st.runtimes.write().await = vec![missing];
    crate::model_title::after_turn(&st, TITLE_SESSION, TITLE_TURN).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(title_of(&st), RULE_TITLE);
}

#[tokio::test]
async fn a_provider_without_a_clean_one_shot_keeps_the_rule_title() {
    let (st, _events) = state();
    st.db.create_session("title-other", "rt-other", "opencode", ".", "New chat").unwrap();
    st.db.update_session_state("title-other", "idle").unwrap();
    assert!(st.db.session_auto_title("title-other", RULE_TITLE).unwrap().is_some());
    st.db.create_turn("title-other-turn", "title-other").unwrap();
    st.db.append_message("title-other", "title-other-turn", "user", FIRST_MESSAGE).unwrap();
    st.db.append_message("title-other", "title-other-turn", "assistant", FIRST_REPLY).unwrap();
    *st.runtimes.write().await = vec![json!({"id":"rt-other","provider":"opencode","status":"online","executablePath":"opencode"})];
    assert!(crate::model_title::prepare(&st, "title-other", "title-other-turn").await.is_none());
    crate::model_title::after_turn(&st, "title-other", "title-other-turn").await;
    assert_eq!(st.db.session_brief("title-other").unwrap()["title"], RULE_TITLE);
}

#[tokio::test]
async fn codex_gets_its_smallest_reported_model_for_the_title_and_low_effort() {
    let (st, _events) = state();
    let codex = json!({"id":"rt-title","provider":"codex","status":"online","executablePath":"codex"});
    *st.runtimes.write().await = vec![codex.clone()];
    crate::catalog::seed(&st, &codex, json!({"models":[{"id":"gpt-6-astra","displayName":"Astra"},{"id":"gpt-5.4-mini","displayName":"Mini"}]}));
    st.db.create_session("codex-title", "rt-title", "codex", ".", "New chat").unwrap();
    st.db.update_session_state("codex-title", "idle").unwrap();
    assert!(st.db.session_auto_title("codex-title", RULE_TITLE).unwrap().is_some());
    st.db.create_turn("codex-title-turn", "codex-title").unwrap();
    st.db.append_message("codex-title", "codex-title-turn", "user", FIRST_MESSAGE).unwrap();
    st.db.append_message("codex-title", "codex-title-turn", "assistant", FIRST_REPLY).unwrap();
    let plan = crate::model_title::prepare(&st, "codex-title", "codex-title-turn").await.expect("codex has a clean one-shot call");
    assert_eq!(plan.session(), "codex-title");
    assert_eq!(plan.ask().provider, "codex");
    assert_eq!(plan.ask().model.as_deref(), Some("gpt-5.4-mini"), "the smallest family the runtime reports");
    let args = plan.ask().args.join(" ");
    assert!(args.contains("exec --ephemeral"), "{args}");
    assert!(args.contains("--sandbox read-only"), "{args}");
    assert!(args.contains("model_reasoning_effort=\"low\""), "lowest effort: {args}");
    assert_eq!(plan.ask().args.last().map(String::as_str), Some("-"), "the prompt arrives on stdin");
}

#[tokio::test]
async fn an_image_only_first_message_keeps_the_rule_title() {
    let (st, _events, _stub, _runtime) = title_fixture("image").await;
    // The rule named an image-only prompt "Shared 1 image"; there is no text to
    // title from, so the model is not asked.
    st.db.create_session("title-image", "rt-title", "claude", ".", "New chat").unwrap();
    st.db.update_session_state("title-image", "idle").unwrap();
    assert!(st.db.session_auto_title("title-image", "Shared 1 image").unwrap().is_some());
    st.db.create_turn("title-image-turn", "title-image").unwrap();
    st.db.append_message("title-image", "title-image-turn", "user", "").unwrap();
    st.db.append_message("title-image", "title-image-turn", "assistant", "A blue square.").unwrap();
    assert!(crate::model_title::prepare(&st, "title-image", "title-image-turn").await.is_none());
    assert_eq!(title_of(&st), RULE_TITLE, "the other conversation is untouched");
}
