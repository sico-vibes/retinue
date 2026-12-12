# Group: Agent status

Fifteen components that show what the agent is doing, how far along it is, and what it is working with. This is where designme.dev is strongest for Retinue: the daemon's tool rows, plan, session state and delegation ledger already answer most of these questions, and the window already answers them in three places (`ActivityDetails`, `TurnPlan`, `WorkingBotsPanel`) with plain text.

Read with [README.md](README.md). Ratings: **ready**, **partial**, **mock-only**.

| Component | Rating | Replaces / joins |
| --- | --- | --- |
| Thinking | **ready** | `ActivityDetails.tsx` summary line |
| Reasoning trail | **ready** (tokens/cost not used) | `ActivityDetails.tsx` expanded body |
| Parallel agents | **partial** (no progress fraction) | `WorkingBotsPanel.tsx` |
| Delegation tree | **ready** (omit `cost`/`tokens`) | `DelegationGroup.tsx` |
| Approval queue | **partial** (no run list RPC; cheap to assemble) | `NeedsYou.tsx` bell |
| Trace view | **partial** (no tokens per span) | `LiveToolView.tsx` |
| Web search | **partial** (no result counts) | tool rows of kind search/fetch |
| Agent run timeline | **partial** (no per-step cost) | `TurnPlan.tsx` + tool rows |
| Context meter | **partial** (no breakdown, no Compact) | `ContextWindowIndicator.tsx` |
| Run cost | **mock-only as designed** | usage bars, analytics cost |
| Toast stack / Toast | **partial** | `undo.ts` toasts |
| Status pill | **ready** | composer footer, `SessionRail` |
| Step loader | **ready** | `TurnPlan.tsx` |
| Thinking states | **ready** (cosmetic) | "Waiting for …" line |

## The one row set behind eight of these

Worth stating once. Almost every component in this file is a view over the same two records:

- **A tool row** — `{id, sessionId, turnId, kind, title, state, command, exitCode, startedAt, completedAt}` (`docs/ipc-contract.md:535`), streamed as `tool.changed` (`:584`) and held on the session as `tools` (`apps/desktop/src/types.ts:366`). The window already turns its provider-neutral `detail` into a sentence: "Running npm test", "Editing App.tsx", "Searching for “retry”" (`apps/desktop/src/ui/doingNow.ts:15-29`).
- **A plan** — items with `pending | in_progress | completed`, replaced whole on every update (`types.ts:326-333`, event `session.plan` at `ipc-contract.md:584`, persisted across turns by `crates/retinue-daemon/src/plan.rs:1-16`).

Thinking, Reasoning trail, Step loader, Trace view, Agent run timeline, Terminal stream, Web search and the Status pill all read those two plus `session.state` (`ipc-contract.md:582`). So the first of them pays for the mapper; the rest are cheap.

## 1. Thinking — READY

**Props.** `steps: ThinkingStep[]` `{label, state: 'running'|'retry'|'done', result?, resultTip?, time?}`, `running`, `seconds?`, `title?`, `summary?`, `collapseWhenDone?`, `open?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `steps[]` | the turn's tool rows | `docs/ipc-contract.md:535` (tool DTO), `types.ts:366` (`session.tools`) |
| `label` | sentence for the tool | `doingNow.ts:15-29` (`doingNowLabel`) |
| `state` | tool `state` + retry | `running|pending|started` → `running`; a turn retry → `retry` (`docs/ipc-contract.md:213`, `turn.retry_scheduled`); `completed` → `done` |
| `result` | what the step found | the tool `detail.label` or a short outcome, already computed for the work log (`apps/desktop/src/ui/ActivityDetails.tsx:62-80`) |
| `time` | start to end | `completedAt − startedAt` from the tool row |
| `running` | session state | `working`/`starting` (`ipc-contract.md:582`, `taskStatus` in `WorkingBotsPanel.tsx:17-35`) |
| `summary` | last sentence of the reply | `apps/desktop/src/ui/thinking.ts:10-16` (`lastSentence`) |

**Gap.** `label` is a sentence we generate, not a label the bot wrote. That is honest: `doingNow.ts:1-3` says it is derived from the tool record on purpose.

**Where.** Replaces the one-line "what the agent did" summary that opens into steps today (`ActivityDetails.tsx:1-4`), shown only when `Settings → Chat → Agent activity` is on. The component gives that same content a live, folding form.

**Value / effort / risk.** High value: it is the "the agent is working" moment in every turn. M effort (the mapping is the work, not the component). M risk: one visual rule to watch, the shimmer; restyle to a quiet line in Haze/Stone.

## 2. Reasoning trail — READY

**Props.** `plan?: PlanStep[]` `{label, detail?, state: 'done'|'now'|'next'}`, `notes?: string[]`, `sources?: Source[]`, `edits?: Edit[]` `{file, detail?, removed?, added?}`, `running?`, `seconds?`, `title?`, `view?`, `bare?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `plan` | the turn's plan | `types.ts:326-333`; `read|in_progress|completed` → `now|next|done` |
| `notes` | thinking messages | `thinking.ts:19-29`, `docs/ipc-contract.md:586` (thinking deltas) |
| `sources` | files read and pages opened | tool rows with `detail.path` / `detail.url` (`doingNow.ts:20-27`); a `reading` flag while that tool is running |
| `edits` | file rows | `docs/ipc-contract.md:536` (`file` DTO: `path`, `operation`, `addedLines`, `removedLines`); the changed lines themselves need `session.git.diff` for that file (`ipc-contract.md:452`) |
| `running`, `seconds` | session state, turn start | `ipc-contract.md:582`, turn `createdAt` |

**Gap.** The changed-line arrays are one extra RPC per file; the counts are free. If that is too chatty, pass `detail` only ("2 lines") and leave `removed`/`added` undefined; the component copes.

**Where.** The expanded body under Thinking, replacing the current step list.

**Value / effort / risk.** High value (plan + notes + sources + edits is the whole shape of agent work). M effort. M risk, one trap: thinking text may be absent (Claude/Codex report summaries, not raw chains). Never synthesise a "note"; show only what arrived.

## 3. Parallel agents — PARTIAL

**Props.** `lanes: AgentLane[]` `{key, name, icon, status: 'working'|'paused'|'done', activity, steps?, done?, progress?, log?}`, `handoff?`, `paused?`.

**Real source.** Lanes are the CEO's live delegations and sub-bots: `DelegationRecord` carries `topic`, `status`, `provider`, `model`, `role`, `startedAt` (`apps/desktop/src/ui/delegations.ts:13-45`), and `Subbot` carries `doingNow`, `status`, `model` (`apps/desktop/src/ui/subbots.ts:6-23`). `activity` = `doingNow` or the delegation's current step; `status` maps queued/running/interrupted → working/paused/done; `handoff` can be shown when one delegation completes and the next begins (both timestamped).

**Gap.** `steps`/`done`/`progress` need a step count per lane. The plan gives it per session, so `steps = plan.items.length` and `done = completed count`; `progress` (0 to 1 within the current step) has no source. Omit it; the component fills part way by itself.

**Where.** Could join `WorkingBotsPanel.tsx` (the sidebar "working now" list) as a wider view, or replace the lane strip in `DelegationGroup`.

**Value / effort / risk.** Medium value, M effort, M risk. The honest warning: delegations are message-shaped, not lane-shaped; a lane that sits "working" for an hour with one activity line is accurate.

## 4. Delegation tree — READY

**Props.** `root: AgentNode` `{id, name, task, status: 'queued'|'running'|'waiting'|'done'|'failed', color?, icon?, app?, cost?, tokens?, children?}`, `title`, `status?`, `seconds?`, `formatCost?`, `variant?`, `slim?`.

**Real source.** `root` is the CEO (or any bot) with its delegations as children: `delegation.list` / `delegation.updated` (`delegations.ts:1-5`), `DelegationRecord.status` (`delegations.ts:13,25`), `topic` as `task`, `targetAgentId` for the child name, `model`/`provider`/`role` for the child's line. Sub-bots nest the same way through `parentAgentId` (`types.ts:192`) and `Subbot.status` (`subbots.ts:6-23`). `seconds` = `startedAt` to now. `status` in the header can be built from the children's statuses, which is what the component does by default when `status` is omitted.

**Gap.** `cost` and `tokens` are optional and **must be omitted**: usage is per session and per turn (`ipc-contract.md:537`), so a per-node rollup is a sum of sibling sessions, which is defensible per session but not per node within one session. `formatCost` then never runs.

**Where.** Replaces the flat delegation rows in `DelegationGroup.tsx:107` and would join the Manager/CEO page.

**Value / effort / risk.** High value: this is the shape of the CEO, four lanes and the sub-bots — Retinue's most distinctive thing. M effort (the same mapper as Parallel agents). M risk: keep "queued/busy" wording exact, and never show a finished branch as running.

## 5. Approval queue — PARTIAL

**Props.** `runs: InboxRun[]` `{id, title, agent, group: 'needs'|'running'|'done', detail?, failed?, why?, seconds?, ended?}`, `onApprove?`, `onRetry?`, `title?`.

**Real source.** `needs` = pending permissions and questions (`types.ts:406-422`, the same filter the bell uses, `NeedsYou.tsx:22-41`) plus tasks in `needs_you` (`types.ts:790`, `docs/ipc-contract.md:293`). `running` = sessions in `working`/`starting` and tasks in `running`. `done` = finished turns and tasks in `done`/`failed`, with `ended` from `updatedAt`. `failed` and `why` come from `failureClass`/`failureMessage` on the turn (`docs/ipc-contract.md:545`).

**Gap.** There is no "list my runs" RPC; the window assembles it from `sessions`, `permissions` and `tasks.list` (`ipc-contract.md:292`), all in the snapshot. That is cheap, but it is the window's job, and it must not invent a run that the daemon did not record.

**Fabrication trap.** `onApprove` inside the queue would approve from a list. Retinue's bell deliberately does not (`NeedsYou.tsx:1-4`: "the decision itself stays on the original request"). Keep that rule, or the queue becomes an approval surface with the wrong authority. Use it as a **queue of links**, not buttons.

**Where.** Replaces or widens the `NeedsYou` bell panel.

**Value / effort / risk.** High value (one place for "what needs me"), M effort, M risk: authority and grouping.

## 6. Trace view — PARTIAL

**Props.** `title`, `spans: TraceSpan[]` `{id, name, kind: 'agent'|'llm'|'tool'|'retrieval', start, duration?, tokens?, input?, output?, children?}`, `time?`, `axis?`, `slowAfter?`.

**Real source.** One span per tool row: `start = startedAt − turn start`, `duration = completedAt − startedAt`, `kind: 'tool'`. `name` = the tool title. `input`/`output` = the tool detail and its bounded merged output (`apps/desktop/src/ui/liveOutput.ts:3-7`, `TAIL_LINES` at `:28`). Sub-agent spans nest under a delegation: the child session's tool rows, from `delegations.ts:19-20` (`sideSessionId`, `sideTurnId`).

**Gap.** `tokens` per span and per agent span do not exist; usage is per turn (`ipc-contract.md:537`). `kind: 'llm'` and `'retrieval'` have no spans at all, so the legend can only show tools.

**Fabrication trap.** The head shows total tokens and time, and an agent span "adds up every span under it" if it has no own count. With no token data, a total is a lie. Either omit tokens everywhere (opening the span still works) or do not use the component's token line.

**Where.** A "Trace" tab in the run drawer, or a debug drawer beside the conversation. Today the closest is `LiveToolView.tsx` (one tool's live input/output).

**Value / effort / risk.** Medium value (power users, long runs), M effort, M risk. Good second wave, not first.

## 7. Web search — PARTIAL

**Props.** `queries: WebQuery[]` `{key, query, status: 'searching'|'done', results?, time?, rewritten?, pages?}`, `done?`, `answer?`, `open?`, `bare?`.

**Real source.** A query is a tool row of kind search/web whose `detail.query`/`detail.url` the window already reads (`doingNow.ts:24-27`). Status maps from the tool state; `pages` are URLs the agent fetched (one entry per fetch tool row).

**Gap.** `results` (how many came back) and `time` per query are not reported by the coding agent's search tool; `answer` with `[1]` citations does not exist (see [conversation.md](conversation.md) §1).

**Where.** Inside Thinking/Reasoning trail, as a specialised source list. Only worth building if bots actually browse; `agent_browser`/`websearch` tool rows exist but are a minority.

**Value / effort / risk.** Medium value, S effort, L risk if `results` is left out. Do not show "0 results" for an unknown count.

## 8. Agent run timeline — PARTIAL

**Props.** `title`, `steps: TimelineStep[]` `{label, kind: 'model'|'tool'|'app', start, duration, cost?, failed?}`, `time?`, `span?`, `stats?: TimelineStat[]`, `kindLabels?`.

**Real source.** `kind: 'tool'` = every tool row (start/duration as above). `kind: 'model'` = the turn itself: `createdAt` to `completedAt` (`ipc-contract.md:532`), which is the honest span for "the model was working". `failed` = the tool's exit code (`exitCode` at `ipc-contract.md:535`). `stats` = total time and step count, both real; cost is not.

**Gap.** `cost` per step (omit) and `stats` with a cost figure (omit that stat). No model sub-spans, so a long turn shows one model bar over several tool bars; that is true, if coarse.

**Where.** A per-turn "what happened" view; joins the run drawer and the Analytics error list (`analyticsTypes.ts:37-44`).

**Value / effort / risk.** Medium value, M effort, M risk (the cost stat). Second wave.

## 9. Context meter — PARTIAL

**Props.** `parts: ContextPart[]` `{key, label, tokens, items?}`, `limit`, `warnAt?`, `message?`, `onCompact?`, `compacted?`, `onUndo?`, `hint?`.

**Real source.** `limit` = `contextSize`, used total = `contextUsed`, both provider-reported and nullable (`types.ts:395-399`), with an "estimated" flag (`:399`) and a measurement-model guard already implemented (`ContextWindowIndicator.tsx:27-33`). Today's indicator shows used, size, percent and quota.

**Gap two ways.** (a) `parts` has no source: the providers report a total, not "files 18.2k, tool output 6.1k". (b) `onCompact` has no RPC: compaction happens inside the provider; the app only records a `context_reset` notice when it did (`types.ts:274-277`). A Compact button would be dead.

**Fabrication trap.** Inventing the parts split is the most tempting lie in this list because the ring looks wrong with one part. It is still invented. Honest use: one part, labelled "Used", and no Compact button.

**Where.** Replaces `ContextWindowIndicator.tsx` in the composer footer.

**Value / effort / risk.** Medium value, L effort (a parts model would need provider work), **H risk**. Recommendation: hold until we decide whether an estimate from turn usage is acceptable to show as "estimated".

## 10. Run cost — MOCK-ONLY AS DESIGNED

**Props.** `used`, `budget`, `capAt?`, `capOn?`, `status?`, `rows?: RunCostRow[]`, `actionLabel?`, `onAction?`, `title?`.

**Real source.** `used` can be a real number where the provider reports a cost: `reportedCostDecimal` on the usage row (`docs/ipc-contract.md:553`) or the analytics cost buckets (`analyticsTypes.ts:46-55`), and token counts are always real (`ipc-contract.md:537`). `rows` can be input/output/reasoning tokens and a tool-call count.

**Gap.** `budget` and `capOn` have no engine: budgets are retired and `budget.*` answers `unsupported` (`AGENTS.md` 12 October amendment; `docs/ipc-contract.md:543`). There is no pause-at-cap. `automation.spendCheckUsd` exists but is a check-in on a schedule, not a run cap (`types.ts:139-140`).

**Fabrication trap.** `budget` is a required prop. Passing an invented number draws a bar against a cap that cannot stop anything; passing `used` alone leaves the ring meaningless; and an unpriced model must stay `null`, never `0` (`ipc-contract.md:588`).

**Where.** Would join the usage popover (`QuotaBar.tsx`) and the run view. Recommendation: **do not adopt as designed.** If the owner wants live spend, build a Retinue-shaped "spend so far, provider-reported, unknown where unknown" panel instead.

## 11. Toast stack / Toast — PARTIAL

**Props.** `toasts: ToastData[]`, `onDismiss`, `expanded?`, `max?`; Toast adds `stepsOpen?`, `paused?`, `from?`.

**Real source.** The window already raises undo toasts from one small store (`apps/desktop/src/ui/undo.ts:1-28`, 8-second window) and renders them. Background jobs exist as automation runs: `automation.run.changed` / `automation.run.finished` (`docs/ipc-contract.md:128`) with per-run status and cost (`types.ts:97-108`).

**Gap.** `ToastData` carries `steps[]` and a `progress` notion that a schedule run does not report step by step; a run has status and start/end only. A toast per run is honest; a stepper inside it is not.

**Where.** Replaces the undo toast surface (`ExperimentalFeatures.UndoToasts`, per `undo.ts:1-4`) if it can keep the undo action and the 8-second contract.

**Value / effort / risk.** Low-medium value, S effort, L risk. Not a priority.

## 12. Status pill — READY

**Props.** `state?` `'idle'|'thinking'|'reading'|'working'|'waiting'|'done'`, `label`, `meta?`, `file?: {name, type?}`, `action?`, `progress?`, `variant?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `state` | session state + current tool | `taskStatus` already maps every state to a word (`WorkingBotsPanel.tsx:17-35`); thinking → `thinking`, a read tool → `reading`, other tools → `working`, `waiting_permission` → `waiting`, last turn completed → `done` |
| `label` | the bot's own note first, then the tool | `doingNowFor` (`doingNow.ts:32-39`), `session.workingNote` (`types.ts:351`) |
| `meta` | plan progress "2 of 4" | `types.ts:326-333`; completion count as in `TurnPlan.tsx:39` |
| `file` | the file a tool is touching | `detail.path` (`doingNow.ts:20-23`) |
| `action` | "Needs you" | pending permission (`types.ts:406-422`) |

**Gap.** `progress` (0 to 100) is not tracked; leave it out for the pill variant and it draws nothing.

**Where.** The composer footer's "Waiting for …" line, and the sidebar presence dot (`StatusDot.tsx`, `sessionActivity.ts:1-17`). Highest-visibility, lowest-effort component in the set.

**Value / effort / risk.** High value, S effort, L risk. **Recommended as the first component to render** to prove the kit inside Retinue.

## 13. Step loader — READY

**Props.** `steps: Step[]` `{label, done?}`, `current` (index; `length` or more = all done), `loader?`, `doneLabel?`, `open?`.

**Real source.** `steps` = the plan's items (`types.ts:326-333`); `current` = the index of the first `in_progress`, or `items.length` when the turn completed (`TurnPlan.tsx:38-52` renders exactly this data). `done` = a per-step completion label, which is the step's own text.

**Gap.** None. Do not use `PLAN_STEP_MATCH_THRESHOLD` heuristics (`planProgress.ts:56-70`) to mark steps: the daemon's plan already carries `completed`.

**Where.** Replaces `TurnPlan.tsx` inside the conversation.

**Value / effort / risk.** High value, S effort, L risk. Pairs with Thinking in the same PR.

## 14. Thinking states — READY (cosmetic)

**Props.** `variant?`, `steps?: string[]`, `current?`, `interval?`, `seconds?`.

**Real source.** `steps` = the titles of the turn's tool rows, in order; `current` = the running one. `seconds` = turn elapsed.

**Gap.** None of consequence. It is an indicator, so it can replace the "Waiting for Claude…" line without any new mapping.

**Where.** The empty state of a working conversation.

**Value / effort / risk.** Cosmetic value, S effort, L risk. Fine as a filler while the bigger ones land.

## 15. (Reference) where the current state words live

For whoever builds these: `taskStatus` (`WorkingBotsPanel.tsx:17-35`) is the single source of the words "Working / Waiting / Waiting for you / Limited / Done / Failed / Cancelled", and `presentedSessionState` (`sessionOutcome.ts`) resolves the settled outcome. Any new component must use those, not re-derive state, or two surfaces will disagree about the same conversation. `companionStatus.ts` does the same for the companion.
