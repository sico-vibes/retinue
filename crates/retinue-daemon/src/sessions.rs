//! Conversation lifecycle: create, resume, activate, cancel, close, warm, and model or permission changes.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

/// `session.get`: a conversation, its turns, messages, tools and file rows.
///
/// An optional `beforeMessageId` turns it into the page before that message
/// (wave 3, `docs/plans/nod-adoption-plan.md`, idea 8): the messages before the
/// cursor, and no turns, tools or files, which belong to the newest page. The
/// phone passes the `messagesCursor` a truncated read gives it.
///
/// An optional `page` makes it a bounded read (T3 Code numbers 48472 and 48506,
/// December 2026): the newest `limit` messages (default 120) instead of the
/// whole conversation, the page's own turns, tools and files, settled tool rows
/// without their `detail` (marked `detailOmitted`, fetched by `tool.detail`),
/// and `messagesCursor` for the page before it. A conversation with a turn
/// running is read whole, so that turn stays complete. A caller that sends no
/// `page` gets exactly the shape it always did.
pub(crate) fn session_get(st:&AppState,p:&Value)->Result<Value,DispatchError>{
    let id=p["sessionId"].as_str().unwrap_or("");
    let cursor=p["beforeMessageId"].as_str().filter(|cursor|!cursor.is_empty());
    if let Some(cursor)=cursor{
        if cursor.chars().count()>128{return Err(derr("invalid_argument","beforeMessageId is not a message id",StatusCode::BAD_REQUEST))}
    }
    if let Some(page)=p.get("page").filter(|page|!page.is_null()){
        return session_get_page(st,id,cursor,page);
    }
    let mut row=st.db.session_detail(id).map_err(|e|derr("not_found",&e.to_string(),StatusCode::NOT_FOUND))?;
    if let Some(cursor)=cursor{
        let messages=row["messages"].as_array_mut().ok_or_else(||derr("not_found","session not found",StatusCode::NOT_FOUND))?;
        let at=messages.iter().position(|message|message["id"].as_str()==Some(cursor)).ok_or_else(||derr("invalid_argument","beforeMessageId is not in this conversation",StatusCode::BAD_REQUEST))?;
        messages.truncate(at);
        // Older history is its messages; the working detail stays on the newest page.
        row["turns"]=json!([]);
        row["turnsTruncated"]=json!(true);
        row["tools"]=json!([]);
        row["toolsTruncated"]=json!(true);
        row["files"]=json!([]);
        row["filesTruncated"]=json!(true);
    }
    shared_settings::effective_session_modes(st, std::slice::from_mut(&mut row));
    // 14 December 2026: the detail carries the daemon's Settled rule too, so an
    // open conversation and the sidebar cannot disagree.
    settled::apply(&mut row, Utc::now());
    let provider = row["provider"].as_str().unwrap_or("").to_owned();
    crate::problem::decorate_session_row(&mut row, &provider);
    Ok(row)
}

/// The newest page of a conversation, or the page before `before`. The default
/// and the ceiling are the window's own: it mounts `TRANSCRIPT_PAGE` rows and
/// asks for a little more than one window.
const SESSION_PAGE_DEFAULT: u64 = 120;
const SESSION_PAGE_MAX: u64 = 500;

fn session_get_page(st:&AppState,id:&str,before:Option<&str>,page:&Value)->Result<Value,DispatchError>{
    if !page.is_object(){return Err(derr("invalid_argument","page must be an object",StatusCode::BAD_REQUEST))}
    let limit=match page.get("limit"){
        None|Some(Value::Null)=>SESSION_PAGE_DEFAULT,
        Some(value)=>value.as_u64().filter(|limit|(1..=SESSION_PAGE_MAX).contains(limit))
            .ok_or_else(||derr("invalid_argument",&format!("page.limit must be between 1 and {SESSION_PAGE_MAX}"),StatusCode::BAD_REQUEST))?,
    };
    // The row first, so a turn that is running keeps its whole conversation (its
    // live tool rows carry the detail the window draws while it works).
    let row=st.db.session_execution_row(id).map_err(|_|derr("not_found","session not found",StatusCode::NOT_FOUND))?;
    let running=matches!(row["state"].as_str(),Some("starting"|"working"|"waiting_permission"|"cancelling"));
    let mut session=if running{
        st.db.session_detail(id)
    }else{
        st.db.session_detail_page(id,before,limit as usize,false)
    }.map_err(|error|match error{
        retinue_storage::StorageError::MessageCursorNotFound=>derr("invalid_argument","beforeMessageId is not in this conversation",StatusCode::BAD_REQUEST),
        other=>derr("not_found",&other.to_string(),StatusCode::NOT_FOUND),
    })?;
    shared_settings::effective_session_modes(st, std::slice::from_mut(&mut session));
    settled::apply(&mut session, Utc::now());
    let provider = session["provider"].as_str().unwrap_or("").to_owned();
    crate::problem::decorate_session_row(&mut session, &provider);
    Ok(session)
}

/// `turn.dismiss`: records or clears `dismissedAt` on a turn that ended in error
/// or was cancelled. It changes presentation only: no retry, no state change,
/// and the row stays in the conversation.
pub(crate) async fn turn_dismiss(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let tid = p["turnId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "turnId is required", StatusCode::BAD_REQUEST))?;
    let dismissed = p["dismissed"].as_bool().ok_or_else(|| derr("invalid_argument", "dismissed must be true or false", StatusCode::BAD_REQUEST))?;
    machines::refuse_if_moved_id(st, sid)?;
    let Some(state) = st.db.turn_state_of(sid, tid).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))? else {
        return Err(derr("not_found", "turn not found in this conversation", StatusCode::NOT_FOUND));
    };
    if !matches!(state.as_str(), "error" | "failed" | "cancelled") {
        return Err(derr("conflict", "Only a failed or cancelled turn can be dismissed.", StatusCode::CONFLICT));
    }
    let current = st.db.turn_data(tid).unwrap_or(Value::Null);
    let dismissed_at = if dismissed {
        current["dismissedAt"].as_str().map(str::to_owned).map(Value::String).unwrap_or_else(|| json!(Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)))
    } else {
        Value::Null
    };
    st.db.merge_turn_data(tid, &json!({"dismissedAt": dismissed_at.clone()})).map_err(|error| derr("internal", &error.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    if let Ok(summary) = st.db.session_event_summary(sid) { st.emit("session.changed", summary).await; }
    Ok(json!({"ok": true, "dismissedAt": dismissed_at}))
}

/// `tool.detail`: the stored `detail` of one tool call, for a row a bounded
/// `session.get` sent without it. It names a conversation and a tool call; the
/// reply is that tool's own detail, never the whole row.
pub(crate) fn tool_detail(st:&AppState,p:&Value)->Result<Value,DispatchError>{
    let session_id=p["sessionId"].as_str().filter(|id|!id.is_empty()).ok_or_else(||derr("invalid_argument","sessionId is required",StatusCode::BAD_REQUEST))?;
    let tool_id=p["toolCallId"].as_str().filter(|id|!id.is_empty()).ok_or_else(||derr("invalid_argument","toolCallId is required",StatusCode::BAD_REQUEST))?;
    if tool_id.chars().count()>200{return Err(derr("invalid_argument","toolCallId is not a tool call id",StatusCode::BAD_REQUEST))}
    let detail=st.db.tool_detail(session_id,tool_id).map_err(|error|match error{
        retinue_storage::StorageError::ToolNotFound=>derr("not_found","tool call not found",StatusCode::NOT_FOUND),
        other=>derr("internal",&other.to_string(),StatusCode::INTERNAL_SERVER_ERROR),
    })?;
    Ok(json!({"sessionId":session_id,"toolCallId":tool_id,"detail":detail}))
}

/// `session.environment`: where a conversation works. The project folder, its
/// Git state and the machine name. Every Git question is best-effort: a missing
/// folder, a non-repo, a missing `git`, a timeout or a detached HEAD all answer
/// without an error. Neither the path nor Git's output is ever logged.
pub(crate) async fn session_environment(st:&AppState,p:&Value)->Result<Value,DispatchError>{
    let session_id=p["sessionId"].as_str().filter(|s|!s.is_empty()).ok_or_else(||derr("invalid_argument","sessionId is required",StatusCode::BAD_REQUEST))?;
    let detail=st.db.session_detail(session_id).map_err(|_|derr("not_found","session not found",StatusCode::NOT_FOUND))?;
    let project_path=detail["projectPath"].as_str().filter(|path|!path.is_empty()).map(str::to_owned);
    let environment=match project_path.as_deref(){Some(path)=>git_project_environment(path).await,None=>None};
    Ok(json!({
        "projectPath":project_path,
        "gitRepo":environment.is_some(),
        "branch":environment.as_ref().and_then(|(_,branch)|branch.clone()),
        "detached":environment.as_ref().is_some_and(|(head,_)|head=="HEAD"),
        "host":environment_host(),
    }))
}

/// Run one `git -C <path> <args>` without a shell and return its trimmed stdout,
/// or `None` on any non-answer (spawn failure, non-zero status, a 2 second
/// timeout). Git's output is read only to branch on it and never logged.
pub(crate) async fn git_rev_parse(path:&str,args:&[&str])->Option<String>{
    let mut command=tokio::process::Command::from(experiments::git_command());
    command.kill_on_drop(true).arg("-C").arg(path).args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let output=tokio::time::timeout(std::time::Duration::from_secs(2),command.output()).await.ok()?.ok()?;
    if !output.status.success(){return None;}
    let text=String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// `(head, branch)` for a project folder: `("main", Some("main"))` on a branch,
/// `("HEAD", Some("<short sha>"))` when detached. `None` means "not a repo (or
/// not answerable)", which the caller reports as `gitRepo:false`.
pub(crate) async fn git_project_environment(path:&str)->Option<(String,Option<String>)>{
    let head=git_rev_parse(path,&["rev-parse","--abbrev-ref","HEAD"]).await?;
    if head=="HEAD"{
        let short=git_rev_parse(path,&["rev-parse","--short","HEAD"]).await;
        Some((head,short))
    }else{
        Some((head.clone(),Some(head)))
    }
}

/// The machine a conversation runs on: `COMPUTERNAME`, else `HOSTNAME`, else a
/// plain fallback. The value is a name, never a credential or a path.
pub(crate) fn environment_host()->String{
    std::env::var("COMPUTERNAME").ok().filter(|name|!name.trim().is_empty())
        .or_else(||std::env::var("HOSTNAME").ok().filter(|name|!name.trim().is_empty()))
        .unwrap_or_else(||"This computer".to_owned())
}

pub(crate) async fn new_session(st: &AppState, p: Value) -> Result<Value, DispatchError> { new_session_with(st, p, None).await }

/// B2 (14 November 2026): a conversation the Retinue MCP started carries where it
/// came from (`{kind:"mcp", client}`). The origin is passed in code, never read
/// from a request, so no caller can stamp one on a conversation of its own.
pub(crate) async fn new_session_from_mcp(st: &AppState, p: Value, origin: Value) -> Result<Value, DispatchError> { new_session_in(st, p, None, Some(&origin), None).await }

/// A per-conversation launch override for one conversation only (16 December
/// 2026, troubleshooting): the bot keeps its persona, tools, instructions and
/// saved settings, while this conversation runs on another coding agent or
/// model. The chosen runtime and pinned model are stored on the session row, so
/// later turns and restarts keep using them without changing the bot.
pub(crate) struct SessionLaunchOverride {
    pub runtime_id: String,
    pub model: Option<String>,
    pub thinking: Option<String>,
    /// Replace the bot's saved model, effort and speed on this conversation with
    /// `model` and `thinking`; a different model or runtime also clears the old
    /// speed. Only `session.model.update` and this override write a lock.
    pub reset_model: bool,
}

/// Phase 8: the access a sub-bot's conversation is pinned to at launch, the
/// parent conversation's own. It is passed in code and never read from a request,
/// so no client can ask for more than the parent has.
pub(crate) struct ModePin { pub mode: String, pub plan: bool }

pub(crate) async fn new_session_with(st: &AppState, p: Value, pin: Option<&ModePin>) -> Result<Value, DispatchError> {
    new_session_in(st, p, pin, None, None).await
}

/// The one internal creation path for a conversation with a per-conversation
/// launch override; `session.new` never reaches this override.
pub(crate) async fn new_session_with_launch(st: &AppState, p: Value, pin: Option<&ModePin>, launch: &SessionLaunchOverride) -> Result<Value, DispatchError> {
    new_session_in(st, p, pin, None, Some(launch)).await
}

/// The one conversation-creation path. `origin` is set only by the MCP paths.
pub(crate) async fn new_session_in(st: &AppState, p: Value, pin: Option<&ModePin>, origin: Option<&Value>, launch: Option<&SessionLaunchOverride>) -> Result<Value, DispatchError> {
    let agent_supplied=p.get("agentId").is_some(); let runtime_supplied=p.get("runtimeId").is_some();
    if agent_supplied==runtime_supplied{return Err(derr("invalid_argument","exactly one of agentId or runtimeId is required",StatusCode::BAD_REQUEST));}
    if launch.is_some() && p.get("agentId").is_none_or(Value::is_null){return Err(derr("invalid_argument","a launch override needs an agentId",StatusCode::BAD_REQUEST));}
    let agent_id=if agent_supplied{Some(p["agentId"].as_str().ok_or_else(||derr("invalid_argument","agentId must be a string",StatusCode::BAD_REQUEST))?.to_owned())}else{None};
    let runtime_id = if let Some(agent_id)=agent_id.as_deref(){
        let agent=st.db.agent_get(agent_id).map_err(agent_error)?;
        if agent["archived"]==true{return Err(derr("conflict","archived agents cannot start sessions",StatusCode::CONFLICT));}
        match launch { Some(launch)=>launch.runtime_id.clone(), None=>agent["runtimeId"].as_str().unwrap_or("").to_owned() }
    }else{
        p["runtimeId"].as_str().ok_or_else(||derr("invalid_argument","runtimeId must be a string",StatusCode::BAD_REQUEST))?.to_owned()
    };
    // Phase 1A: a conversation may name its project. Its folder replaces
    // `projectPath`; a missing project or one without a folder is refused.
    let explicit_project = match p.get("projectId") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let id = value.as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "projectId must be a string", StatusCode::BAD_REQUEST))?;
            Some(st.db.project_get(id).map_err(|_| derr("not_found", "That project no longer exists.", StatusCode::NOT_FOUND))?)
        }
    };
    // A delegation in an isolated copy of the project's repository runs in that
    // copy (`link.worktree`), and is still stamped with the project.
    let in_worktree = p["link"]["worktree"].is_object() && p["projectPath"].as_str().is_some_and(|path| PathBuf::from(path).is_dir());
    let project = match &explicit_project {
        Some(_) if in_worktree => PathBuf::from(p["projectPath"].as_str().unwrap_or("")),
        Some(chosen) => {
            let folder = chosen["path"].as_str().map(PathBuf::from).filter(|path| path.is_dir());
            folder.ok_or_else(|| derr("invalid_argument", "That project has no folder on this computer.", StatusCode::BAD_REQUEST))?
        }
        // Explicit null with no folder: the bot's private workspace.
        None if matches!(p.get("projectId"), Some(Value::Null)) && p.get("projectPath").is_none_or(Value::is_null) && agent_id.is_some() => {
            let agent = st.db.agent_get(agent_id.as_deref().unwrap_or("")).map_err(agent_error)?;
            team::private_workspace(st, &agent)
        }
        None => PathBuf::from(p["projectPath"].as_str().unwrap_or("")),
    };
    if !project.is_dir() {
        return Err(derr(
            "invalid_argument",
            "projectPath must be an existing directory",
            StatusCode::BAD_REQUEST,
        ));
    }
    let runtime = st
        .runtimes
        .read()
        .await
        .iter()
        .find(|r| r["id"] == runtime_id)
        .cloned()
        .ok_or_else(|| {
            let message = if agent_id.is_some() {
                "This coding agent is unavailable. Choose a coding agent in employee settings."
            } else {
                "runtime not found"
            };
            derr("not_found", message, StatusCode::NOT_FOUND)
        })?;
    if runtime_is_disabled(&runtime, &disabled_runtimes(&st.db)) { return Err(runtime_off_for(&st.db, &runtime)); }
    let spec = runtime_from(&runtime);
    validate_spawn_target(&spec)?;
    let provider = runtime["provider"].as_str().unwrap_or("").to_owned();
    let adapter = adapter_for(&st.adapters, &provider).ok_or_else(|| {
        derr(
            "unsupported",
            "provider adapter is not available",
            StatusCode::BAD_REQUEST,
        )
    })?;
    // exec_options_for_session intentionally accepts a session shaped value.
    // Keep the agent id in that contract rather than passing agent_get's
    // differently shaped `{ id, ... }` response.
    // The conversation's project is worked out first: its overrides (mode, model) apply from the start.
    let explicit_none = matches!(p.get("projectId"), Some(Value::Null));
    let folder_project = st.db.project_id_for_path(&project.to_string_lossy()).ok().flatten();
    let project_id = explicit_project.as_ref().and_then(|chosen| chosen["id"].as_str().map(str::to_owned))
        .or(folder_project.clone())
        .or_else(|| if explicit_none { None } else { agent_id.as_deref().and_then(|id| st.db.agent_get(id).ok()).and_then(|agent| agent["projectId"].as_str().map(str::to_owned)) });
    // 14 December 2026: a folder that is a worktree of a registered project's
    // repository opens in that project. A bot's default project above still
    // wins; an explicit null is not stamped here, and the read path infers a
    // folder's project for it as it already did.
    let project_id = match project_id {
        None if !explicit_none => worktree_projects::resolve(st, project.clone()).await,
        other => other,
    };
    let options_session=json!({"agentId":agent_id,"provider":provider,"projectId":project_id});
    let mut base_options=exec_options_for_session(st,&options_session)?;
    let mut clear_service_tier=false;
    if let Some(launch)=launch.filter(|launch| launch.reset_model) {
        let own_runtime = agent_id.as_deref().and_then(|id| st.db.agent_get(id).ok()).and_then(|agent| agent["runtimeId"].as_str().map(str::to_owned));
        clear_service_tier = own_runtime.as_deref() != Some(runtime_id.as_str()) || launch.model != base_options.model;
        base_options.model = launch.model.clone();
        base_options.thinking = launch.thinking.clone();
        if clear_service_tier { base_options.service_tier = None; }
    }
    let (mut exec_options,mut model_lock)=resolve_session_model_lock(st,&runtime,base_options).await;
    secrets::add_to_options(st,agent_id.as_deref(),&mut exec_options)?;
    // 16 December 2026: a troubleshooting conversation keeps the model and
    // workflow choice chosen for it, never the source project's model override.
    if launch.is_some_and(|launch| launch.reset_model && clear_service_tier) {
        if let Some(map)=model_lock.as_object_mut() { map.insert("serviceTier".to_owned(), Value::Null); }
    }
    // Phase 1: the project's model for this bot's provider, when that provider's catalog offers it.
    // An explicit `model` in the call wins, and unattended work keeps the bot's own model.
    if agent_id.is_some() && launch.is_none() && !is_unattended(&p["link"]) && p.get("model").is_none_or(Value::is_null) {
        if let Some(offered) = project_model_override(st, &runtime, &provider, project_id.as_deref()).await {
            let model = offered["id"].as_str().unwrap_or("").to_owned();
            let supported = offered["supportedThinking"].as_array().cloned().unwrap_or_default();
            let kept = exec_options.thinking.clone().filter(|effort| supported.iter().any(|item| item.as_str() == Some(effort.as_str())));
            exec_options.thinking = kept.or_else(|| offered["defaultThinking"].as_str().map(str::to_owned));
            exec_options.model = Some(model.clone());
            model_lock["model"] = json!(model);
            model_lock["thinking"] = json!(exec_options.thinking);
        }
    }
    // Automation sessions must never inherit bypass/ask from the blob or a
    // global default. Pin the clamped mode into the lock and the launch options.
    if is_unattended(&p["link"]) {
        let plan = p["link"]["approvalMode"].as_str() == Some("plan");
        if let Some(map) = model_lock.as_object_mut() { map.insert("approvalMode".to_owned(), json!(if plan { "plan" } else { "auto" })); }
        exec_options.approval_mode = ApprovalMode::Auto;
        exec_options.plan_mode = plan;
        exec_options.enable_workflows = false;
    }
    // 14 December 2026: a group member's conversation always starts at Auto, even
    // for a bot whose approval mode is Full access; the turn resolver clamps it
    // again on every prompt and model change.
    if p["link"]["kind"] == "group" {
        if let Some(map) = model_lock.as_object_mut() { map.insert("approvalMode".to_owned(), json!("auto")); }
        exec_options.approval_mode = ApprovalMode::Auto;
    }
    if let Some(pin) = pin {
        if let Some(map) = model_lock.as_object_mut() {
            map.insert("approvalMode".to_owned(), json!(pin.mode));
            if pin.plan { map.insert("planMode".to_owned(), json!(true)); }
        }
        exec_options.approval_mode = parse_mode(&pin.mode);
        exec_options.plan_mode = pin.plan;
    }
    let id = Uuid::new_v4().to_string();
    // The conversation's project: the one it picked, else the project whose
    // folder it works in, else the bot's default project (a default without a
    // usable folder still labels the conversation). Absent means no project.
    // An explicit `projectId: null` means "no project": the bot's default is
    // never used. If the folder given is itself a registered project, the
    // conversation is in that project anyway (the read side infers it from the
    // folder), so the instructions use it, but nothing is stamped.
    team::attach(st, &id, agent_id.as_deref(), &p["link"], Some(project.as_path()), project_id.as_deref(), &mut exec_options);
    if let Some((setting, error)) = preflight_exec_options(st,&runtime,&provider,&exec_options).await {
        st.emit("exec.options.rejected", json!({"sessionId":id,"agentId":agent_id,"runtimeId":runtime_id,"setting":setting,"code":error.1.code,"reason":error.1.message})).await;
        return Err(error);
    }
    let title = p["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("New chat")
        .to_owned();
    if launch.is_some() {
        st.db
            .create_session_for_agent_on_runtime(
                &id,
                &runtime_id,
                &provider,
                &project.to_string_lossy(),
                &title,
                agent_id.as_deref(),
                Some(&model_lock),
            )
            .map_err(agent_error)?;
    } else {
        st.db
            .create_session_for_agent_with_model_lock(
                &id,
                &runtime_id,
                &provider,
                &project.to_string_lossy(),
                &title,
                agent_id.as_deref(),
                Some(&model_lock),
            )
            .map_err(agent_error)?;
    }
    if p["link"].is_object() { st.db.set_session_link(&id, &p["link"]).map_err(agent_error)?; }
    // Stamp the conversation's project. A null stamp is left absent and inferred later.
    // Explicit null stamps nothing (a null stamp reads back as no project).
    st.db.merge_session_data(&id, &json!({"projectId": if explicit_none { None } else { project_id.clone() }})).map_err(agent_error)?;
    // B2: the origin an MCP-started conversation carries; absent for one started in the app.
    if let Some(origin) = origin { st.db.merge_session_data(&id, &json!({"origin": origin})).map_err(agent_error)?; }
    // Phase 9: a conversation in a project hires its bot into that project, so
    // every way of opening a conversation (a new chat, a task, an approved
    // assignment, a side conversation) keeps the project's team true.
    if let (Some(hired), Some(project)) = (agent_id.as_deref(), project_id.as_deref()) { team::auto_hire(st, hired, project).await; }
    // Phase 1: a conversation with its own worktree in a project with a setup script runs it once, before its first turn.
    if project_setup::wanted(st, project_id.as_deref(), &p["link"], &project) { st.db.merge_session_data(&id, &json!({"setupPending": true})).map_err(agent_error)?; }
    // A lazy conversation stops here: no provider is spawned. The first prompt
    // starts it, and activation takes the fresh-context branch silently.
    if p["lazy"] == true {
        st.db.update_session_state(&id, "idle").map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
        st.db.merge_session_data(&id, &json!({"lazyStart": true})).map_err(agent_error)?;
        if let Ok(session_event) = st.db.session_event_summary(&id) { st.emit("session.changed", session_event).await; }
        return Ok(json!({"id":id,"runtimeId":runtime_id,"agentId":agent_id,"provider":provider,"providerSessionId":Value::Null,"projectPath":if explicit_project.is_some() || p["projectPath"].is_null() { json!(project.to_string_lossy()) } else { p["projectPath"].clone() },"title":title,"state":"idle","resumable":false,"turns":[],"messages":[],"tools":[],"files":[]}));
    }
    let startup_options=exec_options.clone();
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    let handle_result = adapter
        .new_session(
            &spec,
            NewSessionRequest {
                session_id: id.clone(),
                project_path: project,
                exec_options,
            },
            tx,
        )
        .await;
    let handle=match handle_result {
        Ok(handle)=>handle,
        Err(e)=>{
            let _=st.db.update_session_state(&id,"error");
            if provider=="codex"&&matches!(&e,retinue_agent_core::AdapterError::Rejected(_)) {emit_codex_startup_rejections(st,&id,agent_id.as_deref(),&runtime_id,&startup_options).await;}
            return Err(derr("provider_error",&provider_start_error(&provider, &e),StatusCode::BAD_GATEWAY));
        }
    };
    st.db
        // A brand-new provider context has had no prompt yet. Providers usually
        // do not save such a session, so it is not offered for `--resume` until
        // the first prompt is delivered.
        .set_session_provider_id(&id, &handle.provider_session_id, false)
        .map_err(|e| {
            derr(
                "internal",
                &e.to_string(),
                StatusCode::INTERNAL_SERVER_ERROR,
            )
        })?;
    st.db.update_session_state(&id, "idle").map_err(|e| {
        derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR)
    })?;
    let active = ActiveSession {
        handle: handle.clone(),
        runtime: spec,
        adapter,
        launch_approval_mode: startup_options.approval_mode,
    };
    let handle_number = st.sessions.lock().await.insert(id.clone(), active);
    if startup_options.approval_mode==ApprovalMode::Bypass && matches!(provider.as_str(),"claude"|"codex") { st.emit("permission.bypass_active",json!({"sessionId":id,"agentId":agent_id,"providerMode":provider_mode(&provider)})).await; }
    let state = st.clone();
    let stream_id = id.clone();
    let event_provider = provider.clone();
    let event_runtime = runtime_id.clone();
    tokio::spawn(async move {
        serve_handle(state, stream_id, handle_number, event_provider, event_runtime, rx).await
    });
    if let Ok(session_event) = st.db.session_event_summary(&id) {
        st.emit("session.changed", session_event).await;
    }
    Ok(
        json!({"id":id,"runtimeId":runtime_id,"agentId":agent_id,"provider":provider,"providerSessionId":handle.provider_session_id,"projectPath":p["projectPath"],"title":title,"state":"idle","resumable":false,"turns":[],"messages":[],"tools":[],"files":[]}),
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) async fn resume_or_start_fresh(
    st: &AppState,
    adapter: Arc<dyn AgentAdapter>,
    runtime: &RuntimeSpec,
    session_id: &str,
    provider_session_id: String,
    project_path: PathBuf,
    exec_options: ExecOptions,
    previous_had_turns: bool,
) -> Result<(SessionHandle, tokio::sync::mpsc::Receiver<AgentEvent>, bool), retinue_agent_core::AdapterError> {
    let (tx, rx) = tokio::sync::mpsc::channel(256);
    match adapter
        .resume_session(
            runtime,
            ResumeSessionRequest {
                session_id: session_id.to_owned(),
                provider_session_id,
                project_path: project_path.clone(),
                exec_options: exec_options.clone(),
            },
            tx,
        )
        .await
    {
        Ok(handle) => Ok((handle, rx, false)),
        Err(error @ (retinue_agent_core::AdapterError::ResumeRejected
            | retinue_agent_core::AdapterError::ResumeFailed(_))) => {
            let outcome_note = match error {
                retinue_agent_core::AdapterError::ResumeRejected => {
                    "The saved provider session expired. A new provider session was started."
                }
                _ => "The saved provider session could not be restored. A new provider session was started.",
            };
            st.db
                .clear_session_provider_id(session_id)
                .map_err(|error| retinue_agent_core::AdapterError::Other(error.to_string()))?;
            // The new context starts with no measurement, whether or not the
            // replacement is announced.
            let _ = st.db.clear_session_context_quietly(session_id);
            // Only a context that had a delivered prompt is worth announcing:
            // a provider session that never ran a turn was never saved, so its
            // replacement is not a context loss.
            if previous_had_turns {
                st.emit("session.context.reset", json!({"sessionId":session_id})).await;
                st.emit(
                    "session.resume_rejected",
                    json!({
                        "sessionId": session_id,
                        "outcomeNote": outcome_note
                    }),
                )
                .await;
            }
            let (fresh_tx, fresh_rx) = tokio::sync::mpsc::channel(256);
            let handle = adapter
                .new_session(
                    runtime,
                    NewSessionRequest {
                        session_id: session_id.to_owned(),
                        project_path,
                        exec_options,
                    },
                    fresh_tx,
                )
                .await?;
            Ok((handle, fresh_rx, true))
        }
        Err(error) => Err(error),
    }
}

/// The `session.resume` RPC: an explicit, user-visible resume. It keeps its
/// conflict when the session is already active; it shares the per-session
/// activation lock with sends and warm-ups.
pub(crate) async fn resume_session(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().unwrap_or("").to_owned();
    machines::refuse_if_moved_id(st, &sid)?;
    activate_session(st, &sid, Owner::Rpc).await
}

/// Resume a saved conversation through the provider. `allow_states` names
/// session states accepted in addition to the idle-like default, so a turn
/// that is still `starting` can be activated. Callers serialise concurrent
/// activation with `activate_session`.
pub(crate) async fn resume_inner(st: &AppState, sid: &str, allow_states: &[&str]) -> Result<Value, DispatchError> {
    let sid = sid.to_owned();
    let gate = gate_for_session(st, &sid).await;
    let (row, previous_state) = {
        let _guard = gate.lock().await;
        if session_is_deleted(st, &sid).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
        let state = st.db.session_state(&sid).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
        let Some(previous_state) = state else { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); };
        if matches!(previous_state.as_str(), "starting" | "working" | "cancelling" | "waiting_permission") && !allow_states.contains(&previous_state.as_str()) {
            return Err(derr("conflict", "session is already active", StatusCode::CONFLICT));
        }
        let row = st.db.session_detail(&sid).map_err(|_| derr("not_found", "session not found", StatusCode::NOT_FOUND))?;
        (row, previous_state)
    };
    let can_resume_saved_provider = row["resumable"].as_bool().unwrap_or(false)
        && row["providerSessionId"].as_str().is_some_and(|id| !id.is_empty())
        // A stale `resumable` flag is not enough: the current provider context
        // must have had a delivered prompt, or the provider never saved it (a
        // failed sign-in leaves a handle a resume can only fail on).
        && st.db.session_had_provider_turns(&sid).unwrap_or(false);
    // A provider context that never received a prompt was never saved by the
    // provider, so replacing it loses nothing and is announced silently.
    let previous_had_turns = st.db.session_had_provider_turns(&sid).unwrap_or(false);
    let rt = st
        .runtimes
        .read()
        .await
        .iter()
        .find(|r| r["id"] == row["runtimeId"])
        .cloned()
        .ok_or_else(|| {
            derr(
                "provider_unavailable",
                "runtime is not installed",
                StatusCode::BAD_GATEWAY,
            )
        })?;
    if runtime_is_disabled(&rt, &disabled_runtimes(&st.db)) { return Err(runtime_off_for(&st.db, &rt)); }
    let spec = runtime_from(&rt);
    validate_spawn_target(&spec)?;
    let provider = row["provider"].as_str().unwrap_or("").to_owned();
    let runtime = row["runtimeId"].as_str().unwrap_or("").to_owned();
    let native_id = row["providerSessionId"].as_str().unwrap_or("").to_owned();
    let project = PathBuf::from(row["projectPath"].as_str().unwrap_or(""));
    let adapter = adapter_for(&st.adapters, &provider).ok_or_else(|| {
        derr(
            "unsupported",
            "provider adapter is unavailable",
            StatusCode::BAD_REQUEST,
        )
    })?;
    let mut base_options = exec_options_for_session(st, &row)?;
    secrets::add_to_options(st, row["agentId"].as_str(), &mut base_options)?;
    let (exec_options, model_lock, migrate_lock) = if row["modelLock"].is_object() {
        let current_lock = row["modelLock"].clone();
        let catalog = catalog::get(st, &rt, None, None, catalog::Mode::Execution).await.ok().flatten().map(|served| served.value);
        let migrated = catalog.as_ref().and_then(|catalog| normalize_legacy_session_model_lock(&provider, &current_lock, catalog));
        if let Some(model_lock) = migrated {
            let mut options = base_options;
            options.model = model_lock["model"].as_str().map(str::to_owned);
            options.thinking = model_lock["thinking"].as_str().map(str::to_owned);
            if current_lock.get("serviceTier").is_some() { options.service_tier = model_lock.get("serviceTier").and_then(Value::as_str).map(str::to_owned); }
            (options, model_lock, true)
        } else {
            (base_options, current_lock, false)
        }
    } else {
        let (options, lock) = resolve_session_model_lock(st, &rt, base_options).await;
        (options, lock, false)
    };
    if !row["modelLock"].is_object() || migrate_lock {
        let session = st.db.set_session_model_lock(&sid, &model_lock).map_err(agent_error)?;
        st.emit("session.changed", session).await;
    }
    if let Some((setting, error)) = preflight_exec_options(st,&rt,&provider,&exec_options).await {
        let _guard = gate.lock().await;
        if !session_gate_is_current(st, &sid, &gate).await || session_is_deleted(st, &sid).await || !st.db.session_exists(&sid).unwrap_or(false) {
            return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND));
        }
        if st.db.session_state(&sid).ok().flatten().as_deref() != Some(previous_state.as_str()) || st.sessions.lock().await.contains_key(&sid) {
            return Err(derr("conflict", "session changed while resume was preparing", StatusCode::CONFLICT));
        }
        st.emit("exec.options.rejected", json!({"sessionId":sid,"agentId":row["agentId"],"runtimeId":runtime,"setting":setting,"code":error.1.code,"reason":error.1.message})).await;
        return Err(error);
    }
    let desired_instruction_hash=retinue_agent_core::instruction_sha256(exec_options.instructions.as_deref().unwrap_or(""));
    if provider=="codex" {let baseline=st.db.codex_thread_instruction_sha256(&sid).map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?;adapter.set_instruction_hash_context(&sid,desired_instruction_hash,baseline).await;}
    let startup_options=exec_options.clone();
    let resume_result = if can_resume_saved_provider {
        resume_or_start_fresh(st,adapter.clone(),&spec,&sid,native_id,project.clone(),exec_options,previous_had_turns)
            .await
    } else {
        // Starting a fresh provider context must not inherit context usage
        // reported for the previous provider context. A context that never had
        // a prompt lost nothing, so it stays silent.
        st.db.clear_session_provider_id(&sid).map_err(agent_error)?;
        // A new provider context starts with no measurement even when the
        // replacement is silent.
        let _ = st.db.clear_session_context_quietly(&sid);
        if previous_had_turns { st.emit("session.context.reset", json!({"sessionId":sid})).await; }
        let (tx, rx) = tokio::sync::mpsc::channel(256);
        adapter.new_session(&spec,NewSessionRequest{session_id:sid.clone(),project_path:project.clone(),exec_options},tx)
            .await.map(|handle| (handle,rx,true))
    };
    let (handle, rx, resume_fallback) = match resume_result {
        Ok(result) => result,
        Err(retinue_agent_core::AdapterError::ContextExhausted) => {
            let _ = st.db.set_session_context_spent(&sid);
            st.emit("session.context_exhausted", json!({"sessionId": sid,"canRetireSession": true,"message": "Context window is full. Start a new conversation."})).await;
            return Err(derr("provider_error", "Context window is full. Start a new conversation.", StatusCode::BAD_GATEWAY));
        }
        Err(other) => {
            if provider=="codex"&&matches!(&other,retinue_agent_core::AdapterError::Rejected(_)) {emit_codex_startup_rejections(st,&sid,row["agentId"].as_str(),&runtime,&startup_options).await;}
            // A start-up timeout is its own wire code, so the failure class the
            // turn gets is `timeout` and the step travels in the message
            // (12 December 2026).
            let code = if matches!(&other, retinue_agent_core::AdapterError::Timeout | retinue_agent_core::AdapterError::StepTimedOut(_)) { "timeout" } else { "provider_error" };
            return Err(derr(code,&provider_start_error(&provider, &other),StatusCode::BAD_GATEWAY));
        }
    };
    let current_gate = gate_for_session(st, &sid).await;
    let handle_number = {
        let _guard = current_gate.lock().await;
        let installed = session_gate_is_current(st, &sid, &gate).await
            && !session_is_deleted(st, &sid).await
            && st.db.session_detail(&sid).is_ok_and(|session| session["archived"] != true && session["modelLock"] == model_lock)
            && !st.sessions.lock().await.contains_key(&sid);
        let mut handle_number = None;
        if installed {
            // Only a context that has run a prompt is offered for `--resume`;
            // the first delivered prompt turns this on (see `note_prompt_delivered`).
            let had_turns = st.db.session_had_provider_turns(&sid).unwrap_or(false);
            st.db.set_session_provider_id(&sid, &handle.provider_session_id, handle.capabilities.resume && had_turns).map_err(agent_error)?;
            handle_number = Some(st.sessions.lock().await.insert(sid.clone(), ActiveSession {
                handle: handle.clone(),
                runtime: spec.clone(),
                adapter: adapter.clone(),
                launch_approval_mode: startup_options.approval_mode,
            }));
            // Resume makes a conversation idle again, but it must not overwrite
            // a state a concurrent first send has already claimed (`starting`)
            // or a live turn (`working`).
            let current_state = st.db.session_state(&sid).ok().flatten();
            if current_state.as_deref().is_some_and(|state| matches!(state, "idle" | "closed" | "offline" | "error" | "completed")) {
                st.db.set_session_state_quietly(&sid, "idle").map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            }
            if let Ok(summary) = st.db.session_event_summary(&sid) { st.emit("session.changed", summary).await; }
        }
        handle_number
    };
    let Some(handle_number) = handle_number else {
        let _ = adapter.close_session(&handle).await;
        if session_is_deleted(st, &sid).await || !st.db.session_exists(&sid).unwrap_or(false) {
            return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND));
        }
        return Err(derr(
            "conflict",
            "session became active while resume was starting",
            StatusCode::CONFLICT,
        ));
    };
    if startup_options.approval_mode==ApprovalMode::Bypass&&matches!(provider.as_str(),"claude"|"codex"){st.emit("permission.bypass_active",json!({"sessionId":sid,"agentId":row["agentId"],"providerMode":provider_mode(&provider)})).await;}
    // A resume that fell back to a brand-new provider session lost the earlier
    // context. The adapter cannot announce this itself on this path, so the
    // daemon appends the same transcript notice the `ContextChanged` event path
    // uses. Only a context that had a delivered prompt lost anything; a warm-up
    // of a never-used provider session starts fresh silently.
    if resume_fallback && previous_had_turns {
        memory::forget_catalog(st, &sid);
        knowledge::forget_context(st, &sid);
        skills::forget_index(st, &sid);
        // FIX39 item 20: arm the one-off recap and say so. This covers both
        // fallback paths (`can_resume_saved_provider` true with a rejected
        // resume, and false while the previous context had delivered turns).
        knowledge::announce_context_loss(st, &sid).await;
    }
    let state = st.clone();
    let sid_for_events = sid.clone();
    let provider_for_events = provider.clone();
    let runtime_for_events = runtime.clone();
    tokio::spawn(async move {
        serve_handle(
            state,
            sid_for_events,
            handle_number,
            provider_for_events,
            runtime_for_events,
            rx,
        )
        .await
    });
    Ok(json!({
        "sessionId": sid,
        "resumed": !resume_fallback,
        "state": "idle",
        "outcomeNote": resume_fallback.then_some(if can_resume_saved_provider { "The saved provider session expired. A new provider session was started; saved Retinue messages remain available." } else { "A new provider context was started; saved Retinue messages remain available." })
    }))
}

pub(crate) fn normalize_provider_title(raw: &str) -> Option<String> {
    let capped = raw.chars().filter(|character| !character.is_control()).take(240).collect::<String>();
    let normalized = capped.split_whitespace().collect::<Vec<_>>().join(" ");
    let normalized = normalized.chars().take(120).collect::<String>();
    (!normalized.is_empty()).then_some(normalized)
}

pub(crate) async fn activation_lock_for(st: &AppState, id: &str) -> Arc<Mutex<()>> {
    let mut locks = st.activation_locks.lock().await;
    locks.entry(id.to_owned()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

/// A provider session that can only fail again is closed before the next message, which
/// then starts a fresh one with the recap. Everything the person sees stays as it is.
async fn retire_spent_context(st: &AppState, sid: &str) {
    let spent = || st.db.session_context_spent(sid).unwrap_or(false);
    if !spent() { return; }
    let lock = activation_lock_for(st, sid).await;
    let _guard = lock.lock().await;
    if !spent() { return; }
    let gate = gate_for_session(st, sid).await;
    let old = {
        let _guard = gate.lock().await;
        st.sessions.lock().await.remove(sid)
    };
    remove_session_gate(st, sid, &gate).await;
    // The mark goes last: whoever still sees it waits for the lock above.
    let _ = st.db.retire_spent_context(sid);
    if let Some(old) = old { let _ = old.adapter.close_session(&old.handle).await; }
}

/// Activate a conversation's provider process once. Concurrent callers wait on
/// a per-session activation lock, so a warm-up and a first send cannot resume
/// the same conversation twice.
pub(crate) async fn activate_session(st: &AppState, sid: &str, owner: Owner) -> Result<Value, DispatchError> {
    // Every way to start a provider process passes here: a conversation another machine runs never starts one.
    machines::refuse_if_moved_id(st, sid)?;
    let already_active = || derr("conflict", "session is already active", StatusCode::CONFLICT);
    let is_rpc = matches!(owner, Owner::Rpc);
    retire_spent_context(st, sid).await;
    // Opening a conversation warms it; that never continues interrupted work
    // on its own (owner, 9 November 2026). Only an explicit resume does.
    if st.sessions.lock().await.contains_key(sid) {
        // Opening the conversation may have warmed it already; Continue still counts.
        if is_rpc && retry::continue_on_activation(st, sid).await { return Ok(json!({"sessionId":sid,"resumed":true})); }
        return if is_rpc { Err(already_active()) } else { Ok(Value::Null) };
    }
    // A turn may activate a session that is already `starting`; the reservation
    // made in Phase A is its right to do so.
    let allow_states: &[&str] = match &owner {
        Owner::Turn(turn_id) => {
            if st.active_turns.lock().await.get(sid).map(String::as_str) != Some(turn_id.as_str()) {
                return Err(derr("conflict", "the turn is no longer reserved", StatusCode::CONFLICT));
            }
            &["starting"]
        }
        _ => &[],
    };
    if matches!(owner, Owner::Warm) && team::session_busy(st, sid).await { return Ok(Value::Null); }
    let lock = activation_lock_for(st, sid).await;
    let _guard = lock.lock().await;
    if st.sessions.lock().await.contains_key(sid) {
        return if is_rpc { Err(already_active()) } else { Ok(Value::Null) };
    }
    let result = resume_inner(st, sid, allow_states).await;
    if result.is_ok() && is_rpc {
        retry::continue_on_activation(st, sid).await;
    }
    result
}

/// Failure class for a turn that never reached the provider because the coding
/// agent could not be started. Context exhaustion keeps its own class; anything
/// else the activation path reports is `provider_unavailable`. Only concrete
/// process/transport evidence arms a transient retry.
pub(crate) fn activation_failure_class(error: &DispatchError) -> &'static str {
    if error.1.message == failure_public_message("context") {
        "context"
    } else if error.1.code == "timeout" {
        // A start-up step that never answered: the turn gets the timeout class,
        // and its detail names the step (12 December 2026).
        "timeout"
    } else {
        "provider_unavailable"
    }
}

/// Finalise a turn whose provider activation failed: release the reservation,
/// move the session to `error` and run the same team/retry hooks a provider
/// turn error runs, exactly once.
pub(crate) async fn finish_activation_failure(st: &AppState, sid: &str, turn: &str, error: &DispatchError) {
    st.starting_cancels.lock().await.remove(turn);
    let failure_class = activation_failure_class(error);
    let public_message = failure_public_message(failure_class);
    let provider = st.db.session_brief(sid).ok().and_then(|row| row["provider"].as_str().map(str::to_owned)).unwrap_or_default();
    let (detail, _) = failure_detail_and_sign_in(&provider, failure_class, &error.1.message);
    retry::note_failure(st, sid, turn, failure_class, &error.1.message);
    finish_turn_failed(st, sid, turn, failure_class, public_message, detail.clone(), "error").await;
    after_provider_failure(st, sid, turn, detail.or_else(|| Some(public_message.to_owned())));
    retry::after_failed_turn(st, sid, Some(turn)).await;
}

/// Finalise a turn cancelled while its session was still starting, before any
/// prompt reached the provider.
pub(crate) async fn finish_turn_cancelled(st: &AppState, sid: &str, turn: &str) {
    st.starting_cancels.lock().await.remove(turn);
    let _ = st.db.update_turn_outcome(turn, "cancelled", Some("cancelled"));
    // Only this turn's own reservation, and the conversation's state only when no
    // other turn runs in it (24 December 2026).
    if !crate::turn_events::another_turn_runs(st, sid, turn).await {
        let _ = st.db.update_session_state(sid, "idle");
        crate::turn_events::release_turn(st, sid, turn).await;
        crate::turn_events::close_stale_steps(st, sid).await;
    }
    if let Ok(summary) = st.db.session_event_summary(sid) { st.emit("session.changed", summary).await; }
    finish_turn_delivery(st, turn, false).await;
    st.emit("turn.cancelled", json!({"sessionId":sid,"turnId":turn,"state":"cancelled"})).await;
    team::after_turn(st, sid, Some(turn.to_owned()), "turn.cancelled", None);
}

/// How many warmed-but-untouched conversations are kept active at once.
pub(crate) const WARM_MAX: usize = 2;

/// T2 (10 December 2026): how long a requested stop may stay unconfirmed before
/// the turn is finalised as cancelled. `cancel_session_turn_matched` already
/// bounds the adapter's own cancel at six seconds; this is the backstop for a
/// cancel that returned Ok but whose terminal event never arrived (a Claude
/// process that was already gone, a Codex turn id the app-server has forgotten).
pub(crate) const CANCEL_CONFIRM_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Settle a stop that never produced a terminal event: the turn is recorded
/// cancelled, the session settles on `cancelled` (never stuck in `cancelling`),
/// the reservation is released and the provider handle is retired, so the next
/// message starts a fresh turn. Does nothing when the turn already ended,
/// another turn is live, or the session left `cancelling` (a confirmed stop, or
/// a restored one after the provider answered the cancel).
pub(crate) async fn finish_unconfirmed_cancel(st: &AppState, id: &str, expected_turn: &str) {
    let gate = gate_for_session(st, id).await;
    let _guard = gate.lock().await;
    if session_is_deleted(st, id).await || !session_gate_is_current(st, id, &gate).await { return; }
    if st.db.session_state(id).ok().flatten().as_deref() != Some("cancelling") { return; }
    if st.active_turns.lock().await.get(id).map(String::as_str) != Some(expected_turn) { return; }
    crate::diagnostics::record_failure("unconfirmed_cancel", "no_terminal_event");
    let _ = st.db.update_turn_outcome(expected_turn, "cancelled", Some("cancelled"));
    finish_turn_delivery(st, expected_turn, false).await;
    let _ = st.db.update_session_state(id, "cancelled");
    let active = st.sessions.lock().await.remove(id);
    st.active_turns.lock().await.remove(id);
    if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
    st.emit("turn.cancelled", json!({"sessionId":id,"turnId":expected_turn,"state":"cancelled"})).await;
    drop(_guard);
    if let Some(active) = active {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), active.adapter.close_session(&active.handle)).await;
    }
    team::after_turn(st, id, Some(expected_turn.to_owned()), "turn.cancelled", None);
}

fn arm_cancel_watchdog(st: &AppState, id: &str, turn: &str) {
    let (st, id, turn) = (st.clone(), id.to_owned(), turn.to_owned());
    tokio::spawn(async move {
        tokio::time::sleep(CANCEL_CONFIRM_LIMIT).await;
        finish_unconfirmed_cancel(&st, &id, &turn).await;
    });
}

/// Ask one conversation's provider to stop its turn. Shared by `session.cancel`
/// and by `delegation.cancel`, so stopping an assignment stops exactly the turn
/// the `session.cancel` RPC would have stopped. A turn still starting has no
/// provider handle yet: the request is recorded and the turn driver checks it
/// after activation and before delivering a prompt.
///
/// This is the no-expectation form: `session.cancel` stops whatever is live, in
/// exactly the order it always has (the pending retry is dropped first).
pub(crate) async fn cancel_session_turn(st: &AppState, id: &str) -> Result<Value, DispatchError> {
    // Stopping never schedules a retry, and it cancels one already waiting.
    let retry_cancelled = if !id.is_empty() {
        retry::cancel_pending(st, id, retry::DeclineReason::Cancelled, false).await
    } else {
        false
    };
    match cancel_session_turn_matched(st, id, None, true).await {
        Ok(mut value) => {
            if retry_cancelled { value["retryCancelled"] = json!(true); }
            Ok(value)
        }
        // T2: there was no live turn to stop, but a pending automatic retry was
        // dropped. That is a real stop and must not read as "nothing happened".
        Err(error) if retry_cancelled && error.1.code == "not_found" => {
            Ok(json!({"cancellationRequested":true,"retryCancelled":true}))
        }
        Err(error) => Err(error),
    }
}

/// Stop a conversation's turn only while it is still `expected_turn_id`.
///
/// `delegation.cancel` uses this: between reading the assignment's turn and
/// stopping it, another assignment's brief or a retry can make a different turn
/// live, and stopping that one would stop work the owner did not cancel. The
/// comparison happens inside the per-session gate, so the live turn cannot change
/// between the check and the state change that begins the stop. On a mismatch
/// nothing is cancelled, no state is written and no retry is dropped: the typed
/// answer `{"cancellationRequested": false, "reason": "turn_changed"}` says why.
pub(crate) async fn cancel_session_turn_if(st: &AppState, id: &str, expected_turn_id: &str) -> Result<Value, DispatchError> {
    if expected_turn_id.is_empty() {
        return Ok(json!({"cancellationRequested": false, "reason": "turn_changed"}));
    }
    cancel_session_turn_matched(st, id, Some(expected_turn_id), true).await
}

/// The same checked stop, without the assignment cascade (wave 12, part C): the
/// cascade walks the chain itself, one level at a time, so a child's stop must
/// not start a second walk from inside it.
pub(crate) async fn cancel_session_turn_if_quiet(st: &AppState, id: &str, expected_turn_id: &str) -> Result<Value, DispatchError> {
    if expected_turn_id.is_empty() {
        return Ok(json!({"cancellationRequested": false, "reason": "turn_changed"}));
    }
    cancel_session_turn_matched(st, id, Some(expected_turn_id), false).await
}

/// The one body all forms share. A turn that is still starting has no provider
/// handle, so the stop is recorded instead; `starting_cancels` is keyed by turn
/// id, and the turn driver checks it before delivering the prompt.
pub(crate) enum CancelTarget {
    Starting,
    Active(Box<ActiveSession>),
}

/// Records a stop for a turn whose message the agent has not confirmed, so the turn driver
/// acts on it whatever the agent says now. `false` when the agent already has the message.
async fn note_early_stop(st: &AppState, turn: &str) -> bool {
    if st.accepted_turns.lock().await.contains(turn) { return false; }
    st.starting_cancels.lock().await.insert(turn.to_owned());
    true
}

pub(crate) async fn cancel_session_turn_matched(st: &AppState, id: &str, expected: Option<&str>, cascade: bool) -> Result<Value, DispatchError> {
    let gate = gate_for_session(st, id).await;
    // A checked assignment stop must keep turn admission excluded until the
    // provider has received the interrupt. Otherwise a completed turn can be
    // replaced between the ID check and a provider's session-scoped cancel.
    if let Some(expected_turn) = expected {
        let mut early = false;
        let stop = {
            let _guard = gate.lock().await;
            if session_is_deleted(st, id).await { return Err(derr("not_found", "active session not found", StatusCode::NOT_FOUND)); }
            if st.active_turns.lock().await.get(id).map(String::as_str) != Some(expected_turn) {
                return Ok(json!({"cancellationRequested": false, "reason": "turn_changed"}));
            }
            let active = st.sessions.lock().await.get(id).cloned();
            st.db.update_session_state(id, "cancelling").map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
            // A setup step waiting on this session wakes now instead of polling.
            st.session_cancelled.notify_waiters();
            if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
            if let Some(active) = active {
                arm_cancel_watchdog(st, id, expected_turn);
                early = note_early_stop(st, expected_turn).await;
                Some(tokio::time::timeout(std::time::Duration::from_secs(6), active.adapter.cancel(&active.handle)).await)
            } else {
                st.starting_cancels.lock().await.insert(expected_turn.to_owned());
                None
            }
        };
        // Refused because it has nothing to stop yet: the turn driver asks again once it has.
        let stop = if early && matches!(stop, Some(Ok(Err(_)))) { None } else { stop };
        match stop {
            None | Some(Ok(Ok(()))) => {
                retry::cancel_pending(st, id, retry::DeclineReason::Cancelled, false).await;
                // Wave 12, part C: the stop is confirmed, so the assignments this
                // turn started are stopped too. Never under the gate, and after the
                // provider has been asked.
                let cascaded = if cascade { Box::pin(crate::delegations::cancel_turn_group(st, id, expected_turn)).await } else { 0 };
                return Ok(json!({"cancellationRequested": true, "cascaded": cascaded}));
            }
            Some(Ok(Err(error))) => {
                restore_cancel_state_for_turn(st, id, &gate, expected_turn).await;
                return Err(derr("unsupported", &error.to_string(), StatusCode::BAD_REQUEST));
            }
            Some(Err(_)) => {
                // A timeout is ambiguous: do not claim that the provider was
                // stopped or schedule a retry. The normal turn events settle it.
                restore_cancel_state_for_turn(st, id, &gate, expected_turn).await;
                return Err(derr("timeout", "The agent did not confirm the stop. The turn may still be running.", StatusCode::REQUEST_TIMEOUT));
            }
        }
    }
    let mut early = false;
    let (target, live_turn) = {
        let _guard = gate.lock().await;
        if session_is_deleted(st, id).await { return Err(derr("not_found", "active session not found", StatusCode::NOT_FOUND)); }
        // One read of the live turn inside the gate. A new turn reservation needs
        // this same gate, so the map can only lose its entry here, never gain a
        // different turn: the id below is the one the comparison approved.
        let live = st.active_turns.lock().await.get(id).cloned();
        if let Some(expected) = expected {
            if live.as_deref() != Some(expected) {
                return Ok(json!({"cancellationRequested": false, "reason": "turn_changed"}));
            }
        }
        if live.is_none() {
            // Nothing is running here, so a step still marked running is a
            // leftover: Antigravity reports steps after its early end_turn, and
            // late sub-agent rows arrive after a usage-limit end. Stop closes
            // them with no provider call to wait on, whether or not an idle
            // handle is still warm (owner, 11 December 2026).
            let closed = crate::turn_events::close_stale_steps(st, id).await;
            if closed == 0 {
                return Err(derr("not_found", "active session not found", StatusCode::NOT_FOUND));
            }
            return Ok(json!({"cancellationRequested": false, "closedStaleSteps": closed}));
        }
        match st.sessions.lock().await.get(id).cloned() {
            Some(active) => {
                st.db.update_session_state(id, "cancelling").map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
                st.session_cancelled.notify_waiters();
                if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
                if let Some(turn) = live.as_deref() {
                    arm_cancel_watchdog(st, id, turn);
                    early = note_early_stop(st, turn).await;
                }
                (CancelTarget::Active(Box::new(active)), live)
            }
            None => {
                let turn_id = live.clone().unwrap_or_default();
                st.starting_cancels.lock().await.insert(turn_id);
                st.session_cancelled.notify_waiters();
                st.db.update_session_state(id, "cancelling").map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
                if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
                (CancelTarget::Starting, live)
            }
        }
    };
    // The expectation has matched. The provider is asked to stop before anything
    // else waits, so the gap in which the turn can end by itself and another one
    // start is as short as this function can make it; the pending retry is then
    // dropped, and only because the check passed. A stop meant for another turn
    // therefore never discards this conversation's retry. The gate is released
    // first: the retry hook can relay a stopped assignment to another
    // conversation, and the codebase never does adapter or relay I/O under it.
    let active = match target {
        CancelTarget::Starting => {
            if expected.is_some() && !id.is_empty() {
                retry::cancel_pending(st, id, retry::DeclineReason::Cancelled, false).await;
            }
            // The stop is recorded for the turn driver, so the assignments this
            // turn started are stopped too (wave 12, part C).
            let cascaded = match (cascade, live_turn.as_deref()) {
                (true, Some(turn)) => Box::pin(crate::delegations::cancel_turn_group(st, id, turn)).await,
                _ => 0,
            };
            return Ok(json!({"cancellationRequested":true,"cascaded":cascaded}));
        }
        CancelTarget::Active(active) => active,
    };
    // T2 (10 December 2026): this path awaited the adapter with no bound, unlike
    // the checked stop above. A provider that never returns left the conversation
    // in `cancelling` with no timer. The bound is the same six seconds; the
    // cancelling watchdog settles a stop that returns Ok but never confirms.
    let cancelled = tokio::time::timeout(std::time::Duration::from_secs(6), active.adapter.cancel(&active.handle)).await;
    if expected.is_some() && !id.is_empty() {
        retry::cancel_pending(st, id, retry::DeclineReason::Cancelled, false).await;
    }
    match cancelled {
        Ok(Ok(())) => {}
        // It has nothing to stop yet, so the turn driver asks again once it has.
        Ok(Err(_)) if early => {}
        Ok(Err(e)) => {
            let _ = restore_cancel_state(st, id, &gate).await;
            return Err(derr("unsupported",&e.to_string(),StatusCode::BAD_REQUEST));
        }
        Err(_) => {
            let _ = restore_cancel_state(st, id, &gate).await;
            return Err(derr("timeout", "The agent did not confirm the stop. The turn may still be running.", StatusCode::REQUEST_TIMEOUT));
        }
    }
    // Wave 12, part C: the provider confirmed the stop, so everything this turn
    // started is cancelled too. The cascade runs off the gate, after the interrupt.
    let cascaded = match (cascade, live_turn.as_deref()) {
        (true, Some(turn)) => Box::pin(crate::delegations::cancel_turn_group(st, id, turn)).await,
        _ => 0,
    };
    Ok(json!({"cancellationRequested":true,"cascaded":cascaded}))
}

/// Close a conversation's adapter process and release its turn. Shared by the
/// `session.close` RPC and warm-up eviction.
pub(crate) async fn close_session(st: &AppState, id: &str) -> Result<Value, DispatchError> {
    close_session_unless(st, id, false).await
}

/// The same for a clean-up that must never end work: a turn that began since the caller
/// looked keeps the conversation open, and the answer is `closed: false`.
pub(crate) async fn close_if_idle(st: &AppState, id: &str) -> Result<Value, DispatchError> {
    close_session_unless(st, id, true).await
}

async fn close_session_unless(st: &AppState, id: &str, keep_working: bool) -> Result<Value, DispatchError> {
    st.warm_lru.lock().await.retain(|warmed| warmed != id);
    let gate = gate_for_session(st, id).await;
    let (active, active_turn) = {
        let _guard = gate.lock().await;
        if session_is_deleted(st, id).await { return Ok(json!({"closed":true})); }
        let state = st.db.session_state(id).map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
        if state.as_deref() == Some("starting") { return Err(derr("conflict", "session is starting", StatusCode::CONFLICT)); }
        if keep_working && st.active_turns.lock().await.contains_key(id) { return Ok(json!({"closed":false})); }
        let active_turn = st.active_turns.lock().await.remove(id);
        if let Some(turn) = active_turn.as_deref() {
            st.denied_turns.lock().await.remove(turn);
            let _ = st.db.update_turn_outcome(turn, "cancelled", Some("cancelled"));
        }
        let active = st.sessions.lock().await.remove(id);
        // A usage limit outlives the process: written over with `closed`, the
        // conversation was never picked up when its window opened (24 December 2026).
        if state.as_deref() != Some("limited") { let _ = st.db.update_session_state(id, "closed"); }
        if let Ok(summary) = st.db.session_event_summary(id) { st.emit("session.changed", summary).await; }
        remove_session_gate(st, id, &gate).await;
        (active, active_turn)
    };
    let mut closed = Ok(());
    if let Some(session) = active {
        if active_turn.is_some() { let _ = session.adapter.cancel(&session.handle).await; }
        closed = session.adapter.close_session(&session.handle).await;
        // Retirement, a manual close and the idle sweep all pass here. Late rows
        // the provider wrote after its turn ended are closed with the handle, so
        // a closed conversation cannot keep a step in "Running now"
        // (11 December 2026). The rows are closed even when the provider close
        // itself failed.
        crate::turn_events::close_stale_steps(st, id).await;
        crate::background_work::refresh(st, id).await;
    } else {
        crate::turn_events::close_stale_steps(st, id).await;
    }
    // A turn this ended says so, like every other end: an assignment, a task or a group
    // waiting for it stayed "running" for good (25 December 2026).
    if let Some(turn) = active_turn {
        crate::turn_events::expire_native_cards(st, id).await;
        finish_turn_delivery(st, &turn, false).await;
        st.emit("turn.cancelled", json!({"sessionId":id,"turnId":turn,"state":"cancelled"})).await;
        team::after_turn(st, id, Some(turn), "turn.cancelled", None);
    }
    closed.map_err(|e| derr("provider_error", &e.to_string(), StatusCode::BAD_GATEWAY))?;
    Ok(json!({"closed":true}))
}

/// How long a provider handle may sit with no turn before it is retired
/// (10 December 2026, reliability item 7). The audit names the shape, not a
/// number: half an hour keeps a conversation warm while the owner works in it and
/// stops a day of use leaving one CLI process and one event forwarder per
/// conversation. The row keeps its provider session id, so the next prompt
/// resumes it (`close_session` writes `closed`, which admission accepts).
pub(crate) const SESSION_IDLE_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// How long background work keeps an otherwise idle process (23 December 2026, the
/// limit T3 Code uses). A forgotten dev server must not hold memory for days.
pub(crate) const BACKGROUND_WORK_LIMIT: std::time::Duration = std::time::Duration::from_secs(4 * 60 * 60);

/// Whether closing this conversation's process would end work it still owes.
pub(crate) async fn holds_background_work(st: &AppState, id: &str) -> bool {
    let Some(active) = st.sessions.lock().await.get(id).cloned() else { return false };
    active.adapter.holds_background_work(&active.handle.session_id).await
}

/// How often the idle sweep runs. This one is a clock, not a poll of a writer:
/// nothing tells the daemon that an idle period has elapsed.
pub(crate) const SESSION_IDLE_SWEEP: std::time::Duration = std::time::Duration::from_secs(60);

/// Close the provider handle of every conversation that has had no turn for
/// `limit`. The conversation itself stays: only the process and its forwarder go.
pub(crate) async fn retire_idle_sessions(st: &AppState, limit: std::time::Duration) {
    let Ok(limit) = chrono::Duration::from_std(limit) else { return };
    let cutoff = (Utc::now() - limit).to_rfc3339_opts(SecondsFormat::Millis, true);
    retire_idle_sessions_before(st, &cutoff).await;
}

/// The same, with the cutoff given: a test passes a future instant so its own
/// row is certainly older, instead of racing the millisecond clock.
pub(crate) async fn retire_idle_sessions_before(st: &AppState, cutoff: &str) {
    let Ok(ids) = st.db.session_ids_idle_before(cutoff) else { return };
    let held_cutoff = (Utc::now() - chrono::Duration::from_std(BACKGROUND_WORK_LIMIT).unwrap_or_default()).to_rfc3339_opts(SecondsFormat::Millis, true);
    let past_limit = st.db.session_ids_idle_before(&held_cutoff).unwrap_or_default();
    for id in ids {
        // A conversation with no live handle is already what this leaves behind.
        if !st.sessions.lock().await.contains_key(&id) { continue; }
        if st.active_turns.lock().await.contains_key(&id) { continue; }
        if team::session_busy(st, &id).await { continue; }
        let held = holds_background_work(st, &id).await;
        if held && !past_limit.contains(&id) { continue; }
        let closed = close_if_idle(st, &id).await;
        if held && !matches!(&closed, Ok(answer) if answer["closed"] == false) {
            team::note(st, &id, "Work this employee left running in the background was stopped after four hours without a message. Ask for it again if you still need it.", json!({"kind":"background_released"})).await;
        }
    }
}

pub(crate) async fn idle_sweep_loop(st: AppState) {
    let mut interval = tokio::time::interval(SESSION_IDLE_SWEEP);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;
    loop {
        tokio::select! {
            _ = interval.tick() => {
                retire_idle_sessions(&st, SESSION_IDLE_LIMIT).await;
                crate::background_work::refresh_listed(&st).await;
            }
            _ = st.stopping.notified() => break,
        }
    }
}

/// How often an idle provider process is probed (10 December 2026, reliability
/// item 4). The probe is one free protocol request per idle conversation.
pub(crate) const LIVENESS_PROBE_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Retire a handle a probe found dead or wedged. The conversation keeps its
/// state and provider session, so the next prompt reopens it with resume. The
/// session gate and the live-turn check keep a turn that just started from
/// losing its process.
async fn retire_probed_session(st: &AppState, sid: &str, expected: &SessionHandle) {
    let gate = gate_for_session(st, sid).await;
    let removed = {
        let _guard = gate.lock().await;
        if st.active_turns.lock().await.contains_key(sid) || session_is_deleted(st, sid).await {
            None
        } else {
            let mut sessions = st.sessions.lock().await;
            let same = sessions.get(sid).is_some_and(|active| active.handle.session_id == expected.session_id);
            if same { sessions.remove(sid) } else { None }
        }
    };
    if let Some(active) = removed {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), active.adapter.close_session(&active.handle)).await;
    }
}

/// Probe every idle provider handle and retire the dead or unresponsive ones.
/// Codex and Claude answer a free protocol request (`thread/list`,
/// `get_context_usage`); an adapter with no such request answers `Unknown` and is
/// left alone, which is the honest result for the ACP agents.
pub(crate) async fn probe_idle_sessions(st: &AppState) {
    let handles: Vec<(String, Arc<dyn AgentAdapter>, SessionHandle)> = {
        let sessions = st.sessions.lock().await;
        sessions.iter().map(|(id, active)| (id.clone(), active.adapter.clone(), active.handle.clone())).collect()
    };
    for (sid, adapter, handle) in handles {
        if st.active_turns.lock().await.contains_key(&sid) { continue; }
        match adapter.liveness(&handle.session_id).await {
            Liveness::Dead => {
                crate::diagnostics::record_failure("provider_liveness", "dead");
                retire_probed_session(st, &sid, &handle).await;
            }
            Liveness::Unresponsive => {
                crate::diagnostics::record_failure("provider_liveness", "unresponsive");
                retire_probed_session(st, &sid, &handle).await;
            }
            Liveness::Alive | Liveness::Unknown => {}
        }
    }
}

pub(crate) async fn liveness_loop(st: AppState) {
    let mut interval = tokio::time::interval(LIVENESS_PROBE_EVERY);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;
    loop {
        tokio::select! {
            _ = interval.tick() => probe_idle_sessions(&st).await,
            _ = st.stopping.notified() => break,
        }
    }
}

/// Start a conversation's coding agent ahead of a message, so the first send is
/// instant. Returns at once. Side and automation conversations are never warmed,
/// and warming a third idle conversation closes the oldest warmed one.
pub(crate) async fn session_warm(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().filter(|id| !id.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?
        .to_owned();
    let row = st.db.session_detail(&sid).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    if row["archived"] == true { return Ok(json!({"warming":false,"active":false})); }
    machines::refuse_if_moved(st, &row)?;
    let provider = row["provider"].as_str().unwrap_or("");
    if matches!(row["link"]["kind"].as_str(), Some("side" | "automation")) { return Ok(json!({"warming":false,"active":false})); }
    let runtime_usable = st.runtimes.read().await.iter().any(|runtime| runtime["id"] == row["runtimeId"] && catalog::runtime_usable(runtime));
    if !runtime_usable || adapter_for(&st.adapters, provider).is_none() { return Ok(json!({"warming":false,"active":false})); }
    if st.sessions.lock().await.contains_key(&sid) { return Ok(json!({"warming":false,"active":true})); }
    if team::session_busy(st, &sid).await { return Ok(json!({"warming":false,"active":false})); }
    // Warm and remember; a third warmed conversation evicts the oldest idle one.
    let evicted = {
        let mut lru = st.warm_lru.lock().await;
        lru.retain(|id| id != &sid);
        lru.push(sid.clone());
        (lru.len() > WARM_MAX).then(|| lru.remove(0))
    };
    if let Some(oldest) = evicted {
        if !team::session_busy(st, &oldest).await {
            let _ = close_if_idle(st, &oldest).await;
        }
    }
    let state = st.clone();
    tokio::spawn(async move { let _ = activate_session(&state, &sid, Owner::Warm).await; });
    Ok(json!({"warming":true,"active":false}))
}

/// The facts both `session.model.plan` previews and `session.model.update`
/// acts on, read here once so the two RPCs can never disagree. `busy` has no
/// field of its own: it is `turn_active || !state_ready`, exactly the two
/// refusals the update already made.
pub(crate) struct SessionModelFacts {
    pub(crate) previous_model: Option<String>,
    pub(crate) model_changed: bool,
    pub(crate) turn_active: bool,
    pub(crate) state_ready: bool,
    pub(crate) locked: bool,
    pub(crate) has_history: bool,
    pub(crate) context_at_risk: bool,
}

pub(crate) async fn session_model_facts(st: &AppState, row: &Value, sid: &str, next_model: Option<&str>) -> Result<SessionModelFacts, DispatchError> {
    let previous = row["modelLock"].clone();
    let previous_model = if previous.is_object() {
        previous["model"].as_str().map(str::to_owned)
    } else {
        exec_options_for_session(st, row)?.model
    };
    let model_changed = previous_model.as_deref() != next_model;
    let turn_active = st.active_turns.lock().await.contains_key(sid);
    let state_ready = matches!(row["state"].as_str(), Some("idle" | "closed" | "error" | "completed"));
    let locked = row["agentId"].as_str().is_some_and(|agent_id| st.db.agent_get(agent_id).map(|agent| bot_is_locked(&agent)).unwrap_or(false));
    // Context exists when a provider session took prompts or the conversation
    // has anything said in it. A first model choice needs no warning.
    let had_provider_context = row["providerSessionId"].as_str().is_some_and(|id| !id.is_empty())
        || row["contextUsed"].as_i64().is_some_and(|used| used > 0)
        || row["contextModel"].as_str().is_some_and(|model| !model.is_empty());
    let has_history = had_provider_context || st.db.session_had_provider_turns(sid).unwrap_or(false) || st.db.session_has_user_messages(sid).unwrap_or(false);
    Ok(SessionModelFacts { previous_model, model_changed, turn_active, state_ready, locked, has_history, context_at_risk: model_changed && has_history })
}

/// Ask the provider's own adapter how it applies a changed model. An adapter
/// that is not installed cannot be proved to keep the session, so it keeps the
/// honest default: a fresh provider session.
pub(crate) fn model_switch_for(st: &AppState, provider: &str) -> ModelSwitch {
    adapter_for(&st.adapters, provider).map(|adapter| adapter.model_switch()).unwrap_or_default()
}

/// Whether this change carries on in the same provider session. Only a real
/// model change on a provider session the adapter proves it can keep counts;
/// everything else starts a fresh session and says so.
pub(crate) fn keeps_provider_session(st: &AppState, row: &Value, model_changed: bool) -> bool {
    model_changed
        && row["providerSessionId"].as_str().is_some_and(|id| !id.is_empty())
        && model_switch_for(st, row["provider"].as_str().unwrap_or("")) == ModelSwitch::KeepsSession
}

/// One plain sentence for the composer, one per honest outcome.
pub(crate) fn model_continuity_reason(provider: &str, continuity: &str, model_changed: bool) -> &'static str {
    match continuity {
        "kept" => match provider {
            "codex" => "Your next message asks Codex to continue this thread on the new model. If Codex cannot, that message fails with its reason and the model is not changed silently.",
            "claude" => "Your next message restarts Claude Code and asks it to resume this chat on the new model. If it cannot, that message fails with its reason and nothing falls back silently.",
            "opencode" => "Before your next message the agent is asked to switch this chat to the new model. If it refuses, that message is not sent and you see why.",
            _ => "Your next message asks this agent to carry on the chat with the new model. If it cannot, that message fails with its reason.",
        },
        "recap" => "This runtime cannot switch models inside a chat, so the new model starts a fresh session and is given a short summary of the conversation; it will not have the full working memory.",
        _ if !model_changed => "This conversation already uses this model.",
        _ => "There is no conversation context to lose, so the new model starts a fresh provider session.",
    }
}

pub(crate) async fn update_session_model(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().filter(|value| !value.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let gate = gate_for_session(st, sid).await;
    // Keep the per-session gate across catalog preflight and persistence. This
    // prevents a prompt from reserving a turn with stale thinking/model options.
    let _guard = gate.lock().await;
    if session_is_deleted(st, sid).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
    // The row and its context counters only: a change of effort, speed or model
    // must not read the transcript (2026-11-01).
    let row = st.db.session_execution_row(sid).map_err(|_| derr("not_found", "session not found", StatusCode::NOT_FOUND))?;
    // FIX39 item 13: a locked bot's conversation cannot change model, effort,
    // speed or permission either. P5 audit F1: plan mode is a per-conversation
    // work mode, not one of the locked settings, so a request that carries only
    // `planMode` (the Plan pill and "Approve plan") still passes.
    let touches_locked_settings = ["model", "thinking", "serviceTier", "approvalMode"].iter().any(|key| p.get(*key).is_some());
    // Omitted model/thinking keep the conversation's current values so speed
    // and permission changes can be sent on their own.
    let current = exec_options_for_session(st, &row)?;
    let model = match p.get("model") {
        None => current.model.clone(),
        Some(Value::Null) => return Err(derr("invalid_argument", "Choose a concrete model. Conversation model selections cannot be unset.", StatusCode::BAD_REQUEST)),
        Some(Value::String(value)) if !value.trim().is_empty() => Some(value.clone()),
        _ => return Err(derr("invalid_argument", "model must be a non-empty identifier or null", StatusCode::BAD_REQUEST)),
    };
    let thinking = match p.get("thinking") {
        None => current.thinking.clone(),
        Some(Value::Null) => None,
        Some(Value::String(value)) if !value.trim().is_empty() => Some(value.clone()),
        _ => return Err(derr("invalid_argument", "thinking must be a non-empty identifier or null", StatusCode::BAD_REQUEST)),
    };
    // Speed and permission mode are optional: an absent key keeps the
    // conversation's current pin, null returns it to the blob setting.
    let service_tier = match p.get("serviceTier") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if !value.trim().is_empty() => Some(Some(value.clone())),
        _ => return Err(derr("invalid_argument", "serviceTier must be a non-empty identifier or null", StatusCode::BAD_REQUEST)),
    };
    let plan_mode = match p.get("planMode") {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        _ => return Err(derr("invalid_argument", "planMode must be a boolean", StatusCode::BAD_REQUEST)),
    };
    let approval_mode = match p.get("approvalMode") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) if matches!(value.as_str(), "ask" | "auto" | "accept_edits" | "bypass") => Some(Some(value.clone())),
        _ => return Err(derr("invalid_argument", "approvalMode must be ask, auto, accept_edits, bypass or null", StatusCode::BAD_REQUEST)),
    };
    let facts = session_model_facts(st, &row, sid, model.as_deref()).await?;
    if facts.turn_active {
        return Err(derr("conflict", "model cannot change while a turn is active", StatusCode::CONFLICT));
    }
    if touches_locked_settings && facts.locked { return Err(locked_bot_error()); }
    if !facts.state_ready {
        return Err(derr("conflict", "model can only change between turns", StatusCode::CONFLICT));
    }
    // A stale composer is refused before anything is written. `expectedModel`
    // is the model the UI showed when the user chose; a mismatch means the
    // conversation changed elsewhere.
    match p.get("expectedModel") {
        None => {}
        Some(Value::Null) if facts.previous_model.is_some() => return Err(stale_model_error()),
        Some(Value::String(expected)) if facts.previous_model.as_deref() != Some(expected.as_str()) => return Err(stale_model_error()),
        Some(Value::String(_)) | Some(Value::Null) => {}
        Some(_) => return Err(derr("invalid_argument", "expectedModel must be a model identifier or null", StatusCode::BAD_REQUEST)),
    }
    let model_changed = facts.model_changed;
    // The adapter's own answer decides whether the provider session survives a
    // model change; without a saved provider session there is nothing to keep.
    let keeps_session = keeps_provider_session(st, &row, model_changed);
    let context_at_risk = facts.context_at_risk && !keeps_session;
    if context_at_risk && p["confirmModelChange"] != true {
        return Err(derr("confirmation_required", "This conversation already has context. Changing models starts a new provider session, so the new model begins without the working memory of this chat. Confirm to continue.", StatusCode::CONFLICT));
    }
    let runtime = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == row["runtimeId"]).cloned()
        .ok_or_else(|| derr("provider_unavailable", "runtime is not installed", StatusCode::BAD_GATEWAY))?;
    let mut options = exec_options_for_session(st, &row)?;
    options.model = model.clone();
    options.thinking = thinking.clone();
    let mut lock = json!({"model":options.model,"thinking":options.thinking});
    let previous = row["modelLock"].clone();
    // Workflow eligibility is captured per conversation at creation time.
    // Model, effort, and speed edits must not inherit a later global setting.
    if row["provider"] == "claude" {
        // A legacy lock has no opt-in record, so keep Claude's native default
        // for that existing conversation instead of inheriting today's global.
        let workflows = previous.get("enableWorkflows").and_then(Value::as_bool).unwrap_or(false);
        options.enable_workflows = workflows;
        lock["enableWorkflows"] = json!(workflows);
    }
    for key in ["serviceTier", "approvalMode", "planMode"] {
        if let Some(value) = previous.get(key) { lock[key] = value.clone(); }
    }
    if let Some(plan) = plan_mode {
        options.plan_mode = plan;
        if plan { lock["planMode"] = json!(true); } else if let Some(map) = lock.as_object_mut() { map.remove("planMode"); }
    }
    match service_tier.clone() {
        Some(Some(tier)) => { options.service_tier = Some(tier.clone()); lock["serviceTier"] = json!(tier); }
        Some(None) => {
            if let Some(map) = lock.as_object_mut() { map.remove("serviceTier"); }
            options.service_tier = exec_options_for_session(st, &json!({"agentId": row["agentId"]}))?.service_tier;
        }
        None => {}
    }
    // A pinned speed belongs to the previous model's catalog; a model change
    // without an explicit speed returns to the blob setting.
    if model_changed && service_tier.is_none() && lock.get("serviceTier").is_some() {
        if let Some(map) = lock.as_object_mut() { map.remove("serviceTier"); }
        options.service_tier = exec_options_for_session(st, &json!({"agentId": row["agentId"]}))?.service_tier;
    }
    if is_unattended(&row["link"]) {
        // An automation session's permission mode is fixed by the automation;
        // it can never be raised to bypass or lowered to ask from here.
        let plan = row["link"]["approvalMode"].as_str() == Some("plan");
        options.approval_mode = ApprovalMode::Auto;
        options.plan_mode = plan;
        lock["approvalMode"] = json!(if plan { "plan" } else { "auto" });
    } else {
        match approval_mode.clone() {
            Some(Some(mode)) => { options.approval_mode = parse_mode(&mode); lock["approvalMode"] = json!(mode); }
            Some(None) => {
                if let Some(map) = lock.as_object_mut() { map.remove("approvalMode"); }
                options.approval_mode = exec_options_for_session(st, &json!({"agentId": row["agentId"], "projectId": row["projectId"]}))?.approval_mode;
            }
            None => {}
        }
    }
    if let Some((_, error)) = preflight_exec_options(st, &runtime, row["provider"].as_str().unwrap_or(""), &options).await {
        return Err(error);
    }
    // A repeated identical request is a no-op: no provider id is cleared, no
    // reset is emitted and nothing is written when the lock already says this.
    let lock_changed = lock != previous;
    let updated = if lock_changed {
        // The lock and the provider-id clear are one transaction; a failure
        // leaves both at their old values instead of orphaning a provider handle.
        st.db.session_apply_model_change(sid, &lock, model_changed && !keeps_session).map_err(agent_error)?
    } else {
        st.db.session_event_summary(sid).map_err(agent_error)?
    };
    let active_to_close = if model_changed && !keeps_session { st.sessions.lock().await.remove(sid) } else { None };
    // The reset event is persisted before the summary so both the RPC result
    // and subsequent session.changed event report an unknown fresh context.
    // A provider that keeps its session loses nothing, so it gets neither.
    let updated = if model_changed && !keeps_session {
        st.emit("session.context.reset", json!({"sessionId":sid})).await;
        st.db.session_event_summary(sid).map_err(agent_error)?
    } else { updated };
    // FIX36 D3: a model change that starts a fresh provider session. For the
    // Manager that is still the same Manager, so its next prompt carries a
    // handover of its profile, playbook, workspace and pending work, and the
    // transcript says so. Ordinary bots keep the plain "fresh session" notice.
    if model_changed && !keeps_session {
        crate::knowledge::announce_model_change(st, sid).await;
    }
    if let Some(active) = active_to_close { let _ = active.adapter.close_session(&active.handle).await; }
    st.emit("session.changed", updated.clone()).await;
    // A model or effort change invalidates a pending automatic retry.
    if retry::cancel_pending(st, sid, retry::DeclineReason::Superseded, false).await {
        retry::work_stopped(st, sid, "retry_cancelled", "Its automatic retry was cancelled by a settings change.");
    }
    Ok(json!({"session":updated,"modelChanged":model_changed,"contextKept":model_changed && keeps_session}))
}

pub(crate) fn stale_model_error() -> DispatchError {
    derr("conflict", "This conversation's model changed elsewhere. Reload it and choose again.", StatusCode::CONFLICT)
}

/// Read-only preview of what a model change would do, allowed while a turn is
/// live so the composer can explain itself before the user commits. It reuses
/// the same facts and capability the update acts on and writes nothing.
pub(crate) async fn session_model_plan(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().filter(|value| !value.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    if session_is_deleted(st, sid).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
    let row = st.db.session_execution_row(sid).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    let next_model = p["model"].as_str().map(str::trim).filter(|model| !model.is_empty())
        .ok_or_else(|| derr("invalid_argument", "Choose a concrete model. Conversation model selections cannot be unset.", StatusCode::BAD_REQUEST))?;
    let facts = session_model_facts(st, &row, sid, Some(next_model)).await?;
    let provider = row["provider"].as_str().unwrap_or("").to_owned();
    let keeps_session = keeps_provider_session(st, &row, facts.model_changed);
    let continuity = if !facts.model_changed || !facts.has_history { "none" } else if keeps_session { "kept" } else { "recap" };
    Ok(json!({
        "ok": true,
        "sessionId": sid,
        "provider": provider,
        "currentModel": facts.previous_model,
        "nextModel": next_model,
        "modelChanged": facts.model_changed,
        "busy": facts.turn_active || !facts.state_ready,
        "locked": facts.locked,
        "contextAtRisk": facts.context_at_risk && !keeps_session,
        "continuity": continuity,
        "hasHistory": facts.has_history,
        "reason": model_continuity_reason(&provider, continuity, facts.model_changed),
    }))
}

/// FIX39 item 19: set (or clear) a conversation's own permission pin without
/// touching the model. Unlike `session.model.update` this is allowed while a
/// turn runs: the choice is stored and takes effect from the next turn. The
/// Manager's approved proposals use the same path.
pub(crate) async fn set_session_permissions(st: &AppState, p: Value) -> Result<Value, DispatchError> {
    let sid = p["sessionId"].as_str().filter(|value| !value.is_empty())
        .ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    if session_is_deleted(st, sid).await { return Err(derr("not_found", "session not found", StatusCode::NOT_FOUND)); }
    let row = st.db.session_execution_row(sid).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    let approval = match p.get("approvalMode") {
        Some(Value::Null) => None,
        Some(Value::String(value)) if matches!(value.as_str(), "ask" | "auto" | "accept_edits" | "bypass") => Some(value.clone()),
        _ => return Err(derr("invalid_argument", "approvalMode must be ask, auto, accept_edits, bypass or null", StatusCode::BAD_REQUEST)),
    };
    // An automation session's permission mode is fixed by the schedule.
    if is_unattended(&row["link"]) {
        return Err(derr("conflict", "A scheduled run's permission mode is fixed by the schedule.", StatusCode::CONFLICT));
    }
    // FIX39 item 13: a locked bot's conversation cannot change permission.
    if row["agentId"].as_str().is_some_and(|agent_id| st.db.agent_get(agent_id).map(|agent| bot_is_locked(&agent)).unwrap_or(false)) {
        return Err(locked_bot_error());
    }
    // P5 audit F3: clearing a pin on a conversation that has no lock must not
    // create one. Adding a lock would freeze today's model and effort and would
    // drop Claude's dynamic-workflow record, silently turning Ultracode off.
    if approval.is_none() && !row["modelLock"].is_object() {
        let updated = st.db.session_event_summary(sid).map_err(agent_error)?;
        return Ok(json!({"session": updated}));
    }
    // The stored lock must always carry model and thinking; keep them when they
    // are already pinned, otherwise write the effective values. The owner is
    // the one choosing here, so no manager mark is kept.
    let lock = conversation_lock_for(st, &row, approval.as_deref(), None)?;
    let _ = st.db.set_session_model_lock(sid, &lock).map_err(agent_error)?;
    let updated = st.db.session_event_summary(sid).map_err(agent_error)?;
    st.emit("session.changed", updated.clone()).await;
    Ok(json!({"session": updated}))
}
