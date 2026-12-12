# Group: App basics

Sixteen components that are not about the agent's inner life: charts, dates, forms, collaboration and product furniture. Most are ordinary UI that Retinue already has in some form; a few have no data at all, and one (`Set limit`) must not be built.

Read with [README.md](README.md). Ratings: **ready**, **partial**, **mock-only**, **already exists**.

| Component | Rating | Note |
| --- | --- | --- |
| Banner | **ready, already vendored** | the precedent for the whole integration |
| Line chart | **ready** except projection | `usage.analytics` series |
| Health score | **mock-only** | no honest score exists |
| Stat cards | **ready** | analytics totals and buckets |
| Date picker | **ready as UI**; unlocks custom ranges | analytics takes `from`/`to` |
| Segmented control | **already exists** | `ui/SegmentedControl.tsx` |
| Event calendar | **no data** | no calendar |
| Meeting card | **no data** | no calendar |
| Tooltip | **already exists** | `ui/Tip.tsx`, `tooltipPortal` |
| Search input | **partial** | `ProjectSearch.tsx`; no agent answer |
| Form | **ready as a shell** | `TaskForm`, `NewProjectDialog` |
| Comments | **partial** (local only) | `DiffBody` line comments |
| Notifications | **partial** | `NeedsYou` + `sessionSeen` |
| Profile menu | **partial** | `ProfileMenu.tsx`; no workspaces |
| Context menu | **ready as a shell** | message right-click |
| Set limit | **do not build** | budgets are retired |

## 1. Banner — READY, ALREADY VENDORED

**Props.** `tone`, `art?`, `eyebrow?`, `title`, `description?`, `action?`, `secondary?`, `onDismiss?`, `dismissible?`, `undo?`, `open?`.

**Real source.** Content is real wherever we place it: an available update (`apps/desktop/src/ui/UpdatesPanel.tsx`, `updatesContract.ts:7-24`), a coding-agent update (`CliUpdatesNotice.tsx`), what's new (`WhatsNew.tsx`), a daemon/doctor problem (`HealthPage.tsx`, `errorCopy.ts`).

**Status.** Vendored on `ui/theme-packs` at `apps/desktop/src/ui/kits/designme/banner/Banner.tsx` (18 KB) and loaded lazily by `ui/FlairBanner.tsx`, only while a theme pack is active. This is the working example every other component should copy, including its one deliberate change: no `lib/hits.ts` (`kits/designme/LICENSE.md`).

**Where.** Settings, Usage and the sidebar's own banners.

**Value / effort / risk.** Already done; the value is as a template.

## 2. Line chart — READY except the projection

**Props.** `title`, `sources?: LineChartOption[]`, `ranges?`, `data: LineChartView`, `visible?`, `format?`, `formatAxis?`, `nowLabel?`, `projectedLabel?`.

**Real source.** `usage.analytics` returns `series: AnalyticsSeriesPoint[]` with per-bucket tokens (input, output, cache read/write, reasoning, total, each nullable), `runTimeMs`, `runs`, `failedRuns`, plus a `totals` and a `leaderboard` (`apps/desktop/src/analyticsTypes.ts:14-70`). `ranges` map to the app's 7/30/90 choice (`analyticsTypes.ts:2`). The app already draws bars from the same series (`AnalyticsView.tsx:1-45`, `chartBars`/`chartRects`, and `RichChart.tsx:5-13` for the in-chat chart).

**Gap.** The component's headline is "today so far **and projected**". There is no projection model, and inventing one would be a forecast presented as data. Show today against the previous period (both real) and drop the projected line.

**Fabrication trap.** A dashed "projected" line. Do not.

**Where.** `AnalyticsView.tsx` (replace the bar chart), and optionally the usage popover.

**Value / effort / risk.** Medium value, M effort, M risk (the projection). Cheap once Stat cards share the same data shape.

## 3. Health score — MOCK-ONLY

**Props.** `account: HealthAccount` (a score, four factors, a next move), `bands?`, `verdicts?`, `onAction?`.

**Real source.** None. There is no "account health" concept. The nearest real signals are quota windows (`quotaModel.ts:4-26`), failed runs (`analyticsTypes.ts:37-44`) and run errors, but a 0-to-100 score with four weighted factors is a judgement dressed as a measurement.

**Fabrication trap.** The entire component. A score implies a formula and a threshold; we have neither, and the owner forbids presenting estimates as fact (`AGENTS.md:201`).

**Where.** Nowhere. A CRM template component, not an agent one.

## 4. Stat cards — READY

**Props.** `stats: StatCardsStat[]` (value, label, delta, sparkline), `periods`, `period?`, `sparkRange?`.

**Real source.** `AnalyticsTotals` (tokens, run time, runs, failed runs, active runs, unreported runs) and the series per bucket for sparklines (`analyticsTypes.ts:14-55`). `periods` = 7/30/90 days (`analyticsTypes.ts:2`). Rendered today at the top of `AnalyticsView.tsx`.

**Gap.** A "delta" needs the previous period, which `usage.analytics` answers with a second call (`from`/`to` are parameters, `docs/ipc-contract.md:141`). Cheap: two requests.

**Fabrication trap.** `unreportedRuns` is real and must be surfaced, not smoothed away: a token total with unreported runs is a lower bound, and the app already has wording for it (`unreportedRunsNote`, imported at `AnalyticsView.tsx:31`).

**Where.** `AnalyticsView.tsx` header.

**Value / effort / risk.** Medium value, S effort, M risk (lower-bound honesty).

## 5. Date picker — READY AS UI, and it unlocks something

**Props.** `value`, `onValueChange`, `presets?`, `parse?`, `format?`, `weekStartsOn?`, `locale?`.

**Real source.** No data needed. But it is the one "app basic" that adds a capability: `usage.analytics` already takes arbitrary `from`/`to` (`docs/ipc-contract.md:141`), while the window only offers 7/30/90 days (`analyticsTypes.ts:2`). A date range picker turns that into a custom range with no daemon change.

**Gap.** Timezone: the RPC needs `tz` and the app passes the local zone; keep that.

**Where.** The Analytics range switch.

**Value / effort / risk.** Low value, S effort, L risk. Nice-to-have.

## 6. Segmented control — ALREADY EXISTS

**Props.** `options`, `value`, `onValueChange`, `label`, `as`.

Retinue has `apps/desktop/src/ui/SegmentedControl.tsx` (used by Connectors, Analytics and others). Adopting designme's would be a lateral move unless it fixes something. Skip.

## 7–8. Event calendar / Meeting card — NO DATA

Both need a calendar: events with times, people and join links. Retinue has no calendar, no meeting source and no integration that carries one. `BoardTaskSchedule` is a cron expression, not an event (`types.ts:793`). Do not build; these belong to the Sales CRM template, not to this app.

## 9. Tooltip — ALREADY EXISTS

`ui/Tip.tsx` and `ui/tooltipPortal.tsx` with positioning and portal handling (`tooltipPortal.mounted.test.tsx`). designme's tooltip has a richer preview card; that is a possible small upgrade, but it touches every control, so it is a design-language decision, not a data one. Skip for now.

## 10. Search input — PARTIAL

**Props.** `items`, `sources?`, `recent?`, `scope?`, `answer?`, `onSelect`, `onSubmit`.

**Real source.** `ProjectSearch.tsx` (project and file search) and the QuickSwitcher's ranker (`quickSwitcherModel.ts`) cover `items`, `scope` and `onSelect`. `recent` would be local storage (the app already keeps recent folders, `folderRecents.ts`).

**Gap.** `answer` (an inline agent answer to the query) needs a prompt round trip; it would be a new "ask from the search box" behaviour, and it must show the answer only when a real turn produced it.

**Where.** Join `ProjectSearch.tsx`.

**Value / effort / risk.** Low value, S effort, L risk. Only if the owner wants search-to-ask.

## 11. Form — READY AS A SHELL

**Props.** `fields`, `values`, `onDraft`, `onSubmit`, `invalidMessage?`, `doneTitle?`, `ref` (a `FormHandle`).

**Real source.** The app has three real forms with validation and a submit path: `TaskForm.tsx` (the task brief), `NewProjectDialog.tsx` and `ProjectSettingsDialog.tsx` (project fields and overrides). `onDraft` ("the agent drafts the rest") is a prompt, real if we send it.

**Gap.** Field validation rules are ours; designme's form is generic. Migrating a working form for its styling is low value.

**Where.** Optional replacement for `TaskForm`'s layout.

**Value / effort / risk.** Low value, S effort, L risk. Skip unless a form is being redesigned anyway.

## 12. Comments — PARTIAL

**Props.** `comments`, `people?`, `value`, `onSend`, `resolved?`, `agreed?`.

**Real source.** Retinue has line comments in the diff: `DiffBody.tsx` exports `LineComment` and `commentsMessage` (`ChangesView.tsx:9`), and `ChangesView.tsx:148` sends them as one message to the bot. They are **local to the screen** (collected, then sent as one message); there is no stored thread and no other people.

**Gap.** `people` (avatars, @mentions) and a persistent thread have no store. The bot is the only other participant, and it is reached by sending a message.

**Where.** The review screen.

**Value / effort / risk.** Low value today, M effort, L risk. The honest version is "collect comments, send to the bot", which the app already does.

## 13. Notifications — PARTIAL

**Props.** `items`, `onOpen`, `filters?`, `filter?`, `markAllLabel?`, `emptyLabel?`, `markUnreadLabel?`.

**Real source.** The three real kinds: approvals and questions (`permission.requested`, and the list in `NeedsYou.tsx:22-41`), failed conversations (`sessionFailed`, same file `:34-39`), and update notices (`UpdatesPanel.tsx`). Read state exists: `sessionSeen.ts:1-29` tracks per-conversation `attentionAt`, including `waiting_permission`, `error`, `failed`, `limited` (`:12`). Dismiss/read-all maps to marking those seen.

**Gap.** A first-class notification **record** with a read flag does not exist; read state is per conversation, not per notification. Assembling `items` is a window-side derivation, and "mark read" writes the seen map.

**Where.** The bell panel, widened from a list to an inbox.

**Value / effort / risk.** Low-medium value, M effort, L risk. Only worth it if the bell is being reworked anyway.

## 14. Profile menu — PARTIAL

**Props.** `user {name, email, initials, color}`, `workspaces`, `workspace?`, `context?`, `theme?`, `shortcuts?`, `signedIn?`, `note?`.

**Real source.** `ProfileMenu.tsx:1-25` already provides name (local storage, `readProfileName`/`syncProfileName`), a photo (`useProfilePhoto`), the tour, remote status, Settings, shortcuts, what's new and sign out. Theme is real but lives in Appearance (`appearance.ts:1-25`, `THEME_STYLES`).

**Gap.** "Workspaces" has no Retinue equivalent: projects are folders, not workspaces with members. `email` has no source (the app has no account email; the daemon has machine-level device identity, not a user account).

**Fabrication trap.** A "workspace" switcher that maps to projects would mislabel the product's main noun. Retinue's vocabulary is bot, project, conversation (see `vocabulary.ts`).

**Where.** `ProfileMenu.tsx`, if it is being redesigned.

**Value / effort / risk.** Low value, S effort, L risk. Skip.

## 15. Context menu — READY AS A SHELL

**Props.** `items`, `onSelect(key, item)`, `targetLabel?`, `children`.

Generic right-click menu. Retinue has hover actions on a message (`MessageActions.tsx`) and a per-conversation menu in the sidebar (`SessionRail.tsx`, `ConversationsPanel.tsx`). Adopting it is a small UX gain (right-click parity), with no data need.

**Where.** Message and conversation rows.

**Value / effort / risk.** Low value, S effort, L risk. Opportunistic.

## 16. Set limit — DO NOT BUILD

**Props.** `value` (a monthly cap), `spent`, `forecast`, `pauseAtCap`, `message(state)`.

**Why not.** Budgets are retired: `budget.*` answers `unsupported` (`AGENTS.md`, 12 October 2026 amendment; `docs/ipc-contract.md:543`). There is no monthly cap and nothing pauses at one. The only spend control is `automation.spendCheckUsd`, explicitly "a check-in, not a budget" (`types.ts:139-140`), and unattended runs bring their own `maxRuntimeSecs` and concurrency caps (`ipc-contract.md:118`).

**Fabrication trap.** A draggable cap that stops nothing, and a forecast built from unpriced runs. Both are the exact class the owner ruled out.

**Where.** Nowhere. If the owner wants spend awareness, it is a read-only analytics panel with "unknown" where a provider reported no cost (`ipc-contract.md:588`).
