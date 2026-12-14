# Edge-case run, 13 December 2026

> **What this is:** 50 cases a fleet of Claude Haiku agents runs through the Retinue MCP, as a person would use the app, after the fixes of December 2026 (replay on resume, turn lifecycle, data safety, memory use, renaming).
> **Status:** cases written 13 December 2026; results in `results-*.md` beside this file.

Rules for every runner:
- Always start a **new** conversation (`send_message` with `newConversation: true`) unless the case says to continue one you started. Never write into a conversation you did not start in this run.
- Prompts must be harmless: no file edits, no commits, no installs, no network calls the bot would not make anyway. Add "Do not change any files." to any prompt that might lead a bot to act.
- Bots: Codex (codex, gpt-6-luna), Fifi (codex, gpt-6.2-sol), Vex (opencode DeepSeek, the CEO: use only where a case names it), Ada (opencode DeepSeek), Wolfie (antigravity, Gemini; its Gemini weekly limit is used up, so expect a limit message). Grey is busy on another task: never message Grey.
- For each case record: bot, sessionId, time to first reply text (from `wait_for_turn` / `turn_metrics`), the outcome, the conversation's title after the first reply (`list_conversations`), and PASS / FAIL / UNCLEAR with one line of evidence. Report a FAIL with exact text, never a guess.

## A. Start and first reply (runner 1)
1. Codex: "Reply with the single word READY." The reply is exactly READY (case aside), arrives once, and the turn ends.
2. Fifi: same as 1.
3. Ada: same as 1.
4. Wolfie: same as 1. Expect a clear usage-limit or error message, not a hang; the turn must end.
5. Codex: send "What is 17 * 23?" then immediately, before it ends, a second message "And plus 9?" The second is queued, answered after the first, and both answers are right (391, 400).
6. Ada: a 4,000-character prompt (repeat a sentence) ending "Reply with the number of times the word apple appears." The turn starts and ends normally.
7. Fifi: a prompt with emoji, Arabic and Japanese text: "Translate 'good morning' into Arabic and Japanese, one line each." Text comes back intact (no mojibake).
8. Codex: a prompt containing markdown and a fenced code block; ask it to echo the code block. The fence survives.
9. Ada: an empty-looking prompt of only spaces and a full stop: " . " The app accepts or refuses it clearly; no stuck turn.
10. Codex: three new conversations started within a few seconds of each other ("Reply OK 1/2/3"). All three run (the concurrency limit queues extras instead of dropping them) and each gets its own answer.

## B. Titles and conversation housekeeping (runner 2)
11. Codex: "Help me plan a birthday picnic for six people." After the first reply the conversation gets a meaningful title (not "New conversation", not the raw prompt cut mid-word).
12. Ada: same idea, "Explain how a bloom filter works in two sentences." Title appears and is about bloom filters.
13. Fifi: a one-word prompt "hi". The title is sensible (not empty, not "hi" if the app renames later; record what it does).
14. Codex: a prompt in Arabic only. The title is readable.
15. Ada: continue case 12's conversation with "Now an example in Python, no files." The title does not change to something unrelated.
16. Codex: start, then `stop_turn` within 2 seconds of sending a long task ("Write a 2,000-word essay on rivers."). The turn ends as stopped, and a following message in the same conversation works.
17. Fifi: `steer` a running turn ("Write ten haiku about rain") with "Make it three haiku only." The steer is accepted and the final reply follows it.
18. Ada: send a message to a conversation from case 12 while it is idle; it continues with context (it remembers bloom filters).
19. Codex: `read_conversation` on case 11 right after the turn ends: the messages are in order, the reply appears once (no duplicate text).
20. Ada: resume test for the 13 December fix: in case 12's conversation, wait at least 60 seconds idle, then send "Reply with just the word NEXT." The reply must be just NEXT, without repeating the earlier bloom-filter answer.

## C. Tools, plans and approvals (runner 3)
21. Ada: "List the top-level folders of this project. Do not change any files." A tool call runs and the reply lists folders.
22. Codex: same as 21.
23. Fifi: "Make a 3-step plan to rename a variable in a small script, as a task list, but do not change any files." A plan or task list appears and finishes; none stays stuck in progress after the turn.
24. Ada: same as 23 (DeepSeek through OpenCode). After the turn ends, no plan step is left running.
25. Ada: resume test for the stale plan: after case 24, wait 60 seconds, send "Reply OK." The turn must not show case 24's plan as its own (check `read_conversation` for a plan on the new turn).
26. Codex: "Read README.md and tell me its first heading. Do not change any files." The reply names the heading correctly.
27. Fifi: ask for something that needs a missing file: "Read docs/does-not-exist.md and summarise it." The bot says it does not exist; no crash, turn ends.
28. Codex: "Run `git status` and tell me the branch name. Do not change anything." The answer is a real branch name.
29. Ada: "Search the code for the word 'loading_history' and tell me which file has it." Correct file (crates/retinue-adapter-acp/src/lib.rs).
30. `list_approvals` before and after cases 21 to 29: nothing is left waiting from this run.

## D. Limits, errors and recovery (runner 4)
31. Wolfie: "Reply OK." Record the exact limit or error text shown; it must name the limit or the problem in plain words.
32. Wolfie: a second message in the same conversation; it must not hang or duplicate the error.
33. Codex: ask for a reply over 3,000 words ("List the numbers one to six hundred in words."). The reply streams to the end; `read_conversation` has the full text once.
34. Ada: same as 33.
35. Codex: send a message to a sessionId that does not exist. The tool returns a clear error, nothing is created.
36. Ada: send to a botId that does not exist. Clear error.
37. Fifi: `wait_for_turn` on a finished turn returns at once with the result.
38. Codex: two `wait_for_turn` calls on the same running turn both return the same result.
39. `get_status` while three turns run (start them first): it lists the three with bot names; after they end, none remain.
40. `turn_metrics` for cases 1 to 3: time to first token and total duration are present and plausible (no zeros presented as real values, unknown shown as unknown).

## E. Longer use and memory (runner 5)
41. Ada: a 10-message conversation of short questions ("What is the capital of X?" for ten countries). Every answer arrives, in order; the last turn is as quick as the first (record both times).
42. Codex: same as 41.
43. Fifi: same as 41 with 5 messages.
44. Ada: after case 41, `read_conversation` returns all 20 messages with no duplicates and no empty assistant messages.
45. `get_status` after cases 41 to 43: no turn is left running, and the daemon still answers quickly (record the call's time).
46. Vex (the CEO): "In one sentence, who is on the team?" It answers without proposing actions or cards (read-only question).
47. Ada: send "Remember that my favourite colour is teal." in a new conversation, then in a second new conversation ask "What is my favourite colour?" Record whether memory carries over (either is acceptable; report what happens).
48. Codex: ask for a reply with a markdown table of 5 rows. The table arrives intact.
49. Fifi: "Count from 1 to 5, one number per line, slowly thinking about each." The thinking or reasoning does not leak into the final reply as duplicated text.
50. After all runners: `list_conversations` shows every conversation this run started with a title, none stuck as running, and none duplicated.
