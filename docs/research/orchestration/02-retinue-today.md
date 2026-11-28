# Retinue today: delegation, the CEO, tool rows and thinking

Everything here is read from this checkout (`main` at `63b6f0df`, 2026-11-25) unless marked otherwise. **[V]** verified in the cited file/line; **[I]** inferred.

---

## 1. The words and the two modes

| Word | Where it lives | Note |
|---|---|---|
| employee | `apps/desktop/src/ui/vocabulary.ts:13-20` (`entityNoun`) | one helper returns `employee`/`employees`; every UI string goes through it |
| CEO | `manager` in code: `system_role='manager'`, every `manager.*` RPC (`crates/retinue-daemon/src/main.rs:1657-1660`) | renamed in the product on 8 November 2026 (`AGENTS.md`, Phase 9) |
| bot | `crates/retinue-daemon/src/team.rs:205-208` (`entity_noun`) | model-facing prose says "bot" in every look and has since 16 October 2026 |
| sub-bot / helper | `crates/retinue-daemon/src/subbots.rs`, UI `ui/subbots.ts`, `ui/SubbotViews.tsx` | a hidden `agents` row with `parent_agent_id` |
| assignment / delegation | `crates/retinue-daemon/src/delegations.rs`, UI `ui/delegations.ts` | the ledger row for one message a bot sends a teammate |

**Professional mode** exists and is shipped: `ui/workMode.ts:1-21` — "the same conversations and projects without the employee layer, as a flat, T3 Code / Synara style list with provider logos. It is a view over the same data: nothing is moved, renamed or turned off". Settings › Appearance toggles it; Employees is the default; `?mode=professional` forces it in the preview only. It is **window state in `localStorage`**, not a daemon setting [V].

What Professional mode already changes for delegation:
- `DelegationGroup.tsx:25-34` — a delegate row shows the provider's logo instead of the employee's cartoon (`RuntimeMark`).
- `DelegationGroup.tsx:70-73` — the row names the provider, never the employee ("Professional mode names the provider, never the employee", owner 25 November 2026).
- `DelegationGroup.tsx:126-131` — the group header reads `"2 subagents"` and lists providers once each: "*Professional mode counts subagents, as T3 Code does*" (comment in the code).
- `SubbotViews.tsx:18-20` — a helper is a plain `GitFork` glyph.
- `DelegationGroup.tsx:26,84` — statuses wear `ProBadge` tones (`ui/ProBadge.tsx:1-8`: rounded tile, round icon, one word).
- `App.tsx:3276-3281` — the employee column and Conversations panel are replaced by `ProfessionalTabs`; the CEO setup card still appears when no CEO exists (`App.tsx:3230`).

---

## 2. The CEO and how it delegates

**The CEO is a bot** with `systemRole: "manager"` and a playbook the owner can edit (`crates/retinue-storage/src/lib.rs:1043-1114`; the playbook is swapped by a migration when unchanged, `phase9.rs:122`). Created through `manager.ensure` (`main.rs:1660`); `manager.get`, `manager.profile.*`, `manager.playbook.*` sit beside it (`main.rs:1657-1659`).

**The prompt.** The CEO block is `team.rs:523-534` [V], one long paragraph plus seven lines. The parts that matter for orchestration:

- "*Ground yourself with list_projects and list_blobs, then route by role, description, tags and project… never let a bot's own placement decide where its work lands…*" (`:524`)
- "*make consequential changes an approval card: creating or updating projects and bots, assigning a task, opening a conversation and changing a permission are proposed and wait for the owner. A message to a teammate is not consequential: `message_blob` is sent at once with no approval…*" (`:526`)
- "*Before you report a finished assignment… Compare the reply with its 'Done when' line and start with 'Checked:' or 'Not done yet:'…*" (`:533`)
- "*When nothing changed and nothing needs the user, say nothing or one short line.*" (`:534`)

**The tools.** Every bot gets `list_blobs`, `list_conversations`, `search_history`, `message_blob`, `schedule_task`, `list_my_schedules`, `check_back`, plus working note, docs, `ui_guide`, connectors (`team.rs:673-713`). Only the CEO also gets `manager_tool_schemas()`, the proposal tools (`proposals::tool_schemas()`, `team.rs:689-697`), knowledge and `troubleshoot`. With helpers allowed, every bot also gets `list_models` and `spawn_subbots` (`team.rs:688`, `subbots.rs:21-37`).

**The two delegation paths** [V]:

| Path | Tool | Gate | What it makes |
|---|---|---|---|
| ordinary delegation | `message_blob` (`team.rs:677`) | none; sent at once | a side conversation (`link.kind = "side"`) and a ledger row |
| tracked task | `assign_task` (`proposals.rs:51-55`) | owner approves an approval card; delivered on approval | same side conversation, but only after `proposal.decide` |
| multi-model helpers | `spawn_subbots` (`subbots.rs:24-35`) | none beyond the depth/access caps | 1 to 5 hidden bot rows, each with its own model and conversation |
| board draft | `create_task` (`team.rs:697`) | unassigned draft, owner drags it | a task, not a run |

**`message_blob` and the ledger.** `team::delegate_with` (`team.rs:1091-1210`) resolves the target, checks loops (`waiting_upstream`, `repeated_failure`), the depth cap, the owner's global pause (`delegation.paused`, `:1149`), dedupes a replayed tool call (`:1137-1142`), then either continues the latest side conversation or creates one with `link = {kind:"side", peerAgentId, peerName, originSessionId, spawnedFromSessionId, topic}` (`:1176`), possibly with a worktree (`:1191-1199`). The ledger row (`delegations.rs:76-79` → `Storage::delegation_create`) records who sent it, which turn, which side conversation and turn, status, workspace and `doneGoal`.

**Helpers.** `spawn_subbots` (`subbots.rs:170-249`) resolves each model against every signed-in runtime's cached catalog (`model_rows`, `:54-73`), refuses an effort the model does not take (`:178-182`), caps at 5 per bot and 20 per conversation (`:15-17`, `:204-211`), creates a hidden agent pinned to the parent's access (`parent_access`, `:194`), copies the parent's instructions and colour, then delegates through the same `delegate_with` with `SubbotSpawn` — so the ledger, Stop and restart handling already cover it (`:244-245`). The child's conversation is marked `link.subbot = true` (`team.rs:1177`) and is told: "*You are a helper X started… Your reply goes back to X, not to a screen*" (`team.rs:575-576`).

**Results coming back.** A side conversation's final message each turn "is delivered back to X automatically" (`team.rs:567`); the reply arrives in the parent's conversation as a message starting `[Reply from <name>]` (`team.rs:544`) and wakes the parent (`delegations::claim_reply` / `settle_reply`, `delegations.rs:54-69`; `delegations::attention` and the `wake_request` column, per the codebase map). A child that needs the owner asks with `ask_user`; the CEO is told it is waiting and cannot answer (`team.rs:570`).

---

## 3. Where the owner sees delegation today

### The group card (the CEO's conversation)

`ui/DelegationGroup.tsx` renders one **centred chip per run of notices in the same turn** (`delegationRuns`, `delegations.ts:194-214`), opening in place to a row per teammate [V]:

- chip: `"Messaged [up to 3 arts] Vex, Coco +2 · 4 done · 58s"` — `DelegationGroup.tsx:136-146`, summary from `summarizeBuckets` (`delegations.ts:286-290`)
- row: chevron, art, name and topic, then the status *in its own column on the same line as Open*, Stop, Open (`DelegationGroup.tsx:76-87`)
- detail: the brief (`briefPreview`), the "Done when" line, an error, bucket-specific hints, "Ask for an update", and `Workspace` (shared folder or own copy, branch, changed files) (`:88-98`, `:36-51`)
- Stop: per row (`delegation.cancel`) and "Stop all N" (`delegation.cancelGroup`), each confirmed in place (`:54-64`, `:148-153`)
- elapsed: live while any row is open, frozen at the daemon's finish time (`delegations.ts:225-229`, `293-300`)

Owner decision of 28 October 2026 fixed this shape ("one Messaged chip per Manager turn… opens in place… no card box", `design-language.md`, "Manager assignments").

### The fleet (a bot that started helpers)

`ui/SubbotViews.tsx` + `ui/subbots.ts` [V]: `SubbotFleet` in the conversation that started them (`:59-79`: header "Helpers" + `"2/3 working"`, a row per helper with art, name, model and one line from `subbotLine` — what it is doing now, its error, or its status word, `subbots.ts:61-65`), `SubbotRows` nested under the parent in the sidebar (`:28-37`), a count in the companion (`:103-115`), and a composer to message a helper (`:82-100`). Stop per helper and "Stop all" go through the same `delegation.cancel`/`.cancelGroup`.

### A child's own conversation

`openSideConversation` (`App.tsx:2733-2739`) puts the side conversation **in place of the whole conversation pane**, remembering where the owner came from; `closeSideConversation` (`:2741-2749`) goes back. So a child already opens as its own full screen, which is the owner's constraint for the redesign [V]. Side conversations also branch under their origin in the Conversations column (codebase map, "Conversations column", T7).

### Waiting

The only waiting line today is a **slot** wait: `App.tsx:3381` renders "Waiting for a free working slot for <name>…" when the selected conversation's assignment is queued. There is no "Waiting on N subagents · Details · Stop" row of T3's kind [V].

---

## 4. Thinking and tool rows today

**Thinking is received and then thrown away** [V]:
- `AgentEvent::ThinkingDelta` (`crates/retinue-agent-core/src/lib.rs:1336`) is emitted by the ACP adapter (`retinue-adapter-acp/src/lib.rs:1333`, `agent_thought_chunk`) and by Codex (`retinue-adapter-codex/src/lib.rs:144-152`).
- The daemon appends it as a message with role `"thinking"` and streams `message.delta` with `"role":"thinking"` (`crates/retinue-daemon/src/main.rs:6652-6665`).
- The UI hides both `thinking` and `reasoning` messages and the `reasoning` tool kind (`ui/conversation.ts:36-38`), and filters thinking out of the composer's context (`App.tsx:4491`).

So the data is already in the store and the event already reaches the window; only the rendering is missing [V for the data path; I for "rendering is the only gap", because no provider-coverage test exists for Claude Code's thinking].

**Tool rows** [V]:
- `ActivitySummaryLine` (`ui/ActivityDetails.tsx:191-206`): one collapsed line under the reply — `"Ran 1 command · used 2 tools · edited 1 file · 1 failed"`, with an optional `WorkingMark` while the turn runs; clicking opens grouped steps.
- `activitySummary` (`ui/conversation.ts:261-272`) builds that sentence: sub-agents, commands, tools, web searches, files, all categories, `·`-joined, first letter capitalised. No cap, no "and", no priority.
- Per-call labels: `activityTitle` (`ActivityDetails.tsx:60-84`) — "Ran npm test", "Edited src/a.ts", "Read Cargo.toml", "Searched “retry” in src", "Fetched example.com", else the provider's own title.
- Step icon: one Lucide glyph per category (`:96-103`) — `FileText`, `Globe`, `Terminal`, `Wrench`, and `ShieldAlert` when failed. There is **no product mark** for Retinue's own tools, and no provider logo on a tool row (the avatar belongs to the message, not the tool) [V].
- Groups inside the expansion are fixed categories: Sub-agents, Commands, Files, Searches, Edits, Other (`:208-219`).
- Provider-native sub-agents are nested steps with a `parentToolCallId`, summarised as "started 2 sub-agents" (`conversation.ts:265`; `nestSubagentSteps`/`isSubagentItem`/`subagentOutput`, codebase map).

---

## 5. What differs from T3, in one table

| Topic | T3 | Retinue today | Gap |
|---|---|---|---|
| Unit of a child | a node in the parent's run (`OrchestrationV2Subagent`), `origin` says app-owned or provider-native | a hidden **bot** (helper) or an ordinary **teammate bot** in a side conversation; Claude's own sub-agents are nested activity rows | The ledger knows all of it, but two screens show two shapes, and Claude's native ones appear only as steps |
| Choosing provider/model per child | `target` on every `delegate_task`; `orchestrator_capabilities` lists what is possible | `spawn_subbots` takes `model` + `thinking`; `message_blob` cannot choose a model (the teammate has its own) | No per-assignment model on ordinary delegation |
| Role per child | `role: implementation \| research \| review \| design \| test \| general` | a free-text `role` on helpers only, used for naming | No structured lane vocabulary |
| Group header | "N subagents", "1 working · 3 done", elapsed, dim when settled | chip "Messaged … · 2 working · 1 done · 58s" (Employees) / "N subagents" + providers (Professional) | Close already; the Professional variant is T3's shape |
| Row detail | the child's last reply line / live progress (280 chars) | the **brief** under the row; status word | The owner's biggest visual gap |
| Status word | shown only when there is no detail or the child is not completed | always shown, in its own column | Minor |
| Waiting | "Waiting on 2 subagents … Details Stop" above the composer, from pending background work | a slot-wait line only | Missing |
| Child view | side panel (setting: main view), "Subagent of <parent>" divider, own composer for app-owned children, read-only bar for provider-native | full screen in place, Back to return, a composer for helpers, nested steps for Claude's children | Add the lineage line; keep full screen |
| Results back | "N of M delegated tasks finished: names" injected into the parent | `[Reply from X]` message + ledger status | Retinue's is per child; no batch line |
| Tool summary | top two clauses, "and", lowercased second clause | every category, `·`-joined | Different idiom, not worse; unify the wording |
| Own tools on screen | T3 wordmark, "Checked orchestration capabilities 1 time" | generic `Wrench`, provider title | No product identity for `message_blob`/`spawn_subbots` |
| Thinking | one dim brain line of the newest thought | hidden entirely | Missing; data already stored |

---

## 6. What already exists that the design can lean on

1. **One ledger for everything** — `delegations` rows already cover `message_blob`, `assign_task` and `spawn_subbots`, with status, workspace, done goal, queue reason, `silent` and reply claiming (`delegations.rs`, `delegations.ts:15-39`) [V].
2. **`delegation.updated` and `subbot.changed` events**, both `allow` to a paired device (`apps/desktop/src/remote/tiers.json:2278-2279`), with `delegation.list` at viewer and `delegation.cancel`/`.cancelGroup` at chat (`:1860-1886`) [V].
3. **`subbot.list` already returns model, provider, thinking, role and the live "doing now"** (`subbots.ts:7-23`) — more than the delegation DTO, which is why the fleet row already looks like T3's row [V].
4. **A Professional look with the right components**: `ProBadge`, `RuntimeMark`, `providerNameOf`, `ProfessionalTabs`, `professional.css` (scoped by `data-mode`) [V].
5. **A model catalog per runtime** for a lane menu: `runtime.models` + `custom_models` (`subbots::model_rows` is the daemon's own reader, `subbots.rs:54-73`) and `SessionExecutionControls` in the UI [V].
6. **The demo rule** already has a failure demo for this area (`preview/demoRegistry.ts:113`, `subbot-stop-error`), so the fixtures and the coverage test are in place [V].
