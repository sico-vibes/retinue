//! What Auto-approve still asks about (owner, 26 December 2026: "Auto approve means approve
//! everything", then: all but the dangerous). Everything runs except deleting files, secret
//! files, anything outside the project, and pushing or publishing.
//!
//! This reads the request. It cannot see what a script does once it runs, so it guards against
//! mistakes and not against an agent that means harm. What it cannot read at all, it asks about.
//! The older, narrower rule is `classify_permission`; "Always allow" and Auto-accept edits use it.

use crate::{foreign_windows_absolute, normalize_path_spelling, path_within};
use std::path::{Path, PathBuf};

/// Why a request still asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoStop {
    Deletes,
    Secret,
    Outside,
    Publishes,
    /// A tool of a connected service that does more than read.
    Service,
    /// The request does not say, in a form this can read, what it will do.
    Unreadable,
    /// A tool with a rule of its own: the screen, the browser, or one Retinue does not know.
    OwnRule,
}

impl AutoStop {
    pub fn category(self) -> &'static str {
        match self {
            Self::Deletes => "DELETES",
            Self::Secret => "SECRET",
            Self::Outside => "OUTSIDE",
            Self::Publishes => "PUBLISHES",
            Self::Service => "SERVICE",
            Self::Unreadable => "UNREADABLE",
            Self::OwnRule => "ASKED",
        }
    }
    /// The words for the card, or none when the card already says enough.
    pub fn says(self) -> Option<&'static str> {
        match self {
            Self::Deletes => Some("Asks because this deletes files or work"),
            Self::Secret => Some("Asks because this may show or change a secret"),
            Self::Outside => Some("Asks because this reaches outside the project"),
            Self::Publishes => Some("Asks because this pushes, publishes or sends"),
            Self::Service => Some("Asks because this may change something in a connected service"),
            Self::Unreadable => Some("Asks because Retinue cannot tell what this will do"),
            Self::OwnRule => None,
        }
    }
    /// Whether a run nobody is watching waits for the owner. The rest is refused, as before.
    pub fn waits(self) -> bool {
        matches!(self, Self::Deletes | Self::Secret | Self::Outside | Self::Publishes | Self::Unreadable)
    }
}

const MAX_COMMAND: usize = 400_000;
const MAX_DEPTH: usize = 8;

/// A file tool's target. `write` is false for a read, which may cover the project's repository.
pub fn path_stop(path: &str, project: &Path, write: bool) -> Option<AutoStop> {
    let Some(place) = Place::new(project) else { return Some(AutoStop::Unreadable) };
    if path.trim().is_empty() { return Some(AutoStop::Unreadable); }
    if holds_secrets(path, &place.project) { return Some(AutoStop::Secret); }
    place.leaves(&expand(path, &place.project), std::slice::from_ref(&place.project), !write).then_some(AutoStop::Outside)
}

/// Whether a file, by its name and place, is made to hold secrets.
pub fn holds_secrets(path: &str, project: &Path) -> bool {
    // A folder called `tokens` is only a folder.
    git_folder(path) || secret_name(path, Some(&|name| !project.join(name).is_dir()))
}

/// A shell command, started in `folder` (the project when the request does not say).
pub fn command_stop(command: &str, folder: Option<&Path>, project: &Path) -> Option<AutoStop> {
    let Some(place) = Place::new(project) else { return Some(AutoStop::Unreadable) };
    let start = match folder {
        Some(folder) => match folder.canonicalize() { Ok(folder) => folder, Err(_) => return Some(AutoStop::Outside) },
        None => place.project.clone(),
    };
    if !path_within(&start, &place.project) { return Some(AutoStop::Outside); }
    place.script(command, vec![start], 0).err()
}

/// A tool of a connected service: reading runs, and the rest asks.
pub fn service_tool_stop(tool: &str) -> Option<AutoStop> {
    let words = name_words(tool);
    let acts = ["create", "add", "update", "edit", "write", "set", "send", "post", "reply", "delete", "remove", "archive", "publish", "push", "merge", "move", "upload", "run", "execute", "call", "invoke", "trigger", "start", "stop", "cancel", "approve", "submit", "book", "buy", "pay", "transfer", "share", "invite", "assign", "close", "open", "draft", "put", "patch", "insert", "drop", "deploy"];
    if words.iter().any(|word| acts.contains(&word.as_str())) { return Some(AutoStop::Service); }
    let reads = ["get", "list", "search", "read", "fetch", "query", "find", "describe", "view", "show", "lookup", "count", "status", "resolve", "retrieve", "check", "whoami", "docs", "doc"];
    if words.iter().any(|word| reads.contains(&word.as_str())) { None } else { Some(AutoStop::Service) }
}

/// `getPageInfo`, `get-page-info` and `get_page_info` as `get`, `page`, `info`.
fn name_words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut lower_before = false;
    for c in name.chars() {
        if !c.is_alphanumeric() { out.push(String::new()); lower_before = false; continue; }
        if out.is_empty() || (c.is_uppercase() && lower_before) { out.push(String::new()); }
        lower_before = c.is_lowercase() || c.is_numeric();
        if let Some(last) = out.last_mut() { last.extend(c.to_lowercase()); }
    }
    out.retain(|word| !word.is_empty());
    out
}

// ── Reading a command line ──────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
struct Word {
    /// With quotes and escapes taken away.
    text: String,
    /// The same with backslashes kept: a Windows path.
    raw: String,
    /// An unquoted `*`, `?` or `[`.
    glob: bool,
    /// Part of it comes from a variable or another command.
    open: bool,
    quoted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum After { Start, And, Pipe, Other }

/// One simple command.
#[derive(Debug, Clone)]
struct Simple {
    words: Vec<Word>,
    targets: Vec<Word>,
    /// Text given on standard input: a here-document or a here-string.
    given: Vec<String>,
    after: After,
}

/// A here-document whose text starts after the next line break.
struct Waiting { mark: String, tabs: bool, quoted: bool, of: Option<usize> }

struct Reader { chars: Vec<char>, at: usize, out: Vec<Simple>, depth: usize }

impl Reader {
    fn read(text: &str, depth: usize) -> Result<Vec<Simple>, AutoStop> {
        if text.len() > MAX_COMMAND || depth > MAX_DEPTH { return Err(AutoStop::Unreadable); }
        let mut reader = Reader { chars: text.chars().collect(), at: 0, out: Vec::new(), depth };
        reader.list(None)?;
        Ok(reader.out)
    }
    fn peek(&self, ahead: usize) -> Option<char> { self.chars.get(self.at + ahead).copied() }

    /// Commands up to `end`. What stands inside `$( )` is read into the same list, before the
    /// command that uses it.
    fn list(&mut self, end: Option<char>) -> Result<(), AutoStop> {
        self.depth += 1;
        if self.depth > MAX_DEPTH * 4 { return Err(AutoStop::Unreadable); }
        let fresh = |after| Simple { words: Vec::new(), targets: Vec::new(), given: Vec::new(), after };
        let mut now = fresh(After::Start);
        let mut waiting: Vec<Waiting> = Vec::new();
        macro_rules! finish { ($after:expr) => {{
            let done = std::mem::replace(&mut now, fresh($after));
            if !done.words.is_empty() || !done.targets.is_empty() {
                for here in waiting.iter_mut().filter(|here| here.of.is_none()) { here.of = Some(self.out.len()); }
                self.out.push(done);
            }
        }}; }
        loop {
            let Some(c) = self.peek(0) else {
                if end.is_some() || !waiting.is_empty() { return Err(AutoStop::Unreadable); }
                finish!(After::Other);
                self.depth -= 1;
                return Ok(());
            };
            if Some(c) == end {
                self.at += 1;
                if !waiting.is_empty() { return Err(AutoStop::Unreadable); }
                finish!(After::Other);
                self.depth -= 1;
                return Ok(());
            }
            match c {
                '\n' => {
                    self.at += 1;
                    for here in std::mem::take(&mut waiting) {
                        let body = self.here_document(&here.mark, here.tabs)?;
                        if !here.quoted { self.substitutions(&body)?; }
                        // `cat <<EOF | sh`: the text is the first command's and reaches the last one.
                        if let Some(simple) = here.of.and_then(|of| self.out.get_mut(of)) { simple.given.push(body.clone()); }
                        now.given.push(body);
                    }
                    // A line that ends in `&&` or `|` goes on.
                    if !now.words.is_empty() || !now.targets.is_empty() { finish!(After::Other); }
                }
                c if c.is_whitespace() => self.at += 1,
                '\\' if self.peek(1) == Some('\n') => self.at += 2,
                '#' => while self.peek(0).is_some_and(|c| c != '\n') { self.at += 1; },
                ';' => { self.at += 1; finish!(After::Other); }
                '|' => {
                    let or = self.peek(1) == Some('|');
                    self.at += if or || self.peek(1) == Some('&') { 2 } else { 1 };
                    finish!(if or { After::Other } else { After::Pipe });
                }
                '&' if self.peek(1) == Some('>') => self.redirect(&mut now, &mut waiting)?,
                '&' => {
                    let and = self.peek(1) == Some('&');
                    self.at += if and { 2 } else { 1 };
                    finish!(if and { After::And } else { After::Other });
                }
                '<' | '>' => self.redirect(&mut now, &mut waiting)?,
                '(' => {
                    self.at += 1;
                    if self.peek(0) == Some('(') { self.arithmetic()?; continue; }
                    let after = now.after;
                    finish!(After::Other);
                    let first = self.out.len();
                    self.list(Some(')'))?;
                    if let Some(simple) = self.out.get_mut(first) { if after == After::Pipe { simple.after = After::Pipe; } }
                }
                ')' => { self.at += 1; finish!(After::Other); }
                _ => {
                    let word = self.word()?;
                    let fd = !word.quoted && !word.text.is_empty() && word.text.chars().all(|c| c.is_ascii_digit()) && matches!(self.peek(0), Some('<' | '>'));
                    if !fd { now.words.push(word); }
                }
            }
        }
    }

    fn redirect(&mut self, now: &mut Simple, waiting: &mut Vec<Waiting>) -> Result<(), AutoStop> {
        let mut op = String::new();
        while let Some(c @ ('<' | '>' | '&' | '|')) = self.peek(0) {
            // `<(` and `>(` run a command whose output stands in for a file.
            op.push(c);
            self.at += 1;
            if op.len() == 3 { break; }
        }
        if op.ends_with(['<', '>']) && op.len() == 1 && self.peek(0) == Some('(') {
            self.at += 1;
            self.list(Some(')'))?;
            now.words.push(Word { open: true, quoted: true, ..Word::default() });
            return Ok(());
        }
        let tabs = op == "<<" && self.peek(0) == Some('-');
        if tabs { self.at += 1; }
        while self.peek(0).is_some_and(|c| c == ' ' || c == '\t') { self.at += 1; }
        if self.peek(0).is_none_or(|c| c == '\n') { return Err(AutoStop::Unreadable); }
        let word = self.word()?;
        match op.as_str() {
            "<<" => waiting.push(Waiting { mark: word.text, tabs, quoted: word.quoted, of: None }),
            "<<<" => { if word.open { now.given.push(format!("{} $", word.text)); } else { now.given.push(word.text); } }
            // `2>&1` and `>&-` name a stream, not a file.
            ">&" | "<&" if word.text == "-" || word.text.chars().all(|c| c.is_ascii_digit()) => {}
            _ => now.targets.push(word),
        }
        Ok(())
    }

    fn here_document(&mut self, mark: &str, tabs: bool) -> Result<String, AutoStop> {
        let mut body = String::new();
        loop {
            if self.at >= self.chars.len() { return Err(AutoStop::Unreadable); }
            let mut line = String::new();
            while let Some(c) = self.peek(0) { self.at += 1; if c == '\n' { break; } line.push(c); }
            let bare = if tabs { line.trim_start_matches('\t') } else { &line };
            // `EOF)` closes a here-document inside `$( )` when both stand on one line.
            if bare.trim_end_matches('\r') == mark { return Ok(body); }
            body.push_str(&line);
            body.push('\n');
        }
    }

    /// The commands inside a text the shell still expands.
    fn substitutions(&mut self, text: &str) -> Result<(), AutoStop> {
        let mut inner = Reader { chars: text.chars().collect(), at: 0, out: Vec::new(), depth: self.depth };
        let mut word = Word::default();
        while let Some(c) = inner.peek(0) {
            if c == '\\' { inner.at += 2; } else if c == '$' || c == '`' { inner.expansion(&mut word)?; } else { inner.at += 1; }
        }
        self.out.append(&mut inner.out);
        Ok(())
    }

    fn arithmetic(&mut self) -> Result<(), AutoStop> {
        // At the second `(` of `((`.
        let mut open = 1;
        while open > 0 {
            match self.peek(0) { None => return Err(AutoStop::Unreadable), Some('(') => open += 1, Some(')') => open -= 1, _ => {} }
            self.at += 1;
        }
        Ok(())
    }

    /// `$NAME`, `${NAME...}`, `$( )`, `$(( ))` and backticks, at the `$` or the backtick.
    fn expansion(&mut self, word: &mut Word) -> Result<(), AutoStop> {
        if self.peek(0) == Some('`') {
            self.at += 1;
            let mut inner = String::new();
            loop {
                match self.peek(0) {
                    None => return Err(AutoStop::Unreadable),
                    Some('`') => { self.at += 1; break; }
                    Some('\\') if matches!(self.peek(1), Some('`' | '$' | '\\')) => { inner.extend(self.peek(1)); self.at += 2; }
                    Some(c) => { inner.push(c); self.at += 1; }
                }
            }
            word.open = true;
            word.text.push_str(if inner.trim() == "pwd" { "$PWD" } else { "$OUTPUT" });
            let mut found = Reader::read(&inner, self.depth + 1)?;
            self.out.append(&mut found);
            return Ok(());
        }
        match self.peek(1) {
            Some('(') if self.peek(2) == Some('(') => { self.at += 3; self.arithmetic()?; if self.peek(0) == Some(')') { self.at += 1; } word.open = true; word.text.push('0'); }
            Some('(') => {
                self.at += 2;
                let before = self.out.len();
                self.list(Some(')'))?;
                word.open = true;
                // `cd "$(git rev-parse --show-toplevel)"` and `$(pwd)/x` say where they are.
                let only = if self.out.len() == before + 1 { self.out[before].words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ") } else { String::new() };
                word.text.push_str(match only.as_str() { "git rev-parse --show-toplevel" => "$REPOSITORY", "pwd" => "$PWD", _ => "$OUTPUT" });
            }
            Some('{') => {
                self.at += 2;
                let mut inside = String::new();
                let mut open = 1;
                loop {
                    match self.peek(0) { None => return Err(AutoStop::Unreadable), Some('{') => open += 1, Some('}') => open -= 1, _ => {} }
                    let c = self.chars[self.at];
                    self.at += 1;
                    if open == 0 { break; }
                    inside.push(c);
                }
                let name: String = inside.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                self.substitutions(&inside)?;
                // The other value in `${NAME:-/etc}` is part of the command too.
                let other = inside[name.len()..].trim_start_matches([':', '-', '=', '+', '?', '#', '%', '/', '^', ',']).to_owned();
                word.open = true;
                let text = if other.starts_with(['/', '~']) || secret_name(&other, None) { other } else { format!("${name}") };
                word.text.push_str(&text);
                word.raw.push_str(&text);
            }
            Some('\'') => {
                // `$'\n'`. An escape that spells a letter would hide a word, so it is not read.
                self.at += 2;
                loop {
                    match self.peek(0) {
                        None => return Err(AutoStop::Unreadable),
                        Some('\'') => { self.at += 1; break; }
                        Some('\\') => match self.peek(1) {
                            Some('n' | 't' | 'r') => { word.text.push(' '); self.at += 2; }
                            Some(c @ ('\\' | '\'' | '"')) => { word.text.push(c); self.at += 2; }
                            _ => return Err(AutoStop::Unreadable),
                        },
                        Some(c) => { word.text.push(c); word.raw.push(c); self.at += 1; }
                    }
                }
                word.quoted = true;
            }
            _ => {
                self.at += 1;
                let mut name = String::from("$");
                while let Some(c) = self.peek(0).filter(|c| c.is_alphanumeric() || *c == '_') { name.push(c); self.at += 1; }
                if name.len() == 1 { if let Some(c) = self.peek(0).filter(|c| "!?@*#$-".contains(*c)) { name.push(c); self.at += 1; } }
                word.open |= name.len() > 1;
                // PowerShell: `$env:USERPROFILE`.
                if name == "$env" && self.peek(0) == Some(':') { self.at += 1; name.truncate(1); while let Some(c) = self.peek(0).filter(|c| c.is_alphanumeric() || *c == '_') { name.push(c); self.at += 1; } }
                word.text.push_str(&name);
                word.raw.push_str(&name);
            }
        }
        Ok(())
    }

    fn word(&mut self) -> Result<Word, AutoStop> {
        let mut word = Word::default();
        while let Some(c) = self.peek(0) {
            match c {
                c if c.is_whitespace() || matches!(c, ';' | '&' | '|' | '<' | '>' | ')') => break,
                // `name()` and `list=(a b)`: what follows is read as commands.
                '(' => break,
                '\'' => {
                    word.quoted = true;
                    self.at += 1;
                    loop { match self.peek(0) { None => return Err(AutoStop::Unreadable), Some('\'') => { self.at += 1; break; } Some(c) => { word.text.push(c); word.raw.push(c); self.at += 1; } } }
                }
                '"' => {
                    word.quoted = true;
                    self.at += 1;
                    loop {
                        match self.peek(0) {
                            None => return Err(AutoStop::Unreadable),
                            Some('"') => { self.at += 1; break; }
                            Some('$' | '`') => self.expansion(&mut word)?,
                            Some('\\') if matches!(self.peek(1), Some('"' | '\\' | '$' | '`' | '\n')) => { if let Some(c) = self.peek(1).filter(|c| *c != '\n') { word.text.push(c); word.raw.push('\\'); if c != '\\' { word.raw.push(c); } } self.at += 2; }
                            Some(c) => { word.text.push(c); word.raw.push(c); self.at += 1; }
                        }
                    }
                }
                '\\' => {
                    match self.peek(1) { None => { word.raw.push('\\'); self.at += 1; } Some('\n') => self.at += 2, Some(c) => { word.text.push(c); word.raw.push('\\'); word.raw.push(c); self.at += 2; } }
                }
                '$' | '`' => self.expansion(&mut word)?,
                c => { word.glob |= matches!(c, '*' | '?' | '['); word.text.push(c); word.raw.push(c); self.at += 1; }
            }
        }
        Ok(word)
    }
}

// ── Where things are ────────────────────────────────────────────────────

struct Place { project: PathBuf, repository: Option<PathBuf> }

/// A path with the parts that do not exist yet left on the end.
fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        if let Ok(found) = at.canonicalize() { return missing.iter().rev().fold(found, |path, name| path.join(name)); }
        let (Some(name), Some(parent)) = (at.file_name().map(|name| name.to_owned()), at.parent().map(Path::to_path_buf)) else { return path.to_path_buf() };
        missing.push(name);
        at = parent;
    }
}

fn home() -> Option<String> { std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok().filter(|home| !home.is_empty()) }

/// `~`, `$HOME`, `$PWD` and the like written out. A place that cannot be written out stays as it is.
fn expand(path: &str, folder: &Path) -> String {
    let rest = |name: &str| path.strip_prefix(name).filter(|rest| rest.is_empty() || rest.starts_with(['/', '\\']));
    for name in ["~", "$HOME", "$USERPROFILE", "%USERPROFILE%"] { if let (Some(rest), Some(home)) = (rest(name), home()) { return format!("{home}{rest}"); } }
    if let Some(rest) = rest("$PWD") { return format!("{}{rest}", folder.to_string_lossy()); }
    path.to_owned()
}

/// Variables that name a folder outside every project.
fn names_another_place(path: &str) -> bool {
    path.strip_prefix('~').is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c == '/' || c == '\\' || c.is_alphabetic())) || ["$HOME", "$USERPROFILE", "%USERPROFILE%", "$OLDPWD", "$TMPDIR", "$TEMP", "$TMP", "%TEMP%", "%TMP%", "$APPDATA", "%APPDATA%", "$LOCALAPPDATA", "%LOCALAPPDATA%", "$XDG_"].iter().any(|name| {
        path.strip_prefix(name).is_some_and(|rest| name.ends_with('_') || !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
    })
}

impl Place {
    fn new(project: &Path) -> Option<Self> {
        let project = project.canonicalize().ok()?;
        let repository = project.ancestors().find(|path| path.join(".git").exists()).map(Path::to_path_buf);
        Some(Self { project, repository })
    }

    /// Whether a path, seen from any of the folders the command may be in, is outside the project.
    fn leaves(&self, path: &str, folders: &[PathBuf], reads: bool) -> bool {
        if names_another_place(path) { return true; }
        let Some(plain) = normalize_path_spelling(path) else { return true };
        if foreign_windows_absolute(path) && (path.contains(':') || path.starts_with("\\\\")) { return true; }
        let inside = |path: &Path| {
            let path = resolved(path);
            path_within(&path, &self.project) || (reads && self.repository.as_deref().is_some_and(|root| path_within(&path, root)))
        };
        let plain = Path::new(&plain);
        if plain.is_absolute() { return !inside(plain); }
        folders.iter().any(|folder| !inside(&lexical(&folder.join(plain))))
    }
}

/// `a/b/../c` as `a/c`, so a folder that does not exist yet still gives an answer.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() { if part == std::path::Component::ParentDir { out.pop(); } else { out.push(part); } }
    out
}

// ── Secrets ─────────────────────────────────────────────────────────────

/// Git's own folder: its settings can hold a password, and its hooks run by themselves.
fn git_folder(path: &str) -> bool {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    path.split('/').zip(path.split('/').skip(1)).any(|(folder, next)| folder == ".git" && !next.is_empty() && !next.contains('*'))
}

/// Whether a file's name says it holds a secret. `known` answers whether a plain word, such as
/// `token`, is a file here; without it the word counts.
fn secret_name(path: &str, known: Option<&dyn Fn(&str) -> bool>) -> bool {
    let path = path.replace('\\', "/");
    let lower = path.trim_end_matches('/').to_ascii_lowercase();
    if lower.contains(char::is_whitespace) && !lower.contains('/') && !lower.contains('.') { return false; }
    if lower.split('/').any(|part| [".ssh", ".gnupg", ".aws", ".azure", ".kube", ".password-store"].contains(&part)) { return true; }
    let name = lower.rsplit('/').next().unwrap_or("").trim_matches(['*', '?', '[', ']', '{', '}']);
    let sample = [".example", ".sample", ".template", ".dist", ".defaults", ".schema"].iter().any(|end| name.ends_with(end));
    if name == ".env" || name == ".envrc" || [".env.", ".env-", ".env_"].iter().any(|start| name.starts_with(start)) || (name.ends_with(".env") && !["process.env", "meta.env"].contains(&name) && !name.ends_with(".meta.env")) { return !sample; }
    if [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk"].iter().any(|end| name.ends_with(end)) { return true; }
    if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", ".netrc", "_netrc", ".npmrc", ".pypirc", ".pgpass", ".git-credentials", ".htpasswd", ".vault-token", "auth.json"].contains(&name) { return true; }
    let words = name.split(|c: char| !c.is_alphanumeric()).collect::<Vec<_>>();
    if !words.iter().any(|word| ["credential", "credentials", "secret", "secrets", "token", "tokens", "password", "passwords"].contains(word)) || sample { return false; }
    match name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()) {
        // Code about secrets is code; `secrets.py` is where people keep them.
        Some((stem, end)) if ["rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "css", "scss", "less", "html", "vue", "svelte", "py", "rb", "go", "java", "kt", "swift", "c", "h", "cc", "cpp", "hpp", "cs", "php", "sh", "sql", "md", "mdx", "rst", "snap", "ps1"].contains(&end) => ["credential", "credentials", "secret", "secrets"].contains(&stem),
        Some(_) => true,
        None => known.is_none_or(|known| known(&path)),
    }
}

// ── The short list ──────────────────────────────────────────────────────

const DELETES: &[&str] = &["rm", "rmdir", "unlink", "shred", "srm", "del", "erase", "rd", "ri", "remove-item", "clear-content", "clear-recyclebin", "trash", "trash-put", "rimraf", "del-cli", "trash-cli", "truncate", "remove-itemproperty", "sdelete"];
const MACHINE: &[&str] = &["sudo", "doas", "su", "runas", "pkexec", "systemctl", "service", "launchctl", "crontab", "at", "schtasks", "reg", "regedit", "shutdown", "reboot", "halt", "poweroff", "mount", "umount", "useradd", "usermod", "userdel", "passwd", "visudo", "pkill", "killall", "taskkill", "stop-process", "fdisk", "parted", "chroot", "iptables", "ufw", "sysctl", "ssh", "mosh", "telnet", "netsh"];
const SENDS: &[&str] = &["scp", "sftp", "ftp", "lftp", "nc", "ncat", "netcat", "socat", "mail", "sendmail", "mutt", "msmtp", "ngrok", "cloudflared", "localtunnel"];
const KEYS: &[&str] = &["secret-tool", "security", "pass", "op", "bw", "vault", "keyring", "cmdkey", "printenv"];
const PRINTS: &[&str] = &["cat", "type", "head", "tail", "less", "more", "bat", "batcat", "nl", "tac", "xxd", "hexdump", "od", "strings", "base64", "get-content", "gc", "view"];
const READS: &[&str] = &["cat", "type", "head", "tail", "less", "more", "bat", "batcat", "nl", "tac", "xxd", "hexdump", "od", "strings", "base64", "get-content", "gc", "view", "ls", "dir", "rg", "grep", "egrep", "fgrep", "ag", "ack", "find", "fd", "wc", "stat", "file", "du", "tree", "diff"];
/// They say that a file is there, not what is in it.
const NAMES_ONLY: &[&str] = &["ls", "dir", "test", "[", "[[", "stat", "du", "find", "fd", "basename", "dirname", "realpath", "tree"];
const PATTERN_FIRST: &[&str] = &["rg", "grep", "egrep", "fgrep", "ag", "ack", "sed", "awk", "gawk", "jq"];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "ash", "fish", "busybox", "powershell", "pwsh", "cmd", "git-bash"];
const CODE: &[&str] = &["python", "python2", "python3", "py", "node", "nodejs", "deno", "bun", "ruby", "perl", "php", "osascript"];
/// They start the command that follows them.
const WRAPPERS: &[&str] = &["env", "command", "builtin", "exec", "nohup", "time", "nice", "ionice", "timeout", "gtimeout", "stdbuf", "setsid", "xargs", "caffeinate", "watch", "parallel", "npx", "bunx", "pnpx", "uvx", "dlx", "start", "start-process", "chronic", "unbuffer"];
const CLOUD: &[&str] = &["vercel", "netlify", "wrangler", "firebase", "fly", "flyctl", "heroku", "surge", "serverless", "sls", "cdk", "pulumi", "terraform", "tofu", "terragrunt", "kubectl", "oc", "helm", "ansible-playbook", "aws", "gcloud", "gsutil", "az", "eb", "railway", "doctl", "supabase"];
const CLOUD_READS: &[&str] = &["list", "ls", "get", "describe", "status", "logs", "log", "show", "plan", "diff", "version", "--version", "-v", "--help", "-h", "help", "dev", "build", "init", "whoami", "validate", "fmt", "output", "template", "start", "emulators:start", "lint", "test"];

fn head_name(word: &Word) -> String {
    let name = |text: &str| {
        let name = text.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
        [".exe", ".cmd", ".bat"].iter().find_map(|end| name.strip_suffix(end).map(str::to_owned)).unwrap_or(name)
    };
    let from_raw = name(&word.raw);
    // `\rm` is `rm`, and `C:\bin\rm.exe` is too.
    if word.raw.contains(":\\") { from_raw } else { name(&word.text) }
}

/// `deploy:prod` and `npm-publish`, but not `build:release`.
fn publishing_name(name: &str) -> bool {
    let words = name_words(name);
    words.iter().any(|word| ["deploy", "publish", "push", "release", "upload"].contains(&word.as_str())) && !words.iter().any(|word| ["build", "test", "check", "lint", "dry"].contains(&word.as_str()))
}

impl Place {
    fn script(&self, text: &str, start: Vec<PathBuf>, depth: usize) -> Result<(), AutoStop> {
        // The folders the next command may be in. After `cd a &&` it is `a` for certain; after
        // `cd a;` the change may have failed.
        let mut settled = start.clone();
        let mut now = start;
        for simple in Reader::read(text, depth)? {
            if simple.after != After::And {
                for folder in now { if !settled.contains(&folder) { settled.push(folder); } }
                now = settled.clone();
            }
            self.simple(&simple.words, &simple, &mut now, depth)?;
            for target in &simple.targets { self.word(target, &now, false, true)?; }
        }
        Ok(())
    }

    fn simple(&self, words: &[Word], from: &Simple, folders: &mut Vec<PathBuf>, depth: usize) -> Result<(), AutoStop> {
        if depth > MAX_DEPTH { return Err(AutoStop::Unreadable); }
        let mut words = words;
        // `then rm x`, `{ rm x; }` and `A=1 rm x` all start a command.
        while let Some(first) = words.first() {
            let named = first.text.split_once('=').is_some_and(|(name, _)| !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.trim_end_matches('+').chars().all(|c| c.is_alphanumeric() || c == '_'));
            if named { self.word(first, folders, false, false)?; }
            if !named && (first.quoted || !["{", "}", "!", "if", "then", "else", "elif", "fi", "do", "done", "while", "until", "esac", "function"].contains(&first.text.as_str())) { break; }
            words = &words[1..];
        }
        let Some(first) = words.first() else { return Ok(()) };
        let head = head_name(first);
        // `$TOOL x` and `$(which rm) x`: the command itself is not written here.
        if head.is_empty() || first.text.contains('$') || (first.open && first.text.is_empty()) { return if first.open || first.text.contains('$') { Err(AutoStop::Unreadable) } else { Ok(()) }; }
        let texts = words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>();
        let args = &texts[1..];
        let has = |names: &[&str]| args.iter().any(|arg| names.contains(arg));
        let head = head.as_str();
        if DELETES.contains(&head) || head.starts_with("mkfs") || (head == "gio" && has(&["trash", "remove"])) { return Err(AutoStop::Deletes); }
        // Tools live outside the project; a program in somebody's folder does not.
        let tool_folders = ["/bin/", "/usr/bin/", "/usr/local/bin/", "/sbin/", "/usr/sbin/", "/opt/homebrew/bin/", "/snap/bin/"];
        if !tool_folders.iter().any(|folder| first.text.starts_with(folder)) && !first.raw.to_lowercase().starts_with("c:\\windows\\") && !first.raw.to_lowercase().starts_with("c:\\program files") { self.word(first, folders, true, false)?; }

        if MACHINE.contains(&head) || (head == "kill" && args.iter().any(|arg| !arg.starts_with(['-', '%', '$']))) { return Err(AutoStop::Outside); }
        if SENDS.contains(&head) { return Err(AutoStop::Publishes); }
        if KEYS.contains(&head) || (head == "env" && !words[1..].iter().any(|word| !word.text.starts_with('-') && !word.text.contains('='))) || (["export", "declare", "typeset"].contains(&head) && (args.is_empty() || has(&["-p", "-x"]) && args.len() == 1)) || (head == "set" && args.is_empty()) { return Err(AutoStop::Secret); }

        // `command -v node` only asks where a tool is.
        if head == "command" && has(&["-v", "-V"]) { return Ok(()); }
        let runs = match head { "npm" | "pnpm" | "yarn" | "bun" => &["exec", "x", "dlx"][..], "uv" | "poetry" | "pipenv" | "pdm" | "hatch" | "rye" | "conda" => &["run"], "bundle" | "direnv" | "mise" => &["exec"], _ => &[] };
        if args.first().is_some_and(|first| runs.contains(first)) { return self.wrapped(&words[2..], from, folders, depth); }
        if WRAPPERS.contains(&head) { return self.wrapped(&words[1..], from, folders, depth); }
        if head == "eval" || head == "trap" || head == "iex" || head == "invoke-expression" {
            let taken = if head == "trap" { &words[1..words.len().min(2)] } else { &words[1..] };
            if taken.iter().any(|word| word.open) { return Err(AutoStop::Unreadable); }
            return self.script(&taken.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" "), folders.clone(), depth + 1);
        }
        if SHELLS.contains(&head) { return self.shell(head, words, from, folders, depth); }
        if CODE.contains(&head) {
            for (index, arg) in args.iter().enumerate() {
                if ["-c", "-e", "-E", "-r", "-p", "-pe", "-ne", "-ie", "-pie", "--eval", "--print", "eval"].contains(arg) { if let Some(code) = args.get(index + 1) { self.code(code, folders)?; } }
                if let Some(code) = arg.strip_prefix("--eval=") { self.code(code, folders)?; }
            }
            let runs_input = args.first() == Some(&"-") || args.iter().all(|arg| arg.starts_with('-') && !["-c", "-e", "-m", "-r", "-p", "--version", "--help"].contains(arg));
            if runs_input { for given in &from.given { self.code(given, folders)?; } if from.after == After::Pipe { return Err(AutoStop::Unreadable); } }
        }
        if ["awk", "gawk"].contains(&head) { if let Some(code) = args.iter().find(|arg| arg.contains("system(")) { self.code(code, folders)?; } }
        if head == "cd" || head == "pushd" || head == "set-location" { return self.go(&words[1..], folders); }

        let mut skip: Vec<usize> = Vec::new();
        match head {
            "git" => self.git(words, folders, &mut skip)?,
            "find" | "fd" | "fdfind" => {
                if has(&["-delete"]) { return Err(AutoStop::Deletes); }
                for (index, word) in words.iter().enumerate() {
                    if ["-exec", "-execdir", "-ok", "-okdir", "-x", "-X", "--exec", "--exec-batch"].contains(&word.text.as_str()) {
                        let end = words[index + 1..].iter().position(|word| [";", "+"].contains(&word.text.as_str())).map_or(words.len(), |end| index + 1 + end);
                        self.simple(&words[index + 1..end], from, &mut folders.clone(), depth + 1)?;
                    }
                }
            }
            "gh" | "glab" => forge_tool(args)?,
            "docker" | "podman" | "nerdctl" => return self.container(words, folders),
            "curl" | "wget" | "http" | "https" | "xh" | "iwr" | "irm" | "invoke-webrequest" | "invoke-restmethod" => sends_data(head, args)?,
            "rsync" => {
                if args.iter().any(|arg| arg.starts_with("--del") || *arg == "--remove-source-files") { return Err(AutoStop::Deletes); }
                if args.iter().any(|arg| !arg.starts_with(['-', '/', '.']) && arg.split_once(':').is_some_and(|(host, _)| host.len() > 1 && !host.contains('/')) || arg.starts_with("rsync://")) { return Err(AutoStop::Publishes); }
            }
            "tar" | "bsdtar" if has(&["--remove-files"]) => return Err(AutoStop::Deletes),
            "gpg" | "gpg2" if has(&["-d", "--decrypt", "--export-secret-keys"]) => return Err(AutoStop::Secret),
            _ => {}
        }
        package_tool(head, args)?;
        if CLOUD.contains(&head) {
            if args.iter().any(|arg| arg.contains("secret") || arg.contains("token")) { return Err(AutoStop::Secret); }
            if !args.iter().any(|arg| CLOUD_READS.contains(arg) || ["get-", "list-", "describe-"].iter().any(|verb| arg.starts_with(verb))) { return Err(AutoStop::Publishes); }
        }
        if head != "git" && publishing_name(head.rsplit_once('.').map_or(head, |(name, _)| name)) && (first.text.contains('/') || first.raw.contains('\\')) { return Err(AutoStop::Publishes); }
        if PRINTS.contains(&head) && words[1..].iter().any(|word| word.glob) { return Err(AutoStop::Secret); }
        if ["echo", "printf", "write-output", "write-host"].contains(&head) {
            // Plain text, unless it prints a stored key.
            let shows = |arg: &&str| arg.split('$').skip(1).any(|name| { let name = name.to_uppercase(); ["SECRET", "TOKEN", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "PRIVATE_KEY", "CREDENTIAL"].iter().any(|word| name.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("").contains(word)) });
            return if args.iter().any(shows) { Err(AutoStop::Secret) } else { Ok(()) };
        }
        if PATTERN_FIRST.contains(&head) && !args.iter().any(|arg| ["-e", "-f", "--regexp", "--file", "--expression", "--from-file", "--files"].iter().any(|option| arg == option || arg.strip_prefix(option).is_some_and(|rest| rest.starts_with('=')))) {
            if let Some(first) = args.iter().position(|arg| !arg.starts_with('-')) { skip.push(first + 1); }
        }
        let reads = READS.contains(&head) || (head == "git" && args.iter().find(|arg| !arg.starts_with('-')).is_some_and(|sub| ["status", "diff", "log", "show", "blame", "ls-files", "rev-parse", "grep"].contains(sub)));
        for (index, word) in words.iter().enumerate().skip(1) {
            if skip.contains(&index) { continue; }
            // `--exclude .env` keeps a file out.
            let before = &words[index - 1].text;
            if ["--exclude", "--ignore", "--exclude-dir"].iter().any(|option| word.text.starts_with(option) || (before.starts_with(option) && !before.contains('='))) || word.text.starts_with('!') { continue; }
            match self.word(word, folders, reads, false) { Err(AutoStop::Secret) if NAMES_ONLY.contains(&head) => {} other => other? }
        }
        Ok(())
    }

    /// `timeout 60 rm x`, `xargs -n 1 rm`: the first few words that could start the command.
    fn wrapped(&self, words: &[Word], from: &Simple, folders: &mut Vec<PathBuf>, depth: usize) -> Result<(), AutoStop> {
        let mut looked = 0;
        for (index, word) in words.iter().enumerate() {
            let text = word.text.as_str();
            if text.starts_with('-') || text.is_empty() || text == "{}" || (text.starts_with(|c: char| c.is_ascii_digit()) && text.trim_end_matches(['s', 'm', 'h', 'd']).chars().all(|c| c.is_ascii_digit() || c == '.')) { continue; }
            if text.contains('=') && !text.starts_with(['.', '/']) { self.word(word, folders, false, false)?; continue; }
            // `npx -c "rm x"` hands over a whole line.
            if text.contains(' ') && !text.contains('/') { self.script(text, folders.clone(), depth + 1)?; }
            self.simple(&words[index..], from, folders, depth + 1)?;
            looked += 1;
            if looked == 3 { break; }
        }
        Ok(())
    }

    fn shell(&self, head: &str, words: &[Word], from: &Simple, folders: &[PathBuf], depth: usize) -> Result<(), AutoStop> {
        let windows = ["powershell", "pwsh", "cmd"].contains(&head);
        for (index, word) in words.iter().enumerate().skip(1) {
            let option = word.text.to_ascii_lowercase();
            if windows && ["-encodedcommand", "-enc", "-ec", "-e"].contains(&option.as_str()) { return Err(AutoStop::Unreadable); }
            let gives = if windows { ["-command", "-c", "/c", "/k"].contains(&option.as_str()) } else { option.starts_with('-') && !option.starts_with("--") && option.contains('c') };
            if gives {
                let Some(script) = words.get(index + 1) else { return Ok(()) };
                let text = if windows { words[index + 1..].iter().map(|word| word.raw.as_str()).collect::<Vec<_>>().join(" ") } else { script.text.clone() };
                if script.open && (script.text.is_empty() || script.text.starts_with('$')) { return Err(AutoStop::Unreadable); }
                if windows { self.code(&text, folders)?; }
                return self.script(&text, folders.to_vec(), depth + 1);
            }
            if !option.starts_with(['-', '+']) {
                // `busybox rm x`, or a script file, whose own steps are not read.
                if head == "busybox" { return self.simple(&words[index..], from, &mut folders.to_vec(), depth + 1); }
                if publishing_name(option.rsplit('/').next().and_then(|name| name.split('.').next()).unwrap_or("")) { return Err(AutoStop::Publishes); }
                for word in &words[index..] { self.word(word, folders, false, false)?; }
                return Ok(());
            }
        }
        for given in &from.given { self.script(given, folders.to_vec(), depth + 1)?; }
        if from.after == After::Pipe && from.given.is_empty() { return Err(AutoStop::Unreadable); }
        Ok(())
    }

    fn go(&self, words: &[Word], folders: &mut Vec<PathBuf>) -> Result<(), AutoStop> {
        let Some(to) = words.iter().find(|word| !word.text.starts_with('-') || word.text == "-") else { return Err(AutoStop::Outside) };
        if to.text == "-" { return Ok(()); }
        if to.text == "$REPOSITORY" {
            if self.repository.as_ref() != Some(&self.project) { return Err(AutoStop::Outside); }
            *folders = vec![self.project.clone()];
            return Ok(());
        }
        let text = expand(if cfg!(windows) { &to.raw } else { &to.text }, folders.first().unwrap_or(&self.project));
        if text.contains('$') { return Err(if names_another_place(&text) { AutoStop::Outside } else { AutoStop::Unreadable }); }
        if self.leaves(&text, folders, false) { return Err(AutoStop::Outside); }
        let to = Path::new(&text);
        *folders = folders.iter().map(|folder| lexical(&folder.join(to))).collect();
        Ok(())
    }

    /// The paths and names inside one word.
    fn word(&self, word: &Word, folders: &[PathBuf], reads: bool, target: bool) -> Result<(), AutoStop> {
        for text in [word.text.as_str(), word.raw.as_str()] {
            if text.is_empty() || text.starts_with("--no-") { continue; }
            if text.contains("://") {
                if text.to_ascii_lowercase().contains("file://") { return Err(AutoStop::Outside); }
                continue;
            }
            // `-I/usr/include` and `-f../x` carry a path straight after the letter.
            let glued = text.strip_prefix('-').and_then(|rest| rest.get(1..)).filter(|rest| rest.starts_with(['/', '~', '.']));
            let drive = text.as_bytes().get(1) == Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic();
            let pieces: Vec<&str> = if drive { vec![text] } else { text.split(['=', ',', ':']).chain(glued).chain(std::iter::once(text)).collect() };
            for piece in pieces {
                let piece = piece.trim_start_matches('@').trim_matches(['{', '}', '"', '\'']);
                if piece.is_empty() || piece.starts_with('!') { continue; }
                self.piece(piece, folders, reads, target)?;
            }
        }
        Ok(())
    }

    fn piece(&self, piece: &str, folders: &[PathBuf], reads: bool, target: bool) -> Result<(), AutoStop> {
        if ["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/stdin", "/dev/tty", "/dev/zero", "/dev/urandom", "NUL"].contains(&piece) || piece.starts_with("/dev/fd/") { return Ok(()); }
        let here = |name: &str| folders.iter().any(|folder| folder.join(name).is_file());
        if git_folder(piece) || secret_name(piece, if target { None } else { Some(&here) }) { return Err(AutoStop::Secret); }
        let written = match (piece.strip_prefix("$REPOSITORY"), &self.repository) {
            (Some(rest), Some(repository)) => format!("{}{rest}", repository.to_string_lossy()),
            _ => expand(piece, folders.first().unwrap_or(&self.project)),
        };
        let path = written.as_str();
        // A sentence is not a path, whatever it starts with.
        if path.contains(' ') && !target && !Path::new(path).exists() && !folders.iter().any(|folder| folder.join(path).exists()) { return Ok(()); }
        let windows = path.len() > 2 && path.as_bytes()[1] == b':' && path.as_bytes()[0].is_ascii_alphabetic() && matches!(path.as_bytes()[2], b'\\' | b'/');
        let away = path.starts_with('/') || path.starts_with("\\\\") || windows || path.split(['/', '\\']).any(|part| part == "..") || names_another_place(path);
        // A plain name leaves the project only through a link.
        let linked = !away && (path.contains('/') || folders.iter().any(|folder| folder.join(path).exists()));
        if (away || linked) && self.leaves(path, folders, reads) { return Err(AutoStop::Outside); }
        Ok(())
    }

    /// Code handed to an interpreter on the command line. Read for its words, not run.
    fn code(&self, code: &str, folders: &[PathBuf]) -> Result<(), AutoStop> {
        let lower = code.to_lowercase();
        if ["rmtree", "os.remove", "unlink", "rmsync", "rmdir", "fs.rm", "promises.rm", "removedirs", "remove_dir", "remove_file", "file.delete", "file::delete", "fileutils.rm", "deno.remove", "send2trash", "rimraf", "::delete(", ".truncate(", "remove-item"].iter().any(|mark| lower.contains(mark)) { return Err(AutoStop::Deletes); }
        let words = lower.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-').filter(|word| !word.is_empty()).collect::<Vec<_>>();
        if ["subprocess", "os.system", "os.popen", "child_process", "exec(", "spawn", "system(", "popen(", "`", "$(", "%x"].iter().any(|mark| lower.contains(mark)) {
            if words.iter().any(|word| ["rm", "del", "shred"].contains(word)) { return Err(AutoStop::Deletes); }
            if words.iter().any(|word| ["push", "publish"].contains(word)) { return Err(AutoStop::Publishes); }
            if words.iter().any(|word| MACHINE.contains(word) && !["at", "service"].contains(word)) { return Err(AutoStop::Outside); }
        }
        for quote in ['\'', '"', '`'] {
            for text in code.split(quote).skip(1).step_by(2) {
                if text.is_empty() || text.contains(char::is_whitespace) || text.contains("://") || text.len() > 400 { continue; }
                let here = |name: &str| folders.iter().any(|folder| folder.join(name).is_file());
                if git_folder(text) || secret_name(text, Some(&here)) { return Err(AutoStop::Secret); }
                // `"/api/users"` is an address; `"/etc/hosts"` is a file of this computer.
                const UNIX_ROOTS: &[&str] = &["etc", "var", "usr", "tmp", "home", "root", "proc", "sys", "opt", "bin", "sbin", "dev", "Users", "Library", "System", "private"];
                let real = !text.starts_with('/') || text.split('/').nth(1).is_some_and(|first| !first.is_empty() && (UNIX_ROOTS.contains(&first) || Path::new("/").join(first).exists()));
                if real && (text.starts_with(['/', '~']) || text.starts_with("../")) && text.len() > 1 && self.piece(text, folders, false, false).is_err() { return Err(AutoStop::Outside); }
            }
        }
        Ok(())
    }

    fn git(&self, words: &[Word], folders: &[PathBuf], skip: &mut Vec<usize>) -> Result<(), AutoStop> {
        let mut at = 1;
        while let Some(word) = words.get(at).filter(|word| word.text.starts_with('-')) {
            if word.text == "-c" || word.text == "--config-env" {
                // `git -c alias.x='!rm -rf .' x` runs a command of its own.
                if words.get(at + 1).is_some_and(|value| { let value = value.text.to_lowercase(); value.starts_with("alias.") || value.contains('!') || ["sshcommand", "hookspath", "pager", "editor", "helper"].iter().any(|name| value.contains(name)) && !value.ends_with("=cat") && !value.ends_with('=') }) { return Err(AutoStop::Unreadable); }
                at += 1;
            } else if ["-C", "--git-dir", "--work-tree", "--exec-path", "--namespace"].contains(&word.text.as_str()) { at += 1; }
            at += 1;
        }
        let Some(sub) = words.get(at).map(|word| word.text.as_str()) else { return Ok(()) };
        let args = words[at + 1..].iter().map(|word| word.text.as_str()).collect::<Vec<_>>();
        let has = |names: &[&str]| args.iter().any(|arg| names.contains(arg));
        let short = |letter: char| args.iter().any(|arg| arg.starts_with('-') && !arg.starts_with("--") && arg.contains(letter));
        let first = args.iter().find(|arg| !arg.starts_with('-')).copied().unwrap_or("");
        let dry = has(&["--dry-run"]) || short('n');
        let names_a_file = || args.iter().filter(|arg| !arg.starts_with('-')).any(|arg| folders.iter().any(|folder| folder.join(arg).exists()));
        let deletes = match sub {
            "rm" => !has(&["--cached"]) && !dry,
            "clean" => !dry,
            "reset" => has(&["--hard", "--merge", "--keep"]),
            "checkout" => has(&["--", ".", "--force", "-f"]) || (!short('b') && !short('B') && names_a_file()),
            "switch" => has(&["--discard-changes", "--force", "-f"]),
            "restore" => !(has(&["--staged"]) || short('S')) || has(&["--worktree"]) || short('W'),
            "stash" => ["drop", "clear"].contains(&first),
            "branch" => short('D') || (has(&["--delete"]) && has(&["--force"])),
            "worktree" => ["remove", "prune"].contains(&first),
            "tag" => short('d') || has(&["--delete"]),
            "reflog" => ["expire", "delete"].contains(&first),
            "gc" => args.iter().any(|arg| arg.starts_with("--prune")),
            "update-ref" => short('d'),
            "filter-branch" | "filter-repo" | "prune" => true,
            _ => false,
        };
        if deletes { return Err(AutoStop::Deletes); }
        if sub == "push" || sub == "send-email" || sub == "send-pack" || (sub == "svn" && first == "dcommit") || (sub == "subtree" && first == "push") || (sub == "lfs" && first == "push") { return Err(AutoStop::Publishes); }
        if sub == "config" && has(&["--global", "--system"]) && !has(&["--get", "--list", "-l", "--get-all"]) { return Err(AutoStop::Outside); }
        if sub == "credential" || sub.starts_with("credential-") { return Err(AutoStop::Secret); }
        // A message is text, whatever it mentions.
        if ["commit", "tag", "merge", "notes", "stash"].contains(&sub) {
            for (index, arg) in args.iter().enumerate() {
                if arg.starts_with("--message=") { skip.push(at + 1 + index); }
                if ["--message", "--author", "--trailer", "--date"].contains(arg) || (arg.starts_with('-') && !arg.starts_with("--") && arg.ends_with('m')) { skip.push(at + 2 + index); }
            }
        }
        if ["log", "grep"].contains(&sub) { for (index, arg) in args.iter().enumerate() { if arg.starts_with("--grep") || arg.starts_with("-S") || arg.starts_with("-G") { skip.push(at + 1 + index); } } }
        Ok(())
    }

    /// Paths inside a container are not paths here; what it shares with this computer is.
    fn container(&self, words: &[Word], folders: &[PathBuf]) -> Result<(), AutoStop> {
        let args = words[1..].iter().map(|word| word.text.as_str()).collect::<Vec<_>>();
        let plain = args.iter().filter(|arg| !arg.starts_with('-')).copied().collect::<Vec<_>>();
        let first = plain.first().copied().unwrap_or("");
        let second = plain.get(1).copied().unwrap_or("");
        if first == "push" || args.contains(&"--push") || (["compose", "image", "manifest"].contains(&first) && second == "push") { return Err(AutoStop::Publishes); }
        let removes = ["rm", "rmi", "prune", "remove"];
        if removes.contains(&first) || (["container", "image", "volume", "system", "network", "builder", "buildx"].contains(&first) && removes.contains(&second)) || (["compose", "exec", "run"].contains(&first) && plain.contains(&"rm")) || (plain.contains(&"down") && args.iter().any(|arg| ["-v", "--volumes", "--rmi"].contains(arg))) { return Err(AutoStop::Deletes); }
        if args.iter().any(|arg| *arg == "--privileged" || arg.starts_with("--pid=host")) { return Err(AutoStop::Outside); }
        for (index, word) in words.iter().enumerate().skip(1) {
            let shared = ["-v", "--volume"].contains(&words[index - 1].text.as_str()).then_some(word.text.as_str()).or_else(|| word.text.strip_prefix("--volume="))
                .and_then(|shared| shared.split(':').next())
                .or_else(|| (words[index - 1].text == "--mount" || word.text.starts_with("--mount=")).then(|| word.text.split([',', '=']).skip_while(|part| !["source", "src"].contains(part)).nth(1)).flatten());
            // A name without a slash is a volume of its own.
            if let Some(shared) = shared.filter(|shared| shared.contains(['/', '\\', '~', '$', '.'])) { self.piece(shared, folders, false, false)?; }
            let here = |name: &str| folders.iter().any(|folder| folder.join(name).is_file());
            if word.text.split(['=', ':']).any(|piece| secret_name(piece, Some(&here))) { return Err(AutoStop::Secret); }
        }
        for target in ["-f", "--file", "--project-directory"] { if let Some(at) = words.iter().position(|word| word.text == target) { if let Some(word) = words.get(at + 1) { self.word(word, folders, false, false)?; } } }
        Ok(())
    }
}

/// `gh` and `glab`: looking runs, and whatever other people would see asks.
fn forge_tool(args: &[&str]) -> Result<(), AutoStop> {
    let plain = args.iter().enumerate().filter(|(at, arg)| !arg.starts_with('-') && !at.checked_sub(1).is_some_and(|before| ["-R", "--repo"].contains(&args[before]))).map(|(_, arg)| *arg).collect::<Vec<_>>();
    let (first, second) = (plain.first().copied().unwrap_or(""), plain.get(1).copied().unwrap_or(""));
    if first == "auth" { return if second == "status" { Ok(()) } else { Err(AutoStop::Secret) }; }
    if first == "secret" || first == "variable" { return Err(AutoStop::Secret); }
    if first == "api" {
        let method = args.iter().position(|arg| ["-X", "--method"].contains(arg)).and_then(|at| args.get(at + 1)).map(|method| method.to_uppercase())
            .or_else(|| args.iter().find_map(|arg| arg.strip_prefix("--method=").or_else(|| arg.strip_prefix("-X")).filter(|method| !method.is_empty()).map(str::to_uppercase)));
        let fields = args.iter().any(|arg| ["-f", "-F", "--field", "--raw-field", "--input"].contains(arg));
        return if method.as_deref().map_or(!fields, |method| method == "GET" || method == "HEAD") { Ok(()) } else { Err(AutoStop::Publishes) };
    }
    let looks = ["", "view", "list", "ls", "status", "diff", "checks", "clone", "checkout", "co", "watch", "download", "browse", "version", "help", "trace"];
    if first == "search" || first == "status" || looks.contains(&first) || (!second.is_empty() && looks.contains(&second)) || args.iter().any(|arg| ["--help", "--version"].contains(arg)) { Ok(()) } else { Err(AutoStop::Publishes) }
}

/// A download runs. Sending something to another computer asks.
fn sends_data(head: &str, args: &[&str]) -> Result<(), AutoStop> {
    let local = args.iter().any(|arg| {
        let host = arg.split_once("://").map_or(*arg, |(_, rest)| rest);
        ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"].iter().any(|name| host.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/', '?'])))
    });
    let uploads = args.iter().any(|arg| ["-T", "--upload-file", "-F", "--form", "--post-file"].contains(arg) || ["--upload-file=", "--form=", "--post-file=", "--body-file="].iter().any(|option| arg.starts_with(option)) || (arg.starts_with("-F") && head == "curl"));
    let body = args.iter().any(|arg| ["-d", "--data", "--data-raw", "--data-binary", "--data-urlencode", "--json", "--post-data", "-body", "-Body", "-InFile"].contains(arg) || arg.starts_with("--data") || arg.starts_with("--post-data") || arg.starts_with("--json=") || (arg.starts_with("-d") && head == "curl"));
    let as_query = args.iter().any(|arg| ["-G", "--get"].contains(arg));
    let method = args.iter().position(|arg| ["-X", "--request", "--method", "-Method", "-method"].contains(arg)).and_then(|at| args.get(at + 1)).copied()
        .or_else(|| args.iter().find_map(|arg| arg.strip_prefix("--request=").or_else(|| arg.strip_prefix("--method=")).or_else(|| arg.strip_prefix("-X")).filter(|method| !method.is_empty())))
        .or_else(|| args.first().filter(|_| ["http", "https", "xh"].contains(&head)).copied())
        .is_some_and(|method| ["POST", "PUT", "PATCH", "DELETE"].contains(&method.to_uppercase().as_str()));
    if !local && (uploads || method || (body && !as_query)) { Err(AutoStop::Publishes) } else { Ok(()) }
}

fn package_tool(head: &str, args: &[&str]) -> Result<(), AutoStop> {
    let plain = args.iter().filter(|arg| !arg.starts_with('-')).copied().collect::<Vec<_>>();
    let first = plain.first().copied().unwrap_or("");
    let second = plain.get(1).copied().unwrap_or("");
    let publishes = match head {
        "npm" | "pnpm" | "yarn" | "bun" => {
            if first == "token" || (first == "config" && ["get", "list", "ls"].contains(&second) && plain.iter().any(|word| word.contains("auth"))) { return Err(AutoStop::Secret); }
            let script = if ["run", "run-script"].contains(&first) { second } else if head != "npm" { first } else { "" };
            ["publish", "unpublish", "deprecate", "dist-tag", "owner", "access"].contains(&first) || (first == "npm" && second == "publish") || publishing_name(script)
        }
        "cargo" => ["publish", "yank", "owner"].contains(&first),
        "gem" => ["push", "yank"].contains(&first),
        "twine" => first == "upload",
        "poetry" | "uv" | "flit" | "hatch" | "pdm" => first == "publish",
        "dotnet" | "nuget" => plain.contains(&"push"),
        "mvn" | "mvnw" => plain.iter().any(|word| word.starts_with("deploy") || word.starts_with("release")),
        "gradle" | "gradlew" => plain.iter().any(|word| word.to_lowercase().contains("publish")),
        "oras" | "crane" | "skopeo" => plain.iter().any(|word| ["push", "copy", "cp"].contains(word)),
        "make" | "just" | "task" | "rake" | "gulp" | "nx" | "turbo" | "mage" => plain.iter().any(|word| publishing_name(word)),
        _ => false,
    };
    if publishes { Err(AutoStop::Publishes) } else { Ok(()) }
}

#[cfg(test)]
#[path = "auto_approve_tests.rs"]
mod tests;
