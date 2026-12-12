# T3 Code's UI, read at the source: what Retinue can borrow

Research for the owner and the Director, 10 December 2026. Research only: no product code changed, no commits, no push.

**Sources read this round.**

| Source | Commit / tag | Read |
|---|---|---|
| `github.com/pingdotgg/t3code` | `cc8599f901b4e3d6a22c9931a6b15b4f12a08ea7` (2026-12-10, "fix(provider-core): provider turn failure messages keep flags… (#52523)") | Sparse clone of `apps/`, `packages/`, `docs/`, `native/` into a scratch folder outside the repository. Read-only; its code was never run. |
| T3 Code release | `v0.1.15`, published 2026-12-08 | `gh release view -R pingdotgg/t3code v0.1.15` |
| T3 Code nightlies | `v0.1.16-nightly.20261210.6004` and the nine before it | `gh release list -R pingdotgg/t3code` |
| Retinue | `f2308072` (worktree fast-forwarded from `8d638c77`, at the Director's instruction) | The files named in each section, with `path:line`. |

**Markers.** **[code]** read in the tree at the commit above. **[docs]** T3's own user documentation in the same tree (`docs/user/*.md`) or the release notes. **[inference]** my reasoning. **[unchecked]** not verified (I did not run either app, and did not run Codex, Claude or other mobile apps).

**What T3 Code is, for the comparison.** An Electron desktop app whose renderer is the React app in `apps/web/src` (the same code serves a browser), a Node server in `apps/server`, provider packages in `packages/` (Claude, Codex, OpenCode, Antigravity, Cursor/Grok), and a React Native app in `apps/mobile`. The UI patterns below are therefore not screenshots: they are components a person can open and read.

**What this report is not.** It does not copy T3's branding, art or exact look. Every recommendation below is written against Retinue's design language: rounded rectangles, flat surfaces, no glow, no halo, no decorative gradients, sentence-case copy, status colour only when something is happening (`.claude/skills/retinue-development/references/design-language.md`).

**What the releases say about direction.** `v0.1.15` (2026-12-08) and the nine `0.1.16` nightlies to `20261210.6004` are mostly correctness work around the same UI: a saved mobile draft waits for a project choice when its project is removed (#49455), oversized previews load (#49470), keybinding capture ignores extra modifiers and only runs while recording (#49489, #49506), prompt-stash shortcuts ignore Shift and Alt (#49473). The direction is "make the existing surfaces trustworthy", not "add more surfaces" — which is the same place Retinue's next UI pass should start.

---

## The seven sections

| # | File | Question |
|---|---|---|
| 1 | [`01-settings.md`](01-settings.md) | How settings are structured, searched, scoped and made sparse; per-provider pages, the Tools/MCP table, keybinding overrides. |
| 2 | [`02-new-conversation.md`](02-new-conversation.md) | The draft screen, project and environment pick, model and effort, the keyboard flow, the Welcome page. |
| 3 | [`03-thinking-chain.md`](03-thinking-chain.md) | How reasoning streams, settles, folds behind "Worked for…", previews with on-demand fetch; the subagents panel. |
| 4 | [`04-model-visibility.md`](04-model-visibility.md) | Hiding models per provider, ordering them, filtering the picker; a design for Retinue. |
| 5 | [`05-provider-updates.md`](05-provider-updates.md) | T3's one update control; Retinue's sidebar notice and top-right app badge; the top-right design. |
| 6 | [`06-multi-device.md`](06-multi-device.md) | "Run on", pinning, renaming, offline machines; Retinue's Machines pages and the conversation that lives elsewhere. |
| 7 | [`07-mobile.md`](07-mobile.md) | T3's React Native screens and what makes Codex/Claude mobile feel world-class, against Retinue's phone PWA. |

A sibling lane already wrote the behaviour-level T3 CLI update study: [`../providers-2026-12/t3code-cli-updates.md`](../providers-2026-12/t3code-cli-updates.md). Section 5 here does not repeat it; it answers placement and the top-right control.

---

## Ranked: what to build, by value and effort

**Value** is how much it changes what the owner can do or see (1 low, 5 high). **Effort** is S (a day or two of UI work), M (a week), L (more, or needs a daemon change and an owner decision). No item is a design rewrite; each fits the existing component set.

| Rank | Change | Section | Value | Effort | Notes |
|---|---|---|---|---|---|
| 1 | **Hide models per provider**, and order them, with a "Show all" escape in the picker | 4 | 5 | S | T3's `hiddenModels` + `modelOrder`, filtered in `modelSelection.ts`. Retinue has the catalog and no filter. Small daemon settings key, one settings section, one filter in `SessionExecutionControls`. |
| 2 | **Settings search lands on the row**, with arrow keys, `/`, and folded advanced sections that open when searched | 1 | 4 | M | Retinue's search already finds labels (`settingsIndex.ts`) but only flashes a group heading (`SettingsSheet.tsx:592`). T3 anchors every row and focuses it. |
| 3 | **One top-right Updates control** for the app and the coding agents, replacing the floating sidebar card | 5 | 4 | M | The owner asked for the top-right corner. The daemon RPCs already exist (`runtime.updates.*`); this is placement and one popover. |
| 4 | **Fold each settled turn behind "Worked for 2m 14s"**, with the reasoning preview in the header and a subagents panel | 3 | 5 | M | `MessagesTimeline.logic.ts:1420`. Makes a long chat readable without hiding failures. Keep Retinue's no-spin rule. |
| 5 | **Draft-first new conversation** (project and environment chosen before the thread exists) and **Ctrl+Enter sends and moves to the next thread** | 2 | 5 | M–L | T3's draft is client-side (`DraftHeroHeadline.tsx`), so the first prompt can be typed at the hero. Retinue creates the session at "New conversation" (`App.tsx:3439`). |
| 6 | **"Run on" machine picker**, daemon-pinned machine order, and offline machines shown greyed with last-seen | 6 | 4 | M–L | T3 `BranchToolbar.tsx:384`. Retinue's device order and colour are window-local (`ProfessionalDevices.tsx:31`). |
| 7 | **Phone: shelves, a new-chat FAB, swipe with undo, pull-to-refresh, and starting a conversation on the host** | 7 | 5 | L | The first four are UI. The last is a tier decision: `session.new` is `never` for remote today (`tiers.json:1013`). Owner's call. |
| 8 | **Keybinding rows as search targets**, an MCP/Connectors compact table, and a settings breadcrumb | 1 | 3 | S–M | Polish that makes the search in item 2 pay off. |

**What not to copy.** T3's round icon buttons, the heavy stage-backdrop art on the send button, its title-case labels ("Submit message", "Compact and send") and its glass headers. Retinue's sentence-case, flat, rounded-rectangle chrome is the product.

---

## One-paragraph answer to the owner

T3 Code is strongest exactly where Retinue's brief points: settings that can be searched down to a single row, a draft screen that lets you pick the project before the thread exists, a chat that folds a long turn behind "Worked for…", models you can hide per provider, one update control, and a phone app with shelves and swipe actions. Retinue already has the harder half — the daemon, per-provider installs, machines, approvals — so most of what is left is UI: **model visibility first** (small, immediate), then **row-level settings search**, then **one top-right update control**, then the **turn fold** and the **draft screen**. The phone is the largest piece and needs one owner decision about starting a conversation on the host.
