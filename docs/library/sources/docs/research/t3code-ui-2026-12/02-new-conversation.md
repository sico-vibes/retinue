# 2. New conversation

T3 Code: `apps/web/src/routes/_chat.new.tsx`, `_chat.draft.$draftId.tsx`, `apps/web/src/components/chat/DraftHeroHeadline.tsx`, `ComposerPrimaryActions.tsx`, `composer-logic.ts`; `apps/web/src/routes/welcome.tsx`, `apps/web/src/components/onboarding/`. Retinue: `App.tsx` (`EmptyConversation`, `newSession`, composer), `draftStore.ts`, `FirstRunOnboarding.tsx`.

---

## What T3 does

### A draft exists before a thread does

The "new conversation" screen is a **draft route** (`/draft/$draftId`, `_chat.draft.$draftId.tsx:1-4`), not a thread. The draft id is client-side; the hero and composer render around it, and nothing is created on the server until the first send. That is the key architectural difference from Retinue.

`/new` itself is only for deep links carrying a prompt (`_chat.new.tsx:10-30`); the everyday new-conversation path is the draft.

### The hero: project first, then the prompt

`DraftHeroHeadline.tsx`:

- Heading: **"What should we work on?"** for a scratch draft, **"<project> to start"** with an inline project picker, or **"Add a project to start"** when none exists (`:250-268`).
- The project picker is a virtualised combobox with search, a pin action on each row, an **Add project** row, and an environment badge when the same project exists on more than one machine (`:284-518`). Pinning from a row keeps rows in place while the menu is open (`:343-344`).
- "**or start without a project**" starts a scratch workspace (`:213-236, 172-186`), for a task that does not belong in a repository.
- A group line appears when the draft will be created inside a thread group (`:274-279`).
- A triage variant replaces the heading with "What went wrong?" and a copyable CLI command (`TriageDraftHero.tsx:24-77`).

The effect: the first decision is **where**, made in the same sentence the owner is reading, and the prompt box is already there.

### Model and effort in the same composer

`ComposerModelEffort.tsx` draws the model list and a reasoning column in one popover (`:65-140, 568`). The reasoning option is whatever the provider calls it (`reasoning`, `thinking`, `reasoningEffort`), drawn as bars (`EffortGlyph.tsx:21`), and one other select (session mode) is shown separately (`:393`). The model picker can be toggled with a shortcut (`modelPicker.toggle`, `composerShortcuts.ts:36-40`), and effort can be stepped up/down with shortcuts (`:41-46`).

### The keyboard flow

`composer-logic.ts:67-126` resolves what Enter does from the keybinding, the `sendShortcut` setting and the draft state:

- `composer.sendAndNextThread` exists only when **not** on a draft (`:109`): Cmd/Ctrl+Enter sends this thread and moves focus to the next thread in the list.
- `composer.sendAndNewThread` on a settled thread starts a **background** thread (`:108`), so the send goes to a new thread while the current one keeps its place.
- On a draft, Enter sends; there is no "next thread" because there is no prior thread list position.
- `composerRequiresModifier` (`:47-65`) lets a multi-line prompt require the modifier, so plain Enter inserts a newline and Cmd/Ctrl+Enter sends.

The send button reflects this: `ComposerPrimaryActions.tsx:403-441` labels the primary action "Submit message", "Steer message", "Queue message", "Compact and send", "Resume thread" or "Update queued message", and its tooltip says what a modifier-click will do instead (`:426-441`). Stop replaces Send while a turn can be stopped (`:381-393`).

PR numbers `#49032` and `#49707` (from the brief) match this behaviour in the tree: the commands exist in the keybinding contract and in `composer-logic.ts`; I did not read the PR pages themselves.

### The Welcome page installs and signs in to agents (#49783)

`welcome.tsx` resolves the environment, an optional `setup` agent, and hash shortcuts (`#agents:<id>`, `#projects:<id>`) (`:15-78`). `WelcomePage.tsx` (2172 lines) is the setup surface:

- Groups agents with `groupWelcomeAgents`, distinguishes first-class drivers from ACP ones, and computes each agent's readiness (`:69-81`).
- Resolves the vendor's own login command (`resolveOnboardingProviderLoginCommand`, `:68`) and opens agent setup (`openSetupAgent`, `setUpInstance`, `:77-81`).
- Offers phone pairing (`welcomeOffersPhone`, `:75`), project import and a project scan (`useProjectScans`, `:97`).
- `WelcomeAgentSetup.tsx` holds the row layout, ready mark and setup hook (`:113-119`).

So T3 treats "install and sign in to the agent" as part of the welcome, not as a settings detour.

---

## What Retinue does

### New conversation creates a session immediately

`App.tsx:3439` — the "New conversation" button calls `newSession(...)`. `newSession` creates a session with the selected bot and project. The conversation pane then renders the composer only once `selectedSession` exists (`App.tsx:3456` shows `EmptyConversation` when there is no session, and the composer is in the `selectedSession` branch around `:3576`).

Consequences:

- The owner cannot type the first prompt while choosing the project. The project is chosen by **where** the new chat was started: the plus menu, a project's `+`, the conversations panel, the empty state, or the quick switcher (`App.tsx:3197, 3232, 3330, 3411, 3456`).
- The first prompt is typed into an already-created, empty session. If the bot or project is wrong, the owner backs out and starts again.
- There is **no draft route**, but there is a draft store: `draftStore.ts` keeps per-box text keyed by conversation and box (`App.tsx` uses it for the composer). That is the foundation a draft screen needs.

### The empty conversation

`EmptyConversation` (`App.tsx:3790-3801`) is a centred bot canvas, a heading and one sentence, and one button. Its headings are honest and state-specific:

- "Connect to your local runtime"
- "Coding agent needs attention"
- "Start a conversation with <name>"
- "Hire your CEO"
- "Create your first <noun>"
- "Find your coding agent"

The description and button change with the state, and the button either retries, rescans, hires, creates, or starts a conversation. It is a good status screen; it is **not** a place to write a prompt.

### Model and effort

The composer's model pill and effort control live in `SessionExecutionControls.tsx`: `ModelMenu` at `:275`, `EffortControl` at `:279-295`. They already do the hard parts: a busy turn keeps the pill focusable and says when the model can change (`:52-56`), a missing catalog shows a retry (`:277`), and effort is hidden when the model has no levels (`:287`). The picker is per conversation and writes the conversation's own setting.

### Project, environment and the send key

- The project is fixed when the session is created. The rail's Workspace card (`SessionRailExtras.tsx`) explains whether the session works in the shared folder or its own worktree; it is not a picker.
- The send shortcut is `composer.sendShortcut` (`enter` or `ctrl-enter`), resolved by `composerEnterAction` (`App.tsx:3576`). Ctrl/Cmd+Enter sends the **opposite** of the current steer/queue choice (`:3591`), not "next thread".
- `shortcuts.ts` has `conversation.new` (`:8`), but no "send and next" and no "send and new".

### Welcome

`FirstRunOnboarding.tsx` is a real onboarding: a look step, then scan, name, create the first bot (the CEO), with `AgentInstall`/`SignInHelp` available and `ImportTemplate` to bring a team from another computer (`:31-61`). Agents' sign-in help is also in `SignInHelp.tsx` and `AgentInstall.tsx`. What it does not do is present per-agent install/sign-in as a **checklist with status** on one screen the way T3's welcome does; the owner meets agents again in Settings › Coding agents.

---

## Concrete changes, ranked

### 1. Draft-first new conversation (value 5, effort M–L)

**Behaviour.** Clicking "New conversation" opens a client-side draft, not a session:

- The hero shows the heading and an inline **project picker** ("<project> to start", "Add a project to start", "What should we work on?" for no project).
- The composer is fully usable: text, attachments, model, effort, steer/queue choice once a turn exists (it cannot yet).
- The first send calls `session.new` (with the chosen bot and project) and then `session.prompt` with the same text and attachments. If `session.new` fails, the draft stays and the error is shown in the draft, not lost.

**Where to build.** `App.tsx` beside `newSession`; reuse `draftStore.ts` for the text and attachments, `ProjectSearch`/`NewProjectDialog` for the picker, and `SessionExecutionControls` for model/effort. Add a `draft` mode to the conversation pane that renders `EmptyConversation`-style chrome plus the composer.

**Risks.** The daemon is the owner of sessions; a draft that never sends must not leave an orphan. Keep the draft entirely in the window (like T3), or add a `session.draft` RPC if it must follow the owner across devices. Start window-only.

**Why it is worth it.** It removes a click and a wrong-turn penalty from the most common action in the app, and it is the prerequisite for the "Run on" picker in section 6.

### 2. Ctrl+Enter sends and moves to the next thread (value 4, effort S–M)

- Add two shortcut actions to `shortcuts.ts`: `composer.sendAndNext` (default Ctrl+Enter on a settled thread) and `composer.sendAndNew` (default Ctrl+Shift+Enter).
- `sendAndNext` sends, waits for the daemon to accept the message, then selects the next conversation in `attentionOrder` (`sidebarOrder.ts`) at the same scroll position.
- `sendAndNew` opens a draft (item 1) with the same bot/project.
- On a draft, Enter sends; Ctrl+Enter inserts a newline. Keep the existing `composer.sendShortcut` setting as the plain-Enter behaviour; the new chord is separate.
- Update the send button's tooltip: "Click to send. Ctrl+Enter sends and moves to the next conversation."

**Why.** This is T3's most-used keyboard flow and the brief names it. Retinue already has the send path and the ordered list; the work is one handler and one selection.

### 3. Put project and environment in the composer header (value 4, effort M)

- Once a session exists, the project is fixed. Add a read-only breadcrumb in the composer header: project name, then the machine ("This computer" or a linked machine), with a menu that offers **Change project** (start a new draft with the same bot) and **Run on** (section 6).
- Do not allow changing a live session's project in place: Retinue's isolation and worktree model would have to move the folder under a running agent. T3 does not do that either; its environment picker is for the next thread.

### 4. A Welcome checklist for agents (value 3, effort S–M)

- On the first run and from Settings › Health, show one row per supported agent: logo, name, `Installed` + version or `Not installed`, `Signed in` / `Sign in`, and one action (`Install`, `Update`, `Sign in`, `Check now`).
- Reuse `AgentInstall.tsx`, `SignInHelp.tsx`, `runtimeAuthSummary`, `providers-2026-12` sign-in rules (the CLI's own login; Retinue never holds the token).
- Do not copy T3's phone-pairing step into welcome; Retinue has Remote settings, and the owner can pair later.

**Why.** The five-agent amendment (3 December 2026) makes agent setup a first-class concern. A single checklist is how T3 makes "I have no agent" not a dead end.

### 5. Keyboard hints and a truthful send button (value 3, effort S)

- Under the composer, show a quiet key hint only while the box is empty: `Enter to send · Ctrl+Enter to send and move on`.
- The send button already swaps glyph and label by state (`App.tsx:3591`); add the shortcut to its `title` so the owner learns it without opening Settings.
- Keep the existing rule that the hint disappears once there is text.

---

## What not to copy

- T3's scratch-workspace concept. Retinue's projects and worktrees are the unit; a "no project" chat would need a daemon story for where files go.
- Its "Auto balance" environment mode (`BranchToolbar.tsx:399-415`): Retinue has no scheduler across machines.
- Its exact hero typography (2xl/3xl, tracking-tight, centred wordmark). Use Retinue's `--fs-*` scale and the existing empty-state rhythm (`EmptyState.tsx`).
- Its stage-backdrop send button art (`ComposerPrimaryActions.tsx:444-475`): Retinue's send button is a flat rounded rectangle, and the design language forbids the glow/gradient treatment.
