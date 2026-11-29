# How other apps show the files an agent changed (29 November 2026)

> **Status:** research for the owner, after the "Review changes" card (`ui/ExperimentalFeatures.tsx`, `ChangeReview`) was judged too noisy. Sources were checked on 29 November 2026. Where a page could not be read in full, that is said.

## What is wrong with ours

`ChangeReview` draws one row per **edit event** (`session.files`), not per file. A file edited twice is listed twice (`crates/retinue-daemon/src/catalog.rs` appears twice in the owner's screenshot), each row shows its own partial counts, the full path in monospace, and its own **Keep** and **Revert**. Seven rows, fourteen buttons, no total, no order, and nothing tells you which edit is the latest.

## What the others do

| | Where changes first appear | The review surface | Actions |
|---|---|---|---|
| **Codex app** ([docs](https://learn.chatgpt.com/docs/code-review?surface=app)) | The review pane; the docs describe no per-turn card in the transcript | One pane, Git-backed. Scope picker: **Unstaged** (default), **Staged**, **Commit**, **Branch**, **Last turn**; a repository selector (**All repos**). Clicking a file's header background collapses its diff; clicking the name opens it in the editor | Header: **Stage all**, **Revert all**. Per file and per hunk: stage, unstage, revert. Hover a line, **+** to comment, then send |
| **Claude Code desktop** ([docs](https://code.claude.com/docs/en/desktop), [post](https://claude.com/blog/preview-review-and-merge-with-claude-code)) | A **Changes** card beside the chat with one total, e.g. `+12 -1`; click it (or Ctrl+Shift+D) | A diff pane, file by file, unified only; can be popped out | Line comments (hover, **+**, Ctrl+Enter sends them together); `/code-review` gives a **Code review** card grouped by file with **Walk through in changes** and **Apply fixes**. No per-file keep or revert is documented |
| **T3 Code** (source, `pingdotgg/t3code`, `apps/web/src/components/DiffPanel.tsx`) | Each tool row in the timeline can expand to its `changedFiles`; a compact `+N −N` (`chat/DiffStatLabel.tsx`, counts shortened to `1.2k`, fixed-width columns) | A diff panel built from Git checkpoints per turn (`turnDiffSections`), with a collapsible file tree (`diffs/DiffFileTree.tsx`, open state remembered), per-file collapse, "collapse all", word wrap and ignore-whitespace | Undo a turn by restoring its checkpoint; repository sections per thread (`ThreadRepositorySections.tsx`) |
| **Synara** ([docs](https://www.trysynara.com/docs/features/workspace-editor)) | `mod+d` opens the diff panel | Scopes **Turn**, **All turns**, staged and unstaged, plus **Compare with** a branch, tag or commit; **Split diff** / **Stacked diff**; file navigation and a jump menu; **Next change** / **Previous change**; a **Partial diff** warning | No keep, revert or comment is documented; you fix a file in the built-in editor |

Not read: the T3 Code guide page (gone, HTTP 410) and its DeepWiki page (rate-limited), so T3's labels come from its source, not its docs. The middle of the Claude Code desktop page was only summarised.

## What they agree on

1. **One row per file, never per edit.** Counts are summed for the file.
2. **One total up front** (`+12 −1`, `6 files`) that opens the full review. The list itself lives in a pane, not in the chat.
3. **Scope is a choice**: this turn, all turns, uncommitted, branch. Ours mixes "edits this conversation recorded" with no scope at all.
4. **Bulk actions in the header** (Stage all / Revert all); per-file actions are quiet (on hover or in the file header).
5. **Paths are read by their file name**: the name stands out, the folder is dim.

## Proposal for Retinue

**Built on 29 November 2026** (the card, the banner and Review opening the Changes screen on the turn; the Changes screen already had its Uncommitted / Last turn / Branch / Last commit scopes and one row per file). Preview: `/?scene=review-turn`.

- **In the conversation:** replace the card with one line per turn, "Changed 6 files · +98 −62 · Review", with **Keep all** and **Undo all** on the right. Clicking it opens the Changes pane on *This turn*.
- **In the Changes pane** (`ui/ChangesView.tsx`, `ui/DiffBody.tsx` already exist): one row per file, file name first with the folder dimmed, a T3-style aligned `+N −N`, a status letter (added, modified, deleted), sorted by folder; Keep and Revert only on hover; a scope picker *This turn* / *All turns* / *Uncommitted*; the list collapses after eight files with "Show all 14".
- **Data:** group `session.files` by path in the UI first (no daemon change); the scope picker can then use the checkpoints the daemon already keeps (`checkpoints.rs`).
- **Same in both modes**: it is a file list, so Employees and Professional draw it alike.
