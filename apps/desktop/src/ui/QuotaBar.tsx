// Plan limits in two places, one set of parts: the Usage panel the sidebar's
// usage line opens, and the Usage page's Limits view. Values come only from
// daemon quota snapshots; unknown windows stay unknown. The window model and
// the hatched refill follow T3 Code's Usage -> Limits page
// (UsageLimitsPooled.tsx:418-459), rebuilt in Retinue's own parts.
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { createPortal } from 'react-dom'
import { ArrowRight, Check, RefreshCw, RotateCw, Ticket, X } from 'lucide-react'
import { rpc } from '../tauri'
import { messageOf } from './appText'
import { ProviderLogo } from './providerBrand'
import { quotaTone, resetIn, stackedWindows, updatedAgo, windowElapsedPercent, type QuotaProviderRow, type QuotaWindowRow, type QuotaResetOption } from './quotaModel'
import { UsageRing } from './UsageRing'
import { useUsageDisplay } from './usageDisplay'

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`
const creditExpiry = (value: string) => new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' }).format(new Date(value))

/** A thin bar of how much is shown. `pace` marks the window's elapsed time; the hatched part is the refill. */
export function LimitMeter({ percent, fill = null, pace = null, refill = 0, stale = false }: { /** Used percentage: the tone and the hatch's ceiling. */ percent: number; /** What the bar fills with; the sidebar and old callers fill with used. */ fill?: number | null; pace?: number | null; refill?: number; stale?: boolean }) {
  const used = Math.max(0, Math.min(100, percent))
  const shown = Math.max(0, Math.min(100, fill ?? used))
  const hatch = stale ? 0 : Math.min(100 - used, Math.max(0, refill))
  return <i className={`quota-meter tone-${quotaTone(used)}`} aria-hidden="true">
    <b style={{ width: `${shown}%` }} />
    {hatch > 0 && <span className="quota-refill" style={{ width: `${hatch}%` }} />}
    {pace !== null && <u style={{ left: `${pace}%` }} />}
  </i>
}

/** One limit on one row: its name, the big percentage (a toggle for the whole panel), the meter, pace and reset chip. */
export function LimitRow({ window, stale = false, now }: { window: QuotaWindowRow; stale?: boolean; now?: number }) {
  const [showUsed, setShowUsed] = useUsageDisplay()
  // A stale reading's reset has usually passed, so neither it nor the pace is shown.
  const reset = stale ? null : resetIn(window.resetsAt, now)
  const pace = stale ? null : windowElapsedPercent(window, now)
  const shown = showUsed ? window.usedPercent : window.remainingPercent
  return <div className="limit-row" data-kind={window.kind}>
    <span className="limit-name" title={window.label}>{window.label}</span>
    <button type="button" className={`limit-value${showUsed ? ' used' : ''}`} onClick={() => setShowUsed(!showUsed)} aria-pressed={showUsed} aria-label={`${shown}% ${showUsed ? 'used' : 'left'}. Show percent ${showUsed ? 'left' : 'used'}`} title={`Show percent ${showUsed ? 'left' : 'used'}`}>
      <b>{shown}%</b><small> {showUsed ? 'used' : 'left'}</small>
    </button>
    <LimitMeter percent={window.usedPercent} fill={shown} pace={pace} refill={window.refillPercent} stale={stale} />
    <span className="limit-pace">{pace === null ? '' : `${pace}% through`}</span>
    <span className="limit-reset" title={reset ? `Resets in ${reset}` : undefined}>{reset ? <><RotateCw size={11} aria-hidden="true" />{reset}</> : ''}</span>
  </div>
}

type ResetCard = { id: string; title: string; detail: string; provider: string; accountId: string; creditId: string | null }
type ResetChoice = Pick<QuotaResetOption, 'creditId' | 'label' | 'description' | 'availableCount' | 'expiresAt'>

const OUTCOMES: Record<string, string> = {
  reset: 'Reset applied. Your limits have cleared.',
  nothingToReset: 'Nothing to reset right now.',
  noCredit: 'No reset credit left.',
  alreadyRedeemed: 'That credit was already used.',
  rateLimited: 'The provider is rate limiting resets. Try again soon.',
  coolingDown: 'Resets are cooling down. Try again later.',
  unconfirmed: 'The reset could not be confirmed. Check the bars in a moment.',
}

/** The card's answer: what was spent, or that nothing was. */
function outcomeText(decision: string, reply: Record<string, unknown>) {
  if (decision === 'deny' || reply.status === 'denied') return 'Denied. Nothing was spent.'
  const outcome = typeof reply.outcome === 'string' ? reply.outcome : ''
  if (OUTCOMES[outcome]) return OUTCOMES[outcome]
  return reply.status === 'spent' ? 'Reset applied.' : 'Nothing was spent.'
}

/**
 * Reset credits: the count, a "Use a reset" action, the daemon's owner card, and
 * only then Approve or Deny. The card is the spend's gate, never a direct call.
 */
export function ResetCredits({ row, onRefreshQuota }: { row: QuotaProviderRow; onRefreshQuota?: () => void }) {
  const [open, setOpen] = useState(false)
  const [choice, setChoice] = useState<ResetChoice | null>(null)
  const [card, setCard] = useState<ResetCard | null>(null)
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState<string | null>(null)
  const dialog = useRef<HTMLElement>(null)
  const credits = row.resetCredits
  const options = credits?.options.filter((option) => option.availableCount > 0) ?? []
  const close = () => { if (busy) return; setOpen(false); setCard(null) }

  useEffect(() => {
    if (!open) return
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') close() }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })
  useEffect(() => { if (open) dialog.current?.focus() }, [open])

  if (!credits || credits.availableCount === 0) {
    return status ? <p className="usage-credit-status" role="status">{status}</p> : null
  }

  const begin = () => {
    setStatus(null)
    setCard(null)
    setChoice(options[0] ?? null)
    setOpen(true)
  }

  const request = async () => {
    setBusy(true)
    setStatus(null)
    try {
      const reply = await rpc<{ status?: string; approval?: ResetCard }>('quota.consumeResetCredit', {
        provider: row.provider,
        accountId: row.accountId || undefined,
        creditId: choice?.creditId,
      })
      if (reply?.approval?.id) setCard(reply.approval)
      else setStatus('The reset card could not be shown. Nothing was spent.')
    } catch (reason) {
      setStatus(messageOf(reason))
    } finally {
      setBusy(false)
    }
  }

  const decide = async (decision: 'approve' | 'deny') => {
    if (!card) return
    setBusy(true)
    try {
      const reply = await rpc<Record<string, unknown>>('quota.consumeResetCredit', { approvalId: card.id, decision })
      setCard(null)
      setOpen(false)
      setStatus(outcomeText(decision, reply ?? {}))
      if (reply?.status === 'spent') onRefreshQuota?.()
    } catch (reason) {
      setStatus(messageOf(reason))
    } finally {
      setBusy(false)
    }
  }

  return <>
    <div className="usage-credits">
      <span className="usage-credits-count"><Ticket size={13} aria-hidden="true" />{plural(credits.availableCount, 'reset credit', 'reset credits')}</span>
      <button type="button" className="usage-credit-use" onClick={begin}>Use a reset</button>
    </div>
    {status && <p className="usage-credit-status" role="status">{status}</p>}
    {open && createPortal(<div className="sheet-backdrop usage-reset-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
      <section ref={dialog} className="blob-dialog usage-reset-dialog" role="dialog" aria-modal="true" aria-labelledby="usage-reset-title" aria-busy={busy || undefined} tabIndex={-1} data-dialog-initial-focus>
        <header className="usage-reset-head">
          <h2 id="usage-reset-title">{card ? card.title : 'Use a reset credit?'}</h2>
          <button type="button" className="icon-button" aria-label="Close" onClick={close} disabled={busy}><X size={16} /></button>
        </header>
        {!card && <>
          <p className="usage-reset-lead">{options.length ? 'Choose which reset to spend. It applies to this account and cannot be undone.' : `Spend one ${row.name} reset on this account. It cannot be undone.`}</p>
          {options.length > 0 && <div className="usage-reset-options" role="radiogroup" aria-label="Reset credit">
            {options.map((option) => <button key={option.creditId} type="button" role="radio" aria-checked={choice?.creditId === option.creditId} className={`usage-reset-option${choice?.creditId === option.creditId ? ' chosen' : ''}`} onClick={() => setChoice(option)}>
              <span className="usage-reset-option-label">{choice?.creditId === option.creditId && <Check size={13} aria-hidden="true" />}{option.label}</span>
              <span className="usage-reset-option-count">{plural(option.availableCount, 'credit', 'credits')}</span>
              {option.description && <small>{option.description}</small>}
              {option.expiresAt && <small>Expires {creditExpiry(option.expiresAt)}</small>}
            </button>)}
          </div>}
          <p className="usage-reset-warning">This changes your account. Retinue only spends a credit after you approve its card.</p>
          <div className="blob-dialog-actions">
            <button type="button" className="secondary-button" onClick={close} disabled={busy}>Cancel</button>
            <button type="button" className="primary-button" onClick={() => void request()} disabled={busy || (options.length > 0 && !choice)}>{busy ? 'Asking…' : 'Continue'}</button>
          </div>
        </>}
        {card && <>
          <p className="usage-reset-lead">{card.detail}</p>
          <p className="usage-reset-warning">This changes your account and cannot be undone.</p>
          <div className="blob-dialog-actions">
            <button type="button" className="secondary-button" onClick={() => void decide('deny')} disabled={busy}>Deny</button>
            <button type="button" className="primary-button" onClick={() => void decide('approve')} disabled={busy}>{busy ? 'Spending…' : 'Approve and spend'}</button>
          </div>
        </>}
        {status && <p className="usage-credit-status" role="status">{status}</p>}
      </section>
    </div>, document.body)}
  </>
}

/** A provider's (and account's) name, its limits, and the reason when it has none. */
export function ProviderLimits({ row, onTurnOn, onRefreshQuota, now, ring = false }: { row: QuotaProviderRow; onTurnOn?: () => void; onRefreshQuota?: () => void; now?: number; /** The Usage page: the split ring beside the rows (owner, 13 December 2026). */ ring?: boolean }) {
  const empty = !row.windows.length
  const [showUsed] = useUsageDisplay()
  const fill = (window: QuotaWindowRow) => showUsed ? window.usedPercent : window.remainingPercent
  const ringWindows = stackedWindows(row)
  return <section className={`usage-provider${empty ? ' empty' : ''}${ring && !empty ? ' has-ring' : ''}`} data-provider={row.provider} data-account={row.accountId || undefined}>
    <header>
      <ProviderLogo provider={row.provider} size={16} />
      <span className="usage-provider-title">
        <strong>{row.name}</strong>
        {row.accountLabel && <span className="usage-account" title={`Account: ${row.accountLabel}`}>{row.accountLabel}</span>}
      </span>
      {row.readOff
        ? onTurnOn && <button type="button" className="usage-turn-on" onClick={onTurnOn}>Open Settings</button>
        : (row.stale || empty) && <span className="usage-provider-status" title={row.windows.length ? `${row.status}. Showing the last reading.` : row.signedOut ? 'Sign in with this coding agent, then refresh.' : 'Check the coding agent, then refresh.'}>{row.windows.length ? 'Last reading' : row.status ?? 'Unavailable'}</span>}
    </header>
    {row.readOff && <p className="usage-off">Usage reading is off. Turn it on in Settings.</p>}
    {!row.readOff && empty && <p className="usage-off">{row.signedOut ? 'Signed out. Sign in with this coding agent in Settings.' : row.status === 'Unavailable' || !row.status ? 'Usage is unavailable. Retinue will try again.' : 'No limits were reported.'}</p>}
    {ring && !empty
      ? <div className="usage-provider-body">
        <UsageRing provider={row.provider} windows={ringWindows} fill={fill} size={76} label={`${row.name}: ${ringWindows.map((window) => `${window.label} ${fill(window)}% ${showUsed ? 'used' : 'left'}`).join(', ')}`} />
        <div className="usage-provider-rows">{row.windows.map((window) => <LimitRow key={window.key} window={window} stale={row.stale} now={now} />)}</div>
      </div>
      : row.windows.map((window) => <LimitRow key={window.key} window={window} stale={row.stale} now={now} />)}
    {!row.readOff && <ResetCredits row={row} onRefreshQuota={onRefreshQuota} />}
  </section>
}

/** The newest check across the providers, for the panel's one "Updated" line. */
function newestUpdate(rows: readonly QuotaProviderRow[]) {
  const times = rows.flatMap((row) => row.fetchedAt ? [row.fetchedAt] : []).sort()
  return updatedAgo(times.at(-1) ?? null)
}

/** The quick look: every provider and account at once, nothing hidden behind hover or a mode. */
export function UsagePanel({ rows, refreshing, onRefresh, onOpenDetails, onTurnOn, onRefreshQuota, style }: { rows: QuotaProviderRow[]; refreshing: boolean; onRefresh: () => void; onOpenDetails: () => void; onTurnOn?: () => void; onRefreshQuota?: () => void; style?: CSSProperties }) {
  const panel = useRef<HTMLDivElement>(null)
  useEffect(() => { panel.current?.focus({ preventScroll: true, focusVisible: false } as FocusOptions) }, [])
  const updated = newestUpdate(rows)
  return <div ref={panel} className="usage-popover" role="dialog" aria-label="Plan usage" tabIndex={-1} style={style}>
    {rows.length === 0 && <p className="usage-rows-empty">Claude Code, Codex, OpenCode, Grok Build and Antigravity report their plan limits here.</p>}
    <div className="usage-popover-rows">{rows.map((row) => <ProviderLimits key={row.key} row={row} onTurnOn={onTurnOn} onRefreshQuota={onRefreshQuota} />)}</div>
    <footer className="usage-popover-foot">
      <button type="button" className="usage-popover-refresh" aria-label="Refresh plan usage" title="Refresh" disabled={refreshing} onClick={onRefresh}><RefreshCw size={13} className={refreshing ? 'spinning' : ''} aria-hidden="true" /></button>
      <span>{updated ?? ''}</span>
      <button type="button" className="usage-popover-link" onClick={onOpenDetails}>All usage<ArrowRight size={13} aria-hidden="true" /></button>
    </footer>
  </div>
}
