# Deep dive, 14 December 2026: T3 Code, the other agent desktops, and agent workplaces built around employees

Three read-only research conversations by Grey, run in parallel through Retinue on 14 December 2026 at the owner's request. Each report checks its claims against Retinue's code and cites `path:line`. None of the findings has been reproduced at run time yet.

- [`t3code.md`](t3code.md): T3 Code's last 90 days (releases v0.0.42 to v0.1.16, closed issues, posts on X).
- [`ades.md`](ades.md): the other open-source agent desktops, past what `../ade-watch/2026-12-13.md` covered.
- [`employee-ades.md`](employee-ades.md): open-source agent workplaces with named roles and a manager. The closest peer is Paperclip (`paperclipai/paperclip`, MIT); ChatDev 2.0, MetaGPT, Agent Zero, Agency Swarm and crewAI answer narrower questions. Kortix/Suna is Elastic-2.0: read it, don't copy it.

## One plan from the three

The Director merged the three top-10 lists. Labels: **S/M/L** is effort; **B** is backend (an Ada lane), **F** is frontend (the Director).

### Fix first: likely bugs in Retinue today, small changes

1. **Windows worktree removal goes through junctions** (t3code #1, S–M, B). `worktree.rs:328` and `worktree_cleanup.rs:354` run `git worktree remove --force` without unlinking junctions first.
   - Git 2.55 leaves the junction behind, so a task copy can never be removed.
   - Git before 2.54 deletes what the junction points at.
2. **Concurrent worktree creation can race** (t3code #2, S, B). `fanout.rs` creates copies in parallel; `worktree.rs:188` checks for the copy and then creates it, with no lock in between. Fix: a lock per repository, plus choosing the name again on a clash.
3. **`git log` without `--no-show-signature`** (t3code #3, S, B). `pull_request.rs:157`: with `log.showSignature` set, signature lines end up in generated PR text.
4. **A failed write to the Codex app-server doesn't fail the requests still waiting** (t3code #4, S, B). `retinue-adapter-codex/src/lib.rs:746`.
5. **A finished tool step can fall back to "running"** (ades #1, S, B). `turn_events.rs:603`.
6. **Worktree file stats parse git's human-readable output** (ades #2, S, B). `worktree.rs:205`.
7. **An empty plan update clears the plan card** (ades #10, S, B). `turn_events.rs:642`.
8. **An agent error must fail the turn, never finish it empty** (t3code #8, S–M, B). Then give a turn that produced nothing one bounded follow-up (employee-ades #2, S–M, B).
9. **A CLI installed while Retinue runs isn't found until restart** (t3code #5, S–M, B). `retinue-runtime/src/lib.rs:10` reads PATH only once, at start.

### Next: features and tuning

- **Idle agent processes** (t3code #6, M, B):
  - Codex's shared app-server shuts down after 30 s idle, which may be too soon; T3 uses 2 minutes.
  - Claude processes are never released while idle; each holds about 140 MB.
- **Antigravity sub-agent limits** (t3code #9, M, B). The 256-file inbox cap and the 30-minute hold limit can kill sub-agents that are still working. Whether the cap applies per sub-agent or per turn is the owner's call.
- **Size of the tool list sent to the agents** (t3code #10, M–L, B). There are 104 tool schemas, and no test checks their total size. T3 measured 79% less context after trimming, with better tool use.
- **A minimum CLI version** (ades #3, S–M, B), and **finishing the Windows self-update after the app quits** (ades #4, M, B).
- **Conversation features** (all F): edit and resend the last message (ades #6, S), export a conversation as HTML (ades #5, M), mute notifications per project and name the ask in the toast (ades #7, S).
- **The team model** (all from Paperclip):
  - richer hire cards (employee-ades #9, S, F);
  - refusals as structured objects (#3, S, B);
  - task custody rules (#10, S–M, B);
  - a page per bot showing what can start it and what it started (#8, M, B+F);
  - a "what changed while you were away" board (#4, M, B+F);
  - skill versions with test runs (#6, M, B+F);
  - export a team as a folder (#7, M–L, B).

### Needs the owner's decision

- **A cost ledger per bot and per conversation** (employee-ades #5, L). Budgets were retired on 12 October 2026, so this needs a new amendment.
- **Reporting lines** (employee-ades #1, M). Advisory lines need no decision. Lines that restrict who may assign work do.
