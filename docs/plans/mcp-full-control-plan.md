# Plan: everything in Retinue, native to agents (MCP full control)

Drafted 13 December 2026 for the owner's approval. Branch `feat/mcp-full-control`.

## The goal, in the owner's words

> "all employee settings should be adjustable via MCP … everything in the app as I said should be native to other agents to be able to use which in return will allow the CEO or any employee inside Retinue to have full control over the application to do whatever I ask for."

The owner's decision (13 December 2026): **keep the vault and computer rules.** Everything else in the app becomes reachable by agents.

## Where it stands

| | Count |
|---|---|
| Daemon methods the app uses (`apps/desktop/src/remote/tiers.json`) | 338 in about 60 areas |
| MCP tools an agent can call (`crates/retinue-daemon/src/external.rs`) | 39 |
| Employee fields `update_bot` can change | 15 |
| App settings an agent can read or change | 0 |

Missing, among others: archiving, restoring, deleting and locking an employee, plus its look, account, skills, memory, connectors and environment; every app setting and toggle; projects, tasks, automations, skills, memory, connectors and chat apps; renaming, archiving, deleting and forking conversations, with their git and PR actions; runtime installs and updates; backups and diagnostics. The full list is in the appendix.

## Design

### 1. Two generic tools, not 300 new ones
Adding one MCP tool per method would put about 340 tool schemas into every agent's context. Instead:

- **`retinue_actions {query?, area?}`** lists the actions an agent may call at its level: name, one-line purpose, parameter schema, level, and whether it asks for a confirmation card. It is searchable, so an agent finds "archive an employee" without reading the whole catalog.
- **`retinue_call {action, params}`** runs one action through the same `dispatch()` path the window uses: the same validation, the same lock checks, the same events, so the window updates live.
- The 39 existing tools stay as they are, as the friendly shortcuts for the common work.

### 2. One action table, and a gate that keeps it complete
- A new `crates/retinue-daemon/src/agent_actions.json`, checked into the repo, has one row per daemon method: `allowed` with a level, or `excluded` with the reason. It follows the same idea as `tiers.json`, but for local agents instead of remote devices.
- **A parity test fails the build** when a daemon method has no row, as the demo-coverage test does for the preview. A new app function is then never invisible to agents by accident: whoever adds it must decide its row.

### 3. Levels
Today's MCP levels are viewer, chat and operator. This adds **owner**:

| Level | Reach |
|---|---|
| viewer | Read everything allowed |
| chat | Plus conversations: send, steer, stop |
| operator | Plus employees, projects, tasks, automations, skills, memory, connectors and conversation management |
| **owner** (new) | Plus app settings and toggles, runtime installs and updates, chat apps, Remote, backups, accounts. It is everything the window can do except the excluded rows |

- Owner level is **off until the owner turns it on** in Settings › Retinue MCP. The confirmation says plainly what it means.
- The CEO gets it only if the owner gives it to the CEO's client. An employee inside Retinue reaches these actions through the Retinue MCP that Retinue gives it, at the level the owner set for in-app bots.

### 4. What stays excluded
Each row is marked `excluded` in the table, so the parity test enforces it.

**Kept by the owner's decision of 13 December 2026:**
- **Vault:** a model never holds a value (16 November 2026 rules). Agents keep today's path: they see titles, kinds and origins, ask to use an item, the owner approves the card, and Retinue types the value. No reveal, read or export of a value. Creating or editing a vault item also stays with the owner, because the value would pass through the model.
- **Computer control:** every `owner_computer.*` method and every `computer_*` grant stays desktop-only, attended and never under Full access (14 November 2026 rules). Starting a grant, approving a screen frame and the switch `experimental.ownerComputer` stay with the owner.

**Recommended to keep as well (owner to confirm):**
- **No agent changes its own reach:** `external.setTier`, `external.setFullAccess`, `external.rotate`, enabling or disabling the MCP, and raising the in-app bots' level. Otherwise an agent at operator could make itself owner, and the levels would mean nothing.
- **Credential values:** secret values (`secret.*` values, provider keys, tokens) are never read or written through an agent, which would put them in the model's context and the transcript. Listing secret names and attaching an existing secret to an employee is allowed.
- **Process-level actions:** `daemon.shutdown` and app restart, since they would cut the agent off mid-call. An agent may still ask for an update restart through a card.

### 5. Destructive actions
- Archiving (an employee, a conversation, a project) runs directly; it can be undone.
- **Permanent deletion** (purge an employee, delete a conversation or project for good, delete a backup) posts a confirmation card naming what will go, even at owner level. At owner level with Full access, an owner opt-in ("Allow permanent deletion without asking") turns that card off; it is off by default. This follows the 30 November rule that Full access acts on its own, while keeping deletion recoverable unless the owner says otherwise.

### 6. Every call is recorded, content-free
Each `retinue_call` adds a line to the existing external activity list: client, action, success or refusal, duration. No parameter values and no message text. This is how the owner sees what the CEO did.

## Phase 2 inventory (14 December 2026)

Every control the employee editor, its row menu and the CEO page write, with the RPC behind it, the row in `crates/retinue-daemon/src/agent_actions.json` and the test that drives it through `retinue_call` (or the friendly tool where noted). Levels are the row's level; "editor" means the control is part of the employee's own page.

| Control (where) | RPC | Action row (level) | Test |
|---|---|---|---|
| Profile photo: a portrait, an upload, or none (Look) | `agent.update {look.photo}` | `agent.update` (operator) | `retinue_call_runs_every_employee_editor_control` |
| Shape, art, colour (Look) | `agent.update {look, color}` | `agent.update` (operator) | same |
| Name, description, instructions (Profile / Model) | `agent.update {name, description, instructions}` | `agent.update` (operator) | same |
| Role (Team) | `agent.team.update {role}` | `agent.team.update` (operator) | same |
| Team project (Team) | `agent.team.update {projectId}` | `agent.team.update` (operator) | same |
| Team leader (Team) | `agent.team.update {leader}` | `agent.team.update` (operator) | same |
| Tags (row menu) | `agent.team.update {tags}` | `agent.team.update` (operator) | same |
| Hide / show in sidebar (row menu) | `agent.team.update {hidden}` | `agent.team.update` (operator) | same |
| Coding agent (Model) | `agent.update {runtimeId}` | `agent.update` (operator) | same |
| Model, thinking, speed (Model) | `agent.update {model, thinking, serviceTier}` | `agent.update` (operator) | same |
| Working folder (Model) | `agent.update {defaultProject}` | `agent.update` (operator) | same |
| Works on the computer (Model) | `agent.update {computerWorkplace}` | `agent.update` (operator) | same |
| Approval mode (Permissions) | `agent.update {approvalMode}` | `agent.update` (operator) | same; `bypass` follows the owner's Full-access switch |
| Icons and emoji (Reply style) | `agent.update {replyIcons}` | `agent.update` (operator) | same |
| Notify me (Notifications) | `agent.update {notificationLevel}` | `agent.update` (operator) | same |
| Account (Account and secrets) | `account.list` then `agent.update {accountId}` | `account.list` (viewer, a concrete row under the owner-only `account.*` family); `agent.update` (operator) | same |
| Secret references, read (Account and secrets) | `agent.get {envRefs}` | `agent.get` (viewer) | same |
| Attach an existing secret by name / remove one | `agent.update {envRefs}` | `agent.update` (operator) | same; a value is never passed, and `envRefs` is exempt from the credential-key scan because its values are names |
| Skill on/off for the bot (Skills) | `skills.list`, `settings.get`, `skills.toggle {name, enabled, agentId}` | `skills.list` (viewer), `skills.toggle` (operator) | `retinue_call_runs_skills_memory_connectors_and_ceo_preferences`; built-in skills cannot be toggled, as for the window |
| Memory notes, read (Memory group) | `memory.list {scope:"blob", scopeId}` | `memory.list` (viewer) | same |
| Memory write (Settings › Memory, per bot) | `memory.create`, `memory.update`, `memory.delete`, `memory.restore` | operator | same (create, list, update) |
| Connector on/off and its switches (Settings › Connectors) | `connector.update {enabled, unattended, name}` | `connector.*` (operator) | same (the row's switch); a connector is global, not per employee |
| Connector tools and approval rules | `connector.tools`, `connector.tool.rule` | operator | not in the employee page; rows are allowed and tested by the phase-4 walk |
| Archive (row menu, editor footer) | `agent.delete` | operator | same; `archiving_a_busy_employee_archives_it_like_the_window` |
| Restore (Archived employees) | `agent.restore` | operator | same |
| Delete employee for good (row menu) | `agent.purge {confirm:true}` | operator, `confirm: "deletion"` | `retinue_call_purges_an_employee_only_after_the_owner_approves` |
| Lock / unlock (row menu) | `agent.lock.set` | operator | `a_locked_employee_refuses_both_paths_until_it_is_unlocked` |
| Rename (row menu) | `agent.update {name}` | operator | `retinue_call_runs_every_employee_editor_control` |
| Move to a project (row menu drag) | `agent.team.update {projectId}` | operator | same |
| Reorder (row menu / drag) | `agent.reorder {runtimeId, agentIds}` | operator | same |
| Duplicate (row menu) | `agent.create` with `duplicateParams` | operator | `external_create_bot_goes_through_validation_and_defaults_to_ask`; the copy's `customArgs`/`customEnv`/`maxConcurrency` are owner-only fields and are not carried by an agent |
| CEO facts: list, add/edit/lock, delete (Settings › Manager) | `manager.profile.list`, `manager.profile.set`, `manager.profile.delete` | viewer / operator / operator | `retinue_call_runs_skills_memory_connectors_and_ceo_preferences` |
| CEO playbook: read, edit, restore a version | `manager.playbook.get`, `.history`, `.set`, `.revert` | viewer / viewer / operator / operator | same (set and revert) |
| CEO troubleshoot | `manager.troubleshoot` | operator | phase-1 row walk |
| CEO channel settings | none: chat apps are a Settings page, not a per-CEO control | `channel.*` (owner) | not applicable |

**Read-only in the editor, so no agent write exists.** The Technical details card shows concurrency (a stored per-bot cap that is no longer enforced), the last applied execution snapshot (`exec.snapshot.latest`, a session read) and notes that custom arguments are not accepted and custom environment values are limited to `LANG`, `LC_ALL`, `TZ`, `NO_COLOR` and `TERM`. The editor never saves a custom argument or environment value; `customArgs`/`customEnv` stay the owner's, refused by `update_bot` and by `retinue_call` on `agent.create`/`agent.update`. Environment *references* (`envRefs`, names only) are the exposed path.

**Locked employees.** The lock refuses every settings change through both paths: `agent.update`, `agent.team.update` (a project, role, leader or tag change), `agent.delete`, `agent.restore`, `agent.purge` (the card is not even posted) and `update_bot`. Layout the window still allows on a locked employee stays open, as it does in the sidebar: `agent.team.update {hidden}`, `agent.reorder`, and the pins, which are window state. `agent.lock.set` is the one write a locked employee accepts, so it can be unlocked.

**Archiving a busy employee** is what the window does: `agent.delete` archives the row at once, its conversations are kept, and a running turn is not killed (it finishes and the conversation stays archived). The window's archive button is not disabled while a turn runs, and the daemon's `agent_archive` does not check busy state either. Permanent deletion (`agent.purge`) is different: it refuses while any of the employee's conversations is starting, working, cancelling or waiting for approval, with the same conflict the window shows.

**Friendly tools.** `update_bot` now accepts every field the editor saves, in the editor's spelling as well as the tool's: `look`, `accountId`, `envRefs` (names only), `computerWorkplace`, `defaultProject`, `projectId`, `leader`, and `thinking` as the editor's name for `effort`. It still refuses `customArgs`, `customEnv`, `locked`, `systemRole`, `archived`, `presetId`, `defaultFor`, `sortOrder` and `parentAgentId`, keeps the locked-bot refusal, and goes through the same `agent.update`/`agent.team.update` handlers, so `normalize_model_fields` and `validate_agent_catalog_against` (the daemon's catalog checks; there is no function named `check_requested_options`) apply unchanged. No `archive_bot`/`restore_bot` tool was added: `retinue_actions {query:"archive"}` finds `agent.delete` ("Archives a bot, which is reversible with agent.restore") and `agent.restore`, and the two friendly tools would take two permanent places in every agent's tool list for a rare action.

## Phases

| Phase | Work | Done when |
|---|---|---|
| 0 | The owner approves this plan. An AGENTS.md amendment records the decisions, and `docs/remote/THREAT_MODEL.md` gains rows for "an agent changes the owner's settings" and "an agent deletes the owner's data" | Text approved |
| 1 | `agent_actions.json`, `retinue_actions`, `retinue_call`, the owner level and its Settings switch with demo entry, the activity line, and the parity test | An agent lists and calls an allowed action; an excluded one is refused with its reason; the parity test passes |
| 2 | **Employees, complete:** archive, restore, purge (card), lock, reorder, team, look and avatar, account, skills, memory, connectors, environment refs (names only), CEO preferences. `update_bot` accepts every field the editor saves | Every control in the employee editor has an action, each with a test |
| 3 | **Settings:** `settings.get` and `settings.set` over every key the window writes, through the same validation, minus the excluded keys | Every toggle and choice in every Settings page can be read and changed by an agent; a test walks the key list |
| 4 | **The rest of the app:** projects, tasks, automations, skills, memory, connectors, chat apps, runtimes (install and update), accounts (status and sign-in start), backups, diagnostics, Remote | Every allowed row in the table has a test that calls it |
| 5 | **Conversations:** rename, archive, delete (card), fork, queue, checkpoints, git stage, diff and revert, PR draft and create | Same |
| 6 | `ui_guide` and the CEO's instructions explain the catalog, so the CEO looks up an action before saying "I can't" | The CEO, asked to change a setting, archive an employee and create an automation, does all three |
| 7 | **Robustness and speed pass:** see below | Report in `docs/research/` with numbers |

## Robustness and speed testing (phase 7)

It runs as a script, not as chat turns, so it measures Retinue rather than the model, at a load this machine can take (at most two turns at once, cargo `-j 4`).

- **Response time** of every read action: cold (first call after start) and warm, p50 and p95, against a budget. For example, lists under 200 ms warm, and the catalog read cached under 50 ms.
- **Employee lifecycle:** create, edit every field, archive, restore and purge 20 employees in a row. The data stays consistent and nothing leaks.
- **Concurrency:** turns at the bots-at-once limit, with the queue draining as slots free (today's fix), and stop during start, during tools and during a reply.
- **Failure and recovery:**
  - a provider that hangs (the timeout fires, a clear error appears);
  - a provider at its quota (a limit state, not "completed": today's open defect);
  - the daemon restarting mid-turn (resume or a clear failure, no stuck state);
  - a slow catalog (efforts kept).
- **Edges left from the function tests:** the forced approval and deny pair, a 200,000-character send, and `continue_when_done` after background work.
- **Loading:** time to the first conversation list and first reply after an app start, measured in the window.

## Open defects folded into this work
These are from the 13 December function tests and are not fixed in #57:
- A quota reply is recorded as `completed`.
- `stop_turn` on an idle conversation says "active session not found".
- `fan_out` turns start about 27 s apart.

## Decisions for the owner
1. Approve the design: the two generic tools, the action table and the parity gate.
2. Confirm the three "recommended to keep" exclusions: no self-raised reach, no credential values, no shutdown.
3. Permanent deletion: is a card always shown by default, with the Full-access opt-out, acceptable?
4. Order: phases 1 → 2 → 3 first (employees and settings are what you asked about), then 4 and 5, with 7 running alongside.

## Appendix: the 338 daemon methods by area
Generated from `apps/desktop/src/remote/tiers.json` on 13 December 2026. In phase 1 each gets a row in `agent_actions.json`.

| Area | Count | Methods |
|---|---|---|
| `session` | 35 | `archive`, `cancel`, `checkpoints`, `close`, `delete`, `delete.*`, `environment`, `get`, `git.diff`, `git.revert`, `git.revertUndo`, `git.scopes`, `git.stage`, `handoff.draft`, `limit.resume`, `limit.snooze`, `list`, `model.plan`, `model.update`, `new`, `orchestrator.assignments.set`, `permissions.set`, `pr.create`, `pr.draft`, `prompt`, `queue.*`, `rename`, `repository`, `resume`, `snooze`, `steer`, `suggestion.dismiss`, `suggestion.get`, `warm`, `workspace` |
| `project` | 27 | `browse`, `clone`, `clone.cancel`, `clone.list`, `clone.status`, `content.search`, `create`, `createFromFolder`, `delete`, `discover`, `favicon`, `files.search`, `findByIdentity`, `hire`, `icon.set`, `list`, `members`, `release`, `scaffold`, `scaffold.login`, `scaffold.status`, `sharedSettings.get`, `sharedSettings.trust`, `sharedSettings.untrust`, `sharedSettings.write`, `suggestions`, `update` |
| `remote` | 23 | `activity.list`, `devices.list`, `devices.revoke`, `devices.update`, `disable`, `enable`, `method.set`, `native.account.set`, `native.cert.regenerate`, `native.externalIp.set`, `native.firewall.add`, `native.firewall.remove`, `native.port.set`, `native.upnp.set`, `pair.begin`, `pair.cancel`, `pair.confirm`, `pair.pending`, `push.get`, `push.set`, `security.get`, `security.set`, `status` |
| `machine` | 16 | `*`, `cancel`, `clone.status`, `conversation`, `info`, `list`, `permission.reply`, `permissions`, `project.browse`, `project.clone`, `project.create`, `projects`, `prompt`, `sessions`, `start`, `steer` |
| `runtime` | 16 | `auth.clear`, `capabilities`, `install`, `install.cancel`, `install.plan`, `install.remove`, `install.status`, `list`, `models`, `profile.delete`, `profile.list`, `profile.save`, `refresh`, `updates.check`, `updates.installAll`, `updates.list` |
| `agent` | 15 | `conversation`, `conversation.create`, `conversations`, `create`, `delete`, `ensureDefaults`, `get`, `list`, `lock.set`, `projects`, `purge`, `reorder`, `restore`, `team.update`, `update` |
| `automation` | 14 | `create`, `delete`, `get`, `list`, `pause`, `preview`, `resume`, `run_now`, `runs`, `update`, `webhook.disable`, `webhook.enable`, `webhook.rotate`, `webhook.update` |
| `external` | 13 | `clients.connect`, `clients.disconnect`, `clients.list`, `disable`, `enable`, `rotate`, `setFullAccess`, `setTier`, `status`, `usage`, `webhook.clear`, `webhook.set`, `webhook.status` |
| `task` | 13 | `cancel`, `checkBack`, `create`, `dispatch`, `get`, `image`, `list`, `reorder`, `review`, `runs`, `stop`, `unassign`, `update` |
| `skills` | 11 | `delete`, `forAgent`, `get`, `import`, `learned.approve`, `learned.edit`, `learned.forget`, `learned.list`, `list`, `scan`, `toggle` |
| `connector` | 10 | `add`, `list`, `oauth.cancel`, `oauth.start`, `oauth.status`, `remove`, `test`, `tool.rule`, `tools`, `update` |
| `manager` | 10 | `ensure`, `get`, `playbook.get`, `playbook.history`, `playbook.revert`, `playbook.set`, `profile.delete`, `profile.list`, `profile.set`, `troubleshoot` |
| `computer` | 9 | `action`, `link`, `logs`, `routine.run`, `routines`, `setEnabled`, `status`, `unlink`, `view` |
| `vault` | 9 | `activity`, `create`, `delete`, `list`, `reveal`, `totp`, `update`, `use.answer`, `use.list` |
| `channel` | 8 | `disconnect`, `list`, `pairing.answer`, `telegram.connect`, `test`, `update`, `whatsappCloud.connect`, `whatsappWeb.start` |
| `memory` | 7 | `approve`, `create`, `delete`, `get`, `list`, `restore`, `update` |
| `secret` | 6 | `delete`, `list`, `request.answer`, `request.decline`, `request.list`, `set` |
| `stash` | 6 | `add`, `delete`, `image`, `list`, `restore`, `update` |
| `terminal` | 6 | `close`, `list`, `open`, `resize`, `state`, `write` |
| `account` | 5 | `*`, `signIn.cancel`, `signIn.start`, `signIn.status`, `signIn.submit` |
| `fanout` | 5 | `delete`, `get`, `list`, `pick`, `start` |
| `outside` | 5 | `disable`, `enable`, `preview`, `sessions`, `status` |
| `permission` | 5 | `pending`, `reply`, `rules.delete`, `rules.list`, `rules.update` |
| `diagnostics` | 4 | `export`, `issueDraft`, `issuePost`, `preview` |
| `proposal` | 4 | `autoMerge.get`, `autoMerge.set`, `decide`, `decideAll` |
| `backup` | 3 | `export`, `import`, `preview` |
| `delegation` | 3 | `cancel`, `cancelGroup`, `list` |
| `push` | 3 | `key`, `subscribe`, `unsubscribe` |
| `quota` | 3 | `consumeResetCredit`, `list`, `refresh` |
| `daemon` | 2 | `health`, `shutdown` |
| `media` | 2 | `preview`, `reveal` |
| `message` | 2 | `image`, `reaction.toggle` |
| `orchestrator` | 2 | `lanes.get`, `lanes.set` |
| `settings` | 2 | `get`, `set` |
| `storage` | 2 | `maintenance`, `vacuum` |
| `worktree` | 2 | `abandoned`, `removeAbandoned` |
| `app` | 1 | `snapshot` |
| `attention` | 1 | `focus` |
| `browser` | 1 | `status` |
| `budget` | 1 | `*` |
| `console` | 1 | `*` |
| `doctor` | 1 | `run` |
| `events` | 1 | `replay` |
| `exec` | 1 | `snapshot.*` |
| `ext` | 1 | `*` |
| `file` | 1 | `revert` |
| `handoff` | 1 | `*` |
| `hook` | 1 | `event` |
| `import` | 1 | `*` |
| `mcp` | 1 | `*` |
| `model` | 1 | `custom.*` |
| `owner_computer` | 1 | `*` |
| `permissions` | 1 | `policy.get` |
| `preset` | 1 | `list` |
| `preview` | 1 | `servers` |
| `pricing` | 1 | `*` |
| `provider` | 1 | `*` |
| `reach` | 1 | `statement` |
| `search` | 1 | `messages` |
| `subbot` | 1 | `list` |
| `subscription` | 1 | `*` |
| `telemetry` | 1 | `*` |
| `tool` | 1 | `detail` |
| `turn` | 1 | `retry.cancel` |
| `usage` | 1 | `*` |
| `web` | 1 | `*` |
