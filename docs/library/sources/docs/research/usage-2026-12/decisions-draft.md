> **Correction (Director, 11 December 2026).** Grok Build needs no API key: Retinue runs the CLI's own `grok usage --json`. See the note at the top of `grok-build.md`, and the owner's decisions as recorded in the 11 December amendment in `AGENTS.md`, which supersede `decisions-draft.md`.

# Draft amendments for the owner to approve

Proposed wording for `AGENTS.md`, in its style. These are drafts, not in force. Each amends the 30 October 2026 usage-bar sign-in exception for the path named. Approve, edit or refuse each one.

---

## A. Grok Build usage

# Amendment (10 December 2026): usage bars for Grok Build

Owner decision of 10 December 2026. It amends the 30 October 2026 usage-bar sign-in exception for Grok Build only.

- **What Grok Build is here.** Retinue's `cursor` agent (T3 Code's "Grok Build", the bundled Cursor SDK). It is not the xAI `grok` CLI.
- **The read.** To show its usage bar, the daemon may read the owner's own `CURSOR_API_KEY` — the key the owner gives Retinue, never one copied from a CLI's store — and send it only to Cursor's own hosts: `api2.cursor.sh/auth/exchange_user_api_key`, then `api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage`. Nothing else leaves the machine.
- **The key.** Stored like any other owner-provided key, never logged, returned, backed up or sent anywhere but those two calls, and held only for the read.
- **Off until chosen.** The read is part of the usage switch and is a read only.

---

## B. Antigravity usage

# Amendment (10 December 2026): usage bars for Antigravity

Owner decision of 10 December 2026. It amends the 30 October 2026 usage-bar sign-in exception for Antigravity only.

- **The read.** To show its usage bars, the daemon may run the agent's own `agy usage --json` and read only its JSON output.
- **No token copy.** Retinue never opens, copies or stores Antigravity's OAuth token. It points `HOME` at the account's own folder and lets `agy` read its own sign-in, as the Codex app server reads its own.
- **Read only, off until chosen.** Part of the usage switch; it changes nothing on the account.

---

## C. Claude reset credits

# Amendment (10 December 2026): reading and spending Claude reset credits

Owner decision of 10 December 2026. It amends the 30 October 2026 usage-bar sign-in exception for Claude's reset credits only.

- **The read.** The access token already read for the Claude usage bar may also ask `GET https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1` for banked reset grants, and `.claude.json` may be read for `oauthAccount.organizationUuid` only. Only the count, kind and expiry of each grant is kept; no token, grant id or account id reaches the database, a log, a backup or a push.
- **The spend is an owner card.** Redeeming a grant is a write on the owner's account. It happens only from a card the owner approves in that conversation, is serialized per login folder with one idempotency key, and re-reads the limits after. It is never offered to Full access, an automation, a remote device or a chat channel, and never happens without the card.
- **The record.** Every redemption is one content-free line in that host's activity list.

---

## D. Codex reset credits

# Amendment (10 December 2026): Codex reset credits

Owner decision of 10 December 2026. It extends the 30 October 2026 rule that Codex's usage comes from its own app server.

- **The read.** Reading `rateLimitResetCredits` from `account/rateLimits/read` is part of that usage read; the adapter stops asking the app server to hide them.
- **The spend is an owner card**, through the app server's `account/rateLimitResetCredit/consume`, under the same rules as Claude's: card-only, serialized, re-read after, never from Full access, an automation, a remote device or chat.

---

## E. Usage for a named account

# Amendment (10 December 2026): usage bars for a named account

Owner decision of 10 December 2026. It clarifies the 30 October 2026 usage-bar sign-in exception for named accounts.

- **The bars follow the bot.** When a conversation runs on a named account, the daemon reads that account's own folder — `<data>/accounts/<id>/.credentials.json`, or that folder's `auth.json` and credential database — and sends it only to the provider's usage endpoint. The window shows that account's bars, never the default account's.
- **Same limits.** The credential is never stored, logged, copied or backed up; it is held only for the read; the read is part of the usage switch and does not travel in backups.

---

## F. The switch, if the owner wants two

If the owner chooses separate switches, add to whichever amendment above applies:

- **One switch per kind of read.** `usage.readCliSignIns` stays the switch for reading a stored CLI sign-in (Claude, OpenCode, a named account). A second switch, `usage.readAgentUsage` (or similar), covers the reads that use the agent's own command or an owner-supplied key (Antigravity, Grok Build). Both are off by default and never travel in backups.
