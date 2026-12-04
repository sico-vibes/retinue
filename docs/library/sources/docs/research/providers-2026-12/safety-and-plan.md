# Safety map, and the plan to build it

Research and plan for the Director and the owner, 3 December 2026. Research only: no product code changed, no commits. This file maps each of the five providers' sign-in methods against the rules this repository runs on, says what is known and what is not, and then splits the work into lanes that can run side by side.

Companion files: `t3code-providers.md` (how T3 Code runs each provider), `openbot-login.md` (OpenBot's flows and the AGY screen), `t3code-cli-updates.md` (the update-everything behaviour).

---

## 1. The rules as they stand

Four texts decide every design in this file. They are quoted, because the whole point of the page is to be judged against them rather than against taste.

**(a) The golden rule.** "No copied provider authentication, no scraping the provider's terminal, no raw provider JSON in React, prompts go through stdin/protocol… The one owner-approved exception is opt-in cloud dictation" **[code]** `.claude/skills/retinue-development/SKILL.md:20`. The 30 October usage-bar read is a second, narrow exception (`AGENTS.md`, 30 October amendment).

**(b) The account rule, already implemented.** "An account is a config folder the CLI is pointed at by environment… Nothing here reads a token or a credential file; who is signed in comes from the CLI's own output" **[code]** `crates/retinue-daemon/src/accounts.rs:1-6`.

**(c) The Pi sign-in amendment (29 November 2026), which is the closest precedent to what the owner is asking for.** Settings may open a terminal running `pi auth login <provider>`; "Retinue reads only which provider names have an entry in that file, never a value, and signs out with `pi auth logout <provider>`. It never copies, stores, logs, backs up or forwards the credential, and never passes it to any child but Pi" (`AGENTS.md`).

**(d) The install/update amendment (21 November 2026, now built).** A download-and-execute path with an allowlist, a publisher digest compared before anything runs, versioned folders, `runtime.install.*` class `never`, and a `drop` event **[code]** `crates/retinue-daemon/src/agent_install.rs:52-148`; `apps/desktop/src/remote/tiers.json:271-306`; `docs/remote/THREAT_MODEL.md` §25.

**Nothing in (a)–(d) forbids what this plan proposes.** The three core providers and Grok Build are plain cases of (b) and (c). Antigravity's *single-account* case is also (b): the CLI holds a keyring entry and answers over ACP. Only Antigravity's *multi-account* case, and any decision to parse a login command's output in-app, need the owner's word, and §5 says so before the plan builds on them.

---

## 2. The safe pattern, stated as five rules

1. **The CLI's own login runs in the CLI's own process.** Retinue starts it and does not become an OAuth client. No client id of ours, no redirect we own, no token exchange.
2. **Retinue never reads or stores the credential.** Not the keyring, not `auth.json`, not `.credentials.json`, not a file we created for the purpose. If a value is needed later, the CLI reads it itself.
3. **Status is a question to the CLI.** Either its own status output (`claude auth status`, `codex` `account/read`, `opencode auth list`) or the protocol (`initialize` + `session/new`). Unknown stays unknown; it is never "signed out" by default.
4. **The only bytes Retinue reads from a login are the ones the person needs to see**: a sign-in URL, and the acknowledgement that the command exited. No escape-code stripping, no pattern-matching a token, no reading a TUI.
5. **Sign-out is the CLI's own command**, run in the same environment. Delete-the-folder stays the heavier option, with the warning it already has.

**The one thing every provider below shares:** the environment that points a CLI at one account folder is the only account mechanism Retinue offers. No second credential store, no proxy, no token broker.

---

## 3. Per provider: what we ask, what we run, what we never touch

Confidence is about the *command*, not about whether a CLI is installed on this machine.

### 3.1 Claude Code (`claude`)

| | |
|---|---|
| Status | `claude auth status` — JSON, `loggedIn`, `email`, `subscriptionType`; exit 0/1. **High**: parsed today, `crates/retinue-runtime/src/account.rs:59, 68-78` |
| Login | `claude auth login` **[docs]** `code.claude.com/docs/en/cli-reference`; Retinue's terminal window currently runs `claude` and prints "type /login" (`apps/desktop/src-tauri/src/lib.rs:2258-2267`), and `account_login_script` already runs `claude auth login` for a named account (`:2269-2282`) |
| Logout | `claude auth logout` **[docs]** |
| Account isolation | `CLAUDE_CONFIG_DIR` **[docs]**; already used (`accounts.rs:47-57`) |
| Where the credential lives | The CLI's own: OS keychain, or `.credentials.json` under the config dir. Retinue touches it only in the usage-bar read, which is separate and owner-approved |
| Unknown | Whether `CLAUDE_CONFIG_DIR` moves the credential as well as settings (open since 11 November). Cheap test: sign in with the variable set and list the folder |

**Verdict: inside the rules with no change.** Keep the terminal-window sign-in; it is already built and is the most conservative of the five.

### 3.2 Codex (`codex`)

| | |
|---|---|
| Status | Codex app-server `account/read` (Retinue's current read, `account.rs:209-241`). `codex login status` is also used in one branch (`crates/retinue-runtime/src/lib.rs:674`) |
| Login | `codex login` **[docs]** `developers.openai.com/codex`; selects the ChatGPT or API-key path |
| Logout | `codex logout` — T3 watches `auth.json` being rewritten by it **[code]** `Drivers/CodexDriver.ts:420-423` |
| Account isolation | `CODEX_HOME` (must already exist) **[docs]**, already used |
| Where the credential lives | `$CODEX_HOME/auth.json`, written by the CLI |
| Unknown | Nothing material. T3's "Connect with ChatGPT" is *not* a model to copy: T3 holds the plan token and serves it to Codex over a private pipe (`CodexManagedTokenBroker.ts:45-208`) |

**Verdict: inside the rules.** The only rule-relevant sentence to write in the UI is the one that says the sign-in is Codex's own and Retinue never holds the result.

### 3.3 OpenCode (`opencode`)

| | |
|---|---|
| Status | `opencode auth list --format json` — already parsed (`account.rs:60, 105-117`) |
| Login | `opencode auth login` **[docs]** `opencode.ai/docs/cli` |
| Logout | `opencode auth logout` **[docs]** (not re-read this round; the command has existed alongside `auth login`/`auth list`) |
| Account isolation | `XDG_CONFIG_HOME` + `XDG_DATA_HOME` **[inference]** — OpenCode documents `~/.config/opencode` and never mentions XDG, which is the open risk from 11 November |
| Where the credential lives | OpenCode's `auth.json` / credential database under its data dir |

**Verdict: inside the rules**, with the XDG question still open. If Windows OpenCode ignores the XDG variables, OpenCode is "one account only" and the UI must say so.

### 3.4 Antigravity (`agy`)

| | |
|---|---|
| Status | No status command. ACP `initialize` + `session/new`; `-32000` "Authentication required" means signed out. **High**: already implemented and tested (`crates/retinue-runtime/src/lib.rs:712-788`; `providers.rs:64-78`) |
| Login | `agy acp --login`: "Sign in with Google interactively in the terminal by pasting a code, then exit. Works over SSH" **[docs]** Google; T3 runs exactly this (`Drivers/AntigravityDriver.ts:566-636`) |
| Logout | `/logout` in the CLI "purges saved authentication profiles from your operating system's keyring" **[docs]** Google. There is **no documented non-interactive `agy logout`**, so Retinue's sign-out is the open question (send `/logout` into a session, or delete the account folder with the warning it already has). T3 does not have this problem: it owns the profile folder and removes the file (`AntigravityProvider.ts:710` clears its metadata; the credential is its own profile file) |
| Account isolation | **Single account, today**: one keyring profile per OS user, no documented folder override |
| Multi-account, as T3 ships it | `--gemini-dir <profile>/gemini`, `GEMINI_HOME`, `AGY_ACP_FORCE_FILE_STORAGE=1`, a synthetic `SSH_CONNECTION`, `AGY_CLI_DISABLE_AUTO_UPDATE=true` **[code]** `antigravityAuthSupport.ts:201-239, 575-599` |
| Where the credential lives | Keyring (default), or a **file in the profile folder** when file storage is forced |

**Verdict: single account is inside the rules with no change** — the CLI's own sign-in, the protocol for status, and Retinue never touches the keyring.

**Multi-account is a decision, not a detail** (§5, decision 2). It means (i) telling `agy` it runs over SSH so that it stores the token in a file instead of the keyring, which is a lie about the environment, and (ii) a credential in an unencrypted file protected only by folder permissions. Both are defensible — T3 ships them — but neither is something to adopt silently under a rule that says "the owner checks the terms".

### 3.5 Grok Build (`grok`)

| | |
|---|---|
| Status | No status command listed. ACP `initialize` + `session/new`, the same probe as Antigravity, against `grok agent stdio` **[docs]** `https://docs.grok.com/build/cli/reference` |
| Login | `grok login` (browser); `grok login --device-auth` (device code, for SSH and headless) **[docs]** |
| Logout | `grok logout` — "Sign out and clear cached credentials" **[docs]** |
| Version | `grok version`; update with `grok update`, and check with `grok update --check` **[docs]** |
| Account isolation | **None documented.** Credentials are `auth.json` under `~/.grok`; no folder variable is documented |
| Where the credential lives | `~/.grok/auth.json`, written by the CLI. T3's SDK-held API key is the *old* path and must not be copied |
| Unknown | Whether `grok login`'s credential is what `grok agent stdio` reads, on Windows. Whether `grok` runs natively on Windows (its requirements page says "use PowerShell or WSL") |

**Verdict: inside the rules, single account, once the unknown is tested.** `--device-auth` is the better default for a desktop app on Windows: the CLI prints a URL and a short code, and the person finishes on any device, which is exactly the OpenBot screen the owner liked (see `openbot-login.md` §3). This row already exists in the right shape — `providers.rs:55-63` names `grok`, `agent stdio`, `grok login` — so the work here is a display name and a sign-in panel, not a new provider.

### 3.6 What is removed, and why that is a safety win

| Id | Removed | Consequence |
|---|---|---|
| `pi` | adapter crate, Pi page, Pi provider row, `PI_*` constants, the 29 November sign-in path, Pi's install row | one fewer provider whose credentials Retinue *may* hold a key for (the 16 November amendment); the amendment's raison d'être goes with it |
| `qwen` | ACP row, discovery id | one fewer unproven ACP surface |
| `cursor` | the legacy `agent acp` row | one product, one row; the row that remains is the binary Grok Build 2.0 actually ships |

---

## 4. What would need an owner amendment, and what would not

| Proposal | Needs an amendment? | Why |
|---|---|---|
| Run `claude auth login`, `codex login`, `opencode auth login`, `grok login`, `agy acp --login` as the CLI's own process | **No** | this is the pattern (b) and (c) already describe |
| Ask each CLI for status (CLI output or protocol) | **No** | already the account rule |
| Read **one URL line** from `agy acp --login` / `grok login --device-auth` and show it, then write the person's code to the child's stdin | **Yes, narrow** | it touches "no scraping the provider's terminal". It is not token scraping, but the rule does not distinguish, and the 14 October dictation precedent shows how such an exception is written down: named path, named evidence, named limits |
| Keep the terminal window as the sign-in surface for all five | **No** | the existing, tested mechanism (`runtime_terminal`) |
| Multi-account Antigravity with forced file storage | **Yes** | a lie about the environment (`SSH_CONNECTION`) and an unencrypted credential file; both need the owner's informed yes |
| `CURSOR_API_KEY` / `XAI_API_KEY` / `GEMINI_API_KEY` fields | **No, and no**: an API key typed into Retinue is a credential Retinue holds. Do not offer it. Say why in the UI if the CLI needs one |
| Reading `auth.json` to show an email | **No, never** | forbidden by (b) and (c) |

**The amendment text to add, if the owner approves the in-app code flow** (one paragraph in `AGENTS.md`, in the style of the 29 November one):

> **In-app sign-in for Antigravity and Grok Build (date, decision).** Settings may start the vendor's own login command (`agy acp --login`, `grok login --device-auth`) as a child of the daemon and read its standard output for **one thing only: a line that is the sign-in URL**, which it shows to the owner. The owner's code is written to that child's stdin. Retinue never reads a token, never parses an escape sequence, never retries, and never stores the URL or the code. The credential is written by the CLI, in its own folder; status comes from the CLI's own command or protocol. This amends "no scraping the provider's terminal" for these two commands only.

---

## 5. Decisions the owner must make

1. **Sign-in surface.** (A) Keep the terminal window for all five, and add an in-app panel only for AGY and Grok Build, where the CLI's own login prints a link and takes a code. (B) Move all five in-app, which needs the same amendment plus reading output from three more CLIs. **Recommendation: A.** It needs one narrow amendment, keeps three working flows untouched, and gives the owner the OpenBot-style screen exactly where the CLI supports it.
2. **Antigravity accounts.** (A) Single account, keyring, no amendment. (B) Named accounts with forced file storage, as T3 ships it. **Recommendation: A now, B only if the owner wants a second Google account**, and then as its own lane with its own `AGENTS.md` sentence.
3. **Grok Build's id.** `grok` (recommended: it is already the right row, the id matches the executable, nothing migrates) or `cursor` (matches T3, but that row points at the legacy `agent` binary and would have to be repointed silently). Display name "Grok Build" either way.
4. **One update button, or per-provider only.** The owner asked for one; `t3code-cli-updates.md` §7 is the behaviour. The cost is one new daemon run object; the alternative is what exists (a dialog per provider).

---

## 6. Backend plan

### 6.1 The provider table (one small change, no new machinery)

`crates/retinue-runtime/src/providers.rs`:

- `ACP_PROVIDERS` drops `qwen` **and** `cursor`, keeps `antigravity`, and keeps `grok` with one change: `display_name: "Grok Build"`. Its command, args, sign-in command and install hint already match the 2.0 reference (`providers.rs:55-63`); the install hint should name `https://x.ai/cli`.
- Delete the Pi constants; `discovery_ids()` becomes `["claude","codex","opencode","antigravity","grok"]` in the owner's order (Claude, Codex, OpenCode, Antigravity, Grok Build).
- Before removing `cursor`, list every bot and conversation on it (`db.agent_list`, `db.session_list`, the `used_providers` helper at `provider_gate.rs:115-129` already does the join) and show the owner the names. A bot on the legacy binary either moves to Grok Build or to another provider, by the owner's choice.
- Remove `PI_PROVIDER`, `PI_DISPLAY_NAME`, `PI_PROBE_TOKEN`, `PI_INSTALL_HINT`, `PI_SIGN_IN_COMMAND` and every caller (adapter crate, `pi.rs`, `PiPage.tsx`, `providerBrand` entry, `agent_install` row, `providers.rs` tests).

Tests that must change with it, deliberately: `the_first_three_providers_are_the_only_ones_that_are_always_on` (optional list), `only_opencode_and_the_table_rows_speak_acp` (`discovery_ids`), `pi_is_a_provider_without_an_acp_row` (delete), `antigravity_is_an_optional_acp_provider…` (keep).

### 6.2 Status reads (one new branch, one deletion)

`crates/retinue-runtime/src/lib.rs`:

- The ACP probe already serves `cursor` and `antigravity` (`:668-670, 721-788`); nothing new.
- `account.rs` gains nothing: an ACP provider has no account *label*, only a state. Do not add a "who is signed in" read for them; there is none.

### 6.3 Sign-in flow (new, `account.signIn.*`)

New RPCs on the existing `account.*` family (already class `never`):

| Method | Input | Answer |
|---|---|---|
| `account.signIn.start` | `{ provider, accountId? }` | `{ flowId, phase: "starting" \| "waiting", url?, codeLabel?, expiresAt }` |
| `account.signIn.submit` | `{ flowId, code }` | `{ phase: "verifying" }` |
| `account.signIn.cancel` | `{ flowId }` | `{ phase: "cancelled" }` |
| `account.signIn.status` | `{ flowId }` | the same shape, for reconnection |

Rules the implementation must keep, all testable:

- One flow per provider at a time; a second start answers the first flow's state (T3's `providerAuthFlow.ts:253-262` does this).
- The child is spawned through `retinue_process::prepare_command`, its process tree owned, killed on cancel and on timeout (300 s), exactly like the ACP probe.
- Only a line matching `^https://accounts\.google\.com/` (AGY) or the URL line the Grok CLI prints is surfaced, and only as `url`; the URL is validated (scheme, host, one `state`) before it is shown. No other output is read, stored or logged.
- The code the owner types is written to the child's stdin, never into a log or an error message.
- On exit 0, run the status probe; report `succeeded` only when the probe agrees.
- Events: `account.signIn.changed { provider, flowId, phase }` — **`drop`** for every device, like `runtime.changed`.

**One deliberate non-change:** `account.signIn` keeps returning the command text. It is the fallback for a headless host and for a terminal that cannot open, and old clients keep working.

### 6.4 Update-all (new run object)

| Method | Input | Answer |
|---|---|---|
| `runtime.update.plan` | `{}` | `{ rows: [{ provider, displayName, installed, latest, mode, runsTurn, skipped?, reason? }], checkedAt }` |
| `runtime.update.all` | `{ providers?: string[] }` | `{ runId, rows: [...] }` |
| `runtime.update.run` | `{ runId }` | `{ phase, rows: [{ provider, phase, message?, version? }] }` |
| `runtime.update.cancel` | `{ runId }` | stops queued rows, leaves a running installer |

- It **wraps** `agent_install`'s existing `plan`/`install`/`status`; it does not duplicate them. One job per provider, at most two at once, adopt rows skipped while `runs_turn`.
- Settings keys: nothing new required. Reuse `agents.<provider>.autoUpdate`; add one read-only key for the footer's dismissal, `agents.updateNotice.dismissed = { providerVersionPairs: [...], at }`, so a dismissed notice returns when a **new** version appears.
- Events: `runtime.update.changed { runId, phase }` — **`drop`**; no provider names or versions in a remote event.
- `tiers.json`: every new method its own `never` row with a reason (the parity test requires it), `account.signIn.*` beside `account.*` at `:257`, `runtime.update.*` beside `runtime.install.*` at `:271-306`.

### 6.5 Threat model

A new section **27. In-app coding-agent sign-in (3 December 2026)** in `docs/remote/THREAT_MODEL.md`:

| # | Abuse | Mitigation |
|---|---|---|
| S1 | A bot starts a sign-in, or steers the person to a look-alike page | `account.signIn.*` is `never` at every tier and has no MCP tool; the panel is opened by the owner; the URL is validated against the vendor's host before it is shown |
| S2 | The code field becomes an injection path | the code is written to one child's stdin, matched to the pending flow and the pending `state`, never shell-interpolated, never logged |
| S3 | A credential reaches a log, event, backup or diagnostics bundle | Retinue never reads one; the only bytes it keeps are the flow id, provider, phase; output is not stored |
| S4 | An unencrypted credential file (AGY multi-account) is readable by another local user | only if decision 2 chooses file storage: profile under the data folder, `0700`/`0600`-equivalent ACL, and the choice said in the product |
| S5 | A remote device signs a machine in or out | `account.signIn.*`, `runtime.update.*` `never`; `account.signIn.changed` and `runtime.update.changed` `drop`; no `machine.*` pass-through |

---

## 7. Frontend plan, in independent lanes

Every lane below can land alone; the only shared contract is the RPC shape in §6.3 and §6.4.

### Lane A — Provider list, five rows (small)

- `ProvidersPage.tsx`: five rows in the owner's order; "Grok Build" as the display name for `cursor`; the "Optional" group now holds Antigravity and Grok Build only.
- `providerBrand.tsx`: add a `grok` mark if the vendor publishes one, or keep the `cursor` mark and rename it; **remove** the `pi` and `qwen` entries and their files from `assets/providers/`.
- Copy: one sentence per row naming what the CLI is called now (Grok Build installs `grok`).
- Tests: `ProvidersPage.mounted.test.tsx`, `providerBrand.mounted.test.tsx`.
- Demo: `?preset=providers` already exists; add "Grok Build" and "Antigravity" rows to the fixture.

### Lane B — Sign-in panel (medium, depends on §6.3)

- One component, `ProviderSignIn.tsx`, with the states from `openbot-login.md` §3.1: `starting`, `waiting` (link), `waiting` (link + code field), `verifying`, `succeeded`, `failed`, `cancelled`.
- Used from two places: the Providers row ("Sign in") and the Accounts page (replacing the copy box for AGY/Grok; the copy box stays behind "Copy the command").
- If decision 1 is Option A (terminal for Claude, Codex and OpenCode), three fixed tables in `apps/desktop/src-tauri/src/lib.rs` gain the two new providers: `runtime_terminal_name` (`:2248-2256`), `provider_login_script` (`:2258-2267`) and `account_login_script` (`:2269-2282`). The command text stays ours, as the existing rule says.
- Copy, in the product's voice: *"Sign in to Antigravity"*, *"Google will ask you to approve Retinue in your browser. Then paste the code it shows."*, *"Checking…"*, *"Signed in to Antigravity."*, *"Sign-in expired. Start again."*
- Never a spinner without a sentence; the link stays visible after it opens.
- Tests: the seven states, a failed validation of the URL, and that the code never appears in an error message.
- Demo: `?preset=signin-agy-waiting`, `-code`, `-success`, `-expired`.

### Lane C — Footer update control and "Update all" (medium, depends on §6.4)

- `ConversationsPanel` footer: one button above `SidebarUsage`/Settings, shown only when `runtime.update.plan` has rows with a newer version. Rectangular per the design language, not T3's circle.
- Tooltip: `Codex 0.171.0 → 0.172.1`, one line per provider; adopt rows add "waits for its current turn".
- Confirm dialog: rows, skipped collapsible, running-turn sentence, Cancel / Update all.
- Capsule while running: *"Updating Codex"*, *"2 of 3"*, *"Checking…"*, *"Done"*; Retry (failed only) and Dismiss (settled only); one closing toast.
- Tests: the button's absence when nothing is new, the dialog's skipped list, a failed row and its retry, and that dismiss does not reappear for the same versions.
- Demo: `?preset=updates-available`, `-updating`, `-failed`.

### Lane D — Remove Pi (small, mechanical, no dependency)

- Delete `crates/retinue-adapter-pi`, `crates/retinue-daemon/src/pi.rs`, the Pi page and its route, the `PI_*` constants and their tests, Pi's `agent_install` row, the Pi brand asset, and Pi's mention in `AGENTS.md`? **No** — leave the 16 and 29 November amendments in `AGENTS.md` as history; add one sentence that Pi is no longer a supported provider and which amendment superseded it.
- Check every cross-reference with `grep -rn "pi_auth\|PI_PROVIDER\|PiPage\|retinue-adapter-pi"`; the build gates catch the rest.
- This lane is the one to do first: it shrinks the surface every other lane reasons about.

### Lane E — Docs and the skill (small, last)

- `docs/reference/invariants.md`: one row per new invariant (never read a credential for sign-in; a sign-in flow is one child, one URL line, one code).
- `.claude/skills/retinue-development/references/codebase-map.md`: the new RPCs and the panel.
- `docs/library/content/reference/runtimes-and-adapters.md`: five providers, not eight.
- `docs/operations/`: the Antigravity and Grok Build minimum versions to support (T3's 1.5.1+/1.5.22+ is the starting point).

### Gates, per lane

`npm run typecheck`, `npm run test`, `cargo test -p retinue-runtime -p retinue-daemon`, `npm run check:architecture`, `npm run check:format`, `npm run docs:build` where docs change, and the demo-coverage test, which fails when a live state has no fixture.

---

## 8. Open items, in the order they would bite

1. **`grok login` → `grok agent stdio` credential sharing on Windows.** One test decides whether Grok Build ships at all inside the rules, and whether `--device-auth` is the right default. **Owner's machine, five minutes.**
2. **Whether `grok` runs natively on Windows** (its requirements page says PowerShell or WSL; the product page lists Windows). Decides the command, the install row and the `install_hint`.
3. **Whether `CLAUDE_CONFIG_DIR` moves Claude's credential** (open since 11 November; decides whether named Claude accounts really separate sign-ins).
4. **Whether OpenCode honours XDG on Windows** (same, for OpenCode).
5. **Whether `agy acp --login` prints its link on a line that is only the link** (decides how strict the parser can be; T3's `startsWith("https://accounts.google.com/")` is the evidence it is well-marked).
6. **Whether `agy usage` exists and prints a parseable report** (would give Antigravity a usage bar; the earlier report said no, T3 says yes).
7. **The minimum `agy` build that accepts `--gemini-dir`** (only matters if decision 2 is B).
8. **How to sign out of Antigravity without a terminal** — `/logout` is documented as an interactive command and there is no `agy logout` in the docs read today. If none exists, the Accounts page's "Sign out" for Antigravity has to be a session command or the delete-the-account route, and the copy must say which.
