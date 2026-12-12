> **Correction (Director, 11 December 2026).** This page concluded that Grok Build usage needs an API key sent to `api2.cursor.sh`. That path belongs to T3 Code's separate Cursor SDK agent (`UsageService.ts:952`, `CURSOR_API_KEY`), not to Retinue's `grok` CLI. The Grok CLI has its own `grok usage --json`, so Retinue runs that and asks for no key, as the 11 December amendment in `AGENTS.md` says. T3's other Grok path (`cliproxyApi.ts:127`) goes through a third-party hub and sends a `grok-cli` User-Agent, which Retinue's rules forbid.

# Grok Build usage limits in T3 Code

Read at T3 Code commit `984c1485`.

## What "Grok Build" is in T3

It is not the xAI `grok` CLI. `docs/user/providers-grok.md:1-17`:

- "Run Grok Build locally in T3 Code through the bundled Cursor SDK."
- "A paid Grok Build plan via browser sign-in or `CURSOR_API_KEY`."
- "If you configure T3 Code with provider IDs, Grok Build still uses `cursor`."

So T3's "Grok Build" is its `cursor` driver, presented under the Grok Build name.

## Source of the numbers

Two HTTPS calls to Cursor's own hosts:

1. Exchange a user API key for an access token: `POST https://api2.cursor.sh/auth/exchange_user_api_key` (`packages/provider-cursor/src/server/apiKey.ts:7-24`), only when a key is used.
2. Read the period: `POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage` with `connect-protocol-version: 1` and `x-cursor-client-type: cli` (`packages/provider-cursor/src/server/usageLimits.ts:90-99`).

Response: `{ billingCycleStart, billingCycleEnd, planUsage { totalPercentUsed, autoPercentUsed, apiPercentUsed } }` (`:18-28`). Each present percentage becomes a **monthly** window with the billing-cycle length as its duration (`:30-63`); that is the single bar the owner sees.

There is a second, unrelated Grok path only for CLIProxyAPI hubs: `https://cli-chat-proxy.grok.com/v1/billing?format=credits` (`apps/server/src/usage/cliproxyApi.ts:127-189, 363-429`), with headers `x-xai-token-auth: xai-grok-cli` and `x-grok-client-version`. It applies only when the owner configured a hub; it is not the normal Grok Build read.

## Credential and where it is read

`packages/provider-cursor/src/server/usageLimits.ts:65-88`:

- `CURSOR_AUTH_TOKEN` from the environment, else
- `CURSOR_API_KEY` from the environment or the instance's stored key (`driver.ts:286-295`), exchanged by `apiKey.ts`.

This is a key the owner gives T3, not a token copied from the Cursor CLI's store. The default endpoint check refuses a custom endpoint with an API key (`usageLimits.ts:79-85`).

## Poll cadence

Managed-provider refresh, 5 min default.

## Reset credits

None. Cursor's periodic usage has no banked reset concept in this code.

## Retinue gap

- Missing entirely. Retinue has `cursor` ("Cursor CLI", `agent`) and `grok` ("Grok CLI", `grok`, `@xai-official/grok`) as separate agents (`crates/retinue-daemon/src/agent_install.rs:189-191`).
- To match T3, Retinue would add a source for the `cursor` agent: read an owner-supplied `CURSOR_API_KEY`, exchange it, then read `GetCurrentPeriodUsage`, mapping `totalPercentUsed` to one monthly bar with the billing-cycle duration.

## Governance

- Reading `CURSOR_API_KEY` and calling `api2.cursor.sh` is **not** covered by the 30 October amendment, which names only Claude and OpenCode and only their own usage endpoints. Even though the key is owner-supplied, this is a new provider and a new endpoint: it needs an owner decision.
- Reading the Cursor CLI's stored sign-in from disk would be a different, larger decision and is not proposed here.

## Naming question for the owner

If "Grok Build" means the list bar under the Grok Build name, this is the `cursor` agent. If the owner actually wants the xAI `grok` CLI, T3 has no usage path for it and there is nothing to copy. Confirm before building.
