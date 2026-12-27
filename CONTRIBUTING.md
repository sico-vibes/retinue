# Contributing to Retinue

> **What this is:** how to set up Retinue, run the checks CI runs, record a change and send it for review.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. The commands are the ones in `package.json` and `.github/workflows/ci.yml`.
> **Last updated:** 2026-12-24

Thank you for considering a change. Retinue is maintained by its owner, and every change is reviewed before it is merged.

## Before you start

- Read the [README](README.md) for what Retinue is and how to run it.
- Read [AGENTS.md](AGENTS.md). It holds the rules in force for this repository, including the rules for AI coding agents that work on it. Read it before you change code.
- Read [docs/STYLE.md](docs/STYLE.md) before you write documentation or user-facing text.
- For a new feature, a change to approvals, privacy, remote access, updates or signing, open an issue first. A small fix can go straight to a pull request.
- Report a security problem privately, as described in [SECURITY.md](SECURITY.md). Do not open a public issue for it.

## Set up

You need Rust (the version in `rust-toolchain.toml` is installed automatically by rustup), Node 24 and npm, and the platform packages in the [README](README.md#local-development).

```bash
npm ci
```

Install dependencies in your own checkout. Do not reuse another checkout's `node_modules`.

## Run the checks

Run the checks that cover your change before you open a pull request. CI runs them on every push and pull request to `main`.

| Check | Command |
| --- | --- |
| Formatting and encoding | `npm run check:format` |
| Import and dependency boundaries | `npm run check:architecture` |
| One corner size | `npm run check:corners` |
| Tests of the check scripts | `npm run test:scripts` |
| Secret scan config | `npm run check:secrets` |
| Typecheck | `npm run typecheck` |
| Unit and component tests | `npm test` |
| Lint the Rust code | `cargo clippy --workspace --exclude retinue-desktop --all-targets -- -D warnings` |
| Backend tests | `cargo test --workspace --exclude retinue-desktop` |
| Production build | `npm run build` |
| Documentation library | `npm run docs:check` |

Changes to the documentation library also need `npm run docs:build`, which regenerates the catalogue and the snapshots in `docs/library/`. Commit those with the change that caused them. It also writes `docs/DOCUMENTATION.html`, the whole library in one page, which git ignores.

Some behaviour can only be checked in a running app: the Windows shell, a live coding agent, a phone on the remote gateway. When you cannot run one of those, say so in the pull request.

## Documentation and the changelog

- Add a line for each user-visible change under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md). Group the line under the headings the file already uses (Added, Changed, Fixed, Security), or under Removed or Deprecated when the change needs it. These are the Keep a Changelog groups.
- A release gets one note in `docs/releases/<version>.md`. The note's status line names the tag and the date once the release is published.
- Write in British English, in sentence case, with no em or en dashes. The front block at the top of a document is described in [docs/STYLE.md](docs/STYLE.md).
- Documentation pages live in `docs/library/content/`. Check links and front blocks with `npm run docs:check` after you edit them.

## Commits

- Write the subject in the imperative, in sentence case, with no full stop, for example `Keep the companion on screen after a display change`.
- Explain the reason in the body when the subject does not say it.
- Keep one topic in each commit and each pull request.
- Do not commit secrets, local settings, build output or `node_modules`.

## Pull requests

1. Branch from `main`.
2. Fill in the [pull request template](.github/pull_request_template.md). List the checks you ran and the ones you could not run.
3. Link the issue, if there is one.
4. Keep the change small enough to review in one sitting. If it grows, split it.

Changes that touch approvals, privacy, remote access, the updater, code signing or the release workflow are reviewed by the owner. Expect questions on those, and say in the pull request which of them your change touches.

## Reporting bugs and asking for features

Use the [issue forms](.github/ISSUE_TEMPLATE). The bug form asks for the Retinue version, your system and the steps to reproduce. Attach a diagnostics export only after you have read what it contains.
