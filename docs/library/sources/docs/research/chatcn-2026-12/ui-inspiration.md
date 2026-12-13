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

## Deeper pass: the free components, one by one

The owner, 13 December 2026: "you only picked a handful of components and missed a lot … do a deeper dive to see how nice they are and see if anything will fit". The Director opened each free component's preview that touches what Retinue shows. The verdicts:
- **Fits** means it is adapted in Retinue's own CSS.
- **Have** means Retinue already does it.
- **No** means it clashes with the design rules or the product.

### Agent work

| Component | What it does well | Verdict for Retinue |
|---|---|---|
| Tool call, file read, search code, web search, MCP | One line: icon, bold verb, mono target, muted duration on the right; a spinner while running | **Fits**, item 1 |
| Trace group | Collapses a run of the same kind: "Reading 6 files · src/lib/runs.ts · 2 s", with the current file shown while live | **Fits**: a run of reads or searches folds into one line that names the current target |
| File edit | "Edited path +5 −3 210 ms", a unified mini diff with line numbers and row tints | **Fits**, items 1 and 2 (the +/− counts in the line) |
| Bash / terminal | "Running `pnpm build` 2 s", a monochrome terminal block with Stop | **Have** (live terminal dock); borrow the one-line header only |
| Todo list | "Todos 1 of 7" header, a hairline progress rail, check circles, a spinner on the current item | **Fits**, item 3; the hairline rail replaces a bar, as no pills are allowed |
| Reasoning | "Thinking 2 s · current thought" while live, then "Thought for 12 s" | **Fits**, item 4 |
| Subagent | "Explore agent · Searching for … · 2 tools · 1 s" | **Have** (side conversations under the parent); borrow the tool count and time on the row |
| Changed files | "Review changes 6 files +76 −23", M/A/R/D letters, dimmed folders, a five-cell size bar | **Fits**: the turn's change summary gets status letters and the five-cell bar (cells, not a pill) |
| Test results | "Tests 9 of 13 · 1 failed · 7 passed · 1 skipped", files grouped, durations | **Fits later**: needs a parser for test output; propose as its own task |
| Queued messages | "3 queued · Steering goes in at the next step", edit, remove, drag handle | **Have**; styling only |
| Checkpoint | A hairline divider under a prompt, "Checkpoint · 15:42", "Restore to here" on the right | **Fits** with Retinue's file revert: a divider per turn that changed files |
| System notice | Centred hairline divider with a short line: "Context compacted · 46 messages summarized · View summary" | **Fits**: model switches, compaction, a bot joining, memory updates |
| Thread summary | "Catch up · 86 messages since yesterday": summary, decisions, open questions | **Fits later**: needs a model call; propose with the CEO's daily report |
| Message error | A titled block with one sentence and the fix: Retry, "Retry in 41 s", "Start new chat" | **Fits**: Retinue's error rows get a title, one sentence and the action |
| Commit card | The commit message streams in, then the branch and a hash | **Fits** with handoff and the merge card: show the message and branch the same way |
| Stack trace | App frames in front, framework frames folded ("6 frames from node_modules") | **Fits later** inside code blocks that look like a trace |
| Context meter | A small ring and a percentage; colour only near full; "Compacted" state | **Have** (context ring); add the "Compacted" state |
| Agent notification | Toasts for Needs input, Done and Failed that stack and fan out on hover | **Have** (island and companion); no change |
| Approval inbox, permission mode, approval mode | A list of waiting approvals; a mode chip | **Have** (Needs you, approval modes) |

### Composer and shell

| Component | Verdict |
|---|---|
| Prompt input, send button that becomes Stop, model picker, reasoning effort, dictation | **Have** |
| Context chips, mention menu, slash menu, upload queue | **Have**; the upload queue's per-file progress line is worth matching |
| Command palette, chat search, keyboard shortcuts | **Have** (Ctrl+K, search, shortcuts sheet) |
| Chat header (title, branch chip, model chip, state with time) | **Fits**, item 6 |
| Chat sidebar with grouped dates | **Have** |
| Rate-limit banner, usage meter, cost display, model status | **Have** (usage bars, honest unknown prices) |

### Content

| Component | Verdict |
|---|---|
| Code block with file header, copy, line numbers, fold | **Fits**, item 5 |
| JSON viewer (collapsible keys) | **Fits later**: tool output that parses as JSON |
| ANSI output | **Have** in the terminal dock; the thread's command output could read ANSI colour too |
| File card, link preview, snippet | **Have** (attachments, file chips) |
| Suggestions, follow-ups after a reply | **No** for now: the owner's bots are not a chatbot; the CEO's next steps already come as cards |
| Message actions (copy, retry, edit, branch) | **Have** |

### Microinteractions

The microinteractions page mostly shows motion Retinue already follows: a shimmer on the live line, numbers that count, and a spinner that becomes a check. What is new is that **a step's spinner turns into a check in place**, and **the duration settles when the step ends**. Retinue keeps one shimmer and honours reduced motion.

### What this adds to the plan

After the first batch (items 1 to 4):
- system notice dividers;
- the change summary with status letters and the five-cell bar;
- trace groups for runs of reads and searches;
- error rows with a title and their action;
- checkpoint dividers with Restore;
- the "Compacted" context state.

Each comes with:
- a demo entry and a fixture;
- a mounted test;
- a Haze and Stone check.

Test results, the thread summary, the JSON viewer and stack traces need new parsing or a model call. Each is its own task.
