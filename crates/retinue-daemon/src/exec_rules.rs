//! Adapters, permission modes, model catalogs and the run options a conversation may use.
//! Moved out of `main.rs` on 29 November 2026 with no logic change.

use super::*;

pub(crate) fn runtime_from(v: &Value) -> RuntimeSpec {
    RuntimeSpec {
        runtime_id: v["id"].as_str().unwrap_or("").into(),
        provider: v["provider"].as_str().unwrap_or("").into(),
        executable: PathBuf::from(v["executablePath"].as_str().unwrap_or("")),
        args: v["launchArgs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        cwd: None,
    }
}

pub(crate) fn validate_spawn_target(runtime: &RuntimeSpec) -> Result<(), DispatchError> {
    if runtime.executable.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("ps1")) {
        return Err(derr("invalid_argument", "runtime executable must resolve to a native executable", StatusCode::BAD_REQUEST));
    }
    if runtime.args.iter().any(|argument| argument.contains('\0')) {
        return Err(derr("invalid_argument", "stored launch arguments are invalid", StatusCode::BAD_REQUEST));
    }
    if runtime.args.is_empty() {
        return Ok(());
    }
    let is_node = runtime.executable.file_stem().is_some_and(|name| {
        name.to_string_lossy().eq_ignore_ascii_case("node")
    });
    let script = runtime.args.len() == 1
        && PathBuf::from(&runtime.args[0]).is_file()
        && PathBuf::from(&runtime.args[0]).extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("js") || extension.eq_ignore_ascii_case("cjs")
        });
    if is_node && script {
        Ok(())
    } else {
        Err(derr("invalid_argument", "stored launch arguments are outside the runtime allowlist", StatusCode::BAD_REQUEST))
    }
}
pub(crate) fn adapter_for(a: &Adapters, provider: &str) -> Option<Arc<dyn AgentAdapter>> {
    match provider {
        "codex" => Some(a.codex.clone()),
        "claude" => Some(a.claude.clone()),
        // OpenCode and every table provider run the same ACP adapter.
        p if retinue_runtime::is_acp_provider(p) => Some(a.acp.clone()),
        _ => None,
    }
}
/// Claude dynamic workflows (and therefore Ultracode) are on for new sessions
/// unless the owner explicitly turns them off. An unset or non-boolean setting
/// means on; only an explicit `false` disables them.
pub(crate) fn claude_workflows_enabled(settings: &Value) -> bool { settings["claude.enableWorkflows"] != false }

/// FIX39 item 18 (owner decision of 18 October 2026): the global limit on turns
/// running at once — the setting "Bots working at once", default 4, range 1–16.
/// There is no per-bot cap any more: one bot may run many conversations.
/// A session whose run starts without the owner present: an automation, or a task that a schedule started.
/// It keeps the unattended rails (never bypass, unclassified permissions denied, questions dismissed).
/// A teammate's side conversation is read-only for the owner, except a sub-bot's
/// (Phase 8): the owner can read it, message it and stop it.
/// A group member's own conversation is the same kind of private work record as
/// a side conversation: the owner can read it, stop it and answer its cards, but
/// cannot type into it; only the group's own dispatch starts its turns.
pub(crate) fn is_read_only_side(link: &Value) -> bool { link["kind"] == "group" || (link["kind"] == "side" && link["subbot"] != true) }
pub(crate) fn is_unattended(link: &Value) -> bool { link["kind"] == "automation" || (link["kind"] == "task" && link["unattended"] == true) }
pub(crate) fn global_concurrency_limit(st: &AppState) -> i64 {
    st.db.settings().ok().and_then(|settings| settings["concurrency.botsAtOnce"].as_i64()).unwrap_or(4).clamp(1, 16)
}
pub(crate) fn exec_options_for_session(st:&AppState,session:&Value)->Result<ExecOptions,DispatchError>{
    let default=st.db.default_approval_mode().map_err(agent_error)?;
    // Phase 1: the conversation's project may set a permission mode. Order: conversation pin
    // (below), the project's mode, the bot's mode, the default.
    let project_mode=session["projectId"].as_str().and_then(|id|st.db.project_get(id).ok()).and_then(|project|crate::shared_settings::effective_overrides(st,&project)["approvalMode"].as_str().map(str::to_owned));
    let mut options = if let Some(agent_id)=session["agentId"].as_str() {
        let a=st.db.agent_get(agent_id).map_err(agent_error)?;
        let mut env: std::collections::BTreeMap<String,String>=a["customEnv"].as_object().map(|o|o.iter().filter_map(|(k,v)|v.as_str().map(|s|(k.clone(),s.to_owned()))).collect()).unwrap_or_default();
        let mut trusted_env=std::collections::BTreeSet::new();
        // Phase 5: a bot on a named account gets that account's environment, so
        // its provider process reads that folder. `options.env` is part of the
        // shared-process key in the Codex and ACP adapters, so two bots on
        // different accounts never share one process.
        if let Some(account)=a["accountId"].as_str().and_then(|id|st.db.account_get(id).ok().flatten()){
            if let (Some(provider),Some(dir))=(account["provider"].as_str(),st.team.data_dir.lock().ok().and_then(|d|d.clone())){
                if let Some(folder)=accounts::account_folder(&dir,account["id"].as_str().unwrap_or("")){for (name,value) in accounts::account_environment(provider,&folder){trusted_env.insert(name.clone());env.insert(name,value);}}
            }
        }
        let mode=project_mode.as_deref().or(a["approvalMode"].as_str()).unwrap_or(&default);
        ExecOptions{plan_mode:false,mcp_servers:Vec::new(),approval_mode:parse_mode(mode),model:a["model"].as_str().map(str::to_owned),thinking:a["thinking"].as_str().map(str::to_owned),service_tier:a["serviceTier"].as_str().map(str::to_owned),enable_workflows:session["provider"]=="claude"&&st.db.settings().map(|settings|claude_workflows_enabled(&settings)).unwrap_or(true),instructions:a["instructions"].as_str().filter(|s|!s.trim().is_empty()).map(str::to_owned),extra_args:a["customArgs"].as_array().map(|v|v.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default(),env,trusted_env,max_concurrency:a["maxConcurrency"].as_u64().unwrap_or(1) as u32}
    } else { ExecOptions{approval_mode:parse_mode(project_mode.as_deref().unwrap_or(&default)),max_concurrency:4,..ExecOptions::default()} };
    if let Some(lock) = session["modelLock"].as_object() {
        // Presence of the lock object is significant: explicit null means the
        // session intentionally uses its provider default and must not follow
        // later changes to the mutable blob model/effort fields.
        options.model = lock.get("model").and_then(Value::as_str).map(str::to_owned);
        options.thinking = lock.get("thinking").and_then(Value::as_str).map(str::to_owned);
        // Speed and permission mode are optional lock members: absent keys
        // keep following the blob, explicit values pin this conversation.
        if let Some(tier) = lock.get("serviceTier") { options.service_tier = tier.as_str().map(str::to_owned); }
        if let Some(mode) = lock.get("approvalMode").and_then(Value::as_str) { options.approval_mode = parse_mode(mode); }
        options.plan_mode = lock.get("planMode").and_then(Value::as_bool).unwrap_or(false);
        options.enable_workflows = lock.get("enableWorkflows").and_then(Value::as_bool).unwrap_or(false);
    }
    // Unattended rail: an automation session is always plan or auto, regardless
    // of the blob, its lock or the global default. This also holds across
    // restarts and `session.model.update` because both rebuild options here.
    if is_unattended(&session["link"]) {
        // `plan` is plan mode over an auto permission policy; the provider is
        // never asked to bypass. Unclassified permission requests are denied.
        options.approval_mode = ApprovalMode::Auto;
        options.plan_mode = session["link"]["approvalMode"].as_str() == Some("plan");
        options.enable_workflows = false;
    }
    // 14 December 2026: a turn in a group never runs in Full access, even when the
    // bot, its project or the conversation lock says `bypass` or a default says so.
    // Group turns always run at Auto; the owner's own switch is per conversation.
    if session["link"]["kind"] == "group" {
        options.approval_mode = ApprovalMode::Auto;
    }
    if let Some(session_id) = session["id"].as_str() {
        let folder = session["projectPath"].as_str().filter(|path| !path.is_empty()).map(PathBuf::from);
        team::attach(st, session_id, session["agentId"].as_str(), &session["link"], folder.as_deref(), session["projectId"].as_str(), &mut options);
    }
    Ok(options)
}

/// The mode a conversation's turns run in, through the resolver the turn itself
/// uses (the conversation's pin, its project, its bot, the default, and the
/// unattended rail). The computer's input tools read it, so a conversation in
/// Full access never gets them (`AGENTS.md`, 14 November 2026). An unreadable
/// conversation is treated as `ask`, the mode that keeps asking.
pub(crate) fn approval_mode_for_session(st: &AppState, session: &Value) -> ApprovalMode {
    exec_options_for_session(st, session).map(|options| options.approval_mode).unwrap_or(ApprovalMode::Ask)
}

/// FIX39 item 19 / P5 audit F3: the conversation's own lock, written when the
/// owner pins a permission for one conversation (or approves the Manager's
/// proposal for it). The daemon requires `model` and `thinking` to be present,
/// so they come from the conversation's effective options; Claude's dynamic
/// workflow eligibility and the effective speed and plan mode ride along, so
/// pinning a permission changes nothing else about the conversation. A lock
/// that already exists is kept as is. `set_by` records who chose the mode
/// (`"manager"` for an approved proposal) so the side-conversation pill can say
/// so; `None` clears the mark, including when the mode itself is cleared.
pub(crate) fn conversation_lock_for(st: &AppState, row: &Value, approval_mode: Option<&str>, set_by: Option<&str>) -> Result<Value, DispatchError> {
    let mut lock = if row["modelLock"].get("model").is_some() && row["modelLock"].get("thinking").is_some() {
        row["modelLock"].clone()
    } else {
        let current = exec_options_for_session(st, row)?;
        let mut fresh = json!({"model": current.model, "thinking": current.thinking});
        if row["provider"] == "claude" { fresh["enableWorkflows"] = json!(current.enable_workflows); }
        if let Some(tier) = current.service_tier.clone() { fresh["serviceTier"] = json!(tier); }
        if current.plan_mode { fresh["planMode"] = json!(true); }
        fresh
    };
    let map = lock.as_object_mut().ok_or_else(|| derr("invalid_argument", "this conversation's settings are invalid", StatusCode::BAD_REQUEST))?;
    match approval_mode {
        Some(mode) => {
            map.insert("approvalMode".into(), json!(mode));
            match set_by { Some(source) => { map.insert("approvalModeSource".into(), json!(source)); } None => { map.remove("approvalModeSource"); } }
        }
        None => { map.remove("approvalMode"); map.remove("approvalModeSource"); }
    }
    Ok(lock)
}

pub(crate) async fn resolve_session_model_lock(
    st: &AppState,
    runtime: &Value,
    mut options: ExecOptions,
) -> (ExecOptions, Value) {
    let catalog = if options.model.is_none() || options.thinking.is_none() {
        catalog::get(st, runtime, None, None, catalog::Mode::Execution).await.ok().flatten()
            .map(|served| served.value)
            .filter(|catalog| catalog["validated"] == true && catalog["fallback"] != true)
    } else { None };
    if let Some(catalog) = catalog {
        let models = catalog["models"].as_array().cloned().unwrap_or_default();
        if options.model.is_none() {
            options.model = preferred_catalog_model(runtime["provider"].as_str().unwrap_or(""), &models).and_then(|model| model["id"].as_str()).map(str::to_owned);
        }
        if options.thinking.is_none() {
            options.thinking = models.iter()
                .find(|model| model["id"].as_str() == options.model.as_deref())
                .and_then(|model| model["defaultThinking"].as_str())
                .map(str::to_owned);
        }
    }
    let lock = json!({"model":options.model.clone(),"thinking":options.thinking.clone(),"enableWorkflows":options.enable_workflows});
    // Clone the normalized lock into the saved execution options so launch,
    // resume and later turns all use precisely the same session choice.
    options.model = lock["model"].as_str().map(str::to_owned);
    options.thinking = lock["thinking"].as_str().map(str::to_owned);
    (options, lock)
}
/// Phase 1: the catalog entry of the model a project names for `provider`, or `None` when the
/// project has none or the provider's cached catalog does not offer it (never an error).
pub(crate) async fn project_model_override(st: &AppState, runtime: &Value, provider: &str, project_id: Option<&str>) -> Option<Value> {
    let project = st.db.project_get(project_id?).ok()?;
    let wanted = project["overrides"]["models"][provider].as_str().filter(|id| !id.is_empty())?.to_owned();
    let served = catalog::get(st, runtime, None, None, catalog::Mode::Execution).await.ok().flatten()?;
    if served.value["validated"] != true || served.value["fallback"] == true { return None; }
    served.value["models"].as_array()?.iter().find(|model| model["id"].as_str() == Some(wanted.as_str())).cloned()
}
const TEAM_TOOL_NAMES: &[&str] = &[
    "list_blobs",
    "message_blob",
    "list_conversations",
    "search_history",
    "memory_search",
    "memory_get",
    "memory_write",
    "memory_update",
    "memory_forget",
    "list_skills",
    "load_skill",
    "read_skill_file",
    "save_skill",
    "patch_skill",
    "list_projects",
    "update_blob",
    "update_project",
    "read_blob",
    "read_project",
    "read_conversation",
    "set_working_note",
    "update_todos",
    "search_docs",
    "read_doc",
    "ui_guide",
    "schedule_task",
    "list_my_schedules",
    "check_back",
    "list_models",
    "spawn_subbots",
    "list_presets",
    "project_status",
];

pub(crate) fn permission_tool_name(raw: &Value) -> Option<&str> {
    if raw["params"]["toolCall"]["kind"].as_str() == Some("execute")
        || raw["toolCall"]["kind"].as_str() == Some("execute")
    {
        return None;
    }
    fn from(object: &Value) -> Option<&str> {
        object
            .get("tool_name")
            .or_else(|| object.get("toolName"))
            .or_else(|| object.get("name"))
            .or_else(|| object.get("tool"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    }
    fn tool_call(object: &Value) -> Option<&str> {
        from(object).or_else(|| {
            object
                .get("_meta")
                .and_then(|meta| meta.get("opencode/tool"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
        })
    }
    from(&raw["request"])
        .or_else(|| tool_call(&raw["params"]["toolCall"]))
        .or_else(|| tool_call(&raw["toolCall"]))
        .or_else(|| from(&raw["params"]["item"]))
        .or_else(|| from(&raw["params"]))
        .or_else(|| from(raw))
}

fn valid_mcp_tool_suffix(rest: &str) -> bool {
    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Retinue's own MCP tools (list_blobs, list_conversations, message_blob, etc.)
/// are app-owned and safe. Inspects only structured tool-name fields, never
/// command strings, titles or tool arguments.
pub(crate) fn is_team_tool_permission(raw: &Value) -> bool {
    let Some(name) = permission_tool_name(raw) else {
        return false;
    };
    if let Some(rest) = name.strip_prefix("mcp__retinue__") {
        return valid_mcp_tool_suffix(rest);
    }
    let suffix = name
        .strip_prefix("mcp_retinue_")
        .or_else(|| name.strip_prefix("retinue__"))
        .or_else(|| name.strip_prefix("retinue_"));
    suffix.is_some_and(|tool| TEAM_TOOL_NAMES.contains(&tool))
}
pub(crate) fn parse_mode(s:&str)->ApprovalMode{match s{"auto"=>ApprovalMode::Auto,"accept_edits"=>ApprovalMode::AcceptEdits,"bypass"=>ApprovalMode::Bypass,_=>ApprovalMode::Ask}}
pub(crate) fn provider_mode(provider:&str)->&'static str{match provider{"claude"=>"bypassPermissions","codex"=>"never",_=>"daemon_allow_all"}}
pub(crate) fn normalized_permission(provider:&str,raw:&Value)->(String,Value){
    let name=raw["request"]["tool_name"].as_str().or_else(||raw["params"]["toolCall"]["kind"].as_str()).or_else(||raw["toolCall"]["kind"].as_str()).unwrap_or("");
    let mut body=if provider=="claude"&&!raw["request"]["input"].is_null(){raw["request"]["input"].clone()}else if !raw["params"]["toolCall"].is_null(){raw["params"]["toolCall"].clone()}else{raw.clone()};
    if let Some(s)=body.as_str(){if let Ok(parsed)=serde_json::from_str::<Value>(s){body=parsed}}
    let mut kind=name.to_ascii_lowercase().replace(['-','_',' '],"");
    if kind.is_empty(){let title=raw["params"]["toolCall"]["title"].as_str().or_else(||raw["toolCall"]["title"].as_str()).unwrap_or("").to_ascii_lowercase();if title.contains("command")||title.contains("shell")||title.contains("terminal"){kind="shell".into();}}
    kind=match kind.as_str(){"bash"|"shell"|"terminal"|"command"=>"shell".into(),"read"|"glob"|"grep"|"ls"|"list"|"search"=>kind,"notebookread"=>"notebook_read".into(),"edit"|"write"=>kind,"notebookedit"=>"edit".into(),_=>"unknown".into()};
    (kind,body)
}
/// Every path-like value in a permission request, first one first. The classifier
/// walks the same keys, so a remembered edit rule names the file that was judged.
pub(crate) fn permission_paths(value:&Value)->Vec<String>{
    let mut out=Vec::new();
    fn collect(value:&Value,out:&mut Vec<String>){
        match value{
            Value::Object(map)=>for(key,child)in map{if ["path","file_path","filePath","target","uri"].contains(&key.as_str()){if let Some(path)=child.as_str(){out.push(path.to_owned());}}else{collect(child,out);}},
            Value::Array(values)=>for child in values{collect(child,out);},
            _=>{}
        }
    }
    collect(value,&mut out);
    out
}
/// One path as the project sees it: relative when it is inside the project folder,
/// otherwise the absolute path with forward slashes. Windows compares the prefix
/// without case, so `C:\Work` and `c:\work` name one folder.
pub(crate) fn project_relative(project:&Path,path:&str)->String{
    let raw=PathBuf::from(path);
    let joined=if raw.is_absolute(){raw}else{project.join(&raw)};
    let project=project.canonicalize().unwrap_or_else(|_|project.to_path_buf());
    let full=joined.canonicalize().unwrap_or(joined);
    if let Ok(rest)=full.strip_prefix(&project){return rest.to_string_lossy().replace('\\',"/");}
    let wanted=project.to_string_lossy().replace('\\',"/").to_ascii_lowercase();
    let text=full.to_string_lossy().replace('\\',"/");
    match text.to_ascii_lowercase().strip_prefix(&wanted){Some(rest)if rest.starts_with('/')=>rest.trim_start_matches('/').to_owned(),_=>text}
}
/// The exact target a remembered rule matches: the whole command for a command,
/// the project-relative path for a file edit or write, and the tool name otherwise
/// (wave 12, part A).
pub(crate) fn permission_match_key(kind:&str,body:&Value,project:&Path)->String{
    let kind=kind.to_ascii_lowercase();
    if ["shell","bash","command","terminal"].contains(&kind.as_str()){
        return body.get("command").and_then(Value::as_str).or_else(||body.get("rawInput").and_then(Value::as_str)).or_else(||body["toolCall"]["rawInput"].as_str()).or_else(||body["params"]["toolCall"]["rawInput"].as_str()).or_else(||body.as_str()).unwrap_or("").trim().to_owned();
    }
    if ["read","glob","grep","ls","list","search","notebook_read","edit","write","file_edit","file_write"].contains(&kind.as_str()){
        if let Some(path)=permission_paths(body).into_iter().next(){return project_relative(project,&path);}
    }
    kind
}
/// The sentence a saved rule carries, for the card and for Settings.
pub(crate) fn permission_rule_label(kind:&str,match_key:&str)->String{
    let kind=kind.to_ascii_lowercase();
    let target=match_key.chars().take(120).collect::<String>();
    match kind.as_str(){
        "shell"|"bash"|"command"|"terminal"=>format!("Run `{target}`"),
        "edit"|"write"|"file_edit"|"file_write"|"notebookedit"=>format!("Edit `{target}`"),
        "read"|"glob"|"grep"|"ls"|"list"|"search"|"notebook_read"=>format!("Read `{target}`"),
        _=>format!("Use `{target}`"),
    }
}
pub(crate) async fn emit_codex_startup_rejections(st:&AppState,session_id:&str,agent_id:Option<&str>,runtime_id:&str,options:&ExecOptions){
    for (setting,requested) in [("model",options.model.as_ref()),("thinking",options.thinking.as_ref()),("serviceTier",options.service_tier.as_ref()),("instructions",options.instructions.as_ref())] {
        if requested.is_some(){st.emit("exec.options.rejected",json!({"sessionId":session_id,"agentId":agent_id,"runtimeId":runtime_id,"setting":setting,"code":"provider_rejected","reason":"Codex app-server rejected the requested startup settings before prompt delivery."})).await;}
    }
}
pub(crate) async fn active_for_agent(st:&AppState,agent_id:&str)->u32{
    let sessions=st.active_turns.lock().await.keys().cloned().collect::<Vec<_>>();let mut n=0;
    for sid in sessions{if st.db.session_detail(&sid).is_ok_and(|v|v["agentId"]==agent_id){n+=1;}}n
}
pub(crate) fn session_catalog_probe(session: &Value) -> (bool, Option<String>) {
    let enabled = session["provider"] == "claude" && session["modelLock"]["enableWorkflows"] == true;
    let model = session["modelLock"]["model"].as_str().map(str::to_owned);
    (enabled, model)
}
pub(crate) fn normalized_catalog_model_hint(provider: &str, hint: Option<String>) -> Option<String> {
    let value = hint?;
    if provider == "claude" && ["default", "recommended", "default (recommended)", "provider default"].contains(&value.trim().to_ascii_lowercase().as_str()) {
        Some("sonnet".into())
    } else { Some(value) }
}
pub(crate) fn provider_display_name(provider: &str) -> &'static str { retinue_runtime::provider_display_name(provider) }

pub(crate) fn preferred_catalog_model<'a>(provider: &str, models: &'a [Value]) -> Option<&'a Value> {
    let normalized = models.iter().filter_map(|model| serde_json::from_value::<retinue_agent_core::ModelInfo>(model.clone()).ok()).collect::<Vec<_>>();
    let id = model_presentation::preferred_initial_model(provider, &normalized)?.id.as_str();
    models.iter().find(|model| model["id"].as_str() == Some(id))
}

pub(crate) fn legacy_model_alias_target<'a>(provider: &str, value: &str, models: &'a [Value]) -> Option<&'a Value> {
    let key = value.trim().to_ascii_lowercase();
    if ["default", "recommended", "default (recommended)", "provider default"].contains(&key.as_str()) {
        return preferred_catalog_model(provider, models);
    }
    match provider {
        "claude" if ["sonnet", "opus", "haiku", "fable"].contains(&key.as_str()) => {
            let prefix = format!("claude-{key}-");
            models.iter().find(|model| model["id"].as_str().is_some_and(|id| id.to_ascii_lowercase().starts_with(&prefix)))
        }
        "codex" if key.strip_prefix("gpt-").is_some_and(|version| !version.is_empty() && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.')) => models.iter().find(|model| model["id"].as_str().is_some_and(|id| id.starts_with(&format!("{key}-")))),
        "opencode" if !key.contains('/') => { let target = format!("opencode/{key}"); models.iter().find(|model| model["id"].as_str() == Some(target.as_str())) },
        _ => None,
    }
}

pub(crate) fn normalize_model_fields(provider: &str, current: &Value, catalog: &Value) -> Option<Value> {
    if catalog["validated"] != true || catalog["fallback"] == true { return None; }
    let models = catalog["models"].as_array()?;
    let current_id = current["model"].as_str();
    let target = if let Some(id) = current_id {
        models.iter().find(|model| model["id"].as_str() == Some(id))
            .or_else(|| legacy_model_alias_target(provider, id, models))?
    } else {
        preferred_catalog_model(provider, models)?
    };
    let model = target["id"].as_str()?;
    let supported = target["supportedThinking"].as_array().map(|levels| levels.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default();
    let current_effort = current["thinking"].as_str();
    let effort = if supported.is_empty() { None }
        else if current_effort.is_some_and(|effort| supported.contains(&effort)) { current_effort }
        else { target["defaultThinking"].as_str().filter(|effort| supported.contains(effort)) };
    let tier_supported = |tier: &str| target["serviceTiers"].as_array().is_some_and(|tiers| tiers.iter().any(|candidate| candidate["id"] == tier));
    let current_tier = current["serviceTier"].as_str().filter(|tier| tier_supported(tier));
    if current_id == Some(model) && current["thinking"].as_str() == effort && current["serviceTier"].as_str() == current_tier { return None; }
    Some(json!({"model":model,"thinking":effort,"serviceTier":current_tier}))
}

pub(crate) fn normalize_legacy_session_model_lock(provider: &str, lock: &Value, catalog: &Value) -> Option<Value> {
    if !lock.is_object() || catalog["validated"] != true || catalog["fallback"] == true { return None; }
    let models = catalog["models"].as_array()?;
    if lock["model"].as_str().is_some_and(|id| models.iter().any(|model| model["id"] == id)) { return None; }
    let normalized = normalize_model_fields(provider, lock, catalog)?;
    let mut migrated = lock.clone();
    migrated["model"] = normalized["model"].clone();
    migrated["thinking"] = normalized["thinking"].clone();
    if lock.get("serviceTier").is_some() {
        match normalized["serviceTier"].as_str() {
            Some(tier) => migrated["serviceTier"] = json!(tier),
            None => { migrated.as_object_mut()?.remove("serviceTier"); }
        }
    }
    Some(migrated)
}

pub(crate) async fn migrate_legacy_agent_models(st: &AppState, runtime_id: &str, catalog: &Value) -> Result<(), DispatchError> {
    if catalog["validated"] != true || catalog["fallback"] == true { return Ok(()); }
    let provider = catalog["provider"].as_str().unwrap_or("");
    let agents = st.db.agent_list(true, Some(runtime_id)).map_err(agent_error)?;
    for agent in agents {
        // FIX39 item 13: a locked bot keeps its own model, even a legacy alias.
        if bot_is_locked(&agent) { continue; }
        let Some(fields) = normalize_model_fields(provider, &agent, catalog) else { continue; };
        if let Ok((_updated, events)) = st.db.agent_update(agent["id"].as_str().unwrap_or(""), &fields) {
            st.broadcast_persisted(events);
        }
    }
    Ok(())
}

pub(crate) async fn runtime_models(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = p["runtimeId"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| derr("invalid_argument", "runtimeId is required", StatusCode::BAD_REQUEST))?;
    let refresh = p.get("refresh").map(|v| v.as_bool().ok_or_else(|| derr("invalid_argument", "refresh must be a boolean", StatusCode::BAD_REQUEST))).transpose()?.unwrap_or(false);
    let runtime = st.runtimes.read().await.iter().find(|r| r["id"] == id).cloned().ok_or_else(|| derr("not_found", "runtime not found", StatusCode::NOT_FOUND))?;
    let mut workflow_override = None;
    let mut model_hint = p.get("model").and_then(Value::as_str).map(str::to_owned);
    if let Some(session_id) = p.get("sessionId").and_then(Value::as_str) {
        let session = st.db.session_detail(session_id).map_err(agent_error)?;
        if session["runtimeId"] != id { return Err(derr("invalid_argument", "sessionId does not belong to runtimeId", StatusCode::BAD_REQUEST)); }
        let (session_workflows, session_model) = session_catalog_probe(&session);
        workflow_override = Some(session_workflows);
        if model_hint.is_none() {
            model_hint = session_model.or_else(|| {
                session["agentId"].as_str().and_then(|agent_id| st.db.agent_get(agent_id).ok()).and_then(|agent| agent["model"].as_str().map(str::to_owned))
            });
        }
    }
    model_hint = normalized_catalog_model_hint(runtime["provider"].as_str().unwrap_or(""), model_hint);
    if model_hint.as_deref().is_some_and(|model| model.trim().is_empty() || model.len() > 256 || model.chars().any(char::is_control)) {
        return Err(derr("invalid_argument", "model must be a valid model identifier", StatusCode::BAD_REQUEST));
    }
    let mode = if refresh { catalog::Mode::Refresh } else { catalog::Mode::Window };
    let served = catalog::get(st, &runtime, workflow_override, model_hint.as_deref(), mode).await?
        .ok_or_else(|| derr("unsupported", "model catalogs are unsupported for this runtime", StatusCode::BAD_REQUEST))?;
    let mut catalog = served.value;
    catalog["stale"] = json!(served.stale);
    catalog["cachedAt"] = json!(served.cached_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    if p.get("sessionId").is_none() { migrate_legacy_agent_models(st, id, &catalog).await?; }
    // Phase 5: the owner's own model names join the catalog, after its own.
    custom_models::append_to(st, &mut catalog, runtime["provider"].as_str().unwrap_or(""));
    // Wave 2: what each model costs, and whether it failed lately. An unknown
    // price stays null, which the window shows as unknown.
    model_cues::apply(st, runtime["provider"].as_str().unwrap_or(""), &mut catalog);
    // 10 December 2026: models the owner switched off (Settings › Models) stay
    // in the catalogue — Settings lists them, and a bot already on one keeps
    // working — and each named row is marked for pickers to leave out.
    let settings = st.db.settings().map_err(agent_error)?;
    catalog::mark_hidden(&mut catalog, runtime["provider"].as_str().unwrap_or(""), &hidden_models(&settings));
    Ok(catalog)
}
pub(crate) async fn validate_agent_catalog(st: &AppState, runtime_id: &str, value: &Value) -> Result<(), DispatchError> {
    validate_agent_catalog_against(st, runtime_id, value, None).await
}

/// The shared body of [`validate_agent_catalog`]. `known` is a catalog the
/// caller has already read: the save path passes the cached one so a save never
/// starts a probe and never reads the same catalog twice under two keys. `None`
/// asks for a fresh one, which is what creating a bot and the Manager's
/// proposals still do. When no catalog is known the values are accepted, which
/// is what a failed probe did before this change.
pub(crate) async fn validate_agent_catalog_against(st: &AppState, runtime_id: &str, value: &Value, known: Option<Value>) -> Result<(), DispatchError> {
    for key in ["model", "thinking", "serviceTier"] {
        if value.get(key).is_some_and(|v| v.is_string() && v.as_str().unwrap().is_empty()) { return Err(derr("invalid_argument", &format!("{key} must be a non-empty identifier"), StatusCode::BAD_REQUEST)); }
    }
    if value["customArgs"].as_array().is_some_and(|a| !a.is_empty()) { return Err(derr("invalid_argument", "customArgs must be empty", StatusCode::BAD_REQUEST)); }
    if let Some(env) = value["customEnv"].as_object() {
        const ALLOWED: [&str; 5] = ["LANG", "LC_ALL", "TZ", "NO_COLOR", "TERM"];
        for (key, val) in env {
            let upper = key.to_ascii_uppercase();
            let secret = ["TOKEN", "SECRET", "PASSWORD", "KEY", "AUTH", "CREDENTIAL", "COOKIE"].iter().any(|p| upper.contains(p));
            if secret || !ALLOWED.contains(&upper.as_str()) || val.as_str().is_none_or(|s| s.contains('\0')) { return Err(derr("invalid_argument", "customEnv contains an unsupported key or value", StatusCode::BAD_REQUEST)); }
        }
    }
    let runtime = st.runtimes.read().await.iter().find(|r| r["id"] == runtime_id).cloned().ok_or_else(|| derr("not_found", "runtime not found", StatusCode::NOT_FOUND))?;
    let catalog = match known {
        Some(catalog) => catalog,
        None => {
            let workflows = runtime["provider"] == "claude" && st.db.settings().map(|settings| claude_workflows_enabled(&settings)).unwrap_or(true);
            match catalog::get(st, &runtime, Some(workflows), value["model"].as_str(), catalog::Mode::Fresh).await { Ok(Some(served)) => served.value, _ => return Ok(()) }
        }
    };
    validate_option_values_against_catalog(value["model"].as_str(),value["thinking"].as_str(),value["serviceTier"].as_str(),Some(&catalog),runtime["provider"]=="codex")
}
/// The shared body of `agent.create`: normalize the requested model/effort
/// against the runtime catalog, validate it, persist the blob and broadcast the
/// normal creation events. `manager.ensure` (and the FIX36 D2 `propose_bot`
/// approval) reuse this so a bot created outside `agent.create` goes through
/// exactly the same path as the RPC.
/// A stock portrait (`photo-NN`) a look wears, or `None` for no photo or an own upload.
pub(crate) fn stock_photo(look: &Value) -> Option<&str> {
    look["photo"].as_str().filter(|photo| photo.starts_with("photo-"))
}

/// True when another existing employee (archived ones included) wears this stock
/// portrait. `except` is the employee being saved, which may keep its own.
pub(crate) fn stock_photo_taken(st: &AppState, photo: &str, except: Option<&str>) -> bool {
    st.db.agent_list(true, None).unwrap_or_default().iter().any(|agent| agent["id"].as_str() != except && stock_photo(&agent["look"]) == Some(photo))
}

pub(crate) fn photo_taken_error() -> DispatchError {
    derr("conflict", "Another employee already wears this photo. Change theirs first.", StatusCode::CONFLICT)
}

pub(crate) async fn agent_create_from_rpc(st: &AppState, mut fields: Value) -> Result<Value, DispatchError> {
    if let Some(photo) = stock_photo(&fields["look"]) {
        if stock_photo_taken(st, photo, None) { return Err(photo_taken_error()); }
    }
    // Owner-created bots start with Full access. This is an explicit value on
    // the new row only; existing bots and unattended automation policy keep
    // their current modes. Manager proposals supply their own restricted mode.
    if let Some(object) = fields.as_object_mut() {
        object.entry("approvalMode").or_insert_with(|| json!("bypass"));
    }
    let runtime_id = fields["runtimeId"].as_str().ok_or_else(|| derr("invalid_argument", "runtimeId is required", StatusCode::BAD_REQUEST))?.to_owned();
    // An optional provider that is switched off cannot be chosen for a new bot
    // (11 November 2026); a bot that already exists on one keeps it.
    provider_gate::refuse_off_runtime(st, &runtime_id).await?;
    // Phase 5: the account must exist and belong to this bot's provider.
    if let Some(account) = fields["accountId"].as_str() {
        accounts::check_bot_account(st, Some(account), Some(&runtime_id)).await?;
    }
    if let Some(runtime) = st.runtimes.read().await.iter().find(|runtime| runtime["id"] == runtime_id.as_str()).cloned() {
        if let Ok(Some(served)) = catalog::get(st, &runtime, None, None, catalog::Mode::Fresh).await {
            let catalog = served.value;
            if let Some(normalized) = normalize_model_fields(catalog["provider"].as_str().unwrap_or(""), &fields, &catalog) {
                if let (Some(target), Some(source)) = (fields.as_object_mut(), normalized.as_object()) {
                    for (key, value) in source { target.insert(key.clone(), value.clone()); }
                }
            }
        }
    }
    validate_agent_catalog(st, &runtime_id, &fields).await?;
    let (agent, events) = st.db.agent_create(&fields).map_err(agent_error)?;
    st.broadcast_persisted(events);
    Ok(agent)
}
pub(crate) fn validate_option_values_against_catalog(model_id:Option<&str>,thinking:Option<&str>,service_tier:Option<&str>,catalog:Option<&Value>,allow_standard_turn_tier:bool)->Result<(),DispatchError>{
    if service_tier==Some("fast")||(service_tier==Some("standard")&&!allow_standard_turn_tier){return Err(derr("invalid_argument","serviceTier must be a catalog tier id; standard speed is a per-turn default request",StatusCode::BAD_REQUEST));}
    let Some(catalog)=catalog.filter(|c|c["validated"]==true && c["fallback"]!=true)else{return Ok(())};
    let models=catalog["models"].as_array().ok_or_else(||derr("provider_error","runtime returned an invalid model catalog",StatusCode::BAD_GATEWAY))?;
    if model_id.is_none() { return Err(derr("invalid_argument", "Choose a concrete model from this coding agent's catalog.", StatusCode::BAD_REQUEST)); }
    let selected=if let Some(id)=model_id{Some(models.iter().find(|m|m["id"]==id).ok_or_else(||derr("invalid_argument","model is not available in this runtime catalog",StatusCode::BAD_REQUEST))?)}else{None};
    if let Some(effort) = thinking {
        let selected_efforts = selected
            .and_then(|model| model["supportedThinking"].as_array())
            .filter(|values| !values.is_empty());
        if let Some(values) = selected_efforts {
            if !values.iter().any(|value| value.as_str() == Some(effort)) {
                return Err(derr(
                    "invalid_argument",
                    "The selected model does not support this effort. Choose a listed effort or reset it to the model's default.",
                    StatusCode::BAD_REQUEST,
                ));
            }
        } else if selected.is_none() {
            let known_efforts = models
                .iter()
                .filter_map(|model| model["supportedThinking"].as_array())
                .filter(|values| !values.is_empty())
                .collect::<Vec<_>>();
            if !known_efforts.is_empty()
                && !known_efforts
                    .iter()
                    .any(|values| values.iter().any(|value| value.as_str() == Some(effort)))
            {
                return Err(derr(
                    "invalid_argument",
                    "thinking is not supported by the runtime catalog",
                    StatusCode::BAD_REQUEST,
                ));
            }
        }
    }
    if let Some(tier)=service_tier.filter(|tier|!(allow_standard_turn_tier&&*tier=="standard")){let supported=selected.map(|m|m["serviceTiers"].as_array().is_some_and(|a|a.iter().any(|v|v["id"]==tier))).unwrap_or_else(||models.iter().any(|m|m["serviceTiers"].as_array().is_some_and(|a|a.iter().any(|v|v["id"]==tier))));if !supported{return Err(derr("invalid_argument",if selected.is_some(){"serviceTier is not supported by the selected model"}else{"serviceTier is not supported by the runtime catalog"},StatusCode::BAD_REQUEST));}}
    Ok(())
}
pub(crate) const OPENCODE_PAID_ZEN_MESSAGE: &str = "This model bills OpenCode's pay-as-you-go credits, which Retinue doesn't use. Choose a free OpenCode Zen model or an OpenCode Go model.";
pub(crate) async fn validate_exec_catalog(st:&AppState,runtime:&Value,options:&ExecOptions)->Result<(),DispatchError>{
    for (name,value) in [("model",options.model.as_deref()),("thinking",options.thinking.as_deref()),("serviceTier",options.service_tier.as_deref())]{if value.is_some_and(str::is_empty){return Err(derr("invalid_argument",&format!("{name} must be a non-empty identifier"),StatusCode::BAD_REQUEST));}}
    // Never spend OpenCode's pay-as-you-go credits, even for a conversation
    // that kept a paid Zen model from before this rule (owner, 16 November 2026).
    if runtime["provider"]=="opencode" && options.model.as_deref().is_some_and(catalog::opencode_paid_zen_model) {
        return Err(derr("invalid_argument",OPENCODE_PAID_ZEN_MESSAGE,StatusCode::BAD_REQUEST));
    }
    let workflow_scope = (runtime["provider"] == "claude").then_some(options.enable_workflows);
    let catalog = catalog::get(st, runtime, workflow_scope, options.model.as_deref(), catalog::Mode::Execution).await.ok().flatten().map(|served| served.value);
    if options.model.is_none() && catalog.as_ref().is_some_and(|catalog| catalog["validated"] == true && catalog["fallback"] != true) {
        return Err(derr("invalid_argument", "Choose a concrete model before sending a prompt.", StatusCode::BAD_REQUEST));
    }
    if options.model.is_none()&&options.thinking.is_none()&&options.service_tier.is_none(){return Ok(())}
    validate_option_values_against_catalog(options.model.as_deref(),options.thinking.as_deref(),options.service_tier.as_deref(),catalog.as_ref(),runtime["provider"]=="codex")
}
pub(crate) async fn preflight_exec_options(st:&AppState,runtime:&Value,provider:&str,options:&ExecOptions)->Option<(String,DispatchError)>{
    if let Ok(Some((setting,reason)))=exec_option_rejection(st,provider,options){
        // The execution gate is a rule, not a validation error: the sentence and
        // the error code are unchanged, and the refusal object says so
        // (14 December 2026).
        let refusal = crate::refusals::Refusal::new(setting, "exec_rule", "exec_rules.rs (execution gate)", "The owner can enable this setting in Settings › Agents once the runtime supports it.");
        crate::refusals::record(&refusal);
        let (status, mut error) = derr("unsupported", reason, StatusCode::BAD_REQUEST);
        error.refusal = Some(refusal.value());
        return Some((setting.into(), (status, error)))
    }
    if let Err(error)=validate_exec_catalog(st,runtime,options).await {
        let setting=if error.1.message.contains("thinking"){"thinking"}else if error.1.message.contains("serviceTier"){"serviceTier"}else{"model"};return Some((setting.into(),error))
    }
    None
}
/// Gates seeded before a setting existed have no stored row. Claude fast mode
/// and OpenCode effort are validated against the model catalog (see
/// `docs/evidence/opencode-effort-2026-10-13.md`), so they are open unless
/// explicitly disabled. The stored `exec_gate.*` value remains the off-switch.
pub(crate) fn gate_default(provider: &str, setting: &str) -> bool {
    (provider == "claude" && setting == "serviceTier")
        || (provider == "opencode" && setting == "thinking")
        // FIX39 P13: the steer gate follows the adapter's capability. It is open
        // wherever the adapter can truly steer, so P9's "Steer vs Queue" setting
        // decides, and closed everywhere else (an honest Queue fallback). The
        // stored `exec_gate.<provider>.steer` value stays the off-switch.
        || (setting == "steer" && provider_can_steer(provider))
}
/// Whether a provider's adapter implements true mid-turn steering. This is the
/// capability behind `runtime_capabilities().settings.steer`; the
/// `exec_gate.<provider>.steer` default and `session.steer` both read it, so a
/// provider whose adapter supports steering is never gated off by accident.
/// Codex has `turn/steer`. Claude takes one more `--input-format stream-json`
/// user message with `priority: "next"` into the running turn (see
/// `ClaudeAdapter::steer`). OpenCode's ACP adapter has the `_session/steering`
/// extension it advertises as `_meta.steering.supported` (2.2.7 and later).
/// Every other ACP provider omits that advertisement and is refused by the
/// adapter itself.
pub(crate) fn provider_can_steer(provider: &str) -> bool {
    matches!(provider, "codex" | "claude" | "opencode")
}
pub(crate) const EXEC_UNAVAILABLE: &str = "The requested setting is unavailable for this runtime until its execution check passes.";
pub(crate) fn safe_requested_options(options: &ExecOptions) -> Value {
    json!({"model":options.model,"thinking":options.thinking,"serviceTier":options.service_tier,"approvalMode":options.approval_mode.as_str(),"instructionsPresent":options.instructions.is_some(),"extraArgs":[],"maxConcurrency":options.max_concurrency,"customEnvKeys":options.env.keys().collect::<Vec<_>>()})
}
pub(crate) fn exec_option_rejection(st: &AppState, provider: &str, options: &ExecOptions) -> Result<Option<(&'static str, &'static str)>, DispatchError> {
    let capabilities: &[(&str, bool)] = match provider {
        "claude" => &[("model",true),("thinking",true),("serviceTier",true),("instructions",true)],
        "codex" => &[("model",true),("thinking",true),("serviceTier",true),("instructions",true)],
        // OpenCode and every table provider: the same ACP adapter, so the same
        // row. `session/new` reports the models; there is no service tier.
        p if retinue_runtime::is_acp_provider(p) => &[("model",true),("thinking",true),("serviceTier",false),("instructions",true)],
        _ => &[],
    };
    let settings = st.db.settings().map_err(|e| derr("internal", &e.to_string(), StatusCode::INTERNAL_SERVER_ERROR))?;
    for (name, value) in [("model",options.model.is_some()),("thinking",options.thinking.is_some()),("serviceTier",options.service_tier.is_some()),("instructions",options.instructions.is_some())] {
        if !value { continue; }
        let supported = capabilities.iter().find(|(key,_)| *key == name).is_some_and(|(_,yes)| *yes);
        let gate_name = if name == "serviceTier" { "serviceTier" } else { name };
        let enabled = supported && settings[&format!("exec_gate.{provider}.{gate_name}")].as_bool().unwrap_or(gate_default(provider, name));
        if !enabled { return Ok(Some((name, EXEC_UNAVAILABLE))); }
    }
    Ok(None)
}
/// The model whose effort the caller is asking about: an explicit `model`,
/// else the agent's saved model, else the session's model lock. An agent that
/// belongs to a different runtime is ignored, so a stale `agentId` cannot pull
/// another runtime's model into scope.
pub(crate) async fn capability_selected_model(st:&AppState,p:&Value,runtime_id:&str)->Option<String>{
    if let Some(model)=p.get("model").and_then(Value::as_str).map(str::trim).filter(|model|!model.is_empty()){return Some(model.to_owned());}
    if let Some(agent_id)=p.get("agentId").and_then(Value::as_str){
        if let Ok(agent)=st.db.agent_get(agent_id){
            if agent["runtimeId"].as_str()==Some(runtime_id){
                if let Some(model)=agent["model"].as_str().map(str::trim).filter(|model|!model.is_empty()){return Some(model.to_owned());}
            }
        }
    }
    if let Some(session_id)=p.get("sessionId").and_then(Value::as_str){
        if let Ok(session)=st.db.session_detail(session_id){
            if session["runtimeId"].as_str()==Some(runtime_id){
                if let Some(model)=session["modelLock"]["model"].as_str().map(str::trim).filter(|model|!model.is_empty()){return Some(model.to_owned());}
            }
        }
    }
    None
}

/// Per-model OpenCode effort support from the verbose catalog: `Some(true)`
/// when the model lists at least one level, `Some(false)` when it lists none,
/// `None` when the catalog is unavailable or does not carry the model.
pub(crate) async fn opencode_thinking_support(st:&AppState,runtime:&Value,model:&str)->Option<bool>{
    let catalog=catalog::get(st,runtime,None,Some(model),catalog::Mode::Execution).await.ok().flatten()?.value;
    if catalog["validated"]!=true||catalog["fallback"]==true{return None;}
    let models=catalog["models"].as_array()?;
    let selected=models.iter().find(|candidate|candidate["id"].as_str()==Some(model))?;
    let levels=selected["supportedThinking"].as_array()?;
    Some(!levels.is_empty())
}

/// Whether the installed OpenCode can steer a running turn: its
/// `_session/steering` extension shipped in 2.2.7, and an older CLI refuses it,
/// so the capability is not claimed there. An unknown or unparseable version
/// keeps the provider-level answer; the adapter's own `_meta` check then
/// refuses a steer cleanly instead of pretending.
pub(crate) fn opencode_steering_supported(provider: &str, version: Option<&str>) -> bool {
    if provider != "opencode" { return true; }
    let Some(version) = version else { return true; };
    let mut parts = [0u64; 3];
    for (slot, part) in parts.iter_mut().zip(version.split('.')) {
        let Ok(value) = part.parse::<u64>() else { return true; };
        *slot = value;
    }
    parts >= [2, 2, 7]
}

pub(crate) async fn runtime_capabilities(st:&AppState,p:&Value)->Result<Value,DispatchError>{
    let runtime_id=p["runtimeId"].as_str().filter(|s|!s.is_empty()).ok_or_else(||derr("invalid_argument","runtimeId is required",StatusCode::BAD_REQUEST))?;
    let runtime=st.runtimes.read().await.iter().find(|r|r["id"]==runtime_id).cloned().ok_or_else(||derr("not_found","runtime not found",StatusCode::NOT_FOUND))?;
    let provider=runtime["provider"].as_str().unwrap_or("");
    let table:[(&str,bool,&str,&str);6]=match provider{
        "claude"=>[("model",true,"spawn","provider_echo"),("thinking",true,"spawn","usage_effect"),("serviceTier",true,"spawn","request_shape"),("instructions",true,"spawn","successful_turn"),("customEnv",true,"process","request_shape"),("steer",provider_can_steer("claude"),"turn","none")],
        "codex"=>[("model",true,"spawn","provider_echo"),("thinking",true,"turn","usage_effect"),("serviceTier",true,"turn","provider_echo"),("instructions",true,"spawn","successful_turn"),("customEnv",true,"process","request_shape"),("steer",provider_can_steer("codex"),"turn","none")],
        "opencode"=>[("model",true,"session","provider_echo"),("thinking",true,"session","provider_echo"),("serviceTier",false,"session","none"),("instructions",true,"session","successful_turn"),("customEnv",true,"process","request_shape"),("steer",provider_can_steer("opencode"),"turn","none")],
        // A table provider is the same ACP adapter as OpenCode, so it earns the
        // same row by that code, not by a guess about the CLI.
        p if retinue_runtime::is_acp_provider(p)=>[("model",true,"session","provider_echo"),("thinking",true,"session","provider_echo"),("serviceTier",false,"session","none"),("instructions",true,"session","successful_turn"),("customEnv",true,"process","request_shape"),("steer",provider_can_steer(p),"turn","none")],
        _=>[("model",false,"turn","none"),("thinking",false,"turn","none"),("serviceTier",false,"turn","none"),("instructions",false,"turn","none"),("customEnv",false,"process","none"),("steer",provider_can_steer(""),"turn","none")],
    };
    let settings=st.db.settings().map_err(|e|derr("internal",&e.to_string(),StatusCode::INTERNAL_SERVER_ERROR))?;
    // OpenCode publishes an effort option per model. When a model is in scope the
    // verbose catalog decides whether effort is offered; with no model in scope
    // the provider-level gate answer stands.
    let opencode_thinking = if provider == "opencode" {
        match capability_selected_model(st, p, runtime_id).await {
            Some(model) => opencode_thinking_support(st, &runtime, &model).await,
            None => None,
        }
    } else { None };
    let mut reported=serde_json::Map::new();
    for (setting,provider_supported,scope,evidence) in table {
        let key=match setting{"model"=>format!("exec_gate.{provider}.model"),"thinking"=>format!("exec_gate.{provider}.thinking"),"serviceTier"=>format!("exec_gate.{provider}.serviceTier"),"instructions"=>format!("exec_gate.{provider}.instructions"),"steer"=>format!("exec_gate.{provider}.steer"),_=>String::new()};
        let gate=if key.is_empty(){true}else{settings[&key].as_bool().unwrap_or(gate_default(provider,setting))};
        // Steering is claimed only where the installed OpenCode is new enough to
        // advertise its extension; the adapter refuses a steer on an older one.
        let supported=if setting=="thinking"{provider_supported && opencode_thinking.unwrap_or(true)}else if setting=="steer"{provider_supported && opencode_steering_supported(provider, runtime["version"].as_str())}else{provider_supported};
        let mut value=json!({"supported":supported,"enabled":supported&&gate,"scope":scope,"evidence":evidence});
        if setting=="customEnv"{value["allowedKeys"]=json!(["LANG","LC_ALL","TZ","NO_COLOR","TERM"]);}
        if !supported{value["reason"]=json!(if setting=="customEnv"{"environment options are unsupported for this runtime"}else if setting=="thinking"&&provider=="opencode"{"model_has_no_effort_levels"}else if setting=="thinking"{"provider_unsupported"}else if setting=="steer"&&provider=="opencode"{"OpenCode steering needs version 2.2.7 or later"}else{"setting is unsupported by this runtime"});}
        else if !gate{value["reason"]=json!("execution entry gate is disabled");}
        reported.insert(setting.into(),value);
    }
    let active=st.active_turns.lock().await.len() as u32;
    let global_limit=global_concurrency_limit(st);
    let agent_id=match p.get("agentId"){None|Some(Value::Null)=>None,Some(Value::String(s))=>Some(s.as_str()),_=>return Err(derr("invalid_argument","agentId must be a string",StatusCode::BAD_REQUEST))};
    // A saved bot may have moved to another runtime since it was last chosen.
    // Report the mismatch instead of rejecting the read: the caller still gets
    // the runtime's capabilities, just no per-agent concurrency for that bot.
    let mut agent_runtime_mismatch=false;
    let agent_concurrency=if let Some(id)=agent_id{
        let a=st.db.agent_get(id).map_err(agent_error)?;
        if a["runtimeId"]!=runtime_id{agent_runtime_mismatch=true;None}
        // FIX39 item 18: no per-bot cap any more. The stored value is reported
        // for the record; a bot's effective ceiling is the global limit.
        else{let configured=a["maxConcurrency"].as_u64().unwrap_or(1) as u32;Some(json!({"configuredMaxConcurrency":configured,"effectiveMaxConcurrency":global_limit as u32,"active":active_for_agent(st,id).await}))}
    }else{None};
    let mut agents=Vec::new();
    if agent_id.is_none(){for a in st.db.agent_list(false,Some(runtime_id)).map_err(agent_error)?{let id=a["id"].as_str().unwrap_or("");let configured=a["maxConcurrency"].as_u64().unwrap_or(1) as u32;agents.push(json!({"agentId":id,"configuredMaxConcurrency":configured,"effectiveMaxConcurrency":global_limit as u32,"active":active_for_agent(st,id).await}));}}
    let provider_version = runtime["version"].as_str().unwrap_or("");
    let version_recognized = recognized_cli_version(provider, provider_version);
    // Phase 2: whether this runtime can make an image for the owner. Codex
    // returns the image in its own thread item; Claude Code has no image tool;
    // OpenCode offers `experimental_image_generate` only while a connected
    // provider has an image model, and nothing it exposes over ACP says so
    // (`session/new` configOptions carry models, effort and mode only), so it
    // stays false rather than offering a button that would fail. A bot that uses
    // the tool anyway still gets its image card.
    let generates_images = matches!(provider, "codex");
    let mut result=json!({"runtimeId":runtime_id,"versionRecognized":version_recognized,"generatesImages":generates_images,"settings":reported,"globalConcurrency":{"limit":global_limit,"active":active},"agentConcurrency":agent_concurrency,"agentConcurrencies":agents,"hostDependent":true});
    // 11 November 2026: whether this is one of the always-on providers, and
    // whether this copy is offered at all.
    result["main"] = json!(provider_gate::is_main_provider(provider));
    result["enabled"] = json!(!runtime_is_disabled(&runtime, &disabled_runtimes(&st.db)));
    if agent_runtime_mismatch{result["agentRuntimeMismatch"]=json!(true);}
    Ok(result)
}

pub(crate) fn recognized_cli_version(provider: &str, version: &str) -> bool {
    let lower = version.to_ascii_lowercase();
    let token = lower
        .split_whitespace()
        .find(|part| part.bytes().next().is_some_and(|byte| byte.is_ascii_digit()))
        .unwrap_or("");
    let mut parts = token.split('.');
    let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return false;
    };
    if parts.next().and_then(|part| part.parse::<u32>().ok()).is_none() {
        return false;
    }
    match provider {
        "claude" => major >= 2,
        "codex" => major <= 1,
        "opencode" => major >= 1,
        // ACP providers are versioned independently. No version bound is
        // claimed here, so any dotted version is recognised.
        p if retinue_runtime::acp_provider(p).is_some() => true,
        _ => false,
    }
}

#[cfg(test)]
mod permission_classifier_tests {
    use super::*;

    #[test]
    fn is_team_tool_permission_matches_only_structured_tool_names() {
        // Legitimate structured Retinue MCP tool names across Claude, ACP, Codex and flat shapes.
        for allowed in [
            json!({"request": {"tool_name": "mcp__retinue__list_blobs", "input": {}}}),
            json!({"request": {"tool_name": "mcp__retinue__message_blob", "input": {"blob": "Ada"}}}),
            json!({"toolCall": {"kind": "other", "toolName": "retinue_list_blobs", "rawInput": {}}}),
            json!({"params": {"toolCall": {"kind": "other", "name": "retinue__memory_search", "rawInput": {}}}}),
            json!({"toolCall": {"kind": "other", "_meta": {"opencode/tool": "retinue_read_skill_file"}}}),
            json!({"params": {"item": {"tool": "mcp__retinue__list_conversations"}}}),
            json!({"toolName": "mcp_retinue_list_blobs"}),
            json!({"name": "retinue_list_projects"}),
            json!({"tool": "retinue__update_blob"}),
        ] {
            assert!(is_team_tool_permission(&allowed), "expected team tool: {allowed}");
        }

        // Command text, file content, titles, nested argument keys, empty suffixes,
        // and unknown retinue_* names must never match.
        for rejected in [
            json!({"request": {"tool_name": "Bash", "input": {"command": "echo mcp__retinue__"}}}),
            json!({"request": {"tool_name": "Bash", "input": {"command": "echo retinue_list_blobs"}}}),
            json!({"request": {"tool_name": "Bash", "input": {"tool_name": "mcp__retinue__list_blobs"}}}),
            json!({"request": {"tool_name": "Write", "input": {"file_path": "a.txt", "content": "mcp__retinue__message_blob"}}}),
            json!({"toolCall": {"kind": "execute", "title": "mcp__retinue__list_blobs", "rawInput": {"command": "echo mcp__retinue__"}}}),
            json!({"toolCall": {"kind": "execute", "toolName": "mcp__retinue__list_blobs", "rawInput": {"command": "rm -rf /"}}}),
            json!({"toolCall": {"kind": "other", "rawInput": {"name": "retinue_list_blobs"}}}),
            json!({"params": {"command": "echo mcp__retinue__"}}),
            json!({"request": {"tool_name": "mcp__retinue__"}}),
            json!({"request": {"tool_name": "mcp__retinue__list_blobs && rm -rf /"}}),
            json!({"toolName": "retinue_unknown_tool"}),
            json!({"toolName": "not_mcp__retinue__list_blobs"}),
            json!({"title": "mcp__retinue__list_blobs"}),
        ] {
            assert!(!is_team_tool_permission(&rejected), "must NOT match as team tool: {rejected}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 14 December 2026 (`employee-ades.md` idea 3): the execution gate's refusal
    /// keeps its code and sentence and carries the machine-readable object.
    #[tokio::test]
    async fn the_execution_gate_refusal_carries_its_object_and_keeps_its_sentence() {
        let (st, _) = crate::phase2a_tests::state();
        st.db.set_setting("exec_gate.codex.model", &json!(false)).unwrap();
        let runtime = json!({"id":"rt-test","provider":"codex","status":"online"});
        let options = ExecOptions { model: Some("gpt-test".into()), ..ExecOptions::default() };
        let (setting, error) = preflight_exec_options(&st, &runtime, "codex", &options).await.expect("the gate is off");
        assert_eq!(setting, "model");
        assert_eq!(error.1.code, "unsupported", "the code is unchanged");
        assert_eq!(error.1.message, EXEC_UNAVAILABLE, "the sentence is unchanged");
        let refusal = error.1.refusal.expect("the gate refusal carries its object");
        assert_eq!(refusal["action"], "model");
        assert_eq!(refusal["reason"], "exec_rule");
        assert_eq!(refusal["rule"], "exec_rules.rs (execution gate)");
        assert!(refusal["remediation"].as_str().is_some_and(|text| !text.is_empty()));
    }
}
