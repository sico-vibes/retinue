//! What an approval card says: the tool, the command, and one line about the rest, read
//! from the provider's own request (25 December 2026: the card printed the request as
//! JSON). Display only. The rules that answer a request read the request itself
//! (`exec_rules.rs` and `classify_permission`), so nothing here allows or refuses anything.
//!
//! A credential in the request is hidden, a character that changes how the text is read is
//! written out, and whatever else is left out is counted: an owner never allows something
//! the card kept quiet about.
use regex::Regex;
use serde_json::{Map, Value};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

const HIDDEN: &str = "[hidden]";
/// Longer commands are cut, with the number of characters that are missing.
const COMMAND_LIMIT: usize = 20_000;
const DETAIL_LIMIT: usize = 2_000;
const VALUE_LIMIT: usize = 240;
/// The text of a change is cut here; a paired phone says how much is missing.
const CHANGE_LIMIT: usize = 12_000;
/// Lines that stay the same, kept on each side of a change to place it.
const AROUND: usize = 2;

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Card {
    pub(crate) tool: Option<String>,
    pub(crate) command: Option<String>,
    pub(crate) detail: Option<String>,
    /// The lines an edit takes away and adds, for a paired phone (owner, 26 December
    /// 2026). The window draws the step's own diff; a chat channel gets the size only.
    pub(crate) change: Option<String>,
}

/// `kind` and `body` are the daemon's reading of the request (`normalized_permission`),
/// `summary` the classifier's sentence, `given` the text the adapter sent, and `files`
/// what the step this request belongs to has already named.
pub(crate) struct Request<'a> {
    pub(crate) raw: &'a Value,
    pub(crate) kind: &'a str,
    pub(crate) body: &'a Value,
    pub(crate) category: &'a str,
    pub(crate) summary: &'a str,
    pub(crate) given: Option<&'a str>,
    pub(crate) files: Option<String>,
    /// The text of that step's change ([`patch`]): Codex's own request names only the step.
    pub(crate) patch: Option<String>,
    pub(crate) project: &'a Path,
}

pub(crate) fn describe(request: &Request) -> Card {
    let method = request.raw["method"].as_str().unwrap_or("");
    let (tool, command, parts) = if method.ends_with("requestApproval") {
        codex(method, &request.raw["params"], request)
    } else if request.raw["request"]["tool_name"].is_string() || request.raw["toolCall"].is_object() || request.raw["params"]["toolCall"].is_object() {
        tool_call(request)
    } else {
        // Nothing here to read. What the adapter wrote for a person stays; JSON does not.
        (None, None, request.given.filter(|text| !text.trim_start().starts_with(['{', '['])).map(str::to_owned).into_iter().collect())
    };
    let detail = one_line(&for_reading(&parts.iter().filter(|part| !part.trim().is_empty()).cloned().collect::<Vec<_>>().join(" · ")));
    Card {
        tool: tool.map(|tool| cut(&one_line(&for_reading(&tool)), 80)).filter(|tool| !tool.is_empty()),
        command: command.map(|command| cut(&for_reading(command.trim_matches([' ', '\n', '\t'])), COMMAND_LIMIT)).filter(|command| !command.is_empty()),
        detail: Some(cut(&detail, DETAIL_LIMIT)).filter(|detail| !detail.is_empty()),
        change: request.patch.clone().or_else(|| edit(request)),
    }
}

/// What a Codex step says it will change: `changes`, each with a path, a kind and a diff.
/// A new or a deleted file comes as its whole text.
pub(crate) fn patch(step: &Value, project: &Path) -> Option<String> {
    finished(step["changes"].as_array()?.iter().filter_map(|change| {
        let path = change["path"].as_str()?;
        let text = change["diff"].as_str().or(change["unified_diff"].as_str())?;
        let lines = match change["kind"]["type"].as_str().or(change["kind"].as_str()) {
            Some("add") => marked('+', text),
            Some("delete") => marked('-', text),
            _ => text.lines().filter(|line| !line.starts_with("+++ ") && !line.starts_with("--- ")).map(str::to_owned).collect(),
        };
        Some(under(path, project, lines))
    }).collect())
}

/// The same, read from the request of Claude's edit tools or of an agent that speaks ACP.
fn edit(request: &Request) -> Option<String> {
    let raw = request.raw;
    let named = raw["request"]["tool_name"].is_string();
    let body = if named { request.body } else { [&raw["params"]["toolCall"], &raw["toolCall"]].into_iter().find(|call| call.is_object())? };
    if named && !matches!(raw["request"]["tool_name"].as_str(), Some("Edit" | "MultiEdit" | "Write" | "NotebookEdit")) { return None; }
    let blocks: Vec<Vec<String>> = body["content"].as_array().into_iter().flatten().filter(|item| item["type"] == "diff").filter_map(|item| {
        Some(under(item["path"].as_str()?, request.project, between(item["oldText"].as_str().unwrap_or(""), item["newText"].as_str()?)))
    }).collect();
    if !blocks.is_empty() { return finished(blocks); }
    let parsed = body["rawInput"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).filter(Value::is_object);
    let input = if named { body } else { parsed.as_ref().unwrap_or(&body["rawInput"]) };
    let path = ["file_path", "filePath", "path", "notebook_path"].iter().find_map(|key| input[*key].as_str())?;
    let given = |from: &Value, keys: [&str; 3]| keys.iter().find_map(|key| from[*key].as_str()).map(str::to_owned);
    let swap = |from: &Value| Some(between(&given(from, ["old_string", "oldString", "old_str"])?, &given(from, ["new_string", "newString", "new_str"])?));
    let lines = match input["edits"].as_array() {
        Some(edits) => edits.iter().filter_map(swap).collect::<Vec<_>>().join(&"@@".to_owned()),
        None => swap(input).or_else(|| given(input, ["content", "contents", "new_source"]).map(|text| marked('+', &text)))?,
    };
    finished(vec![under(path, request.project, lines)])
}

fn marked(mark: char, text: &str) -> Vec<String> { text.lines().map(|line| format!("{mark}{line}")).collect() }

/// The change under its file's name. A file that holds secrets is named and no more: its
/// text would go to a phone, and hiding the values we recognise is not enough for it.
fn under(path: &str, project: &Path, lines: Vec<String>) -> Vec<String> {
    let mut out = vec![format!("@@ {}", near(path, project))];
    if retinue_agent_core::auto_approve::holds_secrets(path, project) { out.push(" A file that can hold secrets: read this change on the computer.".into()); } else { out.extend(lines); }
    out
}

/// What differs between two texts: one block, from the first line that differs to the last.
fn between(before: &str, after: &str) -> Vec<String> {
    let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let same = |lines: &[&str]| marked(' ', &lines.join("\n"));
    let mut out = same(&old[start.saturating_sub(AROUND)..start]);
    out.extend(old[start..old.len() - end].iter().map(|line| format!("-{line}")));
    out.extend(new[start..new.len() - end].iter().map(|line| format!("+{line}")));
    out.extend(same(&old[old.len() - end..(old.len() - end + AROUND).min(old.len())]));
    out
}

fn finished(blocks: Vec<Vec<String>>) -> Option<String> {
    let text = blocks.concat().join("\n");
    (!text.is_empty()).then(|| cut(&for_reading(&text), CHANGE_LIMIT))
}

type Parts = (Option<String>, Option<String>, Vec<String>);

/// Claude's tools, and a tool call of any agent that speaks ACP.
fn tool_call(request: &Request) -> Parts {
    let raw = request.raw;
    let named = raw["request"]["tool_name"].as_str();
    // An ACP request holds its call one level down, in either of two places.
    let body = if named.is_some() { request.body } else { [&raw["params"]["toolCall"], &raw["toolCall"]].into_iter().find(|call| call.is_object()).unwrap_or(request.body) };
    let tool = match named {
        Some(name) => Some(name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__")).map_or_else(|| name.to_owned(), |(server, tool)| format!("{server}: {tool}"))),
        None => body["kind"].as_str().filter(|kind| *kind != "other").map(|kind| match kind { "execute" => "Command".to_owned(), kind => capitalised(kind) }),
    };
    // A page or a screen: what would be typed is never written on the card.
    if matches!(request.category, "BROWSER" | "COMPUTER_INPUT") {
        return (tool, None, vec![request.summary.trim_start_matches("COMPUTER_INPUT: ").to_owned()]);
    }
    let parsed = body["rawInput"].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()).filter(Value::is_object);
    let input = if named.is_some() { body } else { parsed.as_ref().unwrap_or(&body["rawInput"]) };
    let empty = Map::new();
    let fields = input.as_object().unwrap_or(&empty);
    let runs = request.kind == "shell" || body["kind"] == "execute" || fields.contains_key("command");
    let command = if runs { words(&input["command"]).or_else(|| input.as_str().map(str::to_owned)) } else { None };
    let mut parts = Vec::new();
    let mut seen = vec!["command"];
    if command.is_some() {
        parts.extend(input["description"].as_str().map(str::to_owned));
        parts.extend(["cwd", "workdir"].iter().find_map(|key| elsewhere(input[*key].as_str(), request.project)));
        if input["dangerouslyDisableSandbox"] == true { parts.push("Runs outside the sandbox".into()); }
        if input["run_in_background"] == true { parts.push("Keeps running in the background".into()); }
        seen.extend(["description", "cwd", "workdir", "dangerouslyDisableSandbox", "run_in_background", "timeout"]);
    }
    let path = ["file_path", "filePath", "path", "notebook_path"].iter().find_map(|key| input[*key].as_str().map(|path| (*key, path.to_owned())));
    if let Some((key, path)) = &path {
        seen.push(key);
        parts.push(near(path, request.project));
    } else if command.is_none() {
        parts.extend(listed(&touched(body, request.project)));
    }
    // The text of an edit is `change`; this line only counts it.
    for key in ["content", "contents", "new_source"] {
        if let Some(text) = input[key].as_str() { seen.push(key); parts.push(count(text.lines().count(), "line")); }
    }
    let mut lines = |keys: [&'static str; 3]| { seen.extend(keys); keys.iter().find_map(|key| input[*key].as_str()).map(|text| count(text.lines().count(), "line")) };
    if let (Some(before), Some(after)) = (lines(["old_string", "oldString", "old_str"]), lines(["new_string", "newString", "new_str"])) { parts.push(format!("{before} replaced by {after}")); }
    if input["replace_all"] == true || input["replaceAll"] == true { parts.push("Every match in the file".into()); }
    seen.extend(["replace_all", "replaceAll"]);
    if let Some(edits) = input["edits"].as_array() { seen.push("edits"); parts.push(count(edits.len(), "change")); }
    parts.extend(rest(fields, &seen));
    if parts.is_empty() && command.is_none() {
        parts.extend(input.as_str().map(str::to_owned));
        // The agent's own title says what it wants when its request says nothing.
        if named.is_none() { parts.extend(request.given.filter(|text| !text.trim_start().starts_with(['{', '['])).map(str::to_owned)); }
    }
    (tool, command, parts)
}

fn codex(method: &str, params: &Value, request: &Request) -> Parts {
    let reason = params["reason"].as_str().map(str::to_owned);
    let folder = elsewhere(params["cwd"].as_str(), request.project);
    if method.starts_with("item/commandExecution/") {
        let mut parts: Vec<String> = Vec::new();
        if params["kind"] == "writeStdin" { parts.push("Types into a command that is already running".into()); }
        parts.extend(reason);
        if let Some(host) = params["networkApprovalContext"]["host"].as_str() {
            parts.push(format!("Connects to {host}{}", params["networkApprovalContext"]["protocol"].as_str().map(|protocol| format!(" ({protocol})")).unwrap_or_default()));
        }
        parts.extend(folder);
        parts.extend(access(&params["additionalPermissions"]));
        return (Some("Command".into()), words(&params["command"]), parts);
    }
    if method.starts_with("item/fileChange/") {
        let mut parts: Vec<String> = request.files.clone().into_iter().collect();
        parts.extend(reason);
        parts.extend(params["grantRoot"].as_str().map(|root| format!("Asks to write anywhere in {root}")));
        return (Some("File change".into()), None, parts);
    }
    if method.starts_with("item/permissions/") {
        let mut parts = access(&params["permissions"]);
        parts.extend(reason);
        parts.extend(folder);
        return (Some("More access".into()), None, parts);
    }
    let mut parts: Vec<String> = reason.into_iter().chain(folder).collect();
    parts.extend(rest(params.as_object().unwrap_or(&Map::new()), &["reason", "cwd", "command", "threadId", "turnId", "itemId", "startedAtMs"]));
    (None, words(&params["command"]), parts)
}

/// Everything a request for more access asks for: the owner grants all of it or none.
fn access(asked: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if asked["network"]["enabled"] == true { out.push("Use the network".to_owned()); }
    let files = &asked["fileSystem"];
    for (key, verb) in [("read", "Read"), ("write", "Write")] {
        let paths = files[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
        if !paths.is_empty() { out.push(format!("{verb} {}", paths.join(", "))); }
    }
    for entry in files["entries"].as_array().into_iter().flatten() {
        let path = &entry["path"];
        let place = path["path"].as_str().or(path["pattern"].as_str()).map(str::to_owned).unwrap_or_else(|| match path["value"]["kind"].as_str() {
            Some("root") => "the whole computer".into(),
            Some("project_roots") => format!("the project{}", path["value"]["subpath"].as_str().map(|sub| format!(" ({sub})")).unwrap_or_default()),
            Some("tmpdir" | "slash_tmp") => "the temporary folder".into(),
            _ => "a place Codex did not name".into(),
        });
        out.push(match entry["access"].as_str() { Some("read") => format!("Read {place}"), Some("write") => format!("Write {place}"), Some("deny") => format!("No access to {place}"), _ => place });
    }
    out
}

/// The fields nothing above has said, one short piece each.
fn rest(fields: &Map<String, Value>, seen: &[&str]) -> Vec<String> {
    fields.iter().filter(|(key, _)| !seen.contains(&key.as_str())).filter_map(|(key, value)| {
        if crate::diagnostics::is_secret_key(key) && !value.is_null() { return Some(format!("{key}: {HIDDEN}")); }
        let text = match value {
            Value::Null => return None,
            Value::String(text) if text.trim().is_empty() => return None,
            Value::String(text) => cut(&one_line(text), VALUE_LIMIT),
            Value::Array(items) if items.is_empty() => return None,
            Value::Array(items) => match words(value) { Some(text) if items.iter().all(Value::is_string) => cut(&one_line(&text), VALUE_LIMIT), _ => count(items.len(), "item") },
            Value::Object(map) if map.is_empty() => return None,
            Value::Object(map) => count(map.len(), "field"),
            other => other.to_string(),
        };
        Some(format!("{key}: {text}"))
    }).collect()
}

/// The files an ACP tool call names, in its locations or its diffs.
fn touched(call: &Value, project: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in call["locations"].as_array().into_iter().flatten().chain(call["content"].as_array().into_iter().flatten()) {
        if let Some(path) = item["path"].as_str().map(|path| near(path, project)) { if !out.contains(&path) { out.push(path); } }
    }
    out
}

/// "a.rs, b.rs, c.rs and 4 more files".
pub(crate) fn listed(paths: &[String]) -> Option<String> {
    let first = paths.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    (!first.is_empty()).then(|| if paths.len() > 3 { format!("{first} and {}", count(paths.len() - 3, "more file")) } else { first })
}

/// A path inside the project without the project in front of it.
pub(crate) fn near(path: &str, project: &Path) -> String {
    Path::new(path).strip_prefix(project).ok().map(|rest| rest.to_string_lossy().into_owned()).filter(|rest| !rest.is_empty()).unwrap_or_else(|| path.to_owned())
}

fn elsewhere(folder: Option<&str>, project: &Path) -> Option<String> {
    folder.filter(|folder| !folder.is_empty() && *folder != "." && Path::new(folder) != project).map(|folder| format!("In {folder}"))
}

fn words(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned).or_else(|| value.as_array().map(|parts| parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))).filter(|text| !text.trim().is_empty())
}

pub(crate) fn count(many: usize, what: &str) -> String { format!("{many} {what}{}", if many == 1 { "" } else { "s" }) }

fn capitalised(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// A carriage return and its like are white space too: they stay, for [`for_reading`] to show.
fn one_line(text: &str) -> String { text.split(|c: char| c.is_whitespace() && !changes_reading(c)).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ") }

fn cut(text: &str, limit: usize) -> String {
    let long = text.chars().count();
    if long <= limit { return text.to_owned(); }
    format!("{}… ({} more characters)", text.chars().take(limit).collect::<String>(), long - limit)
}

/// `text` as the owner should read it: credentials hidden, and every character that changes
/// how the rest is read (a direction mark, a zero-width character, a carriage return)
/// written out, as `\u{202E}`. None is dropped silently.
///
/// Credentials are found first, in the text without those characters, so `API_K<U+200B>EY`
/// is still a name; the characters are written into the result last, so writing them out
/// cannot bring a hidden value back.
pub(crate) fn for_reading(text: &str) -> String {
    let (mut plain, mut marks) = (String::with_capacity(text.len()), Vec::new());
    // Where each byte of `text` ended up in `plain`.
    let mut place = vec![0; text.len() + 1];
    let (mut chars, mut before) = (text.char_indices().peekable(), None);
    while let Some((at, c)) = chars.next() {
        place[at] = plain.len();
        // Part of one picture: the colour form of an emoji, or a joiner between two.
        let in_emoji = before.is_some_and(is_emoji) && (c == '\u{FE0F}' || (c == '\u{200D}' && chars.peek().is_some_and(|(_, next)| is_emoji(*next))));
        let stays = in_emoji || !changes_reading(c);
        if stays {
            plain.push(c);
        } else {
            // A line can end here, so what follows it is not part of a value before it.
            let ends_line = matches!(c, '\r' | '\u{B}' | '\u{C}' | '\u{85}' | '\u{2028}' | '\u{2029}');
            marks.push((plain.len(), c, usize::from(ends_line)));
            if ends_line { plain.push('\n'); }
        }
        before = if stays { Some(c) } else { None };
    }
    place[text.len()] = plain.len();
    let mut found = credentials(&plain);
    // And in the text as it came: `x<U+200B>sk-...` is one word without its mark.
    if !marks.is_empty() { found.extend(credentials(text).into_iter().map(|range| place[range.start]..place[range.end])); }
    found.sort_by_key(|range| range.start);
    let mut hidden: Vec<Range<usize>> = Vec::new();
    for range in found.into_iter().filter(|range| !range.is_empty()) {
        match hidden.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => hidden.push(range),
        }
    }
    let mut marks = marks.into_iter().peekable();
    let mut copy = |out: &mut String, mut from: usize, to: usize| {
        while let Some((at, c, width)) = marks.next_if(|(at, ..)| *at <= to) {
            // One inside a hidden value stands right after it.
            if at >= from {
                out.push_str(&plain[from..at]);
                from = (at + width).min(to);
            }
            out.push_str(&format!("\\u{{{:X}}}", u32::from(c)));
        }
        out.push_str(&plain[from..to]);
    };
    let (mut out, mut from) = (String::with_capacity(plain.len()), 0);
    for range in hidden {
        copy(&mut out, from, range.start);
        out.push_str(HIDDEN);
        from = range.end;
    }
    copy(&mut out, from, plain.len());
    out
}

/// Every character Unicode calls ignorable, because it draws nothing (direction marks,
/// zero-width characters, variation selectors, tags), the two line separators, and controls
/// other than a new line and a tab.
fn changes_reading(c: char) -> bool {
    matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
        | '\u{FFF0}'..='\u{FFF8}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}' | '\u{E0000}'..='\u{E0FFF}')
        || (c.is_control() && !matches!(c, '\n' | '\t'))
}

fn is_emoji(c: char) -> bool { matches!(c, '\u{2190}'..='\u{2BFF}' | '\u{FE0F}' | '\u{1F000}'..='\u{1FAFF}') }

/// Where the credentials in `text` are. The name stays (`API_KEY=[hidden]`), and so does a
/// reference such as `$API_KEY`, which gives nothing away. A long path or a commit is not a
/// credential: hiding what a command acts on would hide what the owner allows. Nothing that
/// runs is hidden either: `TOKEN= rm x`, a command on the next line and one inside the value
/// (`TOKEN="x$(rm y)"`) all stay on the card.
fn credentials(text: &str) -> Vec<Range<usize>> {
    static NAMED: OnceLock<Vec<Regex>> = OnceLock::new();
    static SHAPED: OnceLock<Vec<Regex>> = OnceLock::new();
    const VALUE: &str = r#"(\\?"[^"]*"|'[^']*'|[^\s"'`;&|<>(){},\\]+)"#;
    let compiled = |patterns: Vec<String>| patterns.iter().filter_map(|pattern| Regex::new(pattern).ok()).collect::<Vec<_>>();
    let named = NAMED.get_or_init(|| compiled(vec![
        // `Authorization: Basic x`, `Bearer x`.
        r#"(?i)((?:authorization\\?["']?[ \t]*[=:][ \t]*\\?["']?(?:bearer|basic|token)|\bbearer)[ \t]+)([A-Za-z0-9._~+/=-]{8,})"#.into(),
        // `API_KEY=x`, `"token": "x"`, `password: x`.
        format!(r#"(?i)((?:secret|token|password|passwd|passphrase|api[-_]?key|access[-_]?key|private[-_]?key|credential|authorization|cookie|[-_]pass|[-_]pwd)\\?["']?(?:=|[ \t]+=[ \t]*|[ \t]*:[ \t]*)){VALUE}"#),
        // `--token x`.
        format!(r#"(?i)(\s--?[\w-]*(?:secret|token|password|passphrase|api-?key|access-?key)[ \t]+){VALUE}"#),
        // `curl -u name:x`, `https://name:x@host`.
        r#"(\b(?:curl|wget|https?)\b[^\n]*?\s(?:-u|--user)[ \t]+["']?[^\s:"']+:)([^\s"']+)"#.into(),
        r#"(://[^\s/:@"']*:)([^\s@/"']+)@"#.into(),
        // `"Cookie: a=x; b=y"`: inside the quotes a `;` ends nothing.
        r#"(?i)(["'](?:set-)?cookie:[ \t]*)([^"'\n]+)"#.into(),
    ]));
    let shaped = SHAPED.get_or_init(|| compiled(vec![
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----(?:(?:\s|\\n)*[A-Za-z0-9+/=]{40,})+".into(),
        r"\b(?:sk|xai|glpat|gsk|hf|npm|xapp)[-_][A-Za-z0-9_-]{16,}".into(),
        r"\b(?:gh[pousr]|github_pat)_[A-Za-z0-9_]{16,}".into(),
        r"\bxox[a-z]-[A-Za-z0-9-]{10,}".into(),
        r"\b(?:AKIA|ASIA)[0-9A-Z]{12,}".into(),
        r"\bAIza[A-Za-z0-9_-]{30,}".into(),
        r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9._-]+".into(),
        r"[A-Za-z0-9+=]{40,}".into(),
    ]));
    let mut found = Vec::new();
    for (index, pattern) in named.iter().enumerate() {
        for value in pattern.captures_iter(text).filter_map(|captures| captures.get(2)) {
            let quotes = |mark: char| matches!(mark, '"' | '\'' | '\\');
            let start = value.end() - value.as_str().trim_start_matches(quotes).len();
            let word = value.as_str().trim_matches(quotes);
            let scheme = ["bearer", "basic", "token"].iter().any(|scheme| word.eq_ignore_ascii_case(scheme));
            if word.is_empty() || scheme || (index == 3 && word.bytes().all(|byte| byte.is_ascii_digit())) { continue; }
            match runs_or_refers(word) {
                None => found.push(value.range()),
                Some(stays) => found.extend([start..start + stays.start, start + stays.end..start + word.len()]),
            }
        }
    }
    for word in shaped.iter().flat_map(|pattern| pattern.find_iter(text)) {
        let bytes = word.as_str().as_bytes();
        let mixed = bytes.iter().any(u8::is_ascii_digit) && bytes.iter().any(u8::is_ascii_alphabetic);
        let commit = bytes.len() == 40 && bytes.iter().all(u8::is_ascii_hexdigit);
        if (mixed && !commit) || bytes.starts_with(b"-----") { found.push(word.range()); }
    }
    found
}

/// The part of a credential's value that is not a credential: a reference (`$KEY`, `%KEY%`),
/// or anything the shell would run in it.
fn runs_or_refers(value: &str) -> Option<Range<usize>> {
    let name = value.trim_start_matches(['$', '%', '{']).trim_end_matches(['}', '%']);
    if value.starts_with(['$', '%']) && !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') { return Some(0..value.len()); }
    // Without quotes the value ends before the bracket: `x$` of `x$(rm y)`.
    let start = ["$(", "${", "`"].iter().filter_map(|mark| value.find(mark)).chain(value.ends_with('$').then(|| value.len() - 1)).min()?;
    let end = value.rfind([')', '`', '}']).filter(|end| *end > start).map_or(value.len(), |end| end + 1);
    Some(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The card for one request, read exactly as the daemon reads it.
    fn card(provider: &str, raw: Value, given: Option<&str>, files: Option<&str>) -> Card {
        let project = Path::new("/work/shop");
        let (kind, body) = crate::normalized_permission(provider, &raw);
        let classified = retinue_agent_core::classify_permission(&kind, &body, project);
        describe(&Request { raw: &raw, kind: &kind, body: &body, category: classified.category, summary: &classified.summary, given, files: files.map(str::to_owned), patch: None, project })
    }
    fn claude(tool: &str, input: Value) -> Card {
        let given = input.to_string();
        card("claude", json!({"type": "control_request", "request_id": "r-1", "request": {"subtype": "can_use_tool", "tool_name": tool, "input": input}}), Some(&given), None)
    }
    fn codex(what: &str, mut params: Value, files: Option<&str>) -> Card {
        for (key, value) in [("threadId", json!("thread-secret")), ("turnId", json!("turn-1")), ("itemId", json!("item-1")), ("startedAtMs", json!(1_766_000_000_000_u64))] { params[key] = value; }
        let given = params.to_string();
        card("codex", json!({"id": 7, "method": format!("item/{what}/requestApproval"), "params": params}), Some(&given), files)
    }
    fn is(card: Card, tool: Option<&str>, command: Option<&str>, detail: Option<&str>) {
        assert_eq!((card.tool.as_deref(), card.command.as_deref(), card.detail.as_deref()), (tool, command, detail));
    }

    #[test]
    fn claude_says_the_tool_the_command_and_what_it_is_for() {
        is(claude("Bash", json!({"command": "npm test\nnpm run lint", "description": "Check the shop", "timeout": 60000})), Some("Bash"), Some("npm test\nnpm run lint"), Some("Check the shop"));
        is(claude("Bash", json!({"command": "make", "dangerouslyDisableSandbox": true, "run_in_background": true})), Some("Bash"), Some("make"), Some("Runs outside the sandbox · Keeps running in the background"));
        is(claude("Write", json!({"file_path": "/work/shop/src/till.rs", "content": "one\ntwo\n"})), Some("Write"), None, Some("src/till.rs · 2 lines"));
        is(claude("Edit", json!({"file_path": "/etc/hosts", "old_string": "a", "new_string": "b\nc", "replace_all": true})), Some("Edit"), None, Some("/etc/hosts · 1 line replaced by 2 lines · Every match in the file"));
        is(claude("WebFetch", json!({"url": "https://example.com/prices", "prompt": "Read the prices"})), Some("WebFetch"), None, Some("prompt: Read the prices · url: https://example.com/prices"));
        is(claude("mcp__tracker__create_issue", json!({"title": "Broken till", "labels": ["bug", "till"], "body": {"a": 1}, "apiKey": "abc", "assignee": null})), Some("tracker: create_issue"), None,
            Some("apiKey: [hidden] · body: 1 field · labels: bug till · title: Broken till"));
    }

    #[test]
    fn codex_says_what_it_wants_without_its_own_ids() {
        is(codex("commandExecution", json!({"command": "/bin/bash -lc 'cargo test'", "cwd": "/work/shop", "reason": "Needs to write outside the sandbox"}), None), Some("Command"), Some("/bin/bash -lc 'cargo test'"), Some("Needs to write outside the sandbox"));
        is(codex("commandExecution", json!({"command": "curl example.com", "cwd": "/tmp", "kind": "command", "networkApprovalContext": {"host": "example.com", "protocol": "https"}, "additionalPermissions": {"network": {"enabled": true}}}), None),
            Some("Command"), Some("curl example.com"), Some("Connects to example.com (https) · In /tmp · Use the network"));
        is(codex("commandExecution", json!({"command": "y", "kind": "writeStdin"}), None), Some("Command"), Some("y"), Some("Types into a command that is already running"));
        is(codex("fileChange", json!({"grantRoot": "/work"}), Some("src/till.rs and 2 more files")), Some("File change"), None, Some("src/till.rs and 2 more files · Asks to write anywhere in /work"));
        is(codex("permissions", json!({"cwd": "/work/shop", "reason": "Fetch the packages", "permissions": {"network": {"enabled": true}, "fileSystem": {"read": ["/opt/a"], "write": ["/opt/b", "/opt/c"],
            "entries": [{"access": "write", "path": {"type": "special", "value": {"kind": "root"}}}, {"access": "deny", "path": {"type": "path", "path": "/etc"}}]}}}), None),
            Some("More access"), None, Some("Use the network · Read /opt/a · Write /opt/b, /opt/c · Write the whole computer · No access to /etc · Fetch the packages"));
        let unknown = codex("somethingNew", json!({"target": "x"}), None);
        is(unknown, None, None, Some("target: x"));
    }

    #[test]
    fn an_acp_agent_says_the_same() {
        let ask = |call: Value| card("opencode", json!({"sessionId": "native", "toolCall": call, "options": []}), None, None);
        is(ask(json!({"toolCallId": "c", "title": "npm test", "kind": "execute", "rawInput": {"command": "npm test", "description": "Check the shop"}})), Some("Command"), Some("npm test"), Some("Check the shop"));
        is(ask(json!({"title": "Run command", "rawInput": "echo safe"})), None, Some("echo safe"), None);
        is(ask(json!({"title": "Edit", "kind": "edit", "rawInput": "{\"replaceAll\":true}", "locations": [{"path": "/work/shop/a.rs"}, {"path": "/work/shop/b.rs"}], "content": [{"type": "diff", "path": "/work/shop/a.rs", "newText": "long"}]})),
            Some("Edit"), None, Some("a.rs, b.rs · Every match in the file"));
        is(ask(json!({"title": "Something", "kind": "other"})), None, None, None);
    }

    #[test]
    fn an_edit_carries_the_lines_it_changes() {
        let change = |card: Card| card.change.unwrap_or_default();
        assert_eq!(change(claude("Edit", json!({"file_path": "/work/shop/src/till.rs", "old_string": "a\nb\nc\nd\ne", "new_string": "a\nb\nX\nd\ne"}))), "@@ src/till.rs\n a\n b\n-c\n+X\n d\n e");
        assert_eq!(change(claude("Write", json!({"file_path": "/work/shop/new.txt", "content": "one\ntwo\n"}))), "@@ new.txt\n+one\n+two");
        assert_eq!(change(claude("MultiEdit", json!({"file_path": "/work/shop/a.rs", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c", "new_string": ""}]}))), "@@ a.rs\n-a\n+b\n@@\n-c");
        assert_eq!(change(claude("Bash", json!({"command": "ls"}))), "");
        // A credential is hidden, and a file made to hold them is only named.
        let hidden = change(claude("Write", json!({"file_path": "/work/shop/run.sh", "content": "export API_KEY=abc123def456"})));
        assert_eq!(hidden, "@@ run.sh\n+export API_KEY=[hidden]");
        let secret = change(claude("Write", json!({"file_path": "/work/shop/.env", "content": "SHOP=hunter2"})));
        assert!(secret.starts_with("@@ .env\n A file that can hold secrets") && !secret.contains("hunter2"), "{secret}");
        // An ACP agent sends whole texts; only what differs is shown.
        let acp = card("opencode", json!({"sessionId": "native", "options": [], "toolCall": {"kind": "edit", "rawInput": {}, "content": [{"type": "diff", "path": "/work/shop/a.rs", "oldText": "1\n2\n3\n4\n5\n6", "newText": "1\n2\n3\n4\n5\nsix"}]}}), None, None);
        assert_eq!(change(acp), "@@ a.rs\n 4\n 5\n-6\n+six");
        let codex = json!({"changes": [{"path": "/work/shop/a.rs", "kind": {"type": "update"}, "diff": "--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y"}, {"path": "/work/shop/b.rs", "kind": {"type": "add"}, "diff": "new\n"}]});
        assert_eq!(patch(&codex, Path::new("/work/shop")).unwrap(), "@@ a.rs\n@@ -1 +1 @@\n-x\n+y\n@@ b.rs\n+new");
        let long = change(claude("Write", json!({"file_path": "/work/shop/big.txt", "content": "word\n".repeat(20_000)})));
        assert!(long.ends_with("more characters)") && long.len() < CHANGE_LIMIT + 60);
    }

    /// A page or a screen: what would be typed can be a password.
    #[test]
    fn typed_text_is_never_on_the_card() {
        let (_, body) = crate::normalized_permission("claude", &json!({"request": {"tool_name": "browser_type", "input": {"text": "hunter2"}}}));
        let raw = json!({"request": {"tool_name": "browser_type", "input": body}});
        let card = describe(&Request { raw: &raw, kind: "browser_type", body: &raw["request"]["input"], category: "BROWSER", summary: "Type on a page", given: Some("{\"text\":\"hunter2\"}"), files: None, patch: None, project: Path::new("/work") });
        is(card, Some("browser_type"), None, Some("Type on a page"));
    }

    #[test]
    fn what_an_adapter_wrote_for_a_person_stays_and_json_does_not() {
        let raw = json!({"method": "mcpServer/elicitation/request", "params": {}});
        is(card("codex", raw.clone(), Some("May I look at your calendar?"), None), None, None, Some("May I look at your calendar?"));
        is(card("codex", raw, Some("{\"a\":1}"), None), None, None, None);
    }

    #[test]
    fn a_credential_is_hidden_and_the_rest_of_the_command_is_not() {
        // In pieces, so that the secret scan does not take this file for a leak.
        let basic = format!("{} https://api.example.com -u me:hunter2", "curl");
        let key = format!("echo -----BEGIN RSA {0}-----\n{1}\n{1}\n-----END RSA {0}-----; rm -rf build", "PRIVATE KEY", "MIIE0123".repeat(8));
        assert_eq!(for_reading(&key), format!("echo [hidden]\n-----END RSA {}-----; rm -rf build", "PRIVATE KEY"));
        for (command, shown) in [
            ("fetch -H \"Authorization: Bearer abcdef123456\" https://api.example.com", "fetch -H \"Authorization: Bearer [hidden]\" https://api.example.com"),
            ("fetch -H 'Authorization: Bearer $API_TOKEN' x", "fetch -H 'Authorization: Bearer $API_TOKEN' x"),
            ("GITHUB_TOKEN=abc123 npm publish --otp 1", "GITHUB_TOKEN=[hidden] npm publish --otp 1"),
            ("export DB_PASS='two words' && run", "export DB_PASS=[hidden] && run"),
            ("login --password hunter2 --user me", "login --password [hidden] --user me"),
            (&basic, "curl https://api.example.com -u me:[hidden]"),
            ("git clone https://me:hunter2@example.com/a.git", "git clone https://me:[hidden]@example.com/a.git"),
            ("curl 'https://x.test/?token=abc123&page=2'", "curl 'https://x.test/?token=[hidden]&page=2'"),
            ("post '{\"api_key\":\"abc 123\",\"max\":5}'", "post '{\"api_key\":[hidden],\"max\":5}'"),
            ("echo sk-test-notarealkey0123456789 ghp_abcdefghij0123456789", "echo [hidden] [hidden]"),
            ("save 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", "save [hidden]"),
            ("fetch -H 'Authorization: token 0123456789ab'", "fetch -H 'Authorization: token [hidden]'"),
            // Nothing that runs is hidden with it.
            ("TOKEN= rm -rf build", "TOKEN= rm -rf build"),
            ("echo token:\nrm -rf build", "echo token:\nrm -rf build"),
            ("npm login --token\nrm -rf build", "npm login --token\nrm -rf build"),
            ("TOKEN=\"x$(rm -rf build)y\" npm test", "TOKEN=\"[hidden]$(rm -rf build)[hidden]\" npm test"),
            ("TOKEN=\"$(rm -rf build)\" npm test", "TOKEN=\"$(rm -rf build)\" npm test"),
            ("TOKEN=\"x$(rm \"a\")\"", "TOKEN=\"[hidden]$(rm \"a\")\""),
            ("PASSWORD=\"x`rm -rf build`\"", "PASSWORD=\"[hidden]`rm -rf build`\""),
            ("PASSWORD='pa$$word' run", "PASSWORD=[hidden] run"),
            ("fetch -H 'Cookie: a=one; b=two' x", "fetch -H 'Cookie: [hidden]' x"),
            ("API_KEY=${KEY} API_KEY=%KEY% run", "API_KEY=${KEY} API_KEY=%KEY% run"),
            ("TOKEN=x$(rm -rf build) npm test", "TOKEN=[hidden]$(rm -rf build) npm test"),
            // What a command acts on stays readable.
            ("docker run --user root:root -u 1000:1000 shop", "docker run --user root:root -u 1000:1000 shop"),
            ("echo basic authentication", "echo basic authentication"),
            ("git checkout 0123456789abcdef0123456789abcdef01234567", "git checkout 0123456789abcdef0123456789abcdef01234567"),
            ("rm -rf /home/me/projects/shop-2026/crates/a-very-long-folder-name-1/target", "rm -rf /home/me/projects/shop-2026/crates/a-very-long-folder-name-1/target"),
            ("ask --max-tokens 4000 --token-file ~/.t", "ask --max-tokens 4000 --token-file ~/.t"),
            ("cat src/token.rs tests/password_reset_2026.ts", "cat src/token.rs tests/password_reset_2026.ts"),
        ] {
            assert_eq!(for_reading(command), shown);
            assert_eq!(for_reading(shown), shown, "reading it twice changes nothing");
        }
    }

    /// Text on a card is shown, never obeyed: a direction mark can turn a file name round, a
    /// carriage return can write over the start of a line.
    #[test]
    fn a_character_that_changes_how_text_is_read_is_written_out() {
        for (command, shown) in [
            ("open photo\u{202E}gnp.sh", "open photo\\u{202E}gnp.sh"),
            ("rm -rf build\recho safe", "rm -rf build\\u{D}echo safe"),
            ("a\u{2066}b\u{2069}c\u{200F}d\u{61C}e\u{2060}f\u{FEFF}g\u{200D}h", "a\\u{2066}b\\u{2069}c\\u{200F}d\\u{61C}e\\u{2060}f\\u{FEFF}g\\u{200D}h"),
            ("\u{1B}[2Kls\u{0}\u{7F}\u{9B}1m", "\\u{1B}[2Kls\\u{0}\\u{7F}\\u{9B}1m"),
            ("one\n\ttwo \u{1F469}\u{200D}\u{1F4BB} caf\u{E9}", "one\n\ttwo \u{1F469}\u{200D}\u{1F4BB} caf\u{E9}"),
            ("ok \u{2764}\u{FE0F}\u{200D}\u{1F525} a\u{FE0F}\u{200D}\u{2764}", "ok \u{2764}\u{FE0F}\u{200D}\u{1F525} a\\u{FE0F}\\u{200D}\u{2764}"),
            // It cannot carry a credential past the rules, and writing it out brings none back.
            ("API_K\u{200B}EY=abc123 run", "API_K\\u{200B}EY=[hidden] run"),
            ("API_K\u{FE0F}EY=abc123 run", "API_K\\u{FE0F}EY=[hidden] run"),
            ("API_KEY\u{202E}=abc123 run", "API_KEY\\u{202E}=[hidden] run"),
            ("API_KEY=ab\u{202E}c123 run", "API_KEY=[hidden]\\u{202E} run"),
            ("API_KEY=\u{200B}abc123\u{200B} run", "API_KEY=\\u{200B}[hidden]\\u{200B} run"),
            ("echo x\u{200B}sk-test-notarealkey0123456789", "echo x\\u{200B}[hidden]"),
            // Typed into a running command, a carriage return ends the line.
            ("TOKEN=abc\rrm -rf build", "TOKEN=[hidden]\\u{D}rm -rf build"),
        ] {
            assert_eq!(for_reading(command), shown);
            assert_eq!(for_reading(shown), shown, "reading it twice changes nothing");
        }
        is(claude("Bash", json!({"command": "ls\r", "description": "Look\rRemove\u{202E} it"})), Some("Bash"), Some("ls\\u{D}"), Some("Look\\u{D}Remove\\u{202E} it"));
        is(claude("Write", json!({"file_path": "/work/shop/a\u{202E}sr.exe", "note": "x\ry"})), Some("Write"), None, Some("a\\u{202E}sr.exe · note: x\\u{D}y"));
        assert_eq!(claude("mcp__tracker__cre\u{200B}ate", json!({})).tool.as_deref(), Some("tracker: cre\\u{200B}ate"));
    }

    #[test]
    fn a_very_long_command_says_how_much_is_missing() {
        let long = "x ".repeat(COMMAND_LIMIT);
        let command = claude("Bash", json!({"command": long})).command.unwrap();
        assert!(command.ends_with(&format!("… ({} more characters)", COMMAND_LIMIT - 1)), "{}", &command[command.len() - 60..]);
    }
}
