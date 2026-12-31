# Lessons: UI, styles and the preview

Components, CSS, looks, the composer, the companion, the browser preview and what the window shows. Part of the living log indexed in [../lessons.md](../lessons.md).

Newest first. One entry per lesson: date, area, symptom, root cause with evidence, fix, how to avoid it. Before adding, search this folder (`grep -rn <word> references/lessons/`); if an entry covers the topic, update it. Remove entries that stop being true (the history stays in `docs/history/`).

## 2026-12-31 · UI · the settled "Thought for N s" line sat above the activity summary; the owner wanted it in the reply footer on the right

- **Owner wording:** "I want the thought instead of it showing above the commands and tools and so on, to be on the same line as reaction and the time of the reply but on the right side."
- **Fix:** `ThoughtDisclosure` moved out of `ActivitySummaryLine` (`ActivityDetails.tsx`) into `ui/ThoughtDisclosure.tsx`. `App.tsx` renders it inside `.message-footer` next to `<MessageActions>` on the last ordinary assistant reply of its turn (`lastReplyByTurn` map), never on `ActivitySummaryLine`. `.message-footer` is a flex row; `.message-footer > .activity-thought { margin: 0 0 0 auto }` pushes the thought right while the actions and time stay left, still fading in on `.message-action-shell:hover`/`:focus-within`. The thought stays visible without hovering because it is a sibling of `.message-actions`, not inside its `opacity: 0` toolbar. When `experimental.messageActions` is off, `.message-footer.thought-only` still renders the thought row.
- **Avoid:** do not put always-visible content inside `.message-actions` (it is hover-opacity); `MessageActions` stays a pure toolbar. Pinned by `activityLines.mounted.test.tsx` (thought opens, CSS alignment) and `App.agent.mounted.test.tsx` ("puts a settled thought in the reply footer on the right").

## 2026-12-30 · CSS · one-line notices were built for a wide chat, and a document beside it leaves about 280px

- **Symptom:** with a document open, the usage-limit line cut off its last button and a failure line gave its reason 54px.
- **Root cause:** `.problem-line` was a grid with an `auto` button column, and `.composer-limit-end` never shrinks.
- **Fix:** `.problem-line` is a wrapping flex row (the reason has a 160px basis, so the buttons go under it), and `.composer-limit` is a container that hides the words "Auto-resume" under 380px.
- **Avoid:** check every line in the conversation or composer with a document open (`openDocument` in the preview), not only at full width.

## 2026-12-29 · UI · One-line errors, the live limit line and the quiet task list

- **What:** the failure card, the grey notice boxes, the pinned plan and designme's Step loader are gone; see the owner's rules in `design-language.md` and the map entry for `ProblemLine.tsx`.
- **A theme can put a box back.** `themes/haze-zephium.css` painted `.turn-plan` after its own stylesheet stopped doing so. After removing a surface, search every `.css` for the class and look at Haze, Stone and one installed theme.
- **A button that shares a class with a note loses its reset with it.** Taking the background off `.team-notice` gave "Opened a pull request" the browser's own grey button. Give a button its own `background: none`.
- **Count the braces after editing CSS by script.** A regular expression that removed a rule also ate the closing brace of a one-line `@media`, which silently disabled everything after it; only `ShellPolish.mounted.test.tsx` noticed.
- **`node_modules` can be there and be empty.** The main checkout held three leftover folders, so `tsc` was "not recognized" and a filtered log looked clean. Read the exit code, not the filtered lines.

## 2026-12-25 · UI · Building the research ideas: measurements, busy, lists and photos

- **What the daemon sends as "this one measurement" must be replaced whole.** `session.context.updated` without `contextCategories` clears them: keeping the last list beside a newer total shows parts that do not add up.
- **An effect that starts something when a list is empty must wait until the list was asked for.** The terminal dock read a ref that was true from the first moment, so after a reload it opened a second shell before it heard about the first. Use state that turns true when the answer is in.
- **Never let a courtesy question block an action.** `terminal.busy` has a short time limit, and only a clear yes asks before closing; no answer, `null` or an error closes at once.
- **`busy` is a counter, and it locks the smallest thing.** One flag for every request locked the message box while an approval was answered, and the first answer to come back unlocked it for the others.
- **A refreshed page of messages is not the whole conversation.** Merge it into what is loaded (`keepLoadedTranscripts`, `holdsMoreThan`), or reconnecting throws away what the owner scrolled back to.
- **A photo taken before a theme has loaded shows the look underneath.** Wait for the control you want to press, not for `main`: a click on something not drawn yet is lost without a word, and reads as a fault.
- **A browser check that fails once is a fault until shown otherwise.** `check:browser` failed on a busy machine and passed three times after. The cause was real: for 260 ms after a send every scroll was ignored. Reproduce the exact moment, before and after the change.
- **`.row > svg { opacity: 0 }` hides every icon in the row,** not only the arrow that shows on hover. Name the one you mean (`:last-child`).
- **Notices are global to the window.** One test's toast leaks into the next, so a test can pass on a slow machine and fail on a fast one. Dismiss them in `afterEach`.
- **A sleeping face says "free".** `SleepingFaces` gets only employees who have nothing to do, or a face sleeps beside the word "Working".
- **A `var()` fallback hides a token that does not exist.** `--surface-active` was never defined; the pressed surface is `--surface-selected`.
- **A flag that is absent when false survives a spread.** `{ ...cached, ...listed }` kept `interrupted: true` after the work went on. Copy such fields by name.
- **A new scene needs two entries:** `preview/demoRegistry.ts` and `preview/inspector/scenarios.ts`. Phone demos click the cast's names (Ada), not the coding agent's.
- **Chart colours live in `theme.css` as `--series-1` to `--series-6`,** checked as a set in both surfaces. Use them in order; name each part in text beside its colour, because three of the light ones are too faint to stand alone.

## 2026-12-25 · Themes · Portrait, and what a second theme with a kit showed

- **Never call a hook behind `&&`, `||` or `?`.** `applied && !usePlainPages()` in `FlairBanner.tsx` ran one hook more once a theme was on. Settings lies over the open page, so turning a theme on or off with Tasks open threw "Cannot read properties of undefined (reading 'length')" and the window fell to the error screen. Nothing lints for this. `FlairBanner.mounted.test.tsx` turns themes on and off under a mounted banner.
- **Colour from a person is never used as it is.** `ui/employeeLight.ts` takes the ground behind the head in the photo (`photoGround` in `picturePalette.ts`), or the chosen colour without a photo, keeps its hue and fixes its lightness in OKLab (`--who`, `--who-bright`, `--who-deep`). Contrast is then the same for black, white and yellow. `portraitTheme.test.ts` checks every swatch and the hard colours on every mixed surface. An employee with a photo has no colour choice, so the stored colour does not match the picture.
- **A tint lives on `.app-shell`, not on `:root`,** and is set only when the page is about one person. Dialogs hang from `body` and stay neutral.
- **Look at the Desk layout too.** Its details column is 300px, Classic's is 320px, and `.context-pane > *` had a `min-width` of 320px. Any theme that sets its panel in from the edge was cut off on the right. In the same layout the request joins the message box (`.now-bar + .composer-box`), so a kit that rounds the box has to give the bar its own card.
- **A kit colours designme's parts through designme's own names** (`--dm-surface`, `--dm-btn-1` and the rest) on `.question-stepper.dm-retinue`. Otherwise the question card stays grey-brown.
- **A scroll bar's lane cannot be painted by what scrolls.** A light that runs to the edge ends in a visible strip, so fade it at both sides, and let the content reach under the lane or it sits off centre.
- **Photograph with `layout=classic` or `layout=desk` in the address.** The preview remembers the last one, so later pictures quietly show the wrong window.

## 2026-12-24 · Themes · Onyx, and how a new theme is approved

- **Show one finished screen first.** The owner rejected six metaphor themes the same day ("kids games and not something professionals will use"). A theme's interest comes from light, depth, type and real content (the employee's card and week), never from a drawn metaphor. Draw one real screen, get a yes, then build it, then draw the next.
- **Where Onyx lives:** `ui/themePacks/onyx.retinue-theme.json` (tokens), `ui/kits/onyx/onyx.css` (material and layout, every selector starts `:root[data-kit="onyx"]`), and two lists in `ui/themePacks.ts`: `EMPLOYEE_FORMS` (which form of `EmployeeCard.tsx` opens the details panel, with `WeekStrip` below it) and `PLAIN_PAGE_KITS` (no coloured `FlairBanner`). `onyxTheme.test.ts` checks contrast on every surface and on a picked row, in both modes, and refuses animation, blur and pixel radii.
- **The week is real:** `ui/employeeWeek.ts` reads `usage.analytics` for one employee, daily, and reads again only when a turn ends. The daemon sends every day of the range, so a missing hour is a real zero; a failed read says "Could not be read".
- **A theme's font did not reach designme's parts.** The question card and the status pill drew in designme's own Inter under every installed theme, because `--dm-sans` is set on designme's scope. `designmeScope.css` now sets it to `--font-ui`.
- **`:is()` drops pseudo-elements silently.** `:is(.a, .a::after)` styles only `.a`; write the `::after` rule on its own.
- **A new kit's CSS import needs the same mock** as `./kits/uilibrary/kit.css` in tests that run without a DOM (`themePacks.test.ts`, `motionPrefs.test.ts`).

## 2026-12-25 · UI · Drafts, approvals, pages and motion: what a wait or a click may lose

- **After any wait, compare the target with what is open.** "Stop and send" waited for the stop, then sent the box of the conversation open by then. Keep the id from before the wait and check `selectedSessionIdRef` after it.
- **Never put a move off until the message box loses focus.** Blur is the first half of every click, so Send or Attach would land in the other conversation. An approval that arrives while words are being typed gives its move up.
- **Whatever opens a conversation calls `leavePages()` first,** or it opens behind the page. When the owner's own click does it, wrap both in `afterEdits(() => ...)`: it asks before unsaved edits on an employee's page are dropped.
- **Tell the shell with `announceSession()`, never `setActiveSession()`.** `active-session` goes to every window, the sender included, so an unknown echo looks like a click in the tray.
- **An unfinished answer lives in `ui/questionDrafts.ts`,** by request id, in memory only. The card is taken away whenever another conversation opens.
- **A script asks `ui/reducedMotion.ts` before it moves anything,** never `matchMedia`, which cannot see the owner's choice in Settings. A smooth scroll takes `scrollMotion()`. `reducedMotion.test.tsx` refuses both elsewhere.
- **A CEO's card is answered with `proposal.decide`, not `permission.reply`.** On the phone, `phoneRequest()` states every kind in full (owner, 26 December 2026) and offers only Reject where a choice is missing that the computer has to make. A kind it does not know, and a permanent deletion, wait for the computer: add a new kind there with all its words.
- **Give a test conversation a message.** Leaving an empty one removes it, and the test then fails somewhere else.
- **`vite.web.config.ts` needs a relative `--outDir`.**
- **The phone has its own stylesheet list, in `remote/main.tsx`.** `approval.css` was split out of `styles.css` and added only to the desktop's `main.tsx`, so the phone's approvals were bare for two days and no test noticed. When a shared component's CSS moves, add it there too and look at `/remote.html?phone=paired`.
- **`remote/main.tsx` loads `transport/platform` before `../tauri`,** as the desktop does. The other way round the phone demo is a blank page: "Cannot access 'previewMode' before initialization". The preview build holds only `index.html`; the phone page needs `npx vite --config vite.preview.config.ts`.

## 2026-12-20 · CSS · `.app-shell.doc-open` lost to `haze-zephium.css` and `shell.css`, and the document outline squeezed narrow panes

- **Symptom:** opening a Markdown file showed an unresizable right panel squeezed to a few characters per line (or invisible in Haze when the inspector was closed).
- **Root cause:** (1) `DocumentPane.tsx` imports `documentPane.css` through `App.tsx` (`main.tsx:6`), *before* `shell.css` (`main.tsx:18`) and `haze-zephium.css` (`main.tsx:36`). In Stone, `.app-shell.inspector-open` (`shell.css:8`) tied specificity with `.app-shell.doc-open` and won by source order (pinning column 4 to 320 px whenever `detailsVisible` stayed true); in Haze, `haze-zephium.css:128-129` had higher specificity `(0,5,0)`/`(0,6,0)` and had no `.doc-open` rule at all (pinning column 4 to `0` or `300px`). (2) `.document-main.with-outline` gave 140-200 px to the outline whenever the window was over 1180 px, regardless of the document pane's own width, leaving ~44-120 px for Markdown text. (3) Stacked flex buttons inside an `auto` CSS grid row with a `%` `max-height` shrank vertically because `flex-shrink` defaulted to `1` and `%` on an `auto` row is indefinite.
- **Fix (`fix/resizable-document-panel`):** `App.tsx` omits `inspector-open` while `docVisible` is true; `documentPane.css`, `haze-zephium.css` and `professional.css` all drive column 4 from `--doc-w` (clamped against `100% - var(--doc-left-w) - var(--doc-chat-min)` so four columns never overflow); `DocumentPaneResize.tsx` adds a left-edge drag/keyboard/double-click handle persisting `--doc-user-w` on `.app-shell` via `retinue.document.width`; `DocumentPane.tsx` measures the pane via `ResizeObserver` to auto-collapse the outline below `620px` while `@container document-pane (max-width: 619px)` stacks an explicitly opened outline above the body with `max-height: 200px` and `flex: 0 0 auto` buttons.
- **Avoid:** any `.app-shell` column state needs matching rules in `documentPane.css` (or `shell.css`), `themes/haze-zephium.css`, `professional.css` and `desk/desk.css`, and must be checked in Haze (default look), Stone, dark/light and narrow widths. Use container queries / measured pane width—not window `@media`—for inner pane breakpoints, and never combine `%` `max-height` on an `auto` grid row with shrinkable flex items. `--doc-w` must not floor at 360px when the remaining width is smaller: Stone Classic at 1200px is 280+248+320+360=1208, and `clamp(360px, …, 352px)` resolves to 360px. Floor with `min(360px, var(--doc-max-w))` instead.

## 2026-12-16 · CSS · A stray bracket drops the whole declaration, silently

- **Symptom:** the sidebar Local/Remote switch (and cards on Team, Skills, Machines, OpenUI) had square corners.
- **Cause:** `border-radius: var(--corner));` in 40 places across 12 stylesheets. The browser discards the declaration; nothing warns.
- **Fix:** removed the extra bracket; `ui/cssParens.test.ts` fails on any declaration whose brackets do not pair.
- **Avoid:** after a search-and-replace over CSS values, run that test.

## 2026-12-15 · UI · Wolfie's 0.3.0 audit: every page opener leaves the group page, and a new card kind needs its renderer

- **Symptoms (frontend half of the audit):**
  - Team, Usage, Schedules and New task left the group page on screen (`groupOpenId` is the first branch of the main pane).
  - "Ask the CEO on another agent" opened the CEO's ordinary chat: the troubleshooting conversation has no `agentId`, and `selectedSession` matched on `agentId` only.
  - The CEO's group cards rendered "Do something" with an empty body, and a folderless create could not be approved.
  - Also: the Workspace kit hid the `+` menu (the only way to import or switch mode); a badge's failed cross floated off its dot; the timer sheen ignored Motion › Reduced; `CappedSteps` rebuilt its ResizeObserver on every render; the work line's loader never got the turn's activity; every FailureCard ran `turn.errorDetails` (with the daemon's health checks) on mount and again on Copy; a group's new message dropped older pages; Archive closed the page even when it failed.
- **Fix:**
  - Openers clear `groupOpenId` (and the team and employee pages).
  - `selectedSession` accepts a `troubleshoot` link whose `ceoAgentId` is the shown CEO.
  - `ProposalCard` has a `group` branch, with a project picker that gates Approve.
  - `fixtureScenes` `proposal-group` and the `proposal-group-cards` demo.
  - `errorDetails` is cached per turn.
  - `useGroups` merges messages by id.
  - `mentionRanges` highlights mentions by the daemon's boundaries.
  - Both group dialogs use `useDialogAccessibility` and a portal, with the shared `Select`.
- **Rule:**
  - A new main-pane branch means every page opener clears it: search for each `setTeamPage(` and `setAnalyticsOpen(true)` caller.
  - A new daemon `proposal.kind` ships with its `ProposalCard` branch, a scene and a demo in the same PR.
  - A kit that hides sidebar controls must keep every action reachable.

## 2026-12-15 · UI · The window's mention rule is the daemon's, character for character

- **Symptom:** Grey's edge cases (`docs/research/groups-2026-12-14/edge-cases.md`) found the composer's audience chip promising what `group.send` would not do: `me+@Ada` named Ada, `@Ada @AdaX` hid the unknown `AdaX`, `@José` became `Jos`, `@everyone @Fifi` dropped "not in this group", and "Show earlier messages" sent `before: seq` where the daemon takes a message id.
- **Root cause:** `audienceFor` used regexes (`\b`, `\w`, `replace`) where the daemon scans characters with Rust's `is_alphanumeric`; the preview fixture accepted the wrong cursor type, so nothing showed it.
- **Fix:** `audienceFor` (`ui/groups/groupTypes.ts`) is now a scanner that copies `groups::parse_mentions` step by step: the characters that cancel an `@` before it, `\p{L}\p{N}` for letters and digits, every hired name longest first, the token rule and the case-insensitive dedupe. `loadOlder` sends `messages[0].id`; `fixtureGroups.ts` refuses a non-string cursor as the daemon does.
- **Rule:** when the window predicts a daemon decision, port the daemon's algorithm rather than approximating it, and make the preview fixture refuse what the daemon refuses. A change to `parse_mentions` changes `audienceFor` and `groupTypes.test.ts` in the same PR.

## 2026-12-14 · UI · Groups window: a page below `src/ui` needs every build's tauri alias

- **Symptom:** the group page said "The local Retinue daemon is available only in the desktop app." in the preview. **Root cause:** `ui/groups/useGroups.ts` imports `../../tauri`, and the preview, web and remote builds swapped the module only for the exact specifier `../tauri` (`vite.preview.config.ts`, `vite.web.config.ts`, `vite.remote.config.ts`). **Fix:** the aliases match `^(\.\.\/)+tauri$`. A Vite config change needs the preview server restarted.
- **A page inside the main pane is not a second `conversation-pane`.** The app already wraps the page slot in one (a flex column); a nested `.conversation-pane` did not stretch, so the composer sat under the last message. The page root is its own class with `flex: 1`.
- **Leaving a page is two paths:** `leavePages()`/`closePages()` for the sidebar's places, and `selectAgent`/`selectConversation` for an employee or a conversation. A new page state (`groupOpenId`) is cleared in all four, not in an effect on `selectedSessionId` (the preview's `?open=` would be undone by the first selection).
- **Demo coverage reads fixture files by name:** a new fixture module goes into `fixturePaths` in `preview/demoCoverage.test.ts`, or every `group.*` call counts as missing.

## 2026-12-14 · UI · Every icon in every pack: meanings, shorter forms and a sibling pack

- **Symptom:** in Phosphor, Tabler or Kubai many icons stayed Lucide (the owner: "some icons are missing"). **Root cause:** `ui/icons/generate.mjs` matched a Lucide name only to a hand-written synonym or the same name, so Phosphor drew 165 of 286 and Tabler 177. The committed maps were also stale on main (`--check` failed), because new icon imports had landed without regenerating.
- **Fix:** the generator squashes every glyph name (lowercase, no dashes; Tabler loses its `Icon` prefix, Hugeicons its `Icon` suffix, and a bare word stands for its lowest number), then tries the pack's own pick, the name, a shared `meanings` table, the name without its digit, without a framing prefix (`Square`, `Circle`, `Badge`) and with tokens dropped from the end (`FolderGit2` → `Folder`). `--missing` prints what is left. Coverage: Phosphor, Tabler, Hugeicons and Kubai line 286/286, Kubai colour 280 (it lacks plain check, plus and x, and `FALLBACK` borrows them from Kubai line at runtime), Iconoir 275.
- **Two packs, MIT:** Iconoir (`iconoir-react/regular`) and Hugeicons (`@hugeicons/core-free-icons`, drawn by `HugeiconsIcon`). Neither allows per-icon import paths, so their maps import by name; the production chunks were 222 and 248 kB, so tree-shaking worked. A test that loads them needs a 30 s limit (the index loads whole under vitest).
- **Kubai colour inks three ways** (`appearance.iconColor`: accent, multi, ink). Multi colours by meaning through `iconTone(name)` (danger red, success green, files blue, git orange, people violet, messages teal) with `badgeColor: 'semantic'`. The daemon validates icon pack ids and appearance keys (`setting_catalog.rs`, router's `validation_key`, the backup allowlist, storage), so a new pack or key needs that change with it.
## 2026-12-14 · UI · The dynamic loader: fourteen picks, following the turn, in every look

- **Symptom:** the owner did not see the thinking loaders and disliked the ten picked. **Root cause:** `WorkingMark` and the composer pill drew a loader only under an installed theme (`active ? … : null`), and the conversation's line only knew tool steps, never thinking, waiting or starting.
- **Fix:** the kit (`kits/amicro/thinking-loaders`) is now the owner's fourteen (13 from Amicro, MIT; Popping dots is Retinue's own, since it is not on amicro.dev). The working line draws its loader in Haze and Stone too; the composer pill stays a theme feature. `turnActivityFor(session)` (no clock) gives thinking, waiting or the tool step, and `WorkingMark` takes `activity`, so App's starting, working and waiting lines each pass theirs. The mark is keyed by loader id with `.is-swapping`, so a change of activity rises in.
- **Rule kept:** where Amicro animates `gap` (Morph Ring) or `border-radius` (Morphing Shape, Shape Shift) or uses an SVG goo filter (Liquid Dots), the mark is redrawn with translate and a square-to-circle opacity cross-fade. `ThinkingLoaders.test.tsx` parses every `@keyframes` block and fails on any property but `transform` and `opacity`.
- **A `.dm-tl` sets `--dm-tl-size` on itself,** so a parent's variable is ignored: size a loader with a selector that targets `.dm-tl` (`.lr-big .dm-tl { --dm-tl-size: 48 }`).
- **A standalone preview page must import `transport/platform` first** (as `main.tsx` does): `platform.ts` and `tauri.ts` import each other, and a page whose first import reaches `tauri` through `turnIndicators` dies with "Cannot access 'previewMode' before initialization". The review page is `/loader-review.html`.

## 2026-12-14 · UI · Themes are a gallery; a kit can change the shell; a page header is part of the page

- **Seven more themes, all data.** Midnight, Paper, Ember, Forest, Graphite, Lilac and Workspace are `retinue-theme` JSON in `ui/themePacks/`, listed in `FEATURED_THEMES` (installed ones first, the rest one click from install-and-apply). `themePacks.test.ts` runs every featured theme through `parseThemePack`, so a bad token fails the build. `?theme-pack=<id>` applies any of them in the preview.
- **The Themes section draws each theme as a little window** (`ThemeCard` in `ThemePackSettings.tsx`) from that theme's own tokens for the current mode, read with `previewColours`. A token that is a `var(...)` (Library's) can't be read outside its kit, so the card falls back to neutral values. The off-centre bin came from `.theme-pack-actions button { display: inline-flex; gap }` overriding the icon button: the new `.theme-card-remove` is a 28px `grid; place-items: center`.
- **A kit may change the shell, never ship code** (owner: "a theme … modifying the actual shell"). The `workspace` kit (`kits/workspace/`) adds a list of places at the top of the sidebar (New, Search, Tasks, Scheduled, Usage, New project, Hire), each an action App already has (`openWorkspacePlace`), and `workspace.css` hides what it replaces, under `:root[data-kit="workspace"]` only. The daemon keeps no kit allowlist, so a new kit id needs no backend change; the UI's `THEME_KITS` is the list.
- **A settings page header is part of the page under a theme.** `SettingsPageBanner` is no longer a FlairBanner card: the sheet gets `.has-hero`, the head row takes the header's grey so one background runs from the top behind the X, the title fades into the page, the eyebrow is gone and the page's own nav icon sits large and faint on the right (replacing the grid-floor drawing the owner found incomplete). The `h2` stays for screen readers. Appearance and Usage keep their FlairBanners.

## 2026-12-14 · UI · Five rows then scroll; one dock for both skins; a sweep, not a bounce

- **Step lists cap at five rows.** `CappedSteps` in `ActivityDetails.tsx` measures where the sixth row starts and sets `max-height` there (rows differ in height, so a fixed CSS height would cut rows), re-measuring through a `ResizeObserver`. A cap of 0 (before layout, or in jsdom) means no cap. The list fades at its bottom edge and takes focus for keyboard scrolling. Scene and demo `step-lines-long`.
- **Haze's sidebar bottom is Stone's** (owner: "follow the stone one because the stone one is better"): the Haze dock block in `haze-zephium.css` (a grid of a 40px avatar plate, a rule and a square Remote tile) and its Professional-mode rows in `professional.css` are gone; Haze keeps only its colours there.
- **A live timer sweeps, it does not bounce.** A second `@keyframes pro-breathe` with `scale: .86` overrode the opacity-only one; the owner saw the timer zoom. Now `WorkTimer` renders a bright copy inside `.pro-timer-sheen`: the 40%-wide window slides right while the copy slides left by the same distance, so it lines up with the digits. Only transforms animate. Check for duplicate `@keyframes` names before adding one: the last one wins silently.
- **Failed keeps still; its cross fades.** `ProBadge`'s failed icon is a still circle plus an HTML `.pro-status-cross` layer with an opacity animation (never inside the SVG). The shake is gone in every skin.
- **The sidebar's usage follows the open employee in both modes,** keyed by provider and account so a switch cross-fades (`.usage-swap`).

## 2026-12-14 · UI · The failure card asks before it offers the CEO, and survives an older daemon

- **What:** a failed turn (then a card, since 29 December 2026 the line in `ui/FailureLine.tsx`) shows the failure code and step, "What Retinue did" (from the turn's `retryDecision`, `attempt`, `recoveryHandled`, `delivery`), Copy error details (`turn.errorDetails`), "Issue reported" when telemetry sent it, and an Ask the CEO button routed by `troubleshoot.health`: on a healthy agent when the CEO's own is failing, or opening the CEO's conversation with the facts in its message box when none is ready.
- **Rule:** every new daemon answer is checked for shape before use (`answer?.ceo`), and an error or a missing method leaves today's behaviour (plain "Ask the CEO", Copy hidden). The card's effects key on whether the button exists (`!!onTroubleshoot`), never on the callback, because App passes a new function on each render.
- **Gotcha:** `App.agent.mounted.test.tsx`'s first test runs near its 5 s limit under machine load and then times out, and every test after it fails too. Rerun it alone (it takes about 2–3 s) before blaming the change; a slow run is not a hang.
- **Reducer:** `types.ts` keeps `step`, `attempt` and `retryDecision` from a live `turn.error`, each only when it has the right type.
## 2026-12-14 · UI · A mock is built inside the shipping shell, never a lookalike

- **What:** the first groups mock drew its own Slack-style sidebar (workspace header, `#` channel tree, direct messages). The owner: "the side bar in the mock drifted so much from what makes retinue sidebar what it is right now this is not realistic of what will be implemented when it ships."
- **Rule:** a mock of a new feature shows where it would land in today's window. It uses the real shell's markup and class names (`main.app-shell`, `aside.sidebar` with `team-group` / `bot-row team-row` rows, `aside.conversations-panel` with `convo-project` / `convo-row`, `section.conversation-pane`) and loads the same stylesheets `main.tsx` loads, then adds only the new parts (for groups: a Groups section in the rail under Employees, the members' conversations in the Conversations column).
- **How:** read the live markup from the running preview (`document.querySelector('aside.sidebar')`, `.conversations-panel`) before writing the mock. Inline sizes are part of it: a row's `profile-photo-mark` gets `width/height: 40px` inline, so copying the classes alone leaves the photo unsized.
- **Avoid:** an invented layout, invented section names or a different navigation model in a mock, however polished. A mock tells the owner what will ship.

## 2026-12-14 · UI · A preview-only page imports Lucide directly, not through the icon-pack shim

- **What:** `groups-mock.html` (the clickable groups mock) rendered a blank page with `ReferenceError: Cannot access 'Bot' before initialization` in `ActivityDetails.tsx`.
- **Why:** `lucide-react` is aliased to `ui/icons/lucideShim.tsx`, which reads the app's icon-pack state; that import graph reaches `ActivityDetails.tsx`, which imports `Bot` from the shim again. Through `main.tsx` the app's entry order settles the cycle; a page that starts from its own entry and imports a few app modules meets the half-initialised shim. `BlobCanvas` pulls in the same graph.
- **Fix:** the mock imports icons from `lucide-react-original` (the alias the shim itself uses) and draws faces from `blob/photos` (`PROFILE_PHOTOS`) with a plain `<img>`.
- **Avoid:** a new preview-only page (`*.html` at `apps/desktop`, listed in `demoRegistry.ts` by URL) imports leaf modules only; if it needs an app component, open the real app with `?scene=` instead, or check the page renders before building on it (`document.getElementById('root').innerHTML.length`).

## 2026-12-14 · UI · Status notes fold; a conversation reads as prompts and replies

- **What:** the owner found retries, reconnects, empty-turn notes and error cards between a prompt and its reply cluttered the chat: "the thing that the end user cares about the most is the prompt sent and the final response".
- **Rule (owner, 14 December 2026):** one status note alone stays. Two or more in a row fold into one thin divider ("1 error, recovered · 3 status updates · Show"). An error the agent recovered from (a reply came after it) folds even alone, and once opened it offers no Retry or Ask the CEO. The newest stop, the latest usage limit and a retry still waiting in the queue (its Cancel) stay in view while the owner may act on them. A context reset never folds: it is already a divider, and lost context is news. Rows are keyed `message:<id>`, so a kept message id needs that prefix.
- **How:** `ui/noticeGroups.ts` (`noticeRuns`, `describeRun`) decides from the conversation rows; App.tsx renders `NoticeRunDivider` (TeamMessages.tsx, `.notice-run` in team.css) at the run's first row. A notice also breaks the reply grouping, so the reply after it shows the bot's name.
- **Avoid:** a new status notice kind from the daemon belongs in `STATUS_NOTICE_KINDS` (or `STATUS_USER_KINDS` for a message Retinue sends for the owner); a notice that is content (a delegation, a hire, a pull request, a picture) belongs in `CONTENT_NOTICE_KINDS` and never folds. Scenes `notice-run` and `notice-run-open-error`.

## 2026-12-14 · UI · The preview pretends to be the desktop app, so a browser-only path never runs there

- **What:** the HTML conversation export downloads the file when there is no save dialog (Retinue Web), but in the preview clicking "Export as a web page…" did nothing visible, and no download was caught.
- **Root cause:** `vite.preview.config.ts` aliases `../tauri` to `preview/fixtureBridge.ts`, whose `inDesktop` is `true` and whose save functions are no-ops. Code behind `!inDesktop` (Retinue Web's branch) is unreachable in the preview, and a fixture that silently returns hides whether the desktop path did anything.
- **Fix:** the fixture's `writeMarkdownExport` now keeps the last export on `window.__retinueLastExport`, so the output can be opened and checked; the browser branch is covered by reading the code and by Retinue Web.
- **Avoid:** before writing a "browser" branch, remember the preview is the desktop path. Make a fixture that stands in for a side effect record what it received, so a demo and a check can see it. A shared export (Markdown or HTML) never carries commands, output, paths or diffs: `conversationMarkdown.test.ts` and `conversationHtml.test.ts` hold that line.

## 2026-12-14 · UI · An infinite animation must move only opacity or transform, on an HTML element

- **What:** the owner reported animations at "5 FPS" on collapse and expand. Retinue's idle window used about 0.4 of a core in the renderer and 0.6 in the GPU process. A Chrome trace of the preview (agent-browser `profiler_start`/`profiler_stop`, summed per event name) showed two full-window layers repainted about 90 times a second: 4.2 s of Paint and 2.8 s of Layerize in 10 s.
- **Root cause:** (1) text shimmers that animate `background-position` under `background-clip: text` (`.pro-row-timer`, `.ps-shimmer`, the chat's working line, the companion, `dm-shim`) repaint the layer they sit in every frame; `pro-shimmer` alone cost 3.9 s of paint in 5.3 s. (2) Chromium never composites an animation on an SVG element, the outer `<svg>` included, so the spinning and ringing status icons and the presence-ring dots forced style, pre-paint and layerize every frame (2.1 s of Layerize in 2.5 s). (3) `dm-tl-bar` animated `height`.
- **Fix:** shimmers became an opacity breathe; the image sheen slides with `transform`; loader bars use `scaleY`; status icons animate an HTML wrapper (`.pro-status-glyph`), and the presence ring's dots and marks are HTML laid over the disc. `watchWindowHidden` (motionPrefs.ts) pauses every animation while the window is hidden. Idle paint went from 2.5 s per 5 s to 21 ms.
- **Avoid:** an infinite animation may change only `opacity` and `transform`, and its target must be an HTML element, never an SVG one. To check, profile 3 s of an idle window with `animation-play-state: paused` on everything except one animation name; Paint, Layerize and UpdateLayoutTree should stay near zero.
## 2026-12-13 · UI · A "port" of a component library must keep its geometry; and `data-dm` brings designme's resets
- **Symptom:** the owner asked "those loaders are not from the library I sent?". The Amicro thinking loaders showed square dots and Ring Sweep drew as a U.
- **Root cause:** the first port (11 December 2026) re-drew each loader at the 14px slot (2-3px dots, 1.5px bars), so dots rasterised square and the ring lost its arc. The span also carried `data-dm`, and `kits/designme/designme.css` gives every `[data-dm] *` square corners with `!important`.
- **Fix (branch `ui/polish-dec13`):** `kits/amicro/thinking-loaders/thinking-loaders.css` draws each loader at Amicro's own Tailwind sizes, gaps, keyframes and timings (read from `registry/ui/loading/*.tsx`), then scales the drawing as one piece with `--dm-tl-size` / `--dm-tl-n`. The `data-dm` marker is gone from `ThinkingLoader`.
- **Avoid:** before porting, fetch the upstream source and copy its numbers. Draw at native size and scale with a transform, never shrink the geometry. Compare with the library's own page in a screenshot. Only designme components carry `data-dm`.
- **Also:** Vite can inject an empty `<style>` when a CSS file is rewritten in one go (heredoc). If a stylesheet "doesn't apply", check `style[data-vite-dev-id]` length and touch the file.

## 2026-12-13 · UI · Usage meters are the split ring; in Haze the sidebar usage has its own grid row
- **Change:** `UsageRing.tsx` is an SVG ring with session on the top arc and weekly on the bottom (one window gives a full ring), the provider logo inside, `pathLength=100` and a dash offset of 100 minus the shown share. It is used in the sidebar foot (`SidebarUsage.tsx`) and on the Usage page's Plan limits (`ProviderLimits ring`). Tests read `.usage-ring-value` `strokeDashoffset`, not a bar width.
- **Layout:** Haze's sidebar grid (`themes/haze-zephium.css`) puts usage on row 3 across all columns, with settings, divider and Remote on row 4. Squeezed into one 131px column, the lines cut off. In other looks `.sidebar-usage-root:has(.foot-row.ring)` keeps 8px above the footer divider (the "Gemini weekly touches the divider" report).

## 2026-12-12 · UI · A demo of a remembered display choice must take its state from the URL

- **What:** `ui/usageDisplay.ts` remembers "% left / % used" in `localStorage`, shared by every window and preview tab. A demo that clicked the toggle would leak into the next scenario on the same origin, so a "left" route could open showing "used".
- **Fix:** `?usage-display=left|used` (`forcedDisplay`, development only through `import.meta.env.DEV`) seeds the store for that page load; an explicit click still wins and writes the remembered choice. The usage demo and inspector routes carry the flag, and `usageDisplay.test.ts` pins the parse.
- **Avoid:** for any demo of a remembered toggle, add a URL override that is read at module load instead of clicking the control; `localStorage` is shared by the inspector's hidden frames.

## 2026-12-12 · UI · `?preview-settings` wins over `open=settings:<Page>`

- **Symptom:** `?preview-settings&open=settings:Telemetry` opened the sheet on General, so the deep link looked broken.
- **Cause:** App's preview effect for `preview-settings` calls `setSettingsInitialPage('General')` after the `open` effect, so the hard-coded page wins.
- **Fix:** use `?open=settings:Telemetry` alone for a deep link; add `preview-settings` only when any page will do.
- **Avoid:** when choosing a demo URL, never combine the two flags.

## 2026-12-12 · UI · Two update controls became one pill, and the app update must not hide behind the agents

- **What the owner asked for:** one top-right pill showing the app update and every coding agent, with a count and one popover; the separate app-update badge and agent-update button were two controls.
- **Shape:** `UpdatePill` (`ui/CliUpdatesNotice.tsx`) merges them. `useUpdatePhase`, `UpdateBar` and `useCompactUpdateBadge` moved to `ui/updatePhase.tsx`; the old `UpdateBadge` component was deleted rather than left unused. The app phase (shell) and the daemon's `runtime.updates.*` rows are independent sources: the count is `agents + (app visible ? 1 : 0)`, and the status is `running > failed > blocked > updated/incomplete > available`.
- **Two traps:** (1) A dismissed agent list (`showList` false) must not hide an app update; the finished chip's early return excludes `appVisible`/`appOutcome`, and the dismiss X only appears when agent rows exist. (2) `allBlocked` must ignore blocked agents when the app itself is ready, or the pill stops animating and reads blocked while "Restart to update" is available.
- **The app tile pair:** the digital/light tile images must not set `display` in their component CSS. `.theme-on-dark`/`.theme-on-light` own it; a component `display: block` outranks `.theme-on-light { display: none }` and leaves both tiles stacked in the one grid cell (seen 12 December 2026). The regression test reads `cliUpdates.css`.
- **Demo fixture:** `?agent-updates` defaults to several, so every app-only route adds `agent-updates=none`; `?update=ready` now also sets `available` in `fixtureUpdatesState`, or `updatesInstall` throws `no_update` after the dialog's confirm.
- **Motion:** CSS only (`update-pill-tilt` on the first mark, once every 6 s), and the `prefers-reduced-motion` rule sets `animation: none`; verified in the preview by reading `getComputedStyle(mark).animationName` (`update-pill-tilt` vs `none`).
- **Tests:** `FIX37.updateBadge.mounted.test.tsx` now mounts `UpdatePill` for the app states (the file name keeps the FIX37 guarantees traceable); `CliUpdatesNotice.mounted.test.tsx` covers agents; both assert the count, heading, app+agent mix, dismiss rule and dialog.

## 2026-12-11 · UI · `border-shape` cuts a corner only if the badge is drawn *over* it and every point is recomputed

- **What:** the corner status card prototype (`ui/CornerStatusCard.tsx`, `ui/cornerStatus.css`, `corner-status.html`) after Haz's checkbox-card polygon. Four things had to be true before it looked right, and each cost one screenshot to find.
- **`border-radius` is ignored on a `border-shape` polygon** (Chrome/WebView2 158): a polygon with `border-radius: var(--corner)` renders square. The radius has to be in the shape: `polygon(round var(--corner), …)`, which rounds *every* vertex, the reflex notch included, and clamps a vertex's radius to its short adjacent segments (the notch keeps its curve).
- **Per-vertex radii do not exist yet**: `polygon(round 14px at 0 0, …)` fails `CSS.supports` (checked in Chrome 158) and the whole shape is dropped (renders square), so the notch cannot have a different radius from the card's corners.
- **Haz's five-point notch hides under a circular badge.** With `--r: calc(check/2 + gap)` and `--c: calc(r·tan15°)`, the mouth is `2c ≈ 0.54r` — narrower than the badge, so the card's edge passes under it and the cut is invisible at card size. The fix that shipped: pull the badge **out** until its centre is on the card's corner and cut a quarter circle of radius `--r` from that same corner (five points at 0°, 22.5°, 45°, 67.5°, 90°), so half the badge stands outside the card and the bite is unmistakable. Insetting the badge (`top: var(--cs-gap)`) is the base style, so a WebView without `border-shape` shows an ordinary corner badge.
- **A circle badge makes the cut invisible** because the two curves are concentric. A rounded-square tile (`border-radius: min(var(--corner), calc(var(--check) * .32))`) shows the gap on its straight sides and matches the "no circles for controls" rule.
- **How to verify:** `corner-status.html?state=all&style=haze|stone&theme=dark|light&corners=2|24&fallback`, screenshotted with system Chrome 158 (`--headless=new --force-device-scale-factor=2`), which is the same engine as WebView2 158. `&fallback` sets `data-cs-fallback`, and the preview stylesheet drops `border-shape`, so the `@supports` fallback is visible without an old browser.


## 2026-12-11 · UI · A literal backspace inside a regex made every command read as a generic tool

- **Symptom:** `doingNowKind` returned `tool` for a running `commandExecution` tool, so neither `WorkingMark` nor the new thinking loader ever saw `command`; the `read|view` regex beside it never matched either.
- **Cause:** `ui/doingNow.ts` held two U+0008 characters where `\b` was intended (`/(…)/` with a literal backspace just inside each slash), so the pattern required a backspace in the text. Evidence: reading the line's char codes (`[int]$_ -eq 8`) and a failing `doingNowKind` test with a real tool record.
- **Fix:** replaced the two characters with `\b`, and `doingNowLabel` now prefixes a shell call's own `detail.command` ("Running npm test"), which its docstring already promised. A test pins `composerPillFor` activity `command` from a `commandExecution` record.
- **Avoid:** when a regex never matches, print the source line's char codes; a control character can hide in plain sight. A scan of `apps/desktop/src` for `[char]8` should return nothing.

## 2026-12-11 · UI · Usage bars went stale, and the panel and reset card were layered under other surfaces

- **Symptom:** after `quota.refresh` or a reset-credit spend, the bars did not change; the sidebar usage panel opened behind the "coding agent updates" card; the reset dialog (portalled to `body`) opened behind the panel; the panel grew past the window.
- **Cause:** App's `quota.updated` handler only stopped the spinner and never merged the event or re-read `quota.list`. The panel's `z-index` was 40 while `.cli-updates-layer`/`.cli-updates-popover-layer` is 70. The reset backdrop used the shared `.sheet-backdrop` z 40, below the panel's new 80. The panel had no height cap.
- **Fix:** `App.tsx` merges the event's `quota` row by `provider + accountId`, or re-reads `quota.list` for a bare notification. `.usage-popover` is z 80 and capped (`max-height: min(72vh, 640px)`, rows scroll); `.usage-reset-backdrop` is z 90. `QuotaBar.tsx` fills the bar with the displayed measure (left/used) and draws the refill hatch at the right end; `usageDisplay.ts` remembers the choice.
- **The 12 December pill:** `main` replaced the update card with one top-right `UpdatePill`, so the card/panel overlap it fixed no longer exists. The panel's z 80 is kept as a general guard, and the reset backdrop at 90 still matters: it portals over the panel. The sidebar meters also take `accountId` and the `account.list` rows, so a named account shows its own bar rather than the provider's first.
- **Tests:** `QuotaBar.mounted.test.tsx`, `quotaModel.test.ts`, `App.analytics.mounted.test.tsx`, `demoCoverage.test.ts`.

## 2026-12-10 · UI · The Appearance font picker reads installed fonts only when opened

- **What:** `ui/FontPicker.tsx` is the one list behind Interface, Heading and Code fonts: a searchable listbox (`Search fonts…`), a check on the stored choice, `default` on the empty value, every normal name drawn in its own face, and installed families from `ui/systemFonts.ts` after `ui/fontList.ts` dedupes by family (bundled ids win). Symbol faces (Wingdings, Webdings, Marlett, Symbol(s), Segoe MDL2/Fluent, Noto/Apple Symbols, Material Icons, Font Awesome) show the name in `--font-ui` with an `ABC` sample in the face.
- **Permission:** `window.queryLocalFonts()` runs only on the first picker open, never on the Appearance mount; a missing API, a refusal or an empty answer falls back to the bundled list (`demo-fonts=installed|denied` in the preview). One module promise per window, so a second font row does not ask again. The real WebView2 prompt is not yet verified live.
- **Storage stays one string:** a bundled id or an installed family name, so nothing migrates. `retinue_storage::valid_font_setting` is the one rule for `appearance.font`, `monoFont` and `headingFont` in the daemon and storage (backups and remote `settings.set` agree); it admits only characters a font family uses, and `fonts.ts` `cssFontFamily` quotes the name and strips quotes, backslashes and controls, so a restored value can't break out of the style sheet.
- **Keyboard and rows:** combobox input with `aria-activedescendant`; arrows, Enter, Escape, type-to-search; closing returns focus to the trigger. Installed rows render 80 at a time with an `IntersectionObserver` sentinel and a "Show more fonts" fallback. Haze's generic `[role="listbox"]` shadow is removed by `[data-font-picker]`.
- **Demo:** `fonts-open`, `fonts-no-results`, `fonts-symbol`, `fonts-unavailable`; fixtures in `preview/fixtureFonts.ts`.

## 2026-12-10 · UI · designme reads `data-style` too: wrap every designme component in `dm-retinue` with data-style="studio"

- **Symptom:** the owner saw the question stepper under the Library theme with square corners on the card, the answer field and Continue.
- **Cause:** designme picks its own style from `data-style` on the page root (`soft`, `studio`, anything else = its square "sharp" style). Retinue's look sets the same attribute (`haze`, `stone`), so designme's rule `:root:not([data-style="soft"],[data-style="studio"]) :where([data-dm] …){border-radius:0}` squared every designme corner. The same rule set steps the spinners and changes colours. The banner had been patched alone with `!important`, which hid the real cause. In the preview, `getComputedStyle` gave 0px on `.dm-dpx` while `--dm-r-card` resolved to 16px. Listing the matching rules from `document.styleSheets` found it.
- **Fix:** each wrapper (`QuestionStepper`, `FlairBanner`) carries `dm-retinue` and `data-style="studio"`, which designme's own rules honour for an element and its subtree. `designmeScope.css` maps designme's radius tokens to `--corner` (cards `--corner × 1.6`, or `--ul-tile` under Library) and sets `corner-shape: round`. No vendored file was changed.
- **Avoid:** a new designme component goes inside a `dm-retinue` wrapper with `data-style="studio"` and imports `designmeScope.css`. When a vendored kit's tokens resolve but the property doesn't, list the matching rules before patching one element.

## 2026-12-10 · UI · Settings pages: one inset, units on the label's baseline, a state per demo

- **What:** lane N7 (Fifi) raised Keyboard, Memory and Dictation from about 6/10 to 9/10 in Haze, Stone and Library, light and dark, at 1000 and 1440 px.
- **Defects found:** group heads, rows and the dividers between rows used three different insets. Unassigned shortcuts and model sizes were drawn in faint text. A shortcut error showed below the list instead of on its row. Model sizes wrapped below their names. Turning Dictation off dimmed the whole catalogue. Loading showed the empty state. A theme's `.small` rule made Add note 8px shorter than the search field beside it.
- **Rule:** scope Settings spacing with `data-settings-page` and send the same inset through each look's rules. Give a divider its own inset. Put a unit on the label's baseline. Give a search field and its button one shared minimum height. Give loading, empty and error separate demo entries.

## 2026-12-10 · UI · The Library kit on Board, Kanban, Timeline, the employee editor and the Inspector

- **What:** lane N6 (Fifi) took these screens under `:root[data-kit="uilibrary"]` in `kits/uilibrary/kit.css` only, with no component changes.
- **Pattern:** a group is `--ul-surface-2`. A card inside it is `--ul-raised` with `--ul-shadow-1`. Inner gaps are 6px. Readable secondary text is at least `--ul-fg-2` (lowest measured ratio 5.58:1). Timeline queue bars are dashed and running bars a soft fill, with the fill toned down in dark mode.
- **How Haze and Stone were proven unchanged:** screenshots before and after with the fixture clock fixed and the static badge fallback on, because animated bot art makes two captures differ on their own. 20 pairs, zero changed pixels.
- **Avoid:** comparing screenshots taken on different animation frames and reading the difference as a regression.

## 2026-12-10 · UI · A designme component is drawn only where Retinue's data fits it; a body portal can't sit under a sheet

- **What:** designme.dev's Decision prompt (`QuestionStepper.tsx`) and Step loader (removed 29 December 2026) render only while an installed theme is on (`useThemePacks().active`), lazy-loaded, vendored in `ui/kits/designme/` with each copy and change noted in its `LICENSE.md`.
- **Rule:** hand a designme component only data it can draw truthfully, behind a pure gate with tests, and keep Retinue's own card for the rest. `stepperCanAsk` (every question single-select) and `planCursor` (a plan done in order, not a stopped turn with steps open) are the examples; the loader would draw a step done out of order as not done.
- **Retinue's own needs go in the vendored copy or beside it, never invented:** typed answers, option descriptions and a close button were added to `DecisionPrompt.tsx`; styles for them live in `ui/questionStepper.css`, so the vendored CSS stays as it came. Vendored CSS with pixel radii goes into `scripts/corner-baseline.json` (`node scripts/check-corners.mjs --update`, then check the diff is only the new file).
- **A reply handler that swallows its error must say so:** `answerQuestion` in `App.tsx` returns `false` on failure so the stepper can start again instead of sitting on "Sending".
- **Portals:** the app root is its own stacking context, so anything portaled to `<body>` (the coding-agent updates notice) floats over every sheet whatever its z-index. Hide it with `body:has(.sheet-backdrop) .x { visibility: hidden }`, not a lower z-index. Check with `document.elementFromPoint`, not the computed z-index.
- **Grep for `var(--[a-z-]*))`** when a corner looks square: `turnPlan.css` still had the stray parenthesis the 3 December entry describes.

## 2026-12-10 · UI · Icon packs swap lucide through an alias; charts need a scale; screenshots must wait for draw-in

- **Icon packs go through `lucide-react` itself.** Vite, the preview, Retinue Web and Vitest (root `vitest.config.ts` and the desktop config) all alias `lucide-react` to `ui/icons/lucideShim.tsx` (`ui/icons/viteAlias.ts`), which re-exports Lucide and wraps each used glyph in `packIcon`; the original is `lucide-react-original`. A new Lucide import means rerunning `ui/icons/generate.mjs`; a glyph a pack lacks falls back to Lucide. Check default-pack parity against direct Lucide in the same fixture with animations paused, then check an unmapped glyph with another pack on. Pack ids are allowlisted in storage (`appearance.iconPack`, `appearance.iconPackNav`, the latter may be empty to inherit) and in the backup allowlist.
- **A bar chart needs a value scale, not one peak number** (owner, 10 December 2026). `chartScale` rounds the top to 1, 2, 2.5 or 5 times a power of ten; gridlines and bars share `chartY`. Labels sit in a gutter column so the dates line up under the bars only.
- **Nothing may touch a divider.** A raised (selected) card inside a track needs padding on every side of the track, the bottom included.
- **Chips are as wide as their text.** A fixed-width grid of chips truncates titles with room to spare; use a wrapping flex row.
- **Audit screenshots must wait for the banner's draw-in** (about 4 s): a shot at 1.4 s shows half-drawn lines that look like a broken drawing.
- **`npm install` in a worktree whose `node_modules` is a junction replaces the junction with a real folder.** The main checkout's folder is not touched; remove the worktree's folder normally when the worktree goes.

## 2026-12-10 · UI · Theme kits: specificity, designme's forced radius, and auditing every page

- **A kit rule lost to a look's own rule.** Stone light's `.team-row.selected` beat `:root[data-kit="uilibrary"] .bot-row.selected`. Fix: write kit selectors at least as specific as the look's (`:is(.bot-row.selected, .bot-row.team-row.selected, …)`). Check a kit rule in Stone and Haze, light and dark, before calling it done.
- **designme's CSS squares every corner** (`border-radius: 0 !important` unless `data-style` is soft or studio) and draws a hairline frame. A vendored designme part inside Retinue needs `border-radius: var(--dm-r-card) !important` and its own tone variables (`--dm-bnx-m/-c/-f/-bg`) set in `flairBanner.css`.
- **Page banners** (`FlairBanner`, only while an installed theme is on) have no close button: they are part of the page (owner, 10 December 2026). The drawing comes from `flairArt.tsx` (`drawScene` of boxes, floors, lines and dotted routes, scaled to fill 240 by 160; the designme CSS animates `dm-ln`, `dm-gd`, `dm-pl`, `dm-z`). Settings banners live in `pageBanners.tsx` and carry the page intro, which `flairBanner.css` hides under them.
- **Field labels with icons**: use `FieldLabel` (icon picked from the label's words). Tooltip text from `HelpTip` renders in a portal on `document.body`, so a test reads `document.body.textContent`, not the view's.
- **The preview's `web.*` cases** sat in the vault and channel handler that only `vault.*`/`channel.*` reached, so `web.status` answered `{}`. When a fixture case seems ignored, check which prefix routes to its function (`fixtureBridge.ts` around line 1200).
- **Auditing every page**: a Playwright script at 1920 by 1080 that clicks each settings nav entry, scrolls `.settings-content` (not the nav) and flags text whose rects overflow or wrap (count text-node rects, not `line-height: normal`) catches clipping and wrapping a look at screenshots misses. Ellipsis on one-line previews and `.sr-only` text are expected findings.
- **Never run `cargo fmt --all`** in this repository to tidy a diff: the tree is not rustfmt-clean and it rewrote 221 files.

## 2026-12-10 · UI · "Connected" is the socket's word, and a long replay must yield

- **What:** three window-side reliability rules, from the audit in `docs/research/reliability-2026-12/`:
  - `ui/App.tsx` keeps `socketLive` (set only by `listenForDaemonConnection`) and `settleConnection(ok)`. `refresh()`/`connect()` call it; a successful RPC never sets `connected` while the shell says the socket is dead. `null` (nothing heard yet, e.g. after Ctrl+R) still counts as connected, because the shell emits `true` only on a new connection.
  - `ui/replay.ts` reads `events.replay` a page at a time (`readReplay`, 1,000/page, 50-page cap → fresh snapshot) and applies it in 200-event chunks with a paint between (`applyReplay`). Events that arrive mid-apply are drained after `hydrating.current = false`.
  - `ui/turnQuiet.ts` + `ui/turnStop.ts`: a live turn with no event for `QUIET_AFTER_MS` (3 min) shows a line in `ComposerStatus`; it is suppressed while a tool step is open (the daemon widens its own window the same way, `RUNNING_TOOL_FACTOR`); every Stop button goes through `stopTurn`.
- **Why:** an HTTP success does not prove the event stream is alive (a half-open socket after sleep/resume stays open and silent); one 1,000-event state update is one long task; and a stalled turn looked exactly like a busy one.
- **Do not regress:** `applyReplay` must keep awaiting a frame between chunks (a test asserts the publish and yield counts); `quietFor` must keep the tool-running guard, or every long test run is reported as a stalled turn.
- **Tests:** `ui/replay.test.ts`, `ui/turnQuiet.test.ts`, `ui/turnStop.test.ts`, `ui/App.lifecycle.mounted.test.tsx` (socket drop survives a successful RPC; 1,001 events read `20 → 1020`), `ui/PromptQueue.mounted.test.tsx` (the quiet line), `remote/remoteTransport.test.ts` (the real gap frame, `sequence: 0`).
- **Demo:** `turn-quiet` (`&demo-live=stoppable&demo-quiet-turn`, which shortens the window to 3 s) and `workflow-session.cancel-timeout` (a refused Stop shows the daemon's sentence).
- **Gotcha:** never run `npx vitest` twice at once in this workspace, and never edit `App.tsx` while a full run is in progress: the transform picks up a half-written file and mounted tests fail with "missing composer" or 5 s timeouts that do not reproduce alone.

## 2026-12-10 · UI · A lazy screen breaks a mounted test that reads the DOM straight after settle

- **Symptom:** after `App` moved `TeamPage`, `BlobPage`, `Companion`, `FirstRunOnboarding` and the media viewer behind `React.lazy`, mounted tests failed with `missing button Open companion home`, an attribute read as `null`, or a blank `.blob-page` right after `await view.settle()`.
- **Cause:** the shared `settle()` helper flushes microtasks and advances fake timers, but Vite's dynamic `import()` resolves on its own tick and React then needs one render for the lazy component; the 20 microtasks can miss it. The test sees the Suspense fallback, not a broken component.
- **Fix:** preload the chunk in the test file: `beforeAll(async () => { await import('./Companion') }, 60000)` (or the page the test opens). `React.lazy` caches the resolved module, so every later mount renders it synchronously. The 60 s hook timeout covers a cold transform of the companion's import graph; the default 10 s is not enough under parallel load.
- **Avoid:** do not invent a different assertion if the test queries by class or attribute; one preload line keeps the assertion exact. Files updated this way: `App.agent`, `App.analytics`, `App.companion`, `App.hazeCompanion`, `App.lifecycle`, `FIX20.companion`, `FIX21.companion`.

## 2026-12-10 · UI · Effects on a late-mounting element must key on the element, not only on the data

- **Symptom:** the first conversation shown after launch opened at its top (`scrollTop 0` of 366 in the preview at 1280x800), so a pending approval card at the bottom was out of sight; switching conversations pinned correctly.
- **Cause:** the pin `useLayoutEffect` and the pinning `ResizeObserver` in `App.tsx` depended only on the session and its messages. On first load they ran while the launch screen was up and `.message-list` was not mounted (`messageListRef.current` null) and returned early; when the list mounted, none of their dependencies had changed, so they never ran again.
- **Fix:** a callback ref (`attachMessageList`) keeps `messageListRef` and also stores the node in state (`messageListNode`), which the pin, the resize pin and the scroll-outline measure now list as a dependency.
- **Avoid:** an effect that reads a ref to an element that can mount later than the data must depend on that element (a callback ref plus state), or it silently skips its one run.

## 2026-12-10 · UI · A coach hint shows only while its anchor can be seen

- **Symptom:** the "Employees can work together" hint hung clipped at the window's top edge once its anchor row had scrolled out of the conversation.
- **Cause:** `usePresence` in `tour/ContextualHints.tsx` checked that the anchor existed, not that it was visible.
- **Fix:** `anchorOnScreen` requires the anchor inside the window and, for a conversation row, inside `.message-list`'s visible area. Test: `ContextualHints.mounted.test.tsx`.

## 2026-12-10 · UI · Every WebGL canvas handles a lost context

- **Symptom:** a light square with a broken-image icon on the launch screen.
- **Cause:** Chromium draws that placeholder for a WebGL canvas whose context was lost and not handled. `MetallicPaint` hid its canvas on `webglcontextlost`; `GradientASCII` (the launch background) did not.
- **Fix:** `GradientASCII` now prevents the default, stops its loop and hides the canvas on `webglcontextlost`. Verify by calling `WEBGL_lose_context.loseContext()` on the canvas in `/launch-preview.html?fixture=in-progress`. Any new WebGL canvas needs the same handler.

## 2026-12-04 · UI · A steer overwrote the brief it followed

- **Symptom:** Ada's lane conversation opened on her reply; the Director's brief (message 1) was missing and there was nothing to scroll up to. The database had both rows.
- **Cause:** `applyEvent` matched an incoming `message.completed` to an existing row by turn and role when its id was new, for every role but assistant. A steer is saved into the running turn, so it matched the brief (same turn, role `user`) and replaced it in the window until a reload.
- **Fix:** with a row id, a user row replaces only a row that has no real id yet (`stream:` or `pending-`); the test is in `types.test.ts`. Any future "same turn and role" fallback must check that the row it overwrites is a placeholder.

## 2026-12-03 · UI · A stray parenthesis silently dropped a border radius

- **Symptom:** the "Back to the latest message" button had square corners, and sat on top of composer popovers such as Lanes.
- **Root cause:** `shell.css` had `border-radius: var(--corner));`. The extra `)` makes the whole declaration invalid, so the browser drops it with no warning. Separately the button had `z-index: 3` in the composer area, above popovers with no z-index of their own.
- **Fix:** the radius typo; `z-index: 1`; and the button hides while a composer control is expanded or a dialog, menu or listbox is open (`:has()` rule next to `.jump-latest`).
- **Avoid it:** when a style "does not apply", check the declaration in devtools for a struck-through invalid value before chasing specificity; grep `))s*;` in CSS.

## 2026-12-03 · UI · Heavy mounted tests cascade-fail while lanes compile

- **Symptom:** `App.agent.mounted.test.tsx` failed 74 of 84 tests, each after the first with a 5–6 s timeout.
- **Root cause:** machine load from three Ada lanes running `cargo` builds; clean `main` in a temporary worktree failed the same way, so it was not a regression.
- **Avoid it:** before treating a cascade as a regression, run the file alone, then on a clean `main` worktree (junction `node_modules`, remove the junction as a link afterwards). Re-run the heavy files after the lanes finish.

## 2026-11-30 · UI · A richer notice chip must fall back to the plain notice

- **What:** a hire approval's notice (`role: 'notice'`, `meta.kind: 'proposal'`, `meta.proposalKind: 'hire'`) renders `HireNoticeChip` (`ui/ProposalNoticeChip.tsx`): one face per `meta.agentIds` (drawn like `MiniBlob`), the names, "Hired", and `meta.projectName` as "into X". It is a non-interactive `<span className="team-chip hire">`; there is no click target yet.
- **Why it can land before the daemon:** `proposals.rs::post_note` already sends `kind` and `proposalKind`; `agentIds`, `names` and `projectName` arrive in a separate daemon lane. With no `agentIds` the component renders exactly the old `<div className="team-chip-row"><span className="team-notice">…</span></div>`, so the notice is unchanged until the fields exist.
- **Lookup:** resolve ids against the whole `agents` snapshot, not a visible/hidden-filtered list, because a hired employee may be hidden.
- **Test:** `ui/ProposalNoticeChip.mounted.test.tsx` mocks `BlobCanvas` and pins both paths (with and without `agentIds`).
- **Avoid:** making the chip a `<button>` with an action; `CreatedBotChip` opens the bot, but a hire notice has no safe target.

## 2026-11-30 · Composer · Draft chips read the text, they never change it

- **What:** the composer shows the `@Employee` and `#Project` tokens in its draft as chips above the box, the way sent messages do. `ComposerTags` in `ui/App.tsx` (rendered next to `AttachmentTray`) splits the live `composer` text with `splitMentions` then `splitProjectTags`, and draws `MiniBlob` (now exported from `ui/TeamMessages.tsx`) and `ProjectIcon` (its `Folder` placeholder when the project has no icon or favicon). Styles are `.composer-tags`/`.composer-tag` in `ui/composer.css`.
- **Why it stays display-only:** the chips are derived from the `composer` state on every render, so they appear and disappear with their tokens and cannot alter what is sent, the pickers (`mentionQuery`/`hashQuery`) or keystroke handling. Never make a chip an editor: no mutation, no extra state.
- **Test:** `ui/ComposerTags.mounted.test.tsx` mounts `App`, types into `.composer-box textarea`, and asserts the agent chip (a `canvas.blob-canvas`), a project's emoji icon, another project's `Folder` placeholder, that deleting one token removes only its chip, and that a plain draft shows none.
- **Gotcha:** a lane worktree may have no `node_modules` at all (not even the junction the 2026-10-26 entry describes). `npx vitest` then fails with `Cannot find package 'vite'`. `cmd /c mklink /J "<lane>\node_modules" "<main checkout>\node_modules"` fixes it; never recurse through the junction when cleaning up.

## 2026-11-30 · UI · A tooltip trigger wrapped around a truncated cell must not be a flex box

- **What:** a cut `td` cell (`RichTable.tsx` `RichCell`; `.rich-cell` caps at 34ch with an ellipsis) now shows its whole value in `Tip` on hover or keyboard focus. Truncation is measured on the element (`scrollWidth > clientWidth`), never guessed from the text's length, and re-checked through one shared `ResizeObserver` plus one window `resize` listener (`watchWidth`), so a 1,000-row table adds no per-cell listeners. A cell that fits renders no Tip and takes no tab stop; a cut one is `tabIndex={0}` with `.rich-cell[tabindex]:focus-visible` for the ring.
- **Why the wrapper matters:** `.tip` is `display: inline-flex` (`composer.css:246`). A flex item will not shrink below its text's min-content, so wrapping `.rich-cell` in Tip made a narrow column spill past its `td`. Fix: `.tip.rich-cell-tip { display: block }` in `richBlocks.css`. Checked in headless Edge with the real stylesheets: `clientWidth`/`scrollWidth` read 238/443 with and without the wrapper, and neither spills.
- **Wider bubble:** `Tip` gained `bubbleClassName` (the prop `HelpTip` already had). `.tip-wide` in `tooltipPortal.css` is `max-width: min(420px, calc(100vw - 16px))`, `white-space: pre-wrap`, `overflow-wrap: anywhere`; every other Tip keeps 260 px.
- **Tests:** happy-dom has no layout. Stub `scrollWidth` on `Element.prototype` but `clientWidth` on `HTMLElement.prototype` (`vi.spyOn(Element.prototype, 'clientWidth')` throws "clientWidth does not exist"). happy-dom's `ResizeObserver` never fires, so the resize test dispatches a window `resize` event. Test: `ui/RichTable.tooltip.mounted.test.tsx`.

## 2026-11-30 · Roster · An employee working on a delegated task read as Sleeping

- **Symptom:** an employee (Ada) with five assigned tasks showed as Sleeping in the roster, project tree and companion while it worked; its main conversation was idle.
- **Cause:** the roster row (`TeamSidebar.tsx` `renderRow`) and `ProjectsSidebar.tsx` per-bot flags read only `mainSessionFor`, which excludes side conversations. A delegated task runs in a side conversation (`link.kind === 'side'`, `agentId` is the target bot), so `deriveCompanionStatus` saw an idle main session and fell to `sleeping` after `SLEEP_AFTER_MS` (10 minutes).
- **Fix:** `teamSelectors.ts` gained `presenceSessionFor` (newest non-archived session of any kind for the employee, by `updatedAt`), `busySessionFor`, `agentIsBusy` and `agentWaitingForPermission`. `TeamSidebar` derives the row's status from `busySessionFor ?? presenceSessionFor`, takes `waiting`/`working` from the whole set, and runs the timer on the busy session; `mainSessionFor` still supplies the preview, unread dot, approvals and conversation list. `ProjectsSidebar` reads `agentIsBusy(sessions, agent.id)` and any approval/waiting session, because `projectBlocks` drops side sessions from `list`. `Companion.tsx` derives its status from the employee's presence session when the conversation it shows is not itself a side one.
- **Avoid:** any new "is this employee working?" read must use `agentIsBusy`/`busySessionFor`, never `mainSessionFor`. A quieter trap: a surface fed by `projectBlocks` has no side sessions, so its per-bot flags need the full `sessions` prop.
- **Tests:** `teamSelectors.test.ts` "counts every conversation for presence, not only the main one"; `TeamSidebar.presence.mounted.test.tsx` (Working with a live timer, Needs you, Sleeping from an old main only, main preview kept while a newer finished session keeps the blob awake); `ProjectsSidebar.mounted.test.tsx` "shows Working for an employee working in a side conversation it does not list".
- **Still stale:** the companion's sound cue (`App.tsx` `companionStatus.mood`) and its `activityLabel` prop still come from the selected session; the blob and status line are fixed, the cue is not.

## 2026-11-30 · UI · A group action on a proposal card must be kind-filtered, and the siblings come from one helper

- **What it is:** `ui/proposalGroups.ts` finds the other waiting cards of a group by `payload.groupId`: `proposalSiblings` (any kind) feeds `App.tsx`'s `<ProposalCard siblings=…>`, and `hireSiblings` keeps the old `propose_hires` reading for existing callers. The card itself picks the action by kind: "Hire all N" loops `proposal.decide` per hire and refreshes members; "Approve all N" (`task` cards that are not `action: open`/`issue`) makes one `proposal.decideAll { groupId }` call.
- **Why the filter matters:** once task groups exist, a same-group list can hold both kinds if a name ever collides. `ProposalCard` filters `siblings` by `proposal.kind` before counting, or "Hire all" would try to post a task card and the count would overstate the batch. `proposalSiblings` also requires the same `sessionId`, because a named task group can repeat in another CEO conversation.
- **Test shape:** `ProposalCard.mounted.test.tsx` mounts with a `siblings` prop (`mountWithSiblings`) and asserts two task cards show `Approve all 2` and that one `proposal.decideAll` call is made. The mounted test mocks `../tauri`'s `rpc`, so reset it in `beforeEach` and set `mockResolvedValue` before the click.
- **Setup gotcha:** this worktree may have no `node_modules`; `npm ci` at the repo root installs from the lockfile (no dependency change) instead of borrowing another lane's folder.

## 2026-11-29 · UI · A row label that never shrinks pushes its own controls out of view

- **Symptom:** at the minimum window width (1000 px) the "Messaged" assignment head ran 87 px past the chat pane and its open/close arrow disappeared (`?busy&settled&scene=team`).
- **Cause:** `.delegation-summary` had `flex: 0 0 auto`, so the bucket summary kept its full width and the row's later children were clipped by the pane.
- **Fix:** `flex: 0 1 auto; min-width: 0` plus a one-line ellipsis (`delegationGroup.css`). Any text in a one-line flex row needs `min-width: 0` and a truncation; the icons after it keep `flex: none`.
- **Check:** at 1000 px, `el.scrollWidth > el.clientWidth` on the text and the last icon's `right` inside the row.

## 2026-11-25: every tooltip and menu sat 32px low in the preview
- **Symptom:** in the browser preview, provider-logo tooltips and sidebar menus opened 32px below their anchor; fine in the installed app.
- **Cause:** `preview/productionFrame.css` transformed `<body>` (`translateY(32px)`) to draw the title bar. A transformed body is the containing block for `position: fixed`, and portals on `<body>` are placed with `getBoundingClientRect` (tab coordinates), so they were shifted by the caption height.
- **Fix:** the body is offset with `margin-top` and only `#root` is transformed (`translateZ(0)`), so the app's own fixed layers still fill the client area while body portals land exactly. Don't transform `<body>` in the preview again.
- **Also:** headless Edge screenshots (Playwright, `channel: 'msedge'`; Chrome isn't installed on this machine) crash or time out while a full `vitest run` is going. Run them one after the other.

## 2026-11-21 · Composer queue · Resume appeared to do nothing

- Queue mutations in `ui/App.tsx` used a shared RPC wrapper with a global error and an empty catch. The composer showed no error or pending state. Keep queue feedback scoped to the conversation, clear it at the next queue mutation, and render it on the composer status line.
- `queue.rs::resume` clears the pause before attempting a drain and returns `paused: false` even if the drain re-pauses. Read `session.queue.list` after the mutation, and use visible turn, limit and item state to explain waits. A specific reason for an otherwise unexplained wait requires the daemon to return a drain outcome.

## 2026-11-21 · Failed turns in the desktop transcript

- `read_conversation` synthesizes an error message from a failed turn in `external::conversation_items`. The desktop snapshot carries the turn's `failureClass`, `failureMessage` and `detail` separately. The live reducer used to update only existing turns, so startup failures without a turn row left the sidebar in an error state and no card in the chat. Upsert terminal events, render terminal turn records even when there are no replies or tools, and treat stored error-role messages as the same kind of card. Exercise both delivery paths in mounted tests.
- The silence watchdog records `stalled_turn` in the daemon's adapter-event loop and calls `finish_turn_failed`. It writes a timeout outcome and emits `turn.error`. On reload the snapshot carries the timeout explanation and any saved diagnostic detail. A cancellation similarly comes from the recorded outcome, while the session itself can be idle.

## 2026-11-17 · UI · A failed conversation hid behind a newer one

- **Symptom:** an Ada lane stopped with an error, but Ada's row showed no error and the bell stayed empty.
- **Cause:** the employee row reads only `mainSessionFor` (the newest conversation), and a newer Ada lane had finished; the bell (`NeedsYou.tsx`) listed only approvals, questions and proposals. The Windows notification on failure is skipped while the window is in front (`mainAttention`).
- **Fix:** `unseenFailures` (`teamSelectors.ts`) finds every failed, unopened, unarchived conversation of an employee; the row shows a red dot and "A conversation stopped with an error". `needsYouItems` takes `unread` and lists each one as a `failure` row that opens the conversation; opening it marks it seen and clears both. Preview: `?preset=failure`. Tests: `failureAttention.test.ts`.

## 2026-11-16 · UI · A dialog opened from Settings must not be a body portal

- **Symptom:** the vault editor opened from Settings was invisible: it was in the DOM but behind the sheet.
- **Cause:** `.sheet-backdrop` is `z-index: 40` and `.settings-backdrop` is 45 (`settings.css:4`); a `createPortal(..., document.body)` dialog sits below Settings. `ConfirmDialog` works there because it renders inline inside the sheet.
- **Fix:** render dialogs opened from a Settings page inline, like `ConfirmDialog`. A card that can arrive at any time with a deadline (`VaultUseRequests`) is a portal with its own layer above tour hints (`.coach` is 130), so `vault-use-backdrop` is 140.

## 2026-11-15 · UI · WebGL canvases turned into sad-face squares after live reloads

- **Symptom:** in the dev app the launch logo and the top-left logo became white squares with a sad face.
- **Cause:** `reactbits/MetallicPaint.tsx` deleted its shaders and buffers on unmount but never released the WebGL context. Every hover (the top-left paint mounted on hover) and every live reload leaked one; past Chromium's limit of about 16 it kills the oldest, which draws the sad face. Making the paint always on reached the limit sooner.
- **Second, bigger cause:** `canPaintMetal()` (`ui/MetallicMark.tsx`) probed with `document.createElement('canvas').getContext('webgl2')` on every call and kept the context, and `LaunchIntro` calls it on every render; after enough of them Chromium refused WebGL in that window, so the background vanished too. A reload did not help; restarting the app did.
- **Fix:** the probe runs once per window and releases its context; dispose calls `gl.getExtension('WEBGL_lose_context')?.loseContext()`, and a lost canvas hides itself so the PNG beneath shows. The ported Lanyard calls `renderer.forceContextLoss()`. Any WebGL probe must release what it creates.
- **To avoid:** every WebGL component releases its context on unmount, and shows a still fallback when the context is lost.

## 2026-11-15 · UI · Lazy Lucide icons need their own import path

- `import('lucide-react').then((m) => m.icons)` would pull all 1,500 icons into the main bundle, because the package is imported statically everywhere. `ui/replyIcons.tsx` imports `lucide-react/dist/esm/icons/index.js` (typed in `src/lucide-icons.d.ts`), which Vite splits into its own chunk. In Vitest that path transforms 1,544 modules (about 17 s), so mock it in tests (`SafeMarkdown.mounted.test.tsx`). A Vitest module mock throws on a missing export, so the lookup catches and treats it as unknown.

## 2026-11-14: conversations moved in the sidebar when only opened

- **Symptom:** clicking or cycling through conversations moved them up or down the sidebar with no message sent.
- **Cause:** every list ordering used `session.updatedAt` (`teamSelectors.ts` `mainSessionFor`, `sideSessionsFor`, `updatedAtOf`; `sidebarOrder.ts` `latest` and `hasSettled`). The daemon writes `updated_at` on state changes, renames, model locks, error-to-completed recovery and app restarts (`state='closed'`), so opening a conversation could reorder it. `list_conversations` showed several closed conversations with the same `updatedAt` minute after a restart.
- **Fix:** one helper, `activityAt(session)` = `lastMessageAt ?? createdAt ?? updatedAt`, used by every ordering. `lastMessageAt` comes from the newest user or assistant message.
- **Avoid:** never sort a list the owner reads by `updatedAt`.

## 2026-11-14: a dialog inside the message list can't blur the window

- The old image viewer was a `position: fixed` element inside the conversation, so the side panels stacked above its backdrop. A full-window overlay must be a portal on `document.body` (`ImageLightbox`). Tests then query `document`, not the mounted host.

## 2026-11-14: React Bits

- Components come from `DavidHDev/react-bits` `src/ts-default/<Category>/<Name>/` (`gh api repos/DavidHDev/react-bits/contents/... -H "Accept: application/vnd.github.raw"`). Licence: MIT + Commons Clause (use inside the app is allowed; never ship them as a component pack). Several need `motion` and Hugeicons, which Retinue doesn't install: rewrite those in CSS (`EffortTrack`, `TurnPlan`). Copied ones live in `apps/desktop/src/ui/reactbits/` with a header and a line in `docs/legal/third-party-notices.md`.
- `MetallicPaint`'s `scale` is the pattern scale; a large value (2.2) made the logo invisible. Use the defaults. `GradientASCII` needs light colours to show on a dark page.

## 2026-11-11 · Work log · A turn that ended kept saying "Working"

Symptom: a finished turn's work-log line read "Working · Ran 153 commands" for ever. Cause: `groupConversationActivity` (`ui/conversation.ts`) took any step whose last report was "running" at its word, and a turn that ends while its sub-agents are still open leaves such steps behind. Fix: the function takes what is live (false, true, or the running turn's id); a step in a turn that is not running is shown as "Did not finish". While a turn runs, only the newest group or the one with its turn id can be working.

## 2026-11-11 · Composer · The queue could vanish on first load: the first snapshot overwrote it

Symptom: in the preview, `?scene=queue` sometimes showed no queued messages until one was added. Cause: `loadQueue` (`ui/App.tsx`) had already stored the queue when the first-load path ran `setSnapshot(initial)` again (React StrictMode remounts in dev; any second initial load does it), and a fresh snapshot carries no queues. Nothing reloaded it, because the conversation and connection had not changed. Fix: that write goes through `carryQueues(initial, current)`, like every other snapshot refresh. Rule: never write a whole snapshot without `carryQueues`.

Also learned: "Send now" from a queue row is two existing calls in the window, `session.steer` then `session.queue.delete`, in that order so a failure leaves the message in the queue. A plain refusal (`unsupported`, `conflict`) falls back to `session.queue.send_now`. This is a stopgap until the daemon does it in one step. `session.limit.resume` and `session.limit.snooze` exist only in the preview bridge. Editing a queued message in the box writes through the draft store, so a `beforeunload` handler restores the earlier draft before the store flushes on `pagehide`. A daemon error code is the prefix of the message (`conflict: ...`), which is what a test must throw.

## 2026-11-09 · Employees · Every preset employee wears its own profile photo

Profile photos are `apps/desktop/src/blob/photos/photo-NN.webp`, 256px crops of the owner's renders in `assets/profile` (the oldest file is `photo-01`; crop a 78% square at 11% from the left and 3.7% from the top, WebP quality 82). The renders are numbered by file modification time, so new ones get the next numbers; on 10 November 2026, photos 55–80 were added this way. `PROFILE_PHOTOS` picks up every file in the folder with no code change, and `valid_photo` accepts any two- or three-digit `photo-NN`. `assets/profile` (the source renders, about 140 MB) is not in git, so only this machine can recrop them; a clone has the crops and needs nothing else. Each preset in `apps/desktop/src/team/presets.json` names its `photo`. The daemon puts it in the hired employee's look (`presets.rs` `look()`) and on CEO hire proposals, and `valid_look` accepts `photo` as `photo-NN` or a base64 PNG, JPEG or WebP data URL of at most 160,000 characters (`valid_photo`). The window shows presets with `BlobCanvas` and `presetLook()`, not `HazeMark`. **To avoid:** adding a look field in the window only; the daemon drops any look key `valid_look` does not list.

## 2026-11-08 · Looks · `valid_look` refuses a `style` key, so a preset cannot carry `{"style":"haze"}`

Haze is a *look theme*, chosen in the UI; the stored `agents.look` is `{shape, seed, traits, bot, art, paint, icon}` and `valid_look` rejects any other key. A Haze portrait is therefore `{"shape":"circle","icon":"char-..."}`. The same shape is what `normalizeLook`/`agentLook` in `apps/desktop/src/blob/look/index.ts` read back. **To avoid:** before writing a look from the daemon, check it against `valid_look`, not against the UI's `BlobLook` type.

## 2026-11-01 · Composer · `#` names a project now, not a side conversation

Owner decision: a bot works in many projects, so what a request needs to say is *where*, and `#` is the natural token. `#` in the composer now opens `ProjectPicker` (`teamSelectors.projectMatches`: exact name, then prefix, then substring, then tag). A new conversation's `projectId` is read back from the sent words (`projectNamedInText`), never kept beside them: a separate ref let the words and the folder disagree (a deleted `#Board` still opened in Board; a reopened draft showed `#Board` and opened elsewhere). Naming a bot with `@` appends `#` and opens the project step at once; that `#` is the app's, so a word no project fits, a space, Escape or sending takes it back out (`leaveProjectStep`), or "Ask @Codex fix it" goes out as "Ask @Codex #fix it". A `#` the owner typed is never removed, and `# ` with a space opens no picker. Tests that only pick from the list miss all of this: test carrying on typing too. Side conversations are still referenceable from a message's own menu (`MessageMenu` → `conversationRefs`), and `splitReferences` still renders stored ones.

The daemon resolves the same three ways in one place, `team::project_named`: id, exact name, unique tag, ignoring a leading `#`. An ambiguous tag or name is an error **naming the candidates**, so the Manager asks with real options instead of guessing; `message_blob`/`start_conversation`/`assign_task`/`propose_bot` all go through it. The Manager's instruction (team.rs) now says to read `#Name` from the message and to `ask_user` with the projects when none is named, and every bot is told that `#Name` is a project to pass on `message_blob` (an existing conversation stays in its folder). The approval card's `projectForDraft` resolves tags the same way, or a bot proposal shows the raw tag. The per-turn `<retinue_manager>` workspace block lists each project's tags.

The daemon no longer reads `Agent.defaultProject` (a path) to decide where a bot works: `external.rs project_path_of` dropped its fallback. The bot editor's "Working folder" box still writes it and `rosterSelectors.recentProjects` still lists it as a recent project, but it decides nothing — remove the box, that read and the column together when someone has the test fixtures to spare.

## 2026-11-01 · CSS · A component's stylesheet can load before `theme.css`

The icon picker rendered 1,300 px wide and the bell panel ran off the window. `main.tsx` imports `App` first, so a stylesheet imported by a component arrives before `theme.css`, and `.menu-surface` then wins any tie. Fix: give the rule more weight (`.menu-surface.project-icon-picker`). Avoid: never restyle a shared class at equal specificity from a component's own CSS. Tests can't see this; look at the screen.

## 2026-11-01 · Preview · Renaming a file blanked every page

Renaming `chatBackground.ts` left Vite serving a stale module, and every page came up empty with a 404 in the console. Restart the dev server after renaming a file. Also, `ChatBackground.tsx` and `chatBackground.ts` can't sit side by side: Windows and TypeScript treat them as one name.

## 2026-10-31 · Inspector · `?clean` still showed What's New

`clean` stored a seen version of `9.9.9`, and `shouldShowWhatsNew` opens on any seen version that differs from the app's, so the dialog covered every screen. Clearing the key is what hides it: no seen version means a first run, which shows nothing. Fixed in `preview/fixtureBridge.ts`.

## 2026-10-31 · Focus · A search box drew two outlines

The global `:focus-visible` ring landed on the `<input>` while its wrapper drew its own `:focus-within` ring. Fix: a text field never takes the ring (`theme.css`), and wrappers change `border-color` only. Check any new wrapped field for this.

## 2026-10-27 · Looks and art · Frost, the 2D robot and pixel icons retired (owner)

- **What went:**
  - The Frost look, with its stylesheet, wallpapers and the wallpaper/glass settings UI.
  - The flat, 2D (`robot-pop`) and dot robot renderers.
  - The 16 pixel icons.

  The rules and migration are in `AGENTS.md` (27 October amendment) and `design-language.md`.
- **What a dropped value must not do:** every place that parses a look must map retired values, not just reject them. `normalizeLook` dropped an unknown `art`, so a saved `robot-pop` would have become Automatic (Glossy) instead of the 3D robot; it now maps `RETIRED_ROBOT_ARTS` to `robot` and `px-*` to `logo-tint`.
- **How the daemon handles them:** it keeps accepting the retired values (`RETIRED_ARTS`, `RETIRED_ICONS` in `valid_look`) and rewrites them in `look_column`, so old backups, pending proposals and older phones keep working.
- **Left in place:** the native wallpaper commands and their bridge exports (`selectWallpaperImage`, `importWallpaper`, `readWallpaper`, `clearWallpaper` in `tauri.ts`, its mirrors and `src-tauri/src/lib.rs`), plus the daemon's `appearance.wallpaper` and `appearance.glass` validation. They are unused now. They were left because those files belonged to the wave12 backend lane at the time; remove them once that lane merges.
- **Left in place:** `data-retinue="on"` selectors from Legacy still sit in several stylesheets. Nothing sets that marker; they are dead CSS.

## 2026-10-25 · CSS · Message buttons sat above the bubble's middle (FIX43)
- **Symptom:** the time, copy, reply and reaction buttons beside a message were 7 px above the bubble's vertical centre (half of the 14 px row margin), more with a reaction badge.
- **Root cause:** `.message-action-shell` centres the buttons on its own box, but the `.message-row` inside it still had `margin-top: 14px` from `.message-row.user` / `.group-start` (`shell.css`) and 18 px from `:has(.message-reaction-badge)` (`experiments.css`). Those selectors tie with `.message-action-shell > .message-row { margin: 0 }`, and the later stylesheet wins.
- **Fix:** `.message-action-shell > .message-row:is(.user, .group-start, :has(.message-reaction-badge)) { margin: 0 }` (`experiments.css`); the shell owns the spacing. Measured 0 px in Haze, Frost, Stone and the companion; `messageActionsLayout.test.ts` pins the rule.
- **Avoid:** measure centring with `getBoundingClientRect` on the buttons and the bubble (`?experiments` turns the actions on in the preview); do not trust a screenshot.

## 2026-10-25 · UI · A `Select` inside a dialog grew the dialog (FIX43)
- **Symptom:** opening Project in the New task dialog drew the list inside the dialog and made it taller.
- **Root cause:** `.select-menu` is `position: absolute` under the trigger, so inside a scrolling, transformed dialog it extends the scroll area.
- **Fix:** `ui/Select.tsx` floats the list when its trigger sits inside `[role="dialog"]`: a portal into `document.body`, `position: fixed`, placed from the trigger's rect, flipped upwards when there is no room, re-placed on scroll and resize. Outside-click checks both the root and the floating list. Never use `visibility: hidden` for the first frame: it stops the list taking focus, so Escape would reach the dialog and close it.
- **Tests:** a Select in a dialog has its list outside the host. `ui/testSelect.ts` finds the list through the trigger's `aria-controls` (an older `trigger.parentElement.querySelector` fails for any Select in a dialog, as `MemoryPage.mounted.test.tsx` did).

## 2026-10-25 · Companion · The stick-to-bottom effect needs `mode` (FIX43)
`ui/App.tsx` follows new messages only while the log is at the bottom. Its reset branch (`chatSessionRef`) first ran when `view` changed, which used to mount the log; with the split layout the log mounts when the companion expands. Add `mode` to the effect's dependencies, or the first delivery after expanding resets the stick flag and the "New messages" pill never shows.

## 2026-10-21 · UI · A handed-off UI lane drifted from the owner's reference images
- **Symptom:** the Codex UI lane's screens passed fixture screenshots and mounted tests but did not look like the owner's references. The tree was an indented list, not a node graph; the timeline bars were unlabelled; the board's main action was a native select plus Assign; the connections page had a duplicated heading and text-only cards; onboarding showed fixture chips.
- **Root cause:** the briefs described features, not the reference composition, and passing mounted tests was taken as acceptance of the UI.
- **Avoid:** put the reference image beside each UI brief and name the composition to match it. The Director compares each screen with its reference in the preview before accepting it. Fixture screenshots are not native or live evidence. Check new pages for duplicated headings and raw native controls such as `<select>`.

## 2026-10-21 · UI · A new page's segmented control was not styled in the main window
- **Symptom:** the Tasks page used the shared `segmented` class (`ui/SegmentedControl.tsx`) and needed its own styling in the main window. The visible symptom was not recorded in detail.
- **Root cause (corrected the same day; the first version named the wrong cause):** `ui/companion.css` has an unscoped `.segmented` rule, and `main.tsx` loads that sheet in the main window too. The rule reads companion-only tokens (`--companion-alpha-07`, `--c-tab-on`, `--c-dim-2`), which are defined only under `.companion-surface` and `.companion-root` (`companion.css:4`). In the main window those tokens are undefined, so the background and colours fall back to their initial values. Pop, Dot and Legacy, now removed, had styled the control under their own scopes.
- **Fix:** the Tasks page's own stylesheet adds a scoped rule, `.tasks-page .segmented` (`ui/tasks.css`, on branch `exp/board-ui`).
- **Avoid:** before using a shared class in a new page, grep for its rules (`rg -n "\.segmented" apps/desktop/src`) and check which tokens each rule reads. A token defined only under the companion scope does not apply in the main window.

## 2026-10-20 · Selection, paste and development isolation
- Runtime-selection echoes must not choose a different bot. A newly selected bot may have only a local draft; preserve it and publish a session only once one exists. `App.emptyConversation.mounted.test.tsx` covers an old runtime echo and companion round trips.
- Some WebView2 image pastes have no DOM paste event. The composer also reads the native clipboard from Ctrl+V, invalidates duplicate reads when DOM image files arrive, and keeps ordinary text pastes intact. OpenCode images use advertised ACP image capability and base64 content blocks, rather than a blanket provider rejection.
- Live probes must copy the daemon executable into their own temp folder before spawning it; otherwise a concurrent Cargo build can hit Windows error 5. `live-composer.mjs` now follows the shell's private-copy pattern.

## 2026-10-19 · Looks · Frost and Pop never applied in the installed app (FIX42)
- **Symptom:** beta.35 installed: Settings showed Retinue and a wallpaper selected, the window stayed plain dark; the browser preview looked right.
- **Root cause:** `loadStyle` in `apps/desktop/src/blob/retinue.ts` picked the look stylesheet with a nested ternary of three CSS-only `import()` calls. Vite's production build turned it into one `__vitePreload(..., __vite__mapDeps([7]))` whose dependency list was only the last branch (`dot.css`), so Frost and Pop loaded Dot's CSS. Proven over the WebView2 debugging port (loaded sheets: `index`, `inter`, `dot`) and in the built JS. The dev server does not rewrite preloads, so the preview hid it.
- **Fix:** all look stylesheets are static imports in `apps/desktop/src/main.tsx`; `src/ui/themeBuild.test.ts` forbids dynamic imports of look CSS (`098831e`, merged in `c119f93`, shipped in v0.1.0-beta.36). Since 20 October 2026 the only look stylesheet is `ui/themes/frost.css`; the Dot and Pop sheets named above were removed in `5eb6879`.
- **Avoid:** never put several `import()` calls in one conditional expression; give each its own arrow function (as `ui/fonts.ts` does). Check bundling-sensitive changes in `npm run build` output or the installed app, not only the preview.

## 2026-10-19 · Design · Selected rows in filled looks
Dot and Pop were removed on 20 October 2026, but the rule stands for any filled look. Dot (inverted) and Pop (butter) selections both shipped with unreadable descendants at first (white title on white; cream role chip and amber status on butter) because base rules for `.role-chip`, row times and `.bot-row-preview.waiting` are more specific. Scope the overrides under the selected element with enough specificity and check every descendant in dark and light.

## 2026-10-19 · Design · Frost glass level
At tint .84 the Lake wallpaper's bright band bled through all panels as a stripe; Solid is tint .93 / blur 24 px. The owner wants Solid as the default and no glow anywhere.

## 2026-10-19 · CSS · Mini avatars
`ArtFrame` marks small avatars with `data-mini`, not a class; style them with `.art-frame[data-mini] ...`.

## 2026-10-19 · Links · Safe opener
Chat links are `<a href target="_blank">` routed through `openSafeLink`; middle-click and Ctrl/Cmd/Shift-click must also go through it (`onAuxClick`), and the desktop app must never fall back to `window.open` inside the webview.

## 2026-10-24 · Preview · Portals into a React-owned node
Portaling tooltips and drag ghosts into the page's root `.mini` element (rendered by React) threw `removeChild ... not a child of this node` on unmount. Portal into an empty host element that React renders but never fills (`<div id="mini-portal" />`) and keep it inside the themed root so its CSS variables still apply. A page that is both a Vite entry and edited live also re-runs `createRoot` on hot reload; keep the root on the container (`host.miniRoot ??= createRoot(host)`).

## 2026-10-24 · CSS · Lifting content above a background layer broke absolutely placed children
- **Symptom:** in Haze the side-conversation pill shrank to 23 px around one logo, and the companion focus card's avatar slid onto the name.
- **Root cause:** `.chat-header > :not(.haze-aura) { position: relative; z-index: 1 }` (and the same on `.island-card.focus`) made `.chat-title` the containing block of the absolutely centred `.side-header`, and overrode `.card-bot`'s `position: absolute`.
- **Fix:** keep the children as they are; give the parent `isolation: isolate` and the background layer `z-index: -1`.
- **Avoid:** never re-position a component's children from a theme to stack them; push the decoration down instead. Likewise, a theme token used as a page background (`--surface-panel`, `--surface-app`) is also used by popovers and ring cut-outs: making it transparent made the profile menu see-through and the usage rings pies (rings now cut their centre with a mask).

## 2026-10-25 · Composer · Model confirmation and effort / attachment geometry
- **Model confirmation (FIX44):** the dialog is now tied to real context loss, not to “any changed model”. `main.rs:update_session_model` requires `confirmModelChange` only when the conversation has user messages, a delivered provider context (`session_had_provider_turns`) or a provider session on record (`providerSessionId`, `contextUsed`, `contextModel`); otherwise a first choice in an empty chat applies silently. The composer mirrors this in `modelChangeNeedsWarning` (`SessionExecutionControls.tsx`) and also reacts to a `confirmation_required` refusal by showing the same dialog, so the daemon contract still holds. A model change now writes `session.model.update` **before** `agent.update`, so cancelling leaves both the conversation and the bot untouched; effort and speed changes keep the old bot-first order that the open picker relies on.
- **Geometry (FIX44):** `.composer-attachment-remove` is a 24px box with `padding: 0`, `place-items: center` and a `--focus-ring` on `:focus-visible`. `.session-effort-popover` is `width: max-content` with `min-width: min(320px, calc(100vw - 24px))` and `max-width: min(460px, calc(100vw - 24px))`; labels are `min-width: max-content` in a wrapping flex row, so they are never ellipsized and a narrow window wraps them. The old 320/404px fixed widths and the ellipsis on `.session-effort-value` are gone.
- **Sent chat images (FIX44):** `session.prompt` copies each accepted image into `<data dir>/message-images/<turn>-<n>.<ext>` and records `file` on the message (older messages keep only `path`). The new `message.image` RPC takes `{sessionId, messageId, index}` — never a path — checks the message belongs to the conversation, re-checks the image signature, and returns a data URL; a missing/damaged file is `not_found`, which the UI renders as a placeholder. Deleting a conversation removes its copied files. `MessageAttachments` shows thumbnails with a viewer (Escape/backdrop close, focus returns); without a session/message identity it falls back to the old filename chip.
- **Steer queue (FIX44):** the queue banner and the steer/queue line moved inside `.composer-box` as `ComposerStatus` (`PromptQueue.tsx`): one 22px row that always exists, a count chip that unfolds the rows, and paused/retry/queue-reason text in that same row. Do not put the queue banner back outside the card; it stacks and crowds the composer.
- **Saved chats and titles (FIX44):** `experiments::title_from_prompt` now strips fenced code and code-looking first lines, drops leading greetings/openers ("hey, can you fix the login bug" → "fix the login bug"), and falls back to `Shared N images`, `Code review`, `Quick hello` or `Quick chat` for prompts that name nothing. The storage write still refuses a renamed row, a side conversation and any conversation with a prior user message.
- **Permission reversion (FIX44):** `permissionWrite` (`ComposerControls.tsx`) writes `null` only when the choice *is* the bot's default, and **always** writes `bypass` for Full access. Writing `null` for bypass cleared the bot's setting whenever the bot already defaulted to bypass, so the conversation fell back to the global Ask. A model lock's permission pin still applies from the next turn only. Separately, the snapshot's agents (`Storage::snapshot` → `agent_rows_locked`) did not select `approval_mode`, so after a reload the composer showed the global default even though the bot was bypass; the snapshot now carries `approvalMode` and `effectiveApprovalMode`. The UI never calls `permissions.policy.get`, so the snapshot is the only source.
- **A reload mounts before the daemon answers.** `message.image` is now in `retry_startup_read` (`src-tauri/src/lib.rs`), and `MessageImage` retries a "daemon is not running" refusal (not a `not_found`) before showing its placeholder. Any new read RPC that the transcript calls on mount needs both, or a reload shows a permanent placeholder.
- **Avoid:** when diagnosing a “new chat” warning, check the session id/persisted-vs-draft state and message count separately. For picker geometry, inspect computed button padding as well as grid alignment.

## 2026-10-26 · Task dragging and details

The board's internal task drag must use pointer capture, a movement threshold and elementFromPoint hit-testing against data-agent-id lanes. WebView2 native file drag handling can intercept the HTML drag path; do not disable native file drops globally to fix an internal board gesture. A drop still uses the existing connected/busy checks and daemon dispatch; suppress the task-open click only after a drag. Plain clicks and the Assign menu remain available.

Task detail dialogs close on a direct backdrop pointer-down. Only the detail body scrolls; header/actions stay visible. Render brief/goal/report via SafeMarkdown and openSafeLink rather than raw paragraphs. Keep Retry left, Close/Open conversation and state actions right, with matching control radii. The tree/timeline structure is unchanged. Owner requested rapid edits without a test sweep.

## 2026-10-26 (T3 wave)

- **A second dev app must not share the identifier.** `tauri-plugin-single-instance` is keyed by the bundle identifier, so `scripts/dev-windows.ps1`'s `com.retinue.desktop.dev` can fold into an already running review build. The T3 preview uses `com.retinue.desktop.t3dev` and Vite ports 1440 to 1459, with its own `RETINUE_DB_PATH`.
- **Media and CSP.** `img-src` already allowed `data:`/`blob:`; audio and video needed `media-src 'self' blob:`. `fetch(dataUrl)` is blocked (`connect-src` has no `data:`), so decode base64 yourself into a Blob. WebView2's PDF viewer does not run in our CSP or inside a sandboxed iframe, so PDFs are a card, not an inline view.
- **A delegation turn can end before its row is "running".** `team::after_turn` runs in its own task, so a fast turn can finish before `delegations::started`; `started` must read the turn's stored state back and finish the row itself.
- **Rich tables must keep the author's text.** Converting "12%" or "$1,200" to a number for display drops the unit; keep the cell text and read the number only to sort or plot.
- **Heredocs and regex backslashes.** Writing a Node patch script through an unquoted shell heredoc strips backslashes in regexes (`\s` becomes `s`); write the script with the file tool, then run it.
- **node_modules is shared through the worktree junctions.** Adding a package: run `npm install <pkg> --workspace @retinue/desktop --package-lock-only` in one worktree, then put the package into the main `node_modules` (or run `npm install` in main); the lanes' junctions see it at once. A lane worktree the Director created may have **no** junction at all (17 November 2026: `tsc` not found), and `git status` will not say so: `cmd /c mklink /J "<lane>\node_modules" "<any lane>\node_modules"` makes one in a second, and `npm run typecheck` and `npx vitest run` then work.
- **Two spawn sites can close a future-type cycle (E0391).** A request hook in `forward_events` that awaited `deliver` made `session_prompt_impl` depend on itself; a synchronous `spawn_update` (a plain `fn` that spawns) breaks the cycle. Spawning an `async` block that awaits the delivery path does not.
- **Do not type-check tests when the owner says no tests.** `apps/desktop/tsconfig.json` includes the test files, so `tsc -p apps/desktop`, `tsc -b` and `npm run build` all compile them. For a no-tests wave use a temporary tsconfig that extends it and excludes `*.test.ts(x)` (`apps/desktop/tsconfig.prod.tmp.json`, untracked), and `npx vite build` for the bundle.
- **A PDF viewer needs three things in a Tauri CSP.** The worker must be your own bundled file (`...worker.min.mjs?url`), the viewer must draw to a canvas (no iframe), and `isEvalSupported` must be false. WebView2's built-in PDF viewer is not available in our setup.
- **A question holds its assignment open.** A side conversation's turn that ends with a pending `ask_user` card is not a result: `delegations::after_turn` returns `TurnEnd::Waiting` (no finish, no reply claim, no relay) and the answer's turn is adopted by the same running row. Anything that finishes a side assignment (cancel, fail, interrupt, restart) must also close that session's pending cards without prompting the child. The side-conversation gate in `session_prompt_impl` has to allow `PromptOrigin::QuestionAnswer`, or the answer is refused `read_only` and pauses the queue.

## 2026-11-01 · Usage · A `quota.updated` event with no snapshot loses its reason

- **Symptom:** Claude and OpenCode Go read "Unavailable" in the usage panel while Codex shows its meters, and the panel offers no way to turn reading on.
- **Cause:** the daemon's row is honest (`snapshot: null`, `lastError: "read_off"`), but `applyEvent` in `apps/desktop/src/types.ts` builds the fallback row for an event whose `quota.snapshot` is not an object, and that fallback hard-codes `lastError: null` with `snapshot: quota`. `quotaModel.ts` then has no windows and no error, so it says `Unavailable`, and `QuotaBar.tsx`'s "Turn on" (which needs `readOff`) never renders. Codex is fine because its snapshot is an object and takes the other branch.
- **Why it hides:** `quota.list` is fetched once per connection (`App.tsx`), and the honest row lives only milliseconds; every poll (5 minutes, `runtime.changed`, and each `read_off` persist) rewrites it through the event path.
- **Check the DB, not the UI:** `quota_snapshots` in `%LOCALAPPDATA%\Retinue\retinue.db` holds `last_error` per provider (`read_off`, `no_credentials`, `unavailable`, …). A missing `usage.readCliSignIns` row means the owner never allowed the read, which is the default.
- **Rule:** an event reducer must carry every field the list row carries. When a payload nests a nullable snapshot, keep `lastError`, `failureCount` and `retryAfter` rather than inventing a fresh row.

## 2026-11-09 · Polish batch 1 · What it taught

- **Opening a conversation woke it up.** Symptom: clicking a conversation started it working ("Picking up where it left off", "Continuing automatically") and its sidebar time jumped to now. Cause: selecting a conversation calls `session.warm` (`App.tsx`, 400 ms after selection), which ran `activate_session(Owner::Warm)`, and that called `retry::continue_on_activation`, enqueueing "Continue where you left off." for any conversation with `continuation_pending=1` (every conversation that was working when Retinue closed: `recover_after_restart`). Separately, every state change bumps `sessions.updated_at`, and the sidebar showed and sorted by it. Fix: only an explicit `session.resume` (`Owner::Rpc`) continues; warming never does (`main.rs` `activate_session`, test `p8_killed_turn_continues_on_activation_with_recap_after_resume_failure`). Sessions now carry `lastMessageAt` (last user/assistant message), and the sidebar, conversation list and companion picker show and sort by it.
- **A new npm dependency in the running preview can load React twice** ("Invalid hook call", `useRef` of null in the new package). Vite's dependency cache was optimised before the install. Restart the preview server (`preview_stop` then `preview_start`); a page reload is not enough.
- **OpenUI (`@openuidev/react-lang` 1.1.0, MIT) runs no model code**: no `eval`/`new Function`; its only network call is opt-in PostHog telemetry from `library.prompt()` in Node/Bun/Deno (needs `OPENUI_RUNTIME_TELEMETRY_ENABLED`), never in a browser window. Its form state arrives as `{ [formName]: { field: { value } } }`; flatten it (`ui/openui/OpenUiBlock.tsx` `replyText`).
- **Lane worktrees export with `git add -A -N` then `git diff --binary`.** `git apply --3way` refuses when the main checkout has unstaged edits to the same file ("does not match index") and applies nothing; plain `git apply --reject` merges and leaves `.rej` files for real conflicts.
- **Daemon tests that call `dispatch` many times can overflow the 2 MiB test stack**; run the daemon suite with `RUST_MIN_STACK=33554432`.
- **A new agent column must be added to all three agent JSON selects in storage** (`agent_read` among them), or the field silently disappears from some paths. Tests that install library skills must set `st.team.data_dir`. For quick daemon checks skip the slow git tests: `-- --skip machines_tests --skip handoff_tests`.
- **The docs library only reads tracked Markdown** (`git ls-files`), so untracking files (the native app, 9 Nov 2026) needs `node scripts/docs-library.mjs build` before `check` passes.

## 2026-11-10 · Haze onboarding on a white window

- **Symptom:** the first-run "Choose your look" screen in the installed app showed near-white text on a white window once Haze was picked. **Cause:** Haze sets `--surface-app: transparent` and relies on `<AppWallpaper />` (`.haze-backdrop`), but `App.tsx` returned `<LaunchIntro>` and `<FirstRunOnboarding>` early, before the fragment that renders the wallpaper, so those screens sat on the bare transparent WebView. The browser preview hid it: `launch-preview.html` didn't import `themes/haze.css`, and its page background is dark. **Fix:** both early returns render `<AppWallpaper />` first; `preview/launchPreview.tsx` imports `haze.css` and draws the wallpaper too; test `draws the Haze backdrop behind onboarding…` in `App.agent.mounted.test.tsx`. **Avoid:** any screen App returns early needs the wallpaper in Haze, and a preview harness must import every look's CSS it claims to show.

## 2026-11-10 · Dropdowns opened behind the hire dialog

- **Symptom:** the Model list in the hire dialog opened behind the dialog. **Cause:** `Select` portals its list to `<body>` when it is inside a `[role="dialog"]` and gave it `zIndex: 200`, but the team dialogs (hire, staff a project) sit on `.team-dialog-backdrop` at z-index 400 (`teamPage.css`). **Fix:** `FLOATING_MENU_Z = 1000` in `Select.tsx` (above every dialog, below tooltips at 10000); `Select.dialog.mounted.test.tsx` asserts it is above 400. **Avoid:** a new overlay above 1000 must also raise `FLOATING_MENU_Z`.

## 2026-11-23: top-left logo showed Chromium's sad-face square

- **Symptom:** in the browser preview (headless Edge, software GL) the logo top left was a white square with a sad face instead of the tile.
- **Cause:** `BrandLockup` hides the PNG tile (`.brand-lockup.painting`) for as long as the metal paint is mounted; when the WebGL 2 canvas is lost or never gets a context, Chromium draws its sad-face placeholder and the PNG stays hidden.
- **Fix:** `MetallicPaint` takes `onUnavailable` (no context, failed shader or link, `webglcontextlost`, or already lost after setup); `MetallicPaintOverlay` passes it through; `BrandLockup` drops `painting` and unmounts the overlay, so the tile shows. Any new place that hides a picture for a WebGL paint must do the same.
- **Check:** `msedge --headless=new --window-size=300,100 --force-device-scale-factor=4 --virtual-time-budget=20000 --screenshot=<file> "http://127.0.0.1:5174/?style=haze&theme=dark"` works as a screenshot tool when no browser pane is available.

## 2026-11-24 The preview is not the window: frame, backdrop and what a "flaky" test really was
- **Symptom:** Haze looked different in the browser preview than in the installed app.
- **Cause:** the shell makes a transparent window with a native acrylic blur and sets `data-backdrop` on `<html>`; Haze then paints a translucent tint (`haze.css` `[data-backdrop]`). The preview's fixture bridge always reported "no backdrop", so it drew the opaque composition, with no title bar and no 1000x680 minimum.
- **Fix:** `apps/desktop/src/preview/productionFrame.ts` (+ `.css`, `frameState.ts`) draws a stand-in desktop, acrylic, the title bar and the minimum size around `/`, and `fixtureBridge` reports acrylic while it is on. `?frame=0` turns it off. The body is `transform`ed so the app's `position: fixed` layers fill the client area. The wallpaper and tint are approximations (not measured against Windows); the Demo badge is mounted on `<html>` in the title bar. Companion, dictation, iframes and other HTML pages get no frame.
- **Still different on purpose:** fixture data, no native windows (companion, dictation, tray), Vite dev rather than the production bundle, headless Edge has no WebGL (so the launch backdrop and logo paint don't show in screenshots).
- **Not a flaky test:** the CI failures on 22-24 November were the scheduled `hygiene` secret scan hitting `context deadline exceeded`, and the beta.12 release failure was the `require-ci` gate firing before CI finished. `the_other_machines_conversations_are_listed_from_memory` passed 6 of 6 alone; check the job log before blaming a test.

## 2026-11-25 Hiding a grid item is not removing its track
- **Symptom:** Professional mode still showed an empty column where the old Conversations list had been.
- **Cause:** the app shell is a four-track grid and its children auto-place; `display: none` on the panel would shift the chat pane into the zero-width track, and the track widths live in several rules (inspector, document, narrow screens).
- **Fix:** in `professional.css` set the columns explicitly for every shell state, pin the panel to track 2 as a zero-width placeholder and the pane to track 3.
- **Also:** a mode that hides the employee layer must change the name everywhere it appears, not only the sidebar: chips, mentions, side header and delegation rows all read `usePeerIdentity`.

## Production showed a different usage indicator from the preview (29 November 2026)

- **Symptom:** the installed app showed a bottom row of every provider's `5h`/`wk` limits; the web preview showed one usage line in the sidebar.
- **Cause:** not a build difference. `experimental.usageBar` was on in the owner's install and off in the preview fixture, and the two values rendered different components (`QuotaBar` versus `SidebarUsage`).
- **Fix:** the owner wants one indicator. The setting now gates the sidebar line only (default on), the bottom bar is deleted, and the preview's `?no-usage-bar` demos the off state.
- **Lesson:** when the owner reports "production differs from the preview", compare the owner's settings with the fixture defaults (`preview/fixtureBridge.ts`) before suspecting the bundle.

## The review card listed one row per edit (29 November 2026)

- **Symptom:** "Review changes" under a reply showed the same file twice (`catalog.rs` with two partial counts), fourteen Keep/Revert buttons and no total; the top banner's totals disagreed with it.
- **Cause:** `session.files` holds one record per edit event. The card mapped them one to one; the banner kept only each path's latest edit.
- **Fix:** `ui/ChangeReview.tsx` groups by path (`reviewFiles`) and both surfaces use it. Undo of a grouped file reverses its edits newest first (`newestFirst`, ties broken by the conversation's own order).
- **Preview:** `/?scene=review-turn`.
- **Gotcha while editing:** a Python heredoc that writes TypeScript must not contain `'\n'` meant as a two-character escape; it reached the file as a real newline twice. Build such strings with `chr(92) + 'n'`.

## A preview that goes blank after many edits (29 November 2026)

- **Symptom:** the preview tab shows an empty body; the console has `[vite] ReferenceError: Cannot access 'previewMode' before initialization` and "Failed to reload".
- **Cause:** hot reload after edits to modules in an import cycle, and a very slow first transform while the full test suite runs at the same time.
- **Fix:** restart the preview server, then wait 20 to 30 seconds for the first load (longer while tests run). Avoid new cycles: shared helpers used by two sidebars live in their own module (`ui/workTimer.tsx`), not in one sidebar imported by the other.

- **Symptom:** Pi needs an interactive terminal to sign in (`pi auth login <provider>`), but Retinue's daemon terminal belongs to a conversation and a project.
- **Fix:** open the login in its own OS terminal window (Windows `CREATE_NEW_CONSOLE`, macOS Terminal through `osascript`, Linux `x-terminal-emulator` when a display exists), and return the command to run by hand where none can open. Let Pi keep the credential; Retinue reads only which provider names have an entry, with `serde::de::IgnoredAny` so no value is built.
- **Also:** in this shell, a Python heredoc whose body holds many quotes and backslashes can fail with `unexpected EOF`. Write the script to the scratchpad with the Write tool and run it from there. Never "reset" a file with `git checkout` in this checkout: it holds many uncommitted changes from other work.

## A dialog inside a card showed the card's switch through it (4 December 2026)

- **Symptom:** the auto-merge confirm, rendered inside `.proposal-actions`, showed the card's own toggle floating over the dialog.
- **Root cause:** a fixed backdrop rendered inside a card still lives in the card's stacking context, so the card's positioned controls paint above it.
- **Fix:** `createPortal(dialog, document.body)` (as `DiagnosticsDialog` does). Any dialog opened from a card, a row or a menu goes to `document.body`.

## The update dialog said "Installing" before the download began (4 December 2026)

- **Root cause:** `updatingLine` treated "no progress yet" as installing, and the progress listener attaches after a lazy import, so a late download event could follow the installing state.
- **Fix:** no progress reads "Getting … ready…"; `forwardOnly` ignores a download event once installing. Check a staged flow in the preview by sampling the dialog text every 200 ms, not by one screenshot.

## An action button never shows a bare count, and a row says its own reason (4 December 2026)

- **Symptom:** the coding-agent updates card read "Update 1" and, after a click, "Skipped" with the reason only in a tooltip; the owner could not tell why.
- **Fix:** `updateButtonLabel` says "Update all", "Update Claude Code" or "Update 2 agents", counting only rows the daemon will run now (`installable`: `canUpdate && !blocked`). A row that needs the owner's OK says "Needs your OK once: Review", and Review becomes the primary button when nothing else can run; an `unsupported` row shows the daemon's own `reason` sentence. While an installer runs, its latest line shows under the row (`.cli-updates-line`, one line, ellipsis, full text as tooltip) and in the Settings dialog (`.agent-install-line`). Names for the closing summary are captured when the run starts: a finished row leaves the list before the summary is written. Demos: `agent-updates-reasons`, `agent-updates-running` (`?agent-updates=mixed`).


## 2026-12-04 · UI · One in-app sign-in component for all five coding agents

- `ui/ProviderSignIn.tsx` serves every agent. `SIGN_IN_CHOICES` lists the buttons per provider (OpenCode: ChatGPT and GitHub Copilot), and `OTHER_WAY` is the link under them (Grok Build's "Use a code instead"). `accountId` signs in a named account.
- When `opensBrowser` is set, the link shows only as "Browser didn't open? Open sign-in page". When `acceptsCode` is set, the code box appears after "The page showed a code?".
- `SignInHelp` still uses `TerminalSignInHelp` for install and for OpenCode's `mode="key"` ("Use an API key"). The Accounts page opens `ProviderSignIn` inline, and keeps "Show the command instead" and the OpenCode terminal as fallbacks.
- **Preview:** `?signin-cli` signs Claude, Codex and OpenCode out. `?demo-auth` now signs out OpenCode, not Codex, so the terminal "check again" demo still has a terminal path. The demos are `signin-claude`, `signin-claude-code`, `signin-codex`, `signin-opencode-chatgpt`, `signin-opencode-copilot`, `signin-grok`, `signin-grok-code` and `signin-account`. They target `.runtime-sign-in[data-provider=…]`.

## 2026-12-07 · UI · The working line stays one line, and the transcript scroll fixes (issues #11 to #14)

- **#11, the line breaking in two:** `.activity-summary-toggle` had `height: auto`, so the clauses wrapped under the loader. It is now a fixed 28px row. The live step truncates first (`flex: 0 1000 auto`), then the clauses (one `nowrap` block with an ellipsis), and the timer never shrinks. `WorkingMark` no longer draws a step icon between the loader and the step (`.working-step-icon` is gone). The test is in `ActivityDetails.mounted.test.tsx`.
- **Two working rows between steps:** `runningTitle` is set only while a step runs, so between steps `liveGroupItem` was null and the separate `.working-indicator` row appeared under the summary. The last activity group of the live turn is now the live line even with no step running: `liveTurn !== false`, and its turn id matches when `liveTurn` is a string.
- **#12, the timer starting from the wrong moment:** `workingSince` (`workTimer.tsx`) takes the newer of the newest turn's start (by time, not list order) and the owner's newest message. Relays (`blob_reply`, `blob_update`, `blob_message`, `delegation`, `auto_retry`) don't count. With neither, a session that has detail returns null. A sidebar row carries only the summary (no turns, no messages), so it keeps `lastMessageAt ?? updatedAt`: dropping that fallback removed every sidebar row timer (`TeamSidebar.presence.mounted.test.tsx` caught it). `workTimer.test.ts` covers both. When the full suite fails across App-mounted files on a busy machine, re-run them with `--testTimeout=60000` before calling it a break: 5-second timeouts then cascade through a file.
- **#13, switching conversations kept the old scroll offset:** on a session change the layout effect resets `stickToBottom` and the anchor, unless a search or Stop jump targets that session. A `ResizeObserver` on the list's children re-pins to the bottom while it is stuck, so late-measured rows (images, code) don't leave it short.
- **#14, the "Back to the latest" button jumped or needed two clicks:** the button is always rendered and fades with `.is-shown` (opacity only, no transform). It is centred with `left: 0; right: 0; margin-inline: auto`. `jumpLatestShown` gives hysteresis: shown past 360px, hidden under 72px, unchanged between. A mounted test stubs `scrollHeight`, `clientHeight` and `scrollTop` on `HTMLElement.prototype` for `.message-list`, because jsdom has no layout.

## 2026-12-07 · UI · The startup banner follows a later scan

- **Symptom:** "3 startup checks need attention" (sign-in required, models `provider_unavailable`) stayed after Scan again showed every agent signed in.
- **Root cause:** `launchChecks` run once at startup and are frozen. The banner read them as is.
- **Fix:** `openLaunchProblems(checks, runtimes)` (`launchChecks.ts`) drops an `auth:` or `models:` check when that runtime now reads `authenticated`. It also drops an `auth:` check whose `models:` check passed, which replaces the old OpenCode-only special case. The banner and `launchWarningsFor` both use it.

## 2026-12-13 · UI · Four conversation changes after chatcn

The owner asked for these, inspired by chatcn.dev; the ideas are drawn in Retinue's own CSS, with no chatcn code.
- **Step lines:** `stepLine.ts` splits a step title from `activityTitle` into its verb (only from a fixed list) and its target. The target is mono for commands, paths and patterns, but not for phrases like "3 files". `editSize` counts a diff's +/− lines, skipping the `+++`/`---` headers, or reads `additions`/`deletions` when given. `StepTime` shows `completedAt − startedAt` (the daemon already sends both on tool rows) and ticks in whole seconds only while a step runs. A step with no stamps shows no time, never a made-up one.
- **Thought for N s:** `thoughtsByTurn` returns `texts` and `seconds`: the span from the first thought's `createdAt` to the last one's `updatedAt`, null without stamps. A settled turn's thinking is its own `.activity-thought` disclosure above the summary. The old "thought N times" clause is gone, and the `thinking-line-settled` demo now taps `.activity-thought-toggle`. It is still gated by `chat.showThinking`.
- **Plan pinned above the composer (removed 29 December 2026; the plan is a line in the chat):** `PinnedPlan` (`TurnPlan.tsx`) shows one cell per step and "Current step · 3 of 5". App shows it inside `.composer-wrap` while `planPinned` holds (a live, non-earlier plan, not a side conversation, the session working, starting or waiting). The thread's `TurnPlan` is hidden meanwhile and comes back when the turn ends. The cells are small rectangles, not a pill.
- **Approval in its step:** the daemon sends no tool id on a permission. `approvalStep` in App therefore takes the newest unfinished non-turn tool row of the conversation on screen, and only when Agent activity is on. Otherwise the card stays plain. `ApprovalCard step={…}` adds the step line, the diff with tinted lines, and Always / Deny / Allow ordered by CSS `order`.
- **Escaping trap:** writing `'\n'` or `/\r?\n/` into TSX through a Python or `node -e` string inside a Bash heredoc turned them into real CR/LF characters and broke the file. Write the fix script to a file with the Write tool, or use Edit.
- **Preview from a worktree:** a temporary `launch.json` entry can point vite at `C:/<worktree>/apps/desktop` on its own port. The first load of a fresh server can hang a tab for minutes while it optimizes. Open a new tab rather than waiting on the stuck one.
## 2026-12-08 · UI · AI-chat kits are Tailwind-first: borrow the behaviour, not the file (chatcn)

- chatcn.dev is a shadcn copy-in registry: React 19, Tailwind v4, Base UI or Radix, and `--chatcn-*` tokens. Its licence is its own and is not open source. It allows commercial use and shipping inside Retinue, forbids redistribution as a kit, and its copied files carry no licence header.
- Taking a component means adding Tailwind and a second token and primitive layer, which fights `theme.css` and the looks. Read its docs for behaviour, then write that behaviour in Retinue's own CSS.
- Grey's ranked list of behaviours worth taking is in `docs/research/chatcn-2026-12/report.md`: code folding and highlighting, an anchored sent turn with an unread count on the jump button, reasoning duration, per-step duration, a JSON tree for tool input, and ANSI output.
- Before copying any kit file, follow `docs/research/prior-art/ui-libraries.md`: free items only, in its own `ui/kits/<name>/` folder with a `LICENSE.md`.
## 2026-12-13 · UI · The dashboard webhook in Settings (issue #15)

- **Where:** `ExternalWebhook.tsx`, mounted on the Retinue MCP page (`ConnectionsPage.tsx`) under "Send task lists to a dashboard". It calls `external.webhook.status`, `.set` and `.clear`, all `never` remote.
- **The token goes one way.** The field is `type="password"` with `autoComplete="new-password"`. It empties after every save, and status only reports `hasToken`, so the placeholder says "Saved". The window never receives the token back.
- **Turning it on asks first.** The switch is disabled until an address and a token exist. The consent dialog names the host and the fields the daemon's `plan_body`/`turn_body` send. It warns that step text is the coding agent's own words. Only Turn on sends `confirm: true`.
- **Class clash:** `accounts.css` already has `.webhook-actions`, so this section uses `.task-webhook-actions`.
- **Tests that mock `rpc` with "throw unexpected method" break when a page gains a section with its own status call.** `ConnectionsPage.mounted.test.tsx` now answers `external.webhook.status`.
- **Demos:** `webhook-off`, `webhook-on` (`?webhook`), `webhook-failing` (`?webhook-failing`), `webhook-consent`, `webhook-load-error` and `webhook-save-error`.
## 2026-12-13 · UI · Running now lists live turns, and side conversations settle (issues #16, #17)

- **#17, symptom:** Running now kept a Bot's tool steps for hours, each with its own Stop, while `get_status` reported no running turns.
- **#17, root cause:** `runningRows` added a row for every tool whose state read running, even in a conversation that was no longer moving. A missed end event left those rows forever.
- **#17, fix:** one row per live turn, where live means `starting`, `working` or `cancelling`, or `waiting_permission` while one of its steps runs. A step still marked running in any other conversation is ignored. The row shows the newest step, "· N more", and that step's age. Before the first step it falls back to the turn start, then the summary stamp.
- **#16, symptom:** a side conversation's menu offered only Copy conversation ID.
- **#16, fix:** side rows offer Archive, which reads Dismiss when the conversation failed. A parent offers "Clear finished side conversations (N)", which skips working ones and ones that need the owner. The daemon's `session.archive` already accepted side conversations. Archived ones leave `conversationTree` and stay restorable from the bot's archived list (`BlobSessions.tsx`).
- **Demos:** `side-conversation-archive`, `-dismiss` and `-clear-finished` use the `?side-failed` fixture; `running-now-stale-steps` uses `?stale-steps`.
- Demo steps can now right-click: `{ contextmenu: selector }` in `inspector/scenarios.ts`. Conversation rows carry `data-session-id` for selectors.
- **After pulling main,** run `npm install` before the typecheck: new packages such as `@tabler/icons-react` arrive with the pull. Then restore `package-lock.json` if npm rewrote it.
## 2026-12-22 · UI · The redesign: one ruler, shared parts, the Desk layout, agents you can see

- **Where things are:** tokens in `ui/theme.css` (`--fs-*`, `--s-*`, `--t-*`, `--e-*`, `--r-*`, `--col-text`, `--col-wide`), shared parts in `ui/parts/`, the optional one-column window in `ui/desk/`. The rules are in `design-language.md` under "Tokens", "Shared parts" and "The Desk layout".
- **Both layouts share their parts.** `App.tsx` builds `sidebarActions`, `sidebarGroups`, `sidebarMachines`, `sidebarBanner` and `requestNode` once and hands them to `TeamSidebar` or `DeskSidebar`. A request sits at the end of the messages, or in `NowBar` when `nowBarHere`; never in both. Add a new sidebar action to `sidebarActions`, not to one sidebar.
- **Agents you can see:** `ui/agentNotices.ts` reads `external.activity.added` and `attention.show`. The fourth change in a minute folds the earlier lines into one. Undo only calls the methods in its own list, which mirrors `undo_of` in `external_activity.rs`: a new undo there needs a line here. Nothing an agent sends ever opens a page by itself.
- **One round composer button:** Stop when nothing is typed, otherwise Send or Queue. In Desk the Now bar holds Stop, except beside a request.
- **Search is one 640px window at 14vh with tabs** (Go to, Messages, Files). Before anything is typed it shows who needs you and where you were, so an action such as Find coding agents is reached by typing.
- **One door for a new employee:** Hire, then Start from scratch, whose long form is Show all settings. Before the first employee, only the centre of the window speaks.
- **Status colours:** green is working, amber is "needs you" and nothing else, red is failed. A new status dot takes `--status-success`, `--status-working` or `--status-danger` from that meaning, not from the token's name.
- **A `:not(...)` added to exclude one case raises the rule's weight** and can beat the selected state after it. Write the exclusion as `:not(:where(...))`.
- **State set inside one long `act` does not reach the DOM until it ends.** Poll with short `act` calls.
- **A diff line can look like a header:** a removed `-- note` reads `--- note`. `diffParser.ts` counts the lines a hunk still owes before it treats one as a header.
- **Test time limits on a busy machine:** one 5 s timeout leaves its state behind and fails the tests after it. Run big mounted files with `--maxWorkers=2 --testTimeout=40000` before believing a long list of failures.
- **A comment moved into the middle of a selector list keeps the list valid** and silently drops the first rule's body. That took the reset off the Tasks lists, and only a picture showed the bullets. Look at the page after a CSS edit.
- **Pages have no Back button.** Focus lands on the page and Escape goes back (`pageFrame.ts`).
- **Under fake timers, wait with `vi.advanceTimersByTimeAsync`.** A real `setTimeout` promise never ends.
- **Demos:** `desk`, `desk-busy`, `desk-approval`, `desk-folded` (`?layout=desk`); `agent-change`, `agent-changes-many`, `agent-shows` (`?agent-changes`, `=many`, `=show`).

## Audit fixes (22 December 2026)

- **Selawik's colon is one pixel wide at 11px on Linux,** so "4:37" reads "437". `ui/fonts/system/system.css` draws that one character from Inter (`unicode-range: U+3A`). Each weight needs its own face: a browser only combines faces of the same weight. `text-rendering` made no difference in WebKitGTK.
- **A test that keeps one event handler can prove nothing.** `daemon://event` has several listeners, and a mock with one slot keeps the last to register. Hold a list and call them all, then run the test on the old code and see it fail.
- **A request card answers only for what is on screen.** `requestHere` in `App.tsx` decides which conversation a card belongs to; a shortcut must check it before answering.
- **Dialogs use the shared dialog hook and the layer tokens** (`--layer-dialog`, `--layer-dialog-over` for one opened from another). An effect that depends on a changing callback takes the cursor back while somebody types.
- **`App` already has the session and permission lists.** Pass them down. A page that asks again on a timer costs a request each time and disagrees with the sidebar.
- **Idle cost is measured in WebKitGTK, not Chromium.** On a computer without a GPU the page drew at 25 to 35% of a core even when idle, and turning off animations, WebGL, timers and frame callbacks each changed little. The cause is still open; do not repeat those guesses without a profile.
- **Before deleting a CSS block, search the TSX for its class.** The redesign dropped `.diff-mode` while the New project dialog still used it, so Create, Clone and Find became bare browser buttons and no test noticed. That choice is now the shared `Segments`.
- **An `sr-only` label is absolutely positioned.** Inside a clipped pane whose elements are not positioned it escapes, and the page can then slide sideways. Give its container `position: relative`.
- **Leaving an empty conversation deletes it.** What counts as "not empty" must include everything unsent: text, images and files (`heldExtras`). Attachments alone once did not count, and the conversation went with them.
- **Whatever hangs on the composer belongs to one conversation.** Add it to `ComposerExtras`, or it follows the owner into the next one.
- **Show the daemon's own refusal** with `rpcFailure(reason).message`. A generic "Something went wrong" hid git's real reason for a refused merge.
- **Send must agree with what `sendPrompt` accepts.** A message of files alone could be sent with Enter while the button stayed off. A new kind of attachment belongs in the button's condition, in Stop-or-Send, and in `ComposerExtras`.
- **A success is a `toast`, not `setError`.** "Pause all" reported that it worked in the red error box.
- **Do not put `act` inside `vi.waitFor`.** When it times out, the next tests in the file fail too, and hide which one broke.
- **A review that starts a turn moves the version.** Sending a task back prompts its conversation first, so the note must go with the version read after it (`task.get`), or it is refused as stale.
- **Say a fact once per screen.** The board's lane, its card and the group above all said "ready for review". Give each fact one place, and let the others leave it out.
- **A class name in a kit is global.** The thinking kit's rules reached elements outside it; scope a kit under its own root, and delete it when its last user goes.
- **A timer counts from the turn, never from mount** (`workingSince`), or it starts again each time the row is drawn.
