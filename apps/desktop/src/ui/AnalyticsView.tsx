import { FlairBanner } from './FlairBanner'
import { Pager, usePaged } from './Pager'
import { useEffect, useId, useMemo, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react'
import type { Agent, Session } from '../types'
import type { AnalyticsBucket, AnalyticsErrorRow, AnalyticsMetric, AnalyticsRangeDays, UsageAnalytics } from '../analyticsTypes'
import { agentColorHex } from './agentColor'
import { fetchUsageAnalytics, previewMode } from '../tauri'
import {
  type AnalyticsViewPrefs,
  type LeaderboardViewRow,
  analyticsAgentKey,
  analyticsErrorText,
  buildAnalyticsRequest,
  chartBars,
  chartRects,
  chartScale,
  chartY,
  chartSummary,
  type ChartBarModel,
  failureClassLabel,
  normalizeFailureClass,
  failureMix,
  failureMixSummary,
  foldLeaderboard,
  formatBoundNumber,
  formatCancelledCount,
  formatExactNumber,
  formatInstant,
  formatRunTime,
  formatUpdatedClock,
  leaderboardFractions,
  offenderRateLabel,
  rankOffenders,
  readAnalyticsPrefs,
  unreportedRunsNote,
  writeAnalyticsPrefs,
  normalizeAnalytics,
} from './analyticsFormat'
import { analyticsProjectChoices } from './rosterSelectors'
import './analytics.css'
import { Select } from './Select'
import { RefreshCw } from 'lucide-react'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { QUOTA_PROVIDERS, quotaProviderName, quotaRows, type QuotaAccount, type QuotaProviderRow } from './quotaModel'
import { ProviderLimits } from './QuotaBar'
import { bySoonest } from './limitForecast'
import { usePageFrame } from './pageFrame'
import { Button, LoadError, Page, Segments } from './parts'
import { entityNoun, useEntityNoun } from './vocabulary'
import { themeStyle } from '../blob/retinue'

const RANGES: AnalyticsRangeDays[] = [7, 30, 90]
const PANELS = ['overview', 'errors'] as const

export function AnalyticsView({ agentId = null, sessions, agents, quotas = [], accounts = [], connected, embedded = false, onBack, onRefreshQuota, onTurnOnUsage, onOpenSession, now, timeZone }: {
  agentId?: string | null
  sessions: readonly Session[]
  agents: readonly Agent[]
  quotas?: Record<string, unknown>[]
  accounts?: readonly QuotaAccount[]
  connected: boolean
  embedded?: boolean
  /** Opens the conversation a failed turn belongs to. */
  onOpenSession?: (sessionId: string) => void
  onBack?: () => void
  onRefreshQuota?: () => void
  /** Opens the setting that lets Retinue read a provider's usage. */
  onTurnOnUsage?: () => void
  now?: Date
  timeZone?: string
}) {
  const [initial] = useState(() => {
    const prefs = readAnalyticsPrefs()
    const params = new URLSearchParams(location.search)
    if (previewMode && params.has('preview-usage')) return { ...prefs, panel: 'overview' as const }
    if (params.get('analytics') === 'limits') return { ...prefs, panel: 'limits' as const }
    return prefs
  })
  const [days, setDays] = useState<AnalyticsRangeDays>(initial.days)
  const [bucket, setBucket] = useState<AnalyticsBucket>(initial.bucket)
  const [projectChoice, setProjectChoice] = useState(initial.projectKey)
  const [metric, setMetric] = useState<AnalyticsMetric>(initial.metric)
  const [panel, setPanel] = useState<AnalyticsViewPrefs['panel']>(initial.panel)
  // Coming back to Activity keeps the list that was open under its chart.
  const [lastList, setLastList] = useState<'overview' | 'errors'>(initial.panel === 'errors' ? 'errors' : 'overview')
  const choosePanel = (next: AnalyticsViewPrefs['panel']) => { setPanel(next); if (next !== 'limits') setLastList(next) }
  const [retry, setRetry] = useState(0)
  const [phase, setPhase] = useState<'loading' | 'ready' | 'error'>('loading')
  const [loadError, setLoadError] = useState<string | null>(null)
  const [data, setData] = useState<UsageAnalytics | null>(null)
  const [updatedAt, setUpdatedAt] = useState<Date | null>(null)
  const projects = useMemo(() => analyticsProjectChoices(sessions), [sessions])
  const chosenProject = projects.find((option) => option.key === projectChoice)
  const projectPath = chosenProject?.path ?? ''
  const projectId = chosenProject?.projectId ?? ''

  useEffect(() => {
    if (!projectChoice) return
    if (projects.some((option) => option.key === projectChoice)) return
    setProjectChoice('')
  }, [projects, projectChoice])

  useEffect(() => {
    writeAnalyticsPrefs({ days, bucket, metric, panel, projectKey: projectChoice })
  }, [days, bucket, metric, panel, projectChoice])

  useEffect(() => {
    if (!connected) return
    let active = true
    const request = buildAnalyticsRequest({ days, bucket, now, timeZone, projectPath, projectId, agentId })
    setPhase('loading')
    setLoadError(null)
    setData(null)
    fetchUsageAnalytics(request).then((raw) => {
      if (!active) return
      const parsed = normalizeAnalytics(raw)
      if (!parsed) {
        setData(null)
        setPhase('error')
        setLoadError('Usage analytics could not be loaded.')
        return
      }
      setData(parsed)
      setUpdatedAt(now ? new Date(now) : new Date())
      setPhase('ready')
    }).catch((reason: unknown) => {
      if (!active) return
      setData(null)
      setPhase('error')
      setLoadError(analyticsErrorText(reason))
    })
    return () => { active = false }
  }, [connected, days, bucket, projectPath, projectId, agentId, now, timeZone, retry])

  const clock = updatedAt && data ? formatUpdatedClock(updatedAt, data.range.tz) : null
  const refreshLabel = clock && data ? `Refresh. Updated ${clock}, times in ${data.range.tz}` : 'Refresh usage and provider quotas'
  const views = <Segments label="Usage view" as="tabs" value={panel === 'limits' ? 'limits' : 'activity'} onChange={(next) => choosePanel(next === 'limits' ? 'limits' : lastList)} options={[{ value: 'limits', label: 'Limits' }, { value: 'activity', label: 'Activity' }]} />
  const controls = connected && <div className="analytics-controls">
    {panel !== 'limits' && <Segments label="Date range" value={String(days)} onChange={(value) => setDays(Number(value) as AnalyticsRangeDays)} options={RANGES.map((value) => ({ value: String(value), label: `${value} days` }))} />}
    {panel !== 'limits' && <Select ariaLabel="Project" variant="muted" value={projectPath || projectId ? projectChoice : ''} onChange={setProjectChoice} options={[{ value: '', label: 'All projects' }, ...projects.map((option) => ({ value: option.key, label: option.label }))]} />}
    {views}
    {(phase === 'ready' || panel === 'limits') && <button type="button" className="icon-button analytics-icon-button" aria-label={refreshLabel} title={refreshLabel} onClick={() => { setRetry((value) => value + 1); onRefreshQuota?.() }}><RefreshCw size={14} aria-hidden="true" /></button>}
  </div>
  return <Frame embedded={embedded} onBack={onBack} actions={controls}>
    {!connected ? <p className="blob-muted analytics-status" role="status">Connect to the local runtime to load usage.</p>
      // Limits are their own reading: they never wait for, or fail with, the activity numbers.
      : panel === 'limits' ? <UsageLimitsPanel quotas={quotas} accounts={accounts} onTurnOn={onTurnOnUsage} onRefreshQuota={onRefreshQuota} now={Date.now()} />
      : phase === 'loading' ? <AnalyticsSkeleton />
      : phase === 'error' || !data ? <div data-analytics-error={panel}><LoadError title="Usage could not be loaded" detail={loadError} onRetry={() => setRetry((value) => value + 1)} /></div>
      : <AnalyticsBody openTurn={(id) => onOpenSession && id && sessions.some((session) => session.id === id && !session.archived) ? () => onOpenSession(id) : undefined} data={data} agents={agents} metric={metric} bucket={bucket} panel={panel} onMetric={setMetric} onBucket={setBucket} onPanel={choosePanel} />}
  </Frame>
}

function AnalyticsSkeleton() {
  return <div className="analytics-skeleton" data-analytics-skeleton="true" role="status" aria-busy="true" aria-label="Loading analytics">
    <span className="sr-only">Loading analytics…</span>
    <div className="analytics-skeleton-line" />
    <div className="analytics-cards" aria-hidden="true">
      <div className="analytics-skeleton-block" />
      <div className="analytics-skeleton-block" />
      <div className="analytics-skeleton-block" />
    </div>
    <div className="analytics-skeleton-chart" />
  </div>
}

/** Every provider's and account's limits side by side: the same rows as the Usage panel. A provider that reported nothing still gets its place. */
function UsageLimitsPanel({ quotas, accounts, onTurnOn, onRefreshQuota, now }: { quotas: Record<string, unknown>[]; accounts: readonly QuotaAccount[]; onTurnOn?: () => void; onRefreshQuota?: () => void; now?: number }) {
  const parsed = quotaRows(quotas, [], accounts)
  const rows = QUOTA_PROVIDERS.flatMap((provider): QuotaProviderRow[] => {
    const own = parsed.filter((row) => row.provider === provider)
    return own.length ? own : [{ key: `${provider}:`, provider, accountId: '', accountLabel: null, name: quotaProviderName(provider), windows: [], status: 'Unavailable', stale: false, readOff: false, signedOut: false, fetchedAt: null, resetCredits: null }]
  })
  const at = now ?? Date.now()
  rows.sort(bySoonest(at))
  return <section className="analytics-limits" aria-labelledby="analytics-limits-heading">
    <div className="analytics-limits-head">
      <h2 id="analytics-limits-heading">Plan limits</h2>
      <p>What each coding agent reports, checked every five minutes.</p>
    </div>
    <div className="analytics-limits-grid">{rows.map((row) => <ProviderLimits key={row.key} row={row} onTurnOn={onTurnOn} onRefreshQuota={onRefreshQuota} now={at} />)}</div>
  </section>
}

function Frame({ embedded, onBack, actions, children }: { embedded: boolean; onBack?: () => void; actions?: ReactNode; children: ReactNode }) {
  if (embedded) return <div className="analytics-embedded" data-analytics-root="embedded">{actions}{children}</div>
  return <PageFrame onBack={onBack} actions={actions}>{children}</PageFrame>
}
function PageFrame({ onBack, actions, children }: { onBack?: () => void; actions?: ReactNode; children: ReactNode }) {
  const frame = usePageFrame(onBack)
  return <div {...frame} className="analytics-page" data-analytics-root="page">
    <div className="analytics-scroll"><Page title="Usage" className="analytics-column" actions={actions}>
      <FlairBanner id="usage-overview" tone="blue" drawing="bars" eyebrow="Usage" title="Every turn, counted where it ran" description="Tokens, time and limits for each coding agent, as the agents report them." />{children}
    </Page></div>
  </div>
}

function moveTab(event: KeyboardEvent<HTMLButtonElement>, current: AnalyticsViewPrefs['panel'], onPanel: (panel: AnalyticsViewPrefs['panel']) => void) {
  if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
  event.preventDefault()
  const index = PANELS.indexOf(current === 'errors' ? 'errors' : 'overview')
  const next = event.key === 'Home' ? 0 : event.key === 'End' ? PANELS.length - 1 : (index + (event.key === 'ArrowRight' ? 1 : PANELS.length - 1)) % PANELS.length
  const target = PANELS[next] ?? 'overview'
  onPanel(target)
  document.getElementById(`analytics-tab-${target}`)?.focus()
}

function AnalyticsTabs({ panel, onPanel, children }: { panel: AnalyticsViewPrefs['panel']; onPanel: (panel: AnalyticsViewPrefs['panel']) => void; children: ReactNode }) {
  const noun = useEntityNoun()
  return <>
    <div className="blob-tabs" role="tablist" aria-label="Lists under the chart">
      <button type="button" id="analytics-tab-overview" role="tab" aria-selected={panel === 'overview'} aria-controls="analytics-panel-overview" tabIndex={panel === 'overview' ? 0 : -1} onClick={() => onPanel('overview')} onKeyDown={(event) => moveTab(event, panel, onPanel)}>{`By ${noun}`}</button>
      <button type="button" id="analytics-tab-errors" role="tab" aria-selected={panel === 'errors'} aria-controls="analytics-panel-errors" tabIndex={panel === 'errors' ? 0 : -1} onClick={() => onPanel('errors')} onKeyDown={(event) => moveTab(event, panel, onPanel)}>Failures</button>
    </div>
    <div id={panel === 'overview' ? 'analytics-panel-overview' : 'analytics-panel-errors'} role="tabpanel" aria-labelledby={panel === 'overview' ? 'analytics-tab-overview' : 'analytics-tab-errors'}>
      {children}
    </div>
  </>
}

/** The bars, with dates along the bottom, and the value of whichever bar the pointer is over. */
function UsageChart({ bars, summary, metric }: { bars: readonly ChartBarModel[]; summary: string; metric: AnalyticsMetric }) {
  // A value axis with gridlines (owner, 10 December 2026), so each bar can be read against a scale.
  const scale = chartScale(bars)
  const rects = chartRects(bars, CHART_WIDTH, CHART_HEIGHT, scale.top || undefined)
  const [hover, setHover] = useState<number | null>(null)
  const tickLabel = (value: number) => metric === 'time' ? (value === 0 ? '0' : formatRunTime(value)) : COMPACT.format(value)
  const barClip = useId()
  const shown = hover === null ? null : rects[hover]
  const every = Math.max(1, Math.ceil(bars.length / 8))
  const pointAt = (event: MouseEvent<HTMLDivElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    if (box.width) setHover(Math.max(0, Math.min(rects.length - 1, Math.floor((event.clientX - box.left) / box.width * rects.length))))
  }
  return <div className="analytics-plot">
    <div className="analytics-scale" aria-hidden="true">{scale.ticks.map((tick) => <span key={tick} style={{ top: `${chartY(tick, scale.top, CHART_HEIGHT) / CHART_HEIGHT * 100}%` }}>{tickLabel(tick)}</span>)}</div>
    <div className="analytics-plot-area" onMouseMove={pointAt} onMouseLeave={() => setHover(null)}>
      <svg className="analytics-chart" viewBox={`0 0 ${CHART_WIDTH} ${CHART_HEIGHT}`} role="group" aria-label={summary}>
        {scale.ticks.map((tick) => { const y = Math.round(chartY(tick, scale.top, CHART_HEIGHT)) + 0.5; return <line key={tick} className={tick === 0 ? 'analytics-baseline' : 'analytics-rule'} x1="0" y1={y} x2={CHART_WIDTH} y2={y} vectorEffect="non-scaling-stroke" /> })}
        {/* Rounded at the top only (owner, 13 December 2026): each bar runs 3 units past the baseline and the clip cuts it flat there. */}<clipPath id={barClip}><rect x="0" y="0" width={CHART_WIDTH} height={chartY(0, scale.top, CHART_HEIGHT)} /></clipPath>
        <g clipPath={`url(#${barClip})`}>{rects.map((rect, index) => <rect key={rect.bucketStart} x={rect.x} y={rect.y} width={rect.width} height={rect.height + (rect.height > 0 ? 3 : 0)} rx="3" className={`${rect.gap ? 'analytics-gap' : rect.value === 0 ? 'analytics-zero' : 'analytics-bar'}${hover === index ? ' is-hover' : ''}`} tabIndex={0} focusable="true" role="img" aria-label={rect.name} data-value={rect.value === null ? 'null' : String(rect.value)} data-gap={rect.gap ? 'true' : 'false'} data-bucket-start={rect.bucketStart} onFocus={() => setHover(index)} onBlur={() => setHover(null)} />)}</g>
      </svg>
      {shown && <div className="analytics-tip" role="status" style={{ left: `${(shown.x + shown.width / 2) / CHART_WIDTH * 100}%` }}><span>{shown.label}</span><b>{shown.gap ? 'No data' : shown.exact}</b></div>}
    </div>
    <div className="analytics-axis" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${bars.length}, minmax(0, 1fr))` }}>{bars.map((bar, index) => <span key={bar.bucketStart}>{index % every === 0 ? bar.label : ''}</span>)}</div>
  </div>
}

const CHART_WIDTH = 960
const CHART_HEIGHT = 180
const COMPACT = new Intl.NumberFormat(undefined, { notation: 'compact', maximumFractionDigits: 1 })

function AnalyticsBody({ data, agents, metric, bucket, panel, openTurn, onMetric, onBucket, onPanel }: {
  data: UsageAnalytics
  agents: readonly Agent[]
  metric: AnalyticsMetric
  bucket: AnalyticsBucket
  panel: AnalyticsViewPrefs['panel']
  /** What opens a failed turn's conversation; undefined when it is gone. */
  openTurn: (sessionId: string | null | undefined) => (() => void) | undefined
  onMetric: (metric: AnalyticsMetric) => void
  onBucket: (bucket: AnalyticsBucket) => void
  onPanel: (panel: AnalyticsViewPrefs['panel']) => void
}) {
  const nouns = useEntityNoun({ plural: true })
  const bars = chartBars(data.series, metric, data.range.bucket, data.range.tz)
  const summary = chartSummary(bars, metric, data.range.bucket)
  const leaderboard = useMemo(() => foldLeaderboard(data.leaderboard, agents), [data.leaderboard, agents])
  const fractions = leaderboardFractions(leaderboard.map((row) => row.tokens.total))
  const tokenTotal = formatBoundNumber(data.totals.tokens.total, data.totals.unreportedRuns > 0)
  const runsDetail = [
    data.totals.failedRuns ? `${formatExactNumber(data.totals.failedRuns)} failed` : null,
    formatCancelledCount(data.totals.cancelledRuns),
    data.totals.activeRuns > 0 ? `${formatExactNumber(data.totals.activeRuns)} active` : null,
  ].filter((part): part is string => !!part).join(' · ')
  const metricNoun = metric === 'tokens' ? 'token' : metric === 'time' ? 'time' : 'run'
  const metricEmpty = bars.length > 0 && bars.every((bar) => bar.gap)
  const tile = (id: AnalyticsMetric, card: string, label: string, figure: string, detail?: string) => <button type="button" className="analytics-card" data-analytics-card={card} aria-pressed={metric === id} onClick={() => onMetric(id)}><span className="analytics-card-label">{label}</span><strong data-figure>{figure}</strong>{detail && <small>{detail}</small>}</button>
  const tokens = data.totals.tokens
  return <>
    <section className="analytics-activity" aria-label="Activity">
      <div className="analytics-cards" role="group" aria-label="Chart metric">
        {tile('tokens', 'tokens', 'Tokens', tokenTotal)}
        {tile('time', 'runtime', 'Run time', formatRunTime(data.totals.runTimeMs))}
        {tile('runs', 'runs', 'Runs', formatExactNumber(data.totals.runs), runsDetail)}
      </div>
      <div className="analytics-chart-block">
        <div className="analytics-chart-head">
          {metric === 'tokens' && !metricEmpty
            ? <p className="analytics-breakdown" data-analytics-breakdown>Input {formatExactNumber(tokens.input)} · Output {formatExactNumber(tokens.output)} · Cache read {formatExactNumber(tokens.cacheRead)} · Cache write {formatExactNumber(tokens.cacheWrite)} · Reasoning {formatExactNumber(tokens.reasoning)}</p>
            : <span />}
          <Segments label="Bucket size" value={bucket} onChange={onBucket} options={[{ value: 'day', label: 'Daily' }, { value: 'week', label: 'Weekly' }]} />
        </div>
        <p className="sr-only" data-chart-summary>{summary}</p>
        {metricEmpty && <p className="blob-muted" role="status" data-analytics-empty="metric">No {metricNoun} data in this range.</p>}
        {bars.length === 0 ? <p className="blob-muted" role="status" data-analytics-empty="chart">No buckets in this range.</p> : !metricEmpty && <UsageChart bars={bars} summary={summary} metric={metric} />}
      </div>
    </section>
    <AnalyticsTabs panel={panel} onPanel={onPanel}>
      {panel === 'overview' ? <div className="analytics-leader">{leaderboard.length === 0 ? <p className="blob-muted" role="status" data-analytics-empty="leaderboard">No {nouns} reported usage in this range.</p> : leaderboard.map((row, index) => {
        const fraction = fractions[index] ?? null
        const agent = row.kind === 'agent' && row.agentId ? agents.find((item) => item.id === row.agentId) : undefined
        const color = agent ? agentColorHex(agent.color) : ''
        const tokenText = formatBoundNumber(row.tokens.total, row.tokensLowerBound)
        const detail = `${tokenText} tokens · ${formatExactNumber(row.runs)} runs · ${formatExactNumber(row.failedRuns)} failed`
        const missing = unreportedRunsNote(row.unreportedRuns)
        return <div className="analytics-leader-row" key={row.key} data-agent-id={row.agentId ?? (row.kind === 'other' ? 'other' : 'null')} data-leader-kind={row.kind} role="group" aria-label={`${row.name}. ${detail}${missing ? `. ${missing}` : ''}`}><span className="analytics-leader-identity">{agent && <BlobCanvas color={color} size={20} mood="idle" mini decorative label={agent.name} look={agentLook(agent)} />}<strong>{row.name}</strong></span><div className="analytics-leader-track" role="img" aria-label={`${row.name} bar, ${tokenText} tokens`} data-fraction={fraction === null ? 'null' : String(fraction)}>{fraction !== null && <div className="analytics-leader-fill" style={{ width: `${fraction * 100}%` }} />}</div><span className="analytics-leader-detail">{detail}</span>{missing && <p className="analytics-leader-note" role="note">{missing}</p>}</div>
      })}</div> : <ErrorsPanel data={data} agents={agents} leaderboard={leaderboard} openTurn={openTurn} />}
    </AnalyticsTabs>
  </>
}

function ErrorsPanel({ data, agents, leaderboard, openTurn }: { data: UsageAnalytics; agents: readonly Agent[]; leaderboard: readonly LeaderboardViewRow[]; openTurn: (sessionId: string | null | undefined) => (() => void) | undefined }) {
  const mix = failureMix(data.errors)
  const summary = failureMixSummary(mix)
  const offenders = rankOffenders(data.errors, leaderboard, agents)
  const [offenderKey, setOffenderKey] = useState<string | null>(null)
  const turns = offenderKey === null ? data.errors : data.errors.filter((error) => analyticsAgentKey(error.agentId, agents) === offenderKey)
  const pagedTurns = usePaged(turns, 12)
  const peak = offenders.reduce((max, offender) => Math.max(max, offender.count), 0)
  const total = mix.reduce((sum, segment) => sum + segment.count, 0)
  const noun = useEntityNoun()
  const Nouns = useEntityNoun({ plural: true, capital: true })
  if (data.errors.length === 0) return <p className="blob-muted" role="status" data-analytics-empty="errors">No failed runs in this range.</p>
  return <div className="analytics-errors-panel">
    <div className="analytics-mix-block">
      <h3>Failure classes</h3>
      <p className="sr-only">{summary}</p>
      <div className="analytics-mix" role="img" aria-label={summary} data-analytics-mix="true">
        {mix.filter((segment) => segment.count > 0).map((segment) => <span key={segment.id} data-class={segment.id} title={`${segment.label} ${formatExactNumber(segment.count)}`} style={{ width: `${total > 0 ? (segment.count / total) * 100 : 0}%` }} />)}
      </div>
      <ul className="analytics-mix-legend">
        {mix.map((segment) => <li key={segment.id} data-class={segment.id}>{segment.label} {formatExactNumber(segment.count)}</li>)}
      </ul>
    </div>
    <div className="analytics-offenders">
      <h3>{Nouns} by failed runs</h3>
      <button type="button" aria-pressed={offenderKey === null} onClick={() => setOffenderKey(null)}>All failed turns</button>
      {offenders.map((offender) => {
        const rate = offenderRateLabel(offender)
        const width = peak > 0 ? (offender.count / peak) * 100 : 0
        return <button type="button" className="analytics-offender" key={offender.key} data-offender={offender.key} aria-pressed={offenderKey === offender.key} aria-label={`${offender.name}, ${formatExactNumber(offender.count)} failed, ${rate}`} onClick={() => setOffenderKey(offender.key)}>
          <span className="analytics-offender-top"><strong>{offender.name}</strong><span>{formatExactNumber(offender.count)} failed · {rate}</span></span>
          <span className="analytics-leader-track" role="img" aria-label={`${offender.name}, ${formatExactNumber(offender.count)} failed`}><span className="analytics-leader-fill" style={{ width: `${width}%` }} /></span>
        </button>
      })}
    </div>
    <div className="analytics-drill" data-analytics-turns="true">
      <h3>Failed turns</h3>
      {turns.length === 0 ? <p className="blob-muted" role="status">No failed turns for this {noun}.</p> : <ul className="analytics-errors">
        {pagedTurns.rows.map((error) => <ErrorTurn key={error.turnId} error={error} agents={agents} timeZone={data.range.tz} onOpen={openTurn(error.sessionId)} />)}
      </ul>}
      <Pager paged={pagedTurns} label="Failed turn pages" />
    </div>
  </div>
}

function errorAgentName(agentId: string | null, agents: readonly Agent[]): string {
  const key = analyticsAgentKey(agentId, agents)
  if (key === 'unassigned') return 'Unassigned sessions'
  if (key === 'other') return 'Other'
  return agents.find((agent) => agent.id === key)?.name?.trim() || entityNoun(themeStyle())
}

function ErrorTurn({ error, agents, timeZone, onOpen }: { error: AnalyticsErrorRow; agents: readonly Agent[]; timeZone: string; onOpen?: () => void }) {
  const classLabel = error.failureClass ? failureClassLabel(error.failureClass) : null
  return <li>
    <time dateTime={error.at}>{formatInstant(error.at, timeZone)}</time>
    <small>{errorAgentName(error.agentId, agents)}</small>
    {classLabel && <small data-failure-class={normalizeFailureClass(error.failureClass)}>{classLabel}</small>}
    {onOpen && <Button size="s" tone="quiet" onClick={onOpen}>Open conversation</Button>}
    <p>{error.message}</p>
  </li>
}
