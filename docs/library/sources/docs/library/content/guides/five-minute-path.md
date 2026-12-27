# The five-minute path

> **What this is:** install Retinue, finish the first-run steps, hire an employee and send the first prompt.
> **Status:** current for 0.3.1 on Windows and Linux. The first-run steps are in the order used since 22 December 2026. Not verified on a fresh installed copy in this pass.
> **Last updated:** 2026-12-24

## Before you start

You need a coding agent you already use, with a signed-in account for it. Retinue does not create accounts. Claude Code, Codex and OpenCode each keep their own sign-in, and Retinue does not copy it. Antigravity and Grok Build work the same way once you turn them on.

## Steps

### 1. Install and open

- **Windows:** run the installer from the release page. It is not signed with a Windows publisher certificate, so SmartScreen may warn on the first manual install. Choose **More info**, then **Run anyway**, only if you trust the download.
- **Linux:** download the AppImage, the deb or the rpm package from the same release page. Development builds on Linux are described in the [Linux desktop guide](../../../operations/linux-desktop.md).

An installed copy checks for updates from inside the app and shows an update when one is ready (see Settings › Updates).

Open Retinue. It starts its background service and shows a short launch screen while it looks for coding agents. If a tool is missing, first-run still continues; install the tool later and choose **Scan again** in **Settings › Coding agents**.

### 2. Finish the first-run steps

There are four steps, in this order:

1. **Coding agents.** Retinue lists the agents it found and whether each one looks signed in. One is enough to start.
2. **Meet your CEO.** Choose the model for the CEO. The CEO plans with you and asks before it creates anything.
3. **What should we call you?** Your name stays on this device. You can skip it and set it later from the profile menu.
4. **Choose your look.** Pick Haze or Stone. You can change this at any time in **Settings › Appearance**.

The dots at the bottom show which step you are on.

### 3. Hire your first employee

Select **+** at the top of the sidebar (its label is "New project or employee") and choose **Hire an employee…**. The wizard has five steps:

1. **Start from** a template: Code reviewer, Test writer, Documentation writer, Refactoring helper, Bug hunter, Researcher or Blank. A template fills in the name, the description, the role, the instructions and a suggested colour.
2. **Name it.** Give the employee a name, an optional description and a role of up to 40 characters, then choose its project and tags.
3. **Choose its brain.** The coding agent, the model and the effort level. Leave them at the default if you are not sure.
4. **Access and look.** The approval mode (**Ask first**, **Auto** or **Full access**), a colour and an art style.
5. **Review**, then **Create**.

Choose **Show all settings** to skip the wizard and edit every field on one page. A new employee is not a running program. It starts a coding agent only when you send it a prompt.

### 4. Start a conversation

Select the employee, choose or create a conversation, and type in the message box. Press Enter to send, and Shift+Enter for a new line. The first send starts the conversation.

While the reply streams in, you can see tool calls as activity cards, a permission request waiting for you in the conversation and in the companion, and file changes with their diffs.

### 5. Check that it worked

A working install shows four things:

- the employee's row in the sidebar moves through its state (starting, working, waiting for you) and settles back to idle;
- the conversation holds your prompt and the reply, not a placeholder;
- the details panel names the coding agent and the conversation;
- **Settings › Coding agents** shows the agent as available, with its version.

If the agent asks you to sign in, follow the message on its card. Retinue does not hold the sign-in for you.

## Check the result

- The coding agent is listed with a version, and with a signed-in state where the agent reports one.
- A turn reaches **Completed** rather than staying in **Starting**.
- Usage appears for the model you chose. A model with no known price is shown as unknown, never as zero.
- The next prompt continues the same conversation. Where the agent supports it, it resumes the same thread.

## If something fails

**No coding agents found.** The tool is not on your PATH, or Retinue cannot run it. Install it, open a new terminal once to confirm it runs, then choose **Scan again**. A tool that is installed but not signed in is listed separately and can still be configured.

**The turn fails at once.** Open the coding agent's card and read its message. A signed-out tool, a missing program and an unsupported model are different problems, and the card names the one it found. Do not type a model name by hand: choose from the list the agent reports.

**Retinue cannot reach its background service.** Use the **Retry** button in the connection banner. If it keeps failing, close Retinue completely, including the tray icon, and start it again. Before you restart, choose **Export diagnostics** if you need to report the problem.

**A permission card never resolves.** The coding agent may have timed out the request. Cancel the turn, then send again. Approval behaviour is described in [conversations and approvals](conversations-and-approvals.md).

**Windows warns about the installer.** That is expected for an unsigned installer. Retinue still checks each update's signature before it installs it.
