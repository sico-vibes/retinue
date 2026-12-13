// @vitest-environment happy-dom
// Issue #16: side conversations (one bot asking another) settle like main ones:
// Archive, Dismiss for a failed one, and "Clear finished" on the parent.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Session } from '../types'
import { ConversationsPanel } from './ConversationsPanel'

vi.mock('../tauri', () => ({ rpc: vi.fn().mockResolvedValue({}), inDesktop: false, previewMode: false }))

const base = { runtimeId: 'rt', sortOrder: 0, projectId: null, description: '', instructions: '', color: 'mint', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {}, maxConcurrency: 1, defaultProject: null, archived: false, createdAt: '2026-10-01T00:00:00.000Z', updatedAt: '2026-10-01T00:00:00.000Z' }
const alpha = { ...base, id: 'agent-alpha', name: 'Alpha' } as Agent
const beta = { ...base, id: 'agent-beta', name: 'Beta' } as Agent
const said = [{ id: 'm1', role: 'user', text: 'hi' }] as Session['messages']
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
const main: Session = { id: 'main', runtimeId: 'rt', agentId: alpha.id, title: 'Plan the release', state: 'idle', messages: said, createdAt: ago(60), updatedAt: ago(5) }
const side = (id: string, state: string, minutes: number): Session => ({ id, runtimeId: 'rt', agentId: alpha.id, title: `Side ${id}`, state, messages: said, createdAt: ago(minutes), updatedAt: ago(minutes), link: { kind: 'side', peerAgentId: beta.id, spawnedFromSessionId: 'main' } } as Session)

let root: Root | null = null
let host: HTMLDivElement | null = null
beforeEach(() => { (globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true })
afterEach(() => { if (root) act(() => root!.unmount()); root = null; host?.remove(); host = null })

function mount(sessions: Session[], onArchive = vi.fn()) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  act(() => root!.render(<ConversationsPanel agent={alpha} agents={[alpha, beta]} sessions={sessions} selectedSessionId={null} sideSessionId={null} canCreate
    onSelect={vi.fn()} onOpenSide={vi.fn()} onNew={vi.fn()} onRename={vi.fn()} onArchive={onArchive} onDelete={vi.fn()} />))
  return { host, onArchive }
}

const menuLabels = () => [...document.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent?.trim() ?? '')
const menuItem = (label: string) => [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].find((item) => item.textContent?.includes(label))
function rightClick(row: Element) {
  act(() => { row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 10, clientY: 10 })) })
}
function expandMain(view: HTMLElement) {
  const twisty = view.querySelector<HTMLButtonElement>('.convo-twisty')
  if (twisty && !twisty.classList.contains('open')) act(() => twisty.click())
}

describe('side conversations settle (issue #16)', () => {
  it('offers Archive on a finished side conversation and Dismiss on a failed one', () => {
    const { host: view, onArchive } = mount([main, side('done', 'idle', 10), side('broke', 'failed', 20)])
    expandMain(view)
    const rows = [...view.querySelectorAll('.convo-row.side')]
    expect(rows).toHaveLength(2)
    rightClick(rows.find((row) => row.textContent?.includes('Side done'))!)
    expect(menuLabels()).toEqual(expect.arrayContaining(['Archive', 'Copy conversation ID']))
    act(() => menuItem('Archive')!.click())
    expect(onArchive).toHaveBeenCalledWith(expect.objectContaining({ id: 'done' }))
    rightClick(view.querySelectorAll('.convo-row.side')[1]!)
    expect(menuLabels()).toContain('Dismiss')
  })

  it('does not archive a side conversation that is still working', () => {
    const { host: view } = mount([main, side('busy', 'working', 1)])
    expandMain(view)
    rightClick(view.querySelector('.convo-row.side')!)
    expect(menuItem('Archive')?.getAttribute('aria-disabled') === 'true' || (menuItem('Archive') as HTMLButtonElement | undefined)?.disabled).toBe(true)
  })

  it('clears every finished or failed side conversation from the parent, leaving working ones', () => {
    const { host: view, onArchive } = mount([main, side('done', 'idle', 10), side('broke', 'failed', 20), side('busy', 'working', 1)])
    rightClick(view.querySelector('.convo-row.main')!)
    act(() => menuItem('Clear finished side conversations (2)')!.click())
    expect(onArchive.mock.calls.map(([session]) => session.id).sort()).toEqual(['broke', 'done'])
  })

  it('leaves the parent menu without Clear finished when nothing has finished', () => {
    const { host: view } = mount([main, side('busy', 'working', 1)])
    rightClick(view.querySelector('.convo-row.main')!)
    expect(menuLabels().some((label) => label.startsWith('Clear finished'))).toBe(false)
  })
})
