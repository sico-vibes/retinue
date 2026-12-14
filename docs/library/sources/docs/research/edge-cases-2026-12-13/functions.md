# Retinue function tests, 13 December 2026

The owner, 13 December 2026: "the edge cases testing shouldn't be related to the AI reply, it's all about the functions of retinue … I want you to test each function and making sure it works fine."

So every case below tests something Retinue does, through the Retinue MCP, and never grades what the model says. A prompt is only a trigger: "Reply with the word OK." unless the case says otherwise. A case passes or fails on Retinue's own behaviour: what it created, stored, queued, started, stopped, renamed, reported or refused, and how long that took.

The earlier `cases.md` and `results-1..4.md` stay as a record. The queue stall they found (a message sent at the bots-at-once limit never started) is fixed on branch `ui/polish-dec13`, not yet in the running app.

## Runner rules

- Drive Retinue only through the `mcp__retinue__*` tools. `send_message` needs a bot id from `list_bots`.
- One case at a time. Never more than 2 of your own turns running at once; if `get_status` shows 3 or more running in total, wait. The owner's PC crashed earlier from load.
- New conversations only, unless a case continues one it created. Never message the bot named Grey. Never ask a bot to change, create or delete a file. A case that needs a tool call asks for a read-only one (list a folder, `git status`).
- Prefer a cheap, fast bot (an OpenCode or Claude Haiku-class bot) for triggers. Skip a provider that reports a usage limit and note it.
- A turn queued for more than 5 minutes is recorded with `get_status`'s concurrency block, then the case moves on.
- Leave the 17 old paused queue rows from earlier runs alone.
- Record each case as PASS, FAIL or UNCLEAR, with the conversation id, the exact tool calls made, the fields checked and their values, and timings. A FAIL says what Retinue did and what it should have done.
- Write only your results file. Run no git commands.

## A. Reading the state (results go to `fn-results-1.md`)

1. `get_status`: returns `appVersion`, `botCount`, `runningTurns`, `concurrency {running, limit, queued}` and `pendingApprovals`; `concurrency.running` equals the length of `runningTurns`; `botCount` equals the number of top-level bots in `list_bots`.
2. `list_bots`: every bot has an id, a name, a runtime, a model and an effort; every bot's model appears in `list_runtimes` for its runtime, and its effort is one of that model's efforts (an empty effort list allows only the default). List any bot that breaks this.
3. `list_runtimes`: every runtime has a provider and at least one model; no model id repeats within a runtime; efforts are lists of strings.
4. `list_projects`: every project has an id, a name and a path; no two projects share a path.
5. `list_conversations`: the newest conversations appear; each carries its bot and project; filtering by bot (or project, if the tool takes it) returns only matching rows.
6. `list_presets` and `ui_guide`: both answer without error; note what they return.
7. `list_approvals` with nothing pending returns an empty list, and `get_status.pendingApprovals` is 0 to match.
8. `list_machines` and `diagnose_machines`: answer without error; note whether any machine is linked. Read only.

## B. A conversation's life (results go to `fn-results-2.md`)

9. Start: `send_message` with a bot id and no session id creates a new conversation. The reply names the session id and `outcome: "started"`. The conversation appears in `list_conversations` under that bot within 2 s. Record the time from the call to the reply.
10. First reply time: `wait_for_turn` on case 9's turn; `turn_metrics` reports start, end, duration and outcome `completed`. Record the duration and the time from send to first assistant text if `read_conversation` gives timestamps.
11. Transcript: `read_conversation` shows the user message exactly as sent and one assistant reply, in order, with no duplicate rows.
12. Title: the conversation is renamed from the raw prompt to a short title. Check at 5, 15 and 30 s after the reply. PASS if renamed within 30 s; record the time and the title. A title copied from the prompt text is a FAIL.
13. Continue: a second `send_message` with case 9's session id runs in the same conversation (same id, turn count 2), not a new one.
14. Busy send queues: start a turn that takes a few seconds (ask for a read-only folder listing), and while it runs send a second message to the same conversation. The second answer says `queued`, with `queuePosition` 1. After the first turn ends, the queued message starts by itself within 10 s and completes.
15. Two queued: as 14 with two extra messages; they run in order, one after the other, each once.
16. Stop: start a turn, then `stop_turn` while it runs. The turn ends as cancelled within 5 s, the conversation is idle again, and `get_status` no longer lists it.
17. Stop when idle: `stop_turn` on an idle conversation answers with a clear message and changes nothing.
18. Steer: start a turn, then `steer` it while running. The answer says `steered` (or `queued` with a reason). The steer text appears in the transcript once.
19. Steer when idle: `steer` an idle conversation; record what Retinue does (sends it, queues it, or refuses) and whether the answer says which.
20. After a stop, send again: case 16's conversation accepts a new message and completes it.

## C. Plans, worktrees and waiting (results go to `fn-results-3.md`)

21. Plan: ask a bot to "Make a three-step task list for listing this project's top-level folders, then do it. Do not change any files." While it runs, `get_plan` returns its items with `current: true`; after the turn, `current: false` and the same items.
22. `get_plan` on a conversation that never made one returns `plan: null`, not an error.
23. Worktree: `send_message` with `worktree: true` (needs operator level; record a refusal if the level is lower). `worktree_status` then shows the conversation's own copy, its branch (`retinue/...`) and that it is clean.
24. `worktree_status` on a conversation without a copy says so plainly.
25. `wait_for_any`: start turns in two conversations (2 at most), then `wait_for_any` on both; it returns the one that finished first and names it.
26. `continue_when_done`: use it as its description says on a running turn; record what it returns and whether it fires once the turn ends.
27. `fan_out` to two bots with the trigger prompt: it returns one row per bot, each with its own new session id; both conversations complete.
28. `turn_metrics` on a turn that used a tool (case 21) counts the tool calls (at least 1).

## D. Bots (results go to `fn-results-4.md`)

29. `create_bot`: create one bot named "QA Probe 13 Dec" on an OpenCode or Claude runtime, approval mode Ask. It appears in `list_bots` with exactly the runtime, model, effort and approval mode given. Leave it in place and say so in the report, so the owner can remove it.
30. `update_bot`: rename "QA Probe 13 Dec" to "QA Probe renamed"; `list_bots` shows the new name and nothing else changed.
31. `update_bot` with a model that is not in `list_runtimes` is refused with a clear message, and the bot is unchanged.
32. `update_bot` with an effort the model does not list is refused with a clear message, and the bot is unchanged.
33. Approvals: send "Run git status and tell me the branch. Do not change any files." to the QA Probe (approval mode Ask). An approval appears in `list_approvals` and in `get_status.pendingApprovals`. `answer_approval` with allow-once lets the turn finish. Record the time from the approval appearing to the turn ending.
34. Deny: repeat 33 with deny. The turn continues without running the command or ends cleanly; the approval leaves `list_approvals`.

## E. Refusals and errors (results go to `fn-results-5.md`)

Each of these must be refused with a clear, specific message and change nothing.

35. `send_message` to a bot id that does not exist.
36. `send_message` with empty text, and with text of only spaces.
37. `send_message` with a session id that does not exist.
38. `read_conversation`, `steer`, `stop_turn`, `turn_metrics` and `get_plan` with a session or turn id that does not exist: one call each.
39. `send_message` with `whenLimitResets: true` on a conversation that is not waiting for a usage limit.
40. `answer_approval` with an approval id that does not exist.
41. `send_message` with a very long text (about 200,000 characters of a repeated word): record whether Retinue refuses it with a size message or accepts it, and how fast it answers either way.
42. `send_message` with text full of unusual characters (emoji, right-to-left text, a null-looking `\u0000` escape written literally, backticks, HTML tags): the transcript stores it exactly as sent and nothing breaks.
