# Lessons (living log)

Known pitfalls with their causes and fixes, one file per area (split on 29 November 2026, when this file had grown to 320 kB). Search the whole folder before debugging: `grep -rn "<symptom word>" .claude/skills/retinue-development/references/lessons/`.

| File | Covers | Entries |
|---|---|---|
| [lessons/ui.md](lessons/ui.md) | UI, styles and the preview: Components, CSS, looks, the composer, the companion, the browser preview and what the window shows. | 108 |
| [lessons/daemon.md](lessons/daemon.md) | Daemon, storage and providers: The Rust daemon, its RPCs and events, storage, adapters and coding agents, Remote and machines, media, speech and performance. | 134 |
| [lessons/native.md](lessons/native.md) | Native shell and platforms: The Tauri shell, native builds and previews, Windows and Linux specifics. | 20 |
| [lessons/gates.md](lessons/gates.md) | Gates, tests, builds and releases: Checks and test harnesses, toolchains, CI, the docs build, releases and the site. | 73 |
| [lessons/process.md](lessons/process.md) | Process, lanes and the skill: How work is split and run: lanes, pipelines, owner directions and this skill itself. | 31 |

Newest first. One entry per lesson: date, area, symptom, root cause with evidence, fix, how to avoid it. Before adding, search the folder (`grep -rn <word> references/lessons/`); if an entry covers the topic, update it. Remove entries that stop being true (the history stays in `docs/history/`).

Add a new entry at the top of the file for its area, with the heading `## YYYY-MM-DD · Area · what went wrong`. When a lesson spans two areas, put it where the fix lives.

