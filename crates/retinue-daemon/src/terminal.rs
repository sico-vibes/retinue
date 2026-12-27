//! The daemon's own terminal (28 November 2026, lane B).
//!
//! The PTY moves out of the native shell and into `retinued`, because the daemon
//! is the only process the desktop window, a signed-in Retinue Web tab and a
//! headless host can all reach (`docs/research/terminal/03-design.md`, sections
//! 3.1 to 3.5). Its methods and four live events; the contract is in
//! `docs/ipc-contract.md`.
//!
//! The rules this module keeps, each with the test or the gate that pins it:
//!
//! * **Live only.** Terminal output never goes on `AppState.events`. It gets its
//!   own broadcast channel, so nothing here is written to `app_events`, given a
//!   replayable sequence, or sent to a paired phone: the remote gateway
//!   subscribes to `daemon.events` and never to this channel. Every `terminal.*`
//!   method is class `never` in `apps/desktop/src/remote/tiers.json` and every
//!   terminal event is `drop`.
//! * **Memory only.** No transcript is written anywhere (owner decision D2). The
//!   replay ring is 256 KiB per terminal in memory, and a daemon restart loses
//!   scrollback by design.
//! * **Contained.** `cwd` is canonicalised and must stay inside the
//!   conversation's project folder; UNC and device paths are refused.
//! * **Six live per app.** The refusal names the number (owner decision D4).
//! * **No secrets in the shell's environment.** Every `RETINUE_*` and
//!   `WEBVIEW2_*` variable and the terminal-multiplexer keys are removed before
//!   the shell starts.
//! * **Killed with their owner.** Each shell is attached to a Job Object with
//!   kill-on-close (`retinue_process::attach_running_process_id`), and on Unix it
//!   starts in its own process group, so closing a terminal takes the tree and a
//!   daemon exit takes every shell.
//! * **Never logged.** No terminal input or output is logged, at any level.

use crate::{derr, AppState, DispatchError};
use axum::http::StatusCode;
use chrono::Utc;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use retinue_process::ProcessTree;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;

/// Today's cap, now stated in the refusal (owner decision D4).
const MAX_TERMINALS: usize = 6;
/// `terminal.write` takes at most this many UTF-16 code units per call.
const MAX_WRITE_UNITS: usize = 64 * 1024;
/// A path longer than this is refused before it reaches the filesystem.
const MAX_PATH_BYTES: usize = 4096;
const MAX_COLS: u16 = 500;
const MAX_ROWS: u16 = 300;
const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;
/// The replay ring: roughly the screen the owner left, times a few, in memory.
const RING_BYTES: usize = 256 * 1024;
/// The live frame channel. A lagged socket is resynced with `terminal.gap`.
const FRAME_CAPACITY: usize = 256;

const READ_CHUNK: usize = 8 * 1024;
/// Coalesce at 16 KiB or 8 ms, whichever comes first (the window's proven pair).
const COALESCE_BYTES: usize = 16 * 1024;
const COALESCE_WINDOW: Duration = Duration::from_millis(8);
/// Bound one shell's output so a build log cannot flood every viewer.
const MAX_BYTES_PER_SECOND: usize = 4 * 1024 * 1024;
const EXIT_WAIT: Duration = Duration::from_secs(1);
const PUMP_WAIT: Duration = Duration::from_secs(2);
const QUEUE_DEPTH: usize = 64;

/// Variables a shell must never inherit: Retinue's own, WebView2's, and the
/// multiplexer keys a nested shell would otherwise believe it is already inside.
const STRIPPED: [&str; 4] = ["TMUX", "TMUX_PANE", "STY", "ZELLIJ"];

/// One terminal as the window sees it. `status` is `running` or `exited`;
/// `failed` is reserved for a terminal the daemon had to abandon.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    pub id: String,
    pub session_id: String,
    pub project_path: String,
    pub cwd: String,
    pub shell: String,
    pub cols: u16,
    pub rows: u16,
    pub status: &'static str,
    pub pid: Option<u32>,
    pub exit_code: Option<u32>,
    pub started_at: String,
}

/// One live-only frame. The envelope keeps the shape the shell's bridge and the
/// web tab already parse (`DaemonEvent` with `v == 1`), plus `live: true`, which
/// says this event is outside the replay window and must not move a cursor.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalFrame {
    pub v: u16,
    pub event_id: String,
    pub sequence: u64,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub live: bool,
    pub payload: Value,
}

impl TerminalFrame {
    fn new(kind: &str, payload: Value, sequence: u64) -> Self {
        let id = payload.get("id").and_then(Value::as_str).unwrap_or("");
        let tag = payload
            .get("seq")
            .and_then(Value::as_u64)
            .map(|seq| seq.to_string())
            .or_else(|| payload.get("status").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| "event".to_owned());
        Self {
            v: 1,
            event_id: format!("tl_{id}_{tag}"),
            sequence,
            timestamp: Utc::now().to_rfc3339(),
            event_type: kind.to_owned(),
            live: true,
            payload,
        }
    }
}

/// The frame channel and the last global sequence, held apart from the session
/// map so a pump thread can send without owning the registry.
#[derive(Clone)]
struct Frames {
    sender: broadcast::Sender<TerminalFrame>,
    sequence: Arc<AtomicU64>,
}

impl Frames {
    fn send(&self, kind: &str, payload: Value) {
        let frame = TerminalFrame::new(kind, payload, self.sequence.load(Ordering::Relaxed));
        // No receiver is not an error: a window that is gone has nothing to tell.
        let _ = self.sender.send(frame);
    }
}

/// Every terminal this app has open. One per app, in `AppState.terminal`.
pub struct Terminals {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    frames: Frames,
    next_id: AtomicU64,
    /// One open at a time, so the live cap cannot be passed by two clicks.
    opening: Mutex<()>,
}

impl Default for Terminals {
    fn default() -> Self {
        Self::new()
    }
}

impl Terminals {
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(FRAME_CAPACITY);
        Self {
            sessions: Mutex::new(HashMap::new()),
            frames: Frames { sender, sequence: Arc::new(AtomicU64::new(0)) },
            next_id: AtomicU64::new(1),
            opening: Mutex::new(()),
        }
    }

    /// A receiver for one event socket's own second branch.
    pub fn subscribe(&self) -> broadcast::Receiver<TerminalFrame> {
        self.frames.sender.subscribe()
    }

    /// Keeps the context sequence on live frames current. It is only context: a
    /// client ignores it on a frame marked `live`.
    pub fn note_sequence(&self, sequence: u64) {
        self.frames.sequence.fetch_max(sequence, Ordering::Relaxed);
    }

    /// One `terminal.gap` per known terminal, for a socket that lagged. The
    /// client answers each with `terminal.state`, as T3's overflow rule does.
    pub fn gap_frames(&self) -> Vec<TerminalFrame> {
        let sequence = self.frames.sequence.load(Ordering::Relaxed);
        let sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions
            .values()
            .filter_map(|session| {
                let to = session.seq();
                (to > 0).then(|| TerminalFrame::new("terminal.gap", json!({"id": session.id, "from": 0, "to": to}), sequence))
            })
            .collect()
    }

    /// Test-only: put one frame on the live channel, so a socket test can prove
    /// a frame is routed without spawning a real shell. Never compiled into the
    /// daemon.
    #[cfg(test)]
    pub(crate) fn send_test_frame(&self, kind: &str, payload: Value) {
        self.frames.send(kind, payload);
    }

    /// The conversations that have a shell, so a deleted one can be found.
    fn session_ids(&self) -> HashSet<String> {
        let sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.values().map(|session| session.session_id.clone()).collect()
    }

    fn take_session(&self, session_id: &str) -> Vec<Arc<Session>> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        let ids: Vec<String> = sessions
            .iter()
            .filter(|(_, session)| session.session_id == session_id)
            .map(|(id, _)| id.clone())
            .collect();
        ids.into_iter().filter_map(|id| sessions.remove(&id)).collect()
    }

    fn take_all(&self) -> Vec<Arc<Session>> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.drain().map(|(_, session)| session).collect()
    }

    fn live_count(&self) -> usize {
        let sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.values().filter(|session| !session.ended.load(Ordering::Acquire)).count()
    }

    fn lookup(&self, id: &str) -> Option<Arc<Session>> {
        if id.is_empty() || id.len() > 64 {
            return None;
        }
        let sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.get(id).cloned()
    }

    fn insert(&self, session: Arc<Session>) {
        let mut sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.insert(session.id.clone(), session);
    }

    fn list(&self, session_id: Option<&str>) -> Vec<TerminalInfo> {
        let sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        let mut rows: Vec<(bool, u64, TerminalInfo)> = sessions
            .values()
            .filter(|session| session_id.is_none_or(|id| session.session_id == id))
            .map(|session| (session.ended.load(Ordering::Acquire), session.ordinal, session.info()))
            .collect();
        // Live terminals first, each group in the order they were opened.
        rows.sort_by_key(|(ended, ordinal, _)| (*ended, *ordinal));
        rows.into_iter().map(|(_, _, info)| info).collect()
    }

    fn take_session_by_id(&self, id: &str) -> Vec<Arc<Session>> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|error| error.into_inner());
        sessions.remove(id).into_iter().collect()
    }
}

/// One shell and everything that feeds it.
struct Session {
    id: String,
    session_id: String,
    ordinal: u64,
    project_path: String,
    cwd: String,
    shell: String,
    pid: Option<u32>,
    started_at: String,
    grid: Mutex<(u16, u16)>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    /// What waits to be typed. A program that is not reading blocks the write to its
    /// terminal, so a thread of its own does it and no request waits for it.
    input: SyncSender<Vec<u8>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    /// The job object (Windows) or process group (Unix) the shell belongs to.
    tree: Mutex<Option<ProcessTree>>,
    /// The last output and its sequence, under one lock so a snapshot and a frame
    /// cannot disagree about what the ring already holds.
    ring: Mutex<Ring>,
    /// The UI asked for the shell to go away; output and input stop at once.
    closing: AtomicBool,
    /// The shell is gone and its exit code is final.
    ended: AtomicBool,
    exit_code: Mutex<Option<u32>>,
    pump: Mutex<Option<Pump>>,
}

/// The thread that turns pty reads into frames. `done` disconnects when it returns.
struct Pump {
    handle: JoinHandle<()>,
    done: Receiver<()>,
}

impl Session {
    fn info(&self) -> TerminalInfo {
        let (cols, rows) = *self.grid.lock().unwrap_or_else(|error| error.into_inner());
        TerminalInfo {
            id: self.id.clone(),
            session_id: self.session_id.clone(),
            project_path: self.project_path.clone(),
            cwd: self.cwd.clone(),
            shell: self.shell.clone(),
            cols,
            rows,
            status: if self.ended.load(Ordering::Acquire) { "exited" } else { "running" },
            pid: self.pid,
            exit_code: *self.exit_code.lock().unwrap_or_else(|error| error.into_inner()),
            started_at: self.started_at.clone(),
        }
    }

    /// Kill the shell and everything it started. The pump still reports the exit.
    fn stop(&self) {
        self.closing.store(true, Ordering::Release);
        let tree = self.tree.lock().unwrap_or_else(|error| error.into_inner()).take();
        if let Some(tree) = tree {
            let _ = tree.terminate();
        }
        if !self.ended.load(Ordering::Acquire) {
            let mut child = self.child.lock().unwrap_or_else(|error| error.into_inner());
            if let Ok(Some(status)) = child.try_wait() {
                *self.exit_code.lock().unwrap_or_else(|error| error.into_inner()) = Some(status.exit_code());
            } else {
                // Kill fails on a shell that just exited; the wait below decides.
                let _ = child.kill();
                if let Ok(status) = child.wait() {
                    *self.exit_code.lock().unwrap_or_else(|error| error.into_inner()) = Some(status.exit_code());
                }
            }
        }
        self.ended.store(true, Ordering::Release);
    }

    /// Whether the shell waits for a program it started. `None` when it cannot be told.
    fn program_running(&self) -> Option<bool> {
        if self.ended.load(Ordering::Acquire) { return Some(false); }
        let shell = self.pid?;
        // At its prompt the shell's own process group is the terminal's foreground one.
        #[cfg(unix)]
        return self.master.try_lock().ok()?.process_group_leader().and_then(|group| u32::try_from(group).ok()).map(|group| group != shell);
        #[cfg(windows)]
        return crate::preview::has_child_process(shell);
        #[cfg(not(any(unix, windows)))]
        return None;
    }

    /// Join the pump, but never hang on it: a wedged read is left detached.
    fn wait_for_pump(&self) {
        let pump = self.pump.lock().ok().and_then(|mut slot| slot.take());
        let Some(pump) = pump else { return };
        if !matches!(pump.done.recv_timeout(PUMP_WAIT), Err(RecvTimeoutError::Timeout)) {
            let _ = pump.handle.join();
        }
    }

    /// The last sequence sent, read with the ring so a resync is consistent.
    fn seq(&self) -> u64 {
        self.ring.lock().unwrap_or_else(|error| error.into_inner()).seq
    }

    /// The ring and its sequence as one snapshot: any frame numbered above this
    /// was sent after the copy, and any frame at or below it is already in it.
    fn snapshot(&self) -> (String, u64) {
        let ring = self.ring.lock().unwrap_or_else(|error| error.into_inner());
        (ring.text(), ring.seq)
    }

    fn set_grid(&self, cols: u16, rows: u16) {
        *self.grid.lock().unwrap_or_else(|error| error.into_inner()) = (cols, rows);
    }
}

/// The last 256 KiB of output, in memory, raw so it repaints the same screen.
struct Ring {
    bytes: VecDeque<u8>,
    /// The sequence of the last frame this ring holds; 0 before any output.
    seq: u64,
}

impl Ring {
    fn new() -> Self {
        Self { bytes: VecDeque::with_capacity(RING_BYTES.min(64 * 1024)), seq: 0 }
    }

    /// Appends output and returns the sequence of the frame that carries it.
    fn push(&mut self, data: &str) -> u64 {
        for byte in data.as_bytes() {
            if self.bytes.len() >= RING_BYTES {
                self.bytes.pop_front();
            }
            self.bytes.push_back(*byte);
        }
        self.seq += 1;
        self.seq
    }

    fn text(&self) -> String {
        let (first, second) = self.bytes.as_slices();
        let mut bytes = Vec::with_capacity(first.len() + second.len());
        bytes.extend_from_slice(first);
        bytes.extend_from_slice(second);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

// ---------------------------------------------------------------------------
// The RPC

/// Every method is `never` for a remote device.
pub async fn rpc(st: &AppState, method: &str, p: &Value) -> Result<Value, DispatchError> {
    match method {
        "terminal.list" => list(st, p),
        "terminal.open" => open(st, p),
        "terminal.state" => state(st, p),
        "terminal.write" => write(st, p),
        "terminal.resize" => resize(st, p),
        "terminal.close" => close(st, p),
        "terminal.busy" => busy(st, p),
        _ => Err(derr("not_found", "That terminal method does not exist.", StatusCode::NOT_FOUND)),
    }
}

/// `terminal.list { sessionId? }` → `{ terminals: Terminal[] }`, live first in
/// the order they were opened, then exited ones that have not been closed.
fn list(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    prune_missing_conversations(st);
    let session_id = match p.get("sessionId") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId must be a string", StatusCode::BAD_REQUEST))?),
    };
    Ok(json!({"terminals": st.terminal.list(session_id)}))
}

/// `terminal.open { sessionId, cwd?, shell?, cols?, rows? }` → `{ terminal }`.
fn open(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    prune_missing_conversations(st);
    let session_id = p["sessionId"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "sessionId is required", StatusCode::BAD_REQUEST))?;
    let row = st.db.session_detail(session_id).map_err(|_| derr("not_found", "Conversation not found.", StatusCode::NOT_FOUND))?;
    let project = project_dir(row["projectPath"].as_str().unwrap_or(""))?;
    let project_display = user_path(&project)?;
    let cwd = match p.get("cwd").and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => folder_inside(value, &project)?,
        None => project.clone(),
    };
    let cwd_display = if cwd == project { project_display.clone() } else { user_path(&cwd)? };
    let shell = choose_shell(p.get("shell").and_then(Value::as_str))?;
    let cols = size_param(p.get("cols"), DEFAULT_COLS, MAX_COLS, "cols")?;
    let rows = size_param(p.get("rows"), DEFAULT_ROWS, MAX_ROWS, "rows")?;
    // Count and insert under one lock, so two requests cannot both take the last
    // of the six slots.
    let _opening = st.terminal.opening.lock().map_err(|_| derr("internal", "The terminal service is unavailable.", StatusCode::INTERNAL_SERVER_ERROR))?;
    if st.terminal.live_count() >= MAX_TERMINALS {
        return Err(derr("conflict", &format!("Close a terminal before opening another one: Retinue keeps {MAX_TERMINALS} open at a time."), StatusCode::CONFLICT));
    }

    let size = PtySize { rows, cols, pixel_width: 0, pixel_height: 0 };
    let pair = native_pty_system().openpty(size).map_err(|_| derr("internal", "A terminal could not be opened on this device.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let mut command = CommandBuilder::new(&shell.exe);
    command.args(shell.args.iter().map(String::as_str));
    command.cwd(cwd_display.as_path());
    sanitize_environment(&mut command);
    let child = pair.slave.spawn_command(command).map_err(|_| derr("internal", "The selected shell could not be started.", StatusCode::INTERNAL_SERVER_ERROR))?;
    let pid = child.process_id();
    drop(pair.slave);
    // A shell outside the job could outlive the app; that is the one thing this
    // feature must not allow, so a tree that cannot be owned is not started.
    let tree = match pid.map(retinue_process::ProcessTree::attach_running_process_id) {
        Some(Ok(tree)) => tree,
        Some(Err(_)) => {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err(derr("internal", "The shell could not be placed under Retinue's control, so it was stopped.", StatusCode::INTERNAL_SERVER_ERROR));
        }
        None => {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err(derr("internal", "The shell reported no process id, so it could not be controlled and was stopped.", StatusCode::INTERNAL_SERVER_ERROR));
        }
    };
    let (reader, writer) = match (pair.master.try_clone_reader(), pair.master.take_writer()) {
        (Ok(reader), Ok(writer)) => (reader, writer),
        _ => {
            // Never leave a half-built terminal with a live shell behind it.
            let _ = tree.terminate();
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err(derr("internal", "The terminal could not be started, so its shell was stopped.", StatusCode::INTERNAL_SERVER_ERROR));
        }
    };

    let ordinal = st.terminal.next_id.fetch_add(1, Ordering::Relaxed);
    let id = format!("term-{ordinal}");
    let session = Arc::new(Session {
        id: id.clone(),
        session_id: session_id.to_owned(),
        ordinal,
        project_path: project_display.to_string_lossy().into_owned(),
        cwd: cwd_display.to_string_lossy().into_owned(),
        shell: shell.id.to_owned(),
        pid,
        started_at: Utc::now().to_rfc3339(),
        grid: Mutex::new((cols, rows)),
        master: Mutex::new(pair.master),
        input: spawn_writer(writer),
        child: Mutex::new(child),
        tree: Mutex::new(Some(tree)),
        ring: Mutex::new(Ring::new()),
        closing: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        exit_code: Mutex::new(None),
        pump: Mutex::new(None),
    });
    let info = session.info();
    st.terminal.insert(Arc::clone(&session));
    st.terminal.frames.send("terminal.changed", json!({"id": id, "status": "running"}));
    // Started after the insert so no frame can name an unknown terminal.
    let pump = spawn_pump(reader, st.terminal.frames.clone(), Arc::clone(&session));
    if let Ok(mut slot) = session.pump.lock() {
        *slot = Some(pump);
    }
    Ok(json!({"terminal": info}))
}

/// `terminal.state { id }` → `{ terminal, history, seq }`, where `history` is the
/// ring's bytes and `seq` is the last sequence sent on this terminal.
fn state(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = required_id(p)?;
    let session = st.terminal.lookup(id).ok_or_else(closed_error)?;
    let (history, seq) = session.snapshot();
    Ok(json!({
        "terminal": session.info(),
        "history": history,
        "seq": seq,
    }))
}

/// `terminal.write { id, data }` → `{}`. Over-long input is truncated at a
/// character boundary instead of splitting a code point.
fn write(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = required_id(p)?;
    let data = p["data"].as_str().ok_or_else(|| derr("invalid_argument", "data must be a string", StatusCode::BAD_REQUEST))?;
    let session = st.terminal.lookup(id).ok_or_else(closed_error)?;
    if session.closing.load(Ordering::Acquire) || session.ended.load(Ordering::Acquire) {
        return Err(closed_error());
    }
    let data = truncate_utf16(data, MAX_WRITE_UNITS);
    if data.is_empty() {
        return Ok(json!({}));
    }
    session.input.try_send(data.as_bytes().to_vec()).map_err(|refused| match refused {
        TrySendError::Full(_) => derr("conflict", "The program in this terminal is not reading what you type. Try again when it is, or press the terminal's close button.", StatusCode::CONFLICT),
        TrySendError::Disconnected(_) => closed_error(),
    })?;
    Ok(json!({}))
}

/// How many writes may wait for a program that is not reading.
const MAX_WAITING_WRITES: usize = 64;

/// Types into the terminal, in order, on its own thread. It ends with the terminal:
/// when the session is dropped, or when the write fails because the shell is gone.
fn spawn_writer(mut writer: Box<dyn Write + Send>) -> SyncSender<Vec<u8>> {
    let (input, waiting) = sync_channel::<Vec<u8>>(MAX_WAITING_WRITES);
    std::thread::spawn(move || {
        while let Ok(data) = waiting.recv() {
            if writer.write_all(&data).and_then(|()| writer.flush()).is_err() { return; }
        }
    });
    input
}

/// `terminal.resize { id, cols, rows }` → `{}`. The PTY takes this view's grid
/// directly: the contract carries no viewer identity, so there is no smallest
/// attached viewer to resolve (see `docs/ipc-contract.md`).
fn resize(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = required_id(p)?;
    let cols = size_param(p.get("cols"), DEFAULT_COLS, MAX_COLS, "cols")?;
    let rows = size_param(p.get("rows"), DEFAULT_ROWS, MAX_ROWS, "rows")?;
    let session = st.terminal.lookup(id).ok_or_else(closed_error)?;
    if session.ended.load(Ordering::Acquire) {
        return Ok(json!({}));
    }
    {
        let master = session.master.lock().map_err(|_| derr("conflict", "The terminal is unavailable.", StatusCode::CONFLICT))?;
        master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|_| derr("conflict", "The terminal could not be resized.", StatusCode::CONFLICT))?;
    }
    session.set_grid(cols, rows);
    Ok(json!({}))
}

/// `terminal.busy { id }` → `{ running: boolean | null }`: whether a program runs in the
/// shell now, so the window can ask before it closes one (25 December 2026). `null` means
/// it cannot be told; it is an answer and never an error, so it never blocks closing.
fn busy(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let session = st.terminal.lookup(required_id(p)?);
    Ok(json!({"running": session.and_then(|session| session.program_running())}))
}

/// `terminal.close { id }` → `{}`. Killing a tree can take a moment, so it runs
/// off the request thread. Closing an unknown terminal is not an error.
fn close(st: &AppState, p: &Value) -> Result<Value, DispatchError> {
    let id = required_id(p)?;
    let sessions = st.terminal.take_session_by_id(id);
    if sessions.is_empty() {
        return Ok(json!({}));
    }
    for session in &sessions {
        st.terminal.frames.send("terminal.changed", json!({"id": session.id, "status": "closed"}));
    }
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn_blocking(move || stop_all(sessions));
    } else {
        stop_all(sessions);
    }
    Ok(json!({}))
}

/// Stops every shell of a conversation. Called when the conversation is deleted,
/// and again as a backstop when a terminal method notices it is gone.
pub fn close_for_session(st: &AppState, session_id: &str) {
    let sessions = st.terminal.take_session(session_id);
    if sessions.is_empty() {
        return;
    }
    for session in &sessions {
        st.terminal.frames.send("terminal.changed", json!({"id": session.id, "status": "closed"}));
    }
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn_blocking(move || stop_all(sessions));
    } else {
        stop_all(sessions);
    }
}

/// Every shell dies with the daemon. Awaited at exit so the trees are down before
/// the process ends; the job object would also close with the process.
pub async fn shutdown(st: &AppState) {
    let sessions = st.terminal.take_all();
    if sessions.is_empty() {
        return;
    }
    let _ = tokio::task::spawn_blocking(move || stop_all(sessions)).await;
}

fn stop_all(sessions: Vec<Arc<Session>>) {
    for session in sessions {
        session.stop();
        // The pump emits the one exit frame; this only stops waiting on it.
        session.wait_for_pump();
    }
}

/// A conversation deleted while a shell is open takes its shells with it. The
/// `session.delete` arm calls `close_for_session`; this catches anything that
/// path missed (a deletion from an older process, say) before the cap is read.
fn prune_missing_conversations(st: &AppState) {
    for session_id in st.terminal.session_ids() {
        if st.db.session_detail(&session_id).is_err() {
            close_for_session(st, &session_id);
        }
    }
}

fn required_id(p: &Value) -> Result<&str, DispatchError> {
    p["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| derr("invalid_argument", "id is required", StatusCode::BAD_REQUEST))
}

fn closed_error() -> DispatchError {
    derr("not_found", "The terminal has closed.", StatusCode::NOT_FOUND)
}

fn size_param(value: Option<&Value>, default: u16, max: u16, name: &str) -> Result<u16, DispatchError> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(value) => {
            let number = value.as_u64().and_then(|number| u16::try_from(number).ok()).filter(|number| (1..=max).contains(number));
            number.ok_or_else(|| derr("invalid_argument", &format!("{name} must be between 1 and {max}"), StatusCode::BAD_REQUEST))
        }
    }
}

/// The input cap is counted in UTF-16 code units (what the terminal sends), and
/// the cut never splits a character's surrogate pair or a code point.
fn truncate_utf16(data: &str, limit: usize) -> &str {
    let mut units = 0usize;
    for (index, character) in data.char_indices() {
        let width = character.len_utf16();
        if units + width > limit {
            return &data[..index];
        }
        units += width;
    }
    data
}

// ---------------------------------------------------------------------------
// Folders and shells

/// A project folder as `canonicalize` reports it, kept for `starts_with` checks.
fn project_dir(path: &str) -> Result<PathBuf, DispatchError> {
    if path.trim().is_empty() {
        return Err(derr("invalid_argument", "The project folder could not be found.", StatusCode::BAD_REQUEST));
    }
    if path.len() > MAX_PATH_BYTES {
        return Err(derr("invalid_argument", "The project path is too long.", StatusCode::BAD_REQUEST));
    }
    let canonical = PathBuf::from(path).canonicalize().map_err(|_| derr("invalid_argument", "The project folder could not be found.", StatusCode::BAD_REQUEST))?;
    if !canonical.is_dir() {
        return Err(derr("invalid_argument", "The project path is not a folder.", StatusCode::BAD_REQUEST));
    }
    Ok(canonical)
}

fn folder_inside(path: &str, root: &Path) -> Result<PathBuf, DispatchError> {
    if path.len() > MAX_PATH_BYTES {
        return Err(derr("invalid_argument", "The terminal folder path is too long.", StatusCode::BAD_REQUEST));
    }
    let canonical = PathBuf::from(path).canonicalize().map_err(|_| derr("invalid_argument", "The terminal folder could not be found.", StatusCode::BAD_REQUEST))?;
    if !canonical.is_dir() {
        return Err(derr("invalid_argument", "The terminal folder is not a folder.", StatusCode::BAD_REQUEST));
    }
    if !canonical.starts_with(root) {
        return Err(derr("invalid_argument", "The terminal folder must be inside this project.", StatusCode::BAD_REQUEST));
    }
    Ok(canonical)
}

/// Drop the verbatim prefix `canonicalize` adds so the shell sees `D:\x`, and
/// refuse UNC and device paths, which are not plain project folders.
#[cfg(windows)]
fn user_path(path: &Path) -> Result<PathBuf, DispatchError> {
    let text = path.as_os_str().to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        let mut characters = rest.chars();
        let drive = characters.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && characters.next() == Some(':');
        if rest.starts_with(r"UNC\") || !drive {
            return Err(derr("invalid_argument", "That folder is not on a local drive.", StatusCode::BAD_REQUEST));
        }
        return Ok(PathBuf::from(rest));
    }
    if text.starts_with(r"\\") {
        return Err(derr("invalid_argument", "That folder is not on a local drive.", StatusCode::BAD_REQUEST));
    }
    Ok(path.to_path_buf())
}

#[cfg(not(windows))]
fn user_path(path: &Path) -> Result<PathBuf, DispatchError> {
    Ok(path.to_path_buf())
}

struct ShellChoice {
    id: &'static str,
    exe: String,
    args: Vec<String>,
}

#[cfg(windows)]
fn on_path(exe: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&path).any(|dir| !dir.as_os_str().is_empty() && dir.join(exe).is_file())
}

/// Only fixed shells: the id comes from the client and must map to a known one.
#[cfg(windows)]
fn choose_shell(requested: Option<&str>) -> Result<ShellChoice, DispatchError> {
    let shell = |id: &'static str, exe: &str, args: &[&str]| ShellChoice { id, exe: exe.to_owned(), args: args.iter().map(|arg| (*arg).to_owned()).collect() };
    match requested.map(str::trim).filter(|id| !id.is_empty()) {
        Some("powershell") => Ok(shell("powershell", "powershell.exe", &["-NoLogo"])),
        Some("pwsh") if on_path("pwsh.exe") => Ok(shell("pwsh", "pwsh.exe", &["-NoLogo"])),
        Some("pwsh") => Err(derr("invalid_argument", "PowerShell 7 is not installed.", StatusCode::BAD_REQUEST)),
        Some("cmd") => Ok(shell("cmd", "cmd.exe", &[])),
        Some("git-bash") => match git_bash() {
            Some(exe) => Ok(shell("git-bash", &exe.to_string_lossy(), &["--login", "-i"])),
            None => Err(derr("invalid_argument", "Git Bash is not installed.", StatusCode::BAD_REQUEST)),
        },
        // WSL is deferred until a distribution exists to pick (owner decision D3).
        Some("wsl") => Err(derr("invalid_argument", "WSL terminals are not supported yet.", StatusCode::BAD_REQUEST)),
        Some(_) => Err(unknown_shell()),
        // PowerShell is today's default.
        None => Ok(shell("powershell", "powershell.exe", &["-NoLogo"])),
    }
}

#[cfg(windows)]
fn git_bash() -> Option<PathBuf> {
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let exe = program_files.join("Git").join("bin").join("bash.exe");
    exe.is_file().then_some(exe)
}

fn unknown_shell() -> DispatchError {
    #[cfg(windows)]
    let message = "Choose PowerShell, PowerShell 7, Command Prompt or Git Bash.";
    #[cfg(not(windows))]
    let message = "Choose bash, zsh or fish.";
    derr("invalid_argument", message, StatusCode::BAD_REQUEST)
}

/// The owner's `$SHELL` as a login shell, else `/bin/sh` (owner decision D3).
#[cfg(not(windows))]
fn choose_shell(requested: Option<&str>) -> Result<ShellChoice, DispatchError> {
    let requested = requested.map(str::trim).filter(|id| !id.is_empty());
    let (id, exe) = match requested {
        None => default_unix_shell(),
        Some("sh") => ("sh", "sh".to_owned()),
        Some("bash") => ("bash", "bash".to_owned()),
        Some("zsh") => ("zsh", "zsh".to_owned()),
        Some("fish") => ("fish", "fish".to_owned()),
        Some(_) => return Err(unknown_shell()),
    };
    Ok(ShellChoice { id, exe, args: vec!["-l".to_owned()] })
}

#[cfg(not(windows))]
fn default_unix_shell() -> (&'static str, String) {
    let fallback = ("sh", "/bin/sh".to_owned());
    let Some(shell) = std::env::var_os("SHELL").map(PathBuf::from).filter(|path| executable_file(path)) else { return fallback };
    let exe = shell.to_string_lossy().into_owned();
    let name = shell.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let id = match name.as_str() {
        "bash" => "bash",
        "zsh" => "zsh",
        "fish" => "fish",
        _ => "sh",
    };
    (id, exe)
}

#[cfg(unix)]
fn executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_absolute() && path.metadata().map(|data| data.is_file() && data.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// No Retinue secret may reach a user shell's environment.
fn sanitize_environment(command: &mut CommandBuilder) {
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        let upper = name.to_ascii_uppercase();
        if upper.starts_with("RETINUE_") || upper.starts_with("WEBVIEW2_") || STRIPPED.iter().any(|key| upper == *key) {
            command.env_remove(name.as_ref());
        }
    }
    command.env("TERM_PROGRAM", "Retinue");
    command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    command.env("COLORTERM", "truecolor");
    // `pwsh` is not Windows Terminal here, so it is told colours are safe.
    #[cfg(unix)]
    command.env("TERM", "xterm-256color");
}

// ---------------------------------------------------------------------------
// The pump

fn spawn_pump(reader: Box<dyn Read + Send>, frames: Frames, session: Arc<Session>) -> Pump {
    let (chunks, receiver) = std::sync::mpsc::sync_channel::<Vec<u8>>(QUEUE_DEPTH);
    thread::spawn(move || relay(reader, chunks));
    let (done, done_rx) = std::sync::mpsc::channel::<()>();
    let handle = thread::spawn(move || {
        pump(receiver, frames, session);
        drop(done);
    });
    Pump { handle, done: done_rx }
}

/// Blocking reads only; a full queue stops reading, which is the back-pressure
/// the pty needs when output outruns the sockets.
fn relay(mut reader: Box<dyn Read + Send>, chunks: SyncSender<Vec<u8>>) {
    let mut buffer = vec![0_u8; READ_CHUNK];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                if chunks.send(buffer[..count].to_vec()).is_err() {
                    break;
                }
            }
        }
    }
}

fn pump(receiver: Receiver<Vec<u8>>, frames: Frames, session: Arc<Session>) {
    let mut pending = Vec::with_capacity(COALESCE_BYTES);
    let mut tail = Vec::with_capacity(4);
    let mut throttle = Throttle::new();
    while let Ok(first) = receiver.recv() {
        pending.extend_from_slice(&first);
        // Give the shell a moment to finish the burst before spending a frame on it.
        let deadline = Instant::now() + COALESCE_WINDOW;
        while pending.len() < COALESCE_BYTES {
            let wait = deadline.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                break;
            }
            match receiver.recv_timeout(wait) {
                Ok(chunk) => pending.extend_from_slice(&chunk),
                Err(_) => break,
            }
        }
        if session.closing.load(Ordering::Acquire) {
            break;
        }
        throttle.wait(pending.len());
        let data = decode_utf8_chunk(&mut tail, &pending);
        pending.clear();
        if !data.is_empty() {
            let seq = session.ring.lock().unwrap_or_else(|error| error.into_inner()).push(&data);
            frames.send("terminal.output", json!({"id": session.id, "seq": seq, "data": data}));
        }
    }
    if !tail.is_empty() && !session.closing.load(Ordering::Acquire) {
        let seq = session.ring.lock().unwrap_or_else(|error| error.into_inner()).push("\u{fffd}");
        frames.send("terminal.output", json!({"id": session.id, "seq": seq, "data": "\u{fffd}"}));
    }
    let exit_code = {
        let mut child = session.child.lock().unwrap_or_else(|error| error.into_inner());
        reap(&mut child)
    };
    *session.exit_code.lock().unwrap_or_else(|error| error.into_inner()) = exit_code;
    session.ended.store(true, Ordering::Release);
    // A close removes the terminal and has already said so; do not talk over it.
    if !session.closing.load(Ordering::Acquire) {
        frames.send("terminal.exit", json!({"id": session.id, "exitCode": exit_code}));
        frames.send("terminal.changed", json!({"id": session.id, "status": "exited"}));
    }
}

/// Decode what arrived, keeping an incomplete trailing sequence for the next read.
fn decode_utf8_chunk(pending: &mut Vec<u8>, incoming: &[u8]) -> String {
    pending.extend_from_slice(incoming);
    let mut output = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                output.push_str(valid);
                pending.clear();
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if let Ok(text) = std::str::from_utf8(&pending[..valid]) {
                    output.push_str(text);
                }
                match error.error_len() {
                    Some(length) => {
                        output.push('\u{fffd}');
                        pending.drain(..valid + length);
                    }
                    None => {
                        pending.drain(..valid);
                        break;
                    }
                }
            }
        }
    }
    output
}

struct Throttle {
    window: Instant,
    bytes: usize,
}

impl Throttle {
    fn new() -> Self {
        Self { window: Instant::now(), bytes: 0 }
    }

    /// Holds the pipe back rather than flood every attached viewer with a log.
    fn wait(&mut self, count: usize) {
        loop {
            if self.window.elapsed() >= Duration::from_secs(1) {
                self.window = Instant::now();
                self.bytes = 0;
            }
            if self.bytes.saturating_add(count) <= MAX_BYTES_PER_SECOND {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.bytes = self.bytes.saturating_add(count);
    }
}

/// Wait briefly for a shell that is leaving on its own, then take the tree down.
fn reap(child: &mut Box<dyn Child + Send + Sync>) -> Option<u32> {
    let deadline = Instant::now() + EXIT_WAIT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.exit_code()),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Ok(None) | Err(_) => {
                // Kill fails on a shell that just exited; the wait below decides.
                let _ = child.kill();
                return child.wait().ok().map(|status| status.exit_code());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_input_is_cut_at_a_character_boundary() {
        // 65,535 "a"s plus one two-unit character: the pair is kept whole or not at all.
        let text = format!("{}\u{1F600}", "a".repeat(MAX_WRITE_UNITS - 1));
        let cut = truncate_utf16(&text, MAX_WRITE_UNITS);
        assert_eq!(cut.encode_utf16().count(), MAX_WRITE_UNITS - 1);
        assert!(text.starts_with(cut));
    }

    /// A program that never reads, such as `sleep`: the pseudo-terminal's buffer fills
    /// and the write blocks. It used to block the request, and every later one.
    #[test]
    fn a_program_that_is_not_reading_holds_up_no_request() {
        struct Stuck(Receiver<()>);
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> { let _ = self.0.recv(); Err(std::io::Error::other("closed")) }
            fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
        }
        let (release, stuck) = sync_channel(1);
        let input = spawn_writer(Box::new(Stuck(stuck)));
        let started = Instant::now();
        let sent = (0..MAX_WAITING_WRITES + 2).filter(|_| input.try_send(b"x".to_vec()).is_ok()).count();
        assert!((MAX_WAITING_WRITES..=MAX_WAITING_WRITES + 1).contains(&sent) && started.elapsed() < Duration::from_secs(1));
        drop(release);
        let ended = Instant::now();
        while !matches!(input.try_send(Vec::new()), Err(TrySendError::Disconnected(_))) {
            assert!(ended.elapsed() < Duration::from_secs(5), "the thread ends with its terminal");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn terminal_input_under_the_cap_is_untouched() {
        let text = "echo hello";
        assert_eq!(truncate_utf16(text, MAX_WRITE_UNITS), text);
    }

    #[test]
    fn terminal_ring_keeps_the_newest_bytes_and_drops_the_oldest() {
        let mut ring = Ring::new();
        assert_eq!(ring.push("ab"), 1);
        assert_eq!(ring.push(&"c".repeat(RING_BYTES)), 2);
        assert_eq!(ring.push("de"), 3);
        let text = ring.text();
        assert_eq!(text.len(), RING_BYTES);
        assert!(text.ends_with("de"));
        assert!(!text.contains("ab"), "the oldest bytes were dropped");
        assert!(!text.starts_with('a'));
    }

    #[test]
    fn terminal_frame_carries_the_live_marker_and_keeps_the_envelope_shape() {
        let frame = TerminalFrame::new("terminal.output", json!({"id": "term-1", "seq": 7, "data": "hi"}), 42);
        let value = serde_json::to_value(&frame).unwrap();
        assert_eq!(value["v"], 1);
        assert_eq!(value["live"], true);
        assert_eq!(value["eventId"], "tl_term-1_7");
        assert_eq!(value["sequence"], 42);
        assert_eq!(value["type"], "terminal.output");
        assert_eq!(value["payload"]["data"], "hi");
    }

    #[test]
    fn terminal_sizes_are_validated_at_the_edge() {
        assert!(size_param(Some(&json!(0)), 80, MAX_COLS, "cols").is_err());
        assert!(size_param(Some(&json!(MAX_COLS as u64 + 1)), 80, MAX_COLS, "cols").is_err());
        assert!(size_param(Some(&json!("80")), 80, MAX_COLS, "cols").is_err());
        assert_eq!(size_param(Some(&json!(120)), 80, MAX_COLS, "cols").unwrap(), 120);
        assert_eq!(size_param(None, 24, MAX_ROWS, "rows").unwrap(), 24);
    }
}
