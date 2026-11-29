# AGENTS.md amendments that are history

These sections were moved out of `AGENTS.md` on 29 November 2026 (codebase audit, finding F4), word for word. Each describes how work was split between models and lanes for one wave in October 2026; later amendments replaced every one of them. They are kept for the reasons behind past decisions. The rules that still apply are summarised in `AGENTS.md` under "How work is run now"; product rules from the same period stayed in `AGENTS.md`.

# Amendment (31 October 2026, later): finish the plan, mostly on Gogo

Owner directive for the rest of `docs/plans/expansion-plan-v3.md`, until the owner says otherwise. It amends the 30 October lanes below.

- **Lanes:** rely heavily on Gogo (OpenCode Go DeepSeek V4.1 Flash, high). Several Gogo conversations may run at once, each in its own worktree. Only one Sona task runs at a time.
- **Order:** Phases 5, 6 and 7 run in parallel, and the Director may release when a phase's gates pass. Polish comes after every phase is done, with the owner's live check.
- **Unchanged:** the Director does the front end, reviews every diff, merges, runs every gate and commits. Lanes never run `git commit`.

# Amendment (29 October 2026): Sonnet backend, Director frontend, through the Retinue MCP

Owner directive in the live session of 29 October 2026, for the expansion plan in `docs/plans/expansion-plan-v3.md`, until the owner says otherwise. It amends the 28 October amendment below.

- **Backend** (daemon, storage, adapters, `src-tauri` native code, schema, non-visual TypeScript, backend tests) is done by Claude Sonnet 5.5 at medium effort.
  - For Phase 0 (the Retinue MCP) this is a subagent of the Director's Claude Code session, working in its own short-path worktree.
  - From Phase 1, this is a Sonnet 5.5 (medium) bot in the owner's running Retinue app, assigned through the Retinue MCP. It works in a git worktree separate from the checkout the running app was built from. The owner confirms before this starts.
- **Frontend** (components, styles, copy, motion, companion, settings, onboarding, UI tests) is done by the Director (Claude).
- **Commits:** the backend lane never runs `git commit`. The Director reviews every diff, runs every gate, commits, and pushes only when asked.

# Amendment (28 October 2026): the Director implements

Owner directive in the live session of 28 October 2026 ("close opencode background service and do the job yourself"). From Wave 13, until the owner says otherwise, the Director (Claude) writes backend and UI code itself in the main checkout; no OpenCode lane is started. It still runs every gate before committing and does not push unless asked. All other rules stand.

# Amendment (24 October 2026): Sonnet lane for FIX43

Owner directive for the FIX43 wave (task dialog and schedules, the tasks table error, task images, message actions, the companion in every look and resizing, live dictation words, Whistle, conversation branch lines), until the owner says otherwise.

- **Implementation:** one Claude Sonnet 5.5 agent at high effort does every item, in order, in the worktree `D:x71` (branch `fix43/sonnet`). The Director does not implement; it writes the brief, reviews the diff, runs the gates, merges and commits. The lane never runs `git commit`.
- **Owner decisions:** Whistle is linked as Cactus's C library, falling back to their prebuilt `needle.exe` (pinned revision and SHA-256, run as a local subprocess) if it will not link; in Frost and Stone the new companion layout keeps each look's own bot art and status dots, and the status gradient stays Haze-only.
- **Looks** (24 October 2026): Haze is the primary look and the default for new installs; the Retinue and Stone looks are shown as Frost and Stone (stored ids unchanged).

# Amendment (22 October 2026): expansion lanes, two looks

Owner directive (21 October 2026, recorded here on 22 October 2026). It amends the FIX40 and Delegation pipeline sections below where they differ.

- **Looks.** Pop, Dot and Legacy are retired (decided by the owner on 20 October 2026 in the live-development session; on `main` since 22 October 2026). Only two looks remain: **Retinue** (`frost`, the Frost look) and **Stone** (`stone`). Saved, cached, database and backup selections of the old looks migrate to Retinue. Bot art is one of Automatic, 3D robot, 2D robot, Glossy and Hand-painted; the flat and dot robots resolve to 2D robot.
- **Expansion lanes.** Three lanes: the Director (Claude) does all UI and UX; OpenCode `opencode-go/deepseek-v4.1-flash` (high) does backend and tests; Claude Haiku 5.5 does documentation. No lane runs `git commit`. The Director reviews every diff, runs the gates, commits and pushes. The owner allowed pushing to `main` on request.
- **Current state.** The latest release is `v0.1.0-beta.36`. `main` is ahead of it with unreleased changes, including the Tasks board (`docs/plans/expansion-plan-v2.md`).

# Amendment (19 October 2026): FIX40 pipeline

Owner directive for the FIX40 wave (the owner's request to replace the primary look with Frost, add Pop and Dot (both since retired, see the 22 October 2026 amendment), and give each bot an art style and each look an orb), until the owner says otherwise. It replaces the FIX39 four-model arrangement for this wave.

- **Mapping:** Claude Haiku 5.5 maps the codebase for the briefs.
- **Briefs and review:** the Director (Claude) writes one brief per lane, reviews every diff, checks every screen in the browser preview, sends work back until it is right, merges, runs the gates and commits.
- **Implementation:** Codex `gpt-6-luna` (high) and OpenCode `opencode-go/deepseek-v4.1-flash` (high) implement from the briefs, one git worktree per lane, each with its own Cargo target. Several lanes may run at once with files kept apart where possible.
- **Lanes never run `git commit`.** The Director commits after gates. The Director writes no code itself; it resolves merge conflicts as part of merging.
- **Documentation:** Claude Haiku 5.5 writes the documentation (report, design rules, handoff, status) from the briefs, the diffs and the gate results.
- **Working notes:**
  - Build the desktop crate from a short path without an apostrophe (for example a worktree under `D:\fxN`). The Windows resource compiler fails on the main checkout path `D:\Basem's\...`.
  - The Codex sandbox has no network access and cannot write Vite's temp files through a `node_modules` junction. The Director installs dependencies and runs the full gates itself.

# Amendment (18 October 2026, later): four-model pipeline for FIX39

Owner directive for the FIX39 wave (the beta.33 review and the friend's test feedback), until the owner says otherwise. It replaces the FIX37 arrangement below where they differ.

- **Research:** OpenCode `opencode-go/deepseek-v4.1-flash` (high) investigates every item and writes research reports with evidence (file:line), causes and proposed designs. It may ask Claude Haiku 5.5 for quick facts (`claude -p --model claude-haiku-5-5 --effort high "<question>"`). It changes no code.
- **Implementation:** GPT Sol 6.1 at high effort through the Codex CLI (`codex exec -m gpt-6.1-sol -c model_reasoning_effort=high`), one worktree and Cargo target per package, from the audited research. It never runs `git commit`.
- **Audit:** Claude Sonnet 5.5 (high) audits the research before implementation and every implementation diff before merge, and reports to the Director. Findings go back to Sol until the audit passes.
- **Documentation:** Claude Haiku 5.5 (high) writes the docs (handoff, status, index, release notes, protocol updates) from the reports.
- **Director (Claude):** only runs the lanes, checks they are working, relays the owner's decisions, merges, runs the gates, commits and releases. It writes no code, research, audits or docs itself.

# Amendment (18 October 2026): DeepSeek lanes write all code for FIX37

Owner directive, for the FIX37 wave (the beta.31 review) and until the owner says otherwise.

- **All code goes to OpenCode `opencode-go/deepseek-v4.1-flash` (high), UI included.** This amends the 16 October split, where the Director wrote UI. The Director writes the briefs, reviews every diff, verifies the result (gates on `main`, browser preview) and sends work back until it is right; it does not write production code or tests itself.
- **Several lanes may run at once**, one worktree and one Cargo target each, with briefs that keep their files apart where possible. Lanes never run `git commit`; the Director merges, gates, commits and releases.
- Everything else in the amendments below stands.

# Amendment (16 October 2026): two lanes only

Owner directive; this amends the 12 October lanes below where they differ.

- **UI/UX** (components, styles, copy, motion, island/companion, settings screens, onboarding, UI tests) is done by the Director (Claude), following `docs/design/design-system.md` and `docs/design/product.md`.
- **Everything backend that does not touch UI** (Rust daemon, adapters, storage, speech, `src-tauri` native code, schema, non-visual TypeScript, backend tests) is done by OpenCode `opencode-go/deepseek-v4.1-flash` at high effort, one git worktree per package, from a written spec. The lane never runs `git commit`.
- **No third lane.** The `impl-b` (Cursor) second opinion is not used: the Director's review of every backend diff plus the full gates, run on the merged result in the main checkout, stand in for it. Codex `impl` is not used unless the owner assigns it again.

# Delegation pipeline (from 1 October 2026, evening)

This section supersedes the older **Resume** and **User's current working arrangement** sections below; their text remains as history. The Director is the orchestrating Claude session acting as CTO. The Director directs and reviews every diff and never writes production code. Implementer lane `impl` is Codex `gpt-6-luna` at high effort. Implementer lane `impl-b` is Cursor `grok-4.7-high`, invoked through the `cursor-delegate` skill for bake-offs. QA lane `qa` is OpenCode `opencode-go/deepseek-v4.1-flash` and reports to the Director only. Cursor runs MUST go through `scripts/run-cursor-delegate.ps1` from PowerShell; it isolates Cursor from third-party hooks in `~/.claude/settings.json` and strips the Store PowerShell from PATH. Never edit the user's hooks or settings. other tools and other third-party harnesses are not part of this pipeline. Backend work is RESUMED according to [docs/plans/e2e-plan-v2.md](docs/plans/e2e-plan-v2.md). Implementers never run `git commit`; the Director commits after review and gates. The invariants in **Scope and invariants** below remain in force.

## Resume — 1 October 2026, evening (superseded by Delegation pipeline above)

The user explicitly resumed work after the 20:37 stop. Finish the UI first: the main shell should follow a chat-style layout while keeping Retinue's plan (agents, sessions, usage, permissions, companion). Companion blobs must match the island's animation and face language on a circle, and the same face is used in the chat. Backend expansion stays paused. The older "coordinator must not touch code" arrangement applied to the Luna lanes; this resume is direct UI work unless the user says otherwise.

Status at 22:30: the character engine, companion island and chat-style main shell are implemented and pass typecheck/tests/build; native-window verification and per-blob model/effort/speed (needs daemon support) remain. See the top section of `docs/operations/session-handoff.md`.

Read `docs/operations/session-handoff.md` and `docs/operations/implementation-status.md` before resuming work. They describe an unfinished implementation; passing old checks is not current acceptance.

## User's current working arrangement (superseded by Delegation pipeline above)

- The coordinator/root is responsible for documentation and orchestration. The user explicitly instructed it to stop touching code, including small production fixes.
- Two Luna 6 agents at High effort implement the application; a third Luna 6 agent at High effort performs independent QA and reports directly to the implementers for corrections.
- Reuse existing live agents when available. Agent names/handles do not necessarily survive a new session. Do not create additional workers beyond the three authorized lanes.
- The current priority is UI behavior and polish. Backend work is paused at its recorded checkpoint; the full plan remains required after the UI checkpoint.
- Computer Use and browser UI interaction testing are deferred until the end. Source review, deterministic tests and builds may continue.
- Preserve the running inspection app and its data. Do not restart it, terminate processes or overwrite locked sidecars as a side effect of a check. Coordinate an explicit runnable checkpoint first.

## Ownership

- Desktop implementer: App/styles, shell FSM/layout, native Tauri windows and commands.
- Character implementer: BlobCanvas, motion helpers, original opt-in sound module and character/mounted lifecycle tests; backend implementation remains its later lane.
- At the 19:07 checkpoint, that implementer also owns a separate native file-inspection test module, coordinated with desktop. Desktop alone registers the module or edits native production source.
- QA (amended): reports to the Director; the Director routes production corrections to the `impl` lane.
- The 19:55 UI continuation permits DOM-mounted React unit tests while Computer Use/browser/native interaction remains deferred. QA coordinated a one-time test-only `happy-dom` dependency/lockfile addition and then released those files; coordinate any subsequent dependency edit with both implementers.
- Coordinator: handoff, status/checklist and documentation index. Avoid concurrent edits to an implementer's source-provenance document.
