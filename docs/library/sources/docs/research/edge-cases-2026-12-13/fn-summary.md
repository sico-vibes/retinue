# Function tests, 13 December 2026: summary

42 cases from [functions.md](functions.md), run one runner at a time through the Retinue MCP against the installed app (the build before this branch). Each checks a Retinue function, never a model's answer. Details: `fn-results-1.md` to `fn-results-5.md`.

| Section | Cases | Pass | Fail | Unclear |
|---|---|---|---|---|
| A. State reads | 1–8 | 6 | 1 | 1 |
| B. Conversation life | 9–20 | 9 | 0 | 3 |
| C. Plans, worktrees, waiting | 21–28 | 7 | 0 | 1 |
| D. Bots and approvals | 29–34 | 2 | 2 | 2 |
| E. Refusals | 35–42 | 7 | 0 | 1 |
| **Total** | 42 | **31** | **3** | **8** |

## Failures

| Case | What happened | Status |
|---|---|---|
| 31 | `update_bot` stored an unknown model (`claude-nonexistent-9-9`) | **Fixed on this branch:** `external::check_requested_options` refuses it, and nothing is written |
| 32 | `update_bot` accepted the unlisted effort `ultra` and silently cleared the bot's effort | **Fixed on this branch**, same check |
| 2 | Vex, Grey and Ada store effort high or max on DeepSeek V4.1 Flash while `list_runtimes` showed no efforts for it | Caused by the OpenCode catalog losing its effort levels after a slow read. **Fixed on this branch** (`catalog::run_probe` keeps the catalog that had them). The stored efforts are valid once the catalog is right |

## Defects seen during passing cases

1. **Titles (fixed on this branch):** some conversations kept the raw prompt as their title (a2c68687, a99dddfa) because a failed title request was never retried. One was titled "Frontend Engineer Instructions Initialization" from a quota notice, and that notice then counted as the first reply, which blocked any later title. `model_title` now skips provider notices (`is_provider_notice`), doesn't count them as the first reply, and retries a failed request once after 15 s.
2. **A usage-limit reply counts as "completed":** Antigravity's "Individual quota reached" turn ends with outcome `completed`, not a limit state.
3. **`wait_for_turn` mixed turns (fixed on this branch):** the reply came from the turn watched when the wait began (the previous one, if the message was still queued) while the metrics came from the newest. Both now come from the newest turn, and the answer names it (`turnId`). A turn with no reply no longer borrows an older one's text.
4. **`stop_turn` on an idle conversation** says "active session not found", where "No turn is running" would be clearer.
5. **`fan_out`:** two turns sent together started about 27 s apart.

## Not exercised

- 33 and 34 (an approval appearing, then being denied): the test bot never reached a step that needed approval. This needs a scripted prompt that forces a write under Ask.
- 26: `continue_when_done` after a turn with background work.
- 41: the 200,000-character send (needs a scripted call).

## Left in place

The test bot **QA Probe renamed** (`6b217506-…`, folder `C:\fx23`) and about fifteen test conversations on Fifi, Ada and Wolfie, all listed in the results files. The owner may remove them.
