# Status indicators and thinking animation

What this file answers: how does each app say what a conversation is doing right now, without a paragraph, and how
does it animate without becoming noise? It is the prior art behind the corner status card prototype
(`apps/desktop/src/ui/CornerStatusCard.tsx`, `corner-status.html`).

## What Retinue does today (the baseline)

- A tone per state, drawn as an icon with a tooltip: `ProStatusIcon` (`apps/desktop/src/ui/ProBadge.tsx:8`–`38`) —
  `working` (half-filled circle, spins), `needs` (bell, rings), `bad` (filled circle with a cross, shakes), `done` (tick),
  `limited` (a dash). The words are the tooltip and the accessible name.
- A live timer beside it (`WorkTimer`), a blob avatar with a mood (`BlobCanvas`), and a thinking loader set
  (`apps/desktop/src/ui/kits/amicro/thinking-loaders`, ids in `thinking-loaders/ids.ts`).
- Under an installed theme, a status *pill* with a running seconds count (`ui/kits/designme/status-pill/StatusPill.tsx`
  — `thinking`/`reading`/`working` shimmer; `waiting`/`done` still).
- The design rule that constrains all of it: “status colour only when something is happening”
  (`references/design-language.md`).

So Retinue has the *vocabulary*. What the other projects add is the discipline about **which phrase, when**.

## T3 Code

**One row, four phrasings, a shimmer only when there is no number.** `apps/web/src/components/chat/TimelineWorkGroupRows.tsx:346`–`374
`WorkingTimelineRow`:
- “Setting up worktree…” while the worktree is being made;
- “Compacting…” with its own label component while the context is being compacted;
- “Working for 0:42” with a live timer once there is a created-at;
- “Working...” only when no start time is known.
The shimmer (`ActivityShimmerOverlay`, `:370`) is used **only** for the two states with no measurable progress
(`shimmer = isPreparingWorktree || compacting`, `:350`), and the animation is observed for visibility
(`observeVisibleAnimation`, `:366`) so an off-screen row does not animate. The timer uses `tabular-nums` so the text
does not jitter.

**The state is one nullable field, not a string enum of moods.** `packages/contracts/src/orchestrationV2.ts:2666`
`activityRunStatus` is `"running" | null`, with `pendingRuntimeRequest` and `pendingBackgroundTasks` as *separate*
fields (`:2825`–`2829`). A thread is “busy” if any of them is set. This is why T3 can say “waiting on you” (a pending
runtime request) without inventing a state: the *absence* of an approval is data.

**A row per turn boundary.** `apps/web/src/components/chat/MessagesTimeline.logic.ts:2116` inserts an explicit
`working-indicator-row` at the point in the transcript where work started, so the indicator is a *position*, not a
floating badge. Retinue's “working” line is a single element at the end of the transcript.

## Monocode, Orca, Vibe Kanban, OpenBot

- **Monocode** keeps state per session in `src/features/sessions` with a tab strip [listing]; there is no distinct
  animation vocabulary in the files I read.
- **Orca** has `src/main/hang-watchdog` for the *app* being stuck, a different problem [listing]; its per-bot status is
  text in the sidebar [listing].
- **Vibe Kanban** shows task state on a board (todo → in progress → review) [listing]; status is a column, not a dot.
- **OpenBot** models “waiting” explicitly (`src/backend/agent-waits`) [listing], which is the cleanest data model of the
  four: a wait names what it waits for.

## Lessons that shaped the prototype

1. **Prefer the specific phrase over a generic spinner.** “Waiting for you” and “Setting up worktree…” say what will
   happen next; “Working” does not. The corner card's `detail` line is where the specific phrase goes.
2. **Animate only what has no number.** A timer plus a shimmer is two answers to the same question. The prototype's
   badge turns only for `working`; `done` and `error` keep still, `waiting` stays put (a bell that rings is enough).
3. **Shape and colour both carry the state.** Retinue's tones are already colour-distinct, but “working” (amber) and
   “waiting” (blue) are close for a colour-blind reader; a different glyph is the real channel. The prototype uses a
   turning arc, a bell, a tick and a cross for exactly that reason.
4. **The badge must not be the only name.** Every state is also spelled out next to the card's name
   (`.cs-state` renders “Working”, “Waiting for you”, “Done”, “Error”), so a person who cannot see the glyph still reads
   the state.

## What Retinue should take

1. **The four phrasings from T3's working row** — preparing, compacting, timed work, unknown — in the daemon's status
   payload, so the window stops saying “Working” when it could say which of the four it is.
2. **Shimmer only where there is no timer** (T3 `:350`), and stop animating off-screen rows.
3. **A pending-request field next to the running state**, so “waiting for you” is the presence of an approval, not a
   separate state a bot can be stuck in.
4. **The corner status card** (this lane's prototype): the badge in a cut corner is a *card-level* indicator, which is
   what a board or a bot list needs; the pill and the icon remain right for a conversation header.

## Still open

- Whether WebView2's `border-shape` renders identically in the installed app: verified here only in Chrome 158 (the
  preview) — the brief says WebView2 158 supports it, but the installed build was not checked in this lane.
- Reduced-motion was checked by class (`:root[data-motion="reduced"]`) and by media query; the designme pill follows its
  own hook, and the two are not unified.
