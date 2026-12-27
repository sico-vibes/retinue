// @vitest-environment happy-dom
// The hire dialog (owner, 9 November 2026): a preset can be renamed, given a personality (its
// prompt editable) and skills switched on or off, with toggles, before `project.hire` is called.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const rpc = vi.fn()
vi.mock('../tauri', () => ({
  rpc: (method: string, params: unknown) => rpc(method, params),
  listenForDaemonEvents: async () => () => undefined,
}))

const { TeamPage } = await import('./TeamPage')
const { PRESETS } = await import('../team/presets')
const { Toasts } = await import('./parts')
const { dismissToast } = await import('./parts/toast')

let root: Root | null = null
let host: HTMLDivElement | null = null
afterEach(() => { if (root) act(() => root!.unmount()); root = null; host?.remove(); host = null; rpc.mockReset(); document.body.innerHTML = ''
  // Notices belong to the window, not to the page: one left by a hire would still be up in the next test.
  for (let id = 1; id < 50; id += 1) dismissToast(id)
})
const settle = () => act(async () => { for (let index = 0; index < 4; index += 1) await Promise.resolve() })
const click = async (element: Element | null | undefined) => { if (!element) throw new Error('missing element'); await act(async () => { (element as HTMLElement).click() }) }

describe('hire dialog', () => {
  it('hires a renamed preset with its personality, chosen skills and no project, using toggles', async () => {
    rpc.mockImplementation(async (method: string) => {
      if (method === 'project.hire') return { agentId: 'new-ada', created: true }
      if (method === 'runtime.models') throw new Error('offline')
      return {}
    })
    const runtimes = [{ id: 'rt-codex', provider: 'codex', status: 'online', capabilities: { newSession: true } }]
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => { root!.render(<TeamPage agents={[]} projects={[]} sessions={[]} permissions={[]} runtimes={runtimes as never} connected initialTab="hire" onBack={() => undefined} onOpenAgent={() => undefined} onGiveWork={() => undefined} onEditAgent={() => undefined} onCreateOwn={() => undefined} onError={(message) => { throw new Error(message) }} />) })
    await settle()
    const ada = PRESETS.find((preset) => preset.id === 'ada')!
    const card = [...document.querySelectorAll('.hire-card')].find((item) => item.textContent?.includes(ada.nickname))
    await click(card?.querySelector('button'))
    await settle()
    const dialog = document.querySelector('.hire-dialog')!
    expect(dialog.querySelector('input[type="checkbox"]')).toBeNull()
    const name = dialog.querySelector<HTMLInputElement>('input[aria-label="Name"]')!
    await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(name, 'Adaline'); name.dispatchEvent(new Event('input', { bubbles: true })) })
    await click([...dialog.querySelectorAll('.hire-personality')].find((item) => item.textContent?.includes('Mentor')))
    expect(dialog.querySelector('.hire-example-reply')?.textContent).toContain('path.join')
    const skillToggles = [...dialog.querySelectorAll<HTMLButtonElement>('.hire-row [role="switch"]')]
    expect(skillToggles.length).toBe(ada.skills.default.length + ada.skills.optional.length)
    await click(skillToggles[0])
    await click([...dialog.querySelectorAll('button')].find((button) => button.textContent?.startsWith('Hire Adaline')))
    await settle()
    const call = rpc.mock.calls.find(([method]) => method === 'project.hire')!
    expect(call[1]).toMatchObject({ projectId: null, presetId: 'ada', name: 'Adaline', personality: { id: 'mentor' }, runtimeId: 'rt-codex' })
    expect((call[1] as { skills: string[] }).skills).toEqual(ada.skills.default.slice(1))
  })

  const people = [{ id: 'a1', name: 'Ada', color: 'blue', runtimeId: 'rt-codex', role: 'Engineer', look: { shape: 'circle', photo: PRESETS.find((preset) => preset.id === 'ada')!.photo } }, { id: 'a2', name: 'Bo', color: 'mint', runtimeId: 'rt-codex' }]
  const runtimes = [{ id: 'rt-codex', provider: 'codex', status: 'online', capabilities: { newSession: true } }]
  const mount = async (props: Record<string, unknown>) => {
    const handlers = { onOpenAgent: vi.fn(), onGiveWork: vi.fn(), onCreateOwn: vi.fn(), onError: vi.fn(), onEditAgent: vi.fn(), onBack: vi.fn() }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => { root!.render(<TeamPage agents={people as never} projects={[]} sessions={[]} permissions={[]} runtimes={runtimes as never} connected {...handlers} {...props} />) })
    await settle()
    return handlers
  }
  const write = (field: Element | null, value: string) => act(async () => { Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')!.set!.call(field, value); field!.dispatchEvent(new Event('input', { bubbles: true })) })
  const cardOf = (name: string) => [...document.querySelectorAll('.hire-card')].find((item) => item.querySelector('strong')?.textContent === name)!

  // 22 December 2026 (C-26): an employee made without the preset still counts as hired when name and photo match.
  it('shows someone already here as on your team, opens them, and offers the next free name for another', async () => {
    rpc.mockResolvedValue({})
    const handlers = await mount({ initialTab: 'hire' })
    expect(cardOf('Ada').textContent).toContain('On your team')
    await click(cardOf('Ada').querySelector('.hire-plate'))
    expect(handlers.onOpenAgent).toHaveBeenCalledWith(people[0])
    await click(cardOf('Ada').querySelector('.hire-another'))
    expect(document.querySelector<HTMLInputElement>('.hire-dialog input[aria-label="Name"]')!.value).toBe('Ada 2')
  })

  // C-28: one door. The wizard's steps are sections of the hire dialog, and the long form stays a link.
  it('creates someone from scratch and hires them into the project, without making them twice when that fails', async () => {
    rpc.mockImplementation(async (method: string) => {
      if (method === 'agent.create') return { agent: { id: 'new-1' } }
      if (method === 'project.hire') throw new Error('That project no longer exists.')
      return {}
    })
    const handlers = await mount({ initialTab: 'hire', projects: [{ id: 'p1', name: 'Board' }], initialProjectId: 'p1' })
    await click(document.querySelector('.team-card-create .hire-plate'))
    await settle()
    const dialog = document.querySelector('.hire-dialog')!
    const go = () => [...dialog.querySelectorAll<HTMLButtonElement>('.hire-foot button')].at(-1)!
    expect(go().disabled).toBe(true)
    await write(dialog.querySelector('input[aria-label="Name"]'), 'bo')
    expect(dialog.textContent).toContain('already called bo')
    expect(go().disabled).toBe(true)
    await write(dialog.querySelector('input[aria-label="Name"]'), 'Kit')
    await write(dialog.querySelector('input[aria-label="Role"]'), 'Release manager')
    await click(go())
    await settle()
    expect(rpc).toHaveBeenCalledWith('agent.create', expect.objectContaining({ name: 'Kit', role: 'Release manager', runtimeId: 'rt-codex', approvalMode: 'ask' }))
    expect(rpc).toHaveBeenCalledWith('project.hire', { projectId: 'p1', agentId: 'new-1' })
    expect(handlers.onError.mock.calls[0][0]).toContain('Kit joined your team')
    expect(document.querySelector('.hire-dialog')).toBeNull()
  })

  // 22 December 2026: every update of the window used to move the keyboard to Close, so a name could not be typed.
  it('keeps the keyboard in the form while the page behind it updates', async () => {
    rpc.mockResolvedValue({})
    await mount({ initialTab: 'hire' })
    await click(document.querySelector('.team-card-create .hire-plate'))
    const role = document.querySelector<HTMLInputElement>('.hire-dialog input[aria-label="Role"]')!
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 40)); role.focus() })
    for (let index = 0; index < 3; index += 1) await act(async () => { root!.render(<TeamPage agents={[...people] as never} projects={[]} sessions={[]} permissions={[]} runtimes={runtimes as never} connected initialTab="hire" onBack={() => undefined} onOpenAgent={() => undefined} onGiveWork={() => undefined} onEditAgent={() => undefined} onCreateOwn={() => undefined} onError={() => undefined} />) })
    expect(document.activeElement).toBe(role)
  })

  it('asks before throwing away what was typed, and leaves at once when nothing was', async () => {
    rpc.mockResolvedValue({})
    await mount({ initialTab: 'hire' })
    const escape = () => act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })) })
    const foot = (text: string) => [...document.querySelectorAll('.hire-foot button')].find((button) => button.textContent === text)
    await click(document.querySelector('.team-card-create .hire-plate'))
    await escape()
    expect(document.querySelector('.hire-dialog')).toBeNull()
    await click(document.querySelector('.team-card-create .hire-plate'))
    await write(document.querySelector('.hire-dialog input[aria-label="Role"]'), 'Release manager')
    await escape()
    expect(document.querySelector('.hire-foot')?.textContent).toContain('Discard what you typed?')
    await click(foot('Keep editing'))
    expect(document.querySelector<HTMLInputElement>('.hire-dialog input[aria-label="Role"]')?.value).toBe('Release manager')
    await escape()
    await click(foot('Discard'))
    expect(document.querySelector('.hire-dialog')).toBeNull()
  })

  it('says inside the dialog why a hire failed, and keeps the form', async () => {
    rpc.mockImplementation(async (method: string) => { if (method === 'project.hire') throw new Error('That folder is gone.'); return {} })
    await mount({ initialTab: 'hire' })
    await click(document.querySelector('.hire-card .hire-plate[aria-label^="Hire "]'))
    await click([...document.querySelectorAll<HTMLButtonElement>('.hire-foot button')].at(-1))
    await settle()
    expect(document.querySelector('.hire-dialog [role="alert"]')?.textContent).toContain('That folder is gone.')
  })

  // 25 December 2026 (D3-08): the dialog used to close on a list sorted by status, with nothing said.
  it('says who joined, opens them ready for work, and marks their row even when the search that found them would hide it', async () => {
    const hired = { id: 'new-1', name: 'Kit 2', color: 'mint', runtimeId: 'rt-codex' }
    rpc.mockImplementation(async (method: string) => method === 'project.hire' ? { agentId: 'new-1', created: true, agent: hired } : {})
    const scrolled = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => undefined)
    const handlers = { onOpenAgent: vi.fn(), onGiveWork: vi.fn(), onCreateOwn: vi.fn(), onError: vi.fn(), onEditAgent: vi.fn(), onBack: vi.fn(), onChanged: vi.fn() }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const page = (agents: unknown[]) => act(async () => { root!.render(<><TeamPage agents={agents as never} projects={[]} sessions={[]} permissions={[]} runtimes={runtimes as never} connected initialTab="team" {...handlers} /><Toasts /></>) })
    await page(people); await settle()
    await click([...document.querySelectorAll('.team-tabs [role="tab"]')].at(-1))
    await write(document.querySelector('.team-search input'), PRESETS.find((preset) => preset.id === 'wolfie')!.nickname)
    await click(document.querySelector('.hire-card .hire-plate[aria-label^="Hire "]'))
    await click([...document.querySelectorAll('.hire-foot button')].at(-1)); await settle()
    expect(document.querySelector('.part-toast')?.textContent).toContain('Kit 2 joined your team.')
    expect(handlers.onChanged).toHaveBeenCalled()
    await page([...people, hired]); await settle()
    const row = document.querySelector('.team-person[data-new]')
    expect(row?.textContent).toContain('Kit 2')
    expect(document.querySelectorAll('.team-person[data-new]')).toHaveLength(1)
    expect(scrolled).toHaveBeenCalledTimes(1)
    await click([...document.querySelectorAll('.part-toast button')].find((button) => button.textContent === 'Give them work'))
    expect(handlers.onGiveWork).toHaveBeenCalledWith(expect.objectContaining({ id: 'new-1', runtimeId: 'rt-codex' }))
    scrolled.mockRestore()
  })

  it('links to the full form from scratch', async () => {
    rpc.mockResolvedValue({})
    const handlers = await mount({ initialTab: 'hire' })
    await click(document.querySelector('.team-card-create .hire-plate'))
    await click(document.querySelector('.hire-all-settings'))
    expect(handlers.onCreateOwn).toHaveBeenCalledWith(null)
  })
})

describe('your team', () => {
  // 25 December 2026 (D3-10).
  it('says how the team stands, filters by a part of it, and names what a free person last delivered', async () => {
    const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
    const done = (id: string, title: string, minutes: number, state = 'done') => ({ id, title, state, assigneeAgentId: 'a3', createdAt: '', updatedAt: ago(minutes), completedAt: ago(minutes), version: 1 })
    rpc.mockImplementation(async (method: string) => method === 'task.list' ? { tasks: [{ id: 't', title: 'Refactor auth', state: 'running', assigneeAgentId: 'a1', createdAt: '', updatedAt: '', version: 1 }, done('old', 'Old notes', 900), done('new', 'Release notes', 120), done('bad', 'Broken import', 5, 'failed')] } : {})
    const agents = [{ id: 'a1', name: 'Ada', color: 'blue', runtimeId: 'r' }, { id: 'a2', name: 'Bo', color: 'mint', runtimeId: 'r' }, { id: 'a3', name: 'Cy', color: 'mint', runtimeId: 'r' }]
    const page = (permissions: unknown[]) => act(async () => { root!.render(<TeamPage agents={agents as never} projects={[]} sessions={[{ id: 's2', agentId: 'a2', runtimeId: 'r', state: 'idle' }] as never} permissions={permissions as never} runtimes={[]} connected onBack={() => undefined} onOpenAgent={() => undefined} onGiveWork={() => undefined} onEditAgent={() => undefined} onCreateOwn={() => undefined} onError={() => undefined} />) })
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await page([{ id: 'q', sessionId: 's2', kind: 'question' }]); await settle(); await settle()
    const parts = () => [...document.querySelectorAll<HTMLButtonElement>('.team-tally button')]
    const names = () => [...document.querySelectorAll('.team-person-name strong')].map((node) => node.textContent)
    expect(parts().map((part) => part.textContent)).toEqual(['1 working', '1 needs you', '1 free'])
    expect(document.querySelector('.team-person[data-status="free"]')?.textContent).toContain('Free · Last delivered: Release notes, 2 h ago')
    await click(parts()[1])
    expect(parts()[1].getAttribute('aria-pressed')).toBe('true')
    expect(names()).toEqual(['Bo'])
    // Answered: the part is gone, so the list must not stay filtered by it.
    await page([])
    expect(parts().map((part) => part.textContent)).toEqual(['1 working', '2 free'])
    expect(names()).toHaveLength(3)
    await click(parts()[0]); expect(names()).toEqual(['Ada'])
    await click(parts()[0]); expect(names()).toHaveLength(3)
  })

  it('shows an empty team and an empty search in the one shape every page uses', async () => {
    rpc.mockResolvedValue({})
    const page = (agents: unknown[]) => act(async () => { root!.render(<TeamPage agents={agents as never} projects={[]} sessions={[]} permissions={[]} runtimes={[]} connected onBack={() => undefined} onOpenAgent={() => undefined} onGiveWork={() => undefined} onEditAgent={() => undefined} onCreateOwn={() => undefined} onError={() => undefined} />) })
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await page([])
    expect(document.querySelector('.empty-state')?.textContent).toContain('No one on your team yet')
    expect(document.querySelector('.empty-state-art')).toBeNull()
    await page([{ id: 'ceo', name: 'Rio', color: 'mint', runtimeId: 'r', systemRole: 'manager' }])
    expect(document.querySelectorAll('.empty-state-art .profile-photo-mark.is-resting')).toHaveLength(1)
    expect(document.querySelector('.team-tally')).toBeNull()
    await page([{ id: 'a1', name: 'Ada', color: 'blue', runtimeId: 'r' }])
    const field = document.querySelector<HTMLInputElement>('.team-search input')!
    await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, 'zz'); field.dispatchEvent(new Event('input', { bubbles: true })) })
    expect(document.querySelector('.empty-state')?.textContent).toBe('No one matches that search.')
  })

  it('puts who needs you first, with a live line, and lets a release be undone', async () => {
    rpc.mockImplementation(async (method: string) => {
      if (method === 'task.list') return { tasks: [{ id: 't', title: 'Refactor auth', state: 'running', assigneeAgentId: 'a1', createdAt: '', updatedAt: '', version: 1 }] }
      if (method === 'project.members') return { members: [{ agentId: 'a1' }] }
      return {}
    })
    const agents = [{ id: 'a1', name: 'Ada', color: 'blue', runtimeId: 'r', projectId: 'p1' }, { id: 'a2', name: 'Bo', color: 'mint', runtimeId: 'r' }, { id: 'a3', name: 'Cy', color: 'mint', runtimeId: 'r' }]
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => { root!.render(<TeamPage agents={agents as never} projects={[{ id: 'p1', name: 'Board' }] as never} sessions={[{ id: 's2', agentId: 'a2', runtimeId: 'r', state: 'idle' }] as never} permissions={[{ id: 'q', sessionId: 's2', kind: 'question' }] as never} runtimes={[]} connected onBack={() => undefined} onOpenAgent={() => undefined} onGiveWork={() => undefined} onEditAgent={() => undefined} onCreateOwn={() => undefined} onError={() => undefined} />) })
    await settle(); await settle()
    const rows = [...document.querySelectorAll('.team-person')].map((row) => row.textContent)
    expect(rows[0]).toContain('BoEmployeeNeeds you · Asked you something')
    expect(rows[0]).toContain('Answer')
    expect(rows[1]).toContain('Working · Refactor auth')
    expect(rows[2]).toContain('Free')
    // The window already holds both, and a second full read of every conversation followed each change.
    for (const method of ['session.list', 'permission.pending']) expect(rpc).not.toHaveBeenCalledWith(method, expect.anything())
    await click(document.querySelector('[aria-label="Release Ada from Board"]'))
    await settle()
    expect(rpc).toHaveBeenCalledWith('project.release', { projectId: 'p1', agentId: 'a1' })
    await act(async () => { root!.render(<Toasts />) })
    expect(document.querySelector('.part-toast')?.textContent).toContain('Ada left Board.')
    await click([...document.querySelectorAll('.part-toast button')].find((button) => button.textContent === 'Undo'))
    expect(rpc).toHaveBeenCalledWith('project.hire', { projectId: 'p1', agentId: 'a1' })
  })
})
