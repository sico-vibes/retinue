# How OpenBot signs in, and how that flow would work for AGY

Research for the owner, 3 December 2026. Research only. Read at `CopilotKit/OpenBot` commit `44df75fd927c268d8ce194b97828e62d20efd26b` (2026-12-03), cloned shallow outside the repository and deleted at the end of the run.

Markers: **[code]** `path:line` at that commit. **[docs]** the repository's own text. **[inference]** my reasoning. **[unchecked]** not verified.

**One sentence to hold on to.** OpenBot's screens are the best part for us; its credential model is the part we must not take. Every flow below ends with **OpenBot holding a token**. Retinue's flows end with **the CLI holding a token and Retinue asking it a question**. The screens transfer; the storage does not.

---

## 1. The screen, as the person meets it

`desktop/src/ProviderPicker.tsx` is the whole surface. It is a setup page (not a settings dialog) headed **"Connect your AI"**, or **"Refresh your AI connection"** when it is revisited, with the sentence "Choose the AI your Bots use. Sign in with a plan you already have, or use an API key." **[code]** `ProviderPicker.tsx:763-772`.

The rows are data, in Rust: `desktop/src-tauri/src/provider.rs:36-178`. Each row carries `logins: Vec<Login>`, where `Login` is `Plan`, `ApiKey`, `Endpoint` or `Oauth` **[code]** `provider.rs:22-30`. The current list, with what changed since the November report:

| Row | Name | Ways in, in order | Change since 11 November |
|---|---|---|---|
| `openai` | OpenAI | `plan`, `api-key` | unchanged |
| `anthropic` | Anthropic | `plan`, `api-key` | unchanged; still carries the separate Agent SDK credit-pool caution |
| `google` | Google Gemini | `endpoint` **only** | **OAuth removed**: "Gemini takes an API key only. Its sign-in ran every person's calls on one shared Google Cloud project's quota… What a Google sign-in left on this computer is refused" **[code]** `provider_oauth.rs:23-29` |
| `xai` | xAI | `endpoint`, `oauth` | unchanged; the OAuth is a **device code** |
| `cloudflare` | Cloudflare | `oauth` | **new**: AI Gateway, billed to the account's own credits |
| `trustedrouter` | TrustedRouter | `endpoint` | new |
| `privatemode` | Privatemode | `endpoint` | new |
| `openai-compatible` | Any OpenAI-compatible endpoint | `endpoint` | unchanged, deliberately last |

**There is no Antigravity row.** Nothing in the tree mentions `agy` outside a comment about a harness needing a Gemini key (`desktop/src-tauri/src/harness.rs:52`). So "the way OpenBot lets me log in with the provider" is the **pattern**, not an AGY feature that exists there. **[code]**

**The steps on the screen, for any row:**

1. The person picks a row; if the row has more than one way in, a segmented control appears: **"Sign in with my plan" / "Sign in" / "Use an API key"** **[code]** `ProviderPicker.tsx:796-820`.
2. They press **"Sign in with <name>"**. The button is disabled while a flow starts ("Preparing sign-in…") **[code]** `:854-867`.
3. The screen becomes: **"Waiting for you to approve sign-in in your browser."**, with **"Open sign-in page"** as a link that stays visible even after the system browser opens, "because on a machine with no registered browser the open does nothing and says nothing, and a wait with no link is then a dead end", and **"Cancel sign-in"** **[code]** `:832-852`, `:917-933`.
4. For the device-code flow only, it also prints **"Verification code: <code>"** **[code]** `:837-841`.
5. When the flow completes, it shows a tick and **"Signed in to <name>."**, holds it for one second (`CONFIRMED_FOR_MS = 1000`) and moves on by itself, so that a Continue click only ever confirms what just happened **[code]** `ProviderPicker.tsx:15, 606-610, 827-831`.
6. Afterwards the same row offers **"Sign in again with <name>"** **[code]** `:861, 890-899`.

---

## 2. Each flow, precisely: who holds the token, where, and how it renews

### 2.1 Anthropic — a plan ("Sign in with my plan")

- **Mechanism.** OpenBot **runs Claude's OAuth itself**, with Claude Code's own public client id (`9d1c250a-e61b-44d9-88ed-5944d1962f5e`), PKCE, a `state`, and a loopback listener on this computer. The header explains the move away from the CLI: "Desktop used to run `claude setup-token` in a container under a pty… A loopback redirect needs a listener the browser can reach, and only Desktop itself has one." **[code]** `claude_sign_in.rs:1-24, 32-45`
- **What the person sees.** The browser opens to `claude.com/cai/oauth/authorize`, they approve, and the page returns to OpenBot with a tick. Nothing is pasted on a current build; an older app page still gets a paste box and sends `code#state` back **[code]** `claude_sign_in.rs:20-23`.
- **Who holds the token.** The desktop process. The token is recognised by its prefix (`sk-ant-oat`, a one-year plan token) and refused if it is an API key, "Accepting an API key here would write the one credential the plan path exists to avoid" **[code]** `claude_sign_in.rs:49-51`.
- **Where it is stored.** The vault: `vault::remember(&root, "CLAUDE_CODE_OAUTH_TOKEN", &token)`, which on Windows is DPAPI-encrypted to the signed-in user, never on a command line **[code]** `main.rs:14082`; `vault.rs:1-23`. It is then written into the deployment's `.env` as `CLAUDE_CODE_OAUTH_TOKEN=…` for the engine container to read **[code]** `ai_connection.rs:51, 887`.
- **Refresh.** None: the token lasts a year, and renewal is signing in again.
- **Idle timeout for the person.** 600 s **[code]** `claude_sign_in.rs:60`.

### 2.2 OpenAI — a plan ("Connect with ChatGPT")

- **Mechanism.** OpenAI's documented Sign in with ChatGPT for locally hosted apps, run natively: a stable host id, a loopback listener (port 1455 when free), PKCE, and a first-sign-in registration (`client_id=dynamic_agent_client`, `agent_name_hint=OpenBot`) that issues an `oaiapp_` client id reused later **[code]** `chatgpt_sign_in.rs:1-28`.
- **What the person sees.** A consent page naming **OpenBot** as their agent, which they may rename; then the loopback page says **"OpenBot is signed in to ChatGPT"** and "You can close this tab and go back to OpenBot." **[code]** `chatgpt_sign_in.rs:57-58`.
- **Who holds the token.** The desktop holds the **whole credential record**: identity, issued client id, host id, access and refresh tokens, scopes, expiry. The ID token is checked against OpenAI's JWKS before anything is saved, and a missing `chatgpt.tokens.use.direct` scope saves nothing **[code]** `chatgpt_sign_in.rs:19-27`.
- **Where it is stored.** `.langchain/chatgpt-auth.json` under the deployment root, owner-only, "the file the plan's engine reads and renews" **[code]** `chatgpt_sign_in.rs:23-24`; `env.rs:38-39`.
- **Refresh.** The engine, not the desktop, renews from the stored refresh token.
- **Patience.** 900 s **[code]** `chatgpt_sign_in.rs:55`.

### 2.3 xAI — the device code ("Sign in")

- **Mechanism.** A **device authorisation**: OpenBot asks for a device code and shows the person a **user code** and a link **[code]** `provider_oauth.rs:86-92, 73-78` (the `Authorization { attempt_id, url, user_code }` shape the picker renders at `ProviderPicker.tsx:837-841`). It then polls the token endpoint at the interval the server gives.
- **Scope is Grok's own CLI scope**: `openid profile email offline_access grok-cli:access api:access` **[code]** `provider_oauth.rs:22`.
- **Who holds it, where.** The desktop; credentials (access, **refresh**, expiry, scope) go to `.openbot/model-oauth.json`, owner-only, written through a temp file and a rename **[code]** `provider_oauth.rs:20, 55-70, 46-52, 120-190`.
- **Refresh.** The local server refreshes before model calls and saves the rotated token; agents receive a **local proxy credential** instead of the provider's refresh token **[docs]** `desktop/PROVIDER_OAUTH.md:91-96`.

### 2.4 Cloudflare — PKCE to a fixed port (new this round)

- Same store and refresh model as xAI. The redirect cannot take any free port: "Cloudflare matches a redirect address exactly, port and all", so it tries `47823`, `47824`, `47825` and uses the first one free **[code]** `provider_oauth.rs:41-46`.

### 2.5 Google — the flow that was removed

This matters for AGY because it shows what OpenBot concluded about browser sign-ins that the vendor does not officially support for third-party apps: they ran Gemini's calls on one shared quota, most calls were refused, and the sign-in was retired in favour of an API key **[code]** `provider_oauth.rs:23-29`. OpenBot does **not** offer a Google browser sign-in today.

### 2.6 What is common to all five

| Question | OpenBot's answer |
|---|---|
| Which process runs the flow? | The desktop's own Rust process, natively. No CLI, no container, since the November rework |
| Does it use the vendor's CLI? | **No.** It reimplements each OAuth client itself, with the vendor's public client id where the CLI has one (Claude), or a documented plan flow (ChatGPT) |
| Does the app read the vendor's credential store? | **No** — it never has to, because it writes its own |
| Does the app hold the token? | **Yes**, always, in the vault, in `.langchain/chatgpt-auth.json`, or in `.openbot/model-oauth.json` |
| Does the model's engine get the token? | Yes: an env value for Claude, a file for ChatGPT, a derived proxy credential for xAI and Cloudflare |
| Sign-out | "Provider revocation requires signing in again" **[docs]** `PROVIDER_OAUTH.md:97`; for xAI/Cloudflare, delete the key in the vendor's dashboard |

---

## 3. Mapping that flow onto AGY

Two honest observations first.

1. **OpenBot has no AGY login to copy**, so "the same login method for AGY" can only mean its *interaction shape*: pick a row, press Sign in, watch a waiting state, see a tick, done, with a link and a code instead of a paste box.
2. **That shape is exactly what Google's CLI already supports.** `agy acp --login` "Sign in with Google interactively in the terminal by pasting a code, then exit. Works over SSH", and `agy acp` answers an unsigned-in `session/new` with `-32000` "Authentication required" (recorded in this repository on 21 November, `crates/retinue-runtime/src/providers.rs:64-78`). T3 Code already wires that into a screen: it shows the Google link, takes the code, writes it to the CLI's stdin, and reports success (see `t3code-providers.md` §6). **[code]**

So the AGY sign-in is **the xAI device-code screen with a CLI in the middle instead of an app-held token**. The person's steps are the same; the difference is invisible to them and decisive for us.

### 3.1 The flow, as the owner would see it in Retinue

1. **Settings › Providers › Antigravity**, row says "Not signed in" (from the ACP `session/new` probe).
2. **Sign in** opens a small panel — not a terminal — headed *Sign in to Antigravity*, with one sentence: "Google will ask you to approve Retinue in your browser. Then paste the code it shows."
3. The daemon starts **the CLI's own login** in the CLI's own process: `agy acp --login` (with the account's `--gemini-dir`, when it is a named account), in a pty or plain pipes, and reads **only the first line that starts with `https://accounts.google.com/`**. It shows that link, plus "Open sign-in page".
4. The person approves in the browser; Google's page shows a code; they paste it into Retinue; Retinue writes it to the CLI's stdin and stops reading output.
5. The CLI exits 0 when it has stored the sign-in. Retinue then asks the protocol: `initialize` + `session/new`. A session that opens means signed in, and the row shows the account tier from `_meta.antigravity.tier` when the CLI reports it (already recorded in `providers.rs:70-78`).
6. Timeout: the same 300 s T3 uses; on expiry the panel says "Sign-in expired. Start again." and the child is killed with its process tree.

Retinue never sees a token. The link and the code are not secrets; the CLI writes the credential where it writes it, and we ask the protocol whether it worked.

### 3.2 The one place OpenBot's shape must change for us

OpenBot finishes when **the app's own exchange returns a token**. Our finish line is **"the CLI says it stored the sign-in"**, which is exit code 0, followed by a protocol probe. That is a weaker signal, and it needs one more state on the screen than OpenBot has: **"Checking…"** between the paste and the tick. T3 has that state and the copy for it ("Checking Antigravity access and models") **[code]** `AntigravityAuth.ts:370-375`.

### 3.3 The multi-account question, answered by T3

If the owner wants two Google accounts, the flow above is per account and needs `--gemini-dir <account>/gemini` plus `AGY_ACP_FORCE_FILE_STORAGE=1`, a synthetic `SSH_CONNECTION`, `GEMINI_HOME`, and `AGY_CLI_DISABLE_AUTO_UPDATE=true` (T3's exact environment, `antigravityAuthSupport.ts:201-239`). Without those, every account shares one keyring entry and the second sign-in replaces the first. The trade is stated in `safety-and-plan.md` §5.

---

## 4. What to take, and what to leave

**Take:**

- The row → **Sign in** → **waiting with a link that stays visible** → **tick for one second** → **done** sequence.
- The **code field** for the flow that ends in a code (AGY), and no code field for a flow that finishes itself.
- **Cancel** always present, in the waiting state.
- The **friendly identity line**: not "OAuth complete" but "Signed in to Antigravity."
- The refusal copy that names the one thing to do (subscribe, add a key, start again) rather than the error code.

**Leave:**

- Reimplementing a vendor OAuth client. That is what makes OpenBot the token holder, and it is the one thing our rules forbid.
- **Writing the credential into `.env`** so a child can read it. Our posture is the CLI writes its own file.
- The fixed redirect ports. We have no client registered with anyone; we should not own a redirect at all.
- Holding a plan token "because the engine needs it". That is the `CLAUDE_CODE_OAUTH_TOKEN` pattern, and it is out of bounds.

---

## 5. Unknowns

1. **Whether `agy acp --login` prints the code page URL on the same line as the code field prompt**, which decides how carefully we must read stdout before showing the link. T3 reads lines that begin with `https://accounts.google.com/` only **[code]** `Drivers/AntigravityDriver.ts:605-615`, which suggests it is well-marked, but I did not run the binary. **[unchecked]**
2. **Whether `agy acp --login` needs a pty.** T3 spawns it with `shell: false` and piped stdio and it works, which is evidence that pipes are enough for this one command. **[code]** **[inference]**
3. **Whether Google's completion page can be pasted as a full URL instead of the code.** T3's `antigravityLoginResponse` accepts either a bare code or the full redirect URL, strictly checked against the pending `state` and redirect **[code]** `antigravityAuthSupport.ts:646-671`. Copying that is easy; whether Google always offers the URL is unverified. **[unchecked]**
4. **Whether OpenBot's Claude flow still has its container fallback.** The header says the container path was removed; I did not read every caller. It does not affect us. **[unchecked]**
