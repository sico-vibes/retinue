//! Resolving a delivery that was never acknowledged, by asking the provider's
//! own record instead of guessing.
//!
//! A start timeout ends a turn without `PromptAccepted`. Retinue has already
//! replaced the connection and resumed the provider session, so the adapter can
//! read the replayed history: present means the agent has the message, absent
//! means it never got there. Only an absent answer is followed by one automatic
//! resend; "cannot tell" keeps today's card and never resends.

use super::*;

/// The one sentence a conversation shows after Retinue sends a message again.
pub(crate) const AUTO_RESEND_NOTE: &str = "Retinue restarted the coding agent and sent your message again.";

/// The original message text and the parts of it that must travel again.
pub(crate) struct Resend {
    text: String,
    attachments: Value,
    reply_to: Value,
    annotations: Value,
}

/// The resends waiting for their turn. The forwarder only records the ids; a
/// loop outside the turn's own future sends them, so the prompt path never
/// becomes part of the forwarder's type.
#[derive(Default)]
pub(crate) struct Pending {
    items: std::sync::Mutex<std::collections::VecDeque<(String, String)>>,
    notify: tokio::sync::Notify,
}

impl Pending {
    pub(crate) fn queue(&self, sid: &str, turn: &str) {
        {
            let mut items = self.items.lock().unwrap();
            if items.iter().any(|(waiting_sid, waiting_turn)| waiting_sid == sid && waiting_turn == turn) { return; }
            items.push_back((sid.to_owned(), turn.to_owned()));
        }
        self.notify.notify_one();
    }

    fn next_pending(&self) -> Option<(String, String)> { self.items.lock().unwrap().pop_front() }
}

fn user_message<'a>(session: &'a Value, turn: &str) -> Option<&'a Value> {
    session["messages"].as_array()?.iter().find(|message| {
        message["turnId"] == turn && message["role"] == "user" && message["meta"]["kind"] != "steer"
    })
}

fn resend_of(message: &Value, text: &str) -> Resend {
    Resend {
        text: text.to_owned(),
        attachments: message["attachments"].clone(),
        reply_to: message["meta"]["replyTo"].clone(),
        annotations: message["meta"]["annotations"].clone(),
    }
}

/// How long a provider's own record may take to answer the delivery question.
/// A probe that does not answer is "cannot tell", exactly as an error is.
pub(crate) const DELIVERY_CHECK_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Asks the adapter what the provider recorded for this turn's message.
///
/// Returns the message to send again only when the provider proved it absent.
/// A present answer is recorded as acknowledged; anything else is left as the
/// unknown delivery the terminal turn already carries.
pub(crate) async fn resolve_start_timeout(st: &AppState, sid: &str, turn: &str) -> Option<Resend> {
    // An unattended run keeps today's rules: it is never resent here.
    let Ok(session) = st.db.session_detail(sid) else { return None };
    if is_unattended(&session["link"]) { return None; }
    let data = st.db.turn_data(turn).unwrap_or(Value::Null);
    // One resend per message. A turn that is itself a resend is never resent
    // again, so two timeouts in a row cannot send the text three times.
    if data["autoResent"].as_bool() == Some(true) || data["resendOf"].is_string() { return None; }
    let message = user_message(&session, turn)?;
    let text = message["content"].as_str().unwrap_or("").trim().to_owned();
    if text.is_empty() { return None; }
    let active = st.sessions.lock().await.get(sid).cloned()?;
    let verdict = match tokio::time::timeout(DELIVERY_CHECK_LIMIT, active.adapter.last_user_message_recorded(&active.handle, &text)).await {
        Ok(Ok(Some(present))) => Some(present),
        _ => None,
    };
    match verdict {
        Some(true) => {
            let _ = st.db.merge_turn_data(turn, &json!({"delivery":"acknowledged","deliverySource":"session_history"}));
            None
        }
        Some(false) => {
            // The normal retry would send "Please continue." on top of a message
            // Retinue is about to send itself, so its decision is recorded here.
            let _ = st.db.merge_turn_data(turn, &json!({
                "delivery":"absent",
                "deliverySource":"session_history",
                "autoResent":true,
                "resendPending":true,
                "retryDecision":{"decision":"decline","reason":"delivery_resent","at":Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)},
            }));
            Some(resend_of(message, &text))
        }
        _ => None,
    }
}

/// Sends the resolved message again, exactly once, and says so in the
/// conversation. A failed send returns the delivery to unknown so the owner's
/// card comes back rather than a note that claims success.
pub(crate) async fn send_again(st: &AppState, sid: &str, turn: &str, resend: Resend) {
    let mut params = json!({
        "sessionId": sid,
        "text": resend.text,
        "meta": {"kind":"auto_resend","resendOf":turn},
    });
    if resend.attachments.as_array().is_some_and(|items| !items.is_empty()) { params["attachments"] = resend.attachments; }
    if resend.reply_to.is_object() { params["replyTo"] = resend.reply_to; }
    if resend.annotations.as_array().is_some_and(|items| !items.is_empty()) { params["annotations"] = resend.annotations; }
    // Boxed like every other prompt path call: it is the whole prompt path, and
    // inlining it would make this small module's frame carry that deep future.
    match Box::pin(crate::session_prompt_queued(st, params)).await {
        Ok(_) => {
            let _ = st.db.merge_turn_data(turn, &json!({"delivery":"absent","deliverySource":"session_history","autoResent":true,"resendPending":false}));
            crate::team::note(st, sid, AUTO_RESEND_NOTE, json!({"kind":"auto_resend","resendOf":turn,"status":"sent"})).await;
        }
        Err(_) => {
            let _ = st.db.merge_turn_data(turn, &json!({"delivery":"unknown","resendPending":false}));
            if let Ok(summary) = st.db.session_event_summary(sid) { st.emit("session.changed", summary).await; }
        }
    }
}

/// Sends one queued resend from the provider's record. A turn whose marker is
/// gone (a second path took it, or the message record did) sends nothing.
async fn send_queued(st: &AppState, sid: &str, turn: &str) {
    let data = st.db.turn_data(turn).unwrap_or(Value::Null);
    if data["resendPending"].as_bool() != Some(true) { return; }
    let Ok(session) = st.db.session_detail(sid) else { return };
    let Some(message) = user_message(&session, turn) else { return };
    let text = message["content"].as_str().unwrap_or("").trim().to_owned();
    if text.is_empty() { return; }
    send_again(st, sid, turn, resend_of(message, &text)).await;
}

/// Drains pending resends outside every turn's own future. Woken by a queue
/// push, and again every 30 seconds in case a wake was missed.
pub(crate) async fn sweep_loop(st: AppState) {
    loop {
        tokio::select! {
            _ = st.delivery.notify.notified() => {}
            _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            _ = st.stopping.notified() => return,
        }
        while let Some((sid, turn)) = st.delivery.next_pending() {
            send_queued(&st, &sid, &turn).await;
        }
    }
}
