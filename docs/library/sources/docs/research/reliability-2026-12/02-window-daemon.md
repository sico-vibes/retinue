# 02 · The window losing the daemon

Area 2 of the reliability audit. Evidence key and scope are in [README.md](README.md).

There are four client surfaces, and they do not share code: the **desktop shell** (a Rust WebSocket client in `apps/desktop/src-tauri/src/lib.rs`, which re-emits frames as Tauri events), **Retinue Web** (`apps/desktop/src/web/webTransport.ts`), the **phone/browser client** (`apps/desktop/src/remote/remoteTransport.ts`), and the **link between two machines** (`crates/retinue-daemon/src/machine_stream.rs`).

## What already works

- **Snapshot then replay, with dedupe.** The window fetches `app.snapshot`, asks `events.replay {afterSequence}`, sorts the answer and applies it; `applyEvent` ignores any `sequence <= snapshot.sequence` (`apps/desktop/src/types.ts:497-498`), so a duplicated frame is harmless (`App.tsx:1084-1095`, `1438-1459`). [V]
- **A trimmed replay is detected.** `replay_events` reports `replayAvailable:false` when the requested cursor predates the retained minimum, and the window falls back to a fresh snapshot (`crates/retinue-daemon/src/router.rs:304-316`; `App.tsx:1087`). [V]
- **Live events are queued, not applied, while a snapshot is in flight** (`App.tsx:1336-1352`). [V]
- **The browser transports back off properly**: 1 s → 30 s with jitter for the phone and 0.5 s → 15 s for Retinue Web, with a persisted cursor and a pause while the tab is hidden (`remoteTransport.ts:176-181, 284-300, 479-540`; `webTransport.ts:114-124`). [V]
- **The daemon closes a lagged subscriber with a gap frame instead of dropping frames silently** (`crates/retinue-daemon/src/main.rs:661`). [V]
- **The shell supervises the daemon process** with 1/2/4/8/16/30 s backoff, a 5-crash window and a `gave_up` state the banner offers "Try again" for (`apps/desktop/src-tauri/src/lib.rs:88-92, 947-948`; `ConnectionBanner.tsx:46-52`). [V]
- **Two windows cannot diverge on live data**: one shell socket emits every frame to every window (`lib.rs:1341`) and drafts are merged through `draftStore`. [V]

## Findings

### W1 · There is no heartbeat, so a half-open socket is never noticed — high impact on laptops, medium fix

The shell's read loop answers a server Ping but never sends one and sets no read deadline (`apps/desktop/src-tauri/src/lib.rs:1292-1305`). The daemon never pings either: `ws_client` is a `tokio::select!` over the broadcast channels and the socket with no `interval()` (`crates/retinue-daemon/src/main.rs:656-671`); the web and gateway sockets are the same shape. A `daemon.health` RPC exists (`router.rs:318`) and the window has a dead branch for a `daemon.health` *event* (`types.ts:627`), but nothing emits or polls either. [V]

After an OS sleep/resume, a Wi-Fi flap or a wedged daemon, a TCP socket can stay open and silent. No `onclose` fires, so `daemon-connection` stays `true`, the banner never appears, and live updates stop while the owner keeps approving cards and reading a frozen transcript. Likelihood **high** on a laptop. Fix **medium**: a client Ping every 20-30 s plus a read deadline in the shell (and in `webTransport`/`remoteTransport`); optionally poll `daemon.health` from the window as a second signal.

### W2 · "Connected" is set from an RPC, not from the socket — medium impact, small fix

*Implemented 10 December 2026 (see README §7).*

`refresh()` ends with `setConnection(… 'connected')` whenever the snapshot and replay RPCs succeed (`apps/desktop/src/ui/App.tsx:1098`). The 3-second retry loop runs only while `connection !== 'connected'` (`App.tsx:1390-1398`). So: socket drops → shell emits `daemon-connection false` → poll → one successful RPC → the window declares itself connected and stops polling, whether or not the event stream came back. The banner shows "Back online" for 1.5 s (`ConnectionBanner.tsx:40-45, 53-55`) over a window that receives no events. [V]

Likelihood **medium**. Fix **small**: keep `rpcReachable` and `socketLive` separate, and only stop the poll on a `daemon-connection true`.

### W3 · The phone drops `replay.gap` before it can resync — small fix, phone stuck offline

*Implemented 10 December 2026 (see README §7).*

The gateway's gap frame carries `"sequence": 0` (`crates/retinue-daemon/src/remote/web.rs:1117-1126`). The client checks the cursor first: `if (sequence <= cursor) return`, and only then `if (message.type === 'replay.gap') options.onResync?.()` (`apps/desktop/src/remote/remoteTransport.ts:512-519`). Any device with history has `cursor > 0`, so the gap is dropped and `onResync` never runs. The unit test covers a gap frame with **no** sequence, not the real one (`remoteTransport.test.ts:398-400`). The web client gets this right by checking the type first (`webTransport.ts:108`). [V]

Owner-visible: a phone that was offline longer than the 3-day event retention reconnects with an old cursor, receives a gap, ignores it, reconnects with the same persisted cursor, and loops "Reconnecting…" forever — including across app restarts. Likelihood **low-medium**, consequence **permanent**. Fix **small**: handle `replay.gap` before the cursor check, exactly as `webTransport.ts` does.

### W4 · Retinue Web and the phone have no RPC deadline — medium impact, small fix

`webTransport.ts:71-87` awaits `fetch('/v1/rpc')` with no `AbortController`; `remoteTransport.ts:362-386` is the same. The native path is bounded at 60 s (`src-tauri/src/lib.rs:259-261`). [V]

Owner-visible: a Send, an approval or a settings save in a tab or on a phone spins forever when the daemon wedges; `pendingSends` never resolves, so the optimistic row stays pending. Fix **small**: one `AbortSignal.timeout(20-30s)` per call.

### W5 · `events.replay` is applied as one 1,000-row batch with no truncation flag — low impact, small fix

*Implemented 10 December 2026 (see README §7): the window now pages and applies in chunks.*

`router.rs:306` asks `replay_events(after, 1000)` once; there is no "more remain" field in the answer (`router.rs:314-316`). The socket path loops until a short batch (`main.rs:612-636`), but the RPC the window uses on reconnect does not. If the socket is the thing that is broken (W2), a window that missed more than 1,000 events applies the first 1,000 and calls itself caught up. [V]

Fix **small**: loop until a short batch, or add `truncated: true` and let the window refetch the snapshot.

### W6 · Both windows run the reconnect poll — low impact, small fix

The 3-second retry effect has no `companion` guard (`App.tsx:1390-1398`), so the main window and the companion each `ensureDaemon` + `fetchSnapshot` + `events.replay` every 3 s while disconnected, against the daemon that is already struggling. Their banners can also disagree, because each window owns its own `connection` state (`App.tsx:366`, `Companion.tsx:928`). [V]

Fix **small**: let only the main window poll, and read its state in the companion.

### W7 · The desktop connection listener does not replay its current value — low impact, small fix

`listenForDaemonConnection` only registers a listener (`apps/desktop/src/tauri.ts:331-334`); the web and remote variants call the handler immediately with the present status (`webTauri.ts:93-97`, `remoteTauri.ts:106-110`). A window that mounts after the shell emitted `daemon-connection true` (`lib.rs:1321`) — a late companion, a Ctrl+R reload — shows "Reconnecting…" until its own first snapshot succeeds. [V]

Fix **small**: mirror the web/remote shape.

### W8 · Machine links and the forwarder are outside this audit's evidence

`machine_stream.rs` uses a 25 s idle probe, a 60 s healthy interval and 1 s → 5 min backoff (`machine_stream.rs:49-70`), which looks healthy, and its behaviours are pinned by `machine_stream` tests. I did not trace the far side's gap handling end to end, so I am not claiming a finding there. [U]
