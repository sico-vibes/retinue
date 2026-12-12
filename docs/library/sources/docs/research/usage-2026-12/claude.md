# Claude usage limits in T3 Code

Read at T3 Code commit `984c1485`.

## Source of the numbers

Two different things share the name "Claude usage":

1. **Limit windows** come from the Claude Agent SDK's control request, answered by the `claude` CLI process with its own sign-in. T3 does not call an HTTP endpoint for the bars.
   - `apps/server/src/provider/ClaudeProvider.ts:548-576`: `q.usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET({ skipBehaviors: true })`; T3 keeps `rate_limits_available` and `rate_limits`.
   - `apps/server/src/provider/ClaudeProvider.ts:486-488, 550-558`: only requested when the probe includes status; `"usageOnly"` skips the transcript scan.
   - Gated on usage access: `apps/server/src/provider/Drivers/ClaudeDriver.ts:298-303, 316-328, 384-398`.
2. **Reset credits** are a direct HTTPS call with the stored OAuth token. See below.

## Window mapping

`apps/server/src/provider/claudeUsageLimits.ts`:

- `five_hour` → `session`, 300 min; `seven_day` → `weekly`, 10080 min (`:19-27, 152-164`).
- `model_scoped` entries become `Weekly · <display name>` (`:129-138, 209-215`).
- Spend: `spend` or `extra_usage` becomes a `monthly` "Monthly spend" window (`:96-117, 216-225`); a zero monthly cap sets `zeroSpendCap` (`:227-230`).
- A streamed `rate_limit` event converts `utilization` × 100 (`:166-184`).

## Credential and where it is read

- Bars: the CLI's own sign-in; T3 starts the CLI and asks it. No file read in `ClaudeProvider.ts`.
- Reset credits: `apps/server/src/provider/claudeResetCredits.ts:194-201` reads `.credentials.json` → `claudeAiOauth.accessToken`. **On macOS this returns `undefined`** (`:197`), so no direct reset-credit read there. The organization UUID is read from `.claude.json` → `oauthAccount.organizationUuid` (`:232-250`).

Named folders: `apps/server/src/provider/Drivers/claudeUsage.ts:139-148` resolves `homePath` or `CLAUDE_CONFIG_DIR`; `.claude.json` is taken from the same `configDir` (`claudeResetCredits.ts:243-250`).

## Poll cadence

Managed-provider refresh, 5 min default (`managedProvider.ts:640-670`), same as Codex. Reset credits are re-read on each check for a saved-OAuth account (`ClaudeDriver.ts:394-398`).

## Reset credits ("Cedar Ember")

- Read: `GET https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1` (`claudeResetCredits.ts:210-230`, base `:15`, program `:16`).
- Grants map to four kinds: 5-hour, weekly, Fable, full (`:105-128`); each option needs `usable_now` and a future `ends_at` (`:130-178`).
- Spend: `POST /api/organizations/{org}/reset_rate_limits` with `{ program, grant_id, request_id }` (`:260-320`); outcomes are `reset|already_used|not_limited|cooldown|ineligible|unavailable` (`:52-61, 252-257`).
- Serialised per login directory; one idempotency key until settled (`resetCreditCoordinator.ts:51-72`); re-probe after (`:81-102`).

## Pace and hatch

Shared window fields; no Claude-specific rendering. Model-scoped weekly windows draw their own bars and pace marks like any weekly window.

## Retinue gap

- Retinue reads the same numbers from the stored token: `GET https://api.anthropic.com/api/oauth/usage` with `anthropic-beta: oauth-2025-04-20` (`crates/retinue-daemon/src/quota_sources.rs:12, 295-312`). It maps `five_hour`/`seven_day` and `seven_day_opus/sonnet/fable` (`crates/retinue-daemon/src/quota.rs:136-172`).
- Missing relative to T3: `monthly_spend` and `zeroSpendCap`; model-scoped windows from `model_scoped` (Retinue uses the legacy `seven_day_*` keys); the reset-credit read and spend.
- Named-account bug: `current_claude_access_token` reads the daemon's env `CLAUDE_CONFIG_DIR`, not the bot's account folder (`quota_sources.rs:69-76`).

## Governance

- Bars: allowed (30 October amendment).
- Reset-credit read: needs a decision (new params and a `.claude.json` read).
- Reset-credit spend: needs a decision (writes on the account).
