# How T3 Code runs each of the five providers Retinue keeps

Research for the owner and the Director, 3 December 2026. Research only: no product code changed, no commits.

**Sources read this round.** Both cloned shallow outside the repository (`%TEMP%\opencode\providers-2026-12`, deleted at the end of the run), and both read at the commit named:

| Repository | Commit | Date of that commit |
|---|---|---|
| `github.com/pingdotgg/t3code` | `97d385152c80d4d8b9741d8b5bc28b53218fc0b1` | 2026-12-03 ("fix(web): a DOCX contents link clicked during layout jumps once its page is laid out (#48139)") |
| `github.com/CopilotKit/OpenBot` | `44df75fd927c268d8ce194b97828e62d20efd26b` | 2026-12-03 ("Desktop: sign in with Cloudflare to use AI Gateway models on your credits (#1932)") |

**Publisher pages fetched today, for the Grok Build question** (section 1): `https://x.ai/cli`, `https://docs.grok.com/build/cli/reference`, `https://cursor.com/build/cli/reference`, `https://cursor.com/docs/cli/reference/authentication`.

**Claim markers.** **[code]** read in the tree at that commit, with `path:line`. **[docs]** the project's own published page in the same tree (`docs/user/*.md`). **[measured]** a request or command I ran today. **[inference]** my reasoning from the above, not stated by either project. **[unchecked]** not verified.

**Why this page exists.** The owner's decision: support Claude Code, Codex, OpenCode, Antigravity (`agy`) and "Grok Build aka cursor" fully, and remove everything else, Pi included. This page answers, for each of the five, how the closest comparable product does it, so the Retinue work copies a design that someone is actually shipping.

---

## 1. First, what "Grok Build aka cursor" is

**It is literally true: Cursor was renamed Grok Build.** xAI's product site says so on its front page — "Cursor is now Grok Build", with a news link — and the changelog entry for 30 November 2026 reads: "**Grok Build 2.0 unifies the Grok Build terminal interface with Cursor's upgraded agent harness**, bringing third-party models, JavaScript workflows, agent messaging, and Remote Control into one CLI." **[docs]** `https://x.ai/cli` (fetched 3 December 2026); `https://cursor.com/build/cli/reference` is headed "Terminal UI: the Grok Build TUI runs Grok Build in your terminal as the `grok` command".

So the product formerly called Cursor is Grok Build, its desktop/cloud surface is Cursor's, and its command line is now **`grok`** — with Cursor's `agent` command kept working as a compatibility name. T3 Code keeps `cursor` as the provider id and reaches it through Cursor's SDK, which is the old harness; the *new* unified CLI is `grok`, and it speaks ACP (`grok agent stdio`) **[docs]** `https://docs.grok.com/build/cli/reference`.

T3 Code also treats the two historical names as **one provider**, and its documentation says so in its own words.

- **The page is titled "Grok Build" and describes the Cursor SDK.** "Run Grok Build locally in T3 Code through the bundled Cursor SDK." Prerequisites: "A **paid Grok Build plan** via browser sign-in or `CURSOR_API_KEY`." **[docs]** `docs/user/providers-grok.md:1-8`
- **The provider id stays `cursor`.** "If you configure T3 Code with provider IDs, Grok Build still uses `cursor`. The SDK still uses `CURSOR_API_KEY` and the CLI still accepts `agent` commands." **[docs]** `docs/user/providers-grok.md:15`
- **The old xAI Grok CLI integration was retired.** "Threads from the retired Grok Build ACP integration remain readable… Set up Grok Build sign-in if you previously used the Grok CLI or `XAI_API_KEY` with the ACP integration." **[docs]** `docs/user/providers-grok.md:17`
- **The code behind it is `@cursor/sdk`.** `apps/server/package.json` pins `"@cursor/sdk": "1.5.3"`; the driver lives in `packages/provider-cursor/src/server/` and the error copy says "Grok Build signed you in but could not create an API key… add CURSOR_API_KEY in provider settings" **[code]** `packages/provider-cursor/src/server/auth.ts:27-37`.
- **The MCP paths are Cursor's.** The SDK "loads MCP servers and plugins from `~/.cursor/mcp.json`, `~/.cursor/plugins`, and (in **Full access** only) the project's `.cursor/mcp.json`." **[docs]** `docs/user/providers-grok.md:29`
- **Two binaries both call themselves `agent`.** "The Grok CLI also installs a command named `agent`, which has no `mcp login`. If both are installed, run `which -a agent` and call the Cursor Agent CLI by its full path… the installer puts it in `~/.local/bin`." **[docs]** `docs/user/providers-grok.md:37`

**What that settles, and what it does not.**

- Settled: **Cursor is Grok Build** (xAI renamed it), the unified CLI is **`grok`**, it runs ACP with `grok agent stdio`, and it has `grok login`, `grok logout`, `grok models`, `grok version`, `grok update --check` **[docs]** `https://docs.grok.com/build/cli/reference`. The `agent` command and `CURSOR_API_KEY` remain as compatibility names, and T3 keeps the id `cursor`.
- Not settled: whether the legacy `agent` binary and the new `grok` binary share one credential store, and whether the old `agent acp` row still works after the 2.0 unification. The docs describe `grok agent stdio`, not `agent acp`. **[unchecked]**
- Consequence for Retinue, and it is a pleasant surprise: **Retinue's existing `grok` row is already the new product.** `crates/retinue-runtime/src/providers.rs:55-63` has `command: "grok"`, `args: &["agent", "stdio"]`, `sign_in_command: "grok login"` — which is exactly what the 2.0 reference documents. The row to drop is the **`cursor`** row (`command: "agent"`, `args: ["acp"]`), which follows the legacy binary. So: one row, id `grok`, display name "Grok Build", almost no code change.

---

## 2. The five in one table

| | Provider id in T3 | How T3 runs it | Installed / version | Sign-in status | Sign-in started by T3? | Credential and where it lives | Models |
|---|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | Anthropic's **Claude Agent SDK** (`@anthropic-ai/claude-agent-sdk`), pointed at the owner's `claude` binary | `claude --version`, parsed | From the SDK's first initialisation (`tokenSource`), not a status command | **No.** The UI says run `claude auth login`. Only MCP OAuth and "Finish sign-in" are in-app | The CLI's own (Keychain / `~/.claude/.credentials.json`); T3 never reads it | `model-manifest.json` plus the SDK's catalogue; instance `CLAUDE_CONFIG_DIR` |
| **Codex** | `codex` | Codex **app-server** over stdio (generated JSON-RPC types) | `initialize` result's version, fallback `codex --version` | `account/read` | **Yes, optionally**: "Connect with ChatGPT" brokers tokens; or `codex login` outside | With "Connect with ChatGPT", **T3 holds the token** and hands it to Codex over a private pipe; otherwise `$CODEX_HOME/auth.json` | `model/list` plus a manifest |
| **OpenCode** | `opencode` | OpenCode's **local server** over HTTP (spawned, or an external URL), `@opencode-ai/sdk` | `opencode --version` (`opencode v2.0.18`) | from the server's own auth endpoints | **No.** `opencode auth login` outside | OpenCode's `auth.json` under its data dir | the server's catalogue |
| **Antigravity** | `antigravity` | **ACP**: `agy acp --gemini-dir … --app-data-dir antigravity-acp` | managed runtime's recorded version, or `agy --version` | ACP `session/new` succeeds (`-32000` = signed out) | **Yes**: browser OAuth through ACP `authenticate`, or `agy acp --login` (link + code) | CLI's own, in **T3's per-instance profile dir** (file storage forced), never parsed by T3 | ACP session `configOptions` (`model`, thinking levels) |
| **Grok Build (Cursor)** | `cursor` | Bundled **`@cursor/sdk`** in a Node worker; no CLI needed *(this is the pre-2.0 harness; the new CLI is `grok`, §7)* | the SDK package's own version | the SDK credential store (`load()`) | **Yes**: `sdk.login()` in the browser, which mints an SDK API key | SDK credential store + optional `CURSOR_API_KEY`; **T3's server holds the SDK API key** | `CursorSdkCatalog` |

Each row is expanded below, with the file that proves it.

---

## 3. Claude Code

**Protocol: the Claude Agent SDK, not a hand-written stream-json client.** `apps/server/package.json` depends on `@anthropic-ai/claude-agent-sdk ^0.3.321`, and the provider passes `pathToClaudeCodeExecutable: input.executablePath` into the SDK **[code]** `apps/server/src/provider/ClaudeProvider.ts:275`. So T3 never speaks to `claude` directly: the SDK does, and the SDK is what Claude Code's own `--print --output-format stream-json` mode is wrapped by.

**Installed and version.** `claude --version` is spawned directly and parsed; a non-zero exit is a warning, not a hard failure, and the provider still reports with `version: parsedVersion` where it can **[code]** `ClaudeProvider.ts:704-770`.

**Sign-in status without touching a credential.** The provider derives it from the SDK's initialisation result: `tokenSource: "none"` is the only thing that proves *signed out*; anything else, or an API key field, proves signed in. Only when it is `unauthenticated` does the row say "Claude Code is not authenticated. Run `claude auth login` and try again." **[code]** `ClaudeProvider.ts:210-224, 835-856`. Nothing reads `~/.claude/.credentials.json`.

**Sign-in itself is out of app.** `docs/user/install.md:86` says "Install Claude Code and run `claude auth login`." The only in-app sign-in on the Claude page is **MCP OAuth** for an MCP server: "click **Sign in** on the thread notice, approve in your browser, and paste the final redirect URL into T3 Code (**Finish sign-in**)" **[docs]** `providers-claude.md:39`. That is T3's generic provider-auth controller (`packages/provider-core/src/server/providerAuthFlow.ts`), not the Claude plan sign-in.

**Accounts.** One instance = one `CLAUDE_CONFIG_DIR`; the doc's own example is `CLAUDE_CONFIG_DIR=~/.claude_personal claude auth login` **[docs]** `providers-claude.md:7-14`. Note the comment in code: "Changing HOME hides macOS Keychain credentials; use CLAUDE_CONFIG_DIR to keep login access" **[code]** `Drivers/ClaudeHome.ts:44-46`.

**Models.** A pinned `model-manifest.json` (29 KB) plus a catalogue service and a route table for router setups (`ClaudeCodeModelRoutes.ts`), with "Add custom model" for OpenRouter-style presets **[code]** `apps/server/src/provider/model-manifest.json`, `ClaudeModelCatalog.ts`, `ClaudeCodeModelRoutes.ts`; **[docs]** `providers-claude.md:55`.

**What this means for Retinue.** T3's Claude story is the same as Retinue's already is for status (`claude auth status` is even more explicit than T3's init probe), and T3 deliberately does **not** sign in for Claude. Our terminal-window plan is strictly more than T3 offers, and it stays inside the rules.

---

## 4. Codex

**Protocol: the app-server.** `packages/effect-codex-app-server/src/_generated/` is a generated typed client for Codex's JSON-RPC, including `account/read`, `model/list`, `account/login/start`, `account/login/cancel`, `account/login/completed` and `account/chatgptAuthTokens/refresh` **[code]** `_generated/meta.gen.ts:85-125, 306-470`. The protocol name in Retinue's own tree is the same one (`codex app-server --listen stdio://`, `crates/retinue-runtime/src/account.rs:215`), so the two products already speak the same protocol at this layer.

**Installed and version.** The version comes from the app-server's `initialize` result (`packageJson.version`), with `codex --version` as a fallback that is logged and tolerated **[code]** `CodexProvider.ts:623, 842-867`.

**Sign-in status.** `account/read` **[code]** `CodexProvider.ts:763, 998`. Its answer carries the account kind (`chatgpt`, `apiKey`, `amazonBedrock`) and, for ChatGPT, email and plan. Retinue already parses this (`from_codex_account_read`, `crates/retinue-runtime/src/account.rs:83-99`).

**Two ways to sign in, and only one of them fits Retinue.**

1. **Use an existing login.** `codex login` on the machine, then add the instance with **Configure manually** **[docs]** `providers-codex.md:14-16`. The CLI writes `$CODEX_HOME/auth.json`; T3 watches that file only to know it changed ("`codex login` and `codex logout` rewrite auth.json outside T3"), not to read it **[code]** `Drivers/CodexDriver.ts:420-423`.
2. **"Connect with ChatGPT", where T3 becomes the credential broker.** T3 runs OpenAI's Sign in with ChatGPT plan flow, keeps the tokens, and serves access tokens to Codex through a **private pipe or Unix socket** it creates (`\\.\pipe\t3-token-<uuid>` on Windows, `0700` directory elsewhere) **[code]** `CodexManagedTokenBroker.ts:45-208`. That is a deliberate design and a good one *for a product that is willing to hold the token*. Retinue's `AGENTS.md` forbids exactly this.

**Accounts.** One instance = one `CODEX_HOME`; a second account either uses a separate home or a **shadow home** that shares the home path so a thread can switch accounts mid-conversation **[docs]** `providers-codex.md:20-40`.

**Models.** `model/list` from the app-server, merged with `model-manifest.json` **[code]** `CodexProvider.ts:530`; `codexModelCatalog.ts`.

**What this means for Retinue.** Path 1 is Retinue's pattern and already works. Path 2 is the single clearest example of the thing our rules exist to prevent; it is worth naming in the safety map so nobody proposes it later as "what T3 does".

---

## 5. OpenCode

**Protocol: OpenCode's own HTTP server.** T3 either spawns a local OpenCode server or talks to an external one (`Server URL`, `Server password`, `OPENCODE_SERVER_PASSWORD`), using `@opencode-ai/sdk ^1.3.15` **[code]** `apps/server/package.json`; `packages/provider-opencode/src/settings.ts:29-59`; **[docs]** `providers-opencode.md:12-17`.

**Version, and the 1.x / 2.x split.** T3 "detects your installed version automatically", and treats 1.x as limited support **[docs]** `providers-opencode.md:3-9`. The version string is `opencode v2.0.18`-shaped **[code]** `packages/provider-opencode/src/server/driver.test.ts:75`. A local service is upgraded and restarted, which interrupts active turns; an external server is left alone **[docs]** `providers-opencode.md:16`.

**Sign-in.** Out of app: `opencode auth login` **[docs]** `install.md:89`. Status comes from the running server, not from a credential file read by T3.

**Models.** The server's catalogue, plus project-level models in `opencode.json` **[docs]** `providers-opencode.md:22`.

**What this means for Retinue.** Retinue already drives OpenCode over ACP and reads status from `opencode auth list --format json`; T3's choice of the HTTP server instead is a protocol difference, not a capability one. Nothing here argues for changing Retinue's OpenCode path.

---

## 6. Antigravity (`agy`)

This is the provider the owner asked about most, and T3's implementation is the most directly reusable evidence in the whole tree.

**Protocol: ACP, spawned as `agy acp`** with two flags Retinue does not pass today:

```
agy acp --gemini-dir <profile>/gemini --app-data-dir antigravity-acp
```

**[code]** `antigravityAuthSupport.ts:575-599` (`buildAntigravityAcpSpawnInput`).

**Installed and version.** Two modes: a **managed runtime** T3 downloads and pins itself, or **Binary path** pointing at the owner's `agy`. The managed download uses Google's updater manifest (`https://antigravity-cli-auto-updater-…/manifests`), checks a **sha512**, picks per-platform assets, and requires Antigravity **1.5.1+** (1.5.22+ recommended) **[code]** `antigravityCliRelease.ts:1-58`; **[docs]** `providers-antigravity.md:8, 13`.

**Sign-in status.** No `agy auth status` exists. T3 asks the protocol: the ACP handshake plus `session/new`; a refused session is signed out. This is the same decision Retinue recorded on 21 November (`crates/retinue-runtime/src/providers.rs:68-78`), independently arrived at.

**Sign-in, two paths, both in-app.**

1. **ACP `authenticate`** with a loopback redirect (the "browser" interaction): the CLI prints a URL, T3 shows it, the browser comes back to a listener, and T3 marks `verifying` then `succeeded` **[code]** `AntigravityAuth.ts:338-379`; `antigravityAuthSupport.ts:605-643` validates that URL strictly (Google origin, one `state`, `response_type=code`, loopback redirect on a port ≥ 1024).
2. **`agy acp --login`** — the CLI's *own* login command, spawned as a child, printing a Google link and reading the code the Antigravity page shows. T3 shows the link, the person pastes the code, T3 writes it to the child's stdin and waits for exit 0 **[code]** `Drivers/AntigravityDriver.ts:564-636`. The comment says why it exists: "The agy CLI ignores T3's browser helper during ACP `authenticate`, so Google sign-in runs its remote-friendly `--login`, which stores the sign-in where the ACP process reads it." **[code]** `AntigravityDriver.ts:564-565`

**Where the credential lives — and the trick worth knowing.** T3 gives every Antigravity instance its own profile under its state directory (`providers/antigravity/<sha256(instanceId)>`), then forces the CLI to keep the sign-in **in files in that profile** rather than in the OS keyring:

- `AGY_ACP_FORCE_FILE_STORAGE=1` and `GEMINI_HOME=<profile>/gemini`
- a synthetic `SSH_CONNECTION` when the method is `oauth-personal`, because "The 1.5 CLI ignores AGY_ACP_FORCE_FILE_STORAGE and keeps Google sign-ins in one OS keyring entry for every profile, unless it believes it runs over SSH"
- `AGY_CLI_DISABLE_AUTO_UPDATE=true`, a per-profile `BROWSER`, and `ELECTRON_RUN_AS_NODE=1`

**[code]** `antigravityAuthSupport.ts:201-239`, with the profile resolution at `:184-195`.

So the earlier report's open question — "supporting several Antigravity accounts on one machine is unproven" — has an answer in shipped code: **it is possible, via `--gemini-dir` + forced file storage**, and T3 ships it. The trade is that the credential becomes a file in a folder the app owns (written by the CLI, never read by T3), rather than a keyring entry. That is *within* Retinue's rule ("the CLI writes its own credential into a folder Retinue owns, and only the CLI ever opens it"), and it is the only route to named Antigravity accounts.

**Models and usage.** Models and thinking levels come from ACP `configOptions` on the session; T3 even iterates the model list to collect per-model thinking levels because the server reports only the selected one **[code]** `AntigravityDriver.ts:658-667`. **Usage** is read with `agy usage` when the sign-in is Google and the CLI is 1.5.22+ **[docs]** `providers-antigravity.md:56`. That contradicts the earlier Retinue note that "a usage bar for Antigravity is not available today" **[docs]** and is worth a check on the owner's machine before we repeat the old claim.

---

## 7. Grok Build (Cursor), in code, and the new `grok` CLI

**Protocol, as T3 ships it: `@cursor/sdk` inside a Node worker.** There is no CLI child in the agent loop; `CursorAgentSdkWorker.ts` and `CursorAgentSdkProcessRunner.ts` run the SDK, and `CursorSdkCatalog.ts` reads models **[code]** `packages/provider-cursor/src/server/`. The doc requires **Node.js 22.13+** on the environment's machine **[docs]** `providers-grok.md:7`.

**Sign-in.** `sdk.login()` in the browser, which returns an SDK credential; or a configured `CURSOR_API_KEY`, which "overrides browser sign-in" **[docs]** `providers-grok.md:9-11`; **[code]** `packages/provider-cursor/src/server/auth.ts:55-107` (`store.load()`, `apiKeyExpiresAtMs`). If the login succeeds but no API key can be minted (a team restriction), the message tells the person to add `CURSOR_API_KEY` instead **[code]** `auth.ts:27-36`.

**Where the credential lives.** T3's own `SdkCredentialStore` — the server holds an SDK API key, with an expiry, and refreshes by signing in again. "Each Grok Build instance keeps its own login separate from the desktop app and CLI." **[docs]** `providers-grok.md:11`

**Sign-out.** `store.clear()` on T3's own store, and with `CURSOR_API_KEY` it refuses: "Remove CURSOR_API_KEY from this provider's environment to disconnect it." **[code]** `packages/provider-cursor/src/server/auth.ts:420-456`. The real revocation is on Cursor's dashboard, because the credential is an API key T3 holds **[docs]** `providers-grok.md:11`.

**The new CLI is a different, and better, story for us.** Grok Build 2.0 ships `grok`, and the reference page lists everything a CLI-owning integration needs **[docs]** `https://docs.grok.com/build/cli/reference`:

| Command | What it does |
|---|---|
| `grok agent stdio` | "Run as an ACP agent over stdin/stdout" — the same protocol Retinue's ACP adapter speaks |
| `grok login` / `grok login --device-auth` | browser sign-in, or a device code for SSH and headless hosts |
| `grok logout` | "Sign out and clear cached credentials" |
| `grok models` | list models |
| `grok version` | print version |
| `grok update --check` | check for a newer version (also `--version <V>`, `--alpha`, `--stable`) |
| `grok update --legacy-stable` | go back to the legacy Grok CLI |

Its sign-in is the CLI's own: first launch opens the browser and "keeps you signed in after that", the credential is `auth.json` under `~/.grok`, and the host it talks to is `auth.x.ai` **[docs]** `https://docs.grok.com/build/cli/tui` (install page), `https://cursor.com/docs/cli/reference/authentication` ("nothing is written to `auth.json`" when a team pin rejects a login).

**For Retinue this is the answer to the hard row.** T3's shipped design holds an SDK API key, which our rules forbid; the new CLI's design does not. So Retinue should take the **CLI route**: `grok agent stdio` over ACP, `grok login` for sign-in, `grok logout` for sign-out, an ACP `session/new` probe for status, and `auth.json` in `~/.grok` that we never read. There is no `grok login status`; the ACP probe is the status, exactly as for Antigravity. One caveat precedes it: whether the credential `grok login` writes is the one `grok agent stdio` reads, on Windows, after the 2.0 unification. **[unchecked]**

---

## 8. Provider ids Retinue should keep

| Keep | Id | Display name | Command | ACP args | Why |
|---|---|---|---|---|---|
| yes | `claude` | Claude Code | `claude` | — | main, always on |
| yes | `codex` | Codex | `codex` | — | main, always on |
| yes | `opencode` | OpenCode | `opencode` | `acp` | main, always on |
| yes | `antigravity` | Antigravity | `agy` | `acp` | owner asked; T3 ships it in-app; ACP already proven on Windows in this tree |
| yes | `grok` | **Grok Build** | `grok` | `agent stdio` | Cursor was renamed Grok Build; the unified CLI is `grok`; **this row already exists in the right shape** (`providers.rs:55-63`) |
| **drop** | `cursor` | — | `agent` | `acp` | the **legacy** Cursor binary. Grok Build 2.0 replaced it; keeping it would run the pre-2.0 CLI under a second name |
| **drop** | `pi` | — | `pi` | — | owner's instruction ("remove any additional including Pi"); it has its own adapter crate, so removal is a real change |
| **drop** | `qwen` | — | `qwen` | `--acp` | an extra the owner did not name |

**On the id, settled by the code rather than by taste.** T3 keeps `cursor` because its provider *is* the Cursor SDK. Retinue's `grok` row is already `grok agent stdio` — the 2.0 CLI — so keeping **`grok`** costs nothing, matches the executable and the owner's phrase, and leaves only the legacy `cursor` row to retire. Any bot or conversation currently on `cursor` should be reported to the owner by name before that row is removed, because the binary it points at is the one being retired.

That is **five** ids, of which three stay always-on and two are optional-but-offered. The count matters for the rest of the plan: every removal is one less provider that needs a sign-in story, a version check and an install source.

---

## 9. What is not settled

1. **Whether `grok login`'s credential is the one `grok agent stdio` uses on Windows**, after the 2.0 unification, and whether the legacy `agent acp` row still works. This is the one test that decides Grok Build's shape in Retinue: sign in with the CLI, then ACP `initialize` + `session/new`. **[unchecked]**
2. **Whether `grok` runs on Windows natively.** Its requirements page lists macOS and Linux and says "On Windows, use PowerShell or WSL", while the product page says Grok Build is available on Windows. The installer has a PowerShell variant. Whether the ACP server works under native Windows is unproven. **[unchecked]**
3. **Whether `grok login` needs a browser it can open, or prints a URL it cannot** on a machine with no default browser. The `--device-auth` flag exists for that case and is what a headless sign-in should use. **[docs]**
4. **Whether `agy usage` prints anything parseable** on the installed build. T3 depends on it for Antigravity limits; the earlier report concluded the opposite from Google's docs alone. **[unchecked]**
5. **What T3's `provider-auth` "browser" interaction does on a headless host** (whether it opens a browser or only prints the URL). Only the desktop and remote-paste paths are documented. **[unchecked]**
6. **The exact minimum Antigravity build that accepts `--gemini-dir`.** T3 requires 1.5.1+ for the provider but forces file storage for the 1.5 line specifically. Whether an older `agy` silently ignores `--gemini-dir` is not stated. **[unchecked]**
