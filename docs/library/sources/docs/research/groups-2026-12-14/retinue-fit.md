# Groups (channels) of AI employees: how they fit Retinue as it is today

Lane G3, 14 December 2026. Read-only research: nothing here is implemented, committed or built.

> **What this is:** a fit study for **groups** — owner-owned channels of AI employees, created from presets, one project each, talked to in natural language, with `@mentions`, `@everyone`, announcements, and a **council** mode (several employees on different models review the same task in turn, give a verdict and a score, one employee makes the change, the council compares before and after, repeated for a set number of rounds — "design hill climb").
> **How to read it:** section 1 maps the code that exists today (`path:line` from this checkout at `70aa9dd5`, after `git merge --ff-only origin/main`). Sections 2–4 and every rule in section 5 are design proposals, not facts about the code. Section 5 is the edge-case register and its ranking. Section 6 is the web-demo mock. Section 7 lists what stays unverified and the skill update this lane owes (read-only: proposed, not applied).

---

## 1. Today's pieces, mapped to groups

### 1.1 Side conversations between bots (`link.kind == "side"`)

A side conversation is an ordinary `sessions` row whose JSON `link` carries `{"kind":"side", "peerAgentId", "peerName", "originSessionId", "spawnedFromSessionId", "topic"}`. It is created by `team::delegate_with` when a bot messages another bot (`crates/retinue-daemon/src/team.rs:1401-1440`; `link` literal at `team.rs:1403`). Storage reads them by JSON extraction (`crates/retinue-storage/src/lib.rs:3723-3736` `side_session_for` / `side_conversations`, `:3674`).

Facts a group builds on or must not break:

- **Owner-read-only, except sub-bots.** `is_read_only_side` is `link["kind"] == "side" && link["subbot"] != true` (`crates/retinue-daemon/src/exec_rules.rs:65-67`). The prompt path refuses a non-team origin on a read-only side conversation (`crates/retinue-daemon/src/prompting.rs:408`). A sub-bot's side conversation is owner-readable, messageable and stoppable (`exec_rules.rs:65-67`, `subbots.rs:1-8`).
- **Its own prompt block.** A side conversation's agent is told it is talking to a peer, that its final message is relayed automatically, and that `(pass)` means "nothing to report" (`team.rs:699-713`, `:708`).
- **Replies relay as `[Reply from X]`** into the origin conversation when a side turn ends (`team.rs:1808-1859`, text at `:1851`; `deliver_reply` at `:1661-1665`). A question/approval wait sends `[Update from X]` instead and grants nothing (`team.rs:1667-1679`).
- **No automatic title replacement** for side conversations (`experiments.rs:30`, storage `lib.rs:4854`, `:4881`), and `list_conversations` lists them for a bot by topic (`team.rs:1540-1558`).
- **Loop and depth guards already exist**: `waiting_upstream` refuses sending work back to a bot that is waiting on it (`team.rs:259-280`, checked `:1343-1345`), `repeated_failure` stops re-delegating the same error twice (`team.rs:281-290`, `:1380-1383`), and hop depth is capped at `MAX_DEPTH = 6` (`team.rs:23`, `:1354-1355`).

**Fit:** a group member's turn is *conceptually* the sub-bot flavour of a side conversation (owner can read and stop it) but with different routing: group member turns are woken by a group message, must be readable, stoppable, show approvals in the group thread, and must **never** relay back into a "peer" — their final reply lands in the group thread. Side conversations stay as they are for bot-to-bot private asks.

### 1.2 Delegation, `message_blob`/`blob_*`, `fan_out`, `spawn_subbots`, `continue_when_done`

- **`message_blob`** is the CEO's delegation tool (`team.rs:841` schema; handler `:1261-1292`). It calls `team::delegate` → `delegate_with` (`team.rs:1295-1315`): it resolves the target by name with helpful refusals (`:1326-1339`), refuses self-messages (`:1342`), hidden/locked targets and unusable runtimes (`:1347-1353`, `:1231-1246`), checks the depth cap and loop guards, dedupes a replayed brief with a hash of origin turn + sender + target + text (`:1217-1226`, `:1363-1369`), honours the owner's global delegation pause (`:1376-1378`), and mentions the pane's rules.
- **Delivery** happens through an in-memory queue with a durable ledger: `push_queued` persists to `team_queue` (`team.rs:171-176`; storage table described in the codebase map, `team.rs:144-147`), and `queue_delivery` posts a visible "Waiting for X to finish another conversation" notice (`team.rs:1685-1702`). A delivery starts unless the target session is mid-turn or every global slot is taken, and records `queueReason: "busy" | "slots"` (`team.rs:1445-1449`).
- **The durable ledger** is `delegations` (FIX47): one row per assignment because a side conversation's state is not the assignment's state (`crates/retinue-daemon/src/delegations.rs:1-10`). It records outcome, restart interruption (`INTERRUPTED`, `delegations.rs:17`), reply claim/settlement (`:54-69`), and emits `delegation.updated` (`:42-48`). `cancel_turn_group` cascades a stop down the chain (codebase map).
- **`blob_*` messages** are the prompt-safe meta kinds `blob_message | blob_reply | blob_update` (`prompting.rs:185`).
- **`fan_out`** sends one prompt to 2–6 bots, each in its own **new conversation**, so answers can be compared side by side (`crates/retinue-daemon/src/fanout.rs:1-7`, limits `:15-19`). It records only the prompt and which conversation belongs to which bot; everything else is read live from the conversations (`fanout.rs:1-7`). Optional per-bot worktrees (`fanout.rs:106-109`). It has its own desktop-only RPCs (`fanout.start` … `fanout.delete`, `apps/desktop/src/remote/tiers.json:1426-1454`) and MCP tool `fan_out` (`crates/retinue-daemon/src/external.rs:644`, `:1887`).
- **`spawn_subbots`** starts 1–5 hidden bot rows (`agents.hidden=1`, `parent_agent_id`) on other models, each through `team::delegate_subbot` → the same side-conversation and ledger path (`crates/retinue-daemon/src/subbots.rs:1-19`, `:21-38`). It is refused from unattended runs and from a conversation another bot handed over (`subbots.rs:152-160`), caps the parent's launch access with `ModePin` and clamps Full access to Auto when a teammate's reply woke the turn (`subbots.rs:125-132`), and its visible rows are `subbot.list` (`tiers.json:1985-1991`).
- **`continue_when_done`** (MCP) and **`wait_for_any`/`wait_for_turn`** are the outside-wait primitives (`external.rs:638-639`, `:1717-1720`, `:1785`), backed by `background_work.rs` which notices a turn that settled with steps still running and tells the next prompt (`crates/retinue-daemon/src/background_work.rs:8`, `:67`).

**Fit:** groups are *not* `message_blob` with extra steps. `message_blob` is 1:1, CEO-only, relays back, and makes a private side conversation. A group dispatch is 1:N (or lead-mediated), owner-facing, each member's reply is public to the group, and there is no relay-back loop. What a group **must reuse**: the dedupe key idea, the ledger-per-assignment pattern (one row per member run, restart reconciliation), the loop/depth guards, the `queueReason` honesty, and the hidden/archived/locked/runtime pre-checks.

### 1.3 The CEO and the manager role, hire proposals

- The CEO is a bot with `system_role = 'manager'`; every `manager.*` RPC name and the role string `manager` stay (`crates/retinue-storage/src/phase9.rs:1-12`; codebase map). Its prompt block is `team.rs:644-660`: route by role/description/tags/project, never let a bot's placement decide where work lands, pass `project` on `message_blob`/`start_conversation`, `message_blob` is sent at once with no approval, assignments are proposed, "Never hire without a proposal the user approves" (`team.rs:646`).
- **Non-CEO bots are told the CEO creates projects and bots** (`team.rs:661-665`). The CEO is reached through `st.db.manager_agent()` (`team.rs:662`; `channels.rs:244-245`).
- **Hires** are `hire` proposals: `propose_hires` takes 1–8 candidates, shares a `groupId` so the owner sees one card with "Hire all" (`proposals.rs:484-564`), reuses an employee already made from a preset, skips hires already in the project, and never hires until approved (`:520-540`). `proposal.decideAll {groupId}` approves a batch (`proposals.rs:1387-1408`). The 28 preset employees live in `apps/desktop/src/team/presets.json`, 7 departments (design, engineering, quality, …) embedded by `crates/retinue-daemon/src/presets.rs` (codebase map).
- **Proposal kinds** include `project`, `bot`, `task`, `merge`, `hire`, `update`, `permission`, `playbook`, `profile` (summarised in `docs/research/deep-dive-2026-12-14/employee-ades.md:288`; apply switch at `proposals.rs:698`). Full access on the **CEO conversation** auto-applies its own proposals (`full_access_applies`, `proposals.rs:339-348`) except a merge (`:344`), an unattended run (`:346`) and a new project without a folder etc. (invariants table).

**Fit:** a group **preset** (Design, Review) is data like `presets.json` — never code — that seeds a group's name, purpose, suggested member roles (matched against the same 7 departments), default lead role, and council defaults. Hiring employees a preset wants but the owner has not hired yet should reuse the **`hire` proposal** card flow (`propose_hires`), not create bots silently. The CEO can be a group's lead if the owner adds it as a member; the group's lead turn must *not* run in the CEO's own conversation (that would mix contexts and inherit its Full access).

### 1.4 Projects and task copies (worktrees)

- **Projects and membership.** `projects(id, name, path, description, sort_order, collapsed, tags, …)` (`crates/retinue-storage/src/lib.rs:569`). `project_members(project_id, agent_id, hired_at, sort_order)` is the truth about who works where; the CEO belongs to every project implicitly (`phase9.rs:1-12`, `:23-33`). `project.hire` (`team.rs:2098`, `:2150`), `project.release` (`:2099`, `:2327-2332`), `project.members` (`:2096`), and `auto_hire` on a new conversation or task (`team.rs:2118-2121`). Any employee can work in any project (`team.rs:648`, `:679`), and a conversation is opened in one project (`delegation_project` order at `team.rs:1490-1505`; `default_conversation_project` at `:1929-1934`).
- **Task copies.** When another task is already working in the same git repo, a delegated conversation gets its own linked worktree from `HEAD`; a merge back is refused while the main checkout is dirty (`crates/retinue-daemon/src/worktree.rs:1-7`). Copies are named `<repo>-retinue/…` under one lock per repository (`worktree.rs:17-26`, `:216-219`), created with `git worktree add -b <branch> <path> <commit>` (`:272`), inspected with `git diff --numstat` and untracked files (`:284-298`), and restored/relocated before a turn if their files went (`proposals.rs:1101-1116`).
- **When a task turn finishes**, `after_task_turn` inspects the copy and either auto-merges (if the owner turned on auto-merge for that repo) or posts a **merge proposal card** naming the branch, base and file stats; a copy with no changes stays (`proposals.rs:1118-1189`). The merge offer is always a card (`proposals.rs:344`, invariants). `team.rs:1861-1863` calls it after every turn.

**Fit:** a group belongs to **one project**, and that project must be the single source of the working folder for every member turn. Today `delegation_project` lets the sender's conversation project or the target's own defaults decide (`team.rs:1490-1505`); group dispatch must bypass that order and stamp `projectId` + the project folder on each member session. Shared-folder editing must follow the worktree rule: parallel writers get their own task copy; reviewers are read-only; one merge card at the end.

### 1.5 The conversation list, side-conversation headers, `DelegationGroup`

- **Sidebar list.** `ConversationsPanel.tsx` shows the selected bot's conversations grouped by project (`conversationsByProject`, `apps/desktop/src/ui/teamSelectors.ts:272-283`; used at `ConversationsPanel.tsx:137`), built as a tree where side conversations nest under the conversation that spawned them (`conversationTree`, `teamSelectors.ts:410-440`; nested rows rendered at `ConversationsPanel.tsx:214-244`, with a two-face pair and "Asked X" / "From X" sub-line at `:226-230`). Finished side conversations get "Clear finished side conversations (N)" (`:170-177`). The panel already knows a `sideSessionId` separate from the selected conversation (`ConversationsPanel.tsx:85-114`).
- **Side header.** `SideConversationHeader` is a centred pill with both faces and the topic (`apps/desktop/src/ui/TeamMessages.tsx:163-173`), used at `App.tsx:3752` and in the companion at `Companion.tsx:894`. A side conversation opens *over* the current bot without switching bots (`App.tsx:1783-1785`, `:790`), with a lineage back arrow ("Working for X" at `App.tsx:3750`).
- **`DelegationGroup`.** The CEO's assignments render as a centred "Messaged …" chip that opens in place into one row per bot: art, status bucket, elapsed, Stop (with confirm: Withdraw/Stop work), "Open" (or "Review" when waiting for an approval), and an expanded detail with brief, Done-when, error, a hint per bucket, a Workspace block (folder / own copy vs shared folder, branch, changed files) and "Ask for an update" (`apps/desktop/src/ui/DelegationGroup.tsx:1-3`, `:37-51`, `:54-64`, `:68-105`, `:107-158`). Stop-all is one scoped `delegation.cancelGroup` call (`:122-130`). The row model is built from the durable ledger (`apps/desktop/src/ui/delegations.ts`).
- **Global list of side conversations**: `WorkingBotsPanel` shows every non-archived side session with a status (`Working`, `Waiting`, `Limited`, `Waiting for you`, `Done`, `Failed`, `Cancelled`), elapsed time and Open (`apps/desktop/src/ui/WorkingBotsPanel.tsx:16-70`).
- **Needs-you bell** opens the session that needs the owner, routing side conversations through `openSideConversation` (`App.tsx:3649`).

**Fit:** `DelegationGroup` is the ready-made visual grammar for a dispatch fold in a group thread (roster rows, status, elapsed, Stop, Open, Workspace facts). The sidebar tree currently keys side children to a parent *session* (`teamSelectors.ts:429-431`), and a group has no session row, so groups need their own sidebar section/grouping (per project) with member runs listed under the group.

### 1.6 The turn queue, empty-turn follow-up, unattended rules, usage limits

- **Queue RPCs**: `session.queue.add|list|update|reorder|delete|send_now|resume|overview` (`crates/retinue-daemon/src/queue.rs:725-732`; `session.queue.*` is a remote `chat`-class row, `tiers.json:754`). Admission is synchronous (`prompting.rs:426-453`): one active turn per session (`:444`), a `conflict` when the session is working/starting/waiting, and a global limit **"Bots working at once", default 4, range 1–16, with no per-bot cap** (`exec_rules.rs:60-71`; enforced at `prompting.rs:505-532`).
- **Queue reasons and waiting**: `queueReason: busy | slots` (`team.rs:1445-1449`); `drain_slot_waiters` after any turn ends (`team.rs:1872`), `drain_queued_deliveries` for team deliveries (`team.rs:1734`, `:1875`), and the durable user queue drains first (`team.rs:1868-1870`).
- **Empty-turn follow-up**: a turn that ends with no reply, no tool row and no error gets exactly one bounded continuation (`crates/retinue-daemon/src/empty_turn.rs:1-37`, setting `turns.continueEmpty` at `:37`), claimed once (`:73`), with a visible notice (`:84-94`). It **never** runs for an automation/task/teammate turn or a non-owner message (`:14-16`, `owner_turn` `:101-111`), and its follow-up carries `empty_turn_continuation` (`prompting.rs:234-240`).
- **Unattended rules**: `is_unattended(link)` is `automation` or `task` with `unattended == true` (`exec_rules.rs:68`). Unattended runs are clamped to never `bypass` (`automations.rs:89-90`; `tasks.rs:518-525`), sub-bots cannot be started from them (`subbots.rs:152-157`), and empty-turn continuation skips them (`empty_turn.rs:110`).
- **Usage limits**: a conversation in state `limited` refuses any non-user/non-MCP prompt (`prompting.rs:446-448`); `limit_waiters_may_send` holds messages for a limited session until the reset (`queue.rs:510-530`, `:546-547`), and the UI shows `UsageLimitNotice` with "Continue in another employee…" (`TeamMessages.tsx:155-160`). Usage bars come from `quota*.rs` / `QuotaBar.tsx`; **budgets are retired** and `budget.*` returns `unsupported` (invariants table; `router.rs`).
- **Alerts**: `should_alert` is the one gate for daemon-side alerts — focus silences everything, typing silences routine, snooze silences routine until something needs the owner (`crates/retinue-daemon/src/attention.rs:108-146`); push asks the same gate (`remote/push.rs:494`).

**Fit:** member turns must enter through the **same admission and queue** (global limit, one active turn per member session), show the same honest `queued — slots full` state, never get `bypass`, and treat a `limited` member as a visible per-member state with the reset time rather than a silent failure. Empty-turn continuation must be decided explicitly for group member turns: recommend **on** for a member turn that is directly answering the owner (a reply slot was expected), **off** for council reviewers (a malformed/empty verdict is handled by the validator, not a continuation loop).

---

## 2. Storage shape and what each member's turn is

### 2.1 Recommendation: a group is its own table set, not a `sessions` row

**Recommendation (not built):**

- `groups(id, project_id NOT NULL, name, preset_id, lead_agent_id, mode_default ('chat'|'council'), settings_json, archived, created_at, updated_at)`. `project_id` is **immutable after creation** (moving a group to another project would mix two projects' context; create a new group instead). The name is unique per project, not globally.
- `group_members(group_id, agent_id, role_label, sort_order, joined_at, PRIMARY KEY(group_id, agent_id))`. One row per employee; the lead is `lead_agent_id`, which must be a current member.
- `group_messages(id, group_id, seq, author_kind ('owner'|'member'|'lead'|'system'|'council'), author_agent_id, kind ('message'|'announcement'|'reply'|'handoff'|'suggestion'|'note'|'council_round'|'verdict'|'change'|'council_end'), content, meta_json, created_at)` — the single visible thread, strictly scoped by `group_id`. Author name/art are snapshotted into meta so a later rename/purge does not rewrite history.
- `group_runs(id, group_id, root_message_id, kind ('mention'|'everyone'|'lead'|'handoff'|'council'), state ('queued'|'running'|'waiting_owner'|'done'|'failed'|'cancelled'|'interrupted'), config_json, created_at, updated_at)` — one row per dispatch, the analogue of the `delegations` ledger (`delegations.rs:1-10`), so restarts reconcile and nothing is delivered twice.
- `group_councils(id, group_id, root_message_id, task, rounds_total, round_current, target_score, state, doer_agent_id, worktree_json, …)` and `group_council_verdicts(council_id, round, agent_id, verdict, score, format_ok, session_id, message_id, created_at)`. Verdict rows are structured so the UI can draw the score movement without parsing prose; the reviewer's full text lives in its session and a short rationale in `group_messages`.
- **Each member's turn is its own `sessions` row** with `link = {"kind":"group", "groupId", "runId", "sourceMessageId", "councilRound?", "role": "member"|"lead"|"reviewer"|"doer"}` and `projectId` = the group's project. **A fresh session per dispatch (per member, per council round)** is recommended: it gives one unit of work = one Stop target, one worktree or read-only folder, one approval set, one usage record, one row in `WorkingBotsPanel`; it bounds the prompt to exactly the context block we build (no provider session accumulating every earlier group message); and it matches how `fanout.rs:1-7` gives each bot its own new conversation per prompt. (Reusing one long-lived "seat" session per member is the obvious alternative; it grows context every turn and makes "clear context" a new problem. Not recommended for v1.)

Why not "a conversation with members" (a `sessions` row as the group): a session belongs to one agent and a turn is run by that agent's provider (`sessions.rs`, `prompting.rs:144-164`); a group has a mixed-author thread, no single model, and its visible rows must survive member removal. A dedicated thread table avoids shoehorning a mixed transcript into `messages(session_id, role, …)` (`retinue-storage/src/lib.rs:3270`).

### 2.2 What a member session needs from the daemon

- `is_read_only_side` (`exec_rules.rs:67`) and the prompt guard (`prompting.rs:408`) must gain `link.kind == "group"` as owner-read-only for prompts (owner reads, stops, answers approvals, but cannot type into the member's session), **and** as excluded from `spawn_subbots` (`subbots.rs:158-160`), `message_blob` loops, and board-task writes so a group member cannot spawn side work outside the group.
- The group prompt block is built per turn, never stored, like `annotation_prompt_block` (`prompting.rs:132-142`). It tells the member: which group, its preset/purpose, the owner's standing instructions, the project, the roster, the thread window/digest, the exact task, and how to reply (`(pass)` or silence, structured verdict for a reviewer, the handoff tool for the lead).
- Group sessions are woken by a group message: depth > 0 for the Full-access clamp (`subbots.rs:125-132`, `owner_computer.rs:715`). See edge case A22.
- New RPCs (`group.list`, `group.get`, `group.create`, `group.update`, `group.members.add/remove`, `group.lead.set`, `group.send`, `group.announce`, `group.suggestion.decide`, `group.council.start/stop/resume`, `group.archive`, `group.delete`) and a content-free `group.changed {groupId}` event (thread text is read through `group.get`, paged like `session.get`, so remote redaction windows apply). Every one gets a `tiers.json` row and an `agent_actions.json` row (parity tests enforce both).

---

## 3. Turn-taking design

### 3.1 Parsing mentions

Reuse the existing mention rules (`mentionedAgents` `teamSelectors.ts:290-301`, `splitMentions` `:316-340`): longest name first, case-insensitive, matched at a word boundary, never inside an email. Match against **the group's current members only**. Add one reserved token, **`@everyone`** (always broadcast; an employee literally named "Everyone" must be renamed to be mentionable — the composer warns when the owner creates that name).

Precedence for one owner message:

| The message has | Who runs |
|---|---|
| one or more valid mentions of current members | **Only the named members**, in parallel (bounded, see 3.3). The lead does not run unless named. |
| `@everyone` (with or without named mentions) | **Every current member once** (deduped by agent id); named mentions are not double-dispatched. |
| invalid mention(s) and no valid one | The invalid mention is shown as a notice; the message is then treated as unaddressed → **lead**. |
| no mention at all | **The lead** (see 3.2). |

An owner's **announcement** is a separate flag on `group.send` (`announcement: true`): it pins to the group header and enters every member's brief, and **never starts a turn by itself** — turning the announcement into answers requires mentioning someone or the lead. Only the owner at the desktop may announce.

### 3.2 A message with no mention: options and recommendation

| Option | What it is | Cost / risk | Verdict |
|---|---|---|---|
| A. Owner must mention | No automatic routing; a message with no mention is refused. | Cheapest and loop-free, but not "talked to in natural language". | Reject as the default. |
| B. **Lead moderator** (an employee member marked as the group's lead; the CEO may be the lead if it is a member) | The message is sent to the lead with the roster and thread. The lead either (i) replies with the answer (its plain final reply IS the group's answer), (ii) calls a structured **handoff** tool `group_handoff {to:[names], brief, reportBack?}`, or (iii) calls **`suggest_member {agentId, reason}`** to suggest adding a hired employee who is not in the group (a chip with Add / Dismiss; never auto-added). | One extra turn per unaddressed message; needs strict validation of handoffs/suggestions. | **Recommend.** |
| C. CEO always routes | Every unaddressed message goes to the CEO via `message_blob`. | Needs a CEO, runs in the CEO's own conversation (context mixing, Full access exposure), and only relays routed work; the group is a thin alias for the CEO. | Reject. |
| D. First available member / round-robin | A member claims the message. | Unpredictable who answers; no ownership. | Reject. |

**Recommendation: Option B, with these rules:**

- **A group always has a lead** (one member, changed only to another current member). Creation requires selecting one (the preset proposes one; the CEO is proposed when it is added as a member). Removing the lead requires choosing a successor first; if an employee who is the lead is archived, the group enters a visible **"Choose a lead"** state in which unaddressed messages are kept in the thread with a notice and nothing runs (never dropped, never silently routed elsewhere).
- **Handoff is bounded**: `group_handoff` validates target membership and refuses self and unknown targets with the roster list (mirroring `team.rs:1328-1337`). Owner message → lead turn is hop 0; handoff to members is hop 1; `reportBack: true` allows the members' replies to be folded into **one** lead summary turn (hop 2), after which the dispatch stops. At most **2 handoffs per owner message**, and no member turn ever triggers another member turn (see 3.4).
- **Suggestions never add**: `suggest_member` must name an existing, non-archived, non-hidden employee hired in no conflicting state; the chip is owner-clicked (`group.suggestion.decide`), desktop-only. If the preset wanted an employee the owner has not hired, the chip offers a **hire proposal** card (`propose_hires`, `proposals.rs:487-564`) instead.
- **The lead is told the facts it needs**: roster (names, roles, models, statuses), thread window, and that its plain reply is shown to the owner as the group's answer.

### 3.3 `@everyone`: parallel or in turn?

**Recommendation: parallel, with a wave cap of 4 (the global default limit, `exec_rules.rs:69-70`), rest queued with a visible `queued — slots full` state.** Rationale: `@everyone` is normally a question to everyone (answers compared side by side, like `fanout.rs`), so parallel is the expected behaviour and faster. Two safeguards:

- The composer shows a chip before sending: **"Sends to N employees"** (and for a write-capable dispatch, which copy each edits).
- **Write isolation**: if the group is on a git repo, each `@everyone` member that may edit runs in its own task copy (the same `prepare_worktree_attempt` path, `team.rs:1414-1427`, and `fan_out`'s `worktrees` option, `fanout.rs:106-109`); in a non-git project, a write-capable dispatch is serialized under one write lock for that group so two members cannot edit the same file at once. Read-only questions run in the shared project folder.
- Members are asked to reply `(pass)` when they have nothing to add (`team.rs:708` already teaches this); a `(pass)` reply posts no thread message (the fold shows "nothing to add").

### 3.4 Ordering replies when several run at once; keeping steps out of the thread

- **Fold first, then rows.** Each dispatch posts one fold under the triggering owner message — the `DelegationGroup` pattern (`DelegationGroup.tsx:141-152`): one row per member in **roster order** with live states (Queued, Working, Waiting for you, Done, Failed, Timed out, Stopped), model, elapsed, Stop and Open. The fold is the stable order.
- **Thread rows arrive in completion order**, each labelled with its author and a "Replying to…" link back to the triggering message and fold. Do not hold a finished answer behind a slow member; do not let a late answer reorder the fold.
- **Reasoning and tool steps stay out of the thread.** The member's session is the full record (thinking, tool rows, plan, diff). The thread receives only (a) the member's **final reply** as `group_messages` row kind `reply`, (b) the fold row, and (c) system rows (`handoff`, `suggestion`, `note`). Reachable in two places, both recommended:
  1. **In the thread**: the fold row's "Open" opens the member's session read-only, with a lineage pill like the sidebar's "Working for X" (`App.tsx:3750`) and a Back to the group.
  2. **In the sidebar**: groups appear per project with their member runs nested under the group (folded by default, "3 runs"), reusing side-row anatomy (`ConversationsPanel.tsx:214-244`). Active runs also appear in `WorkingBotsPanel` (`WorkingBotsPanel.tsx:50-70`). Group rows are never prefetched (only the group summary row is listed; a member session is hydrated only when opened, in line with `PREFETCH_CONVERSATIONS = 2`, `teamSelectors.ts:465`).
- **No member-to-member auto-wake**: a member's reply is written to the group thread only. The only things that start a turn are the owner's message (`mention`/`everyone`/`lead`), the lead's validated handoff, and the council scheduler.

### 3.5 Council rounds, scores and verdicts

**Council is a scheduled, durable run**, not a chat pattern a model improvises:

1. **Setup** (owner, desktop): either a `/council <task>` command in the composer, the preset's council defaults prefill, or the lead proposing one that the owner confirms. Setup shows: task, **reviewers 2–4** and the **doer 1** with each one's provider + model (a warning if two reviewers share the same provider+model), rounds (default 3, max 10), optional target score, and the estimate "up to N turns". Reviewers must be current members; the doer is a current member; none may be the same employee twice.
2. **Work location**: a council gets **one dedicated task copy** of the project (if git) or holds the group's write lock (if not). Reviewers never write; the doer writes only in that copy. Comparing before/after is `worktree.rs::inspect` / `repository.rs` diffs between rounds, never the model's word.
3. **Round r**: (a) all reviewers look at the same settled state **in parallel**, each in its own **fresh, read-only-pinned session** (a read-only `ModePin` like `subbots.rs:125-132`: edit/write tool calls are refused at the daemon gate). Each must answer in a strict shape: `{"verdict":"keep"|"revise"|"reject","score":0-100,"reasons":[...]}`; the daemon parses it, and an unparsable answer is recorded as **unscored**, never coerced into a number. (b) If at least one reviewer says revise/reject and the quorum is met, the doer runs **after** reviewers settle/time out, in its own session, with the combined reasons, and works in the council copy. (c) The daemon inspects the copy: "No change made" stops the council rather than burning rounds. (d) A round divider is written with the scores and the diff stat.
4. **Stop rules** (the honest ones): `round == rounds_total`; mean score of scored reviewers ≥ target (if a target was set); every reviewer says `keep`/`reject` with no change requested; **two consecutive rounds with no improvement**; the doer changed nothing; quorum lost and not restored; the owner stops; daemon restarted (state `interrupted`).
5. **Display in the thread**: a council card at the top showing task, members/models, round `2 of 3`, and state; per round a divider ("Round 1", "Round 2") containing each reviewer's verdict row (verdict word, reviewer's score, one-line rationale, a fold to its session) and one change row (doer, files changed, +/− lines, branch) when the doer ran; a **before → after** strip between rounds ("62 → 78", mean of scored reviewers, unscored counted); and one end card: which stop rule fired, final per-reviewer scores, final diff summary, and the **merge card** (always a card, `proposals.rs:344`). Never show an average across different rubrics unless the same rubric text was put in every reviewer prompt; always show each reviewer's number and the count of unscored ones.
6. **Quorum and timeouts**: per-reviewer turn deadline and per-round deadline (reusing the quiet/stall watchdog concept, `ui/turnQuiet.ts` `QUIET_AFTER_MS = 3 min`). A reviewer still running at the round deadline is marked **Timed out**; the round proceeds only if **at least 2 scored verdicts** (or all configured reviewers when fewer than 2 exist — a one-reviewer council is allowed only with a confirmation). A reviewer that failed, is `limited` or has an unusable runtime is marked unavailable with the plain reason; Retinue never substitutes a different model silently. A late answer is shown as post-round information and never changes the round's decision.
7. **No budgets.** Budgets are retired (`invariants.md`, "Budgets are retired"). Council caps are **rounds, turns per round and wall-clock deadlines**; token usage per reviewer/round is read from `usage_events` and shown, and an optional "stop after N tokens" is a *stop rule of this run*, not a money budget policy.

---

## 4. Shared context and cost

### 4.1 What a member sees

**Recommendation: a built per-turn context block — "brief + window + digest" — never the whole thread, no model-written summary in v1.**

- **Group brief (always):** group name, preset name/purpose, the owner's standing instructions for the group, project name (never the path on remote), roster (name, role, model, lead marker), and the announcement pins.
- **Thread window (default):** the last **40 thread messages or 16,000 characters, whichever comes first**, including each author's display name and the triggering message in full. Messages between the member's last turn and now are always included.
- **Digest of older messages (deterministic, no model call):** one line per omitted message: `seq · date · author · first 160 chars`. That is cheap, lossless about who said what, and cannot fabricate. A model-written summary of old thread parts can be a later opt-in setting; not v1.
- **The task:** the owner's message, the lead's brief on handoff, or the reviewer/doer instructions. A handoff brief must be self-contained (the `BRIEF_LINES` rules already used by `message_blob`, `team.rs:26-...`, `:680`).
- **Never included:** any other group's messages, any other project's paths, any member session's tool rows/thinking, the owner's private notes, vault values.

### 4.2 What each turn costs

Each member turn is its own fresh provider session, so its prompt is every token we send, every time:

`Retinue's normal instructions` (`runtime_instructions_in` `<retinue_team>` block, `team.rs:619-734`) + `the group brief + window/digest` (sized by 4.1) + `the task` + `the provider's own context handling`.

The main costs of a group are (a) the system prompt repeated per member turn, (b) the window repeated per member per message, (c) `@everyone` multiplying both by the member count, (d) council multiplying by reviewers × rounds + doer turns. Controls: the 4.1 caps, the wave cap of 4, the composer's "Sends to N employees" chip, the council's "up to N turns" confirmation, and per-dispatch/per-round token totals **measured** from the provider-reported `usage_events` (not estimated). This lane did not run a provider, so it reports the components and no measured token numbers.

### 4.3 How a late joiner catches up

On `group.members.add`, the new member gets the group brief + the digest of **every** earlier thread message (not only its own gap) + the last window. It receives no turns for old messages; a system line "X joined the group" is posted. The first time it is mentioned or chosen by the lead, it is already caught up. A member who was removed and re-added keeps no seat state (fresh sessions), so nothing stale survives.

### 4.4 Files and task copies in one project

- All member sessions are stamped with **the group's `projectId` and folder**; the member's default/last project is ignored (`default_conversation_project`, `team.rs:1929-1934`, is not used for group sessions).
- **Read/review turns** read the project folder in place (read-only pin enforced for reviewers).
- **Write turns**: never two writers in the same folder at once. With git: each parallel write turn (an `@everyone` that may edit, a council doer, a direct edit task) gets its own task copy through the existing worktree path (`team.rs:1414-1427`, `worktree.rs`). Without git: the group holds a write lock, so one write turn at a time; others show "Waiting for the current change to finish".
- **Council**: one dedicated copy for the whole council; reviewers read it between the doer's turns; at the end, one merge card (or auto-merge when the owner enabled it for that repo, `proposals.rs:1159-1188`).
- **The project is the wall**: a group cannot point a member at another folder; `group.create`/`group.update` validate the project folder exists; if it vanishes, dispatches refuse with a plain sentence and nothing runs.

---

## 5. Edge cases, ranked

### 5.1 Top 10 by risk (the ones to design first)

| Rank | Case | Risk | Rule |
|---|---|---|---|
| 1 | Members answering each other in a loop | High | A member reply is written to the thread only; it never wakes another member. Only the owner, a validated lead handoff, or the council scheduler starts turns. Hop depth ≤ 2 handoffs per owner message; same sender→target→text once per message (dedupe key pattern, `team.rs:1217-1226`); 6-hop global guard stays. |
| 2 | Full access (CEO or any member) inside a group | High | Group turns are teammate-woken (depth > 0): `bypass` is clamped to `auto` (`subbots.rs:125-132`), group sessions never qualify for `full_access_applies` (`proposals.rs:339-348`), and merges/hire cards always stay cards (`:344`). The owner's Full access switch is per conversation, never per group. |
| 3 | Two members editing the same file | High | One writer at a time per task: git → per-writer task copies via `worktree.rs`; non-git → group write lock; reviewers are read-only pinned and their edits refused. |
| 4 | Council on a down / rate-limited / limited reviewer, or a slow member holding up the round | High | A reviewer that failed/limited/timed out is marked unavailable with its plain reason; round proceeds only on quorum (≥ 2 scored verdicts, or all configured when fewer); per-reviewer and per-round deadlines; late replies shown post-round and never change the decision; no silent model substitution. |
| 5 | Context leaking across projects | High | Group's `project_id` immutable; context builder reads only that group's `group_messages`; every member session is fresh and stamped with the group's project folder; deleting a project archives its groups read-only instead of moving them; a test asserts group A's prompt never contains group B's text. |
| 6 | Group in an automation | High | Automations may send to a group; every member turn is unattended (never `bypass`, `exec_rules.rs:68`, `automations.rs:89-90`), mentions/lead only, `@everyone` needs the automation's own per-run cap, and council is refused (it edits and multiplies turns; needs the owner). |
| 7 | Phone and Remote tiers | High | Explicit `tiers.json` rows + parity test: `group.list`/`group.get` viewer, `group.send` chat; create/update/membership/lead/preset/suggestions/council/announce/archive/delete `never`; thread content read via paged `group.get`; `group.changed` carries ids/counts only; no push text. |
| 8 | Removing a member mid-turn (or the lead, or archiving/purging one) | High | Removing the lead requires a successor first; removing a working member asks "Remove and stop / Remove, let it finish / Cancel"; an in-flight reply from a removed member still lands labelled "former member"; archived/purged members are skipped with a notice; purge keeps thread text with an author snapshot. |
| 9 | Restart mid-dispatch or mid-council | High | Durable `group_runs` / `group_councils`: runs in flight become `interrupted` ("Retinue restarted while this was working", like `delegations.rs:17`), never auto-retried; a council is never auto-resumed — the owner chooses Resume or Stop, the copy is preserved. |
| 10 | Approval cards from several members at once / `ask_user` in a member run | High | Each card is anchored to its member run in the group thread and answered individually through `permission.reply` for that session; no blanket approve-all; a waiting card holds only that member (the council doer holds the round and shows the card inline); a member's `ask_user` question and answer stay in its session, only its final reply reaches the thread. |

### 5.2 Full register (70 cases)

Risk: **H** = can lose work, spend a lot, leak across projects, or breach a standing rule; **M** = visible failure or confusion; **L** = polish. Every rule is a proposal unless it cites existing code.

#### A. Turn-taking and loops

| # | Case | Risk | Proposed rule |
|---|---|---|---|
| A1 | Members answer each other in a loop | H | Member reply → thread only; no member wake from replies; lead handoff validated; ≤ 2 handoffs per owner message; dedupe per sender→target→text; global 6-hop depth unchanged. |
| A2 | `@everyone` on "hi" / trivial message spends many turns | M | Composer shows "Sends to N employees" before send; members reply `(pass)` when they have nothing to add and `(pass)` posts nothing (`team.rs:708`); wave cap 4; the owner can cancel. |
| A3 | Mention of someone not in the group | M | Never auto-add: inline notice "Not in this group: X" + "Add X" if X is a hired, non-archived employee; strip invalid mentions; if no valid mention remains, treat as unaddressed → lead. Unknown name → "No employee named X". |
| A4 | Mention of an archived or hidden member | M | Skip with a notice; member row shows "Archived"; never start their turn (same refusal family as `team.rs:1333-1335`, `:1347-1349`). |
| A5 | Mention parsing ambiguity (`@Ada` vs `@Ada Lovelace`, email-like text, member named "Everyone") | L | Longest-name first at a word boundary (`splitMentions`, `teamSelectors.ts:316-340`); `@everyone` is always reserved; creating an employee named "Everyone" warns it cannot be mentioned by name. |
| A6 | No mention, group has no lead | H | No dispatch; message stays in thread with a "This group has no lead — Choose a lead or @mention someone" notice and a button. Creation requires a lead; removing the lead requires choosing a successor first. |
| A7 | Lead hands off to itself or a non-member | L | Handoff tool validates membership; self/unknown refused with the roster (mirror `team.rs:1328-1337`); lead may `suggest_member` instead. |
| A8 | Lead handoff ping-pong (lead → member → lead asks again) | M | `reportBack` allows exactly one lead summary turn (hop 2) per owner message, then the dispatch ends; a member reply never re-enters the lead unless this dispatch's handoff asked for it. |
| A9 | Two owner messages while a dispatch runs | M | Each message is its own dispatch; fresh sessions mean the second lead turn runs normally with the first message in its window; heavy dispatches queue behind the group's concurrency (1 lead + members, wave cap 4) with a visible Waiting state (`team.rs:1685-1702` pattern). |
| A10 | Owner stops a member or the whole group mid-run | M | Stop cancels that member's session turn and marks its run stopped ("Stopped by owner"); "Stop all" cancels every active run and queued dispatch in the group (mirror `delegation.cancelGroup`, `DelegationGroup.tsx:122-130`; `tiers.json:2000-2005`); a pending lead summary is skipped; nothing is retried. |
| A11 | A mention + `@everyone` in one message | L | `@everyone` wins; dedupe by agent id so nobody runs twice. |
| A12 | Owner sends the same message twice / retry after reconnect | M | `clientMessageId` idempotency as for prompts (`prompting.rs:166-175`); a retry returns the existing dispatch and starts no new turns. |
| A13 | A member's reply is chatty filler or repeats the question | L | Member instructions say: answer only what was asked, results first; the lead's summary is what the owner reads on a handoff; no retry. |

#### B. Council

| # | Case | Risk | Rule |
|---|---|---|---|
| B1 | Reviewer provider down, rate-limited or conversation `limited` | H | Mark reviewer "Unavailable: <plain reason>"; round proceeds only on quorum (≥ 2 scored verdicts, or all configured if fewer than 2 exist, which needs a confirmation); never substitute a model silently; `limited` shows the reset time. |
| B2 | Slow reviewer holds up the round | H | Per-reviewer and per-round deadlines; past deadline → "Timed out", round proceeds by quorum; a late verdict is shown post-round and never changes the round. |
| B3 | Two council members edit the same file | H | Reviewers are read-only pinned (edits refused at the daemon gate); only the doer writes, and only in the council's own task copy; reviewers run only on a settled state. |
| B4 | Reviewer tries to edit files anyway | M | Read-only `ModePin` refuses edit/write tool calls; the refusal stays in that reviewer's session, not the thread. |
| B5 | Doer changes nothing | M | After the doer's turn the daemon inspects the copy (`worktree.rs:284-298`); zero changed files → "No change made", council stops with that reason. |
| B6 | Council converges early or never improves | L | Stop rules: target reached, all `keep`/no change requested, two consecutive rounds with no improvement, max rounds, doer no change, owner stop, restart. End card names the rule that fired. |
| B7 | Reviewer score missing, non-numeric or wrong format | M | Strict parser: unparsable → `unscored`, never coerced; means count only scored reviewers and always state "N scored, M unscored"; show each reviewer's number; no cross-model average unless every prompt carried the same rubric. |
| B8 | Two reviewers use the same model | L | Setup shows each model and warns when provider+model repeats; the owner may proceed; recorded on the council. |
| B9 | Council ends with the target unreached | L | End card says "Ended after N rounds; score X, target Y not reached"; the copy stays; the merge card is still a card. |
| B10 | Owner stops a council mid-round | M | Active turns cancelled; council `stopped_by_owner` at round r; partial copy kept; no merge card on a stop; the owner can still inspect the copy or abandon it. |
| B11 | Council inside an automation or task run | H | Refused with a plain note; automations may message a group but never start a council (unattended work is clamped, `exec_rules.rs:68`, `automations.rs:89-90`). |
| B12 | Council token/turn cost explodes | H | Hard bounds: reviewers 2–4, rounds default 3 max 10, per-reviewer and per-round deadlines, window caps (4.1), the composer's "up to N turns" confirmation; token totals per round shown from `usage_events`; an optional stop-after-N-tokens rule for the run (not a budget — budgets are retired). |
| B13 | Council with the doer also being a reviewer | M | Roles are disjoint: the doer is not a reviewer in the same council; the setup picker enforces it. |
| B14 | Council task needs a file outside the project | L | The council copy is the project only; the doer cannot reach outside the project folder under any normal write path — errors are reported as the doer's error row. |
| B15 | Reviewer quorum lost mid-council (two reviewers unavailable) | M | The council pauses with "Quorum lost — Retry unavailable / End council"; it does not continue with one verdict as if it were the council. |
| B16 | Restart while a council runs | H | Council state becomes `interrupted`; owner chooses Resume (continues the current round with fresh sessions and the previous verdicts in the prompt) or Stop; never auto-resumed, never auto-spent. |

#### C. Access, approvals, safety

| # | Case | Risk | Rule |
|---|---|---|---|
| C1 | CEO's Full access inside a group | H | Clamped: group turns are teammate-woken → `auto` at most (`subbots.rs:130`); `full_access_applies` (`proposals.rs:343-348`) must also require `link.kind != "group"`; merge and hire cards stay cards; the CEO's own conversation mode is untouched. |
| C2 | Approvals from several members at once | H | One card per member run, anchored in the group thread; each answered individually via `permission.reply` with its sessionId; group row and bell show "N waiting for you" (`App.tsx:3649`); no approve-all; a waiting member holds only its own turn. |
| C3 | A member asks the owner a question (`ask_user`) | M | Question card anchored to that run, also in `NeedsYou`; the answer goes to that member's session only (existing `QuestionAnswer` origin, `prompting.rs:152`); only the member's final reply is posted to the thread. |
| C4 | Member archived, locked, removed runtime or removed provider | M | Validated before dispatch (`unavailable_runtime` `team.rs:1231-1246`, locked `:1350-1352`); a per-member error row; the rest of `@everyone` proceeds; council quorum applies. |
| C5 | A member's default project differs from the group's project | M | Group project always wins; member sessions are stamped with `groupId` + group `projectId` and folder; member's default/last project ignored (`team.rs:1490-1505` not used). |
| C6 | Context leak between projects | H | See rank 5: immutable project, own-thread-only builder, fresh sessions, project-delete archives groups, test asserting no cross-group text in a prompt. |
| C7 | An employee in many groups | M | Membership is per group; sessions are per (group, dispatch), so groups share no session, provider thread or context; global concurrency (default 4) bounds total work; the employee's page lists its groups. |
| C8 | Group in an automation | H | Unattended member turns (never `bypass`), mentions/lead only, automation-level cap on members per run, council refused, `(pass)` stays quiet, the group header shows "Automated by <schedule>". |
| C9 | Group reached from Telegram/WhatsApp | M | Chat channels stay CEO-only (groups never reach the CEO, `channels.rs:869`); v1 exposes no group via channels. |
| C10 | Phone and Remote tiers | H | See rank 7. Reads viewer; `group.send` chat and mention/no-mention only from a phone (`@everyone` and announcements refused from a device); every management and council method `never`; events content-free. |
| C11 | A group member turn uses the owner's computer, vault or connectors | H | Unchanged rules: `owner_*`/`computer_*` refuse a teammate-woken turn (`owner_computer.rs:715` depth > 0) and need a live grant; vault use stays a per-use card; connectors follow the employee's own permissions. |
| C12 | A group member spawns sub-bots or messages other bots (`spawn_subbots`, `message_blob`) | M | Refused from `link.kind == "group"` (extend `subbots.rs:158-160` and the side-conversation tool checks); members work in the group; the lead's handoff tool is the only routing. |
| C13 | Outside agents (Retinue MCP, `retinue_actions`) calling `group.*` | M | Start **excluded** in `agent_actions.json` (maybe read-only `group.list`/`group.get` later); a bot creating groups or councils is a new loop/egress surface, so not in v1. |
| C14 | A member session shows in the sidebar as if the owner could type into it | L | Read-only for prompts like a side conversation (`exec_rules.rs:67`, `prompting.rs:408`); the composer explains "This is X's work for the Design group"; only the group thread accepts messages. |
| C15 | Secrets or paths in a group thread reach a device or push | H | `group.changed` carries ids/counts only; no message text in push (existing rule); thread text only via paged `group.get` under the device's tier and redaction; thinking dropped by `remote/policy.rs`. |
| C16 | Member pastes huge output into its reply | L | Thread row caps the stored reply (e.g. 64 KB, consistent with `clip_body` caps); overflow stays in the member session with "Open the full reply". |

#### D. Membership and lifecycle

| # | Case | Risk | Rule |
|---|---|---|---|
| D1 | Removing a member mid-turn | H | Remove dialog: "X is working — Stop and remove / Let it finish and remove / Cancel". In-flight reply still lands, labelled "Former member"; future mentions and `@everyone` exclude it; removed member cannot be re-mentioned without re-adding. |
| D2 | Removing the lead | M | Requires choosing a successor member first; otherwise refuse with the rule (no leadless group). |
| D3 | Archiving or purging an employee member | H | Archive: membership kept, shows "Archived", skipped in dispatch; if lead → group enters "Choose a lead". Purge (`agent.purge`): thread rows keep an author snapshot (name, art) with `author_agent_id` nulled, memberships deleted; the purge confirm text names groups. |
| D4 | Deleting or archiving a group | M | Archive: hidden, dispatches refused, history and member sessions kept. Delete: permanent-deletion confirm (13 Dec amendment) naming thread, runs, memberships and any unmerged council copy; running turns must be stopped first; member sessions are kept as project conversations, never silently deleted. |
| D5 | Group created from a preset with employees not hired yet | M | Preset seeds name, purpose, suggested roles (from the 7 departments), lead role and council defaults; matching existing employees are suggested for the owner to tick; missing ones are **hire proposal** cards (`propose_hires`), never auto-hires. |
| D6 | Creating a group with zero members, or one member | L | Zero members: a draft, composer disabled ("Add members to start talking"), presets fill suggestions. One member: same as a direct chat with that employee; `@everyone` is just that member. |
| D7 | Member added late | L | Catch-up per 4.3; no turns for old messages; "X joined the group" system line. |
| D8 | Deleting the group's project | H | The project's groups are archived read-only with a notice; history stays; nothing is moved to another project silently. |
| D9 | Group renamed or two groups share a name in one project | L | Names unique per project; rename is a system line in the thread ("Renamed from …"); `@` mentions name employees, not groups (addressing is by opening the group). |
| D10 | Same preset applied twice in one project | L | Allowed (e.g. "Design" and "Design 2"), or reject with the existing group named; names unique per project. |
| D11 | Owner edits the preset's instructions after members joined | L | The group stores its own copy of instructions; edits affect future turns (included in the next brief), never rewrite past messages; a system line notes the change. |
| D12 | Council copy left over after the council ends | M | Merge card (or auto-merge) owns its life; a stopped/interrupted council keeps the copy until the owner merges, discards or it lands on the abandoned list (`worktree_cleanup.rs`, codebase map). |

#### E. State, cost, notifications, UI

| # | Case | Risk | Rule |
|---|---|---|---|
| E1 | Restart mid-dispatch | H | Durable `group_runs`; in-flight → `interrupted`, never auto-retried; queued-but-unstarted dispatches resume; owner sees "Retinue restarted while this was working." |
| E2 | Member is busy in its own main conversation | M | Each dispatch is its own session; no per-bot cap exists (`exec_rules.rs:62`); only the global limit applies; the fold row shows `queued — slots full` (`team.rs:1445-1449`). |
| E3 | Global slots full when a dispatch starts | M | Queued with visible `queueReason`; drained when a slot frees (`team.rs:1872`, `:1875`); the owner can Stop a queued run. |
| E4 | Member's turn ends empty (no reply, no tools) | M | One bounded continuation **only when the member was directly asked** (mention or lead handoff); reviewers never continued (validator handles malformed); the setting `turns.continueEmpty` still applies; the notice appears in the fold, not the thread. |
| E5 | A member hits its usage limit | M | Fold row `Limited` with the reset time; its pending message waits for the reset (`queue.rs:510-530`) or the owner stops it; `@everyone` continues with the others; council quorum decides. |
| E6 | Notifications from a busy group | H | One alert per dispatch/council state change, never per member reply; `should_alert` gates it (`attention.rs:114-123`): suppressed when the group is focused, routine silent while typing, a snoozed group quiet until an approval/failure/council end; push names the group and a count only. |
| E7 | Snoozing a group | L | `group.snooze` reusing the session-snooze semantics (`attention.rs:125-145`): routine quiet; the first approval, question, failure or council end wakes it. |
| E8 | Companion | M | Companion can open a group thread, send a message (same rules), see the fold, answer approvals and stop runs; its group list shows unread/needs-you; council setup and verdict detail open in the main window with a status line in the companion. |
| E9 | Sidebar ordering and prefetch cost | M | Group rows are grouped per project with member runs folded under the group; only the group summary row is listed; a member session hydrates only when opened (consistent with `PREFETCH_CONVERSATIONS = 2`, `teamSelectors.ts:465`). |
| E10 | Group thread grows unbounded, read cost rises | M | `group.get` is paged like `session.get {page}` (bounded read, invariants "bounded conversation read"); context uses window + digest; the full thread is never sent to a member. |
| E11 | Token accounting is invisible or overstated | M | Show **measured** per-turn and per-round tokens from `usage_events`; unknown prices stay unknown (existing rule); never present a token total as money; no budget claims. |
| E12 | Two dispatches edit the same non-git project at once | H | One group write lock for non-git projects; the second dispatch waits with a visible reason; a council holds the lock for its duration. |
| E13 | The owner mentions a group's lead and `@everyone` while a council runs | M | The council copy is locked by the council; other dispatches answer normally but any write dispatch is told it will run in a new copy / wait; never writes into the council copy. |

*Register count: A1–A13 (13) + B1–B16 (16) + C1–C16 (16) + D1–D12 (12) + E1–E13 (13) = 70 cases. The IDs are stable for the demo and the report.*

---

## 6. What the web-demo mock should show

The preview harness is the owner's click-through before any backend: fixtures live in `apps/desktop/src/preview/` (`fixtureBridge.ts` mirrors `tauri.ts` exports; `demoRegistry.ts:6-41` holds every demo entry with a `url`, optional `steps`, and `errorCode`; `demoCoverage.test.ts:28-...` fails when a live error code or an RPC has no demo entry; `fixtureBridge.ts:2562` shows how a fixture refuses a side-conversation write; the Demo badge is `productionFrame.css:37-39` and the menu `demoMenu.ts`). Every new group RPC the mock answers should have a stub in `fixtureBridge.ts` (or a new `fixtureGroups.ts`), and every state below should be one `demoRegistry.ts` entry, so the badge/menu covers it.

### 6.1 Screens and states

| Area | Mock screen / state | What the owner clicks and sees |
|---|---|---|
| **Sidebar** | Groups section per project; a group row (preset badge, name, member faces, lead star, unread or "Needs you" dot, "Working 2", "Council 2/3"); expanded row listing member runs folded under the group; empty state ("No groups yet — New group"); a project with groups next to the bot tree | Select a group → group thread; select a run → member session read-only with back-to-group; confirm side conversations still nest as today (`ConversationsPanel.tsx:214-244`). |
| **Create from preset** | New group dialog: preset cards (Design, Review, plus presets matched to Retinue's 7 departments), each with purpose, suggested roles, proposed lead, council defaults; project picker (prefilled and then shown locked "This group works in #Project"); member picker (hired employees, searchable, roles/models shown); suggested employees pre-ticked; "Create group" | Click preset → fields fill; create → lands in the new group's thread with a "Group created" system line. Variants: preset wants employees not hired yet (shows hire proposal cards with "Hire all", `proposals.rs:484-564` flow); no employees at all (hire card only). |
| **Group header** | Name, preset tag, `#Project` chip, lead star + faces, "N members", council button, announcement pin strip, menu (Snooze, Archive, Delete, Members) | Click members → sheet to add/remove and change lead (lead removal requires choosing a successor in the same sheet). |
| **Message with a mention** | Owner message `@Wolfie polish the empty state`; "Sends to 1 employee" chip; fold "Asked Wolfie" with a live row; Wolfie's reply arrives; fold expands (status, model, elapsed, Stop, Open) | Click Open → Wolfie's member session read-only: tool steps, thinking, plan unchanged from today's UI; back returns to the group. |
| **`@everyone`** | Composer `@everyone is the pricing page clear?` with the "Sends to 4 employees" chip; one fold "Answers from 4 employees" filling in roster order; one member replies `(pass)` and shows "nothing to add" in the fold only; top-level replies arrive in completion order each with "Replying to…" | Expand fold, stop one member (confirm), watch the others continue; `@everyone` on a trivial "hi" demo shows the same chip and a quiet `(pass)` result. |
| **No mention → lead** | Three variants: (1) lead answers directly; (2) lead hands off: "Lead handed this to Ada" row → Ada's reply → lead's one-line summary; (3) lead suggests: chip "Nova isn't in this group yet — Add Nova / Dismiss" with Add → "Nova joined the group" system line | Click Add; dismiss; expand the lead's row to Open its session. |
| **Mention a non-member** | `@Nova` where Nova is hired but not in the group → inline notice with "Add Nova" and "Ask lead instead"; unknown `@Nobody` → "No employee named Nobody" | Clicking Add adds Nova (with late-join catch-up note in the system line). |
| **No lead / empty group** | "This group has no lead — Choose a lead or @mention someone" banner above the kept owner message; empty-group draft with disabled composer "Add members to start talking" | Choose lead opens the member sheet. |
| **Member work opened from the thread** | Read-only member session with "Working for Design group" lineage pill, unchanged tool rows / thinking / plan, approval card answered inline in the group thread and reflected there | Approve from the group thread; the member continues and its reply lands in the thread. |
| **Council setup** | Dialog: task, reviewers (models shown, warning when two share a model), doer picker (not a reviewer), rounds (3, max 10), optional target score, "up to N turns" line | Start → council card in the thread. |
| **Council running** | Council card "Round 2 of 3": round 1 divider; three reviewer verdict cards (verdict word, 0–100 score, one-line reason, model, fold); doer change card (files, +/− lines, branch); "Before → After 62 → 78 (mean of 3 scored)"; round 2 in progress with one reviewer "Working…"; Stop council | Expand each reviewer's fold to its session; Stop asks to confirm. |
| **Council end states** | (a) Target reached / all keep → final card + merge card (stays a card); (b) max rounds, target not reached; (c) stalled two rounds; (d) stopped by owner; (e) interrupted by restart ("Resume council / Stop", copy preserved); (f) quorum lost pause; (g) one reviewer scored, two unscored ("1 scored, 2 unscored", no fake average) | Each state is its own demo entry so the owner can see the exact words. |
| **Companion mock** | Companion with a group chip and compact thread: owner message, lead reply, fold summary, one approval card, "Open council in main window" | Send from the companion; answer the approval; stop a member. |
| **Errors** (each a demo entry with `errorCode` where one applies) | Member provider down / rate-limited / usage-limited with reset time; archived member; locked employee; missing runtime; project folder missing; slots full queued; turn failed with plain reason; `@everyone` refused from a phone; council refused in an automation; group archived read-only; delete group with unmerged council copy; remove working member dialog; not-in-group mention; no lead | Route each through `demo-rpc-error=<method>&demo-error-code=<code>` as `demoRegistry.ts:39-41` does, so `demoCoverage.test.ts` stays green. |

---

## 7. Evidence, assumptions, open questions, and the skill update

### What is evidence (read in this checkout)

Every `path:line` above was read in this lane on 14 December 2026 at commit `70aa9dd5` (`origin/main`, fast-forwarded). The prior-art pointer for team-of-agents questions is `docs/research/deep-dive-2026-12-14/employee-ades.md` (Paperclip is the one comparable project; its sector row at `:288` lists Retinue's nine proposal kinds) and the T3 Code thread-groups line at `docs/research/deep-dive-2026-12-14/t3code.md:300`. Nothing in those was re-read beyond the cited lines.

### What is assumption or proposal (not built, not measured)

- The table names and columns in section 2.1 are a recommendation; no migration exists.
- The default numbers (window 40 messages / 16,000 characters, digest 160 chars, wave cap 4, reviewers 2–4, rounds default 3 max 10, quorum 2, per-round deadline) are proposals for the owner to tune; none was measured with a live provider.
- Token costs per turn were not measured; section 4.2 names the components only.
- "Reviewers read-only pinned" assumes a `ModePin`-style read-only gate can refuse edit/write tool calls for a session; the existing `ModePin` pins mode and plan (`sessions.rs:154-161`) but a dedicated read-only review pin is new work.
- Whether the CEO, as a group lead, keeps its profile/playbook blocks in the group prompt is an open product question (recommendation: yes for identity and playbook, no CEO routing block, and no project/board tools).
- Whether a phone at `chat` should be allowed to send `@everyone` is open (recommendation: no in v1).

### Open questions for the owner

1. Is the lead always an employee member, or may the CEO be lead-only (not counted in `@everyone`)? (Recommendation: lead is a member, the CEO is a member only if added, and is then eligible as lead.)
2. Should a group's project be truly immutable (recommended) or movable with a "start fresh thread" confirm?
3. Is a model-written topic summary for long threads wanted later, or is the deterministic digest enough for v1?
4. Should announcements be acknowledgable ("ask everyone to confirm read") or purely pinned context in v1?
5. Should council review code only, or can it review any artefact (design doc, copy) in the project folder? (The same mechanism works on any files in the project copy.)

### Proposed skill update (read-only lane: not applied)

`AGENTS.md`'s rule says a lane that learns something must update `.claude/skills/retinue-development/SKILL.md` or put the proposed text in its report. Proposed addition to `references/codebase-map.md` (after the orchestration-lanes entry) once/if groups are built:

> **Groups** (date TBD; design `docs/research/groups-2026-12-14/retinue-fit.md`): `crates/retinue-storage/src/groups.rs` (tables `groups`, `group_members`, `group_messages`, `group_runs`, `group_councils`, `group_council_verdicts`); `crates/retinue-daemon/src/groups.rs` (RPCs `group.*`, dispatch and the per-turn brief/window/digest builder); member turns are `sessions` with `link.kind == "group"` and `groupId`, owner-read-only for prompts like a side conversation (`exec_rules.rs` `is_read_only_side`); council scheduler in `groups_council.rs` (fresh reviewer sessions read-only pinned, one doer in a task copy). UI: `ui/GroupThread.tsx`, `ui/GroupFold.tsx` (reuses `DelegationGroup` anatomy), `ui/GroupCouncil.tsx`, `ui/NewGroupDialog.tsx`; preview `fixtureGroups.ts` and demo entries `groups-*`. `tiers.json`: `group.*` viewer/chat/never rows; `group.changed` content-free. Suggested session note: *"A group is not a session; a member's turn is a session."*

And a short lesson candidate for `references/lessons/daemon.md` (only if the design is implemented and bites): group member sessions must be excluded from `full_access_applies` and `spawn_subbots` the same way side conversations are, or Full access and nested delegation leak into group work.
