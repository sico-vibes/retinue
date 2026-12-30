//! Dictation command surface.
//!
//! Owns the audio capture thread and a decode worker. The worker can be warmed
//! ahead of time (`dictation_warm`), is reused across sessions for the same
//! model whichever window starts them, and tears itself down after an idle
//! period. A session opens the microphone before the model finishes loading,
//! so audio queues instead of being lost. The pure lifecycle lives in
//! `retinue_speech`; this module is the native shell.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use retinue_speech::capture::{start_capture, AudioFrame};
use retinue_speech::cloud::{
    auth_status, resolve_engine, warm, AudioBuffer, AuthState, CloudCooldown, CloudError,
    CloudTranscriber, EnginePreference, ResolvedEngine, WarmReport, BOTH_ENGINES_UNAVAILABLE,
    CLOUD_SAMPLE_RATE, MAX_BUFFER_SAMPLES,
};
use retinue_speech::{
    catalog, downmix_to_mono, get_catalog_model, model_manager, resample_to_rate, rms_level,
    DictationLifecycle, DictationOwner, EngineEvent, SpeechEngine, SpeechModelManifest,
};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

/// How long a warm worker waits for the next session before releasing the model.
const IDLE_WORKER_TEARDOWN: Duration = Duration::from_secs(600);
/// How long the bubble lingers after a session ends so the finish cue is visible.
const BUBBLE_LINGER: Duration = Duration::from_millis(2400);
/// Throttle for microphone level events (~16 Hz).
const LEVEL_INTERVAL: Duration = Duration::from_millis(60);

/// Incremented when a new session claims the bubble; a pending hide is skipped
/// if the generation moved on (a new dictation started during the linger).
static BUBBLE_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub struct SpeechState {
    lifecycle: Arc<Mutex<DictationLifecycle>>,
    worker: Mutex<Option<WorkerHandle>>,
    cloud_cooldown: Arc<Mutex<CloudCooldown>>,
}

struct WorkerHandle {
    commands: Sender<WorkerCommand>,
    join: Option<JoinHandle<()>>,
    model_id: String,
}

enum WorkerCommand {
    Start(SessionPlan),
    Stop,
    Cancel,
    Teardown,
    Frame(AudioFrame),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionEnd {
    /// Normal stop (or channel closed): finish/transcribe buffered audio.
    Transcribe,
    /// Explicit cancel: discard buffered audio without transcribing or uploading.
    Cancel,
    /// Frame handler aborted the session (for example, cloud buffer cap hit).
    Aborted,
    /// Worker teardown: stop without transcribing and exit the worker thread.
    Teardown,
}

/// One dictation session's resolved engine decision, handed to the worker.
#[derive(Clone, Copy)]
struct SessionPlan {
    owner: DictationOwner,
    engine: ResolvedEngine,
    has_local_fallback: bool,
    /// Why a healthy cloud engine was skipped, if it was (e.g. `cloud_cooldown`).
    reason: Option<&'static str>,
}

fn parse_owner(owner: Option<String>) -> Result<DictationOwner, String> {
    match owner.as_deref() {
        None => Ok(DictationOwner::Desktop),
        Some(value) => DictationOwner::parse(value).map_err(|error| error.to_string()),
    }
}

fn has_non_ascii(value: &str) -> bool {
    !value.is_ascii()
}

/// sherpa-onnx cannot load models from non-ASCII Windows paths. Fall back to an
/// ASCII shared location, mirroring Orca's cache-path workaround. On Linux the
/// data folder is already a plain path under `$HOME`, and the shared location
/// (`ProgramData`) does not exist, so the base folder is the answer.
fn resolve_cache_root(app: &AppHandle) -> PathBuf {
    let base = app
        .path()
        .app_local_data_dir()
        .map(|directory| directory.join("speech-models"))
        .unwrap_or_else(|_| PathBuf::from("speech-models"));
    if !has_non_ascii(&base.to_string_lossy()) {
        return base;
    }
    #[cfg(windows)]
    {
        let digest = model_manager::sha256_bytes(base.to_string_lossy().as_bytes());
        let short = &digest[..16];
        std::env::var("ProgramData")
            .or_else(|_| std::env::var("PROGRAMDATA"))
            .ok()
            .map(|root| {
                PathBuf::from(root)
                    .join("Retinue")
                    .join("speech-models")
                    .join(short)
            })
            .filter(|candidate| !has_non_ascii(&candidate.to_string_lossy()))
            .unwrap_or(base)
    }
    #[cfg(not(windows))]
    {
        base
    }
}

fn emit(app: &AppHandle, owner: DictationOwner, kind: &str, text: Option<&str>) {
    let payload = json!({ "type": kind, "owner": owner.as_str(), "text": text });
    let _ = app.emit("retinue-dictation", payload);
}

fn emit_error(app: &AppHandle, owner: DictationOwner, text: &str, code: Option<&str>) {
    let payload = json!({ "type": "error", "owner": owner.as_str(), "text": text, "code": code });
    let _ = app.emit("retinue-dictation", payload);
}

/// Status-only engine announcement for the UI indicator. Never carries content.
fn emit_engine_choice(
    app: &AppHandle,
    owner: DictationOwner,
    engine: ResolvedEngine,
    fallback: bool,
    reason: Option<&str>,
) {
    let _ = app.emit(
        "retinue-dictation-engine",
        json!({ "owner": owner.as_str(), "engine": engine.as_str(), "fallback": fallback, "reason": reason }),
    );
}

/// The calm message for a cloud failure: names the reason class, never the body.
fn cloud_failure_message(error: &CloudError, has_local_fallback: bool) -> String {
    if has_local_fallback {
        format!(
            "ChatGPT transcription failed ({}), and the on-device model could not run.",
            error.reason()
        )
    } else {
        error.user_message()
    }
}

/// The event decisions for the cloud-failure path, kept pure so points 2 and 3
/// are testable without a Tauri `AppHandle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CloudFailureEvents {
    /// Announce that ChatGPT failed and the on-device engine took over.
    announce_fallback: bool,
    /// The machine reason that rides the fallback announcement, if any.
    reason: Option<&'static str>,
    /// Emit the calm error for an unrecovered failure.
    emit_error: bool,
    /// The machine code for that unrecovered failure: both engines unavailable.
    error_code: Option<&'static str>,
    /// Emit `stopped` so the UI finishes normally.
    emit_stopped: bool,
}

/// Decide the cloud-failure events. `has_local_fallback` is whether a local model
/// could take over; `recovered` is whether it actually produced output. A
/// fallback is announced only when it truly ran; an unrecovered failure emits
/// the error and no `stopped`, so the UI never turns the error into "Nothing
/// heard". An unrecovered failure carries one clear code, `both_engines_unavailable`.
fn cloud_failure_events(
    error: &CloudError,
    has_local_fallback: bool,
    recovered: bool,
) -> CloudFailureEvents {
    let used_fallback = has_local_fallback && recovered;
    CloudFailureEvents {
        announce_fallback: used_fallback,
        reason: used_fallback.then(|| error.code()),
        emit_error: !used_fallback,
        error_code: (!used_fallback).then_some(BOTH_ENGINES_UNAVAILABLE),
        emit_stopped: used_fallback,
    }
}

fn emit_engine_event(app: &AppHandle, owner: DictationOwner, event: EngineEvent) {
    match event {
        EngineEvent::Partial(text) => emit(app, owner, "partial", Some(&text)),
        EngineEvent::Final(text) => emit(app, owner, "final", Some(&text)),
    }
}

fn companion_visible(app: &AppHandle) -> bool {
    app.get_webview_window("companion")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false)
}

fn show_dictation_bubble(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("dictation") {
        let _ = window.show();
    }
}

fn hide_dictation_bubble_after(app: &AppHandle, delay: Duration) {
    let app = app.clone();
    let generation = BUBBLE_GENERATION.load(Ordering::SeqCst);
    thread::spawn(move || {
        thread::sleep(delay);
        if BUBBLE_GENERATION.load(Ordering::SeqCst) == generation {
            if let Some(window) = app.get_webview_window("dictation") {
                let _ = window.hide();
            }
        }
    });
}

fn worker_is_alive(handle: &WorkerHandle) -> bool {
    handle
        .join
        .as_ref()
        .map(|join| !join.is_finished())
        .unwrap_or(false)
}

/// Drop a worker whose thread has already exited (e.g. after idle teardown).
fn reap_finished(state: &SpeechState) {
    let mut guard = match state.worker.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let finished = guard.as_ref().map(|handle| !worker_is_alive(handle)).unwrap_or(false);
    if finished {
        if let Some(mut handle) = guard.take() {
            if let Some(join) = handle.join.take() {
                let _ = join.join();
            }
        }
    }
}

/// Signals the worker to exit and reaps its thread on the blocking pool so
/// `join()` never freezes the UI thread while an ONNX decode or a 65 s cloud
/// upload finishes.
fn teardown_worker(state: &SpeechState) {
    let handle = state.worker.lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut worker) = handle {
        let _ = worker.commands.send(WorkerCommand::Teardown);
        if let Some(join) = worker.join.take() {
            drop(tauri::async_runtime::spawn_blocking(move || {
                let _ = join.join();
            }));
        }
    }
}

fn complete_or_cancel_start(
    lifecycle: &Arc<Mutex<DictationLifecycle>>,
    owner: DictationOwner,
    started: Result<(), String>,
) -> Result<(), String> {
    if let Ok(mut guard) = lifecycle.lock() {
        match &started {
            Ok(()) => {
                let _ = guard.mark_active(owner);
            }
            Err(_) => {
                guard.cancel_start(owner);
            }
        }
    }
    started
}

/// Whether the cloud engine is still cooling down after a persistent failure.
fn cloud_paused(state: &SpeechState) -> bool {
    state
        .cloud_cooldown
        .lock()
        .map(|cooldown| cooldown.active(Instant::now()))
        .unwrap_or(false)
}

#[tauri::command]
pub fn speech_models() -> Result<Value, String> {
    serde_json::to_value(catalog()).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn speech_model_status(app: AppHandle, model_id: String) -> Result<Value, String> {
    let manifest = get_catalog_model(&model_id)
        .ok_or_else(|| "unknown speech model".to_string())?
        .clone();
    let root = resolve_cache_root(&app);
    let directory = model_manager::model_directory(&root, &model_id);
    let ready = model_manager::model_is_ready(&directory, &manifest);
    Ok(json!({
        "modelId": model_id,
        "ready": ready,
        "sizeBytes": manifest.size_bytes,
    }))
}

/// Status-only view of the Codex login used for cloud dictation. No secrets.
#[tauri::command]
pub fn speech_cloud_status() -> Result<Value, String> {
    let status = auth_status();
    Ok(json!({
        "authState": status.state,
        "authMode": status.mode,
        "expiresAt": status.expires_at,
    }))
}

/// Live progress of one speech-model download (29 December 2026): the same
/// fields the coding-agent install events carry, so a window can tell a working
/// download from a stalled one without guessing.
struct SpeechDownloadProgress {
    started_at: chrono::DateTime<chrono::Utc>,
    last_activity_at: chrono::DateTime<chrono::Utc>,
    last_activity: Instant,
    percent: Option<f64>,
    rate: VecDeque<(Instant, u64)>,
    last_emit: Option<Instant>,
    completed: u64,
    total: u64,
    stalled: bool,
}

impl SpeechDownloadProgress {
    fn payload(&self, model_id: &str) -> Value {
        let now = Instant::now();
        let bytes_per_second = {
            let mut samples = self.rate.iter().copied().filter(|(at, _)| now.saturating_duration_since(*at) <= Duration::from_secs(5));
            match samples.next() {
                Some(first) => {
                    let last = samples.next_back().unwrap_or(first);
                    let seconds = last.0.saturating_duration_since(first.0).as_secs_f64();
                    if seconds >= 0.05 {
                        Some(((last.1.saturating_sub(first.1) as f64 / seconds) * 100.0).round() / 100.0)
                    } else if self.completed > 0 { Some(0.0) } else { None }
                }
                None => None,
            }
        };
        json!({
            "modelId": model_id,
            "completed": self.completed,
            "total": self.total,
            "startedAt": self.started_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "phaseStartedAt": self.started_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "lastActivityAt": self.last_activity_at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            "percent": self.percent,
            "bytesPerSecond": bytes_per_second,
            "stalled": self.stalled,
            "log": Vec::<String>::new(),
        })
    }
}

#[tauri::command]
pub async fn speech_model_download(app: AppHandle, model_id: String) -> Result<Value, String> {
    let manifest = get_catalog_model(&model_id)
        .ok_or_else(|| "unknown speech model".to_string())?
        .clone();
    let root = resolve_cache_root(&app);
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        // The longest silence, not the length of the download.
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|error| error.to_string())?;
    let now_at = chrono::Utc::now();
    let progress = Arc::new(Mutex::new(SpeechDownloadProgress {
        started_at: now_at,
        last_activity_at: now_at,
        last_activity: Instant::now(),
        percent: None,
        rate: VecDeque::new(),
        last_emit: None,
        completed: 0,
        total: manifest.size_bytes,
        stalled: false,
    }));
    let emit_app = app.clone();
    let emit_id = manifest.id.clone();
    let reader_progress = progress.clone();
    let done = Arc::new(AtomicBool::new(false));
    let monitor = {
        let app = app.clone();
        let id = manifest.id.clone();
        let progress = progress.clone();
        let done = done.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(1000));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if done.load(Ordering::SeqCst) { break; }
                let stalled = {
                    let Ok(mut state) = progress.lock() else { break };
                    let stalled = state.last_activity.elapsed() >= Duration::from_secs(45);
                    if stalled && !state.stalled {
                        state.stalled = true;
                        Some(state.payload(&id))
                    } else { None }
                };
                if let Some(payload) = stalled {
                    let _ = app.emit("retinue-speech-download", payload);
                }
            }
        })
    };
    let directory = model_manager::ensure_model(&client, &root, &manifest, move |completed, total| {
        let payload = {
            let Ok(mut state) = reader_progress.lock() else { return };
            let now = Instant::now();
            if state.rate.is_empty() {
                let before = state.completed;
                state.rate.push_back((now, before));
            }
            state.completed = completed;
            state.total = total;
            state.percent = (total > 0).then(|| ((completed as f64 / total as f64) * 10000.0).round() / 100.0);
            state.rate.push_back((now, completed));
            while state.rate.len() > 2 && now.saturating_duration_since(state.rate[1].0) > Duration::from_secs(5) { state.rate.pop_front(); }
            state.last_activity = now;
            state.last_activity_at = chrono::Utc::now();
            state.stalled = false;
            let due = state.last_emit.is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_millis(250))
                || completed == 0 || (total > 0 && completed >= total);
            if !due { return; }
            state.last_emit = Some(now);
            state.payload(&emit_id)
        };
        let _ = emit_app.emit("retinue-speech-download", payload);
    })
    .await;
    done.store(true, Ordering::SeqCst);
    monitor.abort();
    let directory = directory.map_err(|error| error.to_string())?;
    Ok(json!({ "modelId": model_id, "directory": directory.to_string_lossy() }))
}

#[tauri::command(async)]
pub fn dictation_start(
    app: AppHandle,
    state: State<'_, SpeechState>,
    model_id: String,
    owner: Option<String>,
    engine: Option<String>,
    cloud_consent: Option<bool>,
) -> Result<(), String> {
    let owner = parse_owner(owner)?;
    let preference = EnginePreference::parse(engine.as_deref().unwrap_or("local"));
    let consent = cloud_consent.unwrap_or(false);
    let manifest = get_catalog_model(&model_id).cloned();
    if manifest.is_none() && preference == EnginePreference::Local {
        return Err("unknown speech model".to_string());
    }
    let root = resolve_cache_root(&app);
    let directory = manifest
        .as_ref()
        .map(|_| model_manager::model_directory(&root, &model_id));
    let local_ready = match (manifest.as_ref(), directory.as_ref()) {
        (Some(manifest), Some(directory)) => model_manager::model_is_ready(directory, manifest),
        _ => false,
    };
    let resolved = resolve_engine(preference, consent, &auth_status(), local_ready, cloud_paused(&state));
    if let Some(code) = resolved.unavailable {
        return Err(if preference == EnginePreference::Local {
            "speech_model_not_ready".to_string()
        } else {
            code.to_string()
        });
    }
    let plan = SessionPlan {
        owner,
        engine: resolved.primary,
        has_local_fallback: resolved.fallback.is_some(),
        reason: resolved.reason,
    };

    {
        let mut lifecycle = state
            .lifecycle
            .lock()
            .map_err(|_| "speech state is unavailable".to_string())?;
        lifecycle
            .begin_start(owner, &model_id)
            .map_err(|error| error.to_string())?;
    }

    reap_finished(&state);

    // Reuse a warm worker for the same model, whoever used it last.
    let reusable = {
        let guard = match state.worker.lock() {
            Ok(guard) => guard,
            Err(_) => {
                return complete_or_cancel_start(
                    &state.lifecycle,
                    owner,
                    Err("speech state is unavailable".to_string()),
                );
            }
        };
        guard.as_ref().and_then(|handle| {
            (handle.model_id == model_id && worker_is_alive(handle)).then(|| handle.commands.clone())
        })
    };
    if let Some(commands) = reusable {
        if commands.send(WorkerCommand::Start(plan)).is_ok() {
            return complete_or_cancel_start(&state.lifecycle, owner, Ok(()));
        }
    }

    teardown_worker(&state);
    let started = spawn_worker(&app, &state, manifest, directory, model_id, Some(plan));
    complete_or_cancel_start(&state.lifecycle, owner, started)
}

/// Loads the model in the background so the first dictation starts at once.
/// Does nothing while a session runs, when the model is not downloaded, or
/// when a worker for the same model is already warm.
#[tauri::command(async)]
pub fn dictation_warm(app: AppHandle, state: State<'_, SpeechState>, model_id: String) -> Result<bool, String> {
    let Some(manifest) = get_catalog_model(&model_id).cloned() else { return Ok(false) };
    let root = resolve_cache_root(&app);
    let directory = model_manager::model_directory(&root, &model_id);
    if !model_manager::model_is_ready(&directory, &manifest) {
        return Ok(false);
    }
    if state.lifecycle.lock().map(|lifecycle| lifecycle.phase_name() != "idle").unwrap_or(true) {
        return Ok(false);
    }
    reap_finished(&state);
    let warm = state
        .worker
        .lock()
        .map(|guard| guard.as_ref().is_some_and(|handle| handle.model_id == model_id && worker_is_alive(handle)))
        .unwrap_or(false);
    if warm {
        return Ok(true);
    }
    teardown_worker(&state);
    spawn_worker(&app, &state, Some(manifest), Some(directory), model_id, None)?;
    Ok(true)
}

/// Frees the model, for example when dictation is turned off.
#[tauri::command(async)]
pub fn dictation_release(state: State<'_, SpeechState>) -> Result<(), String> {
    if state.lifecycle.lock().map(|lifecycle| lifecycle.phase_name() != "idle").unwrap_or(false) {
        return Ok(());
    }
    teardown_worker(&state);
    Ok(())
}

fn spawn_worker(
    app: &AppHandle,
    state: &SpeechState,
    manifest: Option<SpeechModelManifest>,
    directory: Option<PathBuf>,
    model_id: String,
    start: Option<SessionPlan>,
) -> Result<(), String> {
    let (commands, receiver) = std::sync::mpsc::channel::<WorkerCommand>();
    let capture_commands = commands.clone();
    let worker_app = app.clone();
    let lifecycle = Arc::clone(&state.lifecycle);
    let cooldown = Arc::clone(&state.cloud_cooldown);
    let join = thread::Builder::new()
        .name("retinue-speech".into())
        .spawn(move || {
            run_worker(worker_app, manifest, directory, lifecycle, cooldown, receiver, capture_commands, start);
        })
        .map_err(|error| format!("Could not start the dictation worker: {error}"))?;
    match state.worker.lock() {
        Ok(mut slot) => {
            *slot = Some(WorkerHandle {
                commands,
                join: Some(join),
                model_id,
            });
            Ok(())
        }
        Err(_) => {
            let _ = commands.send(WorkerCommand::Teardown);
            drop(tauri::async_runtime::spawn_blocking(move || {
                let _ = join.join();
            }));
            Err("speech state is unavailable".to_string())
        }
    }
}

/// Ends a session that could not run and tells the window why.
fn fail_session(app: &AppHandle, lifecycle: &Arc<Mutex<DictationLifecycle>>, owner: DictationOwner, message: &str) {
    emit(app, owner, "error", Some(message));
    if let Ok(mut lifecycle) = lifecycle.lock() {
        let _ = lifecycle.begin_stop(owner);
    }
    hide_dictation_bubble_after(app, BUBBLE_LINGER);
}

/// Load the on-device engine for the worker's model, if one is available.
fn load_local_engine(
    manifest: &Option<SpeechModelManifest>,
    directory: &Option<PathBuf>,
) -> Result<SpeechEngine, String> {
    match (manifest.as_ref(), directory.as_ref()) {
        (Some(manifest), Some(directory)) => {
            SpeechEngine::load(manifest, directory).map_err(|error| error.to_string())
        }
        _ => Err("speech_model_not_ready".to_string()),
    }
}

/// Transcribe 16 kHz mono samples through ChatGPT, blocking this worker thread.
/// One long-lived runtime serves every cloud dictation, so the shared client's
/// keep-alive connections survive between them.
static CLOUD_RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn cloud_runtime() -> Result<&'static tokio::runtime::Runtime, CloudError> {
    if let Some(runtime) = CLOUD_RT.get() {
        return Ok(runtime);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|_| CloudError::Unavailable)?;
    Ok(CLOUD_RT.get_or_init(|| runtime))
}

fn transcribe_cloud(samples: &[f32]) -> Result<String, CloudError> {
    let transcriber = CloudTranscriber::new();
    let runtime = cloud_runtime()?;
    runtime.block_on(transcriber.transcribe_samples(samples, None))
}

/// The status-only warm-up result the UI reads: no token, no email. `signedIn`
/// is true only when the Codex login is usable (ready or an API key).
fn cloud_warm_payload(report: &WarmReport) -> Value {
    json!({
        "clientReady": report.client_ready,
        "signedIn": matches!(report.auth.state, AuthState::Ready | AuthState::ApiKey),
        "dnsOk": report.dns_ok,
    })
}

/// Warm the cloud dictation path at boot: build the shared client, read the
/// Codex login state and resolve DNS, all without sending any request to the
/// endpoint. Status only; the token, audio and transcript are never returned.
#[tauri::command]
pub async fn dictation_cloud_warm() -> Result<Value, String> {
    let runtime = cloud_runtime().map_err(|error| error.to_string())?;
    let report = runtime
        .spawn(warm())
        .await
        .map_err(|error| error.to_string())?;
    Ok(cloud_warm_payload(&report))
}

fn engine_event_has_text(event: &EngineEvent) -> bool {
    match event {
        EngineEvent::Partial(text) | EngineEvent::Final(text) => !text.trim().is_empty(),
    }
}

/// Forwards decoded local events and returns true only when at least one event
/// carried non-empty transcript text.
fn emit_local_events(
    events: impl IntoIterator<Item = EngineEvent>,
    mut on_event: impl FnMut(EngineEvent),
) -> bool {
    let mut emitted = false;
    for event in events {
        if engine_event_has_text(&event) {
            emitted = true;
        }
        on_event(event);
    }
    emitted
}

/// Feed the buffered samples through the local engine after a cloud failure.
/// Returns true only when the local engine actually emitted transcript text.
fn fallback_to_local(
    app: &AppHandle,
    owner: DictationOwner,
    engine: &mut Option<SpeechEngine>,
    manifest: &Option<SpeechModelManifest>,
    directory: &Option<PathBuf>,
    samples: &[f32],
) -> bool {
    if engine.is_none() {
        match load_local_engine(manifest, directory) {
            Ok(loaded) => *engine = Some(loaded),
            Err(_) => return false,
        }
    }
    let Some(local) = engine.as_mut() else {
        return false;
    };
    let resampled = resample_to_rate(samples, CLOUD_SAMPLE_RATE, local.sample_rate());
    let accepted = emit_local_events(local.accept(&resampled), |event| {
        emit_engine_event(app, owner, event);
    });
    let finished = emit_local_events(local.finish(), |event| {
        emit_engine_event(app, owner, event);
    });
    local.reset();
    accepted || finished
}

/// Drains `receiver` for one active dictation session until it stops, cancels,
/// aborts on frame overflow, or tears down.
fn receive_session_commands(
    receiver: &Receiver<WorkerCommand>,
    mut on_frame: impl FnMut(AudioFrame) -> bool,
) -> SessionEnd {
    loop {
        match receiver.recv() {
            Ok(WorkerCommand::Frame(frame)) => {
                if !on_frame(frame) {
                    return SessionEnd::Aborted;
                }
            }
            Ok(WorkerCommand::Stop) | Err(_) => return SessionEnd::Transcribe,
            Ok(WorkerCommand::Cancel) => return SessionEnd::Cancel,
            Ok(WorkerCommand::Teardown) => return SessionEnd::Teardown,
            Ok(WorkerCommand::Start(_)) => {}
        }
    }
}

/// The dictation worker's whole state is its arguments: the window, the model,
/// its folder, the two shared guards, both channels and the first command.
#[allow(clippy::too_many_arguments)]
fn run_worker(
    app: AppHandle,
    manifest: Option<SpeechModelManifest>,
    directory: Option<PathBuf>,
    lifecycle: Arc<Mutex<DictationLifecycle>>,
    cooldown: Arc<Mutex<CloudCooldown>>,
    receiver: Receiver<WorkerCommand>,
    capture_commands: Sender<WorkerCommand>,
    start: Option<SessionPlan>,
) {
    let mut engine: Option<SpeechEngine> = None;
    if start.is_none() {
        // Warm-up: load now. A failure is reported by the next real start.
        engine = load_local_engine(&manifest, &directory).ok();
    }
    let mut pending = start;
    let mut last_level = Instant::now();
    loop {
        let plan = match pending.take() {
            Some(plan) => plan,
            // Idle: wait for a session, dropping stray frames, then release the model.
            None => match receiver.recv_timeout(IDLE_WORKER_TEARDOWN) {
                Ok(WorkerCommand::Start(plan)) => plan,
                Ok(WorkerCommand::Teardown) | Err(_) => break,
                Ok(_) => continue,
            },
        };
        let owner = plan.owner;

        // Open the microphone before the model is ready: audio queues in the
        // channel while it loads, so the first words are never lost.
        let commands = capture_commands.clone();
        let capture = match start_capture(move |frame| {
            let _ = commands.send(WorkerCommand::Frame(frame));
        }) {
            Ok(capture) => capture,
            Err(error) => {
                fail_session(&app, &lifecycle, owner, &error.to_string());
                continue;
            }
        };
        let surface = if companion_visible(&app) { "companion" } else { "bubble" };
        let _ = app.emit(
            "retinue-dictation-surface",
            json!({ "surface": surface, "owner": owner.as_str() }),
        );
        if surface == "bubble" {
            BUBBLE_GENERATION.fetch_add(1, Ordering::SeqCst);
            show_dictation_bubble(&app);
        }
        emit(&app, owner, "ready", None);
        emit_engine_choice(&app, owner, plan.engine, false, plan.reason);

        match plan.engine {
            ResolvedEngine::OnDevice => {
                if engine.is_none() {
                    emit(&app, owner, "loading", None);
                    match load_local_engine(&manifest, &directory) {
                        Ok(loaded) => {
                            engine = Some(loaded);
                            emit(&app, owner, "loaded", None);
                        }
                        Err(error) => {
                            capture.stop();
                            fail_session(&app, &lifecycle, owner, &error);
                            continue;
                        }
                    }
                }
                let Some(local) = engine.as_mut() else { continue };
                match receive_session_commands(&receiver, |frame| {
                    let mono = downmix_to_mono(&frame.samples, frame.channels as usize);
                    let resampled = resample_to_rate(&mono, frame.sample_rate, local.sample_rate());
                    if last_level.elapsed() >= LEVEL_INTERVAL {
                        last_level = Instant::now();
                        let _ = app.emit(
                            "retinue-dictation-level",
                            json!({ "level": rms_level(&resampled) }),
                        );
                    }
                    for event in local.accept(&resampled) {
                        emit_engine_event(&app, owner, event);
                    }
                    true
                }) {
                    SessionEnd::Transcribe => {
                        capture.stop();
                        for event in local.finish() {
                            emit_engine_event(&app, owner, event);
                        }
                        emit(&app, owner, "stopped", None);
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                        local.reset();
                    }
                    SessionEnd::Cancel => {
                        capture.stop();
                        local.reset();
                        emit(&app, owner, "stopped", None);
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                    }
                    SessionEnd::Teardown => {
                        capture.stop();
                        local.reset();
                        emit(&app, owner, "stopped", None);
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                        return;
                    }
                    SessionEnd::Aborted => {
                        capture.stop();
                        local.reset();
                    }
                }
            }
            ResolvedEngine::ChatGpt => {
                let mut buffer = AudioBuffer::new(MAX_BUFFER_SAMPLES);
                match receive_session_commands(&receiver, |frame| {
                    let mono = downmix_to_mono(&frame.samples, frame.channels as usize);
                    let resampled = resample_to_rate(&mono, frame.sample_rate, CLOUD_SAMPLE_RATE);
                    if last_level.elapsed() >= LEVEL_INTERVAL {
                        last_level = Instant::now();
                        let _ = app.emit(
                            "retinue-dictation-level",
                            json!({ "level": rms_level(&resampled) }),
                        );
                    }
                    buffer.push(&resampled).is_ok()
                }) {
                    SessionEnd::Aborted => {
                        capture.stop();
                        emit_error(
                            &app,
                            owner,
                            &CloudError::TooLarge.user_message(),
                            Some(CloudError::TooLarge.code()),
                        );
                        if let Ok(mut lifecycle) = lifecycle.lock() {
                            let _ = lifecycle.begin_stop(owner);
                        }
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                    }
                    SessionEnd::Transcribe => {
                        capture.stop();
                        emit(&app, owner, "processing", None);
                        let samples = buffer.samples().to_vec();
                        match transcribe_cloud(&samples) {
                            Ok(text) => {
                                if let Ok(mut cooldown) = cooldown.lock() {
                                    cooldown.clear();
                                }
                                if !text.is_empty() {
                                    emit(&app, owner, "final", Some(&text));
                                }
                                emit(&app, owner, "stopped", None);
                                hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                            }
                            Err(error) => {
                                if let Ok(mut cooldown) = cooldown.lock() {
                                    cooldown.record(Instant::now(), &error);
                                }
                                let recovered = plan.has_local_fallback
                                    && fallback_to_local(
                                        &app, owner, &mut engine, &manifest, &directory, &samples,
                                    );
                                let events = cloud_failure_events(
                                    &error,
                                    plan.has_local_fallback,
                                    recovered,
                                );
                                if events.announce_fallback {
                                    emit_engine_choice(
                                        &app,
                                        owner,
                                        ResolvedEngine::ChatGpt,
                                        true,
                                        events.reason,
                                    );
                                }
                                if events.emit_error {
                                    emit_error(
                                        &app,
                                        owner,
                                        &cloud_failure_message(&error, plan.has_local_fallback),
                                        events.error_code,
                                    );
                                    if let Ok(mut lifecycle) = lifecycle.lock() {
                                        let _ = lifecycle.begin_stop(owner);
                                    }
                                }
                                if events.emit_stopped {
                                    emit(&app, owner, "stopped", None);
                                }
                                hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                            }
                        }
                    }
                    SessionEnd::Cancel => {
                        capture.stop();
                        drop(buffer);
                        emit(&app, owner, "stopped", None);
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                    }
                    SessionEnd::Teardown => {
                        capture.stop();
                        drop(buffer);
                        emit(&app, owner, "stopped", None);
                        hide_dictation_bubble_after(&app, BUBBLE_LINGER);
                        return;
                    }
                }
            }
        }
    }
}

#[tauri::command]
pub fn dictation_stop(
    app: AppHandle,
    state: State<'_, SpeechState>,
    owner: Option<String>,
) -> Result<(), String> {
    let owner = parse_owner(owner)?;
    let was_active = state
        .lifecycle
        .lock()
        .map(|lifecycle| lifecycle.active_owner() == Some(owner))
        .unwrap_or(false);
    {
        let mut lifecycle = state
            .lifecycle
            .lock()
            .map_err(|_| "speech state is unavailable".to_string())?;
        lifecycle
            .begin_stop(owner)
            .map_err(|error| error.to_string())?;
    }
    if was_active {
        emit(&app, owner, "processing", None);
        if let Ok(guard) = state.worker.lock() {
            if let Some(handle) = guard.as_ref() {
                let _ = handle.commands.send(WorkerCommand::Stop);
            }
        }
    }
    Ok(())
}

fn cancel_active_session(state: &SpeechState, owner: DictationOwner) {
    let was_active = state
        .lifecycle
        .lock()
        .map(|lifecycle| lifecycle.active_owner() == Some(owner))
        .unwrap_or(false);
    if let Ok(mut lifecycle) = state.lifecycle.lock() {
        let _ = lifecycle.begin_stop(owner);
    }
    if was_active {
        if let Ok(guard) = state.worker.lock() {
            if let Some(handle) = guard.as_ref() {
                let _ = handle.commands.send(WorkerCommand::Cancel);
            }
        }
    }
}

#[tauri::command]
pub fn dictation_cancel(state: State<'_, SpeechState>, owner: Option<String>) -> Result<(), String> {
    let owner = parse_owner(owner)?;
    cancel_active_session(&state, owner);
    Ok(())
}

#[tauri::command]
pub fn dictation_state(state: State<'_, SpeechState>) -> Result<Value, String> {
    reap_finished(&state);
    let lifecycle = state
        .lifecycle
        .lock()
        .map_err(|_| "speech state is unavailable".to_string())?;
    let warm = state
        .worker
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|handle| (handle.model_id.clone(), worker_is_alive(handle))));
    Ok(json!({
        "phase": lifecycle.phase_name(),
        "owner": lifecycle.active_owner().map(DictationOwner::as_str),
        "modelId": lifecycle.active_model(),
        "warmModelId": warm.as_ref().map(|(id, _)| id.clone()),
        "warm": warm.map(|(_, alive)| alive).unwrap_or(false),
    }))
}

#[cfg(test)]
mod tests {
    use super::{cloud_failure_events, cloud_failure_message, cloud_warm_payload};
    use retinue_speech::cloud::{AuthState, AuthStatus, CloudError, WarmReport};

    #[test]
    fn cloud_warm_payload_is_status_only() {
        let missing = WarmReport {
            client_ready: true,
            auth: AuthStatus {
                state: AuthState::Missing,
                mode: None,
                expires_at: None,
            },
            dns_ok: false,
        };
        let payload = cloud_warm_payload(&missing);
        assert_eq!(payload["clientReady"], true);
        assert_eq!(payload["signedIn"], false, "no auth file is not signed in");
        assert_eq!(payload["dnsOk"], false);
        assert!(payload.get("token").is_none() && payload.get("email").is_none());

        let ready = WarmReport {
            client_ready: false,
            auth: AuthStatus {
                state: AuthState::Ready,
                mode: None,
                expires_at: None,
            },
            dns_ok: true,
        };
        assert_eq!(cloud_warm_payload(&ready)["signedIn"], true);
    }

    #[test]
    fn cloud_failure_events_announce_only_a_used_fallback() {
        let error = CloudError::RateLimited;

        // Fallback exists and ran: announce it, no error, finish normally.
        let recovered = cloud_failure_events(&error, true, true);
        assert!(recovered.announce_fallback);
        assert_eq!(recovered.reason, Some("rate_limited"));
        assert!(!recovered.emit_error);
        assert_eq!(recovered.error_code, None);
        assert!(recovered.emit_stopped);

        // Fallback exists but failed: no announcement, error, no stopped.
        let failed = cloud_failure_events(&error, true, false);
        assert!(!failed.announce_fallback);
        assert_eq!(failed.reason, None);
        assert!(failed.emit_error);
        assert_eq!(failed.error_code, Some("both_engines_unavailable"));
        assert!(!failed.emit_stopped);

        // No fallback at all: error, no stopped, one clear code.
        let absent = cloud_failure_events(&error, false, false);
        assert!(!absent.announce_fallback);
        assert!(absent.emit_error);
        assert_eq!(absent.error_code, Some("both_engines_unavailable"));
        assert!(!absent.emit_stopped);
    }

    #[test]
    fn cloud_failure_copy_names_the_reason_not_the_body() {
        assert_eq!(
            cloud_failure_message(&CloudError::RateLimited, false),
            "ChatGPT transcription is unavailable (rate limited) and no on-device model is installed."
        );
        let error = CloudError::Rejected(400);
        let message = cloud_failure_message(&error, true);
        assert!(message.contains("rejected"));
        assert!(!message.contains("http"));
    }

    #[test]
    fn challenged_message_does_not_say_verification_required() {
        let message = cloud_failure_message(&CloudError::Challenged, false);
        assert!(!message.contains("verification"));
        assert!(message.contains("OpenAI"));
    }

    #[test]
    fn cancel_command_discards_audio_without_transcribing() {
        let frame = super::AudioFrame {
            samples: vec![0.25; 160],
            sample_rate: 16_000,
            channels: 1,
        };
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(super::WorkerCommand::Frame(frame.clone())).unwrap();
        tx.send(super::WorkerCommand::Cancel).unwrap();
        let mut received_frames = 0usize;
        let end = super::receive_session_commands(&rx, |_| {
            received_frames += 1;
            true
        });
        assert_eq!(received_frames, 1);
        assert_eq!(end, super::SessionEnd::Cancel);

        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(super::WorkerCommand::Frame(frame)).unwrap();
        tx.send(super::WorkerCommand::Stop).unwrap();
        let end = super::receive_session_commands(&rx, |_| true);
        assert_eq!(end, super::SessionEnd::Transcribe);
    }

    #[test]
    fn cancel_active_session_sends_cancel_not_stop() {
        let state = super::SpeechState::default();
        let (tx, rx) = std::sync::mpsc::channel();
        *state.worker.lock().unwrap() = Some(super::WorkerHandle {
            commands: tx,
            join: None,
            model_id: "parakeet-tdt-0.6b-v3".into(),
        });
        {
            let mut lifecycle = state.lifecycle.lock().unwrap();
            lifecycle
                .begin_start(super::DictationOwner::Desktop, "parakeet-tdt-0.6b-v3")
                .unwrap();
            lifecycle
                .mark_active(super::DictationOwner::Desktop)
                .unwrap();
        }
        super::cancel_active_session(&state, super::DictationOwner::Desktop);
        assert!(matches!(rx.try_recv(), Ok(super::WorkerCommand::Cancel)));
        assert_eq!(state.lifecycle.lock().unwrap().phase_name(), "idle");
    }

    #[test]
    fn failed_spawn_cancels_starting_lifecycle() {
        let lifecycle = std::sync::Arc::new(std::sync::Mutex::new(super::DictationLifecycle::new()));
        lifecycle
            .lock()
            .unwrap()
            .begin_start(super::DictationOwner::Desktop, "m")
            .unwrap();
        assert_eq!(lifecycle.lock().unwrap().phase_name(), "starting");

        let outcome = super::complete_or_cancel_start(
            &lifecycle,
            super::DictationOwner::Desktop,
            Err("spawn failed".into()),
        );
        assert!(outcome.is_err());
        assert_eq!(lifecycle.lock().unwrap().phase_name(), "idle");
    }

    #[test]
    fn fallback_reports_false_when_no_transcript_text_was_emitted() {
        let mut seen = Vec::new();
        assert!(!super::emit_local_events(Vec::new(), |event| seen.push(event)));
        assert!(seen.is_empty());

        let blank = vec![
            super::EngineEvent::Partial("   ".into()),
            super::EngineEvent::Final("\n\t".into()),
        ];
        assert!(!super::emit_local_events(blank, |event| seen.push(event)));
        assert_eq!(seen.len(), 2);

        let real = vec![super::EngineEvent::Final("hello world".into())];
        assert!(super::emit_local_events(real, |event| seen.push(event)));
    }

    #[test]
    fn teardown_worker_does_not_block_caller_while_worker_finishes() {
        let state = super::SpeechState::default();
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (saw_teardown_tx, saw_teardown_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let join = std::thread::spawn(move || {
            let received = cmd_rx.recv().ok();
            let _ = saw_teardown_tx.send(matches!(received, Some(super::WorkerCommand::Teardown)));
            let _ = release_rx.recv();
            let _ = done_tx.send(());
        });
        *state.worker.lock().unwrap() = Some(super::WorkerHandle {
            commands: cmd_tx,
            join: Some(join),
            model_id: "m".into(),
        });

        // Returns before `release_tx` unblocks the worker thread.
        super::teardown_worker(&state);
        assert!(state.worker.lock().unwrap().is_none());
        assert!(
            saw_teardown_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
        );
        release_tx.send(()).unwrap();
        done_rx
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
    }
}
