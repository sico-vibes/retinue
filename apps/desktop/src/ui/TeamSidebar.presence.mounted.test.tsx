// @vitest-environment happy-dom
// 30 November 2026: a delegated task runs in a side conversation, so an employee's main conversation can sit idle
// while it works. The roster must read presence across every conversation it runs, not only the main one.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Project, Runtime, Session } from '../types'
import { TeamSidebar, type TeamSidebarActions } from './TeamSidebar'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: h.rpc, inDesktop: false, previewMode: false }))

import { resetCatalogCacheForTests } from './catalogCache'

function agent(partial: Pick<Agent, 'id' | 'name' | 'runtimeId' | 'sortOrder'> & Partial<Agent>): Agent {
  return {
    description: '', instructions: '', color: 'mint', model: null, thinking: null, serviceTier: null,
    customArgs: [], customEnv: {}, maxConcurrency: 1, defaultProject: null, archived: false,
    createdAt: '2026-10-01T00:00:00.000Z', updatedAt: '2026-10-01T00:00:00.000Z', ...partial,
  }
}

const alpha = agent({ id: 'agent-alpha', name: 'Alpha', runtimeId: 'rt', sortOrder: 0, projectId: 'p1' })
const projects: Project[] = [{ id: 'p1', name: 'Korus', path: null, sortOrder: 0 }]
const runtimes: Runtime[] = [{ id: 'rt', provider: 'codex', status: 'ready' }]

const ago = (ms: number) => new Date(Date.now() - ms).toISOString()

function session(id: string, extra: Partial<Session> = {}): Session {
  return { id, runtimeId: 'rt', agentId: 'agent-alpha', updatedAt: ago(30 * 60_000), ...extra }
}

function actions(): TeamSidebarActions {
  return {
    onSelect: vi.fn(), onCreate: vi.fn(), onCreateProject: vi.fn(), onEdit: vi.fn(), onArchive: vi.fn(),
    onDuplicate: vi.fn(), onExportBlob: vi.fn(), onRename: vi.fn(), onTogglePin: vi.fn(), onMove: vi.fn(),
    onReorder: vi.fn(), onPlace: vi.fn(), onSetHidden: vi.fn(), onToggleLock: vi.fn(), onToggleUnread: vi.fn(),
    onCopyConversationId: vi.fn(), onDeleteConversation: vi.fn(), onRenameProject: vi.fn(), onChangeProjectFolder: vi.fn(),
    onDeleteProject: vi.fn(), onToggleProjectCollapsed: vi.fn(), onOpenRuntimeSettings: vi.fn(),
  }
}

let root: Root | null = null
let host: HTMLDivElement | null = null

beforeEach(() => {
  (globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  h.rpc.mockReset()
  resetCatalogCacheForTests()
})

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
})

function mount(sessions: Session[]) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  act(() => root!.render(<TeamSidebar agents={[alpha]} projects={projects} sessions={sessions} runtimes={runtimes} connected now={Date.now()} pinnedIds={[]} unreadSessionIds={new Set()} approvalSessionIds={new Set()} selectedAgentId="agent-alpha" onOpenSearch={vi.fn()} actions={actions()} />))
  return host.querySelector<HTMLButtonElement>('.team-row[data-agent-id="agent-alpha"]')!
}

const oldMain = (messages: Session['messages'] = [{ role: 'assistant', content: 'Done earlier' }]) =>
  session('main', { state: 'idle', updatedAt: ago(30 * 60_000), messages })

describe('employee presence across conversations', () => {
  it('shows Working, a live timer and a working blob while a delegated conversation runs', () => {
    const view = mount([
      oldMain(),
      session('delegated', { state: 'working', updatedAt: ago(5_000), lastMessageAt: ago(5_000), link: { kind: 'side', peerAgentId: 'agent-beta' } }),
    ])
    expect(view.querySelector('.pro-status')?.getAttribute('aria-label')).toBe('Working')
    expect(view.querySelector('.pro-row-timer')).not.toBeNull()
    expect(view.querySelector('.profile-photo-mark')?.className).not.toContain('is-resting')
    expect(view.querySelector('.presence-ring')?.className).toContain('is-working')
    // The row's live label comes from the working conversation rather than the idle main one.
    expect(view.querySelector('.bot-row-preview')?.textContent).toBe('Typing…')
  })

  it('shows Needs you when any conversation waits for permission', () => {
    const view = mount([
      oldMain(),
      session('delegated', { state: 'waiting_permission', updatedAt: ago(5_000), link: { kind: 'side', peerAgentId: 'agent-beta' } }),
    ])
    expect(view.querySelector('.pro-status')?.getAttribute('aria-label')).toBe('Needs you')
    expect(view.querySelector('.profile-photo-mark')?.className).not.toContain('is-resting')
  })

  it('still shows Sleeping when the only activity is an old main conversation', () => {
    const view = mount([oldMain()])
    expect(view.querySelector('.pro-status')).toBeNull()
    expect(view.querySelector('.profile-photo-mark')?.className).toContain('is-resting')
    expect(view.querySelector('.presence-ring')?.className).toContain('is-offline')
    expect(view.querySelector('.bot-row-preview')?.textContent).toBe('Done earlier')
  })

  it('keeps the idle preview from the main conversation while a newer finished one keeps the blob awake', () => {
    const view = mount([
      oldMain([{ role: 'assistant', content: 'Earlier reply' }]),
      session('finished-side', { state: 'completed', updatedAt: ago(2 * 60_000), link: { kind: 'side', peerAgentId: 'agent-beta' } }),
    ])
    expect(view.querySelector('.profile-photo-mark')?.className).not.toContain('is-resting')
    expect(view.querySelector('.bot-row-preview')?.textContent).toBe('Earlier reply')
  })
})
