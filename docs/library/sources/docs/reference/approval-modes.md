# Approval modes contract: ask, auto-approve and bypass

> **What this is:** The contract for the three permission modes (ask, auto and bypass): who decides, the safety rails and the RPC shape.
> **Status:** current; the budget clauses are historical (AGENTS.md, 12 October 2026 amendment)
> **Last updated:** 2026-12-26

User request (2 Oct 2026): Retinue must offer auto-approve and bypass modes. The invariant "the daemon owns permission decisions" stays true: the daemon is the component that decides to approve automatically, records every automatic decision, and keeps the kill switch in force. Budgets are retired (AGENTS.md, 12 October 2026 amendment); the budget clauses below are historical.

## Modes

| Mode | Behaviour | Default |
| --- | --- | --- |
| `ask` | Every permission request waits for the user (today's behaviour). | yes (global default) |
| `auto` | The daemon approves everything except a short list (26 December 2026, last section); a narrow, low-risk classifier still applies where the owner did not choose `auto`. | no |
| `bypass` | The daemon approves everything without asking and, where the provider supports it, launches the provider so it does not ask at all. Intended for trusted, sandboxed or disposable work. | no |

## Scope and resolution

- Global default: settings key `permissions.default_mode`, values `ask` or `auto` ONLY (the global default can never be `bypass`, to limit the blast radius).
- Per-blob override: a new nullable `agents.approval_mode` column (`ask`/`auto`/`bypass`; NULL = inherit the global default), added by migration 4 with the usual verified backup before DDL, a `pragma_table_info` idempotency guard, ledger version 4 and `PRAGMA user_version=4`. `agent.create/update` accept and validate it; the Agent DTO and snapshot carry it as `approvalMode` (nullable) plus a computed `effectiveApprovalMode`.
- `bypass` is only settable per blob and only through the typed field (never through custom args). The UI requires an explicit confirmation (the user types the blob name) and shows the consequences in plain words.
- Effective mode = blob override, else the global default; legacy runtime-only sessions use the global default. The mode is re-evaluated on every permission request and every turn start, so changing it affects new requests immediately. Modes that change provider launch flags (see mapping) take effect at the next turn start, using the same restart/resume mechanism as the Phase 2b launch-scoped options.
- A daemon restart never raises a mode: persisted values are applied as stored; sessions that were running come back with the mode in force.

## Safety rails (non-negotiable)

1. Default is `ask`. Nothing but an explicit user action changes a mode (no migration, discovery, import or provider output may).
2. Everything is audited: each automatically resolved request is persisted as an event `permission.auto_resolved {permissionId, sessionId, turnId, agentId, mode, decision, category, summary}` (summary is a SAFE short description: tool kind and a path or command head, never file contents, env values or instruction text) and also stored with the permission row (`resolved_by = "policy:auto" | "policy:bypass"`). When a provider is launched in a no-prompt bypass mode and the daemon therefore cannot see individual actions, the daemon persists `permission.bypass_active {sessionId, agentId, providerMode}` at every session start and turn start.
3. Budgets are retired, so no budget stops a turn (AGENTS.md, 12 October 2026 amendment; `budget.*` returns `unsupported`, `crates/retinue-daemon/src/main.rs:992`). Unattended work brings its own caps (runtime limit, concurrency limit, global pause; never `bypass`). `Pause all agents`, cancel and the tray controls always work and always override the mode.
4. Visible everywhere: a shield badge on the blob row (neutral for `auto`, warning colour for `bypass`), a pill in the chat header, the companion island, and a line in the Blob page; a bypass blob is never shown as ordinary.
5. The mode and the effective provider launch mode are recorded in the Phase 2b execution snapshot (kind `request_shape` or `provider_echo` as available).
6. The classifier fails closed: anything it cannot classify is asked about in `auto`.

## `auto` classifier (daemon-side, conservative v1; since 26 December 2026 the narrow rule only)

Auto-approve only these categories, evaluated from the normalised permission request (tool kind, normalised paths, command head):
- READ: read-only file tools (read, glob, grep, list, search, notebook read) on paths inside the session's project folder or its git worktree.
- EDIT: edit/write tools whose target path resolves (after normalisation, symlink and `..` resolution) inside the session's project folder, excluding `.git/`, secret-looking files (`.env*`, `*.pem`, `*.key`, credential/token filenames) and files outside the folder.
- SAFE COMMANDS: shell commands whose parsed command head is in a read-only allowlist (`git status|diff|log|show|branch|rev-parse`, `ls`, `dir`, `cat`/`type` of in-folder files, `rg`, `grep`, `find` without `-delete`/`-exec`, `pwd`, `echo`, `node --version` and similar version queries) with no shell operators that chain, redirect to files outside the folder, or pipe into an interpreter.
Everything else (network access, installs, deleting, `git push`/`reset --hard`/`clean`, writing outside the folder, running unknown commands or scripts, process control, MCP tools with side effects) is ASKED. The classifier is a pure function with exhaustive tests; its category names appear in the audit event.

## Provider mapping (the daemon decides; adapters map)

| Provider | `ask` | `auto` | `bypass` |
| --- | --- | --- | --- |
| Claude Code | `--permission-mode default`; daemon answers host `control_request` messages over stream-json | the daemon answers permission requests per the classifier | launch with the provider's no-prompt mode (`--permission-mode bypassPermissions`; if the installed CLI additionally requires `--allow-dangerously-skip-permissions`, add it) and record `permission.bypass_active`; verify the exact flags against `claude --help` of the installed version before relying on them and record the verification in docs/reference/runtime-capabilities.md |
| Codex | `approvalPolicy:"on-request"` with `sandbox:"workspace-write"` (unchanged) | same launch; the daemon answers approval requests per the classifier | `thread/start` with `approvalPolicy:"never"` and `sandbox:"danger-full-access"` (the sandbox must widen or the agent is stuck inside it); record `permission.bypass_active` |
| OpenCode (ACP) | unchanged | the daemon answers `session/request_permission` per the classifier | the daemon answers every request with the allow option and audits each one (no provider flag needed) |

Adapters keep the typed-field rule: modes are never exposed as free-form arguments, and the custom-argument allowlists stay empty.

## RPC, events, UI

- `agent.create/update`: `approvalMode` (nullable). New RPC `permissions.policy.get` returns `{defaultMode, perAgent:[{agentId, mode, effectiveMode}]}`; `settings.set` of `permissions.default_mode` validates `ask|auto` and emits the existing settings audit event. Events: `permission.auto_resolved`, `permission.bypass_active`, plus `agent.changed` for mode changes.
- UI: Blob page Settings "Permissions" card (mode selector with plain-language descriptions, the typed confirmation for `bypass`), Settings > Permissions page (global default ask/auto; list of blobs not in `ask`; link to each), badges as above, and an "Auto-approved actions" list in the Activity/Errors surfaces (read-only, newest first, with the safe summaries and category).
- Tests: classifier (every category, every refusal, path traversal and symlink cases, shell operator cases), resolution order, bypass-only-per-blob validation, audit events for every automatic decision, fail-closed unknowns, mode change effect on the next request/turn, adapter mapping with fake peers (flags/JSON-RPC fields), UI confirmation flow and badges.

## Full access on the CEO conversation (owner decision, 30 November 2026)

`bypass` on the CEO's own conversation covers its consequential proposals, not only its tool calls: `create_proposal` (`crates/retinue-daemon/src/proposals.rs`) applies a proposal at once through the same path `proposal.decide` uses, records it as approved, posts a `Done (Full access): …` note and answers the tool with that sentence, instead of raising a card. The conversation must not be archived and must not be an automation.

Four things stay cards even then, because the owner chose them or because they cannot be invented:

- the **merge offer** after a task turn (`kind: "merge"`), which is the owner's review;
- a **new project with no folder chosen** (and any refused action), which returns the daemon's error so the CEO asks a question instead;
- a **locked preference** (`remember_about_user`/`forget_about_user` on a pinned fact);
- opening a **GitHub issue** (`open_issue`), the one action that leaves the machine.

A new CEO starts at `auto`, never `bypass`: onboarding and "Hire your CEO" create it at Auto, and `manager.ensure` fills `approvalMode: "auto"` when the request leaves it out. Full access remains a setting the owner turns on.

## Auto-approve runs all but a short list (owner decision, 26 December 2026)

The owner's words: "Auto approve means approve everything", then, asked which exceptions stay, "All but the dangerous". `auto` asks only about deleting files, secret files, anything outside the project, and pushing or publishing, for every coding agent. What the daemon cannot read, and a connected service's tool that does more than read, ask too, because they could be any of the four.

- **Where it applies.** Only where the owner put the conversation, the project, the employee or the default on `auto` or `bypass`. A group turn and an unattended run are held at `auto` whoever does them, so an employee on `ask` or `accept_edits` keeps the narrow classifier there. A webhook run with a request body, and plan mode, always keep it.
- **Nobody watching.** What is on the short list waits for the owner instead of being refused. The wait is outside the run's time limit and takes no other schedule's place.
- **What it cannot catch.** It reads the request, not what a script does. `npm run clean` runs. Codex asks only for what leaves its own sandbox, so a delete inside the project may never reach the daemon. The app and the guide say so.
- **Not changed.** Rules saved with **Always allow** come first and are still offered only for low-risk actions. `owner_*`, `computer_*`, `browser_*`, the vault, connectors and the CEO's proposals keep their own cards.
- **Code and tests.** `crates/retinue-agent-core/src/auto_approve.rs` (the list), `crates/retinue-daemon/src/auto_approve.rs` (each agent's request, and `is_wide`), with `auto_approve_tests.rs` beside each.
