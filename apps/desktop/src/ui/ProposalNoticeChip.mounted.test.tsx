// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

// The real canvas needs WebGL; the face's label is what the notice promises.
vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: ({ label }: { label?: string }) => <div data-face={label ?? ''} /> }))
import { HireNoticeChip } from './ProposalNoticeChip'
import type { Agent } from '../types'

let root: Root | null = null
let host: HTMLDivElement | null = null

beforeEach(() => { (globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true })
afterEach(() => { if (root) act(() => root!.unmount()); host?.remove(); root = null; host = null })

async function mount(meta: Record<string, unknown>, text: string, agents: readonly Agent[] = []) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root!.render(<HireNoticeChip text={text} meta={meta} agents={agents} />) })
}

// Hidden on purpose: a hired employee can be hidden, and the lookup must still find it.
const wolfie = { id: 'agent-wolfie', name: 'Wolfie', color: 'coral', runtimeId: 'rt-1', hidden: true } as Agent
const dex = { id: 'agent-dex', name: 'Dex', color: 'sky', runtimeId: 'rt-2' } as Agent

describe('hire proposal notice', () => {
  it('shows a face and name for each id, and the project, when agentIds are present', async () => {
    await mount({ kind: 'proposal', proposalKind: 'hire', agentIds: ['agent-wolfie', 'agent-dex'], names: ['Wolfie', 'Dex'], projectName: 'Waveora' }, 'Approved: hired Wolfie and Dex into Waveora', [wolfie, dex])
    expect(host!.querySelector('.team-chip.hire')).not.toBeNull()
    expect(host!.querySelectorAll('[data-face]')).toHaveLength(2)
    expect(host!.querySelector('[data-face="Wolfie"]')).not.toBeNull()
    expect(host!.querySelector('[data-face="Dex"]')).not.toBeNull()
    expect(host!.textContent).toContain('Hired')
    expect(host!.textContent).toContain('Wolfie, Dex')
    expect(host!.textContent).toContain('into Waveora')
  })

  it('falls back to the plain notice when agentIds are missing', async () => {
    await mount({ kind: 'proposal', proposalKind: 'hire' }, 'Approved: hired Wolfie into Waveora')
    expect(host!.querySelector('.team-chip.hire')).toBeNull()
    expect(host!.querySelector('[data-face]')).toBeNull()
    expect(host!.querySelector('.team-notice')?.textContent).toBe('Approved: hired Wolfie into Waveora')
  })
})
