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

**Closed on 24 December 2026:** three ways an agent could reach code nobody approved, or answer for the owner.
- **A project's overrides and its trusted file.** `project.sharedSettings.trust` and `.write` are excluded, and `project.update` refuses `overrides` from an agent at every level: each can start a set-up script with no card. Reading the file and withdrawing trust stay allowed.
- **A connector's standing rule.** `connector.tool.rule` is owner level, because an allow ends that tool's approval card for good.
- **A card on a linked computer.** `machine.permission.reply` follows `permission.reply`: an agent cannot make the answer standing, and cannot answer a question or a proposal.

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
| Connector tools and approval rules | `connector.tools`, `connector.tool.rule` | operator (the tools), owner (the rule, since 24 December 2026) | not in the employee page; `an_operator_agent_cannot_end_a_connectors_approval_card`, and the phase-4 walk |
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

## Phase 3 inventory (14 December 2026)

Every setting the window writes, how it writes it, and the agent path. All rows are level **owner** unless the row says otherwise. Every key below is in `crates/retinue-daemon/src/setting_catalog.rs` and is walked by `every_daemon_setting_round_trips_through_retinue_call` (set to a valid value and back through `retinue_call settings.set`); the guarded rows are covered by `settings_that_guard_reach_stay_the_windows`, and the family rows by `family_routed_settings_work_at_owner_level`.

**Through `settings.set` (the window's own validation: `validate_setting` and the storage rules).**

| Key | Page | Window control | Agent path |
|---|---|---|---|
| `appearance.style` | Appearance | Look (Haze or Stone) | `retinue_call settings.set` |
| `appearance.theme` | Appearance | Theme (system, light, dark) | same |
| `appearance.accent` | Appearance | Accent | same |
| `appearance.wallpaper` | Appearance | Retired Haze wallpaper | same |
| `appearance.glass` | Appearance | Retired glass level | same |
| `appearance.font` / `.monoFont` / `.headingFont` | Appearance | Interface, code and heading fonts | same |
| `appearance.textSize` | Appearance | Text size | same |
| `appearance.density` | Appearance | Density | same |
| `appearance.corners` | Appearance | Corner size | same |
| `appearance.layout` | Appearance | Window layout (`classic`, the default, or `desk`) | same |
| `appearance.motion` | Appearance | Motion speed | same |
| `appearance.iconPack` / `.iconPackNav` / `.iconColor` | Appearance | Icon packs (window / navigation) and icon colour (`accent`, `ink`, `multi`) | same |
| `appearance.thinkingLoaders` | Appearance | Thinking loader style | same |
| `appearance.thinkingLoaderPool` | Appearance | Which of the fourteen thinking loaders "Random each prompt" draws from (a retired id is dropped) | same |
| `appearance.themes` / `.themePack` | Appearance | Installed themes and the applied one | same |
| `models.hidden` | Agents | Model visibility | same |
| `experimental.runtimeLogos` | Appearance | Coding agent logos | same |
| `experimental.sidebarModel` | Appearance | Model and effort under the name | same |
| `notifications.enabled` | General | Notifications | same |
| `concurrency.botsAtOnce` | General | Employees working at once (1–16) | same |
| `experimental.autoRetry` | General | Automatic retry | same |
| `experimental.approvalBadge` | General | Taskbar badge | same |
| `experimental.resumeAfterUsageLimits` | General | Resume after usage limits | same |
| `experimental.retinue` | General | The Retinue experiment switch | same |
| `experimental.usageBar` | General | Usage bar | same |
| `experimental.usageTips` / `.usageTipDismissals` | General | Usage tips and the dismissed ones | same |
| `usage.readCliSignIns` | General | Read sign-ins for usage | same |
| `retry.maxWaitSecs` | General | Longest retry delay (0–86400) | same |
| `profile.about` | General | The about-you note (≤1500, no secrets) | same |
| `profile.name` | General | The owner's display name | same |
| `power.keepAwake` | General | Keep this computer awake | same |
| `hints.seen` | General | Seen one-time hints | same |
| `onboarding.tour` | General | Tour progress `{version, done, step}` | same |
| `projects.folder` | General | The clone dialog's last folder | same |
| `projects.devices.enabled` / `.folder` | Machines | Projects from other devices | same |
| `editorExecutable` / `editorArgs` | General | Editor executable and arguments | same |
| `composer.sendShortcut` | Chat | Send a message with | same |
| `composer.busySendMode` | Chat | Send while an employee is working (steer / queue) | same |
| `prompts.contextFirst` | Chat | Context before your message | same |
| `chat.followUpSuggestions` | Chat | Show follow-up suggestions | same |
| `chat.showThinking` | Chat | Show the model's thinking | same |
| `experimental.activityDetails` | Chat | Agent activity | same |
| `experimental.messageActions` | Chat | Message actions | same |
| `experimental.changeReview` | Chat | Change review | same |
| `experimental.autoTitles` | Chat | Automatic titles | same |
| `experimental.search` | Chat | Search all conversations | same |
| `experimental.undo` | Chat | Undo | same |
| `experimental.shortcuts` | Keyboard | Shortcut list | same |
| `experimental.memory` | Memory | Memory | same |
| `experimental.botLock` | Approvals | Lock an employee in the row menu | same |
| `memory.sharedAgentWrites` | Memory | Shared agent writes | same |
| `skills.enabled` | Skills | Skills on for every employee | same |
| `speech.enabled` | Speech | Dictation | same |
| `speech.engine` | Speech | Transcription engine (local / automatic / cloud) | same |
| `speech.model` | Speech | On-device model | same |
| `speech.cloud.consent` / `.consentAt` | Speech | Cloud-dictation consent | same |
| `shortcuts.bindings` | Keyboard | The shortcut bindings | same |
| `companion.openAtStartup` | Companion | Open the companion at startup | same |
| `companion.hotkey` | Companion | Show/hide shortcut | same |
| `companion.startPosition` | Companion | Start position (launch / last) | same |
| `companion.focusMode` | Companion | Focus mode | same |
| `companion.soundsEnabled` / `.soundVolume` | Companion | Sounds and volume | same |
| `companion.pinnedBlobs` | Companion | Pinned employees | same |
| `companion.positions` | Companion | Last position per display | same |
| `agents.todoInstruction` | Agents | The standing to-do instruction | same |
| `claude.enableWorkflows` | Agents | Claude Code workflows and Ultracode | same |
| `runtimes.disabled` | Providers | Coding agents switched off | same |
| `agents.<provider>.mode` / `.autoUpdate` (claude, codex, opencode, grok, antigravity) | Agents | Install choice and "keep this one up to date" | same |
| `exec_gate.<provider>.steer` (claude, codex, opencode) | Chat | Steer a running turn of that agent | same |
| `automations.paused` / `.maxConcurrent` | Automations | Pause schedules; how many run at once (1–3) | same |
| `task.globalPaused` / `task.concurrency.max` | Tasks | Pause tasks; how many run at once (1–3) | same |
| `delegation.paused` | Manager | Pause new hand-offs | same |
| `diagnostics.logLevel` | Health | Log level (info / debug) | same |
| `questions.expirySecs` | General | Question timeout (1800–604800) | same |

**Guarded (the window writes them; an agent is refused, and `list_settings` does not offer them).**

| Key | Why |
|---|---|
| `mcp.external.*`, `mcp.allowDeletionWithoutAsking` | The Retinue MCP's own reach: tier, Full access, deletion policy |
| `permissions.default_mode` | Every bot's default approval mode is reach |
| `experimental.ownerComputer`, `ownerComputer.denyList` | The owner's own computer and its deny list |

**Through their own RPC family (not `settings.set`), every one at the level its row names.**

| Setting / control | Method(s) | Row and level | Test |
|---|---|---|---|
| Remote on/off, method, Native listener, security, push, devices, pairing | `remote.enable`/`.disable`/`.method.set`/`.security.set`/`.push.set`/`.native.*`/`.devices.*`/`.pair.*` | `remote.*` (owner; the read rows are exact) | `family_routed_settings_work_at_owner_level` (status, security set/get) |
| Retinue Web switch, port, sessions | `web.enable`/`.disable`/`.setPort`/`.sessions.*` | `web.*` (owner; family row); `web.signinLink` is excluded, because the link carries the owner's own reach | same (status, setPort); `an_agent_cannot_make_a_browser_sign_in_link` |
| Machine name and links | `machine.self.rename`, `machine.rename`, `machine.remove`, `machine.pair.*` | `machine.*` (owner; family row) plus the named `machine.*` rows | same (`machine.self`, rename) |
| Chat apps: Telegram, WhatsApp, approvals in chat | `channel.telegram.connect`/`.whatsappWeb.start`/`.whatsappCloud.connect`/`.update`/`.disconnect`/`.test`/`.pairing.answer` | `channel.*` (owner) | same (`list`; an unconfigured update is its own refusal, never an origin one). A connect takes a token, so an agent's call is refused by the credential rule: the owner adds it at the desktop |
| Telemetry switch, queue, install id | `telemetry.setEnabled`/`.status`/`.events`/`.clear`/`.resetInstallId`/`.screen` | `telemetry.*` (owner; family row) | same (status, setEnabled false) |
| Outbound task-list webhook | `external.webhook.status`/`.set`/`.clear` | `external.webhook.*` (owner) | phase-1 read; a set carries a token and is refused by the credential rule |
| Auto-merge per repository | `proposal.autoMerge.get` / `.set` | viewer / owner | same (get, set off) |
| Lane presets | `orchestrator.lanes.get` / `.set` | viewer / owner | same (get) |
| Custom model names | `model.custom.list`/`.save`/`.delete` | `model.custom.*` (owner; family row) | same (list) |
| Coding-agent installs and updates | `runtime.install.*`, `runtime.updates.*` | exact rows (owner) | inventory only; an install downloads and runs a build |
| Accounts and sign-ins | `account.list` (viewer) and `account.create`/`.rename`/`.delete`/`.signIn` (owner) | `account.*` family, `account.list` concrete | phase-2 account test |
| Watch outside sessions | `outside.enable`/`.disable`/`.status`/`.preview`/`.sessions` | `outside.*` (owner) | inventory only |
| Push subscriptions (this device) | `push.key` / `.subscribe` / `.unsubscribe` | viewer / chat | not a desktop setting |

**Window-only settings (localStorage, native window storage or IndexedDB).** These cannot be changed by an agent; the lane does not move them.

| Key | What it is | Daemon mirror | Move to the daemon? |
|---|---|---|---|
| `retinue.density` | First-paint density cache | `appearance.density` | No; the daemon is already the source |
| `retinue.motion` | First-paint motion cache | `appearance.motion` | No; mirrored |
| `retinue.corners` | First-paint corner cache | `appearance.corners` | No; mirrored |
| `retinue.font`, `retinue.monoFont`, `retinue.headingFont`, `retinue.style`, `retinue.wallpaper`, `retinue.glass`, `retinue.accent`, `retinue.thinkingLoaders`, `retinue.themePacks`, `retinue.iconPacks`, `retinue.appearance` | First-paint appearance caches | `appearance.*` | No; mirrored |
| `retinue.hints`, `retinue.tour` | First-paint hint and tour caches | `hints.seen`, `onboarding.tour` | No; mirrored |
| `retinue.profile.name` | First-paint name | `profile.name` | No; mirrored |
| `retinue.chatBackground` (+ IndexedDB `retinue-chat-background`) | The chat background image and its effect/opacity | none (the module says nothing goes to the daemon) | Could move later as `appearance.chatBackground`; the image is 25 MB and belongs in a media store, not a setting |
| `retinue.sidebar.sort`, `.groupByProject`, `.view`, `.place`, `.pins`, `.foldedProjects`; `retinue.collapsedProjects`; `retinue.roster.expanded`; `retinue.selectedAgentId`; `retinue.conversations.open`; `retinue.sessions.seen` | Sidebar layout, selection and unread state for this window | none | No; per-window view state |
| `retinue.conversations.settled` | Settled conversation choices for this window | none (the other lane adds `settled.autoDelete.*` daemon settings; not this lane's) | Could move later if the owner wants it to travel; out of scope here |
| `retinue.pro.*` (devices, flat, folded, machines.folded, pinnedTabs, remoteTabs, tabs, sidebarWidth) | Professional-mode window layout | none | No; window layout |
| `retinue.inspector.*`, `retinue.terminal.height`, `retinue.diff.mode`, `retinue.usage.showUsed`, `retinue.analytics.view` | Panel and view state | none | No |
| `retinue.drafts.v1` | The composer's unsent drafts | none | No; local drafts stay local |
| `retinue.profile.photo`, `retinue.profile.skipped`, `retinue.workMode`, `retinue.hazeTuning`, `retinue.backdrop` | Profile picture (local), work mode and Haze tuning | none | No |
| `retinue.catalogCache.v1` | The model catalogue cache | none | No; a cache |
| `retinue.recentFolders` | Recent working folders | none | No; per-window history |
| `retinue.firstRun.complete`, `retinue.firstRun.connected` | First-run marks | none | No |
| `retinue.update.dismissedVersion`, `retinue.whatsNew.seen`, `retinue.cliUpdates.dismissed` | Dismissals | none | No |
| `retinue.instructionHistory.<agent>` | The on-device instructions version history | none | No; the window's own history |
| `retinue.remote.cursor`, `retinue.remote.layout`, `retinue.remote.preview.device` | Remote-view state | none | No |
| Native: start with the system, close to tray, show the companion, companion display | Tauri window storage, not localStorage | none | Not now; they are this computer's window settings |

## Phase 4 inventory (14 December 2026)

Every allowed row outside employees, settings and conversations, and the test that calls it through `retinue_call` under the `ExternalMcp` origin. `phase4_every_allowed_row_outside_employees_settings_and_conversations_is_covered` keeps this complete: it fails when a row has neither a test nor a reason. Tests are in `crates/retinue-daemon/src/external_tests.rs`.

**Exercised (114 rows; two project rows became excluded on 24 December 2026).**

| Area | Rows | Test |
|---|---|---|
| Project | `list`, `members`, `create`, `update`, `delete` (card), `suggestions`, `sharedSettings.get/untrust`, `icon.set`, `favicon`, `files.search`, `content.search`, `discover`, `browse`, `createFromFolder`, `findByIdentity`, `clone.list`, `scaffold.status`, `hire`, `release` | `phase4_a_project_lifecycle_works_through_retinue_call` |
| Task | `create`, `list`, `get`, `update`, `checkBack`, `reorder` (a queued task), `dispatch`, `runs`, `review`, `unassign`, `cancel`, `stop` | `phase4_a_task_lifecycle_works_through_retinue_call`, `phase4_task_cancel_unassign_and_stop_work_through_retinue_call` |
| Automation | `create`, `list`, `get`, `preview`, `update`, `run_now`, `runs`, `pause`, `resume`, `delete`, `webhook.update`, `webhook.disable` | `phase4_an_automation_lifecycle_works_through_retinue_call` |
| Skills | `list`, `get`, `forAgent`, `scan`, `import`, `toggle`, `delete` (card), `learned.list`, `learned.approve`, `learned.edit`, `learned.forget` (card) | `phase4_skills_and_memory_lifecycles_work_through_retinue_call` |
| Memory | `create`, `get`, `list`, `update`, `approve`, `delete`, `restore` | same |
| Connector | `list`, `update`, `remove`, `tool.rule` | `phase4_connectors_channels_and_accounts_work_through_retinue_call` |
| Channel | `list`, `update`, `disconnect` | same |
| Account | `list`; `account.create`/`rename`/`check`/`delete` through the `account.*` family | same |
| Backup | `export`, `preview` | `phase4_backups_diagnostics_runtimes_machines_and_small_reads_work_through_retinue_call` |
| Diagnostics | `preview`, `export`, `issueDraft` | same |
| Runtime | `list`, `capabilities`, `models` (seeded catalogue), `profile.list`, `profile.save`, `profile.delete`, `updates.list` | same |
| Machine | `list`, `info`; `machine.*` through its family (`self`, `self.rename`) | same; `family_routed_settings_work_at_owner_level` |
| Fan-out | `start`, `get`, `list`, `pick`, `delete` | `phase4_a_bot_comparison_lifecycle_works_through_retinue_call` |
| Message / search / media / preview | `message.reaction.toggle`, `search.messages`, `media.preview`, `preview.servers` | `phase4_backups_diagnostics_runtimes_machines_and_small_reads_work_through_retinue_call` |
| Small reads | `app.snapshot`, `doctor.run`, `events.replay`, `exec.snapshot.*`, `preset.list`, `permissions.policy.get`, `reach.statement`, `subbot.list`, `usage.*`, `quota.list`, `worktree.abandoned`, `terminal.list`, `delegation.list`, `permission.pending`, `permission.rules.list` | same |
| Phase-3 rows re-used | `proposal.autoMerge.get/set`, `orchestrator.lanes.get/set`, `model.custom.*` | `family_routed_settings_work_at_owner_level` and the small reads above |

**Documented, not exercised (65 rows), with what is missing and the double that would cover it.**

| Rows | Why / double |
|---|---|
| `account.*` (the old sign-in path), `account.signIn.start/submit/cancel/status` | Starts and drives the vendor CLI's own login child; a fake login CLI that prints a link and accepts a code. |
| `channel.telegram.connect`, `whatsappCloud.connect` | Need bot/cloud tokens, which the credential rule refuses through an agent; the owner adds them at the desktop. |
| `channel.whatsappWeb.start` | WhatsApp Web linking and the owner's QR scan; no headless double. |
| `channel.pairing.answer` | Needs a pending pairing candidate from a real chat message. |
| `channel.test` | Sends a real message through the owner's own bot. |
| `connector.add`, `connector.test`, `connector.tools` | Phone the connector's address; a local MCP server double (the connector tests have one). |
| `connector.oauth.start/status/cancel` | Open the owner's browser and grant a token; an OAuth double. |
| `diagnostics.issuePost` | Posts to GitHub with the owner's sign-in. |
| `import.*` | Reads the owner's Claude/Codex/OpenCode history; a temp agent home. |
| `machine.sessions`, `machine.conversation`, `machine.permissions`, `machine.start`, `machine.prompt`, `machine.steer`, `machine.cancel`, `machine.permission.reply`, `machine.projects`, `machine.project.browse`, `machine.project.create`, `machine.project.clone`, `machine.clone.status` | Need a second linked daemon. |
| `media.reveal` | Opens the OS file manager; not assertable headless. |
| `message.image` | Needs an image message; the fixture writes none. |
| `outside.status/preview/enable/disable/sessions` | Read or write the owner's Claude Code settings; a temp agent home (the outside tests have one). |
| `permission.reply` | Needs a live provider approval card; the daemon's approval tests cover the reply. |
| `permission.rules.update/delete` | Need a remembered approval, which only an "always allow" card creates. |
| `project.clone`, `project.clone.status`, `project.clone.cancel` | Network clones; a local bare repository is the double. |
| `project.scaffold`, `project.scaffold.login` | Create folders, run git and can publish; `scaffold.login` reads the owner's GitHub CLI. |
| `quota.refresh` | Starts a provider poll (network and the CLIs' sign-ins). |
| `runtime.install.plan` | Fetches the publisher's manifest. |
| `runtime.install`, `install.status`, `install.cancel`, `install.remove`, `updates.check`, `updates.installAll` | Download and run builds; a local archive and a fake publisher. |
| `runtime.refresh`, `runtime.auth.clear` | Rescan installed CLIs; a fake PATH. |
| `task.image` | Needs a task image attachment. |
| `terminal.open/write/resize/close` | A real PTY as the owner; the terminal tests drive a PTY, this suite does not. |
| `tool.detail` | Needs a stored tool row; a turn with a tool step. |
| `worktree.removeAbandoned` | Needs an abandoned worktree and its deletion card; the card path is covered by the purge/delete rows. |

**Changed for this phase.** `backup.import` is now **excluded** (it was allowed at owner): a restore overwrites bots, memory, skills, automations and settings on this computer, and the owner-confirmed card the repo rules require for a destructive act does not exist yet. It is refused with that reason. No handler refused or misbehaved under `ExternalMcp`: every exercised row above ran through the same `dispatch` the window uses. (One test-side fix: the phase-4 `call` helper boxes its future, because the debug-build dispatch future overflowed the test thread's stack when a long test awaited it several times.) `task.reorder` only accepts a queued task, which is its real rule and is what the test uses.

## Agent tools (22 December 2026)

Built from the audit of the outside tools (findings C-07 to C-10, C-23, C-40 to C-46, C-53 and C-54). The contract is in `docs/ipc-contract.md`, "The agent tools".

| Part | Where |
|---|---|
| Tool names, titles, levels, safety marks, outputs, size gate (28 KB at Owner, 18 KB at Viewer) | `external_catalog.rs` |
| `find_actions`, `describe_action`, `hire_employee`, `add_task`, `add_schedule`, `get_usage`, `show_in_app`, `what_changed` | `external_friendly.rs` |
| Search by words, any order, with near matches | `word_search.rs` |
| Parameters of 68 actions, checked against the handlers | `agent_action_params.json` |
| Errors with a next step and the nearest names | `external_errors.rs` |
| The activity list, the change event with its undo, the owner's pause | `external_activity.rs` |
| A changed tool list reaches a running client; progress on long waits | `mcp_bridge.rs` |

Limits kept as they were: credentials, vault values, an agent's own reach, `owner_*` and `computer_*`; a permanent deletion still asks. New limits: the pause is the window's alone, and `attention.focus` is no longer an agent's (it silences the owner).

**Not built: a key and level for each client.** Every client shares one token and one level (`mcp.external.tier`), and nothing stores a client's own. A client's name in the activity list is what it calls itself, not proof of who it is. To do it, each entry the Clients page writes needs its own endpoint file and token hash, a level of its own, and a rule for the shared token existing clients hold. It changes how access is granted, so it waits for the owner's decision.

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
