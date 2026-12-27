import { lazy, Suspense, useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { Bot, ChevronDown, Plus, Radio, RotateCcw, SquareTerminal, X } from 'lucide-react'
import { rpc, terminalClose, terminalList, terminalOpen, type TerminalShell } from '../tauri'
import { ConfirmDialog } from './ConfirmDialog'
import { forgetTerminal, startTerminalHub } from './terminalHub'
import type { Session } from '../types'
import { usePlatform } from '../transport/platform'
import { BotCommands, botCommands } from './BotCommands'
import { findLiveTool, LiveToolView, readLiveTool, type LiveToolSnapshot, type LiveToolTarget } from './LiveToolView'
import './terminal.css'

// xterm is about a third of a megabyte: it loads with the first shell, not with the app.
const TerminalView = lazy(() => import('./TerminalView'))

type Tab = { id: string; shell: string; cwd: string; exited: boolean; exitCode: number | null }
type ToolTab = LiveToolTarget & { key: string }
export type WatchToolRequest = { target: LiveToolTarget; nonce: number }

const HEIGHT_KEY = 'retinue.terminal.height'
const MIN_HEIGHT = 140
const SHELLS: Array<{ id: TerminalShell; label: string }> = [{ id: 'powershell', label: 'PowerShell' }, { id: 'pwsh', label: 'PowerShell 7' }, { id: 'cmd', label: 'Command Prompt' }, { id: 'git-bash', label: 'Git Bash' }]
/** The daemon's Linux ids: the owner's login shell by its own name. */
const UNIX_SHELLS: Array<{ id: TerminalShell; label: string }> = [{ id: 'bash', label: 'Bash' }, { id: 'zsh', label: 'Zsh' }, { id: 'fish', label: 'Fish' }, { id: 'sh', label: 'Shell' }]
const shellLabel = (id: string) => [...SHELLS, ...UNIX_SHELLS].find((shell) => shell.id === id)?.label ?? 'Shell'
const folderOf = (path: string) => path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path

function storedHeight() {
  try { const value = Number(window.localStorage.getItem(HEIGHT_KEY)); return Number.isFinite(value) && value >= MIN_HEIGHT ? value : 280 } catch { return 280 }
}

/**
 * Real shells in the selected project's folder (the daemon's own terminal, so a browser tab on this
 * computer sees the same shells). The dock stays mounted while hidden, so closing it does not end a
 * running command; closing a tab does.
 */
export function TerminalDock({ open, projectPath, sessionId, onHide, onError, session, sessions, botName = 'The employee', watchRequest = null }: { open: boolean; projectPath: string | null; sessionId: string | null; onHide: () => void; onError: (message: string) => void; session?: Session | null; sessions?: readonly Session[]; botName?: string; watchRequest?: WatchToolRequest | null }) {
  const platform = usePlatform()
  const shells = platform.os === 'linux' ? UNIX_SHELLS : SHELLS
  const defaultShell: TerminalShell | undefined = platform.os === 'linux' ? undefined : 'powershell'
  const [tabs, setTabs] = useState<Tab[]>([])
  const [toolTabs, setToolTabs] = useState<ToolTab[]>([])
  const [activeToolKey, setActiveToolKey] = useState<string | null>(null)
  const [botView, setBotView] = useState(false)
  const commandCount = botCommands(session).length
  const [activeId, setActiveId] = useState<string | null>(null)
  const [height, setHeight] = useState(storedHeight)
  const [menu, setMenu] = useState(false)
  const [busy, setBusy] = useState(false)
  const dock = useRef<HTMLElement | null>(null)
  const menuRef = useRef<HTMLDivElement | null>(null)
  const adopting = useRef(false)
  /** The shells that already run are known: only then can an empty dock start one. */
  const [adopted, setAdopted] = useState(false)
  const opening = useRef(false)
  const lastWatchNonce = useRef(0)
  const lastSeenTools = useRef<Map<string, LiveToolSnapshot>>(new Map())

  // Open or focus a read-only live tab for a tool clicked from "Running now", without touching shell tabs.
  useEffect(() => {
    if (!watchRequest || watchRequest.nonce === lastWatchNonce.current) return
    lastWatchNonce.current = watchRequest.nonce
    const { target } = watchRequest
    const key = `${target.sessionId}:${target.toolId}`
    setToolTabs((current) => current.some((tab) => tab.key === key)
      ? current.map((tab) => (tab.key === key ? { ...tab, ...target } : tab))
      : [...current, { ...target, key }])
    setBotView(false)
    setActiveToolKey(key)
  }, [watchRequest])

  // Terminals that outlived a reload of the page are still running in the daemon; pick them up again.
  useEffect(() => {
    if (adopting.current) return
    adopting.current = true
    void startTerminalHub().then(() => terminalList(sessionId)).then((list) => {
      const running = list.filter((item) => item.running)
      if (!running.length) return
      setTabs((current) => [...current, ...running.filter((item) => !current.some((tab) => tab.id === item.id)).map((item): Tab => ({ id: item.id, shell: item.shell, cwd: item.cwd, exited: false, exitCode: null }))])
      setActiveId((current) => current ?? running[0]!.id)
    }).catch(() => undefined).finally(() => setAdopted(true))
  }, [])

  const create = useCallback(async (shell: TerminalShell | undefined, cwd?: string) => {
    const root = cwd ?? projectPath
    if (!root || !sessionId || opening.current) return
    opening.current = true
    setBusy(true)
    try {
      await startTerminalHub()
      const info = await terminalOpen(sessionId, { shell, cwd: cwd ?? null })
      setTabs((current) => [...current, { id: info.id, shell: info.shell, cwd: info.cwd, exited: false, exitCode: null }])
      setBotView(false)
      setActiveToolKey(null)
      setActiveId(info.id)
    } catch (reason) {
      onError(reason instanceof Error ? reason.message : String(reason))
    } finally { opening.current = false; setBusy(false) }
  }, [projectPath, sessionId, onError])

  // Showing the dock with nothing in it starts one shell. Do not auto-spawn one when opening a live tool tab.
  useEffect(() => { if (open && adopted && !tabs.length && !toolTabs.length && !watchRequest && projectPath && sessionId && !busy) void create(defaultShell) }, [open, adopted, projectPath, sessionId]) // eslint-disable-line react-hooks/exhaustive-deps

  const closeToolTab = useCallback((key: string) => {
    setToolTabs((current) => {
      const next = current.filter((tab) => tab.key !== key)
      setActiveToolKey((active) => (active === key ? next[next.length - 1]?.key ?? null : active))
      return next
    })
  }, [])

  const closeTab = useCallback((id: string) => {
    void terminalClose(id).catch(() => undefined)
    forgetTerminal(id)
    setTabs((current) => {
      const next = current.filter((tab) => tab.id !== id)
      setActiveId((active) => (active === id ? next[next.length - 1]?.id ?? null : active))
      return next
    })
  }, [])

  /** The terminal that is asked about before it is closed, because a program still runs in it. */
  const [closing, setClosing] = useState<Tab | null>(null)
  const askToClose = useCallback(async (tab: Tab) => {
    if (tab.exited) { closeTab(tab.id); return }
    // No answer, or a slow one, never stands in the way of closing.
    const running = await Promise.race([
      (async () => (await rpc<{ running?: boolean | null }>('terminal.busy', { id: tab.id }))?.running === true)().catch(() => false),
      new Promise<boolean>((resolve) => window.setTimeout(() => resolve(false), 800)),
    ])
    if (running) setClosing(tab); else closeTab(tab.id)
  }, [closeTab])

  const restart = useCallback(async (tab: Tab) => {
    const shell = [...SHELLS, ...UNIX_SHELLS].find((item) => item.id === tab.shell)?.id ?? defaultShell
    closeTab(tab.id)
    await create(shell, tab.cwd)
  }, [closeTab, create, defaultShell])

  useEffect(() => {
    if (!menu) return
    const onDown = (event: PointerEvent) => { if (!menuRef.current?.contains(event.target as Node)) setMenu(false) }
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') setMenu(false) }
    document.addEventListener('pointerdown', onDown, true)
    document.addEventListener('keydown', onKey, true)
    return () => { document.removeEventListener('pointerdown', onDown, true); document.removeEventListener('keydown', onKey, true) }
  }, [menu])

  const startResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    event.preventDefault()
    const handle = event.currentTarget
    handle.setPointerCapture(event.pointerId)
    const startY = event.clientY
    const startHeight = height
    const limit = () => Math.max(MIN_HEIGHT, Math.round((dock.current?.parentElement?.clientHeight ?? 800) * 0.7))
    const move = (next: PointerEvent) => setHeight(Math.min(limit(), Math.max(MIN_HEIGHT, startHeight + (startY - next.clientY))))
    const end = () => {
      handle.removeEventListener('pointermove', move)
      handle.removeEventListener('pointerup', end)
      handle.removeEventListener('pointercancel', end)
      setHeight((value) => { try { window.localStorage.setItem(HEIGHT_KEY, String(value)) } catch { /* private mode */ } return value })
    }
    handle.addEventListener('pointermove', move)
    handle.addEventListener('pointerup', end)
    handle.addEventListener('pointercancel', end)
  }
  const resizeByKey = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    const step = event.key === 'ArrowUp' ? 24 : event.key === 'ArrowDown' ? -24 : 0
    if (!step) return
    event.preventDefault()
    setHeight((value) => { const next = Math.max(MIN_HEIGHT, value + step); try { window.localStorage.setItem(HEIGHT_KEY, String(next)) } catch { /* private mode */ } return next })
  }

  const active = tabs.find((tab) => tab.id === activeId) ?? null
  const allSessions = sessions ?? (session ? [session] : [])
  const snapshotFor = (tab: ToolTab): LiveToolSnapshot => {
    const live = readLiveTool(findLiveTool(allSessions, tab.sessionId, tab.toolId), tab.label)
    if (live) {
      lastSeenTools.current.set(tab.key, live)
      return live
    }
    const cached = lastSeenTools.current.get(tab.key)
    if (cached) return cached
    return { command: tab.label, output: '', result: '', error: '', state: 'done', exitCode: null, masked: false }
  }
  const activeToolTab = activeToolKey ? toolTabs.find((tab) => tab.key === activeToolKey) ?? null : null
  const activeToolSnapshot = activeToolTab ? snapshotFor(activeToolTab) : null

  return <section ref={dock} className="terminal-dock" hidden={!open} style={{ height }} aria-label="Terminal">
    <div className="terminal-resize" role="separator" aria-orientation="horizontal" aria-label="Resize terminal" aria-valuenow={height} aria-valuemin={MIN_HEIGHT} tabIndex={0} onPointerDown={startResize} onKeyDown={resizeByKey} />
    <header className="terminal-head">
      <div className="terminal-tabs" role="tablist" aria-label="Terminals">
        {tabs.map((tab) => {
          const selected = tab.id === activeId && !botView && !activeToolKey
          return <div key={tab.id} className={`terminal-tab${selected ? ' active' : ''}${tab.exited ? ' exited' : ''}`}>
            <button type="button" role="tab" aria-selected={selected} className="terminal-tab-button" onClick={() => { setBotView(false); setActiveToolKey(null); setActiveId(tab.id) }} title={tab.cwd}><SquareTerminal size={13} aria-hidden="true" /><span>{shellLabel(tab.shell)}</span><small>{folderOf(tab.cwd)}</small></button>
            <button type="button" className="terminal-tab-close" aria-label={`Close ${shellLabel(tab.shell)} in ${folderOf(tab.cwd)}`} title="Close terminal" onClick={() => void askToClose(tab)}><X size={12} aria-hidden="true" /></button>
          </div>
        })}
        {toolTabs.map((tab) => {
          const snap = snapshotFor(tab)
          const selected = tab.key === activeToolKey
          const finished = snap.state !== 'running'
          const tag = snap.state === 'running' ? 'Live' : snap.state === 'failed' ? 'Failed' : snap.state === 'stopped' ? 'Stopped' : 'Done'
          return <div key={tab.key} className={`terminal-tab live-tool-tab${selected ? ' active' : ''}${finished ? ' exited' : ''}`}>
            <button type="button" role="tab" aria-selected={selected} className="terminal-tab-button" onClick={() => { setBotView(false); setActiveToolKey(tab.key) }} title={`Live from the agent (read-only): ${snap.command}`}><Radio size={12} aria-hidden="true" /><span>{tab.label}</span><small>{tag}</small></button>
            <button type="button" className="terminal-tab-close" aria-label={`Close live view for ${tab.label}`} title="Close live view" onClick={() => closeToolTab(tab.key)}><X size={12} aria-hidden="true" /></button>
          </div>
        })}
        {session && <div className={`terminal-tab${botView && !activeToolKey ? ' active' : ''}`}>
          <button type="button" role="tab" aria-selected={botView && !activeToolKey} className="terminal-tab-button" title={`Commands ${botName} ran, read only`} onClick={() => { setActiveToolKey(null); setBotView(true) }}><Bot size={13} aria-hidden="true" /><span>{botName}</span><small>{commandCount}</small></button>
        </div>}
      </div>
      <div className="terminal-actions">
        <div className="terminal-new" ref={menuRef}>
          <button type="button" className="terminal-icon" aria-label="New terminal" title={projectPath && sessionId ? `New terminal in ${folderOf(projectPath)}` : 'Open a conversation in a project first'} disabled={!projectPath || !sessionId || busy} onClick={() => void create(defaultShell)}><Plus size={14} aria-hidden="true" /></button>
          <button type="button" className="terminal-icon small" aria-label="Choose a shell" aria-haspopup="menu" aria-expanded={menu} disabled={!projectPath || !sessionId || busy} onClick={() => setMenu((value) => !value)}><ChevronDown size={12} aria-hidden="true" /></button>
          {menu && <div className="menu-surface terminal-menu" role="menu">{shells.map((shell) => <button type="button" role="menuitem" className="menu-item" key={shell.id} onClick={() => { setMenu(false); void create(shell.id) }}>{shell.label}</button>)}</div>}
        </div>
        <button type="button" className="terminal-icon" aria-label="Hide terminal" title="Hide terminal (Ctrl+` or Shift+Esc). Commands keep running." onClick={onHide}><X size={14} aria-hidden="true" /></button>
      </div>
    </header>
    <div className="terminal-body">
      {tabs.length > 0 && <Suspense fallback={null}>{tabs.map((tab) => <TerminalView key={tab.id} tabId={tab.id} label={`${shellLabel(tab.shell)} terminal in ${folderOf(tab.cwd)}`} active={tab.id === activeId && open && !botView && !activeToolKey} onFocusLost={onHide} onExit={(exit) => setTabs((current) => current.map((item) => (item.id === tab.id ? { ...item, exited: true, exitCode: exit.exitCode } : item)))} />)}</Suspense>}
      {activeToolTab && activeToolSnapshot && <LiveToolView target={activeToolTab} snapshot={activeToolSnapshot} />}
      {botView && !activeToolKey && session && <BotCommands session={session} botName={botName} />}
      {!botView && !activeToolKey && !tabs.length && <div className="terminal-empty">{projectPath ? (busy ? 'Starting a terminal…' : 'No terminal is open.') : 'Open a conversation in a project to start a terminal in its folder.'}</div>}
      {!botView && !activeToolKey && active?.exited && <div className="terminal-exited" role="status"><span>The shell ended{active.exitCode === null ? '' : ` with code ${active.exitCode}`}.</span><button type="button" className="secondary-button small" onClick={() => void restart(active)}><RotateCcw size={12} aria-hidden="true" />Restart</button></div>}
    </div>
    {closing && <ConfirmDialog tone="warning" title="A program is still running in this terminal" body="Closing the terminal ends it." confirmLabel="Close terminal" cancelLabel="Keep it open" onConfirm={() => { closeTab(closing.id); setClosing(null) }} onCancel={() => setClosing(null)} />}
  </section>
}
