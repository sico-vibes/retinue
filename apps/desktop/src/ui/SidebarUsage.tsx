import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { usePopoverDismiss } from './ComposerControls'
import { UsagePanel } from './QuotaBar'
import { UsageRing } from './UsageRing'
import { useUsageDisplay } from './usageDisplay'
import { mostPressingWindow, quotaRows, quotaTone, resetIn, stackedWindows, type QuotaAccount, type QuotaProviderRow, type QuotaWindowRow } from './quotaModel'
import './sidebarUsage.css'

/** Current, accurate readings only: stale readings and failed checks are left out of the glance. */
export function currentReadings(rows: QuotaProviderRow[]): QuotaProviderRow[] {
  return rows.filter((row) => !row.stale && !row.status && row.windows.length > 0)
}

/**
 * One still line at the foot of the sidebar: the limit closest to running out,
 * across every coding agent. Clicking it opens the Usage panel with the rest.
 * With no reading it renders nothing.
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
  const readings = currentReadings(rows)
  // Professional mode shows the open bot's own account only: a named account
  // never borrows another account's bar.
  const own = provider ? readings.find((item) => item.provider === provider && item.accountId === (accountId ?? '')) : undefined
  const pressing = provider ? (own ? mostPressingWindow([own]) : null) : mostPressingWindow(readings)
  if (!pressing) return null
  const { row, window: reading } = pressing
  const stacked = provider !== undefined && own ? stackedWindows(own) : null
  const reset = resetIn(reading.resetsAt, now)
  const summary = `${row.name}${row.accountLabel ? ` (${row.accountLabel})` : ''} ${reading.label}: ${value(reading)}% ${word}${reset ? `, resets in ${reset}` : ''}`
  // The panel is wider than the sidebar, so it is placed against the window rather than inside the column.
  const toggle = () => {
    if (panelAt) { close(false); return }
    const rect = triggerRef.current?.getBoundingClientRect()
    // The panel grows upwards from the sidebar line; cap it at the space above
    // that line so it can never run past the top of a short window.
    setPanelAt(rect ? { position: 'fixed', left: rect.left, bottom: window.innerHeight - rect.top + 6, maxHeight: Math.max(240, rect.top - 18), transformOrigin: 'bottom left' } : {})
  }
  // Owner, 13 December 2026: the sidebar's usage is a ring split in two (session on top, weekly below) with the
  // provider's logo in the middle, and the two readings beside it. A provider with one window gets a whole ring.
  // Monthly and the rest wait in the panel this opens.
  const shown = stacked ?? stackedWindows(row)
  const shortName = (item: QuotaWindowRow) => item.short === '5h' ? 'Session' : item.short === 'wk' ? 'Weekly' : (item.label.split(' · ').at(-1) ?? item.label)
  return <div ref={rootRef} className="sidebar-usage-root">
    <button ref={triggerRef} type="button" className="sidebar-usage foot-row ring" onClick={toggle} aria-haspopup="dialog" aria-expanded={panelAt !== null} aria-label={`${row.name}${row.accountLabel ? ` (${row.accountLabel})` : ''}: ${shown.map((item) => `${shortName(item)} ${value(item)}% ${word}`).join(', ')}. Open usage`} title={summary} data-tour="usage">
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
