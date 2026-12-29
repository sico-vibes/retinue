// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: h.rpc, inDesktop: true }))

import { OtherAgents, parseProviders, providerLine, useProviderList } from './ProvidersPage'

/** The list as Coding agents shows it (B-25: Providers is no page of its own any more). */
function List({ disabled, onChange }: { disabled: string[]; onChange: (next: string[]) => unknown }) {
  const { rows, failed, load } = useProviderList()
  return <OtherAgents rows={rows ?? []} failed={failed} load={load} disabled={disabled} onChange={onChange} onInstall={() => undefined} />
}

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const LIST = { providers: [
  { provider: 'claude', displayName: 'Claude Code', main: true, enabled: true, found: true, version: '2.1.322' },
  { provider: 'codex', displayName: 'Codex', main: true, enabled: true, found: true, version: null },
  { provider: 'grok', displayName: 'Grok Build', main: false, enabled: false, found: true, version: '0.4.0' },
  { provider: 'antigravity', displayName: 'Antigravity', main: false, enabled: false, found: false, installHint: 'Install Google Antigravity, then scan again.' },
  { displayName: 'No id' },
] }

let root: Root
let host: HTMLDivElement
beforeEach(() => { h.rpc.mockReset(); host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })
const settle = async () => { await act(async () => { await Promise.resolve(); await Promise.resolve() }) }

describe('the other coding agents', () => {
  it('reads only well-formed rows and never guesses what is installed', () => {
    const rows = parseProviders(LIST)
    expect(rows.map((row) => row.provider)).toEqual(['claude', 'codex', 'grok', 'antigravity'])
    expect(providerLine(rows[0])).toBe('Installed · 2.1.322')
    expect(providerLine(rows[1])).toBe('Installed')
    expect(providerLine(rows[2])).toBe('Installed · 0.4.0 · Off: not offered to employees')
    expect(providerLine(rows[3])).toBe('Not installed. Install Google Antigravity, then scan again.')
    expect(parseProviders(null)).toEqual([])
  })

  it('gives the main coding agents no switch', async () => {
    h.rpc.mockResolvedValue(LIST)
    await act(async () => { root.render(<List disabled={['grok', 'antigravity']} onChange={vi.fn()} />) })
    await settle()
    expect(host.textContent).toContain('Claude Code')
    expect(host.querySelector('[aria-label="Use Claude Code"]')).toBeNull()
    expect(host.querySelector('[aria-label="Use Codex"]')).toBeNull()
    expect(host.querySelector<HTMLButtonElement>('[aria-label="Use Grok Build"]')?.getAttribute('aria-checked')).toBe('false')
  })

  it('switches an optional coding agent on by taking its id off the stored list', async () => {
    h.rpc.mockResolvedValue(LIST)
    const onChange = vi.fn().mockResolvedValue(null)
    await act(async () => { root.render(<List disabled={['grok', 'antigravity', 'runtime-x']} onChange={onChange} />) })
    await settle()
    await act(async () => { host.querySelector<HTMLButtonElement>('[aria-label="Use Grok Build"]')!.click() })
    await settle()
    // Other entries (another provider, one installed copy turned off) are kept.
    expect(onChange).toHaveBeenCalledWith(['antigravity', 'runtime-x'])
    // The list is read again afterwards, so the page shows what the daemon says is true.
    expect(h.rpc.mock.calls.filter(([method]) => method === 'provider.list').length).toBe(2)
  })

  it('says so when the list cannot be read', async () => {
    h.rpc.mockRejectedValue(new Error('offline'))
    await act(async () => { root.render(<List disabled={[]} onChange={vi.fn()} />) })
    await settle()
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('The list of coding agents could not be read.')
  })
})
