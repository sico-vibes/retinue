# Retinue function tests, cases 9 to 20 (B: a conversation's life)

Run 13 December 2026, app version 0.2.0-beta.22. Trigger "Reply with the word OK." unless the case says otherwise. Times are UTC from the local clock (Bash `date -u`) and from Retinue's own timestamps. Only one case ran at a time; `get_status` showed 0 to 1 running turns during the runs. The 17 paused queue rows from earlier runs were left alone. Grey was never messaged.

Bots: Wolfie (Antigravity, `e57537ff-...`) for cases 9 to 13, then Fifi (Codex, `ea756837-...`) for cases 14 to 20. Wolfie reported "Individual quota reached" from its first turn (21:38:36) onward, so cases 10 and 13 are recorded with that caveat; Fifi did not hit a limit.

Totals: 9 PASS, 0 FAIL, 3 UNCLEAR.

## Case 9: Start (PASS)

- Calls: `list_bots`; `send_message {botId: e57537ff..., text: "Reply with the word OK.", newConversation: true}`; `list_conversations {botId: e57537ff..., limit: 5}`.
- Session: `db04ab7a-7cca-421a-a4ba-5e3113b04167`, turn `4be32779-...`.
- Reply fields: `outcome: "started"`, `turnStarted: true`, `state: "starting"`.
- Send to reply: 21:38:30.93 to 21:38:34.53, about 3.6 s.
- The conversation is listed under Wolfie at the first check, 21:38:40.78 (about 6 s after the reply). The 2 s bound was not timed, so this is a weak check.
- Note: the reply itself was Wolfie's quota notice, not "OK". The function under test (start, outcome, listing) is unaffected.

## Case 10: First reply time (UNCLEAR)

- Calls: `wait_for_turn {sessionId: db04ab7a...}`; `turn_metrics {last: 2}`.
- Metrics: `outcome: "completed"`, `durationMs: 4168`, `startedAt` 21:38:32.795, `endedAt` 21:38:36.963, `toolCalls: 0`.
- Time from user message (21:38:32.80) to first assistant text (21:38:36.95): about 4.15 s.
- Why UNCLEAR: the outcome is `completed`, but the only assistant text is "Individual quota reached. Please upgrade your subscription..." Retinue reported a successful completion for what is a usage-limit refusal. It is not clear whether it should have reported a limit state (the send API has `waiting_for_limit` for that). Needs the owner's view of the expected outcome.

## Case 11: Transcript (PASS)

- Calls: `read_conversation {sessionId: db04ab7a..., limit: 50}`.
- Rows: 2. Row 1 is `role: user`, text "Reply with the word OK.", exactly as sent. Row 2 is `role: assistant`, the quota notice. No duplicate rows, correct order.
- Recorded as PASS on the transcript's integrity. The assistant text is the provider's quota message, not a Retinue fault.

## Case 12: Title (UNCLEAR)

- Conversation `db04ab7a...`. Reply at 21:38:36.95.
- Title at 21:38:40.78 (about 4 s): "Frontend Engineer Instructions Initialization". Its `updatedAt` is 21:38:37.73, so it was renamed 0.8 s after the reply.
- Checked at about 36 s (21:39:12.9): same title.
- Not checked at 5 s and 15 s separately (the first check came at about 4 s, the next at about 36 s).
- The title is not a copy of the prompt, so the case's FAIL rule does not apply. But it does not describe the conversation (which only contains "OK"); it reads like a title taken from the bot's standing instructions (the bot's role is "Frontend engineer"). Possibly a fallback, since Wolfie was in quota.
- Related observation on another conversation (see the notes below): `a2c68687-e08f-4ca7-b621-3f5424396d7e` (Fifi, case 16) kept the raw prompt as its title, truncated to "List the files and folders at the top level of…", at 21:44:21 after its second turn completed. Other Fifi conversations got generated titles within 5 to 10 s.

## Case 13: Continue (PASS)

- Calls: `send_message {sessionId: db04ab7a..., text: "Reply with the word OK."}`; `wait_for_turn`; `read_conversation`; `turn_metrics {last: 5}`.
- Reply: `outcome: "started"`, `state: "working"`, same `sessionId` (`db04ab7a...`), new turn `ae7836cb-...`.
- Send at 21:39:20.82; turn 23.32 to 26.64 (`durationMs` 3327).
- Transcript now 4 rows: user, assistant, user, assistant. Turn metrics list 2 turns for this conversation.
- The second reply was again the quota notice (now "Resets in 51s").

## Case 14: Busy send queues (PASS)

- Calls: `send_message` (new, Fifi, "List the files and folders at the top level of your working folder. Do not change any files."); `get_status` (running 1, that turn listed); `send_message {sessionId: 0f914192..., "Reply with the word OK."}`; `get_status`; `wait_for_turn`; `turn_metrics`; `read_conversation`.
- Second reply: `outcome: "queued"`, `queuePosition: 1`, `queuedBehind: 0`, `turnStarted: false`.
- First turn `bfd8fec7-...`: started 21:39:37.92, ended 21:40:13.37, `outcome: completed`, 3 tool calls.
- Queued turn `af76a14f-...`: started 21:40:13.61 (0.24 s after the first ended), ended 21:40:27.57. Transcript: user row at 21:40:13.62, assistant "OK" at 21:40:22.15. Ran once.
- Status after: `running: 0`, the conversation's queue row gone.
- Observation (not a case failure, but a defect in `wait_for_turn`): the `wait_for_turn` call returned `reply` = the first turn's listing text, while its `metrics` belonged to the second turn (`durationMs` 13957, `toolCalls` 0). The reply and the metrics describe different turns in one answer.

## Case 15: Two queued (PASS)

- Calls: `send_message` (new, Fifi, listing prompt); `send_message` x2 (same session, "Reply with the word OK.") at positions 1 and 2; `wait_for_turn` x1; `read_conversation`; `turn_metrics`.
- Replies: first queued `queuePosition: 1, queuedBehind: 0`; second `queuePosition: 2, queuedBehind: 1`.
- Turns, in order: listing 21:40:55.19 to 21:41:45.78; queued 1 starts 21:41:46.26 (0.5 s after) and ends 21:42:02.24; queued 2 starts 21:42:02.52 and ends 21:42:11.95.
- Transcript: 10 rows, one user row per message, one assistant reply each. Each message ran once, in order.
- Same `wait_for_turn` mismatch as case 14: the returned reply was the listing text, the metrics were for the last turn.

## Case 16: Stop (PASS)

- Calls: `send_message` (new, Fifi, listing prompt) returned session `a2c68687-e08f-4ca7-b621-3f5424396d7e`, turn `8ca69ff3-...`; `stop_turn`; `get_status`; `turn_metrics`; `list_conversations`.
- Stop issued at 21:42:32.32; the turn's `endedAt` 21:42:37.03 (about 4.7 s), `outcome: "cancelled"`, `failureClass: "cancelled"`, `startedAt` 21:42:25.05.
- Stop's reply: `{"cancellationRequested": true, "cascaded": 0}`.
- `get_status` afterwards: `runningTurns: []`, `running: 0`, the conversation not in the list. Conversation state `cancelled`.
- Transcript after stop: one row only (the user message). No assistant row for the cancelled turn.
- Title at 21:42:37: the raw prompt truncated. This was checked at once after the stop, and again later; see the observations.

## Case 17: Stop when idle (UNCLEAR)

- Call: `stop_turn {sessionId: a2c68687...}` after the cancel, with no turn running.
- Reply: error "active session not found".
- Nothing changed: `read_conversation` still shows the one user row, `get_status` unchanged.
- Why UNCLEAR: it is refused and changes nothing, but "active session not found" does not say what the case needs, that no turn is running. It reads as if the conversation did not exist, and it does exist. A clearer message, such as "No turn is running in this conversation", is expected.

## Case 18: Steer (PASS)

- Calls: `send_message` (new, Fifi, listing prompt) returned session `b44d8b6f-7ac9-4903-842f-f9d8b1c41d06`, turn `fd6d5514-...`; `steer {text: "Guidance from the owner: also end your reply with the word OK."}`; `wait_for_turn`; `read_conversation`.
- Steer reply: `outcome: "steered"`, `steered: true`, same turn id.
- Transcript: one `kind: "steer"` row at 21:43:06.21 with the exact text, once. The assistant's final message ends with "OK", the turn's reply.
- Turn: 21:43:00.01 to 21:43:50.34, `completed`, 3 tool calls.

## Case 19: Steer when idle (PASS)

- Call: `steer {sessionId: b44d8b6f..., text: "Reply with the word OK."}` on the idle conversation.
- Reply: error "Nothing is running to steer."
- Nothing added: `read_conversation` shows the earlier 7 rows, no steer row. `get_status` unchanged.
- Refused, with a clear message that says why.

## Case 20: After a stop, send again (PASS)

- Call: `send_message {sessionId: a2c68687..., text: "Reply with the word OK."}` (the conversation cancelled in case 16).
- Reply: `outcome: "started"`, `state: "working"`, turn `da63806c-...`.
- `wait_for_turn`: `completed`, reply "OK", turn 21:44:13.31 to 21:44:21.21 (`durationMs` 7905), `outputTokens` 5.
- `turn_metrics`: two turns for this conversation: the cancelled one, then the completed one.

## Notes for the owner

1. `wait_for_turn` (cases 14 and 15): the reply text is from an earlier turn than the metrics it returns. It needs a fix: the reply and the metrics should describe the same turn, or the call should wait for and return the turn it started with.
2. Title on a cancelled-then-continued conversation (case 16 conversation, `a2c68687...`): after its second turn completed at 21:44:21, the title was still the raw prompt, truncated. Under case 12's rule, a title copied from the prompt is a FAIL; this conversation was not part of case 12, so it is noted here only. The other Fifi conversations were renamed in 5 to 10 s.
3. Quota: Wolfie (Antigravity) reports "Individual quota reached" for every turn since 21:38:36; the turns are recorded as `completed`. Cases 10 and 13 rely on it.
4. `stop_turn` on an idle conversation says "active session not found" (case 17).
