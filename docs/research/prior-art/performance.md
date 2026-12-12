# Performance: window memory, list virtualisation, event batching, lazy loading

What this file answers: what do the other desktops do to keep a window with a hundred conversations and a long
transcript cheap, and which of those does Retinue not do yet?

## What Retinue does today (the baseline)

- `scripts/perf-gate.mjs` measures cold start and `app.snapshot` bytes, lazy and full, against budgets in
  `perf-budgets.json`; `npm run perf:render` mounts a 1,000-message conversation in happy-dom
  (`references/verification.md` → “The performance gate”).
- The daemon sends deltas and coalesces streamed chunks (40 ms / 8 KiB) — `coalesce.rs`, measured by
  `snapshot-timing --deltaTurn` (`references/verification.md`, 21 November 2026).
- The window keeps one snapshot in memory and applies events through `applyEvent` (`apps/desktop/src/types.ts`).

## T3 Code — the most complete model

**Small list events, full transcript on demand.** `packages/contracts/src/orchestrationV2ShellWire.ts:14`–`50` defines
a *field policy* for the “shell” wire: which thread/project scalars are sent as defaults, which are derived and
therefore omitted per row. The sidebar is fed by shells; a transcript is requested when a thread opens. Retinue sends
sessions with their messages (`Session.messages`) in the snapshot and has no shell/detail split — the perf gate exists
because of that cost.

**Encoding with object identity, a time budget, and a size cap.**
`packages/client-runtime/src/platform/threadCacheEncoding.ts:141`–`198`:
- encoded rows are cached in `WeakMap`s keyed by the row object, and “the projection reducer keeps unchanged ones by
  reference, so each encoder caches encoded rows” (`:141`–`145`) — a long thread re-encodes only new rows;
- encoding runs in 2 ms slices and yields to the host between chunks (`:174`–`178`);
- the encoder returns `none` once the rows exceed `maxJsonLength` (`:145`, `:193`–`196`) so one enormous thread cannot
  blow the cache.
The idea worth stealing is the *identity-keyed* cache: Retinue re-serialises every message on each snapshot.

**Ack batching on the socket.** `packages/client-runtime/src/rpc/session.test.ts:1113`–`1220` pins it: when the server
advertises `wsAckWindow`, the client sends one ack per window instead of per chunk, while byte-windowed terminal
streams stay 1-for-1. Streaming text without an ack per token is the difference between a quiet socket and a busy one.

**Diff and file views are virtualised.** `apps/web/src/components/diffs/StyledDiffCodeView.tsx:18` (a virtualizer
placing rows), `apps/web/src/components/files/FilePreviewPanel.tsx:670`–`765` (the scroller that owns sizing). Retinue's
diff sheet (`apps/desktop/src/ui/diffBody.css`, `DiffSheet`) renders every line.

## Monocode — cheaper startup by splitting pages

`vite.config.ts:35`–`42`: the quick composer is its own HTML entry (“so it does not boot the whole workspace”), as is
the chat window. Retinue already splits the companion and dictation windows (`?companion`, `?dictation` in
`apps/desktop/index.html:13`–`15`); the pattern is the same and the lesson is to keep using it for
anything that must open in under a frame — a quick-composer, a tray flyout.

## OpenCode — measure the packaged app, not the dev server

`packages/desktop/perf/startup.bench.ts:9`–`25`: the main process writes epoch marks (`entry`, `ready`, `window`,
`served`, `bundle`, `logging`) into its log, and a bench harness reads them from the *packaged* app's log. Retinue's
verification page warns that the preview is not the production bundle; this is the missing half — a harness that
measures the installed build on a schedule.

## OpenHands — reconnect after a frozen tab

`src/contexts/conversation-websocket-context.tsx:1533`: a comment about mobile browsers freezing and discarding
backgrounded tabs, “silently killing” the socket, with the code below it re-establishing. Retinue's phone client has
the same risk; the pattern (a visibility change check plus a resubscribe) is cheap.

## Orca, Vibe Kanban, OpenBot, Cappy, Synara

- **Orca** keeps a `native/resource-monitor` and `src/main/perf-notices` (a notice when a subsystem is slow) [listing],
  and a whole hang-watchdog [listing]. Its performance work is mostly about detecting stalls, not about list cost.
- **Vibe Kanban** streams task output through a `MsgStore` with `push_finished` and a 5 s flush before teardown
  (`crates/local-deployment/src/container.rs:794`–`801`) [read]. Useful framing: a finished run flushes before cleanup,
  so the UI never shows a truncated log.
- **OpenBot** and **Cappy**: no performance material in the folders I read [listing].
- **Synara** inherits T3's client runtime [listing].

## What Retinue should take

1. **A shell/detail split for the sidebar** (T3 shell wire): the daemon sends a small per-conversation row
   (`id, title, agentId, state, updatedAt, unread, lastPreview`) and the transcript only when a conversation opens.
   This is the single largest memory win available and it is already the shape of `app.snapshot`'s “lazy” mode — the
   window just does not lean on it.
2. **Identity-keyed encoding for the snapshot** (T3 `threadCacheEncoding.ts`), or at minimum a per-session dirty flag so
   a new message does not re-encode the other 40 sessions.
3. **Virtualise the transcript and the diff sheet** (T3 `StyledDiffCodeView.tsx`): a 1,000-message conversation is in
   the shape of the perf gate already; rendering it is the next budget.
4. **Ack batching for streamed text** if the daemon's WebSocket acks per delta (T3 `session.test.ts:1113`).
5. **A packaged-app startup benchmark** with epoch marks in the daemon log (OpenCode `startup.bench.ts`), run by CI
   nightly rather than per push.

## What not to copy

- T3's `Effect`-based runtime is a large dependency to take on for a cache.
- Orca's hang watchdog: its incident capture is worth reading if Retinue ever freezes in the field, not before.

## Still open

- Actual numbers for Retinue: does `app.snapshot` (full) grow linearly with total messages, or with the open
  conversation? The perf gate reports bytes; nobody has written down what dominates.
- Whether WebView2 keeps a detached transcript in memory after a conversation is closed (a DevTools heap snapshot of
  the installed app would answer it).
