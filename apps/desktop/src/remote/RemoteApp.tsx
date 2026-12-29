import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useRemoteLayout, type LayoutOverride } from './layout'
import { Select } from '../ui/Select'
import { followsBottom } from '../ui/chatScroll'
import { ArrowLeft, Check, ChevronRight, Download, Eye, EyeOff, List, LogOut, Monitor, Plus, RefreshCw, Send, ShieldAlert, Smartphone, Users, WifiOff } from 'lucide-react'
import { fetchSnapshot, listenForDaemonEvents, previewMode, rpc } from '../tauri'
import type { Agent, PermissionRequest, Session, Snapshot } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from '../ui/agentColor'
import { ApprovalCard } from '../ui/ApprovalCard'
import { blobState, peerLine } from '../ui/CompanionTeam'
import { byStatus, STATUS_WORD, StatusWord } from '../ui/parts'
import { employeeWork, type EmployeeWork } from '../ui/employeeWork'
import { useClock } from '../ui/useClock'
import { isAutomationSession, isSideSession, mainSessionFor, sessionIsBusy } from '../ui/teamSelectors'
import { useEntityNoun } from '../ui/vocabulary'
import { BUCKET_LABEL, queuedLabel, useDelegations, type DelegationRecord } from '../ui/delegations'
import logo from '../assets/brand/retinue-tile-dark.png'
import type { RemoteMethodId, RemoteTier } from './remoteContract'
import type { RemoteConnectionStatus, RemoteMe } from './remoteTransport'
import { codeFromHash, createPreviewDeviceApi, describeThisDevice, errorCode, previewDeviceOptionsFromUrl, type RemoteDeviceApi } from './deviceApi'
import { applyUpdate, onUpdateReady } from './serviceWorker'
import { PushCard } from './PushCard'
import { MachinePicker, PhoneMachine, usePhoneMachines } from './PhoneMachines'
import { reasonText } from '../ui/errorCopy'
import { answerElsewhere, InterruptedLine, LockedRequest, PhoneChange, PhoneMessage, phoneRequest, PhoneQuestion, WorkingLine } from './PhoneCards'

type Screen = 'checking' | 'connect' | 'waiting' | 'bots' | 'chat' | 'device'
const TIER_WORD: Record<RemoteTier, string> = { viewer: 'View only', chat: 'Chat', operator: 'Chat and approve' }
/** How often the waiting screen asks whether the owner has decided (PROTOCOL §4.3). */
export const PAIR_POLL_MS = 2000

/** One line under a name, never a repeat of the role chip next to it. */
function subtitle(agent: Agent, sessions: Session[], state: ReturnType<typeof blobState>): string {
  const line = peerLine(agent, sessions, state)
  return line.trim() === (agent.role ?? '').trim() || line === 'Ready' ? STATUS_WORD.free : line
}

/** A bot's own conversations on the phone: not archived, not bot-to-bot, not scheduled; newest first. */
export function phoneConversations(sessions: readonly Session[], agentId: string): Session[] {
  return sessions
    .filter((session) => session.agentId === agentId && !session.archived && !isSideSession(session) && !isAutomationSession(session))
    .sort((a, b) => String(b.updatedAt ?? '').localeCompare(String(a.updatedAt ?? '')))
}

function shortWhen(iso: string | undefined): string {
  const time = Date.parse(iso ?? '')
  if (!Number.isFinite(time)) return ''
  const minutes = Math.max(0, Math.round((Date.now() - time) / 60_000))
  if (minutes < 1) return 'now'
  if (minutes < 60) return `${minutes} min`
  if (minutes < 1440) return `${Math.round(minutes / 60)} h`
  return `${Math.round(minutes / 1440)} d`
}

export function formatCode(value: string): string {
  const clean = value.toUpperCase().replace(/[^A-Z2-9]/g, '').slice(0, 8)
  return clean.length > 4 ? `${clean.slice(0, 4)}-${clean.slice(4)}` : clean
}

/**
 * Which way in a signed-out device is offered. The gateway names its method in
 * the refusal; without that, a `*.ts.net` address is Tailscale, a local preview
 * is Tailscale, and anything else (an IP or the owner's own name) is Direct.
 */
export function signedOutMethod(reason: unknown, hostname: string): RemoteMethodId {
  const named = (reason as { method?: unknown } | null)?.method
  if (named === 'native' || named === 'tailscale') return named
  const host = hostname.toLowerCase()
  if (host === '' || host.endsWith('.ts.net') || host === 'localhost' || host === '127.0.0.1' || host === '[::1]') return 'tailscale'
  return 'native'
}

/** Words for a refused sign-in, by the gateway's code. */
export function loginProblem(reason: unknown): string {
  switch (errorCode(reason)) {
    case 'login_invalid': return 'That username or password is not right.'
    case 'rate_limited': return 'Sign-in is paused after too many tries. Wait a few minutes, then try again.'
    case 'forbidden_origin': return 'This page must be opened from the address shown on the computer.'
    case 'network': return 'Could not reach the computer. Check that it is awake and that Remote is on.'
    default: return reasonText(reason, 'Could not sign in. Try again.')
  }
}

/** Words for a refused code submission, by the gateway's code. */
export function connectProblem(reason: unknown): string {
  switch (errorCode(reason)) {
    case 'pairing_invalid': return 'That code did not work. Check it, or show a new one on the computer.'
    case 'forbidden_origin': return 'This page must be opened from the address shown on the computer.'
    case 'rate_limited': return 'Too many tries. Wait a minute, then show a new code and try again.'
    case 'network': return 'Could not reach the computer. Check that it is awake and on Tailscale.'
    default: return reasonText(reason, 'That code did not work. Check it, or show a new one on the computer.')
  }
}

const deviceNameFor = (name: string, kind: string) => name.trim() || (kind === 'phone' ? 'My phone' : kind === 'tablet' ? 'My tablet' : 'My browser')


const DRAFTS_KEY = 'retinue.remote.drafts'
/** Unsent text outlives a reload: a phone drops a page it has not shown for a while. */
function readDrafts(): Record<string, string> {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(DRAFTS_KEY) ?? '{}')
    return saved && typeof saved === 'object' ? Object.fromEntries(Object.entries(saved).filter((entry): entry is [string, string] => typeof entry[1] === 'string')) : {}
  } catch { return {} }
}
function writeDrafts(drafts: Record<string, string>) {
  const kept = Object.entries(drafts).filter(([, text]) => text.trim()).slice(-50)
  try { if (kept.length) localStorage.setItem(DRAFTS_KEY, JSON.stringify(Object.fromEntries(kept))); else localStorage.removeItem(DRAFTS_KEY) } catch { /* private mode: they last as long as the page */ }
}

/** Words for a refused send, by the gateway's code. */
function sendProblem(reason: unknown, hostName: string): string {
  switch (errorCode(reason)) {
    case 'quiet_hours': return `Quiet hours are on at ${hostName}, so this device can only read right now.`
    case 'tier_required': return 'This device can only view. Ask for Chat on the computer, in Settings › Remote.'
    case 'rate_limited': return 'Too many messages at once. Wait a moment and try again.'
    case 'network': return `Could not reach ${hostName}. Send it again: the computer keeps only one copy.`
    default: return reasonText(reason, 'The message was not sent.')
  }
}

/**
 * The phone/browser side of Remote mode: pair with the computer (the owner
 * approves it there), then see the bots, chat and, when allowed, approve. It
 * talks through `rpc` and the event stream like the desktop UI; `device`
 * answers who this device is, pairing and the connection state.
 */
export function RemoteApp({ device: deviceProp, pollMs = PAIR_POLL_MS }: { device?: RemoteDeviceApi; pollMs?: number } = {}) {
  const device = useMemo(() => deviceProp ?? createPreviewDeviceApi(previewDeviceOptionsFromUrl()), [deviceProp])
  const { layout, override, changeOverride } = useRemoteLayout()
  const wide = layout === 'wide'
  const [rosterQuery, setRosterQuery] = useState('')
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const [screen, setScreen] = useState<Screen>('checking')
  const [me, setMe] = useState<RemoteMe | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [pendingName, setPendingName] = useState('')
  const [connection, setConnection] = useState<RemoteConnectionStatus>('connecting')
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  const [agentId, setAgentId] = useState<string | null>(null)
  const [conversationId, setConversationId] = useState<string | null>(null)
  /** What is typed but not sent, by conversation, so looking at another one keeps it. */
  const [drafts, setDrafts] = useState<Record<string, string>>(readDrafts)
  useEffect(() => { writeDrafts(drafts) }, [drafts])
  const [loaded, setLoaded] = useState<Record<string, { session: Session; revision: string }>>({})
  const [listOpen, setListOpen] = useState(false)
  const [updateReady, setUpdateReady] = useState(false)
  const [method, setMethod] = useState<RemoteMethodId>('tailscale')
  const native = method === 'native'
  const againWords = native ? 'Sign in again to come back.' : 'Pair it again to come back.'

  const signedIn = me !== null
  const hostName = me?.host.name ?? 'your computer'
  const tier: RemoteTier = me?.device.tier ?? 'viewer'
  const agents = useMemo(() => (snapshot?.agents ?? []).filter((agent) => !agent.archived && agent.hidden !== true), [snapshot])
  const sessions = snapshot?.sessions ?? []
  const runtimes = snapshot?.runtimes ?? []
  const online = connection === 'online'

  const signOut = useCallback((message: string | null) => {
    setMe(null)
    setSnapshot(null)
    setLoaded({})
    setDrafts({})
    setNotice(message)
    setScreen('connect')
  }, [])

  const check = useCallback(async () => {
    try {
      const next = await device.me()
      setMe(next)
      setMethod(next.method === 'native' ? 'native' : 'tailscale')
      setScreen((current) => current === 'checking' || current === 'connect' || current === 'waiting' ? 'bots' : current)
    } catch (reason) {
      const code = errorCode(reason)
      const way = signedOutMethod(reason, typeof location === 'undefined' ? '' : location.hostname)
      setMethod(way)
      const again = way === 'native' ? 'Sign in again to come back.' : 'Pair it again to come back.'
      if (code === 'device_revoked') { signOut(`This device was removed on the computer. ${again}`); return }
      if (code === 'forbidden_origin') { setNotice('This page must be opened from the address shown on the computer.'); setScreen('connect'); return }
      if (code === 'network') { setNotice(way === 'native' ? 'Could not reach the computer. Check that it is awake and that Remote is on.' : 'Could not reach the computer. Check that it is awake and on Tailscale.'); setScreen('connect'); return }
      // Not paired, or the owner has not decided yet. Only an explicit
      // `pending`/`approved` may move the screen forward, and a failed
      // `pairStatus` (network, offline, forbidden) must never pull a device
      // that is already waiting back to the code screen or re-submit a code.
      const state = await device.pairStatus().catch(() => null)
      if (state === 'pending' || state === 'approved') { setScreen('waiting'); return }
      setScreen((current) => (current === 'waiting' ? 'waiting' : 'connect'))
    }
  }, [device, signOut])

  useEffect(() => { void check() }, [check])
  useEffect(() => device.onConnection((status) => {
    setConnection(status)
    if (status === 'signed_out') signOut(`This device was signed out. ${againWords}`)
  }), [device, signOut, againWords])
  useEffect(() => onUpdateReady(() => setUpdateReady(true)), [])

  const refresh = useCallback(async () => {
    try { setSnapshot(await fetchSnapshot()) } catch (reason) {
      const code = errorCode(reason)
      if (code === 'unauthorized' || code === 'device_revoked') signOut(`This device was signed out. ${againWords}`)
    }
  }, [signOut, againWords])

  useEffect(() => {
    if (!signedIn) return
    void refresh()
    let cancelled = false
    let stop: (() => void) | null = null
    let timer: number | null = null
    void listenForDaemonEvents((event) => {
      if (cancelled) return
      if (event.type !== 'replay.gap' && !/^(session|message|turn|permission|agent|queue)\./.test(event.type)) return
      // Coalesce a burst of events into one snapshot read.
      if (timer !== null) return
      timer = window.setTimeout(() => { timer = null; void refresh() }, 250)
    }).then((fn) => { if (cancelled) fn(); else stop = fn }).catch(() => undefined)
    return () => { cancelled = true; stop?.(); if (timer !== null) window.clearTimeout(timer) }
  }, [signedIn, refresh])

  // While the owner decides, ask every two seconds.
  useEffect(() => {
    if (screen !== 'waiting') return
    const timer = window.setInterval(() => {
      void device.pairStatus().then((state) => {
        if (state === 'approved') void check()
        else if (state === 'rejected') { setNotice('The computer declined this device.'); setScreen('connect') }
        else if (state === 'expired') { setNotice(native ? 'The request expired before it was approved. Sign in again.' : 'The code expired before it was approved. Show a new one on the computer.'); setScreen('connect') }
      }).catch(() => undefined)
    }, pollMs)
    return () => window.clearInterval(timer)
  }, [screen, device, check, pollMs, native])

  const connect = async (code: string, name: string) => {
    setNotice(null)
    // Clear the scanned/pasted code from the address *before* the request, so a
    // reload (a service-worker update, a phone restart) cannot re-read `#pair=`
    // and re-submit a code the live offer has already locked.
    try { history.replaceState(null, '', location.pathname) } catch { /* not in a browser */ }
    const about = describeThisDevice(typeof navigator === 'undefined' ? '' : navigator.userAgent)
    const deviceName = deviceNameFor(name, about.kind)
    try {
      await device.pair({ code: code.replace('-', ''), name: deviceName, ...about })
      setPendingName(deviceName)
      setScreen('waiting')
    } catch (reason) {
      setNotice(connectProblem(reason))
    }
  }

  const signIn = async (username: string, password: string, name: string) => {
    setNotice(null)
    const about = describeThisDevice(typeof navigator === 'undefined' ? '' : navigator.userAgent)
    const deviceName = deviceNameFor(name, about.kind)
    try {
      const { state } = await device.login({ username: username.trim(), password, name: deviceName, ...about })
      if (state === 'approved') { await check(); return }
      setPendingName(deviceName)
      setScreen(state === 'pending' ? 'waiting' : 'connect')
      if (state === 'rejected') setNotice('The computer declined this device.')
    } catch (reason) {
      setNotice(loginProblem(reason))
    }
  }

  const logout = async () => {
    await device.logout().catch(() => undefined)
    signOut(null)
  }

  const permissions = snapshot?.permissions ?? []
  const now = useClock(30_000)
  const work = new Map(agents.map((agent) => [agent.id, employeeWork(agent.id, { sessions, permissions, nowMs: now })]))
  const waiting = agents.filter((agent) => work.get(agent.id)?.status === 'needs-you')
  const ordered = [...agents].sort(byStatus((agent) => work.get(agent.id)?.status ?? 'free'))
  const activeAgent = agents.find((agent) => agent.id === agentId) ?? null
  const conversations = activeAgent ? phoneConversations(sessions, activeAgent.id) : []
  const listed = conversations.find((session) => session.id === conversationId) ?? (activeAgent ? mainSessionFor(sessions, activeAgent.id) : null)
  // A conversation other than the newest may arrive without its messages; re-fetch when its revision changes.
  const listedRevision = listed
    ? `${listed.updatedAt ?? ''}|${listed.lastMessageAt ?? ''}|${listed.state ?? ''}|${listed.turnId ?? ''}|${listed.state === 'running' ? String(snapshot?.sequence ?? '') : ''}`
    : null
  const cachedSession = listed ? loaded[listed.id]?.session : undefined
  const activeSession = listed ? (Array.isArray(listed.messages) ? listed : cachedSession ? { ...cachedSession, ...listed, interrupted: listed.interrupted, messages: cachedSession.messages } : listed) : null
  /** The conversation whose messages could not be read, and a counter that asks again. */
  const [unread, setUnread] = useState<string | null>(null)
  const [readAgain, setReadAgain] = useState(0)
  useEffect(() => {
    if (!listed || Array.isArray(listed.messages) || listedRevision === null) return
    if (loaded[listed.id]?.revision === listedRevision) return
    let cancelled = false
    void rpc<Session>('session.get', { sessionId: listed.id }).then((full) => {
      if (cancelled) return
      setUnread(null)
      if (full?.id) setLoaded((current) => ({ ...current, [full.id]: { session: full, revision: listedRevision } }))
    }).catch(() => { if (!cancelled) setUnread(listed.id) })
    return () => { cancelled = true }
  }, [listed, listedRevision, loaded, readAgain])
  // Cards of the open conversation, and of the employee's side and scheduled ones, which the phone does not list.
  const listedIds = new Set(conversations.map((session) => session.id))
  const unlisted = new Set(sessions.filter((session) => session.agentId === activeAgent?.id && !session.archived && !listedIds.has(session.id)).map((session) => session.id))
  const openCards = permissions.filter((card) => card.sessionId === activeSession?.id || (card.sessionId && unlisted.has(card.sessionId)))
  /** Opens the conversation that needs the owner when there is one, else the newest. */
  const openAgent = (id: string) => {
    const wanted = work.get(id)
    const session = wanted?.status === 'needs-you' ? phoneConversations(sessions, id).find((item) => item.id === wanted.sessionId) : undefined
    // Held by its own id: a newer conversation on the computer must not take this one's place while the owner types.
    setAgentId(id); setConversationId(session?.id ?? mainSessionFor(sessions, id)?.id ?? null); setListOpen(false); setScreen('chat')
  }
  /** The host refuses both of these to a view-only device and during its quiet hours (tiers.json, class `chat`). */
  const mayStart = online && tier !== 'viewer' && me?.quietHoursActive !== true
  const startConversation = async (agent: Agent) => {
    // A conversation nobody has written in yet is used again, as on the computer.
    const newest = phoneConversations(sessions, agent.id)[0]
    let id = Array.isArray(newest?.messages) && newest.messages.length === 0 && !sessionIsBusy(newest) ? newest.id : null
    if (!id) {
      const { session } = await rpc<{ session?: Session }>('agent.conversation.create', { agentId: agent.id })
      if (!session?.id) throw new Error('The computer did not open a conversation. Try again.')
      id = session.id
      setSnapshot((current) => current && { ...current, sessions: [session, ...(current.sessions ?? []).filter((item) => item.id !== session.id)] })
    }
    setConversationId(id); setListOpen(false); setScreen('chat')
  }
  const newConversation = activeAgent && mayStart ? <NewConversation key={activeAgent.id} hostName={hostName} onStart={() => startConversation(activeAgent)} /> : null
  const preApproval = screen === 'checking' || screen === 'connect' || screen === 'waiting'
  // The machines this host is linked to (17 November 2026); null is this host itself.
  const { machines: linked } = usePhoneMachines(online && !preApproval)
  const [machineId, setMachineId] = useState<string | null>(null)
  const pickedMachine = machineId ? linked.find((item) => item.id === machineId) ?? null : null
  const onAnotherMachine = !!pickedMachine && (screen === 'bots' || screen === 'chat')

  return <div className="rm-stage" data-layout={layout}>
    <div className="rm-phone" data-screen={screen}>
      {previewMode && <p className="rm-ribbon" role="note">Preview · simulated, not connected to a computer</p>}
      {updateReady && <p className="rm-update" role="status">A new version is ready.<button type="button" onClick={applyUpdate}>Reload</button></p>}
      {screen === 'checking' && <main className="rm-connect rm-checking" aria-busy="true"><img src={logo} alt="" width="56" height="56" /><p>Connecting…</p></main>}
      {screen === 'connect' && (native
        ? <SignInScreen notice={notice} onSignIn={signIn} nouns={nouns} />
        : <ConnectScreen notice={notice} onConnect={connect} nouns={nouns} />)}
      {screen === 'waiting' && <WaitingScreen name={pendingName} back={native ? 'Back to sign in' : 'Use a different code'} onCancel={() => setScreen('connect')} />}
      {!preApproval && <>
        <header className="rm-top">
          {screen === 'chat' && !wide
            ? <button type="button" className="rm-icon" aria-label={`Back to ${nouns}`} onClick={() => setScreen('bots')}><ArrowLeft size={19} /></button>
            : <img className="rm-logo" src={logo} alt="" width="26" height="26" />}
          {screen === 'chat' && activeAgent
            ? <>
              <div className="rm-title"><strong>{activeAgent.name}</strong><small>{activeSession?.title?.trim() || peerLine(activeAgent, sessions, blobState(activeAgent, sessions, runtimes, online, permissions))}</small></div>
              {!wide && (conversations.length > 1 || mayStart) && <button type="button" className="rm-icon rm-list-button" aria-label={`${activeAgent.name}'s conversations`} aria-haspopup="dialog" onClick={() => setListOpen(true)}><List size={19} /></button>}
            </>
            : <div className="rm-host" aria-label={`Computer: ${hostName}, ${online ? 'online' : 'not connected'}`}>
              <i className={`rm-link-dot ${online ? 'ok' : connection === 'offline' ? 'off' : 'wait'}`} aria-hidden="true" />
              <span><strong>{hostName}</strong><small>{online ? TIER_WORD[tier] : connection === 'offline' ? 'Offline' : 'Connecting…'}</small></span>
            </div>}
        </header>
        {!online && <p className="rm-connection" role="status">{connection === 'offline' ? `Offline. Retinue will reconnect to ${hostName} when the network is back.` : `Reconnecting to ${hostName}…`}</p>}
        {me?.quietHoursActive && <p className="rm-connection quiet" role="status">Quiet hours: this device can read but not send.</p>}
        {(screen === 'bots' || screen === 'chat') && <MachinePicker hostName={hostName} machines={linked} current={pickedMachine?.id ?? null} onPick={(id) => { setMachineId(id); setScreen('bots') }} />}
        {onAnotherMachine && pickedMachine && <div className="rm-content"><PhoneMachine key={pickedMachine.id} machine={pickedMachine} hostName={hostName} tier={tier} online={online} quiet={me?.quietHoursActive === true} /></div>}
        {!onAnotherMachine && <div className={wide ? 'rm-workspace' : 'rm-content'}>
        {(wide || screen === 'bots') && <aside className="rm-roster" aria-label={nouns}>
          {wide && <>
            <div className="rm-roster-top"><strong>{hostName}</strong><button type="button" className="rm-text-button" onClick={() => setScreen(screen === 'device' ? activeAgent ? 'chat' : 'bots' : 'device')}>This device</button></div>
            <input className="rm-roster-search" aria-label={`Search ${nouns}`} placeholder={`Search ${nouns}`} value={rosterQuery} onChange={(event) => setRosterQuery(event.target.value)} />
          </>}
          <BotsScreen native={(me?.method ?? method) === 'native'} hostName={hostName} agents={wide ? ordered.filter((agent) => agent.name.toLowerCase().includes(rosterQuery.toLowerCase())) : ordered} work={work} current={wide && screen === 'chat' ? agentId : null} sessions={sessions} runtimes={runtimes} online={online} loaded={snapshot !== null} waiting={waiting} nouns={nouns} onOpen={openAgent} onRetry={() => void refresh()} />
          {wide && activeAgent && <section className="rm-roster-conversations" aria-label={`${activeAgent.name}'s conversations`}><h2>{activeAgent.name}'s conversations</h2><ul className="rm-convos">{conversations.map((session) => <li key={session.id}><button type="button" className={session.id === activeSession?.id ? 'on' : ''} aria-current={session.id === activeSession?.id ? 'true' : undefined} onClick={() => { setConversationId(session.id); setScreen('chat') }}><span><strong>{session.title?.trim() || 'New conversation'}</strong><small>{shortWhen(session.updatedAt ?? session.createdAt)}</small></span></button></li>)}</ul>{newConversation}</section>}
        </aside>}
        <main className="rm-main">
          {wide && screen === 'bots' && <section className="rm-empty-chat"><h2>Choose an {noun}</h2><p>Open a conversation from the list.</p></section>}
          {screen === 'chat' && activeAgent && <ChatScreen key={activeSession?.id ?? 'none'} draft={drafts[activeSession?.id ?? ''] ?? ''} onDraft={(text) => { const id = activeSession?.id ?? ''; setDrafts((current) => ({ ...current, [id]: text })) }} agent={activeAgent} session={activeSession} permissions={openCards} hostName={hostName} online={online} tier={tier}
            unread={!!activeSession && unread === activeSession.id} onReadAgain={() => { setUnread(null); setReadAgain((value) => value + 1) }}
            canApprove={tier === 'operator' && me?.approvalsFromRemote === true} quiet={me?.quietHoursActive === true} agents={agents}
            onOpenConversation={(id) => { const wanted = sessions.find((item) => item.id === id); if (wanted?.agentId) { setAgentId(wanted.agentId); setConversationId(id) } }} />}
          {screen === 'device' && me && <DeviceScreen me={me} noun={noun} onLogout={() => void logout()} layoutOverride={override} onLayoutChange={changeOverride} />}
        </main>
        </div>}
        {!wide && <nav className="rm-tabs" aria-label="Sections">
          <button type="button" className={screen === 'bots' || screen === 'chat' ? 'on' : ''} onClick={() => setScreen('bots')}><Users size={19} aria-hidden="true" /><span>{nouns.charAt(0).toUpperCase() + nouns.slice(1)}</span>{waiting.length > 0 && <i className="rm-badge" aria-label={`${waiting.length} need you`}>{waiting.length}</i>}</button>
          <button type="button" className={screen === 'device' ? 'on' : ''} onClick={() => setScreen('device')}><Smartphone size={19} aria-hidden="true" /><span>This device</span></button>
        </nav>}
      </>}
      {listOpen && activeAgent && <ConversationSheet agentName={activeAgent.name} conversations={conversations} current={activeSession?.id ?? null} start={newConversation}
        onClose={() => setListOpen(false)} onChoose={(id) => { setConversationId(id); setListOpen(false) }} />}
    </div>
  </div>
}

/** Starts a conversation, and says here why it could not. */
function NewConversation({ hostName, onStart }: { hostName: string; onStart: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const start = async () => {
    setBusy(true); setProblem(null)
    try { await onStart() } catch (reason) { setProblem(errorCode(reason) === 'network' ? `Could not reach ${hostName}. Try again.` : reasonText(reason, 'The conversation could not be started. Try again.')) } finally { setBusy(false) }
  }
  return <>
    {problem && <p className="rm-notice" role="alert">{problem}</p>}
    <button type="button" className="rm-secondary rm-new-conversation" disabled={busy} onClick={() => void start()}><Plus size={16} aria-hidden="true" />{busy ? 'Starting…' : 'New conversation'}</button>
  </>
}

function ConversationSheet({ agentName, conversations, current, start, onClose, onChoose }: { agentName: string; conversations: Session[]; current: string | null; start: ReactNode; onClose: () => void; onChoose: (id: string) => void }) {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') onClose() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onClose])
  return <div className="rm-sheet-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose() }}>
    <section className="rm-sheet" role="dialog" aria-modal="true" aria-label={`${agentName}'s conversations`}>
      <span className="rm-grab" aria-hidden="true" />
      <h2>Conversations with {agentName}</h2>
      <ul className="rm-convos">
        {conversations.map((session) => <li key={session.id}>
          <button type="button" className={session.id === current ? 'on' : ''} aria-current={session.id === current ? 'true' : undefined} onClick={() => onChoose(session.id)}>
            <span><strong>{session.title?.trim() || 'New conversation'}</strong><small>{shortWhen(session.updatedAt ?? session.createdAt)}</small></span>
            {session.id === current && <Check size={16} aria-hidden="true" />}
          </button>
        </li>)}
      </ul>
      {start ?? <p className="rm-hint rm-sheet-hint">Start new conversations on the computer.</p>}
    </section>
  </div>
}

function ConnectScreen({ notice, onConnect, nouns }: { notice: string | null; onConnect: (code: string, name: string) => Promise<void>; nouns: string }) {
  const [code, setCode] = useState(() => formatCode(codeFromHash(typeof location === 'undefined' ? '' : location.hash)))
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const complete = code.replace('-', '').length === 8
  const submit = async () => {
    if (!complete || busy) return
    setBusy(true)
    try { await onConnect(code, name) } finally { setBusy(false) }
  }
  return <main className="rm-connect">
    <img src={logo} alt="" width="56" height="56" />
    <h1>Connect to your computer</h1>
    <p>On the computer, open Retinue, go to Settings › Remote and choose “Show pairing code”. Scanning its QR code fills the code in for you.</p>
    {notice && <p className="rm-notice" role="alert">{notice}</p>}
    <label className="rm-field">Pairing code
      <input className="rm-code" inputMode="text" autoCapitalize="characters" autoComplete="off" spellCheck={false} placeholder="XXXX-XXXX" value={code}
        onChange={(event) => setCode(formatCode(event.target.value))} aria-describedby="rm-code-hint" onKeyDown={(event) => { if (event.key === 'Enter') void submit() }} />
    </label>
    <label className="rm-field">Name this device
      <input autoComplete="off" placeholder="My phone" value={name} maxLength={40} onChange={(event) => setName(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') void submit() }} />
    </label>
    <button type="button" className="rm-primary" disabled={!complete || busy} onClick={() => void submit()}>{busy ? 'Connecting…' : 'Connect'}</button>
    <p id="rm-code-hint" className="rm-hint">Codes work once and expire after five minutes. Your computer asks you to approve this device before it can see anything. Your {nouns} stay on your computer.</p>
  </main>
}

function SignInScreen({ notice, onSignIn, nouns }: { notice: string | null; onSignIn: (username: string, password: string, name: string) => Promise<void>; nouns: string }) {
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [name, setName] = useState('')
  const [shown, setShown] = useState(false)
  const [busy, setBusy] = useState(false)
  const complete = username.trim().length > 0 && password.length > 0
  const submit = async () => {
    if (!complete || busy) return
    setBusy(true)
    try { await onSignIn(username, password, name) } finally { setBusy(false); setPassword('') }
  }
  const enter = (event: { key: string }) => { if (event.key === 'Enter') void submit() }
  return <main className="rm-connect">
    <img src={logo} alt="" width="56" height="56" />
    <h1>Sign in to your computer</h1>
    <p>Use the username and password set in Retinue on the computer, under Settings › Remote.</p>
    {notice && <p className="rm-notice" role="alert">{notice}</p>}
    <form className="rm-form" onSubmit={(event) => { event.preventDefault(); void submit() }}>
      <label className="rm-field">Username
        <input name="username" autoComplete="username" autoCapitalize="none" spellCheck={false} value={username} maxLength={64} onChange={(event) => setUsername(event.target.value)} onKeyDown={enter} />
      </label>
      <label className="rm-field">Password
        <span className="rm-password">
          <input name="password" type={shown ? 'text' : 'password'} autoComplete="current-password" value={password} onChange={(event) => setPassword(event.target.value)} onKeyDown={enter} />
          <button type="button" className="rm-icon" aria-label={shown ? 'Hide password' : 'Show password'} aria-pressed={shown} onClick={() => setShown((value) => !value)}>{shown ? <EyeOff size={17} /> : <Eye size={17} />}</button>
        </span>
      </label>
      <label className="rm-field">Name this device
        <input autoComplete="off" placeholder="My phone" value={name} maxLength={40} onChange={(event) => setName(event.target.value)} onKeyDown={enter} />
      </label>
      <button type="submit" className="rm-primary" disabled={!complete || busy}>{busy ? 'Signing in…' : 'Sign in'}</button>
    </form>
    <p className="rm-hint">A new device also needs your approval on the computer before it can see anything. Your {nouns} stay on your computer.</p>
    <p className="rm-hint rm-cert-hint"><ShieldAlert size={14} aria-hidden="true" />Your browser warned about this address because the computer uses its own certificate. Check that the fingerprint matches the one in Settings › Remote. Adding this page to your home screen may not work with that certificate; use it in the browser.</p>
  </main>
}

function WaitingScreen({ name, back, onCancel }: { name: string; back: string; onCancel: () => void }) {
  return <main className="rm-connect rm-waiting" aria-live="polite">
    <span className="rm-waiting-icon" aria-hidden="true"><Monitor size={26} /></span>
    <h1>Approve on your computer</h1>
    <p>Retinue on your computer is asking whether to let <b>{name || 'this device'}</b> in. Choose what it may do and approve it there.</p>
    <span className="rm-waiting-dots" aria-hidden="true"><i /><i /><i /></span>
    <button type="button" className="rm-secondary" onClick={onCancel}>{back}</button>
  </main>
}

function BotsScreen({ native, hostName, agents, work, current, sessions, runtimes, online, loaded, waiting, nouns, onOpen, onRetry }: {
  native: boolean; hostName: string; agents: Agent[]; work: ReadonlyMap<string, EmployeeWork>; current: string | null; sessions: Session[]; runtimes: NonNullable<Snapshot['runtimes']>; online: boolean; loaded: boolean; waiting: Agent[]; nouns: string
  onOpen: (id: string) => void; onRetry: () => void
}) {
  if (!online && !loaded) {
    return <section className="rm-away" aria-live="polite">
      <span className="rm-away-icon"><WifiOff size={24} aria-hidden="true" /></span>
      <h2>Can’t reach {hostName}</h2>
      <p>Your {nouns} are there, but this device can’t reach the computer right now. Check that it is awake and {native ? 'that Remote is on' : 'signed in to Tailscale'}. Nothing you type is queued.</p>
      <div className="rm-away-actions"><button type="button" className="rm-primary" onClick={onRetry}><RefreshCw size={16} aria-hidden="true" />Check again</button></div>
    </section>
  }
  return <section>
    {waiting.length > 0 && <button type="button" className="rm-need" onClick={() => onOpen(waiting[0].id)}><span><strong>{waiting.length === 1 ? '1 needs you' : `${waiting.length} need you`}</strong><small>{waiting[0].name}: {work.get(waiting[0].id)?.detail ?? 'waiting for you'}</small></span><ChevronRight size={18} aria-hidden="true" /></button>}
    <ul className="rm-bots">
      {agents.map((agent) => {
        const offline = blobState(agent, sessions, runtimes, online) === 'offline'
        const now = work.get(agent.id)
        const busy = !offline && now && now.status !== 'free' ? now : null
        return <li key={agent.id}>
          <button type="button" className={`rm-bot${busy?.status === 'needs-you' ? ' needs-you' : ''}`} aria-current={current === agent.id ? 'true' : undefined} onClick={() => onOpen(agent.id)}>
            <span className="rm-bot-face"><BlobCanvas decorative color={agentColorHex(agent.color)} size={40} mini mood={offline ? 'offline' : 'idle'} look={agentLook(agent)} label={agent.name} /></span>
            <span className="rm-bot-copy">
              <span className="rm-bot-name"><strong>{agent.name}</strong>{agent.role?.trim() && <span className="rm-role">{agent.role.trim()}</span>}</span>
              {busy ? <StatusWord status={busy.status} detail={busy.detail} /> : <small>{subtitle(agent, sessions, offline ? 'offline' : 'idle')}</small>}
            </span>
          </button>
        </li>
      })}
    </ul>
    {loaded && agents.length === 0 && <p className="rm-empty">No {nouns} on this computer yet. Create one in Retinue on the computer and it will appear here.</p>}
  </section>
}

function ChatScreen({ agent, session, permissions, hostName, online, tier, canApprove, quiet, agents = [], unread, onReadAgain, onOpenConversation, draft, onDraft: setDraft }: {
  draft: string; onDraft: (text: string) => void
  unread: boolean; onReadAgain: () => void; onOpenConversation: (id: string) => void
  agent: Agent; session: Session | null; permissions: PermissionRequest[]; hostName: string; online: boolean; tier: RemoteTier; canApprove: boolean; quiet: boolean; agents?: readonly Agent[]
}) {
  const [sent, setSent] = useState<Array<{ id: string; text: string; sentAt: number; seenIds: ReadonlySet<string>; latestKnownTs: number; hadMessages: boolean }>>([])
  const [problem, setProblem] = useState<string | null>(null)
  const logRef = useRef<HTMLDivElement>(null)
  const nextLocalId = useRef(0)
  const prevTailRef = useRef<string | null>(null)
  const following = useRef(true), lastTop = useRef(0)
  const prependScrollRef = useRef<{ scrollHeight: number; scrollTop: number } | null>(null)
  const canSend = online && tier !== 'viewer' && !quiet && !!session
  // The host sends a long conversation's newest window only (wave 3); earlier pages load on request.
  const [older, setOlder] = useState<{ messages: NonNullable<Session['messages']>; cursor: string | null; more: boolean } | null>(null)
  const [loadingOlder, setLoadingOlder] = useState(false)
  const windowCursor = typeof session?.messagesCursor === 'string' ? session.messagesCursor : null
  const cursor = older ? older.cursor : windowCursor
  const hasEarlier = older ? older.more : session?.messagesTruncated === true && !!windowCursor
  // It opens on its newest 30. What this device already holds comes back before the host is asked for more.
  const [allLoaded, setAllLoaded] = useState(false)
  const loadEarlier = async () => {
    if (tucked) {
      if (logRef.current) prependScrollRef.current = { scrollHeight: logRef.current.scrollHeight, scrollTop: logRef.current.scrollTop }
      setAllLoaded(true)
      return
    }
    if (!session || !cursor || loadingOlder) return
    setLoadingOlder(true)
    try {
      const page = await rpc<Session>('session.get', { sessionId: session.id, beforeMessageId: cursor })
      const rows = Array.isArray(page?.messages) ? page.messages : []
      if (logRef.current) prependScrollRef.current = { scrollHeight: logRef.current.scrollHeight, scrollTop: logRef.current.scrollTop }
      setOlder((current) => ({ messages: [...rows, ...(current?.messages ?? [])], cursor: typeof page?.messagesCursor === 'string' ? page.messagesCursor : null, more: page?.messagesTruncated === true && typeof page?.messagesCursor === 'string' }))
    } catch { setProblem('Earlier messages could not be loaded.') } finally { setLoadingOlder(false) }
  }
  const messages = [...(older?.messages ?? []), ...(session?.messages ?? [])].filter((message) => (message.role === 'user' || message.role === 'assistant') && String(message.content ?? '').trim())
  const shown = older || allLoaded ? messages : messages.slice(-30)
  const tucked = shown.length < messages.length
  // A sent message shows at once and gives way only to a newer saved copy from the computer.
  const matchedSentIds = useMemo(() => {
    const used = new Set<string>()
    const matched = new Set<string>()
    const recentUser = (session?.messages ?? [])
      .map((message, index) => ({ message, key: message.id ?? `#${index}` }))
      .filter(({ message }) => message.role === 'user' && String(message.content ?? '').trim())
    for (const item of sent) {
      const hit = recentUser.find(({ message, key }) => {
        if (used.has(key) || item.seenIds.has(key)) return false
        if (String(message.content).trim() !== item.text) return false
        const rawTime = typeof message.createdAt === 'string' ? message.createdAt : typeof message.timestamp === 'string' ? message.timestamp : ''
        const ts = rawTime ? Date.parse(rawTime) : NaN
        if (Number.isFinite(ts)) {
          if (Number.isFinite(item.latestKnownTs) && ts < item.latestKnownTs) return false
          if (!item.hadMessages && ts < item.sentAt - 60_000) return false
        }
        return true
      })
      if (hit) { used.add(hit.key); matched.add(item.id) }
    }
    return matched
  }, [sent, session?.messages])
  useEffect(() => {
    if (matchedSentIds.size === 0) return
    setSent((current) => current.filter((message) => !matchedSentIds.has(message.id)))
  }, [matchedSentIds])
  const local = sent.filter((message) => !matchedSentIds.has(message.id))
  const question = permissions.find((item) => item.kind === 'question') ?? null
  // The first card this device can answer, so one that waits for the computer does not hide the rest (24 December 2026).
  // One it can only turn down comes after those it can approve.
  const requests = permissions.filter((item) => item.kind !== 'question')
  const complete = (item: PermissionRequest) => { const card = phoneRequest(item, agents); return !!card && (card.kind !== 'proposal' || !!card.choices?.includes('approve')) }
  const answerable = requests.find(complete) ?? requests.find((item) => phoneRequest(item, agents)) ?? null
  const pending = answerable ? phoneRequest(answerable, agents) : requests[0] ?? null
  const held = answerable && canApprove && !quiet ? requests.filter((item) => item !== answerable && !complete(item)) : []
  const loading = !!session && !Array.isArray(session.messages) && !messages.length
  const working = sessionIsBusy(session) && session?.state !== 'waiting_permission'
  const act = async (work: () => Promise<unknown>, fallback: string) => { setProblem(null); try { await work() } catch (reason) { setProblem(errorCode(reason) === 'network' ? `Could not reach ${hostName}. Nothing was sent.` : reasonText(reason, fallback)) } }
  const lastMessageKey = `${messages.at(-1)?.id ?? ''}|${local.at(-1)?.id ?? ''}`
  useLayoutEffect(() => {
    const log = logRef.current
    if (!log) return
    if (prependScrollRef.current) {
      const prev = prependScrollRef.current
      prependScrollRef.current = null
      log.scrollTop = prev.scrollTop + Math.max(0, log.scrollHeight - prev.scrollHeight)
      prevTailRef.current = lastMessageKey
      return
    }
    if (prevTailRef.current !== lastMessageKey) {
      const first = prevTailRef.current === null, mine = local.length > 0
      prevTailRef.current = lastMessageKey
      // Someone reading further up stays there; opening the conversation or sending goes to the end.
      if (first || mine || following.current) log.scrollTo({ top: log.scrollHeight })
    }
  }, [shown.length, local.length, lastMessageKey])
  const unanswered = useRef<{ text: string; id: string } | null>(null)
  const send = async () => {
    const text = draft.trim()
    if (!text || !canSend || !session) return
    setDraft('')
    setProblem(null)
    const sentAt = Date.now()
    const id = `local-${sentAt}-${++nextLocalId.current}`
    const existing = session.messages ?? []
    const seenIds = new Set(existing.map((message, index) => message.id ?? `#${index}`))
    let latestKnownTs = NaN
    for (const message of existing) {
      const rawTime = typeof message.createdAt === 'string' ? message.createdAt : typeof message.timestamp === 'string' ? message.timestamp : ''
      const ts = rawTime ? Date.parse(rawTime) : NaN
      if (Number.isFinite(ts) && (!Number.isFinite(latestKnownTs) || ts > latestKnownTs)) latestKnownTs = ts
    }
    setSent((current) => [...current, { id, text, sentAt, seenIds, latestKnownTs, hadMessages: Array.isArray(session.messages) }])
    // A lost connection does not say whether the message arrived, so the same text goes out under the same id and
    // the computer keeps one.
    const clientMessageId = unanswered.current?.text === text ? unanswered.current.id : `phone-${sentAt}-${Math.random().toString(36).slice(2, 10)}`
    unanswered.current = null
    try { await rpc('session.prompt', { sessionId: session.id, text, clientMessageId }) } catch (reason) {
      if (errorCode(reason) === 'network') unanswered.current = { text, id: clientMessageId }
      setSent((current) => current.filter((message) => message.id !== id))
      setDraft(text)
      setProblem(sendProblem(reason, hostName))
    }
  }
  const placeholder = !online ? 'Not connected' : tier === 'viewer' ? 'View only on this device' : quiet ? 'Quiet hours: reading only' : `Message ${agent.name}`
  return <section className="rm-chat">
    <div className="rm-log" ref={logRef} onScroll={(event) => { const log = event.currentTarget; following.current = followsBottom(following.current, lastTop.current, log); lastTop.current = log.scrollTop }} role="log" aria-live="polite" aria-label={`Conversation with ${agent.name}`}>
      {loading && (unread
        ? <div className="rm-unread" role="alert"><p>This conversation could not be loaded.</p><button type="button" className="rm-secondary" onClick={onReadAgain}><RefreshCw size={16} aria-hidden="true" />Try again</button></div>
        : <div className="rm-skeleton" role="status" aria-label="Loading the conversation"><i /><i /><i /></div>)}
      {!loading && messages.length === 0 && local.length === 0 && !(session && sessionIsBusy(session)) && <p className="rm-empty">Nothing here yet. Say hello to {agent.name}.</p>}
      {(tucked || hasEarlier) && <button type="button" className="rm-earlier" disabled={!tucked && (loadingOlder || !online)} onClick={() => void loadEarlier()}>{loadingOlder ? 'Loading…' : 'Earlier messages'}</button>}
      {shown.map((message) => <PhoneMessage key={message.id} message={message} hostName={hostName} />)}
      {local.map((message) => <p key={message.id} className="rm-msg user pending">{message.text}</p>)}
    </div>
    {question && <PhoneQuestion key={question.id} card={question} name={agent.name} note={canApprove && online && !quiet ? null : quiet ? `Quiet hours are on. Answer it on ${hostName}.` : answerElsewhere(tier, hostName)}
      onAnswer={(answers) => act(() => rpc('permission.reply', { permissionId: question.id, choice: answers ? 'answer' : 'dismiss', ...(answers ? { answers } : {}) }), 'The answer was not sent. Try again.')} />}
    {pending && (canApprove && !quiet && answerable
      ? <div className="rm-approval"><ApprovalCard permission={pending} focusOnMount={false} canRemember={false} onReply={async (choice) => { let sent = false; await act(async () => { const answer = await (pending.kind === 'proposal' ? rpc<{ result?: { action?: string; sessionId?: string } }>('proposal.decide', { id: pending.id, decision: choice }) : rpc<{ result?: undefined }>('permission.reply', { permissionId: pending.id, choice })); sent = true; if (answer?.result?.action === 'open' && answer.result.sessionId) onOpenConversation(answer.result.sessionId) }, 'The answer was not sent. Try again.'); return sent }}>{typeof pending.change === 'string' && pending.change && <PhoneChange key={pending.id} text={pending.change} />}</ApprovalCard></div>
      : <LockedRequest card={pending} name={agent.name} note={quiet ? `Quiet hours are on. Decide it on ${hostName}.` : canApprove ? `Decide it on ${hostName}. It cannot be answered from a device.` : tier === 'operator' ? `Approving from devices is off on ${hostName}. Approve it on the computer.` : `This device can’t approve. Approve it on ${hostName}, or give this device “Chat and approve” in Settings › Remote.`} />)}
    {held.length > 0 && <p className="rm-held">Also waiting on {hostName}: {held.map((item) => item.title ?? 'a request').join(', ')}</p>}
    <PhoneAssignments sessionId={session?.id ?? null} online={online} agents={agents} canStop={online && tier !== 'viewer' && !quiet} />
    {session?.interrupted === true && !sessionIsBusy(session) && <InterruptedLine onContinue={canSend ? () => act(() => rpc('session.resume', { sessionId: session.id }), 'It could not be continued from here.') : null} />}
    {working && session && <WorkingLine session={session} onStop={canSend ? () => act(() => rpc('session.cancel', { sessionId: session.id }), 'It could not be stopped from here.') : null} />}
    {problem && <p className="rm-send-problem" role="alert">{problem}</p>}
    <form className="rm-composer" onSubmit={(event) => { event.preventDefault(); void send() }}>
      <textarea rows={1} dir="auto" value={draft} placeholder={placeholder} disabled={!canSend}
        aria-label={`Message ${agent.name}`} onChange={(event) => setDraft(event.target.value)}
        onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); void send() } }} />
      <button type="submit" className="rm-send" aria-label="Send" disabled={!canSend || !draft.trim()}><Send size={17} aria-hidden="true" /></button>
    </form>
    <p className="rm-tier">{TIER_WORD[tier]} · runs on {hostName}</p>
  </section>
}

/**
 * Wave 13 phone catch-up: what this conversation's teammates are doing, newest last, read from the assignment
 * ledger (`delegation.list` and `delegation.updated`, paths already removed by the host). A device that may chat
 * can stop an open assignment, as it can stop a running turn.
 */
export function PhoneAssignments({ sessionId, online, agents, canStop }: { sessionId: string | null; online: boolean; agents: readonly Agent[]; canStop: boolean }) {
  const { records } = useDelegations(sessionId, online)
  const [stopping, setStopping] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const rows = [...records.values()].sort((a, b) => (a.createdAt ?? '').localeCompare(b.createdAt ?? '')).slice(-5)
  if (!rows.length) return null
  const label = (row: DelegationRecord) => row.status === 'queued' ? queuedLabel(row.queueReason) : row.status === 'running' ? 'Working' : row.status === 'completed' ? (row.silent ? 'Done, nothing to report' : 'Done') : BUCKET_LABEL[row.status]
  const stop = async (id: string) => {
    setStopping(id); setProblem(null)
    try { await rpc('delegation.cancel', { delegationId: id }) } catch { setProblem('That assignment could not be stopped from here.') } finally { setStopping(null) }
  }
  return <section className="rm-assignments" aria-label="Assignments">
    <ul>{rows.map((row) => {
      const name = agents.find((item) => item.id === row.targetAgentId)?.name ?? 'Teammate'
      const open = row.status === 'queued' || row.status === 'running'
      return <li key={row.id} className={open ? 'open' : ''}>
        <span><strong>{name}</strong> · {row.topic}</span>
        <small>{label(row)}</small>
        {open && canStop && <button type="button" className="rm-text-button" disabled={stopping === row.id} onClick={() => void stop(row.id)}>{stopping === row.id ? 'Stopping…' : 'Stop'}</button>}
      </li>
    })}</ul>
    {problem && <p className="rm-send-problem" role="alert">{problem}</p>}
  </section>
}

function DeviceScreen({ me, noun, onLogout, layoutOverride, onLayoutChange }: { me: RemoteMe; noun: string; onLogout: () => void; layoutOverride: LayoutOverride; onLayoutChange: (value: string) => void }) {
  return <section className="rm-device">
    <h2>{me.device.name}</h2>
    <div className="rm-layout-choice"><span>Layout</span><Select ariaLabel="Layout" value={layoutOverride} onChange={onLayoutChange} options={[{ value: 'auto', label: 'Auto' }, { value: 'phone', label: 'Phone' }, { value: 'wide', label: 'Wide' }]} /></div>
    <dl className="rm-facts">
      <div><dt>Connected to</dt><dd>{me.host.name}</dd></div>
      <div><dt>This device may</dt><dd>{TIER_WORD[me.device.tier]}</dd></div>
      <div><dt>Approvals from here</dt><dd>{me.device.tier === 'operator' && me.approvalsFromRemote ? 'Allowed' : 'On the computer only'}</dd></div>
      <div><dt>Connection</dt><dd>{me.method === 'native' ? 'Straight to your computer' : 'Your private Tailscale network'}</dd></div>
    </dl>
    <div className="rm-card">
      <span className="rm-card-icon"><Download size={18} aria-hidden="true" /></span>
      <div><strong>Install Retinue on this device</strong><small>On iPhone choose Share, then “Add to Home Screen”. On Android choose “Install app” in the browser menu. It opens full screen like an app.</small></div>
    </div>
    <PushCard />
    <p className="rm-hint rm-device-hint">What this device may do is set on the computer, in Settings › Remote. An {noun} that needs approval waits there unless this device may approve.</p>
    <button type="button" className="rm-danger" onClick={onLogout}><LogOut size={16} aria-hidden="true" />Sign out of {me.host.name}</button>
  </section>
}
