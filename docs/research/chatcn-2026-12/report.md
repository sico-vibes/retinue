# chatcn: what it is, what it could give Retinue, and whether to take it

Research for the Director, 8 December 2026. **Note from the Director, 13 December 2026:** since this was written, main vendors two kits under `apps/desktop/src/ui/kits/` (designme, uilibrary), each in its own CSS with a `LICENSE.md`; chatcn's row and the kit rules are in [prior-art/ui-libraries.md](../prior-art/ui-libraries.md). The verdict below (borrow behaviours, do not add Tailwind) stands.

Original: Read-only: no product code was changed. Sources are the live site (8 December 2026), its docs pages, one registry item, and the Retinue tree at `376b2716`.

Markers: **[site]** a page on `chatcn.dev`; **[code]** `path:line` in this worktree; **[inference]** my reasoning; **[unverified]** something I could not check from here. I took no screenshots: the demo pages are client-rendered and the documented behaviour I quote is what those demos run.

**Short answer.** chatcn is a well-designed, actively built component kit for AI chat, but it is a *Tailwind v4 + shadcn* kit with its own token set, not a package Retinue can drop in. Retinue is ahead of it on almost everything a coding-agent app needs (queued messages, approvals with remember rules, diff review, terminal, delegation, look-specific empty states). The honest win is a short list of *behaviours* worth re-implementing in Retinue's own CSS: code reading, scroll anchoring, reasoning duration, per-step duration, a JSON tree, and ANSI output. Copying their components would add a second styling system, a second icon set and a second theme to the desktop bundle for little gain.

---

## 1. What chatcn is

**Product.** A UI kit of 752 shadcn-style components for AI products, with 8 whole screens ("blocks") such as a chatbot, a coding agent and a research agent **[site]**. The site leans on motion demos, icons and themes, but the substance for Retinue is the conversation, agent, workspace and composer families.

**Licence (exact terms).** **[site, `/docs/license`]**

| You can | You cannot |
|---|---|
| Use it in personal and commercial products, including paid products and client work | Redistribute or sell chatcn, or a large part of it, as a component library, UI kit, template, theme, block collection, icon set or design system |
| Copy components into your codebase and modify them however you need | Publish chatcn components to a public registry, package manager or marketplace, except as part of an end product |
| Ship it inside an end product, even one whose source code is public | Build a product that competes with chatcn using its code |
|  | Present chatcn as your own work or remove the licence notice |

It is **not open source**. The free tier is 224 components; Pro is 528 more plus 9 whole apps, for **$99 once, lifetime**, with a private registry, MCP access and every future update; a free account gives three Pro components plus one more each month **[site]**. Icons shared with NeonKit are MIT; chatcn's own agent icons are under the chatcn licence **[site, `/docs/license`]**.

A licence detail that matters if we ever copy code: the registry file I inspected (`/r/conversation.json`) contains **no licence header** on the copied source. The licence forbids removing a notice, but the file carries none. So attribution would have to be added by us, in `docs/operations/` or a NOTICE file, not taken from the file. **[site + registry, verified for one item; other items unverified]**

**How it is installed.** A copy-in shadcn registry, not an npm package **[site, `/docs/installation`]**:

```bash
npx shadcn@latest add https://chatcn.dev/r/tool-call.json          # one item
npx shadcn@latest registry add "@chatcn=https://chatcn.dev/r/{style}/{name}.json"
npx shadcn@latest add @chatcn/tool-call                             # by name
```

Source lands in `components/ui/chatcn/`, the CLI installs the `chatcn-theme` item and the few dependencies. `{style}` lets the registry serve the **Base UI** or **Radix** build, so Radix is not mandatory. Pro items come from a second registry, `@chatcn-pro`, with a licence token. There is also an MCP server (`claude mcp add --transport http chatcn https://chatcn.dev/api/mcp`) and a skill (`npx skills add AadiXC0DE/chatcn-skills`) for coding agents **[site, `/docs/agents`]**.

**Requirements and dependencies.** **[site, `/docs/installation`, `/docs/motion`, `/docs/guides/performance`, registry meta]**

- **React 19** and **Tailwind CSS v4**, in a project already initialised with `npx shadcn@latest init`.
- **Base UI or Radix** for the interactive primitives, per registry style.
- **Motion** for spring-driven parts; most transitions are plain CSS. Durations and easings are tokens in `--chatcn-*`.
- **Shiki** (syntax highlighting), **KaTeX** (math) and **Mermaid** (diagrams), each loaded on first use; a dependency-free **`chatcn-diff`** (Myers diff with word-level refinement) for the diff viewer.
- **AI SDK is optional**: the data contract mirrors AI SDK `UIMessage`, and there are adapters for AG-UI, LangGraph and assistant-ui.
- Registry item version is `0.2.0`, contract `1`.

**Maintenance.** A single designer/developer (Aaditya Chowdhury). Public history: first release 21 October 2026, 33 new free components on 26 October, Pro launched 5 November, 1,122 icons on 4 November, 2,417 icons on 15 November, latest entry **22 November 2026** (Pro components rebuilt) **[site, `/changelog`]**. So at the time of research it is about seven weeks old, ships often, and links no public repository or issue tracker (the licence says it is not open source). The "14,000+ component downloads" figure is marketing copy and is **[unverified]**.

Retinue today, for comparison: React 19.1, **no Tailwind**, no Radix or Base UI, no Motion, no Shiki/KaTeX/Mermaid, no AI SDK, React Compiler 1.0.0; styling is plain CSS with tokens (`apps/desktop/src/ui/theme.css`) and two looks **[code, `apps/desktop/package.json`]**.

---

## 2. The free components Retinue would care about

chatcn's own guidance on the kit is close to Retinue's design language: "Keep the chrome calm: one accent … and red, green, amber and blue only where they carry meaning … No gradients, no emoji." **[site, `llms.txt`]** That makes the *ideas* easy to borrow even though the code is not.

Legend for "Retinue today": a file under `apps/desktop/src/ui/` unless stated.

| chatcn free component | What it does (from its docs) | Retinue today | Read |
|---|---|---|---|
| **Conversation** (thread scroller) | Sticks within 64 px of the bottom; any upward wheel/key/scrollbar releases it in the same event; a new user turn is anchored 24 px from the top with a spacer for the reply; prepended history keeps the reading position; a `log` with `aria-live="off"` and one polite announcement per finished reply | `App.tsx:3424` onScroll threshold 72 px, stick-to-bottom; a pill at `App.tsx:3494`; `chatScroll.ts` helpers; no top anchoring, no unread count | **Adapt** |
| **Message** | User gets a subtle bubble, assistant writes like a document; every lifecycle state designed | `App.tsx:3446` `MessageItem`, `message-bubble`; equivalent | Skip |
| **Message parts** | Renders text, reasoning, tools, sources, files and app data in order, quiet fallback for unknown parts | `conversation.ts` grouping and `App.tsx:3443-3447` render by item kind; no data-part concept | Skip |
| **Message actions** | Copy, retry, edit, feedback, share; visible on the latest reply and on touch, hover elsewhere | `MessageActions.tsx:41` copy, reply, react, time; retry lives in the right-click menu | Skip (see gaps) |
| **Message feedback** | Thumbs with a reason on thumbs-down, quiet thank-you | `MessageActions.tsx` reactions incl. thumbs up/down; no reason field | Skip |
| **Message edit** | Inline edit, grows with text, warns how many replies saving replaces, IME-safe | None for sent messages; only failed sends and queued rows can be edited (`App.tsx` failed-send row, `PromptQueue.tsx`) | Skip for now |
| **Branch navigator** | Previous / 2 of 3 / next between versions of an edited message or regenerated reply | None | Skip |
| **Message error** | Network, rate-limit with live countdown, context-too-long, filter and generic failures, each with the fix | `ConnectionBanner.tsx`, turn-error card, usage-limit line with reset time, `AutoRetryNotice`; ahead | Skip |
| **Scroll to bottom** | Pill appears once you are a viewport away *or* when something lands below; **counts what you missed**; 44 px on touch | `App.tsx:3494` `.jump-latest`: bare down arrow once > 360 px from the bottom; no count | **Adapt** the count |
| **Thinking indicator** | Nothing for 300 ms, then "Thinking", held at least 400 ms so it never flashes | `WorkingMark.tsx` shows immediately; no minimum hold | **Adopt** the timing |
| **Streaming caret** | A small rounded square at the end of text being written; solid while tokens flow, slow blink while waiting | None | Skip (clashes with the one-working-line rule) |
| **Reasoning** | One line: "Thinking" with a live timer and the latest heading, then "Thought for 12 s"; collapsed by default, never auto-closed; a redacted note when the provider encrypts it | `thinking.ts` keeps only the last sentence of the newest thought, behind `chat.showThinking` (off by default); `ActivityDetails.tsx:215-241` shows it on the activity line; no duration, no expand, no redacted case | **Adapt** |
| **Tool call** | Eight designed states: input-streaming (tolerant partial JSON), input-available, approval-requested (opens itself), approval-responded, output-available, output-error (opens itself, Retry), output-denied, cancelled; copy buttons; deny with a note | `ActivityDetails.tsx:191-210` running / did-not-finish / failed, expandable; command and output text; `ApprovalCard.tsx` is a separate card with Always rules | **Adapt** (states, duration, deny note) |
| **Trace / Trace group** | One-line steps on a vertical rail with status, detail and duration, folded into "Read 6 files" with a live line | `ActivitySummaryLine` (`ActivityDetails.tsx:215`) plus grouped steps; already close, arguably richer (clause icons, Retinue tool names) | Skip |
| **Code block** | Restrained highlighting that keeps up with streaming, copy, wrap, line numbers, highlighted lines, long-block collapse, multi-file tabs | `SafeMarkdown.tsx:131-136`: `<pre><code>` with a language label and Copy only; no highlighting, no collapse | **Adapt** (highest value) |
| **Markdown** | Streaming markdown, unfinished syntax heals, finished blocks never re-render, code/math/diagram space held | `SafeMarkdown.tsx`, `conversationMarkdown.ts`; custom renderer with tables, charts and rich blocks; no math or diagrams | Skip (Retinue's rich blocks are ahead) |
| **Table** | Scroll under sticky header, copy as Markdown/CSV/TSV, expanded view | `RichTable.tsx` + `RichChart.tsx`: sort, filter, row sheet, CSV, 12-row cut, chart. Ahead | Skip |
| **Attachment** | Chips/cards with image thumbnail, type icon, size, determinate upload ring, errors with retry, 140 ms removal | `ComposerControls.tsx:202` AttachMenu, `:238` AttachmentTray; images staged inline with error state, `.composer-attachment`; file-by-path chip | Skip (staging is inline, no upload to show) |
| **Drop zone** | Says before the drop whether files will be accepted, and why not | Composer drag-over accepts images only (`App.tsx:3496`); rejection reason not shown before drop | Minor adapt |
| **Model picker** | Grouped by provider, search, capability glyphs, New tag, loading/disabled, unavailable reason, roving keys | `SessionExecutionControls.tsx:530` `ModelMenu`: provider logo, groups, search above a threshold, cue line, busy reason, scope note, retry. Ahead | Skip |
| **Reasoning effort** | Low / Medium / High segmented with a spring indicator, or a compact Think toggle | `SessionEffortMeter.tsx`, `EffortTrack.tsx`, catalog-validated levels, provider styles, unlisted-value recovery. Ahead | Skip |
| **Permission mode** | Composer selector: Ask before edits / Edit automatically / Plan only / Full access; Shift+Tab cycles | `ComposerControls.tsx:41-46` `APPROVAL_MODE_COPY` (ask, accept edits, auto, bypass) and `ComposerExecutionSwitch.tsx`; equivalent, no Shift+Tab cycle | Skip |
| **Todo list** | Live "3 of 7", progress rail, a check that draws in 180 ms, seven statuses, collapsible to the current item, pinned above the composer | `TurnPlan.tsx:38` plan in the thread (pending / in progress / completed, stopped handling); `TasksView.tsx` board elsewhere; not pinned, not collapsible, three statuses | **Consider** the fold, skip the pin |
| **Task** | Single row: status, title, mono detail, live timer that becomes a duration, details on demand | `ActivityDetails.tsx` step rows have status and detail but **no per-step duration** | **Adapt** the duration |
| **Plan** | Proposed plan from first streamed step to last done; approve, edit or reject before it runs | `PlanCard.tsx`, `TurnPlan.tsx`, `planProgress.ts`, plan mode and `Approve & build` | Skip |
| **Queued messages** | Visible queue: send after this run or steer now, edit in place, reorder, remove with undo | `PromptQueue.tsx`: up to three rows, drag/keyboard reorder, labelled send / steer / stop-and-send, edit, remove — but **no undo** after removal. Ahead except undo | Adapt undo (small) |
| **Approval mode** | Manual / Auto / Skip with a sentence each, saved grants per site and tool | `ApprovalCard.tsx` + `ApprovalRulesPage.tsx`, project or bot scopes; richer for Retinue's model | Skip |
| **Approval inbox** | Every pending approval in one list, batch approve, filter, expand the exact input | `NeedsYou.tsx`: one list, oldest first, rows only navigate (a deliberate rule that decisions stay at the source) | Skip |
| **Questionnaire** | Clarifying questions one at a time, single/multi choice with Other, stepper, summary | `QuestionCard` (via `App.tsx:3479`) exists; not compared in detail **[unverified]** | Skip |
| **Sources** | Stack of letter tiles + count, expands to a numbered list matching citations | **None.** Retinue has no web-search result or citation surface (grep of `src/ui` for citation/sources finds only ImportDialog's sources step) | Skip today |
| **Citation** | Inline numbered source with a hover card: title, site, highlighted passage | **None** | Skip today |
| **Context meter** | Ring or bar with a breakdown on click and a warning before compaction | `ContextWindowIndicator.tsx`: percent, token counts, model-mismatch and unknown handling, usage panel. Ahead on honesty | Skip |
| **Run status** | Idle / running / waiting / done / failed / stopped in a header row, with elapsed | Sidebar conversation status in words, `WorkingMark` with turn timer, `ApprovalPill`; equivalent | Skip |
| **Subagent** | A subagent folded to one line saying what it is doing, expand for its rail and result | `SubbotViews.tsx`, `SubbotFleet`, delegation rows; ahead | Skip |
| **Handoff** | Marker between two agents with the reason in plain words | `DelegationGroup.tsx`, `DelegationChip`, lineage line; ahead | Skip |
| **Diff viewer** | Unified or split, **word-level highlights**, collapsed unchanged lines, per-hunk accept/reject, streaming patches, 1,000-line guard | `DiffBody.tsx`, `diffParser.ts`: unified/split, line numbers, per-line comments; no word-level highlight, no hunk accept. `ChangesView.tsx` has a truncation guard | **Adapt** word-level; skip hunk accept |
| **Changed files** | Status letters, dimmed directories, +/− counts, five-cell bar, opens the diff | `ChangeBanner.tsx`, `ChangeReview.tsx`, `ChangesView.tsx`; ahead (turn scopes, undo) | Skip |
| **Terminal** | Rendered shell output with ANSI in the kit palette, exit code, duration, copy/clear/wrap/follow | `TerminalDock.tsx` + xterm.js: a real shell with tabs. Ahead | Skip |
| **ANSI output** | ANSI colours mapped to the palette, carriage-return progress collapsed, incremental parsing | **None found.** `liveOutput.ts` has no ANSI handling; `ActivityDetails.tsx:127` prints the text as-is | **Adapt** |
| **JSON viewer** | Collapsible, searchable tree for tool input/output, copy path and value, keyboard nav | **None.** `ActivityDetails.tsx:156-158` renders `Input` as a `<pre>` string | **Adapt** |
| **Empty state** | Heading, description, composer and up to four starters; the composer glides from the middle to the bottom on first send; no illustration | `App.tsx:3428` `session-first-state`: bot art, sky, clock, project suggestions; `EmptyState.tsx` for other areas. Ahead and look-specific | Skip |
| **Message skeleton** | Placeholder history rendered through the real Message layout so content swaps without shift | `Skeleton.tsx`, `LoadingBlock`; history uses "Show earlier messages", not a skeleton | Skip |
| **System notice / conversation divider** | Dividers for day boundaries, unread start, model switched, memory updated, context compacted | `ContextResetDivider` (`TeamMessages.tsx:132`) for compaction/fresh session; no day dividers, no model-switched notice | Minor adapt |
| **Export menu** | Copy as Markdown, download Markdown/JSON, print/PDF, share link | `App.tsx` More menu: Copy as Markdown, Export as Markdown… only | Adapt JSON/print (small) |
| **Follow-ups / suggestions** | Related questions after an answer, chip or row, send on click | `ProjectSuggestions.tsx` (per project, static), slash menu; no post-answer follow-ups | Skip |
| **Read aloud** | TTS player with speed and progress | `DictationButton.tsx` / `DictationIsland.tsx` do speech *in*, not out | Skip |
| **Coding agent block** | The whole screen: thread + workspace (changed files, diff, terminal), todos pinned, queue, permission mode, context meter; folds to Chat / Changes / Terminal tabs below 768 px | Retinue's main window already covers this, with a real daemon, terminal dock and rail | Skip the block; study the responsive split |

---

## 3. Gaps, ranked by value to the owner

Ranked for a coding-agent desktop app whose main output is code and whose main risk is a reply that moves the page while you read it.

1. **Code is not highlighted and long code cannot be folded.** Retinue's `CodeBlock` is a `<pre>` with a language label and Copy **[code, `SafeMarkdown.tsx:131-136`]**. chatcn streams restrained highlighting, keeps finished blocks stable, and folds long blocks behind one line **[site, `code-block`, `markdown`]**. For a product whose agents write code all day, this is the biggest everyday difference. Value: high.
2. **The thread does not anchor a new question, and the jump pill says nothing.** Retinue sticks within 72 px and draws a bare arrow past 360 px **[code, `App.tsx:3424,3494`]**. chatcn scrolls a new user turn to 24 px from the top and leaves a spacer so the reply fills the space, and the pill counts what arrived below ("3 new messages, scroll to latest") **[site, `conversation`, `scroll-to-bottom`]**. This is cheap, self-contained behaviour. Value: high.
3. **Tool steps have no duration, and their input is raw text.** chatcn's tool rows and trace rows show elapsed and final duration, a JSON tree, and ANSI-mapped output **[site, `tool-call`, `task`, `json-viewer`, `ansi-output`]**. Retinue shows status, a title and the input as a `<pre>` **[code, `ActivityDetails.tsx:143-189`]**, with no per-step timer **[verified by grep for duration/elapsed in `ActivityDetails.tsx`]**. Durations matter when judging a slow command; a JSON tree matters when a tool misreads its input. Value: medium-high.
4. **Reasoning has no duration, no expansion and no redacted case.** Retinue keeps the last sentence only, behind an off-by-default setting **[code, `thinking.ts:1-29`]**. chatcn's "Thought for 12 s", click to read, and a note when the provider encrypted the reasoning **[site, `reasoning`]** are small, honest additions. Value: medium.
5. **Sent messages cannot be edited, regenerated inline or versioned.** Retry exists in the right-click menu, but there is no inline edit, no "this replaces N replies" warning, and no branch navigator **[code, `MessageActions.tsx:36-41`; grep found no `regenerate` for messages]**. Every other chat app the owner uses has this. Value: medium, but it needs daemon and provider-session semantics, not just UI.
6. **A denied approval cannot carry a reason.** The card offers choices and Always rules, but no "tell the agent what to do instead" **[code, `ApprovalCard.tsx:88-101`]**. chatcn's deny note is often more useful than a bare no **[site, `tool-call`]**. Value: medium, if `permission.reply` can carry it **[unverified]**.
7. **Sources and citations do not exist.** Nothing in `src/ui` renders a source list or an inline citation. That is correct while Retinue bots rarely web-search; it becomes a gap the day a research or browse flow lands. Value: low today, high later.
8. **The diff has no word-level highlight.** Retinue's unified/split diff is solid and adds per-line comments, but a changed word is shown by the whole line only **[code, `DiffBody.tsx`, `diffParser.ts`]**. chatcn tints just the words that differ and folds unchanged runs **[site, `diff-viewer`]**. Value: medium-low (the three-line context already keeps diffs short).
9. **Queued rows vanish on Remove with no undo.** `PromptQueue.tsx` removes at once; chatcn keeps an undo **[site, `queued-messages`]**. Retinue already has an undo-toast pattern (`undo.ts`). Value: low.
10. **Export is Markdown only.** No JSON, no print/PDF **[code, `App.tsx:3409`]**. Value: low.

What Retinue does **better** than chatcn, and should not trade away: the composer's queue semantics, approval scopes and Needs-you routing, context honesty (model mismatch and unknown), diff review with turn scopes and per-file undo, the live terminal dock, delegation and subagent views, rich table/chart blocks, and the look-specific empty state with the computed sky.

---

## 4. Streamlining: adopt, adapt or skip

The deciding fact: chatcn components are **Tailwind class strings on `--chatcn-*` tokens with Base UI/Radix underneath** **[site, `/docs/installation`; registry content]**. Retinue has none of those. Taking one component means adding Tailwind v4, a second token set and a second primitive library to a compiled desktop app, then re-theming all of it for Haze and Stone in dark and light. That is a new styling system in exchange for a few hundred lines we can write in the system we already have.

| Candidate | Verdict | Why, and what to do |
|---|---|---|
| Code block: highlighting, fold, line numbers | **Adapt** | Do not take Shiki's 60 kB + lazy grammars (up to 1.3 MB) by default unless measured. Start with: fold blocks past ~40 lines behind "Show all N lines"; add line numbers only in diffs and expanded blocks; map a small highlighter's colours to `--text-*`/`--syntax-*` tokens so Haze and Stone keep one palette. If we do take Shiki, pin a custom theme built from our tokens and load grammars on demand. Owner rule to respect: colour only where it carries meaning, so muted, not rainbow. |
| Scroll: anchor the sent turn, count the missed | **Adapt** | Pure logic in `chatScroll.ts` plus a spacer element. On send, place the user turn 24 px below the top and reserve space; when the reply outgrows it, return to normal sticking. The pill's label gains a count from new assistant/tool items since the reader left the bottom. Keep the release-on-wheel rule and reduced-motion instant jump. |
| Reasoning: duration and expansion | **Adapt** | `thinking.ts` already has the text and the count. Add `startedAt`/`finishedAt` from the daemon's message times (already present as `createdAt`) to print "Thought for 12 s"; make the line a disclosure with the thought text; add a one-line note when a provider reports reasoning it did not send. Keep it off by default. |
| Tool rows: duration, states, deny note | **Adapt** | Add a per-step duration from `startedAt`/`completedAt`; use words for denied/cancelled (Retinue already avoids colour-only status). Auto-open a failed step and a waiting approval, as chatcn does. Deny-with-note only after checking that `permission.reply` can carry text; if not, leave it. |
| JSON tree for tool input/output | **Adapt** | A small recursive `<details>` tree in `ActivityDetails.tsx`, with copy-path/copy-value. Render the daemon's normalized activity data only, never raw provider payloads (AGENTS.md: "no raw provider JSON in React"), and keep the existing `maskSecrets` pass. |
| ANSI in command output | **Adapt** | First verify what the adapters actually emit (Claude Code reports output at the end; Codex streams). Then either strip escape codes or map the eight basic colours to tokens, and collapse `\r` progress lines. `liveOutput.ts` is the right place. |
| Working line timing (300 ms delay, 400 ms minimum) | **Adopt** | Tiny and behavioural, not visual: prevents a one-frame flash of the lattice on fast replies. Must be demoed (`demoRegistry.ts`) and tested. Check it against the 3 December rule that the working line keeps the moving lattice; this changes *when* it appears, not what it looks like. |
| Queued-row remove with undo | **Adapt** | Reuse `undo.ts` / the existing undo toast; keep the row's text until the undo window closes. |
| Pinned, collapsible todo list | **Consider, then likely skip** | A pinned list duplicates the working line and the activity summary. If anything, fold the in-thread `TurnPlan` to one "3 of 7 · Running tests" line while the turn runs. That is a Retinue design decision, not a chatcn borrow. |
| Attachments: per-chip retry, edge fade | **Skip** | Images are staged inline, so there is no upload to show. The existing error chip is enough. |
| Message edit / branch navigator | **Skip for now** | Editing a sent message changes the provider session; it needs a daemon contract and a clear answer on what happens to the turns after it. Not a UI-first change. |
| Message feedback with reasons | **Skip** | Reactions plus "ask the CEO to troubleshoot" already cover the useful path; a free-text reason currently feeds nothing. |
| Sources / citations | **Skip today** | No web-research surface to attach them to. The free research-agent block is the reference for the day one exists. |
| Streaming caret, empty-state glide, source chips, pill shapes | **Skip** | Each clashes with a written rule: one working line and one shimmer, the look-specific empty state, rounded rectangles, no decorative motion. |
| Thread summary, checkpoint rewind, hunk-level accept | **Skip** | Real daemon features (summarise, rewind a session, apply part of a patch), not UI borrowings. Park them as product ideas. |
| Tailwind, chatcn theme, Base UI/Radix, chatcn icons | **Skip** | Two styling systems, two token sets, two icon sets. Retinue already uses `lucide-react`; chatcn's icon module is a superset of Lucide and would duplicate it. |
| The coding-agent block as a screen | **Skip** | Retinue's window is the same idea with a real daemon behind it. One idea is worth studying: folding to Chat / Changes / Terminal tabs at a narrow width, which could inform the companion. |

**The one place copying beats re-inventing.** `chatcn-diff` is dependency-free, MIT-free (chatcn licence), and already does Myers diff with word-level refinement and hunk application. If we ever want word-level diff highlights, reading its algorithm and writing a token-driven version is cheaper than inventing one; copying the file itself would still mean taking the chatcn licence and adding a notice.

---

## 5. Risks and rule conflicts

**Licence and attribution.**
- Not open source. Copying into Retinue is allowed for commercial use, and shipping in an end product with public source is explicitly allowed. Selling Retinue is fine; publishing a Retinue UI kit is not.
- The "no competing product" clause is written for component kits; a desktop app is not one. If the Director ever wants to reuse a large part, get the author's written answer first. The licence page invites that **[site]**.
- The copied file I checked carries **no licence header**. If we copy, we must add our own attribution record (for example `docs/operations/third-party-notices.md`) naming chatcn, the item, the version (`0.2.0`) and the date. Free items only unless Pro is bought; Pro source is not public.
- Icons: only the NeonKit-shared ones are MIT. Do not lift chatcn's agent icons under the impression they are MIT.

**Bundle and runtime.**
- Measured totals (gzipped, React external): `markdown` 238 kB + up to 2.79 MB lazy (Shiki grammars, KaTeX, Mermaid); `coding-agent` 299.6 kB + the same lazy set; `tool-call` 32.5 kB; `reasoning` 28.8 kB **[site, performance]**. Retinue's window is a WebView2 production bundle that already carries three.js and xterm; adding a markdown stack for one feature is a real cost.
- Tailwind v4 adds its own runtime and a build step, and its preflight resets would fight `theme.css`. Every look would need a second mapping layer.
- A second primitive library (Base UI or Radix) adds focus, portal and aria behaviour that Retinue already implements by hand (`usePopoverDismiss`, `dialogFocus.ts`). Two systems for the same job is how focus bugs start.

**AGENTS.md and project rules.**
- **"No third-party script" (Retinue Web).** chatcn components are bundled source, so nothing loads from chatcn at runtime; the MCP server and skill are developer tools. That rule is not violated by *using* the registry. It would be violated by any component that fetched a CDN script, font or icon at runtime; none of the ones reviewed do, but check each before use.
- **Everything is demoable (21 November 2026).** Every borrowed behaviour needs a `demoRegistry.ts` entry and a preview fixture in the same change; `apps/desktop/src/preview/demoCoverage.test.ts` enforces it. Eight tool-call states would mean eight demo states or an allowlist entry with a reason. Budget that work per behaviour.
- **Design language is law.** chatcn's 720 px measure is close to Retinue's 760 px, so that part travels. Its pill scroll button, 0.96 scale entrances, gradient chart areas, soft shadows and 220 px dialog panel do not: Retinue forbids pills and circles (beyond listed exceptions), glow, decorative gradients, and keyboard-triggered or high-frequency animation. Its motion rules are actually close (under 300 ms, reduced motion, no keyboard animation), which is a good sign for the parts we adopt.
- **No raw provider JSON in React.** A JSON viewer must render the daemon's normalized activity rows, not a provider payload, and must keep masking secrets. This is a design constraint on the JSON-tree work, not a blocker.
- **One working line, one shimmer; never animate an icon to mean busy (3 December 2026).** This rules out the streaming caret as a second motion and argues against a second pinned "working" surface.
- **Status colour only when something is happening.** chatcn's red/green diff tokens are compatible if mapped to Retinue's `--status-*` and always paired with +/− glyphs.

**Maintenance risk.** One maintainer, no public repo, no issue tracker, seven weeks of history. Components are copied rather than depended on, so a breaking change upstream cannot break us — but fixes upstream also do not reach us. That argues for borrowing *ideas* (which we own outright) over copying *files* (which we must then maintain and attribute).

---

## 6. What I could not verify

- Whether every free item marked free in `llms.txt` is installable without a licence token. I checked the list and one registry item (`conversation`); I did not install anything.
- Exact licence headers (or their absence) in every item. Verified absent in `conversation` only.
- The claim of "14,000+ component downloads", the number of paid customers, and whether the author responds to licence questions promptly.
- Whether chatcn's components pass a WCAG audit in both themes beyond its own accessibility notes; its docs describe keyboard paths, focus and live regions, but I did not run them.
- Whether Retinue's adapters emit ANSI escape codes in tool output today (the UI does not handle them; whether they arrive is a daemon/adapter question).
- Whether `permission.reply` can carry a free-text denial reason.
- Whether the chatcn demo pages behave exactly as documented on this machine; I relied on the docs' "how it behaves" sections and did not capture screenshots.

## 7. Recommendation in one paragraph

Do not adopt chatcn as a dependency or a styling layer. Take six behaviours and write them in Retinue's own CSS: **code folding and restrained highlighting**, **scroll anchoring plus an unread count**, **reasoning duration and expansion**, **per-step duration with honest denied/cancelled states**, **a JSON tree for tool input**, and **ANSI handling**, with the **300/400 ms loader timing** as a freebie. Each is small, demoable and independent. Leave sources, message branching, hunk-level accept and thread summaries as product ideas for a later wave, and leave Tailwind, Base UI, Shiki-by-default, Mermaid and the chatcn theme out of the build.

## Proposed skill update (for the Director to apply)

This task was read-only, so I did not edit `.claude/skills/retinue-development/`. If the Director agrees, add this to `references/lessons/ui.md`:

> **2026-12-08 — third-party AI-chat kits are Tailwind-first.** chatcn (chatcn.dev) is a shadcn copy-in registry: React 19 + Tailwind v4 + Base UI/Radix + `--chatcn-*` tokens, with its own licence (free for commercial use, not open source, no redistribution as a kit, no licence header on copied files). Any component copied in needs Tailwind v4 and a second token/primitive layer; that fights `theme.css` and the Haze/Stone looks. Read their docs for behaviour (scroll anchoring, tool states, reasoning duration, code folding) and write it in Retinue's own CSS. Check licence and add a notice before copying any file.

## Sources

- `https://chatcn.dev/` (home, pricing, free/Pro split) — read 8 December 2026.
- `https://chatcn.dev/docs/license`, `/docs/installation`, `/docs/theming`, `/docs/motion`, `/docs/guides/performance`, `/changelog`, `/llms.txt`.
- Component pages quoted: `/docs/components/conversation`, `chatbot`, `coding-agent`, `tool-call`, `reasoning`, `scroll-to-bottom`, `todo-list`, `sources`, `attachment`, `model-picker`, `diff-viewer`, `message-edit`.
- Registry item `https://chatcn.dev/r/conversation.json` (version `0.2.0`, contract `1`, content with no licence header).
- Retinue: `apps/desktop/package.json`; `apps/desktop/src/ui/App.tsx`, `chatScroll.ts`, `SafeMarkdown.tsx`, `ActivityDetails.tsx`, `thinking.ts`, `ApprovalCard.tsx`, `MessageActions.tsx`, `SessionExecutionControls.tsx`, `SessionEffortMeter.tsx`, `TurnPlan.tsx`, `PromptQueue.tsx`, `DiffBody.tsx`, `diffParser.ts`, `ContextWindowIndicator.tsx`, `Skeleton.tsx`, `WorkingMark.tsx`, `EmptyState.tsx`, `TerminalDock.tsx`, `TeamMessages.tsx`; `apps/desktop/src-tauri/tauri.conf.json` (CSP); `apps/desktop/src/preview/demoCoverage.test.ts`.
