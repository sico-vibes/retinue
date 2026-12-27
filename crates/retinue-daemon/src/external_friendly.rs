//! The friendly tools of 22 December 2026: search the app's actions, read one
//! action's fields, hire, add a task, add a schedule, read the limits, point the
//! owner at something, and see what changed.
//!
//! Each is a friendlier door, never a wider one. A tool that changes something
//! runs the app's own action through `retinue_call`'s path ([`act`]), so the
//! level, the guards, the cards and the handler's own checks are the ones the
//! action always had.

use super::*;

/// The pages `show_in_app` opens.
pub(super) const PAGES: [&str; 5] = ["tasks", "schedules", "team", "usage", "settings"];
/// How many notices an hour an outside agent may show the owner.
const NOTICES_AN_HOUR: usize = 5;
const WHY_CHARS: usize = 120;

/// Runs one of the app's actions exactly as `retinue_call` does.
async fn act(st: &AppState, tier: Tier, action: &str, params: Value) -> ToolResult {
    Box::pin(retinue_call_inner(st, tier, &json!({"action": action, "params": params}))).await.map_err(fail)
}

// ---------------------------------------------------------------------------
// The app's actions

/// `find_actions {query?, area?, limit?}`: the closest actions, the ones above
/// the caller's level marked, the excluded ones never shown.
pub(super) fn find_actions(tier: Tier, args: &Value) -> ToolResult {
    if let Some(problem) = crate::agent_actions::problem() { return Err(format!("The action catalog is unavailable: {problem}")); }
    let found = crate::agent_actions::find(None, text_arg(args, "area"), text_arg(args, "query"));
    let actions: Vec<Value> = found.rows.iter().take(count_arg(args, "limit", 12, 50)).map(|row| json!({
        "action": row.method, "does": row.why, "level": row.level.as_str(), "allowed": row.level <= tier, "asksOwner": row.asks_first,
    })).collect();
    let mut answer = json!({"actions": actions, "nearest": found.nearest, "total": found.rows.len()});
    if found.rows.is_empty() {
        answer["hint"] = json!("Nothing matches. Try one word for the thing and one for what to do with it, such as \"task stop\".");
    } else if !found.every_word {
        answer["hint"] = json!("No action has every word; these have some of them.");
    }
    Ok(answer)
}

/// `describe_action {action}`.
pub(super) fn describe_action(tier: Tier, args: &Value) -> ToolResult {
    let action = text_arg(args, "action").ok_or("action is required.")?;
    let Some(row) = crate::agent_actions::listed().iter().find(|row| row.method == action) else {
        if let Some(row) = crate::agent_actions::row(action).filter(|row| !row.allowed()) {
            return Err(crate::refusals::refuse(
                crate::refusals::Refusal::new(action, "excluded_action", "agent_actions.json", "Use find_actions to find an action your level allows."),
                format!("{action} is not available to agents: {}", row.why),
            ));
        }
        return Err(format!("There is no action called {}.", cap(action, ACTION_NAME_MAX)));
    };
    let mut answer = json!({"action": row.method, "does": row.why, "level": row.level.as_str(), "allowed": row.level <= tier, "asksOwner": row.asks_first});
    match crate::agent_actions::described().get(action) {
        Some(known) => {
            answer["described"] = json!(true);
            answer["params"] = known.params.clone();
            if !known.example.is_null() { answer["example"] = known.example.clone(); }
            if !known.returns.is_empty() { answer["returns"] = json!(known.returns); }
            if !known.see_also.is_empty() { answer["seeAlso"] = json!(known.see_also); }
        }
        None => {
            answer["described"] = json!(false);
            answer["params"] = Value::Null;
            answer["note"] = json!("The parameters of this action are not described here. Do not guess an id: read it first. The action checks what it is given and names what is wrong.");
        }
    }
    Ok(answer)
}

// ---------------------------------------------------------------------------
// Hiring, tasks and schedules

/// The preset a role names: the one whose role or name it is, or the only one
/// every word fits. Several fits are named, never chosen between.
fn preset_for(role: &str) -> Result<&'static crate::presets::Preset, String> {
    let presets = crate::presets::presets();
    if let Some(exact) = presets.iter().find(|preset| [&preset.role, &preset.nickname, &preset.id].iter().any(|name| name.eq_ignore_ascii_case(role))) { return Ok(exact); }
    let names: Vec<String> = presets.iter().map(|preset| format!("{} {}", preset.role, preset.nickname)).collect();
    let texts: Vec<String> = presets.iter().map(|preset| format!("{} {} {}", preset.department, preset.tags.join(" "), preset.description)).collect();
    let rows: Vec<(&str, &str)> = names.iter().zip(&texts).map(|(name, text)| (name.as_str(), text.as_str())).collect();
    let found = crate::word_search::search(role, &rows);
    if let ([only], true) = (found.rows.as_slice(), found.every_word) { return Ok(&presets[*only]); }
    let near = if found.rows.is_empty() { &found.nearest } else { &found.rows };
    let named: Vec<String> = near.iter().take(5).map(|index| format!("{} ({}, presetId {})", presets[*index].role, presets[*index].nickname, presets[*index].id)).collect();
    Err(match (named.is_empty(), found.rows.is_empty()) {
        (true, _) => "No preset does that. Read list_presets and pass a presetId.".to_owned(),
        (false, true) => format!("No preset has that role. The closest: {}. Pass one presetId.", named.join("; ")),
        (false, false) => format!("Several presets fit: {}. Pass one presetId.", named.join("; ")),
    })
}

/// `hire_employee`: `project.hire` with a role instead of an id.
pub(super) async fn hire_employee(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let preset = match (text_arg(args, "presetId"), text_arg(args, "role")) {
        (Some(_), Some(_)) => return Err("Give a role or a presetId, not both.".to_owned()),
        (Some(id), None) => crate::presets::find(id).ok_or("There is no such preset employee. Read list_presets for the ids.")?,
        (None, Some(role)) => preset_for(role)?,
        (None, None) => return Err("role is required, or a presetId from list_presets.".to_owned()),
    };
    let mut params = json!({"presetId": preset.id});
    if let Some(name) = text_arg(args, "name") { params["name"] = json!(name); }
    if let Some(project) = text_arg(args, "projectId") { params["projectId"] = json!(project); }
    match args.get("personality") {
        None | Some(Value::Null) => {}
        Some(Value::String(id)) => params["personality"] = json!({"id": id.trim()}),
        Some(other) => params["personality"] = other.clone(),
    }
    if let Some(model) = text_arg(args, "model") {
        // A model belongs to a coding agent. The one a hire uses by itself is the
        // CEO's, so name it: without it the handler would drop the model unsaid.
        let runtime = match st.db.manager_agent().ok().flatten().and_then(|manager| manager["runtimeId"].as_str().map(str::to_owned)) {
            Some(runtime) => runtime,
            None => {
                let runtimes = st.runtimes.read().await;
                runtimes.iter().find(|runtime| runtime["status"] == "online").or_else(|| runtimes.first()).and_then(|runtime| runtime["id"].as_str().map(str::to_owned)).ok_or("No coding agent is installed, so a new employee cannot start yet.")?
            }
        };
        check_requested_options(st, &runtime, None, Some(model), None).await?;
        params["runtimeId"] = json!(runtime);
        params["model"] = json!(model);
    }
    let hired = act(st, tier, "project.hire", params).await?;
    let id = hired["agentId"].as_str().unwrap_or("").to_owned();
    let agent = st.db.agent_get(&id).map_err(|error| fail(agent_error(error)))?;
    let runtimes = st.runtimes.read().await.clone();
    let project = text_arg(args, "projectId");
    Ok(json!({
        "employee": bot_view(st, &agent, &runtimes, &busy_agents(st).await),
        "created": hired["created"] == true,
        "projectId": project,
        // Nobody is made to talk by being hired: null until there is one.
        // send_message with employeeId starts it.
        "conversationId": latest_conversation(st, &id, project),
    }))
}

/// `add_task`: `task.create`, then `task.dispatch` when it is to start now.
pub(super) async fn add_task(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let title = text_arg(args, "title").ok_or("title is required.")?;
    let brief = text_arg(args, "brief").ok_or("brief is required.")?;
    let start = args["startNow"] == true;
    let employee = text_arg(args, "employeeId");
    match (employee, start) {
        (None, true) => return Err("startNow needs an employeeId: say who does it.".to_owned()),
        (Some(_), false) => return Err("employeeId goes with startNow: true. A task on the board belongs to nobody until it is handed over.".to_owned()),
        (Some(id), true) => {
            let agent = st.db.agent_get(id).map_err(|_| "That bot was not found.".to_owned())?;
            if agent["archived"] == true { return Err("That bot is archived.".to_owned()); }
        }
        (None, false) => {}
    }
    let mut params = json!({"title": title, "brief": brief});
    if let Some(goal) = text_arg(args, "doneWhen") { params["doneGoal"] = json!(goal); }
    if let Some(project) = text_arg(args, "projectId") { params["projectId"] = json!(project); }
    let mut task = act(st, tier, "task.create", params).await?["task"].clone();
    let mut state = "on the board".to_owned();
    let mut conversation = Value::Null;
    let mut problem = None;
    if let Some(id) = employee {
        let handed = act(st, tier, "task.dispatch", json!({"taskId": task["id"], "assigneeAgentId": id, "expectedVersion": task["version"], "idempotencyKey": uuid::Uuid::new_v4().to_string()})).await;
        match handed {
            Ok(answer) => {
                state = answer["disposition"].as_str().unwrap_or("queued").to_owned();
                conversation = answer["run"]["sessionId"].clone();
                task = answer["task"].clone();
            }
            // The task exists; only the hand-over failed. Both are said.
            Err(message) => problem = Some(message),
        }
    }
    let mut answer = json!({
        "task": {"id": task["id"], "title": task["title"], "state": task["state"], "projectId": task["projectId"], "employeeId": task["assigneeAgentId"], "version": task["version"]},
        "state": state,
        "conversationId": conversation,
    });
    if let Some(problem) = problem { answer["notStarted"] = json!(problem); }
    Ok(answer)
}

/// This computer's time zone, as an IANA name, or the one the owner's newest
/// schedule uses. None when neither is known: the zone is never assumed.
fn local_zone(st: &AppState) -> Option<String> {
    let known = |name: &str| retinue_storage::cron::parse_timezone(name).is_ok().then(|| name.to_owned());
    std::env::var("TZ").ok().and_then(|zone| known(zone.trim_start_matches(':')))
        .or_else(|| std::fs::read_link("/etc/localtime").ok().and_then(|path| path.to_string_lossy().split_once("zoneinfo/").and_then(|(_, zone)| known(zone))))
        .or_else(|| st.db.automation_list(None).ok()?.iter().rev().find_map(|row| row["schedule"]["timezone"].as_str().filter(|zone| *zone != "UTC").and_then(known)))
}

/// `9`, `09:00`, `9am`, `6:30pm`, `noon`, `midnight` as (hour, minute).
fn clock(text: &str) -> Option<(u32, u32)> {
    let text = text.trim();
    match text { "noon" | "midday" => return Some((12, 0)), "midnight" => return Some((0, 0)), _ => {} }
    let (digits, half) = match (text.strip_suffix("am"), text.strip_suffix("pm")) {
        (Some(rest), _) => (rest.trim(), Some(false)),
        (_, Some(rest)) => (rest.trim(), Some(true)),
        _ => (text, None),
    };
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half {
        None => hour,
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(afternoon) => hour % 12 + if afternoon { 12 } else { 0 },
    };
    (hour < 24 && minute < 60).then_some((hour, minute))
}

const WHEN_FORMS: &str = "when must be \"every weekday at 09:00\", \"every day at 18:30\", \"every monday and thursday at 09:00\", \"every hour\", \"every 15 minutes\", an RFC 3339 time for once, or {cron, timeZone}.";

/// The five cron fields of a plain sentence, or None when it is not one of the
/// forms above. Nothing is guessed: a day with no time is not a form.
fn cron_of(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let rest = text.strip_prefix("every ").or_else(|| text.strip_prefix("daily ").map(|_| text.as_str()))?.trim();
    if rest == "hour" { return Some("0 * * * *".to_owned()); }
    if let Some((count, unit)) = rest.split_once(' ') {
        if let Ok(count) = count.parse::<u32>() {
            // Only steps that divide evenly: cron starts again each hour or day,
            // so "every 45 minutes" would not be every 45 minutes.
            return match unit.trim() {
                "minutes" if (1..60).contains(&count) && 60 % count == 0 => Some(format!("*/{count} * * * *")),
                "hours" if (1..24).contains(&count) && 24 % count == 0 => Some(format!("0 */{count} * * *")),
                _ => None,
            };
        }
    }
    let (days, time) = rest.split_once(" at ")?;
    let (hour, minute) = clock(time)?;
    let days = match days.trim() {
        "day" | "daily" => "*".to_owned(),
        "weekday" | "working day" => "1-5".to_owned(),
        "weekend" => "0,6".to_owned(),
        named => {
            let mut found = Vec::new();
            for day in named.replace(" and ", ",").split(',').map(str::trim).filter(|day| !day.is_empty()) {
                let day = day.strip_suffix('s').unwrap_or(day);
                let index = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"].iter().position(|name| *name == day || name[..3] == *day)?;
                if !found.contains(&index) { found.push(index); }
            }
            found.sort_unstable();
            if found.is_empty() { return None; }
            found.iter().map(usize::to_string).collect::<Vec<_>>().join(",")
        }
    };
    Some(format!("{minute} {hour} * * {days}"))
}

/// The stored schedule for `when`.
pub(super) fn schedule_of(when: &Value, zone: Option<String>) -> Result<Value, String> {
    let need_zone = |zone: Option<String>| zone.ok_or("timeZone is required here, such as Europe/London: this computer's could not be read.".to_owned());
    let named = |key: &str| when.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned);
    match when {
        Value::String(text) if DateTime::parse_from_rfc3339(text.trim()).is_ok() => Ok(json!({"kind": "once", "at": text.trim(), "timezone": zone.unwrap_or_else(|| "UTC".to_owned())})),
        Value::String(text) => {
            let cron = cron_of(text).ok_or(WHEN_FORMS)?;
            Ok(json!({"kind": "cron", "cron": cron, "timezone": need_zone(zone)?}))
        }
        Value::Object(fields) => {
            if let Some(key) = fields.keys().find(|key| !["kind", "cron", "timeZone", "timezone", "at"].contains(&key.as_str())) { return Err(format!("when can't hold {key}. {WHEN_FORMS}")); }
            let zone = named("timeZone").or_else(|| named("timezone")).or(zone);
            match (named("cron"), named("at")) {
                (Some(cron), None) => Ok(json!({"kind": "cron", "cron": cron, "timezone": need_zone(zone)?})),
                (None, Some(at)) => Ok(json!({"kind": "once", "at": at, "timezone": zone.unwrap_or_else(|| "UTC".to_owned())})),
                _ => Err(WHEN_FORMS.to_owned()),
            }
        }
        _ => Err(WHEN_FORMS.to_owned()),
    }
}

/// `add_schedule`: `automation.create`, switched on, with the next three runs.
pub(super) async fn add_schedule(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let id = text_arg(args, "employeeId").ok_or("employeeId is required.")?;
    let prompt = text_arg(args, "prompt").ok_or("prompt is required.")?;
    let agent = st.db.agent_get(id).map_err(|_| "That bot was not found.".to_owned())?;
    if agent["archived"] == true { return Err("That bot is archived.".to_owned()); }
    let mode = match text_arg(args, "mode") {
        // The stored word for read only is `plan`. Full access is not offered: a
        // schedule never has it.
        None | Some("read_only") => "plan",
        Some("safe") => "auto",
        Some(_) => return Err("mode must be read_only or safe.".to_owned()),
    };
    let zone = match text_arg(args, "timeZone") {
        Some(zone) => {
            retinue_storage::cron::parse_timezone(zone).map_err(|_| "timeZone must be an IANA name, such as Europe/London.".to_owned())?;
            Some(zone.to_owned())
        }
        None => local_zone(st),
    };
    let schedule = schedule_of(args.get("when").ok_or(WHEN_FORMS)?, zone)?;
    // Read the times first: a schedule that never runs is not made.
    let preview = act(st, tier, "automation.preview", json!({"schedule": schedule, "count": 3})).await?;
    let next = preview["local"].as_array().cloned().unwrap_or_default();
    if next.is_empty() { return Err("when must name a time still to come; that one never runs.".to_owned()); }
    let name = text_arg(args, "name").map_or_else(|| cap(prompt.lines().next().unwrap_or("Schedule"), 60), str::to_owned);
    let made = act(st, tier, "automation.create", json!({"agentId": id, "name": name, "prompt": prompt, "schedule": schedule, "sessionMode": "new", "approvalMode": mode, "enabled": true})).await?;
    let row = &made["automation"];
    Ok(json!({
        "schedule": {"id": row["id"], "name": row["name"], "employeeId": row["agentId"], "when": row["schedule"], "mode": if mode == "plan" { "read_only" } else { "safe" }, "enabled": row["enabled"]},
        "nextRuns": next,
    }))
}

// ---------------------------------------------------------------------------
// Limits

/// `get_usage {provider?}`: one row per window, as last read. A percentage that
/// was not read is null, never a guess, and there is no forecast: the daemon
/// does not make one.
pub(super) async fn get_usage(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let wanted = text_arg(args, "provider").map(str::to_lowercase);
    let listed = act(st, tier, "quota.list", json!({})).await?;
    let mut rows = Vec::new();
    for quota in listed["quotas"].as_array().into_iter().flatten() {
        let provider = quota["provider"].as_str().unwrap_or("");
        if wanted.as_deref().is_some_and(|wanted| wanted != provider && !crate::provider_display_name(provider).to_lowercase().contains(wanted)) { continue; }
        let account = quota["accountId"].as_str().filter(|id| !id.is_empty()).unwrap_or("default");
        let base = |window: Value| {
            let mut row = json!({"provider": provider, "account": account, "window": window, "leftPercent": null, "resetsAt": null, "readAt": quota["fetchedAt"]});
            if let Some(problem) = quota["lastError"].as_str() { row["problem"] = json!(problem); }
            row
        };
        let windows = quota["snapshot"]["windows"].as_array().cloned().unwrap_or_default();
        if windows.is_empty() { rows.push(base(Value::Null)); }
        for window in windows {
            let mut row = base(if window["label"].is_string() { window["label"].clone() } else { window["kind"].clone() });
            row["leftPercent"] = window["remainingPercent"].as_f64().or_else(|| window["usedPercent"].as_f64().map(|used| (100.0 - used).max(0.0))).map_or(Value::Null, |left| json!(left));
            row["resetsAt"] = window["resetsAt"].clone();
            rows.push(row);
        }
    }
    Ok(json!(rows))
}

// ---------------------------------------------------------------------------
// Showing the owner something

/// `show_in_app {open, why}`: a notice with a button, never a page change. The
/// words go to the window in a live-only event; the stored marker and the usage
/// log hold neither the words nor the target.
pub(super) async fn show_in_app(st: &AppState, args: &Value) -> ToolResult {
    let why = args.get("why").and_then(Value::as_str).map(|why| why.chars().filter(|ch| !ch.is_control()).collect::<String>().trim().to_owned()).filter(|why| !why.is_empty()).ok_or("why is required: one plain sentence for the owner.")?;
    if why.chars().count() > WHY_CHARS { return Err(format!("why can be {WHY_CHARS} characters at most.")); }
    if retinue_security::contains_secret_marker(&why) { return Err("why must not hold a credential.".to_owned()); }
    let open = args.get("open").and_then(Value::as_object).ok_or("open is required: a page, a conversationId, a taskId or a groupId.")?;
    let [(key, value)] = open.iter().collect::<Vec<_>>()[..] else { return Err("open must name exactly one thing: a page, a conversationId, a taskId or a groupId.".to_owned()) };
    let id = value.as_str().filter(|id| !id.is_empty()).ok_or_else(|| format!("open.{key} must be text."))?;
    match key.as_str() {
        "page" if PAGES.contains(&id) => {}
        "page" => return Err(format!("open.page must be one of {}.", PAGES.join(", "))),
        "conversationId" => { st.db.session_brief(id).map_err(|_| "That conversation was not found.".to_owned())?; }
        "taskId" => { st.db.task_get(id).map_err(|_| "That task was not found.".to_owned())?; }
        "groupId" => { st.db.group_get(id).map_err(|_| "That group was not found.".to_owned())?; }
        _ => return Err("open must name a page, a conversationId, a taskId or a groupId.".to_owned()),
    }
    {
        let mut shown = st.external.notices.lock().unwrap_or_else(|poison| poison.into_inner());
        shown.retain(|at| at.elapsed() < Duration::from_secs(3_600));
        if shown.len() >= NOTICES_AN_HOUR {
            let minutes = shown.first().map_or(60, |first| (3_600 - first.elapsed().as_secs().min(3_600)) / 60 + 1);
            return Err(format!("The owner has had {NOTICES_AN_HOUR} notices this hour, which is the most. The next can be shown in {minutes} minutes."));
        }
        shown.push(Instant::now());
    }
    let id = uuid::Uuid::new_v4().to_string();
    st.emit_live("attention.show.sent", json!({"id": id}), "attention.show", json!({"id": id, "at": now(), "client": client_key(st), "open": open, "why": why})).await;
    Ok(json!({"sent": true, "note": "Sent to the window. Whether the owner has seen it is not known, and nothing was opened."}))
}

// ---------------------------------------------------------------------------
// What needs the owner, and what changed

/// Everything that waits for the owner (C-46), oldest first. `canAnswer` says
/// whether the caller may answer it itself with `answer_approval`.
pub(super) fn needs_owner(st: &AppState, tier: Tier) -> Vec<Value> {
    let since = st.db.permission_announced_at().unwrap_or_default();
    st.db.permissions_pending("").unwrap_or_default().iter().take(50).map(|card| {
        let session = card["sessionId"].as_str().unwrap_or("");
        let approval = is_approval(card);
        json!({
            "id": card["id"],
            "kind": match card["kind"].as_str() { Some(kind @ ("question" | "proposal" | "connector")) => kind, Some("owner_computer") => "computer", _ => "approval" },
            "sessionId": session,
            "employeeId": bot_id_of(st, session),
            "employee": session_bot(st, session),
            "since": card["id"].as_str().and_then(|id| since.get(id)),
            "summary": card["title"].as_str().filter(|title| !retinue_security::contains_secret_marker(title)).map(|title| cap(title, 120)),
            "canAnswer": approval && tier >= Tier::Operator && !activity::paused(st),
        })
    }).collect()
}

/// The stored events `what_changed` reads. Never `message.*`.
const CHANGES: [&str; 8] = ["turn.completed", "turn.error", "turn.cancelled", "permission.requested", "proposal.changed", "task.run.finished", "automation.run.finished", "session.deleted"];

/// One event as an outside agent sees it: ids, a name and a fixed sentence. The
/// payload itself, which may hold an error's words or a card's title, stays here.
fn change_row(st: &AppState, event: &Value) -> Value {
    let (kind, payload) = (event["kind"].as_str().unwrap_or(""), &event["payload"]);
    let conversation = payload["sessionId"].as_str().or_else(|| payload["run"]["sessionId"].as_str());
    let employee = payload["agentId"].as_str().and_then(|id| bot_name(st, id)).or_else(|| conversation.and_then(|id| session_bot(st, id)));
    let who = employee.as_deref().unwrap_or("An employee");
    let state = |value: &Value| value.as_str().unwrap_or("").to_owned();
    let (kind, summary) = match kind {
        "turn.completed" => ("reply", format!("{who} finished a reply.")),
        "turn.error" => ("failed", format!("{who}'s turn failed.")),
        "turn.cancelled" => ("stopped", format!("{who} was stopped.")),
        "permission.requested" => match payload["kind"].as_str() {
            Some("question") => ("question", format!("{who} asked the owner a question.")),
            Some("proposal") => ("proposal", format!("{who} proposed something to the owner.")),
            _ => ("approval", format!("{who} asked for approval.")),
        },
        "proposal.changed" => ("proposal", match payload["status"].as_str() {
            Some("approved") => "A proposal was approved.".to_owned(),
            Some("rejected") => "A proposal was declined.".to_owned(),
            _ => "A proposal changed.".to_owned(),
        }),
        "task.run.finished" => ("task", match state(&payload["run"]["state"]).as_str() {
            "failed" => format!("{who}'s work on a task failed."),
            "cancelled" | "canceled" | "stopped" => format!("{who}'s work on a task was stopped."),
            _ => format!("{who} finished work on a task."),
        }),
        "automation.run.finished" => ("schedule", match state(&payload["status"]).as_str() {
            "failed" | "error" => format!("{who}'s scheduled run failed."),
            "skipped" => format!("{who}'s scheduled run was skipped."),
            _ => format!("{who}'s scheduled run ended."),
        }),
        _ => ("deleted", "A conversation was deleted.".to_owned()),
    };
    let mut row = json!({"at": event["at"], "kind": kind, "employee": employee, "conversationId": conversation, "summary": summary});
    if let Some(task) = payload["taskId"].as_str() { row["taskId"] = json!(task); }
    row
}

/// `what_changed {since?, limit?}`. Without a cursor it returns the newest rows
/// and where to carry on from.
pub(super) fn what_changed(st: &AppState, tier: Tier, args: &Value) -> ToolResult {
    let since = match args.get("since") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_u64().or_else(|| value.as_str().and_then(|text| text.trim().parse().ok())).ok_or("since must be the cursor from an earlier what_changed.")?),
    };
    let limit = count_arg(args, "limit", 50, 200);
    // Read first: an event that lands during the query comes with the next call.
    let latest = st.db.latest_sequence().map_err(|error| error.to_string())?;
    let rows = st.db.events_of_kinds(since, &CHANGES, limit).map_err(|error| error.to_string())?;
    let more = since.is_some() && rows.len() == limit;
    let last = rows.last().and_then(|row| row["sequence"].as_u64()).unwrap_or(0);
    let cursor = if more { last } else { latest.max(last).max(since.unwrap_or(0)) };
    let mut answer = json!({"cursor": cursor.to_string(), "events": rows.iter().map(|row| change_row(st, row)).collect::<Vec<_>>(), "needsOwner": needs_owner(st, tier)});
    if more { answer["more"] = json!(true); }
    // Events are kept for a few days. An older cursor gets what is left, and is told so.
    if since.is_some_and(|since| since < st.db.events_trimmed_through().unwrap_or(0)) {
        answer["missed"] = json!("Some events after this cursor were already removed, so this list is not complete. Read get_status for how things stand now.");
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_sentence_becomes_the_schedule_it_says_or_nothing() {
        for (text, cron) in [
            ("every weekday at 09:00", "0 9 * * 1-5"), ("Every day at 6:30pm", "30 18 * * *"), ("every monday at 9", "0 9 * * 1"),
            ("every Monday and Thursday at 14:05", "5 14 * * 1,4"), ("every friday, monday at noon", "0 12 * * 1,5"), ("every weekend at 10am", "0 10 * * 0,6"),
            ("every hour", "0 * * * *"), ("every 15 minutes", "*/15 * * * *"), ("every 6 hours", "0 */6 * * *"), ("daily at midnight", "0 0 * * *"), ("every day at 12am", "0 0 * * *"),
        ] {
            assert_eq!(cron_of(text).as_deref(), Some(cron), "{text}");
        }
        for text in ["every day", "every 45 minutes", "every 5 hours", "every weekday at 25:00", "every day at 13pm", "every someday at 9", "tomorrow at 9", "at 9", "", "every at 9"] {
            assert_eq!(cron_of(text), None, "{text}");
        }
    }

    #[test]
    fn a_schedule_never_assumes_a_time_zone() {
        let london = || Some("Europe/London".to_owned());
        assert_eq!(schedule_of(&json!("every day at 9"), london()).unwrap(), json!({"kind": "cron", "cron": "0 9 * * *", "timezone": "Europe/London"}));
        assert!(schedule_of(&json!("every day at 9"), None).unwrap_err().contains("timeZone is required"));
        assert_eq!(schedule_of(&json!({"cron": "0 9 * * *", "timeZone": "Asia/Tokyo"}), london()).unwrap()["timezone"], "Asia/Tokyo");
        assert_eq!(schedule_of(&json!("2027-01-04T09:00:00Z"), london()).unwrap()["kind"], "once");
        for bad in [json!(9), json!({}), json!({"cron": "0 9 * * *", "at": "2027-01-04T09:00:00Z"}), json!({"every": "day"}), json!("soon")] {
            assert!(schedule_of(&bad, london()).is_err(), "{bad}");
        }
    }
}
