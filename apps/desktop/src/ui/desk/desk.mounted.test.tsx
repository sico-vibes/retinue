// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Session } from '../../types'

vi.mock('../../blob/BlobCanvas', () => ({ BlobCanvas: () => <i data-blob /> }))
import { DeskSidebar, type DeskSidebarProps } from './DeskSidebar'
import { setDeskFilter, setDeskFolded } from './deskState'
import { NowBar } from './NowBar'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
const now = Date.parse('2026-12-22T12:00:00Z')
const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString()
const agent = (id: string) => ({ id, name: id, runtimeId: 'r', color: 'blue' }) as Agent
const session = (id: string, agentId: string, state: string, minutes: number, more: Partial<Session> = {}) => ({ id, agentId, runtimeId: 'r', state, title: id, lastMessageAt: at(minutes), updatedAt: at(minutes), messages: [{ id: `${id}-m`, role: 'assistant', content: 'Hello' }], ...more }) as unknown as Session

let host: HTMLDivElement, root: Root
const render = (node: React.ReactNode) => act(async () => { root.render(node) })
beforeEach(() => { setDeskFolded(false); setDeskFilter(null); host = document.body.appendChild(document.createElement('div')); root = createRoot(host) })
afterEach(async () => { await act(async () => root.unmount()); host.remove() })

function props(more: Partial<DeskSidebarProps> = {}): DeskSidebarProps {
  return { agents: [agent('Ada'), agent('Wu')], sessions: [session('one', 'Ada', 'completed', 5), session('two', 'Wu', 'completed', 9)], projects: [], permissions: [], unread: new Set(), pinnedIds: [], now, selectedSessionId: 'one', connected: true, place: null,
    onOpen: vi.fn(), onOpenEmployee: vi.fn(), onNew: vi.fn(), onSearch: vi.fn(), onPlace: vi.fn(), actions: {} as DeskSidebarProps['actions'], onRename: vi.fn(), onArchive: vi.fn(), onDelete: vi.fn(), ...more }
}
const rows = () => Array.from(host.querySelectorAll<HTMLButtonElement>('.desk-row')).map((row) => row.dataset.sessionId)
const button = (name: string) => Array.from(host.querySelectorAll('button')).find((item) => (item.getAttribute('aria-label') ?? item.textContent ?? '').startsWith(name))!

describe('DeskSidebar', () => {
  it('narrows the list to one person and back', async () => {
    const p = props(); await render(<DeskSidebar {...p} />)
    expect(rows()).toEqual(['one', 'two'])
    await act(async () => button('Wu, Free').click())
    expect(rows()).toEqual(['two']); expect(p.onOpenEmployee).toHaveBeenCalledOnce()
    await act(async () => button('Show all').click())
    expect(rows()).toEqual(['one', 'two'])
  })
  it('opens a conversation and moves through the list with the arrow keys', async () => {
    const p = props(); await render(<DeskSidebar {...p} />)
    const all = host.querySelectorAll<HTMLButtonElement>('.desk-row')
    expect(all[0]!.getAttribute('aria-current')).toBe('page')
    all[0]!.focus()
    await act(async () => { all[0]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true })) })
    expect(document.activeElement).toBe(all[1])
    await act(async () => all[1]!.click())
    expect(p.onOpen).toHaveBeenCalledWith(p.sessions[1])
  })
  it('shows a long history in steps, never losing a row', async () => {
    const many = Array.from({ length: 50 }, (_, index) => session(`s${index}`, 'Ada', 'completed', index + 1))
    await render(<DeskSidebar {...props({ sessions: many })} />)
    expect(rows()).toHaveLength(12)
    await act(async () => button('Show 30 more').click()); expect(rows()).toHaveLength(42)
    await act(async () => button('Show 8 more').click()); expect(rows()).toHaveLength(50)
    await act(async () => button('Show fewer').click()); expect(rows()).toHaveLength(12)
  })
  it('folds to portraits and remembers it', async () => {
    await render(<DeskSidebar {...props()} />)
    await act(async () => button('Fold the sidebar').click())
    expect(rows()).toEqual([]); expect(button('Ada, Free')).toBeTruthy()
    expect(localStorage.getItem('retinue.desk.folded')).toBe('1')
  })
  it('offers what the Classic menu offers, and can bring a hidden person back', async () => {
    const actions = { onSetHidden: vi.fn() } as unknown as DeskSidebarProps['actions']
    await render(<DeskSidebar {...props({ actions, agents: [agent('Ada'), { ...agent('Wu'), hidden: true }] })} />)
    expect(button('Wu, Free')).toBeUndefined()
    await act(async () => button('Show 1 hidden').click())
    await act(async () => { button('Wu, Free').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })) })
    const items = Array.from(document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
    expect(items.map((item) => item.textContent)).toEqual(expect.arrayContaining(['New conversation', 'Pin', 'Duplicate', 'Show in sidebar', 'Archive']))
    await act(async () => items.find((item) => item.textContent === 'Show in sidebar')!.click())
    expect(actions.onSetHidden).toHaveBeenCalledWith(expect.objectContaining({ id: 'Wu' }), false)
  })
  it('cannot archive or delete a conversation that is working', async () => {
    await render(<DeskSidebar {...props({ sessions: [session('busy', 'Ada', 'working', 1)] })} />)
    await act(async () => { host.querySelector('.desk-row')!.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true })) })
    const item = (name: string) => Array.from(document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')).find((entry) => entry.textContent?.startsWith(name))!
    expect(item('Archive').disabled).toBe(true); expect(item('Delete').disabled).toBe(true); expect(item('Rename').disabled).toBe(false)
  })
})

describe('NowBar', () => {
  const bar = (value: Session | null, more: Partial<Parameters<typeof NowBar>[0]> = {}) => <NowBar session={value} agentName="Ada" request={null} onStop={vi.fn()} onReview={vi.fn()} {...more} />
  const file = { id: 'f', turnId: 't1', path: 'a.ts', detail: { diff: '+a' } }
  const running = session('s', 'Ada', 'working', 1, { turns: [{ id: 't1', state: 'running' }] } as unknown as Partial<Session>)
  const finished = session('s', 'Ada', 'completed', 0, { turns: [{ id: 't1', state: 'completed' }], files: [file] } as unknown as Partial<Session>)

  it('is absent when nothing happens, and does not announce an old conversation', async () => {
    await render(bar(session('s', 'Ada', 'idle', 1))); expect(host.querySelector('.now-bar')).toBeNull()
    await render(bar(finished)); expect(host.querySelector('.now-bar')).toBeNull()
  })
  it('says what runs with Stop, then what changed with Review', async () => {
    const onStop = vi.fn(), onReview = vi.fn()
    await render(bar(running, { onStop, onReview })); expect(host.textContent).toContain('Ada is working')
    await act(async () => button('Stop').click()); expect(onStop).toHaveBeenCalledOnce()
    await render(bar(finished, { onStop, onReview })); expect(host.textContent).toContain('1 file changed')
    await act(async () => button('Review').click())
    expect(onReview).toHaveBeenCalledOnce(); expect(host.querySelector('.now-bar')).toBeNull()
  })
  it('gives its place to a request and adds no answer of its own', async () => {
    await render(bar(running, { request: <div id="card">Run it?</div> }))
    expect(host.querySelector('[data-state="needs-you"] #card')).not.toBeNull(); expect(host.querySelectorAll('button')).toHaveLength(0)
  })
})
