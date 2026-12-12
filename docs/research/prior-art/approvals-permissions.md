# Approvals and permissions

What this file answers: how does an approval reach the person, what may run without asking, and how does an
organisation cap a mode it does not want?

## What Retinue does today (the baseline)

- Three modes per bot — ask, auto, bypass — with Full access sketched in `docs/reference/approval-modes.md`, a card
  per approval (`apps/desktop/src/ui/ApprovalCard.tsx`), a saved-rules page (`ApprovalRulesPage.tsx`), and auto-merge
  per repository behind a confirmation (3 December amendment).
- Remote approvals are off by default; when on, the CEO's cards carry Allow/Deny buttons and never a free-text answer
  (16 November amendment).
- `.retinue.json` does nothing until the owner trusts its exact content and can never turn on Full access.

The interesting gap is not the card. It is the *policy above the card*: what an organisation, a remote machine or a
scheduled task may choose even when the person in front of the machine says yes.

## T3 Code — a managed policy with a ceiling

`apps/server/src/policy/policyTemplates.ts`:

- The four modes are named for people, not protocols (`:45`–`50`): **Supervised** (`approval-required`), Auto-accept
  edits, Auto, Full access. Retinue's “ask / auto / bypass” is the same ladder with less forgiving words; T3's
  “Supervised” is the better label for the default.
- `MaxRuntimeMode` — “Broadest permission mode” (`:62`–`74`): *“The broadest permission mode any thread may use,
  including threads agents and scheduled tasks start… A thread already above it cannot run another turn until someone
  lowers its mode. Under this limit, each provider's launch settings (binary path, launch arguments, environment
  variables) come only from the policy.”* That single sentence covers three separately dangerous things — the mode
  ceiling, already-running threads, and the launcher itself.
- `Organization` is required whenever any other policy is set (`:56`), and the UI shows “Managed by <org>” beside every
  locked control.
- `policy/managedProviders.ts:87` and `:342`–`365`: under a ceiling, a provider's binary path, launch args and environment
  are pinned by the policy, and the bypass fields are named (`PIN_BYPASS_FIELDS`) so a user cannot route around it by
  setting `--dangerously-bypass-approvals-and-sandbox` in an env var. This is the attack the ceiling is really for.
- `policy/managedLimits.ts` [listing] applies the same idea to limits (concurrency, timeouts) rather than modes.

**Why it matters for Retinue.** A `bypass` bot on a machine someone else can reach is the risk; a ceiling that a
conversation cannot exceed, and that also pins how the CLI is launched, is the only version that survives a determined
user. It is also the natural shape for `.retinue.json`: today it is all-or-nothing trust; a trusted file could carry a
ceiling that the UI shows.

## OpenBot

- Per-agent auto-approval stored as a setting, read by the agent's admin settings: `src/main/approval-automation-store`
  and `src/main/agent-admin-settings.ts:12`–`61` [grep/read]. The useful part is that “auto-approve” is *per agent*, not
  per app, and that it is a stored preference with an owner, not a session flag.
- Approval events are counted with outcomes `accepted` / `declined` (`src/main/analytics.ts:217` [grep]): a content-free
  count per approval, which is the only analytics that is safe to keep.

## Orca

- `src/main/agent-launch/trust` [listing]: a trust decision attached to the launch, before the agent starts — the same
  idea as trusting a project's `.retinue.json`, but per launch.
- `src/main/remote-policies` [listing]: policies that travel with a remote runtime.
- `src/main/ai-vault` implements the “the model asks, the person approves, the app types it” pattern for credentials
  [listing] — the same shape as Retinue's Vault card, and the one place where Retinue is already ahead (it never hands
  the value to the model).

## OpenCode, Monocode, Vibe Kanban, OpenHands, Cappy, Synara

- **OpenCode** keeps permissions in config with per-tool rules (`packages/core`, `packages/plugin`) [listing]; the
  interesting part is that the *agent definition* can narrow the global rules, never widen them.
- **Monocode** has an `app_access` module (`crates/monocode-core/src/app_access/`, `app_access.rs`) [listing] — host-app
  access, not agent approvals. Not comparable.
- **Vibe Kanban** approvals are per executor action in `crates/executors` [listing].
- **OpenHands**, **Cappy**, **Synara**: nothing beyond the CLI's own prompt in what I read [listing].

## What Retinue should take

1. **A mode ceiling that a conversation cannot exceed**, including autos and scheduled work, with the four modes named
   Supervised / Auto-accept edits / Auto / Full access (T3 `policyTemplates.ts:45`–`74`). For Retinue this belongs in
   `.retinue.json` (trusted) and in the remote device tier, not only in the UI.
2. **“Already above the ceiling cannot run another turn until lowered”** (T3 `:65`): the refusal has to happen in the
   daemon at turn start, not in the composer.
3. **Pin the launcher under the ceiling** (T3 `managedProviders.ts:87`, `:342`–`365`): a ceiling that the CLI's own
   `--dangerously-*` flag can bypass is not a ceiling.
4. **Per-bot auto-approval as a stored preference with an audit count** (OpenBot `agent-admin-settings.ts:12`–`61`,
   `analytics.ts:217`): Retinue's `approvalMode` already is the stored preference; the count (accepted/declined per bot)
   is the cheap addition, and it is content-free.
5. **A trust decision per launch, not per app** (Orca `agent-launch/trust`): the closest thing to what Retinue needs for
   a project folder that changes under it.

## What not to copy

- T3's Windows registry policy file: Retinue is a single-owner desktop app; an org policy is a later feature, and the
  shape to borrow is the *rule*, not the delivery mechanism.
- Free-text approval answers over chat: Retinue's 16 November amendment already forbids it, and nothing here argues
  otherwise.

## Still open

- Does Retinue's daemon already refuse a turn whose mode is above a setting, or only paint the mode? `approvalModes` tests
  exist (`apps/desktop/src/ui/approvalModes.mounted.test.tsx`) but they are UI tests.
- How a remote device tier (`tiers.json`) and a bot's `approvalMode` should combine: the lower of the two, as with the
  phone's “lower of the phone's tier and the link's tier” (17 November amendment). That rule already exists for tiers;
  it should extend to modes.
