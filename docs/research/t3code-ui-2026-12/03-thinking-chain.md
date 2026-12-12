# 3. The thinking chain

T3 Code: `apps/web/src/components/chat/MessagesTimeline.logic.ts`, `TimelineWorkGroupRows.tsx`, `TimelineWorkEntryRow.tsx`, `ThreadSubagentsPanel.tsx`, `packages/client-runtime/src/work-log/`. Retinue: `apps/desktop/src/ui/thinking.ts`, `ActivityDetails.tsx`, `WorkingMark.tsx`, `App.tsx`.

---

## What T3 does

### While it streams: one live line, then the work log

Reasoning is a work-log item (`itemType: "reasoning"`), rendered in a work group (`TimelineWorkGroupRows.tsx:70-116`). While a turn runs:

- A live thought line is produced by `liveThoughtLine` from the client runtime (`TimelineWorkGroupRows.tsx:5-8`), so the last thought is shown without re-parsing the whole transcript.
- Rows carry an `ActivityShimmerOverlay` from `TimelineRowParts` (`:47`); the words move, the structure does not.
- The elapsed timer is a live text node ticked by `tickTextContent(() => formatWorkingTimerNow(createdAt, …))` (`:118-126`), so React does not re-render the row every second.
- If the group is an expanded tool group containing only reasoning, it renders `ReasoningTraceContent` (`:88-90`); otherwise each entry is a `SimpleWorkEntryRow` (`:103-115`).

### After it settles: fold behind "Worked for…" (#48522)

`MessagesTimeline.logic.ts` builds a fold per turn:

- It hides intermediate entries below the fold unless they are a compaction, a persistent resource card, a live subagent, a retained assistant reply, or a visible failure (`:1360-1377`).
- It computes elapsed time from the run's `startedAt`/`completedAt` when available, else from the group's start boundary to the last entry (`:1409-1420`).
- The label is **`Worked for 2m 14s`**, or `Worked` when no duration is known (`:1421-1427`). A stopped turn reads **`You stopped after 2m`** or **`You stopped this response`** (`:1394-1396, 1421-1424`).
- A steer splits the turn: work after a steer folds under its own anchor, labelled **`Continued for 40s`** (`:1443-1465`). The top row keeps the whole turn's time, steers included (`:1429-1431`).
- A subagent card after the terminal message is "late" and adds no turn time (`:1397-1410`).

That is the pattern: the chat reads as a short sequence of answers, each with one quiet line that says how long the work took and opens to the full trace.

### Previews bounded, full detail fetched on demand (#48506)

- Compact reasoning has a bounded source and display: `THOUGHT_PREVIEW_SOURCE_MAX_LENGTH = 8_192` and `THOUGHT_PREVIEW_MAX_LENGTH = 2_048` (`TimelineWorkEntryRow.logic.ts:210-235`). The compact row is cheap; it keeps formulas and flattens other Markdown into label text (`:227-233`).
- The full item detail is fetched only when a row opens: `turnItemNeedsDetailFetch(item)` (`packages/client-runtime/src/work-log/itemDetail.ts:318`), `useTurnItemDetail` (`TimelineWorkEntryRow.tsx:65-67`), with a stable revision key so a streaming item fetches once rather than per token (`itemDetail.ts:311-316`).
- The expanded row renders a `V2ItemInspector` with the fetched output (`TimelineWorkEntryRow.tsx:71`), and command output is streamed as a bounded preview while running.

The lesson is not the page size; it is that **closing a row must not cost the full payload**, and opening one fetches exactly that row.

### Subagents (#49751)

`ThreadSubagentsPanel.tsx`:

- Derives a per-thread overview from runtime subagents (`deriveThreadSubagentsOverview`, `:22-25`) and descendant shells (`useDescendantSubagentShells`, `:58-65`).
- One row per subagent: title, status summary (`summarizeSubagentStatuses`), elapsed (`deriveSubagentElapsedMs`), a relationship icon, a tooltip with detail (`SubagentTooltipContent`), and actions: **Stop** (`resolvePanelSubagentStopTarget`) and **Open** (a side thread) (`:84-93`).
- Terminal statuses are treated differently from active ones (`isTerminalSubagentStatus`, `:16-21`); a stopped row settles rather than disappearing.
- `ChildThreadApprovals.tsx` and `ProviderSubagentBar.tsx` surface a subagent's approvals in the parent.

---

## What Retinue does

### Thinking is one quiet line, off by default

`thinking.ts:1-6` states the rule: off by default behind `chat.showThinking`, showing the **newest** thought of the running turn, cut to its last sentence. It never leaves the computer; the daemon drops thinking for every paired device (`:1-3`, `remote/policy.rs`).

- `lastSentence` flattens Markdown and caps at 300 characters (`:10-16`).
- `thoughtsByTurn` maps each turn id to `{ text, count }`, the newest thought and how many the turn had (`:19-29`).
- `App.tsx:3044` computes the map only when the setting is on; `App.tsx:3480` passes the turn's thought into `ActivitySummaryLine`.

### The activity line is the working line

`ActivitySummaryLine` (`ActivityDetails.tsx:215-241`) is one row:

- While the turn runs, it is also the working line (`live`), so the conversation shows one row, not two (owner, 3 December 2026, `:215`). `WorkingMark` draws the lattice loader and the timer.
- The summary clauses are compact: commands, files, searches, edits, sub-agents, other (`activityClauses`), plus a thought count ("thought 3 times") once settled (`:218-231`).
- While running, the newest thought is one line with a Brain icon under the summary (`:236`). When settled, the same line appears only if the group is open (`:237`). No fetch is involved; the text is already in the session.
- Expanding the row shows `GroupedSteps`, grouped as **Sub-agents, Commands, Files, Searches, Edits, Other** (`:243-255`).

### Working versus thinking

`WorkingMark.tsx:15-19`:

- The lattice loader is the working mark; the timer counts the whole turn.
- Thinking and doing look different: while a tool runs, the words say the step ("Running npm test") and **only the words shimmer** (`:5-8`, design-language "Working step").
- Issue #11 (6 December 2026): **no icon beside the loader**; the moving dots already say it is working (`:8`).
- The owner's rule is explicit: **never animate an icon to mean busy** (`design-language.md`, "Working step").

### What is missing, precisely

- **No per-turn fold.** `ActivitySummaryLine` groups by activity group, not by turn, and nothing computes "Worked for 2m 14s". A long turn leaves every group expanded in the transcript.
- **No steered-segment anchor.** Retinue supports steer (`composerDelivery.mode`), but the transcript has no "Continued for…" split.
- **No bounded reasoning preview.** `lastSentence` is already short, but the full reasoning message is in the transcript and rendered when the group opens. There is no "preview now, full trace on demand" distinction.
- **No subagent panel.** Sub-agents appear only as a step category inside a group (`:243-255`); there is no list with status, elapsed, stop and open. Delegations have `DelegationGroup` and `SubbotViews`, but that is the CEO's delegation UI, not a thread's own subagents.

---

## Concrete changes, ranked

### 1. Fold each settled turn behind "Worked for…" (value 5, effort M)

**Behaviour.** When a turn settles:

- Show one header row above the turn's activity: `Worked for 2m 14s` (or `Worked` when no time is known), with a chevron.
- Collapse the turn's intermediate activity rows under it. Keep visible: the final assistant reply, any failure, any approval or question, image-making cards, file-change cards, and anything the owner marked persistent.
- Clicking the header expands the full trace in place, at the same scroll position.
- A stopped turn reads `You stopped after 2m`; a failed turn keeps its error card visible and labels the header `Worked for … · 1 failed`.
- If a steer split the turn, work after it folds under `Continued for 40s` (T3 `MessagesTimeline.logic.ts:1443-1465`).

**Where to build.** A `TurnFold` component in `ActivityDetails.tsx` or a sibling; state keyed by `sessionId:turnId`; reuse `Collapse.tsx` (grid rows 0fr→1fr, 180ms, instant under reduced motion — design-language "Folding animates"). Compute elapsed from the first activity's `startedAt`/`createdAt` to the turn's end (`session.messages` with `turnId`, the same data `thoughtsByTurn` walks).

**Why.** It is the single biggest readability change in the chat, and Retinue already has the grouping data. It also makes the thinking line meaningful: one line per turn, not one per group.

**Risks.** Do not hide a waiting approval or a failure. T3's rule is explicit (`:1366-1375`); Retinue's "Needs you" depends on the approval staying reachable. Keep the header's chevron and the row's keyboard focus.

### 2. Reasoning preview in the header, full trace on expand (value 4, effort S–M)

- While collapsed, show the last sentence (already computed by `lastSentence`) beside the Brain icon in the fold header, not as a separate paragraph.
- On expand, render the full reasoning entries in the work log, with Markdown preserved. Cap the initial render (for example the first 8 KB and the last 2 KB) and add "Show all" for the rest; this mirrors T3's bounded preview (`TimelineWorkEntryRow.logic.ts:213-235`) without a new daemon call.
- Keep `chat.showThinking` as the master switch: off means no preview, no Brain line, and the fold still works.

**Why.** This makes the thinking chain discoverable without turning the transcript into a wall of reasoning, and it respects the owner's off-by-default choice.

### 3. A subagent panel in the rail (value 4, effort M)

- Add a "Sub-agents" card to the conversation rail, above or below the Workspace card. One row per subagent/delegation: name, status word, elapsed, Stop (confirmed in place), Open.
- Use the existing delegation records (`delegations.ts`, `DelegationGroup.tsx`) for delegated work; for a coding agent's own subagents, use the "Sub-agents" activity category already produced by `activityCategory` and `STEP_GROUPS` (`ActivityDetails.tsx:243-255`).
- Keep the rule that a row only navigates; the decision (an approval or question) stays on the original card. This matches the "Needs you" rule (`design-language.md`, "Needs you").
- Do not add a new daemon RPC unless the current subagent data has no status; a first version can derive status from the activity entries and the delegation record.

### 4. Extend the bounded-output idea to reasoning (value 3, effort S)

Retinue already does this for command output: a running command shows the last 24 lines ("Live output"), full output once done (design-language "Work log output", `ActivityDetails.tsx`, `liveOutput.ts`). Apply the same sentence to reasoning in the expanded row: "Showing the last N lines · Show all". This is copy and a slice, not a new feature.

### 5. Keep Retinue's motion rules, and say so in the code (value 2, effort S)

- The fold header must not animate an icon. The chevron turns 90°, nothing else moves.
- The settled fold has no shimmer. Shimmer belongs to `WorkingMark` while a tool runs, and only to the words.
- A reduced-motion user gets an instant open/close and no timer tick animation.

---

## What not to copy

- T3's per-row shimmer overlay on every activity row. Retinue allows shimmer in exactly one place, the working step's words (`design-language.md`).
- Its `Worked for` label styling and monospace timer. Use the existing `settings-row`, `--text-3` and `--font-ui`.
- Its fetch-per-item architecture. Retinue's session already holds the messages; the bounded preview is a rendering decision, not a protocol change.
- Its subagent route model (side threads as full routes). Retinue's side conversations already exist; the panel should open them, not introduce a second navigation model.
