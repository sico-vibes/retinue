# Orca: how it drives the five coding agents, and what Retinue can learn

Research brief from the Director, 3 December 2026. Read-only study of one outside project, compared
against Retinue's own adapters. No code changes were made for this report.

Claims are marked **V** (verified in source I read), **D** (from the project's own documentation) or
**I** (inferred, with the reasoning given). Every Orca line reference is `path:line` inside the clone
described below, taken at one commit; line numbers drift, so the file name matters more than the
number.

---

## 1. Which project "Orca" is

Several projects carry the name. The one this report studies is:

**`stablyai/orca` — "Orca: the agent development environment" (ADE).**
<https://github.com/stablyai/orca> · homepage <https://orca.dev> · **MIT license** (Copyright (c)
2026 Lovecast Inc.) · Electron + TypeScript (`electron.vite.config.ts`, `src/main`, `src/renderer`,
`src/preload`, `src/shared`) · `package.json` version **1.4.214** · studied at commit **`5fb46ca`**
(3 December 2026), default branch `main`. [V]

Why this one and not the others:

- Its own description is "run a fleet of bots with your own subscription (e.g. Claude Code, Grok,
  Agy, Codex). Available on desktop, mobile and remote runtime" — the same product shape as Retinue:
  named bots on top of coding-agent CLIs, driven by an app, reachable from a phone. [V]
- Its docs list the same agents Retinue now supports, under the same command names: Claude Code,
  Codex, OpenCode, Antigravity (`agy`), and Grok. [D: `docs/site/content/docs/agents/supported.mdx`]
- It is the project the rest of the ecosystem calls "Orca ADE": plugin repos, harnesses and
  devcontainer templates on GitHub all target "Orca ADE" and this repository's docs site. [D]

The near-misses, and why they were rejected:

| Candidate | What it is | Why not |
|---|---|---|
| `SoFriendly/orca` | Tauri visual git client with an integrated xterm terminal; you type `claude` or `codex` into the shell yourself | It does not speak any agent protocol, so there is nothing to compare on supervision, events or approvals. [V: its `README.md`] |
| `echoVic/orca-agent` | A DeepSeek-native terminal coding agent written in Rust | It *is* an agent, not an app that runs other agents. [V: repo description and topics] |
| `cold-atom/Orca` | A safety-first coding agent in Godot | Same reason. [V] |

Orca's size is both the reason to study it and the reason its work cannot be copied wholesale: at
this commit `src` holds **33,329 files**, with dedicated folders per provider — `src/main/acp`
(270 `.ts` files), `src/main/antigravity` (108), `src/main/claude` (282), `src/main/codex` (533),
`src/main/opencode` (71), `src/main/grok` (17) — plus a support folder for each of the 40-odd other
CLIs its docs list, which Retinue deliberately does not support. [V]

Two structural facts frame everything below:

1. **Orca is a terminal-first app.** Most agents run as a real CLI in a PTY and Orca learns their
   state from `OSC` title sequences, hooks it installs into the agent's own config, and the agent's
   own transcript files on disk. Only a subset run in a protocol ("native chat"): Claude Code over
   `stream-json`, Codex over its app-server, and the ACP agents (Antigravity, Grok, OpenCode 2) over
   JSON-RPC; OpenCode 1 is a PTY talking to a local server. This is the opposite of Retinue, which
   drives every agent over a protocol and treats the terminal as a separate feature. [V, D]
2. **Where Orca has no protocol, it manufactures one.** The OpenCode status plugin, the
   Antigravity hook service and the Claude/Grok hook services are all small programs Orca plants in
   the agent's own configuration so that the app is told about things the CLI would never print.
   That is the single most transferable idea in the repository, and section 3 shows it per agent. [V]

---

## 2. How Orca starts and supervises each agent

### 2.1 The shared shape

Before the per-agent detail, the pieces every protocol agent shares, because Retinue has equivalents
and the comparison only makes sense against them.

- **One launch spec per agent, as data.** `AcpLaunchSpec` (`src/main/acp/launch/acp-launch-contract.ts`)
  declares the command, args, environment, dialect, permission-mode mapping, minimum versions,
  install directories, resume preference, compaction, transcript import and the child-session
  observer. Antigravity's is `src/main/antigravity/antigravity-acp-launch-spec.ts:146-256`. Grok and
  OpenCode 2 are rows in the same ACP family; Claude and Codex have their own launch resolutions
  (`claude/structured/launch/`, `codex/structured/launch/`) describing the same kinds of fact. Adding
  a provider-specific recovery means adding a field or a dialect hook, not editing the session loop. [V]
- **A dialect object per provider** (`src/main/acp/acp-dialects/acp-dialect.ts:194-357`): ~90 optional
  capabilities, each one a documented protocol defect or extension — `promptSteers`, `reactiveWakeups`,
  `inTurnBackgroundExecute`, `compactionUsageIsStale`, `sessionLost`, `staleModelOptionError`,
  `dropsPromptImages`, `withheldCommands`, `modelVariantFamilies`, `subagentStop`,
  `childSessionStop`, `backgroundTaskStop`, `outdatedBelow`. The generic dialect is the empty object
  (`:361`), so every quirk is opt-in and named. [V]
- **A shared ACP server per agent, with leases.** `sharedServer` in the launch spec
  (`antigravity-acp-launch-spec.ts:228`) and Codex's `codex-shared-server.ts` (335 lines) mean several
  chats reuse one process instead of paying a cold start each. [V]
- **A child-session observer interface** (`AcpChildSessionObserverFactory`,
  `acp/launch/acp-launch-contract.ts`) so an agent that hides its sub-agents from the protocol can
  still have them followed; Antigravity's is the only one wired today. [V]

### 2.2 Antigravity (`agy acp`)

**Start and supervise.** `agy acp`, plus the skip-permissions flag only in full access
(`antigravity-acp-launch-spec.ts:150`). The process runs in a private temp directory
(`:230`), with `AGY_CLI_DISABLE_AUTO_UPDATE=true` (`:156`) so agy never replaces itself mid-chat and
never steals focus on Windows (#27390). `resumePreference: 'resume'` with a comment explaining why —
`session/load` replays the whole conversation, so a resumed session must not be replayed into a chat
that already holds it (`:231-232`). Resume args are parsed as Go flags, so `--conversation` and
`-conversation` are the same option (`:75-84`). [V]

**Mixed-mode chats share one server.** `sharedServer: { stripArgs: [AGY_SKIP_PERMISSIONS_FLAG] }`
(`:225-229`): several `agy acp` processes run crash recovery against the same on-disk store, so Orca
strips the process-wide skip-permissions flag and enforces full access per lease instead, publishing
per-session tool-caller identity to disk (`publishAntigravitySessionToolEnv`). That is a real
concurrency bug in the agent, worked around by moving the permission decision back into the host. [V]

**The sub-agent problem, solved by following the agent's own files.** This is the piece the owner
asked about. `observeAntigravityChildSessions` (`antigravity-child-session-observer.ts:43-304`) tails,
per Antigravity conversation:

- the parent transcript at `<gemini-dir>/antigravity-cli/brain/<conversationId>/.system_generated/logs/transcript.jsonl`
  (`antigravity-brain-paths.ts:88-90`);
- the Swarm roster at `.../.system_generated/swarm/members.json` (`:92-94`);
- each child's own transcript at `.../<childId>/.system_generated/logs/transcript.jsonl`, and each
  child's metadata JSON (role, typeName) at `.../subagents/<childId>.json` (`:96-132`). [V]

It polls at **1 s while work is pending** and **3 s for an idle Swarm**, and stops the timer entirely
when nothing is left to read (`antigravity-child-session-observer.ts:32-33, 108-143`). Reads are
bounded: 512 KiB per chunk, 2 MiB per tick, 2 MiB kept remainder, 16 KiB for a metadata file
(`antigravity-brain-paths.ts:11-14`), newline splitting done on raw bytes before UTF-8 decoding
(`:259-267`), and truncated files detected by size going backwards (`:220`). Conversation ids must
match `^[A-Za-z0-9][A-Za-z0-9-]{0,127}$` before any path is built (`:10, :194-196`) — the same
path-injection guard Retinue would need. [V]

What the transcript says, and how it is turned into state
(`antigravity-child-transcript-codec.ts:168-246`, applied by
`antigravity-child-directive-handler.ts`):

| Transcript evidence | What Orca concludes |
|---|---|
| `PLANNER_RESPONSE` with `invoke_subagent`, `args.Role`/`args.TypeName` | A sub-agent is about to exist; remember its label against `step_index + 1 + idx` |
| `GENERIC` line `Created the following subagent:` then `"conversationId":"…"` | The spawn is real; open a child with the remembered label, or the metadata's role, or "Subagent" |
| `SYSTEM_MESSAGE` `Subagent <id> has gone idle.` | That child is done; drain its transcript, mark completed |
| `SYSTEM_MESSAGE` `[Message] … sender=<id>` | A child messaged the parent; it is still working, and needs a post-reply drain |
| `PLANNER_RESPONSE` `send_message` with `Recipient` | A retired child was woken; reopen it, or re-seed it from its transcript |
| `manage_subagents` `kill_all` / `kill` with `ConversationIds` | Those children were stopped |
| `All your subagents and background tasks have been stopped`, `stopped due to user force cancellation`, `stopped due to server restart` | Stop everything |

Tool rows from a child are synthesised with stable ids — `toolCallId: "<childId>:s<step>:<idx>"`,
`messageId: "<childId>:step-<step>"` — because children share step indexes and the timeline keys text
by message id alone (`antigravity-child-transcript-codec.ts:253-286`). A child's own turn end is
inferred from a `PLANNER_RESPONSE` that is not `RUNNING` and has no tool calls (`:315`). [V]

The ACP side of the same thing: Orca's host is told about children through a private notification,
`antigravity/session/child_update` (`antigravity-child-sessions.ts:11`), whose `status` variant
carries `working|idle|completed|failed|stopped`, a `started` flag, `tokens` and `error`, and whose
`update` variant carries an ordinary `SessionUpdate` to graft onto the child's row. [V]

**Protocol defects the dialect records, each with its upstream issue number.**

| Defect | Dialect flag | Source |
|---|---|---|
| Calls past `WaitMsBeforeAsync`, subagents and schedules finish *after* `end_turn`; the agent wakes unprompted to report them | `reactiveWakeups: true` | `antigravity-dialect.ts:236-237` (#40447) |
| `usage_update` arrives once per model step, so a wakeup inside an open prompt starts a new step | `usageEndsModelStep: true` | `:238-239` |
| From 1.5.10 the prompt stays open while backgrounded `run_command` calls keep running | `inTurnBackgroundExecute: true` | `:240-241` (#54642) |
| Below 1.5.15 the turn ends while subagents still run | `outdatedBelow: 1.5.15` + notice | `:242-243` (#52194) |
| A second `session/prompt` during an active one steers in place without `session/cancel` | `promptSteers: true` | `:297-298` |
| Compaction's `usage_update` reports the summarization call's pre-compaction total | `compactionUsageIsStale: true` | `:299-300` |
| Tool input/output use PascalCase, snake_case and camelCase variants of `CommandLine`/`Cwd`/`combinedOutput`/`exitCode` | `normalizeToolUpdate` | `:112-153` |
| A missing model is reported as an internal enum placeholder, and a "poisoned" model is listed by name | `invalidOptionValue`, `staleModelOptionError` | `:266-272` |
| A dropped session shows up as `Session not found`, `Failed to rebuild agent:` or a `Corrupted thought signature` | `sessionLost`, `sessionLostNotice`, `replacesPoisonedSession` | `:246-265` |
| An empty model reply is retried with `⚠ Model produced invalid output.` | `providerRetry` | `:194-195, 282-288` |
| `logout` would clear the account shared by every Antigravity chat on the host | `withheldCommands: ['logout']` | `:295-296` |
| A user's own command named `goal` shadows the built-in | `builtinCommands` | `:226-227, 291-294` |

**Questions and approvals.** agy asks questions two ways: ACP form elicitation (`mode: "form"`,
message "The agent has N questions.", each field's title the real question) and formless
`interaction_*` permission requests. Orca presents both as questions, refuses to auto-approve the
`interaction_` ones even in yolo, and accepts exactly one offered option with no free text
(`antigravity-dialect.ts:34-87`). Risky "Allow always" options carry a warning in `_meta`
(`agy.security.warning`), which Orca moves into the card, capped at 512 characters (`:89-110`). [V]

### 2.3 Claude Code (stream-json through the Agent SDK)

**Start and supervise.** Orca drives Claude through `@anthropic-ai/claude-agent-sdk`'s `query()`, not
by hand-writing JSON. It pins `pathToClaudeCodeExecutable` to the CLI it resolved, with the comment
that the SDK otherwise falls back to a bundled binary that is not installed
(`claude-stream-json-connection.ts:45-47, 119-130`). Base options keep Claude Code's own system prompt
(`systemPrompt: { type: 'preset', preset: 'claude_code' }`), turn on partial messages for streaming,
keep the default setting sources, and pass `--replay-user-messages` (`claude-structured-launch-resolution.ts:76-82`). [V]

**Resume is decided by evidence, not by hope.** `--resume` fails when no transcript exists and
`--session-id` collides with an existing one, so Orca probes whether the transcript is there before
choosing between them (`:226-232, :306-314`). A rewind forks with `resumeSessionAt` plus
`forkSession` (`:335-339`). [V]

**Exit proof, not just exit.** A close is believed only when the root child exited *and* the
descendant tree was independently verified; an unproven close logs "root exited but a descendant
survived" and returns false, and draining the reader after exit is bounded at 2 s so inherited pipes
cannot hold the connection open (`claude-stream-json-connection.ts:30, 276-309`). stderr is kept as a
bounded tail for the failure sentence (`:172-176`). [V]

**Ordering under a paused reader.** `pauseReading`/`resumeReading` gate the message loop
(`:146-158, 219-231`) so that a permission request's frame and the state it mutates keep wire order;
that is what stops a permission answer arriving before the tool row it belongs to. [V]

**Kept agents and the ack floor.** A Claude chat can run under the terminal daemon so it outlives an
app restart (`relayChatKey`, `handedOff`, `:54-56, 326-328`). When a new app attaches to a kept agent
it must not re-deliver what the old one already saw, so Orca keeps an acknowledgement floor: a
streamed message is matched in memory to its final frame and its tool calls to their results, and an
attach replays from the oldest `message_start` that has not landed (`claude-relay-ack-floor.ts:19-35`).
A tool call that launched a background task is kept past its result, because the subagent outlives
the call (`:57-60`). [V]

**Catch-up from the CLI's own transcript.** After a reattach, an external `claude --resume` in a
terminal, or an interrupted turn, Orca re-reads the transcript and folds in rows it missed: 30 s
default timeout, a first turn with no saved turn end is imported once and remembered by
(path, size, mtime), and an import over the size caps is not retried unchanged
(`claude-transcript-catch-up.ts:30-47, 84-90`). [V]

**Background tasks and subagents.** A background task gets a row with a 64-row cap and per-session
ledgers (`claude-background-task-rows.ts:29`). Sub-agent evidence is decoded into a roster with explicit
rules that a roster change, a turn end or a spawn result cannot by itself settle a child
(`claude-child-work-decoder.ts:1`), plus wait tracking for agent calls (`ClaudeAgentWaitCalls`) and a
wake lease (`claude-child-wake-lease`). [V]

**Two small durability tricks worth naming.** Claude asks "do you trust this folder?" and Orca answers
by writing the trust entry itself, under a global config lock with a Windows rename retry
(`claude-folder-trust-file.ts:1-20`, `claude-global-config-lock`). And a per-CLI flag-support probe is
pre-warmed at start-up rather than paid on the first turn (`cli-capabilities/claude-cli-flag-prewarm.ts`). [V]

### 2.4 Codex (app-server)

**Start and supervise.** `codex … app-server`, one JSON-RPC stdio connection. Orca pools servers.

- **The pool key is a hash of the launch *and its generation***: command, `codex --version`, the mtime
  of the command and every absolute path it names, args, env, skill roots and cwd. Without a version,
  it never shares, "so a chat can't be leased a server still running the old binary"
  (`codex-shared-server-key.ts:36-108`). [V]
- **One workaround flag is added by the pool**: from 0.154.0 it appends
  `-c thread_unload_delay_secs=0` because "Codex otherwise keeps an idle unsubscribed writer beyond the
  resume retry budget" (`:66-73`). [V]
- **Per-chat identity is removed from the shared environment** and reapplied per thread through
  `shell_environment_policy.set`, so two chats on one server cannot leak each other's ids
  (`:20-27, 78-87`). [V]
- **A missed request deadline drains the server instead of killing it mid-turn**
  (`codex-shared-server.ts:104-112`), and a chat that leaves waits for its own running turns to end
  before proving its release (`:125-140`). [V]

**Reattach.** A kept agent remembers the highest request id the previous app used; new ids start above
it, so a reply can never be mistaken for an answer to a request this app did not make
(`codex-app-server-connection.ts:73-80`). Streamed text items (agent message, reasoning, plan) are
continued rather than replayed onto a saved row, with Orca's own `orca/relayItemCut` marker line
telling the two cases apart (`codex-relay-item-continuation.ts:6-31`). [V]

**History and plan.** Codex's rollout files under the account's home are read and written with
cross-process writer locks (`codex/history/shared-store/codex-thread-writer-locks.ts`, 339 lines),
because Orca's own terminals and its chats both run Codex against the same home. Plan progress arrives
as `item/plan/delta` (`codex-relay-item-continuation.ts:11-19`). [V]

### 2.5 OpenCode (two shapes at once)

OpenCode is the clearest case of Orca inventing a protocol where none exists.

- **Session ownership by database, not by protocol.** OpenCode 1 runs a shared local server that several
  panes can attach to, so a session id alone does not say which pane owns it. Orca correlates sessions
  to panes by reading OpenCode's own SQLite database through a foreign-SQLite worker, plus process
  identities and its PTY registry (`opencode/session-correlation/opencode-session-binder.ts:1-30`,
  `opencode-client-sweep.ts`). [V]
- **Status by injected plugin.** Orca writes a status plugin into the OpenCode TUI that posts a status
  line every 100 ms (with a 500 ms permission settle) from the pane's own process, guarded by
  `ORCA_PANE_KEY` so it does nothing outside an Orca pane (`opencode2/status-plugin-tui-source.ts:1-30`). [V]
- **Opaque ACP failures recovered from the database.** An OpenCode prompt failure arrives as `-32000`
  or `-32603` with no cause. Orca catches those codes, reads the session's row in OpenCode's database
  between the send and the failure, and rewrites the error with the real provider failure — including
  403 `FreeTierError`/`RegionError` as an access problem and a `resetsAt` when the provider gave one —
  deduplicated by input id, and never hiding the original ACP failure when the read fails
  (`opencode/acp/opencode-acp-connection.ts:27-46, 111-145`). [V]
- **Model selection is version-aware**: a startup plan checks the CLI version against a table of
  verified versions before choosing how to pass the model, and refuses rather than guessing
  (`opencode/model-launch/opencode-model-startup-plan.ts`, `opencode-model-version-policy.ts`). [V]

### 2.6 Grok Build (`grok agent stdio`, ACP with x.ai extensions)

Grok keeps ACP but adds a private namespace, and Orca's dialect reads it
(`acp-dialects/grok-dialect.ts:1-297`):

| Wire evidence | What Orca does with it |
|---|---|
| `x.ai/session/update` and `x.ai/session_notification` as alternate envelopes, with `_meta.isReplay` | Parsed as ordinary updates, marked as replay so rows are not duplicated |
| `x.ai/queue/changed {runningPromptId}` | A turn started, even when no prompt response has arrived |
| `turn_completed {prompt_id, stop_reason, elapsed_ms, agent_result}` | The turn ended, with duration and a failure sentence for `error`/`rate_limit` |
| `retry_state {type:'failed', message}` | Exhausted retries have no turn id, so the failure is attached to the running turn |
| `response_completed {usage:{input_tokens,…cache…}}` | Usage, explicitly labelled an estimate |
| `x.ai/models/update` | Context window size |
| `_meta['x.ai/tool'].name` | The tool's real name |
| `cancellationCategory: 'HookDenied'` | A hook denied the tool, with its reason — not a user Stop |
| error code `-32003` | Rate limited, mapped to a `rate_limit` stop reason |
| `x.ai/*` subagent and background-task extensions | Child rows, and stop requests with probe methods that prove support before cancelling anything |

Two flags matter: `wakesOnBackgroundExit` (Grok queues its own follow-up turn when a background task
finishes) and `injectedPromptIdentity` (`grok-dialect.ts:268-297`). [V]

**Grok's install is Orca's own build.** Orca downloads `@xai-official/grok-<platform>-<arch>` from npm
and verifies npm's published `sha512` integrity, because "Grok's own installer downloads a binary that
has no published checksum" (`grok/grok-managed-runtime.ts:1-3, 25-55`). [V]

---

## 3. Sign-in, account status and usage

- **Status comes from the protocol where the protocol has one.** ACP `initialize` advertises
  `authMethods`; a prompt that needs a sign-in fails with a code or a sentence the dialect recognises
  (`acp-dialect.ts:285 authenticationRequired`, Antigravity's "Authentication required" on an Orca home
  at `antigravity-dialect.ts:306-317`). Nothing reads a token to find out. [V]
- **Where it does not, Orca asks the CLI with a purpose-built command.** Antigravity usage is
  `agy -p /usage` (needs 1.1.11+); Claude usage is polled from
  `https://api.anthropic.com/api/oauth/usage` with the existing Claude Code login, on by default, with
  a documented switch that stops the requests and drops cached figures
  (`docs/site/content/docs/agents/usage-tracking.mdx`). [D]
- **Accounts are isolated homes, not swapped files.** Codex accounts get their own `CODEX_HOME`,
  Claude its own `CLAUDE_CONFIG_DIR`, and new launches follow the selection while running terminals
  keep the home they started with; Codex chats move account before their next message and finish a
  running reply first (`docs/site/content/docs/agents/codex-hot-swap.mdx`). [D]
- **Antigravity is the exception, and Orca says so**: agy has one shared login, so "switching" rewrites
  that login and Orca warns that an agy still on a previous account may have written its login back
  over the selected one (#50100, `antigravity-acp-launch-spec.ts:193-199`). It also withholds `logout`
  from chats for the same reason (`antigravity-dialect.ts:295-296`). [V]
- **Where a protocol cannot report state, hooks are the channel.** Claude, Grok and Antigravity each
  have a hook service that installs into the agent's own config and posts events back
  (`claude/hook-service.ts`, `grok/hook-service.ts`, `antigravity/hook-service.ts`); Antigravity's also
  refreshes its hook entries per version (`antigravity/hook-entry-refresh.ts`). [V]

**The one place Retinue should not follow.** Orca polls provider usage with the CLI's stored login by
default. Retinue's rule is the opposite: `usage.readCliSignIns` is off until the owner turns it on, and
the 30 October amendment covers the usage bar only. That is a deliberate privacy choice, not an
oversight, and nothing in Orca's design argues against it. [V, and `AGENTS.md` 30 October amendment]

---

## 4. Update checks and install

Orca has one updater for every agent CLI (`src/main/agent-cli-update/`), built from three facts per
agent: how its version is parsed, where its releases are published, and how it updates.

- **Release sources are per agent**: `claude` uses Claude's own channel; `codex` uses GitHub releases
  with tag prefix `rust-v`; `grok` uses the npm package `@xai-official/grok`
  (`agent-cli-update-agents.ts:78-100`). [V]
- **The plan matches how the CLI was installed**: a self-update command when the CLI owns its install
  (`claude update`, `codex update` from 0.126.0, `grok update`), otherwise the package manager's command
  for the user to run (`winget upgrade Anthropic.ClaudeCode`, `brew upgrade --cask claude-code@latest`,
  `npm install -g @openai/codex@latest`), chosen by inspecting the resolved path
  (`:44-84`). [V]
- **Checks and updates never overlap on one host**, through a per-agent gate: an update waits for
  running checks and blocks new ones (`agent-cli-update-gate.ts:1-46`). [V]
- **A running chat is never updated under itself.** Antigravity's chats launch with
  `AGY_CLI_DISABLE_AUTO_UPDATE=true` (`antigravity-acp-launch-spec.ts:154-156`), and a minimum version
  (with an `outdatedBelow` notice at 1.5.15) decides whether a chat may run at all
  (`antigravity-dialect.ts:242-243`). [V]
- **Grok is installed by Orca from npm with a published checksum**, not by Grok's own installer
  (`grok-managed-runtime.ts`). [V]

---

## 5. Speed: cold starts, warm processes, caching, batching

1. **One process, many chats, and a key that notices upgrades.** Codex servers are pooled by the hash
   in section 2.4; Antigravity's ACP server is shared with `sharedServer: { stripArgs }`
   (`antigravity-acp-launch-spec.ts:225-229`). The key includes the version and file mtimes, so an
   upgrade produces a new process instead of serving a stale binary
   (`codex-shared-server-key.ts:36-55`). [V]
2. **Agents outlive the app.** Claude chats and Codex servers can run under a terminal daemon and be
   reattached, with the ack floor and the request-id floor making the reattach cheap and correct
   (sections 2.3, 2.4). [V]
3. **Nothing expensive at start-up that can wait for the first use.** Antigravity's model listing is
   request-driven (`listsOnDemand: true`) precisely because a session request reads agy's login and can
   raise an OS keyring prompt (`antigravity-acp-launch-spec.ts:105-142`). [V]
4. **Bounded tailing instead of whole-file reads.** Transcript following reads at most 2 MiB per tick in
   512 KiB chunks, keeps at most 2 MiB of partial line, stops its timer when nothing is pending, and
   polls at 1 s only while work exists (section 2.2). [V]
5. **Hibernation.** An idle, off-screen, finished agent terminal is stopped after 30 minutes by default
   and relaunched with the same resume flags when you return to it; live subagent rosters block
   hibernation (`docs/site/content/docs/agents/hibernation.mdx`). [D]
6. **Capability answers are cached, and pre-warmed.** `codex-app-server-capability-cache.ts`,
   `claude-cli-flag-prewarm.ts` and `agent-cli-model-requirements.json` keep the version and flag
   questions off the first turn. [V]

---

## 6. What Retinue already does, and what to do about each finding

Retinue line references are `crates/…` in this checkout. "Retinue today" states what the code does
now, not what a plan says it will do.

| # | Finding (source) | Retinue today | Verdict |
|---|---|---|---|
| 1 | Antigravity sub-agents followed from agy's own brain folder: parent transcript, `swarm/members.json`, per-child `transcript.jsonl` and metadata, bounded tailing [V] `antigravity-child-session-observer.ts`, `antigravity-brain-paths.ts` | Nothing in `retinue-adapter-acp`; the 3 December amendment authorises the same read (session database, inbox, `transcript.jsonl`) but the work is not started | **Copy**, to the amendment's sources; keep Orca's guards (id regex, byte caps, unwind-on-truncation) |
| 2 | A turn is held open while children settle, and the agent may wake later to report work with no open turn [V] `antigravity-dialect.ts:236-241`, `reactiveWakeups` | The tap holds a turn open only while a tool is running, at 6× the 300 s window (`turn_events.rs:111, 203-266`); a turn never reopens | **Copy**; it is the missing half of item 1 |
| 3 | Antigravity steers on a second `session/prompt` without `session/cancel` [V] `antigravity-dialect.ts:297-298` | Steering exists only for OpenCode's `_session/steering` (`retinue-adapter-acp/src/lib.rs:86-89, 1737-1754`) | **Copy** as a per-provider flag |
| 4 | `inTurnBackgroundExecute`: agy keeps `session/prompt` open while backgrounded commands run [V] `:240-241` | Approximate only, through the silence window; no background-task row | **Adapt** once item 2 exists, so the row says what is still running |
| 5 | Stale compaction usage and per-step usage [V] `:238-239, 299-300` | Usage comes straight from `usage_update` (`lib.rs:446-452, 1369`) with no compaction special case | **Adapt**: a flag, or the bar misreports immediately after `/compact` |
| 6 | Mid-conversation session loss recognised from several shapes (`Session not found`, `Failed to rebuild agent`, corrupted thought signature) and turned into a clean replacement [V] `antigravity-dialect.ts:246-265` | Resume rejection is recognised (`lib.rs:1909-1920`), but there is no "the agent dropped this session mid-chat" concept | **Adapt**; today it surfaces as a generic turn error |
| 7 | Per-chat outdated-version notice [V] `:242-243` | Runtime probes are cached per binary (`crates/retinue-runtime/src/probe_cache.rs`), no per-chat notice | **Adapt**, low cost |
| 8 | agy tool fields normalised from PascalCase/snake_case variants [V] `antigravity-dialect.ts:112-153` | `rawInput` is read with ACP casing (`lib.rs:1226-1227, 1341`) | **Adapt**: otherwise agy tool rows show a title and no command |
| 9 | `logout` withheld from chats because it clears the shared account [V] `:295-296` | Commands are listed as the provider sends them | **Adapt**, one per-provider list |
| 10 | Antigravity's "risky Allow Always" warning moved into the approval card [V] `:89-110` | Approval cards use the request's own title and options | **Adapt**: cheap, and it is a safety message |
| 11 | OpenCode's opaque prompt failure recovered from its SQLite database [V] `opencode-acp-connection.ts:27-46, 111-145` | None | **Skip for now**: it means reading another app's store, which Retinue has no policy for; revisit if users report empty errors |
| 12 | Claude close proof: root exit plus an independently verified descendant tree, unproven close refused [V] `claude-stream-json-connection.ts:76-81, 276-309` | `ProcessTree::attach` plus `kill_on_drop` at spawn (`retinue-adapter-claude/src/lib.rs:839-841`), and the tree terminated on stop or error (`:995-1009`) | **Adapt only if orphans appear**; keep it as a known gap |
| 13 | Claude resume chosen by checking the transcript exists (`--resume` fails without one, `--session-id` collides) [V] `claude-structured-launch-resolution.ts:226-232` | Always `--resume` when an id exists, with a recovery hint for a rejected resume (`lib.rs:751-760, 828-834`) | **Adapt**: one `stat` removes a whole failure class |
| 14 | Claude keeps its own system prompt: the preset `claude_code` is passed unchanged, with partial messages and replayed user messages [V] `claude-structured-launch-resolution.ts:76-82` | Retinue appends its own instructions through a private file, `--append-system-prompt-file`, and turns the prompt snapshot off when they change (`retinue-adapter-claude/src/lib.rs:205-226`) | **Keep**: Retinue is ahead here; do not "learn" this from Orca |
| 15 | Kept agents, ack floors, transcript catch-up after an app restart [V] sections 2.3 and 2.4 | The daemon is the long-lived process and resumes by provider id; an app restart is not a process restart | **Skip**: different architecture; the ack-floor problem does not exist for us |
| 16 | A pooled server's key includes the CLI version and binary mtimes, so an upgrade is never served by an old process [V] `codex-shared-server-key.ts:36-55` | Key is runtime id, executable, args, cwd, env and inherited-env hash (`retinue-adapter-codex/src/lib.rs:278-287`); no version, no mtime | **Adapt**: include the resolved version (and mtime), and drop `cwd` for a stock CLI so one server serves every folder |
| 17 | `-c thread_unload_delay_secs=0` on Codex 0.154.0+ so an idle writer does not outlive the resume budget [V] `:66-73` | None | **Adapt** after a live check; it is a one-line launch change |
| 18 | Grok's `x.ai/*` notifications: turn start, retry exhaustion, rate limit code, context window, subagents, background tasks, hook denial, replay flag [V] `grok-dialect.ts:1-297` | Only standard ACP is read; no `x.ai/` handling in `retinue-adapter-acp` | **Copy**: this is the largest amount of missing state for a supported agent |
| 19 | Grok installed from npm with npm's published `sha512`, because xAI's own installer has no checksum [V] `grok-managed-runtime.ts:1-3` | Grok's row records the npm package but has `source: None`, so it links to a page instead of downloading (`crates/retinue-daemon/src/agent_install.rs:194`) | **Adapt** when Grok updates matter to the owner; it fits the existing `runtime.install` path |
| 20 | Usage read with the CLI's own login, on by default [D] `usage-tracking.mdx` | Off by default (`usage.readCliSignIns`), per the 30 October amendment | **Skip**: policy, and the stricter rule is the better one |
| 21 | Anthropic folder trust pre-granted, under a global config lock [V] `claude-folder-trust-file.ts` | Not done | **Skip until a trust prompt is seen** in `-p` mode; then copy the locking |
| 22 | Idle agent hibernation with resume on return [D] `hibernation.mdx` | Moot: Claude runs one process per turn, and ACP/Codex processes idle out after 30 s (`retinue-adapter-acp/src/lib.rs:170`, `retinue-adapter-codex/src/lib.rs:140`) | **Skip** |
| 23 | Per-model effort discovered by walking `session/set_config_option` [V] `catalog.rs` in Orca's ACP layer | Already done: `walk_config_options` (`crates/retinue-adapter-acp/src/catalog.rs:155-226`) | **Keep**: Retinue's implementation came from the same observation |
| 24 | Shared ACP server for agy, with the process-wide bypass flag stripped and permission enforced per lease [V] `antigravity-acp-launch-spec.ts:225-229` | One shared process per key with active-session counting (`lib.rs:500-570`), but mode is per session without that agy-specific strip | **Adapt** only if mixed approval modes on one host misbehave |
| 25 | agy's own auto-updater switched off for every chat and terminal, with the reason recorded (mid-chat replacement, and a Windows focus steal, #27390) [V] `antigravity-acp-launch-spec.ts:154-156` | Switched off for probes only, deliberately: `quiet_probe_variables` sets `AGY_CLI_DISABLE_AUTO_UPDATE=true` and the comment says "a conversation's own `agy acp` updates as usual" (`crates/retinue-runtime/src/lib.rs:314-320`) | **Adapt**: set it for conversations too; Retinue has already seen agy move 1.5.13→1.5.14 while a probe held the pipe open, which is the same failure arriving in a chat |

Four things Retinue does better and should not give up: instruction delivery through a private
instruction file rather than a prompt prefix; the refusal to read CLI sign-ins for usage unless the
owner opts in; the `resume_rejected_evidence` path that turns "this session belongs to another folder"
into a fresh session instead of a dead conversation (`lib.rs:1909-1920`); and quieting probes against an
agent CLI that rewrites itself mid-run (`crates/retinue-runtime/src/lib.rs:314-320`). [V]

---

## 7. The top five things Retinue should do

Ranked by how much the owner notices them while using the five agents.

### 1. Finish Antigravity sub-agents: follow them, show them, and hold the turn until they settle

This is the amendment of 3 December 2026 already ordered, and Orca shows both the mechanism and the
bounds. Read agy's own records for the conversation (the session database read-only, the session's
inbox, each sub-agent's `transcript.jsonl`), show a read-only sub-agent group, keep the turn open
while children are working, and end it on Stop, the inactivity timeout, or 30 minutes.

Files: `crates/retinue-adapter-acp/src/lib.rs` (a child observer beside the session loop),
`crates/retinue-agent-core/src/lib.rs` (a child-session event),
`crates/retinue-daemon/src/turn_events.rs` (hold and release),
`crates/retinue-daemon/src/sessions.rs` (child rows),
`crates/retinue-storage/src/*` (persist what is shown),
`apps/desktop/src/ui/` (the group, next to `SubbotViews`),
`apps/desktop/src/remote/tiers.json` (the new event, `drop`).

### 2. Antigravity steering, wakeups and background tasks

Copy three flags and the state they imply: a second prompt steers without cancelling; a prompt that
stays open while commands run keeps its turn open and its background work visible; a wakeup after the
turn ended opens a continuation rather than being dropped.

Files: `crates/retinue-adapter-acp/src/lib.rs` (`steer`, `session/prompt` dispatch, `usage_update`
handling), `crates/retinue-daemon/src/turn_events.rs` (continuation turns),
`apps/desktop/src/ui/PromptQueue.tsx` (`ComposerStatus`, the "Steer now" path must offer what the
provider can actually do), plus a wire fixture under `crates/retinue-adapter-acp/tests/wire/`.

### 3. Read Grok's `x.ai/*` notifications

Without them a Grok turn can start and end without Retinue knowing, a rate limit looks like a generic
error, the context window is unknown, and sub-agents and background tasks are invisible. With them,
all of that is ordinary state.

Files: `crates/retinue-adapter-acp/src/lib.rs` (a Grok branch in notification handling and in error
mapping), `crates/retinue-adapter-acp/src/exec.rs` (model/context metadata),
`crates/retinue-agent-core/src/lib.rs` (`PlanUpdated`-style rows if sub-agents are grouped),
`apps/desktop/src/ui/TurnPlan.tsx` / `ActivityDetails.tsx` for the new rows,
wire tests under `crates/retinue-adapter-acp/tests/wire/`.

### 4. Antigravity error precision: a lost session, a stale usage figure, and a readable tool row

Three small fixes that stop the chat lying: recognise the shapes that mean the provider dropped the
session and replace it; ignore the pre-compaction usage total; normalise agy's command fields so a
tool row shows the command it ran.

Files: `crates/retinue-adapter-acp/src/lib.rs` (error classification, `usage_update`, tool
normalisation), `crates/retinue-adapter-acp/src/exec.rs` if the normalisation belongs with tool parsing,
`apps/desktop/src/ui/errorCopy.ts` for a sentence the owner can act on.

### 5. Make a pooled server notice an upgraded CLI

Add the resolved CLI version (and binary mtime) to the process-pool key, and stop keying on `cwd` for a
stock CLI, so an update is served by a new process and two conversations in different folders share one
warm server.

Files: `crates/retinue-adapter-codex/src/lib.rs` (`process_key` inputs, `acquire_process`),
`crates/retinue-adapter-acp/src/lib.rs` (the same key discipline for agy),
`crates/retinue-runtime/src/probe_cache.rs` (the version is already known there),
`crates/retinue-daemon/src/agent_install.rs` (retire pooled processes after an install).

What is deliberately not in the five: OpenCode's database-read error recovery (item 11) and Orca's
default-on usage polling (item 20). The first needs a storage-access policy Retinue has not written;
the second contradicts a rule the owner set.

---

## 8. What I could not verify

- Orca's Codex sandbox and approval mapping in detail: I read the pool, the transport and the relay,
  not the full policy table, so I make no claim about how it maps its modes onto Codex's sandbox.
- Whether Orca's Claude path injects any Orca instructions at all beyond the `claude_code` preset:
  its bots write a `CLAUDE.md` in the bot home (`src/main/bots/bot-home.ts:164-168`), but the chat path
  I read does not append a system prompt. Marked as unverified.
- Orca's behaviour on a live machine: everything here is source and its own docs, at one commit. No
  Orca process was run, and no agy, grok, claude or codex CLI was exercised for this report.
- Orca's line numbers will drift; the commit studied is `5fb46ca` (3 December 2026).
