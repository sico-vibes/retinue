# Retinue

![Retinue](assets/icon/256x256.png)

> **What this is:** the front page of the repository: what Retinue is, how to run and test it, where the project files are, and where the documentation starts.
> **Status:** current for 0.3.1 and `main` on 24 December 2026.
> **Last updated:** 2026-12-24

Retinue is a local desktop app for Windows and Linux. It runs the coding agents you already have as a team of named employees. A React and Tauri window and a small companion window share state from the `retinued` daemon. Each coding agent keeps its own sign-in.

- **Coding agents:** Claude Code, Codex and OpenCode. Antigravity and Grok Build are optional and off until you turn them on.
- **Platforms:** Windows (installer) and Linux (AppImage, deb and rpm, x86_64). There is no macOS build.
- **Also in the app:** groups, a task board, schedules, approvals, a phone page (Remote), the same window in a browser (Retinue Web) and an MCP server for other agents.

**Version 0.3.1** (`Cargo.toml` and `package.json`). What changed: [CHANGELOG.md](CHANGELOG.md) and the [release notes](docs/releases/0.3.1.md). What is still open before a release: [release checklist](docs/operations/release-checklist.md).

## Documentation

- [The guides](docs/library/content/overview.md): what Retinue is and how to use it. For the guides, the reference pages and every project document in one searchable page, run `npm run docs:build` and open `docs/DOCUMENTATION.html` in a browser. The page is about 45 MB and is not kept in git.
- [docs/README.md](docs/README.md): the index of every project document, with the current one for each subject.
- [Design system](docs/design/design-system.md) and [third-party notices](docs/legal/third-party-notices.md).

## Project files

- [CHANGELOG.md](CHANGELOG.md): what changed in each release, newest first.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to set up, check and propose a change.
- [SECURITY.md](SECURITY.md): how to report a vulnerability privately.
- [LICENSE](LICENSE) (MIT) and [PRIVACY.md](PRIVACY.md).
- [AGENTS.md](AGENTS.md): the rules in force for work on this repository.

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

## Source map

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

## License

Retinue is open source under the [MIT License](LICENSE). The coding agents' logos in the app and on the website are trademarks of their owners and are used only to name those agents. They are not covered by the MIT License.

## Code signing policy

Free code signing is provided by [SignPath.io](https://about.signpath.io), with the certificate issued by [SignPath Foundation](https://signpath.org). Until the SignPath setup in [docs/operations/code-signing.md](docs/operations/code-signing.md) is finished, the Windows installer is not Authenticode-signed.

- Committers and reviewers: [the repository's collaborators](https://github.com/sico-vibes/retinue/graphs/contributors). Every change from outside the team is reviewed before it is merged.
- Approvers: [Bassem Hesham](https://github.com/sico-vibes), the owner. Every signing request is approved by hand.
- Only Retinue's own executables and its installer are signed. They are built from this repository by the [Release build](.github/workflows/release.yml) workflow on GitHub-hosted runners. Upstream libraries are never signed under this certificate.
- Every team member uses multi-factor authentication for GitHub and SignPath.

## Privacy

Retinue has no account. It sends nothing to its author unless you turn on usage data, which is off by default. It goes online only for the purposes listed in [PRIVACY.md](PRIVACY.md), such as update checks, which you can turn off.

## References

- [IPC contract](docs/ipc-contract.md)
- [Phase 5 analytics contract](docs/reference/phase-5-analytics-contract.md)
- [Approval modes](docs/reference/approval-modes.md)
- [Product](docs/design/product.md) and [design](docs/design/design-system.md)
