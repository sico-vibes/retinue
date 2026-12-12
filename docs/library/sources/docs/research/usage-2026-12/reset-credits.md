# Reset credits in T3 Code

Read at T3 Code commit `984c1485`.

## What a reset credit is

A banked quota reset the owner can spend to clear a limit window early. T3 supports two providers.

### Claude ("Cedar Ember")

Source: `apps/server/src/provider/claudeResetCredits.ts`.

- Read: `GET https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1` with the stored OAuth token and headers `anthropic-beta: oauth-2025-04-20`, `user-agent: claude-cli/<version> (external, cli)` (`:15-16, 203-230`).
- Response block `cedar_ember: { eligible, grants[], next_grant_id }` (`:43-50`). Each grant: `{ id, resets_left, ends_at, paused, usable_now, clears, type, gives_back_weekly }` (`:32-41`).
- Four kinds (`:105-128`):
  - `session` — "5-hour reset".
  - `weekly` — "Weekly reset".
  - `fable` — "Fable reset" (refills the Fable allowance and gives back Fable's weekly use).
  - `full` — "Full reset" (5-hour and weekly).
- Only grants that are not paused, are `usable_now`, and have no past `ends_at` are offered (`:130-178`).
- **Spend**: `POST https://api.anthropic.com/api/organizations/{organizationUuid}/reset_rate_limits`, body `{ program: "cedar_ember", grant_id, request_id }` (`:260-320`). The organization UUID comes from `.claude.json` (`:232-250`).
- Outcomes: `reset | already_used | not_limited | cooldown | ineligible | unavailable` (`:52-61`), mapped to `reset | alreadyRedeemed | nothingToReset | noCredit` (`:252-257`). 401/403 → signed out; 429 → rate limited (`:301-306`).

The read is gated on usage access and on a saved-OAuth account (`apps/server/src/provider/Drivers/ClaudeDriver.ts:316-328, 394-398`). On macOS the token read returns `undefined`, so this path is not used there (`claudeResetCredits.ts:194-201`).

### Codex

- Read: `rateLimitResetCredits` on `account/rateLimits/read` (`apps/server/src/provider/CodexProvider.ts:720`), summarised to a count and the earliest expiry (`apps/server/src/provider/codexUsageLimits.ts:100-114`).
- Spend: `account/rateLimitResetCredit/consume` with an idempotency key (`apps/server/src/provider/Drivers/CodexDriver.ts:405-456`; schema `packages/effect-codex-app-server/src/_generated/schema.gen.ts:1186-1204`).
- For a CLIProxyAPI hub: `https://chatgpt.com/backend-api/wham/rate-limit-reset-credits` and its `/consume` (`apps/server/src/usage/cliproxyApi.ts:236-258, 591-648`), then the hub's `reset-quota` to clear its cooldown.

## Read versus write

| Provider | Reading | Spending |
|---|---|---|
| Claude | `GET /api/oauth/usage?cedar_ember=1` (read) | `POST /organizations/{org}/reset_rate_limits` (writes on the account) |
| Codex | app server `account/rateLimits/read` (read) | app server `account/rateLimitResetCredit/consume` (writes on the account) |

## Safety in T3

- Redemptions are serialised per login directory and reuse one idempotency key until the provider answers, so a timeout retried does not double-spend (`apps/server/src/provider/resetCreditCoordinator.ts:51-72`).
- After a redemption, T3 re-probes up to three times, so a stale pre-reset reading is not left on screen (`:81-102`).
- The UI confirms before spending ("Use a reset credit?") and states what the credit refills (`apps/web/src/components/usage/UsageLimits.tsx:314-349, 351-394`).
- The method is behind the provider-manage scope (`apps/server/src/auth/RpcAuthorization.ts:77`).

## What Retinue has

Nothing. No reset-credit read, model, UI or method. The Codex adapter explicitly hides the details (`crates/retinue-adapter-codex/src/lib.rs:1432`).

## Governance

- Reading: Claude needs a decision (new params plus `.claude.json`). Codex is the same app-server call and is allowed with a note.
- Spending: both need a decision. For Retinue the spend must be an owner card in that conversation and must never be reachable from Full access, automations, remote devices or chat channels.
