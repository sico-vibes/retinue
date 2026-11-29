# Codebase audit, 29 November 2026

Phases 1 to 3 of the owner's audit brief: discovery, evidence and a plan for approval. Nothing in the product was changed by this audit. Author: the Director (Claude), main checkout at `eeba8e7b` plus about 175 uncommitted files from work in progress today.

## How this was done, and what was not covered

- **Run:** `npm run typecheck`, `check:architecture`, `check:format`, `test:scripts`, `npm test` (UI, 255 files), `apps/desktop` production build, `docs:check`, Rust clippy and tests (see the gate table). Browser preview at 1280×800 and 1000×700 (the app's minimum width), Haze and Stone, dark and light, the main window, Settings, the busy showcase (`?busy&settled&scene=team`) and the companion. An automated pass over the visible controls for missing accessible names, small targets and overflow.
- **Read:** `AGENTS.md`, the `retinue-development` skill and its references, `README.md`, the docs tree, `App.tsx`, the daemon `main.rs` shape, the Tauri CSP, the delegation group, the tray pause handler, the shared error helpers.
- **Not covered:** the installed app in WebView2, native windows (companion, dictation island, tray), Remote and machine links against real devices, the Linux build, the phone PWA, screen-reader passes with a real reader, every one of the ~40 settings pages at every width, and a line-by-line read of the 166,000 lines of Rust. Findings below are a sample, ranked by evidence, not a census.

## Baseline gates

| Gate | Result |
|---|---|
| `npm run typecheck` | pass |
| `npm run check:architecture` | pass |
| `npm run test:scripts` | pass |
| `npm test` | pass: 254 files, 1,918 tests, 1 skipped (74 s) |
| `apps/desktop` `npm run build` | pass; main chunk 2,735 kB (836 kB gzip), CSS 681 kB, Lanyard (three.js) 534 kB lazy |
| `npm run check:format` | **fail**: `crates/retinue-daemon/src/pi_tests.rs` mixes CRLF and LF (an uncommitted file from today's Pi sign-in work) |
| `npm run docs:check` | **fail**: 4 stale library sources (`AGENTS.md`, `docs/ipc-contract.md`, `docs/design/components.md`, `docs/remote/THREAT_MODEL.md`), all edited in the uncommitted work |
| `cargo clippy --workspace --exclude retinue-desktop --all-targets -- -D warnings` | pass |
| `cargo test --workspace --exclude retinue-desktop` | pass: 2,143 tests, 0 failed |
| `npm run perf` | not run: needs `perf-seed.exe` built first |

Both failures belong to the uncommitted work in progress, not to `main`.

## Findings

Severity: P0 critical, P1 high, P2 medium, P3 low. "Confirmed" means reproduced or read in code; "potential" means likely but not demonstrated.

### P0

None found. No secret in a log statement in the sampled Rust (`info!/warn!/error!/debug!` with token, password, secret, key or cookie: zero hits outside tests). The CSP has no `unsafe-eval` and only `self` scripts.

### P1

**F1. "Pause all agents" can fail to pause schedules silently (confirmed, code).**
`apps/desktop/src/ui/App.tsx:1333`: `await rpc('settings.set', { key: 'automations.paused', value: true }).then(...).catch(() => undefined)`. The confirmation the owner accepts says "Scheduled runs are paused too". If that call fails, the failure is dropped and the closing message reports only session cancellations, so unattended runs keep going while the owner believes they stopped. The global pause is one of the caps unattended work must have (AGENTS.md, 12 October amendment).
Fix: report the failure in the same closing message ("Schedules could not be paused: …"), and replace the only remaining `window.confirm` in the UI with the in-app `ConfirmDialog` the rest of the app uses. Test: a mounted test where `settings.set` rejects. Risk: low.

**F2. The delegation summary overflows at the minimum window width and hides the expand caret (confirmed, preview).**
At 1000×700, `?busy&settled&scene=team`: `.delegation-summary` runs 87 px past its row ("1 working · 2 queued · 1 failed · 1 interrupted · 1 cancelled · 1 d…" cut by the chat pane edge, no ellipsis), and the `ChevronDown` that signals the row opens is pushed out of view. Cause: `apps/desktop/src/ui/delegationGroup.css:16` gives the summary `flex: 0 0 auto` with no `min-width: 0` or truncation.
Fix: let the summary shrink (`flex: 0 1 auto; min-width: 0`, one-line ellipsis) and keep the caret `flex: none`; put the full summary in the accessible name. Test: a mounted test that the caret stays inside the head; recheck in the preview at 1000 px. Risk: low.

**F3. The skill every agent reads is about 40% duplicate (confirmed).**
`.claude/skills/retinue-development/references/lessons.md` is 507 kB with 339 sections: 126 are identical copies of earlier sections (185 kB). `verification.md` is 69 kB, and lines 186 to 326 repeat lines 5 to 185 (11 identical sections, 4 near-identical, 28 kB). Both duplications are committed on `main`. Agents pay for this on every task and can read the stale twin of a rule.
Fix: deduplicate mechanically (keep the first copy; for the 3 + 4 differing pairs keep the newer text after reading both). Then split `lessons.md` by area (UI and design, daemon, preview and tests, lanes and releases) so an agent loads only its area, and move superseded lessons to `docs/history/`. Risk: low (documentation only); the owner reviews the diff.

**F4. `AGENTS.md` loads superseded rules into every agent's context (confirmed).**
267 lines, of which the sections "Resume (superseded)", "User's current working arrangement (superseded)", "Ownership" (Luna lanes) and most lane amendments from 12 October to 31 October describe arrangements that later amendments replace. `AGENTS.md` itself says `docs/reference/invariants.md` is what is true now. An agent has to resolve a dozen overlapping lane rules to learn who commits and who writes UI.
Fix (needs the owner's yes, since `AGENTS.md` is the owner's policy): keep the top instruction, today's amendments that still apply and one short "current working arrangement" section; move the dated amendments verbatim to `docs/history/agents-amendments.md` with a link. No rule is changed, only where the history lives. Risk: medium (policy wording); the owner approves the exact text.

### P2

**F5. Two crates nothing uses (confirmed).** `crates/retinue-budget` (198 lines; budgets are retired) and `crates/retinue-wsl` (87 lines) are workspace members that no crate depends on (`rg retinue_budget|retinue_wsl` outside their own folders: none). `README.md:67` already says so. Fix: remove both from `Cargo.toml` and the tree, update `README.md` and `codebase-map.md`. Risk: low; `cargo check --workspace` proves it.

**F6. Twenty-nine copies of the same error-to-text helper (confirmed).** `messageOf` is defined separately in 29 files (`PiPage.tsx:23`, `VaultPage.tsx:28`, `MachinesPage.tsx:14`, `SkillsPage.tsx:82`, `App.tsx:4833`, `remote/remoteTransport.ts:211`, …) with small differences: `SkillsPage` returns an empty string for an `Error` with no message, others fall back. `ui/errorCopy.ts` already owns error copy. Same pattern, smaller: `formatBytes` ×4, `recordFrom` ×3, `isRecord` ×5, `relativeTime` ×2. Fix: one `reasonText(reason, fallback)` in `errorCopy.ts`, imported everywhere; one `formatBytes`; `isRecord` in one module. Keep `App.tsx`'s effort-specific rewrite as a wrapper. Risk: low; behaviour pinned by existing tests plus a unit test for the helper.

**F7. 166 swallowed promise rejections in the UI (confirmed count, sampled).** `.catch(() => undefined)` and similar: 38 in `App.tsx`, the rest spread over 40 files. Most are fire-and-forget by design (tray refresh, focus reports, cache warmers) and are right to stay quiet. Some are user actions whose failure the user would want to know about (F1 is one). Fix: review each user-initiated one; leave background ones and mark them with a short reason. Risk: low; scope limited to user-initiated actions.

**F8. `App.tsx` is 4,842 lines; `App()` alone is about 3,400 with 176 `useState` and 109 `useEffect` (confirmed).** The companion (`Companion`, about 870 lines, `App.tsx:3950`) shares the file. Every change to the main window touches the same file, which is also where merge conflicts between lanes concentrate. Fix (smallest useful step): move `Companion` and the small presentational components at the end of the file (`MessageItem`, `ActivityItem`, `EmptyConversation`, `TextPromptDialog`, `DiffViewer`) into their own files, with no logic change. Splitting `App()`'s state is a larger design task and is not proposed now. Risk: medium only because `App.tsx` is in today's uncommitted diff; do it after that work lands.

**F9. Daemon `main.rs` is 18,000 lines with 338 tests inline (confirmed).** `dispatch()` (`main.rs:1586`) routes about 113 methods, and test functions sit between production functions (for example `main.rs:556–642`). This is the daemon equivalent of F8. Not proposed for this pass: a careful split is a multi-lane job and the gain is navigational, not behavioural. Recorded so a future wave can plan it.

**F10. Corner radius rule partly applied (confirmed, today's rule).** The owner's 29 November rule says every radius reads `var(--corner)`; 34 CSS files still use pixel radii (about 150 declarations: 6 px ×22, 7 px ×19, 5 px ×12, 14 px ×12, 999 px ×7, …). Some are legitimate exceptions the rule lists (switch knobs, meters, scrollbars). This overlaps the uncommitted styling work, so the fix should wait until that lands: classify each remaining radius as "exception" or "use `--corner`", and add a check script that fails on a new pixel radius outside an allowlist.

**F11. The generated documentation bundle is committed on every change (confirmed).** `docs/DOCUMENTATION.html` is 40 MB, committed 73 times; `docs/library/sources/` mirrors 574 files. The pack is 179 MB. Options for the owner: keep (it opens from disk, no build needed) or build it in CI and attach it to releases. Not changed without the owner's decision.

**F12. Old design prototypes ship in the repository (confirmed, documented).** `apps/desktop/preview{1,2,3}.html` ("Retinue Mini, prototype 1–3", `src/preview/mini/`, about 1,500 lines), `redesign-preview.html` (`redesignPreview.tsx` 762 lines, `redesign.css` 849 lines) and `polish-preview.html`. They are not in the production build and are documented as design studies, so they cost only maintenance. Owner's choice: keep or retire.

### P3

**F13. Small hit targets.** Eight visible controls in the main window are under 24 px: sort employees 22×22, board options 20×20, the conversation twisty 18×18, help tip 20×20, file actions 22×22. WCAG 2.2 AA asks for 24×24 or equivalent spacing. Fix with a shared minimum on `.icon-button.tiny` and the twisty, keeping the drawn icon size.

**F14. Development origins in the production CSP.** `tauri.conf.json:33` allows `http://127.0.0.1:1420` and `ws://127.0.0.1:1420` (Vite's dev server) in the shipped `connect-src`. Move them to Tauri's `devCsp`. Low risk, small reach (only matters with script injection in the page).

**F15. Stale line reference.** `README.md:63` points at `main.rs:1270` for `budget.*`; it is at `main.rs:2386`. Replace line numbers with the function name.

**F16. Main bundle size.** One 2.7 MB chunk. No measurement shows it is slow in WebView2 (`perf-budgets.json` says real-app render time was never measured). Not proposed without a measurement; listed so it is not forgotten.

### Checked and fine

- No unused npm dependencies: every font package is a user-selectable font (`ui/fonts.ts`), every other dependency is imported.
- Accessible names: zero unnamed visible controls in the main window and Settings.
- No horizontal document scroll at 1000 px or 1280 px; console clean in every preview state checked.
- Settings in Haze light; Stone dark with the busy showcase; companion: no layout faults found beyond F2.

## Plan for approval

Batches are ordered so the first ones don't touch files in today's uncommitted work. Each batch ends with the full gates and, for UI, a preview check at 1000 px and 1280 px in Haze and Stone.

| Batch | Findings | Files | Touches uncommitted work? |
|---|---|---|---|
| A. Safety and layout fixes | F1, F2, F13 | `App.tsx` (pause handler only), `delegationGroup.css`, `theme.css`/the twisty rule, mounted tests | `App.tsx` yes (small, separate hunk) |
| B. Agent instructions and skill | F3, F4 (owner approves wording), F15 | `.claude/skills/retinue-development/references/*`, `AGENTS.md`, new `docs/history/agents-amendments.md`, `README.md` | yes: three reference files are modified today |
| C. Dead code | F5, F14 | `Cargo.toml`, `crates/retinue-budget`, `crates/retinue-wsl`, `tauri.conf.json`, docs | no |
| D. Shared helpers | F6, F7 (user actions only) | `errorCopy.ts` and about 30 importers | some importers yes |
| E. After today's work lands | F8 (extract components), F10 (radius check) | `App.tsx`, CSS | yes |
| Owner decisions only | F11, F12, F9, F16 | none until decided | — |

Not proposed: splitting `App()` state or the daemon's `main.rs`, moving files for tidiness, new dependencies, or any redesign.

**The blocker to resolve first:** about 175 files were edited in this checkout within the last hour (Pi sign-in, change review, profile settings, service logos, corner styling). Batches A, B, D and E touch some of the same files. That work should be committed (or its owner should confirm it can be built on) before implementation starts, so the two don't mix in one diff.

## Implementation (29 November 2026, owner: "commit today's work and go with the phases")

Today's in-progress work was committed first (`ec8e1cde`), after fixing its line endings and rebuilding the docs library. Then:

| Finding | Done | Evidence |
|---|---|---|
| F1 | Pause all is `requestPauseAll` in `ui/trayActions.ts`: every failure, including schedules that could not be paused, is in the closing message. The native `window.confirm` is now `ConfirmDialog`. Preview: `/?no-intro&clean&busy&open=pause-all` (demo `pause-all`). | 3 unit tests in `trayActions.test.ts`; checked in the preview |
| F2 | `.delegation-summary` shrinks with an ellipsis. | Preview at 1000×700: the arrow now sits inside the row (right edge 972 px, row 978 px) |
| F3 | `lessons.md` 340 → 211 sections (506 → 320 kB); `verification.md` 31 → 16 (69 → 45 kB). The 7 lines only the later copies had were carried over; one stale one was dropped. | `grep "^## " … | sort | uniq -d` is empty for both |
| F4 | 10 superseded lane sections moved verbatim to `docs/history/agents-amendments.md`; `AGENTS.md` gains "How work is run now". Every product rule stays. 267 → 169 lines. | Diff of `AGENTS.md` |
| F5 | `retinue-budget` and `retinue-wsl` removed (workspace, architecture table, README, docs, skill). | `cargo clippy --workspace` clean |
| F6 | `reasonText` in `errorCopy.ts` replaces 24 local copies. Pages whose copy returned an empty string for an `Error` with no message (Backup, Skills, Sign-in help) now show their fallback. `formatBytes` copies kept: they round differently on purpose. | Unit test for `reasonText` |
| F7 | Undoing a project delete now says when employees could not rejoin it. The other silent catches reviewed were background work (focus reports, cache warmers, clipboard, remembering the last folder) and stay quiet. | Code review |
| F8 | `Companion` (≈870 lines) moved to `ui/Companion.tsx` and the shared helpers to `ui/appText.ts`, with no logic change. `App.tsx` 4,842 → 3,927 lines. | Full UI suite; companion checked in the preview |
| F10 | `npm run check:corners` (`scripts/check-corners.mjs`, baseline `scripts/corner-baseline.json`, in CI): no stylesheet may gain a pixel radius. 178 older ones are left for a pass with the owner's eye. | 5 tests in `check-corners.test.mjs` |
| F13 | 24 px hit areas for the small icon controls; the help tip is a rounded square, not a circle. | Hit test in the preview |
| F14 | The Vite dev origin moved from `csp` to `devCsp`; `scripts/dev-windows.ps1` writes its port into `devCsp`. | `tauri-utils 2.10.1` supports `devCsp`; not run in a dev window |
| F15 | README line reference replaced by the function name. | — |

Not done, waiting on the owner: F9 (splitting the daemon's `main.rs`), F11 (the 40 MB documentation bundle in git), F12 (old design prototypes), F16 (bundle size, needs a WebView2 measurement), and splitting `lessons.md` by area.

Final gates: typecheck, `check:architecture`, `check:format`, `check:corners`, `test:scripts` (64), the UI suite (254 files, 1,922 tests, on a quiet machine; the first run with a build alongside showed 90 load timeouts in four `App.*.mounted` files that all passed alone and in the clean run), the production build, Rust clippy, `docs:check`. The desktop crate (`retinue-desktop`) was not built: it needs a short path, and the only change touching it is the CSP split in `tauri.conf.json`.

## Owner decisions, second round (29 November 2026)

The owner: "do the desktop build check and split the daemon's, keep the documentation as is and keep old designs under reference and split main bundle size as well as lessons."

| Item | Done | Evidence |
|---|---|---|
| Desktop crate | Built and tested from a short-path worktree (`D:\dc1`, `TAURI_CONFIG` without sidecars). | `cargo test -p retinue-desktop --lib`: 86 passed. The `devCsp` key compiles through `generate_context!`; the app was not started in a dev window |
| F9 | The daemon's `main.rs` went from 18,000 to about 1,300 lines with no logic change. Production code moved into ten area modules (`router.rs` holds `dispatch()`; `sessions.rs`, `prompting.rs`, `turn_events.rs`, `exec_rules.rs`, `runtimes.rs`, `quota_poll.rs`, `provider_errors.rs`, `setting_rules.rs`, `attachments.rs`). Each starts with `use super::*;` and `main.rs` re-imports it, so no caller changed. The inline test modules moved to `phase2a_tests.rs`, `cli_only_tests.rs`, `readiness_tests.rs` and `fix39_p12/p5/p6_tests.rs`. | `cargo check` and clippy clean on the first build. Three tests that read source by file name were pointed at the new files (`connectors_oauth_tests.rs`, `spawn_window_tests.rs`, `remoteTiers.parity.test.ts`) |
| F11 | Kept as is (owner). | — |
| F12 | The old studies moved under `reference/`: pages in `apps/desktop/reference/` (`preview1-3.html`, `redesign-preview.html`, with a README), sources in `src/preview/reference/`. `polish-preview.html` previews live components and stays. | Both kinds of page render in the preview at their new paths |
| F16 | `SettingsSheet`, `SchedulesView`, `AnalyticsView` and `ImportDialog` load on first use and are preloaded when the window is idle; the terminal loads xterm (`TerminalView.tsx`) with the first shell. The main bundle went from 2,734 kB (835 kB gzipped) to 2,057 kB (646 kB gzipped). | `vite build` output; Settings and the terminal checked in the preview. Not measured in WebView2 |
| Lessons | `lessons.md` is now an index of `references/lessons/` (`ui`, `daemon`, `native`, `gates`, `process`); all 212 entries placed. | Section count matches |

`App.lifecycle.mounted.test.tsx` now loads the Settings module before its tests (`beforeAll`): it runs on fake timers, so the real module load would otherwise not finish inside a test. The assertions are unchanged.

Final gates for this round: typecheck, `check:architecture`, `check:format`, `check:corners`, `test:scripts` (64), the production build, Rust clippy (workspace without the desktop crate), `docs:check`, and the desktop crate's tests (86) from a short path. Rust tests: 2,126 passed in the full workspace run; 12 daemon tests (machine handoff and one timing test) failed there while the UI build and docs build ran alongside, and all 12 passed when rerun alone. UI suite: 1,914 passed; the 8 failures were all in `App.drafts.mounted.test.tsx`, which passed 10 of 10 alone (the run before had 3 different load timeouts, which also passed alone). Not done: the app was not started in a dev window, and the bundle's start-up time was not measured in WebView2.
