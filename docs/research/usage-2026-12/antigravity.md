# Antigravity usage limits in T3 Code

Read at T3 Code commit `984c1485`.

## Source of the numbers

T3 runs Antigravity's own CLI subcommand and parses JSON. It does not call a Google endpoint itself.

- `apps/server/src/provider/antigravityUsageLimits.ts:185-205`: `agy usage --json`, stdin ignored, stdout capped at 256 KiB, 30 s bound.
- Minimum release with the subcommand: `1.5.22` (`:33-36`).
- Output shape: `{ status, command: { name: "usage", data: { groups: [{ name, buckets: [{ id, name, window, remaining_fraction, reset_time }] }] } } }` (`:40-62`).
- Mapping: `remaining_fraction` → `usedPercent = (1 - fraction) * 100`; `window` `5h` → session 300, `weekly` → weekly 10080 (`:64-105`); the label is `<group> · <window>`, so Gemini and "Claude and GPT" are separate rows.

## Credential and where it is read

This is the part to watch for governance.

- The token lives at `<profile>/antigravity-acp/antigravity-oauth-token` (`:134`).
- T3 **copies** it into a temp home: `<profile>/usage-home/.gemini/antigravity-cli/antigravity-oauth-token`, `chmod 0600` (`:135-141, 172-177`).
- It then runs `agy` with `HOME`/`USERPROFILE` pointed at that temp home, because "`agy usage` ignores GEMINI_HOME and reads its sign-in under `$HOME/.gemini`" (`apps/server/src/provider/antigravityAuthSupport.ts:268-296`).
- Without a token file (e.g. macOS Keychain) it runs `agy` against the real home and the CLI reads its own sign-in (`antigravityUsageLimits.ts:178-184`).
- On sign-out the copied token is removed (`:244-246`).

So T3 reads the Antigravity sign-in only to place a transient copy where `agy` will find it; the actual usage call is made by `agy`.

## Poll cadence

Managed-provider refresh, 5 min default. Gated on usage access: `apps/server/src/provider/AntigravityProvider.ts:358-377` returns `needsUsageAccess` when not allowed. API-key and Agent Platform sign-ins have no account quota and report `unsupported` (`antigravityUsageLimits.ts:145-159`).

## Reset credits

None.

## Retinue gap

- Missing entirely. Retinue lists `antigravity` (`agy`) as an ACP agent (`crates/retinue-daemon/src/agent_install.rs:191`; `crates/retinue-adapter-acp/src/exec.rs:211-213` notes Antigravity has no `retinue` agent mode), but no quota source.
- A matching source would run `agy usage --json` and parse the groups. The open question is the token: Retinue's rule says a sign-in is "never read or stored", so the Retinue variant should not copy the token. Running `agy` against the agent's own home (the no-token branch T3 already has, `:178-184`) avoids the copy for the default account. A named Antigravity account would point `HOME` at its folder.

## Governance

- The bars are a new local command for a provider the amendment does not name. The narrow reading — "Retinue runs the agent's own command and reads only its JSON, never opens or copies the token" — mirrors the Codex pattern and is probably acceptable, but it should be written down as a decision, not assumed.
- The token copy T3 uses is **forbidden** by "never … copied" for Retinue. The amendment must say the no-copy variant, or the copy must be explicitly allowed with a lifetime and a delete.
