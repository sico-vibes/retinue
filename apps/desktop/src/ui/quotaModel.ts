// Normalized daemon quota snapshots -> display rows. Percentages and reset
// times are shown only when the provider reported them; nothing is inferred.
// One row is one account of one coding agent, because usage follows the account
// (daemon shape 11 December 2026: `accountId`, named `windows`, `resetCredits`).

export type QuotaAccount = { id: string; provider?: string; name: string; label?: string | null }

export type QuotaWindowRow = {
  key: string
  id: string
  kind: string
  /** Long label for detail views, e.g. "Session" or "Gemini Models · 5-hour". */
  label: string
  /** Short label for the sidebar, e.g. "5h", "wk", "30d". */
  short: string
  usedPercent: number
  remainingPercent: number
  resetsAt: string | null
  /** The window's length as the provider reported it, or null. */
  durationMins: number | null
  /** The part of the used bar that returns at its reset; 0 without a reset. */
  refillPercent: number
}

export type QuotaResetOption = {
  creditId: string
  kind: string
  label: string
  description: string
  availableCount: number
  expiresAt: string | null
}

export type QuotaResetCredits = {
  availableCount: number
  nextCreditId: string | null
  nextExpiresAt: string | null
  options: QuotaResetOption[]
}

export type QuotaProviderRow = {
  /** `provider:accountId`; two accounts of one agent are two rows. */
  key: string
  provider: string
  accountId: string
  /** A named account's label, shown beside the provider's name. */
  accountLabel: string | null
  name: string
  windows: QuotaWindowRow[]
  /** Short status when no window is available, or the latest refresh failed. */
  status: string | null
  stale: boolean
  /** Retinue may not read this provider's sign-in, so the owner can turn that on. */
  readOff: boolean
  signedOut: boolean
  fetchedAt: string | null
  resetCredits: QuotaResetCredits | null
}

export const QUOTA_PROVIDERS = ['claude', 'codex', 'opencode', 'grok', 'antigravity'] as const

export function quotaProviderName(provider: string) {
  switch (provider) {
    case 'claude': return 'Claude Code'
    case 'codex': return 'Codex'
    case 'opencode': return 'OpenCode Go'
    case 'grok': return 'Grok Build'
    case 'antigravity': return 'Antigravity'
    default: return provider
  }
}

export const SIGN_IN_NEEDED = 'Sign-in needed'

const ERROR_STATUS: Record<string, string> = {
  no_credentials: SIGN_IN_NEEDED,
  signed_out: 'Signed out',
  read_off: 'Usage reading is off',
  unauthorized: 'Sign-in needed',
  no_subscription: 'No subscription',
  protocol: 'Unreadable',
  timeout: 'Timed out',
  unavailable: 'Unavailable',
}

const SIGNED_OUT_CODES = new Set(['no_credentials', 'signed_out', 'unauthorized'])

function record(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
}

function number(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null
}

function string(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value : null
}

function percent(value: unknown): number | null {
  const parsed = number(value)
  return parsed === null ? null : Math.round(Math.max(0, Math.min(100, parsed)))
}

function iso(value: unknown): string | null {
  return typeof value === 'string' && Number.isFinite(Date.parse(value)) ? value : null
}

function kindFromDuration(mins: number | null): string {
  if (mins === null) return 'other'
  if (mins >= 30 * 24 * 60) return 'monthly'
  if (mins >= 7 * 24 * 60) return 'weekly'
  if (mins > 0) return 'session'
  return 'other'
}

function shortFor(kind: string, duration: number | null, label: string) {
  if (kind === 'session') return '5h'
  if (kind === 'weekly') return 'wk'
  if (kind === 'monthly') return '30d'
  if (duration !== null && duration > 0) return duration % 1440 === 0 ? `${duration / 1440}d` : duration % 60 === 0 ? `${duration / 60}h` : `${duration}m`
  const words = label.match(/[A-Za-z0-9]+/g) ?? []
  return words.slice(0, 2).map((word) => word.slice(0, 1)).join('').toLowerCase() || 'lim'
}

function labelForKind(kind: string) {
  return kind === 'session' ? 'Session' : kind === 'weekly' ? 'Weekly' : kind === 'monthly' ? 'Monthly' : 'Quota'
}

/** The two-position legacy view, for a snapshot written before named windows. */
function legacyWindows(snapshot: Record<string, unknown>, provider: string): QuotaWindowRow[] {
  const limits = Array.isArray(snapshot.limits) ? snapshot.limits.map(record) : []
  const windows: QuotaWindowRow[] = []
  for (const limit of limits) {
    const limitLabel = string(limit.label) ?? ''
    for (const slot of ['primary', 'secondary'] as const) {
      const value = record(limit[slot])
      const used = percent(value.usedPercent)
      if (used === null) continue
      const duration = number(value.windowDurationMins)
      const kind = kindFromDuration(duration)
      const family = /opus|sonnet|fable|haiku/i.exec(limitLabel)?.[0]
      const label = family
        ? `Weekly · ${family[0].toUpperCase()}${family.slice(1).toLowerCase()}`
        : duration === 300 || /5-hour/i.test(limitLabel) ? 'Session'
        : duration === 10_080 || /weekly/i.test(limitLabel) ? 'Weekly'
        : /monthly/i.test(limitLabel) ? 'Monthly'
        : provider === 'codex' && limitLabel !== 'Codex' ? limitLabel
        : slot === 'primary' ? 'Primary' : 'Secondary'
      const short = family ? family.slice(0, 1).toUpperCase() + family.slice(1, 4).toLowerCase()
        : label === 'Session' ? '5h' : label === 'Weekly' ? 'wk' : label === 'Monthly' ? '30d'
        : shortFor(kind, duration, label)
      const resetsAt = iso(value.resetsAt)
      windows.push({
        key: `${limitLabel || 'limit'}-${slot}-${windows.length}`,
        id: `${slot}-${windows.length}`,
        kind,
        label,
        short: family ? family.slice(0, 1).toUpperCase() + family.slice(1, 4).toLowerCase() : short,
        usedPercent: used,
        remainingPercent: percent(value.remainingPercent) ?? 100 - used,
        resetsAt,
        durationMins: duration,
        refillPercent: resetsAt ? used : 0,
      })
    }
  }
  return windows
}

function namedWindows(snapshot: Record<string, unknown>): QuotaWindowRow[] {
  const raw = Array.isArray(snapshot.windows) ? snapshot.windows.map(record) : []
  const windows: QuotaWindowRow[] = []
  for (const [index, value] of raw.entries()) {
    const used = percent(value.usedPercent)
    if (used === null) continue
    const duration = number(value.windowDurationMins)
    const kind = string(value.kind) ?? kindFromDuration(duration)
    const label = string(value.label) ?? labelForKind(kind)
    const resetsAt = iso(value.resetsAt)
    const id = string(value.id) ?? `window-${index}`
    windows.push({
      key: `${id}-${index}`,
      id,
      kind,
      label,
      short: shortFor(kind, duration, label),
      usedPercent: used,
      remainingPercent: percent(value.remainingPercent) ?? 100 - used,
      resetsAt,
      durationMins: duration,
      refillPercent: resetsAt ? used : 0,
    })
  }
  return windows
}

function resetCredits(snapshot: Record<string, unknown>): QuotaResetCredits | null {
  if (snapshot.resetCredits === null || snapshot.resetCredits === undefined) return null
  const credits = record(snapshot.resetCredits)
  const options = (Array.isArray(credits.options) ? credits.options.map(record) : []).flatMap((option): QuotaResetOption[] => {
    const creditId = string(option.creditId)
    const label = string(option.label)
    if (!creditId || !label) return []
    return [{
      creditId,
      kind: string(option.kind) ?? '',
      label,
      description: string(option.description) ?? '',
      availableCount: Math.max(0, Math.floor(number(option.availableCount) ?? 0)),
      expiresAt: iso(option.expiresAt),
    }]
  })
  return {
    availableCount: Math.max(0, Math.floor(number(credits.availableCount) ?? 0)),
    nextCreditId: string(credits.nextCreditId),
    nextExpiresAt: iso(credits.nextExpiresAt),
    options,
  }
}

/**
 * `signedOut` lists providers whose CLI reports no sign-in; `accounts` supplies
 * the names a named account shows beside its provider.
 */
export function quotaRows(quotas: Record<string, unknown>[], signedOut: readonly string[] = [], accounts: readonly QuotaAccount[] = []): QuotaProviderRow[] {
  const order = (provider: string) => {
    const index = QUOTA_PROVIDERS.indexOf(provider as typeof QUOTA_PROVIDERS[number])
    return index === -1 ? QUOTA_PROVIDERS.length : index
  }
  return quotas
    .filter((item) => QUOTA_PROVIDERS.includes(String(item.provider) as typeof QUOTA_PROVIDERS[number]))
    .map((item) => {
      const provider = String(item.provider)
      const accountId = typeof item.accountId === 'string' ? item.accountId : ''
      const snapshot = record(item.snapshot)
      const named = namedWindows(snapshot)
      const windows = named.length ? named : legacyWindows(snapshot, provider)
      const lastError = typeof item.lastError === 'string' ? item.lastError : null
      const failed = lastError ? ERROR_STATUS[lastError] ?? 'Unavailable' : windows.length ? null : 'Unavailable'
      const account = accountId ? accounts.find((candidate) => candidate.id === accountId) : undefined
      return {
        key: `${provider}:${accountId}`,
        provider,
        accountId,
        accountLabel: accountId ? string(account?.name) ?? string(account?.label) : null,
        name: quotaProviderName(provider),
        windows,
        status: failed && signedOut.includes(provider) ? SIGN_IN_NEEDED : failed,
        stale: !!lastError && windows.length > 0,
        readOff: lastError === 'read_off',
        signedOut: signedOut.includes(provider) || (!!lastError && SIGNED_OUT_CODES.has(lastError)),
        fetchedAt: typeof item.fetchedAt === 'string' ? item.fetchedAt : null,
        resetCredits: resetCredits(snapshot),
      }
    })
    .sort((a, b) => order(a.provider) - order(b.provider) || a.accountId.localeCompare(b.accountId))
    .map((row, _index, rows) => {
      if (row.accountId || row.accountLabel) return row
      const siblings = rows.filter((candidate) => candidate.provider === row.provider)
      return siblings.length > 1 ? { ...row, accountLabel: 'Default' } : row
    })
}

/** One bot's reading: its own account when read, else that provider's default, else the provider's first row. */
export function quotaRowForBot(rows: readonly QuotaProviderRow[], provider: string | null | undefined, accountId: string | null | undefined) {
  if (!provider) return null
  const same = rows.filter((row) => row.provider === provider)
  return same.find((row) => row.accountId === (accountId ?? '')) ?? same.find((row) => row.accountId === '') ?? same[0] ?? null
}

/** The reading closest to its limit across the given rows: the one worth glancing at. */
export function mostPressingWindow(rows: readonly QuotaProviderRow[]): { row: QuotaProviderRow; window: QuotaWindowRow } | null {
  let best: { row: QuotaProviderRow; window: QuotaWindowRow } | null = null
  for (const row of rows) for (const window of row.windows) if (!best || window.usedPercent > best.window.usedPercent) best = { row, window }
  return best
}

/** How much of a window's time has passed, from its reported length and reset; null when either is unknown. */
export function windowElapsedPercent(window: Pick<QuotaWindowRow, 'resetsAt' | 'durationMins'>, now = Date.now()) {
  if (!window.resetsAt || !window.durationMins) return null
  const left = new Date(window.resetsAt).getTime() - now
  if (Number.isNaN(left) || left < 0) return null
  return Math.round(Math.max(0, Math.min(100, 100 - left / (window.durationMins * 600))))
}

/** "4h 59m", "2d 3h", "12m"; null when the reset time is unknown. */
export function resetIn(resetsAt: string | null, now = Date.now()) {
  if (!resetsAt) return null
  const time = new Date(resetsAt).getTime()
  if (Number.isNaN(time)) return null
  const seconds = Math.max(0, Math.floor((time - now) / 1000))
  if (seconds === 0) return 'now'
  if (seconds >= 86_400) return `${Math.floor(seconds / 86_400)}d ${Math.floor((seconds % 86_400) / 3600)}h`
  if (seconds >= 3600) return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}m`
  return `${Math.max(1, Math.ceil(seconds / 60))}m`
}

export function updatedAgo(fetchedAt: string | null, now = Date.now()) {
  if (!fetchedAt) return null
  const time = new Date(fetchedAt).getTime()
  if (Number.isNaN(time)) return null
  const minutes = Math.floor((now - time) / 60_000)
  if (minutes < 2) return 'Updated just now'
  if (minutes < 60) return `Updated ${minutes}m ago`
  return `Updated ${Math.floor(minutes / 60)}h ago`
}

/** Bar tone: calm until 70%, warning to 90%, then critical. */
export function quotaTone(percent: number) {
  return percent >= 90 ? 'critical' : percent >= 70 ? 'warning' : 'normal'
}

/** The two windows worth showing for a provider: the 5-hour session and the weekly limit when it reports them, else its first two. */
export function stackedWindows(row: QuotaProviderRow): QuotaWindowRow[] {
  const session = row.windows.find((item) => item.short === '5h')
  const weekly = row.windows.find((item) => item.short === 'wk')
  const picked = [session, weekly].filter((item): item is QuotaWindowRow => !!item)
  return picked.length ? picked : row.windows.slice(0, 2)
}
