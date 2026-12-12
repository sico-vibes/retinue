# Group: Tools and knowledge

Twelve components for what the agent can reach, what it read, what it produced and what runs on a schedule. Four of these are whole-page wins with data already stored; three have nothing behind them and should not be built.

Read with [README.md](README.md). Ratings: **ready**, **partial**, **mock-only**.

| Component | Rating | Replaces / joins |
| --- | --- | --- |
| Terminal stream | **ready** | `TerminalDock` tool tabs, tool output in `ActivityDetails` |
| Citation hover card | **mock-only** | - |
| Source stack | **partial** (`relevance` invented) | nothing today |
| Tool rail | **not applicable** | - |
| Zoom bar | **not applicable** | - |
| Run drawer | **partial** | `TaskTimeline.tsx`, `TasksView.tsx` |
| Command palette | **ready** | `QuickSwitcher.tsx` |
| Team memory | **ready** | `MemoryPage.tsx` |
| Tools and connections | **ready** | `ConnectorsPage.tsx` |
| Knowledge sources | **mock-only** | - |
| Recurring jobs | **ready** | `SchedulesView.tsx` |
| File explorer | **partial** (no tree RPC) | nothing today |

## 1. Terminal stream — READY

**Props.** `cwd`, `entries: TerminalEntry[]` where an entry is a command `{command, output: (string | {text, tone?})[], status: 'running'|'ok'|'failed'|'stopped', exitCode?, duration?}`, a note `{kind:'note', text}`, or an edit `{kind:'edit', file, added?, removed?, diff?: string[], status?}`; plus `status?`, `elapsed?`, `summary?`, `tail?`, `onStop?`, `onCopy?`, `labels?`.

**Real source.** Two honest sources, and the component can take either:

| Source | Evidence |
| --- | --- |
| A command the agent ran | tool row: `command`, `state`, `exitCode`, `startedAt`, `completedAt` (`docs/ipc-contract.md:535`); output is the daemon's bounded merged `output` (`apps/desktop/src/ui/liveOutput.ts:3-7`) |
| A file it edited | file row: `path`, `operation`, `addedLines`, `removedLines` (`docs/ipc-contract.md:536`); changed lines from `session.git.diff` |
| `cwd` | the conversation's `projectPath` (`types.ts:356`) |
| `status` | the turn's outcome (`docs/ipc-contract.md:582`, `taskStatus` in `WorkingBotsPanel.tsx:17-35`) |
| `onStop` | `session.cancel` (`ipc-contract.md:137`) |
| `tail` | `TAIL_LINES = 24` (`liveOutput.ts:28`) |
| A real shell too | the daemon's terminal: `terminal.list/open/state/write/close` (`ipc-contract.md:352-357`) and `terminal.output/exit/changed` events (`:367-370`), rendered by `TerminalDock.tsx:30-35` |

**Gap.** One truth to keep: **how much streams depends on the provider**, and the window already says so honestly (`liveOutput.ts:20-26`: Codex streams, Claude reports at the end, OpenCode maybe). The component's `status: 'running'` therefore sometimes shows a spinner with no output. Keep the note; it is the difference between honest and misleading.

**Where.** Two placements: (a) the conversation's step detail, replacing the current command-plus-tail rendering; (b) the bottom dock's "watch a tool" tab (`TerminalDock.tsx:8`, `LiveToolView.tsx`).

**Value / effort / risk.** High value: every coding turn is commands and edits. M effort. M risk: do not merge a real shell's raw stream into a tool entry, they are different evidential classes (one is the owner's shell, one is the agent's tool call).

## 2. Citation hover card — MOCK-ONLY

**Props.** `text` with `[n]` markers, `sources: CitationHoverCardSource[]` `{mark, color, site, title, quote, meta?, href?}`, `open?`.

**Real source.** None. No daemon event, row or message field maps a sentence of a reply to a passage. Coding agents do not emit citations; Retinue deliberately does not parse provider prose.

**Fabrication trap.** The whole component is the claim "this sentence came from that passage". Faking it from "files the agent read" would be a citation to a document we never opened at that sentence.

**Where.** Nowhere.

**Value / effort / risk.** Do not build.

## 3. Source stack — PARTIAL

**Props.** `children?`, `sources: StackSource[]` `{kind, title, host, relevance: 0-1, mark, color, onOpen?}`, `filters?` (defaults All, Web, Files, Figma), `filter?`, `open?`.

**Real source.** `title` and `host` are real: a file path and its parent folder from a read tool row (`detail.path`, `doingNow.ts:20-23`), or a URL and its host from a fetch tool row (`doingNow.ts:11-13,26-27`). `kind` is `file` or `web`. `onOpen` works for a path (open in editor/Explorer) and a URL (safe external open, `openSafeLink.ts`).

**Gap.** `relevance` (0 to 1, drawn as a bar) has no source: we know what was read, not how much it mattered. `filters` would offer "Figma" which Retinue never produces.

**Fabrication trap.** A relevance bar sorted descending is a ranking we did not compute. Either drop the bar (the component tolerates it? — it is required in the type, so we would edit our copy) or order by read time and say so.

**Where.** Under an answer, replacing nothing today; it would be a new "what this turn read" summary. Thinking/Reasoning trail already covers the same ground better.

**Value / effort / risk.** Low-medium value, S effort, M risk. Prefer Reasoning trail's `sources` list.

## 4. Tool rail — NOT APPLICABLE

**Props.** `value`/`onChange` over a fixed set: `select | hand | sticky | pen | eraser | shape | arrow | text | comment`.

**Real source.** None, and none needed: these are whiteboard tools. Retinue has no canvas.

**Where.** Nothing. (If the Whiteboard template ever lands, this is its rail, not an agent component.)

## 5. Zoom bar — NOT APPLICABLE

**Props.** `zoom`, `steps`, `onUndo`, `onRedo`, `onFit`, `canUndo`, `canRedo`.

**Real source.** None. There is no canvas to zoom. The undo/redo half exists in spirit (`undo.ts`), but the bar's controls are zoom-shaped.

**Where.** Nothing today.

## 6. Run drawer — PARTIAL

**Props.** `runId`, `label?`, `state: 'running'|'waiting'|'passed'|'failed'|'stopped'`, `time`, `tokens?`, `cost?`, `steps: RunDrawerStep[]`, `spans: RunSpan[]`, `log: RunLogLine[]`, `waiting?: {step, title, detail?}`, `onApprove?`, `onReject?`, `onStop?`, `onRunAgain?`, `tab?`, `level?`, `follow?`, `expanded?`, `height?`, `selected?`.

**Real source.** A Retinue "run" is a **task run**: `task.runs` returns each attempt with state and decision (`docs/ipc-contract.md:301`), `BoardTaskRun` carries it (`types.ts:838-849`), and the task's state machine is `unassigned → queued → running → needs_you → awaiting_review → done | failed` (`types.ts:790`). `spans` are the run session's tool rows; `log` is their output; `waiting` is a pending permission plus the task in `needs_you`; `onApprove`/`onReject` are `task.review` decisions (`done | needs_changes | not_done`, `ipc-contract.md:300`); `onStop` is `task.stop` (`:299`); `onRunAgain` is `task.dispatch` (`:295`). `tokens`/`cost` are per turn where the provider reports them (`:537`, `:553`).

**Gap.** `steps: RunDrawerStep[]` expects a workflow's ordered steps; a task has a plan (`types.ts:326-333`), not a fixed step list. Use the plan; "Data" per step has nothing behind it.

**Fabrication trap.** `cost` per run is only real when the provider reported it; an unpriced model stays null (`ipc-contract.md:588`). Show "not reported" rather than `$0.00`.

**Where.** `TaskTimeline.tsx` and the Tasks board's detail pane.

**Value / effort / risk.** Medium value, M effort, M risk. Good after Recurring jobs, same "run history" mental model.

## 7. Command palette — READY

**Props.** `items: CommandPaletteItem[]` `{group, icon, label, keys?, hint?, tone?}`, `query?`, `onRun(item)`, `onAsk(query)`, `onClose`, `placeholder?`, `status?`.

**Real source.** `QuickSwitcher.tsx:1-23` already builds exactly this: grouped items (conversations, bots, projects, new conversation, new bot, usage, settings, search, agents, look, remote, tour, shortcuts, details, what's new) with an icon per kind and a ranker (`quickSwitcherModel.ts`), opened by a shortcut (`useQuickSwitcherShortcut.ts`, bindings in `shortcuts.ts`). `onAsk` = start a turn with the typed text (`session.prompt`, `ipc-contract.md:105`) or hand it to the Manager.

**Gap.** None structural. It should keep two Retinue behaviours: results ranked by the current model (`rankQuickSwitcherItems`) and the `#`/`@` conventions.

**Where.** Replaces `QuickSwitcher.tsx` wholesale.

**Value / effort / risk.** Medium value, M effort, L risk (it is a self-contained overlay). A safe candidate if the owner wants a visible "this is designme inside Retinue" moment early.

## 8. Team memory — READY

**Props.** `kinds: MemoryKind[]` `{value, label, color}`, `memories?: MemoryItem[]` `{id, kind, text, source?, isNew?, used?...}`, `activity?`, `filter?`, `onEdit`, `onForget`, `onRestore`, `undoFor?`, `title?`, `icon?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `kinds` | the five record kinds | `types.ts:41` (`fact \| preference \| decision \| procedure \| reference`), labelled in `MemoryPage.tsx:24-30` |
| `memories` | `memory.list` | `docs/ipc-contract.md:130`; `MemoryRecord` at `types.ts:37-52` |
| `id`, `text` | `id`, `title` + `body` | `types.ts:39-43`; the component shows one `text`, join or use the title |
| `source` | the scope | `scope` + `scopeLabel` (`MemoryPage.tsx:32-35`): the bot, the project, or Everyone |
| `isNew` | agent-written and unreviewed | `origin:'agent'` + `reviewed:false` (`types.ts:47-48`); approval is `memory.approve` (`ipc-contract.md:134`) |
| `onEdit` | `memory.update` with optimistic version | `ipc-contract.md:133` (`expectedVersion`) |
| `onForget` / `onRestore` | soft delete / restore | `ipc-contract.md:135-136`, plus the 8-second undo window the app already uses (`undo.ts:9-10`) |

**Gap.** `used` ("used in 14 answers") and `activity` are not tracked: memory has no usage counter. Omit them; the component tolerates both being absent.

**Where.** Replaces `MemoryPage.tsx` (the whole page), with `BotMemoryGroup.tsx` as the per-bot variant.

**Value / effort / risk.** High value, M effort, M risk (keep the version conflict honest: a stale edit must surface the daemon's `conflict`, `ipc-contract.md:133`).

## 9. Tools and connections — READY

**Props.** `tools?: ToolConnectionsTool[]` `{key, name, detail?, brand?, icon?, color?, permission?: 'off'|'ask'|'allow', status?, note?}`, `available?`, `onConnect`, `onTest?`, `testing?`, `onReconnect?`, `title?`, `status?`, `healthy?`.

**Real source.** `Connector` and `ConnectorTool` already carry everything (`apps/desktop/src/ui/ConnectorsPage.tsx:18-19`):

```
Connector     { id, name, url, auth: 'none'|'token'|'oauth', enabled, status: 'ok'|'error'|'unchecked', detail, toolCount, unattended, lastCheckedAt }
ConnectorTool { name, title, description, readOnly, rule: 'ask'|'allow'|'deny' }
```

`permission` maps `rule` directly: `ask → ask`, `allow → allow`, `deny → off`. `status` maps `ok → healthy`, `error → error` with `note = detail`, `unchecked → …`. RPCs: `connector.list/add/update/remove/test/tools/tool.rule` (`crates/retinue-daemon/src/router.rs:87`) and `connector.oauth.start/status/cancel` (`:90`) for `onReconnect`. `onTest` = `connector.test`; `healthy` = every row ok.

**Gap.** `available` (what can be connected) is a curated catalogue (`CatalogueEntry`, `ConnectorsPage.tsx:20`), real. `detail` per tool is the tool's `description`, real.

**Fabrication trap.** None. One rule: a tool's `readOnly` is a claim the connector made; do not derive a permission from it.

**Where.** Replaces `ConnectorsPage.tsx`, and joins `ConnectionsPage.tsx` if the two are ever merged.

**Value / effort / risk.** Medium-high value (this is where trust in the agent lives), M effort, L risk. Ready for the first wave after the conversation components.

## 10. Knowledge sources — MOCK-ONLY

**Props.** `sources: KnowledgeSource[]` `{key, name, kind, count, unit, state, done?, synced?, error?, fix?, note?, chunks?}`, `onUpload`, `onAddWebsite`, `folders?`, `onConnectFolder`, `onResync`, `onRemove`, `onFix`.

**Real source.** None. There is **no retrieval index** in Retinue. `crates/retinue-daemon/src/knowledge.rs:1-13` is the Manager's structured profile and playbook, not documents. Memory stores notes (`types.ts:37-52`), not chunks. Connectors expose `toolCount`, not pages.

**Fabrication trap.** `count`, `chunks`, `done`, `synced` and an indexing bar are all measurements of an index that does not exist. Anything shown here would be invented progress.

**Where.** Nowhere until a real index exists. If Retinue ever adds project-wide retrieval, this is the right shell for it.

**Value / effort / risk.** Do not build. Note it as the one component to revisit if retrieval lands.

## 11. Recurring jobs — READY

**Props.** `runs?: ScheduledRun[]` `{key, name, schedule, next?, enabled?, result?: 'passed'|'failed'|'running'|'never', ago?, error?, fix?, fixing?, brand?, icon?, color?}`, `onRunsChange`, `onRunNow`, `onFix`, `onCreate`, `time?`, `hour?`, `title?`, `status?`.

**Real source.**

| Prop | Source | Evidence |
| --- | --- | --- |
| `runs[]` | `automation.list` | `docs/ipc-contract.md:119`; `Automation` at `apps/desktop/src/types.ts:120-145` |
| `name`, `enabled` | direct | `types.ts:123,129` |
| `schedule` in words | cron or once, rendered | `describeSchedule` (`automationSchedule.ts:96`), today in `SchedulesView.tsx:17-20` |
| `next` | `nextRunAt` | `types.ts:131`, `describeNextRun` (`automationSchedule.ts:112`) |
| `result`, `ago` | `lastRun.status`, `lastRun.finishedAt` | `types.ts:136`, `AutomationRun` (`types.ts:97-108`), `RUN_STATUS_LABEL` (`automationSchedule.ts:130`) |
| `error`, `fix` | `pauseReason`, `consecutiveFailures` | `types.ts:133-134`, `runReasonText` (`automationSchedule.ts:145`) |
| `onRunsChange` (pause/resume) | `automation.pause` / `automation.resume` | `ipc-contract.md:122-123` |
| `onRunNow` | `automation.run_now` | `ipc-contract.md:125` |
| `onCreate` | `automation.create` | `ipc-contract.md:118`; presets "Every day / Every Monday / Custom days" fit cron |
| `fix` action | retry / resume, e.g. after `auto_failures` | `resume` clears failures (`ipc-contract.md:123`) |

**Gap.** `onFix` must be one of the two honest repairs: resume (after auto-pause) or fix the agent's sign-in. Do not offer "Reconnect Figma"-style actions there is no connector for.

**Where.** Replaces `SchedulesView.tsx` (the whole list), with `ScheduleOverview.tsx` as the summary.

**Value / effort / risk.** High value (schedules are how bots work unattended), M effort, M risk (the unattended rules: never `bypass`, `approvalMode` only `plan|auto`, `ipc-contract.md:118`; a card must not create a `bypass` job).

## 12. File explorer — PARTIAL

**Props.** `tree: FileExplorerNode[]`, `open?`, `selected?`, `query?`, `onlyChanged?`, `summary?`, `fileIcon?`.

**Real source.** `onlyChanged` is real: `session.repository` lists every changed file with its change kind, for four scopes (`docs/ipc-contract.md:452`), rendered by `ChangesView.tsx:16-21`. `fileIcon` exists (`FileTypeIcon.tsx`). A specific file's content opens in `DocumentPane.tsx`/`PdfViewer.tsx`.

**Gap.** The **tree** is not available: there is no "list this folder" RPC. `project_search.rs` searches names, `repository.rs` lists changes. A tree needs a new, bounded read (one folder at a time, inside the project, no symlink escape) — a real capability with real path rules, not a cheap add.

**Fabrication trap.** None, but a partial tree built from "files the agent touched" would look like a project explorer and lie about what exists.

**Where.** A new side pane in a conversation (beside Changes). Not a replacement.

**Value / effort / risk.** Low-medium value, M-L effort, M risk (a new filesystem surface, so `docs/reference/invariants.md` review). Defer.
