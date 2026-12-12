# 1. Settings

T3 Code: `apps/web/src/routes/_chat.settings.tsx`, `apps/web/src/components/settings/`. Retinue: `apps/desktop/src/ui/SettingsSheet.tsx`, `settingsIndex.ts`, `SettingsParts.tsx`.

---

## What T3 does

### Structure and navigation

Settings is a **route**, not a component state: `/settings/*` renders inside an app modal (`_chat.settings.tsx:158-183`). A 48px header holds a **breadcrumb** and the close button (`:163-173`); `General` also gets "Restore device defaults" (`:32-47`). The body is a fixed 240px `SettingsSidebarNav` plus a scrolling content column (`:160-179`).

The sidebar (`SettingsSidebarNav.tsx`):

- A search field at the top, with a `/` hint (`:280-346`).
- Five groups: **Preferences** (heading visually hidden), **Agents**, **Code**, **Connections**, **More** (also hidden) — `settingsSearch.ts:144-182`. A group with a hidden heading is separated by space alone (`:143`).
- **Conditional pages**: `Tools` appears only where an environment has the Labs MCP gateway on; `Secrets` only where some environment enables secret providers (`settingsSearch.ts:184-209`). The nav is rebuilt from a small availability key, so the list is stable.
- Below `md` the nav collapses to an icon rail; the search expands over the page (`:150-151, 285-288`).
- Hovering or focusing a row preloads its section chunk (`:444-445`); the page never blocks on a fetch it did not need.

### Search that lands on a row, not a page

This is the part worth copying.

- The sidebar search is a **listbox**: arrow keys move, Enter opens, Escape clears, the active result scrolls into view, and the result row shows the section name under the setting name (`SettingsSidebarNav.tsx:246-278, 355-402`).
- `/` and `Ctrl/Cmd+F` focus it from anywhere except a dialog or a keybinding recorder (`:170-207`).
- A result carries a `targetId`; clicking navigates to `/settings/<page>#<targetId>` (`:228-244`).
- Every `SettingsSection` and `SettingsRow` registers itself as a target via `useSettingsSearchTarget` (`settingsLayout.tsx:161-186`). The target **scrolls into view, takes focus, and pulses** (`:80-155`). It waits for a folding panel's height transition before scrolling (`:99-146`), so it does not land short.
- A folded section **opens itself** when the search target is inside it: `FoldedSettingsSection.tsx:28-35` and `AdvancedSettings.tsx:22-25` both check the current target id and set `open`.

The index is not a hand-kept list of pages. It includes individual controls and keybindings: each keybinding command becomes a search item with its default keys as search terms (`settingsSearch.ts:217-231`), and each source-control host contributes its own item (`:238-260`).

### Rows, scope and inheritance

`SettingsRow` (`settingsLayout.tsx:320-616`) is a two-column row: title, reset button, inheritance marker, description, status on the left; the control right-aligned (`:569-606`). It also handles:

- **Scope**: a setting can belong to this device, an environment, a project or a checkout. The page says which (`SettingsScopeSentence`), and a row the current scope cannot change is made inert **with a tooltip that explains why** (`:460-508`).
- **Inheritance**: an icon says "Built-in default", "Set on the environment", "Overridden for this project", "Inherited from `<environment>`", or "Mixed across selected environments" (`:509-554`). A reset returns to the inherited value (`:618-656`).
- **Locked by policy**: an administrator's lock wins over every other reason, and the control is wrapped so hover and keyboard focus both explain it (`:373-387, 491-496`).

### Sparse settings

T3 does not hide most settings; it **folds** the power-user ones at the end of a section behind an "Advanced" disclosure (`AdvancedSettings.tsx:8-43`) or a whole folded section with a one-line summary and an optional inline control (`FoldedSettingsSection.tsx:9-101`). Search opens the fold. A group that cannot apply shows a quiet notice above dimmed children rather than disappearing silently (`SettingsUnavailableGroup` in `settingsLayout.tsx:273-291`).

### The Tools / MCP servers table (t3code#49729)

`ToolsSettingsPanel.tsx` is a **compact table built from a CSS container query**, not a list of cards:

- The table is `@container/tools-table`; at 42rem it becomes a grid with `Server`, `Address or command`, status and actions (`:61-68`). Below that, each row stacks (name, then address) (`:546-605`).
- Rows group as **Signed in**, **Needs sign-in**, **Other servers** (`:354-363`), with group headings only when more than one group exists (`:281-317`).
- A row shows the server icon and name, the address in monospace with a tooltip for the full value (`:1020-1054, 731-742`), a status "note" as a dot plus a short word with a tooltip detail (`:646-729`), and the actions: `Sign in` / `Sign out` / `Check again`, then an overflow menu with `Edit` and `Remove` (`:476-543`).
- A control that cannot be used is wrapped so **hover and keyboard focus** explain why (`EditControl`, `:744-776`). Managed locks use the same wrapper (`:754-756`).
- A second table lists servers found in the agents' own configs, with a filter per agent, and `Add` copies one into T3 without changing the agent's file (`:778-1017`).

### Keybinding overrides

`KeybindingsSettings.tsx` is a full editor, not a text field:

- A search box inside the page (`:120-158`), grouped rows (`buildKeybindingRows`, `groupKeybindingRows`), a per-command record control, and a **`when`-clause builder** with `and`/`or` groups (`:160-180`).
- Conflict labels (`keybindingConflictLabels`), source labels (default / user / server) (`:80-101`), and unknown `when` variables surfaced (`:92-99`).
- Every command is also a global settings-search item, so "toggle model picker" is findable from the sidebar search (`settingsSearch.ts:217-231`).

---

## What Retinue does

### Structure and navigation

`SettingsSheet.tsx` is a **modal sheet**, opened by app state (`App.tsx:780, 1890`) and lazily loaded (`App.tsx:180-184`). Its nav is one column, five groups and ten tabs:

- `NAV` at `SettingsSheet.tsx:77-112`: **App** (General, Appearance, Companion, Keyboard, Dictation), **Work** (Chat, CEO, Coding agents, Memory, Skills), **Connections** (Remote access, Machines, Retinue Web, Chat apps, Connectors, Retinue MCP, Computer use), **Privacy & security** (Approvals, Vault, Secrets), **System** (Updates, Backup, Health check, About).
- Only **Coding agents** keeps tabs (Agents, Accounts, Providers) shown as a sub-tab row under the title (`:615`); every other page is one row.
- The nav renders at `:617-627`; the page title and close button share a header (`:612-616`).

This is already close to T3's five-group, per-page model. The differences are in search and in the absence of a breadcrumb, not in the grouping.

### Search

Retinue has a settings index and a search box, and it is **label-level, not row-level**:

- `SETTINGS_INDEX` (`settingsIndex.ts:29-128`) has one entry per setting: `page`, `group`, `label`, `keywords`.
- `searchSettings` (`settingsIndex.ts:131-142`) is case-insensitive, every word must match, label hits rank first, capped at 8. It is tested (`settingsIndex.test.ts`).
- The sheet renders results as a listbox-ish block and Enter opens the first (`SettingsSheet.tsx:619-622`).
- `openSearchResult` switches the page and calls `flashGroup(entry.group)` (`:586-590`). `flashGroup` finds a `.settings-group-head h3` whose text equals the group, scrolls it to the start, and adds `.settings-flash` for 1.4s (`:592-601`).

So: search finds a **group**, not the row. Two settings in the same group land on the same heading. There is no arrow-key navigation, no `/` shortcut, no focus transfer (only a visual flash), and no searchable keybinding or row-level target.

### Rows and sparse settings

`SettingsParts.tsx` is small: `SettingsGroup` is a title plus a rounded card (`:9-14`); `SettingsRow` is `RowCopy` plus a control (`:46-51`). `RowCopy` shows the hint inline in Haze and behind a "?" otherwise (`:36-44`).

There is **no fold**, no per-row search anchor, no inheritance/mixed marker and no "why is this disabled" wrapper. Pages that need sparse presentation either hide the row behind a feature flag (`featureRow`, `SettingsSheet.tsx:605-608`) or leave it visible.

### The Connectors page (Retinue's MCP equivalents)

`ConnectorsPage.tsx` (17 KB) manages MCP servers. It is a page of rows, not a container-query table. There is no group-by-state, no per-row "Needs sign-in" dot, and no keyboard-focus explanation for a disabled edit control. `ConnectionsPage.tsx` covers the Retinue MCP endpoint.

### Keybindings

`KeybindingEditor.tsx` edits `shortcuts.bindings` (a small set: the quick switcher, terminal, settings, shortcut sheet, search project, new conversation, toggle panel, ask several — `shortcuts.ts:6-15`). The settings index has **one** entry for the whole keyboard page (`settingsIndex.ts:71-72`), so an individual shortcut is not findable and not a search target.

---

## Concrete changes, ranked

### 1. Make every settings row a search target (value 4, effort M)

**What to build.**

- Give each `SettingsRow` an id: `data-settings-target="<page>-<slug>"`, and add a `targetId` to each `SettingsIndexEntry`. Prefer generating both from one list, so a renamed row cannot drift from the index; `settingsIndex.test.ts` already guards labels, extend it to guard targets.
- On a result click: `switchPage(page)`, then in a layout effect find `[data-settings-target="<id>"]`, `scrollIntoView({ block: 'center', behavior: reduced ? 'auto' : 'smooth' })`, `focus({ preventScroll: true })`, and reuse the existing `.settings-flash` pulse (`SettingsSheet.tsx:592-601`). Clear the target after it is handled, as T3 does (`settingsLayout.tsx:174-186`).
- Add `role="listbox"` semantics and keyboard handling to the results: ArrowDown/ArrowUp move, Enter opens, Escape clears (`SettingsSidebarNav.tsx:246-278` is the pattern).
- Add `/` to focus the search field; ignore it while a text field or dialog has focus.
- Add a breadcrumb in the header: `Group › Page` (T3 `SettingsBreadcrumb`). It costs one line and makes deep pages legible.

**Why.** Retinue already has the index; this turns it from "jump to a page" into "jump to the switch". It is the single highest-leverage settings change.

**Files.** `apps/desktop/src/ui/settingsIndex.ts`, `SettingsSheet.tsx`, `SettingsParts.tsx`, `settings.css`, `settingsIndex.test.ts`.

**Risks.** A row can be conditionally rendered (a feature flag, a platform check). A target that is not mounted must fall back to the page top and say so once, not scroll to nothing. T3 solves this with a scope notice (`_chat.settings.tsx:81-115`); Retinue can fall back to the group.

### 2. Fold advanced and sparse rows, and open the fold on search (value 3, effort M)

- Add a `SettingsFold` component (title, summary, chevron, `Collapsible`) and an `Advanced` tail inside a group, modelled on `FoldedSettingsSection.tsx` and `AdvancedSettings.tsx`.
- Mark rows `advanced`; they render inside the fold by default.
- When the active search target is inside a fold, open it before scrolling. Reuse the target id from item 1.
- Use it first on **Chat** (retry cap, context order, automatic titles, undo), **Agents** (custom launchers, dynamic workflows) and **Appearance** (fonts, density, text size) — the pages with the most rows.

**Design.** The chevron turns 90°, the fold animates grid rows 0fr→1fr at 180ms, reduced motion instant. These are Retinue's existing rules (`design-language.md`, "Folding animates"); do not copy T3's `data-starting-style` machinery.

### 3. Turn Connectors into a compact table (value 3, effort M)

- Use a container query (`@container`, `@min-[42rem]`) with three columns: **Server**, **Address or command**, **Status**; actions right-aligned. Below the breakpoint, stack name over address, as `ToolsSettingsPanel.tsx:546-605` does.
- Group rows by **Connected**, **Needs sign-in**, **Other**; show group headings only when more than one group exists.
- Give each row a status dot plus a word ("Signed in", "Needs sign-in", "Unreachable", "Turned off") with a tooltip detail, and the same actions in a fixed order: sign in/out or check, then an overflow for edit/remove.
- Wrap disabled actions in a focusable explanation, as `EditControl` does (`ToolsSettingsPanel.tsx:744-776`). Retinue's rule is that an icon is never animated to mean busy; a disabled action with no explanation is the settings version of the same problem.

**Files.** `ConnectorsPage.tsx`, `connectors.css`, and a small shared `SettingsTable` if the Machines page later wants the same shape.

### 4. Make each keybinding a search target, and show its `when` (value 3, effort S)

- Extend `SHORTCUT_ACTIONS` (`shortcuts.ts:6-15`) with a `keywords` field, and emit one index entry per action from that list, not a single "Keyboard shortcuts" entry.
- Give the row in `KeybindingEditor` the same `data-settings-target` id.
- Show the default beside the custom binding, and a conflict line in the daemon's own words. Retinue already refuses reserved keys with a sentence (`shortcuts.ts:67-72`); show that sentence next to the field rather than only on submit.
- A `when`-clause builder is **not** needed for Retinue's eight actions. Do not import T3's AST editor; it is built for 60+ commands.

### 5. Scope and inheritance markers, where they apply (value 2, effort M)

Retinue's settings are mostly device-level, so most rows have nothing to inherit. Apply the pattern only where a value can differ by conversation or project:

- model and effort (a conversation's own choice over the bot's default),
- approval mode (conversation over global default),
- project settings (folder, worktree policy).

For those rows, show the effective value and a "Reset to the bot's default" action. Do not add environment/project/checkout scope machinery: Retinue has no such setting model, and inventing one would be a daemon change disguised as UI.

---

## What not to copy

- T3's 240px nav with hidden group headings separated only by space: Retinue's labelled groups are clearer.
- Its `Restore device defaults` button: Retinue has no equivalent undo path, and a reset that cannot be undone is worse than no reset.
- Its route-per-page architecture: Retinue's sheet is a deliberate modal and works.
- Its exact table chrome (hairline under every row, 42rem breakpoint constant): take the **pattern** (container query, grouped rows, focusable disabled explanations), then draw it with `--radius-*`, `--line`, `--surface-*` and sentence-case copy.
