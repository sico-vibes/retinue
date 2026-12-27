# Tasks

> **What this is:** the Tasks board: what a task is, how a draft becomes work for an employee, the states in plain words, the review step, the two views, and what is not built yet.
> **Status:** current for 0.3.1 and `main` on 25 December 2026. The board shipped in 0.1.0-beta.37; the states and labels were checked against `apps/desktop/src/ui/taskModel.ts` and `TaskForm.tsx`. Not run against a live provider CLI in this pass.
> **Last updated:** 2026-12-25

## Before you start

- Retinue must be connected to its background service. **New task**, drag and **Assign** are disabled while it is not.
- You need at least one employee. A task runs on an employee.
- Remote devices cannot see or change tasks in this version.

## What a task is

A task is a record on the board. It has a brief (what to do), a **done when** line (what must be true for the task to count as done) and a **report back** line (what to say when it finishes). A task is not a conversation. When you give a task to an employee, Retinue starts a conversation for that run, and the conversation links back to the task.

A task with no employee is a **draft**. Drafts wait in the **Unassigned** list. The CEO can file drafts for you when you ask it to track work, but it cannot assign them or schedule them. You decide which employee takes a draft.

## Steps

1. Open **Tasks** from the **+** menu, or from the Tasks entry in the sidebar. The board opens in **Board** view.
2. Choose **New task**. The first line of the text box is the task's title, and the rest is the brief. The brief can hold up to 12,000 characters. Fill in **Done when** and **Report back**. Add up to eight images if the employee needs to see something: choose them, paste them or drop them in. Choose a project and an employee if you know them, a **Time limit** (from 15 minutes to 24 hours; the default is 30 minutes), and an estimate in minutes if you like. Choose **Add task**, or **Add and start** when you chose an employee and left **When** on **Now**.
3. Give a draft to an employee by dragging it onto the employee's lane, or by choosing the employee in the draft's **Assign to** menu. Either action assigns the task and starts it. If the employee is busy or a limit is reached, the task is queued. You can open a draft at any time before that and change any of its fields, its images or when it runs.
4. Watch the lanes. Each employee's lane lists work that needs you first, then work ready for review, then work in progress, then the queue in order.
5. To stop a running task, open it and choose **Stop**. Stop asks the run's conversation to cancel.
6. To review a task that is ready for review, open it, choose **Review changes** if it changed files, and then choose **Mark done** or **Close as not done**. Mark done closes the task as done. Close as not done marks it failed. The board keeps your decision as evidence.
7. To try a failed task again, open it and choose an employee in the **Try again with** menu.
8. To remove work before it starts, choose **Discard task** in a draft's dialog, or **Unassign** on a queued task, which returns it to draft.

### When a task runs

The **When** control has three choices:

- **Now** runs the task when it is given to an employee.
- **Once** runs it at a date and time you pick, on the employee you choose.
- **Repeat** runs it on a schedule on the employee you choose: every day, on weekdays, every week, every few hours, or your own cron line. Each occurrence starts a fresh copy of the task, shown under the original in the list. The dialog lists the next few run times.

Scheduled tasks wait in their own **Scheduled** list under the drafts. The schedule starts them, so you cannot drag them.

A scheduled run is unattended. It keeps the same safety limits as a schedule: it never runs with Full access, and it stops at its time limit. If the employee is on Auto-approve or Full access, an action that Auto-approve still asks about waits for you, and the waiting does not count towards the time limit. For any other employee, that action is declined. A run is skipped while the previous copy of a repeating task is still running. A run that misses its slot by more than five minutes is skipped, not run late. Runs happen only while Retinue is open and this computer is on and awake. The task shows what the last occurrence did, such as started, queued, or skipped and why.

### Images and the CEO

When you give the CEO images in a conversation and ask it to make tasks, it can attach those images to the drafts it files. The images are copied into Retinue's own folder with the task and are removed when no task uses them any more. Remote devices cannot see them.

## States in plain words

| State on the board | What it means |
| --- | --- |
| **Draft** | Not given to an employee yet. |
| **Queued** | Given to an employee, and waiting for the employee or a free slot. When the employee's account has reached its usage limit, the task says so, and until when. It starts by itself after that. |
| **Working** | A run is going on. |
| **Needs you** | The run stopped for a reason only you can settle, such as an approval, or Retinue restarted while the run was active. |
| **Ready for review** | The coding agent's turn ended. Retinue does not count a finished turn as done. You decide. |
| **Done** | You marked it done. |
| **Failed** | The run failed, or you closed it as not done. You can try again. |
| **Cancelled** | You discarded it, or it was stopped. |

Two run labels are also shown: **Starting**, for a run being set up, and **Needs a look**, for a run that was active when Retinue stopped. They describe the run, not the task.

## Views

- **Board** (the default): the **Unassigned** list on the left, and one lane for each employee.
- **Finished**, under the board: done and cancelled work, with the employee and the time. A failed task stays under **Needs you** while you can still act on it.
- **Timeline**: one row for each employee over time. Bars come only from timestamps Retinue observed: the wait from assignment to the observed start, and the work from the observed start to the end. A run without an observed start is not drawn.

A task that was split from another task has no tree view in this version. The New task dialog does not set a parent.

## Check the result

- After you assign a task, it moves to **Working**, or to **Queued** if the employee was busy.
- The employee's conversation shows the prompt built from the brief, the done-when line and the report-back line.
- When the turn ends, the task shows **Ready for review**. Nothing is marked done until you review it.

These are the behaviours the code and its tests describe. They were not run in the browser preview or in the installed app for this page, and a run with a live provider has not been done for tasks.

## If something fails

- **Assign is disabled.** The board is not connected to Retinue's background service, or there are no employees. Reconnect, or hire an employee.
- **The employee is archived.** An archived employee cannot take a task. Restore it from **Archived employees** in the profile menu first.
- **A queued task does not start.** The employee may be busy with another conversation, or a limit is reached. The limit **Employees working at once** is under **Settings › General**. The limit for task runs (`task.concurrency.max`, from 1 to 3) has no control in Settings yet. **Pause all** holds the board's queue as well as the schedules, and a banner shows until you choose **Resume**.
- **A task stopped with "Needs a look" or "Needs you" after a restart.** Retinue never runs a stopped run again by itself. Review the conversation, then decide whether to try again.

## Limits and what is not built

- Only report-only work is supported. Any other supervision policy is refused with `unsupported` (`crates/retinue-daemon/src/tasks.rs`).
- Not built yet: a review loop run by the CEO, GitHub source links on a task, a task list for remote devices, and connectors. The plan is in [the expansion plan](../../../plans/expansion-plan-v2.md).
- Task states and their rules are listed in the [task board reference](../reference/task-board.md).
