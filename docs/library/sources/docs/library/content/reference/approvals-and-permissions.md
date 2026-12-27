# Approvals and permissions

> **What this is:** the three modes, who decides, exactly what auto approves, how each provider is launched, and what is recorded.
> **Status:** the approval-mode contract of 15 October 2026 and the daemon code, checked on 19 October 2026. On 24 December 2026 the page names and the default-mode options were corrected.
> **Last updated:** 2026-12-24

## Purpose

The daemon owns permission decisions, but the default is that a person decides. Three modes change how often the daemon answers on the owner's behalf, and every automatic decision is recorded so it can be reviewed.

The mode never raises itself. A migration, discovery, an import or provider output cannot turn an employee to bypass. Only an explicit user action changes a mode, and the global default cannot be bypass.

## The modes

| Mode | Who decides | Where it can be set | Default |
| --- | --- | --- | --- |
| `ask` | The owner, for every request. | Global default, per employee, per conversation (pin). | Yes |
| `auto` | The daemon approves everything except a short list (deleting, secret files, anything outside the project, publishing); the owner answers the rest. | Global default, per employee, per conversation (pin). | No |
| `bypass` | The daemon approves everything, and the provider may be launched in its own no-prompt mode. | The employee editor with a typed confirmation, or an explicit conversation pin. The UI calls it **Full access**. The global default cannot be bypass. | No |

The global key is `permissions.default_mode`. It accepts `ask`, `accept_edits`, `auto` and `bypass` (`crates/retinue-daemon/src/setting_rules.rs:93`). Setting `bypass` needs `confirm: true` in the request, or the daemon refuses it (`crates/retinue-daemon/src/router.rs:1127`), and a backup restore turns `bypass` back into `ask` (`crates/retinue-daemon/src/backup.rs:939`). A per-employee `approvalMode` is `ask`, `auto`, `bypass` or null (inherit). A conversation can pin `ask`, `auto`, `bypass` or null; null removes the pin (`set_session_permissions`, `crates/retinue-daemon/src/main.rs:2720-2728`).

Effective mode = conversation pin, else employee override, else global default (`crates/retinue-daemon/src/main.rs:1459-1466`). It is re-evaluated on every permission request and every turn start, so a change affects new requests immediately. A mode that changes provider launch flags takes effect at the next turn start, through the adapter's restart or resume path.

## Who may change what

| Action | Result |
| --- | --- |
| Change the global default | Settings › Coding agents: Ask, Auto-accept edits, Auto-approve or Full access. Full access asks for a confirmation. Emits `settings.changed {key, mode}`. |
| Change an employee's mode | The employee editor; Full access needs the employee's typed name. |
| Pin a conversation | The composer's permission control; a locked employee refuses it. |
| A locked employee | Every permission write is refused. Unlock first. |
| An automation run | Always plan or auto, whatever the employee says. Auto is wide only for an employee whose own mode is `auto` or `bypass`; see below. |
| A remote device | Operator tier may answer a request, only with approvals from remote on. It may not change a mode. |

The older approval-mode contract says bypass is "only settable per blob" (`docs/reference/approval-modes.md`, modes). The daemon's `set_session_permissions` accepts a conversation pin of `bypass` as well (`crates/retinue-daemon/src/main.rs:2725-2729`); the code is authoritative here, and the interface still requires an explicit choice.

## What auto decides

Since 26 December 2026 `auto` has two meanings, and `is_wide` in `crates/retinue-daemon/src/auto_approve.rs` picks one for each request.

**The wide rule** applies where the owner chose `auto`: the conversation, the project, the employee or the default. Everything runs except what `crates/retinue-agent-core/src/auto_approve.rs` finds in the request:

| Category | What it is |
| --- | --- |
| `DELETES` | Deleting files or work: `rm`, `Remove-Item`, `git reset --hard`, `git clean`, a dropped database, a file a patch deletes. |
| `SECRET` | A read or a change of `.env*`, keys, credential files or a repository's `.git` folder. |
| `OUTSIDE` | A path, a folder change or a redirect that leaves the project, the temporary folder included. |
| `PUBLISHES` | `git push`, a package release, a deployment, an upload, a pull request or an issue. |
| `SERVICE` | A connected service's tool that does more than read. |
| `UNREADABLE` | A request the daemon cannot read: a script piped into an interpreter, a command built from a variable. |
| `ASKED` | A tool with a rule of its own (screen, browser), or one the daemon does not know. |

Each coding agent's own request is read (`stop` in the daemon's `auto_approve.rs`), so a Codex patch, an OpenCode command and a Claude tool follow the same list. The rule reads the request and not what a script does once it runs: it guards against mistakes, not against an agent that means harm.

**The narrow rule** (the classifier below) applies everywhere else that runs at `auto`: a group turn or an unattended run of an employee on `ask` or `accept_edits`, a run whose prompt carries text from a web link, and plan mode. It also decides what **Always allow** may save.

## What the owner level gives an agent

**Settings › Connections** lets outside sessions work at Viewer, Chat or Operator. The owner level is a switch of its own there. With it, a connected session, the CEO or an employee using Retinue's tools can change settings, install and update coding agents, connect chat apps, turn on Remote and manage backups.

It also includes **the terminal: an agent at this level can type commands in it as you**, and those commands do not pass through an approval mode. Turn it on only for sessions you trust with your computer.

Out of its reach, whatever the level: the vault and its values, control of your computer, secret values, the agents' own access, and the switch for telemetry (26 December 2026). `crates/retinue-daemon/src/agent_actions.json` lists every action.

## The narrow classifier

It approves only:

- **READ:** read-only file tools (read, glob, grep, list, search, notebook read) on paths inside the session's project folder or its git worktree.
- **EDIT:** edit or write tools whose target resolves, after normalisation including symlinks and `..`, inside the project folder, excluding `.git/`, secret-looking files (`.env*`, `*.pem`, `*.key`, credential or token filenames) and anything outside the folder.
- **SAFE COMMANDS:** shell commands whose parsed command head is on a read-only allowlist (`git status|diff|log|show|branch|rev-parse`, `ls`, `dir`, reading an in-folder file, `rg`, `grep`, `find` without `-delete` or `-exec`, `pwd`, `echo`, version queries), with no wildcard for `cat` or `type`, no chaining, no redirect outside the folder and no pipe into an interpreter.

Everything else asks: network access, installs, deletion, `git push`, `reset --hard`, `clean`, writes outside the folder, unknown commands or scripts, process control, and MCP tools with side effects.

The classifier is a pure function with exhaustive tests. It fails closed: anything it cannot classify is asked. Its category names appear in the audit event.

## Provider mapping

| Provider | `ask` | `auto` | `bypass` |
| --- | --- | --- | --- |
| Claude Code | `--permission-mode default`; the daemon answers host `control_request` messages. | Same launch; the daemon answers per the rules above. | `--permission-mode bypassPermissions` and, if the installed CLI requires it, `--allow-dangerously-skip-permissions`; record `permission.bypass_active`. |
| Codex | `approvalPolicy: "on-request"` with `sandbox: "workspace-write"`. | Same launch; the daemon answers approval requests per the rules above. Codex asks only for what leaves its sandbox, and that sandbox lets it delete inside the project. | `approvalPolicy: "never"` with `sandbox: "danger-full-access"`; record `permission.bypass_active`. |
| OpenCode (ACP) | The provider's own prompt, answered through ACP. | The daemon answers `session/request_permission` per the rules above. | The daemon answers every request with the allow option and audits each one; no provider flag. |

The adapter keeps modes as typed fields. Free-form custom arguments are never a route to a mode; the custom-argument allowlists are empty.

A mode that requires a launch flag is applied on the next turn, using the adapter's restart or resume path. A daemon restart never raises a mode: the persisted value is applied as stored.

![The approval flow, from request to audit](../../assets/diagrams/approval-flow.svg)

*A permission request is normalised by the adapter, decided by the daemon's policy, answered to the provider and recorded.*

## What is recorded

- **Every resolved request:** the permission row keeps the decision and `resolved_by` (`policy:auto`, `policy:bypass`, or the user).
- **Every automatic decision:** `permission.auto_resolved {permissionId, sessionId, turnId, agentId, mode, decision, category, summary}`. The summary is safe: a tool kind and a command head or path, never file contents, environment values or instruction text.
- **Every bypass launch:** `permission.bypass_active {sessionId, agentId, providerMode}` at every session start and turn start where the provider runs without prompts. This is how an action the daemon could not see is still accounted for.
- **What waits:** in an unattended run under the wide rule, `DELETES`, `SECRET`, `OUTSIDE`, `PUBLISHES` and `UNREADABLE` stay pending for the owner. The wait does not count towards the run's time limit and takes no other schedule's place.
- **Automation denials:** anything else that an unattended run may not do is `permission.auto_denied {permissionId, sessionId, automationId, runId, category, summary}` and `resolvedBy: "policy:automation"`.
- **Execution evidence:** the mode, and the provider launch mode where known, in the execution snapshot.

The tray controls, **Pause all agents**, cancel and daemon shutdown always override any mode.

## What the interface shows

- A shield badge on the employee row: neutral for auto, warning colour for bypass.
- A permission pill in the conversation header.
- A badge in the companion.
- A line on the employee page.
- A read-only "Auto-approved actions" list in the activity surfaces, newest first, with the safe summaries.

An employee in bypass is never shown as ordinary.

## RPC and events

- `permissions.policy.get` returns `{defaultMode, perAgent:[{agentId, mode, effectiveMode}]}`.
- `permission.reply {permissionId, choice}` sends an opaque provider-supported choice. The adapter must acknowledge it before Retinue marks the request resolved.
- `session.permissions.set` pins a conversation; `null` removes the pin and follows the employee again.
- `agent.create/update` accept `approvalMode`, with null meaning inherit.
- `settings.set` of `permissions.default_mode` validates ask or auto and emits `settings.changed` only on a real change.

## Gotchas

- **Auto is not "trust the model".** It is a small allowlist inside the project. Anything unknown asks.
- **Bypass is never the default by accident.** The global default can be set to Full access only with an explicit confirmation. An employee or a conversation can choose it explicitly, and an automation can never use it.
- **A provider in its own no-prompt mode hides individual actions.** That is why `permission.bypass_active` is recorded at every start.
- **A locked employee is not a permission decision.** The lock refuses configuration writes; it does not change the mode.
- **An automation can never bypass.** Its mode is clamped to plan or auto; an unapproved request is denied.
