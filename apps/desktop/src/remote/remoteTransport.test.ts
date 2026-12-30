// FIX29 WP6c §5: the remote transport's envelope, error mapping, pairing calls
// and event-socket behaviour (cursor, dedupe, backoff, resync, sign-out, pause).

import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  BACKOFF_CAP_MS,
  CURSOR_STORAGE_KEY,
  EARLY_PROBE_PATH,
  RemoteCallError,
  backoffDelay,
  codeForStatus,
  createRemoteTransport,
  type RemoteFetch,
  type RemoteFetchInit,
  type RemoteResponse,
  type RemoteSocket,
  type RemoteTransportOptions,
} from './remoteTransport'

class FakeStorage {
  private readonly map = new Map<string, string>()
  getItem(key: string): string | null { return this.map.get(key) ?? null }
  setItem(key: string, value: string): void { this.map.set(key, value) }
}

function jsonResponse(body: unknown, status = 200): RemoteResponse {
  return { ok: status >= 200 && status < 300, status, json: async () => body }
}

class FakeSocket implements RemoteSocket {
  readonly sent: string[] = []
  closed = false
  onopen: (() => void) | null = null
  onmessage: ((event: { data: unknown }) => void) | null = null
  onclose: (() => void) | null = null
  onerror: (() => void) | null = null
  constructor(readonly url: string) {}
  send(data: string): void { this.sent.push(data) }
  close(): void { this.closed = true }
  open(): void { this.onopen?.() }
  message(data: unknown): void { this.onmessage?.({ data: typeof data === 'string' ? data : JSON.stringify(data) }) }
  fail(): void { this.onclose?.() }
}

function socketHarness() {
  const sockets: FakeSocket[] = []
  const factory = (url: string): RemoteSocket => { const socket = new FakeSocket(url); sockets.push(socket); return socket }
  return { sockets, factory }
}

function fakeVisibility(initiallyHidden: boolean) {
  const handlers = new Map<string, Set<() => void>>()
  return {
    hidden: initiallyHidden,
    addEventListener(type: string, handler: () => void) {
      const set = handlers.get(type) ?? new Set<() => void>()
      set.add(handler)
      handlers.set(type, set)
    },
    removeEventListener(type: string, handler: () => void) { handlers.get(type)?.delete(handler) },
    fire(type: string) { for (const handler of [...(handlers.get(type) ?? [])]) handler() },
  }
}

interface Harness {
  transport: ReturnType<typeof createRemoteTransport>
  calls: Array<{ url: string; init: RemoteFetchInit }>
  storage: FakeStorage
  sockets: FakeSocket[]
}

function harness(
  respond: (url: string, init: RemoteFetchInit) => RemoteResponse | Promise<RemoteResponse>,
  extra: Partial<RemoteTransportOptions> = {},
): Harness {
  const calls: Array<{ url: string; init: RemoteFetchInit }> = []
  const storage = extra.storage === undefined ? new FakeStorage() : (extra.storage as FakeStorage)
  const { sockets, factory } = socketHarness()
  const fetchImpl: RemoteFetch = async (url, init) => { calls.push({ url, init }); return respond(url, init) }
  const transport = createRemoteTransport({
    fetch: fetchImpl,
    socket: factory,
    storage,
    location: { protocol: 'https:', host: 'work-pc.example-tailnet.ts.net' },
    random: () => 0,
    ...extra,
  })
  return { transport, calls, storage, sockets }
}

const okResult = (result: unknown) => jsonResponse({ v: 1, id: 'req', ok: true, result })
const errResult = (code: string, status = 400) => jsonResponse({ v: 1, id: 'req', ok: false, error: { code, message: `denied: ${code}` } }, status)

afterEach(() => { vi.useRealTimers() })

describe('remoteTransport rpc', () => {
  it('sends a v1 daemon envelope with a same-origin credential', async () => {
    const { transport, calls } = harness(() => okResult({ sessions: [] }))
    const result = await transport.rpc('session.list', { includeArchived: true })

    expect(result).toEqual({ sessions: [] })
    expect(calls).toHaveLength(1)
    expect(calls[0].url).toBe('/api/rpc')
    expect(calls[0].init.method).toBe('POST')
    expect(calls[0].init.credentials).toBe('same-origin')
    expect(calls[0].init.headers?.['content-type']).toBe('application/json')
    const envelope = JSON.parse(calls[0].init.body ?? '{}') as Record<string, unknown>
    expect(envelope.v).toBe(1)
    expect(envelope.method).toBe('session.list')
    expect(envelope.params).toEqual({ includeArchived: true })
    expect(typeof envelope.id).toBe('string')
    expect((envelope.id as string).length).toBeGreaterThan(0)
  })

  it('defaults params to an empty object and gives each call its own id', async () => {
    const { transport, calls } = harness(() => okResult(null))
    await transport.rpc('daemon.health')
    await transport.rpc('daemon.health')
    const first = JSON.parse(calls[0].init.body ?? '{}') as Record<string, unknown>
    const second = JSON.parse(calls[1].init.body ?? '{}') as Record<string, unknown>
    expect(first.params).toEqual({})
    expect(first.id).not.toBe(second.id)
  })

  it('keeps every gateway error code distinct', async () => {
    const codes = ['unauthorized', 'device_revoked', 'login_invalid', 'forbidden_origin', 'forbidden_remote', 'tier_required', 'approvals_disabled', 'quiet_hours', 'invalid_params', 'payload_too_large', 'rate_limited']
    for (const code of codes) {
      const { transport } = harness(() => errResult(code, code === 'unauthorized' ? 401 : 400))
      await expect(transport.rpc('session.list')).rejects.toMatchObject({ code, message: `denied: ${code}` })
    }
  })

  it('maps a bare HTTP failure by status', async () => {
    const { transport } = harness(() => jsonResponse(null, 429))
    await expect(transport.rpc('session.list')).rejects.toMatchObject({ code: 'rate_limited', status: 429 })
  })

  it('reports an unreachable host as a network error', async () => {
    const { transport } = harness(() => { throw new Error('offline') })
    const failure = await transport.rpc('session.list').catch((reason: unknown) => reason)
    expect(failure).toBeInstanceOf(RemoteCallError)
    expect(failure).toMatchObject({ code: 'network', status: 0 })
  })

  it('derives a code from an HTTP status when no envelope came back', () => {
    expect(codeForStatus(401)).toBe('unauthorized')
    expect(codeForStatus(403)).toBe('forbidden_remote')
    expect(codeForStatus(413)).toBe('payload_too_large')
    expect(codeForStatus(429)).toBe('rate_limited')
    expect(codeForStatus(500)).toBe('network')
  })
})

describe('remoteTransport pairing and session', () => {
  it('posts the pairing request and reports the state', async () => {
    const { transport, calls } = harness(() => jsonResponse({ state: 'pending' }, 202))
    const paired = await transport.pair({ code: 'K7QM-4XPD', name: 'Pixel 8', kind: 'phone', platform: 'Android, Chrome' })
    expect(paired).toEqual({ state: 'pending' })
    expect(calls[0].url).toBe('/api/pair')
    expect(calls[0].init.method).toBe('POST')
    expect(JSON.parse(calls[0].init.body ?? '{}')).toEqual({ code: 'K7QM-4XPD', name: 'Pixel 8', kind: 'phone', platform: 'Android, Chrome' })
  })

  it('polls pairing with a GET and normalizes the answer', async () => {
    const { transport, calls } = harness(() => jsonResponse({ state: 'approved' }))
    expect(await transport.pairStatus()).toBe('approved')
    expect(calls[0].url).toBe('/api/pair')
    expect(calls[0].init.method).toBe('GET')
    expect(calls[0].init.credentials).toBe('same-origin')
  })

  it('accepts a bare state string and treats anything odd as pending', async () => {
    const bare = harness(() => jsonResponse('expired'))
    expect(await bare.transport.pairStatus()).toBe('expired')
    const odd = harness(() => jsonResponse({ state: 'whatever' }))
    expect(await odd.transport.pairStatus()).toBe('pending')
  })

  it('reads /api/me', async () => {
    const me = { protocolVersion: 1, device: { id: 'd1', name: 'Pixel 8', tier: 'chat' }, host: { name: 'Work PC' }, approvalsFromRemote: false, quietHoursActive: true }
    const { transport, calls } = harness(() => jsonResponse(me))
    expect(await transport.me()).toEqual(me)
    expect(calls[0].url).toBe('/api/me')
    expect(calls[0].init.method).toBe('GET')
  })

  it('learns the active method from a refused /api/me', async () => {
    const refusedMe = jsonResponse(
      { v: 1, id: '', ok: false, method: 'native', error: { code: 'unauthorized', message: 'Pair this device with the computer first.' } },
      401,
    )
    const { transport } = harness(() => refusedMe)
    const failure = await transport.me().catch((reason: unknown) => reason)
    expect(failure).toBeInstanceOf(RemoteCallError)
    expect(failure).toMatchObject({ code: 'unauthorized', status: 401, method: 'native' })
  })

  it('leaves method unset when a refusal does not carry one', async () => {
    const { transport } = harness(() => errResult('unauthorized', 401))
    const failure = await transport.rpc('session.list').catch((reason: unknown) => reason)
    expect(failure).toBeInstanceOf(RemoteCallError)
    expect((failure as RemoteCallError).method).toBeUndefined()
  })

  it('signs out, clears the cursor and refuses later calls', async () => {
    const storage = new FakeStorage()
    storage.setItem(CURSOR_STORAGE_KEY, '900')
    const { transport, calls } = harness(() => okResult({ signedOut: true }), { storage })
    await transport.logout()
    expect(calls[0].url).toBe('/api/logout')
    expect(calls[0].init.method).toBe('POST')
    expect(transport.signedOut()).toBe(true)
    expect(transport.connectionStatus()).toBe('signed_out')
    expect(transport.getCursor()).toBe(0)
    await expect(transport.rpc('session.list')).rejects.toMatchObject({ code: 'device_revoked' })
  })

  it('does not treat a failed pairing request as a sign-out', async () => {
    const { transport } = harness(() => errResult('pairing_invalid', 401))
    await expect(transport.pair({ code: 'WRNG-0000', name: 'Pixel', kind: 'phone', platform: 'Android' })).rejects.toMatchObject({ code: 'pairing_invalid' })
    expect(transport.signedOut()).toBe(false)
  })

  it('does not sign out on a not-paired /api/me, and recovers after pairing', async () => {
    const me = { protocolVersion: 1, device: { id: 'd1', name: 'Pixel 8', tier: 'chat' }, host: { name: 'Work PC' }, approvalsFromRemote: false, quietHoursActive: false, method: 'tailscale' }
    let paired = false
    const { transport } = harness((url) => {
      if (url === '/api/me') return paired ? jsonResponse(me) : errResult('unauthorized', 401)
      if (url === '/api/pair') { paired = true; return jsonResponse({ state: 'pending' }, 202) }
      return okResult(null)
    })
    // The "who am I" probe answers 401 on a device that has never paired. That
    // must not latch the transport into a permanent signed-out state.
    await expect(transport.me()).rejects.toMatchObject({ code: 'unauthorized' })
    expect(transport.signedOut()).toBe(false)
    await transport.pair({ code: 'K7QM4XPD', name: 'Pixel 8', kind: 'phone', platform: 'Android' })
    expect(transport.signedOut()).toBe(false)
    expect(await transport.me()).toMatchObject({ device: { id: 'd1' } })
  })

  it('never signs out on a forbidden_origin refusal', async () => {
    const { transport } = harness(() => errResult('forbidden_origin', 403))
    await expect(transport.rpc('session.list')).rejects.toMatchObject({ code: 'forbidden_origin' })
    expect(transport.signedOut()).toBe(false)
  })

  it('recovers from a signed-out latch once a cookie-free route succeeds again', async () => {
    let revoked = true
    const { transport } = harness((url) => {
      if (url === '/api/rpc') return revoked ? errResult('unauthorized', 401) : okResult({ sessions: [] })
      if (url === '/api/login') { revoked = false; return jsonResponse({ state: 'approved' }) }
      return okResult(null)
    })
    await expect(transport.rpc('session.list')).rejects.toMatchObject({ code: 'unauthorized' })
    expect(transport.signedOut()).toBe(true)
    // A signed-in-again sign-in clears the latch, so the device is usable.
    await transport.login({ username: 'owner', password: 'secret', name: 'Pixel 8', kind: 'phone', platform: 'Android' })
    expect(transport.signedOut()).toBe(false)
    await expect(transport.rpc('session.list')).resolves.toEqual({ sessions: [] })
  })
})

describe('remoteTransport Native sign-in', () => {
  const input = { username: 'owner', password: 'correct horse', name: 'Pixel 8', kind: 'phone' as const, platform: 'Android, Chrome' }

  it('posts the sign-in request and reports an approved device', async () => {
    const { transport, calls } = harness(() => jsonResponse({ state: 'approved' }))
    expect(await transport.login(input)).toEqual({ state: 'approved' })
    expect(calls[0].url).toBe('/api/login')
    expect(calls[0].init.method).toBe('POST')
    expect(calls[0].init.credentials).toBe('same-origin')
    expect(JSON.parse(calls[0].init.body ?? '{}')).toEqual(input)
  })

  it('normalizes a pending answer', async () => {
    const { transport } = harness(() => jsonResponse({ state: 'pending' }, 202))
    expect(await transport.login(input)).toEqual({ state: 'pending' })
  })

  it('keeps a refused sign-in as login_invalid and does not sign the device out', async () => {
    const { transport } = harness(() => errResult('login_invalid', 401))
    await expect(transport.login(input)).rejects.toMatchObject({ code: 'login_invalid', status: 401 })
    expect(transport.signedOut()).toBe(false)
  })

  it('maps a rate-limited sign-in to rate_limited', async () => {
    const { transport } = harness(() => jsonResponse(null, 429))
    await expect(transport.login(input)).rejects.toMatchObject({ code: 'rate_limited', status: 429 })
  })
})

describe('remoteTransport events', () => {
  it('opens /api/events and sends the stored cursor first', () => {
    const storage = new FakeStorage()
    storage.setItem(CURSOR_STORAGE_KEY, '42')
    const { transport, sockets } = harness(() => okResult(null), { storage })
    const statuses: string[] = []
    transport.events(() => undefined, (status) => statuses.push(status))

    expect(sockets).toHaveLength(1)
    expect(sockets[0].url).toBe('wss://work-pc.example-tailnet.ts.net/api/events')
    sockets[0].open()
    expect(JSON.parse(sockets[0].sent[0])).toEqual({ v: 1, afterSequence: 42 })
    expect(statuses).toEqual(['connecting', 'online'])
  })

  it('ignores duplicate sequences and persists the highest one', () => {
    const storage = new FakeStorage()
    const { transport, sockets } = harness(() => okResult(null), { storage })
    const events: Array<Record<string, unknown>> = []
    transport.events((event) => events.push(event as Record<string, unknown>), () => undefined)
    sockets[0].open()

    sockets[0].message({ v: 1, sequence: 5, type: 'session.changed' })
    sockets[0].message({ v: 1, sequence: 5, type: 'session.changed' })
    sockets[0].message({ v: 1, sequence: 6, type: 'message.completed' })
    sockets[0].message({ v: 1, sequence: 4, type: 'agent.changed' })

    expect(events.map((event) => event.sequence)).toEqual([5, 6])
    expect(storage.getItem(CURSOR_STORAGE_KEY)).toBe('6')
    expect(transport.getCursor()).toBe(6)
  })

  it('keeps malformed frames away from the handler', () => {
    const { transport, sockets } = harness(() => okResult(null))
    const handler = vi.fn()
    transport.events(handler, () => undefined)
    sockets[0].open()
    sockets[0].message('not json')
    sockets[0].message({ v: 1, noType: true })
    expect(handler).not.toHaveBeenCalled()
  })

  it('applies a snapshot cursor after a resync', () => {
    const { transport } = harness(() => okResult(null))
    transport.setCursor(1234)
    expect(transport.getCursor()).toBe(1234)
    transport.setCursor(Number.NaN)
    expect(transport.getCursor()).toBe(0)
  })

  it('grows the backoff from 1 s and caps it at 30 s', () => {
    expect(backoffDelay(0, () => 0)).toBe(1000)
    expect(backoffDelay(1, () => 0)).toBe(2000)
    expect(backoffDelay(4, () => 0)).toBe(16000)
    expect(backoffDelay(5, () => 0)).toBe(BACKOFF_CAP_MS)
    expect(backoffDelay(20, () => 1)).toBe(BACKOFF_CAP_MS)
  })

  it('schedules the first reconnect at one second and waits longer after that', () => {
    vi.useFakeTimers()
    const { transport, sockets } = harness(() => okResult(null))
    const statuses: string[] = []
    transport.events(() => undefined, (status) => statuses.push(status))

    sockets[0].open()
    sockets[0].fail()
    expect(statuses.at(-1)).toBe('reconnecting')

    vi.advanceTimersByTime(999)
    expect(sockets).toHaveLength(1)
    vi.advanceTimersByTime(1)
    expect(sockets).toHaveLength(2)

    sockets[1].fail()
    vi.advanceTimersByTime(1999)
    expect(sockets).toHaveLength(2)
    vi.advanceTimersByTime(1)
    expect(sockets).toHaveLength(3)
  })

  it('resets the backoff after the socket has been healthy for 30 s', () => {
    vi.useFakeTimers()
    const { transport, sockets } = harness(() => okResult(null))
    transport.events(() => undefined, () => undefined)

    sockets[0].open()
    sockets[0].fail()
    vi.advanceTimersByTime(1000)
    expect(sockets).toHaveLength(2)

    sockets[1].open()
    vi.advanceTimersByTime(30_000)
    sockets[1].fail()

    // A healthy socket resets the attempt, so the next wait is 1 s again.
    vi.advanceTimersByTime(999)
    expect(sockets).toHaveLength(2)
    vi.advanceTimersByTime(1)
    expect(sockets).toHaveLength(3)
  })

  it('calls onResync for a replay gap and for replayAvailable:false', () => {
    const onResync = vi.fn()
    const { transport, sockets } = harness(() => okResult(null), { onResync })
    transport.events(() => undefined, () => undefined)
    sockets[0].open()

    sockets[0].message({ v: 1, sequence: 7, type: 'messages.completed' })
    sockets[0].message({ v: 1, type: 'replay.gap' })
    expect(onResync).toHaveBeenCalledTimes(1)

    sockets[0].message({ v: 1, replayAvailable: false, earliestSequence: 3 })
    expect(onResync).toHaveBeenCalledTimes(2)
  })

  it('resyncs on the real gap frame, whose sequence of 0 is older than any cursor', () => {
    const onResync = vi.fn()
    const events: string[] = []
    const { transport, sockets } = harness(() => okResult(null), { onResync })
    transport.events((event) => events.push(event.type), () => undefined)
    sockets[0].open()

    // Any device with history has a cursor past zero.
    sockets[0].message({ v: 1, sequence: 7, type: 'messages.completed' })
    expect(events).toEqual(['messages.completed'])

    // The gateway's own frame shape (crates/retinue-daemon/src/remote/web.rs, `replay_gap`).
    sockets[0].message({ v: 1, eventId: 'gap', sequence: 0, type: 'replay.gap', payload: { replayAvailable: false } })
    expect(onResync).toHaveBeenCalledTimes(1)
    // The gap is not a transcript event and must not reach the app.
    expect(events).toEqual(['messages.completed'])
  })

  it('goes to signed_out on an unauthorized call and stops reconnecting', async () => {
    vi.useFakeTimers()
    const { transport, sockets } = harness(() => errResult('unauthorized', 401))
    const statuses: string[] = []
    transport.events(() => undefined, (status) => statuses.push(status))
    sockets[0].open()

    await expect(transport.rpc('app.snapshot')).rejects.toMatchObject({ code: 'unauthorized' })
    expect(statuses.at(-1)).toBe('signed_out')
    expect(sockets[0].closed).toBe(true)

    vi.advanceTimersByTime(120_000)
    expect(sockets).toHaveLength(1)
  })

  it('pauses on a hidden page and reconnects when it becomes visible', () => {
    vi.useFakeTimers()
    const visibility = fakeVisibility(true)
    const { transport, sockets } = harness(() => okResult(null), { visibility })
    const statuses: string[] = []
    transport.events(() => undefined, (status) => statuses.push(status))

    expect(sockets).toHaveLength(0)
    expect(statuses.at(-1)).toBe('offline')

    visibility.hidden = false
    visibility.fire('visibilitychange')
    expect(sockets).toHaveLength(1)

    visibility.hidden = true
    visibility.fire('visibilitychange')
    expect(sockets[0].closed).toBe(true)
    vi.advanceTimersByTime(120_000)
    expect(sockets).toHaveLength(1)
  })

  it('stops the socket when the last listener unsubscribes', () => {
    const { transport, sockets } = harness(() => okResult(null))
    const stop = transport.events(() => undefined, () => undefined)
    sockets[0].open()
    stop()
    expect(sockets[0].closed).toBe(true)
  })
})

describe('backoff shape', () => {
  it('never returns less than the base or more than the cap', () => {
    for (let attempt = 0; attempt < 12; attempt++) {
      expect(backoffDelay(attempt, () => 0)).toBeGreaterThanOrEqual(1000)
      expect(backoffDelay(attempt, () => 1)).toBeLessThanOrEqual(BACKOFF_CAP_MS)
    }
  })

  it('is non-decreasing with the attempt count', () => {
    let previous = 0
    for (let attempt = 0; attempt < 8; attempt++) {
      const delay = backoffDelay(attempt, () => 0)
      expect(delay).toBeGreaterThanOrEqual(previous)
      previous = delay
    }
  })
})

describe('early probe during backoff (29 December 2026, T3 PR 64147)', () => {
  const pingUp = () => jsonResponse({ ok: true, app: 'retinue' })

  it('reconnects during a backoff wait as soon as the cheap ping answers', async () => {
    vi.useFakeTimers()
    const { transport, sockets, calls } = harness((url) => (url === '/api/ping' ? pingUp() : okResult(null)))
    transport.events(() => undefined, () => undefined)
    sockets[0].open()
    sockets[0].fail()
    await vi.advanceTimersByTimeAsync(1000)
    expect(sockets).toHaveLength(2)
    sockets[1].open()
    sockets[1].fail()
    // The second wait is 2 s; the ping answers at about 1 s, so the socket returns early.
    await vi.advanceTimersByTimeAsync(1000)
    expect(calls.some((call) => call.url === '/api/ping')).toBe(true)
    expect(sockets).toHaveLength(3)
    // The cancelled backoff timer does not open a fourth socket later.
    await vi.advanceTimersByTimeAsync(3000)
    expect(sockets).toHaveLength(3)
  })

  it('keeps the backoff when the ping is refused as a sign-in', async () => {
    vi.useFakeTimers()
    const { transport, sockets } = harness((url) => (url === '/api/ping' ? jsonResponse({ ok: false }, 401) : okResult(null)))
    transport.events(() => undefined, () => undefined)
    sockets[0].open()
    sockets[0].fail()
    await vi.advanceTimersByTimeAsync(1000)
    expect(sockets).toHaveLength(2)
    sockets[1].open()
    sockets[1].fail()
    await vi.advanceTimersByTimeAsync(1300)
    expect(sockets).toHaveLength(2)
    await vi.advanceTimersByTimeAsync(700)
    expect(sockets).toHaveLength(3)
  })

  it('stops probing while the page is hidden', async () => {
    vi.useFakeTimers()
    const visibility = fakeVisibility(false)
    const { transport, sockets, calls } = harness((url) => (url === '/api/ping' ? pingUp() : okResult(null)), { visibility })
    transport.events(() => undefined, () => undefined)
    sockets[0].open()
    sockets[0].fail()
    visibility.hidden = true
    visibility.fire('visibilitychange')
    await vi.advanceTimersByTimeAsync(120_000)
    expect(calls.filter((call) => call.url === '/api/ping')).toHaveLength(0)
    expect(sockets).toHaveLength(1)
  })

  it('stops probing while the device is offline', async () => {
    vi.useFakeTimers()
    let online = true
    const { transport, sockets, calls } = harness((url) => (url === '/api/ping' ? pingUp() : okResult(null)), { online: () => online })
    transport.events(() => undefined, () => undefined)
    sockets[0].open()
    sockets[0].fail()
    online = false
    vi.setSystemTime(Date.now() + 0)
    await vi.advanceTimersByTimeAsync(1300)
    // The scheduled probe runs once, sees the device is offline and does not fetch;
    // a fresh wait scheduled while offline does not probe at all.
    expect(calls.filter((call) => call.url === '/api/ping')).toHaveLength(0)
  })

  it('caps early probes to the first minute after a loss, then only normal backoff, and restarts on a wake', async () => {
    vi.useFakeTimers()
    const visibility = fakeVisibility(false)
    const sockets: FakeSocket[] = []
    let pings = 0
    let autoFail = false
    // A host that is not answering the ping yet, and sockets that fail at once.
    const transport = createRemoteTransport({
      fetch: async (url) => {
        if (url === EARLY_PROBE_PATH) {
          pings += 1
          return jsonResponse({ ok: false }, 503)
        }
        return okResult(null)
      },
      socket: (url) => {
        const socket = new FakeSocket(url)
        sockets.push(socket)
        if (autoFail) queueMicrotask(() => socket.fail())
        return socket
      },
      storage: new FakeStorage(),
      visibility,
      location: { protocol: 'https:', host: 'work-pc.example-tailnet.ts.net' },
      random: () => 0,
    })
    transport.events(() => undefined, () => undefined)
    sockets[0]!.open()
    sockets[0]!.fail()
    autoFail = true
    await vi.advanceTimersByTimeAsync(30_000)
    expect(pings).toBeGreaterThan(5)
    await vi.advanceTimersByTimeAsync(32_000) // 62 s after the loss
    const atClose = pings
    expect(atClose).toBeGreaterThan(10)
    const socketsAtClose = sockets.length
    await vi.advanceTimersByTimeAsync(180_000)
    expect(pings, 'no early probes after the first minute').toBe(atClose)
    expect(sockets.length, 'the normal backoff still retries').toBeGreaterThan(socketsAtClose)
    // Waking the page opens a fresh window.
    await vi.advanceTimersByTimeAsync(0)
    visibility.hidden = false
    visibility.fire('visibilitychange')
    await vi.advanceTimersByTimeAsync(5_000)
    expect(pings, 'probes resume after a wake').toBeGreaterThan(atClose)
    transport.dispose()
  })
})
