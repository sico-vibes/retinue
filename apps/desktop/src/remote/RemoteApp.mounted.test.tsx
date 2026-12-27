// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { RemoteDeviceApi } from './deviceApi'
import type { RemoteMe, RemotePairState } from './remoteTransport'

const agents = [
  { id: 'a1', name: 'Atlas', role: 'CTO', color: 'violet', runtimeId: 'rt' },
  { id: 'a2', name: 'Pixel', role: 'Designer', color: 'mint', runtimeId: 'rt' },
]
const sessions = [
  { id: 's1', agentId: 'a1', runtimeId: 'rt', state: 'waiting_permission', updatedAt: '2026-10-15T10:00:00Z', messages: [{ id: 'm1', role: 'user', content: 'Fix the parser' }, { id: 'm2', role: 'assistant', content: 'On it. **Found** the bug.' }] },
  { id: 's2', agentId: 'a2', runtimeId: 'rt', state: 'idle', updatedAt: '2026-10-15T09:00:00Z', messages: [] },
  // An older conversation with Pixel that arrives without its messages.
  { id: 's3', agentId: 'a2', runtimeId: 'rt', state: 'idle', title: 'Logo ideas', updatedAt: '2026-10-14T09:00:00Z' },
]
const permissions = [{ id: 'p1', sessionId: 's1', runtimeId: 'rt', status: 'pending', kind: 'command', title: 'Run npm test', choices: ['allow', 'deny'] }]
const h = vi.hoisted(() => ({
  rpc: vi.fn(),
  fetchSnapshot: vi.fn(),
  listenForDaemonEvents: vi.fn(),
}))
const defaultSnapshot = () => ({ agents, sessions, runtimes: [{ id: 'rt', provider: 'codex', status: 'ready' }], permissions })
vi.mock('../tauri', () => ({
  rpc: h.rpc,
  fetchSnapshot: () => h.fetchSnapshot(),
  listenForDaemonEvents: (handler: (event: { type: string }) => void) => h.listenForDaemonEvents(handler),
  previewMode: false,
  inDesktop: false,
}))
vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: () => <span /> }))
import { connectProblem, loginProblem, RemoteApp, signedOutMethod } from './RemoteApp'

const refused = (code: string, method?: string) => Object.assign(new Error(code), { code }, method ? { method } : {})
const meFor = (tier: RemoteMe['device']['tier'], extra: Partial<RemoteMe> = {}): RemoteMe => ({ protocolVersion: 1, device: { id: 'd1', name: 'Pixel 8', tier }, host: { name: 'Work PC' }, approvalsFromRemote: false, quietHoursActive: false, method: 'tailscale', ...extra })

function fakeDevice(start: RemoteMe | 'unpaired' | 'revoked', pairStates: RemotePairState[] = ['pending', 'approved'], method?: 'native') {
  let current = start
  const states = [...pairStates]
  const pairCalls: unknown[] = []
  const loginCalls: { password: string }[] = []
  const api = {
    pairCalls,
    loginCalls,
    me: vi.fn(async () => {
      if (current === 'unpaired') throw refused('unauthorized', method)
      if (current === 'revoked') throw refused('device_revoked', method)
      return current
    }),
    pair: vi.fn(async (input: unknown) => { pairCalls.push(input); return { state: 'pending' as const } }),
    login: vi.fn(async (input: { password: string }) => {
      if (input.password !== 'right-password') throw refused('login_invalid')
      loginCalls.push(input); pairCalls.push(input)
      return { state: 'pending' as const }
    }),
    pairStatus: vi.fn(async () => {
      // Nothing is waiting for the owner until this device submits a code.
      if (pairCalls.length === 0) return 'expired' as const
      const state = states.length > 1 ? states.shift()! : states[0] ?? 'expired'
      if (state === 'approved') current = meFor('chat')
      return state
    }),
    logout: vi.fn(async () => { current = 'unpaired' }),
    onConnection: (handler: (status: 'online') => void) => { handler('online'); return () => undefined },
  }
  return api
}

let root: Root | null = null
let host: HTMLDivElement | null = null
const flush = async (ms = 60) => { await act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)) }) }

beforeEach(() => {
  ;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  localStorage.clear()
  vi.restoreAllMocks()
  media(390, false)
  h.rpc.mockReset()
  h.rpc.mockResolvedValue({})
  h.fetchSnapshot.mockReset()
  h.fetchSnapshot.mockImplementation(() => Promise.resolve(defaultSnapshot()))
  h.listenForDaemonEvents.mockReset()
  h.listenForDaemonEvents.mockImplementation(() => Promise.resolve(() => undefined))
})
afterEach(() => { if (root) act(() => root?.unmount()); host?.remove(); root = null; host = null })

async function mount(device: RemoteDeviceApi) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root!.render(<RemoteApp device={device} pollMs={20} />) })
  await flush()
  return host
}
function type(view: HTMLElement, selector: string, value: string, index = 0) {
  const input = view.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(selector)[index]!
  const proto = input instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype
  act(() => {
    Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

describe('RemoteApp', () => {
  it('pairs: formats the code, waits for the owner, then lists the employees', async () => {
    const device = fakeDevice('unpaired', ['pending', 'pending', 'pending', 'pending', 'pending', 'pending', 'approved'])
    const view = await mount(device)
    expect(view.querySelector('.rm-ribbon')).toBeNull()
    const connect = view.querySelector<HTMLButtonElement>('.rm-primary')!
    expect(connect.disabled).toBe(true)
    type(view, '.rm-connect input', 'k7qm4xpd', 0)
    expect((view.querySelector('.rm-code') as HTMLInputElement).value).toBe('K7QM-4XPD')
    type(view, '.rm-connect input', 'Pixel 8', 1)
    await act(async () => { connect.click() })
    await flush()
    expect(device.pairCalls[0]).toMatchObject({ code: 'K7QM4XPD', name: 'Pixel 8' })
    expect(view.querySelector('.rm-waiting')?.textContent).toContain('Approve on your computer')
    const pairedBy = Date.now() + 3000
    while (!view.querySelector('.rm-host') && Date.now() < pairedBy) await flush(50)
    expect(view.querySelector('.rm-host')?.textContent).toContain('Work PC')
    expect(view.querySelector('.rm-need')?.textContent).toContain('1 needs you')
    const rows = [...view.querySelectorAll('.rm-bot')]
    expect(rows.map((row) => row.querySelector('strong')?.textContent)).toEqual(['Atlas', 'Pixel'])
    expect(rows[1]?.querySelector('small')?.textContent).toBe('Free')
  })

  it('goes back to the code screen when the owner declines', async () => {
    const view = await mount(fakeDevice('unpaired', ['rejected']))
    type(view, '.rm-connect input', 'K7QM4XPD', 0)
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-primary')!.click() })
    await flush(120)
    expect(view.querySelector('.rm-notice')?.textContent).toContain('declined')
  })

  it('keeps waiting and never re-submits when the approval poll fails', async () => {
    const device = {
      me: vi.fn(async () => { throw refused('unauthorized') }),
      pair: vi.fn(async () => ({ state: 'pending' as const })),
      // The poll always fails (offline, forbidden origin, a blip): the phone
      // must sit on "Approve on your computer", not fall back or re-submit.
      pairStatus: vi.fn(async () => { throw refused('network') }),
      login: vi.fn(),
      logout: vi.fn(async () => undefined),
      onConnection: (handler: (status: 'online') => void) => { handler('online'); return () => undefined },
    }
    const view = await mount(device as unknown as RemoteDeviceApi)
    type(view, '.rm-connect input', 'K7QM4XPD', 0)
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-primary')!.click() })
    await flush()
    expect(device.pair).toHaveBeenCalledTimes(1)
    expect(view.querySelector('.rm-waiting')?.textContent).toContain('Approve on your computer')
    await flush(200)
    expect(device.pair).toHaveBeenCalledTimes(1)
    expect(view.querySelector('.rm-waiting')).not.toBeNull()
    expect(view.querySelector('.rm-connect h1')?.textContent).toBe('Approve on your computer')
  })

  it('reloads straight into the waiting screen without re-submitting the code', async () => {
    const device = {
      // A paired-but-pending device whose cookie the host has not handed over
      // yet: the reload finds the request still pending.
      me: vi.fn(async () => { throw refused('unauthorized') }),
      pair: vi.fn(async () => ({ state: 'pending' as const })),
      pairStatus: vi.fn(async () => 'pending' as const),
      login: vi.fn(),
      logout: vi.fn(async () => undefined),
      onConnection: (handler: (status: 'online') => void) => { handler('online'); return () => undefined },
    }
    const view = await mount(device as unknown as RemoteDeviceApi)
    expect(view.querySelector('.rm-waiting')?.textContent).toContain('Approve on your computer')
    expect(device.pair).not.toHaveBeenCalled()
    await flush(100)
    expect(device.pair).not.toHaveBeenCalled()
  })

  it('explains an origin refusal instead of asking for a new code', async () => {
    const device = {
      me: vi.fn(async () => { throw refused('forbidden_origin') }),
      pair: vi.fn(),
      pairStatus: vi.fn(async () => 'expired' as const),
      login: vi.fn(),
      logout: vi.fn(async () => undefined),
      onConnection: (handler: (status: 'online') => void) => { handler('online'); return () => undefined },
    }
    const view = await mount(device as unknown as RemoteDeviceApi)
    expect(view.querySelector('.rm-notice')?.textContent).toContain('opened from the address shown on the computer')
    expect(view.querySelector('.rm-connect h1')?.textContent).toBe('Connect to your computer')
  })

  it('words a refused sign-in, code or poll by the gateway code', () => {
    expect(connectProblem(refused('pairing_invalid'))).toBe('That code did not work. Check it, or show a new one on the computer.')
    expect(connectProblem(refused('forbidden_origin'))).toContain('opened from the address shown on the computer')
    expect(connectProblem(refused('rate_limited'))).toContain('Too many tries')
    expect(connectProblem(refused('network'))).toContain('Could not reach the computer')
    expect(connectProblem(new Error('The host said no.'))).toBe('The host said no.')
    expect(loginProblem(refused('forbidden_origin'))).toContain('opened from the address shown on the computer')
  })

  it('a removed device lands on the code screen with an explanation', async () => {
    const view = await mount(fakeDevice('revoked'))
    expect(view.querySelector('.rm-notice')?.textContent).toContain('removed on the computer')
  })

  it('Direct: signs in with a username and password, waits for approval, then lists the employees', async () => {
    const device = fakeDevice('unpaired', ['pending', 'pending', 'pending', 'pending', 'approved'], 'native')
    const view = await mount(device)
    expect(view.textContent).toContain('Sign in to your computer')
    expect(view.querySelector('.rm-code')).toBeNull()
    const submit = view.querySelector<HTMLButtonElement>('.rm-primary')!
    expect(submit.disabled).toBe(true)
    type(view, 'input[name="username"]', 'owner')
    type(view, 'input[name="password"]', 'wrong')
    await act(async () => { submit.click() })
    await flush()
    expect(view.querySelector('.rm-notice')?.textContent).toBe('That username or password is not right.')
    expect((view.querySelector('input[name="password"]') as HTMLInputElement).value).toBe('')
    type(view, 'input[name="password"]', 'right-password')
    type(view, '.rm-form input', 'Pixel 8', 2)
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-primary')!.click() })
    await flush()
    expect(device.loginCalls[0]).toMatchObject({ username: 'owner', name: 'Pixel 8' })
    expect(view.querySelector('.rm-waiting')?.textContent).toContain('Back to sign in')
    await flush(400)
    expect(view.querySelector('.rm-host')?.textContent).toContain('Work PC')
  })

  it('Direct: the password can be shown, and a removed device is asked to sign in again', async () => {
    const view = await mount(fakeDevice('revoked', ['expired'], 'native'))
    expect(view.querySelector('.rm-notice')?.textContent).toContain('Sign in again')
    const toggle = view.querySelector<HTMLButtonElement>('.rm-password button')!
    expect((view.querySelector('input[name="password"]') as HTMLInputElement).type).toBe('password')
    act(() => toggle.click())
    expect((view.querySelector('input[name="password"]') as HTMLInputElement).type).toBe('text')
    expect(toggle.getAttribute('aria-label')).toBe('Hide password')
  })

  it('chooses sign-in or pairing from the refusal, or else from the address', () => {
    expect(signedOutMethod(refused('unauthorized', 'native'), 'host.example.ts.net')).toBe('native')
    expect(signedOutMethod(refused('unauthorized', 'tailscale'), '203.0.113.7')).toBe('tailscale')
    expect(signedOutMethod(refused('unauthorized'), 'work-pc.tail1234.ts.net')).toBe('tailscale')
    expect(signedOutMethod(refused('unauthorized'), 'localhost')).toBe('tailscale')
    expect(signedOutMethod(refused('unauthorized'), '203.0.113.7')).toBe('native')
    expect(signedOutMethod(refused('unauthorized'), 'home.example.org')).toBe('native')
    expect(loginProblem(refused('rate_limited'))).toContain('paused')
  })

  it('view only: strips Markdown, disables sending and cannot approve', async () => {
    const view = await mount(fakeDevice(meFor('viewer')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[0]!.click() })
    expect(view.querySelector('.rm-log')?.textContent).toContain('On it. Found the bug.')
    expect(view.querySelector('.rm-log')?.textContent).not.toContain('**')
    expect(view.querySelector<HTMLTextAreaElement>('.rm-composer textarea')?.disabled).toBe(true)
    expect(view.querySelector('.rm-approval.locked')?.textContent).toContain('can’t approve')
  })

  it('a refused send keeps the draft and says why', async () => {
    h.rpc.mockRejectedValue(refused('quiet_hours'))
    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[1]!.click() })
    type(view, '.rm-composer textarea', 'Ship it')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-send')!.click() })
    await flush()
    expect(h.rpc).toHaveBeenCalledWith('session.prompt', { sessionId: 's2', text: 'Ship it', clientMessageId: expect.stringMatching(/^phone-[a-z0-9-]{8,}$/) })
    expect(view.querySelector('.rm-send-problem')?.textContent).toContain('Quiet hours')
    expect(view.querySelector<HTMLTextAreaElement>('.rm-composer textarea')?.value).toBe('Ship it')
  })

  it('sends the same message under the same id after a lost connection, and keeps it over a reload', async () => {
    h.rpc.mockRejectedValue(refused('network'))
    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[1]!.click() })
    type(view, '.rm-composer textarea', 'Ship it')
    for (let press = 0; press < 2; press += 1) { await act(async () => { view.querySelector<HTMLButtonElement>('.rm-send')!.click() }); await flush() }
    const ids = h.rpc.mock.calls.filter(([method]) => method === 'session.prompt').map(([, params]) => (params as { clientMessageId: string }).clientMessageId)
    expect(ids).toHaveLength(2)
    expect(ids[0]).toBe(ids[1])
    expect(JSON.parse(localStorage.getItem('retinue.remote.drafts') ?? '{}')).toEqual({ s2: 'Ship it' })
    const again = await mount(fakeDevice(meFor('chat')))
    await act(async () => { again.querySelectorAll<HTMLButtonElement>('.rm-bot')[1]!.click() })
    expect(again.querySelector<HTMLTextAreaElement>('.rm-composer textarea')?.value).toBe('Ship it')
    localStorage.removeItem('retinue.remote.drafts')
  })

  it('lists an employee\'s conversations and loads an older one when chosen', async () => {
    h.rpc.mockImplementation(async (method: string, params: { sessionId?: string }) => method === 'session.get' && params.sessionId === 's3'
      ? { id: 's3', agentId: 'a2', runtimeId: 'rt', title: 'Logo ideas', messages: [{ id: 'm9', role: 'assistant', content: 'Three logo sketches.' }] }
      : {})
    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[1]!.click() })
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-list-button')!.click() })
    const rows = [...document.querySelectorAll<HTMLButtonElement>('.rm-convos button')]
    expect(rows.map((row) => row.querySelector('strong')?.textContent)).toEqual(['New conversation', 'Logo ideas'])
    await act(async () => { rows[1]!.click() })
    await flush()
    expect(h.rpc).toHaveBeenCalledWith('session.get', { sessionId: 's3' })
    expect(view.querySelector('.rm-title small')?.textContent).toBe('Logo ideas')
    expect(view.querySelector('.rm-log')?.textContent).toContain('Three logo sketches.')
  })

  it('signs out from the device screen', async () => {
    const device = fakeDevice(meFor('operator', { approvalsFromRemote: true }))
    const view = await mount(device)
    await act(async () => { [...view.querySelectorAll<HTMLButtonElement>('.rm-tabs button')][1]!.click() })
    expect(view.querySelector('.rm-facts')?.textContent).toContain('Allowed')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-danger')!.click() })
    await flush()
    expect(device.logout).toHaveBeenCalled()
    expect(view.querySelector('.rm-connect h1')?.textContent).toBe('Connect to your computer')
  })

  it('re-fetches an older conversation when its updatedAt changes after a refresh (including replay.gap)', async () => {
    const eventHandlers = new Set<(event: { type: string }) => void>()
    h.listenForDaemonEvents.mockImplementation(async (handler: (event: { type: string }) => void) => {
      eventHandlers.add(handler)
      return () => { eventHandlers.delete(handler) }
    })
    let s3UpdatedAt = '2026-10-14T09:00:00Z'
    let s3Messages = [{ id: 'm9', role: 'assistant', content: 'First sketch.' }]
    h.fetchSnapshot.mockImplementation(async () => ({
      agents,
      sessions: [
        sessions[0],
        sessions[1],
        { id: 's3', agentId: 'a2', runtimeId: 'rt', state: 'idle', title: 'Logo ideas', updatedAt: s3UpdatedAt },
      ],
      runtimes: [{ id: 'rt', provider: 'codex', status: 'ready' }],
      permissions,
    }))
    h.rpc.mockImplementation(async (method: string, params: { sessionId?: string }) =>
      method === 'session.get' && params.sessionId === 's3'
        ? { id: 's3', agentId: 'a2', runtimeId: 'rt', title: 'Logo ideas', updatedAt: s3UpdatedAt, messages: s3Messages }
        : {})

    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[1]!.click() })
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-list-button')!.click() })
    const rows = [...document.querySelectorAll<HTMLButtonElement>('.rm-convos button')]
    await act(async () => { rows[1]!.click() })
    await flush()
    expect(view.querySelector('.rm-log')?.textContent).toContain('First sketch.')

    // Update the older conversation on the host and trigger a replay.gap refresh.
    s3UpdatedAt = '2026-10-14T09:05:00Z'
    s3Messages = [
      { id: 'm9', role: 'assistant', content: 'First sketch.' },
      { id: 'm10', role: 'assistant', content: 'Updated sketch after reply.' },
    ]
    await act(async () => { for (const fn of [...eventHandlers]) fn({ type: 'replay.gap' }) })
    await flush(320)
    expect(view.querySelector('.rm-log')?.textContent).toContain('Updated sketch after reply.')
  })

  it('preserves scroll position when prepending Earlier messages instead of jumping to the bottom', async () => {
    const truncatedSession = {
      id: 's1',
      agentId: 'a1',
      runtimeId: 'rt',
      state: 'idle',
      updatedAt: '2026-10-15T10:00:00Z',
      messagesTruncated: true,
      messagesCursor: 'm1',
      messages: [
        { id: 'm1', role: 'user', content: 'Latest question' },
        { id: 'm2', role: 'assistant', content: 'Latest answer' },
      ],
    }
    h.fetchSnapshot.mockResolvedValue({ agents, sessions: [truncatedSession], runtimes: [{ id: 'rt', provider: 'codex', status: 'ready' }], permissions: [] })
    h.rpc.mockImplementation(async (method: string, params: { beforeMessageId?: string }) =>
      method === 'session.get' && params.beforeMessageId === 'm1'
        ? { id: 's1', messagesTruncated: false, messagesCursor: null, messages: [{ id: 'm0', role: 'user', content: 'Earlier question' }] }
        : {})

    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[0]!.click() })
    await flush()

    const log = view.querySelector<HTMLDivElement>('.rm-log')!
    Object.defineProperty(log, 'scrollHeight', { configurable: true, get: () => log.querySelectorAll('.rm-msg').length * 250 })
    log.scrollTop = 20
    const scrollToSpy = vi.spyOn(log, 'scrollTo').mockImplementation(() => undefined)

    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-earlier')!.click() })
    await flush()

    expect(view.querySelector('.rm-log')?.textContent).toContain('Earlier question')
    expect(scrollToSpy).not.toHaveBeenCalled()
    expect(log.scrollTop).toBe(270)
  })

  it('unsubscribes listenForDaemonEvents if unmounted before registration resolves', async () => {
    let resolveListen: ((unsub: () => void) => void) | null = null
    const unsub = vi.fn()
    h.listenForDaemonEvents.mockImplementation(() => new Promise<() => void>((resolve) => { resolveListen = resolve }))

    await mount(fakeDevice(meFor('chat')))
    expect(resolveListen).not.toBeNull()

    // Unmount before listenForDaemonEvents resolves.
    await act(async () => { root?.unmount() })
    root = null
    await act(async () => { resolveListen!(unsub) })
    await flush()
    expect(unsub).toHaveBeenCalledTimes(1)
  })

  it('keeps repeated short optimistic messages like yes visible until a newer saved message arrives', async () => {
    let currentMessages = [
      { id: 'm1', role: 'user', content: 'yes', createdAt: '2026-10-15T10:00:00Z' },
      { id: 'm2', role: 'assistant', content: 'Confirmed.', createdAt: '2026-10-15T10:00:05Z' },
    ]
    const eventHandlers = new Set<(event: { type: string }) => void>()
    h.listenForDaemonEvents.mockImplementation(async (handler: (event: { type: string }) => void) => {
      eventHandlers.add(handler)
      return () => { eventHandlers.delete(handler) }
    })
    h.fetchSnapshot.mockImplementation(async () => ({
      agents,
      sessions: [{ id: 's1', agentId: 'a1', runtimeId: 'rt', state: 'idle', updatedAt: '2026-10-15T10:01:00Z', messages: currentMessages }],
      runtimes: [{ id: 'rt', provider: 'codex', status: 'ready' }],
      permissions: [],
    }))

    const view = await mount(fakeDevice(meFor('chat')))
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-bot')[0]!.click() })
    await flush()

    type(view, '.rm-composer textarea', 'yes')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-send')!.click() })
    await flush()

    // Prior "yes" (m1) must NOT hide the newly sent optimistic "yes".
    const pendingNodes = [...view.querySelectorAll('.rm-msg.pending')]
    expect(pendingNodes.map((node) => node.textContent)).toEqual(['yes'])

    // Once the server saves the new "yes" (m3), the pending bubble gives way and is pruned.
    currentMessages = [
      ...currentMessages,
      { id: 'm3', role: 'user', content: 'yes', createdAt: '2026-10-15T10:02:00Z' },
    ]
    await act(async () => { for (const fn of [...eventHandlers]) fn({ type: 'message.completed' }) })
    await flush(320)
    expect(view.querySelectorAll('.rm-msg.pending')).toHaveLength(0)
    expect([...view.querySelectorAll('.rm-msg.user')].map((node) => node.textContent)).toEqual(['yes', 'yes'])
  })
})

function media(width: number, fine: boolean) {
  const queries = new Map<string, { matches: boolean; listeners: Set<() => void> }>()
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => {
    const entry = { matches: query.includes('min-width') ? width >= 900 : fine, listeners: new Set<() => void>() }
    queries.set(query, entry)
    return { get matches() { return entry.matches }, media: query, onchange: null,
      addEventListener: (_: string, listener: () => void) => entry.listeners.add(listener),
      removeEventListener: (_: string, listener: () => void) => entry.listeners.delete(listener),
      addListener: () => {}, removeListener: () => {}, dispatchEvent: () => true } as unknown as MediaQueryList
  })
  return (query: string, matches: boolean) => act(() => {
    const entry = queries.get(query)!
    entry.matches = matches
    for (const listener of entry.listeners) listener()
  })
}

describe('what an employee needs, on the phone (22 December 2026)', () => {
  const question = { id: 'q1', sessionId: 's2', runtimeId: 'rt', status: 'pending', kind: 'question', title: 'Which logo?', questions: [{ id: 'logo', header: 'Logo', question: 'Which logo do you want?', options: [{ label: 'Round' }, { label: 'Square' }] }] }
  const open = async (view: HTMLElement, name: string) => act(async () => { [...view.querySelectorAll<HTMLButtonElement>('.rm-bot')].find((row) => row.textContent?.includes(name))!.click() })

  it('shows a question on a finished conversation, first in the list, and says where to answer it', async () => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), sessions: sessions.map((session) => session.id === 's1' ? { ...session, state: 'idle' } : session), permissions: [question] }))
    const view = await mount(fakeDevice(meFor('chat')))
    expect(view.querySelector('.rm-bot')?.textContent).toContain('Pixel')
    expect(view.querySelector('.rm-bot')?.textContent).toContain('Needs you · Asked you something')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-need')!.click() })
    const card = view.querySelector('.rm-question')!
    expect(card.textContent).toContain('Pixel asked a question')
    expect(card.textContent).toContain('Which logo do you want?')
    expect(card.textContent).toContain('Answer it on Work PC.')
    expect(card.querySelector('button')).toBeNull()
  })

  it('answers through permission.reply only where the host allows it', async () => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [question] }))
    const view = await mount(fakeDevice(meFor('operator', { approvalsFromRemote: true })))
    await open(view, 'Pixel')
    const send = () => view.querySelector<HTMLButtonElement>('.rm-question .rm-primary')!
    expect(send().disabled).toBe(true)
    await act(async () => { view.querySelectorAll<HTMLButtonElement>('.rm-question [role="radio"]')[1]!.click() })
    await act(async () => { send().click() })
    expect(h.rpc).toHaveBeenCalledWith('permission.reply', { permissionId: 'q1', choice: 'answer', answers: { logo: ['Square'] } })
    act(() => root!.unmount()); root = null; host!.remove()
    const locked = await mount(fakeDevice(meFor('operator')))
    await open(locked, 'Pixel')
    expect(locked.querySelector('.rm-question button')).toBeNull()
    expect(locked.querySelector('.rm-question')?.textContent).toContain('Answering from devices is off on Work PC')
  })

  it('offers no Always on the phone, and says when an answer was not sent', async () => {
    const pending = { id: 'p1', sessionId: 's1', runtimeId: 'rt', status: 'pending', title: 'Run npm test', command: 'npm test', choices: ['allow_once', 'deny'], rememberable: true }
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [pending] }))
    const view = await mount(fakeDevice(meFor('operator', { approvalsFromRemote: true })))
    await open(view, 'Atlas')
    const card = view.querySelector<HTMLElement>('.rm-approval')!
    expect(card.querySelector('.permission-choice-primary')?.textContent).toContain('Allow once')
    expect(card.querySelector('.permission-choice-more')).toBeNull()
    h.rpc.mockRejectedValue(refused('network'))
    await act(async () => { card.querySelector<HTMLButtonElement>('.permission-choice-primary')!.click() })
    await flush()
    expect(h.rpc).toHaveBeenCalledWith('permission.reply', { permissionId: 'p1', choice: 'allow_once' })
    expect(view.querySelector('.rm-send-problem')?.textContent).toContain('Nothing was sent')
  })

  // 24 December 2026 (P1-01): the first card was drawn whatever it was, and answered through a method the computer
  // refuses for a CEO's proposal, so one proposal also hid every approval behind it.
  const proposal = (id: string, kind: string, title: string, payload: object, detail: string | null = null) => ({ id, sessionId: 's1', runtimeId: 'rt', status: 'pending', kind: 'proposal', title, detail, choices: ['approve', 'reject'], proposal: { id, kind, payload } })
  const operator = () => fakeDevice(meFor('operator', { approvalsFromRemote: true }))
  const showing = (cards: object[]) => h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: cards }))

  it('offers the first card the phone can answer, and says which one waits for the computer', async () => {
    const deletion = proposal('c1', 'agent_call', 'Delete the conversation "Old notes" for good', { action: 'session.delete', params: { sessionId: 'x' } })
    showing([deletion, ...permissions])
    const view = await mount(operator())
    await open(view, 'Atlas')
    expect(view.querySelector('.rm-approval:not(.locked)')?.textContent).toContain('Run npm test')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-approval .permission-choice-primary')!.click() })
    expect(h.rpc).toHaveBeenCalledWith('permission.reply', { permissionId: 'p1', choice: 'allow' })
    expect(view.querySelector('.rm-held')?.textContent).toBe('Also waiting on Work PC: Delete the conversation "Old notes" for good')
    act(() => root!.unmount()); root = null; host!.remove()
    showing([deletion])
    const alone = await mount(operator())
    await open(alone, 'Atlas')
    expect(alone.querySelector('.rm-approval.locked')?.textContent).toContain('Atlas proposes: Delete the conversation "Old notes" for good')
    expect(alone.querySelector('.rm-approval.locked')?.textContent).toContain('Decide it on Work PC')
    expect(alone.querySelector('.rm-approval button, .rm-held')).toBeNull()
  })

  // Owner, 26 December 2026: every CEO proposal can be decided on the phone, each with its full text and no editing.
  it('states every kind of proposal in full', async () => {
    const said = async (card: object) => {
      showing([card])
      const view = await mount(operator())
      await open(view, 'Atlas')
      const text = view.querySelector('.rm-approval:not(.locked) .permission-copy > p')?.textContent
      const buttons = [...view.querySelectorAll('.rm-approval .permission-actions button')].map((button) => button.childNodes[0]!.textContent)
      expect(view.querySelector('.rm-approval :is(input, textarea)')).toBeNull()
      act(() => root!.unmount()); root = null; host!.remove()
      return { text, buttons }
    }
    const both = ['Reject', 'Approve']
    expect(await said(proposal('k1', 'playbook', 'Update the CEO’s playbook', { reason: 'Shorter.', text: 'Rule one.\nRule two.' }))).toEqual({ text: 'Shorter.\nThe whole new text:\nRule one.\nRule two.', buttons: both })
    expect(await said(proposal('k2', 'bot', 'Create the bot "Nova"', { name: 'Nova', role: 'Tester', description: 'Tests.', instructions: 'Test it.\nTwice.', provider: 'claude', model: 'opus', approvalMode: 'auto', tags: ['qa', 'web'] }, 'Tester · claude'))).toEqual({
      text: 'Role: Tester\nWhat it is for: Tests.\nCoding agent: Claude Code\nModel: opus\nPermission: Auto-approve\nTags: qa, web\nInstructions:\nTest it.\nTwice.', buttons: both })
    // An update names each field it changes, one this version has no word for included.
    expect(await said(proposal('k3', 'bot', 'Update bot settings', { action: 'update', blob: 'a2', targetName: 'Pixel', name: 'Pixie', model: null, tags: [], future: { a: 1 } }))).toEqual({
      text: 'Employee: Pixel\nNew name: Pixie\nModel: the coding agent’s own\nTags: none\nfuture: {"a":1}', buttons: both })
    expect(await said(proposal('k4', 'profile', 'Change the locked preference "tone"', { op: 'set', category: 'style', key: 'tone', value: 'Plain words.' }, 'style'))).toEqual({ text: 'About: style · tone\nNew value: Plain words.', buttons: both })
    expect(await said(proposal('k5', 'task', 'Open a GitHub issue: Crash', { action: 'issue', title: 'Crash', body: 'It stops.\nEvery time.' }, 'It stops.'))).toEqual({ text: 'Title: Crash\nIt stops.\nEvery time.\nIt is posted to GitHub with the computer’s sign-in, exactly as shown.', buttons: both })
    expect(await said(proposal('k6', 'group', 'Create the group "Web"', { action: 'create', name: 'Web', projectId: 'p', projectName: 'Website', memberIds: ['a1', 'gone'], leadId: 'a1' }))).toEqual({ text: 'Project: Website\nMembers: Atlas (lead), An employee', buttons: both })
    // What needs a choice only the computer offers can be read and turned down here, not approved.
    expect(await said(proposal('k7', 'group', 'Create the group "Web"', { action: 'create', name: 'Web', memberIds: ['a1'] }))).toEqual({ text: 'Members: Atlas\nChoose its project on the computer first. Here you can only reject it.', buttons: ['Reject'] })
  })

  it('goes to the conversation the CEO asked to open, once that is approved', async () => {
    const base = defaultSnapshot()
    const other = { id: 's-other', agentId: 'a2', runtimeId: 'rt', state: 'idle', title: 'Logo', updatedAt: '2026-10-15T11:00:00Z', messages: [{ id: 'mo', role: 'assistant', content: 'Here is the logo.' }] }
    h.fetchSnapshot.mockImplementation(async () => ({ ...base, sessions: [...base.sessions, other], permissions: [proposal('o1', 'task', 'Open a conversation', { action: 'open', conversation: 's-other', title: 'Logo' })] }))
    const view = await mount(operator())
    await open(view, 'Atlas')
    expect(view.querySelector('.rm-approval p')?.textContent).toBe('Conversation: Logo')
    h.rpc.mockImplementation(async (method: string) => method === 'proposal.decide' ? { result: { action: 'open', sessionId: 's-other' } } : {})
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-approval .permission-choice-primary')!.click() })
    await flush()
    expect(view.textContent).toContain('Here is the logo.')
  })

  // Owner, 26 December 2026: the first lines of a waiting edit, the rest behind a tap.
  it('shows the first lines of a waiting edit and the rest on a tap', async () => {
    const change = ['@@ src/till.rs', ' one', '-two', '+2', ...Array.from({ length: 10 }, (_, index) => `+line ${index}`)].join('\n')
    showing([{ ...permissions[0], change }])
    const view = await mount(operator())
    await open(view, 'Atlas')
    const lines = () => [...view.querySelectorAll('.rm-change pre > span')]
    expect(lines().map((line) => line.textContent)).toEqual(['src/till.rs', ' one', '-two', '+2', '+line 0', '+line 1'])
    expect(lines().map((line) => line.className)).toEqual(['diff-head', '', 'diff-removed', 'diff-added', 'diff-added', 'diff-added'])
    const more = view.querySelector<HTMLButtonElement>('.rm-change-more')!
    expect([more.textContent, more.getAttribute('aria-expanded')]).toEqual(['Show 8 more lines', 'false'])
    await act(async () => { more.click() })
    expect(lines()).toHaveLength(14)
    expect(more.textContent).toBe('Show less')
    act(() => root!.unmount()); root = null; host!.remove()
    showing([{ ...permissions[0], change: '@@ a.rs\n-1\n+2' }])
    const short = await mount(operator())
    await open(short, 'Atlas')
    expect(short.querySelector('.rm-change-more')).toBeNull()
  })

  it('offers no approval the computer would refuse during quiet hours, and says where to decide', async () => {
    showing(permissions)
    const view = await mount(fakeDevice(meFor('operator', { approvalsFromRemote: true, quietHoursActive: true })))
    await open(view, 'Atlas')
    expect(view.querySelector('.rm-approval.locked')?.textContent).toContain('Quiet hours are on. Decide it on Work PC.')
    expect(view.querySelector('.rm-approval button')).toBeNull()
  })

  it('decides a CEO card through proposal.decide, with no way to discard the work', async () => {
    const merge = proposal('c2', 'merge', 'Merge "Parser fixes" into main', { branch: 'retinue/parser', baseBranch: 'main', conversation: 's3' }, '3 files changed, +20 −4 · branch retinue/parser')
    showing([merge])
    const view = await mount(operator())
    await open(view, 'Atlas')
    const card = view.querySelector<HTMLElement>('.rm-approval')!
    expect(card.textContent).toContain('3 files changed')
    expect([...card.querySelectorAll('button')].map((button) => button.childNodes[0]!.textContent)).toEqual(['Reject', 'Approve'])
    expect(view.textContent).not.toMatch(/discard/i)
    await act(async () => { card.querySelector<HTMLButtonElement>('.permission-choice-primary')!.click() })
    expect(h.rpc).toHaveBeenLastCalledWith('proposal.decide', { id: 'c2', decision: 'approve' })
    await act(async () => { card.querySelector<HTMLButtonElement>('.permission-choice-secondary')!.click() })
    expect(h.rpc).toHaveBeenLastCalledWith('proposal.decide', { id: 'c2', decision: 'reject' })
    expect(h.rpc.mock.calls.filter(([method]) => method === 'permission.reply')).toEqual([])
  })

  it('says everything a task or a hire card asks for, and only turns down a project without a folder', async () => {
    showing([proposal('c3', 'task', 'Assign a task to Pixel', { bot: 'a2', botName: 'Pixel', project: 'project-id', projectName: 'Website', brief: 'Draw the logo.', doneGoal: 'Two sizes exist.', reportBack: 'The file paths.' }, 'project-id: Draw the logo.')])
    const task = await mount(operator())
    await open(task, 'Atlas')
    expect(task.querySelector('.rm-approval p')?.textContent).toBe('Draw the logo.\nDone when: Two sizes exist.\nReport back: The file paths.\nProject: Website')
    act(() => root!.unmount()); root = null; host!.remove()
    showing([proposal('c5', 'hire', 'Hire Wolfie into Website', { projectName: 'Website', firstTask: 'Read the README.' }, 'Tester · nobody tests yet')])
    const hire = await mount(operator())
    await open(hire, 'Atlas')
    expect(hire.querySelector('.rm-approval p')?.textContent).toBe('Tester · nobody tests yet\nFirst task: Read the README.')
    act(() => root!.unmount()); root = null; host!.remove()
    showing([proposal('c4', 'project', 'Create the project "Shop"', { name: 'Shop', description: 'A shop.', folder: { mode: 'new', path: '' } }, 'A shop.')])
    const project = await mount(operator())
    await open(project, 'Atlas')
    expect(project.querySelector('.rm-approval p')?.textContent).toBe('A shop.\nChoose its folder on the computer first. Here you can only reject it.')
    const answers = [...project.querySelectorAll<HTMLButtonElement>('.rm-approval .permission-actions button')]
    expect(answers.map((button) => button.childNodes[0]!.textContent)).toEqual(['Reject'])
    await act(async () => { answers[0]!.click() })
    expect(h.rpc).toHaveBeenLastCalledWith('proposal.decide', { id: 'c4', decision: 'reject' })
  })

  it('stays in the conversation the owner opened, with what they typed, when a newer one appears', async () => {
    const base = defaultSnapshot()
    const mine = { id: 'p-old', agentId: 'a2', runtimeId: 'rt', state: 'idle', title: 'Logo', updatedAt: '2026-10-15T11:00:00Z', messages: [{ id: 'm1', role: 'assistant', content: 'The old one' }] }
    const newer = { ...mine, id: 'p-new', title: 'Banner', updatedAt: '2026-10-15T12:00:00Z', messages: [{ id: 'm2', role: 'assistant', content: 'The new one' }] }
    let sessions = [mine]
    h.fetchSnapshot.mockImplementation(async () => ({ ...base, sessions, permissions: [] }))
    const handlers = new Set<(event: unknown) => void>()
    h.listenForDaemonEvents.mockImplementation(async (handler: (event: unknown) => void) => { handlers.add(handler); return () => { handlers.delete(handler) } })
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    type(view, '.rm-composer textarea', 'Half a thought')
    sessions = [newer, mine]
    const reads = h.fetchSnapshot.mock.calls.length
    await act(async () => { handlers.forEach((handler) => handler({ sequence: 99, type: 'session.changed', payload: newer })) })
    await flush(400)
    expect(h.fetchSnapshot.mock.calls.length).toBeGreaterThan(reads)
    expect(view.querySelector('.rm-log')?.textContent).toContain('The old one')
    expect(view.querySelector<HTMLTextAreaElement>('.rm-composer textarea')?.value).toBe('Half a thought')
  })

  it('says what a locked request is for', async () => {
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Atlas')
    expect(view.querySelector('.rm-approval.locked')?.textContent).toContain('Run npm test')
  })

  it('shows a placeholder, never "nothing here", until the conversation is read, and offers to read it again', async () => {
    const lazy = [{ id: 's9', agentId: 'a2', runtimeId: 'rt', state: 'working', title: 'Logo', updatedAt: '2026-10-15T11:00:00Z' }]
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), sessions: lazy, permissions: [] }))
    let fail = true
    h.rpc.mockImplementation(async (method: string) => { if (method !== 'session.get') return {}; if (fail) throw refused('network'); return { ...lazy[0], messages: [{ id: 'm9', role: 'assistant', content: 'Here' }] } })
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    expect(view.querySelector('.rm-log')?.textContent).not.toContain('Nothing here yet')
    await flush()
    expect(view.querySelector('.rm-unread')?.textContent).toContain('could not be loaded')
    fail = false
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-unread button')!.click() })
    await flush()
    expect(view.querySelector('.rm-log')?.textContent).toContain('Here')
  })

  it('stops a running turn at the chat level and offers no Stop to a view-only device', async () => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [], sessions: [{ ...sessions[1], state: 'working', workingNote: { turnId: 't', text: 'Running the tests' } }] }))
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    expect(view.querySelector('.rm-working')?.textContent).toContain('Working · Running the tests')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-working button')!.click() })
    expect(h.rpc).toHaveBeenCalledWith('session.cancel', { sessionId: 's2' })
    act(() => root!.unmount()); root = null; host!.remove()
    const viewer = await mount(fakeDevice(meFor('viewer')))
    await open(viewer, 'Pixel')
    expect(viewer.querySelector('.rm-working')).not.toBeNull()
    expect(viewer.querySelector('.rm-working button')).toBeNull()
  })

  it('brings back the start of a conversation it already holds, before it asks the computer for more', async () => {
    const forty = Array.from({ length: 40 }, (_, index) => ({ id: `n${index}`, role: index % 2 ? 'assistant' : 'user', content: `Line ${index}.` }))
    const held = (extra: object) => h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [], sessions: [{ ...sessions[1], messages: forty, ...extra }] }))
    held({})
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    expect(view.querySelectorAll('.rm-msg')).toHaveLength(30)
    const log = view.querySelector<HTMLDivElement>('.rm-log')!
    Object.defineProperty(log, 'scrollHeight', { configurable: true, get: () => log.querySelectorAll('.rm-msg').length * 10 })
    log.scrollTop = 20
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-earlier')!.click() })
    expect(view.querySelector('.rm-log')?.textContent).toContain('Line 0.')
    expect(log.scrollTop).toBe(120)
    expect(view.querySelector('.rm-earlier')).toBeNull()
    expect(h.rpc).not.toHaveBeenCalledWith('session.get', expect.anything())
    act(() => root!.unmount()); root = null; host!.remove()

    // The host cut this one too: the first press shows what is here, the second asks.
    held({ messagesTruncated: true, messagesCursor: 'n0' })
    h.rpc.mockImplementation(async (method: string) => method === 'session.get' ? { id: 's2', messages: [{ id: 'old', role: 'user', content: 'The very first line.' }] } : {})
    const cut = await mount(fakeDevice(meFor('chat')))
    await open(cut, 'Pixel')
    await act(async () => { cut.querySelector<HTMLButtonElement>('.rm-earlier')!.click() })
    expect(cut.querySelectorAll('.rm-msg')).toHaveLength(40)
    expect(h.rpc).not.toHaveBeenCalledWith('session.get', expect.anything())
    await act(async () => { cut.querySelector<HTMLButtonElement>('.rm-earlier')!.click() })
    await flush()
    expect(h.rpc).toHaveBeenCalledWith('session.get', { sessionId: 's2', beforeMessageId: 'n0' })
    expect(cut.querySelector('.rm-log')?.textContent).toContain('The very first line.')
  })

  it('starts a new conversation from the list, and says why when it cannot', async () => {
    h.rpc.mockImplementation(async (method: string) => { if (method === 'agent.conversation.create') throw refused('network'); return {} })
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Atlas')
    const button = () => document.querySelector<HTMLButtonElement>('.rm-sheet .rm-new-conversation')!
    // Atlas has one conversation only, so the list opens for the sake of starting another.
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-list-button')!.click() })
    await act(async () => { button().click() })
    await flush()
    expect(document.querySelector('.rm-sheet [role="alert"]')?.textContent).toBe('Could not reach Work PC. Try again.')

    h.rpc.mockImplementation(async (method: string) => method === 'agent.conversation.create' ? { session: { id: 's9', agentId: 'a1', runtimeId: 'rt', state: 'idle', title: 'New chat', updatedAt: '2026-10-16T10:00:00Z', messages: [] } } : {})
    await act(async () => { button().click() })
    await flush()
    expect(h.rpc.mock.calls.filter(([method]) => method === 'agent.conversation.create').at(-1)).toEqual(['agent.conversation.create', { agentId: 'a1' }])
    expect(document.querySelector('.rm-sheet')).toBeNull()
    expect(view.querySelector('.rm-title small')?.textContent).toBe('New chat')
    expect(view.querySelector('.rm-log')?.textContent).toContain('Say hello to Atlas')

    // Nothing was said in it, so asking again opens the same one.
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-list-button')!.click() })
    await act(async () => { button().click() })
    await flush()
    expect(h.rpc.mock.calls.filter(([method]) => method === 'agent.conversation.create')).toHaveLength(2)
  })

  it('continues work a restart cut off', async () => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [], sessions: [{ ...sessions[1], interrupted: true }] }))
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    expect(view.querySelector('.rm-interrupted')?.textContent).toContain('Retinue restarted before this work was finished.')
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-interrupted button')!.click() })
    expect(h.rpc).toHaveBeenCalledWith('session.resume', { sessionId: 's2' })
  })

  it.each([
    ['a view-only device', meFor('viewer'), 'online'],
    ['quiet hours', meFor('chat', { quietHoursActive: true }), 'online'],
    ['a device with no connection', meFor('chat'), 'offline'],
  ] as const)('offers neither a new conversation nor Continue to %s', async (_, me, status) => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [], sessions: [{ ...sessions[1], interrupted: true }, sessions[2]] }))
    const view = await mount({ ...fakeDevice(me), onConnection: (handler: (state: 'online' | 'offline') => void) => { handler(status); return () => undefined } } as unknown as RemoteDeviceApi)
    await open(view, 'Pixel')
    expect(view.querySelector('.rm-interrupted')).not.toBeNull()
    expect(view.querySelector('.rm-interrupted button')).toBeNull()
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-list-button')!.click() })
    expect(document.querySelector('.rm-sheet')?.textContent).toContain('Start new conversations on the computer.')
    expect(document.querySelector('.rm-new-conversation')).toBeNull()
  })

  it('shows a teammate\'s message as theirs, not as the owner\'s', async () => {
    h.fetchSnapshot.mockImplementation(async () => ({ ...defaultSnapshot(), permissions: [], sessions: [{ ...sessions[1], messages: [{ id: 'p1', role: 'user', content: 'Can you check the icon?', meta: { kind: 'blob_message', fromName: 'Fifi' } }] }] }))
    const view = await mount(fakeDevice(meFor('chat')))
    await open(view, 'Pixel')
    expect(view.querySelector('.rm-msg.user')).toBeNull()
    expect(view.querySelector('.rm-peer summary')?.textContent).toBe('Message from Fifi')
  })
})

describe('Remote responsive layout', () => {
  it('shows the roster alongside chat on a wide fine-pointer screen and reacts to resizing', async () => {
    const change = media(1440, true)
    const view = await mount(fakeDevice(meFor('chat')))
    expect(view.querySelector('[data-layout="wide"]')).not.toBeNull()
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-bot')!.click() })
    expect(view.querySelector('.rm-bots')).not.toBeNull()
    expect(view.querySelector('.rm-chat')).not.toBeNull()
    expect(view.querySelector('.rm-tabs')).toBeNull()
    change('(min-width: 900px)', false)
    expect(view.querySelector('[data-layout="phone"]')).not.toBeNull()
    expect(view.querySelector('.rm-tabs')).not.toBeNull()
  })

  it('keeps a phone layout for coarse pointers and honours a stored override', async () => {
    media(1440, false)
    const view = await mount(fakeDevice(meFor('chat')))
    expect(view.querySelector('[data-layout="phone"]')).not.toBeNull()
  })

  it('lets This device switch layouts and saves the override', async () => {
    media(1440, true)
    localStorage.setItem('retinue.remote.layout', 'phone')
    const view = await mount(fakeDevice(meFor('chat')))
    expect(view.querySelector('[data-layout="phone"]')).not.toBeNull()
    await act(async () => { [...view.querySelectorAll<HTMLButtonElement>('.rm-tabs button')].find((b) => b.textContent?.includes('This device'))!.click() })
    await act(async () => { view.querySelector<HTMLButtonElement>('.rm-layout-choice .select-trigger')!.click() })
    await act(async () => { [...document.querySelectorAll<HTMLElement>('[role="option"]')].find((o) => o.textContent === 'Wide')!.click() })
    expect(view.querySelector('[data-layout="wide"]')).not.toBeNull()
    expect(localStorage.getItem('retinue.remote.layout')).toBe('wide')
  })
})
