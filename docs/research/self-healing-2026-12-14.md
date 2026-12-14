# Self-healing and recovery: what other agent desktops do, and what Retinue should adopt

Read-only research by Grey, 14 December 2026. Written at the owner's request:

> "when something breaks in Retinue, the app should recover and resume on its own wherever it safely can, and otherwise say clearly what happened and how to fix it, without restarting the app."

This follows [`deep-dive-2026-12-14/`](deep-dive-2026-12-14/README.md), [`ade-watch/2026-12-13.md`](ade-watch/2026-12-13.md) and [`t3code-watch/2026-12-13.md`](t3code-watch/2026-12-13.md). Those notes judged *features* (idle release, sub-agent caps, worktrees). This one asks a narrower question: **when a turn or a process breaks, what does each app do about it, and what does it tell the person.**

Evidence key:
- **[S]** source read this session, with `path:line`.
- **[R]** a prior Retinue research note or a shipped PR cited there.
- **[V]** Retinue source checked this session, with `path:line`.
- **Guess** — inference that was not proved.

Nothing here was reproduced at run time. Every "Retinue does X" is a reading of the code, not a test of behaviour.

## 0. Short answer

Retinue already has more recovery machinery than most of these apps: a daemon supervisor, a per-question silence watchdog, a liveness probe, a durable retry queue with backoff and jitter, an auto-resend that asks the provider's own record, a restart continuation flag, and a typed failure class for every turn error. What it lacks is not machinery but **three joins**:

1. **The failure card does not say what the app already did.** `turn.error` carries `failureClass`, `detail`, `recoveryHandled` and `delivery` (`crates/retinue-daemon/src/turn_events.rs:103`); the window renders only the sentence and two buttons (`apps/desktop/src/ui/App.tsx:3779`, `:4130-4138`).
2. **Recovery is opt-in and lazy.** The retry queue sits behind `experimental.autoRetry` (`retry.rs:262`), and a conversation left mid-turn when the daemon died only continues when the owner opens it (`crates/retinue-storage/src/lib.rs:7265`, `sessions.rs:707`).
3. **The one recovery path the owner is offered — "Ask the CEO to troubleshoot" — breaks in exactly the case it is for.** If the CEO runs on the provider that failed, it fails the same way (`troubleshoot.rs:146-159`).

The rest of this note is the evidence for those three, then a design.

---

## 1. How the others do it

Five peers were read at source: T3 Code, OpenBot (nightly-labs), OpenCode (desktop + server), Zed's agent panel (ACP), and Vibe Kanban. T3 and OpenBot are the closest in shape to Retinue: a local daemon, CLI provider processes, and many conversations.

### 1.1 The shared idea: a typed failure, plus a record of what was done about it

T3's turn model stores a failure as a first-class object, not a string:

```ts
// packages/contracts/src/orchestrationV2.ts:1912-1942
export const OrchestrationV2ProviderFailureClass = Schema.Literals([
  "usage_limit", "provider_error", "transport_error",
  "permission_error", "validation_error", "unknown",
]);
export const OrchestrationV2ProviderFailure = Schema.Struct({
  class, message, code, retryable, resetAt?, verificationUrl?,
});
```
**[S]**

`resetAt` exists only for `usage_limit`, and only when the class is right — a full context window is not a usage limit (the misclassification T3 fixed in #19848, **[R]**). `verificationUrl` is narrowed to one Google host by a regex (`:1927-1932`), so a provider cannot push an arbitrary link into the UI through an error. **[S]**

The retry is a *turn item*, so the transcript shows it:

- `makeProviderRetryTurnItem` titles it **"Provider retry"**, **"Provider recovered"**, **"Provider retry stopped"** (`packages/provider-core/src/server/failure.ts:445-454`). **[S]**
- `PROVIDER_RETRY_BUDGET_MS = 10 * 60 * 1000` bounds the whole retry window; Claude counts silence since the latest attempt instead, because "a hung request can take minutes per attempt" (`failure.ts:421-426`, `Adapters/ClaudeAdapterV2.ts:8038-8079`). **[S]**

Two things follow: the owner can see *that* a retry happened and *how it ended*, and every failure carries a machine-readable class the rest of the app can act on.

### 1.2 A provider process that crashes or hangs mid-turn

**T3 Code.** A dead CLI is a typed error carrying only the exit status and signal, never stderr text:

```ts
// failure.ts:205-214
case "AcpProcessExitedError":
case "CodexAppServerProcessExitedError": {
  const exit = `provider process exited${processExitStatus(cause)}`;   // " with code 1" / " after signal SIGKILL"
  const guidance = providerProcessExitGuidance(stderr);
```
`providerProcessExitGuidance` matches `EPERM` to a macOS privacy-permission sentence, and otherwise says "Check the server logs for the provider's output, then retry the turn." (`failure.ts:73-84`). **[S]** The output itself never enters the message.

**OpenBot.** Boot reconciles every delivery that never reached a terminal state, and it does not guess: it asks the provider's own history whether the turn's user message arrived, then marks the turn completed, failed, or interrupted (`src/backend/agent/boot-recovery.ts:250-354`). The reasoning is written into the code as a comment: the turn is `interrupted` with the reason "OpenBot restarted before this delivery reached a confirmed terminal state" (`:292-295`). **[S]** It then either requeues (a plan continuation, `:396-411`), leaves it for the person to retry when their own message was cut off before an answer (`:425-435`), or posts a restart line: `status.agent.restartContinues` / `status.agent.restartStopped` (`:225-248`). **[S]**

**Zed.** A dead ACP child is drained first, because descendants can keep the pipe open after the direct child exits, and then reported as `LoadError::Exited { status, stderr }` with the trailing stderr attached (`crates/agent_servers/src/acp.rs:94-111`). The enum has four arms and a `Display`: "Server exited with status {status}", "Failed to install: …", "Unsupported", other (`crates/acp_thread/src/acp_thread.rs:4128-4160`). **[S]** Zed also surfaces an agent's *own* retry: `ThreadEvent::Retry(status)` updates a retry status in the thread (`crates/agent/src/agent.rs:2920-2933`, `acp_thread.rs:6520`). **[S]**

**Vibe Kanban.** Process end is an enum (`Completed | Failed | Killed`) and failed/killed always finalise the workspace (`crates/services/src/services/container.rs:199-235`); shutdown kills everything it started (`:195`). The intentional-kill case is excluded from the completion notification so a Stop does not read as a failure (`:239-242`). **[S]**

**Retinue, for comparison:** the same class exists (`AdapterError::Process` → `"process_error"`, `provider_errors.rs:22-27`), and a turn whose channel simply ends is finalised as `provider_error` with "The agent stopped sending updates, so Retinue closed this turn." (`turn_events.rs:1141-1162`). **[V]** So the *detection* is there. What is missing is the continuation (section 1.5).

### 1.3 A lost connection: to the provider, and to their own backend

**OpenCode** has the most explicit network-recovery policy of the five:

```ts
// packages/core/src/model-retry.ts
const RETRY_AFTER_MAX = Duration.toMillis("15 minutes")           // :12  a hostile retry-after cannot stall a call
// exponential 2s -> capped 10s per gap, 10 retries, jittered     // :22-36
const UNREACHABLE_CODES = new Set(["ENOTFOUND","EAI_AGAIN","ENETUNREACH","EHOSTUNREACH","ENETDOWN"])  // :43
export const UNREACHABLE_WINDOW = Duration.hours(1)               // :44
const CERTIFICATE_FAILURE = /(?:ERR_CERT_|...)/i                  // :52-53  another attempt cannot fix it
const MAX_TIMEOUT_RETRIES = 3                                     // :73
```
`isUnreachable` failures "don't spend the general allowance, so a flaky link that also drops streams keeps it" (`:84-85`). Certificate failures are never retried (`:82`). One-shot calls (media, decisions) retry only when the provider clearly did not run the job, and honour an `x-should-retry` header (`:113-130`). **[S]** Every scheduled retry is published as `SessionEvent.RetryScheduled` with `at` and `attempt`, so the UI can show "retrying in N s" instead of a spinner (`packages/core/src/session/runner/retry.ts:63-74`). **[S]**

**T3** distinguishes the daemon dying from the window losing its socket:

- Server → client heartbeat every 20 s, because "reverse proxies close a socket after 60 seconds without upstream bytes (nginx proxy_read_timeout, AWS ALB), and a suspended client stops pinging" (`apps/server/src/socketHeartbeat.ts:6-11`). **[S]**
- The desktop backend is restarted with a bounded budget: `MAX_PREFLIGHT_FAILURE_ATTEMPTS = 5` (`apps/desktop/src/backend/DesktopBackendManager.ts:48`), a fatal or policy class is not retried at all, and the state carries the reason the UI shows (`:904-949`, `:1238-1243`). **[S]**

**Retinue already matches the second half.** The Tauri shell supervises the daemon with 1/2/4/8/16/30 s backoff, gives up after 5 crashes in 120 s, and publishes `running` / `restarting` / `gave_up` to the window (`apps/desktop/src-tauri/src/lib.rs:54-182`). **[V]** The web and remote transports already back off with jitter and resume after the last event sequence (`apps/desktop/src/web/webTransport.ts:89-122`, `apps/desktop/src/remote/remoteTransport.ts:167-180`). **[V]**

### 1.4 A turn stuck "working" forever

| App | Stall rule | Where |
|---|---|---|
| T3 (ACP: Antigravity, Grok) | 15-minute prompt inactivity, checked in 60 s slices; paused while a tool runs or an approval waits; host sleep does not count | `packages/provider-acp/src/server/adapter.ts:188`, `Adapters/AntigravityAdapterV2.ts:388`, tests at `AcpAdapterV2.test.ts:3101-3340` **[S]** |
| T3 (Claude) | 10-minute retry budget measured as silence since the latest attempt | `failure.ts:426`, `ClaudeAdapterV2.ts:8038-8079` **[S]** |
| OpenBot | a turn that ends with no answer is *named*: a provider-specific notice (`error.provider.acpNoAnswer`, `channelNoAnswer`, `teammateResultsNoAnswer`) after ruling out background work, compaction, plan-only turns and handled requests | `src/backend/agent/turn-lifecycle.ts:1454-1584` **[S]** |
| Retinue | 45 s to start, 180 s to start on a resumed context, 300 s of silence, ×6 while a tool is open (30 min) | `turn_events.rs:161-168`, `:281`, `:373-379` **[V]** |

OpenBot's no-answer pass is the interesting one because it is mostly *negative space*: eighteen checks decide whether silence is legitimate before the app says anything. That is the cost of not crying wolf, and it is worth copying in shape rather than in size.

### 1.5 Rate limits, overload, and switching account or model

**T3** persists a usage-limit recovery on the thread and never loops on a stale window:

```ts
// apps/server/src/orchestration-v2/usageLimitRecovery.ts:24-29
// An already-expired window reported with a fresh failure cannot start a retry loop.
if (!Number.isFinite(resetMs) || resetMs <= ...latestRunCompletedAt) return null;
```
The resume is a normal user-shaped message, "Continue where you left off." (`:63`), dispatched as `start_immediately`, and its command id carries run + reset + request, so one reset cannot produce two resumes (`:30-45`, `:53-58`). A sweep re-checks candidates on domain events and on the next wake (`UsageLimitRecoveryWorker.ts:16-35`, `:43-80`). **[S]**

**OpenBot** handles the case T3 and Retinue both duck: a limit with no reset time. `ModelRecovery` keeps a per-(provider, account, model) state with:

- a growing untimed hold: 10 minutes, doubling, capped at 4 hours (`model-recovery.ts:5-7`, `:222-224`);
- a *trial* return after the hold: it releases the block and lets one turn try, rather than trusting a stale reading (`:199-218`);
- three usage re-reads with 5-minute backoff before falling back to the trial (`:9-11`, `:207-209`);
- `RESET_GRACE_MS = 30_000` after a known reset (`:15-16`).

**[S]** Model selection is per `(provider, accountId, model)` (`:21-25`), so switching account does not inherit another account's block.

**OpenCode** retries the request itself and then fails the *message* with a typed error; the model is never switched silently. **Zed** is the one that offers a model switch: a `refusal_fallback_model` meta key is carried on the request, and a `StopReason::Refusal` can retry on that fallback model (`acp_thread.rs:3846-3855`, `agent.rs:2921`), with the plain message "The agent refused to process that prompt. Try again." when there is no fallback (`agent.rs:4038`). **[S]**

**Retinue** classifies `overloaded` / `rateLimited` / `authRequired` from provider JSON (`crates/retinue-agent-core/src/recovery.rs:7-66`), retries overloaded at 5/10/20 s three times and rate-limited at the reset + 15-45 s twice (`retry.rs:15-24`, `:161-194`), and **declines outright when the reset is unknown** (`retry.rs:183-185`, notice at `:255-257`). **[V]** Its per-model ledger pauses *unattended* work only, after two failures, for 5/15/60 minutes (`model_health.rs:24-43`, `:87-98`); an owner's turn is never refused (`:9-11`). **[V]**

### 1.6 A corrupted or missing session

- **T3** re-creates rather than fails: a run whose attempt was never accepted is rewound and resent (`ProviderRuntimeRecoveryService.ts:203-253`), with `MAX_RESENDS = 3` so a prompt that keeps crashing the server is not sent forever (`:62`, `:488-495`). Deferred: #54810 "reopen threads the agent cannot load" **[R]**.
- **Retinue** already does the re-create-versus-resume decision well and says so: `ResumeRejected | ResumeFailed` clears the provider session id, starts a fresh one, and emits `session.resume_rejected` with an outcome note ("The saved provider session expired. A new provider session was started.") only when the context had actually run a prompt (`sessions.rs:383-452`, `:425-435`). **[V]**
- **Zed** shows the exit status, not the stderr body, when the agent could not load (`acp_thread.rs:4142-4160`). **[S]**

The gap for Retinue is the *other* half of T3's #10607 class: an ACP agent answering "session not loaded in this process" (`session/load` required) is still a failure rather than a reload. The prior note flags this as open (`deep-dive-2026-12-14/t3code.md` §8) **[R]**.

### 1.7 A daemon or backend crash, and how the UI reconnects

| App | Behaviour |
|---|---|
| T3 | bounded restart (5 attempts), fatal classes reported instead of retried; 20 s server heartbeat | `DesktopBackendManager.ts:48`, `:904-949`; `socketHeartbeat.ts:8` **[S]** |
| OpenBot | boot reconciliation of unresolved deliveries; idle provider release 10 min (30 min for slow-wake providers), checked every 60 s | `boot-recovery.ts:250-285`; `provider-runtime.ts:184-188` **[S]** |
| Retinue | supervisor with backoff and `gave_up`; on storage open, every conversation left `starting`/`working`/`waiting_permission`/`cancelling` becomes `offline` with `continuation_pending=1` | `lib.rs:54-182`; `crates/retinue-storage/src/lib.rs:7265` **[V]** |

Retinue's supervisor is at parity. The difference is what happens *after* the restart: see 2.3.

### 1.8 How each tells the person what happened

| App | Failure text | Says what it did | Offers an action |
|---|---|---|---|
| T3 | typed class + curated cause-chain sentence + `code`; 4 096-char cap, URLs/Bearer/`api_key=…`/`sk-…` redacted | retry item titled "Provider retry" / "Provider recovered" / "Provider retry stopped" | "Retry the turn" in the guidance text; usage-limit auto-resume is a setting |
| OpenBot | provider-specific sentences; restart line "continues" vs "stopped"; no-answer notice | restart reconciliation is announced in the transcript | person-message retries are requeued automatically; cut-off turns are left for the person |
| OpenCode | typed `SessionError`; retry schedule published as an event | "RetryScheduled … at" on the bus | retry is automatic; the message shows the error |
| Zed | `LoadError` display string; trailing stderr kept for the log | retry status from the agent itself | Retry / New Thread in the panel |
| Vibe Kanban | process status | completion notification names status and branch | re-run the task |
| **Retinue** | typed `failureClass` + one redacted detail line (240 chars) + named protocol step | **stored** (`retryDecision`, `recoveryHandled`, `delivery`) but **not shown** | "Try again", "Send again", "Ask the CEO to troubleshoot" |

Retinue's redaction is the strongest of the five (`provider_errors.rs:124-168`: a marker list from `retinue-security`, per-word hiding, label-following `Bearer`/`api_key=`, 240-char cap, and a test that a hidden billing link no longer reads as an expired sign-in). **[V]** The weakness is that the window ignores the fields the daemon worked to produce.

---

## 2. Retinue today, mapped against those

### 2.1 Where it already recovers (and should be left alone)

| Failure | Where it recovers | Cite |
|---|---|---|
| Provider process dies mid-turn | turn finalised as `provider_error`, dead handle retired, next send starts a fresh process | `turn_events.rs:1150-1162` **[V]** |
| Provider goes silent | 5-minute silence window (30 with a tool open), named message, idle/failed state | `turn_events.rs:283-291`, `:373-479` **[V]** |
| Start-up step hangs | 45 s / 180 s windows, step named in the turn row and the log | `turn_events.rs:161-168`, `provider_errors.rs:35-39` **[V]** |
| Overload / rate limit | 3× doubling backoff; reset + jitter; decline reasons recorded | `retry.rs:146-195`, `:317-336` **[V]** |
| Prompt may not have arrived | asks the provider's own history, resends once, never twice | `delivery.rs:69-130` **[V]** |
| Saved provider session gone | fresh session + honest note, only when context was lost | `sessions.rs:408-449` **[V]** |
| Idle provider process wasted | 30-minute idle retirement, 60 s sweep | `sessions.rs:1040-1083` **[V]** |
| Dead or wedged idle handle | 60 s liveness probe → retire → next prompt resumes | `sessions.rs:1085-1144` **[V]** |
| Daemon crash | Tauri supervisor, backoff, `gave_up` state | `lib.rs:54-182` **[V]** |
| Stop never confirmed | 6 s cancel watchdog, turn released | `sessions.rs:794-907`, `:978-991` **[V]** |
| Finished step stuck "running" | `close_stale_steps` on every turn end and at open | `turn_events.rs:106-123` **[V]** |

That is a strong base. Nine of the eleven are the same or better than what T3 or OpenBot do.

### 2.2 Where it only shows an error

| Case | Today | Cite |
|---|---|---|
| Any failed turn | one sentence, "Try again", "Ask the CEO" | `App.tsx:3779`, `:4130-4138` **[V]** |
| Retry decided against | a transcript note with a short reason; the *code* (`delivery_unknown`, `max_attempts`, …) is on the turn row but not in the UI | `retry.rs:107-122`, `:345-358` **[V]** |
| Rate limit with no reset | "Limited. The provider gave no new reset time. Please try again later." | `retry.rs:255-257` **[V]** |
| ACP agent that needs `session/load` | failure | open item, `deep-dive-2026-12-14/t3code.md` §8 **[R]** |
| Provider outage | nothing. No notion of "the provider is down right now" reaches the window; the model ledger is for unattended work only | `model_health.rs:85-98` **[V]** |
| Switch account or provider mid-conversation | impossible in place: a conversation's runtime is chosen at creation | `sessions.rs:162-165` **[V]** |
| Re-run sign-in from a failure | the text names the command ("run `codex login` in a terminal"), no button | `provider_errors.rs:92-110` **[V]** |

### 2.3 Where it can get stuck

1. **A conversation left mid-turn is only resumed when opened.** On storage open, live states become `offline` with `continuation_pending=1` (`crates/retinue-storage/src/lib.rs:7265`), but the only caller of `continue_on_activation` is session activation (`sessions.rs:707`, `retry.rs:623-635`). `main.rs:1109` calls `reconcile_restart`, which *drops* retries that are more than 10 minutes overdue (`retry.rs:29`, `:490-534`) — it resumes nothing. **[V]** T3 resumes at startup behind `continueThreadsAfterServerUpdate` (`ProviderRuntimeRecoveryService.ts:1010-1016`, `:1150-1153`); OpenBot resumes at boot (`boot-recovery.ts:250-285`). **[S]**
2. **The default configuration does not retry.** `after_failed_turn` returns at once unless `experimental.autoRetry` is on (`retry.rs:262`); the rate-limit half is not gated (`:233-260`) but the transient half is, and `reconcile_restart` silently drops pending retries when the switch is off (`:493-506`). **[V]**
3. **A crashed provider ends the turn rather than continuing it.** The queue item is a *new* turn whose text is "Please continue." (`retry.rs:362-376`). It is capped at 3 by `recovery_count<3` (`crates/retinue-storage/src/lib.rs:5117`) and then settles with "Automatic continuation stopped after 3 tries." (`retry.rs:643-654`). Nothing re-enters the same provider turn. **[V]**
4. **ACP agents are never probed between turns.** `liveness` answers `Unknown` for adapters with no free request, and `Unknown` is treated as alive (`sessions.rs:1110-1113`, `:1130`). A dead `agy` or `grok` handle is therefore discovered only by the next prompt or its silence window. **[V]**
5. **`manager.troubleshoot` fails into the same hole it is meant to fill.** The CEO conversation is created with the manager's own `agentId` (`troubleshoot.rs:131`), so it inherits the failing provider; if prompt admission fails, the RPC returns the error and the window shows "The CEO couldn't start: …" (`troubleshoot.rs:146-170`, `App.tsx:2270`). **[V]** There is no check that the CEO's runtime is healthy, and no alternative.
6. **The troubleshooting report is thinner than the app's own knowledge.** It carries the failure class, the one-line detail, the retry decision and up to three tool names (`troubleshoot.rs:47-99`) but not the provider's quota state, the model ledger, the runtime's auth/version row, the Doctor's failing checks, or any recent metrics. **[V]**

---

## 3. Design: "Ask the CEO" when the CEO cannot help

### 3.1 Detect that the CEO is the wrong troubleshooter

Three independent signals, all already computed in the daemon:

| Signal | Source | Rule |
|---|---|---|
| Same provider or model as the failure | `session["provider"]` + `modelLock`/`agent.model` (`model_health.rs:48-58`) | if the CEO's `(provider, model)` equals the failing conversation's, it is *not* a healthy alternative |
| Model already failing | `model_health_get(provider, model)` (`model_health.rs:102-119`) | `failures >= 2` or `pausedUntil > now` means the model is known bad |
| Runtime unhealthy | `st.runtimes` row: `status`, `authState`, `probeStep` (`doctor.rs:57-120`) | not `online`, or `sign_in_failed`/`unauthenticated`, means the CEO's CLI cannot start |
| CEO not reachable at all | last `manager.troubleshoot` failure, or `provider_unavailable` on the CEO conversation | the button should not offer an agent that just failed |

A single function, `troubleshoot::health(st, manager_agent) -> CeoHealth { provider, model, same_as_failure, model_paused, runtime_ok, reachable }`, answers all four. It is cheap: three SQLite reads and one `runtimes` read.

### 3.2 Offer the alternatives, in this order

1. **The CEO, as today** — when it is on a different, healthy provider and model.
2. **The CEO, on a different coding agent for this one conversation.** The report is the same; only the runtime changes. A conversation's runtime is fixed at creation (`sessions.rs:162-165`), so this is a *new* conversation created with `runtimeId` instead of `agentId` — `session.new` already accepts `runtimeId` (`session.new` with `runtimeId`, `sessions.rs:162`) — titled "Troubleshoot (Grok Build): …". The CEO keeps ownership of the finding: when it answers, the result is posted to the CEO's own conversation as a note (the same `team::note` path used by delegation replies). This is the smallest change that survives the failing provider.
3. **The CEO's own conversation, opened normally**, with the report pre-filled and a line saying why no troubleshooting conversation was opened ("The CEO runs on Codex, which is failing."). This is the honest fallback when no healthy runtime exists.
4. **Never** a different *provider account* silently. Switching an account changes who pays (11 December 2026 amendment); it is the owner's choice, offered as a card.

Healthy runtimes are chosen from `st.runtimes` where `status == "online"`, `authState == "authenticated"`, and `provider != failing provider` or `model != failing model`. Ties break on: the CEO's own CLI version (avoid a protocol mismatch), then the provider the owner used most recently (`usage_summary`), then name. The card names the choice before anything runs, so the owner is never surprised about which agent read their error.

### 3.3 The picture the troubleshooter gets

Extend `troubleshoot::report` (`troubleshoot.rs:47-99`) from 12 lines to a fixed set of sections. Every value is a code, a count, a time or an already-redacted one-line provider string; nothing is message text, tool output or a path.

| Section | Fields | Source | Content-safe? |
|---|---|---|---|
| What | employee, role, project name, conversation id, turn id, when | as today | ids are opaque; project name is the owner's, already shown in the window |
| Agent | provider, CLI version, protocol family, auth state, runtime status, probe step | `doctor.rs:57-120` | no path, no credential |
| Attempt | failure class, public message, redacted detail (≤240 chars), named protocol step, `delivery`, `retryDecision`, `recoveryHandled`, `hint.kind`, `hint.retryAfterSecs` | `turn_events.rs:103`, `retry.rs:592-619` | already the redacted set |
| Provider now | quota windows used % and `resetsAt` for this account, blocked yes/no, last read age | `quota_snapshots()` (`retry.rs:539-588`) | numbers and times |
| Model ledger | failures in a row, `pausedUntil`, the ledger's redacted reason | `model_health.rs:102-119` | redacted at write time (`:70-72`) |
| Recent shape | last 10 failures by class for this provider+model across the app, and this conversation's last 5 turn outcomes with durations | analytics `failureMix` data (`apps/desktop/src/ui/analyticsFormat.ts:387-395`) via a daemon query | classes and durations |
| Doctor | every non-ok check, one line each | `doctor.rs` (`issue_report.rs:86-91` already formats this) | one line, no path except the executable the Doctor already prints |
| Settings that matter | `experimental.autoRetry`, `retry.maxWaitSecs`, `permissions.default_mode`, `agents.<provider>.mode`, `concurrency.botsAtOnce` | `settings()` | codes and numbers |
| Diagnostics | the *names* of the last 5 `record_failure` entries with their codes | `diagnostics.rs:116` | event + code only |

Two rules hold: the report is produced by the daemon, never by the model, and it passes `issue_report::clean` (`issue_report.rs:36-48`) once more at the end, as today (`troubleshoot.rs:98`).

### 3.4 The tools to fix it, and whose rules apply

The daemon already has both mechanisms this needs:

- **A per-method reach table for agents**: `agent_actions.json` (341 rows) says what a bot may call at which level. Of the recovery verbs, `session.cancel`, `session.resume` and `session.close` are `chat`; `session.model.update` is `operator`; `runtime.refresh`, `runtime.auth.clear`, `account.signIn.*`, `runtime.install` and `diagnostics.*` are `owner`; `doctor.run` is `viewer`.
- **A card that runs any action on approval**: the `agent_call` proposal kind already boxes through `dispatch` when the owner approves (`proposals.rs:684-695`).

So the design is: **the troubleshooter asks for what it can reach, and proposes what it cannot.**

| Recovery | Reaches it how | Behind |
|---|---|---|
| Clear a stuck turn | `session.cancel` (chat) | existing action rules; Stop is already the same call |
| Restart the provider process for a conversation | `session.close` then `session.resume` (both chat) | the existing action rules; no daemon restart, which stays excluded |
| Resume a conversation | `session.resume` (chat) | as today |
| Switch model within the provider | `session.model.update` (operator) — with `session.model.plan` first, because a model change drops the provider context and says so (`sessions.rs:1184-1224`) | the existing card if the bot is below `operator` |
| Re-scan coding agents after an install or a moved binary | `runtime.refresh` (owner) → `agent_call` card below that level | owner approval, as for any install |
| Clear a broken sign-in record | `runtime.auth.clear` (owner) → card | owner approval |
| Re-run sign-in | **never a tool.** `account.signIn.*` is `never` remote (`apps/desktop/src/remote/tiers.json`) and desktop-only by the 3 December 2026 amendment. The troubleshooter may only put the button in front of the owner: a card whose action is "open the sign-in sheet for Codex". | the owner clicks it in the window |
| Install or update a CLI | `runtime.install` (owner) → card | owner approval, digest shown by the existing plan |
| Read the diagnostics bundle | `diagnostics.preview` (owner) → card; the troubleshooter gets the *report* section (§3.3), not the zip | never leaves the machine, per `tiers.json` |

What must not change, and is worth stating in the implementation note:
- A recovery card never grants Full access and never raises the bot's level. The fourth level stays off until the owner turns it on (13 December 2026 amendment).
- A recovery action on a conversation that a remote device owns still obeys `tiers.json`: `runtime.refresh`, `session.model.update`, `diagnostics.*` and `doctor.run` are `never` remote, so a phone can watch the recovery but not start it.
- The troubleshooter never gets the conversation's *content*. It gets §3.3 and the `session.get` view through its normal tools, exactly as today's prompt already says ("You may read the failing conversation with your tools", `troubleshoot.rs:97`).
- Every recovery call is recorded content-free, as the 13 December amendment requires (client, action, outcome, duration).

### 3.5 What the owner sees

On the failed turn, one card replaces the bare sentence:

```
The coding agent stopped unexpectedly.                    provider_error · 09:12
Codex exited with code 1 while resuming the conversation.
Retinue closed the turn and kept your message.            [What Retinue did]
──────────────────────────────────────────────────────────
[ Try again ]  [ Restart Codex ]  [ Switch model ]  [ Copy error details ]
[ Ask the CEO ]  (when the CEO is healthy)
[ Ask the CEO on Grok Build ]  (when it is not)
```

"Restart Codex" is `session.close` + `session.resume`; the second click of "Try again" after it is the resend. "Switch model" opens the existing model picker with the plan's context warning. "Copy error details" is §3.6. The line "What Retinue did" expands to the retry trail (`retry_scheduled 1/3`, `retry_declined max_attempts`, `auto_resend sent`).

### 3.6 "Copy error details": the exact format

One monospaced block, ~15 lines, that a person can paste into another agent or a bug report. Produced by the daemon (a `dryRun` on the same builder as §3.3), so the window never assembles it from client state.

```
Retinue error details (facts only, no message text)
app:        Retinue 0.2.0-beta.24 · Windows 11 26100
agent:      codex 0.178.2 (authenticated, online, protocol ok)
model:      gpt-6-luna
failure:    provider_error at 2026-12-14T09:12:41Z
step:       thread/resume
shown:      The coding agent stopped unexpectedly.
detail:     provider process exited with code 1
delivery:   acknowledged
retry:      decline (max_attempts) · hint: overloaded
quota:      codex primary 100% used, resets 10:40Z · blocked
ledger:     2 failures in a row, paused until 09:40Z (unattended only)
doctor:     1 check not ok: "Codex reports its version" (warn)
last 10:    provider_error ×6 · timeout ×2 · context ×2
```

Rules the implementation must keep, each with a test:
- Every line passes `issue_report::clean` (home folder → `~`, secret markers hidden) **and** `safe_provider_error_detail` for the two free-text lines (`shown`, `detail`).
- No line may come from a message, a tool result, a command, thinking or a file.
- The `detail` line is capped at 240 characters, as the turn row already is (`provider_errors.rs:153`).
- No credential, token, cookie, environment value, executable path or project path. The Doctor's own rows are the only place a path appears today (`doctor.rs:76`) and it is excluded from the copied block.
- Conversation and turn ids are Retinue's own opaque ids; they are kept because a bug report without them cannot be investigated, and they carry no content.

---

## 4. Telemetry: which error fields may be reported, and why they are content-free

The 12 December 2026 amendment fixes the shape: off until the owner turns it on, only counts and codes, a random install id, one endpoint, visible and clearable. The current row is `(event name, outcome, durationMs, provider, errorClass, at)` with a fixed allowlist for each (`telemetry.rs:137-187`, `:235-247`, `:319-326`). **[V]**

Today the schema can say *that* a turn failed and *which* class, but not *what the app did about it* — which is exactly the question self-healing needs answered. Proposal: add the fields below, all fixed-domain, behind a schema version bump (`"schema": 2`), keeping the unknown-value drop.

| Field | Allowed values | Where it comes from | Why content-free |
|---|---|---|---|
| `failureStep` | a fixed list of protocol methods Retinue itself calls: `session/new`, `session/load`, `session/set_mode`, `session/set_config_option`, `session/prompt`, `thread/start`, `thread/resume`, `turn/start`, `get_context_usage` | `failure_step()` (`provider_errors.rs:35-39`) already refuses anything but `[A-Za-z0-9/_-]{1,64}` and a test asserts a Windows path is rejected | the list is closed; a value outside it is dropped, not sent |
| `retryKind` | `overloaded` \| `rate_limited` \| `none` | `RetryKind` (`retry.rs:49-59`) | enum |
| `retryDecision` | `retry` \| `decline` \| `none` | `turns.data.retryDecision.decision` | enum |
| `declineReason` | the 12 existing codes (`disabled`, `not_acknowledged`, `no_hint`, `auth_required`, `unknown_reset`, `too_long`, `max_attempts`, `superseded`, `pending_retry`, `session_unavailable`, `cancelled`, `delivery_unknown`) | `DeclineReason::as_str` (`retry.rs:89-105`) | enum; already the stored code |
| `attempt` | `0`, `1`, `2`, `3`, `4+` | `turns.data.attempt` | a small bucketed integer |
| `delivery` | `acknowledged` \| `unknown` \| `absent` | `finish_turn_delivery` (`turn_events.rs:147-158`) | enum |
| `recoveredBy` | `resume` \| `fresh_session` \| `restart_continuation` \| `auto_resend` \| `none` | `sessions.rs:657`, `delivery.rs:87-101`, `retry.rs:623-635` | enum |
| `liveness` | `dead` \| `unresponsive` \| `unknown` | `probe_idle_sessions` (`sessions.rs:1122-1130`) | enum |
| `waited` | `0` \| `<1m` \| `1-10m` \| `10m-1h` \| `>1h` | retry `runAt` − now | a bucket |

What is **not** added, and why:
- the provider's message text, the turn detail, the tool titles, the step's arguments — all content or near-content;
- the model name. It is not a secret, but it is unbounded free text from a catalogue that the owner can extend (`custom_models.rs`), so it would be the one field that could carry anything. Provider is enough to find a provider bug; the model can be asked for in a report;
- conversation, turn, project, employee or account ids — they are Retinue's own, but a per-install id is already the join key, and adding more would let a receiver fingerprint the owner's work;
- counts of messages, tokens or spend — spend is retired as a product concept (12 October 2026 amendment), and counts of messages are a weak proxy for content.

Content-free claim, stated precisely: each new field is a value from a closed set the daemon defines, or a bucketed integer. No field accepts a string from a provider, a model, a file, a setting or the owner. A hostile `detail` cannot travel, because there is no field for it; a hostile *protocol step* cannot travel, because the value must match the closed list before it is queued. The existing test `the_payload_carries_only_allowlisted_fields` (`telemetry_tests.rs:56-95`) should be extended with the new fields and a hostile string in each.

---

## 5. Ranked list of changes

**Effort** S ≈ under a day, M ≈ 1–3 days, L ≈ a week or more. **F** frontend (the Director), **B** backend (an Ada lane). **Decision** names what the owner must settle before the change can be built as written.

| # | Change | Evidence | File | Effort | F/B | Decision |
|---|---|---|---|---|---|---|
| 1 | **A failure card that says what happened and what Retinue did.** Show `failureClass` (labelled), the redacted detail, the named step, and the retry/delivery trail that `turn.error` already carries; buttons Try again · Restart agent (`session.close`+`session.resume`) · Switch model · Copy error details · Ask the CEO. | T3 retry items "Provider recovered/stopped" (`failure.ts:445-454`); OpenBot restart lines (`boot-recovery.ts:225-248`); fields exist at `turn_events.rs:103` but UI shows only the sentence (`App.tsx:3779`, `:4130-4138`) | `apps/desktop/src/ui/App.tsx`, new `FailureCard.tsx`; no daemon change | M | F | No |
| 2 | **Continue the turn after a provider-process death, instead of opening a "Please continue." turn.** One bounded continuation that re-enters the same provider turn via `resume_session`, announced in the transcript, never resending user text. | T3 `restartContinuationRun` (`ProviderRuntimeRecoveryService.ts:1010-1016`), #44172/#53141 **[R]**; OpenBot plan continuation (`boot-recovery.ts:396-411`); Retinue ends the turn at `turn_events.rs:1150-1162` | `crates/retinue-daemon/src/turn_events.rs`, `retry.rs` | L | B | **Yes** — a continuation is a paid turn; confirm it may run unattended with the existing 3-turn cap |
| 3 | **Transient recovery on by default.** Make the overloaded/rate-limit retry default-on (keeping the 3/2 attempt caps, the max wait and the decline notices), leaving `experimental.autoRetry` only as an off switch. | `retry.rs:262` gates it; `:493-506` silently drops pending retries when off. T3, OpenCode and OpenBot all retry transient classes by default (`failure.ts:426`, `model-retry.ts:22-36`, `boot-recovery.ts:418-435`) | `retry.rs`, `experiments.rs`, `setting_catalog.rs` | S | B | **Yes** — a product default; the 12 Oct rule "unattended work brings its own caps" still holds and is satisfied |
| 4 | **Resume interrupted work at startup, bounded.** After a daemon restart, continue the conversations that were mid-turn, up to a small limit, with one note each; keep automations excluded as today. | Lazy today: `crates/retinue-storage/src/lib.rs:7265` + `sessions.rs:707`; `main.rs:1109` resumes nothing. T3 eager (`:1010-1016`, `continueThreadsAfterServerUpdate`), OpenBot at boot (`:250-285`) | `crates/retinue-daemon/src/main.rs`, `retry.rs` | M | B | **Yes** — how many at once, and whether unattended turns resume too |
| 5 | **A rate limit with no reset time still recovers.** Replace the `UnknownReset` dead end with a growing hold (10 min → 4 h) and a trial turn after it, announced each time. | OpenBot `model-recovery.ts:5-7`, `:199-224`; Retinue declines at `retry.rs:183-185` and says "The provider gave no new reset time" (`:255-257`) | `retry.rs` | M | B | No |
| 6 | **Probe ACP handles between turns.** `liveness` answers `Unknown` for Antigravity and Grok (`sessions.rs:1110-1113`), so a dead handle costs the next prompt a full silence window. Use the child's exit state (cheap, no protocol call) and retire. | T3 treats `AcpProcessExitedError` as a first-class failure (`failure.ts:205-214`); Zed drains and reports exit (`acp.rs:94-111`) | `crates/retinue-adapter-acp/src/lib.rs`, `sessions.rs` | S | B | No |
| 7 | **Reload an ACP session that is not loaded in the process.** Map "not loaded"/"unknown session" to `session/load` and resume, instead of failing the turn. | T3 #10607, #44172, #54810 **[R]**; listed open in `t3code.md` §8 **[R]** | `crates/retinue-adapter-acp/src/lib.rs` | M | B | No |
| 8 | **The CEO is not the troubleshooter when it is the failure.** `troubleshoot::health()` on provider/model equality, model ledger, runtime status and last reachability; route to a healthy agent's runtime for that one conversation. | `troubleshoot.rs:131` inherits the manager's runtime; `:146-170` returns a raw failure; `model_health.rs:87-98`; `sessions.rs:162-165` (runtime fixed at creation) | `troubleshoot.rs`, `App.tsx:2264-2271` | M | B+F | No |
| 9 | **A full, content-safe failure picture for the troubleshooter.** The nine sections in §3.3, built in the daemon, cleaned twice. | today's report: `troubleshoot.rs:47-99`; available but unused: `quota_snapshots` (`retry.rs:539-588`), model ledger (`model_health.rs:102-119`), Doctor (`doctor.rs`), failure sink (`diagnostics.rs:116`) | `troubleshoot.rs` | M | B | No |
| 10 | **Recovery verbs for the CEO, above its level as cards.** `session.cancel`/`close`/`resume` (chat), `session.model.update` (operator), `runtime.refresh`/`auth.clear`/`diagnostics.preview` (owner) — the last three through the existing `agent_call` proposal; sign-in stays a window-only button. | `agent_actions.json` rows; `proposals.rs:684-695` (card runs `dispatch`); `tiers.json` `never` for `account.signIn.*` | `troubleshoot.rs` tool section, `agent_actions.json`, `proposals.rs` | M–L | B+F | **Yes** — the level mapping, and a written confirmation that a recovery card never raises a level |
| 11 | **"Copy error details"**, exactly §3.6: a daemon-built block, two lines through `safe_provider_error_detail`, everything through `issue_report::clean`. | mirrors `troubleshoot::report` and `issue_report.rs:69-98`; no equivalent in the five peers | `troubleshoot.rs` (or a new `error_details.rs`), `App.tsx` | S | B+F | No |
| 12 | **Telemetry schema 2** with the nine fields of §4. | `telemetry.rs:137-187`, `:319-326`; extend `telemetry_tests.rs:56-95` | `telemetry.rs`, `crates/retinue-storage` (queue columns), `TelemetryPage.tsx` | S | B | No (the amendment already covers it) |
| 13 | **A provider-health line in the failure card.** One query that answers "is this provider/model failing for everyone right now": quota blocked?, ledger paused?, last class? | ledger exists but only gates unattended work (`model_health.rs:85-98`); the card has nothing from it | `model_health.rs`, card | S | B+F | No |
| 14 | **A turn that produced nothing must fail, loudly.** An error-then-end mapping with no assistant text becomes a failed turn with a named class, not an empty success. | T3 #8 **[R]**; OpenBot's no-answer notices (`turn-lifecycle.ts:1454-1584`); Retinue distinguishes the events (`retinue-adapter-acp/src/lib.rs:1404-1407`) but has no mapping test | `crates/retinue-adapter-acp/src/lib.rs`, `turn_events.rs` | M | B | No |
| 15 | **The Doctor offers the two safe recovery verbs.** Today only `runtime.refresh`; add "close this conversation's stuck agent" (`session.close`) as a fix on a wedged-handle row. | `doctor.rs:9-14` states the rule ("a rescan and a sign-in reset are the whole vocabulary") | `doctor.rs` | S | B | No |
| 16 | **Say which agent is answering a troubleshooting conversation.** The card names the provider before it runs, and the conversation title carries it. | the owner must never wonder which agent read their error (§3.2) | `troubleshoot.rs` title, `App.tsx` | S | F | No |

Ordering rationale: 1 and 11 are the owner's literal ask ("say clearly what happened"); 2, 3, 4 and 5 are "recover and resume on its own"; 6 and 7 remove two ways to get stuck that no other app has; 8–11 are the CEO design; 12 is the telemetry answer; 13–16 are small joins that make 1 and 8 complete.

If only three things ship: **1, 3, 8**.

---

## 6. What was not verified

- No failure was reproduced at run time. In particular: whether a crashed `agy` handle really costs a full silence window (item 6), whether `continue_on_activation` is in practice reached after a restart for a conversation the owner opens (item 4), and whether the CEO's troubleshooting conversation inherits a *paused* model ledger state (item 8) — `model_health::refusal` only refuses unattended turns (`:87-88`), so an owner-level ask is never refused and simply fails again.
- T3's renderer (the actual error card) was not read: `apps/desktop/src` holds the Electron main process, not the UI. The claims about T3's user-facing text rest on server-side strings (`"Provider recovered"`, `"Provider retry stopped"`, `"Usage limit reached"`) and on the prior note's PR bodies.
- OpenBot's `router`/`conversation-runtime` were not read beyond the recovery paths; its UI was not read.
- The five peers were read on their default branches on 14 December 2026 and are moving targets.
- Retinue line numbers are from commit `93811b2a` (merged from `origin/main` this session).

## 7. Sources

- **T3 Code** `pingdotgg/t3code`, clone at depth 1: `packages/contracts/src/orchestrationV2.ts`, `packages/provider-core/src/server/failure.ts`, `packages/provider-acp/src/server/adapter.ts`, `apps/server/src/orchestration-v2/{ProviderRuntimeRecoveryService,UsageLimitRecoveryWorker,usageLimitRecovery}.ts`, `apps/server/src/orchestration-v2/Adapters/{ClaudeAdapterV2,AntigravityAdapterV2}.ts`, `apps/server/src/socketHeartbeat.ts`, `apps/desktop/src/backend/DesktopBackendManager.ts`.
- **OpenBot** `nightly-labs/openbot`: `src/backend/agent/{boot-recovery,model-recovery,provider-runtime,turn-lifecycle}.ts`.
- **OpenCode** `anomalyco/opencode` (branch `dev`): `packages/core/src/model-retry.ts`, `packages/core/src/session/runner/retry.ts`, `packages/core/src/session/error.ts`.
- **Zed** `zed-industries/zed`: `crates/agent_servers/src/acp.rs`, `crates/acp_thread/src/acp_thread.rs`, `crates/agent/src/agent.rs`.
- **Vibe Kanban** `BloopAI/vibe-kanban`: `crates/services/src/services/container.rs`, `crates/executors/src/executors/acp/harness_v2.rs`.
- **Retinue**: `crates/retinue-daemon/src/{retry,turn_events,sessions,delivery,troubleshoot,provider_errors,model_health,attention,doctor,diagnostics,telemetry,proposals,issue_report}.rs`, `crates/retinue-agent-core/src/recovery.rs`, `crates/retinue-storage/src/lib.rs`, `apps/desktop/src/ui/App.tsx`, `apps/desktop/src/ui/analyticsFormat.ts`, `apps/desktop/src/remote/{tiers.json,remoteTransport.ts}`, `apps/desktop/src/web/webTransport.ts`, `apps/desktop/src-tauri/src/lib.rs`, `crates/retinue-daemon/src/agent_actions.json`.
