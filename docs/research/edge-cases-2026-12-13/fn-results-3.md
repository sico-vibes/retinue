# Retinue function tests, cases 21 to 28 (fn-results-3)

Run on 13 December 2026 through the `mcp__retinue__*` tools, app version 0.2.0-beta.22. Bots used: Fifi (`ea756837-...`) by default; Ada (`b9f22f97-...`) as the second bot for case 25 and 27 (trigger checked first, OK). Grey and Wolfie were not messaged (Wolfie is at its usage limit). Concurrency was checked before starting; at most 2 of my turns ran at once. Paused queue rows from earlier runs were left alone.

Totals: 8 cases, 7 PASS, 0 FAIL, 1 UNCLEAR (case 26). Case 24 PASS with a wording note.

## Case 21: Plan (PASS)

Calls: `send_message` (Fifi, new conversation, the trigger prompt), `get_plan` and `wait_for_turn` right after the start, then `get_plan` and `read_conversation` after the end. Because the first run finished before I could look mid-turn, I re-ran the case as run 2 with `wait_for_turn` (timeout 30 s) and `get_plan` polled during the run.

- Run 1: conversation `9f119072-dee2-4e93-9572-9dabc40ceab3`, turn `021d9041-...`, duration 90.5 s, toolCalls 4. The first `get_plan` (about 1 s after the send) returned `plan: null` with `runningTurnId` set; no plan had been written yet. After the turn: `current: false`, three items all `completed`, `updatedAt` 21:47:40.9, turn id matches.
- Run 2: conversation `a99dddfa-5456-4fff-afc4-d3a8657eb2c1`, turn `c3310063-...`, duration 109.4 s, toolCalls 4. Mid-run `get_plan` (about 30 s in): `current: true`, items `in_progress`/`pending`/`pending`, `runningTurnId` equal to the turn id. After the turn: `current: false`, three items `completed`, same turn id.
- Reply listed 15 top-level folders in both runs; no files changed.

## Case 22: get_plan with no plan (PASS)

Calls: `get_plan` on `bcad7a14-4e7c-445c-b6cf-65c3318f51d2` (Fifi, "Quick hello", a conversation from before this run, idle).

- Returned `{"plan": null, "runningTurnId": null}` with no error. This is correct. I did not read its full transcript to prove it never wrote a list; the null answer is what was checked.

## Case 23: worktree conversation (PASS)

Calls: `send_message` (Fifi, new conversation, `worktree: true`, text "Reply with the word OK."), `worktree_status`, `wait_for_turn`.

- Conversation `d8fb0239-7c95-4cb4-b509-89db79fd1027`. Send reply: `worktree {branch: "retinue/reply-with-the-word-ok", path: "D:\Basem's\Coding\Retinue-retinue\reply-with-the-word-ok"}`, outcome `started`.
- `worktree_status`: `base: "main"`, `commitsAhead: 0`, `filesChanged: 0`, `insertions: 0`, `deletions: 0`, `untracked: 0`, `files: []`. Clean.
- `wait_for_turn`: completed, reply "OK", duration 32.3 s, toolCalls 0.
- Not checked: that the worktree folder exists on disk (no git commands allowed and no file-listing tool was used for it). Operator level was accepted, so no refusal was recorded.

## Case 24: worktree_status with no copy (PASS, wording note)

Calls: `worktree_status` on `bcad7a14-4e7c-445c-b6cf-65c3318f51d2` (no copy).

- Returned the bare value `null`. The tool description says "Null when it has none", so this matches its contract. Note: it does not say "no worktree" in words; a caller reading the value alone gets no sentence. Suggest the tool return a short sentence, or document null as the answer.

## Case 25: wait_for_any (PASS)

Calls: two `send_message` (Fifi with a folder-listing prompt, Ada with "Reply with the word OK."), then `wait_for_any` on both.

- Fifi `52b2bb0c-7bc9-42a7-ae8d-3e359a2b65a6`, turn `465cb546-...`, started 21:51:31.4, ended 21:52:58.3 (87 s, toolCalls 3).
- Ada `71e56cbb-b717-4a90-a883-a81c2053446c`, turn `92cdcec8-...`, started 21:51:40.2, ended 21:52:32.2 (52 s, toolCalls 0).
- `wait_for_any` returned after 52 s with `sessionId` = Ada's conversation, `state: completed`, reply "OK". The `sessions` array showed Fifi `busy: true, state: working`, which matched the real state. Then `wait_for_turn` on Fifi confirmed it finished later.

## Case 26: continue_when_done on a running turn (UNCLEAR)

Calls: `send_message` (Ada, folder-listing prompt, conversation `512c2b4d-26eb-47e1-9ac2-88edc813fe79`), then `continue_when_done` (timeout 300) at once, then `wait_for_turn` and `read_conversation`.

- `continue_when_done` returned at once: `{"done": true, "note": "No background work was recorded for this conversation.", "started": false}`. It did not wait for the running turn and sent no follow-up.
- The turn itself ran from 21:53:10 to 21:53:58 (48.5 s, toolCalls 1) and completed with the correct count. The transcript has three rows only (user, one tool, reply); no follow-up was sent.
- That return matches the tool's description, which waits only for steps still recorded as running, and this turn had none. The path that fires after a turn ends with background steps was NOT exercised, because I could not start a turn that leaves a background step. Result is UNCLEAR, not a fail.

## Case 27: fan_out (PASS)

Calls: `fan_out` with botIds [Fifi, Ada], text "Reply with the word OK.", no project id.

- Rows: Fifi -> `525a30a5-83c1-45b7-a8eb-6374bf0dff54`, Ada -> `df2d7e7a-8893-4efb-8c93-bb7cd15065f3`. Both `error: null`, each a new session id, `fanoutId` `4542dd24-...`.
- Fifi turn `171cc9a3-...`: started 21:54:35.9, ended 21:55:08.7 (32.8 s), completed, reply "OK".
- Ada turn `e2b06f9a-...`: started 21:55:02.7, ended 21:55:36.6 (33.9 s), completed, reply "OK".
- Observation (not a fail): the two turns started about 27 s apart though they were sent in one call. Not explained by the data here; worth a look at whether fan_out starts its rows in sequence.

## Case 28: turn_metrics counts tool calls (PASS)

Calls: `turn_metrics` (last 2) on `a99dddfa-...` and on `9f119072-...`.

- `a99dddfa` turn `c3310063-...`: `toolCalls: 4`, outcome `completed`, duration 109420 ms.
- `9f119072` turn `021d9041-...`: `toolCalls: 4`, outcome `completed`, duration 90476 ms.
- Both at least 1, as required. Both lists returned only the latest turn although `last: 2` was given (only one turn exists per conversation). Fine.

## Defects noticed on the way

- Case 22/24 wording: `worktree_status` and `get_plan` return bare null for "none"; acceptable per their descriptions, but a caller gets no explanation.
- Case 27: fan_out rows started about 27 s apart (see above).
- Titles (case 12 territory, not graded here): conversation `9f119072` was renamed to "List Project Folders" by the time I listed conversations, but conversation `a99dddfa` (run 2) still showed its raw prompt as the title ("Make a three-step task list for listing this…") at the same point. Worth checking the rename timing in case 12.

## Conversations left in place

- 9f119072-dee2-4e93-9572-9dabc40ceab3 (case 21 run 1, Fifi)
- a99dddfa-5456-4fff-afc4-d3a8657eb2c1 (case 21 run 2, Fifi)
- d8fb0239-7c95-4cb4-b509-89db79fd1027 (case 23, Fifi, worktree `retinue/reply-with-the-word-ok`)
- 52b2bb0c-7bc9-42a7-ae8d-3e359a2b65a6 (case 25, Fifi)
- 71e56cbb-b717-4a90-a883-a81c2053446c (case 25, Ada)
- 512c2b4d-26eb-47e1-9ac2-88edc813fe79 (case 26, Ada)
- 525a30a5-83c1-45b7-a8eb-6374bf0dff54 (case 27, Fifi)
- df2d7e7a-8893-4efb-8c93-bb7cd15065f3 (case 27, Ada)

Read only, not created by this run: bcad7a14-4e7c-445c-b6cf-65c3318f51d2 (cases 22 and 24).

## Summary

- PASS: 21, 22, 23, 24 (wording note), 25, 27, 28
- UNCLEAR: 26 (firing path not exercised)
- FAIL: none
