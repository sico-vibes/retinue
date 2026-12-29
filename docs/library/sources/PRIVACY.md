# Privacy

Retinue runs on your computer and has no account. It sends nothing to its author unless you turn on usage data, which is off by default. If you do, it sends event names, outcomes, durations and error codes to a server the author runs (`dashboard.synthet.me`). A prompt, reply, file, path, project or bot name, account name or token is never part of it.

Your conversations, projects, settings and usage figures stay in a local database (`%LOCALAPPDATA%\Retinue` on Windows, `~/.local/share/retinue` on Linux). The coding agents you use (Claude Code, Codex, OpenCode, and Antigravity or Grok Build if you turn them on) run as their own programs with their own sign-ins. Each one talks to its own provider under that provider's terms, as it would without Retinue.

## When Retinue itself goes online

Retinue goes online only for the following, each to the service named.

| What | Where it connects | When |
| --- | --- | --- |
| Checking for a Retinue update | GitHub (`github.com`), the release feed | On start-up, and when you choose **Check for updates**. You can turn the automatic check off in Settings, Updates. A copy installed from the Microsoft Store never does this; the Store updates it. |
| Checking for a coding-agent update | The npm registry (`registry.npmjs.org`): the version number of each agent you use | When Retinue shows the update notice for your agents, and every six hours for an agent you set to stay up to date. |
| Downloading the on-device speech model | The model's download address shown in Settings | Only when you choose to download it. Dictation then runs on your computer. |
| Installing or updating a coding agent | That agent's own publisher, or the npm registry | When you choose to install or update it. If you turn on "Keep up to date" for an agent (off by default), Retinue also installs its later updates on its own, from the source you already approved. |
| Usage bars | Each provider's own usage endpoint (Anthropic for Claude, OpenCode) | Off by default. Only if you turn on reading the agents' sign-ins for usage. The sign-in is used for that single request and is never stored or logged. |
| Cloud dictation | OpenAI's transcription endpoint (`chatgpt.com`), with your Codex sign-in | Off by default. Only if you turn it on. Audio and transcripts are not stored or logged. |
| Remote | Your own devices, over your Tailscale network or Retinue's own HTTPS listener | Off by default. Only devices you approve on the desktop can connect. |
| Machine links | Another Retinue computer that you paired | Only after you pair it and approve the link. |
| Notifications on your phone | The push service of your phone's browser (Google, Apple, Mozilla or Microsoft) | Only if you turn on notifications on a paired phone. Each one is encrypted, and says only which employee needs you or whose turn failed. |
| Chat apps | Telegram, or WhatsApp (Meta) | Off by default. Only if you connect one. The messages you exchange with your employees there pass through that service. |
| Connectors | The service you connect, such as GitHub, Linear, Notion, Sentry, Stripe or Supabase | Only after you add it and sign in. |
| Task updates to your own address | The https address you enter | Off by default. Sends when a turn starts and finishes, the employee's name, the agent and model, and the text of the task list. Never messages, tool output or paths. |
| Usage data | The author's server (`dashboard.synthet.me`) | Off by default. Only if you turn it on, and at most once an hour. Event names from a fixed allowlist, outcomes, durations, error codes and the coding agent involved; never prompts, replies, tool output, paths, project or bot names, account names, tokens or environment values. Settings shows exactly what is waiting to be sent and can clear it. |

The installer may download Microsoft's WebView2 runtime if Windows doesn't already have it.

## Third-party components

Retinue is built from open-source components. These are listed with their licences in [docs/legal/third-party-notices.md](docs/legal/third-party-notices.md). None of them sends data anywhere on its own.
