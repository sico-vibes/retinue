> **Correction (Director, 11 December 2026).** Grok Build needs no API key: Retinue runs the CLI's own `grok usage --json`. See the note at the top of `grok-build.md`, and the owner's decisions as recorded in the 11 December amendment in `AGENTS.md`, which supersede `decisions-draft.md`.

# Plan usage and reset credits: T3 Code, and where Retinue stands

Research note, 10 December 2026. Author: Grey (research lane).

- T3 Code read at commit `984c1485af38cea2c3f1e283d994fcba91e782e0` (`2026-12-10`, shallow clone kept outside the repo).
- Retinue read at commit `8d638c77`.
- Every T3 claim below cites `path:line` from that clone. Every Retinue claim cites a file in this repository.
- Claims that come from reading code but not from running it are marked **(inferred)**. Nothing here was measured against a live account.

The per-provider detail is in five files beside this one: `codex.md`, `claude.md`, `opencode.md`, `grok-build.md`, `antigravity.md`. Reset credits have their own file: `reset-credits.md`.

---

## 1. The question

The owner wants Retinue to show plan usage for five coding agents the way T3 Code's Usage → Limits page does, and to support T3 Code's "usage reset":

- Bars per limit window, labelled with a percentage left.
- A reset-countdown chip ("↻ 5h 0m").
- A white pace marker on each bar.
- A hatched region past the marker.
- "Reset credits" (Anthropic grants, and Codex banked resets).

The five agents are Codex, Claude, Grok Build, OpenCode and Antigravity.

---

## 2. Short answer

T3 Code does not have one usage system. It has one **data model** fed by three different **kinds of source**:

1. The agent's own process answering a question (Codex app server; Claude Agent SDK; Antigravity's `agy usage`).
2. A direct HTTPS call with a stored or given credential (OpenCode Go key; Cursor API key; Claude reset credits).
3. An external hub the user configured (CLIProxyAPI), which is the only path for the xAI `grok` license.

The bars, reset chip, pace marker and hatch are **pure rendering** over two numbers: `usedPercent` and `resetsAt`, plus `windowDurationMins` for the pace. None of the visual features needs another request.

"Reset credits" are **banked quota resets** that can be spent to clear a window early. Reading them is a read; **spending one writes on the owner's account**.

Retinue already has the right shape for Codex, Claude and OpenCode Go: the same two numbers, a pace marker, and a reset chip. It is missing the hatch, the reset credits, two providers (Grok Build and Antigravity), and per-account correctness.

---

## 3. How T3 Code gets the numbers

### 3.1 The data model

`packages/contracts/src/providerUsageLimits.ts`:

- `ServerProviderUsageWindow` (`:13-23`) is `{ id, kind: session|weekly|monthly|other, label, usedPercent 0-100, resetsAt?, windowDurationMins?, modelIds?, providerIds? }`.
- `ServerProviderUsageLimits` (`:47-68`) is `{ checkedAt, windows[], resetCredits?, needsUsageAccess?, unavailable?{unsupported|probeFailed} }`.
- `ServerProviderResetCredits` (`:36-43`) is `{ availableCount, nextExpiresAt?, nextCreditId?, options?[] }`; each option (`:27-33`) is `{ creditId, label, description, availableCount, expiresAt? }`.

So every provider normalises into the same window list. Provider differences live only in how the list is filled.

### 3.2 How often it polls

There is no dedicated usage timer. `checkUsageLimits` is part of the managed-provider refresh, and that refresh uses the **provider health interval**:

- Default `DEFAULT_PROVIDER_HEALTH_REFRESH_INTERVAL = Duration.minutes(5)` (`packages/contracts/src/settings.ts:1166`).
- Presets: performance 1 min, balanced 5 min, battery-saver 15 min (`packages/shared/src/backgroundActivitySettings.ts:23-57`).
- `packages/provider-core/src/server/managedProvider.ts:640-670` applies the probe and reads that interval.
- The Usage page's Limits tab also refreshes itself while visible (`apps/web/src/components/usage/UsagePage.tsx:366-372`).

**Retinue:** one fixed `QUOTA_POLL_INTERVAL = 5 min` (`crates/retinue-daemon/src/quota.rs:11`), plus a poll on `runtime.changed` and on `quota.refresh` (`crates/retinue-daemon/src/quota_poll.rs:229-243`, `crates/retinue-daemon/src/router.rs:352-356`).

### 3.3 The four visual features

All four are computed from the window alone.

**Percent left.** `remainingPercent = round(100 - usedPercent)` (`packages/shared/src/usageLimits.ts:858-860`). T3 shows "% left" by default, because `usageLimitsShowUsed` defaults to `false` (`packages/contracts/src/settings.ts:445`); the setting flips it to "% used" (`apps/web/src/components/usage/UsageLimits.tsx:136-139`). Retinue always shows "% used" (`apps/desktop/src/ui/QuotaBar.tsx:22,60`).

**Reset chip.** `resetCountdown()` returns `now`, `momentarily` (under a minute) or `in ms` (`packages/shared/src/usageLimits.ts:918-927`). The "↻ 5h 0m" form is `formatResetsIn(window, now, m, "refill")` (`packages/shared/src/usageLimitsCopy.ts:218-238`).

**Pace marker.** Even pace is where the window's time has elapsed:

```
elapsedShare = clamp((length - (resetsAt - now)) / length, 0, 1)   // :872-878
paceRemainingPercent = round((1 - elapsed) * 100)                    // :881-887
```

The marker is drawn at that percentage (`apps/web/src/components/usage/UsageLimits.tsx:89-121, 213-219`). The icon next to the chip is `paceOf` (`:889-901`): more than **+5** points used above elapsed is "ahead", below **-5** is "under", else "on".

**Hatched region.** Only the pooled, per-account bars draw it (`apps/web/src/components/usage/UsageLimitsPooled.tsx:418-470`):

```
showRefillHatch = remaining < 100 && Boolean(reset) && refillPercent > 0
hatchWidth      = min(100 - remaining, refillPercent)
```

`refillPercent` is the amount the window gains at its reset (`packages/shared/src/usageLimits.ts:713-755`). For a normal window it is the current used amount; when a 5-hour window is blocked by a spent weekly window it is `100` or `100 - used`. The single-account `WindowBar` (`UsageLimits.tsx:124-222`) has **no** hatch.

> **Inference, needs the owner's live check.** The owner described a "hatched part past the pace marker". The code has exactly one hatch, and its size is the refill amount, not a forward spend forecast. There is no regression or burn-rate projection anywhere in the usage code (the daily chart is token/cost history, a different view). If the live page shows a hatch that grows with the pace, it is this refill hatch drawn inside the "used" fill when you are ahead of pace — not a prediction. This should be confirmed against the owner's screenshot before we copy it.

### 3.4 Named account folders

T3 keeps one home per provider instance and reads usage from **that** instance:

- Claude: `homePath` or `CLAUDE_CONFIG_DIR` (`apps/server/src/provider/Drivers/claudeUsage.ts:139-148`); `.claude.json` from the same dir (`apps/server/src/provider/claudeResetCredits.ts:243-250`).
- Codex: `homePath`/`CODEX_HOME`, with an optional auth overlay (`apps/server/src/provider/Drivers/CodexHomeLayout.ts:56-79`); the limits come from the app server started for that home (`apps/server/src/provider/CodexProvider.ts:710-730`, `apps/server/src/provider/Drivers/CodexDriver.ts:410-456`).
- Antigravity: a private profile directory under the state dir (`apps/server/src/provider/antigravityAuthSupport.ts:185-192`), and the token is copied into a temp `$HOME/.gemini/antigravity-cli/` for the read (`apps/server/src/provider/antigravityUsageLimits.ts:134-177`).
- OpenCode: `XDG_DATA_HOME`/`OPENCODE_DB`/`OPENCODE_AUTH_CONTENT` (`packages/provider-opencode/src/server/usageLimits.ts:96-131`).
- Grok Build: the per-instance key (`packages/provider-cursor/src/server/driver.ts:286-295`).

**Retinue** has named accounts (`crates/retinue-daemon/src/accounts.rs:42-57`): `claude`, `codex`, `opencode`, each a folder under `<data>/accounts/<id>`, pointed at by `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, or `XDG_CONFIG_HOME`+`XDG_DATA_HOME`. But the quota readers read the **process environment's default paths only** (`crates/retinue-daemon/src/quota_sources.rs:69-76, 267-286`), so a bot on a named account shows the default account's bars. That is a correctness bug independent of the new providers.

---

## 4. Per-provider summary

Detail and citations are in each provider file. This is the map.

| Provider (T3) | Retinue agent | Where the numbers come from | Credential and where it is read | Poll |
|---|---|---|---|---|
| Codex | `codex` | Codex app server `account/rateLimits/read` (`CodexProvider.ts:710-730`) | The app server's own `CODEX_HOME` login; T3 reads no file **(inferred from no file read)** | 5 min |
| Claude | `claude` | Claude Agent SDK `usage_EXPERIMENTAL…` answered by the `claude` CLI (`ClaudeProvider.ts:548-576`) | The CLI's own sign-in; reset credits also read `.credentials.json` (`claudeResetCredits.ts:194-201`) | 5 min |
| OpenCode | `opencode` | `GET https://opencode.ai/zen/go/v1/usage` (`packages/provider-opencode/src/server/usageLimits.ts:139`) | `auth.json` or the read-only credential DB, or `OPENCODE_API_KEY` (`:96-131`) | 5 min |
| Grok Build | `cursor` (displayed "Cursor CLI") | `POST https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage` (`packages/provider-cursor/src/server/usageLimits.ts:90-99`) | `CURSOR_API_KEY` the owner gave T3, exchanged at `api2.cursor.sh/auth/exchange_user_api_key` (`packages/provider-cursor/src/server/apiKey.ts:12-24`) | 5 min |
| Antigravity | `antigravity` | `agy usage --json` (`antigravityUsageLimits.ts:185-205`) | Antigravity's OAuth token, copied into a temp home (`:134-177`) | 5 min |

> **Naming, please confirm.** T3's "Grok Build" is not the xAI `grok` CLI. `docs/user/providers-grok.md:1-17` says it runs "through the bundled Cursor SDK", uses `CURSOR_API_KEY`, and "still uses `cursor`" as its provider id. Retinue lists two separate agents: `cursor` ("Cursor CLI", command `agent`) and `grok` ("Grok CLI", command `grok`, npm `@xai-official/grok`) (`crates/retinue-daemon/src/agent_install.rs:189-191`). The owner's "Grok Build" is almost certainly Retinue's `cursor` agent. The Retinue `grok` CLI is a different product; T3 has no direct usage path for it, only the hub `xai` path in `cliproxyApi.ts:411-429`.

---

## 5. Reset credits

Full detail in `reset-credits.md`. Summary:

- **Claude** ("Cedar Ember" grants). Read with the existing token at `GET https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1` (`apps/server/src/provider/claudeResetCredits.ts:210-230`). The organization UUID comes from `.claude.json` `oauthAccount.organizationUuid` (`:243-250`). Kinds: 5-hour, weekly, Fable, full (`:105-128`). **Spending** is `POST /api/organizations/{org}/reset_rate_limits` with `{ program: "cedar_ember", grant_id, request_id }` (`:260-320`) — this changes the account.
- **Codex.** `rateLimitResetCredits` is part of `account/rateLimits/read` (`CodexProvider.ts:720`). **Spending** is the app-server method `account/rateLimitResetCredit/consume` with an idempotency key (`apps/server/src/provider/Drivers/CodexDriver.ts:408-456`; schema `packages/effect-codex-app-server/src/_generated/schema.gen.ts:1186-1204`).
- **The hub path.** For a CLIProxyAPI hub, Codex credits are `chatgpt.com/backend-api/wham/rate-limit-reset-credits` (`apps/server/src/usage/cliproxyApi.ts:236-258, 591-648`).
- **Serialisation and confirmation.** Both direct paths go through `resetCreditCoordinator`, which locks on the login directory, keeps one idempotency key until an answer, and re-probes after a reset (`apps/server/src/provider/resetCreditCoordinator.ts:51-102`). The UI confirms before spending (`apps/web/src/components/usage/UsageLimits.tsx:314-349`).

Retinue has **no** reset-credit support anywhere. Its Codex adapter deliberately asks the app server to exclude reset-credit details: `"excludeResetCreditDetails": true` (`crates/retinue-adapter-codex/src/lib.rs:1432`).

---

## 6. What Retinue does today

Files: `crates/retinue-daemon/src/quota.rs`, `quota_poll.rs`, `quota_sources.rs`, `crates/retinue-adapter-codex/src/lib.rs`, and the window's `apps/desktop/src/ui/QuotaBar.tsx`, `quotaModel.ts`, `SidebarUsage.tsx`, `usage.css`.

- **Model.** `ProviderQuota { provider, runtime_id, fetched_at, ordinary_usage_allowed, limits[] }`, each limit `{ label, primary?, secondary? }`, each window `{ used_percent, remaining_percent, resets_at?, window_duration_mins? }` (`quota.rs:14-56`). There is no `kind`, no multiple named windows per provider beyond `label`, no reset credits, no plan.
- **Sources.** Codex via its app server (`crates/retinue-adapter-codex/src/lib.rs:1410-1441`), Claude and OpenCode Go via stored sign-ins (`quota_sources.rs`), behind `usage.readCliSignIns` (`quota_poll.rs:101-103, 178-181`). No Grok Build, no Antigravity.
- **Rendering.** `LimitMeter` draws a fill and a pace tick; `LimitRow` shows label, meter, used %, reset countdown (`apps/desktop/src/ui/QuotaBar.tsx:10-25`, `usage.css:3-14`). Pace comes from `windowElapsedPercent`, same formula as T3 (`apps/desktop/src/ui/quotaModel.ts:107-113`). There is no "show left" toggle and no hatch.
- **Surfaces.** One Usage popover plus one sidebar line (`apps/desktop/src/ui/SidebarUsage.tsx`, `QuotaBar.tsx:48-61`). No full Usage page.

---

## 7. Feature matrix

Rows are providers; columns are the five features. `has` / `part` / `miss`.

| Provider | Bars | Reset chip | Pace marker | Hatch/projection | Reset credits |
|---|---|---|---|---|---|
| **Codex** | has (Session, Weekly; monthly for Free/Go; monthly credit line) | part (chip is there; no "↻" refill style) | has | miss | miss (adapter excludes details) |
| **Claude** | has (5-hour, weekly, model-scoped) — **part**: no monthly spend, no zero-spend cap | part | has | miss | miss |
| **OpenCode** | has (5-hour, weekly, monthly) | part | has (5h and weekly only) | miss | n/a |
| **Grok Build** | miss | miss | miss | miss | n/a |
| **Antigravity** | miss | miss | miss | miss | n/a |

Notes on the `part`s:

- Codex: T3 derives `kind` from the reported window length and treats Free/Go as monthly (`apps/server/src/provider/codexUsageLimits.ts:59-98`), and adds an `individual` monthly credit line. Retinue maps primary/secondary only.
- Claude: T3 adds `monthly_spend` from `extra_usage`/`spend` and a `zeroSpendCap` flag (`apps/server/src/provider/claudeUsageLimits.ts:96-117, 216-230`). Retinue reads `seven_day_opus/sonnet/fable` and nothing about spend (`quota.rs:152-164`).
- OpenCode: Retinue's rolling window is `Some(300)` and weekly `Some(10_080)` (`quota.rs:181-185`); monthly has no duration, so it gets no pace marker — same as T3.
- Reset chip: Retinue's `resetIn` yields "4h 59m" (`quotaModel.ts:116-125`), which is the same content as T3's "↻ 4h 59m" minus the glyph and the "refill" wording.

---

## 8. Governance: what today's rules allow

The relevant rule is the 30 October 2026 usage-bar amendment in `AGENTS.md`: to show usage bars, the daemon may read **Claude Code's `.credentials.json`** and **OpenCode's `auth.json` (or its credential database, read-only)**, and send each **only to that provider's own usage endpoint**, behind `usage.readCliSignIns`, never stored, logged, copied or backed up. "Codex's usage comes from its own app server and isn't part of this." The invariants page repeats it (`docs/reference/invariants.md:11`), and the architecture test already allows the one HTTP client in `quota_sources.rs` (`docs/reference/invariants.md:48`).

| Read | Today's rules | Why |
|---|---|---|
| Codex bars (app server) | **Allowed** | Named in the amendment. |
| Codex reset credits — read | **Allowed (with a caveat)** | Same app server call; the adapter currently asks it to hide them. Reading them is not a new credential. |
| Codex reset credits — spend | **Needs a decision** | Writes on the account. |
| Claude bars | **Allowed** | Named in the amendment. |
| Claude reset credits — read | **Needs a decision** | Same token and same `/api/oauth/usage` host and path, but new params (`cedar_ember`) **and** a new file read: `.claude.json` for `organizationUuid`. On macOS T3 reads no token for this at all (`claudeResetCredits.ts:194-201`), so a Mac path is undecided. |
| Claude reset credits — spend | **Needs a decision** | `POST …/reset_rate_limits` writes on the account. |
| OpenCode Go bars | **Allowed** | Named in the amendment. |
| Grok Build bars | **Needs a decision** | A new provider and a new endpoint (`api2.cursor.sh`). Allowed only if the key is one the owner gives Retinue, not one copied from the CLI's store; even then the amendment names no Cursor read. |
| Antigravity bars | **Needs a decision (narrow)** | A new local command. If Retinue only parses `agy usage --json` and never opens or copies the token, it mirrors the Codex "own process" pattern; but the token copy T3 uses is forbidden by "never copied", so the decision must say which variant. |
| Named-account bars | **Needs a clarifying decision** | The amendment names "`.credentials.json`" without saying whether it means the default account or the account the conversation uses. It should be the latter, or every named account shows the wrong bars. |

The rule that binds them all: "A coding agent's sign-in is never read or stored" (`AGENTS.md`), and a value must never appear in a log, a backup or a diagnostics bundle (invariants `:12`).

---

## 9. Decisions the owner must make

Each is one sentence. The draft amendment paragraphs are in `decisions-draft.md`, written in `AGENTS.md` style so they can be pasted and edited.

1. **Which agent is "Grok Build"?** Confirm it is Retinue's `cursor` agent (T3's Cursor SDK), not the xAI `grok` CLI, which T3 has no usage path for.
2. **Allow Grok Build usage**, reading only an owner-supplied `CURSOR_API_KEY` and sending it only to `api2.cursor.sh`.
3. **Allow Antigravity usage**, by running `agy usage --json` and reading only its output, with no token file opened or copied by Retinue.
4. **Allow reading Claude reset credits**, through the existing token at `/api/oauth/usage?cedar_ember=1` plus `.claude.json` for the org id.
5. **Allow spending a reset credit** (Claude and Codex), only from an owner card in that conversation, never from Full access, automations, remote devices or chat.
6. **Extend the usage exception to named accounts**, so a bot's bars come from its own folder.
7. **Choose the switches**: keep one `usage.readCliSignIns`, or add a second switch so Antigravity and Grok Build can be on while stored-sign-in reads stay off.

---

## 10. Proposed implementation split

Two lanes, because the work divides cleanly along the daemon/window boundary. The backend lane lands first for Codex and Claude reset credits; the UI lane can start against fixtures.

### Backend, daemon (Rust) — OpenCode/Gogo lane

Files:

- `crates/retinue-daemon/src/quota.rs`: add `kind`, named windows and durations, `resetCredits`, and keep unknowns null. New normalisers for Grok Build (monthly) and Antigravity (groups → 5h/weekly).
- `crates/retinue-daemon/src/quota_sources.rs`: add Cursor (`exchange_user_api_key` then `GetCurrentPeriodUsage`) and Antigravity (`agy usage --json`) readers; add Claude reset-credit read (`cedar_ember`) and the two redeemers; read credentials from the **account folder** when the runtime has one.
- `crates/retinue-daemon/src/quota_poll.rs`: poll all five; gate each new source on its switch; new `quota.consumeResetCredit` path behind a permission card.
- `crates/retinue-adapter-codex/src/lib.rs`: stop passing `excludeResetCreditDetails: true`; add a `consumeResetCredit` adapter method calling `account/rateLimitResetCredit/consume`.
- `crates/retinue-storage`: persist `resetCredits` and per-account quota.
- `apps/desktop/src/remote/tiers.json`: new methods `never`; `docs/remote/THREAT_MODEL.md` rows for the two new endpoints and the write.
- Tests in `quota.rs` (normalisers, no secrets in output), `quota_sources.rs` (HTTP shapes, per-account paths), and a redaction test for the new endpoints.

### Window, UI (TypeScript/React) — Director lane

Files:

- `apps/desktop/src/ui/quotaModel.ts`: `kind`-aware labels, "% left / used" toggle, `resetCredits`, per-account rows.
- `apps/desktop/src/ui/QuotaBar.tsx`: "% left" default, hatch, reset-credit row and confirm dialog.
- `apps/desktop/src/ui/usage.css`: hatch pattern, refill chip style.
- `apps/desktop/src/ui/SidebarUsage.tsx`: stacked Session/Weekly line already exists; add the reset-credit affordance only where it belongs.
- `apps/desktop/src/ui/SettingsSheet.tsx`: the switch(es) and the exact "what it reads" copy, mirroring `UsageAccessReads.tsx:1-27` in T3.
- `apps/desktop/src/preview/fixtureBridge.ts`: demo entries and fixtures for Grok Build, Antigravity, reset credits and the read-off states, because "everything is demoable" (`AGENTS.md`, 21 November 2026) and the coverage test will fail otherwise.
- `apps/desktop/src/remote/tiers.parity.test.ts`: keep the new methods in step.

The reset-credit dialog is a spend, so it belongs with the same owner-card machinery as today's approvals, not with the poll loop.

---

## 11. What is assumed, and what to check live

- **Inferred:** Codex's limits credential is the app server's own login and no Retinue-side file read is needed. No file read exists in the code, but I did not trace the app server's auth storage.
- **Inferred:** the owner's "hatched part past the pace marker" is the refill hatch, not a forecast (see §3.3). Confirm against the live page.
- **Assumed, from the doc not the binary:** "Grok Build" is Retinue's `cursor` agent (`docs/user/providers-grok.md:1-17`); the installed `agent` binary's own sign-in was not exercised.
- **Unverified:** every endpoint shape is taken from T3's Zod/Schema decoders and fixtures, not from a live response.
- **Not checked:** whether Cursor's `GetCurrentPeriodUsage` still accepts a `CURSOR_API_KEY` exchange for a Grok Build plan today; T3's error string "Grok Build usage for an API key requires the default Cursor endpoint" (`packages/provider-cursor/src/server/usageLimits.ts:80-85`) suggests the path is live.

---

## 12. Sources

- T3 Code clone, commit `984c1485` (see the `path:line` citations throughout and in the provider files).
- `AGENTS.md`: the 30 October 2026 usage-bar amendment; the 21 November 2026 demo rule.
- `docs/reference/invariants.md`, rows 11, 12 and 48.
- Retinue `crates/retinue-daemon/src/{quota,quota_poll,quota_sources,accounts,router}.rs`, `crates/retinue-adapter-codex/src/lib.rs`, `apps/desktop/src/ui/{QuotaBar,quotaModel,SidebarUsage,usage.css,SettingsSheet}.tsx`.
