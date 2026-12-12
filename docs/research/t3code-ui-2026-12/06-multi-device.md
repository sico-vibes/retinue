# 6. Multi-device UI, over Tailscale only

T3 Code: `apps/web/src/components/BranchToolbar.tsx`, `hooks/useEnvironmentPin.ts`, `components/settings/LinkedEnvironmentsSettings.tsx`, `ConnectionsSettings.tsx`, `ChatView.tsx`. Retinue: `apps/desktop/src/ui/MachinesPage.tsx`, `ProfessionalDevices.tsx`, `MachineConversation.tsx`, `MachineBots.tsx`, `machines.ts`, `RemoteSettings.tsx`, `tiers.json`.

---

## The boundary first

Retinue's multi-device path is the **Remote gateway over Tailscale**, plus machine links through the gateway. The owner asked for "T3-style multi-device UI, but over Tailscale only". That means:

- **No new listener, no relay, no direct window-to-machine connection.** The 17 October and 17 November amendments already forbid all three; the window talks only to its own daemon, and the daemon talks to the other machine over the gateway.
- **Tailscale only** is a Remote settings decision (Native is the other method, `remote.method`). The UI below should not care which method is active; it reads machines from `machine.list` and conversations from `machine.sessions`.
- T3's "environment" is a server you connect to (local, Tailscale, or its relay). Retinue's equivalent is a **machine link**, which is the closer model for the owner's fleet (laptop, home PC, VPS, phone).

---

## What T3 does

### "Run on": choose where the next thread runs, at draft time

`BranchToolbar.tsx` puts the environment picker in the composer's context row, beside the workspace/branch control:

- The trigger shows a machine icon and the environment label, or `Run on` when none is chosen (`:274-302`). The shortcut `composer.host` opens it (`:357`).
- The menu labels the group **`Run on`** (`:384-390`) and uses a radio group: an optional **Auto balance** row, then one row per environment with its machine icon, label and a **pin** button (`:391-447`).
- Pinned environments are separated from the rest by a separator (`isPinnedSectionBoundary`, `:417-424`); the pin button toggles `setEnvironmentPinned(env.environmentId, !env.pinned)` (`:436-441`). Pinning is also a keyboard action on the highlighted row (`:373-381`).
- The picker is offered **only for an unsent draft**: `ChatView.tsx:1576-1580` explains that a started thread cannot change environment, and an offline machine would otherwise get a picker that does nothing (`envLocked` at `:1569-1575`).

This is the pattern the owner is asking for: one menu, at the moment of starting work, that says where it will run.

### Pinning (#49354)

- `useEnvironmentPin.ts` / `useSetEnvironmentPinned` persist a boolean per environment; the list orders pinned first, then the rest (`BranchToolbar.tsx:416-447`).
- The same pin affordance is used for project groups in the draft hero (`DraftHeroHeadline.tsx:318-319, 496-503`) and for environments in the run-on menu. One action, two contexts.

### Renaming (#49799)

- `ConnectionsSettings.tsx` has an inline **rename environment** dialog: state at `:292-300`, the dialog at `:1289-1300`. The new label is saved on the environment, and the connected state decides what else can be edited.
- Thread titles are renamed in `ChatHeader.tsx` with care for a concurrent title update (`:168-268`): a rename that ends untouched does not overwrite a title that changed underneath.

### Offline machines (#49772)

- A machine that is offline is shown with its last-known state, not removed. `ChatView.tsx:1577-1578` says a thread whose machine is offline "never loads its messages", so the UI does not pretend it can be retargeted.
- The environment list distinguishes connection phases; the linked-environment settings show health (`peerLinkHealth`, `LinkedEnvironmentsSettings.tsx:16-19`) and unlink actions.

### Linking several machines

`LinkedEnvironmentsSettings.tsx` is a full linking surface: link a machine, choose what it may access (`LinkAccessPicker`, `:57`), show the machine's health, mint a pairing code (`mintPairingCodeOn`, `:27-28`), link several at once (`LinkSeveralEnvironments`, `:59`), and unlink (`:66-68`). It distinguishes "linking on this machine" from "linking through this machine" (`useLinkThroughRoutes`, `:32-34`).

---

## What Retinue does

### Machines settings

`MachinesPage.tsx`:

- **This machine**: read `machine.self`, rename with `machine.self.rename`, with a sentence that other machines show employees under this name (`:17-42`).
- **Other machines**: one row per linked machine with state, employees count, the tier this machine has ("can read" / "can read and take over"), rename, check now, remove (`:44-62`).
- **Pair**: address, probe, code or username/password, fingerprint confirmation, then wait for the other owner (`PairMachine`, `:65-90`). A password is used once and never kept (file header, `:1-3`).

### Professional mode's device list

`ProfessionalDevices.tsx`:

- `WhereIcon` draws this computer, a remote PC, a VPS or a phone with one glyph and one box (`:25-29`).
- `useDevicePrefs` stores **order and colour in `localStorage`** (`retinue.pro.devices`, `:31-54`). The machines themselves come from the daemon.
- `useDeviceRows` reads each machine's conversations every 20s and on live `machine.session.changed` (`:56-66`).
- `DeviceMenu` renames through `machine.rename` and sets an icon colour (`:68-91`).

### A conversation that lives elsewhere

`MachineConversation.tsx` is the strongest part of Retinue's multi-device UI:

- The file header states the rule: the conversation runs on its own machine; from here the owner reads live, messages, steers or stops, answers approvals, or takes it over (`:1-4`).
- `takeOverState` gives the exact sentence and button for each situation: moved away, revoked, offline, read-only without Operator, or ready to take over (`:44-51`).
- `TakeOverDialog` previews and then runs the handoff (`:53-70`).
- A live socket re-reads on `machine.session.changed`; polling is only a fallback (`:30-33`).

### What is missing

- **No "Run on" at draft time.** A conversation is started inside a machine group; to start work on another machine the owner first opens that group and picks a bot. There is no one menu that lists all machines and says where the next chat will run.
- **Order and colour are window-local** (`ProfessionalDevices.tsx:31-54`), so the phone and other machines do not agree on the order.
- **No pin concept** for machines or remote conversations.
- **Offline machines** show a state word (`machineStateWord`) and a `can't be reached` note in `MachineConversation`, but there is no "last seen" time and no greyed last-known list on the machines page.
- **No inline rename from the conversation header**; rename lives in the settings page and the device menu.

---

## Concrete changes, ranked

### 1. Add "Run on" to the draft (value 4, effort M–L)

**Behaviour.** In the draft screen from section 2 (and only there), the project picker is followed by a **Run on** control:

- One row per linked machine plus **This computer**, each with its machine icon (`Monitor`, `Server`, `Smartphone`, `House` — reuse `WhereIcon`), its state, and the tier this machine has.
- Pinned machines first, then the rest, with a separator (T3 `BranchToolbar.tsx:417-424`).
- An offline machine is **disabled**, with the reason inline: "<name> can't be reached. Last seen 2h ago." It is never silently omitted.
- Choosing another machine switches the bot list to that machine's employees (`machine.sessions` already returns them) and later calls `machine.start` with the chosen bot, exactly as the phone does today (`remote/PhoneMachines.tsx:85-87`).
- Once the draft sends, the choice is locked; a started conversation cannot move without Take over.

**Why.** This is the owner's "work can be started on any machine from the device in hand" (17 November amendment) made visible, and T3's clearest multi-device pattern.

**Where.** `App.tsx` draft state, a new `RunOnMenu` beside the project picker, `machines.ts` for the list. No new RPC: `machine.list`, `machine.sessions`, `machine.start` already exist (`tiers.json:2021-2053`).

### 2. Persist machine order and pins on the daemon (value 4, effort M)

- Today `ProfessionalDevices.tsx:31-54` stores order and colour in the window. Move both to `machine.prefs` (a small settings row) or to each machine's own record, so the phone and other machines see the same order.
- Add `machine.pinned` (or a `pinned` flag in the same prefs) and show pinned machines first in **Run on**, the sidebar's "Other devices" block, and the phone's machine picker (`PhoneMachines.tsx:46-54`).
- Keep the window-local colour as an override if the owner likes it, but default it from the daemon.

**Why.** Pinning is only useful if it is the same everywhere. Retinue already syncs machine names through `machine.rename`; order should follow the same path.

### 3. Offline machines: last seen, greyed, read-only (value 3, effort S–M)

- Record `lastSeenAt` on each machine when a link drops (the daemon already knows when `machine.session.changed` stops and polling fails).
- In the sidebar's machine group and the machines page, show "<name> · offline · last seen 2h ago" in neutral ink; keep the last-known employees and conversations visible but non-interactive, with a "Read-only, last known" line.
- In `MachineConversation`, replace the generic "can't be reached" with "Last seen at 14:02. This may be out of date." and keep the existing read-only presentation.
- Never show an offline machine in **Run on** as selectable.

This matches the 17 November amendment's "Offline machines… greyed and read-only, held in memory" and T3's `#49772`.

### 4. Inline rename wherever a machine is named (value 3, effort S)

- Add a small rename action to the machine group's header in the sidebar and to the conversation header's machine chip, using `machine.rename` / `machine.self.rename` (already implemented; `MachinesPage.tsx:27-33, 44-62`, `ProfessionalDevices.tsx:77-89`).
- Follow T3's care for a concurrent change (`ChatHeader.tsx:168-268`): if the record changes while the field is open and untouched, keep the new value rather than overwriting it.
- Keep the 60-character cap and the "Enter saves, Escape cancels" behaviour Retinue already uses.

### 5. Pin remote conversations inside machine groups (value 2, effort S)

Retinue pins local conversations (`sidebarPins.ts`). Extend the same key (`machine:<machineId>:<sessionId>`) so a remote conversation can be pinned in its group. Do not build a separate remote pin list.

### 6. Do not add a custom rename "environment" layer (value 1, effort S)

T3 needs environment labels because an environment is a server URL. Retinue's machine already has a name and a rename RPC. Keep one name per machine; do not add a second display alias.

---

## Tailscale-only notes

- The machine link already pins the gateway certificate fingerprint and keeps the device token in a user-only file (AGENTS.md, 31 October amendment). The UI must never show the token or a URL that bypasses the gateway.
- If the owner chooses Tailscale only, turn Native off in `RemoteSettings.tsx`; do not remove the Native code. The Run on menu reads machines, not methods.
- A phone may start and steer on linked machines at the lower of the two tiers (`PhoneMachines.tsx:17-23`, `tiers.json:2049-2053`). The desktop "Run on" menu should respect the same rule: a machine at `viewer` can be opened but not chosen for a new chat, with the reason shown.

---

## What not to copy

- T3's Auto balance / load-balancing row (`BranchToolbar.tsx:399-415`). Retinue has no scheduler and the owner did not ask for one.
- Its relay and hosted environments. Retinue's path is Tailscale and a paired machine; a relay is out of scope and out of policy.
- Its workspace/branch toolbar in the composer. Retinue's worktree model is explained in the rail; the Run on control belongs beside the project, not inside a combined branch menu.
- Its environment rename dialog as a second naming layer. One machine, one name.
