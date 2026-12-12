# OpenCode Go usage limits in T3 Code

Read at T3 Code commit `984c1485`.

## Source of the numbers

For OpenCode 1 (or when the OpenCode 2 server cannot answer), T3 calls OpenCode's own endpoint:

- `GET https://opencode.ai/zen/go/v1/usage` with a bearer key (`packages/provider-opencode/src/server/usageLimits.ts:136-148`).
- Response shape `{ usage: { rolling, weekly, monthly } }`, each `{ percent, resetsAt }` (`:36-42`).
- Windows: `go_rolling` session 300 min, `go_weekly` 10080 min, `go_monthly` monthly (`:154-178`).

For OpenCode 2, the local server answers first and the HTTP path is the fallback:

- `packages/provider-opencode/src/server/driver.ts:581-593`: `openCode2Server…usageLimits(...)`; if unsupported and no Console workspace, fall back to the key read.

## Credential and where it is read

`packages/provider-opencode/src/server/usageLimits.ts:96-134`:

- `auth.json` under `$XDG_DATA_HOME/opencode` (or `~/.local/share/opencode`) → `opencode-go` entry (`:107-119`).
- OpenCode 2's SQLite `credential` table, read-only, `integration_id` `opencode-go` then `opencode` (`:55-84, 122-131`).
- `OPENCODE_API_KEY` in the environment overrides the stored key (`:119`).
- An inline `OPENCODE_AUTH_CONTENT` overrides local credentials entirely (`:108-109, 124-126`).
- External OpenCode servers (`serverUrl` set) own their credentials and are never read (`:86-94`).

Named folders: `XDG_DATA_HOME`, `OPENCODE_DB`, `OPENCODE_AUTH_CONTENT` (`:96-123`).

## Poll cadence

Managed-provider refresh, 5 min default. Gated on usage access: `packages/provider-opencode/src/server/driver.ts:566-579` (`withUsageAccess`).

## Reset credits

None. OpenCode's usage response has no banked reset concept.

## Pace and hatch

Shared window fields. The monthly window has no reported duration, so it has no pace marker, matching Retinue.

## Retinue gap

- Retinue has this source: `GET https://opencode.ai/zen/go/v1/usage` with the stored key (`crates/retinue-daemon/src/quota_sources.rs:13, 374-399`), reading `auth.json` and the credential DB read-only, including OpenCode 2's Console OAuth access token (`:160-253, 515-536`).
- It maps rolling/weekly/monthly with durations 300 and 10080 (`crates/retinue-daemon/src/quota.rs:174-201`) and treats `status: "rate-limited"` as 100% (`:70-72`).
- It does not use the OpenCode 2 local server's usage method; it goes straight to the key. That is fine while the key works; it differs from T3 when a Console workspace has usage but no local key.
- Named-account bug: `current_opencode_go_key` reads the process env, not the bot's account folder (`quota_sources.rs:267-286`), so an account with its own `XDG_DATA_HOME` shows the default account's bars.

## Governance

Allowed. The 30 October amendment names OpenCode's `auth.json` and its credential database explicitly, and the endpoint is OpenCode's own usage endpoint.
