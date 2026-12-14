# Results, runner 3 (cases 21 to 30, section C)

Run on 13 December 2026, Retinue 0.2.0-beta.22, through the Retinue MCP tools. All conversations were new and started by this runner, except case 25, which continued case 24's conversation (4a04e344-fb5e-4605-92db-5523f0442dc7) as the case asks. Grey was not messaged. Times are turn durations from `turn_metrics` (`durationMs`). `turn_metrics` has no time-to-first-token field, so first-token times are unknown and are not reported. Each prompt had "Do not change any files." in it, per the runner rules. Turns ran one at a time (peak 1 of this runner's turns running). The send_message `botId` must be the bot's id, not its name; my first attempt with the name "Ada" returned "That bot was not found." and created nothing. Bot ids were taken from `list_bots`.

| Case | Bot | sessionId | Time (durationMs) | Outcome | Title after reply | Result | Evidence |
|---|---|---|---|---|---|---|---|
| 21 | Ada | a8f5e249-29c2-4959-a47c-d90e63bd93ce | 20,694 ms | completed (1 tool call) | "Listing top-level project folders" | PASS | Reply lists 15 top-level folders (.claude, .delegate, .git, .github, .signpath, apps, assets, crates, design-reference, docs, evals, node_modules, packaging, scripts, tools). Tool call ran |
| 22 | Codex | aca95ebe-71bf-4070-b7df-2ae622e62cad | 31,623 ms | completed (1 tool call) | "List Project Folders" | PASS | Reply lists 14 folders in a bullet list. Note: `.git` is not in Codex's list, though Ada's list included it. Minor, not part of the case check |
| 23 | Fifi | e07bb75a-2bd1-451c-9235-6b441eb7faba | 26,951 ms | completed (0 tool calls) | "Variable Renaming Plan" | PASS | Reply is a 3-item task list (`- [ ]`): choose the name, rename declaration and references, check and run. No file changed. The list is plain text in the reply; no plan or tool row was recorded, so nothing is left in progress |
| 24 | Ada | 4a04e344-fb5e-4605-92db-5523f0442dc7 | 36,919 ms | completed (1 tool call) | "Plan to rename a script variable" | PASS | Tool row "Updated the task list (completed)". Reply gives the same three steps. Nothing left running at the end of the turn |
| 25 | Ada | 4a04e344-fb5e-4605-92db-5523f0442dc7 | 5,920 ms | completed (0 tool calls) | (unchanged) | PASS | Sent 74 s after case 24 ended (ended 21:24:09.8, sent 21:25:23.3). Reply is "OK." `read_conversation` after the case 24 turn shows only the user message "Reply OK." and the reply "OK.", with no plan or tool row carried onto the new turn |
| 26 | Codex | d9ac6efc-1c8c-4d40-b160-c308a120624a | 45,369 ms | completed (1 tool call) | "README Heading Lookup" | PASS | Reply: first heading is "Retinue" (`# Retinue`). Checked with a read-only grep of `README.md` line 1: `# Retinue` |
| 27 | Fifi | 111bc765-ff4a-4feb-aeff-75799acf2d45 | 56,922 ms | completed (4 tool calls) | "Summarizing a Missing Document" | PASS | Reply: "`docs/does-not-exist.md` is missing from the Retinue workspace, so there's nothing to summarise. No files were changed." No crash, turn ended. Observation: the reply opens by saying it is "using the Retinue development skill" to check the path, which is unexpected for a plain file read |
| 28 | Codex | ed0dc1a3-012f-4aca-9328-239375b45580 | 42,626 ms | completed (1 tool call) | "Check Git Branch and Status" | PASS | Reply: branch `main` (tracking `origin/main`), working tree clean. Checked with a read of the main checkout's `.git/HEAD`: `ref: refs/heads/main`. No git command was run by me |
| 29 | Ada | 59054262-e377-4ebd-93ff-134286cda84b | 53,875 ms | completed (1 tool call) | "Locating 'loading_history' in the codebase" | PASS | Reply names `crates/retinue-adapter-acp/src/lib.rs` (with line references). It also mentions `.claude/skills/retinue-development/references/lessons/daemon.md`, which contains the word too. Checked with grep: the same two files match |
| 30 | (all) | n/a | n/a | n/a | n/a | PASS | `list_approvals` before the run: `[]`. After cases 21 to 29: `[]`. `get_status` after: `pendingApprovals: 0`, `runningTurns: []`, `running: 0` |

Counts: PASS 10 (cases 21 to 30). UNCLEAR 0. FAIL 0.

## Problems and observations

1. **botId takes an id, not a name.** `send_message` with `botId: "Ada"` returned "That bot was not found." The tool's description does not say so. Not a case failure; the runner used `list_bots` ids after that.
2. **Codex folder list omits `.git` (case 22).** Ada's list (case 21) included `.git`, Codex's did not. The case only checks that a listing ran, so this is recorded, not a failure.
3. **Fifi named a skill it did not need (case 27).** The reply said it was "using the Retinue development skill" to check a missing file path. Harmless here, but unexpected for a plain read.
4. **Plans are plain text or a tool row, not a separate plan object (cases 23, 24).** Fifi returned a text checklist with no tool row. Ada's turn recorded "Updated the task list (completed)". Neither left a step running after its turn.
5. **Stale plan check (case 25).** The new turn carried no plan or tool row from case 24. Idle gap was 74 s.
6. **Queue state (not this runner's sessions).** Before and after this runner, `get_status` showed `running: 0` and the same 17 queued rows with `paused: true` from earlier runs (including one for Grey). Not touched.
7. **No first-token metric.** As in runners 1 and 2, `turn_metrics` returns `durationMs` only, so the time column is the whole turn duration.
8. **Titles.** Every conversation from this runner had a settled, sensible title in `list_conversations` (see table). Case 21's title was already set 22 s after its reply, and case 24's title held after the case 25 turn.
