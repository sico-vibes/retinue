//! Desktop-only registration of the stable, token-free Retinue MCP command.

use super::*;
use retinue_runtime::ResolvedCommand;
use std::{fs, io, ops::Range, process::Stdio};

const OWNERSHIP: &str = "mcp.external.clients";
const CLI_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(test)]
type TestRunner = fn(Client, &Path, &[String]) -> Result<Vec<u8>, ()>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Client {
    Claude,
    Codex,
    OpenCode,
    Cursor,
}

const CLIENTS: [Client; 4] = [Client::Claude, Client::Codex, Client::OpenCode, Client::Cursor];

impl Client {
    fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude-code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Cursor => "cursor",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Cursor => "Cursor",
        }
    }

    #[cfg(not(test))]
    fn cli(self) -> &'static str {
        // Cursor's command-line tool is `agent`, not `cursor` (the table in
        // `agent_install::ROWS` says the same). A `cursor` binary is the editor.
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Cursor => "agent",
        }
    }

    fn path(self, env: &Environment) -> Option<PathBuf> {
        let home = env.home.as_deref();
        match self {
            Self::Claude => env.claude_dir.as_deref().or(home).map(|dir| dir.join(".claude.json")),
            Self::Codex => env.codex_dir.clone().or_else(|| home.map(|dir| dir.join(".codex"))).map(|dir| dir.join("config.toml")),
            Self::Cursor => home.map(|dir| dir.join(".cursor/mcp.json")),
            // OpenCode's own docs use opencode.jsonc, and only one form per
            // directory is expected. Prefer the .jsonc the owner has when it
            // exists; otherwise keep the historical opencode.json path.
            Self::OpenCode => env.opencode_dir.as_ref().map(|dir| {
                let jsonc = dir.join("opencode.jsonc");
                if jsonc.is_file() { jsonc } else { dir.join("opencode.json") }
            }),
        }
    }

    fn section(self) -> &'static [&'static str] {
        if self == Self::OpenCode { &["mcp", "servers"] } else { &["mcpServers"] }
    }

    fn expected(self, registration: &Value) -> Value {
        match self {
            Self::OpenCode => {
                let mut argv = vec![registration["command"].clone()];
                argv.extend(registration["args"].as_array().unwrap().iter().cloned());
                json!({"type":"local","command":argv})
            }
            Self::Cursor => {
                let mut entry = registration.clone();
                entry["type"] = json!("stdio");
                entry
            }
            _ => registration.clone(),
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Environment {
    home: Option<PathBuf>,
    claude_dir: Option<PathBuf>,
    codex_dir: Option<PathBuf>,
    opencode_dir: Option<PathBuf>,
    cursor_app: Option<PathBuf>,
    #[cfg(not(test))]
    managed_root: Option<PathBuf>,
    #[cfg(test)]
    runner: Option<TestRunner>,
}

impl Environment {
    fn for_state(st: &AppState) -> Self {
        #[cfg(test)]
        return st.external.client_fixture.lock().unwrap().clone().unwrap_or_default();
        #[cfg(not(test))]
        {
            let dir = |key| std::env::var_os(key).filter(|value| !value.is_empty()).map(PathBuf::from);
            let home = dir(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
            let opencode_dir = dir("OPENCODE_CONFIG_DIR").or_else(|| {
                dir("XDG_CONFIG_HOME").or_else(|| home.as_ref().map(|home| home.join(".config")))
                    .map(|config| config.join("opencode"))
            });
            let cursor_app = if cfg!(windows) {
                dir("LOCALAPPDATA").map(|dir| dir.join("Programs/cursor/Cursor.exe"))
            } else if cfg!(target_os = "macos") {
                Some(PathBuf::from("/Applications/Cursor.app/Contents/MacOS/Cursor"))
            } else {
                None
            };
            Self { home, claude_dir: dir("CLAUDE_CONFIG_DIR"), codex_dir: dir("CODEX_HOME"),
                opencode_dir, cursor_app, managed_root: crate::agent_install::managed_root(st) }
        }
    }

    fn executable(&self, client: Client) -> Option<ResolvedCommand> {
        #[cfg(test)]
        {
            let _ = client;
            None
        }
        #[cfg(not(test))]
        {
            retinue_runtime::resolve_command(client.cli()).filter(|command| {
                command.executable.is_absolute() && (client == Client::Cursor ||
                    !command.executable.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat")))
            }).or_else(|| {
                let root = self.managed_root.as_deref()?;
                retinue_runtime::managed_entry(root, client.cli()).map(|entry| entry.command)
            })
        }
    }

    fn installed(&self, client: Client) -> bool {
        #[cfg(test)]
        if client != Client::Cursor { return self.runner.is_some(); }
        self.executable(client).is_some() || (client == Client::Cursor && self.cursor_app.as_ref().is_some_and(|path| path.is_file()))
    }

    async fn run(&self, client: Client, path: &Path, args: &[String], read: bool) -> Result<Vec<u8>, ()> {
        #[cfg(test)]
        if let Some(run) = self.runner { return run(client, path, args); }
        let resolved = self.executable(client).ok_or(())?;
        let home = self.home.as_ref().ok_or(())?;
        let mut command = tokio::process::Command::new(&resolved.executable);
        retinue_process::prepare_command(&mut command);
        command.args(&resolved.args).args(args).current_dir(home)
            .stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        let config_dir = path.parent().ok_or(())?;
        if client == Client::Codex {
            command.env("CODEX_HOME", config_dir);
        } else if client == Client::OpenCode {
            command.env("OPENCODE_CONFIG_DIR", config_dir);
        } else if self.claude_dir.is_some() {
            command.env("CLAUDE_CONFIG_DIR", config_dir);
        }
        command.stdout(if read { Stdio::piped() } else { Stdio::null() });
        let mut child = command.spawn().map_err(|_| ())?;
        // On Windows prepare_command starts suspended so the job owns the
        // child before it can spawn anything. Attaching also resumes it.
        let tree = retinue_process::ProcessTree::attach(&mut child).map_err(|_| ())?;
        let output = match tokio::time::timeout(CLI_TIMEOUT, child.wait_with_output()).await {
            Ok(output) => output.map_err(|_| ())?,
            Err(_) => {
                let _ = tree.kill_tree().await;
                return Err(());
            }
        };
        output.status.success().then_some(output.stdout).ok_or(())
    }
}

fn internal(message: &str) -> DispatchError {
    derr("internal", message, StatusCode::INTERNAL_SERVER_ERROR)
}

fn ownership(st: &AppState) -> Result<Value, DispatchError> {
    let settings = st.db.settings().map_err(|_| internal("Retinue could not read its MCP registrations."))?;
    Ok(if settings[OWNERSHIP].is_object() { settings[OWNERSHIP].clone() } else { json!({}) })
}

// Use the data-folder copy on every distribution, including packaged builds.
// It stays outside WindowsApps and the install folder.
fn registration(st: &AppState) -> Option<Value> {
    let bridge = data_dir(st)?.join(BRIDGE_FILE);
    Some(json!({"command": bridge.to_str()?, "args": ["mcp-server", "--endpoint", endpoint_path(st)?.to_str()?]}))
}

fn matches(entry: &Value, expected: &Value) -> bool {
    if expected["type"] == "local" { return entry == expected; }
    entry["command"] == expected["command"] && entry["args"] == expected["args"]
        && entry.get("type").is_none_or(|kind| kind == "stdio")
}

// Strip // and /* */ comments and trailing commas so JSONC validates with the
// strict serde_json parser. Only the validation copy is cleaned; edits keep the
// original bytes so the owner's comments and formatting survive.
fn strip_jsonc(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < input.len() {
        let byte = input[i];
        if in_string {
            out.push(byte);
            if escaped { escaped = false; }
            else if byte == b'\\' { escaped = true; }
            else if byte == b'"' { in_string = false; }
            i += 1;
            continue;
        }
        if byte == b'"' { in_string = true; out.push(byte); i += 1; continue; }
        if byte == b'/' && i + 1 < input.len() {
            if input[i + 1] == b'/' {
                i += 2;
                while i < input.len() && input[i] != b'\n' { i += 1; }
                continue;
            }
            if input[i + 1] == b'*' {
                i += 2;
                while i + 1 < input.len() && !(input[i] == b'*' && input[i + 1] == b'/') { i += 1; }
                i = (i + 2).min(input.len());
                continue;
            }
        }
        out.push(byte);
        i += 1;
    }
    strip_trailing_commas(&out)
}

fn strip_trailing_commas(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < input.len() {
        let byte = input[i];
        if in_string {
            out.push(byte);
            if escaped { escaped = false; }
            else if byte == b'\\' { escaped = true; }
            else if byte == b'"' { in_string = false; }
            i += 1;
            continue;
        }
        if byte == b'"' { in_string = true; out.push(byte); i += 1; continue; }
        if byte == b',' {
            let mut next = i + 1;
            while next < input.len() && input[next].is_ascii_whitespace() { next += 1; }
            if next < input.len() && (input[next] == b'}' || input[next] == b']') { i += 1; continue; }
        }
        out.push(byte);
        i += 1;
    }
    out
}

fn read_config_bytes(path: &Path, jsonc: bool) -> Result<(Option<Vec<u8>>, Value), ()> {
    let original = match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(()),
    };
    let value = if let Some(bytes) = &original {
        let body = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let parsed = if jsonc { strip_jsonc(body) } else { body.to_vec() };
        serde_json::from_slice::<Value>(&parsed).map_err(|_| ())?
    } else {
        json!({})
    };
    if !value.is_object() { return Err(()); }
    Ok((original, value))
}

#[cfg(test)]
fn read_json(path: &Path) -> Result<(Option<Vec<u8>>, Value), ()> {
    read_config_bytes(path, false)
}

fn read_config(client: Client, path: &Path) -> Result<(Option<Vec<u8>>, Value), ()> {
    read_config_bytes(path, client == Client::OpenCode)
}

fn json_entry<'a>(doc: &'a Value, section: &[&str]) -> Result<Option<&'a Value>, ()> {
    let mut current = doc;
    for key in section {
        let Some(value) = current.get(*key) else { return Ok(None) };
        if !value.is_object() { return Err(()); }
        current = value;
    }
    Ok(current.get("retinue"))
}

struct Member {
    key: String,
    start: usize,
    value: Range<usize>,
}

// End (exclusive) of the JSON value starting at `start`, tolerating the
// comments and trailing commas JSONC allows inside objects and arrays. A strict
// serde parse of a value span would fail on a comment nested inside it.
fn value_end(bytes: &[u8], start: usize) -> Result<usize, ()> {
    match bytes.get(start) {
        Some(b'{') | Some(b'[') => {
            let mut depth = 0i32;
            let mut i = start;
            let mut in_string = false;
            let mut escaped = false;
            while i < bytes.len() {
                let byte = bytes[i];
                if in_string {
                    if escaped { escaped = false; }
                    else if byte == b'\\' { escaped = true; }
                    else if byte == b'"' { in_string = false; }
                    i += 1;
                    continue;
                }
                if byte == b'"' { in_string = true; i += 1; continue; }
                if byte == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    i += 2;
                    while i < bytes.len() && bytes[i] != b'\n' { i += 1; }
                    continue;
                }
                if byte == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                    i += 2;
                    while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') { i += 1; }
                    i = (i + 2).min(bytes.len());
                    continue;
                }
                match byte {
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 { return Ok(i + 1); }
                    }
                    _ => {}
                }
                i += 1;
            }
            Err(())
        }
        Some(b'"') => {
            let mut i = start + 1;
            let mut escaped = false;
            while i < bytes.len() {
                let byte = bytes[i];
                if escaped { escaped = false; }
                else if byte == b'\\' { escaped = true; }
                else if byte == b'"' { return Ok(i + 1); }
                i += 1;
            }
            Err(())
        }
        Some(_) => {
            let mut i = start;
            while i < bytes.len() && !matches!(bytes[i], b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n') { i += 1; }
            Ok(i)
        }
        None => Err(()),
    }
}

// The whole document is already validated. Find member spans so edits preserve
// whitespace, key order, and even the original spelling of other JSON values.
fn members(bytes: &[u8], mut offset: usize) -> Result<Vec<Member>, ()> {
    // Skip ASCII whitespace and JSONC comments between members.
    fn skip(bytes: &[u8], mut at: usize) -> usize {
        loop {
            while at < bytes.len() && bytes[at].is_ascii_whitespace() { at += 1; }
            if at + 1 < bytes.len() && bytes[at] == b'/' {
                if bytes[at + 1] == b'/' {
                    at += 2;
                    while at < bytes.len() && bytes[at] != b'\n' { at += 1; }
                    continue;
                }
                if bytes[at + 1] == b'*' {
                    at += 2;
                    while at + 1 < bytes.len() && !(bytes[at] == b'*' && bytes[at + 1] == b'/') { at += 1; }
                    at = (at + 2).min(bytes.len());
                    continue;
                }
            }
            return at;
        }
    }

    let mut members: Vec<Member> = Vec::new();
    offset += 1;
    loop {
        let start = skip(bytes, offset);
        if bytes[start] == b'}' { return Ok(members); }
        let mut key = serde_json::Deserializer::from_slice(&bytes[start..]).into_iter::<String>();
        let name = key.next().ok_or(())?.map_err(|_| ())?;
        if members.iter().any(|member| member.key == name) { return Err(()); }
        let value_start = skip(bytes, skip(bytes, start + key.byte_offset()) + 1);
        let end = value_end(bytes, value_start)?;
        members.push(Member { key: name, start, value: value_start..end });
        offset = skip(bytes, end);
        if bytes[offset] == b'}' { return Ok(members); }
        offset += 1;
    }
}

// Insert `member` (a "key":value pair) as the last member of the object whose
// opening brace is at `object_start`, reusing its indentation. Comments and the
// original spelling of every other member are left untouched.
fn append_member(bytes: &[u8], object_start: usize, member: &str) -> Result<Vec<u8>, ()> {
    let fields = members(bytes, object_start)?;
    let (range, replacement) = if let Some(last) = fields.last() {
        let mut ws = last.start;
        while ws > object_start + 1 && bytes[ws - 1].is_ascii_whitespace() { ws -= 1; }
        let spacing = std::str::from_utf8(&bytes[ws..last.start]).map_err(|_| ())?;
        (last.value.end..last.value.end, format!(",{spacing}{member}"))
    } else {
        (object_start + 1..object_start + 1, member.to_owned())
    };
    let mut updated = bytes.to_vec();
    updated.splice(range, replacement.into_bytes());
    Ok(updated)
}

// Remove a named member from the object at `object_start`. A trailing comma
// after the removed member (JSONC) is swallowed so the result stays valid.
fn remove_member(bytes: &[u8], object_start: usize, key: &str) -> Result<Vec<u8>, ()> {
    let fields = members(bytes, object_start)?;
    let index = fields.iter().position(|field| field.key == key).ok_or(())?;
    let field = &fields[index];
    let trailing_end = |field: &Member| {
        let mut cursor = field.value.end;
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() { cursor += 1; }
        if cursor < bytes.len() && bytes[cursor] == b',' { cursor + 1 } else { field.value.end }
    };
    // With a previous member, removing "prev_end .. this_end" drops the comma
    // before this member and leaves any comma after it, so an original trailing
    // comma returns to the member before it (byte-exact). The only-member case
    // must also drop a following comma so the object stays empty and parseable.
    let range = if index > 0 {
        fields[index - 1].value.end..field.value.end
    } else if let Some(next) = fields.get(1) {
        field.start..next.start
    } else {
        field.start..trailing_end(field)
    };
    let mut updated = bytes.to_vec();
    updated.splice(range, std::iter::empty::<u8>());
    Ok(updated)
}

// Drop an empty mcp.servers or mcp object that a Retinue connect created, so
// disconnecting restores the owner's original bytes.
fn prune_empty_opencode(bytes: Vec<u8>) -> Result<Vec<u8>, ()> {
    let Some(root) = bytes.iter().position(|byte| *byte == b'{') else { return Ok(bytes) };
    let Some(mcp) = members(&bytes, root)?.into_iter().find(|field| field.key == "mcp") else { return Ok(bytes) };
    let Some(servers) = members(&bytes, mcp.value.start)?.into_iter().find(|field| field.key == "servers") else { return Ok(bytes) };
    if !members(&bytes, servers.value.start)?.is_empty() { return Ok(bytes); }
    let without_servers = remove_member(&bytes, mcp.value.start, "servers")?;
    let Some(root) = without_servers.iter().position(|byte| *byte == b'{') else { return Ok(without_servers) };
    let Some(mcp) = members(&without_servers, root)?.into_iter().find(|field| field.key == "mcp") else { return Ok(without_servers) };
    if !members(&without_servers, mcp.value.start)?.is_empty() { return Ok(without_servers); }
    remove_member(&without_servers, root, "mcp")
}

fn edit_json_bytes(original: Option<&[u8]>, client: Client, expected: &Value, connect: bool) -> Result<Vec<u8>, ()> {
    let bytes = original.unwrap_or(b"{}\n");
    let root = bytes.iter().position(|byte| *byte == b'{').ok_or(())?;
    let entry = format!("\"retinue\":{}", serde_json::to_string(expected).map_err(|_| ())?);

    if client == Client::OpenCode {
        let mcp = members(bytes, root)?.into_iter().find(|field| field.key == "mcp");
        let servers = match &mcp {
            Some(mcp) => members(bytes, mcp.value.start)?.into_iter().find(|field| field.key == "servers"),
            None => None,
        };
        return match (connect, servers, mcp) {
            (true, Some(servers), _) => append_member(bytes, servers.value.start, &entry),
            (true, None, Some(mcp)) => append_member(bytes, mcp.value.start, &format!("\"servers\":{{{entry}}}")),
            (true, None, None) => append_member(bytes, root, &format!("\"mcp\":{{\"servers\":{{{entry}}}}}")),
            (false, Some(servers), _) => prune_empty_opencode(remove_member(bytes, servers.value.start, "retinue")?),
            (false, None, _) => Err(()),
        };
    }

    let servers = members(bytes, root)?.into_iter().find(|field| field.key == "mcpServers");
    if connect {
        match servers {
            Some(servers) => append_member(bytes, servers.value.start, &entry),
            None => append_member(bytes, root, &format!("\"mcpServers\":{{{entry}}}")),
        }
    } else {
        remove_member(bytes, servers.ok_or(())?.value.start, "retinue")
    }
}

fn read_error(client: Client, path: &Path) -> String {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("config file");
    format!("{}'s {name} could not be read.", client.name())
}

// Both forms side by side is the only genuinely ambiguous OpenCode config: the
// CLI writes opencode.json while OpenCode's docs use opencode.jsonc.
fn ambiguous_error() -> String {
    "OpenCode has both opencode.jsonc and opencode.json, so Retinue cannot tell which config OpenCode uses. Keep opencode.jsonc and remove or rename opencode.json, then try again.".to_owned()
}

async fn entry(env: &Environment, client: Client, path: &Path) -> Result<Option<Value>, String> {
    if client != Client::Codex {
        if client == Client::OpenCode {
            let dir = path.parent().unwrap_or(path);
            if dir.join("opencode.jsonc").is_file() && dir.join("opencode.json").is_file() {
                return Err(ambiguous_error());
            }
            // Keep today's refusal of the legacy flat config, but say so plainly.
            if dir.join("config.json").is_file() {
                return Err("OpenCode has a config.json beside its config. Retinue edits opencode.json or opencode.jsonc only; remove or rename config.json, then try again.".to_owned());
            }
        }
        let (_, doc) = read_config(client, path).map_err(|()| read_error(client, path))?;
        if client == Client::OpenCode && doc["mcp"].get("retinue").is_some() {
            // Preserve a legacy flat entry rather than claim a match.
            return Ok(Some(Value::Null));
        }
        return Ok(json_entry(&doc, client.section()).map_err(|()| read_error(client, path))?.cloned());
    }
    // A missing user config needs no CLI probe, including on an uninstalled host.
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(read_error(client, path)),
        Ok(_) => {}
    }
    let args = ["mcp", "list", "--json"].map(str::to_owned);
    let output = env.run(client, path, &args, true).await.map_err(|()| read_error(client, path))?;
    let rows: Vec<Value> = serde_json::from_slice(&output).map_err(|_| read_error(client, path))?;
    Ok(rows.into_iter().find(|row| row["name"] == "retinue").map(|row| row["transport"].clone()))
}

async fn row(st: &AppState, env: &Environment, client: Client, owners: &Value, expected: Option<&Value>) -> Value {
    let path = client.path(env).filter(|path| path.is_absolute());
    let mut error = st.external.client_errors.lock().unwrap().get(client.id()).cloned();
    let mut state = "not_connected";
    let mut owned = false;
    if let Some(path) = &path {
        match entry(env, client, path).await {
            Ok(Some(value)) => {
                if expected.is_some_and(|expected| matches(&value, &client.expected(expected))) {
                    state = "connected";
                    owned = owners[client.id()].as_str() == path.to_str();
                } else {
                    state = "different";
                }
            }
            Ok(None) => {}
            Err(message) => error = Some(message),
        }
    }
    json!({
        "id": client.id(), "name": client.name(), "installed": env.installed(client),
        "state": state, "configPath": path.and_then(|path| path.to_str().map(str::to_owned)),
        "addedByRetinue": owned, "error": error,
    })
}

fn edit_config(client: Client, path: &Path, expected: &Value, connect: bool) -> Result<(), ()> {
    if fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_file()) {
        return Err(());
    }
    let (original, doc) = read_config(client, path)?;
    let current = json_entry(&doc, client.section())?;
    if connect && current.is_some() || !connect && !current.is_some_and(|value| matches(value, expected)) {
        return Err(());
    }
    let parent = path.parent().ok_or(())?;
    fs::create_dir_all(parent).map_err(|_| ())?;
    let temp = parent.join(format!(".retinue-{}.tmp", uuid::Uuid::new_v4()));
    let file_name = path.file_name().and_then(|name| name.to_str()).ok_or(())?;
    let backup = path.with_file_name(format!("{file_name}.retinue-backup"));
    let updated = edit_json_bytes(original.as_deref(), client, expected, connect)?;
    let result = (|| {
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp).map_err(|_| ())?;
        if connect || client == Client::OpenCode {
            if let Some(bytes) = &original {
                match options.open(&backup) {
                    Ok(mut saved) => {
                        if saved.write_all(bytes).and_then(|()| saved.sync_all()).is_err() {
                            drop(saved);
                            let _ = fs::remove_file(&backup);
                            return Err(());
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists &&
                        fs::symlink_metadata(&backup).is_ok_and(|meta| meta.file_type().is_file()) => {}
                    Err(_) => return Err(()),
                }
            }
        }
        file.write_all(&updated).and_then(|()| file.sync_all()).map_err(|_| ())?;
        drop(file);
        if read_config(client, path)?.0 != original { return Err(()); }
        fs::rename(&temp, path).map_err(|_| ())
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

async fn change(env: &Environment, client: Client, path: &Path, registration: &Value, connect: bool) -> Result<(), ()> {
    // Cursor's --add-mcp writes the editor profile's settings.json rather
    // than .cursor/mcp.json. OpenCode 2 has a global add but no CLI remove,
    // and its CLI only writes opencode.json, so a .jsonc is edited directly.
    let opencode_jsonc = path.file_name().and_then(|name| name.to_str()) == Some("opencode.jsonc");
    if client == Client::Cursor || client == Client::OpenCode && (!connect || opencode_jsonc) {
        return edit_config(client, path, &client.expected(registration), connect);
    }
    let mut args = vec!["mcp".to_owned(), if connect { "add" } else { "remove" }.into()];
    if client == Client::Claude { args.extend(["--scope".into(), "user".into()]); }
    if client == Client::OpenCode { args.push("--global".into()); }
    args.push("retinue".into());
    if connect {
        args.push("--".into());
        args.push(registration["command"].as_str().ok_or(())?.into());
        for arg in registration["args"].as_array().ok_or(())? {
            args.push(arg.as_str().ok_or(())?.into());
        }
    }
    env.run(client, path, &args, false).await.map(|_| ())
}

async fn update(
    st: &AppState, env: &Environment, client: Client, owners: &mut Value, connect: bool,
) -> Result<Option<String>, DispatchError> {
    let Some(path) = client.path(env).filter(|path| path.is_absolute()) else {
        return Ok(Some(format!("{}'s user config path could not be found.", client.name())));
    };
    let path_text = path.to_str().ok_or_else(|| internal("The coding agent config path is not valid text."))?;
    let owned = owners[client.id()] == path_text;
    if !connect && !owned {
        return Ok(owners[client.id()].as_str().map(|_| {
            format!("{}'s user config location changed since Retinue connected it.", client.name())
        }));
    }
    let Some(registration) = registration(st) else {
        return Ok(Some("Retinue's data folder is not ready yet.".into()));
    };
    let expected = client.expected(&registration);
    let current = match entry(env, client, &path).await {
        Ok(current) => current,
        Err(message) => return Ok(Some(message)),
    };
    if connect {
        if let Some(current) = current {
            if matches(&current, &expected) { return Ok(None); }
            return Ok(Some(format!("{} already has a different MCP entry named retinue.", client.name())));
        }
        if !owned && owners[client.id()].is_string() {
            return Ok(Some(format!("{}'s user config location changed since Retinue connected it.", client.name())));
        }
        if bridge_path(st).is_none() {
            return Ok(Some("The Retinue MCP bridge is not ready yet.".into()));
        }
    } else if !current.is_some_and(|entry| matches(&entry, &expected)) {
        owners.as_object_mut().unwrap().remove(client.id());
        store(st, OWNERSHIP, owners.clone())?;
        return Ok(None);
    }
    let result = change(env, client, &path, &registration, connect).await;
    // Check the actual config, including commands that time out after writing.
    let changed = match entry(env, client, &path).await {
        Ok(current) if connect => current.is_some_and(|entry| matches(&entry, &expected)),
        Ok(current) => current.is_none(),
        Err(_) => false,
    };
    if !changed {
        let verb = if connect { "connect" } else { "disconnect" };
        return Ok(Some(format!("Retinue could not {verb} {}.", client.name())));
    }
    if connect {
        owners[client.id()] = json!(path_text);
    } else {
        owners.as_object_mut().unwrap().remove(client.id());
    }
    store(st, OWNERSHIP, owners.clone())?;
    let (kind, verb, preposition) = if connect { ("external.client.connected", "Connected", "to") } else { ("external.client.disconnected", "Disconnected", "from") };
    crate::remote::audit(st, None, kind, &format!("{verb} the Retinue MCP {preposition} {}.", client.name())).await;
    Ok(result.err().map(|()| format!("{} reported an error while updating its MCP registration.", client.name())))
}

fn remember_error(st: &AppState, client: Client, error: Option<String>) {
    let mut errors = st.external.client_errors.lock().unwrap();
    errors.remove(client.id());
    if let Some(error) = error { errors.insert(client.id(), error); }
}

pub(super) async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    let env = Environment::for_state(st);
    let mut owners = ownership(st)?;
    let expected = registration(st);
    if method == "external.clients.list" {
        let mut rows = Vec::with_capacity(CLIENTS.len());
        for client in CLIENTS {
            rows.push(row(st, &env, client, &owners, expected.as_ref()).await);
        }
        return Ok(json!({"clients": rows}));
    }
    let client = CLIENTS.into_iter().find(|client| p["id"] == client.id())
        .ok_or_else(|| derr("invalid_argument", "Unknown coding agent.", StatusCode::BAD_REQUEST))?;
    let connect = method == "external.clients.connect";
    if connect {
        if p["confirm"] != true {
            return Err(derr("invalid_argument", "Confirm connecting the coding agent first.", StatusCode::BAD_REQUEST));
        }
        if !enabled(st) {
            return Err(derr("conflict", "Turn the Retinue MCP on first.", StatusCode::CONFLICT));
        }
        if !env.installed(client) {
            return Err(derr("conflict", &format!("{} is not installed.", client.name()), StatusCode::CONFLICT));
        }
    }
    let error = update(st, &env, client, &mut owners, connect).await?;
    remember_error(st, client, error);
    announce(st).await;
    Ok(json!({"client": row(st, &env, client, &owners, expected.as_ref()).await}))
}

pub(super) async fn disconnect_all(st: &AppState) -> Result<(), DispatchError> {
    let env = Environment::for_state(st);
    let mut owners = ownership(st)?;
    let mut failed = false;
    for client in CLIENTS {
        if owners[client.id()].is_null() { continue; }
        let error = update(st, &env, client, &mut owners, false).await?;
        failed |= error.is_some();
        remember_error(st, client, error);
    }
    if failed {
        announce(st).await;
        return Err(derr("conflict", "Retinue could not remove every coding agent registration.", StatusCode::CONFLICT));
    }
    Ok(())
}

#[cfg(test)]
#[path = "external_clients_tests.rs"]
mod tests;
