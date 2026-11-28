# Design: T3's orchestration model, adapted to Retinue

Read `01-t3.md` and `02-retinue-today.md` first. Every claim about existing code is cited there; this file is the proposal. **[V]** verified, **[I]** inferred or proposed.

Owner constraints that this design takes as fixed:
1. A child conversation keeps opening as its **own full screen** in place of the conversation pane (`App.tsx:2733-2739`), never in a side panel.
2. In Professional mode the employees are called **Agents**, and the CEO becomes **optional**: any conversation can be pinned as the **master orchestrator**, on any model.
3. The orchestrator asks the owner who does each part **unless** the owner said to do it themselves or a **lane preset** answers it.
4. Employees mode keeps its CEO, its playbook and its "Messaged" chip (owner, 28 October 2026).

---

# Part 1 — Sub-agents and orchestration

## 1.1 One shape for every child

Today Retinue has three ways a bot starts other work, and three on-screen shapes:

| Path | Daemon | Screen |
|---|---|---|
| `message_blob` to a teammate | side conversation + ledger row | the CEO's "Messaged" chip group |
| `assign_task` (approved) | same, after a card | same |
| `spawn_subbots` | hidden bot + side conversation + ledger row | the "Helpers" fleet |
| Claude Code's own `Agent` | activity rows with `parentToolCallId` | nested steps in the work log |

T3 solves this with one record (`OrchestrationV2Subagent`) whose `origin` is `app_owned` or `provider_native` (`orchestrationV2.ts:1038-1080`). Retinue already has the equivalent facts in the **delegation ledger**; what is missing is one *row model* and one *card*.

**Proposal.** Extend the delegation row (the DTO `delegation.list` returns and `delegation.updated` carries) and make `DelegationGroup` the single card for all three of the first three paths; Claude's native sub-agent steps stay in the work log (they are not conversations and cannot be messaged or opened).

New fields on a delegation row [I]:

| Field | Type | Source | Why |
|---|---|---|---|
| `role` | `string \| null` | new arg on `message_blob`/`spawn_subbots` entries | the lane vocabulary of Part 2 |
| `provider`, `model`, `thinking` | `string \| null` | the target bot's `runtimeId`/`model` (already in `subbot.list`) | a row must name what ran, not just who |
| `replyPreview` | `string \| null` | `team::reply_text` on the child's final turn, cut to 280 chars, whitespace collapsed | the last line T3 shows under each row |
| `progress` | `string \| null` | `doingNowFor(side session)` — already computed in the window | the live line while it runs |
| `parentKind` | `"delegation" \| "subbot"` | already implied by `targetAgentId.parentAgentId` | one card, two vocabularies |

The daemon owns `replyPreview` (the window must not infer a reply from the transcript, which it may not have loaded). `progress` stays in the window from the session it already holds [I].

## 1.2 The card, in the two modes

**Professional (new):** T3's shape, under the reply that started the run.

```
[◧ 4 subagents           1 working · 3 done      1m 16s   ⌄]
   ●  Smoke test: DeepSeek V4.1 Flash              8s   ›
      Doing well today, thanks — ready when you are.
   ●  Smoke test: Luna 6                          14s   ›
      I'm doing well, thanks—ready to help.
   ·  Smoke test: Gemini 4 Hydrogen   Running     1m 12s ›
```

- Header: `"{n} subagents"` (already the Professional title, `DelegationGroup.tsx:128`), then the bucket summary (`summarizeBuckets`, `delegations.ts:286-290`, already `"2 working · 1 done"`), then the group elapsed, then one chevron.
- The header is **dimmed to 55% when nothing is active**, as T3's is (`TimelineV2EventRow.tsx:116-121`); it keeps full contrast while anything runs or the owner has opened it.
- Row: the provider mark in a 24 px tile with a status dot in its corner (`RuntimeMark` already draws the mark; the dot takes the four status colours of `ProBadge`, `ProBadge.tsx:8`), the title (topic), the `replyPreview` (or the live `progress`, or the status word when there is neither), the elapsed time, and a chevron that opens the existing detail (brief, done goal, workspace). "Open" stays as it is: the row's own button that opens the child full screen.
- The status word moves to its own muted column and **is hidden for a completed row that has a preview** — T3 hides it too (`V2LifecycleRow.tsx:530-536`).
- The running child's line is the newest tool sentence ("Editing App.tsx"), already available from `doingNowFor` (`delegations.ts:262`).

**Employees (small delta):** the "Messaged …" chip keeps its shape and position (owner, 28 October 2026). It gains only what Part 1 fixes for both modes:
- the `replyPreview` under each row, replacing `briefPreview` in the row's *closed* state (the brief stays in the detail),
- the status word only when it is not "Done" with a preview,
- the same dimmed header when nothing is active.

**Why this is one component, not two:** `DelegationGroup` already branches on `useWorkMode()` for the art, the naming and the title; the new work is a presentational branch on the same data, so it belongs in the same file. Splitting it would duplicate the Stop, the elapsed ticker and the error handling (`DelegationGroup.tsx:54-64`, `108-116`).

## 1.3 "Waiting on N subagents", above the composer

T3's row: title, newest child's progress, elapsed, **Details**, **Stop** (`ThreadActivityBanners.tsx:198-302`).

**Proposal.** A new item in the composer's status row — `ComposerStatus` in `ui/PromptQueue.tsx`, the one status row inside the composer card (design language, "Composer and sent images") — shown when the open conversation has active delegations **and** the conversation itself is idle:

- Line: `Waiting on 2 subagents · <newest child's line>`; in Employees mode `Waiting on 2 teammates · <line>` (uses `useEntityNoun({plural:true})`).
- **Details** opens the same in-place group card (scrolls to it and expands it) — not a second popover, so there is one place with the facts.
- **Stop** is `delegation.cancelGroup` for the active rows of **this conversation** (the scoped call already exists, `DelegationGroup.tsx:118-125`), confirmed in place like the other Stop controls.
- When this row is shown, the existing slot-wait line (`App.tsx:3381`) is merged into it as `Waiting for a free slot · 2 subagents` rather than shown twice.

This reuses `useDelegations` (already mounted in `App.tsx` for the open conversation), so it costs one selector, not a new subscription [I].

## 1.4 The child's own screen

Keep the in-place full screen. Add the two things T3's child view has that Retinue's lacks:

1. **A lineage line at the top of a side conversation**: `Subagent of <parent conversation title>` (Employees: `Works for <employee name>`; T3's words are "Subagent of", `MessagesTimeline.tsx:1248-1273`) with an action that returns to the parent — today that is the Back control, unnamed. Reuse `closeSideConversation` (`App.tsx:2741-2749`). Never a divider that scrolls with the transcript: a fixed line under the conversation header.
2. **The child's own model and effort** in the composer's existing model pill. It is already there (a side conversation is an ordinary conversation); nothing to build, but the lineage line must not push it out of the header at narrow widths (check at 1000 px, the app's minimum).

Do **not** add T3's read-only bar: Retinue's children are always messageable, which is deliberate (`team.rs:567`).

## 1.5 What this part does not do

- No run tree, no node graph, no `parentNodeId`: Retinue's parent is a conversation, not a run, and the depth guard (`MAX_DEPTH`, `team.rs:1130-1131`) is enough.
- No "N of M delegated tasks finished: names" message injected into the conversation. Retinue's parent is a bot's turn; the same information is the card's status line and, for the owner, the batch line belongs in the reply the parent writes. `[I]` — this is a judgement call, flagged as the first thing an owner might overrule.
- No polling and no new wait tool: `message_blob` already returns at once and wakes the parent when the reply lands (`delegations.rs:54-69`).

---

# Part 2 — The orchestrator

## 2.1 Concept

An **orchestrator** is a conversation-level role, not a new kind of bot:

- Any **main** conversation (not a side conversation: `link.kind != "side"`) can be **pinned** as the master orchestrator, on whatever model it already runs.
- A pinned conversation gets an orchestrator block in its system prompt instead of — in Professional mode only — any CEO-shaped instruction.
- Its tools are the ones a bot already has: `list_blobs`, `list_models`, `message_blob`, `spawn_subbots`, `ask_user`, plus a new read `assignments_preview` only if the prompt needs it (it does not; see 2.4).
- In **Employees mode** the CEO is unchanged and is itself a valid orchestrator conversation: pinning the CEO adds nothing (its prompt already asks before it delegates), so the pin's menu is hidden there and lanes are optional for the CEO.
- In **Professional mode** the CEO is optional. With a CEO, it is one agent among others. Without one, a pinned conversation is how work gets routed. The CEO setup card (`App.tsx:3230`) must stop being shown in Professional mode; instead, the empty conversation offers "Pin this chat as the orchestrator" [I].

## 2.2 Lane presets: the data model

**Recommendation: one global list, with a per-project override, and no per-conversation copy.** Reasons:

- The daemon must read the mapping to write the prompt, and Professional mode is window-only state (`workMode.ts:5-21`), so the mapping cannot live in `localStorage` [V].
- Per conversation would mean re-entering the mapping for every new chat, and two chats in one project drifting apart. The **pin** is the per-conversation thing; the mapping is a team decision.
- Per project is where it earns its keep: a Rust service has no mobile lane, a Flutter app has no "database migrations" lane. The project override is a small, validated object on a record that already has one (`projects.overrides_json`, and two keys are already stored-only and refused by the public validator: `trustedSharedHash` and `icon`, codebase map Phase 1).

Shape (a setting, `orchestrator.lanes`, validated like `shortcuts.bindings` in `crates/retinue-storage/src/lib.rs:2256-2289`):

```json
{
  "version": 1,
  "lanes": [
    { "id": "implementation", "label": "Implementation", "agentId": null,
      "runtimeId": "rt_codex_1a2b", "provider": "codex", "model": "gpt-6-luna", "thinking": "high" },
    { "id": "research", "label": "Research", "agentId": "ag_grey", "runtimeId": null,
      "provider": null, "model": null, "thinking": null },
    { "id": "frontend", "label": "Frontend", "agentId": null,
      "runtimeId": "rt_claude_9f8e", "provider": "claude", "model": "claude-sonnet-5-5", "thinking": "medium" }
  ]
}
```

Rules [I]:
- `id` is 1-40 of `[a-z0-9-]`, the default catalogue is `implementation, testing, frontend, backend, research, design, docs, review` (T3's `OrchestratorMcpTaskRole` is a fixed six, `orchestratorMcp.ts:140-148`; ours is editable, as the owner asked), at most 20 lanes.
- A lane is **either** an `agentId` (an employee or agent, by id) **or** a `{runtimeId, provider, model, thinking}` triple. Both is refused; neither is refused. This is what makes one mapping serve both modes: an employee lane delegates to that employee, a model lane spawns a helper on that model.
- A lane whose `runtimeId` no longer resolves is kept but marked unusable in the menu ("Codex is not signed in") and skipped by the prompt, exactly as a retired runtime is kept for old conversations.
- `thinking` must be one of the model's efforts when the catalog knows them (`subbots.rs:178-182` already refuses otherwise).

**Project override:** the same object under `projects.overrides_json.lanes`. Resolution order is conversation → project → global, and the prompt is told which one it used. Phase 2; the storage and validator work is identical, so the first implementation can ship global only and leave the key unwritten.

## 2.3 The pin

Stored on the session's `link`, the record the prompt builder already reads (`team.rs:554`, `:564`, `:580`):

```json
{ "kind": "main", "orchestrator": { "pinnedAt": "2026-11-28T…", "lanesSource": "global" } }
```

RPC and event [I]:

| Name | Class in `tiers.json` | Notes |
|---|---|---|
| `session.orchestrator.pin {sessionId, pinned}` | `never` | desktop only. It rewrites the system prompt of a conversation, which is a settings-shaped act; the phone must not be able to do it |
| `session.orchestrator.get {sessionId}` | `read` / viewer | folded into the session DTO instead, if that is cheaper (the three session DTO queries already carry `link`) |
| `session.orchestrator.changed {sessionId, pinned}` | `drop` | it carries no content, but nothing on a phone acts on it |
| `orchestrator.lanes.get` / `.set` | `never` | settings-shaped; the presets menu is desktop only |
| `orchestrator.lanes.changed` | `drop` | |

Refusals, each in a plain sentence: pinning a side conversation; pinning a conversation whose runtime is archived; `set` with an unknown lane, a duplicate id, a runtime the owner has switched off, or an effort the model does not take.

Why not a settings key for the pin (`orchestrator.pinned.<sessionId>`)? Because a conversation's own metadata already lives in `link`, the pin must die with the conversation, and a settings key would leak host state into backups (`exportable_setting`). [I]

## 2.4 The assignment protocol

Two questions must be answered before any child starts: **who does part X**, and **does the owner want to be asked**.

Order of authority [I]:

1. **The owner's own words.** "*do it yourself*", "*you do the backend*", a named employee or a named model in the message. Nothing is asked.
2. **A lane preset** that covers the part. Nothing is asked; the orchestrator says which lane went where in one line and delegates.
3. **Otherwise, ask.** One `ask_user` card, one question per part (up to six; more parts means the orchestrator groups them), each with options: the registered models that can run a child (`list_models` already lists every signed-in runtime's models with their efforts, `subbots.rs:23`), the employees/agents that fit the part, and "I'll do it myself". `ask_user` already supports 2-10 options per question, `multiSelect`, and free text, and its description tells a model to offer choices rather than prose (`questions.rs:84-127`) [V].

After the answer, the orchestrator **remembers it for the conversation** by writing the chosen mapping into the conversation, so the next task in that chat does not ask again: `link.orchestrator.assignments = {implementation: {runtimeId, model}, research: {agentId}}`. This is the one per-conversation copy in the design, and it is *learned*, not configured. It resolves after the lane presets (an explicit preset beats a remembered answer? No — the reverse: a remembered answer is newer and belongs to this chat, so it wins over the project and global lanes, and the owner can clear it with "Ask again next time" in the Lanes menu). `[I]` — flagged in the open decisions.

Execution: a lane that resolved to employees/agents goes through `message_blob` (the existing side-conversation path, so a human can open the child's chat, and the reply comes back as `[Reply from X]`); a lane that resolved to a provider/model goes through `spawn_subbots` (which already accepts `model`, `thinking`, `role`, `topic`, `doneGoal` and caps the fan-out at 5 per bot, `subbots.rs:15-35`). Both write the same ledger rows, so the card in Part 1 needs no new input.

## 2.5 The system prompt

The CEO's block is `team.rs:523-534`. The orchestrator block goes beside it and is chosen by the pin, not by the mode (the daemon does not know the mode). Draft, in T3's compressed style, with the lanes rendered from the resolved mapping [I]:

```
## Routing work

You may route parts of a task to other agents instead of doing everything yourself.

- Before the first assignment in this conversation, look at the lanes below. If a lane covers a part, assign it without asking.
- If no lane covers a part, ask once with ask_user: one question per part, with the models and agents that fit as choices, and "I'll do it myself" always offered. Then assign.
- If the owner says to do the work yourself, or names who does what, do that. Never ask again about what they already decided.
- One task per brief, each self-contained: what to do, what not to touch, the context it cannot see, the exact commands to run, and what to report back.
- Start a child on an agent with message_blob when a lane names an agent; on a model with spawn_subbots when a lane names a provider and model. Do not start a helper on the same model to sandbox yourself.
- Tell the owner in one short line which lane went where, then end your turn. Do not wait, poll or sleep: each reply arrives later as a message starting with "[Reply from <name>]".
- As a child, do your own work. Start no children unless your brief says to.
- If a lane's provider is not signed in, say so and ask, never silently swap it.

Lanes in this conversation:
- implementation → Codex · gpt-6-luna · high
- research → Grey (employee)
- frontend → Claude · claude-sonnet-5-5 · medium
- everything else → no lane; ask the owner.
```

Keep it under 1 500 characters plus the lanes; T3's own section is three blocks under 4 000 bytes because Codex truncates (`orchestrationInstructions.ts:4`) [V].

**Professional vocabulary.** The model-facing prose stays neutral ("agent"), because `entity_noun` already fixed "bot" for every look (`team.rs:200-208`) and making the daemon track a window setting would put a UI preference in the prompt. The **window** says "agent" in Professional by making `entityNoun` take the mode (`vocabulary.ts:13-20` and its call sites in `App.tsx`, `TeamSidebar.tsx`, `DelegationGroup.tsx`). That is a one-file change plus a call-site sweep, and it is how "employees are called Agents in Professional mode" gets true without the daemon learning the mode [I].

## 2.6 The Lanes menu

- **Where:** one button in the composer's control strip, in both modes, beside the model pill and the attach control; label `Lanes`, a small branch glyph (`GitFork` is already used for a helper row, `SubbotViews.tsx:20`).
- **When:** always visible in Professional mode; in Employees mode only when the open conversation is pinned (otherwise the CEO owns routing and the menu would be a second, competing place).
- **What it shows:** the resolved lanes for this conversation (with the source: this chat / this project / everywhere), one row per lane: label, then the chosen agent or the provider mark + model + effort, then a small "Change" that opens the existing model menu components; "Add a lane", "Reset to every conversation", "Ask me again next time".
- **What it writes:** `orchestrator.lanes.set` (global) or `project.update` (override) — never re-invented locally, and the menu shows the daemon's answer, not its own draft.
- **Unusable lanes** show why, in the daemon's sentence, and are not offered to the model.

## 2.7 How this maps onto the CEO machinery

| Concern | CEO today | Orchestrator | Shared? |
|---|---|---|---|
| Who routes | the one bot with `systemRole: manager` (`main.rs:1657`) | any pinned main conversation on any model | the delegation path, not the identity |
| Prompt | `team.rs:523-534`, plus the editable playbook (`storage:1043`) | new block, chosen by `link.orchestrator` | the same builder function; the blocks are exclusive |
| Asking before acting | "ask before hiring, creating a project, assigning a task" (`:526`), approval cards via `proposals.rs` | asks in the conversation with `ask_user`; no approval card, because nothing is created on the owner's behalf | `ask_user` is already the CEO's way to ask a *question* (`:570` shows it in side conversations) |
| Hiring | `propose_hires` from 28 presets | not offered; a lane names an existing agent or a model | — |
| Delegation | `message_blob` / `assign_task` / `spawn_subbots` | same three; `assign_task` stays CEO-only and out of the orchestrator's tool list | the ledger, the card, the Stop |
| Housekeeping | playbook, `remember_about_user`, troubleshoot | none | — |

The mapping is deliberately thin: the orchestrator is a **prompt variant over the existing delegation machinery**, so Employees mode keeps working untouched and the two modes differ in vocabulary, defaults and which menu is offered — not in the daemon's behaviour.

## 2.8 The two modes side by side

| | Employees | Professional |
|---|---|---|
| The people | named employees, hired into projects | Agents; the provider/model is the identity on screen |
| CEO | required for hiring and routing; the playbook is the routing policy | optional; the pin is the routing policy |
| Pin | available, pointless (the CEO already asks) — hide the menu | the primary way to route; the empty state offers it |
| Lanes | optional; the CEO may use them if the owner fills them | the expected path |
| Card | "Messaged …" chip | "N subagents" with logos |
| Child | full screen, "Works for <employee>" | full screen, "Subagent of <parent>" |
| Notices | the employee's name | the provider's name (`DelegationGroup.tsx:70-73` already) |

---

# Part 3 — Tool rows and thinking

## 3.1 The summary line

Today: `activitySummary` lists **every** category, `·`-joined (`conversation.ts:261-272`): "Ran 1 command · used 2 tools · edited 1 file · 1 failed". T3: buckets by action, keeps the **top two by priority**, and joins with "and", lowercasing the rest (`presentation.ts:771-871`).

**Proposal.** Keep Retinue's `·` for three or more clauses (it is the house separator, and it is what the owner's own USD/task lists use) but adopt three things from T3 [I]:

1. **A cap.** Show the three highest-priority clauses and `+N` for the rest, ordered: commands, edits, sub-agents, web, tools, searches. Today a long turn produces a sentence the owner has to parse; T3's cap is why its line reads.
2. **Exact counts with a singular form.** T3 writes "Changed 1 file" / "Ran 2 commands" (`presentation.ts:644-699`); Retinue writes "edited 1 file" but "used 2 tools" and "searched the web" with no count on one. Unify: `Ran 3 commands · Edited 1 file · Searched the web 2 times`.
3. **A sentence for Retinue's own tools.** `message_blob`, `spawn_subbots`, `ask_user`, `assign_task` currently fall into "used 1 tool" behind a `Wrench`. Add per-tool labels in `activityTitle` (`ActivityDetails.tsx:60-84`) and a `retinue` category: "Messaged Grey", "Started 3 subagents", "Asked the owner a question", "Proposed a task for Ada". This is T3's "Checked orchestration capabilities 1 time" trick: a product tool reads as a sentence, a provider tool reads as its title.

## 3.2 The icon

- Tool rows keep one glyph per category (`StepIcon`, `ActivityDetails.tsx:96-103`) — **never a provider logo**. That already matches T3 ("no provider logo next to tool rows") for the same reason: the provider is not the subject of a tool call [V].
- The `retinue` category gets the **Retinue mark** (the existing `HazeMark`/logo asset at 13 px) where a `Wrench` is today, as T3 uses its wordmark (`TimelineToolActivityIcon.tsx:247-248`). Stone shows the logo mark too; bot artwork is unaffected.
- A child's avatar keeps the **provider mark with a status dot** in the card (Part 1) — the one place a provider logo belongs.

## 3.3 The thinking line

Today thinking is stored (`main.rs:6652-6665`) and hidden (`conversation.ts:36-38`). T3 shows one dim line with a brain glyph, the newest thought, shimmering while live (`TimelineWorkGroupRows.tsx:443-529`).

**Proposal, obeying the design language** ("Thinking and doing look different… This is the one place text shimmers" — `design-language.md`, 15 November 2026):

- **Where:** inside the activity group, as the **first row**, above the tool rows, exactly as T3's screenshot shows. Not in the chat as a message, not in the rail.
- **What:** the **last sentence** of the newest `thinking` message of the running turn — not the whole thought. One line, `--text-3`, `--fs-sm`, truncated with an ellipsis, `title` = the full thought (300 chars).
- **While live:** the brain glyph, static; **no shimmer** — Retinue's shimmer belongs to `WorkingMark`'s working step and nowhere else. When the turn ends the line **collapses into the summary** ("Thought 3 times") and is reachable by expanding the group, where each thought is one row.
- **Streaming:** the daemon already streams `message.delta` with `role: "thinking"` (`main.rs:6663-6664`); the window appends it to an ephemeral per-turn buffer, so nothing re-renders per token beyond one line (the existing delta path).
- **Collapse rule:** a thought older than the newest one is never shown outside the expansion; a line that has not changed for 10 s while the turn still runs stays visible (T3 keeps it visible; a model can think for a minute).
- **Opt-out:** a setting `chat.showThinking`, off by default in Phase A, on by default once the owner has seen it [I]. Reasoning text is the model's own words; it must never leave the machine (see 3.4).

## 3.4 Privacy and the invariants to add

- Thinking is provider content that the owner has chosen to see. It is **not** user content and must not travel: add a row to `docs/reference/invariants.md` and a line to the redaction in `remote/policy.rs` — a `thinking` message and a `message.delta` with `role: "thinking"` are dropped for every device kind, including another machine. `[I]` — the existing redaction list must be checked first; today thinking never reaches the window's transcript, so no rule exists yet.
- The same rule must hold for a `machine` handoff and for a `linked` socket (the 17 November amendment says a handoff "never carries thinking"; this keeps a second path closed).
- Backups: thinking messages are in `messages`, so they are exported with conversations today. Add them to the export filter or state plainly that a backup contains them (`[I]`, needs a decision: a backup that silently drops thinking cannot be restored faithfully; I recommend keeping them and saying so in the backup note).

---

# Part 4 — The lane plan

Two lanes, the Director's rules: neither runs `git commit`; the Director reviews every diff, merges, runs the gates and commits.

## 4.1 Backend — Ada (or another backend lane)

| # | Work | Files | Tests |
|---|---|---|---|
| B1 | Ledger: `role` column, `replyPreview` written on the child's final turn, `provider`/`model`/`thinking` in the DTO | `crates/retinue-storage/src/lib.rs` (`DELEGATION_COLUMNS` `:1540`, `delegation_create` `:4949`), `crates/retinue-daemon/src/delegations.rs` (`record`, `settle_reply`), `crates/retinue-daemon/src/team.rs` (`delegate_with`) | `delegations_tests`/`team_p7_tests`: a completed assignment carries the reply's first line; a failed one carries the error; a replayed brief is unchanged |
| B2 | `role` accepted by `message_blob`, `assign_task`, `spawn_subbots`; validated against `[a-z0-9-]{1,40}`, optional | `team.rs:677`, `proposals.rs:51`, `subbots.rs:24` | a bad role is refused with the list of lanes |
| B3 | `orchestrator.lanes` setting: shape validation in storage and in `validate_setting` (limits: 20 lanes, id charset, one of agent/model, effort present in the catalog when known) | `crates/retinue-storage/src/lib.rs:2256-2289`, `crates/retinue-daemon/src/main.rs` (`settings.set`) | validation table test: 12 refused shapes, 4 accepted |
| B4 | Pin: `session.orchestrator.pin`/`.get` on `link`, refusals, `session.orchestrator.changed` (`drop`) | `crates/retinue-daemon/src/main.rs` (`dispatch`), `team.rs` (link writes), `apps/desktop/src/remote/tiers.json` | pin a side conversation → refused; pin survives restart; a paired device cannot call it |
| B5 | The prompt blocks: orchestrator routing block, lanes rendered, exclusive with the CEO block, hash change covered | `crates/retinue-daemon/src/team.rs:500-594` | instruction-shape tests (the existing prompt tests): the block appears only when pinned; the lanes are the resolved ones; the CEO block is unchanged when unpinned |
| B6 | `learned` assignments on the conversation (`link.orchestrator.assignments`), written by a new small RPC `session.orchestrator.assignments.set` | `main.rs`, `team.rs` | resolution order: chat → project → global |
| B7 | Thinking redaction: `thinking` messages and thinking deltas dropped for every device | `crates/retinue-daemon/src/remote/policy.rs`, `machine_mcp.rs` | a device's snapshot and event socket carry neither |

Gates for B: `cargo test --workspace --exclude retinue-desktop`, `cargo clippy --workspace --exclude retinue-desktop --all-targets -- -D warnings`, `npm run check:architecture`, the `tiers.json` parity test, and on Linux CI the daemon suite.

## 4.2 Frontend — the Director

| # | Work | Files |
|---|---|---|
| F1 | The card: Professional layout per 1.2 and the two Employees deltas; dimmed header; reply preview; status column rule | `ui/DelegationGroup.tsx`, `ui/delegationGroup.css`, `ui/delegations.ts` (row model) |
| F2 | "Waiting on N" row in the composer status, merged with the slot-wait line | `ui/PromptQueue.tsx` (`ComposerStatus`), `ui/App.tsx:3381` |
| F3 | Lineage line in a side conversation | `ui/App.tsx` (conversation header), `ui/delegationGroup.css` or `shell.css` |
| F4 | `entityNoun` follows the mode; sweep the call sites; "Agents" in Professional | `ui/vocabulary.ts`, `App.tsx`, `TeamSidebar.tsx`, `DelegationGroup.tsx`, `SubbotViews.tsx` |
| F5 | Pin affordance: a menu item on a main conversation ("Pin as orchestrator"), the Lanes button and menu, the Professional empty state ("Pin this chat…"), CEO setup card hidden in Professional | `ui/ComposerControls.tsx`, a new `ui/LanesMenu.tsx`, `ui/ProfessionalTabs.tsx`, `ui/App.tsx:3230` |
| F6 | Thinking line and the `retinue` tool category + mark; the summary cap and the per-tool sentences | `ui/ActivityDetails.tsx`, `ui/conversation.ts` (`activitySummary`), a new `thinking.ts` for the last-sentence rule, `activity.css` |
| F7 | Fixtures and demos for every new state | `preview/fixtureBridge.ts`, `preview/demoRegistry.ts`, `preview/fixtureScenes.ts` |

Demos to add (the coverage test enforces them): a group with one working and three done (Professional and Employees), a group with a failed child, the waiting row with Details and Stop, the Lanes menu with an unusable lane, the pin menu, the thinking line live and settled, the `retinue` tool row.

Gates for F: `npm run typecheck`, `npm test` (from `apps/desktop` when filtered), `npm run check:format`, `apps/desktop` `npm run build`, and the browser preview in both modes, Haze and Stone, dark and light, at 1000 px and wide. Nothing here loads assets, so the production bundle check is about CSS only.

## 4.3 Order

1. **B1, B2** (the row gains its facts) then **F1, F2** (the card and the waiting row). This is one reviewable change with owner-visible value in both modes and no new routing behaviour.
2. **B3, B4, B5** then **F4, F5** (the orchestrator, lanes, pin, Agents). The largest change; owner check before it ships, because it changes what the model is told.
3. **B7, F6** (thinking, tool rows). Independent, can run in parallel with 2 if files do not overlap (`ActivityDetails.tsx`/`conversation.ts` versus the delegation files).

## 4.4 Risks

| Risk | Why it matters | Mitigation |
|---|---|---|
| The orchestrator's prompt is a new instruction surface | It can tell a model to start children on models the owner did not intend, and a bad lane mapping multiplies cost (5 helpers per bot, `subbots.rs:15`) | lanes are the owner's own writing; the prompt refuses a silent swap and says which lane went where; the pause (`delegation.paused`) covers it too |
| Learned assignments drift from the presets | A remembered choice silently outlives the mapping the owner edited | the Lanes menu shows the source of every lane, and "Ask me again next time" clears them |
| `replyPreview` is content | A reply may carry a path, a secret or an error the owner did not want on a phone | the field is already content like `briefPreview`; `delegation.list` is viewer and is redacted for paths today (`tiers.json:1860-1864`); the preview must be cut and run through the same redaction |
| Thinking on screen is a real widening | Model reasoning, shown by default, may contain host paths or pasted secrets | off by default in Phase A, a redaction rule (B7) before it is on by default, and the 10 s / one-line rules keep it from becoming a wall of text |
| Two vocabularies in one codebase | "employee", "agent", "bot" in one window confuses a user and a future agent | one helper (`vocabulary.ts`) decides the word from the mode; the daemon keeps "bot" |
| The mode is window-only | A new rule that depends on the mode can be checked in the preview and be wrong in the app (the app is where the toggle is stored) | every mode-dependent rule lives in the window; anything the daemon must know becomes a conversation field (the pin), never a mode lookup |

## 4.5 What this design deliberately does not touch

- The "Messaged" chip's shape and position in Employees mode (owner, 28 October 2026).
- The child's full-screen in-place opening and the Back path.
- `openSideConversation`'s state handling and `draftStore` keys.
- Claude's own sub-agents as nested activity steps (they are not conversations; the `Sub-agents` group stays).
- The tier policy's shape: two new `never` methods and two `drop` events, nothing widened.
- Budgets: nothing here reports cost; the fan-out caps are the only limits, and they already exist.
