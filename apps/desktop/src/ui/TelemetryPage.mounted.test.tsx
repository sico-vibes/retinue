// @vitest-environment happy-dom
// 12 December 2026: telemetry is an experimental development aid, off by
// default. The page must say so above its switch; the single Experiment badge
// sits beside the page title in SettingsSheet, never again inside the sentence.
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const rpc = vi.fn()
vi.mock('../tauri', () => ({ rpc: (method: string, params: unknown) => rpc(method, params) }))

const { TelemetryPage } = await import('./TelemetryPage')

const status = {
  enabled: false, configured: true,
  endpoint: 'https://dashboard.synthet.me/database/functions/v1/retinue-telemetry',
  installId: 'install-1', queued: 0, oldestAt: null, lastAttemptAt: null,
  backoffUntil: null, lastError: null,
  batch: { maxEvents: 200, maxBytes: 65536 }, queueLimit: 2000,
}
const events = { events: [], count: 0, bytes: 0, total: 0, maxEvents: 200, maxBytes: 65536 }

let root: Root | null = null
let host: HTMLDivElement | null = null
afterEach(() => { if (root) act(() => root!.unmount()); root = null; host?.remove(); host = null; rpc.mockReset() })

async function mount(node: ReactNode) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root!.render(node) })
  await act(async () => { await Promise.resolve(); await Promise.resolve() })
  return host
}

describe('Telemetry page', () => {
  it('states the temporary, content-free default above an off switch, with no badge inside the sentence', async () => {
    rpc.mockImplementation(async (method: string) => method === 'telemetry.status' ? status : events)
    const el = await mount(<TelemetryPage connected />)
    const statement = [...el.querySelectorAll('p.settings-intro')].find((p) => p.textContent?.includes('Experimental. Telemetry exists only to help debug'))
    expect(statement).toBeTruthy()
    expect(statement!.textContent?.startsWith('Experimental. Telemetry exists only to help debug')).toBe(true)
    expect(statement!.textContent).toContain('it never sends message text, prompts, file paths or names')
    expect(statement!.textContent).toContain('it will be removed before the official release')
    expect(statement!.querySelector('.theme-pack-tag')).toBeNull()
    const toggle = el.querySelector('[role="switch"][aria-label="Send anonymous usage data"]')!
    expect(toggle.getAttribute('aria-checked')).toBe('false')
    expect(statement!.compareDocumentPosition(toggle) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
})
