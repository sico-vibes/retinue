# Employees

> **What this is:** hire an employee, choose its coding agent, model and permissions, lock it, archive it or delete it.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. The lock and delete rules are from the 22 October 2026 text and were not re-run in this pass; the art picker is not described because it could not be found in the current window.
> **Last updated:** 2026-12-24

## Before you start

You need at least one coding agent that Retinue can find. An employee is a saved character and a set of defaults. It does not run until a turn needs it. The CEO is created during first-run setup and is covered in [the CEO and the team](team-and-manager.md).

## Hire an employee

Select **+** at the top of the sidebar and choose **Hire an employee…**. The wizard has five steps and edits the same fields as the full form, so nothing is hidden.

1. **Start from** a template: Code reviewer, Test writer, Documentation writer, Refactoring helper, Bug hunter, Researcher or Blank. A template fills in the name, the description, the role, the instructions and the suggested colour. It keeps the coding agent, model and approval mode you have already chosen.
2. **Name it.** A name, an optional description (what teammates read to decide whom to ask), a role of up to 40 characters, and where the employee sits in the team: a project, tags, and whether it carries the leader flag. The leader flag is a display role only. The CEO's authority comes from being the CEO.
3. **Choose its brain.** The coding agent, the model, the effort and, where the agent offers one, the service tier. The instructions are the employee's standing brief. They go with every turn and are not the same as memory.
4. **Access and look.** The approval mode (see below), a colour and a profile photo. Full access needs you to type the employee's name to confirm.
5. **Review**, then **Create**.

Choose **Show all settings** to skip the wizard. Both paths check the same draft.

## Edit an employee

Select the employee and open its page. The editor holds the same groups, and changes are saved one field at a time. A model change applies from the next turn.

The composer has its own model, effort and permission controls for the open conversation. They apply to that conversation from its next turn and do not change the employee's defaults. A lock on the conversation takes precedence over later changes to the employee.

### Models and effort

The model list comes from the coding agent, not from Retinue. If a model is missing from the list, choose a coding agent that offers it, or refresh the list. Each coding agent offers its own effort levels, and Retinue passes your choice through. If a level is not supported, the agent says so.

## Look: colour and photo

An employee's face is its **profile photo**, chosen from the photo grid in its editor, in its colour. Until you choose a photo it shows a plain silhouette in that colour. Photos that another employee already uses are marked as taken.

The mascot styles (3D robot, Glossy and Hand-painted) are still in the code and on the developer character sheet, but no sidebar, header or companion surface draws them in this build. See [the employee art reference](../reference/bot-art-system.md).

## Approval mode

The modes are explained in [conversations and approvals](conversations-and-approvals.md). In short:

- **Ask first** waits for you on every request. It is the default.
- **Auto-accept edits** runs reading and editing of files in the project without asking. Every command still asks.
- **Auto-approve** runs everything except deleting, secret files, anything outside the project, and pushing or publishing. Those still ask.
- **Full access** runs actions without asking. Use it only in projects you trust. You confirm it by typing the employee's name. Making Full access the global default needs a separate confirmation, "Make Full access the default?", in **Settings › Coding agents**.

A ready-made employee you hire starts on Auto-approve. One you make yourself starts on Ask first unless you choose otherwise.

A schedule never uses Ask first or Full access. It runs in Plan or Auto, and Auto is as wide as the employee's own mode allows (see [schedules, memory and skills](automations-memory-and-skills.md)).

## Lock an employee

Locking freezes an employee's configuration without archiving it. A locked employee's editor opens with its settings disabled, under the label "Locked employee settings". While it is locked, its name, description, instructions, colour, look, model, effort, permissions and team placement cannot change, and it cannot be deleted. You can still unlock it, create other employees, reorder them and read everything.

## Archive and restore

**Archive** hides an employee from the sidebar and pauses its schedules. It does not delete them. Its conversations stay saved. **Restore** brings it back. A conversation can be archived separately from its employee.

Archived employees are listed under **Archived employees** in the profile menu. Each row has **Restore** and a bin icon.

## Delete an employee permanently

Deleting is permanent. Open **Archived employees** in the profile menu, and hold the bin icon until the confirmation appears. The confirmation names what goes: the employee, its conversations and any side conversation it took part in, its schedules and its private memory.

- Stop the employee's running work first. Retinue refuses the delete while one of its conversations is active.
- A locked employee cannot be deleted. Unlock it first.
- The CEO cannot be deleted.

Deleting does not remove project files or the coding agent's own history. A paired phone or another remote device cannot delete an employee. The daemon method is `agent.purge`, and the storage side is in [daemon and storage](../reference/daemon-and-storage.md).

## Check the result

- The employee appears in the sidebar under its project, or under Unassigned.
- Its page shows the coding agent, the model and the approval mode it actually uses, including any inherited value.
- A first prompt starts a turn, and the coding agent's card shows a version.
- After a restart, the employee is still there with the same settings.

## If something fails

**The model list is empty.** Retinue cannot reach the coding agent. Open **Settings › Coding agents**, read the agent's message and its sign-in state, then refresh.

**Full access is not offered.** The employee is locked, or the control you are using does not offer it. Unlock the employee first. A schedule can never use Full access.

**A field refuses to save.** A locked or archived employee, or an invalid value, gives a readable error. A name that is empty, a role over 40 characters or a tag outside 1 to 24 characters are examples. Correct the field rather than saving again.

**The employee disappeared.** Check **Archived employees** and the Unassigned group. Archiving hides an employee. It does not delete its conversations.

How it works: [the employee art system](../reference/bot-art-system.md) describes the drawing styles.
