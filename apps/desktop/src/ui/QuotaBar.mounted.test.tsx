// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { rpc } from '../tauri'
import { ProviderLimits } from './QuotaBar'
import type { QuotaProviderRow } from './quotaModel'

vi.mock('../tauri', () => ({ rpc: vi.fn() }))

let root: Root | null = null
let host: HTMLDivElement | null = null

const row = (extra: Partial<QuotaProviderRow> = {}): QuotaProviderRow => ({
  key: 'claude:',
  provider: 'claude',
  accountId: '',
  accountLabel: null,
  name: 'Claude Code',
  status: null,
  stale: false,
  readOff: false,
  signedOut: false,
  fetchedAt: '2026-12-11T12:00:00Z',
  resetCredits: null,
  windows: [{
    key: 'five_hour-0', id: 'five_hour', kind: 'session', label: 'Session', short: '5h',
    usedPercent: 25, remainingPercent: 75, resetsAt: new Date(Date.now() + 2 * 3_600_000).toISOString(),
    durationMins: 300, refillPercent: 25,
  }],
  ...extra,
})

async function mount(element: React.ReactElement) {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  await act(async () => { root!.render(element) })
  return host
}

const clickText = async (label: string) => {
  const button = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((item) => item.textContent?.trim() === label)
  expect(button, label).toBeTruthy()
  await act(async () => { button!.click() })
}

beforeEach(() => {
  localStorage.clear()
  vi.mocked(rpc).mockReset()
})

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
})

describe('usage rows', () => {
  it('shows % left by default and remembers the % used toggle', async () => {
    await mount(<ProviderLimits row={row()} />)
    const value = () => host!.querySelector<HTMLButtonElement>('.limit-value')!
    const fill = () => host!.querySelector<HTMLElement>('.quota-meter > b')!
    expect(value().textContent).toBe('75% left')
    expect(fill().getAttribute('style')).toContain('width: 75%')
    await act(async () => { value().click() })
    expect(value().textContent).toBe('25% used')
    expect(fill().getAttribute('style')).toContain('width: 25%')
    expect(localStorage.getItem('retinue.usage.showUsed')).toBe('1')
  })

  it('labels a named account beside its provider', async () => {
    await mount(<ProviderLimits row={row({ accountId: 'acct', accountLabel: 'Work' })} />)
    expect(host!.querySelector('.usage-account')?.textContent).toBe('Work')
    expect(host!.querySelector('.usage-provider-title')?.textContent).toContain('Claude Code')
  })

  it('keeps an unknown or failed reading unavailable, never zero', async () => {
    await mount(<ProviderLimits row={row({ windows: [], status: 'Unavailable' })} />)
    expect(host!.textContent).toContain('Unavailable')
    expect(host!.textContent).not.toContain('0%')
    expect(host!.querySelector('.limit-row')).toBeNull()
  })

  it('shows the switch, not a number, when reading is off', async () => {
    const onTurnOn = vi.fn()
    await mount(<ProviderLimits row={row({ windows: [], readOff: true, status: 'Usage reading is off' })} onTurnOn={onTurnOn} />)
    expect(host!.textContent).toContain('Usage reading is off')
    await clickText('Open Settings')
    expect(onTurnOn).toHaveBeenCalledOnce()
  })

  it('says an agent is signed out', async () => {
    await mount(<ProviderLimits row={row({ windows: [], signedOut: true, status: 'Signed out' })} />)
    expect(host!.textContent).toContain('Signed out')
  })
})

describe('reset credits', () => {
  const credits = {
    availableCount: 2,
    nextCreditId: 'credit-session',
    nextExpiresAt: null,
    options: [
      { creditId: 'credit-session', kind: 'session', label: '5-hour reset', description: 'Refills your 5-hour limit.', availableCount: 1, expiresAt: null },
      { creditId: 'credit-weekly', kind: 'weekly', label: 'Weekly reset', description: 'Refills your weekly limit.', availableCount: 1, expiresAt: null },
    ],
  }

  it('never spends without the card: choose, request, then approve', async () => {
    vi.mocked(rpc)
      .mockResolvedValueOnce({ status: 'pending', approval: { id: 'card-1', title: 'Spend one Claude Code reset credit?', detail: 'Spend one Claude Code reset credit (credit-weekly) on your account.', provider: 'claude', accountId: '', creditId: 'credit-weekly' } })
      .mockResolvedValueOnce({ status: 'spent', outcome: 'reset' })
    const refresh = vi.fn()
    await mount(<ProviderLimits row={row({ resetCredits: credits })} onRefreshQuota={refresh} />)
    expect(host!.textContent).toContain('2 reset credits')
    await clickText('Use a reset')
    expect(document.body.textContent).toContain('Choose which reset to spend')
    expect(document.body.textContent).not.toContain('Approve and spend')
    const weekly = [...document.body.querySelectorAll<HTMLButtonElement>('.usage-reset-option')].find((item) => item.textContent?.includes('Weekly reset'))!
    await act(async () => { weekly.click() })
    await clickText('Continue')
    expect(rpc).toHaveBeenNthCalledWith(1, 'quota.consumeResetCredit', { provider: 'claude', accountId: undefined, creditId: 'credit-weekly' })
    expect(document.body.textContent).toContain('Spend one Claude Code reset credit?')
    expect(document.body.textContent).toContain('This changes your account')
    await clickText('Approve and spend')
    expect(rpc).toHaveBeenNthCalledWith(2, 'quota.consumeResetCredit', { approvalId: 'card-1', decision: 'approve' })
    expect(host!.textContent).toContain('Reset applied')
    expect(refresh).toHaveBeenCalledOnce()
  })

  it('denies without spending', async () => {
    vi.mocked(rpc)
      .mockResolvedValueOnce({ status: 'pending', approval: { id: 'card-2', title: 'Spend one Claude Code reset credit?', detail: 'Spend one credit.', provider: 'claude', accountId: '', creditId: 'credit-session' } })
      .mockResolvedValueOnce({ status: 'denied' })
    await mount(<ProviderLimits row={row({ resetCredits: credits })} />)
    await clickText('Use a reset')
    await clickText('Continue')
    await clickText('Deny')
    expect(rpc).toHaveBeenNthCalledWith(2, 'quota.consumeResetCredit', { approvalId: 'card-2', decision: 'deny' })
    expect(host!.textContent).toContain('Denied. Nothing was spent.')
  })

  it('shows a provider failure without showing the approve button', async () => {
    vi.mocked(rpc).mockReset().mockRejectedValueOnce(new Error('The provider could not be reached.'))
    await mount(<ProviderLimits row={row({ resetCredits: credits })} />)
    await clickText('Use a reset')
    await clickText('Continue')
    expect(document.body.textContent).toContain('The provider could not be reached.')
    expect(document.body.textContent).not.toContain('Approve and spend')
  })
})
