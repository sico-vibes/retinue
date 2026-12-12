# Usage and limits

What this file answers: how does each project turn a provider's quota into something a person can act on — and what
does it do when a window is empty?

## What Retinue does today (the baseline)

- The daemon polls quota (`crates/retinue-daemon/src/quota_poll.rs`, RPC rows in `router.rs:423`) and the window maps
  them to display rows: `QuotaWindowRow { label, short, usedPercent, resetsAt, durationMins }`, provider rows with
  `stale`, `status`, `readOff` (`apps/desktop/src/ui/quotaModel.ts:4`–`24`). Its rule is the right one: “Percentages and
  reset times are shown only when the provider reported them; nothing is inferred” (`:1`–`2`).
- Reading a CLI's stored sign-in is opt-in (`usage.readCliSignIns`), never travels in a backup
  (`crates/retinue-daemon/src/backup.rs:180`, `crates/retinue-daemon/src/phase2a_tests.rs:1199`).
- The sidebar stacks the most pressing window per provider (`SidebarUsage.tsx:9`–`19`).

So the model is already close to the best of the ten. What is missing is *what happens at 100%*, and the per-provider
rules for which window actually blocks.

## T3 Code

**Windows are typed, not just numbered.** `packages/shared/src/usageLimits.ts:27`–`79` `exhaustedUsageWindow()`:
each driver names its windows and how they map to a model —
- Cursor: `apiPercentUsed` and `autoPercentUsed`; auto/default/grok/composer models spend `auto` *and* `api`.
- Antigravity: `agy usage` meters Gemini and Claude/GPT in separate buckets (`gemini-*` vs `3p-*`), so the correct
  bucket is chosen from the model family (`:51`–`63`).
- Codex: seat-based plans spend credits only past their plan windows, so `individual` blocks only when there are no
  `primary`/`secondary` plan windows (`:65`–`71`).
- OpenCode: `go_*` windows apply only to `opencode-go/` models (`:72`–`75`).
This is the part a naive “take the max window” gets wrong: the reported percentage is right, the *model you are about
to use* decides whether it blocks.

**A full window reroutes a new thread instead of failing it.** `usageLimits.ts:81`–`118`
`resolveNewThreadModelSelection()`: when the default model's window is exhausted and a fallback is configured,
installed, signed in, itself not exhausted and allowed for the project, the new thread opens on the fallback and
returns `{ provider, resetsAt }` so the UI can say why. Retinue shows the bar and then lets the turn fail with the
provider's own error.

**A usage page, not a strip.** `apps/web/src/routes/_chat.usage.tsx` plus `components/usage/` (`UsagePage`, `UsageLimits`,
`UsageProviderChart`, `UsageShareBar`, `UsagePriceOverrides`, `usagePriceTable`) [listing] — per-provider charts, a
share bar, and an editable price table so an unknown price is a value the owner sets, never a zero.

## Orca

**Polling is a policy, not an interval.** `src/main/rate-limits/service/provider-usage-gate.ts:48`–`117`: each
provider resolves to `enabled`, `disabled` or `configured-only`; a configured-only provider with no saved credential is
skipped *once* and remembered (`:52`–`53`) instead of being probed on every window focus, and settled readings are kept
across hide/disconnect so a quick reconnect does not refetch (`:54`–`55`).

**Usage rollups by worktree.** `src/main/usage/worktree-attribution`, `rollups`, `scan-worker` [listing] — cost per
worktree, which is what a person actually wants when five agents run in parallel.

## Monocode

**An expired token is not a sign-out.** `crates/monocode-core/src/usage/claude.rs:56`–`72`: when the access token has
expired but a refresh token is present, the error is “Claude usage updates after your next Claude message”, not “sign
in again”; the note at `:50`–`53` explains that the CLI renews on its next run. Retinue distinguishes `no_credentials`
from `unauthorized` (`quotaModel.ts:34`–`42`) but both read “Sign-in needed”.

**Never refresh or write the CLI's token.** `usage/claude.rs:18`–`19`: “The CLI owns its rotating refresh token. Never
refresh or write it here.” — the same rule Retinue's 30 October amendment already sets.

**What not to copy:** the request sends `User-Agent: claude-code/2.1.0` (`usage/claude.rs:32`) — presenting another
client's identity. Retinue's 14 October rule forbids exactly this; keep Retinue's own User-Agent and accept the risk
that the endpoint may one day refuse it.

## Vibe Kanban, OpenBot, OpenHands, Cappy, Synara

- **Vibe Kanban** has no quota model in the crates I read [listing]; it relies on the agent's own errors.
- **OpenBot** routes models through its own proxy and therefore counts tokens itself (from the earlier study,
  `docs/research/accounts-and-openbot-2026-11.md`) — a design Retinue cannot take, because it never holds the token.
- **OpenHands**, **Cappy**, **Synara**: nothing beyond the provider's error text in what I read [listing].

## What Retinue should take

1. **Window semantics per provider** (T3 `usageLimits.ts:27`–`79`): before calling a window “full”, ask whether the
   model in the composer spends that window. Codex's `individual` credits are the clearest case: a seat plan with plan
   windows should not be blocked by a credits window at 100%.
2. **A fallback model on an exhausted window** (T3 `:81`–`118`): a per-bot optional fallback, used only for a *new*
   turn, with the reason shown (“Claude is full until 14:20; starting on Codex”). This is small and very visible.
3. **The expiry distinction** (Monocode `usage/claude.rs:56`–`72`): three states — updatable after the next message,
   signed out, never allowed — instead of two.
4. **A polling policy with a minimum refetch interval** (Orca `provider-usage-gate.ts:52`–`55`) so opening Settings does
   not hammer four endpoints.
5. **Cost per conversation, not only per provider** (Orca `usage/rollups`): “this conversation cost 1.2M tokens” is
   already derivable from the turn rows Retinue stores.

## Rules any of this must respect

- No usage value may be invented, estimated or shown as zero when unknown (`AGENTS.md`, golden rule 2;
  `quotaModel.ts:1`–`2`).
- Reading a CLI's stored sign-in stays opt-in and per-provider; the value is used for one request and never stored
  (30 October 2026 amendment).
- A price the owner sets is not the provider's price: label it as an override (T3's `UsagePriceOverrides` does).

## Still open

- Does Retinue's `quota_poll.rs` already poll on a schedule with a backoff? If not, Orca's min-refetch idea is the fix.
- Whether the Codex seat-plan distinction matters for the owner's account — it needs one real reading from each plan type.
