# designme.dev agent components on real Retinue data

Research lane G2, 10 December 2026. Owner's question: *"Some of their components are very neat for agentic use … if we can get some of their components to be real with real backend instead of just mock data … but I don't know if it's feasible."*

Short answer: **feasible for about a third of the 39 agent components, and the good third is exactly the part Retinue draws by hand today.** Fifteen map onto data the daemon already owns with no new fields; nineteen fit the shape but need one small addition, or need us to drop a field we cannot fill; three would need invented numbers, which `AGENTS.md:201` and `docs/reference/invariants.md:37` forbid; two are canvas tools with no place in a coding app.

This file is the ranked summary and the build order. The evidence lives in five group files, each component with its props, its real source, its gap, and the screen it would replace.

- [conversation.md](conversation.md) — Live answer, Composer, Answer action bar, Response versions, Model picker, Attachment tray, Feedback sheet
- [agent-status.md](agent-status.md) — Thinking, Reasoning trail, Parallel agents, Delegation tree, Approval queue, Trace view, Web search, Agent run timeline, Context meter, Run cost, Toast stack, Toast, Status pill, Step loader, Thinking states
- [review-and-approve.md](review-and-approve.md) — Plan review, Permission gate, Decision prompt, Action cards, Inline text diff
- [tools-and-knowledge.md](tools-and-knowledge.md) — Terminal stream, Citation hover card, Source stack, Tool rail, Zoom bar, Run drawer, Command palette, Team memory, Tools and connections, Knowledge sources, Recurring jobs, File explorer
- [app-basics.md](app-basics.md) — Banner, Line chart, Health score, Stat cards, Date picker, Segmented control, Event calendar, Meeting card, Tooltip, Search input, Form, Comments, Notifications, Profile menu, Context menu, Set limit

## How to read a rating

| Rating | Means |
| --- | --- |
| **ready** | Every required prop has a real source in the daemon or a pure function of one. Only presentation work. |
| **partial** | The shape fits, one or more fields are missing; each entry says whether the daemon can add them cheaply or not at all. |
| **mock-only** | No honest source today. Using it means inventing data, which the owner's rules forbid. |

"Cheaply" here means: an existing event or row already carries it, or it is a pure derivation in the window. "Not cheap" means the provider would have to report something it does not report.

## The ranking

Value is "how central to the daily loop of an agent app"; effort is after the first component (the shared core is already vendored, see [Integration](#integration-points)); risk is design-language conflict plus the chance of showing a number we did not measure.

| # | Component | Group | Rating | Value | Effort | Risk | Replaces / joins |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Permission gate | review | **ready** | highest (the interruption every agent hits) | M | M: keep expiry, keyboard and "Always allow" semantics | `ApprovalCard.tsx` |
| 2 | Status pill | agent status | **ready** | high (one line, every conversation) | S | L | composer footer, `SessionRail` presence |
| 3 | Thinking | agent status | **ready** | high (the agent looking alive) | M | M: a step is a tool row, not a thought | `ActivityDetails.tsx` summary line |
| 4 | Reasoning trail | agent status | **ready** (sources/edit details optional) | high | M | M: `edits` needs the file rows, not a diff parse | `ActivityDetails.tsx` expanded body |
| 5 | Decision prompt | review | **ready** | high (`ask_user` is used constantly) | S | L | `QuestionCard` path inside the approval card |
| 6 | Step loader | agent status | **ready** | high | S | L | `TurnPlan.tsx` |
| 7 | Delegation tree | agent status | **ready** (omit `cost`/`tokens`) | high (the CEO + 3 lanes shape) | M | M: `cost` is the only trap | `DelegationGroup.tsx` |
| 8 | Team memory | tools | **ready** | high | M | M | `MemoryPage.tsx` |
| 9 | Recurring jobs | tools | **ready** | high | M | M: `onFix`/`error` need run reasons | `SchedulesView.tsx` |
| 10 | Tools and connections | tools | **ready** | medium-high | M | L | `ConnectorsPage.tsx` |
| 11 | Terminal stream | tools | **ready** | medium-high | M | M: output is per provider, see `liveOutput.ts` | `TerminalDock` tool tabs, `ActivityDetails` output |
| 12 | Command palette | tools | **ready** | medium | M | L | `QuickSwitcher.tsx` |
| 13 | Stat cards | app basics | **ready** | medium | S | M: nulls must stay null | `AnalyticsView.tsx` totals |
| 14 | Line chart | app basics | **ready** | medium | M | M: projected line needs a model we do not have | `AnalyticsView.tsx` series |
| 15 | Banner | app basics | **ready, already vendored** | medium | done | L | `UpdateBanner`, `CliUpdatesNotice` |
| 16 | Thinking states | agent status | **ready** | cosmetic | S | L | "Waiting for …" line |
| 17 | Attachment tray | conversation | **ready** | medium | S | L | `AttachmentTray` in `ComposerControls.tsx` |
| 18 | Approval queue | agent status | **partial** | high | M | M | `NeedsYou.tsx` bell |
| 19 | Plan review | review | **partial** (no step editing) | medium-high | M | M: `onApprove` must be a real gate | `TurnPlan.tsx` + plan-mode card |
| 20 | Inline text diff | review | **partial** (file level, not hunk) | medium | M-L | M | `ChangesView.tsx` |
| 21 | Composer | conversation | **ready data, high risk** | high | L | H: 43 KB of composer CSS to replace | `ComposerControls.tsx` + shell |
| 22 | Agent run timeline | agent status | **partial** (no model spans, no per-step cost) | medium | M | M | `TurnPlan.tsx` + tool rows |
| 23 | Trace view | agent status | **partial** (no tokens per span) | medium | M | M | `LiveToolView.tsx` |
| 24 | Parallel agents | agent status | **partial** (no progress fraction) | medium | M | M | `WorkingBotsPanel.tsx` |
| 25 | Run drawer | tools | **partial** | medium | M | M | `TaskTimeline.tsx`, `TasksView.tsx` |
| 26 | Response versions | conversation | **partial** (no version store) | medium | M | M | message thread |
| 27 | Answer action bar | conversation | **partial** | medium | M | L | `MessageActions.tsx` |
| 28 | Model picker | conversation | **partial** (`speed`/`quality` 1-5) | medium | M | **H: the ratings would be invented** | `SessionExecutionControls.tsx` |
| 29 | Web search | agent status | **partial** (no result counts) | medium | S | L | tool rows of kind search/fetch |
| 30 | Source stack | tools | **partial** (`relevance` 0-1) | low-medium | S | **M: relevance would be invented** | nothing today |
| 31 | Toast stack / Toast | agent status | **partial** | low-medium | S | L | `undo.ts` toasts, `NeedsYou` |
| 32 | Notifications | app basics | **partial** | low-medium | M | L | `NeedsYou` + toasts |
| 33 | Feedback sheet | conversation | **partial** (thumbs real, reasons not) | low | S | L | `MessageActions` reactions |
| 34 | File explorer | tools | **partial** (no tree RPC) | low-medium | M | M | nothing today |
| 35 | Search input | app basics | **partial** | low | S | L | `ProjectSearch.tsx` |
| 36 | Context meter | agent status | **partial** (no breakdown, no Compact) | medium | L | **H: a Compact button that does nothing** | `ContextWindowIndicator.tsx` |
| 37 | Run cost | agent status | **mock-only as designed** | medium | M | **H: `budget` is retired, spend unknown is null** | `SidebarUsage`, analytics cost |
| 38 | Live answer | conversation | **partial but wrong shape** | high | L | H | chat thread |
| 39 | Citation hover card | tools | **mock-only** (no citations) | - | - | - | - |
| 40 | Knowledge sources | tools | **mock-only** (no index) | - | - | - | - |
| 41 | Health score | app basics | **mock-only** (no honest score) | - | - | - | - |
| 42 | Comments | app basics | **partial** (local only) | low | M | L | `DiffBody` line comments |
| 43 | Form | app basics | **ready as a shell** | low | S | L | `TaskForm`, `NewProjectDialog` |
| 44 | Profile menu | app basics | **partial** (workspaces ≠ projects) | low | S | L | `ProfileMenu.tsx` |
| 45 | Context menu | app basics | **ready as a shell** | low | S | L | message right-click |
| 46 | Date picker | app basics | **ready as UI**, no data need | low | S | L | analytics range switch |
| 47 | Segmented control | app basics | **already exists** | - | none | - | `ui/SegmentedControl.tsx` |
| 48 | Tooltip | app basics | **already exists** | - | none | - | `ui/Tip.tsx`, `tooltipPortal` |
| 49 | Event calendar / Meeting card | app basics | **no data** | none | - | - | - |
| 50 | Tool rail / Zoom bar | tools | **not applicable** (canvas tools) | none | - | - | - |
| 51 | Set limit | app basics | **do not build** (budgets retired) | - | - | - | - |

## Build order (the five to start with)

1. **Permission gate** — `review-and-approve.md`. Replaces `ApprovalCard.tsx` in the conversation and the companion. Data: `PermissionRequest` (`apps/desktop/src/types.ts:406-422`), the policy that decides `rememberable`/`rememberLabel` (`apps/desktop/src/approvalContract.ts:14`), `permission.reply` with `remember`/`rememberScope` (`docs/ipc-contract.md:139`), and `permission.auto_resolved` for the "already handled by policy" line (`docs/ipc-contract.md:551`). This is the highest-value component in the set because it is the one moment that stops an agent, and every prop has a real source. Keep three things from the old card: the expiry countdown (`ApprovalCard.tsx:8-14`), Enter/Escape shortcuts (`ApprovalCard.tsx:78-87`), and the project-or-bot remember scope (`ApprovalCard.tsx:42-44`).
2. **Decision prompt** — same surface, same RPC path. `UserQuestion` already carries `header`, `question`, `options`, `multiSelect` and `allowOther` (`apps/desktop/src/types.ts:293-300`), and a permission card can carry several (`questions?`, `types.ts:416`). Ship it with the gate, not after it: the two share the reply path, so one review covers both.
3. **Status pill + Step loader** — the cheap visible win. `session.state` and the bot's own `workingNote` (`types.ts:351`) feed `label`; a running tool row feeds the file chip through `doingNowLabel` (`apps/desktop/src/ui/doingNow.ts:15-29`); the plan's completed count feeds `meta` "2 of 4" and `step-loader`'s `current` (`apps/desktop/src/ui/TurnPlan.tsx:12-25`). Two components, one data path, no daemon change.
4. **Thinking + Reasoning trail** — the agentic centrepiece. Every step is a tool row (`docs/ipc-contract.md:535` carries `kind`, `title`, `state`, `command`, `exitCode`, `startedAt`, `completedAt`), so `state` maps running→`running`, retry→`retry`, done→`done`, and `time` is `completedAt − startedAt`. `summary` is the turn's last assistant sentence (`apps/desktop/src/ui/thinking.ts:10-16` already computes it). The trail's `plan`, `notes` (thinking messages, `thinking.ts:19-29`) and `edits` (file rows, `ipc-contract.md:536`) are all real. Ship them together; the trail is the expanded state of the trace.
5. **Team memory** — a whole page replaced. `MemoryRecord` (`types.ts:37-52`) has `kind`, `title`, `body`, `scope`, `origin`, `reviewed`, `version`; `memory.list/get/create/update/approve/delete/restore` all exist (`docs/ipc-contract.md:130-136`); `MemoryPage.tsx:24-30` already maps the five kinds to tabs, which is exactly `MemoryKind[]`.

Then, in this order: **Delegation tree** (the CEO-lanes shape; `delegations.ts:13-45` and `subbots.ts:6-23` already carry status, model, provider and timings), **Recurring jobs** (automations, `types.ts:97-145`), **Tools and connections** (connectors, `ConnectorsPage.tsx:18-19`), **Terminal stream**, **Stat cards**.

## What makes the feasible third feasible

Three facts do most of the work:

1. **The daemon already speaks a normalized vocabulary of 32 event names** (`docs/ipc-contract.md:584`, two of them retired) with a persisted, replayable sequence (`types.ts:461-468`). A component that needs "what is the agent doing" does not need a new backend; it needs a mapping.
2. **Tool rows are already rich.** They carry kind, title, state, command, exit code, start and end (`docs/ipc-contract.md:535`), plus a provider-neutral `detail` the window already turns into sentences (`doingNow.ts:15-29`). That single row set feeds Thinking, Reasoning trail, Step loader, Terminal stream, Agent run timeline, Trace view and Web search.
3. **Approvals, questions, memory, automations, tasks and terminals are all real RPC families**, not fixtures. The components that mirror them (Permission gate, Decision prompt, Team memory, Recurring jobs, Approval queue, Run drawer) are a re-skin, not a rebuild.

## Where it breaks (the honest part)

- **Money.** `budget.*` is retired and returns `unsupported` (`AGENTS.md` 12 October amendment; `docs/ipc-contract.md:543`). `Run cost` has `budget` and `capOn` as required props, and `Set limit` is a spending cap. Both would force us to invent a cap or a price. Spend that a provider *reports* is real (`reportedCostDecimal`, `ipc-contract.md:553`), and an unknown price must stay `null`, never `0` (`ipc-contract.md:588`).
- **Per-tool cost and per-step tokens.** Usage rows are per turn and per session (`ipc-contract.md:537`), never per tool. Trace view's `tokens` per span and the timeline's per-step `cost` would be apportioned guesses. Leave those props out.
- **Citations.** Nothing in the daemon carries "this sentence came from that passage". `Citation hover card` and `Live answer`'s `sources` have no source. `Source stack` can list files and URLs a tool row opened, but its `relevance` (0 to 1) would be invented.
- **Model quality and speed.** `ModelOption` wants `speed`, `quality` and `cost` each 1 to 5. The catalog has published prices and a context window (`apps/desktop/src/executionContract.ts:43-62`) but no quality or speed rating, and inventing one is exactly the fabricated-usage class. Use the picker's list, health and price, drop the meters.
- **Context breakdown and Compact.** Only `contextUsed`/`contextSize` are reported (`types.ts:395-399`), with an honest "measurement model unknown" guard already written (`ContextWindowIndicator.tsx:27-33`). There is no per-part breakdown and no user-triggered compaction RPC.
- **A knowledge index.** `knowledge.rs` is the Manager's profile and playbook, not a document index (`crates/retinue-daemon/src/knowledge.rs:1-13`). Chunk counts and indexing bars have nothing behind them.

## Integration points

**Licence and shape.** MIT, React 19 only (`apps/desktop/package.json` pins `react ^19.1.0`). Each React component is one `.tsx` plus its own CSS, importing a shared `designme.css` and four `lib/` helpers. Every CSS variable is `--dm-` and, in the React build, every class and animation name is `dm-`, so the kit sits beside Retinue's own CSS without selector collisions. Already vendored on `ui/theme-packs` (PR #25) as `apps/desktop/src/ui/kits/designme/`:

| Path | Size | Note |
| --- | --- | --- |
| `kits/designme/designme.css` | 110 KB | shared tokens and primitives |
| `kits/designme/lib/{cx,hooks,icons,motion}` | 52 KB | `cx.ts` no longer imports `hits.ts` |
| `kits/designme/banner/{Banner.tsx,banner.css}` | 38 KB | the one component in use |

`kits/designme/LICENSE.md` records the source (the shadcn registry, `https://designme.dev/r/shadcn/banner.json` and `core.json`), the date and the one change: **`lib/hits.ts`, designme's global touch-target fitter, is left out** because it reaches every control in the window. Keep that decision for every component added; a component that depends on it must keep its own tap areas instead.

**How the Banner is loaded.** `ui/FlairBanner.tsx` (on `ui/theme-packs`) lazy-loads the component and renders nothing unless an installed theme pack is active:

```tsx
const Banner = lazy(() => import('./kits/designme/banner/Banner').then((m) => ({ default: m.Banner })))
const { active } = useThemePacks()
if (!active || hidden) return null
```

Copy this pattern exactly. It gives three things at once: the 110 KB core never enters the Haze/Stone bundle, a page that shows no component never downloads it, and the design-language question stays open until the owner sees a look.

**Theming collision, the one real trap.** `designme.css` sets `--dm-*` on `:root` and picks its style from `[data-style="soft"|"studio"]` (`kits/designme/designme.css:2,13`). Retinue uses the **same attribute** for its looks: `document.documentElement.dataset.style = 'haze' | 'stone'` (`apps/desktop/src/blob/retinue.ts:55`), and `windowBackdrop.ts:56` watches it. Retinue also writes `data-theme` (`windowBackdrop.ts:56`), which designme reads for dark mode. So on import, designme's `:root` rules always apply, the `[data-style="soft"]` variants never match, and every component falls back to Blueprint. Fix: render each component inside a wrapper that carries its own scope, `<div data-dm data-style="soft" data-theme={dark ? 'dark' : undefined}>`, and map Retinue's accent into `--dm-accent`. designme documents `data-style` on "any element around the components" (`designme.css:2`), so the scope is supported. Do not import `designme.css` into `styles.css`; import it only from the lazy component's own chunk, as `Banner.tsx:7` does.

**Design language is law.** `AGENTS.md` golden rule 4 and `references/design-language.md`: rounded rectangles like the logo, flat surfaces, no glow, no halo, no decorative gradients, no pills except the allowed circular badges. designme ships shimmer, halo, blurred entrance and tinted gradients (`designme.css:285-322`). Each component we adopt must be re-skinned in Retinue's tokens, or gated behind a theme pack until the owner approves the difference. State this per component in the PR, not in a comment nobody reads.

**Everything is demoable.** `AGENTS.md` (21 November 2026) requires every new screen to add a demo entry and a preview fixture in the same change; `apps/desktop/src/preview/demoCoverage.test.ts` enforces it. Budget that work: a page-level component (Team memory, Recurring jobs) needs a fixture; a line in the conversation (Status pill) needs a demo state.

**Where a component should live.** The window keeps two families: `apps/desktop/src/ui/` for the main window and `.../blob/` for the companion. Prefer one new folder per adopted component under `ui/kits/designme/`, so the vendored file stays byte-comparable with the registry and our adaptations live in a sibling `.css`.

## Unverified

- No component has been rendered inside Retinue. The "ready" ratings are prop-to-source matches, not visual proof. The first PR should render one component in the browser preview in both looks before any other is scheduled.
- The 110 KB figure is the file size on disk, not the gzipped transfer; I did not measure the built chunk.
- The claim that `data-style` scoping makes designme honour a wrapper is read from its CSS (`:where([data-dm])` at `designme.css:3` and the `[data-style]` selectors at `:13`); I did not run it in a browser.
- The remaining component pages were read from their `.md` form and React registry JSON on 10 December 2026. If designme changes a prop, the mapping shifts.
- I did not audit the 39 components' accessibility notes against Retinue's own rules; designme publishes an accessibility page, and each PR should check roles and reduced motion.

## Proposed skill text

For `.claude/skills/retinue-development/references/lessons/ui.md`, at the top (dated entry):

> **2026-12-10 — designme.dev components: three facts before adopting one**
> 1. `designme.css` (110 KB) writes `--dm-*` on `:root` and picks Blueprint/Soft/Studio from `[data-style]`. Retinue already uses `data-style` for `haze`/`stone` (`blob/retinue.ts:55`), so every component silently renders as Blueprint. Scope it: wrap in `data-dm data-style="soft"` and map `--dm-accent`, never import `designme.css` from `styles.css`.
> 2. Load each component the way `ui/FlairBanner.tsx` does: `lazy(() => import(...))` behind `useThemePacks().active`, so the core stays out of the Haze/Stone bundle.
> 3. `lib/hits.ts` is deliberately not vendored (`kits/designme/LICENSE.md`); it installs a global tap-area fitter. Any new component must keep its own touch targets instead of restoring it.

For `references/codebase-map.md`, under the UI section:

> `ui/kits/designme/` — vendored designme.dev React components (MIT). `designme.css`, `lib/{cx,hooks,icons,motion}`, `banner/`. Loaded lazily by `ui/FlairBanner.tsx`, only while a theme pack is active.

For `references/design-language.md`, one rule:

> Vendored components from designme.dev keep their own CSS but must be scoped and re-skinned to this file's rules before they ship in Haze or Stone; a component that needs shimmer, halo or a gradient ships only inside a theme pack. (2026-12-10, after `docs/research/designme-2026-12/`.)
