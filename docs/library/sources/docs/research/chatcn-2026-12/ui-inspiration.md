# chatcn as inspiration for Retinue's own UI

The Director, 13 December 2026. The owner's brief: "I showed you chatCN to get inspired for our UI, not to get functions from it." This page compares the two side by side. It reads chatcn's *Coding agent* and *Chatbot* blocks (desktop, 1440 × 900) against Retinue's conversation screen (preview, same size). It proposes changes to make in Retinue's own design system, Haze and Stone, with no chatcn code. Grey's [report.md](report.md) covers licence and code.

## What chatcn does that reads better

1. **Every step is a readable line.** A step reads: icon, a **bold past-tense verb** ("Searched", "Read 4 files", "Edited"), the target in monospace (`src/lib/runs.ts`), the change size for an edit (`+11 −2`), and the step's duration right-aligned and muted (`254 ms`). A running step shows a spinner and "Running". Retinue folds a turn into one line ("npm test · Ran 1 command · used 1 tool"). Opened, its rows carry status and title but no duration and no edit size.
2. **An approval sits inside the step that needs it.** An edit waiting for approval shows its diff in place, one sentence on what it does, an "Always allow edit" checkbox, and Deny and Allow at the bottom right. Retinue's approval is a separate card, and the diff is somewhere else.
3. **The plan is pinned above the composer while the turn runs.** It shows a segmented bar, one segment per step and the done ones filled, with the current step and "3 of 5". It opens to the full list. Retinue shows the plan in the thread, where it scrolls away.
4. **The queue is a quiet strip above the composer:** "1 queued · Sends when the agent finishes this run", with edit and remove. Retinue's queue does this already, so this is styling only.
5. **The header says where the work is:** the title, a branch chip (`fix/runs-list-query`), a model chip, and the state with its time ("Running 1 s", "Needs approval").
6. **Reasoning is one line:** "Thought for 1 s", with a chevron that opens it.
7. **Diffs read like an editor.** Line numbers on both sides, a full-width red or green row tint, a file-path header with copy, and the + and − counts in the header. Retinue's diff is close. Code blocks in replies are not: they have no file header, no line numbers and no fold.
8. **Chat beside the workspace.** At desktop width the conversation and a Changes / Terminal pane sit side by side with a draggable divider, and a narrow window folds them into Chat / Changes / Terminal tabs. Retinue has a rail, a changes view and a terminal dock, but not as one resizable split.
9. **The composer stays calm:** a permission-mode chip, a small context ring with its percentage, and a send button that turns into Stop. Effort is a three-way segmented control. Retinue already has each of these.

## What Retinue keeps

Retinue is already ahead in several places, and these stay as they are:
- the look-specific empty state, with bot art and the computed sky;
- the one working line, with its lattice loader;
- employees, delegation, and the side conversations under their parent;
- Needs you;
- usage bars;
- the rich tables and charts.

The written design rules also stand:
- no pills or stadium shapes outside the listed exceptions;
- no coloured ribbons;
- no glow;
- colour only where something is happening;
- one shimmer;
- the companion's corner shape.

## Proposal, ranked

| # | Change | Where | Size |
|---|---|---|---|
| 1 | **Step lines.** Show each step as a verb, the target in mono, the edit size and the duration, in the opened activity and in the live line's current step. The daemon already stamps `startedAt`; read `completedAt` where present. | `ActivityDetails.tsx`, `conversation.ts` | M |
| 2 | **Approval in the step.** An edit or command waiting for approval opens its own step with the diff or the command, one sentence, Always allow, and Deny / Allow. The Needs you routing doesn't change. | `ApprovalCard.tsx`, `ActivityDetails.tsx` | M |
| 3 | **Plan pinned above the composer** while the turn runs, as a segmented bar plus "Current step · 3 of 5". It opens to the list, and settles back into the thread when the turn ends. | `TurnPlan.tsx`, composer | S–M |
| 4 | **"Thought for N s"** as a one-line disclosure, still behind the Show thinking setting. | `thinking.ts`, `ActivityDetails.tsx` | S |
| 5 | **Code blocks** get a file or language header with copy, line numbers past ~12 lines, a fold past ~40 lines ("Show all N lines"), and muted token colours from theme variables. | `SafeMarkdown.tsx`, `theme.css` | M |
| 6 | **Header chips:** branch, model, and the state with its time. | conversation header | S |
| 7 | **Chat and workspace split:** Changes and Terminal as tabs in a resizable pane beside the chat at wide sizes, and folded to tabs when narrow. | `App.tsx`, rail, terminal dock | L |
| 8 | **"Back to the latest" counts what arrived below** ("3 new"), and a sent message is anchored near the top while the reply fills in. | `App.tsx`, `chatScroll.ts` | S–M |

Each change follows the rules for UI work here:
- a demo entry and a preview fixture;
- a mounted test;
- a check in Haze and Stone, light and dark;
- reduced motion respected;
- no change to the companion.

**Suggested first batch: 1, 2, 3 and 4.** Together they make the conversation read like chatcn's coding agent: every step readable, the approval where the work is, and the plan in view. None of them needs a daemon change beyond reading the timestamps that already exist.
