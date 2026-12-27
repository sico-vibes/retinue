# Conversations and approvals

> **What this is:** run a conversation, understand what a turn is doing, answer permission requests safely, and recover when a turn fails or is limited.
> **Status:** current for 0.3.1 and `main` on 25 December 2026. Numbers and labels were checked against the code on this date. The turn-state rules are from the 22 October 2026 text and were not re-run in this pass.
> **Last updated:** 2026-12-25

## Before you start

A conversation belongs to one employee and one working folder. The first prompt starts the thread with the coding agent. You do not need to start anything yourself, and you do not need the details panel open.

## Send a prompt

Type in the message box and press Enter. Use Shift+Enter for a new line. The model, effort and permission controls beside the message box apply to this conversation from its next turn.

Retinue starts the turn when there is room for it. The overall limit is **Employees working at once** under **Settings › General**. The default is 4, and the range is 1 to 16. There is no separate limit per employee, so one employee may run several conversations.

### Send while an employee is working

Choose what happens under **Settings › Chat › Sending**, in **When you send while an employee is working**:

- **Steer** sends guidance into the running turn. Codex, Claude Code and OpenCode accept steering. For the other coding agents, the message is queued instead.
- **Queue** holds the message until the current turn ends. A conversation can hold up to 20 queued items.

A steered message can arrive just as the turn ends. If the coding agent never read it, the message says so and offers **Send again**.

You can edit, reorder, send now, schedule or delete a queued item. **Send later** sets a due time between 5 seconds and 366 days away. A scheduled item still fires while the queue is paused.

The queue sends the next item after a completed turn. A failed or cancelled turn pauses it, so nothing fires unexpectedly. After a restart, a queue is sent on its own only when its last turn finished normally, the conversation is idle and the oldest waiting message is less than an hour old. Every other queue stays paused and visible until you decide. A turn that a restart interrupts is not resumed on its own.

Under **Settings › Chat › Sending**, you can also discard queued messages that wait longer than a set number of hours.

## Read a turn

A turn moves through **Starting**, **Working**, **Waiting for approval**, **Completed**, **Failed**, **Cancelled** or **Limited**. The conversation shows the reply as it streams, the tool cards with their state, and the file changes with added and removed lines. A finished turn keeps its messages, tools and files.

The details panel shows the coding agent and the facts of the conversation. Usage is recorded per turn against the model. A model with no known price is shown as unknown, never as zero.

Open the ring beside the message box to see how full the context window is. Claude Code also reports what fills it: the system prompt, tools, messages and so on, with the room it keeps for compaction. The other coding agents report only the total.

An employee can leave a command or a helper running when its turn ends. The details panel lists it under **Running now**, as work in the background. Its **Stop** ends only that piece of work.

![The approval flow, from the request to the record](../../assets/diagrams/approval-flow.svg)

*How a permission request becomes a decision. Retinue applies the approval mode, and you answer only what the mode leaves open.*

### Plan mode

When plan mode is on, the employee proposes a plan and waits for you to approve it before it changes anything. Approving the plan lets the work start. Plan mode is a setting for the conversation.

A plan is not an approval for individual commands. Permission requests still arrive as their own cards.

## Answer an approval

A permission request names the action, the tool and a short detail: a command, a path, a link or the tool name. The buttons show the options the coding agent offers, such as **Allow once** and **Deny**. **Cancel turn** ends the turn.

- **Allow once** answers this request only.
- **Deny** refuses the action. The employee can propose another way, or stop.
- **Cancel turn** ends the turn.

The card shows the whole command, the tool, and what else matters: the file and the size of the change, a folder outside the project, the network, or the access asked for. A password or key that Retinue recognises reads `[hidden]`; its name, and everything the command runs, stay visible. A hidden character that could change how the command reads is written out, for example `\u{202E}`. The bell and the sidebar name the same command.

The card also appears in the companion when the companion is open. You can answer approvals from a remote device only if **Approve requests from remote devices** is on under **Settings › Remote access**, and the device has the operator level.

When an employee asks several questions at once, you can answer some and send. The employee decides the rest. You can also type a note to go with a choice.

If you do not answer before the coding agent's timeout, the request expires. The conversation then shows the failed or continued turn. Cancel the turn and send again, rather than waiting on a card that can no longer be answered.

## Choose how often you are asked

- **Ask first** is the default. Every request waits for you.
- **Auto-accept edits** runs reading and editing of files inside the project without asking. Every command still asks.
- **Auto-approve** runs everything without asking, commands, installs and downloads included, except the short list below.
- **Full access** approves everything, and where the coding agent supports it, starts it without asking. You confirm it by typing the employee's name, and the mode is always shown in the interface.

### What Auto-approve still asks about

- **Deleting** files or work, such as `rm`, `git reset --hard` or dropping a database.
- **Secret files**, such as `.env`, keys and credential files.
- **Anything outside the project**, the computer's temporary folder included.
- **Pushing, publishing or sending**: `git push`, a package release, a deployment, an upload.
- **A connected service's tool** that does more than read.
- **What Retinue cannot read**, such as a script downloaded and run in one step.

The card says which of these it is.

**Important:** Auto-approve guards against mistakes, not against harm. Retinue reads the command, not what happens inside it: a script, or `npm run clean`, can delete files without a card. A search through the project can also show lines from a secret file. Use **Ask first** for work you do not trust.

Auto-approve has this meaning where you chose it: for the employee, the project, the conversation, or as the default. An employee on **Ask first** or **Auto-accept edits** that works in a group or on a schedule runs only reads, edits inside the project and a short list of read-only commands there. So does every run that a web link starts with text from outside.

The composer's mode menu shows the same names. Choose the mode for one conversation there, or change the employee's default in its editor.

Retinue keeps a record of every automatic decision, with a short description of the action. Pause all, cancel, the tray controls and restarting Retinue never raise an approval mode.

## Handle a usage limit

A coding agent's usage window can put a conversation into **Limited**, with a reset time when the agent gives one. With the default setting on, the conversation resumes once at the known reset. With no reset time it waits for you. It never retries against an unknown window. A notice explains what happened.

## Review the changes

Open **Changes** in the details panel, or choose **Review changes** on a merge card or on a finished task. J and K move between the files, and V marks the open one as viewed. The header counts the files you have viewed. Retinue keeps the marks while it is open, and takes one away when the file changes.

## Use the terminal

The terminal opens in the conversation's project folder. If a program is still running when you close a terminal, Retinue asks first. Closing it ends the program.

## Search, archive and delete

Search finds conversation text on this computer. Archiving hides a conversation from the default list. Deleting removes Retinue's copy of the conversation and its saved details. Deleting is refused while the conversation is starting, working, cancelling or waiting for approval. It does not change the coding agent's own history.

## Check the result

- The turn reaches **Completed**, with a reply and any tool or file cards.
- The queue is empty, or holds only what you added on purpose.
- The approval mode shown is the one you expect, including any value inherited from the employee.
- Usage appears for the turn and the model.
- An approval you answered appears once, not repeatedly.

## If something fails

**A prompt will not send.** The conversation may be waiting for approval, the queue may be paused, or the overall limit may be full. Look at the state first. Sending again does not skip the limit.

**Steering is refused.** The coding agent cannot steer. Set **When you send while an employee is working** to **Queue** for that agent.

**The employee repeats a request.** Denying one action does not stop it proposing another. If it is stuck, cancel the turn and add a line to the prompt that states the constraint.

**A turn was interrupted by a restart.** It is not resumed on its own. Check what was done, then send again if you still need it.

**The approval card is missing from the companion.** Approvals from remote devices are off, the companion is in focus mode, or the card arrived before the companion was open. Open the main window. The card remains in the conversation.

How it works: [conversation lifecycle](../reference/sessions-and-turns.md) and [approvals and permissions](../reference/approvals-and-permissions.md).
