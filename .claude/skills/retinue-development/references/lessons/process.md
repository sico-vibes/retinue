# Lessons: Process, lanes and the skill

How work is split and run: lanes, pipelines, owner directions and this skill itself. Part of the living log indexed in [../lessons.md](../lessons.md).

## 2026-12-30 · Process · A test that races a short limit fails only in a full run

- **Symptom:** `project_share_tests::a_link_clones_on_the_other_machine_and_reads_its_progress` failed once in a full run at `machine.clone.status` and passed alone. It polled every 25 ms, while the gateway's token bucket allows 20 requests a second (burst 40); a clone slowed by the full suite outlasted the burst and the status call came back `rate_limited`.
- **Fix:** ask at a pace the limit allows (100 ms, half the sustained rate) and let the test watch for the state itself with a generous time limit. Do not raise the gateway's limit to make a test pass; the next test with the same shape fails the same way.

## 2026-12-14 · Process · `gh pr merge` does not wait for green: read the checks first

- **What:** #59 was merged with `daemonTests` and `linux` failing; `main` has no branch protection, so `gh pr merge` merged a red PR. The failure was `spawn_window_tests` (four test `git` spawns in `worktree_projects.rs` without `hide_std_window`), fixed in the next PR.
- **Avoid:** before every merge, run `gh pr checks <n>` and merge only when every GitHub Actions job is `pass` or `skipping`. A Vercel status of "Account is blocked" is the disconnected hosting app, not a repository gate; this tree has no Vercel deploy config. A background `--watch` ending with exit 0 says the run finished, not that it passed. A lane's new spawns, test helpers included, go through `retinue_process::hide_std_window`/`hide_window` or a test helper that does.

## 2026-12-13 · Process · Function tests test Retinue, not the model; and keep the machine load low
- The owner: the edge-case tests "shouldn't be related to the AI reply… test each function". `docs/research/edge-cases-2026-12-13/functions.md` holds 42 function cases (state reads, conversation life, plans and worktrees, bots and approvals, refusals). Each run uses a trigger like "Reply with the word OK." and checks Retinue's fields and timings, never the answer. Results are in `fn-results-1..5.md`.
- The owner's PC crashed under five parallel runners. Run one MCP runner at a time (a cheap model is enough), cap vitest with `--maxWorkers`, and run cargo with `-j 4`. A test that times out only under full-suite load (App.agent at 5.1s) passes alone, so rerun it alone before calling it a bug.

## 2026-12-13 · Process · Releasing with an unsigned installer, and merging a long PR queue

- **Unsigned installer:** the Release build's installer is `NotSigned` until SignPath is set up, so `-SignedInstaller` refuses it outside a dry run. Use `-SkipBuild -BundleDir <win> -LinuxBundleDir <linux>`: pack the AppImage with `node scripts/linux-release.mjs pack-appimage <AppImage> --out <AppImage>.tar.gz`, then make both `.sig` files with `npx tauri signer sign --app-version <v>` in a child `pwsh` that loads `~/.retinue-release/updater.key` and `updater.pass` into its own environment and prints nothing. With both `.sig` files present, the script needs no Tauri CLI and the dry run writes no placeholder.
- **Branch check:** the script refuses unless the checkout is on `main` and clean. A worktree cannot check out `main` while the main checkout has it, so fast-forward the clean main checkout (`git merge --ff-only origin/main`) and run the script there.
- **A queue of PRs:** every merge makes the others conflict on `docs/library/catalog.json` (and often a `lessons/*.md`). Merge main in, take either side of the generated file, drop the conflict-marker lines in lessons (both entries stay), commit, then rebuild the library (it reads committed files only), commit and push. Merge one PR at a time as each turns green.
- **A key-shaped value in an earlier commit:** gitleaks scans every commit in the PR range, so fixing the value in a later commit is not enough, and the allowlist is not ours to widen. Re-open the change as one squashed commit on a fresh branch and close the old PR with a pointer.

Newest first. One entry per lesson: date, area, symptom, root cause with evidence, fix, how to avoid it. Before adding, search this folder (`grep -rn <word> references/lessons/`); if an entry covers the topic, update it. Remove entries that stop being true (the history stays in `docs/history/`).

## 2026-12-12 · Process · Landing a chain of squashed rebase branches, watching lanes, and the telemetry receiver

- **The merge chain (PRs #19–#36):** Grey's `rebase/<n>` branches were squashed, so a PR branch could not fast-forward to them. Per PR, in a scratch worktree: check out the PR head, `git merge --no-ff origin/main`, resolve each conflict by taking `rebase/<n>`'s version (the docs library takes either side), diff against `rebase/<n>` excluding `docs/library` and `docs/DOCUMENTATION.html` (it must be empty), run `npm run docs:build` and `docs:check` and commit "Rebuild the documentation library", push normally, wait for CI, merge. Never force-push. A PR merged later always needs `origin/main` merged in again, because GitHub refuses a branch behind a protected base.
- **Two lessons files conflict on every parallel merge.** Both sides add a newest entry at the top. Keep both: drop only the three marker lines. `lessons/*.md` is CRLF, so a regex on `\n` misses the markers; delete the marker lines by line, not by pattern.
- **Watch the lanes, or they finish unseen.** A lane that ends while the Director is busy elsewhere (a VPS deploy, a CI watch) sat done for an hour twice on 12 December. `list_conversations` can still show `running` after a turn ended: trust `get_status.runningTurns` and `read_conversation`'s last message. After every other task, read each lane's last message.
- **The telemetry receiver on a Supabase CLI stack (`muzan-vps`):** the CLI's edge runtime serves only the functions in `supabase/config.toml` when the stack started (its router answers `Function not found` otherwise), so a new function needs `[functions.<name>]` with `verify_jwt = false` and a full `supabase stop` and `supabase start`. Restarting the edge container is not enough. A project on the new keys passes `SUPABASE_ANON_KEY` as the legacy JWT and the `sb_publishable_` key in `SUPABASE_PUBLISHABLE_KEYS`; check the key against both. `supabase start` can fail on slow analytics and vector health checks and stop everything; `--ignore-health-check` brings it back, and they turn healthy minutes later.

## 2026-12-11 · Process · Cloning eight agent desktops for prior-art research: two traps

- **Where the catalogue lives:** `docs/research/prior-art/` (README, one file per area, `ui-libraries.md`, `projects.md`). The owner's 11 December 2026 rule (PR #36) makes “look at how other open-source agent environments already do it” a step before building; that folder is the standing answer, so read the area file before improvising.
- **Trap 1 — sparse checkout hangs on a huge repository.** `git clone --depth 1 --filter=blob:none --sparse <url>` then `git sparse-checkout set …` sat for ten minutes on Orca (4.7 GB) with no progress after “Updating files: 100% (18/18)”. Use `--no-checkout` and run `git checkout` after `sparse-checkout set`; the same clone then takes a couple of minutes.
- **Trap 2 — Windows path length.** `git clone` of Superset failed with `fatal: cannot create directory at 'apps/desktop/src/renderer/components/…/badgeTextTone': Filename too long`. Set `git config --global core.longpaths true` first, or the clone is useless (Superset is left out of the catalogue for now).
- **Clones stay outside the repository** (`%LOCALAPPDATA%\Retinue\scratch\<session>\prior-art\repos`); they are shallow, sparse and disposable, and no licence text from them is vendored. Always record the commit and licence in the catalogue so a later reader can re-clone the same tree.


## 2026-12-04 · Process · TEMP form decides which tests fail: path tests need the long form, clone tests the short one

- With `TEMP` in the 8.3 form (`C:\USERS\SICOVI~1\...`), the repository/worktree path tests fail on `left != right`. With the long form (`C:\Users\Sico Vibes\...`), the six clone tests (`phase3_tests` clone_*, `project_share_tests` clone tests) fail with "That doesn't look like a repository address." because their source repository path contains a space. Neither is a code failure. Run the full suite with the long form and re-run `cargo test -p retinue-daemon -- clone` with the default short form; both must pass.

## 2026-12-04 · Process · Two Rust builds at most, Antigravity lanes that keep building, and the 8.3 TEMP path

- **Memory:** the laptop has 15 GB. Three `retinued` test builds plus the running app crashed Retinue; two at `-j 4` fit. Before starting a build, list `cargo.exe` processes and their parents (an `agy.EXE` or `opencode.exe` parent is a lane): Antigravity lanes report "turn ended" and keep running clippy in the background, so a lane that "finished" may still hold a build slot.
- **Lane gates:** Wu (Antigravity) lanes end their turn before their gates finish, so their reports rarely contain results. Faster: review the diff, apply the patch to main (`git diff <base> --binary`, `git apply --check` first) and run the gates once there, where `target` is warm; give lanes a "write code, do not run cargo" brief when build slots are full.
- **TEMP:** a shell whose `TEMP` is the 8.3 form (`C:\USERS\SICOVI~1\...`, as the Claude Code scratchpad sets it) makes the repository/worktree path tests fail on `left != right` paths. Run `cargo test` with `TEMP`/`TMP` set to the long path before treating those as real failures.

## 2026-11-29 · Skill · Two references had been doubled

- **Symptom:** `lessons.md` held 126 sections twice and `verification.md` repeated its whole body; edits went to one copy, so the twins disagreed.
- **Cause:** a merge concatenated both sides of the file (the second half began with a second `# Verification` header).
- **Fix:** removed the later copies, carrying over the few lines only they had (29 November 2026). **Avoid:** after merging a skill file, check `grep "^## " <file> | sort | uniq -d` is empty.

## 2026-11-16 · Pipeline · Iris (Codex) can generate images but often can't save them into the repo

- **Symptom:** asked through the Retinue MCP to save WebP wallpapers into `apps/desktop/public/background`, one Iris conversation saved them and two said the only shell was a cloud container without the project folder.
- **Where they are:** Codex keeps every generated image as a PNG in `%USERPROFILE%\.codex\generated_images\<thread id>\exec-<id>.png`, named as in the conversation's "Generated an image" notice. Ask the bot for a table mapping each `exec-….png` to its target name, then convert yourself. No converter is installed; `python -m pip install --target <scratchpad>\pylib pillow` works.
- **Check the files, not the report:** Iris said she had replaced `anime-1..5` with character art, but the files were still the first landscapes, and her two hand fixes were rejected by the owner. Build a contact sheet with Pillow and look before you accept a set.
- **Art direction:** say "character as the bold subject, large in frame" when the owner wants character art; "a figure in a landscape" gives tiny figures. Steer with a written description of reference images and keep characters original.

## 2026-11-14: too many OpenCode lanes at once

- **Symptom:** three Ada turns ended at the same minute with "The provider reported a turn error" / `OpenCode prompt failed: Internal error: OpenCode server is unavailable`, and no report; another ended "completed" with no closing message.
- **Cause:** seven OpenCode conversations at once, each running `cargo build`/`cargo test` of the daemon in its own worktree (its own target), on one PC.
- **Fix:** keep about three to five OpenCode lanes at once. Resume a failed one in a **new** conversation told to work only in the old worktree's path (`git status`/`git diff` there first): continuing the long conversation failed with the 45-second start timeout. Check `turn_metrics` (`outcome`, `failureClass`) before trusting "done".

## 2026-11-13 · Lanes · Eight backend lanes at once: what merging them took

Eight backend lanes ran in parallel in the in-app backend bot, one git worktree each (12 November 2026). What mattered:

- **Retinue runs four bots at once by default** (`concurrency.botsAtOnce`, 1 to 16, the owner's setting). A message past the limit is refused with "this one will start when one finishes" and is **not** queued: the conversation is created empty. Ask the owner to raise the limit, or send again when a slot frees.
- **Two of eight lanes ended with "tests are running, I'll report" and no report.** Their work was complete in the worktree. Read the diff; do not wait for the message.
- **Lanes edit shared files.** Six touched `main.rs` and all touched `docs/ipc-contract.md`. Merge by exporting each lane's diff (`git add -N` its new files first) and applying them in turn with `git apply --3way` in one integration worktree that already has a warm `target`. Almost every conflict was two lanes adding beside each other (keep both); the real one was two lanes each asserting the other's provider could not steer.
- **A lane's tests can contradict another lane's feature.** After merging, one test still used Claude as "an agent that cannot steer". Run the merged suite, not each lane's.
- **Lanes drift outside the brief** (skill files, generated docs, bridge files). Export only the paths the brief allowed.

## 2026-11-09 · Rebrand · Retinue starts from a clean history; the old names are gone

The product is Retinue. On 9 November 2026 the owner archived the old history as the branch `archive/pre-retinue`, renamed the GitHub repository to `sico-vibes/retinue` and restarted `main` from one clean commit. Nothing in `main` names the earlier products any more.

- The data migration was removed, with the owner's consent: the desktop module that moved old folders, identifiers, the database file and autostart, the browser-cache key migration, and the old look ids in storage and backup import. A machine still on an old beta moves its data once with a script kept outside the repository, or starts fresh.
- Cloud dictation's `originator` header is now `retinue`. That value is unverified against the live endpoint; if transcription starts failing with a challenge, check this first.
- **To avoid:** reintroducing an old name in code, docs or tests. The release-name history lives only in `archive/pre-retinue`.

## 2026-10-31 · Phase 8: sub-bots, what to remember

- **`hidden` isn't enough to keep a sub-bot off a screen.** The sidebar, phone and companion respect `hidden`, but automations, memory, "Ask several bots", settings, search and the archived list didn't. Any new screen that offers bots as a choice must leave out `parentAgentId`.
- **Don't show a tool's title to a phone.** `doingNow` is a running tool's title, which can hold a command or a path. The `read` field watcher doesn't catch that, so `subbot.list` drops it by name. Check what a "why" in `tiers.json` claims against the real result.
- **The activity setting hid the thing the owner asked to see.** Experimental Agent activity is off by default, so nested steps alone would have stayed invisible. `isSubagentItem` rows always show. Check a feature with default settings, not only with the flag that shows it.
- **`buildConversationItems` copies named fields at the end.** A new field on `ConversationItem` is silently lost unless it's added to that last `map`.
- **Claude's `Agent` output starts with lines for the model, not the reader** ("Async agent launched successfully…", `agentId:`). `subagentOutput` removes them for display only.
- **"haiku" prefers the parent's provider,** so an OpenCode Go bot gets `opencode-go/claude-haiku-5-5`. Use the full id, `claude-haiku-5-5`, to reach Claude Code. This is the rule, not a bug.
- **`taskkill /T` isn't atomic.** It killed `ping` first, and the parent `cmd` ran the script's next step before its own turn, so Stop could let one more setup step through (`stopping_a_turn_stops_its_setup_script` under load, which had looked flaky). Setup scripts and submodule updates now run in `retinue_process::ProcessTree`, a job from the first instruction. Anything a setup script leaves running also stops when the script ends. `project_clone.rs` and `worktree_attach.rs` still use `taskkill`, which is fine for a single git command but not for a chained script.
- **`target\debug\incremental` reached 100.8 GB** and left D with 5 GB. It's only a compile cache: `rmdir` it when D runs low, and keep `deps`.
- **Fix a CI failure on the tool's real path.** The runner's temp folder is `RUNNER~1`, git reports the long name, and text comparison called live copies abandoned. `worktree_cleanup::key` now resolves the real name, and CI sets `TEMP` to `RUNNER_TEMP`.

## 2026-10-31 · Phase 3: git and review

- **An action that destroys two things must check the first really happened before the second.** `worktree.removeAbandoned` deleted the branch after a failed removal, losing the only handle on those commits. The unit tests all passed, and only the live smoke showed it, because a real coding agent held the folder open. Test a failed removal by holding a file with `share_mode(0)`.
- **On Windows, `git worktree remove --force` deletes the files and then fails on the empty folder while a process has it as its working folder,** and each OpenCode process's working folder is its first conversation's. So git's failure doesn't mean the copy survived, and retries keep failing. Check whether the folder is empty, then `git worktree prune`. Only a folder with files left counts as not removed.
- **A safety rule built on a list fails open when the list can't be read.** `session_list(...).unwrap_or_default()` would have made every live conversation's copy look abandoned. Return nothing when the source can't be read, not an empty list that means "nothing is using this".
- **An archived conversation can still have a running turn,** so archived alone doesn't mean its folder is free.
- **When the base branch is unknown, the default branch looks like any other.** A clone with no `refs/remotes/origin/HEAD` passed every check on `main` and would have pushed it before `gh` refused. Ask `gh repo view` for the default, and refuse `main`, `master`, `trunk` and `develop` when nothing knows.
- **Old and new line numbers overlap in a diff.** A comment placed by number alone showed up on two lines. Keep which side it belongs to.
- **A refusal test must not hold a URL the validator could rescue.** `project.clone` trimmed before checking, so a refusal case with a leading space became a real network clone. Validate the exact bytes sent, and treat a stray space as a refusal.
- **A clone URL's host can read as an option:** `ssh://-oProxyCommand=...`. Refuse a host starting with a dash, on top of git's own check.
- **`Path::canonicalize()` gives `\\?\C:\...` on Windows, and git refuses that as a clone or worktree target.** Don't canonicalise temp folders in tests.
- **Walking many repositories must not spawn git per repository.** It blew a 10-second budget under load. Read `.git/HEAD` directly, following `gitdir:` for a worktree.
- **Git pathspecs:** with the global `--literal-pathspecs`, `:(literal)path` is taken literally and matches nothing, so use one or the other. In `git rev-list --remotes`, `--exclude=` globs are relative to `refs/remotes/`.
- **A `gh` stub on Windows is a `.cmd`,** so keep its arguments free of `&`, `|` and `%`.
- **A multi-line anchor in a patch script fails on CRLF files,** and a script that fails halfway has already applied its first edits. Match each file's line ending, and don't rerun an edit that landed.
- **Running the UI tests during two cargo builds failed 66 mounted tests by timeout;** the same files pass alone. Run them again when the lanes finish before looking for a bug.
- **Lanes fill D quickly:** each worktree's `target` is 12 to 16 GB, and D reached 1.9 GB free, which made a lane stop with `no space on device`. Delete the `target` of a lane once it's merged, rather than waiting for the release cleanup.

## 2026-10-31 · Phase 2: images from any path, and the OpenCode timer

- **Read the tool before trusting the plan.** The plan said to parse "Saved image: <file>" from OpenCode's tool result. OpenCode 2.2.2's npm binary holds its JavaScript as plain text, and it shows the tool returns at once, before the image exists, with a path that has no extension. A plan's description of a third-party tool is a guess until it is read.
- **OpenCode's ACP shapes:** the tool's name is only in the started `tool_call`, in `title`. The finished `tool_call_update` has no name or title, only `rawOutput.metadata {path, model, jobID}`. `path` is the stem. The completion notice has no producer in the ACP layer of 2.2.2, so the daemon watches for the file itself.
- **A title can be forged.** A shell call's title comes from the model, so a bot can title one `experimental_image_generate`. Refuse `kind:"execute"`, read only the exact structured field, and never search or parse output. A notice may finish a known call but never create a record.
- **`session.changed` doesn't update messages.** It merges summary fields and keeps the old message list (`types.ts`). To change a message in place, emit `message.completed` with its `messageId`: the client replaces the row with that id.
- **The client's turn-and-role fallback would merge notices.** Streamed text finds its row by turn and role, so a notice with a turn id could overwrite another notice from that turn. Notices now only match their own id, and notices are stored with no turn.
- **When a provider sends both a saved file and the bytes, the saved file wins.** Otherwise every image is written twice. The bytes are only the fallback, and they never reach a tool row, event or log.
- **Failure text is provider text.** Redact it and strip absolute paths before it goes in `meta` or a message, or a path reaches a phone.
- **Don't cancel on a "busy" refusal.** Sending `session/cancel` whenever a prompt fails would stop the running turn the refusal is about, while telling the owner to wait for it.
- **A test hook that changes a process-wide value needs its tests run one at a time.** Set it after the session is open, so only the call under test feels it. `applyEvent` drops a repeated sequence number, so reducer tests need increasing ones.
- **`explorer /select,` needs two arguments and backslashes:** `.arg("/select,").arg(path)`. Not yet seen opening a window in the real app.
- **`.media-image button` styles every button inside the figure.** New buttons in there need two classes to win.
- **The browser pane denies all clipboard writes, even `writeText`.** Copy can only be proven in the real app.
- **Keep an OpenCode lane's turns short while the installed app has the 30-minute limit.** Asking Gogo to report after each chunk also made review easier: each chunk's mistakes were caught before the next built on them.

## 2026-10-30 · Phase 1: modes, overrides, the sign-in read, and two lanes in parallel

- **Widening a CHECK on `agents` means rebuilding from the table's own stored SQL** (`ensure_agent_accept_edits`): it has gained columns since version 9, so a fixed column list would lose data. Change the CHECK text in the old migration SQL too, so fresh databases skip the rebuild and its backup. A CHECK it doesn't recognise returns `Ok`: opening the app matters more than one new mode. A failed backup or rebuild still returns an error.
- **Test a table rebuild on a copy of the real database before shipping**, made with SQLite's backup API so it is consistent while the app runs. Compare rows, columns, indexes, conversations, messages and settings, and run a second open to prove no second backup.
- **OpenCode's `session/prompt` had a hard 30-minute limit** (`retinue-adapter-acp/src/lib.rs`). A long turn was marked failed with "OpenCode prompt failed" while OpenCode kept working, unseen, and the next message failed in seconds because OpenCode was still busy. When a bot's status and its processes disagree, check the processes: `durationMs` close to a round number points at a timer.
- **A permission test's later "ask" cases are weak.** A pending card parks the conversation in `waiting_permission`, so later requests in the same test aren't judged by the mode. Put it back to `working` between requests.
- **Keep the project id computed ahead of `exec_options_for_session` in `new_session`,** or the project's mode applies later than launch and Claude and Codex relaunch on the first turn.
- **A default of `bypass` needs a safe fallback everywhere it is read.** The permission arm fell back to the stored default when options couldn't be read, which would have approved everything. It now falls back to `ask`.
- **Project data that is code or widens permissions must be closed at every outlet:** storage's plain `project_update` refuses `overrides`, redaction drops the key by name, project events aren't sent to devices, and backups don't carry projects.
- **On Windows, killing `cmd.exe` leaves what it started running.** Keep the child alive until `taskkill /T /F /PID` has run. Dropping it first means taskkill finds nothing and the tree survives.
- **An opt-in read must be gated where the file is opened, and tested by proving the read never ran:** an injected fetch whose counter stays 0 with the switch off and reaches 1 with it on, or the test passes on a gate that never polls. Never point a test at the real `USERPROFILE`.
- **Turning an experiment's default on breaks tests that assumed off,** spread across files. Set the switch explicitly in each one, and run the full gate rather than a filtered one. With `autoRetry` off, `after_failed_turn` returns before recording any decision.
- **No setting key has ever been renamed** (scanned 30 October 2026: every revision of `main.rs`, storage `lib.rs` and the UI's settings writes). `SETTING_SHIMS` starts empty. Repeat the scan before assuming a rename exists.
- **The bash tool can turn a typed backslash-zero into a real NUL byte,** and it did in `lib.rs`. Build such text with `chr(92)` in a script, and check `lib.rs` still has exactly one NUL. The Read tool refuses that whole file, so read it with `grep -a` or PowerShell.
- **Two lanes merged cleanly when their files were kept apart in the brief.** The one conflict was the long `validation_key` line in `settings.set`, where both lanes added to the same statement. Merge the finished lane first, and hold an unfinished fix back with `git diff -- . ':(exclude)<path>'` when its files are separate.

## 2026-10-30 · Lanes · Working with an in-app bot through the MCP

- **`.blob-dialog` wins over a new dialog's width.** `blobPage.css` loads late and sets `width: min(440px, …)`, so a one-class rule such as `.report-problem { width: … }` silently loses, and a row of buttons wraps. Write `.blob-dialog.report-problem`. Measure with `getBoundingClientRect` when a dialog looks narrow: the preview's viewport is 1280 wide even though screenshots are scaled to 800.
- **The browser pane can show a stale frame while it is hidden.** A screenshot straight after an action may predate it, and hidden pages run on slow timers, so a click at old coordinates can miss. Check state through the DOM, or wait and take the screenshot again, before calling something a bug.
- **A lane's stub tests can't prove a real agent reads context.** For a change to what the agent receives, run a throwaway daemon with its own `RETINUE_DB_PATH` and a real OpenCode free model, and plant a code word only the new path can deliver (`.retinue.json`, a note on a reply). Remove `RETINUE_HOOK_BRIDGE` and `RETINUE_REMOTE_WEB_DIR` from its environment.
- **`gh.available` only means the command runs.** Offer GitHub actions only when `login` is set too.
- **A bot's worktree folder can stay locked after its turn.** `git worktree remove --force` emptied and unregistered Sona's worktree but reported "Permission denied" on the folder itself, and no process named it on its command line. Leave the empty folder for the owner; don't kill processes to free it.
- **Check before deleting a lane worktree that holds uncommitted work.** A bot's changes stay uncommitted, so its branch shows nothing. Compare each `git status` file with `main` (ignore line endings), and check its branch has no commits of its own.
- **Stopping a Claude bot:** steering is unavailable, so use `stop_turn` then `send_message`. A message sent at once can fail with "Claude process exited" while the old process shuts down; send it again.
- **A new MCP tool needs a new session.** A connected Claude Code session keeps the tool list from when it connected. Until it reconnects, drive the bridge over stdio (`retinue-mcp.exe mcp-server --endpoint <file>`).
- **A brief must define explicit null for every optional parameter.** Phase 1A's `projectId` left it open: the front end sent null for "No project" and the daemon read it as omitted. Both sides' tests passed, and only reading the diff against the UI caught it.

## 2026-10-30 · Lanes · An in-app backend bot cannot build in Auto approval mode

Symptom: Sona (Claude Sonnet 5.5, medium, approval mode Auto), the Phase 1A backend lane, resumed on its own when its usage window reopened, then stopped: every `cargo` command, even `cargo --version`, came back "This command requires approval". It changed nothing, so Retinue removed its empty worktree at the end of the turn (the folder stays, empty; the `retinue/…` branch stays). Cause: Claude Code's auto mode refuses commands it cannot classify, and a headless bot has no one to ask. Fix/avoid: before giving a bot a build-and-test task, set its approval mode to **Ask** (the Director answers the cards with the MCP `answer_approval`, operator tier) or **Full access** in its worktree; the MCP cannot change a bot's mode, so the owner does it. A usage-limit pause resumes by itself (`watchdog_continuation`, "Continue where you left off"), so no message is needed after the reset. Phase 1A front end: project tags moved from the old sidebar group headers into the conversations panel's project menu (`TagEditor` is exported from `TeamSidebar.tsx`), tested in `ConversationsPanel.projects.mounted.test.tsx`.

## 2026-10-27 · Model switching, idempotent sends, assignments and restart truth (T7 wave, uncommitted, in `main`; no tests were run)
- **A model change always threw away the provider session, though all three adapters switch models in-session.** `update_session_model` cleared the provider id and demanded `confirmModelChange` for every provider, but Codex sends `model` in every `turn/start`, Claude's `prompt()` restarts with `--resume` and the new `--model` (effort changes already travel that way), and ACP/OpenCode selects the model config option before each prompt. Fix: `AgentAdapter::model_switch()` (`ModelSwitch::KeepsSession | NewSession`, default `NewSession`; opencode is `AcpAdapter`, so it inherits ACP) and `session.model.plan` (read-only; `continuity` kept / recap / none plus one provider-specific sentence). The composer asks the plan first and only confirms a `recap`. The lock write and the provider-id clear are one transaction (`session_apply_model_change`), and `expectedModel` refuses a stale choice. Not run against a live provider: the claim rests on reading those code paths. **Avoid:** never add a provider to `KeepsSession` without a `file:line` proof that its next prompt carries the model into the same provider session.
- **The composer's "model saved" could be an error.** `session.model.update` succeeded, then the bot-default write (`agent.update`) threw, and the catch reported a failure while the conversation had changed. The conversation result is shown first now and the default write is best effort with its own message.
- **Retry of an unclear send could duplicate a message.** `session.prompt` and `session.queue.add` accept `clientMessageId` (8 to 80 of `[A-Za-z0-9_-]`, stored in `meta.clientMessageId` / queue params, indexed); a replay returns `deduplicated:true`, different text under one id is `conflict`. The UI makes the id once per message (`newClientMessageId`, `busySend.ts`) and keeps it in the pending row, so Retry reuses it. `session.steer` is deliberately not idempotent.
- **Review caught a swallowed failure in the unmerged t6 patch.** Its top-of-`after_turn` guard returned `Waiting` whenever any other turn of the conversation was live, so a failing assignment A was dropped when assignment B's brief (or a retry) had just started, and the Manager never heard. Narrowed to "the live turn is the answer to this assignment's own question" (`answer_continues_row`). **Avoid:** a guard that suppresses a turn ending must name the exact turn it is waiting for.
- **Questions and assignments are keyed per assignment, never per conversation.** Native provider question cards are linked to their assignment and wake the Manager too (they had no wake at all); a card stuck `resolving` ages out (`resolvingAt`, 2 minutes); an answer that can no longer start a turn releases its hold; `retry_dropped` finds the row through every turn the assignment used (`turn_ids`); duplicate `message_blob` calls in one Manager turn are one assignment (`dedupe_key`, unique partial index); `queueReason` (`busy` or `slots`) says why a brief waits; cancel of a queued or ended assignment now relays its reply, and a restart that interrupts one leaves a content-free note. Both gaps noted here at first (wake lost across a restart, non-atomic cancel) were closed in round 2, below.
- **Boot recovery expired answerable cards and told nobody.** It expired every pending card, including `mcp:` questions and `proposal:` cards that are answered in the daemon, and emitted no event, so a live window kept a dead card. It now closes only native cards, emits `permission.resolved` with `reason:"daemon_restarted"` and writes one note per conversation. A session left `retrying` with no retry item goes to `idle`; automation sessions no longer get `continuation_pending`. A queued send that was `sending` at the crash is `failed` with `ambiguous:true`; resending or editing it needs `confirmResend:true`. Keep `recover_after_restart() -> Vec<String>` (a storage test compares it).
- **Hot reads.** Added `app_events(event_type,sequence)`, `messages(session_id,role)`, `projects(path)`, `permission_requests` on `delegationId` and `delegations(side_session_id,side_turn_id)`; `session_brief` replaces `session_detail` where only the link, provider or bot is read (queue calls, retry, `team::after_turn`). `app.snapshot` still ships every message of every conversation; that needs a lazy per-conversation load in the window.
- **Process.** The default `tsc -p apps/desktop` includes test files; for a no-tests rule use an untracked `apps/desktop/tsconfig.prod.tmp.json` (extends the real one, `types: ["node","vite/client"]`, excludes `*.test.ts(x)`) and remove it after. `crates/retinue-storage/src/lib.rs` contains NUL bytes: `grep -a`, edit it with a binary-safe script, and expect `git apply` to treat it as binary text. Combine lane patches in one worktree and `cargo check` there before touching the dirty main checkout (lane-only diff: `git diff <base.tree> <res.tree>`). One storage test is now stale on purpose (see `docs/history/t7/REPORT.md`).

- **Queued send recovery (2026-10-27):** each new queue item stores a stable `sendId` before delivery; restart reconciliation uses its message and turn evidence. Older claimed rows lacking `sendId` remain ambiguous, even if they contain a `clientMessageId`, because the old sender did not forward it. `send_now` reports send errors rather than claiming success; a changed failed message gets a fresh ID. No runtime verification was performed.

## 2026-10-27 · Round 2: durable wake, checked cancel, ambiguous sends, exhausted limits, pause (T7, uncommitted, in `main`; no tests were run)
- **The Manager wake is durable now.** `delegations.wake_state/wake_title/wake_kind` are written by the same conditional UPDATE that claims the wake; acked only after a real delivery (direct or the team-queue drain); `finish`, `question_resolved` and a skipped queued item drop it; boot (`offer_wake`) re-offers only for a running assignment, an existing non-archived Manager conversation and a still-pending card, deciding the died-before-ack case from the Manager's stored `blob_update` metadata by assignment and request IDs. The prompt path now persists that metadata; older messages without IDs may be re-offered after restart. **Avoid:** matching notification text conflates separate requests with identical titles.
- **Cancel by turn.** `cancel_session_turn_if(session, expected_turn)` checks the live turn inside the per-session gate (reservations need the same gate); `retry::cancel_pending` is session-wide, so it runs only after a match. Checked assignment cancellation holds the per-session gate while requesting the provider stop, with a bounded timeout; a timed-out stop remains unconfirmed. Native-provider timing and late interrupt handling remain unverified.
- **Delivery is unknown, not failed.** `session_prompt_impl` returns before the adapter is called (`run_turn` makes the one `adapter.prompt` call), so the only record is the turn's `data.delivery` (`acknowledged` from `PromptAccepted`, else `unknown`). A `clientMessageId` replay of a turn that ended unconfirmed returns `delivery_unknown` unless `confirmResend:true`; auto-retry declines such turns. The T7 round 1 replay used to answer `accepted` for a turn that had errored: that was wrong, fixed. Activation failures and cancels also read as unknown because nothing stored proves the adapter was not called.
- **Exhausted limits.** `watchdog_due_sessions` excludes `recovery_count>=3` and automation (the sweep ran a no-op query every second); `watchdog_settle_exhausted` is one conditional UPDATE to `idle` + `autoContinueExhausted`, spoken once by `retry::settle_exhausted`; `watchdog_reset` clears the flag.
- **Pause.** `delegation.paused` refuses only new Manager hand-offs (`team::delegate`); the owner-approved `assign_task` uses `delegate_approved` and is never blocked. **Avoid:** a pause or limit must never fail an approval the owner just gave.
- **Snapshot.** `app.snapshot` still returns every message; a summary mode needs the companion kept on full snapshots, a loaded-transcript carry-over in `refresh()` and `applyEvent` for unloaded sessions. See `docs/history/t7/REPORT-round2.md`.

## 2026-10-25 · Process · Tool-call quoting, CRLF files and `vitest --root`
- Backslashes are halved in the commands the tools receive (`'\\'` arrived as `'\'`; the FIX45 lane hit it again with `node` edit scripts, so use the Edit tool for any string with `\`), and a long heredoc with apostrophes fails. Write a script file with the Write tool (use `chr(92)` for a backslash) and run it. Most `apps/desktop` and daemon files are CRLF in the working tree, `crates/retinue-storage/src/lib.rs` is LF (git marks it binary); a Python text write turns LF into CRLF and rewrites the whole file. Read and write bytes and keep each file's endings (a small `sub(path, [(old, new, count)])` helper).
- Run vitest from `apps/desktop` (`npx vitest run <file>`). `--root apps/desktop` from the repository root fails with "Denied ID ...docs/releases/...?raw" for any test that mounts `App`.
- `FIX37.updateBadge.mounted.test.tsx` expects `v0.1.0-beta.36` and fails on `main` at `30c7b3d` too (the app is beta.37); the Director decides whether to fix it. `cargo clippy --workspace` also fails in the desktop crate on Rust 1.94 in code nobody touched (`speech.rs:79`, `run_worker`'s 8 arguments, `power.rs:222`, `lib.rs` argument counts); use `--exclude retinue-desktop` for a clean run.

## 2026-10-21 · Process · The Bash tool rejects long heredocs with apostrophes
- **Symptom:** a `cat > file <<'EOF'` heredoc that contained apostrophes failed with "unexpected EOF while looking for matching quote".
- **Root cause:** the Bash tool's parser mis-reads quotes inside long heredoc bodies.
- **Avoid:** write such files with the Write tool, or write a script file and run it. Do not rely on a long heredoc with quotes in it.

## 2026-10-20 · Owner direction · Two app themes only
Only Retinue and Stone remain. Remove retired look CSS and registrations, normalize old cached/database/backup selections to Retinue, and keep bot art independent. Do not delete saved bot-art ids as part of removing an app theme. Tests for removed themes are replaced by migration/rejection coverage. Service-worker tests must compare the precache against emitted files, not an arbitrary minimum count: deleting unused theme font chunks reduced the legitimate asset count.

## 2026-10-19 · Process · A piped gate hid a failure before a push
- **Symptom:** the Director ran `git merge ... && node scripts/docs-library.mjs check 2>&1 | tail -1 && ... && git push`; the check failed, but `main` was pushed anyway (`917f730`).
- **Root cause:** in a pipe, the exit status is the last command's (`tail`, which succeeds), so `&&` never saw the failure.
- **Avoid:** never pipe a gate through `tail`, `head` or `Select-Object` in a chain that ends in `git push`, a release or a merge. Run each gate on its own and check its exit code (`$LASTEXITCODE` in PowerShell, `$?` or `set -o pipefail` in bash) before the next step.

## 2026-10-19 · Process · A lane's root cause can be wrong while its fix works
FIX42's lane blamed "lazy CSS does not load in the WebView" (contradicted by Legacy's lazy CSS working for many betas). Always test the stated cause against evidence before recording it.

## 2026-10-19 · Lanes · OpenCode 2 flags
OpenCode 2.0 removed `--variant` and `--dir`; effort is `-m provider/model#high`, run from the worktree, add `--auto`. Old flags print help and exit 1. Upgrading OpenCode while a lane runs killed two runs (exit code 9).

## 2026-10-19 · Lanes · Codex sandbox limits
No network, no writes outside the workspace: npm installs fail, and Vite/Vitest cannot write their temp config through a `node_modules` junction (`EPERM`; use `--configLoader runner`). The Director installs packages and runs the full gates.

## 2026-10-31 · Phases 5 to 7 · What they taught

- **A per-bot environment is also a process key.** `options.env` is hashed into the shared-process key by the Codex and ACP adapters, and Claude spawns per session. So a per-bot variable must join `ExecOptions.env` at `main.rs`, not the child's inherited environment, or two bots silently share the first bot's process.
- **A provider's ACP flag isn't always the `acp` subcommand.** Gemini CLI and Qwen Code take `--acp`. `adapter_for` returns `None` for an unknown provider, so a provider that's listed but runs nothing fails there: check it first.
- **`codex app-server generate-json-schema` needs `--experimental`** to match what the adapter negotiates. `core.autocrlf` rewrites pinned JSON on checkout, hence `schema/.gitattributes`.
- **Who is signed in:** `claude auth status` is JSON. `codex login status` only says "Logged in using ChatGPT", so use the app server's `account/read`, skipping lines with no `id`. `opencode auth list` names no person, and its `label` is the credential kind. Never run `opencode auth export`: it prints secrets.
- **Web Push:** the `aes128gcm` additional data is empty (RFC 8188 section 2.1), not the header. `hkdf`'s `expand` appends the `0x01` counter itself. `serde_json::json!` sorts keys, so build VAPID segments by hand.
- **`.retinue.json` already had a field.** `instructions` shipped in beta.43, so new code must keep unknown keys when writing and accept a file with no `version`. Read the release notes for a file's history before writing a format for it.
- **OpenCode lanes share a process.** When one turn hit the installed app's 30-minute limit, the other OpenCode turns ended seconds later, with no error of their own. Their files were fine. Keep OpenCode turns short on any build before beta.44, and resend to all of them.
- **The app runs four bot conversations at once** (`concurrency.botsAtOnce`, 1 to 16, the owner's setting). A send over that returns an error saying it will start later, and it does not start. Check a lane really started.
- **A release script must stop on a failed test.** `release_b44` carried on after UI timeouts under load. They were harmless, but the script couldn't know that.
- **Tests that make real requests need a limit that survives a busy machine.** The everyday 10-second client limit failed handoff tests while lanes compiled. Use a long limit in tests, and don't count events exactly while a background loop runs.

## 2026-11-09 · Rebrand applied to main · What the merge taught

- **A lane that renames a whole tree must start from main's tip.** The rebrand lane started at the last pushed commit, ten commits behind main, so its diff could not be merged. What worked: rerun the lane's rule script (`scripts/rebrand.py`) on main, then apply only the lane's hand fixes. Get those by running the script on the lane's own base and diffing that against the lane's result.
- **"Leave image file names alone" left the old name in code.** The icon, tray and brand paths, and throwaway temp file names in tests, kept old names. A follow-up renamed every old-named image with `git mv` and rewrote references, full paths first and bare names second. A bare-name swap can point a path at the wrong folder (`assets/retinue-tile-dark-128.png` instead of `assets/brand/…`), so build every crate that does `include_bytes!` an image after such a pass.

## 2026-12-10 · Process · Reading T3 Code, and running lanes through the Retinue MCP

- A full clone of `pingdotgg/t3code` fails on Windows on long paths under `.repos/alchemy-effect/...`. Use a shallow clone, then `git sparse-checkout init --cone`, `git sparse-checkout set apps packages docs native` and `git checkout HEAD`.
- In T3 Code the UI is `apps/web/src` (shared by desktop and browser), the server is `apps/server`, providers are `packages/provider-*`, and the phone app is `apps/mobile` (React Native, not a PWA).
- T3 Code anchors: settings search targets each row (`components/settings/settingsLayout.tsx`); model visibility is `providerModelPreferences[instanceId].hiddenModels`; a settled turn folds behind `Worked for <duration>` (`components/chat/MessagesTimeline.logic.ts`).
- The phone PWA cannot start a conversation on its own host: `session.new` is `never` in `tiers.json`. Changing that is an owner tier decision.
- The Retinue MCP cuts lane worktrees from local `main`, which can be stale, so every brief starts with `git fetch origin` and `git merge --ff-only origin/main`. At most four bot turns run at once, and `steer` does not reach Antigravity bots, so queue a `send_message` instead.
- **Killing a Unix process group is not enough.** Claude Code starts each command in a group of its own. `ProcessTree` also ends descendants outside the group, read before the root dies, because an orphan can no longer be traced.
- **An AppImage changes the environment of everything it starts.** `retinue_process::appimage` removes its entries first thing in the daemon and on commands the shell starts. The daemon's own OpenSSL comes from a `lib` link beside its run copy, not from `LD_LIBRARY_PATH`.
