import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { usePopoverDismiss } from './ComposerControls'
import { UsagePanel } from './QuotaBar'
import { UsageRing } from './UsageRing'
import { useUsageDisplay } from './usageDisplay'
import { mostPressingWindow, quotaRows, quotaTone, resetIn, stackedWindows, updatedAgo, type QuotaAccount, type QuotaProviderRow, type QuotaWindowRow } from './quotaModel'
import './sidebarUsage.css'

/** Windows worth showing now: a reset time that has passed is no longer current, so its number is not shown. */
export function usableWindows(row: QuotaProviderRow, now = Date.now()): QuotaWindowRow[] {
  return row.windows.filter((window) => {
    if (!window.resetsAt) return true
    const time = Date.parse(window.resetsAt)
    return Number.isNaN(time) || time > now
  })
}

/**
 * Rows with at least one usable window. A failed check with an earlier reading
 * keeps its last numbers (marked stale), quieter and with their age; fresh rows
 * come first.
 */
export function currentReadings(rows: QuotaProviderRow[], now = Date.now()): QuotaProviderRow[] {
  return rows
    .map((row) => ({ row, windows: usableWindows(row, now) }))
    .filter(({ windows }) => windows.length > 0)
    .sort((a, b) => Number(a.row.stale) - Number(b.row.stale))
    .map(({ row, windows }) => (windows.length === row.windows.length ? row : { ...row, windows }))
}

export type UsageGap = { reason: string; detail: string; action: 'settings' | 'panel' }

/** The one short line shown in the card's place when no number can be shown, with what to do about it. */
export function usageGap(row: QuotaProviderRow | undefined): UsageGap {
  if (!row) return { reason: 'Usage is unavailable', detail: 'Open usage to check again.', action: 'panel' }
  if (row.readOff) return { reason: 'Usage reading is off', detail: 'Open Settings to turn usage reading on.', action: 'settings' }
  if (row.signedOut) return { reason: 'Sign in to see usage', detail: 'Open usage to see how to sign in.', action: 'panel' }
  if (row.status === 'No subscription') return { reason: 'No usage plan', detail: 'Open usage for details.', action: 'panel' }
  if (row.status === 'Unreadable' || row.status === 'Protocol') return { reason: 'Usage is unreadable', detail: 'Open usage to refresh.', action: 'panel' }
  if (row.status === 'Timed out') return { reason: 'Usage timed out', detail: 'Open usage to refresh.', action: 'panel' }
  if (row.windows.length > 0) return { reason: 'Usage is out of date', detail: 'Open usage to refresh.', action: 'panel' }
  return { reason: 'Usage is unavailable', detail: 'Open usage to refresh.', action: 'panel' }
}

/**
 * One still line at the foot of the sidebar: the limit closest to running out,
 * across every coding agent. Clicking it opens the Usage panel with the rest.
 * The card keeps its place whenever the usage bar is on: with no usable reading
 * it says why in one short line instead of vanishing.
 */
export { stackedWindows } from './quotaModel'


export function SidebarUsage({ provider, accountId, quotas, accounts = [], refreshing, onRefresh, onOpenDetails, onTurnOn }: { /** Professional mode: the provider of the conversation open now. Its 5-hour and weekly limits are shown instead of the one closest to running out. */ provider?: string | null; /** The bot's named account, when it has one. */ accountId?: string | null; quotas: Record<string, unknown>[]; accounts?: readonly QuotaAccount[]; refreshing: boolean; onRefresh: () => void; onOpenDetails: () => void; onTurnOn?: () => void }) {
  const [now, setNow] = useState(() => Date.now())
  const [panelAt, setPanelAt] = useState<CSSProperties | null>(null)
  // The owner's left/used choice on the Usage panel applies here too; the tone stays on used.
  const [showUsed] = useUsageDisplay()
  const word = showUsed ? 'used' : 'left'
  const value = (item: QuotaWindowRow) => showUsed ? item.usedPercent : item.remainingPercent
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000)
    return () => window.clearInterval(timer)
  }, [])
  const close = (restoreFocus: boolean) => { setPanelAt(null); if (restoreFocus) requestAnimationFrame(() => triggerRef.current?.focus()) }
  usePopoverDismiss(panelAt !== null, rootRef, close)
  const rows = quotaRows(quotas, [], accounts)
  const readings = currentReadings(rows, now)
  // Professional mode shows the open bot's own account only: a named account
  // never borrows another account's bar.
  const ownRow = provider ? rows.find((item) => item.provider === provider && item.accountId === (accountId ?? '')) : undefined
  const own = provider ? readings.find((item) => item.provider === provider && item.accountId === (accountId ?? '')) : undefined
  const pressing = provider ? (own ? mostPressingWindow([own]) : null) : mostPressingWindow(readings)
  const toggle = () => {
    if (panelAt) { close(false); return }
    const rect = triggerRef.current?.getBoundingClientRect()
    // The panel grows upwards from the sidebar line; cap it at the space above
    // that line so it can never run past the top of a short window.
    setPanelAt(rect ? { position: 'fixed', left: rect.left, bottom: window.innerHeight - rect.top + 6, maxHeight: Math.max(240, rect.top - 18), transformOrigin: 'bottom left' } : {})
  }
  if (!pressing) {
    const gapRow = provider ? ownRow : (rows.find((row) => row.readOff) ?? rows.find((row) => row.signedOut) ?? rows[0])
    const gap = usageGap(gapRow)
    const open = () => { if (gap.action === 'settings' && onTurnOn) onTurnOn(); else toggle() }
    const gapProvider = provider ?? gapRow?.provider ?? ''
    return <div ref={rootRef} className="sidebar-usage-root">
      <button ref={triggerRef} type="button" className="sidebar-usage foot-row ring usage-empty" onClick={open} aria-haspopup="dialog" aria-expanded={panelAt !== null} aria-label={`${gap.reason}. ${gap.detail}`} title={`${gap.reason}. ${gap.detail}`} data-tour="usage">
        {gapProvider && <UsageRing provider={gapProvider} windows={[]} fill={() => 0} size={40} />}
        <span className="usage-empty-line">{gap.reason}</span>
      </button>
      {panelAt && <UsagePanel rows={rows} refreshing={refreshing} onRefresh={onRefresh} onRefreshQuota={onRefresh} style={panelAt} onOpenDetails={() => { close(false); onOpenDetails() }} onTurnOn={onTurnOn ? () => { close(false); onTurnOn() } : undefined} />}
    </div>
  }
  const { row, window: reading } = pressing
  const stacked = provider !== undefined && own ? stackedWindows(own) : null
  const reset = resetIn(reading.resetsAt, now)
  const age = row.stale ? updatedAgo(row.fetchedAt, now) : null
  const lastReading = row.stale ? `. Last reading${age ? `. ${age}` : ', kept from earlier'}` : ''
  const summary = `${row.name}${row.accountLabel ? ` (${row.accountLabel})` : ''} ${reading.label}: ${value(reading)}% ${word}${reset ? `, resets in ${reset}` : ''}${lastReading}`
  // Owner, 13 December 2026: the sidebar's usage is a ring split in two (session on top, weekly below) with the
  // provider's logo in the middle, and the two readings beside it. A provider with one window gets a whole ring.
  // Monthly and the rest wait in the panel this opens.
  const shown = stacked ?? stackedWindows(row)
  const shortName = (item: QuotaWindowRow) => item.short === '5h' ? 'Session' : item.short === 'wk' ? 'Weekly' : (item.label.split(' · ').at(-1) ?? item.label)
  return <div ref={rootRef} className="sidebar-usage-root">
    <button ref={triggerRef} type="button" className={`sidebar-usage foot-row ring${row.stale ? ' is-stale' : ''}`} onClick={toggle} aria-haspopup="dialog" aria-expanded={panelAt !== null} aria-label={`${row.name}${row.accountLabel ? ` (${row.accountLabel})` : ''}: ${shown.map((item) => `${shortName(item)} ${value(item)}% ${word}`).join(', ')}${lastReading}. Open usage`} title={summary} data-tour="usage">
      {/* Keyed by provider and account: opening an employee on another coding agent swaps the reading with a short
          cross-fade, in both modes (owner, 14 December 2026: "it should dynamically, in a smooth animation, change"). */}
      <span key={`${row.provider}:${row.accountId ?? ''}`} className="usage-swap">
      <UsageRing provider={row.provider} windows={shown} fill={value} size={40} />
      <span className="usage-ring-lines">{shown.map((item) => {
        const left = resetIn(item.resetsAt, now)
        return <span key={item.key} className="usage-ring-line">
          <em>{shortName(item)}</em>
          <b className={`sidebar-usage-value tone-${quotaTone(item.usedPercent)}`}>{value(item)}%</b><small className="usage-ring-word">{word}</small>
          {left && <span className="usage-ring-reset">{left}</span>}
        </span>
      })}</span>
      </span>
    </button>
    {panelAt && <UsagePanel rows={rows} refreshing={refreshing} onRefresh={onRefresh} onRefreshQuota={onRefresh} style={panelAt} onOpenDetails={() => { close(false); onOpenDetails() }} onTurnOn={onTurnOn ? () => { close(false); onTurnOn() } : undefined} />}
  </div>
}
