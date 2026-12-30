<p align="center">
  <img src="assets/icon/512x512.png" alt="Retinue logo" width="128" height="128">
</p>

<h1 align="center">Retinue</h1>

<p align="center">
  The coding agents you already use, working together as a team on your own computer.
</p>

<p align="center">
  <a href="https://github.com/sico-vibes/retinue/releases/latest"><strong>Download</strong></a> ·
  <a href="docs/library/content/overview.md">Guides</a> ·
  <a href="CHANGELOG.md">What changed</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="SECURITY.md">Security</a>
</p>

> **What this is:** the front page of the repository: what Retinue is, how to install it, how to run and test it, and where the documentation starts.
> **Status:** current for 0.5.0 and `main` on 30 December 2026.
> **Last updated:** 2026-12-29

Retinue is a desktop app for Windows and Linux that runs Claude Code, Codex, OpenCode, Antigravity and Grok Build as named employees. Each has its own conversations, projects and permissions. Everything runs on your machine, and each coding agent keeps its own sign-in.

## What you can do

| | |
| --- | --- |
| **Run a team** | Give each employee a name, a role and a coding agent. A CEO can split work up, hand it out and report back. |
| **Follow the work** | Groups, a task board, schedules, reviews of changed files and pull request checks. |
| **Stay in control** | Approval modes for each conversation, usage limits with their reset time, and sending or steering while an agent works. |
| **Work from anywhere** | A phone page (Remote), the same window in a browser (Retinue Web), and other computers of yours that run Retinue. |
| **Connect other tools** | An MCP server, so another agent can see the team, send work and read the reply. |

## Install

Download the file for your system from the [latest release](https://github.com/sico-vibes/retinue/releases/latest).

| System | File |
| --- | --- |
| Windows (x64) | `Retinue_<version>_x64-setup.exe` |
| Linux, any distribution (x86_64) | `Retinue_<version>_amd64.AppImage` |
| Debian and Ubuntu | `Retinue_<version>_amd64.deb` |
| Fedora and openSUSE | `Retinue-<version>-1.x86_64.rpm` |

Each release has a `SHA256SUMS.txt` to check the download against. The Windows installer is not Authenticode-signed yet (see the [code signing policy](#code-signing-policy)), so Windows may warn before it runs. There is no macOS build.

You also need at least one coding agent. Retinue finds the ones you have, and can install or update the others from **Settings › Coding agents**. Antigravity and Grok Build are off until you turn them on.

## Documentation

- [The guides](docs/library/content/overview.md): what Retinue is and how to use it.
- [docs/README.md](docs/README.md): the index of every project document, with the current one for each subject.
- [Release notes for 0.5.0](docs/releases/0.5.0.md) and the [changelog](CHANGELOG.md).
- [Design system](docs/design/design-system.md), [product](docs/design/product.md) and [approval modes](docs/reference/approval-modes.md).
- [IPC contract](docs/ipc-contract.md) and [analytics contract](docs/reference/phase-5-analytics-contract.md).

To read all of it in one searchable page, run `npm run docs:build` and open `docs/DOCUMENTATION.html` in a browser. The page is about 45 MB and is not kept in git.

## Local development

You need Rust and Cargo, Node and npm, and one of:

- **Windows:** the MSVC C++ toolchain and WebView2. Details: [docs/guides/windows-development.md](docs/guides/windows-development.md).
- **Linux:** the packages listed in [docs/operations/linux-desktop.md](docs/operations/linux-desktop.md).

Install dependencies in this checkout with `npm ci`. Do not reuse another checkout's `node_modules`.

```bash
npm run typecheck
npm test
npm run build
```

Those commands do not launch the app or the daemon.

To open the app from source, run the command below on either platform. It builds a separate app window titled **Retinue Development**, with its own database, so your installed Retinue and its data are not touched.

```bash
npm run desktop:dev
```

Renderer-only Vite (`npm run dev`) does not establish native IPC or a provider session.

Backend tests, in a private Cargo target and a fresh database path:

```bash
cargo test --workspace --exclude retinue-desktop
```

An opt-in provider smoke test may use provider quota. A default test pass does not mean a live provider path ran.

To build an installer, run `npm run desktop:bundle` on Windows, or follow [docs/operations/linux-desktop.md](docs/operations/linux-desktop.md) on Linux. Updates: [docs/operations/updater.md](docs/operations/updater.md).

What is still open before a release: [release checklist](docs/operations/release-checklist.md). The rules for work on this repository: [AGENTS.md](AGENTS.md).

<details>
<summary><strong>Source map</strong></summary>

| Path | Responsibility |
| --- | --- |
| `apps/desktop/src/` | Main and companion UI, analytics, approval and execution contracts |
| `apps/desktop/src-tauri/` | Native windows, tray, authenticated daemon proxy, file actions |
| `crates/retinue-daemon/` | Sessions, permissions, usage analytics, quota RPCs and the durable task board (`src/tasks.rs`). Budgets are retired: `budget.*` returns `unsupported` |
| `crates/retinue-adapter-*` | One adapter per coding agent: `claude`, `codex` and `opencode`, and `acp` for the Agent Client Protocol |
| `crates/retinue-storage/` | SQLite, migrations, usage analytics |
| `crates/retinue-runtime/` | CLI discovery and launch specifications |
| `crates/retinue-usage/` | Usage helpers and the official price table (`crates/retinue-usage/data/official-prices.json`) |
| `tools/retinue-hook/` | Bounded Claude hook helper |
| `scripts/` | Development, sidecar staging, packaging and repository checks |

</details>

## Code signing policy

Free code signing is provided by [SignPath.io](https://about.signpath.io), with the certificate issued by [SignPath Foundation](https://signpath.org). Until the SignPath setup in [docs/operations/code-signing.md](docs/operations/code-signing.md) is finished, the Windows installer is not Authenticode-signed.

- Committers and reviewers: [the repository's collaborators](https://github.com/sico-vibes/retinue/graphs/contributors). Every change from outside the team is reviewed before it is merged.
- Approvers: [Bassem Hesham](https://github.com/sico-vibes), the owner. Every signing request is approved by hand.
- Only Retinue's own executables and its installer are signed. They are built from this repository by the [Release build](.github/workflows/release.yml) workflow on GitHub-hosted runners. Upstream libraries are never signed under this certificate.
- Every team member uses multi-factor authentication for GitHub and SignPath.

## Privacy

Retinue has no account. It sends nothing to its author unless you turn on usage data, which is off by default. It goes online only for the purposes listed in [PRIVACY.md](PRIVACY.md), such as update checks, which you can turn off.

## License

Retinue is open source under the [MIT License](LICENSE). The coding agents' logos in the app and on the website are trademarks of their owners and are used only to name those agents. They are not covered by the MIT License. Notices for the parts Retinue builds on: [third-party notices](docs/legal/third-party-notices.md).
