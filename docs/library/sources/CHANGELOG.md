# Changelog

All notable changes to Retinue are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [semantic versioning](https://semver.org/spec/v2.0.0.html), with `-beta.N` labels for betas.

Each release links to its full notes in [docs/releases/](docs/releases/). The same notes are what the app shows under **What's new** after an update. Dates come from the release tags in git.

## [Unreleased]

Work on `main` since 0.5.0, not yet in a release.

## [0.5.0] - 2026-12-30

Full notes: [docs/releases/0.5.0.md](docs/releases/0.5.0.md).

### Added

- **Employees know what else is going on.** They can see and read other conversations in their projects, on this computer and on linked ones; the CEO sees them all. A read brings the messages and final answers first, not the whole work log. Settings › Chat › **Who else is working** turns the short note about it off.
- **Failures that mend themselves:** an archived Codex session is opened again, a lost network is told apart from a real refusal, and a usage limit resumes at the reset time the coding agent gave.

### Changed

- **Errors are one line:** an icon, the reason in at most two lines, and icon buttons to try again, take the next step, ask the CEO or dismiss it. They replace the cards.
- **Usage limits:** one line above the message box with the time, a running countdown and a switch that turns auto-resume off for that conversation only.
- **Quieter conversations:** Retinue's own notes lose their grey boxes and disappear once they no longer matter. While an employee works, its task list, the running command and the time share one line with one animation; a click opens the list and the steps.
- **Installing and updating a coding agent, and cloning a repository,** show a percentage, how long it has run, its speed and whether it may be stuck.
- **Long replies write far less to disk** while they stream: a 200 KB reply about a fifth of before, in the same measurement.
- **Linked computers reconnect sooner** after sleep, a network change or a VPN, and moving a conversation to another computer keeps its model.
- **Clearer instructions for employees:** each knows its computer, the date and whether it works in a separate copy, and is told only about tools it has. A CEO whose instructions you never changed gets the corrected text.
- **A coding agent's own configuration warnings** are listed under Settings › Coding agents, not in conversations.
- **The document panel can be resized** by dragging its left edge or with the arrow keys, and opens wide enough to read in every look. Its outline folds away when the panel is narrow.
- **Settings:** a page's icon stands beside its title. Settings › Chat can clear old step output, and says first how much it would free.

## [0.4.0] - 2026-12-27

Full notes: [docs/releases/0.4.0.md](docs/releases/0.4.0.md).

### Added

- **Onyx theme:** a near-black, softly lit window (with a light version) where the conversation and details are raised sheets. The details panel opens with the employee's ID card and the hours they worked on each of the last seven days. Install it under Settings › Appearance › Themes.
- **Portrait theme:** the details panel opens with a large portrait of the employee you are talking to, and the window takes the colour behind them in their photo. **New chat**, **Give a task** and **Edit** sit under the portrait. It has a dark and a light version. Install it under Settings › Appearance › Themes.
- **Groups:** a group chat records where each member stands, shows reactions, "seen by" and a "New" line, and shows one line for each member at work. A restart or a usage limit that cuts off a member is said once in the thread.
- **Task board:** "Needs you" gathers the work only you can move on, each with its reason and one action. A task keeps its result through a usage limit, a restart or a question. Queued work can move to another employee or to the front. A retry carries the last attempt.
- **Desk window layout:** choose **Classic** or **Desk** under Settings › Appearance › Window layout. Desk shows the team as portraits, one list of conversations in order of attention, and a bar above the message box for what is running and what waits for you.
- **Find in a conversation.**
- **Pull request checks:** a pull request that Retinue opens shows whether its checks passed, are running or failed, and names the failed checks.
- **Attachments:** any file can be attached to a message, and long pasted text can be folded.
- **Schedules:** an end date, a check command, and a report of the last failure.
- **Branching:** start a new conversation from an earlier point, with a summary of the work so far.
- **Keyboard:** Escape, Up, the number keys, Alt+N (the next conversation that needs you) and Ctrl+Shift+F (search this project).
- **Recovery:** an error screen instead of a blank window, the service's own reason when it cannot start, and a **Continue** button after a restart.
- **First tasks:** a new CEO's first conversation offers three first tasks.
- **What fills the context window:** open the context ring to see it by name (system prompt, tools, messages and so on), with the room kept back for compaction. Only Claude Code reports this today.
- **Work beside a turn:** a command or helper that an employee left running shows under **Running now**, with its own Stop.
- **Charts:** open a chart large, read its values with the arrow keys, and copy it as a picture.
- **Questions from an employee:** add a note to your answer, or send some answers and let the employee decide the rest.
- **The bell** also lists board tasks that wait for you, and conversations a restart cut off.
- **Review changes** on a merge card and on a finished task opens the files. Files you have looked at stay ticked until they change, with a count.
- **Usage page:** a failed turn has **Open conversation**.
- **Phone:** start a new conversation with an employee, continue work that a restart cut off, and read a long conversation from its start.
- **Team page:** it says how many people are working, need you or are free, filters by each, and shows what a free employee last delivered. Archived employees show their face, role and coding agent.

### Changed

- **Auto-approve** now runs everything except deleting, secret files, anything outside the project, and pushing or publishing. The card says which of these it is. It works the same for every coding agent; OpenCode's commands used to ask every time. An employee on **Ask first** keeps the old, narrow rule in groups and schedules. Retinue tells you once if you have employees on it.
- **Separate copies:** a board task and a scheduled run work in their own copy of the project when somebody already works there, as the CEO's tasks did, and end with a merge card. A second attempt goes on in the first one's copy.
- **Hiring:** a ready-made employee starts on Auto-approve instead of Ask first.
- **Schedules** of an employee on Auto-approve wait for you when they come to one of those, instead of being refused. The wait does not count towards the time limit.
- **Working line:** each working employee shows one mark, one sentence that says what is happening, and one timer. The pinned plan stays.
- **Quit and Pause all:** Quit asks first when work is running. Pause all also holds the task board and shows a banner until you resume.
- **Codex:** versions 0.180 and newer ask you again, instead of an automatic reviewer.
- **Privacy page:** it says where usage data goes (off by default; when on, it goes to a server the author runs) and lists every service Retinue contacts. It also says that an agent set to **Keep up to date** installs later updates on its own, checked every six hours.
- **Phone:** it sends each message once and keeps drafts. It no longer offers "Always" for an approval. Group events are not sent to paired devices.
- **CEO's cards on the phone:** a "Chat and approve" device shows every proposal in full and can approve or reject it as it stands. A project without a folder and a group without a project can only be rejected there. A permanent deletion waits for the computer.
- **Edits on the phone:** a waiting edit shows the first lines it changes, and the rest behind a tap. Credentials are hidden, and a file made to hold secrets is only named.
- **Connected services in Telegram:** the CEO's request to use one arrives with Allow and Deny, for that one call.
- **Coding agents Retinue keeps:** an update starts the new version once before it replaces the old one. If it does not start, the version you have stays.
- **Updates on Linux:** Retinue says "Installed. Quit and open Retinue again." instead of promising a restart that never came.
- **Telemetry:** no agent can switch it any more, not even at the owner level. The owner level's confirmation now says that it includes the terminal.
- **Repository:** the old website, the Codex test schemas, the papers on the paused native app and the generated documentation page are no longer in the repository. `npm run docs:build` makes the page.
- **Notices:** an important notice is no longer pushed out by routine ones.
- **Finished tasks** have their own section across the board, with the employee's face and the day and time.
- **A new task** says when it will wait for a free slot, or for paused tasks, instead of promising to start at once.
- **A task that waits for a usage limit** stays in line instead of starting and failing, says so and until when, and goes on by itself.
- **Approval cards** show the command, the tool and the file instead of raw data, with credentials hidden, on the desktop, the phone and in Telegram. The bell names the command too. Hidden characters, and characters that change the reading direction, are written out, so a command cannot be made to look like another.
- **Handing over after a usage limit** also offers employees on another account of the same coding agent.
- **Empty pages:** Team, Tasks and Schedules share one look.
- **Closing a terminal** asks first when a program still runs in it.
- **Hiring:** the cursor stays in the form while you type, and Retinue asks before it discards a half-filled form. After you hire someone, Retinue says so, shows them in the list and offers to give them work.

### Fixed

- A message sent into a running Claude turn that ended before it was read looked delivered. It now says so and offers **Send again**.
- When Claude or Codex crashes, Retinue names the agent and its exit code, and tries the turn again, as it already did for the others.
- An expired Claude sign-in is recognised as signed out when the conversation starts.
- "Overloaded" from a coding agent is a short retry, not a usage limit.
- After you sign in to Codex again in the app, idle conversations use the new account.
- An OpenCode conversation says when its context was compacted.
- **Allow once** on a Codex request for more access gave it nothing. It now gives what was asked, for that turn.
- **Stop** works even before the coding agent has your message, and **Stop all** stops everyone at once.
- A scheduled run that hangs no longer holds up the others.
- A result for an archived conversation arrives when you bring it back.
- Closing a conversation at work tells the task, group or colleague that was waiting for it.
- When Codex, OpenCode, Grok or Antigravity cannot start, Retinue says why. An agent that logs a lot no longer loses its error output part-way through.
- Codex no longer waits for ever on a request that Retinue cannot answer.
- The words and usage of an OpenCode sub-agent no longer count as the employee's own.
- Sending an image no longer holds up other conversations while it is copied.
- A failed download of a speech model no longer spoils the next attempt.
- Sign-in windows open in more Linux terminal programs, among them GNOME's, KDE's, Alacritty and kitty.
- A small scroll up just after you sent a message was pulled back down.
- The bell shows its error mark beside a conversation that stopped with an error. It was there but could not be seen.
- A project copy made for a task now says when uncommitted changes are not in it.
- The message box was locked while an approval, a stop or another short action was under way.
- Returning to a conversation, or a lost connection, no longer drops the earlier messages you had loaded.
- The employee's ID badge left an empty space while its 3D version loaded or could not start. The flat badge now stays until then.
- After a reload, opening the terminal started a second shell beside the one that was still running.
- The highest bar of a chart could run past the top, into the title.
- Two accounts of the same coding agent no longer overwrite each other's usage limits.
- Text written from right to left (Arabic, Hebrew) starts on the right, in messages and in the message box.
- Themes: text that was too faint, a terminal whose red, green and amber were not the theme's, and a focus ring that disappeared in Windows high-contrast mode.
- Turning a theme on or off while Tasks, Usage or Schedules was open could replace the window with the error screen.
- In the Desk layout under a theme, the right edge of the details panel was cut off, and a waiting request had square corners against the round message box.
- An approval card belongs to the conversation it is in. Its shortcut and focus no longer reach another employee's request.
- A second question no longer starts with the first question's answers in the companion.
- An employee on a named account, or with a stored secret, could not start. Its own environment values were refused.
- A new conversation that held only attachments was deleted when you left it.
- **Stop and send** could send another conversation's unfinished message. An approval elsewhere could move you to another employee while you were typing.
- A message that could not be sent comes back to its box with everything attached to it, in front of anything typed since. A conversation on another machine keeps what you were writing.
- A conversation opened from the bell, Ctrl+K, search, the tray or a notification stayed hidden behind the page you were on.
- Leaving an employee's page with unsaved changes asks first, whichever way you leave.
- A half-written answer to an employee's question was lost when you opened another conversation.
- What finished while the window was closed is marked unread again.
- Allowing a connected service's call after it had stopped waiting did nothing: the next try asked again. The answer now counts for that same call for ten minutes.
- On the phone, one card that needs the computer hid every approval behind it.
- Approvals on the phone had lost their styling. The buttons are now large enough for a finger.
- **Reduced** motion, under Settings › Appearance, now also stops the characters, dialogs, smooth scrolling and the effort meter.
- A schedule that paused itself gave the wrong number of failed runs.
- After an agent crashed or restarted, later messages in that conversation were stopped at 45 seconds.
- Claude was stopped while it was still thinking, or while it waited for a busy service.
- After you answered one of two approvals, the agent was stopped while it waited for the other.
- A conversation paused by a usage limit carries on when the limit resets, at the time Claude gives, or straight away when you spend a reset credit.
- A long answer to an agent's question did not reach it, and neither did the answers after it.
- A finished task's merge offer lapsed after a day. It now waits until you answer it.
- Installing Claude Code or Codex failed on a slow connection.
- The first message after a full conversation was refused with "session is already active". It now continues on a fresh session.
- The Send button stayed off for a message that held only files.
- The menu on a message ran off the right edge.
- **Pause all** reported success inside the red error box.
- Programs started from the AppImage get a clean environment, so git, node and the coding agents no longer load the app's own libraries.
- Stop ends the commands an agent started. Stopping the CEO starts nothing.
- Linux packages (deb and AppImage) start their own background service. 0.3.1's packages could not find it.
- New project's Create, Clone and Find buttons had lost their styling. The page could slide sideways in Stone.
- A direct connection is no longer called Tailscale.
- Short messages stay on one line in Desk, and the colon is readable on Linux.
- In a narrow window the details panel no longer scrolls sideways.
- Under an installed theme, question cards and the status pill use the font you chose.

### Security

- An agent can no longer schedule a permanent deletion, answer a question for you, or move a conversation to Bypass without your confirmation.
- An approval can be answered only from the request on screen.
- A made-up request header no longer avoids the sign-in limit on the public listener.
- One-shot prompt files are readable by their owner only.
- In Auto, an agent could read a file outside the project through `git diff` without asking you.
- A connected agent can no longer set a project's set-up script or trust its `.retinue.json`, switch off a connector's approval card, or answer for you for good on a linked computer.
- A paired phone could fetch an agent's thinking, commands and file paths from past events.

## [0.3.1] - 2026-12-16

Full notes: [docs/releases/0.3.1.md](docs/releases/0.3.1.md).

- Groups show a failed turn with **Open conversation**. A member's prompt is smaller.
- **Ask the CEO** opens a normal conversation with your CEO, which runs on a working model if the CEO's own model fails.
- A coding agent that has lost its session is opened again and your message is resent. If the session is gone for good, a new one starts with a summary.
- Corners that had gone square are rounded again.

## [0.3.0] - 2026-12-15

Full notes: [docs/releases/0.3.0.md](docs/releases/0.3.0.md).

- **Groups:** start a group in the sidebar, name it, choose its project and members, and write to all of them in one thread. `@Name` asks one member, `@everyone` asks all of them.
- A failed turn says what Retinue already tried, and offers to ask the CEO about it.
- Seven new themes, including **Workspace**, and a gallery on the Themes page.
- Two new icon packs, Iconoir and Hugeicons, and a Multicolour choice for Kubai icons.
- The thinking loader beside a working employee follows what it is doing.

## Beta releases

Dates are the dates of each release tag. Newest first within each series.

### 0.2.0 betas

| Version | Date | What it was about | Full notes |
| --- | --- | --- | --- |
| 0.2.0-beta.25 | 2026-12-14 | A quieter conversation, edit your last message, mute a project, and notifications that say what is asked. | [notes](docs/releases/0.2.0-beta.25.md) |
| 0.2.0-beta.24 | 2026-12-14 | Smoother animation, settled chats that clear many at once, and an optional wait before settled chats are deleted. | [notes](docs/releases/0.2.0-beta.24.md) |
| 0.2.0-beta.23 | 2026-12-13 | A reopened conversation no longer repeats itself. | [notes](docs/releases/0.2.0-beta.23.md) |
| 0.2.0-beta.22 | 2026-12-13 | Sign in to every coding agent inside the app, usage limits for all five coding agents, and clearer turns. | [notes](docs/releases/0.2.0-beta.22.md) |
| 0.2.0-beta.21 | 2026-12-04 | A new installer, lined-up coding-agent updates, and approval cards that clear themselves when they can no longer be answered. | [notes](docs/releases/0.2.0-beta.21.md) |
| 0.2.0-beta.20 | 2026-12-02 | A reply's paragraphs stay apart. | [notes](docs/releases/0.2.0-beta.20.md) |
| 0.2.0-beta.19 | 2026-12-01 | Conversation titles for every coding agent, suggested prompts beyond Claude and Codex, and watching a command run. | [notes](docs/releases/0.2.0-beta.19.md) |
| 0.2.0-beta.18 | 2026-11-30 | The CEO can act without asking, bulk tasks take one click, and the window shows what the team is doing. | [notes](docs/releases/0.2.0-beta.18.md) |
| 0.2.0-beta.17 | 2026-11-30 | Pi sign-in (Pi has since been removed as a supported agent), a clearer change review, and a lighter window. | [notes](docs/releases/0.2.0-beta.17.md) |
| 0.2.0-beta.16 | 2026-11-29 | The CEO as an orchestrator, a terminal in the browser tab, and Professional mode without employee words. | [notes](docs/releases/0.2.0-beta.16.md) |
| 0.2.0-beta.15 | 2026-11-28 | Retinue on Linux, Retinue in the browser, and a cleaner sidebar. | [notes](docs/releases/0.2.0-beta.15.md) |
| 0.2.0-beta.14 | 2026-11-25 | Professional mode, settled conversations, and Settings as a dialog. | [notes](docs/releases/0.2.0-beta.14.md) |
| 0.2.0-beta.13 | 2026-11-24 | Calmer Haze motion, a cleaner other-devices view, and a closer browser preview. | [notes](docs/releases/0.2.0-beta.13.md) |
| 0.2.0-beta.12 | 2026-11-24 | Other machines' employees open like your own, and Haze gets motion and fixes. | [notes](docs/releases/0.2.0-beta.12.md) |
| 0.2.0-beta.11 | 2026-11-23 | The Haze look, and OpenCode no longer holds up the launch screen. | [notes](docs/releases/0.2.0-beta.11.md) |
| 0.2.0-beta.10 | 2026-11-22 | Retinue adds itself to your coding agents, and OpenCode employees start reliably again. | [notes](docs/releases/0.2.0-beta.10.md) |
| 0.2.0-beta.9 | 2026-11-22 | Employees on Antigravity can start and run conversations. | [notes](docs/releases/0.2.0-beta.9.md) |
| 0.2.0-beta.8 | 2026-11-22 | Antigravity's sign-in shows correctly, and scanning for coding agents is faster. | [notes](docs/releases/0.2.0-beta.8.md) |
| 0.2.0-beta.7 | 2026-11-22 | Install and update coding agents from inside Retinue, and import earlier conversations. | [notes](docs/releases/0.2.0-beta.7.md) |
| 0.2.0-beta.6 | 2026-11-22 | Long conversations open and scroll much faster, and the app starts sooner. | [notes](docs/releases/0.2.0-beta.6.md) |
| 0.2.0-beta.5 | 2026-11-18 | Retinue on several computers at once: the same conversations live on a laptop, a home computer, a server and a phone. | [notes](docs/releases/0.2.0-beta.5.md) |
| 0.2.0-beta.4 | 2026-11-14 | Employees can use a browser and a server computer, bring in conversations from Claude Code, Codex and OpenCode, and show task lists. | [notes](docs/releases/0.2.0-beta.4.md) |
| 0.2.0-beta.3 | 2026-11-13 | Work with employees on your other machines. | [notes](docs/releases/0.2.0-beta.3.md) |
| 0.2.0-beta.2 | 2026-11-13 | Watch the computer on your server from inside Retinue, and take control when needed. | [notes](docs/releases/0.2.0-beta.2.md) |
| 0.2.0-beta.1 | 2026-11-13 | Queued messages are easier to manage, a usage limit no longer ends work, and employees can use a computer on your own server. | [notes](docs/releases/0.2.0-beta.1.md) |

### 0.1.0 betas

Bots were called "blobs" in these notes. The wording of each note is kept as it was published.

| Version | Date | What it was about | Full notes |
| --- | --- | --- | --- |
| 0.1.0-beta.52 | 2026-11-10 | An installer fix: reinstalling by hand no longer uninstalls first. | [notes](docs/releases/0.1.0-beta.52.md) |
| 0.1.0-beta.51 | 2026-11-10 | Profile photos, hiring with a personality and skills, and interactive views. | [notes](docs/releases/0.1.0-beta.51.md) |
| 0.1.0-beta.50 | 2026-11-03 | A sidebar fix, a quieter startup, and a Projects view. | [notes](docs/releases/0.1.0-beta.50.md) |
| 0.1.0-beta.49 | 2026-11-02 | Speed again, with the biggest cause found so far fixed. | [notes](docs/releases/0.1.0-beta.49.md) |
| 0.1.0-beta.48 | 2026-11-01 | Speed. | [notes](docs/releases/0.1.0-beta.48.md) |
| 0.1.0-beta.47 | 2026-11-01 | A facelift with fewer tabs and less text. | [notes](docs/releases/0.1.0-beta.47.md) |
| 0.1.0-beta.46 | 2026-10-31 | Sub-bots: ask a bot for a fleet and watch each one work. | [notes](docs/releases/0.1.0-beta.46.md) |
| 0.1.0-beta.45 | 2026-10-31 | Accounts, secrets, webhooks, phone notifications and more coding agents. | [notes](docs/releases/0.1.0-beta.45.md) |
| 0.1.0-beta.44 | 2026-10-31 | Approvals and settings, generated pictures, a review screen for changes, and use across two Windows computers. | [notes](docs/releases/0.1.0-beta.44.md) |
| 0.1.0-beta.43 | 2026-10-30 | Bots work across projects, one conversation at a time. | [notes](docs/releases/0.1.0-beta.43.md) |
| 0.1.0-beta.42 | 2026-10-30 | OpenCode bots fixed, a connected Claude Code session can edit bots, and the start of bots across projects. | [notes](docs/releases/0.1.0-beta.42.md) |
| 0.1.0-beta.41 | 2026-10-29 | The Retinue MCP: a Claude Code session can see and work with your bots. | [notes](docs/releases/0.1.0-beta.41.md) |
| 0.1.0-beta.40 | 2026-10-28 | A polish release from the owner's review. | [notes](docs/releases/0.1.0-beta.40.md) |
| 0.1.0-beta.39 | 2026-10-28 | The Manager works with teammates like a team, Retinue recovers when something stops, and two looks remain: Haze and Stone. | [notes](docs/releases/0.1.0-beta.39.md) |
| 0.1.0-beta.38 | 2026-10-25 | Scheduled tasks with images, one resizable companion, words while dictating, and the Whistle dictation engine. | [notes](docs/releases/0.1.0-beta.38.md) |
| 0.1.0-beta.37 | 2026-10-24 | The Haze look, and the Tasks board. | [notes](docs/releases/0.1.0-beta.37.md) |
| 0.1.0-beta.36 | 2026-10-19 | A fix-only release: the looks of beta.35 now apply in the installed app. | [notes](docs/releases/0.1.0-beta.36.md) |
| 0.1.0-beta.35 | 2026-10-19 | The look wave: the Retinue look (later called Frost), Pop and Dot, and Legacy kept. | [notes](docs/releases/0.1.0-beta.35.md) |
| 0.1.0-beta.34 | 2026-10-18 | Claude conversations resume after a restart, and a permission can change mid-conversation. | [notes](docs/releases/0.1.0-beta.34.md) |
| 0.1.0-beta.33 | 2026-10-18 | Remote pairing completes on Tailscale and Direct, and a bot without a conversation opens cleanly. | [notes](docs/releases/0.1.0-beta.33.md) |
| 0.1.0-beta.32 | 2026-10-18 | Fixes, slash commands, and automatic updates. Install this version by hand once. | [notes](docs/releases/0.1.0-beta.32.md) |
| 0.1.0-beta.31 | 2026-10-17 | Fixes and polish, a way to reach your bots from a phone without Tailscale, and the Manager. | [notes](docs/releases/0.1.0-beta.31.md) |
| 0.1.0-beta.30 | 2026-10-17 | A faster app after the first load, many conversations per bot, a shared skills pool, backup and restore, and Remote over Tailscale. | [notes](docs/releases/0.1.0-beta.30.md) |
| 0.1.0-beta.29 | 2026-10-15 | The first release under the Retinue name: a new look system, a guided tour, a rebuilt bot editor, companion upgrades and resilience work. | [notes](docs/releases/0.1.0-beta.29.md) |
| 0.1.0-beta.28 | 2026-10-14 | Layout fixes for beta.27. | [notes](docs/releases/0.1.0-beta.28.md) |
| 0.1.0-beta.27 | 2026-10-14 | OpenCode 2 usage and sign-in, simpler dictation, model names with the provider icon, and a reworked companion mode. | [notes](docs/releases/0.1.0-beta.27.md) |
| 0.1.0-beta.26 | 2026-10-14 | OpenCode 2 follow-up for conversations. | [notes](docs/releases/0.1.0-beta.26.md) |
| 0.1.0-beta.25 | 2026-10-14 | OpenCode 2 follow-up: the model catalogue. | [notes](docs/releases/0.1.0-beta.25.md) |
| 0.1.0-beta.24 | 2026-10-14 | A hotfix for OpenCode 2 and for Codex team instructions. | [notes](docs/releases/0.1.0-beta.24.md) |
| 0.1.0-beta.23 | 2026-10-14 | Fixes and polish for fresh installs. | [notes](docs/releases/0.1.0-beta.23.md) |
| 0.1.0-beta.22 | 2026-10-14 | A dictation release, with the opt-in cloud engine. | [notes](docs/releases/0.1.0-beta.22.md) |
| 0.1.0-beta.21 | 2026-10-13 | A performance release, and one dictation change. | [notes](docs/releases/0.1.0-beta.21.md) |
| 0.1.0-beta.20 | 2026-10-13 | Fixes from the owner's review of beta.19. | [notes](docs/releases/0.1.0-beta.20.md) |
| 0.1.0-beta.19 | 2026-10-13 | A large feature beta from the improvement plan. | [notes](docs/releases/0.1.0-beta.19.md) |
| 0.1.0-beta.18 | 2026-10-12 | A repair action for an incompatible saved effort, and explicit model choices. | [notes](docs/releases/0.1.0-beta.18.md) |
| 0.1.0-beta.17 | 2026-10-11 | An OpenCode recovery fix, and coding-agent health shown on bots. | [notes](docs/releases/0.1.0-beta.17.md) |
| 0.1.0-beta.16 | 2026-10-11 | Side conversations close back to the original, and coding agents are checked at startup. | [notes](docs/releases/0.1.0-beta.16.md) |
| 0.1.0-beta.15 | 2026-10-11 | Effort levels match what each coding agent reports, and a steadier slider. | [notes](docs/releases/0.1.0-beta.15.md) |
| 0.1.0-beta.14 | 2026-10-10 | Messages in the order they happened, and tool activity hidden by default. | [notes](docs/releases/0.1.0-beta.14.md) |
| 0.1.0-beta.13 | 2026-10-10 | Projects first in the sidebar, bots grouped by project, role labels, and a team lead. | [notes](docs/releases/0.1.0-beta.13.md) |
| 0.1.0-beta.12 | 2026-10-08 | A floating dictation bubble and dictation sounds. | [notes](docs/releases/0.1.0-beta.12.md) |
| 0.1.0-beta.11 | 2026-10-08 | On-device dictation with Ctrl+E, in the composer and the companion. | [notes](docs/releases/0.1.0-beta.11.md) |
| 0.1.0-beta.10 | 2026-10-07 | Separate model and effort controls in the composer, and provider usage meters. | [notes](docs/releases/0.1.0-beta.10.md) |
| 0.1.0-beta.9 | 2026-10-06 | Saved conversations resume after a reopen, and each keeps its model and effort. | [notes](docs/releases/0.1.0-beta.9.md) |
| 0.1.0-beta.8 | 2026-10-06 | Provider quota meters for Codex, Claude Code and OpenCode Go. | [notes](docs/releases/0.1.0-beta.8.md) |
| 0.1.0-beta.7 | 2026-10-06 | Budget enforcement, monetary pricing and cost analytics retired. Token usage analytics and a Codex quota meter kept. | [notes](docs/releases/0.1.0-beta.7.md) |
| 0.1.0-beta.6 | 2026-10-04 | OpenCode sign-in detection and gateway naming. | [notes](docs/releases/0.1.0-beta.6.md) |
| 0.1.0-beta.5 | 2026-10-04 | A launch intro with startup checks, and the companion off by default. | [notes](docs/releases/0.1.0-beta.5.md) |
| 0.1.0-beta.4 | 2026-10-04 | Renaming, archiving, deleting and marking conversations unread, and model lists with their source. | [notes](docs/releases/0.1.0-beta.4.md) |
| 0.1.0-beta.3 | 2026-10-03 | One-page bot editor, favourite bots, and pinned projects and conversations at the top of the sidebar. | [notes](docs/releases/0.1.0-beta.3.md) |
| 0.1.0-beta.2 | 2026-10-02 | Interface redesign. | [notes](docs/releases/0.1.0-beta.2.md) |
| 0.1.0-beta.1 | 2026-10-02 | First beta. | [notes](docs/releases/0.1.0-beta.1.md) |

[Unreleased]: https://github.com/sico-vibes/retinue/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/sico-vibes/retinue/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/sico-vibes/retinue/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/sico-vibes/retinue/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/sico-vibes/retinue/compare/v0.2.0-beta.25...v0.3.0
