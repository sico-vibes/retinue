# Retinue collaboration instructions

**Every agent, whatever the model: before working in this repository, read `.claude/skills/retinue-development/SKILL.md` and the reference it points to for your task. Before you report a task done, update that skill with anything the task taught (a fix and its root cause, a changed design rule, a new pattern, a changed tool or gate), as its "Keep this skill current" section describes. If your sandbox is read-only, put the proposed update in your report.**

# Amendment (26 December 2026): Auto-approve runs all but a short list

Owner decision of 26 December 2026 (live session). The owner's words: "Auto approve means approve everything", then "All but the dangerous". The contract is `docs/reference/approval-modes.md`, last section.

- **Auto-approve asks only about** deleting files, secret files, anything outside the project, and pushing or publishing, plus what Retinue cannot read. It is the same for every coding agent.
- **Only where the owner chose it.** A group turn or an unattended run of an employee on Ask first or Auto-accept edits keeps the narrow classifier. So does a run whose prompt carries text from a web link.
- **An unattended run waits** for the owner at the short list instead of being refused, outside its time limit. It is still never `bypass`.
- **Vault, `owner_*`, `computer_*`, `browser_*`, connectors and saved rules are unchanged.**

# Amendment (26 December 2026): what a phone and Telegram may answer

Owner decisions of 26 December 2026 (live session). They amend the 16 November amendment ("Approvals from chat, as buttons") and the phone's rules in `docs/remote/THREAT_MODEL.md` sections 21, 23 and 34.

- **Telegram may answer a connected service's card**, one call at a time and never for good. A paired phone and an outside agent still may not.
- **A phone that may approve reads the text of a waiting edit:** its first lines, the rest behind a tap. Telegram gets the file and the size only.
- **A phone that may approve decides every CEO proposal**, stated in full and never edited there. A permanent deletion still waits for the computer.

# Amendment (12 December 2026): opt-in telemetry, content-free

Owner decision of 12 December 2026 (live session). The owner's words: "Sure and the data should store in the supabase under my muzan VPS". It adds one egress path.

- **Off until the owner turns it on** (`telemetry.enabled`). Never on by default, never turned on by an update, and never from a remote device, chat or Full access. `tiers.json` class `never`.
- **Only counts and codes:** the app version, the OS family, event names from a fixed allowlist (MCP tool names, RPC method names, screens), outcome and error classes, durations, and which coding agent was involved. Never message text, prompts, tool output, file paths, project, repository or bot names, account names or emails, tokens or environment values.
- **A random install id** that the owner can reset at any time, linked to no account.
- **Sent in batches over HTTPS to one endpoint the owner runs:** `https://dashboard.synthet.me/database/functions/v1/retinue-telemetry`, a Supabase edge function on the owner's VPS. Recorded in `docs/remote/THREAT_MODEL.md`. Nothing else leaves the machine.
- **Visible and deletable:** Settings shows exactly what is waiting to be sent, and the owner can clear it.
- **Temporary.** Telemetry is an experimental development aid for debugging and troubleshooting, carries the Experimental badge, and is removed before the official (non-beta) release.

# Amendment (11 December 2026): usage limits for every coding agent, and reset credits

Owner decisions of 11 December 2026 (live session, after Grey's report on how T3 Code reads usage). The owner's words: "approve all six usage decisions, one switch". It extends the 30 October usage-bar sign-in exception to these paths only.

- **Grok Build usage.** The daemon runs `grok usage --json` and reads only its JSON. It never opens, reads or copies Grok's token files, and no key is asked for.
- **Antigravity usage.** The daemon runs `agy usage --json` and reads only its JSON. It never opens, reads or copies Antigravity's token files.
- **Claude reset credits, read.** With the sign-in the Claude usage bar already reads, the daemon asks Anthropic's own usage endpoint for the reset credits, and reads `.claude.json` for the organization id only.
- **Spending a reset credit is a write on the owner's account.** For Claude and Codex it happens only from a card the owner approves in the window, never under Full access, from an automation, a remote device or a chat channel; `tiers.json` class `never`.
- **Usage follows the account.** A bot on a named account reads that account's folder (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, OpenCode's XDG folders), so its bars are its own account's.
- **One switch.** All of it stays behind `usage.readCliSignIns`, off by default. No credential is stored, logged, backed up or returned, and none leaves for any host but its provider's own.

# Amendment (13 December 2026): everything in Retinue, native to agents

Owner decision of 13 December 2026 (live session): "approve the plan as written", for `docs/plans/mcp-full-control-plan.md`, with "keep the vault and computer rules". The owner's goal: "everything in the app … should be native to other agents … which in return will allow the CEO or any employee inside Retinue to have full control over the application to do whatever I ask for." It amends the MCP's reach (the 39 tools of `crates/retinue-daemon/src/external.rs`) for this path only. The rows are `docs/remote/THREAT_MODEL.md` section 32.

- **Every daemon method is an agent action or an excluded one, by name.** `crates/retinue-daemon/src/agent_actions.json` holds one row per method: allowed at a level, or excluded with its reason. A parity test fails the build when a method has no row. Agents reach the allowed rows through two tools, `retinue_actions` (search the catalog) and `retinue_call` (run one action through `dispatch()`, the window's own path). The 39 existing tools stay.
- **A fourth level, owner.** Above viewer, chat and operator: app settings and toggles, runtime installs and updates, chat apps, Remote, backups and accounts. It is off until the owner turns it on in Settings, after a confirmation that says what it means.
- **Excluded, whatever the level:** vault values and vault item writes (16 November rules stand), every `owner_*` and `computer_*` grant and the `experimental.ownerComputer` switch (14 November rules stand), any change to an agent's own reach (MCP tiers, Full access, rotate, enable or disable), secret values (names and attaching an existing secret are allowed), daemon shutdown or restart, and (24 December 2026) a project's overrides and trusting or writing its `.retinue.json`, because each can start a set-up script with no card. Since 26 December 2026 also the telemetry switch (`telemetry.setEnabled`); the terminal stays allowed at the owner level.
- **Permanent deletion asks.** Archiving runs directly. Purging an employee, deleting a conversation or project for good, or deleting a backup posts a card naming what goes, even at owner level, unless the owner turns on "Allow permanent deletion without asking" under Full access (off by default).
- **Every call is recorded, content-free:** client, action, outcome and duration in the external activity list. No parameter values and no message text.

# Amendment (10 December 2026): installable themes and a modular look

Owner decisions of 10 December 2026 (live session). The owner's words: "add the functionalities of installing themes and have that as the first theme that we are able to install … a theme market that will be coming up soon", "it's only experiment, so it's not official yet", and "control from the settings the corner width overall … animations … reduced … speed up … slow them down … the icon pack … colored icons … mixed … fonts combinations … font size … spacing". It amends the 27 October "only Haze and Stone remain" and the 29 November "one corner size" rules for this path only.

- **Themes install, as data.** A theme is a `retinue-theme` JSON package: values for an allowlisted set of Retinue's own tokens (`--surface-*`, `--text-*`, `--line*`, `--status-*`, `--font-*`, `--corner`, `--shadow-pop`), light and dark, optional defaults (corners, fonts, motion, icons), an optional built-in kit id, and a restricted CSS string. Installed themes are kept in the setting `appearance.themes`; the applied one is `appearance.themePack`. Haze and Stone stay the official looks, and a theme layers on top of one.
- **A theme never brings code.** A theme's CSS may not `@import`, may not load any `url()` but a `data:image/` one, and may not use `expression`, `javascript:` or `behavior`. It is size-capped and scoped to the theme. Component changes are kits compiled into Retinue (first: `uilibrary`), which a theme may only name. This keeps a future theme market from running anything on the owner's machine.
- **The first theme is "Library (experiment)",** built from UI Library's free MIT components (uilibrary.dev; never its Pro blocks, whose licence forbids a public repository and a design system others build with) and, where something is missing, Retinue's own parts drawn to that library's footprint. It may use designme.dev's MIT components (first: the animated Banner, on Settings and Usage). It is marked experimental and is never the default.
- **Appearance is modular.** Besides the existing corners, fonts, text size, density and accent: motion (Reduced, Slow, Default, Fast; Reduced also follows the system), a heading font paired with the UI font, and icon packs (a pack for the whole window, or a mix: one for the sidebar and navigation, another inside conversations and pages), including Kubai Icons (MIT) in colour and animated.
- **Under an installed theme, the design language bends.** Its shadows, rings and radius scale apply while it is on; Haze and Stone keep every rule in `design-language.md`.

# Amendment (4 December 2026): browser sign-in for every coding agent, without a terminal

Owner decision of 4 December 2026 (live session). The owner's words: "Yes swtich them and the same for grok bot and antigravity as well". It amends the 3 December rule that Claude Code, Codex and OpenCode "keep the terminal-window sign-in", and extends the 3 December in-app sign-in to them on the same terms.

- **The CLI's own login, started by Retinue with no window.** Settings starts the vendor's own login command as a child of the daemon: `claude auth login`, `codex login`, `grok login --oauth` (the browser login; `--device-auth` stays as "Use a code instead"), `agy acp --login` (as T3 Code does), and for OpenCode `opencode auth login openai --method chatgpt-browser` and `opencode auth login github-copilot --method device` (with `--answer deploymentType=github.com`, which is not a secret). The CLI opens the browser to the vendor's own page and catches the answer itself; the credential is written by the CLI in its own place.
- **Retinue never holds the token.** It is not OpenBot's design (OpenBot runs the vendor's OAuth itself and keeps the plan token): Retinue reads the child's output for the sign-in link on the vendor's host and a device code only, writes a code the owner pastes to the child's stdin (Antigravity, and Claude when its page shows one), never stores or logs the link, the output or the code, and confirms success with the CLI's own status (`claude auth status`, Codex's account read, `opencode auth list`, the ACP probe).
- **An account folder works the same way.** A named account starts the same command with its folder's environment (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, OpenCode's XDG folders).
- **API keys stay out of the command line.** OpenCode providers that take only an API key (Anthropic, OpenCode Go, and the rest) keep the terminal, because a key passed as `--answer` would sit on a command line.

# Amendment (3 December 2026, later): Antigravity's sub-agents, and auto-merge

Owner decisions of 3 December 2026 (live session, after T3 Code's `AntigravityChildWork.ts` was read). The owner's words: "Yes record the amendment and start that antigravity fix", and "there should be an option to allow auto-merge … and a warning that comes up for the user to confirm that they agree on this and what it means".

- **Retinue may read Antigravity's own session records, read-only, to follow its sub-agents.** Since agy 1.5 a sub-agent outlives its `invoke_subagent` call and ACP reports no end for it. The daemon may read, for an Antigravity conversation it runs, that session's records in Antigravity's profile folder (the session database opened read-only, the session's inbox and the sub-agents' `transcript.jsonl`), to know which sub-agents are still working, to keep the turn open until they settle, and to show their steps as a read-only sub-agent group. Every read has a size cap, the content is treated as untrusted, a sub-agent is shown only when the parent's own record proves the parent launched it, and when the records prove nothing Retinue assumes none are running. It never reads a credential or token file, never writes there, and never stores, logs or forwards a transcript beyond the conversation's own normalized tool rows. A turn held open for sub-agents still ends on Stop, on the existing inactivity timeout, and after 30 minutes at most.
- **Auto-merge, per repository, off until the owner turns it on.** This amends the 30 November rule that the merge offer after a task always stays a card. From a merge card (and project settings) the owner may turn on auto-merge for that repository after a confirmation that says what it means. While it is on, a finished task whose copy merges cleanly into its base (fast-forward or a merge git completes with no conflict, base checkout clean) is merged at once, its copy removed as an approved merge would, and one `Merged automatically: …` note is posted. A conflict, a dirty base or any error still posts the card. Auto-merge never pushes, never touches another repository, is `tiers.json` class `never` to change, and turning it off takes effect for the next task.

# Amendment (3 December 2026): five coding agents, and updates that say so

Owner decisions of 3 December 2026 (live session, after Grey's report in `docs/research/providers-2026-12/`). It retires the 16 November "Pi, with keys held by Retinue" rule and the 29 November "Pi signs in with the owner's account" amendment: both stay below as history, and nothing they allowed remains in the code.

- **Retinue supports exactly five coding agents:** Claude Code (`claude`), Codex (`codex`), OpenCode (`opencode`), Antigravity (`antigravity`, command `agy`) and Grok Build (`grok`). The owner's words: "Claude, Codex, OpenCode, AGY, Grok Build aka cursor as these what we will be supporting fully from now on, remove any additional including Pi". xAI renamed Cursor to Grok Build; its CLI is `grok` (ACP through `grok agent stdio`), so the legacy `cursor` row (`agent acp`) goes with Pi, Qwen and the rest.
- **Nothing the owner made is deleted.** A bot or conversation stored with a removed agent keeps loading and says the agent is no longer supported; creating or switching to one is refused. Retinue deletes only its own `Retinue/pi/*` Credential Manager entries, never Pi's own files.
- **Coding-agent updates show above the sidebar's bottom row.** When an installed agent has a newer version, a notice lists each one with both versions and **Update all** runs them through the existing `runtime.install` path (`runtime.updates.*`, tiers `never` except the read-only list). It skips an agent with a running turn and one whose download host the owner has not approved yet, and says why.
- **Sign-in stays the CLI's own.** Each agent signs in with its own login command in its own process; Retinue never reads, stores or forwards the credential and asks the CLI or the protocol for status. Claude Code, Codex and OpenCode keep the terminal-window sign-in.
- **In-app sign-in for Antigravity and Grok Build (owner, 3 December 2026: "Yes, approve it").** Settings may start the vendor's own login command (`agy acp --login`, `grok login --device-auth`) as a child of the daemon and read its standard output for **one thing only: a line that is the sign-in URL** (and, for a device code, the short code printed beside it), validated against the vendor's host before it is shown. The code the owner pastes is written to that child's stdin. Retinue never reads a token, never parses an escape sequence, never retries, and never stores or logs the URL, the output or the code. The credential is written by the CLI in its own place; success is confirmed by the CLI's own status or the ACP probe. `account.signIn.*` is `tiers.json` class `never` and its event `drop`. This amends "no scraping the provider's terminal" for these two commands only.

# Amendment (30 November 2026): the CEO acts on its own under Full access

Owner decisions of 30 November 2026 (live session, four answers). It amends the Full access rules and the 16 November amendment's proposal cards for this path only; the contract is `docs/reference/approval-modes.md`.

- **Full access means no proposal cards for the CEO.** With `bypass` on the CEO conversation, its own proposals (project, bot, task, hire, update, permission, playbook, profile) apply at once through the same path `proposal.decide` uses, are recorded as approved, and post one `Done (Full access): …` note. Only `ask_user` questions, a choice between options and plan approval may ask.
- **Four things stay cards:** the merge offer after a task, a new project with no folder chosen (any refusal returns the error so the CEO asks instead), a locked preference, and `open_issue` — the one action that leaves the machine.
- **A new CEO starts at Auto.** Onboarding and "Hire your CEO" create it at `auto`, and `manager.ensure` supplies `approvalMode: "auto"` when the request omits it. Full access stays a switch the owner turns on, never the default.
- **Task cards group.** `assign_task` stamps a `groupId` (a named `group`, else the CEO turn), a group posts one notice when its last card is decided, and `proposal.decideAll {groupId}` approves the batch; the window shows "Approve all N".

# Amendment (29 November 2026): Pi signs in with the owner's account

Owner decision of 29 November 2026 ("Yes, allow it", live session). It amends the 16 November "Pi, with keys held by Retinue" rule and "no copied provider authentication" for this path only. The rows are `docs/remote/THREAT_MODEL.md` P9 to P11.

- **Pi's own login, in Pi's own hands.** For a provider Pi can sign in to with an account (Pi 1.5.2: Anthropic, OpenAI, OpenRouter, GitHub Copilot, xAI, Meta, Kimi For Coding), Settings may open a terminal window running `pi auth login <provider>`. Pi opens the browser and keeps what it gets in its own `auth.json` (`PI_CODING_AGENT_DIR`, default `~/.pi/agent`).
- **Retinue never holds it.** Retinue reads only which provider names have an entry in that file, never a value, and signs out with `pi auth logout <provider>`. It never copies, stores, logs, backs up or forwards the credential, and never passes it to any child but Pi, which reads it itself.
- **The owner checks the terms.** Using a subscription through Pi is the owner's choice under each provider's own terms; the Settings page says so.
- **Desktop only.** `pi.signin.*` is `tiers.json` class `never`.

# Amendment (28 November 2026): Retinue Web, the main window in a local browser

Owner decision of 28 November 2026 ("approve", live session, after Grey's report in `docs/research/web-version/`). It amends the 17 October Remote amendment's "The daemon API is unchanged… its listeners stay on `127.0.0.1`, protected by the capability" for this path only. The lane adds its rows to `docs/remote/THREAT_MODEL.md`.

- **Retinue Web is the main window, served by the daemon to a browser on the same machine.** A second loopback listener, off until the owner turns it on (`web.enabled`, port `web.port`, default 48622), bound to `127.0.0.1` and never wide. It serves the same bundle the desktop window runs and calls `dispatch()` in-process.
- **Sign-in is a one-time link and a cookie.** The link is minted only by the desktop app or the local CLI: one use, five minutes, 256 bits, in the URL fragment, stored as a SHA-256, never logged. It becomes an `HttpOnly; SameSite=Strict` session cookie (`Secure` when the request is HTTPS). Every route checks the cookie, its revocation, `Host` (`127.0.0.1` or `localhost` at the listener's port) and, for changes and the event socket, `Origin`. No CORS. The daemon capability is never sent to the page.
- **The page has the owner's reach at that machine, with two exceptions.** It may call the whole dispatch, as the desktop window does, except that a web session can never reveal a vault value and can never start an `owner_*` or `computer_*` grant (the floating companion pill that must show a live grant cannot exist in a tab). This is a real widening: an extension or an XSS in the page could act as the owner, so the page loads no third-party script and carries a CSP.
- **It is not a Remote device.** Sessions live in their own `web_sessions` table, listed and revocable in Settings. It adds only `never` rows to `tiers.json`, is not reachable through the gateway and cannot be used from another machine.
- **Phase 1 limits, said in the product:** the tab needs the desktop app running (no background service yet).
- **The terminal may run in a tab (owner, 28 November 2026, after Grey's report in `docs/research/terminal/`).** When the terminal moves into the daemon, a signed-in Retinue Web tab may open one, with the same shells, project-scoped folder, live cap and no transcript on disk as the desktop. Terminal output never travels as a stored daemon event and never reaches the Remote gateway: a paired phone or another machine never gets a terminal.

# Rule (21 November 2026): everything is demoable

Owner directive. Every function, screen, state and error that is live in the production app must be demoable in the web preview, through its "Demo" badge and debug menu. A change that adds one adds its demo entry and preview fixture in the same change; the demo coverage test enforces it, and anything that can't be demoed is listed there with its reason. The badge and menu never ship in the production bundle.

# Amendment (17 November 2026): Retinue on many machines

Owner decisions of 17 November 2026 (live session, after Grey's report in `docs/research/multi-device/`). The goal: the laptop, the home computer, the VPS and the phone see the same sessions live, any of them can carry one on, and work can be started on any machine from the device in hand, as in T3 Code. It amends the 31 October machine-link amendment and the 17 October Remote amendments for these paths only. Each lane adds its rows to `docs/remote/THREAT_MODEL.md` section 16.

- **Another machine's conversations are not read-only.** This replaces "Another machine's conversations are read-only here. Take over is the only action. Sending a message to another machine's bot isn't part of this" (31 October): a linked machine may start, message, steer, stop and answer approvals in another machine's conversations, as the code has done since 13 November. "Only one machine runs a conversation" stands: a conversation runs where it lives, and Take over still moves it. The window still never talks to the other machine; its own daemon does, over the link.
- **Live, through the link.** A daemon may hold one event socket per linked machine (the far gateway's existing device socket, same pinned trust and token) and relay content-free change events to its window.
- **The phone works through its host.** The phone pairs with one host and may watch, start and steer work on the machines that host is linked to, at the lower of the phone's tier and the link's tier. It may never pair, link, rename or remove machines, move a conversation, or manage another machine's devices. This amends the `machine.*` "never" rows for these methods only.
- **The full work log between the owner's machines.** A device of kind `machine` may receive tool titles, commands and output; phones and browsers keep today's redaction.
- **Projects on another machine, from any of the owner's devices.** A paired device may list folders under a base folder the host's owner sets (never outside it, symlinks included, names only), register a folder there as a project, and clone any URL there. Off until the host's owner turns it on; every action is in that host's activity list. This amends "A remote device must not create projects" and the clone and folder-listing rows for this path only.
- **A machine may manage another machine's devices.** A linked machine at `operator` may read another machine's Remote status, devices and activity, revoke or rename a device or change its tier (owner, 18 November 2026: keep), and approve a waiting device with a tier, but never change its own row, never approve a machine, and never turn Remote on or off or change its method. A phone never may. This amends "every `remote.*` method" (17 October) and "approvals from remote are off by default" for this path only.
- **Offline machines.** Other devices show an offline machine's last known conversations, greyed and read-only, held in memory.
- **Headless Linux daemon for the VPS.** `retinued` may run headless on Linux. There, as in T3 Code's server, secrets live in owner-only files (folder `0700`, files `0600`) under Retinue's data folder; whenever a Secret Service keyring is running and unlocked, the keyring is used instead and secrets in files move into it (owner, 18 November 2026). This amends "values live in Windows Credential Manager" for Linux only. Never in the database, a log, a backup or a diagnostics bundle.
- **The list keeps its machine groups.** Other machines' conversations stay in their machine groups; a merged list is an option, not the default.

# Amendment (16 November 2026): vault, chat channels and Pi

Owner decisions of 16 November 2026 (live session, after Grey's nod reports in `docs/research/n8n-nod/`). Backend by Ada lanes, frontend by the Director. Each lane adds its rows to `docs/remote/THREAT_MODEL.md`.

- **Vault: the model never holds a value.** A Vault page stores logins, cards, authenticator keys, API keys and notes. Values live in Windows Credential Manager (`Retinue/vault/<id>/<field>`), metadata in SQLite. A bot sees titles, kinds and origins only; to use an item it asks Retinue, the owner approves the card, and the daemon types the value into the browser, the linked cloud computer or (under the 14 November rules) the owner's computer. Every use, reveal and refusal goes to a content-free ledger. No value in the database, an event, a log, a backup, a diagnostics bundle, a push or a reply. `vault.*` is `never` remote.
- **Telegram and WhatsApp reach the CEO only.** Telegram uses the official Bot API by polling. WhatsApp offers both WhatsApp Web (QR, unofficial, the owner accepts the ban risk) and the official Cloud API; the owner chooses in Settings. One paired sender per channel, approved on the desktop; groups are refused. Inbound messages go to the CEO's channel conversation; only the CEO's final reply goes back, never thinking, tool output, paths or secrets. This is a new egress: prompts and replies pass through Telegram or Meta.
- **Approvals from chat, as buttons.** This amends "approvals from remote are off by default" for this path only: the CEO's approval cards arrive in the chat with Allow and Deny buttons (never a free-text or model-judged answer). A connected service's card is among them since 26 December 2026. Vault uses, `owner_*` and `computer_*` grants, Full access and settings changes are never approved from chat.
- **Pi, with keys held by Retinue.** This amends "no copied provider authentication" for this path only: Retinue may store the owner's model-provider API keys (Credential Manager, `Retinue/pi/<provider>`) and give them to a supervised Pi child at spawn, to reach Pi's providers. The keys are never logged, returned, backed up or sent anywhere but that child. It is optional and off until a key is added.

**Today's rules, each with the file and the test that enforces it: [`docs/reference/invariants.md`](docs/reference/invariants.md).** The amendments below are the history of how they got that way. Read the invariants page for what is true now; read the amendment it points to when you need the reason.

# Amendment (14 November 2026): browsers and computer control

Owner decision of 14 November 2026 ("Approve as drafted", live session; drafted by Grey in `docs/research/owner-requests-2026-11-14.md`, section 4). Bots may use a browser, drive the linked cloud computer, and — only after the owner turns it on — control the owner's own Windows computer. This amends the "never remote", "no copied provider authentication" and loopback rules for this path only, and adds one egress path that the threat model must now carry.

- **Cloud computer input is a tool, not a shell.** Screenshots, mouse, keyboard and scrolling are `computer_*` MCP tools executed inside the linked computer's container. They run only while the computer is linked and switched on at the moment of the call, and never in an unattended run, an automation, or a turn woken by a teammate's reply.
- **A screenshot is a media attachment, never inline bytes and never a log line.** It follows the generated-image path: `generated_media`, one image per call, the tool row carries an id and a caption, and the meta carries no path.
- **Bots browse in a Retinue profile.** The default browser is Retinue's own Chromium profile under the app's data folder, with no imported cookies or extensions. Using the owner's signed-in browser is a per-conversation opt-in, never a default, and every sign-in, 2FA, payment or post pauses for the owner.
- **The owner's computer is off until three things happen:** the Settings switch `experimental.ownerComputer` is on (off by default, and off after an update that changes the feature's shape), the owner approves a card in that conversation, and the conversation is attended. Turning the switch off releases every live grant at once.
- **A live grant is visible and stoppable.** A bar in the conversation and a floating pill in the companion both say which bot is controlling the computer; either stops it at once, as does a global hotkey, the app losing the foreground for too long, or the machine locking. A grant lasts at most 5 minutes, a turn at most 15, and 60 seconds of no action ends it.
- **Screens are sent only when the owner sends them.** The default is the accessibility tree with password fields masked. A picture of the screen goes to a provider only after the owner sees that exact frame and approves it. Never on a timer, never on a loop, never for every step.
- **What is recorded is content-free:** the app name, the action class and a count ("typed 12 characters"). Never a screenshot in a log, a backup, a diagnostics bundle or a push payload; never the typed text; never the accessibility tree.
- **Never remote, never unattended, never Full access.** Every `owner_*` and new `computer_*` method stays `tiers.json` class `never` and its events `drop` until a streaming design exists. A remote tier, an automation or a `bypass` conversation never gets them. Full access does not cover them, because this is the capability that must keep asking.
- **A third-party driver is a supervised child.** If Retinue runs an open-source computer-use server, it runs it as its own child process behind Retinue's own tools, so the consent, the indicator, the log and the tier rules stay in the daemon. The licence and the pinned version of that server are recorded in `docs/operations/`.
- **Release gate.** `docs/remote/THREAT_MODEL.md` gains a row for "the model receives a picture of the owner's screen" and one for "a bot can act as the owner on a signed-in site", and a release that changes these defaults needs the owner's live check before it ships.

# How work is run now

The lane arrangements of 1 to 31 October 2026 (Luna, Cursor, Sol, Haiku, DeepSeek, Sonnet and Gogo lanes, wave by wave) are history, kept word for word in [`docs/history/agents-amendments.md`](docs/history/agents-amendments.md). The amendments below them that set product rules still apply. What stands from the lane history:

- **The Director** (the orchestrating Claude session) briefs, reviews every diff, runs every gate, merges and commits. It may write code itself (28 October 2026). It pushes only when the owner asks; the owner allows pushing to `main` on request (22 October 2026).
- **Lanes** (in-app bots through the Retinue MCP, Codex, OpenCode or subagents) each work in their own git worktree, never run `git commit`, and put proposed skill text in their reports.
- **Never edit the user's hooks or settings** (`~/.claude/settings.json` and the like) to make a lane run.
- **How to start lanes, use worktrees and release:** `.claude/skills/retinue-development/references/pipeline.md`.

# Amendment (31 October 2026): machine links and handoff

From the owner's plan (`docs/plans/expansion-plan-v3.md`, Phase 4), which the owner started on 31 October 2026. It adds to the Remote amendments below for this one path. The threat model is `docs/remote/THREAT_MODEL.md`, section 16.

- **A machine link is a paired device.** One daemon pairs with another through its gateway, with the same owner approval and tiers. The window never talks to the other machine. No new listener and no relay.
- **The device token** lives in a user-only file under `<data>/machines/`, never in the database, a backup, a log or a diagnostics bundle. Native links pin the certificate's fingerprint, which the owner compares before a password is sent. A password is used once and never kept.
- **`handoff.*` is new reach through the gateway.** It needs tier `operator` and device kind `machine`. It may commit a conversation's own task copy, with the owner's consent, and push its `retinue/` branch. It never forces, never pushes the base branch, and never carries host paths, environment values, thinking or tool output.
- **Only one machine runs a conversation.** Another machine's conversations are read-only here. Take over is the only action. Sending a message to another machine's bot isn't part of this.
- **A handoff never grants Full access.**
- **`.retinue.json`** does nothing until the owner trusts its exact content, and can never turn on Full access. All other overrides stay desktop-only.

# Amendment (30 October 2026): two backend lanes, and the usage-bar sign-in read

Owner directive in the live session of 30 October 2026, until the owner says otherwise. It amends the 29 October amendment (now in `docs/history/agents-amendments.md`).

- **Backend lanes:** from Phase 1, the backend may run on two in-app bots in parallel through the Retinue MCP, each in its own git worktree: Sona (Claude Sonnet 5.5, medium) and Gogo (OpenCode Go DeepSeek V4.1 Flash, high). The Director splits the work so their files overlap as little as possible, reviews each diff, merges, runs every gate and commits. Lanes never run `git commit`, and they put proposed skill text in their reports.
- **Usage-bar sign-in read, an exception to "no copied provider authentication":** to show usage bars, the daemon reads Claude Code's stored access token (`.credentials.json`) and OpenCode's stored API key (`auth.json`, or its credential database, read-only), and sends each only to that provider's own usage endpoint. It is off by default (`usage.readCliSignIns`) and needs the owner's choice. The credential is never stored, logged or copied, is held only for that one request, and the setting doesn't travel in backups. The exception covers the usage bar only. Codex's usage comes from its own app server and isn't part of this.

# Amendment (27 October 2026): two looks, fewer bot arts

Owner decision in the live session of 27 October 2026. It amends the looks and bot art in the 24 and 22 October amendments (now in `docs/history/agents-amendments.md`).

- **Looks:** only **Haze** (primary, default for new installs) and **Stone** (stored id `stone`) remain. **Frost** (stored id `frost`) is retired, together with its wallpaper and glass settings. Onboarding and Settings offer Haze and Stone. Haze gets the visual-fidelity work.
- **Bot art:** keep the **3D robot**, **Glossy**, **Hand-painted**, the AI-made **character portraits** and the **logo marks**. The **2D robot** (stored `robot-pop`, which already stood in for the flat and dot robots) and the **pixel icons** (`px-*`) are retired.
- **Migration:** a saved Frost (and the older Legacy, Pop and Dot) moves to Haze. The 2D, flat and dot robots become the 3D robot, and a pixel icon becomes the logo in the bot's colour. A Haze bot whose coding agent has no logo shows its initial. This happens in the window cache, the pre-paint script, storage startup, every look write and backup import. The daemon still *accepts* the retired values from older clients and backups, and stores what replaced them.

# Amendment (17 October 2026, later): Native Remote, without Tailscale

Owner directive (request of 17 October 2026, decisions made in planning). It amends the Remote amendment below where they differ; everything not changed here stands.

- **Two methods, one at a time.** Remote has a Tailscale method (unchanged) and a **Native** method. Only one is active (`remote.method`); switching needs Remote off.
- **Native may bind beyond loopback, only for the gateway.** While Native is on, the gateway's own listener binds the host's interfaces on `remote.nativePort` (default 48621). It is never on when Native is off. The daemon API listener stays on `127.0.0.1` with the capability, and the Tailscale listener stays loopback-only.
- **TLS is mandatory.** Native serves HTTPS only, with a certificate Retinue generates and stores with user-only access (owner decision: built-in certificate; each device sees a one-time warning; the app shows the fingerprint to check). Plain HTTP is refused.
- **Sign-in is a password plus the owner's approval.** A username and password (Argon2id hash only, never logged or returned) and, for every new device, approval on the desktop with the tier, as for Tailscale pairing. Approvals from remote stay off by default.
- **Abuse limits are required.** Per-IP rate limits on every unauthenticated route, lockout after repeated failed sign-ins, a global pause on a burst, and a content-free activity line for each.
- **No third-party service.** Native contacts no IP-echo, relay or DNS service. UPnP port mapping happens only with the owner's consent and removes only its own mapping. A firewall rule is added only through an elevated prompt the owner accepts.
- **Release gate.** The threat-model review owed for Remote now covers Native too (`docs/remote/THREAT_MODEL.md`, public-internet section) before a non-beta release.

# Amendment (17 October 2026): Remote mode over Tailscale

Owner directive, accepted as drafted in [docs/remote/AGENTS_AMENDMENT_DRAFT.md](docs/remote/AGENTS_AMENDMENT_DRAFT.md) (16 October wording). Remote mode lets paired devices on the owner's tailnet reach a host's bots through a gateway inside the daemon. This amends the loopback and capability rules in `docs/ipc-contract.md` for this one path only.

- **The daemon API is unchanged.** Its HTTP and WebSocket listeners stay on `127.0.0.1`, protected by the capability, and the Tauri shell path is unchanged.
- **The gateway is the only remote entry.** It is off by default and compiled into the daemon: a second listener on `127.0.0.1:<remote.port>` (default 48620) and nothing else. It never reads, accepts or exposes the capability; it calls `dispatch()` in-process.
- **Tailscale is the only way in.** The gateway is published with `tailscale serve --bg --https=443` (or 8443). Never `tailscale funnel`, never `tailscale serve reset`, never a non-loopback bind. Turning Remote off removes only Retinue's own serve handler. No Retinue relay and no LAN listener.
- **Authorisation is per device.** Pairing needs a one-time code (5 minutes, 5 attempts) and the owner's approval on the desktop, where the owner picks the tier (`viewer`, `chat` or `operator`; Chat is preselected). The device gets a 256-bit token in an `HttpOnly; Secure; SameSite=Strict` cookie; only its SHA-256 is stored. Every request checks the cookie, revocation and `Origin`, and the Tailscale login when that header is present; a device without the header may still pair, with the cookie as its only proof. Approvals from remote are off by default.
- **One policy, two languages.** The tier table, event policy and settings allowlist live in `apps/desktop/src/remote/tiers.json`, read by the Rust gateway and the TypeScript client, and a parity test fails the build when a daemon method or event has no row.
- **Never remote:** `settings.set`, every `remote.*` method, agent create/update/delete, runtime profile changes, runtime refresh, file revert, automation writes, memory writes, daemon shutdown, attachments (in v1) and every native Tauri command.
- **Content stays private.** No message text appears in logs, push payloads or the activity list. Tailscale status JSON is never logged. No provider credentials, tokens or environment values leave the host; results and events are redacted and allowlisted before they leave.
- **Release gate, waived once by the owner.** The draft's gate (the checklists in `docs/remote/THREAT_MODEL.md` sections 8 and 11 and an independent review of the cookie, Origin and Tailscale handling) was **not** completed before `v0.1.0-beta.30`; the owner chose on 17 October 2026 to ship Remote in that beta anyway. Remote is unverified against a live tailnet and a real phone at that release. The checklist and review remain owed before a non-beta release.

# Amendment (12 October 2026): lanes, dictation exception, budgets

Owner directive; this amends the section below where they differ. The roadmap is [docs/plans/improvement-plan.md](docs/plans/improvement-plan.md).

- **Lanes.** Heavy non-UI coding (Rust daemon, adapters, storage, speech crate, `src-tauri` native code, schema, non-visual TypeScript, backend tests) goes to OpenCode `opencode-go/deepseek-v4.1-flash` at high effort. Anything that touches UI or UX (components, styles, copy, motion, island/companion, settings screens) is done by the Director (Claude), who follows `docs/design/design-system.md` and `docs/design/product.md`. The Director therefore may write UI/UX production code; it still reviews every OpenCode diff and commits after gates. The OpenCode lane never runs `git commit` and does not grade its own work: backend diffs also get a read-only second opinion from a different lane (`impl-b` via `scripts/run-cursor-delegate.ps1`). Codex `impl` remains available when the owner assigns it.
- **Dictation exception (approved by the owner, 12 October 2026).** Cloud dictation may read the Codex CLI's `auth.json` read-only to call ChatGPT transcription. It is opt-in with explicit consent, the on-device engine stays the default and automatic fallback, the token, audio and transcripts are never persisted or logged, and the exception covers dictation only. All other "no copied provider authentication" rules stand.
- **Budgets are retired.** `budget.*` returns `unsupported` (`crates/retinue-daemon/src/router.rs`); do not claim budget enforcement. Unattended work (automations) must bring its own caps: runtime limit, concurrency limit, global pause, and a permission mode that is never bypass.

# Amendment (14 October 2026): request-shape matching for cloud dictation

Owner directive. Amends the 12 October dictation exception and the "No bypass of bot protection" rule in [docs/history/fix-01/dictation-spec.md](docs/history/fix-01/dictation-spec.md).

- **Endpoint approved, by the owner's account of OpenAI's reply.** The owner states that OpenAI's answer to them names `chatgpt.com/backend-api/transcribe` and permits its use. This is recorded as **owner-attested**: no copy of the correspondence is in the repository, and no blob has independently verified it. If the endpoint or the terms change, this exception lapses.
- **Request-shape matching is allowed, for cloud dictation only.** The earlier prohibition on shaping requests past OpenAI's bot check is lifted for this one call path. Reason: the check is not an identity or permission gate — live probes returned HTTP 200 while identifying as Retinue — so matching the accepted request shape is no longer "impersonation to defeat a check" in this case.
- **What stays forbidden.** Presenting another client's identity is still out. `originator` stays `retinue` and the User-Agent stays ours; we do not send `originator: bb`, `bb-host-daemon`, a Codex or browser User-Agent, or any other app's name. Cookie replay, challenge-solving and retry loops remain out.
- **What does not change.** Cloud dictation stays opt-in with explicit consent; the on-device engine stays the default and the automatic fallback; the token, audio and transcripts are never persisted or logged; the exception covers dictation only.
- **Evidence.** [docs/evidence/cloud-dictation-client-shape-2026-10-14.md](docs/evidence/cloud-dictation-client-shape-2026-10-14.md) records the falsified claims and the client-shape finding. The accepted client shape is the TLS stack: the endpoint challenges SChannel and accepts rustls, with ALPN tested and ruled out — [docs/evidence/cloud-dictation-tls-backend-2026-10-14.md](docs/evidence/cloud-dictation-tls-backend-2026-10-14.md).
- **Commit and release authority, delegated once (14 October 2026).** The owner, acting as Director, directed the OpenCode lane to commit and publish the beta.22 dictation fix itself. This is a one-release exception to "the OpenCode lane never runs `git commit`" and to "implementers never run `git commit`"; the lane recorded it here rather than acting on a verbal instruction alone. It does not change the general rule, and the read-only second opinion on backend diffs still applies to later work.

# Amendment (14 October 2026): clean up build files after every release

Owner directive, to stop build leftovers filling the disk. A release is not finished until this is done.

- **When.** Once a release is published and its GitHub asset digests have been checked against the local files, and the release entry is in [docs/operations/release-checklist.md](docs/operations/release-checklist.md).
- **What is removed.** The short-path build worktree (`C:\b<N>`, or `D:\b<N>` where that drive exists) including its `target\desktop-release`, any lane worktree (`C:\fx<N>` and similar) whose result has been reviewed and merged or discarded, the temporary branches those lanes used, and throwaway probes or patches kept outside the repository. The installer needs no local copy: the published asset and the digest in the checklist are the record.
- **What is kept.** The main checkout's `node_modules` and its `target` (they make every later gate fast), and any worktree that still holds unreviewed or unmerged work. A lane worktree is never deleted before its diff has been reviewed.
- **How, in this order.**
  1. Remove the `node_modules` junction first, as a link only: `[System.IO.Directory]::Delete('<worktree>\node_modules')`. Never recurse through it; it points at the main checkout's real `node_modules`.
  2. `git worktree remove --force <worktree>`, then delete the directory if anything is left, then `git worktree prune`.
  3. `git branch -D` the temporary lane branches.
  4. Confirm with `git worktree list` and that the paths are gone.
- **Report.** The release summary says which paths were removed and how much space came back.

# Scope and invariants

- Preserve all requirements of the supplied plan; do not redefine v1 around whichever subset already passes.
- Companion: source-informed rounded corners, not a stadium-shaped outer pill; bottom-center default, free drag and retained placement; full welcome wave and stateful home/chat/activity/file-drop behavior.
- No copied provider authentication, primary terminal scraping, raw provider JSON in React, fabricated success/usage, or unknown prices presented as zero.
- Daemon owns sessions, permission decisions and budgets. Main and companion share its normalized state.
- Keep prompts in stdin/protocol, not shell command text or large argv strings. Never record capability secrets or provider credentials in docs or logs.
- Review tests for what they actually prove. Distinguish independent evidence, implementer reports, source-only implementation and unverified behavior.
