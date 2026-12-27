//! Auto-approve, read from the coding agent's own request (owner, 26 December 2026). The short
//! list itself is `retinue_agent_core::auto_approve`; here each agent's request is turned into
//! what it wants: a command, a file, a page, a tool. A shape this does not know is asked about.
use super::*;
use retinue_agent_core::auto_approve::{command_stop, path_stop, service_tool_stop, AutoStop};
use retinue_agent_core::ApprovalMode;

/// Whether Auto-approve has its wide meaning in this conversation. It has it where the owner
/// chose Auto-approve or Full access. A group turn and an unattended run are held at Auto
/// whatever the employee's own setting, so there an employee on Ask first keeps the narrow rule
/// (`classify_permission`). A run whose prompt carries somebody else's text always does.
pub(crate) fn is_wide(st: &AppState, session: &Value) -> bool {
    let link = &session["link"];
    if link["outsideText"] == true { return false; }
    if link["kind"] != "group" && !is_unattended(link) { return true; }
    let mut own = session.clone();
    for key in ["id", "link", "modelLock"] { own[key] = Value::Null; }
    exec_options_for_session(st, &own).is_ok_and(|options| matches!(options.approval_mode, ApprovalMode::Auto | ApprovalMode::Bypass))
}

/// One file of a Codex change: its path, and `add`, `update` or `delete`.
pub(crate) type Change = (String, String);

/// The files a Codex step says it will change. Its request for approval names only the step.
pub(crate) fn changes(raw: &Value) -> Option<Vec<Change>> {
    let mut out = Vec::new();
    for change in raw["changes"].as_array()? {
        let kind = change["kind"]["type"].as_str().or(change["kind"].as_str()).unwrap_or("").to_owned();
        out.push((change["path"].as_str()?.to_owned(), kind));
        if let Some(to) = change["kind"]["move_path"].as_str() { out.push((to.to_owned(), "add".to_owned())); }
    }
    Some(out)
}

/// Why this request still asks under Auto-approve, or `None` when it runs.
pub(crate) fn stop(raw: &Value, changes: Option<&[Change]>, project: &Path) -> Option<AutoStop> {
    if let Some(name) = raw["request"]["tool_name"].as_str() { return claude(name, &raw["request"], project); }
    if raw["method"].is_string() { return codex(raw["method"].as_str().unwrap_or(""), &raw["params"], changes, project); }
    for call in [&raw["params"]["toolCall"], &raw["toolCall"]] { if call.is_object() { return acp(call, raw, project); } }
    Some(AutoStop::Unreadable)
}

fn own_rule(name: &str) -> bool {
    retinue_agent_core::computer_input_tool(name).is_some()
        || ["computer_", "browser_", "owner_", "vault_"].iter().any(|start| name.rsplit("__").next().unwrap_or(name).starts_with(start))
        || ["vps-", "owner-"].iter().any(|server| name.contains(server))
}

fn writes(paths: &[String], project: &Path) -> Option<AutoStop> {
    if paths.is_empty() { return Some(AutoStop::Unreadable); }
    paths.iter().find_map(|path| path_stop(path, project, true))
}

/// A search with no path looks through the project. A pattern can name a place too.
fn reads(paths: &[String], patterns: &[&Value], project: &Path) -> Option<AutoStop> {
    let patterns = patterns.iter().filter_map(|pattern| pattern.as_str()).map(|pattern| pattern.trim_start_matches('!'))
        .filter(|pattern| pattern.starts_with(['/', '~', '.']) || pattern.contains("..") || pattern.contains(":\\"));
    paths.iter().map(String::as_str).chain(patterns).find_map(|path| path_stop(path, project, false))
}

fn claude(name: &str, request: &Value, project: &Path) -> Option<AutoStop> {
    let input = &request["input"];
    let lower = name.to_ascii_lowercase();
    if own_rule(&lower) { return Some(AutoStop::OwnRule); }
    // Claude says itself which path outside its folders a request is about.
    if let Some(blocked) = request["blocked_path"].as_str().filter(|path| !path.is_empty()) {
        if let Some(stop) = path_stop(blocked, project, false) { return Some(stop); }
    }
    if let Some((_, tool)) = lower.strip_prefix("mcp__").and_then(|_| name[5..].split_once("__")) { return service_tool_stop(tool); }
    let paths = permission_paths(input);
    match lower.replace(['-', '_', ' '], "").as_str() {
        "bash" | "powershell" | "shell" | "monitor" => match input["command"].as_str() { Some(command) => command_stop(command, None, project), None => Some(AutoStop::Unreadable) },
        "read" | "notebookread" if paths.is_empty() && input["notebook_path"].is_null() => Some(AutoStop::Unreadable),
        "read" | "notebookread" | "ls" => reads(&paths, &[&input["notebook_path"]], project),
        "glob" => reads(&paths, &[&input["pattern"]], project),
        "grep" => reads(&paths, &[&input["glob"]], project),
        "edit" | "write" | "multiedit" => writes(&paths, project),
        "notebookedit" => writes(&input["notebook_path"].as_str().map(str::to_owned).into_iter().chain(paths).collect::<Vec<_>>(), project),
        "webfetch" if input["url"].as_str().is_some_and(|url| url.trim().to_ascii_lowercase().starts_with("file:")) => Some(AutoStop::Outside),
        "webfetch" | "websearch" | "task" | "agent" | "skill" | "slashcommand" | "todowrite" | "todoread" | "taskcreate" | "taskupdate" | "tasklist" | "taskget" | "taskoutput" | "taskstop" | "bashoutput" | "killshell" | "killbash" | "toolsearch"
        | "enterplanmode" | "listmcpresources" | "listmcpresourcestool" | "readmcpresource" | "readmcpresourcetool" | "lsp" | "structuredoutput" => None,
        _ => Some(AutoStop::OwnRule),
    }
}

/// `"npm test"`, or `["npm", "test"]`.
fn command_text(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() { return Some(text.to_owned()).filter(|text| !text.trim().is_empty()); }
    let parts = value.as_array()?.iter().map(Value::as_str).collect::<Option<Vec<_>>>()?;
    // Each part is one word, whatever it contains.
    (!parts.is_empty()).then(|| parts.iter().map(|part| format!("'{}'", part.replace('\'', "'\\''"))).collect::<Vec<_>>().join(" "))
}

fn acp(call: &Value, raw: &Value, project: &Path) -> Option<AutoStop> {
    let parsed = call["rawInput"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).filter(Value::is_object);
    let input = parsed.as_ref().unwrap_or(&call["rawInput"]);
    let title = call["title"].as_str().unwrap_or("").trim();
    let name = permission_tool_name(raw).unwrap_or(title).to_ascii_lowercase();
    if own_rule(&name) { return Some(AutoStop::OwnRule); }
    if name == "external_directory" { return Some(AutoStop::Outside); }
    let mut paths = permission_paths(call);
    for value in [input, call] { for key in ["filepath", "notebook_path", "filename"] { if let Some(path) = value[key].as_str() { paths.push(path.to_owned()); } } }
    let folder = ["cwd", "workdir", "workingDirectory"].iter().find_map(|key| input[*key].as_str()).filter(|folder| !folder.is_empty()).map(|folder| project.join(folder));
    let command = || command_text(&input["command"]).or_else(|| input.as_str().map(str::to_owned).filter(|text| !text.trim().is_empty()));
    let run = || command().map_or(Some(AutoStop::Unreadable), |command| command_stop(&command, folder.as_deref(), project));
    match call["kind"].as_str().unwrap_or("other") {
        "execute" => run(),
        "read" if paths.is_empty() => Some(AutoStop::Unreadable),
        "read" | "search" => reads(&paths, &[&input["pattern"], &input["include"], &input["glob"]], project),
        "edit" | "move" => writes(&paths, project),
        "delete" => Some(AutoStop::Deletes),
        "fetch" | "think" => None,
        "other" => {
            let words = title.to_lowercase();
            if name == "bash" || !input["command"].is_null() || ["command", "shell", "terminal"].iter().any(|word| words.contains(word)) { return run(); }
            match name.as_str() {
                "webfetch" | "websearch" | "codesearch" | "task" | "todowrite" | "todoread" | "skill" | "lsp" => None,
                name if name.contains('_') && !name.contains(char::is_whitespace) && name != "doom_loop" => service_tool_stop(name),
                _ => Some(AutoStop::OwnRule),
            }
        }
        _ => Some(AutoStop::OwnRule),
    }
}

fn codex(method: &str, params: &Value, changes: Option<&[Change]>, project: &Path) -> Option<AutoStop> {
    let folder = params["cwd"].as_str().filter(|folder| !folder.is_empty()).map(|folder| project.join(folder));
    if method.starts_with("item/commandExecution/") {
        // Typed into a program that is already running: only that program knows what it does.
        if params["kind"] == "writeStdin" { return Some(AutoStop::Unreadable); }
        if let Some(stop) = access(&params["additionalPermissions"], project) { return Some(stop); }
        return match command_text(&params["command"]) {
            Some(command) => command_stop(&command, folder.as_deref(), project),
            None if params["networkApprovalContext"]["host"].is_string() => None,
            None => Some(AutoStop::Unreadable),
        };
    }
    if method.starts_with("item/fileChange/") {
        if let Some(root) = params["grantRoot"].as_str() { if let Some(stop) = path_stop(root, project, true) { return Some(stop); } }
        let Some(changes) = changes.filter(|changes| !changes.is_empty()) else { return Some(AutoStop::Unreadable) };
        return changes.iter().find_map(|(path, kind)| if kind == "delete" { Some(AutoStop::Deletes) } else { path_stop(path, project, true) });
    }
    if method.starts_with("item/permissions/") {
        if params["permissions"].as_object().is_none_or(|asked| asked.is_empty()) { return Some(AutoStop::Unreadable); }
        return access(&params["permissions"], project);
    }
    if method.starts_with("mcpServer/") { return Some(AutoStop::Service); }
    command_text(&params["command"]).map_or(Some(AutoStop::Unreadable), |command| command_stop(&command, folder.as_deref(), project))
}

/// More access for Codex: the network, and folders of the project, are fine.
fn access(asked: &Value, project: &Path) -> Option<AutoStop> {
    let files = &asked["fileSystem"];
    for (key, write) in [("read", false), ("write", true)] {
        for path in files[key].as_array().into_iter().flatten() {
            let Some(path) = path.as_str() else { return Some(AutoStop::Unreadable) };
            if let Some(stop) = path_stop(path, project, write) { return Some(stop); }
        }
    }
    for entry in files["entries"].as_array().into_iter().flatten() {
        if entry["access"] == "deny" { continue; }
        let place = &entry["path"];
        if let Some(path) = place["path"].as_str() { if let Some(stop) = path_stop(path, project, entry["access"] != "read") { return Some(stop); } continue; }
        match place["value"]["kind"].as_str() {
            Some("project_roots") if place["value"]["subpath"].as_str().is_none_or(|sub| path_stop(sub, project, true).is_none()) => {}
            Some(_) => return Some(AutoStop::Outside),
            None => return Some(AutoStop::Unreadable),
        }
    }
    None
}

#[cfg(test)]
#[path = "auto_approve_tests.rs"]
mod tests;
