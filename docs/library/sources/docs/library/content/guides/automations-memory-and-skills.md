# Schedules, memory and skills

> **What this is:** scheduled work, durable notes and the shared skill pool: what each does, how to set it up, and the limits that keep unattended work safe.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. The failure rule, the run limits and the memory and skill caps were checked against `crates/retinue-daemon/src/automations.rs`, `memory.rs`, `skills.rs` and `knowledge.rs` on this date. Other values are from the 22 October 2026 text and are marked where they matter.
> **Last updated:** 2026-12-24

## Before you start

Schedules and skills are on by default. Memory has its own switch under **Settings › Memory**, because it changes what an employee sees in a prompt. A skill needs a folder that holds a `SKILL.md` file.

Retinue stores all three on this computer. None of them needs an account beyond the employee's own coding agent. A remote device cannot write schedules or memory.

## Schedules

### What a schedule is

A schedule is a saved prompt and a time. When the time comes, Retinue opens a normal conversation with the employee, sends the prompt and records the run. The schedule uses the employee's model and effort, and pins them for the run.

Open **Schedules** from the profile menu:

1. Choose a starting idea or **New schedule**. The built-in ideas are Morning brief, Email check, Project check-in and Nightly tests.
2. Pick the employee, a name and the prompt.
3. Choose when it runs: every day, weekdays, every week, every few hours, once, or a custom schedule with a time zone. The form shows the next few run times, as the daemon computes them.
4. Choose how each run starts: a new conversation, or the same conversation each time.
5. Choose an approval mode for the run: **Plan** or **Auto**. Full access and Ask first are not offered for a schedule.
6. Set a maximum run time, and whether the schedule is on.

**Pause all schedules** stops new runs from starting. It does not cancel a run that is already going.

### What happens on a run

Retinue checks the schedules every 10 seconds. A missed occurrence becomes one run. Retinue never tries to catch up with a burst of missed runs. If a schedule is already running, its new occurrence is recorded as skipped. If a run cannot start because the overall limit is full or the employee has a user turn, it waits for up to 15 minutes and is then recorded as skipped. The number of schedules that run at once is set by `automations.maxConcurrent` (1 to 3), and a month holds at most 1,000 runs.

A run ends as completed, failed, skipped, cancelled, timeout or interrupted. A run that was still going when Retinue closed unexpectedly is marked interrupted.

**After a failure** the schedule retries after 1 minute, then after 5 minutes, then after 15 minutes. The fourth failure in a row pauses the schedule, and its card says why. Read the failed run, fix the prompt or the environment, then resume. Resuming clears the failure count.

### Safety rails

- A run's approval mode is always Plan or Auto, whatever the employee's own mode is.
- For an employee on Auto-approve or Full access, a run does everything except the [short list](conversations-and-approvals.md#what-auto-approve-still-asks-about): deleting, secret files, leaving the project, and pushing or publishing. Those wait for you. The waiting does not count towards the run's time limit, and other schedules go on meanwhile.
- A run that starts a new conversation works in its own copy of the project when somebody already works there, and offers its changes for merge. A schedule that keeps going in one conversation works in the project folder itself.
- For any other employee, a run does only reads, edits inside the project and a short list of read-only commands. Anything else is refused, and the refusal is recorded with the schedule and the run. A run that a web link starts with text from outside works this way too, whoever does it.
- A question that would need an answer is dismissed so the run can finish.
- A run has no tools for changing schedules. A normal conversation can ask Retinue to create a schedule. The new schedule arrives disabled and waiting for your approval.
- Archiving or deleting an employee pauses its schedules. It never deletes them.

## Memory

### What memory is

Memory is a set of durable notes, each with a scope:

- **Employee** notes belong to one employee.
- **Project** notes belong to every employee in a project.
- **Shared** notes belong to everyone.

Each note has a kind (fact, preference, decision, procedure or reference), a title and a body of up to 2,000 characters. Retinue keeps at most 300 live notes in each scope and 1,000 in all. A note can be pinned, and its importance can be set.

Turn the feature on under **Settings › Memory**. With it off, no memory tools are offered to employees and nothing is added to a prompt. You can still read and write notes on the Memory page for review.

### Who writes what

- Notes you write are usable at once.
- An employee's note in its own scope is usable at once, and it is marked as written by an employee.
- An employee's note for a project or for everyone waits for your review. Even with shared writes switched on, it is not used until you approve it.

Every write is checked for passwords, keys and text that looks like an attempt to change the employee's rules. A matching write is refused. An employee can save at most five notes in a turn, and each note can hold 2,000 characters. Every edit includes the version of the note that the editor saw, so two editors cannot overwrite each other without a conflict.

### What an employee sees

While memory is on, a turn may receive a short list of reviewed notes that the employee may see, pinned notes first and then by importance. The list is added to the prompt, not to the employee's instructions. Saving a note therefore does not start a new coding-agent thread. An employee never sees another employee's private notes.

Forgetting a note removes it from use, but keeps its history.

**About you** is different. The facts in **Settings › CEO › What it knows about you** appear beside your name in each employee's instructions. Editing them changes the instructions, because they are part of the personality.

## Skills

### What a skill is

A skill is a folder with a `SKILL.md` file at its root. The file gives a name (lower-case letters, digits and hyphens, up to 64 characters) and a description of up to 1,024 characters, and the body follows. A skill can also include files. Retinue copies the body and files into its own folder. It never runs a skill on its own.

The pool is shared: one copy serves every employee. A switch turns the pool on or off, and each employee can opt out of any single skill. A skill that already exists in a coding agent's own skill folder is not offered twice.

### Import and use

1. Open **Settings › Skills**. **Scan** reads the standard skill folders without changing them.
2. Choose the skills to import. Nothing is imported automatically. A skill whose content already matches is marked as the same. A changed one is marked as changed.
3. Turn a skill on or off for everyone, or for one employee.

An employee can list the skills it may use, load one, and read its files. Loading a skill gives the employee the folder, the description, the body and the file list. An employee that can run commands can use a skill's scripts under its normal permissions.

Retinue refuses linked folders, reserved device names, more than 200 files and more than 20 MB of files. It keeps a complete copy only after the import succeeds.

## Check the result

- A new schedule shows its next run time. **Run now** starts one straight away and does not move the schedule.
- Pausing all schedules stops new runs. A run already going continues.
- A note you create appears at once. An employee's project note appears as unreviewed until you approve it.
- An employee's skill list matches the skills enabled for it.
- After a restart, the schedules, notes and skills are still there.

## If something fails

**A schedule did not run.** Check **Pause all schedules**, the schedule's own switch, its pause reason, the limit on schedules running at once, and whether the employee already had a user turn. The run history names the reason.

**A schedule paused itself.** The card says it was paused after repeated failures. Read the failed run, fix the prompt or the environment, then resume.

**A memory note is missing from a prompt.** The note is unreviewed, deleted, in another employee's private scope, or memory is off. Review it on the Memory page.

**A skill will not import.** It is too large, contains a linked folder, has an invalid name or description, or its folder has no `SKILL.md`. The import result names the skipped item.

**A skill loads, but its script fails.** Retinue copied the files but does not provide the runtime the script needs. The employee runs the script under its normal permissions and reports the error. Install the missing dependency in the environment the employee uses.

How it works: [sessions and turns](../reference/sessions-and-turns.md) describes the queue and timing, and [approvals and permissions](../reference/approvals-and-permissions.md) explains the automatic rules.
