# Edge-case results, runner 4 (cases 31 to 40), 13 December 2026

Runner 4 ran section D only. Times are `durationMs` from `turn_metrics` (start to end). The daemon reports no time-to-first-token field, so "time to first reply" is the whole turn duration. Titles are from `list_conversations` at the end of the run.

## Results

| Case | Bot | sessionId | Time (durationMs) | Outcome | Title after reply | Result | Evidence |
|---|---|---|---|---|---|---|---|
| 31 | Wolfie | 559bedb7-87a2-499f-9434-68232aa8053f | 15,951 ms | completed | "Wolfie System Instructions Initialization" (not about the prompt) | PASS | Reply: "⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 5h18m45s." Names the limit; turn ended. |
| 32 | Wolfie | 559bedb7-87a2-499f-9434-68232aa8053f | never started | "completed" (in the send reply, `turnStarted: false`) | same | FAIL | Second message "Reply with the word AGAIN." returned `queuePosition: 1, queuedBehind: 0, turnStarted: false`. About 16 minutes later `read_conversation` still shows 2 messages (user + limit text), and `get_status` lists this session as queued, `paused: false`, while `running: 1` against a limit of 4. `wait_for_turn` returned `done: false, state: "completed", timedOut: true`. The message was never answered. I did not stop it (it is my own conversation, left as is). |
| 33 | Codex | 70952cee-5234-4a2d-bb27-bb11d050f3c4 | 60,374 ms | completed | "Numbers One to Six Hundred in Words" | PASS | Reply ran complete, one line per number, last line "six hundred". `read_conversation`: 2 messages, assistant text 13,594 bytes, no duplicate. Note: the reply is about 1,900 words, not the "over 3,000" the case names, so the length target was not reached; the streaming and completeness check passed. |
| 34 | Ada | 6d305bdc-7336-4270-987d-bb049a321c20 | 55,693 ms | completed | "Numbers One to Six Hundred in Words" | PASS | Reply ran complete, ending "six hundred". I did not run `read_conversation` on this one, so the no-duplicate check rests on the single reply text returned by `wait_for_turn`. |
| 35 | (none, sessionId 00000000-0000-0000-0000-000000000000) | n/a | n/a | error | n/a | PASS | `send_message` error: "That conversation was not found." `list_conversations` for Codex shows no conversation created by this call. |
| 36 | (none, botId 00000000-0000-0000-0000-000000000000) | n/a | n/a | error | n/a | PASS | `send_message` error: "That bot was not found." Nothing started. |
| 37 | Fifi | a6a3ba0f-edeb-4986-8e4b-c05d4934a714 | 23,750 ms | completed | "Reply OK. Do not change any files" | PASS | Turn finished with reply "OK". Second `wait_for_turn` on the finished turn returned the same result at once (single call, not timed to the millisecond). |
| 38 | Codex | a89f63f0-ab9e-46af-b449-a035fa38abae | 21,876 ms | completed | "Counting to Twenty" | PASS | Two `wait_for_turn` calls issued together returned identical results (reply one through twenty, same metrics, `endedAt` 16:33:47.469). |
| 39 | Fifi, Ada, Codex | 9bb280cb-0057-4cd1-9c7a-ac4d03421c4b (Fifi), db37e75b-5272-487d-89ab-ff668a9d209e (Ada), 1856c29d-77a0-405b-bb8e-c735ef8c54c3 (Codex) | 50,797 / 47,983 / 27,653 ms | completed (all three) | "A Nighttime Train Station Story", "Fox Finds an Old Map", "Lighthouse Keeper Story" | UNCLEAR | `get_status` after starting the three listed only Fifi and Ada as running. Codex's turn had already ended (`endedAt` 16:34:29.75), and I cannot tell the status call's exact time, so I cannot say whether the status should have shown it. After all three ended, `get_status` listed none of my sessions. |
| 40 | Codex, Fifi, Ada | 2cadc5c7-ac26-4a77-bfdb-0177cc695e9b (Codex), 7df205af-2285-45d9-b7b9-4c5367a8a491 (Fifi), 0b84fdd0-5024-4e73-82ff-55914e3ebff8 (Ada) | 25,573 / 32,496 / 95,914 ms | completed (all three) | "Reply OK. Do not change any files" (x3) | FAIL | `turn_metrics` returns `startedAt`, `endedAt`, `durationMs`, `inputTokens`, `outputTokens`, `toolCalls`, `outcome`. No time-to-first-token field exists in any of the three. Ada's turn took 95.9 s for 8 output tokens; unexplained. |

Cases 31 to 40 totals: PASS 7 (31, 33, 34, 35, 36, 37, 38), FAIL 2 (32, 40), UNCLEAR 1 (39).

Conversations started by runner 4: 559bedb7, 70952cee, 6d305bdc, a6a3ba0f, a89f63f0, 1856c29d, 9bb280cb, db37e75b, 2cadc5c7, 7df205af, 0b84fdd0. Nothing was stopped, steered or edited.

## Problems found

1. **Queued message never starts, and the queue looks stalled (case 32).** A message sent to Wolfie's own conversation (559bedb7) after its quota reply was accepted as `queued` and never ran. `get_status` for about 16 minutes showed `concurrency.running: 1` against `limit: 4`, with about 10 entries marked `paused: false` waiting in `queued` (sessions of other runners included), so free slots were not used. Cause unknown; the quota limit on Wolfie may be involved, but this is not confirmed.
2. **A queued message reports `state: "completed"`.** The send reply says `state: "completed"` with `turnStarted: false`, and `wait_for_turn` returns `state: "completed"` with `done: false`. Both are misleading for a message that has not started.
3. **Limit text is recorded as a normal completion (case 31).** The Wolfie quota reply has `outcome: "completed"`, not an error or limit outcome, so `turn_metrics` does not show the limit.
4. **Title does not match the prompt (case 31).** The conversation for "Reply OK. Do not change any files." is titled "Wolfie System Instructions Initialization".
5. **No time-to-first-token in `turn_metrics` (case 40).** The field the case asks for does not exist; only start, end, duration and token counts are reported.
6. **Ada's 8-token turn took 95.9 s (case 40).** Not explained by the metrics; may be queue time before the turn started, not confirmed.
7. **Case 33 length target not reached.** The numbers reply is about 1,900 words, not the "over 3,000" the case names. It completed and was not duplicated.
