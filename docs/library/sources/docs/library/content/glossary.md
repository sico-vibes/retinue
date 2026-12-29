# Glossary

> **What this is:** the words Retinue uses in the app, in the sense the app uses them.
> **Status:** current for 0.3.1 and `main` on 24 December 2026.
> **Last updated:** 2026-12-24

| Term | Meaning |
| --- | --- |
| **Retinue** | The app and the product. |
| **Employee** | One saved character: a name, a colour, an art style, instructions, and the coding agent, model and permission settings it uses. An employee can own many conversations. In Professional mode the same thing is called an **agent**. |
| **CEO** | The permanent employee that works across every project. It plans with you and proposes changes; every proposal waits for your approval. In Professional mode it is the **orchestrator**. |
| **Proposal** | A change the CEO wants to make, such as a new employee, a project, a task, a group, a permission change, a merge, a change to its playbook or a change to what it knows about you. Nothing changes until you approve it. |
| **Project** | A named folder, with an optional description and tags, where employees work. |
| **Team** | The employees and projects shown together in the sidebar. |
| **Group** | Several employees in one thread. `@Name` asks one member and `@everyone` asks all of them. |
| **Conversation** | One thread with a coding agent, with its own history and settings. |
| **Turn** | One prompt and the work that follows it, ending as completed, failed, cancelled or limited. |
| **Side conversation** | A conversation between two employees, linked back to the conversation that started it. |
| **Task** | A record on the Tasks board: a title, a brief, a done goal and a report-back line. A task is not a conversation. |
| **Draft** | A task with no employee yet. Drafts wait in the Unassigned list. |
| **Schedule** | A saved prompt that runs at set times. Open **Schedules** from the profile menu. |
| **Memory** | Durable notes for an employee, a project or everyone. |
| **Skill** | A folder of instructions and files an employee can load when it needs them. |
| **Approval mode** | How permission requests are answered: **Ask first**, **Auto** or **Full access**. |
| **Permission request** | A coding agent's question about one action: a command, an edit, a network call or a tool. |
| **Queue** | Prompts held for a conversation until the current turn ends, or until a time you set. |
| **Steer** | Sending guidance into a running turn. Codex, Claude Code and OpenCode accept it. For the other coding agents the message is queued instead (`crates/retinue-daemon/src/exec_rules.rs`, `provider_can_steer`). |
| **Limited** | A conversation whose coding agent has used up its usage window. It shows the reset time when the agent gives one. |
| **Companion** | The small floating window that shows an employee's state, approvals, questions and a compact chat. |
| **Look** | The style of the whole app: **Haze** (the default) or **Stone**. |
| **Haze** | The default look: panels over a soft background, with a blur behind the window on Windows where the system allows it. |
| **Stone** | The quiet, monochrome look. Its stored id is `stone`. |
| **Art** | An employee's drawing style: **3D robot**, **Glossy** or **Hand-painted**. |
| **Theme** | A set of colours, corners, fonts and motion installed on top of a look. |
| **Remote** | Access to your employees from a paired phone or another computer. Off by default. |
| **Tailscale** | The Remote method that keeps the connection inside your own Tailscale network. |
| **Direct** | The Remote method that serves a secure address from this computer, with a username and password. The code calls it Native. |
| **Access level** | What a paired device may do: **Viewer**, **Chat** or **Operator**. |
| **Retinue Web** | The main window in a browser on this computer. Off by default. |
| **Machine** | Another computer you own, linked so that you can see and work with its conversations. |
| **Daemon** | The background service (`retinued`) that owns conversations, permissions, usage and the Tasks board. |
| **Coding agent** | A command-line tool Retinue drives: Claude Code, Codex and OpenCode, or Antigravity and Grok Build once turned on. |
| **Dictation** | Speaking into the message box. It runs on this computer, or in the cloud if you allow it. |
