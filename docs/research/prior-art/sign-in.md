# Sign-in: how each app gets a coding agent signed in without holding its token

What this file answers: who starts the vendor's login, who keeps the credential, what the app is allowed to read from
the login process, and how a second account works.

The hard constraint in Retinue is the 3 and 4 December 2026 amendments: the CLI's own login command runs as a child of
the daemon, Retinue reads **one thing** from its output — a line that is the sign-in URL on the vendor's host (and a
device code printed beside it) — writes a pasted code to the child's stdin, confirms with the CLI's own status, and
never stores, logs or forwards a token, the URL or the output.

## What Retinue does today (the baseline)

- Accounts are config folders, not tokens: `crates/retinue-daemon/src/accounts.rs:1`–`6` (“An account is a config folder
  the CLI is pointed at by environment… Nothing here reads a token or a credential file”).
- Settings starts the vendor's login (`claude auth login`, `codex login`, `grok login --oauth`, `agy acp --login`,
  `opencode auth login …`), reads only the URL, and confirms with the CLI's status (4 December amendment).
- Status comes from the CLI or its protocol probe (`ClaudeCapabilitiesProbe`-style discovery in
  `crates/retinue-runtime`), never from the presence of a token file.

## Monocode — the cleanest statement of the rule

`crates/monocode-core/src/accounts/login.rs`:
- one table from `(provider, action)` to the vendor's own command: `auth login` for Claude and Devin, `login` for Codex
  and Cursor, `login --oauth` for Grok, `login vercel` for Fx (`:24`–`36`);
- the comment above `authenticate` (`:38`–`:39`): “The CLI opens its browser and owns credential writes. Never relay its
  URLs, OAuth codes or tokens to logs, clipboard, or the native account metadata.”
- `accounts/transfer.rs` + `accounts/transfer/`: moving an account to another machine — by moving the *folder*, never a
  token [listing].

The difference from Retinue is deliberate: Monocode lets the CLI open the browser and shows nothing; Retinue shows the
link because a WebView2 child may not reach the browser. Both keep the credential with the CLI. Retinue's version is
strictly more code and strictly more risk surface — worth stating in the comment above it.

## Orca

- `src/main/codex-accounts/login/codex-login-session.ts:35`–`60`: the login session takes a spawn function, a
  `killProcessTree`, a `setCancel`, and two callbacks — `onAuthUrl` (“The browser link codex printed, published as soon
  as it is complete”) and, for a headless host, `deviceAuth.onPrompt({ url, userCode })` so a person on another device
  can finish the login.
- The same file resolves the command per host (Windows host, WSL), so a login started from the app works whether the
  CLI runs on Windows or inside WSL. Retinue does not have a WSL path; this is the design to copy when it gets one.
- `src/main/claude-accounts`, `grok-accounts`, `cursor-accounts`, `managed-data-accounts` [listing]: one account store
  per provider, all shaped the same way.

## T3 Code

- `apps/server/src/provider/AntigravityAuth.ts`, `ClaudeAuth.ts`, `AntigravityInstallation.ts`,
  `ClaudeCapabilitiesProbe.ts`, `codexAuthHandoff.ts` (in `packages/shared`) [listing]. The names say the same split
  Retinue landed on: auth, installation, capability probe, handoff.
- `AntigravityAuth.ts` + `antigravityCallback.ts` + `antigravityAuthSupport.ts`: the login is started by the app and
  the callback is parsed; this is the closest published implementation of “CLI login, read the link” that I found.
- T3's *own* account is Clerk (`apps/desktop/package.json` → `@clerk/electron`, `@clerk/electron-passkeys`), a different
  thing from a provider's sign-in. Worth keeping separate in any comparison: a signed-in app account is not a
  signed-in Claude.

## OpenCode

- `packages/identity` [listing] plus the CLI's `opencode auth login <provider> --method <flow>` (the command Retinue's
  amendment already calls, with `--answer deploymentType=github.com`). The provider list is the CLI's, not the app's,
  which is why Retinue can call it unchanged.

## OpenBot — the counter-example

From the earlier study (`docs/research/accounts-and-openbot-2026-11.md`): OpenBot runs the vendor's OAuth itself, keeps
the access and refresh tokens in its local server, refreshes them, and gives agent processes a proxy credential. That is
a working design, and it is the one Retinue's rules exist to forbid. Do not take it, and do not “improve” Retinue's
accounts toward it.

## Vibe Kanban, OpenHands, Cappy, Synara

Nothing beyond “the agent handles it” in the parts I read [listing].

## What Retinue should take

1. **A per-host login launcher** (Orca `codex-login-session.ts:35`–`60`): a login started in a WSL, a container or a
   remote runtime should resolve its command there, and the UI should get `onAuthUrl` or `deviceAuth.onPrompt` — never
   a token.
2. **Device-code fallback for a headless host** (Orca `deviceAuth`): when nobody is sitting at the machine, the app
   shows the URL and the short code instead of trying to open a browser. Retinue's 4 December amendment already
   describes the code; the headless case is where it matters most.
3. **Cancellation that kills the login tree** (Orca `killProcessTree` in the same deps): a login the user closes must
   not leave `codex login` polling. This is the same defect class as [process-lifecycle.md](process-lifecycle.md).
4. **Account transfer as a folder copy** (Monocode `accounts/transfer/`): the honest version of “move this account to my
   other machine”.

## What not to copy

- Any design that keeps a token (OpenBot).
- Relaying the login's full output to the UI “so the user can see progress”: Retinue's amendment says one URL line and
  a device code, validated against the vendor's host before it is shown.

## Still open

- Does Retinue's `signin.rs` (`crates/retinue-daemon/src/signin.rs:612` had a kill path) already kill the login's
  children on cancel, or only the direct child?
- Whether `claude auth status` reports an account folder's state as reliably as the default one — untested here.
