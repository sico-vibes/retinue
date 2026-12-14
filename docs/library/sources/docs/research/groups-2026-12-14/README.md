# Groups and workspaces: research and plan (14 December 2026)

> **What this is:** the plan for two features the owner asked for on 14 December 2026, built from three research reports by Grey. **Groups:** channels of AI employees, with a council mode. **Workspaces:** inviting people who also run Retinue.
> **Status:** research and plan only. Nothing here is built or approved for the product yet. Groups are shown first as a clickable mock in the web preview; nothing is built in the daemon until the owner has tried it.

## The owner's words

Retinue should work like Teams or Slack, with AI employees as the people in it. The owner creates groups from presets (a Design group, for example), adds employees, and talks to them in natural language. Groups support @mentions, @everyone and announcements, and a **council**: several employees on different models look at the same task and give verdicts, as in the "design hill climb" method (a council of models scores the work, one fixes it, the council compares before and after). A group works in one project, and its context never leaks into another.

Later, the owner wants to invite people who run Retinue into a workspace. They appear apart from AI employees, with online and custom status. A project is shared only through its git host: an invitee may only open pull requests, and reaches only the employees the owner assigns them, without changing their settings.

## The reports

| Report | What it covers |
|---|---|
| [peers.md](peers.md) | Buzz (Block, Apache-2.0), AutoGen, CrewAI, CAMEL Workforce, agent-office and Relaycast, read at source. Covers routing, mentions, turn-taking, loop breakers, context, private work, project scoping and their reported failures. |
| [retinue-fit.md](retinue-fit.md) | How groups map onto Retinue today, the storage shape, turn-taking, context and cost, 70 ranked edge cases, and the screens for the mock. |
| [workspaces.md](workspaces.md) | Paperclip's and Buzz's invites, roles and presence; T3 Code's eight source-control providers; forge collaborator checks; the `member` principal; threat-model rows WM1 to WM15; and the eight amendments the owner would approve. |

## Decisions the owner made (14 December 2026)

1. **A message with no mention goes to the group's lead.** One member is marked lead, and a group always has one. The lead answers, hands the message to the right member through a checked hand-off (at most 2), or suggests adding a hired employee. Nobody is ever added without the owner's click.
2. **A council scores together, then one employee fixes.** Reviewers on different models score in parallel, each in a fresh session every round and read-only. One doer makes the change in the council's own task copy. Before and after are compared, and the run repeats for N rounds or until the score stops improving.
3. **A woken member reads what it hasn't seen, plus search.** Its context is the triggering message and its unseen messages, capped (Buzz's shape: 12 messages of 4,000 characters), with a tool to search the rest of the thread. The whole thread is never resent every turn.
4. **Workspaces are planned in full now and built later.** Both paths get a full plan: pull requests only through the git host, and a workspace on the owner's Retinue. What to build is decided after the owner has seen the groups mock.

## Groups: the shape (from retinue-fit.md)

- **Storage.** A group is its own record (`groups`, `group_members`, `group_messages`, `group_runs`, plus council tables), not a conversation. Each member's turn is its own conversation, linked to the group (`link.kind == "group"`) and stamped with the group's project. It keeps the queue, limits, approvals, usage, Stop and task copies. Only the member's final reply goes into the group thread.
- **Who speaks.**
  - `@Name` wakes only the members named, in parallel.
  - `@everyone` wakes every member once, at most 4 at a time; the rest wait in order. A member with nothing to add replies `(pass)`, and nothing is posted.
  - A message with no mention goes to the lead (decision 1).
- **Loop breaker in the daemon.** A member's reply never wakes another member. Only the owner, the lead's checked hand-offs and the council scheduler start turns.
- **Private work stays private.** Each member's steps, thinking and plan stay in its own conversation, reachable from a fold in the thread and listed under the group in the sidebar.
- **One project, for good.** A group's project never changes. The context builder reads only that group's thread, and deleting the project archives its groups.
- **Never Full access.** A turn in a group drops Full access to Auto. Merge and hire offers stay cards.

## The top edge cases (full list of 70 in retinue-fit.md, section 5)

1. Members replying to each other in a loop. Rule: members never wake members.
2. Full access inside a group. Rule: dropped to Auto.
3. Two members editing the same file. Rule: one writer at a time, in a task copy or under a write lock.
4. A reviewer whose provider is down, rate-limited or slow. Rule: marked unavailable, with deadlines; the round goes on with at least 2 scored verdicts; a late answer never changes a round.
5. Context leaking across projects. Rule: one fixed project per group.
6. A group in an automation. Rule: unattended member turns only, and councils are refused.
7. Phone and Remote. Rule: viewing and sending only; no @everyone from a phone.
8. Removing a member mid-turn. Rule: choose Stop and remove, or Let it finish.
9. A restart mid-council. Rule: the council waits for Resume or Stop, and its copy is kept.
10. Several approvals at once. Rule: each is answered on its own; there is no approve-all.

## Workspaces: the shape (from workspaces.md)

- **Path B, pull requests only (smallest).** Invitees never reach the owner's Retinue. They see the work as pull requests and comments on the git host, and the owner's employees answer review comments there.
- **Path A, a workspace on the owner's Retinue.**
  - An invitee joins as a new `member` principal below `viewer`, with its own method table in `tiers.json`.
  - It reaches only its assigned employees, each in member-scoped conversations. Member turns are never Full access, and approvals reach only the owner's desktop.
  - The forge check uses `gh` or `glab`, so Retinue never reads a token. Presence is online, away or offline, with a custom status.
  - For people the owner trusts less, an assignment can be a restricted delegate rather than the real employee.
- **Eight amendments** (workspaces.md, section 10) need the owner's approval before any of path A is built.

## Next

1. **The clickable groups mock** in the web preview, following retinue-fit.md section 6:
   - creating a group from a preset;
   - the group thread and header;
   - a mention, @everyone, and a message with no mention handled by the lead;
   - a council run with rounds, scores and before and after;
   - a member's work opened from the thread;
   - the sidebar.
2. The owner tries the mock and corrects it.
3. The daemon design and its amendments, then lanes.
