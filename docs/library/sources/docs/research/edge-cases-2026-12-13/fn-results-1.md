# Retinue function tests, section A (cases 1 to 8), 13 December 2026

Run from the worktree `D:\Basem's\Coding\Retinue\.claude\worktrees\t3-optimizations` against the running app, appVersion `0.2.0-beta.22`. Read-only: no message was sent to any bot, no conversation was created, no git command was run. Timings were not measured for these reads; each tool call answered within the session.

Summary: 8 cases. PASS 6 (cases 1, 3, 4, 6, 7, 8). FAIL 1 (case 2). UNCLEAR 1 (case 5).

Baseline at run time: `get_status` showed 0 running turns, 0 pending approvals, concurrency limit 4, and 17 paused queue rows (left alone, as the runner rules say).

---

## Case 1: get_status. PASS

Tool calls: `mcp__retinue__get_status`.

Fields checked:
- `appVersion`: `"0.2.0-beta.22"` (present).
- `botCount`: 6. `list_bots` returned 6 top-level bots. Match.
- `runningTurns`: `[]`, length 0.
- `concurrency.running`: 0. Equals `len(runningTurns)` = 0. Match.
- `concurrency.limit`: 4. `concurrency.queued`: 17 rows, all `paused: true` (Ada 9 rows, Codex 6, Fifi 3, Grey 1, Wolfie 1 by count of the array; 17 total, matching the owner's note).
- `pendingApprovals`: 0.

## Case 2: list_bots against list_runtimes. FAIL

Tool calls: `mcp__retinue__list_bots`, `mcp__retinue__list_runtimes`.

Every bot has an id, name, runtime (provider), model and effort. Each bot's model appears in `list_runtimes` for its provider. Effort is checked against that model's list:

| Bot | Provider | Model | Effort | Model's efforts in list_runtimes | Result |
|---|---|---|---|---|---|
| Wolfie (e57537ff) | antigravity | gemini-4-neon | high | low, medium, high, xhigh | OK |
| Codex (a6df7b1e) | codex | gpt-6-luna | medium | low ... max | OK |
| Fifi (ea756837) | codex | gpt-6.2-sol | high | low ... ultra | OK |
| Vex (68f357c6) | opencode | opencode-go/deepseek-v4.1-flash | high | [] (empty) | FAIL |
| Grey (f63528f9) | opencode | opencode-go/deepseek-v4.1-flash | high | [] (empty) | FAIL |
| Ada (b9f22f97) | opencode | opencode-go/deepseek-v4.1-flash | max | [] (empty) | FAIL |

Offending bots: **Vex, Grey, Ada**. Each has a model whose effort list is empty, which allows only the default, yet each stores an explicit effort (`high`, `high`, `max`). The model ids do match the runtime, so the failure is the effort value.

What Retinue did: it stores and reports an effort the OpenCode runtime does not offer.
What it should do: store no effort for a model with an empty effort list (or report the default), so the bot and the runtime agree.

## Case 3: list_runtimes. PASS

Tool calls: `mcp__retinue__list_runtimes`.

Fields checked:
- Four runtimes, each with a provider and models: Claude Code (`claude`, 13 models), Codex (`codex`, 8), OpenCode (`opencode`, 48), Antigravity (`antigravity`, 8). Every runtime has at least one model.
- Model ids within each runtime: no repeats found on reading each list.
- Efforts: every `efforts` is a list of strings (some empty, which is allowed).

Observation (not a case failure): the OpenCode runtime lists four `abliteration-ai/abliterated-model*` models. The owner may want to know these appear in the model list.

## Case 4: list_projects. PASS

Tool calls: `mcp__retinue__list_projects`.

Fields checked:
- One project: `projectId` c0096048-21b1-462d-bbb0-9e6b3ee924c7, `name` "Retinue", `path` `D:\Basem's\Coding\Retinue`, `isGitRepo` true, six bot ids.
- No two projects share a path (only one project).

Observation: the Muzan-OS-web-retinue worktree paths seen in conversations are not in this list (see case 5).

## Case 5: list_conversations. UNCLEAR

Tool calls:
- `mcp__retinue__list_conversations` (limit 100, no filter).
- `mcp__retinue__list_conversations` with `botId` b9f22f97-7019-4ad4-bd6d-d3cc8fc8d582 (Ada), limit 100.
- `mcp__retinue__list_conversations` with `projectId` c0096048-21b1-462d-bbb0-9e6b3ee924c7, limit 100.

Fields checked:
- Newest first: the first row updatedAt 2026-12-13T21:35:19 (Codex), then 21:34:22, 21:29:26, and so on in descending order. PASS on ordering.
- Bot filter (Ada): every row returned has `botId` b9f22f97. PASS on the filter.
- Project filter: every row returned has `projectId` c0096048. PASS on the filter.
- Each row carries its bot: yes, every row has `botId`.
- Each row carries its project: NOT for many rows. In the unfiltered list, rows have `projectId: null` and `projectName: null`. Ada alone has 25 such rows (for example `95b07837`, `0d25cedf`, `012735d9`, `66e825e1`, `e816f0b8`). Several of these carry a `worktree.path` under `D:\Basem's\Coding\Muzan-OS-web-retinue\...`, a folder that `list_projects` does not list. Other null rows belong to Vex, Wolfie and Grey.

Why UNCLEAR and not FAIL: the case asks that each conversation carry its project. These rows carry no project, and their worktrees sit in a folder Retinue does not list as a project. Whether that is wrong depends on whether Retinue should register those folders as projects, which the case does not settle.

## Case 6: list_presets and ui_guide. PASS

Tool calls: `mcp__retinue__list_presets`, `mcp__retinue__ui_guide`.

Fields checked:
- `list_presets`: answered without error. The output was 66.7 KB, too large to return inline, so the tool saved it to a file. Counts from the saved output: 7 departments, 1 personalities block, 28 presets (`nickname` count 28). I did not confirm the per-preset hired flag.
- `ui_guide`: answered without error with the OpenUI guide (components, syntax rules, examples).

Observation: `list_presets` returns about 67 KB in one call, which is much larger than the other read tools.

## Case 7: list_approvals and pendingApprovals. PASS

Tool calls: `mcp__retinue__list_approvals`, `mcp__retinue__get_status` (in case 1).

Fields checked:
- `list_approvals`: `[]`.
- `get_status.pendingApprovals`: 0. Match.

## Case 8: list_machines and diagnose_machines. PASS

Tool calls: `mcp__retinue__list_machines`, `mcp__retinue__diagnose_machines`.

Fields checked:
- `list_machines`: `{"machines":[]}`, answered without error.
- `diagnose_machines`: `{"machines":[]}`, answered without error.
- No machine is linked on this computer.

---

## Counts

- PASS: 6 (cases 1, 3, 4, 6, 7, 8)
- FAIL: 1 (case 2)
- UNCLEAR: 1 (case 5)

## One line per FAIL and UNCLEAR

- FAIL, case 2: Vex (68f357c6-375d-4d6e-ab1d-36c4a6238148), Grey (f63528f9-e05b-4eb7-aeaa-2adf2854fed2) and Ada (b9f22f97-7019-4ad4-bd6d-d3cc8fc8d582) store efforts (high, high, max) on `opencode-go/deepseek-v4.1-flash`, whose effort list in `list_runtimes` is empty; Retinue should store no effort or the default.
- UNCLEAR, case 5: 25 of Ada's conversations (and others from Vex, Wolfie and Grey) have no project (`projectId` null), and several point at worktrees under `D:\Basem's\Coding\Muzan-OS-web-retinue`, which `list_projects` does not list; the owner should say whether those folders should be projects.
