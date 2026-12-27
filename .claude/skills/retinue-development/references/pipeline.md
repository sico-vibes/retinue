# Pipeline: the Director, lanes, worktrees and releases

## Parallel bot conversations (owner, 14 November 2026)

"You don't need to queue... fire up multiple sessions with Ada... the default should be to fire up at least 3." Split backend work into independent batches and start each as its own Ada conversation (`send_message` with `newConversation: true, worktree: true`, about a minute apart for OpenCode), with research to Grey in parallel. Use one conversation only when the owner says so. Never queue a batch behind a busy conversation: the MCP cannot withdraw a queued message, so if one is queued by mistake, `steer` the running turn to skip it. Each brief names the files the other lanes own.

Last reviewed: 2026-10-22. The governing rules are the top amendments in `AGENTS.md`; this file is the practical how-to. When the owner changes the arrangement, update both.

## Wave 13 onwards: the Director does everything (owner, 28 October 2026)

The owner's words: "close opencode background service and do the job yourself". The Director (Claude) implements backend and UI in the main checkout, with no OpenCode lane and no lane worktree, then runs the gates and commits (no push unless asked). Until the owner says otherwise.

## T3 wave (owner, 26 October 2026)

Director UI in `D:\t3`; OpenCode `opencode-go/deepseek-v4.1-flash#high` lanes in `D:\t3p` (native terminal), `D:\t3d` (delegation, workspace), `D:\t3m` (media, checkpoints), each cut from `main` with the dirty baseline applied (see "Lane on a dirty tree"). **Owner rule for this wave: no application tests, no screenshots, no browser automation, no scratch probes, no `cargo test` or `cargo check --tests`, for every lane, overriding the repo gates.** Allowed: typecheck, `cargo check` of production targets, the production build, and source review. Lanes were told to leave tests untouched; briefs and reports are in `docs/history/t3/`. The isolated preview launcher (own Cargo target, database, app identifier `com.retinue.desktop.t3dev` and Vite ports 1440 to 1459) is `D:\t3\target\lane\run-t3dev.ps1`; it never touches a running Retinue.

## T7 wave (owner, 27 October 2026)

Same no-tests rule as the T3 wave (no test runs, no test edits, no screenshots, no probes, no `cargo check --tests`, no default `tsc -p apps/desktop`). Director UI in the main checkout; three OpenCode `opencode-go/deepseek-v4.1-flash#high` lanes cut from `main` with the dirty baseline in `D:/u1` (model switching and idempotent sends), `D:/u2` (assignments and questions, with the unmerged `D:/t6` patch applied first) and `D:/u3` (restart truth, ambiguous sends, hot reads). Briefs, reports and the review are in `docs/history/t7/`. The three lane patches were combined in `D:/u2`, `cargo check`ed there, then applied to the main checkout as one patch. Production-only checks: `npx tsc -p apps/desktop/tsconfig.prod.tmp.json --noEmit` (untracked temp config) and `npx vite build --outDir <temp>`. The running `D:/hz1` preview got the UI files by copy (they matched the baseline byte for byte); its daemon is the old one until it is rebuilt and restarted.

## Haze frosted glass (owner, 27 October 2026)

Same no-tests, no-screenshots, no-probes rule as the T3 wave. Native piece (`backdrop.rs`, Cargo, the `tauri.ts` bridge) by one OpenCode `opencode-go/deepseek-v4.1-flash#high` lane in `D:\hz1` (branch `haze/glass`, cut from `main` with the dirty baseline); the Director wrote the CSS, `ui/windowBackdrop.ts`, `main.tsx`, `index.html` and the docs, reviewed the diff and runs the dev window with `D:\hz1\target\lane\run-hzdev.ps1` (identifier `com.retinue.desktop.hzglass`, Vite ports 1470 to 1489, own Cargo target and database; never touches a running Retinue). Brief and report: `D:\hz1\target\lane\brief.md` and `report.md`. Nothing committed; the files are to be carried into the main checkout with the lane-on-a-dirty-tree method below.

## FIX43 (owner, 24 October 2026)

For the FIX43 wave the owner assigned all implementation to one Claude Sonnet 5.5 agent at high effort (a sub-agent with `model: sonnet`, `effort: high`), working in order in `D:x71`; the Director only briefs, reviews, gates, merges and commits. Brief: `D:x71\brief.md` (to be kept in `docs/history/fix-43/` when the wave lands). A worktree's own browser preview is a `.claude/launch.json` entry pointing Vite at the worktree on its own port (`fx71-preview`, 5175).

## Current arrangement (owner, 21 and 22 October 2026)

The owner resumed the product expansion on 21 October 2026 with three lanes, recorded in the 22 October amendment of `AGENTS.md`. It applies until the owner says otherwise.

- **Director** (Claude): all UI and UX. Reviews every diff, runs the gates, commits and pushes (the owner allowed pushes to `main` on request). Resolves merge conflicts.
- **Backend and tests:** OpenCode `opencode-go/deepseek-v4.1-flash` (high), one git worktree per lane.
- **Documentation:** Claude Haiku 5.5 writes the documents from the briefs, diffs and gate results.
- Lanes **never** run `git commit`, `git push`, `git reset`, `git stash` or check out other branches.
- Codex `gpt-6-luna` is not part of this arrangement unless the owner assigns it. The earlier FIX40 roles are history (`AGENTS.md`, 19 October 2026).
- The Codex worktrees under `C:\Users\SicoZ\.codex\worktrees` are read-only reference. Do not edit or commit there.
- The owner may assign work differently at any time; their latest instruction wins.

Earlier lane names and worktrees (`D:\fx60` to `D:\fx62`, branches `exp/tasks-backend`, `exp/board-ui`, `exp/docs`) are from the 21 October set-up. Phase 1 is on `main`; check `git worktree list` before reusing any of them.

## Writing a brief

Self-contained (the lane has no chat history): goal in the owner's words, the facts it needs with `path:line`, files it owns and files it must not touch (keep parallel lanes' files apart), exact acceptance criteria, the gates to run, and the report format (what was done per item, files changed, gate tails, decisions not specified, anything unverified). Keep briefs in `docs/history/fix-NN/` once the wave lands.

## Worktrees

```powershell
git worktree add -b <branch> D:\fxNN main      # short path: needed for native builds
New-Item -ItemType Junction -Path D:\fxNN\node_modules -Target "D:\Basem's\Coding\Retinue\node_modules"   # or `npm ci` when the lane adds packages
```

Copy untracked reference material into a `design-reference/` folder at the worktree root, not under `src/` (it would be typechecked).

Cleanup, after review and merge (and after every release; AGENTS.md 14 October amendment): delete the junction first as a link only (`[System.IO.Directory]::Delete('D:\fxNN\node_modules')`), never recursively; then `git worktree remove --force`, `git worktree prune`, `git branch -d`. The tool refuses to delete top-level folders such as `D:\b35`; delete their contents and leave the empty folder for the owner.

## Launching lanes

**Codex (Luna 6):**

```powershell
Get-Content -Raw brief.md | codex exec -m gpt-6-luna -c model_reasoning_effort=high --sandbox workspace-write -C D:\fxNN --skip-git-repo-check --output-last-message report.md - *> lane.log
# follow-up in the same session (keeps context):
$prompt | codex exec resume <session-id or --last> -m gpt-6-luna -c model_reasoning_effort=high -c 'sandbox_mode="workspace-write"' --skip-git-repo-check -o report2.md -
```

The Windows sandbox has no network and cannot write outside the workspace (npm installs and Vite temp files through a junction fail): install dependencies for the lane, and run the full gates yourself. `--add-dir C:\Users\<user>\.cargo` lets cargo use its cache. A read-only reviewer: `--sandbox read-only`.

**OpenCode 2 (DeepSeek), verified with v2.0.32:**

```powershell
Set-Location D:\fxNN                              # there is no --dir in 2.0
opencode run -m "opencode-go/deepseek-v4.1-flash#high" --auto --title "<lane>" -f brief.md "<one-line instruction>" *> lane.log
opencode run -m "opencode-go/deepseek-v4.1-flash#high" --auto -s <session-id> "<follow-up>"   # continue
opencode session list                             # find session ids
```

`#high` is the effort (1.x's `--variant` is gone and now makes `run` print help and exit 1); `--auto` approves tool permissions, without it a non-interactive run can stop on a prompt. Use the paid `opencode-go/` model, not `opencode/deepseek-v4.1-flash-free`. Do not upgrade OpenCode while a lane runs. Tell DeepSeek lanes to keep tool output small and to keep a work log in the repo, so a stopped run can resume.

**Haiku (docs or mapping):** a Claude sub-agent with `model: haiku`; give it the same self-contained brief and forbid commits. It can consult Luna through the Codex CLI in read-only mode for a second opinion.

## Reviewing a lane's work

Read the full diff, not only the report. Check claims against the code; a lane's stated root cause can be wrong even when its fix works (FIX42). Check the UI yourself in the preview and, for loading/styling/native work, in the production build or installed app. Send concrete fixes back with measured values and file paths. When it passes, commit the reviewed work as Director (on the lane's branch, or as part of merging it) with a message that says what changed, why, and which lane did it; then run the full gates on the merged result before it lands on `main`.

**New gates since 2026-11-16 (nod adoption, idea 1 and 2).** Run `npm run check:format`, `npm run check:architecture` and `npm run test:scripts` with the rest (details and the CI job in `verification.md`). Two things to expect from lanes:

- A lane that adds a crate, a crate dependency or a network client has to add its row or its `ALLOWLIST` entry to `scripts/check-architecture.mjs`, with a one-line reason. A rule that is wrong should be changed, not worked around: keep the table short.
- The hooks are opt-in (`npm run hooks:install`). They run on the Director's commit and push, which is where they are meant to run; a lane never commits, so the hook never sees a lane's work. Git keeps hooks in the clone's shared git directory (`git rev-parse --git-path hooks`), so installing once covers every worktree of that clone — and `--remove` takes them out for all of them too. Install from the main checkout, not from a lane worktree, and remember that the pre-commit scan needs `gitleaks` (it skips itself, loudly, when the binary is missing).

## Releasing (signed beta)

1. All gates green on `main`, including clippy and the desktop crate from a short path.
2. Bump the version in `package.json`, `package-lock.json` (3 places), `apps/desktop/package.json`, `apps/desktop/src-tauri/tauri.conf.json`, `Cargo.toml` and `Cargo.lock` (15 crates), and `site.version` in `apps/site/content/site.ts` (the website's footer); release notes in `docs/releases/<version>.md` (the app shows them, and the script publishes them); `git add` the notes, then run `npm run docs:build` and `docs:check`, because the library lists tracked files, so an unstaged note passes locally and fails CI's check (beta.47); re-run the full Vitest suite after the bump, before pushing (version-sensitive tests only fail then); commit `release: v<version>` and push.
3. Clone `main` to a short path (`git clone --branch main <checkout> D:\bNN`, `git remote set-url origin https://github.com/sico-vibes/retinue.git`, junction `node_modules`); the script requires a clean `main` checkout. Put the Cargo target on C: with `CARGO_TARGET_DIR=C:\retinue-target-bNN` (the script and its bundle folder honour it). 2026-11-03 (beta.50): D: had 14.9 GB free with old `D:\b47` to `D:\b49` clones still present, and a clone target is the largest item. A clone's `npm run build` or `cargo test` rewrites `gen/schemas`: `git checkout --` those before the script runs. Clone-side gates take about 4 minutes for the release build from a warm dependency cache.
4. The updater key must be at `%USERPROFILE%\.retinue-release\updater.key` and `updater.pass` (never print or commit them; check `updater.key.pub` equals `plugins.updater.pubkey`). If the key is missing, stop and ask the owner; do not generate a new one. (2026-11-10: after the rename the key was still in `%USERPROFILE%\.bloblex-release`; it was copied to `.retinue-release` once its public key matched.) A fresh clone's desktop crate tests need the sidecars built and staged (`cargo build -p retinue-daemon --bin retinued -p retinue-hook --bin retinue-hook`, `node scripts/stage-daemon.mjs`) and `npm run build` in `apps/desktop` first; the release script does this itself.
5. `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release-windows.ps1 -Version <version>` from the clone: builds, signs the updater artifacts, creates the GitHub prerelease with the tag, uploads the installer, `.sig` and `latest.json`, and updates the `channel-beta` manifest.
6. Upload `SHA256SUMS.txt` yourself (the script does not), in the form `<sha256>  <installer name>` with a trailing newline.
7. Verify every GitHub asset digest against the local file (`latest.json` has no local copy: download it and check its version and that its signature equals the `.sig`), `channel-beta/latest.json`'s version, the staged sidecar hashes, and Authenticode status (`NotSigned` is expected).
8. Record it in `docs/operations/release-checklist.md` (Haiku), then run `npm run docs:build` and `docs:check` again and stage the regenerated `docs/library/sources/docs/operations/release-checklist.md` and `docs/library/catalog.json`, because the checklist is in the library; clean up the clone and lane worktrees, report the space recovered. Leftover clones from earlier releases (`D:\b47`, `D:\b48`, `D:\b49`) are not removed by a release's own cleanup: list them in the report for the owner.
9. The owner decides when to release; do not publish a version they asked to hold.

**Linux in the same release (27 November 2026).** One release publishes both platforms and one merged manifest:

- **Release build** has a second job, `linux`, on `ubuntu-22.04`: it builds `deb`, `appimage` and `rpm`, uploads `retinue-<version>-linux` (with a `SHA256SUMS.txt`). 22.04 is the glibc 2.35 floor; a 24.04 build would need 2.39. It builds with `createUpdaterArtifacts` off, so the key stays out of CI.
- Publish with `scripts/release-windows.ps1 -Version <v> -LinuxBundleDir <downloaded linux folder>` (plus `-SignedInstaller` when Windows is signed). The script packs `<AppImage>.AppImage.tar.gz` with `scripts/linux-release.mjs` (member mode 0755: Windows `tar` records no mode and the updater would install a non-executable AppImage), signs it locally with the updater key, uploads the AppImage, the archive, its `.sig`, the deb and the rpm, and writes one `latest.json` with `windows-x86_64` and `linux-x86_64`. `-SkipLinux` publishes a Windows-only release.
- **Only the AppImage self-updates.** deb and rpm installs are the package manager's; the app must show "update with your package manager" for them (the flag is the desktop shell's to expose).
- Build, packages and caveats: `docs/operations/linux-desktop.md`.

**Unsigned release when local builds are blocked (2026-11-10, beta.52).** Smart App Control on the release machine blocks Rust build scripts (os error 4551), so nothing builds locally. Run **Release build** on `main` after pushing the bump, download `retinue-<version>-installer`, run `npx tauri signer sign --app-version <version> <installer>` from `apps/desktop` with `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD` read from `%USERPROFILE%\.retinue-release` (clear them afterwards), then `scripts/release-windows.ps1 -Version <version> -SkipBuild -BundleDir <download folder>` (try `-DryRun` first; with `-LinuxBundleDir`, delete the `DRY-RUN-SIGNATURE` placeholder `<AppImage>.tar.gz.sig` it leaves before the real run, which reuses an existing `.sig`; beta.17). The download already holds `SHA256SUMS.txt`; upload it with `gh release upload`. The checkout must be clean: on this machine `core.autocrlf=true` leaves `docs/library/sources` looking modified after `docs:build`; `git checkout -- docs/library/sources` once the real changes are committed.

**Code-signed releases (SignPath Foundation, from 2026-11-09).** Once the owner has set up SignPath (`docs/operations/code-signing.md`), steps 3 to 5 change. Push the version bump, then run the **Release build** workflow (`.github/workflows/release.yml`). The owner approves two signing requests on signpath.io: the executables, then the installer. Download the `retinue-<version>-installer` artifact. Then run `scripts/release-windows.ps1 -SignedInstaller <exe>`, which makes the updater `.sig` locally with `tauri signer sign --app-version`. In step 7, Authenticode should be `Valid`.

- Never put the updater key in CI.
- Never let `tauri bundle` patch an already-signed `Retinue.exe`. The workflow marks it with `scripts/patch-bundle-type.mjs` before signing and bundles with `--no-binary-patching`. Tauri's bundle-type marker otherwise rewrites the exe and breaks the signature.
- **winget and the Microsoft Store** (`docs/operations/distribution.md`).
  - For winget, `packaging/winget/make-manifests.mjs --tag v<version>` writes `SicoVibes.Retinue` manifests from the published release; check them with `winget validate`.
  - The Release build workflow packs the Store MSIX (`packaging/msix/`) once the `MSIX_*` variables exist.
  - The app checks `distribution::is_packaged()`. A Store copy keeps the built-in updater off (`storeBuild` in `updates_get_state`), uses the `RetinueStartup` startup task instead of the Run key, and runs the hook bridge from a stable copy in `runtime-processes`.
  - Anything new that writes the Run key, self-updates or hands out an install-folder path must handle the Store copy the same way.
- The repository is MIT-licensed. The README's "Code signing policy" section and the website footer (`apps/site/components/sections/Footer.tsx`) carry SignPath's required sentence. Keep both, and keep `PRIVACY.md` accurate whenever the app gains a network call.

## Lane on a dirty tree (FIX47, 26 October 2026)

When the owner's baseline is the uncommitted working tree, not `HEAD`: `git worktree add -b <branch> D:\fxNN main`, then `git diff HEAD --binary > baseline.patch` in the main checkout and `git apply` it in the worktree, copy the untracked files (`git ls-files --others --exclude-standard`, minus `output/`, `.playwright-cli/`, `docs/history/` and staged `binaries/`) and junction `node_modules`. Record the baseline without committing: with `GIT_INDEX_FILE=<tmp>` run `git add -A .` and `git write-tree` in the worktree; later do the same for the result and `git diff --binary <baselineTree> <resultTree> -- <paths>` gives only the lane's change, which `git apply --check` then `git apply` takes into the main checkout. Keep the brief and lane log under the worktree's git-ignored `target/lane/` (the Write tool cannot create files in the `D:\` root). With the owner's "no tests" rule the lane may still `cargo check` (and `cargo check --tests` to prove old tests compile), never `cargo test`. Run the isolated dev app from that worktree with `scripts/dev-windows.ps1` (its database defaults to `<target>/desktop-dev/dev-data`), after copying the merged files into it.

## OpenCode only (owner, 22 November 2026, late)

"Don't use Codex, only rely on OpenCode, as Codex is rate limited." Every Retinue lane (Ada backend, Grey research, Fifi UI capture) runs on OpenCode Go `opencode-go/deepseek-v4.1-flash` until the owner says otherwise. Ada: effort max; Grey and Fifi: high. Switching an employee only changes new conversations; a turn already running finishes on its old agent.

## Codex lanes and the shared sign-in (22 November 2026)

- **Start Codex lanes about a minute apart.** Three Codex conversations started within a minute all refresh the same ChatGPT sign-in. One failed with "your refresh token was already used", and the other two ended "completed" with no report. The owner moved Ada to Codex (`gpt-6.2-sol`, medium) on 22 November 2026 because OpenCode turns could not start.
- **Check `auth.json` is not hard-linked** when Codex says it cannot persist or refresh its sign-in: `fsutil hardlink list "$env:USERPROFILE\.codex\auth.json"`. On this PC, k8s-gui had linked it into `%APPDATA%\k8s-gui\local-runtime\users\<id>\codex-home\auth.json`. Fix: copy the file, delete the original, move the copy back, then `codex logout` and `codex login`. Prove it with `codex exec --skip-git-repo-check "Reply with ok."`, because `codex login status` says signed in even with a dead refresh token.
- **Read a lane's report with `wait_for_turn`,** not `read_conversation`. The latest page of `read_conversation` showed only tool rows for Codex turns, and the final reply was missing, while `wait_for_turn` returned it.
- **A lane's worktree diff applies with `git apply`, one patch per lane.** Use `git add -N` first so new files are in the patch. Never use `--3way` on a dirty main checkout: it stages some files and refuses others with "does not match index". Apply refused files with `--include`, and merge a top-of-file `lessons/` entry by hand.

## Claude Code lanes and background commands (31 October 2026)

A Claude Code bot can end its turn while its own background command runs. `wait_for_turn` then says done, with a reply like "still running", and the report may never arrive as a turn: `get_status` shows nothing running while the bot keeps working. So tell a lane to run the full gates in the foreground and report in the same turn. If it happens anyway, read its worktree: the fixes are there, and its `target` folder being gone means it finished.

The same happens with an OpenCode bot that fans work out to its own sub-agents (2026-11-10, research lane): the turn ended "completed" with the report half written (placeholder comments left in the file) and no closing message. Tell a research lane to write each part to the file as it finishes, check the file for placeholders before accepting it, and send the lane back to finish. A `wait_for_turn` sent in the same batch as `send_message` can return the previous turn's result; call it after the send has answered. With no `retinue` MCP registered in a Claude Code session, the server still works over stdio: pipe newline-delimited JSON-RPC (`initialize`, `notifications/initialized`, `tools/call`) into `retinue-mcp.exe mcp-server --endpoint <mcp-external.json>` and keep stdin open until the answer arrives.

A Haiku sub-agent running a release does the same (beta.48, 1 November 2026): it handed back "stopped partway" while its gates ran, then resumed by itself, and its final notice carried no new report. Check the result yourself: `gh release view`, the asset digests against the local files, `latest.json` and `channel-beta`. Cleanup tools here refuse top-level `D:\` folders, so give the owner the paths; a lane worktree still open in the app can also refuse removal after `git worktree remove` has dropped its entry.
