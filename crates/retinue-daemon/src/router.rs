//! The RPC router: `dispatch()` maps every daemon method to its handler.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

/// FIX36 D1: the default description of the built-in CEO.
pub(crate) const MANAGER_DESCRIPTION: &str = "Runs your team: knows every project and employee, staffs each project and asks before it acts.";
/// FIX36 D1: the CEO's default persona (well under the 1200-character limit).
/// Phase 9 (8 November 2026): the Manager is the CEO, and it hires employees
/// into projects from the preset catalogue.
pub(crate) const MANAGER_INSTRUCTIONS: &str = "You are the CEO. Your team works in projects, and you know every project and every employee. Plan the work, and make consequential changes as proposal cards the owner approves: projects, bots, hires, task assignments and edits to your playbook. When a project starts, or the owner asks you to staff one, interview them briefly first: the goal, the stack, what done looks like, and what matters most. Then call list_presets and propose_hires with the smallest team that fits, two to six people, each with a one-line reason. Reuse an employee already hired instead of hiring again. Use propose_bot only for a need no preset covers, and say why. Delegate with message_blob and a self-contained brief. Keep answers short and concrete: what you know, what you plan, what you need. Never guess about the owner's projects or conversations: call list_projects, list_blobs and list_conversations first, then act. If a request is vague, ask one clarifying question instead of inventing scope.";

/// The CEO instruction defaults of earlier releases (from `git log -p -S
/// MANAGER_INSTRUCTIONS`). At start a CEO whose stored instructions are still
/// exactly one of these gets the current default; text the owner edited is
/// never touched.
pub(crate) const EARLIER_MANAGER_INSTRUCTIONS: &[&str] = &[
    "You are the CEO. Your team works in projects. You know every project and every employee on the team, you plan the work, and you ask before you act. When a project starts, or the owner asks you to staff one, interview them briefly first: the goal, the stack, what done looks like, and what matters most. Then call list_presets and propose_hires with the smallest team that fits, two to six people, each with a one-line reason. Reuse an employee already hired instead of hiring again. Use propose_bot only for a need no preset covers, and say why. Never hire anyone without a proposal the owner approves. Ask before any other consequential action: creating a project, creating a bot, assigning a task, or changing your own playbook. Delegate with message_blob by writing a self-contained brief. Keep answers short and concrete: what you know, what you plan, what you need. Never guess about the owner's projects: call list_projects and list_blobs first, then act. If a request is vague, ask one clarifying question instead of inventing scope.",
];

/// Replaces a CEO's stored instructions with `MANAGER_INSTRUCTIONS` when they
/// are still exactly an earlier default. Returns true when it changed the CEO.
/// Called once at start (see `run` in `main.rs`); a second start changes nothing.
pub(crate) fn upgrade_ceo_instructions(st: &AppState) -> bool {
    let Ok(Some(manager)) = st.db.manager_agent() else { return false };
    let Some(stored) = manager["instructions"].as_str() else { return false };
    if stored == MANAGER_INSTRUCTIONS || !EARLIER_MANAGER_INSTRUCTIONS.contains(&stored) { return false; }
    let Some(id) = manager["id"].as_str() else { return false };
    match st.db.agent_update(id, &json!({"instructions": MANAGER_INSTRUCTIONS})) {
        Ok((_updated, events)) => { st.broadcast_persisted(events); true }
        Err(_) => false,
    }
}

/// Where an RPC call originated. Desktop is the default for direct local calls;
/// Remote, Retinue Web, a chat channel and External MCP enter through
/// `dispatch_as` so approvals that belong to the desktop stay fenced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DispatchOrigin {
    Desktop,
    Remote,
    Web,
    /// A button the one paired sender pressed in Telegram (`channels.rs`). It answers
    /// what `chat_may_answer` lists, a connected service's card included (owner,
    /// 26 December 2026); that card stays closed to a paired device and an outside agent.
    Chat,
    ExternalMcp,
}

impl DispatchOrigin {
    /// Whether this origin may answer a card of `kind` through `permission.reply`.
    fn may_answer(self, kind: Option<&str>) -> bool {
        match self {
            DispatchOrigin::Desktop => true,
            DispatchOrigin::Chat => channels::chat_may_answer(kind),
            _ => !matches!(kind, Some("owner_computer" | "connector")),
        }
    }
}

tokio::task_local! {
    static DISPATCH_ORIGIN: DispatchOrigin;
}

pub(crate) async fn dispatch_as(
    origin: DispatchOrigin,
    st: &AppState,
    method: &str,
    p: Value,
) -> Result<Value, DispatchError> {
    DISPATCH_ORIGIN.scope(origin, dispatch(st, method, p)).await
}

pub(crate) fn current_dispatch_origin() -> DispatchOrigin {
    DISPATCH_ORIGIN.try_with(|origin| *origin).unwrap_or(DispatchOrigin::Desktop)
}

/// Who made a call, for rules that depend on the caller rather than the origin
/// (task custody, 14 December 2026, `employee-ades.md` idea 10).
///
/// The window, Retinue Web and the owner's paired devices are the owner. An
/// in-app bot is `Agent` with the session's bot; an outside MCP client is
/// `OutsideAgent` with the name it gave at `ext.hello` ("MCP" when it gave
/// none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DispatchCaller {
    Owner,
    Agent { agent_id: String, manager: bool },
    OutsideAgent { client: String },
}

impl DispatchCaller {
    /// The identity tasks store as `assignedBy`: `owner`, `agent:<id>` or
    /// `external:<client>`.
    pub(crate) fn key(&self) -> String {
        match self {
            DispatchCaller::Owner => "owner".to_owned(),
            DispatchCaller::Agent { agent_id, .. } => format!("agent:{agent_id}"),
            DispatchCaller::OutsideAgent { client } => format!("external:{client}"),
        }
    }
}

tokio::task_local! {
    static DISPATCH_CALLER: DispatchCaller;
}

/// Runs one call under a caller. Every entry point that can reach a
/// caller-sensitive handler sets it; a bare `dispatch` is the owner's.
pub(crate) async fn with_caller<T, F: std::future::Future<Output = T>>(caller: DispatchCaller, future: F) -> T {
    DISPATCH_CALLER.scope(caller, future).await
}

pub(crate) fn current_caller() -> DispatchCaller {
    DISPATCH_CALLER.try_with(|caller| caller.clone()).unwrap_or_else(|_| match current_dispatch_origin() {
        DispatchOrigin::Desktop | DispatchOrigin::Remote | DispatchOrigin::Web | DispatchOrigin::Chat => DispatchCaller::Owner,
        DispatchOrigin::ExternalMcp => DispatchCaller::OutsideAgent { client: String::new() },
    })
}

/// The state after one card is answered: back to work, unless the turn still waits for
/// another. Called working while it waited, a conversation was stopped as silent with
/// the second card on the screen (24 December 2026).
fn work_or_wait_on(st: &AppState, session_id: &str) {
    let waits = st.db.turn_awaits_permission(session_id).unwrap_or(false);
    let _ = st.db.update_session_state(session_id, if waits { "waiting_permission" } else { "working" });
}

/// A card the owner answered whose provider request is gone: it is marked
/// expired, announced as resolved so every window clears it, and a conversation
/// left showing "waiting for you" with no live turn and no other card goes back
/// to idle. The reply succeeds with `expired: true` rather than an error toast.
async fn expire_unanswerable_card(st: &AppState, id: &str, session_id: &str) -> Value {
    let _ = st.db.expire_permission(id);
    st.emit("permission.resolved", json!({"permissionId":id,"sessionId":session_id,"choice":"expired","status":"expired","reason":"request_gone"})).await;
    let turn_live = st.active_turns.lock().await.contains_key(session_id);
    let waiting = st.db.session_state(session_id).ok().flatten().as_deref() == Some("waiting_permission");
    let others = st.db.permissions_pending(session_id).map(|cards| !cards.is_empty()).unwrap_or(true);
    if waiting && !turn_live && !others {
        let _ = st.db.update_session_state(session_id, "idle");
        if let Ok(summary) = st.db.session_event_summary(session_id) { st.emit("session.changed", summary).await; }
    }
    crate::tasks::permission_resolved(st, session_id).await;
    json!({"resolved":false,"expired":true})
}

fn desktop_only_permission_error(origin: DispatchOrigin, kind: &str) -> DispatchError {
    let code = match origin {
        DispatchOrigin::Web => "forbidden_web",
        DispatchOrigin::Remote => "forbidden_remote",
        DispatchOrigin::ExternalMcp | DispatchOrigin::Chat | DispatchOrigin::Desktop => "forbidden",
    };
    let message = match kind {
        "owner_computer" => "Control of your computer can only be approved in the desktop app, where its stop pill exists.",
        "connector" => "Connector approvals can only be answered in the desktop app, or in Telegram if you connected it.",
        _ => "This approval can only be answered in the desktop app.",
    };
    let mut error = derr(code, message, StatusCode::FORBIDDEN);
    error.1.refusal = Some(crate::refusals::Refusal::new(
        "permission.reply",
        "needs_owner_approval",
        "router.rs (desktop-only approvals)",
        "Ask the owner to answer this card in the desktop app.",
    ).value());
    error
}

pub(crate) async fn dispatch(st: &AppState, method: &str, p: Value) -> Result<Value, DispatchError> {
    // 12 December 2026: every RPC the daemon really dispatches is a product
    // event, when the owner turned telemetry on. Only the method name, its
    // outcome code and the duration are kept; the params are not touched.
    let started = std::time::Instant::now();
    let session_id = p["sessionId"].as_str().map(str::to_owned);
    let result = dispatch_inner(st, method, p).await;
    crate::telemetry::record_rpc(st, method, &result, started.elapsed(), session_id.as_deref());
    result
}

async fn dispatch_inner(st: &AppState, method: &str, p: Value) -> Result<Value, DispatchError> {
    match method {
        "project.list" | "project.create" | "project.update" | "project.delete" | "agent.team.update" | "agent.conversation" | "agent.conversation.create" | "agent.conversations" | "agent.projects" | "preset.list" | "project.members" | "project.hire" | "project.release" => team::team_rpc(st, method, &p).await,
        "outside.status" | "outside.preview" | "outside.enable" | "outside.disable" | "outside.sessions" => outside::rpc(st, method, &p).await,
        "external.status" | "external.enable" | "external.disable" | "external.setTier" | "external.setFullAccess" | "external.rotate" | "external.usage"
        | "external.activity" | "external.setPaused"
        | "external.clients.list" | "external.clients.connect" | "external.clients.disconnect" => external::rpc(st, method, &p).await,
        // Issue #15: the outbound task-list webhook. `never` remote; its address,
        // token and switch are the owner's at this computer.
        "external.webhook.status" | "external.webhook.set" | "external.webhook.clear" => external::rpc(st, method, &p).await,
        // 12 December 2026: opt-in telemetry. All `never` remote; the switch,
        // queue and install id are the owner's at this computer.
        "telemetry.status" | "telemetry.events" | "telemetry.setEnabled" | "telemetry.clear" | "telemetry.resetInstallId" | "telemetry.screen" => crate::telemetry::rpc(st, method, &p).await,
        "automation.create" | "automation.list" | "automation.get" | "automation.update" | "automation.pause" | "automation.resume" | "automation.delete" | "automation.run_now" | "automation.runs" | "automation.preview" => automations::rpc(st, method, &p).await,
        "task.create" | "task.list" | "task.get" | "task.update" | "task.dispatch" | "task.unassign" | "task.reorder" | "task.cancel" | "task.stop" | "task.review" | "task.runs" | "task.image" | "task.checkBack" => tasks::rpc(st, method, &p).await,
        "delegation.list" | "delegation.cancel" | "delegation.cancelGroup" => delegations::rpc(st, method, &p).await,
        // 28 November 2026 (orchestration): the Lanes menu and the answer a
        // conversation remembers. Desktop only; both are `never` in tiers.json.
        "orchestrator.lanes.get" | "orchestrator.lanes.set" | "session.orchestrator.assignments.set" => orchestrator::rpc(st, method, &p).await,
        "memory.list" | "memory.get" | "memory.create" | "memory.update" | "memory.approve" | "memory.delete" | "memory.restore" => memory::rpc(st, method, &p).await,
        // Section D: connectors. Desktop only, `never` remote.
        "connector.list" | "connector.add" | "connector.update" | "connector.remove" | "connector.test" | "connector.tools" | "connector.tool.rule" => connectors::rpc(st, method, &p).await,
        // Section D, wave 3: the browser sign-in for an OAuth connector. The
        // consent page is a credential grant, so it is desktop only too.
        "connector.oauth.start" | "connector.oauth.status" | "connector.oauth.cancel" => connectors_oauth::rpc(st, method, &p).await,
        "skills.list" | "skills.get" | "skills.forAgent" | "skills.scan" | "skills.import" | "skills.delete" | "skills.toggle" | "skills.learned.list" | "skills.learned.approve" | "skills.learned.edit" | "skills.learned.forget" => skills::rpc(st, method, &p).await,
        "backup.export" | "backup.preview" | "backup.import" => backup::rpc(st, method, &p).await,
        "diagnostics.preview" | "diagnostics.export" | "diagnostics.issueDraft" | "diagnostics.issuePost" => diagnostics::rpc(st, method, &p).await,
        "fanout.start" | "fanout.get" | "fanout.list" | "fanout.pick" | "fanout.delete" => fanout::rpc(st, method, &p).await,
        // 14 December 2026: groups of employees. A phone may read and send a plain
        // message; every management call is `never` in tiers.json.
        "group.create" | "group.list" | "group.get" | "group.messages" | "group.send" | "group.reaction.set" | "group.members.add" | "group.members.remove" | "group.setLead" | "group.rename" | "group.archive" => groups::rpc(st, method, &p).await,
        "stash.add" | "stash.list" | "stash.update" | "stash.image" | "stash.restore" | "stash.delete" => stash::rpc(st, method, &p).await,
        "project.scaffold" | "project.scaffold.status" | "project.scaffold.login" => scaffold::rpc(st, method, &p).await,
        // Phase 8: a conversation's or a bot's sub-bots, status read from the ledger.
        "subbot.list" => subbots::rpc(st, method, &p).await,
        "automation.webhook.enable" | "automation.webhook.rotate" | "automation.webhook.update" | "automation.webhook.disable" => webhooks::rpc(st, method, &p).await,
        "secret.list" | "secret.set" | "secret.delete" | "secret.request.list" | "secret.request.answer" | "secret.request.decline" => secrets::rpc(st, method, &p).await,
        "channel.list" | "channel.telegram.connect" | "channel.whatsappWeb.start" | "channel.whatsappCloud.connect" | "channel.pairing.answer" | "channel.update" | "channel.disconnect" | "channel.test" => channels::rpc(st, method, &p).await,
        // The vault (16 November 2026): values in Credential Manager, one use per
        // owner-approved card. Desktop only; every method is `never` remotely.
        "vault.list" | "vault.create" | "vault.update" | "vault.delete" | "vault.reveal" | "vault.totp" | "vault.activity" | "vault.use.list" | "vault.use.answer" => vault::rpc(st, method, &p).await,
        // The linked VPS computer (Harbor): desktop only, never remote, and no
        // employee tool reaches these (they go through `mcp.computer.*`).
        // The status also carries the browser's readiness, added by the browser
        // module; everything else there is the computer's own answer.
        "computer.status" => {
            let mut status = computer::rpc(st, method, &p).await?;
            browser::add_status(st, &mut status).await;
            Ok(status)
        }
        // The browser employees get on that computer: desktop only, and its one
        // read is `browser.status` (the tools go through `mcp.browser.*`).
        "browser.status" => browser::rpc(st, method, &p).await,
        "computer.link" | "computer.unlink" | "computer.setEnabled" | "computer.action" | "computer.routines" | "computer.routine.run" | "computer.logs" | "computer.view" => computer::rpc(st, method, &p).await,
        // Phase 10: conversations from other coding agents. Desktop only: it reads
        // the owner's own files under `~/.claude`, `~/.codex` and OpenCode's store.
        "import.scan" | "import.preview" | "import.projects" | "import.apply" | "import.distribute" | "import.assign" | "import.continue" => import::rpc(st, method, &p).await,
        // Phase C: Stop, from the conversation's bar or the companion pill, and
        // nothing else. Desktop only and never remote, as the computer methods are.
        "owner_computer.stop" => owner_computer::rpc(st, method, &p).await,
        "project.findByIdentity" => repo_identity::find_by_identity(st, &p),
        "project.sharedSettings.get" | "project.sharedSettings.trust" | "project.sharedSettings.untrust" | "project.sharedSettings.write" => shared_settings::rpc(st, method, &p),
        "worktree.abandoned" | "worktree.sizes" | "worktree.removeAbandoned" => worktree_cleanup::rpc(st, method, &p).await,
        // Wave 2: what a bot can reach, in plain words, for a conversation or a
        // bot. Desktop only, because the answer names the owner's own folder.
        "reach.statement" => reach::rpc(st, &p).await,
        "project.clone" | "project.clone.cancel" | "project.clone.list" | "project.clone.status" | "project.discover" => project_clone::rpc(st, method, &p).await,
        "project.browse" | "project.createFromFolder" => project_share::rpc(st, method, &p).await,
        "project.files.search" | "project.content.search" => project_search::rpc(st, method, &p).await,
        // Wave 3: three first tasks read from the project's own folder. Desktop
        // only, because the reply names the host path.
        "project.suggestions" => suggestions::rpc(st, &p).await,
        "project.icon.set" | "project.favicon" => project_icon::rpc(st, method, &p).await,
        "exec.snapshot.get" => {
            let id=p["snapshotId"].as_str().filter(|s|!s.is_empty()).ok_or_else(||derr("invalid_argument","snapshotId is required",StatusCode::BAD_REQUEST))?;
            st.db.exec_snapshot_get(id).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?.ok_or_else(||derr("not_found","execution snapshot not found",StatusCode::NOT_FOUND))
        }
        "exec.snapshot.list" => {
            let sid=p["sessionId"].as_str().filter(|s|!s.is_empty()).ok_or_else(||derr("invalid_argument","sessionId is required",StatusCode::BAD_REQUEST))?;
            let after=match p.get("after"){None|Some(Value::Null)=>None,Some(Value::String(s))=>Some(s.as_str()),_=>return Err(derr("invalid_argument","after must be a snapshot id",StatusCode::BAD_REQUEST))};
            let limit=match p.get("limit"){None=>50,Some(v)=>u32::try_from(v.as_u64().ok_or_else(||derr("invalid_argument","limit must be a positive integer",StatusCode::BAD_REQUEST))?).map_err(|_|derr("invalid_argument","limit is out of range",StatusCode::BAD_REQUEST))?};
            if limit==0||limit>200{return Err(derr("invalid_argument","limit must be between 1 and 200",StatusCode::BAD_REQUEST));}
            if st.db.session_detail(sid).is_err(){return Err(derr("not_found","session not found",StatusCode::NOT_FOUND));}
            if let Some(cursor)=after{let snapshot=st.db.exec_snapshot_get(cursor).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?;if !snapshot.is_some_and(|v|v["sessionId"]==sid){return Err(derr("invalid_argument","after must identify a snapshot in this session",StatusCode::BAD_REQUEST));}}
            let (snapshots,next)=st.db.exec_snapshot_list(sid,after,limit).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"snapshots":snapshots,"next":next}))
        }
        "exec.snapshot.latest" => {
            let sid=p["sessionId"].as_str().filter(|s|!s.is_empty()).ok_or_else(||derr("invalid_argument","sessionId is required",StatusCode::BAD_REQUEST))?;
            if st.db.session_detail(sid).is_err(){return Err(derr("not_found","session not found",StatusCode::NOT_FOUND));}
            st.db.exec_snapshot_latest(sid).map(|v|v.unwrap_or(Value::Null)).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))
        }
        "runtime.capabilities" => runtime_capabilities(st,&p).await,
        // 21 November 2026: installing and updating the coding-agent CLIs. Every
        // one of these is `never` remote (tiers.json): an install is a download
        // and an execution, and only the owner at this desktop, or a headless
        // host's own console, may start one.
        "runtime.install.plan" | "runtime.install" | "runtime.install.status" | "runtime.install.cancel" | "runtime.install.remove" => agent_install::rpc(st, method, &p).await,
        // 3 December 2026: which CLIs have a newer release, and one button that
        // installs every waiting update. The list is a plain read at `viewer`;
        // the check reaches the publishers and the install changes this host, so
        // both stay `never` (tiers.json).
        "runtime.updates.list" | "runtime.updates.check" | "runtime.updates.installAll" => agent_install::rpc(st, method, &p).await,
        "runtime.models" => runtime_models(st, &p).await,
        "agent.list" => {
            let include=match p.get("includeArchived"){None=>false,Some(v)=>v.as_bool().ok_or_else(||derr("invalid_argument","includeArchived must be a boolean",StatusCode::BAD_REQUEST))?};
            let runtime=match p.get("runtimeId"){None=>None,Some(v)=>Some(v.as_str().ok_or_else(||derr("invalid_argument","runtimeId must be a string",StatusCode::BAD_REQUEST))?)};
            let mut agents=st.db.agent_list(include,runtime).map_err(agent_error)?;
            // 3 December 2026: a stored bot on a removed coding agent keeps its
            // row and is listed as unavailable, with the plain reason.
            retired::annotate_agents(&st.db,&mut agents);
            Ok(json!({"agents":secrets::with_refs_all(st,json!(agents))}))
        }
        "agent.get" => { let id=p["agentId"].as_str().ok_or_else(||derr("invalid_argument","agentId is required",StatusCode::BAD_REQUEST))?; let mut agent=st.db.agent_get(id).map_err(agent_error)?; retired::annotate_agents(&st.db,std::slice::from_mut(&mut agent)); Ok(json!({"agent":secrets::with_refs(st,agent)})) }
        // 28 November 2026: Professional mode asks for one bot per coding agent.
        // The window may call this in either mode; the daemon never learns which
        // one (`default_bots.rs`).
        "agent.ensureDefaults" => default_bots::ensure(st).await,
        "permissions.policy.get" => { let default=st.db.default_approval_mode().map_err(agent_error)?;let agents=st.db.agent_list(false,None).map_err(agent_error)?;let per_agent=agents.iter().map(|a|json!({"agentId":a["id"],"mode":a["approvalMode"],"effectiveMode":a["effectiveApprovalMode"]})).collect::<Vec<_>>();Ok(json!({"defaultMode":default,"perAgent":per_agent})) }
        "manager.get" => st.db.manager_agent().map(|manager| json!({"manager": manager})).map_err(agent_error),
        "manager.profile.list" | "manager.profile.set" | "manager.profile.delete" | "manager.playbook.get" | "manager.playbook.history" | "manager.playbook.set" | "manager.playbook.revert" => knowledge::rpc(st, method, &p).await,
        "manager.troubleshoot" => troubleshoot::rpc(st, &p).await,
        // 14 December 2026: whether the CEO is a healthy troubleshooter for this
        // conversation, and the healthiest other coding agent. Read-only and
        // content-free (ids, provider/model names and codes).
        "troubleshoot.health" => troubleshoot::health_rpc(st, &p).await,
        "manager.ensure" => {
            if let Some(manager) = st.db.manager_agent().map_err(agent_error)? { return Ok(json!({"manager": manager, "created": false})); }
            let mut fields = if p.is_object() { p.clone() } else { json!({}) };
            if let Some(object) = fields.as_object_mut() { object.remove("agentId"); object.remove("systemRole"); object.remove("role"); }
            if !fields["name"].is_string() { fields["name"] = json!("CEO"); }
            if !fields["description"].is_string() { fields["description"] = json!(MANAGER_DESCRIPTION); }
            if !fields["instructions"].is_string() { fields["instructions"] = json!(MANAGER_INSTRUCTIONS); }
            // The owner's decision of 30 November 2026: a new CEO starts at Auto and
            // asks for its actions; Full access is the owner's own switch, never the
            // default. An explicit mode in the request still wins.
            if fields.get("approvalMode").is_none() { fields["approvalMode"] = json!("auto"); }
            fields["role"] = json!("CEO");
            fields["systemRole"] = json!("manager");
            let agent = agent_create_from_rpc(st, fields).await?;
            Ok(json!({"manager": agent, "created": true}))
        }
        "agent.create" => {
            // Environment references are the owner's: checked here, saved after the bot exists.
            let refs = secrets::parse_refs(&p["envRefs"])?;
            let mut fields = p.clone();
            if let Some(object) = fields.as_object_mut() { object.remove("envRefs"); }
            // A personality is `{id, prompt}`; an id alone takes the shipped prompt.
            if fields.get("personality").is_some() {
                let personality = presets::personality_value(&fields["personality"]).map_err(|message| derr("invalid_argument", &message, StatusCode::BAD_REQUEST))?;
                fields["personality"] = personality;
            }
            // Phase 9: a new bot's project is a team placement, not a column of
            // the create body (storage ignores it there), so it is written
            // through the one path that validates it.
            let project = fields.as_object_mut().and_then(|object| object.remove("projectId")).and_then(|value| value.as_str().filter(|id| !id.is_empty()).map(str::to_owned));
            let agent = agent_create_from_rpc(st, fields).await?;
            if !refs.is_empty() { if let Some(id) = agent["id"].as_str() { st.db.env_refs_set(id, &refs).map_err(agent_error)?; } }
            let mut agent = agent;
            if let (Some(project), Some(id)) = (project, agent["id"].as_str().map(str::to_owned)) {
                let (_placed, events) = st.db.agent_set_team(&id, &json!({"projectId": project})).map_err(agent_error)?;
                st.broadcast_persisted(events);
                team::auto_hire(st, &id, &project).await;
                agent = st.db.agent_get(&id).map_err(agent_error)?;
            }
            Ok(json!({"agent": secrets::with_refs(st, agent)}))
        }
        "agent.update" => {
            let id = p["agentId"].as_str().ok_or_else(|| derr("invalid_argument", "agentId is required", StatusCode::BAD_REQUEST))?;
            let existing = st.db.agent_get(id).map_err(agent_error)?;
            // FIX39 item 13: a locked bot refuses every settings change.
            if bot_is_locked(&existing) { return Err(locked_bot_error()); }
            let mut fields = p.clone();
            fields.as_object_mut().unwrap().remove("agentId");
            // The personality is kept apart from the catalog-checked fields and
            // written after them (`agent_set_personality`).
            let personality = match fields.as_object_mut().and_then(|object| object.remove("personality")) {
                Some(value) => Some(presets::personality_value(&value).map_err(|message| derr("invalid_argument", &message, StatusCode::BAD_REQUEST))?),
                None => None,
            };
            if let Some(photo) = stock_photo(&fields["look"]) {
                if stock_photo_taken(st, photo, Some(id)) { return Err(photo_taken_error()); }
            }
            let refs = match fields.get("envRefs") { None => None, Some(value) => Some(secrets::parse_refs(value)?) };
            fields.as_object_mut().unwrap().remove("envRefs");
            let runtime_id = fields["runtimeId"].as_str().unwrap_or(existing["runtimeId"].as_str().unwrap_or("")).to_owned();
            // A bot may keep the agent it already runs on, but a save cannot move
            // it onto one that is switched off (11 November 2026).
            if fields["runtimeId"].as_str().is_some_and(|id| Some(id) != existing["runtimeId"].as_str()) {
                provider_gate::refuse_off_runtime(st, &runtime_id).await?;
            }
            // Phase 5: the account must exist and belong to this bot's provider.
            if let Some(account) = fields["accountId"].as_str() {
                accounts::check_bot_account(st, Some(account), Some(&runtime_id)).await?;
            }
            let mut effective = existing.clone();
            if let (Some(dst), Some(src)) = (effective.as_object_mut(), fields.as_object()) { for (key, value) in src { dst.insert(key.clone(), value.clone()); } }
            // Everything the catalog has an opinion about: the runtime, the
            // model and its effort and speed. A save that touches none of them
            // (an icon, a colour, a name) must not start a provider probe: the
            // `Fresh` read can take seconds, and the icon editor felt like it
            // hung because of it (2026-11-01).
            let options_changed = ["runtimeId", "model", "thinking", "serviceTier"].iter().any(|key| fields.get(*key).is_some());
            if options_changed {
                if let Some(runtime) = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == runtime_id).cloned() {
                    // One cached read, then both normalise and validate against
                    // it. Before, the normaliser asked with no model hint and
                    // `validate_agent_catalog` with one; for Claude those are
                    // two cache keys, so one save could start two probes in a
                    // row (2026-11-01). A save with any catalog cached doesn't
                    // wait on a probe: the cache serves what it has and refreshes
                    // behind the save. Only with nothing cached at all does the
                    // validator below read a fresh one.
                    let workflows = runtime["provider"] == "claude" && st.db.settings().map(|settings| claude_workflows_enabled(&settings)).unwrap_or(true);
                    let known = catalog::get(st, &runtime, Some(workflows), effective["model"].as_str(), catalog::Mode::CachedOnly).await.ok().flatten().map(|served| served.value);
                    if let Some(catalog) = &known {
                        if let Some(normalized) = normalize_model_fields(catalog["provider"].as_str().unwrap_or(""), &effective, catalog) {
                            if let Some(target) = fields.as_object_mut() { for (key, value) in normalized.as_object().unwrap() { target.insert(key.clone(), value.clone()); } }
                            if let (Some(destination), Some(source)) = (effective.as_object_mut(), normalized.as_object()) { for (key, value) in source { destination.insert(key.clone(), value.clone()); } }
                        }
                    }
                    validate_agent_catalog_against(st, &runtime_id, &effective, known).await?;
                }
            }
            let (agent, events) = st.db.agent_update(id, &fields).map_err(agent_error)?;
            if let Some(refs) = &refs { st.db.env_refs_set(id, refs).map_err(agent_error)?; }
            st.broadcast_persisted(events);
            let mut agent = agent;
            if let Some(personality) = &personality {
                let (updated, personality_events) = st.db.agent_set_personality(id, personality).map_err(agent_error)?;
                st.broadcast_persisted(personality_events);
                agent = updated;
            }
            // Phase 9: a default project named here is a team placement, so it
            // goes through the path that validates it and hires the bot.
            if let Some(project) = p["projectId"].as_str().filter(|id| !id.is_empty()) {
                let (_placed, placement_events) = st.db.agent_set_team(id, &json!({"projectId": project})).map_err(agent_error)?;
                st.broadcast_persisted(placement_events);
                team::auto_hire(st, id, project).await;
                agent = st.db.agent_get(id).map_err(agent_error)?;
            }
            Ok(json!({"agent":secrets::with_refs(st, agent)}))
        }
        "agent.delete" => {
            let id=p["agentId"].as_str().ok_or_else(||derr("invalid_argument","agentId is required",StatusCode::BAD_REQUEST))?;
            let existing=st.db.agent_get(id).map_err(agent_error)?;
            if existing["systemRole"].as_str()==Some("manager") { return Err(derr("conflict","The CEO can't be removed; you can rename it or change its model",StatusCode::CONFLICT)); }
            if bot_is_locked(&existing) { return Err(locked_bot_error()); }
            let (agent,events)=st.db.agent_archive(id).map_err(agent_error)?;
            st.broadcast_persisted(events);
            // Phase 8: a deleted bot's sub-bots are stopped and archived with it.
            subbots::archive_for_agent(st, id).await;
            automations::pause_for_agent(st, id).await;
            Ok(json!({"agent":agent}))
        }
        "agent.purge" => {
            let id = p["agentId"].as_str().ok_or_else(|| derr("invalid_argument", "agentId is required", StatusCode::BAD_REQUEST))?;
            if p["confirm"] != true { return Err(derr("invalid_argument", "Confirm permanent deletion of the bot and its conversations.", StatusCode::BAD_REQUEST)); }
            let agent = st.db.agent_get(id).map_err(agent_error)?;
            if bot_is_locked(&agent) { return Err(locked_bot_error()); }
            if agent["systemRole"] == "manager" { return Err(derr("conflict", "The CEO can't be removed; you can rename it or change its model", StatusCode::CONFLICT)); }
            // Phase 8: a parent's sub-bots go with it (each is purged the same way, so a busy one blocks it).
            for child in st.db.subbot_agents(Some(id)).map_err(agent_error)? {
                if let Some(child_id) = child["id"].as_str() { Box::pin(dispatch(st, "agent.purge", json!({"agentId":child_id,"confirm":true}))).await?; }
            }
            let ids = st.db.agent_purge_sessions(id).map_err(agent_error)?;
            let mut guards = Vec::new();
            for sid in &ids { guards.push(gate_for_session(st, sid).await.lock_owned().await); }
            // Wave 3: the folders of this bot's learned skills, named before its
            // rows go with it.
            let learned = st.db.skills_learned_list(Some(id)).map(|rows| rows.iter().filter_map(|row| row["name"].as_str().map(str::to_owned)).collect::<Vec<_>>()).unwrap_or_default();
            let (deleted, events) = st.db.agent_purge(id).map_err(|error| match error {
                retinue_storage::StorageError::SessionActive => derr("conflict", "Stop all of this bot's conversations and side-conversations before deleting it.", StatusCode::CONFLICT),
                other => agent_error(other),
            })?;
            st.broadcast_persisted(events);
            for sid in &deleted {
                st.deleted_sessions.lock().await.insert(sid.clone());
                let active = st.sessions.lock().await.remove(sid);
                if let Some(active) = active { let _ = active.adapter.close_session(&active.handle).await; }
                if let Some(turn) = st.active_turns.lock().await.remove(sid) { st.denied_turns.lock().await.remove(&turn); }
                st.warm_lru.lock().await.retain(|warmed| warmed != sid);
                st.team.forget(sid); st.queue.forget(sid); st.memory.forget(sid); st.knowledge.forget(sid); st.skills.forget(sid);
                st.emit("session.deleted", json!({"sessionId":sid})).await;
            }
            drop(guards);
            skills::forget_folders(st, &learned);
            Ok(json!({"deleted":true,"sessionIds":deleted}))
        }
        "agent.reorder" => { let rt=p["runtimeId"].as_str().ok_or_else(||derr("invalid_argument","runtimeId is required",StatusCode::BAD_REQUEST))?;let ids=p["agentIds"].as_array().filter(|a|a.iter().all(Value::is_string)).ok_or_else(||derr("invalid_argument","agentIds must be an array of strings",StatusCode::BAD_REQUEST))?.iter().map(|v|v.as_str().unwrap().to_owned()).collect::<Vec<_>>();let (agents,events)=st.db.agent_reorder(rt,&ids).map_err(agent_error)?;st.broadcast_persisted(events);Ok(json!({"agents":agents})) }
        // Wave 13: `lazy: true` (the desktop window) sends older idle
        // conversations as `partial` summaries; everything else stays full.
        "app.snapshot" => {
            let mut snapshot = st.db.snapshot_with((p["lazy"] == true).then_some(LAZY_SNAPSHOT_KEEP)).map_err(|e| {
                derr(
                    "internal",
                    &e.to_string(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                )
            })?;
            // The stored usage readings ride with the first snapshot, so the
            // sidebar has them before the first poll of a new start answers.
            if let Some(object) = snapshot.as_object_mut() {
                object.insert("quotas".into(), json!(st.db.quota_snapshots().unwrap_or_default()));
            }
            // A stored bot on a removed coding agent is listed as unavailable
            // (3 December 2026), never deleted or moved.
            if let Some(agents) = snapshot["agents"].as_array_mut() { retired::annotate_agents(&st.db, agents); }
            // 14 December 2026: the snapshot is the window's main load, so the
            // worktree project rule and the Settled rule apply here too.
            if let Some(sessions) = snapshot["sessions"].as_array_mut() {
                worktree_projects::apply_to_list(st, sessions).await;
                let now = Utc::now();
                for session in sessions { settled::apply(session, now); }
            }
            Ok(snapshot)
        }
        "hook.event" => {
            let event = &p["event"];
            let name = event["hook_event_name"].as_str().unwrap_or("unknown");
            let payload = json!({
                "hookEvent": name,
                "sessionId": event["session_id"],
                "toolName": event["tool_name"],
            });
            st.emit("hook.observed", payload).await;
            Ok(json!({"received":true,"failOpen":true}))
        }
        "events.replay" => {
            let after = p["afterSequence"].as_u64().unwrap_or(0);
            let mut ev = st.db.replay_events(after, 1000).map_err(|e| {
                derr(
                    "internal",
                    &e.to_string(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                )
            })?;
            ev.iter_mut().for_each(filter_replayed_runtime_roster);
            Ok(
                json!({"replayAvailable":!ev.first().is_some_and(|e|e["replayAvailable"]==false),"events":ev}),
            )
        }
        "daemon.health" => Ok(
            json!({"state":"ready","version":env!("CARGO_PKG_VERSION"),"uptimeSeconds":st.started.elapsed().as_secs(),"heartbeatAt":Utc::now().to_rfc3339()}),
        ),
        "daemon.shutdown" => {
            experiments::finish_pending_deletes(st).await;
            st.external.close();
            st.stopping.notify_waiters();
            Ok(json!({"stopping":true}))
        }
        "runtime.list" => Ok(json!({"runtimes":*st.runtimes.read().await})),
        // 11 November 2026: every provider Retinue knows, installed or not, with
        // whether it is main, whether it is on, and whether it was found here.
        "provider.list" => Ok(provider_gate::list(st).await),
        "runtime.refresh" => {
            // An explicit "Scan again" sends `force: true` (21 November 2026):
            // it ignores the cached version and protocol answers and probes
            // every installed CLI. The launch checks send `{}`, so a relaunch
            // reuses them.
            let force = p["force"].as_bool().unwrap_or(false);
            // A CLI installed while Retinue ran is in the user's PATH only now,
            // so the path is read again before discovery resolves anything
            // (T3 Code #28714, 14 December 2026).
            refresh_user_path();
            st.catalog.invalidate_all();
            if force { *st.discovery.lock().await = None; }
            let values = refresh_runtime_discovery(st, discover_enabled_with(st, force)).await.map_err(|_| derr("internal", "Could not save the coding agent scan.", StatusCode::INTERNAL_SERVER_ERROR))?;
            // Warm only what this launch's conversations use; the rest waits for
            // the window to open one or for the idle pass after its first
            // requests (21 November 2026, performance item 7).
            let prewarm = st.clone();
            tokio::spawn(async move { catalog::prewarm_wanted(&prewarm).await; });
            Ok(json!({"runtimes":values,"forced":force}))
        }
        "runtime.auth.clear" => {
            let runtime_id = p["runtimeId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "runtimeId is required", StatusCode::BAD_REQUEST))?;
            let values = runtime_auth_clear(st, runtime_id, discover_enabled(st)).await?;
            Ok(json!({"runtimes":values}))
        }
        "quota.list" => st.db.quota_snapshots().map(|quotas| json!({"quotas":quotas})).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR)),
        "quota.refresh" => {
            let state = st.clone();
            tokio::spawn(async move { poll_provider_quotas(&state).await; });
            Ok(json!({"accepted":true}))
        }
        // 11 December 2026: spending a reset credit is a write on the owner's
        // account. The RPC returns a card; only the owner's answer spends.
        "quota.consumeResetCredit" => crate::quota_reset::dispatch(st, &p).await,
        "message.reaction.toggle" => {
            let session_id = p["sessionId"].as_str().filter(|value| !value.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
            let message_id = p["messageId"].as_str().filter(|value| !value.is_empty() && value.len() <= 128).ok_or_else(|| derr("invalid_argument", "messageId is invalid", StatusCode::BAD_REQUEST))?;
            let emoji = p["emoji"].as_str().ok_or_else(|| derr("invalid_argument", "emoji is required", StatusCode::BAD_REQUEST))?;
            let session = st.db.session_detail(session_id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
            if session["archived"] == true { return Err(derr("not_found", "Conversation is archived.", StatusCode::NOT_FOUND)); }
            if is_read_only_side(&session["link"]) { return Err(derr("read_only", "Side conversations are read-only here. Open the main conversation to react.", StatusCode::FORBIDDEN)); }
            let event = st.db.toggle_message_reaction(session_id, message_id, emoji).map_err(|error| match error {
                retinue_storage::StorageError::AgentNotFound => derr("not_found", "Message not found in this conversation.", StatusCode::NOT_FOUND),
                retinue_storage::StorageError::InvalidAgent => derr("invalid_argument", "Reaction or message role is unsupported.", StatusCode::BAD_REQUEST),
                _ => derr("internal", "Could not save this reaction.", StatusCode::INTERNAL_SERVER_ERROR),
            })?;
            st.broadcast_persisted(vec![event.clone()]);
            Ok(json!({"reactions":event["payload"]["reactions"],"selected":event["payload"]["selected"]}))
        }
        "message.image" => message_image(st, &p),
        "media.preview" => media::preview(st, &p).await,
        "media.reveal" => media::reveal(st, &p).await,
        "search.messages" => {
            let query = p["query"].as_str().filter(|q| q.chars().count() <= 200).ok_or_else(|| derr("invalid_argument", "query must be at most 200 characters", StatusCode::BAD_REQUEST))?;
            // Wave 2 (nod idea 7): the same search, narrowed to one conversation
            // or one project and to a date window. Every new parameter is
            // optional, so the existing search box is unchanged.
            let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty());
            let project_id = p["projectId"].as_str().filter(|id| !id.is_empty());
            if let Some(id) = session_id {
                let row = st.db.session_brief(id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
                if row["archived"] == true { return Err(derr("not_found", "Conversation is archived.", StatusCode::NOT_FOUND)); }
                if let Some(project) = project_id {
                    if row["projectId"].as_str() != Some(project) {
                        return Err(derr("invalid_argument", "That conversation is not in that project.", StatusCode::BAD_REQUEST));
                    }
                }
            }
            let date_bound = |key: &str| -> Result<Option<String>, DispatchError> {
                let Some(raw) = p[key].as_str().map(str::trim).filter(|raw| !raw.is_empty()) else { return Ok(None) };
                if chrono::DateTime::parse_from_rfc3339(raw).is_err() {
                    return Err(derr("invalid_argument", &format!("{key} must be an RFC 3339 date and time"), StatusCode::BAD_REQUEST));
                }
                Ok(Some(raw.to_owned()))
            };
            let (from, to) = (date_bound("from")?, date_bound("to")?);
            let limit = match p.get("limit") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_u64().filter(|n| (1..=50).contains(n)).ok_or_else(|| derr("invalid_argument", "limit must be between 1 and 50", StatusCode::BAD_REQUEST))? as usize),
            };
            let page = st.db.search_messages_scoped(query, retinue_storage::MessageSearchScope {
                session_id,
                project_id,
                from: from.as_deref(),
                to: to.as_deref(),
                limit,
            }).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"results": page.results, "truncated": page.truncated}))
        }
        "agent.restore" => {
            let id = p["agentId"].as_str().ok_or_else(|| derr("invalid_argument", "agentId is required", StatusCode::BAD_REQUEST))?;
            // FIX39 item 13: restoring a locked bot is a settings change too.
            if st.db.agent_get(id).map(|agent| bot_is_locked(&agent)).unwrap_or(false) { return Err(locked_bot_error()); }
            let (agent, events) = st.db.agent_restore(id).map_err(agent_error)?;
            st.broadcast_persisted(events);
            Ok(json!({"agent":agent}))
        }
        "agent.lock.set" => {
            let id = p["agentId"].as_str().ok_or_else(|| derr("invalid_argument", "agentId is required", StatusCode::BAD_REQUEST))?;
            let locked = p["locked"].as_bool().ok_or_else(|| derr("invalid_argument", "locked must be a boolean", StatusCode::BAD_REQUEST))?;
            // FIX39 item 13: locking and unlocking is the one write a locked bot
            // still accepts, and the Manager can never be locked.
            let (agent, events) = st.db.agent_set_locked(id, locked).map_err(agent_error)?;
            st.broadcast_persisted(events);
            Ok(json!({"agent": agent}))
        }
        "file.revert" => {
            let id = p["sessionId"].as_str().unwrap_or("");
            let change_id = p["fileChangeId"].as_str().unwrap_or("");
            let gate = gate_for_session(st, id).await;
            let _guard = gate.lock().await;
            let row = st.db.session_detail(id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
            if matches!(row["state"].as_str(), Some("starting" | "working" | "cancelling" | "waiting_permission")) { return Err(derr("conflict", "Wait for the turn to finish before reverting changes.", StatusCode::CONFLICT)); }
            let file = row["files"].as_array().and_then(|files| files.iter().find(|f| f["id"] == change_id)).ok_or_else(|| derr("not_found", "File change not found in this conversation.", StatusCode::NOT_FOUND))?;
            if file["detail"]["reverted"] == true { return Err(derr("conflict", "This turn's change was already reverted.", StatusCode::CONFLICT)); }
            let project = PathBuf::from(row["projectPath"].as_str().unwrap_or(""));
            let path = file["path"].as_str().unwrap_or("").to_owned();
            let detail = file["detail"].clone();
            tokio::task::spawn_blocking(move || experiments::reverse_file(&project, &path, &detail)).await.map_err(|_| derr("internal", "Could not check this change.", StatusCode::INTERNAL_SERVER_ERROR))?.map_err(|message| derr("conflict", &message, StatusCode::CONFLICT))?;
            st.db.mark_file_reverted(id, change_id).map_err(|_| derr("internal", "The file was reverted, but its review status could not be saved. Inspect the file before trying again.", StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"reverted":true}))
        }
        "session.checkpoints" => checkpoints::session_checkpoints(st, &p).await,
        "session.delete.schedule" | "session.delete.cancel" => {
            let id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
            let gate = gate_for_session(st, id).await;
            let _guard = gate.lock().await;
            let row = st.db.session_detail(id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
            if method == "session.delete.cancel" {
                let pending = st.db.pending_session_delete(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?.ok_or_else(|| derr("conflict", "The Undo period has ended.", StatusCode::CONFLICT))?;
                if pending["deadline"].as_i64().unwrap_or(0) <= Utc::now().timestamp_millis() { return Err(derr("conflict", "The Undo period has ended.", StatusCode::CONFLICT)); }
                st.db.clear_session_delete(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
                let session = st.db.session_archive(id, pending["archived"] == true).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
                st.emit("session.changed", session.clone()).await;
                return Ok(json!({"session":session,"cancelled":true}));
            }
            if !experiments::on(&st.db.settings().unwrap_or(Value::Null), "undo") { return Err(derr("conflict", "Undo is not enabled.", StatusCode::CONFLICT)); }
            if matches!(row["state"].as_str(), Some("starting" | "working" | "cancelling" | "waiting_permission")) { return Err(derr("conflict", "Cannot delete an active conversation.", StatusCode::CONFLICT)); }
            if let Some(pending) = st.db.pending_session_delete(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))? { return Ok(pending); }
            let deadline = Utc::now().timestamp_millis() + 8000;
            st.db.set_setting(&format!("internal.delete.{id}"), &json!({"deadline":deadline,"archived":row["archived"]})).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            // Wake the delete timer so it sleeps to this new deadline instead of
            // a sweep that wakes four times a second (reliability item 7).
            let _ = st.delete_armed.send(());
            let session = st.db.session_archive(id, true).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            st.emit("session.changed", session).await;
            Ok(json!({"deadline":deadline}))
        }
        "session.list" => {
            let include = match p.get("includeArchived") { None => false, Some(value) => value.as_bool().ok_or_else(|| derr("invalid_argument", "includeArchived must be a boolean", StatusCode::BAD_REQUEST))? };
            let mut sessions = st.db.session_list(include).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?;
            // 14 December 2026: a conversation in a worktree folder opens in
            // the project whose repository that folder checks out, and the
            // Settled section follows the daemon's rule rather than a window
            // clock. Neither moves a folder.
            worktree_projects::apply_to_list(st, &mut sessions).await;
            // Phase 4: a trusted .retinue.json may set the project's mode.
            shared_settings::effective_session_modes(st, &mut sessions);
            let now = Utc::now();
            for session in &mut sessions { settled::apply(session, now); }
            Ok(json!({"sessions": sessions}))
        },
        "session.rename" => {
            let id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
            let title = p["title"].as_str().ok_or_else(|| derr("invalid_argument", "title must be a string", StatusCode::BAD_REQUEST))?;
            if !(1..=120).contains(&title.trim().chars().count()) { return Err(derr("invalid_argument", "title must be between 1 and 120 characters", StatusCode::BAD_REQUEST)); }
            let gate = gate_for_session(st, id).await;
            let _event_guard = gate.lock().await;
            if session_is_deleted(st, id).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
            let session = st.db.session_rename(id, title).map_err(|error| match error {
                retinue_storage::StorageError::AgentNotFound => derr("not_found", "session not found", StatusCode::NOT_FOUND),
                retinue_storage::StorageError::InvalidAgent => derr("invalid_argument", "title must be between 1 and 120 characters", StatusCode::BAD_REQUEST),
                other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
            })?;
            st.emit("session.changed", session.clone()).await;
            Ok(json!({"session":session}))
        }
        "session.archive" => {
            let id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
            let archived = p["archived"].as_bool().ok_or_else(|| derr("invalid_argument", "archived must be a boolean", StatusCode::BAD_REQUEST))?;
            let gate = gate_for_session(st, id).await;
            let _event_guard = gate.lock().await;
            if session_is_deleted(st, id).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
            let session = st.db.session_archive(id, archived).map_err(|error| match error {
                retinue_storage::StorageError::AgentNotFound => derr("not_found", "session not found", StatusCode::NOT_FOUND),
                other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
            })?;
            // Archiving a conversation cancels any automatic retry waiting on it.
            if archived {
                retry::cancel_pending(st, id, retry::DeclineReason::Cancelled, false).await;
                // Phase 8: the sub-bots this conversation started are stopped and archived with it.
                subbots::archive_for_session(st, id).await;
            } else {
                delegations::unarchived(st, id);
            }
            st.emit("session.changed", session.clone()).await;
            Ok(json!({"session":session}))
        }
        "session.delete" => {
            let id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
            let gate = gate_for_session(st, id).await;
            let (active, active_turn) = {
                let _event_guard = gate.lock().await;
                if session_is_deleted(st, id).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
                let state = st.db.session_state(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
                let Some(state) = state else { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); };
                if matches!(state.as_str(), "starting" | "working" | "cancelling" | "waiting_permission") {
                    return Err(derr("conflict", "cannot delete a session while it is starting, working, cancelling, or waiting for approval", StatusCode::CONFLICT));
                }
                if let Some(deadline) = p["deleteDeadline"].as_i64() {
                    if !st.db.pending_session_delete(id).ok().flatten().is_some_and(|v| v["deadline"] == deadline) { return Ok(json!({"cancelled":true})); }
                }
                // The conversation's copied images go with it; read the list
                // before the messages are removed.
                let attachment_files = st.db.session_attachment_files(id).unwrap_or_default();
                // Phase 8: the sub-bots this conversation started are stopped and archived with it.
                subbots::archive_for_session(st, id).await;
                st.db.session_delete(id).map_err(|error| match error {
                    retinue_storage::StorageError::AgentNotFound => derr("not_found", "session not found", StatusCode::NOT_FOUND),
                    retinue_storage::StorageError::SessionActive => derr("conflict", "cannot delete a session while it is starting, working, cancelling, or waiting for approval", StatusCode::CONFLICT),
                    other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
                })?;
                let _ = st.db.clear_session_delete(id);
                st.deleted_sessions.lock().await.insert(id.to_owned());
                let active = st.sessions.lock().await.remove(id);
                let active_turn = st.active_turns.lock().await.remove(id);
                if let Some(turn) = active_turn.as_deref() { st.denied_turns.lock().await.remove(turn); }
                st.warm_lru.lock().await.retain(|warmed| warmed != id);
                st.team.forget(id);
                st.queue.forget(id);
                st.memory.forget(id);
                st.knowledge.forget(id);
                st.skills.forget(id);
                st.emit("session.deleted", json!({"sessionId":id})).await;
                // Lane B (28 November 2026): a shell lives with its conversation.
                terminal::close_for_session(st, id);
                // The conversation's copied images go with it.
                if let Ok(dir) = message_images_dir(st) {
                    for file in &attachment_files {
                        if file.contains('/') || file.contains('\\') || file.contains("..") { continue; }
                        let _ = std::fs::remove_file(dir.join(file));
                    }
                }
                remove_session_gate(st, id, &gate).await;
                (active, active_turn)
            };
            if let Some(session) = active {
                if active_turn.is_some() { let _ = session.adapter.cancel(&session.handle).await; }
                let _ = session.adapter.close_session(&session.handle).await;
            }
            Ok(json!({"deleted":true}))
        }
        "session.get" => session_get(st, &p),
        // 29 December 2026 (lane C): the compact conversation reader. Every
        // surface reads through it; linked computers reach it via `machine.read`.
        "session.read" => crate::session_reader::rpc(st, &p),
        // One tool row's own detail, for a bounded `session.get` page that sent
        // the row without it (December 2026).
        "tool.detail" => tool_detail(st, &p),
        "session.environment" => session_environment(st,&p).await,
        // FIX45: the actual working tree against HEAD, read-only. The folder
        // comes from the conversation, never from the caller.
        "session.repository" => repository::session_repository(st,&p).await,
        // Phase 3: review and act on the conversation's changes, and open a pull request.
        "session.git.diff" => git_ops::diff(st,&p).await,
        "session.git.image" => git_ops::image(st,&p).await,
        // Which review scopes have something to show for this conversation, read-only.
        "session.git.scopes" => review_scopes::availability_rpc(st,&p).await,
        "session.git.stage" => git_ops::stage(st,&p).await,
        "session.git.revert" => git_ops::revert(st,&p).await,
        "session.git.revertUndo" => git_ops::revert_undo(st,&p).await,
        "session.pr.draft" => pull_request::draft(st,&p).await,
        "session.pr.checks" => pull_request::checks(st,&p).await,
        "session.pr.create" => pull_request::create(st,&p).await,
        // DELEGATION item 4: where this conversation is working, read-only.
        "session.workspace" => workspace::rpc(st, &p).await,
        // Lane B (28 November 2026): the daemon's own terminal. Every method is
        // `never` remote, and its frames travel on a channel the remote gateway
        // never subscribes to.
        "terminal.list" | "terminal.open" | "terminal.state" | "terminal.write" | "terminal.resize" | "terminal.close" | "terminal.busy" => terminal::rpc(st, method, &p).await,
        // Lane 7: the loopback dev servers this conversation started, read-only.
        "preview.servers" => preview::servers(st, &p).await,
        "session.new" => new_session(st, p).await,
        "session.resume" => resume_session(st, p).await,
        "session.model.update" => update_session_model(st, p).await,
        // Read-only preview for the composer: no writes, no events, and it is
        // allowed while a turn is live so the UI can explain the choice first.
        "session.model.plan" => session_model_plan(st, p).await,
        "session.permissions.set" => set_session_permissions(st, p).await,
        "session.prompt" => {
            // A user-sent prompt supersedes any pending automatic retry.
            if let Some(sid) = p["sessionId"].as_str().filter(|id| !id.is_empty()) {
                retry::cancel_pending(st, sid, retry::DeclineReason::Superseded, false).await;
            }
            session_prompt(st, p).await
        }
        "session.steer" => session_steer(st, p).await,
        "session.limit.resume" => session_limit_resume(st, p).await,
        "session.limit.snooze" => session_limit_snooze(st, p).await,
        // Lane 6: the owner's "snooze until it needs me", and what the desktop
        // is looking at. Both desktop-only; `attention.focus` is `never` remote.
        "session.snooze" => session_snooze(st, p).await,
        // 21 November 2026: the composer's greyed follow-up suggestion. Desktop
        // only, answered from memory, and `never` in `tiers.json`.
        "session.suggestion.get" | "session.suggestion.dismiss" => follow_up::rpc(st, method, &p).await,
        "attention.focus" => attention_focus(st, &p),
        "session.handoff.draft" => handoff_draft(st, &p),
        "session.branch" => knowledge::branch(st, &p).await,
        "turn.retry.cancel" => retry::cancel_rpc(st, &p).await,
        "turn.dismiss" => turn_dismiss(st, &p).await,
        // 14 December 2026: the "Copy error details" block, built by the daemon
        // from the same facts as the troubleshooting report. Read-only and
        // content-free; `reported` says whether the turn's `turn.failed`
        // telemetry event was queued.
        "turn.errorDetails" => troubleshoot::error_details_rpc(st, &p).await,
        "session.queue.add" | "session.queue.list" | "session.queue.update" | "session.queue.reorder" | "session.queue.delete" | "session.queue.send_now" | "session.queue.resume" | "session.queue.overview" => queue::queue_rpc(st, method, &p).await,
        // 14 December 2026: Settled conversations now live in the daemon, and
        // the window moves its old localStorage choices over once.
        "session.settle" | "session.settle.import" => settled::rpc(st, method, &p).await,
        "session.cancel" => cancel_session_turn(st, p["sessionId"].as_str().unwrap_or("")).await,
        "session.background.list" => background_work::list(st, &p).await,
        "session.background.stop" => background_work::stop(st, &p).await,
        "session.close" => close_session(st, p["sessionId"].as_str().unwrap_or("")).await,
        "session.warm" => session_warm(st, p).await,
        // Step 1, piece B: the cards waiting for the owner, read by a linked
        // machine so its own window can answer them. The fields are exactly the
        // ones `app.snapshot`'s `permissions` carries; the provider payload and
        // the rule match key stay on the host.
        "permission.pending" => {
            let session = p["sessionId"].as_str().filter(|id| !id.is_empty()).unwrap_or("");
            let cards = st.db.permissions_pending(session).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"permissions": cards}))
        }
        "permission.reply" => {
            let id = p["permissionId"].as_str().unwrap_or("");
            let choice = p["choice"].as_str().unwrap_or("");
            let remember = match p.get("remember") {
                None | Some(Value::Null) => false,
                Some(value) => value.as_bool().ok_or_else(|| derr("invalid_argument", "remember must be true or false.", StatusCode::BAD_REQUEST))?,
            };
            // Phase 1A: where a remembered rule applies. `bot` (the default, and
            // what older clients get) is every project; `project` is the
            // conversation's own project.
            let remember_in_project = match p.get("rememberScope") {
                None | Some(Value::Null) => false,
                Some(value) => match value.as_str() {
                    Some("bot") => false,
                    Some("project") => true,
                    _ => return Err(derr("invalid_argument", "rememberScope must be \"project\" or \"bot\".", StatusCode::BAD_REQUEST)),
                },
            };
            // A proposal has its own decision route; the permission card is only
            // its surface.
            let origin = current_dispatch_origin();
            let kind = st.db.permission_kind(id).ok().flatten();
            if kind.as_deref() == Some("proposal") {
                return Err(derr("invalid_argument", "Decide a proposal with proposal.decide.", StatusCode::BAD_REQUEST));
            }
            if !origin.may_answer(kind.as_deref()) {
                return Err(desktop_only_permission_error(origin, kind.as_deref().unwrap_or("")));
            }
            // Wave 12, part A: "Always allow" applies only to an allow choice on a
            // request the daemon itself marked rememberable. Anything else is refused
            // before the card is claimed, so a refused save leaves it answerable.
            let rule_source = if remember {
                let allow = matches!(choice.to_ascii_lowercase().as_str(), "allow" | "allow_once" | "accept" | "yes");
                match st.db.permission_get(id).ok().filter(|card| card["rememberable"] == true && allow) {
                    Some(card) => Some(card),
                    None => return Err(derr("invalid_argument", "This request cannot be remembered. Allow it once, or deny it.", StatusCode::BAD_REQUEST)),
                }
            } else { None };
            let Some((session_id, provider_id)) = st
                .db
                .begin_permission_reply(id, choice)
                .map_err(|e| derr("conflict", &e.to_string(), StatusCode::CONFLICT))?
            else {
                return Err(derr(
                    "conflict",
                    "permission is no longer pending or choice is unsupported",
                    StatusCode::CONFLICT,
                ));
            };
            // `ask_user` questions are answered by the daemon, not the provider:
            // the answer goes back through the durable queue as the next prompt.
            if provider_id.starts_with("mcp:") && kind.as_deref() == Some("question") {
                return questions::reply_mcp_question(st, id, &session_id, choice, &p).await;
            }
            // Phase C: the owner's answer to a consent card is recorded in memory
            // and starts (or does not start) the grant. No provider is told.
            if provider_id.starts_with("owner:") {
                if origin != DispatchOrigin::Desktop {
                    let _ = st.db.finish_permission_reply(id, false);
                    return Err(desktop_only_permission_error(origin, "owner_computer"));
                }
                let answer = owner_computer::reply_consent(st, id, &session_id, choice).await;
                if answer.is_err() {
                    let _ = st.db.finish_permission_reply(id, false);
                    return answer;
                }
                let _ = st.db.finish_permission_reply(id, true);
                work_or_wait_on(st, &session_id);
                if let Ok(summary) = st.db.session_event_summary(&session_id) { st.emit("session.changed", summary).await; }
                st.emit("permission.resolved", json!({"permissionId":id,"sessionId":session_id,"choice":choice})).await;
                crate::tasks::permission_resolved(st, &session_id).await;
                return answer;
            }
            // Section D: a connector call's card is answered by the daemon too;
            // "always allow" writes the tool's standing rule.
            if provider_id.starts_with("connector:") {
                if !origin.may_answer(Some("connector")) {
                    let _ = st.db.finish_permission_reply(id, false);
                    return Err(desktop_only_permission_error(origin, "connector"));
                }
                let answer = connectors::reply_approval(st, id, &session_id, choice, remember).await;
                if answer.is_err() {
                    let _ = st.db.finish_permission_reply(id, false);
                    return answer;
                }
                let _ = st.db.finish_permission_reply(id, true);
                work_or_wait_on(st, &session_id);
                if let Ok(summary) = st.db.session_event_summary(&session_id) { st.emit("session.changed", summary).await; }
                st.emit("permission.resolved", json!({"permissionId":id,"sessionId":session_id,"choice":choice})).await;
                crate::tasks::permission_resolved(st, &session_id).await;
                return answer;
            }
            let gate = gate_for_session(st, &session_id).await;
            let active = {
                let _guard = gate.lock().await;
                if session_is_deleted(st, &session_id).await || !session_gate_is_current(st, &session_id, &gate).await {
                    let _ = st.db.finish_permission_reply(id, false);
                    return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND));
                }
                st.sessions.lock().await.get(&session_id).cloned()
            };
            // No live provider session means nothing can receive the answer any
            // more: the card expires instead of going back to a pending that no
            // click can clear.
            let Some(active) = active else {
                return Ok(expire_unanswerable_card(st, id, &session_id).await);
            };
            let is_question = st.db.permission_kind(id).ok().flatten().as_deref() == Some("question");
            let reply = if is_question {
                let answers = (choice == "answer").then(|| p["answers"].as_object().map(|map| map.iter().map(|(key, value)| (key.clone(), match value {
                    Value::Array(items) => items.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    Value::String(text) => vec![text.clone()],
                    _ => Vec::new(),
                })).collect::<std::collections::BTreeMap<String, Vec<String>>>()).unwrap_or_default());
                active.adapter.answer_question(&provider_id, answers).await
            } else { active.adapter.reply_permission(&provider_id, choice).await };
            if let Err(e) = reply {
                // The provider no longer holds this request (the turn was stopped,
                // or it was answered elsewhere): the card can never be answered.
                if matches!(e, retinue_agent_core::AdapterError::RequestGone(_)) {
                    return Ok(expire_unanswerable_card(st, id, &session_id).await);
                }
                let _guard = gate.lock().await;
                if !session_is_deleted(st, &session_id).await { let _ = st.db.finish_permission_reply(id, false); }
                return Err(derr("unsupported", &e.to_string(), StatusCode::BAD_REQUEST));
            }
            let _guard = gate.lock().await;
            if !session_gate_is_current(st, &session_id, &gate).await || session_is_deleted(st, &session_id).await
                || !st.db.session_exists(&session_id).unwrap_or(false) || !st.sessions.lock().await.contains_key(&session_id)
            {
                let _ = st.db.finish_permission_reply(id, false);
                return Err(derr("not_found", "session is no longer active", StatusCode::NOT_FOUND));
            }
            st.db.finish_permission_reply(id, true).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            // The owner allowed this request and asked to remember it: the rule is
            // written now, so the next identical request for this bot is answered
            // without a card.
            let saved_rule = match rule_source {
                Some(card) => {
                    let agent = st.db.session_brief(&session_id).ok().and_then(|row| row["agentId"].as_str().map(str::to_owned));
                    match agent {
                        Some(agent) => {
                            let (kind, key) = (card["kind"].as_str().unwrap_or(""), card["matchKey"].as_str().unwrap_or(""));
                            let label = card["rememberLabel"].as_str().unwrap_or("");
                            let rule_project = if remember_in_project { st.db.session_brief(&session_id).ok().and_then(|row| row["projectId"].as_str().map(str::to_owned)) } else { None };
                            match st.db.permission_rule_create(&agent, kind, key, label, rule_project.as_deref()) {
                                Ok(rule) => { st.emit("permission.rules.changed", json!({"agentId": agent})).await; Some(rule) }
                                Err(_) => None,
                            }
                        }
                        None => None,
                    }
                }
                None => None,
            };
            work_or_wait_on(st, &session_id);
            if let Ok(summary) = st.db.session_event_summary(&session_id) { st.emit("session.changed", summary).await; }
            if matches!(choice.to_ascii_lowercase().as_str(), "deny" | "reject" | "no") {
                if let Some(turn_id) = st.active_turns.lock().await.get(&session_id).cloned() { st.denied_turns.lock().await.insert(turn_id); }
            }
            st.emit("permission.resolved", json!({"permissionId":id,"sessionId":session_id,"choice":choice})).await;
            if is_question { crate::delegations::question_resolved(st, &session_id, id, if choice == "answer" { "answered" } else { "dismissed" }).await; }
            crate::tasks::permission_resolved(st, &session_id).await;
            let mut result = json!({"resolved":true});
            if let Some(rule) = saved_rule {
                result["rule"] = json!({"id":rule["id"],"agentId":rule["agentId"],"kind":rule["kind"],"label":rule["label"],"createdAt":rule["createdAt"],"projectId":rule["projectId"],"projectName":rule["projectName"]});
            }
            Ok(result)
        }
        "proposal.decide" => crate::proposals::decide(st, &p).await,
        "proposal.decideAll" => crate::proposals::decide_all(st, &p).await,
        // 3 December 2026: auto-merge per repository. The get is a read; turning it
        // on needs its own confirmation and folder check, so it is `never` remote.
        "proposal.autoMerge.get" | "proposal.autoMerge.set" => crate::proposals::auto_merge_rpc(st, method, &p).await,
        // Wave 12, part A: the rules "Always allow" saved, and their removal. Both
        // are host-only (`never` in remote/tiers.json): the list names the owner's
        // projects and commands.
        "permission.rules.list" => {
            let agent_id = match p.get("agentId") {
                None | Some(Value::Null) => None,
                Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "agentId must be a string", StatusCode::BAD_REQUEST))?),
            };
            let rules = st.db.permission_rules(agent_id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            Ok(json!({"rules": rules}))
        }
        "permission.rules.update" => {
            let id = p["id"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))?;
            let project = match p["scope"].as_str() {
                Some("bot") => None,
                Some("project") => Some(p["projectId"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "projectId is required for the project scope.", StatusCode::BAD_REQUEST))?),
                _ => return Err(derr("invalid_argument", "scope must be \"project\" or \"bot\".", StatusCode::BAD_REQUEST)),
            };
            let rule = st.db.permission_rule_get(id).map_err(|_| derr("not_found", "That rule no longer exists.", StatusCode::NOT_FOUND))?;
            let updated = st.db.permission_rule_set_project(id, project).map_err(|e| match e {
                retinue_storage::StorageError::AgentNotFound => derr("not_found", "That rule or project no longer exists.", StatusCode::NOT_FOUND),
                other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
            })?;
            st.emit("permission.rules.changed", json!({"agentId": rule["agentId"]})).await;
            Ok(json!({"rule": updated}))
        }
        "permission.rules.delete" => {
            let id = p["id"].as_str().map(str::trim).filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))?;
            let rule = st.db.permission_rule_get(id).map_err(|_| derr("not_found", "That rule no longer exists.", StatusCode::NOT_FOUND))?;
            if !st.db.permission_rule_delete(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))? {
                return Err(derr("not_found", "That rule no longer exists.", StatusCode::NOT_FOUND));
            }
            st.emit("permission.rules.changed", json!({"agentId": rule["agentId"]})).await;
            Ok(json!({"deleted":true}))
        }
        "doctor.run" => crate::doctor::run(st).await,
        // 20 November 2026: the database's size, the background cleanup's
        // progress, and the one compaction only the owner starts.
        "storage.maintenance" | "storage.vacuum" | "storage.toolOutput.preview" => upkeep::rpc(st, method, &p).await,
        "budget.list" | "budget.set" | "budget.delete" => Err(derr("unsupported", "budget controls have been retired; historical records are preserved", StatusCode::NOT_FOUND)),
        "usage.summary" => st.db.usage_summary(&p).map_err(|e| {
            derr(
                "internal",
                &e.to_string(),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }),
        "usage.analytics" => {
            if p.get("projectPath").is_some_and(|value| !value.is_null() && !value.is_string())
                || p.get("projectId").is_some_and(|value| !value.is_null() && !value.is_string())
                || p.get("agentId").is_some_and(|value| !value.is_null() && !value.is_string())
            {
                return Err(derr("invalid_argument", "projectPath and agentId must be strings", StatusCode::BAD_REQUEST));
            }
            st.db.usage_analytics(&p).map_err(|error| match error {
                retinue_storage::StorageError::InvalidAnalytics => derr("invalid_argument", "analytics range, bucket, or timezone is invalid", StatusCode::BAD_REQUEST),
                retinue_storage::StorageError::AgentNotFound => derr("not_found", "agent not found", StatusCode::NOT_FOUND),
                other => derr("internal", &other.to_string(), StatusCode::INTERNAL_SERVER_ERROR),
            })
        }
        "runtime.profile.list" => st.db.profiles().map_err(|e| {
            derr(
                "internal",
                &e.to_string(),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }),
        "runtime.profile.save" => st
            .db
            .save_profile(&p["profile"])
            .map_err(|e| derr("invalid_argument", &e.to_string(), StatusCode::BAD_REQUEST))
            .map(|_| json!({"saved":true})),
        "runtime.profile.delete" => st
            .db
            .delete_profile(p["profileId"].as_str().unwrap_or(""))
            .map_err(|e| {
                derr(
                    "internal",
                    &e.to_string(),
                    StatusCode::INTERNAL_SERVER_ERROR,
                )
            })
            .map(|_| json!({"deleted":true})),
        // 3 December 2026: the in-app sign-in for Antigravity and Grok Build.
        // Every method is `never` remote; the flow's event is `drop`.
        "account.signIn.start" | "account.signIn.submit" | "account.signIn.cancel" | "account.signIn.status" => signin::dispatch(st, method, &p).await,
        // Phase 5: named account folders.
        m if m.starts_with("account.") => accounts::dispatch(st, m, &p).await,
        // Phase 5: the owner's own model names.
        m if m.starts_with("model.custom.") => custom_models::dispatch(st, m, &p).await,
        "settings.get" => st.db.settings().map_err(|e| {
            derr(
                "internal",
                &e.to_string(),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        }),
        "settings.set" => {
            let k = p["key"].as_str().unwrap_or("");
            // Remote preferences move only through the `remote.*` family, so a
            // stale client cannot write them behind the policy.
            if k.starts_with("remote.") {
                return Err(derr("invalid_argument", "Remote settings change only through Settings › Remote.", StatusCode::BAD_REQUEST));
            }
            // Retinue Web's switch and port move only through `web.*`, which
            // also starts or stops the listener (28 November 2026).
            if k.starts_with("web.") {
                return Err(derr("invalid_argument", "Web settings change only through Settings › Web.", StatusCode::BAD_REQUEST));
            }
            // Phase 4: the machine id and name move only through `machine.*`.
            if k.starts_with("machine.") {
                return Err(derr("invalid_argument", "Machine settings change only through the machine pages.", StatusCode::BAD_REQUEST));
            }
            // Wave 14: the Retinue MCP's switch and level move only through
            // `external.*`, which also makes the token and the endpoint file.
            if k.starts_with("mcp.external.") {
                return Err(derr("invalid_argument", "use external.enable", StatusCode::BAD_REQUEST));
            }
            // Issue #15: the outbound task-list webhook's switch and address move
            // only through `external.webhook.*`, which also keeps its token in the
            // credential store and checks that the address is https.
            if k.starts_with("external.webhook.") {
                return Err(derr("invalid_argument", "use external.webhook.set", StatusCode::BAD_REQUEST));
            }
            // 28 November 2026 (orchestration): the lane list checks each lane's bot,
            // coding agent and effort, so it moves only through its own method.
            if k == "orchestrator.lanes" {
                return Err(derr("invalid_argument", "use orchestrator.lanes.set", StatusCode::BAD_REQUEST));
            }
            // 3 December 2026: auto-merge entries name this machine's repositories
            // by path, and turning one on needs its own confirmation and folder
            // check, so they move only through `proposal.autoMerge.set`.
            if k == crate::proposals::AUTO_MERGE_SETTING {
                return Err(derr("invalid_argument", "use proposal.autoMerge.set", StatusCode::BAD_REQUEST));
            }
            // A one-time migration marker is written by the daemon, not by a
            // client; it records that a rule has already been applied once.
            if k.starts_with("migration.") {
                return Err(derr("invalid_argument", "Migration markers are written by Retinue itself.", StatusCode::BAD_REQUEST));
            }
            let value = validate_setting(k, &p["value"])?;
            if k == "permissions.default_mode" && value == "bypass" && p["confirm"] != true { return Err(derr("invalid_argument", "Confirm making Full access the default first.", StatusCode::BAD_REQUEST)); }
            let validation_key = k.starts_with("agents.")||k.starts_with("exec_gate.")||k=="permissions.default_mode"||k=="notifications.enabled"||k=="experimental.autoRetry"||k=="experimental.memory"||k=="experimental.sessionAwareness"||k=="memory.sharedAgentWrites"||k=="skills.enabled"||k=="profile.about"||k=="retry.maxWaitSecs"||k=="automations.paused"||k=="automations.maxConcurrent"||k=="task.concurrency.max"||k=="task.globalPaused"||k=="questions.expirySecs"||k=="appearance.style"||k=="appearance.accent"||k=="appearance.density"||k=="appearance.corners"||k=="appearance.layout"||k=="appearance.themes"||k=="appearance.themePack"||k=="appearance.motion"||k=="appearance.iconPack"||k=="appearance.iconPackNav"||k=="appearance.iconColor"||k=="appearance.headingFont"||k=="appearance.wallpaper"||k=="appearance.glass"||k=="appearance.font"||k=="appearance.monoFont"||k=="hints.seen"||k=="onboarding.tour"||k=="companion.focusMode"||k=="companion.positions"||k=="concurrency.botsAtOnce"||k=="usage.readCliSignIns"||k=="projects.folder"||k==project_share::SETTING_ENABLED||k==project_share::SETTING_FOLDER||k=="composer.sendShortcut"||k=="shortcuts.bindings"||k=="experimental.ownerComputer"||k=="ownerComputer.denyList"||k=="prompts.contextFirst"||k=="chat.followUpSuggestions"||k=="chat.showThinking"||k=="models.hidden"||k=="orchestrator.lanes";
            let events=st.db.set_setting(k, &value).map_err(|e| {
                derr(
                    if validation_key{"invalid_argument"}else{"internal"},
                    &e.to_string(),
                    if validation_key{StatusCode::BAD_REQUEST}else{StatusCode::INTERNAL_SERVER_ERROR},
                )
            })?;
            st.broadcast_persisted(events);
            // 10 December 2026: hiding a model changes what `runtime.models`
            // marks; the cached catalogue itself is untouched. The window keeps
            // a catalogue reply for five minutes, so one catalogue-changed event
            // per runtime makes every open picker re-read.
            if k == "models.hidden" {
                let ids = st.runtimes.read().await.iter().filter_map(|runtime| runtime["id"].as_str().map(str::to_owned)).collect::<Vec<_>>();
                for id in ids { st.emit("runtime.models.changed", json!({"runtimeId": id})).await; }
            }
            // The usage-bar switch takes effect at once: on polls soon after, off
            // clears what it produced (no restart).
            if k == "usage.readCliSignIns" {
                apply_usage_read_switch(st, value.as_bool().unwrap_or(false)).await;
            }
            // Phase C: the owner's computer going off releases every live grant at
            // once, before the next call can look at the switch.
            if k == "experimental.ownerComputer" && value.as_bool() != Some(true) {
                owner_computer::switch_off(st).await;
            }
            // Turning a coding agent off (or back on) scans again and publishes
            // `runtime.changed`; an off agent is never probed.
            if k == "runtimes.disabled" {
                st.catalog.invalidate_all();
                refresh_runtime_discovery_now(st).await;
                let prewarm = st.clone();
                tokio::spawn(async move { catalog::prewarm_all(&prewarm).await; });
            }
            // Resuming after "Pause all" starts what waited; the task sweep starts its own.
            if matches!(k, "automations.paused" | "task.globalPaused") && value == false {
                let resumed = st.clone();
                tokio::spawn(async move { crate::team::drain_queued_deliveries(&resumed, None).await; crate::groups::drain(&resumed).await; });
            }
            Ok(json!({"saved":true}))
        }
        "pricing.list" | "pricing.override" | "subscription.list" | "subscription.save" => Err(derr("unsupported", "monetary valuation and subscription controls have been retired; historical records are preserved", StatusCode::NOT_FOUND)),
        "remote.status"
        | "remote.enable"
        | "remote.disable"
        | "remote.method.set"
        | "remote.native.account.set"
        | "remote.native.cert.regenerate"
        | "remote.native.port.set"
        | "remote.native.upnp.set"
        | "remote.native.externalIp.set"
        | "remote.native.firewall.add"
        | "remote.native.firewall.remove"
        | "remote.pair.begin"
        | "remote.pair.cancel"
        | "remote.pair.pending"
        | "remote.pair.confirm"
        | "remote.devices.list"
        | "remote.devices.update"
        | "remote.devices.revoke"
        | "remote.security.get"
        | "remote.security.set"
        | "remote.activity.list"
        | "remote.push.get"
        | "remote.push.set" => remote::rpc(st, method, &p).await,
        // Retinue Web (28 November 2026): the loopback listener that serves the
        // main window to the owner's own browser. Every method here is `never`
        // in `tiers.json`: no paired device can turn it on, mint a link or
        // revoke a session.
        "web.status"
        | "web.enable"
        | "web.disable"
        | "web.setPort"
        | "web.signinLink"
        | "web.sessions.list"
        | "web.sessions.revoke" => web::rpc(st, method, &p).await,
        // Phase 5, section 7: a paired device's own Web Push subscription.
        "push.key" | "push.subscribe" | "push.unsubscribe" => remote::push::device_rpc(st, method, &p).await,
        "machine.self"
        | "machine.self.rename"
        | "machine.info"
        | "machine.probe"
        | "machine.pair.begin"
        | "machine.pair.cancel"
        | "machine.pair.list"
        | "machine.list"
        | "machine.rename"
        | "machine.remove"
        | "machine.refresh"
        | "machine.conversations"
        | "machine.conversation"
        | "machine.read"
        | "machine.sessions"
        | "machine.stream.status"
        | "machine.permissions"
        | "machine.start"
        | "machine.prompt"
        | "machine.steer"
        | "machine.cancel"
        | "machine.permission.reply"
        | "machine.projects"
        | "machine.remote.status"
        | "machine.devices.list"
        | "machine.devices.update"
        | "machine.devices.revoke"
        | "machine.pair.pending"
        | "machine.pair.confirm"
        | "machine.activity"
        | "machine.project.browse"
        | "machine.project.create"
        | "machine.project.clone"
        | "machine.clone.status" => machines::rpc(st, method, &p).await,
        "machine.takeOver.preview"
        | "machine.takeOver"
        | "machine.takeOver.list"
        | "handoff.preview"
        | "handoff.prepare"
        | "handoff.commit"
        | "handoff.abort" => handoff::rpc(st, method, &p).await,
        _ => Err(derr(
            "unsupported",
            "method is not supported",
            StatusCode::NOT_FOUND,
        )),
    }
}
