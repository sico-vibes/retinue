# What Retinue is

> **What this is:** Retinue in one page: what you install, what an employee and the CEO are, and how the parts fit together.
> **Status:** current for 0.3.1, with the unreleased work on `main` from 22 and 23 December 2026 marked as such.
> **Last updated:** 2026-12-24

Retinue is a local desktop app for Windows and Linux. It runs the coding agents you already have as a team of named employees: Claude Code, Codex and OpenCode are always available, and Antigravity and Grok Build are optional and off until you turn them on. Each employee keeps its own conversations. A permanent CEO plans work across your projects. A small floating companion shows what the team is doing.

Retinue is not a hosted service. The app, your conversations and your settings stay on your computer. Each coding agent keeps its own sign-in, and Retinue never asks for or stores a password. The one exception is the usage bars: they can read a coding agent's sign-in, but only after you turn on that setting, which is off by default.

![Settings: the Appearance page, with the Haze and Stone look choices](../assets/screens/settings-appearance.png)

*Settings › Appearance. This picture is from an earlier look and will be replaced. Fixture data from the browser preview.*

## The parts

- **The app window** is where you work. It shows the sidebar (the CEO, projects, employees and conversations), the open conversation and a details panel.
- **The background service** (`retinued`) runs beside the app. It keeps conversations, decides permission requests, records usage and holds the Tasks board. Retinue starts it for you.
- **The coding agents** are the command-line tools you already use. Retinue starts one only when a turn needs it, and each one keeps its own sign-in.
- **The companion** is a small always-on-top window that shows an employee's state, its approvals and a compact chat.
- **Optional parts:** Remote (a phone or another computer, through Tailscale or Direct), Retinue Web (the same window in a browser on this computer), Machines (other computers you own), chat apps, connectors, and an MCP server for other agents. Each one is off until you turn it on.

## Words the app uses

| Word | Meaning |
| --- | --- |
| **Employee** | A saved character with a name, a colour, an art style and instructions, plus the coding agent, model and permissions it uses. An employee can own many conversations. In Professional mode the same thing is called an agent. |
| **CEO** | The permanent employee that plans work across every project. It proposes changes and new employees, and each proposal waits for your approval. In Professional mode it is the orchestrator. |
| **Project** | A named folder that employees work in. |
| **Conversation** | One thread with a coding agent. A **turn** is one prompt and the work that follows it. |
| **Task** | A record on the Tasks board: a title, a brief, a done goal and a report-back line. A task is not a conversation. |
| **Schedule** | A saved prompt that runs at set times, in a new conversation or a reused one. |
| **Group** | Several employees working in one thread. |

The full list is in the [glossary](glossary.md).

## What you see

The main window has two layouts. **Classic** (the default) shows employees and conversations in two columns beside the open conversation. **Desk** puts people on top as portraits and shows one list of conversations in order of attention, with a bar above the message box for what is running and what waits for you. Choose one under **Settings › Appearance › Window layout**.

Settings is grouped into five sections: App, Work, Connections, Privacy and security, and System. Each page has its own row. [Settings reference](reference/settings.md) lists them.

Retinue has two looks: **Haze**, the default, and **Stone**, a quieter monochrome look. A theme can be installed on top of either. [Looks and appearance](guides/looks-and-appearance.md) explains them.

## Where your work lives

Conversations, employees, notes, skills, schedules and settings are stored in Retinue's data folder on this computer. Backups are local files that you choose. The coding agents keep their own history and their own accounts. [Backup, updates and troubleshooting](guides/backup-updates-and-troubleshooting.md) covers moving Retinue to another computer.

## Remote access and other machines are optional

Remote is off by default. When you turn it on, a paired phone or another computer can reach your employees in one of two ways:

- **Tailscale** keeps the connection inside your own Tailscale network.
- **Direct** serves a secure HTTPS address from this computer, and asks for a username and password plus your approval for each new device.

Both show the same employees and conversations as the desktop app, and each device gets one of three access levels. [Remote access](guides/remote-access.md) explains the steps.

## Where to go next

- New to Retinue: [the five-minute path](guides/five-minute-path.md).
- Working with employees: [employees](guides/bots.md), then [the CEO and the team](guides/team-and-manager.md).
- Conversations and approvals: [conversations and approvals](guides/conversations-and-approvals.md).
- The Tasks board: [tasks](guides/tasks.md) and its [reference](reference/task-board.md).
- How it is built: [architecture](reference/architecture.md), with the permission rules in [approvals and permissions](reference/approvals-and-permissions.md).
