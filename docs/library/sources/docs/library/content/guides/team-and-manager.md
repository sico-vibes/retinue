# The CEO and the team

> **What this is:** how employees sit in projects, what the CEO can see and propose, how groups and side conversations work, and how to work with all of them.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. The proposal kinds were checked against `crates/retinue-daemon/src/proposals.rs`. The merge rules were not re-run in this pass.
> **Last updated:** 2026-12-24

## Before you start

First-run setup creates the CEO. If you skipped it, the team page offers **Hire your CEO**. There is exactly one CEO. You can rename it or change its model, but you cannot delete it.

In Professional mode the same employees appear as a flat list of agents, and the CEO is called the orchestrator. Nothing is moved or renamed by that switch. You can change the mode under **Settings › Appearance**, or from the **+** menu.

## The shape of the team

- **Employees** are the characters you work with. Each has a role label (up to 40 characters), optional tags, a colour, an art style and a coding agent.
- **Projects** are named folders. An employee assigned to a project works there by default. An employee with no project is listed under **Unassigned** and can use any folder you choose for a conversation.
- **Tags** on projects and employees tell the CEO what work they are for. Tags are trimmed, lower-cased, 1 to 24 characters long, at most eight per item, and de-duplicated.
- **The leader flag** is a display role. It grants no permissions.
- **Hidden** employees stay in the team but are out of the sidebar until you show them again.

## The CEO's proposals

The CEO can read the team, the projects and the conversations, and plan with you without asking first. Every change it wants to make is a **proposal** that waits for your approval. The proposal kinds are:

| Proposal | What it would do |
| --- | --- |
| Employee | Hire a new employee, or change an existing one's name, description, role, instructions, tags, look, model, effort or permissions. It never grants Full access. |
| Project | Create a project or change one. |
| Task | Give an employee a brief, a done goal and a report-back line. |
| Group | Create a group of employees with a project, members and a lead. |
| Permission change | Change a side conversation's approval mode, for a side conversation the CEO started. |
| Merge | Merge a finished task's work back into its project. |
| Playbook | Change the CEO's own playbook. |
| Profile | Change a locked fact the CEO knows about you. |

**Approve** applies a proposal. **Reject** discards it. You can edit a proposal before you approve it, and the edit applies to that proposal only. Nothing is created before you approve. Rejecting a proposal does not undo work that is already done.

The one exception is the Tasks board. The CEO can file an unassigned draft there without approval. A draft has no employee, does not run and cannot be scheduled. You decide which employee takes it ([tasks](tasks.md)).

When the CEO's conversation is set to **Full access**, its proposals apply at once, and each one is recorded in the conversation as "Done (Full access)".

### What the CEO knows

**Settings › CEO** has these parts:

- **Profile:** facts about you, each with a category (identity, workflow, style, conventions, design or other), a name and a value of up to 1,000 characters (`crates/retinue-daemon/src/knowledge.rs`, `MAX_FACT_CHARS`). A fact you lock is not changed directly: the CEO proposes the change and waits for you.
- **Playbook:** the CEO's standing brief.
- **About you:** a note about you of up to 1,500 characters, which the employees read (`profile.about`).

These notes are kept by Retinue, not by the coding agent. A new model starts with the CEO's knowledge rather than a blank slate.

## Groups

A group is several employees in one thread. Start one from the **Groups** entry in the sidebar: give it a name, choose the project it works in, pick the members and a lead.

- `@Name` asks one member. `@everyone` asks all of them, four at a time.
- A message that mentions nobody goes to the lead, who answers it.
- Each member works in its own conversation under its own approval mode. Only its final reply comes back to the group, and its steps stay in its conversation. **See how [name] worked** opens them.
- As you type, a line says who the message goes to, and warns you about a name that is not in the group.
- You can rename a group, change its members and lead, or archive it from its menu.


## Side conversations

An employee can message another employee. The message opens a side conversation with its own history and a link back to the conversation that started it. A reply arrives in the origin conversation as a team message. The CEO uses side conversations to delegate: it can send a brief, open a conversation, or assign a task with a brief, a done goal and a report-back line.


## Merge proposals

A coding task runs in its own copy of the repository when other work is already under way in that project folder. This holds for a task from the CEO, a group or the task board, and for a scheduled run that starts a new conversation. A schedule that keeps going in one conversation always works in the project folder itself. A research employee never gets a copy. When work in its own copy finishes, a merge proposal offers to bring it back. If you send a board task back or try it again, the next attempt goes on in the same copy. A copy stays until you merge or discard it.

**Approve** merges the task's work into the project. **Discard** removes the copy. If the project has uncommitted files, the merge asks for your consent first, and says so.

## Check the result

- The CEO appears once, and it cannot be deleted.
- A new employee assigned to a project opens its new conversations in that folder.
- A CEO proposal appears as a card. The team is unchanged until you approve it.
- A locked fact is not changed directly; a CEO change to it arrives as a proposal.
- After you change the CEO's model, its facts and playbook are still there.

## If something fails

**There is no CEO.** Use the setup card at the top of the sidebar, or **Hire your CEO** on the team page. A second CEO is refused.

**A proposal is stuck.** It may be waiting for a locked employee to be unlocked, for uncommitted changes in the project to be dealt with, or for a running task to finish. Resolve the blocker, then approve again.

**The CEO picks the wrong employee.** Give projects and employees tags that describe the work and the specialism. Tags are how the CEO routes work. Names alone are weak evidence.

**A merge says the project has uncommitted changes.** Commit or discard the changes in the main copy. The proposal stays pending. It is not lost.
