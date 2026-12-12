# Remote and mobile

What this file answers: how does each app let a phone (or another computer) reach the bots on a desktop, and what does
that path cost in trust and in code?

## What Retinue does today (the baseline)

- A gateway inside the daemon, off by default, reachable only through Tailscale or Native TLS; devices pair with a
  one-time code and the owner's approval, pick a tier (`viewer` / `chat` / `operator`), and get a 256-bit token in an
  HttpOnly cookie (`AGENTS.md`, 17 October amendments; `docs/remote/THREAT_MODEL.md`).
- Retinue Web is a second loopback listener serving the same bundle to a browser on the same machine, with a one-time
  link and a cookie, and two refusals (no vault reveal, no `owner_*` grant) (28 November amendment).
- Linked machines act as paired devices with the same tiers; the window never talks to the other machine.

That is a more conservative design than any of the ten. The gaps are on the *client* side: what the phone can do
quickly, and how a session survives a phone that froze.

## T3 Code

- **One server, several clients**: `apps/server` (the supervisor), `apps/desktop` (Electron), `apps/web` (browser),
  `apps/mobile` (Expo/React Native), `apps/mobile-nitro` (a native module layer) [listing]. The phone is not a remote
  view of the desktop window; it is another client of the same server, with the same contracts.
- **A relay for machines without a network path**: `apps/server/src/relay/` — `AgentAwarenessRelay.ts`,
  `HeldHooksWaker.ts`, `relayEnvironmentClient.ts` [listing]. Their hosted offer is metered: `useManagedTunnelUsage`
  with a used/limit meter and an upgrade path (`apps/web/src/components/clerk/T3ConnectUserProfilePage.tsx:139`–`166`,
  `components/cloud/TunnelUsage.tsx:38`). Retinue deliberately has no relay; the meter is what a relay *costs*, and
  worth knowing before ever adding one.
- **Pairing in the browser** has its own route (`apps/web/src/routes/pair.tsx`) and a device settings page
  (`_chat.settings.devices.tsx`) [listing] — the same shape as Retinue's pairing, arriving at it independently.
- **Tailscale as a first-class path**: `packages/tailscale` [listing]; Retinue's Tailscale method is the same bet.

## Monocode

- `crates/mobile-link` with `transport.rs`, `tls.rs`, `transcript.rs`, `ffi.rs` [listing]: a Rust link the phone talks
  to, with TLS in the link itself rather than behind a proxy.
- `crates/monocode-core/src/remote/ssh.rs` plus `remote_bootstrap.ps1` and `remote_bootstrap.sh` [listing]: a *second*
  remote path over SSH, bootstrapping a host. Two paths, one product, which is the same choice Retinue made (Tailscale
  or Native).
- `crates/monocode-core/src/remote/attachments.rs`: attachments travel over the link [listing] — Retinue's v1 explicitly
  does not send attachments remotely (17 October amendment).

## Vibe Kanban

Seven relay crates (`relay-client`, `relay-control`, `relay-hosts`, `relay-protocol`, `relay-tunnel`,
`relay-tunnel-core`, `relay-webrtc`, `relay-ws`) plus `embedded-ssh` and `trusted-key-auth` [listing]. That is a full
relay product, larger than Retinue's gateway, and it exists because Vibe Kanban's deployment model is “run it on a
server and reach it from anywhere”. Retinue's is “a desktop that a phone may reach”. Not a model to copy wholesale;
one idea is: WebRTC for a peer-to-peer tunnel (`relay-webrtc`) avoids a relay server entirely when both ends can
connect.

## Orca

- `src/main/remote-policies` and `src/main/remote-layout-snapshot` [listing]: policies that travel with a remote
  runtime and a snapshot of the *layout*, so a remote window reopens where the desktop left it.
- `src/main/ssh` [listing] and a mobile app directory [listing].

## OpenBot

- `src/remote` and a `team-webrtc.html` entry [listing]: WebRTC for a shared “team” view. Interesting as a future
  direction for a companion on another screen; not needed now.

## OpenHands, Cappy, Synara

- **OpenHands** is cloud-first (`src/api/cloud`) [listing].
- **Synara** inherits T3's pairing.
- **Cappy** is a VS Code extension and a CLI; no mobile path [listing].

## What Retinue should take

1. **A layout snapshot for a remote client** (Orca `remote-layout-snapshot`): which conversation was open, which panel,
  and scroll position — so a phone that reconnects lands where the desktop was, instead of at the list.
2. **Survive a frozen phone** (OpenHands `conversation-websocket-context.tsx:1533`): on `visibilitychange` to visible,
   re-check the socket and resubscribe rather than waiting for a timeout. This is the single most common “the phone
   stopped updating” cause.
3. **A meter on any hosted path** (T3 `TunnelUsage.tsx`): if Retinue ever offers a relay, the usage meter must exist
   before the relay does.
4. **A second path bootstrap script** (Monocode `remote_bootstrap.sh` / `.ps1`): the SSH path's value is that the
   owner can prepare a host with one script; Retinue's `retinued pair` does the same for its own path.

## What not to copy

- A relay with no content-free guarantee. Every byte through T3's or Vibe Kanban's relay is theirs to see; Retinue's
  threat model says results and events are redacted and allowlisted before they leave the host, and nothing in prior
  art changes that.
- Attachments over a phone link in v1 (Monocode does it; Retinue's amendment says not yet).
- Tailscale Funnel or any public listener: the 17 October amendment forbids it, and Orca's remote policies are the only
  place a “serve mode” appears — with its own update semantics to match.

## Still open

- What the phone actually renders today: `apps/desktop/src/remote/RemoteApp.tsx` is a separate, restricted UI. Whether
  it shares schemas with the main window or mirrors them by hand decides how much of idea 1 is work.
- Whether a linked machine can already push a layout snapshot; the 17 November amendment allows content-free change
  events only.
