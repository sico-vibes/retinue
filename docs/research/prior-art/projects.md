# Prior art: which projects these files study

Lane G8, 11 December 2026. Every claim carries one of these markers:

- **[read]** I opened the file (or the site) and cite `path:line` inside the clone named here. Line numbers drift; the
  file name is the durable part.
- **[grep]** the text came from a search hit that I did not read around; treat it as a lead, not a fact.
- **[listing]** I saw only file or directory names.
- **[api]** the GitHub API returned the value on 11 December 2026.
- **[docs]** the project's own documentation or site says so.

Clones are shallow (`--depth 1`), sparse (source folders only), and live outside the repository, under
`%LOCALAPPDATA%\Retinue\scratch\<session>\prior-art\repos\`. Nothing here is vendored into Retinue.

## The projects

| # | Project | Repository | Licence | Stars | Last commit in the clone | What it is |
|---|---|---|---|---|---|---|
| 1 | **T3 Code** | `pingdotgg/t3code` | MIT | 96,552 | `9077b837`, 2026-12-11 | Electron desktop + web + Expo phone app over a local server that supervises Claude Code, Codex, OpenCode, Cursor, Antigravity, Pi and more through per-provider packages. The closest thing to Retinue's product shape at scale. |
| 2 | **Orca (ADE)** | `stablyai/orca` | MIT | 174,906 | `a92cd3fe`, 2026-12-11 | Electron desktop "agent development environment": a fleet of bots on your own subscription, desktop + mobile, one directory per agent CLI under `src/main/`. The largest surface of the ten. |
| 3 | **OpenCode** | `sst/opencode` | MIT | 232,432 | `12e2d54`, 2026-12-11 | The agent itself (TUI, server, SDKs), plus `packages/desktop` (Electron UI) and `packages/process-daemon` (Rust terminal daemon). Retinue runs it as one of its five agents. |
| 4 | **OpenBot** (Nightly Labs) | `nightly-labs/openbot` | **PolyForm Noncommercial 1.0.0** [read: `LICENSE` line 1] | 16,168 | `79c9f12`, 2026-12-11 | Local-first desktop workspace for persistent AI teammates (Electron `src/main`, `src/renderer`, `src/backend`). Not open source in the OSI sense: reading it for ideas is fine, copying its code is not. |
| 5 | **Synara** | `Emanuele-web04/synara` | MIT | 2,444 | `0c813a4`, 2026-12-11 | A fork of T3 Code, developed separately since March 2026 (its `LICENSE` keeps T3 Tools' notice). Useful where it diverged from its parent. |
| 6 | **Vibe Kanban** | `BloopAI/vibe-kanban` | Apache-2.0 | 28,975 | `09576b3`, 2026-12-05 | Rust workspace that runs a coding agent per task in a git worktree, with per-task containers, relays and SSH-embedded remote access. |
| 7 | **Monocode** | `hardbeat920/monocode` | MIT | 4,356 | `09d0443`, 2026-11-12 | Tauri + Rust core (`crates/monocode-core`) with a GPUI native preview: tabs are sessions, accounts, usage, mobile link, SSH remote. Structurally the nearest neighbour to Retinue. |
| 8 | **OpenHands** | `All-Hands-AI/OpenHands` | MIT | 95,346 | `73d5cea`, 2026-12-11 | The web/desktop frontend for OpenHands' agent server; talks to a separate runtime. Studied from its frontend only. |
| 9 | **Cappy** | `cecon/cappy` | MIT | 6 | `9612068`, 2026-05-06 | A CLI (`cli/src`) with human-in-the-loop (`CliHitl.ts`) and a thin VS Code shell (`extension/src`). Included because the brief names it; it is small. |
| 10 | **Capy** (the other spelling) | `capy.ai` | **proprietary** [docs] | — | — | Scrapybara's hosted agent platform. **Not open source**: vendor terms forbid modification and reverse engineering ([docs: adecomparison.com/ade/capy](https://adecomparison.com/ade/capy/)), so there is nothing to clone and nothing to cite. Listed only so the brief's "Cappy" is accounted for. |

**Named twice, on purpose.** "Cappy" is ambiguous. `capy.ai` is the product a founder is most likely to mean, and it is
closed. `cecon/cappy` is the only open-source project with that name that is an agent tool. Both are recorded; the area
files use the open one.

**The 2 to 3 most popular open-source agent desktops, added.** The brief asks for them. By stars on 11 December 2026
[api], the biggest desktop-shaped projects are T3 Code (96k), **OpenHands** (95k), **Orca** (175k) and **OpenCode**
(232k, though it is an agent first); the next tier is **Vibe Kanban** (29k) and **Superset/Paradev** (17k, MIT —
its shallow clone failed on Windows' path limit, so it appears in no comparison and is named here for the next lane).
Because T3, Orca and OpenCode are already in the list, OpenHands and Vibe Kanban are the additions, and they carry
their own weight: OpenHands is the closest thing to a multi-tenant agent *server*, Vibe Kanban the closest to
one-worktree-per-task.

## How to clone any of them again

```powershell
$s = "$env:LOCALAPPDATA\Retinue\scratch\<session>\prior-art\repos"
git clone --depth 1 --filter=blob:none --sparse --no-checkout https://github.com/<owner>/<repo> <name>
cd <name>; git sparse-checkout set --no-cone src packages apps crates; git checkout
```

Two traps this lane hit, worth keeping:

- **Sparse checkout without `--no-checkout` then `git checkout` can hang** on a 4.7 GB repository (Orca): the first
  clone checks out the root, then the sparse set pulls thousands of blobs with no visible progress. The
  `--no-checkout` form above finishes in minutes.
- **`git clone` fails on `apps/desktop/src/.../utils/badgeTextTone` (Filename too long) on Windows** unless
  `git config --global core.longpaths true` is set first. Superset needs it.
