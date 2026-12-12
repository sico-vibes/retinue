# Codex usage limits in T3 Code

Read at T3 Code commit `984c1485`.

## Source of the numbers

The Codex app server answers a JSON-RPC method. T3 does not call an HTTP endpoint.

- `apps/server/src/provider/CodexProvider.ts:710-730` (`readCodexRateLimits`): `client.request("account/rateLimits/read", null)`, wrapped in a discovery deadline and treated as an enrichment (a slow or failed answer yields "no usage this probe", not a failed provider).
- The response carries `rateLimits`, `rateLimitsByLimitId`, `rateLimitResetCredits` and `accountId` (`:716-722`).
- The method is generated from the app server's schema: `packages/effect-codex-app-server/src/_generated/meta.gen.ts:88` (`account/rateLimits/read`) and `:181` (`account/rateLimits/updated`) for the streamed updates.

## Credential and where it is read

T3 starts the agent's own app server for the instance's `homePath`/`CODEX_HOME` and asks it. T3 reads no Codex credential file for usage. **(Inferred from the absence of any such read; the app server owns `auth.json`.)**

Named folders: `apps/server/src/provider/Drivers/CodexHomeLayout.ts:56-79` resolves `homePath` (direct) or a shadow home with a private `auth.json` (auth overlay). The limits still come from that home's app server (`CodexProvider.ts:710-730`).

## Poll cadence

Part of the managed-provider refresh: `DEFAULT_PROVIDER_HEALTH_REFRESH_INTERVAL = 5 min` (`packages/contracts/src/settings.ts:1166`), presets 1/5/15 (`packages/shared/src/backgroundActivitySettings.ts:23-57`), applied at `packages/provider-core/src/server/managedProvider.ts:640-670`. Not gated on "usage access" (the app server is T3's own).

## Window mapping

`apps/server/src/provider/codexUsageLimits.ts`:

- `primary` and `secondary` are positions (`:60-98`).
- `kind` comes from `windowDurationMins` when reported, else the plan: Free/Go use a 30-day primary, paid plans a 5-hour primary; secondary is weekly (`:59-85`).
- `individualLimit` becomes a monthly credit line (`:86-96`).
- Model-specific limits (`limitId !== "codex"`) are kept out of the main rows (`:63-64, 173-174`).
- Reset credits are summarised from `rateLimitResetCredits`: count plus the earliest expiry of `available` credits (`:100-114`).

## Reset credits

- Read: part of `account/rateLimits/read` (`CodexProvider.ts:720`).
- Spend: `account/rateLimitResetCredit/consume` with an `idempotencyKey` (`apps/server/src/provider/Drivers/CodexDriver.ts:405-456`). Serialised per `auth.json` directory, 20 s timeout, re-probe after (`resetCreditCoordinator.ts:51-102`). The parameter may carry an opaque credit id (`packages/effect-codex-app-server/src/_generated/schema.gen.ts:1186-1204`).

## Pace and hatch

Nothing provider-specific. They use the shared window fields (`resetsAt`, `windowDurationMins`) and the formulas in the README §3.3.

## Retinue gap

- Retinue already reads `account/rateLimits/read` from a fresh app server per poll (`crates/retinue-adapter-codex/src/lib.rs:1410-1441`) and normalises primary/secondary (`crates/retinue-daemon/src/quota.rs:101-134`).
- It passes `"excludeResetCreditDetails": true` (`lib.rs:1432`), so reset credits are hidden by choice.
- It does not derive `kind` from the window length, so a Free/Go monthly primary is labelled like a session, and the `individual` monthly credit line is not read.

## Governance

- Bars: allowed (explicit in the 30 October amendment).
- Reset-credit read: same app-server call; allowed with a note that the flag must change.
- Reset-credit spend: needs an owner decision.
