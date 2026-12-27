// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Runtime } from '../types'
import { AgentOfflineStrip, agentOffline } from './AgentOfflineStrip'
import { ConversationStatusLine } from './ConversationStatusLine'
import { QuickSwitcher } from './QuickSwitcher'
import { MessageSearch } from './ExperimentalFeatures'
import type { QuickSwitcherItem } from './quickSwitcherModel'

vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: () => <i /> }))
;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement, root: Root | null = null
afterEach(() => { act(() => root?.unmount()); root = null; host?.remove() })
const show = async (node: React.ReactNode) => {
  if (!root) { host = document.createElement('div'); document.body.append(host); root = createRoot(host) }
  await act(async () => { root!.render(node) })
}
const codex = (status: string, extra = {}) => ({ id: 'r', provider: 'codex', status, ...extra }) as unknown as Runtime

describe('the coding agent is away', () => {
  it('names what is wrong and offers a way out that exists', () => {
    expect(agentOffline(codex('online'), 'Ada')).toBeNull()
    expect(agentOffline(codex('offline'), 'Ada')).toEqual({ text: 'Codex is not running, so Ada cannot work.', action: 'Start Codex' })
    expect(agentOffline(codex('offline', { authState: 'sign_in_failed' }), 'Ada')?.action).toBeNull()
    expect(agentOffline(null, 'Ada')?.text).toContain('No coding agent is connected')
  })

  it('says so when starting did not help', async () => {
    const start = vi.fn(async () => undefined)
    await show(<AgentOfflineStrip runtime={codex('offline')} agentName="Ada" onStart={start} onDetails={vi.fn()} />)
    await act(async () => { [...host.querySelectorAll('button')].find((item) => item.textContent === 'Start Codex')!.click() })
    expect(start).toHaveBeenCalledOnce()
    expect(host.textContent).toContain('It did not come back')
  })
})

describe('what a screen reader hears', () => {
  it('speaks when the state changes, never when a conversation opens', async () => {
    const line = () => host.querySelector('[role="status"]')!.textContent
    await show(<ConversationStatusLine conversationId="a" name="Ada" state="working" />)
    expect(line()).toBe('')
    await show(<ConversationStatusLine conversationId="a" name="Ada" state="approval" />)
    expect(line()).toBe('Ada needs your approval')
    await show(<ConversationStatusLine conversationId="b" name="Bo" state="idle" />)
    expect(line()).toBe('')
  })
})

describe('the command surface', () => {
  const items: QuickSwitcherItem[] = [
    { id: 'c1', kind: 'conversation', title: 'Old', subtitle: '', searchText: 'Old', recentAt: '2026-10-01' },
    { id: 'c2', kind: 'conversation', title: 'New', subtitle: '', searchText: 'New', recentAt: '2026-10-05' },
    { id: 'ada', kind: 'blob', title: 'Ada', subtitle: '', searchText: 'Ada' },
    { id: 'settings', kind: 'action', title: 'Settings', subtitle: '', searchText: 'Settings' },
  ]
  it('starts with who needs you, then recent conversations, then employees', async () => {
    await show(<QuickSwitcher items={items} needsYou={new Set(['c1'])} onChoose={vi.fn()} onClose={vi.fn()} />)
    expect([...host.querySelectorAll('.quick-switcher-label')].map((node) => node.textContent)).toEqual(['Needs you', 'Recent conversations', 'Employees'])
    expect([...host.querySelectorAll('[data-result-id]')].map((node) => node.getAttribute('data-result-id'))).toEqual(['c1', 'c2', 'ada'])
  })

  it('moves between tabs with what was typed', async () => {
    const onPlace = vi.fn()
    const tabs = { places: ['go', 'messages'] as const, onPlace }
    await show(<QuickSwitcher items={items} initialQuery="ada" tabs={tabs} onChoose={vi.fn()} onClose={vi.fn()} />)
    const names = () => [...host.querySelectorAll<HTMLElement>('[role="tab"]')]
    expect(names().map((node) => node.textContent)).toEqual(['Go to', 'Messages'])
    await act(async () => { names()[1]!.click() })
    expect(onPlace).toHaveBeenCalledWith('messages', 'ada')
    await show(<MessageSearch agents={[]} initialQuery="ada" tabs={tabs} onChoose={vi.fn()} onClose={vi.fn()} />)
    expect(host.querySelector('input')!.value).toBe('ada')
    expect(host.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toBe('Messages')
  })
})
