# Orchestration: T3 Code vs Retinue

Researched 2026-11-28 by Grey (research lane). T3 clone at `75a1fcd5b1dc3ed2c0cdc39b28706de81c0e2e9c`. No code was changed.

## Recommendation, in three lines

1. **Ship the card first:** make the existing delegation ledger a T3-shaped group card in Professional mode ("N subagents", "1 working · 3 done", status logo, one-line reply, elapsed, chevron) and give Employees mode the same facts in its existing "Messaged" chip, with the child still opening full screen; add the "Waiting on N subagents · Details · Stop" line to the composer.
2. **Then the orchestrator:** make "master orchestrator" a **pin on an ordinary main conversation** (stored in the session's `link`), a **global `orchestrator.lanes` setting** with an optional per-project override mapping each lane to either an agent or a provider+model, and a routing prompt block that assigns from lanes and otherwise asks **once** through the existing `ask_user` card — so Employees mode keeps its CEO untouched and Professional mode's "Agents" is a vocabulary and default change, not a new engine.
3. **Last, the small surface:** thinking as one dim brain line above the tool rows (no shimmer — the working step owns that), and a Retinue mark plus real sentences for Retinue's own tools ("Messaged Grey", "Started 3 subagents"), keeping one glyph per tool family and no provider logo on a tool row.

## Owner decisions still open

| # | Decision | Design's default if unanswered |
|---|---|---|
| 1 | **Do lane presets live globally, per project, or per conversation?** | Global list, plus a per-project override; the **pin** is the only per-conversation setting, and one per-chat mapping is *learned* from the owner's answer |
| 2 | **Who wins when a conversation has a remembered assignment and the owner later edits the lane presets?** | The remembered answer wins in that chat, and the Lanes menu shows where each lane came from, with "Ask me again next time" |
| 3 | **Does the orchestrator ask per task, or per conversation?** | Asks once, then remembers; an owner sentence ("just do it", "Ada does the backend") always beats both |
| 4 | **Is the CEO hidden, or just optional, in Professional mode?** | Optional: hidden from the empty state and the setup card, still usable as one agent among others |
| 5 | **Thinking: off by default or on?** | Off in the first ship, on once the owner has seen it and the device redaction (B7) is in |
| 6 | **Thinking in backups?** | Keep it in backups and say so in the backup note; dropping it makes a restore lie |
| 7 | **A "N of M delegated tasks finished: names" line, as T3 injects?** | No injected message: the card's status line carries it; the parent's reply says what came back |
| 8 | **Does a lane that names an employee stay inside that employee, or may it spawn a helper on the employee's model?** | Inside that employee: one lane, one delegate, so the owner can open the conversation that did the work |

## Top risks

- **The routing prompt is a new instruction surface.** A mis-edited lane can start five children on the wrong model in one call; caps exist (5 per bot, 20 per conversation) but nothing bounds cost per turn. The owner's own lane text and the "no silent swap" rule are the only guard.
- **`replyPreview` is message content** on a row that a phone already reads (`delegation.list` is viewer). It must be cut and redacted on the same path as `briefPreview`, or a reply's path or error reaches a device.
- **Thinking on screen is a real widening.** The text is stored and streamed today but never shown; showing it needs a device redaction rule first, and the design language forbids the shimmer T3 uses.
- **Professional mode is window-only state** (`localStorage`), so any rule the daemon needs must become a conversation field (the pin), never a mode lookup — the obvious wrong shortcut is teaching the daemon the mode and forking every prompt.
- **Two cards, two shapes today** (CEO chip and helper fleet) both read the same ledger; if they are not merged in the same change, the next delegation path will grow a third.

## Files

- `01-t3.md` — how T3 does it: the toolkit, `delegate_task`, the data model, waiting/stop/results, the group card, the child view, the injected prompt, tool rows and the thinking line, each cited.
- `02-retinue-today.md` — Retinue's CEO, ledger, helper fleet, group card, child view, tool rows, thinking, and the gap table.
- `03-design.md` — the design in three parts, data model, methods and events, prompt text, UI in both modes, privacy rules, and the lane plan (backend B1-B7, frontend F1-F7) with files and gates.
- `00-summary.md` — this page.
- `owner-shots/t3-1.png` … `t3-4.png` — the owner's screenshots the report is written against.
