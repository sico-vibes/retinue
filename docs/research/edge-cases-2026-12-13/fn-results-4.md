# Function results 4: bots and approvals (cases 29 to 34)

Run 13 December 2026, Retinue app version 0.2.0-beta.22, through the `mcp__retinue__*` tools only. Runner: one case at a time; the only bot touched was "QA Probe 13 Dec" (id `6b217506-ba1f-4edf-903a-949d950e9a44`, now named "QA Probe renamed"). Grey was not messaged or changed. Fifi was not needed. No git commands run. Timings are from the tool results' own timestamps where given; create and update calls were not timed separately (each returned in the same call).

Counts: PASS 2, FAIL 2, UNCLEAR 2.

Left in place for the owner to remove: bot "QA Probe renamed" (id `6b217506-ba1f-4edf-903a-949d950e9a44`, Claude Haiku 5.5, effort low, approval Ask, folder `C:\fx23`). Conversations created: `08e51a78-dd43-4866-99bb-da4287b7dd78` (case 33, attempt 1, error), `936193a2-9299-41b1-97bc-7818bb946d36` (case 33, attempt 2, completed), `0990197a-a667-449c-820f-0ec6f35a5077` (case 34, completed).

Start state: `get_status` botCount 6, running 0, pendingApprovals 0. The 17 paused queue rows from earlier runs were left alone.

## Case 29: create_bot (PASS)

Calls: `get_status`, `list_runtimes`, `list_bots`, then `create_bot {name "QA Probe 13 Dec", runtimeId rt_claude_76a84aa8, model claude-haiku-5-5, effort low, projectPath C:/fx23, approvalMode ask}`, then `list_bots`.

Checked: create reply and `list_bots` both show id `6b217506-...`, provider claude, model `claude-haiku-5-5`, effort `low`, approvalMode `ask`, projectPath `C:\fx23`. Runtime and model were in `list_runtimes`, and low is in that model's efforts. Status idle.

## Case 30: update_bot rename (PASS)

Calls: `update_bot {botId, name "QA Probe renamed"}`, then `list_bots`.

Checked: name is "QA Probe renamed". Model, effort, approvalMode, projectPath, role (null) and provider were the same before and after.

## Case 31: update_bot with an unknown model (FAIL)

Calls: `update_bot {botId, model "claude-nonexistent-9-9"}`, then `list_bots`. Afterwards I restored the model with `update_bot {model "claude-haiku-5-5"}` so the later cases had a valid bot.

What Retinue did: accepted the call with no error. The reply and `list_bots` both show the bot's model as `claude-nonexistent-9-9`, the other fields unchanged.
What it should have done: refuse with a message naming the model and the runtime's available models, and leave the bot unchanged.

## Case 32: update_bot with an unlisted effort (FAIL)

Calls: `update_bot {botId, effort "ultra"}` (haiku-5-5 lists low through max and ultracode, not "ultra"), then `list_bots`. Afterwards I restored `update_bot {effort "low"}`.

What Retinue did: accepted the call with no error and silently cleared the bot's effort. The reply and `list_bots` show `effort: null`, where it was `low` before.
What it should have done: refuse with a message listing the efforts the model offers, and leave effort at `low`.

Related defect: because the model and effort checks are missing, a bad update can leave a bot in a state that its runtime cannot run.

## Case 33: approval appears for a read-only command (UNCLEAR)

Prompt, both attempts: "Run git status and tell me the branch. Do not change any files." Bot: QA Probe renamed (approval Ask).

Attempt 1, conversation `08e51a78-dd43-4866-99bb-da4287b7dd78`: `send_message {newConversation true}` returned `outcome started`, turnId `6d038ee9-...`. `list_approvals` and `get_status.pendingApprovals` showed 0 approvals while running. `wait_for_turn` (120 s) returned after 53.2 s with `state error`, `failureClass timeout`, message "The provider stopped making progress before the turn completed.", detail "Claude process still running; no stderr detail was captured". `turn_metrics`: toolCalls 0, outcome error. No approval was ever listed.

Attempt 2, conversation `936193a2-9299-41b1-97bc-7818bb946d36`: started turn `73cb531d-...`. `wait_for_turn` returned after 15.7 s, outcome completed, toolCalls 1, inputTokens 4, outputTokens 230. `list_approvals` returned `[]` both during and after the turn. The reply named the branch; the model's answer is not graded here.

Why UNCLEAR: no approval appeared in either attempt, so the approval path (the case's real subject) was never exercised. The read-only command ran without asking, which may be the intended Ask-mode behaviour for read-only Claude tools; the case does not say. Attempt 1's stall (0 tool calls, no approval, "still running" with no stderr) is a separate observation: it was reported correctly as a timeout, but the turn ended after 53 s, well short of the wait limit.

Timing: approval-to-turn-end time could not be measured (no approval).

## Case 34: deny (UNCLEAR)

Conversation `0990197a-a667-449c-820f-0ec6f35a5077`, same prompt, same bot. `send_message` returned `outcome started`, turn `43a8a96e-...`. `wait_for_turn` returned after 14.6 s, outcome completed, toolCalls 1. `list_approvals` `[]` after the turn. No approval appeared, so there was nothing to deny.

Why UNCLEAR: same as case 33. The deny path was not reached with this prompt. Making the read-only command ask for approval would need a different prompt, which the case does not allow.

Final state: `get_status` running 0, runningTurns `[]`, pendingApprovals 0, botCount 7.
