// @vitest-environment happy-dom
import { act, type ReactElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { SidebarUsage } from './SidebarUsage'

let root: Root | null = null
let host: HTMLDivElement | null = null

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-10-11T12:00:00.000Z'))
  try { localStorage.removeItem('retinue.usage.showUsed') } catch { /* the preference is optional in tests */ }
})

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
  vi.useRealTimers()
})

function mount(node: ReactElement) {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  return act(async () => root!.render(node))
}

describe('Detailed Usage popover', () => {
  it('lists OpenCode Go 5h, weekly and monthly limits under one heading', async () => {
    host = document.createElement('div')
    document.body.append(host)
    root = createRoot(host)
    await act(async () => root!.render(<SidebarUsage quotas={[{ provider:'opencode', fetchedAt:'2026-10-11T12:00:00Z', snapshot:{ limits:[
      { label:'5-hour', primary:{ usedPercent:5, windowDurationMins:300, resetsAt:'2026-10-11T13:00:00Z' } },
      { label:'Weekly', primary:{ usedPercent:7, windowDurationMins:10080, resetsAt:'2026-10-16T12:00:00Z' } },
      { label:'Monthly', primary:{ usedPercent:17, windowDurationMins:null, resetsAt:'2026-10-30T12:00:00Z' } },
    ] } }]} refreshing={false} onRefresh={() => undefined} onOpenDetails={() => undefined} />))
    await act(async () => { (host!.querySelector('.sidebar-usage') as HTMLButtonElement).click(); await Promise.resolve() })
    const windows = [...host!.querySelectorAll('.usage-popover .limit-row')]
    expect(windows).toHaveLength(3)
    expect(windows.map((item) => item.querySelector('.limit-name')?.textContent)).toEqual(['Session', 'Weekly', 'Monthly'])
    expect(windows.map((item) => item.querySelector('.limit-value')?.textContent)).toEqual(['95% left', '93% left', '83% left'])
    expect(windows.every((item) => item.querySelector('.quota-meter'))).toBe(true)
  })

  it('follows the left/used switch on the sidebar line, with the tone kept on used', async () => {
    host = document.createElement('div')
    document.body.append(host)
    root = createRoot(host)
    await act(async () => root!.render(<SidebarUsage quotas={[{ provider:'opencode', fetchedAt:'2026-10-11T12:00:00Z', snapshot:{ limits:[
      { label:'5-hour', primary:{ usedPercent:82, windowDurationMins:300, resetsAt:'2026-10-11T13:00:00Z' } },
    ] } }]} refreshing={false} onRefresh={() => undefined} onOpenDetails={() => undefined} />))
    const line = () => host!.querySelector('.sidebar-usage') as HTMLButtonElement
    const value = () => line().querySelector('.sidebar-usage-value')!
    // The ring (13 December 2026): an arc's dash offset is the share left empty, so it fills with what is shown.
    const fill = () => (line().querySelector('.usage-ring-value') as SVGPathElement).style.strokeDashoffset
    const startsUsed = localStorage.getItem('retinue.usage.showUsed') === '1'
    const expectReading = (used: boolean) => {
      expect(value().textContent).toBe(used ? '82%' : '18%')
      expect(fill()).toBe(used ? '18' : '82')
      expect(line().getAttribute('aria-label')).toContain(used ? '82% used' : '18% left')
      expect(value().className).toContain('tone-')
    }
    expectReading(startsUsed)
    const tone = value().className
    await act(async () => { line().click(); await Promise.resolve() })
    await act(async () => { (host!.querySelector('.usage-popover .limit-value') as HTMLButtonElement).click(); await Promise.resolve() })
    expectReading(!startsUsed)
    expect(value().className).toBe(tone)
  })

  const goodSnapshot = (provider: string, used: number) => ({ provider, fetchedAt: '2026-10-11T11:00:00.000Z', snapshot: { provider, windows: [{ id: 'primary', kind: 'session', label: 'Session', usedPercent: used, remainingPercent: 100 - used, windowDurationMins: 300, resetsAt: '2026-10-11T15:00:00.000Z' }], limits: [] } })

  it('keeps the last numbers of a failed check, quieter, with their age, and recovers', async () => {
    const base = goodSnapshot('codex', 62)
    const stale = { ...base, fetchedAt: '2026-10-11T11:50:00.000Z', lastAttemptAt: '2026-10-11T11:59:00.000Z', failureCount: 1, lastError: 'timeout', snapshot: { ...base.snapshot, fetchedAt: '2026-10-11T11:50:00.000Z' } }
    const props = { provider: 'codex', accountId: '', refreshing: false, onRefresh: () => undefined, onOpenDetails: () => undefined }
    await mount(<SidebarUsage {...props} quotas={[stale]} />)
    const line = () => host!.querySelector('.sidebar-usage') as HTMLButtonElement
    expect(line().classList.contains('is-stale')).toBe(true)
    expect(line().textContent).toMatch(/62%|38%/)
    expect(line().getAttribute('aria-label')).toContain('Last reading')
    expect(line().getAttribute('aria-label')).toContain('Updated 10m ago')
    expect(line().getAttribute('title')).toContain('Last reading')
    expect(line().getAttribute('title')).toContain('Updated 10m ago')
    // A good poll makes the same row current again; nothing stays stale.
    const fresh = { ...stale, fetchedAt: '2026-10-11T12:00:00.000Z', lastAttemptAt: '2026-10-11T12:00:00.000Z', lastError: null, snapshot: { ...stale.snapshot, fetchedAt: '2026-10-11T12:00:00.000Z' } }
    await act(async () => root!.render(<SidebarUsage {...props} quotas={[fresh]} />))
    expect(line().classList.contains('is-stale')).toBe(false)
    expect(line().getAttribute('aria-label')).not.toContain('Last reading')
    expect(line().textContent).toMatch(/62%|38%/)
  })

  it('shows no number for a window whose reset time has passed', async () => {
    const props = { provider: 'codex', accountId: '', refreshing: false, onRefresh: () => undefined, onOpenDetails: () => undefined }
    const windows = [
      { id: 'primary', kind: 'session', label: 'Session', usedPercent: 40, remainingPercent: 60, windowDurationMins: 300, resetsAt: '2026-10-11T11:00:00.000Z' },
      { id: 'secondary', kind: 'weekly', label: 'Weekly', usedPercent: 70, remainingPercent: 30, windowDurationMins: 10080, resetsAt: '2026-10-15T15:00:00.000Z' },
    ]
    const quota = { provider: 'codex', fetchedAt: '2026-10-11T11:30:00.000Z', snapshot: { provider: 'codex', windows, limits: [] } }
    await mount(<SidebarUsage {...props} quotas={[quota]} />)
    const lines = [...host!.querySelectorAll('.usage-ring-line')]
    expect(lines).toHaveLength(1)
    expect(lines[0].textContent).toContain('Weekly')
    expect(lines[0].textContent).toMatch(/70%|30%/)
    expect(host!.querySelector('.sidebar-usage')?.textContent).not.toContain('Session')
    // Both passed: no number at all, the short reason stays in the card's place.
    const old = { ...quota, snapshot: { ...quota.snapshot, windows: [windows[0]] } }
    await act(async () => root!.render(<SidebarUsage {...props} quotas={[old]} />))
    expect(host!.querySelector('.sidebar-usage')?.textContent).toContain('Usage is out of date')
    expect(host!.querySelector('.sidebar-usage')?.textContent).not.toContain('%')
    expect(host!.querySelectorAll('.usage-ring-line')).toHaveLength(0)
  })

  it('keeps the card place for every no-reading reason, never a number', async () => {
    const props = { provider: 'claude', accountId: '', refreshing: false, onRefresh: () => undefined, onOpenDetails: () => undefined }
    for (const [lastError, reason] of [
      ['read_off', 'Usage reading is off'],
      ['signed_out', 'Sign in to see usage'],
      ['no_credentials', 'Sign in to see usage'],
      ['unauthorized', 'Sign in to see usage'],
      ['no_subscription', 'No usage plan'],
      ['protocol', 'Usage is unreadable'],
      ['timeout', 'Usage timed out'],
      ['unavailable', 'Usage is unavailable'],
    ] as const) {
      const quota = { provider: 'claude', fetchedAt: null, lastError, snapshot: null }
      if (!root) await mount(<SidebarUsage {...props} quotas={[quota]} />)
      else await act(async () => root!.render(<SidebarUsage {...props} quotas={[quota]} />))
      const line = host!.querySelector('.sidebar-usage') as HTMLButtonElement
      expect(line, lastError).not.toBeNull()
      expect(line.textContent).toBe(reason)
      expect(line.getAttribute('aria-label')).toContain(reason)
      expect(line.textContent).not.toContain('%')
    }
    // No row at all also keeps the card's place with the reason.
    await act(async () => root!.render(<SidebarUsage {...props} quotas={[]} />))
    expect(host!.querySelector('.sidebar-usage')?.textContent).toBe('Usage is unavailable')
  })

  it('opens the setting for a read-off line and the panel for the rest', async () => {
    const settings = vi.fn()
    const details = vi.fn()
    await mount(<SidebarUsage provider="claude" accountId="" quotas={[{ provider: 'claude', lastError: 'read_off', snapshot: null }]} refreshing={false} onRefresh={() => undefined} onOpenDetails={details} onTurnOn={settings} />)
    const line = () => host!.querySelector('.sidebar-usage') as HTMLButtonElement
    expect(line().textContent).toBe('Usage reading is off')
    expect(line().getAttribute('aria-label')).toContain('Settings')
    await act(async () => line().click())
    expect(settings).toHaveBeenCalledTimes(1)
    expect(details).not.toHaveBeenCalled()
    await act(async () => root!.render(<SidebarUsage provider="claude" accountId="" quotas={[{ provider: 'claude', lastError: 'signed_out', snapshot: null }]} refreshing={false} onRefresh={() => undefined} onOpenDetails={details} onTurnOn={settings} />))
    expect(line().textContent).toBe('Sign in to see usage')
    await act(async () => { line().click(); await Promise.resolve() })
    expect(host!.querySelector('.usage-popover')).not.toBeNull()
  })

  it('never borrows another account or agent numbers for a named account with no reading', async () => {
    await mount(<SidebarUsage provider="claude" accountId="work-1" quotas={[goodSnapshot('claude', 31)]} refreshing={false} onRefresh={() => undefined} onOpenDetails={() => undefined} />)
    const line = host!.querySelector('.sidebar-usage') as HTMLButtonElement
    expect(line.textContent).toBe('Usage is unavailable')
    expect(line.textContent).not.toContain('69%')
    expect(line.getAttribute('aria-label')).not.toContain('Claude Code')
  })
})
