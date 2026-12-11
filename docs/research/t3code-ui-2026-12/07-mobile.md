# 7. Mobile

T3 Code: `apps/mobile/` (React Native / Expo). Retinue: `apps/desktop/src/remote/`, `apps/desktop/remote.html`, `apps/desktop/src/remote/PhoneMachines.tsx`, `tiers.json`.

---

## What T3's mobile app is

A React Native app, not a web page: `apps/mobile` has `app.config.ts`, `eas.json`, native iOS and Android folders, Uniwind theme files, and a Detekt config for Android. Its feature folders show the shape: `home`, `threads`, `settings`, `layout`, `voice-input`, `read-aloud`, `terminal`, `browser`, `devices`, `updates`, `usage`, `workflows`, `review`, `sharing`, `triage`.

The parts that make it feel like a first-class app rather than a shrunk desktop:

### Home is a shelf list, not an infinite list

`HomeScreen.tsx` imports dedicated shelf headers: **Working**, **Snoozed**, **Settled** (`:82-90`), with "show more" per shelf (`ThreadListV2ShowMoreRow`, `:88`; `showMoreOlderSettled`, `:80`). It uses a virtualised `LegendList` (`:9-11`), grouped by project (`:111-116`), with swipe actions (`thread-swipe-actions.tsx`, `:118`), a selection bar for bulk actions (`:130-133`), filters (`ThreadListFilters.tsx`, `:126`), and a search history (`useThreadSearchHistory`, `:25`). A launch splash holds until the first rows settle (`:121`).

### One-thumb creation

`FloatingActionButton` (`:51`) and `AndroidHomeFab` give a persistent new-task action that hides on scroll (`fab-scroll.ts`). That is the mobile equivalent of the desktop composer: one reachable button, always.

### Native layout, not a web shell

`features/layout` has separate iOS and Android stack navigators (`createWorkspaceStackNavigator.ios.tsx`, `.android.tsx`), an `AdaptiveWorkspaceLayout`, a collapsed split column, an inspector sheet, workspace pane divider and pane animation, native glass header items, and safe-area aware content insets (`useContentTopInset`, `HomeScreen.tsx:3, 43`). On a tablet it is a split view; on a phone it is a stack with sheets.

### Swipe, undo, and a calm recovery

`thread-swipe-actions.tsx`, `swipe-row-activation.ts` and `ThreadUndoNotice.tsx` implement swipe-to-archive/snooze with an undo notice, rather than a modal confirmation. This is the native pattern people expect.

### Settings as a pushed stack

`SettingsScreen.tsx` is a real screen with an app bar, back behaviour, and scroll insets (`:19-57`). Pages are routes (`SettingsGeneralRouteScreen`, `SettingsAppearanceRouteScreen`, `SettingsProvidersRouteScreen`, `SettingsKeyboardRouteScreen`, and so on), and rows are `SettingsRow` / `SettingsSwitchRow` / `SettingsSection` (`features/settings/components`). The same grouping and search vocabulary as the desktop, but in a thumb-sized stack.

### Status that lives with the list

- A **host pressure** pill shows the connected host's load (`HostPressurePill.tsx`).
- The workspace connection status has its own title row (`WorkspaceConnectionTitle.tsx`, `workspace-connection-status.ts`).
- Working, snoozed and settled are visible states, not hidden filters.
- Push/notification and update handling live in `features/updates` and `features/connection`.

---

## What "world-class" means for Codex, Claude and the rest

I did not run those apps in this session; this is **[inference]** from their public behaviour and from the patterns T3 ships:

1. **A native navigation model.** Push transitions, swipe back, sheets, safe areas. A web page that looks like a list does not feel the same.
2. **One primary action in thumb reach.** New chat is a FAB or a large button, not a header icon.
3. **Structured home, not a flat feed.** Working / Needs you / Recent, with counts and collapse, so the top of the screen answers "what needs me now".
4. **Gestures with undo.** Swipe to archive or snooze, then undo; no confirmation dialog for reversible actions.
5. **Offline is a state, not an error.** A banner, last-updated time, queued sends, and a reconnect that does not lose the draft.
6. **Rich but readable messages.** Code blocks, file and image chips, and foldable long output; never a wall of unformatted text.
7. **Push notifications that deep-link** to the exact conversation or approval.
8. **Voice input** as a first-class control.

---

## What Retinue's phone PWA does today

Retinue's phone is a PWA (`apps/desktop/remote.html`, `apps/desktop/src/remote/`), served by the daemon's gateway and paired like any Remote device. It is deliberately plain, and a lot of care has gone into the safety side.

### Structure

- `RemoteApp.tsx` is a state machine: `checking | connect | waiting | bots | chat | device` (`:25`). Pairing polls every 2s (`:28`), sign-in errors have their own sentences (`:76-96`), and a device can switch between a **phone** and a **wide** layout (`layout.ts:3-10, 13-36`).
- The bots list opens a bot, then its conversations in a sheet (`ConversationSheet`, `RemoteApp.tsx:342-360`), then a chat. There is a "Start new conversations on the computer" hint (`:360`).
- `PhoneMachines.tsx` adds the host's linked machines: a machine picker (`:46-54`), a machine's bots (`:96-104`), a bot's conversations, and a chat, at the lower of the phone's tier and the link's (`:17-23`). It can start a conversation on a **linked** machine (`:85-87`, `machine.start`).

### Chat rendering

- Messages are plain text: `plain()` strips Markdown emphasis and backticks (`RemoteApp.tsx:53-56`); the log renders `<p class="rm-msg">` (`:571-585`). Long histories show the last 30 messages with an older toggle (`:574`); a machine chat shows the last 40 (`PhoneMachines.tsx:138`).
- Approvals render `ApprovalCard` only at Operator level; below that, a sentence says who can answer (`PhoneMachines.tsx:141-143`).
- Sending is a plain `<form>` with a textarea; Enter sends, Shift+Enter is a newline (`:145-149`).

### The hard limit

`session.new` is `never` for remote devices: "A remote client picks an existing bot and project through a higher-level call, not a session with an arbitrary path" (`tiers.json:1013-1017`). There is no such higher-level call for the host today (the phone can only start on a linked machine via `machine.start`, `:2049-2053`). So **the phone cannot start a new conversation on its own host**; it can only continue existing ones and start work on linked machines.

### What it does well

- The tier model is explicit and shown in words (`View only`, `Chat`, `Chat and approve`, `RemoteApp.tsx:26`).
- Offline and quiet-hours states are sentences, not spinners (`sendProblem`, `:101-110`).
- The service worker and update path exist (`serviceWorker.ts`, `applyUpdate`, `RemoteApp.tsx:20`); push cards exist (`PushCard.tsx`).
- Pairing is a real flow with a code, a waiting screen and owner approval.

---

## Concrete changes, ranked

### 1. A home with shelves and a new-chat FAB (value 5, effort M)

- Replace the bots list as the first screen with **three shelves**: **Needs you** (approvals, questions), **Working**, **Recent**. Each has a count and collapses; "Show older" pages in. This mirrors `HomeScreen.tsx:82-90` and Retinue's own `attentionOrder` (`sidebarOrder.ts`), which already sorts by attention on the desktop.
- Keep bots as a segmented view ("Team") for people who think in employees, but make the shelf view the default on a phone.
- Add a bottom-right FAB: **New chat**. It opens a bot picker (and, if item 2 is approved, a project picker), then the composer.

**Why.** The top of the phone should answer "what needs me", not "here is a roster". This is the single biggest perceived-quality jump.

### 2. Let the phone start a conversation on its host (value 5, effort M–L; owner decision)

This is a tier change and needs the owner's explicit decision, because `tiers.json` currently makes `session.new` `never`.

- Add one daemon method, for example `session.start`, that takes a **bot id + project id** (not a path), applies the same checks as the desktop's new conversation, and returns a session id. Put it at `chat` for a paired phone/tablet/browser, and keep `session.new` (arbitrary path) `never`.
- The phone's FAB then calls it. A linked machine still uses `machine.start`.
- Show the project choice as a short list of the host's recent projects, not a file browser.

**Why.** T3's mobile can start a thread; the owner asked for parity with Codex/Claude. The 17 November amendment already allows the phone to start work on linked machines; extending it to the host is a small, explicit widening with the same tier rules.

**Risk.** A project picker on a phone is a path by another name. Restrict it to projects the host already has, and never accept a free-form path.

### 3. Swipe actions with undo (value 4, effort S–M)

- Swipe a conversation row to **Archive** or **Snooze**; show a two-second undo toast. Retinue already has `session.archive` and `session.snooze` at `chat` (`tiers.json:712-719, 761-768`).
- Never a confirmation dialog for a reversible action; reserve dialogs for delete, which the phone cannot do anyway.
- Use a rounded-rectangle swipe action plate, not T3's exact colours.

### 4. Pull-to-refresh, offline banner, last updated (value 4, effort S)

- Add pull-to-refresh on every list and the chat.
- When the connection drops, show one quiet bar: "Offline. Showing the last update at 14:02." Keep the draft in the box; queue a send only if the tier allows it and say "Not sent yet".
- Reconnect automatically, and say "Back online" once.
- The PWA already knows the connection state (`RemoteApp.tsx` screen `checking`); make it a banner rather than a screen.

### 5. Readable messages without a Markdown engine (value 3, effort S–M)

- Keep plain text, but render fenced code in a monospace block, file paths as chips, and long messages with "Show more". Do not strip backticks from code; strip only emphasis markers.
- Replace the hard 30/40-message slice with "Show older" pagination that keeps scroll position.
- Show a small working line ("Claude is working") with the elapsed time, not a spinner.

### 6. Thumb-sized controls and sheets (value 3, effort S–M)

- Every tap target at least 44px; the composer's send and stop are 44px squares.
- Approvals open as a **bottom sheet** with Allow/Deny at the bottom, not inline in the log; the inline card can stay as a summary.
- Respect safe-area insets (`env(safe-area-inset-*)`) and the on-screen keyboard (`visualViewport`).
- Keep the tier badge visible in the header.

### 7. Push notifications and a badge (value 4, effort M)

- A push for "needs you" and "finished", deep-linking to the conversation or the approval. `PushCard.tsx` and the service worker already exist; the missing piece is the deep link and the badge count on the app icon (where the platform allows it).
- Respect quiet hours and the device tier; never include message content in the push (the existing privacy rule).

### 8. Stay a PWA, and say so (value 2, effort S)

- T3's mobile is native. Retinue's phone is a browser page for good reasons: no app store, the same pairing and tiers, and the CSP/no-third-party-script rule.
- Do not fake native chrome or add a third-party UI kit. Use the existing tokens, `remote.css`, and platform `env()` insets.
- Offer "Add to home screen" in the device screen, and keep the page working when opened as a plain tab.

---

## What not to copy

- T3's native navigation stack and glass headers. Retinue is a PWA; copying the look without the platform would be a costume.
- Its workspace tabs and multi-pane tablet layout. Phones come first; a split view can wait.
- Its terminal and browser features on mobile. Retinue's terminal is desktop and Retinue Web only (28 November amendment); the phone never gets one.
- Its swipe colours and icon set. Use Retinue's `--status-*` and Lucide icons already imported.

---

## The honest limit

The biggest mobile gap is not visual: it is that the phone cannot start a conversation on its own host. Everything else on this page is UI work that makes the existing pages feel like an app. Item 2 is the one that needs the owner to say yes, because it changes `tiers.json`, and that file is a security contract.
