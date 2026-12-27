//! FIX36 D2: the Manager proposes, the owner approves.
//!
//! Every consequential action the Manager wants to take — creating a project,
//! creating a bot, assigning a task, and (D3) changing its own playbook — is
//! written down as a *proposal* and surfaced through the normal permission
//! plumbing as a `kind: "proposal"` card. Nothing is created before the owner
//! approves it. Approval runs the action and posts a short note back into the
//! Manager's conversation so the Manager sees the outcome on its next turn.

use crate::{agent_error, derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A proposal lives for 24 hours before it lapses. A merge offer never does.
pub const EXPIRY_HOURS: i64 = 24;
/// The team cap carried over from the old `create_blob`.
const MAX_TEAM: usize = 12;
/// How long to wait before clearing a removed copy's empty folder: the ACP adapter
/// stops an idle process after 30 seconds, and its shutdown takes a moment.
const EMPTIED_FOLDER_HELD_FOR: std::time::Duration = std::time::Duration::from_secs(45);

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// The stable MCP descriptions the Manager sees. Writes return a proposal id
/// immediately and wait for the owner; status reads need no approval.
pub fn tool_schemas() -> Vec<Value> {
    let mut schemas = vec![
        json!({"name":"propose_project","description":"Propose a new project for the user to approve. Nothing is created until they approve it. For a brand-new folder the owner picks the location in the approval card; use mode \"new\". For a folder that already exists use mode \"existing\" and its path.","inputSchema":{"type":"object","properties":{
            "name":{"type":"string","description":"The project name, 1 to 80 characters."},
            "description":{"type":"string","description":"One sentence on what the project is for, up to 255 characters (optional)."},
            "folder":{"type":"object","properties":{
                "mode":{"type":"string","enum":["new","existing"],"description":"\"new\" creates the folder (the owner picks where); \"existing\" uses a folder that is already there."},
                "parentHint":{"type":"string","description":"For mode \"new\": a hint about where the folder should live (optional)."},
                "path":{"type":"string","description":"For mode \"existing\": the folder path."}
            },"required":["mode"],"additionalProperties":false}
        },"required":["name","folder"],"additionalProperties":false}}),
        json!({"name":"propose_bot","description":"Propose a new bot (an AI teammate) for the user to approve. Nothing is created until they approve it. Give a short unique name, an optional role, a one-sentence purpose and instructions describing how it should work.","inputSchema":{"type":"object","properties":{
            "name":{"type":"string","description":"A short unique name, 1 to 40 characters."},
            "role":{"type":"string","description":"A role label such as CTO (optional, up to 40 characters)."},
            "description":{"type":"string","description":"What this bot is for, up to 255 characters (optional)."},
            "instructions":{"type":"string","description":"Persona and working style, up to 4000 characters (optional)."},
            "provider":{"type":"string","enum":["claude","codex","opencode"],"description":"The coding agent the bot runs on."},
            "model":{"type":"string","description":"A model id from that runtime's catalog (optional)."},
            "project":{"type":"string","description":"A project id, exact project name or unique tag to attach the bot to (optional; absent makes a casual bot)."}
        },"required":["name","provider"],"additionalProperties":false}}),
        json!({"name":"assign_task","description":"Propose a task for one of your bots. It is delivered like message_blob when the user approves: a private side conversation, and the reply comes back here. Nothing is assigned until they approve it. Tasks from one turn are approved together.","inputSchema":{"type":"object","properties":{
            "bot":{"type":"string","description":"The bot's name or id."},
            "project":{"type":"string","description":"A project id, exact project name or unique tag the task belongs to (optional)."},
            "group":{"type":"string","description":"A batch name, up to 60 characters. Tasks from different turns that share it are approved together (optional)."},
            "brief":{"type":"string","description":crate::team::BRIEF_LINES}
        },"required":["bot","brief"],"additionalProperties":false}}),
        json!({"name":"project_status","description":"Show a project's bots with their latest conversation title, state and last activity.","inputSchema":{"type":"object","properties":{
            "project":{"type":"string","description":"A project id or exact project name."}
        },"required":["project"],"additionalProperties":false}}),
        json!({"name":"set_conversation_permission","description":"Propose changing the bot's permission using a side conversation you started. It applies to all that bot's conversations from their next turn, after owner approval. Allowed modes are \"ask\" and \"auto\"; full access can never be set here.","inputSchema":{"type":"object","properties":{
            "conversation":{"type":"string","description":"The side conversation's id, from list_conversations."},
            "mode":{"type":"string","enum":["ask","auto"],"description":"The bot permission for all its conversations from their next turn."}
        },"required":["conversation","mode"],"additionalProperties":false}}),
        // Phase 9: the CEO staffs a project from the preset catalogue.
        json!({"name":"list_presets","description":"List the preset employees you can hire: id, nickname, role, department, tags, description and whether each is already hired. Read-only. Filter by department or tag.","inputSchema":{"type":"object","properties":{
            "department":{"type":"string","description":"Only this department, by its id (optional)."},
            "tag":{"type":"string","description":"Only employees with this tag (optional)."}
        },"additionalProperties":false}}),
        json!({"name":"propose_hires","description":"Propose hiring employees into a project. Each candidate becomes its own approval card, and the cards from one call are shown as one group with Hire all. Nothing is hired until the owner approves. Reuse an employee already hired instead of proposing them again.","inputSchema":{"type":"object","properties":{
            "project":{"type":"string","description":"A project id, exact project name or unique tag."},
            "candidates":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","properties":{
                "preset":{"type":"string","description":"A preset employee id from list_presets."},
                "bot":{"type":"string","description":"An existing employee's name or id, instead of a preset."},
                "reason":{"type":"string","description":"One line on why this project needs them."},
                "firstTask":{"type":"string","description":"Optional: the first thing they will do once hired, in a few words (shown on the card)."}
            },"required":["reason"],"additionalProperties":false},"description":"1 to 8 candidates; each has a preset or a bot, and a reason."}
        },"required":["project","candidates"],"additionalProperties":false}}),
    ];
    for tool in &mut schemas {
        let name = tool["name"].as_str().unwrap_or("").to_owned();
        let props = tool["inputSchema"]["properties"].as_object_mut().unwrap();
        match name.as_str() {
            "propose_project" => { props.insert("tags".into(), tag_schema()); }
            "propose_bot" => {
                props.insert("tags".into(), tag_schema());
                props.insert("thinking".into(), json!({"type":["string","null"],"description":"Effort id; null uses the model default."}));
                props.insert("look".into(), json!({"type":["object","null"],"description":"Look as returned by read_blob: shape, seed, traits, bot, icon (logo, logo-tint, logo-mono, char-albert-einstein, char-nikola-tesla, char-cleopatra, char-superman, char-sherlock-holmes, char-robin-hood, char-thor, char-hulk, char-marie-curie, char-joan-of-arc, char-amelia-earhart, char-sun-wukong, char-frida-kahlo, char-captain-marvel, char-ada-lovelace, char-ludwig-van-beethoven, char-charlie-chaplin, char-william-shakespeare, char-queen-elizabeth-i, char-master-chief, char-sonic, char-anubis, char-wolfgang-amadeus-mozart, char-arthur-morgan, char-count-dracula, char-hua-mulan, char-gandalf, char-benjamin-franklin, char-kratos). Haze look: the bot's mark. logo, logo-tint and logo-mono show the runtime's logo in its own colours, the bot colour or one colour; char-* selects one of the Haze character portraits in its original colours."}));
                props.insert("approvalMode".into(), json!({"type":"string","enum":["ask","auto"]}));
            }
            "assign_task" => {
                props.insert("doneGoal".into(), json!({"type":"string","description":"Fill this yourself: observable completion criteria."}));
                props.insert("reportBack".into(), json!({"type":"string","description":"Fill this yourself: findings, evidence and open questions the bot should return."}));
                props.insert("topic".into(), json!({"type":"string","description":"A new short topic starts parallel work."}));
                props.insert("conversation".into(), json!({"type":"string","description":"Continue a side conversation you started, instead of a new parallel one."}));
                // Orchestration, B2: the lane the task belongs to, as the routing block lists them.
                props.insert("role".into(), json!({"type":"string","description":"The lane this task belongs to, such as \"backend\" (optional). A lane id: lower-case letters, digits and hyphens."}));
                tool["inputSchema"]["required"] = json!(["bot","brief","doneGoal","reportBack"]);
            }
            _ => {}
        }
    }
    schemas
}

// ---------------------------------------------------------------------------
// Small validation helpers (shared by the propose_* tools and by an approval
// that carries the owner's edits).

fn reject_unknown(object: &serde_json::Map<String, Value>, allowed: &[&str], context: &str) -> Result<(), String> {
    if let Some(key) = object.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{context} has an unsupported field: {key}."));
    }
    Ok(())
}

fn required_str(object: &serde_json::Map<String, Value>, key: &str, limit: usize) -> Result<String, String> {
    match object.get(key) {
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() { return Err(format!("{key} cannot be empty.")); }
            if text.chars().count() > limit { return Err(format!("{key} must be at most {limit} characters.")); }
            Ok(text.to_owned())
        }
        Some(_) => Err(format!("{key} must be a string.")),
        None => Err(format!("{key} is required.")),
    }
}

fn optional_str(object: &serde_json::Map<String, Value>, key: &str, limit: usize) -> Result<String, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.chars().count() > limit { return Err(format!("{key} must be at most {limit} characters.")); }
            Ok(text.to_owned())
        }
        Some(_) => Err(format!("{key} must be a string.")),
    }
}

fn validate_folder(folder: &Value) -> Result<Value, String> {
    let map = folder.as_object().ok_or("folder must be an object.")?;
    let mode = required_str(map, "mode", 20)?;
    match mode.as_str() {
        "new" => {
            reject_unknown(map, &["mode", "parentHint", "path"], "folder")?;
            let parent = optional_str(map, "parentHint", 260)?;
            let path = optional_str(map, "path", 1000)?;
            Ok(json!({"mode":"new","parentHint":parent,"path":path}))
        }
        "existing" => {
            reject_unknown(map, &["mode", "path"], "folder")?;
            let path = required_str(map, "path", 1000)?;
            Ok(json!({"mode":"existing","path":path}))
        }
        other => Err(format!("folder.mode must be \"new\" or \"existing\"; got \"{other}\".")),
    }
}

fn validate_project(args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("the project proposal must be an object.")?;
    reject_unknown(map, &["name", "description", "folder", "tags"], "the project proposal")?;
    let name = required_str(map, "name", 80)?;
    let description = optional_str(map, "description", 255)?;
    let folder = validate_folder(map.get("folder").ok_or("folder is required.")?)?;
    let tags = validated_tags(args.get("tags"))?;
    Ok(json!({"name":name,"description":description,"folder":folder,"tags":tags}))
}

async fn validate_bot(st: &AppState, args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("the bot proposal must be an object.")?;
    reject_unknown(map, &["name", "role", "description", "instructions", "provider", "model", "project", "tags", "thinking", "look", "approvalMode"], "the bot proposal")?;
    let name = required_str(map, "name", 40)?;
    let role = optional_str(map, "role", 40)?;
    let description = optional_str(map, "description", 255)?;
    let instructions = optional_str(map, "instructions", 4000)?;
    let provider = required_str(map, "provider", 20)?;
    if !retinue_runtime::is_acp_provider(&provider) && !matches!(provider.as_str(), "claude" | "codex") {
        let known = ["claude", "codex", "opencode"].iter().copied().chain(retinue_runtime::ACP_PROVIDERS.iter().map(|row| row.provider)).collect::<Vec<_>>().join(", ");
        return Err(format!("provider must be one of {known}; got \"{provider}\"."));
    }
    let model = optional_str(map, "model", 200)?;
    let project = optional_str(map, "project", 200)?;
    let project = if project.is_empty() { project } else { crate::team::project_named(st,&project)?["id"].as_str().unwrap_or("").to_owned() };
    let runtime_id = st.runtimes.read().await.iter()
        .find(|runtime| runtime["provider"].as_str() == Some(provider.as_str()))
        .and_then(|runtime| runtime["id"].as_str().map(str::to_owned))
        .ok_or_else(|| format!("No {provider} runtime is installed."))?;
    let agents = st.db.agent_list(false, None).map_err(|error| error.to_string())?;
    if agents.len() >= MAX_TEAM {
        return Err(format!("The team already has {} bots; Retinue allows at most 12. Archive one before creating another.", agents.len()));
    }
    if agents.iter().any(|agent| agent["name"].as_str().map(str::trim).map(str::to_lowercase).is_some_and(|existing| existing == name.to_lowercase())) {
        return Err(format!("A bot named {name} already exists. Choose a different name."));
    }
    if !project.is_empty() { crate::team::project_named(st, &project)?; }
    let mut payload = json!({"name":name,"role":role,"description":description,"instructions":instructions,"provider":provider,"model":model,"project":project,"tags":validated_tags(args.get("tags"))?});
    for key in ["thinking", "look", "approvalMode"] { if let Some(value) = args.get(key) { payload[key] = value.clone(); } }
    if model.is_empty() { payload["model"] = Value::Null; }
    validate_bot_options(&payload)?;
    // Validate the same catalogue constraints used by agent.create before
    // showing an approval card. Unknown IDs must not become promises that can
    // only fail after the owner approves; never substitute another model.
    crate::validate_agent_catalog(st, &runtime_id, &payload).await
        .map_err(|error| format!("{} Choose an available model and effort from the coding agent's catalogue.", error.1.message))?;
    Ok(payload)
}

fn validate_task(args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("the task proposal must be an object.")?;
    reject_unknown(map, &["bot", "project", "brief", "doneGoal", "reportBack", "topic", "conversation", "botName", "projectName", "role", "group", "groupId"], "the task proposal")?;
    let bot = required_str(map, "bot", 80)?;
    let project = optional_str(map, "project", 200)?;
    let group = optional_str(map, "group", 60)?;
    let brief = required_str(map, "brief", 180_000)?;
    let done = required_str(map, "doneGoal", 4000)?;
    let report = required_str(map, "reportBack", 4000)?;
    let topic = optional_str(map, "topic", 60)?;
    let conversation = optional_str(map, "conversation", 80)?;
    // Orchestration, B2: the lane, shape-checked here (the tool edge names the
    // lanes it knows) and stored on the ledger row when the task is delivered.
    let role = crate::orchestrator::role_arg(args, "role", &[])?;
    Ok(json!({"bot":bot,"project":project,"group":group,"brief":brief,"doneGoal":done,"reportBack":report,"topic":topic,"conversation":conversation,"role":role}))
}

/// FIX39 item 19: a permission change for one side conversation. Full access is
/// never offered: the Manager may only choose Ask first or Auto.
fn validate_permission(args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("the permission proposal must be an object.")?;
    reject_unknown(map, &["conversation", "mode"], "the permission proposal")?;
    let conversation = required_str(map, "conversation", 80)?;
    let mode = required_str(map, "mode", 10)?;
    if !matches!(mode.as_str(), "ask" | "auto") {
        return Err("mode must be \"ask\" or \"auto\"; full access is never set here.".into());
    }
    Ok(json!({"conversation": conversation, "mode": mode}))
}

/// The Manager's conversation, or the non-manager refusal. The tool list only
/// offers these tools to the Manager, but the dispatch re-checks so a stale or
/// forged call cannot slip through.
pub(crate) fn manager_of_session(st: &AppState, session_id: &str) -> Result<Value, String> {
    let session = st.db.session_detail(session_id).map_err(|_| "This conversation is no longer available.".to_owned())?;
    if session["archived"] == true { return Err("This conversation is archived.".into()); }
    let agent_id = session["agentId"].as_str().ok_or_else(|| "Only the CEO can propose work.".to_owned())?;
    let agent = st.db.agent_get(agent_id).map_err(|_| "Your bot is no longer available.".to_owned())?;
    if agent["systemRole"].as_str() != Some("manager") || agent["archived"] == true { return Err(crate::team::non_manager_error(st)); }
    Ok(agent)
}

/// What a propose_* tool did: waited for a card, or applied at once because the
/// owner gave the CEO conversation Full access.
pub(crate) enum Recorded { Waiting { id: String, text: String }, Applied(String) }

impl Recorded {
    pub(crate) fn text(self) -> String { match self { Self::Waiting { text, .. } | Self::Applied(text) => text } }
}

/// Write the proposal down and announce its card, or apply it now when the CEO
/// conversation runs in Full access. Returns the proposal id, or the applied text.
pub(crate) async fn create_proposal(st: &AppState, session_id: &str, manager: &Value, kind: &str, payload: Value, title: String, detail: Option<String>) -> Result<Recorded, String> {
    create_proposal_with(st, session_id, manager, kind, payload, title, detail, true).await
}

/// `allow_full_access` false forces a card even under Full access: a locked
/// preference and a GitHub issue are the two actions the owner chose to keep.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn create_proposal_with(st: &AppState, session_id: &str, manager: &Value, kind: &str, payload: Value, title: String, detail: Option<String>, allow_full_access: bool) -> Result<Recorded, String> {
    let id = Uuid::new_v4().to_string();
    let at = Utc::now();
    let created_at = iso(at);
    // A merge offer is the only way to merge a finished task, so it waits for the
    // owner however long that takes (24 December 2026).
    let expires_at = (kind != "merge").then(|| iso(at + Duration::hours(EXPIRY_HOURS)));
    let session = st.db.session_detail(session_id).map_err(|_| "This conversation is no longer available.".to_owned())?;
    let record = json!({"id": &id, "sessionId": session_id, "agentId": manager["id"], "kind": kind, "payload": payload});
    let proposal = json!({"id": &id, "kind": kind, "payload": record["payload"].clone()});
    let permission = json!({
        "id": &id, "sessionId": session_id, "kind": "proposal", "category": "proposal",
        "title": title, "detail": detail, "risk": "none", "choices": ["approve", "reject"],
        "proposal": proposal, "expiresAt": expires_at, "status": "pending"
    });
    if allow_full_access && full_access_applies(st, &session, kind) {
        // The owner's Full access: run the action through the same path
        // `proposal.decide` uses, then record it as approved so history and the
        // window still show what happened. Applied before the row is written, so
        // a refusal leaves no card behind (storage cannot delete one).
        let _decision_guard = st.team.proposal_decision.lock().await;
        let decided_at = iso(Utc::now());
        let (result, summary) = match apply(st, session_id, manager["id"].as_str(), kind, &record["payload"]).await {
            Ok(value) => value,
            Err(error) => return Err(error.1.message),
        };
        st.db.insert_proposal(&record, &permission, &created_at, expires_at.as_deref())
            .map_err(|error| format!("The proposal could not be recorded: {error}"))?;
        if !st.db.proposal_decide(&id, "approved", Some(&result), "approve", &decided_at).map_err(|error| error.to_string())? {
            return Err("That proposal has already been decided.".to_owned());
        }
        crate::team::note(st, session_id, &format!("Done (Full access): {summary}"), json!({
            "kind":"proposal","proposalId":&id,"proposalKind":kind,"decision":"approved"
        })).await;
        st.emit("proposal.changed", json!({"id":id,"kind":kind,"sessionId":session_id,"status":"approved","result":result,"decidedAt":decided_at})).await;
        return Ok(Recorded::Applied(format!("Done (Full access): {summary}.")));
    }
    st.db
        .insert_proposal(&record, &permission, &created_at, expires_at.as_deref())
        .map_err(|error| format!("The proposal could not be recorded: {error}"))?;
    // The card and its event are the same object plus the runtime.
    let mut event = permission;
    event["runtimeId"] = session["runtimeId"].clone();
    st.emit("permission.requested", event).await;
    Ok(Recorded::Waiting { text: waiting(&id), id })
}

/// A card for a `retinue_call` that must have the owner's approval before it runs
/// (13 December 2026: a permanent deletion). The payload is `{action, params,
/// client}`; approving the card runs the action through `dispatch`, once, so the
/// same locks, validation and events apply as when the window calls it.
pub(crate) async fn create_call_card(st: &AppState, session_id: &str, agent_id: Option<&str>, title: String, payload: Value) -> Result<String, String> {
    let id = Uuid::new_v4().to_string();
    let at = Utc::now();
    let created_at = iso(at);
    let expires_at = iso(at + Duration::hours(EXPIRY_HOURS));
    let record = json!({"id": &id, "sessionId": session_id, "agentId": agent_id, "kind": "agent_call", "payload": &payload});
    let proposal = json!({"id": &id, "kind": "agent_call", "payload": &payload});
    let permission = json!({
        "id": &id, "sessionId": session_id, "kind": "proposal", "category": "proposal",
        "title": title, "detail": Value::Null, "risk": "none", "choices": ["approve", "reject"],
        "proposal": proposal, "expiresAt": expires_at, "status": "pending"
    });
    st.db
        .insert_proposal(&record, &permission, &created_at, expires_at.as_str())
        .map_err(|error| format!("The approval card could not be recorded: {error}"))?;
    // The card and its event are the same object plus the runtime.
    let mut event = permission;
    if let Ok(session) = st.db.session_detail(session_id) { event["runtimeId"] = session["runtimeId"].clone(); }
    st.emit("permission.requested", event).await;
    Ok(id)
}

/// Whether the owner's Full access on this CEO conversation turns a proposal into
/// an action: the conversation's effective mode is `bypass`, the conversation is
/// not archived and is not unattended, and the card is not a merge offer (that
/// stays the owner's review).
pub(crate) fn full_access_applies(st: &AppState, session: &Value, kind: &str) -> bool {
    if kind == "merge" { return false; }
    // 14 December 2026: a group member's conversation is never Full access, so
    // its proposals (a hire, a change, a merge) always stay cards.
    session["link"]["kind"] != "group"
        && session["archived"] != true
        && !crate::is_unattended(&session["link"])
        && crate::approval_mode_for_session(st, session) == retinue_agent_core::ApprovalMode::Bypass
}

fn waiting(id: &str) -> String {
    format!("Waiting for the user's approval (proposal {id}).")
}

pub async fn propose_project(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    let payload = validate_project(args)?;
    let name = payload["name"].as_str().unwrap_or("").to_owned();
    let detail = payload["description"].as_str().filter(|d| !d.is_empty()).map(str::to_owned);
    let recorded = create_proposal(st, session_id, &manager, "project", payload, format!("Create the project \"{name}\""), detail).await?;
    Ok(recorded.text())
}

pub async fn propose_bot(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    let payload = validate_bot(st, args).await?;
    let name = payload["name"].as_str().unwrap_or("").to_owned();
    let role = payload["role"].as_str().unwrap_or("");
    let provider = payload["provider"].as_str().unwrap_or("");
    let detail = if role.is_empty() { provider.to_owned() } else { format!("{role} · {provider}") };
    let recorded = create_proposal(st, session_id, &manager, "bot", payload, format!("Create the bot \"{name}\""), Some(detail)).await?;
    Ok(recorded.text())
}

pub async fn assign_task(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    // FIX39 P7 audit F6: refuse a delegation that is already too deep before the
    // owner is shown an approval card that could never succeed. The delivery
    // path re-checks the depth as well.
    if crate::team::depth_exceeded(st, session_id) {
        return Err(crate::refusals::refuse(
            crate::refusals::Refusal::new("assign_task", "excluded_action", "team.rs (delegation hop limit)", "Report back to the user instead of delegating again."),
            crate::team::depth_error(),
        ));
    }
    let mut payload = validate_task(args)?;
    validate_task_target(st, &manager, &payload)?;
    let target = crate::team::blob_named(st,payload["bot"].as_str().unwrap_or(""))?;
    payload["bot"] = target["id"].clone();
    payload["botName"] = target["name"].clone();
    // Bind the approval to ids, so renames cannot silently retarget a task.
    if let Some(project) = payload["project"].as_str().filter(|p| !p.is_empty()) {
        payload["project"] = crate::team::project_named(st,project)?["id"].clone();
    } else {
        // Any bot works in any project: with none named, the task opens in the
        // project of the conversation it is sent from, else the bot's default.
        let has_folder = |id: &str| crate::team::project_named(st, id).is_ok_and(|project| project["path"].as_str().is_some_and(|path| Path::new(path).is_dir()));
        let sender = st.db.session_detail(session_id).ok().and_then(|row| row["projectId"].as_str().map(str::to_owned)).filter(|id| has_folder(id));
        if let Some(project) = sender.as_deref().or(target["projectId"].as_str()) { payload["project"] = json!(project); }
    }
    validate_task_target(st, &manager, &payload)?;
    if let Some(project) = payload["project"].as_str().filter(|p| !p.is_empty()) { payload["projectName"] = crate::team::project_named(st,project)?["name"].clone(); }
    let bot = target["name"].as_str().unwrap_or("bot").to_owned();
    let mut detail: String = payload["brief"].as_str().unwrap_or("").chars().take(200).collect();
    if let Some(project) = payload["project"].as_str().filter(|project| !project.is_empty()) {
        detail = format!("{project}: {detail}");
    }
    // The owner assigns several tasks at once: cards from one turn (or one named
    // batch, which can span turns) share a groupId, so they are approved together
    // and the CEO gets one notice for the batch.
    let group = payload["group"].as_str().unwrap_or("").trim().to_owned();
    let group_id = if group.is_empty() {
        st.active_turns.lock().await.get(session_id).cloned().filter(|turn| !turn.is_empty()).unwrap_or_else(|| session_id.to_owned())
    } else { group };
    payload["groupId"] = json!(group_id);
    let recorded = create_proposal(st, session_id, &manager, "task", payload, format!("Assign a task to {bot}"), Some(detail)).await?;
    Ok(recorded.text())
}

/// FIX39 item 19: propose a permission change for a side conversation the
/// Manager itself started. Locked bots refuse it, and full access is never
/// offered.
pub async fn propose_permission(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    let payload = validate_permission(args)?;
    let conversation = payload["conversation"].as_str().unwrap_or("").to_owned();
    let row = st.db.session_detail(&conversation).map_err(|_| format!("No conversation {conversation}."))?;
    if row["link"]["kind"] != "side" { return Err(crate::refusals::refuse(
        crate::refusals::Refusal::new("set_conversation_permission", "excluded_action", "proposals.rs (permission target)", "Choose a side conversation between two bots."),
        "Only a side conversation between two bots can be changed here.",
    )); }
    let manager_id = manager["id"].as_str().unwrap_or("");
    if row["link"]["peerAgentId"].as_str() != Some(manager_id) {
        return Err(crate::refusals::refuse(
            crate::refusals::Refusal::new("set_conversation_permission", "excluded_action", "proposals.rs (permission target)", "Choose a side conversation the CEO started."),
            "Only a side conversation the CEO started can be changed here.",
        ));
    }
    let target_id = row["agentId"].as_str().unwrap_or("").to_owned();
    if st.db.agent_get(&target_id).map(|agent| crate::bot_is_locked(&agent)).unwrap_or(false) {
        return Err(crate::refusals::refuse(
            crate::refusals::Refusal::new("set_conversation_permission", "excluded_action", "proposals.rs (locked bot)", "Ask the owner to unlock the bot first."),
            "This bot is locked. Unlock it to change its settings.",
        ));
    }
    let mode = payload["mode"].as_str().unwrap_or("ask").to_owned();
    let target = st.db.agent_get(&target_id).ok().and_then(|agent| agent["name"].as_str().map(str::to_owned)).unwrap_or_else(|| "the bot".into());
    let detail = format!("Conversation {conversation} · applies from the next turn");
    let recorded = create_proposal(st, session_id, &manager, "permission", payload, format!("Change {target}'s permission to {mode}"), Some(detail)).await?;
    Ok(recorded.text())
}

/// Phase 9: `list_presets` — the catalogue, read-only, so the CEO can pick a
/// team without guessing. Same data as `preset.list`, as text.
pub async fn list_presets(st: &AppState, args: &Value) -> Result<String, String> {
    let map = args.as_object().ok_or("the preset filter must be an object.")?;
    reject_unknown(map, &["department", "tag"], "the preset filter")?;
    let department = optional_str(map, "department", 40)?;
    let tag = optional_str(map, "tag", 24)?.to_lowercase();
    let hired = st.db.preset_agents().map_err(|error| error.to_string())?;
    let departments = crate::presets::departments().iter().map(|department| format!("{} ({})", department.name, department.id)).collect::<Vec<_>>().join(", ");
    let mut lines = vec![format!("Departments: {departments}.")];
    let mut shown = 0;
    for preset in crate::presets::presets() {
        if !department.is_empty() && preset.department != department { continue; }
        if !tag.is_empty() && !preset.tags.iter().any(|candidate| candidate.eq_ignore_ascii_case(&tag)) { continue; }
        shown += 1;
        let state = if hired.iter().any(|row| row["presetId"].as_str() == Some(preset.id.as_str())) { "hired" } else { "not hired" };
        lines.push(format!(
            "- {} — {} · {} · {} · tags: {} · {state}. {}",
            preset.id,
            preset.nickname,
            preset.role,
            crate::presets::department_name(&preset.department),
            preset.tags.join(", "),
            preset.description,
        ));
    }
    if shown == 0 {
        return Ok(format!("No preset employee matches that filter. Departments: {departments}."));
    }
    Ok(lines.join("\n"))
}

/// Phase 9: `propose_hires` — one `hire` proposal per candidate, sharing a
/// `groupId` so the owner sees one card with Hire all. Nothing is hired until
/// they approve it.
pub async fn propose_hires(st: &AppState, session_id: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    let map = args.as_object().ok_or("the hiring proposal must be an object.")?;
    reject_unknown(map, &["project", "candidates"], "the hiring proposal")?;
    let project = crate::team::project_named(st, &required_str(map, "project", 200)?)?;
    let project_id = project["id"].as_str().unwrap_or("").to_owned();
    let project_name = project["name"].as_str().unwrap_or("the project").to_owned();
    let candidates = map.get("candidates").and_then(Value::as_array).filter(|list| !list.is_empty() && list.len() <= 8).ok_or("candidates must be 1 to 8 entries.")?;
    let group_id = Uuid::new_v4().to_string();
    let mut waiting: Vec<String> = Vec::new();
    let mut applied = 0usize;
    let mut skipped: Vec<String> = Vec::new();
    for (index, candidate) in candidates.iter().enumerate() {
        let number = index + 1;
        let entry = candidate.as_object().ok_or_else(|| format!("Candidate {number} must be an object."))?;
        reject_unknown(entry, &["preset", "bot", "reason", "firstTask"], "the candidate").map_err(|error| format!("Candidate {number}: {error}"))?;
        let preset_id = optional_str(entry, "preset", 40)?;
        let wanted_bot = optional_str(entry, "bot", 80)?;
        let reason = required_str(entry, "reason", 400)?;
        // 14 December 2026: what the employee will do first, shown on the card so the owner decides with it.
        let first_task = optional_str(entry, "firstTask", 200)?;
        if preset_id.is_empty() == wanted_bot.is_empty() {
            return Err(format!("Candidate {number} needs a preset or a bot, not both."));
        }
        let mut payload = serde_json::Map::new();
        payload.insert("projectId".into(), json!(project_id));
        payload.insert("projectName".into(), json!(project_name));
        payload.insert("reason".into(), json!(reason));
        payload.insert("groupId".into(), json!(group_id));
        if !first_task.is_empty() { payload.insert("firstTask".into(), json!(first_task)); }
        let (nickname, role, portrait, photo) = if !preset_id.is_empty() {
            let preset = crate::presets::find(&preset_id).ok_or_else(|| format!("There is no preset employee called {preset_id}. Use list_presets for the ids."))?;
            let existing = st.db.agent_with_preset(&preset_id).map_err(|error| error.to_string())?;
            if let Some(id) = existing.as_ref().and_then(|agent| agent["id"].as_str()) {
                if st.db.project_member(&project_id, id).map_err(|error| error.to_string())?.is_some() {
                    skipped.push(format!("{} is already in {project_name}.", preset.nickname));
                    continue;
                }
                payload.insert("agentId".into(), json!(id));
            } else {
                payload.insert("presetId".into(), json!(preset_id));
            }
            (preset.nickname.clone(), preset.role.clone(), preset.portrait.clone(), preset.photo.clone())
        } else {
            let agent = crate::team::blob_named(st, &wanted_bot)?;
            if agent["systemRole"].as_str() == Some("manager") {
                skipped.push(format!("{} is the CEO and works in every project already.", agent["name"].as_str().unwrap_or("The CEO")));
                continue;
            }
            let id = agent["id"].as_str().unwrap_or("").to_owned();
            if st.db.project_member(&project_id, &id).map_err(|error| error.to_string())?.is_some() {
                skipped.push(format!("{} is already in {project_name}.", agent["name"].as_str().unwrap_or("That employee")));
                continue;
            }
            payload.insert("agentId".into(), json!(id));
            // A shipped photo travels with the proposal; an uploaded one is read from the agent by the window.
            let photo = agent["look"]["photo"].as_str().filter(|photo| photo.starts_with("photo-")).unwrap_or("").to_owned();
            (agent["name"].as_str().unwrap_or("An employee").to_owned(), agent["role"].as_str().unwrap_or("").to_owned(), agent["look"]["icon"].as_str().unwrap_or("").to_owned(), photo)
        };
        payload.insert("nickname".into(), json!(nickname));
        payload.insert("role".into(), json!(role));
        payload.insert("portrait".into(), json!(portrait));
        if !photo.is_empty() { payload.insert("photo".into(), json!(photo)); }
        let detail = if role.is_empty() { payload.get("reason").and_then(Value::as_str).unwrap_or("").to_owned() } else { format!("{role} · {}", payload.get("reason").and_then(Value::as_str).unwrap_or("")) };
        let recorded = create_proposal(st, session_id, &manager, "hire", Value::Object(payload), format!("Hire {nickname} into {project_name}"), Some(detail)).await?;
        match recorded {
            Recorded::Waiting { id, .. } => { waiting.push(format!("- Hire {nickname} into {project_name} (proposal {id})")); }
            Recorded::Applied(line) => { applied += 1; waiting.push(format!("- {line}")); }
        }
    }
    if waiting.is_empty() {
        return Ok(format!("Nothing to hire: {}", skipped.join(" ")));
    }
    let header = if applied == 0 { "Waiting for the user's approval" } else if applied == waiting.len() { "Done (Full access)" } else { "Some hires applied by Full access; the rest wait for your approval" };
    let mut text = format!("{header}:\n{}", waiting.join("\n"));
    if !skipped.is_empty() { text.push_str(&format!("\nSkipped: {}", skipped.join(" "))); }
    Ok(text)
}

/// Read-only: a project's bots, each with its latest conversation title, state
/// and last activity.
pub async fn project_status(st: &AppState, args: &Value) -> Result<String, String> {
    let wanted = args["project"].as_str().map(str::trim).filter(|project| !project.is_empty()).ok_or("project is required.")?;
    let project = crate::team::project_named(st,wanted)?;
    let project_id = project["id"].as_str().unwrap_or("");
    let name = project["name"].as_str().unwrap_or("Project");
    // FIX39 item 21: a project's tags are the routing signal, so `project_status`
    // shows them too.
    let tags = project["tags"].as_array().map(|tags| tags.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default();
    let agents = st.db.agent_list(false, None).map_err(|error| error.to_string())?;
    let sessions = st.db.session_list(false).unwrap_or_default();
    // A bot works in a project when that project is its default or when it was
    // hired into it (project_members). The list is the union, each bot once:
    // default-project bots first, then the hired ones in the project's order.
    let members = st.db.project_members(project_id).map_err(|error| error.to_string())?;
    let by_id = agents.iter().filter_map(|agent| agent["id"].as_str().map(|id| (id, agent))).collect::<std::collections::HashMap<_, _>>();
    let mut seen = std::collections::HashSet::new();
    let mut working = agents.iter().filter(|agent| agent["projectId"].as_str() == Some(project_id)).collect::<Vec<_>>();
    for id in working.iter().filter_map(|agent| agent["id"].as_str()) { seen.insert(id); }
    for agent in members.iter().filter_map(|member| member["agentId"].as_str()).filter_map(|id| by_id.get(id).copied()) {
        if agent["id"].as_str().is_some_and(|id| seen.insert(id)) { working.push(agent); }
    }
    let rows = working.iter().map(|agent| {
        let agent_id = agent["id"].as_str().unwrap_or("");
        let latest = sessions.iter().filter(|session| session["agentId"].as_str() == Some(agent_id)).max_by_key(|session| session["updatedAt"].as_str().unwrap_or("").to_owned());
        let (title, state, activity) = match latest {
            Some(session) => (session["title"].as_str().unwrap_or("(no conversation)").to_owned(), session["state"].as_str().unwrap_or("unknown").to_owned(), session["updatedAt"].as_str().unwrap_or("").get(..16).unwrap_or("").replace('T', " ")),
            None => ("(no conversation)".to_owned(), "unknown".to_owned(), String::new()),
        };
        format!("- {} — {state} · \"{title}\" · last active {activity} UTC", agent["name"].as_str().unwrap_or("Bot"))
    }).collect::<Vec<_>>();
    let tagged = if tags.is_empty() { String::new() } else { format!(" · tags: {}", tags.join(", ")) };
    if rows.is_empty() { return Ok(format!("Project \"{name}\"{tagged} has no bots yet.")); }
    Ok(format!("Project \"{name}\"{tagged}:\n{}", rows.join("\n")))
}

// ---------------------------------------------------------------------------
// Deciding a proposal.

/// Merge the owner's partial edits into the payload. One level is enough: the
/// card edits nested objects such as `folder` by sending `{"folder":{...}}`.
fn merge_payload(base: &mut Value, edits: &Value) {
    if let (Some(base), Some(edits)) = (base.as_object_mut(), edits.as_object()) {
        for (key, value) in edits {
            match (base.get_mut(key), value) {
                (Some(Value::Object(inner)), Value::Object(edit)) => { for (key, value) in edit { inner.insert(key.clone(), value.clone()); } }
                _ => { base.insert(key.clone(), value.clone()); }
            }
        }
    }
}

pub(crate) fn describe(kind: &str, payload: &Value) -> String {
    // Names are friendlier than ids on the Manager's decision notes: prefer the
    // display name the proposal stored, falling back to the id for legacy cards.
    fn named<'a>(payload: &'a Value, name_key: &str, id_key: &str, fallback: &'a str) -> &'a str {
        payload[name_key].as_str().or_else(|| payload[id_key].as_str()).unwrap_or(fallback)
    }
    match kind {
        "project" if payload["action"] == "update" => format!("update project {}", named(payload, "targetName", "project", "a project")),
        "bot" if payload["action"] == "update" => format!("update bot {}", named(payload, "targetName", "blob", "a bot")),
        "task" if payload["action"] == "issue" => format!("open a GitHub issue \"{}\"", payload["title"].as_str().unwrap_or("a report")),
        "task" if payload["action"] == "open" => format!("open the conversation \"{}\"", payload["title"].as_str().unwrap_or("a conversation")),
        "project" => format!("create project {}", payload["name"].as_str().unwrap_or("a project")),
        "bot" => format!("create bot {}", payload["name"].as_str().unwrap_or("a bot")),
        "task" => format!("assign a task to {}", named(payload, "botName", "bot", "a bot")),
        "permission" => format!("set a conversation's permission to {}", payload["mode"].as_str().unwrap_or("a mode")),
        "hire" => format!("hire {} into {}", payload["nickname"].as_str().unwrap_or("an employee"), named(payload, "projectName", "projectId", "a project")),
        "merge" => format!("merge {} into {}", payload["branch"].as_str().unwrap_or("a task branch"), payload["baseBranch"].as_str().unwrap_or("its branch")),
        "playbook" => "change the CEO's playbook".to_owned(),
        "agent_call" => format!("run {}", payload["action"].as_str().unwrap_or("an action")),
        "group" => crate::groups::describe_proposal(payload),
        "profile" => match payload["op"].as_str().unwrap_or("set") {
            "forget" => format!("forget what the CEO knows ({})", payload["key"].as_str().unwrap_or("a preference")),
            _ => format!("change what the CEO knows ({})", payload["key"].as_str().unwrap_or("a preference")),
        },
        _ => "act".to_owned(),
    }
}

fn invalid(message: String) -> DispatchError {
    derr("invalid_argument", &message, StatusCode::BAD_REQUEST)
}

/// Phase 9: an approved hire runs `project.hire`. The card's payload is the
/// whole contract, and the owner may add a runtime and model in `edits`.
async fn apply_hire(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    let map = payload.as_object().ok_or_else(|| invalid("The hiring proposal is empty.".into()))?;
    reject_unknown(map, &["projectId", "projectName", "presetId", "agentId", "nickname", "role", "portrait", "photo", "reason", "groupId", "runtimeId", "model", "firstTask"], "the hiring proposal").map_err(invalid)?;
    let project_id = required_str(map, "projectId", 80).map_err(invalid)?;
    let preset_id = optional_str(map, "presetId", 40).map_err(invalid)?;
    let agent_id = optional_str(map, "agentId", 80).map_err(invalid)?;
    if preset_id.is_empty() == agent_id.is_empty() {
        return Err(invalid("The hiring proposal names a preset or a bot, not both.".into()));
    }
    let mut params = json!({"projectId": project_id});
    if !preset_id.is_empty() { params["presetId"] = json!(preset_id); }
    if !agent_id.is_empty() { params["agentId"] = json!(agent_id); }
    for key in ["runtimeId", "model"] {
        if let Some(value) = map.get(key).filter(|value| value.as_str().is_some_and(|text| !text.trim().is_empty())) { params[key] = value.clone(); }
    }
    let result = crate::team::project_hire(st, &params).await?;
    let nickname = map.get("nickname").and_then(Value::as_str).unwrap_or("an employee");
    let project = map.get("projectName").and_then(Value::as_str).unwrap_or("the project");
    Ok((result, format!("hired {nickname} into {project}")))
}

/// Run an approved proposal. Returns the stored result and a one-line summary
/// for the Manager's note.
async fn apply(st: &AppState, session_id: &str, agent_id: Option<&str>, kind: &str, payload: &Value) -> Result<(Value, String), DispatchError> {
    match kind {
        "bot" | "project" if payload["action"] == "update" => {
            // Edited approval payloads face the same role and lock checks.
            manager_of_session(st, session_id).map_err(invalid)?;
            apply_update(st, kind, payload).await
        }
        "task" if payload["action"] == "issue" => {
            manager_of_session(st, session_id).map_err(invalid)?;
            crate::troubleshoot::apply_issue(st, payload).await
        }
        "task" if payload["action"] == "open" => {
            manager_of_session(st, session_id).map_err(invalid)?;
            let map = payload.as_object().ok_or_else(|| invalid("Invalid open request.".into()))?;
            reject_unknown(map, &["action","conversation","title"], "open conversation").map_err(invalid)?;
            let id = required_str(map, "conversation", 80).map_err(invalid)?;
            let row = crate::team::readable_conversation(st, &id).map_err(invalid)?;
            Ok((json!({"sessionId":row["id"],"runtimeId":row["runtimeId"],"action":"open"}), "opened a conversation".into()))
        }
        "project" => apply_project(st, payload),
        "bot" => apply_bot(st, agent_id, payload).await,
        "task" => apply_task(st, session_id, payload).await,
        "permission" => apply_permission(st, agent_id, payload).await,
        "hire" => apply_hire(st, payload).await,
        "merge" => apply_merge(st, session_id, payload).await,
        // 15 December 2026: the CEO's group management card.
        "group" => crate::groups::apply_proposal(st, payload).await,
        "playbook" => apply_playbook(st, payload),
        "profile" => apply_profile(st, payload),
        // 13 December 2026: an approved `retinue_call` deletion card. The action
        // was checked against `agent_actions.json` when the card was made; the
        // owner's approval is the confirmation, so it runs through `dispatch`.
        "agent_call" => {
            let action = payload["action"].as_str().map(str::trim).filter(|action| !action.is_empty())
                .ok_or_else(|| invalid("The approval card names no action.".into()))?;
            let params = payload.get("params").cloned().filter(Value::is_object).unwrap_or_else(|| json!({}));
            // Boxed like every other dispatch-inside-a-handler: `decide` can reach
            // `apply` again through a proposal, so the future needs indirection.
            let result = Box::pin(crate::router::dispatch(st, action, params)).await?;
            Ok((result, format!("ran {action}")))
        }
        _ => Err(invalid("That proposal kind is not supported.".into())),
    }
}

/// Append the approved playbook text as a new `manager` version.
fn apply_playbook(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    let text = payload["text"].as_str().map(str::trim).filter(|text| !text.is_empty()).ok_or_else(|| invalid("The playbook text is required.".into()))?;
    if text.chars().count() > crate::knowledge::MAX_PLAYBOOK_CHARS {
        return Err(invalid(format!("The playbook must be at most {} characters.", crate::knowledge::MAX_PLAYBOOK_CHARS)));
    }
    let playbook = st.db.manager_playbook_append(text, "manager").map_err(agent_error)?;
    Ok((json!({"version": playbook["version"], "playbook": playbook}), "updated the CEO's playbook".to_owned()))
}

/// Apply an approved profile change: `set` writes the fact, `forget` removes it.
fn apply_profile(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    let category = payload["category"].as_str().unwrap_or("");
    let key = payload["key"].as_str().unwrap_or("");
    match payload["op"].as_str().unwrap_or("set") {
        "forget" => {
            let removed = st.db.manager_profile_delete_key(category, key).map_err(agent_error)?;
            Ok((json!({"deleted": removed, "category": category, "key": key}), format!("forgot what the CEO knew ({key})")))
        }
        "set" => {
            let value = payload["value"].as_str().unwrap_or("");
            let source = payload["source"].as_str().unwrap_or("learned");
            let fact = st.db.manager_profile_put(category, key, value, source, None).map_err(agent_error)?;
            Ok((json!({"fact": fact, "category": category, "key": key}), format!("updated what the CEO knew ({key})")))
        }
        _ => Err(invalid("A profile proposal must be a set or a forget.".into())),
    }
}

fn apply_project(st: &AppState, payload: &Value) -> Result<(Value, String), DispatchError> {
    let payload = validate_project(payload).map_err(invalid)?;
    let name = payload["name"].as_str().unwrap_or("").to_owned();
    let description = payload["description"].as_str().unwrap_or("").to_owned();
    let folder = &payload["folder"];
    let mode = folder["mode"].as_str().unwrap_or("");
    let chosen = folder["path"].as_str().map(str::trim).filter(|path| !path.is_empty());
    let path = match mode {
        "existing" => {
            let path = chosen.ok_or_else(|| invalid("Choose an existing folder for the project.".into()))?;
            // A folder must be a full path: a bare name or `./x` would resolve
            // against the daemon's own working directory, which the user did not
            // choose.
            if !Path::new(path).is_absolute() { return Err(invalid("Choose a full folder path.".into())); }
            if !Path::new(path).is_dir() { return Err(invalid(format!("The folder {path} does not exist."))); }
            path.to_owned()
        }
        "new" => {
            let path = chosen.ok_or_else(|| invalid("The owner must choose a folder for the new project.".into()))?;
            if !Path::new(path).is_absolute() { return Err(invalid("Choose a full folder path.".into())); }
            // `create_dir_all` on an existing *file* fails with a raw OS error;
            // refuse it plainly instead.
            if Path::new(path).is_file() { return Err(invalid(format!("{path} is a file, not a folder."))); }
            std::fs::create_dir_all(path).map_err(|error| derr("internal", &format!("The folder could not be created: {error}"), StatusCode::INTERNAL_SERVER_ERROR))?;
            path.to_owned()
        }
        _ => return Err(invalid("folder.mode must be \"new\" or \"existing\".".into())),
    };
    let (project, events) = st.db.project_create(&name, Some(&path)).map_err(agent_error)?;
    st.broadcast_persisted(events);
    let mut project = project;
    if !description.is_empty() || payload["tags"] != json!([]) {
        let id = project["id"].as_str().unwrap_or("").to_owned();
        let (updated, events) = st.db.project_update(&id, &json!({"description": description, "tags":payload["tags"]})).map_err(agent_error)?;
        st.broadcast_persisted(events);
        project = updated;
    }
    Ok((json!({"projectId": project["id"], "project": project}), format!("created project {name}")))
}

async fn apply_bot(st: &AppState, agent_id: Option<&str>, payload: &Value) -> Result<(Value, String), DispatchError> {
    let payload = validate_bot(st, payload).await.map_err(invalid)?;
    let name = payload["name"].as_str().unwrap_or("").to_owned();
    let role = payload["role"].as_str().unwrap_or("");
    let provider = payload["provider"].as_str().unwrap_or("");
    // Resolve the project before creating the bot so a bad project leaves no
    // half-made teammate behind.
    let project_id = match payload["project"].as_str().filter(|project| !project.is_empty()) {
        None => None,
        // One resolver for every path that turns what a person typed into a
        // project: id, exact name, or a unique tag (`team::project_named`).
        Some(wanted) => {
            let project = crate::team::project_named(st, wanted).map_err(invalid)?;
            project["id"].as_str().map(str::to_owned)
        }
    };
    let runtime = st.runtimes.read().await.iter().find(|runtime| runtime["provider"].as_str() == Some(provider)).cloned().ok_or_else(|| invalid(format!("No {provider} runtime is installed.")))?;
    // Created bots inherit a safe mode from the Manager: never bypass.
    let approval = if agent_id.and_then(|id| st.db.agent_get(id).ok()).and_then(|manager| manager["effectiveApprovalMode"].as_str().map(str::to_owned)).as_deref() == Some("auto") { "auto" } else { "ask" };
    let mut fields = json!({"name": name, "runtimeId": runtime["id"], "approvalMode": approval});
    if !payload["description"].as_str().unwrap_or("").is_empty() { fields["description"] = payload["description"].clone(); }
    if !payload["instructions"].as_str().unwrap_or("").is_empty() { fields["instructions"] = payload["instructions"].clone(); }
    if !payload["model"].as_str().unwrap_or("").is_empty() { fields["model"] = payload["model"].clone(); }
    for key in ["thinking", "look", "approvalMode"] { if let Some(value) = payload.get(key) { fields[key] = value.clone(); } }
    let agent = crate::agent_create_from_rpc(st, fields).await?;
    let created_id = agent["id"].as_str().unwrap_or("").to_owned();
    let mut team_fields = json!({"tags":payload["tags"]});
    if !role.is_empty() { team_fields["role"] = json!(role); }
    if let Some(project_id) = &project_id { team_fields["projectId"] = json!(project_id); }
    if team_fields.as_object().is_some_and(|object| !object.is_empty()) {
        let (_agent, events) = st.db.agent_set_team(&created_id, &team_fields).map_err(agent_error)?;
        st.broadcast_persisted(events);
    }
    Ok((json!({"agentId": created_id, "agent": st.db.agent_get(&created_id).map_err(agent_error)?}), format!("created bot {name}")))
}

async fn apply_task(st: &AppState, session_id: &str, payload: &Value) -> Result<(Value, String), DispatchError> {
    // Cards persisted before P7 have only a brief. New tool calls require the
    // Manager-filled contract, while old approvals retain their delivery path.
    let mut compatible = payload.clone();
    if compatible.get("doneGoal").is_none() { compatible["doneGoal"] = json!("Complete the task described in the brief."); }
    if compatible.get("reportBack").is_none() { compatible["reportBack"] = json!("Report results, evidence and open questions."); }
    let payload = validate_task(&compatible).map_err(invalid)?;
    let manager = manager_of_session(st, session_id).map_err(invalid)?;
    validate_task_target(st, &manager, &payload).map_err(invalid)?;
    let bot = payload["bot"].as_str().unwrap_or("");
    // FIX39 item 19.4: the task's project decides the folder the delegated
    // conversation runs in, so the approver sees — and the daemon uses — the
    // exact place the bot may write with `auto`.
    let mut project_path = Value::Null;
    if let Some(project) = payload["project"].as_str().filter(|project| !project.is_empty()) {
        let found = crate::team::project_named(st, project).map_err(invalid)?;
        project_path = json!(found["path"].as_str().unwrap_or(""));
    }
    let brief = format!("{}\n\nDone goal:\n{}\n\nReport back:\n{}", payload["brief"].as_str().unwrap_or(""), payload["doneGoal"].as_str().unwrap_or(""), payload["reportBack"].as_str().unwrap_or(""));
    let topic = payload["topic"].as_str().filter(|topic| !topic.is_empty()).map(str::to_owned).unwrap_or_else(|| crate::team::topic_from(payload["brief"].as_str().unwrap_or("Task")));
    let delegation = crate::team::delegate_approved(st, session_id, &json!({"blob": bot, "message": brief, "projectPath": project_path,"topic":topic,"conversation":payload["conversation"],"doneGoal":payload["doneGoal"],"role":payload["role"]})).await.map_err(invalid)?;
    // A replayed approval must not read as a second task: it names the assignment
    // that already exists.
    let verb = if delegation.duplicate.is_some() { "had already sent this task to" } else if delegation.started { "started a task for" } else { "queued a task for" };
    Ok((json!({"sideSessionId": delegation.side, "topic": delegation.title, "bot": delegation.target_name, "started": delegation.started, "projectPath": project_path}), format!("{verb} {}", delegation.target_name)))
}

/// Apply an approved bot permission change, identified by a side conversation. Full access is
/// refused even here, and a locked bot refuses the change. P5 audit S5: the
/// proposal may have been edited before approval, so the target conversation is
/// re-checked against the Manager that proposed it, exactly as at create time.
async fn apply_permission(st: &AppState, agent_id: Option<&str>, payload: &Value) -> Result<(Value, String), DispatchError> {
    let conversation = payload["conversation"].as_str().unwrap_or("").to_owned();
    let mode = payload["mode"].as_str().unwrap_or("ask").to_owned();
    if !matches!(mode.as_str(), "ask" | "auto") {
        return Err(invalid("A conversation permission must be ask or auto.".into()));
    }
    let row = st.db.session_detail(&conversation).map_err(|_| invalid("That conversation is no longer available.".into()))?;
    if row["link"]["kind"] != "side" { return Err(invalid("That conversation is not a side conversation.".into())); }
    let manager_id = agent_id.unwrap_or("");
    if row["link"]["peerAgentId"].as_str() != Some(manager_id) {
        return Err(invalid("That conversation was not started by the CEO that proposed this change.".into()));
    }
    let target_id = row["agentId"].as_str().unwrap_or("").to_owned();
    if st.db.agent_get(&target_id).map(|agent| crate::bot_is_locked(&agent)).unwrap_or(false) {
        return Err(derr("conflict", "This bot is locked. Unlock it to change its settings.", StatusCode::CONFLICT));
    }
    // The conversation identifies the bot; permissions apply to all its chats.
    let (_, events) = st.db.agent_update(&target_id, &json!({"approvalMode":mode})).map_err(agent_error)?;
    st.broadcast_persisted(events);
    sync_bot_permission(st,&target_id).await;
    Ok((json!({"sessionId": conversation, "approvalMode": mode}), format!("set a conversation's permission to {mode}")))
}

/// FIX39 P10: validate a merge proposal. Only the daemon creates these, but a
/// decision may carry owner edits, so every field is re-checked before git runs.
fn validate_merge(args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("the merge proposal must be an object.")?;
    reject_unknown(map, &["action", "worktree", "repo", "branch", "baseBranch", "baseCommit", "conversation", "botName", "taskTitle", "files", "fileStats", "diffSummary"], "the merge proposal")?;
    if map.get("action").is_some_and(|action| action != "merge") { return Err("Unsupported merge action.".into()); }
    let worktree = required_str(map, "worktree", 1000)?;
    let repo = required_str(map, "repo", 1000)?;
    let branch = required_str(map, "branch", 200)?;
    if !branch.starts_with("retinue/") { return Err("That is not a Retinue task branch.".into()); }
    let base = required_str(map, "baseBranch", 200)?;
    let base_commit = optional_str(map, "baseCommit", 100)?;
    let conversation = optional_str(map, "conversation", 80)?;
    let bot_name = optional_str(map, "botName", 80)?;
    let task_title = optional_str(map, "taskTitle", 120)?;
    let files = map.get("files").and_then(Value::as_array)
        .map(|files| files.iter().filter_map(Value::as_str).take(50).map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    let diff_summary = optional_str(map, "diffSummary", 200)?;
    // Display only: kept to the same 50 paths, each with plain counts and nothing else.
    let file_stats = map.get("fileStats").and_then(Value::as_array).map(|stats| stats.iter().take(50).filter_map(|stat| {
        let path = stat["path"].as_str().filter(|path| !path.is_empty() && path.len() <= 1000)?;
        Some(json!({"path": path, "added": stat["added"].as_u64(), "removed": stat["removed"].as_u64(), "new": stat["new"].as_bool().unwrap_or(false)}))
    }).collect::<Vec<_>>()).unwrap_or_default();
    Ok(json!({"action":"merge","worktree":worktree,"repo":repo,"branch":branch,"baseBranch":base,"baseCommit":base_commit,"conversation":conversation,"botName":bot_name,"taskTitle":task_title,"files":files,"fileStats":file_stats,"diffSummary":diff_summary}))
}

/// Close a conversation's coding agent, if it is running. An agent keeps working in
/// the folder it started in whatever the conversation's record says, and its process
/// may hold that folder; the next message starts it again in the conversation's folder.
async fn close_agent(st: &AppState, conversation: &str) {
    if st.sessions.lock().await.contains_key(conversation) { let _ = crate::close_session(st, conversation).await; }
}

/// Finish with a task copy: drop the `worktree` record from the conversation's
/// link so the same copy is not offered again, and point the conversation back at
/// the project folder. The copy's own folder is gone, so a follow-up that resumes
/// the same session must not be left aimed at a deleted folder.
async fn finish_worktree(st: &AppState, conversation: &str, repo: &Path) {
    close_agent(st, conversation).await;
    let Ok(row) = st.db.session_detail(conversation) else { return };
    let mut link = row["link"].clone();
    if let Some(object) = link.as_object_mut() { object.remove("worktree"); }
    let _ = st.db.set_session_link(conversation, &link);
    if repo.is_absolute() { let _ = st.db.set_session_project_path(conversation, &repo.to_string_lossy()); }
}

/// Gives a task's next attempt the copy an earlier one worked in, with what it left there
/// (26 December 2026). The earlier conversation goes back to the project, and an offer to
/// merge that still waits is withdrawn: the new attempt makes its own when it ends.
pub(crate) async fn take_over_copy(st: &AppState, conversations: &[String]) -> Option<Value> {
    for conversation in conversations {
        let Ok(row) = st.db.session_detail(conversation) else { continue };
        let worktree = row["link"]["worktree"].clone();
        let Some(path) = worktree["path"].as_str() else { continue };
        if !Path::new(path).is_dir() || crate::team::session_busy(st, conversation).await { continue; }
        let offers: Vec<Value> = st.db.proposals_pending().unwrap_or_default().into_iter().filter(|row| row["kind"] == "merge" && row["payload"]["worktree"] == worktree["path"]).collect();
        // A decision being taken now may be this very merge, so its copy is left alone. Never
        // waited for: approving a card can start a task, and that ends up here.
        let guard = st.team.proposal_decision.try_lock();
        if guard.is_err() && !offers.is_empty() { continue; }
        for offer in &offers {
            let (Some(id), decided_at) = (offer["id"].as_str(), iso(Utc::now())) else { continue };
            if !st.db.proposal_decide(id, "rejected", None, "reject", &decided_at).unwrap_or(false) { continue; }
            post_note(st, conversation, "The next attempt goes on in this copy, so its changes are offered for merge there.", id, "merge", "rejected").await;
            st.emit("permission.resolved", json!({"permissionId": id, "choice": "reject", "status": "rejected"})).await;
            st.emit("proposal.changed", json!({"id":id,"kind":"merge","sessionId":conversation,"status":"rejected","result":Value::Null,"decidedAt":decided_at})).await;
        }
        drop(guard);
        finish_worktree(st, conversation, &PathBuf::from(worktree["repo"].as_str().unwrap_or(""))).await;
        return Some(worktree);
    }
    None
}

/// Clear away a removed copy's empty folder once its closed agent has let go of it:
/// the ACP adapter stops an idle process after 30 seconds. `remove_dir` refuses a
/// folder with anything in it, so this can only ever take an empty one.
fn tidy_emptied_folder(folder: PathBuf) {
    if !folder.exists() { return; }
    tokio::spawn(async move {
        tokio::time::sleep(EMPTIED_FOLDER_HELD_FOR).await;
        let _ = std::fs::remove_dir(&folder);
    });
}

/// Remove a rejected task's copy and branch. Only reached when the owner chooses
/// Discard on the merge card. Returns whether the copy is actually gone, so a
/// locked folder is reported instead of swallowed.
async fn discard_task_copy(payload: &Value) -> bool {
    let repo = PathBuf::from(payload["repo"].as_str().unwrap_or(""));
    let worktree = PathBuf::from(payload["worktree"].as_str().unwrap_or(""));
    let branch = payload["branch"].as_str().unwrap_or("").to_owned();
    if !(repo.is_absolute() && worktree.is_absolute() && branch.starts_with("retinue/")) { return false; }
    tokio::task::spawn_blocking(move || crate::worktree::discard(&repo, &worktree, &branch)).await.unwrap_or(false)
}

/// What the merge did, for either an approved card or the automatic merge.
struct MergedTask {
    how: String,
    gone: bool,
    repo: PathBuf,
    worktree: PathBuf,
}

/// Why the merge did not run. A git refusal leaves the proposal pending; a failed
/// task is the daemon's own problem, as an approved card has always reported it.
enum MergeFailure {
    Internal,
    Git(String),
}

impl MergeFailure {
    fn message(&self) -> &str {
        match self {
            Self::Internal => "The merge could not be run.",
            Self::Git(error) => error,
        }
    }
}

/// Commit the task copy and merge its branch into the main checkout (fast-forward
/// or a clean merge commit, never forced), then close the conversation's agent and
/// remove the copy and branch. Never pushes. An error means nothing was merged: a
/// dirty or mis-branched main checkout and a conflict are refused with the main
/// checkout left as it was.
async fn merge_task_copy(st: &AppState, payload: &Value) -> Result<MergedTask, MergeFailure> {
    let repo = PathBuf::from(payload["repo"].as_str().unwrap_or(""));
    let worktree = PathBuf::from(payload["worktree"].as_str().unwrap_or(""));
    if !repo.is_absolute() || !worktree.is_absolute() { return Err(MergeFailure::Git("The merge needs full folder paths.".to_owned())); }
    let branch = payload["branch"].as_str().unwrap_or("").to_owned();
    let base = payload["baseBranch"].as_str().unwrap_or("").to_owned();
    let conversation = payload["conversation"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
    // A fixed, content-free commit message: the branch slug, never the task text.
    let message = format!("Retinue task {}", branch.trim_start_matches("retinue/"));
    let (merge_repo, merge_worktree, merge_branch, merge_base) = (repo.clone(), worktree.clone(), branch.clone(), base.clone());
    let how = tokio::task::spawn_blocking(move || {
        crate::worktree::commit_all(&merge_worktree, &message)?;
        crate::worktree::merge(&merge_repo, &merge_worktree, &merge_branch, &merge_base)
    })
    .await
    .map_err(|_| MergeFailure::Internal)?
    .map_err(MergeFailure::Git)?;
    if let Some(conversation) = &conversation { close_agent(st, conversation).await; }
    let (cleanup_repo, cleanup_worktree, cleanup_branch) = (repo.clone(), worktree.clone(), branch.clone());
    let gone = tokio::task::spawn_blocking(move || crate::worktree::remove_after_merge(&cleanup_repo, &cleanup_worktree, &cleanup_branch)).await.unwrap_or(false);
    Ok(MergedTask { how, gone, repo, worktree })
}

/// Apply an approved merge: commit the task copy, merge its branch into the main
/// checkout (fast-forward or a merge commit, never forced), then remove the copy
/// and branch. A dirty or mis-branched main checkout, or a conflict, leaves the
/// proposal pending so the owner can fix it and approve again.
/// The Manager for an approved merge, or the employee whose own copy this is: a group
/// member, a board task or a scheduled run (26 December 2026), whose card stands in its own
/// conversation. Every other merge still needs a CEO conversation. The copy must be the
/// conversation's own: the card names the same conversation it was raised from, and that
/// conversation is still open.
pub(crate) fn merge_manager(st: &AppState, session_id: &str, payload: &Value) -> Result<Value, String> {
    match manager_of_session(st, session_id) {
        Ok(manager) => Ok(manager),
        Err(refusal) => {
            let row = st.db.session_brief(session_id).ok();
            let own_copy = payload["conversation"].as_str() == Some(session_id);
            let may_own = row.as_ref().is_some_and(|row| matches!(row["link"]["kind"].as_str(), Some("group" | "task" | "automation")) && row["archived"] != true);
            if !own_copy || !may_own {
                return Err(refusal);
            }
            let Some(agent_id) = row.as_ref().and_then(|row| row["agentId"].as_str().filter(|id| !id.is_empty())) else {
                return Err(refusal);
            };
            st.db.agent_get(agent_id).map_err(|_| "Your bot is no longer available.".to_owned())
        }
    }
}

async fn apply_merge(st: &AppState, session_id: &str, payload: &Value) -> Result<(Value, String), DispatchError> {
    merge_manager(st, session_id, payload).map_err(invalid)?;
    let payload = validate_merge(payload).map_err(invalid)?;
    let repo = PathBuf::from(payload["repo"].as_str().unwrap_or(""));
    let worktree = PathBuf::from(payload["worktree"].as_str().unwrap_or(""));
    if !repo.is_absolute() || !worktree.is_absolute() { return Err(invalid("The merge needs full folder paths.".into())); }
    let branch = payload["branch"].as_str().unwrap_or("").to_owned();
    let base = payload["baseBranch"].as_str().unwrap_or("").to_owned();
    // Audit F3: a task is multi-turn, so an approval can arrive mid-turn. Committing
    // then would race the bot's edits and `worktree remove --force` would fail on a
    // folder the CLI still holds open. Refuse and leave the card pending.
    let conversation = payload["conversation"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
    if let Some(conversation) = &conversation {
        if crate::team::session_busy(st, conversation).await {
            return Err(derr("conflict", "That task is still working. Approve again when it finishes.", StatusCode::CONFLICT));
        }
    }
    let merged = merge_task_copy(st, &payload).await.map_err(|error| match error {
        MergeFailure::Internal => derr("internal", error.message(), StatusCode::INTERNAL_SERVER_ERROR),
        MergeFailure::Git(message) => derr("conflict", &message, StatusCode::CONFLICT),
    })?;
    let files = payload["files"].as_array().map(Vec::len).unwrap_or(0);
    let mut summary = format!("merged {branch} into {base} ({})", merged.how);
    if merged.gone {
        if let Some(conversation) = &conversation { finish_worktree(st, conversation, &merged.repo).await; }
        tidy_emptied_folder(merged.worktree);
    } else {
        // Keep the record so the leftover copy and branch stay tracked; never claim
        // a cleanup that did not happen.
        summary.push_str(" · the separate copy could not be removed");
    }
    Ok((json!({"branch": branch, "repo": merged.repo, "how": merged.how, "files": files, "copyRemoved": merged.gone}), summary))
}

/// The setting that holds the repositories where auto-merge is on, as
/// `{"<normalized repo>": true}`. Paths belong to this machine, so the key is
/// never exported in a backup.
pub(crate) const AUTO_MERGE_SETTING: &str = "proposal.autoMerge";

/// The stored auto-merge entries, keyed by `worktree::normalize`.
fn auto_merge_entries(st: &AppState) -> serde_json::Map<String, Value> {
    st.db.settings().ok()
        .and_then(|settings| settings.get(AUTO_MERGE_SETTING).and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// Whether auto-merge is on for this repository. The merge payload and the RPC
/// both carry the path as `worktree::native_string` made it, so the comparison is
/// case- and separator-insensitive.
fn auto_merge_on(st: &AppState, repo: &Path) -> bool {
    auto_merge_entries(st).get(&crate::worktree::normalize(repo)).and_then(Value::as_bool) == Some(true)
}

/// Auto-merge may only be turned on for the root of a real git repository where
/// Retinue has made a task copy: the same family folder a merge checks.
fn check_auto_merge_repo(repo: &str) -> Result<(), DispatchError> {
    let path = Path::new(repo);
    let Some(root) = crate::worktree::repo_root(path) else {
        return Err(invalid("Auto-merge needs a folder that is a git repository.".into()));
    };
    if crate::worktree::normalize(&root) != crate::worktree::normalize(path) {
        return Err(invalid("Auto-merge needs the repository's own folder, not one inside it.".into()));
    }
    if !crate::worktree::has_family(&root) {
        return Err(invalid("Auto-merge is available once a Retinue task has run in its own copy of this repository.".into()));
    }
    Ok(())
}

/// `proposal.autoMerge.get {repo}` and `.set {repo, enabled, confirm}`. Turning
/// it on needs `confirm`, and the repository must be one Retinue has copied for a
/// task. Off removes the entry.
pub async fn auto_merge_rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    let repo = p["repo"].as_str().map(str::trim).filter(|repo| !repo.is_empty() && repo.chars().count() <= 1000)
        .ok_or_else(|| invalid("repo is required.".into()))?
        .to_owned();
    match method {
        "proposal.autoMerge.get" => Ok(json!({"repo": repo, "enabled": auto_merge_on(st, Path::new(&repo))})),
        "proposal.autoMerge.set" => {
            let enabled = p["enabled"].as_bool().ok_or_else(|| invalid("enabled must be true or false.".into()))?;
            if enabled && p["confirm"] != true {
                return Err(invalid("Turn on auto-merge only after confirming it.".into()));
            }
            if enabled { check_auto_merge_repo(&repo)?; }
            let mut entries = auto_merge_entries(st);
            let key = crate::worktree::normalize(Path::new(&repo));
            if enabled { entries.insert(key, json!(true)); } else { entries.remove(&key); }
            let events = st.db.set_setting(AUTO_MERGE_SETTING, &Value::Object(entries)).map_err(agent_error)?;
            st.broadcast_persisted(events);
            st.emit("proposal.autoMerge.changed", json!({"repo": repo, "enabled": enabled})).await;
            Ok(json!({"repo": repo, "enabled": enabled}))
        }
        _ => Err(invalid("Unsupported auto-merge method.".into())),
    }
}

/// Run before every turn: a copy that lost its files while its conversation stayed
/// open gets them back, so the bot never works in an empty folder outside the
/// repository, where nothing it writes could be seen or merged.
pub(crate) async fn before_task_turn(st: &AppState, session_id: &str) {
    let Ok(row) = st.db.session_detail(session_id) else { return };
    let worktree = &row["link"]["worktree"];
    if !worktree.is_object() { return; }
    let repo = PathBuf::from(worktree["repo"].as_str().unwrap_or(""));
    let workdir = PathBuf::from(worktree["path"].as_str().unwrap_or(""));
    let branch = worktree["branch"].as_str().unwrap_or("").to_owned();
    let base_commit = worktree["baseCommit"].as_str().unwrap_or("").to_owned();
    let (restore_branch, restore_base) = (branch.clone(), base_commit);
    let repair = tokio::task::spawn_blocking(move || crate::worktree::restore(&repo, &workdir, &restore_branch, &restore_base)).await.unwrap_or(crate::worktree::Repair::Lost);
    match repair {
        crate::worktree::Repair::Intact => {}
        crate::worktree::Repair::Restored => crate::team::note(st, session_id, &format!("This conversation's separate copy of the project had been emptied, so it was restored from {branch}."), json!({"kind":"worktree","direction":"restored","branch":branch})).await,
        crate::worktree::Repair::Lost => crate::team::note(st, session_id, "This conversation's separate copy of the project is gone and could not be restored, so git isn't tracking this folder and its changes can't be merged.", json!({"kind":"worktree","direction":"lost","branch":branch})).await,
    }
}

/// FIX39 P10: run after every turn. When a side conversation that ran in its own
/// worktree finishes, the Manager proposes merging it back. A copy with no changes
/// stays: its conversation is still open and can get another message. It goes on
/// the abandoned list once that conversation is deleted or archived.
pub(crate) async fn after_task_turn(st: &AppState, session_id: &str, outcome: &str) {
    if outcome != "turn.completed" { return; }
    let Ok(row) = st.db.session_detail(session_id) else { return };
    let link = row["link"].clone();
    let Some(worktree) = link.get("worktree").filter(|worktree| worktree.is_object()) else { return };
    let repo = PathBuf::from(worktree["repo"].as_str().unwrap_or(""));
    let workdir = PathBuf::from(worktree["path"].as_str().unwrap_or(""));
    let branch = worktree["branch"].as_str().unwrap_or("").to_owned();
    let base = worktree["base"].as_str().unwrap_or("").to_owned();
    let base_commit = worktree["baseCommit"].as_str().unwrap_or("").to_owned();
    if !workdir.is_dir() {
        // The copy is already gone (for example, removed by hand); just repoint the
        // conversation so a follow-up does not resume in a deleted folder.
        finish_worktree(st, session_id, &repo).await;
        return;
    }
    let (inspect_dir, inspect_base) = (workdir.clone(), base_commit.clone());
    let summary = match tokio::task::spawn_blocking(move || crate::worktree::inspect(&inspect_dir, &inspect_base)).await {
        Ok(Ok(summary)) => summary,
        _ => return,
    };
    if summary.files.is_empty() { return; }
    // One offer per copy: a second completed turn does not stack another card.
    let offered = st.db.proposals_pending().unwrap_or_default().iter()
        .any(|proposal| proposal["kind"] == "merge" && proposal["payload"]["worktree"] == worktree["path"]);
    if offered { return; }
    // 14 December 2026: a group member's task copy offers its merge as a card in
    // the member's own conversation (the group runs its members at Auto, so the
    // card is never applied automatically).
    let (origin, manager) = match link["originSessionId"].as_str().filter(|origin| st.db.session_exists(origin).unwrap_or(false)) {
        Some(origin) => {
            let Ok(manager) = manager_of_session(st, origin) else { return };
            (origin.to_owned(), manager)
        }
        // So does a board task's, and a scheduled run's (26 December 2026).
        None if matches!(link["kind"].as_str(), Some("group" | "task" | "automation")) => {
            let Some(agent) = row["agentId"].as_str().and_then(|id| st.db.agent_get(id).ok()) else { return };
            (session_id.to_owned(), agent)
        }
        None => return,
    };
    let origin = origin.as_str();
    let bot_name = row["agentId"].as_str().and_then(|id| st.db.agent_get(id).ok())
        .and_then(|agent| agent["name"].as_str().map(str::to_owned)).unwrap_or_else(|| "the bot".into());
    let task_title = row["title"].as_str().unwrap_or("the task").to_owned();
    let files: Vec<Value> = summary.files.iter().take(50).map(|file| json!(file)).collect();
    let file_stats: Vec<Value> = summary.stats.iter().take(50).map(crate::worktree::FileStat::to_json).collect();
    let payload = json!({
        "action":"merge","worktree":worktree["path"],"repo":worktree["repo"],"branch":branch,"baseBranch":base,"baseCommit":worktree["baseCommit"],
        "conversation":session_id,"botName":bot_name,"taskTitle":task_title,"files":files,"fileStats":file_stats,"diffSummary":summary.line(),
    });
    // 3 December 2026: auto-merge for this repository. When the owner turned it
    // on, the merge an approved card runs is tried at once, so a clean task
    // finishes without a card. Nothing is pushed. On any failure the card below
    // still offers the merge, with the detail saying why it could not.
    // A group member's task copy always raises the card: a group runs its members
    // at Auto, and the group's work stays the owner's to land.
    let auto_merge_error = if link["kind"] != "group" && auto_merge_on(st, &repo) {
        match merge_task_copy(st, &payload).await {
            Ok(merged) => {
                let (gone, merged_repo, merged_worktree) = (merged.gone, merged.repo, merged.worktree);
                if gone {
                    finish_worktree(st, session_id, &merged_repo).await;
                    tidy_emptied_folder(merged_worktree);
                }
                let mut text = format!("Merged automatically: {task_title} into {base} ({}).", summary.line());
                // Never claim a cleanup that did not happen: the record stays so
                // the leftover copy and branch are still tracked.
                if !gone { text.push_str(" · the separate copy could not be removed"); }
                crate::team::note(st, origin, &text, json!({"kind":"proposal","proposalKind":"merge","decision":"approved"})).await;
                return;
            }
            Err(error) => Some(error.message().to_owned()),
        }
    } else {
        None
    };
    let title = format!("Merge \"{task_title}\" into {base}");
    let detail = Some(match auto_merge_error {
        Some(error) => format!("Auto-merge could not merge it cleanly: {error} · {} · branch {branch}", summary.line()),
        None => format!("{} · branch {branch}", summary.line()),
    });
    let _ = create_proposal(st, origin, &manager, "merge", payload, title, detail).await;
}

async fn post_note(st: &AppState, session_id: &str, text: &str, id: &str, kind: &str, decision: &str) {
    crate::team::note(st, session_id, text, json!({"kind":"proposal","proposalId":id,"proposalKind":kind,"decision":decision})).await;
}

/// Whether every card of a proposal group has been decided. `proposal.decide`
/// holds the decision lock here, so no other card of the group can be
/// mid-decision.
fn proposal_group_settled(st: &AppState, kind: &str, group_id: &str) -> bool {
    !st.db.proposals_pending().unwrap_or_default().iter()
        .any(|row| row["kind"] == kind && row["payload"]["groupId"].as_str() == Some(group_id))
}

/// The employees a hire group approved, oldest card first, as
/// (proposalId, agentId, name). Each decided row keeps its result, so the hire's
/// own result names it.
fn approved_group_hires(st: &AppState, group_id: &str) -> Vec<(String, String, String)> {
    let mut hires: Vec<(String, String, String, String, String)> = Vec::new();
    for row in st.db.proposals_recent_decisions(50).unwrap_or_default() {
        if row["kind"].as_str() != Some("hire") || row["status"].as_str() != Some("approved") { continue; }
        if row["payload"]["groupId"].as_str() != Some(group_id) { continue; }
        let Some(id) = row["id"].as_str().filter(|id| !id.is_empty()) else { continue };
        let Ok(stored) = st.db.proposal_get(id) else { continue };
        let result = &stored["result"];
        let agent_id = result["agentId"].as_str().or_else(|| stored["payload"]["agentId"].as_str()).unwrap_or("").to_owned();
        let name = result["agent"]["name"].as_str().filter(|name| !name.is_empty())
            .or_else(|| stored["payload"]["nickname"].as_str())
            .unwrap_or("an employee").to_owned();
        let created = stored["createdAt"].as_str().unwrap_or("").to_owned();
        let decided = stored["decidedAt"].as_str().unwrap_or("").to_owned();
        hires.push((created, decided, id.to_owned(), agent_id, name));
    }
    hires.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    hires.into_iter().map(|(_, _, id, agent_id, name)| (id, agent_id, name)).collect()
}

/// The tasks a task group approved, oldest card first, as (proposalId, bot).
/// The delivered task's result names the bot it went to.
fn approved_group_tasks(st: &AppState, group_id: &str) -> Vec<(String, String)> {
    let mut tasks: Vec<(String, String, String, String)> = Vec::new();
    for row in st.db.proposals_recent_decisions(50).unwrap_or_default() {
        if row["kind"].as_str() != Some("task") || row["status"].as_str() != Some("approved") { continue; }
        if row["payload"]["groupId"].as_str() != Some(group_id) { continue; }
        let Some(id) = row["id"].as_str().filter(|id| !id.is_empty()) else { continue };
        let Ok(stored) = st.db.proposal_get(id) else { continue };
        let bot = stored["result"]["bot"].as_str().filter(|bot| !bot.is_empty())
            .or_else(|| stored["payload"]["botName"].as_str())
            .unwrap_or("a bot").to_owned();
        let created = stored["createdAt"].as_str().unwrap_or("").to_owned();
        let decided = stored["decidedAt"].as_str().unwrap_or("").to_owned();
        tasks.push((created, decided, id.to_owned(), bot));
    }
    tasks.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    tasks.into_iter().map(|(_, _, id, bot)| (id, bot)).collect()
}

/// "one", "one and two", "one, two and three": a list the way a sentence reads.
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        _ => { let (last, rest) = names.split_last().expect("a non-empty list"); format!("{} and {last}", rest.join(", ")) }
    }
}

/// The distinct names in order, so five tasks for one bot name it once.
fn distinct_names(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names { if !out.contains(&name) { out.push(name); } }
    out
}

/// One notice per proposal group, posted when its last pending card is decided.
/// Hires name every employee the group hired; tasks name the bots and the count.
/// A group of one task keeps the card's own summary ("started a task for Ada").
/// Returns false when there is nothing to say, so the caller falls back to the
/// card's own notice.
async fn post_group_note(st: &AppState, session_id: &str, triggered_by: &str, kind: &str, group_id: &str, payload: &Value, summary: Option<&str>) -> bool {
    let (text, meta) = match kind {
        "hire" => {
            let hires = approved_group_hires(st, group_id);
            let names: Vec<String> = hires.iter().map(|(_, _, name)| name.clone()).collect();
            let agent_ids: Vec<String> = hires.iter().map(|(_, agent_id, _)| agent_id.clone()).collect();
            if names.is_empty() { return false; }
            // The notice is about the approvals, so its card is the last approved
            // hire even when a rejected card was the one that closed the group.
            let proposal_id = hires.last().map(|(id, _, _)| id.as_str()).unwrap_or(triggered_by);
            let project_name = payload["projectName"].as_str().unwrap_or("the project");
            (format!("Approved: hired {} into {project_name}", and_list(&names)), json!({
                "kind":"proposal","proposalId":proposal_id,"proposalKind":"hire","decision":"approved",
                "agentIds":agent_ids,"names":names,"projectName":project_name
            }))
        }
        "task" => {
            let tasks = approved_group_tasks(st, group_id);
            if tasks.is_empty() { return false; }
            let count = tasks.len();
            let bots = distinct_names(tasks.iter().map(|(_, bot)| bot.clone()).collect());
            let proposal_id = tasks.last().map(|(id, _)| id.as_str()).unwrap_or(triggered_by);
            let text = match summary.filter(|_| count == 1) {
                Some(summary) => format!("Approved: {summary}"),
                None if count == 1 => format!("Approved: assigned 1 task to {}", and_list(&bots)),
                None => format!("Approved: assigned {count} tasks to {}", and_list(&bots)),
            };
            (text, json!({"kind":"proposal","proposalId":proposal_id,"proposalKind":"task","decision":"approved"}))
        }
        _ => return false,
    };
    crate::team::note(st, session_id, &text, meta).await;
    true
}

/// `proposal.decide { id, decision, edits? }`.
pub async fn decide(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = p["id"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| invalid("id is required.".into()))?;
    let _decision_guard = st.team.proposal_decision.lock().await;
    let decision = p["decision"].as_str().map(str::trim).unwrap_or("");
    if !["approve", "reject"].contains(&decision) { return Err(invalid("decision must be \"approve\" or \"reject\".".into())); }
    let proposal = st.db.proposal_get(id).map_err(|_| derr("conflict", "That proposal is no longer available.", StatusCode::CONFLICT))?;
    if proposal["status"].as_str() != Some("pending") { return Err(derr("conflict", "That proposal has already been decided.", StatusCode::CONFLICT)); }
    let session_id = proposal["sessionId"].as_str().unwrap_or("").to_owned();
    let kind = proposal["kind"].as_str().unwrap_or("").to_owned();
    // A paired device deletes nothing for good (`session.delete` is `never` in `tiers.json`),
    // so it does not approve the card that would.
    if kind == "agent_call" && decision == "approve" && crate::router::current_dispatch_origin() == crate::router::DispatchOrigin::Remote {
        return Err(derr("forbidden_remote", "Approve this one on the computer: it cannot be undone.", StatusCode::FORBIDDEN));
    }
    let agent_id = proposal["agentId"].as_str().map(str::to_owned);
    let mut payload = proposal["payload"].clone();
    if let Some(edits) = p.get("edits").filter(|edits| !edits.is_null()) {
        if !edits.is_object() { return Err(invalid("edits must be an object.".into())); }
        merge_payload(&mut payload, edits);
    }
    let decided_at = iso(Utc::now());
    // Cards from one `propose_hires` call or one CEO turn share a group: they get
    // one notice for the whole group, posted when the last of them is decided.
    let group_id = if matches!(kind.as_str(), "hire" | "task") { payload["groupId"].as_str().filter(|group| !group.is_empty()).map(str::to_owned) } else { None };
    if decision == "reject" {
        // FIX39 P10 audit F3: discarding a copy the task is still editing would
        // race the bot and leave an orphan folder. Refuse and leave the card
        // pending; a plain reject (keep the branch) is always allowed.
        let discarding = kind == "merge" && p["discard"].as_bool() == Some(true);
        if discarding {
            if let Some(conversation) = payload["conversation"].as_str().filter(|id| !id.is_empty()) {
                if crate::team::session_busy(st, conversation).await {
                    return Err(derr("conflict", "That task is still working. Reject again when it finishes.", StatusCode::CONFLICT));
                }
            }
        }
        if !st.db.proposal_decide(id, "rejected", None, "reject", &decided_at).map_err(agent_error)? {
            return Err(derr("conflict", "That proposal has already been decided.", StatusCode::CONFLICT));
        }
        // FIX39 P10: a rejected merge keeps the task's copy by default; the owner
        // may instead choose to discard the branch and its copy.
        let mut note = format!("Rejected: {}", describe(&kind, &payload));
        if discarding {
            let conversation = payload["conversation"].as_str().filter(|id| !id.is_empty());
            if let Some(conversation) = conversation { close_agent(st, conversation).await; }
            if discard_task_copy(&payload).await {
                if let Some(conversation) = conversation {
                    finish_worktree(st, conversation, &PathBuf::from(payload["repo"].as_str().unwrap_or(""))).await;
                }
                tidy_emptied_folder(PathBuf::from(payload["worktree"].as_str().unwrap_or("")));
            } else {
                note.push_str(" · the separate copy could not be removed");
            }
        }
        post_note(st, &session_id, &note, id, &kind, "rejected").await;
        // A rejected last card still closes its group: the cards approved before
        // it were waiting for this decision and are named in the one notice.
        if let Some(group_id) = group_id.as_deref().filter(|group| proposal_group_settled(st, &kind, group)) {
            post_group_note(st, &session_id, id, &kind, group_id, &payload, None).await;
        }
        st.emit("permission.resolved", json!({"permissionId": id, "choice": "reject", "status": "rejected"})).await;
        st.emit("proposal.changed", json!({"id":id,"kind":kind,"sessionId":session_id,"status":"rejected","result":Value::Null,"decidedAt":decided_at})).await;
        return Ok(json!({"id": id, "decision": "rejected"}));
    }
    // Approve: run the action, then record the outcome. A validation failure
    // (a missing folder, an unknown project) leaves the proposal pending so the
    // owner can fix the card and try again.
    let (result, summary) = apply(st, &session_id, agent_id.as_deref(), &kind, &payload).await?;
    if !st.db.proposal_decide(id, "approved", Some(&result), "approve", &decided_at).map_err(agent_error)? {
        return Err(derr("conflict", "That proposal has already been decided.", StatusCode::CONFLICT));
    }
    // One notice per group: quiet until its last pending card is decided, then
    // name every employee hired or every task assigned. A single-card group
    // behaves as before because the reading returns its one card.
    match group_id.as_deref().filter(|group| proposal_group_settled(st, &kind, group)) {
        Some(group_id) => {
            if !post_group_note(st, &session_id, id, &kind, group_id, &payload, Some(&summary)).await {
                post_note(st, &session_id, &format!("Approved: {summary}"), id, &kind, "approved").await;
            }
        }
        None if group_id.is_some() => {}
        None => post_note(st, &session_id, &format!("Approved: {summary}"), id, &kind, "approved").await,
    }
    st.emit("permission.resolved", json!({"permissionId": id, "choice": "approve", "status": "resolved"})).await;
    st.emit("proposal.changed", json!({"id":id,"kind":kind,"sessionId":session_id,"status":"approved","result":result,"decidedAt":decided_at})).await;
    Ok(json!({"id": id, "decision": "approved", "result": result}))
}

/// `proposal.decideAll { groupId }`: approve every waiting card of one group in
/// creation order. Each card goes through `decide`, so it takes the same
/// `proposal_decision` mutex and runs the same apply path; a card another caller
/// already decided is skipped, and a refusal is reported while the rest are still
/// tried. Answers with the counts and the first refusal.
pub async fn decide_all(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let group_id = p["groupId"].as_str().map(str::trim).filter(|group| !group.is_empty()).ok_or_else(|| invalid("groupId is required.".into()))?;
    // `proposals_pending` is oldest first, which is the card order on screen.
    let ids: Vec<String> = st.db.proposals_pending().unwrap_or_default().into_iter()
        .filter(|row| row["payload"]["groupId"].as_str() == Some(group_id))
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect();
    let (mut count, mut skipped, mut failed) = (0, 0, 0);
    let mut refusal: Option<String> = None;
    for id in &ids {
        match decide(st, &json!({"id": id, "decision": "approve"})).await {
            Ok(_) => count += 1,
            Err(error) if error.1.code == "conflict" => skipped += 1,
            Err(error) => { failed += 1; if refusal.is_none() { refusal = Some(error.1.message.clone()); } }
        }
    }
    Ok(json!({"groupId": group_id, "count": count, "skipped": skipped, "failed": failed, "refusal": refusal}))
}

/// Expire proposals whose 24 hours have lapsed. Called from the same periodic
/// sweep as the questions, so a lapsed card disappears from every surface.
pub async fn sweep(st: &AppState) {
    sweep_at(st, Utc::now()).await;
}

/// The injectable-clock form: `at` is "now". A proposal created at `at0` lasts
/// until `at0 + 24h`, so a caller can fast-forward the clock in a test.
pub async fn sweep_at(st: &AppState, at: DateTime<Utc>) {
    // FIX39 P7 audit F4: the same mutex as `proposal.decide`, so expiring a card
    // and approving it cannot race. A decision holds it across apply and record.
    let _decision_guard = st.team.proposal_decision.lock().await;
    let cutoff = iso(at - Duration::hours(EXPIRY_HOURS));
    let decided_at = iso(at);
    let expired = match st.db.expire_due_proposals(&cutoff, &decided_at) { Ok(rows) => rows, Err(_) => return };
    for row in expired {
        let id = row["id"].as_str().unwrap_or("").to_owned();
        let session_id = row["sessionId"].as_str().unwrap_or("").to_owned();
        let kind = row["kind"].as_str().unwrap_or("").to_owned();
        let payload = row["payload"].clone();
        st.emit("permission.resolved", json!({"permissionId": id, "choice": "expired", "status": "expired"})).await;
        if !session_id.is_empty() {
            post_note(st, &session_id, &format!("Expired: {}", describe(&kind, &payload)), &id, &kind, "expired").await;
            st.emit("proposal.changed", json!({"id":id,"kind":kind,"sessionId":session_id,"status":"expired","result":Value::Null,"decidedAt":decided_at})).await;
        }
    }
}

fn tag_schema() -> Value { json!({"type":"array","maxItems":8,"items":{"type":"string","minLength":1,"maxLength":24}}) }

fn validated_tags(value: Option<&Value>) -> Result<Value, String> {
    let Some(value) = value else { return Ok(json!([])) };
    let tags = value.as_array().filter(|tags| tags.len() <= 8).ok_or("tags must be an array of at most 8 strings.")?;
    let mut clean = Vec::new();
    for tag in tags {
        let tag = tag.as_str().map(str::trim).filter(|tag| !tag.is_empty() && tag.chars().count() <= 24 && !tag.chars().any(char::is_control)).ok_or("Each tag must be 1 to 24 characters without controls.")?.to_lowercase();
        if tag.chars().count() > 24 { return Err("Each normalized tag must be at most 24 characters.".into()); }
        if !clean.contains(&tag) { clean.push(tag); }
    }
    Ok(json!(clean))
}

fn validate_bot_options(payload: &Value) -> Result<(), String> {
    if payload.get("approvalMode").is_some_and(|mode| !matches!(mode.as_str(), Some("ask" | "auto"))) {
        return Err("The CEO can propose ask or auto, never Full access.".into());
    }
    for key in ["model", "thinking"] {
        if let Some(value) = payload.get(key).filter(|value| !value.is_null()) {
            let text = value.as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= 200 && !text.contains('\0')).ok_or_else(|| format!("{key} must be a model/effort id or null."))?;
            if text.trim() != text { return Err(format!("{key} must not have surrounding spaces.")); }
        }
    }
    if payload.get("look").is_some_and(|look| !look.is_null() && (!look.is_object() || look.to_string().len() > 8192)) {
        return Err("look must be a small Retinue look object or null.".into());
    }
    Ok(())
}

async fn validate_update(st: &AppState, kind: &str, args: &Value) -> Result<Value, String> {
    let map = args.as_object().ok_or("The update must be an object.")?;
    let (key, allowed): (&str, &[&str]) = if kind == "bot" {
        ("blob", &["action","targetName","blob","name","description","role","instructions","tags","look","model","thinking","approvalMode"])
    } else { ("project", &["action","targetName","project","description","tags"]) };
    reject_unknown(map, allowed, "the update")?;
    if args.get("action").is_some_and(|action| action != "update") { return Err("Unsupported update action.".into()); }
    let wanted = required_str(map, key, 200)?;
    let target = if kind == "bot" { crate::team::blob_named(st, &wanted)? } else { crate::team::project_named(st, &wanted)? };
    if kind == "bot" && crate::bot_is_locked(&target) { return Err("This bot is locked. Unlock it to change its settings.".into()); }
    let mut out = json!({"action":"update",key:target["id"]});
    for (field, limit) in [("name",40),("description",255),("role",40),("instructions",4000)] {
        if map.contains_key(field) {
            let value = if field == "name" { required_str(map,field,limit)? } else { optional_str(map,field,limit)? };
            if value.contains('\0') { return Err(format!("{field} cannot contain a null character.")); }
            out[field] = json!(value);
        }
    }
    if map.contains_key("tags") { out["tags"] = validated_tags(map.get("tags"))?; }
    for field in ["look","model","thinking","approvalMode"] { if let Some(value) = map.get(field) { out[field] = value.clone(); } }
    if out.as_object().unwrap().len() == 2 { return Err("Give at least one field to update.".into()); }
    if kind == "bot" {
        validate_bot_options(&out)?;
        let mut effective = target.clone();
        for (key,value) in out.as_object().unwrap() { effective[key] = value.clone(); }
        if map.contains_key("model") || map.contains_key("thinking") {
            crate::validate_agent_catalog(st, target["runtimeId"].as_str().unwrap_or(""), &effective).await.map_err(|error| error.1.message)?;
        }
    }
    out["targetName"] = target["name"].clone();
    Ok(out)
}

pub async fn propose_update(st: &AppState, session_id: &str, kind: &str, args: &Value) -> Result<String, String> {
    let manager = manager_of_session(st, session_id)?;
    let payload = validate_update(st, kind, args).await?;
    let recorded = create_proposal(st,session_id,&manager,kind,payload,format!("Update {kind} settings"),None).await?;
    Ok(recorded.text())
}

async fn apply_update(st: &AppState, kind: &str, payload: &Value) -> Result<(Value,String), DispatchError> {
    let payload = validate_update(st, kind, payload).await.map_err(invalid)?;
    if kind == "project" {
        let id = payload["project"].as_str().unwrap();
        let mut fields = payload.clone();
        for key in ["action","targetName","project"] { fields.as_object_mut().unwrap().remove(key); }
        let (project,events) = st.db.project_update(id,&fields).map_err(agent_error)?;
        st.broadcast_persisted(events);
        return Ok((json!({"project":project}),"updated project settings".into()));
    }
    let id = payload["blob"].as_str().unwrap();
    // Both halves are validated before either is written: `validate_update` above
    // checked every listed field, including the role length and the tag shape
    // that `agent_set_team` also enforces. A failure in the second step is
    // therefore a storage error, not a validation that could have been caught.
    let mut fields = payload.clone();
    for key in ["action","targetName","blob","role","tags"] { fields.as_object_mut().unwrap().remove(key); }
    fields["agentId"] = json!(id);
    // Use the owner's normal catalog normalization and validation. Boxing the
    // RPC edge avoids the proposal -> dispatch -> proposal async type cycle.
    Box::pin(crate::dispatch(st,"agent.update",fields)).await?;
    let mut team_fields = json!({});
    for key in ["role","tags"] { if let Some(value) = payload.get(key) { team_fields[key] = value.clone(); } }
    if !team_fields.as_object().unwrap().is_empty() {
        let (_,events) = st.db.agent_set_team(id,&team_fields).map_err(agent_error)?;
        st.broadcast_persisted(events);
    }
    if payload["approvalMode"].as_str().is_some() { sync_bot_permission(st,id).await; }
    Ok((json!({"agent":st.db.agent_get(id).map_err(agent_error)?}),"updated bot settings".into()))
}

/// Permissions belong to the bot, not to a conversation (FIX39 item 16). The
/// bot's `approvalMode` is the single source of truth and is already written by
/// the caller. A conversation that pinned its own mode is released back to the
/// bot so it follows every later change; a conversation with no lock is never
/// given one (that would freeze today's model and effort and ignore the bot).
/// Editing the pins is best-effort: a failure on one chat does not undo the
/// approved bot change or fail the approval.
async fn sync_bot_permission(st: &AppState, agent_id: &str) {
    let rows = match st.db.session_list(false) { Ok(rows) => rows, Err(_) => return };
    for row in rows.iter().filter(|row| row["agentId"] == agent_id && row["link"]["kind"] != "automation") {
        let sid = row["id"].as_str().unwrap_or("");
        let Ok(detail) = st.db.session_detail(sid) else { continue };
        let Some(lock) = detail["modelLock"].as_object().filter(|lock| lock.contains_key("approvalMode")) else { continue };
        let mut lock = lock.clone();
        lock.remove("approvalMode");
        lock.remove("approvalModeSource");
        if let Ok(updated) = st.db.set_session_model_lock(sid, &Value::Object(lock)) {
            st.emit("session.changed", updated).await;
        }
    }
}

fn validate_task_target(st: &AppState, manager: &Value, payload: &Value) -> Result<(), String> {
    let target = crate::team::blob_named(st,payload["bot"].as_str().unwrap_or(""))?;
    if target["id"] == manager["id"] {
        return Err(crate::refusals::refuse(
            crate::refusals::Refusal::new("assign_task", "excluded_action", "proposals.rs (delegation target)", "Ask a teammate, or do the work yourself."),
            "You cannot delegate to yourself.",
        ));
    }
    let project = payload["project"].as_str().filter(|p| !p.is_empty()).map(|p| crate::team::project_named(st,p)).transpose()?;
    // Any bot may be asked to work in any project; its folder is visible on the
    // approval card.
    if let Some(project) = &project {
        if !project["path"].as_str().is_some_and(|path| !path.trim().is_empty() && Path::new(path).is_dir()) {
            return Err("That project has no usable folder. Ask the owner to choose its folder before assigning work.".into());
        }
    }
    if let Some(conversation) = payload["conversation"].as_str().filter(|c| !c.is_empty()) {
        let id = crate::team::continuable(st,conversation,manager["id"].as_str().unwrap_or(""),target["id"].as_str().unwrap_or(""),target["name"].as_str().unwrap_or("bot"))?;
        if let Some(project) = project {
            if crate::team::readable_conversation(st,&id)?["projectPath"] != project["path"] { return Err("That conversation uses a different folder. Start a new topic for this project.".into()); }
        }
    }
    Ok(())
}

pub async fn propose_open(st: &AppState, session_id: &str, args: &Value) -> Result<String,String> {
    let manager = manager_of_session(st,session_id)?;
    let map = args.as_object().ok_or("The open request must be an object.")?;
    reject_unknown(map,&["conversation"],"open conversation")?;
    let id = required_str(map,"conversation",80)?;
    let row = crate::team::readable_conversation(st,&id)?;
    let payload = json!({"action":"open","conversation":id,"title":row["title"]});
    let recorded = create_proposal(st,session_id,&manager,"task",payload,"Open a conversation".into(),None).await?;
    Ok(recorded.text())
}

pub async fn propose_start(st: &AppState, session_id: &str, args: &Value) -> Result<String,String> {
    let map = args.as_object().ok_or("The task must be an object.")?;
    required_str(map,"topic",60)?;
    if map.contains_key("conversation") { return Err("start_conversation starts a new topic; use message_blob to continue a conversation.".into()); }
    assign_task(st,session_id,args).await
}

#[cfg(test)]
mod full_access_proposal_tests {
    use super::*;
    use async_trait::async_trait;
    use retinue_agent_core::{
        AdapterError, AgentAdapter, AgentCapabilities, EventSender, NewSessionRequest,
        ProbeResult, PromptRequest, ResumeSessionRequest, RuntimeSpec, SessionHandle,
    };
    use std::sync::Arc;

    #[derive(Default)]
    struct ProposalTestAdapter;

    #[async_trait]
    impl AgentAdapter for ProposalTestAdapter {
        async fn probe(&self, _runtime: &RuntimeSpec) -> Result<ProbeResult, AdapterError> {
            Err(AdapterError::Unsupported("unused in test".into()))
        }
        async fn new_session(&self, _runtime: &RuntimeSpec, req: NewSessionRequest, _events: EventSender) -> Result<SessionHandle, AdapterError> {
            Ok(SessionHandle { session_id: req.session_id, provider_session_id: "p-1".into(), capabilities: AgentCapabilities::default() })
        }
        async fn resume_session(&self, _runtime: &RuntimeSpec, req: ResumeSessionRequest, _events: EventSender) -> Result<SessionHandle, AdapterError> {
            Ok(SessionHandle { session_id: req.session_id, provider_session_id: req.provider_session_id, capabilities: AgentCapabilities::default() })
        }
        async fn prompt(&self, _handle: &SessionHandle, _req: PromptRequest) -> Result<(), AdapterError> { Ok(()) }
        async fn cancel(&self, _handle: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
        async fn reply_permission(&self, _provider_request_id: &str, _choice: &str) -> Result<(), AdapterError> { Ok(()) }
        async fn close_session(&self, _handle: &SessionHandle) -> Result<(), AdapterError> { Ok(()) }
    }

    async fn setup_ceo() -> (AppState, String) {
        let (mut st, _rx) = crate::phase2a_tests::state();
        let runtime_id = "rt-full-access-test";
        st.db.upsert_runtime(&json!({"id":runtime_id,"provider":"codex","status":"online"})).unwrap();
        *st.runtimes.write().await = vec![json!({"id":runtime_id,"provider":"codex","status":"online","executablePath":"unused-test-runtime","launchArgs":[]})];
        st.adapters = Arc::new(crate::Adapters {
            acp: Arc::new(retinue_adapter_acp::AcpAdapter::default()),
            codex: Arc::new(ProposalTestAdapter),
            claude: Arc::new(retinue_adapter_claude::ClaudeAdapter::default()),
        });
        let boss = crate::dispatch(&st, "manager.ensure", json!({"name":"Boss","runtimeId":runtime_id})).await.unwrap()["manager"].clone();
        let boss_id = boss["id"].as_str().unwrap().to_owned();
        let worker = st.db.agent_create(&json!({"name":"Worker","runtimeId":runtime_id})).unwrap().0;
        let worker_id = worker["id"].as_str().unwrap().to_owned();
        st.db.create_session_for_agent("boss-main", runtime_id, "codex", ".", "Boss", Some(&boss_id)).unwrap();
        st.db.update_session_state("boss-main", "idle").unwrap();
        st.db.create_session_for_agent("worker-main", runtime_id, "codex", ".", "Worker", Some(&worker_id)).unwrap();
        st.db.update_session_state("worker-main", "idle").unwrap();
        (st, boss_id)
    }

    #[tokio::test]
    async fn proposal_full_access_follows_conversation_mode_and_respects_unattended_tasks() {
        let (st, boss_id) = setup_ceo().await;
        let args = json!({"bot":"Worker","brief":"Check the build","doneGoal":"Done","reportBack":"Output"});

        // 1. CEO bot defaults to `auto`, but pinning the CEO conversation to `bypass` auto-applies.
        st.db.set_session_model_lock("boss-main", &json!({"model":null,"thinking":null,"approvalMode":"bypass"})).unwrap();
        let applied = assign_task(&st, "boss-main", &args).await.unwrap();
        assert!(applied.contains("Done (Full access):"), "conversation bypass should auto-apply: {applied}");
        assert!(st.db.proposals_pending().unwrap().is_empty(), "conversation bypass leaves no pending card");

        // 2. CEO bot in `bypass` with conversation pinned to `ask` must still raise a card.
        st.db.agent_update(&boss_id, &json!({"approvalMode":"bypass"})).unwrap();
        st.db.set_session_model_lock("boss-main", &json!({"model":null,"thinking":null,"approvalMode":"ask"})).unwrap();
        let waiting = assign_task(&st, "boss-main", &args).await.unwrap();
        assert!(waiting.contains("Waiting for the user's approval"), "conversation ask pin must raise a card: {waiting}");
        assert_eq!(st.db.proposals_pending().unwrap().len(), 1);

        // 3. CEO bot in `bypass` on an unattended scheduled board task must never auto-apply.
        st.db.create_session_for_agent("boss-unattended-task", "rt-full-access-test", "codex", ".", "Scheduled task", Some(&boss_id)).unwrap();
        st.db.update_session_state("boss-unattended-task", "idle").unwrap();
        st.db.set_session_link("boss-unattended-task", &json!({"kind":"task","taskId":"t-1","unattended":true})).unwrap();
        let unattended_session = st.db.session_detail("boss-unattended-task").unwrap();
        assert!(!full_access_applies(&st, &unattended_session, "task"), "unattended scheduled task must never get Full access");
        let task_waiting = assign_task(&st, "boss-unattended-task", &args).await.unwrap();
        assert!(task_waiting.contains("Waiting for the user's approval"), "unattended board task must raise a card: {task_waiting}");
        assert_eq!(st.db.proposals_pending().unwrap().len(), 2);

        // 4. Merge cards stay cards even under conversation bypass.
        let bypass_session = st.db.session_detail("boss-main").unwrap();
        assert!(!full_access_applies(&st, &bypass_session, "merge"));
    }
}
