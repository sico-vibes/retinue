// @vitest-environment happy-dom
// 26 November 2026 (owner; installed app since 28 November 2026): Employees mode without the Projects view. Under the CEO a Local | Remote switch
// shows this computer's team or the linked devices; the Conversations column docks every settled conversation in one shelf.
// The installed app shows it too; only the preview's `?sidebar=classic` brings back Projects | Team.
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Project, Session } from '../types'

const h = vi.hoisted(() => ({ rpc: vi.fn(async () => ({})), preview: true }))
vi.mock('../tauri', () => ({ rpc: h.rpc, inDesktop: false, get previewMode() { return h.preview } }))

import { TeamSidebar, type TeamSidebarActions } from './TeamSidebar'
import { ConversationsPanel } from './ConversationsPanel'

const base = { description: '', instructions: '', color: 'mint', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {}, maxConcurrency: 1, defaultProject: null, archived: false, createdAt: '2026-10-01T00:00:00.000Z', updatedAt: '2026-10-01T00:00:00.000Z' }
const ceo = { ...base, id: 'ceo', name: 'Manager', runtimeId: 'rt', sortOrder: 0, role: 'CEO', systemRole: 'manager' } as unknown as Agent
const alpha = { ...base, id: 'alpha', name: 'Alpha', runtimeId: 'rt', sortOrder: 1, projectId: 'p1' } as Agent
const projects: Project[] = [{ id: 'p1', name: 'Korus', path: 'D:\\korus', sortOrder: 0 }, { id: 'p2', name: 'Site', path: 'D:\\site', sortOrder: 1 }]
const ago = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString()
const said = [{ id: 'm1', role: 'user', text: 'hi' }] as Session['messages']
const convo = (id: string, projectId: string, hours: number) => ({ id, runtimeId: 'rt', agentId: 'alpha', title: id, projectId, messages: said, createdAt: ago(hours), updatedAt: ago(hours), lastMessageAt: ago(hours) }) as unknown as Session
const actions = new Proxy({}, { get: () => vi.fn() }) as TeamSidebarActions

let cleanup: (() => void) | null = null
afterEach(() => { cleanup?.(); cleanup = null; window.localStorage.clear(); h.preview = true })
function mount(node: React.ReactNode) {
  const host = document.createElement('div'); document.body.append(host)
  const root = createRoot(host)
  act(() => root.render(node))
  cleanup = () => { act(() => root.unmount()); host.remove() }
  return host
}
const sidebar = (machines: React.ReactNode = null, remoteCount = 0) => <TeamSidebar agents={[ceo, alpha]} projects={projects} sessions={[]} runtimes={[]} connected now={Date.now()} pinnedIds={[]} unreadSessionIds={new Set()} approvalSessionIds={new Set()} selectedAgentId={null} onOpenSearch={vi.fn()} actions={actions} onOpenConversation={vi.fn()} onStartInProject={vi.fn()} machines={machines} remoteCount={remoteCount} />
const switchLabels = (host: HTMLElement) => [...host.querySelectorAll('.sidebar-view-switch button')].map((button) => button.textContent)
const click = (element: Element | null | undefined) => act(() => { (element as HTMLElement).click() })

describe('Local | Remote sidebar', () => {
  it('replaces Projects | Team with Local | Remote, Local listing the team', () => {
    const host = mount(sidebar())
    expect(switchLabels(host)).toEqual(['Local1', 'Remote0'])
    expect(host.querySelector('.ps-project, .ps-fold')).toBeNull()
    expect(host.textContent).toContain('Alpha')
    expect(host.textContent).toContain('Hire an employee')
  })
  it('shows linked devices only under Remote, and says how to link one when there are none', () => {
    let host = mount(sidebar(<div className="devices-here">Laptop</div>, 1))
    expect(host.querySelector('.devices-here')).toBeNull()
    click([...host.querySelectorAll('.sidebar-view-switch button')][1])
    expect(host.querySelector('.devices-here')).not.toBeNull()
    expect(host.textContent).not.toContain('Hire an employee')
    expect(window.localStorage.getItem('retinue.sidebar.place')).toBe('remote')
    cleanup?.(); cleanup = null
    host = mount(sidebar())
    expect(host.textContent).toContain('No other devices are linked')
  })
  it('shows Local | Remote in the installed app too (owner, 28 November 2026)', () => {
    h.preview = false
    const host = mount(sidebar())
    expect(switchLabels(host)).toEqual(['Local1', 'Remote0'])
  })
  it('docks every project\'s settled conversations in one searchable shelf in the Conversations column', () => {
    const host = mount(<ConversationsPanel agent={alpha} agents={[alpha]} projects={projects} sessions={[convo('live', 'p1', 1), convo('old korus', 'p1', 24 * 9), convo('old site', 'p2', 24 * 20)]} selectedSessionId={null} sideSessionId={null} canCreate onSelect={vi.fn()} onOpenSide={vi.fn()} onNew={vi.fn()} onRename={vi.fn()} onDelete={vi.fn()} />)
    expect(host.querySelectorAll('.convo-settled')).toHaveLength(0)
    expect(host.querySelector('.convo-shelf .pro-shelf-count')?.textContent).toBe('2')
    expect(host.querySelector('[data-project-id="p2"]')?.textContent).toContain('Everything here is settled.')
    click(host.querySelector('.convo-shelf .pro-settled-head'))
    expect([...host.querySelectorAll('.convo-shelf .convo-title')].map((node) => node.textContent)).toEqual(['old korus', 'old site'])
    expect(host.querySelector('.convo-shelf')?.textContent).toContain('Site')
    const input = host.querySelector<HTMLInputElement>('.convo-shelf input')!
    act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'site'); input.dispatchEvent(new Event('input', { bubbles: true })) })
    expect([...host.querySelectorAll('.convo-shelf .convo-title')].map((node) => node.textContent)).toEqual(['old site'])
  })
})
