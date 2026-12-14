// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it } from 'vitest'
import { SidebarUsage } from './SidebarUsage'

let root: Root | null = null
let host: HTMLDivElement | null = null

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
})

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
})
