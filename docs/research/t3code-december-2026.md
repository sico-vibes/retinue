# What T3 Code shipped in November and December 2026, and what Retinue should take from it

Date: 10 December 2026. Research by the Director (Claude) at the owner's request. It follows [`performance-2026-11.md`](performance-2026-11.md), which already took T3's 50 ms delta coalescing and its windowed timeline. Those two landed in Retinue on 21 November (`coalesce.rs`, `transcriptWindow.ts`). This note covers what T3 shipped after that.

Evidence key: **[R]** T3 Code's own release notes on GitHub (`gh release view -R pingdotgg/t3code v0.1.15`, read this session). **[X]** Theo's posts on X, read only through search snippets and secondary coverage, because x.com refused direct fetches (HTTP 402). **[S]** secondary coverage (releasebot.io, vibeleaderboard.ai). **[V]** Retinue source read this session, with `path:line`.

## 1. What T3 shipped

### The headline numbers

- **v0.1.3 (late October):** "opening a thread loads 85% less data", and cold connects send up to 93% less. [X]
- **Late August:** long-thread memory down by over 90%. Theo spent "a week reducing the amount of data needed to load a long thread", from hundreds of MB to under 40 KB in the worst cases. [X]
- **October stable (1,400 changes):** "massive perf wins on desktop and mobile". Idle Claude threads compact early, so the prompt cache stays warm (beta). [S]
- **v0.1.15 (8 December, 550+ PRs):** almost all wire size and idle load. Each technique is in the table below. [R]

### v0.1.15 techniques, grouped

| Theme | T3 PR | What it does |
|---|---|---|
| Text-only streaming | #48441 | Active turns stream wire-only text deltas, cutting active-turn bytes by 80% or more |
| Lazy settled bodies | #48506 | Settled reasoning, subagent and checkpoint bodies arrive as short previews; the full body is fetched when opened |
| Bounded thread open | #48472, #48522, #49827 | Messages outside the window are pruned from the snapshot. Folded turns are deferred behind "Worked for" anchors (gzip cold open −72.5%). Earlier history is prefetched while scrolling |
| Compression and caching | #48474 | HTTP zstd, GET ETag/304, compact peer and guest reads |
| Sparse config | #48486, #48446 | Settings and provider config sent as overrides and sparse diffs (−70 to −90%), with no rebroadcast when nothing changed |
| Socket chatter | #48440 | Ack frames batched; pings suppressed while traffic flows |
| Idle work | #49750, #49875, #49730, #49737, #49766 | Idle polling and duplicate status/config requests stopped. Git status reuses the index refresh. A busy host no longer reloads Home after a gap. Reconnects no longer rebuild list state or wake every row |
| Startup | #49461, #50105, #50119 | `t3 --version` skips the CLI, the idle server skips KaTeX, and the server bundle is minified |
| Lazy UI | #49476, #49477, #48565, #48575 | Closed dialogs, the terminal and review surfaces mount when opened. Opening a thread no longer loads the PR, issue or schedules panels |
| Typing | #50074, #50077, #49874 | A plain keystroke skips the shortcut resolver's full scan and the DOM query |
| Regression gates | #48543, #48562 | RX+TX wire benchmarks and page-load benchmarks, checked on every PR |
| Cache-warm compaction | #51064 (0.1.16 nightly) | A scheduled task compacts while the prompt cache is still warm when the next run would miss it |

Features in the same window: in-app PR reviews, `npx t3 triage`, `t3 connect` (one command makes a machine a remote host; it now connects to every machine on the account by default, #49797), approving headless hosts from a signed-in device (#49448), pinned and renamed environments (#49354, #49799), Cmd/Ctrl+Enter sends and moves to the next thread (#49032, #49707), a subagents panel (#49751), pop-out threads (#49694), attachments up to 2 GiB (#51627), and installing and signing in to Claude Code, Codex and Antigravity from the Welcome page (#49783). [R][S]

## 2. Where Retinue stands on each

| T3 technique | Retinue today | Gap |
|---|---|---|
| Coalesced text deltas | Assistant text is coalesced at 40 ms / 8 KiB (`coalesce.rs:30-34`). Reasoning was sent per chunk (`turn_events.rs`, `ThinkingDelta`) | **Closed by PR "Coalesce reasoning text"** (cleanup plan P-02) |
| Text-only deltas on the wire | `message.delta` already carries only the new chunk (`turn_events.rs` `flush_delta_buffer`). Each event still goes through `persist_event` into `app_events` (`main.rs:417-431`) | Small. The per-event persist is the remaining cost; see P-03 and P-06 in `docs/plans/cleanup-2026-12/performance.md` |
| Stop idle polling | Ten window polls ignored visibility. Only `sessionRepository` and one `MachineConversation` read checked it | **Closed by PR "Rest the window's daemon polls while it is hidden"** |
| Bounded thread open, lazy bodies | Desktop `session.get` sends the whole conversation: every message, every tool with its full `detail` JSON, every file change (`retinue-storage/src/lib.rs:8087-8124`, `SESSION_MESSAGES_SQL` with no LIMIT). Only the phone uses the `beforeMessageId` cursor (`RemoteApp.tsx:495`). The window then mounts only 80 rows (`transcriptWindow.ts`) | **Largest remaining gap.** See section 3, item 1 |
| zstd/gzip, ETag | axum with no compression layer (`main.rs:942-992`). Desktop RPC goes through Tauri `invoke` over loopback, where compression only costs CPU | Worth it only for the Remote gateway and machine links, which cross a real network. Section 3, item 4 |
| Sparse settings | Not measured this session | Unknown |
| Lazy UI surfaces | `SettingsSheet`, `TerminalView`, `Lanyard` and `pdf` are already lazy chunks. The initial JS is still 2.02 MB (`cleanup-2026-12/performance.md`, line 7) | Bundle work is in the cleanup plan |
| Keystroke cost | `useShortcutActions` loops over all 8 actions and rebuilds the shortcut string once per action on every keydown (`shortcuts.ts:80-93`) | Tiny (8 entries). Build the string once per event if the file is touched again |
| Wire and size benchmarks | `perf-gate.mjs` checks `app.snapshot` size and cold start; `perf:render` checks mount time. There is no size check for `session.get` or `message.delta` | Section 3, item 2 |
| Cache-warm compaction | Retinue does not compact provider sessions | Section 3, item 5. It needs an owner decision, because it spends tokens on the owner's behalf |

## 3. Recommended next steps, ranked

1. **Bounded `session.get` for the desktop, with on-demand tool bodies** (T3 #48472 and #48506; the 85% number). Send the newest page of messages and, for settled tools, a title and status without `detail`. Add `tool.detail {sessionId, toolCallId}` for when a row is expanded, and let `transcriptWindow`'s "load earlier" use the `beforeMessageId` cursor the phone already has. Expected effect: opening a long conversation moves megabytes of JSON out of the daemon's read and the window's parse. It touches storage, the router, `tiers.json` (one new row), the preview fixture and the demo coverage, so it is a lane-sized change. Measure `session.get` bytes on the 2,000-message seed before and after.
2. **Add `session.get` bytes to the perf gate** (T3 #48543). Seed one 1,000-message conversation with tools in `perf-seed.rs`, record its `session.get` size in `perf-budgets.json`, and fail on regressions. Do this before item 1, so item 1 has a number to beat.
3. **The daemon's idle loop** (cleanup plan P-03). `forward_events_with_timeouts` wakes every 100 ms with no turn running and reads session state from SQLite per event. This is the daemon-side twin of the window polls fixed here.
4. **Compression on the Remote gateway and machine links only** (T3 #48474). A `tower-http` `CompressionLayer` on the gateway router, never on the loopback API. A phone over Tailscale or Native is where bytes matter. It needs a row in `docs/remote/THREAT_MODEL.md` (compression next to secrets invites BREACH-style attacks, and cookies travel on these routes), so it is a security-reviewed change, not a quick one.
5. **Cache-warm compaction for idle Claude conversations** (T3, October stable and #51064). This is a product decision, not an optimisation: it spends tokens without being asked. Owner's call.

Features worth an owner look, ranked by fit: Ctrl+Enter sends and moves to the next conversation that needs an answer (small, UI), a subagents panel (Retinue has delegations, `DelegationGroup.tsx`), and installing coding agents from onboarding (Retinue has `AgentInstall.tsx`; check that onboarding offers it).

## 4. Sources

- T3 Code v0.1.15 release notes: https://github.com/pingdotgg/t3code/releases/tag/v0.1.15
- T3 Code nightly feed: https://releasebot.io/updates/pingdotgg/t3code
- Theo on X, v0.1.3 ("85% less data"): https://x.com/theo/status/2114965299426640348
- Theo on X, long threads: https://x.com/theo/status/2094188698510434738
- Theo on X, "settle" moved server-side: https://x.com/theo/status/2094923123967836243
- Theo on X, 380-change release: https://x.com/theo/status/2092455706582499815
- October stable summary: https://www.vibeleaderboard.ai/intel/ea9eaf3c-9ac1-47f8-8976-11452b995da1
- v0.1.15 coverage: https://aicrier.com/post/fqbdlg4baedtwkyodhdm (rate-limited when fetched; known only from its search snippet)

I could not read the YouTube videos themselves. The search found the April 22 T3 Code live redesign demo and the May 27 "Claude Code vs Codex vs Cursor" comparison, but neither is about the November and December performance work, which Theo announced on X and in the release notes.
